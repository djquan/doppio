package doppio.android

import doppio.android.api.Anchor
import doppio.android.api.ContentState
import doppio.android.api.DocumentKind
import doppio.android.api.DocumentSource
import doppio.android.api.SearchHit
import doppio.android.api.SubscriptionKind
import doppio.android.text.Limit
import doppio.android.text.PageAddress
import doppio.android.text.SharedPage
import doppio.android.text.address
import doppio.android.text.age
import doppio.android.text.ago
import doppio.android.text.asText
import doppio.android.text.badTags
import doppio.android.text.byFolder
import doppio.android.text.byPlace
import doppio.android.text.clip
import doppio.android.text.countChars
import doppio.android.text.foldersOf
import doppio.android.text.fromKindle
import doppio.android.text.hostOf
import doppio.android.text.location
import doppio.android.text.mergeNote
import doppio.android.text.name
import doppio.android.text.origin
import doppio.android.text.pageAddress
import doppio.android.text.pageKey
import doppio.android.text.plural
import doppio.android.text.progressLabel
import doppio.android.text.readingTime
import doppio.android.text.LocalSearch
import doppio.android.text.sharedPage
import doppio.android.text.snippet
import doppio.android.text.terms
import doppio.android.text.tooLong
import doppio.android.text.uuidv7
import java.io.File
import java.time.Instant
import java.util.UUID
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val EMOJI = "😀"

@Serializable
private data class NoteCase(val name: String, val stored: String, val was: String, val typed: String, val kept: String)

/** The cases of web/src/lib and web/src/app/share.test.ts. */
class TextTest {
    @Test fun unfinishedReadingNeverRoundsToZeroOrComplete() {
        assertEquals("<1% read", progressLabel(0.001))
        assertEquals("56% read", progressLabel(0.558))
        assertEquals(">99% read", progressLabel(0.999))
    }

    @Test fun `a note keeps texts written apart, also when it is sent twice`() {
        val cases = Json.decodeFromString<List<NoteCase>>(File(System.getProperty("note.cases")!!).readText())
        assertTrue(cases.isNotEmpty())
        for ((name, stored, was, typed, kept) in cases) {
            assertEquals(name, kept, mergeNote(stored, was, typed))
            assertEquals("$name, sent twice", kept, mergeNote(kept, was, typed))
        }
    }

    @Test fun `limits count an emoji as one character, as the server does`() {
        assertEquals(3, countChars("a${EMOJI}b"))
        assertNull(tooLong(Limit.TAG, EMOJI.repeat(64)))
        assertEquals("A tag can have at most 64 characters. This one has 65.", tooLong(Limit.TAG, EMOJI.repeat(65)))
        assertEquals("A note can have at most 20,000 characters. This one has 20,001.", tooLong(Limit.NOTE, "x".repeat(20_001)))
        assertEquals(EMOJI.repeat(64), clip(EMOJI.repeat(70), Limit.TAG))
        assertEquals("short", clip("short", Limit.TAG))
    }

    @Test fun `limits take text of exactly the limit and refuse one more`() {
        for (limit in Limit.entries) {
            assertNull(tooLong(limit, "x".repeat(limit.max)))
            assertNotNull(tooLong(limit, "x".repeat(limit.max + 1)))
        }
        assertTrue(badTags(listOf("ok", "x".repeat(65)))!!.contains("at most 64 characters"))
        assertNull(badTags(List(50) { "t$it" }))
        assertEquals("There can be at most 50 tags.", badTags(List(51) { "t$it" }))
    }

    @Test fun `only web addresses can be saved`() {
        assertEquals(PageAddress.Good("https://a.test/x"), pageAddress(" https://a.test/x "))
        for (bad in listOf("", "a.test", "ftp://a.test", "javascript:alert(1)", "https://me:pw@a.test", "https://me@a.test")) {
            assertTrue(bad, pageAddress(bad) is PageAddress.Bad)
        }
    }

    @Test fun `a page is the same whatever follows it around`() {
        val key = pageKey("https://a.test/Post?id=1")
        assertEquals(key, pageKey("https://A.test/Post?id=1#part"))
        assertEquals(key, pageKey("https://a.test/Post?utm_source=x&id=1&fbclid=y"))
        assertEquals(pageKey("https://a.test/Post"), pageKey("https://a.test/Post?utm_source=x"))
        assertNotEquals(key, pageKey("https://a.test/post?id=1"))
        assertNotEquals(key, pageKey("https://a.test/Post?id=2"))
        assertEquals("nonsense", pageKey("nonsense"))
    }

    @Test fun `hosts are read without www`() {
        assertEquals("example.com", hostOf("https://www.example.com/a"))
        assertEquals("", hostOf(null))
        assertEquals("", hostOf("nonsense"))
    }

