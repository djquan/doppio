package doppio.android.sync

import doppio.android.api.Change
import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.Subscription
import doppio.android.api.WireJson
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** A working set of library rows. The rules in this folder change one of these in memory. */
class Rows(
    val documents: MutableMap<String, Document> = mutableMapOf(),
    val highlights: MutableMap<String, Highlight> = mutableMapOf(),
    val subscriptions: MutableMap<String, Subscription> = mutableMapOf(),
) {
    fun copy() = Rows(documents.toMutableMap(), highlights.toMutableMap(), subscriptions.toMutableMap())

    fun removeDocument(id: String) {
        documents.remove(id)
        highlights.values.removeAll { it.documentId == id }
    }

    /** The server's word about a row replaces whatever was here. */
    fun apply(change: Change) {
        when (change) {
            is Change.Doc -> documents[change.document.id] = change.document
            is Change.Mark -> highlights[change.highlight.id] = change.highlight
            is Change.Feed -> subscriptions[change.subscription.id] = change.subscription
            is Change.DocGone -> removeDocument(change.id)
            is Change.MarkGone -> highlights.remove(change.id)
            is Change.FeedGone -> subscriptions.remove(change.id)
        }
    }
}

@Serializable
enum class Kind { DOCUMENT, HIGHLIGHT, SUBSCRIPTION }

@Serializable
data class Key(val kind: Kind, val id: String)

val Change.key: Key
    get() = when (this) {
        is Change.Doc -> Key(Kind.DOCUMENT, document.id)
        is Change.Mark -> Key(Kind.HIGHLIGHT, highlight.id)
        is Change.Feed -> Key(Kind.SUBSCRIPTION, subscription.id)
        is Change.DocGone -> Key(Kind.DOCUMENT, id)
        is Change.MarkGone -> Key(Kind.HIGHLIGHT, id)
        is Change.FeedGone -> Key(Kind.SUBSCRIPTION, id)
    }

/** A newer server may send what this version cannot read. `Library.VERSION` says when it is read after all. */
fun readChange(raw: JsonElement): Change? = try {
    WireJson.decodeFromJsonElement(Change.serializer(), raw)
} catch (_: SerializationException) {
    null
}

/** The row that a change is about, even if the row itself cannot be read. */
fun keyIn(raw: JsonElement): Key? {
    val change = raw as? JsonObject ?: return null
    val kind = Kind.entries.find { it.name.lowercase() == (change["type"] as? JsonPrimitive)?.content } ?: return null
    val id = (change[kind.name.lowercase()] as? JsonObject)?.get("id") as? JsonPrimitive
    return id?.let { Key(kind, it.content) }
}
