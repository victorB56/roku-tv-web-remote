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
use crate::shared::domain::catalog::{ActiveApp, AppKind};
use crate::shared::domain::rca::{DiagnosticIncident, RootCauseCode};
use crate::shared::domain::tv_identity::{DeviceCapabilities, DeviceKind, PowerMode};

const ACTIVE_POLL_INTERVAL_MS: u64 = 1200;
const FAST_POLL_INTERVAL_MS: u64 = 250;
const IDLE_SLEEP_MS: u64 = 500;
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

/// Spawns the adaptive background StatePoller:
/// - 0 requests/sec when `sse_tx.receiver_count() == 0` (24/7 idle zero-wear).
/// - Polls only the active device (Roku ECP or Fire TV `:8080/status` + optional ADB `dumpsys`).
/// - Emits JSON diffs for `state`, `audio`, `timer`, and `devices`.
pub fn spawn_state_poller(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut last_state_json: Option<Value> = None;
        let mut last_audio_json: Option<Value> = None;
        let mut last_timer_json: Option<Value> = None;
        let mut last_devices_json: Option<Value> = None;
        let mut ecp_limited_reported = false;
        let mut vega_reported = false;
        let mut tick_count: u64 = 0;

        loop {
            if state.sse_tx.receiver_count() == 0 {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(IDLE_SLEEP_MS)) => {}
                    _ = state.user_activity_notify.notified() => {}
                }
                continue;
            }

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
    let reg = state.registry.read().await;
    let configured = reg.devices.iter().any(|d| d.configured);
    let active_device_id = reg.active_device_id.clone();

    let Some(dev) = reg.active() else {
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

    let power_mode = format_power_mode(&dev.power_mode);
    let ecp_mode = match dev.kind {
        DeviceKind::RokuEcp => dev
            .device_info
            .as_ref()
            .map(|d| format_ecp_mode(&d.ecp_setting_mode))
            .unwrap_or_else(|| "unknown".to_string()),
        DeviceKind::FireTv => "firetv_lightning".to_string(),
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
        });

    let active_app = dev.active_app.as_ref().map(|app| {
        let is_home = match dev.kind {
            DeviceKind::RokuEcp => app.is_roku_home(),
            DeviceKind::FireTv => app
                .id
                .as_deref()
                .is_some_and(|id| id.contains("tv.launcher")),
        };
        let is_dtv = dev.kind == DeviceKind::RokuEcp
            && app
                .id
                .as_deref()
                .map(|id| id.eq_ignore_ascii_case("tvinput.dtv"))
                .unwrap_or(false);
        json!({
            "id": app.id,
            "name": app.name,
            "is_home": is_home,
            "is_dtv": is_dtv
        })
    });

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
        "active_channel": Value::Null,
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
