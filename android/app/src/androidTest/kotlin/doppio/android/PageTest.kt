package doppio.android

import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import doppio.android.api.Anchor
import doppio.android.api.Ink
import doppio.android.api.ReadingPosition
import doppio.android.api.WireJson
import doppio.android.session.Session
import doppio.android.sync.Body
import doppio.android.ui.Line
import doppio.android.ui.Look
import doppio.android.ui.Page
import doppio.android.ui.PageBody
import doppio.android.ui.PageEvent
import doppio.android.ui.PageMark
import doppio.android.ui.PageState
import doppio.android.ui.Picked
import doppio.android.ui.Start
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.random.Random
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The article page in the WebView of the device, with the bodies the server is tested with. */
class PageTest {
    @get:Rule val server = TestServer()
    private lateinit var scenario: ActivityScenario<ComponentActivity>
    private lateinit var session: Session
    private lateinit var page: Page
    /** What the newest page said. An older one may still have something to say. */
    private var heard = CopyOnWriteArrayList<PageEvent>()
    private val fixtures = InstrumentationRegistry.getInstrumentation().context.assets

    @Before fun open() {
        session = runBlocking { server.admin().session() }
        scenario = ActivityScenario.launch(ComponentActivity::class.java)
    }

    @After fun close() {
        if (::scenario.isInitialized) scenario.close()
    }

    private fun fixture(name: String) = fixtures.open(name).use { it.readBytes().decodeToString() }

    private inline fun <reified T : PageEvent> last() = heard.filterIsInstance<T>().lastOrNull()

    private fun load() {
        val said = CopyOnWriteArrayList<PageEvent>()
        heard = said
        scenario.onActivity {
            page = Page(it, session.images, browse = {}, gone = {}) { event -> said += event }
            assertTrue("the reader can receive WebView messages", page.start())
            it.setContentView(page)
        }
        until("the page is ready") { last<PageEvent.Ready>() != null }
    }

    private fun show(html: String, marks: List<PageMark> = emptyList(), start: Start = Start(), contentId: Long = 1, top: Float = 0f, book: Boolean = false) = scenario.onActivity {
        val state = PageState(
            title = "Title", byline = emptyList(), feed = null, tags = emptyList(), notice = null, body = PageBody("d", contentId), book = book, highlights = marks,
            next = null, archivable = false, look = Look("light", "m", "m", 1f, top, 0f), start = start,
        )
        page.show(state, Body.Ready(contentId, html))
    }

    private fun begin(html: String, marks: List<PageMark> = emptyList(), start: Start = Start(), contentId: Long = 1, book: Boolean = false) {
        load()
        show(html, marks, start, contentId, book = book)
        until("the text is there") { last<PageEvent.Started>() != null }
    }

    private fun select(from: Int, to: Int, quote: String): Picked {
        page.ask(
            """(() => {
                const walk = document.createTreeWalker(document.getElementById('body'), NodeFilter.SHOW_TEXT);
                const range = document.createRange();
                let at = 0, begun = false;
                while (walk.nextNode()) {
                    const next = at + walk.currentNode.data.length;
                    if (!begun && $from < next) { range.setStart(walk.currentNode, $from - at); begun = true; }
                    if (begun && $to <= next) { range.setEnd(walk.currentNode, $to - at); break; }
                    at = next;
                }
                getSelection().removeAllRanges();
                getSelection().addRange(range);
            })()""",
        )
        until("$from to $to is selected: $quote") { last<PageEvent.Selection>()?.picked?.quote?.trim() == quote }
        return last<PageEvent.Selection>()!!.picked!!
    }

    private val text get() = page.string("document.getElementById('body').textContent")
    private fun marked(id: String) = page.string("[...document.querySelectorAll('mark[data-hid=\"$id\"]')].map(m => m.textContent).join('')")

    @Test fun countsTextAsTheServerDoes() {
        val names = fixtures.list("")!!.filter { it.endsWith(".html") }
        assertTrue("the fixtures are there", names.size >= 14)
        for (name in names) {
            val expected = fixture(name.replace(".html", ".txt"))
            begin(fixture(name))
            assertEquals(name, expected, text)
        }
    }

