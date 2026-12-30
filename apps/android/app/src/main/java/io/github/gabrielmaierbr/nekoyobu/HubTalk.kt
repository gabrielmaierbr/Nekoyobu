package io.github.gabrielmaierbr.nekoyobu

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** Mensagens da mesma pessoa, uma logo depois da outra, ficam sob um nome só. */
private const val TOGETHER = 420L

/** Um canal de texto. As mais novas ficam embaixo. */
@Composable
fun HubTalk(
    talk: TextTalk,
    trouble: String?,
    onSay: (String, List<Picked>) -> Unit,
    onOlder: () -> Unit,
    onTake: (String) -> Unit,
    onRetry: (Boolean) -> Unit,
    onGrow: () -> Unit,
    onBack: () -> Unit,
) {
    // A imagem aberta na tela inteira.
    var seen by rememberSaveable { mutableStateOf<String?>(null) }
    val list = rememberLazyListState()
    val messages = remember(talk.messages) { talk.messages.asReversed() }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top("# ${talk.name}", onBack)
        if (talk.asksAge) return@Column Box(Modifier.fillMaxSize().padding(22.dp), Alignment.Center) { Grown(onGrow) }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(
                Modifier.fillMaxSize(),
                list,
                contentPadding = PaddingValues(14.dp),
                reverseLayout = true,
            ) {
                itemsIndexed(messages, key = { _, it -> it.id }) { at, message ->
                    val before = messages.getOrNull(at + 1)
                    val follows = before != null && before.isMine == message.isMine &&
                        (before.name == message.name || message.isWaiting) && message.at - before.at < TOGETHER
                    Message(message, follows, onTake) { seen = it.key }
                }
            }
            if (messages.isEmpty()) {
                val words = if (talk.isReady) R.string.no_messages else R.string.connecting
                Words(stringResource(words), Modifier.align(Alignment.Center), color = Dark.muted)
            }
        }
        // Chegando perto da mais antiga, vêm as de antes.
        val isNearEnd by remember(messages.size) {
            derivedStateOf { (list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) >= messages.size - 8 }
        }
        LaunchedEffect(isNearEnd, messages.size) { if (isNearEnd && talk.hasMore && messages.isNotEmpty()) onOlder() }
        LaunchedEffect(messages.firstOrNull()?.id) {
            val isMine = messages.firstOrNull()?.isMine == true
            if (isMine || list.firstVisibleItemIndex <= 2) list.scrollToItem(0)
        }
        Line()
        if (trouble != null) Words(trouble, Modifier.padding(horizontal = 14.dp, vertical = 6.dp), color = Dark.danger, size = 14)
        if (talk.canWrite) {
            talk.sending?.let { Going(it, onRetry) }
            Writer(talk.name, canAttach = true, talk.most, talk.sending != null, onSay)
        } else {
            Words(stringResource(R.string.only_reads), Modifier.fillMaxWidth().padding(16.dp), color = Dark.muted, size = 14)
        }
    }
    talk.messages.firstNotNullOfOrNull { one -> one.files.find { it.key == seen } }
        ?.let { Viewer(it, onTake) { seen = null } }
}

/** Antes do que alguém marcou como só para adultos. */
@Composable
fun Grown(onYes: () -> Unit) = Column(
    Modifier.fillMaxWidth(),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterHorizontally,
) {
    Words(stringResource(R.string.adult_title), size = 20, weight = FontWeight.Bold)
    Words(stringResource(R.string.adult_text), color = Dark.secondary, align = TextAlign.Center)
    Press(stringResource(R.string.adult_yes), Modifier.fillMaxWidth(), kind = Kind.Main, onPress = onYes)
}

@Composable
private fun Message(
    message: Message,
    follows: Boolean,
    onTake: (String) -> Unit,
    onSee: (Attachment) -> Unit,
) = Row(
    Modifier.fillMaxWidth().padding(top = if (follows) 3.dp else 13.dp),
    Arrangement.spacedBy(11.dp),
) {
    val name = message.name.ifEmpty { stringResource(R.string.you) }
    if (follows) Box(Modifier.width(38.dp)) else Portrait(name, name.length + name.sumOf { it.code }, 38.dp, message.face)
    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
        if (!follows) {
            Row(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Words(name, Modifier.weight(1f, fill = false), weight = FontWeight.Bold, lines = 1)
                Words(moment(message.at), color = Dark.muted, size = 12, lines = 1)
            }
        }
        if (message.text.isNotEmpty()) {
            Words(message.text, color = if (message.isWaiting) Dark.muted else Dark.text)
        }
        for (file in message.files) Attached(file, message.isMine, onTake, onSee)
    }
}
