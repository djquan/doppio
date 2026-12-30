package doppio.android.session

import android.content.Context
import androidx.core.content.edit
import doppio.android.api.Api
import doppio.android.api.Credentials
import doppio.android.api.Location
import doppio.android.api.Subscription
import doppio.android.api.User
import doppio.android.api.WireJson
import doppio.android.store.Images
import doppio.android.store.Library
import doppio.android.store.SeenCount
import doppio.android.store.Texts
import doppio.android.store.sourcesFor
import doppio.android.sync.Engine
import doppio.android.sync.Mutations
import doppio.android.sync.Notice
import doppio.android.sync.Offline
import doppio.android.sync.SyncStatus
import doppio.android.sync.Writes
import java.io.File
import java.io.OutputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.shareIn
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl.Companion.toHttpUrl

@Serializable
data class Account(val server: String, val user: User, val tokenId: String)

/** One signed-in person: their library on this device and everything that works on it. */
class Session(context: Context, signedIn: Account, secret: String, prefs: Prefs) {
    @Volatile var account = signedIn
        private set
    @Volatile var token = secret
        private set

    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    val api = Api(account.server.toHttpUrl(), { Credentials.Token(token) })
    val db = Library.open(context, account.user.id)
    val messages = Messages()
    /** Keep the chosen rows across activity recreation, never across accounts or a process restart. */
    internal var pendingExport: ((OutputStream) -> Unit)? = null
    val drafts = Drafts(context, account.user.id)

    val pictures = picturesFor(context, account.user.id)
    private val folder = folderFor(context, account.user.id)
    val images = Images(File(folder, "images"), api)
    internal val texts = Texts(File(folder, "texts"))
    val offline = Offline(scope, db, api, texts, images) { prefs.reading.value.budget }
    internal val downloadedVersions = offline.downloads().map { it.versions }
        .stateIn(scope, SharingStarted.WhileSubscribed(5_000, replayExpirationMillis = 0), null)
    val queues = Queues(File(folder, "queues"))

    fun saveLists() = scope.launch(Dispatchers.IO) { queues.save() }

    private val writes = Writes(db)
    val engine = Engine(
        scope, db, writes, api,
        prefetch = offline::sync,
    )
    val status: StateFlow<SyncStatus> = engine.status.stateIn(scope, SharingStarted.Eagerly, SyncStatus())
    val mutations = Mutations(db, writes, engine::kick)
    val triage = Triage(db, mutations, messages)

    private val lists = context.getSharedPreferences(listsFor(account.user.id), Context.MODE_PRIVATE)
    private val closed = MutableStateFlow(lists.getStringSet(CLOSED, null).orEmpty())
    /** The folders of feeds that this person closed, on this device. */
    val closedFolders: StateFlow<Set<String>> = closed.asStateFlow()

    fun toggleFolder(name: String) {
        closed.update { if (name in it) it - name else it + name }
        lists.edit { putStringSet(CLOSED, closed.value) }
    }

    // Release the full collection once the highlights list and its export sheet close.
    val highlightsAndArticles = db.highlights().newestFirst().map { all ->
        all to db.sourcesFor(all)
    }.shareIn(scope, SharingStarted.WhileSubscribed(replayExpirationMillis = 0), replay = 1)

    private val documents = Location.entries.associateWith { location ->
        keep(db.documents().at(location).distinctUntilChanged().map(::ArticleIndex))
    }
    val feeds: StateFlow<List<Subscription>?> = keep(db.subscriptions().watch())
    val unseen: StateFlow<List<SeenCount>?> = keep(db.documents().unseen())

    /** The newest first. Null until they were read. */
    internal fun documentsAt(location: Location): StateFlow<ArticleIndex?> = documents.getValue(location)

    /** The last value stays, so a screen that comes back shows it at once. */
    private fun <T : Any> keep(flow: Flow<T>): StateFlow<T?> = flow.stateIn(scope, SharingStarted.WhileSubscribed(5_000), null)

    init {
        scope.launch { tellNotices() }
        scope.launch { for (draft in drafts.all()) drafts.store(draft, triage, messages) }
    }

    private suspend fun tellNotices() {
        val told = mutableSetOf<String>()
        db.meta().like(Library.NOTICE + "%").collect { all ->
            for ((key, stored) in all) if (told.add(key)) {
                val notice = WireJson.decodeFromString<Notice>(stored)
                val action = notice.note?.let { Action.CopyNote(it) {} }
                messages.say(notice.message, action) { scope.launch { db.meta().delete(key) } }
            }
        }
    }

    /** The same person signed in again. */
    fun renew(account: Account, token: String) {
        this.token = token
        this.account = account
        engine.renew()
    }

    suspend fun close() {
        pendingExport = null
        scope.coroutineContext.job.cancelAndJoin()
        db.close()
    }

    companion object {
        private const val CLOSED = "closedFolders"
        private fun listsFor(userId: String) = "lists-$userId"
        private fun folderFor(context: Context, userId: String) = File(context.filesDir, userId)

        /** The small pictures in lists. Android may clear them to make room. */
        fun picturesFor(context: Context, userId: String) = File(context.cacheDir, "pictures/$userId")

        /** Delete a person's library from this device. Their session has to be closed. */
        fun delete(context: Context, userId: String) {
            Library.delete(context, userId)
            Drafts.delete(context, userId)
            context.deleteSharedPreferences(listsFor(userId))
            folderFor(context, userId).deleteRecursively()
            picturesFor(context, userId).deleteRecursively()
        }
    }
}
