package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.media.Image
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.util.Size
import android.view.OrientationEventListener
import android.view.Surface
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import java.nio.ByteBuffer
import java.util.concurrent.Executors

/** O que os outros pedem da minha câmera. `keyframes` cresce quando alguém precisa de uma imagem completa. */
data class Wish(val isWatched: Boolean, val bitrate: Int, val keyframes: Int)

/**
 * A câmera deste celular, uma só para o app inteiro. Aberta, só eu a vejo. No ar, os quadros viram H.264 no próprio
 * aparelho e seguem para o Rust, e só enquanto alguém assiste.
 */
object Lens {
    var isOpen by mutableStateOf(false)
        private set
    var isOnAir by mutableStateOf(false)
        private set
    var isFront by mutableStateOf(true)
        private set
    var hasFailed by mutableStateOf(false)
        private set

    @Volatile
    var wish = Wish(false, 0, 0)

    @Volatile
    private var told: Size? = null
    private var cameras: ProcessCameraProvider? = null
    /** A tela que a mostra espera por ela. */
    private var preview by mutableStateOf<Preview?>(null)
    private var analysis: ImageAnalysis? = null
    private var turning: OrientationEventListener? = null
    private val worker = Executors.newSingleThreadExecutor()
    private val encoder = Encoder()

    fun open(context: Context, owner: LifecycleOwner) {
        isOpen = true
        hasFailed = false
        val coming = ProcessCameraProvider.getInstance(context)
        coming.addListener({
            cameras = runCatching { coming.get() }.getOrNull()
            if (isOpen) bind(owner) else cameras?.unbindAll()
        }, ContextCompat.getMainExecutor(context))
        turning = object : OrientationEventListener(context) {
            override fun onOrientationChanged(angle: Int) {
                if (angle == ORIENTATION_UNKNOWN) return
                analysis?.targetRotation = when (angle) {
                    in 45..134 -> Surface.ROTATION_270
                    in 135..224 -> Surface.ROTATION_180
                    in 225..314 -> Surface.ROTATION_90
                    else -> Surface.ROTATION_0
                }
            }
        }.also { it.enable() }
    }

    private fun bind(owner: LifecycleOwner) {
        val cameras = cameras ?: return fail()
        val wanted = if (isFront) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
        val other = if (isFront) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA
        val camera = listOf(wanted, other).firstOrNull { runCatching { cameras.hasCamera(it) }.getOrDefault(false) } ?: return fail()
        isFront = camera == CameraSelector.DEFAULT_FRONT_CAMERA
        val sizes = ResolutionSelector.Builder()
            .setAspectRatioStrategy(AspectRatioStrategy.RATIO_16_9_FALLBACK_AUTO_STRATEGY)
            .setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER))
            .build()
        val shown = preview ?: Preview.Builder().setResolutionSelector(sizes).build()
        val read = ImageAnalysis.Builder().setResolutionSelector(sizes)
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_YUV_420_888)
            // A imagem já sai em pé: quem assiste não sabe como eu seguro o celular.
            .setOutputImageRotationEnabled(true)
            .build()
        read.setAnalyzer(worker) { image -> image.use(::take) }
        preview = shown
        analysis = read
        cameras.unbindAll()
        runCatching { cameras.bindToLifecycle(owner, camera, shown, read) }.onFailure { fail() }
    }

    private fun fail() {
        close()
        hasFailed = true
    }

    /** Na thread da câmera. */
    private fun take(image: ImageProxy) {
        if (!isOnAir) return
        // O H.264 só trabalha com lados pares.
        val size = Size(image.width and 1.inv(), image.height and 1.inv())
        if (told != size) {
            told = size
            Native.camera(size.width, size.height, RATE)
        }
        val now = wish
        if (now.isWatched) runCatching { encoder.feed(image, size, now) }.onFailure { encoder.close() } else encoder.close()
    }

    fun goOnAir() {
        told = null
        isOnAir = true
    }

    fun flip(owner: LifecycleOwner) {
        isFront = !isFront
        bind(owner)
    }

    fun close() {
        val wasOnAir = isOnAir
        isOpen = false
        isOnAir = false
        turning?.disable()
        turning = null
        cameras?.unbindAll()
        preview = null
        analysis = null
        worker.execute {
            encoder.close()
            told = null
            if (wasOnAir) Native.camera(0, 0, 0)
        }
    }

    /** O app saiu da tela: o Android para a câmera, e o Rust a desliga para os outros até a volta. */
    fun rest() = worker.execute { encoder.close() }

    fun show(view: PreviewView) {
        preview?.surfaceProvider = view.surfaceProvider
    }

    const val RATE = 30
}

