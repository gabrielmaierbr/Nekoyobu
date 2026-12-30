package io.github.gabrielmaierbr.nekoyobu

import android.text.format.Formatter
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** Mensagens da mesma pessoa, uma logo depois da outra, ficam sob um nome só. */
private const val TOGETHER = 420L

/** Um canal de texto. As mais novas ficam embaixo. */
@Composable
fun HubTalk(talk: TextTalk, trouble: String?, onSay: (String) -> Unit, onOlder: () -> Unit, onBack: () -> Unit) {
    var typed by rememberSaveable { mutableStateOf("") }
    val list = rememberLazyListState()
    val messages = remember(talk.messages) { talk.messages.asReversed() }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top("# ${talk.name}", onBack)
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
                    Message(message, follows)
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
            Row(
                Modifier.fillMaxWidth().background(Dark.subtle).padding(10.dp),
                Arrangement.spacedBy(9.dp),
            ) {
                Box(Modifier.weight(1f)) { Field(stringResource(R.string.write), typed) { typed = it } }
                Tool(Icons.send, stringResource(R.string.send), Modifier.size(50.dp), Kind.Main) {
                    if (typed.isNotBlank()) onSay(typed)
                    typed = ""
                }
            }
        } else {
            Words(stringResource(R.string.only_reads), Modifier.fillMaxWidth().padding(16.dp), color = Dark.muted, size = 14)
        }
    }
}

@Composable
private fun Message(message: Message, follows: Boolean) = Row(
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
        for (file in message.files) Attached(file)
    }
}

@Composable
private fun Attached(file: Attachment) {
    val shape = RoundedCornerShape(10.dp)
    val picture = picture(file.picture)
    if (file.isPicture && picture != null) {
        Image(
            picture,
            file.name,
            Modifier.fillMaxWidth(.9f).heightIn(max = 260.dp).clip(shape),
            alignment = Alignment.TopStart,
            contentScale = ContentScale.Fit,
        )
        return
    }
    Row(
        Modifier.background(Dark.elevated, shape).padding(horizontal = 12.dp, vertical = 9.dp),
        Arrangement.spacedBy(9.dp),
        Alignment.CenterVertically,
    ) {
        Words(file.name, Modifier.weight(1f, fill = false), size = 14, lines = 1)
        Words(Formatter.formatShortFileSize(LocalContext.current, file.size), color = Dark.muted, size = 12, lines = 1)
    }
}
