package io.github.gabrielmaierbr.nekoyobu

import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.view.Surface
import android.view.TextureView
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** O maior lado, o menor e os pontos por segundo que o aparelho diz abrir em H.264. Nada, se ele não disser. */
fun reach(): LongArray? = runCatching {
    val codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    try {
        val video = codec.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).videoCapabilities ?: return null
        val (wide, high) = video.supportedWidths.upper to video.supportedHeights.upper
        // Os pontos por segundo, no tamanho em que o aparelho rende mais.
        val sizes = listOf(3840 to 2160, 2560 to 1440, 1920 to 1080, 1280 to 720).filter { (w, h) -> video.isSizeSupported(w, h) }
        val rate = sizes.maxOfOrNull { (w, h) -> (video.getSupportedFrameRatesFor(w, h).upper * w * h).toLong() } ?: return null
        longArrayOf(maxOf(wide, high).toLong(), minOf(wide, high).toLong(), rate)
    } finally {
        codec.release()
    }
}.getOrNull()

/** Os formatos de vídeo que este celular abre sem gastar o processador. O H.264, todos abrem. */
fun plays(): List<String> {
    val opens = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
        .any { !it.isEncoder && it.isHardwareAccelerated && it.supportedTypes.contains("video/av01") }
    return if (opens) listOf("av1") else emptyList()
}

/**
 * A tela ou a câmera de alguém. O Rust abre os quadros direto aqui dentro. `fills`: enche o lugar, cortando o que
 * sobra. Senão, aparece inteira.
 */
@Composable
fun Live(person: Long, isCamera: Boolean, feed: Feed, fills: Boolean, modifier: Modifier = Modifier) = BoxWithConstraints(
    modifier.clipToBounds(),
    Alignment.Center,
) {
    val shape = feed.width.toFloat() / feed.height.coerceAtLeast(1)
    val isWider = shape > maxWidth / maxHeight
    val (width, height) = if (isWider == fills) maxHeight * shape to maxHeight else maxWidth to maxWidth / shape
    key(person, isCamera) {
        AndroidView({ context ->
            TextureView(context).apply {
                keepScreenOn = !isCamera
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    private var surface: Surface? = null

                    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                        surface = Surface(texture).also { Native.window(person, isCamera, it, true) }
                    }

                    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit

                    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = Unit

                    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                        surface?.let {
                            // Só volta depois de o Rust largar este lugar.
                            Native.window(person, isCamera, it, false)
                            it.release()
                        }
                        surface = null
                        return true
                    }
                }
            }
        }, Modifier.requiredSize(width, height))
    }
}

/** Quanto uma tela está aproximada, e para onde foi levada. */
class Near {
    var by by mutableFloatStateOf(1f)
        private set
    var at by mutableStateOf(Offset.Zero)
        private set

    /** O que está entre os dedos fica entre eles. `around`: a partir do meio. */
    fun change(zoom: Float, move: Offset, around: Offset, size: IntSize) {
        val next = (by * zoom).coerceIn(1f, 8f)
        val grown = next / by
        val (x, y) = size.width * (next - 1) / 2 to size.height * (next - 1) / 2
        val to = around + (at - around) * grown + move
        by = next
        at = Offset(to.x.coerceIn(-x, x), to.y.coerceIn(-y, y))
    }

    /** Aos poucos, até a imagem inteira. */
    suspend fun leave() {
        val (from, place) = by to at
        animate(1f, 0f, animationSpec = tween(PACE)) { left, _ ->
            by = 1 + (from - 1) * left
            at = place * left
        }
    }
}

/** Dois dedos aproximam, e um leva a imagem. Inteira, um dedo só é de quem está em volta, como o rolar da página. */
private fun Modifier.nears(near: Near) = pointerInput(near) {
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false)
        do {
            val event = awaitPointerEvent()
            val fingers = event.changes.count { it.pressed }
            if (fingers > 1 || near.by > 1f) {
                val middle = event.calculateCentroid()
                if (middle != Offset.Unspecified) {
                    near.change(event.calculateZoom(), event.calculatePan(), middle - Offset(size.width / 2f, size.height / 2f), size)
                }
                event.changes.forEach { if (it.positionChanged()) it.consume() }
            }
        } while (event.changes.any { it.pressed })
    }
}

