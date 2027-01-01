package io.github.gabrielmaierbr.nekoyobu

import android.media.AudioManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.delay

/** Uma folha que sobe de baixo. Tocar fora, ou voltar, fecha. */
@Composable
fun Sheet(onClose: () -> Unit, content: @Composable () -> Unit) = Dialog(
    onClose,
    DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
) {
    Softly(R.style.Rise)
    Rising(onClose, content)
}

@Composable
private fun Rising(onClose: () -> Unit, content: @Composable () -> Unit) = Box(Modifier.fillMaxSize().systemBarsPadding().imePadding()) {
    val silent = remember { MutableInteractionSource() }
    // O que há atrás escurece aos poucos: é a janela que faz isso.
    Box(Modifier.fillMaxSize().clickable(silent, null, onClick = onClose))
    val shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp)
    Box(
        Modifier.align(Alignment.BottomCenter).fillMaxWidth().background(Dark.surface, shape)
            .border(BorderStroke(2.dp, Dark.edge), shape)
            // O toque nela não a fecha.
            .clickable(remember { MutableInteractionSource() }, null) {}.padding(18.dp),
    ) { content() }
}

/** A chamada em andamento, embaixo das outras telas. Tocar nela volta à chamada. */
@Composable
fun CallBar(call: Shown, onOpen: () -> Unit, onMute: () -> Unit, onDeafen: () -> Unit, onLeave: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp).background(Dark.surface, shape)
            .border(BorderStroke(2.dp, Dark.success), shape).clickable(role = Role.Button, onClick = onOpen)
            .padding(start = 14.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Words(call.room.ifEmpty { "Nekoyobu" }, weight = FontWeight.Bold, lines = 1)
            val about = when {
                call.calling != null -> stringResource(R.string.calling)
                call.stage == "in_call" -> stringResource(R.string.in_call, call.people.size)
                call.stage == "waiting" -> stringResource(R.string.waiting)
                else -> stringResource(R.string.entering)
            }
            Words(about, size = 12, color = Dark.success, lines = 1)
        }
        Mark(
            if (call.muted) Icons.micOff else Icons.mic,
            stringResource(if (call.muted) R.string.unmute else R.string.mute),
            if (call.muted) Dark.hushed else Dark.text,
            onMute,
        )
        Mark(
            if (call.deafened) Icons.headphonesOff else Icons.headphones,
            stringResource(R.string.deafen),
            if (call.deafened) Dark.danger else Dark.text,
            onDeafen,
        )
        Mark(Icons.exit, stringResource(R.string.leave), Dark.danger, onLeave)
    }
}

/** Quem está no canal de voz, e como quero entrar nele. */
@Composable
fun Lobby(
    room: Room,
    isDirect: Boolean,
    isElsewhere: Boolean,
    trouble: String?,
    onClose: () -> Unit,
    onChat: () -> Unit,
    onDrop: () -> Unit,
    onEnter: (Boolean, Boolean) -> Unit,
) {
    val context = LocalContext.current
    val saved = remember { context.getSharedPreferences("telas", android.content.Context.MODE_PRIVATE) }
    var muted by remember { mutableStateOf(saved.getBoolean("mudo", false)) }
    var deafened by remember { mutableStateOf(false) }
    val sound = remember { context.getSystemService(AudioManager::class.java) }
    // O fone pode ser ligado com a folha aberta.
    LaunchedEffect(Unit) {
        Hearing.wanted = null
        while (true) {
            Hearing.look(sound)
            delay(1000)
        }
    }
    Sheet(onClose) {
        Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
            Row(Modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                Icon(Icons.sound, null, Modifier.size(20.dp), Dark.success)
                Words(room.name, Modifier.weight(1f), size = 19, weight = FontWeight.Bold, lines = 1)
                if (room.talk != null) {
                    if (room.unread > 0) Unread(room.unread)
                    Mark(Icons.chat, stringResource(R.string.chat), onPress = onChat)
                }
                if (room.canClose) Mark(Icons.trash, stringResource(R.string.room_close), Dark.danger, onDrop)
            }
            room.player?.let {
                Row(Modifier, Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
                    Portrait(it.name, 1, 34.dp, it.face)
                    Column {
                        Words(it.name, weight = FontWeight.SemiBold, lines = 1)
                        Words(it.title, size = 12, color = Dark.success, lines = 1)
                    }
                }
            }
            People(room)
            if (isElsewhere) Words(stringResource(R.string.leaves_other), color = Dark.hushed, size = 14)
            if (isDirect) Words(stringResource(R.string.direct_text), color = Dark.secondary, size = 13)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                Press(
                    stringResource(R.string.microphone),
                    Modifier.weight(1f),
                    if (muted || deafened) Icons.micOff else Icons.mic,
                    if (muted || deafened) Kind.Hushed else Kind.Plain,
                ) {
                    // Falar é também ouvir, como na chamada.
                    muted = !(muted || deafened)
                    deafened = false
                    saved.edit().putBoolean("mudo", muted).apply()
                }
                Press(
                    stringResource(R.string.deafen),
                    Modifier.weight(1f),
                    if (deafened) Icons.headphonesOff else Icons.headphones,
                    if (deafened) Kind.Danger else Kind.Plain,
                ) { deafened = !deafened }
            }
            Words(stringResource(R.string.hear_by), color = Dark.muted, size = 13, weight = FontWeight.SemiBold)
            (listOf(Out.Speaker, Out.Ear) + Hearing.others).chunked(2).forEach { pair ->
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                    for (out in pair) {
                        Press(outName(out), Modifier.weight(1f), kind = if (out == Hearing.out) Kind.Main else Kind.Plain) {
                            Hearing.wanted = out
                            Hearing.look(sound)
                        }
                    }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
            if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
            Press(stringResource(R.string.join), Modifier.fillMaxWidth(), Icons.enter, Kind.Open) {
                onEnter(muted || deafened, deafened)
            }
        }
    }
}

@Composable
fun outName(out: Out) = when (out) {
    Out.Speaker -> stringResource(R.string.speaker)
    Out.Ear -> stringResource(R.string.ear)
    is Out.Other -> out.name.ifEmpty { stringResource(R.string.headset) }
}

@Composable
private fun People(room: Room) = Column(
    Modifier.fillMaxWidth().heightIn(max = 230.dp).verticalScroll(rememberScrollState()),
    Arrangement.spacedBy(9.dp),
) {
    if (room.people.isEmpty()) Words(stringResource(R.string.nobody_here), color = Dark.muted, size = 14)
    room.people.forEachIndexed { index, one ->
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
            Portrait(one.name, index + 1, 34.dp, one.face)
            Column(Modifier.weight(1f)) {
                Words(one.name, weight = FontWeight.SemiBold, lines = 1)
                if (one.isMe) Words(stringResource(R.string.other_device), size = 12, color = Dark.accent, lines = 1)
            }
            if (one.shares) Icon(Icons.screen, null, Modifier.size(17.dp), Dark.accent)
            when {
                one.deafened -> Icon(Icons.headphonesOff, null, Modifier.size(17.dp), Dark.danger)
                one.muted -> Icon(Icons.micOff, null, Modifier.size(17.dp), Dark.hushed)
            }
        }
    }
}
