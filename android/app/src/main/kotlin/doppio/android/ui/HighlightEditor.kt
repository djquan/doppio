package doppio.android.ui

import android.content.ClipData
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.session.Draft
import doppio.android.session.Session
import doppio.android.sync.TagChange
import doppio.android.text.Limit
import doppio.android.text.asText
import doppio.android.text.tooLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.launch

/** What copying a highlight puts on the clipboard. */
fun Highlight.toCopy(): ClipData = ClipData.newPlainText("Highlight", asText)

@Composable
fun HighlightEditor(app: AppState, sheet: Sheet.EditHighlight, onClose: () -> Unit) {
    val found by remember(app.session, sheet.id) {
        app.session.db.highlights().watch(sheet.id).onEach { if (it == null) onClose() }
    }.collectAsStateWithLifecycle(null)
    found?.let { Editor(app.session, app, it, sheet.note, onClose) }
}

/**
 * A note that is being typed. Every letter is held where a phone that goes flat cannot lose it, and
 * the note is stored when the editor closes.
 */
private class Note(private val session: Session, highlight: Highlight) {
    private val id = highlight.id
    private val held = session.drafts.of(id)
    private var pending = held
    private var latest = highlight
    /** The stored text that this one started from. */
    private var from = held?.from ?: highlight.note
    var text by mutableStateOf(held?.to ?: highlight.note)
        private set
    var deleting by mutableStateOf(false)
        private set

    fun type(to: String) {
        text = to
        if (to == from) {
            pending?.let(session.drafts::release)
            pending = null
        } else {
            pending = Draft.from(latest, from, to).also(session.drafts::hold)
        }
    }

    /** Another device changed it. It shows as long as nothing was typed here. */
    fun changed(mark: Highlight) {
        latest = mark
        val to = mark.note
        if (to == held?.to) from = to
        if (text != from) return
        from = to
        text = to
    }

    suspend fun delete(): String? {
        val draft = pending?.takeIf { text != from }
        if (draft != null) tooLong(Limit.NOTE, draft.to)?.let { return it }
        deleting = true
        val problem = session.triage.removeHighlight(id, "Highlight deleted.", draft)
        if (problem == null) draft?.let(session.drafts::release) else deleting = false
        return problem
    }

    fun store() {
        if (deleting || text == from) return
        val draft = pending ?: return
        session.scope.launch {
            val stored = session.drafts.store(draft, session.triage, session.messages)
            if (stored != null && stored != draft.to) session.messages.say("This note was also changed on another device. Both texts are kept.")
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Editor(session: Session, app: AppState, highlight: Highlight, focusNote: Boolean, onClose: () -> Unit) {
    val id = highlight.id
    val note = remember(id) { Note(session, highlight) }
    LaunchedEffect(highlight) { note.changed(highlight) }
    DisposableEffect(note) { onDispose { note.store() } }
    val lists by remember { session.db.highlights().tagLists() }.collectAsStateWithLifecycle(emptyList())
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboard.current
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { if (focusNote) focus.requestFocus() }

    SheetColumn {
        Column(Modifier.padding(horizontal = 20.dp), Arrangement.spacedBy(12.dp)) {
            if (highlight.quote.isNotEmpty()) Text(highlight.quote, fontFamily = Literata, maxLines = 4, overflow = TextOverflow.Ellipsis)
            Row(Modifier.selectableGroup(), Arrangement.spacedBy(8.dp)) {
                for (ink in Ink.entries) Swatch(ink, highlight.color == ink, ink.name.lowercase()) {
                    app.prefs.change { it.copy(ink = ink) }
                    scope.launch { problem = session.triage.change { editHighlight(id, color = ink) } }
                }
            }
            OutlinedTextField(
                note.text, note::type, Modifier.fillMaxWidth().focusRequester(focus), label = { Text("Note") },
                placeholder = { Text("Why this matters") }, minLines = 3, maxLines = 10,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
                readOnly = note.deleting,
            )
            (tooLong(Limit.NOTE, note.text) ?: problem)?.let { Problem(it) }
            TagEditor(session, highlight.tags, tagsIn(lists)) { tags ->
                if (session.db.highlights().get(id) == null) null else session.triage.change { editHighlight(id, tags = TagChange(highlight.tags, tags)) }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(onClose) { Text("Done") }
                OutlinedButton({ scope.launch { clipboard.setClipEntry(highlight.copy(note = note.text).toCopy().toClipEntry()) } }) { Text("Copy") }
                OutlinedButton({
                    // Room can remove this editor before the delete transaction returns.
                    session.scope.launch(Dispatchers.Main.immediate) {
                        if (note.deleting) return@launch
                        problem = note.delete()
                        if (problem == null) onClose()
                    }
                }, enabled = !note.deleting) { Text("Delete") }
            }
        }
    }
}
