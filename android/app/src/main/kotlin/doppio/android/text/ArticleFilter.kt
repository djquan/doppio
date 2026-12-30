package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.DocumentKind
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient

@Serializable
enum class ReadingLength(val label: String) {
    SHORT("Up to 5 minutes"), MEDIUM("6 to 15 minutes"), LONG("Over 15 minutes");

    fun includes(minutes: Long) = when (this) {
        SHORT -> minutes in 1L..5L
        MEDIUM -> minutes in 6L..15L
        LONG -> minutes > 15
    }
}

val Document.inProgress: Boolean get() = when (kind) {
    DocumentKind.ARTICLE -> progress > 0 && progress < 0.97 && (progress > 0.02 || readingPosition != null)
    else -> progress > 0 && progress < 1
}

val DocumentKind.label: String get() = when (this) {
    DocumentKind.ARTICLE -> "Articles"
    DocumentKind.BOOK -> "Books"
    DocumentKind.PDF -> "PDFs"
}

@Serializable
data class ArticleFilter(
    val words: String = "",
    val publication: String = "",
    val kind: DocumentKind? = null,
    val length: ReadingLength? = null,
    val date: DateWindow? = null,
    val unfinished: Boolean = false,
) {
    @Transient val summary = listOfNotNull(
        words.trim(), publication.trim(), kind?.label, length?.label, date?.label, "In progress".takeIf { unfinished },
    ).filter { it.isNotEmpty() }.joinToString(" · ")

    /** Share one date boundary across the list and reader. Recalculate after a restart. */
    @Transient val matches = matcher(System.currentTimeMillis())

    internal fun matcher(at: Long): (Document) -> Boolean {
        val terms = filterWords(words)
        val source = folded(publication.trim())
        val since = date?.let { at - it.days * 86_400_000L }
        return fun(d: Document): Boolean {
            if (kind != null && d.kind != kind) return false
            if (unfinished && !d.inProgress) return false
            if (since != null && (d.publishedAt ?: d.sortAt) < since) return false
            if (length != null && !length.includes(readingMinutes(d.wordCount))) return false
            if (source.isNotEmpty() && source !in folded(d.site)) return false
            if (terms.isEmpty()) return true
            val text = folded("${d.title} ${d.author.orEmpty()} ${d.excerpt} ${d.tags.joinToString(" ")}")
            return terms.all { it in text }
        }
    }
}
