use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::app_state::{AppState, DeviceRuntimeState};
use crate::features::discovery::DeviceQuery;
use crate::shared::domain::rca::{AppError, DiagnosticIncident, RootCauseCode};
use crate::shared::domain::remote_keys::{encode_text_to_lit_keys, RemoteKey};
use crate::shared::domain::tv_identity::{DeviceKind, LgWebOsConfig, PrivateIpv4};
use crate::shared::ports::WebOsPointerEvent;

pub const KEY_HOLD_WATCHDOG_MS: u64 = 2500;
const WEBOS_KEY_HOLD_REPEAT_MS: u64 = 110;
const LIT_CHAR_DELAY_MS: u64 = 70;
const SEARCH_OPEN_DELAY_MS: u64 = 750;
const FIRETV_SEARCH_OPEN_DELAY_MS: u64 = 600;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/keypress/{key}", post(post_keypress))
        .route("/api/keydown/{key}", post(post_keydown))
        .route("/api/keyup/{key}", post(post_keyup))
        .route("/api/pointer", post(post_pointer))
        .route("/api/pointer/ws", get(get_pointer_ws))
        .route("/api/text", post(post_text))
        .route("/api/search", post(post_search))
}

#[derive(Debug, Serialize)]
pub struct KeyResponse {
    pub ok: bool,
    pub key: String,
}

#[derive(Debug, Serialize)]
pub struct KeyDownResponse {
    pub ok: bool,
    pub key: String,
    pub watchdog_ms: u64,
}

#[derive(Debug, Deserialize)]
pub struct TextRequest {
    pub text: String,
    #[serde(default)]
    pub replace: bool,
}

#[derive(Debug, Serialize)]
pub struct PointerResponse {
    pub ok: bool,
}

#[derive(Debug, Serialize)]
pub struct TextResponse {
    pub ok: bool,
    pub chars_sent: usize,
}

#[derive(Debug, Deserialize)]
pub struct SearchRequest {
    pub query: String,
}

#[derive(Debug, Serialize)]
pub struct SearchResponse {
    pub ok: bool,
    pub query: String,
}

/// Maps a `RemoteKey` to Fire TV Lightning `:8080` action name when applicable.
pub fn remote_key_to_firetv_action(key: RemoteKey) -> Option<&'static str> {
    match key {
        RemoteKey::Up => Some("dpad_up"),
        RemoteKey::Down => Some("dpad_down"),
        RemoteKey::Left => Some("dpad_left"),
        RemoteKey::Right => Some("dpad_right"),
        RemoteKey::Select | RemoteKey::Enter => Some("select"),
        RemoteKey::Home => Some("home"),
        RemoteKey::Back => Some("back"),
        RemoteKey::Info => Some("menu"),
        RemoteKey::PowerOff => Some("sleep"),
        RemoteKey::PowerOn => Some("home"),
        _ => None,
    }
}

/// Maps a `RemoteKey` to Android Leanback ADB `input keyevent` code.
pub fn remote_key_to_adb_keycode(key: RemoteKey) -> Option<u32> {
    match key {
        RemoteKey::Up => Some(19),
        RemoteKey::Down => Some(20),
        RemoteKey::Left => Some(21),
        RemoteKey::Right => Some(22),
        RemoteKey::Select | RemoteKey::Enter => Some(23),
        RemoteKey::Home => Some(3),
        RemoteKey::Back => Some(4),
        RemoteKey::Info => Some(82),
        RemoteKey::Play => Some(85),
        RemoteKey::Pause => Some(127),
        RemoteKey::MediaPlay => Some(126),
        RemoteKey::Rev | RemoteKey::InstantReplay => Some(89),
        RemoteKey::Fwd => Some(90),
        RemoteKey::Backspace => Some(67),
        RemoteKey::Search => Some(84),
        RemoteKey::VolumeUp => Some(24),
        RemoteKey::VolumeDown => Some(25),
        RemoteKey::VolumeMute => Some(164),
        RemoteKey::PowerOff => Some(223),
        RemoteKey::PowerOn => Some(224),
        _ => None,
    }
}

