use std::collections::HashMap;
use std::net::{SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use reqwest::header::CONTENT_TYPE;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, oneshot, watch, Mutex, RwLock};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{
    LgWebOsConfig, LgWebOsPairingType, MacAddress, PowerMode, PrivateIpv4,
};
use crate::shared::ports::{
    IconAsset, WebOsChannelInfo, WebOsExternalInput, WebOsForegroundApp, WebOsGateway,
    WebOsLaunchPoint, WebOsPairingResult, WebOsPointerEvent, WebOsPushEvent,
    WebOsTelemetrySnapshot, WebOsVolumeSnapshot,
};

pub const WEBOS_WSS_PORT: u16 = 3001;
pub const WEBOS_WS_PORT: u16 = 3000;

const TCP_CONNECT_TIMEOUT_MS: u64 = 2200;
const WS_HANDSHAKE_TIMEOUT_MS: u64 = 3500;
const SSAP_REQUEST_TIMEOUT_MS: u64 = 4500;
const SILENT_REGISTER_TIMEOUT_MS: u64 = 4500;
const PROMPT_PAIRING_TIMEOUT_SECS: u64 = 45;
const PIN_PROMPT_READY_TIMEOUT_SECS: u64 = 6;
const PIN_SESSION_TTL_SECS: u64 = 90;

const SUB_ID_VOLUME: &str = "sub_volume";
const SUB_ID_APP: &str = "sub_app";
const SUB_ID_POWER: &str = "sub_power";
const SUB_ID_CHANNEL: &str = "sub_channel";

/// Complete modern webOS SSAP permission set.
///
/// IMPORTANT: Never add `signatures` or `signed` to the `register` manifest; LG firmware
/// 2024/2025 rejects the legacy Connect SDK `com.lge.test` certificate (`403 blacklisted certificate`).
pub const WEBOS_PERMISSIONS: &[&str] = &[
    "LAUNCH",
    "LAUNCH_WEBAPP",
    "APP_TO_APP",
    "CLOSE",
    "TEST_OPEN",
    "TEST_PROTECTED",
    "CONTROL_AUDIO",
    "CONTROL_DISPLAY",
    "CONTROL_INPUT_JOYSTICK",
    "CONTROL_INPUT_MEDIA_RECORDING",
    "CONTROL_INPUT_MEDIA_PLAYBACK",
    "CONTROL_INPUT_TV",
    "CONTROL_POWER",
    "CONTROL_TV_SCREEN",
    "CONTROL_TV_STANDBY",
    "CONTROL_MOUSE_AND_KEYBOARD",
    "READ_APP_STATUS",
    "READ_CURRENT_CHANNEL",
    "READ_INPUT_DEVICE_LIST",
    "READ_NETWORK_STATE",
    "READ_RUNNING_APPS",
    "READ_TV_CHANNEL_LIST",
    "WRITE_NOTIFICATION_TOAST",
    "READ_POWER_STATE",
    "READ_COUNTRY_INFO",
    "READ_SETTINGS",
    "READ_INSTALLED_APPS",
    "READ_LGE_SDX",
    "READ_LGE_TV_INPUT_EVENTS",
];

/// Builds a signature-less SSAP `register` JSON frame compatible with webOS 4.x through webOS 25.
pub fn build_register_frame(
    req_id: &str,
    pairing_type: LgWebOsPairingType,
    client_key: Option<&str>,
) -> Value {
    let pairing_str = match pairing_type {
        LgWebOsPairingType::Prompt => "PROMPT",
        LgWebOsPairingType::Pin => "PIN",
    };
    let mut payload = json!({
        "forcePairing": false,
        "pairingType": pairing_str,
        "manifest": {
            "manifestVersion": 1,
            "permissions": WEBOS_PERMISSIONS,
        }
    });
    if let Some(key) = client_key.map(str::trim).filter(|k| !k.is_empty()) {
        payload["client-key"] = json!(key);
    }
    json!({
        "id": req_id,
        "type": "register",
        "payload": payload,
    })
}

/// Formats a Magic Remote secondary pointer socket frame (`key:value\n...\n\n`).
pub fn format_pointer_frame(event: &WebOsPointerEvent) -> String {
    match event {
        WebOsPointerEvent::Button { name } => {
            let clean: String = name
                .trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            format!("type:button\nname:{}\n\n", clean.to_ascii_uppercase())
        }
        WebOsPointerEvent::Click => "type:click\n\n".to_string(),
        WebOsPointerEvent::Move { dx, dy, down } => {
            let qx = dx.round().clamp(-127.0, 127.0) as i32;
            let qy = dy.round().clamp(-127.0, 127.0) as i32;
            let down_flag = i32::from(*down);
            format!("type:move\ndx:{qx}\ndy:{qy}\ndown:{down_flag}\n\n")
        }
        WebOsPointerEvent::Scroll { dx, dy } => {
            let qx = dx.round().clamp(-127.0, 127.0) as i32;
            let qy = dy.round().clamp(-127.0, 127.0) as i32;
            format!("type:scroll\ndx:{qx}\ndy:{qy}\n\n")
        }
    }
}

/// Parses `ssap://audio/getVolume` payload (supporting both classic top-level and webOS 22+ `volumeStatus`).
pub fn parse_webos_volume(payload: &Value) -> Option<WebOsVolumeSnapshot> {
    let vs = payload.get("volumeStatus");
    let vol_raw = payload
        .get("volume")
        .and_then(Value::as_i64)
        .or_else(|| vs.and_then(|v| v.get("volume")).and_then(Value::as_i64))?;
    let volume = vol_raw.clamp(0, 100) as u8;
    let muted = payload
        .get("muted")
        .and_then(Value::as_bool)
        .or_else(|| payload.get("mute").and_then(Value::as_bool))
        .or_else(|| {
            vs.and_then(|v| v.get("muteStatus").or_else(|| v.get("mute")))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false);
    let sound_output = vs
        .and_then(|v| v.get("soundOutput"))
        .or_else(|| payload.get("soundOutput"))
        .or_else(|| payload.get("scenario"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    Some(WebOsVolumeSnapshot {
        volume,
        muted,
        sound_output,
    })
}

/// Parses `ssap://com.webos.applicationManager/getForegroundAppInfo` payload.
pub fn parse_webos_foreground_app(payload: &Value) -> Option<WebOsForegroundApp> {
    let app_id = payload
        .get("appId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let window_id = payload
        .get("windowId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let process_id = payload
        .get("processId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    Some(WebOsForegroundApp {
        app_id: app_id.to_string(),
        window_id,
        process_id,
    })
}

/// Maps `ssap://com.webos.service.tvpower/power/getPowerState` to `PowerMode`.
pub fn parse_webos_power_state(payload: &Value) -> Option<(PowerMode, String)> {
    let state_str = payload
        .get("state")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let processing = payload
        .get("processing")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");

    let lower = state_str.to_ascii_lowercase();
    let proc_lower = processing.to_ascii_lowercase();

    let mode = if lower == "screen off" || proc_lower == "screen off" {
        PowerMode::Headless
    } else if lower == "active" {
        PowerMode::PowerOn
    } else if lower.contains("standby")
        || lower.contains("suspend")
        || lower.contains("power off")
    {
        PowerMode::DisplayOff
    } else {
        PowerMode::Unknown(state_str.to_string())
    };
    Some((mode, state_str.to_string()))
}

/// Parses `ssap://tv/getExternalInputList` payload.
pub fn parse_webos_external_inputs(payload: &Value) -> Vec<WebOsExternalInput> {
    let Some(arr) = payload.get("devices").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let label = item
                .get("label")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let app_id = item
                .get("appId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    let slug = id.to_ascii_lowercase().replace('_', "");
                    format!("com.webos.app.{slug}")
                });
            let icon_url = item
                .get("icon")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let connected = item
                .get("connected")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(WebOsExternalInput {
                id: id.to_string(),
                label: label.to_string(),
                app_id,
                icon_url,
                connected,
            })
        })
        .collect()
}

/// Parses `ssap://com.webos.applicationManager/listLaunchPoints` payload.
pub fn parse_webos_launch_points(payload: &Value) -> Vec<WebOsLaunchPoint> {
    let arr = payload
        .get("launchPoints")
        .or_else(|| payload.get("apps"))
        .and_then(Value::as_array);
    let Some(items) = arr else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let app_id = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let title = item
                .get("title")
                .or_else(|| item.get("appDescription"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(app_id);
            let icon_url = item
                .get("icon")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let large_icon_url = item
                .get("largeIcon")
                .or_else(|| item.get("extraLargeIcon"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let system_app = item
                .get("systemApp")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let visible = item.get("visible").and_then(Value::as_bool).unwrap_or(true);
            Some(WebOsLaunchPoint {
                app_id: app_id.to_string(),
                title: title.to_string(),
                icon_url,
                large_icon_url,
                system_app,
                visible,
            })
        })
        .collect()
}

/// Parses a single channel object from `getCurrentChannel` or `getChannelList`.
pub fn parse_webos_single_channel(item: &Value) -> Option<WebOsChannelInfo> {
    let channel_number = item
        .get("channelNumber")
        .and_then(|v| {
            v.as_str()
                .map(ToString::to_string)
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    let channel_name = item
        .get("channelName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&channel_number)
        .to_string();
    let channel_id = item
        .get("channelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let channel_type = item
        .get("channelTypeName")
        .or_else(|| item.get("channelModeName"))
        .or_else(|| item.get("channelMode"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    Some(WebOsChannelInfo {
        channel_id,
        channel_number,
        channel_name,
        channel_type,
    })
}

/// Parses `ssap://tv/getChannelList` payload.
pub fn parse_webos_channels(payload: &Value) -> Vec<WebOsChannelInfo> {
    let Some(arr) = payload.get("channelList").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter().filter_map(parse_webos_single_channel).collect()
}

#[cfg(windows)]
fn build_lan_ws_connector(_target_proof: PrivateIpv4) -> Result<Connector, AppError> {
    let tls = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|e| {
            AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                "native_tls_init",
                e.to_string(),
            ))
        })?;
    Ok(Connector::NativeTls(tls))
}

#[cfg(not(windows))]
#[derive(Debug)]
struct LanSelfSignedVerifier {
    provider: Arc<rustls::crypto::CryptoProvider>,
}

#[cfg(not(windows))]
impl LanSelfSignedVerifier {
    fn new(provider: Arc<rustls::crypto::CryptoProvider>) -> Self {
        Self { provider }
    }
}

#[cfg(not(windows))]
impl rustls::client::danger::ServerCertVerifier for LanSelfSignedVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls_pki_types::CertificateDer<'_>,
        _intermediates: &[rustls_pki_types::CertificateDer<'_>],
        _server_name: &rustls_pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls_pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls_pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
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
        cert: &rustls_pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(not(windows))]
fn build_lan_ws_connector(_target_proof: PrivateIpv4) -> Result<Connector, AppError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| {
            AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                "rustls_proto",
                e.to_string(),
            ))
        })?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(LanSelfSignedVerifier::new(provider)))
        .with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(cfg)))
}

