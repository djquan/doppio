package doppio.android

import android.database.sqlite.SQLiteDatabase
import androidx.room3.withWriteTransaction
import androidx.test.platform.app.InstrumentationRegistry
import doppio.android.api.Change
import doppio.android.api.ContentState
import doppio.android.api.CreateHighlight
import doppio.android.api.DocumentKind
import doppio.android.api.DocumentSource
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.PatchDocument
import doppio.android.api.PatchHighlight
import doppio.android.api.PatchSubscription
import doppio.android.api.ReadingPosition
import doppio.android.api.SearchHit
import doppio.android.api.Subscribe
import doppio.android.api.SubscriptionKind
import doppio.android.api.WireJson
import doppio.android.session.Action
import doppio.android.session.Draft
import doppio.android.session.ListSpec
import doppio.android.session.Prefs
import doppio.android.session.Queue
import doppio.android.session.Session
import doppio.android.session.rowsOf
import doppio.android.store.Library
import doppio.android.store.Meta
import doppio.android.store.OfflineArticle
import doppio.android.store.SearchScope
import doppio.android.store.SeenCount
import doppio.android.store.currentId
import doppio.android.store.replace
import doppio.android.store.searchLocal
import doppio.android.store.wantedOffline
import doppio.android.sync.Body
import doppio.android.sync.Key
import doppio.android.sync.Kind
import doppio.android.sync.Mutations
import doppio.android.sync.Op
import doppio.android.sync.Phase
import doppio.android.sync.RecoveredHighlight
import doppio.android.sync.Refused
import doppio.android.sync.SelectedArticle
import doppio.android.sync.SelectionEdit
import doppio.android.sync.TagChange
import doppio.android.sync.Writes
import doppio.android.text.HighlightFilter
import doppio.android.text.Limit
import doppio.android.text.address
import doppio.android.text.byPlace
import doppio.android.text.location
import doppio.android.text.uuidv7
import doppio.android.ui.collection
import java.io.File
import kotlin.random.Random
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** The app's library on this device against a real server, through the cases of web/src/sync. */
class SyncTest {
    @get:Rule val server = TestServer()

    private lateinit var me: TestServer.Person
    private lateinit var app: Session

    private fun test(work: suspend () -> Unit) = runBlocking {
        me = server.admin()
        app = me.session()
        work()
    }

    private suspend fun assertSynced() {
        assertEquals("nothing waits", emptyList<Op>(), app.queued())
        // The server may still be fetching a page that was saved a moment ago.
        eventually("the server has fetched everything") { me.library().first.values.none { it.contentState == ContentState.PENDING } }
        app.sync()
        assertEquals(me.library(), app.library())
    }

    private fun messages() = app.messages.shown.value.map { it.text }
    private suspend fun documentHere(id: String) = app.db.documents().get(app.db.currentId(id))
    private suspend fun highlightHere(id: String) = app.db.highlights().get(app.db.currentId(id))
    private suspend fun Mutations.mark(document: String, note: String? = null) = createHighlight(document, "q", null, Ink.PINK, note)
    private suspend fun elsewhere(op: Op) = op.send(me.api).data
    private fun soon() = System.currentTimeMillis() + 1

    @Test fun aFullDatabaseKeepsTheLastSavedNoteAndItsPendingRequestUntilTheDraftCanBeRetried() = test {
        val id = me.save("/long").id
        app.engine.cycleFully()
        val mark = app.mutations.mark(id, "initial")
        app.engine.cycleFully()
        server.way(Way.REFUSE)
        app.mutations.editNote(mark, "initial", "saved on the phone")
        val pending = app.queued()
        assertTrue(pending.isNotEmpty())
        val draft = Draft(mark, "saved on the phone", "沖".repeat(Limit.NOTE.max))
        app.drafts.hold(draft)

        val cursor = app.db.meta().get(Library.CURSOR)
        val before = app.maxPages(1)
        try {
            assertTrue(before > 1)
            assertNull(app.drafts.store(draft, app.triage, app.messages))
            assertEquals("saved on the phone", highlightHere(mark)!!.note)
            assertEquals(pending, app.queued())
            assertEquals(cursor, app.db.meta().get(Library.CURSOR))
            assertEquals(draft, app.drafts.of(mark))
            assertTrue(messages().toString(), messages().any { "no room left" in it })
        } finally {
            app.maxPages(before + 10_000)
        }
        assertEquals(draft.to, app.drafts.store(draft, app.triage, app.messages))
        assertNull(app.drafts.of(mark))
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals(draft.to, me.library().second.getValue(mark).note)
    }

    @Test fun offlineEditsFlushTheWriteAheadLogBeforeReportingSuccess() = test {
        suspend fun assertDurable() {
            // Android can route a standalone PRAGMA through a reader in its own pool.
            app.db.withWriteTransaction {
                usePrepared("PRAGMA synchronous") {
                    assertTrue(it.step())
                    assertTrue("writer synchronous level was ${it.getLong(0)}", it.getLong(0) >= 2)
                }
            }
        }
        val id = me.save("/long").id
        app.sync()
        assertDurable()
        server.way(Way.REFUSE)
        val mark = app.mutations.mark(id, "saved offline")
        app.close()
        server.way(Way.OPEN)
        app = me.session()
        assertDurable()
        assertEquals("saved offline", highlightHere(mark)!!.note)
        assertEquals(1, app.queued().size)
    }

    @Test fun anImmediateSyncConsumesTheScheduledRoundAndLeavesLaterEditsAlone() = test {
        app.engine.cycleFully()
        fun pulls() = server.requests().count { it == "GET /api/v1/sync" }
        val before = pulls()
        app.engine.kick()
        app.engine.cycleFully()
        kotlinx.coroutines.delay(1000)
        assertEquals("one explicit pull also covers the pending kick", before + 1, pulls())
        app.engine.kick()
        eventually("a new kick still runs") { pulls() == before + 2 }
    }

    @Test fun downloadsEverythingAndShowsIt() = test {
        assertFalse(app.status.value.ready)
        repeat(3) { me.save("/p/$it") }
        app.sync()
        eventually("ready") { app.status.value.ready }
        assertEquals(3, app.library().first.size)
        assertSynced()
    }

    @Test fun theInitialInboxIncludesEarlierSavesAndLaterArrivalsWait() = test {
        val existing = me.save("/p/1")
        server.way(Way.REFUSE)
        val local = app.mutations.saveUrl("${server.site.url}/long")
        val queue = Queue(ListSpec(Location.INBOX))
        assertFalse(app.status.value.ready)
        assertNull(withTimeoutOrNull(1_000) { app.rowsOf(queue).first { it.rows.isNotEmpty() } })
        assertNull(queue.state.value.order)

        server.way(Way.OPEN)
        app.sync()
        val first = withTimeout(10_000) { app.rowsOf(queue).first { it.rows.isNotEmpty() } }
        assertEquals(setOf(existing.id, local), first.rows.map { it.id }.toSet())
        assertTrue(first.incoming.isEmpty())

        val next = me.save("/p/2")
        app.sync()
        val later = withTimeout(10_000) { app.rowsOf(queue).first { it.incoming.isNotEmpty() } }
        assertEquals(first.rows.map { it.id }, later.rows.map { it.id })
        assertEquals(listOf(next.id), later.incoming)
    }

    @Test fun aReplacedLastArticleKeepsItsPlaceAndNewArrivalsWait() = test {
        val saved = me.save("/p/1")
        val incoming = me.save("/p/2")
        app.sync()
        val old = List(1_201) { uuidv7() }
        app.db.replace(old.last(), "intermediate")
        app.db.replace("intermediate", saved.id)
        app.db.replace(old[500], saved.id)
        val queue = Queue(ListSpec(Location.INBOX))
        queue.start(old, old.last())
        val found = withTimeout(10_000) { app.rowsOf(queue).first { it.rows.isNotEmpty() } }
        assertEquals(listOf(saved.id), found.rows.map { it.id })
        assertEquals(listOf(incoming.id), found.incoming)
        assertEquals(setOf(saved.id), queue.state.value.opened)
        assertEquals(old.take(500) + saved.id + old.subList(501, old.lastIndex), queue.state.value.order)
        val single = Queue(ListSpec(Location.INBOX))
        single.start(listOf(old.last()), old.last())
        val one = withTimeout(10_000) { app.rowsOf(single).first { it.rows.isNotEmpty() } }
        assertEquals(found, one)
        assertEquals(setOf(saved.id), single.state.value.opened)
    }

