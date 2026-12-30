//! The wire types of `/api/v1`. `openapi.json` is generated from this file.
//!
//! Times are Unix milliseconds. Ids are UUIDv7 made by whoever creates the row.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

pub type Millis = i64;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ErrorDetail {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The body or a parameter is malformed. Sending it again will not help.
    Invalid,
    Unauthorized,
    /// Signed in, but the action needs the admin or a token that may write, or a cookie request
    /// came from another site.
    Forbidden,
    NotFound,
    /// The id or name is taken by something else.
    Conflict,
    /// The sync cursor is ahead of the server. Start again from 0.
    CursorGone,
    TooLarge,
    RateLimited,
    /// A site this request depends on failed.
    Upstream,
    Internal,
}

// Accounts

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Status {
    pub version: String,
    pub setup_required: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub is_admin: bool,
    /// Whether the bearer token used for GET /me is read-only. Absent for cookie sessions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_read_only: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SetupRequest {
    pub setup_token: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct Invite {
    /// Shown once.
    pub code: String,
    pub expires_at: Millis,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AcceptInviteRequest {
    pub code: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    /// It can read everything and change nothing.
    pub read_only: bool,
    pub created_at: Millis,
    pub last_used_at: Option<Millis>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateTokenRequest {
    pub name: String,
    /// Full access if absent.
    pub read_only: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreatedToken {
    #[serde(flatten)]
    pub token: ApiToken,
    /// Shown once.
    pub secret: String,
}

// Documents

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentKind {
    Article,
    Book,
    /// It has pages. `GET /documents/{id}/pages` has them.
    Pdf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentSource {
    Feed,
    Saved,
    /// A Kindle book, known through its highlights.
    Kindle,
    /// A PDF or EPUB that the person sent.
    File,
    /// A mail from the person's mailbox.
    Newsletter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    Feed,
    Inbox,
    Later,
    Archive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContentState {
    /// The page is still to be fetched. A teaser may already be readable.
    Pending,
    Ready,
    /// The page could not be fetched. Whatever the feed sent is readable.
    Failed,
    /// There never was a body, as with a Kindle book.
    None,
}

/// A place in one immutable copy of the article, independent of the screen layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ReadingPosition {
    pub content_id: i64,
    /// UTF-16 code units from the beginning of the canonical text.
    pub offset: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Document {
    pub id: Uuid,
    pub kind: DocumentKind,
    pub source: DocumentSource,
    pub subscription_id: Option<Uuid>,
    pub url: Option<String>,
    pub title: String,
    pub author: Option<String>,
    pub site_name: Option<String>,
    /// A path on this server.
    pub image_url: Option<String>,
    pub excerpt: String,
    pub word_count: i64,
    pub published_at: Option<Millis>,
    /// Changes when the body is replaced, so a client knows its copy is old.
    pub content_id: i64,
    pub content_state: ContentState,
    pub location: Location,
    pub seen: bool,
    /// From 0 to 1.
    pub progress: f64,
    /// Time of the last accepted progress update. Omitted at zero progress.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_at: Option<Millis>,
    /// The last reading position when it belongs to the current text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading_position: Option<ReadingPosition>,
    pub tags: Vec<String>,
    pub sort_at: Millis,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DocumentsQuery {
    pub location: Option<Location>,
    pub subscription_id: Option<Uuid>,
    pub source: Option<DocumentSource>,
    pub tag: Option<String>,
    pub seen: Option<bool>,
    /// From 1 to 200. Defaults to 50.
    pub limit: Option<u32>,
    /// The `next` of the previous page.
    pub before: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DocumentPage {
    pub documents: Vec<Document>,
    /// Pass as `before` for the next page.
    pub next: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SaveDocumentRequest {
    pub url: String,
    /// The page as the client sees it. The server then does not fetch it. It also takes the place
    /// of a copy that the server fetched, unless a highlight is in that copy.
    pub html: Option<String>,
    /// With `html`: also take the place of a page that a client sent before. The answer is a
    /// conflict, and nothing changes, when a highlight is in the copy that is here.
    pub replace: Option<bool>,
    pub title: Option<String>,
    /// Defaults to `inbox`.
    pub location: Option<Location>,
    pub tags: Option<Vec<String>>,
    /// When the person saved it.
    pub at: Millis,
}

/// Identify a change to the tags a person saw. Reuse this id only to retry the same edit.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TagEdit {
    /// A fresh UUIDv7, stable across retries.
    pub id: Uuid,
    /// The tags shown when editing began.
    pub before: Vec<String>,
}

/// Absent fields stay as they are.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PatchDocumentRequest {
    pub location: Option<Location>,
    pub seen: Option<bool>,
    pub progress: Option<f64>,
    /// Send with progress. A different content_id leaves both fields unchanged.
    /// Precise article reads keep the latest position and the highest positive percentage.
    /// Sending progress alone clears the precise position and starts a new reading.
    pub reading_position: Option<ReadingPosition>,
    pub tags: Option<Vec<String>>,
    /// With `tags`, merge additions and removals into the current list. Omit for a clock-based replacement.
    pub tag_edit: Option<TagEdit>,
    /// When the person acted. A field changed later than this keeps its value.
    pub at: Millis,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MarkSeenRequest {
    /// At most 1000. Unknown ids are ignored.
    pub ids: Vec<Uuid>,
    /// `false` marks them unseen. Without it they are marked seen.
    pub seen: Option<bool>,
    pub at: Millis,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DocumentContent {
    pub document_id: Uuid,
    pub content_id: i64,
    /// Sanitized. Its `textContent` is the canonical text that anchors count into.
    pub html: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SaveFileQuery {
    /// What the file is called. It stands in for a title that the file does not have.
    pub name: Option<String>,
    /// Defaults to `inbox`.
    pub location: Option<Location>,
    /// When the person saved it.
    pub at: Millis,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DocumentPages {
    pub document_id: Uuid,
    /// The body that the lines count into.
    pub content_id: i64,
    pub pages: Vec<FilePage>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FilePage {
    /// In points. Only the shape matters.
    pub width: f64,
    pub height: f64,
    /// A path on this server.
    pub image_url: String,
    pub lines: Vec<PageLine>,
}

/// Where a line of the canonical text is on its page. The place is from 0 to 1, as a part of the
/// page's width and height.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PageLine {
    /// In UTF-16 units of the canonical text, like an anchor.
    pub start: usize,
    pub end: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

// Highlights

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HighlightColor {
    Yellow,
    Green,
    Blue,
    Pink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HighlightSource {
    Doppio,
    Kindle,
}

/// Offsets are UTF-16 code units into the canonical text of `content_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Anchor {
    pub content_id: i64,
    pub start: i64,
    pub end: i64,
    /// Up to 32 code units before the quote.
    pub prefix: String,
    /// Up to 32 code units after the quote.
    pub suffix: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Highlight {
    pub id: Uuid,
    pub document_id: Uuid,
    pub source: HighlightSource,
    pub quote: String,
    pub note: String,
    pub color: HighlightColor,
    pub tags: Vec<String>,
    pub anchor: Option<Anchor>,
    pub position: Option<i64>,
    pub highlighted_at: Millis,
    /// When the person last looked at it in a review.
    pub reviewed_at: Option<Millis>,
    /// Calendar days from the last review until this highlight is due again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_interval_days: Option<i64>,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HighlightsQuery {
    pub document_id: Option<Uuid>,
    pub tag: Option<String>,
    /// From 1 to 200. Defaults to 50.
    pub limit: Option<u32>,
    /// The `next` of the previous page.
    pub before: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct HighlightPage {
    pub highlights: Vec<Highlight>,
    /// Pass as `before` for the next page.
    pub next: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateHighlightRequest {
    pub document_id: Uuid,
    pub quote: String,
    pub anchor: Option<Anchor>,
    pub note: Option<String>,
    pub color: Option<HighlightColor>,
    pub tags: Option<Vec<String>>,
    /// When the person made it.
    pub at: Millis,
}

/// Absent fields stay as they are.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PatchHighlightRequest {
    pub note: Option<String>,
    /// The note this edit started from. If it changed meanwhile, both texts are kept.
    pub note_was: Option<String>,
    pub color: Option<HighlightColor>,
    pub tags: Option<Vec<String>>,
    /// With `tags`, merge additions and removals into the current list. Omit for a clock-based replacement.
    pub tag_edit: Option<TagEdit>,
    /// When the person looked at it in a review. The latest one is kept.
    pub reviewed_at: Option<Millis>,
    /// With reviewed_at, wait this many calendar days before showing it again.
    /// Omit on a new review to return to the regular rotation.
    #[schema(minimum = 1, maximum = 365)]
    pub review_interval_days: Option<i64>,
    /// When the person acted. A highlight edited later than this keeps its values.
    pub at: Millis,
}

// Kindle

/// A Kindle book this server has heard of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct KindleBook {
    pub asin: String,
    /// Null when the person deleted the book here. It then stays deleted, with whatever is
    /// highlighted in it later.
    pub document_id: Option<Uuid>,
    /// The `marker` of the last request that had one.
    pub marker: Option<String>,
    /// When that was.
    pub read_at: Option<Millis>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct KindleBooks {
    pub books: Vec<KindleBook>,
}

/// What a client read in a Kindle notebook. Whatever is left out stays as it is, so a book can come
/// in several requests, and a highlight that is gone from Kindle is kept.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SyncKindleBookRequest {
    pub title: String,
    pub author: Option<String>,
    /// The web address of the cover.
    pub cover_url: Option<String>,
    /// Sent once every highlight of the book is here, with this request or before it. The server
    /// only gives it back. A client uses it to see that the book has not changed since.
    pub marker: Option<String>,
    /// When the person last annotated the book. New highlights get this time, because Kindle tells
    /// none of their own.
    pub at: Millis,
    /// At most 200.
    pub highlights: Vec<KindleHighlight>,
}

/// A book that a device still has and this server does not, after an older backup was restored.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ReturnBookRequest {
    pub title: String,
    pub author: Option<String>,
    pub tags: Option<Vec<String>>,
    /// The `sort_at` of the book.
    pub at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KindleHighlight {
    /// What Kindle calls it. The same highlight has the same one every time.
    pub external_id: String,
    /// Empty for a note on its own, or when the publisher hides the text.
    pub quote: String,
    /// Whether the quote is cut short. It then does not replace a longer one.
    pub truncated: bool,
    /// An empty one changes nothing.
    pub note: String,
    pub color: Option<HighlightColor>,
    /// The Kindle location.
    pub position: Option<i64>,
    /// Where it starts in the book, finer than `position`. Orders highlights at one location.
    pub offset: i64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct KindleBookResult {
    /// Null when the person deleted the book here.
    pub document: Option<Document>,
    pub added: i64,
    pub updated: i64,
    pub unchanged: i64,
    /// Highlights that the person deleted here, which stay deleted.
    pub deleted: i64,
}

// Subscriptions

/// Applied once, when a new feed article or newsletter enters this library.
/// All supplied conditions must match. Text matches ignore case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedRule {
    pub subscription_id: Option<Uuid>,
    /// A phrase in the title or excerpt.
    pub phrase: Option<String>,
    /// Part of the author's name.
    pub author: Option<String>,
    /// Leave in Feed if omitted. The first matching destination wins.
    pub location: Option<Location>,
    pub mark_seen: bool,
    pub tag: Option<String>,
}

/// Use the version from the last read when saving. A new account has no version.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedRules {
    pub version: Option<Uuid>,
    pub rules: Vec<FeedRule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionKind {
    Feed,
    /// One sender in the person's mailbox. Unfollowing it mutes the sender.
    Newsletter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Subscription {
    pub id: Uuid,
    pub kind: SubscriptionKind,
    /// For a newsletter `mail:`, an id, `/` and the sender's address.
    pub feed_url: String,
    pub site_url: Option<String>,
    /// The person's own name for it, or else the feed's.
    pub title: String,
    pub folder: Option<String>,
    /// Why the last polls failed, once it is more than a blip.
    pub problem: Option<String>,
    pub created_at: Millis,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DiscoverRequest {
    /// A site or a feed.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FeedCandidate {
    pub feed_url: String,
    pub title: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SubscribeRequest {
    pub feed_url: String,
    pub title: Option<String>,
    pub folder: Option<String>,
}

/// Absent fields stay as they are. An empty string clears one.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PatchSubscriptionRequest {
    pub title: Option<String>,
    pub folder: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct OpmlResult {
    pub added: i64,
    pub already_followed: i64,
    /// Entries whose address is not a usable URL.
    pub rejected: Vec<String>,
}

// Newsletters

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MailboxState {
    Disconnected,
    /// A check is due or under way.
    Checking,
    Connected,
    /// The last check failed. It will be tried again.
    Retrying,
    /// Doppio will not try again until the person connects anew.
    Stopped,
}

/// Where the person's newsletters arrive. The password is never part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Mailbox {
    pub state: MailboxState,
    /// Absent, like the next three, while disconnected.
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub folder: Option<String>,
    pub last_checked_at: Option<Millis>,
    /// Why the last check failed, and what to do about it.
    pub problem: Option<String>,
    /// Senders the person stopped showing.
    pub muted: Vec<MutedSender>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MutedSender {
    pub address: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct ConnectMailboxRequest {
    /// The name of the IMAP server.
    pub host: String,
    /// Defaults to 993. The connection always uses TLS.
    pub port: Option<u16>,
    pub username: String,
    /// The stored one is used if this is absent and the host, port and username have not changed.
    pub password: Option<String>,
    /// Defaults to `INBOX`.
    pub folder: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UnmuteRequest {
    pub address: String,
}

// Sync

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SyncQuery {
    /// The `cursor` of the previous page. Defaults to 0, a full bootstrap.
    pub cursor: Option<i64>,
    /// For the pages of a full bootstrap after the first: the `rev` of the first one. Rows that
    /// were deleted before that are then left out.
    pub bootstrap_rev: Option<i64>,
    /// From 1 to 500. Defaults to 200.
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    Document { document: Document },
    Highlight { highlight: Highlight },
    Subscription { subscription: Subscription },
    DocumentDeleted { id: Uuid },
    HighlightDeleted { id: Uuid },
    SubscriptionDeleted { id: Uuid },
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SyncPage {
    pub changes: Vec<Change>,
    pub cursor: i64,
    /// Ask again at once.
    pub has_more: bool,
    /// The newest revision there was when this page was read.
    pub rev: i64,
}

// Search

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SearchHit {
    Document {
        document: Document,
        snippet: Vec<SnippetPart>,
    },
    Highlight {
        highlight: Highlight,
        document_title: String,
        snippet: Vec<SnippetPart>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SnippetPart {
    pub text: String,
    pub matched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    Articles,
    Highlights,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    /// Plain words. Every word must match, and the last one matches as a prefix.
    pub q: String,
    /// Search only articles or only highlights. Omit to search both.
    pub scope: Option<SearchScope>,
    /// From 1 to 50. Defaults to 20.
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SearchResults {
    /// Best match first.
    pub hits: Vec<SearchHit>,
}
