package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.SearchHit
import doppio.android.api.SnippetPart

fun terms(query: String): List<String> = query.trim().split(Regex("""\s+""")).filter { it.isNotEmpty() }

/** A short run of text around the first match, split so matches can be styled. */
fun snippet(text: String, terms: List<String>, radius: Int = 70): List<SnippetPart> {
    val any = Regex(terms.joinToString("|") { Regex.escape(it) }, RegexOption.IGNORE_CASE)
    val first = any.find(text)?.range?.first ?: 0
    val from = maxOf(0, first - radius)
    val to = minOf(text.length, first + radius * 2)
    return buildList {
        if (from > 0) add(SnippetPart("…", false))
        var last = from
        for (match in any.findAll(text.substring(0, to), from)) {
            if (match.range.first > last) add(SnippetPart(text.substring(last, match.range.first), false))
            add(SnippetPart(match.value, true))
            last = match.range.last + 1
        }
        if (last < to) add(SnippetPart(text.substring(last, to), false))
        if (to < text.length) add(SnippetPart("…", false))
    }
}

/** The offline fallback: every word must be in a title, excerpt or tag, or in a highlight's quote or note. */
fun scanLocal(documents: List<Document>, highlights: List<Highlight>, query: String, limit: Int = 40): List<SearchHit> {
    val terms = terms(query)
    if (terms.isEmpty()) return emptyList()
    fun all(text: String) = terms.all { text.contains(it, ignoreCase = true) }
    val titles = documents.associate { it.id to it.title }
    val articles = documents.asSequence().filter { d ->
        all("${d.title} ${d.excerpt} ${d.tags.joinToString(" ")} ${d.siteName.orEmpty()} ${d.author.orEmpty()}")
    }.map { d -> SearchHit.Doc(d, snippet(if (all(d.title)) d.title else d.excerpt.ifEmpty { d.title }, terms)) }
    val marks = highlights.asSequence().filter { h -> all("${h.quote} ${h.note} ${h.tags.joinToString(" ")}") }
        .map { h -> SearchHit.Mark(h, titles[h.documentId].orEmpty(), snippet(if (all(h.quote)) h.quote else h.note, terms)) }
    return (articles + marks).take(limit).toList()
}
