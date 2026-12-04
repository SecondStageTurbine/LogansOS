<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 473: PR #142 OT-123 HPET narrow re-check — Chad

Date: 2026-12-04. Dispatch: `Plans/DISPATCH-2026-12-04-relay-473-pr142-recheck.md`.
Reviewed head: **`0cbee600fd2c1aed3d00a68efea683efbefc7466`**, `claude/ot123-hpet32`.
Fix range: `0d28dac3..0cbee600` (one commit). Compared against the rebased parent,
not the non-ancestor `eab2bb36` from relay 452.
RETURN branch: `codex/pr142-recheck-chad`, based on `origin/main` at
`9f582301a75d221e9dc2074ce3a4527b289d9f2f`.

**Verdict: FAIL / changes requested.** Retry exhaustion is fixed. Ordinary narrow-counter
wrap and its hand-laid KAT are correct. The new poll-gap guard misses the interval between
the initial reference read and its initial TSC timestamp; two full wraps can still escape
detection and feed a bad elapsed time into calibration. All source lines below refer to
the reviewed head.

## Dispatch answers

### 1. No torn counter when retries run out — PASS

`kernel/src/acpi/timers_logic.rs:178-188` returns `Some` only when the two highs match
(`:183-184`); all four mismatches return `None` (`:188`). There is no unchecked combined
fallback. The bound remains nine dword reads (`:162`, `:179-182`).

The sole production `read_counter` caller, `kernel/src/arch/x86_64/refclock.rs:190`, logs
and returns `None` at `:195`. Both measurement read sites propagate it with `?` (`:237`,
`:255`), before elapsed-time division at `:271`.

Every external measurement caller handles this failure:

- `kernel/src/arch/x86_64/lapic_timer.rs:189-201`: `and_then` never calls
  `rate_per_second` on `None`; no rate is appended, and the loop tries the next clock.
  This covers TSC calibration at `:278` and LAPIC calibration at `:296`.
- `kernel/src/test_harness.rs:22207-22208`: failure terminates the scenario with
  `reason=timer_reference_clock_dead`, before expected-tick arithmetic at `:22209`.

No caller divides by or calibrates against an exhausted read. This does not imply the
separate elapsed-time result in item 2 is safe.

### 2. A 32-bit-only counter and its wrap — FAIL (ordinary-wrap subcheck PASS)

The narrow mask is enforced at `kernel/src/arch/x86_64/refclock.rs:197-198`.
`kernel/src/acpi/timers_logic.rs:222-237` accumulates masked per-poll deltas. Starting at
`0xffff_fff0`, polling `0x5` then `0x22f3e` gives 21 then 143,182 total ticks, correctly
crossing zero. Multiple observed wraps can accumulate without losing the earlier wraps.

The intended guard is sound for a genuinely bounded gap: `timers_logic.rs:245-251`
requires a wrap period greater than one second, and `refclock.rs:259-265` refuses a
gap over 500,000,000 TSC cycles before accepting the target at `:269`. At the stated
500 MHz TSC floor (`:65`), that is at most one second. A 32-bit HPET at 14,318,179 Hz
wraps every `2^32 / 14,318,179 = 299.966028920...` seconds. The actual 10 ms calibration
and 500 ms harness windows are far shorter; faster-than-bound counters are refused
by `refclock.rs:240-247`.

**Remaining counterexample:** the initial reference count is taken at `refclock.rs:237`,
but `t0` is taken only at `:251`, after `sample()` at `:250`. A pause after that sample's
hardware read and before `t0` is outside every checked gap. Use:

```text
HPET: narrow, hz = 14,318,179; window_ns = 10,000,000
initial reference r0 = 0xffff_fff0; initial sampled TSC s0 = 0
pause before t0 for two complete HPET moduli
t0 = 299,966,028,920 TSC cycles (500 MHz TSC)
next reference r = 0x0002_2f3e
now = 299,971,028,927; next sampled TSC s1 = 299,971,028,927
```

The true HPET advance is `2 * 2^32 + 143,182 = 8,590,077,774` ticks, or
**599,942,057,855 ns**. The checked gap is only `now - t0 = 5,000,007` cycles, so the
guard passes. `Elapsed` sees 143,182 ticks and `measure` returns
**`Some((299_971_028_927, 10_000_014))`** at `refclock.rs:272`. That implies about
29,997,060,896,814 Hz for a 500 MHz TSC. An independent cross-check might reject the
rate later; this measurement has nevertheless accepted two hidden wraps.

