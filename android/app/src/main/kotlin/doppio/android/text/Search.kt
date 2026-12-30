package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.SearchHit
import doppio.android.api.SnippetPart

// Limit pasted text before building snippet patterns, as the server does.
private val term = Regex("""(\S{1,64})\S*""")

fun terms(query: String): List<String> = term.findAll(query).take(12).map { it.groupValues[1] }.toList()

/** A short run of text around the first match, split so matches can be styled. */
fun snippet(text: String, terms: List<String>, radius: Int = 70): List<SnippetPart> {
    val any = Regex(terms.joinToString("|") { Regex.escape(it) }, RegexOption.IGNORE_CASE)
    val first = any.find(text)?.range?.first ?: 0
    var from = maxOf(0, first - radius)
    var to = minOf(text.length, first + radius * 2)
    if (from > 0 && text.getOrNull(from)?.isLowSurrogate() == true) from--
    if (text.getOrNull(to)?.isLowSurrogate() == true) to++
    return buildList {
        if (from > 0) add(SnippetPart("…", false))
        var last = from
        for (match in any.findAll(text.substring(from, to))) {
            val start = from + match.range.first
            if (start > last) add(SnippetPart(text.substring(last, start), false))
            add(SnippetPart(match.value, true))
            last = from + match.range.last + 1
        }
        if (last < to) add(SnippetPart(text.substring(last, to), false))
        if (to < text.length) add(SnippetPart("…", false))
    }
}

/** Collect one page without retaining the rest of the library. */
class LocalSearch(query: String, private val limit: Int = 40) {
    private val words = terms(query)
    private val articles = mutableListOf<SearchHit.Doc>()
    private val highlights = mutableListOf<Highlight>()

    val full get() = words.isEmpty() || articles.size + highlights.size >= limit
    val titleIds get() = highlights.map { it.documentId }.distinct()

    private fun all(text: String) = words.all { text.contains(it, ignoreCase = true) }

    private fun preview(vararg fields: String): List<SnippetPart> {
        var best = ""
        var score = 0
        for (field in fields) {
            if (field.isEmpty()) continue
            val found = words.count { field.contains(it, ignoreCase = true) }
            if (found > score) {
                best = field
                score = found
            }
            if (score == words.size) break
        }
        return snippet(best, words)
    }

    private fun metadata(d: Document) = "${d.title} ${d.excerpt} ${d.tags.joinToString(" ")} ${d.siteName.orEmpty()} ${d.author.orEmpty()}"

    fun needsText(id: String) = !full && articles.none { it.document.id == id }

    fun addText(d: Document, html: String) {
        if (!needsText(d.id)) return
        val fields = metadata(d)
        val missing = words.filterNot { fields.contains(it, ignoreCase = true) }
        if (missing.isEmpty()) return
        val text = articleText(html)
        if (missing.all { text.contains(it, ignoreCase = true) }) articles += SearchHit.Doc(d, snippet(text, missing))
    }

    fun addArticles(rows: List<Document>) {
        for (d in rows) {
            if (full) break
            if (all(metadata(d))) {
                articles += SearchHit.Doc(d, preview(d.title, d.excerpt, d.tags.joinToString(" "), d.siteName.orEmpty(), d.author.orEmpty()))
            }
        }
    }

    fun addHighlights(rows: List<Highlight>) {
        for (h in rows) {
            if (full) break
            if (all("${h.quote} ${h.note} ${h.tags.joinToString(" ")}")) highlights += h
        }
    }

    fun results(documents: List<Document>): List<SearchHit> {
        val titles = documents.associate { it.id to it.title }
        return articles + highlights.map { h ->
            SearchHit.Mark(h, titles[h.documentId].orEmpty(), preview(h.quote, h.note, h.tags.joinToString(" ")))
        }
    }
}
