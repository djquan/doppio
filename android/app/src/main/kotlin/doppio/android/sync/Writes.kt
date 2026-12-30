package doppio.android.sync

import androidx.room3.withWriteTransaction
import doppio.android.api.Change
import doppio.android.api.CreateHighlight
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.api.PatchHighlight
import doppio.android.api.ReturnBook
import doppio.android.api.WireJson
import doppio.android.store.IfDeleted
import doppio.android.store.Library
import doppio.android.store.Meta
import doppio.android.store.Outbox
import doppio.android.store.OutboxEntry
import doppio.android.store.currentId
import doppio.android.store.replace
import doppio.android.text.fromKindle
import doppio.android.text.mergeNote
import doppio.android.text.uuidv7
import kotlinx.serialization.Serializable

/** Something the person has to hear, even if the app was closed when it happened. `note` is a text of theirs that has no place to stay. */
@Serializable
data class Notice(val message: String, val note: String? = null)

@Serializable
data class RecoveredHighlight(val title: String, val quote: String, val note: String, val color: Ink, val tags: List<String>) {
    fun matches(mark: Highlight) = mark.quote == quote && mark.note == note && mark.color == color && mark.tags == tags
}

/** Every change to the stored library. Each function does all of its work or none of it. */
class Writes(private val db: Library) {
    /** Show the changes now and queue their requests. A crash cannot leave one without the other. */
    suspend fun enqueue(asked: List<Op>, now: Long) {
        if (asked.isNotEmpty()) db.withWriteTransaction { queue(asked, now) }
    }

    internal suspend fun editSelection(
        selection: List<SelectedArticle>,
        edit: SelectionEdit,
        undo: Boolean,
        now: Long,
    ): List<SelectedArticle> = db.withWriteTransaction {
        if (selection.size > MAX_SELECTION) throw Refused("Choose up to $MAX_SELECTION articles at a time.")
        if (selection.isEmpty()) return@withWriteTransaction emptyList()
        val selected = selection.associateBy { db.currentId(it.id) }
        val plan = edit.plan(selected, db.documents().get(selected.keys), undo, now)
        if (plan.ops.isNotEmpty()) queue(plan.ops, now)
        plan.changed
    }

    /** A recovered copy stays available until the person clears it. Concurrent restores can only add it once. */
    suspend fun restoreRecovered(article: String, key: String, now: Long): Boolean = db.withWriteTransaction {
        require(key.startsWith(Library.RECOVERED))
        val doc = db.documents().get(db.currentId(article))
        if (doc == null || doc.fromKindle) throw Refused("Choose an article that is still in your library.")
        val copy = db.meta().get(key)?.let { WireJson.decodeFromString<RecoveredHighlight>(it) }
        if (copy == null || copy.quote.isBlank()) throw Refused("This local copy is unavailable or has no quote.")
        if (db.highlights().onDocuments(listOf(doc.id)).any(copy::matches)) return@withWriteTransaction false
        val body = CreateHighlight(doc.id, copy.quote, now, null, copy.color, copy.note, copy.tags)
        queue(listOf(Op.PutMark(uuidv7(now), body)), now)
        true
    }

    suspend fun removeHighlight(id: String, now: Long): Highlight? = db.withWriteTransaction {
        val mark = db.highlights().get(db.currentId(id)) ?: return@withWriteTransaction null
        queue(listOf(Op.DeleteMark(mark.id)), now)
        mark
    }

    /** A deleted id cannot be used again. Its article may have been replaced since the deletion. */
    suspend fun restoreHighlight(mark: Highlight, now: Long): Boolean = db.withWriteTransaction {
        if (mark.source != "doppio" || db.highlights().get(db.currentId(mark.id)) != null) return@withWriteTransaction false
        val parent = db.documents().get(db.currentId(mark.documentId)) ?: return@withWriteTransaction false
        val id = uuidv7(now)
        val ops = buildList {
            add(createOf(mark.copy(id = id, documentId = parent.id)))
            mark.reviewedAt?.let { add(reviewPatch(id, it, mark.reviewIntervalDays)) }
        }
        queue(ops, now)
        true
    }

