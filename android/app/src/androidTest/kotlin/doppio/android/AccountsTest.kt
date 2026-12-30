package doppio.android

import android.content.Context
import androidx.room3.withWriteTransaction
import doppio.android.api.ApiToken
import doppio.android.api.Login
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.Setup
import doppio.android.api.WireJson
import doppio.android.api.status
import doppio.android.session.Accounts
import doppio.android.session.Draft
import doppio.android.session.Prefs
import doppio.android.session.SignOutResult
import doppio.android.session.StoredJson
import doppio.android.sync.Phase
import java.io.File
import java.security.KeyStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.builtins.ListSerializer
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

internal suspend fun Accounts.unsent(): Int = session.value?.let { signOutWarning(it)?.count } ?: 0

/** Test cleanup can discard everything still held by its own disposable account. */
internal suspend fun Accounts.signOut(): Boolean {
    val current = session.value ?: return true
    val warning = checkNotNull(signOutWarning(current))
    return signOut(warning) == SignOutResult.COMPLETE
}

class AccountsTest {
    @get:Rule val server = TestServer()
    private val app get() = server.context.applicationContext as DoppioApp
    private val accounts get() = app.accounts

    @After fun leave() = runBlocking<Unit> { accounts.signOut() }

    private suspend fun signIn(name: String = "dan", password: String = PASSWORD) =
        accounts.signIn(server.url.toHttpUrl(), Req("POST", "/session", WireJson.encodeToString(Login(name, password))))

    private suspend fun tokens(person: TestServer.Person) = person.api.get("/tokens", ListSerializer(ApiToken.serializer())).data

    private fun everythingStored(): String = File(app.dataDir, "shared_prefs").listFiles()!!.joinToString { it.readText() }

    @Test fun setsUpANewServer() = runBlocking {
        assertTrue(Accounts.status(server.url.toHttpUrl()).data.setupRequired)
        val setup = Req("POST", "/setup", WireJson.encodeToString(Setup(server.setupToken, "dan", PASSWORD)))
        accounts.signIn(server.url.toHttpUrl(), setup).data
        assertFalse(Accounts.status(server.url.toHttpUrl()).data.setupRequired)
        assertTrue(accounts.session.value!!.account.user.isAdmin)
    }

    @Test fun keepsOnlyATokenOfItsOwnAndKeepsThatSealed() = runBlocking {
        val me = server.admin()
        assertEquals(401, (signIn(password = "not the password") as Reply.Failed).failure.status)
        assertNull(accounts.session.value)
        signIn().data
        val session = accounts.session.value!!
        assertTrue(tokens(me).any { it.id == session.account.tokenId && it.name.startsWith("Doppio for Android") })
        assertFalse(everythingStored().contains(session.token))
        assertFalse(everythingStored().contains(PASSWORD))
        val again = Accounts(app, app.prefs)
        assertEquals("a restart opens the same library", session.token, again.session.value!!.token)
        again.session.value!!.close()
    }

    @Test fun dropsCredentialsFromNewAndPreviouslySavedServerAddresses() = runBlocking {
        server.admin()
        val root = server.url.toHttpUrl()
        val pasted = root.newBuilder().username("reader").password("example-only").build()
        val login = Req("POST", "/session", WireJson.encodeToString(Login("dan", PASSWORD)))
        accounts.signIn(pasted, login).data
        val account = accounts.session.value!!.account
        assertEquals(root.toString(), account.server)
        assertFalse(everythingStored().contains("example-only"))

        // Reopen the three preferences a previous installation could have saved.
        app.getSharedPreferences("accounts", 0).edit()
            .putString("server", pasted.toString())
            .putString("account", StoredJson.encodeToString(account.copy(server = pasted.toString())))
            .putString("leaving", """[{"server":"$pasted","tokenId":"old"}]""")
            .commit()
        val reopened = Accounts(app, app.prefs)
        val session = reopened.session.value!!
        try {
            assertEquals(root.toString(), reopened.server)
            assertEquals(account, session.account)
            assertFalse(everythingStored().contains("example-only"))
            session.sync()
            assertEquals(Phase.IDLE, session.engine.phase)
        } finally {
            session.close()
        }
    }

