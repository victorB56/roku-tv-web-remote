use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::Semaphore;

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{MacAddress, PrivateIpv4};
use crate::shared::ports::LanDiscoveryPort;

const SSDP_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;
const SSDP_M_SEARCH: &[u8] =
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: roku:ecp\r\n\r\n";

pub struct SystemLanDiscovery;

impl SystemLanDiscovery {
    pub fn new() -> Self {
        Self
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
        let udp = UdpSocket::from_std(std_sock).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "ssdp_tokio_udp",
                e.to_string(),
            ))
        })?;

        let dest = SocketAddr::V4(SocketAddrV4::new(SSDP_MULTICAST_ADDR, SSDP_PORT));
        let _ = udp.send_to(SSDP_M_SEARCH, dest).await;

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
        let hosts = local_ip.subnet_24_hosts();
        let semaphore = Arc::new(Semaphore::new(64));
        let mut handles = Vec::with_capacity(hosts.len());

        for ip in hosts {
            let sem = semaphore.clone();
            handles.push(tokio::spawn(async move {
                let Ok(_permit) = sem.acquire_owned().await else {
                    return None;
                };
                let addr = SocketAddr::V4(SocketAddrV4::new(ip.inner(), 8060));
                match tokio::time::timeout(
                    Duration::from_millis(timeout_ms),
                    TcpStream::connect(addr),
                )
                .await
                {
                    Ok(Ok(_stream)) => Some(ip),
                    _ => None,
                }
            }));
        }

        let mut responsive = Vec::new();
        for handle in handles {
            if let Ok(Some(ip)) = handle.await {
                responsive.push(ip);
            }
        }
        Ok(responsive)
    }
}

fn extract_location_ipv4(ssdp_response: &str) -> Option<Ipv4Addr> {
    for line in ssdp_response.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("LOCATION:")
            .or_else(|| trimmed.strip_prefix("Location:"))
            .or_else(|| trimmed.strip_prefix("location:"))
        {
            if let Ok(url) = url::Url::parse(rest.trim()) {
                if let Some(host) = url.host_str() {
                    if let Ok(ip) = host.parse::<Ipv4Addr>() {
                        return Some(ip);
                    }
                }
            }
        }
    }
    None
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
    fn extracts_ssdp_location_ip() {
        let resp = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.100:8060/\r\nST: roku:ecp\r\n";
        assert_eq!(
            extract_location_ipv4(resp),
            Some(Ipv4Addr::new(192, 168, 1, 100))
        );
    }
}
