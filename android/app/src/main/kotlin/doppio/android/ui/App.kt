package doppio.android.ui

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfoV2
import androidx.compose.material3.adaptive.layout.PaneScaffoldDirective
import androidx.compose.material3.adaptive.navigation.BackNavigationBehavior
import androidx.compose.material3.adaptive.navigation3.ListDetailSceneStrategy
import androidx.compose.material3.adaptive.navigation3.rememberListDetailSceneStrategy
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation3.runtime.entryProvider
import androidx.navigation3.ui.NavDisplay
import coil3.ImageLoader
import doppio.android.DoppioApp
import doppio.android.api.Document
import doppio.android.api.Failure
import doppio.android.api.Location
import doppio.android.api.Reply
import doppio.android.api.offline
import doppio.android.session.After
import doppio.android.session.Prefs
import doppio.android.session.Session
import doppio.android.session.StoredJson
import doppio.android.session.neighbours
import doppio.android.sync.Phase
import doppio.android.text.SharedPage
import doppio.android.text.fromKindle
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import okhttp3.HttpUrl.Companion.toHttpUrl

/** How much room there is. The limits are those of web/src/app/layout.svelte.ts. */
data class Layout(
    val width: Dp,
    val height: Dp,
    /** Half folded like a book: a list has the left page and an article the right one. */
    val book: Boolean = false,
    /** Half folded like a laptop: how far down the fold is. */
    val table: Dp? = null,
) {
    val rail = width >= 640.dp
    /** Room for a list beside an article. */
    val twoPanes = width >= 800.dp && height >= 480.dp
    fun besides(wanted: Boolean) = twoPanes && (wanted || book)
    val listWidth = (width * 0.26f).coerceIn(312.dp, 432.dp)
}

