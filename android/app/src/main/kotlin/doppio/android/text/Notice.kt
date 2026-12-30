package doppio.android.text

import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.DocumentSource
import doppio.android.sync.Body

/** `failed` means that the server tried, so another try and the original page are worth offering. */
data class Notice(val text: String, val hint: String? = null, val failed: Boolean = false)

private val LOADING = Notice("Loading the article.")
private val NOT_HERE = Notice(
    "This article is not saved on this device.",
    "It opens when Doppio can reach the server, and is kept for offline use after that.",
)

/**
 * What to say above an article. `body` is null while it is on its way. The words are those of
 * web/src/reader/notice.ts, with directions to the page viewer on Android.
 */
fun noticeFor(document: Document, body: Body?, offline: Boolean): Notice? {
    val fromFeed = document.source == DocumentSource.FEED
    val fromMail = document.source == DocumentSource.NEWSLETTER
    val file = document.source == DocumentSource.FILE
    val here = body is Body.Ready && body.html.isNotBlank()
    val unknown = when (body) {
        null -> LOADING
        Body.Offline -> NOT_HERE
        else -> null
    }
    return when (document.contentState) {
        ContentState.NONE -> Notice(
            if (fromMail) "Doppio no longer has the text of this mail, only your highlights."
            else "This is a book from Kindle. It has no text here, only your highlights.",
        )
        ContentState.PENDING -> when {
            file -> Notice(if (here) "The file is being read again. This is the copy from before." else "The file is being read. It will appear here when that is done.")
            here -> Notice("Showing ${if (fromFeed) "what the feed sent" else "the copy saved earlier"}. The full page is still being fetched.")
            fromFeed && unknown != null -> unknown
            offline || body == Body.Offline -> Notice("This page has not been fetched yet. That happens when Doppio can reach the server.")
            else -> Notice("The page is still being fetched. It will appear here when it is ready.")
        }
        ContentState.FAILED -> when {
            file -> Notice(if (here) "The file could not be read again, so this is the copy from before." else "The file could not be read.", failed = true)
            here && fromFeed -> Notice("The page could not be fetched, so this is what the feed sent.", failed = true)
            here -> Notice("The page could not be fetched again, so this is the copy saved earlier.", failed = true)
            else -> unknown ?: Notice("The page could not be fetched.", failed = true)
        }
        ContentState.READY -> when {
            here -> null
            document.kind == DocumentKind.PDF && body is Body.Ready -> Notice(
                "This PDF is a scan. It has pictures of its pages and no text, so there is nothing to highlight or to search for.",
                "Choose More actions, then View PDF pages. To keep them on this device, choose Save all PDF pages offline.",
            )
            else -> unknown ?: Notice("The server has no text for this article.", failed = !fromMail)
        }
    }
}
