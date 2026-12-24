package doppio.android

import doppio.android.api.Change
import doppio.android.api.ContentState
import doppio.android.api.CreateHighlight
import doppio.android.api.DocumentKind
import doppio.android.api.Failure
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.MarkSeen
import doppio.android.api.PatchDocument
import doppio.android.api.PatchHighlight
import doppio.android.api.PatchSubscription
import doppio.android.api.SaveDocument
import doppio.android.api.Subscribe
import doppio.android.api.SyncPage
import doppio.android.api.WireJson
import doppio.android.store.imagesIn
import doppio.android.sync.Key
import doppio.android.sync.Kind
import doppio.android.sync.Op
import doppio.android.sync.Rows
import doppio.android.sync.Verdict
import doppio.android.sync.backoffMs
import doppio.android.sync.classify
import doppio.android.sync.keyIn
import doppio.android.sync.planContent
import doppio.android.sync.readChange
import doppio.android.sync.reapply
import doppio.android.sync.wantedOffline
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ClassifyTest {
    private val patch = Op.PatchDoc("a", PatchDocument(at = 1, seen = true))
    private val delete = Op.DeleteMark("h")
    private val follow = Op.Follow("s", 1, Subscribe("https://x.test/f"))

    private fun refused(status: Int, code: String, after: Long? = null) = Failure.Refused(status, code, code, after)

    @Test fun `401 waits for a sign in`() = assertEquals(Verdict.SignedOut, classify(patch, refused(401, "unauthorized")))

    @Test fun `no answer, a busy server and an error are tried again`() {
        assertEquals(Verdict.Wait(offline = true), classify(patch, Failure.Unreachable()))
        assertEquals(Verdict.Wait(offline = false, 5000), classify(patch, refused(429, "rate_limited", 5000)))
        assertEquals(Verdict.Hold(), classify(patch, refused(500, "internal")))
    }

    @Test fun `what can never succeed is dropped, with a word about it`() {
        for ((status, code) in listOf(400 to "invalid", 404 to "not_found", 409 to "conflict", 413 to "too_large")) {
            assertEquals(Verdict.Drop("The server refused a change to an article, so it was undone."), classify(patch, refused(status, code)))
        }
    }

    @Test fun `a refusal because of where it seems to come from keeps the change`() =
        assertEquals(Verdict.Wait(offline = false), classify(patch, refused(403, "forbidden")))

    @Test fun `a refusal that only a later version knows keeps the change`() =
        assertEquals(Verdict.Hold(), classify(patch, refused(422, "needs_newer_app")))

    @Test fun `a 404 with an unknown code keeps a deletion queued`() =
        assertEquals(Verdict.Hold(), classify(delete, refused(404, "needs_newer_app")))

    @Test fun `edits wait when an upstream service fails`() =
        assertEquals(Verdict.Hold(5000), classify(patch, refused(502, "upstream", 5000)))

    @Test fun `deleting what is gone is done`() = assertEquals(Verdict.Done, classify(delete, refused(404, "not_found")))

    @Test fun `nobody hears of the place in an article that is gone`() {
        val place = Op.PatchDoc("a", PatchDocument(at = 1, progress = 0.4))
        assertEquals(Verdict.Done, classify(place, refused(404, "not_found")))
        assertEquals(Verdict.Drop("The server refused a change to an article, so it was undone."), classify(place, refused(400, "invalid")))
    }

    @Test fun `nobody hears of the review of a highlight that is gone, but of every other change to it`() {
        val gone = refused(404, "not_found")
        assertEquals(Verdict.Done, classify(Op.PatchMark("h", PatchHighlight(at = 1, reviewedAt = 1)), gone))
        for (body in listOf(PatchHighlight(at = 1, note = "n", reviewedAt = 1), PatchHighlight(at = 1, color = Ink.BLUE), PatchHighlight(at = 1))) {
            assertEquals(Verdict.Drop("The server refused a change to a highlight, so it was undone."), classify(Op.PatchMark("h", body), gone))
        }
    }

    @Test fun `a feed that cannot be reached is not tried forever`() =
        assertEquals(Verdict.Drop("That feed could not be reached, so it was not followed."), classify(follow, refused(502, "upstream")))

    @Test fun `waits double from one second up to a minute, or as long as the server asks`() {
        assertEquals(listOf(1000L, 2000, 4000, 8000, 60_000), listOf(0, 1, 2, 3, 10).map { backoffMs(it) })
        assertEquals(30_000L, backoffMs(0, 30_000))
    }
}

