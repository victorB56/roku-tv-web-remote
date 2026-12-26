use std::fmt;
use std::net::Ipv4Addr;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::shared::domain::rca::{AppError, DiagnosticIncident};

/// Immutable Roku serial number (e.g. `TESTSERIAL01`).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TvSerial(String);

#[allow(dead_code)]
impl TvSerial {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 64 {
            return Err(DiagnosticIncident::invalid_request(
                format!("Serial de TV inválido: '{raw}'"),
                "Proporciona un número de serie alfanumérico válido (ej. TESTSERIAL01).",
            )
            .into());
        }
        Ok(Self(trimmed.to_uppercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TvSerial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 6-byte Ethernet/Wi-Fi MAC address (e.g. `aa:bb:cc:dd:ee:ff`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddress([u8; 6]);

impl MacAddress {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        let cleaned = raw.trim().replace('-', ":");
        let parts: Vec<&str> = cleaned.split(':').collect();
        if parts.len() != 6 {
            return Err(DiagnosticIncident::invalid_request(
                format!("Dirección MAC inválida: '{raw}'"),
                "Usa formato hexadecimal de 6 octetos (ej. aa:bb:cc:dd:ee:ff).",
            )
            .into());
        }
        let mut bytes = [0u8; 6];
        for (idx, part) in parts.iter().enumerate() {
            if part.len() != 2 {
                return Err(DiagnosticIncident::invalid_request(
                    format!("Octeto MAC inválido '{part}' en '{raw}'"),
                    "Cada octeto debe tener exactamente 2 dígitos hexadecimales.",
                )
                .into());
            }
            bytes[idx] = u8::from_str_radix(part, 16).map_err(|_| {
                AppError::from(DiagnosticIncident::invalid_request(
                    format!("Octeto MAC no hexadecimal '{part}' en '{raw}'"),
                    "Usa únicamente caracteres 0-9 y a-f.",
                ))
            })?;
        }
        Ok(Self(bytes))
    }

    #[allow(dead_code)]
    pub fn octets(&self) -> [u8; 6] {
        self.0
    }

    /// Builds a standard 102-byte Wake-on-LAN Magic Packet (6x 0xFF + 16x MAC).
    pub fn magic_packet(&self) -> [u8; 102] {
        let mut packet = [0u8; 102];
        packet[..6].fill(0xFF);
        for i in 0..16 {
            let offset = 6 + i * 6;
            packet[offset..offset + 6].copy_from_slice(&self.0);
        }
        packet
    }
}

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            self.0[0], self.0[1], self.0[2], self.0[3], self.0[4], self.0[5]
        )
    }
}

impl Serialize for MacAddress {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for MacAddress {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(|e| serde::de::Error::custom(e.incident().evidence.clone()))
    }
}

/// Strictly validated RFC-1918 private IPv4 address (`10/8`, `172.16/12`, `192.168/16`).
/// Rejects public, loopback, link-local, broadcast, and multicast addresses to prevent SSRF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PrivateIpv4(Ipv4Addr);

impl PrivateIpv4 {
    pub fn new(addr: Ipv4Addr) -> Result<Self, AppError> {
        if Self::is_rfc1918_unicast(addr) {
            Ok(Self(addr))
        } else {
            Err(DiagnosticIncident::rfc1918_security_reject(&addr.to_string()).into())
        }
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        let trimmed = raw.trim();
        let addr = Ipv4Addr::from_str(trimmed)
            .map_err(|_| AppError::from(DiagnosticIncident::rfc1918_security_reject(trimmed)))?;
        Self::new(addr)
    }

