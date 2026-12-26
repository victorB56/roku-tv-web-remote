package com.multitv.remote.data

import com.multitv.remote.data.model.DiagnosticIncident
import com.multitv.remote.data.model.DiagnosticLayer
import com.multitv.remote.data.model.DiagnosticSeverity
import com.multitv.remote.data.model.TvBrand
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID

class RcaRecorder(private val maxEntries: Int = 50) {

    private val _incidents = MutableStateFlow<List<DiagnosticIncident>>(emptyList())
    val incidents: StateFlow<List<DiagnosticIncident>> = _incidents.asStateFlow()

    private val _rttByDevice = MutableStateFlow<Map<String, Long>>(emptyMap())
    val rttByDevice: StateFlow<Map<String, Long>> = _rttByDevice.asStateFlow()

    fun record(incident: DiagnosticIncident) {
        _incidents.update { list ->
            (listOf(incident) + list).take(maxEntries)
        }
    }

    fun setRttMs(deviceId: String, rttMs: Long) {
        _rttByDevice.update { it + (deviceId to rttMs.coerceAtLeast(1L)) }
    }

    fun clear() {
        _incidents.value = emptyList()
    }

    fun formatSanitizedReport(): String {
        val fmt = SimpleDateFormat("HH:mm:ss", Locale.getDefault())
        val items = _incidents.value
        if (items.isEmpty()) return "MultiTV Remote RCA — Sin incidentes registrados."
        val raw = buildString {
            appendLine("MultiTV Remote — Bitácora RCA (${items.size} eventos)")
            items.forEach { inc ->
                val ts = fmt.format(Date(inc.timestampMs))
                appendLine("[$ts] [${inc.severity}] ${inc.code} (${inc.layer}) — ${inc.rootCause}")
                if (inc.evidence.isNotBlank()) appendLine("  Evidencia: ${inc.evidence}")
                appendLine("  Solución: ${inc.remediation}")
            }
        }.trimEnd()
        return sanitizeForReport(raw)
    }

