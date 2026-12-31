package io.github.gabrielmaierbr.nekoyobu

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/** O megafone, no alto da conversa e da chamada. A cor cheia é para não passar despercebido. */
@Composable
fun Band(shout: Shout, onClose: () -> Unit) = Row(
    Modifier
        .padding(horizontal = 12.dp, vertical = 8.dp)
        .fillMaxWidth()
        .background(Dark.accent, RoundedCornerShape(12.dp))
        .padding(start = 14.dp),
    Arrangement.spacedBy(11.dp),
    Alignment.CenterVertically,
) {
    Icon(Icons.megaphone, null, Modifier.size(22.dp), Dark.background)
    Column(Modifier.weight(1f).padding(vertical = 10.dp)) {
        Words(shout.text, weight = FontWeight.Bold, color = Dark.background)
        Words(shout.by, size = 12, color = Dark.background, weight = FontWeight.SemiBold, lines = 1)
    }
    Mark(Icons.close, stringResource(R.string.dismiss), Dark.background, onClose)
}

/** Uma linha de uma folha de escolhas. */
@Composable
fun Choice(icon: ImageVector, label: String, color: Color = Dark.text, onPress: () -> Unit) = Row(
    Modifier.fillMaxWidth().height(52.dp).clip(RoundedCornerShape(10.dp))
        .clickable(role = Role.Button, onClick = onPress).padding(horizontal = 8.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically,
) {
    Icon(icon, null, Modifier.size(20.dp), if (color == Dark.text) Dark.secondary else color)
    Words(label, weight = FontWeight.SemiBold, color = color, lines = 1)
}

/** Pergunta antes do que não tem volta. */
@Composable
fun Sure(title: String, text: String?, go: String, onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
    onDismissRequest = onNo,
    containerColor = Dark.surface,
    shape = RoundedCornerShape(16.dp),
    title = { Words(title, size = 19, weight = FontWeight.Bold) },
    text = text?.let { { Words(it, color = Dark.secondary) } },
    dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
    confirmButton = { Press(go, kind = Kind.Danger, onPress = onYes) },
)

@Composable
fun Blocking(name: String, onNo: () -> Unit, onYes: () -> Unit) = Sure(
    stringResource(R.string.block_title, name),
    stringResource(R.string.block_text),
    stringResource(R.string.block),
    onNo,
    onYes,
)

/** O que dá para fazer com uma mensagem. */
@Composable
fun Choices(
    message: Message,
    onClose: () -> Unit,
    onReply: () -> Unit,
    onEdit: () -> Unit,
    onErase: () -> Unit,
    onBlock: () -> Unit,
) = Sheet(onClose) {
    val context = LocalContext.current
    Column(Modifier.fillMaxWidth()) {
        if (message.canAnswer) Choice(Icons.reply, stringResource(R.string.reply), onPress = onReply)
        if (message.draft != null) Choice(Icons.edit, stringResource(R.string.edit), onPress = onEdit)
        if (message.text.isNotEmpty()) {
            Choice(Icons.copy, stringResource(R.string.copy)) {
                copy(context, message.text)
                onClose()
            }
        }
        if (!message.isMine) Choice(Icons.block, stringResource(R.string.block), Dark.danger, onBlock)
        if (message.canErase) Choice(Icons.trash, stringResource(R.string.erase), Dark.danger, onErase)
    }
}

private fun copy(context: Context, text: String) {
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Nekoyobu", text))
    // Do 13 em diante, o próprio Android mostra que copiou.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) Toast.makeText(context, R.string.copied, Toast.LENGTH_SHORT).show()
}

/** O começo da mensagem a que outra responde. */
@Composable
fun Quoted(quote: Quote) = Row(Modifier.padding(bottom = 1.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
    Box(Modifier.width(3.dp).height(18.dp).background(Dark.strongEdge, RoundedCornerShape(2.dp)))
    Words(quote.name, size = 13, color = Dark.secondary, weight = FontWeight.SemiBold, lines = 1)
    Words(quote.text, Modifier.weight(1f, fill = false), size = 13, color = Dark.muted, lines = 1)
}

/** Por cima de onde se escreve: a quem respondo, ou que estou mudando uma mensagem. */
@Composable
fun Above(icon: ImageVector, words: String, onClose: () -> Unit) = Row(
    Modifier.fillMaxWidth().background(Dark.subtle).padding(start = 14.dp, end = 4.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    Icon(icon, null, Modifier.size(17.dp), Dark.accent)
    Words(words, Modifier.weight(1f), size = 14, color = Dark.secondary, lines = 1)
    Mark(Icons.close, stringResource(R.string.cancel), Dark.muted, onClose)
}

/** Um volume, de 0 a `most`. Vale ao soltar. */
@Composable
fun Loudness(label: String, now: Int, most: Int, onChange: (Int) -> Unit) = Column(Modifier.fillMaxWidth()) {
    var at by remember { mutableFloatStateOf(now.toFloat()) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Words(label, Modifier.weight(1f), size = 14, color = Dark.secondary, lines = 1)
        Words("${at.roundToInt()}%", size = 14, weight = FontWeight.SemiBold)
    }
    Slider(
        at,
        { at = it },
        Modifier.fillMaxWidth().semantics { contentDescription = label },
        valueRange = 0f..most.toFloat(),
        onValueChangeFinished = { onChange(at.roundToInt()) },
        colors = SliderDefaults.colors(Dark.accent, Dark.accent, inactiveTrackColor = Dark.strongEdge),
    )
}

/** Com que qualidade recebo uma tela, só para mim. Só aparece o que é menos do que ela tem. Zero: como vier. */
@Composable
fun Quality(face: Face, taste: Pair<Int, Int>, onPick: (Int, Int) -> Unit) {
    val lines = face.screen?.height ?: return
    val rate = face.screenFps ?: return
    val heights = listOf(1080, 720, 480).filter { it < lines }
    val rates = listOf(60, 30).filter { it < rate }
    if (heights.isEmpty() && rates.isEmpty()) return
    val (height, fps) = taste
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        Words(stringResource(R.string.quality), size = 14, color = Dark.secondary)
        if (heights.isNotEmpty()) {
            val now = if (height in heights) height else 0
            Picks(listOf(0 to "${lines}p") + heights.map { it to "${it}p" }, now) { onPick(it, fps) }
        }
        if (rates.isNotEmpty()) {
            val now = if (fps in rates) fps else 0
            Picks(listOf(0 to "$rate FPS") + rates.map { it to "$it FPS" }, now) { onPick(height, it) }
        }
    }
}

@Composable
private fun Picks(all: List<Pair<Int, String>>, now: Int, onPick: (Int) -> Unit) =
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
        for ((value, label) in all) {
            Press(label, Modifier.weight(1f), kind = if (value == now) Kind.Main else Kind.Plain) { onPick(value) }
        }
    }

/** Alguém da chamada: o volume, só para mim, e bloquear. */
@Composable
fun PersonSheet(
    face: Face,
    index: Int,
    canChange: Boolean,
    taste: Pair<Int, Int>,
    onTaste: (Int, Int) -> Unit,
    onClose: () -> Unit,
    onVolume: (Int) -> Unit,
    onWatch: () -> Unit,
    onSee: () -> Unit,
    onBlock: () -> Unit,
) = Sheet(onClose) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        Row(Modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Portrait(face.name, index, 46.dp, face.face)
            Words(face.name, size = 18, weight = FontWeight.Bold, lines = 1)
        }
        if (canChange) Loudness(stringResource(R.string.volume), face.volume, 200, onVolume)
        if (face.screen != null) {
            Choice(Icons.screen, stringResource(if (face.isWatched) R.string.stop_watching else R.string.watch), onPress = onWatch)
            Quality(face, taste, onTaste)
        }
        if (face.camera != null) {
            Choice(Icons.camera, stringResource(if (face.isSeen) R.string.hide_camera else R.string.see_camera), onPress = onSee)
        }
        if (canChange && face.key != null) Choice(Icons.block, stringResource(R.string.block), Dark.danger, onBlock)
    }
}

