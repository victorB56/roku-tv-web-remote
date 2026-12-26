package com.multitv.remote.data.model

import kotlinx.serialization.Serializable

@Serializable
enum class TvBrand(
    val displayName: String,
    val accentHex: String,
    val supportsChannels: Boolean,
    val supportsInputs: Boolean,
    val supportsMagicCursor: Boolean,
    val supportsDiscretePlayPause: Boolean
) {
    ANDROID_TV(
        displayName = "Android TV",
        accentHex = "#10B981",
        supportsChannels = true,
        supportsInputs = false,
        supportsMagicCursor = false,
        supportsDiscretePlayPause = false
    ),
    LG_WEBOS(
        displayName = "LG webOS",
        accentHex = "#E11D48",
        supportsChannels = true,
        supportsInputs = true,
        supportsMagicCursor = true,
        supportsDiscretePlayPause = true
    ),
    ROKU(
        displayName = "Roku TV",
        accentHex = "#9333EA",
        supportsChannels = true,
        supportsInputs = true,
        supportsMagicCursor = false,
        supportsDiscretePlayPause = false
    ),
    FIRE_TV(
        displayName = "Fire TV",
        accentHex = "#F97316",
        supportsChannels = false,
        supportsInputs = false,
        supportsMagicCursor = false,
        supportsDiscretePlayPause = false
    )
}

@Serializable
enum class RemoteKey {
    HOME,
    BACK,
    UP,
    DOWN,
    LEFT,
    RIGHT,
    SELECT,
    MENU,
    GUIDE,
    INFO,
    PLAY_PAUSE,
    PLAY,
    PAUSE,
    REW,
    FWD,
    REPLAY_10S,
    VOL_UP,
    VOL_DOWN,
    MUTE,
    CH_UP,
    CH_DOWN,
    POWER_ON,
    POWER_OFF,
    SCREEN_OFF,
    BACKSPACE,
    ENTER,
    DIGIT_0,
    DIGIT_1,
    DIGIT_2,
    DIGIT_3,
    DIGIT_4,
    DIGIT_5,
    DIGIT_6,
    DIGIT_7,
    DIGIT_8,
    DIGIT_9;

    companion object {
        fun fromDigit(digit: Int): RemoteKey? = when (digit) {
            0 -> DIGIT_0
            1 -> DIGIT_1
            2 -> DIGIT_2
            3 -> DIGIT_3
            4 -> DIGIT_4
            5 -> DIGIT_5
            6 -> DIGIT_6
            7 -> DIGIT_7
            8 -> DIGIT_8
            9 -> DIGIT_9
            else -> null
        }
    }
}

@Serializable
data class TvDevice(
    val id: String,
    val brand: TvBrand,
    val room: String,
    val name: String,
    val ip: String,
    val mac: String = "",
    val model: String = "",
    val paired: Boolean = false,
    val clientKey: String = "",
    val clientToken: String = "",
    val activeInput: String = "",
    val favorites: List<String> = emptyList(),
    val hiddenApps: List<String> = emptyList(),
    val appOrder: List<String> = emptyList(),
    /** Number of quick-access apps in Easy Mode (2, 4, 6, or 0 for all visible apps). */
    val easyAppsLimit: Int = 4
)

@Serializable
data class TvApp(
    val id: String,
    val name: String,
    val iconUrl: String? = null,
    val bgHex: String = "#1F2937",
    val abbr: String = "",
    val isFavorite: Boolean = false,
    val isHidden: Boolean = false
)

@Serializable
data class VideoInput(
    val id: String,
    val label: String,
    val subtitle: String = "",
    val isActive: Boolean = false
)

@Serializable
data class DiscoveredTv(
    val brand: TvBrand,
    val ip: String,
    val mac: String = "",
    val name: String,
    val model: String = "",
    val requiresPairing: Boolean = false,
    val protocolHint: String = ""
)

