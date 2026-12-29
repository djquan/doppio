package doppio.android

import doppio.android.text.ExportFormat
import doppio.android.text.HighlightExport
import doppio.android.text.HighlightGroup
import java.io.ByteArrayOutputStream
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HighlightExportTest {
    private val sample = document("private-id", "Rain\r\n# river", "private excerpt").copy(author = "A & B")
    private val mark = highlight("private-mark", sample.id, "One\r\n<img src=x>\n![track](https://example.org)", "Look here\n\n1. **two**")
        .copy(tags = listOf("sea", "[link]"))

    private fun export(groups: List<HighlightGroup>, format: ExportFormat, links: Boolean = false): String {
        val output = ByteArrayOutputStream()
        HighlightExport(groups, format, links).writeTo(output)
        return output.toByteArray().decodeToString()
    }

    @Test fun `the Markdown keeps text literal and notes without a quote`() {
        val note = mark.copy(quote = "", note = "Find the map", tags = emptyList(), source = "kindle", position = 5123)
        val text = export(
            listOf(HighlightGroup(sample, sample.id, listOf(mark)), HighlightGroup(null, "missing", listOf(note))),
            ExportFormat.MARKDOWN,
        )
        assertTrue(text.contains("## Rain \\# river\n\nA &amp; B"))
        assertTrue(text.contains("> One  \n> &lt;img src=x&gt;  \n> \\!\\[track\\]\\(https://example.org\\)"))
        assertTrue(text.contains("Look here  \n  \n1\\. \\*\\*two\\*\\*"))
        assertTrue(text.contains("sea, \\[link\\]"))
        assertTrue(text.contains("## Untitled\n\n**Note**\n\nFind the map\n\nLocation 5,123"))
        assertFalse(text.contains("private"))
    }

    @Test fun `JSON matches the web format and includes no private identifiers or context`() {
        val text = export(listOf(HighlightGroup(sample, sample.id, listOf(mark))), ExportFormat.JSON)
        assertFalse(text.contains("private"))
        val article = Json.parseToJsonElement(text).jsonArray.single().jsonObject
        assertEquals(setOf("title", "author", "highlights"), article.keys)
        val item = article.getValue("highlights").jsonArray.single().jsonObject
        assertEquals(setOf("quote", "note", "color", "highlighted_at", "source", "tags", "position"), item.keys)
        assertEquals(mark.quote, item.getValue("quote").jsonPrimitive.content)
        assertEquals(mark.note, item.getValue("note").jsonPrimitive.content)
        assertEquals("yellow", item.getValue("color").jsonPrimitive.content)
        assertEquals("null", item.getValue("position").toString())
    }

    @Test fun `only requested web links without credentials are included`() {
        val links = listOf("https://example.org/", "not an address", "file:///path", "https://reader@example.org/", "javascript:alert(1)")
        val groups = links.map { url -> HighlightGroup(sample.copy(url = url, title = "https://example.org/private"), sample.id, listOf(mark)) }
        val json = Json.parseToJsonElement(export(groups, ExportFormat.JSON, true)).jsonArray
        assertEquals(listOf(links.first(), null, null, null, null), json.map { it.jsonObject["url"]?.jsonPrimitive?.content })
        assertTrue(json.all { it.jsonObject.getValue("title").jsonPrimitive.content == "Untitled" })
        assertFalse(export(groups, ExportFormat.MARKDOWN).contains("example.org/private"))
        assertFalse(export(groups, ExportFormat.MARKDOWN, true).contains("reader@"))
    }
}
