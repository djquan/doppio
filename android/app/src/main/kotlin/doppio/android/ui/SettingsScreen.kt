package doppio.android.ui

import android.content.ClipData
import android.content.ClipDescription
import android.content.ContentResolver
import android.net.Uri
import android.os.PersistableBundle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import doppio.android.api.ApiToken
import doppio.android.api.ChangePassword
import doppio.android.api.CreateToken
import doppio.android.api.CreatedToken
import doppio.android.api.Discover
import doppio.android.api.Failure
import doppio.android.api.FeedCandidate
import doppio.android.api.Invite
import doppio.android.api.OpmlResult
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.WireJson
import doppio.android.api.status
import doppio.android.session.After
import doppio.android.session.LineLength
import doppio.android.session.TextSize
import doppio.android.session.Theme
import doppio.android.store.Library
import doppio.android.sync.RecoveredHighlight
import doppio.android.text.OpmlTooLarge
import doppio.android.text.readOpml
import doppio.android.text.PASSWORD_MIN
import doppio.android.text.address
import doppio.android.text.ago
import doppio.android.text.byFolder
import doppio.android.text.fullDate
import doppio.android.text.hostOf
import doppio.android.text.name
import doppio.android.text.plural
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.ListSerializer

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(app: AppState, place: Settings) {
    Column(Modifier.fillMaxSize().safeTop().imePadding()) {
        Head("Settings")
        PrimaryTabRow(place.tab.ordinal) {
            for (tab in SettingsTab.entries) Tab(tab == place.tab, { app.navigator.swap(Settings(tab)) }, text = { Text(tab.label) })
        }
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().padding(horizontal = 18.dp)) {
                when (place.tab) {
                    SettingsTab.FEEDS -> FeedSettings(app)
                    SettingsTab.READING -> ReadingSettings(app)
                    SettingsTab.ACCOUNT -> AccountSettings(app)
                }
                BottomRoom()
            }
        }
    }
}

@Composable
private fun Section(title: String, content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().padding(top = 26.dp), Arrangement.spacedBy(10.dp)) {
        Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        content()
    }

private fun Failure.words(offline: String) = if (this is Failure.Refused) message else offline

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FeedSettings(app: AppState) {
    val session = app.session
    val feeds by session.feeds.collectAsStateWithLifecycle()
    Follow(app)
    Section("Your feeds") {
        if (feeds?.isEmpty() == true) Quiet("You are not following anything yet. Find a feed above, or import an OPML file below.")
        val folders = byFolder(feeds.orEmpty())
        for (folder in folders) {
            if (folder.name != null || folders.size > 1) Text(folder.name ?: "No folder", Modifier.padding(top = 6.dp), fontWeight = FontWeight.SemiBold, color = LocalPalette.current.steel)
            for (feed in folder.feeds) Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).clickable(onClickLabel = "Show its articles") { app.navigator.go(visiting(FEED.copy(subscription = feed.id))) }.padding(vertical = 8.dp)) {
                    Text(feed.name)
                    Quiet(feed.address)
                    feed.problem?.let { Problem("Problem: $it") }
                }
                GlyphButton(Glyph.SETTINGS, "Edit ${feed.name}", { app.sheet = Sheet.EditFeed(feed.id) }, size = 20.dp)
            }
        }
    }
    Section("Import and export") {
        Quiet("OPML is the file other readers use to move feeds. Importing follows every feed in the file.")
        Opml(app)
    }
}

