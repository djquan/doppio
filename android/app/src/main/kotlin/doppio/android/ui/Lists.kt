package doppio.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Document
import doppio.android.api.Location
import doppio.android.session.Queue
import doppio.android.session.Rows
import doppio.android.session.Story
import doppio.android.session.listRows
import doppio.android.session.refresh
import doppio.android.text.ArticleFilter
import doppio.android.text.isNewsletter
import doppio.android.text.name
import doppio.android.text.plural
import doppio.android.text.site
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val TITLES = mapOf(Location.INBOX to "Inbox", Location.LATER to "Later", Location.ARCHIVE to "Archive", Location.FEED to "Feed")

@Composable
fun ArticlesScreen(app: AppState, place: Articles) {
    val session = app.session
    val spec = place.list
    val queue = remember(place) { session.queues.at(place.visit, spec) }
    val state by queue.state.collectAsStateWithLifecycle()
    val downloadedOnly = state.downloadedOnly
    val filter = state.filter
    val filtered = downloadedOnly || filter.summary.isNotEmpty()
    val listing by key(queue, filter, downloadedOnly) {
        remember { session.listRows(queue, filter, downloadedOnly).flowOn(Dispatchers.Default) }.collectAsStateWithLifecycle(null)
    }
    val shown = listing?.visible
    val hasArticles = !listing?.all?.rows.isNullOrEmpty()
    val status by session.status.collectAsStateWithLifecycle()
    val feeds by session.feeds.collectAsStateWithLifecycle()
    val scroll = key(filter, downloadedOnly) { rememberLazyListState() }
    val scope = rememberCoroutineScope()
    val open = app.navigator.open?.id

    val restart: () -> Unit = {
        listing?.let { found ->
            scope.launch {
                withContext(Dispatchers.Default) { session.refresh(queue, found.all, open) }
                scroll.scrollToItem(0)
            }
        }
    }
    LaunchedEffect(app.again) {
        if (app.again != place.visit) return@LaunchedEffect
        app.again = null
        restart()
    }

    val feed = feeds?.find { it.id == spec.subscription }
    val title = feed?.name ?: spec.folder ?: TITLES.getValue(spec.location)
    val unseen = shown?.unseen ?: 0
    val note = when {
        unseen > 0 -> "$unseen unseen"
        spec.location != Location.FEED && shown != null && shown.rows.isNotEmpty() -> plural(shown.rows.size, "item")
        else -> null
    }
    Column(Modifier.fillMaxSize()) {
        Head(title, note = note) {
            if (hasArticles || filtered) GlyphButton(Glyph.FILTER, "Filter articles", { app.sheet = Sheet.FilterArticles(place) })
            if (hasArticles) GlyphButton(Glyph.DOWNLOAD, "Manage offline pins", { app.sheet = Sheet.OfflinePins(place) })
            if (feed != null) GlyphButton(Glyph.SETTINGS, if (feed.isNewsletter) "Edit newsletter" else "Edit feed", { app.sheet = Sheet.EditFeed(feed.id) })
            if (spec.location == Location.FEED && shown != null && unseen > 0) {
                GlyphButton(Glyph.CHECKS, "Mark all as seen", { session.scope.launch { session.triage.mark(shown.rows, true, queue) } })
            }
            if (spec.location == Location.INBOX) GlyphButton(Glyph.PLUS, "Save a link", { app.sheet = Sheet.Save() })
        }
        if (spec.location == Location.FEED) FeedBar(app, spec.seen == true, spec.subscription != null || spec.folder != null) { seen ->
            app.navigator.swap(visiting(spec.copy(seen = seen)))
        }
        if (filtered) {
            FlowRow(
                Modifier.fillMaxWidth().padding(start = 18.dp, end = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                val description = listOfNotNull(filter.summary.takeIf { it.isNotBlank() }, "Downloaded text only".takeIf { downloadedOnly })
                Text(description.joinToString(" · "), maxLines = 2, overflow = TextOverflow.Ellipsis)
                TextButton({ queue.filter(ArticleFilter(), false) }) { Text("Clear filter") }
            }
        }
        if (hasArticles && shown != null && shown.incoming.isNotEmpty()) Incoming(shown.incoming.size) { restart() }
        if (feed?.problem != null) Problem("This feed has a problem: ${feed.problem}", Modifier.padding(horizontal = 18.dp, vertical = 6.dp))

        when {
            shown == null -> if (!status.ready) Empty("Loading your library.")
            shown.rows.isEmpty() && shown.incoming.isNotEmpty() -> {}
            else -> Refreshable({ session.engine.cycle(force = true).join(); restart() }) {
                if (shown.rows.isEmpty()) {
                    if (filter.summary.isNotEmpty()) Empty("No articles match these filters.")
                    else if (downloadedOnly) Empty("No downloaded text in this list.")
                    else Nothing(app, place, following = !feeds.isNullOrEmpty())
                } else {
                    val names = remember(feeds) { feeds.orEmpty().associate { it.id to it.name } }
                    DocList(app, queue, shown, listing?.stories.orEmpty(), scroll, open, place.visit) { doc ->
                        when {
                            spec.location != Location.FEED -> doc.site
                            spec.subscription != null -> doc.author.orEmpty()
                            else -> names[doc.subscriptionId] ?: doc.site
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Refreshable(refresh: suspend () -> Unit, content: @Composable () -> Unit) {
    var refreshing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    PullToRefreshBox(
        refreshing,
        {
            refreshing = true
            scope.launch {
                try {
                    refresh()
                } finally {
                    refreshing = false
                }
            }
        },
        Modifier.fillMaxSize(),
    ) { content() }
}

@Composable
private fun DocList(
    app: AppState,
    queue: Queue,
    rows: Rows,
    stories: Map<String, Story>,
    scroll: LazyListState,
    open: String?,
    visit: String,
    origin: (Document) -> String,
) {
    val session = app.session
    val mark: (List<Document>, Boolean) -> Unit = { docs, seen -> session.scope.launch { session.triage.mark(docs, seen, queue) } }

    var cursor by rememberSaveable { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    val scope = rememberCoroutineScope()
    val byKeyboard = LocalInputModeManager.current.inputMode == InputMode.Keyboard
    val isInSight = { id: String? ->
        scroll.layoutInfo.visibleItemsInfo.any { it.key == id && it.offset >= 0 && it.offset + it.size <= scroll.layoutInfo.viewportEndOffset }
    }
    val pick = { at: Int ->
        val doc = rows.rows.getOrNull(at)
        if (doc != null) {
            cursor = doc.id
            scope.launch {
                if (!isInSight(doc.id)) scroll.scrollToItem(maxOf(0, at - 1))
                withFrameNanos {}
                focus.requestFocus()
            }
        }
    }
    /** The keyboard goes on from an article that is about to leave the list. */
    val passOn = { id: String ->
        val at = rows.rows.indexOfFirst { it.id == id }
        pick(if (at < rows.rows.lastIndex) at + 1 else at - 1)
    }
    val keys by rememberUpdatedState(
        ListKeys(
            step = { by ->
                val at = rows.rows.indexOfFirst { it.id == cursor }
                pick(if (at < 0) scroll.firstVisibleItemIndex else at + by)
            },
            move = { to ->
                rows.rows.find { it.id == cursor }?.let { doc ->
                    passOn(doc.id)
                    app.move(doc, to)
                }
            },
            toggleSeen = {
                rows.rows.find { it.id == cursor }?.let { doc ->
                    if (queue.spec.seen != null) passOn(doc.id)
                    mark(listOf(doc), !doc.seen)
                }
            },
            allSeen = { mark(rows.rows, true) },
            delete = { rows.rows.find { it.id == cursor }?.let { app.sheet = Sheet.DeleteDocument(it.id) } },
            leaving = { id -> if (byKeyboard && id == cursor) passOn(id) },
        ),
    )
    DisposableEffect(visit) {
        val here = ListKeys({ keys.step(it) }, { keys.move(it) }, { keys.toggleSeen() }, { keys.allSeen() }, { keys.delete() }, { keys.leaving(it) })
        app.list = here
        onDispose { if (app.list == here) app.list = null }
    }
    LaunchedEffect(open) {
        if (open != null) cursor = open
        else if (byKeyboard && cursor != null) pick(rows.rows.indexOfFirst { it.id == cursor })
    }

    // Going from article to article, the list beside them follows.
    LaunchedEffect(open) {
        val at = rows.rows.indexOfFirst { it.id == open }
        if (at < 0) return@LaunchedEffect
        snapshotFlow { scroll.layoutInfo.visibleItemsInfo.isNotEmpty() }.first { it }
        if (!isInSight(open)) scroll.animateScrollToItem(maxOf(0, at - 1))
    }
    LazyColumn(
        Modifier.fillMaxSize().semantics { collectionInfo = CollectionInfo(rows.rows.size, 1) },
        scroll,
    ) {
        itemsIndexed(rows.rows, key = { _, doc -> doc.id }, contentType = { _, _ -> 0 }) { at, doc ->
            val actions = remember(doc) {
                rowActions(doc, { to -> app.move(doc, to) }, { mark(listOf(doc), !doc.seen) })
            }
            val story = stories[doc.id]
            DocRow(
                doc, origin(doc), doc.id == open, actions,
                match = story?.let { "${it.number} of ${it.articles.size} feeds" },
                menu = remember(doc, rows, story) {
                    val matches = story?.articles.orEmpty().filterNot { it.seen }
                    actions + listOfNotNull(
                        if (matches.size > 1) {
                            val count = if (matches.size == 2) "both" else matches.size.toString()
                            RowAction(Glyph.CHECKS, "Mark $count matches as seen") { mark(matches, true) }
                        } else null,
                        RowAction(Glyph.CHECKS, "Select articles") { app.sheet = Sheet.SelectArticles(Articles(queue.spec, visit), setOf(doc.id)) },
                        RowAction(Glyph.UP, "Mark all above as seen") { mark(rows.rows.take(at), true) }.takeIf { rows.hasUnseenAbove(at) },
                        RowAction(Glyph.DOWN, "Mark all below as seen") { mark(rows.rows.drop(at + 1), true) }.takeIf { rows.hasUnseenBelow(at) },
                        doc.url?.let { RowAction(Glyph.OPEN, "Open original") { app.browse(it) } },
                        doc.subscriptionId?.takeIf { queue.spec.location == Location.FEED && queue.spec.subscription == null }?.let {
                            RowAction(Glyph.FEED, "Only this feed") { app.navigator.go(visiting(FEED.copy(subscription = it))) }
                        },
                        RowAction(Glyph.TRASH, "Delete") { app.sheet = Sheet.DeleteDocument(doc.id) },
                    )
                },
                pictures = app.pictures,
                onOpen = {
                    queue.open(doc.id)
                    app.navigator.read(doc.id, visit)
                },
                modifier = Modifier
                    .animateItem()
                    .onFocusChanged { if (it.hasFocus) cursor = doc.id }
                    .then(if (doc.id == cursor) Modifier.focusRequester(focus) else Modifier),
            )
        }
        item(contentType = 1) { BottomRoom() }
    }
}

@Composable
private fun Incoming(count: Int, onShow: () -> Unit) {
    val palette = LocalPalette.current
    Surface(onShow, Modifier.fillMaxWidth(), color = palette.enamel, contentColor = palette.onEnamel) {
        Text("${plural(count, "new item")}. Show", Modifier.padding(horizontal = 18.dp, vertical = 14.dp), fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun Nothing(app: AppState, place: Articles, following: Boolean) {
    val feeds = { app.navigator.go(Settings(SettingsTab.FEEDS)) }
    when (place.list.location) {
        Location.INBOX -> Empty("Nothing in your inbox. Share a link to Doppio from another app to save it, or follow a feed.") {
            Button({ app.sheet = Sheet.Save() }) { Text("Save a link") }
            OutlinedButton(feeds) { Text("Add a feed") }
        }
        Location.LATER -> Empty("Nothing saved for later. Swipe an article to the right to keep it here.")
        Location.ARCHIVE -> Empty("Nothing archived yet. Swipe an article to the left to archive it.")
        Location.FEED -> when {
            !following -> Empty("You are not following any feeds yet. Add a site or a feed address, or import an OPML file from another reader.") {
                Button(feeds) { Text("Add a feed") }
            }
            place.list.seen == true -> Empty("Nothing here yet. Articles you open or mark as seen come here.")
            else -> Empty("You have seen everything. Doppio checks for new articles about every 30 minutes.") {
                OutlinedButton({ app.navigator.swap(visiting(place.list.copy(seen = true))) }) { Text("Show seen articles") }
            }
        }
    }
}

/** Unseen or seen, and of which feed. */
@Composable
private fun FeedBar(app: AppState, seen: Boolean, narrowed: Boolean, onSeen: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(start = 18.dp, end = 6.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Choices(listOf(false, true), seen, { if (it) "Seen" else "Unseen" }, Modifier.width(188.dp)) { if (it != seen) onSeen(it) }
        Box(Modifier.weight(1f), Alignment.CenterEnd) {
            TextButton({ app.sheet = Sheet.PickFeed }) {
                Text(if (narrowed) "Change feed" else "All feeds", maxLines = 1, overflow = TextOverflow.Ellipsis)
                Glyph(Glyph.DOWN, size = 16.dp)
            }
        }
    }
}
