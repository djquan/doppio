#!/usr/bin/env bash
# Builds and tests the image for the commit that is checked out, and tags it with that commit.
#
# It runs the server's tests and those of the image. Run the web app's own two suites before it.
#
# usage: scripts/release.sh
# environment: CARGO_BUILD_JOBS
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "$(git status --porcelain)" ]; then
  echo "Commit first. The image is named after the commit." >&2
  exit 1
fi
# These compare with the last release, so they come before a new one takes its place.
cargo test -q --workspace --locked
if ! cmp -s openapi.json crates/doppio-server/tests/server/released-openapi.json; then
  cat >&2 <<'EOT'
The API grew since the last release. From this release on clients rely on it, so run
  cp openapi.json crates/doppio-server/tests/server/released-openapi.json
and commit that.
EOT
  exit 1
fi

npm --prefix web/tools/openapi ci --silent
npm --prefix web run --silent gen:api
if ! git diff --exit-code --stat web/src/api; then
  echo "The web types were older than openapi.json. Look at them and commit." >&2
  exit 1
fi

revision=$(git rev-parse --short=12 HEAD)
IMAGE=doppio:$revision DOPPIO_REVISION=$revision scripts/test-image.sh
echo "doppio:$revision is ready"
