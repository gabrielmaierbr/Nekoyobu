package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Os status que se escolhem, como o Rust os chama. */
val MOODS = listOf(
    "online" to R.string.friend_here,
    "ausente" to R.string.mood_away,
    "ocupado" to R.string.mood_busy,
    "invisivel" to R.string.mood_invisible,
)

/** Uma insígnia: o nome, a cor e o desenho, como em `ui/medal.rs` e `assets/insignias` no computador. */
private class Honor(val name: Int, val color: Color, val isNumbered: Boolean, val art: ImageVector)

private val BADGES = mapOf(
    0 to Honor(
        R.string.medal_creator, Dark.accent, false,
        Icons.drawn(
            "criador",
            "M2 16Q2 9 4 2.5L9 6Q12 5 15 6L20 2.5Q22 9 22 16Q17 19.5 12 21Q7 19.5 2 16ZM6.5 11.5L9.5 13.5M14.5 13.5L17.5 11.5",
        ),
    ),
    11 to Honor(
        R.string.medal_staff, Color(0xFF34D399), false,
        Icons.drawn(
            "staff",
            "M12 2.5 20 5.5V11.5Q20 18 12 21.5Q4 18 4 11.5V5.5ZM8.5 11.8 11 14.3 15.5 9.3",
        ),
    ),
    1 to Honor(
        R.string.medal_first_50, Color(0xFFF5A623), true,
        Icons.drawn(
            "primeiros-50",
            "M2.5 5.7Q2.7 3.9 3.5 2L8.6 5Q12 4 15.4 5L20.5 2Q21.3 3.9 21.5 5.7",
            "M10 8.5H4L3.6 12H7.3C11.4 12 11.1 16.5 7 16.5Q4.8 16.5 3.6 16M16.9 8.5C19.4 8.5 20.4 9.8 20.4 12.5S19.4 16.5 16.9 16.5 13.4 15.2 13.4 12.5 14.4 8.5 16.9 8.5Z",
            "M4.4 19.2Q8 21.1 12 22Q16 21.1 19.6 19.2",
        ),
    ),
    9 to Honor(
        R.string.medal_first_100, Color(0xFF6BCEFF), true,
        Icons.drawn(
            "primeiros-100",
            "M2.5 5.7Q2.7 3.9 3.5 2L8.6 5Q12 4 15.4 5L20.5 2Q21.3 3.9 21.5 5.7",
            "M3 10.6 5.8 8.5V16.5M11.6 8.5Q14 8.5 14 11.2V13.8Q14 16.5 11.6 16.5T9.2 13.8V11.2Q9.2 8.5 11.6 8.5ZM19.5 8.5Q21.9 8.5 21.9 11.2V13.8Q21.9 16.5 19.5 16.5T17.1 13.8V11.2Q17.1 8.5 19.5 8.5Z",
            "M4.4 19.2Q8 21.1 12 22Q16 21.1 19.6 19.2",
        ),
    ),
    10 to Honor(
        R.string.medal_first_500, Color(0xFFC496FF), true,
        Icons.drawn(
            "primeiros-500",
            "M2.5 5.7Q2.7 3.9 3.5 2L8.6 5Q12 4 15.4 5L20.5 2Q21.3 3.9 21.5 5.7",
            "M6.4 8.5H2.4L2 12H4.4C7.8 12 7.45 16.5 4.15 16.5Q2.8 16.5 2 16.1M12 8.5Q14.3 8.5 14.3 11.2V13.8Q14.3 16.5 12 16.5T9.7 13.8V11.2Q9.7 8.5 12 8.5ZM19.7 8.5Q22 8.5 22 11.2V13.8Q22 16.5 19.7 16.5T17.4 13.8V11.2Q17.4 8.5 19.7 8.5Z",
            "M4.4 19.2Q8 21.1 12 22Q16 21.1 19.6 19.2",
        ),
    ),
    2 to Honor(
        R.string.medal_beta, Color(0xFFA78BFA), false,
        Icons.drawn(
            "beta-tester",
            "M8 2h8M9 2v7L3 19C2.2 20.4 3.2 22 4.8 22h14.4c1.6 0 2.6-1.6 1.8-3L15 9V2M6 14Q9 12.5 12 14T18 14",
        ),
    ),
    3 to Honor(
        R.string.medal_bugs, Color(0xFFA3E635), false,
        Icons.drawn(
            "cacador-de-bugs",
            "M6 11a6 6 0 0 1 12 0v4a6 6 0 0 1-12 0zM6 10h12M12 15v6M9 6 6 3m9 3 3-3M6 10 3 8M6 14H2m5 4-4 2m15-10 3-2m-3 6h4m-5 4 4 2",
        ),
    ),
    4 to Honor(
        R.string.medal_ideas, Color(0xFFFACC15), false,
        Icons.drawn(
            "idealizador",
            "M9 18c0-3-4-4.5-4-9a7 7 0 0 1 14 0c0 4.5-4 6-4 9zM10 22h4M12 18v-6L9.5 9.5M12 12l2.5-2.5",
        ),
    ),
    5 to Honor(
        R.string.medal_shinobi, Color(0xFF22D3EE), false,
        Icons.drawn(
            "shinobi",
            "M12 2 17 7H14Q16.5 10 22 12L17 17V14Q14 16.5 12 22L7 17H10Q7.5 14 2 12L7 7V10Q10 7.5 12 2Z",
            "M10.35 12a1.65 1.65 0 1 0 3.3 0a1.65 1.65 0 1 0 -3.3 0z",
        ),
    ),
    8 to Honor(
        R.string.medal_kunoichi, Color(0xFFFF69AE), false,
        Icons.drawn(
            "kunoichi",
            "M12 2Q16.8 3.4  15.25 7.65Q18.25 9  21.51 8.91Q21.66 13.91  17.14 13.75Q16.78 17.02  17.88 20.09Q13.17 21.78  11.93 17.43Q8.71 18.1  6.12 20.09Q3.06 16.14  6.81 13.61Q5.18 10.75  2.49 8.91Q5.3 4.78  8.87 7.56Q11.08 5.13  12 2Z",
            "M10.4 12a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0z",
        ),
    ),
    6 to Honor(
        R.string.medal_youtuber, Color(0xFFFF565F), false,
        Icons.drawn(
            "youtuber",
            "M2 11Q2 6.5 3.6 2.6L8.6 6Q12 5.5 15.4 6L20.4 2.6Q22 6.5 22 11V15Q22 20 17 20H7Q2 20 2 15Z",
            "M9.5 9.25 16 13 9.5 16.75Z",
        ),
    ),
    7 to Honor(
        R.string.medal_streamer, Color(0xFFAC82FF), false,
        Icons.drawn(
            "streamer",
            "M2 11Q2 6.5 3.6 2.6L8.5 6Q12 5.5 15.5 6L20.4 2.6Q22 6.5 22 11V15Q22 18.5 18.5 18.5H13L8 22V18.5H5.5Q2 18.5 2 15Z",
            "M9.5 10V14.5M14.5 10V14.5",
        ),
    ),
)

