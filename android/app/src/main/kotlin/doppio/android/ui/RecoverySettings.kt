package doppio.android.ui

import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.WireJson
import doppio.android.session.Session
import doppio.android.store.Library
import doppio.android.store.Meta
import doppio.android.sync.RecoveredHighlight
import doppio.android.text.BadRecoveryFile
import doppio.android.text.RecoveryFile
import doppio.android.text.plural
import doppio.android.text.readRecoveryFile
import doppio.android.text.recoveryParts
import java.io.IOException
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun RecoverySettings(session: Session) {
    val copies by remember(session) { session.db.meta().like(Library.RECOVERED + "%") }.collectAsStateWithLifecycle(emptyList())
    val files = LocalContext.current.contentResolver
    val pick = highlightPicker(session)
    val scope = rememberCoroutineScope()
    var clearing by remember(session) { mutableStateOf<List<String>?>(null) }
    var pickingFor by rememberSaveable { mutableStateOf<String?>(null) }
    var preview by remember(session) { mutableStateOf<RecoveryFile?>(null) }
    var busy by remember(session) { mutableStateOf(false) }
    var problem by remember(session) { mutableStateOf<String?>(null) }
    var result by remember(session) { mutableStateOf<String?>(null) }

    fun read(uri: Uri) = scope.launch {
        busy = true
        problem = null
        result = null
        try {
            preview = withContext(Dispatchers.IO) {
                if (uri.scheme != ContentResolver.SCHEME_CONTENT) throw IOException()
                files.openInputStream(uri)?.use { it.readRecoveryFile() } ?: throw IOException()
            }
        } catch (bad: BadRecoveryFile) {
            problem = bad.message
        } catch (_: IOException) {
            problem = "That file could not be read."
        } catch (_: SecurityException) {
            problem = "Doppio could not open that file. Choose another location."
        } catch (_: IllegalArgumentException) {
            problem = "That file could not be read."
        } finally {
            busy = false
        }
    }

    val open = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val owner = pickingFor
        pickingFor = null
        if (uri != null && owner == session.account.user.id) read(uri)
    }
    val file = preview
    val keys = clearing
    when {
        file != null -> {
            val chosen = file.copies
            Text("${plural(chosen.size, "highlight")} for ${session.account.user.username} on this device. Duplicates will be skipped. Nothing goes to the server until you restore a passage to an article.")
            if (file.fromExtension) Quiet("Pending deletions are skipped. Chrome may still send your changes. Check the article before restoring a copy.")
            for (copy in chosen.take(3)) {
                Text(copy.title.ifBlank { "Untitled" }, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(copy.quote.ifBlank { copy.note }, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            if (chosen.size > 3) Quiet("And ${chosen.size - 3} more.")
            Button({
                busy = true
                scope.launch {
                    var added = 0
                    problem = session.triage.change { added = keepRecovered(chosen) }
                    if (problem == null) {
                        preview = null
                        result = if (added == 0) "These copies are already on this device." else "Added ${plural(added, "local copy", "local copies")}."
                    }
                    busy = false
                }
            }, enabled = !busy) { Text("Keep on this device") }
            TextButton({ preview = null; problem = null }, enabled = !busy) { Text("Cancel import") }
        }
        keys != null -> {
            Problem("Delete ${plural(keys.size, "local copy", "local copies")}? This cannot be undone.")
            OutlinedButton({
                session.scope.launch { session.triage.changeAndSay { clearRecovered(keys) } }
                clearing = null
            }) { Text("Delete local copies") }
            TextButton({ clearing = null }) { Text("Keep highlights") }
        }
        else -> {
            if (copies.isEmpty()) {
                Quiet("Import recovered highlights or pending changes downloaded from the Chrome extension as JSON.")
            } else {
                DownloadCopies(copies, pick) { problem = it }
                TextButton({
                    problem = null
                    result = null
                    clearing = copies.map { it.name }
                }, enabled = !busy) { Text("Clear recovered highlights") }
            }
            OutlinedButton({
                pickingFor = session.account.user.id
                try {
                    open.launch(arrayOf("application/json", "text/plain", "application/octet-stream"))
                } catch (_: ActivityNotFoundException) {
                    pickingFor = null
                    problem = "Could not open the file picker."
                } catch (_: SecurityException) {
                    pickingFor = null
                    problem = "Could not open the file picker."
                }
            }, enabled = !busy) { Text(if (busy) "Checking file…" else "Import recovered highlights") }
        }
    }
    problem?.let { Problem(it) }
    result?.let { Text(it) }
}

@Composable
private fun DownloadCopies(copies: List<Meta>, pick: (String, String, (OutputStream) -> Unit) -> Unit, problem: (String?) -> Unit) {
    val scope = rememberCoroutineScope()
    var preparing by remember { mutableStateOf(false) }
    var parts by remember(copies) { mutableStateOf(emptyList<ByteArray>()) }
    fun save(name: String, data: ByteArray) = pick("$name.json", "application/json") { output -> output.write(data) }
    Quiet("You have ${plural(copies.size, "local copy", "local copies")} on this device. Open an article and choose More actions > Recovered highlights to restore a passage. If the file is missing, upload it again on the web first.")
    Quiet("Signing out deletes these copies. Check that restored highlights have synced before clearing them. Keep the JSON file private.")
    val name = "doppio-recovered-highlights"
    if (parts.isNotEmpty()) {
        Quiet("Save every part. You can import each file separately.")
        for ((index, part) in parts.withIndex()) {
            OutlinedButton({ save("$name-part-${index + 1}-of-${parts.size}", part) }) {
                Text("Download part ${index + 1} of ${parts.size}")
            }
        }
        TextButton({ parts = emptyList() }) { Text("Close downloads") }
        return
    }
    OutlinedButton({
        preparing = true
        problem(null)
        scope.launch {
            try {
                val files = withContext(Dispatchers.Default) {
                    recoveryParts(copies.asSequence().map { WireJson.decodeFromString<RecoveredHighlight>(it.value) })
                }
                if (files.size == 1) save(name, files.single()) else parts = files
            } catch (_: IllegalArgumentException) {
                problem("Could not prepare the download. Your copies are still on this device.")
            } finally {
                preparing = false
            }
        }
    }, enabled = !preparing) { Text(if (preparing) "Preparing download…" else "Download recovered highlights") }
}
