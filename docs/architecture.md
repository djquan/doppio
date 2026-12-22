# Doppio architecture

Doppio is a self-hosted reader and highlight manager for one household. It follows RSS feeds, saves web pages, keeps highlights, and works offline on a phone. One Rust process and one SQLite file serve everything.

This document is the contract. When code and document disagree, decide which is right and fix the other in the same change.

## Shape

```mermaid
flowchart LR
    subgraph Clients
        Web[Web app, installable]
        Later[Extension and apps, later]
    end
    subgraph doppio process
        API["/api/v1, described by openapi.json"]
        Work[Pollers and importers]
        Ingest[doppio-ingest: parse, extract, sanitize, anchor]
        Store[Store, one writer]
    end
    DB[(SQLite, WAL, FTS5)]
    Net((Feeds, pages, images, Readwise))
    Web <--> API
    Later <-.-> API
    API --> Store
    Work --> Ingest
    Work --> Store
    Work --> Net
    Store --> DB
```

| Part | Owns | Does not own |
| --- | --- | --- |
| `crates/doppio-ingest` | Feed parsing, feed discovery, article extraction, sanitizing, the canonical text, anchoring, OPML, Readwise JSON. Pure functions | Any IO |
| `crates/doppio-server` | The `doppio` binary: HTTP API, auth, store, fetching, polling, imports, the image proxy, serving the built web app | Parsing rules |
| `web` | The web app: local replica, outbox, sync engine, UI | Any rule the server does not also enforce |

The web app has no private endpoints. Anything it can do, an extension or app can do with an API token.

## Data rules

1. **Everything a person owns carries `user_id`, and every query on it filters by `user_id`.** A row that belongs to someone else is a 404, never a 403.
2. **Fetched feeds are shared, state is not.** `feeds` and `feed_entries` exist once per URL, so two people who follow a feed cost one poll. Each subscriber gets their own `documents` row pointing at the shared content. A page that someone saves gets its own content row and is never shared, because an extension may send a page only that person can see.
3. **Content is replaced, not edited.** A `contents` row never changes. A better extraction makes a new row and repoints the documents that have no highlights.
4. **A highlight always belongs to a document.** A Kindle book is a document of kind `book` without a body. There is one place to look for highlights, whatever their source.
5. **A highlight is never refused because of its anchor.** If the offsets do not match, the server searches for the quote. If that fails, it stores the highlight unanchored.

## Canonical text and anchors

The canonical text of a content row is every text node of its sanitized HTML, in document order, joined with nothing and with whitespace untouched. A browser gets the same string from `textContent` of the element it put the HTML in. The server computes it by parsing the exact HTML it stores, so that parser quirks (such as the newline dropped after `<pre>`) apply on both sides.

An anchor is `start` and `end` into that text, counted in **UTF-16 code units**, plus the quote and up to 32 units of `prefix` and `suffix`.

## Sync

Each user has a counter, `users.rev`. A write to a synced row increments it and stamps the row, in the same transaction. SQLite has one writer, so revisions become visible in order and a cursor cannot skip one.

- `GET /sync?cursor=N` returns the rows with `rev > N` in order, deletions as tombstones, and the next cursor. Cursor 0 is a full bootstrap and skips tombstones.
- Clients make ids (UUIDv7), and creates are `PUT /{collection}/{id}`. Repeating any write gives the same result.
- A patch carries `at`, the time the person acted. Each field group keeps the time of its last change, and an older `at` loses. A phone that reconnects cannot undo what was done later on a laptop. The server clamps an `at` in the future to now.
- A client keeps a replica in IndexedDB and an ordered outbox of plain API requests. It changes the replica and appends to the outbox in one transaction. What it shows is the server's state with the pending requests applied again on top.
- Saving a URL that is already saved returns the existing document, with its own id. The client drops its temporary row and rewrites that id in the rest of the outbox.
- A cursor ahead of the server (after restoring a backup) gets a 410, and the client bootstraps again. Its outbox survives.

## Background work

Work is found by looking at state, so a crash at any point loses nothing.

- **Polling.** A feed is due when `next_poll_at` has passed. Requests are conditional (`ETag`, `Last-Modified`). Failures back off exponentially up to a day. The normal interval is 30 minutes.
- **Page fetches.** `page_fetches` holds one row per page still to fetch, for a saved URL or for a feed entry whose own body is a teaser. A row is deleted when it is done or has failed for good. At most two requests run against one host.
- **The feed body is the fallback.** If the page cannot be fetched or extracts to less text than the feed gave, the feed's body stays.
- **Retention.** A document still in `feed`, without highlights or tags, is deleted 90 days after it arrived (`DOPPIO_FEED_RETENTION_DAYS`, 0 keeps everything).

