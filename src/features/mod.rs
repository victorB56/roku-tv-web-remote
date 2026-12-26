pub mod apps_channels;
pub mod audio;
pub mod diagnostics_rca;
pub mod discovery;
pub mod macros_timers;
pub mod power;
pub mod remote_input;
pub mod telemetry_sse;

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Request};
use axum::http::header::{
    CACHE_CONTROL, HOST, ORIGIN, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use tower_http::services::ServeDir;

use crate::app_state::AppState;

/// Blocks cross-origin CSRF/CSWSH requests when a browser sends an `Origin` header
/// that does not match the request's `Host` header, and attaches defensive security headers.
async fn security_headers_and_origin_guard(req: Request, next: Next) -> Response {
    let is_mutating_api = req.uri().path().starts_with("/api/")
        && (matches!(
            *req.method(),
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        ) || req.uri().path() == "/api/pointer/ws");

    if is_mutating_api {
        if let Some(origin_raw) = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok()) {
            let host_raw = req
                .headers()
                .get(HOST)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            let origin_host_port = url::Url::parse(origin_raw).ok().and_then(|u| {
                let h = u.host_str()?.to_ascii_lowercase();
                Some(match u.port() {
                    Some(p) => format!("{h}:{p}"),
                    None => h,
                })
            });
            let expected_host = host_raw.trim().to_ascii_lowercase();
            let origin_matches = origin_host_port
                .as_deref()
                .map(|oh| {
                    oh == expected_host
                        || expected_host
                            .strip_suffix(":80")
                            .or_else(|| expected_host.strip_suffix(":443"))
                            .is_some_and(|stripped| stripped == oh)
                })
                .unwrap_or(false);
            if !expected_host.is_empty() && !origin_matches {
                return (StatusCode::FORBIDDEN, "Cross-origin request rejected").into_response();
            }
        }
    }

    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers
        .entry(X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers
        .entry(X_FRAME_OPTIONS)
        .or_insert_with(|| HeaderValue::from_static("DENY"));
    headers
        .entry(REFERRER_POLICY)
        .or_insert_with(|| HeaderValue::from_static("no-referrer"));
    resp
}

/// Prevents browsers on plain LAN HTTP (where Service Workers do not register) from
/// serving stale `.css`/`.js`/`.html` from heuristic HTTP cache after a deploy.
async fn no_cache_static_shell(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_ascii_lowercase();
    let is_shell_asset = path == "/"
        || path.ends_with(".html")
        || path.ends_with(".css")
        || path.ends_with(".js")
        || path.ends_with(".webmanifest");
    let mut resp = next.run(req).await;
    if is_shell_asset && !resp.headers().contains_key(CACHE_CONTROL) {
        resp.headers_mut().insert(
            CACHE_CONTROL,
            HeaderValue::from_static("no-cache, must-revalidate"),
        );
    }
    resp
}

/// Assembles the full axum 0.8 Router joining all 8 Vertical Slices,
/// spawns the adaptive 0-req-idle `StatePoller`, and serves `www/` as fallback.
pub fn build_router(state: Arc<AppState>) -> Router {
    telemetry_sse::spawn_state_poller(state.clone());
    build_api_router(state.clone())
        .fallback_service(ServeDir::new(state.config.www_dir.clone()))
        .layer(middleware::from_fn(no_cache_static_shell))
}

/// Builds the API-only router without spawning background pollers (ideal for deterministic tests).
pub fn build_api_router(state: Arc<AppState>) -> Router {
    Router::new()
        .merge(discovery::router())
        .merge(power::router())
        .merge(remote_input::router())
        .merge(audio::router())
        .merge(apps_channels::router())
        .merge(telemetry_sse::router())
        .merge(macros_timers::router())
        .merge(diagnostics_rca::router())
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(security_headers_and_origin_guard))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use axum::http::StatusCode;
    use serde_json::{json, Value};
    use tokio::net::TcpListener;

    use super::build_api_router;
    use crate::app_state::{AppConfig, AppState};
    use crate::shared::domain::audio_plan::AudioState;
    use crate::shared::domain::catalog::{ActiveApp, AppInfo, AppKind, TvChannel};
    use crate::shared::domain::macros::MacroDefinition;
    use crate::shared::domain::rca::{AppError, DiagnosticIncident};
    use crate::shared::domain::tv_identity::{
        DeviceInfo, DeviceKind, EcpSettingMode, LgWebOsConfig, LgWebOsPairingType, MacAddress,
        PersistedDevice, PersistedDevicesFile, PowerMode, PrivateIpv4,
    };
    use crate::shared::infra::rca_recorder::RcaRecorder;
    use crate::shared::ports::{
        AdbKeyPair, DialDeviceDesc, DiagnosticsPort, EcpGateway, FireTvAdbState, FireTvApp,
        FireTvGateway, FireTvStatus, IconAsset, LanDiscoveryPort, StoragePort, WebOsChannelInfo,
        WebOsDiscoveryDesc, WebOsExternalInput, WebOsForegroundApp, WebOsGateway,
        WebOsLaunchPoint, WebOsPairingResult, WebOsPointerEvent, WebOsPushEvent,
        WebOsTelemetrySnapshot, WebOsVolumeSnapshot, WolPort,
    };

    #[derive(Default)]
    struct MockEcp {
        keypresses: Mutex<Vec<String>>,
        active_app: Mutex<Option<ActiveApp>>,
        audio: Mutex<Option<AudioState>>,
    }

    #[async_trait]
    impl EcpGateway for MockEcp {
        async fn get_device_info(&self, ip: PrivateIpv4) -> Result<DeviceInfo, AppError> {
            Ok(DeviceInfo {
                ip,
                serial_number: "TESTSERIAL01".to_string(),
                mac_address: Some("aa:bb:cc:dd:ee:ff".to_string()),
                friendly_device_name: "40\" Hisense Roku TV".to_string(),
                model_name: "40H4+".to_string(),
                model_number: "8216X".to_string(),
                software_version: "16.0.4".to_string(),
                power_mode: PowerMode::PowerOn,
                ecp_setting_mode: EcpSettingMode::Permissive,
                supports_wake_on_wlan: true,
                supports_warm_standby: true,
                network_name: Some("HomeWiFi_5G".to_string()),
            })
        }

        async fn get_active_app(&self, _ip: PrivateIpv4) -> Result<ActiveApp, AppError> {
            Ok(self.active_app.lock().unwrap().clone().unwrap_or(ActiveApp {
                id: None,
                name: "Roku".to_string(),
                kind: None,
                app_type: None,
                ui_location: None,
            }))
        }

        async fn get_apps(&self, _ip: PrivateIpv4) -> Result<Vec<AppInfo>, AppError> {
            Ok(vec![
                AppInfo {
                    id: "tvinput.hdmi2".to_string(),
                    raw_name: "Amazon\u{00a0}Fire\u{00a0}T".to_string(),
                    name: "HDMI 2 · Amazon Fire T".to_string(),
                    kind: AppKind::TvInput,
                    version: None,
                    icon_url: "/api/icons/tvinput.hdmi2".to_string(),
                    is_favorite: false,
                },
                AppInfo {
                    id: "837".to_string(),
                    raw_name: "YouTube".to_string(),
                    name: "YouTube".to_string(),
                    kind: AppKind::App,
                    version: Some("2.24".to_string()),
                    icon_url: "/api/icons/837".to_string(),
                    is_favorite: false,
                },
            ])
        }

        async fn get_audio_device(&self, _ip: PrivateIpv4) -> Result<AudioState, AppError> {
            Ok(self.audio.lock().unwrap().clone().unwrap_or(AudioState {
                volume: 20,
                muted: false,
                audio_device_name: Some("TV Speakers".to_string()),
                global_muted: Some(false),
            }))
        }

        async fn get_tv_channels(&self, _ip: PrivateIpv4) -> Result<Vec<TvChannel>, AppError> {
            Ok(vec![TvChannel {
                number: "2.1".to_string(),
                name: "Las Estrellas".to_string(),
                channel_type: Some("air-digital".to_string()),
                user_hidden: false,
                user_favorite: false,
            }])
        }

        async fn get_app_icon(
            &self,
            _ip: PrivateIpv4,
            app_id: &str,
        ) -> Result<IconAsset, AppError> {
            let ct = if app_id.starts_with("tvinput.") {
                "image/png"
            } else {
                "image/webp"
            };
            Ok(IconAsset {
                bytes: vec![0x52, 0x49, 0x46, 0x46],
                content_type: ct.to_string(),
            })
        }

        async fn keypress(&self, _ip: PrivateIpv4, key: &str) -> Result<(), AppError> {
            self.keypresses.lock().unwrap().push(key.to_string());
            Ok(())
        }

        async fn keydown(&self, _ip: PrivateIpv4, _key: &str) -> Result<(), AppError> {
            Ok(())
        }

        async fn keyup(&self, _ip: PrivateIpv4, _key: &str) -> Result<(), AppError> {
            Ok(())
        }

        async fn launch_app(
            &self,
            _ip: PrivateIpv4,
            _app_id: &str,
            _params: &[(String, String)],
        ) -> Result<(), AppError> {
            Ok(())
        }

        async fn probe_rtt_ms(&self, _ip: PrivateIpv4) -> Result<u64, AppError> {
            Ok(4)
        }
    }

    #[derive(Default)]
    struct MockFireTv {
        actions: Mutex<Vec<String>>,
        texts: Mutex<Vec<String>>,
        launched_apps: Mutex<Vec<String>>,
        adb_keyevents: Mutex<Vec<u32>>,
        adb_uris: Mutex<Vec<String>>,
        dial_wakes: Mutex<usize>,
    }

    #[async_trait]
    impl FireTvGateway for MockFireTv {
        async fn wake_dial(&self, _ip: PrivateIpv4) -> Result<(), AppError> {
            *self.dial_wakes.lock().unwrap() += 1;
            Ok(())
        }

        async fn pin_display(&self, _ip: PrivateIpv4, _friendly_name: &str) -> Result<(), AppError> {
            Ok(())
        }

        async fn pin_verify(&self, _ip: PrivateIpv4, pin: &str) -> Result<String, AppError> {
            if pin == "4321" {
                Ok("MOCK_FIRETV_TOKEN_4321".to_string())
            } else {
                Err(DiagnosticIncident::firetv_pin_invalid("PIN incorrecto").into())
            }
        }

        async fn get_status(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
        ) -> Result<FireTvStatus, AppError> {
            Ok(FireTvStatus {
                os_version: Some("Fire OS 7.6.7.9".to_string()),
                platform_type: Some("AFTKA".to_string()),
                turnstile_version: Some("2.0".to_string()),
                rtt_ms: 9,
            })
        }

        async fn send_action(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
            action: &str,
        ) -> Result<(), AppError> {
            self.actions.lock().unwrap().push(action.to_string());
            Ok(())
        }

        async fn send_key_action(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
            action: &str,
            key_action_type: &str,
        ) -> Result<(), AppError> {
            self.actions
                .lock()
                .unwrap()
                .push(format!("{action}:{key_action_type}"));
            Ok(())
        }

        async fn media_play(&self, _ip: PrivateIpv4, _token: &str) -> Result<(), AppError> {
            self.actions.lock().unwrap().push("media:play".to_string());
            Ok(())
        }

        async fn media_scan(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
            direction: &str,
            _duration_secs: u32,
            _speed: u32,
        ) -> Result<(), AppError> {
            self.actions
                .lock()
                .unwrap()
                .push(format!("media:scan:{direction}"));
            Ok(())
        }

        async fn get_apps(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
        ) -> Result<Vec<FireTvApp>, AppError> {
            Ok(vec![
                FireTvApp {
                    package_name: "com.netflix.ninja".to_string(),
                    app_name: "Netflix".to_string(),
                    icon_art_uri: Some("https://192.168.1.105:8080/icon/netflix.png".to_string()),
                },
                FireTvApp {
                    package_name: "com.amazon.firetv.youtube".to_string(),
                    app_name: "YouTube".to_string(),
                    icon_art_uri: None,
                },
            ])
        }

        async fn launch_app(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
            package_name: &str,
        ) -> Result<(), AppError> {
            self.launched_apps
                .lock()
                .unwrap()
                .push(package_name.to_string());
            Ok(())
        }

        async fn send_keyboard_text(
            &self,
            _ip: PrivateIpv4,
            _token: &str,
            text: &str,
        ) -> Result<(), AppError> {
            self.texts.lock().unwrap().push(text.to_string());
            Ok(())
        }

        async fn download_icon(
            &self,
            _ip: PrivateIpv4,
            _token: Option<&str>,
            _icon_uri: &str,
        ) -> Result<IconAsset, AppError> {
            Ok(IconAsset {
                bytes: vec![0x89, 0x50, 0x4E, 0x47],
                content_type: "image/png".to_string(),
            })
        }

        async fn probe_reachable(&self, _ip: PrivateIpv4, _timeout_ms: u64) -> bool {
            true
        }

        async fn adb_connect(&self, _ip: PrivateIpv4, _keys: &AdbKeyPair) -> Result<(), AppError> {
            Ok(())
        }

        async fn adb_keyevent(
            &self,
            _ip: PrivateIpv4,
            _keys: &AdbKeyPair,
            keycode: u32,
        ) -> Result<(), AppError> {
            self.adb_keyevents.lock().unwrap().push(keycode);
            Ok(())
        }

        async fn adb_input_text(
            &self,
            _ip: PrivateIpv4,
            _keys: &AdbKeyPair,
            text: &str,
        ) -> Result<(), AppError> {
            self.texts.lock().unwrap().push(format!("adb:{text}"));
            Ok(())
        }

        async fn adb_launch_view_uri(
            &self,
            _ip: PrivateIpv4,
            _keys: &AdbKeyPair,
            uri: &str,
        ) -> Result<(), AppError> {
            self.adb_uris.lock().unwrap().push(uri.to_string());
            Ok(())
        }

        async fn adb_launch_package(
            &self,
            _ip: PrivateIpv4,
            _keys: &AdbKeyPair,
            package_name: &str,
        ) -> Result<(), AppError> {
            self.launched_apps
                .lock()
                .unwrap()
                .push(format!("adb:{package_name}"));
            Ok(())
        }

        async fn adb_dumpsys_state(
            &self,
            _ip: PrivateIpv4,
            _keys: &AdbKeyPair,
        ) -> Result<FireTvAdbState, AppError> {
            Ok(FireTvAdbState {
                awake: true,
                current_package: Some("com.netflix.ninja".to_string()),
                media_playing: Some(true),
            })
        }
    }

    struct MockLan;
    #[async_trait]
    impl LanDiscoveryPort for MockLan {
        async fn detect_local_lan_ip(&self) -> Option<Ipv4Addr> {
            Some(Ipv4Addr::new(192, 168, 1, 50))
        }
        async fn ssdp_discover(
            &self,
            _local_ip: Option<Ipv4Addr>,
            _timeout_ms: u64,
        ) -> Result<Vec<PrivateIpv4>, AppError> {
            Ok(vec![])
        }
        async fn ssdp_discover_dial(
            &self,
            _local_ip: Option<Ipv4Addr>,
            _timeout_ms: u64,
        ) -> Result<Vec<DialDeviceDesc>, AppError> {
            Ok(vec![
                DialDeviceDesc {
                    ip: PrivateIpv4::parse("192.168.1.105").unwrap(),
                    location_url: "http://192.168.1.105:8009/upnp/dev/abc/desc".to_string(),
                    friendly_name: Some("Fire TV Stick 4K".to_string()),
                    manufacturer: Some("Amazon".to_string()),
                    model_name: Some("AFTKA".to_string()),
                    udn: Some("uuid:firetv-mock-01".to_string()),
                    wakeup_mac: Some("aa:bb:cc:dd:ee:02".to_string()),
                },
                // Simulate an LG TV also advertising DIAL on :1693 to verify zero Fire TV duplicate!
                DialDeviceDesc {
                    ip: PrivateIpv4::parse("192.168.1.120").unwrap(),
                    location_url: "http://192.168.1.120:1693/dd.xml".to_string(),
                    friendly_name: Some("[LG] webOS TV OLED55C3".to_string()),
                    manufacturer: Some("LG Electronics".to_string()),
                    model_name: Some("OLED55C3".to_string()),
                    udn: Some("uuid:webos-mock-01".to_string()),
                    wakeup_mac: None,
                },
            ])
        }
        async fn ssdp_discover_webos(
            &self,
            _local_ip: Option<Ipv4Addr>,
            _timeout_ms: u64,
        ) -> Result<Vec<WebOsDiscoveryDesc>, AppError> {
            Ok(vec![WebOsDiscoveryDesc {
                ip: PrivateIpv4::parse("192.168.1.120").unwrap(),
                location_url: Some("http://192.168.1.120:1708/".to_string()),
                friendly_name: Some("[LG] webOS TV OLED55C3".to_string()),
                manufacturer: Some("LG Electronics".to_string()),
                model_name: Some("LG Smart TV".to_string()),
                model_number: Some("OLED55C3".to_string()),
                udn: Some("uuid:webos-mock-01".to_string()),
                wakeup_mac: None,
            }])
        }
        async fn arp_lookup_by_mac(
            &self,
            _mac: &MacAddress,
        ) -> Result<Option<PrivateIpv4>, AppError> {
            Ok(None)
        }
        async fn arp_lookup_by_ip(
            &self,
            ip: PrivateIpv4,
        ) -> Result<Option<MacAddress>, AppError> {
            if ip == PrivateIpv4::parse("192.168.1.120").unwrap() {
                Ok(Some(MacAddress::parse("aa:bb:cc:dd:ee:03").unwrap()))
            } else {
                Ok(None)
            }
        }
        async fn scan_subnet_ecp(
            &self,
            _local_ip: PrivateIpv4,
            _timeout_ms: u64,
        ) -> Result<Vec<PrivateIpv4>, AppError> {
            Ok(vec![])
        }
    }

    struct MockWol;
    #[async_trait]
    impl WolPort for MockWol {
        async fn send_magic_packet(
            &self,
            _mac: &MacAddress,
            _subnet_broadcast: Option<Ipv4Addr>,
        ) -> Result<(), AppError> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockStorage {
        devices_file: Mutex<Option<PersistedDevicesFile>>,
        favorites: Mutex<Vec<String>>,
        hidden_apps: Mutex<Vec<String>>,
        macros: Mutex<Option<Vec<MacroDefinition>>>,
    }

    #[async_trait]
    impl StoragePort for MockStorage {
        async fn load_device(&self) -> Result<Option<PersistedDevice>, AppError> {
            Ok(None)
        }
        async fn save_device(&self, _device: &PersistedDevice) -> Result<(), AppError> {
            Ok(())
        }
        async fn load_devices_file(&self) -> Result<Option<PersistedDevicesFile>, AppError> {
            Ok(self.devices_file.lock().unwrap().clone())
        }
        async fn save_devices_file(&self, file: &PersistedDevicesFile) -> Result<(), AppError> {
            *self.devices_file.lock().unwrap() = Some(file.clone());
            Ok(())
        }
        async fn load_or_create_adb_keys(&self) -> Result<AdbKeyPair, AppError> {
            Ok(AdbKeyPair {
                private_pem: "MOCK_PEM".to_string(),
                public_android_b64: "MOCK_PUB".to_string(),
            })
        }
        async fn load_favorites(&self) -> Result<Vec<String>, AppError> {
            Ok(self.favorites.lock().unwrap().clone())
        }
        async fn save_favorites(&self, favorites: &[String]) -> Result<(), AppError> {
            *self.favorites.lock().unwrap() = favorites.to_vec();
            Ok(())
        }
        async fn load_hidden_apps(&self) -> Result<Vec<String>, AppError> {
            Ok(self.hidden_apps.lock().unwrap().clone())
        }
        async fn save_hidden_apps(&self, hidden: &[String]) -> Result<(), AppError> {
            *self.hidden_apps.lock().unwrap() = hidden.to_vec();
            Ok(())
        }
        async fn load_macros(&self) -> Result<Option<Vec<MacroDefinition>>, AppError> {
            Ok(self.macros.lock().unwrap().clone())
        }
        async fn save_macros(&self, macros: &[MacroDefinition]) -> Result<(), AppError> {
            *self.macros.lock().unwrap() = Some(macros.to_vec());
            Ok(())
        }
        async fn get_cached_icon(&self, _app_id: &str) -> Result<Option<IconAsset>, AppError> {
            Ok(None)
        }
        async fn put_cached_icon(&self, _app_id: &str, _icon: &IconAsset) -> Result<(), AppError> {
            Ok(())
        }
        async fn icon_cache_count(&self) -> usize {
            2
        }
    }

    struct MockWebOs {
        push_tx: tokio::sync::broadcast::Sender<WebOsPushEvent>,
        buttons: Mutex<Vec<String>>,
        pointers: Mutex<Vec<WebOsPointerEvent>>,
        media_cmds: Mutex<Vec<String>>,
        texts: Mutex<Vec<(String, bool)>>,
        volumes_set: Mutex<Vec<u8>>,
        volume_ups: Mutex<usize>,
        mutes_set: Mutex<Vec<bool>>,
        inputs_switched: Mutex<Vec<String>>,
        launched: Mutex<Vec<(String, Option<Value>)>>,
        channels_opened: Mutex<Vec<String>>,
        screen_ops: Mutex<Vec<String>>,
        turn_offs: Mutex<usize>,
        current_volume: Mutex<WebOsVolumeSnapshot>,
        fail_next_button: Mutex<bool>,
    }

    impl Default for MockWebOs {
        fn default() -> Self {
            let (push_tx, _) = tokio::sync::broadcast::channel(16);
            Self {
                push_tx,
                buttons: Mutex::new(Vec::new()),
                pointers: Mutex::new(Vec::new()),
                media_cmds: Mutex::new(Vec::new()),
                texts: Mutex::new(Vec::new()),
                volumes_set: Mutex::new(Vec::new()),
                volume_ups: Mutex::new(0),
                mutes_set: Mutex::new(Vec::new()),
                inputs_switched: Mutex::new(Vec::new()),
                launched: Mutex::new(Vec::new()),
                channels_opened: Mutex::new(Vec::new()),
                screen_ops: Mutex::new(Vec::new()),
                turn_offs: Mutex::new(0),
                current_volume: Mutex::new(WebOsVolumeSnapshot {
                    volume: 20,
                    muted: false,
                    sound_output: Some("tv_speaker".to_string()),
                }),
                fail_next_button: Mutex::new(false),
            }
        }
    }

    impl MockWebOs {
        fn require_key(cfg: &LgWebOsConfig) -> Result<(), AppError> {
            if !cfg.has_client_key() {
                return Err(
                    DiagnosticIncident::webos_pairing_required("Mock sin client-key").into(),
                );
            }
            Ok(())
        }
    }

    #[async_trait]
    impl WebOsGateway for MockWebOs {
        async fn probe_port(&self, _ip: PrivateIpv4, _timeout_ms: u64) -> Option<(u16, bool)> {
            Some((3001, true))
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
                    client_key: Some("MOCK_WEBOS_PROMPT_KEY".to_string()),
                    friendly_name: Some("[LG] webOS TV OLED55C3".to_string()),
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
            if pin == "12345678" {
                Ok(WebOsPairingResult {
                    paired: true,
                    awaiting_pin: false,
                    client_key: Some("MOCK_WEBOS_PIN_KEY".to_string()),
                    friendly_name: Some("[LG] webOS TV OLED55C3".to_string()),
                    model_name: Some("OLED55C3".to_string()),
                    sw_version: Some("webOSTV 23".to_string()),
                    mac_from_tv: None,
                    port: 3001,
                    use_ssl: true,
                })
            } else {
                Err(DiagnosticIncident::webos_pin_invalid("PIN incorrecto en mock").into())
            }
        }

        fn subscribe_push_events(&self) -> tokio::sync::broadcast::Receiver<WebOsPushEvent> {
            self.push_tx.subscribe()
        }

        async fn get_telemetry_snapshot(&self, _ip: PrivateIpv4) -> Option<WebOsTelemetrySnapshot> {
            Some(WebOsTelemetrySnapshot {
                connected: true,
                port: 3001,
                use_ssl: true,
                power_mode: Some(PowerMode::PowerOn),
                foreground_app: Some(WebOsForegroundApp {
                    app_id: "com.webos.app.hdmi1".to_string(),
                    window_id: None,
                    process_id: None,
                }),
                volume: Some(self.current_volume.lock().unwrap().clone()),
                current_channel: Some(WebOsChannelInfo {
                    channel_id: Some("ch-2-1".to_string()),
                    channel_number: "2.1".to_string(),
                    channel_name: "Las Estrellas".to_string(),
                    channel_type: Some("air-digital".to_string()),
                }),
                last_rtt_ms: Some(7),
            })
        }

        async fn ensure_subscribed(
            &self,
            ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<WebOsTelemetrySnapshot, AppError> {
            Self::require_key(cfg)?;
            Ok(self.get_telemetry_snapshot(ip).await.unwrap())
        }

        async fn ping_rtt_ms(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<u64, AppError> {
            Self::require_key(cfg)?;
            Ok(7)
        }

        async fn close_pointer_if_idle(&self, _ip: PrivateIpv4) {}
        async fn disconnect(&self, _ip: PrivateIpv4) {}

        async fn ssap_request(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            _uri: &str,
            _payload: Option<Value>,
        ) -> Result<Value, AppError> {
            Self::require_key(cfg)?;
            Ok(json!({ "returnValue": true }))
        }

        async fn turn_off(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            *self.turn_offs.lock().unwrap() += 1;
            Ok(())
        }

        async fn turn_off_screen(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.screen_ops.lock().unwrap().push("off".to_string());
            Ok(())
        }

        async fn turn_on_screen(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.screen_ops.lock().unwrap().push("on".to_string());
            Ok(())
        }

        async fn get_volume(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<WebOsVolumeSnapshot, AppError> {
            Self::require_key(cfg)?;
            Ok(self.current_volume.lock().unwrap().clone())
        }

        async fn set_volume(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            volume: u8,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.volumes_set.lock().unwrap().push(volume);
            self.current_volume.lock().unwrap().volume = volume;
            Ok(())
        }

        async fn volume_up(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            *self.volume_ups.lock().unwrap() += 1;
            let mut v = self.current_volume.lock().unwrap();
            v.volume = v.volume.saturating_add(1).min(100);
            Ok(())
        }

        async fn volume_down(&self, _ip: PrivateIpv4, cfg: &LgWebOsConfig) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            let mut v = self.current_volume.lock().unwrap();
            v.volume = v.volume.saturating_sub(1);
            Ok(())
        }

        async fn set_mute(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            mute: bool,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.mutes_set.lock().unwrap().push(mute);
            self.current_volume.lock().unwrap().muted = mute;
            Ok(())
        }

        async fn send_button(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            button: &str,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            {
                let mut fail = self.fail_next_button.lock().unwrap();
                if *fail {
                    *fail = false;
                    return Err(DiagnosticIncident::webos_ws_disconnected(
                        "netinput.pointer.sock",
                        "Simulated pointer socket failure",
                    )
                    .into());
                }
            }
            self.buttons.lock().unwrap().push(button.to_string());
            Ok(())
        }

        async fn send_pointer(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            event: WebOsPointerEvent,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.pointers.lock().unwrap().push(event);
            Ok(())
        }

        async fn media_command(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            cmd: &str,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.media_cmds.lock().unwrap().push(cmd.to_string());
            Ok(())
        }

        async fn insert_text(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            text: &str,
            replace: bool,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.texts.lock().unwrap().push((text.to_string(), replace));
            Ok(())
        }

        async fn delete_characters(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            count: u32,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.buttons.lock().unwrap().push(format!("DEL:{count}"));
            Ok(())
        }

        async fn send_enter_key(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.buttons.lock().unwrap().push("IME_ENTER".to_string());
            Ok(())
        }

        async fn get_foreground_app(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<WebOsForegroundApp, AppError> {
            Self::require_key(cfg)?;
            Ok(WebOsForegroundApp {
                app_id: "com.webos.app.hdmi1".to_string(),
                window_id: None,
                process_id: None,
            })
        }

        async fn get_external_inputs(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<Vec<WebOsExternalInput>, AppError> {
            Self::require_key(cfg)?;
            Ok(vec![WebOsExternalInput {
                id: "HDMI_1".to_string(),
                label: "PS5".to_string(),
                app_id: "com.webos.app.hdmi1".to_string(),
                icon_url: Some("https://192.168.1.120:3001/resources/hdmi1.png".to_string()),
                connected: true,
            }])
        }

        async fn list_launch_points(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<Vec<WebOsLaunchPoint>, AppError> {
            Self::require_key(cfg)?;
            Ok(vec![
                WebOsLaunchPoint {
                    app_id: "com.webos.app.livetv".to_string(),
                    title: "Live TV".to_string(),
                    icon_url: Some("https://192.168.1.120:3001/resources/livetv.png".to_string()),
                    large_icon_url: None,
                    system_app: true,
                    visible: true,
                },
                WebOsLaunchPoint {
                    app_id: "netflix".to_string(),
                    title: "Netflix".to_string(),
                    icon_url: Some("https://192.168.1.120:3001/resources/netflix.png".to_string()),
                    large_icon_url: Some(
                        "https://192.168.1.120:3001/resources/netflix_large.png".to_string(),
                    ),
                    system_app: false,
                    visible: true,
                },
                WebOsLaunchPoint {
                    app_id: "youtube.leanback.v4".to_string(),
                    title: "YouTube".to_string(),
                    icon_url: None,
                    large_icon_url: None,
                    system_app: false,
                    visible: true,
                },
            ])
        }

        async fn switch_input(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            input_id: &str,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.inputs_switched
                .lock()
                .unwrap()
                .push(input_id.to_string());
            Ok(())
        }

        async fn launch_app(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            app_id: &str,
            params: Option<Value>,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.launched
                .lock()
                .unwrap()
                .push((app_id.to_string(), params));
            Ok(())
        }

        async fn get_channels(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
        ) -> Result<Vec<WebOsChannelInfo>, AppError> {
            Self::require_key(cfg)?;
            Ok(vec![WebOsChannelInfo {
                channel_id: Some("ch-2-1".to_string()),
                channel_number: "2.1".to_string(),
                channel_name: "Las Estrellas".to_string(),
                channel_type: Some("air-digital".to_string()),
            }])
        }

        async fn open_channel(
            &self,
            _ip: PrivateIpv4,
            cfg: &LgWebOsConfig,
            channel_number: &str,
        ) -> Result<(), AppError> {
            Self::require_key(cfg)?;
            self.channels_opened
                .lock()
                .unwrap()
                .push(channel_number.to_string());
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

    fn make_test_state() -> (Arc<AppState>, Arc<MockEcp>, Arc<MockFireTv>) {
        let (state, ecp, firetv, _) = make_test_state_with_webos();
        (state, ecp, firetv)
    }

    fn make_test_state_with_webos() -> (Arc<AppState>, Arc<MockEcp>, Arc<MockFireTv>, Arc<MockWebOs>)
    {
        let cfg = AppConfig {
            port: 8090,
            default_roku_ip: Some(PrivateIpv4::parse("192.168.1.100").unwrap()),
            default_roku_mac: Some(MacAddress::parse("aa:bb:cc:dd:ee:ff").unwrap()),
            default_roku_serial: Some("TESTSERIAL01".to_string()),
            data_dir: PathBuf::from("./data"),
            www_dir: PathBuf::from("./www"),
        };
        let ecp = Arc::new(MockEcp::default());
        let firetv = Arc::new(MockFireTv::default());
        let webos = Arc::new(MockWebOs::default());
        let lan: Arc<dyn LanDiscoveryPort> = Arc::new(MockLan);
        let wol: Arc<dyn WolPort> = Arc::new(MockWol);
        let storage: Arc<dyn StoragePort> = Arc::new(MockStorage::default());
        let diagnostics: Arc<dyn DiagnosticsPort> = Arc::new(RcaRecorder::new());
        let state = AppState::with_gateways(
            cfg,
            ecp.clone(),
            firetv.clone(),
            webos.clone(),
            lan,
            wol,
            storage,
            diagnostics,
        );
        (state, ecp, firetv, webos)
    }

    async fn spawn_test_server(state: Arc<AppState>) -> (String, reqwest::Client) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = build_api_router(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let client = reqwest::Client::builder().http1_only().build().unwrap();
        (format!("http://{addr}"), client)
    }

    #[tokio::test]
    async fn health_and_lan_info_and_diagnostics_respond_ok() {
        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        let resp = client.get(format!("{base}/api/health")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["status"], "ok");

        let resp = client
            .get(format!("{base}/api/lan-info"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["url"], "http://192.168.1.50:8090");
        assert!(body["qr_svg"].as_str().unwrap().contains("<svg"));

        let resp = client
            .get(format!("{base}/api/diagnostics"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["rtt_ms"], 4);
        assert_eq!(body["icon_cache_count"], 2);
        assert_eq!(body["device_kind"], "roku_ecp");
        assert_eq!(body["protocol_mode"], "ecp_8060");
        assert_eq!(body["pairing_status"], "not_required");
    }

    #[tokio::test]
    async fn remote_input_rejects_find_remote_and_sends_valid_keys_and_power_off() {
        let (state, ecp, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        let resp = client
            .post(format!("{base}/api/keypress/FindRemote"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "INVALID_REMOTE_KEY");

        let resp = client
            .post(format!("{base}/api/keypress/Up"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = client
            .post(format!("{base}/api/power"))
            .header("content-type", "application/json")
            .body(json!({"action": "off"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let sent = ecp.keypresses.lock().unwrap().clone();
        assert_eq!(sent, vec!["Up", "PowerOff"]);
    }

    #[tokio::test]
    async fn macro_home_screen_guard_blocks_info_macro_on_roku_home() {
        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert!(body["macros"].as_array().unwrap().len() >= 4);

        let resp = client
            .post(format!("{base}/api/macros/picture-night/run"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "MACRO_GUARD_ROKU_HOME");
    }

    #[tokio::test]
    async fn icon_endpoint_preserves_webp_and_png_content_types() {
        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        let resp = client
            .get(format!("{base}/api/icons/837"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["content-type"], "image/webp");

        let resp = client
            .get(format!("{base}/api/icons/tvinput.hdmi2"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["content-type"], "image/png");
    }

    #[tokio::test]
    async fn volume_target_and_sleep_timer_work() {
        let (state, ecp, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        let resp = client
            .post(format!("{base}/api/volume/target"))
            .header("content-type", "application/json")
            .body(json!({"target": 22}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["delta"], 2);
        assert_eq!(
            ecp.keypresses.lock().unwrap().as_slice(),
            &["VolumeUp", "VolumeUp"]
        );

        let resp = client
            .post(format!("{base}/api/sleep-timer"))
            .header("content-type", "application/json")
            .body(json!({"minutes": 15}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["active"], true);
        assert_eq!(body["minutes"], 15);

        let resp = client
            .post(format!("{base}/api/sleep-timer"))
            .header("content-type", "application/json")
            .body(json!({"minutes": 0}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["active"], false);
    }

    #[tokio::test]
    async fn macros_migrate_stale_v1_preserve_builtin_reset_and_delete() {
        use crate::shared::domain::macros::{MacroDefinition, MacroStep};
        use crate::shared::domain::remote_keys::RemoteKey;

        let (state, _, _) = make_test_state();
        // Pre-populate storage with a stale v1 builtin macro (450ms Info delay)
        state
            .storage
            .save_macros(&[MacroDefinition {
                id: "picture-night".to_string(),
                name: "Old Night".to_string(),
                description: "Stale v1".to_string(),
                category: "picture".to_string(),
                builtin: true,
                target_kind: Some(DeviceKind::RokuEcp),
                steps: vec![MacroStep {
                    key: RemoteKey::Info,
                    delay_after_ms: 450,
                    repeat: 1,
                }],
            }])
            .await
            .unwrap();

        let (base, client) = spawn_test_server(state).await;

        // GET /api/macros auto-migrates stale v1 builtin
        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let night = &body["macros"][0];
        assert_eq!(night["id"], "picture-night");
        assert_eq!(night["builtin"], true);
        assert_ne!(night["steps"][0]["delay_ms"], 450);

        // Calibrating a builtin macro preserves builtin=true
        let resp = client
            .post(format!("{base}/api/macros"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": "picture-night",
                    "name": "Brillo Noche Calibrado",
                    "description": "Custom delay",
                    "steps": [{ "key": "Info", "delay_ms": 900, "repeat": 1 }]
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["macro"]["builtin"], true);
        assert_eq!(body["macro"]["steps"][0]["delay_ms"], 900);

        // Create a custom macro
        let resp = client
            .post(format!("{base}/api/macros"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": "my-custom",
                    "name": "Mi Macro",
                    "description": "Custom",
                    "steps": [{ "key": "Home", "delay_ms": 200, "repeat": 1 }]
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["macro"]["builtin"], false);

        // Reset restores builtins and preserves custom macros
        let resp = client
            .post(format!("{base}/api/macros/reset"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let macros = body["macros"].as_array().unwrap();
        assert!(macros
            .iter()
            .any(|m| m["id"] == "my-custom" && m["builtin"] == false));
        assert!(macros
            .iter()
            .any(|m| m["id"] == "picture-night" && m["name"] != "Brillo Noche Calibrado"));

        // Deleting builtin now succeeds (Fase 7.3)
        let resp = client
            .delete(format!("{base}/api/macros/picture-night"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["deleted_id"], "picture-night");

        // Verify deleted builtin stays gone on GET /api/macros
        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert!(!body["macros"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == "picture-night"));

        // Deleting custom succeeds
        let resp = client
            .delete(format!("{base}/api/macros/my-custom"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["deleted_id"], "my-custom");
    }

    #[tokio::test]
    async fn hidden_apps_persist_and_roku_os16_dynamic_menu_triggers_home_guard() {
        let (state, ecp, _) = make_test_state();
        *ecp.active_app.lock().unwrap() = Some(ActiveApp {
            id: Some("562859".to_string()),
            name: "Roku Dynamic Menu".to_string(),
            kind: Some(AppKind::Other("home".to_string())),
            app_type: Some("home".to_string()),
            ui_location: Some("home".to_string()),
        });

        let (base, client) = spawn_test_server(state).await;

        // PUT /api/hidden-apps persists & deduplicates
        let resp = client
            .put(format!("{base}/api/hidden-apps"))
            .header("content-type", "application/json")
            .body(json!({"hidden": ["837", "837", ""]}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(body["hidden"], json!(["837"]));

        // GET /api/apps exposes top-level hidden list and per-app hidden flag
        let resp = client.get(format!("{base}/api/apps")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["hidden"], json!(["837"]));
        let yt = body["apps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "837")
            .unwrap();
        assert_eq!(yt["hidden"], true);

        // Roku OS 16.0.4 Dynamic Menu blocks Info (*) macros with 409
        let resp = client
            .post(format!("{base}/api/macros/picture-night/run"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "MACRO_GUARD_ROKU_HOME");
    }

    #[tokio::test]
    async fn setup_status_scan_save_with_room_and_rfc1918_guard() {
        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        // Initially unconfigured before devices.json exists
        let resp = client
            .get(format!("{base}/api/setup/status"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["configured"], false);

        // Dual scan discovers both Roku TV and Fire TV Stick
        let resp = client
            .post(format!("{base}/api/setup/scan"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let scanned = body["devices"].as_array().unwrap();
        assert!(scanned.iter().any(|d| d["kind"] == "roku_ecp"));
        assert!(scanned.iter().any(|d| d["kind"] == "fire_tv" && d["requires_pin"] == true));

        // Public IP rejected by RFC-1918 guard
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(json!({"ip": "8.8.8.8", "room": "Sala"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "RFC1918_SECURITY_REJECT");

        // Valid private IP + room saves and flips configured = true
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "ip": "192.168.1.100",
                    "mac": "aa:bb:cc:dd:ee:ff",
                    "room": "Recámara principal"
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(body["status"]["configured"], true);
        assert_eq!(body["status"]["room"], "Recámara principal");
    }

    #[tokio::test]
    async fn multi_device_switching_sleep_timer_isolation_and_delete() {
        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        // 1. Save Roku TV in Recámara
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "roku_ecp",
                    "ip": "192.168.1.100",
                    "room": "Recámara"
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let roku_save: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let roku_id = roku_save["active_device_id"].as_str().unwrap().to_string();

        // Arm a 20-minute sleep timer on Roku TV
        let resp = client
            .post(format!("{base}/api/sleep-timer"))
            .header("content-type", "application/json")
            .body(json!({"minutes": 20}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["active"], true);
        assert_eq!(body["device_id"], roku_id);

        // 2. Save Fire TV Stick in Sala (automatically becomes active)
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "fire_tv",
                    "ip": "192.168.1.105",
                    "friendly_name": "Fire TV Stick 4K",
                    "room": "Sala",
                    "firetv_config": {
                        "protocol_mode": "lightning_pin",
                        "client_token": "TOK_SALA",
                        "wall_power_confirmed": true
                    }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ftv_save: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let ftv_id = ftv_save["active_device_id"].as_str().unwrap().to_string();
        assert_ne!(ftv_id, roku_id);

        // GET /api/devices lists both devices with Fire TV active
        let resp = client.get(format!("{base}/api/devices")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["active_device_id"], ftv_id);
        assert_eq!(body["devices"].as_array().unwrap().len(), 2);

        // Fire TV's sleep timer is inactive (isolated from Roku's 20-min timer)
        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["sleep_timer"]["active"], false);

        // Cancelling Fire TV's timer does NOT cancel Roku's timer
        let resp = client
            .post(format!("{base}/api/sleep-timer"))
            .header("content-type", "application/json")
            .body(json!({"minutes": 0}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Switch back to Roku TV -> its 20-min timer is STILL active!
        let resp = client
            .post(format!("{base}/api/devices/{roku_id}/activate"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["active_device_id"], roku_id);

        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["sleep_timer"]["active"], true);
        assert_eq!(body["sleep_timer"]["minutes"], 20);

        // Delete Fire TV device
        let resp = client
            .delete(format!("{base}/api/devices/{ftv_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["deleted_id"], ftv_id);
        assert_eq!(body["devices"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn firetv_pin_flow_capability_guards_and_dispatch() {
        let (state, _, firetv) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        // 1. Display PIN on Fire TV
        let resp = client
            .post(format!("{base}/api/devices/firetv/pin/display"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.105", "friendly_name": "Control TV Hub"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["displayed"], true);
        assert_eq!(*firetv.dial_wakes.lock().unwrap(), 1);

        // 2. Invalid PIN returns 400 FIRETV_PIN_INVALID
        let resp = client
            .post(format!("{base}/api/devices/firetv/pin/verify"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.105", "pin": "9999"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "FIRETV_PIN_INVALID");

        // 3. Valid PIN returns client_token
        let resp = client
            .post(format!("{base}/api/devices/firetv/pin/verify"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.105", "pin": "4321"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["paired"], true);
        let token = body["client_token"].as_str().unwrap().to_string();
        assert_eq!(token, "MOCK_FIRETV_TOKEN_4321");

        // 4. Save Fire TV with paired token (IR-only volume initially)
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "fire_tv",
                    "ip": "192.168.1.105",
                    "room": "Sala",
                    "firetv_config": {
                        "protocol_mode": "lightning_pin",
                        "client_token": token,
                        "adb_enabled": false,
                        "cec_volume_enabled": false,
                        "wall_power_confirmed": true
                    }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let saved: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let ftv_id = saved["active_device_id"].as_str().unwrap().to_string();

        // Diagnostics reflects Fire TV protocol & pairing
        let resp = client
            .get(format!("{base}/api/diagnostics"))
            .send()
            .await
            .unwrap();
        let diag: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(diag["device_kind"], "fire_tv");
        assert_eq!(diag["protocol_mode"], "firetv_lightning_8080");
        assert_eq!(diag["pairing_status"], "paired");

        // Audio returns available:false, mode:"ir_only"
        let resp = client.get(format!("{base}/api/audio")).send().await.unwrap();
        let audio: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(audio["available"], false);
        assert_eq!(audio["mode"], "ir_only");

        // Volume target & step rejected with 409 FIRETV_VOLUME_UNSUPPORTED
        let resp = client
            .post(format!("{base}/api/volume/target"))
            .header("content-type", "application/json")
            .body(json!({"target": 25}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "FIRETV_VOLUME_UNSUPPORTED");

        let resp = client
            .post(format!("{base}/api/volume/step"))
            .header("content-type", "application/json")
            .body(json!({"delta": 1}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);

        // Roku Info (*) macro rejected on Fire TV with 409 FEATURE_UNSUPPORTED_FOR_DEVICE
        let resp = client
            .post(format!("{base}/api/macros/picture-night/run"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "FEATURE_UNSUPPORTED_FOR_DEVICE");

        // Keypress, text, power, apps, icons, tv-channels, deeplink dispatch to Fire TV
        let resp = client
            .post(format!("{base}/api/keypress/Up"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = client
            .post(format!("{base}/api/text"))
            .header("content-type", "application/json")
            .body(json!({"text": "Español ñ"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            firetv.texts.lock().unwrap().as_slice(),
            &["Español ñ"]
        );

        let resp = client.get(format!("{base}/api/apps")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let apps: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(apps["inputs"].as_array().unwrap().len(), 0);
        assert_eq!(apps["apps"].as_array().unwrap().len(), 2);

        // Icon proxy for ftv_com.netflix.ninja works
        let resp = client
            .get(format!("{base}/api/icons/ftv_com.netflix.ninja"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["content-type"], "image/png");

        // TV channels returns empty list on Fire TV
        let resp = client
            .get(format!("{base}/api/tv-channels"))
            .send()
            .await
            .unwrap();
        let ch: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(ch["channels"].as_array().unwrap().len(), 0);

        // Deep link translates YouTube URL to Fire TV YouTube package
        let resp = client
            .post(format!("{base}/api/deeplink"))
            .header("content-type", "application/json")
            .body(json!({"url": "https://youtu.be/dQw4w9WgXcQ"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let dl: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(dl["app_id"], "com.amazon.firetv.youtube");

        // Power on/off dispatches DIAL + home / sleep
        let resp = client
            .post(format!("{base}/api/power"))
            .header("content-type", "application/json")
            .body(json!({"action": "on"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Connect ADB & enable CEC volume -> step/mute now work via ADB keyevents 24/25/164
        let resp = client
            .post(format!("{base}/api/devices/firetv/adb/connect"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.105", "device_id": ftv_id}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": ftv_id,
                    "kind": "fire_tv",
                    "ip": "192.168.1.105",
                    "room": "Sala",
                    "firetv_config": {
                        "protocol_mode": "hybrid",
                        "adb_enabled": true,
                        "adb_authorized": true,
                        "cec_volume_enabled": true,
                        "wall_power_confirmed": true
                    }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = client.get(format!("{base}/api/audio")).send().await.unwrap();
        let audio: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(audio["mode"], "relative_cec_bt");

        let resp = client
            .post(format!("{base}/api/volume/step"))
            .header("content-type", "application/json")
            .body(json!({"delta": 2}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = client
            .post(format!("{base}/api/volume/mute"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        assert_eq!(
            firetv.adb_keyevents.lock().unwrap().as_slice(),
            &[24, 24, 164]
        );
    }

    #[tokio::test]
    async fn webos_scan_dedup_pairing_pointer_ws_audio_apps_icons_and_guards() {
        use futures_util::SinkExt;

        let (state, _, _, webos) = make_test_state_with_webos();
        let (base, client) = spawn_test_server(state).await;

        // 1. Scan discovers LG webOS AND excludes its DIAL IP from Fire TV candidates (no duplicates!)
        let resp = client
            .post(format!("{base}/api/setup/scan"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let scan: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let scanned = scan["devices"].as_array().unwrap();
        let lg_hits: Vec<&Value> = scanned
            .iter()
            .filter(|d| d["ip"] == "192.168.1.120")
            .collect();
        assert_eq!(lg_hits.len(), 1, "LG TV IP must appear exactly once");
        assert_eq!(lg_hits[0]["kind"], "lg_webos");
        assert_eq!(lg_hits[0]["requires_pin"], true);
        assert_eq!(lg_hits[0]["mac"], "aa:bb:cc:dd:ee:03"); // auto-resolved via ARP

        // 2. Pointer & Screen-Off rejected with 409 FEATURE_UNSUPPORTED_FOR_DEVICE while Roku is active
        let resp = client
            .post(format!("{base}/api/pointer"))
            .header("content-type", "application/json")
            .body(json!({"kind": "click"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "FEATURE_UNSUPPORTED_FOR_DEVICE");

        let resp = client
            .post(format!("{base}/api/power/screen"))
            .header("content-type", "application/json")
            .body(json!({"action": "off"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);

        // 3. Pair start (PROMPT) returns client_key + ARP MAC
        let resp = client
            .post(format!("{base}/api/devices/webos/pair/start"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.120", "pairing_type": "prompt"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let pair_res: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(pair_res["paired"], true);
        assert_eq!(pair_res["client_key"], "MOCK_WEBOS_PROMPT_KEY");
        assert_eq!(pair_res["mac"], "aa:bb:cc:dd:ee:03");

        // 4. Pair PIN mode: start awaits PIN, bad PIN -> 400 WEBOS_PIN_INVALID, valid 8-digit PIN -> paired
        let resp = client
            .post(format!("{base}/api/devices/webos/pair/start"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.120", "pairing_type": "pin"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let pin_start: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(pin_start["awaiting_pin"], true);

        let resp = client
            .post(format!("{base}/api/devices/webos/pair/pin"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.120", "pin": "1234"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "WEBOS_PIN_INVALID");

        let resp = client
            .post(format!("{base}/api/devices/webos/pair/pin"))
            .header("content-type", "application/json")
            .body(json!({"ip": "192.168.1.120", "pin": "12345678"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let pin_ok: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(pin_ok["paired"], true);
        let client_key = pin_ok["client_key"].as_str().unwrap().to_string();

        // 5. Save LG webOS device, verify redacted summary, key preservation on edit, and kind overwrite refusal
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "lg_webos",
                    "ip": "192.168.1.120",
                    "friendly_name": "[LG] webOS TV OLED55C3",
                    "model_name": "OLED55C3",
                    "room": "Estudio",
                    "webos_config": {
                        "client_key": client_key,
                        "port": 3001,
                        "use_ssl": true,
                        "pairing_type": "pin"
                    }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let saved: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let webos_id = saved["active_device_id"].as_str().unwrap().to_string();
        assert!(webos_id.starts_with("webos-"));
        assert_eq!(saved["device"]["webos_config"]["client_key"], "***paired***");
        assert_eq!(
            saved["device"]["capabilities"]["supports_pointer_cursor"],
            true
        );
        assert_eq!(
            saved["device"]["capabilities"]["supports_screen_off_audio"],
            true
        );

        // Editing room without resending real client_key preserves paired status
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": webos_id,
                    "kind": "lg_webos",
                    "ip": "192.168.1.120",
                    "room": "Sala Cine",
                    "webos_config": { "client_key": "***paired***", "port": 3001, "use_ssl": true }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Refuses to overwrite LG webOS ID with Roku kind
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": webos_id,
                    "kind": "roku_ecp",
                    "ip": "192.168.1.120",
                    "room": "Sala Cine"
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // 6. Diagnostics reports LG webOS WSS 3001 & paired
        let resp = client
            .get(format!("{base}/api/diagnostics"))
            .send()
            .await
            .unwrap();
        let diag: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(diag["device_kind"], "lg_webos");
        assert_eq!(diag["protocol_mode"], "webos_wss_3001");
        assert_eq!(diag["pairing_status"], "paired");
        assert_eq!(diag["rtt_ms"], 7);

        // 7. Audio: atomic setVolume (0 ramp), step +5 atomic, mute toggle
        let resp = client.get(format!("{base}/api/audio")).send().await.unwrap();
        let audio: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(audio["available"], true);
        assert_eq!(audio["mode"], "absolute");
        assert_eq!(audio["volume"], 20);

        let resp = client
            .post(format!("{base}/api/volume/target"))
            .header("content-type", "application/json")
            .body(json!({"target": 35}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["volume"], 35);
        assert_eq!(body["delta"], 15);

        let resp = client
            .post(format!("{base}/api/volume/step"))
            .header("content-type", "application/json")
            .body(json!({"delta": 5}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["volume"], 40);
        assert_eq!(body["steps_sent"], 1);
        assert_eq!(webos.volumes_set.lock().unwrap().as_slice(), &[35, 40]);

        let resp = client
            .post(format!("{base}/api/volume/mute"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(webos.mutes_set.lock().unwrap().as_slice(), &[true]);

        // 8. Keypresses, Unicode IME text, REST pointer & WS /api/pointer/ws
        for key in ["Up", "Info", "Play", "Play", "Pause", "MediaPlay", "InputHDMI1", "Backspace"] {
            let resp = client
                .post(format!("{base}/api/keypress/{key}"))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "key {key} failed");
        }
        assert_eq!(
            webos.buttons.lock().unwrap().as_slice(),
            &["UP", "MENU", "PAUSE", "PLAY", "PAUSE", "PLAY", "DEL:1"]
        );
        assert_eq!(
            webos.media_cmds.lock().unwrap().as_slice(),
            &["pause", "play", "pause", "play"]
        );
        assert_eq!(webos.inputs_switched.lock().unwrap().as_slice(), &["HDMI_1"]);

        // Pointer-socket fallback: if `MENU` fails on pointer socket, `Info` launches `com.palm.app.settings`
        *webos.fail_next_button.lock().unwrap() = true;
        let resp = client
            .post(format!("{base}/api/keypress/Info"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(webos
            .launched
            .lock()
            .unwrap()
            .iter()
            .any(|(app_id, _)| app_id == "com.palm.app.settings"));

        let resp = client
            .post(format!("{base}/api/text"))
            .header("content-type", "application/json")
            .body(json!({"text": "¿Hola ñandú?", "replace": false}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            webos.texts.lock().unwrap().as_slice(),
            &[("¿Hola ñandú?".to_string(), false)]
        );

        let resp = client
            .post(format!("{base}/api/pointer"))
            .header("content-type", "application/json")
            .body(json!({"kind": "move", "dx": 200.4, "dy": -300.2, "down": false}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Live WebSocket /api/pointer/ws
        let ws_url = format!("{}/api/pointer/ws", base.replacen("http://", "ws://", 1));
        let (mut ws_stream, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        ws_stream
            .send(tokio_tungstenite::tungstenite::Message::text(
                json!({"kind": "click"}).to_string(),
            ))
            .await
            .unwrap();
        ws_stream
            .send(tokio_tungstenite::tungstenite::Message::text(
                json!({"kind": "scroll", "dx": 0, "dy": -2}).to_string(),
            ))
            .await
            .unwrap();
        let _ = ws_stream.close(None).await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let ptrs = webos.pointers.lock().unwrap().clone();
        assert_eq!(
            ptrs,
            vec![
                WebOsPointerEvent::Move {
                    dx: 127.0,
                    dy: -127.0,
                    down: false,
                },
                WebOsPointerEvent::Click,
                WebOsPointerEvent::Scroll { dx: 0.0, dy: -2.0 },
            ]
        );

        // 9. Apps catalog, canonical HDMI/LiveTV inputs, icon proxy, TV channels, launch & deeplink
        let resp = client.get(format!("{base}/api/apps")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let apps: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let inputs = apps["inputs"].as_array().unwrap();
        assert!(inputs
            .iter()
            .any(|i| i["id"] == "com.webos.app.hdmi1" && i["name"] == "HDMI 1 · PS5"));
        assert!(inputs.iter().any(|i| i["id"] == "com.webos.app.livetv"));
        let app_list = apps["apps"].as_array().unwrap();
        assert!(app_list
            .iter()
            .any(|a| a["id"] == "netflix" && a["icon_url"] == "/api/icons/webos_netflix"));

        let resp = client
            .get(format!("{base}/api/icons/webos_netflix"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["content-type"], "image/png");

        let resp = client
            .get(format!("{base}/api/tv-channels"))
            .send()
            .await
            .unwrap();
        let ch: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(ch["channels"][0]["number"], "2.1");

        let resp = client
            .post(format!("{base}/api/launch/com.webos.app.livetv"))
            .header("content-type", "application/json")
            .body(json!({"params": {"ch": "2.1"}}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(webos.channels_opened.lock().unwrap().as_slice(), &["2.1"]);

        let resp = client
            .post(format!("{base}/api/deeplink"))
            .header("content-type", "application/json")
            .body(json!({"url": "https://youtu.be/dQw4w9WgXcQ"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let dl: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(dl["app_id"], "youtube.leanback.v4");

        // 10. Audio-only screen toggle, discrete power off, and Roku macro guard
        let resp = client
            .post(format!("{base}/api/power/screen"))
            .header("content-type", "application/json")
            .body(json!({"action": "off"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["power_mode"], "Headless");

        // Smart wake from Headless turns screen back on in <50ms without WoL
        let resp = client
            .post(format!("{base}/api/power"))
            .header("content-type", "application/json")
            .body(json!({"action": "on"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["woke_via_wol"], false);
        assert_eq!(webos.screen_ops.lock().unwrap().as_slice(), &["off", "on"]);

        let resp = client
            .post(format!("{base}/api/power"))
            .header("content-type", "application/json")
            .body(json!({"action": "off"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(*webos.turn_offs.lock().unwrap(), 1);

        let resp = client
            .post(format!("{base}/api/macros/picture-night/run"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["code"], "FEATURE_UNSUPPORTED_FOR_DEVICE");
    }

    #[tokio::test]
    async fn app_order_put_sort_reset_per_device_isolation_and_setup_save_preservation() {
        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state).await;

        // 1. Save Roku TV in Recámara
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "roku_ecp",
                    "ip": "192.168.1.100",
                    "room": "Recámara"
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let roku_save: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let roku_id = roku_save["active_device_id"].as_str().unwrap().to_string();

        // 2. Save Fire TV in Sala (becomes active, has Netflix & YouTube in MockFireTv)
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "fire_tv",
                    "ip": "192.168.1.105",
                    "room": "Sala",
                    "firetv_config": {
                        "protocol_mode": "lightning_pin",
                        "client_token": "TOK_SALA",
                        "wall_power_confirmed": true
                    }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ftv_save: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let ftv_id = ftv_save["active_device_id"].as_str().unwrap().to_string();

        // 3. PUT /api/apps/order on Fire TV with whitespace, empties, and duplicates
        let resp = client
            .put(format!("{base}/api/apps/order"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "order": [
                        "  com.amazon.firetv.youtube ",
                        "",
                        "com.netflix.ninja",
                        "com.amazon.firetv.youtube"
                    ]
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(
            body["order"],
            json!(["com.amazon.firetv.youtube", "com.netflix.ninja"])
        );

        // 4. GET /api/apps on Fire TV returns YouTube before Netflix + app_order
        let resp = client.get(format!("{base}/api/apps")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(
            body["app_order"],
            json!(["com.amazon.firetv.youtube", "com.netflix.ninja"])
        );
        let app_ids: Vec<&str> = body["apps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        assert_eq!(app_ids, vec!["com.amazon.firetv.youtube", "com.netflix.ninja"]);

        // 5. Per-device isolation: Roku TV still has empty app_order
        let resp = client
            .get(format!("{base}/api/apps?device_id={roku_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["app_order"], json!([]));

        // 6. Updating Fire TV room via POST /api/setup/save preserves app_order
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": ftv_id,
                    "kind": "fire_tv",
                    "ip": "192.168.1.105",
                    "room": "Sala Principal"
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = client.get(format!("{base}/api/apps")).send().await.unwrap();
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(
            body["app_order"],
            json!(["com.amazon.firetv.youtube", "com.netflix.ninja"])
        );

        // 7. Resetting with [] clears app_order and restores A-Z order (Netflix before YouTube)
        let resp = client
            .put(format!("{base}/api/apps/order"))
            .header("content-type", "application/json")
            .body(json!({ "order": [] }).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["order"], json!([]));

        let resp = client.get(format!("{base}/api/apps")).send().await.unwrap();
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["app_order"], json!([]));
        let app_ids: Vec<&str> = body["apps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        assert_eq!(app_ids, vec!["com.netflix.ninja", "com.amazon.firetv.youtube"]);
    }

    #[tokio::test]
    async fn delete_active_device_cancels_controls_switches_and_handles_zero_devices() {
        use tokio_util::sync::CancellationToken;

        let (state, _, _) = make_test_state();
        let mut sse_rx = state.sse_tx.subscribe();
        let (base, client) = spawn_test_server(state.clone()).await;

        // 1. Save Roku TV and Fire TV (Fire TV becomes active)
        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(json!({"kind": "roku_ecp", "ip": "192.168.1.100", "room": "Recámara"}).to_string())
            .send()
            .await
            .unwrap();
        let roku_id = serde_json::from_str::<Value>(&resp.text().await.unwrap()).unwrap()
            ["active_device_id"]
            .as_str()
            .unwrap()
            .to_string();

        let resp = client
            .post(format!("{base}/api/setup/save"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "kind": "fire_tv",
                    "ip": "192.168.1.105",
                    "room": "Sala",
                    "firetv_config": { "client_token": "TOK_SALA" }
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        let ftv_id = serde_json::from_str::<Value>(&resp.text().await.unwrap()).unwrap()
            ["active_device_id"]
            .as_str()
            .unwrap()
            .to_string();

        // Arm sleep timer + simulate active volume_cancel, macro_cancel, and key_hold on active Fire TV
        let _ = client
            .post(format!("{base}/api/sleep-timer"))
            .header("content-type", "application/json")
            .body(json!({"minutes": 15}).to_string())
            .send()
            .await
            .unwrap();

        let vol_tok = CancellationToken::new();
        let mac_tok = CancellationToken::new();
        let hold_tok = CancellationToken::new();
        *state.volume_cancel.lock().await = Some(vol_tok.clone());
        *state.macro_cancel.lock().await = Some(mac_tok.clone());
        *state.running_macro_id.write().await = Some("picture-night".to_string());
        {
            let mut hold = state.key_hold.lock().await;
            hold.device_id = Some(ftv_id.clone());
            hold.held_key = Some(crate::shared::domain::remote_keys::RemoteKey::Down);
            hold.cancel_token = Some(hold_tok.clone());
        }

        // Drain earlier SSE events
        while sse_rx.try_recv().is_ok() {}

        // 2. Delete active Fire TV -> switches to Roku TV and cancels all in-flight controls
        let resp = client
            .delete(format!("{base}/api/devices/{ftv_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["deleted_id"], ftv_id);
        assert_eq!(body["active_device_id"], roku_id);
        assert_eq!(body["devices"].as_array().unwrap().len(), 1);

        assert!(vol_tok.is_cancelled());
        assert!(mac_tok.is_cancelled());
        assert!(hold_tok.is_cancelled());
        assert!(state.running_macro_id.read().await.is_none());
        assert!(state.key_hold.lock().await.held_key.is_none());

        // 3. Delete last remaining device (Roku TV) -> 0 devices, active_device_id: null
        while sse_rx.try_recv().is_ok() {}
        let resp = client
            .delete(format!("{base}/api/devices/{roku_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert_eq!(body["deleted_id"], roku_id);
        assert!(body["active_device_id"].is_null());
        assert!(body["devices"].as_array().unwrap().is_empty());

        // Verify persisted storage has devices: [], active_device_id: None
        let persisted = state.storage.load_devices_file().await.unwrap().unwrap();
        assert!(persisted.devices.is_empty());
        assert_eq!(persisted.active_device_id, None);

        // Verify clean SSE events emitted without panic
        let mut events = Vec::new();
        while let Ok(ev) = sse_rx.try_recv() {
            events.push(ev.event);
        }
        assert!(events.contains(&"devices".to_string()));
        assert!(events.contains(&"state".to_string()));
        assert!(events.contains(&"audio".to_string()));
        assert!(events.contains(&"timer".to_string()));
    }

    #[tokio::test]
    async fn delete_all_macros_respects_empty_list_and_reset_restores_defaults_keeping_custom() {
        use tokio_util::sync::CancellationToken;

        let (state, _, _) = make_test_state();
        let (base, client) = spawn_test_server(state.clone()).await;

        // 1. Seeded macros exist initially
        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let initial_ids: Vec<String> = body["macros"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_string())
            .collect();
        assert!(initial_ids.len() >= 4);

        // Simulate the first builtin macro running when deleted -> cancels token & clears running_macro_id
        let running_tok = CancellationToken::new();
        *state.macro_cancel.lock().await = Some(running_tok.clone());
        *state.running_macro_id.write().await = Some(initial_ids[0].clone());

        // 2. Delete every macro (all builtins)
        for id in &initial_ids {
            let resp = client
                .delete(format!("{base}/api/macros/{id}"))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }
        assert!(running_tok.is_cancelled());
        assert!(state.running_macro_id.read().await.is_none());

        // 3. Subsequent GET /api/macros MUST return [] (no auto-reseed)
        let resp = client.get(format!("{base}/api/macros")).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        assert!(body["macros"].as_array().unwrap().is_empty());

        // 4. Add a custom macro while list is empty
        let resp = client
            .post(format!("{base}/api/macros"))
            .header("content-type", "application/json")
            .body(
                json!({
                    "id": "custom-keep",
                    "name": "Mi Macro Personal",
                    "description": "Debe sobrevivir reset",
                    "steps": [{ "key": "Home", "delay_ms": 100, "repeat": 1 }]
                })
                .to_string(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // 5. POST /api/macros/reset restores all builtins AND keeps custom-keep
        let resp = client
            .post(format!("{base}/api/macros/reset"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&resp.text().await.unwrap()).unwrap();
        let restored = body["macros"].as_array().unwrap();
        assert!(restored.len() > initial_ids.len());
        assert!(restored
            .iter()
            .any(|m| m["id"] == "custom-keep" && m["builtin"] == false));
        for id in &initial_ids {
            assert!(
                restored.iter().any(|m| m["id"] == id.as_str() && m["builtin"] == true),
                "expected builtin {id} to be restored"
            );
        }
    }
}
