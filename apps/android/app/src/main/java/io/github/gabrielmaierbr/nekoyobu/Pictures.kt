package io.github.gabrielmaierbr.nekoyobu

import android.app.ActivityManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** As imagens que o Rust salvou, pelo resumo de cada uma ou, com barras, pelo caminho. */
object Pictures {
    /** Nada na tela precisa de mais que isto. */
    private const val SIDE = 1080

    /** Um celular com pouca memória ou poucos núcleos: menos imagens à mão e menos pressa. */
    var isSmall = false
        private set

    fun measure(context: Context) {
        val memory = ActivityManager.MemoryInfo()
        val system = context.getSystemService(ActivityManager::class.java)
        system.getMemoryInfo(memory)
        isSmall = system.isLowRamDevice || memory.totalMem < 3L shl 30 || Runtime.getRuntime().availableProcessors() < 4
        if (isSmall) ready.resize(10 shl 20)
    }

    private val ready = object : LruCache<String, Bitmap>(24 shl 20) {
        override fun sizeOf(key: String, value: Bitmap) = value.byteCount
    }

    fun kept(hash: String): Bitmap? = ready.get(hash)

    /** Lê do armazenamento: não chamar da tela. */
    fun read(context: Context, hash: String): Bitmap? = kept(hash) ?: runCatching {
        open(if ('/' in hash) File(hash) else File(context.noBackupFilesDir, "Data/Cache/$hash"), if (isSmall) SIDE else SIDE * 2)
    }.getOrNull()?.also { ready.put(hash, it) }

    /** Já de pé: as fotos de uma câmera dizem no arquivo para que lado são. `most`: o maior lado, por alto. */
    fun open(file: File, most: Int): Bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(file)) { decoder, about, _ ->
        var less = 1
        while (maxOf(about.size.width, about.size.height) / less > most) less *= 2
        decoder.setTargetSampleSize(less)
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
    }
}

/** A imagem, assim que estiver pronta. */
@Composable
fun picture(hash: String?): ImageBitmap? {
    val context = LocalContext.current.applicationContext
    val found = produceState(hash?.let(Pictures::kept)?.asImageBitmap(), hash) {
        value = hash?.let { withContext(Dispatchers.IO) { Pictures.read(context, it) } }?.asImageBitmap()
    }
    return found.value
}

/** Uma imagem tão desfocada que não se lê nada nela. Encolhida e esticada: o desfoque do Android só existe desde o 12. */
@Composable
fun veiled(path: String?): ImageBitmap? {
    val found = produceState<ImageBitmap?>(null, path) {
        value = path?.let {
            withContext(Dispatchers.IO) {
                runCatching {
                    val whole = Pictures.open(File(it), 256)
                    val high = maxOf(1, 20 * whole.height / maxOf(1, whole.width))
                    val small = Bitmap.createScaledBitmap(whole, 20, high, true)
                    Bitmap.createScaledBitmap(small, 320, 320 * high / 20, true)
                }.getOrNull()
            }
        }?.asImageBitmap()
    }
    return found.value
}

/** A foto de alguém ou, sem ela, as letras do nome. */
@Composable
fun Portrait(name: String, index: Int, size: Dp, face: String?) {
    val photo = picture(face)
    if (photo == null) {
        Avatar(name, index, size)
    } else {
        Image(photo, null, Modifier.size(size).clip(RoundedCornerShape(11.dp)), contentScale = ContentScale.Crop)
    }
}

/** Uma imagem larga atrás de um nome, escurecida para ele ser lido. */
@Composable
fun Behind(banner: String?, modifier: Modifier) {
    val picture = picture(banner) ?: return
    Box(modifier) {
        Image(picture, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
        Box(Modifier.matchParentSize().background(Dark.background.copy(alpha = .55f)))
    }
}

/** Como alguém está: um quadradinho ou, só pelo celular, um celular da mesma cor. */
@Composable
fun MoodMark(mood: String?, onPhone: Boolean, modifier: Modifier = Modifier) {
    val color = moodColor(mood)
    val edge = modifier.background(Dark.surface, RoundedCornerShape(5.dp)).padding(2.dp)
    if (!onPhone || mood == null) {
        Box(edge.size(10.dp).background(color, RoundedCornerShape(3.dp)))
        return
    }
    Box(edge.width(10.dp).height(15.dp).background(color, RoundedCornerShape(3.dp))) {
        Box(
            Modifier.align(Alignment.TopCenter).padding(horizontal = 2.dp).padding(top = 2.dp)
                .fillMaxWidth().height(8.dp).background(Dark.surface, RoundedCornerShape(1.dp)),
        )
    }
}
