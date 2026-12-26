package com.multitv.remote.ui.setup

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ArrowForward
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Radar
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.PairingUiState
import com.multitv.remote.data.model.DiscoveredTv
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.protocols.PairingMode
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.OledBlack
import com.multitv.remote.ui.theme.PowerRed
import com.multitv.remote.ui.theme.StatusGreen
import com.multitv.remote.ui.theme.TextPrimary
import com.multitv.remote.ui.theme.TextSecondary
import com.multitv.remote.ui.theme.brandPaletteFor

@Composable
fun SetupWizardScreen(
    discoveredTvs: List<DiscoveredTv>,
    allDiscoveredTvs: List<DiscoveredTv> = discoveredTvs,
    hiddenSavedTvCount: Int = 0,
    isScanning: Boolean,
    pairingState: PairingUiState,
    canClose: Boolean,
    onScanNetwork: (String?) -> Unit,
    onStartPairing: (DiscoveredTv, String, PairingMode) -> Unit,
    onCompletePairing: (String) -> Unit,
    onResetPairing: () -> Unit,
    onFinish: (startInEasyMode: Boolean) -> Unit,
    onCancel: () -> Unit
) {
    var step by remember { mutableIntStateOf(1) }
    var selectedTv by remember { mutableStateOf<DiscoveredTv?>(null) }
    var roomName by remember { mutableStateOf("Sala") }
    var lgPairingMode by remember { mutableStateOf(PairingMode.PROMPT) }
    var pinInput by remember { mutableStateOf("") }
    var showManualIp by remember { mutableStateOf(false) }
    var manualIp by remember { mutableStateOf("") }
    var manualBrand by remember { mutableStateOf(TvBrand.ANDROID_TV) }
    var showAlreadyAdded by remember { mutableStateOf(false) }

    LaunchedEffect(pairingState) {
        if (pairingState is PairingUiState.Paired) {
            step = 4
        }
    }

    val palette = selectedTv?.let { brandPaletteFor(it.brand) } ?: LocalBrandPalette.current

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(OledBlack)
            .padding(horizontal = 18.dp, vertical = 14.dp)
    ) {
        // Top bar with optional back/cancel & progress dots
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            if (step in 2..3) {
                IconButton(
                    onClick = {
                        onResetPairing()
                        pinInput = ""
                        step -= 1
                    },
                    modifier = Modifier.size(36.dp)
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                        contentDescription = "Atrás",
                        tint = TextPrimary
                    )
                }
            } else if (canClose) {
                TextButton(onClick = onCancel) {
                    Text("Cerrar", color = TextSecondary, fontWeight = FontWeight.Bold)
                }
            } else {
                Spacer(Modifier.width(36.dp))
            }

            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                (1..4).forEach { n ->
                    val width = when {
                        n == step -> 26.dp
                        n < step -> 12.dp
                        else -> 8.dp
                    }
                    val color = when {
                        n == step -> palette.accent
                        n < step -> StatusGreen
                        else -> Color(0xFF3F3F46)
                    }
                    Box(
                        modifier = Modifier
                            .height(6.dp)
                            .width(width)
                            .clip(CircleShape)
                            .background(color)
                    )
                }
            }

            Spacer(Modifier.width(36.dp))
        }

        Spacer(Modifier.height(14.dp))

        when (step) {
            1 -> StepWelcome(
                accent = palette.accent,
                cardColor = palette.card,
                borderColor = palette.border,
                onSearchWifi = {
                    step = 2
                    showManualIp = false
                    showAlreadyAdded = false
                    onScanNetwork(null)
                },
                onManualIp = {
                    step = 2
                    showManualIp = true
                }
            )

            2 -> StepRadarScan(
                discoveredTvs = discoveredTvs,
                allDiscoveredTvs = allDiscoveredTvs,
                hiddenSavedTvCount = hiddenSavedTvCount,
                showAlreadyAdded = showAlreadyAdded,
                onToggleShowAlreadyAdded = { showAlreadyAdded = !showAlreadyAdded },
                isScanning = isScanning,
                showManualIp = showManualIp,
                manualIp = manualIp,
                manualBrand = manualBrand,
                onToggleManual = { showManualIp = !showManualIp },
                onManualIpChange = { manualIp = it },
                onManualBrandChange = { manualBrand = it },
                onScanAgain = { onScanNetwork(null) },
                onProbeManualIp = {
                    val trimmed = manualIp.trim()
                    if (trimmed.isNotEmpty()) {
                        onScanNetwork(trimmed)
                    }
                },
                onContinueManualDirectly = {
                    val trimmed = manualIp.trim()
                    if (trimmed.isNotEmpty()) {
                        selectedTv = DiscoveredTv(
                            brand = manualBrand,
                            ip = trimmed,
                            name = manualBrand.displayName,
                            model = "IP manual ($trimmed)",
                            requiresPairing = manualBrand != TvBrand.ROKU
                        )
                        pinInput = ""
                        onResetPairing()
                        step = 3
                    }
                },
                onSelectTv = { tv ->
                    selectedTv = tv
                    pinInput = ""
                    onResetPairing()
                    step = 3
                }
            )

            3 -> StepRoomAndPair(
                tv = selectedTv,
                roomName = roomName,
                onRoomNameChange = { roomName = it },
                lgPairingMode = lgPairingMode,
                onLgModeChange = { lgPairingMode = it },
                pinInput = pinInput,
                onPinChange = { pinInput = it },
                pairingState = pairingState,
                onStartPairing = {
                    val tv = selectedTv ?: return@StepRoomAndPair
                    val mode = if (tv.brand == TvBrand.LG_WEBOS) lgPairingMode else PairingMode.PIN
                    onStartPairing(tv, roomName, mode)
                },
                onCompletePairing = { onCompletePairing(pinInput) }
            )

            4 -> StepReady(
                tvName = selectedTv?.let { "${roomName.ifBlank { "Sala" }} · ${it.brand.displayName}" }
                    ?: "Televisor vinculado",
                accent = palette.accent,
                onFullControl = { onFinish(false) },
                onEasyMode = { onFinish(true) },
                onAddAnother = {
                    selectedTv = null
                    pinInput = ""
                    showAlreadyAdded = false
                    onResetPairing()
                    step = 2
                    onScanNetwork(null)
                }
            )
        }
    }
}

