package doppio.android.text

import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.DocumentSource
import doppio.android.sync.Body

/** `failed` means that the server tried, so another try and the original page are worth offering. */
data class Notice(val text: String, val hint: String? = null, val failed: Boolean = false)

private val LOADING = Notice("Loading the article.")
private val NOT_HERE = Notice(
    "This article is not saved on this device.",
    "It opens when Doppio can reach the server, and is kept for offline use after that.",
)

/** What to say above an article. `body` is null while it is on its way. The words are those of web/src/reader/notice.ts. */
fun noticeFor(document: Document, body: Body?, offline: Boolean): Notice? {
    val fromFeed = document.source == DocumentSource.FEED
    val here = body is Body.Ready && body.html.isNotBlank()
    val unknown = when (body) {
        null -> LOADING
        Body.Offline -> NOT_HERE
        else -> null
    }
    return when (document.contentState) {
        ContentState.NONE -> Notice("This is a book from Kindle. It has no text here, only your highlights.")
        ContentState.PENDING -> when {
            here -> Notice("Showing ${if (fromFeed) "what the feed sent" else "the copy saved earlier"}. The full page is still being fetched.")
            fromFeed && unknown != null -> unknown
            offline || body == Body.Offline -> Notice("This page has not been fetched yet. That happens when Doppio can reach the server.")
            else -> Notice("The page is still being fetched. It will appear here when it is ready.")
        }
        ContentState.FAILED -> when {
            here && fromFeed -> Notice("The page could not be fetched, so this is what the feed sent.", failed = true)
            here -> Notice("The page could not be fetched again, so this is the copy saved earlier.", failed = true)
            else -> unknown ?: Notice("The page could not be fetched.", failed = true)
        }
        ContentState.READY -> if (here) null else unknown ?: Notice("The server has no text for this article.", failed = true)
    }
}
