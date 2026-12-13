use std::net::Ipv4Addr;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::{ActiveApp, AppInfo, TvChannel};
use crate::shared::domain::macros::MacroDefinition;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{
    DeviceInfo, MacAddress, PersistedDevice, PersistedDevicesFile, PrivateIpv4,
};

/// Binary icon payload returned by Roku `/query/icon/{app_id}`, Fire TV `iconArtUri`, or cache.
#[derive(Debug, Clone)]
pub struct IconAsset {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// UPnP / DIAL device descriptor discovered via SSDP `urn:dial-multiscreen-org:service:dial:1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialDeviceDesc {
    pub ip: PrivateIpv4,
    pub location_url: String,
    pub friendly_name: Option<String>,
    pub manufacturer: Option<String>,
    pub model_name: Option<String>,
    pub udn: Option<String>,
    pub wakeup_mac: Option<String>,
}

impl DialDeviceDesc {
    pub fn is_amazon_fire_tv(&self) -> bool {
        let mfg_amazon = self
            .manufacturer
            .as_deref()
            .is_some_and(|m| m.to_ascii_lowercase().contains("amazon"));
        let model_aft = self
            .model_name
            .as_deref()
            .is_some_and(|m| m.to_ascii_uppercase().starts_with("AFT"));
        let name_fire = self
            .friendly_name
            .as_deref()
            .is_some_and(|n| n.to_ascii_lowercase().contains("fire"));
        mfg_amazon || model_aft || name_fire
    }
}

/// Status response returned by Fire TV `GET https://<ip>:8080/v1/FireTV/status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireTvStatus {
    pub os_version: Option<String>,
    pub platform_type: Option<String>,
    pub turnstile_version: Option<String>,
    pub rtt_ms: u64,
}

impl FireTvStatus {
    pub fn is_vega_os(&self) -> bool {
        let check = |opt: &Option<String>| {
            opt.as_deref().is_some_and(|s| {
                let lower = s.to_ascii_lowercase();
                lower.contains("vega") || lower.contains("kepler")
            })
        };
        check(&self.os_version) || check(&self.platform_type)
    }
}

/// Installed application entry returned by Fire TV `GET https://<ip>:8080/v1/FireTV/appsV2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireTvApp {
    pub package_name: String,
    pub app_name: String,
    pub icon_art_uri: Option<String>,
}

/// Telemetry snapshot extracted in a single pass via ADB `dumpsys` (`power` + `window` + `media_session`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireTvAdbState {
    pub awake: bool,
    pub current_package: Option<String>,
    pub media_playing: Option<bool>,
}

/// Persisted RSA-2048 keypair used for ADB `:5555` `AUTH` handshakes (`data/adbkey` & `data/adbkey.pub`).
#[derive(Debug, Clone)]
pub struct AdbKeyPair {
    pub private_pem: String,
    pub public_android_b64: String,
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
pub trait FireTvGateway: Send + Sync {
    /// Wakes the Fire TV Companion / Lightning daemon via plain HTTP DIAL `:8009`.
    async fn wake_dial(&self, ip: PrivateIpv4) -> Result<(), AppError>;

    /// Displays a 4-digit pairing PIN on the TV screen (`POST :8080/v1/FireTV/pin/display`).
    async fn pin_display(&self, ip: PrivateIpv4, friendly_name: &str) -> Result<(), AppError>;

    /// Verifies the 4-digit pairing PIN and returns `X-Client-Token` (`POST :8080/v1/FireTV/pin/verify`).
    async fn pin_verify(&self, ip: PrivateIpv4, pin: &str) -> Result<String, AppError>;

    /// Authenticated heartbeat & OS metadata (`GET :8080/v1/FireTV/status`).
    async fn get_status(&self, ip: PrivateIpv4, token: &str) -> Result<FireTvStatus, AppError>;

    /// Tap action (`POST :8080/v1/FireTV?action=<action>` with strictly empty body).
    async fn send_action(&self, ip: PrivateIpv4, token: &str, action: &str)
        -> Result<(), AppError>;

    /// Key-hold action (`POST :8080/v1/FireTV?action=<action>` with `{"keyAction":{"keyActionType":...}}`).
    async fn send_key_action(
        &self,
        ip: PrivateIpv4,
        token: &str,
        action: &str,
        key_action_type: &str,
    ) -> Result<(), AppError>;

    /// Media Play/Pause (`POST :8080/v1/media?action=play`).
    async fn media_play(&self, ip: PrivateIpv4, token: &str) -> Result<(), AppError>;

    /// Media seek/scan (`POST :8080/v1/media?action=scan`).
    async fn media_scan(
        &self,
        ip: PrivateIpv4,
        token: &str,
        direction: &str,
        duration_secs: u32,
        speed: u32,
    ) -> Result<(), AppError>;

