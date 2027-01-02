package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** As cores do escuro, de `apps/desktop/src/ui/theme.rs`. */
object Dark {
    val background = Color(0xFF0A0A0D)
    val subtle = Color(0xFF121216)
    val surface = Color(0xFF19191F)
    val elevated = Color(0xFF202027)
    val inset = Color(0xFF0D0D11)
    val text = Color.White
    val secondary = Color(0xFFC4C4CE)
    val muted = Color(0xFF8A8A97)
    val edge = Color(0xFF272730)
    val strongEdge = Color(0xFF3A3A47)
    val accent = Color(0xFFFF389D)
    /** Quem é marcado em uma mensagem. */
    val mark = Color(0xFFFF9BD6)
    val success = Color(0xFF24C98D)
    val danger = Color(0xFFF0483E)
    val warning = Color(0xFFF5A524)
    val hushed = Color(0xFFB49BFF)
    val avatars = listOf(
        Color(0xFF2E223A) to Color(0xFFE9B8FF),
        Color(0xFF1B2F38) to Color(0xFF8EE5FF),
        Color(0xFF2E2B1C) to Color(0xFFFFE08A),
        Color(0xFF1B3328) to Color(0xFF8FF0C4),
        Color(0xFF362226) to Color(0xFFFFB3B0),
    )
}

val LocalFont = staticCompositionLocalOf<FontFamily> { FontFamily.Default }

fun figtree(context: Context) = FontFamily(
    Font("Figtree-Regular.ttf", context.assets, FontWeight.Normal),
    Font("Figtree-Medium.ttf", context.assets, FontWeight.Medium),
    Font("Figtree-SemiBold.ttf", context.assets, FontWeight.SemiBold),
    Font("Figtree-Bold.ttf", context.assets, FontWeight.Bold),
)

