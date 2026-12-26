use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{Client, StatusCode};

use crate::shared::domain::audio_plan::AudioState;
use crate::shared::domain::catalog::{ActiveApp, AppInfo, AppKind, InputNormalizer, TvChannel};
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{DeviceInfo, EcpSettingMode, PowerMode, PrivateIpv4};
use crate::shared::ports::{EcpGateway, IconAsset};

pub struct ReqwestEcpGateway {
    client: Client,
}

impl ReqwestEcpGateway {
    pub fn new() -> Result<Self, AppError> {
        let client = Client::builder()
            .http1_only()
            .redirect(reqwest::redirect::Policy::none())
            .pool_max_idle_per_host(4)
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(4))
            .build()
            .map_err(|e| {
                AppError::from(DiagnosticIncident::ecp_request_failed(
                    "http_client_init",
                    e.to_string(),
                ))
            })?;
        Ok(Self { client })
    }

    async fn get_text(&self, ip: PrivateIpv4, path: &str) -> Result<String, AppError> {
        let url = format!("http://{ip}:8060{path}");
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::from(DiagnosticIncident::ecp_request_failed(&url, e.to_string())))?;

        if resp.status() == StatusCode::FORBIDDEN {
            return Err(DiagnosticIncident::ecp_permission_limited(format!(
                "HTTP 403 Forbidden en GET {url}"
            ))
            .into());
        }
        if !resp.status().is_success() {
            return Err(DiagnosticIncident::ecp_request_failed(
                &url,
                format!("HTTP {}", resp.status().as_u16()),
            )
            .into());
        }

        resp.text()
            .await
            .map_err(|e| AppError::from(DiagnosticIncident::ecp_request_failed(&url, e.to_string())))
    }

    async fn post_empty(&self, ip: PrivateIpv4, path: &str) -> Result<(), AppError> {
        let url = format!("http://{ip}:8060{path}");
        let resp = self
            .client
            .post(&url)
            .header(CONTENT_LENGTH, "0")
            .body("")
            .send()
            .await
            .map_err(|e| AppError::from(DiagnosticIncident::ecp_request_failed(&url, e.to_string())))?;

        if resp.status() == StatusCode::FORBIDDEN {
            return Err(DiagnosticIncident::ecp_permission_limited(format!(
                "HTTP 403 Forbidden en POST {url}"
            ))
            .into());
        }
        if !resp.status().is_success() {
            return Err(DiagnosticIncident::ecp_request_failed(
                &url,
                format!("HTTP {}", resp.status().as_u16()),
            )
            .into());
        }
        Ok(())
    }
}

#[async_trait]
impl EcpGateway for ReqwestEcpGateway {
    async fn get_device_info(&self, ip: PrivateIpv4) -> Result<DeviceInfo, AppError> {
        let xml = self.get_text(ip, "/query/device-info").await?;
        parse_device_info_xml(ip, &xml)
    }

    async fn get_active_app(&self, ip: PrivateIpv4) -> Result<ActiveApp, AppError> {
        let xml = self.get_text(ip, "/query/active-app").await?;
        parse_active_app_xml(&xml)
    }

    async fn get_apps(&self, ip: PrivateIpv4) -> Result<Vec<AppInfo>, AppError> {
        let xml = self.get_text(ip, "/query/apps").await?;
        parse_apps_xml(&xml)
    }

    async fn get_audio_device(&self, ip: PrivateIpv4) -> Result<AudioState, AppError> {
        let xml = self.get_text(ip, "/query/audio-device").await?;
        parse_audio_device_xml(&xml)
    }

    async fn get_tv_channels(&self, ip: PrivateIpv4) -> Result<Vec<TvChannel>, AppError> {
        let xml = self.get_text(ip, "/query/tv-channels").await?;
        parse_tv_channels_xml(&xml)
    }

