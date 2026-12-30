package doppio.android

import android.content.Intent
import android.os.ParcelFileDescriptor
import android.view.KeyEvent.KEYCODE_DPAD_DOWN
import android.view.KeyEvent.KEYCODE_E
import android.view.KeyEvent.KEYCODE_ENTER
import android.view.KeyEvent.KEYCODE_ESCAPE
import android.view.KeyEvent.KEYCODE_F
import android.view.KeyEvent.KEYCODE_FORWARD_DEL
import android.view.KeyEvent.KEYCODE_G
import android.view.KeyEvent.KEYCODE_H
import android.view.KeyEvent.KEYCODE_J
import android.view.KeyEvent.KEYCODE_K
import android.view.KeyEvent.KEYCODE_L
import android.view.KeyEvent.KEYCODE_N
import android.view.KeyEvent.KEYCODE_O
import android.view.KeyEvent.KEYCODE_R
import android.view.KeyEvent.KEYCODE_SLASH
import android.view.KeyEvent.KEYCODE_SPACE
import android.view.KeyEvent.KEYCODE_U
import android.view.KeyEvent.KEYCODE_Z
import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToKeyAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.isOff
import androidx.compose.ui.test.isOn
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import androidx.work.WorkManager
import doppio.android.api.Change
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.Login
import doppio.android.api.PatchDocument
import doppio.android.api.PatchHighlight
import doppio.android.api.PatchSubscription
import doppio.android.api.ReadingPosition
import doppio.android.api.Req
import doppio.android.api.WireJson
import doppio.android.session.Draft
import doppio.android.session.Reading
import doppio.android.sync.Op
import doppio.android.sync.Phase
import doppio.android.sync.RecoveredHighlight
import doppio.android.sync.TagChange
import doppio.android.sync.Writes
import doppio.android.text.Limit
import doppio.android.text.byPlace
import doppio.android.text.readRecoveryFile
import doppio.android.text.reviewOf
import doppio.android.text.name
import doppio.android.ui.Page
import java.time.LocalDate
import java.time.ZoneId
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

private const val COFFEE = "One basket, two spouts: how a double shot is pulled"
private const val CLOSED = 0
private const val HALF_OPEN = 1
private const val OPEN = 2
private const val SLOW = "The case for slow software that works offline"

/** The whole app on the screen of the device, with a real server. */
class AppTest {
    @get:Rule(order = 0) val server = TestServer()
    @get:Rule(order = 1) val compose = createEmptyComposeRule()
    private val app get() = server.context.applicationContext as DoppioApp
    private val device = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
    private var scenario: ActivityScenario<MainActivity>? = null

    @Before fun fresh() {
        app.prefs.change { Reading() }
        size("reset")
    }

    /** What the screen looked like when a test failed: `adb pull /data/local/tmp/doppio.png`. */
    private fun fail(why: String, cause: Throwable): Nothing {
        device.executeShellCommand("screencap -p /data/local/tmp/doppio.png")
        throw AssertionError(why, cause)
    }

    @After fun leave() {
        scenario?.close()
        size("reset")
        // An offline sign-out would leave a revocation queued for a test server about to disappear.
        server.way(Way.OPEN)
        assertTrue("the server revoked the test session", runBlocking { app.accounts.signOut() })
    }

    /** A window of this many dp, such as `475x751`. */
    private fun size(dp: String, font: Float = 1f) {
        if (dp == "reset") {
            device.executeShellCommand("wm size reset")
        } else {
            val (w, h) = dp.split("x").map { it.toInt() * density / 160 }
            device.executeShellCommand("wm size ${w}x$h")
        }
        device.executeShellCommand("settings put system font_scale $font")
        device.waitForIdle()
    }

    private val density get() = server.context.resources.configuration.densityDpi

    private fun start(intent: Intent = Intent(server.context, MainActivity::class.java), prepare: () -> Unit = {}) {
        server.seed()
        prepare()
        runBlocking {
            app.accounts.signIn(server.url.toHttpUrl(), Req("POST", "/session", WireJson.encodeToString(Login("dan", PASSWORD)))).data
            session.mutations.saveUrl("${server.site.url}/long")
        }
        scenario = ActivityScenario.launch(intent)
        see(COFFEE)
    }

    private val session get() = app.accounts.session.value!!

    private fun until(what: String, met: () -> Boolean) = try {
        compose.waitUntil(20_000, met)
    } catch (e: ComposeTimeoutException) {
        fail("still not true: $what", e)
    }

    private fun shows(text: String) = compose.onAllNodes(hasText(text) or hasContentDescription(text)).fetchSemanticsNodes().isNotEmpty()

    private fun see(text: String): SemanticsNodeInteraction {
        until("\"$text\" shows") { shows(text) }
        return compose.onAllNodes(hasText(text) or hasContentDescription(text)).onFirst()
    }

    private fun gone(text: String) = until("\"$text\" is gone") { !shows(text) }