/// Dispatches a single keypress to Roku ECP, Fire TV (Lightning `:8080` / ADB `:5555`), or LG webOS SSAP.
pub async fn send_keypress_to_device(
    state: &AppState,
    dev: &DeviceRuntimeState,
    key: RemoteKey,
) -> Result<(), AppError> {
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    match dev.kind {
        DeviceKind::RokuEcp => {
            let ecp_key = match key {
                RemoteKey::Pause | RemoteKey::MediaPlay => "Play",
                _ => key.as_ecp_str(),
            };
            state.ecp.keypress(ip, ecp_key).await
        }
        DeviceKind::FireTv => send_firetv_keypress(state, dev, ip, key).await,
        DeviceKind::LgWebOs => send_webos_keypress(state, dev, ip, key).await,
        DeviceKind::AndroidTv => {
            let port = require_androidtv_port(state, dev)?;
            state.androidtv.send_key(ip, port, key).await
        }
    }
}

fn require_androidtv_port(state: &AppState, dev: &DeviceRuntimeState) -> Result<u16, AppError> {
    match dev.androidtv_config.as_ref() {
        Some(cfg) if cfg.paired => Ok(cfg.control_port),
        _ => {
            let inc = DiagnosticIncident::androidtv_pairing_required(format!(
                "El dispositivo Android TV '{}' requiere vinculación por código de 6 caracteres.",
                dev.id
            ))
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            Err(inc.into())
        }
    }
}

fn require_webos_cfg<'a>(
    state: &AppState,
    dev: &'a DeviceRuntimeState,
) -> Result<&'a LgWebOsConfig, AppError> {
    match dev.webos_config.as_ref() {
        Some(cfg) if cfg.has_client_key() => Ok(cfg),
        _ => {
            let inc = DiagnosticIncident::webos_pairing_required(format!(
                "La TV LG '{}' requiere vinculación (client-key) para enviar comandos.",
                dev.id
            ))
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            Err(inc.into())
        }
    }
}

/// Maps a `RemoteKey` to an LG webOS Magic Remote pointer-socket button name when applicable.
pub fn remote_key_to_webos_button(key: RemoteKey) -> Option<&'static str> {
    match key {
        RemoteKey::Up => Some("UP"),
        RemoteKey::Down => Some("DOWN"),
        RemoteKey::Left => Some("LEFT"),
        RemoteKey::Right => Some("RIGHT"),
        RemoteKey::Select => Some("ENTER"),
        RemoteKey::Back => Some("BACK"),
        RemoteKey::Home => Some("HOME"),
        // Modern LG webOS (`getPointerInputSocket`) maps the Magic Remote gear / Quick Settings
        // button to `MENU` (`QMENU` is ignored by modern webOS networkinput).
        RemoteKey::Info => Some("MENU"),
        RemoteKey::ChannelUp => Some("CHANNELUP"),
        RemoteKey::ChannelDown => Some("CHANNELDOWN"),
        RemoteKey::VolumeUp => Some("VOLUMEUP"),
        RemoteKey::VolumeDown => Some("VOLUMEDOWN"),
        RemoteKey::VolumeMute => Some("MUTE"),
        RemoteKey::InstantReplay => Some("LEFT"),
        _ => None,
    }
}

fn webos_media_toggle_map() -> &'static StdMutex<HashMap<String, bool>> {
    static MAP: OnceLock<StdMutex<HashMap<String, bool>>> = OnceLock::new();
    MAP.get_or_init(|| StdMutex::new(HashMap::new()))
}