    @Test fun theTextAroundASelectionKeepsOnlyWholeCharacters() {
        val before = "a".repeat(31)
        val after = "b".repeat(31)
        begin("<p>🚲${before}tree${after}🚲</p>")
        val picked = select(33, 37, "tree")
        assertEquals(before, picked.anchor.prefix)
        assertEquals(after, picked.anchor.suffix)
    }

    @Test fun aSelectionBecomesTheSameTextAgainInEveryBody() {
        val random = Random(8)
        for (name in fixtures.list("")!!.filter { it.endsWith(".html") }) {
            val expected = fixture(name.replace(".html", ".txt"))
            if (expected.isBlank()) continue
            begin(fixture(name))
            repeat(6) { round ->
                val from = whole(expected, random.nextInt(expected.length))
                val to = whole(expected, random.nextInt(from, expected.length) + 1)
                if (expected.substring(from, to).isBlank()) return@repeat
                val told = "$name $from to $to: ${expected.substring(from, to)}"
                val picked = select(from, to, expected.substring(from, to).trim())
                val anchor = picked.anchor
                assertEquals(told, expected.substring(anchor.start, anchor.end), picked.quote)
                show(fixture(name), listOf(PageMark("m$round", picked.quote, anchor, Ink.BLUE)))
                until("$told is marked") { marked("m$round") == picked.quote }
                assertEquals("$told, and the text is the same", expected, text)
            }
        }
    }

    /** Never cut a pair of surrogates, as no person can. */
    private fun whole(text: String, at: Int) = if (at in 1 until text.length && text[at].isLowSurrogate()) at + 1 else at

    @Test fun findsAHighlightAgainInANewerTextAndTellsWhatIsLost() {
        val marks = listOf(
            PageMark("moved", "two spouts", Anchor(1, 0, 10, "", " and"), Ink.PINK),
            PageMark("lost", "three spouts", Anchor(1, 20, 32, "", ""), Ink.PINK),
        )
        begin("<p>One basket, <em>two</em> spouts and a cup.</p>", marks, contentId = 2)
        assertEquals("two spouts", marked("moved"))
        assertEquals(setOf("lost"), last<PageEvent.Unplaced>()!!.ids)
    }

    @Test fun findsALongQuoteAfterTheSpacesChanged() {
        val words = "a\n\t".repeat(9999) + "b"
        val mark = PageMark("long", "a ".repeat(9999) + "b", null, Ink.GREEN)
        begin("<p>$words</p>", listOf(mark))
        assertEquals(words, marked("long"))
    }

    @Test fun quickChangesNeverLoseAMark() {
        load()
        val html = "<p>One basket, two spouts and a cup.</p>"
        val mark = PageMark("m", "two spouts", Anchor(1, 12, 22, "", ""), Ink.GREEN)
        repeat(20) { show(html, if (it < 10) emptyList() else listOf(mark), top = it.toFloat()) }
        until("the text is there") { last<PageEvent.Started>() != null }
        Thread.sleep(300)
        assertEquals("two spouts", marked("m"))
    }

    @Test fun findingAcrossMarksNeverChangesTheWordsOrFinishesTheBook() {
        val passage = "<p>Two <em>rivers</em> meet.</p>"
        val html = passage + "<p>Water runs down the valley.</p>".repeat(120) + passage
        val mark = PageMark("m", "rivers", Anchor(1, 4, 10, "", ""), Ink.GREEN)
        begin(html, listOf(mark), book = true)
        val words = text
        val matches = "CSS.highlights.get('doppio-find')"
        scenario.onActivity { page.find("TWO rivers") }
        until("two results across markup") { last<PageEvent.Matches>() == PageEvent.Matches(1, 2) }
        assertEquals("Two rivers", page.string("[...$matches][0].toString()"))
        scenario.onActivity { page.find("TWO rivers", -1) }
        until("the last result is visible") { last<PageEvent.Matches>() == PageEvent.Matches(2, 2) && topOf(121) in 0.0..page.number("innerHeight") }
        show(html, book = true)
        until("the mark was removed") { marked("m").isEmpty() }
        assertEquals("Two rivers", page.string("[...$matches][0].toString()"))
        scenario.onActivity { page.find(null) }
        until("the temporary highlight is gone") { page.number("CSS.highlights.size") == 0.0 }
        assertEquals(words, text)
        assertEquals(0.0, last<PageEvent.At>()!!.progress!!, 0.0)
        page.ask("scrollBy(0, -500)")
        until("a real scroll records the new place") { (last<PageEvent.At>()?.progress ?: 0.0) > 0.5 }
    }

