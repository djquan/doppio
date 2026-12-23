package doppio.android.text

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** What was typed as the server: its address, and the code if it is an invite link. */
data class ServerAddress(val url: HttpUrl, val invite: String?)

fun serverAddress(typed: String): ServerAddress? {
    val text = typed.trim()
    val url = (if ("://" in text) text else "https://$text").toHttpUrlOrNull() ?: return null
    val invite = url.fragment?.removePrefix("/join/")?.takeIf { it != url.fragment && it.isNotEmpty() }
    return ServerAddress(url.newBuilder().encodedPath("/").query(null).fragment(null).build(), invite)
}
