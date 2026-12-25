# Working on Doppio

Doppio has a Rust server backed by SQLite, an offline web app, a Chrome extension, and a native Android app. The server also exposes tools for assistants at `/mcp`.

Read [the architecture contract](docs/architecture.md) before changing the data model, sync, or API. Update it in the same commit. See [CONTRIBUTING.md](CONTRIBUTING.md) for commands and [the Android guide](android/README.md) for device tests.

## Data and sync

- Filter every query on owned rows by `user_id`. Another person's row is a 404. Test every new endpoint with a second user who cannot reach the first user's rows.
- Stamp each write to a synced row with a new `rev` from [`WriteTx::bump`](crates/doppio-server/src/store/tx.rs) in the same transaction. Clients cannot see changes that skip this step.
- Never lose a highlight. If a user's anchor fails, try the quote and context, then store the highlight unanchored. Never delete or repoint content that a highlight depends on. Keep offsets in UTF-16 code units across clients.
- Make writes safe to retry. A second identical outbox request must succeed without duplicating work or changing state. Preserve pending requests during upgrades and recovery. Advance the sync cursor in the transaction that applies its rows.
- Never edit a shipped migration. Add the next numbered SQL file in [migrations](crates/doppio-server/migrations), register it in `MIGRATIONS` in [store/mod.rs](crates/doppio-server/src/store/mod.rs), and add its SHA-256 digest to `SHIPPED` in [store/tests.rs](crates/doppio-server/src/store/tests.rs). Migrations run with foreign keys off and must pass `foreign_key_check` before commit.
- Add each new stored enum value to its lookup table in a migration, even if nothing else changes. An older server must refuse that database.

## Compatibility

- Installed clients may have weeks of pending writes. Only add to `/api/v1`. Put incompatible changes in a parallel `/api/v2`. Preserve `/api/v1/images/...` because saved HTML contains that path.
- Start API changes in [types.rs](crates/doppio-server/src/api/types.rs), then [regenerate OpenAPI and the web types](CONTRIBUTING.md#change-the-api). The compatibility test compares v1 with the last release. Keep that baseline intact until release.
- Raise `VERSION` in [web/src/replica/db.ts](web/src/replica/db.ts) when the web app starts using a new field or change kind, or queues a new request kind. The upgrade must reread the library and keep the outbox.
- For Android schema changes or newly consumed fields or change kinds, raise the Room version in [Library.kt](android/app/src/main/kotlin/doppio/android/store/Library.kt). Register the migration, end it with `readAgain()`, and check in the exported schema under `android/app/schemas`.

## Network and credentials

- Route all outbound server web requests through the [fetcher](crates/doppio-server/src/fetch). Check mail server addresses with the same resolver. Keep `DOPPIO_ALLOW_PRIVATE_NETWORK` confined to tests.
- Treat fetched content as untrusted. Only send article HTML to a client after `doppio_ingest` sanitizes it. Keep `doppio-ingest` free of I/O.
- Never log passwords, session secrets, or API tokens. Never persist raw account passwords, session secrets, or API tokens on the server. Store hashes. Only [mail/passwords.rs](crates/doppio-server/src/mail/passwords.rs) may write a mailbox app password, in a separate file outside SQLite. Keep credentials out of replicas, outboxes, screenshots, and test data. Use synthetic credentials for tests.
- Keep the existing client credential boundaries. The web app uses an HttpOnly cookie. The extension keeps the token away from page scripts. Android protects its device token with the Android Keystore.

## Code and tests

- Keep `web/src/sync` independent of `web/src/ui`. Reuse the web reader's anchor logic in Android. Follow [the web design guide](web/DESIGN.md) for screen changes.
- Ask before adding a dependency. Choose the most widely used, best maintained option.
- Fix the cause and remove dead code in the same change. Comment only what the code cannot say. Use no em dashes in code, comments, docs, or UI text.
- No mocks. Server integration tests start the real server on a real port with a SQLite file. Serve test content over HTTP. Unit test web logic. Cover visible web changes with Playwright against the real binary and Android screens with device tests. Screenshot fixtures do not replace behavior tests.
- Name each test after the behavior, for example `a_second_user_cannot_read_the_first_users_document`. Assert what the user sees and what must never happen.

## Commits

- Commit to `main`. Each commit must build and pass its tests.
- Stage named paths. Never use `git add -A`.
- Write a short imperative subject. Explain why in the body. Omit attribution lines.
