package doppio.android.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import doppio.android.R
import doppio.android.api.Ink
import doppio.android.session.Theme

/** The colors of web/src/styles/tokens.css. The four inks are the only saturated ones. */
data class Palette(
    val dark: Boolean,
    val ground: Color,
    val surface: Color,
    val raise: Color,
    val ink: Color,
    val steel: Color,
    val rule: Color,
    val enamel: Color,
    val onEnamel: Color,
    val enamelSoft: Color,
    val marks: Map<Ink, Color>,
    val solidMarks: Map<Ink, Color>,
)

private val Light = Palette(
    dark = false,
    ground = Color(0xFFF2F5F4),
    surface = Color(0xFFFAFCFB),
    raise = Color(0xFFFFFFFF),
    ink = Color(0xFF0E1F1B),
    steel = Color(0xFF4D5B58),
    rule = Color(0xFFD2DBD8),
    enamel = Color(0xFF12463D),
    onEnamel = Color(0xFFF2F5F4),
    enamelSoft = Color(0xFFDFE9E6),
    marks = mapOf(
        Ink.YELLOW to Color(0xFFF2D65E), Ink.GREEN to Color(0xFFBFE3B4),
        Ink.BLUE to Color(0xFFBCD8F0), Ink.PINK to Color(0xFFF6C5D5),
    ),
    solidMarks = mapOf(
        Ink.YELLOW to Color(0xFFE3B600), Ink.GREEN to Color(0xFF3F9D54),
        Ink.BLUE to Color(0xFF2F78BD), Ink.PINK to Color(0xFFD6457F),
    ),
)

private val Dark = Palette(
    dark = true,
    ground = Color(0xFF1F1815),
    surface = Color(0xFF271F1B),
    raise = Color(0xFF30261F),
    ink = Color(0xFFEEF2F0),
    steel = Color(0xFFB1BAB7),
    rule = Color(0xFF3D312B),
    enamel = Color(0xFFA8D5C2),
    onEnamel = Color(0xFF10231D),
    enamelSoft = Color(0xFF2B3A34),
    marks = mapOf(
        Ink.YELLOW to Color(0xFF6E5B0C), Ink.GREEN to Color(0xFF2F6A3D),
        Ink.BLUE to Color(0xFF2B5A8C), Ink.PINK to Color(0xFF8D3659),
    ),
    solidMarks = mapOf(
        Ink.YELLOW to Color(0xFFE3B600), Ink.GREEN to Color(0xFF5FBF77),
        Ink.BLUE to Color(0xFF5AA2E6), Ink.PINK to Color(0xFFEE6A9B),
    ),
)

val LocalPalette = staticCompositionLocalOf { Light }

private fun Palette.scheme(): ColorScheme = (if (dark) darkColorScheme() else lightColorScheme()).copy(
    primary = enamel, onPrimary = onEnamel,
    primaryContainer = enamelSoft, onPrimaryContainer = ink,
    secondary = steel, onSecondary = ground,
    secondaryContainer = enamelSoft, onSecondaryContainer = ink,
    tertiary = enamel, onTertiary = onEnamel,
    tertiaryContainer = enamelSoft, onTertiaryContainer = ink,
    background = ground, onBackground = ink,
    surface = ground, onSurface = ink,
    surfaceVariant = surface, onSurfaceVariant = steel,
    surfaceTint = Color.Transparent,
    surfaceBright = raise, surfaceDim = surface,
    surfaceContainerLowest = raise, surfaceContainerLow = surface, surfaceContainer = surface,
    surfaceContainerHigh = raise, surfaceContainerHighest = raise,
    outline = steel, outlineVariant = rule,
    inverseSurface = ink, inverseOnSurface = ground, inversePrimary = if (dark) Light.enamel else Dark.enamel,
    error = if (dark) Color(0xFFFFB4AB) else Color(0xFFA3261C),
    onError = if (dark) Color(0xFF690005) else Color.White,
)

@OptIn(ExperimentalTextApi::class)
private fun grotesk(weight: Int) =
    Font(R.font.schibsted_grotesk, FontWeight(weight), variationSettings = FontVariation.Settings(FontVariation.weight(weight)))

@OptIn(ExperimentalTextApi::class)
private fun literata(resource: Int, weight: Int, style: FontStyle) =
    Font(resource, FontWeight(weight), style, variationSettings = FontVariation.Settings(FontVariation.weight(weight)))

private val Grotesk = FontFamily(listOf(400, 450, 500, 600, 700).map(::grotesk))

/** For the words of an article outside the article, such as the quote of a highlight. */
val Literata = FontFamily(
    literata(R.font.literata, 400, FontStyle.Normal),
    literata(R.font.literata, 700, FontStyle.Normal),
    literata(R.font.literata_italic, 400, FontStyle.Italic),
)

private val Type = Typography().run {
    fun TextStyle.ours(weight: Int? = null) = copy(fontFamily = Grotesk, fontWeight = weight?.let(::FontWeight) ?: fontWeight, letterSpacing = 0.em)
    copy(
        displayLarge = displayLarge.ours(), displayMedium = displayMedium.ours(), displaySmall = displaySmall.ours(),
        headlineLarge = headlineLarge.ours(700), headlineMedium = headlineMedium.ours(700),
        headlineSmall = headlineSmall.ours(700).copy(letterSpacing = (-0.02).em),
        titleLarge = titleLarge.ours(700), titleMedium = titleMedium.ours(600), titleSmall = titleSmall.ours(600),
        bodyLarge = bodyLarge.ours().copy(lineHeight = 22.sp), bodyMedium = bodyMedium.ours(), bodySmall = bodySmall.ours(),
        labelLarge = labelLarge.ours(600), labelMedium = labelMedium.ours(500), labelSmall = labelSmall.ours(500),
    )
}

@Composable
fun isDark(theme: Theme) = when (theme) {
    Theme.SYSTEM -> isSystemInDarkTheme()
    Theme.LIGHT -> false
    Theme.DARK -> true
}

@Composable
fun DoppioTheme(dark: Boolean, content: @Composable () -> Unit) {
    val palette = if (dark) Dark else Light
    val window = LocalActivity.current!!.window
    SideEffect {
        // The person may have chosen another theme than their device has.
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }
    CompositionLocalProvider(LocalPalette provides palette, LocalContentColor provides palette.ink) {
        MaterialTheme(
            colorScheme = palette.scheme(),
            typography = Type,
            shapes = Shapes(
                extraSmall = RoundedCornerShape(6.dp), small = RoundedCornerShape(7.dp), medium = RoundedCornerShape(8.dp),
                large = RoundedCornerShape(12.dp), extraLarge = RoundedCornerShape(16.dp),
            ),
            content = content,
        )
    }
}
