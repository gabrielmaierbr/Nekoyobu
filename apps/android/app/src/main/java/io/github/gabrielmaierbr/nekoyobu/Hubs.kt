package io.github.gabrielmaierbr.nekoyobu

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

private val shape = RoundedCornerShape(14.dp)

/** Como está a ligação com um servidor, e a cor disso. */
@Composable
private fun standing(hub: Hub): Pair<String, Color> = when (hub.standing) {
    "open" -> stringResource(R.string.hub_online, hub.online) to Dark.success
    "waiting" -> stringResource(R.string.hub_waiting) to Dark.warning
    "guarded" -> stringResource(R.string.hub_guarded) to Dark.warning
    "lost" -> stringResource(R.string.hub_lost) to Dark.warning
    "absent" -> stringResource(R.string.hub_absent) to Dark.warning
    "no_path" -> stringResource(R.string.hub_no_path) to Dark.warning
    "offline" -> stringResource(R.string.offline) to Dark.warning
    "refused" -> stringResource(R.string.hub_refused) to Dark.danger
    else -> stringResource(R.string.connecting) to Dark.muted
}

/** O início: os servidores da conta. */
@Composable
fun HubList(hubs: List<Hub>, trouble: String?, onPaste: () -> String?, onEnter: (String) -> Unit, onOpen: (Int) -> Unit) {
    var enters by rememberSaveable { mutableStateOf(false) }
    HubRows(hubs, onNew = { enters = true }, onOpen)
    if (enters) Entering(trouble, onPaste, onNo = { enters = false }, onEnter)
}

/** O endereço ou o código de um servidor, com ou sem o convite dele. */
@Composable
private fun Entering(trouble: String?, onPaste: () -> String?, onNo: () -> Unit, onEnter: (String) -> Unit) {
    var place by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.hub_enter), size = 19, weight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Field(stringResource(R.string.hub_place), place) { place = it }
                Press(stringResource(R.string.paste), Modifier.fillMaxWidth()) { onPaste()?.let { place = it } }
                if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            }
        },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(stringResource(R.string.join), kind = Kind.Main, enabled = place.isNotBlank()) { onEnter(place) }
        },
    )
}

@Composable
private fun HubRows(hubs: List<Hub>, onNew: () -> Unit, onOpen: (Int) -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
    Arrangement.spacedBy(10.dp),
) {
    Row(Modifier.padding(bottom = 6.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Image(painterResource(R.drawable.symbol), null, Modifier.size(34.dp))
        Words("Nekoyobu", size = 21, weight = FontWeight.Bold)
    }
    Words(stringResource(R.string.hubs), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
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
            Portrait(name, index + 1, 46.dp, hub.image)
            Column(Modifier.weight(1f)) {
                Words(name, weight = FontWeight.Bold, size = 16, lines = 1)
                Words(words, color = color, size = 13, lines = 1)
            }
            val talking = hub.groups.sumOf { group -> group.rooms.sumOf { it.people.size } }
            if (talking > 0) {
                Icon(Icons.sound, null, Modifier.size(17.dp), Dark.success)
                Words("$talking", color = Dark.success, size = 14, weight = FontWeight.SemiBold)
            }
            if (hub.unread > 0) Unread(hub.unread)
        }
    }
    Press(stringResource(R.string.hub_enter), Modifier.fillMaxWidth(), Icons.plus, onPress = onNew)
}

