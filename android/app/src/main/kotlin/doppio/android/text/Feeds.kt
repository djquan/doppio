package doppio.android.text

import doppio.android.api.Subscription
import doppio.android.api.SubscriptionKind
import java.text.Collator

private val BETWEEN = Regex("""\s+[-|:·\u2013\u2014]\s+""")

/**
 * What to call a feed on screen. Sites like to say their name twice, as in "The Verge - Full RSS for
 * subscribers | The Verge", and once is enough.
 */
val Subscription.name: String
    get() {
        val parts = title.split(BETWEEN)
        return if (parts.size > 1 && parts.first().isNotEmpty() && parts.first() == parts.last()) parts.first() else title
    }

val Subscription.isNewsletter: Boolean get() = kind == SubscriptionKind.NEWSLETTER

/** Where its articles come from: the address of the feed, or of who sends the newsletter. */
val Subscription.address: String get() = if (isNewsletter) feedUrl.substringAfter('/') else feedUrl

/** The feeds without a folder have no name here, and come last. */
data class FeedFolder(val name: String?, val feeds: List<Subscription>)

fun byFolder(feeds: List<Subscription>): List<FeedFolder> {
    val order = Collator.getInstance()
    return feeds.sortedWith(compareBy(order) { it.name })
        .groupBy { it.folder?.ifEmpty { null } }
        .map { (name, feeds) -> FeedFolder(name, feeds) }
        .sortedWith(compareBy<FeedFolder> { it.name == null }.thenBy(order) { it.name.orEmpty() })
}

fun foldersOf(feeds: List<Subscription>): List<String> = byFolder(feeds).mapNotNull { it.name }