/** As insígnias: só os desenhos, juntos. Um toque mostra um maior, com o nome. As de versões mais novas ficam de fora. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Medals(all: List<Medal>) {
    val known = all.mapNotNull { medal -> BADGES[medal.kind]?.let { it to medal.number } }
    if (known.isEmpty()) return
    val shape = RoundedCornerShape(8.dp)
    FlowRow(Modifier.background(Dark.surface, shape).border(BorderStroke(1.dp, Dark.edge), shape).padding(horizontal = 5.dp)) {
        for ((badge, number) in known) {
            val name = stringResource(badge.name)
            val whole = if (badge.isNumbered) stringResource(R.string.medal_numbered, name, number) else name
            val isNear = remember { MutableTransitionState(false) }
            Box(
                Modifier.size(38.dp, 40.dp).clickable(
                    remember { MutableInteractionSource() }, indication = null, role = Role.Button,
                ) { isNear.targetState = true },
                Alignment.Center,
            ) {
                Icon(badge.art, whole, Modifier.size(22.dp), badge.color)
                Balloon(isNear) {
                    Icon(badge.art, null, Modifier.size(40.dp), badge.color)
                    Words(whole, size = 14, weight = FontWeight.SemiBold, lines = 1)
                }
            }
        }
    }
}

/** O alto da aba Você. */
@Composable
fun MyFace(me: Me, onEdit: () -> Unit) = Column(Modifier, Arrangement.spacedBy(12.dp)) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Box {
            // É a minha: aqui ela se mexe sempre, mesmo a que só se mexe enquanto falo.
            Moving(me.motion, true, 64.dp) { Portrait(me.name, 0, 64.dp, me.face) }
            MoodMark(me.mood, false, Modifier.align(Alignment.BottomEnd))
        }
        Column(Modifier.weight(1f)) {
            Words(me.name, weight = FontWeight.Bold, size = 19, lines = 1)
            if (me.phrase.isNotEmpty()) Words(me.phrase, color = Dark.secondary, size = 14, lines = 2)
            Words(me.id, color = Dark.muted, size = 13, lines = 1)
        }
        Mark(Icons.edit, stringResource(R.string.edit_profile), onPress = onEdit)
    }
    Medals(me.medals)
}

