package doppio.android.text

import doppio.android.sync.RecoveredHighlight
import java.io.IOException
import java.io.InputStream
import java.nio.charset.CharacterCodingException
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json

private const val MAX_BYTES = 5 * 1024 * 1024
private const val MAX_COPIES = 5_000

class BadRecoveryFile(message: String = "Choose the JSON file from Download recovered highlights.") : IOException(message)

/** Accept only the five exported fields. The reader chooses a destination article separately. */
internal fun InputStream.readRecoveryFile(): List<RecoveredHighlight> {
    val bytes = readNBytes(MAX_BYTES + 1)
    if (bytes.size > MAX_BYTES) throw BadRecoveryFile("Choose a recovery file of 5 MiB or less.")
    val rows = try {
        Json.decodeFromString<List<RecoveredHighlight>>(bytes.decodeToString(throwOnInvalidSequence = true).removePrefix("\uFEFF"))
    } catch (_: CharacterCodingException) {
        throw BadRecoveryFile()
    } catch (_: SerializationException) {
        throw BadRecoveryFile()
    }
    if (rows.isEmpty()) throw BadRecoveryFile()
    if (rows.size > MAX_COPIES) throw BadRecoveryFile("Import up to 5,000 highlights at a time.")
    for ((i, row) in rows.withIndex()) {
        if (!row.valid()) throw BadRecoveryFile("Check highlight ${i + 1} in the recovery file. Nothing was imported.")
    }
    return rows.distinct()
}

private fun String.validText(limit: Int) =
    countChars(this) <= limit && codePoints().noneMatch { it in 0xD800..0xDFFF }

// A note merged across devices can be longer than a single edit.
private fun RecoveredHighlight.valid() =
    title.validText(Limit.QUOTE.max) && quote.isNotBlank() && quote.validText(Limit.QUOTE.max) &&
        note.validText(10 * Limit.NOTE.max) && tags.size <= MAX_TAGS &&
        tags.all { it.isNotEmpty() && it.trim() == it && it.validText(Limit.TAG.max) } && tags.distinct().size == tags.size