async fn dispatch_webos_media_dual(
    state: &AppState,
    ip: PrivateIpv4,
    cfg: &LgWebOsConfig,
    ssap_cmd: &str,
    pointer_btn: &str,
) -> Result<(), AppError> {
    // Send BOTH the Magic Remote hardware button (required by YouTube/Netflix/Disney+ on webOS)
    // AND the SSAP media.controls command (for native player/HDMI-CEC). Both are strictly discrete
    // and idempotent (`PAUSE` never unpauses; `PLAY` never pauses).
    let btn_res = state.webos.send_button(ip, cfg, pointer_btn).await;
    let ssap_res = state.webos.media_command(ip, cfg, ssap_cmd).await;
    match (btn_res, ssap_res) {
        (Ok(()), _) | (_, Ok(())) => Ok(()),
        (Err(e), Err(_)) => Err(e),
    }
}

async fn send_webos_keypress(
    state: &AppState,
    dev: &DeviceRuntimeState,
    ip: PrivateIpv4,
    key: RemoteKey,
) -> Result<(), AppError> {
    let cfg = require_webos_cfg(state, dev)?;

    let res = match key {
        RemoteKey::Play => {
            // Smart Play/Pause toggle for single `⏯` button / mini-bar / Spacebar:
            // Starts by pausing (most common intent when video is playing), then alternates.
            let should_pause = {
                let mut map = webos_media_toggle_map()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let currently_paused = map.get(&dev.id).copied().unwrap_or(false);
                let next_paused = !currently_paused;
                map.insert(dev.id.clone(), next_paused);
                next_paused
            };
            if should_pause {
                dispatch_webos_media_dual(state, ip, cfg, "pause", "PAUSE").await
            } else {
                dispatch_webos_media_dual(state, ip, cfg, "play", "PLAY").await
            }
        }
        RemoteKey::Pause => {
            if let Ok(mut map) = webos_media_toggle_map().lock() {
                map.insert(dev.id.clone(), true);
            }
            dispatch_webos_media_dual(state, ip, cfg, "pause", "PAUSE").await
        }
        RemoteKey::MediaPlay => {
            if let Ok(mut map) = webos_media_toggle_map().lock() {
                map.insert(dev.id.clone(), false);
            }
            dispatch_webos_media_dual(state, ip, cfg, "play", "PLAY").await
        }
        RemoteKey::Rev => dispatch_webos_media_dual(state, ip, cfg, "rewind", "REWIND").await,
        RemoteKey::Fwd => {
            dispatch_webos_media_dual(state, ip, cfg, "fastForward", "FASTFORWARD").await
        }
        RemoteKey::Backspace => state.webos.delete_characters(ip, cfg, 1).await,
        RemoteKey::Enter => match state.webos.send_enter_key(ip, cfg).await {
            Ok(()) => Ok(()),
            Err(_) => state.webos.send_button(ip, cfg, "ENTER").await,
        },
        RemoteKey::Info => match state.webos.send_button(ip, cfg, "MENU").await {
            Ok(()) => Ok(()),
            Err(err)
                if matches!(
                    err.incident().code,
                    RootCauseCode::WebOsPairingRequired
                        | RootCauseCode::WebOsTlsHandshakeFailed
                ) =>
            {
                Err(err)
            }
            Err(_) => {
                state
                    .webos
                    .launch_app(ip, cfg, "com.palm.app.settings", None)
                    .await
            }
        },
        RemoteKey::Search => state
            .webos
            .launch_app(ip, cfg, "com.webos.app.unifiedsearch", None)
            .await,
        RemoteKey::PowerOff => state.webos.turn_off(ip, cfg).await,
        RemoteKey::PowerOn => state.webos.turn_on_screen(ip, cfg).await,
        RemoteKey::InputHDMI1 => state.webos.switch_input(ip, cfg, "HDMI_1").await,
        RemoteKey::InputHDMI2 => state.webos.switch_input(ip, cfg, "HDMI_2").await,
        RemoteKey::InputHDMI3 => state.webos.switch_input(ip, cfg, "HDMI_3").await,
        RemoteKey::InputHDMI4 => state.webos.switch_input(ip, cfg, "HDMI_4").await,
        RemoteKey::InputAV1 => state.webos.switch_input(ip, cfg, "AV_1").await,
        RemoteKey::InputTuner => state
            .webos
            .launch_app(ip, cfg, "com.webos.app.livetv", None)
            .await,
        other => {
            if let Some(btn) = remote_key_to_webos_button(other) {
                state.webos.send_button(ip, cfg, btn).await
            } else {
                Err(DiagnosticIncident::feature_unsupported_for_device(
                    other.as_ecp_str(),
                    "LG webOS TV",
                )
                .with_device_room(dev.room.clone())
                .into())
            }
        }
    };

    if let Err(ref err) = res {
        state.record_and_emit_rca(err.incident().clone().with_device_room(dev.room.clone()));
    }
    res
}

