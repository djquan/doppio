use std::os::unix::fs::PermissionsExt;

use sha2::{Digest, Sha256};

use super::text::Text;
use super::*;
use crate::api::types::{
    ContentState, DocumentKind, DocumentSource, HighlightColor, HighlightSource, Location,
};

/// What each migration was when it shipped. An installed database ran exactly this text, so a
/// change to it would reach new installations only. Add the next migration instead.
const SHIPPED: &[&str] = &[
    "9062ed9b53e969c613b590142e30c40b325d299eca9ceef0b352130a8ac22d9d",
    "fc10e4ae394867797a599ee4bf15f524198efc1fe82aa5d1427d9bcd3ae9027c",
    "6076cfadc72e8c74388517e3afd66e8b46dd9a1a70cb1174ffdd051354b688b4",
    "4496a50aa663814d6a0689b93c397b5ce7ccea96875b22172b060227bbc5293d",
    "95700e6a5e5308dda665d43468357786f258e228a2ec05b61cb55bcf6d397d74",
    "5aca768146a3631d789871d2329dcf94d73a9be75f43fb895713a414969593f6",
    "e0a3f63c91be6536a9521b54f8cd8fad9f2495521d0afd931fb21a6a39d82040",
    "e50e1f31b344bfc036013df29c8b3aad731bd6ba3e415d904e339a574c87f98d",
    "86c2d0cd6854ad63d7e206244f4687f0d7b309a4f726758a312fbec9d7120938",
    "13a7d29def5ae6e7adfe8bd9cad9eaf08c6b7b3c5663c21cdfd3cb7008caee4a",
    "9f35cb21661a89839b9e94785d2b4341ec83a308e61892f77fbd4b66fedc42c3",
    "cf6710ec74199156a4b1a6080b9719099e6401812b21dfcf5ea47ce924c5a99c",
    "f0cdd4c86efa01284c7c32896651e35b3d1445c484a42bb6eb79b68b507ff5c7",
    "c3c57901ad9f750bffc86e949e9010faac1f89954f38c988849cb1c504ad0fbf",
    "7b8279177f39a3b9839eab4bf0aec4f55d926d57d5aa03c77d0d6b21d427f28e",
    "e4bfe7e942b5dbf217b5c77682dfc987c13c244154270ffb41d0ffbb14c5ef10",
];

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("doppio-store-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        Self(dir)
    }
    fn database(&self) -> PathBuf {
        self.0.join("doppio.db")
    }
    fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }
    fn open(&self) -> Store {
        self.open_at(MIGRATIONS).expect("a store")
    }
    fn open_at(&self, migrations: &[&str]) -> Result<Store> {
        Store::open_at(&self.database(), &self.backups(), migrations)
    }
    fn backup_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<_> = std::fs::read_dir(self.backups())
            .into_iter()
            .flatten()
            .map(|entry| entry.expect("an entry").path())
            .collect();
        files.sort();
        files
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .expect("a count")
}

/// One person with an article that is highlighted and still being fetched.
const LIBRARY: &str = "
    INSERT INTO users VALUES ('u', 'dan', 'hash', 1, 0, 1);
    INSERT INTO contents VALUES (1, 'Title', '<p>portafilter</p>', 'portafilter', 1, 1);
    UPDATE users SET rev = 1;
    INSERT INTO documents (id, user_id, kind, source, url, title, excerpt, word_count, content_id,
        content_state, location, location_at, seen, seen_at, progress, progress_at, tags, tags_at,
        sort_at, created_at, rev)
    VALUES ('d', 'u', 'article', 'saved', 'https://a.test/', 'Title', '', 1, 1,
        'pending', 'inbox', 1, 0, 1, 0, 1, '[]', 1, 1, 1, 1);
    UPDATE users SET rev = 2;
    INSERT INTO highlights (id, user_id, document_id, source, quote, note, color, tags,
        highlighted_at, note_at, color_at, tags_at, rev)
    VALUES ('h', 'u', 'd', 'doppio', 'portafilter', 'a note', 'yellow', '[]', 1, 1, 1, 1, 2);
    INSERT INTO page_fetches (document_id, url, next_attempt_at) VALUES ('d', 'https://a.test/', 1);";

/// Every migration there is, and `next` after them.
fn and_then(next: &str) -> Vec<&str> {
    MIGRATIONS.iter().copied().chain([next]).collect()
}

