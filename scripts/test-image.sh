#!/usr/bin/env bash
# Builds the Docker image and runs it as a deployment would: a read-only root, no capabilities,
# a data directory owned by an ordinary user, and real requests over the published port.
#
# usage: scripts/test-image.sh [--no-build]
# environment: IMAGE (default doppio-image-test), DOPPIO_REVISION, CARGO_BUILD_JOBS
# needs: docker, curl, jq, and the Internet for the one check that fetches a public page
set -uo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
image=${IMAGE:-doppio-image-test}
name=doppio-image-test-$$
work=$(mktemp -d "${TMPDIR:-/tmp}/doppio-image-test.XXXXXX") || exit 1
failed=0
cleanup() {
  docker rm -f "$name" > /dev/null 2>&1
  rm -rf "$work"
}
trap cleanup EXIT

expect() { # description, command...
  local what=$1
  shift
  if "$@" > /dev/null 2>&1; then echo "PASS  $what"; else echo "FAIL  $what"; failed=1; fi
}
die() { echo "FAIL  $1" >&2; docker logs "$name" 2>&1 | sed -E 's/dps_[[:alnum:]_-]+/dps_…/' | tail -20; exit 1; }
eventually() { # seconds, command...
  local until=$((SECONDS + $1))
  shift
  until "$@" > /dev/null 2>&1; do
    [ "$SECONDS" -lt "$until" ] || return 1
    sleep 0.3
  done
}

pinned() { awk -v tool="$1" '$1 == tool { print $2 }' "$root/.tool-versions"; }
expect "Rust is the version in .tool-versions" grep -qx "ARG RUST_VERSION=$(pinned rust)" "$root/Dockerfile"
expect "Node is the version in .tool-versions" grep -qx "ARG NODE_VERSION=$(pinned nodejs)" "$root/Dockerfile"

if [ "${1:-}" != --no-build ]; then
  args=(--build-arg "DOPPIO_REVISION=${DOPPIO_REVISION:-test}")
  [ -z "${CARGO_BUILD_JOBS:-}" ] || args+=(--build-arg "CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
  docker build "${args[@]}" -t "$image" "$root" > "$work/build.log" 2>&1 \
    || { tail -30 "$work/build.log"; die "docker build"; }
fi
expect "the image is under 100 MB" test "$(docker image inspect --format '{{.Size}}' "$image")" -lt 100000000

locate() {
  url=http://$(docker port "$name" 7380/tcp | head -1) || return 1
  api=$url/api/v1
}
start() {
  docker run -d --name "$name" --read-only --cap-drop ALL --security-opt no-new-privileges \
    --user "$(id -u):$(id -g)" -p 127.0.0.1::7380 -v "$1:/data" \
    -v "$work/backups:/backups" -e DOPPIO_BACKUP_DIR=/backups "$image" > /dev/null && locate
}
mkdir -m 0700 "$work/data" "$work/backups" || die "create data and backup directories"
start "$work/data" || die "docker run"
eventually 20 curl -fsS "$api/status" || die "the server answers"
echo "PASS  the server answers"

revision() { curl -fsS "$api/status" | jq -e --arg rev "${DOPPIO_REVISION:-test}" '.version == $rev'; }
if [ "${1:-}" != --no-build ] || [ -n "${DOPPIO_REVISION:-}" ]; then
  expect "it says which commit it was built from" revision
fi
healthy() { [ "$(docker inspect --format '{{.State.Health.Status}}' "$name")" = healthy ]; }
expect "its own health check passes" docker exec "$name" /usr/local/bin/doppio health
expect "Docker reports it healthy" eventually 45 healthy
web_app() { curl -fsS "$url/" | grep '<title>Doppio'; }
expect "the web app is served" web_app
expect "the service worker is served" curl -fsS -o /dev/null "$url/sw.js"
license_served() { curl -fsS "$url/licenses/$1" | cmp - "$2"; }
expect "the project license is served" license_served LICENSE.txt "$root/LICENSE"
for font in Literata SchibstedGrotesk; do
  expect "the $font license is served" license_served "$font-OFL.txt" "$root/licenses/$font-OFL.txt"
done

token=$(docker logs "$name" 2>&1 | grep -o 'dps_[[:alnum:]_-]*' | head -1)
json() { curl -fsS -b "$work/jar" -c "$work/jar" -H 'content-type: application/json' -H "origin: $url" "$@"; }
setup() {
  { printf '%s\n' "$token"; head -c 18 /dev/urandom | base64; } |
    jq -Rn '{setup_token: input, username: "tester", password: input}' |
    json -X POST "$api/setup" --data-binary @-
}
expect "the setup token from the log makes the first account" setup

hex=$(printf '%012x' "$(date +%s%3N)")
prefix=${hex:0:8}-${hex:8:4}-7000-8000-00000000000
id=${prefix}1
page=https://en.wikipedia.org/wiki/Espresso
expect "a page can be saved" json -X PUT "$api/documents/$id" \
  -d "$(jq -n --arg u "$page" --argjson at "$(date +%s%3N)" '{url: $u, at: $at}')"
ready() { json "$api/documents/$id" | jq -e '.content_state == "ready" and .word_count > 500'; }
expect "the page arrives over HTTPS, checked against the image's certificates" eventually 30 ready
mark=${prefix}2
expect "a highlight and note can be saved" json -X PUT "$api/highlights/$mark" \
  -d "$(jq -n --arg doc "$id" --argjson at "$(date +%s%3N)" \
    '{document_id: $doc, quote: "Espresso", note: "Try a finer grind", at: $at}')"
annotated() {
  json "$api/highlights" | jq -e --arg mark "$mark" --arg doc "$id" \
    '.highlights | length == 1 and (.[0] | .id == $mark and .document_id == $doc and
      .quote == "Espresso" and .note == "Try a finer grind")'
}
pdf="$root/crates/doppio-ingest/tests/fixtures/pdf/paper.pdf"
file=${prefix}3
expect "a PDF can be uploaded" curl -fsS -b "$work/jar" -H "origin: $url" \
  -H 'content-type: application/octet-stream' --data-binary "@$pdf" -X PUT \
  "$api/documents/$file/file?name=paper.pdf&at=$(date +%s%3N)"
