use std::net::{SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH, CONTENT_TYPE, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde_json::json;
use tokio::net::TcpStream;

use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::PrivateIpv4;
use crate::shared::infra::firetv_adb::PureRustAdbAdapter;
use crate::shared::ports::{AdbKeyPair, FireTvAdbState, FireTvApp, FireTvGateway, FireTvStatus, IconAsset};

pub const FIRETV_API_KEY: &str = "0987654321";
pub const FIRETV_USER_AGENT: &str = "okhttp/4.10.0";
pub const FIRETV_DIAL_PORT: u16 = 8009;
pub const FIRETV_LIGHTNING_PORT: u16 = 8080;
pub const FIRETV_ADB_PORT: u16 = 5555;

/// Fire TV Companion ("Lightning" DIAL `:8009` + HTTPS `:8080`) + Pure-Rust ADB `:5555` gateway.
///
/// The permissive self-signed TLS client is strictly encapsulated here and ONLY accepts
/// `PrivateIpv4` (RFC-1918 validated) targets to prevent SSRF or public-internet MITM.
pub struct FireTvLightningGateway {
    dial_client: Client,
    tls_client: Client,
    adb: PureRustAdbAdapter,
}

impl FireTvLightningGateway {
    pub fn new() -> Result<Self, AppError> {
        let dial_client = Client::builder()
            .http1_only()
            .redirect(reqwest::redirect::Policy::none())
            .pool_max_idle_per_host(2)
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(4))
            .build()
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(
                    "firetv_dial_client_init",
                    e.to_string(),
                ))
            })?;

        let tls_client = Client::builder()
            .http1_only()
            .redirect(reqwest::redirect::Policy::none())
            .pool_max_idle_per_host(4)
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .build()
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(
                    "firetv_tls_client_init",
                    e.to_string(),
                ))
            })?;

        Ok(Self {
            dial_client,
            tls_client,
            adb: PureRustAdbAdapter::new(),
        })
    }

    fn lightning_headers(token: Option<&str>) -> Result<HeaderMap, AppError> {
        let mut headers = HeaderMap::new();
        headers.insert("X-Api-Key", HeaderValue::from_static(FIRETV_API_KEY));
        headers.insert(USER_AGENT, HeaderValue::from_static(FIRETV_USER_AGENT));
        if let Some(tok) = token {
            let trimmed = tok.trim();
            if trimmed.is_empty() {
                return Err(DiagnosticIncident::firetv_pin_required(
                    "X-Client-Token vacío o no configurado.",
                )
                .into());
            }
            let val = HeaderValue::from_str(trimmed).map_err(|_| {
                AppError::from(DiagnosticIncident::firetv_pin_required(
                    "X-Client-Token contiene caracteres inválidos.",
                ))
            })?;
            headers.insert("X-Client-Token", val);
        }
        Ok(headers)
    }

    fn base_https(ip: PrivateIpv4) -> String {
        format!("https://{ip}:{FIRETV_LIGHTNING_PORT}")
    }

    fn map_lightning_status(url: &str, status: StatusCode) -> Result<(), AppError> {
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(DiagnosticIncident::firetv_pin_required(format!(
                "HTTP {} en {url}",
                status.as_u16()
            ))
            .into());
        }
        if !status.is_success() {
            return Err(DiagnosticIncident::firetv_request_failed(
                url,
                format!("HTTP {}", status.as_u16()),
            )
            .into());
        }
        Ok(())
    }

    async fn post_empty_url(
        &self,
        url: &str,
        token: Option<&str>,
    ) -> Result<(), AppError> {
        let headers = Self::lightning_headers(token)?;
        // Critical anti-HTTP 500 rule on Fire OS: strictly empty body + Content-Length: 0.
        let resp = self
            .tls_client
            .post(url)
            .headers(headers)
            .header(CONTENT_LENGTH, "0")
            .body("")
            .send()
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(url, e.to_string()))
            })?;
        Self::map_lightning_status(url, resp.status())
    }

    async fn post_json_url(
        &self,
        url: &str,
        token: Option<&str>,
        payload: &serde_json::Value,
    ) -> Result<(StatusCode, String), AppError> {
        let headers = Self::lightning_headers(token)?;
        let resp = self
            .tls_client
            .post(url)
            .headers(headers)
            .json(payload)
            .send()
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(url, e.to_string()))
            })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Ok((status, body))
    }

    async fn get_json_url(
        &self,
        url: &str,
        token: &str,
    ) -> Result<(String, u64), AppError> {
        let headers = Self::lightning_headers(Some(token))?;
        let started = Instant::now();
        let resp = self
            .tls_client
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(url, e.to_string()))
            })?;
        let rtt_ms = started.elapsed().as_millis() as u64;
        Self::map_lightning_status(url, resp.status())?;
        let body = resp.text().await.map_err(|e| {
            AppError::from(DiagnosticIncident::firetv_request_failed(url, e.to_string()))
        })?;
        Ok((body, rtt_ms))
    }
}

