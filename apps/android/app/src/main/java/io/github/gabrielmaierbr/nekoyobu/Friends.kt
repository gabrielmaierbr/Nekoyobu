package io.github.gabrielmaierbr.nekoyobu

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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private val shape = RoundedCornerShape(14.dp)
private val amber = Color(0xFFFFD60A)

fun moodColor(mood: String?) = when (mood) {
    null, "invisivel" -> Dark.muted
    "ausente" -> Color(0xFFF5A623)
    "ocupado" -> Dark.danger
    else -> Dark.success
}

/** O quadrado de alguém, com a cor de como está. */
@Composable
private fun Face(friend: Friend, index: Int, size: Dp = 46.dp) = Box(Modifier.size(size)) {
    Portrait(friend.name, index + 1, size, friend.face)
    if (friend.bond == "friends") MoodMark(friend.mood, friend.onPhone, Modifier.align(Alignment.BottomEnd))
}

/** Como a pessoa está, em palavras. */
@Composable
private fun standing(friend: Friend) = when (friend.mood) {
    null -> stringResource(R.string.friend_away)
    "ausente" -> stringResource(R.string.mood_away)
    "ocupado" -> stringResource(R.string.mood_busy)
    else -> stringResource(R.string.friend_here)
}

/** A hora, de hoje. De antes, a data inteira também. */
@Composable
fun moment(at: Long): String {
    val date = Date(at * 1000)
    val form = if (DateUtils.isToday(date.time)) "HH:mm" else "dd/MM/yyyy - HH:mm"
    return remember(at, form) { SimpleDateFormat(form, Locale.ROOT).format(date) }
}

/** Em que parte da lista a pessoa fica. */
private fun part(friend: Friend) = when {
    friend.bond == "wants" -> R.string.friends_want
    friend.bond == "asked" -> R.string.friends_asked
    friend.mood != null -> R.string.friend_here
    else -> R.string.friend_away
}

private val PARTS = listOf(R.string.friends_want, R.string.friend_here, R.string.friend_away, R.string.friends_asked)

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
        for (part in PARTS) {
            val here = friends.withIndex().filter { part(it.value) == part }
            if (here.isEmpty()) continue
            Words(
                "${stringResource(part)} · ${here.size}",
                Modifier.padding(top = 6.dp),
                color = if (part == R.string.friends_want) Dark.accent else Dark.muted,
                size = 13,
                weight = FontWeight.SemiBold,
                lines = 1,
            )
            for ((index, friend) in here) Friendly(friend, index, onTalk, onAnswer)
        }
    }
}

@Composable
private fun Friendly(friend: Friend, index: Int, onTalk: (Friend) -> Unit, onAnswer: (Friend, Boolean) -> Unit) =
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
                friend.mood == null -> standing(friend)
                else -> friend.about.ifEmpty { standing(friend) }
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

/** Quantas mensagens há por ler, em amarelo. */
@Composable
fun Unread(count: Int) = Box(
    Modifier.background(amber, RoundedCornerShape(7.dp)).padding(horizontal = 7.dp, vertical = 2.dp),
) { Words(if (count > 999) "999+" else "$count", size = 12, weight = FontWeight.Bold, color = Color.Black) }

