package doppio.android.text

import java.security.SecureRandom
import java.util.UUID

private val random = SecureRandom()

/** A UUIDv7: 48 bits of Unix milliseconds, then random. Sorts by creation time. */
fun uuidv7(now: Long = System.currentTimeMillis()): String {
    val high = (now shl 16) or 0x7000L or (random.nextLong() and 0x0fffL)
    val low = (random.nextLong() and 0x3fffffffffffffffL) or Long.MIN_VALUE
    return UUID(high, low).toString()
}

/** Server IDs become local file and directory names. Accept only the usual dashed form. */
fun String.isUuid(): Boolean = try {
    length == 36 && UUID.fromString(this).toString().equals(this, ignoreCase = true)
} catch (_: IllegalArgumentException) {
    false
}
