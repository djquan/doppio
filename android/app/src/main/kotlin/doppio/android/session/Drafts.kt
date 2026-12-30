package doppio.android.session

import android.content.Context
import androidx.core.content.edit
import doppio.android.sync.HighlightGone
import kotlinx.serialization.Serializable

/** A note being typed on a highlight. `from` is the text the person started with. */
@Serializable
data class Draft(val highlight: String, val from: String, val to: String)

/** Notes being typed wait here until they are stored, also across a restart. */
class Drafts(context: Context, userId: String) {
    private val prefs = context.getSharedPreferences(nameFor(userId), Context.MODE_PRIVATE)

    fun of(highlight: String): Draft? = prefs.read(highlight)

    fun all(): List<Draft> = prefs.all.keys.mapNotNull { of(it) }

    @Synchronized fun hold(draft: Draft) = prefs.write(draft.highlight, draft)

    @Synchronized fun drop(highlight: String) = prefs.edit { remove(highlight) }

    /** Saving or copying an old note can finish after the editor has stored a replacement. */
    @Synchronized fun release(draft: Draft) {
        if (of(draft.highlight) == draft) drop(draft.highlight)
    }

    /** Store a note. If that fails, say so and keep the text, unless its highlight is gone. */
    suspend fun store(draft: Draft, triage: Triage, messages: Messages): String? {
        var gone = false
        var stored = draft.to
        val problem = triage.change {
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
        if (gone) release(draft)
        messages.offerNote("The note was not saved. $problem", draft.to) { release(draft) }
        return null
    }

    companion object {
        private fun nameFor(userId: String) = "drafts-$userId"
        fun delete(context: Context, userId: String) = context.deleteSharedPreferences(nameFor(userId))
    }
}
