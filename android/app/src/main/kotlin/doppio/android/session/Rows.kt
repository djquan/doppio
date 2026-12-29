package doppio.android.session

import doppio.android.api.Document
import doppio.android.store.currentId
import doppio.android.text.byFolder
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow

data class Rows(
    val rows: List<Document>,
    /** Articles that belong here and are not shown yet. */
    val incoming: List<String> = emptyList(),
) {
    val unseen = rows.count { !it.seen }
}

/** The articles of a list in the order they had when the person arrived, given all that are at its location. */
fun Queue.rowsFrom(members: List<Document>, state: QueueState, within: (Document) -> Boolean): Rows {
    val byId = members.associateBy { it.id }
    val rows = state.order.orEmpty().mapNotNull(byId::get).filter { shows(it, state) }
    val shown = rows.mapTo(HashSet()) { it.id }
    return Rows(rows, members.filter { it.id !in shown && spec.matches(it) && within(it) }.map { it.id })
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
        val found = queue.rowsFrom(members, state, within)
        when {
            state.order == null -> queue.start(found.incoming)
            found.rows.isEmpty() && found.incoming.isNotEmpty() -> queue.add(found.incoming)
            else -> renameIn(queue, members, state)
        }
        found
    }
}

/** A page that was saved here and turned out to be on the server already goes on under its other id. */
private suspend fun Session.renameIn(queue: Queue, members: List<Document>, state: QueueState) {
    val here = members.mapTo(HashSet()) { it.id }
    for (id in state.order.orEmpty()) if (id !in here) {
        val now = db.currentId(id)
        if (now != id) queue.rename(id, now)
    }
}

/** Read a list anew. The article that is open stays in it. */
fun Session.refresh(queue: Queue, rows: Rows, open: String?) {
    val fresh = rows.incoming.toSet() + rows.rows.filter { queue.spec.matches(it) || it.id == open }.map { it.id }
    val order = documentsAt(queue.spec.location).value.orEmpty().map { it.id }.filter { it in fresh }
    queue.start(order, open)
}

/** What is around an article in the list it was opened from. */
fun Session.neighbours(queue: Queue, id: String): Neighbours {
    val byId = documentsAt(queue.spec.location).value.orEmpty().associateBy { it.id }
    return queue.neighbours(id, byId::get)
}
