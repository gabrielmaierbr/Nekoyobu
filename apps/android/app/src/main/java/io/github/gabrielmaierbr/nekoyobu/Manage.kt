package io.github.gabrielmaierbr.nekoyobu

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private val shape = RoundedCornerShape(14.dp)

/** O que cabe no megafone, como em `Shout::MOST`. */
private const val MOST_SHOUT = 300

/** As cores dos cargos, na ordem de `grade_color`, no programa do computador. */
private val gradeColors = Dark.avatars.map { it.second } + listOf(Dark.accent, Color(0xFFFFB02E), Dark.danger)

private fun colorOf(badge: Badge) = gradeColors.getOrElse(badge.color) { Dark.secondary }

/** Os poderes de um cargo, e o nome de cada um. */
private val powers = listOf(
    "messages" to R.string.power_messages,
    "people" to R.string.power_people,
    "channels" to R.string.power_channels,
)

/** Uma parte de Gerenciar. Em `id`, a pessoa ou o cargo. */
private enum class Part { Menu, Members, One, Grades, Grade, Banned, Entry, Channels, Rules, Shout, Reports, Limits }

/** Gerenciar servidor. Só aparece a quem cuida de algo nele, e fecha se a pessoa deixar de cuidar. */
@Composable
fun ManagePage(desk: Desk, trouble: String?, onDo: (Deed) -> Unit, onBack: () -> Unit) {
    var part by rememberSaveable { mutableStateOf(Part.Menu) }
    var id by rememberSaveable { mutableStateOf("") }
    val back: () -> Unit = {
        when (part) {
            Part.Menu -> onBack()
            Part.One -> part = Part.Members
            Part.Grade -> part = Part.Grades
            else -> part = Part.Menu
        }
    }
    BackHandler(onBack = back)
    val one = desk.members.find { it.key == id }
    val grade = desk.grades.find { "${it.id}" == id }
    // Quem saiu do servidor, ou um cargo apagado, leva a página junto.
    val shown = when {
        part == Part.One && one == null -> Part.Members
        part == Part.Grade && grade == null -> Part.Grades
        else -> part
    }
    val title = when (shown) {
        Part.Menu -> stringResource(R.string.manage)
        Part.Members -> stringResource(R.string.members)
        Part.One -> one?.name.orEmpty()
        Part.Grades -> stringResource(R.string.grades)
        Part.Grade -> grade?.name.orEmpty()
        Part.Banned -> stringResource(R.string.banned)
        Part.Entry -> stringResource(R.string.invites)
        Part.Channels -> stringResource(R.string.channels)
        Part.Rules -> stringResource(R.string.order)
        Part.Shout -> stringResource(R.string.megaphone)
        Part.Reports -> stringResource(R.string.reports)
        Part.Limits -> stringResource(R.string.limits)
    }
    val depth = when (shown) {
        Part.Menu -> 0
        Part.One, Part.Grade -> 2
        else -> 1
    }
    // O que sai mostra a página como estava.
    Stage(Scene("$shown $id".takeIf { depth == 2 } ?: "$shown", depth, Sight(desk, title, one, grade))) { scene ->
        val (seen, name, person, role) = scene.now
        Parts(scene.key.substringBefore(' ').let(Part::valueOf), scene.key, seen, name, trouble, person, role, onDo, back) { to, which ->
            if (which != null) id = which
            part = to
        }
    }
}

/** O que uma parte mostra. */
private data class Sight(val desk: Desk, val title: String, val one: Human?, val grade: Badge?)

