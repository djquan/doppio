package doppio.android.session

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import doppio.android.api.Ink
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json

enum class Theme(val label: String) { SYSTEM("Device"), LIGHT("Light"), DARK("Dark") }
enum class TextSize(val label: String) { SMALL("Small"), MEDIUM("Medium"), LARGE("Large"), LARGEST("Largest") }
enum class LineLength(val label: String) { NARROW("Narrow"), NORMAL("Normal"), WIDE("Wide"), FULL("Full") }
enum class After(val label: String) { LIST("Go back to the list"), NEXT("Open the next article") }

@Serializable
data class Reading(
    val theme: Theme = Theme.SYSTEM,
    val size: TextSize = TextSize.MEDIUM,
    val width: LineLength = LineLength.NORMAL,
    /** Where to go after moving the article that is open. */
    val after: After = After.LIST,
    /** Keep the list beside the open article, where there is room for both. */
    val beside: Boolean = true,
    val ink: Ink = Ink.YELLOW,
    /** How many articles are kept on this device. */
    val budget: Int = 200,
)

/** What this device remembers about how the person likes to read. */
class Prefs(context: Context) {
    private val prefs = context.getSharedPreferences("reading", Context.MODE_PRIVATE)
    private val state = MutableStateFlow(prefs.read<Reading>("reading") ?: Reading())
    val reading: StateFlow<Reading> = state.asStateFlow()

    fun change(to: (Reading) -> Reading) {
        state.value = to(state.value)
        prefs.write("reading", state.value)
    }
}

val StoredJson = Json { ignoreUnknownKeys = true; coerceInputValues = true }

/** A value that this version cannot read is the same as none. */
inline fun <reified T> SharedPreferences.read(name: String): T? = getString(name, null)?.let {
    try {
        StoredJson.decodeFromString<T>(it)
    } catch (_: SerializationException) {
        null
    }
}

/** Sign-in can only finish if the write reached disk. The KTX edit block discards that result. */
@SuppressLint("UseKtx")
internal inline fun SharedPreferences.commitChanges(changes: SharedPreferences.Editor.() -> Unit): Boolean =
    edit().apply(changes).commit()

inline fun <reified T> SharedPreferences.write(name: String, value: T) = edit { putString(name, StoredJson.encodeToString(value)) }