/** What every screen of a signed-in person can reach. */
@Stable
class AppState(
    val session: Session,
    val prefs: Prefs,
    val navigator: Navigator,
    val pictures: ImageLoader,
    private val activity: Activity,
    sheet: Sheet?,
) {
    var layout by mutableStateOf(Layout(0.dp, 0.dp))
    var sheet by mutableStateOf(sheet)
    /** The visit to a list that was chosen again while it was on screen, until the list has read itself anew. */
    var again by mutableStateOf<String?>(null)
    /** The page of the open article. */
    var page: Page? = null
    var findInArticle by mutableStateOf<(() -> Unit)?>(null)
    /** The book from Kindle that is open, which has no page. */
    var book: BookKeys? = null
    /** The article that is open, as it is now. */
    var article: Document? = null
    /** What the list on screen offers to the keyboard. */
    var list: ListKeys? = null
    /** What the review offers to the keyboard. */
    var review: ReviewKeys? = null
    /** Something on screen has the focus of the keyboard. */
    var focused = false
    /** A highlight to go to in the article that is open. */
    var jump by mutableStateOf<String?>(null)

    /** The last search, so the way back from an article leads to its results at once. */
    var results by mutableStateOf<Results?>(null)

    /** What was deleted here, so no screen shows it again before the server knows. */
    var deleted by mutableStateOf(emptySet<String>())
        private set

    val beside get() = layout.besides(prefs.reading.value.beside)

    fun buttonFocused() = focused && page?.hasFocus() != true && book?.focused != true
    /** TalkBack is on, so nothing on screen may hide by itself. */
    fun speaks() = activity.getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled
    fun showShortcuts() = activity.requestShowKeyboardShortcuts()

    fun deselect() = page?.run { post { deselect() } }

    fun browse(url: String) {
        val address = url.toUri()
        if (address.scheme?.lowercase() !in setOf("http", "https", "mailto")) return
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, address).addCategory(Intent.CATEGORY_BROWSABLE))
        } catch (_: ActivityNotFoundException) {
            session.messages.say("No app on this device can open that link.")
        }
    }

    /** Go to a highlight, also when its article is the one that is open. */
    fun readHighlight(document: String, highlight: String) {
        if (navigator.open?.id == document) jump = highlight else navigator.read(document, highlight = highlight)
    }

    /** The list on screen, or behind the article that is. */
    fun shownList() = (navigator.main as? Articles)?.let { session.queues.find(it.visit) }

    private fun near(place: Read) = place.visit?.let { session.queues.find(it) }?.let { session.neighbours(it, place.id) }

    fun step(by: Int) {
        val place = navigator.open ?: return
        val near = near(place) ?: return
        val to = if (by > 0) near.next else near.previous
        if (to != null) navigator.read(to, place.visit)
        else session.messages.say(if (by > 0) "This is the last article in the list." else "This is the first article in the list.")
    }

    fun move(document: Document, to: Location) {
        if (document.location != to && !document.fromKindle) takeOut(document) { session.triage.move(document, to) }
    }

    fun delete(document: Document) {
        if (navigator.open?.id != document.id) list?.leaving?.invoke(document.id)
        deleted += document.id
        takeOut(document) { session.triage.delete(document).also { if (!it) deleted -= document.id } }
    }

    fun pinOffline(id: String, keep: Boolean, pages: Boolean = false) {
        session.scope.launch {
            val message = when {
                pages -> "PDF pinned. Check page downloads in Reading settings."
                keep -> "Pinned on this device."
                else -> "Offline pin removed."
            }
            session.triage.changeAndSay(message) { this.pinOffline(id, keep, pages) }
        }
    }

    fun toggleSeen(document: Document) {
        if (document.fromKindle) return
        session.scope.launch { session.triage.mark(listOf(document), !document.seen, shownList()) }
    }

    /** Taking the article that is open out of its list also leaves it: for the next one, or for the list. */
    private fun takeOut(document: Document, act: suspend () -> Boolean) {
        val place = navigator.open?.takeIf { it.id == document.id }
        val next = place?.let { near(it)?.next }
        session.scope.launch {
            if (!act() || place == null) return@launch
            activity.mainExecutor.execute {
                when {
                    navigator.open != place -> {}
                    next != null && (beside || prefs.reading.value.after == After.NEXT) -> navigator.read(next, place.visit)
                    else -> navigator.back()
                }
            }
        }
    }

    fun refetch(document: Document) {
        session.scope.launch {
            when (val reply = session.api.refetch(document.id)) {
                is Reply.Ok -> session.engine.cycle(force = true)
                is Reply.Failed -> session.messages.say(
                    if (reply.failure.offline) "The server cannot be reached. Try again later."
                    else "The server could not try again: ${(reply.failure as Failure.Refused).message}",
                )
            }
        }
    }
}

private val FOLD = 8.dp

private val SheetSaver = Saver<Sheet?, String>(save = { StoredJson.encodeToString(it) }, restore = { StoredJson.decodeFromString<Sheet?>(it) })

