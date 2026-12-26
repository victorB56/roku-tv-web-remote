package com.multitv.remote.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.AppThemePreset
import com.multitv.remote.data.model.AppearanceSettings
import com.multitv.remote.data.model.TvBrand

val OledBlack = Color(0xFF000000)
private val DarkTextPrimary = Color(0xFFF4F4F8)
private val DarkTextSecondary = Color(0xFFA1A1AA)
private val DarkTextMuted = Color(0xFF71717A)
private val DarkSheetSurface = Color(0xFF171822)

val TextPrimary: Color
    @Composable get() = LocalBrandPalette.current.textPrimary
val TextSecondary: Color
    @Composable get() = LocalBrandPalette.current.textSecondary
val TextMuted: Color
    @Composable get() = LocalBrandPalette.current.textMuted
val SheetSurface: Color
    @Composable get() = LocalBrandPalette.current.sheetSurface

val StatusGreen = Color(0xFF34D399)
val StatusAmber = Color(0xFFFBBF24)
val PowerRed = Color(0xFFDC2626)
val PowerGreen = Color(0xFF059669)

@Immutable
data class BrandPalette(
    val accent: Color,
    val accentBright: Color,
    val accentDim: Color,
    val surface: Color,
    val card: Color,
    val border: Color,
    val background: Color = OledBlack,
    val textPrimary: Color = DarkTextPrimary,
    val textSecondary: Color = DarkTextSecondary,
    val textMuted: Color = DarkTextMuted,
    val sheetSurface: Color = DarkSheetSurface,
    val onAccent: Color = Color.White,
    val controlSurface: Color = Color(0xFF14151E),
    val isLight: Boolean = false
)

val AndroidTvPalette = BrandPalette(
    accent = Color(0xFF10B981),
    accentBright = Color(0xFF34D399),
    accentDim = Color(0x3810B981),
    surface = Color(0xFF070F0D),
    card = Color(0xFF0E1C18),
    border = Color(0x4734D399),
    controlSurface = Color(0xFF122620)
)

val LgWebOsPalette = BrandPalette(
    accent = Color(0xFFE0005A),
    accentBright = Color(0xFFFF3385),
    accentDim = Color(0x38E0005A),
    surface = Color(0xFF0E090C),
    card = Color(0xFF181016),
    border = Color(0x38FF4082),
    controlSurface = Color(0xFF23151E)
)

val RokuPalette = BrandPalette(
    accent = Color(0xFF8B5CF6),
    accentBright = Color(0xFFA78BFA),
    accentDim = Color(0x3D8B5CF6),
    surface = Color(0xFF0B0912),
    card = Color(0xFF151221),
    border = Color(0x38A78BFA),
    controlSurface = Color(0xFF1E1930)
)

val FireTvPalette = BrandPalette(
    accent = Color(0xFFF97316),
    accentBright = Color(0xFFFB923C),
    accentDim = Color(0x3DF97316),
    surface = Color(0xFF110B07),
    card = Color(0xFF1C130D),
    border = Color(0x3DFB923C),
    controlSurface = Color(0xFF291C13)
)

val PureOledPalette = BrandPalette(
    accent = Color(0xFFE4E4E7),
    accentBright = Color(0xFFFFFFFF),
    accentDim = Color(0x2EE4E4E7),
    surface = Color(0xFF0A0A0D),
    card = Color(0xFF131318),
    border = Color(0x3DE4E4E7),
    sheetSurface = Color(0xFF14141A),
    onAccent = Color(0xFF09090B),
    controlSurface = Color(0xFF1C1C23)
)

val CyberVioletPalette = BrandPalette(
    accent = Color(0xFF8B5CF6),
    accentBright = Color(0xFFC4B5FD),
    accentDim = Color(0x3D8B5CF6),
    surface = Color(0xFF0C0818),
    card = Color(0xFF161129),
    border = Color(0x47A78BFA),
    sheetSurface = Color(0xFF17122B),
    controlSurface = Color(0xFF1E1738)
)

val EmeraldMatrixPalette = BrandPalette(
    accent = Color(0xFF10B981),
    accentBright = Color(0xFF34D399),
    accentDim = Color(0x3810B981),
    surface = Color(0xFF06110D),
    card = Color(0xFF0D1E18),
    border = Color(0x4734D399),
    sheetSurface = Color(0xFF0E1F19),
    controlSurface = Color(0xFF132A22)
)

val CrimsonPulsePalette = BrandPalette(
    accent = Color(0xFFE11D48),
    accentBright = Color(0xFFFB7185),
    accentDim = Color(0x38E11D48),
    surface = Color(0xFF13080C),
    card = Color(0xFF200E15),
    border = Color(0x47FB7185),
    sheetSurface = Color(0xFF210F16),
    controlSurface = Color(0xFF2D141E)
)

val OceanCyanPalette = BrandPalette(
    accent = Color(0xFF06B6D4),
    accentBright = Color(0xFF38BDF8),
    accentDim = Color(0x3806B6D4),
    surface = Color(0xFF061017),
    card = Color(0xFF0D1C26),
    border = Color(0x4738BDF8),
    sheetSurface = Color(0xFF0E1E29),
    controlSurface = Color(0xFF132938)
)

val AmberGoldPalette = BrandPalette(
    accent = Color(0xFFF59E0B),
    accentBright = Color(0xFFFBBF24),
    accentDim = Color(0x38F59E0B),
    surface = Color(0xFF140E06),
    card = Color(0xFF21170A),
    border = Color(0x47FBBF24),
    sheetSurface = Color(0xFF22180B),
    onAccent = Color(0xFF140E06),
    controlSurface = Color(0xFF2E210F)
)

