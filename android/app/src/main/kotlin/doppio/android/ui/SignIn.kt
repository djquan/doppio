package doppio.android.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.security.NetworkSecurityPolicy
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.TextObfuscationMode
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import doppio.android.api.AcceptInvite
import doppio.android.api.Failure
import doppio.android.api.Ink
import doppio.android.api.Login
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.Setup
import doppio.android.api.WireJson
import doppio.android.api.status
import doppio.android.session.Accounts
import doppio.android.text.LOCKOUT_MINUTES
import doppio.android.text.PASSWORD_MAX
import doppio.android.text.PASSWORD_MIN
import doppio.android.text.newPasswordProblem
import doppio.android.text.ServerAddress
import doppio.android.text.serverAddress
import kotlinx.coroutines.launch
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl

enum class SignInAs(val title: String, val action: String, val lead: String?) {
    LOGIN("Sign in", "Sign in", null),
    SETUP(
        "Set up Doppio", "Create the first account",
        "This account will be the admin. The setup token is printed in the server log when it first starts.",
    ),
    JOIN("Join your household", "Create account", "Someone invited you. Choose a username and a password."),
}

private fun say(failure: Failure, form: SignInAs) = when {
    failure is Failure.Unreachable -> "Cannot reach the server. Check your connection and try again."
    failure.status == 429 -> "Too many attempts. Wait $LOCKOUT_MINUTES minutes and try again."
    form == SignInAs.LOGIN && failure.status == 401 -> "That username and password do not match."
    else -> (failure as Failure.Refused).message
}

@Composable
fun SignInScreen(accounts: Accounts) {
    var server by rememberSaveable { mutableStateOf<String?>(null) }
    var form by rememberSaveable { mutableStateOf(SignInAs.LOGIN) }
    var invite by rememberSaveable { mutableStateOf("") }
    Surface(Modifier.fillMaxSize()) {
        Box(Modifier.safeDrawingPadding().imePadding().verticalScroll(rememberScrollState()), Alignment.Center) {
            val here = server
            if (here == null) {
                ServerForm(accounts.server.orEmpty()) { address, setup ->
                    server = address.url.toString()
                    invite = address.invite.orEmpty()
                    form = if (setup) SignInAs.SETUP else if (address.invite != null) SignInAs.JOIN else SignInAs.LOGIN
                }
            } else {
                BackHandler { server = null }
                Form(Modifier.padding(24.dp)) {
                    Brand(44.dp)
                    AccountForm(accounts, here.toHttpUrl(), form, invite)
                    when (form) {
                        SignInAs.LOGIN -> TextButton({ form = SignInAs.JOIN }) { Text("Have an invite code? Join with it") }
                        SignInAs.JOIN -> TextButton({ form = SignInAs.LOGIN }) { Text("Already have an account? Sign in") }
                        SignInAs.SETUP -> {}
                    }
                    TextButton({ server = null }) { Text("Use another server") }
                }
            }
        }
    }
}

@Composable
private fun ServerForm(known: String, onFound: (ServerAddress, setup: Boolean) -> Unit) {
    var typed by rememberSaveable { mutableStateOf(known) }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    fun look(ask: (() -> Unit)? = null) {
        val address = serverAddress(typed)
        problem = when {
            address == null -> "Enter the address of your Doppio server, such as doppio.example.com."
            !address.url.isHttps && !NetworkSecurityPolicy.getInstance().isCleartextTrafficPermitted(address.url.host) ->
                "Doppio needs an address that starts with https://, so nobody can read along."
            else -> null
        }
        if (address == null || problem != null || busy) return
        busy = true
        scope.launch {
            val status = Accounts.status(address.url)
            busy = false
            when (status) {
                is Reply.Ok -> onFound(address, status.data.setupRequired)
                is Reply.Failed -> if (status.failure is Failure.Unreachable && ask != null) ask() else problem = when (status.failure) {
                    is Failure.Unreachable -> "No Doppio server answered at ${address.url.host}. Check the address and your connection. If it is on your home network or a VPN, connect to that first."
                    is Failure.Refused -> "There is no Doppio server at ${address.url.host}."
                }
            }
        }
    }

    // Without this permission, Android 17 hides servers on the home network, as if they were switched off.
    val asking = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { look() }
    val submit = {
        if (Build.VERSION.SDK_INT >= 37 &&
            context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED
        ) {
            look { asking.launch(Manifest.permission.ACCESS_LOCAL_NETWORK) }
        } else {
            look()
        }
    }
    Form(Modifier.padding(24.dp)) {
        Brand(44.dp)
        Title("Welcome to Doppio")
        Hint("Where is your Doppio server? You can also paste an invite link here.")
        OutlinedTextField(
            typed, { typed = it; problem = null }, Modifier.fillMaxWidth(),
            label = { Text("Server address") }, placeholder = { Text("doppio.example.com") }, singleLine = true,
            keyboardOptions = exactText(KeyboardType.Uri).copy(imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { submit() }),
        )
        problem?.let { Problem(it) }
        Button(submit, Modifier.fillMaxWidth(), enabled = !busy) { Text(if (busy) "Looking for it" else "Continue") }
    }
}