@Composable
private fun Parts(
    shown: Part,
    key: String,
    desk: Desk,
    title: String,
    trouble: String?,
    one: Human?,
    grade: Badge?,
    onDo: (Deed) -> Unit,
    back: () -> Unit,
    onGo: (Part, String?) -> Unit,
) {
    Column(Modifier.fillMaxSize().imePadding()) {
        Top(title, back)
        // Cada parte começa do alto.
        val scroll = remember(key) { androidx.compose.foundation.ScrollState(0) }
        Column(
            Modifier.fillMaxSize().verticalScroll(scroll).padding(16.dp),
            Arrangement.spacedBy(9.dp),
        ) {
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            when (shown) {
                Part.Menu -> Menu(desk, onDo) { onGo(it, null) }
                Part.Members -> People(desk) { onGo(Part.One, it) }
                Part.One -> one?.let { Person(desk, it, onDo) }
                Part.Grades -> Grades(desk, onDo) { onGo(Part.Grade, it) }
                Part.Grade -> grade?.let { GradeForm(it, onDo) }
                Part.Banned -> Banned(desk, onDo)
                Part.Entry -> Entry(desk, onDo)
                Part.Channels -> Channels(desk, onDo)
                Part.Rules -> Rules(desk, onDo)
                Part.Shout -> Megaphone(desk, onDo)
                Part.Reports -> Reports(desk, onDo)
                Part.Limits -> Limits(desk, onDo)
            }
        }
    }
}

@Composable
private fun Head(label: String) =
    Words(label, Modifier.padding(top = 8.dp), color = Dark.muted, size = 13, weight = FontWeight.SemiBold, lines = 1)

/** Várias linhas em uma caixa só. */
@Composable
private fun Rows(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxWidth().clip(shape).background(Dark.surface).border(BorderStroke(2.dp, Dark.edge), shape),
    content = content,
)

/** Uma linha que leva a outra página. */
@Composable
private fun Go(icon: ImageVector, label: String, about: String = "", count: Int = 0, onPress: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onPress).heightIn(min = 54.dp).padding(horizontal = 14.dp),
    Arrangement.spacedBy(13.dp),
    Alignment.CenterVertically,
) {
    Icon(icon, null, Modifier.size(20.dp), Dark.secondary)
    Words(label, Modifier.weight(1f), weight = FontWeight.SemiBold, size = 16, lines = 1)
    if (about.isNotEmpty()) Words(about, color = Dark.muted, size = 14, lines = 1)
    if (count > 0) Unread(count)
    Icon(Icons.forward, null, Modifier.size(17.dp), Dark.muted)
}

/** Algo que fica ligado ou não. */
@Composable
fun Tick(label: String, on: Boolean, color: Color = Dark.text, onPress: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Checkbox, onClick = onPress).heightIn(min = 54.dp).padding(horizontal = 14.dp),
    Arrangement.spacedBy(13.dp),
    Alignment.CenterVertically,
) {
    Words(label, Modifier.weight(1f), weight = FontWeight.SemiBold, color = color, size = 16)
    val edge = if (on) Dark.accent else Dark.strongEdge
    Box(
        Modifier.size(24.dp).background(if (on) Dark.accent.copy(alpha = .18f) else Dark.inset, RoundedCornerShape(7.dp))
            .border(BorderStroke(2.dp, edge), RoundedCornerShape(7.dp)),
        Alignment.Center,
    ) { if (on) Icon(Icons.check, stringResource(R.string.chosen), Modifier.size(15.dp), Dark.accent) }
}

