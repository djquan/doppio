package doppio.android

import androidx.compose.runtime.mutableStateListOf
import doppio.android.api.ContentState
import doppio.android.api.DocumentKind
import doppio.android.api.DocumentSource
import doppio.android.api.Location
import doppio.android.session.Action
import doppio.android.session.ListSpec
import doppio.android.session.Messages
import doppio.android.session.Neighbours
import doppio.android.session.Queue
import doppio.android.session.Queues
import doppio.android.session.Undone
import doppio.android.session.hasDownloadedText
import doppio.android.session.rowsFrom
import doppio.android.sync.Body
import doppio.android.text.noticeFor
import doppio.android.text.serverAddress
import doppio.android.ui.Articles
import doppio.android.ui.FEED
import doppio.android.ui.Navigator
import doppio.android.ui.Read
import doppio.android.ui.Search
import doppio.android.ui.visiting
import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private suspend fun Messages.press() = (shown.value.last().action as Action.Run).run()
private fun Messages.texts() = shown.value.map { it.text }

/** The cases of web/src/app/undo.test.ts. */
class MessagesTest {
    private val messages = Messages()
    private val undone = mutableListOf<String>()
    private fun did(name: String, result: Undone = Undone.DONE) = messages.sayUndoable("Did $name.") { undone += name; result }

    @Test fun takesBackTheNewestFirstAndThenTheOnesBefore() = runBlocking {
        did("one")
        did("two")
        assertEquals("one message at a time", listOf("Did two."), messages.texts())
        messages.press()
        assertEquals(listOf("Undone."), messages.texts())
        assertEquals("Undo one more", messages.shown.value.last().action!!.label)
        messages.press()
        assertEquals(listOf("two", "one"), undone)
        assertNull(messages.shown.value.last().action)
        messages.undoLast()
        assertEquals(listOf("Nothing to undo."), messages.texts())
    }

    @Test fun aChangeIsTakenBackOnlyOnce() = runBlocking {
        did("one")
        val button = messages.shown.value.last().action as Action.Run
        button.run()
        button.run()
        assertEquals(listOf("one"), undone)
    }

    @Test fun afterWhatIsDoneForGoodThereIsNothingOlderToTakeBack() = runBlocking {
        did("one")
        val button = messages.shown.value.last().action as Action.Run
        messages.sayFinal("Deleted.")
        assertEquals("the button for undo is gone", listOf("Deleted."), messages.texts())
        assertNull(messages.shown.value.last().action)
        button.run()
        messages.undoLast()
        assertEquals(emptyList<String>(), undone)
        assertEquals(listOf("Nothing to undo."), messages.texts())
    }

    @Test fun saysSoWhenItWasChangedAgainAndKeepsWhatFailed() = runBlocking {
        did("lost", Undone.CHANGED)
        messages.undoLast()
        assertEquals(listOf("That was changed again since, so it stays as it is."), messages.texts())
        did("broken", Undone.FAILED)
        messages.undoLast()
        messages.undoLast()
        assertEquals("it can be tried again", listOf("lost", "broken", "broken"), undone)
    }

    @Test fun showsThreeMessagesAtMostAndLeavesTimeToCopyANote() {
        repeat(5) { messages.say("$it") }
        assertEquals(listOf("2", "3", "4"), messages.texts())
        messages.offerNote("The note has no place.", "text")
        assertTrue(messages.shown.value.last().showMs >= 30_000)
        messages.dismiss(messages.shown.value.last().id)
        assertEquals(listOf("3", "4"), messages.texts())
    }
}

class QueueTest {
    private val feed = ListSpec(Location.FEED, seen = false)
    private fun item(id: String, seen: Boolean = false, location: Location = Location.FEED) = document(id, location = location, seen = seen)
    private fun Queue.rows(vararg members: doppio.android.api.Document) = rowsFrom(members.associateBy { it.id }, state.value) { true }

