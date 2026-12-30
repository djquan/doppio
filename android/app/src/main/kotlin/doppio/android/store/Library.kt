package doppio.android.store

import android.content.Context
import androidx.room3.ColumnInfo
import androidx.room3.ColumnTypeConverter
import androidx.room3.ColumnTypeConverters
import androidx.room3.Dao
import androidx.room3.Database
import androidx.room3.Entity
import androidx.room3.ForeignKey
import androidx.room3.Insert
import androidx.room3.OnConflictStrategy
import androidx.room3.PrimaryKey
import androidx.room3.Query
import androidx.room3.Room
import androidx.room3.RoomDatabase
import androidx.room3.Transaction
import androidx.room3.Upsert
import androidx.room3.migration.Migration
import androidx.room3.withReadTransaction
import androidx.room3.withWriteTransaction
import androidx.sqlite.SQLiteConnection
import androidx.sqlite.driver.AndroidSQLiteDriver
import androidx.sqlite.execSQL
import doppio.android.api.Anchor
import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.Highlight
import doppio.android.api.Location
import doppio.android.api.ReadingPosition
import doppio.android.api.Subscription
import doppio.android.api.WireJson
import doppio.android.sync.Op
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow

enum class IfDeleted { STAYS, RETURNS }

@Entity(tableName = "outbox")
data class OutboxEntry(
    @PrimaryKey(autoGenerate = true) val seq: Long = 0,
    val op: Op,
    /** Raised when a later edit is folded into this entry, so a send under way does not delete it. */
    val rev: Int = 0,
    val queuedAt: Long,
    /**
     * Set when this makes a highlight that the server had before, in case it answers that the
     * highlight was deleted. `STAYS` accepts that. `RETURNS` makes it under a new id, because a note
     * was typed since.
     */
    val ifDeleted: IfDeleted? = null,
)

/** An article text kept on this device. The text itself is a file, see `Texts`. */
@Entity(tableName = "content")
data class Content(
    @PrimaryKey val documentId: String,
    val contentId: Long,
    val images: List<String>,
    val openedAt: Long,
)

@Entity(tableName = "meta")
data class Meta(@PrimaryKey val name: String, val value: String)

data class OfflineArticle(val id: String, val contentId: Long)

data class HighlightOwner(val id: String, val documentId: String)

/** Match Document.inProgress in automatic downloads and Continue reading. */
private const val IN_PROGRESS = """d.progress > 0 AND (
    (d.kind = 'ARTICLE' AND d.progress < 0.97 AND (d.progress > 0.02 OR d.readingPosition IS NOT NULL))
    OR (d.kind != 'ARTICLE' AND d.progress < 1)
)"""

data class UnfinishedArticle(val id: String, val contentId: Long, val title: String, val progress: Double, val scanPages: Int?)

data class DownloadedArticle(
    val id: String,
    val contentId: Long,
    val title: String,
    val tags: List<String>,
    val author: String?,
    val siteName: String?,
    val url: String?,
    val subscriptionId: String?,
)

@Entity(tableName = "pins")
data class Pin(@PrimaryKey val id: String, @ColumnInfo(defaultValue = "0") val pages: Boolean = false)

data class PinnedArticle(val id: String, val title: String, val contentId: Long, val pages: Boolean, val scan: Boolean)

data class PinStatus(val pinned: Boolean, val pages: Boolean)

/** One row per page keeps even a long scan under Android's per-row read limit. */
@Entity(
    tableName = "pdf_pages",
    primaryKeys = ["documentId", "number"],
    foreignKeys = [ForeignKey(entity = Document::class, parentColumns = ["id"], childColumns = ["documentId"], onDelete = ForeignKey.CASCADE)],
)
data class PdfPage(val documentId: String, val number: Int, val contentId: Long, val imageUrl: String)

@Dao
interface Pins {
    @Upsert suspend fun put(pin: Pin)

    @Insert(onConflict = OnConflictStrategy.IGNORE) suspend fun addTextPins(pins: List<Pin>)

    @Query("DELETE FROM pins WHERE id IN (:ids)")
    suspend fun removePins(ids: Collection<String>)

    @Transaction
    suspend fun delete(ids: Collection<String>) {
        clearPages(ids)
        removePins(ids)
    }

    @Query("SELECT id FROM pins")
    suspend fun ids(): List<String>

    @Query("SELECT id FROM pins")
    fun watchIds(): Flow<List<String>>

