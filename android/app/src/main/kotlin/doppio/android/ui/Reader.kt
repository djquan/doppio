package doppio.android.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.ReadingPosition
import doppio.android.session.Neighbours
import doppio.android.session.StoredJson
import doppio.android.session.TextSize
import doppio.android.session.neighbours
import doppio.android.store.currentId
import doppio.android.sync.Body
import doppio.android.sync.Phase
import doppio.android.text.ago
import doppio.android.text.fromKindle
import doppio.android.text.name
import doppio.android.text.noticeFor
import doppio.android.text.plural
import doppio.android.text.readingTime
import doppio.android.text.site
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

private val BAR = 56.dp

private sealed interface Found {
    data object Asking : Found
    data object Nowhere : Found
    data class Here(val document: Document) : Found
}

private val LineSaver = Saver<Line?, String>(save = { StoredJson.encodeToString(it) }, restore = { StoredJson.decodeFromString<Line?>(it) })

@Composable
fun ReaderScreen(app: AppState, place: Read, beside: Boolean) {
    val session = app.session
    val found by remember(place.id) { session.db.documents().watch(place.id).map { if (it == null) Found.Nowhere else Found.Here(it) } }.collectAsStateWithLifecycle(Found.Asking)
    val doc = (found as? Found.Here)?.document
    LaunchedEffect(place.id, found) {
        if (found != Found.Nowhere) return@LaunchedEffect
        val now = session.db.currentId(place.id)
        if (now != place.id) app.navigator.renamed(place, now)
    }
    when {
        doc != null && doc.fromKindle -> Book(app, place, doc, beside)
        doc != null -> Article(app, place, doc, beside)
        place.id in app.deleted -> Box(Modifier.fillMaxSize())
        found == Found.Nowhere -> Column(Modifier.fillMaxSize()) {
            TopBar(app, place, null, beside, past = false)
            Empty("This article is not in your library. It may have been deleted, or it belongs to someone else.") {
                OutlinedButton({ app.navigator.leave(place) }) { Text("Go back") }
            }
        }
        else -> Box(Modifier.fillMaxSize())
    }
}

