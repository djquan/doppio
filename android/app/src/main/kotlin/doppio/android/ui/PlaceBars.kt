package doppio.android.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Location
import doppio.android.session.ListSpec
import doppio.android.sync.Phase
import doppio.android.sync.SyncStatus
import doppio.android.text.plural

data class Destination(val glyph: Glyph, val label: String, val counted: Location?, val isHere: (Place) -> Boolean, val place: () -> Place)

private fun articles(glyph: Glyph, label: String, list: ListSpec, counted: Boolean = true) =
    Destination(glyph, label, list.location.takeIf { counted }, { it is Articles && it.list.location == list.location }) { visiting(list) }

private val MAIN = listOf(
    articles(Glyph.INBOX, "Inbox", ListSpec(Location.INBOX)),
    articles(Glyph.LATER, "Later", ListSpec(Location.LATER)),
    articles(Glyph.FEED, "Feed", FEED),
    Destination(Glyph.HIGHLIGHTS, "Highlights", null, { it is Highlights || it is Review }) { Highlights() },
)
val MORE = listOf(
    articles(Glyph.ARCHIVE, "Archive", ListSpec(Location.ARCHIVE), counted = false),
    Destination(Glyph.SEARCH, "Search", null, { it is Search }) { Search },
    Destination(Glyph.SETTINGS, "Settings", null, { it is Settings }) { Settings() },
)

/** The names and numbers of the places have a fixed room, so they only grow a little with the text of the device. */
@Composable
private fun Small(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density, minOf(density.fontScale, 1.2f)), content = content)
}

/** The place on screen, chosen again, is read anew from its top. */
fun AppState.choose(to: Destination) {
    if (to.isHere(navigator.main) && navigator.main != Review && navigator.open == null) again = (navigator.main as? Articles)?.visit else navigator.go(to.place())
}

@Composable
private fun DestinationIcon(app: AppState, destination: Destination) {
    val unseen by app.session.unseen.collectAsStateWithLifecycle()
    val count = unseen.orEmpty().filter { it.location == destination.counted }.sumOf { it.unseen }
    BadgedBox({
        if (count > 0) Small {
            Badge(Modifier.offset(x = 5.dp, y = (-3).dp).semantics { contentDescription = "$count unseen" }, LocalPalette.current.enamel, LocalPalette.current.onEnamel) {
                Text(if (count > 999) "999+" else "$count")
            }
        }
    }) { Glyph(destination.glyph) }
}

@Composable
private fun Label(text: String) = Small { Text(text, maxLines = 1, overflow = TextOverflow.Ellipsis) }

@Composable
fun PlacesBar(app: AppState) {
    val here = app.navigator.main
    val status by app.session.status.collectAsStateWithLifecycle()
    Column {
        status.words()?.let { (words) ->
            Text(
                words, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 5.dp).semantics { liveRegion = LiveRegionMode.Polite },
                LocalPalette.current.steel, textAlign = TextAlign.Center, style = MaterialTheme.typography.labelMedium,
            )
        }
        NavigationBar {
            for (to in MAIN) NavigationBarItem(to.isHere(here), { app.choose(to) }, { DestinationIcon(app, to) }, label = { Label(to.label) })
            NavigationBarItem(MORE.any { it.isHere(here) }, { app.sheet = Sheet.More }, { Glyph(Glyph.MORE) }, label = { Label("More") })
        }
    }
}

@Composable
fun PlacesRail(app: AppState) {
    val here = app.navigator.main
    val status by app.session.status.collectAsStateWithLifecycle()
    NavigationRail(header = { Brand(30.dp, Modifier.padding(vertical = 6.dp)) }) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
            for (to in MAIN + MORE) {
                NavigationRailItem(to.isHere(here), { app.choose(to) }, { DestinationIcon(app, to) }, label = { Label(to.label) })
                Spacer(Modifier.height(4.dp))
            }
        }
        status.words()?.let { (words, few) ->
            Text(
                few, Modifier.widthIn(max = 76.dp).padding(4.dp).semantics { liveRegion = LiveRegionMode.Polite; contentDescription = words },
                LocalPalette.current.steel, textAlign = TextAlign.Center, style = MaterialTheme.typography.labelSmall,
            )
        }
    }
}

/**
 * In a sentence, and in the few words that fit on the rail. A change that is just about to be sent is
 * not worth a line, which would push everything above it up for a moment.
 */
private fun SyncStatus.words(): Pair<String, String>? = when {
    storageFull && phase != Phase.SIGNED_OUT -> "Free up space on this device to resume sync." to "Free up space to sync"
    phase == Phase.OFFLINE -> "Offline. Changes are kept here." to "Offline"
    pending > 0 && phase == Phase.RETRYING -> "${plural(pending, "change")} to send" to "$pending to send"
    else -> null
}
