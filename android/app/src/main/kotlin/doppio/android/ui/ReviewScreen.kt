package doppio.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.Location
import doppio.android.session.ListSpec
import doppio.android.store.dailyReview
import doppio.android.text.DAILY
import doppio.android.text.ago
import doppio.android.text.origin
import doppio.android.text.plural
import doppio.android.text.reviewDate
import doppio.android.text.scheduledFor
import java.time.LocalDate
import java.time.ZoneId
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private fun midnight(days: Long = 0) = LocalDate.now().plusDays(days).atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()

/** When the day began on this device. It moves on in an app that stays open overnight. */
@Composable
fun startOfToday(): Long {
    var start by remember { mutableLongStateOf(midnight()) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                start = midnight()
                delay(midnight(1) - System.currentTimeMillis())
            }
        }
    }
    return start
}

@Composable
fun ReviewScreen(app: AppState) {
    val session = app.session
    val day = startOfToday()
    // A person who asked for more today gets the usual number again tomorrow.
    var askedOn by rememberSaveable { mutableLongStateOf(0) }
    var asked by rememberSaveable { mutableIntStateOf(DAILY) }
    /** One that was looked at already, while the person is back at it. */
    var backAt by rememberSaveable { mutableStateOf<String?>(null) }
    val goal = if (askedOn == day) asked else DAILY
    val found by remember(session, day, goal) { session.db.dailyReview(day, goal) }.collectAsStateWithLifecycle(null)
    val (review, sources) = found ?: return

    val place = review.list.indexOfFirst { it.id == backAt }.takeIf { it in 0 until review.done } ?: review.done
    val current = review.list.getOrNull(place)
    var interval by key(current?.id, day) { rememberSaveable { mutableStateOf<Int?>(null) } }
    val goTo = { i: Int -> if (i >= 0) backAt = if (i < review.done) review.list[i].id else null }
    /** The next one is on screen only a moment after this one was stored. */
    var storing by remember { mutableStateOf<Pair<Long, String>?>(null) }
    val next = next@{
        val id = current?.id ?: return@next
        if (place < review.done) return@next goTo(place + 1)
        if (storing == day to id) return@next
        storing = day to id
        val days = interval
        session.scope.launch { if (!session.triage.changeAndSay { markReviewed(id, days) }) storing = null }
    }
    val open = { if (current != null) app.readHighlight(current.documentId, current.id) }
    val edit = { note: Boolean -> if (current != null) app.sheet = Sheet.EditHighlight(current.id, note) }

    val keys by rememberUpdatedState(ReviewKeys({ next() }, { goTo(place - 1) }, { open() }, { edit(true) }))
    DisposableEffect(Unit) {
        val here = ReviewKeys({ keys.next() }, { keys.back() }, { keys.open() }, { keys.note() })
        app.review = here
        onDispose { if (app.review == here) app.review = null }
    }

    Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom))) {
        Head("Daily review", note = current?.let { "${place + 1} of ${review.list.size}" })
        when {
            current != null -> {
                Steps(review.list.size, review.done, place)
                key(current.id, current.documentId) {
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).widthIn(max = 640.dp)) {
                        Card(current, sources[current.documentId], { open() }) { app.navigator.go(Highlights(it)) }
                        if (place >= review.done) Interval(interval) { interval = it }
                        else current.scheduledFor()?.let { Quiet("Scheduled for ${reviewDate(it)}") }
                    }
                }
                HorizontalDivider()
                val focus = remember { FocusRequester() }
                // Otherwise the first keys of a keyboard would press whatever Android gives the focus to.
                LaunchedEffect(app.navigator.open == null) { if (app.navigator.open == null) focus.requestFocus() }
                Row(Modifier.widthIn(max = 640.dp).fillMaxWidth().padding(start = 6.dp, end = 18.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    GlyphButton(Glyph.BACK, "Previous highlight", { goTo(place - 1) }, enabled = place > 0)
                    GlyphButton(Glyph.NOTE, "Edit highlight", { edit(false) })
                    Spacer(Modifier.weight(1f))
                    Button({ next() }, Modifier.focusRequester(focus)) { Text(if (place == review.list.lastIndex) "Finish" else "Next") }
                }
            }
            review.done > 0 -> Finished(review.done, review.more, review.nextDue) {
                if (review.more > 0) OutlinedButton({ askedOn = day; asked = review.done + DAILY }) { Text("Review ${minOf(DAILY, review.more)} more") }
                TextButton({ goTo(review.done - 1) }) { Text("Go back") }
                TextButton({ app.navigator.go(Highlights()) }) { Text("All highlights") }
            }
            review.nextDue != null -> Empty("You’re caught up. Next scheduled review on ${reviewDate(review.nextDue)}.") {
                TextButton({ app.navigator.go(Highlights()) }) { Text("All highlights") }
            }
            else -> Empty(
                "There is nothing to review yet. Open an article, select a passage, and pick a color. " +
                    "Each day $DAILY of your highlights come up here, the ones you have not seen for the longest first.",
            ) {
                Button({ app.navigator.go(visiting(ListSpec(Location.INBOX))) }) { Text("Go to the inbox") }
            }
        }
    }
}