original() { curl -fsS -b "$work/jar" "$api/documents/$file/file" | cmp - "$pdf"; }
refused() {
  curl -s -b "$work/jar" -H "origin: $url" -H 'content-type: application/json' \
    -X POST "$api/subscriptions/discover" -d "{\"url\": \"$1\"}" | jq -e '.error.message | test("private network")'
}
expect "an address on the home network is refused" refused http://192.168.0.1/
expect "the container's own address is refused" refused http://127.0.0.1:7380/

started=$(date +%s%3N)
docker stop -t 30 "$name" > /dev/null
expect "it stops within 5 seconds" test $(($(date +%s%3N) - started)) -lt 5000
expect "it stops cleanly" test "$(docker inspect --format '{{.State.ExitCode}}' "$name")" = 0
docker start "$name" > /dev/null
locate || die "locate the restarted container"
expect "it starts again" eventually 20 curl -fsS "$api/status"
expect "the account and the article are still there" eventually 5 ready
expect "the article still has its highlight and note" annotated
expect "the original PDF is still there" original
# A day later, as far as the names of the copies tell.
docker stop "$name" > /dev/null
rm -f "$work"/backups/doppio-*.db || die "clear the initial test snapshot"
docker start "$name" > /dev/null
backup() { ls "$work"/backups/doppio-*.db; }
expect "it backs up the database" eventually 20 backup
copied() { cmp "$pdf" "$work"/backups/files/*; }
expect "it backs up the original PDF" eventually 20 copied
verify() {
  local copy
  copy=$(backup) || return 1
  docker run --rm --network none --read-only --cap-drop ALL \
    --user "$(id -u):$(id -g)" -v "$work/backups:/backups:ro" \
    "$image" verify-backup "/backups/${copy##*/}"
}
expect "the read-only backup passes verification" verify
restored() {
  docker rm -f "$name" > /dev/null || return 1
  mkdir -m 0700 "$work/restored" && cp "$(backup)" "$work/restored/doppio.db" || return 1
  cp -R "$work/backups/files" "$work/restored/" || return 1
  start "$work/restored" || return 1
  eventually 20 ready
}
expect "the account and the article come back from the backup" restored
expect "the restored article has its highlight and note" annotated
expect "the restored PDF matches the upload byte for byte" original

exit "$failed"
