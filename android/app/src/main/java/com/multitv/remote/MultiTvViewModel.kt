package com.multitv.remote

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.multitv.remote.data.AppPreferences
import com.multitv.remote.data.DeviceStore
import com.multitv.remote.data.model.DiscoveredTv
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.data.model.VideoInput
import com.multitv.remote.protocols.PairingMode
import com.multitv.remote.protocols.PairingResult
import com.multitv.remote.protocols.TvDriverRegistry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.util.UUID

enum class MainTab {
    REMOTE,
    APPS,
    VOICE,
    EASY
}

sealed class PairingUiState {
    data object Idle : PairingUiState()
    data class InProgress(val message: String) : PairingUiState()
    data class PromptWaiting(val device: TvDevice, val message: String) : PairingUiState()
    data class PinRequired(
        val device: TvDevice,
        val length: Int,
        val isHex: Boolean,
        val message: String
    ) : PairingUiState()
    data class Paired(val device: TvDevice) : PairingUiState()
    data class Error(val message: String) : PairingUiState()
}

data class MultiTvUiState(
    val preferences: AppPreferences = AppPreferences(),
    val loadedPreferences: Boolean = false,
    val activeTab: MainTab = MainTab.REMOTE,
    val showSetupWizard: Boolean = false,
    val liveState: TvLiveState = TvLiveState(),
    val apps: List<TvApp> = emptyList(),
    val inputs: List<VideoInput> = emptyList(),
    val isLoadingApps: Boolean = false,
    val toastMessage: String? = null,
    val discoveredTvs: List<DiscoveredTv> = emptyList(),
    val isScanning: Boolean = false,
    val pairingState: PairingUiState = PairingUiState.Idle,
    val dialBuffer: String = ""
) {
    val activeDevice: TvDevice?
        get() = preferences.activeDevice
}

class MultiTvViewModel(application: Application) : AndroidViewModel(application) {

    private val deviceStore = DeviceStore(application.applicationContext)
    private val registry = TvDriverRegistry(application.applicationContext)

    private val _uiState = MutableStateFlow(MultiTvUiState())
    val uiState: StateFlow<MultiTvUiState> = _uiState.asStateFlow()

    private var toastJob: Job? = null
    private var refreshJob: Job? = null
    private var lastLoadedDeviceId: String? = null

    init {
        viewModelScope.launch {
            deviceStore.preferencesFlow.collect { prefs ->
                val active = prefs.activeDevice
                val shouldShowWizard = if (!_uiState.value.loadedPreferences) {
                    prefs.devices.isEmpty()
                } else if (prefs.devices.isEmpty()) {
                    true
                } else {
                    _uiState.value.showSetupWizard
                }

                val targetTab = if (!_uiState.value.loadedPreferences && prefs.easyModeEnabled) {
                    MainTab.EASY
                } else {
                    _uiState.value.activeTab
                }

                _uiState.update { current ->
                    current.copy(
                        preferences = prefs,
                        loadedPreferences = true,
                        showSetupWizard = shouldShowWizard,
                        activeTab = targetTab,
                        apps = if (active != null && current.apps.isNotEmpty() && lastLoadedDeviceId == active.id) {
                            applyDeviceAppPreferences(current.apps, active)
                        } else {
                            current.apps
                        }
                    )
                }

                if (active != null && active.id != lastLoadedDeviceId) {
                    lastLoadedDeviceId = active.id
                    refreshActiveDeviceState(active)
                } else if (active == null) {
                    lastLoadedDeviceId = null
                    _uiState.update {
                        it.copy(
                            liveState = TvLiveState(),
                            apps = emptyList(),
                            inputs = emptyList()
                        )
                    }
                }
            }
        }
    }

    fun selectTab(tab: MainTab) {
        _uiState.update { it.copy(activeTab = tab) }
        viewModelScope.launch {
            deviceStore.setEasyModeEnabled(tab == MainTab.EASY)
        }
    }

    fun openSetupWizard() {
        _uiState.update {
            it.copy(
                showSetupWizard = true,
                pairingState = PairingUiState.Idle
            )
        }
    }

    fun closeSetupWizard(startInEasyMode: Boolean = false) {
        val nextTab = if (startInEasyMode) MainTab.EASY else MainTab.REMOTE
        _uiState.update {
            it.copy(
                showSetupWizard = false,
                activeTab = nextTab,
                pairingState = PairingUiState.Idle
            )
        }
        viewModelScope.launch {
            deviceStore.setEasyModeEnabled(startInEasyMode)
        }
    }

