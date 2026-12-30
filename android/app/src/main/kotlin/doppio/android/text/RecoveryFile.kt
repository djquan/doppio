package doppio.android.text

import doppio.android.api.Ink
import doppio.android.api.WireJson
import doppio.android.sync.RecoveredHighlight
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.nio.charset.CharacterCodingException
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.decodeFromJsonElement

private const val MAX_BYTES = 5 * 1024 * 1024
private const val MAX_COPIES = 5_000

class BadRecoveryFile(message: String = "Choose a recovered highlights file or a pending changes file from the Chrome extension.") : IOException(message)

internal data class RecoveryFile(val copies: List<RecoveredHighlight>, val fromExtension: Boolean)

/** Keep every part independently importable, counting JSON punctuation and escaped text in UTF-8. */
internal fun recoveryParts(copies: Sequence<RecoveredHighlight>): List<ByteArray> {
    val files = mutableListOf<ByteArray>()
    val part = ByteArrayOutputStream()
    var count = 0
    fun finish() {
        part.write(']'.code)
        files.add(part.toByteArray())
        part.reset()
        count = 0
    }
    for (copy in copies) {
        val row = WireJson.encodeToString(copy).encodeToByteArray()
        if (count == MAX_COPIES || (count > 0 && part.size() + row.size + 2 > MAX_BYTES)) finish()
        part.write(if (count == 0) '['.code else ','.code)
        part.write(row)
        count++
    }
    if (count > 0) finish()
    return files
}

/** Validate one format for the entire file. The reader chooses a destination article separately. */
internal fun InputStream.readRecoveryFile(): RecoveryFile {
    val bytes = readNBytes(MAX_BYTES + 1)
    if (bytes.size > MAX_BYTES) throw BadRecoveryFile("Choose a recovery file of 5 MiB or less.")
    val data = try {
        bytes.decodeToString(throwOnInvalidSequence = true).removePrefix("\uFEFF")
    } catch (_: CharacterCodingException) {
        throw BadRecoveryFile()
    }
    val file = try {
        RecoveryFile(Json.decodeFromString<List<RecoveredHighlight>>(data), fromExtension = false)
    } catch (_: SerializationException) {
        try {
            extensionFile(data)
        } catch (_: SerializationException) {
            throw BadRecoveryFile()
        }
    }
    checkSize(file.copies.size)
    for ((i, row) in file.copies.withIndex()) {
        if (!row.valid()) throw BadRecoveryFile("Check highlight ${i + 1} in the recovery file. Nothing was imported.")
    }
    return file.copy(copies = file.copies.distinct())
}

private fun checkSize(count: Int) {
    if (count == 0) throw BadRecoveryFile()
    if (count > MAX_COPIES) throw BadRecoveryFile("Import up to 5,000 highlights at a time.")
}

// Chrome deliberately omits page details. A pending deletion is never a passage to restore.
private fun extensionFile(data: String): RecoveryFile {
    val changes = Json.decodeFromString<List<Map<String, JsonPrimitive>>>(data)
    checkSize(changes.size)
    val copies = changes.mapNotNull { row ->
        val quote = row["quote"]?.takeIf { it.isString }?.content ?: throw BadRecoveryFile()
        if (row.size == 2 && row["remove"] == JsonPrimitive(true)) {
            if (quote.isBlank() || !quote.validText(Limit.QUOTE.max)) throw BadRecoveryFile()
            return@mapNotNull null
        }
        if (row.size != 3 || quote.isBlank()) throw BadRecoveryFile()
        val note = row["note"]?.takeIf { it.isString }?.content ?: throw BadRecoveryFile()
        val color = Json.decodeFromJsonElement<Ink>(row["color"] ?: throw BadRecoveryFile())
        RecoveredHighlight("", quote, note, color, emptyList())
    }
    if (copies.isEmpty()) throw BadRecoveryFile("This file contains only deletions. Nothing was imported.")
    return RecoveryFile(copies, fromExtension = true)
}

private fun String.validText(limit: Int) =
    countChars(this) <= limit && codePoints().noneMatch { it in 0xD800..0xDFFF }

// A note merged across devices can be longer than a single edit.
internal fun RecoveredHighlight.valid() =
    title.validText(Limit.QUOTE.max) && (quote.isNotBlank() || (quote.isEmpty() && note.isNotBlank())) && quote.validText(Limit.QUOTE.max) &&
        note.validText(10 * Limit.NOTE.max) && tags.size <= MAX_TAGS &&
        tags.all { it.isNotEmpty() && it.trim() == it && it.validText(Limit.TAG.max) } && tags.distinct().size == tags.size
