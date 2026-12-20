use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::get;
use axum::Router;
use chrono::Utc;
use serde_json::{json, Value};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

use crate::app_state::AppState;
use crate::features::audio::audio_mode_str;
use crate::features::discovery::{format_ecp_mode, format_power_mode};
use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::{ActiveApp, AppKind};
use crate::shared::domain::rca::{DiagnosticIncident, RootCauseCode};
use crate::shared::domain::tv_identity::{
    DeviceCapabilities, DeviceKind, LgWebOsConfig, PowerMode,
};
use crate::shared::ports::WebOsPushEvent;

const ACTIVE_POLL_INTERVAL_MS: u64 = 1200;
const FAST_POLL_INTERVAL_MS: u64 = 250;
const IDLE_SLEEP_MS: u64 = 500;
const WEBOS_IDLE_POINTER_CLOSE_SECS: u64 = 60;
const SSE_KEEPALIVE_SECS: u64 = 15;

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/api/events", get(sse_events))
}

async fn sse_events(
    State(state): State<Arc<AppState>>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.sse_tx.subscribe();

    // Build initial snapshot events so the browser hydrates immediately upon connect
    let initial_devices = build_devices_payload(&state).await;
    let initial_state = build_state_payload(&state).await;
    let initial_audio = build_audio_payload(&state).await;
    let initial_timer = build_timer_payload(&state).await;

    let initial_events = vec![
        Ok::<Event, Infallible>(
            Event::default()
                .event("devices")
                .data(initial_devices.to_string()),
        ),
        Ok::<Event, Infallible>(
            Event::default()
                .event("state")
                .data(initial_state.to_string()),
        ),
        Ok::<Event, Infallible>(
            Event::default()
                .event("audio")
                .data(initial_audio.to_string()),
        ),
        Ok::<Event, Infallible>(
            Event::default()
                .event("timer")
                .data(initial_timer.to_string()),
        ),
    ];

    let initial_stream = tokio_stream::iter(initial_events);

    let live_stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(sse_ev) => Some(Ok(
            Event::default()
                .event(sse_ev.event)
                .data(sse_ev.data.to_string()),
        )),
        Err(_) => None,
    });

    // Wake the poller immediately so live data refreshes if needed
    state.notify_user_activity();

    Sse::new(initial_stream.chain(live_stream)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(SSE_KEEPALIVE_SECS))
            .text("keep-alive"),
    )
}

/// Spawns the adaptive background StatePoller + real-time LG webOS SSAP push forwarder:
/// - 0 requests/sec when `sse_tx.receiver_count() == 0` (24/7 idle zero-wear).
/// - Polls Roku ECP / Fire TV `:8080/status`, and maintains 0-polling SSAP push subscriptions + lightweight
///   ~12s heartbeat for LG webOS.
/// - Emits JSON diffs for `state`, `audio`, `timer`, and `devices`.
pub fn spawn_state_poller(state: Arc<AppState>) {
    spawn_webos_push_forwarder(state.clone());

    tokio::spawn(async move {
        let mut last_state_json: Option<Value> = None;
        let mut last_audio_json: Option<Value> = None;
        let mut last_timer_json: Option<Value> = None;
        let mut last_devices_json: Option<Value> = None;
        let mut ecp_limited_reported = false;
        let mut vega_reported = false;
        let mut tick_count: u64 = 0;
        let mut idle_since: Option<Instant> = None;
        let mut pointer_closed_for_idle = false;

        loop {
            if state.sse_tx.receiver_count() == 0 {
                let start = *idle_since.get_or_insert_with(Instant::now);
                if !pointer_closed_for_idle
                    && start.elapsed() >= Duration::from_secs(WEBOS_IDLE_POINTER_CLOSE_SECS)
                {
                    if let Some(dev) = state.active_device().await {
                        if dev.kind == DeviceKind::LgWebOs {
                            if let Some(ip) = dev.ip {
                                state.webos.close_pointer_if_idle(ip).await;
                            }
                        }
                    }
                    pointer_closed_for_idle = true;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(IDLE_SLEEP_MS)) => {}
                    _ = state.user_activity_notify.notified() => {}
                }
                continue;
            }

            idle_since = None;
            pointer_closed_for_idle = false;

            tick_count = tick_count.wrapping_add(1);
            poll_once(
                &state,
                tick_count,
                &mut last_state_json,
                &mut last_audio_json,
                &mut last_timer_json,
                &mut last_devices_json,
                &mut ecp_limited_reported,
                &mut vega_reported,
            )
            .await;

            // Wait 1.2s, or wake early after 250ms if a user action occurs
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(ACTIVE_POLL_INTERVAL_MS)) => {}
                _ = state.user_activity_notify.notified() => {
                    tokio::time::sleep(Duration::from_millis(FAST_POLL_INTERVAL_MS)).await;
                }
            }
        }
    });
}