@Composable
private fun Menu(desk: Desk, onDo: (Deed) -> Unit, onGo: (Part) -> Unit) {
    var renames by remember { mutableStateOf(false) }
    Row(Modifier.padding(bottom = 4.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Portrait(desk.name.ifEmpty { "Nekoyobu" }, 1, 60.dp, desk.image)
        Column(Modifier.weight(1f)) {
            Words(desk.name.ifEmpty { "Nekoyobu" }, size = 18, weight = FontWeight.Bold, lines = 2)
            Words(stringResource(R.string.member_count, desk.members.size), color = Dark.muted, size = 14)
        }
        if (desk.isAdmin) Mark(Icons.edit, stringResource(R.string.rename)) { renames = true }
    }
    desk.waiting.forEach { Knock(it, onDo) }
    Head(stringResource(R.string.people))
    Rows {
        Go(Icons.friends, stringResource(R.string.members), "${desk.members.size}") { onGo(Part.Members) }
        if (desk.isAdmin) Go(Icons.star, stringResource(R.string.grades), "${desk.grades.size}") { onGo(Part.Grades) }
        if (desk.hasInvites || desk.approval != null) Go(Icons.enter, stringResource(R.string.invites)) { onGo(Part.Entry) }
        if (desk.reports.isNotEmpty()) Go(Icons.bell, stringResource(R.string.reports), count = desk.reports.size) { onGo(Part.Reports) }
        if (desk.banned.isNotEmpty()) Go(Icons.block, stringResource(R.string.banned), "${desk.banned.size}") { onGo(Part.Banned) }
    }
    if (desk.canChannels || desk.hasMegaphone || desk.rules != null || desk.adultFor != null) {
        Head(stringResource(R.string.content))
        Rows {
            if (desk.canChannels) Go(Icons.text, stringResource(R.string.channels), "${desk.channels.size}") { onGo(Part.Channels) }
            if (desk.hasMegaphone) Go(Icons.megaphone, stringResource(R.string.megaphone)) { onGo(Part.Shout) }
            if (desk.rules != null) Go(Icons.file, stringResource(R.string.order)) { onGo(Part.Rules) }
            if (desk.adultFor != null) Go(Icons.lock, stringResource(R.string.limits)) { onGo(Part.Limits) }
        }
    }
    if (renames) {
        Naming(stringResource(R.string.rename), desk.name, onNo = { renames = false }) {
            renames = false
            onDo(Deed("rename_server", "name" to it))
        }
    }
}

/** Quem espera à porta. */
@Composable
private fun Knock(one: Human, onDo: (Deed) -> Unit) = Column(
    Modifier.fillMaxWidth().background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.accent), shape).padding(14.dp),
    Arrangement.spacedBy(11.dp),
) {
    Row(Modifier, Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
        Portrait(one.name, 1, 38.dp, one.face)
        Column(Modifier.weight(1f)) {
            Words(one.name, weight = FontWeight.Bold, size = 16, lines = 1)
            Words(stringResource(R.string.wants_in), color = Dark.muted, size = 13)
        }
    }
    Row(Modifier, Arrangement.spacedBy(9.dp)) {
        Press(stringResource(R.string.refuse), Modifier.weight(1f)) { onDo(Deed("admit", "key" to one.key, "yes" to false)) }
        Press(stringResource(R.string.accept), Modifier.weight(1f), kind = Kind.Main) { onDo(Deed("admit", "key" to one.key, "yes" to true)) }
    }
}

@Composable
private fun role(one: Human) = when (one.role) {
    "owner" -> stringResource(R.string.owner)
    "admin" -> stringResource(R.string.admin)
    else -> ""
}

@Composable
private fun People(desk: Desk, onOpen: (String) -> Unit) {
    var seek by rememberSaveable { mutableStateOf("") }
    if (desk.members.size > 8) Field(stringResource(R.string.seek), seek) { seek = it }
    val found = desk.members.filter { it.name.contains(seek.trim(), ignoreCase = true) }
    Rows {
        found.forEachIndexed { index, one ->
            Row(
                Modifier.fillMaxWidth().clickable(role = Role.Button) { onOpen(one.key) }.padding(horizontal = 14.dp, vertical = 9.dp),
                Arrangement.spacedBy(12.dp),
                Alignment.CenterVertically,
            ) {
                Portrait(one.name, index + 1, 38.dp, one.face)
                Column(Modifier.weight(1f)) {
                    Words(one.name, weight = FontWeight.SemiBold, size = 16, lines = 1, color = if (one.isOnline) Dark.text else Dark.muted)
                    val badges = desk.grades.filter { it.id in one.grades }.map { it.name }
                    val about = (listOf(role(one)) + badges).filter { it.isNotEmpty() }.joinToString(", ")
                    if (about.isNotEmpty()) Words(about, color = Dark.muted, size = 13, lines = 1)
                }
                if (one.isPunished || one.isHushed) Icon(Icons.micOff, null, Modifier.size(17.dp), Dark.hushed)
                if (one.voice != null) Icon(Icons.sound, null, Modifier.size(17.dp), Dark.success)
                Icon(Icons.forward, null, Modifier.size(17.dp), Dark.muted)
            }
        }
    }
}

