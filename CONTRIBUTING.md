# Contributing to Doppio

Report security issues [privately](SECURITY.md). For other bugs, include your version, what you did, what you expected, and what happened. Use sample articles and accounts.

## Set up a checkout

Read [AGENTS.md](AGENTS.md) for the project rules. On Linux, install the Rust and Node versions in [.tool-versions](.tool-versions) with `mise install` or your usual toolchain manager. Install a C compiler, CMake, and the Rust components `rustfmt` and `clippy`. For browser tests, install Chrome and `unzip`. Set `CHROME` if the executable is outside `/usr/bin/google-chrome`.

Run commands from the repository root unless a guide says otherwise. Follow [Develop](README.md#develop) to run the app locally. Use a fresh data directory. Tests start their own servers on local ports.

## Run the checks

Run the checks for the parts you changed. The [CI workflow](.github/workflows/ci.yml) runs on pull requests and pushes to `main`.

### Rust

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

### Web app and Chrome extension

```sh
npm --prefix web ci
npm --prefix web run check
npm --prefix web test
npm --prefix web run build
```

For changes to backup export or recovery, build the debug binary with `cargo build --locked -p doppio-server` and run `scripts/test-encrypted-backup.sh` from the repository root on Linux. It uses Node to upload a PDF and a note to an isolated server. With temporary GnuPG keyrings and GNU tar, it checks encryption, missing originals, a truncated archive, overwrite protection and a byte-for-byte restore. CI runs it before the browser tests.

The build creates `web/dist` and `web/dist-extension`, packages the extension in `web/dist/doppio-extension.zip`, and checks the initial JavaScript size. Rebuild after changes before running Playwright.

```sh
cargo build --locked --examples --bins
npm --prefix web run e2e
```

Run `npm --prefix web run e2e:ci` for the shorter CI suite. It checks reading, highlights, initial sync, offline startup, upgrades and session recovery. The [design guide](web/DESIGN.md) describes the layouts and interaction rules.

### Android, performance, and deployment

- Follow [Android testing](android/README.md#test) for JVM and device tests. CI runs the unit tests and builds an unsigned release APK.
- Run `scripts/bench.sh` to check the [server performance budgets](docs/architecture.md#budgets) against 50,000 documents and 20,000 highlights. A slow group of search queries fails the run.
- After `cargo build --locked --bins` and `npm --prefix web run build`, run `npm --prefix web run bench:reader` to time 320 offline opens in Chrome. Set `CHROME` to the executable if needed. Run each benchmark separately on an idle machine. Compare several runs on the same hardware and browser version.
- The [image rehearsal](#rehearse-a-release) requires Docker, Bash, `curl`, `jq`, and internet access for a live page fetch.

## Change the API

Read [the architecture](docs/architecture.md) first. Update it alongside any data model, sync, or API change. Start with [the Rust types](crates/doppio-server/src/api/types.rs). After changing the types and handlers, regenerate both checked-in outputs.

```sh
cargo run -q --locked -p doppio-server -- openapi > openapi.json
npm --prefix web/tools/openapi ci
npm --prefix web run gen:api
git diff -- openapi.json web/src/api/schema.d.ts
cargo test --workspace --locked
```

Keep [the last release's schema](crates/doppio-server/tests/server/released-openapi.json) unchanged during development. At release time, run compatibility tests against the old baseline before updating it. [The release script](scripts/release.sh) requires the new baseline and generated types to be committed.

## Rehearse a release

Start from a clean checkout. Run the Rust, web and browser checks above. Build a local image tagged with the commit you tested.

```sh
revision=$(git rev-parse --short=12 HEAD)
IMAGE=doppio-rehearsal:$revision DOPPIO_REVISION=$revision scripts/test-image.sh
```

The script starts a container on a loopback port with separate temporary data and backup directories. It saves a page, a highlight, a note and a PDF, then checks them after a restart and a [restore](README.md#restore-a-snapshot) into an empty directory. It removes the container and test data on exit. The image stays local.

For an actual release, run `scripts/release.sh`. If it stops because the API grew, review the changes and follow the [API release steps](#change-the-api) before running it again.

## Refresh README screenshots

Build the web app first. The [Playwright capture suite](web/e2e/screenshots/sizes.spec.ts) uses a synthetic library. It writes the selected screens under `web/screenshots-review/readme`, outside Git.

```sh
OUT=readme SIZES=desktop,phone SCHEMES=light,dark \
  SCREENS=article-highlights,feed,editor,highlights \
  npm --prefix web run screenshots -- sizes.spec.ts
```

Review the captures at full size. Copy only the images already referenced by the README. The following Bash loop replaces those five files.

```sh
for image in docs/screenshots/*.png; do
  cp "web/screenshots-review/readme/$(basename "$image")" "$image"
done
```

## Submit a change

1. Discuss new dependencies before adding them. Include a test for the behavior and cover user-visible changes on the relevant devices.
2. Stage named files and review `git diff --cached` for private data, credentials, and unrelated edits. Write a short imperative commit subject and explain the reason in the body.
3. Open a pull request against `main`. Describe the behavior before and after the change. List the checks you ran and include screenshots with synthetic data for visual changes.
