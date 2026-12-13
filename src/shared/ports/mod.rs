use std::net::Ipv4Addr;

use async_trait::async_trait;

use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::{ActiveApp, AppInfo, TvChannel};
use crate::shared::domain::macros::MacroDefinition;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{DeviceInfo, MacAddress, PersistedDevice, PrivateIpv4};

/// Binary icon payload returned by Roku `/query/icon/{app_id}` or cache.
#[derive(Debug, Clone)]
pub struct IconAsset {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

#[async_trait]
pub trait EcpGateway: Send + Sync {
    async fn get_device_info(&self, ip: PrivateIpv4) -> Result<DeviceInfo, AppError>;
    async fn get_active_app(&self, ip: PrivateIpv4) -> Result<ActiveApp, AppError>;
    async fn get_apps(&self, ip: PrivateIpv4) -> Result<Vec<AppInfo>, AppError>;
    async fn get_audio_device(&self, ip: PrivateIpv4) -> Result<AudioState, AppError>;
    async fn get_tv_channels(&self, ip: PrivateIpv4) -> Result<Vec<TvChannel>, AppError>;
    async fn get_app_icon(&self, ip: PrivateIpv4, app_id: &str) -> Result<IconAsset, AppError>;
    async fn keypress(&self, ip: PrivateIpv4, key: &str) -> Result<(), AppError>;
    async fn keydown(&self, ip: PrivateIpv4, key: &str) -> Result<(), AppError>;
    async fn keyup(&self, ip: PrivateIpv4, key: &str) -> Result<(), AppError>;
    async fn launch_app(
        &self,
        ip: PrivateIpv4,
        app_id: &str,
        params: &[(String, String)],
    ) -> Result<(), AppError>;
    async fn probe_rtt_ms(&self, ip: PrivateIpv4) -> Result<u64, AppError>;
}

#[async_trait]
pub trait LanDiscoveryPort: Send + Sync {
    async fn detect_local_lan_ip(&self) -> Option<Ipv4Addr>;
    async fn ssdp_discover(
        &self,
        local_ip: Option<Ipv4Addr>,
        timeout_ms: u64,
    ) -> Result<Vec<PrivateIpv4>, AppError>;
    async fn arp_lookup_by_mac(&self, mac: &MacAddress) -> Result<Option<PrivateIpv4>, AppError>;
    async fn scan_subnet_ecp(
        &self,
        local_ip: PrivateIpv4,
        timeout_ms: u64,
    ) -> Result<Vec<PrivateIpv4>, AppError>;
}

#[async_trait]
pub trait WolPort: Send + Sync {
    async fn send_magic_packet(
        &self,
        mac: &MacAddress,
        subnet_broadcast: Option<Ipv4Addr>,
    ) -> Result<(), AppError>;
}

#[async_trait]
pub trait StoragePort: Send + Sync {
    async fn load_device(&self) -> Result<Option<PersistedDevice>, AppError>;
    async fn save_device(&self, device: &PersistedDevice) -> Result<(), AppError>;
    async fn load_favorites(&self) -> Result<Vec<String>, AppError>;
    async fn save_favorites(&self, favorites: &[String]) -> Result<(), AppError>;
    async fn load_hidden_apps(&self) -> Result<Vec<String>, AppError> {
        Ok(Vec::new())
    }
    async fn save_hidden_apps(&self, _hidden: &[String]) -> Result<(), AppError> {
        Ok(())
    }
    async fn load_macros(&self) -> Result<Option<Vec<MacroDefinition>>, AppError>;
    async fn save_macros(&self, macros: &[MacroDefinition]) -> Result<(), AppError>;
    async fn get_cached_icon(&self, app_id: &str) -> Result<Option<IconAsset>, AppError>;
    async fn put_cached_icon(&self, app_id: &str, icon: &IconAsset) -> Result<(), AppError>;
    async fn icon_cache_count(&self) -> usize;
}

pub trait DiagnosticsPort: Send + Sync {
    fn record(&self, incident: DiagnosticIncident);
    fn recent_incidents(&self) -> Vec<DiagnosticIncident>;
    fn last_rtt_ms(&self) -> Option<u64>;
    fn set_last_rtt_ms(&self, rtt_ms: u64);
}
