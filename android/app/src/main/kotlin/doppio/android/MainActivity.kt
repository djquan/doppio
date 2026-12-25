package doppio.android

import android.annotation.SuppressLint
import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import android.view.KeyboardShortcutGroup
import android.view.Menu
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import doppio.android.text.SharedPage
import doppio.android.text.sharedPage
import doppio.android.ui.Doppio
import doppio.android.ui.Keyboard
import doppio.android.ui.shortcutGroups
import kotlinx.coroutines.flow.MutableStateFlow

class MainActivity : ComponentActivity() {
    /** What another app shared, until a screen took it. */
    private val shared = MutableStateFlow<SharedPage?>(null)

    private val keyboard = Keyboard()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // After a restart, Android hands out the old intent once more.
        if (savedInstanceState == null) take(intent)
        setContent { Doppio(application as DoppioApp, shared, keyboard) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    // This is the public Activity callback. AndroidX marks its intermediate override as restricted.
    @SuppressLint("RestrictedApi")
    override fun dispatchKeyEvent(event: KeyEvent): Boolean =
        keyboard.press(event, typing = currentFocus?.onCheckIsTextEditor() == true) || super.dispatchKeyEvent(event)

    override fun onProvideKeyboardShortcuts(data: MutableList<KeyboardShortcutGroup>, menu: Menu?, deviceId: Int) {
        super.onProvideKeyboardShortcuts(data, menu, deviceId)
        data += shortcutGroups()
    }

    private fun take(intent: Intent) {
        if (intent.action != Intent.ACTION_SEND) return
        shared.value = sharedPage(intent.getStringExtra(Intent.EXTRA_SUBJECT), intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()) ?: SharedPage("", null)
    }
}
