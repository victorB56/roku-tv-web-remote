use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::app_state::{AppState, DeviceRuntimeState};
use crate::features::discovery::DeviceQuery;
use crate::features::power;
use crate::shared::domain::catalog::{parse_deep_link, ActiveApp, AppKind, InputNormalizer};
use crate::shared::domain::rca::{AppError, DiagnosticIncident, RootCauseCode};
use crate::shared::domain::tv_identity::{DeviceKind, LgWebOsConfig};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/apps", get(get_apps))
        .route("/api/tv-channels", get(get_tv_channels))
        .route("/api/icons/{app_id}", get(get_icon))
        .route("/api/launch/{app_id}", post(post_launch))
        .route("/api/deeplink", post(post_deeplink))
        .route("/api/favorites", put(put_favorites))
        .route("/api/hidden-apps", put(put_hidden_apps))
        .route("/api/apps/order", put(put_app_order))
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
    pub app_order: Vec<String>,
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

#[derive(Debug, Deserialize)]
pub struct AppOrderRequest {
    pub order: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct AppOrderResponse {
    pub ok: bool,
    pub order: Vec<String>,
}

/// Sorts `apps` by custom `app_order` index first, then appends unlisted apps alphabetically
/// (case-insensitive by `name`, tie-breaking by `id`).
pub fn sort_apps_with_order(apps: &mut [AppItemDto], app_order: &[String]) {
    let mut order_index: HashMap<&str, usize> = HashMap::with_capacity(app_order.len());
    for (idx, id) in app_order.iter().enumerate() {
        order_index.entry(id.as_str()).or_insert(idx);
    }

    apps.sort_by(|a, b| {
        match (
            order_index.get(a.id.as_str()),
            order_index.get(b.id.as_str()),
        ) {
            (Some(ia), Some(ib)) => ia.cmp(ib),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id)),
        }
    });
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

pub fn webos_app_id_for_provider(provider: &str) -> Option<&'static str> {
    match provider {
        "youtube" => Some("youtube.leanback.v4"),
        "netflix" => Some("netflix"),
        "prime_video" => Some("amazon"),
        "disney_plus" => Some("com.disney.disneyplus-prod"),
        "spotify" => Some("spotify-beehive"),
        _ => None,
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
                "La TV LG '{}' requiere vinculación (client-key) para acceder a apps y entradas.",
                dev.id
            ))
            .with_device_room(dev.room.clone());
            state.record_and_emit_rca(inc.clone());
            Err(inc.into())
        }
    }
}

/// Normalizes an LG webOS external input to its canonical `appId` (e.g. `com.webos.app.hdmi1`)
/// so `active_app.id === input.id` matches real-time `getForegroundAppInfo` push events.
pub fn canonicalize_webos_input_id(id: &str, app_id: &str) -> String {
    let trimmed_app = app_id.trim();
    if !trimmed_app.is_empty() {
        return trimmed_app.to_ascii_lowercase();
    }
    let upper = id.trim().to_ascii_uppercase();
    if let Some(num) = upper
        .strip_prefix("HDMI_")
        .or_else(|| upper.strip_prefix("HDMI"))
    {
        let digits = num.trim();
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return format!("com.webos.app.hdmi{digits}");
        }
    }
    if let Some(num) = upper
        .strip_prefix("AV_")
        .or_else(|| upper.strip_prefix("AV"))
    {
        let digits = num.trim();
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return format!("com.webos.app.av{digits}");
        }
    }
    if matches!(upper.as_str(), "LIVETV" | "TV" | "DTV" | "TUNER") {
        return "com.webos.app.livetv".to_string();
    }
    id.trim().to_ascii_lowercase()
}

