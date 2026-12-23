package doppio.android

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import doppio.android.text.SharedPage
import doppio.android.text.sharedPage
import doppio.android.ui.Doppio
import kotlinx.coroutines.flow.MutableStateFlow

class MainActivity : ComponentActivity() {
    /** What another app shared, until a screen took it. */
    private val shared = MutableStateFlow<SharedPage?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // After a restart, Android hands out the old intent once more.
        if (savedInstanceState == null) take(intent)
        setContent { Doppio(application as DoppioApp, shared) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    private fun take(intent: Intent) {
        if (intent.action != Intent.ACTION_SEND) return
        shared.value = sharedPage(intent.getStringExtra(Intent.EXTRA_SUBJECT), intent.getStringExtra(Intent.EXTRA_TEXT)) ?: SharedPage("", null)
    }
}
