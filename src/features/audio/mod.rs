use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::app_state::{AppState, DeviceRuntimeState};
use crate::features::discovery::DeviceQuery;
use crate::shared::domain::audio_plan::{AudioState, VolumePlan, DEFAULT_VOLUME_STEP_DELAY_MS};
use crate::shared::domain::rca::{AppError, DiagnosticIncident, RootCauseCode};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{
    DeviceKind, LgWebOsConfig, PrivateIpv4, VolumeCapability,
};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/audio", get(get_audio))
        .route("/api/volume/step", post(post_volume_step))
        .route("/api/volume/target", post(post_volume_target))
        .route("/api/volume/mute", post(post_volume_mute))
}

#[derive(Debug, Serialize)]
pub struct AudioResponse {
    pub volume: u8,
    pub muted: bool,
    pub available: bool,
    pub mode: String,
}

#[derive(Debug, Deserialize)]
pub struct VolumeStepRequest {
    pub delta: i16,
}

#[derive(Debug, Serialize)]
pub struct VolumeStepResponse {
    pub ok: bool,
    pub volume: u8,
    pub muted: bool,
    pub steps_sent: u8,
}

#[derive(Debug, Deserialize)]
pub struct VolumeTargetRequest {
    pub target: u8,
}

#[derive(Debug, Serialize)]
pub struct VolumeTargetResponse {
    pub ok: bool,
    pub target: u8,
    pub volume: u8,
    pub muted: bool,
    pub delta: i16,
}

#[derive(Debug, Serialize)]
pub struct VolumeMuteResponse {
    pub ok: bool,
    pub muted: bool,
    pub volume: u8,
}

pub fn audio_mode_str(dev: &DeviceRuntimeState) -> &'static str {
    match dev.capabilities().volume_mode {
        VolumeCapability::Absolute0To100 => "absolute",
        VolumeCapability::RelativeStepsOnly => "relative_cec_bt",
        VolumeCapability::UnsupportedIrOnly => "ir_only",
    }
}

async fn get_audio(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Result<Json<AudioResponse>, AppError> {
    let dev = match state.resolve_device(query.device_id.as_deref()).await {
        Ok(d) => d,
        Err(_) => {
            return Ok(Json(AudioResponse {
                volume: 0,
                muted: false,
                available: false,
                mode: "ir_only".to_string(),
            }));
        }
    };

    if dev.kind == DeviceKind::FireTv {
        let mode = audio_mode_str(&dev).to_string();
        return Ok(Json(AudioResponse {
            volume: 0,
            muted: false,
            available: false,
            mode,
        }));
    }

    if dev.kind == DeviceKind::AndroidTv {
        let live = match dev.ip {
            Some(ip) => state.androidtv.live_state(ip).await,
            None => Default::default(),
        };
        let (vol_pct, avail) = match (live.volume_level, live.volume_max) {
            (Some(lvl), Some(max)) if max > 0 => (((lvl * 100) / max).min(100) as u8, true),
            _ => (0, false),
        };
        return Ok(Json(AudioResponse {
            volume: vol_pct,
            muted: live.muted.unwrap_or(false),
            available: avail,
            mode: "relative".to_string(),
        }));
    }

    if dev.kind == DeviceKind::LgWebOs {
        let Some(ip) = dev.ip else {
            return Ok(Json(AudioResponse {
                volume: 0,
                muted: false,
                available: false,
                mode: "absolute".to_string(),
            }));
        };
        if let Some(snap) = state
            .webos
            .get_telemetry_snapshot(ip)
            .await
            .and_then(|s| s.volume)
        {
            let audio = AudioState {
                volume: snap.volume,
                muted: snap.muted,
                audio_device_name: snap.sound_output,
                global_muted: Some(snap.muted),
            };
            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.audio = Some(audio.clone());
                }
            }
            return Ok(Json(AudioResponse {
                volume: audio.volume,
                muted: audio.muted,
                available: true,
                mode: "absolute".to_string(),
            }));
        }
        if let Some(cfg) = dev.webos_config.as_ref().filter(|c| c.has_client_key()) {
            if let Ok(snap) = state.webos.get_volume(ip, cfg).await {
                let audio = AudioState {
                    volume: snap.volume,
                    muted: snap.muted,
                    audio_device_name: snap.sound_output,
                    global_muted: Some(snap.muted),
                };
                {
                    let mut reg = state.registry.write().await;
                    if let Some(d) = reg.get_mut(&dev.id) {
                        d.audio = Some(audio.clone());
                    }
                }
                emit_audio_sse(&state, audio.volume, audio.muted, true, "absolute");
                return Ok(Json(AudioResponse {
                    volume: audio.volume,
                    muted: audio.muted,
                    available: true,
                    mode: "absolute".to_string(),
                }));
            }
        }
        if let Some(a) = dev.audio {
            return Ok(Json(AudioResponse {
                volume: a.volume,
                muted: a.muted,
                available: true,
                mode: "absolute".to_string(),
            }));
        }
        return Ok(Json(AudioResponse {
            volume: 0,
            muted: false,
            available: false,
            mode: "absolute".to_string(),
        }));
    }

    let Some(ip) = dev.ip else {
        return Ok(Json(AudioResponse {
            volume: 0,
            muted: false,
            available: false,
            mode: "absolute".to_string(),
        }));
    };

    match state.ecp.get_audio_device(ip).await {
        Ok(audio) => {
            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.audio = Some(audio.clone());
                }
            }
            emit_audio_sse(&state, audio.volume, audio.muted, true, "absolute");
            Ok(Json(AudioResponse {
                volume: audio.volume,
                muted: audio.muted,
                available: true,
                mode: "absolute".to_string(),
            }))
        }
        Err(err) if err.incident().code == RootCauseCode::EcpPermissionLimited => {
            state.record_and_emit_rca(err.incident().clone());
            Err(err)
        }
        Err(_) => {
            if let Some(a) = dev.audio {
                Ok(Json(AudioResponse {
                    volume: a.volume,
                    muted: a.muted,
                    available: false,
                    mode: "absolute".to_string(),
                }))
            } else {
                Ok(Json(AudioResponse {
                    volume: 0,
                    muted: false,
                    available: false,
                    mode: "absolute".to_string(),
                }))
            }
        }
    }
}