    companion object {
        private const val REDACTED = "[REDACTED]"
        private val SECRET_JSON_REGEX = Regex(
            """(?i)"(client[-_]?key|x-client-token|client[-_]?token|x-api-key)"\s*:\s*"[^"]+""""
        )
        private val SECRET_KV_REGEX = Regex(
            """(?i)\b(client[-_]?key|x-client-token|client[-_]?token|x-api-key)\b\s*[:=]\s*["']?[^\s"',;}\]]+["']?"""
        )
        private val VAULT_BLOB_REGEX = Regex(
            """enc:v1:[A-Za-z0-9+/=_-]+:[A-Za-z0-9+/=_-]+"""
        )
        private val MAC_REGEX = Regex(
            """\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b"""
        )
        private val IPV4_REGEX = Regex(
            """\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b"""
        )
        private val LONG_HEX_REGEX = Regex(
            """\b[0-9A-Fa-f]{24,}\b"""
        )
        private val LONG_TOKEN_REGEX = Regex(
            """(?<![A-Za-z0-9_])(?:[A-Za-z0-9+/]{20,}={1,2}|(?=[A-Za-z0-9+/=-]{24,})(?:(?=.*[a-z])(?=.*[A-Z])|(?=.*\d)(?=.*[A-Za-z]))[A-Za-z0-9+/=-]{24,})(?![A-Za-z0-9_])"""
        )

        fun sanitizeForReport(input: String): String {
            var out = input
            out = SECRET_JSON_REGEX.replace(out) { m -> "\"${m.groupValues[1]}\":\"$REDACTED\"" }
            out = SECRET_KV_REGEX.replace(out) { m -> "${m.groupValues[1]}=$REDACTED" }
            out = VAULT_BLOB_REGEX.replace(out, REDACTED)
            out = MAC_REGEX.replace(out, REDACTED)
            out = IPV4_REGEX.replace(out, REDACTED)
            out = LONG_HEX_REGEX.replace(out, REDACTED)
            out = LONG_TOKEN_REGEX.replace(out, REDACTED)
            return out
        }
        fun layerFor(brand: TvBrand): DiagnosticLayer = when (brand) {
            TvBrand.ROKU -> DiagnosticLayer.ROKU_ECP
            TvBrand.LG_WEBOS -> DiagnosticLayer.LG_WEBOS
            TvBrand.FIRE_TV -> DiagnosticLayer.FIRE_TV
            TvBrand.ANDROID_TV -> DiagnosticLayer.ANDROID_TV
        }

        fun macroGuardRokuHome(macroName: String, room: String?) = DiagnosticIncident(
            id = UUID.randomUUID().toString(),
            code = "MACRO_GUARD_ROKU_HOME",
            layer = DiagnosticLayer.MACRO_GUARD,
            severity = DiagnosticSeverity.WARNING,
            rootCause = "Se bloqueó la macro '$macroName' con Info (*) porque la TV está en Roku Home.",
            evidence = "HomeScreenGuard evitó mover o eliminar canales en la pantalla de inicio.",
            remediation = "Abre primero una app o entrada HDMI antes de ejecutar macros de brillo/imagen.",
            deviceRoom = room
        )

        fun dhcpIpHealed(room: String?, brand: TvBrand) = DiagnosticIncident(
            id = UUID.randomUUID().toString(),
            code = "DHCP_IP_HEALED",
            layer = DiagnosticLayer.NETWORK,
            severity = DiagnosticSeverity.INFO,
            rootCause = "Se detectó un cambio de IP por DHCP en ${room ?: brand.displayName} y se actualizó automáticamente.",
            evidence = "Redescubrimiento LAN exitoso.",
            remediation = "Conexión restaurada automáticamente; no se requiere acción adicional.",
            deviceRoom = room
        )

        fun discoveryOk(room: String?, brand: TvBrand, rttMs: Long) = DiagnosticIncident(
            id = UUID.randomUUID().toString(),
            code = "LAN_DISCOVERY_OK",
            layer = layerFor(brand),
            severity = DiagnosticSeverity.INFO,
            rootCause = "TV verificada en línea en tu red Wi-Fi ($rttMs ms).",
            evidence = "Protocolo ${brand.displayName} respondió correctamente.",
            remediation = "Todo operando con normalidad.",
            deviceRoom = room
        )

        fun commandFailed(brand: TvBrand, room: String?, action: String, reason: String): DiagnosticIncident {
            val lower = reason.lowercase()
            val (code, cause, remediation) = when {
                brand == TvBrand.ROKU && lower.contains("403") -> Triple(
                    "ROKU_ECP_LIMITED",
                    "La TV Roku rechazó el comando ($action) con HTTP 403 (ECP restringido).",
                    "En Roku ve a Configuración → Sistema → Config. avanzada → Control por apps móviles → Permisivo."
                )
                brand == TvBrand.LG_WEBOS && (lower.contains("1008") || lower.contains("standby")) -> Triple(
                    "LG_ACTIVE_STANDBY_1008",
                    "La TV LG está en Active Standby (1008) y cerró la conexión.",
                    "Usa el botón Encender (Wake-on-LAN) o desactiva 'Inicio rápido+' en Ajustes LG."
                )
                lower.contains("vincul") || lower.contains("pair") || lower.contains("client") || lower.contains("token") -> Triple(
                    "${brand.name}_PAIRING_REQUIRED",
                    "La TV requiere vinculación activa para ejecutar '$action'.",
                    "Pulsa 'Re-vincular TV' en esta pantalla para aceptar el permiso o capturar el PIN."
                )
                else -> Triple(
                    "LAN_COMMAND_FAILED",
                    "No se pudo completar '$action' en ${room ?: brand.displayName}.",
                    "Verifica que el celular y la TV estén en el mismo Wi-Fi y prueba 'Redescubrir TV'."
                )
            }
            return DiagnosticIncident(
                id = UUID.randomUUID().toString(),
                code = code,
                layer = layerFor(brand),
                severity = DiagnosticSeverity.ERROR,
                rootCause = cause,
                evidence = reason.take(220),
                remediation = remediation,
                deviceRoom = room
            )
        }
    }
}