@Composable
private fun Article(app: AppState, place: Read, doc: Document, beside: Boolean) {
    val session = app.session
    val palette = LocalPalette.current
    val marks by remember(doc.id) { session.db.highlights().of(doc.id) }.collectAsStateWithLifecycle(null)
    val feeds by session.feeds.collectAsStateWithLifecycle()
    val status by session.status.collectAsStateWithLifecycle()
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    val feed = feeds?.find { it.id == doc.subscriptionId }
    val near = rememberNeighbours(app, place)

    SideEffect { app.article = doc }
    DisposableEffect(doc.id) { onDispose { if (app.article?.id == doc.id) app.article = null } }

    var body by remember(doc.id) { mutableStateOf<Body?>(null) }
    LaunchedEffect(doc.id, doc.contentId, doc.contentState, if (body == Body.Offline) status.lastSyncedAt else null) {
        if (doc.contentState == ContentState.NONE) return@LaunchedEffect
        val got = session.offline.open(doc)
        if (got is Body.Ready || body !is Body.Ready) body = got
    }
    LaunchedEffect(doc.id) {
        place.visit?.let { session.queues.find(it) }?.open(doc.id)
        if (!doc.seen) session.triage.change { setSeen(listOf(doc.id), true) }
    }
    LaunchedEffect(near?.next, body is Body.Ready) {
        // Have the next article here before it is asked for.
        val next = near?.next?.let { session.db.documents().get(it) } ?: return@LaunchedEffect
        if (body is Body.Ready && next.contentState != ContentState.NONE) session.offline.open(next)
    }

    var line by rememberSaveable(doc.id, stateSaver = LineSaver) { mutableStateOf(null) }
    var pages by remember { mutableIntStateOf(0) }
    val begin = remember(doc.id, pages) { Start(place.highlight.takeIf { line == null }, line, doc.progress, doc.readingPosition) }
    var scroll by remember(doc.id) { mutableStateOf(PageEvent.Scroll(0.0, tucked = false, past = false)) }
    var picked by remember(doc.id) { mutableStateOf<Picked?>(null) }
    var unplaced by remember(doc.id) { mutableStateOf(emptySet<String>()) }
    var ready by remember(doc.id, pages) { mutableStateOf(false) }
    var started by remember(doc.id, pages) { mutableStateOf(false) }
    var searchable by remember(doc.id, pages) { mutableStateOf(false) }
    var finding by remember(doc.id, pages) { mutableStateOf(false) }
    var matches by remember(doc.id, pages) { mutableStateOf(PageEvent.Matches(0, 0)) }
    val latest = remember(doc.id) { mutableStateOf(doc) }
    SideEffect { latest.value = doc }
    val progress = remember(doc.id) {
        Progress(latest::value) { part, position ->
            session.triage.changeAndSay { setProgress(doc.id, part, position) }
        }
    }
    LaunchedEffect(progress, started) {
        if (started) snapshotFlow { scroll.progress }.collectLatest {
            delay(1_500)
            progress.save()
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { session.scope.launch { progress.save() } }
    DisposableEffect(progress) { onDispose { session.scope.launch { progress.save() } } }

    // Read apart from the progress, which changes with every frame of scrolling.
    val scrolledOn by remember(doc.id) { derivedStateOf { scroll.tucked } }
    val past by remember(doc.id) { derivedStateOf { scroll.past } }
    val spoken = remember { app.speaks() }
    val tucked = scrolledOn && picked == null && !spoken && !finding
    // The page still shows the selection for a moment, and a second tap must not highlight it again.
    var taken by remember(doc.id) { mutableStateOf<Picked?>(null) }
    val highlight = { chosen: Picked?, color: Ink, withNote: Boolean ->
        if (chosen != null && chosen != taken) {
            taken = chosen
            // It is stored even if the person leaves the article meanwhile.
            session.scope.launch {
                var made = ""
                if (!session.triage.changeAndSay { made = createHighlight(doc.id, chosen.quote, chosen.anchor, color) }) {
                    taken = null
                    return@launch
                }
                app.prefs.change { it.copy(ink = color) }
                if (app.navigator.open != place) return@launch
                if (picked == chosen) {
                    picked = null
                    app.deselect()
                }
                if (withNote) app.sheet = Sheet.EditHighlight(made, note = true)
            }
        }
    }
    val hear by rememberUpdatedState<(PageEvent) -> Unit> { event ->
        when (event) {
            PageEvent.Ready -> ready = true
            is PageEvent.Started -> {
                event.progress?.let(progress::begin)
                searchable = event.searchable
                started = true
            }
            is PageEvent.Matches -> matches = event
            is PageEvent.Scroll -> {
                event.readingContentId?.let { progress.scrolledTo(event.progress, it) }
                scroll = event
            }
            is PageEvent.At -> {
                line = event.line
                event.progress?.let(progress::at)
                event.position?.let { progress.passage(it, event.length) }
            }
            is PageEvent.Selection -> {
                if (event.picked != taken) taken = null
                picked = event.picked
            }
            is PageEvent.Take -> when {
                event.made != null && event.note -> app.sheet = Sheet.EditHighlight(event.made, note = true)
                event.made != null -> session.scope.launch {
                    session.triage.removeHighlight(event.made, "Highlight removed.")?.let { session.messages.say(it) }
                }
                event.picked != null -> highlight(event.picked, reading.ink, event.note)
                else -> session.messages.say("Select some text first, or press ↓ to pick a paragraph.")
            }
            is PageEvent.Mark -> app.sheet = Sheet.EditHighlight(event.id)
            is PageEvent.Unplaced -> unplaced = event.ids
            PageEvent.Feed -> feed?.let { app.navigator.go(visiting(FEED.copy(subscription = it.id))) } ?: Unit
            PageEvent.Tags -> app.sheet = Sheet.DocumentTags(doc.id)
            is PageEvent.ImageFailed -> session.scope.launch { session.offline.checkImage(doc.id, event.path) }
            PageEvent.Refetch -> app.refetch(doc)
            PageEvent.Original -> doc.url?.let(app::browse) ?: Unit
            PageEvent.Archive -> app.move(doc, Location.ARCHIVE)
            PageEvent.Next, PageEvent.End -> app.step(1)
        }
    }

    val density = LocalDensity.current
    val above = WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding()
    val table = app.layout.table
    val under = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val nextTitle by remember(near?.next) { near?.next?.let { session.db.documents().watch(it) } ?: flowOf(null) }.collectAsStateWithLifecycle(null)
    val state = marks?.let { all ->
        PageState(
            title = doc.title,
            byline = listOfNotNull(
                doc.author, doc.site.takeIf { feed == null }, doc.publishedAt?.let { ago(it) }, readingTime(doc.wordCount),
            ).filter { it.isNotEmpty() },
            feed = feed?.name,
            tags = doc.tags,
            notice = noticeFor(doc, body, status.phase == Phase.OFFLINE)?.let { PageNotice(it.text, it.hint, it.failed, original = doc.url != null) },
            body = (body as? Body.Ready)?.let { PageBody(doc.id, it.contentId) },
            book = doc.kind != DocumentKind.ARTICLE,
            highlights = all.map { PageMark(it.id, it.quote, it.anchor, it.color) },
            next = nextTitle?.title,
            archivable = doc.location != Location.ARCHIVE,
            look = Look(
                if (palette.dark) "dark" else "light", SIZES.getValue(reading.size), reading.width.name.lowercase(),
                density.fontScale, (above + BAR).value, if (table == null) (under + BAR).value else 0f,
            ),
            start = begin,
        )
    }

    val scope = rememberCoroutineScope()
    var update by remember(doc.id) { mutableStateOf<ReadingPosition?>(null) }
    val version = (body as? Body.Ready)?.contentId
    LaunchedEffect(progress, doc.readingPosition, doc.progress >= 0.97, version) {
        update = if (started && version != null) progress.updatedBookmark(version) else null
    }
    val controls = @Composable {
        update?.takeIf { picked == null && !finding }?.let { bookmark ->
            Surface(Modifier.fillMaxWidth(), color = palette.raise, shadowElevation = 8.dp) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton({
                        update = null
                        val page = app.page ?: return@TextButton
                        scope.launch {
                            if (progress.follow(bookmark) && app.page === page) page.resume(bookmark)
                        }
                    }, Modifier.weight(1f)) { Text("Go to updated bookmark") }
                    GlyphButton(Glyph.CLOSE, "Dismiss bookmark update", { update = null }, size = 18.dp)
                }
            }
        }
        // A tap can come after the selection is gone and before the bar is, so it takes what is selected now.
        if (picked != null) SelectionBar(reading.ink, { ink, note -> highlight(picked, ink, note) }) { app.deselect() }
        else AnimatedVisibility(!tucked || table != null, enter = expandVertically(), exit = shrinkVertically()) { BottomBar(app, doc, near, marks.orEmpty().size, unplaced) }
    }
    Column(Modifier.fillMaxSize().background(palette.ground).semantics { paneTitle = doc.title }) {
        // Half folded like a laptop, the upper half is for reading and the lower one for the hands.
        Box(if (table == null) Modifier.weight(1f) else Modifier.height(table)) {
            val context = LocalContext.current
            val page = remember(doc.id, pages) {
                val view = Page(context, session.images, app::browse, gone = { pages++ }) { hear(it) }
                if (view.start()) view else {
                    view.destroy()
                    null
                }
            }
            if (page == null) {
                Empty("Update Android System WebView to read this article.") {
                    OutlinedButton({ app.navigator.leave(place) }) { Text("Go back") }
                }
                return@Box
            }
            page.setBackgroundColor(palette.ground.toArgb())
            LaunchedEffect(page, ready, state) { if (ready && state != null) page.show(state, body as? Body.Ready) }
            LaunchedEffect(page, started, app.jump) {
                val to = app.jump ?: return@LaunchedEffect
                if (doc.contentState == ContentState.NONE) {
                    app.sheet = Sheet.EditHighlight(to)
                    app.jump = null
                }
                if (!started) return@LaunchedEffect
                page.jump(to)
                app.jump = null
            }
            DisposableEffect(page) {
                app.page = page
                onDispose { if (app.page == page) app.page = null }
            }
            DisposableEffect(page, searchable) {
                val open = { finding = true }
                if (searchable) app.findInArticle = open
                onDispose { if (app.findInArticle === open) app.findInArticle = null }
            }
            LaunchedEffect(page, started) { if (started && !page.isInTouchMode) page.requestFocus() }
            key(page) { AndroidView({ page }, Modifier.fillMaxSize(), onRelease = { it.destroy() }) }

            Column(Modifier.align(Alignment.TopCenter).fillMaxWidth()) {
                Spacer(Modifier.fillMaxWidth().height(above).background(palette.ground))
                AnimatedVisibility(!tucked, enter = expandVertically(), exit = shrinkVertically()) {
                    if (finding) FindBar(page, matches, BAR) {
                        finding = false
                        page.find(null)
                        page.requestFocus()
                    } else TopBar(app, place, doc, beside, past, inset = false)
                }
                LinearProgressIndicator({ scroll.progress.toFloat() }, Modifier.fillMaxWidth().height(2.dp).clearAndSetSemantics {}, trackColor = palette.ground, drawStopIndicator = {})
            }
            if (table == null) Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth()) {
                controls()
                Spacer(Modifier.fillMaxWidth().height(under).background(palette.ground))
            }
        }
        if (table != null) {
            controls()
            Marks(app, doc.id, unplaced, Modifier.weight(1f).padding(top = 8.dp))
        }
    }
}