/** Gerenciar uma pessoa. */
@Composable
private fun Person(desk: Desk, one: Human, onDo: (Deed) -> Unit) {
    var moves by remember(one.key) { mutableStateOf(false) }
    var punishes by remember(one.key) { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        Portrait(one.name, 1, 76.dp, one.face)
        Words(one.name, size = 20, weight = FontWeight.Bold, lines = 1)
        val about = role(one)
        if (about.isNotEmpty()) Words(about, color = Dark.accent, size = 14, weight = FontWeight.SemiBold)
    }
    if (one.canGrant) {
        Head(stringResource(R.string.grades))
        Rows {
            for (badge in desk.grades) {
                val has = badge.id in one.grades
                Tick(badge.name, has, colorOf(badge)) {
                    val now = if (has) one.grades - badge.id else one.grades + badge.id
                    onDo(Deed("grant", "key" to one.key, "grades" to now))
                }
            }
        }
    }
    if (one.voice != null && (one.ways.isNotEmpty() || one.canRule)) {
        Head(one.voice)
        Rows {
            if (one.ways.isNotEmpty()) Go(Icons.sound, stringResource(R.string.carry)) { moves = true }
            if (one.canRule) Go(Icons.exit, stringResource(R.string.expel)) { onDo(Deed("expel", "key" to one.key)) }
        }
    }
    if (one.canRaise || one.canRule) {
        Head(stringResource(R.string.in_server))
        Rows {
            if (one.canRaise) {
                val isAdmin = one.role == "admin"
                Tick(stringResource(R.string.admin), isAdmin) { onDo(Deed("raise", "key" to one.key, "on" to !isAdmin)) }
            }
            if (one.canRule && !one.isPunished) {
                Tick(stringResource(R.string.hush), one.isHushed) { onDo(Deed("hush", "key" to one.key, "on" to !one.isHushed)) }
            }
        }
    }
    if (one.canRule) {
        if (one.isPunished) {
            Press(stringResource(R.string.pardon), Modifier.fillMaxWidth(), Icons.check) { onDo(Deed("pardon", "key" to one.key)) }
        }
        Press(stringResource(R.string.punish), Modifier.fillMaxWidth(), Icons.block, Kind.Danger) { punishes = true }
    }
    if (moves) {
        Asking(stringResource(R.string.carry), { moves = false }) {
            for (way in one.ways) {
                Choice(Icons.sound, way.name) {
                    moves = false
                    onDo(Deed("carry", "key" to one.key, "channel" to way.id))
                }
            }
        }
    }
    if (punishes) {
        Punishing(one.name, onNo = { punishes = false }) { penalty, hours, reason ->
            punishes = false
            onDo(Deed("punish", "key" to one.key, "penalty" to penalty, "hours" to hours, "reason" to reason))
        }
    }
}

/** Uma lista de escolhas por cima de tudo. */
@Composable
private fun Asking(title: String, onNo: () -> Unit, content: @Composable ColumnScope.() -> Unit) = AlertDialog(
    onDismissRequest = onNo,
    containerColor = Dark.surface,
    shape = RoundedCornerShape(16.dp),
    title = { Words(title, size = 19, weight = FontWeight.Bold, lines = 1) },
    text = { Column(Modifier.verticalScroll(rememberScrollState()), content = content) },
    confirmButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
)

@Composable
private fun Naming(title: String, before: String, onNo: () -> Unit, onName: (String) -> Unit) {
    var name by rememberSaveable { mutableStateOf(before) }
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(title, size = 19, weight = FontWeight.Bold) },
        text = { Field(stringResource(R.string.called), name) { name = it.take(32) } },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(stringResource(R.string.save), kind = Kind.Main, enabled = name.isNotBlank()) { onName(name.trim()) }
        },
    )
}

