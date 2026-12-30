package doppio.android.store

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.system.ErrnoException
import android.system.Os
import android.util.Log
import doppio.android.api.API_PREFIX
import doppio.android.api.Api
import doppio.android.api.Failure
import doppio.android.api.Reply
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async

const val IMAGES = "$API_PREFIX/images/"

/** The images of the stored articles, as files named after their address on the server. */
class Images(private val folder: File, private val api: Api, private val scope: CoroutineScope) {
    private val downloads = mutableMapOf<String, Deferred<Got>>()
    /** Background downloads skip refused images until a foreground retry or restart. */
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

    /** Leaving the reader must not cancel a download the offline sync is waiting for. */
    suspend fun keep(path: String): Got {
        if (has(path)) return Got.STORED
        val request = synchronized(downloads) {
            downloads[path] ?: scope.async(Dispatchers.IO) { download(path) }.also { started ->
                downloads[path] = started
                started.invokeOnCompletion { synchronized(downloads) { downloads.remove(path, started) } }
            }
        }
        return request.await()
    }

    private suspend fun download(path: String): Got {
        if (has(path)) return Got.STORED
        if (path in refused) return Got.REFUSED
        return when (val reply = api.image(path)) {
            is Reply.Ok -> try {
                if (reply.data.isEmpty()) return Got.NO_ANSWER
                fileFor(path).stage(reply.data) { commit -> synchronized(this) { commit() } }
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
    suspend fun open(path: String): File? {
        refused.remove(path)
        return if (keep(path) == Got.STORED) fileFor(path) else null
    }

    private fun File.inode(): Long? = try {
        Os.stat(path).st_ino
    } catch (_: ErrnoException) {
        null
    }

    internal suspend fun page(path: String): Bitmap? = open(path)?.let { decode(it) }

    /** Check only an image that failed in WebView. Never download or allocate a full-size bitmap here. */
    internal fun checkFile(path: String) {
        decode(fileFor(path), checkOnly = true)?.recycle()
    }

    /** A concurrent retry may have already replaced the damaged copy. */
    private fun decode(file: File, checkOnly: Boolean = false): Bitmap? {
        val inode = file.inode()
        return try {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(file)) { decoder, _, _ ->
                if (checkOnly) decoder.setTargetSize(1, 1)
            }
        } catch (e: ImageDecoder.DecodeException) {
            val damaged = e.error == ImageDecoder.DecodeException.SOURCE_INCOMPLETE ||
                e.error == ImageDecoder.DecodeException.SOURCE_MALFORMED_DATA
            if (damaged && inode != null) synchronized(this) {
                if (file.inode() == inode) file.delete()
            }
            null
        } catch (_: IOException) {
            null
        }
    }

    fun sweep(used: Set<String>) = folder.keepOnly(used.map { fileFor(it).name }.toSet())
}

private val IMAGE = Regex("""<img\b[^>]*?\bsrc="([^"]+)"""", RegexOption.IGNORE_CASE)

fun imagesIn(html: String): List<String> =
    IMAGE.findAll(html).map { it.groupValues[1].replace("&amp;", "&") }.filter { it.startsWith(IMAGES) }.distinct().toList()
