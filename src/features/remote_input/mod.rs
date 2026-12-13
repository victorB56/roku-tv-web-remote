use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::app_state::AppState;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::{encode_text_to_lit_keys, RemoteKey};

pub const KEY_HOLD_WATCHDOG_MS: u64 = 2500;
const LIT_CHAR_DELAY_MS: u64 = 70;
const SEARCH_OPEN_DELAY_MS: u64 = 750;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/keypress/{key}", post(post_keypress))
        .route("/api/keydown/{key}", post(post_keydown))
        .route("/api/keyup/{key}", post(post_keyup))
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

async fn post_keypress(
    State(state): State<Arc<AppState>>,
    Path(raw_key): Path<String>,
) -> Result<Json<KeyResponse>, AppError> {
    let key = RemoteKey::parse(&raw_key)?;
    let ip = state.current_ip().await?;
    let ecp_key = key.as_ecp_str();
    state.ecp.keypress(ip, ecp_key).await?;
    state.notify_user_activity();
    Ok(Json(KeyResponse {
        ok: true,
        key: ecp_key.to_string(),
    }))
}

async fn post_keydown(
    State(state): State<Arc<AppState>>,
    Path(raw_key): Path<String>,
) -> Result<Json<KeyDownResponse>, AppError> {
    let key = RemoteKey::parse(&raw_key)?;
    let ip = state.current_ip().await?;
    let ecp_key = key.as_ecp_str();

    // Cancel any previous watchdog and release previous held key if different
    let prev_key_to_release = {
        let mut hold = state.key_hold.lock().await;
        if let Some(prev_token) = hold.cancel_token.take() {
            prev_token.cancel();
        }
        let prev = hold.held_key.take();
        prev.filter(|&k| k != key)
    };
    if let Some(prev) = prev_key_to_release {
        let _ = state.ecp.keyup(ip, prev.as_ecp_str()).await;
    }

    state.ecp.keydown(ip, ecp_key).await?;

    let token = CancellationToken::new();
    {
        let mut hold = state.key_hold.lock().await;
        hold.held_key = Some(key);
        hold.cancel_token = Some(token.clone());
    }

    // Spawn 2.5s KeyHoldWatchdog
    let watchdog_state = state.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = token.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(KEY_HOLD_WATCHDOG_MS)) => {
                let should_cut = {
                    let mut hold = watchdog_state.key_hold.lock().await;
                    if hold.held_key == Some(key) {
                        hold.held_key = None;
                        hold.cancel_token = None;
                        true
                    } else {
                        false
                    }
                };
                if should_cut {
                    let _ = watchdog_state.ecp.keyup(ip, key.as_ecp_str()).await;
                    watchdog_state.record_and_emit_rca(DiagnosticIncident::key_hold_watchdog_cut(
                        key.as_ecp_str(),
                        KEY_HOLD_WATCHDOG_MS,
                    ));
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
    Path(raw_key): Path<String>,
) -> Result<Json<KeyResponse>, AppError> {
    let key = RemoteKey::parse(&raw_key)?;
    let ip = state.current_ip().await?;
    let ecp_key = key.as_ecp_str();

    {
        let mut hold = state.key_hold.lock().await;
        if let Some(token) = hold.cancel_token.take() {
            token.cancel();
        }
        hold.held_key = None;
    }

    state.ecp.keyup(ip, ecp_key).await?;
    state.notify_user_activity();
    Ok(Json(KeyResponse {
        ok: true,
        key: ecp_key.to_string(),
    }))
}

async fn post_text(
    State(state): State<Arc<AppState>>,
    Json(req): Json<TextRequest>,
) -> Result<Json<TextResponse>, AppError> {
    if req.text.is_empty() {
        return Ok(Json(TextResponse {
            ok: true,
            chars_sent: 0,
        }));
    }
    let ip = state.current_ip().await?;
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

async fn post_search(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    let query = req.query.trim().to_string();
    if query.is_empty() {
        return Err(DiagnosticIncident::invalid_request(
            "El campo 'query' está vacío.",
            "Escribe al menos un carácter para buscar en la TV Roku.",
        )
        .into());
    }

    let ip = state.current_ip().await?;

    // PowerOn -> Search -> 750ms -> FIFO Lit_
    let _ = state.ecp.keypress(ip, RemoteKey::PowerOn.as_ecp_str()).await;
    state.ecp.keypress(ip, RemoteKey::Search.as_ecp_str()).await?;
    tokio::time::sleep(Duration::from_millis(SEARCH_OPEN_DELAY_MS)).await;

    let lit_keys = encode_text_to_lit_keys(&query);
    let total = lit_keys.len();
    for (idx, lit_key) in lit_keys.iter().enumerate() {
        state.ecp.keypress(ip, lit_key).await?;
        if idx + 1 < total {
            tokio::time::sleep(Duration::from_millis(LIT_CHAR_DELAY_MS)).await;
        }
    }

    state.notify_user_activity();
    Ok(Json(SearchResponse { ok: true, query }))
}
