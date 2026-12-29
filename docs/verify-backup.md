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
