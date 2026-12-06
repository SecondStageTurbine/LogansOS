<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 607: AVX2 census narrow re-check, Janus

**Verdict: PASS — relay-603 F1 CLOSED; F2 CLOSED.**

Reviewed `claude/ot128-avx2-census` at `a71c38a91be4f70bcd1c4bf8f99395c9478a0131`,
fix range `a577a671af212c3555aa1aa80143d19872e2e935..a71c38a91be4f70bcd1c4bf8f99395c9478a0131`.
All source references below are at that head. This is a narrow re-check of the two
findings in `Plans/RETURN-2026-12-06-avx2-census-janus.md`.

Read the requested dispatch from fetched `origin/main` (`e44c8ec41`). It still ends
at relay 585; relay 607's scope, branch and RETURN filename are supplied by the
direct assignment. RETURN branch: `codex/avx2-census-recheck-janus`, based on that
main. RAG health refused the connection; used direct source reads. Docs-only:
no close-gate run and no disk reclaim.

## F1 — CLOSED / PASS: rejection retires its own LAPIC registration

- `kernel/src/arch/x86_64/smp.rs:348` obtains the assigned CPU ID from Limine's
  extra argument, before calling `enable_sse`. On rejection, `:356` unregisters
  that ID, then `:357` records rejection with Release ordering and `:358` halts.
  Per-CPU initialization (`:371`), kernel IDT installation (`:383`) and scheduler
  bootstrap (`:393`) are unreachable on this path. No GS/per-CPU lookup is needed.
- `kernel/src/arch/x86_64/apic.rs:71` bounds-checks the supplied index and stores
  `INVALID_LAPIC_ID` with Release ordering. It takes no lock, allocates nothing,
  and requires no initialized per-CPU state. Registry readers acquire the value
  (`:451`); `cpu_registered` (`:236`) returns false, excluding the refused CPU
  from `kernel/src/arch/x86_64/cpu_stop.rs:83` STOP/NMI target selection.
- The BSP rejection branch (`kernel/src/arch/x86_64/smp.rs:281`) only adjusts its
  started count and logs; its unregister is removed. Registration is before
  bootstrap (`:220`, `:255`) and there is no later BSP re-registration of this
  ID. Retirement therefore also works when refusal occurs after bring-up returns,
  closing the original delayed-AP schedule independently of the BSP's wait loop.

**QEMU witness/control: PASS on source review; not boot-executed here.**
`kernel/src/ai/ops/qk_matmul.rs:375` makes the BSP report and publish Yes, then
forces the first AP's answer to No (`:381`). This exercises the real census
refusal, `enable_sse` false return (`kernel/src/arch/x86_64/mod.rs:260`) and
`ap_entry` retirement. It simulates publication before the AP report; it does
not actually wait for the BSP's bring-up deadlines to expire.

`kernel/src/test_harness.rs:10387` checks Yes remains published, exactly one AP
was refused, reports equal the up count, started equals ready, refused CPU 1 is
unregistered, and admitted CPU 2 remains registered (`:10412` through `:10428`).
The control disables only AP retirement (`kernel/src/arch/x86_64/smp.rs:355`);
with BSP cleanup removed, it leaves CPU 1 registered and must reach
`late_refused_ap_still_registered` (`test_harness.rs:10425`). Scenario registration
is active (`tools/xtask/src/main.rs:4157`) and selects QEMU max (`:17776`).

Minor setup correction, outside the two blockers: use **NEO_SMP=4 or higher**.
The advertised `NEO_SMP>=3` (`tools/xtask/src/main.rs:4154`) is insufficient at
exactly three CPUs: one BSP + one refused AP + one admitted AP gives `up=2`,
which deliberately fails the `up < 3` check (`test_harness.rs:10409`). The stated
four-CPU gate configuration satisfies it. This does not reopen F1.

## F2 — CLOSED / PASS: publication history is checked and controls discriminate

`tools/ai-ops-tests/src/lib.rs:8991` retains the racing joiner's admission and
`:8992` retains the publisher's returned decision in every one of 300 rounds.
The assertion at `:8995` rejects `admitted && published == Yes` even if the final
state downgraded to No. The remaining assertions (`:8998` through `:9007`) also
require the appropriate final decision for admission or refusal.

The forced-window oracle (`:9026`) starts with two Yes reports and publishes for
two CPUs inside the supplied callback. The real join (`:9050`) publishes before
the atomic admission and is refused. The admit-then-downgrade control (`:9058`)
publishes Yes, reports No, and admits. The split-check/report control reads
Undecided (`:9068`), publishes Yes in its gap (`:9071`), then reports No and admits.
Both broken joins produce `published=Yes, admitted=true, final=No`; the oracle
returns Err at `:9038`, and `:9086` asserts that **both** controls are rejected.
This deterministically rejects the two relay-603 false negatives without relying
on the uncoordinated race test to happen to hit their window.

The production single-word admission operation remains unchanged
(`kernel/src/ai/ops/qk_matmul.rs:283`): AcqRel/Acquire `fetch_update` retries against
the current decision and refuses No after Yes without modifying the census.

## Validation and limits

- At the exact reviewed head in detached worktree `/tmp/janus-relay607`, ran
  `cargo test -p ai-ops-tests avx2_census -- --nocapture`: **7 passed, 0 failed**,
  including the 300-round race, real-census oracle, both broken-join negative
  controls, degraded boot, all-CPU requirement, concurrent veto and host parity.
- `git diff --check a577a671 a71c38a9`: clean. Review worktree remained clean.
- `qemu-system-x86_64` is unavailable in this environment. No QEMU witness/control
  execution is claimed; their wiring and discriminator were reviewed as above.
- No production code or test changes accompany this RETURN. F1 and F2 are closed;
  this narrow review does not substitute for the branch's full-alone landing gate.