/** Os desenhos do programa, de `apps/desktop/src/ui/icons.rs`. */
object Icons {
    fun drawn(name: String, vararg paths: String) =
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
            for (path in paths) {
                addPath(
                    addPathNodes(path),
                    stroke = SolidColor(Color.White),
                    strokeLineWidth = 2f,
                    strokeLineCap = StrokeCap.Round,
                    strokeLineJoin = StrokeJoin.Round,
                )
            }
        }.build()

    val pin = drawn("pin", "M9 3h6l-1 7 4 3v2H6v-2l4-3z", "M12 15v6")
    val mic = drawn(
        "mic",
        "M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z",
        "M19 10v2a7 7 0 0 1-14 0v-2M12 19v4M8 23h8",
    )
    val micOff = drawn(
        "micOff",
        "M1 1l22 22M9 9v3a3 3 0 0 0 5.12 2.12M15 9.34V4a3 3 0 0 0-5.94-.6",
        "M17 16.95A7 7 0 0 1 5 12v-2m14 0v2a7 7 0 0 1-.11 1.23M12 19v4M8 23h8",
    )
    val headphones = drawn(
        "headphones",
        "M3 18v-6a9 9 0 0 1 18 0v6",
        "M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z",
    )
    val headphonesOff = drawn(
        "headphonesOff",
        "M1 1l22 22M3 18v-6a9 9 0 0 1 15.2-6.5M21 12v6",
        "M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z",
    )
    val sound = drawn(
        "sound",
        "M11 5 6 9H2v6h4l5 4z",
        "M15.54 8.46a5 5 0 0 1 0 7.07M18.5 5.5a9.2 9.2 0 0 1 0 13",
    )
    val exit = drawn("exit", "M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9")
    val lock = drawn("lock", "M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z", "M8 11V7a4 4 0 0 1 8 0v4")
    val eye = drawn("eye", "M1.5 12S5.5 4.5 12 4.5 22.5 12 22.5 12 18.5 19.5 12 19.5 1.5 12 1.5 12z", "M8.8 12a3.2 3.2 0 1 0 6.4 0a3.2 3.2 0 1 0 -6.4 0z")
    val screen = drawn("screen", "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z", "M8 21h8M12 17v4")
    val home = drawn("home", "M3.5 11 12 3.5 20.5 11", "M5.5 9.5V20h13V9.5M9.5 20v-6h5v6")
    val servers = drawn("servers", "M4.5 4h15A1.5 1.5 0 0 1 21 5.5v4a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 9.500v-4A1.5 1.5 0 0 1 4.5 4z", "M4.5 13h15a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.500v-4A1.5 1.5 0 0 1 4.5 13z", "M6.5 7.5h.01M6.5 16.5h.01")
    val person = drawn("person", "M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2", "M12 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8z")
    val friends = drawn("friends", "M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2", "M9 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8z", "M23 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75")
    val close = drawn("close", "M5 5l14 14M19 5 5 19")
    val check = drawn("check", "M4.500 12.500l5 5 10-11")
    val send = drawn("send", "M22 2 11 13M22 2l-7 20-4-9-9-4z")
    val trash = drawn("trash", "M3.500 6h17M8.500 6V3.500h7V6M5.500 6l1 14.500h11l1-14.500M10 10.500v6M14 10.500v6")
    val megaphone = drawn("megaphone", "M3 11v2a1 1 0 0 0 1 1h3l9 5V5L7 10H4a1 1 0 0 0-1 1z", "M7 14l1.500 6h2.500l-1.200-4.500M19.500 9a4 4 0 0 1 0 6")
    val bell = drawn("bell", "M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9", "M13.7 21a2 2 0 0 1-3.4 0")
    val text = drawn("text", "M4 9h16M4 15h16M10 3 8 21M16 3l-2 18")
    val devices = drawn("devices", "M4 4h13a1.500 1.500 0 0 1 1.500 1.500V8M14 17H2.500M4 4a1.500 1.500 0 0 0-1.500 1.500V17", "M16 11h4.500a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H16a1 1 0 0 1-1-1v-8a1 1 0 0 1 1-1z")
    val clip = drawn("clip", "M21.4 11.050l-9.200 9.200a6 6 0 0 1-8.500-8.500l9.200-9.200a4 4 0 0 1 5.660 5.660l-9.200 9.200a2 2 0 0 1-2.830-2.830l8.490-8.480")
    val phone = drawn("phone", "M22 16.920v3a2 2 0 0 1-2.180 2 19.800 19.800 0 0 1-8.630-3.070 19.500 19.500 0 0 1-6-6 19.800 19.800 0 0 1-3.070-8.670A2 2 0 0 1 4.110 2h3a2 2 0 0 1 2 1.720c.130.960.360 1.900.700 2.810a2 2 0 0 1-.450 2.110L8.090 9.910a16 16 0 0 0 6 6l1.270-1.270a2 2 0 0 1 2.110-.450c.910.340 1.850.570 2.810.700A2 2 0 0 1 22 16.920z")
    val chat = drawn("chat", "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z")
    val plus = drawn("plus", "M12 5v14M5 12h14")
    val picture = drawn("picture", "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z", "M8.500 7a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3z", "M21 15l-5-5L5 21")
    val file = drawn("file", "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z", "M14 2v6h6")
    val star = drawn("star", "M12 2.500l2.940 5.960 6.580.960-4.760 4.640 1.120 6.550L12 17.520l-5.880 3.090 1.120-6.550L2.480 9.420l6.580-.960z")
    val clock = drawn("clock", "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z", "M12 7.500V12l3 2")
    val camera = drawn("camera", "M3 6h11a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z", "M16 10.500l7-4v11l-7-4")
    val flip = drawn("flip", "M21 5v5h-5M3 19v-5h5", "M20 10a8.500 8.500 0 0 0-15-2.500M4 14a8.500 8.500 0 0 0 15 2.500")
    val expand = drawn("expand", "M14 4h6v6M20 4l-6.500 6.500M10 20H4v-6M4 20l6.500-6.500")
    val more = drawn("more", "M12 5h.01M12 12h.01M12 19h.01")
    val reply = drawn("reply", "M9 14 4 9l5-5", "M4 9h10a6 6 0 0 1 6 6v5")
    val edit = drawn("edit", "M12 20h9", "M16.500 3.500a2.120 2.120 0 0 1 3 3L7 19l-4 1 1-4z")
    val copy = drawn("copy", "M11 9h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2z", "M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1")
    val flag = drawn("flag", "M5 21V4M5 4h11l-2 4 2 4H5")
    val block = drawn("block", "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z", "M5.700 5.700l12.600 12.600")
    val note = drawn("note", "M9 18V5l12-2v13", "M6 15a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM18 13a3 3 0 1 0 0 6 3 3 0 0 0 0-6z")
    val back = drawn("back", "M19 12H5M12 19l-7-7 7-7")
    val download = drawn("download", "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3")
    val forward = drawn("forward", "M9 6l6 6-6 6")
    val refresh = drawn("refresh", "M21 4v6h-6M3 20v-6h6", "M20.5 10A9 9 0 0 0 5.6 6.2L3 9M3.5 14a9 9 0 0 0 14.9 3.8L21 15")
    val next = drawn("next", "M5 5l9 7-9 7z", "M19 5v14")
    val gear = drawn("gear", "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z", "M19.400 15a1.650 1.650 0 0 0 .330 1.820l.060.060a2 2 0 1 1-2.830 2.830l-.060-.060a1.650 1.650 0 0 0-2.800 1.170V21a2 2 0 0 1-4 0v-.090a1.650 1.650 0 0 0-2.900-1.080l-.060.060a2 2 0 1 1-2.830-2.830l.060-.060A1.650 1.650 0 0 0 3.090 14H3a2 2 0 0 1 0-4h.090a1.650 1.650 0 0 0 1.080-2.900l-.060-.060a2 2 0 1 1 2.830-2.830l.060.060A1.650 1.650 0 0 0 10 3.090V3a2 2 0 0 1 4 0v.090a1.650 1.650 0 0 0 2.900 1.080l.060-.060a2 2 0 1 1 2.830 2.830l-.060.060A1.650 1.650 0 0 0 20.910 10H21a2 2 0 0 1 0 4h-.090a1.650 1.650 0 0 0-1.510 1z")
    val enter = drawn("enter", "M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4M10 17l5-5-5-5M15 12H3")
}