## Outbound requests

Every outbound request goes through one fetcher. It allows only http and https, resolves the name once, refuses if any address is not public, connects to the address it checked, and repeats this for each redirect. It caps size and time. It sends browser-like headers, because many publishers answer 403 to unknown agents. `DOPPIO_ALLOW_PRIVATE_NETWORK=1` lifts the address check, for tests.

Article images load through `/api/v1/images/{signature}/{url}`. The signature is an HMAC, so the endpoint is not an open proxy. The proxy keeps a reader's address from publishers and makes images cacheable offline. It serves raster types only, never SVG.

## Accounts

- First run prints a setup token to the log. `/setup` needs it to create the first account, which is the admin.
- The admin makes single-use invite codes that last seven days.
- Browsers get an `HttpOnly`, `SameSite=Lax` cookie, `Secure` when the request came over HTTPS. Other clients send `Authorization: Bearer <token>`. Tokens and sessions are stored hashed. Passwords use Argon2id.
- A write authenticated by cookie must carry `Sec-Fetch-Site: same-origin` or a matching `Origin`.
- Article HTML is sanitized on the server, and the app's CSP allows no inline script.

## API

All paths are under `/api/v1`. Times are integer milliseconds since the Unix epoch. Errors are `{"error": {"code", "message"}}` with a stable `code`. The types are in `crates/doppio-server/src/api/types.rs`, and `openapi.json` is generated from them and checked in. A test fails when it is stale.

| Method and path | Does |
| --- | --- |
| `GET /status` | Public. Version, and whether setup is needed |
| `POST /setup` | First account |
| `POST /session`, `DELETE /session` | Log in, log out |
| `GET /me`, `PUT /me/password` | The account |
| `POST /invites`, `POST /invites/accept` | Invite (admin), join |
| `GET /tokens`, `POST /tokens`, `DELETE /tokens/{id}` | API tokens. The secret is shown once |
| `GET /sync` | Changes since a cursor |
| `GET /documents` | List, newest first, with filters |
| `PUT /documents/{id}` | Save a URL, with optional `html` the client already has |
| `GET`, `PATCH`, `DELETE /documents/{id}` | One document |
| `GET /documents/{id}/content` | Sanitized HTML and its `content_id` |
| `POST /documents/{id}/refetch` | Try extraction again |
| `POST /documents/seen` | Mark up to 1000 ids seen |
| `GET /highlights` | List, newest first, with filters |
| `PUT`, `PATCH`, `DELETE /highlights/{id}` | One highlight |
| `POST /subscriptions/discover` | Feeds found at a URL |
| `GET /subscriptions` | List |
| `PUT`, `PATCH`, `DELETE /subscriptions/{id}` | Follow, rename or refile, unfollow |
| `POST /subscriptions/{id}/refresh` | Poll now |
| `GET /opml`, `POST /opml` | Export, import |
| `GET /search` | Full text over documents and highlights |
| `POST /imports/readwise`, `GET /imports/readwise` | Start an import, watch it |
| `GET /images/{signature}/{url}` | Image proxy |

## Readwise import

Two sources, joined. `v3/list` gives saved Reader documents with their HTML (not the `feed` location). `v2/export` gives every highlight, grouped by book. A book from Reader names the Reader document in `external_id`, so its highlights land on that document and are anchored by searching for the quote. Any other book, Kindle included, becomes a `book` or `article` document without a body.

Rows are keyed by `(user_id, source, external_id)`, so running it again adds only what is new and never overwrites an edit made in Doppio. The Readwise token stays in memory for the length of the import and is never stored or logged. Readwise's API does not list feeds, so subscriptions come over as OPML.

## Budgets

Checked by `scripts/bench.sh` against 50,000 documents and 20,000 highlights.

| What | Budget |
| --- | --- |
| Any list, sync page or patch, server time, p95 | 10 ms |
| Search, p95 | 50 ms |
| Web app JavaScript for the first screen, compressed | 70 KB |
| Opening an article that is in the replica | 50 ms |

## Not in the first version

Kindle sync, email newsletters, daily review, PDF and EPUB, and the browser extension. The model already has room for them: Kindle and newsletters are new values of `source`, and the extension uses `PUT /documents/{id}` with `html`.
