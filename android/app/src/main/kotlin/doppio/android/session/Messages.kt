package doppio.android.session

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.getAndUpdate
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

sealed interface Action {
    val label: String

    data class Run(override val label: String, val run: suspend () -> Unit) : Action
    data class CopyNote(val note: String, val copied: () -> Unit) : Action {
        override val label get() = "Copy the note"
    }
}

data class Message(val id: Long, val text: String, val action: Action?, val heard: () -> Unit = {}) {
    val showMs: Int
        get() = when (action) {
            null -> 5_000
            is Action.Run -> 9_000
            // The text may be nowhere else.
            is Action.CopyNote -> 30_000
        }
}

/** `CHANGED` means that something newer was done since, so there is nothing left to take back. */
enum class Undone { DONE, CHANGED, FAILED }

private class Undo(val run: suspend () -> Undone)

/** What the app says to the person, and the changes they can take back. */
class Messages {
    private val state = MutableStateFlow(emptyList<Message>())
    val shown: StateFlow<List<Message>> = state.asStateFlow()
    private var made = 0L

    private var done = listOf<Undo>()
    private var undoShown: Long? = null
    private val turn = Mutex()

    @Synchronized
    fun say(text: String, action: Action? = null, heard: () -> Unit = {}): Long {
        val message = Message(++made, text, action, heard)
        state.update { it.takeLast(2) + message }
        return message.id
    }

    /** A message about a note that has no place to stay. */
    fun offerNote(text: String, note: String, copied: () -> Unit = {}) = say(text, Action.CopyNote(note, copied))

    /** Nobody may have read it. A note that is nowhere else is offered again at the next start. */
    fun expire(message: Message) =
        if (message.action is Action.CopyNote) state.update { it - message } else dismiss(message.id)

    fun dismiss(id: Long) {
        val gone = state.getAndUpdate { all -> all.filter { it.id != id } }
        gone.find { it.id == id }?.heard?.invoke()
    }

    /** Changes that can be undone, and undoing them, happen one after the other in the order they were asked for. */
    suspend fun <T> inTurn(work: suspend () -> T): T = turn.withLock { work() }

    /** Say what was done. The person can take it back from the message, or later with the key for undo. */
    fun sayUndoable(said: String, undo: suspend () -> Undone) {
        val entry = Undo(undo)
        done = done.takeLast(LIMIT - 1) + entry
        sayOne(said, undoing("Undo", entry))
    }

    /** Say that something was done for good. The key for undo must not take back an older change in its place. */
    fun sayFinal(said: String) {
        done = emptyList()
        sayOne(said)
    }

    suspend fun undoLast() = inTurn {
        val newest = done.lastOrNull()
        if (newest != null) takeBack(newest) else sayOne("Nothing to undo.")
    }

    private fun undoing(label: String, entry: Undo) = Action.Run(label) { inTurn { takeBack(entry) } }

    /** One message at a time, so a button for undo always means the newest change. */
    private fun sayOne(text: String, action: Action? = null) {
        undoShown?.let(::dismiss)
        undoShown = say(text, action)
    }

    private suspend fun takeBack(entry: Undo) {
        if (entry !in done) return
        val result = entry.run()
        if (result == Undone.FAILED) return
        done = done - entry
        val text = if (result == Undone.DONE) "Undone." else "That was changed again since, so it stays as it is."
        sayOne(text, done.lastOrNull()?.let { undoing("Undo one more", it) })
    }

    private companion object {
        const val LIMIT = 50
    }
}