    /**
     * Queue an edit of a note, unless it changes nothing. Returns the note as stored, merged with one
     * that arrived since `was`, or null if the highlight is gone.
     */
    suspend fun enqueueNote(id: String, was: String, typed: String, now: Long): String? = db.withWriteTransaction {
        val row = db.highlights().get(db.currentId(id)) ?: return@withWriteTransaction null
        val note = mergeNote(row.note, was, typed)
        if (note != row.note) queue(listOf(Op.PatchMark(row.id, PatchHighlight(at = now, note = typed, noteWas = was))), now)
        note
    }

    /**
     * The server has another note than the one this device made the highlight with. Add this one to
     * it, or the edit of it that waits already.
     */
    suspend fun addNote(id: String, note: String, now: Long) = db.withWriteTransaction {
        for (entry in db.outbox().all()) {
            val op = entry.op
            if (op !is Op.PatchMark || op.id != id || op.body.note == null) continue
            db.outbox().edit(entry, op.copy(body = op.body.copy(noteWas = "")))
            return@withWriteTransaction
        }
        queue(listOf(Op.PatchMark(id, PatchHighlight(at = now, note = note, noteWas = ""))), now)
    }

    /**
     * The server does not have this highlight. If a note was typed on it here, queue it as a create.
     * Returns whether it was.
     */
    suspend fun returnHighlight(id: String, now: Long): Boolean = db.withWriteTransaction {
        val highlight = db.highlights().get(id)
        val waiting = db.outbox().all()
        if (highlight == null || !typedOn(highlight, waiting)) return@withWriteTransaction false
        createAgain(highlight, waiting, now)
        true
    }

    /** The server will not take a deleted id again, so this create and everything behind it get a new one. */
    suspend fun renewHighlight(seq: Long, id: String) = db.withWriteTransaction {
        val entry = db.outbox().get(seq)
        val create = entry?.op as? Op.PutMark ?: return@withWriteTransaction
        val old = create.id
        db.outbox().put(entry.copy(op = create.copy(id = id), rev = entry.rev + 1, ifDeleted = null))
        for (other in db.outbox().all()) db.outbox().edit(other, other.op.rewrite(old, id))
        db.replace(old, id)
        val row = db.highlights().get(old) ?: return@withWriteTransaction
        db.highlights().delete(listOf(old))
        db.highlights().put(listOf(row.copy(id = id)))
    }

    enum class Recovery { REVIEWS, RESTORED }

    /** Store the cursor with its rows. Return whether there is anything to send back. */
    suspend fun applyServer(changes: List<Change>, cursor: Long? = null, recovery: Recovery? = null): Boolean = db.withWriteTransaction {
        val offered = takeRows(changes, recovery)
        if (cursor != null) db.meta().put(Meta(Library.CURSOR, cursor.toString()))
        offered
    }

