# Doppio for Android

Doppio runs on Android 15 and later, including foldables. It uses the [same API](../docs/architecture.md#api) as the web app. Enter the HTTPS address of your Doppio server or paste an invite link. Allow local network access if Android asks and the server is on your home network.

## What works offline

After the first sync, you can read downloads, search your library, edit highlights, and review passages offline. Doppio sends your changes when the server is reachable again.

Doppio downloads up to five recent unfinished reads from any device first, including items in Archive. For a scan, it downloads the bookmarked page and one page on either side. It uses the remaining space for Later, Inbox, then the newest unseen feed items. Set the limit in **Settings > Reading > Articles kept on this device**. Doppio also keeps articles you opened in the past day and articles with pending highlight changes.

### Keep individual articles

To keep an article after you archive it, open **More actions > Pin text offline**. Pins stay on this device outside the download limit. Images download separately.

To pin a group before you go offline, follow these steps.

1. Tap the download icon at the top of Inbox, Later, Feed, or Archive.
2. Check the articles you want to keep. **Pin all** selects every listed article with text. For longer lists, choose **Pin first 50** and check any others individually.
3. Tap **Save pins**. This leaves read status unchanged. If you're offline, downloads resume when you reconnect.
4. Open **Settings > Reading > Pinned on this device**. Wait for **Text saved** beside each title. **Waiting for text** means there's no local copy yet. **Earlier copy saved** means you can still read the previous version.

If pictures are missing, tap **Retry download** under the title. In an open article, **Retry images** at the end of the text loads just the pictures that failed. It keeps the text and highlights in place.

For a PDF, choose **More actions > Save all PDF pages offline**. Wait for the full page count in **Settings > Reading**. This also works for scans with no text. Choose **More actions > View PDF pages** to browse the printed pages. Pinch or double-tap to zoom. Scans without text reopen on the printed page you reached on Android or the web. Tap a scan in **Continue reading** or **Pinned offline** to go straight to the printed page. **Page saved offline** applies to the bookmarked page. **Needs connection** means that page has not downloaded or is no longer on the device. If the PDF has text, browsing the printed pages leaves your text bookmark in place. Select passages and make highlights in the text view.

To remove a pin, tap the title and choose **More actions > Remove offline pin**. To remove several pins from one list, tap the download icon above the list. Uncheck the articles and tap **Save pins**.

### Read downloaded articles

Use **Filter articles** at the top of a list to find words in the title, author, excerpt or tags. You can narrow results by publication, type, reading time, date, reading progress and downloaded text. Filters work offline and include pending edits. Next and Previous stay within the results.

Long-press an article and tap **Select articles** to edit up to 100 results together. Tap **Choose action** to archive them, mark them seen or unseen, or add one tag. Changes are kept on this device until they can sync. **Undo** leaves existing tags and articles moved elsewhere alone.

For a shortcut, tap the download icon at the top of a list and choose **Show downloaded text only**. The list and the reader's navigation buttons skip missing downloads, older copies, and PDFs without text. Tap **Clear filter** to see the full list again.

In **Search**, select **All** or **Articles** and leave the search field empty. Look for unfinished downloads under **Continue reading** and other pins under **Pinned offline**. A pinned article already in **Continue reading** has a label there. After both devices sync, opening an article takes you to the last passage you read. If the text has changed, Doppio uses your reading percentage instead. While the article is open, **Go to updated bookmark** takes you to a new passage synced from another device. Dismiss the suggestion to keep reading here.

In the reader, choose **More actions > Related articles** to find other downloads by tag, author, feed, or publication. Press Back to return to the previous article.

### Search offline

In **Search**, choose **Articles**, **Highlights**, or **All**. Offline search stops after 40 matches. Highlight searches include notes and tags. Article searches include titles, excerpts, tags, authors, site names, and downloaded text.

In a downloaded article, choose **More actions > Find in article**. Tap the arrows to move between matches. On a keyboard, press **F** to open Find, **Enter** or **Shift+Enter** to move between matches, and **Escape** to close it. Find runs on the device and needs a WebView that supports CSS highlights.

### Undo or export highlights

If you delete a Doppio highlight by mistake, tap **Undo** or press **Z** before closing the app. Undo keeps the note you were typing. Deleting an article or an imported Kindle highlight is permanent.

In **Highlights**, tap **Filter highlights** to combine words in the passage, note or tags with a publication or author, color and date highlighted. Tap a selected color or date again to remove it. You can narrow these results to one tag.

When a tag connects passages from different articles or books, tap the link icon for **Related highlights**. Tap a passage to see it in context. Back returns to your filtered list.

Tap **Export highlights** to save the matching passages as Markdown or JSON with the Android file picker. To export one article in reading order, open it and choose **More actions > Export highlights**.

Keep the file private. It includes notes and tags, even changes waiting to sync. Leave **Include original links** off unless you want to share the source addresses too.

### Recover unsent highlights

Signing out removes unsent changes, downloads, pins, and recovered highlights from this device. If Doppio warns about unsent changes, tap **Stay signed in** and let the app sync.

If the server can no longer accept a highlight after a restore, check **Settings > Account > Recovered highlights** on the original device. To save the local copies, tap **Download recovered highlights**. Keep the JSON file private. If you see numbered parts, save each one.

To move recovered passages to Android, use the recovery files or Chrome's `pending-highlights.json`. A regular highlight export cannot restore passages.

1. Open **Settings > Account > Import recovered highlights**. Choose one file at a time. Each file can contain up to 5,000 entries and must be 5 MiB or smaller.
2. Check the account and the preview. Tap **Keep on this device**. Import works offline and skips identical copies and pending deletions.
3. If a PDF or EPUB is missing, upload it again on the web. Open the destination article on Android. Chrome can still send the original note, so check for it before restoring a copy.
4. Choose **More actions > Recovered highlights**. If you have more than ten copies, filter by title, quote, note, or tag.
5. Check the quote and tap **Restore to this article**. Wait for the highlight to sync before clearing the local copies or signing out.

### Use other devices

Use the web app to upload PDFs and EPUBs or connect a newsletter mailbox. Connect Kindle in the [Chrome extension](../README.md#kindle-highlights). Android shows extracted text, newsletter articles, and highlights and notes from Kindle books.

## How the app fits together

```mermaid
flowchart LR
    UI[Compose screens] -->|a change| Lib[(Library: Room)]
    Lib -->|flows| UI
    Lib -->|outbox| Sync[Sync engine] <-->|/api/v1| Server[Doppio]
    Files[(Article texts and pictures)] --> Page[Article page: WebView without a network]
    Anchor[Shared reader code in web/src/reader] --> Page
    Page -->|selection and line| UI
```

| Part | What it does |
| --- | --- |
| [API](app/src/main/kotlin/doppio/android/api), [sync](app/src/main/kotlin/doppio/android/sync), [store](app/src/main/kotlin/doppio/android/store) | HTTP requests, the Room replica, and the outbox. Both clients follow the [sync contract](../docs/architecture.md#sync). |
| [Session](app/src/main/kotlin/doppio/android/session) | Accounts, lists, undo, and background sync with WorkManager |
| [UI](app/src/main/kotlin/doppio/android/ui) | Compose screens and keyboard shortcuts. Press <kbd>?</kbd> for help. |
| [Reader](reader) | The article WebView bundles the web reader's [anchor code](../web/src/reader/anchor.ts), [quote matcher](../web/src/reader/quotes.ts), [article search](../web/src/reader/find.ts), and styles. Both clients count text the same way. |
| [Test server](testserver) | Starts real `doppio` servers for device tests |

## Build and install for development

Install JDK 17 or later, [the pinned Node version](../.tool-versions), Android SDK platform `android-37.2`, and SDK Platform Tools. Set `ANDROID_HOME` to the SDK directory and add `$ANDROID_HOME/platform-tools` to `PATH`. Gradle also reads `sdk.dir` in `android/local.properties`.

Start in the repository root. The Gradle build uses Vite from `web/node_modules` to bundle the article reader. Enable USB debugging and connect a test phone, or start an emulator.

```sh
npm --prefix web ci
cd android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Update the server before the app so it recognizes new requests. Release builds require HTTPS. Debug builds also allow HTTP to `127.0.0.1` and the emulator host at `10.0.2.2` for tests.

## Sign a release

Run `npm --prefix web ci` from the repository root if you skipped the development build. Release builds are unsigned. Use a dedicated release key and keep a backup of it outside the checkout. Android requires the same signing key for updates. Earlier builds used the build machine's debug key. Before switching keys, sync and check that your changes reached the server. Uninstalling the old app deletes any unsent changes.

If this is your first release and you have no key yet, create one. The tools prompt for passwords.

```sh
keytool -genkeypair -keystore "$HOME/doppio-release.jks" -alias doppio \
  -keyalg RSA -keysize 3072 -validity 10000
```

From `android/`, with `ANDROID_HOME` set and SDK Build Tools 36.0.0 installed, build, sign and verify the APK. Check the printed certificate fingerprint against your release key before distributing `doppio.apk`.

```sh
./gradlew :app:assembleRelease
apk=app/build/outputs/apk/release
signer="$ANDROID_HOME/build-tools/36.0.0/apksigner"
"$signer" sign --ks "$HOME/doppio-release.jks" --ks-key-alias doppio \
  --out "$apk/doppio.apk" "$apk/app-release-unsigned.apk"
"$signer" verify --verbose --print-certs "$apk/doppio.apk"
```

## Test

Start at the repository root after installing the web dependencies. Only the instrumented tests need a connected device. Use a fresh emulator or a dedicated test device with no Doppio account signed in. A saved library can block the first sign-in, and test cleanup signs out and deletes the local library. The tests can also change the window size, font scale, and fold state before restoring them.

```sh
cargo build --bins --examples           # The device tests run the real server
cd android
./gradlew :app:testDebugUnitTest        # Logic, on this computer
node testserver/main.ts -- ./gradlew :app:connectedDebugAndroidTest
```

Run the Gradle task online once to cache the Android test runner. Building the test APK alone does not fetch it. After that, you can add `--offline` after `./gradlew`.

The Node test runner uses `adb reverse` to connect the device to a control server and temporary Doppio servers. The control port defaults to `8099`. Set `ANDROID_SERIAL` to select one device.

To include the Chrome and Android handoff tests, build the web app and pass `--paired` to the runner. Run these commands in `android/` with a fresh emulator. Chrome defaults to `/usr/bin/google-chrome`. Set `CHROME` to override it.

```sh
npm --prefix ../web run build
node testserver/main.ts --paired -- ./gradlew :app:connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.class=doppio.android.AppTest#theDesktopAndPhoneTradePassagesAndKeepBothOfflineNotes,doppio.android.AppTest#chromeAndAndroidTradePrintedPageNumbersForAScan
```

The two clients share a temporary account. Each changes the same note offline. They resume each other's passages at different screen widths and check the merged note and reading position. A second test opens a scanned PDF from Chrome on an offline phone and resumes on an earlier page in a fresh browser. The default device run skips both tests.

For a sharded run, install the debug and debug test APKs on each emulator. Run one command per device with a distinct serial, `DOPPIO_TEST_PORT`, and zero-based `shardIndex`. This example runs the second of three shards.

```sh
ANDROID_SERIAL=emulator-5556 DOPPIO_TEST_PORT=8100 node testserver/main.ts -- \
  adb shell am instrument -w -e numShards 3 -e shardIndex 1 doppio.android.test/androidx.test.runner.AndroidJUnitRunner
```

To explore the debug app manually, run `node testserver/main.ts` from `android/`. In another terminal, send `curl -X POST http://127.0.0.1:8099/new`. Use the port in the returned `url` for `curl -X POST http://127.0.0.1:8099/<port>/seed`. Sign in at that URL as `dan` with the test password defined in [seed.ts](testserver/seed.ts). Stop the runner when finished.

## Storage and credentials

- The app remembers the server's scheme, host and port. It discards any username or password pasted into the address and removes those details from older saved addresses at startup.
- [Accounts.kt](app/src/main/kotlin/doppio/android/session/Accounts.kt) creates a device token and closes the temporary sign-in session. [Vault.kt](app/src/main/kotlin/doppio/android/session/Vault.kt) encrypts that token with a key in the Android Keystore. If the saved token becomes unreadable, the app keeps the library and queued edits so you can sign in again. You can revoke the old token under **Settings > Account** on the web.
- Android backups exclude app data. Sync before clearing storage, switching signing keys, or uninstalling. The server cannot recover changes it never received.
- [Texts.kt](app/src/main/kotlin/doppio/android/store/Texts.kt) stores article bodies in files to avoid Android's SQLite row size limit. Room tracks their document and content IDs. Sync downloads a missing file again if the article is still in the offline set.
- Follow the [migration rules](../AGENTS.md#compatibility) when changing the local schema or consuming new sync fields. Keep the outbox and commit the exported Room schema.
