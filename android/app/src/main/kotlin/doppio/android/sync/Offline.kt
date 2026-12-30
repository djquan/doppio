package doppio.android.sync

import android.util.Log
import androidx.room3.withWriteTransaction
import androidx.sqlite.SQLiteException
import doppio.android.api.Api
import doppio.android.api.Document
import doppio.android.api.DocumentContent
import doppio.android.api.Reply
import doppio.android.api.offline
import doppio.android.store.Content
import doppio.android.store.Images
import doppio.android.store.Library
import doppio.android.store.OfflineArticle
import doppio.android.store.PinnedArticle
import doppio.android.store.Texts
import doppio.android.store.UnfinishedArticle
import doppio.android.store.imagesIn
import doppio.android.store.stage
import doppio.android.store.wantedOffline
import doppio.android.text.RelatedArticle
import doppio.android.text.relatedArticles
import java.io.IOException
import java.util.concurrent.ConcurrentLinkedQueue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

data class ContentPlan(val fetch: List<String>, val evict: List<String>)

data class Downloads(val versions: Map<String, Long>, val bytes: Long, val pins: List<PinnedArticle>)

/** The wanted list already fits the offline budget. */
fun planContent(wanted: List<OfflineArticle>, cached: Map<String, Long?>, protected: Set<String>): ContentPlan {
    val ids = wanted.map { it.id }.toSet()
    return ContentPlan(
        fetch = wanted.filter { cached[it.id] != it.contentId }.map { it.id },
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
        when (keep(got, document.contentId, now)) {
            Saved.CURRENT -> scope.launch { keepImages(imagesIn(got.html)) }
            Saved.OBSOLETE -> return Body.Missing
            null -> Unit
        }
        return Body.Ready(got.contentId, got.html)
    }

    private enum class Saved { CURRENT, OBSOLETE }

    private suspend fun keep(got: DocumentContent, requested: Long, openedAt: Long?): Saved? = bestEffort {
        val id = got.documentId
        val paths = imagesIn(got.html)
        texts.fileFor(id, got.contentId).stage(got.html.toByteArray()) { commit ->
            db.withWriteTransaction {
                val current = db.documents().get(id)?.contentId
                if (current != requested && current != got.contentId) return@withWriteTransaction Saved.OBSOLETE
                val latest = maxOf(openedAt ?: 0, db.contents().get(id)?.openedAt ?: 0)
                commit()
                db.contents().put(Content(id, got.contentId, paths, latest))
                Saved.CURRENT
            }
        }
    }

    /** Even a device without room for a copy can show the text in memory. */
    private suspend fun <T> bestEffort(store: suspend () -> T): T? = try {
        store()
    } catch (e: IOException) {
        Log.w("Doppio", "an article was not kept", e)
        null
    } catch (e: SQLiteException) {
        Log.w("Doppio", "an article was not kept", e)
        null
    }

    /** Keep the offline set current: download what is missing and drop what no longer fits. */
    suspend fun sync() {
        val cached = db.contents().all()
        val recent = System.currentTimeMillis() - RECENTLY_OPENED_MS
        val wanted = db.wantedOffline(budget())
        val plan = planContent(
            wanted = wanted,
            cached = texts.available(cached),
            protected = cached.filter { it.openedAt > recent }.map { it.documentId }.toSet(),
        )
        val requested = wanted.associate { it.id to it.contentId }
        inParallel(plan.fetch) { id ->
            when (val reply = api.content(id)) {
                is Reply.Failed -> !reply.failure.offline
                is Reply.Ok -> keep(reply.data, requested.getValue(id), openedAt = null) != null
            }
        }
        if (plan.evict.isNotEmpty()) {
            // A failed replacement should not leave an empty slot on a device that just went offline.
            val available = if (plan.fetch.isEmpty()) emptyMap() else texts.available(db.contents().all())
            val missing = plan.fetch.count { available[it] == null }
            val candidates = plan.evict.toSet()
            val fallback = cached.filter { it.documentId in candidates && available[it.documentId] != null }
                .sortedByDescending { it.openedAt }.take(missing).map { it.documentId }.toSet()
            evict(plan.evict.filterNot { it in fallback })
        }
        val kept = db.contents().all()
        val used = kept.flatMap { it.images }.toSet()
        texts.sweep(kept)
        images.sweep(used)
        keepImages(used)
    }

    suspend fun stored(): Int = db.contents().count()

    fun related(source: Document): Flow<List<RelatedArticle>> = db.contents().otherDownloads(source.id).map { rows ->
        relatedArticles(source, rows) { texts.fileFor(it.id, it.contentId).isFile }
    }.flowOn(Dispatchers.IO)

    fun unfinished(): Flow<List<UnfinishedArticle>> = db.contents().unfinished().map { rows ->
        rows.filter { texts.fileFor(it.id, it.contentId).isFile }
    }.flowOn(Dispatchers.IO)

    fun pinnedDownloads(): Flow<List<PinnedArticle>> = db.pins().downloaded().map { rows ->
        rows.filter { texts.fileFor(it.id, it.contentId).isFile }
    }.flowOn(Dispatchers.IO)

    fun downloads(): Flow<Downloads> = combine(db.contents().watch(), db.pins().watchAll().distinctUntilChanged()) { rows, pins ->
        val versions = mutableMapOf<String, Long>()
        var bytes = 0L
        for (row in rows) {
            val file = texts.fileFor(row.id, row.contentId)
            val size = file.length()
            if (size == 0L && !file.isFile) continue
            versions[row.id] = row.contentId
            bytes += size
        }
        Downloads(versions, bytes, pins)
    }.flowOn(Dispatchers.IO)

    /** A reader can open an article or queue a highlight while the downloads are in flight. */
    private suspend fun evict(candidates: List<String>) = db.withWriteTransaction {
        val pending = db.pins().ids().toMutableSet()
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
