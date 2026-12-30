package io.github.gabrielmaierbr.nekoyobu

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** O mesmo número de `TERMS` em `apps/desktop/src/app.rs`: quando ele muda, todos leem de novo. */
const val TERMS = 7

private const val PAGES = "https://github.com/gabrielmaierbr/Nekoyobu/blob/main"

private val ALL = listOf(
    R.string.terms_yours to R.string.terms_yours_text,
    R.string.terms_servers to R.string.terms_servers_text,
    R.string.terms_record to R.string.terms_record_text,
    R.string.terms_direct to R.string.terms_direct_text,
    R.string.terms_seen to R.string.terms_seen_text,
    R.string.terms_age to R.string.terms_age_text,
)

/** Antes de tudo, na primeira vez. */
@Composable
fun Terms(onLeave: () -> Unit, onOpen: (String) -> Unit, onAccept: () -> Unit) = Column(Modifier.fillMaxSize()) {
    Column(
        Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(20.dp),
        Arrangement.spacedBy(14.dp),
    ) {
        Row(Modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Image(painterResource(R.drawable.symbol), null, Modifier.size(44.dp))
            Words(stringResource(R.string.terms_title), size = 22, weight = FontWeight.Bold)
        }
        Words(stringResource(R.string.terms_agree), color = Dark.secondary, size = 14)
        for ((name, words) in ALL) {
            Line()
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Words(stringResource(name), weight = FontWeight.Bold)
                Words(stringResource(words), color = Dark.secondary, size = 14)
            }
        }
        Line()
        Row(Modifier, Arrangement.spacedBy(20.dp)) {
            for ((name, page) in listOf(R.string.terms to "TERMS.md", R.string.policy to "PRIVACY.md")) {
                Words(
                    stringResource(name),
                    Modifier.clickable(role = Role.Button) { onOpen("$PAGES/$page") }.padding(vertical = 10.dp),
                    size = 14,
                    weight = FontWeight.SemiBold,
                    color = Dark.accent,
                )
            }
        }
    }
    Line()
    Row(Modifier.fillMaxWidth().background(Dark.subtle).padding(14.dp), Arrangement.spacedBy(10.dp)) {
        Press(stringResource(R.string.leave), Modifier.weight(1f), onPress = onLeave)
        Press(stringResource(R.string.terms_accept), Modifier.weight(1.6f), kind = Kind.Main, onPress = onAccept)
    }
}
