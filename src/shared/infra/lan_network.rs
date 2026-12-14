use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::Client;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::Semaphore;

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{MacAddress, PrivateIpv4};
use crate::shared::ports::{DialDeviceDesc, LanDiscoveryPort, WebOsDiscoveryDesc};

const SSDP_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;
const SSDP_M_SEARCH_ROKU: &[u8] =
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: roku:ecp\r\n\r\n";
const SSDP_M_SEARCH_DIAL: &[u8] =
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:dial-multiscreen-org:service:dial:1\r\n\r\n";

const SSDP_M_SEARCH_WEBOS: &[u8] =
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:lge-com:service:webos-second-screen:1\r\n\r\n";
const SSDP_M_SEARCH_ROOTDEVICE: &[u8] =
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: upnp:rootdevice\r\n\r\n";

pub struct SystemLanDiscovery {
    http_client: Client,
}

impl SystemLanDiscovery {
    pub fn new() -> Self {
        let http_client = Client::builder()
            .http1_only()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { http_client }
    }

    fn build_ssdp_udp(local_ip: Option<Ipv4Addr>) -> Result<UdpSocket, AppError> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "ssdp_socket",
                e.to_string(),
            ))
        })?;
        let _ = socket.set_reuse_address(true);
        let bind_ip = local_ip.unwrap_or(Ipv4Addr::UNSPECIFIED);
        let bind_addr = SocketAddrV4::new(bind_ip, 0);
        socket.bind(&bind_addr.into()).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "ssdp_bind",
                e.to_string(),
            ))
        })?;
        if let Some(ip) = local_ip {
            let _ = socket.set_multicast_if_v4(&ip);
        }
        socket.set_nonblocking(true).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "ssdp_nonblocking",
                e.to_string(),
            ))
        })?;

        let std_sock: std::net::UdpSocket = socket.into();
        UdpSocket::from_std(std_sock).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "ssdp_tokio_udp",
                e.to_string(),
            ))
        })
    }
}

impl Default for SystemLanDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl LanDiscoveryPort for SystemLanDiscovery {
    async fn detect_local_lan_ip(&self) -> Option<Ipv4Addr> {
        for probe_target in ["192.168.1.1:80", "10.0.0.1:80", "8.8.8.8:80"] {
            if let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await {
                if socket.connect(probe_target).await.is_ok() {
                    if let Ok(SocketAddr::V4(v4)) = socket.local_addr() {
                        let ip = *v4.ip();
                        if !ip.is_loopback() && !ip.is_unspecified() {
                            return Some(ip);
                        }
                    }
                }
            }
        }
        None
    }

