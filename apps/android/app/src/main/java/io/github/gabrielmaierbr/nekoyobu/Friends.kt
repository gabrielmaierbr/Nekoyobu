package io.github.gabrielmaierbr.nekoyobu

import android.text.format.DateFormat
import android.text.format.DateUtils
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.util.Date

private val shape = RoundedCornerShape(14.dp)
private val amber = Color(0xFFFFD60A)

private fun moodColor(mood: String?) = when (mood) {
    null -> Dark.muted
    "ausente" -> Color(0xFFF5A623)
    "ocupado" -> Dark.danger
    else -> Dark.success
}

/** O quadrado de alguém, com a cor de como está. */
@Composable
private fun Face(friend: Friend, index: Int) = Box(Modifier.size(46.dp)) {
    Avatar(friend.name, index + 1, 46.dp)
    if (friend.bond == "friends") {
        Box(
            Modifier.align(Alignment.BottomEnd).size(14.dp).background(Dark.surface, RoundedCornerShape(5.dp))
                .padding(2.dp).background(moodColor(friend.mood), RoundedCornerShape(3.dp)),
        )
    }
}

@Composable
fun FriendList(
    friends: List<Friend>,
    trouble: String?,
    onTalk: (Friend) -> Unit,
    onAdd: (String) -> Unit,
    onAnswer: (Friend, Boolean) -> Unit,
) {
    var typed by rememberSaveable { mutableStateOf("") }
    Column(
        Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(16.dp),
        Arrangement.spacedBy(10.dp),
    ) {
        Words(stringResource(R.string.friends), size = 22, weight = FontWeight.Bold)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(9.dp)) {
            Box(Modifier.weight(1f)) { Field(stringResource(R.string.friend_id), typed) { typed = it } }
            Press(stringResource(R.string.friend_add), kind = Kind.Main, enabled = typed.isNotBlank()) {
                onAdd(typed)
                typed = ""
            }
        }
        if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
        if (friends.isEmpty()) Words(stringResource(R.string.no_friends), color = Dark.muted)
        friends.forEachIndexed { index, friend ->
            Row(
                Modifier.fillMaxWidth().clip(shape).background(Dark.surface)
                    .border(BorderStroke(2.dp, if (friend.bond == "wants") Dark.accent else Dark.edge), shape)
                    .clickable(friend.bond == "friends", role = Role.Button) { onTalk(friend) }.padding(12.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Face(friend, index)
                Column(Modifier.weight(1f)) {
                    Words(friend.name, weight = FontWeight.Bold, size = 16, lines = 1)
                    val about = when {
                        friend.bond == "wants" -> stringResource(R.string.friend_wants)
                        friend.bond == "asked" -> stringResource(R.string.friend_asked)
                        friend.mood == null -> stringResource(R.string.friend_away)
                        else -> friend.about.ifEmpty { stringResource(R.string.friend_here) }
                    }
                    Words(about, color = Dark.muted, size = 13, lines = 1)
                }
                when {
                    friend.bond == "wants" -> {
                        Tool(Icons.close, stringResource(R.string.refuse), Modifier.size(46.dp)) { onAnswer(friend, false) }
                        Tool(Icons.check, stringResource(R.string.accept), Modifier.size(46.dp), Kind.Main) { onAnswer(friend, true) }
                    }
                    friend.bond == "asked" ->
                        Tool(Icons.close, stringResource(R.string.cancel), Modifier.size(46.dp)) { onAnswer(friend, false) }
                    friend.unread > 0 -> Unread(friend.unread)
                }
            }
        }
    }
}

/** Quantas mensagens há por ler, em amarelo. */
@Composable
fun Unread(count: Int) = Box(
    Modifier.background(amber, RoundedCornerShape(7.dp)).padding(horizontal = 7.dp, vertical = 2.dp),
) { Words(if (count > 999) "999+" else "$count", size = 12, weight = FontWeight.Bold, color = Color.Black) }

/** A conversa com um amigo. As mais novas ficam embaixo. */
@Composable
fun Talk(friend: Friend, lines: List<Said>, onSay: (String) -> Unit, onRemove: () -> Unit, onBack: () -> Unit) {
    var typed by rememberSaveable(friend.code) { mutableStateOf("") }
    var removes by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top(friend.name, onBack, onMore = { removes = true })
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(14.dp),
            reverseLayout = true,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items(lines.asReversed()) { Bubble(it) }
        }
        Line()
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
    }
    if (removes) {
        AlertDialog(
            onDismissRequest = { removes = false },
            containerColor = Dark.surface,
            shape = RoundedCornerShape(16.dp),
            title = { Words(stringResource(R.string.unfriend_title, friend.name), size = 19, weight = FontWeight.Bold) },
            dismissButton = { Press(stringResource(R.string.cancel)) { removes = false } },
            confirmButton = { Press(stringResource(R.string.unfriend), kind = Kind.Danger, onPress = onRemove) },
        )
    }
}

@Composable
private fun Bubble(line: Said) {
    val context = LocalContext.current
    val date = Date(line.at * 1000)
    val time = DateFormat.getTimeFormat(context).format(date)
    val at = if (DateUtils.isToday(date.time)) time else "${DateFormat.getDateFormat(context).format(date)} $time"
    Box(Modifier.fillMaxWidth(), if (line.isMine) Alignment.CenterEnd else Alignment.CenterStart) {
        Column(
            Modifier.widthIn(max = 300.dp)
                .background(if (line.isMine) Dark.accent.copy(alpha = .2f) else Dark.elevated, RoundedCornerShape(12.dp))
                .padding(horizontal = 12.dp, vertical = 8.dp),
            Arrangement.spacedBy(2.dp),
        ) {
            Words(line.text, size = 15)
            Words(if (line.isWaiting) stringResource(R.string.waits) else at, color = Dark.muted, size = 11)
        }
    }
}

/** Um amigo me chama: por cima do que estiver na tela. */
@Composable
fun Ringing(ring: Ring, onAnswer: (Boolean) -> Unit) = Column(
    Modifier.fillMaxWidth().padding(12.dp).background(Dark.surface, shape)
        .border(BorderStroke(2.dp, Dark.accent), shape).padding(14.dp),
    Arrangement.spacedBy(12.dp),
) {
    Row(Modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Avatar(ring.name, 1, 46.dp)
        Column {
            Words(ring.name, weight = FontWeight.Bold, size = 17, lines = 1)
            Words(stringResource(R.string.calls_you), color = Dark.secondary, size = 13, lines = 1)
        }
    }
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
        Press(stringResource(R.string.refuse), Modifier.weight(1f)) { onAnswer(false) }
        Press(stringResource(R.string.accept), Modifier.weight(1f), Icons.enter, Kind.Main) { onAnswer(true) }
    }
}
