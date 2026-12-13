use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::routing::post;
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::app_state::{AppState, DeviceRuntimeState};
use crate::features::discovery::{format_power_mode, DeviceQuery};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{DeviceInfo, DeviceKind, PowerMode, PrivateIpv4};

const FIRETV_POST_OFF_PROBE_SECS: u64 = 8;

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
    Query(query): Query<DeviceQuery>,
    Json(req): Json<PowerRequest>,
) -> Result<Json<PowerResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let action = req.action.trim().to_ascii_lowercase();

    match action.as_str() {
        "off" => {
            power_off_device_inner(&state, &dev, true).await?;
            state.notify_user_activity();
            Ok(Json(PowerResponse {
                ok: true,
                action: "off".to_string(),
                power_mode: "DisplayOff".to_string(),
                woke_via_wol: false,
            }))
        }
        "on" => match dev.kind {
            DeviceKind::RokuEcp => {
                let (_ip, mode, woke_via_wol) = smart_wake_device(&state, Some(&dev.id)).await?;
                state.notify_user_activity();
                Ok(Json(PowerResponse {
                    ok: true,
                    action: "on".to_string(),
                    power_mode: format_power_mode(&mode),
                    woke_via_wol,
                }))
            }
            DeviceKind::FireTv => {
                firetv_power_on(&state, &dev).await?;
                state.notify_user_activity();
                Ok(Json(PowerResponse {
                    ok: true,
                    action: "on".to_string(),
                    power_mode: "PowerOn".to_string(),
                    woke_via_wol: false,
                }))
            }
        },
        other => Err(DiagnosticIncident::invalid_request(
            format!("Acción de energía inválida: '{other}'"),
            "Usa { \"action\": \"on\" } o { \"action\": \"off\" } (nunca toggle Power).",
        )
        .into()),
    }
}

/// Powers off a specific device by ID (used by both `/api/power` and per-device `SleepTimer`).
pub async fn power_off_device(state: &Arc<AppState>, device_id: &str) -> Result<(), AppError> {
    let dev = state.resolve_device(Some(device_id)).await?;
    power_off_device_inner(state, &dev, true).await
}

async fn power_off_device_inner(
    state: &Arc<AppState>,
    dev: &DeviceRuntimeState,
    spawn_usb_probe: bool,
) -> Result<(), AppError> {
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    match dev.kind {
        DeviceKind::RokuEcp => {
            // Always use discrete PowerOff — never toggle Power
            state
                .ecp
                .keypress(ip, RemoteKey::PowerOff.as_ecp_str())
                .await?;
            let mut reg = state.registry.write().await;
            if let Some(d) = reg.get_mut(&dev.id) {
                d.power_mode = PowerMode::DisplayOff;
                if let Some(ref mut info) = d.device_info {
                    info.power_mode = PowerMode::DisplayOff;
                }
            }
            Ok(())
        }
        DeviceKind::FireTv => {
            let cfg = dev.firetv_config.as_ref();
            let token = cfg.and_then(|c| c.client_token.as_deref()).filter(|t| !t.trim().is_empty());
            let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);

            if token.is_none() && !adb_ready {
                let inc = DiagnosticIncident::firetv_pin_required(
                    "No hay X-Client-Token ni ADB autorizado para enviar sleep al Fire TV.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(inc.into());
            }

            let mut sent = false;
            let mut last_err: Option<AppError> = None;

            if let Some(tok) = token {
                match state.firetv.send_action(ip, tok, "sleep").await {
                    Ok(()) => sent = true,
                    Err(e) => last_err = Some(e),
                }
            }

            if adb_ready {
                if let Ok(keys) = state.storage.load_or_create_adb_keys().await {
                    match state.firetv.adb_keyevent(ip, &keys, 223).await {
                        Ok(()) => sent = true,
                        Err(e) if !sent => last_err = Some(e),
                        Err(_) => {}
                    }
                }
            }

            if !sent {
                if let Some(err) = last_err {
                    state.record_and_emit_rca(err.incident().clone().with_device_room(dev.room.clone()));
                    return Err(err);
                }
            }

            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.power_mode = PowerMode::DisplayOff;
                }
            }

            // Spawn 8s post-off probe to detect TV USB power cutoff (`FIRETV_USB_POWER_SUSPECTED`)
            if spawn_usb_probe {
                let probe_state = state.clone();
                let dev_id = dev.id.clone();
                let room = dev.room.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(FIRETV_POST_OFF_PROBE_SECS)).await;
                    let reachable = probe_state.firetv.probe_reachable(ip, 1500).await;
                    if !reachable {
                        {
                            let mut reg = probe_state.registry.write().await;
                            if let Some(d) = reg.get_mut(&dev_id) {
                                d.online = false;
                            }
                        }
                        let inc = DiagnosticIncident::firetv_usb_power_suspected(
                            &ip.to_string(),
                            format!(
                                "Sonda post-apagado ({FIRETV_POST_OFF_PROBE_SECS}s): sin respuesta TCP en :8009/:8080/:5555 para {ip}."
                            ),
                        )
                        .with_device_room(room);
                        probe_state.record_and_emit_rca(inc);
                    }
                });
            }

            Ok(())
        }
    }
}

