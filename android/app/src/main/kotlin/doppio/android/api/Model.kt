package doppio.android.api

import androidx.room3.Entity
import androidx.room3.Index
import androidx.room3.PrimaryKey
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

@Serializable
enum class Location {
    @SerialName("feed") FEED,
    @SerialName("inbox") INBOX,
    @SerialName("later") LATER,
    @SerialName("archive") ARCHIVE,
}

@Serializable
enum class DocumentKind {
    @SerialName("article") ARTICLE,
    @SerialName("book") BOOK,
    @SerialName("pdf") PDF,
}

@Serializable
enum class DocumentSource {
    @SerialName("feed") FEED,
    @SerialName("saved") SAVED,
    @SerialName("kindle") KINDLE,
    @SerialName("file") FILE,
    @SerialName("newsletter") NEWSLETTER,
}

@Serializable
enum class SubscriptionKind {
    @SerialName("feed") FEED,
    @SerialName("newsletter") NEWSLETTER,
}

@Serializable
enum class ContentState {
    @SerialName("pending") PENDING,
    @SerialName("ready") READY,
    @SerialName("failed") FAILED,
    @SerialName("none") NONE,
}

@Serializable
enum class Ink {
    @SerialName("yellow") YELLOW,
    @SerialName("green") GREEN,
    @SerialName("blue") BLUE,
    @SerialName("pink") PINK,
}

@Serializable
data class ReadingPosition(val contentId: Long, val offset: Int)

@Serializable
@Entity(
    tableName = "documents",
    indices = [Index("location", "sortAt"), Index("subscriptionId", "sortAt"), Index("progressAt")],
)
data class Document(
    @PrimaryKey val id: String,
    val kind: DocumentKind,
    val source: DocumentSource,
    val subscriptionId: String? = null,
    val url: String? = null,
    val title: String,
    val author: String? = null,
    val siteName: String? = null,
    val imageUrl: String? = null,
    val excerpt: String,
    val wordCount: Long,
    val publishedAt: Long? = null,
    val contentId: Long,
    val contentState: ContentState,
    val location: Location,
    val seen: Boolean,
    val progress: Double,
    val tags: List<String>,
    val sortAt: Long,
    val progressAt: Long? = null,
    val readingPosition: ReadingPosition? = null,
)

/** `start` and `end` count UTF-16 units of the canonical text, as `String` indices do. */
@Serializable
data class Anchor(
    val contentId: Long,
    val start: Int,
    val end: Int,
    val prefix: String,
    val suffix: String,
)

/** Only the scheduling fields are needed to choose today's passages. */
interface ReviewEntry {
    val id: String
    val documentId: String
    val highlightedAt: Long
    val reviewedAt: Long?
    val reviewIntervalDays: Int?
}

@Serializable
@Entity(tableName = "highlights", indices = [Index("documentId"), Index("highlightedAt")])
data class Highlight(
    @PrimaryKey override val id: String,
    override val documentId: String,
    val source: String,
    val quote: String,
    val note: String,
    val color: Ink,
    val tags: List<String>,
    val anchor: Anchor? = null,
    val position: Long? = null,
    override val highlightedAt: Long,
    /** When the person last looked at it in a review. */
    override val reviewedAt: Long? = null,
    override val reviewIntervalDays: Int? = null,
) : ReviewEntry

@Serializable
@Entity(tableName = "subscriptions")
data class Subscription(
    @PrimaryKey val id: String,
    val kind: SubscriptionKind,
    val feedUrl: String,
    val siteUrl: String? = null,
    val title: String,
    val folder: String? = null,
    val problem: String? = null,
    val createdAt: Long,
)

@Serializable
sealed interface Change {
    @Serializable
    @SerialName("document")
    data class Doc(val document: Document) : Change

    @Serializable
    @SerialName("highlight")
    data class Mark(val highlight: Highlight) : Change

    @Serializable
    @SerialName("subscription")
    data class Feed(val subscription: Subscription) : Change

