use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::app_state::AppState;
use crate::shared::domain::audio_plan::{VolumePlan, DEFAULT_VOLUME_STEP_DELAY_MS};
use crate::shared::domain::rca::{AppError, DiagnosticIncident, RootCauseCode};
use crate::shared::domain::remote_keys::RemoteKey;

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

async fn get_audio(State(state): State<Arc<AppState>>) -> Result<Json<AudioResponse>, AppError> {
    let ip = match state.current_ip().await {
        Ok(ip) => ip,
        Err(_) => {
            return Ok(Json(AudioResponse {
                volume: 0,
                muted: false,
                available: false,
            }));
        }
    };

    match state.ecp.get_audio_device(ip).await {
        Ok(audio) => {
            {
                let mut tv = state.tv.write().await;
                tv.audio = Some(audio.clone());
            }
            emit_audio_sse(&state, audio.volume, audio.muted, true);
            Ok(Json(AudioResponse {
                volume: audio.volume,
                muted: audio.muted,
                available: true,
            }))
        }
        Err(err) if err.incident().code == RootCauseCode::EcpPermissionLimited => {
            state.record_and_emit_rca(err.incident().clone());
            Err(err)
        }
        Err(_) => {
            let cached = state.tv.read().await.audio.clone();
            if let Some(a) = cached {
                Ok(Json(AudioResponse {
                    volume: a.volume,
                    muted: a.muted,
                    available: false,
                }))
            } else {
                Ok(Json(AudioResponse {
                    volume: 0,
                    muted: false,
                    available: false,
                }))
            }
        }
    }
}

async fn post_volume_step(
    State(state): State<Arc<AppState>>,
    Json(req): Json<VolumeStepRequest>,
) -> Result<Json<VolumeStepResponse>, AppError> {
    if req.delta == 0 {
        let ip = state.current_ip().await?;
        let audio = state.ecp.get_audio_device(ip).await?;
        return Ok(Json(VolumeStepResponse {
            ok: true,
            volume: audio.volume,
            muted: audio.muted,
            steps_sent: 0,
        }));
    }

    let ip = state.current_ip().await?;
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

    let (volume, muted) = refresh_audio(&state, ip).await;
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
    Json(req): Json<VolumeTargetRequest>,
) -> Result<Json<VolumeTargetResponse>, AppError> {
    if req.target > 100 {
        return Err(DiagnosticIncident::invalid_request(
            format!("Volumen objetivo fuera de rango: {}", req.target),
            "Especifica un volumen objetivo entre 0 y 100.",
        )
        .into());
    }

    let ip = state.current_ip().await?;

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

    let (volume, muted) = refresh_audio(&state, ip).await;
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
) -> Result<Json<VolumeMuteResponse>, AppError> {
    let ip = state.current_ip().await?;
    state
        .ecp
        .keypress(ip, RemoteKey::VolumeMute.as_ecp_str())
        .await?;
    tokio::time::sleep(Duration::from_millis(120)).await;

    let (volume, muted) = refresh_audio(&state, ip).await;
    state.notify_user_activity();
    Ok(Json(VolumeMuteResponse {
        ok: true,
        muted,
        volume,
    }))
}

async fn refresh_audio(
    state: &AppState,
    ip: crate::shared::domain::tv_identity::PrivateIpv4,
) -> (u8, bool) {
    match state.ecp.get_audio_device(ip).await {
        Ok(audio) => {
            {
                let mut tv = state.tv.write().await;
                tv.audio = Some(audio.clone());
            }
            emit_audio_sse(state, audio.volume, audio.muted, true);
            (audio.volume, audio.muted)
        }
        Err(_) => {
            let cached = state.tv.read().await.audio.clone();
            cached.map(|a| (a.volume, a.muted)).unwrap_or((0, false))
        }
    }
}

fn emit_audio_sse(state: &AppState, volume: u8, muted: bool, available: bool) {
    state.emit_sse(
        "audio",
        json!({
            "volume": volume,
            "muted": muted,
            "available": available
        }),
    );
}
