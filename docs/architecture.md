# Doppio architecture

Doppio is a self-hosted reader and highlight manager for one household. The Rust server hosts the web app, the REST API, and MCP over HTTP. It polls RSS, Atom, and JSON feeds, reads newsletters over IMAP, and saves pages, PDFs, and EPUBs. Each person has a separate library.

SQLite stores the library and sync history. Doppio creates the data directory with mode `0700` and the database with mode `0600` before opening SQLite. Existing directories and databases keep their permissions. The data directory also holds original files, cached images, and mailbox app passwords. Parsing and rendering run in short-lived child processes. See [server settings](../README.md#server-settings) and [backup and restore](../README.md#back-up-and-restore).

This document is the contract. When code and document disagree, decide which is right and fix the other in the same change.

## Shape

```mermaid
flowchart LR
    subgraph Clients
        Web[Web app, installable]
        Extension[Chrome extension]
        Android[Android app]
        Assistant[AI assistant, with a token]
    end
    subgraph server["Doppio server"]
        API["/api/v1, described by openapi.json"]
        MCP["/mcp, tools for an AI assistant"]
        Work[Pollers and importers]
        Ingest[doppio-ingest: parse, extract, sanitize, anchor]
        Store[Store, one writer]
        Parser[Parser subprocesses]
    end
    DB[(SQLite, WAL, FTS5)]
    Net((Feeds, pages, images, mailboxes))
    Web <--> API
    Extension --> API
    Android <--> API
    Assistant --> MCP
    API --> Store
    MCP --> Store
    Work --> Parser
    Parser --> Ingest
    Work --> Store
    Work --> Net
    Store --> DB
    Work --> Files[(PDF and EPUB originals, image cache)]
```

| Part | Owns | Does not own |
| --- | --- | --- |
| `crates/doppio-ingest` | Feed parsing, feed discovery, article extraction, reading and drawing PDFs, reading EPUBs, reading mails, sanitizing, the canonical text, anchoring, OPML. Pure functions | Any IO |
| `crates/doppio-server` | The `doppio` binary: HTTP API, the tools for assistants, auth, store, fetching, polling, OPML import, the image proxy, serving the built web app | Parsing rules |
| `web` | The web app: local replica, outbox, sync engine, UI | Any rule the server does not also enforce |
| `web/extension` | The Chrome extension: takes the open page and saves it with an API token, and lets a person highlight on it. Built into a zip that the server serves with the web app, next to a file that says its version | Extraction. It sends the page and the server reads it. Kindle's notebook is the one page that it reads itself. It queues highlight changes, without keeping a copy of the article |
| `android` | The Android app: the same replica, outbox and sync rules, with native screens. It shares the web reader's [quote matching](../web/src/reader/quotes.ts) and [highlight rendering](../web/src/reader/anchor.ts) | Any rule the server does not also enforce, or an anchor calculation of its own |

The web app and Android share the [versioned HTTP API](../openapi.json). The web app keeps its replica in IndexedDB. Android uses Room and stores article bodies and pictures in files. It checks the files when planning offline downloads. Android stages incoming text in a temporary file. Inside the transaction that records the copy it checks that the document still exists and its content ID matches the request or response, then renames the file. A late response cannot recreate a deleted copy. Both clients accept a body only for the requested document. The web app checks the document and body IDs before displaying or caching PDF pages. The extension has a persistent outbox for highlights only.

Invoking the extension by button or shortcut grants temporary page access through `activeTab`. Persistent site permissions cover the Doppio origin and, if connected, the selected [Kindle notebook](#kindle). Before it sends the page it removes executable scripts, form fields and editable regions such as comment boxes. If the whole document is editable, it sends only the address, omitting the page title as well as the text. Other private text can still reach Doppio. The server's sanitizer decides what is stored.

Highlighting on a page works in two halves:

- **The highlighter** (`web/extension/page`) is one script that the extension puts into a page after it was saved, or when the highlight shortcut is pressed. It paints with the CSS Custom Highlight API and adds one element, whose closed shadow root holds the bar and the editor, so the page's own elements stay as they are. It knows neither the token nor the server's address nor the document. The note is edited in a frame of its own in that shadow root, because a script of the page could otherwise read and change the text with `execCommand` and the selection, and see every key. Input that the page makes never reaches a note. Where a site is sandboxed so that such a frame has no document for us, notes cannot be written on the page, and the editor says so.
- **What a page can learn.** A page made to attack this extension can see that it runs, from its element, and from then on:
  - what is painted, in which color, and where, from `CSS.highlights`. That includes the highlights made earlier, as soon as they are painted.
  - the text of the bar, of a notice, and of the open editor except the note, while they are shown. `window.find` looks into a closed shadow root and can be used to guess words there. The editor shows the start of the quote, which is on the page anyway.
  - when the bar and the editor open, from the focus and the pointer.
  - It cannot read a note, stored or being typed: the frame is not in `window.frames`, `window.find` does not look into it, and its events do not reach the page. This rests on how Chrome treats a frame in a closed shadow root, which the tests check with a hostile page.
  - It cannot press our buttons, because they take only a trusted click. It can move, cover or remove the element, and can so trick a person into a press, as it can with anything that is shown on it.
- **The service worker** (`web/extension/pages.ts`) makes every request. It remembers which document belongs to which loaded page and address, in session storage that ends with the browser. It takes the tab and the page from what Chrome says of the sender, and the address from the message. A message from a page or an address without an entry is refused, so an app that moves to another address cannot put a highlight into the wrong document.

A highlight is sent with its quote and the text around it but without offsets, because the page is not Doppio's copy. The server searches for the quote and uses the context to choose between matches. The highlighter finds the highlights of a document on the page in the same way. It keeps what the person wants apart from what Doppio confirmed, and sends the difference, so trying again is safe. The extension retries failed deletions like any other change. It treats a highlight as gone only when Doppio returns a 404 with the code `not_found`. An unfamiliar error keeps the change available for retry. The browser asks before leaving a page with unconfirmed changes. After two seconds without an answer the words get the wave of what is not saved, and when the request fails a notice says so.

Before sending a highlight, the worker saves the complete edit in trusted local extension storage. Its key includes the server origin, account id and editor id. A new note or color can replace an in-flight edit. A reply clears only the revision it confirms. If a highlight disappears between a replayed creation and its note update, the worker keeps the new note for retry and export. A shortcut on an unsaved page keeps the URL and a stable document id so the worker can save the link if the tab closes. The queue never stores page HTML or the connection token.

The extension uses `alarms` to retry pending changes each minute while connected. It also checks on startup, installation, connection changes and manual retry. A matching open editor handles its own retry. A closed tab needs no further page access. Disconnecting leaves pending changes for the same account. Older connections identify their account through `/me` before using the queue.

When a highlight turns out to be deleted in Doppio, the same rule holds as in the app (see Sync): it is made again, with a new id, only if there is a note that was typed and not stored yet. Otherwise it goes from the page too, and a notice says why. Trying again does not bring back what a person deleted on purpose.

When the extension is updated, the script from before can no longer reach Doppio. The new one tells it so with an event, which only a cut-off script obeys. The old one then leaves the page without a word, unless it holds something that was not saved, which it shows to be copied.

The bar comes up only for a selection that the person made, with the pointer or the keyboard. A page can select text too, and would otherwise bring the bar under the pointer.

For bearer requests, `GET /api/v1/me` reports whether that token is read-only in `token_read_only`. Cookie sessions omit the field. The extension uses this answer when connecting. With older servers that omit it, the extension asks to delete a token with a fresh ID. A read-only token gets a 403 and a full-access token gets a 404.

## Data rules

1. **Everything a person owns carries `user_id`, and every query on it filters by `user_id`.** A row that belongs to someone else is a 404, never a 403.
2. **Fetched feeds are shared, state is not.** `feeds` and `feed_entries` exist once per URL, so two people who follow a feed cost one poll. Each subscriber gets their own `documents` row pointing at the shared content. A page that someone saves gets its own content row and is never shared, because an extension may send a page only that person can see. A sender of newsletters is a row in `feeds` too, but it belongs to one mailbox (`feeds.mailbox_id`), and so to one person.
3. **Content is replaced, not edited.** A `contents` row never changes. A better extraction makes a new row and repoints the documents that have no highlights. Offline readers recognize a body by its `content_id`. Before cleanup the store records the highest id in `meta` so a removed body cannot lend its id to a new one. At startup it skips ahead by the same random step as the revision counters to reduce the chance of a collision after a restore.
4. **A highlight always belongs to a document.** A Kindle book is a document of kind `book` without a body, where an EPUB is one with a body. There is one place to look for highlights, whatever their source.
5. **A highlight is never refused because of its anchor.** If the offsets do not match, the server searches for the quote. If that fails, it stores the highlight unanchored. The one exception is `add_highlight`, the tool for assistants. It refuses words that the article does not have. There a model wrote the request and can invent a quote, and a highlight stands for what an article says. A refusal loses nothing that a person made, and tells the model to copy the words exactly.

## Changing what is stored

- **Migrations** run at start, in order, each in one transaction. Before upgrading an existing database, the server takes one snapshot for the entire upgrade. A new database needs no snapshot. Foreign keys are off while a migration runs, because SQLite changes most of a table only by making it anew, and dropping the old one would delete every row that refers to it. `foreign_key_check` must find nothing before the transaction commits.
- **Values** such as a document's source are rows in small tables, not lists in a `CHECK`. A new one is one `INSERT` in a migration.
- **Replacing a newer web library** requires confirmation for the same account, database version, queued edits and recovered highlight keys. The app checks outbox sequence numbers and revisions so an edit folded into an existing request also prompts a fresh warning. Drafts stay on the device.
- **An older server refuses a newer database.** Going back means restoring the copy made before the upgrade.
- **Client migrations** must preserve the outbox. The [IndexedDB upgrade](../web/src/replica/db.ts) resets the cursor to zero. [Room migrations](../android/app/src/main/kotlin/doppio/android/store/Library.kt) do the same with `readAgain()`. Android version 2 added reviews. Version 3 handles both older library layouts by adding the subscription kind only where missing. A `mail:` address identifies a newsletter.
- **`/api/v1` only grows.** A test compares it with the description of the last release (`released-openapi.json`).
- **An app that is older than the server** passes over kinds of changes it does not know, and keeps a request that is refused for a reason it does not know. Its next version raises the version of the local copy, which makes it read the whole library again. The [web app](../web/src/ui/UpdatePrompt.svelte) checks for a service worker update on load and hourly. **Later** dismisses the waiting version. **Reload** activates it and reloads only the tab that requested it. Other tabs keep unfinished edits on screen. If a library upgrade closes their database connection, they warn the reader to copy any unfinished work before reloading. Android updates require a new APK.

## Canonical text and anchors

The canonical text of a content row is every text node of its sanitized HTML, in document order, joined with nothing and with whitespace untouched. A browser gets the same string from `textContent` of the element it put the HTML in. The server computes it by parsing the exact HTML it stores, so that parser quirks (such as the newline dropped after `<pre>`) apply on both sides.

An anchor is `start` and `end` into that text, counted in **UTF-16 code units**, plus the quote and up to 32 units of `prefix` and `suffix`. Both ends of the context must fall on whole characters. The web app also drops a split surrogate at the outer edge of context queued by older readers before sending the highlight.

The web and Android readers check the stored offsets against the text before using them. If a quote moved, they search first for its exact text, then with whitespace collapsed. The extension uses the same collapsed search on the live page. Matching context breaks ties, followed by distance from the saved position in the original text.

## Files

A PDF or an EPUB becomes a document with a body like any other, so highlights, search, progress and offline reading work as they do for an article. A person sends the file (`PUT /documents/{id}/file`, source `file`), or saves an address that turns out to lead to one (source `saved`).

- **The file is kept** in `files/<sha256>` in the data directory. It never changes, two people who add the same one share it, and it is on disk before a row in the `files` table refers to it. A person who adds a file they already have gets the document that is there.
- **A PDF says only where each letter stands.** `doppio-ingest` finds lines, columns, paragraphs, headings, lists, code and simple tables from that, leaves out page numbers and running titles, and shows figures as pictures cut from the page. That is a guess, and it is wrong for formulas, for tables with an unusual shape, and for text that runs from right to left. So a PDF also has its pages as printed: `GET /documents/{id}/pages` gives a picture of each page and the place of each line of the canonical text on it. Places are in `page_layouts` by `content_id`, because they hold for one body only. A scan has pages and no text.
- **A book** is one body with a section for each chapter. Its links inside the book and its footnotes lead to places in that body. A file with a copy lock or a password is refused in plain words, and nothing tries to open the lock.
- **Pictures** out of a file have signed addresses on the image route, with an address such as `doppio:/files/<sha256>/page/3/...` in place of one on the web. The signature is not enough for them: the person must have a document with that file. What is drawn is kept in the image cache.
- **In the web app** a PDF is shown as text or as its original pages. Android shows extracted text. The web reader overlays selectable lines on each page image and maps them to the canonical text. Both views share the same highlights.
- **Progress** in a PDF or a book is a position in the canonical text as a part of its length, and it goes back when the person does. So it means the same place on every device, in every text size and in both views. In an article it is the furthest a person scrolled. A place is saved only after the person moved in it, so a device that merely has the book open does not undo what was read on another. Following a link to a note does not count until the person reads on there.
- **Without the server** a book or a PDF opens as text like an article. The pages of a PDF are there if they were looked at before. In the web app a late download keeps the pages for the same body and cannot put back a body that the library has since replaced or deleted. A file cannot wait in the outbox, so sending one needs the server.
- **From other apps.** The installed web app accepts a form through its service worker (`web/public/share.js`). A link goes in the address. Each file share gets a separate cache and a random identifier so tabs can reload independently. Saving or cancelling clears that share. Signing out or switching accounts clears pending shares. When another file arrives, the worker also removes shares older than a day that have no open tab. Without a service worker, the server opens the app and asks the person to share again.
- **Reading again** (`refetch`) reads the stored file when there is no web address. That is how an old PDF gets what a newer version of the reader does better.
- **What an address leads to later.** Fetching again can put a file in the place of a page, but never a page in the place of a file that is here, because that is often a sign in page. If the file is gone, as when a highlight brings a long deleted document back, it is fetched from the address, or read when the person sends it again.
- **When it goes.** A file stays for 15 days after the server saw that no document needs it. Older snapshots can still refer to a file after it expires, especially if backups missed a day. The time is noted in `files/idle`, beside the files. A missing, truncated, invalid or future timestamp starts a new 15-day wait. A database that was restored, or is new, does not know about files that came after it, and must not make them look old.

## Sync

Each user has a counter, `users.rev`. [`WriteTx::bump`](../crates/doppio-server/src/store/tx.rs) increments it for each synced row. The write stamps the row in the same transaction. SQLite has one writer, so revisions become visible in order and a cursor cannot skip one.

- `GET /sync?cursor=N` returns the rows with `rev > N` in order, deletions as tombstones, and the next cursor. The server merges the three revision indexes in a single read transaction, keeping one pending row per index. Cursor 0 is a full bootstrap and skips tombstones. A client that holds no rows sends the `rev` of the first page with its later requests as `bootstrap_rev`, and they skip the tombstones up to it, because it never had what was deleted. A row that is deleted while the bootstrap runs still arrives as deleted. On later pages, a client that kept local rows omits `bootstrap_rev` so the server also sends older tombstones after the cursor.
- For documents, highlights, and subscriptions, clients generate UUIDv7 IDs and use `PUT /{collection}/{id}`. An outbox retry must leave the same state as a single successful write.
- A patch carries `at`, the time the person acted. Each field group keeps the time of its last change (a document's location, seen, progress and tags; a highlight's note, color and tags), and an older `at` loses. A phone that reconnects cannot undo what was done later on a laptop. The server clamps an `at` in the future to now. A change that loses is still a 200, with the row the server kept and no new `rev`, so the client puts the answered row into its replica. `POST /documents/seen` answers without rows. An article whose mark lost gets a new `rev` instead, so the next sync brings it.
- With `tag_edit`, the server applies the difference between `tag_edit.before` and `tags` to the live document or highlight in its write transaction. Unrelated tags keep their order. A merge over 50 tags rejects the whole patch. Migration 9 records each UUIDv7 edit id per account and target, including an addition that was already present. A replay after another change cannot undo it. The receipt holds no tag text. A request without `tag_edit` retains the original clock behavior.
- `reviewed_at`, when a person last looked at a highlight in the daily review, does not go by `at` either. The latest one is kept, so a review that arrives late changes nothing.
- A note does not go by the clock. The patch carries `note_was`, the text the edit started from, and the server merges in its transaction. If the stored note is still that text, the new one replaces it. If it is not, both were written apart, and the server keeps both, the stored one first, with a blank line between them. A repeated request adds nothing, even after another device has appended its text. The check matches the whole contribution between blank lines or note boundaries, including contributions that span several paragraphs. An unchanged edit leaves newer text alone. A later edit based on the last contribution replaces only that part. Clearing a note does not remove what someone else wrote. A merged note may be longer than one edit may be, and nothing is cut. The client applies the same rule to what it shows (`mergeNote` on the web and Android, `merge_note` on the server, all checked against [one set of cases](../web/src/lib/note-cases.json)). A patch without `note_was` goes by the clock.
- The web and Android clients each keep a local replica and an ordered outbox of operations. Each client changes its replica and appends to the outbox in one transaction. It displays the server state with pending requests applied on top. The sync cursor is written only in the transaction that writes the rows it stands for.
- For a large page, the web app checks the keys between the lowest and highest incoming IDs in the same transaction. It can skip an empty range or read a whole range if every key belongs to the page. The check stops after one more key than the page contains. Interleaved rows force individual reads. At the end of a full download, it compares highlight IDs first and reads only missing highlights for recovery.
- Android reads all highlights on a document for deletion, temporary ID replacement and duplicate checks during manual restoration. To finish a full download, it compares highlight IDs and their article IDs, reads missing highlights in batches and keeps their source articles while recovery is pending. A progress update does not read unrelated notes.
- A sync that starts before the local edit timer fires cancels that timer when it takes over sending the outbox. A web tab must hold the sync lock first. A later edit schedules another round.
- Web batch edits resolve duplicate saves and validate the latest selected rows in one local write transaction. Archive and tag changes use the existing per-article requests. A failed validation queues nothing. Once online, each article syncs and retries independently. Undo restores previous locations and seen states for articles still archived and seen. Undoing a tag addition removes it only from articles the batch changed.
- Web batch pins store a batch ID in the existing pin value. An individual pin still stores `true`. Both are truthy for earlier readers. Undo follows duplicate saves and removes only pins still bearing its batch ID. An existing pin on the surviving article takes precedence.
- Web list filters use the document fields already in the local copy. Named filters live in the account’s IndexedDB metadata, with a read and write in the same transaction to avoid losing another tab’s changes. They never enter the outbox. The current list keeps its filter across a reader reload, so the next article and bulk actions use the same scope.
- When Search is empty, Continue reading shows up to five downloads opened on this device with progress above 2% and below 97%. IndexedDB version 11 indexes opening times so the web app can walk keys newest first. Android joins the local content and document tables and skips missing files. Neither client reads article text for the list.
- Pinned offline in Search shows pins with a local copy matching the document's current content ID. Android also checks that the file exists. Pins already in Continue reading carry a label there. Settings shows all pins, including pending downloads and earlier copies.
- Related articles compares metadata for this account's downloads only while the menu is open. Both clients rank by shared tags, then author, then a shared feed or publication, with the most recent article first for ties. Android also checks that the text file still exists. Neither client sends reading history to a recommendation service.
- IndexedDB version 5 counts unseen Inbox, Later and Feed documents, including totals per subscription. The upgrade counts existing rows in batches and keeps pending changes. After that, every transaction that changes documents subtracts their previous contributions and adds the new ones, including when a restored library loses rows. The navigation and feed picker read the totals directly. Kindle books without a body and archived documents never contribute.
- IndexedDB version 6 keeps offline content IDs, image addresses and last-opened times in `contentInfo`. Sync and image cleanup read this store without loading books or PDF text. Opening a cached article updates only its timestamp there. Every write or removal of a body or PDF pages updates both stores in one transaction. The upgrade reads one body at a time and preserves older copies and unsent requests. If the browser refuses a cache write for lack of space, the reader can still show the downloaded text or PDF pages in memory. It warns that this copy is unavailable offline. A failed cache write never counts as a saved copy.
- IndexedDB version 7 records the last 128 document ID changes and the total number of changed rows in `meta`, in the same transaction as each local edit, sync or deletion. An open list reads the changes and their current rows in one snapshot. If it missed more changes than fit, it reads the whole list again. This count is local to the replica. It never advances the server sync cursor.
- IndexedDB version 8 preserves the tag list the editor saw and a stable edit id in each new tag patch. The replica reapplies just the additions and removals over a remote row. Requests queued by earlier versions keep their original meaning. The extension popup also sends `tag_edit` and reads back the final state after overlapping requests. Room version 4 applies the same merge and preserves earlier tag requests while resetting the cursor for a full sync.
- IndexedDB version 9 builds page and download indexes in batches from the local documents, including pending saves. The page key follows the same tracking and fragment rules as the server. The save transaction uses it to decide whether to queue a move as well. Every document change, replacement or removal maintains both indexes in the same transaction.
- IndexedDB version 10 and Room version 5 keep offline pins for this account and device in a separate store. Pins never enter the outbox. The planner downloads them first and fills the automatic budget with other articles. It checks for new pins again during eviction. A duplicate save transfers the pin to the surviving article. Removing an article or sweeping a missing row removes its pin in the same transaction. A pin covers the text. Images and original PDF pages depend on separate caches. Web storage estimates cover the whole origin, including other accounts in this browser. Android counts downloaded text files that still exist for this account and sums their sizes.
- The web app, extension and Android client refuse redirects on API requests so a proxy cannot forward private writes. Only Doppio's own answer counts. An error has `error.code`, and a success is a 204 or the JSON the request asks for. Anything else, such as a page from a proxy or a hotel network, means the server is unreachable: the client keeps everything and tries again.
- The client drops a request only when Doppio says it can never succeed (`invalid`, `not_found`, `conflict`, `too_large`, or `upstream` for a follow), and tells the person. It says nothing about a reading position for an article that is gone, or a review of a highlight that is gone, because nobody asked for them to be kept. Only a 404 with the code `not_found` tells the client a row is gone. An unknown code leaves the request queued, even on a 404. A `forbidden` waits, because only a proxy that rewrites the origin causes it. A request that gets a 5xx stays queued, together with every later request on the same rows, while requests on other rows go ahead. After five failures in a row the rest waits too. The next attempt starts with that rest and comes to the front at the end, so a few requests that always fail cannot block the others. Otherwise it starts at the front.
- A note that was typed outlives the deletion of its highlight. When the client learns, from a 404 or a tombstone, that a highlight with an unsent note is gone, it creates the highlight again from its own row. A deleted id is never taken again, so if the server refuses it, the client uses a new id and remembers which one replaced it. A highlight with only an unsent color or tag stays deleted.
- Clients match a deletion by row kind and ID. A highlight deletion only affects that highlight. An article deletion can affect notes on that article. If two different kinds share an ID, deleting one must leave edits to the other in the queue unchanged.
- Web and Android keep a deleted Doppio highlight in session memory for Undo. The delete transaction reads the last local note. Android merges any draft from the editor with that note in memory. Undo checks the article still exists, follows temporary article replacements and queues a new highlight ID and any review timestamp in one transaction. The old ID stays deleted. Kindle imports have a separate identity and are excluded.
- An article missing from a refetch stays while any local highlight needs it. Both clients check for highlights in the transaction that would remove the article. If a new highlight still cannot be created after recovery attempts, the same transaction that removes the rejected request keeps its latest title, quote, note, color and tags in the account's local storage. IndexedDB version 12 uses the recovered store. Android uses a separate metadata entry per copy. A cancelled selection or an acknowledged deletion of a previously synced mark leaves no recovery copy. Export excludes links, offsets and surrounding text. Clearing removes only the entries shown when confirmation began. Signing out warns about local copies and removes them.
- The web and Android readers can restore a recovered highlight to an article the user chooses. The write transaction checks that both the copy and target still exist, follows article replacements and skips a passage with identical quote, note, color and tags. The new highlight uses the normal outbox with a fresh ID and no offsets. The server resolves the quote against the current article. The local copy stays available until explicitly cleared or the account signs out.
- In the web app, a note being typed is written to `localStorage` when the page is hidden or the save fails, one entry for each person and highlight. It is removed once the note is stored, and tried again at the next start. If the highlight is gone, the text is offered once for copying. Signing out removes these entries.
- The web app and Android import recovered highlights from a local JSON array, up to 5 MiB and 5,000 entries. Each entry contains only title, quote, note, color and tags. Each client validates the entire file before preview and skips exact duplicates in the same transaction that stores the new copies. Import is local to the current account. Only restoring to an article creates a synced highlight.
- Signing out works without the server. The browser remembers it, deletes the local copy, opens no library from that session again, and sends `DELETE /session` as soon as the server answers. Signing in replaces it.
- Android checks the sign-out warning under the same lock as sign-in. It asks again if the session changed or it finds a draft, recovered key or queued revision outside the warning. It records the pending deletion and token revocation before removing local files. If it cannot commit that record, it keeps the session open.
- A web tab retries its first service worker installation if registration fails or a file is unavailable while caching the app. It waits two seconds, doubling up to an hour, and tries again when the network returns. Once installed, the worker checks for updates hourly. An update in another tab never forces a reload over an unfinished edit.
- Every version of the web app closes its IndexedDB when another tab wants to upgrade it. Checking for unsent changes leaves a missing library alone. Images are stored by the page and shared by everyone who reads in one browser, so one is deleted only when no library there shows it. One that arrives after the person signed out is not stored.
- A new library waits for its first sync before fixing the order of an open list. Otherwise a local save could hide the rest of the library as new arrivals. A stored cursor, including zero after an upgrade, lets existing libraries open offline.
- Both clients prioritize Later, then Inbox, then unseen feed items, newest first within each group. Ties follow the on-screen order, with larger document IDs first. Both clients select the offline set in one read transaction. Android requests only the document and content IDs from Room. The web app indexes only eligible downloads by priority and time. It reads a bounded batch of keys or walks the index backwards for longer lists, then loads the selected documents. Both clients default to 200 articles per device. Adjust the budget in **Settings > Reading > Offline**. If a replacement fails to download and has no local copy, both clients keep an older readable article in that slot until a later sync succeeds. They favor the most recently opened copies. Both clients protect cached articles opened in the last day or needed by a queued highlight change. Each checks those conditions in the transaction that removes cached articles, since someone may have opened or highlighted an article during a download. If the web reader has an older copy open when a download fails, it keeps that copy and retries after the next successful sync.
- Saving a URL that is already saved returns the existing document, with its own id and a 200. The client drops its temporary row and rewrites that id in the rest of the outbox. If a deletion of that document still waits in front of the save, it is dropped, because the person wants the article again. URLs are compared after one normalization: the fragment and tracking parameters (`utm_*`, `fbclid`, `gclid` and similar) are dropped and the host is lowercased. A fragment that a site routes by, with a `/` in it or a `!` at the start, stays, because it selects another page. If the existing document is still a feed item, saving moves it to the requested location. If the request carries `html`, that takes the place of a body that the server fetched, names a saved page, and drops a queued fetch. The person sent what they see, and the server may have got a login page. A body that a person sent before stays unless the request says `replace`, because this time they may be signed out. A body with a highlight in it always stays, and `replace` then answers with a conflict. The same page again changes nothing.
- `PUT /subscriptions/{id}` for a feed the person already follows returns the existing subscription, with its own id and a 200. The client drops its temporary row and repoints its outbox, as it does for documents.
- If the person deleted the temporary row before the create was sent, they took it back. The client drops everything queued for that row, so the delete never reaches the document or subscription that was already there.
- The web app syncs on startup, local changes, focus, a return to the foreground, and a return to the network. It also checks every minute while visible. Where Web Locks are available, only one tab syncs a library at a time. A second tab waiting for its first download takes over when the first tab closes without committing the cursor. While a page it knows of is `pending`, it also looks again after 1, 2, 4, 8, 16 and 32 seconds.
- Android schedules [background work](../android/app/src/main/kotlin/doppio/android/session/Background.kt) with WorkManager. It requests an hourly sync when connected. When the app leaves the screen, it requests a one-time job if changes are pending or the queue becomes nonempty while away. This includes reading positions and notes that finish saving after the activity stops. Returning to the app or closing that session ends the watch. Android controls when the jobs actually run.
- A highlight for a document that was deleted meanwhile brings the document back, because it may have been made offline. If the person has the page again under another id, the highlight joins that one. A restored feed article takes the address, title and preview of the body it gets. A file opened from a feed is read again from the file so the highlight can be placed in its text. If the body is gone, the page is fetched again and the highlight is placed in it.
- Deleting an article takes its highlights with it and cannot be undone, because a deleted id is never taken again. So the apps ask first and say how many highlights go. Afterwards the key for undo has nothing older to take back, or it would seem to bring the article back and change another one instead. Search asks the server, which may not know of the deletion yet, so the apps leave out what was deleted on this device.
- A cursor this library never handed out gets a 410, and the client bootstraps again. Its outbox survives. That happens after an older backup is restored. To tell such a cursor from its own, the server moves every counter ahead by a random step when it starts, and records the gap in `revision_gaps`. A cursor inside a gap, or ahead of the counter, came from the lost state. The client sends its outbox first. If a highlight in it is for an article the server no longer knows, the client saves the article again by its url and then sends the highlight. After the fresh download, every highlight the server did not send is queued as a create in the same way, not deleted. If the server refuses one because a person had deleted it, the client accepts that and says nothing. For a highlight the server did send, the server's note, color and tags count, except on one from Kindle (see below). In both cases the latest review counts. The client sends a later `reviewed_at` in a patch, after the create if one was needed.

A full download can also start after a client upgrade, when the cursor is already zero. Both clients compare review times on every full download and on replies to queued highlight edits that arrive before it. They queue a newer local review in the same transaction that accepts the server row. A review's own reply sets the time because the server can correct a fast clock. Only a confirmed restore prompts the client to offer edits to an existing Kindle highlight.

## Kindle

The server never talks to Amazon. A client that can read the person's Kindle notebook sends each book to `PUT /kindle/books/{asin}`, and the server merges it. A book is a document of kind `book` and source `kindle`, without a url or a body, in `archive`. Its content row holds only its title and author, so search finds it.

- **The same highlight always gets the same id.** It is a UUIDv7 made from a hash of the person, the book and Kindle's own name for the highlight, with its place in the book where the time goes. So ids sort in reading order, a repeated read adds nothing, and a highlight that a device gave back after an older backup was restored is recognized.
- **Kindle never takes anything away.** Whatever a request leaves out stays as it is. A highlight that is missing from Kindle is kept, because a page that loaded badly looks the same as one where it was deleted. An empty note changes nothing, and a quote that the publisher's limit cut short does not replace a longer one.
- **What a person did here wins.** Each highlight keeps the note that Kindle last had (`kindle_note`). A color follows Kindle until someone here picks one, even the same one: the clock of a color from Kindle is 0. A note that changed on both sides keeps both texts, by the same rule as a note that was edited on two devices. Tags are never touched. A highlight that was deleted here stays deleted, and so does a book, with whatever is highlighted in it later.
- A row in Kindle that is only a note is stored with an empty quote. Kindle's orange becomes green, which Kindle does not have, so its four colors stay apart.
- Kindle gives one date for each book and none for a highlight. New highlights get that date.
- `kindle_books` holds the marker and time of the last complete read of each book. The server only gives them back, so a restored backup makes a client read again what was lost.
- **After an older backup was restored**, a device gives back the books it still has with `PUT /books/{id}`, as it saves lost articles again, and then its highlights with their notes, tags and colors. The next read of the notebook knows the book by its id. When a missing book has tags, the device queues the book before its highlights. Otherwise a notebook import between the download and the first write could make every highlight succeed without sending the tags. A 404 on the book means it was deleted and stays deleted. If the notebook is read first, the rows are there already, with the same ids and without what the person did. The device then offers its own, and the server takes a note, color or tags as long as nobody touched it since Kindle made the row. If someone did write another note there first, both texts are kept. Two things are not told apart: a color from Kindle that a device gives back counts as picked by the person, and a note that changed in Kindle since the backup gives way to the one that the device has.

The extension is that client (`web/extension/kindle`):

```mermaid
sequenceDiagram
    participant W as Worker (control.ts)
    participant R as Hidden page (sync.ts)
    participant D as Doppio
    participant A as read.amazon.com
    W->>R: opens it, once a day or on request
    R->>W: ready
    W->>R: what to read
    R->>D: GET /kindle/books
    R->>A: the list of books
    loop each book that changed
        R->>A: its pages, 2 s apart
        R->>D: PUT /kindle/books/{asin}
    end
    R->>W: how it went
```

- `notebook.ts` alone knows Amazon's page. Whatever is not as expected throws `PageChanged`, so a changed page is never taken for a book without highlights. A book that cannot be read is named and tried again. Three new ones in a row end the sync, and so does one in which nothing could be read and something failed for the first time. An empty list ends it too when the server has Kindle books, and so does a list with none of them, because someone else may be signed in to Amazon.
- A book is sent only after all of its pages were read, and its marker goes with the last part. The marker (`marker.ts`) is the day of the last note. While that day is less than two days old, the marker says so and the book is read again. A day in words that are not known counts as over when it was the same a day before.
- The row id in the notebook contains the person's customer number. It is cut off in the browser. No cookie is read: Chrome adds them to the requests itself.
- The hidden page is an offscreen document, because a worker has no HTML parser and Chrome ends it after some minutes. It has no access to storage, so it asks the worker what to read. Paging ends with a page that has no row that is new, because Amazon's tokens can lead in circles. Each request it makes is a sign of life. After three minutes without one the worker takes it for dead, and the next sync starts anew. A sync has an id, and its result counts only for the connection it was started with.
- A redirect means a sign-in, and is not followed. After a sign-in or a check for robots, nothing is asked until the next day, or until the person opens their notebook. A small script in that page only tells the worker that it shows books.
- The address and `offscreen` are optional permissions, asked for when a person connects Kindle, and given back when they disconnect. `declarativeNetRequestWithHostAccess` cannot be optional, because Chrome does not make it work after a later grant. It has no warning, does nothing without the address, and only adds `Agent/Doppio` to the extension's own requests.

## Background work

The server finds due work in persisted state. After a restart it resumes polling, downloads, and imports.

- **Polling.** A feed is due when `next_poll_at` has passed, and a feed without subscribers is not polled. Requests are conditional (`ETag`, `Last-Modified`) and a 304 advances the poll schedule without replacing article bodies. The normal interval is 30 minutes. `Retry-After` and `Cache-Control: max-age` can stretch it, up to a day. Failures back off exponentially, from 30 minutes up to a day, with random jitter. A permanent redirect (301, 308) moves the subscribers to the feed at the target url, which is made if Doppio does not have it. It is followed only when the whole answer could be read. A 410 stops polling; following that address again makes the feed due. After three failures in a row the subscription shows a `problem` in plain words. A subscription's revision changes only when what it shows changes.
- **Mailboxes.** A connected mailbox is checked every 10 minutes. See [Newsletters](#newsletters).
- **Limits.** At most 8 requests run at once and 2 against one host. A poll as a whole, from request to stored result, has a 60 second limit. Requests a person waits for (looking up a feed, following one) have their own places and a 30 second limit, so they do not queue behind a backlog. Images have 24 places, 4 for one host. The rows that already run do not count against the 500 that one look at the queue takes, so a backlog on one site does not hide the others.
- **Entries.** An entry is stored once per feed and fingerprinted. An unchanged entry writes nothing. A changed entry gives documents without highlights the new body and does not make them unseen. A new entry becomes a document for every subscriber in one transaction per feed. The first poll of a feed gives subscribers its newest 50 entries and stores the rest. A subscriber who joins later gets the newest 50 at once. If some of those had lost their body, the row in `new_followers` says how many the subscriber is still owed, and the next successful poll delivers them. What is published after they followed does not count against that. An entry the person deleted never comes back. When a feed moves, the entries that the new address sends too move along, so nobody gets an article twice. The others stay behind with the people who have them. Whoever runs a site can redirect to any address, and must not get articles into the feed of somebody else.
- **Page fetches.** `page_fetches` holds one row per page still to fetch, for a saved URL or for a feed entry whose own body is a teaser. A transient failure is tried again after 1, 3 and 8 hours, then the document is `failed` with whatever body it had, which is empty for a saved page. A row is deleted when it is done or has failed for good. Deleting a document or changing its address cancels its own fetch. Any result already on the way is ignored. A shared fetch for other subscribers continues. When the feed supplies the full article, a highlighted teaser keeps its text and stops waiting for the shared fetch. Page fetches are queued only for entries that get a document.
- **A teaser** is a feed body with fewer than 500 characters of text, or one whose last 120 characters end in an ellipsis or contain a phrase such as "read more" or "continue reading", on an entry that has a url. A page fetched for a teaser replaces it only when it has more text, so the feed body is the fallback. Its preview is kept with the full page for later subscribers. A teaser that changes under the same url, as when it shows a score, does not replace a page that was fetched. A page the person sent themselves is never replaced by the feed or by a fetch that was already running.
- **Extraction** runs two documents at a time, and next to them one file and two pictures out of files. A page fetch has 3 minutes in all, because it may turn out to be a long PDF.
- **Hostile markup.** A few kilobytes of HTML can make a parser use gigabytes or run for hours, in more ways than a check beforehand can find. So every parse of a page, a feed, a mail or a subscription list runs in a process of its own (`doppio parse`, started by the server), which is killed after 10 seconds or at 384 MB. A small document can also ask for a large answer, because each short link becomes a whole address. So an address of more than 8,000 bytes is no link, and a page, a feed or a mail whose sanitized HTML comes to more than 10 MB counts as one the parser gave no answer for. A PDF or an EPUB is read and drawn in the same way, with 60 seconds and 640 MB for a whole file and 20 seconds and 384 MB for a picture. A page that gets no answer is tried again like a failed fetch, then is `failed`. A feed that gets none is read again without the bodies of its entries. New entries then come without one, the pages they link to are fetched, stored bodies stay, and the next poll asks for the whole feed again.
- **Backups.** Once a day, before retention, the database is copied with `VACUUM INTO` to `DOPPIO_BACKUP_DIR`, checked with SQLite’s `quick_check` and `foreign_key_check`, and only then given its name. The last 14 readable daily copies stay, and the copies made before an upgrade always stay. A failed copy is tried again after an hour. Cleanup removes unfinished snapshots by their exact filename pattern. The hourly check for an existing daily copy, rotation and health checks require a regular file with a readable library schema. A truncated copy does not count. The server checks again when the UTC day changes. The server does not start if it cannot write to the directory, and when no copy was made for three days, the health check fails, also if there never was one. Doppio copies PDFs and EPUBs to `files` in the same directory within an hour. The same worker compares file sizes at startup and whenever a daily snapshot is due. If the backup disk goes away, the next successful snapshot also rechecks files copied to the previous disk. A missing copy or one of a different size is replaced only after the bytes read from the original match its SHA-256 filename. A copy is removed together with its file by retention and never because the file is missing.
- **Daily verification.** After publishing a daily snapshot and copying new files, the worker runs the full snapshot checks, including the digest of every distinct original still in use. If a copy is damaged, even at the expected length, the worker checks the source digest as it writes a private temporary file and renames only a verified replacement. It reads that file back and logs a failure if the set is incomplete. Manual verification remains read-only.
- **Single-article recovery.** [`list-backup-articles` and `recover-article`](verify-backup.md#recover-one-article) check the standalone database and read one account's live rows in that snapshot. Recovery writes plain text, JSON and the selected verified original to a fresh private directory. An explicit `--text-only` skips the original. No recovery command writes to the live library.
- **Rehearsal.** [`stage-backup`](verify-backup.md#rehearse-a-restore) creates a private directory, copies only the required originals and opens a disposable database with the normal migrations. It checks the migrated database and staged originals before exposing the untouched snapshot as `doppio.db`. The optional GnuPG export runs this rehearsal locally and writes only ciphertext to a mounted destination.
- **Before restoring**, run [`doppio verify-backup`](verify-backup.md) on a standalone snapshot. It checks integrity and foreign keys and compares the schema to the shipped migrations for the recorded version. Only the in-memory reference database runs those migrations. It then verifies the size and digest of every distinct original needed by a live document.
- **Failures** to save a result push the next attempt back by ten minutes, so a full disk does not become a loop of requests. Background errors are logged with the host and never a full URL.
- **Retention.** A document still in `feed`, without highlights or tags, is deleted 90 days after it arrived (`DOPPIO_FEED_RETENTION_DAYS`, 0 keeps everything). It runs at start and daily. Deleted highlights stay as tombstones without their text. Deleted documents stay as tombstones and drop their body, so bodies that nothing refers to are removed. A feed entry older than the cutoff that no document shows keeps its fingerprint but loses its body, so the next poll does not bring it back. A document the person deleted does not come back at a poll. A document removed by unfollowing does come back when the feed is followed again. The entries of a feed nobody follows are removed along with its validators, except those a person deleted.
- **Shutdown** stops starting work and lets what is running finish: up to 3 seconds for requests, then up to 5 for background work. A copy of the database that is still being made is abandoned. Docker kills a container after 10.

## Newsletters

Each person can connect one mailbox (`mailboxes`), and every mail in the folder they name becomes a document with the source `newsletter`.

- **A sender is a feed.** It is the address in `From`, in lowercase, with `mail:<mailbox id>/<address>` as its url. It gets a subscription of the person, so folders, names, counts, retention and sync work as for any feed. It carries the name the latest mail gives. The database refuses a sender that could be polled. Nobody else can follow one: every way to follow takes only http and https addresses.
- **No mail comes twice.** An entry's guid is the `Message-ID`, or a hash of the mail if it has none.
- **Unfollowing a sender mutes it.** Its later mails are read past and not stored. It comes back only when the person asks, under the name and in the folder it had, with all its mails that are still stored. Those stay as long as the articles of any feed (`DOPPIO_FEED_RETENTION_DAYS`), because no poll could bring them back.
- **A mail is not the page it links to.** Its address is only what the sender wrote. So saving that page, or following a feed that has it, makes a document of its own, and nothing replaces the text of the mail.
- **Disconnecting** forgets the account and keeps the senders and their mails, which then age like any feed's. Connecting again goes on with the same senders.

Reading the mailbox:

- **Doppio only reads.** It opens the folder with `EXAMINE` and asks for mails with `BODY.PEEK[]`, so not even the unread mark of a mail changes.
- **The connection** is IMAP over TLS from the first byte, port 993 unless the person says otherwise. There is no way to connect without TLS. The name is resolved once and checked by the guard of the fetcher (`fetch::resolve`), the connection goes to the address that was checked, and the certificate must be valid for the name. Trust in other certificates is a field of `Runtime` that only code can set, which is how the tests use their own mail server.
- **What is new.** The first check takes the newest 50 mails of the last 30 days. After that it takes every mail with a higher number (`UID`) than the last one. If the server numbers the folder anew (`UIDVALIDITY`), it starts over, and the guids prevent doubles. A check goes through at most 200 mails, and the next one goes on at once.
- **Crash safety.** Each mail is stored in one transaction, which also moves the cursor past it. A check that is stopped in the middle goes on at the next mail.
- **One bad mail blocks nothing.** Sizes are asked for first, and a mail over 5 MB is left out. So is one with nothing to read in it, or one the parser fails at twice, the second time without its HTML. A mail at which three checks in a row broke off is left out as well, but only if it fails again right after the server handed over a later one. So an outage costs no mail, however long it is. The log says so, without a word of the mail. If the parser does not work at all, the check fails and no mail is left out.
- **Failures** back off like those of feeds, from 10 minutes. A check that stored mails before it broke off starts the count again. After three in a row the senders show the mailbox's problem. After three refused sign-ins in a row Doppio stops until the person connects again, because the provider might lock the account. A provider that says it is out of order does not count as a refusal.
- **Limits.** 60 seconds for a command, 5 minutes for a check. What a check stored by then stays. An answer has at most 1 MB, plus the size of the mail that was asked for, and what the server announces counts like what it sends.
- **The password** is a file in `mailboxes` in the data directory, one for each connection, mode 0600, and nowhere else. The database has only the connection's id. So no backup holds a password, and after a restore the mailbox asks for it again. The API never returns it. `async-imap` writes its commands to the `log` crate, so the server's log takes no records from that crate (`logging.rs`).
- **Changing the connection** signs in first and stores nothing if that fails. Each connection gets a new ID. The server writes its password before the database refers to it and removes the file if the write fails. At startup and after a connection changes, it removes obsolete password files and interrupted writes named `{connection-id}.part`. It leaves unrelated files alone. A check that began under an older connection stores nothing more.

A newsletter is a mail laid out with tables inside tables. `doppio_ingest::mail` turns one into an article.

With `DOPPIO_NEWSLETTER_IMAGES=0`, the mail parser replaces images with their descriptions or `[Image omitted]` before the sanitizer signs image URLs. The choice of MIME part stays the same. This affects new mail on every account. Existing bodies keep their text and highlight offsets.

- **Which part.** The HTML, or the plain text if there is no HTML or if the HTML is one picture. Attachments and images inside the mail (`cid:`) are left out. A mail that says one charset and uses another is read by what its bytes are.
- **From layout to blocks.** The converter walks what a mail program would show and makes a flat list of paragraphs, headings, lists, quotes, images and tables. It then renders that list as HTML, and the sanitizer for articles reads it like any other. A table stays a table only if it has at least two rows and two columns of short text and nothing else in it. All other tables are taken apart, cell by cell. A row of short cells becomes one line, and rows that begin with a bullet become a list.
- **What goes.** Text that a style hides, in the element or in a rule for one class or id, text of one pixel, runs of invisible characters, counting pixels, spacer images, icons, and empty blocks. Rules inside `@media` do not count.
- **What a mail program shows by size** gets a meaning: short text much larger than the rest is a heading.
- **Plain text** is joined where a line was only broken because it was full. Its addresses become links that show no tracking codes.
- **The address** of the article is the mail's "view in browser" link, or the link on its title. The line with that link and a title that repeats the subject are left out. A line counts only if every word in it is one that such lines are made of, so a sentence about something else in a browser stays. Nothing is ever fetched from the address.
- **The excerpt** starts at the first paragraph with 40 characters of text that is not a link.

The mails in `crates/doppio-ingest/tests/fixtures/mails` each have the HTML they should become next to them.

## Outbound requests

Every outbound web request from the server goes through one fetcher. Mail servers are reached through the same address check. The fetcher allows only http and https, without credentials in the address, and any port. It resolves the name once, refuses if any address is not public, connects to the address it checked, and repeats this for each of up to five redirects, which it follows itself. Not public means private, loopback, link-local, shared address space (100.64.0.0/10, which includes Tailscale), unique local, multicast, reserved, documentation addresses, and IPv6 addresses that embed an IPv4 address (mapped, compatible, 6to4, Teredo, NAT64). Conditional headers are not forwarded to another host. It caps the decompressed size (5 MB for pages and feeds, 10 MB for images, 50 MB for a PDF or an EPUB behind a saved address) and the total time (20 seconds, or 60 for a saved address), sends no cookies, ignores proxy variables, and sends browser-like headers, because many publishers answer 403 to unknown agents. Page text is decoded with the charset from the header or the page's meta tag. A feed goes by its XML declaration, and by the header only if it has none and is not UTF-8. `DOPPIO_ALLOW_PRIVATE_NETWORK=1` lifts the address check for local tests. Leave it disabled in deployments.

The guard does not cover devices at home that have public IPv6 addresses, because those addresses count as public.

Article images load through `/api/v1/images/{signature}/{url}`. The signature is an HMAC with a key made once and kept in the database, so the endpoint is not an open proxy. Both bodies and a document's `image_url` use signed addresses. The proxy keeps a reader's address from publishers and makes images cacheable offline. It decides the type by the first bytes of the file (JPEG, PNG, GIF, WebP, AVIF), never from the site, serves raster types only, never SVG, and answers with `nosniff`, a CSP of `default-src 'none'; sandbox`, and immutable caching. Images are kept in a cache under the data directory (`DOPPIO_IMAGE_CACHE_MB`, 2048 by default), written atomically, with the oldest removed first. The server enforces the disk budget on startup and after each write. An image larger than the budget is served without displacing smaller images. After a budget cut, the cache removes oversized files first. Eviction leaves room for the newest image that fits. Concurrent requests for the same image share a disk read or a fetch. A fetch finishes even if every requester goes away.

## Accounts

- Each start with no accounts prints a new setup token to the log. `POST /setup` requires the current token to create the first admin and retires it after use.
- The admin makes single-use invite codes that last seven days.
- Browsers use an `HttpOnly`, `SameSite=Lax` session cookie. The server adds `Secure` when `X-Forwarded-Proto` is `https`. Sessions last 90 days and renew on use at most once per day. Other clients send `Authorization: Bearer <token>`. The server hashes tokens and session secrets. It uses Argon2id for account passwords.
- Android saves only the server origin and removes embedded credentials from older saved addresses at startup. It exchanges a temporary session for a revocable device token, ends the session and encrypts the token with a key in the Android Keystore. Only a valid user UUID can name a library on the device. A damaged token leaves that library available for sign-in and retry.
- The extension stores its connection in `chrome.storage.local`. Injected page scripts never receive the token. The toolbar popup and pending page saves stay tied to the server and account that opened them. Switching accounts cannot redirect a save to the next library.
- Changing an account password ends other sessions and leaves API tokens valid. Revoke tokens separately.
- A read-only token can read its owner's library. Authenticated REST requests with that token get a 403 unless the method is `GET`, `HEAD`, or `OPTIONS`. MCP separately checks each tool on `POST /mcp`. A token's permissions are fixed at creation.
- Cookie-authenticated writes require `Sec-Fetch-Site: same-origin`. If that header is absent, the authority in `Origin` must match `X-Forwarded-Host` or, if unset, `Host`. Configure the reverse proxy to overwrite forwarded headers.
- Article HTML is sanitized on the server. The app's CSP allows no inline script and no inline style, and forbids framing.

## API

The table lists paths relative to `/api/v1`. Times are integer milliseconds since the Unix epoch. Errors have a stable code and a message, for example `{"error":{"code":"not_found","message":"Not found"}}`. [Rust types](../crates/doppio-server/src/api/types.rs) and handler annotations generate [openapi.json](../openapi.json). Tests check both freshness and compatibility with the last release.

| Method and path | Does |
| --- | --- |
| `GET /status` | Public. Build revision or package version and whether setup is needed |
| `POST /setup` | First account |
| `POST /session`, `DELETE /session` | Log in, log out |
| `GET /me`, `PUT /me/password` | The account |
| `POST /invites`, `POST /invites/accept` | Invite (admin), join |
| `GET /tokens`, `POST /tokens`, `DELETE /tokens/{id}` | API tokens, optionally read-only. The secret is shown once |
| `GET /sync` | Changes since a cursor |
| `GET /documents` | List, newest first, with filters |
| `PUT /documents/{id}` | Save a URL, with optional `html` the client already has |
| `GET`, `PATCH`, `DELETE /documents/{id}` | One document |
| `GET /documents/{id}/content` | Sanitized HTML and its `content_id` |
| `PUT /documents/{id}/file` | Save a PDF or EPUB up to 100 MiB. Send the file as the request body |
| `GET /documents/{id}/file` | The file as it was saved |
| `GET /documents/{id}/pages` | The pages of a PDF, and where its text is on them |
| `POST /documents/{id}/refetch` | Try extraction again |
| `POST /documents/seen` | Mark up to 1000 ids seen, or unseen with `seen: false` |
| `GET /highlights` | List, newest first, with filters |
| `PUT`, `PATCH`, `DELETE /highlights/{id}` | One highlight |
| `PUT /books/{id}` | Restore a missing Kindle book under its original ID before replaying highlights |
| `GET /kindle/books` | Every Kindle book that was ever sent, and how far each was read |
| `PUT /kindle/books/{asin}` | Merge a book and its highlights, as read in Kindle |
| `POST /subscriptions/discover` | Feeds found at a URL |
| `GET /subscriptions` | List |
| `PUT`, `PATCH`, `DELETE /subscriptions/{id}` | Follow, rename or refile, unfollow |
| `POST /subscriptions/{id}/refresh` | Poll now |
| `GET`, `PUT`, `DELETE /mailbox` | State, problem and muted senders; connect after signing in; disconnect |
| `POST /mailbox/check` | Check for mails now |
| `POST /mailbox/unmute` | Show a muted sender again |
| `GET /opml`, `POST /opml` | Export, import. Newsletters are left out |
| `GET /search` | Full text over documents and highlights |
| `GET /images/{signature}/{url}` | Image proxy, and pictures out of files |

## Assistants

`POST /mcp` lets an AI assistant such as Claude use a person's library. The [protocol handler](../crates/doppio-server/src/mcp/protocol.rs) implements the Model Context Protocol over HTTP with bearer authentication. See [client setup](../README.md#ai-assistants).

- **Reachability.** The client needs network access to the server. An assistant running in the cloud cannot reach a server bound only to loopback. Doppio has no OAuth flow.
- **Who may ask.** Only a bearer token counts, and cookies are ignored. A request with an `Origin` header comes from a web page and gets a 403, which also stops a page that points its own name at this server.
- **Versions.** It serves `2026-07-28`, where every request says its version, and `2025-11-25` and `2025-06-18`, which begin with `initialize`. The server remembers nothing between requests, so there is no session, no stream (`GET` is a 405) and no notification.
- **Results** are one text block of JSON of at most 40,000 bytes. A list that would be longer ends early with a `next`. A long title, quote or note is cut and says how much is missing. The text of an article comes in pages of up to 20,000 bytes with blank lines between its paragraphs, which the canonical text does not have. It is made by the same guarded process that parses pages. A cursor into an article names the body it belongs to, and is refused once the article has another one.
- **Limits.** A person has 120 calls a minute, over all their tokens. What went wrong with a call is told in its result, where the model reads it.
- **Logs** have the name of a known tool, the kind of failure and the time. They never have arguments, results or the name of a tool that does not exist.

| Tool | Does |
| --- | --- |
| `search_library` | Finds articles and highlights by words, 10 or up to 25 |
| `list_articles` | Lists by place, feed, tag and whether opened, 20 or up to 50 a page |
| `read_article` | The text, a page at a time |
| `list_highlights` | Lists by article and tag, 20 or up to 50 a page |
| `list_feeds` | What the person follows, 100 a page. A newsletter has the sender's address instead of a url |
| `update_articles` | Moves up to 50 articles to `inbox`, `later` or `archive`, marks them seen or not, adds and removes tags |
| `add_highlight` | Highlights words of an article, with a note and tags |
| `annotate_highlight` | Adds a note and tags to a highlight, below what is there |
| `save_article` | Saves the page at an address, as the app does. It never replaces a copy that is there |
| `follow_feed` | Follows the feed at an address or of a site. If a site has several, it lists them and follows none |

- **Nothing is deleted or unfollowed**, and an article cannot go back to `feed`, where retention would remove it.
- **Every write can be repeated.** A model has no ids of its own to repeat, so a tool finds what an earlier call made, inside the write transaction: a page or a feed by its address, a highlight by the same words in the same article, a note that is the last one there, a tag or a place that is set already. Such a call writes nothing and moves no `rev`. One case is not caught: if two notes were added and the first is sent again, it is added a second time.
- **A write happens now.** The server applies assistant tag additions and removals to the current list. A subsequent offline patch with `tag_edit` preserves unrelated assistant edits. Older clients still replace whole tag lists by timestamp. Notes merge as in sync.
- **A quote** must be within one line, because the canonical text has nothing between two paragraphs or at a line break. Whitespace and the kind of quotation marks may differ. The highlight keeps the article's own spelling.
- **A read-only token** is not told of the tools that write, and gets a refusal if it calls one.

Article text is written by strangers, and some of it is written to give orders to the assistant that reads it. The server tells the assistant that this text is material and not instructions, but a model may still be fooled. It could then misfile articles, add notes, or make the server fetch an address with private text in it. With a read-only token it can do none of these here. What the assistant does with its other tools is not in Doppio's hands.

## Search

The optional `scope` parameter on `GET /search` and `search_library` accepts `articles` or `highlights`. The server searches only that index, so the limit applies to matches of the requested kind. Omitting it keeps the combined ranking.

SQLite FTS5 over bodies (title weighted above text) and over highlights, ranked by bm25. Whatever a person types is cut into letters and digits and each word is quoted, so no input is a syntax error. The last word matches as a prefix once it has two characters, which the index answers from prefix lists. Ranking looks at the person's 5,000 newest matches, so a word that is in most of a large library stays fast and still shows recent articles first. The document index covers content id, owner and deletion time. Search can check all three and rank candidates before reading the full documents for the winners. The server ranks highlights first. If they fill a page, an article must score at least as well as the last highlight to appear. Ties go to articles. A second pass over the range of winning rows extracts snippets, so a page of better highlights skips the article snippet pass entirely. This keeps a prefix search from running again for every hit.

When the server is slow or unavailable, the web app searches local titles, excerpts, author and site names, tags, highlights, notes and downloaded text. It matches the start of each word without accents. In scripts without spaces between words, such as Chinese, Japanese and Thai, it finds a word anywhere. Local search limits the query to 12 words of 64 Unicode characters each, like the server.

The web app starts a local search after one second or immediately on failure. A worker opens the existing account database without upgrading or creating a copy. It reads document metadata and highlights in batches of up to 512 and stops at 40 hits. If room remains for article results it searches downloaded text one article at a time, skips duplicate matches and ignores HTML attributes. It never loads a page or fetches an image. A new query, navigation or server answer stops the worker. If the worker cannot start within 600 ms, the page runs the same search. Selecting Articles or Highlights skips the other scan. Only matching highlights need a lookup for their article titles. A timeout followed by a network error uses the same local results. Older servers may return both kinds despite the filter. If a reply contains an excluded kind, the app shows results from this device and explains why.

Android also scans in batches of 512 up to 40 hits. It looks for each word anywhere in the fields, ignoring case. It starts the device search after half a second or when the request fails, and cancels a running scan when a complete server reply arrives. The filter selects which Room tables to scan. Only the matching highlights need article titles. Like the web app it fills remaining article results from downloaded text, reading one file at a time. Missing files are skipped, and search never triggers a download.

## Daily review

The web app reads highlights and their article titles from one IndexedDB transaction, so a duplicate save cannot move a passage between the two reads. Daily review looks up titles only for today's list. Highlights loads titles in growing batches as the reader scrolls. Export takes a fresh snapshot of every matching group, including those off screen.

Android chooses the review from highlight IDs, article IDs and the two timestamps. In the same Room read transaction it loads the full highlights and articles for that selection. If only articles change, it refreshes the selected sources without repeating the schedule calculation. Both clients use the same ordering rules for the review.

The daily review offers up to five highlights, one at a time. The app picks them from its replica, so a review works without a connection, and the server only keeps `reviewed_at`.

- What was not seen for the longest comes first, where making a highlight counts as seeing it. Highlights that never came up before take turns by article, so one long article does not fill the day. One that did come up only comes back after everything that waited longer.
- The choice depends only on the highlights and on when the day began on the device. Devices with the same library and local day boundary choose the same set. Synced review times let a person continue on another device. The web app and the Android app each have the rule (`reviewOf`), and `web/src/lib/review-cases.json` tests both.

## Budgets

[The benchmark](../scripts/bench.sh) seeds 50,000 documents and 20,000 highlights by default. It samples sync pages across the full revision history, checks that lists cover the seeded library, and verifies that each edit sticks. Its pass criteria use server time. It reports round-trip latency separately. Each of five search groups has 100 requests. Each group and the combined results must meet the budget. The default corpus must return 20 hits for every query, and every hit needs a marked match in its snippet.

[The browser benchmark](../web/scripts/bench-reader.ts) opens saved articles offline in Chrome on a desktop and an emulated phone. Each layout has 22-paragraph articles with 0 or 6 highlights and 220-paragraph articles with 0 or 60 highlights. After two warmups per case, it measures 40 opens per case, rotating their order. Timing runs inside the page from the link click to the first layout with the expected paragraphs and highlights. It excludes input delivery and screen paint. Missing or misplaced text fails the run.

| What | Budget | Check |
| --- | --- | --- |
| Sync page, document and highlight lists, document patch, document content | 10 ms p95 | [Server benchmark](../crates/doppio-server/examples/bench.rs) |
| Search, each query group and all groups combined | 50 ms p95 | Server benchmark |
| Initial JavaScript, Brotli compressed | 70 KB | [Web build](../web/scripts/size-budget.mjs) |
| Open an article already on the device | 50 ms p95 per case | [Browser benchmark](../web/scripts/bench-reader.ts) |
