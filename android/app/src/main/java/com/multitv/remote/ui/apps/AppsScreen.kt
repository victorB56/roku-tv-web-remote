package com.multitv.remote.ui.apps

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.DragIndicator
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Input
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.SubcomposeAsyncImage
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.ui.components.TvSelectorPill
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.StatusAmber
import com.multitv.remote.ui.theme.TextPrimary
import com.multitv.remote.ui.theme.TextSecondary
import com.multitv.remote.ui.theme.parseHexColor

@Composable
fun AppsScreen(
    device: TvDevice?,
    liveState: TvLiveState,
    apps: List<TvApp>,
    isLoading: Boolean = false,
    onOpenTvPicker: () -> Unit,
    onOpenInputsSheet: () -> Unit,
    onRefresh: () -> Unit = {},
    onLaunchApp: (TvApp) -> Unit,
    onSwapApps: (String, String) -> Unit,
    onToggleFavorite: (String) -> Unit
) {
    val palette = LocalBrandPalette.current
    val haptic = LocalHapticFeedback.current
    var searchQuery by remember { mutableStateOf("") }
    var onlyFavorites by remember { mutableStateOf(false) }
    var reorderMode by remember { mutableStateOf(false) }
    var swapSourceId by remember(device?.id) { mutableStateOf<String?>(null) }

    val filteredApps = remember(apps, searchQuery, onlyFavorites) {
        val q = searchQuery.trim().lowercase()
        apps.filter { app ->
            (!onlyFavorites || app.isFavorite) &&
                (q.isEmpty() || app.name.lowercase().contains(q))
        }
    }

    val wiggleTransition = rememberInfiniteTransition(label = "appWiggle")
    val wiggleAngle by wiggleTransition.animateFloat(
        initialValue = -1.4f,
        targetValue = 1.4f,
        animationSpec = infiniteRepeatable(
            animation = tween(160, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse
        ),
        label = "wiggleAngle"
    )

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        // Header: TV Selector Pill + Edit/Done button
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            TvSelectorPill(
                device = device,
                poweredOn = liveState.poweredOn,
                onClick = onOpenTvPicker,
                modifier = Modifier.weight(1f)
            )
            Surface(
                onClick = onRefresh,
                shape = CircleShape,
                color = palette.controlSurface,
                border = BorderStroke(1.dp, palette.border.copy(alpha = 0.6f))
            ) {
                Box(
                    modifier = Modifier.size(38.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = "Actualizar apps y entradas",
                        tint = if (isLoading) palette.accentBright else palette.textPrimary,
                        modifier = Modifier.size(18.dp)
                    )
                }
            }
            Surface(
                onClick = {
                    reorderMode = !reorderMode
                    swapSourceId = null
                },
                shape = RoundedCornerShape(999.dp),
                color = if (reorderMode) palette.accent else palette.controlSurface,
                border = BorderStroke(
                    1.dp,
                    if (reorderMode) palette.accentBright else palette.border.copy(alpha = 0.6f)
                )
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    Icon(
                        imageVector = if (reorderMode) Icons.Rounded.Check else Icons.Rounded.Edit,
                        contentDescription = null,
                        tint = if (reorderMode) palette.onAccent else palette.textPrimary,
                        modifier = Modifier.size(15.dp)
                    )
                    Text(
                        text = if (reorderMode) "Listo" else "Ordenar",
                        color = if (reorderMode) palette.onAccent else palette.textPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.ExtraBold
                    )
                }
            }
        }

        // Single Compact Video Input Selector Button (when brand supports inputs)
        if (device?.brand?.supportsInputs == true) {
            val activeInputLabel = liveState.activeInput?.ifBlank { null }
                ?: device.activeInput.ifBlank { "HDMI 1" }
            Surface(
                onClick = onOpenInputsSheet,
                shape = RoundedCornerShape(20.dp),
                color = palette.card,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 11.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.weight(1f)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(36.dp)
                                .clip(RoundedCornerShape(12.dp))
                                .background(palette.accentDim),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Input,
                                contentDescription = null,
                                tint = palette.accentBright,
                                modifier = Modifier.size(18.dp)
                            )
                        }
                        Spacer(Modifier.width(10.dp))
                        Column {
                            Text(
                                text = "ENTRADA DE VIDEO",
                                color = TextSecondary,
                                fontSize = 10.sp,
                                fontWeight = FontWeight.Bold,
                                letterSpacing = 0.8.sp
                            )
                            Text(
                                text = activeInputLabel,
                                color = TextPrimary,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.ExtraBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                        }
                    }
                    Text(
                        text = "Cambiar ▾",
                        color = palette.accentBright,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.ExtraBold
                    )
                }
            }
        }

        // Search Bar + Todas / ★ Filter Pills
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            OutlinedTextField(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                placeholder = { Text("Buscar app...", fontSize = 12.sp, color = TextSecondary) },
                leadingIcon = {
                    Icon(
                        imageVector = Icons.Rounded.Search,
                        contentDescription = null,
                        tint = TextSecondary,
                        modifier = Modifier.size(18.dp)
                    )
                },
                singleLine = true,
                shape = RoundedCornerShape(999.dp),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedContainerColor = palette.controlSurface,
                    unfocusedContainerColor = palette.controlSurface,
                    focusedBorderColor = palette.accent,
                    unfocusedBorderColor = palette.border.copy(alpha = 0.55f),
                    focusedTextColor = palette.textPrimary,
                    unfocusedTextColor = palette.textPrimary
                ),
                modifier = Modifier.weight(1f)
            )
            FilterChipButton(
                label = "Todas",
                selected = !onlyFavorites,
                selectedColor = palette.accentDim,
                selectedBorder = palette.accent,
                selectedText = if (palette.isLight) palette.accent else Color.White,
                onClick = { onlyFavorites = false }
            )
            FilterChipButton(
                label = "★",
                selected = onlyFavorites,
                selectedColor = StatusAmber.copy(alpha = 0.2f),
                selectedBorder = StatusAmber,
                selectedText = StatusAmber,
                onClick = { onlyFavorites = true }
            )
        }

        // Reorder hint banner
        if (reorderMode) {
            val selectedName = apps.firstOrNull { it.id == swapSourceId }?.name
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = palette.accentDim,
                border = BorderStroke(1.dp, palette.accent),
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text(
                        text = if (selectedName != null) {
                            "Toca otra app para intercambiar con \"$selectedName\""
                        } else {
                            "Toca dos apps para intercambiarlas o ★ para favoritas"
                        },
                        color = Color.White,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.weight(1f)
                    )
                    if (swapSourceId != null) {
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = "Cancelar",
                            color = Color.White,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.ExtraBold,
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .background(Color.Black.copy(alpha = 0.4f))
                                .clickable { swapSourceId = null }
                                .padding(horizontal = 8.dp, vertical = 4.dp)
                        )
                    }
                }
            }
        }

        // 3-Column Android Launcher Squircle Grid
        if (filteredApps.isEmpty()) {
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = palette.card,
                border = BorderStroke(1.dp, palette.border),
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(
                    text = "No se encontraron apps con ese filtro.",
                    color = TextSecondary,
                    fontSize = 13.sp,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(24.dp)
                )
            }
        } else {
            LazyVerticalGrid(
                columns = GridCells.Fixed(3),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
                contentPadding = PaddingValues(bottom = 12.dp),
                modifier = Modifier.weight(1f)
            ) {
                items(filteredApps, key = { it.id }) { app ->
                    val isSwapSource = reorderMode && swapSourceId == app.id
                    val rotation = if (reorderMode && !isSwapSource) wiggleAngle else 0f
                    val scale = if (isSwapSource) 1.05f else 1f
                    AppLauncherTile(
                        app = app,
                        reorderMode = reorderMode,
                        isSwapSource = isSwapSource,
                        modifier = Modifier
                            .scale(scale)
                            .rotate(rotation),
                        onClick = {
                            if (reorderMode) {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                val currentSource = swapSourceId
                                if (currentSource == null) {
                                    swapSourceId = app.id
                                } else if (currentSource == app.id) {
                                    swapSourceId = null
                                } else {
                                    onSwapApps(currentSource, app.id)
                                    swapSourceId = null
                                }
                            } else {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onLaunchApp(app)
                            }
                        },
                        onToggleFavorite = {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onToggleFavorite(app.id)
                        }
                    )
                }
            }
        }
    }
}