@Serializable
data class TvLiveState(
    val online: Boolean = false,
    val poweredOn: Boolean = false,
    val volume: Int? = null,
    val volumeMax: Int = 100,
    val muted: Boolean = false,
    val activeApp: String? = null,
    val activeInput: String? = null,
    val isHomeScreen: Boolean? = null
)

@Serializable
data class MacroStep(
    val key: RemoteKey,
    val delayMs: Long = 350L
)

@Serializable
enum class AppThemePreset(
    val displayName: String,
    val subtitle: String,
    val previewHex: String
) {
    AUTO_BRAND(
        displayName = "Auto por TV",
        subtitle = "Color según la marca activa",
        previewHex = "#10B981"
    ),
    PURE_OLED(
        displayName = "OLED Grafito",
        subtitle = "Monocromo en negro puro",
        previewHex = "#E4E4E7"
    ),
    CYBER_VIOLET(
        displayName = "Cyber Violeta",
        subtitle = "Púrpura eléctrico e índigo",
        previewHex = "#8B5CF6"
    ),
    EMERALD_MATRIX(
        displayName = "Esmeralda",
        subtitle = "Verde esmeralda vibrante",
        previewHex = "#10B981"
    ),
    CRIMSON_PULSE(
        displayName = "Carmesí",
        subtitle = "Rojo carmesí y rosa",
        previewHex = "#E11D48"
    ),
    OCEAN_CYAN(
        displayName = "Océano",
        subtitle = "Cian y azul cielo",
        previewHex = "#06B6D4"
    ),
    AMBER_GOLD(
        displayName = "Ámbar",
        subtitle = "Dorado cálido y naranja",
        previewHex = "#F59E0B"
    ),
    DAYLIGHT(
        displayName = "Claro / Día",
        subtitle = "Tema claro de alto contraste",
        previewHex = "#2563EB"
    )
}

@Serializable
enum class HapticStrength(
    val displayName: String,
    val shortLabel: String
) {
    OFF("Sin vibración", "Sin"),
    LIGHT("Suave", "Suave"),
    STRONG("Fuerte", "Fuerte")
}

@Serializable
enum class ButtonScale(
    val displayName: String
) {
    COMPACT("Compacto"),
    NORMAL("Estándar"),
    LARGE("Grande")
}

@Serializable
enum class DefaultNavMode(
    val displayName: String,
    val shortLabel: String
) {
    DPAD("Cruceta D-Pad", "D-Pad"),
    TRACKPAD("Trackpad / Magic", "Trackpad")
}

@Serializable
data class AppearanceSettings(
    val themePreset: AppThemePreset = AppThemePreset.AUTO_BRAND,
    val pureBlackOled: Boolean = true,
    val hapticStrength: HapticStrength = HapticStrength.LIGHT,
    val buttonScale: ButtonScale = ButtonScale.NORMAL,
    val hardwareVolumeKeys: Boolean = true,
    val defaultNavMode: DefaultNavMode = DefaultNavMode.DPAD
)

@Serializable
data class MacroDefinition(
    val id: String,
    val name: String,
    val icon: String = "⚡",
    val brandFilter: TvBrand? = null,
    val steps: List<MacroStep>,
    val isBuiltIn: Boolean = false
) {
    fun usesInfoKey(): Boolean = steps.any {
        it.key == RemoteKey.INFO || it.key == RemoteKey.MENU || it.key == RemoteKey.GUIDE
    }
}

data class SleepTimerState(
    val deviceId: String,
    val endsAtEpochMs: Long,
    val durationMinutes: Int
) {
    fun remainingSeconds(nowMs: Long = System.currentTimeMillis()): Long =
        ((endsAtEpochMs - nowMs) / 1000L).coerceAtLeast(0L)
}

data class MacroRecorderState(
    val isRecording: Boolean = false,
    val recordedSteps: List<MacroStep> = emptyList(),
    val lastKeyTimestampMs: Long? = null
)

