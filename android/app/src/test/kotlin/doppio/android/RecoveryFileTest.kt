package doppio.android

import doppio.android.api.Ink
import doppio.android.api.WireJson
import doppio.android.sync.RecoveredHighlight
import doppio.android.text.BadRecoveryFile
import doppio.android.text.readRecoveryFile
import doppio.android.text.recoveryParts
import java.io.ByteArrayInputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class RecoveryFileTest {
    private val copy = RecoveredHighlight("A spring", "Clouds over ☕", "Fog", Ink.PINK, listOf("rain"))
    private fun read(text: String) = text.byteInputStream().readRecoveryFile().copies

    @Test fun aNoteOnlyCopyRoundTripsLocallyButChromeEditsStillNeedAQuote() {
        val note = copy.copy(quote = "")
        assertEquals(listOf(note), read(WireJson.encodeToString(listOf(note))))
        assertThrows(BadRecoveryFile::class.java) { read(WireJson.encodeToString(listOf(note.copy(note = "")))) }
        assertThrows(BadRecoveryFile::class.java) { read("""[{"quote":"","color":"pink","note":"Fog"}]""") }
    }

    @Test fun everyDownloadPartFitsTheImporterEvenWithMultibyteTextAndEscapes() {
        val large = "🌊\n\"".repeat(60_000)
        for (rows in listOf(List(14) { copy.copy(quote = "$it", note = large) }, List(5_001) { copy.copy(quote = "$it") })) {
            val parts = recoveryParts(rows.asSequence())
            assertEquals(2, parts.size)
            assertEquals(rows, parts.flatMap { it.inputStream().readRecoveryFile().copies })
        }
        assertEquals(0, recoveryParts(emptySequence()).size)
    }

    @Test fun pendingExtensionNotesBecomeLocalCopiesAndDeletionsNeverDo() {
        val change = """{"quote":"Clouds over ☕","color":"pink","note":"Fog"}"""
        val removal = """{"quote":"No longer saved","remove":true}"""
        val expected = listOf(copy.copy(title = "", tags = emptyList()))
        assertEquals(expected, read("[$change,$removal,$change]"))
        assertEquals(expected, read("[$removal,$change]"))
        val error = assertThrows(BadRecoveryFile::class.java) { read("[$removal]") }
        assertEquals("This file contains only deletions. Nothing was imported.", error.message)
        for (bad in listOf(
            WireJson.encodeToString(copy), change.replace("pink", "other"), """{"quote":"Rain"}""",
            removal.replace("true", "false"), removal.replace("No longer saved", ""),
            change.dropLast(1) + ""","remove":true}""", change.dropLast(1) + ""","id":"extra"}""",
        )) {
            assertThrows(BadRecoveryFile::class.java) { read("[$change,$bad]") }
            assertThrows(BadRecoveryFile::class.java) { read("[$bad,$change]") }
        }
    }

    @Test fun aMergedNoteAndTwoSourcesSurviveAnExportAndRepeatedRowsCountOnce() {
        val merged = copy.copy(note = "🍃".repeat(20_001))
        val other = copy.copy(title = "A river")
        assertEquals(listOf(copy, merged, other), read(WireJson.encodeToString(listOf(copy, merged, copy, other))))
    }

    @Test fun anInvalidEntryRefusesTheEntireFile() {
        for (bad in listOf(
            copy.copy(quote = "  "), copy.copy(quote = "🌊".repeat(20_001)), copy.copy(note = "a".repeat(200_001)),
            copy.copy(tags = listOf("a", "a")), copy.copy(tags = listOf("a ")), copy.copy(tags = listOf("🌊".repeat(65))),
        )) {
            assertThrows(BadRecoveryFile::class.java) { read(WireJson.encodeToString(listOf(copy, bad))) }
        }
        val original = WireJson.encodeToString(copy)
        for (bad in listOf(
            "[]", "{}", "[$original, {}]", "[$original] true", "[$original, ${original.dropLast(1)},\"id\":\"some-id\"}]",
            "[$original]".replace("\"Fog\"", "1"), "[$original]".replace("Fog", "\\ud800"),
            "[$original]".replace("pink", "purple"), "[$original]".replace("rain", ""),
        )) {
            assertThrows(BadRecoveryFile::class.java) { read(bad) }
        }
        assertThrows(BadRecoveryFile::class.java) { read(WireJson.encodeToString(List(5_001) { copy })) }
        assertThrows(BadRecoveryFile::class.java) { ByteArrayInputStream(byteArrayOf(-1)).readRecoveryFile() }
    }

    @Test fun readingStopsAfterOneByteOverTheLimit() {
        val stream = ByteArrayInputStream(ByteArray(5 * 1024 * 1024 + 100))
        assertThrows(BadRecoveryFile::class.java) { stream.readRecoveryFile() }
        assertEquals(99, stream.available())
    }
}
