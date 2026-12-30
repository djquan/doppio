package doppio.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.session.Session
import doppio.android.session.rowsOf
import doppio.android.text.site
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

@Composable
internal fun ArticleChoice(doc: Document, checked: Boolean, enabled: Boolean, change: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp)
            .toggleable(checked, enabled = enabled, role = Role.Checkbox, onValueChange = change).padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked, null, Modifier.padding(end = 14.dp))
        Column {
            Text(doc.title.ifBlank { "Untitled article" }, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (doc.site.isNotEmpty()) Quiet(doc.site)
        }
    }
}

@Composable
internal fun OfflinePins(session: Session, sheet: Sheet.OfflinePins, change: (Map<String, Boolean>) -> Unit, close: () -> Unit) {
    val (place, changes) = sheet
    val queue = remember(session, place) { session.queues.at(place.visit, place.list) }
    val state by queue.state.collectAsStateWithLifecycle()
    val choices by remember(queue) {
        session.rowsOf(queue).map { rows ->
            rows.rows.filter { it.contentState != ContentState.NONE }
        }.flowOn(Dispatchers.Default)
    }.collectAsStateWithLifecycle(null)
    val saved by remember(session) {
        session.db.pins().watchIds().map { it.toSet() }.flowOn(Dispatchers.Default)
    }.collectAsStateWithLifecycle(null)
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val pins = saved
    val docs = choices
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SheetTitle("Offline pins")
        if (pins == null || docs == null) return@Column
        if (docs.isEmpty()) {
            Quiet("No articles with text to pin.")
            TextButton(close) { Text("Close") }
            return@Column
        }
        LazyColumn(Modifier.weight(1f, fill = false)) {
            item { Quiet("Check download progress in Settings > Reading.", Modifier.padding(bottom = 8.dp)) }
            if (!state.downloadedOnly) item {
                TextButton({
                    queue.filterDownloads(true)
                    close()
                }, enabled = !busy && changes.isEmpty()) { Text("Show downloaded text only") }
            }
            items(docs, key = { it.id }) { doc ->
                val checked = changes[doc.id] ?: (doc.id in pins)
                ArticleChoice(doc, checked, enabled = !busy) { keep ->
                    change(if (keep == (doc.id in pins)) changes - doc.id else changes + (doc.id to keep))
                }
            }
        }
        problem?.let { Problem(it) }
        val first = docs.take(50)
        FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            TextButton({
                change(changes.toMutableMap().apply {
                    for (doc in first) {
                        if (doc.id in pins) remove(doc.id) else put(doc.id, true)
                    }
                })
            }, enabled = !busy && first.any { !(changes[it.id] ?: (it.id in pins)) }) { Text(if (docs.size > first.size) "Pin first 50" else "Pin all") }
            TextButton(close, enabled = !busy) { Text("Cancel") }
            Button({
                busy = true
                scope.launch {
                    problem = session.triage.change { editPins(changes) }
                    if (problem == null) {
                        session.messages.say("Offline pins updated.")
                        close()
                    } else busy = false
                }
            }, enabled = !busy && changes.isNotEmpty()) { Text("Save pins") }
        }
    }
}
