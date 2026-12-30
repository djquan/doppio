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
import doppio.android.store.PdfPage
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
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Recover a printed page from a progress fraction written to five decimal places on the web. */
internal fun scanPage(progress: Double, count: Int): Int =
    if (count <= 0 || progress >= 1) 0 else (progress * count).roundToInt().coerceIn(0 until count)

data class ResumePage(val number: Int, val count: Int, val saved: Boolean)

data class ReadingItem(val article: UnfinishedArticle, val page: ResumePage?)

data class ContentPlan(val fetch: List<String>, val evict: List<String>)

data class MediaCount(val stored: Int, val total: Int) {
    val complete get() = total > 0 && stored == total
}

data class Downloads(val versions: Map<String, Long>, val bytes: Long, val pins: List<PinnedArticle>, val media: Map<String, MediaCount>)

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
    private val mediaRevision = MutableStateFlow(0L)

    /** Page descriptions are committed together. A late answer must not restore a removed pin. */
    suspend fun pageImages(id: String, contentId: Long, resume: Boolean = false): List<String> = withContext(Dispatchers.IO) {
        val saved = bestEffort { db.pins().pageImages(id, contentId) }.orEmpty()
        if (saved.isNotEmpty()) return@withContext saved
        val result = (api.pages(id) as? Reply.Ok)?.data ?: return@withContext emptyList()
        if (result.contentId != contentId) return@withContext emptyList()
        val paths = result.pages.map { it.imageUrl }
        bestEffort {
            db.withWriteTransaction {
                if (db.documents().get(id)?.contentId != contentId) return@withWriteTransaction
                if (!db.pins().includesPages(id) && !(resume && db.contents().get(id)?.contentId == contentId)) return@withWriteTransaction
                db.pins().clearPages(listOf(id))
                db.pins().putPages(paths.mapIndexed { index, path -> PdfPage(id, index, contentId, path) })
            }
        }
        paths
    }

    suspend fun checkImage(id: String, path: String) = withContext(Dispatchers.IO) {
        if (!images.has(path)) return@withContext
        val copy = bestEffort { db.contents().get(id) }
        if (copy == null || path !in copy.images) return@withContext
        images.checkFile(path)
        if (!images.has(path)) mediaRevision.update { it + 1 }
    }

    suspend fun openPage(path: String) = withContext(Dispatchers.IO) {
        val cached = images.has(path)
        val bitmap = images.page(path)
        if (cached != images.has(path)) mediaRevision.update { it + 1 }
        bitmap
    }

    suspend fun retryMedia(pin: PinnedArticle): Boolean = withContext(Dispatchers.IO) {
        val paths = bestEffort {
            if (pin.pages) {
                pageImages(pin.id, pin.contentId)
                db.pins().pageImages(pin.id, pin.contentId)
            } else db.contents().get(pin.id)?.takeIf { it.contentId == pin.contentId }?.images
        }.orEmpty()
        images.retry(paths)
        keepImages(paths)
        mediaRevision.update { it + 1 }
        paths.isNotEmpty() && paths.all(images::has)
    }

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
        val (wanted, scans) = db.wantedOffline(budget())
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
        for (pdf in db.pins().missingPages()) pageImages(pdf.id, pdf.contentId)
        val pins = db.pins().ids().toHashSet()
        db.pins().forgetOtherPages(scans.map { it.id })
        val used = db.pins().pinnedPages().mapTo(linkedSetOf()) { it.imageUrl }
        for (copy in kept) if (copy.documentId in pins) used.addAll(copy.images)
        for (scan in scans) {
            if (scan.id in pins && db.pins().includesPages(scan.id)) continue
            if (kept.none { it.documentId == scan.id && it.contentId == scan.contentId }) continue
            val paths = pageImages(scan.id, scan.contentId, resume = true)
            val at = scanPage(scan.progress, paths.size)
            used.addAll(paths.subList(maxOf(0, at - 1), minOf(paths.size, at + 2)))
        }
        for (copy in kept) used.addAll(copy.images)
        texts.sweep(kept)
        images.sweep(used)
        keepImages(used)
        mediaRevision.update { it + 1 }
    }

    suspend fun stored(): Int = db.contents().count()

    fun related(source: Document): Flow<List<RelatedArticle>> = db.contents().otherDownloads(source.id).map { rows ->
        relatedArticles(source, rows) { texts.fileFor(it.id, it.contentId).isFile }
    }.flowOn(Dispatchers.IO)

    fun unfinished(): Flow<List<ReadingItem>> = combine(db.contents().unfinished(), mediaRevision) { rows, _ ->
        rows.mapNotNull { article ->
            if (!texts.fileFor(article.id, article.contentId).isFile) return@mapNotNull null
            val page = article.scanPages?.let { count ->
                val index = scanPage(article.progress, count)
                val path = db.pins().pageImage(article.id, article.contentId, index)
                ResumePage(index + 1, count, path != null && images.has(path))
            }
            ReadingItem(article, page)
        }
    }.flowOn(Dispatchers.IO)

    fun pinnedDownloads(): Flow<List<PinnedArticle>> = combine(db.pins().downloaded(), mediaRevision) { rows, _ ->
        val scans = mediaCounts(rows.filter { it.scan && it.pages })
        rows.filter { texts.fileFor(it.id, it.contentId).isFile && (!it.scan || scans[it.id]?.complete == true) }
    }.flowOn(Dispatchers.IO)

    private suspend fun mediaCounts(pins: List<PinnedArticle>): Map<String, MediaCount> {
        val pages = if (pins.any { it.pages }) db.pins().pinnedPages().groupBy { it.documentId } else emptyMap()
        val articles = if (pins.any { !it.pages }) db.pins().texts().associateBy { it.documentId } else emptyMap()
        return pins.associate { pin ->
            val paths = if (pin.pages) {
                pages[pin.id].orEmpty().mapNotNull { if (it.contentId == pin.contentId) it.imageUrl else null }
            } else articles[pin.id]?.takeIf { it.contentId == pin.contentId }?.images.orEmpty()
            pin.id to MediaCount(paths.count(images::has), paths.size)
        }
    }

    fun downloads(): Flow<Downloads> = combine(db.contents().watch(), db.pins().watchAll().distinctUntilChanged(), mediaRevision) { rows, pins, _ ->
        val versions = mutableMapOf<String, Long>()
        var bytes = 0L
        for (row in rows) {
            val file = texts.fileFor(row.id, row.contentId)
            val size = file.length()
            if (size == 0L && !file.isFile) continue
            versions[row.id] = row.contentId
            bytes += size
        }
        Downloads(versions, bytes, pins, mediaCounts(pins))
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
