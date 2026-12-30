package doppio.android.session

import android.content.Context
import androidx.core.content.edit
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.store.Library
import doppio.android.sync.HighlightGone
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient

/** A note being typed on a highlight. `from` is the text the person started with. */
@Serializable
data class Draft(
    val highlight: String,
    val from: String,
    val to: String,
    val passage: Passage? = null,
    @Transient val damaged: Boolean = false,
) {
    @Serializable
    data class Passage(val documentId: String, val quote: String, val color: Ink, val tags: List<String>)

    companion object {
        fun from(mark: Highlight, from: String, to: String) =
            Draft(mark.id, from, to, Passage(mark.documentId, mark.quote, mark.color, mark.tags))
    }
}

/** Notes being typed wait here until they are stored, also across a restart. */
class Drafts(context: Context, userId: String, private val db: Library) {
    private val prefs = context.getSharedPreferences(nameFor(userId), Context.MODE_PRIVATE)

    private fun read(id: String): Draft? {
        val draft = prefs.read<Draft>(id)
        if (draft != null && draft.highlight == id) return draft
        return prefs.getString(id, null)?.let { Draft(id, "", it, damaged = true) }
    }

    fun of(highlight: String): Draft? = read(highlight)?.takeUnless { it.damaged }

    fun all(): List<Draft> = prefs.all.keys.mapNotNull(::read)

    @Synchronized fun hold(draft: Draft) {
        if (!db.signedOut) prefs.write(draft.highlight, draft)
    }

    /** Saving or copying an old note can finish after the editor has stored a replacement. */
    @Synchronized fun release(draft: Draft) {
        if (!db.signedOut && read(draft.highlight) == draft) prefs.edit { remove(draft.highlight) }
    }

    /** A deleted passage must have a durable local copy before its draft can go. */
    suspend fun store(draft: Draft, triage: Triage, messages: Messages): String? {
        var gone = draft.damaged
        var stored = draft.to
        val problem = if (draft.damaged) "This device could not read the draft." else triage.change {
            try {
                stored = editNote(draft.highlight, draft.from, draft.to)
            } catch (e: HighlightGone) {
                gone = true
                throw e
            }
        }
        if (problem == null) {
            release(draft)
            return stored
        }
        var message = "The note was not saved. $problem"
        if (gone && draft.to.isEmpty()) {
            release(draft)
            return null
        }
        if (gone) {
            val failed = triage.recoverDraft(draft)
            if (failed == null) {
                release(draft)
                message += " A local copy is in Settings > Account > Recovered highlights."
            } else {
                message += " $failed"
            }
        }
        messages.offerNote(message, draft.to) { release(draft) }
        return null
    }

    companion object {
        private fun nameFor(userId: String) = "drafts-$userId"
        fun delete(context: Context, userId: String) = context.deleteSharedPreferences(nameFor(userId))
    }
}