    async fn ssdp_discover(
        &self,
        local_ip: Option<Ipv4Addr>,
        timeout_ms: u64,
    ) -> Result<Vec<PrivateIpv4>, AppError> {
        let udp = Self::build_ssdp_udp(local_ip)?;
        let dest = SocketAddr::V4(SocketAddrV4::new(SSDP_MULTICAST_ADDR, SSDP_PORT));
        let _ = udp.send_to(SSDP_M_SEARCH_ROKU, dest).await;

        let mut found = HashSet::new();
        let mut buf = [0u8; 2048];
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);

        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, udp.recv_from(&mut buf)).await {
                Ok(Ok((len, peer))) => {
                    let text = String::from_utf8_lossy(&buf[..len]);
                    if let Some(ip) = extract_location_ipv4(&text).or_else(|| match peer.ip() {
                        IpAddr::V4(v4) => Some(v4),
                        IpAddr::V6(_) => None,
                    }) {
                        if let Ok(private_ip) = PrivateIpv4::new(ip) {
                            found.insert(private_ip);
                        }
                    }
                }
                Ok(Err(_)) | Err(_) => break,
            }
        }

        Ok(found.into_iter().collect())
    }

    async fn ssdp_discover_dial(
        &self,
        local_ip: Option<Ipv4Addr>,
        timeout_ms: u64,
    ) -> Result<Vec<DialDeviceDesc>, AppError> {
        let udp = Self::build_ssdp_udp(local_ip)?;
        let dest = SocketAddr::V4(SocketAddrV4::new(SSDP_MULTICAST_ADDR, SSDP_PORT));
        let _ = udp.send_to(SSDP_M_SEARCH_DIAL, dest).await;

        let mut raw_hits: HashMap<PrivateIpv4, (String, Option<String>)> = HashMap::new();
        let mut buf = [0u8; 4096];
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);

        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, udp.recv_from(&mut buf)).await {
                Ok(Ok((len, peer))) => {
                    let text = String::from_utf8_lossy(&buf[..len]);
                    let location = extract_ssdp_header(&text, "location");
                    let wakeup_mac = extract_wakeup_mac(&text);
                    let ip_opt = extract_location_ipv4(&text).or_else(|| match peer.ip() {
                        IpAddr::V4(v4) => Some(v4),
                        IpAddr::V6(_) => None,
                    });
                    if let Some(v4) = ip_opt {
                        if let Ok(private_ip) = PrivateIpv4::new(v4) {
                            let loc = location.unwrap_or_else(|| {
                                format!("http://{private_ip}:8009/ssdp/device-desc.xml")
                            });
                            raw_hits
                                .entry(private_ip)
                                .or_insert((loc, wakeup_mac));
                        }
                    }
                }
                Ok(Err(_)) | Err(_) => break,
            }
        }

        let mut results = Vec::with_capacity(raw_hits.len());
        for (ip, (location_url, wakeup_mac)) in raw_hits {
            let mut desc = DialDeviceDesc {
                ip,
                location_url: location_url.clone(),
                friendly_name: None,
                manufacturer: None,
                model_name: None,
                udn: None,
                wakeup_mac,
            };

            // Strictly validate that LOCATION URL points to RFC-1918 before fetching UPnP XML.
            let safe_to_fetch = url::Url::parse(&location_url)
                .ok()
                .and_then(|u| u.host_str().and_then(|h| h.parse::<Ipv4Addr>().ok()))
                .is_some_and(|v4| PrivateIpv4::new(v4).is_ok());

            if safe_to_fetch {
                if let Ok(resp) = self.http_client.get(&location_url).send().await {
                    if resp.status().is_success() {
                        if let Ok(xml) = resp.text().await {
                            if let Some(parsed) = parse_dial_upnp_xml(ip, &location_url, &xml) {
                                desc.friendly_name = parsed.friendly_name;
                                desc.manufacturer = parsed.manufacturer;
                                desc.model_name = parsed.model_name;
                                desc.udn = parsed.udn;
                            }
                        }
                    }
                }
            }
            results.push(desc);
        }

        Ok(results)
    }

    async fn ssdp_discover_webos(
        &self,
        local_ip: Option<Ipv4Addr>,
        timeout_ms: u64,
    ) -> Result<Vec<WebOsDiscoveryDesc>, AppError> {
        let udp = Self::build_ssdp_udp(local_ip)?;
        let dest = SocketAddr::V4(SocketAddrV4::new(SSDP_MULTICAST_ADDR, SSDP_PORT));
        for pkt in [
            SSDP_M_SEARCH_WEBOS,
            SSDP_M_SEARCH_DIAL,
            SSDP_M_SEARCH_ROOTDEVICE,
        ] {
            let _ = udp.send_to(pkt, dest).await;
        }

        let mut hits: HashMap<PrivateIpv4, WebOsDiscoveryDesc> = HashMap::new();
        let mut buf = [0u8; 4096];
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);

        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, udp.recv_from(&mut buf)).await {
                Ok(Ok((len, peer))) => {
                    let text = String::from_utf8_lossy(&buf[..len]);
                    let ip_opt = extract_location_ipv4(&text).or_else(|| match peer.ip() {
                        IpAddr::V4(v4) => Some(v4),
                        IpAddr::V6(_) => None,
                    });
                    let Some(v4) = ip_opt else { continue };
                    let Ok(private_ip) = PrivateIpv4::new(v4) else {
                        continue;
                    };
                    let hit = parse_webos_ssdp_response(private_ip, &text);
                    match hits.get_mut(&private_ip) {
                        Some(existing) => merge_webos_desc(existing, hit),
                        None => {
                            hits.insert(private_ip, hit);
                        }
                    }
                }
                Ok(Err(_)) | Err(_) => break,
            }
        }

        let mut results = Vec::with_capacity(hits.len());
        for (ip, mut desc) in hits {
            if let Some(loc) = desc.location_url.clone() {
                let safe_to_fetch = url::Url::parse(&loc)
                    .ok()
                    .and_then(|u| u.host_str().and_then(|h| h.parse::<Ipv4Addr>().ok()))
                    .is_some_and(|v4| PrivateIpv4::new(v4).is_ok());
                if safe_to_fetch {
                    if let Ok(resp) = self.http_client.get(&loc).send().await {
                        if resp.status().is_success() {
                            if let Ok(xml) = resp.text().await {
                                if let Some(parsed) = parse_webos_upnp_xml(ip, &loc, &xml) {
                                    merge_webos_desc(&mut desc, parsed);
                                }
                            }
                        }
                    }
                }
            }
            if desc.is_lg_webos() {
                results.push(desc);
            }
        }
        Ok(results)
    }

    async fn arp_lookup_by_ip(&self, ip: PrivateIpv4) -> Result<Option<MacAddress>, AppError> {
        let ip_str = ip.to_string();

        #[cfg(target_os = "linux")]
        {
            if let Ok(contents) = tokio::fs::read_to_string("/proc/net/arp").await {
                return Ok(parse_linux_proc_arp_by_ip(&contents, &ip_str));
            }
            Ok(None)
        }

        #[cfg(target_os = "windows")]
        {
            let output = tokio::process::Command::new("arp")
                .arg("-a")
                .arg(&ip_str)
                .output()
                .await
                .map_err(|e| {
                    AppError::from(DiagnosticIncident::ecp_request_failed(
                        "arp -a",
                        e.to_string(),
                    ))
                })?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(parse_windows_arp_by_ip(&stdout, &ip_str))
        }

        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = ip_str;
            Ok(None)
        }
    }

    async fn arp_lookup_by_mac(&self, mac: &MacAddress) -> Result<Option<PrivateIpv4>, AppError> {
        let target_mac = mac.to_string();

        #[cfg(target_os = "linux")]
        {
            if let Ok(contents) = tokio::fs::read_to_string("/proc/net/arp").await {
                if let Some(ip) = parse_linux_proc_arp(&contents, &target_mac) {
                    return Ok(Some(ip));
                }
            }
            Ok(None)
        }

        #[cfg(target_os = "windows")]
        {
            let output = tokio::process::Command::new("arp")
                .arg("-a")
                .output()
                .await
                .map_err(|e| {
                    AppError::from(DiagnosticIncident::ecp_request_failed(
                        "arp -a",
                        e.to_string(),
                    ))
                })?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(parse_windows_arp(&stdout, &target_mac))
        }

        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = target_mac;
            Ok(None)
        }
    }

    async fn scan_subnet_ecp(
        &self,
        local_ip: PrivateIpv4,
        timeout_ms: u64,
    ) -> Result<Vec<PrivateIpv4>, AppError> {
        let hits = self.scan_subnet_ports(local_ip, &[8060], timeout_ms).await?;
        Ok(hits.into_iter().map(|(ip, _)| ip).collect())
    }

    async fn scan_subnet_ports(
        &self,
        local_ip: PrivateIpv4,
        ports: &[u16],
        timeout_ms: u64,
    ) -> Result<Vec<(PrivateIpv4, u16)>, AppError> {
        let hosts = local_ip.subnet_24_hosts();
        let semaphore = Arc::new(Semaphore::new(64));
        let mut handles = Vec::with_capacity(hosts.len() * ports.len());

        for ip in hosts {
            for &port in ports {
                let sem = semaphore.clone();
                handles.push(tokio::spawn(async move {
                    let Ok(_permit) = sem.acquire_owned().await else {
                        return None;
                    };
                    let addr = SocketAddr::V4(SocketAddrV4::new(ip.inner(), port));
                    match tokio::time::timeout(
                        Duration::from_millis(timeout_ms),
                        TcpStream::connect(addr),
                    )
                    .await
                    {
                        Ok(Ok(_stream)) => Some((ip, port)),
                        _ => None,
                    }
                }));
            }
        }

        let mut responsive = Vec::new();
        for handle in handles {
            if let Ok(Some(hit)) = handle.await {
                responsive.push(hit);
            }
        }
        Ok(responsive)
    }
}

