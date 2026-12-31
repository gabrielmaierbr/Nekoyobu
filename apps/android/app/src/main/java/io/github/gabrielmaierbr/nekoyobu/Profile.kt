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
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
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

/** Uma insígnia: o nome e a cor, como em `ui/medal.rs` no computador. */
private class Honor(val name: Int, val color: Color, val isNumbered: Boolean = false)

private val BADGES = mapOf(
    0 to Honor(R.string.medal_creator, Dark.accent),
    1 to Honor(R.string.medal_first_50, Color(0xFFF5A623), true),
    9 to Honor(R.string.medal_first_100, Color(0xFF6BCEFF), true),
    10 to Honor(R.string.medal_first_500, Color(0xFFC496FF), true),
    2 to Honor(R.string.medal_beta, Color(0xFFA78BFA)),
    3 to Honor(R.string.medal_bugs, Color(0xFFA3E635)),
    4 to Honor(R.string.medal_ideas, Color(0xFFFACC15)),
    5 to Honor(R.string.medal_shinobi, Color(0xFF22D3EE)),
    8 to Honor(R.string.medal_kunoichi, Color(0xFFFF69AE)),
    6 to Honor(R.string.medal_youtuber, Color(0xFFFF565F)),
    7 to Honor(R.string.medal_streamer, Color(0xFFAC82FF)),
)

/** As insígnias por extenso. As que só existem em versões mais novas ficam de fora. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Medals(all: List<Medal>) {
    val known = all.mapNotNull { medal -> BADGES[medal.kind]?.let { it to medal.number } }
    if (known.isEmpty()) return
    FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), Arrangement.spacedBy(6.dp)) {
        for ((badge, number) in known) {
            val name = stringResource(badge.name)
            val shape = RoundedCornerShape(8.dp)
            Words(
                if (badge.isNumbered) stringResource(R.string.medal_numbered, name, number) else name,
                Modifier.background(badge.color.copy(alpha = .12f), shape)
                    .border(BorderStroke(1.dp, badge.color.copy(alpha = .5f)), shape)
                    .padding(horizontal = 9.dp, vertical = 5.dp),
                color = badge.color,
                size = 13,
                weight = FontWeight.SemiBold,
                lines = 1,
            )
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
