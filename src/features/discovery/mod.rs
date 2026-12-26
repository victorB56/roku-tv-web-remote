use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app_state::{AppState, DeviceRuntimeState, DeviceSummary};
use crate::features::telemetry_sse::{
    build_audio_payload, build_state_payload, build_timer_payload,
};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{
    slugify_device_id, AndroidTvConfig, DeviceInfo, DeviceKind, DiscoveryMethod, EcpSettingMode,
    FireTvConfig, FireTvProtocolMode, LgWebOsConfig, LgWebOsPairingType, MacAddress, PowerMode,
    PrivateIpv4,
};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/lan-info", get(get_lan_info))
        .route("/api/discover", post(post_discover))
        .route("/api/setup/status", get(get_setup_status))
        .route("/api/setup/scan", post(post_setup_scan))
        .route("/api/setup/save", post(post_setup_save))
        .route("/api/devices", get(get_devices))
        .route("/api/devices/{id}/activate", post(post_activate_device))
        .route("/api/devices/{id}", delete(delete_device))
        .route("/api/devices/firetv/pin/display", post(post_firetv_pin_display))
        .route("/api/devices/firetv/pin/verify", post(post_firetv_pin_verify))
        .route("/api/devices/firetv/adb/connect", post(post_firetv_adb_connect))
        .route("/api/devices/webos/pair/start", post(post_webos_pair_start))
        .route("/api/devices/webos/pair/pin", post(post_webos_pair_pin))
        .route("/api/devices/androidtv/pair/start", post(post_androidtv_pair_start))
        .route("/api/devices/androidtv/pair/verify", post(post_androidtv_pair_verify))
}

