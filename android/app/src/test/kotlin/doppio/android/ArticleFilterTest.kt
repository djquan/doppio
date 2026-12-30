package doppio.android

import doppio.android.api.DocumentKind
import doppio.android.api.ReadingPosition
import doppio.android.session.QueueState
import doppio.android.session.StoredJson
import doppio.android.text.ArticleFilter
import doppio.android.text.DateWindow
import doppio.android.text.ReadingLength
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ArticleFilterTest {
    private val now = 1_800_000_000_000L
    private val start = now - 7 * 86_400_000L
    private val row = document(title = "Mountain trail", excerpt = "footpaths", sortAt = now)
        .copy(siteName = "La Gazette", author = "Ana Pérez", tags = listOf("café"), wordCount = 1500, progress = 0.53)

    @Test fun everyTermAndFilterMustMatchIncludingThePublicationDateWhenKnown() {
        val filter = ArticleFilter("trail perez cafe path", "gaz", DocumentKind.ARTICLE, ReadingLength.MEDIUM, DateWindow.WEEK, true)
        val matches = filter.matcher(now)
        assertTrue(matches(row.copy(publishedAt = start)))
        assertTrue(matches(row.copy(sortAt = start)))
        for (miss in listOf(
            row.copy(publishedAt = start - 1), row.copy(sortAt = start - 1), row.copy(tags = emptyList()),
            row.copy(progress = 0.02), row.copy(progress = 0.97), row.copy(kind = DocumentKind.PDF),
            row.copy(wordCount = 0), row.copy(siteName = null), row.copy(author = null),
        )) assertFalse(miss.id, matches(miss))
    }

    @Test fun unfinishedIncludesEarlyBookmarksAndEveryPageOfAnOpenBookOrPdf() {
        val matches = ArticleFilter(unfinished = true).matcher(now)
        for (kind in listOf(DocumentKind.BOOK, DocumentKind.PDF)) {
            for (progress in listOf(0.0, 0.001, 0.02, 0.97, 0.999, 1.0)) {
                assertEquals(progress > 0 && progress < 1, matches(row.copy(kind = kind, progress = progress)))
            }
        }
        val passage = row.copy(progress = 0.01, readingPosition = ReadingPosition(row.contentId, 200))
        assertTrue(matches(passage))
        assertFalse(matches(passage.copy(progress = 0.0)))
        assertFalse(matches(passage.copy(progress = 0.99)))
    }

    @Test fun lengthUsesTheSameRoundedMinutesAsTheReaderAndSkipsUnknownLengths() {
        fun lengths(words: Long) = ReadingLength.entries.filter { ArticleFilter(length = it).matcher(now)(row.copy(wordCount = words)) }
        assertEquals(emptyList<ReadingLength>(), lengths(0))
        assertEquals(listOf(ReadingLength.SHORT), lengths(1))
        assertEquals(listOf(ReadingLength.SHORT), lengths(1264))
        assertEquals(listOf(ReadingLength.MEDIUM), lengths(1265))
        assertEquals(listOf(ReadingLength.MEDIUM), lengths(3564))
        assertEquals(listOf(ReadingLength.LONG), lengths(3565))
    }

    @Test fun previouslySavedQueuesKeepTheDownloadSettingAndNewOnesRememberEveryFilter() {
        val old = StoredJson.decodeFromString<QueueState>("""{"order":["x"],"downloadedOnly":true}""")
        assertEquals(QueueState(order = listOf("x"), downloadedOnly = true), old)
        val next = old.copy(filter = ArticleFilter("trail", "gaz", DocumentKind.ARTICLE, ReadingLength.MEDIUM, DateWindow.WEEK, true))
        assertEquals(next, StoredJson.decodeFromString<QueueState>(StoredJson.encodeToString(next)))
    }
}
