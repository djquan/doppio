package doppio.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Reply
import doppio.android.api.SearchHit
import doppio.android.api.SearchResults
import doppio.android.session.Session
import doppio.android.sync.Phase
import doppio.android.text.age
import doppio.android.text.origin
import doppio.android.text.scanLocal
import java.net.URLEncoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** `offline` says that only what is on this device was looked at. */
data class Results(val query: String, val hits: List<SearchHit>, val offline: Boolean = false, /** The server has yet to answer. */ val searching: Boolean = false) {
    val complete get() = !offline && !searching
}

private suspend fun Session.searchServer(query: String): Results? {
    val path = "/search?q=${URLEncoder.encode(query, "UTF-8")}&limit=30"
    return (api.get(path, SearchResults.serializer()) as? Reply.Ok)?.let { Results(query, it.data.hits) }
}

private suspend fun Session.searchHere(query: String): List<SearchHit> =
    withContext(Dispatchers.Default) { scanLocal(db.documents().all(), db.highlights().all(), query) }

/** The server knows whole articles. If it takes its time, what this device finds comes first. */
fun Session.search(query: String): Flow<Results> = channelFlow {
    val answer = async { if (engine.phase == Phase.OFFLINE) null else searchServer(query) }
    val quick = withTimeoutOrNull(500) { answer.await() }
    if (quick != null) return@channelFlow send(quick)
    val here = searchHere(query)
    if (!answer.isCompleted) send(Results(query, here, searching = true))
    send(answer.await() ?: Results(query, here, offline = true))
}

private val SearchHit.document get() = when (this) {
    is SearchHit.Doc -> document.id
    is SearchHit.Mark -> highlight.documentId
}

@Composable
fun SearchScreen(app: AppState) {
    var text by rememberSaveable { mutableStateOf("") }
    val results = app.results?.takeIf { text.isNotBlank() }
    // The server may not know of a deletion yet. A highlight from elsewhere can bring an article back.
    val back by remember(app.deleted) { app.session.db.documents().watch(app.deleted) }.collectAsStateWithLifecycle(emptyList())
    val hits = results?.hits.orEmpty().filter { hit -> hit.document !in app.deleted || back.any { it.id == hit.document } }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) { if (text.isEmpty() && app.navigator.open == null) focus.requestFocus() }
    LaunchedEffect(text) {
        if (text.isBlank()) return@LaunchedEffect
        if (app.results?.query != text) delay(200)
        app.session.search(text).collect {
            // Coming back to what the server found, less than that is no news.
            if (it.complete || app.results?.query != text || app.results?.complete != true) app.results = it
        }
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        Head("Search")
        OutlinedTextField(
            text, { text = it }, Modifier.fillMaxWidth().padding(horizontal = 18.dp).focusRequester(focus),
            placeholder = { Text("Articles and highlights") }, singleLine = true, shape = MaterialTheme.shapes.large,
            leadingIcon = { Glyph(Glyph.SEARCH) },
            trailingIcon = if (text.isEmpty()) null else { { GlyphButton(Glyph.CLOSE, "Clear", { text = "" }, size = 18.dp) } },
            keyboardOptions = exactText().copy(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { keyboard?.hide() }),
        )
        if (results?.offline == true) {
            Quiet(
                "You are offline, so this only looks at titles, excerpts and highlights stored on this device.",
                Modifier.padding(horizontal = 18.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        when {
            text.isBlank() -> Empty("Type a few words. Every word has to match, and the last one can be the start of a word.")
            results == null -> {}
            hits.isEmpty() -> if (results.searching) Empty("Searching.") else if (results.query == text) Empty("Nothing matches $text. Try fewer words, or the start of a word.")
            else -> LazyColumn(Modifier.fillMaxSize().padding(top = 8.dp)) {
                items(hits) { Hit(app, it) }
                item { BottomRoom() }
            }
        }
    }
}

@Composable
private fun Hit(app: AppState, hit: SearchHit) {
    val palette = LocalPalette.current
    val document = hit.document
    val mark = (hit as? SearchHit.Mark)?.highlight
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = "Open") { if (mark == null) app.navigator.read(document) else app.readHighlight(document, mark.id) }
            .background(if (app.navigator.open?.id == document) palette.enamelSoft else palette.ground)
            .drawBehind { if (mark != null) drawRect(palette.solidMarks.getValue(mark.color), size = Size(4.dp.toPx(), size.height)) }
            .padding(horizontal = 18.dp, vertical = 11.dp),
    ) {
        Text(if (hit is SearchHit.Doc) hit.document.title else (hit as SearchHit.Mark).documentTitle, fontWeight = FontWeight.SemiBold)
        Text(
            buildAnnotatedString { for (part in hit.snippet) if (part.matched) withStyle(MATCH) { append(part.text) } else append(part.text) },
            Modifier.padding(vertical = 3.dp), palette.steel, fontFamily = if (mark == null) null else Literata, style = MaterialTheme.typography.bodyMedium,
        )
        Text(
            if (hit is SearchHit.Doc) "${hit.document.origin}  ${age(hit.document.sortAt)}".trim() else "Highlight",
            color = palette.steel, style = MaterialTheme.typography.bodySmall,
        )
    }
    HorizontalDivider(color = palette.rule)
}

private val MATCH = SpanStyle(fontWeight = FontWeight.Bold)
