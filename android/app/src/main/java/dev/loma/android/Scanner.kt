package dev.loma.android

import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.LuminanceSource
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import kotlinx.coroutines.awaitCancellation

/** กล้องสแกน QR ภาพประมวลผลในเครื่องเท่านั้น */
@Composable
fun Scanner(onCancel: () -> Unit, onCode: (String) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val found by rememberUpdatedState(onCode)
    val preview = remember { PreviewView(context) }
    var failed by remember { mutableStateOf(false) }

    LaunchedEffect(owner) {
        val worker = Executors.newSingleThreadExecutor()
        var provider: ProcessCameraProvider? = null
        try {
            provider = ProcessCameraProvider.awaitInstance(context)
            val screen = Preview.Builder().build().apply { surfaceProvider = preview.surfaceProvider }
            val analysis = ImageAnalysis.Builder()
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .build()
            var done = false
            analysis.setAnalyzer(worker) { image ->
                val code = image.use(::readQr)
                if (code != null) preview.post { if (!done) { done = true; found(code) } }
            }
            provider.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, screen, analysis)
            awaitCancellation()
        } catch (e: IllegalArgumentException) {
            failed = true // ไม่มีกล้องหลัง
        } catch (e: IllegalStateException) {
            if (e is kotlin.coroutines.cancellation.CancellationException) throw e
            failed = true
        } finally {
            provider?.unbindAll()
            worker.shutdown()
        }
    }

    Box(Modifier.fillMaxSize()) {
        AndroidView({ preview }, Modifier.fillMaxSize())
        Text(
            if (failed) "เปิดกล้องไม่ได้" else "เล็งไปที่ QR จากคำสั่ง loma pair",
            Modifier.align(Alignment.TopCenter).safeDrawingPadding().padding(24.dp),
            color = Color.White,
        )
        Button(onCancel, Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(24.dp)) { Text("ยกเลิก") }
    }
}

private fun readQr(image: ImageProxy): String? {
    val plane = image.planes[0]
    val bytes = ByteArray(plane.buffer.remaining()).also { plane.buffer.get(it) }
    // แถวสุดท้ายอาจสั้นกว่า rowStride
    val padded = bytes.copyOf(plane.rowStride * image.height)
    return decodeQr(PlanarYUVLuminanceSource(padded, plane.rowStride, image.height, 0, 0, image.width, image.height, false))
}

/** ลองกลับสีด้วย เผื่อเทอร์มินัลพื้นมืด */
internal fun decodeQr(source: LuminanceSource): String? = listOf(source, source.invert()).firstNotNullOfOrNull {
    try {
        QRCodeReader().decode(BinaryBitmap(HybridBinarizer(it)), HINTS).text
    } catch (_: ReaderException) {
        null
    }
}

private val HINTS = mapOf(
    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
    DecodeHintType.TRY_HARDER to true,
)
