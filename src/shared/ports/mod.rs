use std::net::Ipv4Addr;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::{ActiveApp, AppInfo, TvChannel};
use crate::shared::domain::macros::MacroDefinition;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{
    DeviceInfo, LgWebOsConfig, LgWebOsPairingType, MacAddress, PersistedDevice,
    PersistedDevicesFile, PowerMode, PrivateIpv4,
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

/// LG webOS TV descriptor discovered via SSDP (`urn:lge-com:service:webos-second-screen:1`, DIAL, or UPnP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsDiscoveryDesc {
    pub ip: PrivateIpv4,
    pub location_url: Option<String>,
    pub friendly_name: Option<String>,
    pub manufacturer: Option<String>,
    pub model_name: Option<String>,
    pub model_number: Option<String>,
    pub udn: Option<String>,
    pub wakeup_mac: Option<String>,
}

impl WebOsDiscoveryDesc {
    pub fn is_lg_webos(&self) -> bool {
        let mfg_lg = self.manufacturer.as_deref().is_some_and(|m| {
            let lower = m.to_ascii_lowercase();
            lower.contains("lg electronics") || lower == "lg" || lower.starts_with("lg ")
        });
        let name_lg = self.friendly_name.as_deref().is_some_and(|n| {
            let lower = n.to_ascii_lowercase();
            lower.contains("webos") || lower.contains("[lg]") || lower.starts_with("lg ")
        });
        let loc_lg = self.location_url.as_deref().is_some_and(|l| {
            l.contains(":1708") || l.to_ascii_lowercase().contains("webos")
        });
        mfg_lg || name_lg || loc_lg
    }
}

/// Pairing handshake outcome returned by `WebOsGateway::start_pairing` and `verify_pin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsPairingResult {
    pub paired: bool,
    pub awaiting_pin: bool,
    pub client_key: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub sw_version: Option<String>,
    pub mac_from_tv: Option<String>,
    pub port: u16,
    pub use_ssl: bool,
}

/// Real-time 0-100% audio state from `ssap://audio/getVolume`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsVolumeSnapshot {
    pub volume: u8,
    pub muted: bool,
    pub sound_output: Option<String>,
}

/// Active foreground app reported by `ssap://com.webos.applicationManager/getForegroundAppInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsForegroundApp {
    pub app_id: String,
    pub window_id: Option<String>,
    pub process_id: Option<String>,
}

/// External input descriptor returned by `ssap://tv/getExternalInputList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsExternalInput {
    /// Short input identifier (e.g. `"HDMI_1"`, `"AV_1"`).
    pub id: String,
    /// User/TV label (e.g. `"HDMI 1"`, `"PS5"`).
    pub label: String,
    /// Canonical webOS appId (e.g. `"com.webos.app.hdmi1"`).
    pub app_id: String,
    /// Optional icon URL served by the LG TV (`https://<ip>:3001/resources/...`).
    pub icon_url: Option<String>,
    pub connected: bool,
}

/// Installed launch point returned by `ssap://com.webos.applicationManager/listLaunchPoints`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsLaunchPoint {
    pub app_id: String,
    pub title: String,
    pub icon_url: Option<String>,
    pub large_icon_url: Option<String>,
    pub system_app: bool,
    pub visible: bool,
}

/// Broadcast TV channel entry from `ssap://tv/getChannelList` or `getCurrentChannel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsChannelInfo {
    pub channel_id: Option<String>,
    pub channel_number: String,
    pub channel_name: String,
    pub channel_type: Option<String>,
}

/// Secondary pointer socket event (`netinput.pointer.sock`) for Magic Remote 60Hz cursor, wheel, and buttons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WebOsPointerEvent {
    Move {
        dx: f32,
        dy: f32,
        #[serde(default)]
        down: bool,
    },
    Click,
    Scroll {
        dx: f32,
        dy: f32,
    },
    Button {
        name: String,
    },
}

impl WebOsPointerEvent {
    pub fn button(name: impl Into<String>) -> Self {
        Self::Button { name: name.into() }
    }
}

