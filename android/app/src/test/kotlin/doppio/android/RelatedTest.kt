package doppio.android

import doppio.android.store.DownloadedArticle
import doppio.android.text.relatedArticles
import doppio.android.text.relatedHighlights
import doppio.android.text.sharedTags
import org.junit.Assert.assertEquals
import org.junit.Test

class RelatedTest {
    @Test fun onlySharedTagsFromOtherArticlesCountAndTheStrongestFivePassagesWin() {
        val seed = highlight("seed", "source").copy(tags = listOf("walks", "ideas", "private"))
        val best = highlight("best", "a", highlightedAt = 1).copy(tags = listOf("ideas", "walks"))
        val all = ('h' downTo 'a').map { highlight(it.toString(), it.toString(), highlightedAt = it.code.toLong()).copy(tags = listOf("walks")) } +
            listOf(best, seed, seed.copy(id = "sibling", tags = listOf("private")))
        assertEquals(setOf("ideas", "walks"), sharedTags(all))
        val matches = relatedHighlights(all, seed.id)
        assertEquals(listOf("best", "h", "g", "f", "e"), matches.map { it.mark.id })
        assertEquals(listOf("ideas", "walks"), matches.first().shared)
        assertEquals(emptyList<Any>(), relatedHighlights(all, "removed"))
    }

    @Test fun sharedTagsRankFirstAndMissingFilesMakeRoomForTheNextArticle() {
        val source = document(subscriptionId = "bridge").copy(tags = listOf("Coast", "river"), author = "J. Lee", siteName = "Port")
        val candidate = DownloadedArticle("a", 1, "A walk", emptyList(), null, null, null, null)
        val rows = listOf(
            candidate,
            candidate.copy(id = "b", author = "j. lee"),
            candidate.copy(id = "c", siteName = "Port"),
            candidate.copy(id = "d", subscriptionId = "bridge"),
            candidate.copy(id = "e", tags = listOf("coast")),
            candidate.copy(id = "missing", tags = source.tags),
            candidate.copy(id = "f", tags = source.tags),
            candidate.copy(id = "g", siteName = "Port"),
        )
        val matches = relatedArticles(source, rows) { it.id != "missing" }
        assertEquals(listOf("f", "e", "b", "c", "d"), matches.map { it.id })
        assertEquals(listOf("Tagged Coast, river", "Tagged coast", "By j. lee", "Port", "Same feed"), matches.map { it.reason })
    }
}