fn spawn_webos_push_forwarder(state: Arc<AppState>) {
    let mut rx = state.webos.subscribe_push_events();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(evt) => handle_webos_push_event(&state, evt).await,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

async fn handle_webos_push_event(state: &AppState, evt: WebOsPushEvent) {
    let mut emit_state = false;
    let mut emit_audio = false;
    let mut emit_devices = false;

    let is_active_ip = {
        let mut reg = state.registry.write().await;
        let active_id = reg.active_device_id.clone();
        let target_ip = match &evt {
            WebOsPushEvent::Volume { ip, .. }
            | WebOsPushEvent::ForegroundApp { ip, .. }
            | WebOsPushEvent::PowerState { ip, .. }
            | WebOsPushEvent::CurrentChannel { ip, .. }
            | WebOsPushEvent::Connected { ip, .. }
            | WebOsPushEvent::Disconnected { ip, .. } => *ip,
        };

        let mut matched_active = false;
        for dev in &mut reg.devices {
            if dev.kind != DeviceKind::LgWebOs || dev.ip != Some(target_ip) {
                continue;
            }
            if active_id.as_deref() == Some(dev.id.as_str()) {
                matched_active = true;
            }
            match &evt {
                WebOsPushEvent::Volume { snapshot, .. } => {
                    dev.online = true;
                    dev.audio = Some(AudioState {
                        volume: snapshot.volume,
                        muted: snapshot.muted,
                        audio_device_name: snapshot.sound_output.clone(),
                        global_muted: Some(snapshot.muted),
                    });
                    dev.last_seen_at = Some(Utc::now().to_rfc3339());
                    emit_audio = true;
                }
                WebOsPushEvent::ForegroundApp { app, .. } => {
                    dev.online = true;
                    let is_input = app.app_id.starts_with("com.webos.app.hdmi")
                        || app.app_id.starts_with("com.webos.app.av")
                        || app.app_id.eq_ignore_ascii_case("com.webos.app.livetv");
                    dev.active_app = Some(ActiveApp {
                        id: Some(app.app_id.clone()),
                        name: app.app_id.clone(),
                        kind: Some(if is_input {
                            AppKind::TvInput
                        } else {
                            AppKind::App
                        }),
                        app_type: Some(if is_input { "tvin" } else { "appl" }.to_string()),
                        ui_location: None,
                    });
                    dev.last_seen_at = Some(Utc::now().to_rfc3339());
                    emit_state = true;
                }
                WebOsPushEvent::PowerState { power_mode, .. } => {
                    dev.online = true;
                    dev.power_mode = power_mode.clone();
                    dev.last_seen_at = Some(Utc::now().to_rfc3339());
                    emit_state = true;
                }
                WebOsPushEvent::CurrentChannel { .. } => {
                    dev.online = true;
                    dev.last_seen_at = Some(Utc::now().to_rfc3339());
                    emit_state = true;
                }
                WebOsPushEvent::Connected { port, use_ssl, .. } => {
                    dev.online = true;
                    let cfg = dev.webos_config.get_or_insert_with(LgWebOsConfig::default);
                    cfg.port = *port;
                    cfg.use_ssl = *use_ssl;
                    if matches!(dev.power_mode, PowerMode::Unknown(_)) {
                        dev.power_mode = PowerMode::PowerOn;
                    }
                    dev.last_seen_at = Some(Utc::now().to_rfc3339());
                    emit_state = true;
                    emit_devices = true;
                }
                WebOsPushEvent::Disconnected { .. } => {
                    dev.online = false;
                    emit_state = true;
                    emit_devices = true;
                }
            }
        }
        matched_active
    };

    if state.sse_tx.receiver_count() == 0 {
        return;
    }
    if is_active_ip && emit_audio {
        let payload = build_audio_payload(state).await;
        state.emit_sse("audio", payload);
    }
    if is_active_ip && emit_state {
        let payload = build_state_payload(state).await;
        state.emit_sse("state", payload);
    }
    if emit_devices {
        let payload = build_devices_payload(state).await;
        state.emit_sse("devices", payload);
    }
}

#[allow(clippy::too_many_arguments)]
async fn poll_once(
    state: &AppState,
    tick_count: u64,
    last_state_json: &mut Option<Value>,
    last_audio_json: &mut Option<Value>,
    last_timer_json: &mut Option<Value>,
    last_devices_json: &mut Option<Value>,
    ecp_limited_reported: &mut bool,
    vega_reported: &mut bool,
) {
    let active_opt = state.active_device().await;
    if let Some(dev) = active_opt {
        if let Some(ip) = dev.ip {
            match dev.kind {
                DeviceKind::RokuEcp => {
                    let started = Instant::now();
                    match state.ecp.get_device_info(ip).await {
                        Ok(info) => {
                            let rtt_ms = started.elapsed().as_millis() as u64;
                            state.diagnostics.set_last_rtt_ms(rtt_ms);

                            if !info.ecp_setting_mode.is_permissive() {
                                if !*ecp_limited_reported {
                                    *ecp_limited_reported = true;
                                    state.record_and_emit_rca(
                                        DiagnosticIncident::ecp_permission_limited(format!(
                                            "<ecp-setting-mode>{}</ecp-setting-mode> reportado por {ip}.",
                                            format_ecp_mode(&info.ecp_setting_mode)
                                        ))
                                        .with_device_room(dev.room.clone()),
                                    );
                                }
                            } else {
                                *ecp_limited_reported = false;
                            }

                            let active_app = state.ecp.get_active_app(ip).await.ok();
                            let audio = match state.ecp.get_audio_device(ip).await {
                                Ok(a) => Some(a),
                                Err(e)
                                    if e.incident().code == RootCauseCode::EcpPermissionLimited =>
                                {
                                    if !*ecp_limited_reported {
                                        *ecp_limited_reported = true;
                                        state.record_and_emit_rca(
                                            e.into_incident().with_device_room(dev.room.clone()),
                                        );
                                    }
                                    None
                                }
                                Err(_) => None,
                            };

                            let mut reg = state.registry.write().await;
                            if let Some(d) = reg.get_mut(&dev.id) {
                                d.online = true;
                                d.power_mode = info.power_mode.clone();
                                d.device_info = Some(info);
                                d.last_rtt_ms = Some(rtt_ms);
                                if let Some(app) = active_app {
                                    d.active_app = Some(app);
                                }
                                if let Some(a) = audio {
                                    d.audio = Some(a);
                                }
                                d.last_seen_at = Some(Utc::now().to_rfc3339());
                            }
                        }
                        Err(err) => {
                            if err.incident().code == RootCauseCode::EcpPermissionLimited
                                && !*ecp_limited_reported
                            {
                                *ecp_limited_reported = true;
                                state.record_and_emit_rca(
                                    err.into_incident().with_device_room(dev.room.clone()),
                                );
                            }
                            let mut reg = state.registry.write().await;
                            if let Some(d) = reg.get_mut(&dev.id) {
                                d.online = false;
                            }
                        }
                    }
                }
                DeviceKind::FireTv => {
                    let cfg = dev.firetv_config.as_ref();
                    let token = cfg
                        .and_then(|c| c.client_token.as_deref())
                        .filter(|t| !t.trim().is_empty());
                    let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);

                    let mut online;
                    let mut ftv_status_opt = None;
                    let mut rtt_opt = None;

                    if let Some(tok) = token {
                        match state.firetv.get_status(ip, tok).await {
                            Ok(st) => {
                                online = true;
                                rtt_opt = Some(st.rtt_ms);
                                state.diagnostics.set_last_rtt_ms(st.rtt_ms);
                                if st.is_vega_os() && !*vega_reported {
                                    *vega_reported = true;
                                    state.record_and_emit_rca(
                                        DiagnosticIncident::firetv_vega_os_unsupported(format!(
                                            "osVersion={:?}, platformType={:?}",
                                            st.os_version, st.platform_type
                                        ))
                                        .with_device_room(dev.room.clone()),
                                    );
                                }
                                ftv_status_opt = Some(st);
                            }
                            Err(_) => {
                                online = state.firetv.probe_reachable(ip, 450).await;
                            }
                        }
                    } else {
                        let started = Instant::now();
                        online = state.firetv.probe_reachable(ip, 450).await;
                        if online {
                            let rtt = started.elapsed().as_millis() as u64;
                            rtt_opt = Some(rtt);
                            state.diagnostics.set_last_rtt_ms(rtt);
                        }
                    }

                    // Optional ADB dumpsys telemetry every 2 ticks (~2.4s)
                    let mut adb_state_opt = None;
                    if adb_ready && tick_count.is_multiple_of(2) {
                        if let Ok(keys) = state.storage.load_or_create_adb_keys().await {
                            if let Ok(adb_st) = state.firetv.adb_dumpsys_state(ip, &keys).await {
                                online = true;
                                adb_state_opt = Some(adb_st);
                            }
                        }
                    }

                    let mut reg = state.registry.write().await;
                    if let Some(d) = reg.get_mut(&dev.id) {
                        d.online = online;
                        if let Some(r) = rtt_opt {
                            d.last_rtt_ms = Some(r);
                        }
                        if let Some(st) = ftv_status_opt {
                            d.firetv_status = Some(st);
                        }
                        if online {
                            d.last_seen_at = Some(Utc::now().to_rfc3339());
                            if matches!(d.power_mode, PowerMode::Unknown(_)) {
                                d.power_mode = PowerMode::PowerOn;
                            }
                        }
                        if let Some(adb_st) = adb_state_opt {
                            d.power_mode = if adb_st.awake {
                                PowerMode::PowerOn
                            } else {
                                PowerMode::DisplayOff
                            };
                            if let Some(ref pkg) = adb_st.current_package {
                                d.active_app = Some(ActiveApp {
                                    id: Some(pkg.clone()),
                                    name: pkg.clone(),
                                    kind: Some(AppKind::App),
                                    app_type: Some("appl".to_string()),
                                    ui_location: None,
                                });
                            }
                            d.firetv_adb_state = Some(adb_st);
                        }
                    }
                }
                DeviceKind::LgWebOs => {
                    let cfg_opt = dev.webos_config.as_ref().filter(|c| c.has_client_key());
                    if let Some(cfg) = cfg_opt {
                        let existing_snap = state.webos.get_telemetry_snapshot(ip).await;
                        let is_connected = existing_snap.as_ref().is_some_and(|s| s.connected);
                        if !is_connected {
                            match state.webos.ensure_subscribed(ip, cfg).await {
                                Ok(snap) => {
                                    if let Some(rtt) = snap.last_rtt_ms {
                                        state.diagnostics.set_last_rtt_ms(rtt);
                                    }
                                    let mut reg = state.registry.write().await;
                                    if let Some(d) = reg.get_mut(&dev.id) {
                                        d.online = snap.connected;
                                        if let Some(pm) = snap.power_mode {
                                            d.power_mode = pm;
                                        } else if snap.connected
                                            && matches!(d.power_mode, PowerMode::Unknown(_))
                                        {
                                            d.power_mode = PowerMode::PowerOn;
                                        }
                                        if let Some(vol) = snap.volume {
                                            d.audio = Some(AudioState {
                                                volume: vol.volume,
                                                muted: vol.muted,
                                                audio_device_name: vol.sound_output,
                                                global_muted: Some(vol.muted),
                                            });
                                        }
                                        if let Some(app) = snap.foreground_app {
                                            let is_input = app.app_id.starts_with("com.webos.app.hdmi")
                                                || app.app_id.starts_with("com.webos.app.av")
                                                || app.app_id.eq_ignore_ascii_case("com.webos.app.livetv");
                                            d.active_app = Some(ActiveApp {
                                                id: Some(app.app_id.clone()),
                                                name: app.app_id,
                                                kind: Some(if is_input {
                                                    AppKind::TvInput
                                                } else {
                                                    AppKind::App
                                                }),
                                                app_type: Some(
                                                    if is_input { "tvin" } else { "appl" }.to_string(),
                                                ),
                                                ui_location: None,
                                            });
                                        }
                                        if let Some(rtt) = snap.last_rtt_ms {
                                            d.last_rtt_ms = Some(rtt);
                                        }
                                        let c = d
                                            .webos_config
                                            .get_or_insert_with(LgWebOsConfig::default);
                                        if snap.port != 0 {
                                            c.port = snap.port;
                                            c.use_ssl = snap.use_ssl;
                                        }
                                        if snap.connected {
                                            d.last_seen_at = Some(Utc::now().to_rfc3339());
                                        }
                                    }
                                }
                                Err(_) => {
                                    let mut reg = state.registry.write().await;
                                    if let Some(d) = reg.get_mut(&dev.id) {
                                        d.online = false;
                                    }
                                }
                            }
                        } else if tick_count.is_multiple_of(10) {
                            // Lightweight WS heartbeat (~12s) instead of 1.2s triple polling
                            match state.webos.ping_rtt_ms(ip, cfg).await {
                                Ok(rtt) => {
                                    state.diagnostics.set_last_rtt_ms(rtt);
                                    let mut reg = state.registry.write().await;
                                    if let Some(d) = reg.get_mut(&dev.id) {
                                        d.online = true;
                                        d.last_rtt_ms = Some(rtt);
                                        d.last_seen_at = Some(Utc::now().to_rfc3339());
                                    }
                                }
                                Err(_) => {
                                    let mut reg = state.registry.write().await;
                                    if let Some(d) = reg.get_mut(&dev.id) {
                                        d.online = false;
                                    }
                                }
                            }
                        }
                    } else if tick_count.is_multiple_of(5) {
                        // Unpaired LG webOS device: light port probe
                        let started = Instant::now();
                        let reachable = state.webos.probe_port(ip, 350).await;
                        let mut reg = state.registry.write().await;
                        if let Some(d) = reg.get_mut(&dev.id) {
                            if let Some((port, use_ssl)) = reachable {
                                let rtt = started.elapsed().as_millis() as u64;
                                d.online = true;
                                d.last_rtt_ms = Some(rtt);
                                d.last_seen_at = Some(Utc::now().to_rfc3339());
                                let c = d
                                    .webos_config
                                    .get_or_insert_with(LgWebOsConfig::default);
                                c.port = port;
                                c.use_ssl = use_ssl;
                            } else {
                                d.online = false;
                            }
                        }
                    }
                }
                DeviceKind::AndroidTv => {
                    let started = std::time::Instant::now();
                    let live = state.androidtv.live_state(ip).await;
                    let cast_ok = state.androidtv.probe_cast_info(ip).await.is_some();
                    let rtt = started.elapsed().as_millis() as u64;
                    let mut reg = state.registry.write().await;
                    if let Some(d) = reg.get_mut(&dev.id) {
                        d.online = live.connected || cast_ok;
                        if d.online {
                            d.last_rtt_ms = Some(rtt);
                            d.last_seen_at = Some(Utc::now().to_rfc3339());
                            d.power_mode = if live.powered_on || cast_ok {
                                PowerMode::PowerOn
                            } else {
                                PowerMode::DisplayOff
                            };
                        } else {
                            d.power_mode = PowerMode::DisplayOff;
                        }
                        if let (Some(lvl), Some(max)) = (live.volume_level, live.volume_max) {
                            if max > 0 {
                                let pct = ((lvl * 100) / max).min(100) as u8;
                                d.audio = Some(AudioState {
                                    volume: pct,
                                    muted: live.muted.unwrap_or(false),
                                    audio_device_name: None,
                                    global_muted: live.muted,
                                });
                            }
                        }
                        if let Some(pkg) = live.current_package {
                            d.active_app = Some(ActiveApp {
                                id: Some(pkg.clone()),
                                name: pkg,
                                kind: Some(AppKind::App),
                                app_type: Some("appl".to_string()),
                                ui_location: None,
                            });
                        }
                    }
                }
            }
        }
    }

    let state_payload = build_state_payload(state).await;
    if last_state_json.as_ref() != Some(&state_payload) {
        *last_state_json = Some(state_payload.clone());
        state.emit_sse("state", state_payload);
    }

    let audio_payload = build_audio_payload(state).await;
    if last_audio_json.as_ref() != Some(&audio_payload) {
        *last_audio_json = Some(audio_payload.clone());
        state.emit_sse("audio", audio_payload);
    }

    let timer_payload = build_timer_payload(state).await;
    if last_timer_json.as_ref() != Some(&timer_payload) {
        *last_timer_json = Some(timer_payload.clone());
        state.emit_sse("timer", timer_payload);
    }

    let devices_payload = build_devices_payload(state).await;
    if last_devices_json.as_ref() != Some(&devices_payload) {
        *last_devices_json = Some(devices_payload.clone());
        state.emit_sse("devices", devices_payload);
    }
}

