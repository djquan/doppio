package doppio.android.session

import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.store.replacements
import doppio.android.text.ArticleFilter
import doppio.android.text.byFolder
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map

/** Build once in the session scope. The list and the reader both need the same ordered lookup. */
internal class ArticleIndex(documents: List<Document>) {
    val byId = documents.associateBy { it.id }
}

data class Rows(
    val rows: List<Document>,
    /** Articles that belong here and are not shown yet. */
    val incoming: List<String> = emptyList(),
) {
    val unseen: Int
    private val firstUnseen: Int
    private val lastUnseen: Int

    init {
        var first = rows.size
        var last = -1
        var count = 0
        rows.forEachIndexed { index, doc ->
            if (!doc.seen) {
                if (count == 0) first = index
                last = index
                count++
            }
        }
        unseen = count
        firstUnseen = first
        lastUnseen = last
    }

    fun hasUnseenAbove(at: Int) = firstUnseen < at
    fun hasUnseenBelow(at: Int) = lastUnseen > at
}

/** The articles of a list in the order they had when the person arrived, given all that are at its location. */
fun Queue.rowsFrom(members: Map<String, Document>, state: QueueState, within: (Document) -> Boolean): Rows {
    val rows = state.order.orEmpty().mapNotNull(members::get).filter { shows(it, state) }
    val shown = rows.mapTo(HashSet()) { it.id }
    return Rows(rows, members.values.filter { it.id !in shown && spec.matches(it) && within(it) }.map { it.id })
}

/** Fills the queue when it has nothing to show yet. */
fun Session.rowsOf(queue: Queue): Flow<Rows> = flow {
    // A local save can arrive before the first download. It must not set the order by itself.
    status.first { it.ready }
    emitAll(orderedRows(queue))
}

private fun Session.orderedRows(queue: Queue): Flow<Rows> {
    val spec = queue.spec
    return combine(documentsAt(spec.location).filterNotNull(), feeds.filterNotNull(), queue.state) { members, feeds, state ->
        val inside = when {
            spec.subscription != null -> setOf(spec.subscription)
            spec.folder != null -> byFolder(feeds).find { it.name == spec.folder }?.feeds.orEmpty().map { it.id }.toSet()
            else -> null
        }
        val within = { d: Document -> inside == null || d.subscriptionId in inside }
        val byId = members.byId
        // A duplicate save can replace the last visible article. Resolve it before admitting new arrivals.
        val replaced = db.replacements(state.order.orEmpty().filterNot(byId::containsKey))
        val latest = if (replaced.isEmpty()) state else queue.rename(replaced)
        val found = queue.rowsFrom(byId, latest, within)
        when {
            latest.order == null -> queue.start(spec.inReadingOrder(found.incoming, byId))
            found.rows.isEmpty() && found.incoming.isNotEmpty() -> queue.add(spec.inReadingOrder(found.incoming, byId))
        }
        found
    }
}

internal fun Document.hasDownloadedText(versions: Map<String, Long>) =
    versions[id] == contentId && (kind != DocumentKind.PDF || wordCount > 0)

/** Refresh uses the whole list so clearing the filter can bring back the hidden rows in order. */
internal class ListRows(val all: Rows, val visible: Rows, spec: ListSpec) {
    val stories = if (spec.combinedFeed) storiesById(visible.rows) else emptyMap()
}

private fun ArticleFilter.includes(d: Document, versions: Map<String, Long>?) =
    (versions == null || d.hasDownloadedText(versions)) && matches(d)

internal fun Session.listRows(queue: Queue, filter: ArticleFilter, downloadedOnly: Boolean): Flow<ListRows> {
    val all = rowsOf(queue)
    fun select(rows: Rows, versions: Map<String, Long>?): ListRows {
        val docs = documentsAt(queue.spec.location).value?.byId.orEmpty()
        val visible = rows.rows.filter { filter.includes(it, versions) }
        val incoming = rows.incoming.filter { id -> docs[id]?.let { filter.includes(it, versions) } == true }
        return ListRows(rows, Rows(visible, incoming), queue.spec)
    }
    if (downloadedOnly) return combine(all, downloadedVersions.filterNotNull(), ::select)
    if (filter.summary.isEmpty()) return all.map { ListRows(it, it, queue.spec) }
    return all.map { select(it, null) }
}

/** Read a list anew. The article that is open stays in it. */
fun Session.refresh(queue: Queue, rows: Rows, open: String?) {
    val fresh = rows.incoming.toSet() + rows.rows.filter { queue.spec.matches(it) || it.id == open }.map { it.id }
    val byId = documentsAt(queue.spec.location).value?.byId ?: return
    queue.start(queue.spec.inReadingOrder(byId.keys.filter { it in fresh }, byId), open)
}

/** What is around an article in the list it was opened from. */
fun Session.neighbours(queue: Queue, id: String): Neighbours {
    val byId = documentsAt(queue.spec.location).value?.byId ?: return Neighbours()
    val state = queue.state.value
    val versions = if (state.downloadedOnly) downloadedVersions.value ?: return Neighbours() else null
    return queue.neighbours(id) { key -> byId[key]?.takeIf { state.filter.includes(it, versions) } }
}