@Composable
private fun AccountForm(accounts: Accounts, server: HttpUrl, form: SignInAs, invite: String, again: String? = null) {
    var username by rememberSaveable { mutableStateOf(again.orEmpty()) }
    val input = remember(form, server, again) { TextFieldState() }
    var code by rememberSaveable(form) { mutableStateOf(if (form == SignInAs.JOIN) invite else "") }
    var problem by remember(form) { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    fun submit() {
        val name = username.trim()
        if (busy) return
        val password = input.text.toString()
        problem = when {
            form != SignInAs.LOGIN && code.isBlank() -> if (form == SignInAs.SETUP) "Enter the setup token." else "Enter the invite code."
            name.isEmpty() || password.isEmpty() -> "Enter a username and a password."
            form != SignInAs.LOGIN -> newPasswordProblem(password)
            else -> null
        }
        if (problem != null) return
        val request = when (form) {
            SignInAs.LOGIN -> Req("POST", "/session", WireJson.encodeToString(Login(name, password)))
            SignInAs.SETUP -> Req("POST", "/setup", WireJson.encodeToString(Setup(code.trim(), name, password)))
            SignInAs.JOIN -> Req("POST", "/invites/accept", WireJson.encodeToString(AcceptInvite(code.trim(), name, password)))
        }
        busy = true
        scope.launch {
            problem = (accounts.signIn(server, request) as? Reply.Failed)?.let { say(it.failure, form) }
            busy = false
        }
    }

    Title(if (again != null) "Your session ended" else form.title)
    Hint(if (again != null) "Sign in again to keep going. Nothing you did is lost." else form.lead ?: server.host)
    if (form != SignInAs.LOGIN) {
        OutlinedTextField(
            code, { code = it }, Modifier.fillMaxWidth(), singleLine = true, keyboardOptions = exactText().copy(imeAction = ImeAction.Next),
            label = { Text(if (form == SignInAs.SETUP) "Setup token" else "Invite code") },
        )
    }
    OutlinedTextField(
        username, { username = it },
        Modifier.fillMaxWidth().semantics { contentType = if (form == SignInAs.LOGIN) ContentType.Username else ContentType.NewUsername },
        label = { Text("Username") }, singleLine = true, keyboardOptions = exactText().copy(imeAction = ImeAction.Next),
    )
    PasswordField(
        "Password", input, if (form == SignInAs.LOGIN) ContentType.Password else ContentType.NewPassword, ImeAction.Go,
        hint = if (form == SignInAs.LOGIN) null else "$PASSWORD_MIN to $PASSWORD_MAX characters.",
        submit = ::submit,
    )
    problem?.let { Problem(it) }
    Button(::submit, Modifier.fillMaxWidth(), enabled = !busy) { Text(if (busy) "Working" else form.action) }
}

@Composable
internal fun PasswordField(
    label: String,
    state: TextFieldState,
    type: ContentType,
    action: ImeAction,
    hint: String? = null,
    submit: (() -> Unit)? = null,
) = OutlinedSecureTextField(
    state, Modifier.fillMaxWidth().semantics { contentType = type }, label = { Text(label) },
    textObfuscationMode = TextObfuscationMode.Hidden,
    supportingText = if (hint == null) null else { { Text(hint) } },
    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = action, autoCorrectEnabled = false),
    onKeyboardAction = { default -> if (submit != null) submit() else default() },
)

/** The token stopped working. The library stays open behind this, and nothing in it is lost. */
@Composable
fun SessionEnded(accounts: Accounts, server: HttpUrl, name: String, onSignOut: () -> Unit) =
    Dialog({}, DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false)) {
        Surface(shape = MaterialTheme.shapes.large) {
            Form(Modifier.verticalScroll(rememberScrollState()).padding(22.dp)) {
                AccountForm(accounts, server, SignInAs.LOGIN, invite = "", again = name)
                TextButton(onSignOut) { Text("Sign out instead") }
            }
        }
    }

@Composable
private fun Title(text: String) = Text(text, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineMedium)

@Composable
private fun Hint(text: String) = Text(text, color = LocalPalette.current.steel)

private val CUP = PathParser().parsePathString("M9 13H55A23 23 0 0 1 9 13ZM21.5 32h9l-2.4 11h-4.2Z").toPath()
private val POUR = PathParser().parsePathString("M33.5 32h9l-2.4 11h-4.2Z").toPath()
private val STREAMS = listOf("M26 47v10", "M38 47v10").map { PathParser().parsePathString(it).toPath() }

@Composable
fun Brand(size: Dp, modifier: Modifier = Modifier) {
    val palette = LocalPalette.current
    val yellow: Color = palette.solidMarks.getValue(Ink.YELLOW)
    Canvas(modifier.size(size)) {
        scale(this.size.width / 64f, pivot = Offset.Zero) {
            drawPath(CUP, palette.enamel)
            drawPath(POUR, yellow)
            STREAMS.zip(listOf(palette.enamel, yellow)).forEach { (path, color) -> drawPath(path, color, style = Stroke(4f, cap = StrokeCap.Round)) }
        }
    }
}
