package doppio.android.sync

import androidx.room3.withWriteTransaction
import doppio.android.api.Anchor
import doppio.android.api.ContentState
import doppio.android.api.CreateHighlight
import doppio.android.api.DocumentKind
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.MarkSeen
import doppio.android.api.PatchDocument
import doppio.android.api.PatchHighlight
import doppio.android.api.PatchSubscription
import doppio.android.api.ReadingPosition
import doppio.android.api.SaveDocument
import doppio.android.api.Subscribe
import doppio.android.api.TagEdit
import doppio.android.api.WireJson
import doppio.android.store.Library
import doppio.android.store.Meta
import doppio.android.store.Pin
import doppio.android.store.currentId
import doppio.android.text.Limit
import doppio.android.text.badTags
import doppio.android.text.clip
import doppio.android.text.pageKey
import doppio.android.text.tooLong
import doppio.android.text.uuidv7

data class TagChange(val before: List<String>, val tags: List<String>)

/** The change was not made. The message is for the person. */
open class Refused(override val message: String) : Exception(message)

/** The highlight a note belongs to is not in the library any more. */
class HighlightGone : Refused("This highlight was deleted.")

/**
 * Every change a person makes goes through here. It is shown at once and queued in the same
 * transaction. Each function returns once the change is stored on this device, and throws if
 * nothing was stored.
 */
class Mutations(private val db: Library, private val writes: Writes, private val afterWrite: () -> Unit) {
    private fun now() = System.currentTimeMillis()

    private suspend fun run(vararg ops: Op) = run(ops.asList())

    private suspend fun run(ops: List<Op>) {
        writes.enqueue(ops, now())
        afterWrite()
    }

    private fun accept(problem: String?) {
        if (problem != null) throw Refused(problem)
    }

    suspend fun restoreRecovered(article: String, key: String) = writes.restoreRecovered(article, key, now()).also { if (it) afterWrite() }

    /** A file may overlap a previous import or a passage recovered locally during sync. */
    internal suspend fun keepRecovered(copies: List<RecoveredHighlight>): Int = db.withWriteTransaction {
        val known = db.meta().valuesLike(Library.RECOVERED + "%").mapTo(mutableSetOf()) {
            WireJson.decodeFromString<RecoveredHighlight>(it)
        }
        val added = copies.filter { known.add(it) }
        for (copy in added) db.meta().put(Meta(Library.RECOVERED + uuidv7(), WireJson.encodeToString(copy)))
        added.size
    }

    suspend fun clearRecovered(keys: List<String>) {
        db.withWriteTransaction {
            for (key in keys) {
                require(key.startsWith(Library.RECOVERED))
                db.meta().delete(key)
            }
        }
    }

    suspend fun pinOffline(id: String, keep: Boolean, pages: Boolean = false) {
        db.withWriteTransaction {
            val current = db.currentId(id)
            if (keep) {
                val doc = db.documents().get(current) ?: throw Refused("This article was deleted.")
                if (doc.contentState == ContentState.NONE) throw Refused("This article has no text to download.")
                if (pages && doc.kind != DocumentKind.PDF) throw Refused("Only PDFs have pages to download.")
                if (pages) db.pins().put(Pin(current, true)) else db.pins().addTextPins(listOf(Pin(current)))
            } else {
                db.pins().delete(listOf(current))
            }
        }
        afterWrite()
    }

    /** Change only the boxes the reader touched. A replaced ID must not unpin an older copy. */
    internal suspend fun editPins(changes: Map<String, Boolean>) {
        if (changes.isEmpty()) return
        db.withWriteTransaction {
            for (ids in changes.keys.chunked(500)) {
                if (db.documents().pinnable(ids) != ids.size) throw Refused("This list changed. Reopen offline pins and try again.")
                val (add, remove) = ids.partition { changes.getValue(it) }
                if (add.isNotEmpty()) db.pins().addTextPins(add.map { Pin(it) })
                if (remove.isNotEmpty()) db.pins().delete(remove)
            }
        }
        afterWrite()
    }

