use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::app_state::AppState;
use crate::features::discovery::DeviceQuery;
use crate::features::power;
use crate::shared::domain::catalog::{parse_deep_link, ActiveApp, AppKind};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::DeviceKind;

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

pub fn firetv_package_for_provider(provider: &str) -> Option<&'static str> {
    match provider {
        "youtube" => Some("com.amazon.firetv.youtube"),
        "netflix" => Some("com.netflix.ninja"),
        "prime_video" => Some("com.amazon.amazonvideo.livingroom"),
        "disney_plus" => Some("com.disney.disneyplus"),
        "spotify" => Some("com.spotify.tv.android"),
        _ => None,
    }
}

async fn get_apps(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Result<Json<AppsCatalogResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    let favorites = dev.favorites.clone();
    let hidden = dev.hidden_apps.clone();
    let fav_set: HashSet<&str> = favorites.iter().map(String::as_str).collect();
    let hidden_set: HashSet<&str> = hidden.iter().map(String::as_str).collect();

    match dev.kind {
        DeviceKind::RokuEcp => {
            let all = state.ecp.get_apps(ip).await?;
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
        DeviceKind::FireTv => {
            let token = dev
                .firetv_config
                .as_ref()
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| {
                    let inc = DiagnosticIncident::firetv_pin_required(
                        "Se requiere vinculación por PIN (:8080) para cargar el catálogo appsV2 de Fire TV.",
                    )
                    .with_device_room(dev.room.clone());
                    state.record_and_emit_rca(inc.clone());
                    AppError::from(inc)
                })?;

            let raw_apps = state.firetv.get_apps(ip, token).await?;
            let mut icon_urls = state.firetv_icon_urls.write().await;
            let mut apps = Vec::with_capacity(raw_apps.len());

            for item in raw_apps {
                let icon_key = format!("ftv_{}", item.package_name);
                if let Some(uri) = item.icon_art_uri.as_deref().filter(|u| !u.trim().is_empty()) {
                    icon_urls.insert(icon_key.clone(), uri.to_string());
                }
                let is_fav = fav_set.contains(item.package_name.as_str());
                let is_hidden = hidden_set.contains(item.package_name.as_str());
                apps.push(AppItemDto {
                    id: item.package_name,
                    name: item.app_name,
                    item_type: "appl".to_string(),
                    version: None,
                    icon_url: format!("/api/icons/{icon_key}"),
                    favorite: is_fav,
                    hidden: is_hidden,
                });
            }

            Ok(Json(AppsCatalogResponse {
                inputs: Vec::new(),
                apps,
                favorites,
                hidden,
            }))
        }
    }
}

async fn get_tv_channels(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Result<Json<TvChannelsResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    if dev.kind == DeviceKind::FireTv {
        return Ok(Json(TvChannelsResponse {
            channels: Vec::new(),
        }));
    }

    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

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
            "Proporciona un app_id válido.",
        )
        .into());
    }

    if let Ok(Some(cached)) = state.storage.get_cached_icon(&app_id).await {
        return Ok(icon_response(cached.bytes, &cached.content_type));
    }

    let _permit = state.icon_semaphore.acquire().await.map_err(|_| {
        AppError::from(DiagnosticIncident::ecp_request_failed(
            "/api/icons",
            "Semáforo de iconos cerrado.",
        ))
    })?;

    // Re-check cache after acquiring semaphore in case another request just populated it
    if let Ok(Some(cached)) = state.storage.get_cached_icon(&app_id).await {
        return Ok(icon_response(cached.bytes, &cached.content_type));
    }

    if app_id.starts_with("ftv_") {
        let icon_uri = {
            let map = state.firetv_icon_urls.read().await;
            map.get(&app_id).cloned()
        }
        .ok_or_else(|| {
            AppError::from(DiagnosticIncident::firetv_request_failed(
                "/api/icons",
                format!("No se encontró URI de icono para '{app_id}' (recarga GET /api/apps)."),
            ))
        })?;

        let ftv_dev = {
            let reg = state.registry.read().await;
            reg.active()
                .filter(|d| d.kind == DeviceKind::FireTv)
                .or_else(|| reg.devices.iter().find(|d| d.kind == DeviceKind::FireTv))
                .cloned()
        }
        .ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(
                "No hay ningún Fire TV configurado para descargar el icono.",
            ))
        })?;

        let ip = ftv_dev.ip.ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(
                "El Fire TV no tiene IP configurada.",
            ))
        })?;
        let token = ftv_dev
            .firetv_config
            .as_ref()
            .and_then(|c| c.client_token.as_deref());

        let asset = state.firetv.download_icon(ip, token, &icon_uri).await?;
        let _ = state.storage.put_cached_icon(&app_id, &asset).await;
        return Ok(icon_response(asset.bytes, &asset.content_type));
    }

    let roku_ip = {
        let reg = state.registry.read().await;
        reg.active()
            .filter(|d| d.kind == DeviceKind::RokuEcp)
            .and_then(|d| d.ip)
            .or_else(|| {
                reg.devices
                    .iter()
                    .find(|d| d.kind == DeviceKind::RokuEcp)
                    .and_then(|d| d.ip)
            })
    }
    .ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(
            "No hay ninguna Roku TV configurada para descargar el icono.",
        ))
    })?;

    let asset = state.ecp.get_app_icon(roku_ip, &app_id).await?;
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
    Query(query): Query<DeviceQuery>,
    Path(app_id): Path<String>,
    body: Option<Json<LaunchRequest>>,
) -> Result<Json<LaunchResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    let ip = dev.ip.ok_or_else(|| {
        AppError::from(DiagnosticIncident::device_not_found(format!(
            "El dispositivo '{}' no tiene IP configurada.",
            dev.id
        )))
    })?;

    match dev.kind {
        DeviceKind::RokuEcp => {
            let params_vec: Vec<(String, String)> = body
                .map(|Json(req)| req.params.into_iter().collect())
                .unwrap_or_default();
            state.ecp.launch_app(ip, &app_id, &params_vec).await?;
        }
        DeviceKind::FireTv => {
            let cfg = dev.firetv_config.as_ref();
            let token = cfg
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty());
            let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);

            if let Some(tok) = token {
                state.firetv.launch_app(ip, tok, &app_id).await?;
            } else if adb_ready {
                let keys = state.storage.load_or_create_adb_keys().await?;
                state.firetv.adb_launch_package(ip, &keys, &app_id).await?;
            } else {
                let inc = DiagnosticIncident::firetv_pin_required(
                    "Se requiere vinculación por PIN (:8080) o ADB (:5555) para abrir apps en Fire TV.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(inc.into());
            }

            // Record last launched app for Fire TV telemetry fallback
            let mut reg = state.registry.write().await;
            if let Some(d) = reg.get_mut(&dev.id) {
                d.active_app = Some(ActiveApp {
                    id: Some(app_id.clone()),
                    name: app_id.clone(),
                    kind: Some(AppKind::App),
                    app_type: Some("appl".to_string()),
                    ui_location: None,
                });
            }
        }
    }

    state.notify_user_activity();
    Ok(Json(LaunchResponse { ok: true, app_id }))
}

