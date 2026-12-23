package doppio.android

import doppio.android.api.ContentState
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.DocumentSource
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.Subscription

private var made = 0

fun document(
    id: String = "d${++made}",
    title: String = "An article",
    excerpt: String = "",
    kind: DocumentKind = DocumentKind.ARTICLE,
    location: Location = Location.INBOX,
    seen: Boolean = false,
    sortAt: Long = 0,
    contentId: Long = 1,
    subscriptionId: String? = null,
) = Document(
    id = id, kind = kind, source = DocumentSource.SAVED, subscriptionId = subscriptionId, url = "https://a.test/$id",
    title = title, excerpt = excerpt, wordCount = 0, contentId = contentId,
    contentState = if (kind == DocumentKind.BOOK) ContentState.NONE else ContentState.READY,
    location = location, seen = seen, progress = 0.0, tags = emptyList(), sortAt = sortAt,
)

fun highlight(id: String, documentId: String, quote: String = "q", note: String = "") = Highlight(
    id = id, documentId = documentId, source = "doppio", quote = quote, note = note, color = Ink.YELLOW, tags = emptyList(), highlightedAt = 0,
)

fun feed(title: String, folder: String? = null) =
    Subscription(id = title, feedUrl = "https://$title.example.org/feed", title = title, folder = folder, createdAt = 0)
