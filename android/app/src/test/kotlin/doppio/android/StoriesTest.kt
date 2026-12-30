package doppio.android

import doppio.android.api.DocumentSource
import doppio.android.api.Location
import doppio.android.session.ListSpec
import doppio.android.session.inReadingOrder
import doppio.android.session.storiesById
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class StoriesTest {
    private val title = "How the new train service will change the north coast"
    private val feed = ListSpec(Location.FEED, seen = false)

    private fun article(source: String, hour: Int, headline: String = title) =
        document(title = headline, location = Location.FEED, subscriptionId = source, sortAt = hour * 3_600_000L)
            .copy(source = DocumentSource.FEED)

    @Test fun keepsAllEditionsTogetherInACombinedFeedButLeavesOtherListsInOrder() {
        val one = article("Harbor", 100)
        val other = article("Times", 99, "The fisheries reopen")
        val two = article("Star", 95, title.uppercase().replace("HOW ", " ＨＯＷ\u00a0 "))
        val three = article("Express", 52)
        val all = listOf(one, other, two, three)
        val byId = all.associateBy { it.id }
        val order = byId.keys.toList()
        assertEquals(listOf(one.id, two.id, three.id, other.id), feed.inReadingOrder(order, byId))
        assertEquals(feed.inReadingOrder(order, byId), feed.copy(folder = "North").inReadingOrder(order, byId))
        assertEquals(order, feed.copy(subscription = "Star").inReadingOrder(order, byId))
        assertEquals(order, ListSpec(Location.INBOX).inReadingOrder(order, byId))
        val story = storiesById(all).getValue(two.id)
        assertEquals(2, story.number)
        assertEquals(listOf(one, two, three), story.articles)
        assertTrue(storiesById(listOf(other, two)).isEmpty())
    }

    @Test fun excludesShortTitlesRepeatedEntriesAndMailAndStartsANewGroupAfterTwoDays() {
        val one = article("North", 140)
        val same = article("North", 130)
        val mail = article("Mail", 120).copy(source = DocumentSource.NEWSLETTER)
        val short = listOf(article("North", 119, "Weather"), article("West", 118, "Weather"))
        val again = article("South", 112)
        val later = article("West", 90)
        val last = article("East", 80)
        val stories = storiesById(listOf(one, same, mail) + short + listOf(again, later, last))
        assertEquals(setOf(one.id, again.id, later.id, last.id), stories.keys)
        assertEquals(listOf(one, again), stories.getValue(again.id).articles)
        assertEquals(listOf(later, last), stories.getValue(later.id).articles)
    }
}