    @Test fun startsAtTheLineAtTheHighlightOrAtTheProgress() {
        val html = (1..80).joinToString("") { "<p>Paragraph $it of a long text that is here to have a place to keep in it.</p>" }
        val text = (1..80).joinToString("") { "Paragraph $it of a long text that is here to have a place to keep in it." }
        val at = text.indexOf("Paragraph 40 ")
        begin(html, start = Start(line = Line(at, 0f)))
        assertEquals("the line is a third down the screen", 0.0, topOf(39) - page.number("innerHeight") / 3, 3.0)

        begin(html, listOf(PageMark("m", "Paragraph 60 ", Anchor(1, text.indexOf("Paragraph 60 "), text.indexOf("Paragraph 60 ") + 13, "", ""), Ink.BLUE)), Start(highlight = "m"))
        assertTrue(topOf(59) in 0.0..page.number("innerHeight"))

        begin(html, start = Start(progress = 0.5))
        assertEquals(0.5, page.number("scrollY / (document.documentElement.scrollHeight - innerHeight)"), 0.02)
    }

    private fun topOf(paragraph: Int) = page.number("document.querySelectorAll('#body p')[$paragraph].getBoundingClientRect().top")

    @Test fun anArticleUsesOnlyTheMatchingPassageAndDoesNotReportRestorationAsReading() {
        val words = (1..100).map { "Paragraph $it 🧭 along the river to the mountains and back." }
        val html = words.joinToString("") { "<p>$it</p>" }
        val offset = words.take(58).sumOf { it.length }
        val start = Start(progress = 0.24, position = ReadingPosition(1, offset))
        begin(html, start = start)
        assertEquals(0.0, topOf(58) - page.number("innerHeight") / 3, 3.0)
        until("the reader has settled") { last<PageEvent.Scroll>() != null }
        assertNull(last<PageEvent.Scroll>()!!.readingContentId)
        page.ask("scrollBy(0, 600)")
        until("a scroll updates the passage") { (last<PageEvent.At>()?.position?.offset ?: 0) > offset }
        assertEquals(1L, last<PageEvent.At>()!!.position!!.contentId)
        assertEquals(words.sumOf { it.length }, last<PageEvent.At>()!!.length)
        begin(html, start = start, contentId = 2)
        assertEquals(0.24, page.number("scrollY / (document.documentElement.scrollHeight - innerHeight)"), 0.02)
        begin(html, start = start.copy(position = ReadingPosition(1, 1_000_000)))
        assertEquals(0.24, page.number("scrollY / (document.documentElement.scrollHeight - innerHeight)"), 0.02)
    }

    @Test fun keepsTheLineWhenItsWidthChanges() {
        val html = (1..80).joinToString("") { "<p>Paragraph $it of a long text, with enough in it that it runs over more than a single line on any phone there is.</p>" }
        begin(html, start = Start(progress = 0.4))
        page.ask("scrollBy(0, 1)")
        until("the line is known") { last<PageEvent.At>()?.line != null }
        val line = last<PageEvent.At>()!!.line!!
        val before = topAt(line.offset)
        for (width in listOf(500, 1100, 700)) {
            scenario.onActivity { page.layoutParams = page.layoutParams.apply { this.width = width } }
            until("it is $width wide") { page.number("innerWidth * devicePixelRatio").toInt() in width - 3..width + 3 }
            until("the line is back where it was") { kotlin.math.abs(topAt(line.offset) - before) < 3 }
        }
    }

    @Test fun keepsTheLineWhenOnlyTheHeightChanges() {
        begin(book, start = Start(progress = 0.5))
        until("the line is known") { last<PageEvent.At>()?.line != null }
        val line = last<PageEvent.At>()!!.line!!
        val before = topAt(line.offset) - page.number("innerHeight") / 3
        for (height in listOf(600, 1200, 900)) {
            scenario.onActivity { page.layoutParams = page.layoutParams.apply { this.height = height } }
            until("it is $height tall") { page.number("innerHeight * devicePixelRatio").toInt() in height - 3..height + 3 }
            until("the same words are at eye level") { kotlin.math.abs(topAt(line.offset) - page.number("innerHeight") / 3 - before) < 3 }
        }
    }

