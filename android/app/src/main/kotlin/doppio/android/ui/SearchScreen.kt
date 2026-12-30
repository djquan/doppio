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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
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
import doppio.android.store.SearchScope
import doppio.android.store.searchLocal
import doppio.android.sync.Phase
import doppio.android.text.age
import doppio.android.text.origin
import java.net.URLEncoder
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.launch

enum class SearchSource { SERVER, WAITING, OFFLINE, UNSUPPORTED }

data class SearchRequest(val query: String, val scope: SearchScope)

data class Results(val request: SearchRequest, val hits: List<SearchHit>, val source: SearchSource)

private suspend fun Session.searchServer(request: SearchRequest): List<SearchHit>? {
    val scope = when (request.scope) {
        SearchScope.ALL -> ""
        SearchScope.ARTICLES -> "&scope=articles"
        SearchScope.HIGHLIGHTS -> "&scope=highlights"
    }
    val path = "/search?q=${URLEncoder.encode(request.query, "UTF-8")}&limit=30$scope"
    return (api.get(path, SearchResults.serializer()) as? Reply.Ok)?.data?.hits
}

/** Older servers ignore scope. Filtering their first page could hide all matches of the requested kind. */
private fun SearchScope.accepts(hits: List<SearchHit>) = when (this) {
    SearchScope.ALL -> true
    SearchScope.ARTICLES -> hits.all { it is SearchHit.Doc }
    SearchScope.HIGHLIGHTS -> hits.all { it is SearchHit.Mark }
}

/** Stop the local scan as soon as a complete answer arrives. Reuse it if the connection fails. */
private fun Session.search(request: SearchRequest): Flow<Results> = channelFlow {
    val local = async(start = CoroutineStart.LAZY) { db.searchLocal(request.query, request.scope, texts) }
    val waiting = launch {
        delay(500)
        send(Results(request, local.await(), SearchSource.WAITING))
    }
    val hits = if (engine.phase == Phase.OFFLINE) null else searchServer(request)
    waiting.cancelAndJoin()
    when {
        hits == null -> send(Results(request, local.await(), SearchSource.OFFLINE))
        !request.scope.accepts(hits) -> send(Results(request, local.await(), SearchSource.UNSUPPORTED))
        else -> {
            local.cancel()
            send(Results(request, hits, SearchSource.SERVER))
        }
    }
}

private val SearchHit.document get() = when (this) {
    is SearchHit.Doc -> document.id
    is SearchHit.Mark -> highlight.documentId
}

@Composable
fun SearchScreen(app: AppState) {
    var text by rememberSaveable { mutableStateOf("") }
    var scope by rememberSaveable { mutableStateOf(SearchScope.ALL) }
    val request = SearchRequest(text, scope)
    val results = app.results?.takeIf { it.request == request }
    // The server may not know of a deletion yet. A highlight from elsewhere can bring an article back.
    val back by remember(app.deleted) { app.session.db.documents().watch(app.deleted) }.collectAsStateWithLifecycle(emptyList())
    val hits = results?.hits.orEmpty().filter { hit -> hit.document !in app.deleted || back.any { it.id == hit.document } }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) { if (text.isEmpty() && app.navigator.open == null) focus.requestFocus() }
    LaunchedEffect(request) {
        if (request.query.isBlank()) return@LaunchedEffect
        if (app.results?.request != request) delay(200)
        app.session.search(request).collect {
            val known = app.results
            if (it.source == SearchSource.SERVER || known?.request != request || known.source != SearchSource.SERVER) app.results = it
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
        Choices(
            SearchScope.entries, scope, { it.name.lowercase().replaceFirstChar(Char::uppercase) },
            Modifier.padding(horizontal = 18.dp).semantics { contentDescription = "Search in" },
        ) { scope = it }
        val notice = when (results?.source) {
            SearchSource.OFFLINE -> "You are offline. Searching articles, downloaded text, highlights and notes on this device."
            SearchSource.UNSUPPORTED -> "This server doesn’t support filtered search yet. Showing matches stored on this device."
            else -> null
        }
        if (notice != null) {
            Quiet(notice, Modifier.padding(horizontal = 18.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite })
        }
        when {
            text.isBlank() && scope != SearchScope.HIGHLIGHTS -> ContinueReading(app)
            text.isBlank() -> Empty(SEARCH_HINT)
            results == null -> {}
            hits.isEmpty() -> if (results.source == SearchSource.WAITING) Empty("Searching.") else Empty("Nothing matches $text. Try fewer words, or the start of a word.")
            else -> LazyColumn(Modifier.fillMaxSize().padding(top = 8.dp)) {
                items(hits) { Hit(app, it) }
                item { BottomRoom() }
            }
        }
    }
}

@Composable
private fun ContinueReading(app: AppState) {
    val rows by remember(app.session) { app.session.offline.unfinished() }.collectAsStateWithLifecycle(null)
    val pins by remember(app.session) { app.session.offline.pinnedDownloads() }.collectAsStateWithLifecycle(null)
    val articles = rows ?: return
    val downloads = pins ?: return
    if (articles.isEmpty() && downloads.isEmpty()) return Empty(SEARCH_HINT)
    val shelf = remember(articles, downloads) { downloads.filterNot { pin -> articles.any { it.article.id == pin.id } } }
    LazyColumn(Modifier.fillMaxSize().padding(top = 8.dp)) {
        if (articles.isNotEmpty()) item { ShelfTitle("Continue reading") }
        items(articles, key = { it.article.id }) { (article, page) ->
            val position = if (page != null && page.count > 0) "Page ${page.number} of ${page.count}" else "${(article.progress * 100).roundToInt()}% read"
            val status = when {
                downloads.any { it.id == article.id } -> " · Pinned offline"
                page == null -> ""
                page.saved -> " · Page saved offline"
                else -> " · Needs connection"
            }
            DownloadRow(app, article.id, article.title, position + status, scan = page != null)
        }
        if (shelf.isNotEmpty()) item { ShelfTitle("Pinned offline") }
        items(shelf, key = { it.id }) { pin -> DownloadRow(app, pin.id, pin.title, scan = pin.scan) }
        item { BottomRoom() }
    }
}

@Composable
private fun ShelfTitle(title: String) {
    Text(
        title, Modifier.padding(horizontal = 18.dp, vertical = 8.dp).semantics { heading() },
        style = MaterialTheme.typography.titleMedium,
    )
}

@Composable
private fun DownloadRow(app: AppState, id: String, title: String, detail: String? = null, scan: Boolean = false) {
    val palette = LocalPalette.current
    Column(
        Modifier.fillMaxWidth().clickable(onClickLabel = "Open") {
            app.navigator.read(id)
            if (scan) app.sheet = Sheet.DocumentActions(id, pages = true)
        }
            .background(if (app.navigator.open?.id == id) palette.enamelSoft else palette.ground)
            .padding(horizontal = 18.dp, vertical = 11.dp),
    ) {
        Text(title.ifBlank { "Untitled article" }, fontWeight = FontWeight.SemiBold)
        if (detail != null) Text(detail, color = palette.steel, style = MaterialTheme.typography.bodySmall)
    }
    HorizontalDivider(color = palette.rule)
}

private const val SEARCH_HINT = "Type a few words. Every word has to match, and the last one can be the start of a word."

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
