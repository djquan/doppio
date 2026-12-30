package doppio.android

import androidx.room3.withWriteTransaction
import androidx.test.platform.app.InstrumentationRegistry
import doppio.android.api.AcceptInvite
import doppio.android.api.Api
import doppio.android.api.Change
import doppio.android.api.CreateToken
import doppio.android.api.CreatedToken
import doppio.android.api.Credentials
import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.Invite
import doppio.android.api.Location
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.SaveDocument
import doppio.android.api.Setup
import doppio.android.api.Subscription
import doppio.android.api.User
import doppio.android.api.WireJson
import doppio.android.session.Account
import doppio.android.session.Prefs
import doppio.android.session.Session
import doppio.android.sync.Op
import doppio.android.sync.readChange
import doppio.android.text.uuidv7
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.junit.rules.ExternalResource

const val PASSWORD = "correct horse battery staple"

@Serializable
data class SavedPage(val url: String, val title: String, val location: Location, val tags: List<String>, val quotes: List<String>)

@Serializable
data class SiteFeed(val url: String, val folder: String? = null)

@Serializable
data class Site(val url: String, val saved: List<SavedPage>, val feeds: List<SiteFeed>)

@Serializable
private data class Started(val url: String, val setupToken: String, val site: Site, val paired: Boolean = false)

enum class Way { OPEN, REFUSE, PORTAL, LOSE, NEWER, UNDELETABLE, HOLD_CONTENT }

/** Articles, highlights and feeds, by id. */
typealias Library = Triple<Map<String, Document>, Map<String, Highlight>, Map<String, Subscription>>

/** A real Doppio of its own for each test. `testserver/main.ts` runs it on the computer. */
class TestServer : ExternalResource() {
    private lateinit var started: Started
    private val sessions = mutableListOf<Session>()

    val url get() = started.url
    val setupToken get() = started.setupToken
    val site get() = started.site
    val paired get() = started.paired
    val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun control(path: String, body: String = ""): String {
        val request = Request.Builder().url("http://127.0.0.1:8099/$path").post(body.toRequestBody()).build()
        return client.newCall(request).execute().use { check(it.isSuccessful) { it.body.string() }; it.body.string() }
    }

    private fun tell(action: String, body: String = "") = control("${url.toHttpUrl().port}/$action", body)

    override fun before() {
        started = WireJson.decodeFromString(control("new"))
    }

    override fun after() {
        runBlocking { sessions.forEach { it.close(); Session.delete(context, it.account.user.id) } }
        tell("close")
    }

    fun way(way: Way) = tell("way", way.name.lowercase())
    /** Give this server an account called dan, with everything on the test site in its library. */
    fun seed() = tell("seed")
    fun readOnDesktop() = tell("desktop")
    fun readScanOnDesktop() = tell("desktop", "scan")
    fun resumeOnDesktop() = tell("resume")
    /** Give dan a PDF, a scan and a book with a note at its end. */
    fun giveFiles() = tell("files")
    /** What dan highlighted in two books on a Kindle. */
    fun giveBooks() = tell("books")
    /** Connect dan to a mailbox with a newsletter in it. */
    fun giveNewsletter() = tell("newsletter")
    /** As when a file cannot be read any more, and nothing of it was kept. */
    fun spoil(title: String) = tell("sql", "UPDATE users SET rev = rev + 1; UPDATE documents SET content_state = 'failed', rev = (SELECT rev FROM users WHERE id = user_id) WHERE title = '$title'")
    fun forgetHighlights(which: String = "TRUE") = tell("sql", "DELETE FROM highlights WHERE $which")
    fun stop() = tell("stop")
    fun run() = tell("run")
    fun backUp() = tell("backup")
    fun restore() = tell("restore")
    fun requests(): List<String> = WireJson.decodeFromString(tell("requests"))

    /** Doppio fails on every change to rows with these ids, as with a broken disk. */
    fun breakRows(table: String, vararg ids: String) =
        tell("sql", "CREATE TRIGGER broken BEFORE UPDATE ON $table WHEN NEW.id IN (${ids.joinToString { "'$it'" }}) BEGIN SELECT RAISE(ABORT, 'broken'); END")

    fun mendRows() = tell("sql", "DROP TRIGGER broken")

    suspend fun libraryOf(token: String): Library {
        val changes = Api(url.toHttpUrl(), { Credentials.Token(token) }).sync(0, 500).data.changes.mapNotNull(::readChange)
        return Triple(
            changes.filterIsInstance<Change.Doc>().associate { it.document.id to it.document },
            changes.filterIsInstance<Change.Mark>().associate { it.highlight.id to it.highlight },
            changes.filterIsInstance<Change.Feed>().associate { it.subscription.id to it.subscription },
        )
    }

    suspend fun admin(): Person = person(Req("POST", "/setup", WireJson.encodeToString(Setup(setupToken, "dan", PASSWORD))))

    suspend fun invite(admin: Person, name: String): Person {
        val code = admin.api.call(Req("POST", "/invites"), Invite.serializer()).data.code
        return person(Req("POST", "/invites/accept", WireJson.encodeToString(AcceptInvite(code, name, PASSWORD))))
    }

    private suspend fun person(request: Req): Person {
        val session = Api(url.toHttpUrl(), { Credentials.None }).startSession(request).data
        return Person(session.user, token(Api(url.toHttpUrl(), { Credentials.Session(session.secret) })))
    }

    private suspend fun token(api: Api) =
        api.call(Req("POST", "/tokens", WireJson.encodeToString(CreateToken("test"))), CreatedToken.serializer()).data

    inner class Person(val user: User, token: CreatedToken) {
        private val secret = token.secret

        /** Another device of the same person, that is always online. */
        val api = Api(url.toHttpUrl(), { Credentials.Token(secret) })

        /** The app on this device, without its screens. */
        suspend fun session(): Session {
            val own = token(api)
            return Session(context, Account(url, user, own.id), own.secret, Prefs(context)).also { sessions += it }
        }

        suspend fun save(path: String, location: Location = Location.INBOX, title: String? = null): Document {
            val id = uuidv7()
            val op = Op.SaveDoc(id, SaveDocument(site.url + path, System.currentTimeMillis(), title, location))
            return (op.send(api).data.row as Change.Doc).document
        }

        /** Everything the server holds for this person. */
        suspend fun library() = libraryOf(secret)
    }

    private companion object {
        val client: OkHttpClient = OkHttpClient.Builder().readTimeout(30, TimeUnit.SECONDS).build()
    }
}

val <T> Reply<T>.data: T
    get() = when (this) {
        is Reply.Ok -> data
        is Reply.Failed -> error(failure.toString())
    }

suspend fun Session.sync() = engine.cycle(force = true).join()

suspend fun Session.library() = Library(
    db.documents().all().associateBy { it.id },
    db.highlights().all().associateBy { it.id },
    db.subscriptions().get(db.subscriptions().ids()).associateBy { it.id },
)

// Limit only this library's SQLite writer. Leave the rest of the device's storage alone.
suspend fun Session.maxPages(limit: Long) = db.withWriteTransaction {
    usePrepared("PRAGMA max_page_count = $limit") {
        check(it.step())
        it.getLong(0)
    }
}

suspend fun Session.queued() = db.outbox().all().map { it.op }

suspend fun eventually(what: String, seconds: Int = 20, met: suspend () -> Boolean) = try {
    withTimeout(seconds * 1000L) { while (!met()) delay(100) }
} catch (e: kotlinx.coroutines.TimeoutCancellationException) {
    throw AssertionError("still not true after $seconds s: $what", e)
}