    /** A newer review always counts. Only a confirmed restore warrants offering old Kindle edits. */
    private fun recover(changes: List<Change>, before: Rows, pending: List<Op>, mode: Recovery): List<OutboxEntry> {
        val reviewing = pending.filterIsInstance<Op.PatchMark>().filter { it.body.reviewedAt != null }.map { it.id }.toSet()
        val creating = pending.filterIsInstance<Op.PutMark>().map { it.id }.toSet()
        val books = pending.filterIsInstance<Op.PutBook>().map { it.id }.toSet()
        val now = System.currentTimeMillis()
        val offers = mutableListOf<OutboxEntry>()
        if (mode == Recovery.RESTORED) for ((book) in changes.filterIsInstance<Change.Doc>()) {
            if (!book.fromKindle || book.tags.isNotEmpty() || book.id in books) continue
            val ours = before.documents[book.id] ?: continue
            if (ours.tags.isNotEmpty()) offers += OutboxEntry(op = returnOf(ours), queuedAt = now)
        }
        for ((theirs) in changes.filterIsInstance<Change.Mark>()) {
            val ours = before.highlights[theirs.id] ?: continue
            if (mode == Recovery.RESTORED && theirs.source == "kindle" && ours.id !in creating &&
                (ours.note != theirs.note || ours.color != theirs.color || ours.tags != theirs.tags)
            ) {
                offers += OutboxEntry(op = createOf(ours), queuedAt = now, ifDeleted = IfDeleted.STAYS)
            }
            if (ours.reviewedAt != null && ours.reviewedAt > (theirs.reviewedAt ?: -1) && ours.id !in reviewing) {
                offers += OutboxEntry(op = reviewPatch(ours.id, ours.reviewedAt, ours.reviewIntervalDays), queuedAt = now)
            }
        }
        return offers
    }

    /**
     * Take a request off the queue once it was answered, along with the row the server answered with.
     * That row counts even after a 200, because the change may have lost to a later one. An entry that
     * was edited meanwhile holds a newer request, so it stays. Returns whether it was unedited.
     */
    suspend fun finish(sent: OutboxEntry, row: Change? = null, refetch: List<Key> = emptyList(), notice: Notice? = null): Boolean =
        db.withWriteTransaction {
            val unedited = db.outbox().get(sent.seq)?.rev == sent.rev
            if (unedited) {
                db.outbox().delete(sent.seq)
                if (refetch.isNotEmpty()) askAgainFor(refetch)
            }
            // A queued edit can precede the first pull after a restore. A review's own reply
            // may correct a fast clock, so accept the server time in that case.
            val edit = sent.op is Op.PatchMark && sent.op.body.reviewedAt == null
            val refused = if (unedited && sent.op is Op.PutMark && sent.ifDeleted != IfDeleted.STAYS && row is Change.MarkGone) {
                db.highlights().get(sent.op.id)
            } else null
            if (row != null) takeRows(listOf(row), if (edit) Recovery.REVIEWS else null)
            // A later note can already be bringing this mark back under a new id.
            val message = if (refused != null && db.highlights().get(refused.id) == null) {
                val title = db.documents().get(refused.documentId)?.title.orEmpty()
                val copy = RecoveredHighlight(title, refused.quote, refused.note, refused.color, refused.tags)
                db.meta().put(Meta(Library.RECOVERED + uuidv7(System.currentTimeMillis()), WireJson.encodeToString(copy)))
                // CopyNote would retain the same private text in a second, persistent notice.
                Notice("Download the unsynced highlight in Settings > Account.")
            } else notice
            if (unedited && message != null) db.meta().put(Meta(Library.NOTICE + uuidv7(System.currentTimeMillis()), WireJson.encodeToString(message)))
            unedited
        }

    /** A refetch can race a local highlight. Only a sync tombstone proves the article was deleted. */
    suspend fun forgetIfUnmarked(id: String) {
        db.withWriteTransaction {
            if (!db.highlights().anyOn(id)) takeRows(listOf(Change.DocGone(id)), null)
        }
    }

    /** Remember rows that this device may show wrongly, until the server was asked for them. */
    private suspend fun askAgainFor(keys: List<Key>) = db.meta().put(Meta(Library.REFETCH, WireJson.encodeToString(refetches() + keys)))

    suspend fun refetches(): List<Key> =
        db.meta().get(Library.REFETCH)?.let { WireJson.decodeFromString<List<Key>>(it) }.orEmpty()