/** A conversa com um amigo. As mais novas ficam embaixo. */
@Composable
fun Talk(
    friend: Friend,
    index: Int,
    lines: List<Said>,
    trouble: String?,
    onSay: (String, List<Picked>) -> Unit,
    onTake: (String) -> Unit,
    onCall: () -> Unit,
    onTrust: (Boolean) -> Unit,
    onRemove: () -> Unit,
    onBlock: () -> Unit,
    onAccuse: ((Set<Long>, String) -> Unit)?,
    onBack: () -> Unit,
) {
    var accuses by remember { mutableStateOf(false) }
    var seen by rememberSaveable { mutableStateOf<String?>(null) }
    var removes by remember { mutableStateOf(false) }
    var blocks by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    var trusts by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top(
            friend.name,
            onBack,
            about = { Words(standing(friend), size = 13, color = moodColor(friend.mood), lines = 1) },
            face = { Face(friend, index, 38.dp) },
        ) {
            if (friend.mood != null) Mark(Icons.phone, stringResource(R.string.call), Dark.success, onCall)
            Mark(Icons.more, stringResource(R.string.more)) { more = true }
        }
        val list = rememberLazyListState()
        val all = remember(lines) { lines.asReversed() }
        val keys = remember(lines) { keysOf(lines).asReversed() }
        Follows(list, keys.firstOrNull())
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth(),
            list,
            contentPadding = PaddingValues(14.dp),
            reverseLayout = true,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            itemsIndexed(all, key = { at, _ -> keys[at] }) { _, line -> Box(moves().fillMaxWidth()) { Bubble(line, onTake) { seen = it.key } } }
        }
        Line()
        if (trouble != null) Words(trouble, Modifier.padding(horizontal = 14.dp, vertical = 6.dp), color = Dark.danger, size = 14)
        Unfold(friend.needsTrust.takeIf { it }) {
            Press(stringResource(R.string.trust_go), Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 8.dp), Icons.check) { trusts = true }
        }
        // Um arquivo vai direto de um para o outro: só com os dois aqui.
        Writer(friend.code, friend.mood != null, 0, isSending = false, onSend = onSay)
    }
    lines.firstNotNullOfOrNull { line -> line.file?.takeIf { it.key == seen } }?.let { Viewer(it, onTake) { seen = null } }
    if (more) {
        Sheet({ more = false }) {
            Column(Modifier.fillMaxWidth()) {
                Choice(Icons.check, stringResource(if (friend.isTrusted) R.string.trust_stop else R.string.trust_go)) {
                    more = false
                    if (friend.isTrusted) onTrust(false) else trusts = true
                }
                Choice(Icons.trash, stringResource(R.string.unfriend)) {
                    more = false
                    removes = true
                }
                if (onAccuse != null) {
                    Choice(Icons.flag, stringResource(R.string.accuse), Dark.danger) {
                        more = false
                        accuses = true
                    }
                }
                Choice(Icons.block, stringResource(R.string.block), Dark.danger) {
                    more = false
                    blocks = true
                }
            }
        }
    }
    if (accuses && onAccuse != null) {
        val said = lines.filter { !it.isMine }.map { Accused(it.at, it.at, it.text.ifEmpty { it.file?.name.orEmpty() }) }
        Accusing(friend.name, said, null, R.string.accuse_friend_around, { accuses = false }) { marked, reason ->
            accuses = false
            onAccuse(marked, reason)
        }
    }
    if (blocks) Blocking(friend.name, { blocks = false }, onBlock)
    if (trusts) {
        Trusting(friend.name, { trusts = false }) {
            trusts = false
            onTrust(true)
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

/** Confiando um no outro, a conversa vai direto, e cada um pode ver o endereço do outro. Diz isso todas as vezes. */
@Composable
fun Trusting(name: String, onNo: () -> Unit, onYes: () -> Unit) = Sure(
    stringResource(R.string.trust_title, name),
    stringResource(R.string.trust_text),
    stringResource(R.string.trust_yes),
    onNo,
    onYes,
)

@Composable
private fun Bubble(line: Said, onTake: (String) -> Unit, onSee: (Attachment) -> Unit) {
    val at = moment(line.at)
    Box(Modifier.fillMaxWidth(), if (line.isMine) Alignment.CenterEnd else Alignment.CenterStart) {
        if (line.file != null) {
            Column(
                Modifier.widthIn(max = 300.dp),
                Arrangement.spacedBy(2.dp),
                if (line.isMine) Alignment.End else Alignment.Start,
            ) {
                Attached(line.file, line.isMine, onTake, onSee = onSee)
                Words(at, color = Dark.muted, size = 11)
            }
            return@Box
        }
        Column(
            Modifier.widthIn(max = 300.dp)
                .background(if (line.isMine) Dark.accent.copy(alpha = .2f) else Dark.elevated, RoundedCornerShape(12.dp))
                .padding(horizontal = 12.dp, vertical = 8.dp),
            Arrangement.spacedBy(2.dp),
        ) {
            Words(line.text, size = 15, color = if (line.isWaiting) Dark.secondary else Dark.text)
            Words(at, color = Dark.muted, size = 11)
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
