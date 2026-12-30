package doppio.android.sync

import doppio.android.api.Document
import doppio.android.api.Location
import doppio.android.api.MarkSeen
import doppio.android.api.PatchDocument
import doppio.android.api.TagEdit
import doppio.android.text.badTags
import doppio.android.text.uuidv7

/** Keep only the previous fields needed by undo, even for a large selection. */
internal data class SelectedArticle(val id: String, val location: Location, val seen: Boolean) {
    constructor(doc: Document) : this(doc.id, doc.location, doc.seen)
}

internal const val MAX_SELECTION = 100

internal sealed interface SelectionEdit {
    data object Archive : SelectionEdit
    data class AddTag(val tag: String) : SelectionEdit
    data class Seen(val seen: Boolean) : SelectionEdit
}

internal data class SelectionPlan(val changed: List<SelectedArticle>, val ops: List<Op>)

/** Plan against the latest rows, tracking exactly which articles this edit changes. */
internal fun SelectionEdit.plan(
    selected: Map<String, SelectedArticle>,
    rows: List<Document>,
    undo: Boolean,
    at: Long,
): SelectionPlan {
    val changed = mutableListOf<SelectedArticle>()
    val ops = mutableListOf<Op>()
    for (doc in rows) {
        val was = selected.getValue(doc.id)
        if (!undo && doc.location != was.location) continue
        when (this) {
            SelectionEdit.Archive -> {
                val next = if (undo) {
                    if (doc.location != Location.ARCHIVE || !doc.seen) continue
                    PatchDocument(at, location = was.location, seen = was.seen)
                } else {
                    if (doc.location == Location.ARCHIVE) continue
                    PatchDocument(at, location = Location.ARCHIVE, seen = true)
                }
                ops += Op.PatchDoc(doc.id, next)
            }
            is SelectionEdit.AddTag -> {
                if (tag.isBlank()) throw Refused("Enter a tag.")
                if ((tag in doc.tags) != undo) continue
                val tags = if (undo) doc.tags - tag else doc.tags + tag
                badTags(tags)?.let { throw Refused(it) }
                ops += Op.PatchDoc(doc.id, PatchDocument(at, tags = tags, tagEdit = TagEdit(uuidv7(), doc.tags)))
            }
            is SelectionEdit.Seen -> {
                if (doc.location != was.location || doc.seen == (seen != undo)) continue
            }
        }
        changed += SelectedArticle(doc)
    }
    if (this is SelectionEdit.Seen && changed.isNotEmpty()) {
        ops += Op.SetSeen(MarkSeen(changed.map { it.id }, seen != undo, at))
    }
    return SelectionPlan(changed, ops)
}
