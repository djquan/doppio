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

mkdir "$root"/{receiver,sender,work,out,restore}
export TMPDIR="$root/work" GNUPGHOME="$root/receiver"
DOPPIO_DATA_DIR="$root/data" DOPPIO_BACKUP_DIR="$root/backups" DOPPIO_LISTEN=127.0.0.1:0 \
    "$DOPPIO_BIN" serve > /dev/null 2>&1 &
pid=$!
for ((i=0; i<200; i++)); do
    if compgen -G "$root/backups/doppio-*.db" > /dev/null; then break; fi
    kill -0 "$pid"
    sleep 0.1
done
kill "$pid"
wait "$pid"
pid=
copies=("$root"/backups/doppio-*.db)
snapshot=${copies[0]}
test -s "$snapshot"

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
if gpg --batch --decrypt "$out" > /dev/null; then exit 1; fi

export GNUPGHOME="$root/receiver"
gpg --batch --output "$root/archive.tar" --decrypt "$out"
tar -xf "$root/archive.tar" -C "$root/restore"
cmp "$snapshot" "$root/restore/doppio.db"
"$DOPPIO_BIN" stage-backup "$root/restore/doppio.db" "$root/retested"
cmp "$snapshot" "$root/retested/doppio.db"
echo "The public-only export, failure checks and private restore passed."
