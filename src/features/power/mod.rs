use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::app_state::AppState;
use crate::features::discovery::format_power_mode;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{PowerMode, PrivateIpv4};

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/api/power", post(post_power))
}

#[derive(Debug, Deserialize)]
pub struct PowerRequest {
    pub action: String,
}

#[derive(Debug, Serialize)]
pub struct PowerResponse {
    pub ok: bool,
    pub action: String,
    pub power_mode: String,
    pub woke_via_wol: bool,
}

async fn post_power(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PowerRequest>,
) -> Result<Json<PowerResponse>, AppError> {
    let action = req.action.trim().to_ascii_lowercase();
    match action.as_str() {
        "off" => {
            let ip = state.current_ip().await?;
            // Always use discrete PowerOff — never toggle Power
            state
                .ecp
                .keypress(ip, RemoteKey::PowerOff.as_ecp_str())
                .await?;
            {
                let mut tv = state.tv.write().await;
                if let Some(ref mut info) = tv.device_info {
                    info.power_mode = PowerMode::DisplayOff;
                }
            }
            state.notify_user_activity();
            Ok(Json(PowerResponse {
                ok: true,
                action: "off".to_string(),
                power_mode: "DisplayOff".to_string(),
                woke_via_wol: false,
            }))
        }
        "on" => {
            let (_ip, mode, woke_via_wol) = smart_wake(&state).await?;
            state.notify_user_activity();
            Ok(Json(PowerResponse {
                ok: true,
                action: "on".to_string(),
                power_mode: format_power_mode(&mode),
                woke_via_wol,
            }))
        }
        other => Err(DiagnosticIncident::invalid_request(
            format!("Acción de energía inválida: '{other}'"),
            "Usa { \"action\": \"on\" } o { \"action\": \"off\" } (nunca toggle Power).",
        )
        .into()),
    }
}

/// Smart Wake sequence:
/// 1. Check `/query/device-info` on current IP. If reachable and already `PowerOn`, return immediately.
/// 2. If reachable in warm standby (`DisplayOff`/`Ready`/`Headless`), send discrete `PowerOn`.
/// 3. If unreachable (deep sleep Wi-Fi), send 3 bursts of WoL Magic Packets (UDP :9 & :7)
///    to `<subnet>.255` and `255.255.255.255`, then poll `/query/device-info` every 500ms
///    for up to 10s, and send discrete `PowerOn` once reachable.
pub async fn smart_wake(state: &AppState) -> Result<(PrivateIpv4, PowerMode, bool), AppError> {
    let ip = state.current_ip().await?;

    if let Ok(info) = state.ecp.get_device_info(ip).await {
        if info.power_mode.is_on() {
            update_tv_online(state, info.clone()).await;
            return Ok((ip, info.power_mode, false));
        }
        state
            .ecp
            .keypress(ip, RemoteKey::PowerOn.as_ecp_str())
            .await?;
        let mut updated = info;
        updated.power_mode = PowerMode::PowerOn;
        update_tv_online(state, updated).await;
        return Ok((ip, PowerMode::PowerOn, false));
    }

    // TV did not respond to ECP -> Smart Wake via WoWLAN
    let mac = state.current_mac().await.ok_or_else(|| {
        let inc = DiagnosticIncident::device_not_found(
            "La TV no responde en :8060 y no hay dirección MAC configurada para Wake-on-LAN.",
        );
        state.record_and_emit_rca(inc.clone());
        AppError::from(inc)
    })?;

    let broadcast = Some(ip.broadcast_24());
    for burst in 0..3 {
        if let Err(err) = state.wol.send_magic_packet(&mac, broadcast).await {
            tracing::warn!(burst, "Fallo enviando ráfaga WoL: {:?}", err);
        }
        if burst < 2 {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Ok(mut info) = state.ecp.get_device_info(ip).await {
            if !info.power_mode.is_on() {
                let _ = state.ecp.keypress(ip, RemoteKey::PowerOn.as_ecp_str()).await;
                info.power_mode = PowerMode::PowerOn;
            }
            update_tv_online(state, info.clone()).await;
            return Ok((ip, info.power_mode, true));
        }
    }

    let incident = DiagnosticIncident::tv_deep_sleep_wowlan(
        &mac.to_string(),
        format!("Se enviaron 3 ráfagas WoWLAN hacia {ip}, pero la TV no respondió tras 10 s."),
    );
    state.record_and_emit_rca(incident.clone());
    Err(incident.into())
}

async fn update_tv_online(
    state: &AppState,
    info: crate::shared::domain::tv_identity::DeviceInfo,
) {
    let mut tv = state.tv.write().await;
    tv.device_info = Some(info);
    tv.online = true;
    tv.last_seen_at = Some(Utc::now().to_rfc3339());
}