#[async_trait]
impl FireTvGateway for FireTvLightningGateway {
    async fn wake_dial(&self, ip: PrivateIpv4) -> Result<(), AppError> {
        let url = format!("http://{ip}:{FIRETV_DIAL_PORT}/apps/FireTVRemote");
        let resp = self
            .dial_client
            .post(&url)
            .header(CONTENT_LENGTH, "0")
            .body("")
            .send()
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::firetv_request_failed(&url, e.to_string()))
            })?;
        // DIAL returns 200, 201, or 204 when waking/launching FireTVRemote
        if !resp.status().is_success() {
            return Err(DiagnosticIncident::firetv_request_failed(
                &url,
                format!("DIAL HTTP {}", resp.status().as_u16()),
            )
            .into());
        }
        Ok(())
    }

    async fn pin_display(&self, ip: PrivateIpv4, friendly_name: &str) -> Result<(), AppError> {
        // Best-effort DIAL wake before requesting PIN display
        let _ = self.wake_dial(ip).await;
        let url = format!("{}/v1/FireTV/pin/display", Self::base_https(ip));
        let payload = json!({ "friendlyName": friendly_name });
        let (status, body) = self.post_json_url(&url, None, &payload).await?;
        if !status.is_success() {
            return Err(DiagnosticIncident::firetv_request_failed(
                &url,
                format!("HTTP {}: {}", status.as_u16(), body),
            )
            .into());
        }
        Ok(())
    }

    async fn pin_verify(&self, ip: PrivateIpv4, pin: &str) -> Result<String, AppError> {
        let trimmed_pin = pin.trim();
        if trimmed_pin.len() != 4 || !trimmed_pin.chars().all(|c| c.is_ascii_digit()) {
            return Err(DiagnosticIncident::firetv_pin_invalid(
                "El PIN debe contener exactamente 4 dígitos numéricos.",
            )
            .into());
        }
        let url = format!("{}/v1/FireTV/pin/verify", Self::base_https(ip));
        let payload = json!({ "pin": trimmed_pin });
        let (status, body) = self.post_json_url(&url, None, &payload).await?;
        if status == StatusCode::BAD_REQUEST
            || status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
        {
            return Err(DiagnosticIncident::firetv_pin_invalid(format!(
                "Fire TV rechazó el PIN (HTTP {}).",
                status.as_u16()
            ))
            .into());
        }
        if !status.is_success() {
            return Err(DiagnosticIncident::firetv_request_failed(
                &url,
                format!("HTTP {}: {}", status.as_u16(), body),
            )
            .into());
        }
        parse_pin_verify_token(&body)
    }

    async fn get_status(&self, ip: PrivateIpv4, token: &str) -> Result<FireTvStatus, AppError> {
        let url = format!("{}/v1/FireTV/status", Self::base_https(ip));
        let (body, rtt_ms) = self.get_json_url(&url, token).await?;
        Ok(parse_status_json(&body, rtt_ms))
    }

    async fn send_action(
        &self,
        ip: PrivateIpv4,
        token: &str,
        action: &str,
    ) -> Result<(), AppError> {
        let url = format!("{}/v1/FireTV?action={action}", Self::base_https(ip));
        self.post_empty_url(&url, Some(token)).await
    }

    async fn send_key_action(
        &self,
        ip: PrivateIpv4,
        token: &str,
        action: &str,
        key_action_type: &str,
    ) -> Result<(), AppError> {
        let url = format!("{}/v1/FireTV?action={action}", Self::base_https(ip));
        let payload = json!({
            "keyAction": {
                "keyActionType": key_action_type
            }
        });
        let (status, _) = self.post_json_url(&url, Some(token), &payload).await?;
        Self::map_lightning_status(&url, status)
    }

    async fn media_play(&self, ip: PrivateIpv4, token: &str) -> Result<(), AppError> {
        let url = format!("{}/v1/media?action=play", Self::base_https(ip));
        self.post_empty_url(&url, Some(token)).await
    }

    async fn media_scan(
        &self,
        ip: PrivateIpv4,
        token: &str,
        direction: &str,
        duration_secs: u32,
        speed: u32,
    ) -> Result<(), AppError> {
        let url = format!("{}/v1/media?action=scan", Self::base_https(ip));
        let payload = json!({
            "direction": direction,
            "durationInSeconds": duration_secs.to_string(),
            "speed": speed.to_string()
        });
        let (status, _) = self.post_json_url(&url, Some(token), &payload).await?;
        Self::map_lightning_status(&url, status)
    }

    async fn get_apps(&self, ip: PrivateIpv4, token: &str) -> Result<Vec<FireTvApp>, AppError> {
        let url = format!("{}/v1/FireTV/appsV2", Self::base_https(ip));
        let (body, _) = self.get_json_url(&url, token).await?;
        Ok(parse_apps_v2_json(&body))
    }

    async fn launch_app(
        &self,
        ip: PrivateIpv4,
        token: &str,
        package_name: &str,
    ) -> Result<(), AppError> {
        if package_name.is_empty()
            || package_name.contains("..")
            || !package_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(DiagnosticIncident::invalid_request(
                format!("Paquete Fire TV inválido: '{package_name}'"),
                "Usa un identificador de paquete válido.",
            )
            .into());
        }
        let url = format!("{}/v1/FireTV/app/{package_name}", Self::base_https(ip));
        self.post_empty_url(&url, Some(token)).await
    }

    async fn send_keyboard_text(
        &self,
        ip: PrivateIpv4,
        token: &str,
        text: &str,
    ) -> Result<(), AppError> {
        let url = format!("{}/v1/FireTV/keyboard", Self::base_https(ip));
        let payload = json!({ "text": text });
        let (status, _) = self.post_json_url(&url, Some(token), &payload).await?;
        if status == StatusCode::NOT_FOUND || status == StatusCode::METHOD_NOT_ALLOWED {
            let fallback_url = format!("{}/v1/FireTV/text", Self::base_https(ip));
            let (fb_status, _) = self.post_json_url(&fallback_url, Some(token), &payload).await?;
            return Self::map_lightning_status(&fallback_url, fb_status);
        }
        Self::map_lightning_status(&url, status)
    }

    async fn download_icon(
        &self,
        ip: PrivateIpv4,
        token: Option<&str>,
        icon_uri: &str,
    ) -> Result<IconAsset, AppError> {
        let resolved_url = if icon_uri.starts_with('/') {
            format!("{}{}", Self::base_https(ip), icon_uri)
        } else {
            icon_uri.to_string()
        };

        let parsed = url::Url::parse(&resolved_url).map_err(|e| {
            AppError::from(DiagnosticIncident::firetv_request_failed(
                icon_uri,
                format!("URI de icono inválida: {e}"),
            ))
        })?;
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(DiagnosticIncident::rfc1918_security_reject(icon_uri).into());
        }

        let is_local_https = match parsed.host() {
            Some(url::Host::Ipv4(v4)) => {
                PrivateIpv4::new(v4)?;
                parsed.scheme().eq_ignore_ascii_case("https")
                    && v4 == ip.inner()
                    && parsed.port_or_known_default() == Some(FIRETV_LIGHTNING_PORT)
            }
            Some(url::Host::Domain(domain)) => {
                let lower = domain.to_ascii_lowercase();
                let allowed_cdn = lower == "media-amazon.com"
                    || lower.ends_with(".media-amazon.com")
                    || lower == "ssl-images-amazon.com"
                    || lower.ends_with(".ssl-images-amazon.com")
                    || lower == "images-amazon.com"
                    || lower.ends_with(".images-amazon.com");
                if !parsed.scheme().eq_ignore_ascii_case("https") || !allowed_cdn {
                    return Err(DiagnosticIncident::rfc1918_security_reject(icon_uri).into());
                }
                false
            }
            _ => {
                return Err(DiagnosticIncident::rfc1918_security_reject(icon_uri).into());
            }
        };

        let mut req = if is_local_https {
            let mut r = self.tls_client.get(parsed.as_str());
            if let Ok(headers) = Self::lightning_headers(token) {
                r = r.headers(headers);
            }
            r
        } else {
            self.dial_client.get(parsed.as_str())
        };
        req = req.header(USER_AGENT, FIRETV_USER_AGENT);

        let resp = req.send().await.map_err(|e| {
            AppError::from(DiagnosticIncident::firetv_request_failed(
                &resolved_url,
                e.to_string(),
            ))
        })?;
        if !resp.status().is_success() {
            return Err(DiagnosticIncident::firetv_request_failed(
                &resolved_url,
                format!("HTTP {} descargando icono Fire TV", resp.status().as_u16()),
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
            AppError::from(DiagnosticIncident::firetv_request_failed(
                &resolved_url,
                e.to_string(),
            ))
        })?;
        Ok(IconAsset {
            bytes: bytes.to_vec(),
            content_type,
        })
    }

    async fn probe_reachable(&self, ip: PrivateIpv4, timeout_ms: u64) -> bool {
        let timeout = Duration::from_millis(timeout_ms);
        for port in [FIRETV_LIGHTNING_PORT, FIRETV_DIAL_PORT, FIRETV_ADB_PORT] {
            let addr = SocketAddr::V4(SocketAddrV4::new(ip.inner(), port));
            if matches!(tokio::time::timeout(timeout, TcpStream::connect(addr)).await, Ok(Ok(_))) {
                return true;
            }
        }
        false
    }

    async fn adb_connect(&self, ip: PrivateIpv4, keys: &AdbKeyPair) -> Result<(), AppError> {
        self.adb.connect_and_verify(ip, keys).await
    }

    async fn adb_keyevent(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        keycode: u32,
    ) -> Result<(), AppError> {
        self.adb.keyevent(ip, keys, keycode).await
    }

    async fn adb_input_text(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        text: &str,
    ) -> Result<(), AppError> {
        self.adb.input_text(ip, keys, text).await
    }

    async fn adb_launch_view_uri(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        uri: &str,
    ) -> Result<(), AppError> {
        self.adb.launch_view_uri(ip, keys, uri).await
    }

    async fn adb_launch_package(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
        package_name: &str,
    ) -> Result<(), AppError> {
        self.adb.launch_package(ip, keys, package_name).await
    }

    async fn adb_dumpsys_state(
        &self,
        ip: PrivateIpv4,
        keys: &AdbKeyPair,
    ) -> Result<FireTvAdbState, AppError> {
        self.adb.dumpsys_state(ip, keys).await
    }
}