class OpTest {
    private fun rows() = Rows(mutableMapOf("d" to document("d")), mutableMapOf("h" to highlight("h", "d", note = "theirs")))

    /** Requests are stored in this form, so an update of the app has to read them. */
    @Test fun `every request reads back what was stored`() {
        val ops = listOf(
            Op.SaveDoc("d", SaveDocument("https://a.test", 1, "T", Location.LATER, listOf("x"))),
            Op.PatchDoc("d", PatchDocument(1, Location.ARCHIVE, true, 0.5, emptyList())),
            Op.SetSeen(MarkSeen(listOf("d"), false, 1)),
            Op.DeleteDoc("d"),
            Op.PutMark("h", CreateHighlight("d", "q", 1, null, Ink.PINK, "n", listOf("x"))),
            Op.PatchMark("h", PatchHighlight(1, Ink.BLUE, "n", "", listOf("x"), 1)),
            Op.DeleteMark("h"),
            Op.Follow("s", 1, Subscribe("https://a.test/feed", null, "News")),
            Op.PatchFeed("s", PatchSubscription("T", "")),
            Op.Unfollow("s"),
        )
        for (op in ops) assertEquals(op, WireJson.decodeFromString(Op.serializer(), WireJson.encodeToString(Op.serializer(), op)))
        assertEquals(
            """{"type":"patchHighlight","id":"h","body":{"at":1,"note":"n","note_was":""}}""",
            WireJson.encodeToString(Op.serializer(), Op.PatchMark("h", PatchHighlight(1, note = "n", noteWas = ""))),
        )
    }

    @Test fun `a review only moves forward and changes nothing else`() {
        val rows = rows()
        fun review(at: Long) = Op.PatchMark("h", PatchHighlight(at, reviewedAt = at)).effect(rows)
        review(5)
        review(3)
        assertEquals(highlight("h", "d", note = "theirs", reviewedAt = 5), rows.highlights["h"])
        Op.PatchMark("h", PatchHighlight(9, color = Ink.BLUE)).effect(rows)
        assertEquals(5L, rows.highlights["h"]!!.reviewedAt)
    }

    @Test fun `a queued note merges with the server's row, and only once`() {
        val edit = Op.PatchMark("h", PatchHighlight(1, note = "mine", noteWas = ""))
        val fresh = rows().also { reapply(it, listOf(edit), fromServer = listOf("h")) }
        assertEquals("theirs\n\nmine", fresh.highlights["h"]!!.note)
        val shown = rows().also { reapply(it, listOf(edit)) }
        assertEquals("theirs", shown.highlights["h"]!!.note)
    }

    @Test fun `edits of a highlight that is still to be made apply on top of it`() {
        val rows = Rows(mutableMapOf("d" to document("d")))
        val make = Op.PutMark("n", CreateHighlight("d", "q", 1, note = "one"))
        reapply(rows, listOf(make, Op.PatchMark("n", PatchHighlight(2, note = "two", noteWas = "one"))))
        assertEquals("two", rows.highlights["n"]!!.note)
    }

    @Test fun `a highlight needs its article`() {
        val rows = Rows().also { Op.PutMark("n", CreateHighlight("gone", "q", 1)).effect(it) }
        assertTrue(rows.highlights.isEmpty())
    }