/** Uma entre poucas, lado a lado e quebrando a linha. */
@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
private fun <T> Pick(all: List<Pair<T, String>>, now: T, onPick: (T) -> Unit) = androidx.compose.foundation.layout.FlowRow(
    Modifier.fillMaxWidth(),
    Arrangement.spacedBy(8.dp),
    Arrangement.spacedBy(8.dp),
) {
    for ((one, label) in all) {
        val on = one == now
        Box(
            Modifier.clip(RoundedCornerShape(10.dp)).background(if (on) Dark.accent.copy(alpha = .16f) else Dark.elevated)
                .border(BorderStroke(2.dp, if (on) Dark.accent else Dark.strongEdge), RoundedCornerShape(10.dp))
                .clickable(role = Role.RadioButton) { onPick(one) }.padding(horizontal = 13.dp, vertical = 10.dp),
        ) { Words(label, size = 14, weight = FontWeight.SemiBold, color = if (on) Dark.accent else Dark.text, lines = 1) }
    }
}

@Composable
private fun hours(count: Int?) = when {
    count == null -> stringResource(R.string.endless)
    count < 48 -> stringResource(R.string.hours, count)
    else -> stringResource(R.string.days, count / 24)
}

@Composable
private fun Punishing(name: String, onNo: () -> Unit, onYes: (String, Int?, String) -> Unit) {
    var penalty by rememberSaveable { mutableStateOf("warn") }
    var term by rememberSaveable { mutableStateOf<Int?>(24) }
    var reason by rememberSaveable { mutableStateOf("") }
    val names = listOf(
        "warn" to stringResource(R.string.penalty_warn),
        "mute" to stringResource(R.string.penalty_mute),
        "kick" to stringResource(R.string.penalty_kick),
        "ban" to stringResource(R.string.penalty_ban),
    )
    AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(name, size = 19, weight = FontWeight.Bold, lines = 1) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                Pick(names, penalty) { penalty = it }
                val hint = when (penalty) {
                    "warn" -> R.string.hint_warn
                    "mute" -> R.string.hint_mute
                    "kick" -> R.string.hint_kick
                    else -> R.string.hint_ban
                }
                Words(stringResource(hint), color = Dark.secondary, size = 14)
                if (penalty == "mute" || penalty == "ban") {
                    Pick(listOf(1, 24, 7 * 24, 30 * 24, null).map { it to hours(it) }, term) { term = it }
                }
                Field(stringResource(R.string.reason), reason) { reason = it.take(200) }
            }
        },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = {
            Press(names.first { it.first == penalty }.second, kind = Kind.Danger) { onYes(penalty, term, reason) }
        },
    )
}

@Composable
private fun Grades(desk: Desk, onDo: (Deed) -> Unit, onOpen: (String) -> Unit) {
    var makes by remember { mutableStateOf(false) }
    if (desk.grades.isNotEmpty()) {
        Rows {
            for (badge in desk.grades) {
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button) { onOpen("${badge.id}") }.heightIn(min = 54.dp).padding(horizontal = 14.dp),
                    Arrangement.spacedBy(13.dp),
                    Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(16.dp).background(colorOf(badge), RoundedCornerShape(5.dp)))
                    Words(badge.name, Modifier.weight(1f), weight = FontWeight.SemiBold, size = 16, lines = 1, color = colorOf(badge))
                    Words("${desk.members.count { badge.id in it.grades }}", color = Dark.muted, size = 14)
                    Icon(Icons.forward, null, Modifier.size(17.dp), Dark.muted)
                }
            }
        }
    }
    Press(stringResource(R.string.new_grade), Modifier.fillMaxWidth(), Icons.plus) { makes = true }
    if (makes) {
        Naming(stringResource(R.string.new_grade), "", onNo = { makes = false }) {
            makes = false
            onDo(Deed("new_grade", "name" to it))
        }
    }
}