    /// Installed apps catalog (`GET :8080/v1/FireTV/appsV2`).
    async fn get_apps(&self, ip: PrivateIpv4, token: &str) -> Result<Vec<FireTvApp>, AppError>;

    /// Launch app by Android package name (`POST :8080/v1/FireTV/app/{pkg}`).
    async fn launch_app(
        &self,
        ip: PrivateIpv4,
        token: &str,
        package_name: &str,
    ) -> Result<(), AppError>;

    /// Inject UTF-8 text (`POST :8080/v1/FireTV/keyboard`, fallback `/v1/FireTV/text`).
    async fn send_keyboard_text(
        &self,
        ip: PrivateIpv4,
        token: &str,
        text: &str,
    ) -> Result<(), AppError>;

    /// Downloads an app icon (proxying `:8080` self-signed TLS or HTTP LAN URI).
    async fn download_icon(
        &self,
        ip: PrivateIpv4,
        token: Option<&str>,
        icon_uri: &str,
    ) -> Result<IconAsset, AppError>;

    /// Checks whether the Stick responds on any Fire TV TCP port (`8009`, `8080`, `5555`).
    async fn probe_reachable(&self, ip: PrivateIpv4, timeout_ms: u64) -> bool;

    /// Connects & authenticates over ADB TCP `:5555` using RSA-2048 keys.
    async fn adb_connect(&self, ip: PrivateIpv4, keys: &AdbKeyPair) -> Result<(), AppError>;

    /// Sends Android `input keyevent <keycode>` over ADB `:5555`.
    async fn adb_keyevent(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        keycode: u32,
    ) -> Result<(), AppError>;

    /// Sends Android `input text <escaped>` over ADB `:5555`.
    async fn adb_input_text(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        text: &str,
    ) -> Result<(), AppError>;

    /// Launches a deep-link URI via `am start -a android.intent.action.VIEW -d <uri>`.
    async fn adb_launch_view_uri(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        uri: &str,
    ) -> Result<(), AppError>;

    /// Launches an installed Android package via `monkey -p <pkg> -c android.intent.category.LAUNCHER 1`.
    async fn adb_launch_package(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        package_name: &str,
    ) -> Result<(), AppError>;

    /// Single-pass `dumpsys` (`power` + `window` + `media_session`) telemetry over ADB `:5555`.
    async fn adb_dumpsys_state(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
    ) -> Result<FireTvAdbState, AppError>;
}

#[async_trait]
pub trait LanDiscoveryPort: Send + Sync {
    async fn detect_local_lan_ip(&self) -> Option<Ipv4Addr>;
    async fn ssdp_discover(
        &self,
        local_ip: Option<Ipv4Addr>,
        timeout_ms: u64,
    ) -> Result<Vec<PrivateIpv4>, AppError>;
    async fn ssdp_discover_dial(
        &self,
        _local_ip: Option<Ipv4Addr>,
        _timeout_ms: u64,
    ) -> Result<Vec<DialDeviceDesc>, AppError> {
        Ok(Vec::new())
    }
    async fn arp_lookup_by_mac(&self, mac: &MacAddress) -> Result<Option<PrivateIpv4>, AppError>;
    async fn scan_subnet_ecp(
        &self,
        local_ip: PrivateIpv4,
        timeout_ms: u64,
    ) -> Result<Vec<PrivateIpv4>, AppError>;
    async fn scan_subnet_ports(
        &self,
        _local_ip: PrivateIpv4,
        _ports: &[u16],
        _timeout_ms: u64,
    ) -> Result<Vec<(PrivateIpv4, u16)>, AppError> {
        Ok(Vec::new())
    }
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
    #[allow(dead_code)]
    async fn save_device(&self, device: &PersistedDevice) -> Result<(), AppError>;
    async fn load_devices_file(&self) -> Result<Option<PersistedDevicesFile>, AppError> {
        Ok(None)
    }
    async fn save_devices_file(&self, _file: &PersistedDevicesFile) -> Result<(), AppError> {
        Ok(())
    }
    async fn load_or_create_adb_keys(&self) -> Result<AdbKeyPair, AppError> {
        Err(DiagnosticIncident::storage_io_error(
            "adbkey",
            "load_or_create_adb_keys no implementado en este adaptador",
        )
        .into())
    }
    async fn load_favorites(&self) -> Result<Vec<String>, AppError>;
    #[allow(dead_code)]
    async fn save_favorites(&self, favorites: &[String]) -> Result<(), AppError>;
    async fn load_hidden_apps(&self) -> Result<Vec<String>, AppError> {
        Ok(Vec::new())
    }
    #[allow(dead_code)]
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
