package doppio.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.add
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonColors
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
/** An icon that says its name when it is held or pointed at. */
@Composable
fun GlyphButton(
    glyph: Glyph,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    size: Dp = 22.dp,
    colors: IconButtonColors = IconButtonDefaults.iconButtonColors(contentColor = LocalPalette.current.steel),
) {
    TooltipBox(
        TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(label) } },
        state = rememberTooltipState(),
    ) {
        IconButton(onClick, modifier.size(48.dp), enabled, colors = colors) { Glyph(glyph, label = label, size = size) }
    }
}

/** The head of a screen. The title gives way to the buttons, and its note goes under it. */
@Composable
fun Head(title: String, modifier: Modifier = Modifier, note: String? = null, actions: @Composable RowScope.() -> Unit = {}) {
    Row(
        modifier.fillMaxWidth().padding(start = 18.dp, end = 6.dp, top = 10.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(vertical = 4.dp)) {
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall, maxLines = 2)
            if (!note.isNullOrEmpty()) Text(note, color = LocalPalette.current.steel, style = MaterialTheme.typography.bodySmall)
        }
        actions()
    }
}

/** What to show where nothing is. */
@Composable
fun Empty(text: String, actions: @Composable RowScope.() -> Unit = {}) {
    Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), Alignment.TopCenter) {
        Column(
            Modifier.widthIn(max = 420.dp).padding(horizontal = 28.dp, vertical = 72.dp),
            Arrangement.spacedBy(20.dp),
            Alignment.CenterHorizontally,
        ) {
            Text(text, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = LocalPalette.current.steel, textAlign = TextAlign.Center)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), content = actions)
        }
    }
}

/** What went wrong, next to where it did. */
@Composable
fun Problem(text: String, modifier: Modifier = Modifier) =
    Text(text, modifier.semantics { liveRegion = LiveRegionMode.Assertive }, MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)

/** For names, codes and addresses, which no dictionary knows. */
fun exactText(type: KeyboardType = KeyboardType.Text) =
    KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = type)

@Composable
fun Form(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) =
    Column(modifier.widthIn(max = 400.dp).fillMaxWidth(), Arrangement.spacedBy(14.dp), content = content)

@Composable
fun Modifier.safeTop() = windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top))

/** Runs one thing at a time. A second tap while the first still works does nothing. */
class Once(private val scope: CoroutineScope) {
    @Volatile private var busy = false

    operator fun invoke(work: suspend () -> Unit) {
        if (busy) return
        busy = true
        scope.launch { try { work() } finally { busy = false } }
    }
}

@Composable
fun rememberOnce(scope: CoroutineScope = rememberCoroutineScope()): Once = remember(scope) { Once(scope) }

/** At the end of what scrolls under the navigation bar of Android. */
@Composable
fun BottomRoom() = Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.safeDrawing.add(WindowInsets(bottom = 24.dp))))