async fn send_firetv_keypress(
    state: &AppState,
    dev: &DeviceRuntimeState,
    ip: PrivateIpv4,
    key: RemoteKey,
) -> Result<(), AppError> {
    let cfg = dev.firetv_config.as_ref();
    let token = cfg
        .and_then(|c| c.client_token.as_deref())
        .filter(|t| !t.trim().is_empty());
    let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);
    let cec_volume = cfg.is_some_and(|c| c.cec_volume_enabled);

    // Channel up/down is Roku ATSC only
    if matches!(key, RemoteKey::ChannelUp | RemoteKey::ChannelDown) {
        let inc = DiagnosticIncident::feature_unsupported_for_device(
            "Sintonizador de canales ATSC",
            "Fire TV Stick",
        )
        .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    // Volume keys on Fire TV require ADB + CEC/BT enabled
    if matches!(
        key,
        RemoteKey::VolumeUp | RemoteKey::VolumeDown | RemoteKey::VolumeMute
    ) {
        if adb_ready && cec_volume {
            let keys = state.storage.load_or_create_adb_keys().await?;
            let code = remote_key_to_adb_keycode(key).unwrap();
            return state.firetv.adb_keyevent(ip, &keys, code).await;
        }
        let inc = DiagnosticIncident::firetv_volume_unsupported(format!(
            "Tecla {} bloqueada en Fire TV (adb_ready={adb_ready}, cec_volume={cec_volume}).",
            key.as_ecp_str()
        ))
        .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    if token.is_none() && !adb_ready {
        let inc = DiagnosticIncident::firetv_pin_required(
            "El Fire TV Stick requiere emparejamiento por PIN (:8080) o ADB autorizado (:5555).",
        )
        .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    // Primary path: Lightning :8080
    if let Some(tok) = token {
        match key {
            RemoteKey::Play | RemoteKey::Pause | RemoteKey::MediaPlay => {
                return state.firetv.media_play(ip, tok).await
            }
            RemoteKey::InstantReplay => {
                return state.firetv.media_scan(ip, tok, "backward", 10, 1).await
            }
            RemoteKey::Rev => return state.firetv.media_scan(ip, tok, "backward", 30, 2).await,
            RemoteKey::Fwd => return state.firetv.media_scan(ip, tok, "forward", 30, 2).await,
            RemoteKey::PowerOn => {
                let _ = state.firetv.wake_dial(ip).await;
                return state.firetv.send_action(ip, tok, "home").await;
            }
            RemoteKey::Backspace => {
                if adb_ready {
                    let keys = state.storage.load_or_create_adb_keys().await?;
                    return state.firetv.adb_keyevent(ip, &keys, 67).await;
                }
                return state.firetv.send_action(ip, tok, "back").await;
            }
            RemoteKey::Search => {
                if adb_ready {
                    let keys = state.storage.load_or_create_adb_keys().await?;
                    return state.firetv.adb_keyevent(ip, &keys, 84).await;
                }
                let inc = DiagnosticIncident::feature_unsupported_for_device(
                    "Búsqueda global por tecla Search",
                    "Fire TV Stick (sin ADB)",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(inc.into());
            }
            other => {
                if let Some(action) = remote_key_to_firetv_action(other) {
                    return state.firetv.send_action(ip, tok, action).await;
                }
            }
        }
    }

    // Secondary / ADB-only path
    if adb_ready {
        if let Some(code) = remote_key_to_adb_keycode(key) {
            let keys = state.storage.load_or_create_adb_keys().await?;
            return state.firetv.adb_keyevent(ip, &keys, code).await;
        }
    }

    Err(DiagnosticIncident::feature_unsupported_for_device(
        key.as_ecp_str(),
        "Fire TV Stick",
    )
    .with_device_room(dev.room.clone())
    .into())
}

async fn send_keyup_to_device(
    state: &AppState,
    dev: &DeviceRuntimeState,
    key: RemoteKey,
) -> Result<(), AppError> {
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    match dev.kind {
        DeviceKind::RokuEcp => state.ecp.keyup(ip, key.as_ecp_str()).await,
        DeviceKind::FireTv => {
            if let Some(tok) = dev
                .firetv_config
                .as_ref()
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty())
            {
                if let Some(action) = remote_key_to_firetv_action(key) {
                    return state.firetv.send_key_action(ip, tok, action, "keyUp").await;
                }
            }
            Ok(())
        }
        DeviceKind::LgWebOs => {
            // LG webOS key-hold is driven by the cancellable repeat task; cancelling the token stops it cleanly.
            Ok(())
        }
        DeviceKind::AndroidTv => {
            let port = require_androidtv_port(state, dev)?;
            state.androidtv.key_up(ip, port, key).await
        }
    }
}

async fn post_keypress(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Path(raw_key): Path<String>,
) -> Result<Json<KeyResponse>, AppError> {
    let key = RemoteKey::parse(&raw_key)?;
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    send_keypress_to_device(&state, &dev, key).await?;
    state.notify_user_activity();
    Ok(Json(KeyResponse {
        ok: true,
        key: key.as_ecp_str().to_string(),
    }))
}

async fn post_keydown(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Path(raw_key): Path<String>,
) -> Result<Json<KeyDownResponse>, AppError> {
    let key = RemoteKey::parse(&raw_key)?;
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;
    let ecp_key = key.as_ecp_str();

    // Cancel any previous watchdog and release previous held key if different
    let prev_to_release = {
        let mut hold = state.key_hold.lock().await;
        if let Some(prev_token) = hold.cancel_token.take() {
            prev_token.cancel();
        }
        let prev_key = hold.held_key.take();
        let prev_dev_id = hold.device_id.take();
        prev_key
            .filter(|&k| k != key || prev_dev_id.as_deref() != Some(dev.id.as_str()))
            .map(|k| (prev_dev_id, k))
    };
    if let Some((prev_dev_id, prev_key)) = prev_to_release {
        if let Ok(prev_dev) = state.resolve_device(prev_dev_id.as_deref()).await {
            let _ = send_keyup_to_device(&state, &prev_dev, prev_key).await;
        }
    }

    match dev.kind {
        DeviceKind::RokuEcp => {
            state.ecp.keydown(ip, ecp_key).await?;
        }
        DeviceKind::FireTv => {
            let token = dev
                .firetv_config
                .as_ref()
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty());
            if let Some(tok) = token {
                if let Some(action) = remote_key_to_firetv_action(key) {
                    state
                        .firetv
                        .send_key_action(ip, tok, action, "keyDown")
                        .await?;
                } else {
                    send_firetv_keypress(&state, &dev, ip, key).await?;
                }
            } else {
                send_firetv_keypress(&state, &dev, ip, key).await?;
            }
        }
        DeviceKind::LgWebOs => {
            send_webos_keypress(&state, &dev, ip, key).await?;
        }
        DeviceKind::AndroidTv => {
            let port = require_androidtv_port(&state, &dev)?;
            state.androidtv.key_down(ip, port, key).await?;
        }
    }

    let token = CancellationToken::new();
    let held_dev_id = dev.id.clone();
    {
        let mut hold = state.key_hold.lock().await;
        hold.device_id = Some(held_dev_id.clone());
        hold.held_key = Some(key);
        hold.cancel_token = Some(token.clone());
    }

    // For LG webOS, drive controlled 110ms repeat pulses bound to the same CancellationToken
    if dev.kind == DeviceKind::LgWebOs {
        let repeat_state = state.clone();
        let repeat_dev = dev.clone();
        let repeat_token = token.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(WEBOS_KEY_HOLD_REPEAT_MS));
            interval.tick().await; // first tick is immediate; initial press already sent
            loop {
                tokio::select! {
                    _ = repeat_token.cancelled() => break,
                    _ = interval.tick() => {
                        if send_webos_keypress(&repeat_state, &repeat_dev, ip, key).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }

    // Spawn 2.5s KeyHoldWatchdog (preserved for Roku, Fire TV, and LG webOS)
    let watchdog_state = state.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = token.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(KEY_HOLD_WATCHDOG_MS)) => {
                let should_cut = {
                    let mut hold = watchdog_state.key_hold.lock().await;
                    if hold.held_key == Some(key) && hold.device_id.as_deref() == Some(held_dev_id.as_str()) {
                        if let Some(tok) = hold.cancel_token.take() {
                            tok.cancel();
                        }
                        hold.held_key = None;
                        hold.device_id = None;
                        true
                    } else {
                        false
                    }
                };
                if should_cut {
                    if let Ok(target_dev) = watchdog_state.resolve_device(Some(&held_dev_id)).await {
                        let _ = send_keyup_to_device(&watchdog_state, &target_dev, key).await;
                        watchdog_state.record_and_emit_rca(
                            DiagnosticIncident::key_hold_watchdog_cut(
                                key.as_ecp_str(),
                                KEY_HOLD_WATCHDOG_MS,
                            )
                            .with_device_room(target_dev.room),
                        );
                    }
                }
            }
        }
    });

    state.notify_user_activity();
    Ok(Json(KeyDownResponse {
        ok: true,
        key: ecp_key.to_string(),
        watchdog_ms: KEY_HOLD_WATCHDOG_MS,
    }))
}

