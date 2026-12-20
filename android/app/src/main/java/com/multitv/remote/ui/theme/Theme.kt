package com.multitv.remote.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import com.multitv.remote.data.model.TvBrand

@Immutable
data class BrandPalette(
    val accent: Color,
    val accentBright: Color,
    val accentDim: Color,
    val surface: Color,
    val card: Color,
    val border: Color
)

val AndroidTvPalette = BrandPalette(
    accent = Color(0xFF10B981),
    accentBright = Color(0xFF34D399),
    accentDim = Color(0x3810B981),
    surface = Color(0xFF070F0D),
    card = Color(0xFF0E1C18),
    border = Color(0x4734D399)
)

val LgWebOsPalette = BrandPalette(
    accent = Color(0xFFE0005A),
    accentBright = Color(0xFFFF3385),
    accentDim = Color(0x38E0005A),
    surface = Color(0xFF0E090C),
    card = Color(0xFF181016),
    border = Color(0x38FF4082)
)

val RokuPalette = BrandPalette(
    accent = Color(0xFF8B5CF6),
    accentBright = Color(0xFFA78BFA),
    accentDim = Color(0x3D8B5CF6),
    surface = Color(0xFF0B0912),
    card = Color(0xFF151221),
    border = Color(0x38A78BFA)
)

val FireTvPalette = BrandPalette(
    accent = Color(0xFFF97316),
    accentBright = Color(0xFFFB923C),
    accentDim = Color(0x3DF97316),
    surface = Color(0xFF110B07),
    card = Color(0xFF1C130D),
    border = Color(0x3DFB923C)
)

fun brandPaletteFor(brand: TvBrand): BrandPalette = when (brand) {
    TvBrand.ANDROID_TV -> AndroidTvPalette
    TvBrand.LG_WEBOS -> LgWebOsPalette
    TvBrand.ROKU -> RokuPalette
    TvBrand.FIRE_TV -> FireTvPalette
}

val LocalBrandPalette = staticCompositionLocalOf { AndroidTvPalette }

val OledBlack = Color(0xFF000000)
val TextPrimary = Color(0xFFF4F4F8)
val TextSecondary = Color(0xFFA1A1AA)
val TextMuted = Color(0xFF71717A)
val SheetSurface = Color(0xFF171822)
val StatusGreen = Color(0xFF34D399)
val StatusAmber = Color(0xFFFBBF24)
val PowerRed = Color(0xFFDC2626)
val PowerGreen = Color(0xFF059669)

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
    content: @Composable () -> Unit
) {
    val palette = brandPaletteFor(brand)
    val colorScheme = darkColorScheme(
        primary = palette.accent,
        onPrimary = Color.White,
        primaryContainer = palette.accentDim,
        onPrimaryContainer = Color.White,
        secondary = palette.accentBright,
        onSecondary = Color.Black,
        background = OledBlack,
        onBackground = TextPrimary,
        surface = palette.surface,
        onSurface = TextPrimary,
        surfaceVariant = palette.card,
        onSurfaceVariant = TextSecondary,
        outline = palette.border
    )

    CompositionLocalProvider(LocalBrandPalette provides palette) {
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