/** Dentro de um servidor: os canais, e quem está nos de voz. */
@Composable
fun HubPage(
    hub: Hub,
    trouble: String?,
    onRoom: (Room) -> Unit,
    onUnlock: (Room, String) -> Unit,
    onProve: (String) -> Unit,
    onAgree: () -> Unit,
    onQuit: () -> Unit,
    onManage: () -> Unit,
    onMake: (String, String) -> Unit,
    onBack: () -> Unit,
) {
    var makes by remember { mutableStateOf(false) }
    // As salas que já havia quando pedi a minha: a que aparecer depois é ela, e já se abre.
    var before by remember { mutableStateOf<Set<Long>?>(null) }
    val passing = hub.groups.flatMap { it.rooms }.filter { it.isPassing }
    LaunchedEffect(passing.map { it.id }, before) {
        val mine = before?.let { old -> passing.find { it.canClose && it.id !in old } } ?: return@LaunchedEffect
        before = null
        onRoom(mine)
    }
    var quits by remember { mutableStateOf(false) }
    var locked by remember { mutableStateOf<Room?>(null) }
    Column(Modifier.fillMaxSize().imePadding()) {
        val name = hub.name.ifEmpty { "Nekoyobu" }
        Top(name, onBack) {
            if (hub.canOpenRoom) Mark(Icons.plus, stringResource(R.string.room_open)) { makes = true }
            if (hub.canManage) Mark(Icons.gear, stringResource(R.string.manage), onPress = onManage)
            if (!hub.isMine) Mark(Icons.exit, stringResource(R.string.hub_leave), Dark.muted) { quits = true }
        }
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            Arrangement.spacedBy(9.dp),
        ) {
            picture(hub.banner)?.let {
                Image(it, null, Modifier.fillMaxWidth().aspectRatio(3f).clip(shape), contentScale = ContentScale.Crop)
            }
            val (words, color) = standing(hub)
            Row(Modifier, Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
                Portrait(name, 1, 40.dp, hub.image)
                Words(words, color = color, size = 14)
            }
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            if (hub.standing == "guarded") Prove(onProve)
            hub.order?.let { Order(it, onAgree) }
            hub.groups.forEach { group ->
                Words(
                    group.name ?: stringResource(if (group.isText) R.string.texts else R.string.voice),
                    Modifier.padding(top = 8.dp),
                    color = Dark.muted,
                    size = 13,
                    weight = FontWeight.SemiBold,
                    lines = 1,
                )
                group.rooms.forEach { room ->
                    Channel(room, hub.isOpen) { if (room.isLocked) locked = room else onRoom(room) }
                }
            }
        }
    }
    if (quits) {
        AlertDialog(
            onDismissRequest = { quits = false },
            containerColor = Dark.surface,
            shape = RoundedCornerShape(16.dp),
            title = { Words(stringResource(R.string.hub_leave_title, hub.name), size = 19, weight = FontWeight.Bold) },
            dismissButton = { Press(stringResource(R.string.cancel)) { quits = false } },
            confirmButton = {
                Press(stringResource(R.string.leave), kind = Kind.Danger) {
                    quits = false
                    onQuit()
                }
            },
        )
    }
    if (makes) {
        Making({ makes = false }) { name, pin ->
            makes = false
            before = passing.map { it.id }.toSet()
            onMake(name, pin)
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
private fun Channel(room: Room, isOpen: Boolean, onPress: () -> Unit) = Column(
    Modifier.fillMaxWidth().clip(shape).background(Dark.surface)
        .border(BorderStroke(2.dp, if (room.isHere) Dark.success else Dark.edge), shape)
        .clickable(isOpen, role = Role.Button, onClick = onPress),
) {
    Box(Modifier.fillMaxWidth()) {
        Behind(room.banner, Modifier.matchParentSize())
        Row(
            Modifier.fillMaxWidth().heightIn(min = if (room.banner == null) 48.dp else 64.dp)
                .padding(horizontal = 14.dp, vertical = 11.dp),
            Arrangement.spacedBy(10.dp),
            Alignment.CenterVertically,
        ) {
            val icon = when {
                room.isLocked -> Icons.lock
                room.isText -> Icons.text
                else -> Icons.sound
            }
            val color = if (room.banner == null) Dark.secondary else Dark.text
            Icon(icon, null, Modifier.size(19.dp), color)
            Words(room.name, Modifier.weight(1f), weight = FontWeight.SemiBold, size = 16, lines = 1)
            if (room.isPassing) Icon(Icons.clock, null, Modifier.size(16.dp), Dark.muted)
            if (room.unread > 0) Unread(room.unread)
            // Toca música ali agora.
            room.player?.let {
                Box(Modifier.border(BorderStroke(2.dp, Dark.success), RoundedCornerShape(11.dp))) {
                    Portrait(it.name, 1, 28.dp, it.face)
                }
            }
        }
    }
    if (room.people.isNotEmpty()) {
        Column(
            Modifier.padding(start = 14.dp, end = 14.dp, top = if (room.banner == null) 0.dp else 10.dp, bottom = 12.dp),
            Arrangement.spacedBy(8.dp),
        ) { room.people.forEachIndexed { index, one -> InVoice(one, index, room.isHere) } }
    }
}

/** Quem está em um canal de voz. `isHere`: a minha voz sai deste celular. */
@Composable
private fun InVoice(one: Talker, index: Int, isHere: Boolean) {
    val isElsewhere = one.isMe && !isHere
    val row = Modifier.padding(start = 21.dp).fillMaxWidth()
    Row(
        if (isElsewhere) row.background(Dark.accent.copy(alpha = .13f), RoundedCornerShape(9.dp)).padding(8.dp) else row.padding(horizontal = 8.dp),
        Arrangement.spacedBy(9.dp),
        Alignment.CenterVertically,
    ) {
        Portrait(one.name, index + 1, 28.dp, one.face)
        Column(Modifier.weight(1f)) {
            val color = if (one.isMe) Dark.text else Dark.secondary
            Words(one.name, size = 14, color = color, weight = if (one.isMe) FontWeight.SemiBold else FontWeight.Normal, lines = 1)
            if (isElsewhere) Words(stringResource(R.string.other_device), size = 12, color = Dark.accent, lines = 1)
        }
        if (one.shares) Icon(Icons.screen, null, Modifier.size(16.dp), Dark.accent)
        when {
            one.deafened -> Icon(Icons.headphonesOff, null, Modifier.size(16.dp), Dark.danger)
            one.muted -> Icon(Icons.micOff, null, Modifier.size(16.dp), Dark.hushed)
        }
        if (isElsewhere) Icon(Icons.devices, stringResource(R.string.other_device), Modifier.size(19.dp), Dark.accent)
    }
}

/** As regras de quem cuida do servidor. Sem aceitá-las, ele não deixa escrever nem falar. */
@Composable
private fun Order(text: String, onAgree: () -> Unit) = Column(
    Modifier.fillMaxWidth().background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.accent), shape).padding(14.dp),
    Arrangement.spacedBy(10.dp),
) {
    Words(stringResource(R.string.order), weight = FontWeight.Bold, size = 16)
    Words(text, color = Dark.secondary, size = 14)
    Press(stringResource(R.string.order_accept), Modifier.fillMaxWidth(), Icons.check, Kind.Main, onPress = onAgree)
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

/** Uma sala de voz minha, aberta ou com PIN. */
@Composable
private fun Making(onNo: () -> Unit, onMake: (String, String) -> Unit) {
    var name by rememberSaveable { mutableStateOf("") }
    var pin by rememberSaveable { mutableStateOf("") }
    val isPin = pin.isBlank() || pin.trim().length >= 4
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.room_open), size = 19, weight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Field(stringResource(R.string.called), name) { name = it.take(32) }
                Field(stringResource(R.string.room_pin_field), pin) { pin = it.take(32) }
                Words(stringResource(R.string.room_idle), color = Dark.muted, size = 14)
            }
        },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(stringResource(R.string.create_room), kind = Kind.Main, enabled = name.isNotBlank() && isPin) {
                onMake(name.trim(), pin.trim())
            }
        },
    )
}