    /**
     * A save or a follow returned a row that already existed. Take the request off the queue if it was
     * on it, replace the temporary row, repoint the queue, and remember the real id for screens and
     * edits that still hold the temporary one. A deletion of that row that was asked for before is off,
     * because the person wants it again. This device has dropped its highlights, so they are read anew.
     */
    suspend fun adoptExisting(finished: OutboxEntry?, tempId: String, real: Key, existing: Change?) = db.withWriteTransaction {
        finished?.let { db.outbox().delete(it.seq) }
        db.replace(tempId, real.id)
        val (undone, waiting) = db.outbox().all().partition { finished != null && it.seq < finished.seq && it.op.deletes(real.id) }
        if (undone.isNotEmpty()) {
            for (entry in undone) db.outbox().delete(entry.seq)
            askAgainFor(listOf(real))
        }
        val abandoned = abandonedWith(tempId, waiting.map { it.op })
        val pending = waiting.mapNotNull { entry ->
            val op = withoutRows(entry.op, abandoned)?.rewrite(tempId, real.id)
            if (op == null) db.outbox().delete(entry.seq) else db.outbox().edit(entry, op)
            op
        }
        val moved = if (real.kind == Kind.DOCUMENT) listOf(tempId) else emptyList()
        val before = load(listOf(Key(real.kind, tempId), real) + pending.flatMap { it.touches }, moved + deletedDocuments(pending))
        val after = before.copy()
        if (real.kind == Kind.DOCUMENT) {
            after.highlights.replaceAll { _, h -> if (h.documentId == tempId) h.copy(documentId = real.id) else h }
            after.documents.remove(tempId)
        } else after.subscriptions.remove(tempId)
        if (existing != null) after.apply(existing)
        reapply(after, pending)
        if (real.kind == Kind.DOCUMENT && real.id in after.documents) db.pins().adopt(tempId, real.id)
        persist(before, after)
    }

    /**
     * Finish a first download: delete rows the server no longer has, except ones still waiting to be
     * created. Highlights are never just deleted. A restored backup may be older than they are, so
     * they are queued to be made again, and the server knows which ones a person deleted. Returns
     * whether there are any.
     */
    suspend fun sweepMissing(onServer: Set<Key>, cursor: Long, now: Long): Boolean = db.withWriteTransaction {
        val waiting = db.outbox().all()
        val created = createdBy(waiting)
        val missing = db.highlights().owners().filter { Key(Kind.HIGHLIGHT, it.id) !in onServer && it.id !in created }
        // Kindle can import a missing book before its highlights are sent. They would then
        // succeed without a 404, so offer the book's tags before sending any highlights.
        val returning = waiting.mapNotNull { (it.op as? Op.PutBook)?.id }.toSet()
        val lost = missing.map { it.documentId }.distinct().filter { it !in returning && Key(Kind.DOCUMENT, it) !in onServer }
        for (ids in lost.chunked(CHUNK)) {
            for (book in db.documents().get(ids)) {
                if (book.fromKindle && book.tags.isNotEmpty()) db.outbox().put(OutboxEntry(op = returnOf(book), queuedAt = now))
            }
        }
        val keep = waiting.flatMapTo(mutableSetOf()) { it.op.touches }
        for (batch in missing.chunked(CHUNK)) {
            for (highlight in db.highlights().get(batch.map { it.id })) {
                keep.add(Key(Kind.DOCUMENT, highlight.documentId))
                createAgain(highlight, waiting, now)
            }
        }
        fun missingFromBoth(key: Key) = key !in onServer && key !in keep
        deleteDocuments(db.documents().ids().filter { missingFromBoth(Key(Kind.DOCUMENT, it)) })
        db.subscriptions().ids().filter { missingFromBoth(Key(Kind.SUBSCRIPTION, it)) }.chunked(CHUNK).forEach { db.subscriptions().delete(it) }
        db.meta().put(Meta(Library.CURSOR, cursor.toString()))
        missing.isNotEmpty()
    }

    private suspend fun queue(asked: List<Op>, now: Long) {
        val ops = asked.map { aimed(it) }
        val before = load(ops.flatMap { it.touches }, deletedDocuments(ops))
        val after = before.copy()
        for (op in ops) {
            op.effect(after)
            if (op is Op.PatchDoc && op.isProgressOnly && foldLast(op, after)) continue
            db.outbox().put(OutboxEntry(op = op, queuedAt = now))
        }
        persist(before, after)
    }

