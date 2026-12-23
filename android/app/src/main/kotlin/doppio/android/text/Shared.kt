package doppio.android.text

/** What another app shared. The address is empty when there is none in it. */
data class SharedPage(val url: String, val title: String?)

private val ADDRESS = Regex("""https?://[^\s<>"]+""", RegexOption.IGNORE_CASE)
private const val PUNCTUATION = ".,;:!?'\"]}’”"

/** The address in a piece of text, without the punctuation of the sentence around it. */
private fun addressIn(text: String?): String? {
    var url = ADDRESS.find(text.orEmpty())?.value ?: return null
    while (url.isNotEmpty()) {
        val unopened = url.endsWith(')') && url.count { it == ')' } > url.count { it == '(' }
        if (!unopened && url.last() !in PUNCTUATION) return url
        url = url.dropLast(1)
    }
    return null
}

fun sharedPage(subject: String?, text: String?): SharedPage? {
    if (subject.isNullOrBlank() && text.isNullOrBlank()) return null
    val url = addressIn(text) ?: addressIn(subject)
    return SharedPage(url.orEmpty(), subject?.trim()?.takeIf { it.isNotEmpty() && addressIn(it) == null })
}