@Composable
private fun FilterChipButton(
    label: String,
    selected: Boolean,
    selectedColor: Color,
    selectedBorder: Color,
    selectedText: Color,
    onClick: () -> Unit
) {
    val palette = LocalBrandPalette.current
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(999.dp),
        color = if (selected) selectedColor else palette.controlSurface,
        border = BorderStroke(1.dp, if (selected) selectedBorder else palette.border.copy(alpha = 0.55f))
    ) {
        Text(
            text = label,
            color = if (selected) selectedText else TextSecondary,
            fontSize = 12.sp,
            fontWeight = FontWeight.ExtraBold,
            modifier = Modifier.padding(horizontal = 13.dp, vertical = 12.dp)
        )
    }
}

@Composable
private fun AppLauncherTile(
    app: TvApp,
    reorderMode: Boolean,
    isSwapSource: Boolean,
    onClick: () -> Unit,
    onToggleFavorite: () -> Unit,
    modifier: Modifier = Modifier
) {
    val palette = LocalBrandPalette.current
    val baseColor = parseHexColor(app.bgHex)

    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(20.dp),
        color = if (isSwapSource) palette.accentDim else palette.controlSurface,
        border = BorderStroke(
            width = if (isSwapSource) 2.dp else 1.dp,
            color = when {
                isSwapSource -> palette.accent
                reorderMode -> palette.border
                else -> palette.border.copy(alpha = 0.5f)
            }
        ),
        modifier = modifier
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(10.dp)
        ) {
            if (reorderMode) {
                Icon(
                    imageVector = Icons.Rounded.DragIndicator,
                    contentDescription = null,
                    tint = TextSecondary,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .size(14.dp)
                )
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .size(22.dp)
                        .clip(CircleShape)
                        .background(Color.Black.copy(alpha = 0.65f))
                        .clickable(onClick = onToggleFavorite),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        imageVector = if (app.isFavorite) Icons.Rounded.Star else Icons.Rounded.StarBorder,
                        contentDescription = "Favorita",
                        tint = if (app.isFavorite) StatusAmber else TextSecondary,
                        modifier = Modifier.size(14.dp)
                    )
                }
            } else if (app.isFavorite) {
                Icon(
                    imageVector = Icons.Rounded.Star,
                    contentDescription = "Favorita",
                    tint = StatusAmber,
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .size(14.dp)
                )
            }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Box(
                    modifier = Modifier
                        .size(56.dp)
                        .clip(RoundedCornerShape(18.dp))
                        .background(
                            Brush.linearGradient(
                                colors = listOf(baseColor, baseColor.copy(alpha = 0.72f))
                            )
                        ),
                    contentAlignment = Alignment.Center
                ) {
                    if (!app.iconUrl.isNullOrBlank()) {
                        SubcomposeAsyncImage(
                            model = app.iconUrl,
                            contentDescription = app.name,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.fillMaxSize(),
                            error = {
                                AppFallbackGlyph(app)
                            },
                            loading = {
                                AppFallbackGlyph(app)
                            }
                        )
                    } else {
                        AppFallbackGlyph(app)
                    }
                }

                Text(
                    text = app.name,
                    color = TextPrimary,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center
                )
            }
        }
    }
}

@Composable
private fun AppFallbackGlyph(app: TvApp) {
    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center
    ) {
        Text(
            text = app.abbr.ifBlank { app.name.take(2).uppercase() },
            color = Color.White,
            fontSize = 19.sp,
            fontWeight = FontWeight.Black
        )
    }
}