    @Serializable
    @SerialName("document_deleted")
    data class DocGone(val id: String) : Change

    @Serializable
    @SerialName("highlight_deleted")
    data class MarkGone(val id: String) : Change

    @Serializable
    @SerialName("subscription_deleted")
    data class FeedGone(val id: String) : Change
}

/** The changes stay raw, so one that this version cannot read does not take the page with it. */
@Serializable
data class SyncPage(val changes: List<JsonElement>, val cursor: Long, val hasMore: Boolean)

@Serializable
data class User(val id: String, val username: String, val isAdmin: Boolean)

@Serializable
data class Status(val version: String, val setupRequired: Boolean)

@Serializable
data class DocumentContent(val documentId: String, val contentId: Long, val html: String)

@Serializable
data class PdfImage(val imageUrl: String)

@Serializable
data class DocumentPages(val documentId: String, val contentId: Long, val pages: List<PdfImage>)

@Serializable
data class HighlightPage(val highlights: List<Highlight>, val next: String? = null)

@Serializable
data class FeedCandidate(val feedUrl: String, val title: String)

@Serializable
data class OpmlResult(val added: Long, val alreadyFollowed: Long, val rejected: List<String>)

@Serializable
data class ApiToken(val id: String, val name: String, val createdAt: Long, val lastUsedAt: Long? = null)

@Serializable
class CreatedToken(val id: String, val name: String, val createdAt: Long, val secret: String)

@Serializable
class Invite(val code: String, val expiresAt: Long)

@Serializable
data class SnippetPart(val text: String, val matched: Boolean)

@Serializable
sealed interface SearchHit {
    val snippet: List<SnippetPart>

    @Serializable
    @SerialName("document")
    data class Doc(val document: Document, override val snippet: List<SnippetPart>) : SearchHit

    @Serializable
    @SerialName("highlight")
    data class Mark(
        val highlight: Highlight,
        val documentTitle: String,
        override val snippet: List<SnippetPart>,
    ) : SearchHit
}

@Serializable
data class SearchResults(val hits: List<SearchHit>)

@Serializable
class Login(val username: String, val password: String)

@Serializable
class Setup(val setupToken: String, val username: String, val password: String)

@Serializable
class AcceptInvite(val code: String, val username: String, val password: String)

@Serializable
class ChangePassword(val currentPassword: String, val newPassword: String)

@Serializable
data class CreateToken(val name: String)

@Serializable
data class Discover(val url: String)

@Serializable
data class SaveDocument(
    val url: String,
    val at: Long,
    val title: String? = null,
    val location: Location? = null,
    val tags: List<String>? = null,
)

/** Gives the server a book from Kindle that it lost, or what it lost of one. */
@Serializable
data class ReturnBook(val title: String, val at: Long, val author: String? = null, val tags: List<String>? = null)

@Serializable
data class TagEdit(val id: String, val before: List<String>)

@Serializable
data class PatchDocument(
    val at: Long,
    val location: Location? = null,
    val seen: Boolean? = null,
    val progress: Double? = null,
    val tags: List<String>? = null,
    val tagEdit: TagEdit? = null,
    val readingPosition: ReadingPosition? = null,
)

@Serializable
data class MarkSeen(val ids: List<String>, val seen: Boolean, val at: Long)

@Serializable
data class CreateHighlight(
    val documentId: String,
    val quote: String,
    val at: Long,
    val anchor: Anchor? = null,
    val color: Ink? = null,
    val note: String? = null,
    val tags: List<String>? = null,
)

@Serializable
data class PatchHighlight(
    val at: Long,
    val color: Ink? = null,
    val note: String? = null,
    val noteWas: String? = null,
    val tags: List<String>? = null,
    val reviewedAt: Long? = null,
    val tagEdit: TagEdit? = null,
    val reviewIntervalDays: Int? = null,
)

@Serializable
data class Subscribe(val feedUrl: String, val title: String? = null, val folder: String? = null)

@Serializable
data class PatchSubscription(val title: String? = null, val folder: String? = null)
