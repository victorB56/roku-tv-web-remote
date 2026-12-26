package com.multitv.remote.ui.remote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.Backspace
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Dialpad
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.material.icons.rounded.FastRewind
import androidx.compose.material.icons.rounded.FiberManualRecord
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.KeyboardVoice
import androidx.compose.material.icons.rounded.LiveTv
import androidx.compose.material.icons.rounded.Menu
import androidx.compose.material.icons.rounded.Mouse
import androidx.compose.material.icons.rounded.NightsStay
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Replay10
import androidx.compose.material.icons.rounded.TouchApp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.AppearanceSettings
import com.multitv.remote.data.model.ButtonScale
import com.multitv.remote.data.model.DefaultNavMode
import com.multitv.remote.data.model.HapticStrength
import com.multitv.remote.data.model.MacroRecorderState
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.ui.components.TvSelectorPill
import com.multitv.remote.ui.theme.LocalAppAppearance
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.PowerGreen
import com.multitv.remote.ui.theme.PowerRed
import kotlin.math.abs

private data class RemoteMetrics(
    val sectionSpacing: Dp,
    val dpadSize: Dp,
    val okSize: Dp,
    val dpadDirSize: Dp,
    val dpadDirPadding: Dp,
    val dpadArrowSize: Dp,
    val trackpadHeight: Dp,
    val quickStripVerticalPadding: Dp,
    val quickStripIconSize: Dp,
    val mediaHeight: Dp,
    val channelHeight: Dp,
    val numpadHeight: Dp
)

private fun metricsFor(scale: ButtonScale): RemoteMetrics = when (scale) {
    ButtonScale.COMPACT -> RemoteMetrics(
        sectionSpacing = 9.dp,
        dpadSize = 188.dp,
        okSize = 66.dp,
        dpadDirSize = 48.dp,
        dpadDirPadding = 6.dp,
        dpadArrowSize = 26.dp,
        trackpadHeight = 188.dp,
        quickStripVerticalPadding = 7.dp,
        quickStripIconSize = 16.dp,
        mediaHeight = 38.dp,
        channelHeight = 36.dp,
        numpadHeight = 38.dp
    )
    ButtonScale.NORMAL -> RemoteMetrics(
        sectionSpacing = 12.dp,
        dpadSize = 216.dp,
        okSize = 76.dp,
        dpadDirSize = 54.dp,
        dpadDirPadding = 8.dp,
        dpadArrowSize = 30.dp,
        trackpadHeight = 216.dp,
        quickStripVerticalPadding = 9.dp,
        quickStripIconSize = 18.dp,
        mediaHeight = 44.dp,
        channelHeight = 42.dp,
        numpadHeight = 44.dp
    )
    ButtonScale.LARGE -> RemoteMetrics(
        sectionSpacing = 14.dp,
        dpadSize = 248.dp,
        okSize = 86.dp,
        dpadDirSize = 62.dp,
        dpadDirPadding = 10.dp,
        dpadArrowSize = 34.dp,
        trackpadHeight = 244.dp,
        quickStripVerticalPadding = 12.dp,
        quickStripIconSize = 21.dp,
        mediaHeight = 52.dp,
        channelHeight = 48.dp,
        numpadHeight = 52.dp
    )
}

