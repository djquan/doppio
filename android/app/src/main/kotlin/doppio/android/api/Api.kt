package doppio.android.api

import doppio.android.text.isUuid
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerializationException
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNamingStrategy
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import okhttp3.Call
import okhttp3.Callback
import okhttp3.Headers
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/** Names are snake case on the wire. Absent and null mean the same, and neither is sent. */
@OptIn(ExperimentalSerializationApi::class)
val WireJson = Json {
    namingStrategy = JsonNamingStrategy.SnakeCase
    ignoreUnknownKeys = true
    explicitNulls = false
}

sealed interface Reply<out T> {
    data class Ok<T>(val data: T) : Reply<T>
    data class Failed(val failure: Failure) : Reply<Nothing>
}

sealed interface Failure {
    val message: String
    val retryAfterMs: Long?

    /** Doppio did not answer. A page from a proxy or a hotel is no answer either. */
    data class Unreachable(override val retryAfterMs: Long? = null) : Failure {
        override val message get() = "You are offline, or the server cannot be reached."
    }

    data class Refused(
        val status: Int,
        val code: String,
        override val message: String,
        override val retryAfterMs: Long? = null,
    ) : Failure
}

val Failure.offline get() = this is Failure.Unreachable
val Failure.status get() = (this as? Failure.Refused)?.status

inline fun <T, R> Reply<T>.map(change: (T) -> R): Reply<R> = when (this) {
    is Reply.Ok -> Reply.Ok(change(data))
    is Reply.Failed -> this
}

// The body can hold a password or a private article. Keep it out of generated object descriptions.
class Req(val method: String, val path: String, val body: String? = null, val type: String = JSON)

private const val JSON = "application/json"
const val API_PREFIX = "/api/v1"

/** What a request is sent with: nothing, the cookie of a session being started, or the app's token. */
sealed interface Credentials {
    data object None : Credentials
    class Session(val secret: String) : Credentials
    class Token(val secret: String) : Credentials
}

class StartedSession(val user: User, val secret: String)