@Composable
private fun StepWelcome(
    accent: Color,
    cardColor: Color,
    borderColor: Color,
    onSearchWifi: () -> Unit,
    onManualIp: () -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween
    ) {
        Spacer(Modifier.height(16.dp))
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Box(
                modifier = Modifier
                    .size(92.dp)
                    .clip(RoundedCornerShape(28.dp))
                    .background(accent.copy(alpha = 0.2f))
                    .border(1.5.dp, accent.copy(alpha = 0.6f), RoundedCornerShape(28.dp)),
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    imageVector = Icons.Rounded.Wifi,
                    contentDescription = null,
                    tint = Color.White,
                    modifier = Modifier.size(44.dp)
                )
            }
            Spacer(Modifier.height(20.dp))
            Text(
                text = "Control Multi-TV",
                fontSize = 26.sp,
                fontWeight = FontWeight.Black,
                color = TextPrimary
            )
            Spacer(Modifier.height(8.dp))
            Text(
                text = "Controla Android TV / Izzi, LG webOS, Roku TV y Fire TV directo por tu Wi-Fi. Sin servidores ni cuentas.",
                fontSize = 13.sp,
                color = TextSecondary,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(horizontal = 12.dp)
            )
            Spacer(Modifier.height(22.dp))

            val highlights = listOf(
                "100% Wi-Fi directo local" to "Descubre y controla tus TVs en la misma red con Wake-on-LAN.",
                "Botones físicos de volumen" to "Usa las teclas laterales del celular para subir o bajar la TV.",
                "Modo Fácil incluido" to "Control clásico con botones grandes y accesos personalizables."
            )
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                highlights.forEach { (title, subtitle) ->
                    Surface(
                        shape = RoundedCornerShape(18.dp),
                        color = cardColor,
                        border = BorderStroke(1.dp, borderColor),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column(modifier = Modifier.padding(14.dp)) {
                            Text(title, color = TextPrimary, fontSize = 13.sp, fontWeight = FontWeight.ExtraBold)
                            Text(subtitle, color = TextSecondary, fontSize = 12.sp, modifier = Modifier.padding(top = 2.dp))
                        }
                    }
                }
            }
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 20.dp, bottom = 8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Button(
                onClick = onSearchWifi,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(54.dp),
                shape = RoundedCornerShape(18.dp),
                colors = ButtonDefaults.buttonColors(containerColor = accent)
            ) {
                Text("Buscar mis TVs en Wi-Fi", fontSize = 15.sp, fontWeight = FontWeight.ExtraBold, color = Color.White)
                Spacer(Modifier.width(6.dp))
                Icon(Icons.AutoMirrored.Rounded.ArrowForward, contentDescription = null, tint = Color.White)
            }
            TextButton(
                onClick = onManualIp,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text("Ingresar IP manualmente", color = TextSecondary, fontWeight = FontWeight.Bold)
            }
        }
    }
}

