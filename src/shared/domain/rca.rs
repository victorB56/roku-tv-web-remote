use chrono::Utc;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticLayer {
    Network,
    EcpProtocol,
    FireTvLightning,
    AdbProtocol,
    WebOsSsap,
    AndroidTvRemote,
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
    #[serde(rename = "FIRETV_PIN_REQUIRED")]
    FireTvPinRequired,
    #[serde(rename = "FIRETV_PIN_INVALID")]
    FireTvPinInvalid,
    #[serde(rename = "FIRETV_USB_POWER_SUSPECTED")]
    FireTvUsbPowerSuspected,
    #[serde(rename = "FIRETV_ADB_UNAUTHORIZED")]
    FireTvAdbUnauthorized,
    #[serde(rename = "FIRETV_REQUEST_FAILED")]
    FireTvRequestFailed,
    #[serde(rename = "FIRETV_VOLUME_UNSUPPORTED")]
    FireTvVolumeUnsupported,
    #[serde(rename = "FIRETV_VEGA_OS_UNSUPPORTED")]
    FireTvVegaOsUnsupported,
    #[serde(rename = "WEBOS_PAIRING_REQUIRED")]
    WebOsPairingRequired,
    #[serde(rename = "WEBOS_PAIRING_REJECTED")]
    WebOsPairingRejected,
    #[serde(rename = "WEBOS_PIN_INVALID")]
    WebOsPinInvalid,
    #[serde(rename = "WEBOS_MOBILE_TV_ON_DISABLED")]
    WebOsMobileTvOnDisabled,
    #[serde(rename = "WEBOS_TLS_HANDSHAKE_FAILED")]
    WebOsTlsHandshakeFailed,
    #[serde(rename = "WEBOS_WS_DISCONNECTED")]
    WebOsWsDisconnected,
    #[serde(rename = "ANDROIDTV_PAIRING_REQUIRED")]
    AndroidTvPairingRequired,
    #[serde(rename = "ANDROIDTV_PIN_INVALID")]
    AndroidTvPinInvalid,
    #[serde(rename = "ANDROIDTV_CONNECTION_FAILED")]
    AndroidTvConnectionFailed,
    FeatureUnsupportedForDevice,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_room: Option<String>,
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
            device_room: None,
        }
    }

    pub fn with_device_room(mut self, room: Option<String>) -> Self {
        self.device_room = room;
        self
    }

    pub fn http_status(&self) -> u16 {
        match self.code {
            RootCauseCode::FireTvPinRequired
            | RootCauseCode::WebOsPairingRequired
            | RootCauseCode::AndroidTvPairingRequired => 401,
            RootCauseCode::EcpPermissionLimited
            | RootCauseCode::Rfc1918SecurityReject
            | RootCauseCode::FireTvAdbUnauthorized
            | RootCauseCode::WebOsPairingRejected => 403,
            RootCauseCode::MacroGuardRokuHome
            | RootCauseCode::FireTvVolumeUnsupported
            | RootCauseCode::FeatureUnsupportedForDevice => 409,
            RootCauseCode::FireTvVegaOsUnsupported => 422,
            RootCauseCode::InvalidRemoteKey
            | RootCauseCode::UnsupportedDeepLink
            | RootCauseCode::InvalidRequest
            | RootCauseCode::FireTvPinInvalid
            | RootCauseCode::WebOsPinInvalid
            | RootCauseCode::AndroidTvPinInvalid => 400,
            RootCauseCode::DeviceNotFound | RootCauseCode::MacroNotFound => 404,
            RootCauseCode::TvDeepSleepWowlan
            | RootCauseCode::FireTvUsbPowerSuspected
            | RootCauseCode::WebOsMobileTvOnDisabled
            | RootCauseCode::WebOsWsDisconnected => 503,
            RootCauseCode::EcpRequestFailed
            | RootCauseCode::EcpXmlParseError
            | RootCauseCode::FireTvRequestFailed
            | RootCauseCode::WebOsTlsHandshakeFailed
            | RootCauseCode::AndroidTvConnectionFailed => 502,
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

    pub fn firetv_pin_required(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvPinRequired,
            DiagnosticLayer::FireTvLightning,
            DiagnosticSeverity::Error,
            "El Fire TV Stick rechazó la petición en :8080 por falta de X-Client-Token o vinculación revocada.",
            evidence,
            "Abre ⚙ Configurar TV y pulsa 'Mostrar PIN en la TV' para vincular en 15 segundos.",
        )
    }

    pub fn firetv_pin_invalid(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvPinInvalid,
            DiagnosticLayer::FireTvLightning,
            DiagnosticSeverity::Warning,
            "El PIN de 4 dígitos ingresado es incorrecto o expiró en pantalla.",
            evidence,
            "Solicita un nuevo PIN en la TV y escríbelo antes de 60 segundos.",
        )
    }

    pub fn firetv_usb_power_suspected(ip: &str, evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvUsbPowerSuspected,
            DiagnosticLayer::Network,
            DiagnosticSeverity::Warning,
            format!("El Fire TV Stick ({ip}) desapareció completamente del Wi-Fi justo después de apagar la TV."),
            evidence,
            "Conecta el cable de energía del Fire TV Stick a su adaptador de corriente de pared (AC), nunca al puerto USB de la TV, para poder encenderla por HDMI-CEC.",
        )
    }

    pub fn firetv_adb_unauthorized(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvAdbUnauthorized,
            DiagnosticLayer::AdbProtocol,
            DiagnosticSeverity::Warning,
            "Conexión TCP :5555 alcanzada, pero la clave RSA aún no ha sido autorizada en pantalla (o Depuración ADB está apagada).",
            evidence,
            "Mira la TV, marca [✓] Permitir siempre desde esta computadora y pulsa Aceptar.",
        )
    }

    pub fn firetv_request_failed(endpoint: &str, detail: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvRequestFailed,
            DiagnosticLayer::FireTvLightning,
            DiagnosticSeverity::Error,
            format!("Falló la comunicación Fire TV hacia {endpoint}."),
            detail,
            "Verifica que el Fire TV tenga corriente de pared (AC) y que ninguna app VPN activa en el Stick bloquee la red local (activa LAN Bypass / Split Tunneling).",
        )
    }

    pub fn firetv_volume_unsupported(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvVolumeUnsupported,
            DiagnosticLayer::DomainGuard,
            DiagnosticSeverity::Info,
            "Solicitud de volumen absoluto o en red no soportada para este Fire TV en TV offline.",
            evidence,
            "Usa los botones IR del control físico para los altavoces de la TV, o activa ADB + Audio CEC/Bluetooth si usas barra de sonido o bocina Bluetooth.",
        )
    }

    pub fn firetv_vega_os_unsupported(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::FireTvVegaOsUnsupported,
            DiagnosticLayer::FireTvLightning,
            DiagnosticSeverity::Error,
            "Se detectó un dispositivo Fire TV con Vega OS (no basado en Android / Fire OS 7–8).",
            evidence,
            "Este Hub soporta oficialmente modelos Fire TV con Fire OS 7 y Fire OS 8.",
        )
    }

    pub fn feature_unsupported_for_device(feature: &str, device_kind: &str) -> Self {
        Self::new(
            RootCauseCode::FeatureUnsupportedForDevice,
            DiagnosticLayer::DomainGuard,
            DiagnosticSeverity::Warning,
            format!("La función '{feature}' no está soportada en el dispositivo activo ({device_kind})."),
            format!("Función '{feature}' exclusiva de otro tipo de TV."),
            "Cambia el selector superior a tu Roku TV para usar esta función.",
        )
    }

    pub fn webos_pairing_required(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::WebOsPairingRequired,
            DiagnosticLayer::WebOsSsap,
            DiagnosticSeverity::Error,
            "La TV LG requiere autorización inicial o su client-key fue revocada.",
            evidence,
            "Abre ⚙ Configurar TV y acepta el aviso en tu TV LG (o vincula con código PIN de 8 dígitos).",
        )
    }

    pub fn webos_pairing_rejected(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::WebOsPairingRejected,
            DiagnosticLayer::WebOsSsap,
            DiagnosticSeverity::Error,
            "La solicitud de vinculación fue rechazada en pantalla o bloqueada en la TV LG.",
            evidence,
            "En tu TV LG ve a Configuración → General → Dispositivos externos → LG Connect Apps (actívalo) y pulsa 'Aceptar' cuando aparezca el aviso.",
        )
    }

    pub fn webos_pin_invalid(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::WebOsPinInvalid,
            DiagnosticLayer::WebOsSsap,
            DiagnosticSeverity::Warning,
            "El código PIN de 8 dígitos ingresado es incorrecto o expiró.",
            evidence,
            "Solicita un nuevo PIN en tu TV LG e ingresa los 8 dígitos antes de 60 segundos.",
        )
    }

    pub fn webos_mobile_tv_on_disabled(ip: &str, evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::WebOsMobileTvOnDisabled,
            DiagnosticLayer::Network,
            DiagnosticSeverity::Warning,
            format!("Se enviaron 3 ráfagas Magic Packet WoL a la TV LG ({ip}), pero sigue apagada tras 12 s."),
            evidence,
            "Activa en tu TV LG: Configuración → General → Dispositivos externos → Encendido de TV con móvil → Encender mediante Wi-Fi.",
        )
    }

    pub fn webos_tls_handshake_failed(endpoint: &str, detail: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::WebOsTlsHandshakeFailed,
            DiagnosticLayer::WebOsSsap,
            DiagnosticSeverity::Error,
            format!("Falló la negociación WSS TLS o conexión TCP hacia la TV LG ({endpoint})."),
            detail,
            "Verifica que la TV LG esté encendida en la misma red Wi-Fi y que 'LG Connect Apps' esté habilitado.",
        )
    }

    pub fn webos_ws_disconnected(endpoint: &str, detail: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::WebOsWsDisconnected,
            DiagnosticLayer::WebOsSsap,
            DiagnosticSeverity::Warning,
            format!("El canal WebSocket SSAP con la TV LG ({endpoint}) se cerró inesperadamente."),
            detail,
            "Usa el botón Encender (Smart Wake) o pulsa Redescubrir TV si cambió su IP por DHCP.",
        )
    }
    pub fn androidtv_pairing_required(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::AndroidTvPairingRequired,
            DiagnosticLayer::AndroidTvRemote,
            DiagnosticSeverity::Warning,
            "El dispositivo Android TV / Izzi TV aún no está vinculado con este servidor.",
            evidence,
            "Abre el asistente de vinculación y captura el código hexadecimal de 6 caracteres que aparece en tu TV.",
        )
    }

    pub fn androidtv_pin_invalid(evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::AndroidTvPinInvalid,
            DiagnosticLayer::AndroidTvRemote,
            DiagnosticSeverity::Warning,
            "El código de 6 caracteres ingresado para Android TV es inválido o expiró.",
            evidence,
            "Vuelve a iniciar la vinculación y captura exactamente los 6 caracteres hexadecimales mostrados en pantalla.",
        )
    }

    pub fn androidtv_connection_failed(target: &str, evidence: impl Into<String>) -> Self {
        Self::new(
            RootCauseCode::AndroidTvConnectionFailed,
            DiagnosticLayer::AndroidTvRemote,
            DiagnosticSeverity::Error,
            format!("No se pudo conectar al servicio Android TV Remote v2 ({target})."),
            evidence,
            "Verifica que la caja Android TV / Izzi TV esté encendida en la misma red Wi-Fi y responde en el puerto 6466.",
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

        let ftv_inc = DiagnosticIncident::firetv_pin_invalid("bad");
        let ftv_json = serde_json::to_value(&ftv_inc).unwrap();
        assert_eq!(ftv_json["code"], "FIRETV_PIN_INVALID");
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
        assert_eq!(
            DiagnosticIncident::firetv_pin_required("no token").http_status(),
            401
        );
        assert_eq!(
            DiagnosticIncident::firetv_pin_invalid("bad pin").http_status(),
            400
        );
        assert_eq!(
            DiagnosticIncident::firetv_usb_power_suspected("192.168.1.105", "lost").http_status(),
            503
        );
        assert_eq!(
            DiagnosticIncident::firetv_adb_unauthorized("pending").http_status(),
            403
        );
        assert_eq!(
            DiagnosticIncident::firetv_request_failed(":8080", "timeout").http_status(),
            502
        );
        assert_eq!(
            DiagnosticIncident::firetv_volume_unsupported("ir only").http_status(),
            409
        );
        assert_eq!(
            DiagnosticIncident::firetv_vega_os_unsupported("vega").http_status(),
            422
        );
        assert_eq!(
            DiagnosticIncident::feature_unsupported_for_device("atsc", "fire_tv").http_status(),
            409
        );

        let w_req = DiagnosticIncident::webos_pairing_required("missing key");
        assert_eq!(w_req.http_status(), 401);
        assert_eq!(
            serde_json::to_value(&w_req).unwrap()["code"],
            "WEBOS_PAIRING_REQUIRED"
        );

        let w_rej = DiagnosticIncident::webos_pairing_rejected("403 rejected");
        assert_eq!(w_rej.http_status(), 403);
        assert_eq!(
            serde_json::to_value(&w_rej).unwrap()["code"],
            "WEBOS_PAIRING_REJECTED"
        );

        let w_pin = DiagnosticIncident::webos_pin_invalid("bad pin");
        assert_eq!(w_pin.http_status(), 400);
        assert_eq!(
            serde_json::to_value(&w_pin).unwrap()["code"],
            "WEBOS_PIN_INVALID"
        );

        let w_wol = DiagnosticIncident::webos_mobile_tv_on_disabled("192.168.1.120", "timeout");
        assert_eq!(w_wol.http_status(), 503);
        assert_eq!(
            serde_json::to_value(&w_wol).unwrap()["code"],
            "WEBOS_MOBILE_TV_ON_DISABLED"
        );

        let w_tls = DiagnosticIncident::webos_tls_handshake_failed(":3001", "refused");
        assert_eq!(w_tls.http_status(), 502);
        assert_eq!(
            serde_json::to_value(&w_tls).unwrap()["code"],
            "WEBOS_TLS_HANDSHAKE_FAILED"
        );

        let w_ws = DiagnosticIncident::webos_ws_disconnected(":3001", "eof");
        assert_eq!(w_ws.http_status(), 503);
        assert_eq!(
            serde_json::to_value(&w_ws).unwrap()["code"],
            "WEBOS_WS_DISCONNECTED"
        );
    }
}
