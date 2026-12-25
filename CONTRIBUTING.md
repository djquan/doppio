# Contributing to Doppio

For security issues, follow the [private reporting instructions](SECURITY.md). For other bugs, include the version, what you did, what you expected and what happened. Use sample articles and accounts.

## Set up a checkout

On Linux, install the Rust and Node versions in [.tool-versions](.tool-versions) with `mise install` or your usual toolchain manager. You also need a C compiler, CMake and Google Chrome. If Chrome lives outside `/usr/bin/google-chrome`, set `CHROME` to its executable.

Follow [Develop](README.md#develop) to build and run a local server. Use a fresh data directory. The tests start their own servers on local ports. For the Android SDK and device tests, see [the Android guide](android/README.md).

## Make a change

1. Read [the project rules](AGENTS.md). Before changing storage, sync or the API, read [the architecture](docs/architecture.md) and update it in the same commit. Discuss new dependencies before adding them.
2. Add a test for the behavior. Use real servers and SQLite files for integration tests. Exercise visible changes with Playwright on desktop and phone.
3. Run the relevant [checks](README.md#develop), including `cargo fmt --all --check` for Rust. For API changes, regenerate the schema and web types using the commands there.
4. Review `git diff --cached` for personal data, credentials and unrelated files. Use a short imperative commit subject and explain why the change is needed in the body.
5. Open a pull request against `main`. Describe the behavior before and after the change and list the checks you ran. Include screenshots with synthetic data for visual changes.
