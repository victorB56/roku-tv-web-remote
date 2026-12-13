use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::app_state::AppState;
use crate::features::discovery::{format_ecp_mode, format_power_mode};
use crate::shared::domain::rca::DiagnosticIncident;
use crate::shared::domain::tv_identity::DiscoveryMethod;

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
    let ip_opt = state.tv.read().await.ip;
    if let Some(ip) = ip_opt {
        if let Ok(rtt) = state.ecp.probe_rtt_ms(ip).await {
            state.diagnostics.set_last_rtt_ms(rtt);
        }
    }

    let (tv_ip, online, ecp_mode, power_mode, discovery_method) = {
        let tv = state.tv.read().await;
        let ecp = tv
            .device_info
            .as_ref()
            .map(|d| format_ecp_mode(&d.ecp_setting_mode))
            .unwrap_or_else(|| "unknown".to_string());
        let power = tv
            .device_info
            .as_ref()
            .map(|d| format_power_mode(&d.power_mode))
            .unwrap_or_else(|| "Unknown".to_string());
        (
            tv.ip.map(|i| i.to_string()),
            tv.online,
            ecp,
            power,
            tv.discovery_method,
        )
    };

    let icon_cache_count = state.storage.icon_cache_count().await;

    Json(DiagnosticsResponse {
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