async fn post_volume_step(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<VolumeStepRequest>,
) -> Result<Json<VolumeStepResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    if dev.kind == DeviceKind::FireTv {
        let cfg = dev.firetv_config.as_ref();
        let allowed = cfg.is_some_and(|c| c.adb_enabled && c.cec_volume_enabled);
        if !allowed {
            let inc = DiagnosticIncident::firetv_volume_unsupported(
                "POST /api/volume/step bloqueado en Fire TV sin ADB + Audio CEC/Bluetooth.",
            )
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            return Err(inc.into());
        }
        if req.delta == 0 {
            return Ok(Json(VolumeStepResponse {
                ok: true,
                volume: 0,
                muted: false,
                steps_sent: 0,
            }));
        }
        let keys = state.storage.load_or_create_adb_keys().await?;
        let clamped_steps = req.delta.unsigned_abs().min(20) as u8;
        let keycode = if req.delta > 0 { 24 } else { 25 };
        for idx in 0..clamped_steps {
            state.firetv.adb_keyevent(ip, &keys, keycode).await?;
            if idx + 1 < clamped_steps {
                tokio::time::sleep(Duration::from_millis(DEFAULT_VOLUME_STEP_DELAY_MS)).await;
            }
        }
        state.notify_user_activity();
        return Ok(Json(VolumeStepResponse {
            ok: true,
            volume: 0,
            muted: false,
            steps_sent: clamped_steps,
        }));
    }

    if dev.kind == DeviceKind::AndroidTv {
        let cfg = dev.androidtv_config.as_ref().filter(|c| c.paired).ok_or_else(|| {
            let inc = DiagnosticIncident::androidtv_pairing_required(
                "Vincula tu Android TV para controlar el volumen.",
            )
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            AppError::from(inc)
        })?;
        let clamped_steps = req.delta.unsigned_abs().min(10) as u8;
        let key = if req.delta > 0 {
            RemoteKey::VolumeUp
        } else {
            RemoteKey::VolumeDown
        };
        for idx in 0..clamped_steps {
            state.androidtv.send_key(ip, cfg.control_port, key).await?;
            if idx + 1 < clamped_steps {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
        }
        let live = state.androidtv.live_state(ip).await;
        let vol_pct = match (live.volume_level, live.volume_max) {
            (Some(lvl), Some(max)) if max > 0 => ((lvl * 100) / max).min(100) as u8,
            _ => 0,
        };
        state.notify_user_activity();
        return Ok(Json(VolumeStepResponse {
            ok: true,
            volume: vol_pct,
            muted: live.muted.unwrap_or(false),
            steps_sent: clamped_steps,
        }));
    }

    if dev.kind == DeviceKind::LgWebOs {
        let cfg = require_webos_cfg(&state, &dev)?;
        if req.delta == 0 {
            let (volume, muted) = current_webos_audio(&state, &dev, ip, cfg).await;
            return Ok(Json(VolumeStepResponse {
                ok: true,
                volume,
                muted,
                steps_sent: 0,
            }));
        }

        let (cur_vol, cur_muted) = current_webos_audio(&state, &dev, ip, cfg).await;
        let next_vol = if req.delta == 1 {
            state.webos.volume_up(ip, cfg).await?;
            cur_vol.saturating_add(1).min(100)
        } else if req.delta == -1 {
            state.webos.volume_down(ip, cfg).await?;
            cur_vol.saturating_sub(1)
        } else {
            let target = (i16::from(cur_vol) + req.delta).clamp(0, 100) as u8;
            state.webos.set_volume(ip, cfg, target).await?;
            target
        };

        store_webos_audio(&state, &dev.id, next_vol, cur_muted).await;
        emit_audio_sse(&state, next_vol, cur_muted, true, "absolute");
        state.notify_user_activity();
        return Ok(Json(VolumeStepResponse {
            ok: true,
            volume: next_vol,
            muted: cur_muted,
            steps_sent: 1,
        }));
    }

    if req.delta == 0 {
        let audio = state.ecp.get_audio_device(ip).await?;
        return Ok(Json(VolumeStepResponse {
            ok: true,
            volume: audio.volume,
            muted: audio.muted,
            steps_sent: 0,
        }));
    }

    let clamped_steps = req.delta.unsigned_abs().min(20) as u8;
    let key = if req.delta > 0 {
        RemoteKey::VolumeUp
    } else {
        RemoteKey::VolumeDown
    };

    for idx in 0..clamped_steps {
        state.ecp.keypress(ip, key.as_ecp_str()).await?;
        if idx + 1 < clamped_steps {
            tokio::time::sleep(Duration::from_millis(DEFAULT_VOLUME_STEP_DELAY_MS)).await;
        }
    }

    let (volume, muted) = refresh_roku_audio(&state, &dev.id, ip).await;
    state.notify_user_activity();
    Ok(Json(VolumeStepResponse {
        ok: true,
        volume,
        muted,
        steps_sent: clamped_steps,
    }))
}

