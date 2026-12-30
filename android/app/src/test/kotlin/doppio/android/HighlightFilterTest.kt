package doppio.android

import doppio.android.api.Ink
import doppio.android.text.DateWindow
import doppio.android.text.HighlightFilter
import java.time.LocalDate
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Test

class HighlightFilterTest {
    private val monday = LocalDate.of(2025, 3, 10)
    private fun midnight(daysAgo: Long) = monday.minusDays(daysAgo).atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()
    private val mark = highlight("a", "doc", "RÉSUMÉ", "My Cafe\u0301", midnight(6)).copy(tags = listOf("Ideas"))
    private val doc = document(id = "doc", subscriptionId = "f").copy(author = "Ana Pérez")

    @Test fun allFieldsAndTheLocalCalendarBoundaryMustMatch() {
        val filter = HighlightFilter("resume cafe idea", "Gazette", Ink.YELLOW, DateWindow.WEEK)
        val rows = listOf(mark, mark.copy(id = "early", highlightedAt = midnight(6) - 1),
            mark.copy(id = "blue", color = Ink.BLUE), mark.copy(id = "missing", note = ""),
            mark.copy(id = "case", tags = listOf("ideas")), mark.copy(id = "other", documentId = "unknown"))
        val found = filter.select(rows, mapOf(doc.id to doc), mapOf("f" to "La Gazette"), midnight(0), "Ideas")
        assertEquals(listOf(mark), found)
    }

    @Test fun publicationAlsoChecksTheAuthorAndWebsiteAndDoesNotDropAnUnplacedNoteByDefault() {
        val missing = mark.copy(documentId = "unknown")
        fun matches(source: String) = HighlightFilter(publication = source)
            .select(listOf(mark, missing), mapOf(doc.id to doc), emptyMap(), midnight(0), null)
        assertEquals(listOf(mark), matches("perez"))
        assertEquals(listOf(mark), matches("a.test"))
        assertEquals(listOf(mark, missing), matches(""))
    }
}