fn with_library() -> Dir {
    let dir = Dir::new();
    let store = dir.open();
    lock(&store.inner.writer)
        .execute_batch(LIBRARY)
        .expect("a library");
    dir
}

/// Makes `documents` anew the way SQLite prescribes, from its own definition.
fn rebuild_documents(dir: &Dir) -> String {
    let conn = Connection::open(dir.database()).expect("the database");
    let sql = |filter: &str| -> Vec<String> {
        conn.prepare(&format!(
            "SELECT sql FROM sqlite_schema WHERE tbl_name = 'documents' AND sql IS NOT NULL AND {filter}"
        ))
        .and_then(|mut stmt| stmt.query_map([], |row| row.get(0))?.collect())
        .expect("the definitions")
    };
    let table = sql("type = 'table'")[0].replace("CREATE TABLE documents", "CREATE TABLE anew");
    format!(
        "{table};
         INSERT INTO anew SELECT * FROM documents;
         DROP TABLE documents;
         ALTER TABLE anew RENAME TO documents;
         {};",
        sql("type <> 'table'").join(";")
    )
}

#[test]
fn shipped_migrations_have_not_changed() {
    let now: Vec<String> = MIGRATIONS
        .iter()
        .map(|sql| {
            Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        })
        .collect();
    assert_eq!(now, SHIPPED);
}

#[test]
fn an_existing_bookmark_seeds_the_reading_until_the_body_changes() {
    let dir = Dir::new();
    let store = dir.open_at(&MIGRATIONS[..15]).expect("open schema 15");
    {
        let conn = lock(&store.inner.writer);
        conn.execute_batch(LIBRARY).expect("create a library");
        conn.execute_batch(
            "UPDATE users SET rev = 3 WHERE id = 'u';
             UPDATE documents SET position_content_id = content_id, position_offset = 6,
                 progress = 0.5, progress_at = 12, position_since = 1, rev = 3
             WHERE user_id = 'u' AND id = 'd';",
        )
        .expect("save a precise bookmark");
    }
    drop(store);
    let store = dir.open();
    let conn = lock(&store.inner.writer);
    let progress: f64 = conn.query_row(
        "SELECT progress FROM reading_peaks WHERE user_id = 'u' AND document_id = 'd' AND at = 12",
        [], |row| row.get(0),
    ).expect("find the migrated percentage");
    assert_eq!(progress, 0.5);
    conn.execute_batch(
        "INSERT INTO contents VALUES (2, 'Next', '<p>New</p>', 'New', 1, 2);
         UPDATE users SET rev = 4 WHERE id = 'u';
         UPDATE documents SET content_id = 2, rev = 4 WHERE user_id = 'u' AND id = 'd';",
    )
    .expect("replace the article text");
    assert_eq!(count(&conn, "reading_peaks"), 0);
}

#[test]
fn the_tables_of_values_hold_exactly_what_the_code_knows() {
    let dir = Dir::new();
    let store = dir.open();
    let conn = lock(&store.inner.writer);
    for (table, known) in [
        ("document_kinds", DocumentKind::ALL),
        ("document_sources", DocumentSource::ALL),
        ("content_states", ContentState::ALL),
        ("locations", Location::ALL),
        ("highlight_sources", HighlightSource::ALL),
        ("highlight_colors", HighlightColor::ALL),
    ] {
        let mut known = known.to_vec();
        known.sort_unstable();
        let stored: Vec<String> = conn
            .prepare(&format!("SELECT name FROM {table} ORDER BY name"))
            .and_then(|mut stmt| stmt.query_map([], |row| row.get(0))?.collect())
            .expect("the values");
        assert_eq!(stored, known, "{table}");
    }
}

#[test]
fn a_token_from_before_there_were_read_only_ones_keeps_full_access() {
    let dir = Dir::new();
    let store = dir.open_at(&MIGRATIONS[..1]).expect("the first version");
    lock(&store.inner.writer)
        .execute_batch(
            "INSERT INTO users VALUES ('01900000-0000-7000-8000-000000000001', 'dan', 'h', 1, 0, 1);
             INSERT INTO api_tokens (id, user_id, name, token_hash, created_at)
             VALUES ('01900000-0000-7000-8000-000000000002',
                     '01900000-0000-7000-8000-000000000001', 'script', zeroblob(32), 1);",
        )
        .expect("a token");
    drop(store);
    let store = dir.open();
    let found = find_token(&lock(&store.inner.writer), &[0; 32]).expect("a query");
    assert!(!found.expect("the token still works").read_only);
}

