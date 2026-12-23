# Working on Doppio

Doppio is a self-hosted reader and highlight manager: a Rust API on SQLite, and a TypeScript web app that works offline. [docs/architecture.md](docs/architecture.md) is the contract for the data model, sync, and API. Read it before changing any of them, and change it in the same commit.

## Rules for data

- **Filter every query on owned rows by `user_id`.** Another person's row is a 404. A new endpoint needs a test that a second user cannot reach the first user's rows.
- **Stamp `rev` on every write to a synced row**, in the same transaction, through the store's one helper. A write that skips it never reaches a phone.
- **Never lose a highlight.** A bad anchor is stored unanchored, not refused. Nothing deletes or repoints content that a highlight is anchored to.
- **Every write can be repeated.** Clients retry from an outbox, so the second identical request must succeed and change nothing.
- **Never edit a migration that has shipped.** Add the next number, and its hash in `store/tests.rs`. Migrations run with foreign keys off and are checked afterwards, so one may make a table anew.
- **A new value of an enum is a migration** that adds a row to its table, even when nothing else changes. That is what stops an older server from reading what it does not know.

## Rules for what is already out there

- An installed app may be weeks older than the server, with requests waiting that it wrote then. **`/api/v1` only grows.** A test compares it with the last release. What cannot be done by adding goes to `/api/v2`, next to v1.
- **Raise `VERSION` in `web/src/replica/db.ts`** when the app starts to use a new field or kind of change, or queues a new kind of request. The app then reads the library again.
- `/api/v1/images/...` is written into stored articles, so that path stays.

## Rules for the network

- All outbound web requests go through the one fetcher in `doppio-server`, and mail servers through its address check. That is what keeps a hostile feed off the home network.
- Everything fetched is untrusted. HTML reaches a client only through `doppio_ingest`'s sanitizer.
- Never log or store a password, a session, or an API token. The one exception is the app password of a mailbox, which only `mail/passwords.rs` writes, to a file of its own outside the database.

## Rules for code

- `doppio-ingest` does no IO. `web/src/sync` does not import from `web/src/ui`.
- The API changes in `crates/doppio-server/src/api/types.rs` first. Then regenerate `openapi.json` and the web types.
- Ask before adding a dependency. Pick the most used, best maintained option.
- Fix the cause, delete dead code in the same change, and comment only what the code cannot say.
- Use no em dashes in code, comments, docs, or UI text.

## Rules for tests

- No mocks. Server tests start the real server on a real port with a real SQLite file, and fetch from a real HTTP server in the test. Web logic gets unit tests. Anything on screen gets a Playwright test against the real binary.
- Name the behavior in a sentence, such as `a_second_user_cannot_read_the_first_users_document`.
- Assert what a user would notice, and what must not happen.

## Commits

- Commit to `main`. Each commit builds and passes its tests.
- Write a short imperative subject and explain why in the body. No attribution lines.
- Stage named paths, never `git add -A`.
