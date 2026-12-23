package doppio.android.ui

import android.content.ClipData
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.session.Action
import doppio.android.session.Message
import doppio.android.session.Session
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What the app has to say, above everything else. */
@Composable
fun MessageBar(session: Session, modifier: Modifier = Modifier) {
    val shown by session.messages.shown.collectAsStateWithLifecycle()
    Column(modifier.padding(12.dp).widthIn(max = 480.dp), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        for (message in shown) key(message.id) { MessageCard(session, message) }
    }
}

@Composable
private fun MessageCard(session: Session, message: Message) {
    val clipboard = LocalClipboard.current
    val patience = LocalAccessibilityManager.current
    LaunchedEffect(message.id) {
        val time = message.showMs.toLong()
        delay(patience?.calculateRecommendedTimeoutMillis(time, containsIcons = false, containsText = true, containsControls = message.action != null) ?: time)
        session.messages.dismiss(message.id)
    }
    val colors = MaterialTheme.colorScheme
    Surface(
        Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
        MaterialTheme.shapes.medium, colors.inverseSurface, colors.inverseOnSurface, shadowElevation = 6.dp,
    ) {
        Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(message.text, Modifier.weight(1f).padding(vertical = 12.dp), style = MaterialTheme.typography.bodyMedium)
            message.action?.let { action ->
                TextButton(
                    {
                        session.scope.launch {
                            when (action) {
                                is Action.Run -> action.run()
                                is Action.CopyNote -> {
                                    clipboard.setClipEntry(ClipData.newPlainText("Note", action.note).toClipEntry())
                                    action.copied()
                                }
                            }
                            session.messages.dismiss(message.id)
                        }
                    },
                    colors = ButtonDefaults.textButtonColors(contentColor = colors.inversePrimary),
                ) { Text(action.label) }
            }
            GlyphButton(
                Glyph.CLOSE, "Dismiss", { session.messages.dismiss(message.id) }, size = 18.dp,
                colors = IconButtonDefaults.iconButtonColors(contentColor = colors.inverseOnSurface),
            )
        }
    }
}
