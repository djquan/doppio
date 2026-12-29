#!/usr/bin/env bash
# Rehearse locally. Only ciphertext goes to the destination filesystem.
set -euo pipefail
umask 077
unset TAR_OPTIONS

if (( $# < 3 || $# > 4 )); then
    echo "usage: encrypt-backup.sh SNAPSHOT RECIPIENT_FINGERPRINT OUTPUT.tar.gpg [FILES_DIRECTORY]" >&2
    exit 2
fi
snapshot=$1
recipient=$2
output=$3
if [[ ! $recipient =~ ^([a-fA-F0-9]{40}|[a-fA-F0-9]{64})$ ]]; then
    echo "Supply the full recipient fingerprint without spaces." >&2
    exit 2
fi
if [[ $output != *.tar.gpg || -e $output || -L $output ]]; then
    echo "Choose an unused output name ending in .tar.gpg." >&2
    exit 2
fi

local_dir=$(mktemp -d -- "${TMPDIR:-/tmp}/doppio-stage.XXXXXXXXXX")
remote_dir=
cleanup() {
    rm -rf -- "$local_dir"
    if [[ -n $remote_dir ]]; then rm -rf -- "$remote_dir"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

"${DOPPIO_BIN:-doppio}" stage-backup "$snapshot" "$local_dir/checked" "${@:4}"
remote_dir=$(mktemp -d -- "$(dirname -- "$output")/.doppio-export.XXXXXXXXXX")
tar -C "$local_dir/checked" -cf - -- doppio.db files |
    gpg --no-options --batch --no-tty --no-auto-key-locate --no-auto-key-retrieve \
        --no-encrypt-to --recipient "$recipient" --output - --encrypt > "$remote_dir/archive"
test -s "$remote_dir/archive"
sync "$remote_dir/archive"
# Do not overwrite a concurrent run's archive, even if both started with an unused name.
ln -T -- "$remote_dir/archive" "$output"
sync "$(dirname -- "$output")"
echo "Encrypted backup complete."