/** How far the day is, for the eye. The head says it in words. */
@Composable
private fun Steps(count: Int, done: Int, place: Int) = Row(
    Modifier.widthIn(max = 640.dp).fillMaxWidth().padding(horizontal = 18.dp, vertical = 6.dp), Arrangement.spacedBy(5.dp),
) {
    val palette = LocalPalette.current
    for (i in 0 until count) {
        val color = if (i == place) palette.enamel else if (i < done) palette.steel else palette.rule
        Box(Modifier.weight(1f).height(4.dp).background(color, RoundedCornerShape(2.dp)))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Card(highlight: Highlight, document: Document?, onOpen: () -> Unit, onTag: (String) -> Unit) {
    val ink = LocalPalette.current.solidMarks.getValue(highlight.color)
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 18.dp, vertical = 14.dp)
            .drawBehind { drawRoundRect(ink, Offset.Zero, Size(5.dp.toPx(), size.height), CornerRadius(3.dp.toPx())) }
            .padding(start = 20.dp),
        Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.semantics { liveRegion = LiveRegionMode.Polite }, Arrangement.spacedBy(16.dp)) {
            if (highlight.quote.isNotEmpty()) Text(highlight.quote, fontFamily = Literata, fontSize = 22.sp, lineHeight = 33.sp)
            if (highlight.note.isNotEmpty()) Text(highlight.note)
        }
        Column {
            Column(Modifier.fillMaxWidth().clickable(onClickLabel = "Go to it", onClick = onOpen).padding(vertical = 6.dp)) {
                Text(document?.title ?: "Untitled", style = MaterialTheme.typography.titleMedium)
                document?.origin?.takeIf { it.isNotEmpty() }?.let { Quiet(it) }
                Quiet("Highlighted ${ago(highlight.highlightedAt)}")
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (tag in highlight.tags) SuggestionChip({ onTag(tag) }, { Text(tag) })
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Finished(done: Int, more: Int, nextDue: Long?, actions: @Composable () -> Unit) = Column(
    Modifier.verticalScroll(rememberScrollState()).widthIn(max = 480.dp).padding(horizontal = 18.dp, vertical = 20.dp),
    Arrangement.spacedBy(12.dp),
) {
    Text("That was today’s review", Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite }, style = MaterialTheme.typography.titleLarge)
    Quiet("You looked at ${plural(done, "highlight")}. ${if (more > 0) "Others come up tomorrow." else "You have seen everything you kept."}")
    if (nextDue != null) Quiet("Next scheduled review on ${reviewDate(nextDue)}.")
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { actions() }
}

private val intervals = mapOf(null to "Regular rotation", 1 to "Tomorrow", 7 to "In 7 days", 30 to "In 30 days")

@Composable
private fun Interval(days: Int?, choose: (Int?) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Row(Modifier.padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically) {
        Quiet("Show again")
        Box {
            TextButton({ expanded = true }) { Text(intervals.getValue(days)) }
            DropdownMenu(expanded, { expanded = false }) {
                for ((value, label) in intervals) {
                    DropdownMenuItem({ Text(label) }, { expanded = false; choose(value) })
                }
            }
        }
    }
}