    fun selectDevice(deviceId: String) {
        viewModelScope.launch {
            deviceStore.setActiveDevice(deviceId)
            val chosen = _uiState.value.preferences.devices.firstOrNull { it.id == deviceId }
            if (chosen != null) {
                showToast("TV activa: ${chosen.room} · ${chosen.brand.displayName}")
            }
        }
    }

    fun removeDevice(deviceId: String) {
        viewModelScope.launch {
            registry.disconnect(deviceId)
            deviceStore.removeDevice(deviceId)
            showToast("Televisor eliminado")
        }
    }

    fun refreshActiveDeviceState(explicitDevice: TvDevice? = null) {
        val device = explicitDevice ?: _uiState.value.activeDevice ?: return
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch(Dispatchers.IO) {
            _uiState.update { it.copy(isLoadingApps = true) }

            val liveResult = runCatching { registry.getLiveState(device) }.getOrNull()
            val live = liveResult?.getOrNull() ?: TvLiveState(
                online = false,
                poweredOn = false,
                activeInput = device.activeInput.ifBlank { null }
            )

            val appsResult = runCatching { registry.getApps(device) }.getOrNull()
            val rawApps = appsResult?.getOrNull().orEmpty().ifEmpty { fallbackAppsFor(device.brand) }
            val orderedApps = applyDeviceAppPreferences(rawApps, device)

            val inputsResult = if (device.brand.supportsInputs) {
                runCatching { registry.getInputs(device) }.getOrNull()
            } else {
                null
            }
            val rawInputs = inputsResult?.getOrNull().orEmpty().ifEmpty {
                if (device.brand.supportsInputs) fallbackInputs(device.activeInput) else emptyList()
            }

            _uiState.update { current ->
                if (current.activeDevice?.id != device.id) return@update current
                current.copy(
                    liveState = live,
                    apps = orderedApps,
                    inputs = rawInputs,
                    isLoadingApps = false
                )
            }
        }
    }

    fun sendKey(key: RemoteKey, toastLabel: String? = null) {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch(Dispatchers.IO) {
            val result = registry.sendKey(device, key)
            if (result.isSuccess) {
                if (toastLabel != null) showToast(toastLabel)
                updateOptimisticStateForKey(key)
            } else {
                showToast("Sin respuesta de ${device.room}")
            }
        }
    }

    fun togglePower() {
        val device = _uiState.value.activeDevice ?: return
        val currentlyOn = _uiState.value.liveState.poweredOn
        viewModelScope.launch(Dispatchers.IO) {
            if (currentlyOn) {
                val res = registry.sendKey(device, RemoteKey.POWER_OFF)
                if (res.isSuccess) {
                    _uiState.update { it.copy(liveState = it.liveState.copy(poweredOn = false)) }
                    showToast("Apagando ${device.room}...")
                } else {
                    showToast("No se pudo apagar ${device.room}")
                }
            } else {
                val wakeRes = registry.wake(device)
                val powerRes = registry.sendKey(device, RemoteKey.POWER_ON)
                if (wakeRes.isSuccess || powerRes.isSuccess) {
                    _uiState.update { it.copy(liveState = it.liveState.copy(poweredOn = true, online = true)) }
                    showToast("Encendiendo ${device.room}...")
                } else {
                    showToast("No se pudo despertar ${device.room}")
                }
            }
        }
    }

    fun adjustVolumeDelta(delta: Int, fromHardwareButton: Boolean = false) {
        val device = _uiState.value.activeDevice ?: return
        val key = if (delta >= 0) RemoteKey.VOL_UP else RemoteKey.VOL_DOWN
        val currentVol = _uiState.value.liveState.volume ?: 30
        val nextVol = (currentVol + delta).coerceIn(0, _uiState.value.liveState.volumeMax)
        _uiState.update {
            it.copy(liveState = it.liveState.copy(volume = nextVol, muted = false))
        }
        val suffix = if (fromHardwareButton) " (botón físico)" else ""
        showToast("Volumen ${device.room}: $nextVol%$suffix")
        viewModelScope.launch(Dispatchers.IO) {
            registry.sendKey(device, key)
        }
    }

    fun setVolume(volume: Int) {
        val device = _uiState.value.activeDevice ?: return
        val clamped = volume.coerceIn(0, _uiState.value.liveState.volumeMax)
        _uiState.update {
            it.copy(liveState = it.liveState.copy(volume = clamped, muted = false))
        }
        viewModelScope.launch(Dispatchers.IO) {
            registry.setVolume(device, clamped)
        }
    }