/** Como apareço para os outros. O que muda aqui muda em todos os dispositivos da conta. */
@Composable
fun ProfilePage(
    me: Me,
    trouble: String?,
    onSave: (name: String, phrase: String) -> Unit,
    onMood: (String) -> Unit,
    onPhoto: (path: String) -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current.applicationContext
    val scope = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf(me.name) }
    var phrase by rememberSaveable { mutableStateOf(me.phrase) }
    var cuts by remember { mutableStateOf<Bitmap?>(null) }
    var isWrong by remember { mutableStateOf(false) }
    val pick = rememberLauncherForActivityResult(remember { ActivityResultContracts.PickVisualMedia() }) { uri ->
        if (uri != null) scope.launch {
            val found = withContext(Dispatchers.IO) {
                runCatching {
                    val copy = Outbox.copy(context, uri, 0)
                    try {
                        Pictures.open(File(copy.path), 2048)
                    } finally {
                        Outbox.drop(copy)
                    }
                }.getOrNull()
            }
            isWrong = found == null
            cuts = found
        }
    }
    BackHandler(onBack = onBack)
    Stage(Scene(if (cuts == null) "perfil" else "recorte", if (cuts == null) 0 else 1, cuts), Modifier.fillMaxSize()) { scene ->
        val whole = scene.now
        if (whole != null) {
            Cutting(whole, onClose = { cuts = null }) { near, at ->
                cuts = null
                scope.launch {
                    val made = withContext(Dispatchers.IO) { runCatching { Cut.make(context, whole, near, at) }.getOrNull() }
                    isWrong = made == null
                    if (made != null) onPhoto(made.path)
                }
            }
            return@Stage
        }
        Column(Modifier.fillMaxSize()) {
            Top(stringResource(R.string.edit_profile), onBack)
            Column(
                Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(18.dp),
                Arrangement.spacedBy(12.dp),
            ) {
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    Moving(me.motion, true, 96.dp) { Portrait(me.name, 0, 96.dp, me.face) }
                    Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
                        Press(stringResource(R.string.change_photo), Modifier.fillMaxWidth(), Icons.picture) {
                            Outbox.isPicking = true
                            pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                        }
                        if (me.face != null) {
                            Press(stringResource(R.string.remove_photo), Modifier.fillMaxWidth(), Icons.trash) { onPhoto("") }
                        }
                    }
                }
                val wrong = if (isWrong) stringResource(R.string.no_photo) else trouble
                if (wrong != null) Words(wrong, color = Dark.danger, size = 14)
                Field(stringResource(R.string.name), name) { name = it.take(32) }
                Field(stringResource(R.string.phrase), phrase) { phrase = it.take(MOST_PHRASE) }
                val hasNews = name.trim() != me.name || phrase.trim() != me.phrase
                Row(Modifier.fillMaxWidth(), Arrangement.End) {
                    Press(stringResource(R.string.save), icon = Icons.check, kind = Kind.Main, enabled = hasNews && name.isNotBlank()) {
                        onSave(name.trim(), phrase.trim())
                    }
                }
                Words(stringResource(R.string.mood), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
                val shape = RoundedCornerShape(14.dp)
                Column(Modifier.fillMaxWidth().clip(shape).background(Dark.surface).border(BorderStroke(2.dp, Dark.edge), shape)) {
                    MOODS.forEachIndexed { at, (mood, label) ->
                        if (at > 0) Line()
                        Row(
                            Modifier.fillMaxWidth().clickable(role = Role.RadioButton) { onMood(mood) }
                                .padding(horizontal = 14.dp, vertical = 13.dp),
                            Arrangement.spacedBy(12.dp),
                            Alignment.CenterVertically,
                        ) {
                            MoodMark(mood, false)
                            Words(stringResource(label), Modifier.weight(1f), weight = FontWeight.SemiBold, lines = 1)
                            if (mood == me.mood) Icon(Icons.check, stringResource(R.string.chosen), Modifier.size(19.dp), Dark.accent)
                        }
                    }
                }
            }
        }
    }
}

/** O mesmo limite do computador. */
private const val MOST_PHRASE = 60