fn normalize_webos_input_label(canonical_id: &str, raw_label: &str) -> String {
    let lower = canonical_id.to_ascii_lowercase();
    if let Some(port) = lower.strip_prefix("com.webos.app.hdmi") {
        let synthetic_id = format!("tvinput.hdmi{port}");
        return InputNormalizer::normalize_name(&synthetic_id, &AppKind::TvInput, raw_label);
    }
    if lower == "com.webos.app.av1" {
        return InputNormalizer::normalize_name("tvinput.av1", &AppKind::TvInput, raw_label);
    }
    if lower == "com.webos.app.livetv" {
        return InputNormalizer::normalize_name("tvinput.dtv", &AppKind::TvInput, raw_label);
    }
    let cleaned = InputNormalizer::clean_whitespace(raw_label);
    if cleaned.is_empty() {
        canonical_id.to_string()
    } else {
        cleaned
    }
}

/// Translates either canonical `com.webos.app.hdmi1..4` or short `HDMI_1..4` (and AV) into `switchInput` ID.
pub fn webos_switch_input_id(app_id: &str) -> Option<String> {
    let lower = app_id.trim().to_ascii_lowercase();
    if let Some(num) = lower.strip_prefix("com.webos.app.hdmi") {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("HDMI_{num}"));
        }
    }
    if let Some(num) = lower.strip_prefix("hdmi_") {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("HDMI_{num}"));
        }
    }
    if let Some(num) = lower.strip_prefix("com.webos.app.av") {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("AV_{num}"));
        }
    }
    if let Some(num) = lower.strip_prefix("av_") {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("AV_{num}"));
        }
    }
    None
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
    let app_order = dev.app_order.clone();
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

            sort_apps_with_order(&mut apps, &app_order);

            Ok(Json(AppsCatalogResponse {
                inputs,
                apps,
                favorites,
                hidden,
                app_order,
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

            sort_apps_with_order(&mut apps, &app_order);

            Ok(Json(AppsCatalogResponse {
                inputs: Vec::new(),
                apps,
                favorites,
                hidden,
                app_order,
            }))
        }
        DeviceKind::LgWebOs => {
            let cfg = require_webos_cfg(&state, &dev)?;
            let (ext_res, lp_res) = tokio::join!(
                state.webos.get_external_inputs(ip, cfg),
                state.webos.list_launch_points(ip, cfg),
            );
            if let Err(ref err) = ext_res {
                if err.incident().code == RootCauseCode::WebOsPairingRequired {
                    state.record_and_emit_rca(
                        err.incident().clone().with_device_room(dev.room.clone()),
                    );
                    return Err(ext_res.unwrap_err());
                }
            }
            let ext_inputs = ext_res.unwrap_or_default();
            let launch_points = match lp_res {
                Ok(lps) => lps,
                Err(err) if err.incident().code == RootCauseCode::WebOsWsDisconnected => {
                    // TV is simply asleep/off in standby — return empty catalog quietly without spamming RCA banner
                    let mut reg = state.registry.write().await;
                    if let Some(d) = reg.get_mut(&dev.id) {
                        d.online = false;
                        d.power_mode = crate::shared::domain::tv_identity::PowerMode::DisplayOff;
                    }
                    return Ok(Json(AppsCatalogResponse {
                        inputs: Vec::new(),
                        apps: Vec::new(),
                        favorites: dev.favorites,
                        hidden: dev.hidden_apps,
                        app_order: dev.app_order,
                    }));
                }
                Err(err) => {
                    state.record_and_emit_rca(
                        err.incident().clone().with_device_room(dev.room.clone()),
                    );
                    return Err(err);
                }
            };

            let mut icon_urls = state.webos_icon_urls.write().await;
            let mut inputs = Vec::with_capacity(ext_inputs.len() + 1);
            let mut input_ids = HashSet::new();

            for inp in ext_inputs {
                let canonical_id = canonicalize_webos_input_id(&inp.id, &inp.app_id);
                if !input_ids.insert(canonical_id.clone()) {
                    continue;
                }
                let icon_key = format!("webos_{canonical_id}");
                if let Some(uri) = inp.icon_url.as_deref().filter(|u| !u.trim().is_empty()) {
                    icon_urls.insert(icon_key.clone(), uri.to_string());
                }
                let raw_name = if inp.label.trim().is_empty() {
                    inp.id.clone()
                } else {
                    inp.label.clone()
                };
                let name = normalize_webos_input_label(&canonical_id, &raw_name);
                let is_fav = fav_set.contains(canonical_id.as_str());
                inputs.push(InputItemDto {
                    id: canonical_id,
                    name,
                    raw_name,
                    item_type: "tvin".to_string(),
                    icon_url: format!("/api/icons/{icon_key}"),
                    favorite: is_fav,
                });
            }

            let mut apps = Vec::with_capacity(launch_points.len());
            for lp in launch_points {
                let app_id_lower = lp.app_id.trim().to_ascii_lowercase();
                if app_id_lower == "com.webos.app.livetv" {
                    if input_ids.insert(app_id_lower.clone()) {
                        let icon_key = format!("webos_{app_id_lower}");
                        if let Some(uri) = lp
                            .large_icon_url
                            .as_deref()
                            .or(lp.icon_url.as_deref())
                            .filter(|u| !u.trim().is_empty())
                        {
                            icon_urls.insert(icon_key.clone(), uri.to_string());
                        }
                        let raw_name = lp.title.clone();
                        let name = normalize_webos_input_label(&app_id_lower, &raw_name);
                        let is_fav = fav_set.contains(app_id_lower.as_str());
                        inputs.push(InputItemDto {
                            id: app_id_lower,
                            name,
                            raw_name,
                            item_type: "tvin".to_string(),
                            icon_url: format!("/api/icons/{icon_key}"),
                            favorite: is_fav,
                        });
                    }
                    continue;
                }

                if !lp.visible
                    || app_id_lower == "com.webos.app.home"
                    || input_ids.contains(&app_id_lower)
                {
                    continue;
                }

                let icon_key = format!("webos_{}", lp.app_id);
                if let Some(uri) = lp
                    .large_icon_url
                    .as_deref()
                    .or(lp.icon_url.as_deref())
                    .filter(|u| !u.trim().is_empty())
                {
                    icon_urls.insert(icon_key.clone(), uri.to_string());
                }
                let is_fav = fav_set.contains(lp.app_id.as_str());
                let is_hidden = hidden_set.contains(lp.app_id.as_str());
                apps.push(AppItemDto {
                    id: lp.app_id,
                    name: InputNormalizer::clean_whitespace(&lp.title),
                    item_type: "appl".to_string(),
                    version: None,
                    icon_url: format!("/api/icons/{icon_key}"),
                    favorite: is_fav,
                    hidden: is_hidden,
                });
            }

            sort_apps_with_order(&mut apps, &app_order);

            Ok(Json(AppsCatalogResponse {
                inputs,
                apps,
                favorites,
                hidden,
                app_order,
            }))
        }
        DeviceKind::AndroidTv => {
            let curated = crate::shared::infra::androidtv_remote2::curated_androidtv_apps();
            let mut apps = Vec::with_capacity(curated.len());
            for item in curated {
                let is_fav = fav_set.contains(item.id.as_str());
                let is_hidden = hidden_set.contains(item.id.as_str());
                apps.push(AppItemDto {
                    id: item.id,
                    name: item.name,
                    item_type: "appl".to_string(),
                    version: item.version,
                    icon_url: String::new(),
                    favorite: is_fav,
                    hidden: is_hidden,
                });
            }
            sort_apps_with_order(&mut apps, &app_order);
            Ok(Json(AppsCatalogResponse {
                inputs: Vec::new(),
                apps,
                favorites,
                hidden,
                app_order,
            }))
        }
    }
}

