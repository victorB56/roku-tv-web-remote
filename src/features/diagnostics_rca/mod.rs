use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::app_state::AppState;
use crate::features::discovery::{format_ecp_mode, format_power_mode};
use crate::shared::domain::rca::DiagnosticIncident;
use crate::shared::domain::tv_identity::{
    DeviceKind, DiscoveryMethod, FireTvProtocolMode, LgWebOsConfig,
};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/health", get(get_health))
        .route("/api/diagnostics", get(get_diagnostics))
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub uptime_secs: u64,
}

#[derive(Debug, Serialize)]
pub struct DiagnosticsResponse {
    pub active_device_id: Option<String>,
    pub device_kind: Option<DeviceKind>,
    pub protocol_mode: String,
    pub pairing_status: String,
    pub tv_ip: Option<String>,
    pub online: bool,
    pub rtt_ms: Option<u64>,
    pub ecp_mode: String,
    pub power_mode: String,
    pub discovery_method: DiscoveryMethod,
    pub sse_clients: usize,
    pub icon_cache_count: usize,
    pub uptime_secs: u64,
    pub incidents: Vec<DiagnosticIncident>,
}

async fn get_health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        uptime_secs: state.uptime_secs(),
    })
}

async fn get_diagnostics(State(state): State<Arc<AppState>>) -> Json<DiagnosticsResponse> {
    let active = state.active_device().await;

    let mut webos_snap_use_ssl: Option<bool> = None;

    // Best-effort RTT probe for active device
    if let Some(ref dev) = active {
        if let Some(ip) = dev.ip {
            match dev.kind {
                DeviceKind::RokuEcp => {
                    if let Ok(rtt) = state.ecp.probe_rtt_ms(ip).await {
                        state.diagnostics.set_last_rtt_ms(rtt);
                    }
                }
                DeviceKind::FireTv => {
                    if let Some(tok) = dev
                        .firetv_config
                        .as_ref()
                        .and_then(|c| c.client_token.as_deref())
                        .filter(|t| !t.trim().is_empty())
                    {
                        if let Ok(st) = state.firetv.get_status(ip, tok).await {
                            state.diagnostics.set_last_rtt_ms(st.rtt_ms);
                        }
                    } else {
                        let started = Instant::now();
                        if state.firetv.probe_reachable(ip, 450).await {
                            state
                                .diagnostics
                                .set_last_rtt_ms(started.elapsed().as_millis() as u64);
                        }
                    }
                }
                DeviceKind::LgWebOs => {
                    if let Some(snap) = state.webos.get_telemetry_snapshot(ip).await {
                        if snap.port != 0 {
                            webos_snap_use_ssl = Some(snap.use_ssl);
                        }
                        if let Some(rtt) = snap.last_rtt_ms {
                            state.diagnostics.set_last_rtt_ms(rtt);
                        }
                    }
                    if let Some(cfg) = dev.webos_config.as_ref().filter(|c| c.has_client_key()) {
                        if let Ok(rtt) = state.webos.ping_rtt_ms(ip, cfg).await {
                            state.diagnostics.set_last_rtt_ms(rtt);
                        }
                    } else {
                        let started = Instant::now();
                        if let Some((_port, use_ssl)) = state.webos.probe_port(ip, 450).await {
                            webos_snap_use_ssl = Some(use_ssl);
                            state
                                .diagnostics
                                .set_last_rtt_ms(started.elapsed().as_millis() as u64);
                        }
                    }
                }
                DeviceKind::AndroidTv => {
                    let started = Instant::now();
                    if state.androidtv.probe_cast_info(ip).await.is_some() {
                        state
                            .diagnostics
                            .set_last_rtt_ms(started.elapsed().as_millis() as u64);
                    }
                }
            }
        }
    }

    let (
        active_device_id,
        device_kind,
        protocol_mode,
        pairing_status,
        tv_ip,
        online,
        ecp_mode,
        power_mode,
        discovery_method,
    ) = match active {
        Some(dev) => {
            let (proto, pairing, ecp) = match dev.kind {
                DeviceKind::RokuEcp => {
                    let ecp_str = dev
                        .device_info
                        .as_ref()
                        .map(|d| format_ecp_mode(&d.ecp_setting_mode))
                        .unwrap_or_else(|| "unknown".to_string());
                    (
                        "ecp_8060".to_string(),
                        "not_required".to_string(),
                        ecp_str,
                    )
                }
                DeviceKind::FireTv => {
                    let cfg = dev.firetv_config.as_ref();
                    let has_tok = cfg.is_some_and(|c| c.has_client_token());
                    let adb_auth = cfg.is_some_and(|c| c.adb_enabled && c.adb_authorized);
                    let proto = match cfg.map(|c| c.protocol_mode).unwrap_or_default() {
                        FireTvProtocolMode::LightningPin => "firetv_lightning_8080",
                        FireTvProtocolMode::AdbOnly => "firetv_adb_5555",
                        FireTvProtocolMode::Hybrid => "firetv_hybrid",
                    };
                    let pairing = match (has_tok, adb_auth) {
                        (true, true) => "paired_hybrid",
                        (true, false) => "paired",
                        (false, true) => "adb_only",
                        (false, false) => "pin_required",
                    };
                    (
                        proto.to_string(),
                        pairing.to_string(),
                        "firetv_lightning".to_string(),
                    )
                }
                DeviceKind::LgWebOs => {
                    let cfg = dev.webos_config.as_ref();
                    let has_key = cfg.is_some_and(LgWebOsConfig::has_client_key);
                    let use_ssl = webos_snap_use_ssl
                        .or_else(|| cfg.map(|c| c.use_ssl))
                        .unwrap_or(true);
                    let proto = if use_ssl {
                        "webos_wss_3001"
                    } else {
                        "webos_ws_3000"
                    };
                    let pairing = if has_key {
                        "paired"
                    } else {
                        "pairing_required"
                    };
                    let ecp = if use_ssl {
                        "webos_ssap_wss"
                    } else {
                        "webos_ssap_ws"
                    };
                    (proto.to_string(), pairing.to_string(), ecp.to_string())
                }
                DeviceKind::AndroidTv => {
                    let paired = dev.androidtv_config.as_ref().is_some_and(|c| c.paired);
                    let pairing = if paired {
                        "paired"
                    } else {
                        "pairing_required"
                    };
                    (
                        "androidtv_remote2_6466".to_string(),
                        pairing.to_string(),
                        "androidtv_remote2".to_string(),
                    )
                }
            };
            (
                Some(dev.id),
                Some(dev.kind),
                proto,
                pairing,
                dev.ip.map(|i| i.to_string()),
                dev.online,
                ecp,
                format_power_mode(&dev.power_mode),
                dev.discovery_method,
            )
        }
        None => (
            None,
            None,
            "unconfigured".to_string(),
            "not_configured".to_string(),
            None,
            false,
            "unknown".to_string(),
            "Unknown".to_string(),
            DiscoveryMethod::Unknown,
        ),
    };

    let icon_cache_count = state.storage.icon_cache_count().await;

    Json(DiagnosticsResponse {
        active_device_id,
        device_kind,
        protocol_mode,
        pairing_status,
        tv_ip,
        online,
        rtt_ms: state.diagnostics.last_rtt_ms(),
        ecp_mode,
        power_mode,
        discovery_method,
        sse_clients: state.sse_tx.receiver_count(),
        icon_cache_count,
        uptime_secs: state.uptime_secs(),
        incidents: state.diagnostics.recent_incidents(),
    })
}
