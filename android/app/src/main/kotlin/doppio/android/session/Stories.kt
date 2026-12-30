package doppio.android.session

import doppio.android.api.Document
import doppio.android.api.DocumentSource
import doppio.android.api.Location
import java.text.Normalizer
import kotlin.math.abs

private const val MIN_TITLE = 32
private const val WINDOW = 48 * 60 * 60 * 1000L
private val spaces = Regex("[\\p{Z}\\s\uFEFF]+")

internal class Story(val number: Int, val articles: List<Document>)

private class Edition(val first: Document) {
    val sources = mutableSetOf(first.subscriptionId)
    val articles = mutableListOf(first)
}

/** Use the same headline and two-day window as the web reader. A later copy never extends the window. */
internal fun storiesById(rows: List<Document>): Map<String, Story> {
    val first = mutableMapOf<String, Document>()
    val editions = mutableMapOf<String, Edition>()
    for (doc in rows) {
        if (doc.source != DocumentSource.FEED || doc.subscriptionId.isNullOrEmpty() || doc.title.length < MIN_TITLE) continue
        val title = Normalizer.normalize(doc.title, Normalizer.Form.NFKC).lowercase().replace(spaces, " ").trim(' ')
        if (title.length < MIN_TITLE) continue
        val prior = first[title]
        if (prior == null || abs(prior.sortAt - doc.sortAt) > WINDOW) {
            first[title] = doc
        } else if (prior.subscriptionId != doc.subscriptionId) {
            val edition = editions.getOrPut(prior.id) { Edition(prior) }
            if (edition.sources.add(doc.subscriptionId)) edition.articles.add(doc)
        }
    }
    return buildMap {
        for (edition in editions.values) {
            edition.articles.forEachIndexed { index, doc -> put(doc.id, Story(index + 1, edition.articles)) }
        }
    }
}

internal val ListSpec.combinedFeed get() = location == Location.FEED && subscription == null

/** Freeze the reading order on entry or refresh, including for the reader's Previous and Next buttons. */
internal fun ListSpec.inReadingOrder(ids: List<String>, byId: Map<String, Document>): List<String> {
    if (!combinedFeed) return ids
    val stories = storiesById(ids.mapNotNull(byId::get))
    if (stories.isEmpty()) return ids
    return buildList(ids.size) {
        for (id in ids) {
            val story = stories[id]
            if (story == null) add(id)
            else if (story.number == 1) story.articles.mapTo(this) { it.id }
        }
    }
}