    @Test fun theMenuOffersOnlyDirectionsWithOtherUnseenArticles() {
        val items = List(5) { it.toString() }
        val queue = Queue(ListSpec(Location.FEED)).apply { start(items) }
        for (mask in 0 until (1 shl items.size)) {
            val members = items.mapIndexed { i, id -> item(id, seen = mask and (1 shl i) != 0) }
            val result = queue.rows(*members.toTypedArray())
            assertEquals(members.count { !it.seen }, result.unseen)
            for (at in members.indices) {
                assertEquals(members.take(at).any { !it.seen }, result.hasUnseenAbove(at))
                assertEquals(members.drop(at + 1).any { !it.seen }, result.hasUnseenBelow(at))
            }
        }
    }

    @Test fun whatArrivesWaitsUntilItIsAskedFor() {
        val queue = Queue(feed).apply { start(listOf("a", "b")) }
        val found = queue.rows(item("new"), item("a"), item("b"))
        assertEquals(listOf("a", "b"), found.rows.map { it.id })
        assertEquals(listOf("new"), found.incoming)
        queue.add(found.incoming)
        assertEquals(listOf("new", "a", "b"), queue.rows(item("new"), item("a"), item("b")).rows.map { it.id })
    }

    @Test fun anOpenedArticleStaysInTheListOfUnseenOnes() {
        val queue = Queue(feed).apply { start(listOf("a", "b", "c")) }
        queue.open("a")
        val rows = queue.rows(item("a", seen = true), item("b", seen = true), item("c"))
        assertEquals(listOf("a", "c"), rows.rows.map { it.id })
        assertEquals(1, rows.unseen)
        assertEquals(setOf("a"), queue.release(listOf("a", "b")))
        assertEquals(listOf("c"), queue.rows(item("a", seen = true), item("c")).rows.map { it.id })
    }

    @Test fun findsTheNextArticleThatIsStillThere() {
        val queue = Queue(ListSpec(Location.INBOX)).apply { start(listOf("a", "b", "c", "d")) }
        val here = listOf("a", "b", "d").associateWith { item(it, location = Location.INBOX) } + ("c" to item("c", location = Location.ARCHIVE))
        assertEquals(Neighbours("a", "d"), queue.neighbours("b", here::get))
        assertEquals("an article that left keeps its place", Neighbours("b", "d"), queue.neighbours("c", here::get))
        assertEquals(Neighbours(), queue.neighbours("elsewhere", here::get))
    }

    @Test fun neighborPositionsAreCheckedAgainAfterMovingOrRenamingArticles() {
        val queue = Queue(feed).apply { start(listOf("a", "b", "c", "d")) }
        val docs = listOf("a", "b", "c", "d", "e").associateWith { item(it) }.toMutableMap()
        assertEquals(Neighbours("b", "d"), queue.neighbours("c", docs::get))
        docs["b"] = item("b", seen = true)
        assertEquals(Neighbours("a", "d"), queue.neighbours("c", docs::get))
        queue.add(listOf("d"))
        assertEquals(Neighbours(null, "a"), queue.neighbours("d", docs::get))
        queue.rename(mapOf("a" to "e"))
        assertEquals(Neighbours("d", "c"), queue.neighbours("e", docs::get))
        queue.start(listOf("c"))
        assertEquals(Neighbours(), queue.neighbours("e", docs::get))
        assertEquals(Neighbours(), queue.neighbours("c", docs::get))
    }

    @Test fun followsAnArticleToItsNewId() {
        val queue = Queue(feed).apply { start(listOf("mine", "b", "theirs")); open("mine") }
        queue.rename(mapOf("mine" to "theirs"))
        assertEquals(listOf("theirs", "b"), queue.state.value.order)
        assertEquals(setOf("theirs"), queue.state.value.opened)
    }