    fun toggleMute() {
        val device = _uiState.value.activeDevice ?: return
        val nextMuted = !_uiState.value.liveState.muted
        _uiState.update {
            it.copy(liveState = it.liveState.copy(muted = nextMuted))
        }
        showToast(if (nextMuted) "Silencio activado" else "Audio restaurado")
        viewModelScope.launch(Dispatchers.IO) {
            registry.sendKey(device, RemoteKey.MUTE)
        }
    }

    fun dialDigit(digit: Int) {
        if (digit !in 0..9) return
        _uiState.update { current ->
            val next = (current.dialBuffer + digit.toString()).take(4)
            current.copy(dialBuffer = next)
        }
    }

    fun backspaceDial() {
        _uiState.update { current ->
            current.copy(dialBuffer = current.dialBuffer.dropLast(1))
        }
    }

    fun clearDial() {
        _uiState.update { it.copy(dialBuffer = "") }
    }

    fun submitDial() {
        val device = _uiState.value.activeDevice ?: return
        val channel = _uiState.value.dialBuffer
        if (channel.isBlank()) return
        _uiState.update { it.copy(dialBuffer = "") }
        showToast("Sintonizando canal $channel...")
        viewModelScope.launch(Dispatchers.IO) {
            channel.forEach { ch ->
                val key = RemoteKey.fromDigit(ch.digitToInt())
                if (key != null) {
                    registry.sendKey(device, key)
                    delay(120)
                }
            }
            registry.sendKey(device, RemoteKey.ENTER)
        }
    }

    fun sendText(text: String) {
        val device = _uiState.value.activeDevice ?: return
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        showToast("Enviando texto a ${device.room}...")
        viewModelScope.launch(Dispatchers.IO) {
            val res = registry.sendText(device, trimmed)
            if (res.isSuccess) {
                showToast("Texto enviado")
            } else {
                showToast("No se pudo enviar el texto")
            }
        }
    }

    fun movePointer(dx: Float, dy: Float) {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch(Dispatchers.IO) {
            registry.movePointer(device, dx, dy)
        }
    }

    fun clickPointer() {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch(Dispatchers.IO) {
            if (device.brand.supportsMagicCursor) {
                registry.clickPointer(device)
            } else {
                registry.sendKey(device, RemoteKey.SELECT)
            }
        }
    }

    fun scrollPointer(dx: Float, dy: Float) {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch(Dispatchers.IO) {
            registry.scrollPointer(device, dx, dy)
        }
    }

    fun launchApp(app: TvApp) {
        val device = _uiState.value.activeDevice ?: return
        showToast("Abriendo ${app.name}...")
        viewModelScope.launch(Dispatchers.IO) {
            val res = registry.launchApp(device, app.id)
            if (res.isFailure) {
                showToast("No se pudo abrir ${app.name}")
            }
        }
    }

    fun switchInput(input: VideoInput) {
        val device = _uiState.value.activeDevice ?: return
        showToast("Cambiando a ${input.label}...")
        viewModelScope.launch(Dispatchers.IO) {
            val res = registry.switchInput(device, input.id)
            deviceStore.updateActiveInput(device.id, input.label)
            _uiState.update { current ->
                current.copy(
                    liveState = current.liveState.copy(activeInput = input.label),
                    inputs = current.inputs.map { it.copy(isActive = it.id == input.id) }
                )
            }
            if (res.isFailure) {
                showToast("Entrada ${input.label} enviada")
            }
        }
    }

    fun swapApps(firstAppId: String, secondAppId: String) {
        val device = _uiState.value.activeDevice ?: return
        val currentOrder = _uiState.value.apps.map { it.id }.toMutableList()
        val i = currentOrder.indexOf(firstAppId)
        val j = currentOrder.indexOf(secondAppId)
        if (i < 0 || j < 0 || i == j) return
        val temp = currentOrder[i]
        currentOrder[i] = currentOrder[j]
        currentOrder[j] = temp
        viewModelScope.launch {
            deviceStore.updateAppOrder(device.id, currentOrder)
        }
    }

    fun moveAppInOrder(appId: String, delta: Int) {
        val device = _uiState.value.activeDevice ?: return
        val currentOrder = _uiState.value.apps.map { it.id }.toMutableList()
        val idx = currentOrder.indexOf(appId)
        val target = idx + delta
        if (idx < 0 || target !in currentOrder.indices) return
        val item = currentOrder.removeAt(idx)
        currentOrder.add(target, item)
        viewModelScope.launch {
            deviceStore.updateAppOrder(device.id, currentOrder)
        }
    }

    fun toggleFavorite(appId: String) {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch {
            deviceStore.toggleFavorite(device.id, appId)
        }
    }

