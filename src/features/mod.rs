pub mod apps_channels;
pub mod audio;
pub mod diagnostics_rca;
pub mod discovery;
pub mod macros_timers;
pub mod power;
pub mod remote_input;
pub mod telemetry_sse;

use std::sync::Arc;

use axum::Router;
use tower_http::services::ServeDir;

use crate::app_state::AppState;

/// Assembles the full axum 0.8 Router joining all 8 Vertical Slices,
/// spawns the adaptive 0-req-idle `StatePoller`, and serves `www/` as fallback.
pub fn build_router(state: Arc<AppState>) -> Router {
    telemetry_sse::spawn_state_poller(state.clone());
    build_api_router(state.clone()).fallback_service(ServeDir::new(state.config.www_dir.clone()))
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
        DeviceInfo, DeviceKind, EcpSettingMode, MacAddress, PersistedDevice, PersistedDevicesFile,
        PowerMode, PrivateIpv4,
    };
    use crate::shared::infra::rca_recorder::RcaRecorder;
    use crate::shared::ports::{
        AdbKeyPair, DialDeviceDesc, DiagnosticsPort, EcpGateway, FireTvAdbState, FireTvApp,
        FireTvGateway, FireTvStatus, IconAsset, LanDiscoveryPort, StoragePort, WolPort,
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
            Ok(vec![DialDeviceDesc {
                ip: PrivateIpv4::parse("192.168.1.105").unwrap(),
                location_url: "http://192.168.1.105:8009/upnp/dev/abc/desc".to_string(),
                friendly_name: Some("Fire TV Stick 4K".to_string()),
                manufacturer: Some("Amazon".to_string()),
                model_name: Some("AFTKA".to_string()),
                udn: Some("uuid:firetv-mock-01".to_string()),
                wakeup_mac: Some("aa:bb:cc:dd:ee:02".to_string()),
            }])
        }
        async fn arp_lookup_by_mac(
            &self,
            _mac: &MacAddress,
        ) -> Result<Option<PrivateIpv4>, AppError> {
            Ok(None)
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

    fn make_test_state() -> (Arc<AppState>, Arc<MockEcp>, Arc<MockFireTv>) {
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
        let lan: Arc<dyn LanDiscoveryPort> = Arc::new(MockLan);
        let wol: Arc<dyn WolPort> = Arc::new(MockWol);
        let storage: Arc<dyn StoragePort> = Arc::new(MockStorage::default());
        let diagnostics: Arc<dyn DiagnosticsPort> = Arc::new(RcaRecorder::new());
        let state = AppState::new(cfg, ecp.clone(), firetv.clone(), lan, wol, storage, diagnostics);
        (state, ecp, firetv)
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

        // Deleting builtin returns 400
        let resp = client
            .delete(format!("{base}/api/macros/picture-night"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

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
}