@Composable
fun RemoteScreen(
    device: TvDevice?,
    liveState: TvLiveState,
    dialBuffer: String,
    recorderState: MacroRecorderState = MacroRecorderState(),
    appearance: AppearanceSettings = LocalAppAppearance.current,
    onOpenTvPicker: () -> Unit,
    onOpenAppearance: () -> Unit = {},
    onOpenVoice: () -> Unit = {},
    onSaveRecording: (String) -> Unit = {},
    onCancelRecording: () -> Unit = {},
    onTogglePower: () -> Unit,
    onSendKey: (RemoteKey, String?) -> Unit,
    onSetVolume: (Int) -> Unit,
    onToggleMute: () -> Unit,
    onMovePointer: (Float, Float) -> Unit,
    onClickPointer: () -> Unit,
    onDialDigit: (Int) -> Unit,
    onDialBackspace: () -> Unit,
    onDialSubmit: () -> Unit
) {
    val palette = LocalBrandPalette.current
    val haptic = LocalHapticFeedback.current
    val brand = device?.brand ?: TvBrand.ANDROID_TV
    val metrics = metricsFor(appearance.buttonScale)
    var useTrackpad by remember(device?.id, appearance.defaultNavMode) {
        mutableStateOf(appearance.defaultNavMode == DefaultNavMode.TRACKPAD)
    }
    var numpadOpen by remember(device?.id) { mutableStateOf(false) }
    var showSaveMacroDialog by remember { mutableStateOf(false) }
    var recordedMacroName by remember { mutableStateOf("") }

    fun fireHaptic(strongAction: Boolean = false) {
        when (appearance.hapticStrength) {
            HapticStrength.OFF -> Unit
            HapticStrength.LIGHT -> haptic.performHapticFeedback(
                if (strongAction) HapticFeedbackType.LongPress else HapticFeedbackType.TextHandleMove
            )
            HapticStrength.STRONG -> haptic.performHapticFeedback(HapticFeedbackType.LongPress)
        }
    }

    fun tapKey(key: RemoteKey, label: String? = null) {
        fireHaptic()
        onSendKey(key, label)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(metrics.sectionSpacing)
    ) {
        // Live Macro Recording Banner
        if (recorderState.isRecording) {
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = PowerRed.copy(alpha = 0.2f),
                border = BorderStroke(1.dp, PowerRed),
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.FiberManualRecord,
                        contentDescription = null,
                        tint = Color(0xFFF87171),
                        modifier = Modifier.size(14.dp)
                    )
                    Text(
                        text = "Grabando (${recorderState.recordedSteps.size} pasos)",
                        color = palette.textPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.ExtraBold,
                        modifier = Modifier.weight(1f)
                    )
                    Surface(
                        onClick = { showSaveMacroDialog = true },
                        shape = RoundedCornerShape(10.dp),
                        color = PowerGreen
                    ) {
                        Text(
                            text = "Guardar",
                            color = Color.White,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Black,
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp)
                        )
                    }
                    Surface(
                        onClick = onCancelRecording,
                        shape = RoundedCornerShape(10.dp),
                        color = palette.controlSurface
                    ) {
                        Box(modifier = Modifier.padding(5.dp)) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = "Cancelar grabación",
                                tint = palette.textSecondary,
                                modifier = Modifier.size(14.dp)
                            )
                        }
                    }
                }
            }
        }

        // Header: TV Selector Pill + 1-Tap Appearance + Voice + Power Button
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp)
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
                    fireHaptic()
                    onOpenAppearance()
                },
                shape = RoundedCornerShape(15.dp),
                color = palette.card,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier.size(40.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Rounded.Palette,
                        contentDescription = "Tema y Personalización",
                        tint = palette.accentBright,
                        modifier = Modifier.size(19.dp)
                    )
                }
            }
            Surface(
                onClick = {
                    fireHaptic()
                    onOpenVoice()
                },
                shape = RoundedCornerShape(15.dp),
                color = palette.card,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier.size(40.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Rounded.KeyboardVoice,
                        contentDescription = "Voz y teclado",
                        tint = palette.accentBright,
                        modifier = Modifier.size(19.dp)
                    )
                }
            }
            Button(
                onClick = {
                    fireHaptic(strongAction = true)
                    onTogglePower()
                },
                shape = RoundedCornerShape(16.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = if (liveState.poweredOn) PowerRed else PowerGreen,
                    contentColor = Color.White
                ),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 10.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.PowerSettingsNew,
                    contentDescription = if (liveState.poweredOn) "Apagar TV" else "Encender TV",
                    modifier = Modifier.size(17.dp)
                )
                Spacer(Modifier.width(3.dp))
                Text(
                    text = if (liveState.poweredOn) "Apagar" else "Encender",
                    fontSize = 11.sp,
                    fontWeight = FontWeight.ExtraBold,
                    maxLines = 1
                )
            }
        }

        if (showSaveMacroDialog) {
            AlertDialog(
                onDismissRequest = { showSaveMacroDialog = false },
                containerColor = palette.sheetSurface,
                title = {
                    Text("Guardar macro grabada", color = palette.textPrimary, fontWeight = FontWeight.Black)
                },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = "Se capturaron ${recorderState.recordedSteps.size} pasos con sus pausas reales.",
                            color = palette.textSecondary,
                            fontSize = 12.sp
                        )
                        OutlinedTextField(
                            value = recordedMacroName,
                            onValueChange = { recordedMacroName = it },
                            label = { Text("Nombre", fontSize = 12.sp) },
                            placeholder = { Text("Ej. Abrir mi canal favorito", fontSize = 12.sp) },
                            singleLine = true,
                            shape = RoundedCornerShape(12.dp),
                            colors = OutlinedTextFieldDefaults.colors(
                                focusedBorderColor = palette.accent,
                                unfocusedBorderColor = palette.border,
                                focusedTextColor = palette.textPrimary,
                                unfocusedTextColor = palette.textPrimary
                            ),
                            modifier = Modifier.fillMaxWidth()
                        )
                    }
                },
                confirmButton = {
                    Button(
                        onClick = {
                            onSaveRecording(recordedMacroName.ifBlank { "Mi Macro" })
                            recordedMacroName = ""
                            showSaveMacroDialog = false
                        },
                        colors = ButtonDefaults.buttonColors(
                            containerColor = palette.accent,
                            contentColor = palette.onAccent
                        )
                    ) {
                        Text("Guardar", fontWeight = FontWeight.ExtraBold)
                    }
                },
                dismissButton = {
                    TextButton(onClick = { showSaveMacroDialog = false }) {
                        Text("Seguir grabando", color = palette.textSecondary)
                    }
                }
            )
        }

        // Adaptive Quick Action Strip
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            QuickStripButton(
                label = "Atrás",
                icon = Icons.AutoMirrored.Rounded.ArrowBack,
                highlighted = false,
                verticalPadding = metrics.quickStripVerticalPadding,
                iconSize = metrics.quickStripIconSize,
                onClick = { tapKey(RemoteKey.BACK) },
                modifier = Modifier.weight(1f)
            )
            QuickStripButton(
                label = "Inicio",
                icon = Icons.Rounded.Home,
                highlighted = true,
                verticalPadding = metrics.quickStripVerticalPadding,
                iconSize = metrics.quickStripIconSize,
                onClick = { tapKey(RemoteKey.HOME, "Inicio") },
                modifier = Modifier.weight(1f)
            )
            val thirdLabel = when (brand) {
                TvBrand.LG_WEBOS -> "Q.Menu"
                TvBrand.ANDROID_TV -> "Menú"
                else -> "Info"
            }
            val thirdKey = if (brand == TvBrand.LG_WEBOS || brand == TvBrand.ANDROID_TV) RemoteKey.MENU else RemoteKey.INFO
            val thirdIcon = if (brand == TvBrand.LG_WEBOS || brand == TvBrand.ANDROID_TV) Icons.Rounded.Menu else Icons.Rounded.Info
            QuickStripButton(
                label = thirdLabel,
                icon = thirdIcon,
                highlighted = false,
                verticalPadding = metrics.quickStripVerticalPadding,
                iconSize = metrics.quickStripIconSize,
                onClick = { tapKey(thirdKey, thirdLabel) },
                modifier = Modifier.weight(1f)
            )
            val fourthLabel = when (brand) {
                TvBrand.LG_WEBOS -> "Audio"
                TvBrand.ANDROID_TV -> "Guía"
                else -> "-10s"
            }
            val fourthKey = when (brand) {
                TvBrand.LG_WEBOS -> RemoteKey.SCREEN_OFF
                TvBrand.ANDROID_TV -> RemoteKey.GUIDE
                else -> RemoteKey.REPLAY_10S
            }
            val fourthIcon = when (brand) {
                TvBrand.LG_WEBOS -> Icons.Rounded.NightsStay
                TvBrand.ANDROID_TV -> Icons.Rounded.LiveTv
                else -> Icons.Rounded.Replay10
            }
            QuickStripButton(
                label = fourthLabel,
                icon = fourthIcon,
                highlighted = false,
                verticalPadding = metrics.quickStripVerticalPadding,
                iconSize = metrics.quickStripIconSize,
                onClick = { tapKey(fourthKey, fourthLabel) },
                modifier = Modifier.weight(1f)
            )
        }

        // Navigation Card: D-Pad / Magic Remote Trackpad + Media Strip
        Surface(
            shape = RoundedCornerShape(24.dp),
            color = palette.card,
            border = BorderStroke(1.dp, palette.border),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(
                        text = "Navegación",
                        color = palette.textSecondary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold
                    )
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = palette.controlSurface,
                        border = BorderStroke(1.dp, palette.border.copy(alpha = 0.5f))
                    ) {
                        Row(modifier = Modifier.padding(3.dp)) {
                            ModeChip(
                                label = "D-Pad",
                                selected = !useTrackpad,
                                onClick = {
                                    fireHaptic()
                                    useTrackpad = false
                                }
                            )
                            ModeChip(
                                label = if (brand.supportsMagicCursor) "Magic" else "Trackpad",
                                selected = useTrackpad,
                                onClick = {
                                    fireHaptic()
                                    useTrackpad = true
                                }
                            )
                        }
                    }
                }

                if (!useTrackpad) {
                    val dpadGradient = if (palette.isLight) {
                        listOf(Color(0xFFFFFFFF), Color(0xFFE2E8F0))
                    } else {
                        listOf(Color(0xFF1F1B26), Color(0xFF0E0C12))
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        Box(
                            modifier = Modifier
                                .size(metrics.dpadSize)
                                .clip(CircleShape)
                                .background(Brush.radialGradient(colors = dpadGradient))
                                .border(1.5.dp, palette.border, CircleShape),
                            contentAlignment = Alignment.Center
                        ) {
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowUp,
                                contentDescription = "Arriba",
                                buttonSize = metrics.dpadDirSize,
                                iconSize = metrics.dpadArrowSize,
                                onClick = { tapKey(RemoteKey.UP) },
                                modifier = Modifier
                                    .align(Alignment.TopCenter)
                                    .padding(top = metrics.dpadDirPadding)
                            )
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowDown,
                                contentDescription = "Abajo",
                                buttonSize = metrics.dpadDirSize,
                                iconSize = metrics.dpadArrowSize,
                                onClick = { tapKey(RemoteKey.DOWN) },
                                modifier = Modifier
                                    .align(Alignment.BottomCenter)
                                    .padding(bottom = metrics.dpadDirPadding)
                            )
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowLeft,
                                contentDescription = "Izquierda",
                                buttonSize = metrics.dpadDirSize,
                                iconSize = metrics.dpadArrowSize,
                                onClick = { tapKey(RemoteKey.LEFT) },
                                modifier = Modifier
                                    .align(Alignment.CenterStart)
                                    .padding(start = metrics.dpadDirPadding)
                            )
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowRight,
                                contentDescription = "Derecha",
                                buttonSize = metrics.dpadDirSize,
                                iconSize = metrics.dpadArrowSize,
                                onClick = { tapKey(RemoteKey.RIGHT) },
                                modifier = Modifier
                                    .align(Alignment.CenterEnd)
                                    .padding(end = metrics.dpadDirPadding)
                            )
                            Surface(
                                onClick = {
                                    fireHaptic(strongAction = true)
                                    onSendKey(RemoteKey.SELECT, null)
                                },
                                shape = CircleShape,
                                color = palette.accent,
                                shadowElevation = 10.dp,
                                modifier = Modifier.size(metrics.okSize)
                            ) {
                                Box(contentAlignment = Alignment.Center) {
                                    Text(
                                        text = "OK",
                                        color = palette.onAccent,
                                        fontSize = if (appearance.buttonScale == ButtonScale.LARGE) 19.sp else 17.sp,
                                        fontWeight = FontWeight.Black
                                    )
                                }
                            }
                        }
                    }
                } else {
                    var swipeAccX by remember { mutableFloatStateOf(0f) }
                    var swipeAccY by remember { mutableFloatStateOf(0f) }
                    Surface(
                        shape = RoundedCornerShape(20.dp),
                        color = palette.controlSurface,
                        border = BorderStroke(1.dp, palette.accent.copy(alpha = 0.45f)),
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(metrics.trackpadHeight)
                            .pointerInput(brand) {
                                detectTapGestures(
                                    onTap = {
                                        fireHaptic()
                                        onClickPointer()
                                    }
                                )
                            }
                            .pointerInput(brand) {
                                detectDragGestures(
                                    onDragEnd = {
                                        swipeAccX = 0f
                                        swipeAccY = 0f
                                    },
                                    onDrag = { change, dragAmount ->
                                        change.consume()
                                        if (brand.supportsMagicCursor) {
                                            onMovePointer(dragAmount.x * 1.4f, dragAmount.y * 1.4f)
                                        } else {
                                            swipeAccX += dragAmount.x
                                            swipeAccY += dragAmount.y
                                            val threshold = 64f
                                            if (abs(swipeAccX) > threshold || abs(swipeAccY) > threshold) {
                                                if (abs(swipeAccX) > abs(swipeAccY)) {
                                                    tapKey(if (swipeAccX > 0) RemoteKey.RIGHT else RemoteKey.LEFT)
                                                } else {
                                                    tapKey(if (swipeAccY > 0) RemoteKey.DOWN else RemoteKey.UP)
                                                }
                                                swipeAccX = 0f
                                                swipeAccY = 0f
                                            }
                                        }
                                    }
                                )
                            }
                    ) {
                        Column(
                            modifier = Modifier.fillMaxSize(),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.Center
                        ) {
                            Icon(
                                imageVector = if (brand.supportsMagicCursor) Icons.Rounded.Mouse else Icons.Rounded.TouchApp,
                                contentDescription = null,
                                tint = palette.accentBright,
                                modifier = Modifier.size(34.dp)
                            )
                            Spacer(Modifier.height(8.dp))
                            Text(
                                text = if (brand.supportsMagicCursor) "Cursor Magic Remote 60 Hz" else "Superficie gestual táctil",
                                color = palette.textPrimary,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.ExtraBold
                            )
                            Text(
                                text = "Desliza para mover · Toca = OK / Clic",
                                color = palette.textSecondary,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(top = 2.dp)
                            )
                        }
                    }
                }

                // Media Strip (discrete Play/Pause on LG webOS)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    MediaButton(
                        icon = Icons.Rounded.FastRewind,
                        contentDescription = "Retroceder",
                        accented = false,
                        height = metrics.mediaHeight,
                        onClick = { tapKey(RemoteKey.REW) },
                        modifier = Modifier.weight(1f)
                    )
                    if (brand.supportsDiscretePlayPause) {
                        MediaButton(
                            icon = Icons.Rounded.PlayArrow,
                            contentDescription = "Reproducir",
                            accented = true,
                            height = metrics.mediaHeight,
                            onClick = { tapKey(RemoteKey.PLAY, "Reproducir") },
                            modifier = Modifier.weight(1f)
                        )
                        MediaButton(
                            icon = Icons.Rounded.Pause,
                            contentDescription = "Pausar",
                            accented = true,
                            height = metrics.mediaHeight,
                            onClick = { tapKey(RemoteKey.PAUSE, "Pausa") },
                            modifier = Modifier.weight(1f)
                        )
                    } else {
                        MediaButton(
                            icon = Icons.Rounded.PlayArrow,
                            contentDescription = "Play / Pausa",
                            accented = true,
                            height = metrics.mediaHeight,
                            onClick = { tapKey(RemoteKey.PLAY_PAUSE, "Play / Pausa") },
                            modifier = Modifier.weight(1f)
                        )
                    }
                    MediaButton(
                        icon = Icons.Rounded.FastForward,
                        contentDescription = "Avanzar",
                        accented = false,
                        height = metrics.mediaHeight,
                        onClick = { tapKey(RemoteKey.FWD) },
                        modifier = Modifier.weight(1f)
                    )
                }
            }
        }

        // Channels + Collapsible 0-9 Numpad Card
        if (brand.supportsChannels) {
            Surface(
                shape = RoundedCornerShape(22.dp),
                color = palette.card,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier.fillMaxWidth()
            ) {
                Column(
                    modifier = Modifier.padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                text = "Canales de TV",
                                color = palette.textSecondary,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Bold
                            )
                            if (dialBuffer.isNotBlank()) {
                                Spacer(Modifier.width(8.dp))
                                Surface(
                                    shape = RoundedCornerShape(8.dp),
                                    color = palette.accentDim
                                ) {
                                    Text(
                                        text = "CH $dialBuffer",
                                        color = palette.accentBright,
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.Black,
                                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp)
                                    )
                                }
                            }
                        }

                        Surface(
                            onClick = {
                                fireHaptic()
                                numpadOpen = !numpadOpen
                            },
                            shape = RoundedCornerShape(999.dp),
                            color = if (numpadOpen) palette.accentDim else palette.controlSurface,
                            border = BorderStroke(1.dp, if (numpadOpen) palette.accent else palette.border.copy(alpha = 0.5f))
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Dialpad,
                                    contentDescription = null,
                                    tint = if (numpadOpen) palette.accentBright else palette.textSecondary,
                                    modifier = Modifier.size(14.dp)
                                )
                                Text(
                                    text = if (numpadOpen) "Ocultar 0–9" else "Teclado 0–9",
                                    color = if (numpadOpen) palette.textPrimary else palette.textSecondary,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.ExtraBold
                                )
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        ChannelPillButton(
                            label = "▼ Canal −",
                            height = metrics.channelHeight,
                            onClick = { tapKey(RemoteKey.CH_DOWN, "Canal −") },
                            modifier = Modifier.weight(1f)
                        )
                        ChannelPillButton(
                            label = "Guía",
                            height = metrics.channelHeight,
                            onClick = { tapKey(RemoteKey.GUIDE, "Guía de Canales") },
                            modifier = Modifier.weight(1f)
                        )
                        ChannelPillButton(
                            label = "▲ Canal +",
                            height = metrics.channelHeight,
                            onClick = { tapKey(RemoteKey.CH_UP, "Canal +") },
                            modifier = Modifier.weight(1f)
                        )
                    }

                    if (numpadOpen) {
                        val rows = listOf(listOf(1, 2, 3), listOf(4, 5, 6), listOf(7, 8, 9))
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            rows.forEach { row ->
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                                ) {
                                    row.forEach { digit ->
                                        NumpadKey(
                                            label = digit.toString(),
                                            accented = false,
                                            height = metrics.numpadHeight,
                                            onClick = {
                                                fireHaptic()
                                                onDialDigit(digit)
                                            },
                                            modifier = Modifier.weight(1f)
                                        )
                                    }
                                }
                            }
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Surface(
                                    onClick = {
                                        fireHaptic()
                                        onDialBackspace()
                                    },
                                    shape = RoundedCornerShape(12.dp),
                                    color = palette.controlSurface,
                                    border = BorderStroke(1.dp, palette.border.copy(alpha = 0.45f)),
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(metrics.numpadHeight)
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Icon(
                                            imageVector = Icons.AutoMirrored.Rounded.Backspace,
                                            contentDescription = "Borrar",
                                            tint = palette.textSecondary,
                                            modifier = Modifier.size(18.dp)
                                        )
                                    }
                                }
                                NumpadKey(
                                    label = "0",
                                    accented = false,
                                    height = metrics.numpadHeight,
                                    onClick = {
                                        fireHaptic()
                                        onDialDigit(0)
                                    },
                                    modifier = Modifier.weight(1f)
                                )
                                NumpadKey(
                                    label = "OK",
                                    accented = true,
                                    height = metrics.numpadHeight,
                                    onClick = {
                                        fireHaptic(strongAction = true)
                                        onDialSubmit()
                                    },
                                    modifier = Modifier.weight(1f)
                                )
                            }
                        }
                    }
                }
            }
        }

        // Volume Card
        Surface(
            shape = RoundedCornerShape(22.dp),
            color = palette.card,
            border = BorderStroke(1.dp, palette.border),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(modifier = Modifier.padding(14.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(
                        text = if (appearance.hardwareVolumeKeys) "Volumen (o botones físicos)" else "Volumen",
                        color = palette.textSecondary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold
                    )
                    Text(
                        text = if (liveState.muted) "Silencio" else "${liveState.volume ?: 30}%",
                        color = palette.accentBright,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.ExtraBold
                    )
                }
                Spacer(Modifier.height(8.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Surface(
                        onClick = {
                            fireHaptic()
                            onToggleMute()
                        },
                        shape = RoundedCornerShape(14.dp),
                        color = palette.controlSurface,
                        border = BorderStroke(1.dp, palette.border.copy(alpha = 0.55f)),
                        modifier = Modifier.size(metrics.mediaHeight)
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                imageVector = if (liveState.muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                                contentDescription = "Silencio",
                                tint = if (liveState.muted) palette.accentBright else palette.textPrimary
                            )
                        }
                    }

                    val sliderValue = (liveState.volume ?: 30).toFloat()
                    Slider(
                        value = sliderValue,
                        onValueChange = { onSetVolume(it.toInt()) },
                        valueRange = 0f..liveState.volumeMax.coerceAtLeast(1).toFloat(),
                        colors = SliderDefaults.colors(
                            thumbColor = palette.accentBright,
                            activeTrackColor = palette.accent,
                            inactiveTrackColor = palette.textPrimary.copy(alpha = 0.14f)
                        ),
                        modifier = Modifier.weight(1f)
                    )
                }
            }
        }

        Spacer(Modifier.height(6.dp))
    }
}

