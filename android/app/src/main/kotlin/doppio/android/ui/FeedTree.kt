package doppio.android.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Location
import doppio.android.session.ListSpec
import doppio.android.text.byFolder
import doppio.android.text.name

private sealed interface Shown {
    data class Folder(val name: String, val open: Boolean, val unseen: Int) : Shown
    data class Feed(val id: String, val name: String, val problem: Boolean, val unseen: Int, val inside: Boolean) : Shown
}

/** All feeds in their folders, to choose what the feed shows. */
@Composable
fun FeedPicker(app: AppState, onClose: () -> Unit) {
    val feeds by app.session.feeds.collectAsStateWithLifecycle()
    val counts by app.session.unseen.collectAsStateWithLifecycle()
    val closed by app.session.closedFolders.collectAsStateWithLifecycle()
    val unseen = counts.orEmpty().filter { it.location == Location.FEED }.associate { it.subscriptionId to it.unseen }
    val here = (app.navigator.main as? Articles)?.list
    val lines = byFolder(feeds.orEmpty()).flatMap { folder ->
        val inside = folder.feeds.map { Shown.Feed(it.id, it.name, it.problem != null, unseen[it.id] ?: 0, folder.name != null) }
        when (folder.name) {
            null -> inside
            in closed -> listOf(Shown.Folder(folder.name, false, inside.sumOf { it.unseen }))
            else -> listOf(Shown.Folder(folder.name, true, inside.sumOf { it.unseen })) + inside
        }
    }
    fun pick(list: ListSpec) {
        onClose()
        app.navigator.go(visiting(list))
    }
    LazyColumn(Modifier.fillMaxWidth()) {
        item { Option(Glyph.FEED, "All feeds", unseen.values.sum(), here?.run { subscription == null && folder == null } == true) { pick(FEED) } }
        items(lines, key = { if (it is Shown.Feed) it.id else "folder ${(it as Shown.Folder).name}" }) { line ->
            when (line) {
                is Shown.Folder -> Row(verticalAlignment = Alignment.CenterVertically) {
                    GlyphButton(
                        if (line.open) Glyph.DOWN else Glyph.NEXT,
                        if (line.open) "Close ${line.name}" else "Open ${line.name}",
                        { app.session.toggleFolder(line.name) }, Modifier.padding(start = 6.dp), size = 18.dp,
                    )
                    Option(null, line.name, line.unseen, here?.folder == line.name, start = 4.dp, bold = true) { pick(FEED.copy(folder = line.name)) }
                }
                is Shown.Feed -> Option(
                    null, line.name, line.unseen, here?.subscription == line.id,
                    start = if (line.inside) 58.dp else 18.dp, problem = line.problem,
                ) { pick(FEED.copy(subscription = line.id)) }
            }
        }
        item {
            HorizontalDivider(Modifier.padding(vertical = 6.dp))
            Option(Glyph.SETTINGS, "Add and manage feeds") {
                onClose()
                app.navigator.go(Settings(SettingsTab.FEEDS))
            }
        }
    }
}

/** One line of a sheet to choose from. */
@Composable
fun Option(
    glyph: Glyph?,
    label: String,
    count: Int = 0,
    chosen: Boolean = false,
    start: Dp = 18.dp,
    bold: Boolean = false,
    problem: Boolean = false,
    onClick: () -> Unit,
) {
    val palette = LocalPalette.current
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).semantics { selected = chosen }.heightIn(min = 48.dp).padding(start = start, end = 18.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        if (glyph != null) Glyph(glyph)
        Text(
            label, Modifier.weight(1f), if (chosen) palette.enamel else palette.ink,
            fontWeight = if (bold || chosen) FontWeight.SemiBold else null, maxLines = 2, overflow = TextOverflow.Ellipsis,
        )
        if (problem) Text("Problem", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelMedium)
        if (count > 0) Text("$count", Modifier.semantics { contentDescription = "$count unseen" }, palette.steel, style = MaterialTheme.typography.labelMedium)
    }
}
