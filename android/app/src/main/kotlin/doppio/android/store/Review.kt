package doppio.android.store

import androidx.room3.withReadTransaction
import doppio.android.api.Document
import doppio.android.api.Highlight
import doppio.android.api.ReviewEntry
import doppio.android.text.Review
import doppio.android.text.reviewOf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn

data class ReviewTime(
    override val id: String,
    override val documentId: String,
    override val highlightedAt: Long,
    override val reviewedAt: Long?,
    override val reviewIntervalDays: Int?,
) : ReviewEntry

internal suspend fun Library.sourcesFor(marks: List<Highlight>): Map<String, Document> =
    marks.map { it.documentId }.distinct().chunked(500).flatMap { documents().get(it) }.associateBy { it.id }

internal class HighlightSources(
    val marks: List<Highlight>,
    val documents: Map<String, Document>,
    val feeds: Map<String, String>,
)

/** A duplicate save may move a highlight to a different article while an export is open. */
internal fun Library.highlightSources(document: String? = null): Flow<HighlightSources> = flow {
    invalidationTracker.createFlow("highlights", "documents", "subscriptions").collect {
        emit(withReadTransaction {
            val marks = if (document == null) highlights().newestFirst() else highlights().onDocuments(listOf(document))
            val docs = sourcesFor(marks)
            val feedIds = if (document == null) docs.values.mapNotNull { it.subscriptionId }.distinct() else emptyList()
            val feeds = feedIds.chunked(500).flatMap { subscriptions().get(it) }.associate { it.id to it.title }
            HighlightSources(marks, docs, feeds)
        })
    }
}.flowOn(Dispatchers.Default)

private suspend fun Library.selectReview(day: Long, goal: Int): Review<Highlight> {
    val order = reviewOf(highlights().reviewTimes(), day, goal)
    val marks = order.list.map { it.id }.chunked(500).flatMap { highlights().get(it) }.associateBy { it.id }
    return Review(order.list.map { marks.getValue(it.id) }, order.done, order.more, order.nextDue)
}

/** Read passages and titles together. A title change alone need not reschedule the whole library. */
internal fun Library.dailyReview(day: Long, goal: Int): Flow<Pair<Review<Highlight>, Map<String, Document>>> = flow {
    var last: Review<Highlight>? = null
    invalidationTracker.createFlow("highlights", "documents").collect { changed ->
        val snapshot = withReadTransaction {
            val review = last?.takeUnless { "highlights" in changed } ?: selectReview(day, goal)
            review to sourcesFor(review.list)
        }
        last = snapshot.first
        emit(snapshot)
    }
}.flowOn(Dispatchers.Default)
