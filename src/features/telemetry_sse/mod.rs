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
use crate::features::discovery::{format_ecp_mode, format_power_mode};
use crate::shared::domain::rca::{DiagnosticIncident, RootCauseCode};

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
    let initial_state = build_state_payload(&state).await;
    let initial_audio = build_audio_payload(&state).await;
    let initial_timer = build_timer_payload(&state).await;

    let initial_events = vec![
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
/// - 0 ECP requests/sec when `sse_tx.receiver_count() == 0` (24/7 idle zero-wear).
/// - 1.2s polling interval when active SSE clients are connected (250ms burst after user activity).
/// - Emits JSON diffs for `state`, `audio`, and `timer`.
pub fn spawn_state_poller(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut last_state_json: Option<Value> = None;
        let mut last_audio_json: Option<Value> = None;
        let mut last_timer_json: Option<Value> = None;
        let mut ecp_limited_reported = false;

        loop {
            if state.sse_tx.receiver_count() == 0 {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(IDLE_SLEEP_MS)) => {}
                    _ = state.user_activity_notify.notified() => {}
                }
                continue;
            }

            poll_once(
                &state,
                &mut last_state_json,
                &mut last_audio_json,
                &mut last_timer_json,
                &mut ecp_limited_reported,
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

async fn poll_once(
    state: &AppState,
    last_state_json: &mut Option<Value>,
    last_audio_json: &mut Option<Value>,
    last_timer_json: &mut Option<Value>,
    ecp_limited_reported: &mut bool,
) {
    let ip_opt = state.tv.read().await.ip;
    if let Some(ip) = ip_opt {
        let started = Instant::now();
        match state.ecp.get_device_info(ip).await {
            Ok(info) => {
                let rtt_ms = started.elapsed().as_millis() as u64;
                state.diagnostics.set_last_rtt_ms(rtt_ms);

                if !info.ecp_setting_mode.is_permissive() {
                    if !*ecp_limited_reported {
                        *ecp_limited_reported = true;
                        state.record_and_emit_rca(DiagnosticIncident::ecp_permission_limited(
                            format!(
                                "<ecp-setting-mode>{}</ecp-setting-mode> reportado por {ip}.",
                                format_ecp_mode(&info.ecp_setting_mode)
                            ),
                        ));
                    }
                } else {
                    *ecp_limited_reported = false;
                }

                let active_app = state.ecp.get_active_app(ip).await.ok();
                let audio = match state.ecp.get_audio_device(ip).await {
                    Ok(a) => Some(a),
                    Err(e) if e.incident().code == RootCauseCode::EcpPermissionLimited => {
                        if !*ecp_limited_reported {
                            *ecp_limited_reported = true;
                            state.record_and_emit_rca(e.into_incident());
                        }
                        None
                    }
                    Err(_) => None,
                };

                {
                    let mut tv = state.tv.write().await;
                    tv.online = true;
                    tv.device_info = Some(info);
                    if let Some(app) = active_app {
                        tv.active_app = Some(app);
                    }
                    if let Some(a) = audio {
                        tv.audio = Some(a);
                    }
                    tv.last_seen_at = Some(Utc::now().to_rfc3339());
                }
            }
            Err(err) => {
                if err.incident().code == RootCauseCode::EcpPermissionLimited
                    && !*ecp_limited_reported
                {
                    *ecp_limited_reported = true;
                    state.record_and_emit_rca(err.into_incident());
                }
                let mut tv = state.tv.write().await;
                tv.online = false;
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
}

pub async fn build_state_payload(state: &AppState) -> Value {
    let tv = state.tv.read().await;
    let power_mode = tv
        .device_info
        .as_ref()
        .map(|d| format_power_mode(&d.power_mode))
        .unwrap_or_else(|| "Unknown".to_string());
    let ecp_mode = tv
        .device_info
        .as_ref()
        .map(|d| format_ecp_mode(&d.ecp_setting_mode))
        .unwrap_or_else(|| "unknown".to_string());
    let tv_name = tv
        .device_info
        .as_ref()
        .map(|d| d.friendly_device_name.clone())
        .unwrap_or_else(|| "Hisense Roku TV 40H4+".to_string());

    let active_app = tv.active_app.as_ref().map(|app| {
        let is_home = app.is_roku_home();
        let is_dtv = app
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

    let tv_location = tv
        .room
        .clone()
        .or_else(|| {
            tv.device_info
                .as_ref()
                .and_then(|d| d.network_name.clone())
        });

    json!({
        "online": tv.online,
        "power_mode": power_mode,
        "ecp_mode": ecp_mode,
        "tv_ip": tv.ip.map(|ip| ip.to_string()),
        "tv_name": tv_name,
        "tv_location": tv_location,
        "configured": tv.configured,
        "active_app": active_app,
        "active_channel": Value::Null,
        "rtt_ms": state.diagnostics.last_rtt_ms()
    })
}

pub async fn build_audio_payload(state: &AppState) -> Value {
    let tv = state.tv.read().await;
    match &tv.audio {
        Some(a) => json!({
            "volume": a.volume,
            "muted": a.muted,
            "available": true
        }),
        None => json!({
            "volume": 0,
            "muted": false,
            "available": false
        }),
    }
}

pub async fn build_timer_payload(state: &AppState) -> Value {
    let snap = state.sleep_timer.lock().await.snapshot();
    json!({
        "active": snap.active,
        "remaining_secs": snap.remaining_secs,
        "minutes": snap.minutes,
        "ends_at_unix": snap.ends_at_unix
    })
}