    @Test fun `ages are short, and become dates`() {
        val now = Instant.parse("2026-12-22T12:00:00Z").toEpochMilli()
        val hour = 3_600_000L
        assertEquals("now", age(now - 5_000, now))
        assertEquals("5 min", age(now - 5 * 60_000, now))
        assertEquals("3 h", age(now - 3 * hour, now))
        assertEquals("2 d", age(now - 48 * hour, now))
        assertEquals("just now", ago(now - 5_000, now))
        assertEquals("3 h ago", ago(now - 3 * hour, now))
        assertEquals("29 d ago", ago(now - 29 * 24 * hour, now))
        assertEquals("Apr 4, 2002", ago(Instant.parse("2002-04-04T12:00:00Z").toEpochMilli(), now))
    }

    @Test fun `reading time and plurals`() {
        assertEquals("10 min read", readingTime(2300))
        assertEquals("1 min read", readingTime(3))
        assertEquals("", readingTime(0))
        assertEquals("1 item", plural(1, "item"))
        assertEquals("3 items", plural(3, "item"))
    }

    @Test fun `folders and feeds are sorted by name, with feeds outside a folder last`() {
        val feeds = listOf(feed("Zebra", "News"), feed("Pour"), feed("Apple", "News"), feed("Dovetail", "Making"), feed("Blank", ""))
        assertEquals(
            listOf("Making" to listOf("Dovetail"), "News" to listOf("Apple", "Zebra"), null to listOf("Blank", "Pour")),
            byFolder(feeds).map { folder -> folder.name to folder.feeds.map { it.title } },
        )
        assertEquals(listOf("Making", "News"), foldersOf(feeds))
        assertEquals(emptyList<String>(), foldersOf(emptyList()))
    }

    @Test fun `the name of a feed is said once`() {
        assertEquals("The Verge", feed("The Verge - Full RSS for subscribers | The Verge").name)
        assertEquals("Pour", feed("Pour – all posts – Pour").name)
        assertEquals("Pour", feed("Pour | Pour").name)
        for (title in listOf("Bench Notes", "Pour - Coffee | Water", "Rock-and-roll", "A - B", "", " | ")) assertEquals(title, feed(title).name)
    }

    @Test fun `a newsletter is known by who sends it`() {
        val sender = feed("Kettle", kind = SubscriptionKind.NEWSLETTER, feedUrl = "mail:1/news@kettle.example")
        assertEquals("news@kettle.example", sender.address)
        assertEquals("https://Pour.example.org/feed", feed("Pour").address)
    }

    @Test fun `downloaded text matches tags and words across inline markup without exposing attributes`() {
        val doc = document(title = "The crossing").copy(tags = listOf("travel"))
        val html = """<p>Our <a title="1 > hidden" href="https://secret.test/">ca<em>fé</em></a> &amp; bakery</p><p>東京&#x6e2f;</p>"""
        fun find(q: String) = LocalSearch(q).run {
            addArticles(listOf(doc))
            addText(doc, html)
            results(emptyList())
        }
        assertEquals("Our café & bakery 東京港", find("travel café 東京").single().snippet.joinToString("") { it.text }.trim())
        assertTrue(find("hidden").isEmpty())
        assertTrue(find("secret").isEmpty())
        assertEquals(1, find("crossing").size)
    }

    @Test fun `searching here needs every word, in any order, ignoring case`() {
        val documents = listOf(document("1", "Espresso machines compared", "Pressure and boilers"), document("2", "Tea", "Leaves"))
        val highlights = listOf(highlight("h", "2", "A cup of Espresso is small", "note about tea"))
        fun search(query: String) = LocalSearch(query).run {
            addArticles(documents)
            addHighlights(highlights)
            results(documents.filter { it.id in titleIds })
        }
        assertEquals(listOf("1"), search("COMPARED espresso").map { (it as SearchHit.Doc).document.id })
        val hits = search("espresso")
        assertEquals(2, hits.size)
        assertEquals("Tea", (hits[1] as SearchHit.Mark).documentTitle)
        assertEquals(1, search("about tea").size)
        assertEquals(emptyList<SearchHit>(), search("  "))
    }

    @Test fun `a full page stops collecting rows and needs only matching article titles`() {
        val search = LocalSearch("tea", limit = 2)
        search.addArticles(listOf(document("1", "Tea", "")))
        search.addHighlights(listOf(highlight("a", "2", "Tea", ""), highlight("b", "3", "Tea", "")))
        search.addArticles(listOf(document("4", "Tea", "")))
        assertTrue(search.full)
        assertEquals(listOf("2"), search.titleIds)
        assertEquals(2, search.results(emptyList()).size)
    }

