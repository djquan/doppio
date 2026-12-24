package doppio.android

import android.view.KeyEvent
import doppio.android.ui.Matcher
import doppio.android.ui.SHORTCUTS
import doppio.android.ui.Scope
import doppio.android.ui.keyOf
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The cases of web/src/app/keys.test.ts. */
class KeysTest {
    private var now = 0L
    private val matcher = Matcher(now = { now })
    private fun press(key: String, scope: Scope? = null) = matcher.press(key, scope)?.label

    @Test fun oneKeyMeansWhatThePlaceMakesOfIt() {
        assertEquals("Next item", press("j", Scope.LIST))
        assertEquals("Next article", press("j", Scope.READER))
        assertEquals("Next highlight", press("j", Scope.REVIEW))
        assertEquals("Next highlight", press("Space", Scope.REVIEW))
        assertNull(press("j"))
        assertEquals("Next item", press("Down", Scope.LIST))
        assertEquals("Search", press("/", Scope.READER))
    }

    @Test fun aSequenceIsTwoKeysInTime() {
        assertNull(press("g", Scope.LIST))
        assertEquals("Later", press("l", Scope.LIST))
        assertEquals("Read later", press("l", Scope.LIST))
        press("g", Scope.LIST)
        now += 1_201
        assertEquals("Read later", press("l", Scope.LIST))
    }

    @Test fun aSecondKeyWithoutMeaningIsTakenByItself() {
        press("g", Scope.READER)
        assertEquals("Next article", press("j", Scope.READER))
    }

    @Test fun noTwoShortcutsShareAKeyInOnePlace() {
        for (scope in Scope.entries) {
            val keys = SHORTCUTS.filter { it.scope == scope }.flatMap { listOfNotNull(it.keys, it.also) }
            assertEquals(keys.distinct(), keys)
        }
    }

    @Test fun capsLockChangesNothingAndShiftDoes() {
        assertEquals("m", keyOf(KeyEvent.KEYCODE_M, 'M'.code, shift = false))
        assertEquals("M", keyOf(KeyEvent.KEYCODE_M, 'm'.code, shift = true))
        assertEquals("?", keyOf(KeyEvent.KEYCODE_SLASH, '?'.code, shift = true))
        assertEquals("Shift+Space", keyOf(KeyEvent.KEYCODE_SPACE, ' '.code, shift = true))
        assertEquals("#", keyOf(KeyEvent.KEYCODE_3, '#'.code, shift = true))
        assertEquals("Delete", keyOf(KeyEvent.KEYCODE_FORWARD_DEL, 0, shift = false))
        assertNull(keyOf(KeyEvent.KEYCODE_DEL, 0, shift = false))
        assertNull(keyOf(KeyEvent.KEYCODE_ENTER, '\n'.code, shift = false))
        assertNull(keyOf(KeyEvent.KEYCODE_SHIFT_LEFT, 0, shift = true))
    }
}
