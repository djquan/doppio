package doppio.android.ui

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.content.Intent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.session.Session
import doppio.android.text.ExportFormat
import doppio.android.text.HighlightExport
import doppio.android.text.plural
import java.io.OutputStream
import kotlinx.coroutines.launch

@Composable
internal fun highlightPicker(session: Session, close: () -> Unit = {}): (String, String, (OutputStream) -> Unit) -> Unit {
    val resolver = LocalContext.current.applicationContext.contentResolver
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val export = session.pendingExport
        session.pendingExport = null
        if (result.resultCode == Activity.RESULT_OK) {
            val uri = result.data?.data
            if (export == null || uri?.scheme != ContentResolver.SCHEME_CONTENT) {
                session.messages.say("Export interrupted. Choose Export again.")
            } else {
                session.scope.launch {
                    val saved = resolver.writeDocument(uri, export)
                    session.messages.say(if (saved) "Exported your highlights." else "Could not save the file. Try another location.")
                }
            }
        }
        close()
    }
    return fun(name, mime, write) {
        if (session.pendingExport != null) return
        session.pendingExport = write
        try {
            picker.launch(Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = mime
                putExtra(Intent.EXTRA_TITLE, name)
            })
        } catch (_: SecurityException) {
            session.pendingExport = null
            session.messages.say("Could not open the file picker.")
            close()
        } catch (_: ActivityNotFoundException) {
            session.pendingExport = null
            session.messages.say("No file picker is available.")
            close()
        }
    }
}

@Composable
fun ExportForm(session: Session, selection: Sheet.ExportHighlights, close: () -> Unit) {
    val pick = highlightPicker(session, close)
    val day = startOfToday()
    val collected by key(session, selection, day) {
        remember {
            selection.document?.let(session::articleCollection) ?: session.collection(selection.tag, selection.filter, day)
        }.collectAsStateWithLifecycle(null)
    }
    val status by session.status.collectAsStateWithLifecycle()
    val here = collected
    var links by rememberSaveable(selection) { mutableStateOf(false) }

    fun choose(format: ExportFormat) {
        if (here == null || here.count == 0 || !status.ready) return
        pick(format.fileName, format.mime, HighlightExport(here.groups, format, links)::writeTo)
    }

    SheetForm("Export highlights") {
        if (here == null || !status.ready) {
            Quiet("Waiting for your library.")
            return@SheetForm
        }
        Text(plural(here.count, "highlight") + (selection.tag?.let { " tagged $it" } ?: ""))
        selection.filter.summary.takeIf { it.isNotEmpty() }?.let { Quiet(it) }
        if (selection.document != null && here.count > 0) {
            val title = here.groups.single().document?.title.orEmpty().ifBlank { "Untitled article" }
            Text("From $title")
        }
        Quiet("Includes notes and tags on this device. Keep the file private.")
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(links, role = Role.Checkbox) { links = it }, verticalAlignment = Alignment.CenterVertically) {
            Checkbox(links, null)
            Text("Include original links")
        }
        if (links) Quiet("Some links may give access to private pages.")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button({ choose(ExportFormat.MARKDOWN) }, enabled = here.count > 0) { Text("Markdown") }
            OutlinedButton({ choose(ExportFormat.JSON) }, enabled = here.count > 0) { Text("JSON") }
        }
    }
}