    @Query("SELECT EXISTS(SELECT 1 FROM pins WHERE id = :id) AS pinned, EXISTS(SELECT 1 FROM pins WHERE id = :id AND pages) AS pages")
    fun watch(id: String): Flow<PinStatus>

    @Query("SELECT EXISTS(SELECT 1 FROM pins WHERE id = :id AND pages)")
    suspend fun includesPages(id: String): Boolean

    @Query("SELECT imageUrl FROM pdf_pages WHERE documentId = :id AND contentId = :contentId ORDER BY number")
    suspend fun pageImages(id: String, contentId: Long): List<String>

    @Query("SELECT imageUrl FROM pdf_pages WHERE documentId = :id AND number = :page AND contentId = :contentId")
    suspend fun pageImage(id: String, contentId: Long, page: Int): String?

    @Query("DELETE FROM pdf_pages WHERE documentId IN (:ids)")
    suspend fun clearPages(ids: Collection<String>)

    @Query("DELETE FROM pdf_pages WHERE documentId NOT IN (:recent) AND documentId NOT IN (SELECT id FROM pins WHERE pages)")
    suspend fun forgetOtherPages(recent: List<String>)

    @Upsert suspend fun putPages(rows: List<PdfPage>)

    @Query(
        """SELECT d.id, d.contentId FROM documents d JOIN pins p USING(id)
           WHERE p.pages AND d.kind = 'PDF' AND d.contentState = 'READY'
           AND NOT EXISTS(SELECT 1 FROM pdf_pages WHERE documentId = d.id AND contentId = d.contentId)""",
    )
    suspend fun missingPages(): List<OfflineArticle>

    @Query("SELECT * FROM pdf_pages WHERE documentId IN (SELECT id FROM pins WHERE pages) ORDER BY documentId, number")
    suspend fun pinnedPages(): List<PdfPage>

    @Query("SELECT c.* FROM pins p JOIN content c ON p.id = c.documentId WHERE NOT p.pages")
    suspend fun texts(): List<Content>

    @Query("INSERT OR IGNORE INTO pins (id, pages) SELECT :real, pages FROM pins WHERE id = :temporary")
    suspend fun adopt(temporary: String, real: String)

    @Query("SELECT id, contentId FROM documents JOIN pins USING(id) WHERE contentState != 'NONE' ORDER BY id")
    suspend fun wanted(): List<OfflineArticle>

    @Query(
        """SELECT d.id, d.title, d.contentId, p.pages, (d.kind = 'PDF' AND d.wordCount = 0) AS scan
           FROM documents d JOIN pins p USING(id) ORDER BY title, id""",
    )
    fun watchAll(): Flow<List<PinnedArticle>>

    @Query(
        """SELECT d.id, d.title, d.contentId, p.pages, (d.kind = 'PDF' AND d.wordCount = 0) AS scan
           FROM pins p JOIN documents d ON d.id = p.id
           JOIN content c ON c.documentId = d.id AND c.contentId = d.contentId
           ORDER BY d.title COLLATE NOCASE, d.id""",
    )
    fun downloaded(): Flow<List<PinnedArticle>>
}

data class SavedAddress(val url: String, val location: Location)

data class SeenCount(val location: Location, val subscriptionId: String?, val unseen: Int)

class Converters {
    @ColumnTypeConverter fun tags(value: List<String>): String = WireJson.encodeToString(value)
    @ColumnTypeConverter fun tags(value: String): List<String> = WireJson.decodeFromString(value)
    @ColumnTypeConverter fun anchor(value: Anchor?): String? = value?.let { WireJson.encodeToString(it) }
    @ColumnTypeConverter fun anchor(value: String?): Anchor? = value?.let { WireJson.decodeFromString(it) }
    @ColumnTypeConverter fun position(value: ReadingPosition?): String? = value?.let { WireJson.encodeToString(it) }
    @ColumnTypeConverter fun position(value: String?): ReadingPosition? = value?.let { WireJson.decodeFromString(it) }
    @ColumnTypeConverter fun op(value: Op): String = WireJson.encodeToString(Op.serializer(), value)
    @ColumnTypeConverter fun op(value: String): Op = WireJson.decodeFromString(Op.serializer(), value)
}

@Dao
interface Documents {
    /** A book from Kindle has nothing to read, so it is in none of the lists. */
    @Query("SELECT * FROM documents WHERE location = :location AND source != 'KINDLE' ORDER BY sortAt DESC, id DESC")
    fun at(location: Location): Flow<List<Document>>

