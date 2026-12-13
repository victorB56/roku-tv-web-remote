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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryMethod {
    CachedIp,
    SsdpMulticast,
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
}
