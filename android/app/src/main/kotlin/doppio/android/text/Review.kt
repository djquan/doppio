package doppio.android.text

import doppio.android.api.ReviewEntry
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** How many highlights make one day's review. */
const val DAILY = 5

class Review<T : ReviewEntry>(
    /** First what was looked at today, in that order, and then what comes next. */
    val list: List<T>,
    /** How many of them were looked at. */
    val done: Int,
    /** Eligible for extra review today. */
    val more: Int,
    val nextDue: Long?,
)

private val BY_AGE = compareBy<ReviewEntry>({ it.reviewedAt ?: it.highlightedAt }, { it.id })

fun ReviewEntry.scheduledFor(zone: ZoneId = ZoneId.systemDefault()): Long? {
    val reviewed = reviewedAt ?: return null
    val days = reviewIntervalDays ?: return null
    return Instant.ofEpochMilli(reviewed).atZone(zone).toLocalDate().plusDays(days.toLong())
        .atStartOfDay(zone).toInstant().toEpochMilli()
}

private val DATE = DateTimeFormatter.ofPattern("MMM d", Locale.ENGLISH)
fun reviewDate(at: Long): String = Instant.ofEpochMilli(at).atZone(ZoneId.systemDefault()).format(DATE)

/**
 * The review of the day that began at `start`, with `goal` highlights in it, or all that were looked
 * at if those are more. web/src/lib/review.ts has the same rule and says why, and review-cases.json
 * holds both to it.
 */
fun <T : ReviewEntry> reviewOf(all: List<T>, start: Long, goal: Int = DAILY): Review<T> {
    val zone = ZoneId.systemDefault()
    val list = mutableListOf<T>()
    val due = mutableListOf<Pair<Long, T>>()
    val rest = mutableListOf<T>()
    var nextDue: Long? = null
    for (mark in all) {
        val at = mark.scheduledFor(zone)
        if (at != null && at > start) nextDue = minOf(nextDue ?: at, at)
        when {
            (mark.reviewedAt ?: Long.MIN_VALUE) >= start -> list += mark
            at == null -> rest += mark
            at <= start -> due += at to mark
        }
    }
    list.sortWith(BY_AGE)
    val done = list.size
    due.sortWith(compareBy<Pair<Long, T>> { it.first }.thenBy(BY_AGE) { it.second })
    for ((_, mark) in due) {
        if (list.size >= goal) break
        list += mark
    }
    if (list.size >= goal) return Review(list, done, rest.size + due.size - (list.size - done), nextDue)
    rest.sortWith(BY_AGE)
    val taken = list.groupingBy { it.documentId }.eachCount().toMutableMap()
    while (list.size < goal && rest.isNotEmpty()) {
        val oldest = rest.first()
        val next = if (oldest.reviewedAt != null) oldest else rest.asSequence().filter { it.reviewedAt == null }.minBy { taken[it.documentId] ?: 0 }
        rest.remove(next)
        taken.merge(next.documentId, 1, Int::plus)
        list += next
    }
    return Review(list, done, rest.size, nextDue)
}
