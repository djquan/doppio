package doppio.android.sync

import doppio.android.api.Api
import doppio.android.api.Change
import doppio.android.api.ContentState
import doppio.android.api.CreateHighlight
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.DocumentSource
import doppio.android.api.Highlight
import doppio.android.api.Ink
import doppio.android.api.Location
import doppio.android.api.MarkSeen
import doppio.android.api.PatchDocument
import doppio.android.api.PatchHighlight
import doppio.android.api.PatchSubscription
import doppio.android.api.Reply
import doppio.android.api.Req
import doppio.android.api.ReturnBook
import doppio.android.api.SaveDocument
import doppio.android.api.Subscribe
import doppio.android.api.TagEdit
import doppio.android.api.Subscription
import doppio.android.api.SubscriptionKind
import doppio.android.api.WireJson
import doppio.android.api.map
import doppio.android.text.hostOf
import doppio.android.text.mergeNote
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** The server took a request. `key` names the row it answered with, and `row` is that row if this version can read it. */
data class Taken(val key: Key? = null, val row: Change? = null)

/** A reset on another device may fall between the two visits. Keep each high point at its own time. */
internal fun PatchDocument.foldProgress(next: PatchDocument, article: Boolean): PatchDocument? {
    val merged = mergeProgress(next, article) ?: return null
    val later = if (at > next.at) this else next
    return merged.takeIf { at == next.at || it.progress == later.progress }
}

private fun PatchDocument.mergeProgress(next: PatchDocument, article: Boolean): PatchDocument? {
    if (readingPosition == null && next.readingPosition == null) return next
    val first = progress ?: return null
    val second = next.progress ?: return null
    val before = readingPosition ?: return null
    val after = next.readingPosition ?: return null
    if (!article || first <= 0 || second <= 0 || before.contentId != after.contentId) return null
    val latest = if (at > next.at || (at == next.at && before.offset > after.offset)) this else next
    return latest.copy(progress = maxOf(first, second))
}

/** One API request waiting to be sent. The outbox is an ordered list of these. */
@Serializable
sealed interface Op {
    /** How the person names what this request changes, for messages. */
    val label: String

    /** Does a 404 mean the work is already done? */
    val goneIsDone: Boolean get() = false

    /** Rows the effect reads or writes, so they can be loaded first. */
    val touches: List<Key>

    suspend fun send(api: Api): Reply<Taken>

    /** The change shown at once, before the server has heard of it. */
    fun effect(rows: Rows)

    /** The same request, for another row. */
    fun rewrite(from: String, to: String): Op

    @Serializable
    @SerialName("saveDocument")
    data class SaveDoc(val id: String, val body: SaveDocument) : Op {
        override val label get() = "saved page"
        override val touches get() = listOf(doc(id))
        override suspend fun send(api: Api) = api.document(Req("PUT", "/documents/$id", json(body)))
        override fun effect(rows: Rows) {
            if (id !in rows.documents) rows.documents[id] = blankDocument(id, body)
        }
        override fun rewrite(from: String, to: String) = this
    }

    @Serializable
    @SerialName("returnBook")
    data class PutBook(val id: String, val body: ReturnBook) : Op {
        override val label get() = "book"
        // A missing book would be created. A 404 means the server remembers a deletion.
        override val goneIsDone get() = true
        override val touches get() = listOf(doc(id))
        override suspend fun send(api: Api) = api.document(Req("PUT", "/books/$id", json(body)))
        override fun effect(rows: Rows) = Unit
        override fun rewrite(from: String, to: String) = this
    }

    @Serializable
    @SerialName("patchDocument")
    data class PatchDoc(val id: String, val body: PatchDocument) : Op {
        override val label get() = "change to an article"
        override val touches get() = listOf(doc(id))
        override suspend fun send(api: Api) = api.document(Req("PATCH", "/documents/$id", json(body)))
        override fun effect(rows: Rows) {
            rows.documents.computeIfPresent(id) { _, d ->
                val reading = when {
                    body.progress == null -> null
                    body.readingPosition == null -> body
                    body.readingPosition.contentId != d.contentId -> null
                    else -> PatchDocument(d.progressAt ?: 0, progress = d.progress, readingPosition = d.readingPosition)
                        .mergeProgress(body, d.kind == DocumentKind.ARTICLE) ?: body
                }
                d.copy(
                    location = body.location ?: d.location,
                    seen = body.seen ?: d.seen,
                    progress = reading?.progress ?: d.progress,
                    progressAt = if (reading == null) d.progressAt else reading.at.takeIf { (reading.progress ?: 0.0) > 0 },
                    readingPosition = if (reading == null) d.readingPosition else reading.readingPosition,
                    tags = applyTags(d.tags, body.tags, body.tagEdit),
                )
            }
        }
        override fun rewrite(from: String, to: String) = if (id == from) copy(id = to) else this