#[test]
fn upgrading_clears_obsolete_fetches_and_finishes_only_articles_with_nothing_to_wait_for() {
    for (change, jobs, state) in [
        ("source = 'feed'", 1, "pending"),
        ("source = 'feed', url = 'https://new.test/'", 0, "ready"),
        ("deleted_at = 10", 0, "pending"),
    ] {
        let dir = Dir::new();
        let old = dir.open_at(&MIGRATIONS[..6]).expect("version 6");
        lock(&old.inner.writer)
            .execute_batch(&format!(
                "{LIBRARY}
                 UPDATE users SET rev = 3 WHERE id = 'u';
                 UPDATE documents SET {change}, rev = 3 WHERE id = 'd' AND user_id = 'u';"
            ))
            .expect("an article with a queued fetch");
        drop(old);
        let store = dir.open();
        let conn = lock(&store.inner.writer);
        assert_eq!(count(&conn, "page_fetches"), jobs, "{change}");
        let (actual, rev): (String, i64) = conn
            .query_row(
                "SELECT content_state, rev FROM documents WHERE id = 'd' AND user_id = 'u'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("the article");
        assert_eq!(actual, state, "{change}");
        assert_eq!(
            rev > 3,
            state == "ready",
            "only the repair reaches other devices"
        );
    }
}

#[test]
fn an_upgrade_that_makes_a_table_anew_keeps_everything_that_refers_to_it() {
    let dir = with_library();
    let rebuild = rebuild_documents(&dir);
    let store = dir.open_at(&and_then(&rebuild)).expect("the upgrade");
    let conn = lock(&store.inner.writer);
    for table in ["documents", "highlights", "page_fetches", "contents"] {
        assert_eq!(count(&conn, table), 1, "{table}");
    }
    assert!(
        conn.execute("DELETE FROM documents", []).is_err(),
        "foreign keys are enforced again"
    );
    assert!(
        conn.execute("UPDATE documents SET title = 'x'", [])
            .is_err(),
        "the revision triggers are back"
    );
}

#[test]
fn a_new_kind_of_document_is_one_row_and_an_older_server_then_refuses_the_database() {
    let dir = with_library();
    let podcasts = "INSERT INTO document_sources VALUES ('podcast')";
    let store = dir.open_at(&and_then(podcasts)).expect("the upgrade");
    lock(&store.inner.writer)
        .execute_batch(
            "UPDATE users SET rev = rev + 1;
             UPDATE documents SET source = 'podcast', rev = (SELECT rev FROM users)",
        )
        .expect("the new value");
    drop(store);
    let err = dir.open_at(MIGRATIONS).err().expect("a refusal");
    assert!(err.message.contains("newer than this binary"), "{err}");
}

#[test]
fn a_migration_that_would_orphan_rows_changes_nothing() {
    let dir = with_library();
    let err = dir
        .open_at(&and_then("DELETE FROM documents"))
        .err()
        .expect("a refusal");
    assert!(err.message.contains("refer to nothing"), "{err}");
    let store = dir.open();
    assert_eq!(count(&lock(&store.inner.writer), "documents"), 1);
}

#[test]
fn the_copy_made_before_an_upgrade_opens_with_the_older_version() {
    let dir = with_library();
    assert!(
        dir.backup_files().is_empty(),
        "a new database needs no copy"
    );
    let ruinous = "DELETE FROM page_fetches; DELETE FROM highlights; DELETE FROM documents;";
    drop(dir.open_at(&and_then(ruinous)).expect("the upgrade"));
    let files = dir.backup_files();
    let [backup] = files.as_slice() else {
        panic!("one copy, not {files:?}");
    };
    let mode = backup
        .metadata()
        .expect("its metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "it holds password hashes");

    let restored = Dir::new();
    std::fs::copy(backup, restored.database()).expect("a restore");
    let store = restored.open();
    let conn = lock(&store.inner.writer);
    let note: String = conn
        .query_row("SELECT note FROM highlights", [], |row| row.get(0))
        .expect("the highlight");
    assert_eq!(note, "a note");
    let found: i64 = conn
        .query_row(
            "SELECT count(*) FROM contents_fts WHERE contents_fts MATCH 'portafilter'",
            [],
            |row| row.get(0),
        )
        .expect("a search");
    assert_eq!(found, 1);
}

#[test]
fn an_upgrade_does_not_start_without_a_copy() {
    let dir = with_library();
    std::fs::write(dir.backups(), "in the way").expect("a file where the directory goes");
    assert!(dir.open_at(&and_then("DELETE FROM page_fetches")).is_err());
    let conn = Connection::open(dir.database()).expect("the database");
    assert_eq!(count(&conn, "page_fetches"), 1);
}

#[test]
fn an_empty_file_does_not_count_as_a_daily_backup() {
    let dir = with_library();
    std::fs::create_dir_all(dir.backups()).expect("a backup directory");
    let today = 1_767_225_600_000;
    let copy = dir.backups().join("doppio-2026-01-01.db");
    std::fs::File::create(&copy).expect("an empty copy");

    assert!(daily_backup_is_due(&dir.backups(), today));
    assert!(backups_are_overdue(&dir.backups(), Some(days_ago(4))));
    back_up_daily(&dir.database(), &dir.backups(), today).expect("a daily copy");
    assert_eq!(
        count(
            &Connection::open(copy).expect("a usable snapshot"),
            "highlights"
        ),
        1
    );
}

#[test]
fn a_truncated_daily_copy_is_replaced_even_when_it_still_has_a_sqlite_header() {
    let dir = with_library();
    let today = 1_767_225_600_000;
    let copies = dir.backups();
    back_up_daily(&dir.database(), &copies, today).expect("the first copy");
    let copy = copies.join("doppio-2026-01-01.db");
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .and_then(|file| file.set_len(4096))
        .expect("leave one page");
    assert!(daily_backup_is_due(&copies, today));
    assert!(backups_are_overdue(&copies, Some(days_ago(4))));
    back_up_daily(&dir.database(), &copies, today).expect("a replacement");
    let restored = Connection::open(copy).expect("a usable backup");
    assert_eq!(count(&restored, "highlights"), 1);
}

#[test]
fn a_damaged_copy_does_not_push_a_good_one_out_of_the_last_fourteen() {
    let dir = with_library();
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let start = 1_767_225_600_000;
    for day in 0..14 {
        back_up_daily(&dir.database(), &dir.backups(), start + day * DAY).expect("daily copy");
    }
    let first = dir.backups().join("doppio-2026-01-01.db");
    let bad = dir.backups().join("doppio-2026-01-02.db");
    std::fs::write(&bad, "partial copy").expect("damage the second backup");
    back_up_daily(&dir.database(), &dir.backups(), start + 14 * DAY).expect("the next copy");
    assert!(first.exists(), "fourteen working copies should remain");
    back_up_daily(&dir.database(), &dir.backups(), start + 15 * DAY).expect("the next copy");
    assert!(!first.exists(), "normal rotation should resume");
    assert_eq!(
        std::fs::read_to_string(bad).expect("damaged file"),
        "partial copy"
    );
}

#[test]
fn verification_accepts_early_snapshots_without_migrating_and_rejects_a_future_version() {
    let dir = Dir::new();
    drop(dir.open_at(&MIGRATIONS[..1]).expect("the first version"));
    let backups = dir.backups();
    back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
    let snapshot = backups.join("doppio-1970-01-01.db");
    let files = backups.join("files");
    assert_eq!(
        verify_backup(&snapshot, &files).expect("the original version"),
        0
    );
    assert!(!files.exists());
    let link = backups.join("link.db");
    std::os::unix::fs::symlink(&snapshot, &link).expect("create link");
    assert!(verify_backup(&link, &files).is_err());
    let copy = Connection::open(&snapshot).expect("inspect the snapshot");
    let version: i64 = copy
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("read the version");
    assert_eq!(version, 1);
    copy.pragma_update(None, "user_version", MIGRATIONS.len() as i64 + 1)
        .expect("make a future version");
    drop(copy);
    let err = verify_backup(&snapshot, &files).expect_err("an invalid backup");
    assert!(err.message.contains("unsupported snapshot version"));
}

#[test]
fn article_recovery_reads_every_shipped_schema_without_migrating_the_snapshot() {
    use uuid::Uuid;

    let id = Uuid::now_v7();
    let user = Uuid::now_v7().to_string();
    let library = LIBRARY
        .replace("'u'", &format!("'{user}'"))
        .replace("'d'", &format!("'{id}'"))
        .replace("'h'", &format!("'{}'", Uuid::now_v7()));
    for version in 1..=MIGRATIONS.len() {
        let dir = Dir::new();
        let store = dir
            .open_at(&MIGRATIONS[..version])
            .expect("a shipped version");
        lock(&store.inner.writer)
            .execute_batch(&library)
            .expect("an article with a note");
        if version >= 13 {
            let mut db = lock(&store.inner.writer);
            let mut tx = WriteTx::new(db.transaction().expect("start a review"));
            let rev = tx.bump(&user).expect("revision for the review");
            tx.conn()
                .execute(
                    "UPDATE highlights SET reviewed_at = 123, review_interval_days = 7, rev = ?2
                     WHERE user_id = ?1",
                    rusqlite::params![user, rev.get()],
                )
                .expect("schedule the next review in the fixture");
            tx.into_inner().commit().expect("commit the review");
        }
        drop(store);
        let backups = dir.backups();
        back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
        let snapshot = backups.join("doppio-1970-01-01.db");
        let before = std::fs::read(&snapshot).expect("read a snapshot");
        let to = dir.0.join("recovered");
        assert_eq!(
            recover_article(&snapshot, Some(&backups.join("files")), "dan", id, &to)
                .expect("recover a note"),
            1
        );
        let json = std::fs::read(to.join("highlights.json")).expect("recovered notes");
        let marks: Vec<crate::api::types::Highlight> =
            serde_json::from_slice(&json).expect("highlight records");
        assert_eq!(marks[0].note, "a note");
        assert_eq!(marks[0].reviewed_at, (version >= 13).then_some(123));
        assert_eq!(marks[0].review_interval_days, (version >= 13).then_some(7));
        assert_eq!(
            std::fs::read_to_string(to.join("article.txt")).expect("text only"),
            "portafilter"
        );
        assert_eq!(std::fs::read_dir(&to).expect("no extra files").count(), 3);
        assert!(std::fs::read(&snapshot).expect("unchanged source") == before);
        assert_eq!(dir.backup_files(), [snapshot]);
    }
}

#[test]
fn a_restore_rehearsal_migrates_a_disposable_copy_of_each_shipped_schema() {
    for version in 1..=MIGRATIONS.len() {
        let dir = Dir::new();
        drop(
            dir.open_at(&MIGRATIONS[..version])
                .expect("a shipped version"),
        );
        let backups = dir.backups();
        back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
        let snapshot = backups.join("doppio-1970-01-01.db");
        let before = std::fs::read(&snapshot).expect("read a snapshot");
        let staged = dir.0.join("release");
        let files = backups.join("files");
        assert_eq!(
            stage_backup(&snapshot, &files, &staged).expect("a restore rehearsal"),
            0
        );
        assert!(std::fs::read(&snapshot).expect("unchanged source") == before);
        assert!(std::fs::read(staged.join("doppio.db")).expect("same version") == before);
        assert!(!staged.join("rehearsal").exists());
        assert_eq!(dir.backup_files(), [snapshot]);
    }
}

#[test]
fn staging_cannot_overwrite_an_existing_directory_or_follow_a_link_to_one() {
    let dir = Dir::new();
    drop(dir.open());
    let backups = dir.backups();
    back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
    let snapshot = backups.join("doppio-1970-01-01.db");
    let files = backups.join("files");
    let link = dir.0.join("linked");
    std::os::unix::fs::symlink(&backups, &link).expect("link to backups");
    for destination in [&dir.0, &backups, &link] {
        assert!(stage_backup(&snapshot, &files, destination).is_err());
        assert!(snapshot.exists());
        assert!(dir.database().exists());
    }
    let stage = dir.0.join("new");
    std::fs::write(snapshot.with_extension("db-wal"), b"sidecar").expect("stage a side file");
    assert!(stage_backup(&snapshot, &files, &stage).is_err());
    assert!(!stage.exists());
}

#[test]
fn verification_accepts_each_shipped_schema_without_changing_the_snapshot() {
    for version in 1..=MIGRATIONS.len() {
        let dir = Dir::new();
        drop(
            dir.open_at(&MIGRATIONS[..version])
                .expect("a shipped version"),
        );
        let backups = dir.backups();
        back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
        let snapshot = backups.join("doppio-1970-01-01.db");
        let before = std::fs::read(&snapshot).expect("read the snapshot");
        assert_eq!(
            verify_backup(&snapshot, &backups.join("files")).expect("a valid backup"),
            0
        );
        assert!(std::fs::read(&snapshot).expect("reread the snapshot") == before);
        assert_eq!(dir.backup_files(), [snapshot]);
    }
}

#[test]
fn verification_rejects_the_wrong_schema_even_when_sqlite_reports_no_damage() {
    for change in [
        "DROP TABLE sessions",
        "ALTER TABLE api_tokens DROP COLUMN read_only",
        "DROP TRIGGER contents_immutable",
        "DROP INDEX documents_by_content",
        "PRAGMA user_version = 1",
    ] {
        let dir = with_library();
        let backups = dir.backups();
        back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
        let snapshot = backups.join("doppio-1970-01-01.db");
        let conn = Connection::open(&snapshot).expect("open the snapshot");
        conn.execute_batch(change)
            .expect("change the schema or version");
        let verdict: String = conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .expect("run the SQLite integrity check");
        assert_eq!(verdict, "ok");
        drop(conn);
        let err = verify_backup(&snapshot, &backups.join("files")).expect_err(change);
        assert!(err.message.contains("schema"), "{change}: {err}");
    }
}

#[test]
fn verification_rejects_a_snapshot_with_an_orphaned_highlight() {
    let dir = with_library();
    let backups = dir.backups();
    back_up_daily(&dir.database(), &backups, 0).expect("a daily snapshot");
    let snapshot = backups.join("doppio-1970-01-01.db");
    let files = backups.join("files");
    assert_eq!(
        verify_backup(&snapshot, &files).expect("a valid snapshot"),
        0
    );
    Connection::open(&snapshot)
        .expect("open the snapshot")
        .execute_batch("PRAGMA foreign_keys = OFF; DELETE FROM documents WHERE user_id = 'u'")
        .expect("leave a highlight without its document");
    let err = verify_backup(&snapshot, &files).expect_err("an invalid backup");
    assert!(err.message.contains("broken foreign keys"));
}

#[test]
fn a_backup_with_broken_references_cannot_replace_a_usable_copy() {
    let dir = with_library();
    let today = 1_767_225_600_000;
    let copies = dir.backups();
    back_up_daily(&dir.database(), &copies, today).expect("a working copy");
    let db = Connection::open(dir.database()).expect("open the original");
    db.execute_batch("PRAGMA foreign_keys = OFF; DELETE FROM documents WHERE user_id = 'u'")
        .expect("leave a highlight without its document");
    back_up_daily(&dir.database(), &copies, today).expect_err("the copy must be refused");
    let restored = Connection::open(copies.join("doppio-2026-01-01.db")).expect("a backup");
    assert_eq!(count(&restored, "documents"), 1);
    assert_eq!(count(&restored, "highlights"), 1);
    assert_eq!(dir.backup_files().len(), 1);
}

#[test]
fn a_backup_leaves_unrelated_files_in_the_directory_alone() {
    let dir = with_library();
    std::fs::create_dir_all(dir.backups()).expect("a backup directory");
    let keep = [
        "doppio-probe.part",
        "doppio-reading-list.part",
        "before-upgrade-notes.part-journal",
    ];
    for name in keep {
        std::fs::write(dir.backups().join(name), "kept").expect("an unrelated file");
    }
    let interrupted = dir
        .backups()
        .join("before-upgrade-from-5-2026-01-01.part-journal");
    std::fs::write(&interrupted, "incomplete").expect("an interrupted upgrade");

    back_up_daily(&dir.database(), &dir.backups(), 1_798_000_000_000).expect("a daily copy");
    for name in keep {
        assert_eq!(
            std::fs::read_to_string(dir.backups().join(name))
                .expect("an unrelated file still exists"),
            "kept"
        );
    }
    assert!(!interrupted.exists());
}

#[test]
fn a_copy_that_fails_leaves_nothing_on_the_disk() {
    use std::os::unix::fs::FileExt;

    let dir = Dir::new();
    let conn = Connection::open(dir.database()).expect("a database");
    conn.execute_batch(
        "CREATE TABLE t (x BLOB);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 500)
         INSERT INTO t SELECT randomblob(3000) FROM n;",
    )
    .expect("some pages");
    drop(conn);
    std::fs::create_dir_all(dir.backups()).expect("the directory");
    let killed = dir.backups().join("doppio-2026-01-01.part");
    std::fs::write(&killed, "left by a process that was killed").expect("an unfinished copy");
    let file = std::fs::File::options()
        .write(true)
        .open(dir.database())
        .expect("the file");
    let size = file.metadata().expect("its size").len();
    file.write_all_at(&[0xff; 4096], size / 2 / 4096 * 4096)
        .expect("damage in the middle");
    back_up_daily(&dir.database(), &dir.backups(), 1_798_000_000_000).expect_err("a failure");
    assert_eq!(dir.backup_files(), Vec::<PathBuf>::new());
}

fn days_ago(days: u64) -> std::time::SystemTime {
    std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 60 * 60)
}

#[test]
fn a_library_whose_copies_never_worked_is_unhealthy_once_it_is_days_old() {
    let dir = with_library();
    std::fs::create_dir_all(dir.backups()).expect("the directory");
    assert!(!backups_are_overdue(&dir.backups(), Some(days_ago(1))));
    assert!(!backups_are_overdue(&dir.backups(), None), "nobody knows");
    assert!(backups_are_overdue(&dir.backups(), Some(days_ago(4))));
}

#[test]
fn copies_made_while_the_clock_was_ahead_do_not_push_out_or_hide_new_ones() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let dir = with_library();
    let store = dir.open();
    let today = 1_798_000_000_000;
    for day in 300..314 {
        back_up_daily(store.path(), &dir.backups(), today + day * DAY).expect("a copy");
    }
    for ahead in dir.backup_files() {
        std::fs::File::options()
            .write(true)
            .open(ahead)
            .and_then(|file| file.set_modified(days_ago(10)))
            .expect("an older copy");
    }
    back_up_daily(store.path(), &dir.backups(), today).expect("a copy");
    assert!(!daily_backup_is_due(&dir.backups(), today), "it stays");
    assert!(!backups_are_overdue(&dir.backups(), Some(days_ago(400))));
}

