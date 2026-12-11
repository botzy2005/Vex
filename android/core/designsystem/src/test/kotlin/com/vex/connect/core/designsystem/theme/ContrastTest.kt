package com.vex.connect.core.designsystem.theme

import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/**
 * The phone's colours meet the same WCAG ratios the desktop checks for its tokens (tests/tokens.test.ts), in both
 * schemes, and the shared values match the desktop tokens (src/styles/tokens.css).
 */
class ContrastTest {
    private fun channel(c: Float): Double = if (c <= 0.04045f) c / 12.92 else ((c + 0.055) / 1.055).pow(2.4)
    private fun lum(c: Color): Double = 0.2126 * channel(c.red) + 0.7152 * channel(c.green) + 0.0722 * channel(c.blue)

    /** Translucent foregrounds (lines) are composited over the background first, as on screen. */
    private fun over(fg: Color, bg: Color): Color = Color(
        red = fg.red * fg.alpha + bg.red * (1 - fg.alpha),
        green = fg.green * fg.alpha + bg.green * (1 - fg.alpha),
        blue = fg.blue * fg.alpha + bg.blue * (1 - fg.alpha),
    )

    private fun ratio(fg: Color, bg: Color): Double {
        val a = lum(over(fg, bg)); val b = lum(bg)
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }

    private fun check(name: String, fg: Color, bg: Color, min: Double) {
        val r = ratio(fg, bg)
        assertTrue("$name: ${"%.2f".format(r)}:1 is below $min:1", r >= min)
    }

    private fun scheme(dark: Boolean) {
        val s = if (dark) DarkScheme else LightScheme
        val x = if (dark) DarkExtras else LightExtras
        val tag = if (dark) "dark" else "light"
        for ((bgName, bg) in listOf("background" to s.background, "surface" to s.surface, "elevated" to x.elevated)) {
            check("$tag text on $bgName", s.onSurface, bg, 7.0)
            check("$tag secondary text on $bgName", x.textDim, bg, 4.5)
        }
        // faint text (hints, timestamps) is used on the page and on cards, not on elevated fills (as on the desktop)
        check("$tag faint text on background", x.textFaint, s.background, 3.0)
        check("$tag faint text on surface", x.textFaint, s.surface, 3.0)
        check("$tag accent on background", s.primary, s.background, 3.0)
        check("$tag label on accent", s.onPrimary, s.primary, 4.5)
        check("$tag error text", s.error, s.background, 4.5)
        check("$tag ok text", x.ok, s.background, 4.5)
        check("$tag warning text", x.warn, s.background, 3.0)
    }

    @Test fun darkSchemeMeetsContrast() = scheme(dark = true)

    @Test fun lightSchemeMeetsContrast() = scheme(dark = false)

    @Test fun sharedValuesMatchTheDesktopTokens() {
        // --vex-bg / --vex-surface / --vex-text / --vex-text-dim / --vex-text-faint / --vex-accent, both schemes
        assertEquals(Color(0xFF101114), DarkScheme.background)
        assertEquals(Color(0xFF1B1D23), DarkScheme.surface)
        assertEquals(Color(0xFFE7E9F0), DarkScheme.onSurface)
        assertEquals(Color(0xFF969BA8), DarkExtras.textDim)
        assertEquals(Color(0xFF666B78), DarkExtras.textFaint)
        assertEquals(Color(0xFFA5B4FC), DarkScheme.primary)
        assertEquals(Color(0xFFF3F4F7), LightScheme.background)
        assertEquals(Color(0xFFFFFFFF), LightScheme.surface)
        assertEquals(Color(0xFF17181D), LightScheme.onSurface)
        assertEquals(Color(0xFF565B6B), LightExtras.textDim)
        assertEquals(Color(0xFF767B8A), LightExtras.textFaint)
        assertEquals(Color(0xFF5B6CD6), LightScheme.primary)
    }
}
