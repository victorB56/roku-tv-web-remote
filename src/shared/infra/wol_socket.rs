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
        socket
            .bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into())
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
