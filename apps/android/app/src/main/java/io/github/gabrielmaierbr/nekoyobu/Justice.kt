package io.github.gabrielmaierbr.nekoyobu

import android.widget.Toast
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringArrayResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** Mensagens que se marcam de uma vez, letras do motivo e do recurso. */
private const val MOST_MARKS = 20
private const val MOST_REASON = 500
private const val MOST_APPEAL = 1000

/** Uma mensagem que se pode marcar em uma denúncia. */
data class Accused(val id: Long, val at: Long, val text: String)

/** O que denunciar: as mensagens desta pessoa, e o que aconteceu. */
@Composable
fun Accusing(name: String, said: List<Accused>, first: Long?, about: Int, onClose: () -> Unit, onSend: (Set<Long>, String) -> Unit) = Sheet(onClose) {
    val context = LocalContext.current
    var marked by remember { mutableStateOf(setOfNotNull(first)) }
    var reason by rememberSaveable { mutableStateOf("") }
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        Words(stringResource(R.string.accuse_title, name), size = 19, weight = FontWeight.Bold, lines = 1)
        Words(stringResource(R.string.accuse_mark), color = Dark.secondary, size = 14)
        // Abre na que foi tocada, ou nas mais novas.
        val start = said.indexOfFirst { it.id == first }.takeIf { it >= 0 } ?: said.lastIndex
        LazyColumn(Modifier.fillMaxWidth().heightIn(max = 260.dp), rememberLazyListState(start.coerceAtLeast(0))) {
            itemsIndexed(said, key = { at, it -> "$at ${it.id}" }) { _, one ->
                val on = one.id in marked
                Tick("${moment(one.at)}\n${one.text.take(160)}", on) {
                    marked = if (on) marked - one.id else if (marked.size < MOST_MARKS) marked + one.id else marked
                }
            }
        }
        Field(stringResource(R.string.accuse_reason), reason) { reason = it.take(MOST_REASON) }
        Words(stringResource(about), color = Dark.muted, size = 13)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            Press(stringResource(R.string.cancel), Modifier.weight(1f), onPress = onClose)
            Press(stringResource(R.string.accuse_send), Modifier.weight(1f), kind = Kind.Main, enabled = marked.isNotEmpty()) {
                onSend(marked, reason.trim())
                Toast.makeText(context, R.string.accused, Toast.LENGTH_SHORT).show()
            }
        }
    }
}

/** Quanto falta, na maior medida que couber. */
@Composable
private fun term(left: Long): String {
    val (name, count) = when {
        left > 2 * 86_400 -> R.plurals.term_days to (left + 86_399) / 86_400
        left > 2 * 3_600 -> R.plurals.term_hours to (left + 3_599) / 3_600
        else -> R.plurals.term_minutes to (left + 59) / 60
    }
    val whole = count.toInt().coerceAtLeast(1)
    return pluralStringResource(name, whole, whole)
}

/** A conta foi banida do programa: por quanto tempo, por quê, e o recurso. */
@Composable
fun Outcast(banned: Banned, onAppeal: (String) -> Unit, onForget: () -> Unit, onLeave: () -> Unit) {
    var writes by rememberSaveable { mutableStateOf(false) }
    var text by rememberSaveable { mutableStateOf("") }
    var asks by remember { mutableStateOf(false) }
    val isWriting = writes && !banned.hasAppealed
    Column(
        Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
        Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Image(painterResource(R.drawable.symbol), null, Modifier.size(104.dp))
        val head = banned.left?.let { stringResource(R.string.banned_for, term(it)) } ?: stringResource(R.string.banned_forever)
        Words(head, size = 20, weight = FontWeight.Bold, align = TextAlign.Center)
        stringArrayResource(R.array.ban_reasons).getOrNull(banned.why)?.let { Words(it, color = Dark.secondary) }
        Unfold(Unit.takeIf { isWriting }) {
            Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                Field(stringResource(R.string.appeal_hint), text) { text = it.take(MOST_APPEAL) }
                Press(
                    stringResource(R.string.appeal_send),
                    Modifier.fillMaxWidth(),
                    kind = Kind.Main,
                    enabled = text.isNotBlank() && !banned.isSending,
                ) { onAppeal(text) }
            }
        }
        if (banned.hasFailed) Words(stringResource(R.string.appeal_failed), color = Dark.danger, size = 14)
        if (banned.hasAppealed) Words(stringResource(R.string.appealed), color = Dark.secondary, size = 14, align = TextAlign.Center)
        if (!isWriting && !banned.hasAppealed) {
            Press(stringResource(R.string.appeal), Modifier.fillMaxWidth()) { writes = true }
        }
        Press("OK", Modifier.fillMaxWidth(), kind = if (isWriting) Kind.Plain else Kind.Main, onPress = onLeave)
        Press(stringResource(R.string.other_account), Modifier.fillMaxWidth()) { asks = true }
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
