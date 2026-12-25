#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# Makes fixtures/ed25519.txt: the fixture's Ed25519 public keys and
# signatures, produced by OpenSSL, not by the code under test.
#
# Usage: tools/signed-manifest-tests/fixtures/make-fixtures.sh
# Needs: openssl (3.x), od, cargo. Ed25519 signing is deterministic, so a
# re-run gives the same file.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
out="$here/ed25519.txt"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# A PKCS#8 Ed25519 private key is this fixed 16-byte prefix and the 32-byte seed.
pem() { # name seed-byte
  local der
  der="302e020100300506032b657004220420$(printf "%.0s$2" $(seq 32))"
  # shellcheck disable=SC2059  # the format string is the hex, as \x escapes
  printf "$(printf '%s' "$der" | sed 's/../\\x&/g')" |
    openssl pkey -inform DER -out "$work/$1.pem"
}
pem root_a 11
pem release_1 21
pem root_b 31
pem release_2 41

hex() { od -An -v -tx1 "$1" | tr -d ' \n'; }
{
  echo "# Made by make-fixtures.sh with $(openssl version | cut -d' ' -f1-2). Do not edit."
  for key in root_a release_1 root_b release_2; do
    openssl pkey -in "$work/$key.pem" -pubout -outform DER | tail -c 32 > "$work/$key.pub"
    echo "public.$key = $(hex "$work/$key.pub")"
  done
} > "$out"

# The messages contain the public keys just written.
(cd "$root" && cargo run --quiet -p signed-manifest-tests --example fixture-messages -- "$work")

sign() { # entry-name key message
  openssl pkeyutl -sign -rawin -inkey "$work/$2.pem" -in "$work/$3.msg" -out "$work/sig"
  echo "signature.$1 = $(hex "$work/sig")" >> "$out"
}
sign root_v1.by_root_a root_a root_v1
sign release.by_release_1 release_1 release
sign root_v2.by_root_b root_b root_v2
sign root_v2.by_root_a root_a root_v2
echo "wrote $out"
