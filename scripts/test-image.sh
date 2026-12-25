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
work=$(mktemp -d "${TMPDIR:-/tmp}/doppio-image-test.XXXXXX")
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

mkdir -m 0700 "$work/data"
docker run -d --name "$name" --read-only --cap-drop ALL --security-opt no-new-privileges \
  --user "$(id -u):$(id -g)" -p 127.0.0.1::7380 -v "$work/data:/data" "$image" > /dev/null || die "docker run"
locate() { url=http://$(docker port "$name" 7380/tcp | head -1); }
locate
api=$url/api/v1
eventually 20 curl -fsS "$api/status" || die "the server answers"
echo "PASS  the server answers"

[ "${1:-}" = --no-build ] || expect "it says which commit it was built from" \
  sh -c "curl -fsS '$api/status' | jq -e '.version == \"${DOPPIO_REVISION:-test}\"'"
healthy() { [ "$(docker inspect --format '{{.State.Health.Status}}' "$name")" = healthy ]; }
expect "its own health check passes" docker exec "$name" /usr/local/bin/doppio health
expect "Docker reports it healthy" eventually 45 healthy
expect "the web app is served" sh -c "curl -fsS '$url/' | grep -q '<title>Doppio'"
expect "the service worker is served" curl -fsS -o /dev/null "$url/sw.js"
license_served() { curl -fsS "$url/licenses/$1" | cmp - "$2"; }
expect "the project license is served" license_served LICENSE.txt "$root/LICENSE"
for font in Literata SchibstedGrotesk; do
  expect "the $font license is served" license_served "$font-OFL.txt" "$root/licenses/$font-OFL.txt"
done

token=$(docker logs "$name" 2>&1 | grep -o 'dps_[[:alnum:]_-]*' | head -1)
json() { curl -fsS -b "$work/jar" -c "$work/jar" -H 'content-type: application/json' -H "origin: $url" "$@"; }
password=$(head -c 18 /dev/urandom | base64)
expect "the setup token from the log makes the first account" json -X POST "$api/setup" \
  -d "$(jq -n --arg t "$token" --arg p "$password" '{setup_token: $t, username: "tester", password: $p}')"

hex=$(printf '%012x' "$(date +%s%3N)")
id=${hex:0:8}-${hex:8:4}-7000-8000-000000000001
page=https://en.wikipedia.org/wiki/Espresso
expect "a page can be saved" json -X PUT "$api/documents/$id" \
  -d "$(jq -n --arg u "$page" --argjson at "$(date +%s%3N)" '{url: $u, at: $at}')"
ready() { json "$api/documents/$id" | jq -e '.content_state == "ready" and .word_count > 500'; }
expect "the page arrives over HTTPS, checked against the image's certificates" eventually 30 ready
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
locate
api=$url/api/v1
expect "it starts again" eventually 20 curl -fsS "$api/status"
expect "the account and the article are still there" eventually 5 ready
# A day later, as far as the names of the copies tell.
docker stop "$name" > /dev/null
rm -f "$work"/data/backups/doppio-*.db
docker start "$name" > /dev/null
backup() { ls "$work"/data/backups/doppio-*.db; }
expect "it backs up the database" eventually 20 backup
restored() {
  mkdir -m 0700 "$work/restored" && cp "$(backup)" "$work/restored/doppio.db" || return 1
  docker rm -f "$name" > /dev/null
  docker run -d --name "$name" --read-only --cap-drop ALL --security-opt no-new-privileges \
    --user "$(id -u):$(id -g)" -p 127.0.0.1::7380 -v "$work/restored:/data" "$image" > /dev/null || return 1
  locate
  api=$url/api/v1
  eventually 20 ready
}
expect "the account and the article come back from the backup" restored
expect "nothing but the data directory was needed" test -s "$work/data/doppio.db"

exit "$failed"