fn extract_ssdp_header(ssdp_response: &str, name_lower: &str) -> Option<String> {
    for line in ssdp_response.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name_lower) {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

fn extract_location_ipv4(ssdp_response: &str) -> Option<Ipv4Addr> {
    let loc = extract_ssdp_header(ssdp_response, "location")?;
    let url = url::Url::parse(&loc).ok()?;
    let host = url.host_str()?;
    host.parse::<Ipv4Addr>().ok()
}

fn extract_wakeup_mac(ssdp_response: &str) -> Option<String> {
    let wakeup = extract_ssdp_header(ssdp_response, "wakeup")?;
    for part in wakeup.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            if k.trim().eq_ignore_ascii_case("mac") {
                if let Ok(mac) = MacAddress::parse(v.trim()) {
                    return Some(mac.to_string());
                }
            }
        }
    }
    None
}

/// Decodes `%XX` percent-encoded UTF-8 (e.g. `LG%20OLED55C3` -> `LG OLED55C3`).
pub fn percent_decode_utf8(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

/// Parses one SSDP response (any of webos-second-screen / dial / rootdevice) into a partial descriptor.
pub fn parse_webos_ssdp_response(ip: PrivateIpv4, response: &str) -> WebOsDiscoveryDesc {
    let st = extract_ssdp_header(response, "st").unwrap_or_default();
    let server = extract_ssdp_header(response, "server").unwrap_or_default();
    let location_url = extract_ssdp_header(response, "location");
    let dlna_name = extract_ssdp_header(response, "DLNADeviceName.lge.com")
        .map(|v| percent_decode_utf8(&v))
        .filter(|s| !s.is_empty());
    let lglink_name = extract_ssdp_header(response, "LGLINK-NAME")
        .map(|v| percent_decode_utf8(&v))
        .filter(|s| !s.is_empty());
    let is_lg_st = st.contains("lge-com:service:webos-second-screen");
    let is_lg_server = {
        let s = server.to_ascii_lowercase();
        s.contains("webos") || s.contains("lge")
    };
    let manufacturer = if is_lg_st || is_lg_server || dlna_name.is_some() || lglink_name.is_some() {
        Some("LG Electronics".to_string())
    } else {
        None
    };
    WebOsDiscoveryDesc {
        ip,
        location_url,
        friendly_name: dlna_name.or(lglink_name),
        manufacturer,
        model_name: None,
        model_number: None,
        udn: extract_ssdp_header(response, "usn")
            .and_then(|u| u.split("::").next().map(ToString::to_string)),
        wakeup_mac: extract_wakeup_mac(response),
    }
}

/// Merges `other` into `base`, preferring existing non-empty values but upgrading placeholder names.
pub fn merge_webos_desc(base: &mut WebOsDiscoveryDesc, other: WebOsDiscoveryDesc) {
    if base.location_url.is_none() {
        base.location_url = other.location_url;
    }
    // UPnP XML friendlyName (`[LG] webOS TV ...`) is more descriptive than header names.
    if let Some(name) = other
        .friendly_name
        .filter(|n| base.friendly_name.is_none() || n.contains("webOS"))
    {
        base.friendly_name = Some(name);
    }
    if base.manufacturer.is_none() {
        base.manufacturer = other.manufacturer;
    }
    if base.model_name.is_none() {
        base.model_name = other.model_name;
    }
    if base.model_number.is_none() {
        base.model_number = other.model_number;
    }
    if base.udn.is_none() {
        base.udn = other.udn;
    }
    if base.wakeup_mac.is_none() {
        base.wakeup_mac = other.wakeup_mac;
    }
}

/// Parses UPnP device description XML served by LG at `http://<ip>:1708/` (or DIAL location).
pub fn parse_webos_upnp_xml(
    ip: PrivateIpv4,
    location_url: &str,
    xml: &str,
) -> Option<WebOsDiscoveryDesc> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let text_of = |tag: &str| -> Option<String> {
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(tag))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };
    Some(WebOsDiscoveryDesc {
        ip,
        location_url: Some(location_url.to_string()),
        friendly_name: text_of("friendlyName"),
        manufacturer: text_of("manufacturer"),
        model_name: text_of("modelName"),
        model_number: text_of("modelNumber"),
        udn: text_of("UDN"),
        wakeup_mac: None,
    })
}

