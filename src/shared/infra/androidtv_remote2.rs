//! Android TV / Google TV / Izzi TV Remote Protocol v2 client (`:6466` control, `:6467` pairing).
//!
//! Uses pure-Rust Protobuf framing (`androidtv_proto`) + persistent mTLS RSA-2048 identity
//! (`data/androidtv_cert.der` & `data/androidtv_key.der`).
//! Cross-platform TLS: `tokio-native-tls` + `p12` on Windows (`gnullvm`), `tokio-rustls` (`ring`) on Linux.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio::time::timeout;
use tracing::{debug, info, warn};

use crate::shared::domain::catalog::{AppInfo, AppKind};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::PrivateIpv4;
use crate::shared::infra::androidtv_proto::{
    build_pairing_configuration, build_pairing_option, build_pairing_request,
    build_pairing_secret, build_remote_app_link_launch, build_remote_configure,
    build_remote_key_inject, build_remote_ping_response, build_remote_set_active,
    compute_and_verify_pairing_secret, extract_rsa_mod_exp_from_cert_der, frame_message,
    generate_self_signed_cert_der, map_char_to_android_keycode, map_remote_key_to_android_keycode,
    parse_pairing_message, parse_remote_message, IncomingRemoteEvent, KEY_DIR_END_LONG,
    KEY_DIR_SHORT, KEY_DIR_START_LONG, PAIRING_STATUS_OK,
};
use crate::shared::ports::{AndroidTvCastInfo, AndroidTvGateway, AndroidTvLiveState};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone)]
struct ClientIdentity {
    cert_der: Vec<u8>,
    key_pkcs8_der: Vec<u8>,
    mod_bytes: Vec<u8>,
    exp_bytes: Vec<u8>,
}

#[cfg(windows)]
type MtlsStream = tokio_native_tls::TlsStream<TcpStream>;

#[cfg(not(windows))]
type MtlsStream = tokio_rustls::client::TlsStream<TcpStream>;

struct PendingPairing {
    stream: MtlsStream,
    server_mod: Vec<u8>,
    server_exp: Vec<u8>,
    server_name: Option<String>,
    created_at: Instant,
}

enum ControlCommand {
    Key { key_code: u32, direction: u64 },
    AppLink(String),
    Pong(u64),
    SetActive,
}

struct ControlSessionHandle {
    tx: mpsc::Sender<ControlCommand>,
}

pub struct AndroidTvRemote2Client {
    data_dir: PathBuf,
    http: reqwest::Client,
    identity: Mutex<Option<ClientIdentity>>,
    pending_pairings: Mutex<HashMap<Ipv4Addr, PendingPairing>>,
    sessions: Arc<Mutex<HashMap<Ipv4Addr, ControlSessionHandle>>>,
    live_states: Arc<RwLock<HashMap<Ipv4Addr, AndroidTvLiveState>>>,
}

impl AndroidTvRemote2Client {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_default();
        Self {
            data_dir: data_dir.as_ref().to_path_buf(),
            http,
            identity: Mutex::new(None),
            pending_pairings: Mutex::new(HashMap::new()),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            live_states: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    async fn load_or_create_identity(&self) -> Result<ClientIdentity, AppError> {
        let mut guard = self.identity.lock().await;
        if let Some(id) = guard.as_ref() {
            return Ok(id.clone());
        }

        let cert_path = self.data_dir.join("androidtv_cert.der");
        let key_path = self.data_dir.join("androidtv_key.der");

        if let (Ok(cert_der), Ok(key_pkcs8_der)) = (
            tokio::fs::read(&cert_path).await,
            tokio::fs::read(&key_path).await,
        ) {
            if let Some((mod_bytes, exp_bytes)) = extract_rsa_mod_exp_from_cert_der(&cert_der) {
                let id = ClientIdentity {
                    cert_der,
                    key_pkcs8_der,
                    mod_bytes,
                    exp_bytes,
                };
                *guard = Some(id.clone());
                return Ok(id);
            }
        }

        info!("Generating persistent RSA-2048 mTLS identity for Android TV Remote v2...");
        let (cert_der, key_pkcs8_der, mod_bytes, exp_bytes) =
            tokio::task::spawn_blocking(generate_self_signed_cert_der)
                .await
                .map_err(|e| {
                    DiagnosticIncident::storage_io_error("androidtv_cert", format!("join: {e}"))
                })??;

        let _ = tokio::fs::create_dir_all(&self.data_dir).await;
        let _ = tokio::fs::write(&cert_path, &cert_der).await;
        let _ = tokio::fs::write(&key_path, &key_pkcs8_der).await;

        let id = ClientIdentity {
            cert_der,
            key_pkcs8_der,
            mod_bytes,
            exp_bytes,
        };
        *guard = Some(id.clone());
        Ok(id)
    }

    #[cfg(windows)]
    async fn connect_mtls(
        &self,
        ip: PrivateIpv4,
        port: u16,
    ) -> Result<(MtlsStream, Vec<u8>), AppError> {
        let id = self.load_or_create_identity().await?;
        let target = format!("{}:{port}", ip.inner());

        let pfx = p12::PFX::new(&id.cert_der, &id.key_pkcs8_der, None, "1234", "multitv")
            .ok_or_else(|| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    "No se pudo construir contenedor PKCS#12 para mTLS",
                )
            })?;
        let p12_der = pfx.to_der();
        let native_id = native_tls::Identity::from_pkcs12(&p12_der, "1234").map_err(|e| {
            DiagnosticIncident::androidtv_connection_failed(
                &target,
                format!("native-tls Identity::from_pkcs12 falló: {e}"),
            )
        })?;

