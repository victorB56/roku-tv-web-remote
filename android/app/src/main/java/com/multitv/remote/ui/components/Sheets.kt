package com.multitv.remote.ui.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Backspace
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Input
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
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
import com.multitv.remote.data.model.HapticStrength
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.VideoInput
import com.multitv.remote.ui.theme.LocalAppAppearance
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.PowerRed
import com.multitv.remote.ui.theme.StatusAmber
import com.multitv.remote.ui.theme.StatusGreen
import com.multitv.remote.ui.theme.brandPaletteFor
import com.multitv.remote.ui.theme.parseHexColor

@Composable
fun TvSelectorPill(
    device: TvDevice?,
    poweredOn: Boolean,
    trailingText: String? = null,
    showSubtitle: Boolean = false,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        modifier = modifier,
        shape = RoundedCornerShape(20.dp),
        color = palette.card,
        border = BorderStroke(1.dp, palette.border)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 9.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Box(
                    modifier = Modifier
                        .size(9.dp)
                        .clip(CircleShape)
                        .background(if (poweredOn) StatusGreen else StatusAmber)
                )
                Spacer(Modifier.width(8.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (device != null) {
                            "${device.room} · ${device.brand.displayName}"
                        } else {
                            "Sin TV configurada"
                        },
                        color = palette.textPrimary,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.ExtraBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                    if (showSubtitle && device != null) {
                        Text(
                            text = device.model.ifBlank { device.name },
                            color = palette.textSecondary,
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                }
            }
            Spacer(Modifier.width(6.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (!trailingText.isNullOrBlank()) {
                    Text(
                        text = trailingText,
                        color = palette.textSecondary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold
                    )
                }
                Icon(
                    imageVector = Icons.Rounded.KeyboardArrowDown,
                    contentDescription = "Cambiar televisor",
                    tint = palette.textSecondary,
                    modifier = Modifier.size(18.dp)
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TvPickerSheet(
    devices: List<TvDevice>,
    activeDeviceId: String?,
    onSelectDevice: (TvDevice) -> Unit,
    onDeleteDevice: (TvDevice) -> Unit,
    onAddNewTv: () -> Unit,
    onOpenAppearance: (() -> Unit)? = null,
    onDismiss: () -> Unit
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val appPalette = LocalBrandPalette.current
    var pendingDelete by remember { mutableStateOf<TvDevice?>(null) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = appPalette.sheetSurface,
        contentColor = appPalette.textPrimary,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 26.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = "Elegir Televisor",
                        fontSize = 19.sp,
                        fontWeight = FontWeight.Black,
                        color = appPalette.textPrimary
                    )
                    Text(
                        text = "Toca una TV para cambiar el control al instante",
                        fontSize = 12.sp,
                        color = appPalette.textSecondary,
                        modifier = Modifier.padding(top = 2.dp)
                    )
                }
                if (onOpenAppearance != null) {
                    Spacer(Modifier.width(8.dp))
                    Surface(
                        onClick = {
                            onDismiss()
                            onOpenAppearance()
                        },
                        shape = RoundedCornerShape(14.dp),
                        color = appPalette.accentDim,
                        border = BorderStroke(1.dp, appPalette.accent.copy(alpha = 0.6f))
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp)
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Palette,
                                contentDescription = "Tema y Personalización",
                                tint = appPalette.accentBright,
                                modifier = Modifier.size(16.dp)
                            )
                            Text(
                                text = "Tema",
                                color = appPalette.textPrimary,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.ExtraBold
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.height(14.dp))

            LazyColumn(
                modifier = Modifier.heightIn(max = 360.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                itemsIndexed(devices, key = { _, d -> d.id }) { _, device ->
                    val isActive = device.id == activeDeviceId
                    val brandPalette = brandPaletteFor(device.brand)
                    Surface(
                        onClick = {
                            onSelectDevice(device)
                            onDismiss()
                        },
                        shape = RoundedCornerShape(20.dp),
                        color = if (isActive) {
                            if (appPalette.isLight) appPalette.accentDim else brandPalette.card
                        } else {
                            appPalette.controlSurface
                        },
                        border = BorderStroke(
                            width = if (isActive) 1.5.dp else 1.dp,
                            color = if (isActive) brandPalette.accent else appPalette.border.copy(alpha = 0.45f)
                        )
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(42.dp)
                                    .clip(RoundedCornerShape(14.dp))
                                    .background(brandPalette.accentDim)
                                    .border(1.dp, brandPalette.accent.copy(alpha = 0.5f), RoundedCornerShape(14.dp)),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Tv,
                                    contentDescription = null,
                                    tint = if (appPalette.isLight) brandPalette.accent else brandPalette.accentBright,
                                    modifier = Modifier.size(22.dp)
                                )
                            }
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "${device.room} · ${device.brand.displayName}",
                                    color = appPalette.textPrimary,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                                Text(
                                    text = "${device.name} · ${device.ip}",
                                    color = appPalette.textSecondary,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis
                                )
                            }
                            Spacer(Modifier.width(8.dp))
                            Surface(
                                shape = RoundedCornerShape(999.dp),
                                color = if (isActive) brandPalette.accent else appPalette.textPrimary.copy(alpha = 0.08f)
                            ) {
                                Text(
                                    text = if (isActive) "Activa ✓" else "Usar",
                                    color = if (isActive) Color.White else appPalette.textPrimary,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp)
                                )
                            }
                            IconButton(
                                onClick = { pendingDelete = device },
                                modifier = Modifier.size(34.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.DeleteOutline,
                                    contentDescription = "Eliminar TV",
                                    tint = appPalette.textMuted,
                                    modifier = Modifier.size(18.dp)
                                )
                            }
                        }
                    }
                }
            }

            Spacer(Modifier.height(14.dp))
            Button(
                onClick = {
                    onDismiss()
                    onAddNewTv()
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .height(50.dp),
                shape = RoundedCornerShape(16.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = appPalette.accent,
                    contentColor = appPalette.onAccent
                )
            ) {
                Icon(Icons.Rounded.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("Agregar otra TV", fontWeight = FontWeight.ExtraBold, fontSize = 14.sp)
            }
        }
    }

    pendingDelete?.let { target ->
        AlertDialog(
            onDismissRequest = { pendingDelete = null },
            containerColor = appPalette.sheetSurface,
            titleContentColor = appPalette.textPrimary,
            textContentColor = appPalette.textSecondary,
            title = { Text("¿Eliminar televisor?", fontWeight = FontWeight.Black) },
            text = {
                Text("Se borrará \"${target.room} · ${target.name}\" y su vinculación local de este teléfono.")
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        onDeleteDevice(target)
                        pendingDelete = null
                    }
                ) {
                    Text("Eliminar", color = PowerRed, fontWeight = FontWeight.ExtraBold)
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingDelete = null }) {
                    Text("Cancelar", color = appPalette.textSecondary)
                }
            }
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun VideoInputsSheet(
    inputs: List<VideoInput>,
    activeInputLabel: String?,
    onSelectInput: (VideoInput) -> Unit,
    onDismiss: () -> Unit
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val palette = LocalBrandPalette.current

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = palette.sheetSurface,
        contentColor = palette.textPrimary,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 26.dp)
        ) {
            Text(
                text = "Entradas de Video",
                fontSize = 19.sp,
                fontWeight = FontWeight.Black,
                color = palette.textPrimary
            )
            Text(
                text = "Selecciona el puerto HDMI o señal de TV",
                fontSize = 12.sp,
                color = palette.textSecondary,
                modifier = Modifier.padding(top = 2.dp, bottom = 14.dp)
            )

            LazyColumn(
                modifier = Modifier.heightIn(max = 360.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                itemsIndexed(inputs, key = { _, item -> item.id }) { _, input ->
                    val isActive = input.isActive ||
                        (!activeInputLabel.isNullOrBlank() && input.label.equals(activeInputLabel, ignoreCase = true))
                    Surface(
                        onClick = {
                            onSelectInput(input)
                            onDismiss()
                        },
                        shape = RoundedCornerShape(18.dp),
                        color = if (isActive) {
                            if (palette.isLight) palette.accentDim else palette.card
                        } else {
                            palette.controlSurface
                        },
                        border = BorderStroke(
                            width = if (isActive) 1.5.dp else 1.dp,
                            color = if (isActive) palette.accent else palette.border.copy(alpha = 0.45f)
                        )
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(40.dp)
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(if (isActive) palette.accentDim else palette.textPrimary.copy(alpha = 0.06f)),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Input,
                                    contentDescription = null,
                                    tint = if (isActive) palette.accentBright else palette.textSecondary
                                )
                            }
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = input.label,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    color = palette.textPrimary
                                )
                                if (input.subtitle.isNotBlank()) {
                                    Text(
                                        text = input.subtitle,
                                        fontSize = 12.sp,
                                        color = palette.textSecondary
                                    )
                                }
                            }
                            if (isActive) {
                                Surface(
                                    shape = RoundedCornerShape(999.dp),
                                    color = palette.accent
                                ) {
                                    Text(
                                        text = "Activa ✓",
                                        color = palette.onAccent,
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.ExtraBold,
                                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp)
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EasyAppsCustomizerSheet(
    apps: List<TvApp>,
    currentLimit: Int,
    onSelectLimit: (Int) -> Unit,
    onMoveApp: (appId: String, delta: Int) -> Unit,
    onToggleHidden: (appId: String) -> Unit,
    onDismiss: () -> Unit
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val palette = LocalBrandPalette.current
    val limits = listOf(2 to "2", 4 to "4", 6 to "6", 0 to "Todas")

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = palette.sheetSurface,
        contentColor = palette.textPrimary,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 26.dp)
        ) {
            Text(
                text = "Personalizar Accesos Rápidos",
                fontSize = 18.sp,
                fontWeight = FontWeight.Black,
                color = palette.textPrimary
            )
            Text(
                text = "Elige cuántas apps aparecen en Modo Fácil, su orden y visibilidad",
                fontSize = 12.sp,
                color = palette.textSecondary,
                modifier = Modifier.padding(top = 2.dp, bottom = 12.dp)
            )

            Text(
                text = "Cantidad visible",
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
                color = palette.textSecondary,
                modifier = Modifier.padding(bottom = 8.dp)
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                limits.forEach { (value, label) ->
                    val selected = currentLimit == value
                    Surface(
                        onClick = { onSelectLimit(value) },
                        modifier = Modifier.weight(1f),
                        shape = RoundedCornerShape(14.dp),
                        color = if (selected) palette.accent else palette.controlSurface,
                        border = BorderStroke(
                            1.dp,
                            if (selected) palette.accentBright else palette.border.copy(alpha = 0.45f)
                        )
                    ) {
                        Box(
                            modifier = Modifier.padding(vertical = 10.dp),
                            contentAlignment = Alignment.Center
                        ) {
                            Text(
                                text = label,
                                color = if (selected) palette.onAccent else palette.textPrimary,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.ExtraBold
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(14.dp))

            LazyColumn(
                modifier = Modifier.heightIn(max = 320.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                itemsIndexed(apps, key = { _, app -> app.id }) { index, app ->
                    val appBg = parseHexColor(app.bgHex)
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = if (app.isHidden) palette.surface else palette.controlSurface,
                        border = BorderStroke(1.dp, palette.border.copy(alpha = 0.4f))
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(34.dp)
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(appBg),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    text = app.abbr.ifBlank { app.name.take(2).uppercase() },
                                    color = Color.White,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Black
                                )
                            }
                            Spacer(Modifier.width(10.dp))
                            Text(
                                text = app.name,
                                color = if (app.isHidden) palette.textMuted else palette.textPrimary,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f)
                            )
                            IconButton(
                                onClick = { onMoveApp(app.id, -1) },
                                enabled = index > 0,
                                modifier = Modifier.size(32.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ArrowUpward,
                                    contentDescription = "Subir",
                                    tint = if (index > 0) palette.textPrimary else palette.textMuted.copy(alpha = 0.35f),
                                    modifier = Modifier.size(16.dp)
                                )
                            }
                            IconButton(
                                onClick = { onMoveApp(app.id, 1) },
                                enabled = index < apps.lastIndex,
                                modifier = Modifier.size(32.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ArrowDownward,
                                    contentDescription = "Bajar",
                                    tint = if (index < apps.lastIndex) palette.textPrimary else palette.textMuted.copy(alpha = 0.35f),
                                    modifier = Modifier.size(16.dp)
                                )
                            }
                            Spacer(Modifier.width(4.dp))
                            Surface(
                                onClick = { onToggleHidden(app.id) },
                                shape = RoundedCornerShape(999.dp),
                                color = if (app.isHidden) palette.surface else palette.accentDim,
                                border = BorderStroke(
                                    1.dp,
                                    if (app.isHidden) palette.border.copy(alpha = 0.45f) else palette.accent
                                )
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 9.dp, vertical = 5.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                                ) {
                                    Icon(
                                        imageVector = if (app.isHidden) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                                        contentDescription = null,
                                        tint = if (app.isHidden) palette.textMuted else palette.accentBright,
                                        modifier = Modifier.size(13.dp)
                                    )
                                    Text(
                                        text = if (app.isHidden) "Oculta" else "Visible",
                                        color = if (app.isHidden) palette.textMuted else palette.textPrimary,
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.Bold
                                    )
                                }
                            }
                        }
                    }
                }
            }

            Spacer(Modifier.height(14.dp))
            Button(
                onClick = onDismiss,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp),
                shape = RoundedCornerShape(16.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = palette.accent,
                    contentColor = palette.onAccent
                )
            ) {
                Icon(Icons.Rounded.Check, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("Listo", fontWeight = FontWeight.ExtraBold)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NumpadSheet(
    dialBuffer: String,
    onDigit: (Int) -> Unit,
    onBackspace: () -> Unit,
    onSubmit: () -> Unit,
    onDismiss: () -> Unit
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val palette = LocalBrandPalette.current
    val appearance = LocalAppAppearance.current
    val haptic = LocalHapticFeedback.current

    fun fireHaptic(strongAction: Boolean = false) {
        when (appearance.hapticStrength) {
            HapticStrength.OFF -> Unit
            HapticStrength.LIGHT -> haptic.performHapticFeedback(
                if (strongAction) HapticFeedbackType.LongPress else HapticFeedbackType.TextHandleMove
            )
            HapticStrength.STRONG -> haptic.performHapticFeedback(HapticFeedbackType.LongPress)
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = palette.sheetSurface,
        contentColor = palette.textPrimary,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 26.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Text(
                text = "Marcar Número de Canal",
                fontSize = 19.sp,
                fontWeight = FontWeight.Black,
                color = palette.textPrimary
            )

            Surface(
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(18.dp),
                color = palette.surface,
                border = BorderStroke(1.5.dp, palette.accent.copy(alpha = 0.6f))
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 18.dp, vertical = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(
                        text = "CANAL",
                        color = palette.textSecondary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.ExtraBold
                    )
                    Text(
                        text = if (dialBuffer.isBlank()) "CH ---" else "CH $dialBuffer",
                        color = palette.accentBright,
                        fontSize = 28.sp,
                        fontWeight = FontWeight.Black,
                        letterSpacing = 2.sp
                    )
                }
            }

            val rows = listOf(
                listOf(1, 2, 3),
                listOf(4, 5, 6),
                listOf(7, 8, 9)
            )
            rows.forEach { row ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    row.forEach { digit ->
                        Surface(
                            onClick = {
                                fireHaptic()
                                onDigit(digit)
                            },
                            modifier = Modifier
                                .weight(1f)
                                .height(62.dp),
                            shape = RoundedCornerShape(18.dp),
                            color = palette.controlSurface,
                            border = BorderStroke(1.dp, palette.border.copy(alpha = 0.5f))
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Text(
                                    text = digit.toString(),
                                    color = palette.textPrimary,
                                    fontSize = 24.sp,
                                    fontWeight = FontWeight.Black
                                )
                            }
                        }
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                OutlinedButton(
                    onClick = {
                        fireHaptic()
                        onBackspace()
                    },
                    modifier = Modifier
                        .weight(1f)
                        .height(62.dp),
                    shape = RoundedCornerShape(18.dp),
                    border = BorderStroke(1.dp, palette.border.copy(alpha = 0.6f)),
                    contentPadding = PaddingValues(0.dp)
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.Backspace,
                        contentDescription = "Borrar dígito",
                        tint = palette.textPrimary
                    )
                }
                Surface(
                    onClick = {
                        fireHaptic()
                        onDigit(0)
                    },
                    modifier = Modifier
                        .weight(1f)
                        .height(62.dp),
                    shape = RoundedCornerShape(18.dp),
                    color = palette.controlSurface,
                    border = BorderStroke(1.dp, palette.border.copy(alpha = 0.5f))
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Text(
                            text = "0",
                            color = palette.textPrimary,
                            fontSize = 24.sp,
                            fontWeight = FontWeight.Black
                        )
                    }
                }
                Button(
                    onClick = {
                        fireHaptic(strongAction = true)
                        onSubmit()
                        onDismiss()
                    },
                    enabled = dialBuffer.isNotBlank(),
                    modifier = Modifier
                        .weight(1f)
                        .height(62.dp),
                    shape = RoundedCornerShape(18.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.accent,
                        contentColor = palette.onAccent
                    ),
                    contentPadding = PaddingValues(0.dp)
                ) {
                    Text(
                        text = "Ir ✓",
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Black
                    )
                }
            }
        }
    }
}