@Serializable
enum class DiagnosticSeverity { INFO, WARNING, ERROR }

@Serializable
enum class DiagnosticLayer {
    NETWORK,
    ROKU_ECP,
    LG_WEBOS,
    FIRE_TV,
    ANDROID_TV,
    MACRO_GUARD,
    STORAGE
}

@Serializable
data class DiagnosticIncident(
    val id: String,
    val code: String,
    val layer: DiagnosticLayer,
    val severity: DiagnosticSeverity,
    val rootCause: String,
    val evidence: String,
    val remediation: String,
    val timestampMs: Long = System.currentTimeMillis(),
    val deviceRoom: String? = null
)

object DefaultMacros {
    fun seed(): List<MacroDefinition> = listOf(
        MacroDefinition(
            id = "builtin-roku-night",
            name = "Brillo Noche (Más oscuro)",
            icon = "🌙",
            brandFilter = TvBrand.ROKU,
            steps = listOf(
                MacroStep(RemoteKey.INFO, 750L),
                MacroStep(RemoteKey.DOWN, 320L),
                MacroStep(RemoteKey.SELECT, 450L),
                MacroStep(RemoteKey.LEFT, 280L),
                MacroStep(RemoteKey.LEFT, 280L),
                MacroStep(RemoteKey.BACK, 250L)
            ),
            isBuiltIn = true
        ),
        MacroDefinition(
            id = "builtin-roku-day",
            name = "Brillo Día (Normal)",
            icon = "☀️",
            brandFilter = TvBrand.ROKU,
            steps = listOf(
                MacroStep(RemoteKey.INFO, 750L),
                MacroStep(RemoteKey.DOWN, 320L),
                MacroStep(RemoteKey.SELECT, 450L),
                MacroStep(RemoteKey.RIGHT, 280L),
                MacroStep(RemoteKey.RIGHT, 280L),
                MacroStep(RemoteKey.BACK, 250L)
            ),
            isBuiltIn = true
        ),
        MacroDefinition(
            id = "builtin-webos-audio-only",
            name = "Solo Audio (Apagar pantalla)",
            icon = "🌙",
            brandFilter = TvBrand.LG_WEBOS,
            steps = listOf(
                MacroStep(RemoteKey.SCREEN_OFF, 250L)
            ),
            isBuiltIn = true
        ),
        MacroDefinition(
            id = "builtin-androidtv-guide",
            name = "Guía Rápida de Canales",
            icon = "📺",
            brandFilter = TvBrand.ANDROID_TV,
            steps = listOf(
                MacroStep(RemoteKey.GUIDE, 250L)
            ),
            isBuiltIn = true
        ),
        MacroDefinition(
            id = "builtin-mute-pause",
            name = "Pausar y Silenciar",
            icon = "🔇",
            brandFilter = null,
            steps = listOf(
                MacroStep(RemoteKey.PLAY_PAUSE, 250L),
                MacroStep(RemoteKey.MUTE, 200L)
            ),
            isBuiltIn = true
        )
    )
}

object HomeScreenGuard {
    fun isRokuHome(activeApp: String?): Boolean {
        if (activeApp.isNullOrBlank()) return true
        val lower = activeApp.trim().lowercase()
        return lower == "roku" ||
            lower == "home" ||
            lower == "inicio" ||
            lower.contains("roku home") ||
            lower.contains("dynamic menu")
    }

    fun shouldBlock(device: TvDevice, liveState: TvLiveState, macro: MacroDefinition): Boolean {
        if (device.brand != TvBrand.ROKU || !macro.usesInfoKey()) return false
        liveState.isHomeScreen?.let { return it }
        // Active HDMI / TV input (type="tvin") is never Roku Home.
        if (!liveState.activeInput.isNullOrBlank()) return false
        return isRokuHome(liveState.activeApp)
    }
}
