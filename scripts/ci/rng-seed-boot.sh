#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# The production CSPRNG seed path, booted (escaped-defect contract item 4,
# #43). Every `neo-test` scenario kernel seeds the DRBG with a fixed seed
# (`kernel/src/rng/mod.rs`), so no scenario reaches `Csprng::init`. An
# inverted RDRAND carry check there once made every non-test kernel with
# `kernel-rng` (the product image) panic at boot while the gate stayed green.
# This boots kernels built WITHOUT `neo-test` and checks the serial log.
#
# OT-122 / OT-123 (docs/THINK-2026-12-04-lenovo-80e3-bringup.md §4.1) add
# cases. Each case is (features, -cpu, expectation):
#   seed-max       rng-jitter-seed on `-cpu max`                  seeded, jitter=ok
#   seed-amd       rng-jitter-seed on an A8-6410-like CPU, -rdrand seeded on jitter alone
#   legacy-max     kernel-rng alone (the kill-switch) on `max`    seeded (the previous path)
#   legacy-amd     kernel-rng alone on the A8-6410-like CPU       FAIL-CLOSED rdrand=absent
#                  (named; before OT-122 this was a #UD)
#   witness        rng-fail-closed-witness on `max`               FAIL-CLOSED, every source off
#
# Hermetic: no model, no network, no host CPU feature (TCG emulates the CPU
# models). Runs in the dev container (QEMU, Limine).
set -euo pipefail

out=target/rng-seed-boot
mkdir -p "$out"

# The Lenovo 80E3's CPU (AMD A8-6410: family 16h model 30h stepping 1) as
# closely as TCG allows, minus RDRAND (the case the seed path exists for).
AMD_CPU='qemu64,vendor=AuthenticAMD,family=22,model=48,stepping=1,+sse4.1,+sse4.2,+popcnt,+movbe,+aes,+pclmulqdq,+xsave,+xsaveopt,+avx,+f16c,+bmi1,+abm,+sse4a,-rdrand,-x2apic'

ready='[ kernel ] rng: CSPRNG initialized'
failed_closed='[ kernel ] rng: FAIL-CLOSED at init: no credited entropy source'

# Every image is built fresh, at the top level, so `set -e` stops the job on
# any build or copy failure (review F2, #139: a build inside `$(...)` lost
# errexit, and a cached ISO skipped the build, so a broken revision could
# boot an old image). Each image carries its own NEO_BUILD_ID (xtask lets the
# caller's win), and each case checks the booted kernel printed that id, so a
# case can only pass on the image built in this run.
run_id="rsb-$(date +%s)-$$"
iso_for() { echo "$out/${1//,/_}.iso"; }
id_for() { echo "$run_id-${1//,/_}"; }
build() { # features
    local features=$1 iso
    iso=$(iso_for "$features")
    rm -f "$iso" boot/neoplutarch.iso
    NEO_BUILD_ID=$(id_for "$features") cargo xtask iso --features "$features" >&2
    cp boot/neoplutarch.iso "$iso"
    test -s "$iso"
}
for features in kernel-rng,rng-jitter-seed kernel-rng kernel-rng,rng-fail-closed-witness; do
    build "$features"
done

overall=PASS
run_case() { # name features cpu expect(seeded|fail-closed) [extra grep]
    local name=$1 features=$2 cpu=$3 expect=$4 extra=${5:-}
    local iso log verdict=FAIL reason=timeout
    iso=$(iso_for "$features")
    log="$out/$name.serial.log"
    rm -f "$log"
    qemu-system-x86_64 \
        -machine q35 -cpu "$cpu" -m 1024M -smp 2 \
        -display none -monitor none -no-reboot \
        -serial "file:$log" \
        -boot d -cdrom "$iso" &
    local qemu=$!
    for _ in $(seq 1 120); do
        sleep 5
        if [ "$expect" = seeded ]; then
            if grep -qF "$failed_closed" "$log" 2>/dev/null; then reason='failed closed'; break; fi
            if grep -q -e 'KERNEL PANIC' -e 'panicked at' "$log" 2>/dev/null; then reason='kernel panic'; break; fi
            # OT-134 F0b: a fatal trap reports by record, with no panic banner.
            if grep -qF '[ fatal ] ' "$log" 2>/dev/null; then reason='fatal trap'; break; fi
            if grep -qF "$ready" "$log" 2>/dev/null; then verdict=PASS; reason='DRBG seeded'; break; fi
        else
            if grep -qF "$ready" "$log" 2>/dev/null; then reason='seeded, but must fail closed'; break; fi
            if grep -qF "$failed_closed" "$log" 2>/dev/null; then verdict=PASS; reason='failed closed by name'; break; fi
            if grep -q -e 'INVALID_OPCODE' -e 'KERNEL PANIC' -e 'panicked at' "$log" 2>/dev/null; then
                # A panic is expected, but only after the named line.
                sleep 2
                if grep -qF "$failed_closed" "$log"; then verdict=PASS; reason='failed closed by name'
                else reason='faulted or panicked without the fail-closed line'; fi
                break
            fi
        fi
        if ! kill -0 "$qemu" 2>/dev/null; then reason='QEMU exited before a verdict'; break; fi
    done
    kill "$qemu" 2>/dev/null || true
    wait "$qemu" 2>/dev/null || true
    # The booted kernel must be this run's image (its banner's build id).
    if [ "$verdict" = PASS ] && ! grep -qF "  build $(id_for "$features") " "$log"; then
        verdict=FAIL
        reason="image identity: no 'build $(id_for "$features")' banner"
    fi
    if [ "$verdict" = PASS ] && [ -n "$extra" ] && ! grep -qE "$extra" "$log"; then
        verdict=FAIL
        reason="missing: $extra"
    fi
    echo "---- $name serial (rng lines) ----"
    grep -E 'rng:|INVALID_OPCODE|panicked' "$log" 2>/dev/null || true
    echo "RNG_SEED_BOOT case=$name verdict=$verdict reason=$reason"
    if [ "$verdict" != PASS ]; then
        overall=FAIL
        echo "---- $name full serial ----"
        cat "$log" 2>/dev/null || true
    fi
}

run_case seed-max kernel-rng,rng-jitter-seed max seeded 'rng: cpu=.* jitter=ok'
run_case seed-amd kernel-rng,rng-jitter-seed "$AMD_CPU" seeded 'rng: cpu=amd family=0x16 rdrand=absent credited=false jitter=ok'
run_case legacy-max kernel-rng max seeded
run_case legacy-amd kernel-rng "$AMD_CPU" fail-closed 'jitter=disabled rdrand=absent cpu=amd family=0x16'
run_case witness kernel-rng,rng-fail-closed-witness max fail-closed 'jitter=disabled rdrand=absent'

echo "RNG_SEED_BOOT verdict=$overall"
[ "$overall" = PASS ]
