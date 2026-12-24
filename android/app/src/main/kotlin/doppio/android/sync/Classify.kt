package doppio.android.sync

import doppio.android.api.Failure
import kotlin.math.roundToLong

/**
 * The refusals that can never turn into a success. This version may meet one it does not know, and
 * then keeps the change for the version that does.
 */
private val FINAL = setOf("invalid", "not_found", "conflict", "too_large")

internal val Failure.isNotFound get() = this is Failure.Refused && status == 404 && code == "not_found"

/** What to do about a request that failed. */
sealed interface Verdict {
    data object Done : Verdict
    data object SignedOut : Verdict
    data class Drop(val message: String) : Verdict
    /** No other request will get through now either. */
    data class Wait(val offline: Boolean, val afterMs: Long? = null) : Verdict
    /** Only this change is stuck. */
    data class Hold(val afterMs: Long? = null) : Verdict
}

fun classify(op: Op, failure: Failure): Verdict = when (failure) {
    is Failure.Unreachable -> Verdict.Wait(offline = true, failure.retryAfterMs)
    is Failure.Refused -> when {
        failure.status == 401 -> Verdict.SignedOut
        failure.isNotFound && op.goneIsDone -> Verdict.Done
        failure.code == "upstream" && op is Op.Follow -> Verdict.Drop("That feed could not be reached, so it was not followed.")
        failure.status < 500 && failure.code in FINAL -> Verdict.Drop("The server refused a ${op.label}, so it was undone.")
        // A change to one's own library is only forbidden when a proxy gets in between, so the
        // change itself is fine and has to wait. So does everything else when the server is busy.
        failure.status in setOf(403, 408, 425, 429) -> Verdict.Wait(offline = false, failure.retryAfterMs)
        else -> Verdict.Hold(failure.retryAfterMs)
    }
}

/** Milliseconds to wait after the nth failed attempt in a row, from 1 s up to a minute. */
fun backoffMs(attempt: Int, retryAfterMs: Long? = null, jitter: Double = 0.0): Long {
    val base = 1000L shl attempt.coerceIn(0, 6)
    return (maxOf(base.coerceAtMost(60_000), retryAfterMs ?: 0) * (1 + 0.2 * jitter)).roundToLong()
}