        /** A person never asked for their place to be kept, so nobody misses it. */
        override val goneIsDone get() = isProgressOnly

        val isProgressOnly get() = body.progress != null &&
            body == PatchDocument(at = body.at, progress = body.progress, readingPosition = body.readingPosition)
    }

    @Serializable
    @SerialName("markSeen")
    data class SetSeen(val body: MarkSeen) : Op {
        override val label get() = "seen marks"
        override val touches get() = body.ids.map(::doc)
        override suspend fun send(api: Api) = api.nothing(Req("POST", "/documents/seen", json(body)))
        override fun effect(rows: Rows) {
            for (id in body.ids) rows.documents.computeIfPresent(id) { _, d -> d.copy(seen = body.seen) }
        }
        override fun rewrite(from: String, to: String) =
            if (from in body.ids) copy(body = body.copy(ids = body.ids.map { if (it == from) to else it })) else this
    }

    @Serializable
    @SerialName("deleteDocument")
    data class DeleteDoc(val id: String) : Op {
        override val label get() = "deleted article"
        override val goneIsDone get() = true
        override val touches get() = listOf(doc(id))
        override suspend fun send(api: Api) = api.nothing(Req("DELETE", "/documents/$id"))
        override fun effect(rows: Rows) = rows.removeDocument(id)
        override fun rewrite(from: String, to: String) = if (id == from) copy(id = to) else this
    }

    @Serializable
    @SerialName("putHighlight")
    data class PutMark(val id: String, val body: CreateHighlight) : Op {
        override val label get() = "highlight"
        override val touches get() = listOf(mark(id), doc(body.documentId))
        override suspend fun send(api: Api) = api.highlight(Req("PUT", "/highlights/$id", json(body)))
        override fun effect(rows: Rows) {
            if (id in rows.highlights || body.documentId !in rows.documents) return
            rows.highlights[id] = Highlight(
                id = id,
                documentId = body.documentId,
                source = "doppio",
                quote = body.quote,
                note = body.note.orEmpty(),
                color = body.color ?: Ink.YELLOW,
                tags = body.tags.orEmpty(),
                anchor = body.anchor,
                highlightedAt = body.at,
            )
        }
        override fun rewrite(from: String, to: String) =
            if (body.documentId == from) copy(body = body.copy(documentId = to)) else this
    }

    @Serializable
    @SerialName("patchHighlight")
    data class PatchMark(val id: String, val body: PatchHighlight) : Op {
        override val label get() = "change to a highlight"
        override val touches get() = listOf(mark(id))
        override suspend fun send(api: Api) = api.highlight(Req("PATCH", "/highlights/$id", json(body)))
        override fun effect(rows: Rows) {
            rows.highlights.computeIfPresent(id) { _, h ->
                val newer = body.reviewedAt != null && body.reviewedAt > (h.reviewedAt ?: -1)
                h.copy(
                    note = when {
                        body.note == null -> h.note
                        body.noteWas == null -> body.note
                        else -> mergeNote(h.note, body.noteWas, body.note)
                    },
                    color = body.color ?: h.color,
                    tags = applyTags(h.tags, body.tags, body.tagEdit),
                    reviewedAt = if (newer) body.reviewedAt else h.reviewedAt,
                    reviewIntervalDays = if (newer) body.reviewIntervalDays else h.reviewIntervalDays,
                )
            }
        }
        override fun rewrite(from: String, to: String) = if (id == from) copy(id = to) else this

        /** Nobody asked for their review to be kept either. */
        override val goneIsDone get() = body.reviewedAt != null &&
            body == PatchHighlight(at = body.at, reviewedAt = body.reviewedAt, reviewIntervalDays = body.reviewIntervalDays)
    }

    @Serializable
    @SerialName("deleteHighlight")
    data class DeleteMark(val id: String) : Op {
        override val label get() = "deleted highlight"
        override val goneIsDone get() = true
        override val touches get() = listOf(mark(id))
        override suspend fun send(api: Api) = api.nothing(Req("DELETE", "/highlights/$id"))
        override fun effect(rows: Rows) {
            rows.highlights.remove(id)
        }
        override fun rewrite(from: String, to: String) = if (id == from) copy(id = to) else this
    }