        let tls_connector = native_tls::TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .identity(native_id)
            .build()
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("TlsConnector::build falló: {e}"),
                )
            })?;
        let connector = tokio_native_tls::TlsConnector::from(tls_connector);

        let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect((ip.inner(), port)))
            .await
            .map_err(|_| {
                DiagnosticIncident::androidtv_connection_failed(&target, "TCP connect timeout")
            })?
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(&target, format!("TCP error: {e}"))
            })?;
        let _ = tcp.set_nodelay(true);

        let stream = timeout(CONNECT_TIMEOUT, connector.connect(&ip.inner().to_string(), tcp))
            .await
            .map_err(|_| {
                DiagnosticIncident::androidtv_connection_failed(&target, "mTLS handshake timeout")
            })?
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("mTLS handshake falló: {e}"),
                )
            })?;

        let server_cert_der = stream
            .get_ref()
            .peer_certificate()
            .ok()
            .flatten()
            .and_then(|c| c.to_der().ok())
            .unwrap_or_default();

        Ok((stream, server_cert_der))
    }

    #[cfg(not(windows))]
    async fn connect_mtls(
        &self,
        ip: PrivateIpv4,
        port: u16,
    ) -> Result<(MtlsStream, Vec<u8>), AppError> {
        use rustls::client::danger::{
            HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
        };
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
        use rustls::{DigitallySignedStruct, SignatureScheme};

        #[derive(Debug)]
        struct AcceptAnyLanCert {
            provider: Arc<rustls::crypto::CryptoProvider>,
        }

        impl ServerCertVerifier for AcceptAnyLanCert {
            fn verify_server_cert(
                &self,
                _end_entity: &CertificateDer<'_>,
                _intermediates: &[CertificateDer<'_>],
                _server_name: &ServerName<'_>,
                _ocsp: &[u8],
                _now: rustls::pki_types::UnixTime,
            ) -> Result<ServerCertVerified, rustls::Error> {
                Ok(ServerCertVerified::assertion())
            }

            fn verify_tls12_signature(
                &self,
                message: &[u8],
                cert: &CertificateDer<'_>,
                dss: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, rustls::Error> {
                rustls::crypto::verify_tls12_signature(
                    message,
                    cert,
                    dss,
                    &self.provider.signature_verification_algorithms,
                )
            }

            fn verify_tls13_signature(
                &self,
                message: &[u8],
                cert: &CertificateDer<'_>,
                dss: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, rustls::Error> {
                rustls::crypto::verify_tls13_signature(
                    message,
                    cert,
                    dss,
                    &self.provider.signature_verification_algorithms,
                )
            }

            fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
                self.provider
                    .signature_verification_algorithms
                    .supported_schemes()
            }
        }

        let id = self.load_or_create_identity().await?;
        let target = format!("{}:{port}", ip.inner());

        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cert_chain = vec![CertificateDer::from(id.cert_der.clone())];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(id.key_pkcs8_der.clone()));

        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(&target, format!("rustls: {e}"))
            })?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyLanCert { provider }))
            .with_client_auth_cert(cert_chain, key)
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("rustls client cert: {e}"),
                )
            })?;

        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect((ip.inner(), port)))
            .await
            .map_err(|_| {
                DiagnosticIncident::androidtv_connection_failed(&target, "TCP connect timeout")
            })?
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(&target, format!("TCP error: {e}"))
            })?;
        let _ = tcp.set_nodelay(true);

        let server_name = ServerName::IpAddress(ip.inner().into());
        let stream = timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
            .await
            .map_err(|_| {
                DiagnosticIncident::androidtv_connection_failed(&target, "mTLS handshake timeout")
            })?
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("mTLS handshake falló: {e}"),
                )
            })?;

        let server_cert_der = stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|certs| certs.first())
            .map(|c| c.as_ref().to_vec())
            .unwrap_or_default();

        Ok((stream, server_cert_der))
    }

    async fn get_or_spawn_session(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
    ) -> Result<mpsc::Sender<ControlCommand>, AppError> {
        {
            let guard = self.sessions.lock().await;
            if let Some(handle) = guard.get(&ip.inner()) {
                if !handle.tx.is_closed() {
                    return Ok(handle.tx.clone());
                }
            }
        }

        let target = format!("{}:{control_port}", ip.inner());
        let (mut stream, _) = self.connect_mtls(ip, control_port).await?;

        // Step 1: Read server RemoteConfigure -> reply with our RemoteConfigure
        let first = read_framed_msg(&mut stream, IO_TIMEOUT).await.map_err(|e| {
            DiagnosticIncident::androidtv_connection_failed(
                &target,
                format!("No se recibió RemoteConfigure (¿falta vincular?): {e}"),
            )
        })?;
        info!(
            "Android TV {target} received RemoteConfigure ({} bytes)",
            first.len()
        );
        write_framed_msg(&mut stream, &build_remote_configure())
            .await
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("Error enviando RemoteConfigure: {e}"),
                )
            })?;

        // Step 2: Read server RemoteSetActive -> reply with our RemoteSetActive
        let second = read_framed_msg(&mut stream, IO_TIMEOUT).await.map_err(|e| {
            DiagnosticIncident::androidtv_connection_failed(
                &target,
                format!("No se recibió RemoteSetActive: {e}"),
            )
        })?;
        info!(
            "Android TV {target} received RemoteSetActive ({} bytes, events={:?})",
            second.len(),
            parse_remote_message(&second)
        );
        write_framed_msg(&mut stream, &build_remote_set_active())
            .await
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("Error enviando RemoteSetActive: {e}"),
                )
            })?;

        let (tx, mut rx) = mpsc::channel::<ControlCommand>(64);
        let live_states = self.live_states.clone();
        let sessions_ref = self.sessions.clone();
        let ip_addr = ip.inner();

        {
            let mut map = live_states.write().await;
            let entry = map.entry(ip_addr).or_default();
            entry.connected = true;
            entry.powered_on = true;
        }

        let (mut reader, mut writer) = tokio::io::split(stream);
        let tx_for_reader = tx.clone();

        // Dedicated writer task (never cancels TLS reads!)
        let sessions_writer = sessions_ref.clone();
        let live_writer = live_states.clone();
        tokio::spawn(async move {
            while let Some(cmd) = rx.recv().await {
                let payload = match cmd {
                    ControlCommand::Key { key_code, direction } => {
                        build_remote_key_inject(key_code, direction)
                    }
                    ControlCommand::AppLink(link) => build_remote_app_link_launch(&link),
                    ControlCommand::Pong(val1) => build_remote_ping_response(val1),
                    ControlCommand::SetActive => build_remote_set_active(),
                };
                if let Err(e) = write_framed_msg(&mut writer, &payload).await {
                    warn!("Android TV {ip_addr} write error: {e}");
                    break;
                }
            }
            sessions_writer.lock().await.remove(&ip_addr);
            if let Some(entry) = live_writer.write().await.get_mut(&ip_addr) {
                entry.connected = false;
            }
        });

        // Dedicated reader task (handles Ping, Volume, PowerState, CurrentApp, RemoteError)
        tokio::spawn(async move {
            let mut len_buf = [0u8; 1];
            loop {
                match read_framed_msg_no_timeout(&mut reader, &mut len_buf).await {
                    Ok(payload) => {
                        let events = parse_remote_message(&payload);
                        debug!("Android TV {ip_addr} rx events={events:?}");
                        for ev in events {
                            match ev {
                                IncomingRemoteEvent::Ping(val1) => {
                                    let _ = tx_for_reader.send(ControlCommand::Pong(val1)).await;
                                }
                                IncomingRemoteEvent::SetActive(_) => {
                                    let _ = tx_for_reader.send(ControlCommand::SetActive).await;
                                }
                                IncomingRemoteEvent::RemoteError => {
                                    warn!("Android TV {ip_addr} reported RemoteError!");
                                }
                                IncomingRemoteEvent::PowerState(started) => {
                                    let mut map = live_states.write().await;
                                    let entry = map.entry(ip_addr).or_default();
                                    entry.connected = true;
                                    entry.powered_on = started;
                                }
                                IncomingRemoteEvent::Volume { level, max, muted } => {
                                    info!(
                                        "Android TV {ip_addr} volume={level}/{max} muted={muted}"
                                    );
                                    let mut map = live_states.write().await;
                                    let entry = map.entry(ip_addr).or_default();
                                    entry.connected = true;
                                    entry.volume_level = Some(level);
                                    entry.volume_max = Some(max);
                                    entry.muted = Some(muted);
                                }
                                IncomingRemoteEvent::CurrentApp(pkg) => {
                                    info!("Android TV {ip_addr} foreground app={pkg}");
                                    let mut map = live_states.write().await;
                                    let entry = map.entry(ip_addr).or_default();
                                    entry.connected = true;
                                    entry.current_package = Some(pkg);
                                }
                                IncomingRemoteEvent::Configure | IncomingRemoteEvent::Other => {}
                            }
                        }
                    }
                    Err(e) => {
                        info!("Android TV {ip_addr} reader closed: {e}");
                        break;
                    }
                }
            }
            sessions_ref.lock().await.remove(&ip_addr);
            if let Some(entry) = live_states.write().await.get_mut(&ip_addr) {
                entry.connected = false;
            }
        });

        let mut guard = self.sessions.lock().await;
        guard.insert(ip_addr, ControlSessionHandle { tx: tx.clone() });
        Ok(tx)
    }
}