#[derive(Debug, Clone)]
enum RegisterState {
    Pending,
    PromptingOnTv,
    Registered(String),
    Rejected(DiagnosticIncident),
}

enum ActorCommand {
    SendFrame {
        id: Option<String>,
        frame: Value,
        reply: Option<oneshot::Sender<Result<Value, AppError>>>,
    },
    Ping {
        reply: oneshot::Sender<Result<u64, AppError>>,
    },
    Shutdown,
}

struct PointerSocketHandle {
    tx: mpsc::Sender<String>,
    alive: Arc<AtomicBool>,
}

impl PointerSocketHandle {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    async fn send_raw(&self, frame: String) -> Result<(), AppError> {
        self.tx.send(frame).await.map_err(|_| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                "netinput.pointer.sock",
                "Canal secundario de puntero cerrado.",
            ))
        })
    }
}

struct SessionHandle {
    ip: PrivateIpv4,
    port: u16,
    use_ssl: bool,
    client_key: RwLock<Option<String>>,
    cmd_tx: mpsc::Sender<ActorCommand>,
    reg_rx: watch::Receiver<RegisterState>,
    telemetry: Arc<RwLock<WebOsTelemetrySnapshot>>,
    pointer: Mutex<Option<PointerSocketHandle>>,
    next_req_id: AtomicU64,
    alive: Arc<AtomicBool>,
    subscriptions_started: AtomicBool,
    endpoint_override: Option<SocketAddr>,
}

impl SessionHandle {
    fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    fn spawn(
        ip: PrivateIpv4,
        port: u16,
        use_ssl: bool,
        ws_stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
        push_tx: broadcast::Sender<WebOsPushEvent>,
        endpoint_override: Option<SocketAddr>,
    ) -> Arc<Self> {
        let (cmd_tx, mut cmd_rx) = mpsc::channel::<ActorCommand>(64);
        let (reg_tx, reg_rx) = watch::channel(RegisterState::Pending);
        let telemetry = Arc::new(RwLock::new(WebOsTelemetrySnapshot {
            connected: true,
            port,
            use_ssl,
            ..Default::default()
        }));
        let alive = Arc::new(AtomicBool::new(true));

        let handle = Arc::new(Self {
            ip,
            port,
            use_ssl,
            client_key: RwLock::new(None),
            cmd_tx,
            reg_rx,
            telemetry: telemetry.clone(),
            pointer: Mutex::new(None),
            next_req_id: AtomicU64::new(1),
            alive: alive.clone(),
            subscriptions_started: AtomicBool::new(false),
            endpoint_override,
        });

        tokio::spawn(async move {
            let (mut sink, mut stream) = ws_stream.split();
            let mut pending: HashMap<String, oneshot::Sender<Result<Value, AppError>>> =
                HashMap::new();
            let mut pending_ping: Option<(Instant, oneshot::Sender<Result<u64, AppError>>)> = None;
            let mut register_id: Option<String> = None;

            let disconnect_reason: String = loop {
                tokio::select! {
                    cmd_opt = cmd_rx.recv() => {
                        let Some(cmd) = cmd_opt else {
                            let _ = sink.close().await;
                            break "session dropped".to_string();
                        };
                        match cmd {
                            ActorCommand::SendFrame { id, frame, reply } => {
                                if frame.get("type").and_then(Value::as_str) == Some("register") {
                                    register_id = id.clone();
                                }
                                if let (Some(req_id), Some(tx)) = (id, reply) {
                                    pending.insert(req_id, tx);
                                }
                                let text = frame.to_string();
                                if let Err(e) = sink.send(Message::text(text)).await {
                                    break e.to_string();
                                }
                            }
                            ActorCommand::Ping { reply } => {
                                let started = Instant::now();
                                if let Err(e) = sink.send(Message::Ping(Vec::new().into())).await {
                                    let _ = reply.send(Err(DiagnosticIncident::webos_ws_disconnected(
                                        &format!("{ip}:{port}"),
                                        e.to_string(),
                                    ).into()));
                                    break e.to_string();
                                }
                                pending_ping = Some((started, reply));
                            }
                            ActorCommand::Shutdown => {
                                let _ = sink.close().await;
                                break "shutdown requested".to_string();
                            }
                        }
                    }
                    msg_opt = stream.next() => {
                        let Some(msg_res) = msg_opt else {
                            break "EOF from TV WebSocket".to_string();
                        };
                        let msg = match msg_res {
                            Ok(m) => m,
                            Err(e) => break e.to_string(),
                        };
                        match msg {
                            Message::Text(utf8) => {
                                let Ok(val) = serde_json::from_str::<Value>(utf8.as_str()) else {
                                    continue;
                                };
                                let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
                                let msg_id = val.get("id").and_then(Value::as_str).unwrap_or("");
                                let payload = val.get("payload").cloned().unwrap_or(Value::Null);

                                // 1. Handle `register` handshake lifecycle
                                if register_id.as_deref() == Some(msg_id) || msg_type == "registered" {
                                    if msg_type == "registered" {
                                        let key = payload
                                            .get("client-key")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .trim()
                                            .to_string();
                                        let _ = reg_tx.send(RegisterState::Registered(key));
                                        continue;
                                    } else if msg_type == "response"
                                        && payload.get("pairingType").is_some()
                                    {
                                        let _ = reg_tx.send(RegisterState::PromptingOnTv);
                                        continue;
                                    } else if msg_type == "error" {
                                        let err_text = val
                                            .get("error")
                                            .and_then(Value::as_str)
                                            .unwrap_or("403 pairing rejected");
                                        let lower = err_text.to_ascii_lowercase();
                                        let inc = if lower.contains("pin") {
                                            DiagnosticIncident::webos_pin_invalid(err_text)
                                        } else {
                                            DiagnosticIncident::webos_pairing_rejected(err_text)
                                        };
                                        let _ = reg_tx.send(RegisterState::Rejected(inc));
                                        continue;
                                    }
                                }

                                // 2. Handle active push subscriptions
                                match msg_id {
                                    SUB_ID_VOLUME if msg_type == "response" => {
                                        if let Some(snap) = parse_webos_volume(&payload) {
                                            telemetry.write().await.volume = Some(snap.clone());
                                            let _ = push_tx.send(WebOsPushEvent::Volume {
                                                ip,
                                                snapshot: snap,
                                            });
                                        }
                                        continue;
                                    }
                                    SUB_ID_APP if msg_type == "response" => {
                                        if let Some(app) = parse_webos_foreground_app(&payload) {
                                            telemetry.write().await.foreground_app =
                                                Some(app.clone());
                                            let _ = push_tx.send(WebOsPushEvent::ForegroundApp {
                                                ip,
                                                app,
                                            });
                                        }
                                        continue;
                                    }
                                    SUB_ID_POWER if msg_type == "response" => {
                                        if let Some((mode, raw_state)) =
                                            parse_webos_power_state(&payload)
                                        {
                                            telemetry.write().await.power_mode = Some(mode.clone());
                                            let _ = push_tx.send(WebOsPushEvent::PowerState {
                                                ip,
                                                power_mode: mode,
                                                raw_state,
                                            });
                                        }
                                        continue;
                                    }
                                    SUB_ID_CHANNEL if msg_type == "response" => {
                                        let ch = parse_webos_single_channel(&payload);
                                        telemetry.write().await.current_channel = ch.clone();
                                        let _ = push_tx.send(WebOsPushEvent::CurrentChannel {
                                            ip,
                                            channel: ch,
                                        });
                                        continue;
                                    }
                                    _ => {}
                                }

                                // 3. Correlate one-shot request/response by `id`
                                if !msg_id.is_empty() {
                                    if let Some(reply_tx) = pending.remove(msg_id) {
                                        if msg_type == "error" {
                                            let err_str = val
                                                .get("error")
                                                .and_then(Value::as_str)
                                                .unwrap_or("SSAP error");
                                            let lower = err_str.to_ascii_lowercase();
                                            let inc = if lower.contains("401")
                                                || lower.contains("insufficient permissions")
                                                || lower.contains("not registered")
                                            {
                                                DiagnosticIncident::webos_pairing_required(err_str)
                                            } else if lower.contains("pin") {
                                                DiagnosticIncident::webos_pin_invalid(err_str)
                                            } else {
                                                DiagnosticIncident::webos_ws_disconnected(
                                                    msg_id,
                                                    err_str,
                                                )
                                            };
                                            let _ = reply_tx.send(Err(inc.into()));
                                        } else {
                                            let _ = reply_tx.send(Ok(payload));
                                        }
                                    }
                                }
                            }
                            Message::Pong(_) => {
                                if let Some((started, reply_tx)) = pending_ping.take() {
                                    let rtt = started.elapsed().as_millis() as u64;
                                    telemetry.write().await.last_rtt_ms = Some(rtt);
                                    let _ = reply_tx.send(Ok(rtt));
                                }
                            }
                            Message::Ping(data) => {
                                let _ = sink.send(Message::Pong(data)).await;
                            }
                            Message::Close(frame) => {
                                let detail = match frame {
                                    Some(cf) if !cf.reason.is_empty() => format!(
                                        "TV sent WebSocket Close frame ({}: {})",
                                        cf.code, cf.reason
                                    ),
                                    Some(cf) => {
                                        format!("TV sent WebSocket Close frame ({})", cf.code)
                                    }
                                    None => "TV sent WebSocket Close frame".to_string(),
                                };
                                break detail;
                            }
                            Message::Binary(_) | Message::Frame(_) => {}
                        }
                    }
                }
            };

            alive.store(false, Ordering::Release);
            {
                let mut t = telemetry.write().await;
                t.connected = false;
            }
            if matches!(*reg_tx.borrow(), RegisterState::Pending | RegisterState::PromptingOnTv) {
                let _ = reg_tx.send(RegisterState::Rejected(
                    DiagnosticIncident::webos_ws_disconnected(
                        &format!("{ip}:{port}"),
                        disconnect_reason.clone(),
                    ),
                ));
            }
            if let Some((_, ping_tx)) = pending_ping.take() {
                let _ = ping_tx.send(Err(DiagnosticIncident::webos_ws_disconnected(
                    &format!("{ip}:{port}"),
                    disconnect_reason.clone(),
                )
                .into()));
            }
            for (_, tx) in pending.drain() {
                let _ = tx.send(Err(DiagnosticIncident::webos_ws_disconnected(
                    &format!("{ip}:{port}"),
                    disconnect_reason.clone(),
                )
                .into()));
            }
            let _ = push_tx.send(WebOsPushEvent::Disconnected {
                ip,
                reason: disconnect_reason,
            });
        });

        handle
    }