@Composable
fun Doppio(app: DoppioApp, shared: MutableStateFlow<SharedPage?>, keyboard: Keyboard) {
    val session by app.accounts.session.collectAsStateWithLifecycle()
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    DoppioTheme(isDark(reading.theme)) {
        when (val here = session) {
            null -> SignInScreen(app.accounts)
            else -> key(here.account.user.id) { Home(app, here, shared, keyboard) }
        }
    }
}

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
private fun Home(doppio: DoppioApp, session: Session, shared: MutableStateFlow<SharedPage?>, keyboard: Keyboard) {
    val activity = LocalActivity.current!!
    val navigator = rememberNavigator(session.account.user.id)
    val sheet = rememberSaveable(stateSaver = SheetSaver) { mutableStateOf(null) }
    val app = remember { AppState(session, doppio.prefs, navigator, pictureLoader(activity.applicationContext, session), activity, sheet.value) }
    sheet.value = app.sheet
    val size = LocalWindowInfo.current.containerDpSize
    val density = LocalDensity.current
    val posture = currentWindowAdaptiveInfoV2().windowPosture
    // No text runs into the fold.
    val folds = posture.hingeList.filter { it.isVertical && it.isSeparating }.map { it.bounds.run { with(density) { Rect(left - FOLD.toPx(), top, right + FOLD.toPx(), bottom) } } }
    val table = posture.hingeList.find { !it.isVertical && it.isSeparating }?.takeIf { posture.isTabletop }?.let { with(density) { it.bounds.top.toDp() } }
    app.layout = Layout(size.width, size.height, folds.isNotEmpty(), table)
    DisposableEffect(Unit) {
        session.queues.keepOnly(navigator.stack.mapNotNull { (it as? Articles)?.visit ?: (it as? Read)?.visit }.toSet())
        keyboard.app = app
        onDispose {
            keyboard.app = null
            app.pictures.shutdown()
        }
    }

    val page by shared.collectAsStateWithLifecycle()
    LaunchedEffect(page) {
        page?.let { app.sheet = Sheet.Save(it.url, it.title, shared = true) }
        shared.value = null
    }

    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).onFocusChanged { app.focused = it.hasFocus }) {
        // One layout for every width. With two of them, folding would build the open article anew.
        Column(Modifier.fillMaxSize()) {
            val rail = app.layout.rail
            val tabs = !rail && navigator.open == null
            val sides = if (rail) WindowInsetsSides.End else WindowInsetsSides.Horizontal
            Row(Modifier.weight(1f)) {
                if (rail) {
                    PlacesRail(app)
                    VerticalDivider()
                }
                Panes(
                    app, folds,
                    Modifier
                        .weight(1f)
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(sides))
                        .consumeWindowInsets(if (tabs) WindowInsets.navigationBars else WindowInsets(0)),
                )
            }
            if (tabs) PlacesBar(app)
        }
        val clear = if (navigator.open != null || !app.layout.rail) 64.dp else 0.dp
        MessageBar(
            session,
            Modifier.align(Alignment.BottomCenter).imePadding().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom)).padding(bottom = clear),
        )
    }
    Sheets(app)

    val status by session.status.collectAsStateWithLifecycle()
    if (status.phase == Phase.SIGNED_OUT) {
        SessionEnded(doppio.accounts, session.account.server.toHttpUrl(), session.account.user.username) { app.sheet = Sheet.SignOut }
    }
}

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
private fun Panes(app: AppState, folds: List<Rect>, modifier: Modifier) {
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    val navigator = app.navigator
    val two = app.layout.besides(reading.beside || navigator.open == null)
    val directive = PaneScaffoldDirective(
        maxHorizontalPartitions = if (two) 2 else 1,
        horizontalPartitionSpacerSize = 0.dp,
        maxVerticalPartitions = 1,
        verticalPartitionSpacerSize = 0.dp,
        defaultPanePreferredWidth = app.layout.listWidth,
        excludedBounds = folds,
    )
    val list = ListDetailSceneStrategy.listPane { Nobody() } + ListDetailSceneStrategy.preferredPaneSize(width = app.layout.listWidth)
    NavDisplay(
        backStack = navigator.stack,
        modifier = modifier,
        onBack = { navigator.back() },
        sceneStrategies = listOf(rememberListDetailSceneStrategy(shouldHandleSinglePaneLayout = true, backNavigationBehavior = BackNavigationBehavior.PopLatest, directive = directive)),
        entryProvider = entryProvider {
            entry<Articles>(metadata = list) { ListPane(two) { ArticlesScreen(app, it) } }
            entry<Highlights>(metadata = list) { ListPane(two) { HighlightsScreen(app, it) } }
            entry<Review>(metadata = list) { ListPane(two) { ReviewScreen(app) } }
            entry<Search>(metadata = list) { ListPane(two) { SearchScreen(app) } }
            entry<Settings> { SettingsScreen(app, it) }
            entry<Read>(metadata = ListDetailSceneStrategy.detailPane()) { key(it.id) { ReaderScreen(app, it, beside = two) } }
        },
    )
}

@Composable
private fun ListPane(two: Boolean, content: @Composable () -> Unit) = Row(Modifier.fillMaxSize()) {
    Box(Modifier.weight(1f).fillMaxHeight().safeTop()) { content() }
    if (two) VerticalDivider()
}

/** Beside a list, while no article is open. */
@Composable
private fun Nobody() = Box(Modifier.fillMaxSize(), Alignment.Center) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Brand(56.dp)
        Text("Pick something to read.", Modifier.padding(top = 16.dp), color = LocalPalette.current.steel)
    }
}