@Composable
fun Pin(name: String, trouble: String? = null, onNo: () -> Unit, onPin: (String) -> Unit) {
    var pin by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(name, size = 19, weight = FontWeight.Bold, lines = 1) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Field("PIN", pin) { pin = it.take(12) }
                if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            }
        },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(stringResource(R.string.open), kind = Kind.Main, enabled = pin.isNotBlank()) { onPin(pin.trim()) }
        },
    )
}

enum class Tab { Start, Friends, Rooms, Me }

/** Quantas há por ler, no canto de um ícone. O contorno o separa do desenho. */
@Composable
private fun Corner(count: Int) = Box(
    Modifier.background(Dark.subtle, RoundedCornerShape(8.dp)).padding(2.dp).background(Color(0xFFFFD60A), RoundedCornerShape(6.dp))
        .padding(horizontal = 4.dp),
) { Words(if (count > 99) "99+" else "$count", size = 10, weight = FontWeight.Bold, color = Color.Black, lines = 1) }

/** Ao alcance do dedão. */
@Composable
fun Tabs(now: Tab, unread: Map<Tab, Int>, onPick: (Tab) -> Unit) = Column {
    Line()
    Row(Modifier.fillMaxWidth().background(Dark.subtle)) {
        val all = listOf(
            Triple(Tab.Start, Icons.home, R.string.tab_start),
            Triple(Tab.Friends, Icons.friends, R.string.friends),
            Triple(Tab.Rooms, Icons.enter, R.string.rooms),
            Triple(Tab.Me, Icons.person, R.string.tab_me),
        )
        for ((tab, icon, label) in all) {
            val color by animateColorAsState(if (tab == now) Dark.accent else Dark.muted, tween(PACE), label = "aba")
            Column(
                Modifier.weight(1f).height(60.dp).clickable(role = Role.Tab) { onPick(tab) },
                Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                // O número fica por cima do canto do ícone, e não o empurra para o lado.
                Box(contentAlignment = Alignment.Center) {
                    Icon(icon, null, Modifier.size(22.dp), color)
                    unread[tab]?.takeIf { it > 0 }?.let {
                        Box(Modifier.align(Alignment.TopEnd).wrapContentSize(unbounded = true).offset(13.dp, (-8).dp)) { Corner(it) }
                    }
                }
                Words(stringResource(label), color = color, size = 12, weight = FontWeight.SemiBold, lines = 1)
            }
        }
    }
}