async fn post_volume_target(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<VolumeTargetRequest>,
) -> Result<Json<VolumeTargetResponse>, AppError> {
    if req.target > 100 {
        return Err(DiagnosticIncident::invalid_request(
            format!("Volumen objetivo fuera de rango: {}", req.target),
            "Especifica un volumen objetivo entre 0 y 100.",
        )
        .into());
    }

    let dev = state.resolve_device(query.device_id.as_deref()).await?;

    if dev.kind == DeviceKind::FireTv {
        let inc = DiagnosticIncident::firetv_volume_unsupported(format!(
            "POST /api/volume/target ({}%) no soportado en Fire TV Stick.",
            req.target
        ))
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

    if dev.kind == DeviceKind::AndroidTv {
        let inc = DiagnosticIncident::feature_unsupported_for_device(
            "Volumen objetivo absoluto",
            "Android TV",
        )
        .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    if dev.kind == DeviceKind::LgWebOs {
        let cfg = require_webos_cfg(&state, &dev)?;
        let (cur_vol, cur_muted) = current_webos_audio(&state, &dev, ip, cfg).await;
        // Zero-ramp atomic 1-frame volume jump
        state.webos.set_volume(ip, cfg, req.target).await?;
        let delta = i16::from(req.target) - i16::from(cur_vol);
        store_webos_audio(&state, &dev.id, req.target, cur_muted).await;
        emit_audio_sse(&state, req.target, cur_muted, true, "absolute");
        state.notify_user_activity();
        return Ok(Json(VolumeTargetResponse {
            ok: true,
            target: req.target,
            volume: req.target,
            muted: cur_muted,
            delta,
        }));
    }

    // Cancel any previous volume ramp and install a fresh CancellationToken
    let token = CancellationToken::new();
    {
        let mut guard = state.volume_cancel.lock().await;
        if let Some(prev) = guard.take() {
            prev.cancel();
        }
        *guard = Some(token.clone());
    }

    let current_audio = state.ecp.get_audio_device(ip).await?;
    let plan = VolumePlan::compute(current_audio.volume, req.target);

    if let Some(key) = plan.key() {
        for step in 0..plan.steps {
            if token.is_cancelled() {
                break;
            }
            state.ecp.keypress(ip, key.as_ecp_str()).await?;
            if step + 1 < plan.steps {
                tokio::select! {
                    _ = token.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_millis(plan.step_delay_ms)) => {}
                }
            }
        }
    }

    let (volume, muted) = refresh_roku_audio(&state, &dev.id, ip).await;
    state.notify_user_activity();
    Ok(Json(VolumeTargetResponse {
        ok: true,
        target: plan.target,
        volume,
        muted,
        delta: plan.delta,
    }))
}

async fn post_volume_mute(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Result<Json<VolumeMuteResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    if dev.kind == DeviceKind::FireTv {
        let cfg = dev.firetv_config.as_ref();
        let allowed = cfg.is_some_and(|c| c.adb_enabled && c.cec_volume_enabled);
        if !allowed {
            let inc = DiagnosticIncident::firetv_volume_unsupported(
                "POST /api/volume/mute bloqueado en Fire TV sin ADB + Audio CEC/Bluetooth.",
            )
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            return Err(inc.into());
        }
        let keys = state.storage.load_or_create_adb_keys().await?;
        state.firetv.adb_keyevent(ip, &keys, 164).await?;
        state.notify_user_activity();
        return Ok(Json(VolumeMuteResponse {
            ok: true,
            muted: false,
            volume: 0,
        }));
    }

    if dev.kind == DeviceKind::AndroidTv {
        let cfg = dev.androidtv_config.as_ref().filter(|c| c.paired).ok_or_else(|| {
            let inc = DiagnosticIncident::androidtv_pairing_required(
                "Vincula tu Android TV para silenciar el audio.",
            )
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            AppError::from(inc)
        })?;
        state
            .androidtv
            .send_key(ip, cfg.control_port, RemoteKey::VolumeMute)
            .await?;
        let live = state.androidtv.live_state(ip).await;
        let vol_pct = match (live.volume_level, live.volume_max) {
            (Some(lvl), Some(max)) if max > 0 => ((lvl * 100) / max).min(100) as u8,
            _ => 0,
        };
        state.notify_user_activity();
        return Ok(Json(VolumeMuteResponse {
            ok: true,
            muted: live.muted.unwrap_or(false),
            volume: vol_pct,
        }));
    }

    if dev.kind == DeviceKind::LgWebOs {
        let cfg = require_webos_cfg(&state, &dev)?;
        let (cur_vol, cur_muted) = current_webos_audio(&state, &dev, ip, cfg).await;
        let next_muted = !cur_muted;
        state.webos.set_mute(ip, cfg, next_muted).await?;
        store_webos_audio(&state, &dev.id, cur_vol, next_muted).await;
        emit_audio_sse(&state, cur_vol, next_muted, true, "absolute");
        state.notify_user_activity();
        return Ok(Json(VolumeMuteResponse {
            ok: true,
            muted: next_muted,
            volume: cur_vol,
        }));
    }

    state
        .ecp
        .keypress(ip, RemoteKey::VolumeMute.as_ecp_str())
        .await?;
    tokio::time::sleep(Duration::from_millis(120)).await;

    let (volume, muted) = refresh_roku_audio(&state, &dev.id, ip).await;
    state.notify_user_activity();
    Ok(Json(VolumeMuteResponse {
        ok: true,
        muted,
        volume,
    }))
}

async fn refresh_roku_audio(state: &AppState, device_id: &str, ip: PrivateIpv4) -> (u8, bool) {
    match state.ecp.get_audio_device(ip).await {
        Ok(audio) => {
            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(device_id) {
                    d.audio = Some(audio.clone());
                }
            }
            emit_audio_sse(state, audio.volume, audio.muted, true, "absolute");
            (audio.volume, audio.muted)
        }
        Err(_) => {
            let reg = state.registry.read().await;
            reg.get(device_id)
                .and_then(|d| d.audio.as_ref())
                .map(|a| (a.volume, a.muted))
                .unwrap_or((0, false))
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
                "La TV LG '{}' requiere vinculación (client-key) para controlar el audio.",
                dev.id
            ))
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            Err(inc.into())
        }
    }
}