    async fn get_app_icon(&self, ip: PrivateIpv4, app_id: &str) -> Result<IconAsset, AppError> {
        let url = format!("http://{ip}:8060/query/icon/{app_id}");
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| AppError::from(DiagnosticIncident::ecp_request_failed(&url, e.to_string())))?;

        if resp.status() == StatusCode::FORBIDDEN {
            return Err(DiagnosticIncident::ecp_permission_limited(format!(
                "HTTP 403 Forbidden en GET {url}"
            ))
            .into());
        }
        if !resp.status().is_success() {
            return Err(DiagnosticIncident::ecp_request_failed(
                &url,
                format!("HTTP {}", resp.status().as_u16()),
            )
            .into());
        }

        let header_ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| AppError::from(DiagnosticIncident::ecp_request_failed(&url, e.to_string())))?
            .to_vec();

        let content_type = header_ct
            .filter(|ct| !ct.is_empty() && ct != "application/octet-stream")
            .unwrap_or_else(|| sniff_image_content_type(&bytes).to_string());

        Ok(IconAsset {
            bytes,
            content_type,
        })
    }

    async fn keypress(&self, ip: PrivateIpv4, key: &str) -> Result<(), AppError> {
        self.post_empty(ip, &format!("/keypress/{key}")).await
    }

    async fn keydown(&self, ip: PrivateIpv4, key: &str) -> Result<(), AppError> {
        self.post_empty(ip, &format!("/keydown/{key}")).await
    }

    async fn keyup(&self, ip: PrivateIpv4, key: &str) -> Result<(), AppError> {
        self.post_empty(ip, &format!("/keyup/{key}")).await
    }

    async fn launch_app(
        &self,
        ip: PrivateIpv4,
        app_id: &str,
        params: &[(String, String)],
    ) -> Result<(), AppError> {
        let mut path = format!("/launch/{app_id}");
        if !params.is_empty() {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in params {
                serializer.append_pair(k, v);
            }
            path.push('?');
            path.push_str(&serializer.finish());
        }
        self.post_empty(ip, &path).await
    }

    async fn probe_rtt_ms(&self, ip: PrivateIpv4) -> Result<u64, AppError> {
        let start = Instant::now();
        let _ = self.get_text(ip, "/query/device-info").await?;
        Ok(start.elapsed().as_millis() as u64)
    }
}

fn sniff_image_content_type(bytes: &[u8]) -> &'static str {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        "image/png"
    } else if bytes.len() >= 3 && &bytes[0..3] == b"\xFF\xD8\xFF" {
        "image/jpeg"
    } else {
        "image/png"
    }
}

fn child_text(doc: &roxmltree::Document<'_>, tag: &str) -> Option<String> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn parse_device_info_xml(ip: PrivateIpv4, xml: &str) -> Result<DeviceInfo, AppError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| {
        AppError::from(DiagnosticIncident::ecp_xml_parse_error(
            "/query/device-info",
            e.to_string(),
        ))
    })?;

    let serial_number = child_text(&doc, "serial-number").unwrap_or_default();
    let mac_address = child_text(&doc, "wifi-mac").or_else(|| child_text(&doc, "ethernet-mac"));
    let friendly_device_name = child_text(&doc, "friendly-device-name")
        .or_else(|| child_text(&doc, "user-device-name"))
        .unwrap_or_else(|| "Roku TV".to_string());
    let model_name = child_text(&doc, "model-name").unwrap_or_else(|| "Roku TV".to_string());
    let model_number = child_text(&doc, "model-number").unwrap_or_default();
    let software_version = child_text(&doc, "software-version").unwrap_or_default();
    let power_mode = PowerMode::parse(&child_text(&doc, "power-mode").unwrap_or_default());
    let ecp_setting_mode =
        EcpSettingMode::parse(&child_text(&doc, "ecp-setting-mode").unwrap_or_else(|| "permissive".to_string()));
    let supports_wake_on_wlan = child_text(&doc, "supports-wake-on-wlan")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let supports_warm_standby = child_text(&doc, "supports-warm-standby")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let network_name = child_text(&doc, "network-name");

    Ok(DeviceInfo {
        ip,
        serial_number,
        mac_address,
        friendly_device_name,
        model_name,
        model_number,
        software_version,
        power_mode,
        ecp_setting_mode,
        supports_wake_on_wlan,
        supports_warm_standby,
        network_name,
    })
}

