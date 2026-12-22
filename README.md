# Doppio

A double shot: a feed reader and a highlight manager in one cup. Self-hosted, for one household, fast, and usable offline on a phone.

- Follow RSS, Atom and JSON feeds, and save any web page.
- Highlight and annotate while you read.
- Everything the web app does goes through a documented API.

[docs/architecture.md](docs/architecture.md) explains how it is built, and [AGENTS.md](AGENTS.md) how to work on it.

## Run it

```sh
docker build -t doppio .
docker run -d --name doppio --restart unless-stopped \
  -p 7380:7380 -v /path/to/data:/data --user 1000:1000 doppio
docker logs doppio
```

`--user` must own the data directory. The first start prints a setup token in the log. Open the app, paste the token, and make the admin account. The admin invites everyone else from Settings.

Phones install the app and work offline only over HTTPS, because browsers require it. Put Doppio behind something that has a certificate, such as Tailscale Serve or a reverse proxy.

| Variable | Default in the image | Meaning |
| --- | --- | --- |
| `DOPPIO_LISTEN` | `0.0.0.0:7380` | Address and port |
| `DOPPIO_DATA_DIR` | `/data` | The database and the image cache |
| `DOPPIO_FEED_RETENTION_DAYS` | `90` | Days until a feed article is removed, read or not, unless you moved, tagged or highlighted it. `0` keeps everything |
| `DOPPIO_IMAGE_CACHE_MB` | `2048` | The most disk the image cache uses |

To back up, stop the container and copy `doppio.db`, or run `sqlite3 doppio.db ".backup copy.db"` while it runs. Copying the file alone while it runs can miss recent changes. The `images` directory is a cache and needs no backup.

To restore a backup:

1. Stop the container.
2. Delete `doppio.db-wal` and `doppio.db-shm` if they exist. They belong to the old database and can damage the restored one.
3. Put the backup in place as `doppio.db`, owned by the user the container runs as.
4. Start the container. Each device notices on its next sync and loads the library again. Changes a device had not sent yet are kept.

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
| Server | `cargo test --workspace` |
| Web logic and types | `npm --prefix web test`, `npm --prefix web run check` |
| The app in a browser, against the real server | `npm --prefix web run e2e` |
| Speed, against the budgets | `scripts/bench.sh` |
| The container image | `scripts/test-image.sh` |