@Composable
private fun GradeForm(badge: Badge, onDo: (Deed) -> Unit) {
    var name by rememberSaveable(badge.id) { mutableStateOf(badge.name) }
    var color by rememberSaveable(badge.id) { mutableStateOf(badge.color) }
    var chosen by remember(badge.id) { mutableStateOf(badge.powers) }
    var drops by remember { mutableStateOf(false) }
    Field(stringResource(R.string.called), name) { name = it.take(32) }
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), Arrangement.SpaceBetween) {
        gradeColors.forEachIndexed { index, one ->
            Box(
                Modifier.size(34.dp).clip(RoundedCornerShape(9.dp)).background(one)
                    .border(BorderStroke(3.dp, if (index == color) Dark.text else Color.Transparent), RoundedCornerShape(9.dp))
                    .clickable(role = Role.RadioButton) { color = index },
            )
        }
    }
    Head(stringResource(R.string.powers))
    Rows {
        for ((power, label) in powers) {
            Tick(stringResource(label), power in chosen) { chosen = if (power in chosen) chosen - power else chosen + power }
        }
    }
    val isSame = name.trim() == badge.name && color == badge.color && chosen.toSet() == badge.powers.toSet()
    Press(stringResource(R.string.save), Modifier.fillMaxWidth(), kind = Kind.Main, enabled = !isSame && name.isNotBlank()) {
        onDo(Deed("change_grade", "id" to badge.id, "name" to name.trim(), "color" to color, "powers" to chosen))
    }
    Press(stringResource(R.string.drop_grade), Modifier.fillMaxWidth(), Icons.trash, Kind.Danger) { drops = true }
    if (drops) {
        Sure(stringResource(R.string.drop_title, badge.name), null, stringResource(R.string.drop), { drops = false }) {
            drops = false
            onDo(Deed("drop_grade", "id" to badge.id))
        }
    }
}

@Composable
private fun Banned(desk: Desk, onDo: (Deed) -> Unit) = desk.banned.forEachIndexed { index, one ->
    Row(
        Modifier.fillMaxWidth().background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.edge), shape).padding(12.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Portrait(one.name, index + 1, 38.dp, one.face)
        Words(one.name, Modifier.weight(1f), weight = FontWeight.SemiBold, size = 16, lines = 1)
        Press(stringResource(R.string.unban)) { onDo(Deed("unban", "key" to one.key)) }
    }
}

@Composable
private fun Entry(desk: Desk, onDo: (Deed) -> Unit) {
    desk.approval?.let { on ->
        Rows { Tick(stringResource(R.string.approval), on) { onDo(Deed("approval", "on" to !on)) } }
    }
    if (!desk.hasInvites) return
    val context = LocalContext.current
    var term by rememberSaveable { mutableStateOf<Int?>(24) }
    var uses by rememberSaveable { mutableStateOf<Int?>(null) }
    var grade by rememberSaveable { mutableStateOf<Long?>(null) }
    Head(stringResource(R.string.lasts))
    Pick(listOf(1, 24, 7 * 24, null).map { it to hours(it) }, term) { term = it }
    Head(stringResource(R.string.uses))
    val anyone = stringResource(R.string.anyone)
    Pick(listOf(1, 5, 25, null).map { it to (it?.toString() ?: anyone) }, uses) { uses = it }
    if (desk.isAdmin && desk.grades.isNotEmpty()) {
        Head(stringResource(R.string.with_grade))
        val none = null as Long? to stringResource(R.string.no_grade)
        Pick(listOf(none) + desk.grades.map { it.id as Long? to it.name }, grade) { grade = it }
    }
    Press(stringResource(R.string.new_invite), Modifier.fillMaxWidth(), Icons.plus, Kind.Main) {
        onDo(Deed("invite", "hours" to term, "uses" to uses, "grade" to grade))
    }
    for (pass in desk.invites) {
        Column(
            Modifier.fillMaxWidth().background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.edge), shape).padding(start = 14.dp, top = 4.dp, bottom = 4.dp),
        ) {
            Row(Modifier, Arrangement.spacedBy(2.dp), Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Words(pass.code, weight = FontWeight.Bold, size = 16, lines = 1)
                    val left = pass.left?.let { stringResource(R.string.uses_left, it) }
                    val until = pass.until?.let { stringResource(R.string.until, moment(it)) } ?: stringResource(R.string.endless)
                    Words(listOfNotNull(until, left, pass.grade).joinToString(" · "), color = Dark.muted, size = 13)
                }
                Mark(Icons.copy, stringResource(R.string.copy_invite)) { copy(context, pass.link) }
                Mark(Icons.trash, stringResource(R.string.drop), Dark.danger) { onDo(Deed("drop_invite", "code" to pass.code)) }
            }
        }
    }
}

