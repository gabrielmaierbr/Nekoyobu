package io.github.gabrielmaierbr.nekoyobu

import android.graphics.Bitmap
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import java.util.Date
import com.google.zxing.qrcode.QRCodeWriter

/** Uma conta nova: só falta o nome. */
@Composable
fun Create(trouble: String?, onCreate: (String) -> Unit, onBack: () -> Unit) {
    var name by rememberSaveable { mutableStateOf("") }
    Form(stringResource(R.string.create_account), onBack) {
        Field(stringResource(R.string.name), name) { name = it.take(32) }
        if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
        Press(stringResource(R.string.create), Modifier.fillMaxWidth(), kind = Kind.Main, enabled = name.isNotBlank()) {
            onCreate(name.trim())
        }
    }
}

/** A conta de volta, com o código de recuperação ou um arquivo. `file`: o que foi escolhido. */
@Composable
fun Recover(
    isBusy: Boolean,
    file: String?,
    trouble: String?,
    onPick: () -> Unit,
    onDrop: () -> Unit,
    onCode: (String) -> Unit,
    onBack: () -> Unit,
) {
    var code by rememberSaveable { mutableStateOf("") }
    Form(stringResource(R.string.recover), onBack) {
        Words(stringResource(R.string.recover_text), color = Dark.secondary)
        if (file == null) {
            Press(stringResource(R.string.pick_file), Modifier.fillMaxWidth(), Icons.file, enabled = !isBusy, onPress = onPick)
        } else {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Words(file, Modifier.weight(1f), weight = FontWeight.SemiBold, lines = 1)
                Mark(Icons.close, stringResource(R.string.remove), Dark.muted, onDrop)
            }
        }
        Field(stringResource(if (file == null) R.string.recovery_code else R.string.file_code), code) { code = it }
        if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
        val label = if (isBusy) R.string.bringing else R.string.recover_go
        Press(stringResource(label), Modifier.fillMaxWidth(), kind = Kind.Main, enabled = code.isNotBlank() && !isBusy) {
            onCode(code)
        }
    }
}

@Composable
private fun Form(title: String, onBack: () -> Unit, content: @Composable () -> Unit) = Column(Modifier.fillMaxSize()) {
    Top(title, onBack)
    Column(
        Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(18.dp),
        Arrangement.spacedBy(14.dp),
    ) { content() }
}

/** Um código na tela: o de recuperação, o de um arquivo salvo ou o que vincula outro dispositivo. */
@Composable
fun PaperPage(paper: Paper, trouble: String?, onSave: (String) -> Unit, onConfirm: (String) -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    var typed by rememberSaveable(paper.code) { mutableStateOf<String?>(null) }
    val isRecovery = paper.kind == "recovery"
    val title = when (paper.kind) {
        "recovery" -> R.string.recovery_code
        "file" -> R.string.exported
        else -> R.string.link
    }
    val back: () -> Unit = { if (typed != null) typed = null else onClose() }
    BackHandler(onBack = back)
    Form(stringResource(title), back) {
        val confirming = typed
        if (confirming != null) {
            Words(stringResource(R.string.recovery_check), color = Dark.secondary)
            Field(stringResource(R.string.recovery_code), confirming) { typed = it }
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            Press(stringResource(R.string.protect), Modifier.fillMaxWidth(), Icons.lock, Kind.Main, confirming.isNotBlank()) {
                onConfirm(confirming)
            }
            return@Form
        }
        if (isRecovery) Words(stringResource(R.string.recovery_text), color = Dark.secondary)
        if (paper.squares != null) {
            Drawn(paper.squares)
            Words(stringResource(R.string.link_text), color = Dark.secondary)
        }
        val shape = RoundedCornerShape(12.dp)
        Words(
            paper.code,
            Modifier.fillMaxWidth().background(Dark.inset, shape).border(BorderStroke(2.dp, Dark.strongEdge), shape)
                .padding(vertical = 18.dp),
            size = 20,
            weight = FontWeight.Bold,
            align = TextAlign.Center,
        )
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            Press(stringResource(R.string.copy_code), Modifier.weight(1f), Icons.copy) { copy(context, paper.code) }
            if (isRecovery) Press(stringResource(R.string.save), Modifier.weight(1f), Icons.download) { onSave(paper.code) }
        }
        val note = when (paper.kind) {
            "recovery" -> R.string.recovery_note
            "file" -> R.string.export_note
            else -> R.string.link_short
        }
        Words(stringResource(note), color = Dark.muted, size = 14)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            if (isRecovery) {
                Press(stringResource(R.string.later), Modifier.weight(1f), onPress = onClose)
                Press(stringResource(R.string.go_on), Modifier.weight(1f), kind = Kind.Main) { typed = "" }
            } else {
                Press(stringResource(R.string.done), Modifier.fillMaxWidth(), kind = Kind.Main, onPress = onClose)
            }
        }
    }
}

