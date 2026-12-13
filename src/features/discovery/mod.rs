use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};

use crate::app_state::AppState;
use crate::features::telemetry_sse::build_state_payload;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{
    DeviceInfo, DiscoveryMethod, MacAddress, PersistedDevice, PrivateIpv4,
};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/lan-info", get(get_lan_info))
        .route("/api/discover", post(post_discover))
        .route("/api/setup/status", get(get_setup_status))
        .route("/api/setup/scan", post(post_setup_scan))
        .route("/api/setup/save", post(post_setup_save))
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

    let tv = state.tv.read().await;
    let tv_ip = tv.ip.map(|ip| ip.to_string());
    let tv_name = tv
        .device_info
        .as_ref()
        .map(|d| d.friendly_device_name.clone())
        .or_else(|| Some("Hisense Roku TV 40H4+".to_string()));
    let tv_location = tv
        .room
        .clone()
        .or_else(|| {
            tv.device_info
                .as_ref()
                .and_then(|d| d.network_name.clone())
        })
        .or_else(|| Some("Cuarto de estar".to_string()));
    let tv_serial = tv
        .device_info
        .as_ref()
        .map(|d| d.serial_number.clone())
        .or_else(|| tv.serial.clone());
    let tv_mac = tv
        .device_info
        .as_ref()
        .and_then(|d| d.mac_address.clone())
        .or_else(|| tv.mac.map(|m| m.to_string()));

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

