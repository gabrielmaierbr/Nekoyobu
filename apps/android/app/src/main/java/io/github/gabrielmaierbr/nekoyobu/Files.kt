package io.github.gabrielmaierbr.nekoyobu

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.ExifInterface
import android.net.Uri
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.text.format.Formatter
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Como no computador: em uma mensagem não cabem mais que estes. */
private const val MOST = 10

/** Um arquivo escolhido, já copiado para dentro do app. `small`: a versão leve de uma imagem. */
data class Picked(val path: String, val name: String, val size: Long, val small: String?, val isPicture: Boolean)

/** As cópias do que vai ser mandado. O Android só empresta o original por um instante. */
object Outbox {
    private const val DAY = 24 * 3600 * 1000L
    private const val SMALL = 200 * 1024
    private const val SIDE = 840
    private val pictures = setOf("png", "jpg", "jpeg", "webp", "gif", "bmp")

    /** Escolhendo um arquivo: a conversa volta já, e avisos dela cobririam a escolha. */
    var isPicking = false

    private fun folder(context: Context) = File(context.noBackupFilesDir, "Outbox")

    /** O que ficou de outros dias. */
    fun clean(context: Context) {
        val now = System.currentTimeMillis()
        folder(context).listFiles()?.filter { now - it.lastModified() > DAY }?.forEach { it.deleteRecursively() }
    }

    fun drop(file: Picked) {
        File(file.path).parentFile?.deleteRecursively()
    }

    /** Grande demais é um; os outros erros, o outro. */
    class TooBig : Exception()

    /** Não chamar da tela. `most`: o maior que cabe, ou zero. */
    fun copy(context: Context, uri: Uri, most: Long): Picked {
        val place = File(folder(context), UUID.randomUUID().toString()).apply { mkdirs() }
        try {
            return bring(context, uri, most, place)
        } catch (wrong: Exception) {
            place.deleteRecursively()
            throw wrong
        }
    }

    private fun bring(context: Context, uri: Uri, most: Long, place: File): Picked {
        val resolver = context.contentResolver
        var name = ""
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
            if (it.moveToFirst()) {
                name = it.getString(0).orEmpty()
                if (most > 0 && !it.isNull(1) && it.getLong(1) > most) throw TooBig()
            }
        }
        val type = resolver.getType(uri).orEmpty()
        name = name.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().trim('.').takeLast(120)
        if (name.isEmpty()) {
            val end = MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
            name = if (end == null) "arquivo" else "arquivo.$end"
        }
        var file = File(place, name)
        resolver.openInputStream(uri)!!.use { from -> file.outputStream().use(from::copyTo) }
        // Nem todo aparelho abre este tipo de foto: vai em um que todos abrem.
        if (file.extension.lowercase() in setOf("heic", "heif") || type in setOf("image/heic", "image/heif")) {
            val whole = Pictures.open(file, 4096)
            file.delete()
            file = File(place, "${file.nameWithoutExtension}.jpg")
            file.outputStream().use { whole.compress(Bitmap.CompressFormat.JPEG, 92, it) }
        }
        val isPicture = file.extension.lowercase() in pictures
        if (isPicture) hidePlace(file)
        if (file.length() == 0L) error("vazio")
        if (most > 0 && file.length() > most) throw TooBig()
        val small = if (isPicture) small(file) else null
        return Picked(file.path, file.name, file.length(), small?.path, isPicture)
    }

    /** A câmera escreve na foto onde ela foi tirada. Quem a recebe não precisa saber. */
    private fun hidePlace(file: File) {
        if (file.extension.lowercase() !in setOf("jpg", "jpeg", "png", "webp")) return
        val about = runCatching { ExifInterface(file.path) }.getOrNull() ?: return
        val tags = listOf(
            ExifInterface.TAG_GPS_LATITUDE, ExifInterface.TAG_GPS_LATITUDE_REF,
            ExifInterface.TAG_GPS_LONGITUDE, ExifInterface.TAG_GPS_LONGITUDE_REF,
            ExifInterface.TAG_GPS_ALTITUDE, ExifInterface.TAG_GPS_ALTITUDE_REF,
            ExifInterface.TAG_GPS_TIMESTAMP, ExifInterface.TAG_GPS_DATESTAMP,
            ExifInterface.TAG_GPS_PROCESSING_METHOD, ExifInterface.TAG_GPS_AREA_INFORMATION,
            ExifInterface.TAG_GPS_DEST_LATITUDE, ExifInterface.TAG_GPS_DEST_LONGITUDE,
        )
        if (tags.none { about.getAttribute(it) != null }) return
        tags.forEach { about.setAttribute(it, null) }
        // Sem conseguir tirar, a foto não sai daqui com o lugar.
        about.saveAttributes()
    }

    /** O que aparece na conversa antes de alguém abrir a inteira. */
    private fun small(file: File): File? = runCatching {
        if (file.length() <= SMALL || file.extension.lowercase() == "gif") return null
        val whole = Pictures.open(file, SIDE * 2)
        if (whole.hasAlpha()) return null
        val part = minOf(1f, SIDE.toFloat() / maxOf(whole.width, whole.height))
        val less = Bitmap.createScaledBitmap(whole, maxOf(1, (whole.width * part).toInt()), maxOf(1, (whole.height * part).toInt()), true)
        for (quality in listOf(85, 70, 50, 30)) {
            val out = ByteArrayOutputStream()
            less.compress(Bitmap.CompressFormat.JPEG, quality, out)
            if (out.size() <= SMALL) return File(file.parentFile, "leve").apply { writeBytes(out.toByteArray()) }
        }
        null
    }.getOrNull()
}