    @Query("SELECT * FROM documents WHERE id = :id")
    fun watch(id: String): Flow<Document?>

    @Query("SELECT * FROM documents WHERE id = :id")
    suspend fun get(id: String): Document?

    @Query("SELECT * FROM documents WHERE id IN (:ids)")
    suspend fun get(ids: Collection<String>): List<Document>

    @Query("SELECT COUNT(*) FROM documents WHERE id IN (:ids) AND contentState != 'NONE'")
    suspend fun pinnable(ids: List<String>): Int

    @Query("SELECT * FROM documents WHERE id IN (:ids)")
    fun watch(ids: Collection<String>): Flow<List<Document>>

    @Query("SELECT * FROM documents")
    suspend fun all(): List<Document>

    @Query("SELECT * FROM documents WHERE id > :after ORDER BY id LIMIT :limit")
    suspend fun pageAfter(after: String, limit: Int): List<Document>

    @Query(
        """SELECT id, contentId FROM documents
           WHERE location = :location AND contentState != 'NONE' AND (location != 'FEED' OR NOT seen)
           AND NOT EXISTS (SELECT 1 FROM pins WHERE pins.id = documents.id)
           ORDER BY sortAt DESC, id DESC LIMIT :limit""",
    )
    suspend fun offlineAt(location: Location, limit: Int): List<OfflineArticle>

    @Query(
        """SELECT * FROM documents d
           WHERE progressAt > 0 AND $IN_PROGRESS AND contentState != 'NONE'
           ORDER BY progressAt DESC, id ASC LIMIT 5""",
    )
    suspend fun recentReading(): List<Document>

    @Query("SELECT id FROM documents")
    suspend fun ids(): List<String>

    @Query("SELECT url, location FROM documents WHERE url IS NOT NULL")
    suspend fun addresses(): List<SavedAddress>

    @Query(
        """SELECT location, subscriptionId, COUNT(*) AS unseen FROM documents
           WHERE NOT seen AND contentState != 'NONE' GROUP BY location, subscriptionId""",
    )
    fun unseen(): Flow<List<SeenCount>>

    @Query("SELECT tags FROM documents WHERE tags != '[]'")
    fun tagLists(): Flow<List<String>>

    @Upsert suspend fun put(rows: Collection<Document>)

    @Query("DELETE FROM documents WHERE id IN (:ids)")
    suspend fun delete(ids: Collection<String>)
}

@Dao
interface Highlights {
    @Query("SELECT EXISTS(SELECT 1 FROM highlights WHERE documentId = :documentId)")
    fun hasAny(documentId: String): Flow<Boolean>

    @Query("SELECT * FROM highlights WHERE documentId = :documentId ORDER BY highlightedAt, id")
    fun of(documentId: String): Flow<List<Highlight>>

    @Query("SELECT * FROM highlights ORDER BY highlightedAt DESC, id DESC")
    suspend fun newestFirst(): List<Highlight>

    @Query("SELECT id, documentId, highlightedAt, reviewedAt, reviewIntervalDays FROM highlights")
    suspend fun reviewTimes(): List<ReviewTime>

    @Query("SELECT tags FROM highlights WHERE tags != '[]'")
    fun tagLists(): Flow<List<String>>

    @Query("SELECT * FROM highlights WHERE id = :id")
    fun watch(id: String): Flow<Highlight?>

    @Query("SELECT * FROM highlights WHERE id = :id")
    suspend fun get(id: String): Highlight?

    @Query("SELECT * FROM highlights WHERE id IN (:ids)")
    suspend fun get(ids: Collection<String>): List<Highlight>

    @Query("SELECT * FROM highlights WHERE documentId IN (:documentIds)")
    suspend fun onDocuments(documentIds: Collection<String>): List<Highlight>

    @Query("SELECT EXISTS (SELECT 1 FROM highlights WHERE documentId = :documentId)")
    suspend fun anyOn(documentId: String): Boolean

    @Query("SELECT * FROM highlights")
    suspend fun all(): List<Highlight>

    @Query("SELECT id, documentId FROM highlights")
    suspend fun owners(): List<HighlightOwner>

    @Query("SELECT * FROM highlights WHERE id > :after ORDER BY id LIMIT :limit")
    suspend fun pageAfter(after: String, limit: Int): List<Highlight>

    @Upsert suspend fun put(rows: Collection<Highlight>)

