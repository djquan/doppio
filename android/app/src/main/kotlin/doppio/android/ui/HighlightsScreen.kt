package doppio.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Highlight
import doppio.android.api.Location
import doppio.android.session.ListSpec
import doppio.android.session.Session
import doppio.android.store.HighlightSources
import doppio.android.store.highlightSources
import doppio.android.text.HighlightFilter
import doppio.android.text.HighlightGroup
import doppio.android.text.age
import doppio.android.text.byPlace
import doppio.android.text.fromKindle
import doppio.android.text.location
import doppio.android.text.origin
import doppio.android.text.plural
import doppio.android.text.relatedHighlights
import doppio.android.text.reviewDate
import doppio.android.text.reviewOf
import doppio.android.text.sharedTags
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

internal class Collected(val all: List<Highlight>, val count: Int, val tags: List<String>, val groups: List<HighlightGroup>) {
    val shared = sharedTags(all)
}

/** By article, the one that was highlighted last first, and in each in the order of the text. */
private fun HighlightSources.collect(shown: List<Highlight>): Collected {
    // The newest highlight comes first, so its article does too.
    val groups = shown.groupBy { it.documentId }.map { (id, marks) ->
        HighlightGroup(documents[id], id, marks.sortedWith(byPlace))
    }
    return Collected(marks, shown.size, marks.flatMap { it.tags }.distinct().sorted(), groups)
}

internal fun Session.collection(tag: String?, filter: HighlightFilter, day: Long): Flow<Collected> =
    highlightsAndArticles.map {
        it.collect(filter.select(it.marks, it.documents, it.feeds, day, tag))
    }.flowOn(Dispatchers.Default)

internal fun Session.articleCollection(id: String): Flow<Collected> =
    db.highlightSources(id).map {
        it.collect(if (id in it.documents) it.marks else emptyList())
    }.flowOn(Dispatchers.Default)

@Composable
fun HighlightsScreen(app: AppState, place: Highlights) {
    val status by app.session.status.collectAsStateWithLifecycle()
    val day = startOfToday()
    val found by key(app.session, place, day) {
        remember {
            app.session.collection(place.tag, place.filter, day)
                .map { it to reviewOf(it.all, day) }.flowOn(Dispatchers.Default)
        }.collectAsStateWithLifecycle(null)
    }
    val (here, review) = found ?: return
    val show = { tag: String? -> app.navigator.swap(place.copy(tag = tag)) }
    val summary = place.filter.summary

    Column(Modifier.fillMaxSize()) {
        Head("Highlights", note = plural(here.count, "highlight")) {
            val due = review.list.size - review.done
            val open = { app.navigator.go(Review) }
            if (due > 0) Button(open, Modifier.padding(end = 12.dp)) { Text("Review $due today") }
            else if (review.done > 0) TextButton(open) { Text("Reviewed today") }
            else if (review.nextDue != null) TextButton(open) { Text("Review on ${reviewDate(review.nextDue)}") }
        }
        val canExport = status.ready && here.count > 0
        val export = { app.sheet = Sheet.ExportHighlights(place.tag, filter = place.filter) }
        if (here.all.isNotEmpty() || summary.isNotEmpty()) {
            Row(Modifier.fillMaxWidth().padding(end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()).padding(horizontal = 18.dp), Arrangement.spacedBy(8.dp)) {
                    if (here.tags.isNotEmpty() || place.tag != null) FilterChip(place.tag == null, { show(null) }, { Text("All") })
                    for (tag in here.tags) FilterChip(tag == place.tag, { show(tag) }, { Text(tag) })
                }
                GlyphButton(Glyph.FILTER, "Filter highlights", { app.sheet = Sheet.FilterHighlights(place) })
                if (canExport) GlyphButton(Glyph.DOWNLOAD, "Export highlights", export)
            }
        }
        if (summary.isNotEmpty()) {
            Row(Modifier.fillMaxWidth().padding(start = 18.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(summary, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, maxLines = 2)
                TextButton({ app.navigator.swap(place.copy(filter = HighlightFilter())) }) { Text("Clear filters") }
            }
        }
        when {
            here.count > 0 -> LazyColumn(Modifier.fillMaxSize()) {
                for (group in here.groups) {
                    item(group.id) { GroupHead(app, group) { app.navigator.read(group.id) } }
                    items(group.highlights, key = { it.id }) { HighlightCard(app, it, it.tags.any(here.shared::contains), onTag = show) }
                }
                item { BottomRoom() }
            }
            summary.isNotEmpty() -> Empty("No highlights match these filters.") {
                OutlinedButton({ app.navigator.swap(Highlights()) }) { Text("Show all highlights") }
            }
            place.tag != null -> Empty("No highlights are tagged ${place.tag}.") {
                OutlinedButton({ show(null) }) { Text("Show all highlights") }
            }
            else -> Empty("No highlights yet. Open an article, select a passage, and pick a color. What you keep collects here.") {
                Button({ app.navigator.go(visiting(ListSpec(Location.INBOX))) }) { Text("Go to the inbox") }
            }
        }
    }
}

