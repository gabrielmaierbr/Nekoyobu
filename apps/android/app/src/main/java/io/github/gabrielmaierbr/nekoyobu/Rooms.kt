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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

private val shape = RoundedCornerShape(14.dp)

/** Entrar com um convite, ou voltar a uma sala. */
@Composable
fun Rooms(
    places: List<Place>,
    trouble: String?,
    onPaste: () -> String?,
    onJoin: (String) -> Unit,
    onOpen: (Place) -> Unit,
    onKeep: (Place, Boolean) -> Unit,
    onDrop: (Place) -> Unit,
) {
    var invite by rememberSaveable { mutableStateOf("") }
    // O que espera a pessoa dizer que aceita a ligação direta.
    var asks by remember { mutableStateOf<(() -> Unit)?>(null) }
    var drops by remember { mutableStateOf<Place?>(null) }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
        Arrangement.spacedBy(10.dp),
    ) {
        Words(stringResource(R.string.rooms), size = 22, weight = FontWeight.Bold)
        Field(stringResource(R.string.invite), invite) { invite = it }
        if (trouble != null) Words(trouble, color = Dark.danger, size = 14)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            Press(stringResource(R.string.paste), Modifier.weight(1f)) { onPaste()?.let { invite = it } }
            Press(stringResource(R.string.join), Modifier.weight(1f), Icons.enter, Kind.Main, invite.isNotBlank()) {
                val wanted = invite
                asks = { onJoin(wanted) }
            }
        }
        if (places.isEmpty()) Words(stringResource(R.string.no_rooms), Modifier.padding(top = 6.dp), color = Dark.muted)
        for ((isSaved, label) in listOf(true to R.string.rooms_saved, false to R.string.rooms_recent)) {
            val here = places.filter { it.isSaved == isSaved }
            if (here.isEmpty()) continue
            Words(
                stringResource(label),
                Modifier.padding(top = 8.dp),
                color = Dark.muted,
                size = 13,
                weight = FontWeight.SemiBold,
            )
            for (place in here) {
                Known(
                    place,
                    onOpen = { if (place.isDirect) asks = { onOpen(place) } else onOpen(place) },
                    onKeep = { onKeep(place, !place.isSaved) },
                    onDrop = { drops = place },
                )
            }
        }
    }
    asks?.let { go ->
        Caution(onNo = { asks = null }) {
            asks = null
            go()
        }
    }
    drops?.let { place ->
        AlertDialog(
            onDismissRequest = { drops = null },
            containerColor = Dark.surface,
            shape = RoundedCornerShape(16.dp),
            title = {
                Words(stringResource(R.string.room_forget_title, place.name), size = 19, weight = FontWeight.Bold)
            },
            text = { Words(stringResource(R.string.room_forget_text), color = Dark.secondary) },
            dismissButton = { Press(stringResource(R.string.cancel)) { drops = null } },
            confirmButton = {
                Press(stringResource(R.string.room_forget_go), kind = Kind.Danger) {
                    drops = null
                    onDrop(place)
                }
            },
        )
    }
}

@Composable
private fun Known(place: Place, onOpen: () -> Unit, onKeep: () -> Unit, onDrop: () -> Unit) = Row(
    Modifier.fillMaxWidth().clip(shape).background(Dark.surface).border(BorderStroke(2.dp, Dark.edge), shape)
        .clickable(role = Role.Button, onClick = onOpen).padding(start = 14.dp, end = 4.dp, top = 9.dp, bottom = 9.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Words(place.name, weight = FontWeight.Bold, size = 16, lines = 1)
        if (place.people.isNotEmpty()) Words(place.people.joinToString(", "), color = Dark.secondary, size = 13, lines = 1)
        Words(moment(place.last), color = Dark.muted, size = 12, lines = 1)
    }
    val keep = if (place.isSaved) R.string.room_unsave else R.string.room_save
    Sign(Icons.star, stringResource(keep), if (place.isSaved) Dark.accent else Dark.muted, onKeep)
    Sign(Icons.trash, stringResource(R.string.room_forget), Dark.muted, onDrop)
}

@Composable
private fun Sign(icon: ImageVector, label: String, color: Color, onPress: () -> Unit) = Box(
    Modifier.size(48.dp).clip(RoundedCornerShape(10.dp)).clickable(role = Role.Button, onClick = onPress),
    Alignment.Center,
) { Icon(icon, label, Modifier.size(21.dp), color) }

/** Quem entra em uma ligação direta fica sabendo antes que os outros podem ver o IP. */
@Composable
fun Caution(onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
    onDismissRequest = onNo,
    containerColor = Dark.surface,
    shape = RoundedCornerShape(16.dp),
    title = { Words(stringResource(R.string.direct_title), size = 19, weight = FontWeight.Bold) },
    text = { Words(stringResource(R.string.direct_text), color = Dark.secondary) },
    dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
    confirmButton = { Press(stringResource(R.string.direct_go), kind = Kind.Main, onPress = onYes) },
)
