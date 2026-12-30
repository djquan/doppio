package doppio.android.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.ImageLoader
import coil3.compose.AsyncImage
import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.Location
import doppio.android.store.IMAGES
import doppio.android.text.age
import doppio.android.text.inProgress
import kotlin.math.abs
import kotlinx.coroutines.launch

data class RowAction(val glyph: Glyph, val label: String, val run: () -> Unit)

/** How far a row has to be pulled before its action happens. */
private val ENOUGH = 84.dp

/** What a row can do. A swipe to the left does the first, a swipe to the right the second. */
fun rowActions(doc: Document, onMove: (Location) -> Unit, onSeen: () -> Unit): List<RowAction> {
    val inbox = RowAction(Glyph.INBOX, "Move to inbox") { onMove(Location.INBOX) }
    val later = RowAction(Glyph.LATER, "Read later") { onMove(Location.LATER) }
    val archive = RowAction(Glyph.ARCHIVE, "Archive") { onMove(Location.ARCHIVE) }
    val mark = if (doc.seen) RowAction(Glyph.UNSEEN, "Mark as unseen", onSeen) else RowAction(Glyph.CHECK, "Mark as seen", onSeen)
    return when (doc.location) {
        Location.INBOX -> listOf(archive, later, mark)
        Location.LATER -> listOf(archive, inbox, mark)
        Location.ARCHIVE -> listOf(inbox, later, mark)
        Location.FEED -> listOf(mark, later, archive, inbox)
    }
}

@Composable
fun DocRow(
    doc: Document,
    origin: String,
    /** This article is open beside the list. */
    current: Boolean,
    actions: List<RowAction>,
    match: String?,
    menu: List<RowAction>,
    pictures: ImageLoader,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalPalette.current
    val offset = remember(doc.id) { Animatable(0f) }
    val scope = rememberCoroutineScope()
    val enough = with(LocalDensity.current) { ENOUGH.toPx() }
    val pulled = if (offset.value < 0) actions[0] else actions[1]
    var asking by remember { mutableStateOf(false) }

    Box(modifier.fillMaxWidth()) {
        if (offset.value != 0f) Pulled(pulled, toLeft = offset.value < 0, enough = abs(offset.value) >= enough, Modifier.matchParentSize())
        Row(
            Modifier
                .graphicsLayer { translationX = offset.value }
                .fillMaxWidth()
                .background(if (current) palette.enamelSoft else palette.ground)
                .draggable(
                    rememberDraggableState { by -> scope.launch { offset.snapTo(offset.value + by) } },
                    Orientation.Horizontal,
                    onDragStopped = {
                        if (abs(offset.value) >= enough) pulled.run()
                        offset.animateTo(0f)
                    },
                )
                .combinedClickable(onLongClickLabel = "More actions", onLongClick = { asking = true }, onClickLabel = "Open", onClick = onOpen)
                .semantics {
                    // Setting it to false makes TalkBack say so on every row.
                    if (current) selected = true
                    customActions = (actions + menu).distinctBy { it.label }.map { CustomAccessibilityAction(it.label) { it.run(); true } }
                }
                .drawBehind {
                    if (current) drawRect(palette.enamel, size = Size(3.dp.toPx(), size.height))
                    if (!doc.seen) drawRect(palette.enamel, Offset(7.dp.toPx(), 20.dp.toPx()), Size(6.dp.toPx(), 6.dp.toPx()))
                    val line = 2.dp.toPx()
                    if (doc.inProgress) {
                        drawRect(palette.enamel, Offset(0f, size.height - line), Size(size.width * doc.progress.toFloat(), line), alpha = 0.6f)
                    }
                }
                .padding(start = 18.dp, top = 11.dp, end = 4.dp),
        ) {
            Column(Modifier.weight(1f)) {
                if (match != null) Text(match, color = palette.enamel, style = MaterialTheme.typography.labelMedium)
                Text(
                    doc.title,
                    if (doc.seen) Modifier else Modifier.semantics { contentDescription = "Unseen. ${doc.title}" },
                    color = if (doc.seen && !current) palette.steel else palette.ink,
                    fontWeight = FontWeight(if (doc.seen) 450 else 600),
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Meta(doc, origin, Modifier.weight(1f))
                    Row(Modifier.clearAndSetSemantics {}) {
                        GlyphButton(actions[0].glyph, actions[0].label, actions[0].run, size = 20.dp)
                        Box {
                            GlyphButton(Glyph.MORE, "More actions", { asking = true }, size = 20.dp)
                            RowMenu(asking, menu) { asking = false }
                        }
                    }
                }
            }
            Thumbnail(doc, pictures, Modifier.padding(start = 10.dp, end = 12.dp, bottom = 11.dp).size(68.dp).alpha(if (doc.seen) 0.72f else 1f))
        }
        HorizontalDivider(Modifier.align(Alignment.BottomCenter), color = palette.rule)
    }
}

@Composable
private fun Meta(doc: Document, origin: String, modifier: Modifier) =
    Row(modifier, Arrangement.spacedBy(12.dp)) {
        val style = MaterialTheme.typography.bodySmall
        val steel = LocalPalette.current.steel
        if (origin.isNotEmpty()) Text(origin, Modifier.weight(1f, fill = false), steel, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style)
        if (doc.contentState == ContentState.PENDING) Text("Fetching", color = steel, maxLines = 1, style = style)
        Text(age(doc.sortAt), color = steel, maxLines = 1, style = style)
    }

/** The picture of an article or the cover of a book, unless there is none. */
@Composable
fun Thumbnail(doc: Document, pictures: ImageLoader, modifier: Modifier) {
    val path = doc.imageUrl?.takeIf { it.startsWith(IMAGES) } ?: return
    var missing by remember(path) { mutableStateOf(false) }
    if (missing) return
    AsyncImage(
        Picture(path), null, pictures,
        modifier.clip(RoundedCornerShape(6.dp)).background(LocalPalette.current.surface),
        contentScale = ContentScale.Crop,
        onError = { missing = true },
    )
}

@Composable
private fun Pulled(action: RowAction, toLeft: Boolean, enough: Boolean, modifier: Modifier) {
    val palette = LocalPalette.current
    val ink = if (enough) palette.onEnamel else palette.steel
    Row(
        modifier.background(if (enough) palette.enamel else palette.enamelSoft).padding(horizontal = 20.dp).clearAndSetSemantics {},
        Arrangement.spacedBy(10.dp, if (toLeft) Alignment.End else Alignment.Start),
        Alignment.CenterVertically,
    ) {
        Glyph(action.glyph, tint = ink)
        Text(action.label, color = ink, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun RowMenu(open: Boolean, actions: List<RowAction>, onClose: () -> Unit) =
    DropdownMenu(open, onClose) {
        for (action in actions) {
            DropdownMenuItem(
                { Text(action.label) }, { onClose(); action.run() },
                leadingIcon = { Glyph(action.glyph, size = 20.dp) },
            )
        }
    }