/** Os quadradinhos que outro celular lê. Sempre escuro sobre claro. */
@Composable
private fun Drawn(words: String) {
    val picture = remember(words) {
        val all = QRCodeWriter().encode(words, BarcodeFormat.QR_CODE, 0, 0)
        val dots = IntArray(all.width * all.height) { at ->
            if (all.get(at % all.width, at / all.width)) android.graphics.Color.BLACK else android.graphics.Color.WHITE
        }
        Bitmap.createBitmap(dots, all.width, all.height, Bitmap.Config.ARGB_8888).asImageBitmap()
    }
    Box(Modifier.fillMaxWidth(), Alignment.Center) {
        Image(
            picture,
            stringResource(R.string.link),
            Modifier.size(240.dp).background(Color.White, RoundedCornerShape(12.dp)).padding(8.dp),
            filterQuality = FilterQuality.None,
        )
    }
}

/** A conta fechada: por um PIN, ou porque o cofre do Android não a abriu (`onAgain`). */
@Composable
fun Shut(trouble: String?, isWaiting: Boolean, onPin: (String) -> Unit, onAgain: (() -> Unit)?, onForget: () -> Unit) {
    var pin by remember { mutableStateOf("") }
    var asks by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
        Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Image(painterResource(R.drawable.symbol), null, Modifier.size(104.dp))
        if (onAgain == null) {
            Field(stringResource(R.string.type_pin), pin, isSecret = true) { pin = it.take(32) }
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            Press(stringResource(R.string.open), Modifier.fillMaxWidth(), kind = Kind.Main, enabled = pin.isNotEmpty() && !isWaiting) {
                onPin(pin)
                pin = ""
            }
        } else {
            Words(stringResource(R.string.key_lost), align = TextAlign.Center, color = Dark.secondary)
            Press(stringResource(R.string.again), Modifier.fillMaxWidth(), kind = Kind.Main, onPress = onAgain)
        }
        Press(
            stringResource(if (onAgain == null) R.string.forgot_pin else R.string.forget),
            Modifier.fillMaxWidth(),
        ) { asks = true }
    }
    if (asks) {
        Sure(
            stringResource(R.string.forget_title),
            stringResource(R.string.forget_alone),
            stringResource(R.string.forget_go),
            { asks = false },
        ) {
            asks = false
            onForget()
        }
    }
}

/** Uma pergunta com campos. `onGo` devolve o que deu errado; `null` fecha. */
@Composable
fun Fill(
    title: String,
    text: String?,
    fields: List<String>,
    go: String,
    isSecret: Boolean = false,
    kind: Kind = Kind.Main,
    onNo: () -> Unit,
    onGo: (List<String>) -> String?,
) {
    val typed = remember { mutableStateListOf<String>().apply { repeat(fields.size) { add("") } } }
    var wrong by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(title, size = 19, weight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (text != null) Words(text, color = Dark.secondary, size = 14)
                fields.forEachIndexed { at, label ->
                    Field(label, typed[at], isSecret = isSecret) {
                        typed[at] = it.take(32)
                        wrong = null
                    }
                }
                wrong?.let { Words(it, color = Dark.danger, size = 14) }
            }
        },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(go, kind = kind, enabled = typed.all { it.isNotBlank() }) {
                wrong = onGo(typed.toList())
                if (wrong == null) onNo()
            }
        },
    )
}