pub fn parse_dial_upnp_xml(
    ip: PrivateIpv4,
    location_url: &str,
    xml: &str,
) -> Option<DialDeviceDesc> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let text_of = |tag: &str| -> Option<String> {
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case(tag))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };

    Some(DialDeviceDesc {
        ip,
        location_url: location_url.to_string(),
        friendly_name: text_of("friendlyName"),
        manufacturer: text_of("manufacturer"),
        model_name: text_of("modelName"),
        udn: text_of("UDN"),
        wakeup_mac: None,
    })
}

#[allow(dead_code)]
fn parse_linux_proc_arp(contents: &str, target_mac_lower: &str) -> Option<PrivateIpv4> {
    for line in contents.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4 {
            let ip_str = cols[0];
            let mac_str = cols[3].to_ascii_lowercase().replace('-', ":");
            if mac_str == target_mac_lower {
                if let Ok(ip) = PrivateIpv4::parse(ip_str) {
                    return Some(ip);
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
fn parse_linux_proc_arp_by_ip(contents: &str, target_ip: &str) -> Option<MacAddress> {
    for line in contents.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4 && cols[0] == target_ip {
            if let Ok(mac) = MacAddress::parse(cols[3]) {
                if mac.octets() != [0u8; 6] {
                    return Some(mac);
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
fn parse_windows_arp_by_ip(stdout: &str, target_ip: &str) -> Option<MacAddress> {
    for line in stdout.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 2 && cols[0] == target_ip {
            if let Ok(mac) = MacAddress::parse(cols[1]) {
                return Some(mac);
            }
        }
    }
    None
}

#[allow(dead_code)]
fn parse_windows_arp(stdout: &str, target_mac_lower: &str) -> Option<PrivateIpv4> {
    for line in stdout.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 2 {
            let mac_str = cols[1].to_ascii_lowercase().replace('-', ":");
            if mac_str == target_mac_lower {
                if let Ok(ip) = PrivateIpv4::parse(cols[0]) {
                    return Some(ip);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_and_linux_arp_tables() {
        let win = r#"
Interface: 192.168.1.10 --- 0x5
  Internet Address      Physical Address      Type
  192.168.1.1           11-22-33-44-55-66     dynamic
  192.168.1.100          aa-bb-cc-dd-ee-ff     dynamic
"#;
        let found_win = parse_windows_arp(win, "aa:bb:cc:dd:ee:ff").unwrap();
        assert_eq!(found_win.to_string(), "192.168.1.100");

        let linux = "IP address       HW type     Flags       HW address            Mask     Device\n\
                     192.168.1.100     0x1         0x2         aa:bb:cc:dd:ee:ff     *        eth0\n";
        let found_linux = parse_linux_proc_arp(linux, "aa:bb:cc:dd:ee:ff").unwrap();
        assert_eq!(found_linux.to_string(), "192.168.1.100");
    }

    #[test]
    fn parses_arp_by_ip_on_windows_and_linux() {
        let win = "  192.168.1.1           11-22-33-44-55-66     dynamic\n  192.168.1.120         aa-bb-cc-dd-ee-0f     dynamic\n";
        let m = parse_windows_arp_by_ip(win, "192.168.1.120").unwrap();
        assert_eq!(m.to_string(), "aa:bb:cc:dd:ee:0f");
        assert!(parse_windows_arp_by_ip(win, "192.168.1.121").is_none());

        let linux = "IP address       HW type     Flags       HW address            Mask     Device\n\
                     192.168.1.120     0x1         0x2         aa:bb:cc:dd:ee:0f     *        wlan0\n\
                     192.168.1.130     0x1         0x0         00:00:00:00:00:00     *        wlan0\n";
        assert_eq!(
            parse_linux_proc_arp_by_ip(linux, "192.168.1.120")
                .unwrap()
                .to_string(),
            "aa:bb:cc:dd:ee:0f"
        );
        assert!(parse_linux_proc_arp_by_ip(linux, "192.168.1.130").is_none());
    }

    #[test]
    fn parses_webos_ssdp_headers_and_upnp_xml_and_percent_decoding() {
        assert_eq!(percent_decode_utf8("LG%20OLED55C3"), "LG OLED55C3");
        assert_eq!(percent_decode_utf8("Sala%20%C3%91"), "Sala Ñ");
        assert_eq!(percent_decode_utf8("100%"), "100%");

        let ip = PrivateIpv4::parse("192.168.1.120").unwrap();
        let resp = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.120:1708/\r\nST: urn:lge-com:service:webos-second-screen:1\r\nUSN: uuid:abc-123::urn:lge-com:service:webos-second-screen:1\r\nDLNADeviceName.lge.com: LG%20OLED55C3\r\nWAKEUP: MAC=AA:BB:CC:DD:EE:0F;Timeout=60\r\n\r\n";
        let mut desc = parse_webos_ssdp_response(ip, resp);
        assert_eq!(desc.friendly_name.as_deref(), Some("LG OLED55C3"));
        assert_eq!(desc.wakeup_mac.as_deref(), Some("aa:bb:cc:dd:ee:0f"));
        assert_eq!(desc.udn.as_deref(), Some("uuid:abc-123"));
        assert!(desc.is_lg_webos());

        let xml = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0"><device>
<friendlyName>[LG] webOS TV OLED55C3PSA</friendlyName>
<manufacturer>LG Electronics</manufacturer>
<modelName>LG TV</modelName>
<modelNumber>OLED55C3PSA</modelNumber>
<UDN>uuid:abc-123</UDN>
</device></root>"#;
        let parsed = parse_webos_upnp_xml(ip, "http://192.168.1.120:1708/", xml).unwrap();
        merge_webos_desc(&mut desc, parsed);
        assert_eq!(desc.friendly_name.as_deref(), Some("[LG] webOS TV OLED55C3PSA"));
        assert_eq!(desc.model_number.as_deref(), Some("OLED55C3PSA"));
        assert_eq!(desc.manufacturer.as_deref(), Some("LG Electronics"));

        // Non-LG UPnP rootdevice (e.g. router) must not be flagged
        let other = parse_webos_ssdp_response(
            ip,
            "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.1:5000/desc.xml\r\nST: upnp:rootdevice\r\nSERVER: Linux UPnP/1.0\r\n\r\n",
        );
        assert!(!other.is_lg_webos());
    }

    #[test]
    fn extracts_ssdp_location_ip_and_wakeup_mac() {
        let resp = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.105:8009/upnp/dev/abc/desc\r\nWAKEUP: MAC=AA:BB:CC:DD:EE:02;Timeout=10\r\nST: urn:dial-multiscreen-org:service:dial:1\r\n";
        assert_eq!(
            extract_location_ipv4(resp),
            Some(Ipv4Addr::new(192, 168, 1, 105))
        );
        assert_eq!(
            extract_wakeup_mac(resp).as_deref(),
            Some("aa:bb:cc:dd:ee:02")
        );
    }

    #[test]
    fn parses_amazon_firetv_dial_upnp_xml() {
        let xml = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <device>
    <friendlyName>Fire TV Stick 4K</friendlyName>
    <manufacturer>Amazon</manufacturer>
    <modelName>AFTKA</modelName>
    <UDN>uuid:00000000-0000-0000-0000-000000000002</UDN>
  </device>
</root>"#;
        let ip = PrivateIpv4::parse("192.168.1.105").unwrap();
        let desc = parse_dial_upnp_xml(ip, "http://192.168.1.105:8009/desc", xml).unwrap();
        assert!(desc.is_amazon_fire_tv());
        assert_eq!(desc.friendly_name.as_deref(), Some("Fire TV Stick 4K"));
        assert_eq!(desc.manufacturer.as_deref(), Some("Amazon"));
        assert_eq!(desc.model_name.as_deref(), Some("AFTKA"));
        assert_eq!(
            desc.udn.as_deref(),
            Some("uuid:00000000-0000-0000-0000-000000000002")
        );
    }
}