pub fn parse_active_app_xml(xml: &str) -> Result<ActiveApp, AppError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| {
        AppError::from(DiagnosticIncident::ecp_xml_parse_error(
            "/query/active-app",
            e.to_string(),
        ))
    })?;

    let app_node = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "app")
        .ok_or_else(|| {
            AppError::from(DiagnosticIncident::ecp_xml_parse_error(
                "/query/active-app",
                "Falta elemento <app> en XML.",
            ))
        })?;

    let id = app_node
        .attribute("id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let app_type = app_node
        .attribute("type")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let ui_location = app_node
        .attribute("ui-location")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let kind = app_type.as_deref().map(|t| AppKind::parse(Some(t)));
    let raw_name = app_node.text().unwrap_or("Roku");
    let name = match (&id, &kind) {
        (Some(app_id), Some(app_kind)) => InputNormalizer::normalize_name(app_id, app_kind, raw_name),
        _ => InputNormalizer::clean_whitespace(raw_name),
    };

    Ok(ActiveApp {
        id,
        name,
        kind,
        app_type,
        ui_location,
    })
}

pub fn parse_apps_xml(xml: &str) -> Result<Vec<AppInfo>, AppError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| {
        AppError::from(DiagnosticIncident::ecp_xml_parse_error(
            "/query/apps",
            e.to_string(),
        ))
    })?;

    let mut apps = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "app")
    {
        let Some(id) = node.attribute("id").map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let kind = AppKind::parse(node.attribute("type"));
        let version = node.attribute("version").map(|s| s.trim().to_string());
        let raw_name = node.text().unwrap_or_default().to_string();
        apps.push(InputNormalizer::build_app_info(
            id.to_string(),
            raw_name,
            kind,
            version,
        ));
    }
    Ok(apps)
}

pub fn parse_audio_device_xml(xml: &str) -> Result<AudioState, AppError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| {
        AppError::from(DiagnosticIncident::ecp_xml_parse_error(
            "/query/audio-device",
            e.to_string(),
        ))
    })?;

    let root = doc.root_element();
    let volume_str = child_text(&doc, "volume")
        .or_else(|| root.attribute("volume").map(str::to_string))
        .unwrap_or_else(|| "0".to_string());
    let volume = volume_str
        .trim()
        .parse::<u8>()
        .unwrap_or(0)
        .min(100);

    let muted_str = child_text(&doc, "muted")
        .or_else(|| root.attribute("muted").map(str::to_string))
        .unwrap_or_else(|| "false".to_string());
    let muted = muted_str.trim().eq_ignore_ascii_case("true");

    let global_muted = child_text(&doc, "global-muted")
        .or_else(|| root.attribute("global-muted").map(str::to_string))
        .map(|v| v.trim().eq_ignore_ascii_case("true"));

    let audio_device_name = child_text(&doc, "name")
        .or_else(|| child_text(&doc, "type"))
        .or_else(|| root.attribute("name").map(str::to_string));

    Ok(AudioState {
        volume,
        muted,
        audio_device_name,
        global_muted,
    })
}