    @Test fun `deleting an article takes its highlights along`() {
        val rows = rows().also { Op.DeleteDoc("d").effect(it) }
        assertTrue(rows.documents.isEmpty() && rows.highlights.isEmpty())
    }

    @Test fun `an empty folder takes the feed out, and an empty name changes nothing`() {
        val rows = Rows(subscriptions = mutableMapOf("s" to feed("s", "News")))
        Op.PatchFeed("s", PatchSubscription(title = "", folder = "")).effect(rows)
        assertEquals("s" to null, rows.subscriptions["s"]!!.run { title to folder })
    }

    @Test fun `a request follows the row it is about`() {
        assertEquals(Op.SetSeen(MarkSeen(listOf("x", "b"), true, 1)), Op.SetSeen(MarkSeen(listOf("a", "b"), true, 1)).rewrite("a", "x"))
        assertEquals("x", Op.PutMark("h", CreateHighlight("a", "q", 1)).rewrite("a", "x").body.documentId)
        assertEquals(Op.DeleteDoc("b"), Op.DeleteDoc("b").rewrite("a", "x"))
    }
}

class ChangesTest {
    @Test fun `a change that only a newer app knows does not take the page with it`() {
        val page = WireJson.decodeFromString<SyncPage>(
            """{"changes":[{"type":"review","review":{"id":"r"}},{"type":"document_deleted","id":"d"},
               {"type":"highlight","highlight":{"id":"h","color":"ultraviolet"}}],"cursor":7,"has_more":false}""",
        )
        assertEquals(listOf(null, Change.DocGone("d"), null), page.changes.map(::readChange))
        assertEquals("its row is still on the server", listOf(Key(Kind.HIGHLIGHT, "h")), page.changes.mapNotNull(::keyIn))
    }
}

/** The cases of web/src/sync/content.test.ts. */
class OfflineTest {
    @Test fun `later comes first, then the inbox, then unseen feed items, newest first`() {
        val later = document(location = Location.LATER, sortAt = 5)
        val inbox = document(location = Location.INBOX, sortAt = 9)
        val new = document(location = Location.FEED, sortAt = 100)
        val old = document(location = Location.FEED, sortAt = 50)
        val seen = document(location = Location.FEED, seen = true, sortAt = 200)
        val archived = document(location = Location.ARCHIVE)
        val book = document(kind = DocumentKind.BOOK, location = Location.LATER, sortAt = 4)
        val kindle = document(kind = DocumentKind.BOOK, contentState = ContentState.NONE)
        assertEquals(listOf(later, book, inbox, new, old), wantedOffline(listOf(old, archived, seen, inbox, kindle, book, later, new)))
    }

    private val wanted = List(5) { document("w$it") }

    @Test fun `what is missing or out of date is fetched, up to the budget`() {
        val plan = planContent(wanted, mapOf("w0" to 1L, "w1" to 0L), emptySet(), budget = 3)
        assertEquals(listOf("w1", "w2"), plan.fetch)
    }

    @Test fun `what fell out of the budget goes, but never what has a highlight waiting`() {
        val plan = planContent(wanted, mapOf("w0" to 1L, "w4" to 1L, "old1" to 1L, "old2" to 1L), setOf("old2", "w4"), budget = 2)
        assertEquals(listOf("old1"), plan.evict)
    }

    @Test fun `images of Doppio are found once each`() {
        val html = """<p><img src="/api/v1/images/sig/https%3A%2F%2Fx%2Fa.png?x=1&amp;y=2" alt=""><img src="/api/v1/images/sig/b"><img src="/api/v1/images/sig/b"><img src="https://evil/c.png"></p>"""
        assertEquals(listOf("/api/v1/images/sig/https%3A%2F%2Fx%2Fa.png?x=1&y=2", "/api/v1/images/sig/b"), imagesIn(html))
        assertNull(imagesIn("<p>none</p>").firstOrNull())
    }
}
