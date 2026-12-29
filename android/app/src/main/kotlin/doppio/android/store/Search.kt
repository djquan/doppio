package doppio.android.store

import doppio.android.api.SearchHit
import doppio.android.text.LocalSearch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

enum class SearchScope { ALL, ARTICLES, HIGHLIGHTS }

private const val BATCH = 512

/** Short reads let sync and edits proceed between batches. Only matches need their article titles. */
suspend fun Library.searchLocal(query: String, scope: SearchScope): List<SearchHit> = withContext(Dispatchers.Default) {
    val search = LocalSearch(query)
    if (scope != SearchScope.HIGHLIGHTS) {
        var after = ""
        while (!search.full) {
            val rows = documents().pageAfter(after, BATCH)
            search.addArticles(rows)
            if (rows.size < BATCH) break
            after = rows.last().id
        }
    }
    if (scope != SearchScope.ARTICLES) {
        var after = ""
        while (!search.full) {
            val rows = highlights().pageAfter(after, BATCH)
            search.addHighlights(rows)
            if (rows.size < BATCH) break
            after = rows.last().id
        }
    }
    val ids = search.titleIds
    search.results(if (ids.isEmpty()) emptyList() else documents().get(ids))
}