/** O que o servidor confere por si, diga o app de cada um o que disser. */
@Composable
private fun Limits(desk: Desk, onDo: (Deed) -> Unit) {
    val none = stringResource(R.string.no_limit)
    desk.adultFor?.let { some ->
        Head(stringResource(R.string.adult_for))
        Rows {
            Tick(stringResource(R.string.adult_for_any), some.isEmpty()) { onDo(Deed("adult_for", "grades" to emptyList<Long>())) }
            for (grade in desk.grades) {
                val on = grade.id in some
                Tick(grade.name, on) {
                    onDo(Deed("adult_for", "grades" to if (on) some - grade.id else some + grade.id))
                }
            }
        }
    }
    desk.screens?.let { now ->
        Head(stringResource(R.string.screens))
        Pick(desk.ceilings.map { it to if (it.height == 0) none else "${if (it.height == 2160) "4K" else "${it.height}p"} · ${it.fps} FPS" }, now) {
            onDo(Deed("screens", "height" to it.height, "fps" to it.fps))
        }
    }
    desk.arrivals?.let { now ->
        Head(stringResource(R.string.arrivals))
        Pick(listOf(0, 1, 2, 5, 10).map { it to if (it == 0) none else "$it" }, now) { onDo(Deed("arrivals", "most" to it)) }
        Words(stringResource(R.string.arrivals_hint), color = Dark.muted, size = 13)
    }
    desk.age?.let { now ->
        Head(stringResource(R.string.age))
        val days = listOf(0, 1, 3, 7, 30).map { it to if (it == 0) none else pluralStringResource(R.plurals.term_days, it, it) }
        Pick(days, now) { onDo(Deed("age", "days" to it)) }
        Words(stringResource(R.string.age_hint), color = Dark.muted, size = 13)
    }
    desk.share?.let { now ->
        Head(stringResource(R.string.share_each))
        Pick(listOf(0, 50, 25, 10, 5).map { it to if (it == 0) none else "$it%" }, now) { onDo(Deed("share", "percent" to it)) }
    }
    desk.previews?.let { on ->
        Rows { Tick(stringResource(R.string.previews), on) { onDo(Deed("previews", "on" to !on)) } }
    }
}

@Composable
private fun Channels(desk: Desk, onDo: (Deed) -> Unit) {
    // Um canal, e o que se faz com ele.
    var chosen by remember { mutableStateOf<Spot?>(null) }
    var renames by remember { mutableStateOf<Spot?>(null) }
    var drops by remember { mutableStateOf<Spot?>(null) }
    // Verdadeiro, de texto.
    var makes by remember { mutableStateOf<Boolean?>(null) }
    Rows {
        for (spot in desk.channels) {
            Go(if (spot.isText) Icons.text else Icons.sound, spot.name) { chosen = spot }
        }
    }
    desk.rooms?.let { on ->
        Rows { Tick(stringResource(R.string.rooms_allow), on) { onDo(Deed("rooms", "on" to !on)) } }
    }
    Press(stringResource(R.string.new_text), Modifier.fillMaxWidth(), Icons.plus) { makes = true }
    Press(stringResource(R.string.new_voice), Modifier.fillMaxWidth(), Icons.plus) { makes = false }
    chosen?.let { spot ->
        Asking(spot.name, { chosen = null }) {
            Choice(Icons.edit, stringResource(R.string.rename)) {
                chosen = null
                renames = spot
            }
            Choice(Icons.trash, stringResource(R.string.drop_channel), Dark.danger) {
                chosen = null
                drops = spot
            }
        }
    }
    renames?.let { spot ->
        Naming(stringResource(R.string.rename), spot.name, onNo = { renames = null }) {
            renames = null
            onDo(Deed("rename_channel", "id" to spot.id, "is_text" to spot.isText, "name" to it))
        }
    }
    drops?.let { spot ->
        val text = if (spot.isText) stringResource(R.string.drop_channel_text) else null
        Sure(stringResource(R.string.drop_title, spot.name), text, stringResource(R.string.drop), { drops = null }) {
            drops = null
            onDo(Deed("drop_channel", "id" to spot.id, "is_text" to spot.isText))
        }
    }
    makes?.let { isText ->
        Naming(stringResource(if (isText) R.string.new_text else R.string.new_voice), "", onNo = { makes = null }) {
            makes = null
            onDo(Deed("new_channel", "name" to it, "is_text" to isText))
        }
    }
}

