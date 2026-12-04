#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# OT-123 Phase 2 item 3: the Lenovo 80E3 rehearsal. Boot the kernel the image
# ships (`iso --product-kernel`: its features and opt-level, no model) under
# QEMU TCG on a CPU model built from the AMD A8-6410's raw CPUID
# (docs/THINK-2026-12-04-lenovo-80e3-bringup.md §1.6): AuthenticAMD, family
# 16h model 30h stepping 1, xAPIC only, no TSC-deadline, XSAVE (832-byte area)
# with AVX but no AVX2, four CPUs. It must reach the desktop, so whatever
# breaks on the first real boot breaks here first.
#
#   rdrand     as the silicon reports it (RDRAND present; not credited on
#              family 16h, so the seed rests on the jitter source)
#   no-rdrand  the seed path's case: RDRAND absent, the jitter source alone
#
# PASS: three APs ready, the LAPIC tick running, the desktop's home ready, no
# panic. Hermetic: no model, no network, no host CPU feature (TCG emulates the
# model). Runs in the dev container (QEMU, Limine).
set -euo pipefail

mode=${1:-rdrand}
case "$mode" in
    rdrand) rd=+rdrand ;;
    no-rdrand) rd=-rdrand ;;
    *)
        echo "usage: $0 [rdrand|no-rdrand]" >&2
        exit 2
        ;;
esac

# The A8-6410 as closely as TCG allows. `+xsaveopt` matters beyond fidelity:
# QEMU TCG with `qemu64,+xsave,+avx` and no `+xsaveopt` never retires the CR4
# write that sets OSXSAVE (THINK §5, rehearsal finding R1); the silicon
# reports XSAVEOPT.
cpu="qemu64,vendor=AuthenticAMD,family=22,model=48,stepping=1,+sse4.1,+sse4.2,+popcnt,+movbe,+aes,+pclmulqdq,+xsave,+xsaveopt,+avx,+f16c,+bmi1,+abm,+sse4a,${rd},-x2apic"

out=target/amd-rehearsal-boot
mkdir -p "$out"
log="$out/$mode.serial.log"
iso="$out/product.iso"
rm -f "$log"

if [ ! -f "$iso" ]; then
    cargo xtask iso --product-kernel
    cp boot/neoplutarch.iso "$iso"
fi

qemu-system-x86_64 \
    -machine q35 -cpu "$cpu" -m 2048M -smp 4 \
    -display none -monitor none -no-reboot \
    -serial "file:$log" \
    -boot d -cdrom "$iso" &
qemu=$!
trap 'kill $qemu 2>/dev/null || true' EXIT

has() { grep -qF -- "$1" "$log" 2>/dev/null; }
aps() { grep -cE '\[ kernel \] smp: AP cpu_id=[123] ready' "$log" 2>/dev/null || true; }

verdict=FAIL
reason=timeout
for _ in $(seq 1 120); do
    sleep 5
    if has 'KERNEL PANIC' || has 'panicked at'; then
        reason='kernel panic'
        break
    fi
    if has 'DESKTOP home ready' && [ "$(aps)" -ge 3 ] && has '[ kernel ] timer: LAPIC tick'; then
        verdict=PASS
        reason='4 CPUs, LAPIC tick, desktop home ready'
        break
    fi
    if ! kill -0 "$qemu" 2>/dev/null; then
        reason='QEMU exited before a verdict'
        break
    fi
done

echo "---- $mode: identity, rng, smp, timer, desktop ----"
grep -E '\] (cpu|fb|rng|apic|timer): |smp: AP|DESKTOP home ready|KERNEL PANIC|fatal CPU exception' "$log" 2>/dev/null || true
if [ "$verdict" != PASS ]; then
    echo "---- $mode: last 60 serial lines ----"
    tail -60 "$log" 2>/dev/null || true
fi
echo "AMD_REHEARSAL mode=$mode verdict=$verdict reason=$reason"
[ "$verdict" = PASS ]
