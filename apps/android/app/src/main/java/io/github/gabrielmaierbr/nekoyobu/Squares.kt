package io.github.gabrielmaierbr.nekoyobu

import android.util.Log
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import java.util.concurrent.Executors
import kotlinx.coroutines.awaitCancellation

/** A câmera de trás, à procura de um código em quadradinhos. Nada do que ela vê sai daqui. */
@Composable
fun Squares(modifier: Modifier = Modifier, onRead: (String) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val read by rememberUpdatedState(onRead)
    val view = remember {
        PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE }
    }
    LaunchedEffect(owner) {
        val provider = runCatching { ProcessCameraProvider.awaitInstance(context) }.getOrNull()
        val worker = Executors.newSingleThreadExecutor()
        try {
            val preview = Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }
            val finder = ImageAnalysis.Builder()
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .build()
            finder.setAnalyzer(worker) { image ->
                image.use(::squaresIn)?.let { words -> view.post { read(words) } }
            }
            provider?.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, finder)
            awaitCancellation()
        } catch (trouble: IllegalArgumentException) {
            // Sem câmera de trás, resta digitar.
            Log.w("nekoyobu", "a câmera não abriu", trouble)
        } finally {
            provider?.unbindAll()
            worker.shutdown()
        }
    }
    AndroidView({ view }, modifier)
}

private val reader = MultiFormatReader().apply {
    setHints(
        mapOf(
            DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
            DecodeHintType.TRY_HARDER to true,
            // O código pode ser claro sobre escuro.
            DecodeHintType.ALSO_INVERTED to true,
        ),
    )
}

/** Só a luz importa: é a primeira das três partes da imagem. */
private fun squaresIn(image: ImageProxy): String? {
    val light = image.planes[0]
    val bytes = ByteArray(light.buffer.remaining()).also(light.buffer::get)
    val source = PlanarYUVLuminanceSource(
        bytes, light.rowStride, bytes.size / light.rowStride,
        0, 0, minOf(image.width, light.rowStride), minOf(image.height, bytes.size / light.rowStride),
        false,
    )
    return try {
        reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
    } catch (_: NotFoundException) {
        null
    } finally {
        reader.reset()
    }
}