    fn next_id(&self, prefix: &str) -> String {
        let n = self.next_req_id.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}_{n}")
    }

    async fn send_register(
        &self,
        pairing_type: LgWebOsPairingType,
        client_key: Option<&str>,
    ) -> Result<(), AppError> {
        let req_id = self.next_id("reg");
        let frame = build_register_frame(&req_id, pairing_type, client_key);
        self.cmd_tx
            .send(ActorCommand::SendFrame {
                id: Some(req_id),
                frame,
                reply: None,
            })
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::webos_ws_disconnected(
                    &format!("{}:{}", self.ip, self.port),
                    "No se pudo enviar trama register SSAP.",
                ))
            })
    }

    async fn wait_for_registered(&self, timeout: Duration) -> Result<String, AppError> {
        let mut rx = self.reg_rx.clone();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            {
                let state = rx.borrow().clone();
                match state {
                    RegisterState::Registered(key) => {
                        *self.client_key.write().await = Some(key.clone());
                        return Ok(key);
                    }
                    RegisterState::Rejected(inc) => return Err(inc.into()),
                    RegisterState::Pending | RegisterState::PromptingOnTv => {}
                }
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(DiagnosticIncident::webos_pairing_rejected(
                    "Tiempo agotado esperando confirmación en pantalla de la TV LG.",
                )
                .into());
            }
            let rem = deadline.saturating_duration_since(now);
            match tokio::time::timeout(rem, rx.changed()).await {
                Ok(Ok(())) => continue,
                _ => {
                    return Err(DiagnosticIncident::webos_pairing_rejected(
                        "Tiempo agotado esperando autorización en la TV LG.",
                    )
                    .into());
                }
            }
        }
    }

    async fn wait_for_pin_prompt_or_registered(
        &self,
        timeout: Duration,
    ) -> Result<Option<String>, AppError> {
        let mut rx = self.reg_rx.clone();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            {
                let state = rx.borrow().clone();
                match state {
                    RegisterState::PromptingOnTv => return Ok(None),
                    RegisterState::Registered(key) => {
                        *self.client_key.write().await = Some(key.clone());
                        return Ok(Some(key));
                    }
                    RegisterState::Rejected(inc) => return Err(inc.into()),
                    RegisterState::Pending => {}
                }
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(DiagnosticIncident::webos_tls_handshake_failed(
                    &format!("{}:{}", self.ip, self.port),
                    "La TV LG no mostró el diálogo de PIN a tiempo.",
                )
                .into());
            }
            let rem = deadline.saturating_duration_since(now);
            match tokio::time::timeout(rem, rx.changed()).await {
                Ok(Ok(())) => continue,
                _ => {
                    return Err(DiagnosticIncident::webos_tls_handshake_failed(
                        &format!("{}:{}", self.ip, self.port),
                        "Sin respuesta al solicitar PIN de 8 dígitos en la TV LG.",
                    )
                    .into());
                }
            }
        }
    }

    async fn start_push_subscriptions(&self) {
        if self.subscriptions_started.swap(true, Ordering::AcqRel) {
            return;
        }
        let subs = [
            (SUB_ID_VOLUME, "ssap://audio/getVolume"),
            (
                SUB_ID_APP,
                "ssap://com.webos.applicationManager/getForegroundAppInfo",
            ),
            (
                SUB_ID_POWER,
                "ssap://com.webos.service.tvpower/power/getPowerState",
            ),
            (SUB_ID_CHANNEL, "ssap://tv/getCurrentChannel"),
        ];
        for (sub_id, uri) in subs {
            let frame = json!({
                "id": sub_id,
                "type": "subscribe",
                "uri": uri,
            });
            let _ = self
                .cmd_tx
                .send(ActorCommand::SendFrame {
                    id: None,
                    frame,
                    reply: None,
                })
                .await;
        }
    }

    async fn request(
        &self,
        uri: &str,
        payload: Option<Value>,
        timeout_ms: u64,
    ) -> Result<Value, AppError> {
        let req_id = self.next_id("req");
        let mut frame = json!({
            "id": req_id,
            "type": "request",
            "uri": uri,
        });
        if let Some(p) = payload {
            frame["payload"] = p;
        }
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(ActorCommand::SendFrame {
                id: Some(req_id),
                frame,
                reply: Some(tx),
            })
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::webos_ws_disconnected(
                    uri,
                    "Sesión WebSocket SSAP cerrada antes de enviar comando.",
                ))
            })?;

        let started = Instant::now();
        match tokio::time::timeout(Duration::from_millis(timeout_ms), rx).await {
            Ok(Ok(res)) => {
                if res.is_ok() {
                    let rtt = started.elapsed().as_millis() as u64;
                    self.telemetry.write().await.last_rtt_ms = Some(rtt);
                }
                res
            }
            Ok(Err(_)) => Err(DiagnosticIncident::webos_ws_disconnected(
                uri,
                "El canal de respuesta SSAP se cerró prematuramente.",
            )
            .into()),
            Err(_) => Err(DiagnosticIncident::webos_ws_disconnected(
                uri,
                format!("Timeout ({timeout_ms} ms) esperando respuesta SSAP en {uri}."),
            )
            .into()),
        }
    }

    async fn ping(&self) -> Result<u64, AppError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(ActorCommand::Ping { reply: tx })
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::webos_ws_disconnected(
                    &format!("{}:{}", self.ip, self.port),
                    "Sesión SSAP cerrada al intentar Ping.",
                ))
            })?;
        match tokio::time::timeout(Duration::from_millis(2500), rx).await {
            Ok(Ok(res)) => res,
            _ => {
                // Fallback on TVs that ignore WS control Ping frames: lightweight SSAP system info ping
                let started = Instant::now();
                let _ = self
                    .request("ssap://system/getSystemInfo", None, 2500)
                    .await?;
                let rtt = started.elapsed().as_millis() as u64;
                self.telemetry.write().await.last_rtt_ms = Some(rtt);
                Ok(rtt)
            }
        }
    }

    async fn ensure_pointer_socket(&self) -> Result<(), AppError> {
        {
            let guard = self.pointer.lock().await;
            if let Some(existing) = guard.as_ref() {
                if existing.is_alive() {
                    return Ok(());
                }
            }
        }

        let resp = self
            .request(
                "ssap://com.webos.service.networkinput/getPointerInputSocket",
                None,
                SSAP_REQUEST_TIMEOUT_MS,
            )
            .await?;
        let socket_path = resp
            .get("socketPath")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::from(DiagnosticIncident::webos_ws_disconnected(
                    "getPointerInputSocket",
                    "La TV LG no devolvió socketPath para el puntero Magic Remote.",
                ))
            })?;

        let parsed = url::Url::parse(socket_path).map_err(|e| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                "getPointerInputSocket",
                format!("URL socketPath inválida '{socket_path}': {e}"),
            ))
        })?;

        let is_wss = parsed.scheme().eq_ignore_ascii_case("wss");
        let port = parsed
            .port()
            .unwrap_or(if is_wss { WEBOS_WSS_PORT } else { WEBOS_WS_PORT });

        // Anti-SSRF guard: strictly verify target host is RFC-1918 (allowing test override only in unit tests).
        let connect_addr = if let Some(test_addr) = self.endpoint_override {
            SocketAddr::new(test_addr.ip(), port)
        } else {
            let host_v4 = match parsed.host() {
                Some(url::Host::Ipv4(v4)) => PrivateIpv4::new(v4)?,
                _ => self.ip,
            };
            SocketAddr::V4(SocketAddrV4::new(host_v4.inner(), port))
        };

        let tcp = tokio::time::timeout(
            Duration::from_millis(TCP_CONNECT_TIMEOUT_MS),
            TcpStream::connect(connect_addr),
        )
        .await
        .map_err(|_| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                "netinput.pointer.sock",
                "Timeout TCP abriendo socket secundario de puntero.",
            ))
        })?
        .map_err(|e| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                "netinput.pointer.sock",
                e.to_string(),
            ))
        })?;
        let _ = tcp.set_nodelay(true);

        let connector = if is_wss {
            build_lan_ws_connector(self.ip)?
        } else {
            Connector::Plain
        };

        let (ws_stream, _) = tokio::time::timeout(
            Duration::from_millis(WS_HANDSHAKE_TIMEOUT_MS),
            tokio_tungstenite::client_async_tls_with_config(
                socket_path,
                tcp,
                None,
                Some(connector),
            ),
        )
        .await
        .map_err(|_| {
            AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                "netinput.pointer.sock",
                "Timeout en handshake WebSocket del socket de puntero.",
            ))
        })?
        .map_err(|e| {
            AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                "netinput.pointer.sock",
                e.to_string(),
            ))
        })?;

        let (mut p_sink, mut p_stream) = ws_stream.split();
        let (tx, mut rx) = mpsc::channel::<String>(128);
        let ptr_alive = Arc::new(AtomicBool::new(true));
        let ptr_alive_task = ptr_alive.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    frame_opt = rx.recv() => {
                        let Some(frame) = frame_opt else {
                            let _ = p_sink.close().await;
                            break;
                        };
                        if p_sink.send(Message::text(frame)).await.is_err() {
                            break;
                        }
                    }
                    incoming = p_stream.next() => {
                        match incoming {
                            Some(Ok(Message::Ping(d))) => {
                                let _ = p_sink.send(Message::Pong(d)).await;
                            }
                            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                            _ => {}
                        }
                    }
                }
            }
            ptr_alive_task.store(false, Ordering::Release);
        });

        let mut guard = self.pointer.lock().await;
        *guard = Some(PointerSocketHandle {
            tx,
            alive: ptr_alive,
        });
        Ok(())
    }

    async fn send_pointer_frame(&self, frame: String) -> Result<(), AppError> {
        self.ensure_pointer_socket().await?;
        let send_res = {
            let guard = self.pointer.lock().await;
            match guard.as_ref() {
                Some(ptr) => ptr.send_raw(frame.clone()).await,
                None => Err(DiagnosticIncident::webos_ws_disconnected(
                    "netinput.pointer.sock",
                    "Puntero no inicializado.",
                )
                .into()),
            }
        };
        if send_res.is_err() {
            // Reconnect once if the secondary pointer socket timed out on the TV side
            *self.pointer.lock().await = None;
            self.ensure_pointer_socket().await?;
            let guard = self.pointer.lock().await;
            if let Some(ptr) = guard.as_ref() {
                return ptr.send_raw(frame).await;
            }
        }
        send_res
    }

    async fn close_pointer(&self) {
        *self.pointer.lock().await = None;
    }

    async fn shutdown(&self) {
        self.close_pointer().await;
        let _ = self.cmd_tx.send(ActorCommand::Shutdown).await;
        self.alive.store(false, Ordering::Release);
    }
}

