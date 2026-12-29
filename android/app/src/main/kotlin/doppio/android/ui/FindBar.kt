package doppio.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.maxLengthReject
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

@Composable
fun FindBar(page: Page, matches: PageEvent.Matches, height: Dp, close: () -> Unit) {
    val palette = LocalPalette.current
    val focus = remember { FocusRequester() }
    val input = remember(page) { TextFieldState() }
    val text = input.text.toString()
    val canStep = matches.total > 0 && text.isNotBlank()
    fun step(by: Int) {
        if (canStep) page.find(text, by)
    }
    BackHandler(onBack = close)
    LaunchedEffect(page) {
        focus.requestFocus()
        snapshotFlow { input.text.toString() }.collect { page.find(it) }
    }
    Row(
        Modifier.fillMaxWidth().background(palette.ground).height(height).padding(start = 16.dp, end = 4.dp)
            .onPreviewKeyEvent {
                if (it.key != Key.Escape) return@onPreviewKeyEvent false
                if (it.type == KeyEventType.KeyDown) close()
                true
            },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            BasicTextField(
                input,
                Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = "Find in article" }
                    .onPreviewKeyEvent {
                        if (it.key != Key.Enter) return@onPreviewKeyEvent false
                        if (it.type == KeyEventType.KeyDown) step(if (it.isShiftPressed) -1 else 1)
                        true
                    },
                inputTransformation = InputTransformation.maxLengthReject(256),
                lineLimits = TextFieldLineLimits.SingleLine,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = palette.ink),
                cursorBrush = SolidColor(palette.ink),
                keyboardOptions = exactText().copy(imeAction = ImeAction.Search),
                onKeyboardAction = { step(1) },
                decorator = { field ->
                    Box {
                        if (text.isEmpty()) Text("Find in article", color = palette.steel, maxLines = 1)
                        field()
                    }
                },
            )
            if (text.isNotBlank()) Text(
                if (canStep) "${matches.position} of ${matches.total}" else "No matches",
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                palette.steel, style = MaterialTheme.typography.labelSmall, maxLines = 1,
            )
        }
        GlyphButton(Glyph.UP, "Previous match", { step(-1) }, enabled = canStep)
        GlyphButton(Glyph.DOWN, "Next match", { step(1) }, enabled = canStep)
        GlyphButton(Glyph.CLOSE, "Close find", close)
    }
}
