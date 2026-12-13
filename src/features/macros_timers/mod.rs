use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::app_state::{AppState, SleepTimerSnapshot};
use crate::shared::domain::macros::{
    default_seed_macros, HomeScreenGuard, MacroDefinition, MacroStep,
};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;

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
}

#[derive(Debug, Serialize)]
pub struct SleepTimerResponse {
    pub ok: bool,
    pub active: bool,
    pub remaining_secs: u64,
    pub minutes: u32,
    pub ends_at_unix: Option<i64>,
}

async fn load_or_seed_macros(state: &AppState) -> Vec<MacroDefinition> {
    match state.storage.load_macros().await {
        Ok(Some(mut list)) if !list.is_empty() => {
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
                }
            }
            if migrated {
                tracing::info!("Macros builtin v1 migradas automáticamente a timings Roku OS 16.0.4");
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

async fn get_macros(State(state): State<Arc<AppState>>) -> Json<MacrosListResponse> {
    let macros = load_or_seed_macros(&state).await;
    let running_macro_id = state.running_macro_id.read().await.clone();
    let sleep_timer = state.sleep_timer.lock().await.snapshot();

    Json(MacrosListResponse {
        macros: macros.iter().map(MacroDto::from).collect(),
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

    // If caller explicitly marked uses_info_key=true without Info in steps, still compute from steps
    let _ = req.uses_info_key;

    let id = req
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("custom-{}", &Uuid::new_v4().to_string()[..8]));

    let mut list = load_or_seed_macros(&state).await;
    let existing_builtin = list
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.builtin)
        .unwrap_or(false);

    let new_def = MacroDefinition {
        id: id.clone(),
        name,
        description: req.description.trim().to_string(),
        category: req.category.unwrap_or_else(|| "custom".to_string()),
        steps,
        builtin: existing_builtin,
    };

    if let Some(existing) = list.iter_mut().find(|m| m.id == id) {
        *existing = new_def.clone();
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

    if list[pos].builtin {
        return Err(DiagnosticIncident::invalid_request(
            format!("La macro builtin '{id}' no puede eliminarse."),
            "Puedes calibrarla con POST /api/macros o restaurar valores de fábrica con POST /api/macros/reset.",
        )
        .into());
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
    Path(id): Path<String>,
) -> Result<Json<RunMacroResponse>, AppError> {
    let list = load_or_seed_macros(&state).await;
    let macro_def = list
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| AppError::from(DiagnosticIncident::macro_not_found(&id)))?;

    let ip = state.current_ip().await?;

    // Enforce HomeScreenGuard when macro uses Info (*)
    if macro_def.uses_info_key() {
        let active_app = state.ecp.get_active_app(ip).await?;
        if let Err(err) = HomeScreenGuard::check(&macro_def, &active_app) {
            state.record_and_emit_rca(err.incident().clone());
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
            if let Err(err) = state.ecp.keypress(ip, step.key.as_ecp_str()).await {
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
    Json(req): Json<SleepTimerRequest>,
) -> Result<Json<SleepTimerResponse>, AppError> {
    let clamped_minutes = req.minutes.min(720);

    // Cancel any existing timer
    {
        let mut timer = state.sleep_timer.lock().await;
        if let Some(prev) = timer.cancel_token.take() {
            prev.cancel();
        }
        if clamped_minutes == 0 {
            timer.active = false;
            timer.ends_at = None;
            timer.total_minutes = 0;
            let snap = timer.snapshot();
            drop(timer);
            emit_timer_sse(&state, &snap);
            return Ok(Json(SleepTimerResponse {
                ok: true,
                active: snap.active,
                remaining_secs: snap.remaining_secs,
                minutes: snap.minutes,
                ends_at_unix: snap.ends_at_unix,
            }));
        }

        let duration = Duration::from_secs(u64::from(clamped_minutes) * 60);
        let ends_at = Utc::now() + chrono::Duration::seconds(duration.as_secs() as i64);
        let token = CancellationToken::new();

        timer.active = true;
        timer.ends_at = Some(ends_at);
        timer.total_minutes = clamped_minutes;
        timer.cancel_token = Some(token.clone());

        let snap = timer.snapshot();
        drop(timer);

        emit_timer_sse(&state, &snap);

        // Spawn 24/7 server-side tokio timer that fires discrete PowerOff even if browser closes
        let timer_state = state.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = token.cancelled() => {}
                _ = tokio::time::sleep(duration) => {
                    if let Ok(ip) = timer_state.current_ip().await {
                        if let Err(err) = timer_state
                            .ecp
                            .keypress(ip, RemoteKey::PowerOff.as_ecp_str())
                            .await
                        {
                            tracing::warn!("SleepTimer PowerOff falló: {:?}", err);
                            timer_state.record_and_emit_rca(err.into_incident());
                        } else {
                            tracing::info!("SleepTimer completado: PowerOff discreto enviado a {ip}");
                        }
                    }

                    let cleared_snap = {
                        let mut t = timer_state.sleep_timer.lock().await;
                        t.active = false;
                        t.ends_at = None;
                        t.total_minutes = 0;
                        t.cancel_token = None;
                        t.snapshot()
                    };
                    emit_timer_sse(&timer_state, &cleared_snap);
                    timer_state.notify_user_activity();
                }
            }
        });

        Ok(Json(SleepTimerResponse {
            ok: true,
            active: snap.active,
            remaining_secs: snap.remaining_secs,
            minutes: snap.minutes,
            ends_at_unix: snap.ends_at_unix,
        }))
    }
}

fn emit_timer_sse(state: &AppState, snap: &SleepTimerSnapshot) {
    state.emit_sse(
        "timer",
        json!({
            "active": snap.active,
            "remaining_secs": snap.remaining_secs,
            "minutes": snap.minutes,
            "ends_at_unix": snap.ends_at_unix
        }),
    );
}