@Composable
private fun GroupHead(app: AppState, group: HighlightGroup, onOpen: () -> Unit) {
    val book = group.document?.takeIf { it.fromKindle }
    Row(
        Modifier.fillMaxWidth().clickable(onClickLabel = if (book == null) "Open the article" else "Open the book", onClick = onOpen)
            .padding(start = 18.dp, end = 18.dp, top = 22.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (book != null) Thumbnail(book, app.pictures, Modifier.padding(end = 14.dp).size(44.dp, 66.dp))
        Column {
            Text(group.document?.title ?: "Untitled", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
            group.document?.origin?.takeIf { it.isNotEmpty() }?.let { Quiet(it) }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HighlightCard(app: AppState, highlight: Highlight, related: Boolean, onTag: (String) -> Unit) {
    val palette = LocalPalette.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = "Go to it") { app.readHighlight(highlight.documentId, highlight.id) }
            .background(palette.ground)
            .drawBehind { drawRect(palette.solidMarks.getValue(highlight.color), Offset(18.dp.toPx(), 8.dp.toPx()), Size(3.dp.toPx(), size.height - 16.dp.toPx())) }
            .padding(start = 32.dp, end = 6.dp, top = 8.dp),
    ) {
        if (highlight.quote.isNotEmpty()) Text(highlight.quote, Modifier.padding(end = 12.dp), fontFamily = Literata)
        if (highlight.note.isNotEmpty()) Text(highlight.note, Modifier.padding(top = 6.dp, end = 12.dp), style = MaterialTheme.typography.bodyMedium)
        Row(verticalAlignment = Alignment.CenterVertically) {
            FlowRow(Modifier.weight(1f), Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                Quiet(highlight.location.ifEmpty { age(highlight.highlightedAt) })
                for (tag in highlight.tags) SuggestionChip({ onTag(tag) }, { Text(tag) })
            }
            if (related) GlyphButton(Glyph.RELATED, "Related highlights", { app.sheet = Sheet.RelatedHighlights(highlight.id) }, size = 20.dp)
            GlyphButton(Glyph.NOTE, "Edit highlight", { app.sheet = Sheet.EditHighlight(highlight.id) }, size = 20.dp)
            GlyphButton(Glyph.COPY, "Copy", { scope.launch { clipboard.setClipEntry(highlight.toCopy().toClipEntry()) } }, size = 20.dp)
        }
    }
}

@Composable
internal fun RelatedHighlights(app: AppState, id: String) {
    val found by remember(app.session, id) {
        app.session.highlightsAndArticles.map { snapshot ->
            relatedHighlights(snapshot.marks, id).map { it to snapshot.documents[it.mark.documentId]?.title }
        }.flowOn(Dispatchers.Default)
    }.collectAsStateWithLifecycle(null)
    SheetForm("Related highlights") {
        Quiet("From other articles and books in your library")
        val rows = found ?: return@SheetForm
        if (rows.isEmpty()) Quiet("No other passages share these tags.")
        for ((match, title) in rows) {
            val mark = match.mark
            Column(Modifier.fillMaxWidth().clickable {
                app.sheet = null
                app.readHighlight(mark.documentId, mark.id)
            }.padding(vertical = 8.dp)) {
                Text(title ?: "Untitled", style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(mark.quote.ifEmpty { mark.note }, fontFamily = Literata, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Quiet("Tagged ${match.shared.joinToString()}")
            }
        }
    }
}