@Composable
private fun QuickStripButton(
    label: String,
    icon: ImageVector,
    highlighted: Boolean,
    verticalPadding: Dp,
    iconSize: Dp,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(16.dp),
        color = if (highlighted) palette.accentDim else palette.card,
        border = BorderStroke(1.dp, if (highlighted) palette.accent else palette.border),
        modifier = modifier
    ) {
        Column(
            modifier = Modifier.padding(vertical = verticalPadding, horizontal = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Icon(
                imageVector = icon,
                contentDescription = label,
                tint = if (highlighted) {
                    if (palette.isLight) palette.accentBright else Color.White
                } else {
                    palette.accentBright
                },
                modifier = Modifier.size(iconSize)
            )
            Text(
                text = label,
                color = palette.textPrimary,
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }
    }
}

@Composable
private fun ModeChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit
) {
    val palette = LocalBrandPalette.current
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(9.dp))
            .background(if (selected) palette.accent else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 5.dp),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = label,
            color = if (selected) palette.onAccent else palette.textSecondary,
            fontSize = 11.sp,
            fontWeight = FontWeight.ExtraBold
        )
    }
}

@Composable
private fun DPadDirectionButton(
    icon: ImageVector,
    contentDescription: String,
    buttonSize: Dp,
    iconSize: Dp,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Box(
        modifier = modifier
            .size(buttonSize)
            .clip(CircleShape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            tint = palette.textPrimary,
            modifier = Modifier.size(iconSize)
        )
    }
}

