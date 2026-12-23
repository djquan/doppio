package doppio.android.session

import android.content.Context
import doppio.android.api.Api
import doppio.android.api.Credentials
import doppio.android.api.User
import doppio.android.store.Images
import doppio.android.store.Library
import doppio.android.store.Texts
import doppio.android.sync.Engine
import doppio.android.sync.Mutations
import doppio.android.sync.Offline
import doppio.android.sync.SyncStatus
import doppio.android.sync.Writes
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl.Companion.toHttpUrl

@Serializable
data class Account(val server: String, val user: User, val tokenId: String)

/** One signed-in person: their library on this device and everything that works on it. */
class Session(context: Context, val account: Account, @Volatile var token: String, prefs: Prefs) {
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    val api = Api(account.server.toHttpUrl(), { Credentials.Token(token) })
    val db = Library.open(context, account.user.id)
    val messages = Messages()
    val drafts = Drafts(context, account.user.id)

    private val folder = folderFor(context, account.user.id)
    val images = Images(File(folder, "images"), api)
    val offline = Offline(scope, db, api, Texts(File(folder, "texts")), images) { prefs.reading.value.budget }
    val queues = Queues(File(folder, "queues"))

    private val writes = Writes(db)
    val engine = Engine(
        scope, db, writes, api,
        notice = { message, note -> if (note == null) messages.say(message) else messages.offerNote(message, note) },
        afterSync = offline::sync,
    )
    val status: StateFlow<SyncStatus> = engine.status.stateIn(scope, SharingStarted.Eagerly, SyncStatus())
    val mutations = Mutations(db, writes, engine::kick)
    val triage = Triage(db, mutations, messages)

    init {
        scope.launch { for (draft in drafts.all()) drafts.store(draft, triage, messages) }
    }

    suspend fun close() {
        scope.coroutineContext.job.cancelAndJoin()
        db.close()
    }

    companion object {
        private fun folderFor(context: Context, userId: String) = File(context.filesDir, userId)

        /** Delete a person's library from this device. Their session has to be closed. */
        fun delete(context: Context, userId: String) {
            Library.delete(context, userId)
            Drafts.delete(context, userId)
            folderFor(context, userId).deleteRecursively()
        }
    }
}