/** Os quadros da câmera em H.264, pelo aparelho. Só na thread dela. */
private class Encoder {
    private var codec: MediaCodec? = null
    private var size = Size(0, 0)
    private var bitrate = 0
    private var keyframes = -1
    private var at = 0L
    /** O que explica os quadros seguintes: vai junto de cada imagem completa. */
    private var head = ByteArray(0)

    fun feed(image: ImageProxy, wanted: Size, wish: Wish) {
        // A câmera pode dar mais quadros do que se manda.
        val now = System.nanoTime() / 1000
        if (now - at < 1_000_000L / Lens.RATE * 3 / 4) return
        if (codec == null || size != wanted) open(wanted, wish)
        val codec = codec ?: return
        if (wish.bitrate != bitrate) {
            bitrate = wish.bitrate
            codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, bitrate) })
        }
        if (wish.keyframes != keyframes) {
            keyframes = wish.keyframes
            codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
        }
        send(codec)
        val index = codec.dequeueInputBuffer(10_000)
        if (index >= 0) {
            at = now
            val to = (codec.getInputImage(index) ?: error("sem imagem")).planes
            val from = image.planes
            copy(from[0], to[0], size.width, size.height)
            val (width, height) = size.width / 2 to size.height / 2
            when (if (order == Order.Unknown) orderOf(to).also { order = it } else order) {
                Order.BlueFirst -> blend(from[1], from[2], to[1], to[2], width, height)
                Order.RedFirst -> blend(from[2], from[1], to[2], to[1], width, height)
                else -> for (plane in 1..2) copy(from[plane], to[plane], width, height)
            }
            codec.queueInputBuffer(index, 0, size.width * size.height * 3 / 2, now, 0)
            // Espera por ele um pouco: sem isto, cada quadro só sairia quando a câmera desse o seguinte.
            send(codec, 12_000)
        }
    }

    private fun open(wanted: Size, wish: Wish) {
        close()
        size = wanted
        bitrate = wish.bitrate
        keyframes = wish.keyframes
        order = Order.Unknown
        // Nem todo aparelho aceita o pedido de não guardar quadros.
        if (runCatching { start(format(isPrompt = true)) }.isFailure) {
            close()
            start(format(isPrompt = false))
        }
    }

    private fun start(format: MediaFormat) {
        val made = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        codec = made
        made.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        made.start()
    }

    private fun format(isPrompt: Boolean) =
        MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            setInteger(MediaFormat.KEY_BIT_RATE, bitrate.coerceAtLeast(300_000))
            setInteger(MediaFormat.KEY_FRAME_RATE, Lens.RATE)
            // Só quando alguém pede: uma completa a cada tanto gastaria a internet dos outros.
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 60)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            if (isPrompt) {
                setInteger(MediaFormat.KEY_LATENCY, 1)
                setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
            }
        }

    /** `patience`: quanto esperar pelo primeiro, em milionésimos. */
    private fun send(codec: MediaCodec, patience: Long = 0) {
        val about = MediaCodec.BufferInfo()
        var wait = patience
        while (true) {
            val index = codec.dequeueOutputBuffer(about, wait)
            if (index >= 0) wait = 0
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) continue
            if (index < 0) return
            val data = ByteArray(about.size)
            codec.getOutputBuffer(index)?.apply { position(about.offset) }?.get(data)
            codec.releaseOutputBuffer(index, false)
            when {
                about.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0 -> head = data
                about.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0 && !explains(data) -> Native.picture(head + data)
                data.isNotEmpty() -> Native.picture(data)
            }
        }
    }

    /** Já começa pela explicação: alguns aparelhos a repetem sozinhos. */
    private fun explains(data: ByteArray): Boolean {
        val start = data.indexOf(1)
        return start in 2..3 && data.size > start + 1 && data[start + 1].toInt() and 0x1f == 7
    }

    fun close() {
        codec?.let {
            runCatching { it.stop() }
            it.release()
        }
        codec = null
        head = ByteArray(0)
    }

    /** Como este aparelho guarda as duas cores: separadas, ou uma amostra de cada, alternadas. */
    private enum class Order { Unknown, Apart, BlueFirst, RedFirst }

    private var order = Order.Unknown

    /** Os dois lugares podem ser o mesmo, com um passo de diferença: escreve em um e olha no outro. */
    private fun orderOf(to: Array<Image.Plane>): Order {
        val (blue, red) = to[1].buffer to to[2].buffer
        val isMixed = to[1].pixelStride == 2 && to[2].pixelStride == 2 && to[1].rowStride == to[2].rowStride
        if (!isMixed || blue.capacity() < 2 || red.capacity() < 2) return Order.Apart
        fun leads(first: ByteBuffer, second: ByteBuffer): Boolean {
            first.put(1, 7)
            second.put(0, 9)
            return first.get(1).toInt() == 9
        }
        return if (leads(blue, red)) Order.BlueFirst else if (leads(red, blue)) Order.RedFirst else Order.Apart
    }

    private var line = ByteArray(0)
    private var other = ByteArray(0)
    private var both = ByteArray(0)

    /**
     * As duas cores alternadas, em uma escrita por linha. Ler o que já estava lá, para pôr uma de cada vez, sairia
     * caro: a memória do codificador é lenta de ler.
     */
    private fun blend(
        one: ImageProxy.PlaneProxy, two: ImageProxy.PlaneProxy, first: Image.Plane, second: Image.Plane, width: Int, height: Int,
    ) {
        val (readOne, readTwo) = (width - 1) * one.pixelStride + 1 to (width - 1) * two.pixelStride + 1
        if (line.size < readOne) line = ByteArray(readOne)
        if (other.size < readTwo) other = ByteArray(readTwo)
        if (both.size < width * 2) both = ByteArray(width * 2)
        for (row in 0 until height) {
            one.buffer.position(row * one.rowStride)
            one.buffer.get(line, 0, readOne)
            two.buffer.position(row * two.rowStride)
            two.buffer.get(other, 0, readTwo)
            var (a, b) = 0 to 0
            for (at in 0 until width) {
                both[at * 2] = line[a]
                both[at * 2 + 1] = other[b]
                a += one.pixelStride
                b += two.pixelStride
            }
            first.buffer.position(row * first.rowStride)
            // A última amostra de todas só cabe no segundo.
            val isLast = row == height - 1
            first.buffer.put(both, 0, if (isLast) width * 2 - 1 else width * 2)
            if (isLast) second.buffer.put(row * second.rowStride + (width - 1) * second.pixelStride, both[width * 2 - 1])
        }
    }

    /** Uma cor no lugar só dela. Entre duas amostras pode haver algo que não é nosso, e fica como está. */
    private fun copy(from: ImageProxy.PlaneProxy, into: Image.Plane, width: Int, height: Int) {
        val (fromStep, intoStep) = from.pixelStride to into.pixelStride
        val (read, write) = (width - 1) * fromStep + 1 to (width - 1) * intoStep + 1
        if (line.size < read) line = ByteArray(read)
        if (other.size < write) other = ByteArray(write)
        for (row in 0 until height) {
            from.buffer.position(row * from.rowStride)
            from.buffer.get(line, 0, read)
            into.buffer.position(row * into.rowStride)
            if (fromStep == 1 && intoStep == 1) {
                into.buffer.put(line, 0, width)
                continue
            }
            if (intoStep > 1) {
                into.buffer.get(other, 0, write)
                into.buffer.position(row * into.rowStride)
            }
            var (a, b) = 0 to 0
            repeat(width) {
                other[b] = line[a]
                a += fromStep
                b += intoStep
            }
            into.buffer.put(other, 0, write)
        }
    }
}

