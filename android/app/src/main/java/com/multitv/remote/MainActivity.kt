package com.multitv.remote

import android.graphics.Color as AndroidColor
import android.os.Bundle
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AccessibilityNew
import androidx.compose.material.icons.rounded.Apps
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.SettingsRemote
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.HapticStrength
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.ui.apps.AppsScreen
import com.multitv.remote.ui.components.AppearanceSheet
import com.multitv.remote.ui.components.EasyAppsCustomizerSheet
import com.multitv.remote.ui.components.NumpadSheet
import com.multitv.remote.ui.components.TvPickerSheet
import com.multitv.remote.ui.components.VideoInputsSheet
import com.multitv.remote.ui.diagnostics.DiagnosticsScreen
import com.multitv.remote.ui.easy.EasyModeScreen
import com.multitv.remote.ui.macros.MacrosScreen
import com.multitv.remote.ui.remote.RemoteScreen
import com.multitv.remote.ui.setup.SetupWizardScreen
import com.multitv.remote.ui.theme.LocalBrandPalette
import com.multitv.remote.ui.theme.MultiTvTheme
import com.multitv.remote.ui.voice.VoiceKeyboardScreen

class MainActivity : ComponentActivity() {

    private val viewModel: MultiTvViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.BLACK),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.BLACK)
        )
        setContent {
            MultiTvAppRoot(viewModel = viewModel)
        }
    }

    override fun onResume() {
        super.onResume()
        val state = viewModel.uiState.value
        if (state.activeDevice != null && !state.showSetupWizard) {
            viewModel.refreshActiveDeviceState()
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        val state = viewModel.uiState.value
        val appearance = state.preferences.appearance
        val hasActiveTv = state.activeDevice != null && !state.showSetupWizard
        if (hasActiveTv && appearance.hardwareVolumeKeys) {
            when (keyCode) {
                KeyEvent.KEYCODE_VOLUME_UP -> {
                    performHardwareHaptic(appearance.hapticStrength)
                    viewModel.adjustVolumeDelta(delta = 3, fromHardwareButton = true)
                    return true
                }
                KeyEvent.KEYCODE_VOLUME_DOWN -> {
                    performHardwareHaptic(appearance.hapticStrength)
                    viewModel.adjustVolumeDelta(delta = -3, fromHardwareButton = true)
                    return true
                }
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun performHardwareHaptic(strength: HapticStrength) {
        when (strength) {
            HapticStrength.OFF -> Unit
            HapticStrength.LIGHT -> window.decorView.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
            HapticStrength.STRONG -> window.decorView.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        }
    }
}

@Composable
private fun MultiTvAppRoot(viewModel: MultiTvViewModel) {
    val state by viewModel.uiState.collectAsState()
    val activeDevice = state.activeDevice
    val activeBrand = activeDevice?.brand ?: TvBrand.ANDROID_TV
    val appearance = state.preferences.appearance
    val activity = LocalContext.current as? ComponentActivity

    var showTvPicker by remember { mutableStateOf(false) }
    var showInputsSheet by remember { mutableStateOf(false) }
    var showEasyAppsSheet by remember { mutableStateOf(false) }
    var showNumpadSheet by remember { mutableStateOf(false) }
    var showAppearanceSheet by remember { mutableStateOf(false) }

    MultiTvTheme(brand = activeBrand, appearance = appearance) {
        val palette = LocalBrandPalette.current
        val bgArgb = palette.background.toArgb()

        LaunchedEffect(palette.isLight, bgArgb) {
            activity?.enableEdgeToEdge(
                statusBarStyle = if (palette.isLight) {
                    SystemBarStyle.light(bgArgb, bgArgb)
                } else {
                    SystemBarStyle.dark(bgArgb)
                },
                navigationBarStyle = if (palette.isLight) {
                    SystemBarStyle.light(bgArgb, bgArgb)
                } else {
                    SystemBarStyle.dark(bgArgb)
                }
            )
        }

        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.background)
                .statusBarsPadding()
                .navigationBarsPadding()
        ) {
            if (state.showSetupWizard || (state.loadedPreferences && activeDevice == null)) {
                SetupWizardScreen(
                    discoveredTvs = state.discoveredTvs,
                    allDiscoveredTvs = state.allDiscoveredTvs,
                    hiddenSavedTvCount = state.hiddenSavedTvCount,
                    isScanning = state.isScanning,
                    pairingState = state.pairingState,
                    canClose = state.preferences.devices.isNotEmpty(),
                    onScanNetwork = { manualIp -> viewModel.scanNetwork(manualIp) },
                    onStartPairing = { tv, room, mode -> viewModel.startPairing(tv, room, mode) },
                    onCompletePairing = { pin -> viewModel.completePairing(pin) },
                    onResetPairing = { viewModel.resetPairingState() },
                    onFinish = { easyMode -> viewModel.closeSetupWizard(startInEasyMode = easyMode) },
                    onCancel = { viewModel.closeSetupWizard(startInEasyMode = state.activeTab == MainTab.EASY) }
                )
            } else {
                Column(modifier = Modifier.fillMaxSize()) {
                    Box(modifier = Modifier.weight(1f)) {
                        when (state.activeTab) {
                            MainTab.REMOTE -> RemoteScreen(
                                device = activeDevice,
                                liveState = state.liveState,
                                dialBuffer = state.dialBuffer,
                                recorderState = state.recorderState,
                                appearance = appearance,
                                onOpenTvPicker = { showTvPicker = true },
                                onOpenAppearance = { showAppearanceSheet = true },
                                onOpenVoice = { viewModel.selectTab(MainTab.VOICE) },
                                onSaveRecording = { name -> viewModel.saveRecordedMacro(name) },
                                onCancelRecording = { viewModel.cancelMacroRecording() },
                                onTogglePower = { viewModel.togglePower() },
                                onSendKey = { key, label -> viewModel.sendKey(key, label) },
                                onSetVolume = { vol -> viewModel.setVolume(vol) },
                                onToggleMute = { viewModel.toggleMute() },
                                onMovePointer = { dx, dy -> viewModel.movePointer(dx, dy) },
                                onClickPointer = { viewModel.clickPointer() },
                                onDialDigit = { d -> viewModel.dialDigit(d) },
                                onDialBackspace = { viewModel.backspaceDial() },
                                onDialSubmit = { viewModel.submitDial() }
                            )

                            MainTab.APPS -> AppsScreen(
                                device = activeDevice,
                                liveState = state.liveState,
                                apps = state.apps,
                                isLoading = state.isLoadingApps,
                                onOpenTvPicker = { showTvPicker = true },
                                onOpenInputsSheet = {
                                    viewModel.refreshActiveDeviceState()
                                    showInputsSheet = true
                                },
                                onRefresh = { viewModel.refreshActiveDeviceState() },
                                onLaunchApp = { app -> viewModel.launchApp(app) },
                                onSwapApps = { a, b -> viewModel.swapApps(a, b) },
                                onToggleFavorite = { appId -> viewModel.toggleFavorite(appId) }
                            )

                            MainTab.MACROS -> MacrosScreen(
                                device = activeDevice,
                                liveState = state.liveState,
                                macros = state.preferences.macros,
                                runningMacroId = state.runningMacroId,
                                runningMacroProgress = state.runningMacroProgress,
                                activeSleepTimer = state.activeSleepTimer,
                                sleepTimerTick = state.sleepTimerTick,
                                onOpenTvPicker = { showTvPicker = true },
                                onRunMacro = { macro -> viewModel.runMacro(macro) },
                                onAbortMacro = { viewModel.abortMacro() },
                                onStartRecording = { viewModel.startMacroRecording() },
                                onCreateMacro = { name, icon, keys, delayMs, brandOnly ->
                                    viewModel.saveCustomMacro(name, icon, keys, delayMs, brandOnly)
                                },
                                onUpdateMacro = { existing, name, icon, keys, delayMs, brandOnly ->
                                    viewModel.saveCustomMacro(name, icon, keys, delayMs, brandOnly, existingId = existing.id)
                                },
                                onDeleteMacro = { id -> viewModel.deleteMacro(id) },
                                onResetBuiltIns = { viewModel.resetBuiltInMacros() },
                                onStartSleepTimer = { mins -> viewModel.startSleepTimer(mins) },
                                onCancelSleepTimer = { viewModel.cancelSleepTimer() }
                            )

                            MainTab.DIAGNOSTICS -> DiagnosticsScreen(
                                device = activeDevice,
                                liveState = state.liveState,
                                rttMs = state.activeRttMs,
                                isRediscovering = state.isRediscovering,
                                incidents = state.incidents,
                                onOpenTvPicker = { showTvPicker = true },
                                onProbeRtt = { viewModel.probeActiveDeviceRtt() },
                                onRediscover = { viewModel.rediscoverActiveDevice() },
                                onRePair = { viewModel.openSetupWizard() },
                                onClearIncidents = { viewModel.clearIncidents() },
                                onCopyReport = { viewModel.buildSanitizedRcaReport() },
                                onToast = { msg -> viewModel.showToast(msg) }
                            )

                            MainTab.VOICE -> VoiceKeyboardScreen(
                                device = activeDevice,
                                onSendText = { txt -> viewModel.sendText(txt) },
                                onSendKey = { key, label -> viewModel.sendKey(key, label) }
                            )

                            MainTab.EASY -> EasyModeScreen(
                                device = activeDevice,
                                liveState = state.liveState,
                                apps = state.apps,
                                onOpenTvPicker = { showTvPicker = true },
                                onExitEasyMode = { viewModel.selectTab(MainTab.REMOTE) },
                                onTogglePower = { viewModel.togglePower() },
                                onToggleMute = { viewModel.toggleMute() },
                                onVolumeDelta = { delta -> viewModel.adjustVolumeDelta(delta) },
                                onSendKey = { key, label -> viewModel.sendKey(key, label) },
                                onOpenInputsSheet = {
                                    viewModel.refreshActiveDeviceState()
                                    showInputsSheet = true
                                },
                                onOpenNumpadSheet = { showNumpadSheet = true },
                                onOpenCustomizerSheet = { showEasyAppsSheet = true },
                                onLaunchApp = { app -> viewModel.launchApp(app) }
                            )
                        }
                    }

                    if (state.activeTab != MainTab.EASY) {
                        BottomNavigationBar(
                            activeTab = state.activeTab,
                            onSelectTab = { viewModel.selectTab(it) }
                        )
                    }
                }
            }

            // Live Native Toast Pill
            AnimatedVisibility(
                visible = !state.toastMessage.isNullOrBlank(),
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 12.dp, start = 20.dp, end = 20.dp)
            ) {
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = palette.sheetSurface.copy(alpha = 0.96f),
                    border = BorderStroke(1.dp, palette.accent),
                    shadowElevation = 10.dp
                ) {
                    Text(
                        text = state.toastMessage.orEmpty(),
                        color = palette.textPrimary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.ExtraBold,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 9.dp)
                    )
                }
            }
        }

        // Material 3 ModalBottomSheets
        if (showTvPicker) {
            TvPickerSheet(
                devices = state.preferences.devices,
                activeDeviceId = activeDevice?.id,
                onSelectDevice = { viewModel.selectDevice(it.id) },
                onDeleteDevice = { viewModel.removeDevice(it.id) },
                onAddNewTv = { viewModel.openSetupWizard() },
                onOpenAppearance = { showAppearanceSheet = true },
                onDismiss = { showTvPicker = false }
            )
        }

        if (showAppearanceSheet) {
            AppearanceSheet(
                appearance = appearance,
                activeBrand = activeBrand,
                onUpdateAppearance = { transform -> viewModel.updateAppearance(transform) },
                onDismiss = { showAppearanceSheet = false }
            )
        }

        if (showInputsSheet) {
            VideoInputsSheet(
                inputs = state.inputs,
                activeInputLabel = state.liveState.activeInput ?: activeDevice?.activeInput,
                onSelectInput = { viewModel.switchInput(it) },
                onDismiss = { showInputsSheet = false }
            )
        }

        if (showEasyAppsSheet && activeDevice != null) {
            EasyAppsCustomizerSheet(
                apps = state.apps,
                currentLimit = activeDevice.easyAppsLimit,
                onSelectLimit = { viewModel.setEasyAppsLimit(it) },
                onMoveApp = { appId, delta -> viewModel.moveAppInOrder(appId, delta) },
                onToggleHidden = { appId -> viewModel.toggleHiddenApp(appId) },
                onDismiss = { showEasyAppsSheet = false }
            )
        }

        if (showNumpadSheet) {
            NumpadSheet(
                dialBuffer = state.dialBuffer,
                onDigit = { viewModel.dialDigit(it) },
                onBackspace = { viewModel.backspaceDial() },
                onSubmit = { viewModel.submitDial() },
                onDismiss = {
                    viewModel.clearDial()
                    showNumpadSheet = false
                }
            )
        }
    }
}