async fn write_framed_msg<S: AsyncWrite + Unpin>(stream: &mut S, payload: &[u8]) -> std::io::Result<()> {
    let framed = frame_message(payload);
    stream.write_all(&framed).await?;
    stream.flush().await
}

async fn read_framed_msg<S: AsyncRead + Unpin>(
    stream: &mut S,
    dur: Duration,
) -> std::io::Result<Vec<u8>> {
    let mut byte = [0u8; 1];
    timeout(dur, read_framed_msg_no_timeout(stream, &mut byte))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout reading frame"))?
}

async fn read_framed_msg_no_timeout<S: AsyncRead + Unpin>(
    stream: &mut S,
    byte: &mut [u8; 1],
) -> std::io::Result<Vec<u8>> {
    let mut len: usize = 0;
    let mut shift = 0u32;
    loop {
        stream.read_exact(byte).await?;
        let b = byte[0];
        if shift >= 28 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "varint length too large",
            ));
        }
        len |= ((b & 0x7F) as usize) << shift;
        if (b & 0x80) == 0 {
            break;
        }
        shift += 7;
    }
    if len > 256 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("frame too large: {len}"),
        ));
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await?;
    Ok(payload)
}

#[derive(Deserialize)]
struct EurekaInfoRaw {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    cast_build_revision: Option<String>,
}

