package io.github.gabrielmaierbr.nekoyobu

import android.graphics.BitmapFactory
import android.util.Base64
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** O alto de uma tela, com o caminho de volta. */
@Composable
fun Top(
    title: String,
    onBack: () -> Unit,
    about: @Composable () -> Unit = {},
    face: (@Composable () -> Unit)? = null,
    marks: @Composable () -> Unit = {},
) = Column {
    Row(
        Modifier.fillMaxWidth().height(58.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(58.dp).clickable(role = Role.Button, onClick = onBack), Alignment.Center) {
            Icon(Icons.back, stringResource(R.string.back), Modifier.size(22.dp), Dark.text)
        }
        if (face != null) {
            face()
            Spacer(Modifier.width(11.dp))
        }
        Column(Modifier.weight(1f)) {
            Words(title, size = if (face == null) 18 else 17, weight = FontWeight.Bold, lines = 1)
            about()
        }
        marks()
    }
    Line()
}

/** A primeira vez. */
@Composable
fun Welcome(onBring: () -> Unit, onCreate: () -> Unit, onRecover: () -> Unit, onInvite: () -> Unit) = Column(
    Modifier.fillMaxSize().padding(20.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterHorizontally,
) {
    Column(
        Modifier.weight(1f),
        Arrangement.spacedBy(18.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Image(painterResource(R.drawable.symbol), null, Modifier.size(112.dp))
        Words(stringResource(R.string.welcome), size = 23, weight = FontWeight.Bold)
    }
    Press(stringResource(R.string.has_computer), Modifier.fillMaxWidth(), Icons.download, Kind.Main, onPress = onBring)
    Press(stringResource(R.string.create_account), Modifier.fillMaxWidth(), Icons.person, onPress = onCreate)
    Press(stringResource(R.string.recover), Modifier.fillMaxWidth(), Icons.lock, onPress = onRecover)
    Press(stringResource(R.string.with_invite), Modifier.fillMaxWidth(), Icons.enter, onPress = onInvite)
}

/** Lê o código que o computador mostra, ou o recebe digitado. */
@Composable
fun Bring(isBusy: Boolean, sees: Boolean, trouble: String?, onCode: (String) -> Unit, onBack: () -> Unit) {
    var typed by rememberSaveable { mutableStateOf("") }
    var read by rememberSaveable { mutableStateOf("") }
    Column(Modifier.fillMaxSize()) {
        Top(stringResource(R.string.bring), onBack)
        Column(
            Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(18.dp),
            Arrangement.spacedBy(14.dp),
        ) {
            val shape = RoundedCornerShape(14.dp)
            Box(
                Modifier.fillMaxWidth().height(300.dp).clip(shape).background(Dark.inset)
                    .border(BorderStroke(2.dp, Dark.strongEdge), shape),
                Alignment.Center,
            ) {
                when {
                    isBusy -> Words(stringResource(R.string.bringing), color = Dark.secondary)
                    sees -> Squares(Modifier.fillMaxSize()) {
                        // Parada no mesmo código, a câmera o lê várias vezes por segundo.
                        if (it != read) onCode(it)
                        read = it
                    }
                    else -> Words(stringResource(R.string.no_camera), color = Dark.muted)
                }
            }
            Words(
                stringResource(R.string.bring_text),
                Modifier.fillMaxWidth(),
                color = Dark.secondary,
                align = TextAlign.Center,
            )
            Field(stringResource(R.string.bring_code), typed) { typed = it }
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            Press(
                stringResource(R.string.open),
                Modifier.fillMaxWidth(),
                kind = Kind.Main,
                enabled = typed.isNotBlank() && !isBusy,
            ) { onCode(typed) }
        }
    }
}

/** Os avisos com o app fechado. `lacks`: o que o Android ainda não deixou. */
class Watch(val isOn: Boolean, val lacks: Int?, val onTurn: (Boolean) -> Unit, val onAllow: () -> Unit)

@Composable
fun AccountPage(me: Me, care: Care, watch: Watch, blocked: List<Blocked>, onUnblock: (Blocked) -> Unit, onForget: () -> Unit) {
    var asks by remember { mutableStateOf(false) }
    var unlinks by remember { mutableStateOf<Device?>(null) }
    Column(Modifier.fillMaxSize()) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(18.dp),
            Arrangement.spacedBy(10.dp),
        ) {
            Row(Modifier, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                // É a minha: aqui ela se mexe sempre, mesmo a que só se mexe enquanto falo.
                Moving(me.motion, true, 64.dp) { Portrait(me.name, 0, 64.dp, me.face) }
                Column {
                    Words(me.name, weight = FontWeight.Bold, size = 19, lines = 1)
                    Words(me.id, color = Dark.muted, size = 13, lines = 1)
                }
            }
            Spacer(Modifier.height(8.dp))
            Words(stringResource(R.string.devices), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
            val shape = RoundedCornerShape(14.dp)
            Column(
                Modifier.fillMaxWidth().clip(shape).background(Dark.surface)
                    .border(BorderStroke(2.dp, Dark.edge), shape),
            ) {
                me.devices.forEachIndexed { at, device ->
                    if (at > 0) Line()
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 13.dp),
                        Arrangement.spacedBy(12.dp),
                        Alignment.CenterVertically,
                    ) {
                        Words(device.name, Modifier.weight(1f), weight = FontWeight.SemiBold, lines = 1)
                        if (device.isHere) {
                            Words(stringResource(R.string.this_device), color = Dark.success, size = 13)
                        } else if (me.isMain && care.canChange) {
                            Press(stringResource(R.string.unlink)) { unlinks = device }
                        }
                    }
                }
            }
            Linking(me, care)
            Spacer(Modifier.height(8.dp))
            Protection(me, care)
            Spacer(Modifier.height(8.dp))
            Words(stringResource(R.string.alerts), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
            Press(
                stringResource(if (watch.isOn) R.string.alerts_on else R.string.alerts_off),
                Modifier.fillMaxWidth(),
                Icons.bell,
                if (watch.isOn) Kind.Main else Kind.Plain,
            ) { watch.onTurn(!watch.isOn) }
            if (watch.isOn && watch.lacks != null) {
                Words(stringResource(watch.lacks), color = Dark.secondary, size = 14)
                Press(stringResource(R.string.allow), Modifier.fillMaxWidth(), onPress = watch.onAllow)
            }
            if (blocked.isNotEmpty()) {
                Spacer(Modifier.height(8.dp))
                Words(stringResource(R.string.blocked), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
                Column(Modifier.fillMaxWidth().clip(shape).background(Dark.surface).border(BorderStroke(2.dp, Dark.edge), shape)) {
                    blocked.forEachIndexed { at, one ->
                        if (at > 0) Line()
                        Row(
                            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 8.dp),
                            Arrangement.spacedBy(12.dp),
                            Alignment.CenterVertically,
                        ) {
                            Words(one.name.ifEmpty { "?" }, Modifier.weight(1f), weight = FontWeight.SemiBold, lines = 1)
                            Press(stringResource(R.string.unblock)) { onUnblock(one) }
                        }
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            Press(stringResource(R.string.forget), Modifier.fillMaxWidth(), Icons.exit, Kind.Danger) { asks = true }
        }
    }
    unlinks?.let { Unlinking(it, me, care) { unlinks = null } }
    if (asks) {
        AlertDialog(
            onDismissRequest = { asks = false },
            containerColor = Dark.surface,
            shape = RoundedCornerShape(16.dp),
            title = { Words(stringResource(R.string.forget_title), size = 19, weight = FontWeight.Bold) },
            text = {
                // A última: só volta com o código de recuperação ou um arquivo.
                val text = if (me.devices.size > 1) R.string.forget_text else R.string.forget_alone
                Words(stringResource(text), color = Dark.secondary)
            },
            dismissButton = { Press(stringResource(R.string.cancel)) { asks = false } },
            confirmButton = {
                Press(stringResource(R.string.forget_go), kind = Kind.Danger) {
                    asks = false
                    onForget()
                }
            },
        )
    }
}