@Composable
private fun BottomNavigationBar(
    activeTab: MainTab,
    onSelectTab: (MainTab) -> Unit
) {
    val palette = LocalBrandPalette.current
    val items = listOf(
        Triple(MainTab.REMOTE, "Control", Icons.Rounded.SettingsRemote),
        Triple(MainTab.APPS, "Apps", Icons.Rounded.Apps),
        Triple(MainTab.MACROS, "Macros", Icons.Rounded.Bolt),
        Triple(MainTab.DIAGNOSTICS, "Salud", Icons.Rounded.MonitorHeart),
        Triple(MainTab.EASY, "Fácil", Icons.Rounded.AccessibilityNew)
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.background)
    ) {
        HorizontalDivider(color = palette.textPrimary.copy(alpha = 0.08f))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            items.forEach { (tab, label, icon) ->
                val selected = tab == activeTab
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(16.dp))
                        .background(if (selected) palette.accentDim else Color.Transparent)
                        .clickable { onSelectTab(tab) }
                        .padding(vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(2.dp)
                ) {
                    Icon(
                        imageVector = icon,
                        contentDescription = label,
                        tint = if (selected) palette.accentBright else palette.textSecondary,
                        modifier = Modifier.size(20.dp)
                    )
                    Text(
                        text = label,
                        color = if (selected) palette.textPrimary else palette.textSecondary,
                        fontSize = 11.sp,
                        fontWeight = if (selected) FontWeight.ExtraBold else FontWeight.SemiBold
                    )
                }
            }
        }
    }
}