@Composable
private fun StepRadarScan(
    discoveredTvs: List<DiscoveredTv>,
    allDiscoveredTvs: List<DiscoveredTv>,
    hiddenSavedTvCount: Int,
    showAlreadyAdded: Boolean,
    onToggleShowAlreadyAdded: () -> Unit,
    isScanning: Boolean,
    showManualIp: Boolean,
    manualIp: String,
    manualBrand: TvBrand,
    onToggleManual: () -> Unit,
    onManualIpChange: (String) -> Unit,
    onManualBrandChange: (TvBrand) -> Unit,
    onScanAgain: () -> Unit,
    onProbeManualIp: () -> Unit,
    onContinueManualDirectly: () -> Unit,
    onSelectTv: (DiscoveredTv) -> Unit
) {
    val palette = LocalBrandPalette.current
    val displayedTvs = if (showAlreadyAdded) allDiscoveredTvs else discoveredTvs
    val visibleKeySet = remember(discoveredTvs) {
        discoveredTvs.map { "${it.brand}:${it.ip.trim()}" }.toSet()
    }
    val infiniteTransition = rememberInfiniteTransition(label = "radar")
    val pulse by infiniteTransition.animateFloat(
        initialValue = 0.75f,
        targetValue = 1.45f,
        animationSpec = infiniteRepeatable(
            animation = tween(1500, easing = LinearEasing),
            repeatMode = RepeatMode.Restart
        ),
        label = "radarPulse"
    )

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("Radar Wi-Fi", fontSize = 20.sp, fontWeight = FontWeight.Black, color = TextPrimary)
                Text(
                    text = if (isScanning) "Buscando Android TV, LG, Roku y Fire TV..." else "Selecciona tu televisor para vincular",
                    fontSize = 12.sp,
                    color = TextSecondary
                )
            }
            IconButton(onClick = onScanAgain, enabled = !isScanning) {
                Icon(Icons.Rounded.Refresh, contentDescription = "Volver a escanear", tint = palette.accentBright)
            }
        }

        if (isScanning) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(120.dp),
                contentAlignment = Alignment.Center
            ) {
                Box(
                    modifier = Modifier
                        .size(72.dp)
                        .scale(pulse)
                        .border(2.dp, palette.accent.copy(alpha = (1.5f - pulse).coerceIn(0f, 0.7f)), CircleShape)
                )
                Box(
                    modifier = Modifier
                        .size(64.dp)
                        .clip(CircleShape)
                        .background(palette.accentDim),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(Icons.Rounded.Radar, contentDescription = null, tint = palette.accentBright, modifier = Modifier.size(30.dp))
                }
            }
        }

        if (hiddenSavedTvCount > 0 && !isScanning) {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = Color(0xFF14151D),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.08f)),
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    val noteText = if (showAlreadyAdded) {
                        if (hiddenSavedTvCount == 1) "Mostrando 1 TV ya agregada"
                        else "Mostrando $hiddenSavedTvCount TVs ya agregadas"
                    } else {
                        if (hiddenSavedTvCount == 1) "Se ocultó 1 TV ya agregada"
                        else "Se ocultaron $hiddenSavedTvCount TVs ya agregadas"
                    }
                    Text(
                        text = noteText,
                        color = TextSecondary,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier
                            .weight(1f)
                            .padding(end = 8.dp)
                    )
                    Surface(
                        onClick = onToggleShowAlreadyAdded,
                        shape = RoundedCornerShape(999.dp),
                        color = if (showAlreadyAdded) palette.accentDim else Color(0xFF20222E),
                        border = BorderStroke(
                            1.dp,
                            if (showAlreadyAdded) palette.accent else Color.White.copy(alpha = 0.14f)
                        )
                    ) {
                        Text(
                            text = if (showAlreadyAdded) "Ocultar agregadas" else "Mostrar ya agregadas",
                            color = if (showAlreadyAdded) Color.White else palette.accentBright,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp)
                        )
                    }
                }
            }
        }

        if (displayedTvs.isEmpty() && !isScanning) {
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = Color(0xFF14151D),
                border = BorderStroke(
                    1.dp,
                    if (hiddenSavedTvCount > 0 && !showAlreadyAdded) {
                        StatusGreen.copy(alpha = 0.35f)
                    } else {
                        Color.White.copy(alpha = 0.1f)
                    }
                ),
                modifier = Modifier.fillMaxWidth()
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    if (hiddenSavedTvCount > 0 && !showAlreadyAdded) {
                        Icon(
                            imageVector = Icons.Rounded.CheckCircle,
                            contentDescription = null,
                            tint = StatusGreen,
                            modifier = Modifier.size(28.dp)
                        )
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = "Todas las TVs encontradas ya están agregadas",
                            color = TextPrimary,
                            fontWeight = FontWeight.Bold,
                            fontSize = 13.sp,
                            textAlign = TextAlign.Center
                        )
                        Text(
                            text = "Si deseas re-vincular una TV existente, toca \"Mostrar ya agregadas\" arriba o ingresa su IP manualmente.",
                            color = TextSecondary,
                            fontSize = 12.sp,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 4.dp)
                        )
                    } else {
                        Text("No se detectaron TVs automáticamente", color = TextPrimary, fontWeight = FontWeight.Bold, fontSize = 13.sp)
                        Text(
                            "Asegúrate de que tu teléfono y tu TV estén en el mismo Wi-Fi o ingresa su IP local abajo.",
                            color = TextSecondary,
                            fontSize = 12.sp,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 4.dp)
                        )
                    }
                }
            }
        } else {
            displayedTvs.forEach { tv ->
                val tvPalette = brandPaletteFor(tv.brand)
                val isAlreadySaved = showAlreadyAdded && "${tv.brand}:${tv.ip.trim()}" !in visibleKeySet
                Surface(
                    onClick = { onSelectTv(tv) },
                    shape = RoundedCornerShape(18.dp),
                    color = tvPalette.card,
                    border = BorderStroke(1.dp, tvPalette.border),
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Row(
                        modifier = Modifier.padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Box(
                            modifier = Modifier
                                .size(44.dp)
                                .clip(RoundedCornerShape(14.dp))
                                .background(tvPalette.accentDim),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(Icons.Rounded.Tv, contentDescription = null, tint = tvPalette.accentBright)
                        }
                        Spacer(Modifier.width(12.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Text(
                                    text = tv.name.ifBlank { tv.brand.displayName },
                                    color = TextPrimary,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f, fill = false)
                                )
                                if (isAlreadySaved) {
                                    Box(
                                        modifier = Modifier
                                            .clip(RoundedCornerShape(6.dp))
                                            .background(StatusGreen.copy(alpha = 0.16f))
                                            .padding(horizontal = 6.dp, vertical = 2.dp)
                                    ) {
                                        Text(
                                            text = "Ya agregada",
                                            color = StatusGreen,
                                            fontSize = 10.sp,
                                            fontWeight = FontWeight.Bold
                                        )
                                    }
                                }
                            }
                            Text(
                                text = "${tv.brand.displayName} · ${tv.ip}",
                                color = tvPalette.accentBright,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold
                            )
                            if (tv.protocolHint.isNotBlank()) {
                                Text(tv.protocolHint, color = TextSecondary, fontSize = 11.sp)
                            }
                        }
                        Icon(Icons.AutoMirrored.Rounded.ArrowForward, contentDescription = null, tint = TextSecondary)
                    }
                }
            }
        }

        TextButton(
            onClick = onToggleManual,
            modifier = Modifier.align(Alignment.CenterHorizontally)
        ) {
            Text(
                text = if (showManualIp) "Ocultar IP manual" else "Ingresar IP manualmente",
                color = palette.accentBright,
                fontWeight = FontWeight.Bold
            )
        }

        if (showManualIp) {
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = Color(0xFF14151D),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.12f)),
                modifier = Modifier.fillMaxWidth()
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Text("Agregar por IP local", color = TextPrimary, fontWeight = FontWeight.ExtraBold, fontSize = 14.sp)
                    OutlinedTextField(
                        value = manualIp,
                        onValueChange = onManualIpChange,
                        label = { Text("Dirección IP de la TV") },
                        placeholder = { Text("Ej. 192.168.1.50") },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                        modifier = Modifier.fillMaxWidth(),
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedBorderColor = palette.accent,
                            unfocusedBorderColor = Color.White.copy(alpha = 0.2f),
                            focusedTextColor = TextPrimary,
                            unfocusedTextColor = TextPrimary
                        )
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        TvBrand.entries.forEach { brand ->
                            val selected = manualBrand == brand
                            val bp = brandPaletteFor(brand)
                            Surface(
                                onClick = { onManualBrandChange(brand) },
                                modifier = Modifier.weight(1f),
                                shape = RoundedCornerShape(12.dp),
                                color = if (selected) bp.accent else Color(0xFF20222E)
                            ) {
                                Text(
                                    text = brand.displayName.substringBefore(" "),
                                    color = Color.White,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.Bold,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.padding(vertical = 8.dp, horizontal = 4.dp)
                                )
                            }
                        }
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        OutlinedButton(
                            onClick = onProbeManualIp,
                            enabled = manualIp.isNotBlank() && !isScanning,
                            modifier = Modifier.weight(1f),
                            shape = RoundedCornerShape(14.dp)
                        ) {
                            Text("Detectar", color = TextPrimary, fontWeight = FontWeight.Bold)
                        }
                        Button(
                            onClick = onContinueManualDirectly,
                            enabled = manualIp.isNotBlank(),
                            modifier = Modifier.weight(1f),
                            shape = RoundedCornerShape(14.dp),
                            colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
                        ) {
                            Text("Continuar", color = Color.White, fontWeight = FontWeight.ExtraBold)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StepRoomAndPair(
    tv: DiscoveredTv?,
    roomName: String,
    onRoomNameChange: (String) -> Unit,
    lgPairingMode: PairingMode,
    onLgModeChange: (PairingMode) -> Unit,
    pinInput: String,
    onPinChange: (String) -> Unit,
    pairingState: PairingUiState,
    onStartPairing: () -> Unit,
    onCompletePairing: () -> Unit
) {
    if (tv == null) return
    val palette = brandPaletteFor(tv.brand)
    val quickRooms = listOf("Sala", "Recámara", "Cocina", "Estudio")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Surface(
            shape = RoundedCornerShape(18.dp),
            color = palette.card,
            border = BorderStroke(1.dp, palette.border),
            modifier = Modifier.fillMaxWidth()
        ) {
            Row(
                modifier = Modifier.padding(14.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Icon(Icons.Rounded.Tv, contentDescription = null, tint = palette.accentBright, modifier = Modifier.size(28.dp))
                Spacer(Modifier.width(12.dp))
                Column {
                    Text(tv.name.ifBlank { tv.brand.displayName }, color = TextPrimary, fontSize = 15.sp, fontWeight = FontWeight.Black)
                    Text("${tv.brand.displayName} · ${tv.ip}", color = palette.accentBright, fontSize = 12.sp, fontWeight = FontWeight.Bold)
                }
            }
        }

        // 1. Room quick chips + editable custom room TextField
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("1. Habitación", color = TextPrimary, fontSize = 14.sp, fontWeight = FontWeight.ExtraBold)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                quickRooms.forEach { preset ->
                    val selected = roomName.equals(preset, ignoreCase = true)
                    Surface(
                        onClick = { onRoomNameChange(preset) },
                        modifier = Modifier.weight(1f),
                        shape = RoundedCornerShape(14.dp),
                        color = if (selected) palette.accent else Color(0xFF1B1C26),
                        border = BorderStroke(1.dp, if (selected) palette.accentBright else Color.White.copy(alpha = 0.1f))
                    ) {
                        Text(
                            text = preset,
                            color = Color.White,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(vertical = 10.dp)
                        )
                    }
                }
            }
            OutlinedTextField(
                value = roomName,
                onValueChange = onRoomNameChange,
                label = { Text("Nombre personalizado de habitación") },
                leadingIcon = { Icon(Icons.Rounded.Edit, contentDescription = null, tint = palette.accentBright) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words),
                modifier = Modifier.fillMaxWidth(),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = palette.accent,
                    unfocusedBorderColor = Color.White.copy(alpha = 0.2f),
                    focusedTextColor = TextPrimary,
                    unfocusedTextColor = TextPrimary
                )
            )
        }

        // 2. Brand-specific pairing instructions & controls
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("2. Vinculación (${tv.brand.displayName})", color = TextPrimary, fontSize = 14.sp, fontWeight = FontWeight.ExtraBold)

            if (tv.brand == TvBrand.LG_WEBOS) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    val modes = listOf(
                        PairingMode.PROMPT to "Aviso en TV (Aceptar)",
                        PairingMode.PIN to "PIN de 8 dígitos"
                    )
                    modes.forEach { (mode, label) ->
                        val selected = lgPairingMode == mode
                        Surface(
                            onClick = { onLgModeChange(mode) },
                            modifier = Modifier.weight(1f),
                            shape = RoundedCornerShape(14.dp),
                            color = if (selected) palette.accentDim else Color(0xFF1B1C26),
                            border = BorderStroke(1.dp, if (selected) palette.accent else Color.White.copy(alpha = 0.12f))
                        ) {
                            Text(
                                text = label,
                                color = Color.White,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Bold,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.padding(vertical = 10.dp, horizontal = 6.dp)
                            )
                        }
                    }
                }
            }

            val instructionText = when (tv.brand) {
                TvBrand.ROKU -> "Roku TV no requiere PIN. Toca Vincular para conectar en 1 toque por ECP."
                TvBrand.LG_WEBOS -> if (lgPairingMode == PairingMode.PROMPT) {
                    "Toca Iniciar y presiona \"Aceptar\" en el aviso que aparecerá en tu pantalla LG."
                } else {
                    "Toca Iniciar y escribe el PIN de 8 dígitos mostrado en tu TV LG."
                }
                TvBrand.FIRE_TV -> "Toca Iniciar y escribe el PIN de 4 dígitos que aparecerá en tu Fire TV."
                TvBrand.ANDROID_TV -> "Toca Iniciar y escribe el código hexadecimal de 6 caracteres (0–9, A–F) mostrado en tu TV."
            }
            Text(instructionText, color = TextSecondary, fontSize = 12.sp)

            when (pairingState) {
                is PairingUiState.InProgress -> {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center
                    ) {
                        CircularProgressIndicator(
                            color = palette.accentBright,
                            modifier = Modifier.size(22.dp),
                            strokeWidth = 2.5.dp
                        )
                        Spacer(Modifier.width(10.dp))
                        Text(pairingState.message, color = TextPrimary, fontSize = 13.sp, fontWeight = FontWeight.Bold)
                    }
                }

                is PairingUiState.PromptWaiting -> {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = palette.accentDim,
                        border = BorderStroke(1.dp, palette.accent),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Column(
                            modifier = Modifier.padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Text(pairingState.message, color = Color.White, fontSize = 13.sp, fontWeight = FontWeight.Bold)
                            Button(
                                onClick = onCompletePairing,
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(14.dp),
                                colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
                            ) {
                                Text("Ya presioné Aceptar en la TV", color = Color.White, fontWeight = FontWeight.ExtraBold)
                            }
                        }
                    }
                }

                is PairingUiState.PinRequired -> {
                    val maxLen = pairingState.length.coerceIn(4, 8)
                    val hint = if (pairingState.isHex) "Código hex de $maxLen caracteres (0–9, A–F)" else "PIN de $maxLen dígitos"
                    OutlinedTextField(
                        value = pinInput,
                        onValueChange = { raw ->
                            val filtered = if (pairingState.isHex) {
                                raw.uppercase().filter { it in '0'..'9' || it in 'A'..'F' }
                            } else {
                                raw.filter { it.isDigit() }
                            }
                            onPinChange(filtered.take(maxLen))
                        },
                        label = { Text(hint) },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.Characters,
                            keyboardType = if (pairingState.isHex) KeyboardType.Ascii else KeyboardType.Number
                        ),
                        modifier = Modifier.fillMaxWidth(),
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedBorderColor = palette.accent,
                            unfocusedBorderColor = Color.White.copy(alpha = 0.25f),
                            focusedTextColor = TextPrimary,
                            unfocusedTextColor = TextPrimary
                        )
                    )
                    Button(
                        onClick = onCompletePairing,
                        enabled = pinInput.length == maxLen,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(50.dp),
                        shape = RoundedCornerShape(16.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
                    ) {
                        Text("Confirmar código", color = Color.White, fontWeight = FontWeight.ExtraBold, fontSize = 15.sp)
                    }
                }

                is PairingUiState.Error -> {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = PowerRed.copy(alpha = 0.16f),
                        border = BorderStroke(1.dp, PowerRed.copy(alpha = 0.5f)),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Text(
                            text = pairingState.message,
                            color = Color(0xFFFCA5A5),
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(12.dp)
                        )
                    }
                    Button(
                        onClick = onStartPairing,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(50.dp),
                        shape = RoundedCornerShape(16.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
                    ) {
                        Text("Reintentar vinculación", color = Color.White, fontWeight = FontWeight.ExtraBold)
                    }
                }

                PairingUiState.Idle, is PairingUiState.Paired -> {
                    Button(
                        onClick = onStartPairing,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(52.dp),
                        shape = RoundedCornerShape(16.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = palette.accent)
                    ) {
                        Text(
                            text = if (tv.brand == TvBrand.ROKU) "Conectar en 1 toque" else "Iniciar vinculación",
                            color = Color.White,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.ExtraBold
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun StepReady(
    tvName: String,
    accent: Color,
    onFullControl: () -> Unit,
    onEasyMode: () -> Unit,
    onAddAnother: () -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(vertical = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween
    ) {
        Spacer(Modifier.height(12.dp))
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(
                imageVector = Icons.Rounded.CheckCircle,
                contentDescription = null,
                tint = StatusGreen,
                modifier = Modifier.size(78.dp)
            )
            Spacer(Modifier.height(16.dp))
            Text("¡Lista para usar!", fontSize = 24.sp, fontWeight = FontWeight.Black, color = TextPrimary)
            Spacer(Modifier.height(6.dp))
            Text(
                text = "$tvName quedó guardada en tu teléfono.",
                color = TextSecondary,
                fontSize = 13.sp,
                textAlign = TextAlign.Center
            )
        }

        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Button(
                onClick = onFullControl,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(54.dp),
                shape = RoundedCornerShape(18.dp),
                colors = ButtonDefaults.buttonColors(containerColor = accent)
            ) {
                Text("Control Completo", color = Color.White, fontSize = 15.sp, fontWeight = FontWeight.ExtraBold)
            }
            OutlinedButton(
                onClick = onEasyMode,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(52.dp),
                shape = RoundedCornerShape(18.dp),
                border = BorderStroke(1.5.dp, Color.White.copy(alpha = 0.24f))
            ) {
                Text("Modo Fácil (Control Clásico)", color = TextPrimary, fontSize = 14.sp, fontWeight = FontWeight.ExtraBold)
            }
            TextButton(
                onClick = onAddAnother,
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(Icons.Rounded.Add, contentDescription = null, tint = TextSecondary, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(4.dp))
                Text("Agregar otra TV ahora", color = TextSecondary, fontWeight = FontWeight.Bold)
            }
        }
    }
}
