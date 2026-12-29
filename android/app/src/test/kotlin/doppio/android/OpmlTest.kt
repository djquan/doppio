package doppio.android

import doppio.android.text.OpmlTooLarge
import doppio.android.text.readOpml
import java.io.ByteArrayInputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.fail
import org.junit.Test

class OpmlTest {
    private val maxBytes = 5 * 1024 * 1024

    @Test fun theLimitCountsBytesAndKeepsUnicodeIntact() {
        val text = " ".repeat(maxBytes - 4) + "📖"
        assertEquals(text, text.byteInputStream().readOpml())
    }

    @Test fun stopsAfterTheFirstExtraByte() {
        val stream = ByteArrayInputStream(ByteArray(maxBytes + 100))
        try {
            stream.readOpml()
            fail("Expected the import to stop at the limit")
        } catch (_: OpmlTooLarge) {
            assertEquals(99, stream.available())
        }
    }
}
