package doppio.android.ui

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.Document
import doppio.android.api.WireJson
import doppio.android.session.Session
import doppio.android.store.Library
import doppio.android.sync.RecoveredHighlight
import doppio.android.text.terms
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private typealias RecoveryRows = List<Pair<String, RecoveredHighlight>>

@Composable
private fun matching(rows: RecoveryRows, query: String): RecoveryRows? {
    if (query.isBlank()) return rows
    var found by remember(rows, query) { mutableStateOf<RecoveryRows?>(null) }
    LaunchedEffect(rows, query) {
        found = withContext(Dispatchers.Default) {
            val words = terms(query)
            rows.filter { (_, copy) ->
                ensureActive()
                words.all { word ->
                    copy.title.contains(word, ignoreCase = true) || copy.quote.contains(word, ignoreCase = true) ||
                        copy.note.contains(word, ignoreCase = true) || copy.tags.any { it.contains(word, ignoreCase = true) }
                }
            }
        }
    }
    return found
}

@Composable
internal fun RecoverySheet(session: Session, doc: Document, onClose: () -> Unit) {
    val copies by remember(session, doc.title) {
        session.db.meta().like(Library.RECOVERED + "%").map { rows ->
            rows.map { it.name to WireJson.decodeFromString<RecoveredHighlight>(it.value) }
                .sortedByDescending { it.second.title == doc.title }
        }.flowOn(Dispatchers.Default)
    }.collectAsStateWithLifecycle(null)
    val marks by remember(session, doc.id) { session.db.highlights().of(doc.id) }.collectAsStateWithLifecycle(null)
    val scope = rememberCoroutineScope()
    var limit by remember { mutableIntStateOf(10) }
    var query by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    SheetForm("Recovered highlights") {
        Text("Restore to ${doc.title.ifBlank { "Untitled article" }}.", fontWeight = FontWeight.SemiBold)
        Quiet("If Doppio can’t place the quote, it stays in this article’s highlights. Local copies stay in Settings > Account until you clear them or sign out.")
        TextButton(onClose) { Text("Close") }
        problem?.let { Problem(it) }
        val rows = copies ?: return@SheetForm
        val current = marks ?: return@SheetForm
        if (rows.size > 10 || query.isNotEmpty()) {
            OutlinedTextField(
                query, { query = it; limit = 10 }, Modifier.fillMaxWidth(), singleLine = true,
                label = { Text("Filter recovered highlights") },
                placeholder = { Text("Title, quote, note or tag") },
                trailingIcon = if (query.isEmpty()) null else { { GlyphButton(Glyph.CLOSE, "Clear", { query = ""; limit = 10 }) } },
            )
        }
        val matches = matching(rows, query) ?: return@SheetForm
        if (matches.isEmpty()) Quiet(if (rows.isEmpty()) "No recovered highlights on this device." else "No matching highlights.")
        for ((key, copy) in matches.take(limit)) {
            HorizontalDivider()
            Text(copy.title.ifBlank { "Untitled article" }, fontWeight = FontWeight.SemiBold)
            Text(copy.quote)
            if (copy.note.isNotEmpty()) Text(copy.note)
            if (copy.tags.isNotEmpty()) Quiet(copy.tags.joinToString(" · "))
            when {
                current.any(copy::matches) -> Quiet("Already in this article")
                copy.quote.isBlank() -> Quiet("This copy has no quote. Download the note in Settings > Account.")
                else -> OutlinedButton({
                    busy = true
                    scope.launch {
                        problem = session.triage.change { restoreRecovered(doc.id, key) }
                        busy = false
                    }
                }, enabled = !busy) { Text("Restore to this article") }
            }
        }
        if (matches.size > limit) TextButton({ limit += 10 }) { Text("Show more highlights") }
    }
}
