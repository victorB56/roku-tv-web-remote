package com.multitv.remote.ui.macros

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.FiberManualRecord
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.MacroDefinition
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.SleepTimerState
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.ui.components.TvSelectorPill
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.PowerRed
import com.multitv.remote.ui.theme.SheetSurface
import com.multitv.remote.ui.theme.StatusAmber
import com.multitv.remote.ui.theme.TextMuted
import com.multitv.remote.ui.theme.TextPrimary
import com.multitv.remote.ui.theme.TextSecondary
import java.util.Locale

@Composable
fun MacrosScreen(
    device: TvDevice?,
    liveState: TvLiveState,
    macros: List<MacroDefinition>,
    runningMacroId: String?,
    runningMacroProgress: String?,
    activeSleepTimer: SleepTimerState?,
    sleepTimerTick: Long,
    onOpenTvPicker: () -> Unit,
    onRunMacro: (MacroDefinition) -> Unit,
    onAbortMacro: () -> Unit,
    onStartRecording: () -> Unit,
    onCreateMacro: (name: String, icon: String, keys: List<RemoteKey>, delayMs: Long, brandOnly: Boolean) -> Unit,
    onUpdateMacro: (existing: MacroDefinition, name: String, icon: String, keys: List<RemoteKey>, delayMs: Long, brandOnly: Boolean) -> Unit = { _, _, _, _, _, _ -> },
    onDeleteMacro: (String) -> Unit,
    onResetBuiltIns: () -> Unit,
    onStartSleepTimer: (Int) -> Unit,
    onCancelSleepTimer: () -> Unit
) {
    val palette = LocalBrandPalette.current
    val haptic = LocalHapticFeedback.current
    var showNewDialog by remember { mutableStateOf(false) }
    var macroBeingEdited by remember { mutableStateOf<MacroDefinition?>(null) }
    var macroPendingDelete by remember { mutableStateOf<MacroDefinition?>(null) }

    val filteredMacros = remember(macros, device?.brand) {
        val brand = device?.brand
        macros.filter { it.brandFilter == null || it.brandFilter == brand }
    }

    // Recompute remaining countdown each second using sleepTimerTick
    val remainingLabel = remember(activeSleepTimer, sleepTimerTick) {
        if (activeSleepTimer == null) null
        else {
            val totalSec = activeSleepTimer.remainingSeconds()
            val mins = totalSec / 60L
            val secs = totalSec % 60L
            String.format(Locale.US, "%02d:%02d", mins, secs)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        TvSelectorPill(
            device = device,
            poweredOn = liveState.poweredOn,
            showSubtitle = true,
            onClick = onOpenTvPicker,
            modifier = Modifier.fillMaxWidth()
        )

        // Sleep Timer Card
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
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Bedtime,
                            contentDescription = null,
                            tint = palette.accentBright,
                            modifier = Modifier.size(18.dp)
                        )
                        Text(
                            text = "Temporizador de Apagado",
                            color = TextPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                    }
                    if (remainingLabel != null) {
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = palette.accentDim,
                            border = BorderStroke(1.dp, palette.accent)
                        ) {
                            Text(
                                text = "⏱ $remainingLabel",
                                color = palette.accentBright,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Black,
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp)
                            )
                        }
                    }
                }

                Text(
                    text = if (activeSleepTimer != null) {
                        "Se apagará ${device?.room ?: "la TV"} automáticamente al terminar la cuenta regresiva."
                    } else {
                        "Programa el apagado automático de ${device?.room ?: "tu TV"}."
                    },
                    color = TextSecondary,
                    fontSize = 12.sp
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    listOf(15, 30, 60, 90).forEach { mins ->
                        val isSelected = activeSleepTimer?.durationMinutes == mins
                        Surface(
                            onClick = {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onStartSleepTimer(mins)
                            },
                            shape = RoundedCornerShape(14.dp),
                            color = if (isSelected) palette.accent else Color.Black.copy(alpha = 0.65f),
                            border = BorderStroke(
                                1.dp,
                                if (isSelected) palette.accentBright else Color.White.copy(alpha = 0.12f)
                            ),
                            modifier = Modifier.weight(1f)
                        ) {
                            Box(
                                modifier = Modifier.padding(vertical = 10.dp),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    text = "${mins}m",
                                    color = if (isSelected) Color.White else TextPrimary,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.ExtraBold
                                )
                            }
                        }
                    }
                }

                if (activeSleepTimer != null) {
                    OutlinedButton(
                        onClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onCancelSleepTimer()
                        },
                        shape = RoundedCornerShape(14.dp),
                        border = BorderStroke(1.dp, PowerRed.copy(alpha = 0.7f)),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Close,
                            contentDescription = null,
                            tint = Color(0xFFFCA5A5),
                            modifier = Modifier.size(16.dp)
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(
                            text = "Cancelar temporizador",
                            color = Color(0xFFFCA5A5),
                            fontSize = 12.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                    }
                }
            }
        }

        // Macros Section Card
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
                            text = "Macros y Secuencias",
                            color = TextPrimary,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Black
                        )
                        Text(
                            text = "${filteredMacros.size} disponibles para ${device?.brand?.displayName ?: "todas las TVs"}",
                            color = TextSecondary,
                            fontSize = 11.sp
                        )
                    }
                    IconButton(
                        onClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onResetBuiltIns()
                        }
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Restore,
                            contentDescription = "Restaurar macros de fábrica",
                            tint = TextSecondary,
                            modifier = Modifier.size(20.dp)
                        )
                    }
                }

                // Action Row: Record Live + New Custom Macro
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Button(
                        onClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                            onStartRecording()
                        },
                        shape = RoundedCornerShape(14.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = PowerRed,
                            contentColor = Color.White
                        ),
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp),
                        modifier = Modifier.weight(1f)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.FiberManualRecord,
                            contentDescription = null,
                            modifier = Modifier.size(14.dp)
                        )
                        Spacer(Modifier.width(6.dp))
                        Text("Grabar en vivo", fontSize = 12.sp, fontWeight = FontWeight.ExtraBold)
                    }

                    OutlinedButton(
                        onClick = {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            showNewDialog = true
                        },
                        shape = RoundedCornerShape(14.dp),
                        border = BorderStroke(1.dp, palette.accent),
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp),
                        modifier = Modifier.weight(1f)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Add,
                            contentDescription = null,
                            tint = palette.accentBright,
                            modifier = Modifier.size(16.dp)
                        )
                        Spacer(Modifier.width(4.dp))
                        Text("Nueva Macro", color = palette.accentBright, fontSize = 12.sp, fontWeight = FontWeight.ExtraBold)
                    }
                }

                // Roku HomeScreenGuard Safety Notice
                if (device?.brand == TvBrand.ROKU) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = StatusAmber.copy(alpha = 0.12f),
                        border = BorderStroke(1.dp, StatusAmber.copy(alpha = 0.35f)),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Shield,
                                contentDescription = null,
                                tint = StatusAmber,
                                modifier = Modifier.size(18.dp)
                            )
                            Text(
                                text = "HomeScreenGuard activo: las macros con Info (*) se bloquean en Roku Home para proteger tus canales.",
                                color = Color(0xFFFDE68A),
                                fontSize = 11.sp,
                                lineHeight = 15.sp
                            )
                        }
                    }
                }

                if (filteredMacros.isEmpty()) {
                    Text(
                        text = "No hay macros para esta TV. Crea una nueva o graba una secuencia desde el control.",
                        color = TextSecondary,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(vertical = 8.dp)
                    )
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        filteredMacros.forEach { macro ->
                            val isRunning = runningMacroId == macro.id
                            MacroRowCard(
                                macro = macro,
                                isRunning = isRunning,
                                progressText = if (isRunning) runningMacroProgress else null,
                                onPlayOrStop = {
                                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                    if (isRunning) onAbortMacro() else onRunMacro(macro)
                                },
                                onEdit = {
                                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                    macroBeingEdited = macro
                                },
                                onDelete = { macroPendingDelete = macro }
                            )
                        }
                    }
                }
            }
        }

        Spacer(Modifier.height(6.dp))
    }

    if (showNewDialog) {
        MacroEditorDialog(
            initialMacro = null,
            activeBrand = device?.brand,
            onDismiss = { showNewDialog = false },
            onSave = { name, icon, keys, delayMs, brandOnly ->
                onCreateMacro(name, icon, keys, delayMs, brandOnly)
                showNewDialog = false
            }
        )
    }

    macroBeingEdited?.let { target ->
        MacroEditorDialog(
            initialMacro = target,
            activeBrand = device?.brand,
            onDismiss = { macroBeingEdited = null },
            onSave = { name, icon, keys, delayMs, brandOnly ->
                onUpdateMacro(target, name, icon, keys, delayMs, brandOnly)
                macroBeingEdited = null
            }
        )
    }

    macroPendingDelete?.let { target ->
        AlertDialog(
            onDismissRequest = { macroPendingDelete = null },
            containerColor = SheetSurface,
            title = {
                Text("Eliminar macro", color = TextPrimary, fontWeight = FontWeight.Black)
            },
            text = {
                Text(
                    "¿Seguro que deseas eliminar \"${target.name}\"? Puedes restaurar las macros de fábrica en cualquier momento.",
                    color = TextSecondary,
                    fontSize = 13.sp
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        onDeleteMacro(target.id)
                        macroPendingDelete = null
                    }
                ) {
                    Text("Eliminar", color = Color(0xFFFCA5A5), fontWeight = FontWeight.ExtraBold)
                }
            },
            dismissButton = {
                TextButton(onClick = { macroPendingDelete = null }) {
                    Text("Cancelar", color = TextSecondary)
                }
            }
        )
    }
}

