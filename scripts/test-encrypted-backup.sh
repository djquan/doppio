#!/usr/bin/env bash
# Run from the repository root with a locally built Doppio. Use disposable keyrings only.
set -euo pipefail
umask 077
unset TAR_OPTIONS
export DOPPIO_BIN=${DOPPIO_BIN:-"$PWD/target/debug/doppio"}
root=$(mktemp -d /tmp/doppio-encryption-test.XXXXXXXXXX)
pid=
cleanup() {
    if [[ -n $pid ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" || true
    fi
    for home in receiver sender; do
        gpgconf --homedir "$root/$home" --kill gpg-agent || true
    done
    rm -rf -- "$root"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

mkdir "$root"/{receiver,sender,work,out}
export TMPDIR="$root/work" GNUPGHOME="$root/receiver"
node web/scripts/backup-fixture.ts "$root"
DOPPIO_DATA_DIR="$root/data" DOPPIO_BACKUP_DIR="$root/backups" DOPPIO_LISTEN=127.0.0.1:0 \
    "$DOPPIO_BIN" serve > /dev/null 2>&1 &
pid=$!
for ((i=0; i<200; i++)); do
    copies=("$root"/backups/doppio-*.db)
    if [[ -s ${copies[0]} ]] && "$DOPPIO_BIN" verify-backup "${copies[0]}" > /dev/null 2>&1; then break; fi
    kill -0 "$pid"
    sleep 0.1
done
kill "$pid"
wait "$pid"
pid=
snapshot=${copies[0]}
"$DOPPIO_BIN" verify-backup "$snapshot"

gpg --batch --pinentry-mode loopback --passphrase '' --quick-gen-key 'Doppio backup test <test@doppio.invalid>' default default 1d
fingerprint=$(gpg --batch --with-colons --list-keys | awk -F: '$1=="fpr" && !first { print $10; first=1 }')
gpg --batch --export "$fingerprint" | gpg --batch --homedir "$root/sender" --import
printf '%s:6:\n' "$fingerprint" | gpg --batch --homedir "$root/sender" --import-ownertrust
export GNUPGHOME="$root/sender"
test -z "$(gpg --batch --list-secret-keys --with-colons)"

out="$root/out/my backup.tar.gpg"
script=scripts/encrypt-backup.sh
if "$script" "$snapshot" nobody "$out"; then exit 1; fi
if "$script" "$snapshot" 0000000000000000000000000000000000000000 "$out"; then exit 1; fi
test -z "$(ls -A "$root/out")"
test -z "$(ls -A "$root/work")"
"$script" "$snapshot" "$fingerprint" "$out"
test "$(stat -c %a "$out")" = 600
test -z "$(ls -A "$root/work")"
test "$(ls -A "$root/out" | wc -l)" = 1
if "$script" "$snapshot" "$fingerprint" "$out"; then exit 1; fi
mkdir "$root/incomplete" "$root/incomplete/files"
cp "$snapshot" "$root/incomplete/doppio.db"
tar -C "$root/incomplete" -cf - -- doppio.db files |
    gpg --batch --recipient "$fingerprint" --output "$root/incomplete.tar.gpg" --encrypt
restore=scripts/rehearse-encrypted-backup.sh
if "$restore" "$out" "$root/wrong-key"; then exit 1; fi
test ! -e "$root/wrong-key"
test -z "$(ls -A "$root/work")"

export GNUPGHOME="$root/receiver"
head -c -12 "$out" > "$root/truncated.tar.gpg"
if "$restore" "$root/truncated.tar.gpg" "$root/truncated"; then exit 1; fi
test ! -e "$root/truncated"
test -z "$(ls -A "$root/work")"
if "$restore" "$root/incomplete.tar.gpg" "$root/missing-file"; then exit 1; fi
test ! -e "$root/missing-file"
test -z "$(ls -A "$root/work")"
"$restore" "$out"
test -z "$(ls -A "$root/work")"
"$restore" "$out" "$root/restore"
test "$(stat -c %a "$root/restore")" = 700
if "$restore" "$out" "$root/restore"; then exit 1; fi
cmp "$snapshot" "$root/restore/doppio.db"
test -z "$(ls -A "$root/work")"
"$DOPPIO_BIN" recover-article "$root/restore/doppio.db" reader "$(cat "$root/document-id")" "$root/article"
cmp crates/doppio-ingest/tests/fixtures/pdf/paper.pdf "$root/article/original.pdf"
node -e 'require("node:assert/strict").deepEqual(require(process.argv[1]), require(process.argv[2]))' \
    "$root/expected.json" "$root/article/highlights.json"
echo "The public-only export, failure checks and private restore passed."