pub async fn firetv_power_on(state: &AppState, dev: &DeviceRuntimeState) -> Result<(), AppError> {
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El Fire TV '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    let cfg = dev.firetv_config.as_ref();
    let token = cfg.and_then(|c| c.client_token.as_deref()).filter(|t| !t.trim().is_empty());
    let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);

    if token.is_none() && !adb_ready {
        let inc = DiagnosticIncident::firetv_pin_required(
            "No hay X-Client-Token ni ADB autorizado para encender el Fire TV.",
        )
        .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    // Step 1: Wake DIAL :8009 (best-effort; wakes Lightning :8080 & HDMI-CEC)
    let _ = state.firetv.wake_dial(ip).await;

    let mut woke = false;
    let mut last_err: Option<AppError> = None;

    // Step 2: Lightning :8080?action=home triggers HDMI-CEC One-Touch Play
    if let Some(tok) = token {
        match state.firetv.send_action(ip, tok, "home").await {
            Ok(()) => woke = true,
            Err(e) => last_err = Some(e),
        }
    }

    // Step 3: Optional ADB KEYCODE_WAKEUP (224) + KEYCODE_HOME (3)
    if adb_ready {
        if let Ok(keys) = state.storage.load_or_create_adb_keys().await {
            let r1 = state.firetv.adb_keyevent(ip, &keys, 224).await;
            let r2 = state.firetv.adb_keyevent(ip, &keys, 3).await;
            if r1.is_ok() || r2.is_ok() {
                woke = true;
            } else if !woke {
                last_err = r1.err().or_else(|| r2.err());
            }
        }
    }

    if !woke {
        if let Some(err) = last_err {
            state.record_and_emit_rca(err.incident().clone().with_device_room(dev.room.clone()));
            return Err(err);
        }
    }

    let mut reg = state.registry.write().await;
    if let Some(d) = reg.get_mut(&dev.id) {
        d.online = true;
        d.power_mode = PowerMode::PowerOn;
        d.last_seen_at = Some(Utc::now().to_rfc3339());
    }
    Ok(())
}

/// Smart Wake sequence for a specific Roku TV:
/// 1. Check `/query/device-info` on current IP. If reachable and already `PowerOn`, return immediately.
/// 2. If reachable in warm standby (`DisplayOff`/`Ready`/`Headless`), send discrete `PowerOn`.
/// 3. If unreachable (deep sleep Wi-Fi), send 3 bursts of WoL Magic Packets (UDP :9 & :7)
///    to `<subnet>.255` and `255.255.255.255`, then poll `/query/device-info` every 500ms
///    for up to 10s, and send discrete `PowerOn` once reachable.
pub async fn smart_wake_device(
    state: &AppState,
    device_id: Option<&str>,
) -> Result<(PrivateIpv4, PowerMode, bool), AppError> {
    let dev = state.resolve_device(device_id).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    if let Ok(info) = state.ecp.get_device_info(ip).await {
        if info.power_mode.is_on() {
            update_roku_online(state, &dev.id, info.clone()).await;
            return Ok((ip, info.power_mode, false));
        }
        state
            .ecp
            .keypress(ip, RemoteKey::PowerOn.as_ecp_str())
            .await?;
        let mut updated = info;
        updated.power_mode = PowerMode::PowerOn;
        update_roku_online(state, &dev.id, updated).await;
        return Ok((ip, PowerMode::PowerOn, false));
    }

    // TV did not respond to ECP -> Smart Wake via WoWLAN
    let mac = dev.mac.ok_or_else(|| {
        let inc = DiagnosticIncident::device_not_found(
            "La TV no responde en :8060 y no hay dirección MAC configurada para Wake-on-LAN.",
        )
        .with_device_room(dev.room.clone());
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
            update_roku_online(state, &dev.id, info.clone()).await;
            return Ok((ip, info.power_mode, true));
        }
    }

    let incident = DiagnosticIncident::tv_deep_sleep_wowlan(
        &mac.to_string(),
        format!("Se enviaron 3 ráfagas WoWLAN hacia {ip}, pero la TV no respondió tras 10 s."),
    )
    .with_device_room(dev.room.clone());
    state.record_and_emit_rca(incident.clone());
    Err(incident.into())
}

async fn update_roku_online(state: &AppState, device_id: &str, info: DeviceInfo) {
    let mut reg = state.registry.write().await;
    if let Some(d) = reg.get_mut(device_id) {
        d.power_mode = info.power_mode.clone();
        d.device_info = Some(info);
        d.online = true;
        d.last_seen_at = Some(Utc::now().to_rfc3339());
    }
}
