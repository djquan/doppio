# Doppio for Android

A native app for phones and foldables, for Android 15 and later. It keeps the library on the device, so everything works offline, and it speaks the same `/api/v1` as the web app.

Some things are only in the web app: sending a PDF or an EPUB, connecting a mailbox for newsletters or a Kindle, and the pages of a PDF as they were printed. The Android app shows what came of all of them: the text, and for a book from Kindle its highlights.

```mermaid
flowchart LR
    UI[Compose screens] -->|a change| Lib[(Library: Room)]
    Lib -->|flows| UI
    Lib -->|outbox| Sync[Sync engine] <-->|/api/v1| Server[Doppio]
    Files[(Article texts and pictures)] --> Page[Article page: WebView without a network]
    Anchor[web/src/reader/anchor.ts] --> Page
    Page -->|selection and line| UI
```

| Part | What it does |
| --- | --- |
| `app/.../api`, `sync`, `store` | Requests, the outbox, and the local copy. Same rules as `web/src/sync` |
| `app/.../session` | The signed-in person, lists, undo, background work |
| `app/.../ui` | Screens |
| `reader` | The page an article is drawn on. It uses the web app's own anchor code and styles, so a highlight means the same text everywhere |
| `testserver` | Starts real `doppio` servers for the tests |

## Build and install for development

You need a JDK 17 or later, Node, and the Android SDK with platform 37.2. Put the path of the SDK in `ANDROID_HOME`, or as `sdk.dir` in `android/local.properties`.

```sh
npm --prefix web ci
cd android
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Enable USB debugging on the phone before running `adb install`. Enter the address of your server, such as `https://doppio.example.com`, and sign in. Android asks for access to the local network. If the server is at home, allow it.

Update the server before the app. An older server passes over what only the newer app knows, such as the daily review or books from Kindle.

## Sign a release

Release builds are unsigned. Use a dedicated release key and keep a backup of it outside the checkout. Android requires the same signing key for updates. Earlier builds used the build machine's debug key. Before switching keys, sync and check that your changes reached the server. Uninstalling the old app deletes any unsent changes.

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

```sh
cargo build --bins --examples           # The device tests run the real server
cd android
./gradlew :app:testDebugUnitTest        # Logic, on this computer
node testserver/main.ts -- ./gradlew :app:connectedDebugAndroidTest
```

The second needs one emulator or device. `AppTest` changes the window size, the text size and, on a foldable, the fold, and puts them back. It covers the open and closed sizes of a Galaxy Z Fold8 and of ordinary phones.

The device tests take a while. To share them between several emulators, install both debug builds on each one, and start this once for each, with a port of its own:

```sh
ANDROID_SERIAL=emulator-5556 DOPPIO_TEST_PORT=8100 node testserver/main.ts -- \
  adb shell am instrument -w -e numShards 3 -e shardIndex 1 doppio.android.test/androidx.test.runner.AndroidJUnitRunner
```

To try the app against a test server, run `node testserver/main.ts` and follow what it prints. `curl -X POST http://127.0.0.1:8099/<port>/seed` fills a server with articles and makes the account `dan`; `testserver/seed.ts` has its password.

## Good to know

- The token is sealed with a key in the Android Keystore. Nothing of the app is in backups of the device.
- Article texts are files, not rows, because Android's SQLite cannot read a row over 2 MB.
- Raise `version` in `store/Library.kt` when the app starts to use a new field or kind of change, with a migration that makes it read the library again. The web app has the same rule.
- With a hardware keyboard, <kbd>?</kbd> shows the shortcuts.
