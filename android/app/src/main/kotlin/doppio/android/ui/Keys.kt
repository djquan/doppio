package doppio.android.ui

import android.view.KeyEvent
import android.view.KeyboardShortcutGroup
import android.view.KeyboardShortcutInfo
import doppio.android.api.Location
import doppio.android.session.LineLength
import doppio.android.session.ListSpec
import doppio.android.session.TextSize
import kotlinx.coroutines.launch

enum class Scope(val label: String) { LIST("In a list"), READER("While reading"), REVIEW("In the daily review"), EVERYWHERE("Anywhere") }

class Shortcut(
    /** One key, or two separated by a space for a sequence. */
    val keys: String,
    val scope: Scope,
    val label: String,
    /** Another key that does the same. */
    val also: String? = null,
    /** Goes on for as long as the key is held down. */
    val held: Boolean = false,
    val run: AppState.() -> Unit,
)

/** What a list on screen offers to the keyboard. */
class ListKeys(
    val step: (Int) -> Unit,
    val move: (Location) -> Unit,
    val toggleSeen: () -> Unit,
    val allSeen: () -> Unit,
    val delete: () -> Unit,
    /** This article is about to go from the list. */
    val leaving: (String) -> Unit,
)

/** What the review offers to the keyboard. */
class ReviewKeys(val next: () -> Unit, val back: () -> Unit, val open: () -> Unit, val note: () -> Unit)

/** The keys of web/src/app/keys.ts. Android's own list of shortcuts shows them. */
val SHORTCUTS: List<Shortcut> = listOf(
    Shortcut("j", Scope.LIST, "Next item", "Down", held = true) { list?.step?.invoke(1) },
    Shortcut("k", Scope.LIST, "Previous item", "Up", held = true) { list?.step?.invoke(-1) },
    Shortcut("e", Scope.LIST, "Archive") { list?.move?.invoke(Location.ARCHIVE) },
    Shortcut("l", Scope.LIST, "Read later") { list?.move?.invoke(Location.LATER) },
    Shortcut("i", Scope.LIST, "Move to inbox") { list?.move?.invoke(Location.INBOX) },
    Shortcut("m", Scope.LIST, "Mark as seen or unseen") { list?.toggleSeen?.invoke() },
    Shortcut("M", Scope.LIST, "Mark everything in the list as seen") { list?.allSeen?.invoke() },
    Shortcut("#", Scope.LIST, "Delete, after asking", "Delete") { list?.delete?.invoke() },

    Shortcut("j", Scope.READER, "Next article") { step(1) },
    Shortcut("k", Scope.READER, "Previous article") { step(-1) },
    Shortcut("Space", Scope.READER, "Read on, and open the next article at the end") { turn(1) },
    Shortcut("Shift+Space", Scope.READER, "Read back") { turn(-1) },
    Shortcut("Down", Scope.READER, "Next paragraph", held = true) { stepBlock(1) },
    Shortcut("Up", Scope.READER, "Previous paragraph", held = true) { stepBlock(-1) },
    Shortcut("h", Scope.READER, "Highlight the selection or the paragraph") { page?.take(note = false) },
    Shortcut("n", Scope.READER, "Highlight with a note") { page?.take(note = true) },
    Shortcut("f", Scope.READER, "Find in article") { findInArticle?.invoke() },
    Shortcut("u", Scope.READER, "Back to the list") { navigator.back() },
    Shortcut("e", Scope.READER, "Archive") { moveOpen(Location.ARCHIVE) },
    Shortcut("l", Scope.READER, "Read later") { moveOpen(Location.LATER) },
    Shortcut("i", Scope.READER, "Move to inbox") { moveOpen(Location.INBOX) },
    Shortcut("m", Scope.READER, "Mark as seen or unseen") { article?.let(::toggleSeen) },
    Shortcut("#", Scope.READER, "Delete, after asking", "Delete") { article?.let { sheet = Sheet.DeleteDocument(it.id) } },
    Shortcut("[", Scope.READER, "Show or hide the list beside the article") {
        if (layout.twoPanes) prefs.change { it.copy(beside = !it.beside) }
    },
    Shortcut("+", Scope.READER, "Larger text", "=") { size(1) },
    Shortcut("-", Scope.READER, "Smaller text") { size(-1) },
    Shortcut(">", Scope.READER, "Longer lines") { lines(1) },
    Shortcut("<", Scope.READER, "Shorter lines") { lines(-1) },

    Shortcut("j", Scope.REVIEW, "Next highlight", "Space") { review?.next?.invoke() },
    Shortcut("k", Scope.REVIEW, "Previous highlight") { review?.back?.invoke() },
    Shortcut("o", Scope.REVIEW, "Open the article") { review?.open?.invoke() },
    Shortcut("n", Scope.REVIEW, "Write a note") { review?.note?.invoke() },

    Shortcut("z", Scope.EVERYWHERE, "Undo, again and again") { session.scope.launch { session.messages.undoLast() } },
    Shortcut("/", Scope.EVERYWHERE, "Search") { navigator.go(Search) },
    Shortcut("?", Scope.EVERYWHERE, "Show these shortcuts") { showShortcuts() },
    Shortcut("g i", Scope.EVERYWHERE, "Inbox") { navigator.go(visiting(ListSpec(Location.INBOX))) },
    Shortcut("g l", Scope.EVERYWHERE, "Later") { navigator.go(visiting(ListSpec(Location.LATER))) },
    Shortcut("g a", Scope.EVERYWHERE, "Archive") { navigator.go(visiting(ListSpec(Location.ARCHIVE))) },
    Shortcut("g f", Scope.EVERYWHERE, "Feed") { navigator.go(visiting(FEED)) },
    Shortcut("g h", Scope.EVERYWHERE, "Highlights") { navigator.go(Highlights()) },
    Shortcut("g r", Scope.EVERYWHERE, "Daily review") { navigator.go(Review) },
    Shortcut("g s", Scope.EVERYWHERE, "Settings") { navigator.go(Settings()) },
    Shortcut("A", Scope.EVERYWHERE, "Add and manage feeds") { navigator.go(Settings(SettingsTab.FEEDS)) },
)