/** A minha câmera, como um espelho. */
@Composable
fun Mirror(modifier: Modifier) = AndroidView(
    { context ->
        PreviewView(context).apply {
            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
            scaleType = PreviewView.ScaleType.FILL_CENTER
        }
    },
    modifier,
    // Trocar de câmera refaz a prévia: o lugar dela é dito de novo.
    update = { if (Lens.isOpen) Lens.show(it) },
)

/** Só eu me vejo, até eu ligar. */
@Composable
fun LensSheet(onClose: () -> Unit, onFlip: () -> Unit, onGo: () -> Unit) = Sheet(onClose) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
        Words(stringResource(R.string.camera), Modifier.fillMaxWidth(), size = 18, weight = FontWeight.Bold)
        if (Lens.hasFailed) {
            Words(stringResource(R.string.camera_failed), color = Dark.danger)
        } else {
            Box(Modifier.height(320.dp)) {
                Mirror(Modifier.fillMaxHeight().aspectRatio(.75f).clip(RoundedCornerShape(14.dp)))
            }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
            Press(stringResource(R.string.flip_camera), Modifier.weight(1f), Icons.flip, onPress = onFlip)
            Press(stringResource(R.string.turn_on), Modifier.weight(1f), Icons.camera, Kind.Main, Lens.isOpen, onGo)
        }
    }
}