    @Serializable
    @SerialName("putSubscription")
    data class Follow(val id: String, val at: Long, val body: Subscribe) : Op {
        override val label get() = "followed feed"
        override val touches get() = listOf(feed(id))
        override suspend fun send(api: Api) = api.subscription(Req("PUT", "/subscriptions/$id", json(body)))
        override fun effect(rows: Rows) {
            if (id in rows.subscriptions) return
            rows.subscriptions[id] = Subscription(
                id = id,
                kind = SubscriptionKind.FEED,
                feedUrl = body.feedUrl,
                title = body.title?.trim().orEmpty().ifEmpty { hostOf(body.feedUrl) }.ifEmpty { body.feedUrl },
                folder = body.folder?.trim()?.ifEmpty { null },
                createdAt = at,
            )
        }
        override fun rewrite(from: String, to: String) = this
    }

    @Serializable
    @SerialName("patchSubscription")
    data class PatchFeed(val id: String, val body: PatchSubscription) : Op {
        override val label get() = "change to a feed"
        override val touches get() = listOf(feed(id))
        override suspend fun send(api: Api) = api.subscription(Req("PATCH", "/subscriptions/$id", json(body)))
        override fun effect(rows: Rows) {
            rows.subscriptions.computeIfPresent(id) { _, s ->
                s.copy(
                    title = body.title.orEmpty().ifEmpty { s.title },
                    folder = if (body.folder == null) s.folder else body.folder.ifEmpty { null },
                )
            }
        }
        override fun rewrite(from: String, to: String) = if (id == from) copy(id = to) else this
    }

    @Serializable
    @SerialName("deleteSubscription")
    data class Unfollow(val id: String) : Op {
        override val label get() = "unfollowed feed"
        override val goneIsDone get() = true
        override val touches get() = listOf(feed(id))
        override suspend fun send(api: Api) = api.nothing(Req("DELETE", "/subscriptions/$id"))
        override fun effect(rows: Rows) {
            rows.subscriptions.remove(id)
        }
        override fun rewrite(from: String, to: String) = if (id == from) copy(id = to) else this
    }
}

private fun doc(id: String) = Key(Kind.DOCUMENT, id)
private fun mark(id: String) = Key(Kind.HIGHLIGHT, id)
private fun feed(id: String) = Key(Kind.SUBSCRIPTION, id)

private inline fun <reified T> json(body: T) = WireJson.encodeToString(body)

private suspend fun Api.document(req: Req) = row(req, Document.serializer()).map { (id, row) -> Taken(doc(id), row?.let(Change::Doc)) }
private suspend fun Api.highlight(req: Req) = row(req, Highlight.serializer()).map { (id, row) -> Taken(mark(id), row?.let(Change::Mark)) }
private suspend fun Api.subscription(req: Req) = row(req, Subscription.serializer()).map { (id, row) -> Taken(feed(id), row?.let(Change::Feed)) }
private suspend fun Api.nothing(req: Req) = tell(req).map { Taken() }

private fun blankDocument(id: String, body: SaveDocument) = Document(
    id = id,
    kind = DocumentKind.ARTICLE,
    source = DocumentSource.SAVED,
    url = body.url,
    title = body.title?.trim().orEmpty().ifEmpty { body.url },
    siteName = hostOf(body.url).ifEmpty { null },
    excerpt = "",
    wordCount = 0,
    contentId = 0,
    contentState = ContentState.PENDING,
    location = body.location ?: Location.INBOX,
    seen = false,
    progress = 0.0,
    tags = body.tags.orEmpty(),
    sortAt = body.at,
)

/**
 * Show the server's rows with every pending request applied again on top, in order. A note edit
 * merges, so it must not run on a row that already shows it. `fromServer` names the highlights that
 * now hold the server's row.
 */
fun reapply(rows: Rows, pending: List<Op>, fromServer: Collection<String> = emptyList()) {
    val bare = fromServer.toMutableSet()
    for (op in pending) {
        if (op is Op.PatchMark && op.id !in bare) continue
        if (op is Op.PutMark && op.id !in rows.highlights) bare += op.id
        op.effect(rows)
    }
}

/** An older outbox entry has no starting list and still replaces the tags. */
internal fun applyTags(current: List<String>, tags: List<String>?, edit: TagEdit?): List<String> {
    if (tags == null) return current
    if (edit == null) return tags
    val kept = current.filter { it !in edit.before || it in tags }
    return kept + tags.filter { it !in edit.before && it !in current }
}