/** O que se faz com a própria conta, na aba Você. O texto que volta é o que deu errado. */
class Care(
    /** Fora de uma chamada, os dispositivos podem mudar. */
    val canChange: Boolean,
    val isLending: Boolean,
    val trouble: String?,
    val onLink: (name: String, code: String) -> String?,
    val onUnlink: (key: String, code: String) -> String?,
    val onPin: (old: String, new: String) -> String?,
    /** Pede a exclusão da conta, e desiste dela. */
    val onDepart: (code: String, erases: Boolean) -> String?,
    val onStay: () -> Unit,
    val onCode: () -> Unit,
    val onExport: () -> Unit,
)

private enum class Doing { Link, Put, Change, Drop }

@Composable
fun Protection(me: Me, care: Care) {
    var doing by remember { mutableStateOf<Doing?>(null) }
    Words(stringResource(R.string.protection), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
    if (me.needsCode) Press(stringResource(R.string.recovery_code), Modifier.fillMaxWidth(), Icons.lock, onPress = care.onCode)
    if (me.hasPin) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            Press(stringResource(R.string.pin_change), Modifier.weight(1f)) { doing = Doing.Change }
            Press(stringResource(R.string.pin_drop), Modifier.weight(1f)) { doing = Doing.Drop }
        }
    } else {
        Press(stringResource(R.string.pin_put), Modifier.fillMaxWidth(), Icons.lock) { doing = Doing.Put }
    }
    Press(stringResource(R.string.export), Modifier.fillMaxWidth(), Icons.file, onPress = care.onExport)
    val (old, new, again) = listOf(R.string.pin_old, R.string.pin_new, R.string.pin_again).map { stringResource(it) }
    val differs = stringResource(R.string.pin_differs)
    val close = { doing = null }
    val save = stringResource(R.string.save)
    when (doing) {
        Doing.Put -> Fill(stringResource(R.string.pin_put), stringResource(R.string.pin_note), listOf(new, again), save, true, onNo = close) { (one, two) ->
            if (one != two) differs else care.onPin("", one)
        }
        Doing.Change -> Fill(stringResource(R.string.pin_change), null, listOf(old, new, again), save, true, onNo = close) { (was, one, two) ->
            if (one != two) differs else care.onPin(was, one)
        }
        Doing.Drop -> Fill(stringResource(R.string.pin_drop), null, listOf(old), stringResource(R.string.remove), true, onNo = close) { (was) ->
            care.onPin(was, "")
        }
        else -> {}
    }
}

/** Vincular outro dispositivo, embaixo da lista deles. */
@Composable
fun Linking(me: Me, care: Care) {
    if (!me.canManage) {
        val day = me.managesFrom?.let { DateFormat.getDateFormat(LocalContext.current).format(Date(it * 1000)) }
        if (day != null) Words(stringResource(R.string.manages_from, day), color = Dark.muted, size = 13)
        return
    }
    var asks by remember { mutableStateOf(false) }
    val label = if (care.isLending) R.string.link_making else R.string.link
    Press(stringResource(label), Modifier.fillMaxWidth(), Icons.devices, enabled = care.canChange && !care.isLending) { asks = true }
    if (care.trouble != null) Words(care.trouble, color = Dark.danger, size = 14)
    if (asks) {
        val fields = listOfNotNull(R.string.link_name, R.string.recovery_code.takeIf { !me.needsCode }).map { stringResource(it) }
        Fill(stringResource(R.string.link), null, fields, stringResource(R.string.go_on), onNo = { asks = false }) {
            care.onLink(it[0], it.getOrElse(1) { "" })
        }
    }
}

@Composable
fun Unlinking(device: Device, me: Me, care: Care, onNo: () -> Unit) {
    val title = stringResource(R.string.unlink_title, device.name)
    val text = stringResource(R.string.unlink_text)
    val go = stringResource(R.string.unlink)
    if (me.needsCode) {
        Sure(title, text, go, onNo) {
            care.onUnlink(device.key, "")
            onNo()
        }
    } else {
        Fill(title, text, listOf(stringResource(R.string.recovery_code)), go, kind = Kind.Danger, onNo = onNo) { (code) ->
            care.onUnlink(device.key, code)
        }
    }
}
