package io.github.gabrielmaierbr.nekoyobu

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

private val shape = RoundedCornerShape(14.dp)

/** Como está a ligação com um servidor, e a cor disso. */
@Composable
private fun standing(hub: Hub): Pair<String, Color> = when (hub.standing) {
    "open" -> stringResource(R.string.hub_online, hub.online) to Dark.success
    "waiting" -> stringResource(R.string.hub_waiting) to Dark.secondary
    "guarded" -> stringResource(R.string.hub_guarded) to Dark.secondary
    "lost" -> stringResource(R.string.hub_lost) to Dark.muted
    "absent" -> stringResource(R.string.hub_absent) to Dark.muted
    "no_path" -> stringResource(R.string.hub_no_path) to Dark.danger
    "offline" -> stringResource(R.string.offline) to Dark.danger
    "refused" -> stringResource(R.string.hub_refused) to Dark.danger
    else -> stringResource(R.string.connecting) to Dark.muted
}

/** Os servidores da conta. */
@Composable
fun HubList(hubs: List<Hub>, onOpen: (Int) -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
    Arrangement.spacedBy(10.dp),
) {
    Words(stringResource(R.string.hubs), size = 22, weight = FontWeight.Bold)
    if (hubs.isEmpty()) Words(stringResource(R.string.no_hubs), color = Dark.muted)
    hubs.forEachIndexed { index, hub ->
        val name = hub.name.ifEmpty { "Nekoyobu" }
        val (words, color) = standing(hub)
        Row(
            Modifier.fillMaxWidth().clip(shape).background(Dark.surface)
                .border(BorderStroke(2.dp, Dark.edge), shape)
                .clickable(role = Role.Button) { onOpen(index) }.padding(12.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            Avatar(name, index + 1, 46.dp)
            Column(Modifier.weight(1f)) {
                Words(name, weight = FontWeight.Bold, size = 16, lines = 1)
                Words(words, color = color, size = 13, lines = 1)
            }
            val talking = hub.groups.sumOf { group -> group.rooms.sumOf { it.people.size } }
            if (talking > 0) {
                Icon(Icons.sound, null, Modifier.size(17.dp), Dark.success)
                Words("$talking", color = Dark.success, size = 14, weight = FontWeight.SemiBold)
            }
        }
    }
}

/** Dentro de um servidor: os canais de voz, e quem está em cada um. */
@Composable
fun HubPage(
    hub: Hub,
    trouble: String?,
    onSit: (VoiceRoom) -> Unit,
    onUnlock: (VoiceRoom, String) -> Unit,
    onProve: (String) -> Unit,
    onBack: () -> Unit,
) {
    var locked by remember { mutableStateOf<VoiceRoom?>(null) }
    Column(Modifier.fillMaxSize().imePadding()) {
        Top(hub.name.ifEmpty { "Nekoyobu" }, onBack)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            Arrangement.spacedBy(9.dp),
        ) {
            val (words, color) = standing(hub)
            Words(words, color = color, size = 14)
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            if (hub.standing == "guarded") Prove(onProve)
            hub.groups.forEach { group ->
                Words(
                    group.name ?: stringResource(R.string.voice),
                    Modifier.padding(top = 8.dp),
                    color = Dark.muted,
                    size = 13,
                    weight = FontWeight.SemiBold,
                    lines = 1,
                )
                group.rooms.forEach { room ->
                    Room(room, hub.isOpen) { if (room.isLocked) locked = room else onSit(room) }
                }
            }
        }
    }
    locked?.let { room ->
        Pin(room.name, onNo = { locked = null }) {
            locked = null
            onUnlock(room, it)
        }
    }
}

@Composable
private fun Room(room: VoiceRoom, isOpen: Boolean, onPress: () -> Unit) = Column(
    Modifier.fillMaxWidth().clip(shape).background(Dark.surface)
        .border(BorderStroke(2.dp, if (room.isHere) Dark.success else Dark.edge), shape)
        .clickable(isOpen, role = Role.Button, onClick = onPress).padding(horizontal = 14.dp, vertical = 12.dp),
    Arrangement.spacedBy(9.dp),
) {
    Row(Modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Icon(if (room.isLocked) Icons.lock else Icons.sound, null, Modifier.size(19.dp), Dark.secondary)
        Words(room.name, Modifier.weight(1f), weight = FontWeight.SemiBold, size = 16, lines = 1)
    }
    room.people.forEachIndexed { index, one ->
        Row(
            Modifier.padding(start = 29.dp),
            Arrangement.spacedBy(9.dp),
            Alignment.CenterVertically,
        ) {
            Avatar(one.name, index + 1, 26.dp)
            Words(one.name, Modifier.weight(1f), size = 14, color = Dark.secondary, lines = 1)
            if (one.shares) Icon(Icons.screen, null, Modifier.size(16.dp), Dark.accent)
            when {
                one.deafened -> Icon(Icons.headphonesOff, null, Modifier.size(16.dp), Dark.danger)
                one.muted -> Icon(Icons.micOff, null, Modifier.size(16.dp), Dark.hushed)
            }
        }
    }
}

/** O código da segunda verificação. */
@Composable
private fun Prove(onProve: (String) -> Unit) {
    var code by rememberSaveable { mutableStateOf("") }
    Field(stringResource(R.string.guard_code), code) { code = it }
    Press(stringResource(R.string.open), Modifier.fillMaxWidth(), kind = Kind.Main, enabled = code.isNotBlank()) {
        onProve(code.trim())
    }
}

@Composable
private fun Pin(name: String, onNo: () -> Unit, onPin: (String) -> Unit) {
    var pin by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(name, size = 19, weight = FontWeight.Bold, lines = 1) },
        text = { Field("PIN", pin) { pin = it.take(12) } },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(stringResource(R.string.open), kind = Kind.Main, enabled = pin.isNotBlank()) { onPin(pin.trim()) }
        },
    )
}

enum class Tab { Start, Friends, Hubs, Me }

/** Ao alcance do dedão. */
@Composable
fun Tabs(now: Tab, unread: Int, onPick: (Tab) -> Unit) = Column {
    Line()
    Row(Modifier.fillMaxWidth().background(Dark.subtle)) {
        val all = listOf(
            Triple(Tab.Start, Icons.home, R.string.tab_start),
            Triple(Tab.Friends, Icons.friends, R.string.friends),
            Triple(Tab.Hubs, Icons.servers, R.string.hubs),
            Triple(Tab.Me, Icons.person, R.string.tab_me),
        )
        for ((tab, icon, label) in all) {
            val color = if (tab == now) Dark.accent else Dark.muted
            Column(
                Modifier.weight(1f).height(60.dp).clickable(role = Role.Tab) { onPick(tab) },
                Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                Row(Modifier, Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
                    Icon(icon, null, Modifier.size(22.dp), color)
                    if (tab == Tab.Friends && unread > 0) Unread(unread)
                }
                Words(stringResource(label), color = color, size = 12, weight = FontWeight.SemiBold, lines = 1)
            }
        }
    }
}
