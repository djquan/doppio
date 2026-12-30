# Doppio for Android

Doppio runs on Android 15 and later, including foldables. It uses the [same API](../docs/architecture.md#api) as the web app. Enter the HTTPS address of your Doppio server or paste an invite link. Allow local network access if Android asks and the server is on your home network.

## What works offline

In the reader, choose **More actions > Related articles** to find other downloads by tag, author, feed or publication. Press Back to return to the previous article.

Leave **Search** empty to continue reading a recent download or open a pinned article. **Pinned offline** shows articles whose current text is on this device. Check **Settings > Reading** for pins waiting to download.

If a restored server cannot accept a new highlight, open **Settings > Account > Recovered highlights** on the original device to save the quote and note as JSON. To bring the file to Android, choose **Import recovered highlights** in the same section, check the account and passages, then choose **Keep on this device**. Import works offline, skips identical copies and accepts recovery files up to 5 MiB and 5,000 entries.

You can also import `pending-highlights.json` from **Download pending changes** in the Chrome extension. Android skips pending deletions. Chrome may still send the original notes, so check the article before restoring a passage.

To restore a passage, upload any missing file again on the web, then open the article on the device holding the copy. Choose **More actions > Recovered highlights**, check the quote and choose **Restore to this article**. Wait for sync before signing out or clearing the local copies.

After the first sync, you can read downloaded articles, search the local library, edit highlights, and do the daily review offline. The app queues changes and sends them when the server is reachable. It prioritizes Later, then Inbox, then the newest unseen feed items. Adjust the number of articles kept on the device in the reading settings. The app also keeps articles you opened in the past day and articles with pending highlight changes.

In **Search**, choose **Articles** or **Highlights** to search only those items. **All** searches both. Without a connection, the app reads short batches from this device and stops after 40 matches. Highlight searches include notes and tags. Article searches include titles, excerpts, tags, author and site names, and the full text of downloaded articles.

If you delete a Doppio highlight by mistake, tap **Undo** or press **Z** before closing the app. This works offline and keeps the note you were typing. Deleting an article or an imported Kindle highlight is permanent.

In **Highlights**, tap **Export highlights** to save Markdown or JSON with the Android file picker. Choose a tag before exporting to save just those highlights. To export one article in reading order, open it and choose **More actions > Export highlights**. The file includes notes and tags, even changes waiting to sync. Keep it private. Leave **Include original links** off unless you want to share the source addresses too.

In a downloaded article, open **More actions > Find in article** to look for words in the text. The arrows move between matches. On a keyboard, press **F** to open Find, **Enter** or **Shift+Enter** to move between matches, and **Escape** to close it. The search stays on the device. It needs a WebView that supports CSS highlights.

Use the web app to upload PDFs and EPUBs, view original PDF pages, or connect a newsletter mailbox. Connect Kindle in the [Chrome extension](../README.md#kindle-highlights). The Android app shows extracted text, newsletter articles, and the highlights and notes from Kindle books.

### Keep individual articles

Choose **More actions > Pin text offline** in an article to keep its text after archiving it. Pins stay on this device outside the automatic limit. Check **Settings > Reading** for the downloaded text size and the status of each pin. Wait for **Text saved** before disconnecting. **Earlier copy saved** means the previous version is still readable. Images depend on a separate download.

To change several pins at once, tap the download icon at the top of Inbox, Later, Feed or Archive. Check or uncheck articles, then tap **Save pins**. **Pin all** selects every listed article with text. Longer lists offer **Pin first 50** and let you select more individually. **Cancel** leaves all pins unchanged. You can make these choices offline without marking articles as seen. Downloads resume when you reconnect.

Tap a pinned title to read it, then choose **More actions > Remove offline pin** to let the app reclaim the space. Signing out clears this account's pins and downloads.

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
