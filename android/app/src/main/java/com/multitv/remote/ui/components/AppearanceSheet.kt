package com.multitv.remote.ui.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Contrast
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material.icons.rounded.WbSunny
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.AppThemePreset
import com.multitv.remote.data.model.AppearanceSettings
import com.multitv.remote.data.model.ButtonScale
import com.multitv.remote.data.model.DefaultNavMode
import com.multitv.remote.data.model.HapticStrength
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.previewSwatchFor

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppearanceSheet(
    appearance: AppearanceSettings,
    activeBrand: TvBrand,
    onUpdateAppearance: ((AppearanceSettings) -> AppearanceSettings) -> Unit,
    onDismiss: () -> Unit
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val palette = LocalBrandPalette.current
    val haptic = LocalHapticFeedback.current
    val isDaylight = appearance.themePreset == AppThemePreset.DAYLIGHT

    fun fireHaptic(strength: HapticStrength = appearance.hapticStrength) {
        when (strength) {
            HapticStrength.OFF -> Unit
            HapticStrength.LIGHT -> haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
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
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 18.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)
        ) {
            // Header
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Box(
                    modifier = Modifier
                        .size(42.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .background(palette.accentDim)
                        .border(1.dp, palette.accent.copy(alpha = 0.5f), RoundedCornerShape(14.dp)),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Palette,
                        contentDescription = null,
                        tint = palette.accentBright,
                        modifier = Modifier.size(22.dp)
                    )
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = "Tema y Personalización",
                        fontSize = 19.sp,
                        fontWeight = FontWeight.Black,
                        color = palette.textPrimary
                    )
                    Text(
                        text = "Ajusta colores, fondo OLED, vibración y tamaño del control",
                        fontSize = 12.sp,
                        color = palette.textSecondary
                    )
                }
            }

            // 1. Color Theme Grid (8 presets in 4x2 grid)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "Tema visual",
                    fontSize = 12.sp,
                    fontWeight = FontWeight.ExtraBold,
                    color = palette.textSecondary
                )
                val rows = AppThemePreset.entries.chunked(2)
                rows.forEach { rowPresets ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        rowPresets.forEach { preset ->
                            val selected = appearance.themePreset == preset
                            val swatchColor = previewSwatchFor(preset, activeBrand)
                            val isLightPreset = preset == AppThemePreset.DAYLIGHT
                            Surface(
                                onClick = {
                                    fireHaptic()
                                    onUpdateAppearance { it.copy(themePreset = preset) }
                                },
                                modifier = Modifier.weight(1f),
                                shape = RoundedCornerShape(16.dp),
                                color = if (selected) palette.accentDim else palette.controlSurface,
                                border = BorderStroke(
                                    width = if (selected) 1.5.dp else 1.dp,
                                    color = if (selected) palette.accent else palette.border.copy(alpha = 0.45f)
                                )
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 10.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(9.dp)
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(26.dp)
                                            .clip(CircleShape)
                                            .background(if (isLightPreset) Color(0xFFF8FAFC) else swatchColor)
                                            .border(
                                                width = if (isLightPreset) 2.dp else 1.5.dp,
                                                color = if (isLightPreset) swatchColor else Color.White.copy(alpha = 0.45f),
                                                shape = CircleShape
                                            ),
                                        contentAlignment = Alignment.Center
                                    ) {
                                        when {
                                            selected -> Icon(
                                                imageVector = Icons.Rounded.Check,
                                                contentDescription = null,
                                                tint = if (preset == AppThemePreset.PURE_OLED || preset == AppThemePreset.AMBER_GOLD) {
                                                    Color(0xFF09090B)
                                                } else if (isLightPreset) {
                                                    swatchColor
                                                } else {
                                                    Color.White
                                                },
                                                modifier = Modifier.size(15.dp)
                                            )
                                            isLightPreset -> Icon(
                                                imageVector = Icons.Rounded.WbSunny,
                                                contentDescription = null,
                                                tint = swatchColor,
                                                modifier = Modifier.size(14.dp)
                                            )
                                        }
                                    }
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = preset.displayName,
                                            color = palette.textPrimary,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.ExtraBold,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis
                                        )
                                        Text(
                                            text = if (preset == AppThemePreset.AUTO_BRAND) {
                                                activeBrand.displayName
                                            } else {
                                                preset.subtitle
                                            },
                                            color = palette.textSecondary,
                                            fontSize = 10.sp,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 2. Pure Black OLED Switch (disabled when DAYLIGHT is active)
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = palette.controlSurface,
                border = BorderStroke(1.dp, palette.border.copy(alpha = 0.45f)),
                modifier = Modifier
                    .fillMaxWidth()
                    .alpha(if (isDaylight) 0.5f else 1f)
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Contrast,
                        contentDescription = null,
                        tint = palette.accentBright,
                        modifier = Modifier.size(20.dp)
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Negro OLED puro (#000000)",
                            color = palette.textPrimary,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                        Text(
                            text = if (isDaylight) {
                                "No aplica en el tema Claro / Día"
                            } else if (appearance.pureBlackOled) {
                                "Fondo negro absoluto para pantallas AMOLED"
                            } else {
                                "Fondo oscuro tintado con el color del tema"
                            },
                            color = palette.textSecondary,
                            fontSize = 11.sp
                        )
                    }
                    Switch(
                        checked = appearance.pureBlackOled && !isDaylight,
                        enabled = !isDaylight,
                        onCheckedChange = { checked ->
                            fireHaptic()
                            onUpdateAppearance { it.copy(pureBlackOled = checked) }
                        },
                        colors = SwitchDefaults.colors(
                            checkedThumbColor = palette.onAccent,
                            checkedTrackColor = palette.accent
                        )
                    )
                }
            }

            // 3. Haptic Strength Segmented Pills
            SegmentedOptionRow(
                title = "Vibración háptica",
                options = HapticStrength.entries.map { it to it.shortLabel },
                selected = appearance.hapticStrength,
                onSelect = { strength ->
                    fireHaptic(strength)
                    onUpdateAppearance { it.copy(hapticStrength = strength) }
                }
            )

            // 4. Button Scale Segmented Pills
            SegmentedOptionRow(
                title = "Tamaño de botones",
                options = ButtonScale.entries.map { it to it.displayName },
                selected = appearance.buttonScale,
                onSelect = { scale ->
                    fireHaptic()
                    onUpdateAppearance { it.copy(buttonScale = scale) }
                }
            )

            // 5. Default Navigation Mode Segmented Pills
            SegmentedOptionRow(
                title = "Navegación inicial",
                options = DefaultNavMode.entries.map { it to it.shortLabel },
                selected = appearance.defaultNavMode,
                onSelect = { navMode ->
                    fireHaptic()
                    onUpdateAppearance { it.copy(defaultNavMode = navMode) }
                }
            )

            // 6. Hardware Volume Keys Switch
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = palette.controlSurface,
                border = BorderStroke(1.dp, palette.border.copy(alpha = 0.45f)),
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.VolumeUp,
                        contentDescription = null,
                        tint = palette.accentBright,
                        modifier = Modifier.size(20.dp)
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Botones físicos de volumen del teléfono",
                            color = palette.textPrimary,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                        Text(
                            text = "Controla el volumen de la TV con las teclas laterales",
                            color = palette.textSecondary,
                            fontSize = 11.sp
                        )
                    }
                    Switch(
                        checked = appearance.hardwareVolumeKeys,
                        onCheckedChange = { checked ->
                            fireHaptic()
                            onUpdateAppearance { it.copy(hardwareVolumeKeys = checked) }
                        },
                        colors = SwitchDefaults.colors(
                            checkedThumbColor = palette.onAccent,
                            checkedTrackColor = palette.accent
                        )
                    )
                }
            }

            // Done button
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
                Text("Listo", fontWeight = FontWeight.ExtraBold, fontSize = 14.sp)
            }
        }
    }
}

@Composable
private fun <T> SegmentedOptionRow(
    title: String,
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit
) {
    val palette = LocalBrandPalette.current
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            text = title,
            fontSize = 12.sp,
            fontWeight = FontWeight.ExtraBold,
            color = palette.textSecondary
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            options.forEach { (value, label) ->
                val isSelected = value == selected
                Surface(
                    onClick = { onSelect(value) },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                    color = if (isSelected) palette.accent else palette.controlSurface,
                    border = BorderStroke(
                        width = 1.dp,
                        color = if (isSelected) palette.accentBright else palette.border.copy(alpha = 0.45f)
                    )
                ) {
                    Box(
                        modifier = Modifier.padding(vertical = 10.dp, horizontal = 6.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        Text(
                            text = label,
                            color = if (isSelected) palette.onAccent else palette.textPrimary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.ExtraBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                }
            }
        }
    }
}
