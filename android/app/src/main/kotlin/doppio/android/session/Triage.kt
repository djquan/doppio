package doppio.android.session

import android.database.sqlite.SQLiteFullException
import android.util.Log
import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.store.Library
import doppio.android.store.currentId
import doppio.android.sync.Mutations
import doppio.android.sync.RecoveredHighlight
import doppio.android.sync.Refused
import doppio.android.sync.SelectedArticle
import doppio.android.sync.SelectionEdit
import doppio.android.text.mergeNote
import doppio.android.text.plural
import doppio.android.text.valid
import kotlinx.coroutines.CancellationException

private val SAID = mapOf(
    Location.ARCHIVE to "Archived.",
    Location.LATER to "Saved for later.",
    Location.INBOX to "Moved to inbox.",
    Location.FEED to "Moved to feed.",
)

/** Changes made from a screen, with a message for the person and a way to take them back. */
class Triage(private val db: Library, private val mutations: Mutations, private val messages: Messages) {
    /** Returns null once the change is stored on this device, or what went wrong, in words to show next to what was typed. */
    suspend fun change(write: suspend Mutations.() -> Unit): String? = try {
        mutations.write()
        null
    } catch (e: CancellationException) {
        throw e
    } catch (e: Refused) {
        e.message
    } catch (_: SQLiteFullException) {
        "There is no room left on this device, so that was not saved. Free up some space and try again."
    } catch (e: Exception) {
        Log.e("Doppio", "a change was not stored", e)
        "That could not be saved on this device. Try again."
    }

    /** For a change with no field of its own: says in a message that it was made, or why not. */
    suspend fun changeAndSay(said: String? = null, write: suspend Mutations.() -> Unit): Boolean {
        val problem = change(write)
        (problem ?: said)?.let { messages.say(it) }
        return problem == null
    }

    /** Returns whether the change was stored on this device. */
    suspend fun move(document: Document, to: Location): Boolean = messages.inTurn {
        val (id, location, seen) = Triple(document.id, document.location, document.seen)
        if (!changeAndSay { moveDocument(id, to) }) return@inTurn false
        messages.sayUndoable(SAID.getValue(to)) {
            val ids = untouched(listOf(document)) { _, now -> now.location == to }
            undo(ids) { undoMove(ids.single(), location, seen) }
        }
        true
    }

    internal suspend fun editArticles(docs: List<Document>, edit: SelectionEdit, queue: Queue): String? = messages.inTurn {
        var changed = emptyList<SelectedArticle>()
        val problem = change { changed = editSelected(docs.map(::SelectedArticle), edit) }
        if (problem != null) return@inTurn problem
        if (changed.isEmpty()) return@inTurn when (edit) {
            is SelectionEdit.AddTag -> "No articles need this tag."
            else -> "No articles need this change."
        }
        val count = plural(changed.size, "article")
        val said = when (edit) {
            SelectionEdit.Archive -> "Archived $count."
            is SelectionEdit.AddTag -> "Tagged $count."
            is SelectionEdit.Seen -> "Marked $count as ${if (edit.seen) "seen" else "unseen"}."
        }
        val released = if (edit is SelectionEdit.Seen && edit.seen) queue.release(changed.map { it.id }) else emptySet()
        messages.sayUndoable(said) {
            var undone = emptyList<SelectedArticle>()
            when {
                !changeAndSay { undone = editSelected(changed, edit, undo = true) } -> Undone.FAILED
                undone.isEmpty() -> Undone.CHANGED
                else -> {
                    if (released.isNotEmpty()) queue.reopen(undone.map { it.id }.filter { it in released })
                    Undone.DONE
                }
            }
        }
        null
    }

    internal suspend fun recoverDraft(draft: Draft): String? = change {
        val passage = draft.passage
        val title = passage?.let { db.documents().get(db.currentId(it.documentId))?.title }.orEmpty()
        val copy = RecoveredHighlight(title, passage?.quote.orEmpty(), draft.to, passage?.color ?: Ink.YELLOW, passage?.tags.orEmpty())
        if (!copy.valid()) throw Refused("Copy the note to keep the text.")
        keepRecovered(listOf(copy))
    }

    suspend fun removeHighlight(id: String, message: String, draft: Draft? = null): String? = messages.inTurn {
        var removed: Highlight? = null
        val problem = change { removed = deleteHighlight(id) }
        if (problem != null) return@inTurn problem
        val mark = removed
        if (mark == null || mark.source != "doppio") {
            messages.sayFinal(message)
        } else {
            val saved = if (draft == null) mark else mark.copy(note = mergeNote(mark.note, draft.from, draft.to))
            messages.sayUndoable(message) {
                var restored = false
                when {
                    !changeAndSay { restored = undoDeleteHighlight(saved) } -> Undone.FAILED
                    restored -> Undone.DONE
                    else -> Undone.CHANGED
                }
            }
        }
        null
    }

    /** Nothing brings a deleted article back, so the person is asked first. */
    suspend fun delete(document: Document): Boolean = messages.inTurn {
        changeAndSay { deleteDocument(document.id) }.also { if (it) messages.sayFinal("Deleted.") }
    }

    /** Marked as seen, an article also leaves the list that kept it because it was opened there. */
    suspend fun mark(documents: List<Document>, seen: Boolean, queue: Queue?): Boolean = messages.inTurn {
        val marked = documents.filter { it.seen != seen }
        if (marked.isEmpty()) return@inTurn true
        val ids = marked.map { it.id }
        if (!changeAndSay { setSeen(ids, seen) }) return@inTurn false
        val released = if (seen) queue?.release(documents.map { it.id }).orEmpty() else emptySet()
        val what = if (ids.size == 1) "Marked" else "Marked ${plural(ids.size, "item")}"
        messages.sayUndoable("$what as ${if (seen) "seen" else "unseen"}.") {
            val still = untouched(marked) { was, now -> now.seen == seen && now.location == was.location }
            undo(still) { setSeen(still, !seen) }.also { if (it == Undone.DONE) queue?.reopen(released) }
        }
        true
    }

    /** Which of these are still as the change left them? Something newer, from anywhere, is not undone. */
    private suspend fun untouched(documents: List<Document>, left: (was: Document, now: Document) -> Boolean): List<String> =
        documents.mapNotNull { was -> db.documents().get(db.currentId(was.id))?.takeIf { left(was, it) }?.id }

    private suspend fun undo(ids: List<String>, write: suspend Mutations.() -> Unit): Undone = when {
        ids.isEmpty() -> Undone.CHANGED
        changeAndSay(write = write) -> Undone.DONE
        else -> Undone.FAILED
    }
}