    @Query("DELETE FROM highlights WHERE id IN (:ids)")
    suspend fun delete(ids: Collection<String>)
}

@Dao
interface Subscriptions {
    @Query("SELECT * FROM subscriptions")
    fun watch(): Flow<List<Subscription>>

    @Query("SELECT * FROM subscriptions WHERE id IN (:ids)")
    suspend fun get(ids: Collection<String>): List<Subscription>

    @Query("SELECT id FROM subscriptions")
    suspend fun ids(): List<String>

    @Upsert suspend fun put(rows: Collection<Subscription>)

    @Query("DELETE FROM subscriptions WHERE id IN (:ids)")
    suspend fun delete(ids: Collection<String>)
}

@Dao
interface Contents {
    @Query("SELECT * FROM content WHERE documentId = :documentId")
    suspend fun get(documentId: String): Content?

    @Query("SELECT * FROM content")
    suspend fun all(): List<Content>

    @Query("SELECT documentId AS id, contentId FROM content")
    fun watch(): Flow<List<OfflineArticle>>

    @Query(
        """SELECT d.id, c.contentId, d.title, d.progress,
                  CASE WHEN d.kind = 'PDF' AND d.wordCount = 0 THEN
                      (SELECT COUNT(*) FROM pdf_pages p WHERE p.documentId = d.id AND p.contentId = d.contentId)
                  END AS scanPages
           FROM content c JOIN documents d ON d.id = c.documentId
           WHERE (c.openedAt > 0 OR d.progressAt > 0) AND $IN_PROGRESS
           AND d.contentId = c.contentId AND d.contentState != 'NONE'
           ORDER BY d.progressAt DESC, CASE WHEN d.progressAt IS NULL THEN c.openedAt END DESC, d.id ASC LIMIT 5""",
    )
    fun unfinished(): Flow<List<UnfinishedArticle>>

    @Query(
        """SELECT d.id, c.contentId, d.title, d.tags, d.author, d.siteName, d.url, d.subscriptionId
           FROM content c JOIN documents d ON d.id = c.documentId
           WHERE d.id != :id AND d.source != 'KINDLE' AND (d.kind != 'PDF' OR d.wordCount > 0)
           ORDER BY d.sortAt DESC, d.id DESC""",
    )
    fun otherDownloads(id: String): Flow<List<DownloadedArticle>>

    @Query("SELECT COUNT(*) FROM content")
    suspend fun count(): Int

    @Upsert suspend fun put(row: Content)

    @Query("UPDATE content SET openedAt = :at WHERE documentId = :documentId")
    suspend fun opened(documentId: String, at: Long)

    @Query("DELETE FROM content WHERE documentId IN (:documentIds) AND openedAt <= :since")
    suspend fun deleteUnopenedSince(documentIds: Collection<String>, since: Long)

    @Query("DELETE FROM content WHERE documentId IN (:documentIds)")
    suspend fun delete(documentIds: Collection<String>)
}

data class QueuedRevision(val seq: Long, val rev: Int)

@Dao
interface Outbox {
    @Query("SELECT seq, rev FROM outbox")
    suspend fun revisions(): List<QueuedRevision>

    @Query("SELECT * FROM outbox ORDER BY seq")
    suspend fun all(): List<OutboxEntry>

    @Query("SELECT * FROM outbox ORDER BY seq LIMIT 1")
    suspend fun first(): OutboxEntry?

    @Query("SELECT * FROM outbox ORDER BY seq DESC LIMIT 1")
    suspend fun last(): OutboxEntry?

    @Query("SELECT * FROM outbox WHERE seq = :seq")
    suspend fun get(seq: Long): OutboxEntry?

    @Query("SELECT COUNT(*) FROM outbox")
    fun count(): Flow<Int>

    @Upsert suspend fun put(entry: OutboxEntry)

    @Query("DELETE FROM outbox WHERE seq = :seq")
    suspend fun delete(seq: Long)
}

@Dao
interface Metas {
    @Query("SELECT value FROM meta WHERE name = :name")
    suspend fun get(name: String): String?

    @Query("SELECT * FROM meta WHERE name IN (:names)")
    suspend fun get(names: List<String>): List<Meta>

    @Query("SELECT value FROM meta WHERE name = :name")
    fun watch(name: String): Flow<String?>

    /** Rows whose names match, in the order of their names. */
    @Query("SELECT * FROM meta WHERE name LIKE :pattern ORDER BY name")
    fun like(pattern: String): Flow<List<Meta>>

