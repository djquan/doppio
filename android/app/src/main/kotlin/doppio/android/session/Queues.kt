package doppio.android.session

import android.util.Log
import doppio.android.api.Document
import doppio.android.api.Location
import doppio.android.store.replaceWith
import doppio.android.text.ArticleFilter
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.updateAndGet
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException

/** Which articles a list is about. `seen` is null for a list with both. */
@Serializable
data class ListSpec(
    val location: Location,
    val subscription: String? = null,
    val folder: String? = null,
    val seen: Boolean? = null,
) {
    fun matches(d: Document) = d.location == location && (seen == null || d.seen == seen)
}

@Serializable
data class QueueState(
    /** Null until the list was read. What arrives later waits until the person asks for it. */
    val order: List<String>? = null,
    /** Articles opened from here. They stay in the list of unseen articles, although they are seen now. */
    val opened: Set<String> = emptySet(),
    val downloadedOnly: Boolean = false,
    val filter: ArticleFilter = ArticleFilter(),
)

/**
 * The list a person is working through. It stays while they read, so the next article is the one
 * below, and the way back leads to the same place in the same order.
 */
class Queue(val spec: ListSpec, state: QueueState = QueueState()) {
    private val current = MutableStateFlow(state)
    val state: StateFlow<QueueState> = current.asStateFlow()

    /** Is an article that was in the list still shown? */
    fun shows(d: Document, state: QueueState = this.state.value) =
        spec.matches(d) || (spec.seen == false && d.location == spec.location && d.id in state.opened)

    fun open(id: String) = current.update { it.copy(opened = it.opened + id) }

    fun filter(filter: ArticleFilter, downloadedOnly: Boolean) = current.update { it.copy(filter = filter, downloadedOnly = downloadedOnly) }

    fun filterDownloads(enabled: Boolean) = current.update { it.copy(downloadedOnly = enabled) }

    fun reopen(ids: Collection<String>) = current.update { it.copy(opened = it.opened + ids) }

    /** The person marked these as seen, so nothing keeps them in the list. Returns the ones that were kept. */
    fun release(ids: Collection<String>): Set<String> {
        val released = state.value.opened intersect ids.toSet()
        current.update { it.copy(opened = it.opened - released) }
        return released
    }

    /** Put new articles on top. What left the list keeps its place, for when that is undone. */
    fun add(ids: List<String>) = current.update { it.copy(order = (ids + it.order.orEmpty()).distinct()) }

    /** A saved page that turned out to be here already has another id now. */
    fun rename(replacements: Map<String, String>) = current.updateAndGet { state ->
        val now = { id: String -> replacements[id] ?: id }
        state.copy(order = state.order?.map(now)?.distinct(), opened = state.opened.map(now).toSet())
    }

    /** Start afresh. The article that is open belongs to the list however fresh that is. */
    fun start(order: List<String>, open: String? = null) {
        current.update { it.copy(order = order, opened = setOfNotNull(open?.takeIf { it in order })) }
    }

    // A step usually starts at the current article or one of its neighbors. Check each ID again
    // because a refresh, new arrival or duplicate save may have moved the row.
    @Volatile private var recentPositions = intArrayOf()

    /** The nearest article on each side of this one that is still shown. */
    fun neighbours(id: String, find: (String) -> Document?): Neighbours {
        val snapshot = state.value
        val order = snapshot.order.orEmpty()
        val at = recentPositions.firstOrNull { order.getOrNull(it) == id } ?: order.indexOf(id)
        if (at < 0) return Neighbours()
        val positions = intArrayOf(at, -1, -1)
        fun look(step: Int): String? {
            var i = at + step
            while (i in order.indices) {
                val doc = find(order[i])
                if (doc != null && doc.id != id && shows(doc, snapshot)) {
                    positions[if (step < 0) 1 else 2] = i
                    return doc.id
                }
                i += step
            }
            return null
        }
        val result = Neighbours(look(-1), look(1))
        recentPositions = positions
        return result
    }
}

data class Neighbours(val previous: String? = null, val next: String? = null)

@Serializable
private data class Kept(val spec: ListSpec, val state: QueueState)

/** The lists that the way back may lead to, by the visit they belong to. They survive a restart of the app. */
class Queues(private val file: File) {
    private val all = ConcurrentHashMap<String, Queue>()

    init {
        try {
            StoredJson.decodeFromString<Map<String, Kept>>(file.readText()).forEach { (visit, kept) -> all[visit] = Queue(kept.spec, kept.state) }
        } catch (_: IOException) {
        } catch (_: SerializationException) {
        }
    }

    fun at(visit: String, spec: ListSpec): Queue = all.getOrPut(visit) { Queue(spec) }

    fun find(visit: String): Queue? = all[visit]

    fun keepOnly(visits: Set<String>) = all.keys.retainAll(visits)

    /** Read the state inside the lock so an older background job cannot replace a newer list. */
    @Synchronized fun save() = try {
        val visits = all.mapValues { (_, queue) -> Kept(queue.spec, queue.state.value) }
        file.replaceWith(StoredJson.encodeToString(visits).encodeToByteArray())
    } catch (e: IOException) {
        Log.w("Doppio", "the open lists were not kept", e)
        Unit
    }
}