/** O que toca na chamada. Tocar nela abre o volume. */
@Composable
fun TuneBar(tune: Tune, onPress: () -> Unit) = Row(
    Modifier.fillMaxWidth().background(Dark.surface).clickable(role = Role.Button, onClick = onPress)
        .padding(horizontal = 14.dp, vertical = 9.dp),
    Arrangement.spacedBy(11.dp),
    Alignment.CenterVertically,
) {
    Portrait(tune.by, 1, 34.dp, tune.face)
    Column(Modifier.weight(1f)) {
        Words(tune.title, size = 14, weight = FontWeight.SemiBold, lines = 1)
        Words(tune.by, size = 12, color = Dark.muted, lines = 1)
    }
    Icon(Icons.note, stringResource(R.string.music_volume), Modifier.size(18.dp), if (tune.volume == 0) Dark.muted else Dark.success)
}

@Composable
fun TuneSheet(tune: Tune, onClose: () -> Unit, onVolume: (Int) -> Unit) = Sheet(onClose) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        Words(tune.title, size = 18, weight = FontWeight.Bold, lines = 2)
        Loudness(stringResource(R.string.music_volume), tune.volume, 100, onVolume)
    }
}

/** Os sons do grupo: cada um toca para todos do canal. */
@Composable
fun Sounds(sounds: List<Jingle>, onClose: () -> Unit, onPlay: (Jingle) -> Unit) = Sheet(onClose) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
        Words(stringResource(R.string.sounds), size = 18, weight = FontWeight.Bold)
        for (pair in sounds.chunked(2)) {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                for (sound in pair) Press(sound.name, Modifier.weight(1f)) { onPlay(sound) }
                if (pair.size == 1) Box(Modifier.weight(1f))
            }
        }
    }
}