@Composable
private fun MacroRowCard(
    macro: MacroDefinition,
    isRunning: Boolean,
    progressText: String?,
    onPlayOrStop: () -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = { if (!isRunning) onEdit() },
        shape = RoundedCornerShape(16.dp),
        color = Color.Black.copy(alpha = 0.65f),
        border = BorderStroke(
            1.dp,
            if (isRunning) palette.accentBright else Color.White.copy(alpha = 0.1f)
        ),
        modifier = Modifier.fillMaxWidth()
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(palette.accentDim),
                contentAlignment = Alignment.Center
            ) {
                Text(text = macro.icon.ifBlank { "⚡" }, fontSize = 18.sp)
            }

            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = macro.name,
                    color = TextPrimary,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.ExtraBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
                val subtitle = progressText ?: buildString {
                    append("${macro.steps.size} pasos · ")
                    append(macro.steps.take(4).joinToString(" → ") { shortKeyLabel(it.key) })
                    if (macro.steps.size > 4) append(" …")
                }
                Text(
                    text = subtitle,
                    color = if (isRunning) palette.accentBright else TextSecondary,
                    fontSize = 11.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }

            IconButton(
                onClick = onEdit,
                enabled = !isRunning,
                modifier = Modifier.size(32.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.Edit,
                    contentDescription = "Editar macro",
                    tint = palette.accentBright,
                    modifier = Modifier.size(17.dp)
                )
            }

            IconButton(
                onClick = onDelete,
                modifier = Modifier.size(32.dp)
            ) {
                Icon(
                    imageVector = Icons.Rounded.DeleteOutline,
                    contentDescription = "Eliminar macro",
                    tint = TextMuted,
                    modifier = Modifier.size(17.dp)
                )
            }

            Surface(
                onClick = onPlayOrStop,
                shape = CircleShape,
                color = if (isRunning) PowerRed else palette.accent,
                modifier = Modifier.size(38.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = if (isRunning) Icons.Rounded.Stop else Icons.Rounded.PlayArrow,
                        contentDescription = if (isRunning) "Detener macro" else "Ejecutar macro",
                        tint = Color.White,
                        modifier = Modifier.size(20.dp)
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MacroEditorDialog(
    initialMacro: MacroDefinition?,
    activeBrand: TvBrand?,
    onDismiss: () -> Unit,
    onSave: (name: String, icon: String, keys: List<RemoteKey>, delayMs: Long, brandOnly: Boolean) -> Unit
) {
    val palette = LocalBrandPalette.current
    val isEditing = initialMacro != null
    var name by remember(initialMacro?.id) { mutableStateOf(initialMacro?.name.orEmpty()) }
    var selectedIcon by remember(initialMacro?.id) { mutableStateOf(initialMacro?.icon?.ifBlank { "⚡" } ?: "⚡") }
    val initialDelay = initialMacro?.steps?.firstOrNull()?.delayMs ?: 350L
    val delayPresets = listOf(250L, 350L, 600L, 1000L)
    var delayMs by remember(initialMacro?.id) {
        mutableLongStateOf(delayPresets.minByOrNull { kotlin.math.abs(it - initialDelay) } ?: 350L)
    }
    var brandOnly by remember(initialMacro?.id) {
        mutableStateOf(if (initialMacro != null) initialMacro.brandFilter != null else activeBrand != null)
    }
    val selectedKeys = remember(initialMacro?.id) {
        mutableStateListOf<RemoteKey>().apply {
            initialMacro?.steps?.forEach { add(it.key) }
        }
    }

    val icons = listOf("⚡", "🌙", "☀️", "🎬", "🎮", "🔇", "📺", "⚽")
    val availableKeys = listOf(
        RemoteKey.HOME,
        RemoteKey.BACK,
        RemoteKey.INFO,
        RemoteKey.MENU,
        RemoteKey.UP,
        RemoteKey.DOWN,
        RemoteKey.LEFT,
        RemoteKey.RIGHT,
        RemoteKey.SELECT,
        RemoteKey.PLAY_PAUSE,
        RemoteKey.MUTE,
        RemoteKey.VOL_UP,
        RemoteKey.VOL_DOWN,
        RemoteKey.CH_UP,
        RemoteKey.CH_DOWN,
        RemoteKey.GUIDE,
        RemoteKey.SCREEN_OFF,
        RemoteKey.POWER_OFF
    )

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = SheetSurface,
        title = {
            Text(
                text = if (isEditing) "Editar Macro" else "Nueva Macro",
                color = TextPrimary,
                fontWeight = FontWeight.Black,
                fontSize = 18.sp
            )
        },
        text = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Nombre de la macro", fontSize = 12.sp) },
                    placeholder = { Text("Ej. Modo Cine", fontSize = 12.sp) },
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

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    icons.forEach { emoji ->
                        val active = emoji == selectedIcon
                        Box(
                            modifier = Modifier
                                .size(36.dp)
                                .clip(RoundedCornerShape(10.dp))
                                .background(if (active) palette.accentDim else Color.Black.copy(alpha = 0.5f))
                                .clickable { selectedIcon = emoji },
                            contentAlignment = Alignment.Center
                        ) {
                            Text(text = emoji, fontSize = 17.sp)
                        }
                    }
                }

                Text(
                    text = "Toca teclas para agregar pasos (${selectedKeys.size}):",
                    color = TextSecondary,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold
                )

                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    availableKeys.forEach { key ->
                        Surface(
                            onClick = { if (selectedKeys.size < 20) selectedKeys.add(key) },
                            shape = RoundedCornerShape(10.dp),
                            color = Color.Black.copy(alpha = 0.65f),
                            border = BorderStroke(1.dp, Color.White.copy(alpha = 0.14f))
                        ) {
                            Text(
                                text = shortKeyLabel(key),
                                color = TextPrimary,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 6.dp)
                            )
                        }
                    }
                }

                if (selectedKeys.isNotEmpty()) {
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = Color.Black.copy(alpha = 0.7f),
                        border = BorderStroke(1.dp, palette.accent.copy(alpha = 0.5f)),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Text(
                                text = selectedKeys.joinToString(" → ") { shortKeyLabel(it) },
                                color = palette.accentBright,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.weight(1f)
                            )
                            Row {
                                TextButton(
                                    onClick = { selectedKeys.removeAt(selectedKeys.lastIndex) },
                                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp)
                                ) {
                                    Text("Quitar", color = Color(0xFFFCA5A5), fontSize = 11.sp)
                                }
                                TextButton(
                                    onClick = { selectedKeys.clear() },
                                    contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp)
                                ) {
                                    Text("Vaciar", color = TextSecondary, fontSize = 11.sp)
                                }
                            }
                        }
                    }
                }

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Text("Pausa:", color = TextSecondary, fontSize = 11.sp, fontWeight = FontWeight.Bold)
                    delayPresets.forEach { ms ->
                        val active = delayMs == ms
                        Surface(
                            onClick = { delayMs = ms },
                            shape = RoundedCornerShape(8.dp),
                            color = if (active) palette.accent else Color.Black.copy(alpha = 0.5f)
                        ) {
                            Text(
                                text = "${ms}ms",
                                color = if (active) Color.White else TextSecondary,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp)
                            )
                        }
                    }
                }

                if (activeBrand != null) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { brandOnly = !brandOnly }
                    ) {
                        Checkbox(
                            checked = brandOnly,
                            onCheckedChange = { brandOnly = it },
                            colors = CheckboxDefaults.colors(checkedColor = palette.accent)
                        )
                        Text(
                            text = "Solo para ${activeBrand.displayName}",
                            color = TextPrimary,
                            fontSize = 12.sp
                        )
                    }
                }
            }
        },
        confirmButton = {
            Button(
                onClick = { onSave(name, selectedIcon, selectedKeys.toList(), delayMs, brandOnly) },
                enabled = selectedKeys.isNotEmpty(),
                colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
            ) {
                Text(if (isEditing) "Guardar cambios" else "Guardar", color = Color.White, fontWeight = FontWeight.ExtraBold)
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text("Cancelar", color = TextSecondary)
            }
        }
    )
}

internal fun shortKeyLabel(key: RemoteKey): String = when (key) {
    RemoteKey.UP -> "↑"
    RemoteKey.DOWN -> "↓"
    RemoteKey.LEFT -> "←"
    RemoteKey.RIGHT -> "→"
    RemoteKey.SELECT -> "OK"
    RemoteKey.BACK -> "Atrás"
    RemoteKey.HOME -> "Inicio"
    RemoteKey.INFO -> "Info (*)"
    RemoteKey.MENU -> "Menú"
    RemoteKey.PLAY_PAUSE -> "Play/Pausa"
    RemoteKey.PLAY -> "Play"
    RemoteKey.PAUSE -> "Pausa"
    RemoteKey.MUTE -> "Silencio"
    RemoteKey.VOL_UP -> "Vol+"
    RemoteKey.VOL_DOWN -> "Vol−"
    RemoteKey.GUIDE -> "Guía"
    RemoteKey.SCREEN_OFF -> "Solo Audio"
    RemoteKey.POWER_OFF -> "Apagar"
    RemoteKey.POWER_ON -> "Encender"
    RemoteKey.CH_UP -> "CH+"
    RemoteKey.CH_DOWN -> "CH−"
    else -> key.name
}