    @Test fun forgetsTheLineOnceThePersonIsBackAtTheTop() {
        val html = (1..80).joinToString("") { "<p>Paragraph $it of a long text, with enough in it that it runs over more than a single line on any phone there is.</p>" }
        begin(html, start = Start(progress = 0.4))
        page.ask("scrollBy(0, 100)")
        until("the line is known") { last<PageEvent.At>()?.line != null }
        page.ask("scrollTo(0, 0)")
        until("there is no line any more") { last<PageEvent.At>()!!.line == null }
        scenario.onActivity { page.layoutParams = page.layoutParams.apply { this.width = 700 } }
        until("it is narrow") { page.number("innerWidth * devicePixelRatio").toInt() in 697..703 }
        Thread.sleep(300)
        assertEquals("it stays at the top", 0.0, page.number("scrollY"), 0.0)
    }

    /** Two halves that are drawn very differently, so that a part of the text is not that part of the page. */
    private val book = (1..60).joinToString("") { "<h2>$it</h2>" } +
        (1..60).joinToString("") { "<p>Paragraph $it of a book, with <a href=\"#n$it\">$it</a> notes at its end and enough words that it runs over more than a line.</p>" } +
        (1..60).joinToString("") { "<p id=\"n$it\">Note $it, which says a little more about it.</p>" }

    private fun offsetOf(words: String) = text.indexOf(words)

    @Test fun inABookThePlaceIsAPartOfTheText() {
        begin(book, book = true)
        val (at, back) = listOf(offsetOf("Paragraph 40 "), offsetOf("Paragraph 20 ")).map { it.toDouble() / text.length }
        begin(book, start = Start(progress = at), book = true)
        assertEquals("it opens at the words", 0.0, topAt(offsetOf("Paragraph 40 ")) - page.number("innerHeight") / 3, 30.0)
        assertEquals("opening it is no move", at, last<PageEvent.Started>()!!.progress!!, 0.002)
        page.ask("scrollBy(0, ${topAt(offsetOf("Paragraph 20 "))} - innerHeight / 3 + 2)")
        until("going back counts too") { last<PageEvent.At>()?.progress?.let { kotlin.math.abs(it - back) < 0.01 } == true }
        page.ask("scrollTo(0, document.documentElement.scrollHeight)")
        until("the end is the end") { last<PageEvent.At>()?.progress == 1.0 }
        begin(book)
        page.ask("scrollBy(0, 400)")
        until("the line is known") { last<PageEvent.At>()?.line != null }
        assertNull("an article counts by scrolling", last<PageEvent.At>()!!.progress)
    }

    @Test fun aNoteLeadsBackToWhereItWasReadFrom() {
        begin(book, start = Start(progress = 0.3), book = true)
        page.ask("scrollBy(0, 100)")
        until("the page said how far it is") { last<PageEvent.Scroll>() != null }
        Thread.sleep(300)
        val before = page.number("scrollY")
        val line = last<PageEvent.At>()!!.line!!.offset
        val reached = last<PageEvent.Scroll>()!!.progress
        val hidden = { page.string("String(document.getElementById('back').hidden)") }
        assertEquals("true", hidden())
        page.ask("[...document.querySelectorAll('#body a')].find(a => a.getBoundingClientRect().top > innerHeight / 2).click()")
        until("the way back shows") { hidden() == "false" }
        assertTrue("it went to the note", page.number("scrollY") > before + 1000)
        until("the page said where it is") { last<PageEvent.At>()!!.progress == null }
        assertEquals("a look at a note is not reading on", reached, last<PageEvent.Scroll>()!!.progress, 0.01)
        assertEquals("another start of the app goes to the text and not to the note", line.toDouble(), last<PageEvent.At>()!!.line!!.offset.toDouble(), 200.0)
        page.ask("document.getElementById('back').click()")
        until("it is gone again") { hidden() == "true" }
        assertEquals(before, page.number("scrollY"), 2.0)
        until("the place counts again") { last<PageEvent.At>()!!.progress != null }
    }