    @Test fun aDiscardConfirmationCannotSignOutAnotherPerson() = runBlocking {
        val dan = server.admin()
        server.invite(dan, "sam")
        signIn("dan").data
        val before = accounts.session.value!!
        val agreed = checkNotNull(accounts.signOutWarning(before))
        assertTrue(accounts.signOut())
        signIn("sam").data
        val sam = accounts.session.value!!
        assertNull(accounts.signOutWarning(before))
        assertEquals(SignOutResult.CHANGED, accounts.signOut(agreed))
        assertEquals(sam, accounts.session.value)
        assertEquals("sam", sam.account.user.username)
    }

    @Test fun signOutWaitsForTheLastWriterAndPreservesItsUnconfirmedEdit() = runBlocking {
        val article = server.admin().save("/long").id
        signIn().data
        val session = accounts.session.value!!
        session.sync()
        val agreed = checkNotNull(accounts.signOutWarning(session))
        server.way(Way.REFUSE)
        val ready = CompletableDeferred<Unit>()
        val commit = CompletableDeferred<Unit>()
        try {
            val writer = async {
                session.db.withWriteTransaction {
                    session.mutations.setProgress(article, 0.42)
                    ready.complete(Unit)
                    commit.await()
                }
            }
            ready.await()
            val leaving = async { accounts.signOut(agreed) }
            // WAL readers can still see an empty queue until this transaction commits.
            withTimeoutOrNull(1_000) { accounts.session.first { it == null } }
            commit.complete(Unit)
            writer.await()
            assertEquals(SignOutResult.CHANGED, leaving.await())
            assertEquals(session, accounts.session.value)
            assertEquals(1, accounts.unsent())
            assertEquals(0.42, session.db.documents().get(article)!!.progress, 0.00001)
        } finally {
            commit.complete(Unit)
            server.way(Way.OPEN)
        }
    }

    @Test fun anEditorFromASignedOutSessionCannotRecreateADraft() = runBlocking {
        val article = server.admin().save("/long").id
        signIn().data
        val drafts = accounts.session.value!!.drafts
        assertTrue(accounts.signOut())
        drafts.hold(Draft(article, "", "Left over from a closed editor"))
        assertNull(drafts.of(article))
        signIn().data
        assertNull(accounts.session.value!!.drafts.of(article))
        assertEquals(0, accounts.unsent())
    }

    @Test fun editsToADraftAndAQueuedRequestNeedFreshConfirmationEvenWhenTheirCountStaysTheSame() = runBlocking {
        val article = server.admin().save("/long").id
        signIn().data
        val session = accounts.session.value!!
        session.sync()
        server.way(Way.REFUSE)
        try {
            session.mutations.setProgress(article, 0.4)
            val first = checkNotNull(accounts.signOutWarning(session))
            session.mutations.setProgress(article, 0.6)
            assertEquals(1, accounts.unsent())
            assertEquals(SignOutResult.CHANGED, accounts.signOut(first))
            val draft = Draft(article, "", "before")
            session.drafts.hold(draft)
            val second = checkNotNull(accounts.signOutWarning(session))
            val latest = draft.copy(to = "after")
            session.drafts.hold(latest)
            assertEquals(2, accounts.unsent())
            assertEquals(SignOutResult.CHANGED, accounts.signOut(second))
            assertEquals(latest, session.drafts.of(draft.highlight))
            assertEquals(0.6, session.db.documents().get(article)!!.progress, 0.00001)
        } finally {
            server.way(Way.OPEN)
        }
    }

    @Test fun signsOutEverywhere() = runBlocking {
        val me = server.admin()
        signIn().data
        val id = accounts.session.value!!.account.tokenId
        assertTrue(accounts.signOut())
        assertNull(accounts.session.value)
        assertFalse(tokens(me).any { it.id == id })
        assertFalse("nothing of the library is left", app.getDatabasePath("doppio-${me.user.id}.db").exists())
        assertFalse(File(app.filesDir, me.user.id).exists())
    }

    @Test fun signsOutWithoutAConnectionAndTellsTheServerLater() = runBlocking {
        val me = server.admin()
        signIn().data
        val session = accounts.session.value!!
        server.way(Way.REFUSE)
        assertFalse(accounts.signOut())
        assertNull(accounts.session.value)
        assertFalse(everythingStored().contains(session.token))
        server.way(Way.OPEN)
        assertTrue(tokens(me).any { it.id == session.account.tokenId })
        assertTrue(accounts.finishSigningOut())
        assertFalse(tokens(me).any { it.id == session.account.tokenId })
    }