async fn get_tv_channels(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Result<Json<TvChannelsResponse>, AppError> {
    let dev = state.resolve_device(query.device_id.as_deref()).await?;
    if dev.kind == DeviceKind::FireTv || dev.kind == DeviceKind::AndroidTv {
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

    if dev.kind == DeviceKind::LgWebOs {
        let cfg = require_webos_cfg(&state, &dev)?;
        let raw_channels = state.webos.get_channels(ip, cfg).await?;
        let channels = raw_channels
            .into_iter()
            .map(|ch| TvChannelDto {
                number: ch.channel_number,
                name: ch.channel_name,
                channel_type: ch.channel_type.unwrap_or_else(|| "air-digital".to_string()),
                signal_quality: None,
            })
            .collect();
        return Ok(Json(TvChannelsResponse { channels }));
    }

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

    if app_id.starts_with("webos_") {
        let icon_uri = {
            let map = state.webos_icon_urls.read().await;
            map.get(&app_id).cloned()
        }
        .ok_or_else(|| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                "/api/icons",
                format!("No se encontró URI de icono para '{app_id}' (recarga GET /api/apps)."),
            ))
        })?;

        let webos_dev = {
            let reg = state.registry.read().await;
            reg.active()
                .filter(|d| d.kind == DeviceKind::LgWebOs)
                .or_else(|| reg.devices.iter().find(|d| d.kind == DeviceKind::LgWebOs))
                .cloned()
        }
        .ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(
                "No hay ninguna TV LG webOS configurada para descargar el icono.",
            ))
        })?;

        let ip = webos_dev.ip.ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(
                "La TV LG webOS no tiene IP configurada.",
            ))
        })?;

        let asset = state
            .webos
            .download_icon(ip, webos_dev.webos_config.as_ref(), &icon_uri)
            .await?;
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