private fun Modifier.shown(near: Near) = graphicsLayer {
    scaleX = near.by
    scaleY = near.by
    translationX = near.at.x
    translationY = near.at.y
}

/** A tela de alguém no alto da chamada, com as pessoas embaixo. Dois dedos a aproximam. */
@Composable
fun Watched(face: Face, screen: Feed, onWide: () -> Unit, onStop: () -> Unit) = Box(
    Modifier.fillMaxWidth().background(Color.Black).clipToBounds(),
    Alignment.Center,
) {
    val near = remember(face.id) { Near() }
    val scope = rememberCoroutineScope()
    Live(
        face.id,
        false,
        screen,
        fills = false,
        Modifier.fillMaxWidth().heightIn(max = 420.dp).aspectRatio(screen.width.toFloat() / screen.height.coerceAtLeast(1))
            .nears(near).pointerInput(near) { detectTapGestures(onDoubleTap = { scope.launch { near.leave() } }) }.shown(near),
    )
    Words(
        stringResource(R.string.screen_of, face.name),
        Modifier.align(Alignment.TopStart).padding(10.dp).background(Color.Black.copy(alpha = .6f), RoundedCornerShape(7.dp))
            .padding(horizontal = 9.dp, vertical = 5.dp),
        size = 12,
        weight = FontWeight.SemiBold,
        lines = 1,
    )
    if (face.isDark) {
        Words(stringResource(R.string.too_much), Modifier.align(Alignment.Center).padding(20.dp), color = Color.White, align = TextAlign.Center)
    }
    Row(
        Modifier.align(Alignment.BottomEnd).padding(6.dp).background(Color.Black.copy(alpha = .6f), RoundedCornerShape(10.dp)),
    ) {
        Mark(Icons.close, stringResource(R.string.stop_watching), Color.White, onStop)
        Mark(Icons.expand, stringResource(R.string.full_screen), Color.White, onWide)
    }
}

/** A tela de alguém tomando o celular inteiro. Tocar mostra e esconde os botões, e dois dedos a aproximam. */
@Composable
fun Wide(call: Shown, face: Face, screen: Feed, onBack: () -> Unit, onVolume: () -> Unit, tools: @Composable () -> Unit) {
    var shows by rememberSaveable { mutableStateOf(true) }
    var touched by remember { mutableStateOf(0) }
    val near = remember(face.id) { Near() }
    val scope = rememberCoroutineScope()
    LaunchedEffect(shows, touched, call.muted, call.deafened) {
        if (shows) {
            delay(4000)
            shows = false
        }
    }
    Box(
        Modifier.fillMaxSize().background(Color.Black)
            .nears(near)
            .pointerInput(near) {
                detectTapGestures(onDoubleTap = { scope.launch { near.leave() } }) { shows = !shows }
            },
        Alignment.Center,
    ) {
        Live(
            face.id,
            false,
            screen,
            fills = false,
            Modifier.fillMaxSize().shown(near),
        )
        if (shows) {
            Row(
                Modifier.align(Alignment.TopCenter).fillMaxWidth().background(Color.Black.copy(alpha = .55f))
                    .padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Mark(Icons.back, stringResource(R.string.back), Color.White, onBack)
                Words(stringResource(R.string.screen_of, face.name), Modifier.weight(1f), weight = FontWeight.Bold, lines = 1)
                call.people.firstOrNull { it.speaking && !it.isMe }?.let {
                    Words(
                        stringResource(R.string.speaking, it.name),
                        Modifier.padding(end = 8.dp),
                        size = 13,
                        color = Dark.success,
                        lines = 1,
                    )
                }
                Mark(Icons.gear, stringResource(R.string.screen_options), Color.White, onVolume)
            }
            Row(
                // Um toque entre os botões não os esconde.
                Modifier.align(Alignment.BottomCenter).padding(bottom = 14.dp)
                    .background(Color.Black.copy(alpha = .55f), RoundedCornerShape(16.dp))
                    .clickable(remember { MutableInteractionSource() }, null) { touched += 1 }.padding(9.dp),
                Arrangement.spacedBy(9.dp),
            ) { tools() }
        }
    }
}