@Composable
fun Words(
    text: String,
    modifier: Modifier = Modifier,
    size: Int = 15,
    weight: FontWeight = FontWeight.Normal,
    color: Color = Dark.text,
    lines: Int = Int.MAX_VALUE,
    align: TextAlign? = null,
) = Text(
    text,
    modifier,
    color,
    fontSize = size.sp,
    lineHeight = (size * 1.35).sp,
    fontWeight = weight,
    fontFamily = LocalFont.current,
    textAlign = align,
    maxLines = lines,
    overflow = TextOverflow.Ellipsis,
)

enum class Kind(val edge: Color, val ink: Color) {
    Plain(Dark.strongEdge, Dark.text),
    Main(Dark.accent, Dark.accent),
    Danger(Dark.danger, Dark.danger),
    Hushed(Dark.hushed, Dark.hushed),
    Open(Dark.success, Dark.success),
}

private fun Kind.back() =
    if (this == Kind.Plain) Dark.elevated else edge.copy(alpha = .13f).compositeOver(Dark.background)

/** Um botão do programa: contorno, e não cheio. */
@Composable
fun Press(
    label: String,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    kind: Kind = Kind.Plain,
    enabled: Boolean = true,
    onPress: () -> Unit,
) {
    val fade = if (enabled) 1f else .45f
    val shape = RoundedCornerShape(10.dp)
    Row(
        modifier
            .height(50.dp)
            .clip(shape)
            .background(kind.back())
            .border(BorderStroke(2.dp, kind.edge.copy(alpha = fade)), shape)
            .clickable(enabled, role = Role.Button, onClick = onPress)
            .padding(horizontal = 14.dp),
        Arrangement.spacedBy(9.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, Modifier.size(19.dp), kind.ink.copy(alpha = fade))
        Words(label, weight = FontWeight.SemiBold, color = kind.ink.copy(alpha = fade), lines = 1)
    }
}

/** Só com o desenho. `label` é o que o leitor de tela diz. */
@Composable
fun Tool(
    icon: ImageVector,
    label: String,
    modifier: Modifier = Modifier,
    kind: Kind = Kind.Plain,
    onPress: () -> Unit,
) {
    val shape = RoundedCornerShape(12.dp)
    Box(
        modifier
            .height(58.dp)
            .clip(shape)
            .background(kind.back())
            .border(BorderStroke(2.dp, kind.edge), shape)
            .clickable(role = Role.Button, onClick = onPress),
        Alignment.Center,
    ) {
        Icon(icon, label, Modifier.size(24.dp), kind.ink)
    }
}

/** Um desenho que se toca, sem contorno: no alto das telas e nas linhas das listas. */
@Composable
fun Mark(icon: ImageVector, label: String, color: Color = Dark.secondary, onPress: () -> Unit) = Box(
    Modifier.size(48.dp).clip(RoundedCornerShape(10.dp)).clickable(role = Role.Button, onClick = onPress),
    Alignment.Center,
) { Icon(icon, label, Modifier.size(21.dp), color) }

@Composable
fun Avatar(name: String, index: Int, size: Dp) {
    val (back, ink) = Dark.avatars[index % Dark.avatars.size]
    val parts = name.trim().split(Regex("\\s+"))
    val letters = if (parts.size > 1) "${parts[0].take(1)}${parts[1].take(1)}" else name.trim().take(2)
    Box(Modifier.size(size).background(back, RoundedCornerShape(11.dp)), Alignment.Center) {
        Words(letters.uppercase(), size = (size.value * .36).toInt(), weight = FontWeight.Bold, color = ink)
    }
}

@Composable
fun Line() = Box(Modifier.fillMaxWidth().height(1.dp).background(Dark.edge))

@Composable
fun Field(label: String, value: String, focus: FocusRequester? = null, isSecret: Boolean = false, onChange: (String) -> Unit) {
    val shape = RoundedCornerShape(10.dp)
    // Trocado por fora, o texto novo se continua do fim.
    var typed by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    if (typed.text != value) typed = TextFieldValue(value, TextRange(value.length))
    BasicTextField(
        typed,
        {
            typed = it
            if (it.text != value) onChange(it.text)
        },
        Modifier.fillMaxWidth().then(if (focus == null) Modifier else Modifier.focusRequester(focus)),
        singleLine = true,
        visualTransformation = if (isSecret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = if (isSecret) KeyboardOptions(keyboardType = KeyboardType.Password) else KeyboardOptions.Default,
        textStyle = TextStyle(Dark.text, 16.sp, fontFamily = LocalFont.current),
        cursorBrush = SolidColor(Dark.accent),
        decorationBox = { inner ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(50.dp)
                    .background(Dark.inset, shape)
                    .border(BorderStroke(2.dp, Dark.strongEdge), shape)
                    .padding(horizontal = 14.dp),
                Alignment.CenterStart,
            ) {
                if (value.isEmpty()) Words(label, color = Dark.muted, size = 16)
                inner()
            }
        },
    )
}