    @Test fun `a pasted passage uses twelve words of up to sixty four Unicode characters`() {
        val letter = "𐐀"
        assertEquals(listOf(letter.repeat(64)) + List(11) { "milk" }, terms(letter.repeat(10_000) + " milk".repeat(20)))
    }

    @Test fun `a snippet keeps whole Unicode characters at both edges`() {
        val text = "前🦉" + "木".repeat(69) + "針" + "川".repeat(138) + "🔖後"
        val parts = snippet(text, terms("針"))
        assertEquals("…" + text.drop(1).dropLast(1) + "…", parts.joinToString("") { it.text })
        assertEquals(listOf("針"), parts.filter { it.matched }.map { it.text })
    }

    @Test fun `a match by author or tag avoids showing unrelated private text`() {
        val search = LocalSearch("tidal")
        search.addArticles(listOf(document("1", "A river", "Another topic").copy(author = "Tidal pool")))
        search.addHighlights(listOf(highlight("a", "1", "A walk", "A personal thought").copy(tags = listOf("tidal"))))
        val hits = search.results(emptyList())
        assertEquals(listOf("Tidal pool", "tidal"), hits.map { hit -> hit.snippet.joinToString("") { it.text } })
        assertEquals(listOf("Tidal", "tidal"), hits.map { hit -> hit.snippet.first { it.matched }.text })
    }

    @Test fun `a snippet marks the match and trims long text`() {
        val parts = snippet("x".repeat(200) + " Needle (1) " + "y".repeat(200), terms("needle (1)"))
        assertEquals(listOf("Needle", "(1)"), parts.filter { it.matched }.map { it.text })
        assertEquals("…", parts.first().text)
        assertEquals("…", parts.last().text)
    }

    @Test fun `a shared page is found in the text, without the punctuation around it`() {
        assertEquals(SharedPage("https://a.test/2", "Hello"), sharedPage("Hello", "Read this https://a.test/2 now"))
        assertEquals("https://a.test/3?x=1&y=2#part", sharedPage(null, "https://a.test/3?x=1&y=2#part")?.url)
        assertEquals("https://a.test/ink", sharedPage(null, "\"Ink\" (https://a.test/ink).")?.url)
        assertEquals("https://a.test/Ink_(pen)", sharedPage(null, "See https://a.test/Ink_(pen), please")?.url)
        assertEquals("https://a.test/q", sharedPage(null, "“https://a.test/q”")?.url)
        assertEquals(SharedPage("https://a.test/4", null), sharedPage("https://a.test/4", "https://a.test/4"))
        assertEquals("", sharedPage(null, "just a thought")?.url)
        assertNull(sharedPage(null, null))
    }

    @Test fun `highlights of a Kindle book go by their location, and at the same one by their id`() {
        fun at(id: String, position: Long) = highlight(id, "b", highlightedAt = 9).copy(source = "kindle", position = position)
        assertEquals(listOf("x", "a", "b"), listOf(at("b", 28), at("x", 3), at("a", 28)).sortedWith(byPlace).map { it.id })
        val anchored = highlight("z", "a").copy(anchor = Anchor(1, 0, 4, "", ""))
        assertEquals(listOf("z", "m"), listOf(highlight("m", "a", highlightedAt = 5), anchored).sortedWith(byPlace).map { it.id })
        assertEquals("Location 3,034", at("a", 3034).location)
        assertEquals("", highlight("a", "d").location)
    }

    @Test fun `a note without a quote is copied alone`() {
        assertEquals("only this", highlight("a", "b", quote = "", note = "only this").asText)
        assertEquals("q", highlight("a", "b").asText)
        assertEquals("q\n\nn", highlight("a", "b", note = "n").asText)
    }

    @Test fun `a Kindle book is by its author, and an article from its site`() {
        val book = document(kind = DocumentKind.BOOK, contentState = ContentState.NONE).copy(source = DocumentSource.KINDLE, url = null, author = "Tomas Reyn")
        assertEquals("Tomas Reyn", book.origin)
        assertTrue(book.fromKindle)
        val epub = book.copy(source = DocumentSource.FILE, siteName = null)
        assertEquals("", epub.origin)
        assertTrue("a book that was sent as a file has a text", !epub.fromKindle)
        assertEquals("a.test", document().copy(author = "Someone").origin)
    }

    @Test fun `ids sort by the time they were made`() {
        val ids = listOf(1L, 1_700_000_000_000, 1_800_000_000_000).map { uuidv7(it) }
        assertEquals(ids, ids.sorted())
        for (id in ids) assertEquals(7 to 2, UUID.fromString(id).run { version() to variant() })
    }
}
