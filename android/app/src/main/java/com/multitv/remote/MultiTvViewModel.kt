package com.multitv.remote

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.multitv.remote.data.AppPreferences
import com.multitv.remote.data.DeviceStore
import com.multitv.remote.data.RcaRecorder
import com.multitv.remote.data.model.AppearanceSettings
import com.multitv.remote.data.model.DiagnosticIncident
import com.multitv.remote.data.model.DiscoveredTv
import com.multitv.remote.data.model.HomeScreenGuard
import com.multitv.remote.data.model.MacroDefinition
import com.multitv.remote.data.model.MacroRecorderState
import com.multitv.remote.data.model.MacroStep
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.SleepTimerState
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.data.model.VideoInput
import com.multitv.remote.protocols.PairingMode
import com.multitv.remote.protocols.PairingResult
import com.multitv.remote.protocols.TvDriverRegistry
import com.multitv.remote.protocols.androidtv.AndroidTvProto
import com.multitv.remote.protocols.filterAlreadyAddedTvs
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
    MACROS,
    DIAGNOSTICS,
    EASY,
    VOICE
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
    val allDiscoveredTvs: List<DiscoveredTv> = emptyList(),
    val hiddenSavedTvCount: Int = 0,
    val isScanning: Boolean = false,
    val pairingState: PairingUiState = PairingUiState.Idle,
    val dialBuffer: String = "",
    val runningMacroId: String? = null,
    val runningMacroProgress: String? = null,
    val recorderState: MacroRecorderState = MacroRecorderState(),
    val sleepTimers: Map<String, SleepTimerState> = emptyMap(),
    val sleepTimerTick: Long = 0L,
    val incidents: List<DiagnosticIncident> = emptyList(),
    val rttByDevice: Map<String, Long> = emptyMap(),
    val isRediscovering: Boolean = false
) {
    val activeDevice: TvDevice?
        get() = preferences.activeDevice

    val activeSleepTimer: SleepTimerState?
        get() = activeDevice?.id?.let { sleepTimers[it] }

    val activeRttMs: Long?
        get() = activeDevice?.id?.let { rttByDevice[it] }
}

class MultiTvViewModel(application: Application) : AndroidViewModel(application) {

    private val deviceStore = DeviceStore(application.applicationContext)
    private val registry = TvDriverRegistry(application.applicationContext)
    private val rcaRecorder = RcaRecorder()

    private val _uiState = MutableStateFlow(MultiTvUiState())
    val uiState: StateFlow<MultiTvUiState> = _uiState.asStateFlow()

    private var toastJob: Job? = null
    private var refreshJob: Job? = null
    private var macroJob: Job? = null
    private val sleepTimerJobs = mutableMapOf<String, Job>()
    private var lastLoadedDeviceId: String? = null
    @Volatile
    private var loadedLiveAppsDeviceId: String? = null
    @Volatile
    private var loadedLiveInputsDeviceId: String? = null

    init {
        viewModelScope.launch {
            rcaRecorder.incidents.collect { inc ->
                _uiState.update { it.copy(incidents = inc) }
            }
        }
        viewModelScope.launch {
            rcaRecorder.rttByDevice.collect { rtts ->
                _uiState.update { it.copy(rttByDevice = rtts) }
            }
        }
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
                    loadedLiveAppsDeviceId = null
                    loadedLiveInputsDeviceId = null
                    refreshActiveDeviceState(active)
                } else if (active == null) {
                    lastLoadedDeviceId = null
                    loadedLiveAppsDeviceId = null
                    loadedLiveInputsDeviceId = null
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
        if (tab == MainTab.APPS || tab == MainTab.EASY) {
            refreshActiveDeviceState()
        }
    }

