package doppio.android.store

import java.io.File
import java.io.IOException

/**
 * The texts of the stored articles, one file for each. They are not in the database, because Android
 * cannot read a row of more than 2 MB from it.
 */
class Texts(private val folder: File) {
    init {
        folder.mkdirs()
    }

    private fun nameFor(documentId: String, contentId: Long) = "$documentId-$contentId"

    /** A row can survive an interrupted file restore. Keep its age for eviction, but fetch the text again. */
    fun available(rows: List<Content>): Map<String, Long?> {
        val names = folder.list()?.toHashSet().orEmpty()
        return rows.associate { row ->
            row.documentId to row.contentId.takeIf { nameFor(row.documentId, it) in names }
        }
    }

    fun read(documentId: String, contentId: Long): String? = try {
        fileFor(documentId, contentId).readText()
    } catch (_: IOException) {
        null
    }

    internal fun fileFor(documentId: String, contentId: Long) = File(folder, nameFor(documentId, contentId))

    fun sweep(kept: List<Content>) = folder.keepOnly(kept.map { nameFor(it.documentId, it.contentId) }.toSet())
}

private const val PART = ".part"

/** Writes the whole file or leaves the old one. */
fun File.replaceWith(bytes: ByteArray) = stage(bytes) { commit -> commit() }

/** Write large files outside the database transaction. Only the final rename needs its lock. */
internal inline fun <T> File.stage(bytes: ByteArray, use: (commit: () -> Unit) -> T): T {
    val part = File.createTempFile(name, PART, parentFile)
    try {
        part.writeBytes(bytes)
        return use {
            if (!part.renameTo(this)) throw IOException("could not write $name")
        }
    } finally {
        part.delete()
    }
}

/** Deletes every other file, except those from the last hour, which may still be on their way in. */
fun File.keepOnly(names: Set<String>) {
    val old = System.currentTimeMillis() - 3600 * 1000
    listFiles()?.filter { it.name !in names && it.lastModified() < old }?.forEach { it.delete() }
}