#[test]
fn daily_copies_are_made_once_a_day_and_the_oldest_go() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let dir = with_library();
    let store = dir.open();
    std::fs::create_dir_all(dir.backups()).expect("the directory");
    let precious = dir.backups().join("before-upgrade-from-1-2026-01-01.db");
    std::fs::write(&precious, "kept").expect("an upgrade copy");
    let start = 1_798_000_000_000;
    let long_ago = days_ago(4);
    for day in 0..20 {
        let now = start + day * DAY;
        assert!(daily_backup_is_due(&dir.backups(), now));
        back_up_daily(store.path(), &dir.backups(), now).expect("a copy while the store is open");
        assert!(!daily_backup_is_due(&dir.backups(), now + 1));
    }
    let files = dir.backup_files();
    assert_eq!(files.len(), 15, "{files:?}");
    assert!(precious.exists());
    let newest = Connection::open(files.last().expect("a copy")).expect("it opens");
    assert_eq!(count(&newest, "highlights"), 1);
    assert!(!backups_are_overdue(&dir.backups(), Some(long_ago)));
    drop(newest);
    for file in files {
        std::fs::File::options()
            .write(true)
            .open(file)
            .and_then(|file| file.set_modified(long_ago))
            .expect("an older copy");
    }
    assert!(backups_are_overdue(&dir.backups(), Some(long_ago)));
}