pub fn parse_tv_channels_xml(xml: &str) -> Result<Vec<TvChannel>, AppError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| {
        AppError::from(DiagnosticIncident::ecp_xml_parse_error(
            "/query/tv-channels",
            e.to_string(),
        ))
    })?;

    let mut channels = Vec::new();
    for ch in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "channel")
    {
        let get = |tag: &str| -> Option<String> {
            ch.children()
                .find(|c| c.is_element() && c.tag_name().name() == tag)
                .and_then(|c| c.text())
                .map(InputNormalizer::clean_whitespace)
                .filter(|s| !s.is_empty())
        };

        let Some(number) = get("number") else {
            continue;
        };
        let name = get("name").unwrap_or_else(|| format!("Canal {number}"));
        let channel_type = get("type");
        let user_hidden = get("user-hidden").is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let user_favorite = get("user-favorite").is_some_and(|v| v.eq_ignore_ascii_case("true"));

        channels.push(TvChannel {
            number,
            name,
            channel_type,
            user_hidden,
            user_favorite,
        });
    }

    Ok(channels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hisense_device_info_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" ?>
        <device-info>
            <serial-number>TESTSERIAL01</serial-number>
            <wifi-mac>aa:bb:cc:dd:ee:ff</wifi-mac>
            <friendly-device-name>Cuarto de estar</friendly-device-name>
            <model-name>40" Hisense Roku TV</model-name>
            <model-number>8216X</model-number>
            <software-version>16.0.4</software-version>
            <power-mode>PowerOn</power-mode>
            <ecp-setting-mode>permissive</ecp-setting-mode>
            <supports-wake-on-wlan>true</supports-wake-on-wlan>
            <supports-warm-standby>true</supports-warm-standby>
            <network-name>HomeWiFi_5G</network-name>
        </device-info>"#;

        let ip = PrivateIpv4::parse("192.168.1.100").unwrap();
        let info = parse_device_info_xml(ip, xml).unwrap();
        assert_eq!(info.serial_number, "TESTSERIAL01");
        assert_eq!(info.ecp_setting_mode, EcpSettingMode::Permissive);
        assert!(info.supports_wake_on_wlan);
        assert!(info.power_mode.is_on());
    }

    #[test]
    fn parses_apps_audio_and_tv_channels_xml() {
        let apps_xml = r#"<apps>
            <app id="tvinput.hdmi2" type="tvin" version="1.0">Amazon&#160;Fire T</app>
            <app id="837" type="appl" version="2.24">YouTube</app>
        </apps>"#;
        let apps = parse_apps_xml(apps_xml).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name, "HDMI 2 · Amazon Fire T");
        assert_eq!(apps[1].name, "YouTube");

        let audio_xml = r#"<audio-device>
            <global-muted>false</global-muted>
            <volume>24</volume>
            <muted>false</muted>
            <name>TV Speakers</name>
        </audio-device>"#;
        let audio = parse_audio_device_xml(audio_xml).unwrap();
        assert_eq!(audio.volume, 24);
        assert!(!audio.muted);

        let ch_xml = r#"<tv-channels>
            <channel>
                <number>2.1</number>
                <name>Las Estrellas</name>
                <type>air-digital</type>
                <user-hidden>false</user-hidden>
                <user-favorite>true</user-favorite>
            </channel>
        </tv-channels>"#;
        let channels = parse_tv_channels_xml(ch_xml).unwrap();
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].number, "2.1");
        assert!(channels[0].user_favorite);
    }

    #[test]
    fn parses_roku_os16_dynamic_menu_home_active_app_xml() {
        let xml = r#"<active-app><app id="562859" type="home" version="26.40.12" ui-location="home">Roku Dynamic Menu</app></active-app>"#;
        let active = parse_active_app_xml(xml).unwrap();
        assert_eq!(active.id.as_deref(), Some("562859"));
        assert_eq!(active.app_type.as_deref(), Some("home"));
        assert_eq!(active.ui_location.as_deref(), Some("home"));
        assert_eq!(active.name, "Roku Dynamic Menu");
        assert!(active.is_roku_home());

        let hdmi_xml = r#"<active-app><app id="tvinput.hdmi2" type="tvin" version="1.0.0" ui-location="tvinput.hdmi2">Amazon Fire T</app></active-app>"#;
        let hdmi = parse_active_app_xml(hdmi_xml).unwrap();
        assert!(!hdmi.is_roku_home());
        assert_eq!(hdmi.name, "HDMI 2 · Amazon Fire T");
    }
}
