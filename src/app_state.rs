use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Mutex, Notify, RwLock, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::ActiveApp;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{
    AndroidTvConfig, DeviceCapabilities, DeviceInfo, DeviceKind, DiscoveryMethod, FireTvConfig,
    LgWebOsConfig, MacAddress, PersistedDeviceEntry, PersistedDevicesFile, PowerMode, PrivateIpv4,
    DEVICES_SCHEMA_VERSION,
};
use crate::shared::infra::androidtv_remote2::AndroidTvRemote2Client;
use crate::shared::ports::{
    AndroidTvGateway, DiagnosticsPort, EcpGateway, FireTvAdbState, FireTvGateway, FireTvStatus,
    LanDiscoveryPort, NoopWebOsGateway, StoragePort, WebOsGateway, WolPort,
};

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub port: u16,
    pub default_roku_ip: Option<PrivateIpv4>,
    pub default_roku_mac: Option<MacAddress>,
    pub default_roku_serial: Option<String>,
    pub data_dir: PathBuf,
    pub www_dir: PathBuf,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let port = std::env::var("PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(8090);

        let default_roku_ip = std::env::var("ROKU_IP")
            .ok()
            .and_then(|v| PrivateIpv4::parse(&v).ok());

        let default_roku_mac = std::env::var("ROKU_MAC")
            .ok()
            .and_then(|v| MacAddress::parse(&v).ok());

        let default_roku_serial = std::env::var("ROKU_SERIAL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let data_dir = std::env::var("DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./data"));

        let www_dir = std::env::var("WWW_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./www"));

        Self {
            port,
            default_roku_ip,
            default_roku_mac,
            default_roku_serial,
            data_dir,
            www_dir,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SseEvent {
    pub event: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRuntimeState {
    pub id: String,
    pub kind: DeviceKind,
    pub ip: Option<PrivateIpv4>,
    pub mac: Option<MacAddress>,
    pub serial: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub room: Option<String>,
    pub configured: bool,
    pub firetv_config: Option<FireTvConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webos_config: Option<LgWebOsConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub androidtv_config: Option<AndroidTvConfig>,
    pub favorites: Vec<String>,
    pub hidden_apps: Vec<String>,
    #[serde(default)]
    pub app_order: Vec<String>,
    pub device_info: Option<DeviceInfo>,
    pub firetv_status: Option<FireTvStatus>,
    pub firetv_adb_state: Option<FireTvAdbState>,
    pub active_app: Option<ActiveApp>,
    pub audio: Option<AudioState>,
    pub power_mode: PowerMode,
    pub discovery_method: DiscoveryMethod,
    pub online: bool,
    pub last_rtt_ms: Option<u64>,
    pub last_seen_at: Option<String>,
    pub updated_at: String,
}

impl DeviceRuntimeState {
    pub fn capabilities(&self) -> DeviceCapabilities {
        DeviceCapabilities::for_device_full(
            self.kind,
            self.firetv_config.as_ref(),
            self.webos_config.as_ref(),
            self.androidtv_config.as_ref(),
        )
    }

    pub fn display_name(&self) -> String {
        let base = self
            .friendly_name
            .as_deref()
            .or_else(|| {
                self.device_info
                    .as_ref()
                    .map(|d| d.friendly_device_name.as_str())
            })
            .or(self.model_name.as_deref())
            .unwrap_or(match self.kind {
                DeviceKind::RokuEcp => "Roku TV",
                DeviceKind::FireTv => "Fire TV Stick",
                DeviceKind::LgWebOs => "LG webOS TV",
                DeviceKind::AndroidTv => "Android TV",
            });
        match self.room.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(room) => format!("{room} · {base}"),
            None => base.to_string(),
        }
    }

    pub fn from_persisted(entry: PersistedDeviceEntry) -> Self {
        let ip = PrivateIpv4::parse(&entry.ip).ok();
        let mac = entry
            .mac
            .as_deref()
            .and_then(|m| MacAddress::parse(m).ok());
        Self {
            id: entry.id,
            kind: entry.kind,
            ip,
            mac,
            serial: entry.serial,
            friendly_name: entry.friendly_name,
            model_name: entry.model_name,
            room: entry.room,
            configured: true,
            firetv_config: entry.firetv_config,
            webos_config: entry.webos_config,
            androidtv_config: entry.androidtv_config,
            favorites: entry.favorites,
            hidden_apps: entry.hidden_apps,
            app_order: entry.app_order,
            device_info: None,
            firetv_status: None,
            firetv_adb_state: None,
            active_app: None,
            audio: None,
            power_mode: PowerMode::Unknown("unknown".to_string()),
            discovery_method: entry.last_discovery_method,
            online: false,
            last_rtt_ms: None,
            last_seen_at: None,
            updated_at: entry.updated_at,
        }
    }

    pub fn to_persisted(&self) -> Option<PersistedDeviceEntry> {
        let ip = self.ip?.to_string();
        Some(PersistedDeviceEntry {
            id: self.id.clone(),
            kind: self.kind,
            ip,
            mac: self.mac.map(|m| m.to_string()),
            serial: self.serial.clone(),
            friendly_name: self.friendly_name.clone().or_else(|| {
                self.device_info
                    .as_ref()
                    .map(|d| d.friendly_device_name.clone())
            }),
            model_name: self
                .model_name
                .clone()
                .or_else(|| self.device_info.as_ref().map(|d| d.model_name.clone())),
            room: self.room.clone(),
            firetv_config: self.firetv_config.clone(),
            webos_config: self.webos_config.clone(),
            androidtv_config: self.androidtv_config.clone(),
            favorites: self.favorites.clone(),
            hidden_apps: self.hidden_apps.clone(),
            app_order: self.app_order.clone(),
            last_discovery_method: self.discovery_method,
            updated_at: self.updated_at.clone(),
        })
    }

    pub fn summary(&self, is_active: bool) -> DeviceSummary {
        DeviceSummary {
            id: self.id.clone(),
            kind: self.kind,
            ip: self.ip,
            mac: self.mac,
            serial: self.serial.clone(),
            friendly_name: self.friendly_name.clone().or_else(|| {
                self.device_info
                    .as_ref()
                    .map(|d| d.friendly_device_name.clone())
            }),
            model_name: self
                .model_name
                .clone()
                .or_else(|| self.device_info.as_ref().map(|d| d.model_name.clone())),
            room: self.room.clone(),
            display_name: self.display_name(),
            configured: self.configured,
            online: self.online,
            power_mode: format_power_mode_str(&self.power_mode),
            active: is_active,
            capabilities: self.capabilities(),
            firetv_config: self.firetv_config.as_ref().map(FireTvConfig::redacted_for_summary),
            webos_config: self.webos_config.as_ref().map(LgWebOsConfig::redacted_for_summary),
            androidtv_config: self.androidtv_config.clone(),
            last_rtt_ms: self.last_rtt_ms,
            last_seen_at: self.last_seen_at.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub kind: DeviceKind,
    pub ip: Option<PrivateIpv4>,
    pub mac: Option<MacAddress>,
    pub serial: Option<String>,
    pub friendly_name: Option<String>,
    pub model_name: Option<String>,
    pub room: Option<String>,
    pub display_name: String,
    pub configured: bool,
    pub online: bool,
    pub power_mode: String,
    pub active: bool,
    pub capabilities: DeviceCapabilities,
    pub firetv_config: Option<FireTvConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webos_config: Option<LgWebOsConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub androidtv_config: Option<AndroidTvConfig>,
    pub last_rtt_ms: Option<u64>,
    pub last_seen_at: Option<String>,
}

fn format_power_mode_str(mode: &PowerMode) -> String {
    match mode {
        PowerMode::PowerOn => "PowerOn".to_string(),
        PowerMode::DisplayOff => "DisplayOff".to_string(),
        PowerMode::Ready => "Ready".to_string(),
        PowerMode::Headless => "Headless".to_string(),
        PowerMode::Unknown(_) => "Unknown".to_string(),
    }
}

#[derive(Debug, Clone, Default)]
pub struct DeviceRegistry {
    pub active_device_id: Option<String>,
    pub devices: Vec<DeviceRuntimeState>,
}

impl DeviceRegistry {
    pub fn from_config(cfg: &AppConfig) -> Self {
        let mut reg = Self::default();
        if cfg.default_roku_ip.is_some()
            || cfg.default_roku_mac.is_some()
            || cfg.default_roku_serial.is_some()
        {
            let id = "roku-env".to_string();
            reg.active_device_id = Some(id.clone());
            reg.devices.push(DeviceRuntimeState {
                id,
                kind: DeviceKind::RokuEcp,
                ip: cfg.default_roku_ip,
                mac: cfg.default_roku_mac,
                serial: cfg.default_roku_serial.clone(),
                friendly_name: None,
                model_name: None,
                room: None,
                configured: false,
                firetv_config: None,
                webos_config: None,
                androidtv_config: None,
                favorites: Vec::new(),
                hidden_apps: Vec::new(),
                app_order: Vec::new(),
                device_info: None,
                firetv_status: None,
                firetv_adb_state: None,
                active_app: None,
                audio: None,
                power_mode: PowerMode::Unknown("unknown".to_string()),
                discovery_method: DiscoveryMethod::EnvConfigured,
                online: false,
                last_rtt_ms: None,
                last_seen_at: None,
                updated_at: Utc::now().to_rfc3339(),
            });
        }
        reg
    }

    pub fn hydrate_from_file(&mut self, file: PersistedDevicesFile) {
        self.devices = file
            .devices
            .into_iter()
            .map(DeviceRuntimeState::from_persisted)
            .collect();
        self.active_device_id = file.active_device_id.filter(|id| {
            self.devices.iter().any(|d| d.id == *id)
        });
        if self.active_device_id.is_none() {
            self.active_device_id = self.devices.first().map(|d| d.id.clone());
        }
    }

    pub fn to_persisted_file(&self) -> PersistedDevicesFile {
        let devices: Vec<PersistedDeviceEntry> = self
            .devices
            .iter()
            .filter_map(DeviceRuntimeState::to_persisted)
            .collect();
        let active_device_id = self
            .active_device_id
            .clone()
            .filter(|id| devices.iter().any(|d| d.id == *id))
            .or_else(|| devices.first().map(|d| d.id.clone()));
        PersistedDevicesFile {
            schema_version: DEVICES_SCHEMA_VERSION,
            active_device_id,
            devices,
        }
    }

    pub fn active(&self) -> Option<&DeviceRuntimeState> {
        let id = self.active_device_id.as_deref()?;
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn active_mut(&mut self) -> Option<&mut DeviceRuntimeState> {
        let id = self.active_device_id.clone()?;
        self.devices.iter_mut().find(|d| d.id == id)
    }

    pub fn get(&self, id: &str) -> Option<&DeviceRuntimeState> {
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut DeviceRuntimeState> {
        self.devices.iter_mut().find(|d| d.id == id)
    }

    pub fn resolve(&self, device_id: Option<&str>) -> Option<&DeviceRuntimeState> {
        match device_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => self.get(id),
            None => self.active(),
        }
    }

    pub fn resolve_mut(&mut self, device_id: Option<&str>) -> Option<&mut DeviceRuntimeState> {
        match device_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => self.get_mut(id),
            None => self.active_mut(),
        }
    }

    pub fn upsert(&mut self, device: DeviceRuntimeState) -> String {
        let id = device.id.clone();
        if let Some(existing) = self.devices.iter_mut().find(|d| d.id == id) {
            *existing = device;
        } else {
            self.devices.push(device);
        }
        if self.active_device_id.is_none() {
            self.active_device_id = Some(id.clone());
        }
        id
    }

    pub fn remove(&mut self, id: &str) -> Option<DeviceRuntimeState> {
        let pos = self.devices.iter().position(|d| d.id == id)?;
        let removed = self.devices.remove(pos);
        if self.active_device_id.as_deref() == Some(id) {
            self.active_device_id = self.devices.first().map(|d| d.id.clone());
        }
        Some(removed)
    }

    pub fn set_active(&mut self, id: &str) -> Result<&DeviceRuntimeState, AppError> {
        if !self.devices.iter().any(|d| d.id == id) {
            return Err(DiagnosticIncident::device_not_found(format!(
                "No existe ningún dispositivo registrado con id '{id}'."
            ))
            .into());
        }
        self.active_device_id = Some(id.to_string());
        Ok(self.get(id).expect("verified present"))
    }

    pub fn summaries(&self) -> Vec<DeviceSummary> {
        let active_id = self.active_device_id.as_deref();
        self.devices
            .iter()
            .map(|d| d.summary(active_id == Some(d.id.as_str())))
            .collect()
    }
}

#[derive(Debug, Default)]
pub struct KeyHoldState {
    pub device_id: Option<String>,
    pub held_key: Option<RemoteKey>,
    pub cancel_token: Option<CancellationToken>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SleepTimerSnapshot {
    pub device_id: Option<String>,
    pub active: bool,
    pub ends_at: Option<String>,
    pub ends_at_unix: Option<i64>,
    pub remaining_secs: u64,
    pub minutes: u32,
}

#[derive(Debug, Default)]
pub struct SleepTimerState {
    pub active: bool,
    pub ends_at: Option<chrono::DateTime<chrono::Utc>>,
    pub total_minutes: u32,
    pub cancel_token: Option<CancellationToken>,
}

impl SleepTimerState {
    pub fn snapshot(&self, device_id: Option<String>) -> SleepTimerSnapshot {
        let remaining_secs = if self.active {
            self.ends_at
                .map(|end| (end - chrono::Utc::now()).num_seconds().max(0) as u64)
                .unwrap_or(0)
        } else {
            0
        };
        let is_active = self.active && remaining_secs > 0;
        SleepTimerSnapshot {
            device_id,
            active: is_active,
            ends_at: if is_active {
                self.ends_at.map(|t| t.to_rfc3339())
            } else {
                None
            },
            ends_at_unix: if is_active {
                self.ends_at.map(|t| t.timestamp())
            } else {
                None
            },
            remaining_secs,
            minutes: if is_active { self.total_minutes } else { 0 },
        }
    }
}

pub struct AppState {
    pub config: AppConfig,
    pub started_at: Instant,
    pub ecp: Arc<dyn EcpGateway>,
    pub firetv: Arc<dyn FireTvGateway>,
    pub webos: Arc<dyn WebOsGateway>,
    pub androidtv: Arc<dyn AndroidTvGateway>,
    pub lan: Arc<dyn LanDiscoveryPort>,
    pub wol: Arc<dyn WolPort>,
    pub storage: Arc<dyn StoragePort>,
    pub diagnostics: Arc<dyn DiagnosticsPort>,
    pub registry: RwLock<DeviceRegistry>,
    pub sse_tx: broadcast::Sender<SseEvent>,
    pub key_hold: Mutex<KeyHoldState>,
    pub volume_cancel: Mutex<Option<CancellationToken>>,
    pub macro_cancel: Mutex<Option<CancellationToken>>,
    pub running_macro_id: RwLock<Option<String>>,
    pub sleep_timers: Mutex<HashMap<String, SleepTimerState>>,
    pub firetv_icon_urls: RwLock<HashMap<String, String>>,
    pub webos_icon_urls: RwLock<HashMap<String, String>>,
    pub icon_semaphore: Arc<Semaphore>,
    pub user_activity_notify: Arc<Notify>,
}

impl AppState {
    /// Backward-compatible constructor wiring a `NoopWebOsGateway` (existing tests / callers stay unchanged).
    #[allow(dead_code)]
    pub fn new(
        config: AppConfig,
        ecp: Arc<dyn EcpGateway>,
        firetv: Arc<dyn FireTvGateway>,
        lan: Arc<dyn LanDiscoveryPort>,
        wol: Arc<dyn WolPort>,
        storage: Arc<dyn StoragePort>,
        diagnostics: Arc<dyn DiagnosticsPort>,
    ) -> Arc<Self> {
        Self::with_gateways(
            config,
            ecp,
            firetv,
            Arc::new(NoopWebOsGateway::new()),
            lan,
            wol,
            storage,
            diagnostics,
        )
    }

    /// Full constructor including the LG webOS gateway (`LgWebOsSsapAdapter` in production, mock in tests).
    #[allow(clippy::too_many_arguments)]
    pub fn with_gateways(
        config: AppConfig,
        ecp: Arc<dyn EcpGateway>,
        firetv: Arc<dyn FireTvGateway>,
        webos: Arc<dyn WebOsGateway>,
        lan: Arc<dyn LanDiscoveryPort>,
        wol: Arc<dyn WolPort>,
        storage: Arc<dyn StoragePort>,
        diagnostics: Arc<dyn DiagnosticsPort>,
    ) -> Arc<Self> {
        let initial_registry = DeviceRegistry::from_config(&config);
        let androidtv: Arc<dyn AndroidTvGateway> =
            Arc::new(AndroidTvRemote2Client::new(&config.data_dir));
        let (sse_tx, _) = broadcast::channel(64);
        Arc::new(Self {
            config,
            started_at: Instant::now(),
            ecp,
            firetv,
            webos,
            androidtv,
            lan,
            wol,
            storage,
            diagnostics,
            registry: RwLock::new(initial_registry),
            sse_tx,
            key_hold: Mutex::new(KeyHoldState::default()),
            volume_cancel: Mutex::new(None),
            macro_cancel: Mutex::new(None),
            running_macro_id: RwLock::new(None),
            sleep_timers: Mutex::new(HashMap::new()),
            firetv_icon_urls: RwLock::new(HashMap::new()),
            webos_icon_urls: RwLock::new(HashMap::new()),
            icon_semaphore: Arc::new(Semaphore::new(3)),
            user_activity_notify: Arc::new(Notify::new()),
        })
    }

    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub async fn active_device(&self) -> Option<DeviceRuntimeState> {
        self.registry.read().await.active().cloned()
    }

    pub async fn active_device_id(&self) -> Option<String> {
        self.registry.read().await.active_device_id.clone()
    }

    #[allow(dead_code)]
    pub async fn active_device_or_err(&self) -> Result<DeviceRuntimeState, AppError> {
        self.active_device().await.ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(
                "No hay ningún dispositivo TV configurado o activo aún.",
            ))
        })
    }

    pub async fn resolve_device(
        &self,
        device_id: Option<&str>,
    ) -> Result<DeviceRuntimeState, AppError> {
        self.registry
            .read()
            .await
            .resolve(device_id)
            .cloned()
            .ok_or_else(|| {
                let msg = match device_id {
                    Some(id) => format!("No existe el dispositivo con id '{id}'."),
                    None => "No hay ningún dispositivo TV configurado o activo aún.".to_string(),
                };
                AppError::from(DiagnosticIncident::device_not_found(msg))
            })
    }

    #[allow(dead_code)]
    pub async fn current_ip(&self) -> Result<PrivateIpv4, AppError> {
        let dev = self.active_device_or_err().await?;
        dev.ip.ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(format!(
                "El dispositivo '{}' no tiene IP configurada o descubierta aún.",
                dev.id
            )))
        })
    }

    #[allow(dead_code)]
    pub async fn current_mac(&self) -> Option<MacAddress> {
        self.active_device().await.and_then(|d| d.mac)
    }

    pub async fn persist_registry(&self) -> Result<(), AppError> {
        let file = self.registry.read().await.to_persisted_file();
        self.storage.save_devices_file(&file).await
    }

    /// Cancels any in-flight volume ramp, macro, or held key on the currently active/outgoing TV.
    pub async fn cancel_in_flight_controls(&self) {
        if let Some(tok) = self.volume_cancel.lock().await.take() {
            tok.cancel();
        }
        if let Some(tok) = self.macro_cancel.lock().await.take() {
            tok.cancel();
        }
        {
            let mut running = self.running_macro_id.write().await;
            *running = None;
        }

        let pending_release = {
            let mut hold = self.key_hold.lock().await;
            if let Some(tok) = hold.cancel_token.take() {
                tok.cancel();
            }
            let key = hold.held_key.take();
            let dev_id = hold.device_id.take();
            key.map(|k| (dev_id, k))
        };
        if let Some((outgoing_id, held_key)) = pending_release {
            let outgoing = {
                let reg = self.registry.read().await;
                reg.resolve(outgoing_id.as_deref()).cloned()
            };
            if let Some(dev) = outgoing {
                if let Some(ip) = dev.ip {
                    match dev.kind {
                        DeviceKind::RokuEcp => {
                            let _ = self.ecp.keyup(ip, held_key.as_ecp_str()).await;
                        }
                        DeviceKind::FireTv => {
                            if let Some(tok) = dev
                                .firetv_config
                                .as_ref()
                                .and_then(|c| c.client_token.as_deref())
                            {
                                let action = match held_key {
                                    RemoteKey::Up => Some("dpad_up"),
                                    RemoteKey::Down => Some("dpad_down"),
                                    RemoteKey::Left => Some("dpad_left"),
                                    RemoteKey::Right => Some("dpad_right"),
                                    RemoteKey::Select | RemoteKey::Enter => Some("select"),
                                    RemoteKey::Back => Some("back"),
                                    RemoteKey::Home => Some("home"),
                                    RemoteKey::Info => Some("menu"),
                                    _ => None,
                                };
                                if let Some(act) = action {
                                    let _ = self.firetv.send_key_action(ip, tok, act, "keyUp").await;
                                }
                            }
                        }
                        DeviceKind::LgWebOs => {
                            // Pointer-socket key repeat is cancelled via `hold.cancel_token` above; nothing to release.
                        }
                        DeviceKind::AndroidTv => {
                            if let Some(cfg) = dev.androidtv_config.as_ref().filter(|c| c.paired) {
                                let _ = self.androidtv.key_up(ip, cfg.control_port, held_key).await;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Switches active device, cancelling any in-flight key hold, volume ramp, or macro on the outgoing TV.
    pub async fn activate_device(&self, id: &str) -> Result<DeviceRuntimeState, AppError> {
        self.cancel_in_flight_controls().await;

        // 3. Switch active device in registry
        let (activated, summaries) = {
            let mut reg = self.registry.write().await;
            let dev = reg.set_active(id)?.clone();
            let summaries = reg.summaries();
            (dev, summaries)
        };

        let _ = self.persist_registry().await;
        self.emit_sse(
            "devices",
            serde_json::json!({
                "active_device_id": activated.id,
                "devices": summaries,
            }),
        );
        self.notify_user_activity();
        Ok(activated)
    }

    pub async fn sleep_timer_snapshot(&self, device_id: Option<&str>) -> SleepTimerSnapshot {
        let resolved_id = match device_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(id.to_string()),
            None => self.active_device_id().await,
        };
        let Some(id) = resolved_id else {
            return SleepTimerSnapshot::default();
        };
        let timers = self.sleep_timers.lock().await;
        timers
            .get(&id)
            .map(|t| t.snapshot(Some(id.clone())))
            .unwrap_or_else(|| SleepTimerSnapshot {
                device_id: Some(id),
                ..Default::default()
            })
    }

    pub fn emit_sse(&self, event: impl Into<String>, data: serde_json::Value) {
        let _ = self.sse_tx.send(SseEvent {
            event: event.into(),
            data,
        });
    }

    pub fn record_and_emit_rca(&self, incident: DiagnosticIncident) {
        if let Ok(val) = serde_json::to_value(&incident) {
            self.emit_sse("rca_alert", val);
        }
        self.diagnostics.record(incident);
    }

    pub fn notify_user_activity(&self) {
        self.user_activity_notify.notify_one();
    }
}
