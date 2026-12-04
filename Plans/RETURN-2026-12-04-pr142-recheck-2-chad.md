<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 482: PR #142 second narrow re-check — Chad

Date: 2026-12-04. Dispatch: `Plans/DISPATCH-2026-12-04-relays-482-485-ot123.md`, Section 482.
Reviewed head: **`6901104ddcdfde0d454f1cff90271850e3a1641c`**, `claude/ot123-hpet32`.
Previous RETURN: `Plans/RETURN-2026-12-04-pr142-recheck-chad.md`.
RETURN branch: `codex/pr142-recheck-2-chad`, based on `origin/main` at
`07b1b099b2474ecebeb15e37ac2eea732679fdcb`.

**Verdict: PASS.** The remaining initial-read gap finding is repaired and its new
KAT discriminates the missing bound. No remaining finding in this narrow re-check.
All source line numbers below refer to the reviewed head.

## 1. Initial reference read and TSC timestamp — PASS

`kernel/src/acpi/timers_logic.rs:274-280` takes `start` **before** the initial
reference read, then calls the caller's sample and sets `prev_before = start`.
Every subsequent read has a before-stamp at `:282`, the read at `:283`, and an
after-stamp at `:286`. The checked interval is `after - prev_before` at `:287-290`;
only after checking it does `:291` retain this read's before-stamp for the next
interval. The gap guard precedes both elapsed accumulation and target acceptance
at `:292-294`. Thus a pause after the first read, during `sample()`, before a poll,
or inside a poll falls inside a checked interval. The first read needs no separate
after-stamp: the first poll's after-stamp closes its conservative interval.

The production path calls this exact shared loop at
`kernel/src/arch/x86_64/refclock.rs:253-261`, including the actual hardware read
closure and initial `sample()` closure. The preliminary read at `:237` supplies
only mask/rate; its count is discarded, so an unbounded pause there cannot enter
the measured counter delta. `Measured::Refused` returns `None` at `:268-276`,
before the successful elapsed-nanoseconds division at `:263-266`. Calibration's
`and_then` at `kernel/src/arch/x86_64/lapic_timer.rs:189-201` skips rate computation
and does not append a rate for that failed sample.

Replayed the previous RETURN's concrete input against the unchanged shared loop:

```text
mask = 0xffff_ffff; HPET hz = 14,318,179; target = 143,181 ticks
reference reads: 0xffff_fff0, 0x0002_2f3e
TSC stamps: initial-before = 0
first-poll-before = 299,966,028,920
first-poll-after  = 299,971,028,927
max_gap = 500,000,000; timeout = 3,000,000,000
result = Refused(299,971,028,927)
```

The hidden two wraps plus 143,182 ticks are no longer accepted as 10,000,014 ns.
The same bound remains one second at the stated 500 MHz TSC floor
(`refclock.rs:63-65,74-81`), below the approximately 299.966-second wrap period.
`wrap_safe` still checks the selected width/rate before measuring
(`refclock.rs:240-247`; `timers_logic.rs:306-312`).

### New pause KAT — PASS

`tools/acpi-timer-logic-tests/src/lib.rs:692-719` invokes the same production loop
with scripted reads/stamps. `:752-762` supplies initial-before 0, first-poll-before
600,000,000, first-poll-after 600,000,100 and counts `0xffff_fff0 -> 0x22f3e`;
it asserts `Refused(600_000_100)` and call order `TRBTRT`. This injects an over-bound
pause between the initial read/sample and first poll. Its 600,000,000-cycle pause
is a smaller discriminator than the literal roughly 600-second two-wrap input;
it need not span two wraps to require refusal.

In a temporary source copy, changed only the first gap calculation to use the
first poll's before-stamp instead of the initial read's before-stamp (later gaps
unchanged). The named KAT **failed**, exit 101: actual `Done(143182)`, expected
`Refused(600000100)`. This restores the missing initial-interval protection, not
the entire old API. The exact earlier two-wrap replay above separately passes
against the restored, unchanged implementation.

## 2. Nothing else changed; nothing weakened — PASS

Compared all code in `0cbee600..6901104d`. Although the branch was rebased, the
three reviewed files at parent `202658bad` are byte-for-byte identical to their
`0cbee600` versions. The effective fix is the single `6901104d` commit: the shared
measurement loop, its production wiring and five added host KATs. No other
kernel/tools file differs in the requested range. Unrelated mainline documentation
carried by the rebase is not a timer-code change.

The four-attempt/nine-dword consistent-read limit and exhaustion `None` remain at
`timers_logic.rs:178-188`; hardware failure propagation and width mask remain at
`refclock.rs:190-198`. Masked accumulated deltas remain at `timers_logic.rs:222-237`.
The loop still refuses unavailable reads (`:275-276,283-284`), rejects unsafe gaps
before accepting the target (`:287-294`), and times out a dead counter
(`:296-297`). The timeout now starts before the initial read; removing the old
spin-loop hint changes no acceptance condition. The PIT path at
`refclock.rs:228-235`, HPET takeover/MMIO, rates, bounds and calibration selection
are unchanged. Existing 25 host KATs are retained; the new across-zero, pause,
timeout and unreadable-counter cases are at test-file `:732-801`.

## Verification and limits

- Extracted the exact head's shared source and host crate into
  `/tmp/relay482-xto1frn6`, preserving its relative source import.
- `cargo +nightly-2026-04-16 test --offline --manifest-path
  /tmp/relay482-xto1frn6/tools/acpi-timer-logic-tests/Cargo.toml`: **30 passed**.
- Temporary first-gap mutant: named initial-pause KAT failed as described above.
  Restored the exact source, then ran an additional temporary test replaying the
  previous RETURN's numeric counterexample: **1 passed**, correctly refused.
- `git diff 6901104d^ 6901104d --check`: passed.
- No hardware/QEMU boot or quick-tier rerun. Quick-tier run 47428036814 is reported
  green by the dispatch; this RETURN makes no independent hardware claim.

Only this RETURN is committed. No production changes requested by this re-check.
