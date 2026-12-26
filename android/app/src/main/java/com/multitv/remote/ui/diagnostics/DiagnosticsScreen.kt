package com.multitv.remote.ui.diagnostics

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircleOutline
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.NetworkCheck
import androidx.compose.material.icons.rounded.Radar
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.DiagnosticIncident
import com.multitv.remote.data.model.DiagnosticSeverity
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.ui.components.TvSelectorPill
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.PowerRed
import com.multitv.remote.ui.theme.StatusAmber
import com.multitv.remote.ui.theme.StatusGreen
import com.multitv.remote.ui.theme.TextMuted
import com.multitv.remote.ui.theme.TextPrimary
import com.multitv.remote.ui.theme.TextSecondary
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@Composable
fun DiagnosticsScreen(
    device: TvDevice?,
    liveState: TvLiveState,
    rttMs: Long?,
    isRediscovering: Boolean,
    incidents: List<DiagnosticIncident>,
    onOpenTvPicker: () -> Unit,
    onProbeRtt: () -> Unit,
    onRediscover: () -> Unit,
    onRePair: () -> Unit,
    onClearIncidents: () -> Unit,
    onCopyReport: () -> String,
    onToast: (String) -> Unit
) {
    val palette = LocalBrandPalette.current
    val haptic = LocalHapticFeedback.current
    val clipboard = LocalClipboardManager.current

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        // Header: TV selector + Probe button
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            TvSelectorPill(
                device = device,
                poweredOn = liveState.poweredOn,
                showSubtitle = true,
                onClick = onOpenTvPicker,
                modifier = Modifier.weight(1f)
            )
            Surface(
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onProbeRtt()
                },
                shape = RoundedCornerShape(16.dp),
                color = palette.accentDim,
                border = BorderStroke(1.dp, palette.accent)
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = "Probar conexión",
                        tint = palette.accentBright,
                        modifier = Modifier.size(18.dp)
                    )
                    Text(
                        text = "Probar",
                        color = Color.White,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.ExtraBold
                    )
                }
            }
        }

        // Live Health Metrics Card
        Surface(
            shape = RoundedCornerShape(22.dp),
            color = palette.card,
            border = BorderStroke(1.dp, palette.border),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.NetworkCheck,
                        contentDescription = null,
                        tint = palette.accentBright,
                        modifier = Modifier.size(18.dp)
                    )
                    Text(
                        text = "Salud en Vivo (LAN Directo)",
                        color = TextPrimary,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Black
                    )
                }

                val protocolLabel = when (device?.brand) {
                    TvBrand.ROKU -> "ECP :8060"
                    TvBrand.LG_WEBOS -> "SSAP WSS :3001"
                    TvBrand.FIRE_TV -> "Lightning :8080"
                    TvBrand.ANDROID_TV -> "Remote v2 :6466"
                    null -> "—"
                }
                val pairingLabel = when {
                    device == null -> "—"
                    device.brand == TvBrand.ROKU -> "Sin PIN (Auto)"
                    device.paired -> "Vinculada ✓"
                    else -> "Pendiente"
                }
                val rttColor = when {
                    rttMs == null -> TextSecondary
                    rttMs < 120L -> StatusGreen
                    rttMs < 400L -> StatusAmber
                    else -> Color(0xFFFCA5A5)
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    MetricTile(
                        label = "IP Local",
                        value = device?.ip ?: "Sin TV",
                        valueColor = TextPrimary,
                        mono = true,
                        modifier = Modifier.weight(1f)
                    )
                    MetricTile(
                        label = "Latencia RTT",
                        value = if (rttMs != null) "$rttMs ms" else "—",
                        valueColor = rttColor,
                        mono = true,
                        modifier = Modifier.weight(1f)
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    MetricTile(
                        label = "Protocolo",
                        value = protocolLabel,
                        valueColor = palette.accentBright,
                        mono = false,
                        modifier = Modifier.weight(1f)
                    )
                    MetricTile(
                        label = "Vinculación",
                        value = pairingLabel,
                        valueColor = if (device?.paired == true || device?.brand == TvBrand.ROKU) StatusGreen else StatusAmber,
                        mono = false,
                        modifier = Modifier.weight(1f)
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    MetricTile(
                        label = "Estado",
                        value = if (liveState.online) {
                            if (liveState.poweredOn) "Encendida" else "En espera"
                        } else "Sin conexión",
                        valueColor = if (liveState.online) StatusGreen else Color(0xFFFCA5A5),
                        mono = false,
                        modifier = Modifier.weight(1f)
                    )
                    MetricTile(
                        label = "App / Entrada",
                        value = liveState.activeApp ?: liveState.activeInput ?: "—",
                        valueColor = TextPrimary,
                        mono = false,
                        modifier = Modifier.weight(1f)
                    )
                }

                // Recovery actions: Rediscover (DHCP heal) + Re-pair
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Button(
                        onClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                            onRediscover()
                        },
                        enabled = !isRediscovering && device != null,
                        shape = RoundedCornerShape(14.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = palette.accent,
                            contentColor = Color.White
                        ),
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp),
                        modifier = Modifier.weight(1f)
                    ) {
                        if (isRediscovering) {
                            CircularProgressIndicator(
                                color = Color.White,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(16.dp)
                            )
                        } else {
                            Icon(
                                imageVector = Icons.Rounded.Radar,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp)
                            )
                        }
                        Spacer(Modifier.width(6.dp))
                        Text(
                            text = if (isRediscovering) "Escaneando..." else "Redescubrir TV",
                            fontSize = 12.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                    }

                    OutlinedButton(
                        onClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onRePair()
                        },
                        shape = RoundedCornerShape(14.dp),
                        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.2f)),
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp),
                        modifier = Modifier.weight(1f)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Key,
                            contentDescription = null,
                            tint = TextPrimary,
                            modifier = Modifier.size(16.dp)
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(
                            text = "Re-vincular TV",
                            color = TextPrimary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                    }
                }
            }
        }

        // RCA Incident Log Card
        Surface(
            shape = RoundedCornerShape(22.dp),
            color = palette.card,
            border = BorderStroke(1.dp, palette.border),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Bitácora de Incidentes (RCA)",
                            color = TextPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Black
                        )
                        Text(
                            text = "${incidents.size} eventos recientes (sin datos sensibles)",
                            color = TextSecondary,
                            fontSize = 11.sp
                        )
                    }
                    Row {
                        IconButton(
                            onClick = {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                val report = onCopyReport()
                                clipboard.setText(AnnotatedString(report))
                                onToast("📋 Reporte RCA copiado")
                            }
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.ContentCopy,
                                contentDescription = "Copiar reporte RCA",
                                tint = palette.accentBright,
                                modifier = Modifier.size(20.dp)
                            )
                        }
                        IconButton(
                            onClick = {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onClearIncidents()
                            },
                            enabled = incidents.isNotEmpty()
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.DeleteSweep,
                                contentDescription = "Limpiar bitácora",
                                tint = if (incidents.isNotEmpty()) TextSecondary else TextMuted,
                                modifier = Modifier.size(20.dp)
                            )
                        }
                    }
                }

                if (incidents.isEmpty()) {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = palette.controlSurface,
                        border = BorderStroke(1.dp, StatusGreen.copy(alpha = 0.28f)),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.CheckCircleOutline,
                                contentDescription = null,
                                tint = StatusGreen,
                                modifier = Modifier.size(22.dp)
                            )
                            Column {
                                Text(
                                    text = "Todo operando con normalidad",
                                    color = TextPrimary,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.ExtraBold
                                )
                                Text(
                                    text = "Si ocurre un error de red, TLS o HomeScreenGuard, aparecerá aquí con su solución.",
                                    color = TextSecondary,
                                    fontSize = 11.sp
                                )
                            }
                        }
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        incidents.forEach { incident ->
                            IncidentCard(incident = incident)
                        }
                    }
                }
            }
        }

        Spacer(Modifier.height(6.dp))
    }
}