    private fun tap(text: String) {
        val match = (hasText(text) or hasContentDescription(text)) and hasClickAction()
        until("\"$text\" can be tapped") { compose.onAllNodes(match).fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodes(match).onLast().touch()
    }

    /** In a row with a picture, the middle is the button that archives it. */
    private fun tapTitle(title: String) {
        see(title)
        compose.onAllNodes(hasText(title), useUnmergedTree = true).onFirst().touch()
    }

    /** A real touch, once the node is in view and stands still. The keyboard may be on its way and cover it. */
    private fun SemanticsNodeInteraction.touch() {
        var at: Rect? = null
        until("it stands still") {
            if (fetchSemanticsNode().run { generateSequence(parent) { it.parent } }.any { SemanticsActions.ScrollBy in it.config }) performScrollTo()
            Thread.sleep(200)
            val node = fetchSemanticsNode()
            val now = Rect(node.positionOnScreen, node.boundsInWindow.size)
            (now == at).also { at = now }
        }
        val center = checkNotNull(at).center
        device.click(center.x.toInt(), center.y.toInt())
    }

    private fun type(field: String, text: String) {
        until("there is a field \"$field\"") { compose.onAllNodes(hasSetTextAction() and hasText(field)).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(hasSetTextAction() and hasText(field)).performTextReplacement(text)
    }

    private fun page(): Page {
        var found: Page? = null
        fun look(view: View): Unit = if (view is Page) found = view else (view as? ViewGroup)?.let { for (i in 0 until it.childCount) look(it.getChildAt(i)) } ?: Unit
        until("an article is open") {
            found = null
            scenario!!.onActivity { look(it.window.decorView) }
            found != null
        }
        return found!!
    }

    private fun reading(title: String): Page {
        until("\"$title\" is open") { page().string("document.getElementById('title')?.textContent ?? ''") == title }
        until("its text is there") { page().number("document.getElementById('body').textContent.length") > 0 }
        return page()
    }

    private fun Page.scrollDown() = until("it is scrolled") {
        string("scrollTo(0, 9000), 'ok'")
        Thread.sleep(500)
        number("scrollY") > 1000
    }

    /** Where in the text the eye is. */
    private fun Page.eyeOffset() = number(
        """(() => {
            const at = document.caretRangeFromPoint(innerWidth / 2, innerHeight / 3);
            const body = document.getElementById('body');
            if (!at || !body.contains(at.startContainer)) return -1;
            const before = document.createRange();
            before.selectNodeContents(body);
            before.setEnd(at.startContainer, at.startOffset);
            return before.toString().length;
        })()""",
    )

    private fun notice() = page().string("document.getElementById('notice')?.textContent ?? ''")

    /** The words a third down the screen, where the eye is. */
    private fun Page.eyeLine() = string(
        """(() => {
            const at = document.caretRangeFromPoint(innerWidth / 2, innerHeight / 3);
            const block = at.startContainer.parentElement.closest('p, li, h2, h1');
            return block.textContent;
        })()""",
    )

    private fun Page.select(quote: String) = string(
        """(() => {
            const walk = document.createTreeWalker(document.getElementById('body'), NodeFilter.SHOW_TEXT);
            while (walk.nextNode()) {
                const at = walk.currentNode.data.indexOf(${WireJson.encodeToString(quote)});
                if (at < 0) continue;
                getSelection().setBaseAndExtent(walk.currentNode, at, walk.currentNode, at + ${quote.length});
                return 'yes';
            }
            return 'no';
        })()""",
    ).let { assertEquals("yes", it) }

    /** The app only goes on while the test waits by `until`. */
    private fun onServer(what: String, met: (Library) -> Boolean) = until(what) { met(runBlocking { server.libraryOf(session.token) }) }

    @Test fun switchingBetweenSignInAndJoinClearsThePassword() {
        server.seed()
        scenario = ActivityScenario.launch(MainActivity::class.java)
        type("Server address", server.url)
        tap("Continue")
        fun emptyPassword() {
            val field = compose.onNode(hasSetTextAction() and hasText("Password")).fetchSemanticsNode()
            assertTrue("the password must be entered for this form", field.config[SemanticsProperties.EditableText].isEmpty())
        }
        type("Password", PASSWORD)
        tap("Have an invite code? Join with it")
        see("Invite code")
        emptyPassword()
        type("Password", "a new choice")
        tap("Already have an account? Sign in")
        gone("Invite code")
        emptyPassword()
    }

    @Test fun changingAPasswordCountsCodePointsAndClearsTheFieldsAfterSuccess() {
        start()
        go("Settings")
        tap("Account")
        type("Current password", PASSWORD)
        type("New password", "🌊".repeat(9))
        tap("Change password")
        see("Use 10 to 256 characters for the new password.")
        type("New password", "a".repeat(257))
        tap("Change password")
        see("Use 10 to 256 characters for the new password.")
        type("New password", "🌊".repeat(10))
        tap("Change password")
        see("Password changed.")
        for (label in listOf("Current password", "New password")) {
            val field = compose.onNode(hasSetTextAction() and hasText(label)).fetchSemanticsNode()
            assertTrue(field.config[SemanticsProperties.EditableText].isEmpty())
        }
    }

    @Test fun signsInThroughTheScreens() {
        server.seed()
        scenario = ActivityScenario.launch(MainActivity::class.java)
        type("Server address", "not an address")
        tap("Continue")
        see("Enter the address of your Doppio server, such as doppio.example.com.")
        type("Server address", server.url)
        tap("Continue")
        type("Username", "dan")
        type("Password", "wrong wrong wrong")
        tap("Sign in")
        see("That username and password do not match.")
        type("Password", PASSWORD)
        tap("Sign in")
        see(COFFEE)
    }

    @Test fun readsAndSortsAndTakesItBack() {
        start()
        tap(COFFEE)
        reading(COFFEE)
        onServer("the article is seen") { (documents) -> documents.values.single { it.title == COFFEE }.seen }
        tap("Archive")
        see("Archived.")
        onServer("it is archived") { (documents) -> documents.values.single { it.title == COFFEE }.location == Location.ARCHIVE }
        tap("Undo")
        see("Undone.")
        onServer("it is back") { (documents) -> documents.values.single { it.title == COFFEE }.location == Location.INBOX }
    }

    @Test fun goesFromOneArticleToTheNext() {
        start()
        tap(COFFEE)
        reading(COFFEE)
        tap("Next article")
        reading(SLOW)
        tap("Previous article")
        reading(COFFEE)
    }

    @Test fun aSwipeSortsARow() {
        start()
        see(COFFEE).performTouchInput { swipeLeft() }
        see("Archived.")
        see(SLOW).performTouchInput { swipeRight() }
        see("Saved for later.")
        onServer("both moved") { (documents) ->
            documents.values.single { it.title == COFFEE }.location == Location.ARCHIVE && documents.values.single { it.title == SLOW }.location == Location.LATER
        }
    }

    @Test fun foldingAndUnfoldingKeepsTheArticleAndTheLine() {
        assumeTrue("this device folds", "CLOSED" in device.executeShellCommand("cmd device_state print-states"))
        start()
        see("A long article").touch()
        val open = reading("A long article")
        open.scrollDown()
        val line = open.eyeLine()
        try {
            var folded = false
            for (state in listOf(CLOSED, HALF_OPEN, OPEN, CLOSED, OPEN, CLOSED, HALF_OPEN, OPEN)) {
                val display = device.displayWidth to device.displayHeight
                device.executeShellCommand("cmd device_state state $state")
                device.wakeUp()
                // The page passes through several widths before Android switches displays.
                until("the display has reached state $state") {
                    device.executeShellCommand("wm dismiss-keyguard")
                    device.executeShellCommand("cmd device_state print-state").trim() == state.toString() &&
                        (folded == (state == CLOSED) || (device.displayWidth to device.displayHeight) != display)
                }
                folded = state == CLOSED
                device.waitForIdle()
                assertTrue("it is the same page in state $state", open === page())
                assertEquals("the line in state $state", line, open.eyeLine())
            }
        } finally {
            unfold()
        }
    }

    @Test fun changingTheSizeOfTheWindowOrTheTextKeepsTheLine() {
        start()
        see("A long article").touch()
        val open = reading("A long article")
        open.scrollDown()
        val line = open.eyeLine()
        for ((dp, font) in listOf("475x751" to 1f, "751x475" to 1f, "932x704" to 1f, "932x704" to 1.5f, "360x640" to 1f)) {
            size(dp, font)
            Thread.sleep(1500)
            assertTrue("it is the same page at $dp", open === page())
            assertEquals("the line at $dp and $font", line, open.eyeLine())
        }
    }

    @Test fun aNewActivityContinuesAtTheLine() {
        start()
        see("A long article").touch()
        reading("A long article").scrollDown()
        val line = page().eyeLine()
        val before = page()
        scenario!!.recreate()
        until("there is another page") { page() !== before }
        reading("A long article")
        until("it is at the line") { page().eyeLine() == line }
    }

    @Test fun theBarOfAnArticleTakesASwipe() {
        start()
        tap(COFFEE)
        reading(COFFEE)
        see("Next article").performTouchInput { swipe(center, center - Offset(width * 5f, 0f)) }
        reading(SLOW)
        see("Previous article").performTouchInput { swipe(center, center + Offset(width * 5f, 0f)) }
        reading(COFFEE)
    }

    private fun isOnTop() = device.currentPackageName == server.context.packageName

    @Test fun backUnfoldedLeavesTheArticleThenTheFeedAndThenTheApp() = goBackAllTheWay("932x704")
    @Test fun backFoldedLeavesTheArticleThenTheFeedAndThenTheApp() = goBackAllTheWay("475x751")

    private fun goBackAllTheWay(dp: String) {
        size(dp)
        start()
        go("Feed")
        val title = "What a commonplace book gets right"
        tap(title)
        reading(title)
        device.pressBack()
        gone("Appearance")
        assertTrue("the app is open", isOnTop())
        see(title)
        device.pressBack()
        see(COFFEE)
        assertTrue("the app is still open", isOnTop())
        device.pressBack()
        until("the app is left") { !isOnTop() }
    }

    @Test fun theListKeepsItsPlaceWhileAnArticleIsRead() {
        size("475x751")
        start()
        go("Feed")
        go("Feed")
        val title = "What a commonplace book gets right"
        see(title)
        compose.onNode(hasScrollToKeyAction()).performScrollToIndex(20)
        val rows = { compose.onAllNodes(hasClickAction() and hasAnyAncestor(hasScrollToKeyAction())).fetchSemanticsNodes().mapNotNull { it.config.getOrNull(SemanticsProperties.Text)?.first()?.text } }
        val before = rows()
        tap(before[before.size / 2])
        until("an article is open") { shows("Back to the list") }
        tap("Back to the list")
        until("the list is where it was") { rows().first() == before.first() }
        assertTrue(before.toString(), title !in before)
    }

    @Test fun choosingAnotherListAgainLeavesThisOneWhereItIs() {
        size("475x751")
        start()
        runBlocking { for (n in 10..40) session.mutations.saveUrl("https://example.com/$n", "Number $n") }
        tap("31 new items. Show")
        see("Number 40")
        compose.onNode(hasScrollToKeyAction()).performScrollToIndex(20)
        val before = see("Number 20").fetchSemanticsNode().positionOnScreen
        go("Feed")
        go("Feed")
        see("What a commonplace book gets right")
        device.pressBack()
        see("Number 20")
        Thread.sleep(500)
        assertEquals(before, see("Number 20").fetchSemanticsNode().positionOnScreen)
        go("Inbox")
        see("Number 40")
    }

    @Test fun changingTextSizeKeepsTheLinkBeingSaved() {
        start()
        tap("Save a link")
        val url = "${server.site.url}/home/walk"
        type("Web address", url)
        size("412x915", 1.5f)
        until("larger text is applied") { server.context.resources.configuration.fontScale == 1.5f }
        compose.waitForIdle()
        until("the typed address is still there") { compose.onAllNodes(hasSetTextAction() and hasText(url)).fetchSemanticsNodes().isNotEmpty() }
        tap("Save for later")
        onServer("the typed address is saved once") { (documents) -> documents.values.count { it.url == url && it.location == Location.LATER } == 1 }
    }

    @Test fun aSecondSharedLinkTakesThePlaceOfTheFirst() {
        val share = { url: String -> Intent(server.context, MainActivity::class.java).setAction(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url) }
        start(share("https://example.com/first"))
        until("the first is there") { compose.onAllNodes(hasSetTextAction() and hasText("https://example.com/first")).fetchSemanticsNodes().isNotEmpty() }
        server.context.startActivity(share("https://example.com/second").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        until("the second is there") { compose.onAllNodes(hasSetTextAction() and hasText("https://example.com/second")).fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun twoTapsOnAColorMakeOneHighlight() {
        start()
        tap(COFFEE)
        val quote = "a barista can read the whole preparation"
        reading(COFFEE).select(quote)
        val color = see("Highlight blue").fetchSemanticsNode().run { positionOnScreen + Offset(size.width / 2f, size.height / 2f) }
        repeat(2) { device.click(color.x.toInt(), color.y.toInt()) }
        onServer("it is there") { (_, highlights) -> highlights.values.any { it.quote == quote } }
        Thread.sleep(1_000)
        onServer("there is one") { (_, highlights) -> highlights.values.count { it.quote == quote } == 1 }
    }

    @Test fun aSessionThatEndedAsksForThePasswordAndGoesOn() {
        start()
        tap(COFFEE)
        reading(COFFEE)
        val own = session.account.tokenId
        runBlocking {
            session.api.tell(Req("DELETE", "/tokens/$own")).data
            session.mutations.moveDocument(session.db.documents().all().single { it.title == COFFEE }.id, Location.ARCHIVE)
        }
        see("Sign out instead")
        type("Password", PASSWORD)
        tap("Sign in")
        gone("Sign out instead")
        assertTrue("it is another token", session.account.tokenId != own)
        onServer("what was changed meanwhile is there") { (documents) -> documents.values.single { it.title == COFFEE }.location == Location.ARCHIVE }
    }

    @Test fun theReaderExportsOnlyThisArticlesHighlightsWithPendingNotes() {
        size("390x844")
        start()
        tap(COFFEE)
        reading(COFFEE)
        runBlocking { session.engine.cycleFully() }
        server.way(Way.REFUSE)
        val expected = runBlocking {
            val docs = session.db.documents().all()
            val id = docs.single { it.title == COFFEE }.id
            val other = docs.single { it.title == SLOW }.id
            session.mutations.createHighlight(other, "Elsewhere", null, Ink.PINK, "Personal note")
            session.mutations.createHighlight(id, "A passage without offsets", null, Ink.PINK, "Remember the grind")
            val marks = session.db.highlights().of(id).first()
            assertTrue(marks.any { it.note == "Remember the grind" })
            marks.sortedWith(byPlace)
        }
        tap("More actions")
        tap("Export highlights")
        see("From $COFFEE")
        tap("JSON")
        val group = savedJson().single().jsonObject
        assertTrue("url" !in group)
        assertEquals(COFFEE, group.getValue("title").jsonPrimitive.content)
        val exported = group.getValue("highlights").jsonArray
        assertEquals(expected.map { it.quote }, exported.map { it.jsonObject.getValue("quote").jsonPrimitive.content })
        assertEquals(expected.map { it.note }, exported.map { it.jsonObject.getValue("note").jsonPrimitive.content })
    }

    @Test fun filteringHighlightsOfflineExportsOnlyTheMatchingPendingNote() {
        size("360x800", 1.25f)
        start()
        runBlocking { eventually("all highlights arrived") { session.status.value.ready } }
        server.way(Way.REFUSE)
        val note = "Café on the train"
        val expected = runBlocking {
            val mark = session.db.highlights().all().first { it.color == Ink.BLUE && "ideas" in it.tags }
            session.mutations.editNote(mark.id, mark.note, note)
            mark
        }
        go("Highlights")
        tap("Filter highlights")
        type("Words in passage, note or tags", "CAFE train ideas")
        tap("Yellow")
        tap("Last 7 days")
        tap("Apply filters")
        see("No highlights match these filters.")
        assertTrue(!shows("Export highlights"))
        tap("Filter highlights")
        tap("Blue")
        tap("Apply filters")
        see("1 highlight")
        see(note)
        tap("ideas")
        tap("Export highlights")
        see("1 highlight tagged ideas")
        tap("JSON")
        val group = savedJson().single().jsonObject
        val exported = group.getValue("highlights").jsonArray.single().jsonObject
        assertEquals(expected.quote, exported.getValue("quote").jsonPrimitive.content)
        assertEquals(note, exported.getValue("note").jsonPrimitive.content)
        tap("Clear filters")
        gone("1 highlight")
    }

    @Test fun savesOnlyTheSelectedHighlightsToAFileOffline() {
        size("360x800", 1.25f)
        start()
        runBlocking { eventually("all highlights arrived") { session.status.value.ready } }
        server.way(Way.REFUSE)
        val pending = "A note saved on this device."
        val expected = runBlocking {
            val marks = session.db.highlights()
            val first = marks.all().first { "ideas" in it.tags }
            session.mutations.editNote(first.id, first.note, pending)
            marks.all().filter { "ideas" in it.tags }
        }
        assertTrue(expected.any { it.note == pending })
        go("Highlights")
        tap("ideas")
        tap("Export highlights")
        see("${expected.size} highlights tagged ideas")
        tap("Include original links")
        see("Some links may give access to private pages.")
        device.pressBack()
        gone("Include original links")
        tap("Export highlights")
        see("Include original links")
        assertTrue(!shows("Some links may give access to private pages."))
        tap("JSON")
        val groups = savedJson()
        assertTrue(groups.all { "url" !in it.jsonObject })
        val marks = groups.flatMap { it.jsonObject.getValue("highlights").jsonArray }
        assertEquals(expected.map { it.quote }.sorted(), marks.map { it.jsonObject.getValue("quote").jsonPrimitive.content }.sorted())
        assertEquals(expected.map { it.note }.sorted(), marks.map { it.jsonObject.getValue("note").jsonPrimitive.content }.sorted())
    }

    @Test fun aFullLibraryWarnsDuringSyncAndRetriesFromTheLastCompletePage() {
        start()
        val warning = "Free up space on this device to resume sync."
        runBlocking {
            session.engine.cycleFully()
            val mark = session.library().second.values.first()
            val cursor = session.db.meta().get(doppio.android.store.Library.CURSOR)!!
            val note = "沖".repeat(Limit.NOTE.max)
            val before = session.maxPages(1)
            try {
                val edit = PatchHighlight(System.currentTimeMillis(), note = note, noteWas = mark.note.orEmpty())
                Op.PatchMark(mark.id, edit).send(session.api).data
                session.sync()
                assertEquals(cursor, session.db.meta().get(doppio.android.store.Library.CURSOR))
                assertEquals(mark.note, session.db.highlights().get(mark.id)!!.note)
                assertTrue(session.queued().isEmpty())
                see(warning)
            } finally {
                session.maxPages(before + 10_000)
            }
            session.sync()
            gone(warning)
            assertEquals(note, session.db.highlights().get(mark.id)!!.note)
            assertTrue(session.db.meta().get(doppio.android.store.Library.CURSOR)!!.toLong() > cursor.toLong())
        }
    }

    private fun recoverMissingUpload() {
        start()
        runBlocking {
            session.engine.cycleFully()
            server.backUp()
            server.giveFiles()
            session.engine.cycleFully()
            val pdf = session.db.documents().all().single { it.title == "Reading Pages in Order" }
            server.way(Way.REFUSE)
            session.mutations.createHighlight(pdf.id, "A page is made for the eye.", null, Ink.GREEN, "From the train")
            session.engine.cycleFully()
            server.restore()
            server.way(Way.OPEN)
            repeat(3) { session.engine.cycleFully() }
        }
        server.way(Way.REFUSE)
    }

    @Test fun anOfflineReaderRestoresAPassageToTheUploadedFileOnlyOnce() {
        size("390x844", 1f)
        recoverMissingUpload()
        val title = "Reading Pages in Order"
        server.way(Way.OPEN)
        server.giveFiles()
        runBlocking { session.engine.cycleFully() }
        server.way(Way.REFUSE)
        go("Search")
        type("Articles and highlights", "reading pages in order")
        see("You are offline. Searching articles, downloaded text, highlights and notes on this device.")
        tapTitle(title)
        reading(title)
        tap("More actions")
        tap("Recovered highlights")
        see("From the train")
        tap("Restore to this article")
        see("Already in this article")
        gone("Restore to this article")
        device.pressBack()
        gone("Already in this article")
        tap("More actions")
        tap("Recovered highlights")
        see("Already in this article")
        server.way(Way.OPEN)
        runBlocking { session.engine.cycleFully() }
        onServer("a single copy with the note is placed in the new file") { (documents, highlights) ->
            val target = documents.values.single { it.title == title }
            val mark = highlights.values.singleOrNull { it.documentId == target.id }
            mark?.note == "From the train" && mark.color == Ink.GREEN && mark.anchor != null
        }
        assertEquals(1, runBlocking { app.accounts.unsent() })
    }

    @Test fun aLargeRecoveryDownloadMakesFilesThatCanEachBeImported() {
        start()
        server.way(Way.REFUSE)
        val rows = List(5_001) { RecoveredHighlight("A lake", "Stone $it", "Fog", Ink.PINK, emptyList()) }
        runBlocking {
            assertEquals(5_000, session.mutations.keepRecovered(rows.take(5_000)))
            assertEquals(1, session.mutations.keepRecovered(rows.takeLast(1)))
        }
        go("Settings")
        tap("Account")
        fun part(n: Int): List<RecoveredHighlight> {
            see("Download recovered highlights").performScrollTo().touch()
            see("Download part $n of 2").performScrollTo().touch()
            return savedJson().toString().byteInputStream().readRecoveryFile().copies
        }
        val last = part(2)
        assertEquals(1, last.size)
        gone("Exported your highlights.")
        val first = part(1)
        assertEquals(5_000, first.size)
        assertEquals(rows.toSet(), (first + last).toSet())
        assertEquals(5_001, runBlocking { session.db.meta().namesLike(doppio.android.store.Library.RECOVERED + "%").size })
    }

    @Test fun aRestoreMissingTheUploadKeepsTheOfflineHighlightInAccountSettings() {
        recoverMissingUpload()
        go("Settings")
        tap("Account")
        see("Download recovered highlights").performScrollTo().touch()
        val mark = savedJson().single().jsonObject
        assertEquals(setOf("title", "quote", "note", "color", "tags"), mark.keys)
        assertEquals("Reading Pages in Order", mark.getValue("title").jsonPrimitive.content)
        assertEquals("A page is made for the eye.", mark.getValue("quote").jsonPrimitive.content)
        assertEquals("From the train", mark.getValue("note").jsonPrimitive.content)
        assertEquals("green", mark.getValue("color").jsonPrimitive.content)
        assertEquals(1, runBlocking { app.accounts.unsent() })
        gone("Exported your highlights.")
        tap("Clear recovered highlights")
        tap("Keep highlights")
        gone("Delete local copies")
        tap("Clear recovered highlights")
        tap("Delete local copies")
        gone("Download recovered highlights")
        see("Import recovered highlights")
        assertEquals(0, runBlocking { app.accounts.unsent() })
    }

    private fun savedJson(): kotlinx.serialization.json.JsonArray {
        val file = "doppio-test-${System.currentTimeMillis()}.json"
        val path = "/sdcard/Download/$file"
        try {
            val field = By.clazz("android.widget.EditText")
            until("the system file picker opens") { !isOnTop() && device.hasObject(field) }
            // ActivityScenario.recreate() tries to resume Doppio in front of the picker.
            lateinit var old: MainActivity
            scenario!!.onActivity { old = it; it.recreate() }
            size("412x915", 1.25f)
            until("the picker stays open across activity recreation") { old.isDestroyed && !isOnTop() && device.hasObject(field) }
            device.waitForIdle()
            device.findObject(field).text = file
            val save = By.text(java.util.regex.Pattern.compile("Save", java.util.regex.Pattern.CASE_INSENSITIVE))
            until("the system offers to save") { device.hasObject(save) }
            device.findObject(save).click()
            until("Doppio is back after the picker closes") { isOnTop() }
            compose.waitForIdle()
            see("Exported your highlights.")
            val text = device.executeShellCommand("cat $path")
            return Json.parseToJsonElement(text).jsonArray
        } finally {
            device.executeShellCommand("rm -f $path")
        }
    }

    private fun chooseDownload(button: String, name: String) {
        see(button).performScrollTo().touch()
        // The picker can replace the file list while the drawer slides.
        until("the file picker shows the file") {
            val next = device.findObject(By.textStartsWith(name)) ?: device.findObject(By.text("Downloads")) ?: device.findObject(By.desc("Show roots"))
            val point = try {
                next?.visibleCenter
            } catch (_: StaleObjectException) {
                return@until false
            }
            if (point != null) device.click(point.x, point.y)
            Thread.sleep(1_000)
            isOnTop()
        }
    }

    @Test fun anOfflineReaderCanFindAndRestoreOnePassageInALargeRecoveryFile() {
        start()
        val target = RecoveredHighlight("Stones", "The oak leaves", "At the station", Ink.PINK, listOf("ferry"))
        runBlocking {
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            val others = List(1_200) { RecoveredHighlight("Other $it", "The train", "At home", Ink.GREEN, emptyList()) }
            assertEquals(1_201, session.mutations.keepRecovered(others + target))
        }
        tap(COFFEE)
        reading(COFFEE)
        tap("More actions")
        tap("Recovered highlights")
        see("Show more highlights")
        val filter = "Filter recovered highlights"
        type(filter, "missing")
        see("No matching highlights.")
        type(filter, "stones LEAVES station ferry")
        see("At the station")
        gone("Show more highlights")
        see("Restore to this article").performScrollTo().touch()
        see("Already in this article")
        val library = runBlocking { session.library() }
        val created = library.second.values.single(target::matches)
        assertEquals(COFFEE, library.first.getValue(created.documentId).title)
    }

    private fun withRecoveryDownload(data: String, check: (String) -> Unit) {
        val name = "recovery-${System.currentTimeMillis()}"
        val path = "/sdcard/Download/$name.json"
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        try {
            val (output, input) = instrumentation.uiAutomation.executeShellCommandRw("tee $path")
            ParcelFileDescriptor.AutoCloseInputStream(output).use { written ->
                ParcelFileDescriptor.AutoCloseOutputStream(input).use { it.write(data.encodeToByteArray()) }
                assertEquals(data, written.readBytes().decodeToString())
            }
            start()
            runBlocking { session.engine.cycleFully() }
            server.way(Way.REFUSE)
            go("Settings")
            tap("Account")
            check(name)
        } finally {
            device.executeShellCommand("rm -f $path")
        }
    }

    @Test fun aChromeDownloadImportsOnlyActiveNotesAndLeavesTheQueueEmpty() {
        val data = """[{"quote":"Older passage","remove":true},{"quote":"Clouds over ☕","color":"green","note":"On the train"}]"""
        withRecoveryDownload(data) { name ->
            chooseDownload("Import recovered highlights", name)
            see("Pending deletions are skipped. Chrome may still send your changes. Check the article before restoring a copy.")
            see("Clouds over ☕")
            gone("Older passage")
            tap("Keep on this device")
            see("Added 1 local copy.")
            runBlocking {
                assertTrue(session.queued().isEmpty())
                val copy = session.db.meta().like(doppio.android.store.Library.RECOVERED + "%").first().single()
                assertEquals(RecoveredHighlight("", "Clouds over ☕", "On the train", Ink.GREEN, emptyList()), Json.decodeFromString<RecoveredHighlight>(copy.value))
            }
        }
    }

    @Test fun aRecoveredNoteWithoutAPassageShowsItsTextAndStaysLocal() {
        val note = RecoveredHighlight("", "", "A note without its passage", Ink.YELLOW, emptyList())
        withRecoveryDownload(Json.encodeToString(listOf(note))) { name ->
            chooseDownload("Import recovered highlights", name)
            see(note.note)
            tap("Keep on this device")
            see("Added 1 local copy.")
            runBlocking {
                assertTrue(session.queued().isEmpty())
                val stored = session.db.meta().valuesLike(doppio.android.store.Library.RECOVERED + "%").single()
                assertEquals(note, Json.decodeFromString<RecoveredHighlight>(stored))
            }
        }
    }

    @Test fun aWebRecoveryFileCanBePreviewedAndKeptOfflineWithoutDuplicates() {
        val data = """[{"title":"Morning fog","quote":"Clouds over ☕","color":"green","note":"From the train","tags":["sky"]}]"""
        withRecoveryDownload(data) { name ->
            val choose = "Import recovered highlights"
            chooseDownload(choose, name)
            see("Morning fog")
            see("Clouds over ☕")
            tap("Cancel import")
            gone("Keep on this device")
            gone("Download recovered highlights")
            chooseDownload(choose, name)
            tap("Keep on this device")
            see("Added 1 local copy.")
            chooseDownload(choose, name)
            tap("Keep on this device")
            see("These copies are already on this device.")
            runBlocking {
                assertEquals(1, app.accounts.unsent())
                assertTrue(session.queued().isEmpty())
                val copy = session.db.meta().like(doppio.android.store.Library.RECOVERED + "%").first().single()
                assertEquals(Json.parseToJsonElement(data).jsonArray.single(), Json.parseToJsonElement(copy.value))
            }
        }
    }

    @Test fun importsFeedsFromAFile() {
        // Android remembers deleted files for a while, so the name is new each time.
        val name = "feeds-${System.currentTimeMillis()}"
        val file = "/sdcard/Download/$name.opml"
        val large = "/sdcard/Download/large-$name.opml"
        val opml = """<opml version="2.0"><body><outline text="Imported" type="rss" xmlUrl="http://127.0.0.1:1/imported.xml"/></body></opml>"""
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        try {
            val (output, input) = instrumentation.uiAutomation.executeShellCommandRw("tee $file")
            ParcelFileDescriptor.AutoCloseInputStream(output).use { written ->
                ParcelFileDescriptor.AutoCloseOutputStream(input).use { it.write(opml.encodeToByteArray()) }
                assertEquals(opml, written.readBytes().decodeToString())
            }
            start()
            go("Settings")
            tap("Feeds")
            device.executeShellCommand("dd if=/dev/zero of=$large bs=1024 count=5121")
            chooseDownload("Import an OPML file", "large-$name")
            see("OPML files can be up to 5 MiB.")
            chooseDownload("Import an OPML file", name)
            see("Followed 1 new feed. 0 were already followed.")
            onServer("it is followed") { (_, _, feeds) -> feeds.values.any { it.feedUrl.endsWith("/imported.xml") } }
        } finally {
            device.executeShellCommand("rm $file $large")
        }
    }

    @Test fun anEditFinishingAfterTheActivityStopsStillGetsAConnectedSendJob() {
        start()
        val work = WorkManager.getInstance(app)
        fun sends() = work.getWorkInfosForUniqueWork("send").get().filterNot { it.state.isFinished }
        runBlocking {
            session.sync()
            eventually("the library is current") { session.status.value.pending == 0 && session.queued().isEmpty() }
            server.way(Way.REFUSE)
            scenario!!.moveToState(Lifecycle.State.CREATED)
            eventually("the app is in the background") {
                !ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
            }
            val previous = sends().map { it.id }.toSet()
            val id = session.library().first.values.first { it.title == COFFEE }.id
            session.mutations.setProgress(id, 0.61)
            eventually("the late write has a send job", 10) { sends().any { it.id !in previous } }
            assertTrue("the change stays queued until the server returns", session.queued().isNotEmpty())
            server.way(Way.OPEN)
            session.sync()
            assertEquals(0.61, server.libraryOf(session.token).first.getValue(id).progress, 0.00001)
        }
    }

    @Test fun signingOutAsksAgainIfANewDraftArrivesWhileTheWarningIsOpen() {
        start()
        runBlocking {
            session.engine.cycleFully()
            eventually("all edits are sent") { session.queued().isEmpty() }
        }
        go("Settings")
        tap("Account")
        see("Sign out")
        compose.onAllNodes(hasText("Sign out") and hasClickAction()).onFirst().performScrollTo().touch()
        see("Signing out removes your articles and highlights from this device, including any recovered highlights. Synced copies stay on the server.")
        val mark = runBlocking { session.library() }.second.values.first()
        val late = Draft(mark.id, mark.note, "Before the train leaves")
        session.drafts.hold(late)
        tap("Sign out")
        see("Discard and sign out")
        tap("Stay signed in")
        gone("Stay signed in")
        assertEquals(late, session.drafts.of(mark.id))
    }

    @Test fun signingOutWithAnArticleOpenLeadsToTheSignIn() {
        start()
        tap(COFFEE)
        reading(COFFEE)
        val agreed = runBlocking {
            session.engine.cycleFully()
            checkNotNull(app.accounts.signOutWarning(session))
        }
        app.signOut(agreed) { }
        see("Welcome to Doppio")
        assertTrue(isOnTop())
    }

    private fun press(vararg keys: Int) = keys.forEach { device.pressKeyCode(it) }

    @Test fun everythingInAListWorksFromTheKeyboard() {
        start()
        val at = { title: String -> until("the keyboard is at \"$title\"") { compose.onAllNodes(isFocused() and hasText(title)).fetchSemanticsNodes().isNotEmpty() } }
        see("A long article")
        press(KEYCODE_J)
        at("A long article")
        press(KEYCODE_DPAD_DOWN, KEYCODE_J)
        at(COFFEE)
        press(KEYCODE_E)
        see("Archived.")
        at(SLOW)
        press(KEYCODE_Z)
        see("Undone.")
        press(KEYCODE_K)
        at(COFFEE)
        press(KEYCODE_ENTER)
        reading(COFFEE)
        press(KEYCODE_U)
        gone("Close the article")
        at(COFFEE)
        press(KEYCODE_G, KEYCODE_L)
        until("this is Later") { compose.onAllNodes(isSelected() and hasText("Later")).fetchSemanticsNodes().isNotEmpty() }
        press(KEYCODE_SLASH)
        until("a field has the focus") { compose.onAllNodes(hasSetTextAction() and isFocused()).fetchSemanticsNodes().isNotEmpty() }
        press(KEYCODE_J, KEYCODE_E)
        until("letters are letters again") { compose.onAllNodes(hasSetTextAction() and hasText("je")).fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun findsArticleTextOfflineFromTheMenuAndKeyboard() {
        size("320x680", 1.25f)
        start()
        tap(COFFEE)
        val open = reading(COFFEE)
        val original = open.string("document.getElementById('body').innerHTML")
        val total = open.number("document.getElementById('body').textContent.match(/basket/gi).length").toInt()
        assertTrue(total > 1)
        server.way(Way.REFUSE)
        try {
            tap("More actions")
            tap("Find in article")
            val field = hasSetTextAction() and hasContentDescription("Find in article")
            until("find is ready") { compose.onAllNodes(field and isFocused()).fetchSemanticsNodes().isNotEmpty() }
            compose.onNode(field).performTextReplacement("Basket")
            see("1 of $total")
            press(KEYCODE_ENTER)
            see("2 of $total")
            tap("Previous match")
            see("1 of $total")
            tap("Previous match")
            see("$total of $total")
            tap("Next match")
            see("1 of $total")
            compose.onNode(field).performTextReplacement("a completely different drink")
            see("No matches")
            tap("Close find")
            gone("Close find")
            press(KEYCODE_F)
            until("find takes the keys") { compose.onAllNodes(field and isFocused()).fetchSemanticsNodes().isNotEmpty() }
            press(KEYCODE_J, KEYCODE_E)
            until("letters do not change articles") { compose.onAllNodes(field and hasText("je")).fetchSemanticsNodes().isNotEmpty() }
            press(KEYCODE_ESCAPE)
            gone("Close find")
            assertEquals(original, reading(COFFEE).string("document.getElementById('body').innerHTML"))
        } finally {
            server.way(Way.OPEN)
        }
    }

    @Test fun readsAndHighlightsFromTheKeyboard() {
        start()
        tap(COFFEE)
        val open = reading(COFFEE)
        // Android takes the first arrow after a touch for itself, to give something the focus.
        press(KEYCODE_DPAD_DOWN, KEYCODE_DPAD_DOWN)
        until("the keyboard is at a paragraph") { open.number("document.querySelectorAll('[data-focused-block]').length") == 1.0 }
        val paragraph = open.string("document.querySelector('[data-focused-block]').textContent")
        press(KEYCODE_H)
        onServer("the paragraph is highlighted") { (_, highlights) -> highlights.values.any { it.quote == paragraph } }
        until("it is painted") { open.string("[...document.querySelectorAll('mark')].map((m) => m.textContent).join('')").contains(paragraph.take(12)) }
        press(KEYCODE_H)
        see("Highlight removed.")
        onServer("the highlight is gone") { (_, highlights) -> highlights.values.none { it.quote == paragraph } }
        press(KEYCODE_J)
        reading(SLOW)
    }

    private fun unfold() {
        device.executeShellCommand("cmd device_state state reset")
        Thread.sleep(1_500)
        device.wakeUp()
        device.executeShellCommand("wm dismiss-keyguard")
        device.waitForIdle()
    }

    // The hinge can be off center in window coordinates, especially after rotation.
    private fun hinge(orientation: FoldingFeature.Orientation): android.graphics.Rect {
        lateinit var activity: MainActivity
        scenario!!.onActivity { activity = it }
        return runBlocking {
            withTimeout(20_000) {
                WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity).mapNotNull { layout ->
                    layout.displayFeatures.filterIsInstance<FoldingFeature>()
                        .firstOrNull { it.isSeparating && it.orientation == orientation }?.bounds
                }.first()
            }
        }
    }

    private fun halfOpen(work: () -> Unit) {
        assumeTrue("this device folds", "HALF_OPENED" in device.executeShellCommand("cmd device_state print-states"))
        try {
            device.executeShellCommand("cmd device_state state $HALF_OPEN")
            work()
        } finally {
            device.setOrientationNatural()
            device.unfreezeRotation()
            unfold()
        }
    }

    @Test fun halfOpenLikeABookEachPageHasItsSide() = halfOpen {
        start()
        app.prefs.change { it.copy(beside = false) }
        tap(COFFEE)
        reading(COFFEE)
        val fold = hinge(FoldingFeature.Orientation.VERTICAL)
        until("the list ends before the fold and the article starts after it") {
            val list = compose.onAllNodes(hasText(SLOW)).fetchSemanticsNodes().firstOrNull()?.boundsInWindow ?: return@until false
            val article = IntArray(2).also { page().getLocationInWindow(it) }[0]
            list.right < fold.left && article > fold.right && article < fold.right + 60 * density / 160
        }
    }

    @Test fun halfOpenLikeALaptopTheTextIsAboveTheFold() = halfOpen {
        start()
        tap(COFFEE)
        val open = reading(COFFEE)
        device.setOrientationLeft()
        val fold = hinge(FoldingFeature.Orientation.HORIZONTAL)
        until("the article ends at the fold $fold and its highlights are below") {
            val marks = compose.onAllNodes(hasText("two streams from one basket")).fetchSemanticsNodes().firstOrNull()?.boundsInWindow ?: return@until false
            val bottom = IntArray(2).also { open.getLocationInWindow(it) }[1] + open.height
            open === page() && bottom in fold.top - 40..fold.top && marks.top > fold.bottom
        }
        see("Archive")
    }

    @Test fun highlightsWithAColorANoteAndATag() {
        start()
        tap(COFFEE)
        val quote = "a barista can read the whole preparation"
        reading(COFFEE).select(quote)
        tap("Highlight blue")
        onServer("the highlight is there") { (_, highlights) -> highlights.values.any { it.quote == quote && it.color == Ink.BLUE } }
        until("it is painted") { page().number("document.querySelectorAll('mark[data-ink=blue]').length") > 0 }
        page().string("[...document.querySelectorAll('mark')].find(m => m.textContent === ${WireJson.encodeToString(quote)}).click(), 'ok'")
        type("Note", "Look at the streams.")
        type("Add a tag", "Brew Notes")
        tap("pink")
        tap("Done")
        onServer("the note, the tag and the color are there") { (_, highlights) ->
            val mine = highlights.values.single { it.quote == quote }
            mine.note == "Look at the streams." && mine.tags == listOf("brew-notes") && mine.color == Ink.PINK
        }
        gone("Done")
        page().string("[...document.querySelectorAll('mark')].find(m => m.textContent === ${WireJson.encodeToString(quote)}).click(), 'ok'")
        tap("Delete")
        see("Highlight deleted.")
        onServer("it is gone") { (_, highlights) -> highlights.values.none { it.quote == quote } }
    }

    @Test fun undoingAnOfflineDeletionKeepsTheNoteTypedInTheEditor() {
        start()
        tap(COFFEE)
        val quote = "a barista can read the whole preparation"
        reading(COFFEE).select(quote)
        tap("Highlight blue")
        onServer("the highlight arrived") { (_, highlights) -> highlights.values.any { it.quote == quote } }
        val original = runBlocking { session.library() }.second.values.single { it.quote == quote }
        server.way(Way.REFUSE)
        until("the saved highlight is painted") { page().number("document.querySelectorAll('mark[data-ink=blue]').length") > 0 }
        page().string("[...document.querySelectorAll('mark')].find(m => m.textContent === ${WireJson.encodeToString(quote)}).click(), 'ok'")
        type("Note", "Look at the streams.")
        tap("Delete")
        see("Highlight deleted.")
        tap("Undo")
        see("Undone.")
        val restored = runBlocking { session.library() }.second.values.single { it.quote == quote }
        assertTrue(restored.id != original.id)
        assertEquals(original.copy(id = restored.id, note = "Look at the streams."), restored)
        server.way(Way.OPEN)
        runBlocking { session.sync() }
        onServer("only the restored highlight remains") { (_, highlights) ->
            highlights.values.filter { it.quote == quote } == listOf(restored)
        }
    }

    @Test fun everythingWorksOfflineAndIsSentLater() {
        start()
        runBlocking { eventually("the articles are stored") { session.offline.stored() >= 5 } }
        server.way(Way.REFUSE)
        see(COFFEE).touch()
        val quote = "The streams start dark and thick"
        reading(COFFEE).select(quote)
        tap("Highlight yellow")
        until("it is painted") { page().number("[...document.querySelectorAll('mark')].filter(m => m.textContent === ${WireJson.encodeToString(quote)}).length") > 0 }
        tap("Read later")
        see("Saved for later.")
        until("it says that the device is offline") { session.status.value.phase == Phase.OFFLINE }
        server.way(Way.OPEN)
        runBlocking { session.sync() }
        onServer("both changes arrived") { (documents, highlights) ->
            documents.values.single { it.title == COFFEE }.location == Location.LATER && highlights.values.any { it.quote == quote }
        }
    }

    /** The quotes in the order in which the review of a new library shows them. */
    private fun quotes() = runBlocking { session.library() }.second.values.sortedBy { it.id }.let { all -> reviewOf(all, midnight()).list.map { it.quote } }
    private fun midnight() = LocalDate.now().atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()
    /** What was looked at, as the server has it. */
    private fun Library.reviewed() = second.values.filter { it.reviewedAt != null }.sortedBy { it.reviewedAt }.map { it.quote }

    private fun startReview(due: Int = 5) {
        go("Highlights")
        tap("Review $due today")
        see("Daily review")
    }

    @Test fun aSourceTitleChangeReachesTheOpenReviewWithoutAdvancingIt() {
        start()
        val current = runBlocking {
            session.sync()
            val (documents, marks) = session.library()
            val first = reviewOf(marks.values.toList(), midnight()).list.first()
            first to documents.getValue(first.documentId)
        }
        startReview()
        val (mark, doc) = current
        see(mark.quote)
        see(doc.title)
        val revised = doc.copy(title = "A more specific title")
        runBlocking { Writes(session.db).applyServer(listOf(Change.Doc(revised))) }
        see(revised.title)
        see(mark.quote)
        see("1 of 5")
        assertTrue(runBlocking { session.library().reviewed().isEmpty() })
    }

    @Test fun fiveHighlightsADayComeUpOneByOneAndThenTheDayIsDone() {
        start()
        val five = quotes()
        startReview()
        for ((i, quote) in five.withIndex()) {
            see("${i + 1} of 5")
            see(quote)
            tap(if (i < 4) "Next" else "Finish")
        }
        see("That was today’s review")
        see("You looked at 5 highlights. Others come up tomorrow.")
        onServer("all five were looked at, in their order") { it.reviewed() == five }
        go("Highlights")
        tap("Reviewed today")
        tap("Review 5 more")
        see("6 of 10")
        assertTrue(five.none { shows(it) })
        device.pressBack()
        see("Reviewed today")
        device.pressBack()
        see(COFFEE)
    }

    @Test fun theWayBackFromAnArticleLeadsToTheSameHighlight() {
        size("475x751")
        start()
        val five = quotes()
        startReview()
        tap("Next")
        see(five[1])
        tap("Previous highlight")
        see(five[0])
        see("1 of 5")
        val title = runBlocking { session.library() }.let { (documents, highlights) -> documents.getValue(highlights.values.single { it.quote == five[0] }.documentId).title }
        tap(title)
        reading(title)
        device.pressBack()
        see(five[0])
        scenario!!.recreate()
        see("1 of 5")
        see(five[0])
        tap("Next")
        see(five[1])
        onServer("going back is not looking again") { it.reviewed() == five.take(1) }
    }

    @Test fun deletingTheOpenPassageElsewhereKeepsItsDraftAndLeavesTheNextReviewUsable() {
        start()
        val (documents, highlights) = runBlocking { session.library() }
        val first = reviewOf(highlights.values.toList(), midnight()).list.first()
        val text = "Bring a notebook."
        startReview()
        tap("Edit highlight")
        type("Note", text)
        runBlocking {
            assertEquals(text, session.drafts.of(first.id)?.to)
            Op.DeleteMark(first.id).send(session.api).data
            session.sync()
        }
        gone("Done")
        tap("Copy the note")
        gone("Copy the note")
        tap("Next")
        see("2 of 5")
        scenario!!.recreate()
        runBlocking {
            val copy = session.db.meta().valuesLike(doppio.android.store.Library.RECOVERED + "%").single()
            assertEquals(
                RecoveredHighlight(documents.getValue(first.documentId).title, first.quote, text, first.color, first.tags),
                Json.decodeFromString<RecoveredHighlight>(copy),
            )
            assertNull(session.drafts.of(first.id))
            session.sync()
        }
        onServer("the deleted passage stays deleted") { first.id !in it.second }
    }

    @Test fun aHighlightIsEditedInTheReviewAndADeletedOneMakesRoomForAnother() {
        start()
        val five = quotes()
        startReview()
        tap("Edit highlight")
        type("Note", "Still true.")
        tap("Done")
        see("Still true.")
        tap("Edit highlight")
        tap("Delete")
        see("Highlight deleted.")
        gone(five[0])
        see(quotes().first())
        see("1 of 5")
        onServer("it is gone, and nothing was looked at") { library -> library.reviewed().isEmpty() && library.second.values.none { it.quote == five[0] } }
    }

    @Test fun aReviewWithoutAConnectionIsKeptAndSentLater() {
        start()
        val five = quotes()
        startReview()
        see(five[0])
        server.way(Way.REFUSE)
        tap("Regular rotation")
        tap("In 7 days")
        scenario!!.recreate()
        see("In 7 days")
        for (quote in five.drop(1)) {
            tap("Next")
            see(quote)
            see("Regular rotation")
        }
        scenario!!.recreate()
        see("5 of 5")
        tap("Finish")
        see("That was today’s review")
        server.way(Way.OPEN)
        runBlocking { session.sync() }
        onServer("the review arrived") { it.reviewed() == five }
        onServer("only the first passage has a scheduled review") { library ->
            library.second.values.filter { it.reviewIntervalDays != null }.singleOrNull()?.let {
                it.quote == five.first() && it.reviewIntervalDays == 7
            } == true
        }
    }

    @Test fun theReviewWorksFromTheKeyboard() {
        size("932x704")
        start()
        val five = quotes()
        press(KEYCODE_G, KEYCODE_R)
        see(five[0])
        press(KEYCODE_J)
        see(five[1])
        press(KEYCODE_SPACE)
        see(five[2])
        press(KEYCODE_K)
        see("2 of 5")
        see(five[1])
        press(KEYCODE_N)
        until("the note has the focus") { compose.onAllNodes(hasSetTextAction() and isFocused() and hasText("Note")).fetchSemanticsNodes().isNotEmpty() }
        tap("Done")
        gone("Done")
        press(KEYCODE_O)
        page()
        see(five[1])
        press(KEYCODE_U)
        gone("Appearance")
        press(KEYCODE_SPACE)
        see(five[2])
    }

    @Test fun nextStaysUnderTheThumb() {
        size("475x751")
        start()
        startReview()
        val at = { see("Next").fetchSemanticsNode().positionOnScreen }
        val before = at()
        tap("Next")
        see("2 of 5")
        val until = System.currentTimeMillis() + 2_000
        while (System.currentTimeMillis() < until) {
            compose.waitForIdle()
            assertEquals(before, at())
        }
        onServer("it was sent") { it.reviewed().size == 1 }
    }

    @Test fun aNewDayBeginsAtMidnight() {
        start()
        runBlocking {
            for ((i, id) in session.library().second.keys.sorted().withIndex()) {
                val at = if (i == 0) midnight() else midnight() - 1
                Op.PatchMark(id, PatchHighlight(at, reviewedAt = at)).send(session.api).data
            }
            session.sync()
        }
        startReview(due = 4)
        see("2 of 5")
    }

    @Test fun withoutHighlightsThereIsNothingToReview() {
        start { server.forgetHighlights() }
        go("Highlights")
        see("0 highlights")
        assertTrue(!shows("Review 0 today") && !shows("Reviewed today"))
        press(KEYCODE_G, KEYCODE_R)
        until("it says so") { compose.onAllNodes(hasText("There is nothing to review yet.", substring = true)).fetchSemanticsNodes().isNotEmpty() }
        tap("Go to the inbox")
        see(COFFEE)
    }

    @Test fun changingAFeedFolderLeavesAnotherDevicesRenameIntact() {
        start()
        val feed = runBlocking { server.libraryOf(session.token).third.values.first { it.name == "The Circuit" } }
        go("Settings")
        see("Edit The Circuit").touch()
        type("Folder", "Reading")
        runBlocking {
            Op.PatchFeed(feed.id, PatchSubscription(title = "Different name")).send(session.api).data
            session.sync()
        }
        see("Edit Different name")
        tap("Save")
        onServer("the new folder was sent") { (_, _, feeds) -> feeds[feed.id]?.folder == "Reading" }
        assertEquals("Different name", runBlocking { server.libraryOf(session.token).third.getValue(feed.id).title })
        see("Edit Different name").touch()
        type("Different name", "Changed here")
        runBlocking {
            Op.PatchFeed(feed.id, PatchSubscription(folder = "News")).send(session.api).data
            session.sync()
        }
        until("the untouched folder follows sync") { compose.onAllNodes(hasSetTextAction() and hasText("News")).fetchSemanticsNodes().isNotEmpty() }
        tap("Save")
        onServer("only the edited name changed") { (_, _, feeds) -> feeds[feed.id]?.let { it.title == "Changed here" && it.folder == "News" } == true }
    }

    @Test fun followsEditsAndUnfollowsAFeed() {
        start()
        onServer("the feed has a name") { (_, _, feeds) -> feeds.values.any { it.name == "The Circuit" } }
        val feed = runBlocking {
            server.libraryOf(session.token).third.values.first { it.name == "The Circuit" }
        }
        go("Settings")
        see("Edit The Circuit").touch()
        type("The Circuit", "Circuits")
        type("Folder", "Tech")
        tap("Save")
        onServer("the name and folder changed") { (_, _, feeds) -> feeds[feed.id]!!.let { it.title == "Circuits" && it.folder == "Tech" } }
        see("Edit Circuits").touch()
        tap("Unfollow")
        tap("Unfollow Circuits")
        see("Unfollowed Circuits.")
        onServer("the feed is gone") { (_, _, feeds) -> feed.id !in feeds }
        type("Site or feed address", feed.siteUrl!!)
        tap("Find feeds")
        tap("Follow")
        onServer("it is followed again") { (_, _, feeds) -> feeds.values.any { it.feedUrl == feed.feedUrl } }
    }

    @Test fun readsABookAndKeepsThePlaceInIt() {
        start { server.giveFiles() }
        tap("The Mill at the Bend")
        val page = reading("The Mill at the Bend")
        until("the note is there") { page.string("String([...document.querySelectorAll('#body a')].length)") != "0" }
        page.string("[...document.querySelectorAll('#body h1, #body h2, #body h3')].find(h => h.textContent === 'Chapter 3').scrollIntoView(), 'ok'")
        val length = page.number("document.getElementById('body').textContent.length")
        val chapter = page.number("document.getElementById('body').textContent.indexOf('Chapter 3')") / length
        var stored = 0.0
        onServer("a place is stored") { (documents) ->
            stored = documents.values.single { it.title == "The Mill at the Bend" }.progress
            stored > 0
        }
        assertEquals("the place is that of the chapter in the text", chapter, stored, 0.06)
        device.pressBack()
        tap("The Mill at the Bend")
        until("it opens there again") { kotlin.math.abs(reading("The Mill at the Bend").eyeOffset() / length - stored) < 0.005 }
    }

    private val harbor = "The Harbor Clock: A History of Keeping Time by Water, Wind and Bell"

    /** From the top down, what is on screen of these. */
    private fun order(vararg texts: String) = texts.sortedBy { compose.onAllNodes(hasText(it)).onFirst().fetchSemanticsNode().positionOnScreen.y }

    @Test fun showsABookFromKindleAsItsHighlightsAndEditsThem() {
        size("475x751")
        start { server.forgetHighlights(); server.giveBooks() }
        go("Archive")
        see("Archive")
        until("the list is there") { runBlocking { session.library() }.first.values.any { it.title == harbor } }
        assertTrue("a book is not something to read", !shows(harbor) && !shows("Small Gears"))
        go("Highlights")
        see("Ingrid Vale")
        see("Location 28")
        val (first, second, note) = listOf(
            "A town without a clock is not a town without time. It only has to agree on it out loud.",
            "The bell was rung by whoever stood nearest, and so the hour belonged to nobody.",
            "Compare with the chapter on tides. The argument is the same one, turned around.",
        )
        tap(harbor)
        see("5 highlights from Kindle").assertIsDisplayed()
        see("Good opening for the talk.")
        assertEquals(listOf(first, second), order(second, first))
        tap(second)
        type("Note", "the commons, again")
        tap("Done")
        onServer("the note is there") { (_, highlights) -> highlights.values.single { it.quote == second }.note == "the commons, again" }
        see("the commons, again")
        tap("Add a tag")
        see("Book tags")
        type("Add a tag", "clocks")
        tap("Add this tag")
        onServer("the tag is there") { (documents) -> documents.values.single { it.title == harbor }.tags == listOf("clocks") }
        device.pressBack()
        see("Tags: clocks. Edit")
        device.pressBack()

        val far = "What we call precision is mostly a promise that someone else is looking at the same dial."
        compose.onNode(hasScrollToKeyAction()).performScrollToNode(hasText(far, substring = true))
        compose.onAllNodes(hasText(far, substring = true)).onFirst().touch()
        see("Location 3,034").assertIsDisplayed()
        see(note).assertIsDisplayed()
        see("Back to the list")
        assertTrue("a book is in no list that it could leave", !shows("Read later") && !shows("Mark as unseen"))
    }

    /** The second book among the highlights, further down than the screen goes. */
    private fun openSmallGears() {
        until("the book is in the list") { runCatching { compose.onNode(hasScrollToKeyAction()).performScrollToNode(hasText("Small Gears")) }.isSuccess }
        tap("Small Gears")
    }

    @Test fun deletesABookFromKindleForGood() {
        start { server.giveBooks() }
        go("Highlights")
        openSmallGears()
        see("2 highlights from Kindle")
        tap("More actions")
        assertTrue(!shows("Mark as seen") && !shows("Mark as unseen"))
        tap("Delete book")
        see("The 2 highlights you made in it go too. This cannot be undone, and the book will not come again from Kindle.")
        tap("Delete")
        see("Deleted.")
        onServer("only the other book is left") { (documents) -> documents.values.mapNotNull { it.author }.let { "Ingrid Vale" in it && "Tomas Reyn" !in it } }
        gone("Small Gears")
    }

    @Test fun aBookFromKindleWorksFromTheKeyboard() {
        start { server.forgetHighlights(); server.giveBooks() }
        go("Highlights")
        openSmallGears()
        see("2 highlights from Kindle")
        press(KEYCODE_E, KEYCODE_L, KEYCODE_U)
        gone("2 highlights from Kindle")
        assertEquals("it is where it was", Location.ARCHIVE, runBlocking { session.library() }.first.values.single { it.title == "Small Gears" }.location)
        assertTrue(!shows("Saved for later.") && !shows("Archived."))
        openSmallGears()
        see("2 highlights from Kindle")
        val oil = "Oil is patience, sold by the can."
        until("the arrows reach the last highlight") {
            compose.onAllNodes(isFocused() and hasText(oil)).fetchSemanticsNodes().isNotEmpty().also { if (!it) press(KEYCODE_DPAD_DOWN) }
        }
        press(KEYCODE_ENTER)
        see("Done")
        device.pressBack()
        gone("Done")
        press(KEYCODE_FORWARD_DEL)
        see("Delete “Small Gears”?")
    }

    @Test fun aNoteFromKindleWithoutAQuoteComesUpInTheReview() {
        start { server.forgetHighlights(); server.giveBooks(); server.forgetHighlights("quote != ''") }
        val note = "Compare with the chapter on tides. The argument is the same one, turned around."
        startReview(1)
        see(note)
        see("Ingrid Vale")
        tap(harbor)
        see("1 highlight from Kindle")
        see("Location 407")
        assertTrue("no empty text anywhere", compose.onAllNodes(hasText("")).fetchSemanticsNodes().isEmpty())
        see(if (shows("Back to the list")) "Back to the list" else "Close the book").touch()
        tap("Finish")
        see("You looked at 1 highlight. You have seen everything you kept.")
    }

    @Test fun findsABookFromKindleByItsAuthorAndAPassage() {
        start { server.giveBooks() }
        go("Search")
        type("Articles and highlights", "reyn")
        see("Small Gears")
        type("reyn", "patience")
        see("Small Gears").touch()
        see("2 highlights from Kindle")
        see("Oil is patience, sold by the can.").assertIsDisplayed()
    }

    @Test fun aBookFromKindleFitsEverySize() {
        start { server.forgetHighlights(); server.giveBooks() }
        go("Highlights")
        tap(harbor)
        see("5 highlights from Kindle")
        for ((dp, font) in listOf("475x751" to 1f, "932x704" to 1f, "915x412" to 1f, "360x400" to 1f, "412x915" to 2f)) {
            size(dp, font)
            Thread.sleep(700)
            see("5 highlights from Kindle")
            audit("a book at $dp, font $font")
        }
    }

    @Test fun saysWhatIsWrongWithAFile() {
        start { server.giveFiles(); server.spoil("Reading Pages in Order") }
        tapTitle("scan")
        until("a scan has no text") { "This PDF is a scan." in notice() }
        device.pressBack()
        tapTitle("Reading Pages in Order")
        until("the file could not be read") { "The file could not be read" in notice() }
        assertEquals("a file has no page to open", "Try again", page().string("[...document.querySelectorAll('#notice button')].map(b => b.textContent).join()"))
        assertTrue(!shows("Open original"))
    }

    @Test fun readsANewsletterAndStopsShowingItsSender() {
        start { server.giveNewsletter() }
        go("Feed")
        tap("Water first")
        assertEquals("Most of a cup is water.", reading("Water first").string("document.getElementById('body').textContent.trim()"))
        device.pressBack()
        go("Settings")
        see("news@kettle.example")
        see("Edit Kettle").touch()
        tap("Stop showing")
        tap("Stop showing Kettle")
        see("Doppio no longer shows Kettle. You can bring it back in the web app, under Settings, Newsletters.")
        onServer("the sender is gone") { (_, _, feeds) -> feeds.values.none { it.name == "Kettle" } }
    }

    /** The place may be on the bar, on the rail or behind "More". */
    private fun go(place: String) {
        // The keyboard of the search may slide in just under the tap.
        repeat(3) { if (!shows(place)) tap("More") }
        tap(place)
        gone("Close sheet")
    }

    @Test fun savesWhatAnotherAppShares() {
        val share = Intent(server.context, MainActivity::class.java).setAction(Intent.ACTION_SEND).setType("text/plain")
            .putExtra(Intent.EXTRA_SUBJECT, "Shared from elsewhere").putExtra(Intent.EXTRA_TEXT, "Read this: ${server.site.url}/home/shared")
        start(share)
        see("Shared from elsewhere")
        tap("Save for later")
        tap("Go there")
        see("Later").assertIsDisplayed()
        onServer("the page is saved") { (documents) -> documents.values.any { it.url == "${server.site.url}/home/shared" && it.location == Location.LATER } }
    }

    /** Every message from here on, also if it is gone a moment later. */
    private fun hearing(): () -> Set<String> {
        val heard = java.util.Collections.synchronizedSet(mutableSetOf<String>())
        val job = session.scope.launch { session.messages.shown.collect { all -> heard += all.map { it.text } } }
        return { job.cancel(); heard }
    }

    private fun askInList(title: String) {
        see(title).performTouchInput { longClick() }
        tap("Delete")
        see("Delete “$title”?")
    }

    @Test fun deletesAnArticleAndItsHighlightsFromTheListOnlyAfterAYes() {
        start()
        val quotes = server.site.saved.single { it.title == COFFEE }.quotes
        assertTrue(quotes.isNotEmpty())
        askInList(COFFEE)
        see(if (quotes.size == 1) "The highlight you made in it goes too. This cannot be undone." else "The ${quotes.size} highlights you made in it go too. This cannot be undone.")
        tap("Cancel")
        gone("Delete “$COFFEE”?")
        see(COFFEE)
        askInList(COFFEE)
        tap("Delete")
        see("Deleted.")
        gone(COFFEE)
        assertTrue("there is no way back", !shows("Undo"))
        onServer("it is gone with its highlights") { (documents, highlights) ->
            documents.values.none { it.title == COFFEE } && highlights.values.none { it.quote in quotes }
        }
        see(SLOW)
    }

    @Test fun deletesTheArticleThatIsReadAndLeavesWithoutAComplaint() {
        start()
        see(COFFEE).touch()
        reading(COFFEE)
        onServer("the article is seen") { (documents) -> documents.values.single { it.title == COFFEE }.seen }
        val heard = hearing()
        page().string("scrollTo(0, 600), 'ok'")
        gone("More actions")
        page().string("scrollTo(0, 500), 'ok'")
        tap("More actions")
        see("Mark as unseen")
        tap("Delete")
        see("Delete “$COFFEE”?")
        tap("Delete")
        gone("Delete “$COFFEE”?")
        see("Deleted.")
        onServer("it is gone") { (documents) -> documents.values.none { it.title == COFFEE } }
        Thread.sleep(2_000)
        runBlocking { session.sync() }
        assertEquals(setOf("Deleted."), heard())
        assertTrue(!shows("Go back"))
    }

    @Test fun deletesFromTheKeyboardAndGoesOnWithTheNext() {
        start()
        val at = { title: String -> until("the keyboard is at \"$title\"") { compose.onAllNodes(isFocused() and hasText(title)).fetchSemanticsNodes().isNotEmpty() } }
        see("A long article")
        press(KEYCODE_J)
        at("A long article")
        press(KEYCODE_E)
        see("Archived.")
        press(KEYCODE_J)
        at(COFFEE)
        press(KEYCODE_FORWARD_DEL)
        at("Delete")
        press(KEYCODE_ENTER)
        gone(COFFEE)
        at(SLOW)
        press(KEYCODE_Z)
        see("Nothing to undo.")
    }

    @Test fun aDeletionWithoutAConnectionIsKeptFromSearchAndSentLater() {
        start()
        runBlocking { eventually("the articles are stored") { session.offline.stored() >= 5 } }
        go("Search")
        type("Articles and highlights", "portafilter")
        see(COFFEE).touch()
        reading(COFFEE)
        server.way(Way.REFUSE)
        tap("More actions")
        tap("Delete")
        see("Delete “$COFFEE”?")
        tap("Delete")
        see("Nothing matches portafilter. Try fewer words, or the start of a word.")
        assertTrue(!shows(COFFEE))
        server.way(Way.OPEN)
        runBlocking { session.sync() }
        onServer("the deletion arrived") { (documents) -> documents.values.none { it.title == COFFEE } }
    }

    @Test fun offlineSearchShowsTheMatchingTagAndKeepsWholeCharactersAtTheEdgeOfANote() {
        start()
        val note = "前🦉" + "木".repeat(69) + "針" + "川".repeat(138) + "🔖後"
        runBlocking {
            val article = session.db.documents().all().single { it.title == COFFEE }
            server.way(Way.REFUSE)
            val mark = session.mutations.createHighlight(article.id, "The portafilter holds", null, Ink.BLUE, note)
            session.mutations.editHighlight(mark, tags = TagChange(emptyList(), listOf("windswept")))
        }
        go("Search")
        type("Articles and highlights", "windswept")
        see("Highlight")
        until("the preview shows the matching tag") {
            compose.onAllNodes(hasText("windswept") and hasText("Highlight")).fetchSemanticsNodes().isNotEmpty()
        }
        type("windswept", "針")
        see("…" + note.drop(1).dropLast(1) + "…")
    }

    @Test fun searchFiltersApplyToServerResultsAndOfflineNotes() {
        size("360x800", 1.25f)
        start()
        runBlocking {
            val article = session.db.documents().all().single { it.title == COFFEE }
            session.mutations.createHighlight(article.id, "The portafilter holds", null, Ink.BLUE, "Basket size")
            session.sync()
        }
        go("Search")
        fun choose(scope: String) = compose.onNode(hasText(scope) and hasAnyAncestor(hasContentDescription("Search in"))).touch()
        choose("Articles")
        type("Articles and highlights", "portafilter")
        see(COFFEE)
        assertTrue(!shows("Highlight"))
        choose("Highlights")
        see("Highlight")
        see("The portafilter holds")
        server.way(Way.REFUSE)
        type("portafilter", "basket size")
        see("You are offline. Searching articles, downloaded text, highlights and notes on this device.")
        see("Basket size")
        see(COFFEE)
        choose("Articles")
        see("Nothing matches basket size. Try fewer words, or the start of a word.")
        choose("All")
        see("Basket size").touch()
        reading(COFFEE)
    }

    @Test fun aFilteredOfflineSelectionCanBeTaggedArchivedAndUndoneWithoutTouchingHiddenArticles() {
        size("360x800", 1.25f)
        start()
        val (first, middle, last) = runBlocking {
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            val docs = session.db.documents().at(Location.INBOX).first().take(3)
            for (doc in listOf(docs.first(), docs.last())) {
                session.mutations.setDocumentTags(doc.id, TagChange(doc.tags, doc.tags + "train trip"))
            }
            docs
        }
        tap("Filter articles")
        val words = "Words in title, author, excerpt or tags"
        type(words, "train trip")
        compose.onNode(hasSetTextAction() and hasText(words)).performImeAction()
        gone(middle.title)
        fun choose() {
            see(first.title).performTouchInput { longClick() }
            tap("Select articles")
            see("1 selected")
            tap("Select all")
            see("2 selected")
            gone(middle.title)
            tap("Choose action")
        }
        choose()
        type("New tag", "seaside")
        tap("Add tag")
        see("Tagged 2 articles.")
        fun local() = runBlocking { session.db.documents().get(listOf(first.id, middle.id, last.id)).associateBy { it.id } }
        assertEquals(setOf(first.id, last.id), local().values.filter { "seaside" in it.tags }.map { it.id }.toSet())
        choose()
        tap("Archive")
        see("Archived 2 articles.")
        gone(last.title)
        assertEquals(listOf(middle.id), local().values.filter { it.location == Location.INBOX }.map { it.id })
        tap("Undo")
        see(last.title)
        tap("Clear filter")
        see(middle.title)
        assertEquals(middle, local()[middle.id])
        for (doc in listOf(first, last)) {
            assertEquals(doc.copy(tags = doc.tags + "train trip" + "seaside"), local()[doc.id])
        }
        server.way(Way.OPEN)
        runBlocking { session.engine.cycleFully() }
        onServer("the two articles and their original seen states survived reconnect") { (docs) ->
            listOf(first, last).all { doc ->
                docs[doc.id]?.let { "seaside" in it.tags && it.location == Location.INBOX && it.seen == doc.seen } == true
            } && docs[middle.id] == middle
        }
    }

    @Test fun matchingHeadlinesStayTogetherOfflineWithGroupUndoAndReaderNavigation() {
        size("390x844")
        start()
        val title = "How the new train service will change the north coast"
        val other = "The fisheries reopen"
        runBlocking {
            for (source in listOf("Harbor", "Times", "Star")) session.mutations.follow("${server.site.url}/story/$source")
            session.engine.cycleFully()
            server.way(Way.REFUSE)
        }
        go("Feed")
        see(title)
        see("1 of 2 feeds")
        see("2 of 2 feeds")
        see(title).performTouchInput { longClick() }
        tap("Mark both matches as seen")
        gone(title)
        gone(title.uppercase())
        see(other)
        tap("Undo")
        see("2 of 2 feeds")
        tap(title)
        reading(title)
        scenario!!.recreate()
        reading(title)
        tap("Next article")
        reading(title.uppercase())
        tap("Next article")
        reading(other)
    }

    @Test fun articleFiltersUsePendingTagsAndKeepOfflineNavigationInsideTheResults() {
        size("360x800", 1.25f)
        start()
        val (first, middle, last) = runBlocking {
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            val docs = session.db.documents().at(Location.INBOX).first().take(3)
            for (doc in listOf(docs.first(), docs.last())) {
                session.mutations.setDocumentTags(doc.id, TagChange(doc.tags, doc.tags + "Café route"))
            }
            docs
        }
        tap("Filter articles")
        type("Words in title, author, excerpt or tags", "CAFE route")
        tap("PDFs")
        tap("Apply filters")
        see("No articles match these filters.")
        tap("Filter articles")
        tap("Articles")
        tap("Downloaded text only")
        tap("Apply filters")
        gone(middle.title)
        tap(first.title)
        reading(first.title)
        scenario!!.recreate()
        reading(first.title)
        tap("Next article")
        reading(last.title)
        tap("Previous article")
        reading(first.title)
        device.pressBack()
        gone(middle.title)
        tap("Clear filter")
        see(middle.title)
        assertEquals(middle.seen, runBlocking { session.db.documents().get(middle.id)?.seen })
    }

    @Test fun anEmptyDownloadsFilterCanBeClearedWithLargeText() {
        size("390x844")
        start()
        runBlocking {
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            session.db.contents().delete(session.db.documents().at(Location.INBOX).first().map { it.id })
        }
        tap("Manage offline pins")
        tap("Show downloaded text only")
        see("No downloaded text in this list.")
        size("320x568", 2f)
        until("the new text size is applied") { server.context.resources.configuration.fontScale == 2f }
        compose.waitForIdle()
        see("No downloaded text in this list.").assertIsDisplayed()
        see("Clear filter").assertIsDisplayed()
        tap("Clear filter")
        gone("Downloaded text only")
        see(COFFEE)
    }

    @Test fun aNewArrivalCanBeShownWhenEveryEarlierArticleIsHiddenByTheFilter() {
        size("390x844")
        start()
        val arrival = runBlocking {
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            session.db.contents().delete(session.db.documents().at(Location.INBOX).first().map { it.id })
            val versions = session.offline.downloads().first().versions
            session.db.documents().at(Location.LATER).first().first { versions[it.id] == it.contentId }
        }
        tap("Manage offline pins")
        tap("Show downloaded text only")
        see("No downloaded text in this list.")
        runBlocking { session.mutations.moveDocument(arrival.id, Location.INBOX) }
        tap("1 new item. Show")
        see(arrival.title)
        gone(COFFEE)
        tap("Clear filter")
        see(COFFEE)
    }

    @Test fun downloadedTextKeepsOfflineNavigationInsideTheAvailableArticles() {
        size("390x844")
        start()
        runBlocking { session.engine.cycleFully() }
        val docs = runBlocking { session.db.documents().at(Location.INBOX).first() }
        val (first, middle, last) = docs.take(3)
        val held = runBlocking {
            val versions = session.offline.downloads().first().versions
            for (doc in docs.take(3)) assertEquals(doc.contentId, versions[doc.id])
            server.way(Way.REFUSE)
            val content = requireNotNull(session.db.contents().get(middle.id))
            session.db.contents().delete(listOf(middle.id))
            session.mutations.pinOffline(middle.id, true)
            content
        }
        tap("Manage offline pins")
        tap("Show downloaded text only")
        see("Downloaded text only")
        gone(middle.title)
        tap(first.title)
        reading(first.title)
        scenario!!.recreate()
        reading(first.title)
        tap("Next article")
        reading(last.title)
        tap("Previous article")
        reading(first.title)
        device.pressBack()
        see("Downloaded text only")
        gone(middle.title)
        runBlocking { session.db.contents().put(held) }
        see(middle.title)
        runBlocking { session.db.contents().put(held.copy(contentId = held.contentId + 1)) }
        gone(middle.title)
        tap("Clear filter")
        see(middle.title)
        assertTrue(runBlocking { middle.id in session.db.pins().ids() })
        assertEquals(middle.seen, runBlocking { session.db.documents().get(middle.id)?.seen })
    }

    @Test fun pinsCanBeChangedAsAGroupOfflineWithoutOpeningOrMarkingArticlesSeen() {
        size("390x844", 1f)
        start()
        runBlocking { session.engine.cycleFully() }
        val before = runBlocking { session.library().first }
        val coffee = before.values.single { it.title == COFFEE }
        val slow = before.values.single { it.title == SLOW }
        val long = before.values.single { it.title == "A long article" }
        server.way(Way.REFUSE)
        runBlocking { session.mutations.pinOffline(coffee.id, true) }
        fun pinned() = runBlocking { session.db.pins().ids().toSet() }
        fun box(title: String, on: Boolean): SemanticsNodeInteraction {
            val match = hasText(title) and (if (on) isOn() else isOff())
            until("the pin for $title is $on") { compose.onAllNodes(match).fetchSemanticsNodes().isNotEmpty() }
            return compose.onNode(match)
        }
        tap("Manage offline pins")
        box(COFFEE, true)
        box(SLOW, false).touch()
        tap("Cancel")
        gone("Save pins")
        assertEquals(setOf(coffee.id), pinned())
        tap("Manage offline pins")
        tap("Pin all")
        box(SLOW, true)
        box(long.title, true)
        scenario!!.recreate()
        box(SLOW, true)
        tap("Save pins")
        gone("Save pins")
        assertTrue(pinned().containsAll(listOf(coffee.id, slow.id, long.id)))
        tap("Manage offline pins")
        box(SLOW, true).touch()
        tap("Save pins")
        gone("Save pins")
        assertTrue(coffee.id in pinned() && long.id in pinned() && slow.id !in pinned())
        assertEquals(before.mapValues { it.value.seen }, runBlocking { session.library().first.mapValues { it.value.seen } })
        assertTrue(runBlocking { session.queued().isEmpty() })
    }

    @Test fun pinFirstFiftySurvivesLargeTextAndKeepsAnExistingPinOutsideTheSelection() {
        size("390x844")
        start()
        val batch = runBlocking {
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            val original = session.library().first.values.single { it.title == COFFEE }
            val at = System.currentTimeMillis()
            List(72) { i ->
                original.copy(id = doppio.android.text.uuidv7(), title = "Walk $i", location = Location.ARCHIVE, sortAt = at + 72 - i)
            }.also { docs ->
                session.db.documents().put(docs)
                session.mutations.pinOffline(docs.last().id, true)
            }
        }
        go("Archive")
        see("Walk 0")
        tap("Manage offline pins")
        tap("Pin first 50")
        fun checked() = compose.onAllNodes(hasText("Walk 0") and isOn()).fetchSemanticsNodes().isNotEmpty()
        until("the first article is checked") { checked() }
        size("320x568", 2f)
        until("large type is applied") { server.context.resources.configuration.fontScale == 2f }
        compose.waitForIdle()
        until("the selection is still checked") { checked() }
        tap("Save pins")
        gone("Save pins")
        assertEquals((batch.take(50) + batch.last()).map { it.id }.toSet(), runBlocking { session.db.pins().ids().toSet() })
    }

    @Test fun emptySearchOpensPinnedTextOfflineAndHidesItAfterUnpinning() {
        size("390x844", 1f)
        start()
        see(COFFEE).touch()
        reading(COFFEE)
        server.way(Way.REFUSE)
        tap("More actions")
        tap("Pin text offline")
        see("Pinned on this device.")
        device.pressBack()
        go("Search")
        see("Pinned offline")
        val scopes = hasAnyAncestor(hasContentDescription("Search in"))
        compose.onNode(hasText("Highlights") and scopes).touch()
        gone("Pinned offline")
        compose.onNode(hasText("Articles") and scopes).touch()
        see("Pinned offline")
        see(COFFEE).touch()
        reading(COFFEE)
        tap("More actions")
        tap("Remove offline pin")
        see("Offline pin removed.")
        device.pressBack()
        gone("Pinned offline")
        gone(COFFEE)
    }

    @Test fun chromeAndAndroidTradePrintedPageNumbersForAScan() {
        org.junit.Assume.assumeTrue("Run testserver/main.ts with --paired", server.paired)
        size("390x844")
        start()
        server.readScanOnDesktop()
        val id = runBlocking {
            session.engine.cycleFully()
            val scan = session.db.documents().all().single { it.title == "scan" }
            assertEquals(0.02, scan.progress, 0.000005)
            val pages = session.offline.pageImages(scan.id, scan.contentId)
            assertEquals(100, pages.size)
            assertEquals(listOf(2, 3, 4), pages.indices.filter { session.images.has(pages[it]) }.map { it + 1 })
            assertTrue(session.db.pins().ids().isEmpty())
            server.way(Way.REFUSE)
            scan.id
        }
        go("Search")
        see("Continue reading")
        see("Page 3 of 100 · Page saved offline")
        see("scan").touch()
        see("PDF page 3 of 100")
        tap("Previous PDF page")
        see("PDF page 2 of 100")
        until("the earlier page is saved while offline") {
            runBlocking { kotlin.math.abs(session.db.documents().get(id)!!.progress - 0.01) < 0.000005 }
        }
        server.way(Way.OPEN)
        runBlocking { session.engine.cycleFully() }
        server.resumeOnDesktop()
    }

    @Test fun aMissingResumePageSaysItNeedsAConnectionAndCanBeRetried() {
        size("390x844")
        start { server.giveFiles() }
        val id = runBlocking {
            session.engine.cycleFully()
            val scan = session.db.documents().all().single { it.title == "scan" }
            session.mutations.setProgress(scan.id, 0.5)
            session.engine.cycleFully()
            val pages = session.db.pins().pageImages(scan.id, scan.contentId)
            server.way(Way.REFUSE)
            assertTrue(session.images.open(pages.last())!!.delete())
            scan.id
        }
        go("Search")
        see("Page 2 of 2 · Needs connection")
        see("scan").touch()
        see("Retry download")
        assertEquals(0.5, runBlocking { session.db.documents().get(id)!!.progress }, 0.000005)
        server.way(Way.OPEN)
        tap("Retry download")
        see("PDF page 2 of 2")
        tap("Close PDF pages")
        gone("Close PDF pages")
        device.pressBack()
        see("Page 2 of 2 · Page saved offline")
    }

    @Test fun aScanResumesThePrintedPageOfflineAndSendsBackwardMoves() {
        size("390x844")
        start { server.giveFiles() }
        val id = runBlocking {
            session.engine.cycleFully()
            val scan = session.db.documents().all().single { it.title == "scan" }
            session.mutations.pinOffline(scan.id, true, pages = true)
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            scan.id
        }
        tapTitle("scan")
        until("the scan is open") { "This PDF is a scan." in notice() }
        tap("More actions")
        tap("View PDF pages")
        see("PDF page 1 of 2")
        tap("Next PDF page")
        see("PDF page 2 of 2")
        until("the second page is saved offline") { runBlocking { session.db.documents().get(id)!!.progress == 0.5 } }
        tap("Close PDF pages")
        gone("Close PDF pages")
        scenario!!.recreate()
        until("the scan is open again") { "This PDF is a scan." in notice() }
        tap("More actions")
        tap("View PDF pages")
        see("PDF page 2 of 2")
        server.way(Way.OPEN)
        runBlocking { session.engine.cycleFully() }
        onServer("the printed page is shared") { it.first[id]?.progress == 0.5 }
        tap("Previous PDF page")
        see("PDF page 1 of 2")
        onServer("going back to the first page is shared") { it.first[id]?.progress == 0.0 }
    }

    @Test fun aDamagedArticleImageCanBeRetriedWithoutReloadingTextOrOtherImages() {
        size("390x844")
        start()
        runBlocking {
            val id = session.mutations.saveUrl("${server.site.url}/coast", location = Location.LATER)
            eventually("both images arrived") {
                session.engine.cycleFully()
                val copy = session.db.contents().get(id)
                copy != null && copy.images.size == 2 && copy.images.all(session.images::has)
            }
        }
        go("Later")
        see("Evening coast")
        val (docId, paths, original) = runBlocking {
            val doc = session.db.documents().all().single { it.title == "Evening coast" }
            session.mutations.pinOffline(doc.id, true)
            session.engine.cycleFully()
            val paths = session.db.contents().get(doc.id)!!.images
            assertEquals(2, paths.size)
            val file = session.images.open(paths.last())!!
            val original = file.readBytes()
            server.way(Way.REFUSE)
            file.writeBytes(original.copyOf(12))
            Triple(doc.id, paths, original)
        }
        tapTitle("Evening coast")
        val page = reading("Evening coast")
        val text = page.string("document.getElementById('body').textContent")
        fun width(alt: String) = page.number("document.querySelector('#body img[alt=\"$alt\"]').naturalWidth")
        until("the broken image is discarded and retry is offered") {
            !session.images.has(paths.last()) && page.string("document.getElementById('images')?.innerText ?? ''").contains("Retry images")
        }
        assertEquals(180.0, width("Cliffs"), 0.0)
        assertEquals(0.0, width("Boats"), 0.0)
        val before = server.requests().size
        server.way(Way.OPEN)
        page.string("document.querySelector('#images button').click(), 'ok'")
        until("the reader shows the repaired image") { width("Boats") == 192.0 }
        assertEquals(text, page.string("document.getElementById('body').textContent"))
        assertEquals("true", page.string("String(document.getElementById('images').hidden)"))
        runBlocking {
            session.offline.checkImage(docId, paths.last())
            assertTrue("a late error erased the repaired image", session.images.has(paths.last()))
            assertTrue(original.contentEquals(session.images.open(paths.last())!!.readBytes()))
        }
        assertEquals(listOf("GET ${paths.last()}"), server.requests().drop(before).filter { "/images/" in it })
    }

    @Test fun aDamagedPinnedPageCanBeRepairedWithoutFetchingItsNeighbor() {
        size("390x844")
        start { server.giveFiles() }
        val (paths, original) = runBlocking {
            session.engine.cycleFully()
            val scan = session.db.documents().all().single { it.title == "scan" }
            session.mutations.pinOffline(scan.id, true, pages = true)
            session.engine.cycleFully()
            server.way(Way.REFUSE)
            val paths = session.db.pins().pageImages(scan.id, scan.contentId)
            val file = session.images.open(paths.last())!!
            val bytes = file.readBytes()
            file.writeBytes(bytes.copyOf(12))
            paths to bytes
        }
        tapTitle("scan")
        until("the scan is ready") { "This PDF is a scan." in notice() }
        tap("More actions")
        tap("View PDF pages")
        see("PDF page 1 of 2")
        tap("Next PDF page")
        see("Retry download")
        assertTrue(runBlocking { session.offline.pinnedDownloads().first().isEmpty() })
        val before = server.requests().size
        server.way(Way.OPEN)
        tap("Retry download")
        see("PDF page 2 of 2")
        server.way(Way.REFUSE)
        assertEquals(listOf("GET ${paths.last()}"), server.requests().drop(before).filter { "/images/" in it })
        assertTrue(runBlocking { original.contentEquals(session.images.open(paths.last())!!.readBytes()) })
        assertEquals(1, runBlocking { session.offline.pinnedDownloads().first().size })
        tap("Previous PDF page")
        see("PDF page 1 of 2")
    }

    @Test fun aPinnedScanCanOpenEveryPageWithoutTheServer() {
        size("390x844", 1f)
        start { server.giveFiles() }
        tapTitle("scan")
        until("the scan is ready") { "This PDF is a scan." in notice() }
        server.way(Way.REFUSE)
        tap("More actions")
        tap("Save all PDF pages offline")
        see("PDF pinned. Check page downloads in Reading settings.")
        device.pressBack()
        go("Settings")
        tap("Reading")
        see("Waiting for PDF pages").performScrollTo()
        server.way(Way.OPEN)
        runBlocking { session.engine.cycleFully() }
        see("All 2 PDF pages saved").performScrollTo()
        server.way(Way.REFUSE)
        see("scan").touch()
        until("the scan opened") { "This PDF is a scan." in notice() }
        tap("More actions")
        tap("View PDF pages")
        see("PDF page 1 of 2")
        tap("Next PDF page")
        see("PDF page 2 of 2")
        tap("Previous PDF page")
        see("PDF page 1 of 2")
        tap("Close PDF pages")
        tap("More actions")
        tap("Remove offline pin")
        see("Offline pin removed.")
        device.pressBack()
        gone("Pinned on this device")
    }

    @Test fun aPinnedArticleOpensFromReadingSettingsOffline() {
        size("390x844", 1f)
        start()
        see(COFFEE).touch()
        reading(COFFEE)
        server.way(Way.REFUSE)
        tap("More actions")
        tap("Pin text offline")
        see("Pinned on this device.")
        device.pressBack()
        go("Settings")
        tap("Reading")
        see("Pinned on this device").performScrollTo()
        see("Text saved").performScrollTo()
        see(COFFEE).touch()
        reading(COFFEE)
        tap("More actions")
        tap("Remove offline pin")
        see("Offline pin removed.")
        device.pressBack()
        see("Articles kept on this device")
        gone("Pinned on this device")
    }

    @Test fun relatedHighlightsOpenTheExactOfflinePassageAndBackKeepsTheFilter() {
        size("390x844")
        start { server.forgetHighlights() }
        val long = "A long article"
        val quote = "Paragraph 82 of a long article."
        until("both articles are on this phone") {
            runBlocking {
                val docs = session.db.documents().all().filter { it.title == long || it.title == COFFEE }
                docs.size == 2 && docs.all { session.db.contents().get(it.id) != null }
            }
        }
        server.way(Way.REFUSE)
        val id = runBlocking {
            val docs = session.db.documents().all()
            suspend fun mark(title: String, text: String, tags: List<String>): String {
                val doc = docs.single { it.title == title }
                val id = session.mutations.createHighlight(doc.id, text, null, Ink.GREEN)
                session.mutations.editHighlight(id, tags = TagChange(emptyList(), tags))
                return id
            }
            mark(COFFEE, "a barista can read the whole preparation", listOf("notes", "coffee"))
            mark(long, quote, listOf("notes"))
        }
        go("Highlights")
        tap("coffee")
        see("1 highlight")
        tap("Related highlights")
        see("Tagged notes")
        tap(long)
        val page = reading(long)
        until("the exact related passage is on screen") {
            page.string("document.querySelector('mark[data-hid=\"$id\"]')?.textContent ?? ''") == quote &&
                page.number("document.querySelector('mark[data-hid=\"$id\"]').getBoundingClientRect().top / innerHeight") in 0.0..0.99
        }
        device.pressBack()
        see("1 highlight")
        see("a barista can read the whole preparation")
    }

    @Test fun relatedReadingUsesOfflineTagsAndBackReturnsToTheOriginalDownload() {
        size("390x844")
        start()
        val long = "A long article"
        until("both texts are downloaded") {
            runBlocking {
                val docs = session.db.documents().all().filter { it.title == long || it.title == COFFEE }
                docs.size == 2 && docs.all { session.db.contents().get(it.id) != null }
            }
        }
        server.way(Way.REFUSE)
        runBlocking {
            session.db.documents().all().filter { it.title == long || it.title == COFFEE }.forEach {
                session.mutations.setDocumentTags(it.id, TagChange(it.tags, listOf("reading club")))
            }
        }
        see(COFFEE).touch()
        reading(COFFEE)
        tap("More actions")
        tap("Related articles")
        see("Tagged reading club")
        tap(long)
        reading(long)
        device.pressBack()
        reading(COFFEE)
        tap("More actions")
        tap("Related articles")
        tap(long)
        reading(long)
        tap("Back to previous article")
        reading(COFFEE)
        device.pressBack()
        see("Inbox")
    }

    @Test fun theDesktopAndPhoneTradePassagesAndKeepBothOfflineNotes() {
        org.junit.Assume.assumeTrue("Run testserver/main.ts with --paired", server.paired)
        size("390x844", 1.15f)
        start { server.forgetHighlights() }
        val title = "A long article"
        see(title)
        val (id, mark) = runBlocking {
            session.engine.cycleFully()
            val doc = session.db.documents().all().single { it.title == title }
            val mark = session.mutations.createHighlight(doc.id, "Paragraph 42 of a long article.", null, Ink.GREEN)
            session.sync()
            assertTrue(session.queued().isEmpty())
            doc.id to mark
        }
        server.readOnDesktop()
        val fromDesk = runBlocking {
            session.engine.cycleFully()
            session.db.documents().get(id)!!.readingPosition!!.offset
        }
        server.way(Way.REFUSE)
        go("Search")
        see("Continue reading")
        see(title).touch()
        val page = reading(title)
        until("the phone opens where the desktop stopped") { kotlin.math.abs(page.eyeOffset() - fromDesk) < 150 }
        page.string("scrollBy(0, document.querySelectorAll('#body p')[81].getBoundingClientRect().top - innerHeight / 3 + 12), 'ok'")
        until("the later passage is saved offline") {
            runBlocking { (session.db.documents().get(id)?.readingPosition?.offset ?: 0) > fromDesk + 5000 }
        }
        device.pressBack()
        see("Continue reading")
        runBlocking { session.mutations.editNote(mark, "", "Written on the phone") }
        server.way(Way.OPEN)
        val farthest = runBlocking {
            session.engine.cycleFully()
            assertTrue(session.queued().isEmpty())
            session.api.document(id).data.progress
        }
        see(title).touch()
        val stillOpen = reading(title)
        val localOffset = runBlocking { session.db.documents().get(id)!!.readingPosition!!.offset }
        until("the phone is at its own passage") { kotlin.math.abs(stillOpen.eyeOffset() - localOffset) < 150 }
        val follow = "Go to updated bookmark"
        assertTrue(!shows(follow))
        server.resumeOnDesktop()
        val earlier = runBlocking {
            session.engine.cycleFully()
            val reviewed = session.db.highlights().get(mark)!!
            assertEquals(7, reviewed.reviewIntervalDays)
            assertTrue(reviewed.reviewedAt != null)
            val note = reviewed.note
            for (part in listOf("Written on desktop 🖋️", "Written on the phone")) assertEquals(2, note.split(part).size)
            val doc = session.db.documents().get(id)!!
            assertEquals(farthest, doc.progress, 0.00001)
            assertTrue(session.queued().isEmpty())
            doc.readingPosition!!.offset
        }
        assertTrue(earlier < fromDesk - 2000)
        server.way(Way.REFUSE)
        see(follow)
        assertTrue(kotlin.math.abs(stillOpen.eyeOffset() - localOffset) < 150)
        tap(follow)
        until("the open page goes to the new passage on request") { kotlin.math.abs(stillOpen.eyeOffset() - earlier) < 150 }
        gone(follow)
        device.pressBack()
        see("Continue reading")
        runBlocking {
            assertTrue(session.queued().isEmpty())
            assertEquals(earlier, session.db.documents().get(id)!!.readingPosition!!.offset)
        }
        see(title).touch()
        val reopened = reading(title)
        until("the phone resumes the earlier passage without losing the furthest percentage") {
            kotlin.math.abs(reopened.eyeOffset() - earlier) < 150
        }
    }

    @Test fun dismissingAnUpdatedBookmarkLeavesTheReaderWhereItWas() {
        size("390x844")
        start()
        val doc = runBlocking {
            session.engine.cycleFully()
            session.db.documents().all().single { it.title == "A long article" }
        }
        fun send(offset: Int) = runBlocking {
            val edit = PatchDocument(System.currentTimeMillis(), progress = 0.8, readingPosition = ReadingPosition(doc.contentId, offset))
            Op.PatchDoc(doc.id, edit).send(session.api).data
            session.engine.cycleFully()
        }
        send(5000)
        tapTitle(doc.title)
        val page = reading(doc.title)
        val follow = "Go to updated bookmark"
        until("initial position") { kotlin.math.abs(page.eyeOffset() - 5000) < 150 }
        assertTrue(!shows(follow))
        send(15000)
        tap("Dismiss bookmark update")
        gone(follow)
        assertTrue(kotlin.math.abs(page.eyeOffset() - 5000) < 150)
        send(11500)
        tap(follow)
        until("the later update can still be followed") { kotlin.math.abs(page.eyeOffset() - 11500) < 150 }
        gone(follow)
        server.way(Way.REFUSE)
        device.pressBack()
        see(COFFEE)
        runBlocking {
            assertTrue(session.queued().isEmpty())
            assertEquals(11500, session.db.documents().get(doc.id)!!.readingPosition!!.offset)
        }
    }

    @Test fun aPassageReadOnAnotherDeviceOpensOfflineAndReadingOnUpdatesBothCopies() {
        start()
        see("A long article")
        val doc = runBlocking {
            session.engine.cycleFully()
            val row = session.db.documents().all().single { it.title == "A long article" }
            val edit = PatchDocument(System.currentTimeMillis(), progress = 0.01, readingPosition = ReadingPosition(row.contentId, 8500))
            Op.PatchDoc(row.id, edit).send(session.api).data
            session.engine.cycleFully()
            session.db.documents().get(row.id)!!
        }
        assertEquals(8500, doc.readingPosition!!.offset)
        server.way(Way.REFUSE)
        go("Search")
        see("Continue reading")
        see("A long article").touch()
        val page = reading("A long article")
        until("an early bookmark opens at the passage even at one percent") { kotlin.math.abs(page.eyeOffset() - 8500) < 150 }
        device.pressBack()
        see("Continue reading")
        assertEquals(doc.progressAt, runBlocking { session.db.documents().get(doc.id)!!.progressAt })
        see("A long article").touch()
        val reopened = reading("A long article")
        until("the passage is still there") { kotlin.math.abs(reopened.eyeOffset() - 8500) < 150 }
        reopened.string("scrollBy(0, 2800), 'ok'")
        until("the new line is stored while offline") {
            runBlocking { (session.db.documents().get(doc.id)?.readingPosition?.offset ?: 0) > 8600 }
        }
        server.way(Way.OPEN)
        runBlocking {
            session.sync()
            val there = session.api.document(doc.id).data
            assertTrue(there.readingPosition!!.offset > 8600)
            assertEquals(there.readingPosition, session.db.documents().get(doc.id)!!.readingPosition)
        }
    }

    @Test fun emptySearchReopensAnUnfinishedDownloadAtItsLineOffline() {
        start()
        see("A long article").touch()
        val page = reading("A long article")
        page.scrollDown()
        val line = page.eyeLine()
        until("the new position is saved on the device") {
            runBlocking { session.db.documents().all().single { it.title == "A long article" }.progress > 0.02 }
        }
        server.way(Way.REFUSE)
        device.pressBack()
        go("Search")
        see("Continue reading")
        val scopes = hasAnyAncestor(hasContentDescription("Search in"))
        compose.onNode(hasText("Highlights") and scopes).touch()
        gone("Continue reading")
        compose.onNode(hasText("Articles") and scopes).touch()
        see("Continue reading")
        see("A long article").touch()
        val reopened = reading("A long article")
        until("the saved line is visible again") { reopened.eyeLine() == line }
    }

    @Test fun offlineSearchOpensTextBeyondTheArticleExcerpt() {
        start()
        until("long article downloaded") {
            runBlocking {
                val doc = session.db.documents().all().find { it.title == "A long article" }
                doc != null && session.db.contents().get(doc.id) != null
            }
        }
        server.way(Way.REFUSE)
        go("Search")
        type("Articles and highlights", "paragraph 120")
        see("You are offline. Searching articles, downloaded text, highlights and notes on this device.")
        see("A long article").touch()
        reading("A long article")
    }

    @Test fun searchesOnTheServerAndOnTheDevice() {
        start()
        go("Search")
        type("Articles and highlights", "portafilter")
        see(COFFEE)
        server.way(Way.REFUSE)
        type("portafilter", "slow softw")
        see("You are offline. Searching articles, downloaded text, highlights and notes on this device.")
        see(SLOW).touch()
        reading(SLOW)
    }

    /** Folded and unfolded at both likely densities, an ordinary phone, its landscape, and half a screen. */
    @Test fun everyPlaceFitsEverySize() {
        start()
        // Each of them is reached with an article open, which the last one leaves.
        for ((dp, font) in listOf("475x751" to 1f, "416x657" to 1f, "932x704" to 1f, "816x616" to 1f, "412x915" to 1f, "915x412" to 1f, "360x400" to 1f, "412x915" to 2f, "816x616" to 2f)) {
            size(dp, font)
            Thread.sleep(700)
            if (shows("Back to the list")) tap("Back to the list")
            for (place in listOf("Inbox", "Feed", "Later", "Highlights", "Archive", "Search", "Settings")) {
                go(place)
                compose.waitForIdle()
                audit("$place at $dp, font $font")
                if (place != "Highlights") continue
                tap("Review 5 today")
                see("1 of 5")
                audit("the review at $dp, font $font")
            }
            go("Inbox")
            see(COFFEE).touch()
            reading(COFFEE)
            audit("an article at $dp, font $font")
        }
    }

    /** What can be tapped has a name for TalkBack and is large enough for a finger. */
    private fun audit(where: String) {
        val roots = compose.onAllNodes(isRoot()).fetchSemanticsNodes()
        val problems = mutableListOf<String>()
        fun name(node: SemanticsNode) = node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
            node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } + listOfNotNull(node.config.getOrNull(SemanticsProperties.EditableText)?.text)
        fun look(node: SemanticsNode) {
            if (node.config.getOrNull(SemanticsActions.OnClick) != null) {
                val names = name(node).filter { it.isNotBlank() }
                if (names.isEmpty()) problems += "no name: ${node.boundsInRoot}"
                val least = 40 * node.layoutInfo.density.density
                if (node.touchBoundsInRoot.run { !isEmpty && (width < least || height < least) } && node.boundsInRoot.run { width == node.size.width.toFloat() && height == node.size.height.toFloat() }) {
                    problems += "small: $names ${node.touchBoundsInRoot}"
                }
            }
            node.children.forEach(::look)
        }
        roots.forEach(::look)
        assertTrue("$where: ${problems.joinToString("\n")}", problems.isEmpty())
    }
}