pub async fn build_devices_payload(state: &AppState) -> Value {
    let reg = state.registry.read().await;
    json!({
        "active_device_id": reg.active_device_id,
        "devices": reg.summaries(),
    })
}

pub async fn build_state_payload(state: &AppState) -> Value {
    let (configured, active_device_id, active_dev) = {
        let reg = state.registry.read().await;
        (
            reg.devices.iter().any(|d| d.configured),
            reg.active_device_id.clone(),
            reg.active().cloned(),
        )
    };

    let Some(dev) = active_dev else {
        return json!({
            "active_device_id": active_device_id,
            "device_kind": DeviceKind::RokuEcp,
            "capabilities": DeviceCapabilities::for_roku(),
            "online": false,
            "power_mode": "Unknown",
            "ecp_mode": "unknown",
            "tv_ip": Value::Null,
            "tv_name": "Control TV Hub",
            "tv_location": Value::Null,
            "configured": configured,
            "active_app": Value::Null,
            "active_channel": Value::Null,
            "rtt_ms": state.diagnostics.last_rtt_ms()
        });
    };

    let webos_snap = if dev.kind == DeviceKind::LgWebOs {
        if let Some(ip) = dev.ip {
            state.webos.get_telemetry_snapshot(ip).await
        } else {
            None
        }
    } else {
        None
    };

    let power_mode = format_power_mode(&dev.power_mode);
    let ecp_mode = match dev.kind {
        DeviceKind::RokuEcp => dev
            .device_info
            .as_ref()
            .map(|d| format_ecp_mode(&d.ecp_setting_mode))
            .unwrap_or_else(|| "unknown".to_string()),
        DeviceKind::FireTv => "firetv_lightning".to_string(),
        DeviceKind::LgWebOs => {
            let use_ssl = webos_snap
                .as_ref()
                .filter(|s| s.port != 0)
                .map(|s| s.use_ssl)
                .or_else(|| dev.webos_config.as_ref().map(|c| c.use_ssl))
                .unwrap_or(true);
            if use_ssl {
                "webos_ssap_wss".to_string()
            } else {
                "webos_ssap_ws".to_string()
            }
        }
        DeviceKind::AndroidTv => "androidtv_remote2".to_string(),
    };
    let tv_name = dev
        .friendly_name
        .clone()
        .or_else(|| {
            dev.device_info
                .as_ref()
                .map(|d| d.friendly_device_name.clone())
        })
        .unwrap_or_else(|| match dev.kind {
            DeviceKind::RokuEcp => "Hisense Roku TV 40H4+".to_string(),
            DeviceKind::FireTv => "Fire TV Stick".to_string(),
            DeviceKind::LgWebOs => "LG webOS TV".to_string(),
            DeviceKind::AndroidTv => "Android TV".to_string(),
        });

    let active_app = dev.active_app.as_ref().map(|app| {
        let is_home = match dev.kind {
            DeviceKind::RokuEcp => app.is_roku_home(),
            DeviceKind::FireTv => app
                .id
                .as_deref()
                .is_some_and(|id| id.contains("tv.launcher")),
            DeviceKind::LgWebOs => app
                .id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case("com.webos.app.home")),
            DeviceKind::AndroidTv => app
                .id
                .as_deref()
                .is_some_and(|id| id.contains("tvlauncher") || id.contains("launcher")),
        };
        let is_dtv = match dev.kind {
            DeviceKind::RokuEcp => app
                .id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case("tvinput.dtv")),
            DeviceKind::LgWebOs => app
                .id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case("com.webos.app.livetv")),
            DeviceKind::FireTv | DeviceKind::AndroidTv => false,
        };
        json!({
            "id": app.id,
            "name": app.name,
            "is_home": is_home,
            "is_dtv": is_dtv
        })
    });

    let active_channel = webos_snap
        .as_ref()
        .and_then(|s| s.current_channel.as_ref())
        .map(|ch| {
            json!({
                "number": ch.channel_number,
                "name": ch.channel_name,
                "id": ch.channel_id
            })
        })
        .unwrap_or(Value::Null);

    let tv_location = dev.room.clone().or_else(|| {
        dev.device_info
            .as_ref()
            .and_then(|d| d.network_name.clone())
    });

    json!({
        "active_device_id": active_device_id,
        "device_kind": dev.kind,
        "capabilities": dev.capabilities(),
        "online": dev.online,
        "power_mode": power_mode,
        "ecp_mode": ecp_mode,
        "tv_ip": dev.ip.map(|ip| ip.to_string()),
        "tv_name": tv_name,
        "tv_location": tv_location,
        "configured": configured,
        "active_app": active_app,
        "active_channel": active_channel,
        "rtt_ms": dev.last_rtt_ms.or_else(|| state.diagnostics.last_rtt_ms())
    })
}

pub async fn build_audio_payload(state: &AppState) -> Value {
    let active = state.active_device().await;
    let Some(dev) = active else {
        return json!({
            "volume": 0,
            "muted": false,
            "available": false,
            "mode": "ir_only"
        });
    };

    let mode = audio_mode_str(&dev);
    if dev.kind == DeviceKind::FireTv {
        return json!({
            "volume": 0,
            "muted": false,
            "available": false,
            "mode": mode
        });
    }

    match &dev.audio {
        Some(a) => json!({
            "volume": a.volume,
            "muted": a.muted,
            "available": true,
            "mode": mode
        }),
        None => json!({
            "volume": 0,
            "muted": false,
            "available": false,
            "mode": mode
        }),
    }
}

pub async fn build_timer_payload(state: &AppState) -> Value {
    let snap = state.sleep_timer_snapshot(None).await;
    json!({
        "device_id": snap.device_id,
        "active": snap.active,
        "remaining_secs": snap.remaining_secs,
        "minutes": snap.minutes,
        "ends_at_unix": snap.ends_at_unix
    })
}
