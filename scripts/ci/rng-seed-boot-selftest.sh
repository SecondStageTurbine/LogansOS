#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# Self-test for scripts/ci/rng-seed-boot.sh (review F2, #139): the boot gate
# must never test an image other than the one this run built.
#   1. A failing build stops the job (nonzero), boots nothing, and leaves no
#      stale ISO to boot: a stale boot/neoplutarch.iso and a stale cached case
#      ISO are both present beforehand.
#   2. A kernel whose banner doesn't carry this run's build id fails its case
#      (and the job), even when the rest of its log would pass.
# Runs the script in a scratch copy of its own relative layout, with `cargo`
# and `qemu-system-x86_64` replaced on PATH. No container, QEMU or Rust needed.
#
# Usage: rng-seed-boot-selftest.sh [path/to/rng-seed-boot.sh]
set -euo pipefail

script=$(realpath "${1:-scripts/ci/rng-seed-boot.sh}")
fail=0
check() { # description, then the condition as a command
    local what=$1
    shift
    if "$@"; then echo "SELFTEST ok: $what"; else echo "SELFTEST FAIL: $what"; fail=1; fi
}

scratch() {
    local d
    d=$(mktemp -d)
    mkdir -p "$d/bin" "$d/boot" "$d/target/rng-seed-boot"
    echo "STALE ISO FROM AN EARLIER BUILD" > "$d/boot/neoplutarch.iso"
    echo "STALE CASE ISO" > "$d/target/rng-seed-boot/kernel-rng_rng-jitter-seed.iso"
    # QEMU stand-in: note the launch, write a log that would pass every
    # "seeded" case but carries a WRONG build id, and exit (the gate then
    # judges the log).
    cat > "$d/bin/qemu-system-x86_64" <<'Q'
#!/usr/bin/env bash
echo launched >> qemu.launches
for a in "$@"; do case $a in file:*) log=${a#file:} ;; esac; done
{
  echo "  build not-this-run | debug-assertions=on"
  echo "[ kernel ] rng: cpu=amd family=0x16 rdrand=absent credited=false jitter=ok"
  echo "[ kernel ] rng: cpu=x jitter=ok"
  echo "[ kernel ] rng: CSPRNG initialized"
} > "$log"
Q
    chmod +x "$d/bin/qemu-system-x86_64"
    echo "$d"
}

# Case 1: the build fails.
d=$(scratch)
printf '#!/usr/bin/env bash\nexit 17\n' > "$d/bin/cargo"; chmod +x "$d/bin/cargo"
set +e
(cd "$d" && PATH="$d/bin:$PATH" timeout 120 bash "$script") > "$d/out.log" 2>&1
rc=$?
set -e
check "a failed build fails the job (exit $rc)" test "$rc" -ne 0
check "a failed build boots nothing" test ! -e "$d/qemu.launches"
check "the stale case ISO is gone" test ! -e "$d/target/rng-seed-boot/kernel-rng_rng-jitter-seed.iso"
rm -rf "$d"

# Case 2: the build succeeds, but the booted kernel is not this run's.
d=$(scratch)
cat > "$d/bin/cargo" <<'C'
#!/usr/bin/env bash
echo "fresh image id=$NEO_BUILD_ID" > boot/neoplutarch.iso
C
chmod +x "$d/bin/cargo"
set +e
(cd "$d" && PATH="$d/bin:$PATH" timeout 300 bash "$script") > "$d/out.log" 2>&1
rc=$?
set -e
check "a kernel without this run's build id fails the job (exit $rc)" test "$rc" -ne 0
check "the case names the identity failure" grep -q "verdict=FAIL reason=image identity" "$d/out.log"
rm -rf "$d"

if [ "$fail" -ne 0 ]; then
    echo "SELFTEST verdict=FAIL"
    exit 1
fi
echo "SELFTEST verdict=PASS"
