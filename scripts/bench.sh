#!/bin/sh
# Seeds 50,000 documents and 20,000 highlights for one person, then prints p50 and p95
# server time for each endpoint against the budgets in docs/architecture.md.
# Set DOPPIO_BENCH_DOCUMENTS and DOPPIO_BENCH_HIGHLIGHTS for a smaller run.
set -eu
cd "$(dirname "$0")/.."
# The test server starts the program itself to parse pages.
cargo build --locked --release -q -p doppio-server --bin doppio
exec cargo run --locked --release -q -p doppio-server --example bench
