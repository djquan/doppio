package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.store.DownloadedArticle
import java.text.Normalizer

internal fun sharedTags(marks: List<Highlight>): Set<String> {
    val first = mutableMapOf<String, String>()
    return buildSet {
        for (h in marks) for (tag in h.tags) {
            if (first.getOrPut(tag) { h.documentId } != h.documentId) add(tag)
        }
    }
}

internal data class RelatedHighlight(val mark: Highlight, val shared: List<String>)

/** The replica supplies newest first, so only a stronger match can replace one already shown. */
internal fun relatedHighlights(marks: List<Highlight>, id: String): List<RelatedHighlight> {
    val source = marks.firstOrNull { it.id == id } ?: return emptyList()
    val tags = source.tags.toSet()
    val best = mutableListOf<RelatedHighlight>()
    for (mark in marks) {
        if (mark.documentId == source.documentId || mark.tags.isEmpty()) continue
        val shared = mark.tags.filter { it in tags }
        if (shared.isEmpty()) continue
        val previous = best.indexOfFirst { it.mark.documentId == mark.documentId }
        if (previous >= 0) {
            if (best[previous].shared.size >= shared.size) continue
            best.removeAt(previous)
        }
        val before = best.indexOfFirst { it.shared.size < shared.size }
        best.add(if (before < 0) best.size else before, RelatedHighlight(mark, shared))
        if (best.size > 5) best.removeAt(5)
    }
    return best
}

data class RelatedArticle(val id: String, val title: String, val reason: String)

/** The query orders ties newest first. Check the text file only for a candidate that can make the list. */
fun relatedArticles(
    source: Document,
    downloads: List<DownloadedArticle>,
    available: (DownloadedArticle) -> Boolean,
): List<RelatedArticle> {
    fun clean(text: String?) = Normalizer.normalize(text.orEmpty().trim(), Normalizer.Form.NFC).lowercase()
    val tags = source.tags.map(::clean).toSet()
    val author = clean(source.author)
    val publication = clean(source.site)
    val matches = downloads.mapNotNull { d ->
        val shared = d.tags.filter { clean(it) in tags }
        val writer = author.isNotEmpty() && clean(d.author) == author
        val feed = source.subscriptionId != null && source.subscriptionId == d.subscriptionId
        val site = d.siteName?.trim().orEmpty().ifEmpty { hostOf(d.url) }
        val sameSite = publication.isNotEmpty() && clean(site) == publication
        val reason = when {
            shared.isNotEmpty() -> "Tagged ${shared.joinToString()}"
            writer -> "By ${d.author}"
            feed -> "Same feed"
            sameSite -> site
            else -> return@mapNotNull null
        }
        val score = shared.size * 4 + (if (writer) 2 else 0) + (if (feed || sameSite) 1 else 0)
        Triple(d, reason, score)
    }
    return matches.sortedByDescending { it.third }.asSequence().filter { available(it.first) }.take(5)
        .map { (d, reason) -> RelatedArticle(d.id, d.title, reason) }.toList()
}
