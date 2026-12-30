package io.github.gabrielmaierbr.nekoyobu

import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlin.concurrent.thread
import kotlinx.coroutines.delay

private enum class Page { Start, Bring, Invite, Account }

private val BRINGING = listOf("bad_code", "not_for_linking", "offline", "not_saved")

class MainActivity : ComponentActivity() {
    private var shown by mutableStateOf(Shown())

    /** Sem o microfone, a chamada não ganha o aviso fixo, e cairia com a tela apagada. */
    private var lacksMicrophone by mutableStateOf(false)
    private var waiting: Pair<String, String>? = null

    private val permissions =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            if (hasMicrophone()) enter() else lacksMicrophone = true
        }

    /** Só para ler o código do computador. */
    private var sees by mutableStateOf(false)
    private val camera =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { sees = it }

    private val saved by lazy { getSharedPreferences("telas", MODE_PRIVATE) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val clear = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(clear, clear)
        shown = Native.open(this)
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
                    if (shown.isHome) Outside() else InCall(shown)
                }
            }
        }
    }

    private fun hasMicrophone() =
        checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun join(invite: String, name: String) {
        saved.edit().putString("nome", name).apply()
        waiting = invite to name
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
        val (invite, name) = waiting ?: return
        waiting = null
        shown = Native.join(invite, name)
        if (!shown.isHome) CallService.start(this)
    }

    /** Fora de uma chamada. */
    @Composable
    private fun Outside() {
        var page by rememberSaveable { mutableStateOf(Page.Start) }
        val me = shown.me
        BackHandler(page != Page.Start) { page = Page.Start }
        when {
            page == Page.Bring && me == null -> {
                // O de uma chamada de antes não é daqui.
                val words = shown.trouble?.takeIf { it in BRINGING }?.let(::trouble)?.let { stringResource(it) }
                Bring(shown.isBringing, sees, words, { shown = Native.bring(it) }) { page = Page.Start }
            }
            page == Page.Account && me != null -> AccountPage(
                me,
                onForget = {
                    shown = Native.forget()
                    page = Page.Start
                },
            ) { page = Page.Start }
            me == null && page != Page.Invite -> Welcome(
                onBring = {
                    camera.launch(Manifest.permission.CAMERA)
                    page = Page.Bring
                },
            ) { page = Page.Invite }
            else -> Home(me) { page = Page.Account }
        }
    }

    @Composable
    private fun Home(me: Me?, onAccount: () -> Unit) {
        var name by rememberSaveable { mutableStateOf(saved.getString("nome", "").orEmpty()) }
        var invite by rememberSaveable { mutableStateOf("") }
        var asks by rememberSaveable { mutableStateOf(false) }
        Column(
            Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
            Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
            Alignment.CenterHorizontally,
        ) {
            if (me != null) {
                MyCard(me, onAccount)
                Spacer(Modifier.height(10.dp))
            }
            Image(painterResource(R.drawable.symbol), null, Modifier.size(104.dp))
            Words("Nekoyobu", size = 24, weight = FontWeight.Bold)
            Spacer(Modifier.height(10.dp))
            if (me == null) Field(stringResource(R.string.name), name) { name = it.take(32) }
            Field(stringResource(R.string.invite), invite) { invite = it }
            val trouble = if (lacksMicrophone) R.string.needs_microphone else trouble(shown.trouble)
            if (trouble != null) Words(stringResource(trouble), color = Dark.danger, size = 14)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                Press(stringResource(R.string.paste), Modifier.weight(1f)) {
                    val clip = getSystemService(ClipboardManager::class.java).primaryClip
                    clip?.getItemAt(0)?.coerceToText(this@MainActivity)?.let { invite = it.toString().trim() }
                }
                val isReady = (me != null || name.isNotBlank()) && invite.isNotBlank()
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

    /** Quem entra em uma ligação direta fica sabendo antes que os outros podem ver o IP. */
    @Composable
    private fun Caution(onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.direct_title), size = 19, weight = FontWeight.Bold) },
        text = { Words(stringResource(R.string.direct_text), color = Dark.secondary) },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = { Press(stringResource(R.string.direct_go), kind = Kind.Main, onPress = onYes) },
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
                    shown = Shown()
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
                    val label = when (out) {
                        Out.Speaker -> stringResource(R.string.speaker)
                        Out.Ear -> stringResource(R.string.ear)
                        is Out.Other -> out.name.ifEmpty { stringResource(R.string.headset) }
                    }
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
            Box(Modifier.align(Alignment.Center)) { Avatar(face.name, index, 60.dp) }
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
        else -> R.string.lost
    }
}
