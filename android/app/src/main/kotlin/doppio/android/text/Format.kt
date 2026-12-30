package doppio.android.text

import doppio.android.api.Document
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlin.math.roundToLong

val Document.site: String get() = siteName.orEmpty().ifEmpty { hostOf(url) }

fun progressLabel(progress: Double): String = when {
    progress > 0 && progress < 0.01 -> "<1% read"
    progress > 0.99 && progress < 1 -> ">99% read"
    else -> "${(progress * 100).roundToLong()}% read"
}

private const val MIN = 60_000L
private const val HOUR = 60 * MIN
private const val DAY = 24 * HOUR
/** From here on an age is shown as a date. */
private const val DATED = 30 * DAY

private fun local(ms: Long) = Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault())

/** Short, plain age: "now", "5 min", "3 h", "2 d", then a date. */
fun age(ms: Long, now: Long = System.currentTimeMillis()): String {
    val passed = maxOf(0, now - ms)
    return when {
        passed < MIN -> "now"
        passed < HOUR -> "${passed / MIN} min"
        passed < DAY -> "${passed / HOUR} h"
        passed < DATED -> "${passed / DAY} d"
        else -> local(ms).format(DateTimeFormatter.ofPattern(if (passed > 300 * DAY) "MMM d, yyyy" else "MMM d", Locale.ENGLISH))
    }
}

/** An age for a sentence: "just now", "3 h ago", or the date. */
fun ago(ms: Long, now: Long = System.currentTimeMillis()): String = when {
    now - ms < MIN -> "just now"
    now - ms < DATED -> "${age(ms, now)} ago"
    else -> age(ms, now)
}

internal fun readingMinutes(words: Long) = if (words <= 0L) 0L else maxOf(1, (words / 230.0).roundToLong())

fun readingTime(words: Long): String = if (words == 0L) "" else "${readingMinutes(words)} min read"

fun fullDate(ms: Long): String = local(ms).format(DateTimeFormatter.ofLocalizedDate(FormatStyle.LONG).withLocale(Locale.ENGLISH))

fun plural(n: Int, one: String, many: String = "${one}s") = "$n ${if (n == 1) one else many}"
