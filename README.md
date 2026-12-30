# Doppio

Doppio is a self-hosted feed reader and highlight manager for a household. Each person has a private library. Read in the browser or [on Android](android/README.md), highlight passages offline, and sync your notes when you reconnect.

[Run Doppio](#run-it) · [Connect the Chrome extension](#browser-extension) · [Back up and restore](#back-up-and-restore) · [API](docs/architecture.md#api) · [Contribute](CONTRIBUTING.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/article-highlights-desktop-dark.png">
  <img alt="Doppio’s desktop reader with a yellow highlight and the reader’s note beside the passage" src="docs/screenshots/article-highlights-desktop-light.png">
</picture>

## Run it

From a checkout of this repository, build the Docker image and start the server. This example uses two local directories for a first run. For a permanent installation, put the backups on a separate disk.

```sh
mkdir -p -m 700 data backups
docker build -t doppio .
docker run -d --name doppio --restart unless-stopped \
  --user "$(id -u):$(id -g)" -p 127.0.0.1:7380:7380 \
  -v "$PWD/data:/data" -v "$PWD/backups:/backups" \
  -e DOPPIO_BACKUP_DIR=/backups doppio
docker logs doppio
```

Open [Doppio on the Docker host](http://127.0.0.1:7380). Use the most recent setup token in the log to create the admin account. Restarting before setup generates a new token. Keep the token private. To add another reader, go to **Settings > Account > Create an invite**. Each code works once and expires after seven days.

The example binds to loopback. For other devices, put an HTTPS reverse proxy or Tailscale Serve in front of that port. Choose a stable address before installing the web app. A different hostname, scheme, or port gives the browser a separate offline library. Sync any pending changes before switching addresses.

The [Compose example](deploy/compose.yaml) uses an existing image. Adjust the host paths, user and group IDs, and time zone for your server. Configure HTTPS separately. Forward the original host and set `X-Forwarded-Proto` to `https` so Doppio sets secure session cookies.

## Read and highlight

- In **Settings > Feeds**, enter a site or feed address and select **Find feeds**. Doppio supports RSS, Atom, and JSON Feed. You can export subscriptions as OPML and import OPML files up to 5 MiB.
- On the web, open **Settings > Feeds > Manage rules** while connected. Send a favorite publication to Inbox, tag future articles or mute an author or topic with **Mark as seen**. A phrase matches the title or excerpt. All conditions in a rule must match. If several rules match, their tags combine and the first destination wins. Rules apply to new arrivals from feeds and newsletters on every device. They leave existing articles alone.
- Use **Save** to add a link, PDF, or EPUB. Uploads need a connection and can be up to 100 MiB each. The web reader can switch between reflowed PDF text and the original pages. On Android, choose **More actions > View PDF pages** to zoom in on the printed page without moving your text bookmark. For scans without text, both clients remember the printed page. You can resume on another device after syncing.
- In Feed on the web and Android, matching longer headlines from different publications appear together. Each copy keeps its own reading position, highlights and seen status. Open **More actions** on one to mark the matches seen together. **Undo** restores the previous state, even offline.
- On the web, choose **Select articles** in Inbox, Later, Archive or Feed. Check the articles you want, then archive them, mark them as seen or unseen, add a tag, or choose **Pin text offline**. These actions work offline. **Undo** restores the previous read states after archiving and leaves existing tags and pins alone. Check **Settings > Reading** for downloads that still need a connection.
- On Android, long-press an article and choose **Select articles**. Select up to 100 articles in the filtered list, then choose **Choose action** to archive them, change their seen state or add a tag. These edits work offline and support **Undo**.
- On Android, tap the download icon at the top of a list. To manage pins, check or uncheck articles and tap **Save pins**. This keeps your place and leaves seen status alone. Choose **Show downloaded text only** to read from the current downloads. **Clear filter** brings back the full list.
- If you read the same article offline on two devices, Doppio resumes at the most recent passage and keeps the furthest percentage you reached. In books and PDFs the percentage follows your current place.
- Choose **Filter articles** on the web or Android to narrow a list by words, publication, type, reading time, date or reading progress. The date uses the publication date when available and the list date otherwise. Choose **Downloaded text only** to skip pending downloads, outdated copies and PDFs without text. On the web, enter a name under **Save as** to reuse the filter across lists on this device. Opening an article keeps Next and Previous inside that view. Signing out clears saved filters along with the local copy.
- Select text to highlight it. Choose a color, write a note, or add tags. On a wide screen, notes appear beside the passage. On a phone, tap the highlights button to open the list.
- On the web or Android, choose **Undo** after deleting a Doppio highlight, or press <kbd>Z</kbd> while the app is still open. This works offline and keeps the note, tags, color and review date. Deleting an article or a Kindle import remains permanent.
- In **Search**, choose **All**, **Articles**, or **Highlights**. Choose **Highlights** to find a note even when the same words occur in many articles. Offline search includes downloaded article text as well as titles, excerpts, tags, highlights and notes on this device.
- Leave **Search** blank on the web or Android to see **Continue reading** and **Pinned offline**. The first list shows up to five unfinished downloads. It includes saved passages near the start of an article and page bookmarks throughout a book or PDF. Doppio prioritizes recent reading across devices within your download limit. After both devices sync, an article opens at your last passage even if the line width changes. If an article is already open when a new passage syncs, choose **Go to updated bookmark** or dismiss the suggestion to stay where you are. A pinned article appears once, with a label if it’s already in Continue reading. Check **Settings > Reading** for pins still waiting for text.
- In the web or Android reader, choose **More actions > Related articles** to see up to five other downloads. Shared tags come first, followed by the same author, feed or publication. Use Back to return to the article you started from.
- In the web or Android reader’s text view, press <kbd>F</kbd> or choose **More actions > Find in article**. Use the arrow buttons, <kbd>Enter</kbd> or <kbd>Shift</kbd>+<kbd>Enter</kbd> to step through matches, even offline. Press <kbd>Escape</kbd> to close.
- Open **Highlights** to find a passage by tag or review up to five highlights for the day. Choose **Filter highlights** to combine words in the passage, note or tags with a publication or author, color and date highlighted. Filters work offline and apply to exports. Press <kbd>?</kbd> to see keyboard shortcuts.
- In **Daily review**, use **Show again** to revisit a passage tomorrow, in 7 days or in 30 days. Choose **Next** or **Finish** to save your choice, even offline. Scheduled passages come first when due. Leave **Regular rotation** selected to revisit the oldest highlights first.
- Choose **Related highlights** on a tagged passage to see up to five other articles or books with matching highlight tags, even outside the current filters. Open a match to jump to the passage. Download the article first if you plan to read it offline.
- On the web or Android, open **Highlights** and choose **Export** to save your highlights, notes and tags as Markdown or JSON. Choose a tag first to export just that group. In the reader, choose **More actions > Export highlights** to save one article in reading order. The file uses the copy on this device, even offline. Original links are optional because some grant access to private pages.

<p align="center">
  <img width="31%" src="docs/screenshots/feed-phone-light.png" alt="The mobile web feed with unseen articles and an All feeds filter">
  <img width="31%" src="docs/screenshots/editor-phone-light.png" alt="Editing a highlighted passage’s color, note, and tags on a phone">
  <img width="31%" src="docs/screenshots/highlights-phone-dark.png" alt="Highlights grouped by article in dark mode with a daily review button">
</p>

Open the web app over HTTPS on your phone and install it from the browser. In **Settings > Reading > Offline**, choose how many articles to keep on this device. The default is 200. In the web or Android reader, choose **More actions > Pin text offline** to keep an article even after archiving it. Pins are extra and stay on this device. In **Settings > Reading**, check which pinned texts have downloaded and see storage use. The browser estimates space for the whole site. Android counts downloaded text for this account. Give the app time to sync before going offline. You can read downloaded articles, search locally, and edit highlights without a connection.

If Doppio asks you to free up space to resume sync, keep the app’s data and make room elsewhere on the device. Doppio retries automatically. If you see a separate warning that a note wasn’t saved, copy the text before leaving the editor.

For a recent unfinished scan, Doppio downloads the bookmarked page and the pages on either side within your automatic limit. In **Continue reading**, **Page saved offline** means the bookmarked page is on this device. **Needs connection** means that page is missing. To keep a whole PDF on the web or Android, choose **More actions > Save all PDF pages offline**. This includes scans and pages you haven't opened. In **Settings > Reading**, wait for the complete page count before disconnecting. The same list shows missing article images. Select **Retry download** to try again. You can also retry a missing PDF page in the reader. On the web and Android, **Retry images** at the end of an article reloads only the missing images. The web reader retries missing pages and article images when the connection returns. Removing the pin lets Doppio reclaim space when the article leaves the offline set.

## Newsletters

In **Settings > Newsletters**, connect a dedicated mailbox or a folder that receives only newsletters. Doppio supports one mailbox per person. Use an app password and IMAP over TLS, normally on port `993`. Providers that require OAuth for IMAP cannot connect this way.

The first check imports up to 50 recent messages from the past 30 days. Doppio then checks for new mail every ten minutes. Each sender appears as a feed. Unfollowing a sender mutes future messages. You can unmute the sender in **Newsletters**.

Doppio leaves messages and read flags untouched. By default it fetches images through your server. A sender can use a unique image URL to associate a request with your address.

Set `DOPPIO_NEWSLETTER_IMAGES=0` and restart Doppio to omit remote images from new mail for everyone on the server. Doppio keeps image descriptions and links. Previously imported messages and images in other articles stay as they are. Opening a link can still identify you to the sender.

## Browser extension

The desktop extension requires [Chrome 144 or newer](web/extension/public/manifest.json). It saves the page you see, including text behind a login. It skips form fields and editable text boxes. When the whole page is an editor, it saves only the link. Other private text may still be visible, so only save pages you want to send to your Doppio server. Images that require your login, frames, and content inside web components may be missing.

1. Open **Settings > Account** in Doppio. Create a dedicated API token with **Read only** unchecked. Copy it while it is visible.
2. Under **Browser extension**, download the ZIP and unpack it to a permanent folder.
3. In `chrome://extensions`, turn on **Developer mode**, choose **Load unpacked**, and select the folder containing `manifest.json`.
4. Open the extension and enter your server address and token. Allow access to your Doppio server.

Click the extension or press <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> to save a page. **Replace copy** updates an earlier capture unless highlights depend on it. Select text on the saved page to highlight it. <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd> highlights the selection and saves the page first if necessary.

Click a highlight to edit it or open it in Doppio. A wavy underline means the change is still waiting for confirmation. Once you see **Kept in this browser for retry**, you can close the tab. The extension retries automatically when Chrome is running and the same account is connected. Check the pending count or choose **Retry now** in extension settings.

If you highlight an unsaved page offline with the shortcut, the extension keeps the link and your highlight. After you close the tab, it can save only the link and the highlight. Reopen the page to capture text behind a login. Keep the tab open for any error without the browser confirmation. Removing the extension or clearing its storage erases unsent changes. Use **Download pending changes** first to keep a plain JSON copy of the quotes and notes.

To recover unsent notes, open **Settings > Account > Import recovered highlights** on the web or Android and choose `pending-highlights.json`. Pending deletions are skipped. The file omits page addresses and titles, so choose the article yourself when restoring a passage. Chrome may still send the original changes. Check the article before restoring a copy.

When the extension reports an update, replace the files in the same folder and click reload in `chrome://extensions`. Chrome does not automatically update unpacked extensions.

## Kindle highlights

The extension can import highlights and notes from your Kindle notebook. Amazon's [Conditions of Use](https://www.amazon.com/gp/help/customer/display.html?nodeId=GLSBYFE9MGKKQXXM) restrict automated collection. Amazon may block the sync or take action on your account. Review the terms for your region before connecting.

1. Use a Chrome profile dedicated to your own Amazon account. The extension can detect a completely different set of books, but two accounts may share a book.
2. In the extension settings, choose your region under **Kindle highlights** and select **Connect Kindle**. Allow access to that notebook.
3. If prompted, open the notebook and sign in directly on Amazon. Complete any verification there. The Doppio server never signs in to Amazon.

The first sync reads every available book, one page every two seconds. While Chrome runs, the extension checks daily for changes and rereads each book after 30 days. **Sync now** starts a check. **Read every book again** also catches edits that left the book's date unchanged.

Open **Highlights** or search for a book to see its passages in reading order. Only content available in the notebook can sync. Publishers may truncate or omit text. New highlights use the book's annotation date.

- Changes stay in Doppio. If you edit a note in both places, Doppio keeps both versions.
- Deleting a highlight on Kindle leaves the Doppio copy intact. Deleting it in Doppio prevents a later import from recreating it.
- If Amazon changes the notebook layout, the extension may need an update. Previously imported highlights remain available.

## AI assistants

An MCP client that can reach your server can use `/mcp` over HTTP. Create a separate **Read only** token under **Settings > Account** for search and reading. Full access also lets an assistant save pages, follow feeds, file articles, and add highlights and notes. The [tool list](docs/architecture.md#assistants) describes the limits.

An assistant may send library content to its model provider. Treat articles as untrusted input. Read-only access limits what an assistant can change in Doppio.

Set `DOPPIO_TOKEN` in the client's environment and replace the example address with your own. Keep the actual token out of configuration files and shell history.

Add the server to [Codex](https://developers.openai.com/codex/mcp/) with this command.

```sh
codex mcp add doppio --url https://doppio.example.net/mcp --bearer-token-env-var DOPPIO_TOKEN
```

For [Claude Code](https://code.claude.com/docs/en/mcp), use this entry in the project's `.mcp.json`. Leave the variable reference literal.

```json
{
  "mcpServers": {
    "doppio": {
      "type": "http",
      "url": "https://doppio.example.net/mcp",
      "headers": { "Authorization": "Bearer ${DOPPIO_TOKEN}" }
    }
  }
}
```

## Server settings

| Variable | Docker default | Purpose |
| --- | --- | --- |
| `DOPPIO_LISTEN` | `0.0.0.0:7380` | Listen address inside the container. The host port binding controls external access. |
| `DOPPIO_WEB_DIR` | `/usr/share/doppio/web` | Built web app and extension. The standalone binary serves only the API and MCP if unset. |
| `DOPPIO_DATA_DIR` | `/data` | SQLite database, uploaded files, image cache, and mailbox credentials |
| `DOPPIO_BACKUP_DIR` | `/data/backups` | Database snapshots and file copies. The example above overrides this with `/backups`. |
| `DOPPIO_FEED_RETENTION_DAYS` | `90` | Age at which untagged feed items without highlights expire, even if unread. Moving an item out of Feed protects it. Set `0` to disable age-based expiry. |
| `DOPPIO_IMAGE_CACHE_MB` | `2048` | Disk budget for cached images in MiB |
| `DOPPIO_NEWSLETTER_IMAGES` | `1` | Set to `0` to omit remote images from newly imported newsletters |

Doppio creates its data directory with mode `0700` and a new database with mode `0600`. It preserves permissions on existing directories and databases. If you supply a directory or restore a snapshot, keep access restricted to the server account.

Keep `DOPPIO_ALLOW_PRIVATE_NETWORK` unset in production. This test switch disables the [network address check](docs/architecture.md#outbound-requests) for outbound requests.

## Back up and restore

Doppio writes a daily `doppio-YYYY-MM-DD.db` snapshot in UTC and retains 14 readable daily copies. Before publishing a snapshot, it checks the database structure and foreign keys. A truncated daily copy is retried on the next hourly check. Before a database upgrade it also writes `before-upgrade-from-<version>-<date>.db`. Daily cleanup leaves those upgrade copies alone. The server requires a writable backup directory. If daily backups fall more than three days behind, check the container health and logs.

Doppio copies new PDFs and EPUBs into `files/` under the backup directory hourly. On startup and whenever a daily snapshot is due, it checks for missing or truncated copies and replaces them from intact originals. After a daily snapshot, it also checks database integrity and the digest of each required original. It repairs damaged copies from a matching original. Check the server logs for verification failures. Keep a separate off-machine copy of the whole backup directory, including files. An old database snapshot may refer to files that retention has since removed. The image cache can be rebuilt.

To recover a deleted article or note, [extract one article from an earlier snapshot](docs/verify-backup.md#recover-one-article). This saves a private copy of its text, highlights and original file without rolling back the library.

Use [`doppio stage-backup`](docs/verify-backup.md#rehearse-a-restore) to rehearse migrations and prepare a private restore directory. The optional [encrypted export](docs/verify-backup.md#make-an-encrypted-off-machine-copy) sends a checked snapshot and its required originals to a mounted destination using a GnuPG recipient key. [Test the archive on the recovery machine](docs/verify-backup.md#test-an-encrypted-archive-on-the-recovery-machine) before relying on it.

Backups contain private reading data and password hashes. Mailbox app passwords live separately under `mailboxes/` in the data directory. Reconnect a mailbox if its password is missing after a restore. Never copy a live `doppio.db` on its own.

### Restore a snapshot

Run [`doppio verify-backup`](docs/verify-backup.md) on a copy of the snapshot and its originals before replacing any data. A database can pass its integrity check while an uploaded file is missing or damaged.

1. Stop Doppio. Keep a copy of the current data directory in case you need to undo the restore.
2. Move the old `doppio.db` and any `doppio.db-wal` and `doppio.db-shm` files out of the data directory together.
3. Copy the chosen snapshot into the data directory as `doppio.db`. Restore missing files from the backup's `files/` directory. Give the server user ownership of the restored data.
4. Start Doppio and let each device sync. Check the library and the mailbox connection before discarding the old data.

When the server rejects a device's old sync cursor, the device keeps its outbox and downloads the library again. It can offer missing highlights and recover linked articles and Kindle books. Recovery depends on what the device still holds. Expect to lose other changes since the snapshot, including newer edits to existing highlights. See [sync recovery](docs/architecture.md#sync) and [Kindle recovery](docs/architecture.md#kindle) for exceptions.

If a snapshot predates a PDF upload, the server may be unable to save an offline highlight. Check **Settings > Account > Recovered highlights** on the device where you made it. Download the private JSON before signing out. It includes article titles, quotes, notes, colors and tags.

The same section keeps a local copy if another device deletes a highlight while you’re typing a note. You can still copy the text after the message disappears. Older drafts and damaged drafts may contain only the note. Download these to keep them, since a note without a quote cannot be placed in an article.

To bring those copies to another device, choose **Settings > Account > Import recovered highlights** on the web or Android. Choose the JSON file from **Download recovered highlights**, check the preview and account name, then choose **Keep on this device**. This works offline for files up to 5 MiB and 5,000 entries. If Doppio offers numbered parts, save each one and import them separately. The same limits apply to Chrome’s pending changes. Doppio skips exact duplicates. Only passages you restore to an article enter sync. The local copies remain until you clear them or sign out.

Upload the missing file again on the web if needed. In the browser or Android app holding the copy, open the article and choose **More actions > Recovered highlights**. When there are more than ten copies, filter by title, quote, note or tag. Check the title and passage, then choose **Restore to this article**. Doppio keeps the quote and note even if the text has changed. Check that the highlight has synced before clearing the local copies or signing out.

## Release, upgrade and go back

Run the [web and browser checks](CONTRIBUTING.md#run-the-checks) first. From a clean checkout, `scripts/release.sh` runs the Rust tests, checks the release schema and generated web types, then builds and tests a local image. It prints a tag such as `doppio:<commit>`. The release image reports that revision at `GET /api/v1/status`.

To deploy with [Compose](deploy/compose.yaml), transfer the image if needed. Replace `my-server` with your SSH host.

```sh
revision=$(git rev-parse --short=12 HEAD)
docker save "doppio:$revision" | gzip | ssh my-server docker load
```

On the server, set `DOPPIO_TAG` to the printed commit suffix and run `docker compose -f deploy/compose.yaml up -d` from the repository root. Keep the previous image and a matching backup.

To roll back, select the previous tag and recreate the container. If the old server refuses a newer database, restore the corresponding pre-upgrade snapshot. An older web app may also be unable to open a newer local library. Downloading a fresh copy discards unsent changes. Prefer a forward fix if a client has already upgraded.

## Develop

Use the toolchains in [.tool-versions](.tool-versions). Stop any container using port `7380` first. Run these commands from the repository root.

```sh
mise install
npm --prefix web ci
npm --prefix web run build
cargo build --locked --bins
DOPPIO_WEB_DIR=web/dist DOPPIO_DATA_DIR=target/dev-data target/debug/doppio serve
```

Open [the local server](http://127.0.0.1:7380). The development library in `target/dev-data` is disposable. Use a path outside `target` for anything you want to keep after `cargo clean`. See the [contributor guide](CONTRIBUTING.md) for tests and API generation, the [architecture](docs/architecture.md) for storage and sync, and the [security policy](SECURITY.md) for private reports.

## License

Doppio uses the [MIT License](LICENSE). The bundled fonts use the SIL Open Font License 1.1. See [Literata](licenses/Literata-OFL.txt) and [Schibsted Grotesk](licenses/SchibstedGrotesk-OFL.txt).
