package doppio.android.text

import doppio.android.api.ReviewEntry

/** How many highlights make one day's review. */
const val DAILY = 5

class Review<T : ReviewEntry>(
    /** First what was looked at today, in that order, and then what comes next. */
    val list: List<T>,
    /** How many of them were looked at. */
    val done: Int,
    /** How many more there are that the person did not look at today. */
    val more: Int,
)

private val BY_AGE = compareBy<ReviewEntry>({ it.reviewedAt ?: it.highlightedAt }, { it.id })

/**
 * The review of the day that began at `start`, with `goal` highlights in it, or all that were looked
 * at if those are more. web/src/lib/review.ts has the same rule and says why, and review-cases.json
 * holds both to it.
 */
fun <T : ReviewEntry> reviewOf(all: List<T>, start: Long, goal: Int = DAILY): Review<T> {
    val (today, others) = all.sortedWith(BY_AGE).partition { (it.reviewedAt ?: 0) >= start }
    val list = today.toMutableList()
    val rest = others.toMutableList()
    val taken = today.groupingBy { it.documentId }.eachCount().toMutableMap()
    while (list.size < goal && rest.isNotEmpty()) {
        val oldest = rest.first()
        val next = if (oldest.reviewedAt != null) oldest else rest.filter { it.reviewedAt == null }.minBy { taken[it.documentId] ?: 0 }
        rest.remove(next)
        taken.merge(next.documentId, 1, Int::plus)
        list += next
    }
    return Review(list, today.size, rest.size)
}