/// Push event emitted in real time by `LgWebOsSsapAdapter` active SSAP subscriptions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebOsPushEvent {
    Volume {
        ip: PrivateIpv4,
        snapshot: WebOsVolumeSnapshot,
    },
    ForegroundApp {
        ip: PrivateIpv4,
        app: WebOsForegroundApp,
    },
    PowerState {
        ip: PrivateIpv4,
        power_mode: PowerMode,
        raw_state: String,
    },
    CurrentChannel {
        ip: PrivateIpv4,
        channel: Option<WebOsChannelInfo>,
    },
    Connected {
        ip: PrivateIpv4,
        port: u16,
        use_ssl: bool,
    },
    Disconnected {
        ip: PrivateIpv4,
        reason: String,
    },
}

/// Cached telemetry snapshot maintained by `LgWebOsSsapAdapter` per active TV IP.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebOsTelemetrySnapshot {
    pub connected: bool,
    pub port: u16,
    pub use_ssl: bool,
    pub power_mode: Option<PowerMode>,
    pub foreground_app: Option<WebOsForegroundApp>,
    pub volume: Option<WebOsVolumeSnapshot>,
    pub current_channel: Option<WebOsChannelInfo>,
    pub last_rtt_ms: Option<u64>,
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
pub trait WebOsGateway: Send + Sync {
    /// Probes `:3001` (WSS) then `:3000` (WS), returning `Some((port, use_ssl))` if reachable.
    async fn probe_port(&self, ip: PrivateIpv4, timeout_ms: u64) -> Option<(u16, bool)>;

    /// Quick boolean reachability check on `:3001`/`:3000`.
    #[allow(dead_code)]
    async fn probe_reachable(&self, ip: PrivateIpv4, timeout_ms: u64) -> bool {
        self.probe_port(ip, timeout_ms).await.is_some()
    }

    /// Starts `PROMPT` (waits up to 45s for TV Accept) or `PIN` (displays 8-digit PIN & parks socket 90s) pairing.
    async fn start_pairing(
        &self,
        ip: PrivateIpv4,
        pairing_type: LgWebOsPairingType,
        existing_client_key: Option<&str>,
    ) -> Result<WebOsPairingResult, AppError>;

    /// Completes 8-digit PIN pairing via `ssap://pairing/setPin` on the parked WebSocket session.
    async fn verify_pin(&self, ip: PrivateIpv4, pin: &str)
        -> Result<WebOsPairingResult, AppError>;

    /// Subscribes to real-time push updates (`Volume`, `ForegroundApp`, `PowerState`, `CurrentChannel`).
    fn subscribe_push_events(&self) -> tokio::sync::broadcast::Receiver<WebOsPushEvent>;

    /// Returns the latest cached telemetry snapshot for `ip` without network I/O.
    async fn get_telemetry_snapshot(&self, ip: PrivateIpv4) -> Option<WebOsTelemetrySnapshot>;

