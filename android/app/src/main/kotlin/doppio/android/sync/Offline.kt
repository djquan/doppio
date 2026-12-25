package doppio.android.sync

import android.util.Log
import androidx.room3.withWriteTransaction
import androidx.sqlite.SQLiteException
import doppio.android.api.Api
import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.DocumentContent
import doppio.android.api.Location
import doppio.android.api.Reply
import doppio.android.api.offline
import doppio.android.store.Content
import doppio.android.store.Images
import doppio.android.store.Library
import doppio.android.store.Texts
import doppio.android.store.imagesIn
import java.io.IOException
import java.util.concurrent.ConcurrentLinkedQueue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Documents worth keeping offline, best first: read later, then the inbox, then the newest unseen feed items. */
fun wantedOffline(documents: List<Document>): List<Document> {
    val readable = documents
        .filter { it.contentState != ContentState.NONE }
        .sortedByDescending { it.sortAt }
        .groupBy { it.location }
    return readable[Location.LATER].orEmpty() + readable[Location.INBOX].orEmpty() + readable[Location.FEED].orEmpty().filter { !it.seen }
}

data class ContentPlan(val fetch: List<String>, val evict: List<String>)

/** Decide what to download and what to drop to stay within `budget` documents. */
fun planContent(wanted: List<Document>, cached: Map<String, Long>, protected: Set<String>, budget: Int): ContentPlan {
    val keep = wanted.take(budget)
    val ids = keep.map { it.id }.toSet()
    return ContentPlan(
        fetch = keep.filter { cached[it.id] != it.contentId }.map { it.id },
        evict = cached.keys.filter { it !in ids && it !in protected },
    )
}

/** What an article shows: its text, or why there is none. */
sealed interface Body {
    data class Ready(val contentId: Long, val html: String) : Body
    /** Doppio did not answer. */
    data object Offline : Body
    /** Doppio has no text for this article. */
    data object Missing : Body
}

/** The texts and images kept on this device. */
class Offline(
    private val scope: CoroutineScope,
    private val db: Library,
    private val api: Api,
    private val texts: Texts,
    private val images: Images,
    private val budget: () -> Int,
) {
    /** The text of an article, from this device when it has it, otherwise from the server. */
    suspend fun open(document: Document): Body = withContext(Dispatchers.IO) { read(document) }

    private suspend fun read(document: Document): Body {
        val now = System.currentTimeMillis()
        val have = db.contents().get(document.id)
        val stored = have?.let { texts.read(it.documentId, it.contentId) }?.let { Body.Ready(have.contentId, it) }
        if (stored != null) {
            bestEffort { db.contents().opened(document.id, now) }
            if (stored.contentId == document.contentId) return stored
        }
        val got = when (val reply = api.content(document.id)) {
            is Reply.Failed -> return stored ?: if (reply.failure.offline) Body.Offline else Body.Missing
            is Reply.Ok -> reply.data
        }
        if (keep(got, now)) scope.launch { keepImages(imagesIn(got.html)) }
        return Body.Ready(got.contentId, got.html)
    }

    private suspend fun keep(got: DocumentContent, openedAt: Long?): Boolean = bestEffort {
        val id = got.documentId
        texts.write(id, got.contentId, got.html)
        val paths = imagesIn(got.html)
        db.withWriteTransaction {
            val latest = maxOf(openedAt ?: 0, db.contents().get(id)?.openedAt ?: 0)
            db.contents().put(Content(id, got.contentId, paths, latest))
        }
    }

    /** A device without room left can still show an article. It is only not kept. Returns whether it was. */
    private suspend fun bestEffort(store: suspend () -> Unit): Boolean = try {
        store()
        true
    } catch (e: IOException) {
        Log.w("Doppio", "an article was not kept", e)
        false
    } catch (e: SQLiteException) {
        Log.w("Doppio", "an article was not kept", e)
        false
    }

    /** Keep the offline set current: download what is missing and drop what no longer fits. */
    suspend fun sync() {
        val cached = db.contents().all()
        val recent = System.currentTimeMillis() - RECENTLY_OPENED_MS
        val plan = planContent(
            wanted = wantedOffline(db.documents().all()),
            cached = cached.associate { it.documentId to it.contentId },
            protected = cached.filter { it.openedAt > recent }.map { it.documentId }.toSet(),
            budget = budget(),
        )
        inParallel(plan.fetch) { id ->
            when (val reply = api.content(id)) {
                is Reply.Failed -> !reply.failure.offline
                is Reply.Ok -> keep(reply.data, openedAt = null)
            }
        }
        if (plan.evict.isNotEmpty()) evict(plan.evict)
        val kept = db.contents().all()
        val used = kept.flatMap { it.images }.toSet()
        texts.sweep(kept)
        images.sweep(used)
        keepImages(used)
    }

    suspend fun stored(): Int = db.contents().count()

    /** A reader can open an article or queue a highlight while the downloads are in flight. */
    private suspend fun evict(candidates: List<String>) = db.withWriteTransaction {
        val pending = mutableSetOf<String>()
        val marks = mutableSetOf<String>()
        for (entry in db.outbox().all()) {
            when (val op = entry.op) {
                is Op.PutMark -> pending.add(op.body.documentId)
                is Op.PatchMark -> marks.add(op.id)
                is Op.DeleteMark -> marks.add(op.id)
                else -> Unit
            }
        }
        for (ids in marks.chunked(500)) db.highlights().get(ids).mapTo(pending) { it.documentId }
        val recent = System.currentTimeMillis() - RECENTLY_OPENED_MS
        candidates.filterNot { it in pending }.chunked(500).forEach { db.contents().deleteUnopenedSince(it, recent) }
    }

    /** Without an answer from Doppio the round ends, and the next sync tries again. */
    private suspend fun keepImages(paths: Collection<String>) =
        inParallel(paths.filter { !images.has(it) }) { images.keep(it) != Images.Got.NO_ANSWER }

    /** Work through all of `items`, a few at a time, until one says to stop. */
    private suspend fun <T : Any> inParallel(items: Collection<T>, work: suspend (T) -> Boolean) = coroutineScope {
        val queue = ConcurrentLinkedQueue(items)
        repeat(WORKERS) {
            launch {
                while (true) if (!work(queue.poll() ?: break)) queue.clear()
            }
        }
    }

    private companion object {
        const val WORKERS = 3
        const val RECENTLY_OPENED_MS = 24 * 3600 * 1000L
    }
}
