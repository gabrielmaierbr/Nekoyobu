package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.provider.Settings
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.io.File
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** Uma foto animada. `ends`: quando cada quadro acaba. `isQuiet`: só se mexe enquanto a pessoa fala. */
class Film(val frames: List<ImageBitmap>, val ends: List<Long>, val isQuiet: Boolean)

/** O arquivo é do programa: oito letras, quantos quadros e, de cada um, a duração, o tamanho e o JPEG. */
object Films {
    private const val MARK = "BANDOGIF"
    private const val QUIET = "NEKOFALA"
    private const val MOST = 48
    private const val SIDE = 256
    private val ready = LruCache<String, Film>(8)

    fun kept(hash: String): Film? = ready.get(hash)

    /** Vem de outra pessoa, e pode ser qualquer coisa: na dúvida, fica a parada. Não chamar da tela. */
    fun read(context: Context, hash: String): Film? = kept(hash) ?: runCatching {
        val file = ByteBuffer.wrap(File(context.noBackupFilesDir, "Data/Cache/$hash").readBytes())
        val mark = ByteArray(8).also(file::get).decodeToString()
        require(mark == MARK || mark == QUIET)
        val count = file.get().toInt() and 0xff
        require(count in 2..MOST)
        val options = BitmapFactory.Options().apply { inPreferredConfig = Bitmap.Config.RGB_565 }
        var end = 0L
        val ends = mutableListOf<Long>()
        val frames = List(count) {
            end += (file.short.toLong() and 0xffff).coerceAtLeast(20)
            ends += end
            val picture = ByteArray(file.short.toInt() and 0xffff).also(file::get)
            val about = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(picture, 0, picture.size, about)
            require(about.outWidth in 1..SIDE && about.outHeight in 1..SIDE)
            BitmapFactory.decodeByteArray(picture, 0, picture.size, options).asImageBitmap()
        }
        Film(frames, ends, mark == QUIET)
    }.getOrNull()?.also { ready.put(hash, it) }
}

/** A animada por cima do lugar da parada, enquanto for hora de ela se mexer. */
@Composable
fun Moving(motion: String?, isSpeaking: Boolean, size: Dp, still: @Composable () -> Unit) {
    val context = LocalContext.current.applicationContext
    val film by produceState(motion?.let(Films::kept), motion) {
        value = motion?.let { withContext(Dispatchers.IO) { Films.read(context, it) } }
    }
    // Quem pediu ao Android menos animação vê a parada.
    val isCalm = remember {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }
    var isHeard by remember { mutableStateOf(false) }
    LaunchedEffect(isSpeaking) {
        // Uma pausa entre duas palavras não a para.
        if (!isSpeaking) delay(900)
        isHeard = isSpeaking
    }
    val shown = film?.takeIf { !isCalm && (!it.isQuiet || isHeard) }
    if (shown == null) return still()
    var at by remember(shown) { mutableIntStateOf(0) }
    LaunchedEffect(shown) {
        while (true) {
            // Dorme até a hora do próximo quadro. Com a tela apagada não há quadros, e ela para aqui.
            delay(shown.ends[at] - if (at == 0) 0 else shown.ends[at - 1])
            withFrameMillis { at = (at + 1) % shown.frames.size }
        }
    }
    Image(shown.frames[at], null, Modifier.size(size).clip(RoundedCornerShape(11.dp)), contentScale = ContentScale.Crop)
}