@Composable
private fun Follow(app: AppState) {
    val session = app.session
    var address by rememberSaveable { mutableStateOf("") }
    var found by remember { mutableStateOf<List<FeedCandidate>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var finding by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    fun find() {
        val typed = address.trim()
        if (typed.isEmpty() || finding) return
        val url = if (Regex("^https?://", RegexOption.IGNORE_CASE).containsMatchIn(typed)) typed else "https://$typed"
        problem = null
        found = null
        finding = true
        scope.launch {
            val reply = session.api.call(Req("POST", "/subscriptions/discover", WireJson.encodeToString(Discover(url))), ListSerializer(FeedCandidate.serializer()))
            finding = false
            when (reply) {
                is Reply.Ok -> found = reply.data
                is Reply.Failed -> problem = when {
                    reply.failure.status == 502 -> "The site did not answer, or it is not reachable from the server."
                    else -> reply.failure.words("You are offline. Finding a feed needs the server to visit the site.")
                }
            }
        }
    }
    val once = rememberOnce()
    Section("Follow a feed") {
        OutlinedTextField(
            address, { address = it; problem = null }, Modifier.fillMaxWidth(), label = { Text("Site or feed address") }, placeholder = { Text("example.com") }, singleLine = true,
            keyboardOptions = exactText(KeyboardType.Uri).copy(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { find() }),
        )
        Button(::find, enabled = !finding && address.isNotBlank()) { Text(if (finding) "Looking" else "Find feeds") }
        problem?.let { Problem(it) }
        if (found?.isEmpty() == true) Quiet("No feed found at that address. Try the address of the feed itself.")
        for (feed in found.orEmpty()) Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(feed.title.ifEmpty { hostOf(feed.feedUrl) }, fontWeight = FontWeight.SemiBold)
                Quiet(feed.feedUrl)
            }
            Button({
                once {
                    if (!session.triage.changeAndSay("Following ${feed.title.ifEmpty { hostOf(feed.feedUrl) }}.") { follow(feed.feedUrl) }) return@once
                    found = null
                    address = ""
                }
            }) { Text("Follow") }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Opml(app: AppState) {
    val session = app.session
    val files = LocalContext.current.contentResolver
    val scope = rememberCoroutineScope()
    var problem by remember { mutableStateOf<String?>(null) }
    var result by remember { mutableStateOf<OpmlResult?>(null) }
    var busy by remember { mutableStateOf(false) }

    fun import(file: Uri) = scope.launch {
        problem = null
        result = null
        busy = true
        val text = try {
            withContext(Dispatchers.IO) {
                if (file.scheme == ContentResolver.SCHEME_CONTENT) files.openInputStream(file)?.use { it.readOpml() } else null
            }
        } catch (error: OpmlTooLarge) {
            problem = error.message
            busy = false
            return@launch
        } catch (_: IOException) {
            null
        } catch (_: SecurityException) {
            null
        } catch (_: IllegalArgumentException) {
            null
        }
        if (text == null) {
            problem = "That file could not be read."
        } else when (val reply = session.api.call(Req("POST", "/opml", text, "text/x-opml"), OpmlResult.serializer())) {
            is Reply.Ok -> {
                result = reply.data
                session.engine.cycle(force = true)
            }
            is Reply.Failed -> problem = reply.failure.words("You are offline. Importing needs the server.")
        }
        busy = false
    }

    fun export(file: Uri) = scope.launch {
        val reply = session.api.text("/opml")
        val written = reply is Reply.Ok && files.writeDocument(file) { it.write(reply.data.encodeToByteArray()) }
        session.messages.say(if (written) "Exported your feeds." else "Could not export. Check your connection and try again.")
    }

    val open = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) import(it) }
    val create = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/x-opml")) { if (it != null) export(it) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        // Few apps know the type of an OPML file, so every file can be chosen.
        OutlinedButton({ open.launch(arrayOf("*/*")) }, enabled = !busy) { Text(if (busy) "Importing" else "Import an OPML file") }
        OutlinedButton({ create.launch("doppio-feeds.opml") }) { Text("Export your feeds") }
    }
    problem?.let { Problem(it) }
    result?.let {
        Text("Followed ${plural(it.added.toInt(), "new feed")}. ${it.alreadyFollowed} ${if (it.alreadyFollowed == 1L) "was" else "were"} already followed.")
        if (it.rejected.isNotEmpty()) Quiet("These entries had no usable address: ${it.rejected.joinToString(", ")}")
    }
}

private val BUDGETS = listOf(50, 100, 200, 500)