    @Test fun signsInAgainWithTheLibraryAndTheWaitingChangesInPlace() = runBlocking {
        val me = server.admin()
        val article = me.save("/long").id
        signIn().data
        val session = accounts.session.value!!
        session.sync()
        me.api.tell(Req("DELETE", "/tokens/${session.account.tokenId}")).data
        session.mutations.setProgress(article, 0.5)
        session.sync()
        assertEquals(Phase.SIGNED_OUT, session.engine.phase)
        assertEquals(1, accounts.unsent())
        signIn().data
        assertEquals("the same session goes on", session, accounts.session.value)
        eventually("sent") { me.api.document(article).data.progress == 0.5 }
        accounts.signOut()
        assertFalse("the token of the second sign in is gone too", tokens(me).any { it.name.startsWith("Doppio for Android") })
    }

    @Test fun signsInAgainAfterAndroidLostTheKey() = runBlocking {
        val me = server.admin()
        signIn().data
        val before = accounts.session.value!!.account.tokenId
        KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry("doppio")
        val again = Accounts(app, Prefs(app)).session.value!!
        assertEquals("", again.token)
        again.close()
        signIn().data
        val session = accounts.session.value!!
        assertNotEquals(before, session.account.tokenId)
        session.sync()
        assertEquals(Phase.IDLE, session.engine.phase)
        assertEquals(session.token, Accounts(app, Prefs(app)).session.value!!.also { it.close() }.token)
        assertTrue(tokens(me).any { it.id == session.account.tokenId })
    }

    @Test fun unreadableTokenStorageStillOpensTheLibraryAndAllowsSignIn() = runBlocking {
        val article = server.admin().save("/long")
        signIn().data
        val session = accounts.session.value!!
        session.engine.cycleFully()
        val vault = app.getSharedPreferences("vault", Context.MODE_PRIVATE)
        for (damaged in listOf("not valid base64!", "AQI=")) {
            assertTrue(vault.edit().putString(session.account.tokenId, damaged).commit())
            val reopened = Accounts(app, Prefs(app)).session.value!!
            try {
                assertEquals("", reopened.token)
                assertFalse(vault.contains(session.account.tokenId))
                assertEquals(article.id, reopened.db.documents().get(article.id)?.id)
            } finally {
                reopened.close()
            }
        }
        signIn().data
        accounts.session.value!!.sync()
        assertEquals(Phase.IDLE, accounts.session.value!!.engine.phase)
    }

    @Test fun aSecondSignInReplacesTheTokenOfTheFirst() = runBlocking {
        val me = server.admin()
        signIn().data
        val before = accounts.session.value!!.account.tokenId
        signIn().data
        assertEquals(listOf(accounts.session.value!!.account.tokenId), tokens(me).filter { it.name.startsWith("Doppio for Android") }.map { it.id })
        eventually("the first is forgotten here") { before !in everythingStored() }
    }

    @Test fun aSignOutThatWasCutOffIsFinishedAtTheNextStart() = runBlocking {
        server.admin().save("/long")
        signIn().data
        val session = accounts.session.value!!
        session.sync()
        val user = session.account.user.id
        val library = app.getDatabasePath("doppio-$user.db")
        assertTrue(library.exists())
        accounts.signOut()
        library.writeText("left behind")
        app.getSharedPreferences("accounts", 0).edit().putString("deleting", user).commit()
        assertNull(Accounts(app, Prefs(app)).session.value)
        assertFalse(library.exists())
    }

    @Test fun keepsPeopleApart() = runBlocking {
        val dan = server.admin()
        server.invite(dan, "sam")
        dan.save("/long")
        signIn("dan").data
        accounts.session.value!!.sync()
        assertEquals(1, accounts.session.value!!.library().first.size)
        val refused = signIn("sam") as Reply.Failed
        assertTrue(refused.failure.message, "belongs to dan" in refused.failure.message)
        assertEquals("dan", accounts.session.value!!.account.user.username)
        accounts.signOut()
        signIn("sam").data
        val sam = accounts.session.value!!
        sam.sync()
        assertEquals("sam", sam.account.user.username)
        assertEquals(0, sam.library().first.size)
    }
}
