package doppio.android.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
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
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfo
import androidx.compose.material3.adaptive.layout.PaneScaffoldDirective
import androidx.compose.material3.adaptive.navigation3.ListDetailSceneStrategy
import androidx.compose.material3.adaptive.navigation3.rememberListDetailSceneStrategy
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import okhttp3.HttpUrl.Companion.toHttpUrl

/** How much room there is. The limits are those of web/src/app/layout.svelte.ts. */
data class Layout(val width: Dp, val height: Dp) {
    val rail = width >= 640.dp
    /** Room for a list beside an article. */
    val twoPanes = width >= 800.dp && height >= 480.dp
    val listWidth = (width * 0.26f).coerceIn(312.dp, 432.dp)
}

/** What every screen of a signed-in person can reach. */
@Stable
class AppState(
    val session: Session,
    val prefs: Prefs,
    val navigator: Navigator,
    val pictures: ImageLoader,
    private val context: Context,
    sheet: Sheet?,
) {
    var layout by mutableStateOf(Layout(0.dp, 0.dp))
    var sheet by mutableStateOf(sheet)
    /** Counts how often the place on screen was chosen again, which reads it anew. */
    var again by mutableIntStateOf(0)
    /** The page of the open article. */
    var page: Page? = null
    /** A highlight to go to in the article that is open. */
    var jump by mutableStateOf<String?>(null)

    /** The last search, so the way back from an article leads to its results at once. */
    var results by mutableStateOf<Results?>(null)

    val beside get() = layout.twoPanes && prefs.reading.value.beside

    fun deselect() = page?.run { post { deselect() } }

    fun browse(url: String) {
        val address = url.toUri()
        if (address.scheme?.lowercase() !in setOf("http", "https", "mailto")) return
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, address).addCategory(Intent.CATEGORY_BROWSABLE))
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

    /** Moving the article that is open also leaves it: for the next one, or for the list. */
    fun move(document: Document, to: Location) {
        if (document.location == to) return
        val place = navigator.open?.takeIf { it.id == document.id }
        val next = place?.let { near(it)?.next }
        session.scope.launch {
            if (!session.triage.move(document, to) || place == null) return@launch
            context.mainExecutor.execute {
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

private val SheetSaver = Saver<Sheet?, String>(save = { StoredJson.encodeToString(it) }, restore = { StoredJson.decodeFromString<Sheet?>(it) })

@Composable
fun Doppio(app: DoppioApp, shared: MutableStateFlow<SharedPage?>) {
    val session by app.accounts.session.collectAsStateWithLifecycle()
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    DoppioTheme(isDark(reading.theme)) {
        when (val here = session) {
            null -> SignInScreen(app.accounts)
            else -> key(here.account.tokenId) { Home(app, here, shared) }
        }
    }
}

@Composable
private fun Home(doppio: DoppioApp, session: Session, shared: MutableStateFlow<SharedPage?>) {
    val context = LocalContext.current
    val navigator = rememberNavigator(session.account.user.id)
    val sheet = rememberSaveable(stateSaver = SheetSaver) { mutableStateOf(null) }
    val app = remember { AppState(session, doppio.prefs, navigator, pictureLoader(context.applicationContext, session), context, sheet.value) }
    sheet.value = app.sheet
    val size = LocalWindowInfo.current.containerDpSize
    app.layout = Layout(size.width, size.height)
    DisposableEffect(Unit) {
        session.queues.keepOnly(navigator.stack.mapNotNull { (it as? Articles)?.visit ?: (it as? Read)?.visit }.toSet())
        onDispose { app.pictures.shutdown() }
    }

    val page by shared.collectAsStateWithLifecycle()
    LaunchedEffect(page) {
        page?.let { app.sheet = Sheet.Save(it.url, it.title, shared = true) }
        shared.value = null
    }

    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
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
                    app,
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
        SessionEnded(doppio.accounts, session.account.server.toHttpUrl()) { app.sheet = Sheet.SignOut }
    }
}

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
private fun Panes(app: AppState, modifier: Modifier) {
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    val navigator = app.navigator
    val hidden = navigator.open != null && !reading.beside
    val two = app.layout.twoPanes && !hidden
    val hinges = currentWindowAdaptiveInfo().windowPosture.hingeList.filter { it.isVertical && it.isSeparating }.map { it.bounds }
    val directive = PaneScaffoldDirective(
        maxHorizontalPartitions = if (two) 2 else 1,
        horizontalPartitionSpacerSize = 0.dp,
        maxVerticalPartitions = 1,
        verticalPartitionSpacerSize = 0.dp,
        defaultPanePreferredWidth = app.layout.listWidth,
        excludedBounds = hinges,
    )
    val list = ListDetailSceneStrategy.listPane { Nobody() } + ListDetailSceneStrategy.preferredPaneSize(width = app.layout.listWidth)
    NavDisplay(
        backStack = navigator.stack,
        modifier = modifier,
        onBack = { navigator.back() },
        sceneStrategies = listOf(rememberListDetailSceneStrategy(shouldHandleSinglePaneLayout = true, directive = directive)),
        entryProvider = entryProvider {
            entry<Articles>(metadata = list) { ListPane(two) { ArticlesScreen(app, it) } }
            entry<Highlights>(metadata = list) { ListPane(two) { HighlightsScreen(app, it) } }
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