    /// Ensures the persistent SSAP WebSocket is connected, authenticated with `cfg.client_key`, and subscribed.
    async fn ensure_subscribed(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsTelemetrySnapshot, AppError>;

    /// Lightweight heartbeat RTT check (`Ping`/`Pong` or `ssap://system/getSystemInfo` fallback).
    async fn ping_rtt_ms(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<u64, AppError>;

    /// Closes the secondary pointer socket (and optionally idle session) for 24/7 zero-wear discipline.
    async fn close_pointer_if_idle(&self, ip: PrivateIpv4);

    /// Disconnects any active SSAP session for `ip` (e.g. after discrete power off or device deletion).
    async fn disconnect(&self, ip: PrivateIpv4);

    /// Raw authenticated SSAP JSON request (`{"id": ..., "type": "request", "uri": ..., "payload": ...}`).
    async fn ssap_request(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        uri: &str,
        payload: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, AppError>;

    /// Discrete power off (`ssap://system/turnOff`).
    async fn turn_off(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError>;

    /// OLED / LED Audio-Only screen off (`ssap://com.webos.service.tvpower/power/turnOffScreen`).
    async fn turn_off_screen(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError>;

    /// Turns panel pixels back on from Audio-Only mode (`ssap://com.webos.service.tvpower/power/turnOnScreen`).
    async fn turn_on_screen(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError>;

    /// Queries or reads current 0-100% volume and mute state (`ssap://audio/getVolume`).
    async fn get_volume(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsVolumeSnapshot, AppError>;

    /// Direct atomic 1-frame volume jump (`ssap://audio/setVolume` `0..=100`).
    async fn set_volume(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        volume: u8,
    ) -> Result<(), AppError>;

    /// Single step volume up (`ssap://audio/volumeUp`).
    async fn volume_up(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError>;

    /// Single step volume down (`ssap://audio/volumeDown`).
    async fn volume_down(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError>;

    /// Sets discrete mute state (`ssap://audio/setMute`).
    async fn set_mute(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        mute: bool,
    ) -> Result<(), AppError>;

    /// Sends a Magic Remote navigation/hardware button over the secondary pointer socket (`type:button\nname:...\n\n`).
    async fn send_button(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        button: &str,
    ) -> Result<(), AppError>;

    /// Sends a 60Hz pointer move, click, wheel scroll, or button frame over `netinput.pointer.sock`.
    async fn send_pointer(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        event: WebOsPointerEvent,
    ) -> Result<(), AppError>;

    /// Sends a media transport command (`"play"`, `"pause"`, `"stop"`, `"rewind"`, `"fastForward"`).
    async fn media_command(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        cmd: &str,
    ) -> Result<(), AppError>;

    /// Injects full Unicode text / mobile voice dictation in 1 frame (`ssap://com.webos.service.ime/insertText`).
    async fn insert_text(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        text: &str,
        replace: bool,
    ) -> Result<(), AppError>;

    /// Deletes `count` characters via `ssap://com.webos.service.ime/deleteCharacters`.
    async fn delete_characters(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        count: u32,
    ) -> Result<(), AppError>;

    /// Submits IME Enter via `ssap://com.webos.service.ime/sendEnterKey`.
    async fn send_enter_key(&self, ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError>;

    /// Queries foreground app (`ssap://com.webos.applicationManager/getForegroundAppInfo`).
    #[allow(dead_code)]
    async fn get_foreground_app(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsForegroundApp, AppError>;

    /// Lists external inputs (`HDMI_1..4`, `AV_1`) via `ssap://tv/getExternalInputList`.
    async fn get_external_inputs(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsExternalInput>, AppError>;

    /// Lists installed apps & icons via `ssap://com.webos.applicationManager/listLaunchPoints`.
    async fn list_launch_points(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsLaunchPoint>, AppError>;

    /// Switches to an external input (`"HDMI_1"`..`"HDMI_4"`) via `ssap://tv/switchInput`.
    async fn switch_input(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        input_id: &str,
    ) -> Result<(), AppError>;

    /// Launches a webOS application with optional deep-link `params` (`ssap://system.launcher/launch`).
    async fn launch_app(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        app_id: &str,
        params: Option<serde_json::Value>,
    ) -> Result<(), AppError>;

    /// Lists tuned ATSC/DVB channels (`ssap://tv/getChannelList`).
    async fn get_channels(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsChannelInfo>, AppError>;

    /// Tunes directly to a channel number (`ssap://tv/openChannel`).
    async fn open_channel(
        &self,
        ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        channel_number: &str,
    ) -> Result<(), AppError>;

    /// Downloads an icon served by the LG TV (`:3001` self-signed HTTPS or `:3000` HTTP on `PrivateIpv4`).
    async fn download_icon(
        &self,
        ip: PrivateIpv4,
        cfg: Option<&LgWebOsConfig>,
        icon_uri: &str,
    ) -> Result<IconAsset, AppError>;
}

/// Default no-op / stub `WebOsGateway` implementation for tests that do not exercise LG webOS directly.
#[allow(dead_code)]
pub struct NoopWebOsGateway {
    push_tx: tokio::sync::broadcast::Sender<WebOsPushEvent>,
}

#[allow(dead_code)]
impl NoopWebOsGateway {
    pub fn new() -> Self {
        let (push_tx, _) = tokio::sync::broadcast::channel(16);
        Self { push_tx }
    }
}

impl Default for NoopWebOsGateway {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl WebOsGateway for NoopWebOsGateway {
    async fn probe_port(&self, _ip: PrivateIpv4, _timeout_ms: u64) -> Option<(u16, bool)> {
        None
    }

    async fn start_pairing(
        &self,
        _ip: PrivateIpv4,
        pairing_type: LgWebOsPairingType,
        _existing_client_key: Option<&str>,
    ) -> Result<WebOsPairingResult, AppError> {
        match pairing_type {
            LgWebOsPairingType::Prompt => Ok(WebOsPairingResult {
                paired: true,
                awaiting_pin: false,
                client_key: Some("NOOP_WEBOS_KEY".to_string()),
                friendly_name: Some("LG webOS TV".to_string()),
                model_name: Some("OLED55C3".to_string()),
                sw_version: Some("webOSTV 23".to_string()),
                mac_from_tv: None,
                port: 3001,
                use_ssl: true,
            }),
            LgWebOsPairingType::Pin => Ok(WebOsPairingResult {
                paired: false,
                awaiting_pin: true,
                client_key: None,
                friendly_name: None,
                model_name: None,
                sw_version: None,
                mac_from_tv: None,
                port: 3001,
                use_ssl: true,
            }),
        }
    }

    async fn verify_pin(
        &self,
        _ip: PrivateIpv4,
        pin: &str,
    ) -> Result<WebOsPairingResult, AppError> {
        let trimmed = pin.trim();
        if trimmed.len() != 8 || !trimmed.chars().all(|c| c.is_ascii_digit()) {
            return Err(DiagnosticIncident::webos_pin_invalid(
                "El PIN de LG webOS debe tener exactamente 8 dígitos numéricos.",
            )
            .into());
        }
        Ok(WebOsPairingResult {
            paired: true,
            awaiting_pin: false,
            client_key: Some("NOOP_WEBOS_PIN_KEY".to_string()),
            friendly_name: Some("LG webOS TV".to_string()),
            model_name: Some("OLED55C3".to_string()),
            sw_version: Some("webOSTV 23".to_string()),
            mac_from_tv: None,
            port: 3001,
            use_ssl: true,
        })
    }

    fn subscribe_push_events(&self) -> tokio::sync::broadcast::Receiver<WebOsPushEvent> {
        self.push_tx.subscribe()
    }

    async fn get_telemetry_snapshot(&self, _ip: PrivateIpv4) -> Option<WebOsTelemetrySnapshot> {
        None
    }

    async fn ensure_subscribed(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsTelemetrySnapshot, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(WebOsTelemetrySnapshot {
            connected: true,
            port: cfg.port,
            use_ssl: cfg.use_ssl,
            power_mode: Some(PowerMode::PowerOn),
            foreground_app: Some(WebOsForegroundApp {
                app_id: "com.webos.app.home".to_string(),
                window_id: None,
                process_id: None,
            }),
            volume: Some(WebOsVolumeSnapshot {
                volume: 15,
                muted: false,
                sound_output: Some("tv_speaker".to_string()),
            }),
            current_channel: None,
            last_rtt_ms: Some(6),
        })
    }

    async fn ping_rtt_ms(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<u64, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(6)
    }

    async fn close_pointer_if_idle(&self, _ip: PrivateIpv4) {}

    async fn disconnect(&self, _ip: PrivateIpv4) {}

    async fn ssap_request(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _uri: &str,
        _payload: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(serde_json::json!({ "returnValue": true }))
    }

    async fn turn_off(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn turn_off_screen(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn turn_on_screen(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn get_volume(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsVolumeSnapshot, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(WebOsVolumeSnapshot {
            volume: 15,
            muted: false,
            sound_output: Some("tv_speaker".to_string()),
        })
    }

    async fn set_volume(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _volume: u8,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn volume_up(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn volume_down(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn set_mute(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _mute: bool,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn send_button(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _button: &str,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn send_pointer(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _event: WebOsPointerEvent,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn media_command(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _cmd: &str,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn insert_text(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _text: &str,
        _replace: bool,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn delete_characters(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _count: u32,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn send_enter_key(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn get_foreground_app(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<WebOsForegroundApp, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(WebOsForegroundApp {
            app_id: "com.webos.app.home".to_string(),
            window_id: None,
            process_id: None,
        })
    }

    async fn get_external_inputs(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsExternalInput>, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(Vec::new())
    }

    async fn list_launch_points(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsLaunchPoint>, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(Vec::new())
    }

    async fn switch_input(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _input_id: &str,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn launch_app(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _app_id: &str,
        _params: Option<serde_json::Value>,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn get_channels(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
    ) -> Result<Vec<WebOsChannelInfo>, AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(Vec::new())
    }

    async fn open_channel(
        &self,
        _ip: PrivateIpv4,
        cfg: &LgWebOsConfig,
        _channel_number: &str,
    ) -> Result<(), AppError> {
        if !cfg.has_client_key() {
            return Err(
                DiagnosticIncident::webos_pairing_required("Sin client_key configurado.").into(),
            );
        }
        Ok(())
    }

    async fn download_icon(
        &self,
        _ip: PrivateIpv4,
        _cfg: Option<&LgWebOsConfig>,
        _icon_uri: &str,
    ) -> Result<IconAsset, AppError> {
        Ok(IconAsset {
            bytes: vec![0x89, 0x50, 0x4E, 0x47],
            content_type: "image/png".to_string(),
        })
    }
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
    async fn ssdp_discover_webos(
        &self,
        _local_ip: Option<Ipv4Addr>,
        _timeout_ms: u64,
    ) -> Result<Vec<WebOsDiscoveryDesc>, AppError> {
        Ok(Vec::new())
    }
    async fn arp_lookup_by_mac(&self, mac: &MacAddress) -> Result<Option<PrivateIpv4>, AppError>;
    async fn arp_lookup_by_ip(&self, _ip: PrivateIpv4) -> Result<Option<MacAddress>, AppError> {
        Ok(None)
    }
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidTvCastInfo {
    pub name: Option<String>,
    pub cast_build: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidTvLiveState {
    pub connected: bool,
    pub powered_on: bool,
    pub volume_level: Option<u32>,
    pub volume_max: Option<u32>,
    pub muted: Option<bool>,
    pub current_package: Option<String>,
}

#[async_trait]
pub trait AndroidTvGateway: Send + Sync {
    async fn probe_cast_info(&self, ip: PrivateIpv4) -> Option<AndroidTvCastInfo>;
    async fn start_pairing(
        &self,
        ip: PrivateIpv4,
        pairing_port: u16,
    ) -> Result<Option<String>, AppError>;
    async fn verify_pin(
        &self,
        ip: PrivateIpv4,
        hex_pin: &str,
    ) -> Result<Option<String>, AppError>;
    async fn send_key(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        key: RemoteKey,
    ) -> Result<(), AppError>;
    async fn key_down(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        key: RemoteKey,
    ) -> Result<(), AppError>;
    async fn key_up(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        key: RemoteKey,
    ) -> Result<(), AppError>;
    async fn launch_app_link(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        app_link: &str,
    ) -> Result<(), AppError>;
    async fn send_text(
        &self,
        ip: PrivateIpv4,
        control_port: u16,
        text: &str,
    ) -> Result<(), AppError>;
    async fn live_state(&self, ip: PrivateIpv4) -> AndroidTvLiveState;
}

pub trait DiagnosticsPort: Send + Sync {
    fn record(&self, incident: DiagnosticIncident);
    fn recent_incidents(&self) -> Vec<DiagnosticIncident>;
    fn last_rtt_ms(&self) -> Option<u64>;
    fn set_last_rtt_ms(&self, rtt_ms: u64);
}
