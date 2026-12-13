use chrono::Utc;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticLayer {
    Network,
    EcpProtocol,
    DomainGuard,
    Application,
    Storage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RootCauseCode {
    EcpPermissionLimited,
    DhcpIpDriftHealed,
    TvDeepSleepWowlan,
    SsdpMulticastBlocked,
    MacroGuardRokuHome,
    Rfc1918SecurityReject,
    KeyHoldWatchdogCut,
    InvalidRemoteKey,
    UnsupportedDeepLink,
    EcpRequestFailed,
    EcpXmlParseError,
    DeviceNotFound,
    StorageIoError,
    MacroNotFound,
    InvalidRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticIncident {
    pub code: RootCauseCode,
    pub layer: DiagnosticLayer,
    pub severity: DiagnosticSeverity,
    pub root_cause: String,
    pub evidence: String,
    pub remediation: String,
    pub correlation_id: String,
    pub timestamp: String,
    pub timestamp_unix: i64,
}

impl DiagnosticIncident {
    pub fn new(
        code: RootCauseCode,
        layer: DiagnosticLayer,
        severity: DiagnosticSeverity,
        root_cause: impl Into<String>,
        evidence: impl Into<String>,
        remediation: impl Into<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            code,
            layer,
            severity,
            root_cause: root_cause.into(),
            evidence: evidence.into(),
            remediation: remediation.into(),
            correlation_id: Uuid::new_v4().to_string(),
            timestamp: now.to_rfc3339(),
            timestamp_unix: now.timestamp(),
        }
    }

    pub fn http_status(&self) -> u16 {
        match self.code {
            RootCauseCode::EcpPermissionLimited => 403,
            RootCauseCode::Rfc1918SecurityReject => 403,
            RootCauseCode::MacroGuardRokuHome => 409,
            RootCauseCode::InvalidRemoteKey
            | RootCauseCode::UnsupportedDeepLink
            | RootCauseCode::InvalidRequest => 400,
            RootCauseCode::DeviceNotFound | RootCauseCode::MacroNotFound => 404,
            RootCauseCode::TvDeepSleepWowlan => 503,
            RootCauseCode::EcpRequestFailed | RootCauseCode::EcpXmlParseError => 502,
            RootCauseCode::StorageIoError => 500,
            RootCauseCode::DhcpIpDriftHealed
            | RootCauseCode::SsdpMulticastBlocked
            | RootCauseCode::KeyHoldWatchdogCut => 200,
        }
    }

    pub fn ecp_permission_limited(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::EcpPermissionLimited,
            DiagnosticLayer::EcpProtocol,
            DiagnosticSeverity::Error,
            "La TV Roku tiene el modo ECP restringido (limited/disabled) y rechazó el comando.",
            evidence,
            "En la TV ve a: Configuración → Sistema → Configuración avanzada → Control por apps móviles → Permisivo.",
        )
    }

    pub fn dhcp_ip_drift_healed(old_ip: &str, new_ip: &str, serial: &str) -> Self {
        Self::new(
            RootCauseCode::DhcpIpDriftHealed,
            DiagnosticLayer::Network,
            DiagnosticSeverity::Info,
            "Se detectó cambio de IP por DHCP y se re-vinculó la TV automáticamente.",
            format!("IP previa {old_ip} inaccesible; serial {serial} verificado en {new_ip}."),
            "No se requiere acción; la nueva IP quedó persistida en data/device.json.",
        )
    }

    pub fn tv_deep_sleep_wowlan(mac: &str, evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::TvDeepSleepWowlan,
            DiagnosticLayer::Network,
            DiagnosticSeverity::Warning,
            "La TV está en reposo profundo Wi-Fi y no responde en el puerto ECP :8060.",
            format!("MAC conocida {mac}. {}", evidence.into()),
            "Usa el botón Encender (Smart Wake) para enviar Magic Packet WoWLAN (tarda hasta 10 s).",
        )
    }

    pub fn ssdp_multicast_blocked(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::SsdpMulticastBlocked,
            DiagnosticLayer::Network,
            DiagnosticSeverity::Warning,
            "El descubrimiento multicast SSDP (:1900) no obtuvo respuestas en esta red.",
            evidence,
            "El router podría aislar tráfico multicast entre bandas 2.4/5 GHz; se priorizará tabla ARP y escaneo TCP :8060.",
        )
    }

    pub fn macro_guard_roku_home(macro_name: &str) -> Self {
        Self::new(
            RootCauseCode::MacroGuardRokuHome,
            DiagnosticLayer::DomainGuard,
            DiagnosticSeverity::Warning,
            format!("Macro '{macro_name}' bloqueada por guarda Anti-Home al intentar usar la tecla Info (*)."),
            "La app activa es <app>Roku</app> sin atributo id (pantalla de Inicio).",
            "Abre primero un video, app o entrada HDMI (en Inicio la tecla * abre opciones de canal, no imagen/brillo).",
        )
    }

    pub fn rfc1918_security_reject(ip: &str) -> Self {
        Self::new(
            RootCauseCode::Rfc1918SecurityReject,
            DiagnosticLayer::DomainGuard,
            DiagnosticSeverity::Error,
            "Dirección IP rechazada por guarda de red privada RFC-1918.",
            format!("IP destino '{ip}' fuera de los rangos privados 10/8, 172.16/12 y 192.168/16."),
            "Configura únicamente una dirección IPv4 local de tu red doméstica (ej. 192.168.1.100).",
        )
    }

    pub fn key_hold_watchdog_cut(key: &str, timeout_ms: u64) -> Self {
        Self::new(
            RootCauseCode::KeyHoldWatchdogCut,
            DiagnosticLayer::Application,
            DiagnosticSeverity::Warning,
            format!("Se liberó automáticamente la tecla '{key}' por exceso de tiempo mantenida."),
            format!("keydown activo > {timeout_ms} ms sin recibir keyup del cliente."),
            "Se envió POST /keyup automáticamente para evitar desplazamiento infinito.",
        )
    }

    pub fn invalid_remote_key(key: &str, reason: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::InvalidRemoteKey,
            DiagnosticLayer::DomainGuard,
            DiagnosticSeverity::Warning,
            format!("Tecla remota inválida o no soportada: '{key}'."),
            reason,
            "Usa una tecla ECP válida soportada por la Hisense Roku TV (ej. Up, Down, Select, Home, Info).",
        )
    }

    pub fn unsupported_deep_link(url: &str, reason: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::UnsupportedDeepLink,
            DiagnosticLayer::DomainGuard,
            DiagnosticSeverity::Warning,
            "Enlace Deep-Link no soportado o sin ID de contenido reconocible.",
            format!("URL: '{url}' — {}", reason.into()),
            "Pega un enlace válido de YouTube, Netflix, Prime Video, Disney+ o Spotify.",
        )
    }

    pub fn ecp_request_failed(endpoint: &str, detail: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::EcpRequestFailed,
            DiagnosticLayer::EcpProtocol,
            DiagnosticSeverity::Error,
            format!("Falló la comunicación ECP hacia {endpoint}."),
            detail,
            "Verifica que la TV esté encendida y conectada al Wi-Fi, o ejecuta Descubrir TV.",
        )
    }

    pub fn ecp_xml_parse_error(endpoint: &str, detail: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::EcpXmlParseError,
            DiagnosticLayer::EcpProtocol,
            DiagnosticSeverity::Error,
            format!("No se pudo interpretar la respuesta XML de Roku en {endpoint}."),
            detail,
            "Revisa la versión de Roku OS o inspecciona el registro en /api/diagnostics.",
        )
    }

    pub fn device_not_found(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::DeviceNotFound,
            DiagnosticLayer::Network,
            DiagnosticSeverity::Error,
            "No se encontró ninguna Roku TV activa en la red local.",
            evidence,
            "Asegúrate de que el servidor y la TV compartan la misma red LAN o intenta Smart Wake si la TV duerme.",
        )
    }

    pub fn storage_io_error(path: &str, detail: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::StorageIoError,
            DiagnosticLayer::Storage,
            DiagnosticSeverity::Error,
            format!("Error de persistencia local en '{path}'."),
            detail,
            "Verifica permisos de escritura y espacio disponible en el directorio DATA_DIR.",
        )
    }

    pub fn macro_not_found(id: &str) -> Self {
        Self::new(
            RootCauseCode::MacroNotFound,
            DiagnosticLayer::Application,
            DiagnosticSeverity::Warning,
            format!("No existe la macro con id '{id}'."),
            format!("ID solicitado: {id}"),
            "Consulta GET /api/macros para listar los identificadores disponibles.",
        )
    }

    pub fn invalid_request(evidence: impl Into<String>, remediation: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::InvalidRequest,
            DiagnosticLayer::Application,
            DiagnosticSeverity::Warning,
            "Solicitud inválida.",
            evidence,
            remediation,
        )
    }
}