    fun toggleHiddenApp(appId: String) {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch {
            deviceStore.toggleHiddenApp(device.id, appId)
        }
    }

    fun setEasyAppsLimit(limit: Int) {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch {
            deviceStore.setEasyAppsLimit(device.id, limit)
        }
    }

    fun scanNetwork(manualIp: String? = null) {
        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update { it.copy(isScanning = true) }
            val results = runCatching {
                registry.discoveryManager.discoverAll(manualIp?.trim()?.ifBlank { null })
            }.getOrDefault(emptyList())

            _uiState.update { current ->
                val merged = if (!manualIp.isNullOrBlank()) {
                    (results + current.discoveredTvs).distinctBy { "${it.brand}:${it.ip}" }
                } else {
                    results
                }
                current.copy(
                    discoveredTvs = merged,
                    isScanning = false
                )
            }
        }
    }

    fun resetPairingState() {
        _uiState.update { it.copy(pairingState = PairingUiState.Idle) }
    }

    fun startPairing(
        discovered: DiscoveredTv,
        room: String,
        mode: PairingMode = PairingMode.PIN
    ) {
        val cleanRoom = room.trim().ifBlank { "Sala" }
        val existing = _uiState.value.preferences.devices.firstOrNull {
            it.ip == discovered.ip && it.brand == discovered.brand
        }
        val candidate = existing?.copy(
            room = cleanRoom,
            name = discovered.name.ifBlank { discovered.brand.displayName },
            mac = discovered.mac.ifBlank { existing.mac },
            model = discovered.model.ifBlank { existing.model }
        ) ?: TvDevice(
            id = UUID.randomUUID().toString(),
            brand = discovered.brand,
            room = cleanRoom,
            name = discovered.name.ifBlank { discovered.brand.displayName },
            ip = discovered.ip,
            mac = discovered.mac,
            model = discovered.model,
            paired = false
        )

        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update {
                it.copy(pairingState = PairingUiState.InProgress("Conectando con ${candidate.name}..."))
            }
            when (val result = registry.startPairing(candidate, mode)) {
                is PairingResult.Paired -> {
                    val saved = candidate.copy(
                        paired = true,
                        clientKey = result.clientKey.ifBlank { candidate.clientKey },
                        clientToken = result.clientToken.ifBlank { candidate.clientToken },
                        mac = result.mac.ifBlank { candidate.mac }
                    )
                    deviceStore.upsertDevice(saved, setAsActive = true)
                    _uiState.update { it.copy(pairingState = PairingUiState.Paired(saved)) }
                }
                is PairingResult.PromptPending -> {
                    _uiState.update {
                        it.copy(
                            pairingState = PairingUiState.PromptWaiting(
                                device = candidate,
                                message = result.message.ifBlank {
                                    "Acepta la solicitud que apareció en tu TV."
                                }
                            )
                        )
                    }
                }
                is PairingResult.PinRequired -> {
                    _uiState.update {
                        it.copy(
                            pairingState = PairingUiState.PinRequired(
                                device = candidate,
                                length = result.length,
                                isHex = result.isHex,
                                message = result.promptMessage.ifBlank {
                                    "Ingresa el código que aparece en la pantalla de tu TV."
                                }
                            )
                        )
                    }
                }
                is PairingResult.Failed -> {
                    _uiState.update {
                        it.copy(
                            pairingState = PairingUiState.Error(
                                result.reason.ifBlank { "No se pudo iniciar la vinculación." }
                            )
                        )
                    }
                }
            }
        }
    }

    fun completePairing(pin: String) {
        val currentState = _uiState.value.pairingState
        val device = when (currentState) {
            is PairingUiState.PinRequired -> currentState.device
            is PairingUiState.PromptWaiting -> currentState.device
            else -> return
        }
        val cleanPin = pin.trim().uppercase()

        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update {
                it.copy(pairingState = PairingUiState.InProgress("Verificando vinculación..."))
            }
            when (val result = registry.completePairing(device, cleanPin)) {
                is PairingResult.Paired -> {
                    val saved = device.copy(
                        paired = true,
                        clientKey = result.clientKey.ifBlank { device.clientKey },
                        clientToken = result.clientToken.ifBlank { device.clientToken },
                        mac = result.mac.ifBlank { device.mac }
                    )
                    deviceStore.upsertDevice(saved, setAsActive = true)
                    _uiState.update { it.copy(pairingState = PairingUiState.Paired(saved)) }
                }
                is PairingResult.PinRequired -> {
                    _uiState.update {
                        it.copy(
                            pairingState = PairingUiState.PinRequired(
                                device = device,
                                length = result.length,
                                isHex = result.isHex,
                                message = result.promptMessage.ifBlank { "Código inválido, intenta de nuevo." }
                            )
                        )
                    }
                }
                is PairingResult.PromptPending -> {
                    _uiState.update {
                        it.copy(
                            pairingState = PairingUiState.PromptWaiting(
                                device = device,
                                message = result.message.ifBlank { "Esperando confirmación en tu TV..." }
                            )
                        )
                    }
                }
                is PairingResult.Failed -> {
                    _uiState.update {
                        it.copy(
                            pairingState = PairingUiState.Error(
                                result.reason.ifBlank { "Error al completar la vinculación." }
                            )
                        )
                    }
                }
            }
        }
    }

    fun showToast(message: String) {
        toastJob?.cancel()
        _uiState.update { it.copy(toastMessage = message) }
        toastJob = viewModelScope.launch {
            delay(1800)
            _uiState.update { it.copy(toastMessage = null) }
        }
    }

    private fun updateOptimisticStateForKey(key: RemoteKey) {
        when (key) {
            RemoteKey.POWER_ON -> _uiState.update {
                it.copy(liveState = it.liveState.copy(poweredOn = true, online = true))
            }
            RemoteKey.POWER_OFF -> _uiState.update {
                it.copy(liveState = it.liveState.copy(poweredOn = false))
            }
            else -> Unit
        }
    }

    private fun applyDeviceAppPreferences(raw: List<TvApp>, device: TvDevice): List<TvApp> {
        val orderIndex = device.appOrder.withIndex().associate { (index, id) -> id to index }
        val sorted = raw.sortedWith(
            compareBy<TvApp> { orderIndex[it.id] ?: Int.MAX_VALUE }
                .thenBy { it.name.lowercase() }
        )
        return sorted.map { app ->
            app.copy(
                isFavorite = app.id in device.favorites || app.isFavorite,
                isHidden = app.id in device.hiddenApps
            )
        }
    }

    private fun fallbackAppsFor(brand: TvBrand): List<TvApp> {
        val base = listOf(
            TvApp(id = "netflix", name = "Netflix", bgHex = "#E50914", abbr = "N"),
            TvApp(id = "youtube", name = "YouTube", bgHex = "#FF0000", abbr = "▶"),
            TvApp(id = "prime", name = "Prime Video", bgHex = "#00A8E1", abbr = "PV"),
            TvApp(id = "disney", name = "Disney+", bgHex = "#113CCF", abbr = "D+"),
            TvApp(id = "spotify", name = "Spotify", bgHex = "#1DB954", abbr = "♫"),
            TvApp(id = "crunchyroll", name = "Crunchyroll", bgHex = "#F47521", abbr = "CR")
        )
        return when (brand) {
            TvBrand.ANDROID_TV -> listOf(
                TvApp(id = "com.netflix.ninja", name = "Netflix", bgHex = "#E50914", abbr = "N"),
                TvApp(id = "com.google.android.youtube.tv", name = "YouTube", bgHex = "#FF0000", abbr = "▶"),
                TvApp(id = "com.amazon.amazonvideo.livingroom", name = "Prime Video", bgHex = "#00A8E1", abbr = "PV"),
                TvApp(id = "com.disney.disneyplus", name = "Disney+", bgHex = "#113CCF", abbr = "D+"),
                TvApp(id = "com.spotify.tv.android", name = "Spotify", bgHex = "#1DB954", abbr = "♫"),
                TvApp(id = "com.hbo.hbonow", name = "Max", bgHex = "#002BE7", abbr = "M")
            )
            else -> base
        }
    }

    private fun fallbackInputs(activeLabel: String): List<VideoInput> {
        val active = activeLabel.ifBlank { "HDMI 1" }
        return listOf(
            VideoInput("HDMI_1", "HDMI 1", "Puerto HDMI 1", isActive = active.equals("HDMI 1", ignoreCase = true)),
            VideoInput("HDMI_2", "HDMI 2", "Puerto HDMI 2", isActive = active.equals("HDMI 2", ignoreCase = true)),
            VideoInput("HDMI_3", "HDMI 3", "Puerto HDMI 3", isActive = active.equals("HDMI 3", ignoreCase = true)),
            VideoInput("LIVE_TV", "TV en Vivo", "Antena / Cable", isActive = active.equals("TV en Vivo", ignoreCase = true)),
            VideoInput("AV_1", "AV", "Entrada compuesta", isActive = active.equals("AV", ignoreCase = true))
        )
    }

    override fun onCleared() {
        super.onCleared()
        registry.close()
    }
}