    @Query("SELECT name FROM meta WHERE name LIKE :pattern")
    suspend fun namesLike(pattern: String): List<String>

    @Query("SELECT value FROM meta WHERE name LIKE :pattern")
    suspend fun valuesLike(pattern: String): List<String>

    @Query("SELECT EXISTS(SELECT 1 FROM meta WHERE name LIKE :pattern)")
    fun hasLike(pattern: String): Flow<Boolean>

    @Upsert suspend fun put(row: Meta)

    @Query("DELETE FROM meta WHERE name = :name")
    suspend fun delete(name: String)
}

/** Highlights know when they were last looked at. */
private val REVIEWS = object : Migration(1, 2) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.execSQL("ALTER TABLE highlights ADD COLUMN reviewedAt INTEGER")
        connection.readAgain()
    }
}

/** Two layouts shipped as version 1. The earlier one predates subscription kinds. */
private val SUBSCRIPTION_KINDS = object : Migration(2, 3) {
    override suspend fun migrate(connection: SQLiteConnection) {
        val hasKind = connection.prepare("SELECT 1 FROM pragma_table_info('subscriptions') WHERE name = 'kind'").use { it.step() }
        if (!hasKind) {
            connection.execSQL("ALTER TABLE subscriptions ADD COLUMN kind TEXT NOT NULL DEFAULT 'FEED'")
            connection.execSQL("UPDATE subscriptions SET kind = 'NEWSLETTER' WHERE feedUrl LIKE 'mail:%'")
        }
        connection.readAgain()
    }
}

/** New tag patches carry the list that the person edited. Keep older outbox rows intact. */
private val TAG_EDITS = object : Migration(3, 4) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.readAgain()
    }
}

private val OFFLINE_PINS = object : Migration(4, 5) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.execSQL("CREATE TABLE pins (id TEXT NOT NULL PRIMARY KEY)")
        connection.readAgain()
    }
}

private val READING_POSITIONS = object : Migration(5, 6) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.execSQL("ALTER TABLE documents ADD COLUMN progressAt INTEGER")
        connection.execSQL("ALTER TABLE documents ADD COLUMN readingPosition TEXT")
        connection.execSQL("CREATE INDEX index_documents_progressAt ON documents(progressAt)")
        connection.readAgain()
    }
}

private val PDF_PINS = object : Migration(6, 7) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.execSQL("ALTER TABLE pins ADD COLUMN pages INTEGER NOT NULL DEFAULT 0")
        connection.execSQL(
            """CREATE TABLE pdf_pages (
                documentId TEXT NOT NULL, number INTEGER NOT NULL, contentId INTEGER NOT NULL, imageUrl TEXT NOT NULL,
                PRIMARY KEY(documentId, number), FOREIGN KEY(documentId) REFERENCES pins(id) ON DELETE CASCADE
            )""",
        )
        connection.readAgain()
    }
}

private val REVIEW_INTERVALS = object : Migration(7, 8) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.execSQL("ALTER TABLE highlights ADD COLUMN reviewIntervalDays INTEGER")
        connection.readAgain()
    }
}

/** A recent scan can have a saved page list even when the whole PDF is not pinned. */
private val SCAN_PAGES = object : Migration(8, 9) {
    override suspend fun migrate(connection: SQLiteConnection) {
        connection.execSQL("ALTER TABLE pdf_pages RENAME TO pinned_pages")
        connection.execSQL(
            """CREATE TABLE pdf_pages (
                documentId TEXT NOT NULL, number INTEGER NOT NULL, contentId INTEGER NOT NULL, imageUrl TEXT NOT NULL,
                PRIMARY KEY(documentId, number), FOREIGN KEY(documentId) REFERENCES documents(id) ON DELETE CASCADE
            )""",
        )
        connection.execSQL("INSERT INTO pdf_pages SELECT * FROM pinned_pages WHERE documentId IN (SELECT id FROM documents)")
        connection.execSQL("DROP TABLE pinned_pages")
        connection.readAgain()
    }
}

private fun SQLiteConnection.readAgain() = execSQL("UPDATE meta SET value = '0' WHERE name = '${Library.CURSOR}'")

/**
 * One signed-in person's copy of the library.
 *
 * Raise the version when a table changes, and also when the app starts to use a field or a kind of
 * change that the last version passed over. Every migration ends with `readAgain`, which makes the
 * app ask for the whole library again.
 */