private val SIZES = TextSize.entries.zip(listOf("s", "m", "l", "xl")).toMap()

@Composable
private fun rememberNeighbours(app: AppState, place: Read): Neighbours? {
    val queue = remember(place.visit) { place.visit?.let { app.session.queues.find(it) } } ?: return null
    val state by queue.state.collectAsStateWithLifecycle()
    val members by app.session.documentsAt(queue.spec.location).collectAsStateWithLifecycle()
    val versions = if (state.downloadedOnly) app.session.downloadedVersions.collectAsStateWithLifecycle().value else null
    return remember(place.id, state, members, versions) { app.session.neighbours(queue, place.id) }
}

@Composable
fun TopBar(app: AppState, place: Read, doc: Document?, beside: Boolean, past: Boolean, inset: Boolean = true) {
    val palette = LocalPalette.current
    val above = if (inset) WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding() else 0.dp
    Row(Modifier.fillMaxWidth().background(palette.ground).padding(top = above).height(BAR).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        val close = beside && !app.navigator.fromArticle
        val label = when {
            app.navigator.fromArticle -> "Back to previous article"
            close -> if (doc?.fromKindle == true) "Close the book" else "Close the article"
            else -> "Back to the list"
        }
        GlyphButton(if (close) Glyph.CLOSE else Glyph.BACK, label, { app.navigator.leave(place) })
        if (doc == null) return@Row
        if (app.layout.twoPanes && !app.layout.book) {
            GlyphButton(Glyph.LIST, if (beside) "Hide the list" else "Show the list", { app.prefs.change { it.copy(beside = !it.beside) } })
        }
        Text(
            if (past) doc.title else "", Modifier.weight(1f).padding(horizontal = 8.dp).clearAndSetSemantics {},
            palette.steel, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium,
        )
        GlyphButton(Glyph.TEXT, "Appearance", { app.sheet = Sheet.Appearance })
        if (doc.url != null) GlyphButton(Glyph.OPEN, "Open original", { app.browse(doc.url) })
        GlyphButton(Glyph.MORE, "More actions", { app.sheet = Sheet.DocumentActions(doc.id) })
    }
}

