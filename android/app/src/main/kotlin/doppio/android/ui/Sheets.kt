package doppio.android.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.InputChip
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.DoppioApp
import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.Location
import doppio.android.api.WireJson
import doppio.android.session.Action
import doppio.android.session.LineLength
import doppio.android.session.ListSpec
import doppio.android.session.Session
import doppio.android.session.SignOutWarning
import doppio.android.session.TextSize
import doppio.android.session.Theme
import doppio.android.store.Library
import doppio.android.store.currentId
import doppio.android.sync.TagChange
import doppio.android.text.HighlightFilter
import doppio.android.text.Limit
import doppio.android.text.PageAddress
import doppio.android.text.address
import doppio.android.text.byPlace
import doppio.android.text.foldersOf
import doppio.android.text.fromKindle
import doppio.android.text.isNewsletter
import doppio.android.text.name
import doppio.android.text.pageAddress
import doppio.android.text.plural
import doppio.android.text.tooLong
import java.util.Locale
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

/** What is open on top of a screen. */
@Serializable
sealed interface Sheet {
    @Serializable data class Save(val url: String = "", val title: String? = null, val shared: Boolean = false, val draft: String? = null) : Sheet
    @Serializable data object More : Sheet
    @Serializable data object PickFeed : Sheet
    @Serializable data class OfflinePins(val place: Articles, val changes: Map<String, Boolean> = emptyMap()) : Sheet
    @Serializable data class SelectArticles(val place: Articles, val ids: Set<String>) : Sheet
    @Serializable data class EditFeed(val id: String, val title: String? = null, val folder: String? = null) : Sheet
    @Serializable data class EditHighlight(val id: String, val note: Boolean = false) : Sheet
    @Serializable data class DocumentActions(val id: String, val pages: Boolean = false) : Sheet
    @Serializable data class DeleteDocument(val id: String) : Sheet
    @Serializable data class DocumentTags(val id: String) : Sheet
    @Serializable data class Marks(val document: String, val unplaced: Set<String>) : Sheet
    @Serializable data class FilterArticles(val place: Articles) : Sheet
    @Serializable data class FilterHighlights(val place: Highlights) : Sheet
    @Serializable data class RelatedHighlights(val id: String) : Sheet
    @Serializable data class ExportHighlights(
        val tag: String? = null,
        val document: String? = null,
        val filter: HighlightFilter = HighlightFilter(),
    ) : Sheet
    @Serializable data object Appearance : Sheet
    @Serializable data object SignOut : Sheet
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheets(app: AppState) {
    val open = app.sheet ?: return
    val state = if (open is Sheet.PickFeed || open is Sheet.Marks) {
        rememberBottomSheetState(initialValue = SheetValue.Hidden)
    } else {
        rememberBottomSheetState(initialValue = SheetValue.Hidden, enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
    }
    val scope = rememberCoroutineScope()
    val close: () -> Unit = {
        scope.launch { state.hide() }.invokeOnCompletion { if (app.sheet == open) app.sheet = null }
    }
    ModalBottomSheet({ app.sheet = null }, sheetState = state, containerColor = MaterialTheme.colorScheme.surfaceContainerLow, contentColor = MaterialTheme.colorScheme.onSurface) {
        when (open) {
            is Sheet.Save -> key(open.url, open.title, open.shared) { SaveForm(app, open, close) }
            Sheet.More -> SheetColumn { for (to in MORE) Option(to.glyph, to.label, chosen = to.isHere(app.navigator.main)) { close(); app.choose(to) } }
            Sheet.PickFeed -> FeedPicker(app, close)
            is Sheet.OfflinePins -> OfflinePins(app.session, open, { app.sheet = open.copy(changes = it) }, close)
            is Sheet.SelectArticles -> SelectArticles(app.session, open, { app.sheet = open.copy(ids = it) }, close)
            is Sheet.EditFeed -> FeedForm(app, open, close)
            is Sheet.EditHighlight -> HighlightEditor(app, open, close)
            is Sheet.DocumentActions -> DocumentActions(app, open, close)
            is Sheet.DeleteDocument -> DeleteForm(app, open.id, close)
            is Sheet.DocumentTags -> DocumentTags(app, open.id)
            is Sheet.Marks -> Marks(app, open.document, open.unplaced, onGo = close)
            is Sheet.ExportHighlights -> ExportForm(app.session, open, close)
            is Sheet.RelatedHighlights -> RelatedHighlights(app, open.id)
            is Sheet.FilterArticles -> FilterArticles(app.session.queues.at(open.place.visit, open.place.list), close)
            is Sheet.FilterHighlights -> FilterHighlights(open.place) {
                app.navigator.swap(open.place.copy(filter = it))
                close()
            }
            Sheet.Appearance -> Appearance(app)
            Sheet.SignOut -> SignOutForm(app, close)
        }
    }
}

@Composable
fun SheetColumn(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) =
    Column(modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(bottom = 16.dp), content = content)

@Composable
internal fun SheetForm(title: String, content: @Composable ColumnScope.() -> Unit) =
    SheetColumn {
        Column(Modifier.padding(horizontal = 20.dp), Arrangement.spacedBy(12.dp)) {
            SheetTitle(title)
            content()
        }
    }

@Composable
fun SheetTitle(text: String) = Text(text, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SaveForm(app: AppState, sheet: Sheet.Save, onClose: () -> Unit) {
    val url = sheet.draft ?: sheet.url
    var problem by remember { mutableStateOf("There was no web address in what you shared.".takeIf { sheet.shared && url.isEmpty() }) }
    val title = sheet.title.takeIf { url == sheet.url }
    val session = app.session
    val once = rememberOnce(session.scope)

    fun save(to: Location) {
        when (val address = pageAddress(url)) {
            is PageAddress.Bad -> problem = address.problem
            is PageAddress.Good -> once {
                var id = ""
                problem = session.triage.change { id = saveUrl(address.url, title, to) }
                if (problem != null) return@once
                app.shownList()?.takeIf { it.spec.location == to }?.add(listOf(id))
                onClose()
                session.messages.say(
                    if (to == Location.LATER) "Saved for later." else "Saved to your inbox.",
                    Action.Run("Go there") { app.navigator.go(visiting(ListSpec(to))) },
                )
            }
        }
    }
    SheetForm("Save a link") {
        if (title != null) Text(title)
        OutlinedTextField(
            url, { app.sheet = sheet.copy(draft = it); problem = null }, Modifier.fillMaxWidth(), label = { Text("Web address") }, placeholder = { Text("https://") }, singleLine = true,
            keyboardOptions = exactText(KeyboardType.Uri).copy(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { save(Location.INBOX) }),
        )
        problem?.let { Problem(it) }
        Quiet("The page is fetched and cleaned up in the background. It shows up in your list straight away.")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button({ save(Location.INBOX) }) { Text("Save to inbox") }
            OutlinedButton({ save(Location.LATER) }) { Text("Save for later") }
        }
    }
}

@Composable
fun Quiet(text: String, modifier: Modifier = Modifier) =
    Text(text, modifier, LocalPalette.current.steel, style = MaterialTheme.typography.bodyMedium)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FeedForm(app: AppState, edit: Sheet.EditFeed, onClose: () -> Unit) {
    val id = edit.id
    val feeds by app.session.feeds.collectAsStateWithLifecycle()
    val feed = feeds?.find { it.id == id } ?: return
    val known = feed.name
    val folder = edit.folder ?: feed.folder.orEmpty()
    var problem by remember { mutableStateOf<String?>(null) }
    fun setFolder(value: String) {
        app.sheet = edit.copy(folder = value.takeUnless { it == feed.folder.orEmpty() })
        problem = null
    }
    var sure by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    SheetForm("Edit $known") {
        OutlinedTextField(edit.title ?: known, { value ->
            app.sheet = edit.copy(title = value.takeUnless { it == known })
            problem = null
        }, Modifier.fillMaxWidth(), label = { Text("Name") }, singleLine = true)
        OutlinedTextField(folder, ::setFolder, Modifier.fillMaxWidth(), label = { Text("Folder") }, placeholder = { Text("None") }, singleLine = true)
        val folders = foldersOf(feeds.orEmpty()).filter { it != folder.trim() }
        if (folders.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (name in folders) AssistChip({ setFolder(name) }, { Text(name) })
        }
        problem?.let { Problem(it) }
        Quiet(feed.address)
        Button({
            val named = edit.title?.trim()?.takeIf { it.isNotEmpty() && it != known }
            val into = edit.folder?.trim()?.takeIf { it != feed.folder.orEmpty() }
            scope.launch {
                if (named != null || into != null) problem = app.session.triage.change { editSubscription(id, named, into) }
                if (problem == null) onClose()
            }
        }) { Text("Save") }
        HorizontalDivider()
        if (sure) {
            Quiet(
                (if (feed.isNewsletter) "Doppio leaves out the mails of this sender from now on. You still receive them in your mailbox. " else "New articles stop. ") +
                    "What you moved, tagged or highlighted stays.",
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                val done = if (feed.isNewsletter) "Doppio no longer shows $known. You can bring it back in the web app, under Settings, Newsletters." else "Unfollowed $known."
                Button({
                    scope.launch {
                        if (!app.session.triage.changeAndSay(done) { unfollow(id) }) return@launch
                        onClose()
                        if ((app.navigator.main as? Articles)?.list?.subscription == id) app.navigator.go(visiting(FEED))
                    }
                }) { Text(if (feed.isNewsletter) "Stop showing $known" else "Unfollow $known") }
                TextButton({ sure = false }) { Text(if (feed.isNewsletter) "Keep showing" else "Keep following") }
            }
        } else {
            TextButton({ sure = true }) { Text(if (feed.isNewsletter) "Stop showing" else "Unfollow") }
        }
    }
}

@Composable
private fun DocumentTags(app: AppState, id: String) {
    val session = app.session
    val doc by remember(id) { session.db.documents().watch(id) }.collectAsStateWithLifecycle(null)
    val lists by remember { session.db.documents().tagLists() }.collectAsStateWithLifecycle(emptyList())
    val here = doc ?: return
    SheetForm(if (here.fromKindle) "Book tags" else "Article tags") {
        TagEditor(session, here.tags, tagsIn(lists)) { tags -> session.triage.change { setDocumentTags(id, TagChange(here.tags, tags)) } }
    }
}

/** Each tag once, in order, from the stored lists of them. */
fun tagsIn(lists: List<String>): List<String> =
    lists.flatMap { WireJson.decodeFromString<List<String>>(it) }.distinct().sorted()

private val SPACES = Regex("""\s+""")
internal fun tagIn(text: String) = text.trim().lowercase(Locale.ROOT).replace(SPACES, "-")

/** Each change is stored at once. `onChange` returns why it was not, in words for the person. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun TagEditor(session: Session, tags: List<String>, suggestions: List<String>, onChange: suspend (List<String>) -> String?) {
    var typed by rememberSaveable { mutableStateOf("") }
    var failed by remember { mutableStateOf<String?>(null) }
    fun store(next: List<String>) = session.scope.launch { failed = onChange(next) }
    fun add(text: String) {
        val tag = tagIn(text)
        if (tooLong(Limit.TAG, tag) != null) return
        if (tag.isNotEmpty() && tag !in tags) store(tags + tag)
        typed = ""
    }
    // Closing the sheet keeps a tag that was typed and not added yet.
    val rest by rememberUpdatedState {
        val tag = tagIn(typed)
        if (tag.isNotEmpty() && tag !in tags) session.scope.launch { onChange(tags + tag)?.let { session.messages.say(it) } }
    }
    DisposableEffect(Unit) { onDispose { rest() } }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (tags.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (tag in tags) InputChip(
                true, { store(tags - tag) }, { Text(tag) }, Modifier.semantics { contentDescription = "Remove tag $tag" },
                trailingIcon = { Glyph(Glyph.CLOSE, size = 14.dp) },
            )
        }
        OutlinedTextField(
            typed, { text -> failed = null; if (text.endsWith(',')) add(text.dropLast(1)) else typed = text }, Modifier.fillMaxWidth(),
            label = { Text("Add a tag") }, singleLine = true, keyboardOptions = exactText().copy(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { add(typed) }),
            trailingIcon = if (typed.isBlank()) null else { { GlyphButton(Glyph.PLUS, "Add this tag", { add(typed) }) } },
        )
        (tooLong(Limit.TAG, tagIn(typed)) ?: failed)?.let { Problem(it) }
        val near = suggestions.filter { it !in tags && it.contains(tagIn(typed)) }.take(12)
        if (near.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (tag in near) AssistChip({ add(tag) }, { Text(tag) })
        }
    }
}

/** The highlights of the open article. */
@Composable
fun Marks(app: AppState, document: String, unplaced: Set<String>, modifier: Modifier = Modifier, onGo: () -> Unit = {}) {
    val highlights by remember(document) { app.session.db.highlights().of(document) }.collectAsStateWithLifecycle(emptyList())
    val palette = LocalPalette.current
    LazyColumn(modifier.fillMaxWidth()) {
        item { Box(Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) { SheetTitle("Highlights") } }
        if (highlights.isEmpty()) item {
            Quiet("Select text in the article to highlight it. Your highlights collect here.", Modifier.padding(20.dp))
        }
        items(highlights.sortedWith(byPlace), key = { it.id }) { highlight ->
            val lost = highlight.id in unplaced
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(onClickLabel = if (lost) "Edit" else "Go to it") {
                        if (lost) app.sheet = Sheet.EditHighlight(highlight.id) else { onGo(); app.jump = highlight.id }
                    }
                    .drawBehind { drawRect(palette.solidMarks.getValue(highlight.color), size = Size(4.dp.toPx(), size.height)) }
                    .padding(start = 20.dp, top = 10.dp, bottom = 10.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(highlight.quote, fontFamily = Literata, maxLines = 4, overflow = TextOverflow.Ellipsis)
                    if (highlight.note.isNotEmpty()) Quiet(highlight.note)
                    if (lost) Quiet("Not found in the text")
                }
                GlyphButton(Glyph.NOTE, "Edit highlight", { app.sheet = Sheet.EditHighlight(highlight.id) }, size = 20.dp)
            }
            HorizontalDivider(color = palette.rule)
        }
        item { BottomRoom() }
    }
}

@Composable
private fun Appearance(app: AppState) {
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    SheetForm("Appearance") {
        Text("Text size")
        Choices(TextSize.entries, reading.size, { it.label }) { size -> app.prefs.change { it.copy(size = size) } }
        if (app.layout.rail) {
            Text("Line length")
            Choices(LineLength.entries, reading.width, { it.label }) { width -> app.prefs.change { it.copy(width = width) } }
        }
        Text("Theme")
        Choices(Theme.entries, reading.theme, { it.label }) { theme -> app.prefs.change { it.copy(theme = theme) } }
    }
}

@Composable
fun <T> Choices(options: List<T>, value: T, label: (T) -> String, modifier: Modifier = Modifier, onPick: (T) -> Unit) =
    SingleChoiceSegmentedButtonRow(modifier.fillMaxWidth()) {
        options.forEachIndexed { at, option ->
            SegmentedButton(option == value, { onPick(option) }, SegmentedButtonDefaults.itemShape(at, options.size), contentPadding = PaddingValues(horizontal = 6.dp), icon = {}) {
                Text(label(option), maxLines = 1, autoSize = TextAutoSize.StepBased(10.sp, LocalTextStyle.current.fontSize))
            }
        }
    }

@Composable
private fun DocumentActions(app: AppState, actions: Sheet.DocumentActions, onClose: () -> Unit) {
    val id = actions.id
    val watched by remember(id) { app.session.db.documents().watch(id) }.collectAsStateWithLifecycle(null)
    val pinned by remember(id) { app.session.db.pins().watch(id) }.collectAsStateWithLifecycle(null)
    val marked by remember(id) { app.session.db.highlights().hasAny(id) }.collectAsStateWithLifecycle(false)
    val doc = watched ?: return
    var related by rememberSaveable(id) { mutableStateOf(false) }
    var pages by rememberSaveable(id) { mutableStateOf(actions.pages) }
    val pdf = doc.kind == DocumentKind.PDF && doc.contentState == ContentState.READY
    if (pages && pdf) {
        PdfPages(app.session, doc, onClose)
        return
    }
    var recover by rememberSaveable(id) { mutableStateOf(false) }
    if (recover && !doc.fromKindle) {
        RecoverySheet(app.session, doc, onClose)
        return
    }
    if (related) {
        val matches by remember(doc) { app.session.offline.related(doc) }.collectAsStateWithLifecycle(null)
        SheetForm("Related articles") {
            val rows = matches
            when {
                rows == null -> Quiet("Checking downloads…")
                rows.isEmpty() -> Quiet("No other downloads share a tag, author, feed or publication with this article.")
                else -> rows.forEach { row ->
                    Column(
                        Modifier.fillMaxWidth().clickable(onClickLabel = "Open") {
                            app.sheet = null
                            app.navigator.related(row.id)
                        }.padding(vertical = 10.dp),
                    ) {
                        Text(row.title, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Quiet(row.reason)
                    }
                }
            }
        }
        return
    }
    SheetColumn {
        app.findInArticle?.let { find -> Option(Glyph.SEARCH, "Find in article") { onClose(); find() } }
        Option(Glyph.LIST, "Related articles") { related = true }
        if (marked) Option(Glyph.DOWNLOAD, "Export highlights") { app.sheet = Sheet.ExportHighlights(document = id) }
        if (!doc.fromKindle) {
            val copies by remember(app.session) { app.session.db.meta().hasLike(Library.RECOVERED + "%") }.collectAsStateWithLifecycle(false)
            if (copies) Option(Glyph.HIGHLIGHTS, "Recovered highlights") { recover = true }
        }
        if (pdf) Option(Glyph.LIST, "View PDF pages") { pages = true }
        pinned?.let { pin ->
            if (pdf && !pin.pages) {
                Option(Glyph.DOWNLOAD, "Save all PDF pages offline") { onClose(); app.pinOffline(id, true, pages = true) }
            }
            if (pin.pinned || (doc.contentState != ContentState.NONE && (!pdf || doc.wordCount > 0))) {
                Option(Glyph.DOWNLOAD, if (pin.pinned) "Remove offline pin" else "Pin text offline") { onClose(); app.pinOffline(id, !pin.pinned) }
            }
        }
        if (!doc.fromKindle) Option(if (doc.seen) Glyph.UNSEEN else Glyph.CHECK, if (doc.seen) "Mark as unseen" else "Mark as seen") { onClose(); app.toggleSeen(doc) }
        Option(Glyph.TRASH, if (doc.fromKindle) "Delete book" else "Delete") { app.sheet = Sheet.DeleteDocument(id) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DeleteForm(app: AppState, id: String, onClose: () -> Unit) {
    val db = app.session.db
    var asked by remember(id) { mutableStateOf<Pair<Document, Int>?>(null) }
    var sure by remember(id) { mutableStateOf(false) }
    LaunchedEffect(id) {
        val doc = db.documents().get(db.currentId(id)) ?: return@LaunchedEffect onClose()
        asked = doc to db.highlights().of(doc.id).first().size
    }
    val (doc, marks) = asked ?: return
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    SheetForm("Delete “${doc.title}”?") {
        val too = when (marks) {
            0 -> ""
            1 -> "The highlight you made in it goes too. "
            else -> "The $marks highlights you made in it go too. "
        }
        Text("${too}This cannot be undone${if (doc.fromKindle) ", and the book will not come again from Kindle" else ""}.")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button({
                if (!sure) {
                    sure = true
                    onClose()
                    app.delete(doc)
                }
            }, Modifier.focusRequester(focus)) { Text("Delete") }
            TextButton(onClose) { Text("Cancel") }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SignOutForm(app: AppState, onClose: () -> Unit) {
    val doppio = LocalContext.current.applicationContext as DoppioApp
    val session = app.session
    var warning by remember(session) { mutableStateOf<SignOutWarning?>(null) }
    var problem by remember(session) { mutableStateOf<String?>(null) }
    var busy by remember(session) { mutableStateOf(false) }
    var checking by remember(session) { mutableStateOf(true) }
    LaunchedEffect(session, checking) {
        if (checking) {
            warning = doppio.accounts.signOutWarning(session)
            checking = false
        }
    }
    SheetForm("Sign out") {
        val agreed = warning
        if (checking || agreed == null) {
            if (checking) Quiet("Checking for unsent changes…") else {
                Problem("Could not check for unsent changes. Your library is still here.")
                OutlinedButton({ checking = true }) { Text("Try again") }
            }
            TextButton(onClose) { Text("Stay signed in") }
            return@SheetForm
        }
        val count = agreed.count
        Text("Signing out removes your articles and highlights from this device, including any recovered highlights. Synced copies stay on the server.")
        problem?.let { Problem(it) }
        if (count > 0) {
            val (have, them) = if (count == 1) "has" to "it" else "have" to "them"
            Problem("${plural(count, "change")} $have not been sent yet. Signing out now discards $them.")
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button({
                busy = true
                doppio.signOut(agreed) {
                    checking = true
                    problem = it
                    busy = false
                }
            }, enabled = !busy) { Text(if (count > 0) "Discard and sign out" else "Sign out") }
            TextButton(onClose, enabled = !busy) { Text("Stay signed in") }
        }
    }
}
