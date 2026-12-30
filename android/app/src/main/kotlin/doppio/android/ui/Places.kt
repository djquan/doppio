package doppio.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.navigation3.runtime.NavKey
import doppio.android.api.Location
import doppio.android.session.ListSpec
import doppio.android.session.StoredJson
import doppio.android.text.HighlightFilter
import doppio.android.text.uuidv7
import kotlinx.serialization.Serializable

@Serializable
sealed interface Place : NavKey

/** A list of articles. `visit` names the queue the person works through, so the way back leads to the same one. */
@Serializable
data class Articles(val list: ListSpec, val visit: String) : Place

@Serializable
data class Read(val id: String, val highlight: String? = null, val visit: String? = null) : Place

@Serializable
data class Highlights(val tag: String? = null, val filter: HighlightFilter = HighlightFilter()) : Place

@Serializable
data object Review : Place

@Serializable
data object Search : Place

enum class SettingsTab(val label: String) { FEEDS("Feeds"), READING("Reading"), ACCOUNT("Account") }

@Serializable
data class Settings(val tab: SettingsTab = SettingsTab.FEEDS) : Place

fun visiting(list: ListSpec) = Articles(list, uuidv7())
val FEED = ListSpec(Location.FEED, seen = false)

/** The way the person came. The inbox is always at its start. */
class Navigator(val stack: SnapshotStateList<Place>) {
    val here: Place get() = stack.last()
    /** Beside an open article, this is the list. */
    val main: Place get() = stack.last { it !is Read }
    val open: Read? get() = here as? Read
    val fromArticle: Boolean get() = stack.getOrNull(stack.lastIndex - 1) is Read

    fun go(place: Place) {
        replaceAll(
            when {
                place is Articles && place.list.location == Location.INBOX -> listOf(place)
                place is Review -> listOf(stack.first(), stack.firstNotNullOfOrNull { it as? Highlights } ?: Highlights(), place)
                else -> listOf(stack.first(), place)
            },
        )
    }

    /** Another article takes the place of the one that is open. */
    fun read(id: String, visit: String? = null, highlight: String? = null) {
        val place = Read(id, highlight, visit)
        replaceAll(stack.dropLastWhile { it is Read } + place)
    }

    /** Keep the original article for Back. Following a link back to it closes the detour. */
    fun related(id: String) {
        val index = stack.indexOfLast { it is Read && it.id == id }
        if (index < 0) stack.add(Read(id)) else stack.removeRange(index + 1, stack.size)
    }

    /** The article that is open has another id now. */
    fun renamed(from: Read, to: String) {
        if (here != from) return
        if (stack.any { it is Read && it.id == to }) related(to)
        else stack[stack.lastIndex] = from.copy(id = to)
    }

    /** Stay at this depth, with something else to see. */
    fun swap(place: Place) {
        stack[stack.indexOfLast { it !is Read }] = place
    }

    fun back() {
        if (stack.size > 1) stack.removeAt(stack.lastIndex)
    }

    /** Back, but only from here. A second tap may come while the screen is on its way out. */
    fun leave(place: Place) {
        if (here == place) back()
    }

    private fun replaceAll(places: List<Place>) {
        stack.addAll(places)
        stack.removeRange(0, stack.size - places.size)
    }

    companion object {
        val Saver = Saver<Navigator, String>(
            save = { StoredJson.encodeToString(it.stack.toList()) },
            restore = { Navigator(mutableStateListOf<Place>().apply { addAll(StoredJson.decodeFromString<List<Place>>(it)) }) },
        )
    }
}

@Composable
fun rememberNavigator(user: String): Navigator =
    rememberSaveable(user, saver = Navigator.Saver) { Navigator(mutableStateListOf(visiting(ListSpec(Location.INBOX)))) }
