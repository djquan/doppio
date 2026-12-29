package doppio.android.session

import android.content.Context
import android.os.Build
import androidx.core.content.edit
import doppio.android.api.Api
import doppio.android.api.CreateToken
import doppio.android.api.CreatedToken
import doppio.android.api.Credentials
import doppio.android.api.Failure
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.Status
import doppio.android.api.WireJson
import doppio.android.api.serverRoot
import doppio.android.api.status
import doppio.android.store.Library
import doppio.android.text.isUuid
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** A token of someone who signed out here before the server heard of it. The secret is in the vault. */
@Serializable
private data class Leaving(val server: String, val tokenId: String)

/** Who is signed in on this device. */
class Accounts(private val context: Context, private val prefs: Prefs) {
    private val stored = context.getSharedPreferences("accounts", Context.MODE_PRIVATE)
    private val vault = Vault(context)
    private val turn = Mutex()
    /** Signing in goes on when the form that asked for it is gone. */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    init {
        finishDeleting()
        cleanStoredAddresses()
        // A sign in that was cut off leaves a secret that nothing names.
        vault.keepOnly((leaving().map { it.tokenId } + listOfNotNull(stored.read<Account>(ACCOUNT)?.tokenId)).toSet())
    }

    private val current = MutableStateFlow(open(stored.read<Account>(ACCOUNT)))
    val session: StateFlow<Session?> = current.asStateFlow()

    /** The server that was used last. */
    val server: String? get() = stored.getString(SERVER, null)

    /** Without its token a library still opens, and the first request asks for a new sign in. */
    private fun open(account: Account?): Session? {
        if (account == null || !account.user.id.isUuid()) return null
        return Session(context, account, vault.get(account.tokenId).orEmpty(), prefs)
    }

    /**
     * Start a session with this request and trade it for a token of this device, which does not run
     * out and can be revoked by its name. The password is not kept.
     */
    suspend fun signIn(server: HttpUrl, request: Req): Reply<Unit> = scope.async { turn.withLock { start(server.serverRoot, request) } }.await()

    private suspend fun start(server: HttpUrl, request: Req): Reply<Unit> {
        val session = when (val started = Api(server, { Credentials.None }).startSession(request)) {
            is Reply.Failed -> return started
            is Reply.Ok -> started.data
        }
        val user = session.user
        val api = Api(server, { Credentials.Session(session.secret) })
        val before = current.value
        if (before != null && (before.account.user.id != user.id || before.account.server != server.toString())) {
            api.tell(Req("DELETE", "/session"))
            val name = before.account.user.username
            return refused("The library on this device belongs to $name. Sign in as $name, or sign out first.")
        }
        val name = "Doppio for Android on ${Build.MODEL}".take(80)
        val made = api.call(Req("POST", "/tokens", WireJson.encodeToString(CreateToken(name))), CreatedToken.serializer())
        api.tell(Req("DELETE", "/session"))
        val token = when (made) {
            is Reply.Failed -> return made
            is Reply.Ok -> made.data
        }
        val account = Account(server.toString(), user, token.id)
        // The account names its token, so whichever of the two is stored, they never mix with those of before.
        val was = listOf(ACCOUNT, SERVER, LEAVING).associateWith { stored.getString(it, null) }
        val replaced = before?.let { Leaving(it.account.server, it.account.tokenId) }
        val kept = vault.put(token.id, token.secret) && stored.commitChanges {
            putString(ACCOUNT, StoredJson.encodeToString(account))
            putString(SERVER, account.server)
            putString(LEAVING, StoredJson.encodeToString(leaving() + listOfNotNull(replaced)))
        }
        if (!kept) {
            // What could not be written stays in memory, and the next write would store it after all.
            stored.edit(commit = true) { was.forEach { (name, value) -> putString(name, value) } }
            Api(server, { Credentials.Token(token.secret) }).tell(Req("DELETE", "/tokens/${token.id}"))
            vault.remove(token.id)
            return refused("There is no room left on this device. Free up some space and try again.")
        }
        if (before == null) {
            current.value = Session(context, account, token.secret, prefs)
        } else {
            before.renew(account, token.secret)
            revoke()
        }
        return Reply.Ok(Unit)
    }

    private fun refused(why: String) = Reply.Failed(Failure.Refused(0, "here", why))

    /** How many changes would be lost by signing out now. */
    suspend fun unsent(): Int = session.value?.run {
        db.outbox().count().first() + db.meta().countLike(Library.RECOVERED + "%") + drafts.all().size
    } ?: 0

    /** Delete this person's library here, and end the token now or as soon as the server answers. Returns whether it knows. */
    suspend fun signOut(): Boolean = turn.withLock {
        val session = current.value ?: return true
        val account = session.account
        stored.edit(commit = true) {
            remove(ACCOUNT)
            putString(DELETING, account.user.id)
            putString(LEAVING, StoredJson.encodeToString(leaving() + Leaving(account.server, account.tokenId)))
        }
        current.value = null
        session.close()
        withContext(Dispatchers.IO) { finishDeleting() }
        revoke()
    }

    /** Also at the next start, if the app was ended in the middle of signing out. */
    private fun finishDeleting() {
        val user = stored.getString(DELETING, null) ?: return
        if (user.isUuid()) Session.delete(context, user)
        stored.edit(commit = true) { remove(DELETING) }
    }

    /** Older versions kept a login pasted as part of a server URL, including on a pending sign out. */
    private fun cleanStoredAddresses() {
        fun clean(url: String) = url.toHttpUrlOrNull()?.serverRoot?.toString() ?: url
        val last = server
        val account = stored.read<Account>(ACCOUNT)
        val pending = leaving()
        if ('@' !in last.orEmpty() && '@' !in account?.server.orEmpty() && pending.none { '@' in it.server }) return
        stored.edit(commit = true) {
            if (last != null) putString(SERVER, clean(last))
            if (account != null) putString(ACCOUNT, StoredJson.encodeToString(account.copy(server = clean(account.server))))
            putString(LEAVING, StoredJson.encodeToString(pending.map { it.copy(server = clean(it.server)) }))
        }
    }

    private fun leaving(): List<Leaving> = stored.read(LEAVING) ?: emptyList()

    /** Tell the servers about sign outs they have not heard of. Returns whether they all know now. */
    suspend fun finishSigningOut(): Boolean = turn.withLock { revoke() }

    private suspend fun revoke(): Boolean {
        for (token in leaving()) {
            val secret = vault.get(token.tokenId)
            if (secret == null && vault.has(token.tokenId)) continue
            if (secret != null) {
                val reply = Api(token.server.toHttpUrl(), { Credentials.Token(secret) }).tell(Req("DELETE", "/tokens/${token.tokenId}"))
                val gone = reply is Reply.Ok || (reply as Reply.Failed).failure.status in setOf(401, 404)
                if (!gone) continue
            }
            vault.remove(token.tokenId)
            stored.write(LEAVING, leaving() - token)
        }
        return leaving().isEmpty()
    }

    companion object {
        private const val ACCOUNT = "account"
        private const val SERVER = "server"
        private const val LEAVING = "leaving"
        private const val DELETING = "deleting"

        suspend fun status(server: HttpUrl): Reply<Status> = Api(server, { Credentials.None }).get("/status", Status.serializer())
    }
}