#[tokio::test]
async fn a_full_writer_keeps_the_old_note_and_allows_the_identical_edit_after_space_returns() {
    use crate::test_support::{TestServer, add_saved_document};
    use reqwest::StatusCode;
    use serde_json::json;

    let server = TestServer::start().await;
    let user = server.admin("reader").await;
    let store = server.store();
    let (id, _) = add_saved_document(
        &store,
        user.id,
        "Walk",
        "Through the woods",
        Location::Inbox,
    )
    .await;
    let path = format!("/highlights/{}", uuid::Uuid::now_v7());
    let at = crate::now_ms();
    let initial = json!({"document_id": id, "quote": "woods", "note": "old", "at": at - 1});
    assert_eq!(user.put(&path, &initial).await.status, StatusCode::CREATED);
    let cursor = user.get("/sync").await.json["cursor"]
        .as_i64()
        .expect("initial cursor");
    let changes = format!("/sync?cursor={cursor}");
    let edit = json!({"note_was": "old", "note": "森".repeat(crate::api::validate::MAX_NOTE_CHARS), "at": at});

    // SQLite applies this limit only to the connection that executes the pragma.
    let limit = |pages: i64| {
        lock(&store.inner.writer)
            .query_row(&format!("PRAGMA max_page_count = {pages}"), [], |row| {
                row.get::<_, i64>(0)
            })
            .expect("set the writer's limit")
    };
    let before = limit(1);
    assert!(before > 1);
    for _ in 0..2 {
        assert_eq!(
            user.patch(&path, &edit).await.status,
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            user.get("/highlights").await.json["highlights"][0]["note"],
            "old"
        );
        let page = user.get(&changes).await.json;
        assert_eq!(page["changes"], json!([]));
        assert_eq!(page["cursor"], cursor);
    }
    assert!(limit(before + 1000) > before);
    let applied = user.patch(&path, &edit).await;
    assert_eq!(applied.status, StatusCode::OK);
    assert_eq!(applied.json["note"], edit["note"]);
    assert_eq!(user.patch(&path, &edit).await.json, applied.json);
    let page = user.get(&changes).await.json;
    assert_eq!(
        page["changes"]
            .as_array()
            .expect("changes after retry")
            .len(),
        1
    );
    assert_eq!(page["cursor"], cursor + 1);
}

