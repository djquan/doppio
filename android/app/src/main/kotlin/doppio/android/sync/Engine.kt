package doppio.android.sync

import android.os.SystemClock
import android.util.Log
import doppio.android.api.Api
import doppio.android.api.Change
import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.Failure
import doppio.android.api.Highlight
import doppio.android.api.HighlightPage
import doppio.android.api.Location
import doppio.android.api.Reply
import doppio.android.api.SaveDocument
import doppio.android.api.offline
import doppio.android.api.status
import doppio.android.store.IfDeleted
import doppio.android.store.Library
import doppio.android.store.Meta
import doppio.android.store.OutboxEntry
import doppio.android.text.Limit
import doppio.android.text.clip
import doppio.android.text.fromKindle
import doppio.android.text.uuidv7
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

enum class Phase { IDLE, SYNCING, OFFLINE, RETRYING, SIGNED_OUT }

data class SyncStatus(
    val phase: Phase = Phase.IDLE,
    val lastSyncedAt: Long? = null,
    val pending: Int = 0,
    /** The first full download has finished. */
    val ready: Boolean = false,
)

/** Sends the outbox and pulls the server's changes, one round at a time. It ends with its scope. */
class Engine(
    private val scope: CoroutineScope,
    private val db: Library,
    private val writes: Writes,
    private val api: Api,
    /** Fetches what should be here for reading offline, after a clean pull. */
    private val prefetch: suspend () -> Unit,
) {
    private val progress = MutableStateFlow(SyncStatus())
    val phase: Phase get() = progress.value.phase

    val status: Flow<SyncStatus> = combine(
        progress,
        db.outbox().count(),
        db.meta().watch(Library.CURSOR).map { it != null }.distinctUntilChanged(),
    ) { status, pending, ready -> status.copy(pending = pending, ready = ready) }

    private val turn = Any()
    private var running: Job? = null
    private var again = false
    private var force = false

    /** In the time since the device started, which no change of the clock moves. */
    private var retryAt = 0L
    private var attempt = 0
    private var retry: Job? = null
    private var kick: Job? = null

    /** Where the last attempt broke off because too many requests failed. The next one starts behind it. */
    private var brokeOffAt = 0L

    /** There is a new token, and the round that is running may not know it. */
    private var renewed = false

    private var fetching: Job? = null
    private var fetchAgain = false

    /** Pages the server was still fetching at the last pull, and how often that was checked. */
    private val unfetched = mutableSetOf<String>()
    private var rechecks = 0
    private var recheck: Job? = null

    /**
     * Send the outbox and pull changes. Several callers share one round, and a call during
     * a round adds another. `force` does not wait for the next retry.
     */
    fun cycle(force: Boolean = false): Job = synchronized(turn) {
        this.force = this.force || force
        val current = running
        if (current != null) {
            again = true
            return current
        }
        scope.launch {
            do round(takeForce()) while (takeAgain())
        }.also { running = it }
    }

    private fun takeForce(): Boolean = synchronized(turn) { force.also { force = false } }

    private fun takeAgain(): Boolean = synchronized(turn) {
        again.also {
            again = false
            if (!it) running = null
        }
    }

    /** Beside the rounds, so that a slow picture never holds up a change. */
    private fun fetchSoon() = synchronized(turn) {
        fetchAgain = true
        if (fetching?.isActive == true) return@synchronized
        fetching = scope.launch {
            while (synchronized(turn) { fetchAgain.also { fetchAgain = false; if (!it) fetching = null } }) {
                try {
                    prefetch()
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.w("Doppio", "could not fetch everything for offline", e)
                }
            }
        }
    }

    /** Sync, and wait until everything for reading offline is here too. */
    suspend fun cycleFully() {
        cycle(force = true).join()
        synchronized(turn) { fetching }?.join()
    }

    /** Run again soon, after a local change. */
    fun kick() = synchronized(turn) {
        kick?.cancel()
        kick = scope.launch {
            delay(250)
            synchronized(turn) {
                if (isActive) {
                    kick = null
                    cycle()
                }
            }
        }
    }

    /** The person signed in again. */
    fun renew() {
        synchronized(turn) { renewed = true }
        enter(Phase.SYNCING)
        cycle(force = true)
    }

    private suspend fun round(force: Boolean) {
        if (force) synchronized(turn) { renewed = false }
        val signedOut = phase == Phase.SIGNED_OUT
        if (!force && (signedOut || SystemClock.elapsedRealtime() < retryAt)) return
        synchronized(turn) {
            kick?.cancel()
            kick = null
        }
        if (!signedOut) enter(Phase.SYNCING)
        try {
            val sent = flush()
            if (sent == Outcome.PAUSED || sent == Outcome.OFFLINE) return
            settleRefetches()
            if (pull() != Outcome.DONE) return
            if (sent == Outcome.DONE) {
                retry?.cancel()
                retryAt = 0
                attempt = 0
            }
            progress.update {
                it.copy(phase = if (sent == Outcome.DONE) Phase.IDLE else Phase.RETRYING, lastSyncedAt = System.currentTimeMillis())
            }
            recheckUnfetched()
            fetchSoon()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.e("Doppio", "a round of sync failed", e)
            wait(offline = false, null)
        }
    }

    private enum class Outcome { DONE, PAUSED, RETRY, OFFLINE }

    private fun enter(next: Phase) = progress.update { it.copy(phase = next) }

    private fun pause(): Outcome {
        if (!synchronized(turn) { renewed }) enter(Phase.SIGNED_OUT)
        return Outcome.PAUSED
    }

    private fun wait(offline: Boolean, afterMs: Long?): Outcome {
        // The screen asks for a new sign in until there is one.
        if (phase != Phase.SIGNED_OUT) enter(if (offline) Phase.OFFLINE else Phase.RETRYING)
        val ms = backoffMs(attempt++, afterMs, Random.nextDouble())
        retryAt = SystemClock.elapsedRealtime() + ms
        retry?.cancel()
        retry = scope.launch {
            delay(ms)
            cycle()
        }
        return if (offline) Outcome.OFFLINE else Outcome.RETRY
    }

    /**
     * Send the outbox in order. A change that Doppio fails on is never dropped. It stays queued, along
     * with every later change to the same rows, and the changes to other rows go ahead. When several
     * in a row fail, the trouble may be the server and not a change, so the rest waits. The next
     * attempt starts with that rest, or a few bad changes in front would block it for ever.
     */
    private suspend fun flush(): Outcome {
        val failed = mutableSetOf<Long>()
        /** Articles that were saved again, and whether the server has or had them. */
        val savedAgain = mutableMapOf<String, Boolean>()
        var after = brokeOffAt
        var failures = 0
        var retryAfterMs: Long? = null
        while (failures < FAILURES) {
            val entry = nextAfter(after, failed) ?: break
            val op = entry.op
            val answer = op.send(api)
            var verdict = when (answer) {
                is Reply.Ok -> Verdict.Done
                is Reply.Failed -> classify(op, answer.failure)
            }
            if (answer is Reply.Failed && answer.failure.isNotFound) {
                val article = neededArticle(op)
                if (article != null && article.id !in savedAgain) {
                    val failure = saveAgain(article)
                    savedAgain[article.id] = failure == null || failure.isNotFound
                    if (failure == null) continue
                    val why = classify(op, failure)
                    if (why !is Verdict.Drop) verdict = why
                }
                if (verdict is Verdict.Drop && returnTyped(entry)) continue
            }
            when (verdict) {
                Verdict.Done -> {
                    if (answer is Reply.Ok) take(entry, answer.data) else writes.finish(entry)
                    attempt = 0
                    failures = 0
                }
                Verdict.SignedOut -> return pause()
                is Verdict.Drop -> {
                    val row = (op as? Op.PutMark)?.let { Change.MarkGone(it.id) }
                    // The server knows the article, so it refused the highlight because a person deleted it.
                    val wasDeleted = entry.ifDeleted == IfDeleted.STAYS && op is Op.PutMark && savedAgain[op.body.documentId] == true
                    val notice = if (wasDeleted) null else Notice(verdict.message + about(op), noteIn(op))
                    if (writes.finish(entry, row, refetch = op.touches, notice)) {
                        settleRefetches()
                    }
                }
                is Verdict.Wait -> return wait(verdict.offline, verdict.afterMs)
                is Verdict.Hold -> {
                    failures += 1
                    retryAfterMs = maxOf(retryAfterMs ?: 0, verdict.afterMs ?: 0)
                    after = entry.seq
                    failed += after
                }
            }
        }
        brokeOffAt = if (failures < FAILURES) 0 else after
        return if (failed.isEmpty()) Outcome.DONE else wait(offline = false, retryAfterMs)
    }

    /**
     * The first request behind `seq` that may go now, or else the first of all. One that `failed`
     * may not, and neither may any that has an earlier one on the same row in front of it.
     */
    private suspend fun nextAfter(seq: Long, failed: Set<Long>): OutboxEntry? {
        if (seq == 0L && failed.isEmpty()) return db.outbox().first()
        val earlier = mutableSetOf<String>()
        var first: OutboxEntry? = null
        for (entry in db.outbox().all()) {
            val ids = entry.op.touches.map { it.id }
            if (entry.seq !in failed && ids.none { it in earlier }) {
                if (entry.seq > seq) return entry
                if (first == null) first = entry
            }
            earlier += ids
        }
        return first
    }

    /** A save or a follow of something already there answers with the existing row, under its own id. */
    private suspend fun take(entry: OutboxEntry, taken: Taken) {
        val op = entry.op
        val row = taken.row
        val asked = (op as? Op.SaveDoc)?.id ?: (op as? Op.Follow)?.id
        if (taken.key != null && asked != null && taken.key.id != asked) return writes.adoptExisting(entry, asked, taken.key, row)
        if (op is Op.PutMark && entry.ifDeleted != null && row is Change.Mark) {
            // Another device may have made it again first, with the note it had.
            val note = op.body.note.orEmpty()
            if (note.isNotEmpty() && note != row.highlight.note) writes.addNote(op.id, note, System.currentTimeMillis())
        }
        writes.finish(entry, row)
    }

    /** A note wins over the deletion of its highlight elsewhere. Returns whether there is something else to send. */
    private suspend fun returnTyped(entry: OutboxEntry): Boolean {
        val op = entry.op
        val now = System.currentTimeMillis()
        if (op is Op.PatchMark) return writes.returnHighlight(op.id, now)
        if (op !is Op.PutMark || entry.ifDeleted != IfDeleted.RETURNS) return false
        writes.renewHighlight(entry.seq, uuidv7(now))
        return true
    }

    /** What was lost, if the person can only find it by its address. */
    private fun about(op: Op) = when (op) {
        is Op.SaveDoc -> " ${op.body.url}"
        is Op.Follow -> " ${op.body.feedUrl}"
        else -> ""
    }

    private fun noteIn(op: Op): String? = when (op) {
        is Op.PutMark -> op.body.note
        is Op.PatchMark -> op.body.note
        else -> null
    }?.ifEmpty { null }

    /** The article to save again before giving up on this request: one that a queued highlight needs. */
    private suspend fun neededArticle(op: Op): Document? {
        val id = when (op) {
            is Op.PutMark -> op.body.documentId
            is Op.PatchDoc -> op.id
            else -> return null
        }
        if (db.outbox().all().none { (it.op as? Op.PutMark)?.body?.documentId == id }) return null
        return db.documents().get(id)?.takeIf { it.url != null || it.fromKindle }
    }

    /**
     * The server does not know an article that is about to be highlighted. That happens after an older
     * backup was restored. Save the article again by its address, or give a book back. Returns why that
     * failed, or null.
     */
    private suspend fun saveAgain(article: Document): Failure? {
        // Its own time, so that the changes still queued are later than it.
        val save = if (article.url == null) returnOf(article) else Op.SaveDoc(
            article.id,
            SaveDocument(
                url = article.url,
                at = article.sortAt,
                title = clip(article.title, Limit.SAVE_TITLE),
                location = article.location.takeIf { it != Location.FEED },
                tags = article.tags,
            ),
        )
        val (key, row) = when (val answer = save.send(api)) {
            is Reply.Failed -> return answer.failure
            is Reply.Ok -> answer.data
        }
        if (key!!.id == article.id) writes.applyServer(listOfNotNull(row)) else writes.adoptExisting(null, article.id, key, row)
        return null
    }

    private suspend fun settleRefetches() {
        val keys = writes.refetches()
        if (keys.isNotEmpty() && refetchTruth(keys)) db.meta().delete(Library.REFETCH)
    }

    /**
     * Read rows again whose request was dropped, so the screen shows what the server holds. A
     * highlight that was on the server and is missing now stays until the pull says why, because it
     * may be newer than a restored backup.
     */
    private suspend fun refetchTruth(keys: List<Key>): Boolean {
        var ok = true
        val ids = keys.groupBy({ it.kind }, { it.id })
        val documents = ids[Kind.DOCUMENT].orEmpty() + ids[Kind.HIGHLIGHT].orEmpty().mapNotNull { db.highlights().get(it)?.documentId }
        for (id in documents.distinct()) {
            when (val document = api.document(id)) {
                is Reply.Failed ->
                    if (!document.failure.isNotFound) ok = false
                    else if (!hadHighlights(id)) writes.applyServer(listOf(Change.DocGone(id)))
                is Reply.Ok -> {
                    val highlights = highlightsOnServer(id)
                    if (highlights == null) ok = false
                    else writes.applyServer(listOf(Change.Doc(document.data)) + highlights.map { Change.Mark(it) })
                }
            }
        }
        val wanted = ids[Kind.SUBSCRIPTION].orEmpty().toSet()
        if (wanted.isEmpty()) return ok
        val all = (api.subscriptions() as? Reply.Ok)?.data ?: return false
        writes.applyServer(
            all.filter { it.id in wanted }.map { Change.Feed(it) } +
                (wanted - all.map { it.id }.toSet()).map { Change.FeedGone(it) },
        )
        return ok
    }

    private suspend fun highlightsOnServer(documentId: String): List<Highlight>? {
        val all = mutableListOf<Highlight>()
        var before: String? = null
        do {
            val more = before?.let { "&before=$it" }.orEmpty()
            val page = api.get("/highlights?document_id=$documentId&limit=200$more", HighlightPage.serializer())
            if (page !is Reply.Ok) return null
            all += page.data.highlights
            before = page.data.next
        } while (before != null)
        return all
    }

    /** Does this device show highlights on the article that the server had before? */
    private suspend fun hadHighlights(documentId: String): Boolean {
        val created = db.outbox().all().mapNotNull { (it.op as? Op.PutMark)?.id }.toSet()
        return db.highlights().onDocuments(listOf(documentId)).any { it.id !in created }
    }

    private suspend fun pull(): Outcome {
        var cursor = db.meta().get(Library.CURSOR)?.toLong() ?: 0
        val onServer = if (cursor == 0L) mutableSetOf<Key>() else null
        val recovery = when {
            onServer == null -> null
            db.meta().get(Library.RESTORED) != null -> Writes.Recovery.RESTORED
            else -> Writes.Recovery.REVIEWS
        }
        while (true) {
            val page = when (val reply = api.sync(cursor, PAGE)) {
                is Reply.Failed -> return failedPull(reply.failure)
                is Reply.Ok -> reply.data
            }
            val changes = page.changes.mapNotNull(::readChange)
            onServer?.addAll(page.changes.mapNotNull(::keyIn))
            val next = if (onServer == null) page.cursor else null
            if (writes.applyServer(changes, next, recovery)) cycleAgain()
            noteUnfetched(changes)
            cursor = page.cursor
            if (!page.hasMore) break
        }
        if (onServer != null && writes.sweepMissing(onServer, cursor, System.currentTimeMillis())) cycleAgain()
        if (recovery == Writes.Recovery.RESTORED) db.meta().delete(Library.RESTORED)
        return Outcome.DONE
    }

    private fun cycleAgain() = synchronized(turn) { again = true }

    private suspend fun failedPull(failure: Failure): Outcome = when {
        (failure as? Failure.Refused)?.code == "cursor_gone" -> {
            db.meta().put(Meta(Library.RESTORED, "true"))
            db.meta().put(Meta(Library.CURSOR, "0"))
            pull()
        }
        failure.status == 401 -> pause()
        else -> wait(failure.offline, failure.retryAfterMs)
    }

    private fun noteUnfetched(changes: List<Change>) {
        for (change in changes) {
            if (change is Change.DocGone) unfetched -= change.id
            if (change !is Change.Doc) continue
            if (change.document.contentState != ContentState.PENDING) unfetched -= change.document.id
            else if (unfetched.add(change.document.id)) rechecks = 0
        }
    }

    /** Most pages arrive within seconds. After about a minute the regular sync is soon enough. */
    private fun recheckUnfetched() {
        recheck?.cancel()
        if (unfetched.isEmpty() || rechecks >= RECHECKS) return
        recheck = scope.launch {
            delay(1000L shl rechecks)
            rechecks += 1
            cycle()
        }
    }

    private companion object {
        const val PAGE = 500
        const val RECHECKS = 6
        const val FAILURES = 5
    }
}