async fn post_deeplink(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<DeepLinkRequest>,
) -> Result<Json<DeepLinkResponse>, AppError> {
    let target = parse_deep_link(&req.url)?;
    let dev = state.resolve_device(query.device_id.as_deref()).await?;

    match dev.kind {
        DeviceKind::RokuEcp => {
            let is_online_and_on = dev.online && dev.power_mode.is_on();
            let ip = if is_online_and_on {
                dev.ip.ok_or_else(|| {
                    AppError::from(DiagnosticIncident::device_not_found(
                        "La Roku TV no tiene IP configurada.",
                    ))
                })?
            } else {
                let (woke_ip, _mode, _wol) =
                    power::smart_wake_device(&state, Some(&dev.id)).await?;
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
        DeviceKind::FireTv => {
            let ip = dev.ip.ok_or_else(|| {
                AppError::from(DiagnosticIncident::device_not_found(format!(
                    "El Fire TV '{}' no tiene IP configurada.",
                    dev.id
                )))
            })?;
            let pkg = firetv_package_for_provider(&target.provider).ok_or_else(|| {
                AppError::from(DiagnosticIncident::unsupported_deep_link(
                    &req.url,
                    format!(
                        "Proveedor '{}' sin paquete Fire TV mapeado.",
                        target.provider
                    ),
                ))
            })?;

            let cfg = dev.firetv_config.as_ref();
            let token = cfg
                .and_then(|c| c.client_token.as_deref())
                .filter(|t| !t.trim().is_empty());
            let adb_ready = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);

            if token.is_none() && !adb_ready {
                let inc = DiagnosticIncident::firetv_pin_required(
                    "Se requiere vinculación por PIN (:8080) o ADB (:5555) para abrir enlaces en Fire TV.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                return Err(inc.into());
            }

            let _ = state.firetv.wake_dial(ip).await;

            // Prefer exact Android Intent URI via ADB when authorized; fallback to Lightning package launch
            let mut launched = false;
            if adb_ready {
                if let Ok(keys) = state.storage.load_or_create_adb_keys().await {
                    if state
                        .firetv
                        .adb_launch_view_uri(ip, &keys, req.url.trim())
                        .await
                        .is_ok()
                    {
                        launched = true;
                    }
                }
            }
            if !launched {
                if let Some(tok) = token {
                    state.firetv.launch_app(ip, tok, pkg).await?;
                } else if adb_ready {
                    let keys = state.storage.load_or_create_adb_keys().await?;
                    state.firetv.adb_launch_package(ip, &keys, pkg).await?;
                }
            }

            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.active_app = Some(ActiveApp {
                        id: Some(pkg.to_string()),
                        name: target.provider.clone(),
                        kind: Some(AppKind::App),
                        app_type: Some("appl".to_string()),
                        ui_location: None,
                    });
                }
            }

            state.notify_user_activity();
            Ok(Json(DeepLinkResponse {
                ok: true,
                app_id: pkg.to_string(),
                content_id: target.content_id,
                media_type: target.media_type,
            }))
        }
    }
}

async fn put_favorites(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<FavoritesRequest>,
) -> Result<Json<FavoritesResponse>, AppError> {
    let mut seen = HashSet::new();
    let deduped: Vec<String> = req
        .favorites
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    {
        let mut reg = state.registry.write().await;
        if let Some(dev) = reg.resolve_mut(query.device_id.as_deref()) {
            dev.favorites = deduped.clone();
        }
    }
    state.persist_registry().await?;

    Ok(Json(FavoritesResponse {
        ok: true,
        favorites: deduped,
    }))
}

async fn put_hidden_apps(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<HiddenAppsRequest>,
) -> Result<Json<HiddenAppsResponse>, AppError> {
    let mut seen = HashSet::new();
    let deduped: Vec<String> = req
        .hidden
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    {
        let mut reg = state.registry.write().await;
        if let Some(dev) = reg.resolve_mut(query.device_id.as_deref()) {
            dev.hidden_apps = deduped.clone();
        }
    }
    state.persist_registry().await?;

    Ok(Json(HiddenAppsResponse {
        ok: true,
        hidden: deduped,
    }))
}
