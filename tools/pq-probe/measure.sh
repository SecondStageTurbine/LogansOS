#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# OT-129 rung 2b.0: measure what the signed-manifest verifier adds to a
# linked image, and how much stack one verification uses, for each image
# target.
#
# Usage: tools/pq-probe/measure.sh
# Needs: the repo's nightly toolchain with rust-src, gcc, binutils (size).
#
# What it prints, per target:
#   - text/data/bss of the probe library without and with the verifier
#     (`size -t` over the archive; text includes read-only data). The
#     difference is what the verifier adds after link-time optimisation.
#   - the stack high-water mark of one run: anchor the fixture root, verify
#     the fixture release, check its kernel artifact, apply the fixture
#     rotation. rc=0 means every step was accepted.
#   - the same run with one byte of the release changed: it must be refused
#     (rc=3).
#
# The image targets are x86-64 code with no operating-system dependency, so
# the static library links into a host program and runs there. It runs in
# the release profile; a dev-profile figure needs PROFILE=dev (see below).
#
# It uses the repo's Cargo.lock, so the versions measured are the pinned ones.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
profile="${PROFILE:-release}"
profile_dir="$profile"; [ "$profile" = dev ] && profile_dir=debug

cp "$root/Cargo.lock" "$here/Cargo.lock"
mkdir -p "$work/in"
(cd "$root" && cargo run --quiet -p signed-manifest-tests --example dump-fixture -- "$work/in")
cp -r "$work/in" "$work/tampered"
printf '\x00' | dd of="$work/tampered/release.bin" bs=1 seek=100 conv=notrunc 2>/dev/null

build() { # target-json features-or-empty target-dir
  (cd "$here" && RUSTFLAGS='--cfg curve25519_dalek_backend="serial"' \
    cargo build --quiet --profile "$profile" ${2:+--features "$2"} --target "$1" \
      -Zbuild-std=core,compiler_builtins,alloc -Zbuild-std-features=compiler-builtins-mem \
      -Zjson-target-spec --target-dir "$3")
}

for target in "$root/kernel/x86_64-neoplutarch.json" "$root/userland/x86_64-neoplutarch-user.json"; do
  name="$(basename "$target" .json)"
  build "$target" "" "$work/base"
  build "$target" verify "$work/with"
  base="$work/base/$name/$profile_dir/libpq_probe.a"
  with="$work/with/$name/$profile_dir/libpq_probe.a"
  echo "== $name ($profile)"
  size -t "$base" | tail -1 | awk '{printf "  baseline:      text=%d data=%d bss=%d\n", $1, $2, $3}'
  size -t "$with" | tail -1 | awk '{printf "  with verifier: text=%d data=%d bss=%d\n", $1, $2, $3}'
  echo "  added text: $(( $(size -t "$with" | tail -1 | awk '{print $1}') - $(size -t "$base" | tail -1 | awk '{print $1}') )) bytes"
  gcc -O1 -no-pie -o "$work/h_$name" "$here/harness.c" "$with" -lpthread
  # The fixture must be accepted (exit 0) and the tampered release refused
  # (the harness exits with the verifier's code). Either going the other
  # way fails the script.
  echo -n "  "; "$work/h_$name" "$work/in" "fixture "
  echo -n "  "
  if "$work/h_$name" "$work/tampered" "tampered"; then
    echo "measure.sh: the tampered release was ACCEPTED on $name" >&2
    exit 1
  fi
done
rm -f "$here/Cargo.lock"