fn detect_safe_icon_content_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else {
        "application/octet-stream"
    }
}

fn icon_response(bytes: Vec<u8>, _content_type: &str) -> Response {
    let ct = HeaderValue::from_static(detect_safe_icon_content_type(&bytes));
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, ct),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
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
        DeviceKind::LgWebOs => {
            let cfg = require_webos_cfg(&state, &dev)?;
            let params_map = body.map(|Json(req)| req.params).unwrap_or_default();

            let canonical_launched = if app_id.eq_ignore_ascii_case("com.webos.app.livetv")
                || app_id.eq_ignore_ascii_case("tvinput.dtv")
            {
                if let Some(ch) = params_map
                    .get("ch")
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    state.webos.open_channel(ip, cfg, ch).await?;
                } else {
                    state
                        .webos
                        .launch_app(ip, cfg, "com.webos.app.livetv", None)
                        .await?;
                }
                "com.webos.app.livetv".to_string()
            } else if let Some(input_id) = webos_switch_input_id(&app_id) {
                let canonical = canonicalize_webos_input_id(&input_id, "");
                if state.webos.switch_input(ip, cfg, &input_id).await.is_err() {
                    state.webos.launch_app(ip, cfg, &canonical, None).await?;
                }
                canonical
            } else {
                let params_json = if params_map.is_empty() {
                    None
                } else {
                    serde_json::to_value(&params_map).ok()
                };
                state
                    .webos
                    .launch_app(ip, cfg, &app_id, params_json)
                    .await?;
                app_id.clone()
            };

            let mut reg = state.registry.write().await;
            if let Some(d) = reg.get_mut(&dev.id) {
                let is_input = canonical_launched.starts_with("com.webos.app.hdmi")
                    || canonical_launched.starts_with("com.webos.app.av")
                    || canonical_launched == "com.webos.app.livetv";
                d.active_app = Some(ActiveApp {
                    id: Some(canonical_launched.clone()),
                    name: canonical_launched,
                    kind: Some(if is_input {
                        AppKind::TvInput
                    } else {
                        AppKind::App
                    }),
                    app_type: Some(if is_input { "tvin" } else { "appl" }.to_string()),
                    ui_location: None,
                });
            }
        }
        DeviceKind::AndroidTv => {
            let cfg = dev.androidtv_config.as_ref().filter(|c| c.paired).ok_or_else(|| {
                let inc = DiagnosticIncident::androidtv_pairing_required(
                    "Vincula primero tu Android TV para abrir aplicaciones.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                AppError::from(inc)
            })?;
            state
                .androidtv
                .launch_app_link(ip, cfg.control_port, &app_id)
                .await?;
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
        DeviceKind::LgWebOs => {
            let webos_app = webos_app_id_for_provider(&target.provider).ok_or_else(|| {
                AppError::from(DiagnosticIncident::unsupported_deep_link(
                    &req.url,
                    format!(
                        "Proveedor '{}' sin app nativa LG webOS mapeada.",
                        target.provider
                    ),
                ))
            })?;
            let cfg = require_webos_cfg(&state, &dev)?.clone();

            let is_online_and_on = dev.online && dev.power_mode.is_on();
            let ip = if is_online_and_on {
                dev.ip.ok_or_else(|| {
                    AppError::from(DiagnosticIncident::device_not_found(
                        "La TV LG webOS no tiene IP configurada.",
                    ))
                })?
            } else {
                let (woke_ip, _mode, _wol) =
                    power::webos_smart_wake(&state, Some(&dev.id)).await?;
                woke_ip
            };

            let params = match target.provider.as_str() {
                "youtube" => serde_json::json!({
                    "contentTarget": format!("https://www.youtube.com/watch?v={}", target.content_id)
                }),
                "netflix" => serde_json::json!({
                    "contentTarget": format!("m=https://www.netflix.com/watch/{}", target.content_id)
                }),
                "spotify" => serde_json::json!({
                    "contentTarget": target.content_id
                }),
                _ => serde_json::json!({
                    "contentTarget": req.url.trim(),
                    "contentId": target.content_id
                }),
            };

            state
                .webos
                .launch_app(ip, &cfg, webos_app, Some(params))
                .await?;

            {
                let mut reg = state.registry.write().await;
                if let Some(d) = reg.get_mut(&dev.id) {
                    d.active_app = Some(ActiveApp {
                        id: Some(webos_app.to_string()),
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
                app_id: webos_app.to_string(),
                content_id: target.content_id,
                media_type: target.media_type,
            }))
        }
        DeviceKind::AndroidTv => {
            let ip = dev.ip.ok_or_else(|| {
                AppError::from(DiagnosticIncident::device_not_found(
                    "El dispositivo Android TV no tiene IP configurada.",
                ))
            })?;
            let cfg = dev.androidtv_config.as_ref().filter(|c| c.paired).ok_or_else(|| {
                let inc = DiagnosticIncident::androidtv_pairing_required(
                    "Vincula primero tu Android TV para enviar enlaces.",
                )
                .with_device_room(dev.room.clone());
                state.record_and_emit_rca(inc.clone());
                AppError::from(inc)
            })?;
            state
                .androidtv
                .launch_app_link(ip, cfg.control_port, &req.url)
                .await?;
            state.notify_user_activity();
            Ok(Json(DeepLinkResponse {
                ok: true,
                app_id: req.url,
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

async fn put_app_order(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
    Json(req): Json<AppOrderRequest>,
) -> Result<Json<AppOrderResponse>, AppError> {
    let mut seen = HashSet::new();
    let deduped: Vec<String> = req
        .order
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    {
        let mut reg = state.registry.write().await;
        if let Some(dev) = reg.resolve_mut(query.device_id.as_deref()) {
            dev.app_order = deduped.clone();
        }
    }
    state.persist_registry().await?;

    Ok(Json(AppOrderResponse {
        ok: true,
        order: deduped,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_app(id: &str, name: &str) -> AppItemDto {
        AppItemDto {
            id: id.to_string(),
            name: name.to_string(),
            item_type: "appl".to_string(),
            version: None,
            icon_url: format!("/api/icons/{id}"),
            favorite: false,
            hidden: false,
        }
    }

    #[test]
    fn sort_apps_with_order_places_listed_first_and_unlisted_alphabetically() {
        let mut apps = vec![
            mk_app("837", "YouTube"),
            mk_app("12", "Netflix"),
            mk_app("291097", "Disney+"),
            mk_app("13", "prime video"),
            mk_app("500", "Apple TV"),
        ];
        let order = vec!["837".to_string(), "291097".to_string()];
        sort_apps_with_order(&mut apps, &order);

        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["837", "291097", "500", "12", "13"]);
    }

    #[test]
    fn sort_apps_with_empty_order_sorts_case_insensitive_with_id_tiebreak() {
        let mut apps = vec![
            mk_app("b-id", "YouTube"),
            mk_app("a-id", "youtube"),
            mk_app("12", "Netflix"),
            mk_app("500", "apple tv"),
        ];
        sort_apps_with_order(&mut apps, &[]);

        let ids: Vec<&str> = apps.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["500", "12", "a-id", "b-id"]);
    }
}