/** O que a pessoa salvou no celular, com o app aberto. */
object Saved {
    private val places = mutableStateMapOf<String, Uri>()

    /** Os que ela pediu e ainda vêm. */
    val wanted = mutableStateListOf<String>()

    fun has(path: String?) = path != null && path in places

    private fun type(name: String) =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"

    /** Uma imagem vai para a galeria, e o resto para Downloads. */
    fun save(context: Context, file: Attachment) {
        val path = file.path ?: return
        val app = context.applicationContext
        thread {
            val done = runCatching { put(app, path, file) }.getOrNull()
            Handler(Looper.getMainLooper()).post {
                if (done != null) places[path] = done
                val words = when {
                    done == null -> R.string.not_saved
                    file.isPicture -> R.string.saved_picture
                    else -> R.string.saved_file
                }
                Toast.makeText(app, words, Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun put(context: Context, path: String, file: Attachment): Uri {
        val (all, folder) = if (file.isPicture) {
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_PICTURES
        } else {
            MediaStore.Downloads.EXTERNAL_CONTENT_URI to Environment.DIRECTORY_DOWNLOADS
        }
        val about = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
            put(MediaStore.MediaColumns.MIME_TYPE, type(file.name))
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Nekoyobu")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val place = resolver.insert(all, about)!!
        try {
            resolver.openOutputStream(place)!!.use { out -> File(path).inputStream().use { it.copyTo(out) } }
            resolver.update(place, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (wrong: Exception) {
            resolver.delete(place, null, null)
            throw wrong
        }
        return place
    }

    fun open(context: Context, file: Attachment) {
        val place = places[file.path ?: return] ?: return
        val view = Intent(Intent.ACTION_VIEW).setDataAndType(place, type(file.name))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        runCatching { context.startActivity(view) }
            .onFailure { Toast.makeText(context, R.string.no_app, Toast.LENGTH_SHORT).show() }
    }
}

/** Um arquivo em uma conversa. Tocar em uma imagem a abre; em outro, o traz e o salva. */
@Composable
fun Attached(
    file: Attachment,
    isMine: Boolean,
    onTake: (String) -> Unit,
    onHold: (() -> Unit)? = null,
    onSee: (Attachment) -> Unit,
) {
    val context = LocalContext.current
    val shape = RoundedCornerShape(10.dp)
    val picture = picture(file.picture)
    if (file.isPicture && picture != null) {
        Image(
            picture,
            file.name,
            Modifier.fillMaxWidth(.9f).heightIn(max = 260.dp).clip(shape)
                .combinedClickable(role = Role.Button, onLongClick = onHold) { onSee(file) },
            alignment = Alignment.TopStart,
            contentScale = ContentScale.Fit,
        )
        return
    }
    LaunchedEffect(file.path) {
        if (file.path != null && Saved.wanted.remove(file.key)) Saved.save(context, file)
    }
    val isSaved = Saved.has(file.path)
    val canPress = file.percent == null && (file.path != null || !file.isGone) && (!isMine || file.path == null)
    Row(
        Modifier.widthIn(max = 320.dp).clip(shape).background(Dark.elevated).border(BorderStroke(2.dp, Dark.edge), shape)
            .combinedClickable(canPress || onHold != null, role = Role.Button, onLongClick = onHold) {
                when {
                    !canPress -> {}
                    isSaved -> Saved.open(context, file)
                    file.path != null -> Saved.save(context, file)
                    else -> {
                        if (file.key !in Saved.wanted) Saved.wanted.add(file.key)
                        onTake(file.key)
                    }
                }
            }
            .padding(horizontal = 12.dp, vertical = 9.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Icon(Icons.file, null, Modifier.size(20.dp), Dark.secondary)
        Column(Modifier.weight(1f, fill = false)) {
            Words(file.name, size = 14, weight = FontWeight.SemiBold, lines = 1)
            val about = when {
                file.percent != null -> "${file.percent}%"
                file.isGone && file.path == null -> stringResource(R.string.file_gone)
                else -> Formatter.formatShortFileSize(context, file.size)
            }
            Words(about, color = Dark.muted, size = 12, lines = 1)
        }
        if (canPress) {
            Icon(
                if (isSaved) Icons.check else Icons.download,
                stringResource(if (isSaved) R.string.open else R.string.save),
                Modifier.size(20.dp),
                if (isSaved) Dark.success else Dark.accent,
            )
        }
    }
}

/** Uma imagem na tela inteira. Dois dedos a aproximam. */
@Composable
fun Viewer(file: Attachment, onTake: (String) -> Unit, onClose: () -> Unit) = Dialog(
    onClose,
    DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
) {
    Softly()
    val context = LocalContext.current
    // A inteira vem quando alguém a abre.
    LaunchedEffect(file.key) { if (file.path == null && file.percent == null && !file.isGone) onTake(file.key) }
    LaunchedEffect(file.path) {
        if (file.path != null && Saved.wanted.remove(file.key)) Saved.save(context, file)
    }
    var near by remember { mutableFloatStateOf(1f) }
    var at by remember { mutableStateOf(Offset.Zero) }
    Box(
        Modifier.fillMaxSize().background(Color.Black).pointerInput(Unit) {
            detectTransformGestures { _, move, zoom, _ ->
                near = (near * zoom).coerceIn(1f, 6f)
                val (x, y) = size.width * (near - 1) / 2 to size.height * (near - 1) / 2
                at = Offset((at.x + move.x).coerceIn(-x, x), (at.y + move.y).coerceIn(-y, y))
            }
        },
        Alignment.Center,
    ) {
        val whole = picture(file.path)
        (whole ?: picture(file.picture))?.let {
            Image(
                it,
                file.name,
                Modifier.fillMaxSize().graphicsLayer {
                    scaleX = near
                    scaleY = near
                    translationX = at.x
                    translationY = at.y
                },
                contentScale = ContentScale.Fit,
            )
        }
        Row(
            Modifier.align(Alignment.TopCenter).fillMaxWidth().background(Color.Black.copy(alpha = .55f)).systemBarsPadding()
                .padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Mark(Icons.back, stringResource(R.string.back), Color.White, onClose)
            Words(file.name, Modifier.weight(1f), size = 14, lines = 1)
            if (file.percent != null) Words("${file.percent}%", Modifier.padding(end = 10.dp), size = 13, color = Dark.secondary)
            val isSaved = Saved.has(file.path)
            val label = stringResource(if (isSaved) R.string.open else R.string.save)
            Mark(if (isSaved) Icons.check else Icons.download, label, if (isSaved) Dark.success else Color.White) {
                when {
                    isSaved -> Saved.open(context, file)
                    file.path != null -> Saved.save(context, file)
                    file.key !in Saved.wanted -> Saved.wanted.add(file.key)
                }
            }
        }
    }
}

/** Onde se escreve. `most`: o maior arquivo que cabe, ou zero. */
@Composable
fun Writer(
    name: String,
    canAttach: Boolean,
    most: Long,
    isSending: Boolean,
    /** O texto de uma mensagem já mandada, no lugar do que estou escrevendo. */
    edits: MutableState<String>? = null,
    /** Muda quando é hora de escrever: ao responder, ou ao mudar uma mensagem. */
    wants: Any? = null,
    /** Os comandos do servidor. `onOrder` diz se o texto deve ficar, para a pessoa consertar. */
    orders: List<Order> = emptyList(),
    onOrder: ((String) -> Boolean)? = null,
    onSend: (String, List<Picked>) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val draft = rememberSaveable(name) { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val window = LocalWindowInfo.current
    LaunchedEffect(wants) {
        if (wants != null) {
            // A folha de onde isto veio é outra janela, e o teclado só abre quando ela acaba de sair.
            snapshotFlow { window.isWindowFocused }.first { it }
            focus.requestFocus()
            // O campo já pode estar escolhido, com o teclado fechado.
            keyboard?.show()
        }
    }
    var typed by edits ?: draft
    val picked = remember(name) { mutableStateListOf<Picked>() }
    var trouble by remember(name) { mutableStateOf<Int?>(null) }
    var isCopying by remember { mutableStateOf(false) }
    var picks by remember { mutableStateOf(false) }
    val bring = { all: List<Uri> ->
        if (all.isNotEmpty()) scope.launch {
            trouble = null
            isCopying = true
            for (uri in all.take(MOST - picked.size)) {
                withContext(Dispatchers.IO) { runCatching { Outbox.copy(context.applicationContext, uri, most) } }
                    .onSuccess(picked::add)
                    .onFailure { trouble = if (it is Outbox.TooBig) R.string.too_big else R.string.no_file }
            }
            isCopying = false
        }
        Unit
    }
    val photos = rememberLauncherForActivityResult(remember { ActivityResultContracts.PickMultipleVisualMedia(MOST) }, bring)
    val files = rememberLauncherForActivityResult(remember { ActivityResultContracts.OpenMultipleDocuments() }, bring)
    Column(Modifier.fillMaxWidth().background(Dark.subtle)) {
        trouble?.let { Words(stringResource(it), Modifier.padding(start = 14.dp, top = 8.dp), color = Dark.danger, size = 14) }
        if (edits == null && (picked.isNotEmpty() || isCopying)) {
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(start = 10.dp, end = 10.dp, top = 10.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                for (file in picked) {
                    Chosen(file) {
                        picked.remove(file)
                        Outbox.drop(file)
                    }
                }
                if (isCopying) Words("…", color = Dark.muted)
            }
        }
        val given = if (edits != null || !typed.startsWith("/") || typed.contains(' ')) null else {
            orders.filter { it.name.startsWith(typed.lowercase()) }.ifEmpty { null }
        }
        Unfold(given) { all ->
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 220.dp), contentPadding = PaddingValues(6.dp)) {
                items(all, key = { it.name }) { order ->
                    Column(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                            .clickable {
                                typed = if (order.parts.isEmpty()) order.name else "${order.name} "
                                focus.requestFocus()
                            }
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        Arrangement.spacedBy(2.dp),
                    ) {
                        Row(Modifier, Arrangement.spacedBy(7.dp)) {
                            Words(order.name, weight = FontWeight.SemiBold, size = 15, lines = 1)
                            Words(order.parts, color = Dark.muted, size = 14, lines = 1)
                        }
                        Words(order.about, color = Dark.secondary, size = 13, lines = 1)
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(10.dp), Arrangement.spacedBy(9.dp)) {
            if (canAttach && edits == null) {
                Box {
                    Tool(Icons.clip, stringResource(R.string.attach), Modifier.size(50.dp)) {
                        if (!isSending && picked.size < MOST) picks = true
                    }
                    DropdownMenu(picks, { picks = false }, containerColor = Dark.elevated) {
                        DropdownMenuItem(
                            { Words(stringResource(R.string.attach_photos)) },
                            {
                                picks = false
                                Outbox.isPicking = true
                                photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
                            },
                            leadingIcon = { Icon(Icons.picture, null, Modifier.size(20.dp), Dark.secondary) },
                        )
                        DropdownMenuItem(
                            { Words(stringResource(R.string.attach_files)) },
                            {
                                picks = false
                                Outbox.isPicking = true
                                files.launch(arrayOf("*/*"))
                            },
                            leadingIcon = { Icon(Icons.file, null, Modifier.size(20.dp), Dark.secondary) },
                        )
                    }
                }
            }
            Box(Modifier.weight(1f)) { Field(stringResource(R.string.write), typed, focus) { typed = it } }
            Tool(Icons.send, stringResource(R.string.send), Modifier.size(50.dp), Kind.Main) {
                if (edits != null) {
                    onSend(typed, emptyList())
                    return@Tool
                }
                if (onOrder != null && picked.isEmpty() && typed.startsWith("/")) {
                    if (!onOrder(typed)) typed = ""
                    return@Tool
                }
                // Com arquivos escolhidos e a pessoa já fora, eles continuam aqui.
                val canSend = !isCopying && (picked.isEmpty() || canAttach && !isSending)
                if (canSend && (typed.isNotBlank() || picked.isNotEmpty())) {
                    onSend(typed, picked.toList())
                    typed = ""
                    picked.clear()
                    trouble = null
                }
            }
        }
    }
}

/** Um dos escolhidos, antes de ir. */
@Composable
private fun Chosen(file: Picked, onDrop: () -> Unit) {
    val shape = RoundedCornerShape(10.dp)
    Row(
        Modifier.clip(shape).background(Dark.elevated).border(BorderStroke(2.dp, Dark.edge), shape).padding(start = 8.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        val picture = if (file.isPicture) picture(file.small ?: file.path) else null
        if (picture == null) {
            Icon(Icons.file, null, Modifier.size(20.dp), Dark.secondary)
        } else {
            Image(picture, null, Modifier.size(38.dp).clip(RoundedCornerShape(7.dp)), contentScale = ContentScale.Crop)
        }
        Words(file.name, Modifier.widthIn(max = 130.dp), size = 13, lines = 1)
        Mark(Icons.close, stringResource(R.string.remove), Dark.muted, onDrop)
    }
}

/** Arquivos a caminho de um canal, ou os que não foram. */
@Composable
fun Going(sending: Sending, onRetry: (Boolean) -> Unit) = Row(
    Modifier.fillMaxWidth().background(Dark.subtle).padding(start = 14.dp, end = 6.dp, top = 6.dp),
    Arrangement.spacedBy(8.dp),
    Alignment.CenterVertically,
) {
    Icon(Icons.clip, null, Modifier.size(18.dp), Dark.secondary)
    val words = if (sending.hasFailed) stringResource(R.string.not_sent) else "${stringResource(R.string.sending)} ${sending.percent}%"
    Words(words, Modifier.weight(1f), size = 14, color = if (sending.hasFailed) Dark.danger else Dark.secondary, lines = 1)
    if (sending.hasFailed) Press(stringResource(R.string.again), kind = Kind.Main) { onRetry(true) }
    Mark(Icons.close, stringResource(R.string.cancel), Dark.muted) { onRetry(false) }
}