@Composable
private fun BottomBar(app: AppState, doc: Document, near: Neighbours?, highlights: Int, unplaced: Set<String>) {
    val palette = LocalPalette.current
    var pulled by remember { mutableFloatStateOf(0f) }
    val (hint, enough) = with(LocalDensity.current) { HINT.toPx() to ENOUGH.toPx() }
    val to = if (pulled < -hint) near?.next else if (pulled > hint) near?.previous else null
    val title by produceState<String?>(null, to) { value = to?.let { app.session.db.documents().get(it)?.title } }
    Column(
        Modifier.fillMaxWidth().background(palette.ground).draggable(
            rememberDraggableState { pulled += it }, Orientation.Horizontal, enabled = near != null,
            onDragStopped = {
                if (abs(pulled) >= enough) app.step(if (pulled < 0) 1 else -1)
                pulled = 0f
            },
        ),
    ) {
        if (to != null) Text(
            "${if (pulled < 0) "Next" else "Previous"}: ${title.orEmpty()}",
            Modifier.fillMaxWidth().background(if (abs(pulled) >= enough) palette.enamel else palette.enamelSoft).padding(horizontal = 18.dp, vertical = 10.dp),
            if (abs(pulled) >= enough) palette.onEnamel else palette.steel, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        HorizontalDivider(color = palette.rule)
        Row(Modifier.fillMaxWidth().height(BAR).padding(horizontal = 4.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
            if (near != null) GlyphButton(Glyph.UP, "Previous article", { app.step(-1) }, enabled = near.previous != null)
            for ((to, glyph, label) in PLACES) {
                val here = doc.location == to
                GlyphButton(
                    glyph, label, { app.move(doc, to) }, Modifier.semantics { selected = here },
                    colors = IconButtonDefaults.iconButtonColors(
                        containerColor = if (here) palette.enamelSoft else palette.ground,
                        contentColor = if (here) palette.enamel else palette.steel,
                    ),
                )
            }
            BadgedBox({ if (highlights > 0) Badge(Modifier.clearAndSetSemantics {}, palette.enamel, palette.onEnamel) { Text("$highlights") } }) {
                GlyphButton(Glyph.HIGHLIGHTS, if (highlights == 0) "No highlights" else plural(highlights, "highlight"), { app.sheet = Sheet.Marks(doc.id, unplaced) })
            }
            if (near != null) GlyphButton(Glyph.DOWN, "Next article", { app.step(1) }, enabled = near.next != null)
        }
    }
}

/** How far a finger pulls the bar before it says where to, and before it goes there. */
private val HINT = 24.dp
private val ENOUGH = 56.dp

private val PLACES = listOf(
    Triple(Location.INBOX, Glyph.INBOX, "Move to inbox"),
    Triple(Location.LATER, Glyph.LATER, "Read later"),
    Triple(Location.ARCHIVE, Glyph.ARCHIVE, "Archive"),
)

/** At the bottom, out of the way of the menu that Android shows at the selection itself. */
@Composable
private fun SelectionBar(last: Ink, onPick: (Ink, Boolean) -> Unit, onDismiss: () -> Unit) {
    val palette = LocalPalette.current
    Surface(Modifier.fillMaxWidth(), color = palette.raise, shadowElevation = 8.dp) {
        Row(Modifier.height(BAR).padding(horizontal = 6.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
            for (ink in Ink.entries) Swatch(ink, chosen = false, "Highlight ${ink.name.lowercase()}") { onPick(ink, false) }
            TextButton({ onPick(last, true) }) {
                Glyph(Glyph.NOTE, size = 20.dp)
                Text("Note", Modifier.padding(start = 6.dp))
            }
            GlyphButton(Glyph.CLOSE, "Dismiss", onDismiss, size = 18.dp)
        }
    }
}

@Composable
fun Swatch(ink: Ink, chosen: Boolean, label: String, onClick: () -> Unit) {
    val palette = LocalPalette.current
    Surface(
        onClick, Modifier.size(48.dp).semantics { contentDescription = label; selected = chosen }, shape = CircleShape,
        color = if (chosen) palette.enamelSoft else palette.raise,
    ) {
        Box(contentAlignment = Alignment.Center) {
            Box(Modifier.size(if (chosen) 32.dp else 28.dp).background(palette.solidMarks.getValue(ink), CircleShape), Alignment.Center) {
                if (chosen) Glyph(Glyph.CHECK, size = 18.dp, tint = if (palette.dark || ink == Ink.YELLOW) Color.Black else Color.White)
            }
        }
    }
}
