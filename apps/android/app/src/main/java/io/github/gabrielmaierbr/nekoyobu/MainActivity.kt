package io.github.gabrielmaierbr.nekoyobu

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlin.concurrent.thread
import kotlinx.coroutines.delay

private enum class Page { Start, Bring, Invite }

private class Goal(val code: String = "", val hub: Int = -1, val text: Long = 0)

private val ADDING = listOf("bad_id", "own_id", "already")
private val BRINGING = listOf("bad_code", "not_for_linking", "offline", "not_saved")

class MainActivity : ComponentActivity() {
    private var shown by mutableStateOf(Shown())

    /** Sem o microfone, a chamada não ganha o aviso fixo, e cairia com a tela apagada. */
    private var lacksMicrophone by mutableStateOf(false)
    /** O que fazer com o microfone na mão. */
    private var waiting: (() -> Shown)? = null

    private val permissions =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            if (hasMicrophone()) enter() else lacksMicrophone = true
        }

    /** Só para ler o código do computador. */
    private var sees by mutableStateOf(false)
    private val camera =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { sees = it }

    /** O que o Android ainda não deixou, para os avisos. */
    private var lacks by mutableStateOf<Int?>(null)
    private val alerts =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) {
            if (!it) saved.edit().putBoolean("negou", true).apply()
            lacks = lacking()
            askBattery()
        }

    /** A chamada que espera a pessoa dizer que pode sair da outra. */
    private var switching by mutableStateOf<(() -> Shown)?>(null)

    /** A sala em que tentei entrar, para tentar de novo com o PIN dela. */
    private var again by mutableStateOf<((String) -> Shown)?>(null)

    /** Aonde um aviso leva. */
    private var goes by mutableStateOf<Goal?>(null)

    private val saved by lazy { getSharedPreferences("telas", MODE_PRIVATE) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val clear = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(clear, clear)
        shown = Native.open(this)
        heed(intent)
        setContent {
            CompositionLocalProvider(LocalFont provides remember { figtree(this) }) {
                val life = LocalLifecycleOwner.current
                LaunchedEffect(life) {
                    // Com a tela apagada, quem acompanha é o serviço.
                    life.repeatOnLifecycle(Lifecycle.State.STARTED) {
                        while (true) {
                            shown = Native.look()
                            delay(if (shown.isHome) 500 else 100)
                        }
                    }
                }
                Box(Modifier.fillMaxSize().background(Dark.background).systemBarsPadding()) {
                    // A chamada toma a tela, e ao sair dela tudo está onde estava.
                    val places = rememberSaveableStateHolder()
                    if (shown.isHome) places.SaveableStateProvider("fora") { Outside() } else InCall(shown)
                    LaunchedEffect(shown.me?.id) { if (shown.me != null) watch() }
                    shown.rings.firstOrNull()?.let { ring ->
                        Ringing(ring) { yes ->
                            if (yes) switchTo { Native.pickUp(ring.code, true) } else shown = Native.pickUp(ring.code, false)
                        }
                    }
                    val asksPin = shown.isHome && (shown.trouble == "room_pin" || shown.trouble == "wrong_pin")
                    again?.takeIf { asksPin }?.let { go ->
                        val wrong = if (shown.trouble == "wrong_pin") stringResource(R.string.wrong_pin) else null
                        Pin(stringResource(R.string.room_pin), wrong, onNo = { again = null }) { pin ->
                            // Até a resposta, a pergunta sai da tela.
                            shown = shown.copy(trouble = null)
                            switchTo { go(pin) }
                        }
                    }
                    switching?.let { go ->
                        Switching(onNo = { switching = null }) {
                            switching = null
                            call(go)
                        }
                    }
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        WatchService.isVisible = true
        lacks = lacking()
        thread { Native.away(false, false) }
    }

    override fun onStop() {
        super.onStop()
        WatchService.isVisible = false
        val listens = WatchService.isWanted(this)
        thread { Native.away(true, listens) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        heed(intent)
    }

    /** Um aviso foi tocado: abre a conversa dele, ou atende a chamada. */
    private fun heed(intent: Intent?) {
        intent ?: return
        // Refeita a tela, o mesmo pedido não vale de novo.
        setIntent(Intent())
        val pick = intent.getStringExtra(WatchService.PICK)
        if (pick != null && intent.getStringExtra(WatchService.TOKEN) == WatchService.token) {
            switchTo { Native.pickUp(pick, true) }
            return
        }
        val code = intent.getStringExtra(WatchService.CODE).orEmpty()
        val hub = intent.getIntExtra(WatchService.HUB, -1)
        if (hub >= 0) {
            goes = Goal(hub = hub, text = intent.getLongExtra(WatchService.CHANNEL, 0))
        } else if (code.isNotEmpty()) {
            goes = Goal(code = code)
        }
    }

    /** O que ainda falta para os avisos funcionarem com o app fechado. */
    private fun lacking(): Int? {
        val notices = getSystemService(NotificationManager::class.java)
        val power = getSystemService(PowerManager::class.java)
        return when {
            !notices.areNotificationsEnabled() -> R.string.needs_notices
            !power.isIgnoringBatteryOptimizations(packageName) -> R.string.needs_battery
            else -> null
        }
    }

    /** Com uma conta aqui, avisa do que chegar. O Android pergunta uma vez se pode. */
    private fun watch() {
        WatchService.start(this)
        lacks = lacking()
        if (lacks == null || !WatchService.isWanted(this) || saved.getBoolean("pediu", false)) return
        saved.edit().putBoolean("pediu", true).apply()
        allow()
    }

    private fun allow() {
        if (lacking() != R.string.needs_notices) return askBattery()
        val permission = Manifest.permission.POST_NOTIFICATIONS
        val canAsk = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            (!saved.getBoolean("negou", false) || shouldShowRequestPermissionRationale(permission))
        if (canAsk) {
            alerts.launch(permission)
        } else {
            startActivity(
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
            )
        }
    }

    // Sem isto, o Android corta a rede do app com a tela apagada, e nada chegaria.
    @SuppressLint("BatteryLife")
    private fun askBattery() {
        if (lacking() != R.string.needs_battery) return
        val ask = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.fromParts("package", packageName, null))
        runCatching { startActivity(ask) }
    }

    private fun hasMicrophone() =
        checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun join(invite: String, name: String) {
        saved.edit().putString("nome", name).apply()
        attempt { pin -> Native.join(invite, name, pin) }
    }

    /** Entra em uma sala, que ainda pode pedir um PIN. */
    private fun attempt(enter: (String) -> Shown) {
        again = enter
        switchTo { enter("") }
    }

    /** Em uma chamada por outro dispositivo, pergunta antes de tirá-la de lá. */
    private fun switchTo(start: () -> Shown) {
        if (shown.elsewhere != null) switching = start else call(start)
    }

    private fun call(start: () -> Shown) {
        waiting = start
        lacksMicrophone = false
        val wanted = buildList {
            add(Manifest.permission.RECORD_AUDIO)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                add(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        if (hasMicrophone()) enter() else permissions.launch(wanted.toTypedArray())
    }

    private fun enter() {
        val start = waiting ?: return
        waiting = null
        shown = start()
        if (!shown.isHome) CallService.start(this)
    }

    /** Fora de uma chamada. */
    @Composable
    private fun Outside() {
        var page by rememberSaveable { mutableStateOf(Page.Start) }
        val me = shown.me
        BackHandler(page != Page.Start && me == null) { page = Page.Start }
        when {
            me != null -> Inside(me)
            page == Page.Bring -> {
                // O de uma chamada de antes não é daqui.
                val words = shown.trouble?.takeIf { it in BRINGING }?.let(::trouble)?.let { stringResource(it) }
                Bring(shown.isBringing, sees, words, { shown = Native.bring(it) }) { page = Page.Start }
            }
            page == Page.Invite -> Invited()
            else -> Column {
                // A conta saiu daqui sem ninguém pedir.
                if (shown.trouble == "unlinked") {
                    Words(stringResource(R.string.unlinked), Modifier.padding(20.dp), color = Dark.danger)
                }
                Welcome(
                    onBring = {
                        camera.launch(Manifest.permission.CAMERA)
                        page = Page.Bring
                    },
                ) { page = Page.Invite }
            }
        }
    }

    /** Com uma conta: as três abas. */
    @Composable
    private fun Inside(me: Me) {
        var tab by rememberSaveable { mutableStateOf(Tab.Start) }
        var open by rememberSaveable { mutableStateOf<Int?>(null) }
        var talk by rememberSaveable { mutableStateOf<String?>(null) }
        val friend = shown.friends.find { it.code == talk }
        // O canal de voz em que penso em entrar.
        var peek by rememberSaveable { mutableStateOf<Long?>(null) }
        // O canal de texto aberto no servidor.
        var text by rememberSaveable { mutableStateOf<Long?>(null) }
        val hub = open?.let(shown.hubs::getOrNull)
        LaunchedEffect(goes) {
            val goal = goes ?: return@LaunchedEffect
            goes = null
            if (goal.hub >= 0) {
                tab = Tab.Start
                open = goal.hub
                text = goal.text
            } else {
                tab = Tab.Friends
                talk = goal.code.takeIf { code -> shown.friends.any { it.code == code && it.bond == "friends" } }
            }
        }
        val page = if (tab == Tab.Start) open else null
        LaunchedEffect(page, text) { shown = Native.page(page, text) }
        val leaveTalk = {
            talk = null
            shown = Native.talk("")
        }
        BackHandler(tab != Tab.Start || hub != null) {
            when {
                tab == Tab.Friends && friend != null -> leaveTalk()
                tab == Tab.Start && text != null -> text = null
                tab == Tab.Start -> open = null
                else -> tab = Tab.Start
            }
        }
        // Com o teclado aberto, as abas dão o lugar delas à conversa.
        val isTyping = WindowInsets.ime.getBottom(LocalDensity.current) > 0
        Column(Modifier.fillMaxSize().imePadding()) {
            Box(Modifier.weight(1f)) {
                when (tab) {
                    Tab.Rooms -> Rooms(
                        shown.rooms,
                        (if (lacksMicrophone) R.string.needs_microphone else trouble(shown.trouble))?.let { stringResource(it) },
                        onPaste = ::pasted,
                        onJoin = { join(it, me.name) },
                        onOpen = { place -> attempt { pin -> Native.reopen(place, pin) } },
                        onKeep = { place, on -> shown = Native.keep(place, on) },
                        onDrop = { shown = Native.drop(it) },
                    )
                    Tab.Friends -> if (friend == null) {
                        val wrong = shown.trouble?.takeIf { it in ADDING }?.let(::trouble)?.let { stringResource(it) }
                        FriendList(
                            shown.friends,
                            wrong,
                            onTalk = {
                                talk = it.code
                                shown = Native.talk(it.code)
                            },
                            onAdd = { shown = Native.befriend(it) },
                            onAnswer = { one, yes -> shown = Native.answer(one.code, yes) },
                        )
                    } else {
                        // Refeita a tela, a conversa continua aberta.
                        LaunchedEffect(friend.code) { shown = Native.talk(friend.code) }
                        Talk(
                            friend,
                            shown.friends.indexOf(friend),
                            shown.lines,
                            onSay = { shown = Native.say(it) },
                            onRemove = {
                                shown = Native.answer(friend.code, false)
                                leaveTalk()
                            },
                            onBack = leaveTalk,
                        )
                    }
                    Tab.Me -> {
                        var isOn by remember { mutableStateOf(WatchService.isWanted(this@MainActivity)) }
                        val watch = Watch(
                            isOn,
                            lacks,
                            onTurn = {
                                isOn = it
                                WatchService.want(this@MainActivity, it)
                                if (it) allow()
                            },
                            onAllow = ::allow,
                        )
                        AccountPage(me, watch) { shown = Native.forget() }
                    }
                    Tab.Start -> if (hub == null) {
                        HubList(shown.hubs) {
                            text = null
                            open = it
                        }
                    } else {
                        val at = open ?: 0
                        val wrong = (if (lacksMicrophone) R.string.needs_microphone else trouble(hub.trouble ?: shown.trouble))
                            ?.let { stringResource(it) }
                        val written = shown.talk
                        if (text != null && written != null) {
                            HubTalk(
                                written,
                                wrong,
                                onSay = { shown = Native.post(it) },
                                onOlder = { shown = Native.older() },
                            ) { text = null }
                        } else {
                            HubPage(
                                hub,
                                wrong,
                                onRoom = { room ->
                                    if (room.isText) text = room.id else peek = room.id
                                },
                                onUnlock = { room, pin ->
                                    again = null
                                    shown = Native.unlock(at, room, pin)
                                },
                                onProve = { shown = Native.prove(at, it) },
                            ) { open = null }
                        }
                    }
                }
            }
            val unread = mapOf(
                Tab.Friends to shown.friends.sumOf { it.unread + if (it.bond == "wants") 1 else 0 },
                Tab.Start to shown.hubs.sumOf { it.unread },
            )
            if (!isTyping) Tabs(tab, unread) {
                if (it == tab) {
                    open = null
                    text = null
                }
                if (talk != null) leaveTalk()
                tab = it
            }
        }
        val room = hub?.groups?.firstNotNullOfOrNull { group -> group.rooms.find { it.id == peek && !it.isText } }
        if (hub != null && room != null && tab == Tab.Start) {
            val wrong = if (lacksMicrophone) stringResource(R.string.needs_microphone) else null
            Lobby(room, hub.isDirect, shown.elsewhere != null, wrong, onClose = { peek = null }) { muted, deafened ->
                val at = open ?: 0
                call {
                    peek = null
                    Native.sit(at, room.id, muted, deafened)
                }
            }
        }
    }

    private fun pasted(): String? {
        val clip = getSystemService(ClipboardManager::class.java).primaryClip
        return clip?.getItemAt(0)?.coerceToText(this)?.toString()?.trim()
    }

    /** Sem conta, só com o convite de uma sala. */
    @Composable
    private fun Invited() {
        var name by rememberSaveable { mutableStateOf(saved.getString("nome", "").orEmpty()) }
        var invite by rememberSaveable { mutableStateOf("") }
        var asks by rememberSaveable { mutableStateOf(false) }
        Column(
            Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
            Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
            Alignment.CenterHorizontally,
        ) {
            Image(painterResource(R.drawable.symbol), null, Modifier.size(104.dp))
            Words("Nekoyobu", size = 24, weight = FontWeight.Bold)
            Spacer(Modifier.height(10.dp))
            Field(stringResource(R.string.name), name) { name = it.take(32) }
            Field(stringResource(R.string.invite), invite) { invite = it }
            val trouble = if (lacksMicrophone) R.string.needs_microphone else trouble(shown.trouble)
            if (trouble != null) Words(stringResource(trouble), color = Dark.danger, size = 14)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                Press(stringResource(R.string.paste), Modifier.weight(1f)) {
                    pasted()?.let { invite = it }
                }
                val isReady = name.isNotBlank() && invite.isNotBlank()
                Press(stringResource(R.string.join), Modifier.weight(1f), Icons.enter, Kind.Main, isReady) {
                    asks = true
                }
            }
        }
        if (asks) {
            Caution(onNo = { asks = false }) {
                asks = false
                join(invite, name.trim())
            }
        }
    }

    @Composable
    private fun Switching(onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.switch_title), size = 19, weight = FontWeight.Bold) },
        text = { Words(stringResource(R.string.leaves_other), color = Dark.secondary) },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = { Press(stringResource(R.string.switch_go), kind = Kind.Main, onPress = onYes) },
    )

    @Composable
    private fun InCall(call: Shown) {
        var picksOut by rememberSaveable { mutableStateOf(false) }
        if (picksOut) Outs { picksOut = false }
        // Voltar deixa a chamada seguindo, em vez de derrubá-la.
        BackHandler { moveTaskToBack(true) }
        Column(Modifier.fillMaxSize()) {
            Column(Modifier.padding(horizontal = 18.dp, vertical = 11.dp)) {
                Words(call.room.ifEmpty { "Nekoyobu" }, size = 18, weight = FontWeight.Bold, lines = 1)
                val about = when (call.stage) {
                    "in_call" -> stringResource(R.string.in_call, call.people.size)
                    "waiting" -> stringResource(R.string.waiting)
                    else -> stringResource(R.string.entering)
                }
                Words(about, size = 13, color = Dark.muted, lines = 1)
                if (call.stage == "in_call" && !call.hasMicrophone) {
                    Words(stringResource(R.string.no_microphone), size = 13, color = Dark.danger)
                }
            }
            Line()
            LazyVerticalGrid(
                GridCells.Fixed(2),
                Modifier.weight(1f),
                contentPadding = PaddingValues(12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                itemsIndexed(call.people) { index, face -> Tile(face, index) }
            }
            Line()
            Row(
                Modifier.fillMaxWidth().background(Dark.subtle).padding(14.dp),
                Arrangement.spacedBy(9.dp),
            ) {
                val each = Modifier.weight(1f)
                Tool(
                    if (call.muted) Icons.micOff else Icons.mic,
                    stringResource(if (call.muted) R.string.unmute else R.string.mute),
                    each,
                    if (call.muted) Kind.Hushed else Kind.Plain,
                ) { shown = Native.mute(!call.muted) }
                Tool(
                    if (call.deafened) Icons.headphonesOff else Icons.headphones,
                    stringResource(R.string.deafen),
                    each,
                    if (call.deafened) Kind.Danger else Kind.Plain,
                ) { shown = Native.deafen(!call.deafened) }
                Tool(
                    Icons.sound,
                    stringResource(R.string.speaker),
                    each,
                    if (Hearing.out == Out.Speaker) Kind.Main else Kind.Plain,
                ) {
                    // Só dois lugares: troca de um para o outro.
                    when {
                        Hearing.others.isNotEmpty() -> picksOut = true
                        Hearing.out == Out.Speaker -> hearBy(Out.Ear)
                        else -> hearBy(Out.Speaker)
                    }
                }
                Tool(Icons.exit, stringResource(R.string.leave), each, Kind.Danger) {
                    // O resto continua: é para a tela de antes que se volta.
                    shown = shown.copy(stage = "home", people = emptyList())
                    thread { Native.leave() }
                }
            }
        }
    }

    private fun hearBy(out: Out) = Hearing.choose(getSystemService(AudioManager::class.java), out)

    /** Por onde ouvir, com algo mais ligado ao celular. */
    @Composable
    private fun Outs(onDone: () -> Unit) = AlertDialog(
        onDismissRequest = onDone,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.hear_by), size = 19, weight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                (listOf(Out.Speaker, Out.Ear) + Hearing.others).forEach { out ->
                    val label = outName(out)
                    val kind = if (out == Hearing.out) Kind.Main else Kind.Plain
                    Press(label, Modifier.fillMaxWidth(), kind = kind) {
                        hearBy(out)
                        onDone()
                    }
                }
            }
        },
        confirmButton = {},
    )

    @Composable
    private fun Tile(face: Face, index: Int) {
        val shape = RoundedCornerShape(14.dp)
        val edge = when {
            face.deafened -> Dark.danger
            face.muted -> Dark.hushed
            face.speaking -> Dark.success
            else -> Dark.edge
        }
        Box(
            Modifier
                .fillMaxWidth()
                .height(172.dp)
                .background(Dark.surface, shape)
                .border(BorderStroke(2.dp, edge), shape)
                .padding(11.dp),
        ) {
            val about = when {
                face.isMe -> stringResource(R.string.you)
                face.connected -> "${face.delay} ms"
                else -> stringResource(R.string.connecting)
            }
            Words(about, size = 12, weight = FontWeight.SemiBold, color = delayColor(face))
            Box(Modifier.align(Alignment.Center)) {
                Moving(face.motion, face.speaking, 60.dp) { Portrait(face.name, index, 60.dp, face.face) }
            }
            Words(
                face.name,
                Modifier.align(Alignment.BottomStart).padding(end = 24.dp),
                weight = FontWeight.SemiBold,
                size = 14,
                lines = 1,
            )
            val sign = when {
                face.deafened -> Icons.headphonesOff
                face.muted -> Icons.micOff
                else -> null
            }
            if (sign != null) Icon(sign, null, Modifier.align(Alignment.BottomEnd).size(18.dp), edge)
        }
    }

    private fun delayColor(face: Face): Color = when {
        !face.connected -> Dark.muted
        face.delay > 150 -> Dark.danger
        else -> Dark.success
    }

    private fun trouble(name: String?) = when (name) {
        null -> null
        "bad_invite" -> R.string.bad_invite
        "no_room" -> R.string.no_room
        "refused" -> R.string.refused
        "no_path" -> R.string.no_path
        "closed" -> R.string.closed
        "no_sound" -> R.string.no_sound
        "bad_code" -> R.string.bad_code
        "not_for_linking" -> R.string.not_for_linking
        "offline" -> R.string.offline
        "not_saved" -> R.string.not_saved
        "room_pin" -> R.string.room_pin
        "wrong_pin" -> R.string.wrong_pin
        "wrong_code" -> R.string.wrong_code
        "not_allowed" -> R.string.not_allowed
        "elsewhere" -> R.string.elsewhere
        "expelled" -> R.string.expelled
        "unlinked" -> R.string.unlinked
        "bad_id" -> R.string.bad_id
        "own_id" -> R.string.own_id
        "already" -> R.string.already
        else -> R.string.lost
    }
}
