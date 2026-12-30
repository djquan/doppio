package doppio.android.store

import android.util.Log
import doppio.android.api.API_PREFIX
import doppio.android.api.Api
import doppio.android.api.Failure
import doppio.android.api.Reply
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

const val IMAGES = "$API_PREFIX/images/"

/** The images of the stored articles, as files named after their address on the server. */
class Images(private val folder: File, private val api: Api) {
    /** Images that Doppio said it cannot get. They are not asked for again until the app starts anew. */
    private val refused: MutableSet<String> = ConcurrentHashMap.newKeySet()

    init {
        folder.mkdirs()
    }

    private fun fileFor(path: String): File {
        val hash = MessageDigest.getInstance("SHA-256").digest(path.toByteArray())
        return File(folder, hash.toHexString())
    }

    fun has(path: String) = fileFor(path).length() > 0

    fun retry(paths: Collection<String>) {
        refused.removeAll(paths.toSet())
    }

    enum class Got { STORED, REFUSED, NO_ANSWER }

    /** Stores the image unless it is here already. */
    suspend fun keep(path: String): Got {
        if (has(path)) return Got.STORED
        if (path in refused) return Got.REFUSED
        return when (val reply = api.image(path)) {
            is Reply.Ok -> try {
                fileFor(path).replaceWith(reply.data)
                Got.STORED
            } catch (e: IOException) {
                Log.w("Doppio", "a picture was not kept", e)
                Got.NO_ANSWER
            }
            is Reply.Failed -> {
                val code = (reply.failure as? Failure.Refused)?.code
                if (code != "not_found" && code != "upstream") return Got.NO_ANSWER
                refused += path
                Got.REFUSED
            }
        }
    }

    /** The image from this device, or from the server if it is not here yet. */
    suspend fun open(path: String): File? = if (keep(path) == Got.STORED) fileFor(path) else null

    fun sweep(used: Set<String>) = folder.keepOnly(used.map { fileFor(it).name }.toSet())
}

private val IMAGE = Regex("""<img\b[^>]*?\bsrc="([^"]+)"""", RegexOption.IGNORE_CASE)

fun imagesIn(html: String): List<String> =
    IMAGE.findAll(html).map { it.groupValues[1].replace("&amp;", "&") }.filter { it.startsWith(IMAGES) }.distinct().toList()
