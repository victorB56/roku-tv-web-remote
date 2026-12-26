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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.MacroRecorderState
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.ui.components.TvSelectorPill
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.PowerGreen
import com.multitv.remote.ui.theme.PowerRed
import com.multitv.remote.ui.theme.SheetSurface
import com.multitv.remote.ui.theme.TextPrimary
import com.multitv.remote.ui.theme.TextSecondary
import kotlin.math.abs

@Composable
fun RemoteScreen(
    device: TvDevice?,
    liveState: TvLiveState,
    dialBuffer: String,
    recorderState: MacroRecorderState = MacroRecorderState(),
    onOpenTvPicker: () -> Unit,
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
    var useTrackpad by remember(device?.id) { mutableStateOf(false) }
    var numpadOpen by remember(device?.id) { mutableStateOf(false) }
    var showSaveMacroDialog by remember { mutableStateOf(false) }
    var recordedMacroName by remember { mutableStateOf("") }

    fun tapKey(key: RemoteKey, label: String? = null) {
        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        onSendKey(key, label)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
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
                        color = Color.White,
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
                        color = Color.Black.copy(alpha = 0.55f)
                    ) {
                        Box(modifier = Modifier.padding(5.dp)) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = "Cancelar grabación",
                                tint = TextSecondary,
                                modifier = Modifier.size(14.dp)
                            )
                        }
                    }
                }
            }
        }

        // Header: Single TV Selector Pill + 1-Tap Voice + Power Vector Button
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
                    onOpenVoice()
                },
                shape = RoundedCornerShape(16.dp),
                color = palette.card,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier.size(44.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Rounded.KeyboardVoice,
                        contentDescription = "Voz y teclado",
                        tint = palette.accentBright,
                        modifier = Modifier.size(20.dp)
                    )
                }
            }
            Button(
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    onTogglePower()
                },
                shape = RoundedCornerShape(18.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = if (liveState.poweredOn) PowerRed else PowerGreen,
                    contentColor = Color.White
                ),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.PowerSettingsNew,
                    contentDescription = if (liveState.poweredOn) "Apagar TV" else "Encender TV",
                    modifier = Modifier.size(18.dp)
                )
                Spacer(Modifier.width(4.dp))
                Text(
                    text = if (liveState.poweredOn) "Apagar" else "Encender",
                    fontSize = 12.sp,
                    fontWeight = FontWeight.ExtraBold
                )
            }
        }

        if (showSaveMacroDialog) {
            AlertDialog(
                onDismissRequest = { showSaveMacroDialog = false },
                containerColor = SheetSurface,
                title = {
                    Text("Guardar macro grabada", color = TextPrimary, fontWeight = FontWeight.Black)
                },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = "Se capturaron ${recorderState.recordedSteps.size} pasos con sus pausas reales.",
                            color = TextSecondary,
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
                                unfocusedBorderColor = Color.White.copy(alpha = 0.2f),
                                focusedTextColor = TextPrimary,
                                unfocusedTextColor = TextPrimary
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
                        colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
                    ) {
                        Text("Guardar", color = Color.White, fontWeight = FontWeight.ExtraBold)
                    }
                },
                dismissButton = {
                    TextButton(onClick = { showSaveMacroDialog = false }) {
                        Text("Seguir grabando", color = TextSecondary)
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
                onClick = { tapKey(RemoteKey.BACK) },
                modifier = Modifier.weight(1f)
            )
            QuickStripButton(
                label = "Inicio",
                icon = Icons.Rounded.Home,
                highlighted = true,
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
                        color = TextSecondary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold
                    )
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = Color.Black,
                        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.1f))
                    ) {
                        Row(modifier = Modifier.padding(3.dp)) {
                            ModeChip(
                                label = "D-Pad",
                                selected = !useTrackpad,
                                onClick = { useTrackpad = false }
                            )
                            ModeChip(
                                label = if (brand.supportsMagicCursor) "Magic" else "Trackpad",
                                selected = useTrackpad,
                                onClick = { useTrackpad = true }
                            )
                        }
                    }
                }

                if (!useTrackpad) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        Box(
                            modifier = Modifier
                                .size(216.dp)
                                .clip(CircleShape)
                                .background(
                                    Brush.radialGradient(
                                        colors = listOf(Color(0xFF1F1B26), Color(0xFF0E0C12))
                                    )
                                )
                                .border(1.5.dp, palette.border, CircleShape),
                            contentAlignment = Alignment.Center
                        ) {
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowUp,
                                contentDescription = "Arriba",
                                onClick = { tapKey(RemoteKey.UP) },
                                modifier = Modifier
                                    .align(Alignment.TopCenter)
                                    .padding(top = 8.dp)
                            )
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowDown,
                                contentDescription = "Abajo",
                                onClick = { tapKey(RemoteKey.DOWN) },
                                modifier = Modifier
                                    .align(Alignment.BottomCenter)
                                    .padding(bottom = 8.dp)
                            )
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowLeft,
                                contentDescription = "Izquierda",
                                onClick = { tapKey(RemoteKey.LEFT) },
                                modifier = Modifier
                                    .align(Alignment.CenterStart)
                                    .padding(start = 8.dp)
                            )
                            DPadDirectionButton(
                                icon = Icons.Rounded.KeyboardArrowRight,
                                contentDescription = "Derecha",
                                onClick = { tapKey(RemoteKey.RIGHT) },
                                modifier = Modifier
                                    .align(Alignment.CenterEnd)
                                    .padding(end = 8.dp)
                            )
                            Surface(
                                onClick = {
                                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                    onSendKey(RemoteKey.SELECT, null)
                                },
                                shape = CircleShape,
                                color = palette.accent,
                                shadowElevation = 10.dp,
                                modifier = Modifier.size(76.dp)
                            ) {
                                Box(contentAlignment = Alignment.Center) {
                                    Text(
                                        text = "OK",
                                        color = Color.White,
                                        fontSize = 17.sp,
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
                        color = Color.Black.copy(alpha = 0.72f),
                        border = BorderStroke(1.dp, palette.accent.copy(alpha = 0.45f)),
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(216.dp)
                            .pointerInput(brand) {
                                detectTapGestures(
                                    onTap = {
                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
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
                                color = TextPrimary,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.ExtraBold
                            )
                            Text(
                                text = "Desliza para mover · Toca = OK / Clic",
                                color = TextSecondary,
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
                        onClick = { tapKey(RemoteKey.REW) },
                        modifier = Modifier.weight(1f)
                    )
                    if (brand.supportsDiscretePlayPause) {
                        MediaButton(
                            icon = Icons.Rounded.PlayArrow,
                            contentDescription = "Reproducir",
                            accented = true,
                            onClick = { tapKey(RemoteKey.PLAY, "Reproducir") },
                            modifier = Modifier.weight(1f)
                        )
                        MediaButton(
                            icon = Icons.Rounded.Pause,
                            contentDescription = "Pausar",
                            accented = true,
                            onClick = { tapKey(RemoteKey.PAUSE, "Pausa") },
                            modifier = Modifier.weight(1f)
                        )
                    } else {
                        MediaButton(
                            icon = Icons.Rounded.PlayArrow,
                            contentDescription = "Play / Pausa",
                            accented = true,
                            onClick = { tapKey(RemoteKey.PLAY_PAUSE, "Play / Pausa") },
                            modifier = Modifier.weight(1f)
                        )
                    }
                    MediaButton(
                        icon = Icons.Rounded.FastForward,
                        contentDescription = "Avanzar",
                        accented = false,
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
                                color = TextSecondary,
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
                            onClick = { numpadOpen = !numpadOpen },
                            shape = RoundedCornerShape(999.dp),
                            color = if (numpadOpen) palette.accentDim else Color.Black.copy(alpha = 0.6f),
                            border = BorderStroke(1.dp, if (numpadOpen) palette.accent else Color.White.copy(alpha = 0.14f))
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Dialpad,
                                    contentDescription = null,
                                    tint = if (numpadOpen) palette.accentBright else TextSecondary,
                                    modifier = Modifier.size(14.dp)
                                )
                                Text(
                                    text = if (numpadOpen) "Ocultar 0–9" else "Teclado 0–9",
                                    color = if (numpadOpen) Color.White else TextSecondary,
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
                            onClick = { tapKey(RemoteKey.CH_DOWN, "Canal −") },
                            modifier = Modifier.weight(1f)
                        )
                        ChannelPillButton(
                            label = "Guía",
                            onClick = { tapKey(RemoteKey.GUIDE, "Guía de Canales") },
                            modifier = Modifier.weight(1f)
                        )
                        ChannelPillButton(
                            label = "▲ Canal +",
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
                                            onClick = {
                                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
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
                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        onDialBackspace()
                                    },
                                    shape = RoundedCornerShape(12.dp),
                                    color = Color.Black.copy(alpha = 0.6f),
                                    border = BorderStroke(1.dp, Color.White.copy(alpha = 0.1f)),
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(44.dp)
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Icon(
                                            imageVector = Icons.AutoMirrored.Rounded.Backspace,
                                            contentDescription = "Borrar",
                                            tint = TextSecondary,
                                            modifier = Modifier.size(18.dp)
                                        )
                                    }
                                }
                                NumpadKey(
                                    label = "0",
                                    accented = false,
                                    onClick = {
                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        onDialDigit(0)
                                    },
                                    modifier = Modifier.weight(1f)
                                )
                                NumpadKey(
                                    label = "OK",
                                    accented = true,
                                    onClick = {
                                        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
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
                        text = "Volumen (o botones físicos)",
                        color = TextSecondary,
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
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onToggleMute()
                        },
                        shape = RoundedCornerShape(14.dp),
                        color = Color.Black,
                        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.14f)),
                        modifier = Modifier.size(44.dp)
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                imageVector = if (liveState.muted) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp,
                                contentDescription = "Silencio",
                                tint = if (liveState.muted) palette.accentBright else TextPrimary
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
                            inactiveTrackColor = Color.White.copy(alpha = 0.14f)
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
            modifier = Modifier.padding(vertical = 9.dp, horizontal = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Icon(
                imageVector = icon,
                contentDescription = label,
                tint = if (highlighted) Color.White else palette.accentBright,
                modifier = Modifier.size(18.dp)
            )
            Text(
                text = label,
                color = TextPrimary,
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
            color = if (selected) Color.White else TextSecondary,
            fontSize = 11.sp,
            fontWeight = FontWeight.ExtraBold
        )
    }
}

@Composable
private fun DPadDirectionButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    Box(
        modifier = modifier
            .size(54.dp)
            .clip(CircleShape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            tint = TextPrimary,
            modifier = Modifier.size(30.dp)
        )
    }
}

@Composable
private fun MediaButton(
    icon: ImageVector,
    contentDescription: String,
    accented: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (accented) palette.accentDim else Color.Black.copy(alpha = 0.6f),
        border = BorderStroke(1.dp, if (accented) palette.accent else Color.White.copy(alpha = 0.1f)),
        modifier = modifier.height(44.dp)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = contentDescription,
                tint = Color.White,
                modifier = Modifier.size(22.dp)
            )
        }
    }
}

@Composable
private fun ChannelPillButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = Color.Black.copy(alpha = 0.65f),
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.12f)),
        modifier = modifier.height(42.dp)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                text = label,
                color = TextPrimary,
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
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(12.dp),
        color = if (accented) palette.accent else Color.Black.copy(alpha = 0.78f),
        border = BorderStroke(1.dp, if (accented) palette.accentBright else Color.White.copy(alpha = 0.1f)),
        modifier = modifier.height(44.dp)
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                text = label,
                color = Color.White,
                fontSize = 15.sp,
                fontWeight = FontWeight.Black
            )
        }
    }
}
