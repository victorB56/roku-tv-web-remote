use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Mutex, Notify, RwLock, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::ActiveApp;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::{DeviceInfo, DiscoveryMethod, MacAddress, PrivateIpv4};
use crate::shared::ports::{
    DiagnosticsPort, EcpGateway, LanDiscoveryPort, StoragePort, WolPort,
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
pub struct ActiveTvState {
    pub ip: Option<PrivateIpv4>,
    pub mac: Option<MacAddress>,
    pub serial: Option<String>,
    pub room: Option<String>,
    pub configured: bool,
    pub device_info: Option<DeviceInfo>,
    pub active_app: Option<ActiveApp>,
    pub audio: Option<AudioState>,
    pub discovery_method: DiscoveryMethod,
    pub online: bool,
    pub last_seen_at: Option<String>,
}

impl ActiveTvState {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            ip: cfg.default_roku_ip,
            mac: cfg.default_roku_mac,
            serial: cfg.default_roku_serial.clone(),
            room: None,
            configured: false,
            device_info: None,
            active_app: None,
            audio: None,
            discovery_method: DiscoveryMethod::EnvConfigured,
            online: false,
            last_seen_at: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct KeyHoldState {
    pub held_key: Option<RemoteKey>,
    pub cancel_token: Option<CancellationToken>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SleepTimerSnapshot {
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
    pub fn snapshot(&self) -> SleepTimerSnapshot {
        let remaining_secs = if self.active {
            self.ends_at
                .map(|end| (end - chrono::Utc::now()).num_seconds().max(0) as u64)
                .unwrap_or(0)
        } else {
            0
        };
        let is_active = self.active && remaining_secs > 0;
        SleepTimerSnapshot {
            active: is_active,
            ends_at: if is_active { self.ends_at.map(|t| t.to_rfc3339()) } else { None },
            ends_at_unix: if is_active { self.ends_at.map(|t| t.timestamp()) } else { None },
            remaining_secs,
            minutes: if is_active { self.total_minutes } else { 0 },
        }
    }
}

pub struct AppState {
    pub config: AppConfig,
    pub started_at: Instant,
    pub ecp: Arc<dyn EcpGateway>,
    pub lan: Arc<dyn LanDiscoveryPort>,
    pub wol: Arc<dyn WolPort>,
    pub storage: Arc<dyn StoragePort>,
    pub diagnostics: Arc<dyn DiagnosticsPort>,
    pub tv: RwLock<ActiveTvState>,
    pub sse_tx: broadcast::Sender<SseEvent>,
    pub key_hold: Mutex<KeyHoldState>,
    pub volume_cancel: Mutex<Option<CancellationToken>>,
    pub macro_cancel: Mutex<Option<CancellationToken>>,
    pub running_macro_id: RwLock<Option<String>>,
    pub sleep_timer: Mutex<SleepTimerState>,
    pub icon_semaphore: Arc<Semaphore>,
    pub user_activity_notify: Arc<Notify>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        ecp: Arc<dyn EcpGateway>,
        lan: Arc<dyn LanDiscoveryPort>,
        wol: Arc<dyn WolPort>,
        storage: Arc<dyn StoragePort>,
        diagnostics: Arc<dyn DiagnosticsPort>,
    ) -> Arc<Self> {
        let initial_tv = ActiveTvState::from_config(&config);
        let (sse_tx, _) = broadcast::channel(64);
        Arc::new(Self {
            config,
            started_at: Instant::now(),
            ecp,
            lan,
            wol,
            storage,
            diagnostics,
            tv: RwLock::new(initial_tv),
            sse_tx,
            key_hold: Mutex::new(KeyHoldState::default()),
            volume_cancel: Mutex::new(None),
            macro_cancel: Mutex::new(None),
            running_macro_id: RwLock::new(None),
            sleep_timer: Mutex::new(SleepTimerState::default()),
            icon_semaphore: Arc::new(Semaphore::new(3)),
            user_activity_notify: Arc::new(Notify::new()),
        })
    }

    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub async fn current_ip(&self) -> Result<PrivateIpv4, AppError> {
        self.tv.read().await.ip.ok_or_else(|| {
            AppError::from(DiagnosticIncident::device_not_found(
                "No hay IP de Roku TV configurada o descubierta aún.",
            ))
        })
    }

    pub async fn current_mac(&self) -> Option<MacAddress> {
        self.tv.read().await.mac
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