    fun updateAppearance(transform: (AppearanceSettings) -> AppearanceSettings) {
        viewModelScope.launch {
            deviceStore.updateAppearance(transform)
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

            val startedMs = System.currentTimeMillis()
            val liveResult = runCatching { registry.getLiveState(device) }.getOrNull()
            val elapsedMs = (System.currentTimeMillis() - startedMs).coerceAtLeast(1L)
            val live = liveResult?.getOrNull() ?: TvLiveState(
                online = false,
                poweredOn = false,
                activeInput = device.activeInput.ifBlank { null }
            )
            if (live.online) {
                rcaRecorder.setRttMs(device.id, elapsedMs)
            }

            val appsResult = runCatching { registry.getApps(device) }.getOrNull()
            val liveApps = appsResult?.getOrNull().orEmpty()
            val hasLiveApps = liveApps.isNotEmpty()
            if (hasLiveApps) {
                loadedLiveAppsDeviceId = device.id
            }

            val inputsResult = if (device.brand.supportsInputs) {
                runCatching { registry.getInputs(device) }.getOrNull()
            } else {
                null
            }
            val liveInputs = inputsResult?.getOrNull().orEmpty()
            val hasLiveInputs = liveInputs.isNotEmpty()
            if (hasLiveInputs) {
                loadedLiveInputsDeviceId = device.id
            }

            _uiState.update { current ->
                if (current.activeDevice?.id != device.id) return@update current
                val nextApps = when {
                    hasLiveApps -> applyDeviceAppPreferences(liveApps, device)
                    loadedLiveAppsDeviceId == device.id && current.apps.isNotEmpty() ->
                        applyDeviceAppPreferences(current.apps, device)
                    else -> applyDeviceAppPreferences(fallbackAppsFor(device.brand), device)
                }
                val nextInputs = when {
                    !device.brand.supportsInputs -> emptyList()
                    hasLiveInputs -> liveInputs
                    loadedLiveInputsDeviceId == device.id && current.inputs.isNotEmpty() -> current.inputs
                    else -> fallbackInputs(device.brand, device.activeInput)
                }
                current.copy(
                    liveState = live,
                    apps = nextApps,
                    inputs = nextInputs,
                    isLoadingApps = false
                )
            }
        }
    }