    /** A page that is already saved moves to the location too. */
    suspend fun saveUrl(url: String, title: String? = null, location: Location = Location.INBOX): String {
        val at = now()
        val id = uuidv7(at)
        val save = Op.SaveDoc(id, SaveDocument(url, at, title?.let { clip(it, Limit.SAVE_TITLE) }, location))
        // The server leaves a page it already has where it is, so ask for the move as well.
        val page = pageKey(url)
        val had = db.documents().addresses().find { pageKey(it.url) == page }
        val move = Op.PatchDoc(id, PatchDocument(at, location)).takeIf { had != null && had.location != location }
        run(listOfNotNull(save, move))
        return id
    }

    /** Moving an article also marks it seen. */
    suspend fun moveDocument(id: String, location: Location) = run(Op.PatchDoc(id, PatchDocument(now(), location, seen = true)))

    suspend fun undoMove(id: String, location: Location, seen: Boolean?) = run(Op.PatchDoc(id, PatchDocument(now(), location, seen)))

    internal suspend fun editSelected(selection: List<SelectedArticle>, edit: SelectionEdit, undo: Boolean = false) =
        writes.editSelection(selection, edit, undo, now()).also { if (it.isNotEmpty()) afterWrite() }

    suspend fun setSeen(ids: List<String>, seen: Boolean) {
        val at = now()
        run(ids.chunked(SEEN_CHUNK).map { Op.SetSeen(MarkSeen(it, seen, at)) })
    }

    suspend fun setProgress(id: String, progress: Double, position: ReadingPosition? = null) =
        run(Op.PatchDoc(id, PatchDocument(now(), progress = progress, readingPosition = position)))

    suspend fun setDocumentTags(id: String, change: TagChange) {
        accept(badTags(change.tags))
        run(Op.PatchDoc(id, PatchDocument(now(), tags = change.tags, tagEdit = TagEdit(uuidv7(), change.before))))
    }

    suspend fun deleteDocument(id: String) = run(Op.DeleteDoc(id))

    suspend fun createHighlight(documentId: String, quote: String, anchor: Anchor?, color: Ink, note: String? = null): String {
        accept(tooLong(Limit.QUOTE, quote) ?: tooLong(Limit.NOTE, note.orEmpty()))
        val at = now()
        val id = uuidv7(at)
        run(Op.PutMark(id, CreateHighlight(documentId, quote, at, anchor, color, note)))
        return id
    }

    suspend fun editHighlight(id: String, color: Ink? = null, tags: TagChange? = null) {
        accept(badTags(tags?.tags.orEmpty()))
        val edit = tags?.let { TagEdit(uuidv7(), it.before) }
        run(Op.PatchMark(id, PatchHighlight(now(), color = color, tags = tags?.tags, tagEdit = edit)))
    }

    /**
     * Replace the text the person started from. If another device changed the note since, the result
     * holds both texts. Returns the note as stored.
     */
    suspend fun editNote(id: String, from: String, to: String): String {
        accept(tooLong(Limit.NOTE, to))
        val stored = writes.enqueueNote(id, from, to, now()) ?: throw HighlightGone()
        afterWrite()
        return stored
    }

    /** The person looked at it in the review. */
    suspend fun markReviewed(id: String, days: Int? = null) = run(reviewPatch(id, now(), days))

    suspend fun deleteHighlight(id: String) = writes.removeHighlight(id, now())?.also { afterWrite() }

    suspend fun undoDeleteHighlight(mark: Highlight) = writes.restoreHighlight(mark, now()).also { if (it) afterWrite() }

    /** The feed names itself. A site's label for its feed is often just "Atom". */
    suspend fun follow(feedUrl: String): String {
        val at = now()
        val id = uuidv7(at)
        run(Op.Follow(id, at, Subscribe(feedUrl)))
        return id
    }

    suspend fun editSubscription(id: String, title: String? = null, folder: String? = null) {
        accept(tooLong(Limit.FEED_NAME, title.orEmpty()) ?: tooLong(Limit.FOLDER, folder.orEmpty()))
        run(Op.PatchFeed(id, PatchSubscription(title, folder)))
    }

    suspend fun unfollow(id: String) = run(Op.Unfollow(id))

    private companion object {
        const val SEEN_CHUNK = 1000
    }
}