#[derive(Debug, Default, Deserialize)]
pub struct DeviceQuery {
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LanInfoResponse {
    pub lan_ip: String,
    pub port: u16,
    pub url: String,
    pub qr_svg: String,
    pub tv_ip: Option<String>,
    pub tv_name: Option<String>,
    pub tv_location: Option<String>,
    pub tv_serial: Option<String>,
    pub tv_mac: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DiscoverDeviceDto {
    pub name: String,
    pub model: String,
    pub serial: String,
    pub mac: Option<String>,
    pub power_mode: String,
    pub ecp_mode: String,
}

#[derive(Debug, Serialize)]
pub struct DiscoverResponse {
    pub found: bool,
    pub ip: Option<String>,
    pub method: DiscoveryMethod,
    pub rtt_ms: Option<u64>,
    pub device: Option<DiscoverDeviceDto>,
}

#[derive(Debug, Serialize)]
pub struct DevicesListResponse {
    pub active_device_id: Option<String>,
    pub devices: Vec<DeviceSummary>,
}

#[derive(Debug, Serialize)]
pub struct ActivateDeviceResponse {
    pub ok: bool,
    pub active_device_id: String,
    pub device: DeviceSummary,
    pub devices: Vec<DeviceSummary>,
}

#[derive(Debug, Serialize)]
pub struct DeleteDeviceResponse {
    pub ok: bool,
    pub deleted_id: String,
    pub active_device_id: Option<String>,
    pub devices: Vec<DeviceSummary>,
}

#[derive(Debug, Deserialize)]
pub struct FireTvPinDisplayRequest {
    pub ip: String,
    pub friendly_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FireTvPinDisplayResponse {
    pub ok: bool,
    pub ip: String,
    pub displayed: bool,
}

#[derive(Debug, Deserialize)]
pub struct FireTvPinVerifyRequest {
    pub ip: String,
    pub pin: String,
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FireTvPinVerifyResponse {
    pub ok: bool,
    pub ip: String,
    pub paired: bool,
    pub client_token: String,
}

#[derive(Debug, Deserialize)]
pub struct FireTvAdbConnectRequest {
    pub ip: String,
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FireTvAdbConnectResponse {
    pub ok: bool,
    pub ip: String,
    pub authorized: bool,
    pub model: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct WebOsPairStartRequest {
    pub ip: String,
    #[serde(default)]
    pub pairing_type: LgWebOsPairingType,
    #[serde(default)]
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WebOsPairStartResponse {
    pub ok: bool,
    pub ip: String,
    pub paired: bool,
    pub awaiting_pin: bool,
    pub client_key: Option<String>,
    pub mac: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub sw_version: Option<String>,
    pub port: u16,
    pub use_ssl: bool,
}

#[derive(Debug, Deserialize)]
pub struct WebOsPairPinRequest {
    pub ip: String,
    pub pin: String,
    #[serde(default)]
    pub device_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WebOsPairPinResponse {
    pub ok: bool,
    pub ip: String,
    pub paired: bool,
    pub client_key: Option<String>,
    pub mac: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub sw_version: Option<String>,
    pub port: u16,
    pub use_ssl: bool,
}

pub fn render_qr_svg(content: &str) -> String {
    match QrCode::new(content.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color<'_>>()
            .min_dimensions(200, 200)
            .quiet_zone(true)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .build(),
        Err(_) => String::new(),
    }
}

async fn get_lan_info(State(state): State<Arc<AppState>>) -> Json<LanInfoResponse> {
    let lan_ip = state
        .lan
        .detect_local_lan_ip()
        .await
        .unwrap_or(Ipv4Addr::new(127, 0, 0, 1));
    let port = state.config.port;
    let url = format!("http://{lan_ip}:{port}");
    let qr_svg = render_qr_svg(&url);

    let active = state.active_device().await;
    let tv_ip = active.as_ref().and_then(|d| d.ip.map(|ip| ip.to_string()));
    let tv_name = active
        .as_ref()
        .map(|d| {
            d.friendly_name
                .clone()
                .or_else(|| d.device_info.as_ref().map(|i| i.friendly_device_name.clone()))
                .unwrap_or_else(|| match d.kind {
                    DeviceKind::RokuEcp => "Hisense Roku TV 40H4+".to_string(),
                    DeviceKind::FireTv => "Fire TV Stick".to_string(),
                    DeviceKind::LgWebOs => "LG webOS TV".to_string(),
                    DeviceKind::AndroidTv => "Android TV".to_string(),
                })
        })
        .or_else(|| Some("Hisense Roku TV 40H4+".to_string()));
    let tv_location = active
        .as_ref()
        .and_then(|d| {
            d.room.clone().or_else(|| {
                d.device_info
                    .as_ref()
                    .and_then(|i| i.network_name.clone())
            })
        })
        .or_else(|| Some("Cuarto de estar".to_string()));
    let tv_serial = active.as_ref().and_then(|d| {
        d.device_info
            .as_ref()
            .map(|i| i.serial_number.clone())
            .or_else(|| d.serial.clone())
    });
    let tv_mac = active.as_ref().and_then(|d| {
        d.device_info
            .as_ref()
            .and_then(|i| i.mac_address.clone())
            .or_else(|| d.mac.map(|m| m.to_string()))
    });

    Json(LanInfoResponse {
        lan_ip: lan_ip.to_string(),
        port,
        url,
        qr_svg,
        tv_ip,
        tv_name,
        tv_location,
        tv_serial,
        tv_mac,
    })
}

async fn get_devices(State(state): State<Arc<AppState>>) -> Json<DevicesListResponse> {
    let reg = state.registry.read().await;
    Json(DevicesListResponse {
        active_device_id: reg.active_device_id.clone(),
        devices: reg.summaries(),
    })
}

async fn post_activate_device(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ActivateDeviceResponse>, AppError> {
    let activated = state.activate_device(&id).await?;
    let devices = state.registry.read().await.summaries();
    let device_summary = activated.summary(true);

    // Emit fresh state/audio/timer snapshots immediately so UI switches in <50ms
    let sse_state = build_state_payload(&state).await;
    let sse_audio = build_audio_payload(&state).await;
    let sse_timer = build_timer_payload(&state).await;
    state.emit_sse("state", sse_state);
    state.emit_sse("audio", sse_audio);
    state.emit_sse("timer", sse_timer);

    Ok(Json(ActivateDeviceResponse {
        ok: true,
        active_device_id: activated.id,
        device: device_summary,
        devices,
    }))
}

async fn delete_device(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<DeleteDeviceResponse>, AppError> {
    // Verify existence before cancelling active controls so deleting a missing ID is a pure 404
    let exists = state.registry.read().await.get(&id).is_some();
    if !exists {
        return Err(DiagnosticIncident::device_not_found(format!(
            "No existe ningún dispositivo registrado con id '{id}'."
        ))
        .into());
    }

    // Cancel any in-flight volume ramp, macro, or held key before removing the device
    state.cancel_in_flight_controls().await;

    // Cancel any per-device sleep timer before deleting
    {
        let mut timers = state.sleep_timers.lock().await;
        if let Some(mut t) = timers.remove(&id) {
            if let Some(tok) = t.cancel_token.take() {
                tok.cancel();
            }
        }
    }

    let (removed, active_device_id, devices) = {
        let mut reg = state.registry.write().await;
        let Some(removed) = reg.remove(&id) else {
            return Err(DiagnosticIncident::device_not_found(format!(
                "No existe ningún dispositivo registrado con id '{id}'."
            ))
            .into());
        };
        (removed, reg.active_device_id.clone(), reg.summaries())
    };

    if removed.kind == DeviceKind::LgWebOs {
        if let Some(ip) = removed.ip {
            state.webos.disconnect(ip).await;
        }
    }

    state.persist_registry().await?;

    state.emit_sse(
        "devices",
        json!({
            "active_device_id": active_device_id,
            "devices": devices,
        }),
    );
    let sse_state = build_state_payload(&state).await;
    let sse_audio = build_audio_payload(&state).await;
    let sse_timer = build_timer_payload(&state).await;
    state.emit_sse("state", sse_state);
    state.emit_sse("audio", sse_audio);
    state.emit_sse("timer", sse_timer);
    state.notify_user_activity();

    Ok(Json(DeleteDeviceResponse {
        ok: true,
        deleted_id: id,
        active_device_id,
        devices,
    }))
}

async fn post_firetv_pin_display(
    State(state): State<Arc<AppState>>,
    Json(req): Json<FireTvPinDisplayRequest>,
) -> Result<Json<FireTvPinDisplayResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let friendly = req
        .friendly_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Control TV Hub");

    // Best-effort DIAL wake so :8080 Lightning service is active before requesting PIN
    let _ = state.firetv.wake_dial(ip).await;
    if let Err(err) = state.firetv.pin_display(ip, friendly).await {
        state.record_and_emit_rca(err.incident().clone());
        return Err(err);
    }

    Ok(Json(FireTvPinDisplayResponse {
        ok: true,
        ip: ip.to_string(),
        displayed: true,
    }))
}

async fn post_firetv_pin_verify(
    State(state): State<Arc<AppState>>,
    Json(req): Json<FireTvPinVerifyRequest>,
) -> Result<Json<FireTvPinVerifyResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let pin = req.pin.trim();
    if pin.len() != 4 || !pin.chars().all(|c| c.is_ascii_digit()) {
        let inc = DiagnosticIncident::firetv_pin_invalid(format!(
            "Formato de PIN inválido: '{pin}' (se esperan 4 dígitos)."
        ));
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    let token = match state.firetv.pin_verify(ip, pin).await {
        Ok(tok) => tok,
        Err(err) => {
            state.record_and_emit_rca(err.incident().clone());
            return Err(err);
        }
    };

    // If a matching Fire TV device is already registered, persist its new client_token immediately
    let updated_existing = {
        let mut reg = state.registry.write().await;
        let target = if let Some(ref dev_id) = req.device_id {
            reg.get_mut(dev_id)
        } else {
            reg.devices
                .iter_mut()
                .find(|d| d.kind == DeviceKind::FireTv && d.ip == Some(ip))
        };
        if let Some(dev) = target {
            let cfg = dev.firetv_config.get_or_insert_with(FireTvConfig::default);
            cfg.client_token = Some(token.clone());
            if cfg.adb_enabled {
                cfg.protocol_mode = FireTvProtocolMode::Hybrid;
            } else {
                cfg.protocol_mode = FireTvProtocolMode::LightningPin;
            }
            dev.updated_at = Utc::now().to_rfc3339();
            true
        } else {
            false
        }
    };

    if updated_existing {
        let _ = state.persist_registry().await;
        let (active_id, summaries) = {
            let reg = state.registry.read().await;
            (reg.active_device_id.clone(), reg.summaries())
        };
        state.emit_sse(
            "devices",
            json!({
                "active_device_id": active_id,
                "devices": summaries,
            }),
        );
        let sse_state = build_state_payload(&state).await;
        state.emit_sse("state", sse_state);
    }

    Ok(Json(FireTvPinVerifyResponse {
        ok: true,
        ip: ip.to_string(),
        paired: true,
        client_token: token,
    }))
}

async fn post_firetv_adb_connect(
    State(state): State<Arc<AppState>>,
    Json(req): Json<FireTvAdbConnectRequest>,
) -> Result<Json<FireTvAdbConnectResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let keys = state.storage.load_or_create_adb_keys().await?;

    if let Err(err) = state.firetv.adb_connect(ip, &keys).await {
        state.record_and_emit_rca(err.incident().clone());
        return Err(err);
    }

    let mut model: Option<String> = None;
    let updated_existing = {
        let mut reg = state.registry.write().await;
        let target = if let Some(ref dev_id) = req.device_id {
            reg.get_mut(dev_id)
        } else {
            reg.devices
                .iter_mut()
                .find(|d| d.kind == DeviceKind::FireTv && d.ip == Some(ip))
        };
        if let Some(dev) = target {
            model = dev.model_name.clone();
            let cfg = dev.firetv_config.get_or_insert_with(FireTvConfig::default);
            cfg.adb_enabled = true;
            cfg.adb_authorized = true;
            cfg.protocol_mode = if cfg.has_client_token() {
                FireTvProtocolMode::Hybrid
            } else {
                FireTvProtocolMode::AdbOnly
            };
            dev.updated_at = Utc::now().to_rfc3339();
            true
        } else {
            false
        }
    };

    if updated_existing {
        let _ = state.persist_registry().await;
        let (active_id, summaries) = {
            let reg = state.registry.read().await;
            (reg.active_device_id.clone(), reg.summaries())
        };
        state.emit_sse(
            "devices",
            json!({
                "active_device_id": active_id,
                "devices": summaries,
            }),
        );
        let sse_state = build_state_payload(&state).await;
        state.emit_sse("state", sse_state);
    }

    Ok(Json(FireTvAdbConnectResponse {
        ok: true,
        ip: ip.to_string(),
        authorized: true,
        model,
    }))
}

async fn resolve_webos_mac(
    state: &AppState,
    ip: PrivateIpv4,
    mac_from_tv: Option<&str>,
) -> Option<MacAddress> {
    if let Some(raw) = mac_from_tv {
        if let Ok(parsed) = MacAddress::parse(raw) {
            return Some(parsed);
        }
    }
    state.lan.arp_lookup_by_ip(ip).await.ok().flatten()
}

#[allow(clippy::too_many_arguments)]
async fn persist_webos_pairing_if_registered(
    state: &AppState,
    ip: PrivateIpv4,
    device_id: Option<&str>,
    pairing_type: LgWebOsPairingType,
    client_key: Option<&str>,
    mac: Option<MacAddress>,
    friendly_name: Option<&str>,
    model_name: Option<&str>,
    sw_version: Option<&str>,
    port: u16,
    use_ssl: bool,
) {
    let Some(key) = client_key.map(str::trim).filter(|k| !k.is_empty()) else {
        return;
    };

    let updated_existing = {
        let mut reg = state.registry.write().await;
        let target = if let Some(dev_id) = device_id {
            reg.get_mut(dev_id).filter(|d| d.kind == DeviceKind::LgWebOs)
        } else {
            reg.devices
                .iter_mut()
                .find(|d| d.kind == DeviceKind::LgWebOs && d.ip == Some(ip))
        };
        if let Some(dev) = target {
            let cfg = dev.webos_config.get_or_insert_with(LgWebOsConfig::default);
            cfg.client_key = Some(key.to_string());
            cfg.port = port;
            cfg.use_ssl = use_ssl;
            cfg.pairing_type = pairing_type;
            if let Some(sw) = sw_version {
                cfg.sw_version = Some(sw.to_string());
            }
            if let Some(m) = mac {
                dev.mac = Some(m);
            }
            if dev.friendly_name.is_none() {
                if let Some(f) = friendly_name {
                    dev.friendly_name = Some(f.to_string());
                }
            }
            if let Some(m) = model_name {
                dev.model_name = Some(m.to_string());
            }
            dev.online = true;
            dev.power_mode = PowerMode::PowerOn;
            dev.last_seen_at = Some(Utc::now().to_rfc3339());
            dev.updated_at = Utc::now().to_rfc3339();
            true
        } else {
            false
        }
    };

    if updated_existing {
        let _ = state.persist_registry().await;
        let (active_id, summaries) = {
            let reg = state.registry.read().await;
            (reg.active_device_id.clone(), reg.summaries())
        };
        state.emit_sse(
            "devices",
            json!({
                "active_device_id": active_id,
                "devices": summaries,
            }),
        );
        let sse_state = build_state_payload(state).await;
        state.emit_sse("state", sse_state);
    }
}

async fn post_webos_pair_start(
    State(state): State<Arc<AppState>>,
    Json(req): Json<WebOsPairStartRequest>,
) -> Result<Json<WebOsPairStartResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;

    let existing_key = if req.pairing_type == LgWebOsPairingType::Prompt {
        let reg = state.registry.read().await;
        let matched = if let Some(ref dev_id) = req.device_id {
            reg.get(dev_id).filter(|d| d.kind == DeviceKind::LgWebOs)
        } else {
            reg.devices
                .iter()
                .find(|d| d.kind == DeviceKind::LgWebOs && d.ip == Some(ip))
        };
        matched
            .and_then(|d| d.webos_config.as_ref())
            .and_then(|c| c.client_key.clone())
            .filter(|k| !k.trim().is_empty())
    } else {
        None
    };

    let res = match state
        .webos
        .start_pairing(ip, req.pairing_type, existing_key.as_deref())
        .await
    {
        Ok(r) => r,
        Err(err) => {
            state.record_and_emit_rca(err.incident().clone());
            return Err(err);
        }
    };

    let resolved_mac = if res.paired {
        resolve_webos_mac(&state, ip, res.mac_from_tv.as_deref()).await
    } else {
        None
    };

    if res.paired {
        persist_webos_pairing_if_registered(
            &state,
            ip,
            req.device_id.as_deref(),
            req.pairing_type,
            res.client_key.as_deref(),
            resolved_mac,
            res.friendly_name.as_deref(),
            res.model_name.as_deref(),
            res.sw_version.as_deref(),
            res.port,
            res.use_ssl,
        )
        .await;
    }

    Ok(Json(WebOsPairStartResponse {
        ok: true,
        ip: ip.to_string(),
        paired: res.paired,
        awaiting_pin: res.awaiting_pin,
        client_key: res.client_key,
        mac: resolved_mac.map(|m| m.to_string()),
        friendly_name: res.friendly_name,
        model_name: res.model_name,
        sw_version: res.sw_version,
        port: res.port,
        use_ssl: res.use_ssl,
    }))
}

async fn post_webos_pair_pin(
    State(state): State<Arc<AppState>>,
    Json(req): Json<WebOsPairPinRequest>,
) -> Result<Json<WebOsPairPinResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let pin = req.pin.trim();
    if pin.len() != 8 || !pin.chars().all(|c| c.is_ascii_digit()) {
        let inc = DiagnosticIncident::webos_pin_invalid(format!(
            "Formato de PIN inválido: '{pin}' (se esperan exactamente 8 dígitos numéricos)."
        ));
        state.record_and_emit_rca(inc.clone());
        return Err(inc.into());
    }

    let res = match state.webos.verify_pin(ip, pin).await {
        Ok(r) => r,
        Err(err) => {
            state.record_and_emit_rca(err.incident().clone());
            return Err(err);
        }
    };

    let resolved_mac = resolve_webos_mac(&state, ip, res.mac_from_tv.as_deref()).await;

    if res.paired {
        persist_webos_pairing_if_registered(
            &state,
            ip,
            req.device_id.as_deref(),
            LgWebOsPairingType::Pin,
            res.client_key.as_deref(),
            resolved_mac,
            res.friendly_name.as_deref(),
            res.model_name.as_deref(),
            res.sw_version.as_deref(),
            res.port,
            res.use_ssl,
        )
        .await;
    }

    Ok(Json(WebOsPairPinResponse {
        ok: true,
        ip: ip.to_string(),
        paired: res.paired,
        client_key: res.client_key,
        mac: resolved_mac.map(|m| m.to_string()),
        friendly_name: res.friendly_name,
        model_name: res.model_name,
        sw_version: res.sw_version,
        port: res.port,
        use_ssl: res.use_ssl,
    }))
}

async fn post_discover(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DeviceQuery>,
) -> Result<Json<DiscoverResponse>, AppError> {
    let target_dev = {
        let reg = state.registry.read().await;
        reg.resolve(query.device_id.as_deref()).cloned()
    };

    if let Some(dev) = target_dev.as_ref() {
        match dev.kind {
            DeviceKind::FireTv => return discover_fire_tv(&state, dev).await,
            DeviceKind::LgWebOs => return discover_webos(&state, dev).await,
            DeviceKind::AndroidTv => return discover_androidtv(&state, dev).await,
            DeviceKind::RokuEcp => {}
        }
    }

    let (target_id, prev_ip, target_serial, target_mac) = match target_dev {
        Some(d) => (Some(d.id), d.ip, d.serial, d.mac),
        None => (None, None, None, None),
    };

    // Level 1: Cached / configured IP validating serial number
    if let Some(ip) = prev_ip {
        let started = Instant::now();
        if let Ok(info) = state.ecp.get_device_info(ip).await {
            let serial_matches = target_serial
                .as_deref()
                .map(|s| info.serial_number.eq_ignore_ascii_case(s))
                .unwrap_or(true);
            if serial_matches {
                let rtt = started.elapsed().as_millis() as u64;
                return Ok(Json(
                    finalize_roku_discovery(
                        &state,
                        target_id.as_deref(),
                        ip,
                        info,
                        DiscoveryMethod::CachedIp,
                        rtt,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    let local_lan = state.lan.detect_local_lan_ip().await;

    // Level 2: SSDP Multicast 239.255.255.250:1900
    let mut ssdp_empty = false;
    if let Ok(candidates) = state.lan.ssdp_discover(local_lan, 1500).await {
        if candidates.is_empty() {
            ssdp_empty = true;
        } else if let Some((ip, info, rtt)) =
            pick_matching_device(&state, &candidates, target_serial.as_deref()).await
        {
            return Ok(Json(
                finalize_roku_discovery(
                    &state,
                    target_id.as_deref(),
                    ip,
                    info,
                    DiscoveryMethod::SsdpMulticast,
                    rtt,
                    prev_ip,
                )
                .await,
            ));
        }
    } else {
        ssdp_empty = true;
    }

    // Level 3: ARP table lookup by known MAC
    if let Some(mac) = target_mac {
        if let Ok(Some(arp_ip)) = state.lan.arp_lookup_by_mac(&mac).await {
            let started = Instant::now();
            if let Ok(info) = state.ecp.get_device_info(arp_ip).await {
                let rtt = started.elapsed().as_millis() as u64;
                if ssdp_empty {
                    state.record_and_emit_rca(DiagnosticIncident::ssdp_multicast_blocked(
                        format!(
                            "0 respuestas SSDP :1900; TV encontrada vía tabla ARP en {arp_ip} (MAC {mac})."
                        ),
                    ));
                }
                return Ok(Json(
                    finalize_roku_discovery(
                        &state,
                        target_id.as_deref(),
                        arp_ip,
                        info,
                        DiscoveryMethod::ArpTable,
                        rtt,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    // Level 4: Concurrent /24 TCP :8060 subnet scan
    let scan_base = local_lan
        .and_then(|ip| PrivateIpv4::new(ip).ok())
        .or(prev_ip);
    if let Some(base_ip) = scan_base {
        if let Ok(candidates) = state.lan.scan_subnet_ecp(base_ip, 350).await {
            if let Some((ip, info, rtt)) =
                pick_matching_device(&state, &candidates, target_serial.as_deref()).await
            {
                if ssdp_empty {
                    state.record_and_emit_rca(DiagnosticIncident::ssdp_multicast_blocked(
                        format!(
                            "0 respuestas SSDP :1900; TV encontrada por escaneo TCP /24 en {ip}."
                        ),
                    ));
                }
                return Ok(Json(
                    finalize_roku_discovery(
                        &state,
                        target_id.as_deref(),
                        ip,
                        info,
                        DiscoveryMethod::SubnetScan,
                        rtt,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    // Not found -> if we know the MAC, diagnose WoWLAN deep sleep; otherwise DeviceNotFound
    if let Some(mac) = target_mac {
        let incident = DiagnosticIncident::tv_deep_sleep_wowlan(
            &mac.to_string(),
            "Ningún nivel de descubrimiento (caché, SSDP, ARP, escaneo /24) obtuvo respuesta en :8060.",
        );
        state.record_and_emit_rca(incident.clone());
        return Err(incident.into());
    }

    let incident = DiagnosticIncident::device_not_found(
        "Cascada de descubrimiento de 4 niveles completada sin hallar ninguna Roku TV en :8060.",
    );
    state.record_and_emit_rca(incident.clone());
    Err(incident.into())
}

async fn discover_fire_tv(
    state: &AppState,
    dev: &DeviceRuntimeState,
) -> Result<Json<DiscoverResponse>, AppError> {
    let prev_ip = dev.ip;
    let token = dev
        .firetv_config
        .as_ref()
        .and_then(|c| c.client_token.as_deref());

    // Level 1: Cached IP
    if let Some(ip) = prev_ip {
        let started = Instant::now();
        let reachable = if let Some(tok) = token {
            state.firetv.get_status(ip, tok).await.is_ok()
        } else {
            state.firetv.probe_reachable(ip, 500).await
        };
        if reachable {
            let rtt = started.elapsed().as_millis() as u64;
            return Ok(Json(
                finalize_firetv_discovery(
                    state,
                    &dev.id,
                    ip,
                    dev.friendly_name.clone(),
                    dev.model_name.clone(),
                    dev.serial.clone(),
                    dev.mac.map(|m| m.to_string()),
                    DiscoveryMethod::CachedIp,
                    rtt,
                    prev_ip,
                )
                .await,
            ));
        }
    }

    let local_lan = state.lan.detect_local_lan_ip().await;

    // Level 2: SSDP DIAL
    if let Ok(dials) = state.lan.ssdp_discover_dial(local_lan, 1500).await {
        let matched = dials
            .iter()
            .find(|d| {
                d.is_amazon_fire_tv()
                    && dev
                        .serial
                        .as_deref()
                        .is_none_or(|s| d.udn.as_deref() == Some(s))
            })
            .or_else(|| dials.iter().find(|d| d.is_amazon_fire_tv()));
        if let Some(dial) = matched {
            return Ok(Json(
                finalize_firetv_discovery(
                    state,
                    &dev.id,
                    dial.ip,
                    dial.friendly_name.clone().or_else(|| dev.friendly_name.clone()),
                    dial.model_name.clone().or_else(|| dev.model_name.clone()),
                    dial.udn.clone().or_else(|| dev.serial.clone()),
                    dial.wakeup_mac.clone().or_else(|| dev.mac.map(|m| m.to_string())),
                    DiscoveryMethod::SsdpDial,
                    10,
                    prev_ip,
                )
                .await,
            ));
        }
    }

    // Level 3: ARP table by known MAC
    if let Some(mac) = dev.mac {
        if let Ok(Some(arp_ip)) = state.lan.arp_lookup_by_mac(&mac).await {
            let started = Instant::now();
            if state.firetv.probe_reachable(arp_ip, 500).await {
                let rtt = started.elapsed().as_millis() as u64;
                return Ok(Json(
                    finalize_firetv_discovery(
                        state,
                        &dev.id,
                        arp_ip,
                        dev.friendly_name.clone(),
                        dev.model_name.clone(),
                        dev.serial.clone(),
                        Some(mac.to_string()),
                        DiscoveryMethod::ArpTable,
                        rtt,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    // Level 4: /24 subnet scan on :8009 / :8080 / :5555
    let scan_base = local_lan
        .and_then(|ip| PrivateIpv4::new(ip).ok())
        .or(prev_ip);
    if let Some(base_ip) = scan_base {
        if let Ok(hits) = state
            .lan
            .scan_subnet_ports(base_ip, &[8009, 8080, 5555], 350)
            .await
        {
            if let Some(&(ip, _port)) = hits.first() {
                return Ok(Json(
                    finalize_firetv_discovery(
                        state,
                        &dev.id,
                        ip,
                        dev.friendly_name.clone(),
                        dev.model_name.clone(),
                        dev.serial.clone(),
                        dev.mac.map(|m| m.to_string()),
                        DiscoveryMethod::SubnetScan,
                        20,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    let incident = DiagnosticIncident::firetv_request_failed(
        "discover",
        "No se pudo localizar el Fire TV Stick en la LAN (:8009 / :8080 / :5555). Verifica alimentación AC de pared.",
    )
    .with_device_room(dev.room.clone());
    state.record_and_emit_rca(incident.clone());
    Err(incident.into())
}

#[allow(clippy::too_many_arguments)]
async fn finalize_firetv_discovery(
    state: &AppState,
    device_id: &str,
    ip: PrivateIpv4,
    friendly_name: Option<String>,
    model_name: Option<String>,
    serial: Option<String>,
    mac: Option<String>,
    method: DiscoveryMethod,
    rtt_ms: u64,
    prev_ip: Option<PrivateIpv4>,
) -> DiscoverResponse {
    state.diagnostics.set_last_rtt_ms(rtt_ms);
    if let Some(old_ip) = prev_ip {
        if old_ip != ip {
            state.record_and_emit_rca(DiagnosticIncident::dhcp_ip_drift_healed(
                &old_ip.to_string(),
                &ip.to_string(),
                serial.as_deref().unwrap_or(device_id),
            ));
        }
    }

    {
        let mut reg = state.registry.write().await;
        if let Some(dev) = reg.get_mut(device_id) {
            dev.ip = Some(ip);
            if let Some(ref m) = mac {
                if let Ok(parsed) = MacAddress::parse(m) {
                    dev.mac = Some(parsed);
                }
            }
            if serial.is_some() {
                dev.serial = serial.clone();
            }
            if friendly_name.is_some() {
                dev.friendly_name = friendly_name.clone();
            }
            if model_name.is_some() {
                dev.model_name = model_name.clone();
            }
            dev.discovery_method = method;
            dev.online = true;
            dev.power_mode = PowerMode::PowerOn;
            dev.last_rtt_ms = Some(rtt_ms);
            dev.last_seen_at = Some(Utc::now().to_rfc3339());
            dev.updated_at = Utc::now().to_rfc3339();
        }
    }

    let _ = state.persist_registry().await;
    state.notify_user_activity();

    DiscoverResponse {
        found: true,
        ip: Some(ip.to_string()),
        method,
        rtt_ms: Some(rtt_ms),
        device: Some(DiscoverDeviceDto {
            name: friendly_name.unwrap_or_else(|| "Fire TV Stick".to_string()),
            model: model_name.unwrap_or_else(|| "Fire TV".to_string()),
            serial: serial.unwrap_or_default(),
            mac,
            power_mode: "PowerOn".to_string(),
            ecp_mode: "firetv_lightning".to_string(),
        }),
    }
}

async fn discover_webos(
    state: &AppState,
    dev: &DeviceRuntimeState,
) -> Result<Json<DiscoverResponse>, AppError> {
    let prev_ip = dev.ip;

    // Level 1: Cached IP probe on :3001 / :3000
    if let Some(ip) = prev_ip {
        let started = Instant::now();
        if let Some((port, use_ssl)) = state.webos.probe_port(ip, 500).await {
            let rtt = started.elapsed().as_millis() as u64;
            let mac = dev.mac.map(|m| m.to_string());
            let mac = if mac.is_some() {
                mac
            } else {
                state
                    .lan
                    .arp_lookup_by_ip(ip)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.to_string())
            };
            return Ok(Json(
                finalize_webos_discovery(
                    state,
                    &dev.id,
                    ip,
                    port,
                    use_ssl,
                    dev.friendly_name.clone(),
                    dev.model_name.clone(),
                    dev.serial.clone(),
                    mac,
                    DiscoveryMethod::CachedIp,
                    rtt,
                    prev_ip,
                )
                .await,
            ));
        }
    }

    let local_lan = state.lan.detect_local_lan_ip().await;

    // Level 2: SSDP urn:lge-com:service:webos-second-screen:1 / DIAL / UPnP
    if let Ok(descs) = state.lan.ssdp_discover_webos(local_lan, 1500).await {
        let matched = descs
            .iter()
            .find(|d| {
                d.is_lg_webos()
                    && dev
                        .serial
                        .as_deref()
                        .is_none_or(|s| d.udn.as_deref() == Some(s))
            })
            .or_else(|| descs.iter().find(|d| d.is_lg_webos()));
        if let Some(desc) = matched {
            let started = Instant::now();
            let (port, use_ssl) = state
                .webos
                .probe_port(desc.ip, 500)
                .await
                .unwrap_or((3001, true));
            let rtt = started.elapsed().as_millis() as u64;
            let mac = desc
                .wakeup_mac
                .clone()
                .or_else(|| dev.mac.map(|m| m.to_string()));
            let mac = if mac.is_some() {
                mac
            } else {
                state
                    .lan
                    .arp_lookup_by_ip(desc.ip)
                    .await
                    .ok()
                    .flatten()
                    .map(|m| m.to_string())
            };
            return Ok(Json(
                finalize_webos_discovery(
                    state,
                    &dev.id,
                    desc.ip,
                    port,
                    use_ssl,
                    desc.friendly_name
                        .clone()
                        .or_else(|| dev.friendly_name.clone()),
                    desc.model_number
                        .clone()
                        .or_else(|| desc.model_name.clone())
                        .or_else(|| dev.model_name.clone()),
                    desc.udn.clone().or_else(|| dev.serial.clone()),
                    mac,
                    DiscoveryMethod::SsdpMulticast,
                    rtt,
                    prev_ip,
                )
                .await,
            ));
        }
    }

    // Level 3: ARP table lookup by known MAC
    if let Some(mac) = dev.mac {
        if let Ok(Some(arp_ip)) = state.lan.arp_lookup_by_mac(&mac).await {
            let started = Instant::now();
            if let Some((port, use_ssl)) = state.webos.probe_port(arp_ip, 500).await {
                let rtt = started.elapsed().as_millis() as u64;
                return Ok(Json(
                    finalize_webos_discovery(
                        state,
                        &dev.id,
                        arp_ip,
                        port,
                        use_ssl,
                        dev.friendly_name.clone(),
                        dev.model_name.clone(),
                        dev.serial.clone(),
                        Some(mac.to_string()),
                        DiscoveryMethod::ArpTable,
                        rtt,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    // Level 4: /24 subnet scan on :3001 / :3000
    let scan_base = local_lan
        .and_then(|ip| PrivateIpv4::new(ip).ok())
        .or(prev_ip);
    if let Some(base_ip) = scan_base {
        if let Ok(hits) = state
            .lan
            .scan_subnet_ports(base_ip, &[3001, 3000], 350)
            .await
        {
            if let Some(&(ip, port)) = hits
                .iter()
                .find(|(_, p)| *p == 3001)
                .or_else(|| hits.first())
            {
                let use_ssl = port == 3001;
                let mac = dev.mac.map(|m| m.to_string());
                let mac = if mac.is_some() {
                    mac
                } else {
                    state
                        .lan
                        .arp_lookup_by_ip(ip)
                        .await
                        .ok()
                        .flatten()
                        .map(|m| m.to_string())
                };
                return Ok(Json(
                    finalize_webos_discovery(
                        state,
                        &dev.id,
                        ip,
                        port,
                        use_ssl,
                        dev.friendly_name.clone(),
                        dev.model_name.clone(),
                        dev.serial.clone(),
                        mac,
                        DiscoveryMethod::SubnetScan,
                        20,
                        prev_ip,
                    )
                    .await,
                ));
            }
        }
    }

    let ip_label = prev_ip
        .map(|i| i.to_string())
        .unwrap_or_else(|| dev.id.clone());
    let incident = if dev.mac.is_some() {
        DiagnosticIncident::webos_mobile_tv_on_disabled(
            &ip_label,
            "No se pudo localizar la TV LG webOS en :3001/:3000 (caché, SSDP, ARP, escaneo /24).",
        )
    } else {
        DiagnosticIncident::device_not_found(
            "No se pudo localizar la TV LG webOS en la LAN (:3001 / :3000).",
        )
    }
    .with_device_room(dev.room.clone());
    state.record_and_emit_rca(incident.clone());
    Err(incident.into())
}

#[allow(clippy::too_many_arguments)]
async fn finalize_webos_discovery(
    state: &AppState,
    device_id: &str,
    ip: PrivateIpv4,
    port: u16,
    use_ssl: bool,
    friendly_name: Option<String>,
    model_name: Option<String>,
    serial: Option<String>,
    mac: Option<String>,
    method: DiscoveryMethod,
    rtt_ms: u64,
    prev_ip: Option<PrivateIpv4>,
) -> DiscoverResponse {
    state.diagnostics.set_last_rtt_ms(rtt_ms);
    if let Some(old_ip) = prev_ip {
        if old_ip != ip {
            state.record_and_emit_rca(DiagnosticIncident::dhcp_ip_drift_healed(
                &old_ip.to_string(),
                &ip.to_string(),
                serial.as_deref().unwrap_or(device_id),
            ));
        }
    }

    {
        let mut reg = state.registry.write().await;
        if let Some(dev) = reg.get_mut(device_id) {
            dev.ip = Some(ip);
            if let Some(ref m) = mac {
                if let Ok(parsed) = MacAddress::parse(m) {
                    dev.mac = Some(parsed);
                }
            }
            if serial.is_some() {
                dev.serial = serial.clone();
            }
            if friendly_name.is_some() {
                dev.friendly_name = friendly_name.clone();
            }
            if model_name.is_some() {
                dev.model_name = model_name.clone();
            }
            let cfg = dev.webos_config.get_or_insert_with(LgWebOsConfig::default);
            cfg.port = port;
            cfg.use_ssl = use_ssl;
            dev.discovery_method = method;
            dev.online = true;
            dev.power_mode = PowerMode::PowerOn;
            dev.last_rtt_ms = Some(rtt_ms);
            dev.last_seen_at = Some(Utc::now().to_rfc3339());
            dev.updated_at = Utc::now().to_rfc3339();
        }
    }

    let _ = state.persist_registry().await;
    state.notify_user_activity();

    DiscoverResponse {
        found: true,
        ip: Some(ip.to_string()),
        method,
        rtt_ms: Some(rtt_ms),
        device: Some(DiscoverDeviceDto {
            name: friendly_name.unwrap_or_else(|| "LG webOS TV".to_string()),
            model: model_name.unwrap_or_else(|| "LG webOS".to_string()),
            serial: serial.unwrap_or_default(),
            mac,
            power_mode: "PowerOn".to_string(),
            ecp_mode: if use_ssl {
                "webos_ssap_wss".to_string()
            } else {
                "webos_ssap_ws".to_string()
            },
        }),
    }
}

async fn pick_matching_device(
    state: &AppState,
    candidates: &[PrivateIpv4],
    target_serial: Option<&str>,
) -> Option<(PrivateIpv4, DeviceInfo, u64)> {
    let mut fallback: Option<(PrivateIpv4, DeviceInfo, u64)> = None;
    for &ip in candidates {
        let started = Instant::now();
        if let Ok(info) = state.ecp.get_device_info(ip).await {
            let rtt = started.elapsed().as_millis() as u64;
            if let Some(expected) = target_serial {
                if info.serial_number.eq_ignore_ascii_case(expected) {
                    return Some((ip, info, rtt));
                }
            } else {
                return Some((ip, info, rtt));
            }
            if fallback.is_none() {
                fallback = Some((ip, info, rtt));
            }
        }
    }
    fallback
}

async fn finalize_roku_discovery(
    state: &AppState,
    target_id: Option<&str>,
    ip: PrivateIpv4,
    info: DeviceInfo,
    method: DiscoveryMethod,
    rtt_ms: u64,
    prev_ip: Option<PrivateIpv4>,
) -> DiscoverResponse {
    state.diagnostics.set_last_rtt_ms(rtt_ms);

    if let Some(old_ip) = prev_ip {
        if old_ip != ip {
            state.record_and_emit_rca(DiagnosticIncident::dhcp_ip_drift_healed(
                &old_ip.to_string(),
                &ip.to_string(),
                &info.serial_number,
            ));
        }
    }

    if !info.ecp_setting_mode.is_permissive() {
        state.record_and_emit_rca(DiagnosticIncident::ecp_permission_limited(format!(
            "<ecp-setting-mode>{:?}</ecp-setting-mode> detectado durante descubrimiento en {ip}.",
            info.ecp_setting_mode
        )));
    }

    let parsed_mac = info
        .mac_address
        .as_deref()
        .and_then(|m| MacAddress::parse(m).ok());

    {
        let mut reg = state.registry.write().await;
        if let Some(dev) = reg.resolve_mut(target_id) {
            dev.ip = Some(ip);
            if let Some(m) = parsed_mac {
                dev.mac = Some(m);
            }
            if !info.serial_number.is_empty() {
                dev.serial = Some(info.serial_number.clone());
            }
            dev.friendly_name = Some(info.friendly_device_name.clone());
            dev.model_name = Some(info.model_name.clone());
            dev.power_mode = info.power_mode.clone();
            dev.device_info = Some(info.clone());
            dev.discovery_method = method;
            dev.online = true;
            dev.last_rtt_ms = Some(rtt_ms);
            dev.last_seen_at = Some(Utc::now().to_rfc3339());
            dev.updated_at = Utc::now().to_rfc3339();
        } else {
            let new_id = slugify_device_id(DeviceKind::RokuEcp, None, "principal");
            reg.upsert(DeviceRuntimeState {
                id: new_id,
                kind: DeviceKind::RokuEcp,
                ip: Some(ip),
                mac: parsed_mac,
                serial: Some(info.serial_number.clone()),
                friendly_name: Some(info.friendly_device_name.clone()),
                model_name: Some(info.model_name.clone()),
                room: None,
                configured: false,
                firetv_config: None,
                webos_config: None,
                androidtv_config: None,
                favorites: Vec::new(),
                hidden_apps: Vec::new(),
                app_order: Vec::new(),
                device_info: Some(info.clone()),
                firetv_status: None,
                firetv_adb_state: None,
                active_app: None,
                audio: None,
                power_mode: info.power_mode.clone(),
                discovery_method: method,
                online: true,
                last_rtt_ms: Some(rtt_ms),
                last_seen_at: Some(Utc::now().to_rfc3339()),
                updated_at: Utc::now().to_rfc3339(),
            });
        }
    }

    let _ = state.persist_registry().await;
    state.notify_user_activity();

    let power_mode_str = format_power_mode(&info.power_mode);
    let ecp_mode_str = format_ecp_mode(&info.ecp_setting_mode);

    DiscoverResponse {
        found: true,
        ip: Some(ip.to_string()),
        method,
        rtt_ms: Some(rtt_ms),
        device: Some(DiscoverDeviceDto {
            name: info.friendly_device_name,
            model: info.model_name,
            serial: info.serial_number,
            mac: info.mac_address,
            power_mode: power_mode_str,
            ecp_mode: ecp_mode_str,
        }),
    }
}

#[derive(Debug, Serialize)]
pub struct SetupStatusResponse {
    pub configured: bool,
    pub active_device_id: Option<String>,
    pub device_kind: Option<DeviceKind>,
    pub ip: Option<String>,
    pub mac: Option<String>,
    pub serial: Option<String>,
    pub room: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct SetupScanRequest {
    pub manual_ip: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SetupScannedDevice {
    pub kind: DeviceKind,
    pub ip: String,
    pub friendly_name: String,
    pub model_name: String,
    pub serial: String,
    pub mac: Option<String>,
    pub power_mode: String,
    pub ecp_mode: Option<String>,
    pub ecp_permissive: bool,
    pub supports_wowlan: bool,
    pub requires_pin: bool,
    pub adb_port_open: bool,
    pub already_configured_id: Option<String>,
    pub rtt_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webos_config: Option<LgWebOsConfig>,
}

#[derive(Debug, Serialize)]
pub struct SetupScanResponse {
    pub devices: Vec<SetupScannedDevice>,
}

fn default_device_kind() -> DeviceKind {
    DeviceKind::RokuEcp
}

#[derive(Debug, Deserialize)]
pub struct SetupSaveRequest {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default = "default_device_kind")]
    pub kind: DeviceKind,
    pub ip: String,
    pub mac: Option<String>,
    pub serial: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub room: String,
    #[serde(default)]
    pub firetv_config: Option<FireTvConfig>,
    #[serde(default)]
    pub webos_config: Option<LgWebOsConfig>,
    #[serde(default)]
    pub androidtv_config: Option<AndroidTvConfig>,
}

#[derive(Debug, Serialize)]
pub struct SetupSaveResponse {
    pub ok: bool,
    pub status: SetupStatusResponse,
    pub device: DeviceSummary,
    pub active_device_id: String,
    pub devices: Vec<DeviceSummary>,
}

async fn build_setup_status(state: &AppState) -> SetupStatusResponse {
    let reg = state.registry.read().await;
    let configured = reg.devices.iter().any(|d| d.configured);
    let active = reg.active();
    SetupStatusResponse {
        configured,
        active_device_id: reg.active_device_id.clone(),
        device_kind: active.map(|d| d.kind),
        ip: active.and_then(|d| d.ip.map(|ip| ip.to_string())),
        mac: active.and_then(|d| {
            d.device_info
                .as_ref()
                .and_then(|i| i.mac_address.clone())
                .or_else(|| d.mac.map(|m| m.to_string()))
        }),
        serial: active.and_then(|d| {
            d.device_info
                .as_ref()
                .map(|i| i.serial_number.clone())
                .or_else(|| d.serial.clone())
        }),
        room: active.and_then(|d| d.room.clone()),
        friendly_name: active.and_then(|d| {
            d.friendly_name
                .clone()
                .or_else(|| d.device_info.as_ref().map(|i| i.friendly_device_name.clone()))
        }),
        model_name: active.and_then(|d| {
            d.model_name
                .clone()
                .or_else(|| d.device_info.as_ref().map(|i| i.model_name.clone()))
        }),
    }
}

async fn get_setup_status(State(state): State<Arc<AppState>>) -> Json<SetupStatusResponse> {
    Json(build_setup_status(&state).await)
}

async fn post_setup_scan(
    State(state): State<Arc<AppState>>,
    body: Option<Json<SetupScanRequest>>,
) -> Result<Json<SetupScanResponse>, AppError> {
    let manual_ip = body
        .and_then(|b| b.0.manual_ip)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let existing_devices = state.registry.read().await.devices.clone();

    let mut roku_candidates: Vec<PrivateIpv4> = Vec::new();
    let mut push_roku = |ip: PrivateIpv4| {
        if !roku_candidates.contains(&ip) {
            roku_candidates.push(ip);
        }
    };

    let mut dial_descs = Vec::new();
    let mut webos_descs = Vec::new();
    let mut firetv_port_hits: Vec<(PrivateIpv4, u16)> = Vec::new();
    let mut webos_port_hits: Vec<(PrivateIpv4, u16)> = Vec::new();
    let mut androidtv_port_hits: Vec<(PrivateIpv4, u16)> = Vec::new();

    if let Some(raw_ip) = manual_ip {
        let parsed = PrivateIpv4::parse(&raw_ip)?;
        push_roku(parsed);
        let (webos_probe, ftv_reachable, atv_cast) = tokio::join!(
            state.webos.probe_port(parsed, 500),
            state.firetv.probe_reachable(parsed, 500),
            state.androidtv.probe_cast_info(parsed),
        );
        if let Some((port, _use_ssl)) = webos_probe {
            webos_port_hits.push((parsed, port));
        } else if atv_cast.is_some() {
            androidtv_port_hits.push((parsed, 6466));
        } else if ftv_reachable {
            firetv_port_hits.push((parsed, 8080));
        }
    } else {
        for dev in &existing_devices {
            if let Some(ip) = dev.ip {
                match dev.kind {
                    DeviceKind::RokuEcp => push_roku(ip),
                    DeviceKind::FireTv => firetv_port_hits.push((ip, 8080)),
                    DeviceKind::LgWebOs => {
                        let p = dev
                            .webos_config
                            .as_ref()
                            .map(|c| c.port)
                            .unwrap_or(3001);
                        webos_port_hits.push((ip, p));
                    }
                    DeviceKind::AndroidTv => {
                        let p = dev
                            .androidtv_config
                            .as_ref()
                            .map(|c| c.control_port)
                            .unwrap_or(6466);
                        androidtv_port_hits.push((ip, p));
                    }
                }
            }
        }

        let local_lan = state.lan.detect_local_lan_ip().await;

        // Parallel SSDP ECP + SSDP DIAL + SSDP LG webOS
        let (ecp_res, dial_res, webos_res) = tokio::join!(
            state.lan.ssdp_discover(local_lan, 1400),
            state.lan.ssdp_discover_dial(local_lan, 1400),
            state.lan.ssdp_discover_webos(local_lan, 1400),
        );

        if let Ok(ssdp_ips) = ecp_res {
            for ip in ssdp_ips {
                push_roku(ip);
            }
        }
        if let Ok(descs) = dial_res {
            dial_descs = descs;
        }
        if let Ok(descs) = webos_res {
            webos_descs = descs;
        }

        if let Some(mac) = state.current_mac().await {
            if let Ok(Some(arp_ip)) = state.lan.arp_lookup_by_mac(&mac).await {
                push_roku(arp_ip);
            }
        }

        if let Some(base_ip) = local_lan.and_then(|ip| PrivateIpv4::new(ip).ok()) {
            let (ecp_scan, ftv_scan, webos_scan, atv_scan) = tokio::join!(
                state.lan.scan_subnet_ecp(base_ip, 350),
                state
                    .lan
                    .scan_subnet_ports(base_ip, &[8009, 8080, 5555], 350),
                state.lan.scan_subnet_ports(base_ip, &[3001, 3000], 350),
                state.lan.scan_subnet_ports(base_ip, &[6466], 350),
            );
            if let Ok(scan_ips) = ecp_scan {
                for ip in scan_ips {
                    push_roku(ip);
                }
            }
            if let Ok(hits) = ftv_scan {
                firetv_port_hits.extend(hits);
            }
            if let Ok(hits) = webos_scan {
                webos_port_hits.extend(hits);
            }
            if let Ok(hits) = atv_scan {
                androidtv_port_hits.extend(hits);
            }
        }
    }

    let mut devices = Vec::new();
    let mut roku_ips = HashSet::new();

    // 1. Probe Roku ECP candidates
    for ip in roku_candidates {
        let started = Instant::now();
        if let Ok(info) = state.ecp.get_device_info(ip).await {
            let rtt_ms = started.elapsed().as_millis() as u64;
            let ecp_permissive = info.ecp_setting_mode.is_permissive();
            let already_configured_id = find_existing_configured_id(
                &existing_devices,
                DeviceKind::RokuEcp,
                ip,
                &info.serial_number,
                info.mac_address.as_deref(),
            );
            roku_ips.insert(ip);
            devices.push(SetupScannedDevice {
                kind: DeviceKind::RokuEcp,
                ip: ip.to_string(),
                friendly_name: info.friendly_device_name,
                model_name: info.model_name,
                serial: info.serial_number,
                mac: info.mac_address,
                power_mode: format_power_mode(&info.power_mode),
                ecp_mode: Some(format_ecp_mode(&info.ecp_setting_mode)),
                ecp_permissive,
                supports_wowlan: info.supports_wake_on_wlan,
                requires_pin: false,
                adb_port_open: false,
                already_configured_id,
                rtt_ms,
                webos_config: None,
            });
        }
    }

    // 2. Collect LG webOS candidates (SSDP webos-second-screen:1 + :3001/:3000 port hits)
    // Confirmed LG webOS IPs are recorded in `webos_ips` so they are excluded from Fire TV DIAL candidates.
    let mut webos_ips = HashSet::new();
    for desc in webos_descs {
        if roku_ips.contains(&desc.ip) || !desc.is_lg_webos() {
            continue;
        }
        if !webos_ips.insert(desc.ip) {
            continue;
        }
        let serial = desc.udn.clone().unwrap_or_default();
        let probed_mac = if desc.wakeup_mac.is_some() {
            desc.wakeup_mac.clone()
        } else {
            state
                .lan
                .arp_lookup_by_ip(desc.ip)
                .await
                .ok()
                .flatten()
                .map(|m| m.to_string())
        };
        let already_configured_id = find_existing_configured_id(
            &existing_devices,
            DeviceKind::LgWebOs,
            desc.ip,
            &serial,
            probed_mac.as_deref(),
        );
        let existing_dev = existing_devices
            .iter()
            .find(|d| Some(&d.id) == already_configured_id.as_ref());
        let existing_cfg = existing_dev.and_then(|d| d.webos_config.as_ref());
        let requires_pin = !existing_cfg.is_some_and(LgWebOsConfig::has_client_key);
        let mac = probed_mac.or_else(|| existing_dev.and_then(|d| d.mac.map(|m| m.to_string())));
        devices.push(SetupScannedDevice {
            kind: DeviceKind::LgWebOs,
            ip: desc.ip.to_string(),
            friendly_name: desc
                .friendly_name
                .or_else(|| existing_dev.and_then(|d| d.friendly_name.clone()))
                .unwrap_or_else(|| "LG webOS TV".to_string()),
            model_name: desc
                .model_number
                .or(desc.model_name)
                .or_else(|| existing_dev.and_then(|d| d.model_name.clone()))
                .unwrap_or_else(|| "LG webOS".to_string()),
            serial,
            mac,
            power_mode: "PowerOn".to_string(),
            ecp_mode: Some(
                existing_cfg
                    .map(|c| {
                        if c.use_ssl {
                            "webos_ssap_wss"
                        } else {
                            "webos_ssap_ws"
                        }
                    })
                    .unwrap_or("webos_ssap_wss")
                    .to_string(),
            ),
            ecp_permissive: false,
            supports_wowlan: true,
            requires_pin,
            adb_port_open: false,
            already_configured_id,
            rtt_ms: 15,
            webos_config: existing_cfg.map(LgWebOsConfig::redacted_for_summary),
        });
    }

    for (ip, _port) in webos_port_hits {
        if roku_ips.contains(&ip) || webos_ips.contains(&ip) {
            continue;
        }
        let started = Instant::now();
        let Some((port, use_ssl)) = state.webos.probe_port(ip, 450).await else {
            continue;
        };
        let rtt_ms = started.elapsed().as_millis() as u64;
        if !webos_ips.insert(ip) {
            continue;
        }
        let arp_mac = state
            .lan
            .arp_lookup_by_ip(ip)
            .await
            .ok()
            .flatten()
            .map(|m| m.to_string());
        let already_configured_id = find_existing_configured_id(
            &existing_devices,
            DeviceKind::LgWebOs,
            ip,
            "",
            arp_mac.as_deref(),
        );
        let existing_dev = existing_devices
            .iter()
            .find(|d| Some(&d.id) == already_configured_id.as_ref());
        let existing_cfg = existing_dev.and_then(|d| d.webos_config.as_ref());
        let requires_pin = !existing_cfg.is_some_and(LgWebOsConfig::has_client_key);
        let mac = existing_dev
            .and_then(|d| d.mac.map(|m| m.to_string()))
            .or(arp_mac);
        let redacted_cfg = existing_cfg.map(LgWebOsConfig::redacted_for_summary).or_else(|| {
            Some(LgWebOsConfig {
                port,
                use_ssl,
                ..LgWebOsConfig::default()
            })
        });
        devices.push(SetupScannedDevice {
            kind: DeviceKind::LgWebOs,
            ip: ip.to_string(),
            friendly_name: existing_dev
                .and_then(|d| d.friendly_name.clone())
                .unwrap_or_else(|| "LG webOS TV".to_string()),
            model_name: existing_dev
                .and_then(|d| d.model_name.clone())
                .unwrap_or_else(|| "LG webOS".to_string()),
            serial: existing_dev
                .and_then(|d| d.serial.clone())
                .unwrap_or_default(),
            mac,
            power_mode: "PowerOn".to_string(),
            ecp_mode: Some(if use_ssl {
                "webos_ssap_wss".to_string()
            } else {
                "webos_ssap_ws".to_string()
            }),
            ecp_permissive: false,
            supports_wowlan: true,
            requires_pin,
            adb_port_open: false,
            already_configured_id,
            rtt_ms,
            webos_config: redacted_cfg,
        });
    }

    // 3. Collect Android TV / Google TV / Izzi TV candidates FIRST so :8009 Cast doesn't get misclassified as Fire TV
    let mut seen_atv_ips = HashSet::new();
    for (ip, _port) in androidtv_port_hits {
        if roku_ips.contains(&ip) || webos_ips.contains(&ip) || !seen_atv_ips.insert(ip) {
            continue;
        }
        let started = Instant::now();
        let cast_info = state.androidtv.probe_cast_info(ip).await;
        let rtt_ms = started.elapsed().as_millis() as u64;
        let mac = state
            .lan
            .arp_lookup_by_ip(ip)
            .await
            .ok()
            .flatten()
            .map(|m| m.to_string());
        let already_configured_id = find_existing_configured_id(
            &existing_devices,
            DeviceKind::AndroidTv,
            ip,
            "",
            mac.as_deref(),
        );
        let requires_pin = existing_devices
            .iter()
            .find(|d| Some(&d.id) == already_configured_id.as_ref())
            .and_then(|d| d.androidtv_config.as_ref())
            .map(|c| !c.paired)
            .unwrap_or(true);
        let friendly_name = cast_info
            .as_ref()
            .and_then(|c| c.name.clone())
            .map(|n| format!("Android TV ({n})"))
            .unwrap_or_else(|| "Android TV / Izzi TV".to_string());
        let model_name = cast_info
            .as_ref()
            .and_then(|c| c.cast_build.clone())
            .map(|_| "Android TV Remote v2".to_string())
            .unwrap_or_else(|| "Android TV".to_string());
        devices.push(SetupScannedDevice {
            kind: DeviceKind::AndroidTv,
            ip: ip.to_string(),
            friendly_name,
            model_name,
            serial: String::new(),
            mac,
            power_mode: "PowerOn".to_string(),
            ecp_mode: Some("androidtv_remote2".to_string()),
            ecp_permissive: true,
            supports_wowlan: true,
            requires_pin,
            adb_port_open: false,
            already_configured_id,
            rtt_ms,
            webos_config: None,
        });
    }

    // 4. Collect Fire TV candidates (SSDP DIAL + port hits excluding confirmed Roku TVs, LG webOS TVs, Android TVs & non-Amazon DIAL hosts)
    let mut seen_firetv_ips = HashSet::new();
    let mut non_amazon_dial_ips = HashSet::new();
    let adb_open_ips: HashSet<PrivateIpv4> = firetv_port_hits
        .iter()
        .filter(|(_, port)| *port == 5555)
        .map(|(ip, _)| *ip)
        .collect();

    for desc in dial_descs {
        if roku_ips.contains(&desc.ip)
            || webos_ips.contains(&desc.ip)
            || seen_atv_ips.contains(&desc.ip)
        {
            continue;
        }
        if !desc.is_amazon_fire_tv() {
            non_amazon_dial_ips.insert(desc.ip);
            continue;
        }
        if !seen_firetv_ips.insert(desc.ip) {
            continue;
        }
        let serial = desc.udn.clone().unwrap_or_default();
        let already_configured_id = find_existing_configured_id(
            &existing_devices,
            DeviceKind::FireTv,
            desc.ip,
            &serial,
            desc.wakeup_mac.as_deref(),
        );
        let requires_pin = existing_devices
            .iter()
            .find(|d| Some(&d.id) == already_configured_id.as_ref())
            .and_then(|d| d.firetv_config.as_ref())
            .map(|c| !c.has_client_token())
            .unwrap_or(true);
        devices.push(SetupScannedDevice {
            kind: DeviceKind::FireTv,
            ip: desc.ip.to_string(),
            friendly_name: desc
                .friendly_name
                .unwrap_or_else(|| "Amazon Fire TV Stick".to_string()),
            model_name: desc.model_name.unwrap_or_else(|| "Fire TV".to_string()),
            serial,
            mac: desc.wakeup_mac,
            power_mode: "Ready".to_string(),
            ecp_mode: None,
            ecp_permissive: false,
            supports_wowlan: false,
            requires_pin,
            adb_port_open: adb_open_ips.contains(&desc.ip),
            already_configured_id,
            rtt_ms: 15,
            webos_config: None,
        });
    }

    for (ip, port) in firetv_port_hits {
        if roku_ips.contains(&ip)
            || webos_ips.contains(&ip)
            || seen_atv_ips.contains(&ip)
            || non_amazon_dial_ips.contains(&ip)
        {
            continue;
        }
        let already_configured_id =
            find_existing_configured_id(&existing_devices, DeviceKind::FireTv, ip, "", None);
        // Port 8009 alone is shared by Chromecast / LG webOS / Android TV boxes;
        // only trust port-scan fallback if :8080 or :5555 is open or already configured.
        if port == 8009 && already_configured_id.is_none() && !adb_open_ips.contains(&ip) {
            continue;
        }
        if !seen_firetv_ips.insert(ip) {
            continue;
        }
        let started = Instant::now();
        if !state.firetv.probe_reachable(ip, 450).await {
            continue;
        }
        let rtt_ms = started.elapsed().as_millis() as u64;
        let existing_dev = existing_devices
            .iter()
            .find(|d| Some(&d.id) == already_configured_id.as_ref());
        let requires_pin = existing_dev
            .and_then(|d| d.firetv_config.as_ref())
            .map(|c| !c.has_client_token())
            .unwrap_or(true);
        devices.push(SetupScannedDevice {
            kind: DeviceKind::FireTv,
            ip: ip.to_string(),
            friendly_name: existing_dev
                .and_then(|d| d.friendly_name.clone())
                .unwrap_or_else(|| "Amazon Fire TV Stick".to_string()),
            model_name: existing_dev
                .and_then(|d| d.model_name.clone())
                .unwrap_or_else(|| "Fire TV".to_string()),
            serial: existing_dev
                .and_then(|d| d.serial.clone())
                .unwrap_or_default(),
            mac: existing_dev.and_then(|d| d.mac.map(|m| m.to_string())),
            power_mode: "Ready".to_string(),
            ecp_mode: None,
            ecp_permissive: false,
            supports_wowlan: false,
            requires_pin,
            adb_port_open: adb_open_ips.contains(&ip),
            already_configured_id,
            rtt_ms,
            webos_config: None,
        });
    }

    Ok(Json(SetupScanResponse { devices }))
}

#[derive(Debug, Deserialize)]
struct AndroidTvPairStartRequest {
    ip: String,
    #[serde(default)]
    pairing_port: Option<u16>,
}

#[derive(Debug, Serialize)]
struct AndroidTvPairStartResponse {
    ok: bool,
    awaiting_pin: bool,
    server_name: Option<String>,
}

async fn post_androidtv_pair_start(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AndroidTvPairStartRequest>,
) -> Result<Json<AndroidTvPairStartResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let port = req.pairing_port.unwrap_or(6467);
    let server_name = state.androidtv.start_pairing(ip, port).await?;
    Ok(Json(AndroidTvPairStartResponse {
        ok: true,
        awaiting_pin: true,
        server_name,
    }))
}

#[derive(Debug, Deserialize)]
struct AndroidTvPairVerifyRequest {
    ip: String,
    pin: String,
    #[serde(default)]
    device_id: Option<String>,
}

#[derive(Debug, Serialize)]
struct AndroidTvPairVerifyResponse {
    ok: bool,
    paired: bool,
    server_name: Option<String>,
}

async fn post_androidtv_pair_verify(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AndroidTvPairVerifyRequest>,
) -> Result<Json<AndroidTvPairVerifyResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let server_name = state.androidtv.verify_pin(ip, req.pin.trim()).await?;

    let mut updated = false;
    {
        let mut reg = state.registry.write().await;
        let dev_opt = if let Some(ref dev_id) = req.device_id {
            reg.get_mut(dev_id)
                .filter(|d| d.kind == DeviceKind::AndroidTv)
        } else {
            reg.devices
                .iter_mut()
                .find(|d| d.kind == DeviceKind::AndroidTv && d.ip == Some(ip))
        };
        if let Some(dev) = dev_opt {
            let cfg = dev
                .androidtv_config
                .get_or_insert_with(AndroidTvConfig::default);
            cfg.paired = true;
            dev.online = true;
            dev.power_mode = PowerMode::PowerOn;
            dev.updated_at = Utc::now().to_rfc3339();
            updated = true;
        }
    }
    if updated {
        let _ = state.persist_registry().await;
        let state_payload = build_state_payload(&state).await;
        state.emit_sse("state", state_payload);
    }

    Ok(Json(AndroidTvPairVerifyResponse {
        ok: true,
        paired: true,
        server_name,
    }))
}

async fn discover_androidtv(
    state: &Arc<AppState>,
    dev: &DeviceRuntimeState,
) -> Result<Json<DiscoverResponse>, AppError> {
    let Some(ip) = dev.ip else {
        return Ok(Json(DiscoverResponse {
            found: false,
            ip: None,
            method: DiscoveryMethod::Unknown,
            rtt_ms: None,
            device: None,
        }));
    };
    let started = Instant::now();
    let cast = state.androidtv.probe_cast_info(ip).await;
    let rtt_ms = started.elapsed().as_millis() as u64;
    let found = cast.is_some();
    if found {
        let mut reg = state.registry.write().await;
        if let Some(d) = reg.get_mut(&dev.id) {
            d.online = true;
            d.power_mode = PowerMode::PowerOn;
            d.last_rtt_ms = Some(rtt_ms);
            d.last_seen_at = Some(Utc::now().to_rfc3339());
        }
    }
    Ok(Json(DiscoverResponse {
        found,
        ip: Some(ip.to_string()),
        method: DiscoveryMethod::CachedIp,
        rtt_ms: Some(rtt_ms),
        device: if found {
            Some(DiscoverDeviceDto {
                name: dev
                    .friendly_name
                    .clone()
                    .unwrap_or_else(|| "Android TV".to_string()),
                model: dev
                    .model_name
                    .clone()
                    .unwrap_or_else(|| "Android TV Remote v2".to_string()),
                serial: dev.serial.clone().unwrap_or_default(),
                mac: dev.mac.map(|m| m.to_string()),
                power_mode: "PowerOn".to_string(),
                ecp_mode: "androidtv_remote2".to_string(),
            })
        } else {
            None
        },
    }))
}

async fn post_setup_save(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SetupSaveRequest>,
) -> Result<Json<SetupSaveResponse>, AppError> {
    let ip = PrivateIpv4::parse(req.ip.trim())?;
    let room = req.room.trim().to_string();
    if room.is_empty() {
        return Err(DiagnosticIncident::invalid_request(
            "Campo room vacío",
            "Debes indicar en qué habitación se encuentra la TV.",
        )
        .into());
    }

    let parsed_mac = match req
        .mac
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(MacAddress::parse(raw)?),
        None => None,
    };

    // Optional live probe
    let live_roku = if req.kind == DeviceKind::RokuEcp {
        state.ecp.get_device_info(ip).await.ok()
    } else {
        None
    };

    let mut live_ftv_status = None;
    if req.kind == DeviceKind::FireTv {
        if let Some(tok) = req
            .firetv_config
            .as_ref()
            .and_then(|c| c.client_token.as_deref())
            .filter(|t| !t.trim().is_empty())
        {
            if let Ok(st) = state.firetv.get_status(ip, tok).await {
                if st.is_vega_os() {
                    let inc = DiagnosticIncident::firetv_vega_os_unsupported(format!(
                        "osVersion={:?}, platformType={:?}",
                        st.os_version, st.platform_type
                    ))
                    .with_device_room(Some(room.clone()));
                    state.record_and_emit_rca(inc.clone());
                    return Err(inc.into());
                }
                live_ftv_status = Some(st);
            }
        }
    }

    let live_webos_port = if req.kind == DeviceKind::LgWebOs {
        state.webos.probe_port(ip, 450).await
    } else {
        None
    };

    let arp_mac_fallback = if parsed_mac.is_none()
        && (req.kind == DeviceKind::LgWebOs || req.kind == DeviceKind::AndroidTv)
    {
        state.lan.arp_lookup_by_ip(ip).await.ok().flatten()
    } else {
        None
    };

    let final_mac = parsed_mac
        .or_else(|| {
            live_roku
                .as_ref()
                .and_then(|d| d.mac_address.as_deref())
                .and_then(|s| MacAddress::parse(s).ok())
        })
        .or(arp_mac_fallback);
    let final_serial = req
        .serial
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| live_roku.as_ref().map(|d| d.serial_number.clone()));
    let final_friendly = req
        .friendly_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| live_roku.as_ref().map(|d| d.friendly_device_name.clone()))
        .or_else(|| match req.kind {
            DeviceKind::RokuEcp => Some("Roku TV".to_string()),
            DeviceKind::FireTv => Some("Fire TV Stick".to_string()),
            DeviceKind::LgWebOs => Some("LG webOS TV".to_string()),
            DeviceKind::AndroidTv => Some("Android TV".to_string()),
        });
    let final_model = req
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| live_roku.as_ref().map(|d| d.model_name.clone()));

    let (saved_summary, active_device_id, summaries) = {
        let mut reg = state.registry.write().await;

        let requested_id = req
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        // Refuse to overwrite an existing device of a different DeviceKind
        if let Some(ref id) = requested_id {
            if let Some(existing) = reg.get(id) {
                if existing.kind != req.kind {
                    return Err(DiagnosticIncident::invalid_request(
                        format!(
                            "El dispositivo '{id}' pertenece al tipo '{:?}' y no puede sobrescribirse como '{:?}'.",
                            existing.kind, req.kind
                        ),
                        "Guarda el nuevo televisor sin reutilizar el ID de un dispositivo de otra marca.",
                    )
                    .into());
                }
            }
        }

        // If we are saving our first configured Roku TV and an unconfigured "roku-env" placeholder exists, replace it cleanly
        let existing_match_id = if let Some(ref id) = requested_id {
            if reg.get(id).is_some() {
                Some(id.clone())
            } else {
                None
            }
        } else if req.kind == DeviceKind::RokuEcp
            && reg.devices.len() == 1
            && !reg.devices[0].configured
            && reg.devices[0].id == "roku-env"
        {
            reg.devices.clear();
            reg.active_device_id = None;
            None
        } else {
            reg.devices
                .iter()
                .find(|d| d.kind == req.kind && d.ip == Some(ip))
                .map(|d| d.id.clone())
        };

        let existing_prev = existing_match_id
            .as_deref()
            .and_then(|id| reg.get(id).cloned());

        let final_id = if let Some(id) = existing_match_id.or(requested_id) {
            id
        } else {
            let base = slugify_device_id(req.kind, Some(&room), "tv");
            if reg.get(&base).is_none() {
                base
            } else {
                let mut idx = 2u32;
                loop {
                    let cand = format!("{base}-{idx}");
                    if reg.get(&cand).is_none() {
                        break cand;
                    }
                    idx += 1;
                }
            }
        };

        let merged_firetv_cfg = if req.kind == DeviceKind::FireTv {
            let mut cfg = req
                .firetv_config
                .clone()
                .unwrap_or_else(|| {
                    existing_prev
                        .as_ref()
                        .and_then(|p| p.firetv_config.clone())
                        .unwrap_or_default()
                });
            // Preserve existing client_token if caller didn't resend it
            if !cfg.has_client_token() {
                if let Some(prev_tok) = existing_prev
                    .as_ref()
                    .and_then(|p| p.firetv_config.as_ref())
                    .and_then(|c| c.client_token.clone())
                {
                    cfg.client_token = Some(prev_tok);
                }
            }
            if cfg.adb_enabled && cfg.has_client_token() {
                cfg.protocol_mode = FireTvProtocolMode::Hybrid;
            } else if cfg.adb_enabled && !cfg.has_client_token() {
                cfg.protocol_mode = FireTvProtocolMode::AdbOnly;
            } else {
                cfg.protocol_mode = FireTvProtocolMode::LightningPin;
            }
            Some(cfg)
        } else {
            None
        };

        let merged_webos_cfg = if req.kind == DeviceKind::LgWebOs {
            let prev_cfg = existing_prev
                .as_ref()
                .and_then(|p| p.webos_config.as_ref());
            let mut cfg = req
                .webos_config
                .clone()
                .unwrap_or_else(|| prev_cfg.cloned().unwrap_or_default());
            // Preserve existing client_key if caller omitted it or echoed the redacted summary placeholder
            let incoming_key_usable = cfg
                .client_key
                .as_deref()
                .map(str::trim)
                .is_some_and(|k| !k.is_empty() && k != "***paired***");
            if !incoming_key_usable {
                cfg.client_key = prev_cfg.and_then(|p| p.client_key.clone());
            }
            if cfg.sw_version.is_none() {
                cfg.sw_version = prev_cfg.and_then(|p| p.sw_version.clone());
            }
            if let Some((port, use_ssl)) = live_webos_port {
                cfg.port = port;
                cfg.use_ssl = use_ssl;
            }
            Some(cfg)
        } else {
            None
        };

        let merged_androidtv_cfg = if req.kind == DeviceKind::AndroidTv {
            let prev_cfg = existing_prev
                .as_ref()
                .and_then(|p| p.androidtv_config.as_ref());
            let mut cfg = req
                .androidtv_config
                .clone()
                .unwrap_or_else(|| prev_cfg.cloned().unwrap_or_default());
            if !cfg.paired {
                if let Some(p) = prev_cfg {
                    if p.paired {
                        cfg.paired = true;
                    }
                }
            }
            if cfg.cast_build.is_none() {
                cfg.cast_build = prev_cfg.and_then(|p| p.cast_build.clone());
            }
            Some(cfg)
        } else {
            None
        };

        let online = live_roku.is_some()
            || live_ftv_status.is_some()
            || live_webos_port.is_some()
            || req.kind == DeviceKind::AndroidTv;
        let power_mode = live_roku
            .as_ref()
            .map(|d| d.power_mode.clone())
            .unwrap_or_else(|| {
                if live_ftv_status.is_some()
                    || live_webos_port.is_some()
                    || req.kind == DeviceKind::AndroidTv
                {
                    PowerMode::PowerOn
                } else {
                    PowerMode::Unknown("unknown".to_string())
                }
            });

        let entry = DeviceRuntimeState {
            id: final_id.clone(),
            kind: req.kind,
            ip: Some(ip),
            mac: final_mac.or_else(|| existing_prev.as_ref().and_then(|p| p.mac)),
            serial: final_serial.or_else(|| existing_prev.as_ref().and_then(|p| p.serial.clone())),
            friendly_name: final_friendly,
            model_name: final_model,
            room: Some(room),
            configured: true,
            firetv_config: merged_firetv_cfg,
            webos_config: merged_webos_cfg,
            androidtv_config: merged_androidtv_cfg,
            favorites: existing_prev
                .as_ref()
                .map(|p| p.favorites.clone())
                .unwrap_or_default(),
            hidden_apps: existing_prev
                .as_ref()
                .map(|p| p.hidden_apps.clone())
                .unwrap_or_default(),
            app_order: existing_prev
                .as_ref()
                .map(|p| p.app_order.clone())
                .unwrap_or_default(),
            device_info: live_roku,
            firetv_status: live_ftv_status,
            firetv_adb_state: existing_prev
                .as_ref()
                .and_then(|p| p.firetv_adb_state.clone()),
            active_app: existing_prev.as_ref().and_then(|p| p.active_app.clone()),
            audio: existing_prev.as_ref().and_then(|p| p.audio.clone()),
            power_mode,
            discovery_method: DiscoveryMethod::ManualSetup,
            online,
            last_rtt_ms: existing_prev.as_ref().and_then(|p| p.last_rtt_ms),
            last_seen_at: if online {
                Some(Utc::now().to_rfc3339())
            } else {
                existing_prev.as_ref().and_then(|p| p.last_seen_at.clone())
            },
            updated_at: Utc::now().to_rfc3339(),
        };

        reg.upsert(entry);
        let active_dev = reg.set_active(&final_id)?.clone();
        let summaries = reg.summaries();
        (active_dev.summary(true), active_dev.id, summaries)
    };

    state.persist_registry().await?;

    state.emit_sse(
        "devices",
        json!({
            "active_device_id": active_device_id,
            "devices": summaries,
        }),
    );
    let sse_state = build_state_payload(&state).await;
    let sse_audio = build_audio_payload(&state).await;
    let sse_timer = build_timer_payload(&state).await;
    state.emit_sse("state", sse_state);
    state.emit_sse("audio", sse_audio);
    state.emit_sse("timer", sse_timer);
    state.notify_user_activity();

    let status = build_setup_status(&state).await;
    Ok(Json(SetupSaveResponse {
        ok: true,
        status,
        device: saved_summary,
        active_device_id,
        devices: summaries,
    }))
}

pub fn format_power_mode(mode: &PowerMode) -> String {
    match mode {
        PowerMode::PowerOn => "PowerOn".to_string(),
        PowerMode::DisplayOff => "DisplayOff".to_string(),
        PowerMode::Ready => "Ready".to_string(),
        PowerMode::Headless => "Headless".to_string(),
        PowerMode::Unknown(s) => s.clone(),
    }
}

pub fn format_ecp_mode(mode: &EcpSettingMode) -> String {
    match mode {
        EcpSettingMode::Permissive => "permissive".to_string(),
        EcpSettingMode::Limited => "limited".to_string(),
        EcpSettingMode::Enabled => "enabled".to_string(),
        EcpSettingMode::Disabled => "disabled".to_string(),
        EcpSettingMode::Unknown(s) => s.clone(),
    }
}

fn find_existing_configured_id(
    existing_devices: &[DeviceRuntimeState],
    kind: DeviceKind,
    ip: PrivateIpv4,
    serial: &str,
    mac: Option<&str>,
) -> Option<String> {
    let parsed_mac = mac
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .and_then(|m| MacAddress::parse(m).ok());
    existing_devices
        .iter()
        .find(|d| {
            d.configured
                && d.kind == kind
                && (d.ip == Some(ip)
                    || (parsed_mac.is_some() && d.mac == parsed_mac)
                    || (!serial.is_empty()
                        && d.serial
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(serial))))
        })
        .map(|d| d.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_device(
        id: &str,
        kind: DeviceKind,
        ip: &str,
        mac: Option<&str>,
        serial: Option<&str>,
        configured: bool,
    ) -> DeviceRuntimeState {
        DeviceRuntimeState {
            id: id.to_string(),
            kind,
            ip: Some(PrivateIpv4::parse(ip).unwrap()),
            mac: mac.map(|m| MacAddress::parse(m).unwrap()),
            serial: serial.map(str::to_string),
            friendly_name: Some("Test TV".to_string()),
            model_name: None,
            room: Some("Sala".to_string()),
            configured,
            firetv_config: None,
            webos_config: None,
            androidtv_config: None,
            favorites: Vec::new(),
            hidden_apps: Vec::new(),
            app_order: Vec::new(),
            device_info: None,
            firetv_status: None,
            firetv_adb_state: None,
            active_app: None,
            audio: None,
            power_mode: PowerMode::PowerOn,
            discovery_method: DiscoveryMethod::ManualSetup,
            online: true,
            last_rtt_ms: None,
            last_seen_at: None,
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn qr_svg_contains_valid_svg_markup() {
        let svg_out = render_qr_svg("http://192.168.1.50:8090");
        assert!(svg_out.contains("<svg"));
        assert!(svg_out.contains("</svg>"));
    }

    #[test]
    fn find_existing_configured_id_matches_ip_and_mac_case_insensitively() {
        let devices = vec![
            sample_device(
                "roku-sala",
                DeviceKind::RokuEcp,
                "192.168.1.100",
                Some("aa:bb:cc:dd:ee:01"),
                Some("SER-1"),
                true,
            ),
            sample_device(
                "roku-unconfigured",
                DeviceKind::RokuEcp,
                "192.168.1.101",
                Some("aa:bb:cc:dd:ee:02"),
                None,
                false,
            ),
        ];

        // Exact IP match
        assert_eq!(
            find_existing_configured_id(
                &devices,
                DeviceKind::RokuEcp,
                PrivateIpv4::parse("192.168.1.100").unwrap(),
                "",
                None,
            )
            .as_deref(),
            Some("roku-sala")
        );

        // Case-insensitive MAC match even if IP changed via DHCP
        assert_eq!(
            find_existing_configured_id(
                &devices,
                DeviceKind::RokuEcp,
                PrivateIpv4::parse("192.168.1.150").unwrap(),
                "",
                Some("AA:BB:CC:DD:EE:01"),
            )
            .as_deref(),
            Some("roku-sala")
        );

        // Empty MAC must not match
        assert_eq!(
            find_existing_configured_id(
                &devices,
                DeviceKind::RokuEcp,
                PrivateIpv4::parse("192.168.1.150").unwrap(),
                "",
                Some(""),
            ),
            None
        );

        // Unconfigured placeholder must not be treated as already saved
        assert_eq!(
            find_existing_configured_id(
                &devices,
                DeviceKind::RokuEcp,
                PrivateIpv4::parse("192.168.1.101").unwrap(),
                "",
                Some("aa:bb:cc:dd:ee:02"),
            ),
            None
        );
    }
}