@Composable
private fun MediaButton(
    icon: ImageVector,
    contentDescription: String,
    accented: Boolean,
    height: Dp,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (accented) palette.accentDim else palette.controlSurface,
        border = BorderStroke(1.dp, if (accented) palette.accent else palette.border.copy(alpha = 0.45f)),
        modifier = modifier.height(height)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = contentDescription,
                tint = if (accented) {
                    if (palette.isLight) palette.accentBright else Color.White
                } else {
                    palette.textPrimary
                },
                modifier = Modifier.size(22.dp)
            )
        }
    }
}

@Composable
private fun ChannelPillButton(
    label: String,
    height: Dp,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = palette.controlSurface,
        border = BorderStroke(1.dp, palette.border.copy(alpha = 0.45f)),
        modifier = modifier.height(height)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                text = label,
                color = palette.textPrimary,
                fontSize = 12.sp,
                fontWeight = FontWeight.ExtraBold,
                maxLines = 1
            )
        }
    }
}

@Composable
private fun NumpadKey(
    label: String,
    accented: Boolean,
    height: Dp,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(12.dp),
        color = if (accented) palette.accent else palette.controlSurface,
        border = BorderStroke(1.dp, if (accented) palette.accentBright else palette.border.copy(alpha = 0.45f)),
        modifier = modifier.height(height)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                text = label,
                color = if (accented) palette.onAccent else palette.textPrimary,
                fontSize = 15.sp,
                fontWeight = FontWeight.Black
            )
        }
    }
}
