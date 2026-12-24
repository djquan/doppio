package doppio.android.text

import doppio.android.api.Document
import doppio.android.api.DocumentSource
import doppio.android.api.Highlight
import java.util.Locale

/** A Kindle book is known through its highlights and has no text here, unlike a book that was sent as a file. */
val Document.fromKindle: Boolean get() = source == DocumentSource.KINDLE

/** Who or what it is from, for under its title. */
val Document.origin: String get() = if (fromKindle) author.orEmpty() else site

private val Highlight.place: Long get() = anchor?.start?.toLong() ?: position ?: highlightedAt

/** In the order of the text. The ids of a book's highlights go by their exact place, which the location is too coarse for. */
val byPlace: Comparator<Highlight> = compareBy({ it.place }, { it.id })

/** Where in the book, as a Kindle says it. */
val Highlight.location: String get() = if (source == "kindle" && position != null) "Location ${String.format(Locale.US, "%,d", position)}" else ""

/** To paste elsewhere. A note from a Kindle can stand without a quote. */
val Highlight.asText: String get() = listOf(quote, note).filter { it.isNotEmpty() }.joinToString("\n\n")
