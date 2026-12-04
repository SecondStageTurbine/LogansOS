<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 452: PR #142 HPET 32-bit access review — Chad

Date: 2026-12-04. Dispatch: `Plans/DISPATCH-2026-12-04-relays-451-453-ot123-lenovo-fixes.md`, Section 452.
Reviewed head: **`eab2bb36a6d892efe7d10e39cb88342f4db23785`**, `claude/ot123-hpet32`.
RETURN branch: `codex/pr142-hpet32-review-chad`, based on `origin/main` at
`3175473137a64b6ae287507dd5f77fbd5c18a73f`.

**Verdict: FAIL / changes requested.** The dword MMIO conversion is sound, but retry exhaustion can
return a torn counter. The requested wrap-safety guarantee and wrap KAT are also absent. The wrap
measurement defect below is inherited from the parent; it is not introduced by the dword conversion.
All repository `file:line` references below refer to the reviewed head, not the RETURN branch.

## Dispatch answers

### 1. 64-bit counter read — FAIL

`kernel/src/acpi/timers_logic.rs:173` selects the counter path; `:174` reads high, `:177` low,
and `:178` high again. Matching highs return at `:180`; mismatching highs retry at `:182`.
`kernel/src/arch/x86_64/refclock.rs:179` uses this path.

The check correctly defends against this interleaving: high reads 0, low reads `0xffff_fff0`, the
counter carries to `0x1_0000_0010`, and the second high reads 1. Combining the new high with the old
low would manufacture `0x1_ffff_fff0`. The retry instead reads low `0x10`, high 1, and returns
`0x1_0000_0010`.

**Counterexample F1 (introduced here):** provide these nine successive dword results, in the
actual high/low/high/low/high/... access order:

```text
high 0
low  0xffff_fff0; high 1
low  0xffff_fff0; high 2
low  0xffff_fff0; high 3
low  0xffff_fff0; high 4
```

This is a monotonic counter with a carry after each low read; a long pause between attempts can
put each successive low near its next wrap. Let the counter at the final high read be
`0x4_0000_0010`. Every consistency check fails, yet `timers_logic.rs:184` returns
**`0x4_ffff_fff0`**, a value ahead of the counter that never existed during the read. Confirmed by
executing the exact head's `Split` against an `Hpet32` script. Four successive carries are unusual
on physical HPETs, but no code enforces an assumption excluding stalls or virtualized delays.

Retries are bounded by `HPET_COUNTER_READ_TRIES = 4` at `timers_logic.rs:160`: one initial high
plus four low/high pairs, at most **nine MMIO reads**. This bounds software iterations, not the
latency of an MMIO transaction or external pause. Preserve the bound but propagate exhaustion as
an invalid measurement / unavailable clock, rather than manufacture a successful snapshot.

### 2. 32-bit-only HPET and calibration wrap — FAIL (ordinary boundary wrap passes)

`kernel/src/acpi/timers_logic.rs:106` decodes capability bit 13. A narrow counter's upper dword
is zero; `kernel/src/arch/x86_64/refclock.rs:180` masks to `u32::MAX`, and `:229` computes
`r.wrapping_sub(r0) & mask`. These correctly handle crossing zero when elapsed ticks are less
than one counter modulus. At Lenovo's integer rate of 14,318,179 Hz, both the normal 10 ms
calibration window (`refclock.rs:49`, `lapic_timer.rs:189`) and the harness's 500 ms window
(`kernel/src/test_harness.rs:21837`) are much shorter than the roughly 299.966 s wrap period.

**Counterexample F2 (pre-existing):** with `wide=false`, `hz=14_318_179`, `window_ns=10_000_000`,
start at `r0=0xffff_fff0`. Hold off the next poll while the HPET advances
`2^32 + 143_182 = 4_295_110_478` ticks. Its next low word is `143_166` (`0x22f3e`).
The code at `refclock.rs:229` sees only 143,182 ticks and returns **10,000,014 ns** at `:233`,
although the actual duration is **299,976,028,934 ns**. An independently advancing sample
therefore produces a wrong calibration rate. This requires a long pause on this Lenovo, not
merely starting close to zero.

The TSC timeout at `refclock.rs:235` does not reject this: the successful-target branch at
`:230` returns first. An extracted, otherwise unchanged `measure` body reproduced this result
with scripted reference reads and samples; a queued second TSC read of 1,000,000,000,000 cycles
was never consumed. Cross-checking another clock can reject the resulting bad rate, but it
does not make this measurement wrap-correct. Enforce a conservative elapsed/poll-gap bound
before accepting a sample and validate the window against the counter width and rate. Merely
using modular subtraction cannot recover an unobserved full wrap.

