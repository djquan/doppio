package doppio.android.session

import android.content.Context
import android.os.Build
import androidx.core.content.edit
import doppio.android.api.Api
import doppio.android.api.CreateToken
import doppio.android.api.CreatedToken
import doppio.android.api.Credentials
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.Status
import doppio.android.api.WireJson
import doppio.android.api.status
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl

/** A token of someone who signed out here before the server heard of it. The secret is in the vault. */
@Serializable
private data class Leaving(val server: String, val tokenId: String)

/** Who is signed in on this device. */
class Accounts(private val context: Context, private val prefs: Prefs) {
    private val stored = context.getSharedPreferences("accounts", Context.MODE_PRIVATE)
    private val vault = Vault(context)
    private val turn = Mutex()

    private val current = MutableStateFlow(open(stored.read<Account>(ACCOUNT)))
    val session: StateFlow<Session?> = current.asStateFlow()

    /** The server that was used last. */
    val server: String? get() = stored.getString(SERVER, null)

    /** Without its token a library still opens, and the first request asks for a new sign in. */
    private fun open(account: Account?): Session? = account?.let { Session(context, it, vault.get(TOKEN).orEmpty(), prefs) }

    /**
     * Start a session with this request and trade it for a token of this device, which does not run
     * out and can be revoked by its name. The password is not kept.
     */
    suspend fun signIn(server: HttpUrl, request: Req): Reply<Unit> = turn.withLock {
        val (user, secret) = when (val started = Api(server, { Credentials.None }).startSession(request)) {
            is Reply.Failed -> return started
            is Reply.Ok -> started.data
        }
        val api = Api(server, { Credentials.Session(secret) })
        val name = "Doppio for Android on ${Build.MODEL}".take(80)
        val made = api.call(Req("POST", "/tokens", WireJson.encodeToString(CreateToken(name))), CreatedToken.serializer())
        api.tell(Req("DELETE", "/session"))
        val token = when (made) {
            is Reply.Failed -> return made
            is Reply.Ok -> made.data
        }
        val account = Account(server.toString(), user, token.id)
        vault.put(TOKEN, token.secret)
        stored.edit(commit = true) {
            putString(ACCOUNT, StoredJson.encodeToString(account))
            putString(SERVER, account.server)
        }
        val before = current.value
        if (before?.account?.user?.id == user.id && before.account.server == account.server) {
            before.token = token.secret
            before.engine.cycle(force = true)
        } else {
            before?.close()
            current.value = Session(context, account, token.secret, prefs)
        }
        Reply.Ok(Unit)
    }

    /** How many changes would be lost by signing out now. */
    suspend fun unsent(): Int = session.value?.run { db.outbox().count().first() + drafts.all().size } ?: 0

    /** Delete this person's library here, and end the token now or as soon as the server answers. Returns whether it knows. */
    suspend fun signOut(): Boolean = turn.withLock {
        val session = current.value ?: return true
        val account = stored.read<Account>(ACCOUNT) ?: session.account
        val secret = session.token
        vault.put(account.tokenId, secret)
        vault.remove(TOKEN)
        stored.edit(commit = true) {
            remove(ACCOUNT)
            putString(LEAVING, StoredJson.encodeToString(leaving() + Leaving(account.server, account.tokenId)))
        }
        current.value = null
        session.close()
        Session.delete(context, account.user.id)
        revoke()
    }

    private fun leaving(): List<Leaving> = stored.read(LEAVING) ?: emptyList()

    /** Tell the servers about sign outs they have not heard of. Returns whether they all know now. */
    suspend fun finishSigningOut(): Boolean = turn.withLock { revoke() }

    private suspend fun revoke(): Boolean {
        for (token in leaving()) {
            val secret = vault.get(token.tokenId)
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
        private const val TOKEN = "token"

        suspend fun status(server: HttpUrl): Reply<Status> = Api(server, { Credentials.None }).get("/status", Status.serializer())
    }
}
