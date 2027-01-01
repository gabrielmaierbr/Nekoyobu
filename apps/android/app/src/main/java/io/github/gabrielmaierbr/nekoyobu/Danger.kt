package io.github.gabrielmaierbr.nekoyobu

import android.text.format.DateFormat
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.util.Date

private enum class Ask { Menu, Forget, Depart }

/** Quando a conta some, se pediram a exclusão. */
@Composable
fun leaving(me: Me): String? = me.leavesAt?.let {
    val day = DateFormat.getDateFormat(LocalContext.current).format(Date(it * 1000))
    stringResource(R.string.depart_pending, day)
}

/** O que não dá para desfazer, longe do resto: ver `app/farewell.rs` no computador. */
@Composable
fun Danger(me: Me, care: Care, onForget: () -> Unit, onClose: () -> Unit) {
    var ask by remember { mutableStateOf(Ask.Menu) }
    val back = { ask = Ask.Menu }
    when (ask) {
        Ask.Menu -> AlertDialog(
            onDismissRequest = onClose,
            containerColor = Dark.surface,
            shape = RoundedCornerShape(16.dp),
            title = { Words(stringResource(R.string.danger), size = 19, weight = FontWeight.Bold) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(10.dp)) {
                    Press(stringResource(R.string.forget), Modifier.fillMaxWidth(), Icons.exit, Kind.Danger, care.canChange) {
                        ask = Ask.Forget
                    }
                    val pending = leaving(me)
                    if (pending == null) {
                        Press(stringResource(R.string.depart), Modifier.fillMaxWidth(), kind = Kind.Danger) { ask = Ask.Depart }
                    } else {
                        Words(pending, color = Dark.secondary, size = 14)
                        Press(stringResource(R.string.depart_cancel), Modifier.fillMaxWidth()) {
                            care.onStay()
                            onClose()
                        }
                    }
                }
            },
            confirmButton = { Press(stringResource(R.string.done), onPress = onClose) },
        )
        Ask.Forget -> Sure(
            stringResource(R.string.forget_title),
            // A última: só volta com o código de recuperação ou um arquivo.
            stringResource(if (me.devices.size > 1) R.string.forget_text else R.string.forget_alone),
            stringResource(R.string.forget_go),
            back,
        ) {
            onClose()
            onForget()
        }
        Ask.Depart -> Departing(me, care, back, onClose)
    }
}

@Composable
private fun Departing(me: Me, care: Care, onBack: () -> Unit, onDone: () -> Unit) {
    var code by remember { mutableStateOf("") }
    var erases by remember { mutableStateOf(false) }
    var wrong by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onBack,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.depart), size = 19, weight = FontWeight.Bold) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(10.dp)) {
                Words(stringResource(R.string.depart_text), color = Dark.secondary, size = 14)
                Press(
                    stringResource(if (erases) R.string.depart_erases else R.string.depart_keeps),
                    Modifier.fillMaxWidth(),
                    kind = if (erases) Kind.Main else Kind.Plain,
                ) { erases = !erases }
                if (!me.needsCode) {
                    Field(stringResource(R.string.recovery_code), code) {
                        code = it.take(32)
                        wrong = null
                    }
                }
                wrong?.let { Words(it, color = Dark.danger, size = 14) }
            }
        },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onBack) },
        confirmButton = {
            Press(stringResource(R.string.depart_go), kind = Kind.Danger, enabled = me.needsCode || code.isNotBlank()) {
                wrong = care.onDepart(code, erases)
                if (wrong == null) onDone()
            }
        },
    )
}
