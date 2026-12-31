package io.github.gabrielmaierbr.nekoyobu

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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** A conversa de uma sala por convite. Acaba com a chamada. */
@Composable
fun RoomChat(
    room: String,
    lines: List<Said>,
    canAttach: Boolean,
    canBlock: Boolean,
    trouble: String?,
    onSay: (String, List<Picked>) -> Unit,
    onTake: (String) -> Unit,
    onBlock: (String, String) -> Unit,
    onBack: () -> Unit,
) {
    var seen by rememberSaveable { mutableStateOf<String?>(null) }
    var blocks by remember { mutableStateOf<Said?>(null) }
    val list = rememberLazyListState()
    val all = remember(lines) { lines.asReversed() }
    val keys = remember(lines) { keysOf(lines).asReversed() }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top(room.ifEmpty { "Nekoyobu" }, onBack)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(14.dp), reverseLayout = true) {
                itemsIndexed(all, key = { at, _ -> keys[at] }) { at, line ->
                    val before = all.getOrNull(at + 1)
                    val follows = before != null && before.isMine == line.isMine && before.by == line.by &&
                        before.name == line.name && before.isPrivate == line.isPrivate && line.at - before.at < 420
                    Box(moves().fillMaxWidth()) {
                        RoomLine(line, follows, onTake, onHold = { if (canBlock && line.by != null) blocks = line }) { seen = it.key }
                    }
                }
            }
            if (all.isEmpty()) {
                Words(stringResource(R.string.no_messages), Modifier.align(Alignment.Center), color = Dark.muted)
            }
        }
        LaunchedEffect(lines.size) {
            if (lines.lastOrNull()?.isMine == true || list.firstVisibleItemIndex <= 2) list.animateScrollToItem(0)
        }
        Line()
        if (trouble != null) Words(trouble, Modifier.padding(horizontal = 14.dp, vertical = 6.dp), color = Dark.danger, size = 14)
        // Os arquivos vão direto de um para o outro: só com alguém aqui.
        Writer("sala", canAttach, 0, isSending = false, onSend = onSay)
    }
    lines.firstNotNullOfOrNull { line -> line.file?.takeIf { it.key == seen } }?.let { Viewer(it, onTake) { seen = null } }
    blocks?.let { line ->
        Blocking(line.name, { blocks = null }) {
            blocks = null
            onBlock(line.by.orEmpty(), line.name)
        }
    }
}

@Composable
private fun RoomLine(
    line: Said,
    follows: Boolean,
    onTake: (String) -> Unit,
    onHold: () -> Unit,
    onSee: (Attachment) -> Unit,
) = Row(
    Modifier.fillMaxWidth().combinedClickable(onLongClick = onHold) {}.padding(top = if (follows) 3.dp else 13.dp),
    Arrangement.spacedBy(11.dp),
) {
    val name = if (line.isMine) stringResource(R.string.you) else line.name
    if (follows) Box(Modifier.width(38.dp)) else Portrait(name, name.length + name.sumOf { it.code }, 38.dp, line.face)
    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
        if (!follows) {
            Row(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Words(name, Modifier.weight(1f, fill = false), weight = FontWeight.Bold, lines = 1)
                Words(moment(line.at), color = Dark.muted, size = 12, lines = 1)
                if (line.isPrivate) Words(stringResource(R.string.only_you), color = Dark.hushed, size = 12, lines = 1)
            }
        }
        if (line.text.isNotEmpty()) Words(line.text)
        line.file?.let { Attached(it, line.isMine, onTake, onSee = onSee) }
    }
}