val DaylightPalette = BrandPalette(
    accent = Color(0xFF2563EB),
    accentBright = Color(0xFF1D4ED8),
    accentDim = Color(0x202563EB),
    surface = Color(0xFFF1F5F9),
    card = Color(0xFFFFFFFF),
    border = Color(0x280F172A),
    background = Color(0xFFF4F6FA),
    textPrimary = Color(0xFF0F172A),
    textSecondary = Color(0xFF475569),
    textMuted = Color(0xFF64748B),
    sheetSurface = Color(0xFFFFFFFF),
    onAccent = Color.White,
    controlSurface = Color(0xFFE8EEF6),
    isLight = true
)

fun brandPaletteFor(brand: TvBrand): BrandPalette = when (brand) {
    TvBrand.ANDROID_TV -> AndroidTvPalette
    TvBrand.LG_WEBOS -> LgWebOsPalette
    TvBrand.ROKU -> RokuPalette
    TvBrand.FIRE_TV -> FireTvPalette
}

fun paletteFor(
    brand: TvBrand,
    appearance: AppearanceSettings
): BrandPalette {
    val base = when (appearance.themePreset) {
        AppThemePreset.AUTO_BRAND -> brandPaletteFor(brand)
        AppThemePreset.PURE_OLED -> PureOledPalette
        AppThemePreset.CYBER_VIOLET -> CyberVioletPalette
        AppThemePreset.EMERALD_MATRIX -> EmeraldMatrixPalette
        AppThemePreset.CRIMSON_PULSE -> CrimsonPulsePalette
        AppThemePreset.OCEAN_CYAN -> OceanCyanPalette
        AppThemePreset.AMBER_GOLD -> AmberGoldPalette
        AppThemePreset.DAYLIGHT -> DaylightPalette
    }
    if (base.isLight) return base
    return base.copy(
        background = if (appearance.pureBlackOled) OledBlack else base.surface
    )
}

fun previewSwatchFor(preset: AppThemePreset, activeBrand: TvBrand): Color = when (preset) {
    AppThemePreset.AUTO_BRAND -> brandPaletteFor(activeBrand).accent
    AppThemePreset.PURE_OLED -> PureOledPalette.accent
    AppThemePreset.CYBER_VIOLET -> CyberVioletPalette.accent
    AppThemePreset.EMERALD_MATRIX -> EmeraldMatrixPalette.accent
    AppThemePreset.CRIMSON_PULSE -> CrimsonPulsePalette.accent
    AppThemePreset.OCEAN_CYAN -> OceanCyanPalette.accent
    AppThemePreset.AMBER_GOLD -> AmberGoldPalette.accent
    AppThemePreset.DAYLIGHT -> DaylightPalette.accent
}

val LocalBrandPalette = staticCompositionLocalOf { AndroidTvPalette }
val LocalAppAppearance = staticCompositionLocalOf { AppearanceSettings() }

private val MultiTvTypography = Typography(
    headlineSmall = TextStyle(
        fontWeight = FontWeight.Black,
        fontSize = 22.sp,
        lineHeight = 28.sp,
        letterSpacing = (-0.3).sp
    ),
    titleMedium = TextStyle(
        fontWeight = FontWeight.ExtraBold,
        fontSize = 16.sp,
        lineHeight = 22.sp
    ),
    titleSmall = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 14.sp,
        lineHeight = 18.sp
    ),
    bodyMedium = TextStyle(
        fontWeight = FontWeight.Medium,
        fontSize = 13.sp,
        lineHeight = 18.sp
    ),
    labelLarge = TextStyle(
        fontWeight = FontWeight.ExtraBold,
        fontSize = 13.sp,
        lineHeight = 16.sp
    ),
    labelMedium = TextStyle(
        fontWeight = FontWeight.Bold,
        fontSize = 11.sp,
        lineHeight = 14.sp
    )
)

@Composable
fun MultiTvTheme(
    brand: TvBrand = TvBrand.ANDROID_TV,
    appearance: AppearanceSettings = AppearanceSettings(),
    content: @Composable () -> Unit
) {
    val palette = paletteFor(brand, appearance)
    val colorScheme = if (palette.isLight) {
        lightColorScheme(
            primary = palette.accent,
            onPrimary = palette.onAccent,
            primaryContainer = palette.accentDim,
            onPrimaryContainer = palette.textPrimary,
            secondary = palette.accentBright,
            onSecondary = Color.White,
            background = palette.background,
            onBackground = palette.textPrimary,
            surface = palette.surface,
            onSurface = palette.textPrimary,
            surfaceVariant = palette.card,
            onSurfaceVariant = palette.textSecondary,
            outline = palette.border
        )
    } else {
        darkColorScheme(
            primary = palette.accent,
            onPrimary = palette.onAccent,
            primaryContainer = palette.accentDim,
            onPrimaryContainer = palette.textPrimary,
            secondary = palette.accentBright,
            onSecondary = palette.onAccent,
            background = palette.background,
            onBackground = palette.textPrimary,
            surface = palette.surface,
            onSurface = palette.textPrimary,
            surfaceVariant = palette.card,
            onSurfaceVariant = palette.textSecondary,
            outline = palette.border
        )
    }

    CompositionLocalProvider(
        LocalBrandPalette provides palette,
        LocalAppAppearance provides appearance
    ) {
        MaterialTheme(
            colorScheme = colorScheme,
            typography = MultiTvTypography,
            content = content
        )
    }
}

fun parseHexColor(hex: String, fallback: Color = Color(0xFF1F2937)): Color {
    return runCatching {
        val cleaned = hex.trim().removePrefix("#")
        val value = cleaned.toLong(16)
        when (cleaned.length) {
            6 -> Color(0xFF000000L or value)
            8 -> Color(value)
            else -> fallback
        }
    }.getOrDefault(fallback)
}
