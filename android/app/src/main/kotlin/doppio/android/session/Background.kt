package doppio.android.session

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import doppio.android.DoppioApp
import doppio.android.sync.Phase
import java.util.concurrent.TimeUnit

/** Syncs while the app is not on screen, and finishes signing out. */
class Background(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val accounts = (applicationContext as DoppioApp).accounts
        val leftBehind = !accounts.finishSigningOut()
        val session = accounts.session.value
        session?.engine?.cycle(force = true)?.join()
        val unfinished = session?.engine?.phase in setOf(Phase.OFFLINE, Phase.RETRYING)
        return if (leftBehind || unfinished) Result.retry() else Result.success()
    }

    companion object {
        private val online = Constraints(requiredNetworkType = NetworkType.CONNECTED)

        /** Keep the library fresh, about as often as the server looks for new articles. */
        fun schedule(context: Context) {
            val work = PeriodicWorkRequestBuilder<Background>(1, TimeUnit.HOURS).setConstraints(online).build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork("sync", ExistingPeriodicWorkPolicy.KEEP, work)
        }

        /** Send what is waiting as soon as there is a network, even if the app is closed. */
        fun soon(context: Context) {
            val work = OneTimeWorkRequestBuilder<Background>()
                .setConstraints(online)
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork("send", ExistingWorkPolicy.REPLACE, work)
        }
    }
}
