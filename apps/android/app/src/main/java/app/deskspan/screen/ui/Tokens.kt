// Made by packages/ui/build.mjs from theme.css. Don't edit.

package app.deskspan.screen.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

data class DeskColors(
    val bg: Color,
    val group: Color,
    val well: Color,
    val controlBorder: Color,
    val text: Color,
    val text2: Color,
    val text3: Color,
    val sep: Color,
    val accent: Color,
    val accentText: Color,
    val lime: Color,
    val onLime: Color,
    val green: Color,
    val greenSoft: Color,
    val orange: Color,
    val orangeSoft: Color,
    val red: Color,
)

val LightColors = DeskColors(
    bg = Color(0xFFF2F3F6),
    group = Color(0xFFFFFFFF),
    well = Color(0xFFF4F5F8),
    controlBorder = Color(0xFFD8DBE2),
    text = Color(0xFF111217),
    text2 = Color(0xFF646976),
    text3 = Color(0xFF80858F),
    sep = Color(0xFFE8EAEF),
    accent = Color(0xFF111217),
    accentText = Color(0xFFFFFFFF),
    lime = Color(0xFFDCF26A),
    onLime = Color(0xFF111217),
    green = Color(0xFF08703F),
    greenSoft = Color(0x2412A066),
    orange = Color(0xFF835300),
    orangeSoft = Color(0x24C27A00),
    red = Color(0xFFB3242A),
)

val DarkColors = DeskColors(
    bg = Color(0xFF0B0C0F),
    group = Color(0xFF15161B),
    well = Color(0xFF1C1D23),
    controlBorder = Color(0xFF31343C),
    text = Color(0xFFF3F4F6),
    text2 = Color(0xFF8B8F9A),
    text3 = Color(0xFF6F737D),
    sep = Color(0xFF23252C),
    accent = Color(0xFFF3F4F6),
    accentText = Color(0xFF111217),
    lime = Color(0xFFDCF26A),
    onLime = Color(0xFF111217),
    green = Color(0xFF3CCF8E),
    greenSoft = Color(0x243CCF8E),
    orange = Color(0xFFF2B84B),
    orangeSoft = Color(0x26F2B84B),
    red = Color(0xFFFF7A80),
)

val Radius = 14.dp
val RadiusCard = 20.dp
