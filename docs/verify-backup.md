# Check a backup before restoring it

Use a private copy of the snapshot and its `files/` directory. Leave the live data directory alone. An older snapshot may still refer to an original that has since expired. The checks below cover the database and every PDF or EPUB that a live document in that snapshot needs.

Run the Doppio image with the staging directory mounted read-only. Substitute the actual snapshot name. The command does not start a server, migrate the database or change the backup.

```sh
docker run --rm --network none --read-only --cap-drop ALL \
  --user "$(id -u):$(id -g)" -v "$PWD/backups:/backups:ro" \
  doppio verify-backup /backups/doppio-YYYY-MM-DD.db
```

With a local binary, run `doppio verify-backup ./backups/doppio-YYYY-MM-DD.db`. By default Doppio looks in the `files/` directory beside the snapshot. If you staged the originals elsewhere, pass that directory as a second argument.

The command runs SQLite integrity and foreign key checks. It checks that the snapshot has the tables, column names and types, named indexes and triggers expected for its version. It builds the reference schema in memory without migrating the snapshot. It verifies the size and SHA-256 digest of each distinct original the snapshot needs, including files shared across accounts. Allow time to read the entire library. It refuses symbolic links in place of a snapshot or original and refuses a snapshot with SQLite side files. Use a standalone Doppio backup, never a live database.

Continue only if the command succeeds. Check the file count against what you expect. Multiple documents can share one file. This check cannot tell whether the snapshot includes your most recent edits.

- If a file is missing or its digest differs, look for the same filename on the original disk or in another backup. Copy it into the staging directory and repeat the check.
- If the check reports damage, missing schema entries or broken references, try a different snapshot. Keep the damaged copy separate.
- For a rollback, use the snapshot made before upgrading and the matching older image.

Follow [Restore a snapshot](../README.md#restore-a-snapshot). Before discarding the previous data, open a saved article and an uploaded file, check a known note and highlight, and confirm that your devices finish syncing.

## Recover one article

If someone deleted an article or highlight, choose a trusted snapshot from before the deletion. Work in a private directory with enough space for the article and any original file. Each command creates a new directory and refuses to overwrite one. Both read the snapshot without migrating it. Neither connects to a running server.

1. Find the document ID after `#/read/` in a saved reader link, or list the articles for the username in that backup. Replace `alice` with the account owner.

   ```sh
   snapshot=./backups/doppio-YYYY-MM-DD.db
   doppio list-backup-articles "$snapshot" alice ./index
   ```

2. Find the title in `index/articles.json`. Each entry includes the ID and highlight count. Copy the ID into this command.

   ```sh
   doppio recover-article "$snapshot" alice DOCUMENT_ID ./recovered
   ```

3. Check `article.txt`, `document.json` and `highlights.json` in the new directory. The text file contains whatever text the server had saved by then. The JSON files include private links, tags, notes and highlight positions. For a PDF or EPUB, the directory also includes the verified original. You can upload that file again or save the original link and copy notes back into Doppio. This command leaves the live library untouched.

By default the command looks for originals under `files/` beside the snapshot. Pass a different directory as the last argument if needed. If the original is missing or damaged, pass `--text-only` instead to recover the text and JSON files. A missing file for a different article does not block recovery. Run `verify-backup` separately to check every original before a full restore.

Keep both directories private and remove them when you finish.

## Rehearse a restore

Run `stage-backup` with a trusted snapshot and a **new** directory on private local storage. It refuses an existing directory. Supply a separate directory of originals as a third argument if needed.

```sh
doppio stage-backup ./backups/doppio-YYYY-MM-DD.db ./restore-test
```

Doppio stages a byte-for-byte copy of the snapshot and one copy of each required PDF or EPUB. It opens a disposable second copy as a real library, applies any pending migrations, checks integrity and reads back the staged files. It never starts a listener, fetches a page or contacts a mailbox. A successful command leaves only `restore-test/doppio.db` and `restore-test/files/`. The staged database keeps the snapshot's original schema and sync counters.

Allow free space for three copies of the database plus the required originals. A power loss can leave an incomplete private directory. Use a new directory on retry. Keep the live data and backup separate from the rehearsal. Remove the private staging copy when you finish checking it.

## Make an encrypted off-machine copy

The optional [export script](../scripts/encrypt-backup.sh) runs on a Linux host with Bash, GNU coreutils, GNU tar, GnuPG and a local Doppio binary. The destination must support hard links within a directory. Use a private local `TMPDIR` with enough room for a rehearsal. Only encrypted bytes go to the destination.

1. Keep the private key on a separate recovery machine. Import its public key on the backup host. Verify its full fingerprint independently and establish trust in the backup user's keyring. The script uses that keyring without loading custom GnuPG options or looking up missing keys online.
2. Mount the off-machine destination and check that the mount is present. Give the backup user write access. Set `RECIPIENT` to the full fingerprint without spaces. Choose the completed UTC snapshot for the day.
3. Run the following from the repository root. A different directory of originals can go after the output filename.

```bash
set -euo pipefail
: "${RECIPIENT:?Set the recovery key fingerprint}"
mountpoint -q /mnt/remote-backups
day=$(date -u +%F)
DOPPIO_BIN=/usr/local/bin/doppio TMPDIR=/var/lib/doppio-staging \
  scripts/encrypt-backup.sh "/backups/doppio-$day.db" "$RECIPIENT" \
    "/mnt/remote-backups/doppio-$day.tar.gpg"
```

Schedule the command after the daily snapshot finishes. Alert on a nonzero exit or a missing archive. The script rehearses the restore first, streams the checked files through encryption and publishes the completed archive under a previously unused name. It never overwrites or expires remote archives. Set a retention policy on the destination. Leave enough time to detect loss or damage before expiring good copies.

### Test an encrypted archive on the recovery machine

Use only trusted archives. Anyone with the public key can produce a new archive, so verify its provenance independently before extracting it. Run the [rehearsal script](../scripts/rehearse-encrypted-backup.sh) as an unprivileged user with access to the recovery key. For an unattended check, make sure the agent can use that key. Never put a passphrase in the command or the schedule.

```bash
DOPPIO_BIN=/usr/local/bin/doppio TMPDIR=/var/lib/doppio-staging \
  scripts/rehearse-encrypted-backup.sh /mnt/remote-backups/doppio-YYYY-MM-DD.tar.gpg
```

The script waits for decryption to succeed before extracting files and running `stage-backup`. Use a private local `TMPDIR` with space for the decrypted tar, extracted files and rehearsal. Temporary files are removed on exit. A power loss can leave plaintext there. Schedule periodic checks and alert on a nonzero exit.

To keep a verified copy for recovery, supply a **new private directory** as the second argument. It will contain `doppio.db` and `files/`. The script never switches the live server to that copy. Remove the private copy when finished.

The archive excludes mailbox passwords, configuration, cached images, expired files and other snapshots. Keep separate recovery instructions for those credentials.
