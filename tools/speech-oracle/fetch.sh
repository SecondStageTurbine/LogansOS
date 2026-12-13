#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# OT-126 speech S0: fetch the fixture clips and reference models into a cache
# directory and verify every file against its pinned SHA-256 (sources.tsv).
# Nothing fetched here is committed. A hash mismatch stops the
# script before anything is extracted or used.
#
# Usage: tools/speech-oracle/fetch.sh [cache-dir]   (default: $HOME/.cache/neo-speech-oracle)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cache="${1:-${SPEECH_CACHE:-$HOME/.cache/neo-speech-oracle}}"
mkdir -p "$cache"

get() { # url dest sha256
    local url="$1" dest="$2" want="$3"
    if [ ! -f "$dest" ] || [ "$(sha256sum "$dest" | cut -d' ' -f1)" != "$want" ]; then
        mkdir -p "$(dirname "$dest")"
        curl -sSfL --retry 3 -o "$dest.part" "$url"
        mv "$dest.part" "$dest"
    fi
    local got
    got="$(sha256sum "$dest" | cut -d' ' -f1)"
    if [ "$got" != "$want" ]; then
        echo "speech-oracle: SHA-256 mismatch for $dest: got $got, want $want" >&2
        exit 1
    fi
}

while IFS=$'\t' read -r file sha src _lic; do
    case "$file" in ''|'#'*) continue ;; esac
    get "$src" "$cache/$file" "$sha"
    case "$file" in
        *.tar.bz2)
            dir="$cache/${file%.tar.bz2}"
            [ -d "$dir" ] || tar --no-same-owner -xjf "$cache/$file" -C "$cache"
            ;;
    esac
done < "$here/sources.tsv"
echo "speech-oracle: fixtures and models verified in $cache"