    private suspend fun foldLast(op: Op.PatchDoc, rows: Rows): Boolean {
        val last = db.outbox().last() ?: return false
        val previous = last.op as? Op.PatchDoc ?: return false
        if (op.id != previous.id || !previous.isProgressOnly) return false
        val article = rows.documents[op.id]?.kind == DocumentKind.ARTICLE
        val body = previous.body.foldProgress(op.body, article) ?: return false
        db.outbox().edit(last, op.copy(body = body))
        return true
    }

    /** The same request, aimed at the real rows if it names ones that were replaced. */
    private suspend fun aimed(op: Op): Op = op.touches.fold(op) { aimed, (_, id) ->
        val real = db.currentId(id)
        if (real == id) aimed else aimed.rewrite(id, real)
    }

    /** Replace rows by the server's, then put every pending request back on top of them. */
    private suspend fun takeRows(changes: List<Change>, recovery: Recovery?): Boolean {
        keepTyped(changes)
        val pending = db.outbox().all().map { it.op }
        val removed = changes.mapNotNull { (it as? Change.DocGone)?.id }
        val before = load(changes.map { it.key } + pending.flatMap { it.touches }, removed + deletedDocuments(pending))
        val offers = recovery?.let { recover(changes, before, pending, it) }.orEmpty()
        for (offer in offers) db.outbox().put(offer)
        val after = before.copy()
        for (change in changes) after.apply(change)
        reapply(after, pending + offers.map { it.op }, changes.filterIsInstance<Change.Mark>().map { it.highlight.id })
        persist(before, after)
        return offers.isNotEmpty()
    }

    /**
     * A note typed here outlives the deletion of its highlight elsewhere. A highlight that is still to
     * be created does so anyway.
     */
    private suspend fun keepTyped(changes: List<Change>) {
        val documents = changes.mapNotNull { (it as? Change.DocGone)?.id }.toSet()
        val highlights = changes.mapNotNull { (it as? Change.MarkGone)?.id }.toSet()
        if (documents.isEmpty() && highlights.isEmpty()) return
        val waiting = db.outbox().all()
        val edited = waiting.mapNotNull { (it.op as? Op.PatchMark)?.takeIf { patch -> patch.body.note != null }?.id }.toSet() - createdBy(waiting)
        val possible = if (documents.isEmpty()) edited.intersect(highlights) else edited
        for (ids in possible.chunked(CHUNK)) {
            for (highlight in db.highlights().get(ids)) {
                val lost = highlight.id in highlights || highlight.documentId in documents
                if (lost && highlight.note.isNotEmpty()) createAgain(highlight, waiting, System.currentTimeMillis())
            }
        }
    }

    /**
     * Make this highlight again as this device shows it. The create replaces the queued edits, which
     * the row already holds. Only a patch can carry the review time.
     */
    private suspend fun createAgain(h: Highlight, waiting: List<OutboxEntry>, now: Long) {
        for (entry in waiting) if ((entry.op as? Op.PatchMark)?.id == h.id) db.outbox().delete(entry.seq)
        val ifDeleted = if (typedOn(h, waiting)) IfDeleted.RETURNS else IfDeleted.STAYS
        db.outbox().put(OutboxEntry(op = createOf(h), queuedAt = now, ifDeleted = ifDeleted))
        h.reviewedAt?.let { db.outbox().put(OutboxEntry(op = reviewPatch(h.id, it, h.reviewIntervalDays), queuedAt = now)) }
    }

    private fun deletedDocuments(ops: List<Op>) = ops.mapNotNull { (it as? Op.DeleteDoc)?.id }