    pub fn is_rfc1918_unicast(addr: Ipv4Addr) -> bool {
        let [a, b, _c, d] = addr.octets();
        let in_rfc1918 = a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168);
        // Reject network .0 and broadcast .255 on typical /24 when last octet is 0 or 255 in 192.168/16
        // while still allowing valid hosts across 10/8 and 172.16/12 (only reject all-zeros/all-255s).
        if !in_rfc1918 {
            return false;
        }
        if a == 192 && b == 168 && (d == 0 || d == 255) {
            return false;
        }
        true
    }

    pub fn inner(&self) -> Ipv4Addr {
        self.0
    }

    /// Returns the `/24` directed broadcast address (e.g. `192.168.1.255`).
    pub fn broadcast_24(&self) -> Ipv4Addr {
        let [a, b, c, _] = self.0.octets();
        Ipv4Addr::new(a, b, c, 255)
    }

    /// Returns all 254 host IPv4 addresses in the same `/24` subnet.
    pub fn subnet_24_hosts(&self) -> Vec<PrivateIpv4> {
        let [a, b, c, _] = self.0.octets();
        (1u8..=254u8)
            .filter_map(|d| PrivateIpv4::new(Ipv4Addr::new(a, b, c, d)).ok())
            .collect()
    }
}

impl fmt::Display for PrivateIpv4 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Serialize for PrivateIpv4 {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for PrivateIpv4 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(|e| serde::de::Error::custom(e.incident().evidence.clone()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EcpSettingMode {
    Permissive,
    Limited,
    Enabled,
    Disabled,
    Unknown(String),
}

impl EcpSettingMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "permissive" => Self::Permissive,
            "limited" => Self::Limited,
            "enabled" => Self::Enabled,
            "disabled" => Self::Disabled,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn is_permissive(&self) -> bool {
        matches!(self, Self::Permissive | Self::Enabled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerMode {
    PowerOn,
    DisplayOff,
    Ready,
    Headless,
    Unknown(String),
}

impl PowerMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "PowerOn" => Self::PowerOn,
            "DisplayOff" => Self::DisplayOff,
            "Ready" => Self::Ready,
            "Headless" => Self::Headless,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn is_on(&self) -> bool {
        matches!(self, Self::PowerOn)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    RokuEcp,
    FireTv,
    #[serde(rename = "lg_webos")]
    LgWebOs,
    #[serde(rename = "android_tv")]
    AndroidTv,
}

pub fn default_androidtv_control_port() -> u16 {
    6466
}

pub fn default_androidtv_pairing_port() -> u16 {
    6467
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidTvConfig {
    #[serde(default)]
    pub paired: bool,
    #[serde(default = "default_androidtv_control_port")]
    pub control_port: u16,
    #[serde(default = "default_androidtv_pairing_port")]
    pub pairing_port: u16,
    #[serde(default)]
    pub cast_build: Option<String>,
}

impl Default for AndroidTvConfig {
    fn default() -> Self {
        Self {
            paired: false,
            control_port: 6466,
            pairing_port: 6467,
            cast_build: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LgWebOsPairingType {
    #[default]
    Prompt,
    Pin,
}

pub fn default_webos_port() -> u16 {
    3001
}

pub fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LgWebOsConfig {
    #[serde(default)]
    pub client_key: Option<String>,
    #[serde(default = "default_webos_port")]
    pub port: u16,
    #[serde(default = "default_true")]
    pub use_ssl: bool,
    #[serde(default)]
    pub pairing_type: LgWebOsPairingType,
    #[serde(default)]
    pub sw_version: Option<String>,
    #[serde(default = "default_true")]
    pub mobile_tv_on_confirmed: bool,
}

impl Default for LgWebOsConfig {
    fn default() -> Self {
        Self {
            client_key: None,
            port: 3001,
            use_ssl: true,
            pairing_type: LgWebOsPairingType::Prompt,
            sw_version: None,
            mobile_tv_on_confirmed: true,
        }
    }
}

impl LgWebOsConfig {
    pub fn has_client_key(&self) -> bool {
        self.client_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|k| !k.is_empty())
    }

    /// Sanitized version for `DeviceSummary` (SSE / `GET /api/devices`) without exposing the secret `client_key`.
    pub fn redacted_for_summary(&self) -> Self {
        let mut copy = self.clone();
        if copy.has_client_key() {
            copy.client_key = Some("***paired***".to_string());
        }
        copy
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FireTvProtocolMode {
    #[default]
    LightningPin,
    AdbOnly,
    Hybrid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeCapability {
    Absolute0To100,
    RelativeStepsOnly,
    UnsupportedIrOnly,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireTvConfig {
    #[serde(default)]
    pub protocol_mode: FireTvProtocolMode,
    #[serde(default)]
    pub client_token: Option<String>,
    #[serde(default)]
    pub adb_enabled: bool,
    #[serde(default)]
    pub adb_authorized: bool,
    #[serde(default)]
    pub cec_volume_enabled: bool,
    #[serde(default)]
    pub wall_power_confirmed: bool,
}

impl FireTvConfig {
    pub fn has_client_token(&self) -> bool {
        self.client_token
            .as_deref()
            .map(str::trim)
            .is_some_and(|t| !t.is_empty())
    }

    pub fn redacted_for_summary(&self) -> Self {
        let mut clone = self.clone();
        if clone.has_client_token() {
            clone.client_token = Some("***paired***".to_string());
        } else {
            clone.client_token = None;
        }
        clone
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCapabilities {
    pub supports_wake_on_wlan: bool,
    pub supports_hdmi_cec_power: bool,
    pub volume_mode: VolumeCapability,
    pub supports_hdmi_inputs: bool,
    pub supports_atsc_channels: bool,
    pub supports_picture_info_macros: bool,
    pub supports_key_hold: bool,
    pub supports_global_search: bool,
    pub supports_deep_links: bool,
    pub requires_pairing_pin: bool,
    pub supports_adb_telemetry: bool,
    #[serde(default)]
    pub supports_pointer_cursor: bool,
    #[serde(default)]
    pub supports_screen_off_audio: bool,
    #[serde(default)]
    pub supports_push_telemetry: bool,
}

impl DeviceCapabilities {
    pub fn for_roku() -> Self {
        Self {
            supports_wake_on_wlan: true,
            supports_hdmi_cec_power: false,
            volume_mode: VolumeCapability::Absolute0To100,
            supports_hdmi_inputs: true,
            supports_atsc_channels: true,
            supports_picture_info_macros: true,
            supports_key_hold: true,
            supports_global_search: true,
            supports_deep_links: true,
            requires_pairing_pin: false,
            supports_adb_telemetry: false,
            supports_pointer_cursor: false,
            supports_screen_off_audio: false,
            supports_push_telemetry: false,
        }
    }

    pub fn for_fire_tv(cfg: Option<&FireTvConfig>) -> Self {
        let adb_enabled = cfg.is_some_and(|c| c.adb_enabled);
        let adb_authorized = cfg.is_some_and(|c| c.adb_authorized);
        let cec_volume = cfg.is_some_and(|c| c.cec_volume_enabled);
        let volume_mode = if adb_enabled && cec_volume {
            VolumeCapability::RelativeStepsOnly
        } else {
            VolumeCapability::UnsupportedIrOnly
        };
        let requires_pairing_pin = match cfg {
            Some(c) if c.protocol_mode == FireTvProtocolMode::AdbOnly => false,
            Some(c) => !c.has_client_token(),
            None => true,
        };
        Self {
            supports_wake_on_wlan: false,
            supports_hdmi_cec_power: true,
            volume_mode,
            supports_hdmi_inputs: false,
            supports_atsc_channels: false,
            supports_picture_info_macros: false,
            supports_key_hold: true,
            supports_global_search: false,
            supports_deep_links: true,
            requires_pairing_pin,
            supports_adb_telemetry: adb_enabled && adb_authorized,
            supports_pointer_cursor: false,
            supports_screen_off_audio: false,
            supports_push_telemetry: false,
        }
    }

    pub fn for_lg_webos(cfg: Option<&LgWebOsConfig>) -> Self {
        let requires_pairing_pin = !cfg.is_some_and(LgWebOsConfig::has_client_key);
        Self {
            supports_wake_on_wlan: true,
            supports_hdmi_cec_power: false,
            volume_mode: VolumeCapability::Absolute0To100,
            supports_hdmi_inputs: true,
            supports_atsc_channels: true,
            supports_picture_info_macros: false,
            supports_key_hold: true,
            supports_global_search: true,
            supports_deep_links: true,
            requires_pairing_pin,
            supports_adb_telemetry: false,
            supports_pointer_cursor: true,
            supports_screen_off_audio: true,
            supports_push_telemetry: true,
        }
    }

    pub fn for_android_tv(cfg: Option<&AndroidTvConfig>) -> Self {
        let requires_pairing_pin = !cfg.is_some_and(|c| c.paired);
        Self {
            supports_wake_on_wlan: true,
            supports_hdmi_cec_power: true,
            volume_mode: VolumeCapability::RelativeStepsOnly,
            supports_hdmi_inputs: false,
            supports_atsc_channels: true,
            supports_picture_info_macros: false,
            supports_key_hold: true,
            supports_global_search: true,
            supports_deep_links: true,
            requires_pairing_pin,
            supports_adb_telemetry: false,
            supports_pointer_cursor: false,
            supports_screen_off_audio: false,
            supports_push_telemetry: true,
        }
    }

    #[allow(dead_code)]
    pub fn for_device(
        kind: DeviceKind,
        firetv_config: Option<&FireTvConfig>,
        webos_config: Option<&LgWebOsConfig>,
    ) -> Self {
        Self::for_device_full(kind, firetv_config, webos_config, None)
    }

    pub fn for_device_full(
        kind: DeviceKind,
        firetv_config: Option<&FireTvConfig>,
        webos_config: Option<&LgWebOsConfig>,
        androidtv_config: Option<&AndroidTvConfig>,
    ) -> Self {
        match kind {
            DeviceKind::RokuEcp => Self::for_roku(),
            DeviceKind::FireTv => Self::for_fire_tv(firetv_config),
            DeviceKind::LgWebOs => Self::for_lg_webos(webos_config),
            DeviceKind::AndroidTv => Self::for_android_tv(androidtv_config),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryMethod {
    CachedIp,
    SsdpMulticast,
    SsdpDial,
    ArpTable,
    SubnetScan,
    EnvConfigured,
    ManualSetup,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub ip: PrivateIpv4,
    pub serial_number: String,
    pub mac_address: Option<String>,
    pub friendly_device_name: String,
    pub model_name: String,
    pub model_number: String,
    pub software_version: String,
    pub power_mode: PowerMode,
    pub ecp_setting_mode: EcpSettingMode,
    pub supports_wake_on_wlan: bool,
    pub supports_warm_standby: bool,
    pub network_name: Option<String>,
}

/// Legacy v1 persisted single-device schema (`data/device.json`), retained for automatic v1 -> v2 migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedDevice {
    pub ip: String,
    pub mac: Option<String>,
    pub serial: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    #[serde(default)]
    pub room: Option<String>,
    pub last_discovery_method: DiscoveryMethod,
    pub updated_at: String,
}

pub const DEVICES_SCHEMA_VERSION: u32 = 2;

/// Multi-TV v2 persisted device entry (`data/devices.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedDeviceEntry {
    pub id: String,
    pub kind: DeviceKind,
    pub ip: String,
    #[serde(default)]
    pub mac: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub friendly_name: Option<String>,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub room: Option<String>,
    #[serde(default)]
    pub firetv_config: Option<FireTvConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webos_config: Option<LgWebOsConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub androidtv_config: Option<AndroidTvConfig>,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub hidden_apps: Vec<String>,
    #[serde(default)]
    pub app_order: Vec<String>,
    pub last_discovery_method: DiscoveryMethod,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedDevicesFile {
    pub schema_version: u32,
    #[serde(default)]
    pub active_device_id: Option<String>,
    #[serde(default)]
    pub devices: Vec<PersistedDeviceEntry>,
}

impl PersistedDevicesFile {
    #[allow(dead_code)]
    pub fn empty() -> Self {
        Self {
            schema_version: DEVICES_SCHEMA_VERSION,
            active_device_id: None,
            devices: Vec::new(),
        }
    }

    pub fn from_v1(
        v1: PersistedDevice,
        favorites: Vec<String>,
        hidden_apps: Vec<String>,
    ) -> Self {
        let id = slugify_device_id(DeviceKind::RokuEcp, v1.room.as_deref(), "principal");
        let entry = PersistedDeviceEntry {
            id: id.clone(),
            kind: DeviceKind::RokuEcp,
            ip: v1.ip,
            mac: v1.mac,
            serial: v1.serial,
            friendly_name: v1.friendly_name,
            model_name: v1.model_name,
            room: v1.room,
            firetv_config: None,
            webos_config: None,
            androidtv_config: None,
            favorites,
            hidden_apps,
            app_order: Vec::new(),
            last_discovery_method: v1.last_discovery_method,
            updated_at: v1.updated_at,
        };
        Self {
            schema_version: DEVICES_SCHEMA_VERSION,
            active_device_id: Some(id),
            devices: vec![entry],
        }
    }
}

/// Generates a stable lowercase slug ID like `"roku-recamara-principal"`, `"firetv-sala"`, or `"webos-sala"`.
pub fn slugify_device_id(kind: DeviceKind, room: Option<&str>, fallback_suffix: &str) -> String {
    let prefix = match kind {
        DeviceKind::RokuEcp => "roku",
        DeviceKind::FireTv => "firetv",
        DeviceKind::LgWebOs => "webos",
        DeviceKind::AndroidTv => "androidtv",
    };
    let raw_suffix = room
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_suffix);

    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in raw_suffix.chars() {
        let mapped = match ch.to_ascii_lowercase() {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if mapped == '-' {
            if !slug.is_empty() && !prev_dash {
                slug.push('-');
                prev_dash = true;
            }
        } else {
            slug.push(mapped);
            prev_dash = false;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("{prefix}-{fallback_suffix}")
    } else {
        format!("{prefix}-{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::rca::RootCauseCode;

    #[test]
    fn rfc1918_accepts_private_ranges() {
        assert!(PrivateIpv4::parse("192.168.1.100").is_ok());
        assert!(PrivateIpv4::parse("10.0.0.15").is_ok());
        assert!(PrivateIpv4::parse("172.16.0.1").is_ok());
        assert!(PrivateIpv4::parse("172.31.255.254").is_ok());
    }

    #[test]
    fn rfc1918_rejects_public_loopback_and_link_local() {
        for bad in [
            "8.8.8.8",
            "1.1.1.1",
            "127.0.0.1",
            "169.254.1.10",
            "172.15.0.1",
            "172.32.0.1",
            "192.169.1.1",
            "192.168.1.255",
            "192.168.1.0",
            "239.255.255.250",
            "0.0.0.0",
        ] {
            let err = PrivateIpv4::parse(bad).unwrap_err();
            assert_eq!(
                err.incident().code,
                RootCauseCode::Rfc1918SecurityReject,
                "expected reject for {bad}"
            );
        }
    }

    #[test]
    fn mac_parses_colons_and_hyphens_and_builds_magic_packet() {
        let m1 = MacAddress::parse("aa:bb:cc:dd:ee:ff").unwrap();
        let m2 = MacAddress::parse("AA-BB-CC-DD-EE-FF").unwrap();
        assert_eq!(m1, m2);
        assert_eq!(m1.to_string(), "aa:bb:cc:dd:ee:ff");

        let pkt = m1.magic_packet();
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[0..6], &[0xFF; 6]);
        assert_eq!(&pkt[6..12], &[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        assert_eq!(&pkt[96..102], &[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
    }

    #[test]
    fn subnet_helpers_work() {
        let ip = PrivateIpv4::parse("192.168.1.100").unwrap();
        assert_eq!(ip.broadcast_24(), Ipv4Addr::new(192, 168, 1, 255));
        let hosts = ip.subnet_24_hosts();
        assert_eq!(hosts.len(), 254);
        assert_eq!(hosts[0].to_string(), "192.168.1.1");
        assert_eq!(hosts[253].to_string(), "192.168.1.254");
    }

    #[test]
    fn persisted_device_deserializes_with_and_without_room() {
        let legacy = r#"{
            "ip": "192.168.1.100",
            "mac": "aa:bb:cc:dd:ee:ff",
            "serial": "TESTSERIAL01",
            "friendly_name": "40\" Hisense Roku TV",
            "model_name": "40H4+",
            "last_discovery_method": "cached_ip",
            "updated_at": "2026-12-13T02:22:10Z"
        }"#;
        let parsed: PersistedDevice = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.room, None);

        let with_room = r#"{
            "ip": "192.168.1.100",
            "mac": "aa:bb:cc:dd:ee:ff",
            "serial": "TESTSERIAL01",
            "friendly_name": "40\" Hisense Roku TV",
            "model_name": "40H4+",
            "room": "Recámara principal",
            "last_discovery_method": "manual_setup",
            "updated_at": "2026-12-13T05:00:00Z"
        }"#;
        let parsed_room: PersistedDevice = serde_json::from_str(with_room).unwrap();
        assert_eq!(parsed_room.room.as_deref(), Some("Recámara principal"));
    }

    #[test]
    fn device_capabilities_reflect_roku_firetv_and_webos_modes() {
        let roku = DeviceCapabilities::for_device(DeviceKind::RokuEcp, None, None);
        assert_eq!(roku.volume_mode, VolumeCapability::Absolute0To100);
        assert!(roku.supports_wake_on_wlan);
        assert!(!roku.supports_hdmi_cec_power);
        assert!(roku.supports_hdmi_inputs);
        assert!(roku.supports_atsc_channels);
        assert!(roku.supports_picture_info_macros);
        assert!(!roku.requires_pairing_pin);
        assert!(!roku.supports_pointer_cursor);
        assert!(!roku.supports_screen_off_audio);
        assert!(!roku.supports_push_telemetry);

        let ftv_unpaired = DeviceCapabilities::for_device(DeviceKind::FireTv, None, None);
        assert_eq!(ftv_unpaired.volume_mode, VolumeCapability::UnsupportedIrOnly);
        assert!(ftv_unpaired.supports_hdmi_cec_power);
        assert!(!ftv_unpaired.supports_hdmi_inputs);
        assert!(ftv_unpaired.requires_pairing_pin);
        assert!(!ftv_unpaired.supports_adb_telemetry);
        assert!(!ftv_unpaired.supports_pointer_cursor);

        let ftv_hybrid = DeviceCapabilities::for_device(
            DeviceKind::FireTv,
            Some(&FireTvConfig {
                protocol_mode: FireTvProtocolMode::Hybrid,
                client_token: Some("TOKEN123".to_string()),
                adb_enabled: true,
                adb_authorized: true,
                cec_volume_enabled: true,
                wall_power_confirmed: true,
            }),
            None,
        );
        assert_eq!(ftv_hybrid.volume_mode, VolumeCapability::RelativeStepsOnly);
        assert!(!ftv_hybrid.requires_pairing_pin);
        assert!(ftv_hybrid.supports_adb_telemetry);

        let webos_unpaired = DeviceCapabilities::for_device(DeviceKind::LgWebOs, None, None);
        assert_eq!(webos_unpaired.volume_mode, VolumeCapability::Absolute0To100);
        assert!(webos_unpaired.supports_wake_on_wlan);
        assert!(webos_unpaired.supports_hdmi_inputs);
        assert!(webos_unpaired.supports_atsc_channels);
        assert!(webos_unpaired.requires_pairing_pin);
        assert!(webos_unpaired.supports_pointer_cursor);
        assert!(webos_unpaired.supports_screen_off_audio);
        assert!(webos_unpaired.supports_push_telemetry);

        let webos_cfg = LgWebOsConfig {
            client_key: Some("secret-key-999".to_string()),
            ..Default::default()
        };
        let webos_paired =
            DeviceCapabilities::for_device(DeviceKind::LgWebOs, None, Some(&webos_cfg));
        assert!(!webos_paired.requires_pairing_pin);
        assert_eq!(
            webos_cfg.redacted_for_summary().client_key.as_deref(),
            Some("***paired***")
        );
        assert_eq!(
            serde_json::to_value(DeviceKind::LgWebOs).unwrap(),
            serde_json::json!("lg_webos")
        );
        assert_eq!(
            slugify_device_id(DeviceKind::LgWebOs, Some("Sala Principal"), "tv"),
            "webos-sala-principal"
        );
    }

    #[test]
    fn persisted_devices_file_migrates_from_v1_with_slug_id() {
        let v1 = PersistedDevice {
            ip: "192.168.1.100".to_string(),
            mac: Some("aa:bb:cc:dd:ee:01".to_string()),
            serial: Some("SERIAL01".to_string()),
            friendly_name: Some("Hisense Roku".to_string()),
            model_name: Some("40H4+".to_string()),
            room: Some("Recámara principal".to_string()),
            last_discovery_method: DiscoveryMethod::ManualSetup,
            updated_at: "2026-12-13T06:00:00Z".to_string(),
        };
        let v2 = PersistedDevicesFile::from_v1(
            v1,
            vec!["837".to_string(), "12".to_string()],
            vec!["999".to_string()],
        );
        assert_eq!(v2.schema_version, DEVICES_SCHEMA_VERSION);
        assert_eq!(
            v2.active_device_id.as_deref(),
            Some("roku-recamara-principal")
        );
        assert_eq!(v2.devices.len(), 1);
        assert_eq!(v2.devices[0].kind, DeviceKind::RokuEcp);
        assert_eq!(v2.devices[0].favorites, vec!["837", "12"]);
        assert_eq!(v2.devices[0].hidden_apps, vec!["999"]);
        assert!(v2.devices[0].app_order.is_empty());
    }

    #[test]
    fn persisted_device_entry_deserializes_without_app_order_defaulting_empty() {
        let legacy_v2 = r#"{
            "id": "roku-sala",
            "kind": "roku_ecp",
            "ip": "192.168.1.100",
            "favorites": ["837"],
            "hidden_apps": ["999"],
            "last_discovery_method": "manual_setup",
            "updated_at": "2026-12-13T06:00:00Z"
        }"#;
        let parsed: PersistedDeviceEntry = serde_json::from_str(legacy_v2).unwrap();
        assert!(parsed.app_order.is_empty());
        assert_eq!(parsed.favorites, vec!["837"]);
        assert_eq!(parsed.hidden_apps, vec!["999"]);

        let with_order = r#"{
            "id": "roku-sala",
            "kind": "roku_ecp",
            "ip": "192.168.1.100",
            "favorites": ["837"],
            "hidden_apps": [],
            "app_order": ["12", "837", "291097"],
            "last_discovery_method": "manual_setup",
            "updated_at": "2026-12-13T06:00:00Z"
        }"#;
        let parsed_order: PersistedDeviceEntry = serde_json::from_str(with_order).unwrap();
        assert_eq!(parsed_order.app_order, vec!["12", "837", "291097"]);
    }
}
