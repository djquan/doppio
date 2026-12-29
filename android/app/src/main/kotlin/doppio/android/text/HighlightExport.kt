package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.Ink
import java.io.OutputStream
import java.io.Writer
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.encodeToStream
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

data class HighlightGroup(val document: Document?, val id: String, val highlights: List<Highlight>)

enum class ExportFormat(val fileName: String, val mime: String) {
    MARKDOWN("doppio-highlights.md", "text/markdown"),
    JSON("doppio-highlights.json", "application/json"),
}

/** A snapshot of the chosen group of highlights, held only until the picker returns. */
class HighlightExport(private val groups: List<HighlightGroup>, val format: ExportFormat, private val links: Boolean) {
    fun writeTo(output: OutputStream) {
        when (format) {
            ExportFormat.MARKDOWN -> output.bufferedWriter().run {
                markdown(this)
                flush()
            }
            ExportFormat.JSON -> json(output)
        }
    }

    // A missing title can be stored as the full private address.
    private val Document?.heading get() = this?.title?.takeUnless { it.isBlank() || ADDRESS.matches(it.trim()) } ?: "Untitled"
    private val Document?.link get() = if (!links) null else this?.url?.toHttpUrlOrNull()
        ?.takeIf { it.username.isEmpty() && it.password.isEmpty() }?.toString()

    private fun markdown(out: Writer) {
        out.write("# Doppio highlights\n")
        for ((document, _, highlights) in groups) {
            out.write("\n## ${literal(document.heading.replace(SPACE, " "))}\n")
            document?.author?.takeIf { it.isNotEmpty() }?.let { out.write("\n${literal(it.replace(SPACE, " "))}\n") }
            document.link?.let { out.write("\n<$it>\n") }
            for (h in highlights) {
                if (h.quote.isNotEmpty()) out.write("\n${lines(h.quote, "> ")}\n")
                if (h.note.isNotEmpty()) out.write("\n**Note**\n\n${lines(h.note, "")}\n")
                val detail = (listOf(h.location) + h.tags).filter(String::isNotEmpty)
                if (detail.isNotEmpty()) out.write("\n${detail.joinToString(", ", transform = ::literal)}\n")
                out.write("\n---\n")
            }
        }
    }

    @OptIn(ExperimentalSerializationApi::class)
    private fun json(out: OutputStream) {
        out.write("[\n".encodeToByteArray())
        for ((i, group) in groups.withIndex()) {
            if (i > 0) out.write(",\n".encodeToByteArray())
            val doc = group.document
            val passages = group.highlights.map { h ->
                Passage(h.quote, h.note, h.tags, h.color, h.highlightedAt, h.position, h.source)
            }
            JSON.encodeToStream(Article(doc.heading, doc?.author?.ifEmpty { null }, doc.link, passages), out)
        }
        out.write("\n]\n".encodeToByteArray())
    }
}

// Export only these fields. A stored highlight also carries ids, reading history and nearby text.
@Serializable
private class Article(val title: String, val author: String? = null, val url: String? = null, val highlights: List<Passage>)

@Serializable
private class Passage(
    val quote: String,
    val note: String,
    val tags: List<String>,
    val color: Ink,
    @SerialName("highlighted_at") val highlightedAt: Long,
    val position: Long?,
    val source: String,
)

private val JSON = Json { prettyPrint = true }
private val ADDRESS = Regex("""https?://\S+""", RegexOption.IGNORE_CASE)
private val SPACE = Regex("""\s+""")
private val NUMBER = Regex("""^([ \t]*\d+)\.""", RegexOption.MULTILINE)

private fun literal(text: String): String = buildString {
    for (c in text) when (c) {
        '&' -> append("&amp;")
        '<' -> append("&lt;")
        '>' -> append("&gt;")
        in "\\`*_{}[]()#+!~|-" -> append('\\').append(c)
        else -> append(c)
    }
}.replace(NUMBER) { it.groupValues[1] + "\\." }

private fun lines(text: String, prefix: String) = literal(text).lineSequence().joinToString("  \n") { prefix + it }
