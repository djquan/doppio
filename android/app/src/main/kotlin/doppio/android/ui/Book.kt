package doppio.android.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.session.LineLength
import doppio.android.session.TextSize
import doppio.android.text.byPlace
import doppio.android.text.location
import doppio.android.text.noticeFor
import doppio.android.text.plural
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What the book that is open offers to the keyboard. */
class BookKeys(private val list: LazyListState, private val scope: CoroutineScope) {
    /** The whole list has the focus, and none of its buttons. */
    var focused = false
    var ids = emptyList<String>()
    /** The highlight that has the focus. */
    var at: String? = null
    /** The one that is about to get it. */
    var next by mutableStateOf<String?>(null)

    /** To the next highlight, or from elsewhere to the first one on screen. */
    fun step(by: Int) {
        val from = ids.indexOf(at)
        val to = if (from < 0) maxOf(list.firstVisibleItemIndex - 1, 0) else from + by
        val id = ids.getOrNull(to) ?: return
        scope.launch {
            if (list.layoutInfo.visibleItemsInfo.none { it.key == id }) list.scrollToItem(to + 1, -list.layoutInfo.viewportSize.height / 3)
            next = id
        }
    }

    fun turn(by: Int) {
        scope.launch { list.animateScrollBy(by * list.layoutInfo.viewportSize.height * 0.85f) }
    }
}

/** A book from Kindle: what the person highlighted in it, in the order of the text. */
@Composable
fun Book(app: AppState, place: Read, doc: Document, beside: Boolean) {
    val palette = LocalPalette.current
    val found by remember(doc.id) { app.session.db.highlights().of(doc.id) }.collectAsStateWithLifecycle(null)
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    val marks = remember(found) { found?.sortedWith(byPlace) }
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val past by remember { derivedStateOf { list.firstVisibleItemIndex > 0 } }
    val focus = remember { FocusRequester() }
    val keys = remember(list) { BookKeys(list, scope) }

    SideEffect {
        app.article = doc
        keys.ids = marks.orEmpty().map { it.id }
    }
    DisposableEffect(doc.id) {
        app.book = keys
        onDispose {
            if (app.book == keys) app.book = null
            if (app.article?.id == doc.id) app.article = null
        }
    }

    var arrived by rememberSaveable(place.id) { mutableStateOf(false) }
    var lit by remember { mutableStateOf<String?>(null) }
    val here = marks != null
    LaunchedEffect(here, app.jump) {
        val all = marks ?: return@LaunchedEffect
        val sought = app.jump ?: place.highlight.takeIf { !arrived }
        arrived = true
        val at = all.indexOfFirst { it.id == sought }
        if (at < 0) {
            app.jump = null
            return@LaunchedEffect
        }
        list.scrollToItem(at + 1, -list.layoutInfo.viewportSize.height / 3)
        lit = sought
        app.jump = null
    }
    LaunchedEffect(lit) {
        delay(1_300)
        lit = null
    }
    val view = LocalView.current
    LaunchedEffect(here) { if (here && !view.isInTouchMode) focus.requestFocus() }

    Column(Modifier.fillMaxSize().background(palette.ground).semantics { paneTitle = doc.title }) {
        TopBar(app, place, doc, beside, past)
        if (marks == null) return@Column
        val size = SIZES.getValue(reading.size)
        LazyColumn(
            Modifier.fillMaxSize().focusRequester(focus).onFocusChanged { keys.focused = it.isFocused }.focusable(),
            list, horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val wide = Modifier.widthIn(max = widthOf(reading.width, size)).fillMaxWidth()
            item("head") { BookHead(app, doc, marks.size, wide) }
            items(marks, key = { it.id }) { Passage(it, keys, size, lit == it.id, wide) { app.sheet = Sheet.EditHighlight(it.id) } }
            item("end") { BottomRoom() }
        }
    }
}

@Composable
private fun BookHead(app: AppState, doc: Document, count: Int, modifier: Modifier) = Row(
    modifier.padding(start = 18.dp, end = 18.dp, top = 10.dp, bottom = 14.dp), Arrangement.spacedBy(18.dp),
) {
    Thumbnail(doc, app.pictures, Modifier.size(84.dp, 126.dp))
    Column {
        Text(doc.title, Modifier.semantics { heading() }, fontFamily = Literata, style = MaterialTheme.typography.headlineSmall)
        doc.author?.let { Quiet(it, Modifier.padding(top = 6.dp)) }
        if (count > 0) Quiet("${plural(count, "highlight")} from Kindle")
        else noticeFor(doc, null, offline = false)?.let { Quiet(it.text, Modifier.padding(top = 6.dp)) }
        TextButton(
            { app.sheet = Sheet.DocumentTags(doc.id) },
            Modifier.semantics { if (doc.tags.isNotEmpty()) contentDescription = "Tags: ${doc.tags.joinToString()}. Edit" },
            contentPadding = PaddingValues(end = 12.dp),
        ) {
            Text(if (doc.tags.isEmpty()) "Add a tag" else doc.tags.joinToString())
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Passage(highlight: Highlight, keys: BookKeys, size: Float, lit: Boolean, modifier: Modifier, onEdit: () -> Unit) {
    val palette = LocalPalette.current
    val ink = palette.solidMarks.getValue(highlight.color)
    val focus = remember { FocusRequester() }
    val wanted = keys.next == highlight.id
    LaunchedEffect(wanted) {
        if (!wanted) return@LaunchedEffect
        focus.requestFocus()
        keys.next = null
    }
    DisposableEffect(highlight.id) { onDispose { if (keys.at == highlight.id) keys.at = null } }
    val ground by animateColorAsState(if (lit) palette.enamelSoft else palette.ground, label = "ground")
    Box(modifier) {
        Column(
            Modifier
                .fillMaxWidth()
                .focusRequester(focus)
                .onFocusChanged { if (it.isFocused) keys.at = highlight.id else if (keys.at == highlight.id) keys.at = null }
                .clickable(onClickLabel = "Edit", onClick = onEdit)
                .background(ground)
                .drawBehind { drawRoundRect(ink, Offset(18.dp.toPx(), 16.dp.toPx()), Size(4.dp.toPx(), this.size.height - 32.dp.toPx()), CornerRadius(2.dp.toPx())) }
                .padding(start = 38.dp, end = 18.dp, top = 16.dp, bottom = 14.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            if (highlight.quote.isNotEmpty()) Text(highlight.quote, fontFamily = Literata, fontSize = size.sp, lineHeight = (size * 1.6f).sp)
            if (highlight.note.isNotEmpty()) Text(highlight.note)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                if (highlight.location.isNotEmpty()) Quiet(highlight.location)
                for (tag in highlight.tags) Quiet("#$tag")
            }
        }
        HorizontalDivider(Modifier.align(Alignment.TopCenter), color = palette.rule)
    }
}

/** The sizes of web/src/styles/tokens.css, as they come out on a phone. */
private val SIZES = mapOf(TextSize.SMALL to 16f, TextSize.MEDIUM to 18f, TextSize.LARGE to 20f, TextSize.LARGEST to 23f)

private fun widthOf(length: LineLength, size: Float): Dp = when (length) {
    LineLength.NARROW -> (31 * size).dp
    LineLength.NORMAL -> (38 * size).dp
    LineLength.WIDE -> (48 * size).dp
    LineLength.FULL -> Dp.Infinity
}
