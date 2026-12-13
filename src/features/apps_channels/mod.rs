use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::app_state::AppState;
use crate::features::power;
use crate::shared::domain::catalog::{parse_deep_link, AppKind};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/apps", get(get_apps))
        .route("/api/tv-channels", get(get_tv_channels))
        .route("/api/icons/{app_id}", get(get_icon))
        .route("/api/launch/{app_id}", post(post_launch))
        .route("/api/deeplink", post(post_deeplink))
        .route("/api/favorites", put(put_favorites))
        .route("/api/hidden-apps", put(put_hidden_apps))
}

#[derive(Debug, Serialize)]
pub struct InputItemDto {
    pub id: String,
    pub name: String,
    pub raw_name: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub icon_url: String,
    pub favorite: bool,
}

#[derive(Debug, Serialize)]
pub struct AppItemDto {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub version: Option<String>,
    pub icon_url: String,
    pub favorite: bool,
    pub hidden: bool,
}

#[derive(Debug, Serialize)]
pub struct AppsCatalogResponse {
    pub inputs: Vec<InputItemDto>,
    pub apps: Vec<AppItemDto>,
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct TvChannelDto {
    pub number: String,
    pub name: String,
    #[serde(rename = "type")]
    pub channel_type: String,
    pub signal_quality: Option<u8>,
}

#[derive(Debug, Serialize)]
pub struct TvChannelsResponse {
    pub channels: Vec<TvChannelDto>,
}

#[derive(Debug, Default, Deserialize)]
pub struct LaunchRequest {
    #[serde(default)]
    pub params: HashMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct LaunchResponse {
    pub ok: bool,
    pub app_id: String,
}

#[derive(Debug, Deserialize)]
pub struct DeepLinkRequest {
    pub url: String,
}

#[derive(Debug, Serialize)]
pub struct DeepLinkResponse {
    pub ok: bool,
    pub app_id: String,
    pub content_id: String,
    pub media_type: String,
}

#[derive(Debug, Deserialize)]
pub struct FavoritesRequest {
    pub favorites: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct FavoritesResponse {
    pub ok: bool,
    pub favorites: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct HiddenAppsRequest {
    pub hidden: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct HiddenAppsResponse {
    pub ok: bool,
    pub hidden: Vec<String>,
}

async fn get_apps(
    State(state): State<Arc<AppState>>,
) -> Result<Json<AppsCatalogResponse>, AppError> {
    let ip = state.current_ip().await?;
    let all = state.ecp.get_apps(ip).await?;
    let favorites = state.storage.load_favorites().await.unwrap_or_default();
    let hidden = state.storage.load_hidden_apps().await.unwrap_or_default();
    let fav_set: HashSet<&str> = favorites.iter().map(String::as_str).collect();
    let hidden_set: HashSet<&str> = hidden.iter().map(String::as_str).collect();

    let mut inputs = Vec::new();
    let mut apps = Vec::new();

    for item in all {
        let is_fav = fav_set.contains(item.id.as_str());
        let is_hidden = hidden_set.contains(item.id.as_str());
        match item.kind {
            AppKind::TvInput => {
                inputs.push(InputItemDto {
                    id: item.id,
                    name: item.name,
                    raw_name: item.raw_name,
                    item_type: "tvin".to_string(),
                    icon_url: item.icon_url,
                    favorite: is_fav,
                });
            }
            AppKind::App => {
                apps.push(AppItemDto {
                    id: item.id,
                    name: item.name,
                    item_type: "appl".to_string(),
                    version: item.version,
                    icon_url: item.icon_url,
                    favorite: is_fav,
                    hidden: is_hidden,
                });
            }
            AppKind::Other(ref other) => {
                apps.push(AppItemDto {
                    id: item.id,
                    name: item.name,
                    item_type: other.clone(),
                    version: item.version,
                    icon_url: item.icon_url,
                    favorite: is_fav,
                    hidden: is_hidden,
                });
            }
        }
    }

    Ok(Json(AppsCatalogResponse {
        inputs,
        apps,
        favorites,
        hidden,
    }))
}

async fn get_tv_channels(
    State(state): State<Arc<AppState>>,
) -> Result<Json<TvChannelsResponse>, AppError> {
    let ip = state.current_ip().await?;
    let raw_channels = state.ecp.get_tv_channels(ip).await?;
    let channels = raw_channels
        .into_iter()
        .filter(|ch| !ch.user_hidden)
        .map(|ch| TvChannelDto {
            number: ch.number,
            name: ch.name,
            channel_type: ch.channel_type.unwrap_or_else(|| "air-digital".to_string()),
            signal_quality: None,
        })
        .collect();

    Ok(Json(TvChannelsResponse { channels }))
}

async fn get_icon(
    State(state): State<Arc<AppState>>,
    Path(app_id): Path<String>,
) -> Result<Response, AppError> {
    if app_id.trim().is_empty() || app_id.contains('/') || app_id.contains('\\') {
        return Err(DiagnosticIncident::invalid_request(
            format!("Identificador de app inválido: '{app_id}'"),
            "Proporciona un app_id válido de Roku.",
        )
        .into());
    }

    if let Ok(Some(cached)) = state.storage.get_cached_icon(&app_id).await {
        return Ok(icon_response(cached.bytes, &cached.content_type));
    }

    let ip = state.current_ip().await?;
    let _permit = state.icon_semaphore.acquire().await.map_err(|_| {
        AppError::from(DiagnosticIncident::ecp_request_failed(
            "/query/icon",
            "Semáforo de iconos cerrado.",
        ))
    })?;

    // Re-check cache after acquiring semaphore in case another request just populated it
    if let Ok(Some(cached)) = state.storage.get_cached_icon(&app_id).await {
        return Ok(icon_response(cached.bytes, &cached.content_type));
    }

    let asset = state.ecp.get_app_icon(ip, &app_id).await?;
    let _ = state.storage.put_cached_icon(&app_id, &asset).await;
    Ok(icon_response(asset.bytes, &asset.content_type))
}

fn icon_response(bytes: Vec<u8>, content_type: &str) -> Response {
    let ct = HeaderValue::from_str(content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, ct),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            ),
        ],
        bytes,
    )
        .into_response()
}

async fn post_launch(
    State(state): State<Arc<AppState>>,
    Path(app_id): Path<String>,
    body: Option<Json<LaunchRequest>>,
) -> Result<Json<LaunchResponse>, AppError> {
    let ip = state.current_ip().await?;
    let params_vec: Vec<(String, String)> = body
        .map(|Json(req)| req.params.into_iter().collect())
        .unwrap_or_default();

    state.ecp.launch_app(ip, &app_id, &params_vec).await?;
    state.notify_user_activity();
    Ok(Json(LaunchResponse { ok: true, app_id }))
}

async fn post_deeplink(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DeepLinkRequest>,
) -> Result<Json<DeepLinkResponse>, AppError> {
    let target = parse_deep_link(&req.url)?;

    // Ensure TV is awake before launching deep-link (uses Smart Wake if sleeping)
    let is_online_and_on = {
        let tv = state.tv.read().await;
        tv.online
            && tv
                .device_info
                .as_ref()
                .map(|d| d.power_mode.is_on())
                .unwrap_or(false)
    };

    let ip = if is_online_and_on {
        state.current_ip().await?
    } else {
        let (woke_ip, _mode, _wol) = power::smart_wake(&state).await?;
        woke_ip
    };

    let params = target.to_launch_params();
    state.ecp.launch_app(ip, &target.app_id, &params).await?;
    state.notify_user_activity();

    Ok(Json(DeepLinkResponse {
        ok: true,
        app_id: target.app_id,
        content_id: target.content_id,
        media_type: target.media_type,
    }))
}

async fn put_favorites(
    State(state): State<Arc<AppState>>,
    Json(req): Json<FavoritesRequest>,
) -> Result<Json<FavoritesResponse>, AppError> {
    let mut seen = HashSet::new();
    let deduped: Vec<String> = req
        .favorites
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    state.storage.save_favorites(&deduped).await?;
    Ok(Json(FavoritesResponse {
        ok: true,
        favorites: deduped,
    }))
}

async fn put_hidden_apps(
    State(state): State<Arc<AppState>>,
    Json(req): Json<HiddenAppsRequest>,
) -> Result<Json<HiddenAppsResponse>, AppError> {
    let mut seen = HashSet::new();
    let deduped: Vec<String> = req
        .hidden
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    state.storage.save_hidden_apps(&deduped).await?;
    Ok(Json(HiddenAppsResponse {
        ok: true,
        hidden: deduped,
    }))
}