#[derive(Debug, Error)]
#[error("{0:?}")]
pub struct AppError(pub Box<DiagnosticIncident>);

impl AppError {
    pub fn incident(&self) -> &DiagnosticIncident {
        &self.0
    }

    pub fn into_incident(self) -> DiagnosticIncident {
        *self.0
    }
}

impl From<DiagnosticIncident> for AppError {
    fn from(incident: DiagnosticIncident) -> Self {
        Self(Box::new(incident))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rca_codes_serialize_screaming_snake_case() {
        let inc = DiagnosticIncident::macro_guard_roku_home("Modo Noche");
        let json = serde_json::to_value(&inc).unwrap();
        assert_eq!(json["code"], "MACRO_GUARD_ROKU_HOME");
        assert_eq!(json["layer"], "DomainGuard");
        assert_eq!(json["severity"], "warning");
        assert_eq!(inc.http_status(), 409);
    }

    #[test]
    fn rca_http_statuses_match_semantics() {
        assert_eq!(
            DiagnosticIncident::ecp_permission_limited("HTTP 403").http_status(),
            403
        );
        assert_eq!(
            DiagnosticIncident::rfc1918_security_reject("8.8.8.8").http_status(),
            403
        );
        assert_eq!(
            DiagnosticIncident::tv_deep_sleep_wowlan("aa:bb:cc:dd:ee:ff", "timeout").http_status(),
            503
        );
    }
}