async fn current_webos_audio(
    state: &AppState,
    dev: &DeviceRuntimeState,
    ip: PrivateIpv4,
    cfg: &LgWebOsConfig,
) -> (u8, bool) {
    if let Some(snap) = state
        .webos
        .get_telemetry_snapshot(ip)
        .await
        .and_then(|s| s.volume)
    {
        return (snap.volume, snap.muted);
    }
    if let Ok(snap) = state.webos.get_volume(ip, cfg).await {
        return (snap.volume, snap.muted);
    }
    dev.audio
        .as_ref()
        .map(|a| (a.volume, a.muted))
        .unwrap_or((0, false))
}

async fn store_webos_audio(state: &AppState, device_id: &str, volume: u8, muted: bool) {
    let mut reg = state.registry.write().await;
    if let Some(d) = reg.get_mut(device_id) {
        let name = d
            .audio
            .as_ref()
            .and_then(|a| a.audio_device_name.clone())
            .or_else(|| Some("TV Speakers".to_string()));
        d.audio = Some(AudioState {
            volume,
            muted,
            audio_device_name: name,
            global_muted: Some(muted),
        });
    }
}

fn emit_audio_sse(state: &AppState, volume: u8, muted: bool, available: bool, mode: &str) {
    state.emit_sse(
        "audio",
        json!({
            "volume": volume,
            "muted": muted,
            "available": available,
            "mode": mode
        }),
    );
}