    @Test fun unfoldingAtANoteKeepsTheWayBack() {
        begin(book, start = Start(progress = 0.3), book = true)
        val link = "[...document.querySelectorAll('#body a')].find(a => a.textContent === '30')"
        page.ask("$link.scrollIntoView({ block: 'center' })")
        until("the place is known") { last<PageEvent.Scroll>() != null }
        page.ask("$link.click()")
        until("it is at the note") { last<PageEvent.At>()!!.progress == null }
        for (width in listOf(500, 1100)) {
            scenario.onActivity { page.layoutParams = page.layoutParams.apply { this.width = width } }
            until("it is $width wide") { page.number("innerWidth * devicePixelRatio").toInt() in width - 3..width + 3 }
            Thread.sleep(400)
            assertEquals("false", page.string("String(document.getElementById('back').hidden)"))
            assertNull("the place is not that of the note", last<PageEvent.At>()!!.progress)
        }
        page.ask("document.getElementById('back').click()")
        until("the link is on the screen") { page.number("$link.getBoundingClientRect().top") in 0.0..page.number("innerHeight") }
    }

    @Test fun aLinkBackFromANoteEndsTheDetour() {
        val filler = (1..40).joinToString("") { "<p>Paragraph $it of a book, with enough words in it that it runs over more than a line.</p>" }
        begin("""$filler<p id="from">Text<a id="up" href="#note">1</a></p>$filler<p id="note">Note <a id="down" href="#from">back</a></p>$filler""", book = true)
        page.ask("document.getElementById('up').scrollIntoView({ block: 'center' })")
        until("the place is known") { last<PageEvent.Scroll>() != null }
        val before = page.number("scrollY")
        page.ask("document.getElementById('up').click()")
        until("the way back shows") { page.string("String(document.getElementById('back').hidden)") == "false" }
        page.ask("document.getElementById('down').click()")
        until("it is gone") { page.string("String(document.getElementById('back').hidden)") == "true" }
        assertEquals(before, page.number("scrollY"), 2.0)
    }

    @Test fun aBookThatFitsOnTheScreenIsNotReadByOpeningIt() {
        begin("<p>One page.</p>", book = true)
        until("the place is known") { last<PageEvent.At>() != null }
        assertEquals(0.0, last<PageEvent.Started>()!!.progress!!, 0.0)
        assertEquals(0.0, last<PageEvent.At>()!!.progress!!, 0.0)
    }

    private fun topAt(offset: Int) = page.number(
        """(() => {
            const walk = document.createTreeWalker(document.getElementById('body'), NodeFilter.SHOW_TEXT);
            let left = $offset;
            while (walk.nextNode()) {
                if (left < walk.currentNode.data.length) {
                    const range = document.createRange();
                    range.setStart(walk.currentNode, left);
                    range.setEnd(walk.currentNode, left + 1);
                    return range.getBoundingClientRect().top;
                }
                left -= walk.currentNode.data.length;
            }
        })()""",
    )

    @Test fun reachesNothingButThisDevice() {
        val outside = server.url
        begin("""<p>Text</p><img src="$outside/api/v1/health"><img src="/api/v1/images/none/none.png">""")
        page.ask("window.answered = 'waiting'; fetch('$outside/api/v1/health', { mode: 'no-cors' }).then(() => answered = 'yes', () => answered = 'no')")
        until("the request ended") { page.string("answered") == "no" }
        assertTrue(server.requests().toString(), server.requests().none { "health" in it })
    }
}

private fun until(what: String, met: () -> Boolean) = runBlocking { eventually(what, 15) { met() } }

private fun WebView.ask(script: String): String {
    val answered = CountDownLatch(1)
    var answer = ""
    post { evaluateJavascript(script) { answer = it; answered.countDown() } }
    check(answered.await(10, TimeUnit.SECONDS)) { "the page did not answer" }
    return answer
}

fun WebView.string(script: String): String = WireJson.decodeFromString(ask(script))
fun WebView.number(script: String): Double = ask(script).toDouble()