/// Curated quick-launch catalog for Android TV / Google TV / Izzi TV boxes.
pub fn curated_androidtv_apps() -> Vec<AppInfo> {
    let entries = [
        ("https://www.youtube.com", "YouTube"),
        ("https://www.netflix.com/title", "Netflix"),
        ("https://app.primevideo.com", "Prime Video"),
        ("https://www.disneyplus.com", "Disney+"),
        ("https://play.max.com", "Max"),
        ("https://open.spotify.com", "Spotify"),
        ("https://www.crunchyroll.com", "Crunchyroll"),
        ("https://app.plex.tv", "Plex"),
        ("https://vix.com", "ViX"),
        ("market://details?id=com.izzi.izzigo", "izzi go"),
        ("https://play.google.com/store", "Google Play"),
    ];
    entries
        .into_iter()
        .map(|(link, name)| AppInfo {
            id: link.to_string(),
            raw_name: name.to_string(),
            name: name.to_string(),
            kind: AppKind::App,
            version: None,
            icon_url: String::new(),
            is_favorite: false,
        })
        .collect()
}

#[async_trait]
impl AndroidTvGateway for AndroidTvRemote2Client {
    async fn probe_cast_info(&self, ip: PrivateIpv4) -> Option<AndroidTvCastInfo> {
        let url = format!("http://{}:8008/setup/eureka_info?options=detail", ip.inner());
        let resp = self.http.get(&url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let raw: EurekaInfoRaw = resp.json().await.ok()?;
        Some(AndroidTvCastInfo {
            name: raw.name.filter(|s| !s.trim().is_empty()),
            cast_build: raw.cast_build_revision.filter(|s| !s.trim().is_empty()),
        })
    }

    async fn start_pairing(
        &self,
        ip: PrivateIpv4,
        pairing_port: u16,
    ) -> Result<Option<String>, AppError> {
        let target = format!("{}:{pairing_port}", ip.inner());
        let (mut stream, server_cert_der) = self.connect_mtls(ip, pairing_port).await?;
        let (server_mod, server_exp) = extract_rsa_mod_exp_from_cert_der(&server_cert_der)
            .ok_or_else(|| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    "No se pudo extraer llave RSA pública del certificado del Android TV",
                )
            })?;