async fn post_discover(
    State(state): State<Arc<AppState>>,
) -> Result<Json<DiscoverResponse>, AppError> {
    let (prev_ip, target_serial, target_mac) = {
        let tv = state.tv.read().await;
        (tv.ip, tv.serial.clone(), tv.mac)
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
                    finalize_discovery(&state, ip, info, DiscoveryMethod::CachedIp, rtt, prev_ip)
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
                finalize_discovery(
                    &state,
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
                    finalize_discovery(&state, arp_ip, info, DiscoveryMethod::ArpTable, rtt, prev_ip)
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
                    finalize_discovery(&state, ip, info, DiscoveryMethod::SubnetScan, rtt, prev_ip)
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

async fn finalize_discovery(
    state: &AppState,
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

    let existing_room = {
        let mut tv = state.tv.write().await;
        tv.ip = Some(ip);
        if let Some(m) = parsed_mac {
            tv.mac = Some(m);
        }
        if !info.serial_number.is_empty() {
            tv.serial = Some(info.serial_number.clone());
        }
        tv.device_info = Some(info.clone());
        tv.discovery_method = method;
        tv.online = true;
        tv.last_seen_at = Some(Utc::now().to_rfc3339());
        tv.room.clone()
    };

    let persisted = PersistedDevice {
        ip: ip.to_string(),
        mac: info.mac_address.clone(),
        serial: Some(info.serial_number.clone()),
        friendly_name: Some(info.friendly_device_name.clone()),
        model_name: Some(info.model_name.clone()),
        room: existing_room,
        last_discovery_method: method,
        updated_at: Utc::now().to_rfc3339(),
    };
    let _ = state.storage.save_device(&persisted).await;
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
    pub ip: String,
    pub friendly_name: String,
    pub model_name: String,
    pub serial: String,
    pub mac: Option<String>,
    pub power_mode: String,
    pub ecp_mode: String,
    pub ecp_permissive: bool,
    pub supports_wowlan: bool,
    pub rtt_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct SetupScanResponse {
    pub devices: Vec<SetupScannedDevice>,
}

#[derive(Debug, Deserialize)]
pub struct SetupSaveRequest {
    pub ip: String,
    pub mac: Option<String>,
    pub serial: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub room: String,
}

#[derive(Debug, Serialize)]
pub struct SetupSaveResponse {
    pub ok: bool,
    pub status: SetupStatusResponse,
}

async fn build_setup_status(state: &AppState) -> SetupStatusResponse {
    let tv = state.tv.read().await;
    SetupStatusResponse {
        configured: tv.configured,
        ip: tv.ip.map(|ip| ip.to_string()),
        mac: tv
            .device_info
            .as_ref()
            .and_then(|d| d.mac_address.clone())
            .or_else(|| tv.mac.map(|m| m.to_string())),
        serial: tv
            .device_info
            .as_ref()
            .map(|d| d.serial_number.clone())
            .or_else(|| tv.serial.clone()),
        room: tv.room.clone(),
        friendly_name: tv
            .device_info
            .as_ref()
            .map(|d| d.friendly_device_name.clone()),
        model_name: tv.device_info.as_ref().map(|d| d.model_name.clone()),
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

    let mut candidate_ips: Vec<PrivateIpv4> = Vec::new();
    let mut push_unique = |ip: PrivateIpv4| {
        if !candidate_ips.contains(&ip) {
            candidate_ips.push(ip);
        }
    };

    if let Some(raw_ip) = manual_ip {
        let parsed = PrivateIpv4::parse(&raw_ip)?;
        push_unique(parsed);
    } else {
        if let Some(ip) = state.tv.read().await.ip {
            push_unique(ip);
        }
        let local_lan = state.lan.detect_local_lan_ip().await;
        if let Ok(ssdp_ips) = state.lan.ssdp_discover(local_lan, 1400).await {
            for ip in ssdp_ips {
                push_unique(ip);
            }
        }
        if let Some(mac) = state.current_mac().await {
            if let Ok(Some(arp_ip)) = state.lan.arp_lookup_by_mac(&mac).await {
                push_unique(arp_ip);
            }
        }
        if let Some(base_ip) = local_lan.and_then(|ip| PrivateIpv4::new(ip).ok()) {
            if let Ok(scan_ips) = state.lan.scan_subnet_ecp(base_ip, 350).await {
                for ip in scan_ips {
                    push_unique(ip);
                }
            }
        }
    }

    let mut devices = Vec::new();
    for ip in candidate_ips {
        let started = Instant::now();
        if let Ok(info) = state.ecp.get_device_info(ip).await {
            let rtt_ms = started.elapsed().as_millis() as u64;
            let ecp_permissive = info.ecp_setting_mode.is_permissive();
            devices.push(SetupScannedDevice {
                ip: ip.to_string(),
                friendly_name: info.friendly_device_name,
                model_name: info.model_name,
                serial: info.serial_number,
                mac: info.mac_address,
                power_mode: format_power_mode(&info.power_mode),
                ecp_mode: format_ecp_mode(&info.ecp_setting_mode),
                ecp_permissive,
                supports_wowlan: info.supports_wake_on_wlan,
                rtt_ms,
            });
        }
    }

    Ok(Json(SetupScanResponse { devices }))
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

    // Optional live probe so device_info & online status are fresh when reachable
    let live_info = state.ecp.get_device_info(ip).await.ok();

    let final_mac_str = parsed_mac
        .map(|m| m.to_string())
        .or_else(|| live_info.as_ref().and_then(|d| d.mac_address.clone()));
    let final_serial = req
        .serial
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| live_info.as_ref().map(|d| d.serial_number.clone()));
    let final_friendly = req
        .friendly_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| live_info.as_ref().map(|d| d.friendly_device_name.clone()));
    let final_model = req
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| live_info.as_ref().map(|d| d.model_name.clone()));

    {
        let mut tv = state.tv.write().await;
        tv.ip = Some(ip);
        if let Some(m) = parsed_mac.or_else(|| {
            live_info
                .as_ref()
                .and_then(|d| d.mac_address.as_deref())
                .and_then(|s| MacAddress::parse(s).ok())
        }) {
            tv.mac = Some(m);
        }
        if let Some(ref s) = final_serial {
            tv.serial = Some(s.clone());
        }
        tv.room = Some(room.clone());
        tv.configured = true;
        if let Some(info) = live_info.clone() {
            tv.device_info = Some(info);
            tv.online = true;
            tv.last_seen_at = Some(Utc::now().to_rfc3339());
        }
        tv.discovery_method = DiscoveryMethod::ManualSetup;
    }

    let persisted = PersistedDevice {
        ip: ip.to_string(),
        mac: final_mac_str,
        serial: final_serial,
        friendly_name: final_friendly,
        model_name: final_model,
        room: Some(room),
        last_discovery_method: DiscoveryMethod::ManualSetup,
        updated_at: Utc::now().to_rfc3339(),
    };
    state.storage.save_device(&persisted).await?;

    let sse_state = build_state_payload(&state).await;
    state.emit_sse("state", sse_state);
    state.notify_user_activity();

    let status = build_setup_status(&state).await;
    Ok(Json(SetupSaveResponse { ok: true, status }))
}

pub fn format_power_mode(mode: &crate::shared::domain::tv_identity::PowerMode) -> String {
    match mode {
        crate::shared::domain::tv_identity::PowerMode::PowerOn => "PowerOn".to_string(),
        crate::shared::domain::tv_identity::PowerMode::DisplayOff => "DisplayOff".to_string(),
        crate::shared::domain::tv_identity::PowerMode::Ready => "Ready".to_string(),
        crate::shared::domain::tv_identity::PowerMode::Headless => "Headless".to_string(),
        crate::shared::domain::tv_identity::PowerMode::Unknown(s) => s.clone(),
    }
}

pub fn format_ecp_mode(mode: &crate::shared::domain::tv_identity::EcpSettingMode) -> String {
    match mode {
        crate::shared::domain::tv_identity::EcpSettingMode::Permissive => "permissive".to_string(),
        crate::shared::domain::tv_identity::EcpSettingMode::Limited => "limited".to_string(),
        crate::shared::domain::tv_identity::EcpSettingMode::Enabled => "enabled".to_string(),
        crate::shared::domain::tv_identity::EcpSettingMode::Disabled => "disabled".to_string(),
        crate::shared::domain::tv_identity::EcpSettingMode::Unknown(s) => s.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_svg_contains_valid_svg_markup() {
        let svg_out = render_qr_svg("http://192.168.1.50:8090");
        assert!(svg_out.contains("<svg"));
        assert!(svg_out.contains("</svg>"));
    }
}