@Composable
private fun ReadingSettings(app: AppState) {
    val reading by app.prefs.reading.collectAsStateWithLifecycle()
    val downloads by remember(app.session) { app.session.offline.downloads() }.collectAsStateWithLifecycle(null)
    Section("Theme") { Choices(Theme.entries, reading.theme, { it.label }) { theme -> app.prefs.change { it.copy(theme = theme) } } }
    Section("Text size") {
        Choices(TextSize.entries, reading.size, { it.label }) { size -> app.prefs.change { it.copy(size = size) } }
        Quiet("This is on top of the font size of your device.")
    }
    Section("Line length") { Choices(LineLength.entries, reading.width, { it.label }) { width -> app.prefs.change { it.copy(width = width) } } }
    Section("After you move an article") {
        Column(Modifier.selectableGroup()) {
            for (after in After.entries) Row(
                Modifier.fillMaxWidth().selectable(after == reading.after, role = Role.RadioButton) { app.prefs.change { it.copy(after = after) } }.padding(vertical = 10.dp),
                Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
            ) {
                RadioButton(after == reading.after, onClick = null)
                Text(after.label)
            }
        }
        Quiet("This is about archiving an open article, or moving it to your inbox or to later. With the list beside the article, the next one always opens.")
    }
    Section("Articles kept on this device") {
        Choices(BUDGETS, reading.budget, { "$it" }) { budget ->
            app.prefs.change { it.copy(budget = budget) }
            app.session.engine.kick()
        }
        Quiet("Doppio keeps Later, Inbox and the newest unseen feed items, with their images when available. Pinned text and articles with pending highlights stay on this device outside this limit.")
        downloads?.let {
            val size = android.text.format.Formatter.formatShortFileSize(LocalContext.current, it.bytes)
            Quiet("${plural(it.versions.size, "article is", "articles are")} stored now. Downloaded text uses $size.")
        }
    }
    downloads?.let { saved ->
        if (saved.pins.isNotEmpty()) Section("Pinned on this device") {
            for (pin in saved.pins) {
                TextButton({ app.navigator.read(pin.id) }) { Text(pin.title.ifBlank { "Untitled article" }) }
                Quiet(when (saved.versions[pin.id]) {
                    null -> "Waiting for text"
                    pin.contentId -> "Text saved"
                    else -> "Earlier copy saved"
                })
            }
        }
    }
}

@Composable
private fun AccountSettings(app: AppState) {
    val account = app.session.account
    Section("Signed in") {
        Text(if (account.user.isAdmin) "${account.user.username}, admin" else account.user.username)
        Quiet(account.server)
    }
    RecoveredHighlights(app)
    Password(app)
    Tokens(app)
    if (account.user.isAdmin) Invites(app)
    Section("Sign out") {
        Quiet("Signing out removes your articles and highlights from this device. Synced copies stay on the server.")
        OutlinedButton({ app.sheet = Sheet.SignOut }) { Text("Sign out") }
    }
}

@Composable
private fun RecoveredHighlights(app: AppState) {
    val session = app.session
    val copies by remember(session) { session.db.meta().like(Library.RECOVERED + "%") }.collectAsStateWithLifecycle(emptyList())
    val pick = highlightPicker(session)
    var clearing by remember(session) { mutableStateOf<List<String>?>(null) }
    if (copies.isEmpty()) return
    Section("Recovered highlights") {
        Quiet("This device kept ${plural(copies.size, "local copy", "local copies")} after a sync problem. Open the article and choose More actions > Recovered highlights to restore a passage. If the file is missing, upload it again on the web first.")
        Quiet("Signing out deletes these copies. Check that restored highlights have synced before clearing them. Keep the JSON file private.")
        OutlinedButton({
            val rows = copies
            pick("doppio-recovered-highlights.json", "application/json") { output ->
                val data = rows.map { WireJson.decodeFromString<RecoveredHighlight>(it.value) }
                output.write(WireJson.encodeToString(data).encodeToByteArray())
            }
        }) { Text("Download recovered highlights") }
        val keys = clearing
        if (keys == null) {
            TextButton({ clearing = copies.map { it.name } }) { Text("Clear recovered highlights") }
        } else {
            Problem("Delete ${plural(keys.size, "local copy", "local copies")}? This cannot be undone.")
            OutlinedButton({
                session.scope.launch { session.triage.changeAndSay { clearRecovered(keys) } }
                clearing = null
            }) { Text("Delete local copies") }
            TextButton({ clearing = null }) { Text("Keep highlights") }
        }
    }
}

@Composable
private fun Password(app: AppState) = Section("Password") {
    var current by remember { mutableStateOf("") }
    var next by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    fun change() {
        problem = "A new password needs at least $PASSWORD_MIN characters.".takeIf { next.length < PASSWORD_MIN }
        if (problem != null || busy) return
        busy = true
        scope.launch {
            val reply = app.session.api.tell(Req("PUT", "/me/password", WireJson.encodeToString(ChangePassword(current, next))))
            busy = false
            if (reply is Reply.Failed) {
                problem = if (reply.failure.status == 403) "The current password is not right." else reply.failure.words("You are offline.")
                return@launch
            }
            current = ""
            next = ""
            app.session.messages.say("Password changed.")
        }
    }
    PasswordField("Current password", current, ContentType.Password, ImeAction.Next) { current = it }
    PasswordField("New password", next, ContentType.NewPassword, ImeAction.Done) { next = it }
    problem?.let { Problem(it) }
    OutlinedButton(::change, enabled = !busy && current.isNotEmpty()) { Text("Change password") }
}