    @Test fun savingAListReplacesTheFileWithoutTruncatingTheLastCompleteCopy() {
        val folder = Files.createTempDirectory("reading-list").toFile()
        try {
            val file = File(folder, "queues")
            val queues = Queues(file)
            val queue = queues.at("visit", feed)
            queue.start(listOf("earlier", "yesterday"))
            queues.save()
            val prior = File(folder, "prior")
            Files.createLink(prior.toPath(), file.toPath())
            queue.start(listOf("today"))
            queues.save()
            assertEquals(listOf("earlier", "yesterday"), Queues(prior).find("visit")!!.state.value.order)
            assertEquals(listOf("today"), Queues(file).find("visit")!!.state.value.order)
        } finally {
            folder.deleteRecursively()
        }
    }

    @Test fun onlyMatchingTextIsAvailableAndScannedPagesNeedAConnection() {
        val article = item("a").copy(contentId = 3)
        assertEquals(false, article.hasDownloadedText(emptyMap()))
        assertEquals(false, article.hasDownloadedText(mapOf("a" to 2L)))
        val current = mapOf("a" to 3L)
        assertTrue(article.hasDownloadedText(current))
        val pdf = article.copy(kind = DocumentKind.PDF, wordCount = 0)
        assertEquals(false, pdf.hasDownloadedText(current))
        assertTrue(pdf.copy(wordCount = 10).hasDownloadedText(current))
    }

    @Test fun downloadsStayFilteredThroughRefreshRenameAndRestart() {
        val file = File.createTempFile("queues", ".json")
        try {
            val lists = Queues(file)
            val queue = lists.at("active", feed)
            queue.filterDownloads(true)
            queue.start(listOf("a", "b", "c"))
            queue.rename(mapOf("b" to "updated"))
            lists.at("unfiltered", feed).start(listOf("a"))
            lists.save()
            val restored = Queues(file)
            assertTrue(restored.find("active")!!.state.value.downloadedOnly)
            assertEquals(false, restored.find("unfiltered")!!.state.value.downloadedOnly)
            assertEquals(listOf("a", "updated", "c"), restored.find("active")!!.state.value.order)
        } finally {
            file.delete()
        }
    }

    @Test fun survivesARestart() {
        val file = File.createTempFile("queues", ".json")
        val queues = Queues(file)
        queues.at("visit", feed).apply { start(listOf("a", "b")); open("b") }
        queues.at("old", feed)
        queues.keepOnly(setOf("visit"))
        queues.save()
        val again = Queues(file)
        assertEquals(queues.find("visit")!!.state.value, again.find("visit")!!.state.value)
        assertNull(again.find("old"))
        file.writeText("{ half a fi")
        assertNull("a damaged file is an empty one", Queues(file).find("visit"))
        file.delete()
    }
}

class NoticeTest {
    private val text = Body.Ready(1, "<p>Text</p>")
    private fun of(state: ContentState, body: Body?, offline: Boolean = false, source: DocumentSource = DocumentSource.SAVED, kind: DocumentKind = DocumentKind.ARTICLE) =
        noticeFor(document(kind = kind).copy(contentState = state, source = source), body, offline)

    @Test fun saysNothingAboveATextThatIsThere() = assertNull(of(ContentState.READY, text))

    @Test fun offersAnotherTryOnlyWhenTheServerTried() {
        for (body in listOf(text, Body.Missing)) assertTrue(of(ContentState.FAILED, body)!!.failed)
        assertTrue(!of(ContentState.FAILED, Body.Offline)!!.failed)
        assertTrue(!of(ContentState.PENDING, Body.Missing)!!.failed)
    }

