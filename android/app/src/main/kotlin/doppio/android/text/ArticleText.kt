package doppio.android.text

private val blockTags = setOf(
    "p", "br", "li", "ul", "ol", "dl", "dd", "dt", "div", "article", "section", "header", "footer",
    "aside", "address", "blockquote", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "hr", "figure",
    "figcaption", "tr", "td", "th", "caption", "table",
)

private fun entity(name: String): Int? = when (name) {
    "amp" -> '&'.code
    "lt" -> '<'.code
    "gt" -> '>'.code
    "quot" -> '"'.code
    "apos" -> '\''.code
    "nbsp" -> ' '.code
    else -> when {
        name.startsWith("#x") -> name.substring(2).toIntOrNull(16)
        name.startsWith("#") -> name.substring(1).toIntOrNull()
        else -> null
    }?.takeIf { it in 1..0x10ffff && it !in 0xd800..0xdfff }
}

/** Search the server's sanitized HTML without constructing a WebView or Android spans for a whole book. */
internal fun articleText(html: String): String = buildString {
    var i = 0
    while (i < html.length) {
        when (val c = html[i++]) {
            '<' -> {
                if (html.getOrNull(i) == '/') i++
                val tag = i
                while (i < html.length && html[i].isLetterOrDigit()) i++
                if (html.substring(tag, i) in blockTags && isNotEmpty() && last() != ' ') append(' ')
                while (i < html.length) {
                    val ch = html[i++]
                    if (ch == '>') break
                    if (ch == '"' || ch == '\'') {
                        val end = html.indexOf(ch, i)
                        i = if (end < 0) html.length else end + 1
                    }
                }
            }
            '&' -> {
                var end = i
                while (end < html.length && end - i <= 8 && html[end] != ';') end++
                val code = if (html.getOrNull(end) == ';') entity(html.substring(i, end)) else null
                if (code == null) append(c) else {
                    appendCodePoint(code)
                    i = end + 1
                }
            }
            else -> if (!c.isWhitespace()) append(c) else if (isNotEmpty() && last() != ' ') append(' ')
        }
    }
}
