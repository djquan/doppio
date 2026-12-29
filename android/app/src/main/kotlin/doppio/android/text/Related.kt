package doppio.android.text

import doppio.android.api.Document
import doppio.android.store.DownloadedArticle
import java.text.Normalizer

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