    @Test fun saysWhyThereIsNoText() {
        assertEquals("Loading the article.", of(ContentState.READY, null)!!.text)
        assertNotNull(of(ContentState.READY, Body.Offline)!!.hint)
        assertTrue("when Doppio can reach" in of(ContentState.PENDING, Body.Missing, offline = true)!!.text)
        assertTrue("what the feed sent" in of(ContentState.PENDING, text, source = DocumentSource.FEED)!!.text)
        assertTrue("Kindle" in of(ContentState.NONE, null)!!.text)
        assertTrue("this mail" in of(ContentState.NONE, null, source = DocumentSource.NEWSLETTER)!!.text)
        assertTrue("a mail cannot be fetched again", !of(ContentState.READY, Body.Missing, source = DocumentSource.NEWSLETTER)!!.failed)
    }

    @Test fun aFileIsReadAndNotFetched() {
        fun file(state: ContentState, body: Body?) = of(state, body, source = DocumentSource.FILE, kind = DocumentKind.PDF)
        assertEquals("The file is being read. It will appear here when that is done.", file(ContentState.PENDING, null)!!.text)
        assertTrue("the copy from before" in file(ContentState.PENDING, text)!!.text)
        assertEquals("The file could not be read.", file(ContentState.FAILED, Body.Missing)!!.text)
        assertTrue(file(ContentState.FAILED, text)!!.failed)
        assertTrue("is a scan" in file(ContentState.READY, Body.Ready(1, ""))!!.text)
        assertEquals("Loading the article.", file(ContentState.READY, null)!!.text)
        assertNull(file(ContentState.READY, text))
    }
}

class ServerAddressTest {
    private fun of(typed: String) = serverAddress(typed)?.let { it.url.toString() to it.invite }

    @Test fun takesAnAddressAsPeopleTypeIt() {
        assertEquals("https://doppio.example.com/" to null, of(" doppio.example.com "))
        assertEquals("https://doppio.example.com:8443/" to null, of("https://doppio.example.com:8443/#/inbox"))
        assertEquals("http://localhost:8080/" to null, of("http://localhost:8080"))
        assertNull(of(""))
        assertNull(of("not an address"))
    }

    @Test fun takesAnInviteLink() = assertEquals("https://d.example/" to "abc-123", of("https://d.example/#/join/abc-123"))
}

class NavigatorTest {
    private val inbox = visiting(ListSpec(Location.INBOX))

    @Test fun followingRelatedArticlesKeepsTheOriginalQueueAndDoesNotStackLoops() {
        val navigator = Navigator(mutableStateListOf(inbox))
        navigator.read("a", inbox.visit)
        navigator.related("b")
        navigator.related("c")
        navigator.related("b")
        assertEquals(listOf(inbox, Read("a", visit = inbox.visit), Read("b")), navigator.stack.toList())
        navigator.back()
        assertEquals(Read("a", visit = inbox.visit), navigator.here)
        navigator.related("local-copy")
        navigator.renamed(navigator.open!!, "a")
        assertEquals(listOf(inbox, Read("a", visit = inbox.visit)), navigator.stack.toList())
        navigator.related("b")
        navigator.read("c", inbox.visit)
        navigator.back()
        assertEquals(listOf(inbox), navigator.stack.toList())
    }

    @Test fun theNextArticleTakesThePlaceOfTheOneBefore() {
        val navigator = Navigator(mutableStateListOf(inbox))
        navigator.read("a", inbox.visit)
        navigator.read("b", inbox.visit)
        assertEquals(listOf(inbox, Read("b", visit = inbox.visit)), navigator.stack.toList())
        assertEquals(inbox, navigator.main)
        navigator.renamed(navigator.open!!, "c")
        assertEquals("c", navigator.open!!.id)
        navigator.back()
        assertEquals(listOf(inbox), navigator.stack.toList())
    }

    @Test fun everyPlaceLeadsBackToTheInboxAndThenOut() {
        val navigator = Navigator(mutableStateListOf(inbox))
        navigator.go(visiting(FEED))
        navigator.go(Search)
        navigator.back()
        assertTrue(navigator.stack.toString(), (navigator.main as Articles).list.location == Location.INBOX)
        assertEquals(1, navigator.stack.size)
    }
}