    @Test fun undoKeepsTheReviewAndBothNotesWhenAnotherDeviceEditedTheHighlight() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id, "initial")
        app.mutations.markReviewed(mark, 7)
        app.sync()
        elsewhere(Op.PatchMark(mark, PatchHighlight(at = soon(), note = "theirs", noteWas = "initial")))
        app.sync()
        val latest = requireNotNull(highlightHere(mark))
        assertEquals("theirs", latest.note)
        assertTrue(latest.reviewedAt != null)
        assertEquals(7, latest.reviewIntervalDays)
        assertNull(app.triage.removeHighlight(mark, "Deleted.", Draft(mark, "initial", "mine")))
        app.sync()
        assertTrue(me.library().second.isEmpty())
        app.messages.undoLast()
        app.sync()
        val restored = me.library().second.values.single()
        assertTrue(mark != restored.id)
        assertEquals(latest.copy(id = restored.id, note = "theirs\n\nmine"), restored)
        assertSynced()
    }

    @Test fun undoCannotBringBackAHighlightAfterDeletingItsArticle() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id, "note")
        app.sync()
        server.way(Way.REFUSE)
        val removed = requireNotNull(app.mutations.deleteHighlight(mark))
        app.mutations.deleteDocument(id)
        assertFalse(app.mutations.undoDeleteHighlight(removed))
        assertTrue(app.library().second.isEmpty())
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
    }

    @Test fun showsAMoveAtOnceAndSendsItLater() = test {
        val id = me.save("/long").id
        app.sync()
        server.way(Way.REFUSE)
        app.mutations.moveDocument(id, Location.ARCHIVE)
        assertEquals(Location.ARCHIVE, documentHere(id)!!.location)
        app.sync()
        eventually("offline") { app.status.value.run { phase == Phase.OFFLINE && pending == 1 } }
        server.way(Way.OPEN)
        assertEquals(Location.INBOX, me.api.document(id).data.location)
        app.sync()
        assertEquals(Location.ARCHIVE, me.api.document(id).data.location)
        assertSynced()
    }

    @Test fun aFullTagListRejectsTheWholeSelectionAndUndoKeepsOtherDevicesChanges() = test {
        val ids = listOf(me.save("/a").id, me.save("/b").id, me.save("/c").id)
        val (first, full, tagged) = ids
        val tags = List(50) { "tag-$it" }
        elsewhere(Op.PatchDoc(full, PatchDocument(soon(), tags = tags)))
        elsewhere(Op.PatchDoc(tagged, PatchDocument(soon(), tags = listOf("route"))))
        app.sync()
        server.way(Way.REFUSE)
        val docs = ids.map { documentHere(it)!! }
        val queue = Queue(ListSpec(Location.INBOX))
        val edit = SelectionEdit.AddTag("route")
        assertEquals("There can be at most 50 tags.", app.triage.editArticles(docs, edit, queue))
        assertTrue(app.queued().isEmpty())
        assertEquals(docs, ids.map { documentHere(it) })
        assertNull(app.triage.editArticles(listOf(docs.first(), docs.last()), edit, queue))
        assertEquals(1, app.queued().size)
        assertEquals(listOf("route"), documentHere(first)!!.tags)
        server.way(Way.OPEN)
        elsewhere(Op.PatchDoc(first, PatchDocument(soon(), tags = listOf("other"))))
        app.sync()
        assertEquals(listOf("other", "route"), documentHere(first)!!.tags)
        app.messages.undoLast()
        app.sync()
        assertEquals(listOf("other"), documentHere(first)!!.tags)
        assertEquals(listOf("route"), documentHere(tagged)!!.tags)
        assertEquals(tags, documentHere(full)!!.tags)
        assertSynced()
    }

    @Test fun undoOnlyTouchesArticlesStillAsTheSelectionLeftThem() = test {
        val ids = listOf(me.save("/left").id, me.save("/right").id)
        app.sync()
        val original = ids.map { documentHere(it)!! }
        val queue = Queue(ListSpec(Location.INBOX))
        val chosen = original.map(::SelectedArticle)
        server.way(Way.REFUSE)
        val changed = app.mutations.editSelected(chosen + chosen, SelectionEdit.Seen(true))
        assertEquals(2, changed.size)
        assertEquals(1, app.queued().size)
        assertTrue(app.queued().single() is Op.SetSeen)
        app.mutations.editSelected(changed, SelectionEdit.Seen(true), undo = true)
        assertEquals(original, ids.map { documentHere(it) })
        assertNull(app.triage.editArticles(original, SelectionEdit.Archive, queue))
        server.way(Way.OPEN)
        app.sync()
        elsewhere(Op.PatchDoc(ids.first(), PatchDocument(soon(), location = Location.LATER)))
        app.sync()
        app.messages.undoLast()
        app.sync()
        assertEquals(Location.LATER, documentHere(ids.first())!!.location)
        assertEquals(original.last().location, documentHere(ids.last())!!.location)
        assertEquals(original.last().seen, documentHere(ids.last())!!.seen)
        assertSynced()
    }

    @Test fun offlineTagsMergeWithAnotherDevicesEditsAfterReopeningTheLibrary() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        app.sync()
        server.way(Way.REFUSE)
        app.mutations.setDocumentTags(id, TagChange(emptyList(), listOf("train")))
        app.mutations.editHighlight(mark, tags = TagChange(emptyList(), listOf("morning")))
        app.sync()
        assertEquals(listOf("train"), documentHere(id)!!.tags)
        assertEquals(listOf("morning"), highlightHere(mark)!!.tags)
        val pending = app.queued()
        assertEquals(2, pending.size)
        app.close()
        server.way(Way.OPEN)
        elsewhere(Op.PatchDoc(id, PatchDocument(soon(), tags = listOf("desk"))))
        elsewhere(Op.PatchMark(mark, PatchHighlight(soon(), tags = listOf("desk"))))
        app = me.session()
        assertEquals(pending, app.queued())
        app.sync()
        assertEquals(listOf("desk", "train"), documentHere(id)!!.tags)
        assertEquals(listOf("desk", "morning"), highlightHere(mark)!!.tags)
        assertSynced()
    }

    @Test fun keepsAStuckChangeOnTopAndLetsTheOthersPass() = test {
        val (stuck, free) = listOf(me.save("/a").id, me.save("/b").id)
        app.sync()
        server.breakRows("documents", stuck)
        app.mutations.moveDocument(stuck, Location.LATER)
        app.mutations.setProgress(stuck, 0.4)
        app.mutations.moveDocument(free, Location.LATER)
        app.sync()
        assertEquals(Location.INBOX, me.api.document(stuck).data.location)
        assertEquals(Location.LATER, me.api.document(free).data.location)
        assertEquals("later changes to the same article wait behind it", 2, app.queued().size)
        assertEquals(Location.LATER, documentHere(stuck)!!.location)
        assertEquals(Phase.RETRYING, app.engine.phase)
        server.mendRows()
        app.sync()
        assertEquals(0.4, me.api.document(stuck).data.progress, 0.0)
        assertSynced()
    }

    @Test fun fiveChangesThatAlwaysFailDoNotHoldUpALaterOne() = test {
        val stuck = (1..5).map { me.save("/p/$it").id }
        val (free, later) = listOf(me.save("/a").id, me.save("/b").id)
        app.sync()
        server.breakRows("documents", *stuck.toTypedArray())
        for (id in stuck) app.mutations.moveDocument(id, Location.LATER)
        app.mutations.moveDocument(free, Location.ARCHIVE)
        val mark = app.mutations.mark(stuck.first(), "behind the move of its article")
        app.sync()
        assertEquals("the first round breaks off", Location.INBOX, me.api.document(free).data.location)
        app.sync()
        assertEquals(Location.ARCHIVE, me.api.document(free).data.location)
        app.mutations.moveDocument(later, Location.ARCHIVE)
        repeat(2) { app.sync() }
        assertEquals(Location.ARCHIVE, me.api.document(later).data.location)
        assertEquals("what fails waits, with what comes behind it on the same row", 6, app.queued().size)
        server.mendRows()
        repeat(2) { app.sync() }
        assertEquals(stuck.toSet(), me.library().first.values.filter { it.location == Location.LATER }.map { it.id }.toSet())
        assertEquals(setOf(mark), me.library().second.keys)
        assertSynced()
    }

    @Test fun keepsWhatWasDeletedAndThenWantedAgain() = test {
        val article = me.save("/long").id
        val feed = server.site.feeds.first().url
        elsewhere(Op.Follow(uuidv7(), 1, Subscribe(feed)))
        app.sync()
        val mark = app.mutations.mark(article, "mine")
        app.sync()
        server.way(Way.UNDELETABLE)
        app.mutations.deleteDocument(article)
        app.mutations.saveUrl(server.site.url + "/long")
        app.mutations.unfollow(app.library().third.keys.single())
        app.mutations.follow(feed)
        app.sync()
        server.way(Way.OPEN)
        repeat(2) { app.sync() }
        val (documents, highlights, feeds) = me.library()
        assertTrue(article in documents)
        assertEquals("mine", highlights[mark]?.note)
        assertEquals(listOf(feed), feeds.values.map { it.feedUrl })
        assertSynced()
    }

    @Test fun keepsFilesAndNewslettersToReadOffline() = test {
        server.giveFiles()
        server.giveNewsletter()
        app.sync()
        eventually("stored") { app.offline.stored() == 4 }
        assertSynced()
        server.way(Way.REFUSE)
        val (documents, _, feeds) = app.library()
        val sender = feeds.values.single()
        assertEquals("news@kettle.example" to SubscriptionKind.NEWSLETTER, sender.address to sender.kind)
        suspend fun textOf(title: String) = documents.values.single { it.title == title }.let { it to (app.offline.open(it) as Body.Ready).html }
        val (paper, paperText) = textOf("Reading Pages in Order")
        assertEquals(DocumentKind.PDF to DocumentSource.FILE, paper.kind to paper.source)
        assertTrue(paperText.isNotBlank())
        val (book, bookText) = textOf("The Mill at the Bend")
        assertEquals(DocumentKind.BOOK to DocumentSource.FILE, book.kind to book.source)
        assertTrue("The river has no name in the book." in bookText)
        val (letter, letterText) = textOf("Water first")
        assertEquals(DocumentSource.NEWSLETTER to sender.id, letter.source to letter.subscriptionId)
        assertTrue("Most of a cup is water." in letterText)
    }

    @Test fun joinsAPageThatWasSavedBefore() = test {
        val there = me.save("/long").id
        val temporary = app.mutations.saveUrl(server.site.url + "/long")
        app.mutations.moveDocument(temporary, Location.LATER)
        app.mutations.mark(temporary)
        app.sync()
        app.mutations.setProgress(temporary, 0.5)
        app.sync()
        assertEquals(setOf(there), app.library().first.keys)
        assertEquals(0.5, documentHere(temporary)!!.progress, 0.0)
        assertEquals(Location.LATER, me.api.document(there).data.location)
        assertEquals(listOf(there), me.library().second.values.map { it.documentId })
        assertSynced()
    }

    @Test fun savingAgainAfterArchivingBringsThePageBack() = test {
        val id = me.save("/long").id
        app.sync()
        app.mutations.moveDocument(id, Location.ARCHIVE)
        app.sync()
        app.mutations.saveUrl(server.site.url + "/long?utm_source=x", location = Location.LATER)
        app.sync()
        assertEquals(mapOf(id to Location.LATER), app.library().first.mapValues { it.value.location })
    }

    @Test fun aDeletedSaveLeavesTheArticleThatWasThereAlone() = test {
        val there = me.save("/long").id
        val temporary = app.mutations.saveUrl(server.site.url + "/long")
        app.mutations.mark(temporary)
        app.mutations.deleteDocument(temporary)
        app.sync()
        assertEquals(setOf(there), me.library().first.keys)
        assertEquals(emptySet<String>(), me.library().second.keys)
        assertSynced()
    }

    @Test fun showsASavedPageOnceItWasFetched() = test {
        val id = app.mutations.saveUrl(server.site.url + "/long")
        assertEquals(ContentState.PENDING, documentHere(id)!!.contentState)
        eventually("fetched") { documentHere(id)!!.contentState == ContentState.READY }
        assertEquals("A long article", documentHere(id)!!.title)
    }

    @Test fun waitsForASignInWithoutLosingAnything() = test {
        val id = me.save("/long").id
        app.sync()
        val token = app.token
        app.renew(app.account, "dpt_wrong")
        app.mutations.moveDocument(id, Location.LATER)
        app.sync()
        assertEquals(Phase.SIGNED_OUT, app.engine.phase)
        assertEquals(1, app.queued().size)
        app.engine.cycle().join()
        assertEquals("a round in between changes nothing on screen", Phase.SIGNED_OUT, app.engine.phase)
        app.renew(app.account, token)
        app.sync()
        assertEquals(Phase.IDLE, app.engine.phase)
        assertSynced()
    }

    @Test fun dropsWhatCanNeverSucceedAndShowsTheTruth() = test {
        val id = me.save("/long").id
        app.sync()
        app.mutations.moveDocument(id, Location.LATER)
        elsewhere(Op.DeleteDoc(id))
        app.sync()
        assertEquals(listOf("The server refused a change to an article, so it was undone."), messages())
        assertSynced()
    }

    @Test fun saysWhenAFeedCannotBeReached() = test {
        app.sync()
        app.mutations.follow("http://127.0.0.1:1/feed.xml")
        assertEquals(1, app.library().third.size)
        app.sync()
        assertEquals(listOf("That feed could not be reached, so it was not followed. http://127.0.0.1:1/feed.xml"), messages())
        assertSynced()
    }

    @Test fun saysWhatWasRefusedAlsoAfterARestart() = test {
        app.mutations.follow("${server.site.url}/nowhere.xml")
        app.sync()
        app.close()
        val again = Session(server.context, app.account, app.token, Prefs(server.context))
        try {
            val said = { again.messages.shown.value.filter { "/nowhere.xml" in it.text } }
            eventually("the person hears of it") { said().size == 1 }
            again.messages.dismiss(said().single().id)
            eventually("and only once") { again.db.meta().like("notice:%").first().isEmpty() }
        } finally {
            again.close()
        }
    }

    @Test fun goesOnAfterAnAnswerItCannotRead() = test {
        val article = me.save("/long").id
        app.sync()
        val id = app.mutations.mark(article)
        app.sync()
        server.way(Way.NEWER)
        app.mutations.editNote(id, "", "still sent")
        app.mutations.moveDocument(article, Location.LATER)
        app.sync()
        assertSynced()
        assertEquals("still sent", me.library().second.getValue(id).note)
        assertEquals(Location.LATER, me.api.document(article).data.location)
    }

    @Test fun joinsAFeedThatWasFollowedBefore() = test {
        val address = server.site.feeds.first().url
        val there = (elsewhere(Op.Follow(uuidv7(), 1, Subscribe(address))).row as Change.Feed).subscription.id
        val temporary = app.mutations.follow(address)
        app.mutations.editSubscription(temporary, folder = "News")
        app.sync()
        assertEquals(mapOf(there to "News"), me.library().third.mapValues { it.value.folder })
        assertSynced()
    }

    @Test fun aHighlightBringsAnArticleBackThatWasDeletedElsewhere() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id, "a thought")
        elsewhere(Op.DeleteDoc(id))
        app.sync()
        assertEquals("a thought", me.library().second[app.db.currentId(mark)]?.note)
        assertSynced()
    }

    @Test fun aTypedNoteOutlivesTheDeletionOfItsHighlight() = test {
        val id = me.save("/long").id
        app.sync()
        val (noted, colored) = listOf(app.mutations.mark(id), app.mutations.mark(id))
        app.sync()
        app.mutations.editNote(noted, "", "a long thought")
        app.mutations.editHighlight(colored, color = Ink.BLUE)
        elsewhere(Op.DeleteMark(noted))
        elsewhere(Op.DeleteMark(colored))
        app.sync()
        app.sync()
        assertEquals(listOf("a long thought"), me.library().second.values.map { it.note })
        assertNull(highlightHere(colored))
        assertSynced()
    }

    @Test fun givesARestoredServerTheHighlightsItLost() = test {
        val old = me.save("/long").id
        val kept = app.mutations.mark(old, "already here")
        app.sync()
        server.backUp()
        val new = app.mutations.saveUrl(server.site.url + "/newer")
        val marks = listOf(kept, app.mutations.mark(old, "one"), app.mutations.mark(new, "two"))
        for (id in marks) app.mutations.markReviewed(id, 30)
        app.sync()
        val before = me.library().second
        assertEquals(marks.toSet(), before.keys)
        assertTrue(before.values.all { it.reviewedAt != null })
        assertTrue(before.values.all { it.reviewIntervalDays == 30 })
        server.restore()
        assertEquals(setOf(kept), me.library().second.keys)
        repeat(3) { app.sync() }
        assertEquals(before, me.library().second)
        assertEquals(emptyList<String>(), messages())
        assertSynced()
    }

    @Test fun reviewsSurviveAnUpgradeAndAPendingEditAfterARestore() = test {
        val article = me.save("/long").id
        val plain = app.mutations.mark(article)
        val edited = app.mutations.mark(article)
        app.sync()
        server.backUp()
        for (id in listOf(plain, edited)) app.mutations.markReviewed(id, 7)
        app.sync()
        val reviewed = me.library().second
        assertTrue(reviewed.values.all { it.reviewedAt != null })
        app.mutations.editNote(edited, "", "on the train")
        server.restore()
        // A migration clears the cursor before the server can report a restore.
        app.db.meta().put(Meta(Library.CURSOR, "0"))
        repeat(2) { app.sync() }
        val after = me.library().second
        assertEquals("on the train", after.getValue(edited).note)
        assertEquals(reviewed.mapValues { it.value.reviewedAt }, after.mapValues { it.value.reviewedAt })
        assertTrue(after.values.all { it.reviewIntervalDays == 7 })
        assertSynced()
    }

    private suspend fun gears() = app.library().let { (documents, highlights) ->
        val book = documents.values.single { it.title == "Small Gears" }
        book to highlights.values.filter { it.documentId == book.id }.sortedWith(byPlace)
    }

    @Test fun keepsBooksFromKindleOutOfTheLists() = test {
        server.giveBooks()
        val article = me.save("/long", Location.ARCHIVE).id
        app.sync()
        assertSynced()
        assertEquals(3, app.library().first.size)
        assertEquals(listOf(article), app.db.documents().at(Location.ARCHIVE).first().map { it.id })
        assertEquals(emptyList<SeenCount>(), app.db.documents().unseen().first().filter { it.location != Location.ARCHIVE })
    }

    @Test fun givesARestoredServerABookFromKindleItLost() = test {
        app.sync()
        server.backUp()
        server.giveBooks()
        app.sync()
        val (book, marks) = gears()
        app.mutations.setDocumentTags(book.id, TagChange(emptyList(), listOf("machines")))
        app.mutations.editNote(marks[0].id, "", "a rule for scripts too")
        app.sync()
        server.restore()
        assertEquals(emptySet<String>(), me.library().first.keys)
        repeat(4) { app.sync() }
        val (documents, highlights) = me.library()
        assertEquals(setOf("Small Gears", "The Harbor Clock: A History of Keeping Time by Water, Wind and Bell"), documents.values.map { it.title }.toSet())
        assertEquals(listOf("machines") to "Tomas Reyn", documents.getValue(book.id).run { tags to author })
        assertEquals(7, highlights.size)
        assertEquals("a rule for scripts too", highlights.getValue(marks[0].id).note)
        assertEquals(emptyList<String>(), messages())
        assertSynced()

        server.giveBooks()
        assertEquals("Kindle finds its own again", highlights.keys to documents.keys, me.library().let { it.second.keys to it.first.keys })
        app.sync()
        assertEquals(marks.map { it.location }, gears().second.map { it.location })
        assertSynced()
    }

    @Test fun keepsWhatWasDoneToABookWhenKindleIsReadFirstAfterARestore() = test {
        app.sync()
        server.backUp()
        server.giveBooks()
        app.sync()
        val (book, marks) = gears()
        app.mutations.setDocumentTags(book.id, TagChange(emptyList(), listOf("machines")))
        app.mutations.editNote(marks[0].id, "", "a rule for scripts too")
        app.mutations.editHighlight(marks[1].id, color = Ink.PINK, tags = TagChange(emptyList(), listOf("oil")))
        app.sync()
        server.restore()
        server.giveBooks()
        assertEquals(emptyList<String>(), me.library().first.getValue(book.id).tags)
        repeat(3) { app.sync() }
        val (documents, highlights) = me.library()
        assertEquals(listOf("machines"), documents.getValue(book.id).tags)
        assertEquals("a rule for scripts too", highlights.getValue(marks[0].id).note)
        assertEquals(Ink.PINK to listOf("oil"), highlights.getValue(marks[1].id).run { color to tags })
        assertEquals(7, highlights.size)
        assertEquals(emptyList<String>(), messages())
        assertSynced()
    }

    private suspend fun reimportWhileRestoring(): String {
        server.backUp()
        server.giveBooks()
        val book = me.library().first.values.single { it.title == "Small Gears" }
        elsewhere(Op.PatchDoc(book.id, PatchDocument(soon(), tags = listOf("machines"))))
        app.sync()
        assertEquals(listOf("machines"), gears().first.tags)

        server.restore()
        val page = me.api.sync(0, 200).data
        assertTrue(page.changes.isEmpty())
        assertTrue(Writes(app.db).sweepMissing(emptySet(), page.cursor, System.currentTimeMillis()))
        server.giveBooks()
        return book.id
    }

    @Test fun keepsBookTagsWhenKindleIsReadWhileHighlightsAreWaitingToBeRestored() = test {
        val id = reimportWhileRestoring()
        app.sync()

        assertEquals(listOf("machines"), me.library().first.getValue(id).tags)
        assertEquals(7, me.library().second.size)
        assertEquals(emptyList<String>(), messages())
        assertSynced()
    }

    @Test fun acceptsAReimportedBookBeingDeletedBeforeItsHighlightsAreRestored() = test {
        val id = reimportWhileRestoring()
        elsewhere(Op.DeleteDoc(id))
        app.sync()

        assertFalse(id in me.library().first)
        assertEquals(5, me.library().second.size)
        assertEquals(emptyList<String>(), messages())
        assertSynced()
    }

    @Test fun aBookThatWasDeletedStaysDeletedWhenKindleIsReadAgain() = test {
        server.giveBooks()
        app.sync()
        val (book) = gears()
        app.mutations.deleteDocument(book.id)
        app.sync()
        server.giveBooks()
        app.sync()
        assertEquals(listOf("Ingrid Vale"), app.library().first.values.map { it.author })
        assertSynced()
    }

    @Test fun readingElsewhereBringsAnArchivedArticleToThisDeviceBeforeGoingOffline() = test {
        val id = me.save("/long", Location.ARCHIVE).id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        elsewhere(Op.PatchDoc(id, PatchDocument(soon(), progress = 0.45)))
        app.engine.cycleFully()
        server.way(Way.REFUSE)
        assertEquals(listOf(id), app.offline.unfinished().first().map { it.article.id })
        assertEquals(listOf(id), app.db.wantedOffline(1).documents.map { it.id })
        assertTrue(app.db.wantedOffline(0).documents.isEmpty())
        assertTrue(app.offline.open(documentHere(id)!!) is Body.Ready)
        assertTrue(app.queued().isEmpty())
    }

    @Test fun aQueuedBookmarkSurvivesReopeningAndYieldsToNewerReadingElsewhere() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        val contentId = documentHere(id)!!.contentId
        val here = ReadingPosition(contentId, 100)
        val later = ReadingPosition(contentId, 150)
        server.way(Way.REFUSE)
        app.mutations.setProgress(id, 0.25, ReadingPosition(contentId, 50))
        app.mutations.setProgress(id, 0.35, here)
        assertEquals(1, app.queued().size)
        app.close()
        server.way(Way.OPEN)
        app = me.session()
        assertEquals(here, documentHere(id)!!.readingPosition)
        assertEquals(here, (app.queued().single() as Op.PatchDoc).body.readingPosition)
        elsewhere(Op.PatchDoc(id, PatchDocument(soon(), progress = 0.55, readingPosition = later)))
        app.sync()
        assertSynced()
        assertEquals(later, documentHere(id)!!.readingPosition)
        assertEquals(0.55, documentHere(id)!!.progress, 0.0)
    }

    @Test fun anOfflineRereadKeepsTheFurthestPercentageAndPreservesAnExplicitReset() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        val content = documentHere(id)!!.contentId
        server.way(Way.REFUSE)
        val at = System.currentTimeMillis()
        val writes = Writes(app.db)
        suspend fun read(time: Long, progress: Double, offset: Int? = null, body: Long = content) {
            val patch = PatchDocument(time, progress = progress, readingPosition = offset?.let { ReadingPosition(body, it) })
            writes.enqueue(listOf(Op.PatchDoc(id, patch)), time)
        }
        read(at, 0.8, 90)
        read(at + 1, 0.3, 30)
        read(at + 1, 0.6, 25)
        val combined = (app.queued().last() as Op.PatchDoc).body
        assertEquals(0.6, combined.progress)
        assertEquals(30, combined.readingPosition?.offset)
        assertEquals(0.8, documentHere(id)!!.progress, 0.0)
        read(at + 2, 0.0)
        read(at + 3, 0.2, 22)
        read(at + 4, 0.9, 99, content + 1)
        assertEquals(listOf(0.8, 0.6, 0.0, 0.2, 0.9), app.queued().map { (it as Op.PatchDoc).body.progress })
        assertEquals(0.2, documentHere(id)!!.progress, 0.0)
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals(22, documentHere(id)!!.readingPosition?.offset)
        assertEquals(0.2, documentHere(id)!!.progress, 0.0)
    }

    @Test fun aResetElsewhereBetweenOfflineBookmarksKeepsOnlyTheNewReading() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        val content = documentHere(id)!!.contentId
        server.way(Way.REFUSE)
        app.mutations.setProgress(id, 0.8, ReadingPosition(content, 90))
        val reset = soon()
        eventually("the new reading is after the reset") { System.currentTimeMillis() > reset }
        val here = ReadingPosition(content, 30)
        app.mutations.setProgress(id, 0.3, here)
        assertEquals(0.8, documentHere(id)!!.progress, 0.0)
        assertEquals(here, documentHere(id)!!.readingPosition)
        app.close()
        server.way(Way.OPEN)
        elsewhere(Op.PatchDoc(id, PatchDocument(reset, progress = 0.0)))
        app = me.session()
        app.sync()
        assertSynced()
        assertEquals(0.3, documentHere(id)!!.progress, 0.0)
        assertEquals(here, documentHere(id)!!.readingPosition)
    }

    @Test fun foldsProgressIntoOneRequest() = test {
        val id = me.save("/long").id
        app.sync()
        for (i in 1..9) app.mutations.setProgress(id, i / 10.0)
        assertEquals(1, app.queued().size)
        app.sync()
        assertEquals(0.9, me.api.document(id).data.progress, 0.0)
        assertSynced()
    }

    @Test fun aPageOfTheNetworkIsNoAnswer() = test {
        val id = me.save("/long").id
        app.sync()
        server.way(Way.PORTAL)
        val mark = app.mutations.mark(id, "a long thought")
        app.mutations.moveDocument(id, Location.LATER)
        repeat(3) { app.sync() }
        assertEquals(Phase.OFFLINE, app.engine.phase)
        assertEquals(2, app.queued().size)
        assertEquals("a long thought", highlightHere(mark)!!.note)
        assertEquals(emptyList<String>(), messages())
        val never = documentHere(id)!!.copy(id = uuidv7())
        assertEquals(Body.Offline, app.offline.open(never))
        server.way(Way.OPEN)
        app.sync()
        assertEquals("a long thought", me.library().second[mark]!!.note)
        assertSynced()
    }

    @Test fun aLostAnswerRepeatsNothing() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        app.sync()
        elsewhere(Op.PatchMark(mark, PatchHighlight(soon(), note = "theirs", noteWas = "")))
        app.mutations.editNote(mark, "", "mine")
        val saved = app.mutations.saveUrl(server.site.url + "/other")
        server.way(Way.LOSE)
        repeat(3) { app.sync() }
        server.way(Way.OPEN)
        app.sync()
        assertEquals("theirs\n\nmine", me.library().second[mark]!!.note)
        assertEquals(setOf(id, saved), me.library().first.keys)
        assertSynced()
    }

    @Test fun aDeletedPassageLeavesOneLocalCopyEvenWhenRecoveryIsRepeated() = test {
        val article = me.save("/long").id
        app.sync()
        val id = app.mutations.mark(article, "old")
        app.sync()
        val mark = highlightHere(id)!!
        val draft = Draft.from(mark, "old", "Remember the stream 🌊")
        app.drafts.hold(draft)
        elsewhere(Op.DeleteMark(id))
        app.sync()
        val title = documentHere(article)!!.title
        assertNull(highlightHere(id))
        repeat(2) { assertNull(app.drafts.store(draft, app.triage, app.messages)) }
        assertNull(app.drafts.of(id))
        assertTrue(app.queued().isEmpty())
        app.close()
        app = me.session()
        val stored = app.db.meta().valuesLike(Library.RECOVERED + "%").single()
        assertEquals(RecoveredHighlight(title, mark.quote, draft.to, mark.color, mark.tags), WireJson.decodeFromString<RecoveredHighlight>(stored))
        assertSynced()
        assertTrue(me.library().second.isEmpty())
    }

    @Test fun anUnreadableDraftStaysLocalAndDoesNotPreventAGoodNoteFromSyncing() = test {
        val article = me.save("/long").id
        app.sync()
        val id = app.mutations.mark(article)
        app.sync()
        app.close()
        val prefs = server.context.getSharedPreferences("drafts-${me.user.id}", android.content.Context.MODE_PRIVATE)
        val bad = """{"to":"a fragment""""
        val good = Draft(id, "", "a complete note")
        prefs.edit().putString(uuidv7(), bad).putString(id, WireJson.encodeToString(good)).apply()
        app = me.session()
        eventually("recovered both drafts") { app.drafts.all().isEmpty() && highlightHere(id)?.note == good.to }
        val stored = app.db.meta().valuesLike(Library.RECOVERED + "%").single()
        assertEquals(RecoveredHighlight("", "", bad, Ink.YELLOW, emptyList()), WireJson.decodeFromString<RecoveredHighlight>(stored))
        app.sync()
        assertSynced()
        assertEquals(good.to, me.library().second.values.single().note)
    }

    @Test fun copyingAnOlderRejectedNoteLeavesTheNewerDraftAlone() = test {
        val old = Draft(uuidv7(), "original", "a".repeat(Limit.NOTE.max + 1))
        app.drafts.hold(old)
        assertNull(app.drafts.store(old, app.triage, app.messages))
        val offer = app.messages.shown.value.last().action as Action.CopyNote
        assertTrue(offer.note == old.to)
        val current = old.copy(to = "newer text")
        app.drafts.hold(current)
        offer.copied()
        assertEquals(current, app.drafts.of(old.highlight))
    }

    @Test fun aLateFailureDoesNotOverwriteOrRemoveANewerDraft() = test {
        val current = Draft(uuidv7(), "original", "still typing")
        app.drafts.hold(current)
        val tooLong = current.copy(to = "a".repeat(Limit.NOTE.max + 1))
        assertNull(app.drafts.store(tooLong, app.triage, app.messages))
        assertTrue("a refused save overwrote the next edit", current == app.drafts.of(current.highlight))
        val missing = current.copy(to = "no longer in the library")
        assertNull(app.drafts.store(missing, app.triage, app.messages))
        assertEquals(current, app.drafts.of(current.highlight))
    }

    @Test fun importingTwiceConcurrentlyAddsEachMissingCopyOnceAndLeavesTheOutboxAlone() = test {
        val first = RecoveredHighlight("Original", "q", "original", Ink.PINK, listOf("walk"))
        val second = first.copy(note = "an extra thought")
        val key = Library.RECOVERED + uuidv7()
        app.db.meta().put(Meta(key, WireJson.encodeToString(first)))
        val results = coroutineScope { List(2) { async { app.mutations.keepRecovered(listOf(first, second, second)) } }.awaitAll() }
        assertEquals(listOf(0, 1), results.sorted())
        assertEquals(WireJson.encodeToString(first), app.db.meta().get(key))
        val copies = app.db.meta().like(Library.RECOVERED + "%").first()
        assertEquals(2, copies.size)
        assertTrue(copies.any { it.value == WireJson.encodeToString(second) })
        assertTrue(app.queued().isEmpty())
        assertTrue(app.library().second.isEmpty())
    }

    @Test fun twoRestoresOfARecoveredPassageKeepOneNewCopyAndTheExistingNote() = test {
        val id = me.save("/long").id
        app.sync()
        val earlier = app.mutations.mark(id, "another note")
        app.sync()
        server.way(Way.REFUSE)
        val key = Library.RECOVERED + uuidv7()
        val copy = RecoveredHighlight("Original", "q", "recovered", Ink.PINK, listOf("walk"))
        app.db.meta().put(Meta(key, WireJson.encodeToString(copy)))
        val results = coroutineScope { List(2) { async { app.mutations.restoreRecovered(id, key) } }.awaitAll() }
        assertEquals(1, results.count { it })
        assertEquals(1, app.queued().size)
        assertEquals(WireJson.encodeToString(copy), app.db.meta().get(key))
        app.mutations.clearRecovered(listOf(key))
        assertEquals("This local copy is unavailable or has no quote.", app.triage.change { restoreRecovered(id, key) })
        server.way(Way.OPEN)
        app.sync()
        val marks = me.library().second
        assertEquals(2, marks.size)
        assertEquals("another note", marks[earlier]?.note)
        assertEquals(1, marks.values.count(copy::matches))
        assertSynced()
    }

    @Test fun aReviewIsSentAndTheLatestOneCounts() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id, "mine")
        app.sync()
        val before = highlightHere(mark)!!
        val at = System.currentTimeMillis()
        app.mutations.markReviewed(mark)
        val here = highlightHere(mark)!!
        assertTrue("it shows at once", here.reviewedAt!! >= at)
        assertEquals(before, here.copy(reviewedAt = null))
        val earlier = minOf(at, before.highlightedAt) - 5_000
        elsewhere(Op.PatchMark(mark, PatchHighlight(earlier, reviewedAt = earlier)))
        app.sync()
        // The server caps a review at its own time when the device clock runs ahead.
        val synced = me.library().second.getValue(mark)
        assertTrue(synced.reviewedAt!! in (earlier + 1)..here.reviewedAt)
        assertEquals(before, synced.copy(reviewedAt = null))
        assertEquals(synced, highlightHere(mark))
        assertSynced()
    }

    @Test fun nobodyHearsOfTheReviewOfAHighlightThatIsGone() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        app.sync()
        elsewhere(Op.DeleteMark(mark))
        app.mutations.markReviewed(mark, 7)
        app.sync()
        assertEquals(emptyList<String>(), messages())
        assertNull(highlightHere(mark))
        assertSynced()
    }

    /** The first version did not keep when a highlight was looked at, so it passed over that. */
    @Test fun anUpdateFromTheFirstVersionKeepsWhatWaitsAndReadsTheRestAgain() = test {
        val id = me.save("/long").id
        val (seen, noted) = List(2) { uuidv7() }
        val at = 1_700_000_000_000L
        for (mark in listOf(seen, noted)) elsewhere(Op.PutMark(mark, CreateHighlight(id, "q", at)))
        elsewhere(Op.PatchMark(seen, PatchHighlight(at, reviewedAt = at)))
        app.sync()
        server.way(Way.REFUSE)
        app.mutations.editNote(noted, "", "typed before the update")
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"))

        server.way(Way.OPEN)
        app = me.session()
        val before = app.db.highlights().all().associateBy { it.id }
        assertEquals(mapOf(seen to "", noted to "typed before the update"), before.mapValues { it.value.note })
        assertTrue(before.values.all { it.reviewedAt == null })
        app.sync()
        val synced = me.library().second
        assertEquals(at, synced[seen]!!.reviewedAt)
        assertEquals("typed before the update", synced[noted]!!.note)
        assertSynced()
    }

    @Test fun anUpdateFromBeforeSubscriptionKindsKeepsFeedsAndUnsentEdits() = test {
        server.giveNewsletter()
        val feed = app.mutations.follow(server.site.feeds.first().url)
        app.sync()
        server.way(Way.REFUSE)
        app.mutations.editSubscription(feed, folder = "Unsent")
        val before = app.library().third
        assertEquals(setOf(SubscriptionKind.FEED, SubscriptionKind.NEWSLETTER), before.values.map { it.kind }.toSet())
        app.close()
        val file = server.context.getDatabasePath("doppio-${me.user.id}.db")
        asInVersion(file)
        SQLiteDatabase.openDatabase(file.path, null, SQLiteDatabase.OPEN_READWRITE).use { db ->
            db.execSQL("ALTER TABLE subscriptions DROP COLUMN kind")
        }

        server.way(Way.OPEN)
        app = me.session()
        assertEquals(before, app.library().third)
        assertEquals(1, app.queued().size)
        app.sync()
        assertEquals("Unsent", me.library().third.getValue(feed).folder)
        assertSynced()
    }

    @Test fun anUpgradePreservesOldTagRequestsAndStartsReadingAtZero() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        app.sync()
        server.way(Way.REFUSE)
        val queued = listOf(
            Op.PatchDoc(id, PatchDocument(soon(), tags = listOf("journey"))),
            Op.PatchMark(mark, PatchHighlight(soon(), tags = listOf("morning"))),
        )
        Writes(app.db).enqueue(queued, soon())
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"), 3)
        server.way(Way.OPEN)
        app = me.session()
        assertEquals("0", app.db.meta().get(Library.CURSOR))
        assertEquals(queued, app.queued())
        app.sync()
        val (docs, marks) = me.library()
        assertEquals(listOf("journey"), docs.getValue(id).tags)
        assertEquals(listOf("morning"), marks.getValue(mark).tags)
        assertSynced()
    }

    @Test fun upgradingFromVersionFourKeepsQueuedHighlightsAndDownloadedText() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        server.way(Way.REFUSE)
        val mark = app.mutations.mark(id, "on the train")
        val queued = app.queued()
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"), 4)
        server.way(Way.OPEN)
        app = me.session()
        server.way(Way.REFUSE)
        assertEquals("0", app.db.meta().get(Library.CURSOR))
        assertTrue(app.db.pins().ids().isEmpty())
        assertTrue(app.offline.open(documentHere(id)!!) is Body.Ready)
        app.mutations.pinOffline(id, true)
        assertEquals(queued, app.queued())
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals("on the train", me.library().second.getValue(mark).note)
        assertEquals(listOf(id), app.db.pins().ids())
    }

    @Test fun theReaderAndBackgroundDownloadsShareOnePageRequest() = test {
        server.giveFiles()
        app.engine.cycleFully()
        val scan = app.db.documents().all().single { it.title == "scan" }
        val path = app.offline.pageImages(scan.id, scan.contentId).last()
        val before = server.requests().size
        val copies = coroutineScope { List(8) { async { app.images.open(path)!! } }.awaitAll() }
        assertTrue(copies.first().length() > 0L)
        assertEquals(1, copies.distinct().size)
        assertEquals(1, server.requests().drop(before).count { it == "GET $path" })
    }

    @Test fun aMissingScanPageIsRetriedAndUnpinningRemovesThePageList() = test {
        server.giveFiles()
        app.engine.cycleFully()
        val scan = app.db.documents().all().single { it.title == "scan" }
        server.way(Way.REFUSE)
        app.mutations.pinOffline(scan.id, true, pages = true)
        assertTrue(app.offline.pinnedDownloads().first().isEmpty())
        assertTrue(app.queued().isEmpty())
        server.way(Way.OPEN)
        app.engine.cycleFully()
        val pin = app.offline.pinnedDownloads().first().single()
        val paths = app.db.pins().pageImages(scan.id, scan.contentId)
        assertTrue(pin.pages)
        assertEquals(2, paths.size)
        assertTrue(paths.all(app.images::has))
        server.way(Way.REFUSE)
        assertTrue(app.images.open(paths.last())!!.delete())
        assertEquals(1, app.offline.downloads().first().media.getValue(pin.id).stored)
        assertTrue(app.offline.pinnedDownloads().first().isEmpty())
        assertFalse(app.offline.retryMedia(pin))
        server.way(Way.OPEN)
        assertTrue(app.offline.retryMedia(pin))
        assertTrue(app.offline.downloads().first().media.getValue(pin.id).complete)
        app.mutations.pinOffline(scan.id, false)
        assertTrue(app.db.pins().pinnedPages().isEmpty())
        assertTrue(app.db.pins().pageImages(scan.id, scan.contentId).isEmpty())
        assertSynced()
    }

    @Test fun aPhoneBehindTheUploadClockKeepsItsFirstOfflinePage() = test {
        server.giveFiles()
        app.engine.cycleFully()
        val scan = app.db.documents().all().single { it.title == "scan" }
        server.way(Way.REFUSE)
        val at = scan.sortAt - 5_000
        val first = Op.PatchDoc(scan.id, PatchDocument(at, progress = 0.5))
        Writes(app.db).enqueue(listOf(first), at)
        assertEquals(0.5, documentHere(scan.id)!!.progress, 0.0)
        assertEquals(listOf(first), app.queued())
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals(0.5, me.api.document(scan.id).data.progress, 0.0)
        elsewhere(Op.PatchDoc(scan.id, PatchDocument(at + 1, progress = 0.0)))
        elsewhere(first)
        app.sync()
        assertSynced()
        assertEquals(0.0, documentHere(scan.id)!!.progress, 0.0)
    }

    @Test fun versionEightKeepsPinnedPagesAndAnOfflineBookmarkWhenPageListsMove() = test {
        server.giveFiles()
        app.engine.cycleFully()
        val scan = app.db.documents().all().single { it.title == "scan" }
        app.mutations.pinOffline(scan.id, true, pages = true)
        app.engine.cycleFully()
        val pages = app.db.pins().pageImages(scan.id, scan.contentId)
        assertEquals(2, pages.size)
        server.way(Way.REFUSE)
        app.mutations.setProgress(scan.id, 0.5)
        val pending = app.queued()
        assertTrue(pending.isNotEmpty())
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"), 8)
        server.way(Way.OPEN)
        app = me.session()
        server.way(Way.REFUSE)
        assertEquals("0", app.db.meta().get(Library.CURSOR))
        assertEquals(pending, app.queued())
        assertTrue(app.db.pins().includesPages(scan.id))
        assertEquals(pages, app.offline.pageImages(scan.id, scan.contentId))
        assertTrue(pages.all(app.images::has))
        assertEquals(0.5, documentHere(scan.id)!!.progress, 0.0)
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals(0.5, me.library().first.getValue(scan.id).progress, 0.0)
        assertTrue(app.db.pins().includesPages(scan.id))
        assertEquals(pages, app.db.pins().pageImages(scan.id, scan.contentId))
    }

    @Test fun versionSevenKeepsPendingNotesAndScannedPagesWhileRereadingReviewIntervals() = test {
        server.giveFiles()
        val id = me.save("/long").id
        app.engine.cycleFully()
        val scan = app.db.documents().all().single { it.title == "scan" }
        app.mutations.pinOffline(scan.id, true, pages = true)
        val mark = app.mutations.mark(id)
        app.engine.cycleFully()
        val pages = app.db.pins().pageImages(scan.id, scan.contentId)
        assertEquals(2, pages.size)
        val at = soon()
        elsewhere(Op.PatchMark(mark, PatchHighlight(at, reviewedAt = at, reviewIntervalDays = 7)))
        server.way(Way.REFUSE)
        app.mutations.editNote(mark, "", "Waiting for signal")
        val queued = app.queued()
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"), 7)
        server.way(Way.OPEN)
        app = me.session()
        server.way(Way.REFUSE)
        assertEquals("0", app.db.meta().get(Library.CURSOR))
        assertEquals(queued, app.queued())
        assertEquals(pages, app.db.pins().pageImages(scan.id, scan.contentId))
        assertTrue(pages.all(app.images::has))
        assertNull(highlightHere(mark)!!.reviewIntervalDays)
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        val after = highlightHere(mark)!!
        assertEquals("Waiting for signal", after.note)
        assertEquals(7, after.reviewIntervalDays)
    }

    @Test fun upgradingFromVersionSixPreservesTheBookmarkAndANormalPin() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        server.way(Way.REFUSE)
        app.mutations.pinOffline(id, true)
        val position = ReadingPosition(documentHere(id)!!.contentId, 2077)
        app.mutations.setProgress(id, 0.23, position)
        val queued = app.queued()
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"), 6)
        server.way(Way.OPEN)
        app = me.session()
        assertEquals("0", app.db.meta().get(Library.CURSOR))
        assertEquals(listOf(id), app.db.pins().ids())
        assertEquals(queued, app.queued())
        assertEquals(position, documentHere(id)!!.readingPosition)
        app.sync()
        assertSynced()
        assertEquals(position, me.library().first.getValue(id).readingPosition)
    }

    @Test fun upgradingFromVersionFiveKeepsPinsProgressAndPendingNotes() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        server.way(Way.REFUSE)
        app.mutations.pinOffline(id, true)
        app.mutations.setProgress(id, 0.45)
        val mark = app.mutations.mark(id, "read on the train")
        val queued = app.queued()
        app.close()
        asInVersion(server.context.getDatabasePath("doppio-${me.user.id}.db"), 5)
        server.way(Way.OPEN)
        app = me.session()
        server.way(Way.REFUSE)
        assertEquals("0", app.db.meta().get(Library.CURSOR))
        assertEquals(listOf(id), app.db.pins().ids())
        assertEquals(queued, app.queued())
        assertTrue(app.offline.open(documentHere(id)!!) is Body.Ready)
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals("read on the train", me.library().second.getValue(mark).note)
        assertEquals(0.45, me.library().first.getValue(id).progress, 0.0)
    }

    /** Puts the library in the tables of an earlier version, as its schema file has them, and leaves out what they have no room for. */
    private fun asInVersion(file: File, version: Int = 1) {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val schema = assets.open("doppio.android.store.Library/$version.json").use { Json.parseToJsonElement(it.reader().readText()) }.jsonObject["database"]!!.jsonObject
        fun JsonObject.text(name: String) = getValue(name).jsonPrimitive.content
        SQLiteDatabase.openDatabase(file.path, null, SQLiteDatabase.OPEN_READWRITE).use { db ->
            if (version < 7) db.execSQL("DROP TABLE IF EXISTS pdf_pages")
            if (version < 5) db.execSQL("DROP TABLE IF EXISTS pins")
            for (table in schema["entities"]!!.jsonArray.map { it.jsonObject }) {
                val name = table.text("tableName")
                val columns = table["fields"]!!.jsonArray.joinToString { it.jsonObject.text("columnName") }
                db.execSQL("ALTER TABLE $name RENAME TO new_$name")
                db.execSQL(table.text("createSql").replace("\${TABLE_NAME}", name))
                db.execSQL("INSERT INTO $name ($columns) SELECT $columns FROM new_$name")
                db.execSQL("DROP TABLE new_$name")
                for (index in table["indices"]?.jsonArray.orEmpty()) db.execSQL(index.jsonObject.text("createSql").replace("\${TABLE_NAME}", name))
            }
            for (query in schema["setupQueries"]!!.jsonArray) db.execSQL(query.jsonPrimitive.content)
            db.version = version
        }
    }

    @Test fun keepsBothNotesWhereverTheyWereWritten() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        app.sync()
        elsewhere(Op.PatchMark(mark, PatchHighlight(soon(), note = "theirs", noteWas = "")))
        app.mutations.editNote(mark, "", "mine")
        app.mutations.editNote(mark, "mine", "mine, longer")
        app.sync()
        assertEquals("theirs\n\nmine, longer", me.library().second[mark]!!.note)
        assertSynced()
        assertEquals("theirs\n\nmine, longer\n\nstale", app.mutations.editNote(mark, "", "stale"))
    }

    @Test fun twoEditsOfANoteAtOnceKeepBoth() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        coroutineScope { listOf("one", "two").map { async { app.mutations.editNote(mark, "", it) } }.awaitAll() }
        assertEquals(setOf("one", "two"), highlightHere(mark)!!.note.split("\n\n").toSet())
    }

    @Test fun refusesWhatTheServerWouldRefuse() = test {
        val id = me.save("/long").id
        app.sync()
        val mark = app.mutations.mark(id)
        app.sync()
        val long = "x".repeat(201)
        suspend fun refused(what: String, write: suspend Mutations.() -> Unit) {
            val message = try { app.mutations.write(); null } catch (e: Refused) { e.message }
            assertTrue("$message", message.orEmpty().contains(what))
        }
        refused("at most 64") { setDocumentTags(id, TagChange(emptyList(), listOf(long))) }
        refused("at most 64") { editHighlight(mark, tags = TagChange(emptyList(), listOf(long))) }
        refused("A feed name can have at most 200") { editSubscription("s", title = long) }
        refused("A folder name can have at most 200") { editSubscription("s", folder = long) }
        refused("A highlight can have at most 20,000") { createHighlight(id, "x".repeat(20_001), null, Ink.BLUE) }
        refused("A note can have at most 20,000") { editNote(mark, "", "x".repeat(20_001)) }
        refused("This highlight was deleted.") { editNote("missing", "", "mine") }
        assertEquals(emptyList<Op>(), app.queued())
    }

    @Test fun takesAMarkOnManyArticlesInAFewRequests() = test {
        val ids = (1..12).map { me.save("/p/$it").id }
        app.sync()
        app.mutations.setSeen(ids + List(1000) { uuidv7() }, true)
        assertEquals(2, app.queued().size)
        app.sync()
        assertTrue(me.library().first.values.all { it.seen })
        assertSynced()
    }

    @Test fun deletingAnUnrelatedHighlightWithTheArticleIdLeavesTheQueuedNoteEditAlone() = test {
        val article = me.save("/long").id
        val other = me.save("/long/300").id
        val mark = uuidv7()
        elsewhere(Op.PutMark(mark, CreateHighlight(article, "q", soon())))
        elsewhere(Op.PutMark(article, CreateHighlight(other, "q", soon())))
        app.sync()
        elsewhere(Op.DeleteMark(article))
        app.mutations.editNote(mark, "", "typed offline")
        val pending = app.queued()
        assertTrue(pending.single() is Op.PatchMark)
        Writes(app.db).applyServer(listOf(Change.MarkGone(article)))
        assertEquals(pending, app.queued())
        app.sync()
        assertEquals("typed offline", me.library().second.getValue(mark).note)
        assertSynced()
    }

    @Test fun aRestoreKeepsTheSourceArticleAndRequeuesSeveralBatchesOfMissingMarksOnce() = test {
        val id = me.save("/long").id
        val other = me.save("/long/320").id
        app.sync()
        val first = app.mutations.mark(other, "already synced")
        app.sync()
        server.way(Way.REFUSE)
        val template = highlightHere(first)!!
        val copies = List(1001) { template.copy(id = uuidv7(), documentId = id, note = "note $it") }
        app.db.highlights().put(copies)
        val fresh = app.mutations.mark(other, "unsent")
        val writes = Writes(app.db)
        val keep = setOf(Key(Kind.DOCUMENT, other), Key(Kind.HIGHLIGHT, first))
        assertTrue(writes.sweepMissing(keep, 200, soon()))
        assertFalse(writes.sweepMissing(keep, 201, soon()))
        val queued = app.queued().filterIsInstance<Op.PutMark>()
        assertEquals(copies.size + 1, queued.size)
        assertEquals(copies.associate { it.id to it.note } + (fresh to "unsent"), queued.associate { it.id to it.body.note })
        assertEquals(template, highlightHere(first))
        assertEquals(id, documentHere(id)?.id)
        assertEquals("201", app.db.meta().get(Library.CURSOR))
    }

    @Test fun aSubscriptionRenameRefreshesFilteredHighlightsWithoutAnEditToThePassage() = test {
        val feed = app.mutations.follow(server.site.feeds.first().url)
        app.sync()
        val article = app.library().first.values.first { it.subscriptionId == feed }
        val mark = app.mutations.mark(article.id)
        app.sync()
        val filter = HighlightFilter(publication = "Harbour News")
        val result = app.collection(null, filter, System.currentTimeMillis())
        var changed = false
        val found = withTimeout(15_000) {
            result.first { view ->
                if (!changed) {
                    assertEquals(0, view.count)
                    changed = true
                    elsewhere(Op.PatchFeed(feed, PatchSubscription(title = "Harbour News")))
                    app.sync()
                    false
                } else view.count > 0
            }
        }
        assertEquals(mark, found.groups.single().highlights.single().id)
        assertEquals(article.id, found.groups.single().document?.id)
        assertSynced()
    }

    @Test fun offlineSearchReachesTheLastBatchAndLooksUpTitlesOutsideIt() = test {
        val id = me.save("/long").id
        app.sync()
        server.way(Way.REFUSE)
        val first = documentHere(id)!!
        val mark = highlightHere(app.mutations.mark(id))!!
        val ids = List(520) { uuidv7() }.sorted()
        app.db.documents().put(ids.map { first.copy(id = it, title = if (it == ids.last()) "Last lighthouse" else "Sea") })
        app.db.highlights().put(ids.map { mark.copy(id = it, note = if (it == ids.last()) "Lighthouse at dusk" else "Bay") })

        val articles = app.db.searchLocal("lighthouse", SearchScope.ARTICLES, app.texts)
        assertEquals(ids.last(), (articles.single() as SearchHit.Doc).document.id)
        val notes = app.db.searchLocal("lighthouse", SearchScope.HIGHLIGHTS, app.texts)
        assertEquals(first.title, (notes.single() as SearchHit.Mark).documentTitle)
        assertEquals(articles + notes, app.db.searchLocal("lighthouse", SearchScope.ALL, app.texts))
        assertEquals(40, app.db.searchLocal("Bay", SearchScope.HIGHLIGHTS, app.texts).size)
    }

    @Test fun offlineSearchFindsDownloadedPassagesAndIgnoresMissingFiles() = test {
        val id = me.save("/long").id
        eventually("download ready") { me.library().first[id]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        val row = documentHere(id)!!
        assertFalse(row.excerpt.contains("120"))
        val file = File(server.context.filesDir, "${me.user.id}/texts/$id-${row.contentId}")
        assertTrue(file.exists())
        server.way(Way.REFUSE)
        val query = "paragraph 120"
        val found = app.db.searchLocal(query, SearchScope.ARTICLES, app.texts)
        assertEquals(1, found.size)
        assertEquals(id, (found.single() as SearchHit.Doc).document.id)
        assertTrue(app.db.searchLocal(query, SearchScope.HIGHLIGHTS, app.texts).isEmpty())
        assertEquals(1, app.db.searchLocal("a long article", SearchScope.ALL, app.texts).size)
        assertTrue(file.delete())
        assertTrue(app.db.searchLocal(query, SearchScope.ALL, app.texts).isEmpty())
    }

    @Test fun offlineSpaceGoesToLaterThenInboxThenUnseenFeedItemsNewestFirst() = test {
        val sample = me.save("/long").copy(contentState = ContentState.READY, seen = false)
        val later = sample.copy(location = Location.LATER, sortAt = 5)
        val book = later.copy(id = uuidv7(), kind = DocumentKind.BOOK, sortAt = 4, seen = true)
        val inbox = sample.copy(id = uuidv7(), sortAt = 9, seen = true)
        val newest = sample.copy(id = uuidv7(), location = Location.FEED, sortAt = 100, contentId = 42)
        val tied = newest.copy(id = uuidv7())
        val old = newest.copy(id = uuidv7(), sortAt = 50)
        val seen = newest.copy(id = uuidv7(), seen = true, sortAt = 200)
        val archived = sample.copy(id = uuidv7(), location = Location.ARCHIVE)
        val kindle = book.copy(id = uuidv7(), contentState = ContentState.NONE, sortAt = 500)
        app.db.documents().put(listOf(old, tied, archived, seen, inbox, kindle, book, later, newest))

        val order = listOf(later, book, inbox) + listOf(newest, tied).sortedByDescending { it.id } + old
        val expected = order.map { OfflineArticle(it.id, it.contentId) }
        for (budget in 0..7) assertEquals(expected.take(budget), app.db.wantedOffline(budget).documents)
        app.mutations.pinOffline(later.id, true)
        app.mutations.pinOffline(archived.id, true)
        val pins = listOf(expected.first(), OfflineArticle(archived.id, archived.contentId)).sortedBy { it.id }
        for (budget in 0..7) assertEquals(pins + expected.drop(1).take(budget), app.db.wantedOffline(budget).documents)
    }

    @Test fun aStalePinSelectionRollsBackTheEntireGroupAndNeverUnpinsAReplacement() = test {
        val original = me.save("/long")
        app.sync()
        server.way(Way.REFUSE)
        app.mutations.pinOffline(original.id, true)
        val docs = List(504) { original.copy(id = uuidv7()) }
        app.db.documents().put(docs)
        val batch = docs.associate { it.id to true }
        val old = uuidv7()
        app.db.replace(old, original.id)
        val problem = app.triage.change { editPins(batch + (old to false)) }
        assertTrue(problem.orEmpty().contains("list changed"))
        assertEquals(listOf(original.id), app.db.pins().ids())
        app.mutations.editPins(batch)
        assertEquals(batch.keys + original.id, app.db.pins().ids().toSet())
        app.mutations.editPins(batch.mapValues { false })
        assertEquals(listOf(original.id), app.db.pins().ids())
        assertTrue(app.queued().isEmpty())
    }

    @Test fun aPinFollowsADuplicateSaveAndSurvivesReopeningUntilDeletion() = test {
        val id = me.save("/long").id
        server.way(Way.REFUSE)
        val local = app.mutations.saveUrl(server.site.url + "/long")
        app.mutations.pinOffline(local, true)
        assertEquals(listOf(local), app.db.pins().ids())
        assertTrue(app.offline.pinnedDownloads().first().isEmpty())
        server.way(Way.OPEN)
        app.sync()
        assertSynced()
        assertEquals(listOf(id), app.db.pins().ids())
        elsewhere(Op.PatchDoc(id, PatchDocument(soon(), Location.ARCHIVE)))
        app.engine.cycleFully()
        assertEquals(listOf(id), app.db.wantedOffline(0).documents.map { it.id })
        app.close()
        app = me.session()
        server.way(Way.REFUSE)
        val saved = app.offline.downloads().first()
        assertEquals(id, saved.pins.single().id)
        assertEquals(documentHere(id)!!.contentId, saved.versions[id])
        assertTrue(saved.bytes > 0)
        assertTrue(app.offline.open(documentHere(id)!!) is Body.Ready)
        assertEquals(saved.pins, app.offline.pinnedDownloads().first())
        assertTrue(app.texts.fileFor(id, saved.pins.single().contentId).delete())
        assertTrue(app.offline.pinnedDownloads().first().isEmpty())
        app.mutations.deleteDocument(id)
        assertTrue(app.db.pins().ids().isEmpty())
        assertTrue(app.offline.downloads().first().versions.isEmpty())
    }

    @Test fun keepsArticlesToReadOffline() = test {
        val page = server.site.saved.first()
        val later = app.mutations.saveUrl(page.url, location = Location.LATER)
        eventually("fetched") { documentHere(later)!!.contentState == ContentState.READY }
        eventually("stored") { app.offline.stored() == 1 }
        server.way(Way.REFUSE)
        val body = app.offline.open(documentHere(later)!!) as Body.Ready
        assertTrue(body.html, body.html.contains("The wait is a choice"))
    }

    @Test fun syncRestoresAMissingOfflineArticleWithoutDownloadingItsNeighbors() = test {
        val ids = (1..2).map { me.save("/long/$it").id }
        eventually("both articles ready") { me.library().first.values.all { it.contentState == ContentState.READY } }
        app.engine.cycleFully()
        val first = app.db.contents().get(ids.first())!!
        val texts = File(server.context.filesDir, "${me.user.id}/texts")
        val file = File(texts, "${first.documentId}-${first.contentId}")
        val before = file.readText()
        assertTrue(file.delete())
        val requests = server.requests().size

        app.engine.cycleFully()
        server.way(Way.REFUSE)
        val restored = app.offline.open(documentHere(first.documentId)!!)
        assertTrue(restored is Body.Ready)
        assertEquals(before, (restored as Body.Ready).html)
        assertEquals(first.contentId, restored.contentId)
        assertTrue(app.offline.open(documentHere(ids.last())!!) is Body.Ready)
        assertEquals(
            listOf("GET /api/v1/documents/${first.documentId}/content"),
            server.requests().drop(requests).filter { it.endsWith("/content") },
        )
    }

    @Test fun anInterruptedDownloadKeepsThePreviousOfflineCopyUntilTheReplacementArrives() = test {
        val old = me.save("/long/1").id
        eventually("first article ready") { me.library().first[old]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        assertEquals(1, app.offline.stored())
        elsewhere(Op.PatchDoc(old, PatchDocument(soon(), Location.ARCHIVE)))
        val next = me.save("/long/2").id
        eventually("replacement ready") { me.library().first[next]?.contentState == ContentState.READY }
        app.db.documents().put(me.library().first.values.toList())

        server.way(Way.REFUSE)
        app.offline.sync()
        assertTrue("the previous article is still on disk", app.db.contents().get(old) != null)
        assertNull(app.db.contents().get(next))
        server.way(Way.OPEN)
        app.offline.sync()
        server.way(Way.REFUSE)
        assertTrue(app.offline.open(documentHere(next)!!) is Body.Ready)
        assertEquals(Body.Offline, app.offline.open(documentHere(old)!!))
    }

    @Test fun aLateDownloadCannotRestoreTheTextOfADeletedArticle() = test {
        val id = me.save("/long/1").id
        eventually("article ready") { me.library().first[id]?.contentState == ContentState.READY }
        server.way(Way.HOLD_CONTENT)
        try {
            app.sync()
            eventually("download in flight") { "GET /api/v1/documents/$id/content" in server.requests() }
            app.mutations.deleteDocument(id)
            assertNull(documentHere(id))
        } finally {
            server.way(Way.REFUSE)
        }
        app.engine.cycleFully()
        assertNull(app.db.contents().get(id))
        val texts = File(server.context.filesDir, "${me.user.id}/texts")
        assertTrue(texts.list()!!.none { it.startsWith("$id-") })
        assertNull(documentHere(id))
        assertEquals(1, app.queued().size)
    }

    @Test fun aPinAddedDuringADownloadProtectsTheArchivedTextFromEviction() = test {
        val old = me.save("/long/1").id
        eventually("article ready") { me.library().first[old]?.contentState == ContentState.READY }
        app.engine.cycleFully()
        elsewhere(Op.PatchDoc(old, PatchDocument(soon(), Location.ARCHIVE)))
        val next = me.save("/long/2").id
        eventually("next article ready") { me.library().first[next]?.contentState == ContentState.READY }
        server.way(Way.HOLD_CONTENT)
        try {
            app.sync()
            eventually("download in flight") { "GET /api/v1/documents/$next/content" in server.requests() }
            app.mutations.pinOffline(old, true)
        } finally {
            server.way(Way.REFUSE)
        }
        app.engine.cycleFully()
        assertTrue(app.queued().isEmpty())
        assertTrue(app.offline.open(documentHere(next)!!) is Body.Ready)
        assertTrue(app.offline.open(documentHere(old)!!) is Body.Ready)
    }

    @Test fun keepsArticlesOpenedOrHighlightedWhileAnotherDownloadIsInFlight() = test {
        val old = (1..3).map { me.save("/long/$it").id }
        eventually("original articles ready") { me.library().first.values.all { it.contentState == ContentState.READY } }
        app.engine.cycleFully()
        assertEquals(3, app.offline.stored())
        for (id in old) elsewhere(Op.PatchDoc(id, PatchDocument(System.currentTimeMillis(), Location.ARCHIVE)))
        val new = me.save("/long/4").id
        eventually("new article ready") { me.library().first[new]?.contentState == ContentState.READY }

        server.way(Way.HOLD_CONTENT)
        try {
            app.sync()
            eventually("new article in flight") { "GET /api/v1/documents/$new/content" in server.requests() }
            assertTrue(app.offline.open(documentHere(old[0])!!) is Body.Ready)
            app.mutations.mark(old[1])
        } finally {
            server.way(Way.REFUSE)
        }
        app.engine.cycleFully()
        assertTrue(app.offline.open(documentHere(new)!!) is Body.Ready)
        assertTrue(app.offline.open(documentHere(old[0])!!) is Body.Ready)
        assertTrue(app.offline.open(documentHere(old[1])!!) is Body.Ready)
        assertEquals(Body.Offline, app.offline.open(documentHere(old[2])!!))
    }

    @Test fun keepsThePicturesOfAnArticle() = test {
        app.mutations.follow(server.site.feeds.last().url)
        eventually("pictures", 40) {
            app.sync()
            val (_, images) = app.db.contents().all().run { size to flatMap { it.images } }
            images.isNotEmpty() && images.all { app.images.has(it) }
        }
    }

    /** Whatever happens in between, in the end this device and the server agree, and no highlight is lost. */
    @Test fun agreesInTheEnd() = test {
        val random = Random(20261222)
        val ids = (1..4).map { me.save("/p/$it").id }.toMutableList()
        app.sync()
        val made = mutableSetOf<String>()
        repeat(120) { step ->
            val id = ids.random(random)
            val here = app.library()
            when (random.nextInt(14)) {
                0 -> app.mutations.moveDocument(id, Location.entries.filter { it != Location.FEED }.random(random))
                1 -> app.mutations.setProgress(id, random.nextDouble())
                2 -> app.mutations.setSeen(ids.shuffled(random).take(2), random.nextBoolean())
                3 -> if (documentHere(id) != null) made += app.mutations.mark(id, "note $step")
                4 -> here.second.values.randomOrNull(random)?.let { app.mutations.editNote(it.id, it.note, "${it.note} $step") }
                5 -> ids += app.mutations.saveUrl("${server.site.url}/p/${random.nextInt(8)}")
                6 -> elsewhere(Op.PatchDoc(me.library().first.keys.random(random), PatchDocument(System.currentTimeMillis(), Location.LATER)))
                7 -> elsewhere(Op.PutMark(uuidv7(), CreateHighlight(me.library().first.keys.random(random), "theirs", System.currentTimeMillis())))
                8 -> me.library().second.values.randomOrNull(random)?.let {
                    elsewhere(Op.PatchMark(it.id, PatchHighlight(System.currentTimeMillis(), note = "theirs $step", noteWas = "")))
                }
                9 -> here.second.values.randomOrNull(random)?.let { app.mutations.markReviewed(it.id) }
                10 -> me.library().second.values.randomOrNull(random)?.let {
                    val at = System.currentTimeMillis() - random.nextLong(10_000)
                    elsewhere(Op.PatchMark(it.id, PatchHighlight(at, reviewedAt = at)))
                }
                else -> {
                    server.way(Way.entries.random(random))
                    app.sync()
                    server.way(Way.OPEN)
                }
            }
        }
        repeat(3) { app.sync() }
        assertSynced()
        val notes = me.library().second
        for (id in made) assertTrue("a highlight was lost", app.db.currentId(id) in notes)
    }
}