This is a long-pause input of the same class as relay 452's F2, now positioned before
the new timestamp. The extracted exact `measure` body reproduces it. Start the bounding
timestamp before the initial reference read and ensure every reference interval is
covered before accepting a result. Add a production-path KAT for this initial-gap case.

### 3. KATs pin retry exhaustion and a hand-laid wrap — PASS (requested literal cases)

- `tools/acpi-timer-logic-tests/src/lib.rs:613-627` supplies relay 452's nine-read
  exhaustion sequence and asserts `None`, an empty script, and nine reads. Restoring
  the old unchecked fallback makes this test fail: `Some(0x4_ffff_fff0)` versus `None`.
- `:643-652` supplies literal wrap counts and literal expected totals, including
  masking a stray high half. Removing masked subtraction makes it fail at `:646`:
  18,446,744,069,414,584,341 versus 21.
- `:660-665` pins accumulation beyond one modulus; `:678-692` exercises rate/width
  safety and the exact one-second boundary.

Coverage limit: these tests import the shared logic, not `refclock::measure`. Replacing
only the snapshot's `refclock.rs` with its `0d28dac3` version still leaves **all 25 tests
green**. Thus the requested exhaustion and arithmetic discriminators exist, but they
do not pin the new guard's placement or catch item 2.

### 4. A machine where 64-bit access worked gets the same values — PASS for valid reads

`kernel/src/acpi/timers_logic.rs:183-184` preserves the same `(high << 32) | low`
interpretation when the read is consistent. The steady KAT at
`tools/acpi-timer-logic-tests/src/lib.rs:584-594` still expects `0x7_1234_5678` and the
same high/low/high access order. Carry retry at `:576-580` expects `0x1_0000_0010`;
settling on the last try at `:633-635` succeeds. The wide mask and rate remain unchanged
at `refclock.rs:197-198`. Normal measurement deltas equal the previous subtraction
when no full modulus is lost. Refusing an inconsistent snapshot or overdue gap is
the intended new failure behavior. Item 2 prevents an unconditional elapsed-time claim.

### 5. Nothing weakened in the fix range — PASS for existing protections

Read the complete three-file diff. Existing capabilities/rate validation, volatile dword
MMIO, takeover, comparator/status masks, publication ordering, PIT path, calibration
selection and cross-checking are preserved. The read consistency check and retry bound
remain at `timers_logic.rs:180-188`; takeover remains at `:276` onward. The original
overall timeout remains at `refclock.rs:274-275`, and the new gap rejection precedes
target acceptance at `:259-272`. Existing KATs remain, with successful reads updated
to `Some`. The generic register reader now requires counter callers to use the dedicated
fallible method (`timers_logic.rs:195-196`); exact-symbol searches found the production
counter caller uses it. Item 2 is an incomplete repair of F2, not a removed protection.

## Verification and limits

- Extracted the exact head's shared logic, host crate and reference-clock source into
  `/tmp/relay473-0t0itif0`, preserving the crate's relative shared-source import.
  `cargo +nightly-2026-04-16 test --offline --manifest-path
  /tmp/relay473-0t0itif0/tools/acpi-timer-logic-tests/Cargo.toml`: **25 passed**, no failures.
- A separate `rustc +nightly-2026-04-16 --edition=2024 --test` harness uses the unchanged
  extracted `measure` body and exact shared logic, replacing hardware dependencies with
  scripted inputs. **5 passed**: ordinary wrap; overdue loop poll refused; first-read
  and loop-read failures propagated; two hidden wraps before `t0` incorrectly accepted.
  The last passing test confirms the counterexample, not safety.
- The two temporary mutants above each failed their named KAT. Reverting only production
  `refclock.rs` left 25/25 green. All mutations were outside the repository and restored.
- `git diff 0d28dac3 0cbee600 --check`: passed. No new hardware/QEMU boot or quick-tier
  rerun; the dispatch reports quick tier green. This RETURN makes no hardware claim.

Only this RETURN is changed. Required follow-up: bound the initial reference interval
and pin rejection of a hidden-wrap pause there through the production measurement path.
