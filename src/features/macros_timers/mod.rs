use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::app_state::{AppState, SleepTimerSnapshot, SleepTimerState};
use crate::features::discovery::DeviceQuery;
use crate::features::{power, remote_input};
use crate::shared::domain::macros::{
    default_seed_macros, HomeScreenGuard, MacroDefinition, MacroStep,
};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::DeviceKind;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/macros", get(get_macros).post(post_macro))
        .route("/api/macros/abort", post(post_macro_abort))
        .route("/api/macros/reset", post(post_macro_reset))
        .route("/api/macros/{id}", delete(delete_macro))
        .route("/api/macros/{id}/run", post(post_macro_run))
        .route("/api/sleep-timer", post(post_sleep_timer))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroStepDto {
    pub key: String,
    #[serde(alias = "delay_after_ms")]
    pub delay_ms: u64,
    #[serde(default = "default_repeat_one")]
    pub repeat: u8,
}

fn default_repeat_one() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize)]
pub struct MacroDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub uses_info_key: bool,
    pub target_kind: Option<DeviceKind>,
    pub steps: Vec<MacroStepDto>,
}

impl From<&MacroDefinition> for MacroDto {
    fn from(m: &MacroDefinition) -> Self {
        Self {
            id: m.id.clone(),
            name: m.name.clone(),
            description: m.description.clone(),
            builtin: m.builtin,
            uses_info_key: m.uses_info_key(),
            target_kind: m.target_kind,
            steps: m
                .steps
                .iter()
                .map(|s| MacroStepDto {
                    key: s.key.as_ecp_str().to_string(),
                    delay_ms: s.delay_after_ms,
                    repeat: s.repeat.max(1),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct MacrosListResponse {
    pub macros: Vec<MacroDto>,
    pub running_macro_id: Option<String>,
    pub sleep_timer: SleepTimerSnapshot,
}

#[derive(Debug, Deserialize)]
pub struct SaveMacroRequest {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub uses_info_key: Option<bool>,
    #[serde(default)]
    pub target_kind: Option<DeviceKind>,
    pub steps: Vec<MacroStepDto>,
}

#[derive(Debug, Serialize)]
pub struct SaveMacroResponse {
    pub ok: bool,
    #[serde(rename = "macro")]
    pub saved_macro: MacroDto,
}

#[derive(Debug, Serialize)]
pub struct RunMacroResponse {
    pub ok: bool,
    pub macro_id: String,
    pub steps_executed: usize,
}

#[derive(Debug, Serialize)]
pub struct AbortMacroResponse {
    pub ok: bool,
    pub aborted: bool,
}

#[derive(Debug, Serialize)]
pub struct ResetMacrosResponse {
    pub ok: bool,
    pub macros: Vec<MacroDto>,
}

#[derive(Debug, Serialize)]
pub struct DeleteMacroResponse {
    pub ok: bool,
    pub deleted_id: String,
}

#[derive(Debug, Deserialize)]
pub struct SleepTimerRequest {
    pub minutes: u32,
    #[serde(default)]
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SleepTimerResponse {
    pub ok: bool,
    pub device_id: Option<String>,
    pub active: bool,
    pub remaining_secs: u64,
    pub minutes: u32,
    pub ends_at_unix: Option<i64>,
}

async fn load_or_seed_macros(state: &AppState) -> Vec<MacroDefinition> {
    match state.storage.load_macros().await {
        Ok(Some(mut list)) => {
            let seeds = default_seed_macros();
            let mut migrated = false;
            for item in &mut list {
                let is_stale_v1 = item.builtin
                    && item
                        .steps
                        .first()
                        .is_some_and(|s| s.key == RemoteKey::Info && s.delay_after_ms == 450);
                if is_stale_v1 {
                    if let Some(updated) = seeds.iter().find(|s| s.id == item.id) {
                        *item = updated.clone();
                        migrated = true;
                    }
                } else if item.builtin && item.target_kind.is_none() {
                    item.target_kind = Some(DeviceKind::RokuEcp);
                    migrated = true;
                }
            }
            if migrated {
                tracing::info!("Macros builtin migradas automáticamente a Roku OS 16.0.4 / Multi-TV");
                let _ = state.storage.save_macros(&list).await;
            }
            list
        }
        _ => {
            let seeded = default_seed_macros();
            let _ = state.storage.save_macros(&seeded).await;
            seeded
        }
    }
}

async fn get_macros(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Json<MacrosListResponse> {
    let all_macros = load_or_seed_macros(&state).await;
    let active_kind = state
        .resolve_device(query.device_id.as_deref())
        .await
        .ok()
        .map(|d| d.kind);

    let filtered: Vec<MacroDto> = all_macros
        .iter()
        .filter(|m| active_kind.is_none_or(|k| m.is_compatible_with(k)))
        .map(MacroDto::from)
        .collect();

    let running_macro_id = state.running_macro_id.read().await.clone();
    let sleep_timer = state
        .sleep_timer_snapshot(query.device_id.as_deref())
        .await;

    Json(MacrosListResponse {
        macros: filtered,
        running_macro_id,
        sleep_timer,
    })
}

async fn post_macro(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SaveMacroRequest>,
) -> Result<Json<SaveMacroResponse>, AppError> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(DiagnosticIncident::invalid_request(
            "El nombre de la macro no puede estar vacío.",
            "Proporciona un nombre descriptivo para la macro.",
        )
        .into());
    }
    if req.steps.is_empty() {
        return Err(DiagnosticIncident::invalid_request(
            "La macro debe contener al menos un paso.",
            "Agrega una o más teclas válidas en 'steps'.",
        )
        .into());
    }

    let mut steps = Vec::with_capacity(req.steps.len());
    for s in &req.steps {
        let parsed_key = RemoteKey::parse(&s.key)?;
        steps.push(MacroStep {
            key: parsed_key,
            delay_after_ms: s.delay_ms.min(5000),
            repeat: s.repeat.clamp(1, 15),
        });
    }

    let _ = req.uses_info_key;

    let id = req
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("custom-{}", &Uuid::new_v4().to_string()[..8]));

    let mut list = load_or_seed_macros(&state).await;
    let existing = list.iter().find(|m| m.id == id);
    let existing_builtin = existing.map(|m| m.builtin).unwrap_or(false);
    let target_kind = req
        .target_kind
        .or_else(|| existing.and_then(|m| m.target_kind));

    let new_def = MacroDefinition {
        id: id.clone(),
        name,
        description: req.description.trim().to_string(),
        category: req.category.unwrap_or_else(|| "custom".to_string()),
        steps,
        builtin: existing_builtin,
        target_kind,
    };

    if let Some(existing_mut) = list.iter_mut().find(|m| m.id == id) {
        *existing_mut = new_def.clone();
    } else {
        list.push(new_def.clone());
    }

    state.storage.save_macros(&list).await?;

    Ok(Json(SaveMacroResponse {
        ok: true,
        saved_macro: MacroDto::from(&new_def),
    }))
}

async fn post_macro_reset(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ResetMacrosResponse>, AppError> {
    let existing = load_or_seed_macros(&state).await;
    let custom: Vec<MacroDefinition> = existing.into_iter().filter(|m| !m.builtin).collect();
    let mut merged = default_seed_macros();
    merged.extend(custom);
    state.storage.save_macros(&merged).await?;

    Ok(Json(ResetMacrosResponse {
        ok: true,
        macros: merged.iter().map(MacroDto::from).collect(),
    }))
}

async fn delete_macro(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<DeleteMacroResponse>, AppError> {
    let mut list = load_or_seed_macros(&state).await;
    let pos = list
        .iter()
        .position(|m| m.id == id)
        .ok_or_else(|| AppError::from(DiagnosticIncident::macro_not_found(&id)))?;

    // If the deleted macro is currently executing, cancel it cleanly
    let is_running = state.running_macro_id.read().await.as_deref() == Some(id.as_str());
    if is_running {
        if let Some(tok) = state.macro_cancel.lock().await.take() {
            tok.cancel();
        }
        let mut running = state.running_macro_id.write().await;
        if running.as_deref() == Some(id.as_str()) {
            *running = None;
        }
    }

    list.remove(pos);
    state.storage.save_macros(&list).await?;

    Ok(Json(DeleteMacroResponse {
        ok: true,
        deleted_id: id,
    }))
}

async fn post_macro_run(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Path(id): Path<String>,
) -> Result<Json<RunMacroResponse>, AppError> {
    let list = load_or_seed_macros(&state).await;
    let macro_def = list
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| AppError::from(DiagnosticIncident::macro_not_found(&id)))?;

    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let caps = dev.capabilities();

    // Reject Roku-only or Info (*) picture macros on Fire TV with HTTP 409 FEATURE_UNSUPPORTED_FOR_DEVICE
    let blocked_on_device = !macro_def.is_compatible_with(dev.kind)
        || (dev.kind == DeviceKind::FireTv
            && macro_def.uses_info_key()
            && !caps.supports_picture_info_macros);
    if blocked_on_device {
        let kind_label = match dev.kind {
            DeviceKind::RokuEcp => "Roku TV",
            DeviceKind::FireTv => "Fire TV Stick",
            DeviceKind::LgWebOs => "LG webOS TV",
            DeviceKind::AndroidTv => "Android TV",
        };
        let inc = DiagnosticIncident::feature_unsupported_for_device(&macro_def.name, kind_label)
            .with_device_room(dev.room.clone());
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    // Enforce HomeScreenGuard when Roku macro uses Info (*)
    if dev.kind == DeviceKind::RokuEcp && macro_def.uses_info_key() {
        let ip = dev.ip.ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(format!(
                "El dispositivo '{}' no tiene IP configurada.",
                dev.id
            )))
        })?;
        let active_app = state.ecp.get_active_app(ip).await?;
        if let Err(err) = HomeScreenGuard::check(&macro_def, &active_app) {
            state.record_and_emit_rca(
                err.incident().clone().with_device_room(dev.room.clone()),
            );
            return Err(err);
        }
    }

    // Cancel any previously running macro and arm a fresh CancellationToken
    let token = CancellationToken::new();
    {
        let mut cancel_guard = state.macro_cancel.lock().await;
        if let Some(prev) = cancel_guard.take() {
            prev.cancel();
        }
        *cancel_guard = Some(token.clone());
    }
    {
        let mut running = state.running_macro_id.write().await;
        *running = Some(macro_def.id.clone());
    }

    let mut steps_executed: usize = 0;
    let mut exec_err: Option<AppError> = None;

    'outer: for step in &macro_def.steps {
        let repeats = step.repeat.max(1);
        for _ in 0..repeats {
            if token.is_cancelled() {
                break 'outer;
            }
            if let Err(err) = remote_input::send_keypress_to_device(&state, &dev, step.key).await {
                exec_err = Some(err);
                break 'outer;
            }
            steps_executed += 1;
            if step.delay_after_ms > 0 {
                tokio::select! {
                    _ = token.cancelled() => break 'outer,
                    _ = tokio::time::sleep(Duration::from_millis(step.delay_after_ms)) => {}
                }
            }
        }
    }

    // Clear running state if this run still owns the active token
    {
        let mut running = state.running_macro_id.write().await;
        if running.as_deref() == Some(macro_def.id.as_str()) {
            *running = None;
        }
    }

    state.notify_user_activity();

    if let Some(err) = exec_err {
        return Err(err);
    }

    Ok(Json(RunMacroResponse {
        ok: true,
        macro_id: macro_def.id,
        steps_executed,
    }))
}

async fn post_macro_abort(State(state): State<Arc<AppState>>) -> Json<AbortMacroResponse> {
    let aborted = {
        let mut guard = state.macro_cancel.lock().await;
        if let Some(token) = guard.take() {
            token.cancel();
            true
        } else {
            false
        }
    };
    {
        let mut running = state.running_macro_id.write().await;
        *running = None;
    }

    Json(AbortMacroResponse { ok: true, aborted })
}

async fn post_sleep_timer(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<SleepTimerRequest>,
) -> Result<Json<SleepTimerResponse>, AppError> {
    let target_dev_id = req
        .device_id
        .as_deref()
        .or(query.device_id.as_deref());
    let dev = state.resolve_device(target_dev_id).await?;
    let device_id = dev.id.clone();
    let clamped_minutes = req.minutes.min(720);

    let (snap, spawn_info) = {
        let mut timers = state.sleep_timers.lock().await;
        let timer = timers
            .entry(device_id.clone())
            .or_insert_with(SleepTimerState::default);

        if let Some(prev) = timer.cancel_token.take() {
            prev.cancel();
        }

        if clamped_minutes == 0 {
            timer.active = false;
            timer.ends_at = None;
            timer.total_minutes = 0;
            (timer.snapshot(Some(device_id.clone())), None)
        } else {
            let duration = Duration::from_secs(u64::from(clamped_minutes) * 60);
            let ends_at = Utc::now() + chrono::Duration::seconds(duration.as_secs() as i64);
            let token = CancellationToken::new();

            timer.active = true;
            timer.ends_at = Some(ends_at);
            timer.total_minutes = clamped_minutes;
            timer.cancel_token = Some(token.clone());

            (
                timer.snapshot(Some(device_id.clone())),
                Some((duration, token)),
            )
        }
    };

    if state.active_device_id().await.as_deref() == Some(device_id.as_str()) {
        emit_timer_sse(&state, &snap);
    }

    if let Some((duration, token)) = spawn_info {
        // Spawn 24/7 server-side tokio timer bound to `device_id` (isolated even if user switches rooms)
        let timer_state = state.clone();
        let target_id = device_id.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = token.cancelled() => {}
                _ = tokio::time::sleep(duration) => {
                    if let Err(err) = power::power_off_device(&timer_state, &target_id).await {
                        tracing::warn!(device_id = %target_id, "SleepTimer power_off falló: {:?}", err);
                        timer_state.record_and_emit_rca(err.into_incident());
                    } else {
                        tracing::info!(device_id = %target_id, "SleepTimer completado: apagado enviado al dispositivo objetivo");
                    }

                    let cleared_snap = {
                        let mut timers = timer_state.sleep_timers.lock().await;
                        if let Some(t) = timers.get_mut(&target_id) {
                            t.active = false;
                            t.ends_at = None;
                            t.total_minutes = 0;
                            t.cancel_token = None;
                            t.snapshot(Some(target_id.clone()))
                        } else {
                            SleepTimerSnapshot {
                                device_id: Some(target_id.clone()),
                                ..Default::default()
                            }
                        }
                    };
                    if timer_state.active_device_id().await.as_deref() == Some(target_id.as_str()) {
                        emit_timer_sse(&timer_state, &cleared_snap);
                    }
                    timer_state.notify_user_activity();
                }
            }
        });
    }

    Ok(Json(SleepTimerResponse {
        ok: true,
        device_id: snap.device_id,
        active: snap.active,
        remaining_secs: snap.remaining_secs,
        minutes: snap.minutes,
        ends_at_unix: snap.ends_at_unix,
    }))
}

fn emit_timer_sse(state: &AppState, snap: &SleepTimerSnapshot) {
    state.emit_sse(
        "timer",
        json!({
            "device_id": snap.device_id,
            "active": snap.active,
            "remaining_secs": snap.remaining_secs,
            "minutes": snap.minutes,
            "ends_at_unix": snap.ends_at_unix
        }),
    );
}