/** Que parte da imagem vira a foto: arrasta-se, e dois dedos a aproximam. */
@Composable
private fun Cutting(whole: Bitmap, onClose: () -> Unit, onDone: (near: Float, at: Offset) -> Unit) {
    var near by remember { mutableFloatStateOf(1f) }
    // Quanto andou, contado em lados do quadrado.
    var at by remember { mutableStateOf(Offset.Zero) }
    var side by remember { mutableIntStateOf(1) }
    val (wide, tall) = Cut.shape(whole)
    BackHandler(onBack = onClose)
    Column(Modifier.fillMaxSize().background(Dark.background)) {
        Top(stringResource(R.string.change_photo), onClose)
        Box(Modifier.weight(1f).fillMaxWidth().padding(18.dp), Alignment.Center) {
            val shape = RoundedCornerShape(24.dp)
            Box(
                Modifier.fillMaxWidth().aspectRatio(1f, matchHeightConstraintsFirst = false).clip(shape).background(Color.Black)
                    .onSizeChanged { side = maxOf(1, it.width) }
                    .pointerInput(whole) {
                        detectTransformGestures { _, move, zoom, _ ->
                            near = (near * zoom).coerceIn(1f, 6f)
                            val (x, y) = (wide * near - 1) / 2 to (tall * near - 1) / 2
                            at = Offset((at.x + move.x / side).coerceIn(-x, x), (at.y + move.y / side).coerceIn(-y, y))
                        }
                    },
            ) {
                val picture = remember(whole) { whole.asImageBitmap() }
                Image(
                    picture,
                    stringResource(R.string.photo),
                    Modifier.fillMaxSize().graphicsLayer {
                        scaleX = near * wide
                        scaleY = near * tall
                        translationX = at.x * side
                        translationY = at.y * side
                    },
                    contentScale = ContentScale.FillBounds,
                )
            }
        }
        Row(Modifier.fillMaxWidth().padding(18.dp), Arrangement.spacedBy(10.dp)) {
            Press(stringResource(R.string.cancel), Modifier.weight(1f), onPress = onClose)
            Press(stringResource(R.string.save), Modifier.weight(1f), Icons.check, Kind.Main) { onDone(near, at) }
        }
    }
}

private object Cut {
    /** Uma foto vai inteira em uma mensagem: é o limite de todos os programas. */
    private const val MOST = 24 * 1024
    private val sides = listOf(224, 160, 128)

    /** Largura e altura, com o lado menor valendo um. */
    fun shape(whole: Bitmap): Pair<Float, Float> {
        val less = minOf(whole.width, whole.height).toFloat()
        return whole.width / less to whole.height / less
    }

    /** O recorte, em JPEG. Uma imagem cheia de detalhes só cabe menor. */
    fun make(context: Context, whole: Bitmap, near: Float, at: Offset): File {
        val less = minOf(whole.width, whole.height)
        val side = less / near
        val left = (whole.width / 2f - at.x * less / near - side / 2).coerceIn(0f, whole.width - side)
        val top = (whole.height / 2f - at.y * less / near - side / 2).coerceIn(0f, whole.height - side)
        val square = maxOf(1, side.toInt())
        val part = Rect(left.toInt(), top.toInt(), left.toInt() + square, top.toInt() + square)
        for (most in sides) {
            val small = shrunk(whole, part, most)
            for (quality in listOf(90, 82, 74)) {
                val out = ByteArrayOutputStream()
                small.compress(Bitmap.CompressFormat.JPEG, quality, out)
                if (out.size() <= MOST) return File(context.noBackupFilesDir, "foto.jpg").apply { writeBytes(out.toByteArray()) }
            }
        }
        error("não coube")
    }

    /** Aos poucos, pela metade: de uma vez só, uma foto grande fica serrilhada. */
    private fun shrunk(whole: Bitmap, part: Rect, side: Int): Bitmap {
        var now = Bitmap.createBitmap(whole, part.left, part.top, part.width(), part.height())
        while (now.width > side * 2) now = Bitmap.createScaledBitmap(now, now.width / 2, now.width / 2, true)
        val made = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(made)
        // Um PNG pode ter partes vazias, e um JPEG não sabe disso.
        canvas.drawColor(android.graphics.Color.rgb(24, 24, 27))
        canvas.drawBitmap(now, null, RectF(0f, 0f, side.toFloat(), side.toFloat()), Paint(Paint.FILTER_BITMAP_FLAG))
        return made
    }
}
