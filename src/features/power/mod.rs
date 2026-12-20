use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::routing::post;
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::app_state::{AppState, DeviceRuntimeState};
use crate::features::discovery::{format_power_mode, DeviceQuery};
use crate::features::telemetry_sse::build_state_payload;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{
    DeviceInfo, DeviceKind, LgWebOsConfig, PowerMode, PrivateIpv4,
};

const FIRETV_POST_OFF_PROBE_SECS: u64 = 8;
const WEBOS_WAKE_TIMEOUT_SECS: u64 = 15;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/power", post(post_power))
        .route("/api/power/screen", post(post_power_screen))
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
            DeviceKind::LgWebOs => {
                let (_ip, mode, woke_via_wol) = webos_smart_wake(&state, Some(&dev.id)).await?;
                state.notify_user_activity();
                Ok(Json(PowerResponse {
                    ok: true,
                    action: "on".to_string(),
                    power_mode: format_power_mode(&mode),
                    woke_via_wol,
                }))
            }
            DeviceKind::AndroidTv => {
                let ip = dev.ip.ok_or_else(|| {
                    AppError::from(DiagnosticIncident::device_not_found(format!(
                        "El dispositivo '{}' no tiene IP configurada.",
                        dev.id
                    )))
                })?;
                let mut woke_via_wol = false;
                if let Some(mac) = dev.mac {
                    let _ = state.wol.send_magic_packet(&mac, Some(ip.broadcast_24())).await;
                    woke_via_wol = true;
                }
                if let Some(cfg) = dev.androidtv_config.as_ref().filter(|c| c.paired) {
                    let _ = state
                        .androidtv
                        .send_key(ip, cfg.control_port, RemoteKey::PowerOn)
                        .await;
                }
                state.notify_user_activity();
                Ok(Json(PowerResponse {
                    ok: true,
                    action: "on".to_string(),
                    power_mode: "PowerOn".to_string(),
                    woke_via_wol,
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

async fn post_power_screen(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<PowerRequest>,
) -> Result<Json<PowerResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    if dev.kind != DeviceKind::LgWebOs {
        let label = match dev.kind {
            DeviceKind::RokuEcp => "Roku TV",
            DeviceKind::FireTv => "Fire TV Stick",
            DeviceKind::LgWebOs => "LG webOS TV",
            DeviceKind::AndroidTv => "Android TV",
        };
        let inc = DiagnosticIncident::feature_unsupported_for_device(
            "Modo Solo Audio (apagar pantalla)",
            label,
        )
        .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;
    let cfg = require_paired_webos_cfg(&state, &dev)?;

    let action = req.action.trim().to_ascii_lowercase();
    let new_mode = match action.as_str() {
        "off" => {
            if let Err(err) = state.webos.turn_off_screen(ip, cfg).await {
                state.record_and_emit_rca(
                    err.incident().clone().with_device_room(dev.room.clone()),
                );
                return Err(err);
            }
            PowerMode::Headless
        }
        "on" => {
            if let Err(err) = state.webos.turn_on_screen(ip, cfg).await {
                state.record_and_emit_rca(
                    err.incident().clone().with_device_room(dev.room.clone()),
                );
                return Err(err);
            }
            PowerMode::PowerOn
        }
        other => {
            return Err(DiagnosticIncident::invalid_request(
                format!("Acción de pantalla inválida: '{other}'"),
                "Usa { \"action\": \"off\" } o { \"action\": \"on\" }.",
            )
            .into());
        }
    };

    {
        let mut reg = state.registry.write().await;
        if let Some(d) = reg.get_mut(&dev.id) {
            d.online = true;
            d.power_mode = new_mode.clone();
            d.last_seen_at = Some(Utc::now().to_rfc3339());
        }
    }
    let sse_state = build_state_payload(&state).await;
    state.emit_sse("state", sse_state);
    state.notify_user_activity();

    Ok(Json(PowerResponse {
        ok: true,
        action,
        power_mode: format_power_mode(&new_mode),
        woke_via_wol: false,
    }))
}

fn require_paired_webos_cfg<'a>(
    state: &AppState,
    dev: &'a DeviceRuntimeState,
) -> Result<&'a LgWebOsConfig, AppError> {
    match dev.webos_config.as_ref() {
        Some(cfg) if cfg.has_client_key() => Ok(cfg),
        _ => {
            let inc = DiagnosticIncident::webos_pairing_required(format!(
                "La TV LG '{}' no tiene client-key vinculado para comandos de energía.",
                dev.id
            ))
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            Err(inc.into())
        }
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
        DeviceKind::LgWebOs => {
            let cfg = require_paired_webos_cfg(state, dev)?;
            if let Err(err) = state.webos.turn_off(ip, cfg).await {
                state.record_and_emit_rca(
                    err.incident().clone().with_device_room(dev.room.clone()),
                );
                return Err(err);
            }
            state.webos.disconnect(ip).await;
            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.power_mode = PowerMode::DisplayOff;
                }
            }
            let sse_state = build_state_payload(state).await;
            state.emit_sse("state", sse_state);
            Ok(())
        }
        DeviceKind::AndroidTv => {
            let cfg = dev.androidtv_config.as_ref().filter(|c| c.paired).ok_or_else(|| {
                let inc = DiagnosticIncident::androidtv_pairing_required(
                    "Vincula primero tu Android TV / Izzi TV para poder apagarlo.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                AppError::from(inc)
            })?;
            state
                .androidtv
                .send_key(ip, cfg.control_port, RemoteKey::PowerOff)
                .await?;
            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.power_mode = PowerMode::DisplayOff;
                }
            }
            let sse_state = build_state_payload(state).await;
            state.emit_sse("state", sse_state);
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

/// Smart Wake sequence for LG webOS TV:
/// 1. If the TV is already in Screen Off (`Headless`) or reachable on `:3001`/`:3000`, invoke
///    `turnOnScreen` / `ensure_subscribed` and return in `<50 ms`.
/// 2. Otherwise send 3 bursts of UDP Magic Packets (`:9` / `:7`) spaced 250 ms apart to `ip.broadcast_24()`
///    and `255.255.255.255`.
/// 3. Poll `:3001`/`:3000` every 500 ms up to 12 seconds; reconnect SSAP with `client-key` once awake.
/// 4. If still unreachable after 12 s, emit `WEBOS_MOBILE_TV_ON_DISABLED` (HTTP 503).
pub async fn webos_smart_wake(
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

    let cfg = dev.webos_config.clone().unwrap_or_default();

    // Fast path 1: TV is in Screen Off (Audio-Only / Headless) with active session
    let snap = state.webos.get_telemetry_snapshot(ip).await;
    let in_screen_off = dev.power_mode == PowerMode::Headless
        || snap
            .as_ref()
            .and_then(|s| s.power_mode.as_ref())
            .is_some_and(|m| *m == PowerMode::Headless);
    if in_screen_off && cfg.has_client_key() && state.webos.turn_on_screen(ip, &cfg).await.is_ok() {
        update_webos_online(state, &dev.id, None).await;
        return Ok((ip, PowerMode::PowerOn, false));
    }

    // Fast path 2: Already truly awake (verified via authenticated SSAP session, NOT raw TCP!)
    // Modern LG webOS keeps TCP :3001/:3000 open in Active Standby while closing WebSocket
    // registration with `1008 Try Again Later (EWS)`. Only skip WoL if SSAP actually registers
    // and reports a non-standby power state.
    if cfg.has_client_key() {
        if let Ok(live_snap) = state.webos.ensure_subscribed(ip, &cfg).await {
            if live_snap.connected && live_snap.power_mode != Some(PowerMode::DisplayOff) {
                if live_snap.power_mode == Some(PowerMode::Headless) {
                    let _ = state.webos.turn_on_screen(ip, &cfg).await;
                }
                let port_ssl = (live_snap.port != 0).then_some((live_snap.port, live_snap.use_ssl));
                update_webos_online(state, &dev.id, port_ssl).await;
                return Ok((ip, PowerMode::PowerOn, false));
            }
            // TV reported DisplayOff / Active Standby — disconnect before sending WoL
            state.webos.disconnect(ip).await;
        }
    }

    // Deep standby / Active Standby path: Wake-on-LAN / Mobile TV On
    let mac = match dev.mac {
        Some(m) => m,
        None => match state.lan.arp_lookup_by_ip(ip).await {
            Ok(Some(m)) => m,
            _ => {
                let inc = DiagnosticIncident::webos_mobile_tv_on_disabled(
                    &ip.to_string(),
                    "La TV LG está apagada y no hay dirección MAC guardada para enviar Wake-on-LAN.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(AppError::from(inc));
            }
        },
    };

    let broadcast = Some(ip.broadcast_24());
    for burst in 0..3 {
        if let Err(err) = state.wol.send_magic_packet(&mac, broadcast).await {
            tracing::warn!(burst, "Fallo enviando ráfaga WoL LG webOS: {:?}", err);
        }
        if burst < 2 {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    let deadline = Instant::now() + Duration::from_secs(WEBOS_WAKE_TIMEOUT_SECS);
    let mut attempt: u32 = 0;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(750)).await;
        attempt += 1;

        // Re-send a WoL Magic Packet every ~3s in case the Wi-Fi NIC was transitioning into standby
        if attempt.is_multiple_of(4) {
            let _ = state.wol.send_magic_packet(&mac, broadcast).await;
        }

        if cfg.has_client_key() {
            if let Ok(live_snap) = state.webos.ensure_subscribed(ip, &cfg).await {
                if live_snap.connected && live_snap.power_mode != Some(PowerMode::DisplayOff) {
                    if live_snap.power_mode == Some(PowerMode::Headless) {
                        let _ = state.webos.turn_on_screen(ip, &cfg).await;
                    }
                    let port_ssl =
                        (live_snap.port != 0).then_some((live_snap.port, live_snap.use_ssl));
                    update_webos_online(state, &dev.id, port_ssl).await;
                    return Ok((ip, PowerMode::PowerOn, true));
                }
                state.webos.disconnect(ip).await;
            }
        } else if let Some((port, use_ssl)) = state.webos.probe_port(ip, 450).await {
            update_webos_online(state, &dev.id, Some((port, use_ssl))).await;
            return Ok((ip, PowerMode::PowerOn, true));
        }
    }

    let incident = DiagnosticIncident::webos_mobile_tv_on_disabled(
        &ip.to_string(),
        format!(
            "Se enviaron 3 ráfagas Magic Packet WoL a {mac} ({ip}), pero la TV LG no respondió en :3001/:3000 tras {WEBOS_WAKE_TIMEOUT_SECS} s."
        ),
    )
    .with_device_room(dev.room.clone());
    state.record_and_emit_rca(incident.clone());
    Err(incident.into())
}

async fn update_webos_online(state: &AppState, device_id: &str, port_ssl: Option<(u16, bool)>) {
    {
        let mut reg = state.registry.write().await;
        if let Some(d) = reg.get_mut(device_id) {
            d.online = true;
            d.power_mode = PowerMode::PowerOn;
            d.last_seen_at = Some(Utc::now().to_rfc3339());
            if let Some((port, use_ssl)) = port_ssl {
                let cfg = d.webos_config.get_or_insert_with(LgWebOsConfig::default);
                cfg.port = port;
                cfg.use_ssl = use_ssl;
            }
        }
    }
    let sse_state = build_state_payload(state).await;
    state.emit_sse("state", sse_state);
}
