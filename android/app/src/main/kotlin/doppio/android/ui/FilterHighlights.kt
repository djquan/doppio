package doppio.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.unit.dp
import doppio.android.api.Ink
import doppio.android.text.DateWindow
import doppio.android.text.HighlightFilter

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun <T> FilterChoices(label: String, items: List<T>, current: T?, name: (T) -> String, choose: (T?) -> Unit) {
    Quiet(label)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (item in items) {
            val selected = current == item
            FilterChip(selected, { choose(if (selected) null else item) }, { Text(name(item)) })
        }
    }
}

@Composable
internal fun FilterHighlights(place: Highlights, apply: (HighlightFilter) -> Unit) {
    var words by rememberSaveable(place) { mutableStateOf(place.filter.words) }
    var publication by rememberSaveable(place) { mutableStateOf(place.filter.publication) }
    var color by rememberSaveable(place) { mutableStateOf(place.filter.color) }
    var date by rememberSaveable(place) { mutableStateOf(place.filter.date) }
    SheetForm("Filter highlights") {
        place.tag?.let { Quiet("Tagged $it") }
        OutlinedTextField(words, { words = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text("Words in passage, note or tags") })
        OutlinedTextField(publication, { publication = it }, Modifier.fillMaxWidth(), singleLine = true, label = { Text("Publication or author") })
        FilterChoices("Color", Ink.entries, color, { it.name.lowercase().replaceFirstChar(Char::uppercase) }) { color = it }
        FilterChoices("Highlighted", DateWindow.entries, date, { it.label }) { date = it }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            TextButton({
                words = ""
                publication = ""
                color = null
                date = null
            }) { Text("Reset") }
            Button({ apply(HighlightFilter(words.trim(), publication.trim(), color, date)) }) { Text("Apply filters") }
        }
    }
}
