package doppio.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import doppio.android.api.DocumentKind
import doppio.android.session.Queue
import doppio.android.text.ArticleFilter
import doppio.android.text.DateWindow
import doppio.android.text.ReadingLength
import doppio.android.text.label

@Composable
internal fun FilterArticles(queue: Queue, close: () -> Unit) {
    val current = queue.state.value
    var words by rememberSaveable { mutableStateOf(current.filter.words) }
    var publication by rememberSaveable { mutableStateOf(current.filter.publication) }
    var kind by rememberSaveable { mutableStateOf(current.filter.kind) }
    var length by rememberSaveable { mutableStateOf(current.filter.length) }
    var date by rememberSaveable { mutableStateOf(current.filter.date) }
    var unfinished by rememberSaveable { mutableStateOf(current.filter.unfinished) }
    var downloaded by rememberSaveable { mutableStateOf(current.downloadedOnly) }
    fun apply() {
        queue.filter(ArticleFilter(words.trim(), publication.trim(), kind, length, date, unfinished), downloaded)
        close()
    }
    val options = KeyboardOptions(imeAction = ImeAction.Search)
    val actions = KeyboardActions(onSearch = { apply() })
    SheetForm("Filter articles") {
        OutlinedTextField(
            words, { words = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text("Words in title, author, excerpt or tags") },
            keyboardOptions = options, keyboardActions = actions,
        )
        OutlinedTextField(
            publication, { publication = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text("Publication") },
            keyboardOptions = options, keyboardActions = actions,
        )
        FilterChoices("Type", DocumentKind.entries, kind, { it.label }) { kind = it }
        FilterChoices("Reading time", ReadingLength.entries, length, { it.label }) { length = it }
        FilterChoices("Published or added", DateWindow.entries, date, { it.label }) { date = it }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(unfinished, { unfinished = !unfinished }, { Text("In progress") })
            FilterChip(downloaded, { downloaded = !downloaded }, { Text("Downloaded text only") })
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            TextButton({
                words = ""
                publication = ""
                kind = null
                length = null
                date = null
                unfinished = false
                downloaded = false
            }) { Text("Reset") }
            Button(::apply) { Text("Apply filters") }
        }
    }
}
