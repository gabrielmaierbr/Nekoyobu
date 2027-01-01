package io.github.gabrielmaierbr.nekoyobu

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties

/** Quanto dura uma troca, em milésimos: o bastante para se ver de onde veio, sem fazer ninguém esperar. */
const val PACE = 200

private fun <T> pace() = tween<T>(PACE, easing = FastOutSlowInEasing)

/**
 * Uma tela. `key` diz qual é, e `depth`, quantos passos ela está para dentro: ir para dentro vem da direita, e voltar,
 * da esquerda. Na mesma altura, como entre as abas, `order` diz o lado. O que sai continua a mostrar `now`, o que havia
 * nela por último.
 */
class Scene<out T>(val key: String, val depth: Int, val now: T, val order: Int = 0)

/** Como as telas trocam. `isTall`: uma cobre a outra de baixo para cima, como a chamada. */
@Composable
fun <T> Stage(scene: Scene<T>, modifier: Modifier = Modifier, isTall: Boolean = false, content: @Composable (Scene<T>) -> Unit) =
    AnimatedContent(
        scene,
        modifier,
        transitionSpec = { shift(initialState, targetState, isTall) },
        contentKey = { it.key },
        label = "tela",
    ) { content(it) }

private fun <T> shift(from: Scene<T>, to: Scene<T>, isTall: Boolean): ContentTransform {
    val isDeeper = if (from.depth == to.depth) to.order > from.order else to.depth > from.depth
    val sign = if (isDeeper) 1 else -1
    val enters = if (isTall) slideInVertically(pace()) { sign * it / 10 } else slideInHorizontally(pace()) { sign * it / 6 }
    val leaves = if (isTall) slideOutVertically(pace()) { -sign * it / 10 } else slideOutHorizontally(pace()) { -sign * it / 6 }
    // O tamanho é o da tela: nada para ajustar.
    return ContentTransform(fadeIn(pace()) + enters, fadeOut(pace()) + leaves, sizeTransform = null)
}

/** O que aparece e some no meio de uma tela abre o lugar dele aos poucos. Ao sair, mostra o que havia por último. */
@Composable
fun <T : Any> Unfold(value: T?, content: @Composable (T) -> Unit) {
    var last by remember { mutableStateOf(value) }
    if (value != null) last = value
    AnimatedVisibility(
        value != null,
        enter = fadeIn(pace()) + expandVertically(pace()),
        exit = fadeOut(pace()) + shrinkVertically(pace()),
        label = "parte",
    ) { last?.let { content(it) } }
}

/** Esta janela entra e sai suave. Quem a tira da tela não espera: o Android termina o movimento sozinho. */
@Composable
fun Softly(style: Int = R.style.Soft) {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window ?: return
    remember(window) {
        window.apply {
            setWindowAnimations(style)
            setDimAmount(.6f)
        }
    }
}

/** A do Material, com o movimento do programa. */
@Composable
fun AlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    dismissButton: (@Composable () -> Unit)? = null,
    title: (@Composable () -> Unit)? = null,
    text: (@Composable () -> Unit)? = null,
    shape: Shape,
    containerColor: Color,
) = androidx.compose.material3.AlertDialog(
    onDismissRequest = onDismissRequest,
    confirmButton = {
        Softly()
        confirmButton()
    },
    dismissButton = dismissButton,
    title = title,
    text = text,
    shape = shape,
    containerColor = containerColor,
)

/** Logo acima do que o abriu, sem sair da tela. Sem lugar em cima, vai para baixo. */
private class Above(private val gap: Int) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize,
    ): IntOffset {
        val x = anchorBounds.center.x - popupContentSize.width / 2
        val above = anchorBounds.top - gap - popupContentSize.height
        return IntOffset(
            x.coerceIn(gap, maxOf(gap, windowSize.width - popupContentSize.width - gap)),
            if (above >= gap) above else anchorBounds.bottom + gap,
        )
    }
}

/** Uma prévia que um toque abre, e o seguinte fecha, em qualquer lugar. */
@Composable
fun Balloon(isOpen: MutableTransitionState<Boolean>, content: @Composable ColumnScope.() -> Unit) {
    if (!isOpen.currentState && !isOpen.targetState) return
    val gap = with(LocalDensity.current) { 6.dp.roundToPx() }
    Popup(Above(gap), { isOpen.targetState = false }, PopupProperties(focusable = true)) {
        AnimatedVisibility(
            isOpen,
            enter = fadeIn(pace()) + slideInVertically(pace()) { it / 8 },
            exit = fadeOut(pace()) + slideOutVertically(pace()) { it / 8 },
            label = "prévia",
        ) {
            val shape = RoundedCornerShape(10.dp)
            Column(
                Modifier.background(Dark.surface, shape).border(BorderStroke(1.dp, Dark.edge), shape)
                    .padding(horizontal = 14.dp, vertical = 10.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterHorizontally,
                content,
            )
        }
    }
}

/** Uma linha de uma lista: a nova aparece aos poucos, e as outras dão lugar a ela. */
@Composable
fun LazyItemScope.moves() = Modifier.animateItem(pace(), pace(), pace())

/** Quem está no fim da conversa vê a mensagem nova subir. Quem lê as de antes fica onde está. */
@Composable
fun Follows(list: LazyListState, newest: Any?) = LaunchedEffect(newest) {
    if (list.firstVisibleItemIndex <= 2) list.animateScrollToItem(0)
}

/** Um nome para cada linha, que não muda quando chega outra. Da mais velha à mais nova. */
fun keysOf(lines: List<Said>): List<String> {
    val seen = HashMap<String, Int>()
    return lines.map {
        val one = "${it.at} ${it.isMine} ${it.by} ${it.file?.name} ${it.text.hashCode()}"
        val count = seen.merge(one, 1, Int::plus)
        "$one $count"
    }
}