pub fn parse_pin_verify_token(body: &str) -> Result<String, AppError> {
    let val: serde_json::Value = serde_json::from_str(body).map_err(|_| {
        AppError::from(DiagnosticIncident::firetv_pin_invalid(
            "Respuesta inesperada al verificar PIN en Fire TV.",
        ))
    })?;
    let token = val
        .get("description")
        .or_else(|| val.get("clientToken"))
        .or_else(|| val.get("token"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match token {
        Some(t) => Ok(t.to_string()),
        None => Err(DiagnosticIncident::firetv_pin_invalid(
            "El Fire TV devolvió un token vacío; el PIN pudo haber expirado.",
        )
        .into()),
    }
}

pub fn parse_status_json(body: &str, rtt_ms: u64) -> FireTvStatus {
    let val: serde_json::Value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
    FireTvStatus {
        os_version: val
            .get("osVersion")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        platform_type: val
            .get("platformType")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        turnstile_version: val
            .get("turnstileVersion")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        rtt_ms,
    }
}

pub fn parse_apps_v2_json(body: &str) -> Vec<FireTvApp> {
    let val: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let arr = val
        .as_array()
        .or_else(|| val.get("apps").and_then(|a| a.as_array()));
    let Some(items) = arr else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| {
            let pkg = item
                .get("packageName")
                .or_else(|| item.get("appId"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let name = item
                .get("appName")
                .or_else(|| item.get("name"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(pkg);
            let icon = item
                .get("tvIconArt")
                .or_else(|| item.get("iconArtUri"))
                .or_else(|| item.get("iconUrl"))
                .or_else(|| item.get("iconUri"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            Some(FireTvApp {
                package_name: pkg.to_string(),
                app_name: name.to_string(),
                icon_art_uri: icon,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::rca::RootCauseCode;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn rfc1918_guard_blocks_public_and_loopback_before_socket() {
        for bad in ["8.8.8.8", "127.0.0.1", "169.254.1.2"] {
            let err = PrivateIpv4::parse(bad).unwrap_err();
            assert_eq!(err.incident().code, RootCauseCode::Rfc1918SecurityReject);
        }
    }

    #[test]
    fn parses_pin_verify_status_and_apps_v2() {
        let tok = parse_pin_verify_token(r#"{"description":"TOKEN_ABC_123"}"#).unwrap();
        assert_eq!(tok, "TOKEN_ABC_123");

        let err = parse_pin_verify_token(r#"{"description":""}"#).unwrap_err();
        assert_eq!(err.incident().code, RootCauseCode::FireTvPinInvalid);

        let st = parse_status_json(
            r#"{"osVersion":"Fire OS 8.1.1.0","platformType":"AFTKA","turnstileVersion":"1.2"}"#,
            37,
        );
        assert_eq!(st.os_version.as_deref(), Some("Fire OS 8.1.1.0"));
        assert_eq!(st.rtt_ms, 37);
        assert!(!st.is_vega_os());

        let vega = parse_status_json(r#"{"osVersion":"Vega OS 1.0","platformType":"Kepler"}"#, 20);
        assert!(vega.is_vega_os());

        let apps = parse_apps_v2_json(
            r#"[
                {"packageName":"com.netflix.ninja","appName":"Netflix","iconArtUri":"https://192.168.1.105:8080/icon/nf.png"},
                {"packageName":"com.amazon.firetv.youtube","appName":"YouTube"}
            ]"#,
        );
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].package_name, "com.netflix.ninja");
        assert_eq!(apps[0].app_name, "Netflix");
        assert!(apps[0].icon_art_uri.is_some());
    }

    #[tokio::test]
    async fn mock_lightning_endpoint_verifies_headers_and_strictly_empty_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
            let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            sock.write_all(resp.as_bytes()).await.unwrap();
            req_text
        });

        let gw = FireTvLightningGateway::new().unwrap();
        let url = format!("http://{addr}/v1/FireTV?action=select");
        gw.post_empty_url(&url, Some("CLIENT_TOKEN_99"))
            .await
            .unwrap();

        let raw_req = server.await.unwrap();
        let lower = raw_req.to_ascii_lowercase();
        assert!(raw_req.starts_with("POST /v1/FireTV?action=select HTTP/1.1"));
        assert!(lower.contains("x-api-key: 0987654321"));
        assert!(lower.contains("x-client-token: client_token_99"));
        assert!(lower.contains("user-agent: okhttp/4.10.0"));
        assert!(lower.contains("content-length: 0"));
        // Verify strictly empty body after header separator
        let body = raw_req.split("\r\n\r\n").nth(1).unwrap_or("");
        assert!(body.is_empty(), "expected empty body, got: {body:?}");
    }
}