    private suspend fun load(keys: List<Key>, withHighlights: List<String>): Rows {
        val rows = Rows()
        val ids = keys.groupBy({ it.kind }, { it.id }).mapValues { (_, ids) -> ids.distinct().chunked(CHUNK) }
        for (chunk in ids[Kind.DOCUMENT].orEmpty()) db.documents().get(chunk).associateByTo(rows.documents) { it.id }
        for (chunk in withHighlights.distinct().chunked(CHUNK)) db.highlights().onDocuments(chunk).associateByTo(rows.highlights) { it.id }
        for (chunk in ids[Kind.HIGHLIGHT].orEmpty()) db.highlights().get(chunk).associateByTo(rows.highlights) { it.id }
        for (chunk in ids[Kind.SUBSCRIPTION].orEmpty()) db.subscriptions().get(chunk).associateByTo(rows.subscriptions) { it.id }
        return rows
    }

    /** Write what differs between two working sets. */
    private suspend fun persist(before: Rows, after: Rows) {
        db.documents().put(changed(before.documents, after.documents))
        db.highlights().put(changed(before.highlights, after.highlights))
        db.subscriptions().put(changed(before.subscriptions, after.subscriptions))
        deleteDocuments(before.documents.keys - after.documents.keys)
        (before.highlights.keys - after.highlights.keys).chunked(CHUNK).forEach { db.highlights().delete(it) }
        (before.subscriptions.keys - after.subscriptions.keys).chunked(CHUNK).forEach { db.subscriptions().delete(it) }
    }

    private suspend fun deleteDocuments(ids: Collection<String>) = ids.chunked(CHUNK).forEach {
        db.documents().delete(it)
        db.contents().delete(it)
        db.pins().delete(it)
    }

    private suspend fun Outbox.edit(entry: OutboxEntry, op: Op) {
        if (op != entry.op) put(entry.copy(op = op, rev = entry.rev + 1))
    }
}

/** Below the number of variables that SQLite takes in one statement. */
private const val CHUNK = 900

private fun <T> changed(before: Map<String, T>, after: Map<String, T>) = after.filter { (id, row) -> before[id] != row }.values

private fun createOf(h: Highlight) = Op.PutMark(h.id, CreateHighlight(h.documentId, h.quote, h.highlightedAt, h.anchor, h.color, h.note, h.tags))

internal fun reviewPatch(id: String, at: Long, days: Int?) = Op.PatchMark(id, PatchHighlight(at, reviewedAt = at, reviewIntervalDays = days))

fun returnOf(book: Document) = Op.PutBook(book.id, ReturnBook(book.title, book.sortAt, book.author, book.tags))

/** Does a note on this highlight wait to be sent? */
private fun typedOn(h: Highlight, waiting: List<OutboxEntry>) =
    h.note.isNotEmpty() && waiting.any { (it.op as? Op.PatchMark)?.run { id == h.id && body.note != null } == true }

private fun createdBy(waiting: List<OutboxEntry>) = waiting.mapNotNull { (it.op as? Op.PutMark)?.id }.toSet()

private fun Op.deletes(id: String) = this is Op.DeleteDoc && this.id == id || this is Op.Unfollow && this.id == id

/**
 * The temporary row and its highlights, if the person deleted it again before it was sent.
 * They took back their save or follow, so none of it may reach the row that was already there.
 */
private fun abandonedWith(tempId: String, waiting: List<Op>): Set<String> {
    if (waiting.none { it.deletes(tempId) }) return emptySet()
    return waiting.mapNotNullTo(mutableSetOf(tempId)) { op -> (op as? Op.PutMark)?.takeIf { it.body.documentId == tempId }?.id }
}

/** The request without the parts that name one of these rows, or null if nothing is left. */
private fun withoutRows(op: Op, ids: Set<String>): Op? {
    if (op.touches.none { it.id in ids }) return op
    if (op !is Op.SetSeen) return null
    val rest = op.body.ids - ids
    return if (rest.isEmpty()) null else op.copy(body = op.body.copy(ids = rest))
}
