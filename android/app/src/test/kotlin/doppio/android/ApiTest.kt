package doppio.android

import com.sun.net.httpserver.HttpServer
import doppio.android.api.AcceptInvite
import doppio.android.api.Api
import doppio.android.api.ChangePassword
import doppio.android.api.CreatedToken
import doppio.android.api.Credentials
import doppio.android.api.Failure
import doppio.android.api.Invite
import doppio.android.api.Login
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.Setup
import doppio.android.api.StartedSession
import doppio.android.api.User
import doppio.android.api.origin
import doppio.android.text.serverAddress
import java.net.InetSocketAddress
import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class ApiTest {
    @Test fun retainsOnlyTheServerOriginAndTheInviteFromAPastedAddress() {
        val address = serverAddress("https://guest:example@reader.test:8443/path?q=x#/join/abc")!!
        assertEquals("https://reader.test:8443/", address.url.toString())
        assertEquals("abc", address.invite)
    }

    @Test fun sendsTheSameOriginAsABrowserForAnIpv6Server() {
        assertEquals("https://[::1]", "https://[::1]/".toHttpUrl().origin)
        assertEquals("http://[::1]:8080", "http://[::1]:8080/".toHttpUrl().origin)
    }

    @Test fun requestAndCredentialDescriptionsLeaveOutSecrets() {
        val secret = "test-only-value"
        val values = listOf(
            Login("reader", secret),
            StartedSession(User("id", "reader", false), secret),
            AcceptInvite(secret, "reader", secret),
            Setup(secret, "reader", secret),
            ChangePassword(secret, secret),
            Credentials.Token(secret),
            Credentials.Session(secret),
            CreatedToken("id", "device", 1, secret),
            Invite(secret, 1),
            Req("POST", "/session", secret),
        )
        for (value in values) assertFalse(value.javaClass.name, value.toString().contains(secret))
    }

    @Test fun anUnexpectedErrorMessageKeepsTheStatusAndRetryDelay() = runBlocking {
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/api/v1/session") { exchange ->
            val body = """{"error":{"code":"internal","message":{}}}""".toByteArray()
            exchange.responseHeaders.add("Retry-After", "30")
            exchange.sendResponseHeaders(503, body.size.toLong())
            exchange.responseBody.use { it.write(body) }
        }
        server.start()
        try {
            val api = Api("http://127.0.0.1:${server.address.port}/".toHttpUrl(), { Credentials.None })
            val reply = api.tell(Req("DELETE", "/session"))
            assertEquals(Reply.Failed(Failure.Refused(503, "internal", "The server answered 503.", 30_000)), reply)
        } finally {
            server.stop(0)
        }
    }
}
