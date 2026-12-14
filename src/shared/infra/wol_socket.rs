use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use async_trait::async_trait;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::MacAddress;
use crate::shared::ports::WolPort;

pub struct UdpWolSender;

impl UdpWolSender {
    pub fn new() -> Self {
        Self
    }
}

impl Default for UdpWolSender {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl WolPort for UdpWolSender {
    async fn send_magic_packet(
        &self,
        mac: &MacAddress,
        subnet_broadcast: Option<Ipv4Addr>,
    ) -> Result<(), AppError> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "wol_socket",
                e.to_string(),
            ))
        })?;
        socket.set_broadcast(true).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "wol_broadcast",
                e.to_string(),
            ))
        })?;
        let local_bind_ip = detect_wol_interface_ip(subnet_broadcast).await;
        let bind_ip = local_bind_ip.unwrap_or(Ipv4Addr::UNSPECIFIED);
        socket
            .bind(&SocketAddrV4::new(bind_ip, 0).into())
            .or_else(|_| socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into()))
            .map_err(|e| {
                AppError::from(DiagnosticIncident::ecp_request_failed(
                    "wol_bind",
                    e.to_string(),
                ))
            })?;
        socket.set_nonblocking(true).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "wol_nonblocking",
                e.to_string(),
            ))
        })?;

        let std_sock: std::net::UdpSocket = socket.into();
        let udp = UdpSocket::from_std(std_sock).map_err(|e| {
            AppError::from(DiagnosticIncident::ecp_request_failed(
                "wol_tokio_udp",
                e.to_string(),
            ))
        })?;

        let packet = mac.magic_packet();
        let mut targets: Vec<Ipv4Addr> = vec![Ipv4Addr::BROADCAST];
        if let Some(bcast) = subnet_broadcast {
            if bcast != Ipv4Addr::BROADCAST {
                targets.push(bcast);
            }
        }

        // Send 3 bursts to both directed subnet broadcast and 255.255.255.255 on UDP :9 and :7
        for burst in 0..3 {
            for &ip in &targets {
                for port in [9u16, 7u16] {
                    let dest = SocketAddr::V4(SocketAddrV4::new(ip, port));
                    let _ = udp.send_to(&packet, dest).await;
                }
            }
            if burst < 2 {
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
        }

        Ok(())
    }
}

/// Detects the local IPv4 address of the NIC facing the target LAN subnet so Windows/Linux
/// hosts with virtual adapters (Docker, WSL, Hyper-V, VPN) transmit WoL broadcasts on the
/// physical Wi-Fi/Ethernet interface instead of an arbitrary default interface.
async fn detect_wol_interface_ip(subnet_broadcast: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
    let probe_ip = match subnet_broadcast {
        Some(bcast) if bcast != Ipv4Addr::BROADCAST => {
            let [a, b, c, _] = bcast.octets();
            Ipv4Addr::new(a, b, c, 1)
        }
        _ => Ipv4Addr::new(192, 168, 1, 1),
    };
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    sock.connect(SocketAddr::V4(SocketAddrV4::new(probe_ip, 9)))
        .await
        .ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V4(v4) if !v4.ip().is_loopback() && !v4.ip().is_unspecified() => Some(*v4.ip()),
        _ => None,
    }
}