### 3. Register access widths, offsets, and preserved configuration bits — PASS

`kernel/src/arch/x86_64/refclock.rs:82` and `:89` perform volatile `u32` reads and writes.
Capabilities go through `Split` at `:108`, takeover through `Split` at `:113`, and the running
counter through `Split` at `:179`; no HPET `u64` volatile access remains there.

`kernel/src/acpi/timers_logic.rs:115` defines capabilities at `0x000`, configuration at `:116`
as `0x010`, and the counter at `:118` as `0x0f0`. `Split` accesses capabilities at `0x000/0x004`,
configuration at `0x010/0x014`, and the counter at `0x0f4/0x0f0/0x0f4`; split writes use the low
offset then `+4` (`:191`). Comparator configuration is `0x100 + 0x20*n` (`:120`); status is
`0x020/0x024` (`:117`). All are aligned dword accesses. Capabilities and the running counter
are only read by these callers.

Takeover reads configuration at `timers_logic.rs:220`, clears only ENABLE and LEG_RT at `:221`,
and restarts with only ENABLE restored at `:240`. Both dwords, including unrelated manufacturer
and reserved bits, are preserved by the read/modify/write. Comparator interrupt enable alone is
cleared at `:232`; status is masked to level-triggered comparators at `:236`, so the status
write's high dword is zero and cannot clear other bits. The register-model takeover KAT checks
the resulting state at `tools/acpi-timer-logic-tests/src/lib.rs:638` and `:645`.

### 4. Callers and interrupt context — FAIL overall; context subcheck PASS

The normal successful snapshot preserves the previous counter interpretation, frequency, mask,
and measurement API (`kernel/src/arch/x86_64/refclock.rs:179`, `:181`, `:206`). Sampling at a
slightly later instant is expected. PM/PIT behavior is unchanged by this diff. However, F1 is a
concrete counterexample to unconditional equivalent values on a 64-bit-access-capable HPET:
an atomic old read could observe `0x4_0000_0010`, while the exhausted split reader manufactures
`0x4_ffff_fff0`. Consumers at `refclock.rs:229` can treat that jump as elapsed time.

Exact-symbol searches at the reviewed head found these production/harness paths:

- Discovery: `kernel/src/main.rs:884`, before `sched::init_bsp` at `:890`.
- Calibration: `kernel/src/sched/scheduler.rs:381` calls `lapic_timer::start`;
  `kernel/src/arch/x86_64/lapic_timer.rs:401` / `:439` invoke TSC/LAPIC calibration,
  `:278` / `:296` reach `measure_rates`, and `:189` calls `refclock::measure` for 10 ms.
- Scenario: `kernel/src/test_harness.rs:5893` dispatches `run_lapic_timer_tick`;
  `:21837` measures 500 ms against a reference clock from normal harness execution.

No reference-clock reader is called by an interrupt handler. The timer ISR at
`kernel/src/arch/x86_64/timer.rs:345` uses `lapic_timer::eoi` at `:380`, not calibration.
`Split` keeps retry variables local and takes no lock; concurrent readers would not share
snapshot state. Current callers are the BSP boot/calibration and harness paths, not an AP
calibration service. Thus no ISR contains this retry loop, and it has no software-unbounded
retry; this does not excuse returning invalid data at the bound.

### 5. Host KATs pin torn reads and 32-bit wrap — FAIL (torn-read subcheck PASS)

`tools/acpi-timer-logic-tests/src/lib.rs:576` uses the hand-laid carry sequence
`[0, 0xffff_fff0, 1, 0x10, 1]`, with literal expected `0x1_0000_0010` at `:579`.
The steady-access-order test is at `:584`. These exercise the real shared implementation.

**Counterexample F3 (coverage gap):** the narrow-counter test at `:598` supplies only
`[0, 0xdead_beef, 0]` and asserts one snapshot at `:603`; it never crosses zero. None of the
20 tests invokes `refclock::measure` or tests a narrow-counter delta across zero. Feed two
narrow snapshots starting at `0xffff_fff0` and ending at `0x22f3e`: the expected ordinary
boundary-crossing delta is 143,182, but no shipped test asserts that. Replacing the production
masked subtraction at `refclock.rs:229` with an unmasked subtraction would escape this crate.
There is also no exhaustion discriminator for F1 and no hidden-full-wrap refusal test for F2.
Add both accepted ordinary-wrap and rejected ambiguous/overdue-window cases.