/** Um texto de várias linhas. */
@Composable
private fun Area(label: String, value: String, onChange: (String) -> Unit) = BasicTextField(
    value,
    onChange,
    Modifier.fillMaxWidth(),
    textStyle = TextStyle(Dark.text, 16.sp, lineHeight = 22.sp, fontFamily = LocalFont.current),
    cursorBrush = SolidColor(Dark.accent),
    decorationBox = { inner ->
        val corner = RoundedCornerShape(10.dp)
        Box(
            Modifier.fillMaxWidth().heightIn(min = 130.dp).background(Dark.inset, corner)
                .border(BorderStroke(2.dp, Dark.strongEdge), corner).padding(14.dp),
        ) {
            if (value.isEmpty()) Words(label, color = Dark.muted, size = 16)
            inner()
        }
    },
)

@Composable
private fun Rules(desk: Desk, onDo: (Deed) -> Unit) {
    val before = desk.rules.orEmpty()
    var text by rememberSaveable { mutableStateOf(before) }
    Area(stringResource(R.string.rules_hint), text) { text = it.take(4000) }
    Words(stringResource(R.string.rules_about), color = Dark.muted, size = 13)
    Press(stringResource(R.string.save), Modifier.fillMaxWidth(), kind = Kind.Main, enabled = text.trim() != before.trim()) {
        onDo(Deed("rules", "text" to text.trim()))
    }
}

@Composable
private fun Megaphone(desk: Desk, onDo: (Deed) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    var term by rememberSaveable { mutableStateOf<Int?>(30) }
    desk.shout?.let {
        Column(
            Modifier.fillMaxWidth().background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.accent), shape).padding(14.dp),
            Arrangement.spacedBy(10.dp),
        ) {
            Words(stringResource(R.string.on_air), color = Dark.accent, size = 13, weight = FontWeight.SemiBold)
            Words(it, weight = FontWeight.SemiBold)
            Press(stringResource(R.string.hush_shout), Modifier.fillMaxWidth(), Icons.close) { onDo(Deed("hush_shout")) }
        }
    }
    Area(stringResource(R.string.shout_hint), text) { text = it.take(MOST_SHOUT) }
    val endless = stringResource(R.string.until_removed)
    val terms = listOf(15, 30, 60, 120, null).map { seconds ->
        seconds to when {
            seconds == null -> endless
            seconds < 60 -> stringResource(R.string.seconds, seconds)
            else -> stringResource(R.string.minutes, seconds / 60)
        }
    }
    Pick(terms, term) { term = it }
    Press(stringResource(R.string.publish), Modifier.fillMaxWidth(), Icons.megaphone, Kind.Main, text.isNotBlank()) {
        onDo(Deed("shout", "text" to text.trim(), "seconds" to term))
        text = ""
    }
}

@Composable
private fun Reports(desk: Desk, onDo: (Deed) -> Unit) = desk.reports.forEach { one ->
    Column(
        Modifier.fillMaxWidth().background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.edge), shape).padding(14.dp),
        Arrangement.spacedBy(7.dp),
    ) {
        Words(one.about, weight = FontWeight.Bold, size = 16, lines = 1)
        Words("# ${one.place} · ${moment(one.at)}", color = Dark.muted, size = 13, lines = 1)
        if (one.text.isNotEmpty()) Words(one.text, color = Dark.secondary)
        if (one.reason.isNotEmpty()) Words(one.reason, color = Dark.accent, size = 14)
        Words(stringResource(R.string.reported_by, one.by), color = Dark.muted, size = 13, lines = 1)
        Press(stringResource(R.string.close_report), Modifier.fillMaxWidth(), Icons.check) { onDo(Deed("close_report", "id" to one.id)) }
    }
}