    fun sendKey(key: RemoteKey, toastLabel: String? = null) {
        val device = _uiState.value.activeDevice ?: return
        if (_uiState.value.recorderState.isRecording) {
            val now = System.currentTimeMillis()
            _uiState.update { current ->
                val rec = current.recorderState
                val delta = rec.lastKeyTimestampMs?.let { (now - it).coerceIn(200L, 3000L) } ?: 350L
                val updatedSteps = rec.recordedSteps + MacroStep(key = key, delayMs = delta)
                current.copy(
                    recorderState = rec.copy(
                        recordedSteps = updatedSteps,
                        lastKeyTimestampMs = now
                    )
                )
            }
        }
        viewModelScope.launch(Dispatchers.IO) {
            val startedMs = System.currentTimeMillis()
            val result = registry.sendKey(device, key)
            if (result.isSuccess) {
                rcaRecorder.setRttMs(device.id, (System.currentTimeMillis() - startedMs).coerceAtLeast(1L))
                if (toastLabel != null) showToast(toastLabel)
                updateOptimisticStateForKey(key)
            } else {
                val errMsg = result.exceptionOrNull()?.message ?: "Sin respuesta"
                rcaRecorder.record(RcaRecorder.commandFailed(device.brand, device.room, key.name, errMsg))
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
                // Android TV wake() already sends KEYCODE_WAKEUP (224) + fallback KEYCODE_POWER (26);
                // calling sendKey(POWER_ON) again would double-trigger wake/power.
                val powerRes = if (device.brand == TvBrand.ANDROID_TV) {
                    wakeRes
                } else {
                    registry.sendKey(device, RemoteKey.POWER_ON)
                }
                if (wakeRes.isSuccess || powerRes.isSuccess) {
                    _uiState.update { it.copy(liveState = it.liveState.copy(poweredOn = true, online = true)) }
                    showToast("Encendiendo ${device.room}...")
                    delay(1_800L)
                    refreshActiveDeviceState(device)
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
                val errMsg = res.exceptionOrNull()?.message.orEmpty()
                rcaRecorder.record(
                    RcaRecorder.commandFailed(
                        device.brand,
                        device.room,
                        "Abrir ${app.name}",
                        errMsg.ifBlank { "Error al lanzar app (${app.id})" }
                    )
                )
                val toast = when {
                    errMsg.contains("403") && device.brand == TvBrand.ROKU ->
                        "Roku ECP restringido (403): activa Permisivo en tu TV"
                    errMsg.contains("401") || errMsg.contains("revocado", ignoreCase = true) ->
                        "Sesión expirada en ${device.room}: vuelve a vincular"
                    else ->
                        "No se pudo abrir ${app.name}"
                }
                showToast(toast)
            }
        }
    }

    fun switchInput(input: VideoInput) {
        val device = _uiState.value.activeDevice ?: return
        showToast("Cambiando a ${input.label}...")
        viewModelScope.launch(Dispatchers.IO) {
            val res = registry.switchInput(device, input.id)
            if (res.isSuccess) {
                deviceStore.updateActiveInput(device.id, input.label)
                _uiState.update { current ->
                    current.copy(
                        liveState = current.liveState.copy(
                            activeInput = input.label,
                            activeApp = null,
                            isHomeScreen = false
                        ),
                        inputs = current.inputs.map { it.copy(isActive = it.id == input.id) }
                    )
                }
            } else {
                val errMsg = res.exceptionOrNull()?.message.orEmpty()
                rcaRecorder.record(
                    RcaRecorder.commandFailed(
                        device.brand,
                        device.room,
                        "Cambiar a ${input.label}",
                        errMsg.ifBlank { "Error al cambiar entrada (${input.id})" }
                    )
                )
                showToast(
                    if (errMsg.contains("403") && device.brand == TvBrand.ROKU) {
                        "Roku ECP restringido (403): activa Permisivo en tu TV"
                    } else {
                        "No se pudo cambiar a ${input.label}"
                    }
                )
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
        val trimmedManualIp = manualIp?.trim()?.ifBlank { null }
        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update { it.copy(isScanning = true) }
            val results = runCatching {
                registry.discoveryManager.discoverAll(trimmedManualIp)
            }.getOrDefault(emptyList())

            _uiState.update { current ->
                if (trimmedManualIp != null) {
                    // Explicit manual IP probe: never hide it so manual re-pairing always works.
                    val mergedVisible = (results + current.discoveredTvs)
                        .distinctBy { "${it.brand}:${it.ip.trim()}" }
                    val mergedAll = (results + current.allDiscoveredTvs)
                        .distinctBy { "${it.brand}:${it.ip.trim()}" }
                    current.copy(
                        discoveredTvs = mergedVisible,
                        allDiscoveredTvs = mergedAll,
                        hiddenSavedTvCount = (mergedAll.size - mergedVisible.size).coerceAtLeast(0),
                        isScanning = false
                    )
                } else {
                    val filtered = filterAlreadyAddedTvs(results, current.preferences.devices)
                    current.copy(
                        discoveredTvs = filtered,
                        allDiscoveredTvs = results,
                        hiddenSavedTvCount = (results.size - filtered.size).coerceAtLeast(0),
                        isScanning = false
                    )
                }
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

    fun runMacro(macro: MacroDefinition) {
        val device = _uiState.value.activeDevice ?: return
        if (_uiState.value.runningMacroId == macro.id) {
            abortMacro()
            return
        }
        macroJob?.cancel()
        macroJob = viewModelScope.launch(Dispatchers.IO) {
            val total = macro.steps.size
            _uiState.update {
                it.copy(
                    runningMacroId = macro.id,
                    runningMacroProgress = if (device.brand == TvBrand.ROKU && macro.usesInfoKey()) {
                        "Verificando app activa..."
                    } else {
                        "Paso 1/$total"
                    }
                )
            }
            try {
                if (device.brand == TvBrand.ROKU && macro.usesInfoKey()) {
                    val liveResult = runCatching { registry.getLiveState(device) }.getOrNull()
                    val freshLive = liveResult?.getOrNull()
                    if (freshLive == null || !freshLive.online) {
                        rcaRecorder.record(RcaRecorder.macroGuardRokuHome(macro.name, device.room))
                        showToast("🛡 Bloqueada: no se pudo verificar si Roku está en Home")
                        return@launch
                    }
                    _uiState.update { current ->
                        if (current.activeDevice?.id == device.id) {
                            current.copy(liveState = freshLive)
                        } else {
                            current
                        }
                    }
                    if (HomeScreenGuard.shouldBlock(device, freshLive, macro)) {
                        rcaRecorder.record(RcaRecorder.macroGuardRokuHome(macro.name, device.room))
                        showToast("🛡 Bloqueada en Roku Home: abre una app primero")
                        return@launch
                    }
                }

                macro.steps.forEachIndexed { idx, step ->
                    _uiState.update {
                        it.copy(runningMacroProgress = "Paso ${idx + 1}/$total · ${step.key.name}")
                    }
                    val res = registry.sendKey(device, step.key)
                    if (res.isFailure) {
                        val msg = res.exceptionOrNull()?.message ?: "Error enviando ${step.key.name}"
                        rcaRecorder.record(RcaRecorder.commandFailed(device.brand, device.room, macro.name, msg))
                        showToast("Macro falló en paso ${idx + 1}")
                        return@launch
                    }
                    if (idx + 1 < total && step.delayMs > 0L) {
                        delay(step.delayMs.coerceIn(100L, 5000L))
                    }
                }
                showToast("✓ Macro '${macro.name}' completada")
            } finally {
                _uiState.update {
                    if (it.runningMacroId == macro.id) {
                        it.copy(runningMacroId = null, runningMacroProgress = null)
                    } else it
                }
            }
        }
    }

    fun abortMacro() {
        macroJob?.cancel()
        macroJob = null
        _uiState.update { it.copy(runningMacroId = null, runningMacroProgress = null) }
        showToast("⏹ Macro detenida")
    }

    fun startMacroRecording() {
        _uiState.update {
            it.copy(
                activeTab = MainTab.REMOTE,
                recorderState = MacroRecorderState(
                    isRecording = true,
                    recordedSteps = emptyList(),
                    lastKeyTimestampMs = null
                )
            )
        }
        showToast("⏺ Grabando — pulsa teclas en el control")
    }

    fun cancelMacroRecording() {
        _uiState.update { it.copy(recorderState = MacroRecorderState()) }
        showToast("Grabación cancelada")
    }

    fun saveRecordedMacro(name: String, icon: String = "⚡", brandOnly: Boolean = true) {
        val steps = _uiState.value.recorderState.recordedSteps
        val cleanName = name.trim().ifBlank { "Mi Macro" }
        if (steps.isEmpty()) {
            showToast("Graba al menos 1 tecla antes de guardar")
            return
        }
        val brand = if (brandOnly) _uiState.value.activeDevice?.brand else null
        val macro = MacroDefinition(
            id = "custom-${UUID.randomUUID()}",
            name = cleanName,
            icon = icon.ifBlank { "⚡" },
            brandFilter = brand,
            steps = steps,
            isBuiltIn = false
        )
        viewModelScope.launch {
            deviceStore.upsertMacro(macro)
            _uiState.update {
                it.copy(
                    recorderState = MacroRecorderState(),
                    activeTab = MainTab.MACROS
                )
            }
            showToast("✓ Macro '$cleanName' guardada")
        }
    }

    fun saveCustomMacro(
        name: String,
        icon: String,
        keys: List<RemoteKey>,
        delayMs: Long,
        brandOnly: Boolean,
        existingId: String? = null
    ) {
        val cleanName = name.trim().ifBlank { "Nueva Macro" }
        if (keys.isEmpty()) {
            showToast("Agrega al menos 1 tecla a la macro")
            return
        }
        val existing = existingId?.let { id -> _uiState.value.preferences.macros.firstOrNull { it.id == id } }
        val brand = if (brandOnly) (existing?.brandFilter ?: _uiState.value.activeDevice?.brand) else null
        val macro = MacroDefinition(
            id = existing?.id ?: existingId ?: "custom-${UUID.randomUUID()}",
            name = cleanName,
            icon = icon.ifBlank { "⚡" },
            brandFilter = brand,
            steps = keys.map { MacroStep(it, delayMs.coerceIn(150L, 3000L)) },
            isBuiltIn = existing?.isBuiltIn ?: false
        )
        viewModelScope.launch {
            deviceStore.upsertMacro(macro)
            showToast(if (existing != null) "✓ Macro '$cleanName' actualizada" else "✓ Macro '$cleanName' creada")
        }
    }

    fun deleteMacro(macroId: String) {
        if (_uiState.value.runningMacroId == macroId) abortMacro()
        viewModelScope.launch {
            deviceStore.deleteMacro(macroId)
            showToast("Macro eliminada")
        }
    }

    fun resetBuiltInMacros() {
        viewModelScope.launch {
            deviceStore.resetBuiltInMacros()
            showToast("↺ Macros de fábrica restauradas")
        }
    }

    fun startSleepTimer(minutes: Int) {
        val device = _uiState.value.activeDevice ?: return
        if (minutes <= 0) {
            cancelSleepTimer()
            return
        }
        sleepTimerJobs[device.id]?.cancel()
        val endsAt = System.currentTimeMillis() + minutes * 60_000L
        val timerState = SleepTimerState(device.id, endsAt, minutes)
        _uiState.update { it.copy(sleepTimers = it.sleepTimers + (device.id to timerState)) }
        showToast("⏱ ${device.room} se apagará en $minutes min")

        sleepTimerJobs[device.id] = viewModelScope.launch(Dispatchers.IO) {
            while (System.currentTimeMillis() < endsAt) {
                delay(1000L)
                _uiState.update { it.copy(sleepTimerTick = System.currentTimeMillis()) }
            }
            val res = registry.sendKey(device, RemoteKey.POWER_OFF)
            if (res.isFailure) {
                rcaRecorder.record(
                    RcaRecorder.commandFailed(
                        device.brand,
                        device.room,
                        "SleepTimer PowerOff",
                        res.exceptionOrNull()?.message ?: "Timeout"
                    )
                )
            }
            _uiState.update {
                it.copy(
                    sleepTimers = it.sleepTimers - device.id,
                    liveState = if (it.activeDevice?.id == device.id) {
                        it.liveState.copy(poweredOn = false)
                    } else it.liveState
                )
            }
            showToast("⏱ Temporizador completado: ${device.room} apagada")
        }
    }

    fun cancelSleepTimer() {
        val device = _uiState.value.activeDevice ?: return
        sleepTimerJobs.remove(device.id)?.cancel()
        _uiState.update { it.copy(sleepTimers = it.sleepTimers - device.id) }
        showToast("Temporizador cancelado")
    }

    fun probeActiveDeviceRtt() {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch(Dispatchers.IO) {
            val started = System.currentTimeMillis()
            val res = runCatching { registry.getLiveState(device) }.getOrNull()
            val rtt = (System.currentTimeMillis() - started).coerceAtLeast(1L)
            val live = res?.getOrNull()
            if (live != null && live.online) {
                rcaRecorder.setRttMs(device.id, rtt)
                rcaRecorder.record(RcaRecorder.discoveryOk(device.room, device.brand, rtt))
                _uiState.update {
                    if (it.activeDevice?.id == device.id) it.copy(liveState = live) else it
                }
                showToast("✓ ${device.room} en línea ($rtt ms)")
            } else {
                val err = res?.exceptionOrNull()?.message ?: "Sin respuesta en ${device.ip}"
                rcaRecorder.record(RcaRecorder.commandFailed(device.brand, device.room, "Ping/Estado", err))
                showToast("Sin respuesta de ${device.room}")
            }
        }
    }

    fun rediscoverActiveDevice() {
        val device = _uiState.value.activeDevice ?: return
        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update { it.copy(isRediscovering = true) }
            val started = System.currentTimeMillis()
            val found = runCatching { registry.discoveryManager.discoverAll() }.getOrDefault(emptyList())
            val rtt = (System.currentTimeMillis() - started).coerceAtLeast(1L)
            val match = found.firstOrNull {
                it.brand == device.brand &&
                    device.mac.isNotBlank() &&
                    it.mac.equals(device.mac, ignoreCase = true)
            } ?: found.firstOrNull {
                it.brand == device.brand && it.ip == device.ip
            } ?: found.firstOrNull {
                it.brand == device.brand &&
                    device.name.isNotBlank() &&
                    it.name.equals(device.name, ignoreCase = true)
            }

            if (match != null) {
                if (match.ip != device.ip || (device.mac.isBlank() && match.mac.isNotBlank())) {
                    deviceStore.updateDeviceIp(device.id, match.ip, match.mac.ifBlank { null })
                    rcaRecorder.record(RcaRecorder.dhcpIpHealed(device.room, device.brand))
                    showToast("✓ IP actualizada automáticamente a ${match.ip}")
                } else {
                    rcaRecorder.setRttMs(device.id, rtt)
                    rcaRecorder.record(RcaRecorder.discoveryOk(device.room, device.brand, rtt))
                    showToast("✓ TV encontrada en ${match.ip}")
                }
                refreshActiveDeviceState(device.copy(ip = match.ip, mac = match.mac.ifBlank { device.mac }))
            } else {
                rcaRecorder.record(
                    RcaRecorder.commandFailed(
                        device.brand,
                        device.room,
                        "Redescubrir TV",
                        "No se encontró ninguna ${device.brand.displayName} encendida en tu Wi-Fi."
                    )
                )
                showToast("No se encontró ${device.room} en Wi-Fi")
            }
            _uiState.update { it.copy(isRediscovering = false) }
        }
    }

    fun clearIncidents() {
        rcaRecorder.clear()
        showToast("Bitácora RCA limpiada")
    }

    fun buildSanitizedRcaReport(): String = rcaRecorder.formatSanitizedReport()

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

    private fun fallbackAppsFor(brand: TvBrand): List<TvApp> = when (brand) {
        TvBrand.ROKU -> listOf(
            TvApp(id = "12", name = "Netflix", bgHex = "#E50914", abbr = "N"),
            TvApp(id = "837", name = "YouTube", bgHex = "#FF0000", abbr = "▶"),
            TvApp(id = "13", name = "Prime Video", bgHex = "#00A8E1", abbr = "PV"),
            TvApp(id = "291097", name = "Disney+", bgHex = "#113CCF", abbr = "D+"),
            TvApp(id = "22297", name = "Spotify", bgHex = "#1DB954", abbr = "♫"),
            TvApp(id = "2595", name = "Crunchyroll", bgHex = "#F47521", abbr = "CR")
        )
        TvBrand.LG_WEBOS -> listOf(
            TvApp(id = "netflix", name = "Netflix", bgHex = "#E50914", abbr = "N"),
            TvApp(id = "youtube.leanback.v4", name = "YouTube", bgHex = "#FF0000", abbr = "▶"),
            TvApp(id = "amazon", name = "Prime Video", bgHex = "#00A8E1", abbr = "PV"),
            TvApp(id = "com.disney.disneyplus-prod", name = "Disney+", bgHex = "#113CCF", abbr = "D+"),
            TvApp(id = "spotify-beehive", name = "Spotify", bgHex = "#1DB954", abbr = "♫"),
            TvApp(id = "crunchyroll", name = "Crunchyroll", bgHex = "#F47521", abbr = "CR")
        )
        TvBrand.FIRE_TV -> listOf(
            TvApp(id = "com.netflix.ninja", name = "Netflix", bgHex = "#E50914", abbr = "N"),
            TvApp(id = "com.amazon.firetv.youtube", name = "YouTube", bgHex = "#FF0000", abbr = "▶"),
            TvApp(id = "com.amazon.amazonvideo.livingroom", name = "Prime Video", bgHex = "#00A8E1", abbr = "PV"),
            TvApp(id = "com.disney.disneyplus", name = "Disney+", bgHex = "#113CCF", abbr = "D+"),
            TvApp(id = "com.spotify.tv.android", name = "Spotify", bgHex = "#1DB954", abbr = "♫"),
            TvApp(id = "com.crunchyroll.crunchyroid", name = "Crunchyroll", bgHex = "#F47521", abbr = "CR")
        )
        TvBrand.ANDROID_TV -> AndroidTvProto.curatedAndroidTvApps
    }

    private fun fallbackInputs(brand: TvBrand, activeLabel: String): List<VideoInput> {
        val active = activeLabel.ifBlank { "HDMI 1" }
        return when (brand) {
            TvBrand.ROKU -> listOf(
                VideoInput("tvinput.hdmi1", "HDMI 1", "HDMI1", isActive = active.startsWith("HDMI 1", ignoreCase = true)),
                VideoInput("tvinput.hdmi2", "HDMI 2", "HDMI2", isActive = active.startsWith("HDMI 2", ignoreCase = true)),
                VideoInput("tvinput.hdmi3", "HDMI 3", "HDMI3", isActive = active.startsWith("HDMI 3", ignoreCase = true)),
                VideoInput("tvinput.cvbs", "AV", "CVBS", isActive = active.equals("AV", ignoreCase = true)),
                VideoInput("tvinput.dtv", "TV en vivo", "DTV", isActive = active.equals("TV en vivo", ignoreCase = true))
            )
            else -> listOf(
                VideoInput("HDMI_1", "HDMI 1", "Puerto HDMI 1", isActive = active.equals("HDMI 1", ignoreCase = true)),
                VideoInput("HDMI_2", "HDMI 2", "Puerto HDMI 2", isActive = active.equals("HDMI 2", ignoreCase = true)),
                VideoInput("HDMI_3", "HDMI 3", "Puerto HDMI 3", isActive = active.equals("HDMI 3", ignoreCase = true)),
                VideoInput("LIVE_TV", "TV en Vivo", "Antena / Cable", isActive = active.equals("TV en Vivo", ignoreCase = true)),
                VideoInput("AV_1", "AV", "Entrada compuesta", isActive = active.equals("AV", ignoreCase = true))
            )
        }
    }

    override fun onCleared() {
        super.onCleared()
        macroJob?.cancel()
        sleepTimerJobs.values.forEach { it.cancel() }
        registry.close()
    }
}