### 6. Pitfall-bank mapping and whether the PR states it — PASS (mapping only)

- **CP-13**, `docs/concurrency-pitfalls.md:581`: consistent multi-word reads, including reads
  that could occur on different CPUs. The new device-counter snapshot protocol touches this
  class (`kernel/src/acpi/timers_logic.rs:173`). The PR body's concurrency table explicitly
  names CP-13 and its two KATs. Its claim of complete protection is false on F1.
- **CP-69**, `docs/concurrency-pitfalls.md:3296`: timer trust and independent calibration,
  especially `:3309` and `:3338`. The reference sample feeds calibration at
  `kernel/src/arch/x86_64/lapic_timer.rs:189`. The PR explicitly names CP-69 and the existing
  tick/demotion scenarios. Selection, cross-checking, takeover order, and demotion remain
  unchanged; that does not prove away F2.
- **CP-80** is explicitly considered by the PR and marked N/A. That distinction is reasonable:
  `timers_logic.rs:160` bounds snapshot attempts; it does not claim a duration based on spins.

There is no new shared retry accumulator or lock between CPUs. Existing release/acquire HPET
publication (`refclock.rs:122`, `:124`, `:173`) is unchanged. The bank itself is not modified;
the dispatch asks whether the PR states the applicable rows, and it does.

### 7. Common prior-art item: section present and claims hold — FAIL

The live [PR #142 body](https://github.com/SecondStageTurbine/LogansOS/pull/142), fetched through
GitHub's API during this review with head still `eab2bb36`, contains `## Prior art`, identifies
Linux as GPL/read-for-principle, names HPET 1.0a, and references THINK trap T7. Its concurrency
table supplies discriminators. This is not a missing-section failure.

The access-width principle holds: Linux's tagged
[hpet.c](https://github.com/torvalds/linux/blob/v6.12/arch/x86/kernel/hpet.c#L77) implements
`hpet_readl`/`hpet_writel` using dword I/O. That file's SPDX identifier is `GPL-2.0-only`;
the named [header](https://github.com/torvalds/linux/blob/v6.12/arch/x86/include/asm/hpet.h#L1)
uses `GPL-2.0` and contains offsets/declarations. The diff does not show copied Linux source.
The body gives no date or pinned Linux revision for the provenance record.

The body's claim that the bounded hi/lo/hi reader cannot tear, repeated in its CP-13 row,
is contradicted by `kernel/src/acpi/timers_logic.rs:182` and `:184` with F1. Therefore its
traps/discriminators do not support the claimed guard. Correct the claim and add the exhaustion
case. The primary [IA-PC HPET 1.0a specification](https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/software-developers-hpet-spec-1-0a.pdf)
is dated October 2004: §2.3 permits the dword offsets, §2.3.7 requires a narrow counter's upper
half to read zero, and §2.4.7 requires retrying a mismatched snapshot until a valid read. It
does not justify a successful unchecked fallback. Add dated/revision-specific provenance.

## Verification and limits

- Extracted the three relevant source/manifest files with `git show eab2bb36:<path>` into
  an isolated temporary tree, preserving the host crate's `#[path]` import. Ran
  `cargo test --offline --manifest-path <snapshot>/tools/acpi-timer-logic-tests/Cargo.toml`:
  **20 passed**, zero failed; zero doc-tests. This tested the dispatched head, not main.
- Compiled a separate `rustc --edition=2024 --test` review harness against that exact
  `timers_logic.rs` and an unchanged extraction of the `measure` function, replacing only
  hardware dependencies with scripted reads: **3 passed**. They confirm F1's torn return,
  the correct ordinary 32-bit boundary wrap, and F2's incorrectly accepted full-wrap pause.
  Passing here means the asserted counterexample was reproduced, not that the bug is safe.
- `git diff eab2bb36^ eab2bb36 --check`: passed. Read the full timer logic/reference-clock
  modules, changed KATs, caller sites, THINK hardware/audit/trap/fix sections, and CP rows.
- The configured local RAG API refused the health connection on port 8404. Used direct
  reads and exact-symbol searches. No Lenovo hardware boot or new QEMU boot was performed;
  the PM owns run checking per the dispatch. This RETURN makes no hardware-validation claim.

Only this review document is changed. Required follow-up is an exhaustion failure path and
KAT, a wrap/elapsed-time safety policy with KATs, and corrected PR claims/provenance.
