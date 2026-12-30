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
import doppio.android.session.SignOutResult
import doppio.android.session.SignOutWarning
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

class DoppioApp : Application() {
    lateinit var prefs: Prefs
        private set
    lateinit var accounts: Accounts
        private set

    private var sendWhileAway: Job? = null

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(this)
        accounts = Accounts(this, prefs)
        Background.schedule(this)
        syncWhileOpen()
    }

    internal fun signOut(agreed: SignOutWarning, onProblem: (String) -> Unit) {
        ProcessLifecycleOwner.get().lifecycleScope.launch {
            when (accounts.signOut(agreed)) {
                SignOutResult.COMPLETE -> Unit
                SignOutResult.OFFLINE -> Background.soon(this@DoppioApp)
                SignOutResult.CHANGED -> onProblem("Local changes arrived. Check the warning again.")
                SignOutResult.FAILED -> onProblem("Could not sign out. Check the free space on this device and try again.")
            }
        }
    }

    private fun syncWhileOpen() {
        val process = ProcessLifecycleOwner.get()
        process.lifecycleScope.launch {
            process.repeatOnLifecycle(Lifecycle.State.STARTED) {
                sendWhileAway?.cancel()
                sendWhileAway = null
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
        // A note or reading position saved on stop may commit after the activity has disappeared.
        sendWhileAway = session.scope.launch(start = CoroutineStart.UNDISPATCHED) {
            session.status.map { it.pending > 0 }.distinctUntilChanged().collect { waiting ->
                if (waiting) Background.soon(this@DoppioApp)
            }
        }
        session.queues.save()
    }
}
