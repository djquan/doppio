package doppio.android

import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import doppio.android.session.Accounts
import doppio.android.session.Background
import doppio.android.session.Prefs
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

class DoppioApp : Application() {
    lateinit var prefs: Prefs
        private set
    lateinit var accounts: Accounts
        private set

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(this)
        accounts = Accounts(this, prefs)
        Background.schedule(this)
        syncWhileOpen()
    }

    /** `agreed` is how many unsent changes the person was told they lose. With more of them by now, they are asked again. */
    fun signOut(agreed: Int) {
        ProcessLifecycleOwner.get().lifecycleScope.launch {
            if (accounts.unsent() > agreed) return@launch
            if (!accounts.signOut()) Background.soon(this@DoppioApp)
        }
    }

    private fun syncWhileOpen() {
        val process = ProcessLifecycleOwner.get()
        process.lifecycleScope.launch {
            process.repeatOnLifecycle(Lifecycle.State.STARTED) {
                launch {
                    accounts.session.collectLatest { session ->
                        session ?: return@collectLatest
                        session.engine.cycle(force = true)
                        while (true) {
                            delay(60_000)
                            session.engine.cycle()
                        }
                    }
                }
                try {
                    awaitCancellation()
                } finally {
                    leave()
                }
            }
        }
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                accounts.session.value?.engine?.cycle(force = true)
            }
        })
    }

    /** The app is not on screen any more, and Android may end it without another word. */
    private fun leave() {
        val session = accounts.session.value ?: return
        session.queues.save()
        if (session.status.value.pending > 0) Background.soon(this)
    }
}
