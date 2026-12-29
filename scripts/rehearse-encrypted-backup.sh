#!/usr/bin/env bash
# Run on the recovery host after independently verifying the archive's provenance.
set -euo pipefail
umask 077
unset TAR_OPTIONS

if (( $# < 1 || $# > 2 )); then
    echo "usage: rehearse-encrypted-backup.sh TRUSTED_ARCHIVE.tar.gpg [NEW_RESTORE_DIRECTORY]" >&2
    exit 2
fi
if (( $# == 2 )) && [[ -e $2 || -L $2 ]]; then
    echo "Choose a new restore directory." >&2
    exit 2
fi

work=$(mktemp -d -- "${TMPDIR:-/tmp}/doppio-rehearsal.XXXXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM

# Decryption can fail after emitting plaintext. Wait for the integrity check before extraction.
gpg --no-options --batch --no-tty --no-auto-key-locate --no-auto-key-retrieve \
    --output "$work/backup.tar" --decrypt -- "$1"
mkdir -- "$work/source"
tar -xf "$work/backup.tar" -C "$work/source" --no-same-owner --no-same-permissions -- doppio.db files
"${DOPPIO_BIN:-doppio}" stage-backup "$work/source/doppio.db" "${2-"$work/checked"}"
if (( $# == 1 )); then
    echo "Encrypted restore verified. No restore directory requested."
fi
