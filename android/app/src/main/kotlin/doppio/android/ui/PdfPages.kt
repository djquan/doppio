package doppio.android.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import doppio.android.api.Document
import doppio.android.session.Session
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

/** A scan uses page numbers. A PDF with text keeps the bookmark from its text reader. */
@Composable
fun PdfPages(session: Session, doc: Document, close: () -> Unit) = key(doc.id, doc.contentId) {
    var paths by remember { mutableStateOf<List<String>?>(null) }
    val scan = doc.wordCount == 0L
    var selected by rememberSaveable { mutableIntStateOf(-1) }
    var moved by rememberSaveable { mutableStateOf(false) }
    fun go(index: Int) {
        moved = scan
        selected = index
    }
    var attempt by remember { mutableIntStateOf(0) }
    var loading by remember { mutableStateOf(true) }
    var page by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(selected, attempt) {
        loading = true
        page = null
        val pages = paths ?: session.offline.pageImages(doc.id, doc.contentId)
        if (pages.isNotEmpty()) {
            paths = pages
            if (selected !in pages.indices) {
                selected = if (scan && doc.progress < 1) (doc.progress * pages.size).roundToInt().coerceIn(pages.indices) else 0
                return@LaunchedEffect
            }
            val index = selected
            val image = session.offline.openPage(pages[index])
            page = image?.asImageBitmap()
            if (image != null && moved) {
                moved = false
                session.scope.launch {
                    session.triage.changeAndSay { setProgress(doc.id, index.toDouble() / pages.size) }
                }
            }
        }
        loading = false
    }
    Column(Modifier.fillMaxHeight(0.93f).fillMaxWidth()) {
        val count = paths?.size ?: 0
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            GlyphButton(Glyph.CLOSE, "Close PDF pages", close)
            Text(if (count == 0) "PDF pages" else "${selected + 1} of $count", Modifier.weight(1f).padding(horizontal = 8.dp))
            GlyphButton(Glyph.BACK, "Previous PDF page", { go(selected - 1) }, enabled = selected > 0)
            GlyphButton(Glyph.NEXT, "Next PDF page", { go(selected + 1) }, enabled = selected + 1 < count)
        }
        Box(Modifier.fillMaxSize().clipToBounds(), contentAlignment = Alignment.Center) {
            val image = page
            when {
                loading -> CircularProgressIndicator()
                image == null -> Column(
                    Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text("This page is not available on this device. Reconnect to download it.")
                    TextButton({ attempt++ }) { Text("Retry download") }
                }
                else -> key(image) { ZoomablePage(image, "PDF page ${selected + 1} of $count") }
            }
        }
    }
}

@Composable
private fun ZoomablePage(image: ImageBitmap, description: String) {
    var size by remember { mutableStateOf(IntSize.Zero) }
    var scale by remember { mutableFloatStateOf(1f) }
    var shift by remember { mutableStateOf(Offset.Zero) }
    fun zoomAt(centroid: Offset, target: Float, pan: Offset) {
        val spot = if (centroid.isSpecified) centroid - Offset(size.width / 2f, size.height / 2f) else Offset.Zero
        val next = target.coerceIn(1f, 5f)
        val desired = (shift - spot) * (next / scale) + spot + pan
        scale = next
        val fit = minOf(size.width.toFloat() / image.width, size.height.toFloat() / image.height)
        val x = ((image.width * fit * scale - size.width) / 2).coerceAtLeast(0f)
        val y = ((image.height * fit * scale - size.height) / 2).coerceAtLeast(0f)
        shift = Offset(desired.x.coerceIn(-x, x), desired.y.coerceIn(-y, y))
    }
    val transform = rememberTransformableState { centroid, zoom, pan, _ ->
        zoomAt(centroid, scale * zoom, pan)
    }
    Image(
        image, description,
        Modifier.fillMaxSize()
            .onSizeChanged {
                size = it
                shift = Offset.Zero
            }
            .pointerInput(Unit) {
                detectTapGestures(onDoubleTap = { zoomAt(it, if (scale > 1f) 1f else 2f, Offset.Zero) })
            }
            .transformable(transform)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
                translationX = shift.x
                translationY = shift.y
            },
    )
}