@Composable
private fun MetricTile(
    label: String,
    value: String,
    valueColor: Color,
    mono: Boolean,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = palette.controlSurface,
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.08f)),
        modifier = modifier
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 9.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp)
        ) {
            Text(
                text = label,
                color = TextMuted,
                fontSize = 10.sp,
                fontWeight = FontWeight.Bold
            )
            Text(
                text = value,
                color = valueColor,
                fontSize = 13.sp,
                fontWeight = FontWeight.ExtraBold,
                fontFamily = if (mono) FontFamily.Monospace else FontFamily.Default,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }
    }
}

@Composable
private fun IncidentCard(incident: DiagnosticIncident) {
    val palette = LocalBrandPalette.current
    val timeText = remember(incident.timestampMs) {
        SimpleDateFormat("HH:mm:ss", Locale.getDefault()).format(Date(incident.timestampMs))
    }
    val (badgeColor, badgeBg) = when (incident.severity) {
        DiagnosticSeverity.ERROR -> Color(0xFFFCA5A5) to PowerRed.copy(alpha = 0.22f)
        DiagnosticSeverity.WARNING -> Color(0xFFFDE68A) to StatusAmber.copy(alpha = 0.2f)
        DiagnosticSeverity.INFO -> StatusGreen to StatusGreen.copy(alpha = 0.16f)
    }

    Surface(
        shape = RoundedCornerShape(16.dp),
        color = palette.controlSurface,
        border = BorderStroke(1.dp, badgeColor.copy(alpha = 0.35f)),
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(5.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Box(
                    modifier = Modifier
                        .background(badgeBg, RoundedCornerShape(6.dp))
                        .padding(horizontal = 7.dp, vertical = 2.dp)
                ) {
                    Text(
                        text = incident.code,
                        color = badgeColor,
                        fontSize = 10.sp,
                        fontWeight = FontWeight.Black,
                        fontFamily = FontFamily.Monospace
                    )
                }
                Text(
                    text = buildString {
                        if (!incident.deviceRoom.isNullOrBlank()) append("${incident.deviceRoom} · ")
                        append(timeText)
                    },
                    color = TextMuted,
                    fontSize = 10.sp,
                    fontWeight = FontWeight.Bold
                )
            }

            Text(
                text = incident.rootCause,
                color = TextPrimary,
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
                lineHeight = 16.sp
            )

            if (incident.evidence.isNotBlank()) {
                Text(
                    text = incident.evidence,
                    color = TextSecondary,
                    fontSize = 11.sp,
                    lineHeight = 14.sp
                )
            }

            Text(
                text = "💡 ${incident.remediation}",
                color = Color(0xFF93C5FD),
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
                lineHeight = 15.sp
            )
        }
    }
}