@Composable
private fun PasswordField(label: String, value: String, type: ContentType, action: ImeAction, onChange: (String) -> Unit) = OutlinedTextField(
    value, onChange, Modifier.fillMaxWidth().semantics { contentType = type }, label = { Text(label) }, singleLine = true,
    visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = action),
)

@Composable
private fun Tokens(app: AppState) = Section("API tokens") {
    val api = app.session.api
    var tokens by remember { mutableStateOf<List<ApiToken>?>(null) }
    var name by rememberSaveable { mutableStateOf("") }
    var created by remember { mutableStateOf<CreatedToken?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    suspend fun load() = when (val reply = api.get("/tokens", ListSerializer(ApiToken.serializer()))) {
        is Reply.Ok -> tokens = reply.data
        is Reply.Failed -> problem = reply.failure.words("You are offline. Tokens are listed by the server.")
    }
    LaunchedEffect(Unit) { load() }
    Quiet("A token lets another app or script use your account. Send it as a Bearer token.")
    created?.let { Secret("Copy the token for ${it.name} now. It is shown only once.", it.secret, "Copy token") }
    OutlinedTextField(name, { name = it; problem = null }, Modifier.fillMaxWidth(), label = { Text("Name") }, placeholder = { Text("Browser extension") }, singleLine = true)
    val once = rememberOnce()
    OutlinedButton({
        once {
            when (val reply = api.call(Req("POST", "/tokens", WireJson.encodeToString(CreateToken(name.trim()))), CreatedToken.serializer())) {
                is Reply.Ok -> {
                    created = reply.data
                    name = ""
                    load()
                }
                is Reply.Failed -> problem = reply.failure.words("You are offline.")
            }
        }
    }, enabled = name.isNotBlank()) { Text("Create token") }
    problem?.let { Problem(it) }
    for (token in tokens.orEmpty()) Row(verticalAlignment = Alignment.CenterVertically) {
        val own = token.id == app.session.account.tokenId
        Column(Modifier.weight(1f)) {
            Text(token.name)
            Quiet("Created ${ago(token.createdAt)}. ${token.lastUsedAt?.let { "Last used ${ago(it)}" } ?: "Never used"}")
        }
        if (own) Quiet("This device") else TextButton({
            scope.launch {
                when (val reply = api.tell(Req("DELETE", "/tokens/${token.id}"))) {
                    is Reply.Ok -> {
                        tokens = tokens?.minus(token)
                        app.session.messages.say("Revoked ${token.name}.")
                    }
                    is Reply.Failed -> problem = reply.failure.words("You are offline.")
                }
            }
        }) { Text("Revoke") }
    }
}

@Composable
private fun Invites(app: AppState) = Section("Invite someone") {
    var invite by remember { mutableStateOf<Invite?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    Quiet("An invite code works once and lasts seven days. Whoever uses it gets their own library.")
    val once = rememberOnce()
    OutlinedButton({
        once {
            when (val reply = app.session.api.call(Req("POST", "/invites"), Invite.serializer())) {
                is Reply.Ok -> invite = reply.data
                is Reply.Failed -> problem = reply.failure.words("You are offline.")
            }
        }
    }) { Text("Create an invite") }
    problem?.let { Problem(it) }
    invite?.let {
        Secret(
            "Share this link. It is shown only once and expires on ${fullDate(it.expiresAt)}.",
            "${app.session.account.server.trimEnd('/')}/#/join/${it.code}", "Copy link",
        )
    }
}

/** Something to copy that is not shown again. The clipboard is told to keep it off the screen. */
@Composable
private fun Secret(text: String, secret: String, copy: String) = Surface(shape = MaterialTheme.shapes.medium, color = LocalPalette.current.enamelSoft) {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxWidth().padding(14.dp), Arrangement.spacedBy(8.dp)) {
        Text(text)
        SelectionContainer { Text(secret, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodyMedium) }
        Button({
            val clip = ClipData.newPlainText("Doppio", secret)
            clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
            scope.launch { clipboard.setClipEntry(clip.toClipEntry()) }
        }) { Text(copy) }
    }
}