private fun AppState.turn(by: Int) = book?.turn(by) ?: page?.turnPage(by)
private fun AppState.stepBlock(by: Int) = book?.step(by) ?: page?.stepBlock(by)
private fun AppState.moveOpen(to: Location) = article?.let { move(it, to) }
private fun AppState.size(by: Int) = prefs.change { it.copy(size = TextSize.entries.near(it.size, by)) }
private fun AppState.lines(by: Int) = prefs.change { it.copy(width = LineLength.entries.near(it.width, by)) }
private fun <T> List<T>.near(from: T, by: Int) = this[(indexOf(from) + by).coerceIn(indices)]

/** Finds what a key means here, also when it is the second of a sequence. */
class Matcher(private val shortcuts: List<Shortcut> = SHORTCUTS, private val now: () -> Long = System::currentTimeMillis) {
    private val prefixes = shortcuts.filter { ' ' in it.keys }.map { it.keys.substringBefore(' ') }.toSet()
    private var prefix: String? = null
    private var at = 0L

    fun press(key: String, scope: Scope?): Shortcut? {
        val before = prefix?.takeIf { now() - at <= 1_200 }
        prefix = null
        val here = shortcuts.filter { it.scope == scope } + shortcuts.filter { it.scope == Scope.EVERYWHERE }
        val hit = before?.let { first -> here.find { it.keys == "$first $key" } } ?: here.find { it.keys == key || it.also == key }
        if (hit == null && key in prefixes) {
            prefix = key
            at = now()
        }
        return hit
    }
}

/** The key as the table names it. Caps Lock does not make a letter another key, only Shift does. */
fun keyOf(code: Int, typed: Int, shift: Boolean): String? = when (code) {
    KeyEvent.KEYCODE_DPAD_DOWN -> "Down"
    KeyEvent.KEYCODE_DPAD_UP -> "Up"
    KeyEvent.KEYCODE_FORWARD_DEL -> "Delete"
    KeyEvent.KEYCODE_SPACE -> if (shift) "Shift+Space" else "Space"
    else -> typed.takeIf { it > ' '.code }?.toChar()?.let { if (it.isLetter()) (if (shift) it.uppercase() else it.lowercase()) else "$it" }
}

/** Every key goes by here before a screen gets it. Sheets are windows of their own and keep theirs. */
class Keyboard {
    var app: AppState? = null
    private val matcher = Matcher()

    fun press(event: KeyEvent, typing: Boolean): Boolean {
        val app = app ?: return false
        if (event.action != KeyEvent.ACTION_DOWN || typing || event.isCtrlPressed || event.isAltPressed || event.isMetaPressed) return false
        val key = keyOf(event.keyCode, event.unicodeChar, event.isShiftPressed) ?: return false
        if (key == "Space" && app.buttonFocused()) return false
        val scope = when {
            app.navigator.open != null -> Scope.READER
            app.navigator.main == Review -> Scope.REVIEW
            app.list != null -> Scope.LIST
            else -> null
        }
        val hit = matcher.press(key, scope) ?: return false
        if (event.repeatCount == 0 || hit.held) hit.run(app)
        return true
    }
}

fun shortcutGroups(): List<KeyboardShortcutGroup> {
    val (sequences, single) = SHORTCUTS.partition { ' ' in it.keys }
    val groups = Scope.entries.map { scope -> KeyboardShortcutGroup(scope.label, single.filter { it.scope == scope }.map(::infoOf)) }
    return groups + KeyboardShortcutGroup("Go to a place: press G, then", sequences.map(::infoOf))
}

private fun infoOf(shortcut: Shortcut): KeyboardShortcutInfo {
    val key = shortcut.keys.substringAfter(' ')
    val code = when (key) {
        "Down" -> KeyEvent.KEYCODE_DPAD_DOWN
        "Up" -> KeyEvent.KEYCODE_DPAD_UP
        "Space", "Shift+Space" -> KeyEvent.KEYCODE_SPACE
        else -> null
    }
    val shift = if (key == "Shift+Space" || key in "A".."Z") KeyEvent.META_SHIFT_ON else 0
    return if (code != null) KeyboardShortcutInfo(shortcut.label, code, shift) else KeyboardShortcutInfo(shortcut.label, key[0].lowercaseChar(), shift)
}
