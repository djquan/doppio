package doppio.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Location
import doppio.android.session.Session
import doppio.android.session.listRows
import doppio.android.sync.MAX_SELECTION
import doppio.android.sync.SelectionEdit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

@Composable
internal fun SelectArticles(session: Session, sheet: Sheet.SelectArticles, change: (Set<String>) -> Unit, close: () -> Unit) {
    val (place, ids) = sheet
    val queue = remember(session, place) { session.queues.at(place.visit, place.list) }
    val state by queue.state.collectAsStateWithLifecycle()
    val listing by remember(queue, state.filter, state.downloadedOnly) {
        session.listRows(queue, state.filter, state.downloadedOnly).map { it.visible.rows }.flowOn(Dispatchers.Default)
    }.collectAsStateWithLifecycle(null)
    val docs = listing ?: return
    val selected = remember(docs, ids) { docs.filter { it.id in ids } }
    var choosing by rememberSaveable { mutableStateOf(false) }
    var tag by rememberSaveable { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    fun apply(edit: SelectionEdit) {
        if (busy || selected.isEmpty()) return
        busy = true
        session.scope.launch {
            problem = session.triage.editArticles(selected, edit, queue)
            if (problem == null) close() else busy = false
        }
    }
    fun back() {
        choosing = false
        problem = null
    }
    if (choosing) {
        BackHandler(enabled = !busy) { back() }
        SheetForm("${selected.size} selected") {
            if (selected.isEmpty()) Quiet("These articles are no longer in this list.")
            if (selected.any { it.location != Location.ARCHIVE }) {
                TextButton({ apply(SelectionEdit.Archive) }, enabled = !busy) { Text("Archive") }
            }
            if (selected.any { !it.seen }) TextButton({ apply(SelectionEdit.Seen(true)) }, enabled = !busy) { Text("Mark as seen") }
            if (selected.any { it.seen }) TextButton({ apply(SelectionEdit.Seen(false)) }, enabled = !busy) { Text("Mark as unseen") }
            OutlinedTextField(tag, { tag = it; problem = null }, Modifier.fillMaxWidth(), enabled = !busy, singleLine = true, label = { Text("New tag") })
            problem?.let { Problem(it) }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TextButton(::back, enabled = !busy) { Text("Back") }
                Button({ apply(SelectionEdit.AddTag(tagIn(tag))) }, enabled = !busy && tag.isNotBlank() && selected.isNotEmpty()) { Text("Add tag") }
            }
        }
        return
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 12.dp)) {
        SheetTitle("${selected.size} selected")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton({ change(docs.take(MAX_SELECTION).mapTo(mutableSetOf()) { it.id }) }, enabled = docs.isNotEmpty()) {
                Text(if (docs.size > MAX_SELECTION) "Select first $MAX_SELECTION" else "Select all")
            }
            TextButton({ change(emptySet()) }, enabled = selected.isNotEmpty()) { Text("Clear") }
        }
        if (docs.isEmpty()) Quiet("No articles in this list.")
        LazyColumn(Modifier.weight(1f, fill = false)) {
            items(docs, key = { it.id }) { doc ->
                val checked = doc.id in ids
                ArticleChoice(doc, checked, enabled = checked || selected.size < MAX_SELECTION) { keep ->
                    val current = selected.mapTo(mutableSetOf()) { it.id }
                    change(if (keep) current + doc.id else current - doc.id)
                }
            }
        }
        FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            TextButton(close) { Text("Cancel") }
            Button({ choosing = true }, enabled = selected.isNotEmpty()) { Text("Choose action") }
        }
    }
}