@Database(
    entities = [Document::class, Highlight::class, Subscription::class, Content::class, Pin::class, PdfPage::class, OutboxEntry::class, Meta::class],
    version = 9,
)
@ColumnTypeConverters(Converters::class)
abstract class Library : RoomDatabase() {
    abstract fun documents(): Documents
    abstract fun highlights(): Highlights
    abstract fun subscriptions(): Subscriptions
    abstract fun contents(): Contents
    abstract fun pins(): Pins
    abstract fun outbox(): Outbox
    abstract fun meta(): Metas

    @Volatile internal var signedOut = false
        private set

    /** The final sign-out check takes the same writer as edits, including sync recovery. */
    internal suspend fun <T> edit(block: suspend () -> T): T = withWriteTransaction {
        if (signedOut) throw CancellationException("Signed out")
        block()
    }

    /** Called with the writer and draft lock held, after recording deletion on disk. */
    internal fun stopEditing() {
        signedOut = true
    }

    companion object {
        const val CURSOR = "cursor"
        /** Rows whose request was dropped or may have lost, to be read again. */
        const val REFETCH = "refetch"
        /** Set while the library is read again from a server that came back from an older backup. */
        const val RESTORED = "restored"
        /** Starts the names of rows that hold what the person has yet to hear. */
        const val NOTICE = "notice:"
        const val RECOVERED = "recovered:"

        private fun nameFor(userId: String) = "doppio-$userId.db"

        fun open(context: Context, userId: String): Library =
            Room.databaseBuilder<Library>(context, context.getDatabasePath(nameFor(userId)).path)
                .setDriver(AndroidSQLiteDriver())
                .addCallback(object : RoomDatabase.Callback() {
                    override suspend fun onOpen(connection: SQLiteConnection) {
                        // WAL's normal setting can lose an acknowledged outbox write on power loss.
                        connection.execSQL("PRAGMA synchronous = FULL")
                    }
                })
                .addMigrations(REVIEWS, SUBSCRIPTION_KINDS, TAG_EDITS, OFFLINE_PINS, READING_POSITIONS, PDF_PINS, REVIEW_INTERVALS, SCAN_PAGES)
                .setQueryCoroutineContext(Dispatchers.IO)
                .build()

        fun delete(context: Context, userId: String) {
            context.deleteDatabase(nameFor(userId))
        }
    }
}

data class OfflineSelection(val documents: List<OfflineArticle>, val scans: List<Document>)

/** Read only enough rows to fill the offline budget, in the same order as the lists on screen. */
suspend fun Library.wantedOffline(budget: Int): OfflineSelection = withReadTransaction {
    val pinned = pins().wanted()
    if (budget <= 0) return@withReadTransaction OfflineSelection(pinned, emptyList())
    val reading = documents().recentReading()
    val recent = reading.map { OfflineArticle(it.id, it.contentId) }.filterNot { it in pinned }.take(budget)
    val wanted = pinned + buildList {
        addAll(recent)
        for (location in listOf(Location.LATER, Location.INBOX, Location.FEED)) {
            if (size >= budget) break
            val left = budget - size
            addAll(documents().offlineAt(location, left + recent.size).filterNot { it in recent }.take(left))
        }
    }
    val scans = reading.filter { it.kind == DocumentKind.PDF && it.wordCount == 0L && OfflineArticle(it.id, it.contentId) in wanted }
    OfflineSelection(wanted, scans)
}

private const val REPLACED = "replaced:"
private fun replacedBy(id: String) = REPLACED + id

/** A save or a follow that finds the row already there gets another id. This is that id, or the same one. */
suspend fun Library.currentId(id: String): String {
    var current = id
    while (true) current = meta().get(replacedBy(current)) ?: return current
}

/** Most articles missing from an open list have simply moved. Follow chains only for actual replacements. */
internal suspend fun Library.replacements(ids: List<String>): Map<String, String> {
    if (ids.isEmpty()) return emptyMap()
    if (ids.size == 1) {
        val id = ids.single()
        val now = currentId(id)
        return if (now == id) emptyMap() else mapOf(id to now)
    }
    return withReadTransaction {
        buildMap {
            for (chunk in ids.chunked(500)) {
                for ((key, target) in meta().get(chunk.map(::replacedBy))) {
                    put(key.removePrefix(REPLACED), currentId(target))
                }
            }
        }
    }
}

suspend fun Library.replace(old: String, new: String) {
    meta().put(Meta(replacedBy(old), new))
    meta().delete(replacedBy(new))
}
