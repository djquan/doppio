package doppio.android.text

private const val GAP = "\n\n"

private fun join(first: String, second: String) = first + (if (first.isNotEmpty() && second.isNotEmpty()) GAP else "") + second

/**
 * The note to keep when `typed`, which started from `was`, meets `stored`. Texts written apart are
 * both kept, the stored one first. `merge_note` on the server and `mergeNote` in the web app follow
 * the same rule, so what this device shows is what the server will answer.
 */
fun mergeNote(stored: String, was: String, typed: String): String = when {
    stored == was -> typed
    typed.isNotEmpty() && (stored == typed || stored.endsWith(GAP + typed)) -> stored
    was.isNotEmpty() && stored.endsWith(GAP + was) -> join(stored.dropLast((GAP + was).length), typed)
    else -> join(stored, typed)
}
