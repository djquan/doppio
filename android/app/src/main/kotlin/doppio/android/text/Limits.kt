package doppio.android.text

import java.util.Locale
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** What the server refuses. The numbers are in crates/doppio-server/src/api and auth. */
enum class Limit(val max: Int, val subject: String) {
    NOTE(20_000, "A note"),
    QUOTE(20_000, "A highlight"),
    TAG(64, "A tag"),
    SAVE_TITLE(500, "A title"),
    FEED_NAME(200, "A feed name"),
    FOLDER(200, "A folder name"),
}

const val MAX_TAGS = 50
const val PASSWORD_MIN = 10
const val PASSWORD_MAX = 256
const val LOCKOUT_MINUTES = 15

/** The server counts code points. `length` counts an emoji as two. */
fun countChars(text: String): Int = text.codePointCount(0, text.length)

fun newPasswordProblem(text: String): String? =
    "Use $PASSWORD_MIN to $PASSWORD_MAX characters for the new password.".takeUnless { countChars(text) in PASSWORD_MIN..PASSWORD_MAX }

fun clip(text: String, limit: Limit): String =
    if (countChars(text) <= limit.max) text else text.substring(0, text.offsetByCodePoints(0, limit.max))

/** What to tell the person, or null if the server will take it. */
fun tooLong(what: Limit, text: String): String? {
    val count = countChars(text)
    if (count <= what.max) return null
    return String.format(Locale.ENGLISH, "%s can have at most %,d characters. This one has %,d.", what.subject, what.max, count)
}

fun badTags(tags: List<String>): String? =
    tags.firstNotNullOfOrNull { tooLong(Limit.TAG, it) }
        ?: "There can be at most $MAX_TAGS tags.".takeIf { tags.size > MAX_TAGS }

sealed interface PageAddress {
    data class Good(val url: String) : PageAddress
    data class Bad(val problem: String) : PageAddress
}

/** The address to save, or why it cannot be saved. */
fun pageAddress(text: String): PageAddress {
    val url = text.trim().toHttpUrlOrNull()
        ?: return PageAddress.Bad("Enter a full web address, starting with http:// or https://.")
    if (url.username.isNotEmpty() || url.password.isNotEmpty()) {
        return PageAddress.Bad("Doppio cannot save an address that has a user name or password in it. Take it out and try again.")
    }
    return PageAddress.Good(url.toString())
}

private val TRACKING = setOf(
    "fbclid", "gclid", "dclid", "msclkid", "yclid", "twclid", "igshid", "mc_cid", "mc_eid", "_hsenc", "_hsmi", "mkt_tok", "vero_id",
)

/** Two addresses with the same key are one page. The server's rule is in fetch/normalize.rs. */
fun pageKey(address: String): String {
    val url = address.toHttpUrlOrNull() ?: return address
    val key = url.newBuilder().fragment(null)
    for (name in url.queryParameterNames) {
        val lower = name.lowercase(Locale.ROOT)
        if (lower.startsWith("utm_") || lower in TRACKING) key.removeAllQueryParameters(name)
    }
    return key.build().toString().removeSuffix("?")
}

fun hostOf(url: String?): String =
    url?.toHttpUrlOrNull()?.host?.removePrefix("www.").orEmpty()