        // 1. PairingRequest -> PairingRequestAck
        write_framed_msg(&mut stream, &build_pairing_request("roku-web", "Multi-TV Hub"))
            .await
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("PairingRequest write: {e}"),
                )
            })?;
        let ack1 = parse_pairing_message(
            &read_framed_msg(&mut stream, IO_TIMEOUT).await.map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("PairingRequestAck read: {e}"),
                )
            })?,
        );
        if ack1.status != PAIRING_STATUS_OK || !ack1.has_request_ack {
            return Err(DiagnosticIncident::androidtv_connection_failed(
                &target,
                format!("PairingRequest rechazado (status={})", ack1.status),
            )
            .into());
        }

        // 2. PairingOption -> PairingOption
        write_framed_msg(&mut stream, &build_pairing_option())
            .await
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("PairingOption write: {e}"),
                )
            })?;
        let opt_resp = parse_pairing_message(
            &read_framed_msg(&mut stream, IO_TIMEOUT).await.map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("PairingOption read: {e}"),
                )
            })?,
        );
        if opt_resp.status != PAIRING_STATUS_OK {
            return Err(DiagnosticIncident::androidtv_connection_failed(
                &target,
                format!("PairingOption rechazado (status={})", opt_resp.status),
            )
            .into());
        }

        // 3. PairingConfiguration -> PairingConfigurationAck (6-char hex PIN appears on TV!)
        write_framed_msg(&mut stream, &build_pairing_configuration())
            .await
            .map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("PairingConfiguration write: {e}"),
                )
            })?;
        let cfg_ack = parse_pairing_message(
            &read_framed_msg(&mut stream, IO_TIMEOUT).await.map_err(|e| {
                DiagnosticIncident::androidtv_connection_failed(
                    &target,
                    format!("PairingConfigurationAck read: {e}"),
                )
            })?,
        );
        if cfg_ack.status != PAIRING_STATUS_OK || !cfg_ack.has_config_ack {
            return Err(DiagnosticIncident::androidtv_connection_failed(
                &target,
                format!("PairingConfiguration rechazado (status={})", cfg_ack.status),
            )
            .into());
        }

        let server_name = ack1.server_name.clone();
        let mut guard = self.pending_pairings.lock().await;
        guard.insert(
            ip.inner(),
            PendingPairing {
                stream,
                server_mod,
                server_exp,
                server_name: server_name.clone(),
                created_at: Instant::now(),
            },
        );
        Ok(server_name)
    }

    async fn verify_pin(
        &self,
        ip: PrivateIpv4,
        hex_pin: &str,
    ) -> Result<Option<String>, AppError> {
        let id = self.load_or_create_identity().await?;
        let mut pending = {
            let mut guard = self.pending_pairings.lock().await;
            guard.remove(&ip.inner())
        }
        .ok_or_else(|| {
            DiagnosticIncident::androidtv_pin_invalid(
                "No hay una sesión de vinculación activa; pulsa primero 'Mostrar código en TV'.",
            )
        })?;

        if pending.created_at.elapsed() > Duration::from_secs(120) {
            return Err(DiagnosticIncident::androidtv_pin_invalid(
                "La sesión de código expiró (>120 s). Vuelve a solicitar un código nuevo.",
            )
            .into());
        }

        let secret = compute_and_verify_pairing_secret(
            &id.mod_bytes,
            &id.exp_bytes,
            &pending.server_mod,
            &pending.server_exp,
            hex_pin,
        )?;

        write_framed_msg(&mut pending.stream, &build_pairing_secret(&secret))
            .await
            .map_err(|e| {
                DiagnosticIncident::androidtv_pin_invalid(format!("Error enviando secreto: {e}"))
            })?;

        let ack = parse_pairing_message(
            &read_framed_msg(&mut pending.stream, IO_TIMEOUT)
                .await
                .map_err(|e| {
                    DiagnosticIncident::androidtv_pin_invalid(format!(
                        "Error leyendo PairingSecretAck: {e}"
                    ))
                })?,
        );

        if ack.status != PAIRING_STATUS_OK || !ack.has_secret_ack {
            return Err(DiagnosticIncident::androidtv_pin_invalid(format!(
                "La TV rechazó el código (status={}).",
                ack.status
            ))
            .into());
        }

        Ok(pending.server_name)
    }

    async fn send_key(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        key: RemoteKey,
    ) -> Result<(), AppError> {
        let key_code = map_remote_key_to_android_keycode(key).ok_or_else(|| {
            DiagnosticIncident::invalid_remote_key(key.as_ecp_str(), "Tecla no mapeada en Android TV")
        })?;
        let tx = self.get_or_spawn_session(ip, control_port).await?;
        tx.send(ControlCommand::Key {
            key_code,
            direction: KEY_DIR_SHORT,
        })
        .await
        .map_err(|_| {
            DiagnosticIncident::androidtv_connection_failed(
                &format!("{}:{control_port}", ip.inner()),
                "Canal de control cerrado",
            )
        })?;
        Ok(())
    }

    async fn key_down(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        key: RemoteKey,
    ) -> Result<(), AppError> {
        let key_code = map_remote_key_to_android_keycode(key).ok_or_else(|| {
            DiagnosticIncident::invalid_remote_key(key.as_ecp_str(), "Tecla no mapeada en Android TV")
        })?;
        let tx = self.get_or_spawn_session(ip, control_port).await?;
        tx.send(ControlCommand::Key {
            key_code,
            direction: KEY_DIR_START_LONG,
        })
        .await
        .map_err(|_| {
            DiagnosticIncident::androidtv_connection_failed(
                &format!("{}:{control_port}", ip.inner()),
                "Canal de control cerrado",
            )
        })?;
        Ok(())
    }

    async fn key_up(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        key: RemoteKey,
    ) -> Result<(), AppError> {
        let key_code = map_remote_key_to_android_keycode(key).ok_or_else(|| {
            DiagnosticIncident::invalid_remote_key(key.as_ecp_str(), "Tecla no mapeada en Android TV")
        })?;
        let tx = self.get_or_spawn_session(ip, control_port).await?;
        tx.send(ControlCommand::Key {
            key_code,
            direction: KEY_DIR_END_LONG,
        })
        .await
        .map_err(|_| {
            DiagnosticIncident::androidtv_connection_failed(
                &format!("{}:{control_port}", ip.inner()),
                "Canal de control cerrado",
            )
        })?;
        Ok(())
    }

    async fn launch_app_link(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        app_link: &str,
    ) -> Result<(), AppError> {
        let tx = self.get_or_spawn_session(ip, control_port).await?;
        tx.send(ControlCommand::AppLink(app_link.to_string()))
            .await
            .map_err(|_| {
                DiagnosticIncident::androidtv_connection_failed(
                    &format!("{}:{control_port}", ip.inner()),
                    "Canal de control cerrado",
                )
            })?;
        Ok(())
    }

    async fn send_text(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        text: &str,
    ) -> Result<(), AppError> {
        let tx = self.get_or_spawn_session(ip, control_port).await?;
        for ch in text.chars() {
            if let Some(code) = map_char_to_android_keycode(ch) {
                let _ = tx
                    .send(ControlCommand::Key {
                        key_code: code,
                        direction: KEY_DIR_SHORT,
                    })
                    .await;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
        Ok(())
    }

    async fn live_state(&self, ip: PrivateIpv4) -> AndroidTvLiveState {
        let map = self.live_states.read().await;
        map.get(&ip.inner()).cloned().unwrap_or_default()
    }
}