async fn post_keyup(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Path(raw_key): Path<String>,
) -> Result<Json<KeyResponse>, AppError> {
    let key = RemoteKey::parse(&raw_key)?;
    let dev = state.resolve_device(query.device_id.as_deref()).await?;

    {
        let mut hold = state.key_hold.lock().await;
        if let Some(token) = hold.cancel_token.take() {
            token.cancel();
        }
        hold.held_key = None;
        hold.device_id = None;
    }

    send_keyup_to_device(&state, &dev, key).await?;
    state.notify_user_activity();
    Ok(Json(KeyResponse {
        ok: true,
        key: key.as_ecp_str().to_string(),
    }))
}

fn clamp_pointer_event(event: WebOsPointerEvent) -> WebOsPointerEvent {
    match event {
        WebOsPointerEvent::Move { dx, dy, down } => WebOsPointerEvent::Move {
            dx: dx.round().clamp(-127.0, 127.0),
            dy: dy.round().clamp(-127.0, 127.0),
            down,
        },
        WebOsPointerEvent::Scroll { dx, dy } => WebOsPointerEvent::Scroll {
            dx: dx.round().clamp(-127.0, 127.0),
            dy: dy.round().clamp(-127.0, 127.0),
        },
        WebOsPointerEvent::Click => WebOsPointerEvent::Click,
        WebOsPointerEvent::Button { name } => WebOsPointerEvent::Button { name },
    }
}