#[tokio::test]
async fn a_capped_edit_keeps_its_time_when_the_server_catches_up_until_the_field_rejects_it() {
    let dir = Dir::new();
    let store = dir.open();
    store
        .write(|tx| {
            tx.conn().execute_batch(
            "INSERT INTO users VALUES ('u', 'dan', 'hash', 1, 0, 1), ('v', 'sam', 'hash', 1, 0, 1);
             INSERT INTO early_edits VALUES ('u', 'x', 'document.progress', 500, 200);",
        )?;
            let delivered = EditTime::client(500);
            assert_eq!(
                delivered.resolve(tx, "u", "x", "document.progress", 100)?,
                200
            );
            assert_eq!(
                delivered.resolve(tx, "v", "x", "document.progress", 100)?,
                500
            );
            assert_eq!(delivered.resolve(tx, "u", "x", "document.seen", 100)?, 500);
            assert_eq!(
                delivered.resolve(tx, "u", "y", "document.progress", 100)?,
                500
            );
            let later = EditTime::client(700);
            assert_eq!(later.resolve(tx, "u", "x", "document.progress", 300)?, 700);
            assert_eq!(count(tx.conn(), "early_edits"), 1);
            assert_eq!(later.resolve(tx, "u", "x", "document.progress", 500)?, 700);
            assert_eq!(count(tx.conn(), "early_edits"), 0);
            Ok(())
        })
        .await
        .expect("client times");
}

#[tokio::test]
async fn no_connection_needs_a_place_for_temporary_files() {
    let dir = Dir::new();
    let store = dir.open();
    let setting = |conn: &Connection| -> Result<i64> {
        Ok(conn.query_row("PRAGMA temp_store", [], |row| row.get(0))?)
    };
    let memory = 2;
    assert_eq!(store.read(setting).await.expect("a read"), memory);
    let writer = store.write(move |tx| setting(tx.conn())).await;
    assert_eq!(
        writer.expect("a write"),
        memory,
        "the container's root is read-only"
    );
}

#[tokio::test]
async fn reads_keep_working_after_more_of_them_panicked_than_there_are_readers() {
    let dir = Dir::new();
    let store = dir.open();
    for _ in 0..=READERS {
        let outcome = store.read::<(), _>(|_| panic!("a bug in a query")).await;
        assert!(outcome.is_err());
    }
    let users = store
        .read(|conn| Ok(count(conn, "users")))
        .await
        .expect("a working read");
    assert_eq!(users, 0);
}