/// Pure-Rust LG webOS SSAP WebSocket & Magic Remote Pointer gateway (`wss://<ip>:3001`, fallback `ws://<ip>:3000`).
pub struct LgWebOsSsapAdapter {
    active_sessions: RwLock<HashMap<PrivateIpv4, Arc<SessionHandle>>>,
    pending_pin_sessions: Mutex<HashMap<PrivateIpv4, (Arc<SessionHandle>, Instant)>>,
    connect_locks: Mutex<HashMap<PrivateIpv4, Arc<Mutex<()>>>>,
    push_tx: broadcast::Sender<WebOsPushEvent>,
    plain_http: Client,
    lan_tls_http: Client,
    /// Used exclusively by deterministic in-process unit tests to map a `PrivateIpv4` to a local mock listener.
    endpoint_overrides: RwLock<HashMap<PrivateIpv4, (SocketAddr, bool)>>,
}

impl LgWebOsSsapAdapter {
    pub fn new() -> Result<Self, AppError> {
        let plain_http = Client::builder()
            .http1_only()
            .pool_max_idle_per_host(2)
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(4))
            .build()
            .map_err(|e| {
                AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                    "webos_plain_http_init",
                    e.to_string(),
                ))
            })?;

        let lan_tls_http = Client::builder()
            .http1_only()
            .pool_max_idle_per_host(4)
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .build()
            .map_err(|e| {
                AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                    "webos_tls_http_init",
                    e.to_string(),
                ))
            })?;

        let (push_tx, _) = broadcast::channel(128);

        Ok(Self {
            active_sessions: RwLock::new(HashMap::new()),
            pending_pin_sessions: Mutex::new(HashMap::new()),
            connect_locks: Mutex::new(HashMap::new()),
            push_tx,
            plain_http,
            lan_tls_http,
            endpoint_overrides: RwLock::new(HashMap::new()),
        })
    }

    #[cfg(test)]
    pub async fn set_test_endpoint_override(
        &self,
        ip: PrivateIpv4,
        addr: SocketAddr,
        use_ssl: bool,
    ) {
        self.endpoint_overrides
            .write()
            .await
            .insert(ip, (addr, use_ssl));
    }

    async fn ip_connect_mutex(&self, ip: PrivateIpv4) -> Arc<Mutex<()>> {
        let mut map = self.connect_locks.lock().await;
        map.entry(ip)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// Opens a raw WebSocket to `wss://<ip>:3001` first, falling back to `ws://<ip>:3000` ONLY if `:3001` TCP connect fails.
    async fn open_raw_session(
        &self,
        ip: PrivateIpv4,
        preferred: Option<(u16, bool)>,
    ) -> Result<Arc<SessionHandle>, AppError> {
        if let Some((override_addr, use_ssl)) =
            self.endpoint_overrides.read().await.get(&ip).copied()
        {
            let tcp = TcpStream::connect(override_addr).await.map_err(|e| {
                AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                    &override_addr.to_string(),
                    e.to_string(),
                ))
            })?;
            let _ = tcp.set_nodelay(true);
            let scheme = if use_ssl { "wss" } else { "ws" };
            let url = format!("{scheme}://{ip}:{}", override_addr.port());
            let connector = if use_ssl {
                build_lan_ws_connector(ip)?
            } else {
                Connector::Plain
            };
            let (ws_stream, _) = tokio_tungstenite::client_async_tls_with_config(
                &url,
                tcp,
                None,
                Some(connector),
            )
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::webos_tls_handshake_failed(
                    &url,
                    e.to_string(),
                ))
            })?;
            return Ok(SessionHandle::spawn(
                ip,
                override_addr.port(),
                use_ssl,
                ws_stream,
                self.push_tx.clone(),
                Some(override_addr),
            ));
        }

        // Candidate cascade: ALWAYS prefer WSS :3001 first (self-healing against stale :3000 configs
        // on modern LG webOS 2022-2026 where :3000 accepts TCP and immediately resets with os error 10054).
        // Only fall back to plaintext :3000 if TCP :3001 is closed/refused (pre-2018 webOS 1-3 TVs).
        let _ = preferred;
        let candidates: [(u16, bool); 2] = [(WEBOS_WSS_PORT, true), (WEBOS_WS_PORT, false)];

        let mut last_tcp_err = String::new();
        for (idx, (port, use_ssl)) in candidates.into_iter().enumerate() {
            let addr = SocketAddr::V4(SocketAddrV4::new(ip.inner(), port));
            let tcp_res = tokio::time::timeout(
                Duration::from_millis(TCP_CONNECT_TIMEOUT_MS),
                TcpStream::connect(addr),
            )
            .await;

            let tcp = match tcp_res {
                Ok(Ok(stream)) => stream,
                Ok(Err(e)) => {
                    last_tcp_err = format!("{addr}: {e}");
                    if idx == 0 {
                        continue;
                    }
                    // TCP unreachable/refused means the LG TV is off, in deep standby, or changed IP via DHCP —
                    // NOT a broken TLS handshake or revoked pairing key.
                    return Err(DiagnosticIncident::webos_ws_disconnected(
                        &format!("{ip}:{WEBOS_WSS_PORT}/{WEBOS_WS_PORT}"),
                        format!("{last_tcp_err} (TV apagada/en reposo; no requiere re-vincular)"),
                    )
                    .into());
                }
                Err(_) => {
                    last_tcp_err = format!("Timeout TCP conectando a {addr}");
                    if idx == 0 {
                        continue;
                    }
                    return Err(DiagnosticIncident::webos_ws_disconnected(
                        &format!("{ip}:{WEBOS_WSS_PORT}/{WEBOS_WS_PORT}"),
                        format!("{last_tcp_err} (TV apagada/en reposo; no requiere re-vincular)"),
                    )
                    .into());
                }
            };

            let _ = tcp.set_nodelay(true);
            let scheme = if use_ssl { "wss" } else { "ws" };
            let ws_url = format!("{scheme}://{ip}:{port}");
            let connector = if use_ssl {
                build_lan_ws_connector(ip)?
            } else {
                Connector::Plain
            };

            let ws_res = tokio::time::timeout(
                Duration::from_millis(WS_HANDSHAKE_TIMEOUT_MS),
                tokio_tungstenite::client_async_tls_with_config(
                    &ws_url,
                    tcp,
                    None,
                    Some(connector),
                ),
            )
            .await;

            let (ws_stream, _) = match ws_res {
                Ok(Ok(pair)) => pair,
                Ok(Err(e)) => {
                    // Never downgrade from :3001 WSS to :3000 WS on TLS error, EXCEPT if :3001 returned
                    // a non-TLS plain close/reset; when :3000 fails, always allow upgrading to :3001.
                    if !use_ssl && idx == 0 {
                        last_tcp_err = e.to_string();
                        continue;
                    }
                    return Err(DiagnosticIncident::webos_tls_handshake_failed(
                        &ws_url,
                        e.to_string(),
                    )
                    .into());
                }
                Err(_) => {
                    if !use_ssl && idx == 0 {
                        last_tcp_err = "Timeout durante handshake WebSocket con la TV LG.".to_string();
                        continue;
                    }
                    return Err(DiagnosticIncident::webos_tls_handshake_failed(
                        &ws_url,
                        "Timeout durante handshake WebSocket/TLS con la TV LG.",
                    )
                    .into());
                }
            };

            return Ok(SessionHandle::spawn(
                ip,
                port,
                use_ssl,
                ws_stream,
                self.push_tx.clone(),
                None,
            ));
        }

        Err(DiagnosticIncident::webos_ws_disconnected(
            &format!("{ip}:{WEBOS_WSS_PORT}"),
            last_tcp_err,
        )
        .into())
    }

    /// Queries `getSystemInfo` and `getCurrentSWInfo` best-effort right after pairing to enrich model, OS version, and MAC.
    async fn query_paired_metadata(
        session: &SessionHandle,
    ) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
        let mut friendly_name = None;
        let mut model_name = None;
        let mut sw_version = None;
        let mut mac_from_tv = None;

        if let Ok(sys) = session
            .request("ssap://system/getSystemInfo", None, 2000)
            .await
        {
            model_name = sys
                .get("modelName")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            friendly_name = sys
                .get("deviceName")
                .or_else(|| sys.get("friendlyName"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
        }

        if let Ok(sw) = session
            .request(
                "ssap://com.webos.service.update/getCurrentSWInfo",
                None,
                2000,
            )
            .await
        {
            let major = sw
                .get("major_ver")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let minor = sw
                .get("minor_ver")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            sw_version = match (major, minor) {
                (Some(ma), Some(mi)) => Some(format!("{ma}.{mi}")),
                (Some(ma), None) => Some(ma.to_string()),
                _ => sw
                    .get("product_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string),
            };
            if let Some(dev_id) = sw.get("device_id").and_then(Value::as_str) {
                if let Ok(mac) = MacAddress::parse(dev_id) {
                    mac_from_tv = Some(mac.to_string());
                }
            }
        }

        (friendly_name, model_name, sw_version, mac_from_tv)
    }

    async fn get_or_connect_authenticated(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Arc<SessionHandle>, AppError> {
        let client_key = cfg
            .client_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .ok_or_else(|| {
                AppError::from(DiagnosticIncident::webos_pairing_required(
                    "TV LG sin client_key configurada; requiere vinculación inicial.",
                ))
            })?;

        // Fast path: reuse healthy registered session
        if let Some(existing) = self.active_sessions.read().await.get(&ip).cloned() {
            if existing.is_alive() {
                let same_key = existing
                    .client_key
                    .read()
                    .await
                    .as_deref()
                    .is_some_and(|k| k == client_key);
                if same_key {
                    return Ok(existing);
                }
            }
        }

        // Serialize connection establishment per IP so concurrent slices don't open duplicate sockets
        let lock = self.ip_connect_mutex(ip).await;
        let _guard = lock.lock().await;

        if let Some(existing) = self.active_sessions.read().await.get(&ip).cloned() {
            if existing.is_alive() {
                let same_key = existing
                    .client_key
                    .read()
                    .await
                    .as_deref()
                    .is_some_and(|k| k == client_key);
                if same_key {
                    return Ok(existing);
                }
                existing.shutdown().await;
            }
        }

        let preferred = Some((cfg.port, cfg.use_ssl));
        let session = self.open_raw_session(ip, preferred).await?;
        session
            .send_register(LgWebOsPairingType::Prompt, Some(client_key))
            .await?;

        // In authenticated mode, a valid client-key registers silently in <200ms without TV prompt.
        // If the TV enters PromptingOnTv or Rejected, the key was revoked on the TV -> WEBOS_PAIRING_REQUIRED!
        let mut rx = session.reg_rx.clone();
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(SILENT_REGISTER_TIMEOUT_MS);
        loop {
            let state = rx.borrow().clone();
            match state {
                RegisterState::Registered(new_key) => {
                    let effective = if new_key.is_empty() {
                        client_key.to_string()
                    } else {
                        new_key
                    };
                    *session.client_key.write().await = Some(effective);
                    break;
                }
                RegisterState::PromptingOnTv => {
                    session.shutdown().await;
                    return Err(DiagnosticIncident::webos_pairing_required(
                        "La TV LG solicitó re-autorización en pantalla (client-key revocada o inválida).",
                    )
                    .into());
                }
                RegisterState::Rejected(inc) => {
                    session.shutdown().await;
                    // Preserve transport/standby disconnects (e.g. LG Active Standby `1008 Try Again Later`)
                    // instead of falsely reporting `WEBOS_PAIRING_REQUIRED`.
                    if matches!(
                        inc.code,
                        crate::shared::domain::rca::RootCauseCode::WebOsWsDisconnected
                            | crate::shared::domain::rca::RootCauseCode::WebOsTlsHandshakeFailed
                    ) {
                        return Err(inc.into());
                    }
                    return Err(DiagnosticIncident::webos_pairing_required(inc.evidence).into());
                }
                RegisterState::Pending => {}
            }

            let now = tokio::time::Instant::now();
            if now >= deadline {
                session.shutdown().await;
                return Err(DiagnosticIncident::webos_ws_disconnected(
                    &format!("{ip}:{}", session.port),
                    "Timeout autenticando sesión SSAP con client-key.",
                )
                .into());
            }
            let rem = deadline.saturating_duration_since(now);
            if tokio::time::timeout(rem, rx.changed()).await.is_err() {
                session.shutdown().await;
                return Err(DiagnosticIncident::webos_ws_disconnected(
                    &format!("{ip}:{}", session.port),
                    "Sin respuesta de registro SSAP.",
                )
                .into());
            }
        }

        session.start_push_subscriptions().await;
        let port = session.port;
        let use_ssl = session.use_ssl;
        self.active_sessions
            .write()
            .await
            .insert(ip, session.clone());
        let _ = self.push_tx.send(WebOsPushEvent::Connected {
            ip,
            port,
            use_ssl,
        });
        Ok(session)
    }
}

#[async_trait]
impl WebOsGateway for LgWebOsSsapAdapter {
    async fn probe_port(&self, ip: PrivateIpv4, timeout_ms: u64) -> Option<(u16, bool)> {
        if let Some((addr, use_ssl)) = self.endpoint_overrides.read().await.get(&ip).copied() {
            return Some((addr.port(), use_ssl));
        }
        let timeout = Duration::from_millis(timeout_ms);
        for (port, use_ssl) in [(WEBOS_WSS_PORT, true), (WEBOS_WS_PORT, false)] {
            let addr = SocketAddr::V4(SocketAddrV4::new(ip.inner(), port));
            if matches!(
                tokio::time::timeout(timeout, TcpStream::connect(addr)).await,
                Ok(Ok(_))
            ) {
                return Some((port, use_ssl));
            }
        }
        None
    }

    async fn start_pairing(
        &self,
        ip: PrivateIpv4,
        pairing_type: LgWebOsPairingType,
        existing_client_key: Option<&str>,
    ) -> Result<WebOsPairingResult, AppError> {
        // Close any previous pending PIN or active session for this IP before starting pairing
        if let Some((old_pin, _)) = self.pending_pin_sessions.lock().await.remove(&ip) {
            old_pin.shutdown().await;
        }
        if let Some(old_active) = self.active_sessions.write().await.remove(&ip) {
            old_active.shutdown().await;
        }

        let session = self.open_raw_session(ip, None).await?;
        let port = session.port;
        let use_ssl = session.use_ssl;

        match pairing_type {
            LgWebOsPairingType::Prompt => {
                session
                    .send_register(LgWebOsPairingType::Prompt, existing_client_key)
                    .await?;
                let key = match session
                    .wait_for_registered(Duration::from_secs(PROMPT_PAIRING_TIMEOUT_SECS))
                    .await
                {
                    Ok(k) => k,
                    Err(e) => {
                        session.shutdown().await;
                        return Err(e);
                    }
                };

                session.start_push_subscriptions().await;
                let (friendly_name, model_name, sw_version, mac_from_tv) =
                    Self::query_paired_metadata(&session).await;

                self.active_sessions
                    .write()
                    .await
                    .insert(ip, session.clone());
                let _ = self.push_tx.send(WebOsPushEvent::Connected {
                    ip,
                    port,
                    use_ssl,
                });

                Ok(WebOsPairingResult {
                    paired: true,
                    awaiting_pin: false,
                    client_key: Some(key),
                    friendly_name,
                    model_name,
                    sw_version,
                    mac_from_tv,
                    port,
                    use_ssl,
                })
            }
            LgWebOsPairingType::Pin => {
                session.send_register(LgWebOsPairingType::Pin, None).await?;
                match session
                    .wait_for_pin_prompt_or_registered(Duration::from_secs(
                        PIN_PROMPT_READY_TIMEOUT_SECS,
                    ))
                    .await
                {
                    Ok(Some(already_key)) => {
                        session.start_push_subscriptions().await;
                        let (friendly_name, model_name, sw_version, mac_from_tv) =
                            Self::query_paired_metadata(&session).await;
                        self.active_sessions
                            .write()
                            .await
                            .insert(ip, session.clone());
                        let _ = self.push_tx.send(WebOsPushEvent::Connected {
                            ip,
                            port,
                            use_ssl,
                        });
                        Ok(WebOsPairingResult {
                            paired: true,
                            awaiting_pin: false,
                            client_key: Some(already_key),
                            friendly_name,
                            model_name,
                            sw_version,
                            mac_from_tv,
                            port,
                            use_ssl,
                        })
                    }
                    Ok(None) => {
                        // Park the open WebSocket session up to 90s for `verify_pin`
                        self.pending_pin_sessions
                            .lock()
                            .await
                            .insert(ip, (session.clone(), Instant::now()));
                        Ok(WebOsPairingResult {
                            paired: false,
                            awaiting_pin: true,
                            client_key: None,
                            friendly_name: None,
                            model_name: None,
                            sw_version: None,
                            mac_from_tv: None,
                            port,
                            use_ssl,
                        })
                    }
                    Err(e) => {
                        session.shutdown().await;
                        Err(e)
                    }
                }
            }
        }
    }

    async fn verify_pin(
        &self,
        ip: PrivateIpv4,
        pin: &str,
    ) -> Result<WebOsPairingResult, AppError> {
        let trimmed = pin.trim();
        if trimmed.len() != 8 || !trimmed.chars().all(|c| c.is_ascii_digit()) {
            return Err(DiagnosticIncident::webos_pin_invalid(
                "El código PIN de LG webOS debe tener exactamente 8 dígitos numéricos.",
            )
            .into());
        }

        let parked = {
            let mut guard = self.pending_pin_sessions.lock().await;
            match guard.get(&ip).cloned() {
                Some((sess, created_at)) => {
                    if !sess.is_alive()
                        || created_at.elapsed() > Duration::from_secs(PIN_SESSION_TTL_SECS)
                    {
                        guard.remove(&ip);
                        sess.shutdown().await;
                        None
                    } else {
                        Some(sess)
                    }
                }
                None => None,
            }
        };

        let Some(session) = parked else {
            return Err(DiagnosticIncident::webos_pin_invalid(
                "La sesión de PIN expiró o no fue iniciada; solicita un nuevo PIN en tu TV LG.",
            )
            .into());
        };

        let pin_resp = session
            .request(
                "ssap://pairing/setPin",
                Some(json!({ "pin": trimmed })),
                SSAP_REQUEST_TIMEOUT_MS,
            )
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::webos_pin_invalid(
                    "La TV LG rechazó el código PIN ingresado.",
                ))
            })?;

        if pin_resp.get("returnValue").and_then(Value::as_bool) == Some(false) {
            return Err(DiagnosticIncident::webos_pin_invalid(
                "Código PIN incorrecto según respuesta de la TV LG.",
            )
            .into());
        }

        let key = session
            .wait_for_registered(Duration::from_secs(8))
            .await
            .map_err(|_| {
                AppError::from(DiagnosticIncident::webos_pin_invalid(
                    "Código PIN inválido o rechazado por la TV LG.",
                ))
            })?;

        self.pending_pin_sessions.lock().await.remove(&ip);
        session.start_push_subscriptions().await;
        let port = session.port;
        let use_ssl = session.use_ssl;
        let (friendly_name, model_name, sw_version, mac_from_tv) =
            Self::query_paired_metadata(&session).await;

        self.active_sessions
            .write()
            .await
            .insert(ip, session.clone());
        let _ = self.push_tx.send(WebOsPushEvent::Connected {
            ip,
            port,
            use_ssl,
        });

        Ok(WebOsPairingResult {
            paired: true,
            awaiting_pin: false,
            client_key: Some(key),
            friendly_name,
            model_name,
            sw_version,
            mac_from_tv,
            port,
            use_ssl,
        })
    }

    fn subscribe_push_events(&self) -> broadcast::Receiver<WebOsPushEvent> {
        self.push_tx.subscribe()
    }

    async fn get_telemetry_snapshot(&self, ip: PrivateIpv4) -> Option<WebOsTelemetrySnapshot> {
        let sess = self.active_sessions.read().await.get(&ip).cloned()?;
        if !sess.is_alive() {
            return None;
        }
        let snap = sess.telemetry.read().await.clone();
        Some(snap)
    }

    async fn ensure_subscribed(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsTelemetrySnapshot, AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        let snap = sess.telemetry.read().await.clone();
        Ok(snap)
    }

    async fn ping_rtt_ms(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<u64, AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        sess.ping().await
    }

    async fn close_pointer_if_idle(&self, ip: PrivateIpv4) {
        if let Some(sess) = self.active_sessions.read().await.get(&ip).cloned() {
            sess.close_pointer().await;
        }
    }

    async fn disconnect(&self, ip: PrivateIpv4) {
        if let Some((pin_sess, _)) = self.pending_pin_sessions.lock().await.remove(&ip) {
            pin_sess.shutdown().await;
        }
        if let Some(sess) = self.active_sessions.write().await.remove(&ip) {
            sess.shutdown().await;
        }
    }

    async fn ssap_request(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        uri: &str,
        payload: Option<Value>,
    ) -> Result<Value, AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        sess.request(uri, payload, SSAP_REQUEST_TIMEOUT_MS).await
    }

    async fn turn_off(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        let _ = self
            .ssap_request(ip, cfg, "ssap://system/turnOff", None)
            .await?;
        Ok(())
    }

    async fn turn_off_screen(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        let _ = self
            .ssap_request(
                ip,
                cfg,
                "ssap://com.webos.service.tvpower/power/turnOffScreen",
                Some(json!({ "standbyMode": "active" })),
            )
            .await?;
        Ok(())
    }

    async fn turn_on_screen(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        let _ = self
            .ssap_request(
                ip,
                cfg,
                "ssap://com.webos.service.tvpower/power/turnOnScreen",
                Some(json!({ "standbyMode": "active" })),
            )
            .await?;
        Ok(())
    }

    async fn get_volume(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsVolumeSnapshot, AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        if let Some(cached) = sess.telemetry.read().await.volume.clone() {
            return Ok(cached);
        }
        let payload = sess
            .request("ssap://audio/getVolume", None, SSAP_REQUEST_TIMEOUT_MS)
            .await?;
        let snap = parse_webos_volume(&payload).unwrap_or(WebOsVolumeSnapshot {
            volume: 0,
            muted: false,
            sound_output: None,
        });
        sess.telemetry.write().await.volume = Some(snap.clone());
        Ok(snap)
    }

    async fn set_volume(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        volume: u8,
    ) -> Result<(), AppError> {
        let clamped = volume.min(100);
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        let _ = sess
            .request(
                "ssap://audio/setVolume",
                Some(json!({ "volume": clamped })),
                SSAP_REQUEST_TIMEOUT_MS,
            )
            .await?;
        if let Some(v) = sess.telemetry.write().await.volume.as_mut() {
            v.volume = clamped;
        }
        Ok(())
    }

    async fn volume_up(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        let _ = self
            .ssap_request(ip, cfg, "ssap://audio/volumeUp", None)
            .await?;
        Ok(())
    }

    async fn volume_down(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        let _ = self
            .ssap_request(ip, cfg, "ssap://audio/volumeDown", None)
            .await?;
        Ok(())
    }

    async fn set_mute(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        mute: bool,
    ) -> Result<(), AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        let _ = sess
            .request(
                "ssap://audio/setMute",
                Some(json!({ "mute": mute })),
                SSAP_REQUEST_TIMEOUT_MS,
            )
            .await?;
        if let Some(v) = sess.telemetry.write().await.volume.as_mut() {
            v.muted = mute;
        }
        Ok(())
    }

    async fn send_button(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        button: &str,
    ) -> Result<(), AppError> {
        let event = WebOsPointerEvent::button(button);
        self.send_pointer(ip, cfg, event).await
    }

    async fn send_pointer(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        event: WebOsPointerEvent,
    ) -> Result<(), AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        let frame = format_pointer_frame(&event);
        sess.send_pointer_frame(frame).await
    }

    async fn media_command(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        cmd: &str,
    ) -> Result<(), AppError> {
        let uri = format!("ssap://media.controls/{}", cmd.trim());
        let _ = self.ssap_request(ip, cfg, &uri, None).await?;
        Ok(())
    }

    async fn insert_text(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        text: &str,
        replace: bool,
    ) -> Result<(), AppError> {
        let payload = json!({
            "text": text,
            "replace": i32::from(replace),
        });
        let _ = self
            .ssap_request(
                ip,
                cfg,
                "ssap://com.webos.service.ime/insertText",
                Some(payload),
            )
            .await?;
        Ok(())
    }

    async fn delete_characters(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        count: u32,
    ) -> Result<(), AppError> {
        let _ = self
            .ssap_request(
                ip,
                cfg,
                "ssap://com.webos.service.ime/deleteCharacters",
                Some(json!({ "count": count.max(1) })),
            )
            .await?;
        Ok(())
    }

    async fn send_enter_key(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        let _ = self
            .ssap_request(ip, cfg, "ssap://com.webos.service.ime/sendEnterKey", None)
            .await?;
        Ok(())
    }

    async fn get_foreground_app(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsForegroundApp, AppError> {
        let sess = self.get_or_connect_authenticated(ip, cfg).await?;
        if let Some(cached) = sess.telemetry.read().await.foreground_app.clone() {
            return Ok(cached);
        }
        let payload = sess
            .request(
                "ssap://com.webos.applicationManager/getForegroundAppInfo",
                None,
                SSAP_REQUEST_TIMEOUT_MS,
            )
            .await?;
        let app = parse_webos_foreground_app(&payload).unwrap_or(WebOsForegroundApp {
            app_id: "com.webos.app.home".to_string(),
            window_id: None,
            process_id: None,
        });
        sess.telemetry.write().await.foreground_app = Some(app.clone());
        Ok(app)
    }

    async fn get_external_inputs(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsExternalInput>, AppError> {
        let payload = self
            .ssap_request(ip, cfg, "ssap://tv/getExternalInputList", None)
            .await?;
        Ok(parse_webos_external_inputs(&payload))
    }

    async fn list_launch_points(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsLaunchPoint>, AppError> {
        let payload = self
            .ssap_request(
                ip,
                cfg,
                "ssap://com.webos.applicationManager/listLaunchPoints",
                None,
            )
            .await?;
        Ok(parse_webos_launch_points(&payload))
    }

    async fn switch_input(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        input_id: &str,
    ) -> Result<(), AppError> {
        let _ = self
            .ssap_request(
                ip,
                cfg,
                "ssap://tv/switchInput",
                Some(json!({ "inputId": input_id })),
            )
            .await?;
        Ok(())
    }

    async fn launch_app(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        app_id: &str,
        params: Option<Value>,
    ) -> Result<(), AppError> {
        let mut payload = json!({ "id": app_id });
        if let Some(p) = params {
            if !p.is_null() {
                payload["params"] = p;
            }
        }
        let _ = self
            .ssap_request(ip, cfg, "ssap://system.launcher/launch", Some(payload))
            .await?;
        Ok(())
    }

    async fn get_channels(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsChannelInfo>, AppError> {
        let payload = self
            .ssap_request(ip, cfg, "ssap://tv/getChannelList", None)
            .await?;
        Ok(parse_webos_channels(&payload))
    }

    async fn open_channel(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        channel_number: &str,
    ) -> Result<(), AppError> {
        let _ = self
            .ssap_request(
                ip,
                cfg,
                "ssap://tv/openChannel",
                Some(json!({ "channelNumber": channel_number })),
            )
            .await?;
        Ok(())
    }

    async fn download_icon(
        &self,
        ip: PrivateIpv4,
        cfg: Option<&LgWebOsConfig>,
        icon_uri: &str,
    ) -> Result<IconAsset, AppError> {
        let use_ssl = cfg.map(|c| c.use_ssl).unwrap_or(true);
        let port = cfg
            .map(|c| c.port)
            .unwrap_or(if use_ssl { WEBOS_WSS_PORT } else { WEBOS_WS_PORT });
        let default_scheme = if use_ssl { "https" } else { "http" };

        let resolved_url = if icon_uri.starts_with('/') {
            format!("{default_scheme}://{ip}:{port}{icon_uri}")
        } else {
            let parsed = url::Url::parse(icon_uri).map_err(|e| {
                AppError::from(DiagnosticIncident::webos_ws_disconnected(
                    icon_uri,
                    format!("URI de icono LG webOS inválida: {e}"),
                ))
            })?;
            match parsed.host() {
                Some(url::Host::Ipv4(v4)) => {
                    // Strictly enforce RFC-1918 private LAN target before downloading
                    PrivateIpv4::new(v4)?;
                }
                Some(url::Host::Ipv6(_)) => {
                    return Err(DiagnosticIncident::rfc1918_security_reject(icon_uri).into());
                }
                Some(url::Host::Domain(_)) | None => {}
            }
            icon_uri.to_string()
        };

        let parsed = url::Url::parse(&resolved_url).map_err(|e| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                &resolved_url,
                e.to_string(),
            ))
        })?;
        let is_private_https = parsed.scheme().eq_ignore_ascii_case("https")
            && matches!(parsed.host(), Some(url::Host::Ipv4(v4)) if PrivateIpv4::new(v4).is_ok());

        let client = if is_private_https {
            &self.lan_tls_http
        } else {
            &self.plain_http
        };

        let resp = client.get(&resolved_url).send().await.map_err(|e| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                &resolved_url,
                e.to_string(),
            ))
        })?;

        if !resp.status().is_success() {
            return Err(DiagnosticIncident::webos_ws_disconnected(
                &resolved_url,
                format!("HTTP {} descargando icono LG webOS", resp.status().as_u16()),
            )
            .into());
        }

        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(';').next().unwrap_or("image/png").trim().to_string())
            .unwrap_or_else(|| "image/png".to_string());
        let bytes = resp.bytes().await.map_err(|e| {
            AppError::from(DiagnosticIncident::webos_ws_disconnected(
                &resolved_url,
                e.to_string(),
            ))
        })?;

        Ok(IconAsset {
            bytes: bytes.to_vec(),
            content_type,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::rca::RootCauseCode;
    use tokio::net::TcpListener;

    #[test]
    fn register_manifest_is_strictly_signature_less() {
        let frame = build_register_frame("reg_1", LgWebOsPairingType::Prompt, Some("key-123"));
        assert_eq!(frame["type"], "register");
        assert_eq!(frame["payload"]["pairingType"], "PROMPT");
        assert_eq!(frame["payload"]["client-key"], "key-123");
        let manifest = &frame["payload"]["manifest"];
        assert_eq!(manifest["manifestVersion"], 1);
        assert!(manifest["permissions"].as_array().unwrap().len() >= 25);
        // CRITICAL: Never send `signatures` or `signed` (blacklisted on webOS 24/25)
        assert!(manifest.get("signatures").is_none());
        assert!(manifest.get("signed").is_none());

        let pin_frame = build_register_frame("reg_2", LgWebOsPairingType::Pin, None);
        assert_eq!(pin_frame["payload"]["pairingType"], "PIN");
        assert!(pin_frame["payload"].get("client-key").is_none());
    }

    #[test]
    fn pointer_frames_match_webos_netinput_text_protocol() {
        assert_eq!(
            format_pointer_frame(&WebOsPointerEvent::button("up")),
            "type:button\nname:UP\n\n"
        );
        assert_eq!(
            format_pointer_frame(&WebOsPointerEvent::Click),
            "type:click\n\n"
        );
        assert_eq!(
            format_pointer_frame(&WebOsPointerEvent::Move {
                dx: 14.4,
                dy: -6.2,
                down: false
            }),
            "type:move\ndx:14\ndy:-6\ndown:0\n\n"
        );
        assert_eq!(
            format_pointer_frame(&WebOsPointerEvent::Scroll {
                dx: 0.0,
                dy: -240.0
            }),
            "type:scroll\ndx:0\ndy:-127\n\n"
        );
    }

    #[test]
    fn parses_volume_power_inputs_apps_and_channels() {
        let classic_vol = parse_webos_volume(&json!({
            "returnValue": true,
            "volume": 27,
            "muted": true,
            "scenario": "mastervolume_tv_speaker"
        }))
        .unwrap();
        assert_eq!(classic_vol.volume, 27);
        assert!(classic_vol.muted);

        let modern_vol = parse_webos_volume(&json!({
            "returnValue": true,
            "volumeStatus": {
                "volume": 42,
                "muteStatus": false,
                "soundOutput": "external_arc"
            }
        }))
        .unwrap();
        assert_eq!(modern_vol.volume, 42);
        assert!(!modern_vol.muted);
        assert_eq!(modern_vol.sound_output.as_deref(), Some("external_arc"));

        let (pm_on, _) = parse_webos_power_state(&json!({ "state": "Active" })).unwrap();
        assert_eq!(pm_on, PowerMode::PowerOn);
        let (pm_scr, _) = parse_webos_power_state(&json!({ "state": "Screen Off" })).unwrap();
        assert_eq!(pm_scr, PowerMode::Headless);
        let (pm_off, _) = parse_webos_power_state(&json!({ "state": "Active Standby" })).unwrap();
        assert_eq!(pm_off, PowerMode::DisplayOff);

        let inputs = parse_webos_external_inputs(&json!({
            "devices": [
                { "id": "HDMI_1", "label": "PS5", "appId": "com.webos.app.hdmi1", "connected": true }
            ]
        }));
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].app_id, "com.webos.app.hdmi1");
        assert_eq!(inputs[0].label, "PS5");
    }

    #[tokio::test]
    async fn prompt_pairing_push_subscriptions_and_pointer_socket_work_end_to_end() {
        let ssap_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ssap_addr = ssap_listener.local_addr().unwrap();

        let ptr_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ptr_addr = ptr_listener.local_addr().unwrap();

        let (ptr_received_tx, mut ptr_received_rx) = mpsc::channel::<String>(8);

        // Mock secondary pointer WebSocket server
        tokio::spawn(async move {
            let (tcp, _) = ptr_listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            while let Some(Ok(Message::Text(txt))) = ws.next().await {
                let _ = ptr_received_tx.send(txt.to_string()).await;
            }
        });

        // Mock primary SSAP WebSocket server
        tokio::spawn(async move {
            let (tcp, _) = ssap_listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();

            while let Some(Ok(Message::Text(txt))) = ws.next().await {
                let req: Value = serde_json::from_str(txt.as_str()).unwrap();
                let id = req["id"].as_str().unwrap_or("").to_string();
                let rtype = req["type"].as_str().unwrap_or("");
                let uri = req["uri"].as_str().unwrap_or("");

                if rtype == "register" {
                    assert!(req["payload"]["manifest"].get("signatures").is_none());
                    // Simulate PROMPT shown on TV followed by user pressing Accept
                    let prompt = json!({
                        "id": id,
                        "type": "response",
                        "payload": { "pairingType": "PROMPT", "returnValue": true }
                    });
                    ws.send(Message::text(prompt.to_string())).await.unwrap();

                    let reg = json!({
                        "id": id,
                        "type": "registered",
                        "payload": { "client-key": "MOCK_PROMPT_CLIENT_KEY" }
                    });
                    ws.send(Message::text(reg.to_string())).await.unwrap();
                } else if rtype == "subscribe" && uri == "ssap://audio/getVolume" {
                    let push = json!({
                        "id": id,
                        "type": "response",
                        "payload": { "returnValue": true, "volume": 33, "muted": false }
                    });
                    ws.send(Message::text(push.to_string())).await.unwrap();
                } else if rtype == "request" {
                    let resp_payload = match uri {
                        "ssap://system/getSystemInfo" => {
                            json!({ "returnValue": true, "modelName": "OLED55C3PSA" })
                        }
                        "ssap://com.webos.service.update/getCurrentSWInfo" => {
                            json!({
                                "returnValue": true,
                                "major_ver": "03.30",
                                "minor_ver": "70",
                                "device_id": "aa:bb:cc:11:22:33"
                            })
                        }
                        "ssap://com.webos.service.networkinput/getPointerInputSocket" => {
                            json!({
                                "returnValue": true,
                                "socketPath": format!("ws://192.168.1.150:{}/resources/tok/netinput.pointer.sock", ptr_addr.port())
                            })
                        }
                        _ => json!({ "returnValue": true }),
                    };
                    let resp = json!({
                        "id": id,
                        "type": "response",
                        "payload": resp_payload
                    });
                    ws.send(Message::text(resp.to_string())).await.unwrap();
                }
            }
        });

        let adapter = LgWebOsSsapAdapter::new().unwrap();
        let tv_ip = PrivateIpv4::parse("192.168.1.150").unwrap();
        adapter
            .set_test_endpoint_override(tv_ip, ssap_addr, false)
            .await;

        let mut push_rx = adapter.subscribe_push_events();

        let res = adapter
            .start_pairing(tv_ip, LgWebOsPairingType::Prompt, None)
            .await
            .unwrap();
        assert!(res.paired);
        assert!(!res.awaiting_pin);
        assert_eq!(res.client_key.as_deref(), Some("MOCK_PROMPT_CLIENT_KEY"));
        assert_eq!(res.model_name.as_deref(), Some("OLED55C3PSA"));
        assert_eq!(res.sw_version.as_deref(), Some("03.30.70"));
        assert_eq!(res.mac_from_tv.as_deref(), Some("aa:bb:cc:11:22:33"));

        // Verify push volume arrived
        let mut got_vol = false;
        for _ in 0..4 {
            if let Ok(Ok(WebOsPushEvent::Volume { snapshot, .. })) =
                tokio::time::timeout(Duration::from_secs(1), push_rx.recv()).await
            {
                assert_eq!(snapshot.volume, 33);
                got_vol = true;
                break;
            }
        }
        assert!(got_vol, "expected push volume event");

        // Send button + pointer move over secondary pointer socket
        let cfg = LgWebOsConfig {
            client_key: res.client_key.clone(),
            port: ssap_addr.port(),
            use_ssl: false,
            ..Default::default()
        };
        adapter.send_button(tv_ip, &cfg, "UP").await.unwrap();
        adapter
            .send_pointer(
                tv_ip,
                &cfg,
                WebOsPointerEvent::Move {
                    dx: 8.0,
                    dy: -3.0,
                    down: false,
                },
            )
            .await
            .unwrap();

        let f1 = tokio::time::timeout(Duration::from_secs(1), ptr_received_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let f2 = tokio::time::timeout(Duration::from_secs(1), ptr_received_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(f1, "type:button\nname:UP\n\n");
        assert_eq!(f2, "type:move\ndx:8\ndy:-3\ndown:0\n\n");
    }

    #[tokio::test]
    async fn pin_pairing_parks_same_websocket_and_verifies_8_digit_pin() {
        let ssap_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ssap_addr = ssap_listener.local_addr().unwrap();

        tokio::spawn(async move {
            // Accept ONLY ONE connection to prove `setPin` runs on the exact same parked WebSocket!
            let (tcp, _) = ssap_listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let mut reg_id = String::new();

            while let Some(Ok(Message::Text(txt))) = ws.next().await {
                let req: Value = serde_json::from_str(txt.as_str()).unwrap();
                let id = req["id"].as_str().unwrap_or("").to_string();
                let rtype = req["type"].as_str().unwrap_or("");
                let uri = req["uri"].as_str().unwrap_or("");

                if rtype == "register" {
                    assert_eq!(req["payload"]["pairingType"], "PIN");
                    reg_id = id.clone();
                    let prompt = json!({
                        "id": id,
                        "type": "response",
                        "payload": { "pairingType": "PIN", "returnValue": true }
                    });
                    ws.send(Message::text(prompt.to_string())).await.unwrap();
                } else if rtype == "request" && uri == "ssap://pairing/setPin" {
                    let pin = req["payload"]["pin"].as_str().unwrap_or("");
                    if pin == "87654321" {
                        let ok_resp = json!({
                            "id": id,
                            "type": "response",
                            "payload": { "returnValue": true }
                        });
                        ws.send(Message::text(ok_resp.to_string())).await.unwrap();

                        let reg = json!({
                            "id": reg_id,
                            "type": "registered",
                            "payload": { "client-key": "MOCK_PIN_CLIENT_KEY_88" }
                        });
                        ws.send(Message::text(reg.to_string())).await.unwrap();
                    } else {
                        let err_resp = json!({
                            "id": id,
                            "type": "error",
                            "error": "401 invalid pin"
                        });
                        ws.send(Message::text(err_resp.to_string())).await.unwrap();
                    }
                } else if rtype == "request" {
                    let resp = json!({
                        "id": id,
                        "type": "response",
                        "payload": { "returnValue": true }
                    });
                    ws.send(Message::text(resp.to_string())).await.unwrap();
                }
            }
        });

        let adapter = LgWebOsSsapAdapter::new().unwrap();
        let tv_ip = PrivateIpv4::parse("192.168.1.151").unwrap();
        adapter
            .set_test_endpoint_override(tv_ip, ssap_addr, false)
            .await;

        let step1 = adapter
            .start_pairing(tv_ip, LgWebOsPairingType::Pin, None)
            .await
            .unwrap();
        assert!(!step1.paired);
        assert!(step1.awaiting_pin);

        // Non-8-digit PIN is rejected immediately with WEBOS_PIN_INVALID
        let bad_len = adapter.verify_pin(tv_ip, "1234").await.unwrap_err();
        assert_eq!(bad_len.incident().code, RootCauseCode::WebOsPinInvalid);

        // Valid 8-digit PIN completes registration on the same open WebSocket
        let step2 = adapter.verify_pin(tv_ip, "87654321").await.unwrap();
        assert!(step2.paired);
        assert_eq!(step2.client_key.as_deref(), Some("MOCK_PIN_CLIENT_KEY_88"));
    }
}
