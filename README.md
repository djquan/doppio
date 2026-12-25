# Doppio

A double shot: a feed reader and a highlight manager in one cup. Self-hosted, for one household, fast, and usable offline on a phone.

- Follow RSS, Atom and JSON feeds, and save any web page.
- Read your newsletters next to your feeds, from a mailbox that receives them.
- Save the page you are on from Chrome, also when it is behind a login.
- Read PDFs and EPUBs, as text that fits the screen or as the original pages.
- Highlight and annotate while you read, and see five of your highlights again each day.
- Everything the web app does goes through a documented API.
- Let an AI assistant such as Claude search, read and file your library.

Read about the [architecture](docs/architecture.md), [contributing](CONTRIBUTING.md) or [reporting a security issue privately](SECURITY.md).

## Run it

Create two directories that your user can write to, preferably on separate disks. Replace the two host paths below with their absolute paths.

```sh
docker build -t doppio .
docker run -d --name doppio --restart unless-stopped \
  -p 127.0.0.1:7380:7380 -v /path/to/data:/data -v /path/on/another/disk:/backups \
  -e DOPPIO_BACKUP_DIR=/backups --user "$(id -u):$(id -g)" doppio
docker logs doppio
```

Only the Docker host can connect to the published port. On that host, open [Doppio](http://127.0.0.1:7380), paste the setup token from the first start's log and make the admin account. Keep the token private. The admin invites everyone else from Settings.

Phones install the app and work offline only over HTTPS, because browsers require it. Put Doppio behind something that has a certificate, such as Tailscale Serve or a reverse proxy. Choose an address that can stay. An installed app, its offline copy and its unsent changes belong to the address, so a new one means installing again.
[deploy/compose.yaml](deploy/compose.yaml) runs it behind Tailscale Serve.

| Variable | Default in the image | Meaning |
| --- | --- | --- |
| `DOPPIO_LISTEN` | `0.0.0.0:7380` | Address and port |
| `DOPPIO_DATA_DIR` | `/data` | The database, the image cache and the passwords of mailboxes |
| `DOPPIO_BACKUP_DIR` | `/data/backups` | Copies of the database and of saved PDFs and EPUBs |
| `DOPPIO_FEED_RETENTION_DAYS` | `90` | Days until a feed article is removed, read or not, unless you moved, tagged or highlighted it. `0` keeps everything |
| `DOPPIO_IMAGE_CACHE_MB` | `2048` | The most disk the image cache uses |

## Newsletters

Settings, Newsletters connects a mailbox. Every mail in the folder you choose becomes an article, and every sender becomes a feed that you can rename, file or stop showing.

Use a mailbox of its own for this, because Doppio shows everything that arrives in the folder. A free second account will do, or a folder that a filter fills. You need an app password, which most providers offer once two-step sign-in is on. Gmail, Fastmail and iCloud work, and so does any provider with IMAP over TLS. Outlook.com, Hotmail and Live do not, because Microsoft no longer lets other programs sign in with a password.

Doppio only reads. It never changes, marks, moves or deletes a mail. It looks every 10 minutes. The images in a mail are loaded through your Doppio when you read it, so a sender can see that a mail was opened, but not by whom or where.

## Browser extension

Your Doppio serves the extension that fits it, for Chrome on a computer. Settings, Account has the download, the steps to load it, and the API token it needs. Chrome does not update an extension that is loaded this way. To update it, replace the folder's contents and press the reload button in `chrome://extensions`. The connection stays, because Chrome knows the extension by its folder. The popup says when your Doppio has a newer version than the one that runs.

One press of the button, or Alt+Shift+D, saves the page as you see it to your inbox. A page that is in Doppio already keeps the copy you sent before, until you press Replace copy. The extension can read a page only at that moment, and asks Chrome for lasting access to one place, your Doppio. Connecting Kindle adds one more, below. It cannot save the pictures that need your login, or what a page keeps inside frames and web components.

## Kindle highlights

The browser extension can bring your highlights and notes from Kindle books. It needs a token that may change things, not a read-only one.

1. Open the settings of the extension (press the button, then connect Doppio if you have not yet).
2. Under Kindle highlights, choose your Amazon and press Connect Kindle. Chrome asks whether the extension may read that one address.
3. If you are not signed in there, the extension says so. Open your notebook from its settings and sign in on Amazon's own page. The sync goes on by itself.

The first sync reads every book, at one page every two seconds, so a large library takes some minutes. After that the extension syncs once a day while Chrome runs, and reads only the books with new notes. Each book is read again after 30 days. Sync now does it at once, and Read every book again finds what Amazon's dates do not show, such as a changed note.

Your books are under Highlights, with cover, author and passages in the order of the book. Search finds them too.

What happens to a change:

- What you edit, tag or delete in Doppio stays that way. If you change a note both in Kindle and in Doppio, both texts are kept.
- What you delete in Kindle stays in Doppio. A page that loaded badly looks the same as a deletion, and must not cost you a highlight. Delete it in Doppio too.
- If you delete a highlight in Doppio, it does not come back.

What it cannot do:

- Publishers limit how much of a book Amazon hands out, often to a tenth. Past that, Amazon shows a highlight cut short or without text. The extension says how many it could not read.
- Books and documents that you sent to your Kindle yourself are not in Amazon's notebook, so they do not come.
- Amazon gives one date for a whole book. New highlights get that date.
- It keeps one Amazon account apart from another only roughly. If the notebook shows none of the books it knows, it stops and asks. Someone else's notebook that shares a book with yours is not noticed, so sync in your own Chrome profile.
- It never signs in for you, never sees your password, and stops when Amazon asks whether you are a person. Only you can answer that, on Amazon's page.
- It reads a web page that Amazon can change on any day. Then it stops and says so, and needs an update. Nothing in Doppio is lost.

**What Amazon says about this.** Its conditions of use do not allow "data mining, robots, or similar data gathering and extraction tools", and this likely counts as one, even though it reads only your own notes. The extension goes slowly and gives its name (`Agent/Doppio`) with each request, as Amazon asks of software that acts for a person. Amazon could still block it, or limit or close your account. Connect only if you accept that.

Once a page is saved, select text on it to highlight it. A small bar offers the four colors, a note, and a way to stop. Click a highlight to change its color, write a note, delete it or open it in Doppio. Highlights you made before are painted when you press the button again. Alt+Shift+H highlights the selection at once, and saves the page first if you have not. Highlighting goes on until you leave the page. What is not saved after two seconds is underlined with a wave until it is, and the browser asks before you leave the page with it. It is kept in the page only, so do not close it before you tried again. If you deleted a highlight in Doppio in the meantime, it stays deleted, unless you typed a note on the page that was not saved yet.

The extension needs a token with full access. A read-only one is refused when you connect.

## AI assistants

An assistant that speaks MCP over HTTP can use your library at `/mcp`. It must run on a device that can open your Doppio, such as Claude Code or Codex on your laptop. The connectors of claude.ai call from outside and cannot reach a private server.

Create a token in Settings, Account. A read-only one can search and read. One with full access can also save pages, follow feeds, move and tag articles, and highlight. No tool deletes anything. For Claude Code, with the token in the variable `DOPPIO_TOKEN`:

```sh
claude mcp add --scope user --transport http doppio https://doppio.example.net/mcp --header "Authorization: Bearer $DOPPIO_TOKEN"
```

For Codex, which reads the variable each time it starts:

```sh
codex mcp add doppio --url https://doppio.example.net/mcp --bearer-token-env-var DOPPIO_TOKEN
```

What the assistant reads goes to the company that runs its model. Articles are written by strangers, and one may try to give your assistant orders. A read-only token keeps such an article from changing your library or sending anything out through Doppio.

## Back up and restore

Doppio copies its database to `DOPPIO_BACKUP_DIR` once a day (UTC) and keeps the last 14 copies. It makes another before every upgrade of the database, and never deletes those. Each copy is one complete file, `doppio-<date>.db` or `before-upgrade-from-<version>-<date>.db`. It holds password hashes, so keep it private. It does not hold the password of a mailbox. Those are in the `mailboxes` directory of the data directory, and after a restore Doppio asks for them again if they are gone. Doppio does not start if it cannot write to the directory, and the container turns unhealthy when the newest daily copy is more than three days old.

The PDFs and EPUBs people save are copied too, within an hour, into `files` in the same directory.

Put the directory on another disk, and copy it off the machine as well. The `images` directory is a cache and needs no backup. Do not copy `doppio.db` itself while the server runs, because that can miss recent changes.

To restore a backup:

1. Stop the container.
2. Delete `doppio.db-wal` and `doppio.db-shm` if they exist. They belong to the old database and can damage the restored one.
3. Put the backup in place as `doppio.db`, owned by the user the container runs as.
4. If the `files` directory next to the database is lost too, copy `files` from the backup directory there, with the same owner.
5. Start the container. Each device notices on its next sync and loads the library again. Changes a device had not sent yet are kept. A device also gives back the highlights it has that the backup does not, with their notes and tags, and saves their articles again. That works for articles with a web address and for Kindle books; for other articles, the person is told. Everything else that is newer than the backup is lost, on the devices too. That includes later changes to a note, color or tags if the highlight itself is in the backup, except on a Kindle highlight on which the backup has none of your changes.

## Release, upgrade and go back

`scripts/release.sh` builds the commit that is checked out, tests the image, and tags it `doppio:<commit>`. There is no registry, so send it with `docker save doppio:<commit> | gzip | ssh <server> docker load`, then set `DOPPIO_TAG` and run `docker compose up -d`. Keep the image that ran before. `GET /api/v1/status` says which commit is running.

To go back, set `DOPPIO_TAG` to the commit before. If the newer version had upgraded the database, the older one refuses to start and says so. Then restore the `before-upgrade` copy as described above. Everything since the upgrade is lost, except the highlights that a device gives back.

If the newer version had also raised `VERSION` in `web/src/replica/db.ts`, devices that already took it cannot open their copy with the older app, and give nothing back. They say so, and offer the choice between waiting for the newer version and downloading the library again, which loses their unsent changes. So prefer a fixed new release to going back past such a change.

## Develop

```sh
mise install
npm --prefix web ci
npm --prefix web run build
cargo build
DOPPIO_WEB_DIR=web/dist DOPPIO_DATA_DIR=data target/debug/doppio serve
```

| Check | Command |
| --- | --- |
| Server | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` |
| Web logic and types | `npm --prefix web test`, `npm --prefix web run check` |
| The app in a browser, against the real server | `cargo build --examples --bins`, `npm --prefix web run build`, `npm --prefix web run e2e` |
| The Android app | See [android/README.md](android/README.md) |
| Speed, against the budgets | `scripts/bench.sh` |
| The container image | `scripts/test-image.sh` |

After a change to the API in `crates/doppio-server/src/api`:

```sh
cargo run -q -p doppio-server -- openapi > openapi.json
npm --prefix web/tools/openapi ci
npm --prefix web run gen:api
```

## License

Doppio is available under the [MIT License](LICENSE). The bundled fonts use the SIL Open Font License 1.1. See the notices for [Literata](licenses/Literata-OFL.txt) and [Schibsted Grotesk](licenses/SchibstedGrotesk-OFL.txt).
