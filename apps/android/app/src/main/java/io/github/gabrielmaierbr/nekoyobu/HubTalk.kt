package io.github.gabrielmaierbr.nekoyobu

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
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
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Mensagens da mesma pessoa, uma logo depois da outra, ficam sob um nome só. */
private const val TOGETHER = 420L

/** Um canal de texto. As mais novas ficam embaixo. */
@Composable
fun HubTalk(
    talk: TextTalk,
    shout: Shout?,
    trouble: String?,
    onHeard: (Long) -> Unit,
    onSay: (String, List<Picked>, Long?) -> Unit,
    onRewrite: (Long, String) -> Unit,
    onErase: (Long) -> Unit,
    onBlock: (Message) -> Unit,
    onOlder: () -> Unit,
    onTake: (String) -> Unit,
    onRetry: (Boolean) -> Unit,
    onGrow: () -> Unit,
    onBack: () -> Unit,
) {
    // A imagem aberta na tela inteira.
    var seen by rememberSaveable { mutableStateOf<String?>(null) }
    // A mensagem tocada por mais tempo, e o que escolhi fazer com ela.
    var chosen by rememberSaveable(talk.name) { mutableStateOf<Long?>(null) }
    var answers by rememberSaveable(talk.name) { mutableStateOf<Long?>(null) }
    var changes by rememberSaveable(talk.name) { mutableStateOf<Long?>(null) }
    val words = rememberSaveable(talk.name) { mutableStateOf("") }
    var erases by remember { mutableStateOf<Long?>(null) }
    var blocks by remember { mutableStateOf<Message?>(null) }
    val find = { id: Long? -> talk.messages.find { it.id == id } }
    val list = rememberLazyListState()
    val messages = remember(talk.messages) { talk.messages.asReversed() }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top("# ${talk.name}", onBack)
        Unfold(shout) { Band(it) { onHeard(it.id) } }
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
                    val follows = before != null && message.quote == null && before.isMine == message.isMine &&
                        (before.name == message.name || message.isWaiting) && message.at - before.at < TOGETHER
                    val onHold = { if (!message.isWaiting) chosen = message.id }
                    Box(moves().fillMaxWidth()) { Message(message, follows, onTake, onHold) { seen = it.key } }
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
            if (isMine || list.firstVisibleItemIndex <= 2) list.animateScrollToItem(0)
        }
        Line()
        if (trouble != null) Words(trouble, Modifier.padding(horizontal = 14.dp, vertical = 6.dp), color = Dark.danger, size = 14)
        if (talk.canWrite) {
            talk.sending?.let { Going(it, onRetry) }
            val changing = find(changes)
            val answered = find(answers)
            if (changing != null) {
                Above(Icons.edit, stringResource(R.string.editing)) { changes = null }
            } else if (answered != null) {
                val name = answered.name.ifEmpty { stringResource(R.string.you) }
                Above(Icons.reply, stringResource(R.string.replying, name)) { answers = null }
            }
            Writer(talk.name, canAttach = true, talk.most, talk.sending != null, words.takeIf { changing != null }, changing?.id ?: answered?.id) { text, files ->
                if (changing != null) {
                    onRewrite(changing.id, text)
                    changes = null
                } else {
                    onSay(text, files, answered?.id)
                    answers = null
                }
            }
        } else {
            Words(stringResource(R.string.only_reads), Modifier.fillMaxWidth().padding(16.dp), color = Dark.muted, size = 14)
        }
    }
    talk.messages.firstNotNullOfOrNull { one -> one.files.find { it.key == seen } }
        ?.let { Viewer(it, onTake) { seen = null } }
    find(chosen)?.let { message ->
        Choices(
            message,
            onClose = { chosen = null },
            onReply = {
                chosen = null
                changes = null
                answers = message.id
            },
            onEdit = {
                chosen = null
                words.value = message.draft.orEmpty()
                changes = message.id
            },
            onErase = {
                chosen = null
                erases = message.id
            },
        ) {
            chosen = null
            blocks = message
        }
    }
    erases?.let { id ->
        Sure(
            stringResource(R.string.erase_title),
            stringResource(R.string.erase_text),
            stringResource(R.string.erase_go),
            { erases = null },
        ) {
            erases = null
            onErase(id)
        }
    }
    blocks?.let { message ->
        Blocking(message.name, { blocks = null }) {
            blocks = null
            onBlock(message)
        }
    }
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

/** O texto, com quem foi marcado em destaque. O que me chama ganha um contorno, como no computador. */
@Composable
private fun Marked(message: Message) {
    val text = remember(message.text, message.marks) {
        buildAnnotatedString {
            append(message.text)
            val look = SpanStyle(Dark.mark, fontWeight = FontWeight.Bold)
            for (mark in message.marks) addStyle(look, mark.first, mark.last + 1)
        }
    }
    val shape = RoundedCornerShape(10.dp)
    val around = if (!message.callsMe) Modifier else {
        Modifier.background(Dark.accent.copy(alpha = .1f), shape).border(BorderStroke(1.5.dp, Dark.accent), shape)
            .padding(horizontal = 10.dp, vertical = 6.dp)
    }
    Text(
        text,
        around,
        if (message.isWaiting) Dark.muted else Dark.text,
        fontSize = 15.sp,
        lineHeight = 20.sp,
        fontFamily = LocalFont.current,
    )
}

@Composable
private fun Message(
    message: Message,
    follows: Boolean,
    onTake: (String) -> Unit,
    onHold: () -> Unit,
    onSee: (Attachment) -> Unit,
) = Row(
    Modifier.fillMaxWidth().combinedClickable(onLongClick = onHold) {}.padding(top = if (follows) 3.dp else 13.dp),
    Arrangement.spacedBy(11.dp),
) {
    val name = message.name.ifEmpty { stringResource(R.string.you) }
    if (follows) Box(Modifier.width(38.dp)) else Portrait(name, name.length + name.sumOf { it.code }, 38.dp, message.face)
    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
        if (!follows) {
            Row(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Words(name, Modifier.weight(1f, fill = false), weight = FontWeight.Bold, lines = 1)
                Words(moment(message.at), color = Dark.muted, size = 12, lines = 1)
                if (message.isEdited) Words(stringResource(R.string.edited), color = Dark.muted, size = 12, lines = 1)
            }
        }
        message.quote?.let { Quoted(it) }
        if (message.text.isNotEmpty()) {
            Marked(message)
        }
        if (follows && message.isEdited) Words(stringResource(R.string.edited), color = Dark.muted, size = 12, lines = 1)
        for (file in message.files) Attached(file, message.isMine, onTake, onHold, onSee)
    }
}