fn validate_webos_pointer_device(
    state: &AppState,
    dev: &DeviceRuntimeState,
) -> Result<(PrivateIpv4, LgWebOsConfig), AppError> {
    if dev.kind != DeviceKind::LgWebOs {
        let label = match dev.kind {
            DeviceKind::RokuEcp => "Roku TV",
            DeviceKind::FireTv => "Fire TV Stick",
            DeviceKind::LgWebOs => "LG webOS TV",
            DeviceKind::AndroidTv => "Android TV",
        };
        let inc = DiagnosticIncident::feature_unsupported_for_device(
            "Cursor Magic Remote (puntero)",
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
    let cfg = require_webos_cfg(state, dev)?.clone();
    Ok((ip, cfg))
}

async fn post_pointer(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(event): Json<WebOsPointerEvent>,
) -> Result<Json<PointerResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let (ip, cfg) = validate_webos_pointer_device(&state, &dev)?;
    let clamped = clamp_pointer_event(event);
    if let Err(err) = state.webos.send_pointer(ip, &cfg, clamped).await {
        state.record_and_emit_rca(err.incident().clone().with_device_room(dev.room.clone()));
        return Err(err);
    }
    state.notify_user_activity();
    Ok(Json(PointerResponse { ok: true }))
}

async fn get_pointer_ws(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let (ip, cfg) = validate_webos_pointer_device(&state, &dev)?;
    let ws_state = state.clone();
    let room = dev.room.clone();
    Ok(ws.on_upgrade(move |socket| handle_pointer_ws(socket, ws_state, ip, cfg, room)))
}

async fn handle_pointer_ws(
    mut socket: WebSocket,
    state: Arc<AppState>,
    ip: PrivateIpv4,
    cfg: LgWebOsConfig,
    room: Option<String>,
) {
    while let Some(msg_res) = socket.recv().await {
        match msg_res {
            Ok(Message::Text(text)) => {
                if let Ok(evt) = serde_json::from_str::<WebOsPointerEvent>(text.as_str()) {
                    let clamped = clamp_pointer_event(evt);
                    if let Err(err) = state.webos.send_pointer(ip, &cfg, clamped).await {
                        tracing::debug!(%ip, "Pointer WS send error: {:?}", err);
                        state.record_and_emit_rca(
                            err.incident().clone().with_device_room(room.clone()),
                        );
                        let _ = socket
                            .send(Message::Text(
                                serde_json::json!({
                                    "ok": false,
                                    "code": err.incident().code,
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Ok(Message::Close(_)) | Err(_) => break,
            _ => {}
        }
    }
    state.notify_user_activity();
}

async fn post_text(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<TextRequest>,
) -> Result<Json<TextResponse>, AppError> {
    if req.text.is_empty() {
        return Ok(Json(TextResponse {
            ok: true,
            chars_sent: 0,
        }));
    }
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    match dev.kind {
        DeviceKind::RokuEcp => {
            let lit_keys = encode_text_to_lit_keys(&req.text);
            let total = lit_keys.len();
            for (idx, lit_key) in lit_keys.iter().enumerate() {
                state.ecp.keypress(ip, lit_key).await?;
                if idx + 1 < total {
                    tokio::time::sleep(Duration::from_millis(LIT_CHAR_DELAY_MS)).await;
                }
            }
            state.notify_user_activity();
            Ok(Json(TextResponse {
                ok: true,
                chars_sent: total,
            }))
        }
        DeviceKind::FireTv => {
            let cfg = dev.firetv_config.as_ref();
            let token = cfg
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty());
            let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);
            let char_count = req.text.chars().count();

            if let Some(tok) = token {
                state.firetv.send_keyboard_text(ip, tok, &req.text).await?;
            } else if adb_ready {
                let keys = state.storage.load_or_create_adb_keys().await?;
                state.firetv.adb_input_text(ip, &keys, &req.text).await?;
            } else {
                let inc = DiagnosticIncident::firetv_pin_required(
                    "Se requiere vinculación por PIN (:8080) o ADB (:5555) para enviar texto al Fire TV.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(inc.into());
            }

            state.notify_user_activity();
            Ok(Json(TextResponse {
                ok: true,
                chars_sent: char_count,
            }))
        }
        DeviceKind::LgWebOs => {
            let cfg = require_webos_cfg(&state, &dev)?;
            let char_count = req.text.chars().count();
            if let Err(err) = state.webos.insert_text(ip, cfg, &req.text, req.replace).await {
                state.record_and_emit_rca(
                    err.incident().clone().with_device_room(dev.room.clone()),
                );
                return Err(err);
            }
            state.notify_user_activity();
            Ok(Json(TextResponse {
                ok: true,
                chars_sent: char_count,
            }))
        }
        DeviceKind::AndroidTv => {
            let port = require_androidtv_port(&state, &dev)?;
            let char_count = req.text.chars().count();
            state.androidtv.send_text(ip, port, &req.text).await?;
            state.notify_user_activity();
            Ok(Json(TextResponse {
                ok: true,
                chars_sent: char_count,
            }))
        }
    }
}

async fn post_search(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<SearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    let search_query = req.query.trim().to_string();
    if search_query.is_empty() {
        return Err(DiagnosticIncident::invalid_request(
            "El campo 'query' está vacío.",
            "Escribe al menos un carácter para buscar en la TV.",
        )
        .into());
    }

    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    match dev.kind {
        DeviceKind::RokuEcp => {
            // PowerOn -> Search -> 750ms -> FIFO Lit_
            let _ = state.ecp.keypress(ip, RemoteKey::PowerOn.as_ecp_str()).await;
            state
                .ecp
                .keypress(ip, RemoteKey::Search.as_ecp_str())
                .await?;
            tokio::time::sleep(Duration::from_millis(SEARCH_OPEN_DELAY_MS)).await;

            let lit_keys = encode_text_to_lit_keys(&search_query);
            let total = lit_keys.len();
            for (idx, lit_key) in lit_keys.iter().enumerate() {
                state.ecp.keypress(ip, lit_key).await?;
                if idx + 1 < total {
                    tokio::time::sleep(Duration::from_millis(LIT_CHAR_DELAY_MS)).await;
                }
            }
        }
        DeviceKind::FireTv => {
            let cfg = dev.firetv_config.as_ref();
            let token = cfg
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty());
            let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);

            if !adb_ready && token.is_none() {
                let inc = DiagnosticIncident::firetv_pin_required(
                    "Se requiere vinculación por PIN o ADB para buscar en Fire TV.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(inc.into());
            }

            if adb_ready {
                let keys = state.storage.load_or_create_adb_keys().await?;
                let _ = state.firetv.adb_keyevent(ip, &keys, 84).await; // KEYCODE_SEARCH
                tokio::time::sleep(Duration::from_millis(FIRETV_SEARCH_OPEN_DELAY_MS)).await;
                if let Some(tok) = token {
                    state.firetv.send_keyboard_text(ip, tok, &search_query).await?;
                } else {
                    state.firetv.adb_input_text(ip, &keys, &search_query).await?;
                }
            } else if let Some(tok) = token {
                state.firetv.send_keyboard_text(ip, tok, &search_query).await?;
            }
        }
        DeviceKind::LgWebOs => {
            let cfg = require_webos_cfg(&state, &dev)?;
            if let Err(err) = state.webos.insert_text(ip, cfg, &search_query, true).await {
                state.record_and_emit_rca(
                    err.incident().clone().with_device_room(dev.room.clone()),
                );
                return Err(err);
            }
            let _ = state.webos.send_enter_key(ip, cfg).await;
        }
        DeviceKind::AndroidTv => {
            let port = require_androidtv_port(&state, &dev)?;
            let _ = state.androidtv.send_key(ip, port, RemoteKey::Search).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            state.androidtv.send_text(ip, port, &search_query).await?;
            let _ = state.androidtv.send_key(ip, port, RemoteKey::Enter).await;
        }
    }

    state.notify_user_activity();
    Ok(Json(SearchResponse {
        ok: true,
        query: search_query,
    }))
}
