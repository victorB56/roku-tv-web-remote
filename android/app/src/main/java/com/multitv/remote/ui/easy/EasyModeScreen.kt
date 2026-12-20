package com.multitv.remote.ui.easy

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Dialpad
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.material.icons.rounded.FastRewind
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Input
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.LiveTv
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Replay10
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.ui.components.TvSelectorPill
import com.multitv.remote.ui.theme.StatusAmber
import com.multitv.remote.ui.theme.StatusGreen
import com.multitv.remote.ui.theme.TextPrimary
import com.multitv.remote.ui.theme.TextSecondary
import com.multitv.remote.ui.theme.parseHexColor

@Composable
fun EasyModeScreen(
    device: TvDevice?,
    liveState: TvLiveState,
    apps: List<TvApp>,
    onOpenTvPicker: () -> Unit,
    onExitEasyMode: () -> Unit,
    onTogglePower: () -> Unit,
    onToggleMute: () -> Unit,
    onVolumeDelta: (Int) -> Unit,
    onSendKey: (RemoteKey, String?) -> Unit,
    onOpenInputsSheet: () -> Unit,
    onOpenNumpadSheet: () -> Unit,
    onOpenCustomizerSheet: () -> Unit,
    onLaunchApp: (TvApp) -> Unit
) {
    val haptic = LocalHapticFeedback.current
    val brand = device?.brand ?: TvBrand.ANDROID_TV
    val activeInputLabel = liveState.activeInput?.ifBlank { null }
        ?: device?.activeInput?.ifBlank { null }
        ?: "HDMI 1"

    fun tapKey(key: RemoteKey, label: String? = null) {
        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        onSendKey(key, label)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        // Minimalist Header: TV Selector Pill + Exit
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            TvSelectorPill(
                device = device,
                poweredOn = liveState.poweredOn,
                trailingText = "Cambiar",
                onClick = onOpenTvPicker,
                modifier = Modifier.weight(1f)
            )
            Surface(
                onClick = onExitEasyMode,
                shape = RoundedCornerShape(999.dp),
                color = Color(0xFF14151C),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.2f))
            ) {
                Text(
                    text = "Salir",
                    color = TextSecondary,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.ExtraBold,
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp)
                )
            }
        }

        // Sculpted 3D Physical Remote Chassis
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(36.dp))
                .background(
                    Brush.verticalGradient(
                        colors = listOf(Color(0xFF232530), Color(0xFF15161E), Color(0xFF111218))
                    )
                )
                .border(1.5.dp, Color.White.copy(alpha = 0.14f), RoundedCornerShape(36.dp))
                .padding(horizontal = 16.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            // Top LED Indicator
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Box(
                    modifier = Modifier
                        .size(9.dp)
                        .clip(CircleShape)
                        .background(if (liveState.poweredOn) StatusGreen else StatusAmber)
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    text = if (liveState.poweredOn) "TELE ENCENDIDA" else "TELE APAGADA",
                    color = TextSecondary,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.ExtraBold,
                    letterSpacing = 1.sp
                )
            }

            // Top Row: Power Circle + Adaptive Center Pill + Mute Circle
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Box(
                    modifier = Modifier
                        .size(58.dp)
                        .clip(CircleShape)
                        .background(
                            Brush.verticalGradient(
                                colors = if (liveState.poweredOn) {
                                    listOf(Color(0xFFEF4444), Color(0xFFB91C1C))
                                } else {
                                    listOf(Color(0xFF10B981), Color(0xFF047857))
                                }
                            )
                        )
                        .border(2.dp, Color.White.copy(alpha = 0.35f), CircleShape)
                        .clickable {
                            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                            onTogglePower()
                        },
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        imageVector = Icons.Rounded.PowerSettingsNew,
                        contentDescription = if (liveState.poweredOn) "Apagar Tele" else "Encender Tele",
                        tint = Color.White,
                        modifier = Modifier.size(28.dp)
                    )
                }

                when {
                    brand.supportsInputs -> {
                        TactileRemoteKey(
                            onClick = onOpenInputsSheet,
                            shape = RoundedCornerShape(999.dp),
                            modifier = Modifier
                                .weight(1f)
                                .height(50.dp)
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Input,
                                    contentDescription = null,
                                    tint = Color.White,
                                    modifier = Modifier.size(18.dp)
                                )
                                Text(
                                    text = "$activeInputLabel ▾",
                                    color = Color.White,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                            }
                        }
                    }

                    brand.supportsChannels -> {
                        TactileRemoteKey(
                            onClick = onOpenNumpadSheet,
                            shape = RoundedCornerShape(999.dp),
                            modifier = Modifier
                                .weight(1f)
                                .height(50.dp)
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Dialpad,
                                    contentDescription = null,
                                    tint = Color.White,
                                    modifier = Modifier.size(18.dp)
                                )
                                Text(
                                    text = "123 · Canal",
                                    color = Color.White,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.ExtraBold
                                )
                            }
                        }
                    }

                    else -> {
                        Text(
                            text = device?.let { "${it.room} · ${it.brand.displayName}" } ?: "Control TV",
                            color = TextSecondary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.ExtraBold,
                            textAlign = TextAlign.Center,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f)
                        )
                    }
                }

                TactileRemoteKey(
                    onClick = {
                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onToggleMute()
                    },
                    shape = CircleShape,
                    borderColor = if (liveState.muted) StatusAmber else Color.White.copy(alpha = 0.16f),
                    modifier = Modifier.size(56.dp)
                ) {
                    Icon(
                        imageVector = if (liveState.muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                        contentDescription = "Silencio",
                        tint = if (liveState.muted) StatusAmber else Color.White,
                        modifier = Modifier.size(24.dp)
                    )
                }
            }

            // Sculpted Circular D-Pad Wheel + Glowing Blue OK Center
            Box(
                modifier = Modifier.fillMaxWidth(),
                contentAlignment = Alignment.Center
            ) {
                Box(
                    modifier = Modifier
                        .size(216.dp)
                        .clip(CircleShape)
                        .background(
                            Brush.radialGradient(
                                colors = listOf(Color(0xFF2D2F3D), Color(0xFF191A23), Color(0xFF12131A))
                            )
                        )
                        .border(2.dp, Color.White.copy(alpha = 0.16f), CircleShape),
                    contentAlignment = Alignment.Center
                ) {
                    WheelArrow(
                        icon = Icons.Rounded.KeyboardArrowUp,
                        description = "Arriba",
                        onClick = { tapKey(RemoteKey.UP) },
                        modifier = Modifier
                            .align(Alignment.TopCenter)
                            .padding(top = 6.dp)
                    )
                    WheelArrow(
                        icon = Icons.Rounded.KeyboardArrowDown,
                        description = "Abajo",
                        onClick = { tapKey(RemoteKey.DOWN) },
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .padding(bottom = 6.dp)
                    )
                    WheelArrow(
                        icon = Icons.Rounded.KeyboardArrowLeft,
                        description = "Izquierda",
                        onClick = { tapKey(RemoteKey.LEFT) },
                        modifier = Modifier
                            .align(Alignment.CenterStart)
                            .padding(start = 6.dp)
                    )
                    WheelArrow(
                        icon = Icons.Rounded.KeyboardArrowRight,
                        description = "Derecha",
                        onClick = { tapKey(RemoteKey.RIGHT) },
                        modifier = Modifier
                            .align(Alignment.CenterEnd)
                            .padding(end = 6.dp)
                    )

                    Box(
                        modifier = Modifier
                            .size(84.dp)
                            .clip(CircleShape)
                            .background(
                                Brush.verticalGradient(
                                    colors = listOf(Color(0xFF3B82F6), Color(0xFF1D4ED8))
                                )
                            )
                            .border(2.5.dp, Color.White.copy(alpha = 0.78f), CircleShape)
                            .clickable {
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                onSendKey(RemoteKey.SELECT, null)
                            },
                        contentAlignment = Alignment.Center
                    ) {
                        Text(
                            text = "OK",
                            color = Color.White,
                            fontSize = 22.sp,
                            fontWeight = FontWeight.Black
                        )
                    }
                }
            }

            // Back + Home Pill Row
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                TactileRemoteKey(
                    onClick = { tapKey(RemoteKey.BACK, "Regresar") },
                    shape = RoundedCornerShape(999.dp),
                    modifier = Modifier
                        .weight(1f)
                        .height(48.dp)
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = null, tint = Color.White, modifier = Modifier.size(18.dp))
                        Text("Regresar", color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.ExtraBold)
                    }
                }
                TactileRemoteKey(
                    onClick = { tapKey(RemoteKey.HOME, "Inicio") },
                    shape = RoundedCornerShape(999.dp),
                    modifier = Modifier
                        .weight(1f)
                        .height(48.dp)
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        Icon(Icons.Rounded.Home, contentDescription = null, tint = Color.White, modifier = Modifier.size(18.dp))
                        Text("Inicio", color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.ExtraBold)
                    }
                }
            }

            // Twin Vertical Rockers: VOL | Center Media/Guide | CANAL
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                // Volume Rocker
                RockerColumn(
                    topContent = { Text("+", color = Color.White, fontSize = 26.sp, fontWeight = FontWeight.Black) },
                    centerTop = "VOL",
                    centerBottom = if (liveState.muted) "MUTE" else "${liveState.volume ?: 30}%",
                    bottomContent = { Text("−", color = Color.White, fontSize = 26.sp, fontWeight = FontWeight.Black) },
                    onTopClick = {
                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onVolumeDelta(3)
                    },
                    onBottomClick = {
                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onVolumeDelta(-3)
                    },
                    modifier = Modifier.weight(1f)
                )

                // Center Keys
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    if (brand.supportsDiscretePlayPause) {
                        CenterStackedKey(
                            icon = Icons.Rounded.PlayArrow,
                            label = "Play",
                            onClick = { tapKey(RemoteKey.PLAY, "Reproducir") }
                        )
                        CenterStackedKey(
                            icon = Icons.Rounded.Pause,
                            label = "Pausa",
                            onClick = { tapKey(RemoteKey.PAUSE, "Pausa") }
                        )
                    } else if (brand == TvBrand.ANDROID_TV) {
                        CenterStackedKey(
                            icon = Icons.Rounded.PlayArrow,
                            label = "Pausa",
                            onClick = { tapKey(RemoteKey.PLAY_PAUSE, "Play / Pausa") }
                        )
                        CenterStackedKey(
                            icon = Icons.Rounded.LiveTv,
                            label = "Guía",
                            onClick = { tapKey(RemoteKey.GUIDE, "Guía de Canales") }
                        )
                    } else {
                        CenterStackedKey(
                            icon = Icons.Rounded.PlayArrow,
                            label = "Pausa",
                            onClick = { tapKey(RemoteKey.PLAY_PAUSE, "Play / Pausa") }
                        )
                        if (brand.supportsChannels) {
                            CenterStackedKey(
                                icon = Icons.Rounded.Dialpad,
                                label = "123",
                                onClick = onOpenNumpadSheet
                            )
                        } else {
                            CenterStackedKey(
                                icon = Icons.Rounded.Replay10,
                                label = "−10s",
                                onClick = { tapKey(RemoteKey.REPLAY_10S, "−10s") }
                            )
                        }
                    }
                }

                // Channel (or Seek) Rocker
                if (brand.supportsChannels) {
                    RockerColumn(
                        topContent = {
                            Icon(Icons.Rounded.KeyboardArrowUp, contentDescription = "Subir canal", tint = Color.White, modifier = Modifier.size(30.dp))
                        },
                        centerTop = "CANAL",
                        centerBottom = null,
                        bottomContent = {
                            Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = "Bajar canal", tint = Color.White, modifier = Modifier.size(30.dp))
                        },
                        onTopClick = { tapKey(RemoteKey.CH_UP, "Canal +") },
                        onBottomClick = { tapKey(RemoteKey.CH_DOWN, "Canal −") },
                        modifier = Modifier.weight(1f)
                    )
                } else {
                    RockerColumn(
                        topContent = {
                            Icon(Icons.Rounded.FastForward, contentDescription = "Avanzar", tint = Color.White, modifier = Modifier.size(24.dp))
                        },
                        centerTop = "BUSCAR",
                        centerBottom = null,
                        bottomContent = {
                            Icon(Icons.Rounded.FastRewind, contentDescription = "Retroceder", tint = Color.White, modifier = Modifier.size(24.dp))
                        },
                        onTopClick = { tapKey(RemoteKey.FWD, "Avanzar") },
                        onBottomClick = { tapKey(RemoteKey.REW, "Retroceder") },
                        modifier = Modifier.weight(1f)
                    )
                }
            }

            // Bottom Branded Streaming Shortcut Keys + Customize
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(
                        text = "ACCESOS RÁPIDOS",
                        color = TextSecondary,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.ExtraBold,
                        letterSpacing = 0.8.sp
                    )
                    Surface(
                        onClick = onOpenCustomizerSheet,
                        shape = RoundedCornerShape(10.dp),
                        color = Color.White.copy(alpha = 0.1f),
                        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.12f))
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp)
                        ) {
                            Icon(Icons.Rounded.Settings, contentDescription = null, tint = Color.White, modifier = Modifier.size(14.dp))
                            Text("Personalizar", color = Color.White, fontSize = 11.sp, fontWeight = FontWeight.Bold)
                        }
                    }
                }

                val limit = device?.easyAppsLimit ?: 4
                val visibleApps = apps.filterNot { it.isHidden }
                val shownApps = if (limit == 0) visibleApps else visibleApps.take(limit)

                if (shownApps.isEmpty()) {
                    Text(
                        text = "Sin apps visibles. Toca Personalizar para mostrar accesos.",
                        color = TextSecondary,
                        fontSize = 12.sp,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 10.dp)
                    )
                } else {
                    shownApps.chunked(2).forEach { pair ->
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            pair.forEach { app ->
                                val bg = parseHexColor(app.bgHex)
                                Box(
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(50.dp)
                                        .clip(RoundedCornerShape(16.dp))
                                        .background(
                                            Brush.verticalGradient(
                                                colors = listOf(bg, bg.copy(alpha = 0.78f))
                                            )
                                        )
                                        .border(1.dp, Color.White.copy(alpha = 0.22f), RoundedCornerShape(16.dp))
                                        .clickable {
                                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                            onLaunchApp(app)
                                        },
                                    contentAlignment = Alignment.Center
                                ) {
                                    Text(
                                        text = app.name,
                                        color = Color.White,
                                        fontSize = 14.sp,
                                        fontWeight = FontWeight.Black,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.padding(horizontal = 8.dp)
                                    )
                                }
                            }
                            if (pair.size == 1) {
                                Spacer(Modifier.weight(1f))
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TactileRemoteKey(
    onClick: () -> Unit,
    shape: RoundedCornerShape,
    borderColor: Color = Color.White.copy(alpha = 0.15f),
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit
) {
    Box(
        modifier = modifier
            .clip(shape)
            .background(
                Brush.verticalGradient(
                    colors = listOf(Color(0xFF2E303E), Color(0xFF20212C))
                )
            )
            .border(1.dp, borderColor, shape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) {
        content()
    }
}

@Composable
private fun WheelArrow(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    Box(
        modifier = modifier
            .size(56.dp)
            .clip(CircleShape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) {
        Icon(
            imageVector = icon,
            contentDescription = description,
            tint = TextPrimary,
            modifier = Modifier.size(34.dp)
        )
    }
}

@Composable
private fun CenterStackedKey(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit
) {
    TactileRemoteKey(
        onClick = onClick,
        shape = RoundedCornerShape(18.dp),
        modifier = Modifier
            .fillMaxWidth()
            .height(68.dp)
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center
        ) {
            Icon(icon, contentDescription = label, tint = Color.White, modifier = Modifier.size(22.dp))
            Spacer(Modifier.height(2.dp))
            Text(label, color = Color.White, fontSize = 12.sp, fontWeight = FontWeight.ExtraBold)
        }
    }
}

@Composable
private fun RockerColumn(
    topContent: @Composable () -> Unit,
    centerTop: String,
    centerBottom: String?,
    bottomContent: @Composable () -> Unit,
    onTopClick: () -> Unit,
    onBottomClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    Column(
        modifier = modifier
            .height(148.dp)
            .clip(RoundedCornerShape(999.dp))
            .background(
                Brush.verticalGradient(
                    colors = listOf(Color(0xFF2B2D3A), Color(0xFF1C1D27))
                )
            )
            .border(1.5.dp, Color.White.copy(alpha = 0.14f), RoundedCornerShape(999.dp)),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(50.dp)
                .clickable(onClick = onTopClick),
            contentAlignment = Alignment.Center
        ) {
            topContent()
        }

        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(centerTop, color = TextSecondary, fontSize = 11.sp, fontWeight = FontWeight.ExtraBold)
            if (centerBottom != null) {
                Text(centerBottom, color = Color(0xFF60A5FA), fontSize = 12.sp, fontWeight = FontWeight.Black)
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(50.dp)
                .clickable(onClick = onBottomClick),
            contentAlignment = Alignment.Center
        ) {
            bottomContent()
        }
    }
}