class Api(
    val base: HttpUrl,
    private val credentials: () -> Credentials,
    client: OkHttpClient = shared,
) {
    private val quick = client
    /** For requests that make the server visit a site, which it gives up on after 20 seconds. */
    private val visiting = client.newBuilder().readTimeout(60, TimeUnit.SECONDS).build()

    private fun request(req: Req): Request {
        val url = requireNotNull(base.resolve(API_PREFIX + req.path)) { "not a path: ${req.path}" }
        val body = when {
            req.body != null -> req.body.toByteArray().toRequestBody(req.type.toMediaType())
            req.method == "POST" || req.method == "PUT" -> ByteArray(0).toRequestBody()
            else -> null
        }
        return Request.Builder().url(url).method(req.method, body).apply {
            when (val credentials = credentials()) {
                Credentials.None -> {}
                is Credentials.Token -> header("Authorization", "Bearer ${credentials.secret}")
                is Credentials.Session -> {
                    header("Cookie", "$SESSION_COOKIE=${credentials.secret}")
                    header("Origin", base.origin)
                }
            }
        }.build()
    }

    private fun clientFor(req: Req): OkHttpClient {
        val visits = req.method in setOf("PUT", "POST") && (req.path.startsWith("/subscriptions/") || req.path == "/opml")
        return if (visits) visiting else quick
    }

    /** Runs a request, and reads the answer with `read` if Doppio took it. */
    private suspend fun <T> run(req: Req, read: (Int, Headers, String) -> T?): Reply<T> = withContext(Dispatchers.IO) {
        try {
            clientFor(req).newCall(request(req)).await().use { response ->
                val text = response.body.string()
                if (response.isSuccessful) {
                    val data = try {
                        read(response.code, response.headers, text)
                    } catch (_: SerializationException) {
                        null
                    }
                    if (data == null) Reply.Failed(Failure.Unreachable()) else Reply.Ok(data)
                } else {
                    Reply.Failed(failureIn(response, text))
                }
            }
        } catch (_: IOException) {
            Reply.Failed(Failure.Unreachable())
        }
    }

    suspend fun <T : Any> get(path: String, type: DeserializationStrategy<T>): Reply<T> = call(Req("GET", path), type)

    suspend fun <T : Any> call(req: Req, type: DeserializationStrategy<T>): Reply<T> =
        run(req) { status, _, text -> if (status == 204) null else WireJson.decodeFromString(type, text) }

    /** A row in answer to a write, by its id. The row is null if it holds something that this version does not know. */
    suspend fun <T : Any> row(req: Req, type: DeserializationStrategy<T>): Reply<Pair<String, T?>> = run(req) { _, _, text ->
        val answer = WireJson.parseToJsonElement(text) as? JsonObject
        val id = (answer?.get("id") as? JsonPrimitive)?.takeIf { it.isString }?.content
        id?.to(
            try {
                WireJson.decodeFromJsonElement(type, answer)
            } catch (_: SerializationException) {
                null
            },
        )
    }

    suspend fun tell(req: Req): Reply<Unit> = run(req) { status, _, _ -> Unit.takeIf { status == 204 } }

    suspend fun text(path: String): Reply<String> = run(Req("GET", path)) { _, headers, text ->
        text.takeIf { headers["content-type"]?.startsWith("text/x-opml") == true }
    }

    /** Signs in, joins or sets up. The secret of the session is in the cookie that comes back. */
    suspend fun startSession(req: Req): Reply<StartedSession> = run(req) { _, headers, text ->
        val secret = headers.values("set-cookie").firstNotNullOfOrNull {
            it.substringBefore(';').split('=', limit = 2).takeIf { (name) -> name.trim() == SESSION_COOKIE }?.getOrNull(1)
        }
        val user = WireJson.decodeFromString(User.serializer(), text)
        if (secret.isNullOrBlank() || !user.id.isUuid()) null else StartedSession(user, secret)
    }

    /** The bytes of an image, or why there are none. */
    suspend fun image(path: String): Reply<ByteArray> = withContext(Dispatchers.IO) {
        try {
            quick.newCall(request(Req("GET", path.removePrefix(API_PREFIX)))).await().use { response ->
                when {
                    !response.isSuccessful -> Reply.Failed(failureIn(response, response.body.string()))
                    response.header("content-type")?.startsWith("image/") != true -> Reply.Failed(Failure.Unreachable())
                    else -> Reply.Ok(response.body.bytes())
                }
            }
        } catch (_: IOException) {
            Reply.Failed(Failure.Unreachable())
        }
    }

    suspend fun document(id: String) = get("/documents/$id", Document.serializer())
    suspend fun content(id: String): Reply<DocumentContent> {
        if (!id.isUuid()) return Reply.Failed(Failure.Unreachable())
        return run(Req("GET", "/documents/$id/content")) { _, _, text ->
            WireJson.decodeFromString(DocumentContent.serializer(), text).takeIf { it.documentId == id }
        }
    }
    suspend fun pages(id: String): Reply<DocumentPages> {
        if (!id.isUuid()) return Reply.Failed(Failure.Unreachable())
        return run(Req("GET", "/documents/$id/pages")) { _, _, text ->
            WireJson.decodeFromString(DocumentPages.serializer(), text).takeIf { result ->
                result.documentId == id && result.pages.isNotEmpty() &&
                    result.pages.all { it.imageUrl.startsWith("$API_PREFIX/images/") }
            }
        }
    }

    suspend fun refetch(id: String) = call(Req("POST", "/documents/$id/refetch"), Document.serializer())
    suspend fun subscriptions() = get("/subscriptions", ListSerializer(Subscription.serializer()))
    suspend fun sync(cursor: Long, limit: Int) = get("/sync?cursor=$cursor&limit=$limit", SyncPage.serializer())

    companion object {
        const val SESSION_COOKIE = "doppio_session"

        val shared: OkHttpClient by lazy {
            OkHttpClient.Builder()
                .connectTimeout(15, TimeUnit.SECONDS)
                .readTimeout(15, TimeUnit.SECONDS)
                .writeTimeout(15, TimeUnit.SECONDS)
                .followRedirects(false)
                .build()
        }

        /** Only Doppio's own error, which has a code, can refuse a change or say a row is gone. */
        private fun failureIn(response: Response, text: String): Failure {
            val after = response.header("retry-after")?.toLongOrNull()?.takeIf { it > 0 }?.times(1000)
            val error = try {
                WireJson.parseToJsonElement(text).jsonObject["error"]?.jsonObject
            } catch (_: SerializationException) {
                null
            } catch (_: IllegalArgumentException) {
                null
            }
            val code = (error?.get("code") as? JsonPrimitive)?.takeIf { it.isString }?.content
                ?: return Failure.Unreachable(after)
            val message = (error["message"] as? JsonPrimitive)?.takeIf { it.isString }?.content
                ?: "The server answered ${response.code}."
            return Failure.Refused(response.code, code, message, after)
        }
    }
}

/** Only the scheme, host and port belong in a saved server address. */
val HttpUrl.serverRoot: HttpUrl
    get() = HttpUrl.Builder().scheme(scheme).host(host).port(port).build()

val HttpUrl.origin: String
    get() = serverRoot.toString().removeSuffix("/")

private suspend fun Call.await(): Response = suspendCancellableCoroutine { wait ->
    wait.invokeOnCancellation { cancel() }
    enqueue(object : Callback {
        override fun onResponse(call: Call, response: Response) =
            wait.resume(response) { _, unused, _ -> unused.close() }

        override fun onFailure(call: Call, e: IOException) = wait.resumeWithException(e)
    })
}
