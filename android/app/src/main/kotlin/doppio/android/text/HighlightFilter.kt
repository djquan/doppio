package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.Ink
import java.text.Normalizer
import java.time.Instant
import java.time.ZoneId
import kotlinx.serialization.Serializable

@Serializable
enum class DateWindow(val days: Long) {
    WEEK(7), MONTH(30), YEAR(365);

    val label get() = "Last $days days"

    fun since(today: Long): Long {
        val zone = ZoneId.systemDefault()
        val day = Instant.ofEpochMilli(today).atZone(zone).toLocalDate()
        return day.minusDays(days - 1).atStartOfDay(zone).toInstant().toEpochMilli()
    }
}

private val accents = Regex("[\u0300-\u036f]")
private val gaps = Regex("\\s+")

internal fun folded(value: String): String {
    val plain = Normalizer.normalize(value, Normalizer.Form.NFD).replace(accents, "")
    return Normalizer.normalize(plain, Normalizer.Form.NFC).lowercase().replace('ς', 'σ')
}

internal fun filterWords(value: String) = folded(value).split(gaps).filter { it.isNotEmpty() }

@Serializable
data class HighlightFilter(
    val words: String = "",
    val publication: String = "",
    val color: Ink? = null,
    val date: DateWindow? = null,
) {
    val summary get() = listOfNotNull(words.trim(), publication.trim(), color?.name?.lowercase(), date?.label)
        .filter { it.isNotEmpty() }.joinToString(" · ")

    fun select(
        all: List<Highlight>,
        docs: Map<String, Document>,
        sources: Map<String, String>,
        day: Long,
        tag: String?,
    ): List<Highlight> {
        if (tag == null && summary.isEmpty()) return all
        val terms = filterWords(words)
        val source = folded(publication.trim())
        val since = date?.since(day)
        val matches = mutableMapOf<String, Boolean>()
        return all.filter { h ->
            if (tag != null && tag !in h.tags) return@filter false
            if (color != null && h.color != color) return@filter false
            if (since != null && h.highlightedAt < since) return@filter false
            if (source.isNotEmpty() && !matches.getOrPut(h.documentId) {
                val doc = docs[h.documentId] ?: return@getOrPut false
                listOfNotNull(doc.subscriptionId?.let(sources::get), doc.site, doc.author).any { source in folded(it) }
            }) return@filter false
            if (terms.isEmpty()) return@filter true
            val text = folded("${h.quote} ${h.note} ${h.tags.joinToString(" ")}")
            terms.all { it in text }
        }
    }
}
