<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1028 — OT-126 codec-identity redesign re-check

**Both relay-1023 fails are CLOSED. The design is clear to build at its stated, narrower scope.** This is a
docs-only design verdict, not approval of an implementation or evidence of a passing kernel run.

Reviewed exactly `4816d4a56..adb737f14`, one commit, ending at
`adb737f14c58e2b7f43640b5c83dc06a13eabdce` on `claude/ot126-codec-identity-deterministic`; the fetched tip matched.
Only `Plans/NOTE-2026-12-13-ot126-codec-identity-redesign.md` changes in that range. **NOTE** below means that
file at the reviewed commit; source line references also mean that tree. Re-read the relay-1023 RETURN,
`Plans/RETURN-2026-12-23-codec-identity-redesign-chad.md`, and checked its two failures against the revision.

## (2) Interrupt-off bound and effects — CLOSED

**What is checked, and from where** (`NOTE:20-42`) now specifies all three waits: pause acknowledgement gets
400,000 yields with IF=1 and `audio_hda_pause_not_acknowledged`; acquisition gets at most 1,000 `try_lock`
attempts with IF restored between attempts and `audio_hda_ctrl_busy`; post-check service progress gets the
same yield budget with IF=1 and `audio_hda_no_service_pass_after_check`. The successful guard alone spans
steps 2–7. `kernel/src/sync/irqsafe_mutex.rs:63-77` restores prior IF on failure; its drop releases the inner
lock before restoring IF (`:124-136`). `kernel/src/sync/switch_mutex.rs:207-227` makes one acquisition attempt,
not a hidden spin. Entering these attempts with IF=1 is part of the design.

**The interrupt-off interval: its bound and its effects** (`NOTE:53-88`) supplies a complete work bound for
the specified replacement: routing checks, enable write/read, counter snapshots, one handler invocation,
verdict read and restoration, with no waits, allocation or printing inside. The maximum is 70 logical
register accesses: two config reads, two enable accesses, two handler summary/mask accesses, 60 stream
accesses, two RIRB accesses, one verdict read and one restore write. The control omits the mask write.
This agrees with the clamped plan (`kernel/src/drivers/audio/hda_logic.rs:1189-1198`) and handler acknowledgement
body (`kernel/src/drivers/audio/hda.rs:1466-1488`) after the specified protocol/witness removal. The pending
counter update has no competing writer during the isolated call: service is paused, thread writers are
excluded by CTRL and real handler entries are excluded by IF/routing. The about-70 figure is a register-work
budget, not an instruction count: a config read uses an address-port write and data-port read
(`kernel/src/drivers/pci.rs:1295-1308`). It is expressly not a wall-clock bound (`NOTE:67-69`).

The listed effects are accounted for: this CPU delays timer/device interrupts and maskable IPIs; another CPU
can wait for CTRL with its own IF=0, or wait for CPU 0's IPI acknowledgement (`NOTE:71-85`). Neither creates
a deadlock or starvation dependency in this design: CPU 0 does not wait for either waiter and releases CTRL
before enabling interrupts. For example, CPU 1 requests CTRL or sends a shootdown while CPU 0 executes the
direct call; CPU 0 completes its finite register work, drops CTRL and permits pending interrupt delivery.
Acquisition contention instead exhausts its finite retry budget and fails. This is a progress argument under
continued CPU/device execution, not a scheduling-fairness or acknowledgement-latency guarantee. The note's
“until step 7” language describes the obstruction imposed by this interval, not all later scheduling delay.

**Timer wording qualification, not a remaining design fail:** `NOTE:76-77` describes one lost count for *a tick
folded into another*. It cannot mean at most one lost tick in total. Several periods may elapse with IF=0;
several ticks can therefore be lost. The handler increments the tick counter once per delivered entry
(`kernel/src/arch/x86_64/timer.rs:353`, with backlog collapse described at `:374-378`). The work bound gives
no numerical tick-loss limit. Lost elapsed-time accounting delays tick-based deadlines; it does not create
a circular wait in the finite critical section. A literal one-lost-tick-total guarantee would be unsupported.

Implementation must preserve the specified drop-before-print/wait order on failure paths too. These are
design requirements, not properties verified in newly built code; the commit contains no implementation.

## (3) Per-build verdict and shared counters — CLOSED

**The verdict, by build** (`NOTE:44-51`) and **What the control proves** (`NOTE:114-121`) now agree. Normal
requires pre-call irqs, masks and rearms above zero, then IRQS +1, MASKS +1 and INTCTL exactly 0. Control
requires only pre-call irqs above zero, then IRQS +1, MASKS +0 and INTCTL exactly `intctl_enabled`.
The control passes by detecting that injected fault; it cannot pass the normal predicate.

Concrete successful control sequence: real entries leave `(IRQS, MASKS, REARMS) = (n, 0, 0)`, with n > 0;
pause is acknowledged, CTRL acquired and enabled INTCTL written/read. The direct control call leaves
`(n+1, 0, 0)` and enabled INTCTL. That satisfies the control column, whereas the normal column rejects its
pre-call masks/rearms, MASKS delta and final INTCTL. This matches the cfg that skips both mask write and
MASKS increment (`kernel/src/drivers/audio/hda.rs:1454-1457`) and the existing harness exceptions
(`kernel/src/test_harness.rs:32421-32423`, `:32519-32523`). The shared post-resume service requirement is
still satisfiable: the direct call creates a new IRQS delta, and a running, non-quarantined service gate
can re-arm from it even in the control (`kernel/src/drivers/audio/hda.rs:1500-1536`;
`kernel/src/drivers/audio/hda_logic.rs:1245-1262`). No pre-call control re-arm is required to reach that point.

## (1) Attribution and (a) retained checks — CLOSED / PASS

The top-level disclaimer (`NOTE:13-15`) and **Given up, in plain words** (`NOTE:132-140`) explicitly attribute
no interrupt to any response. Four verbs may complete by polling. This closes the wording issue by giving
up the claim, not by proving attribution. **Why nothing can interleave** (`NOTE:90-112`) still supports the
isolated direct-call observation under its QEMU/routing assumptions.

Relay-1023 item 4 remains PASS at design scope: **What is removed** (`NOTE:142-153`) limits changes to test
machinery, keeps the four real verbs/vendor checks and requires the non-test per-function text comparison
for both named configurations. The original non-test enabling expansion remains the bare register write
(`kernel/src/drivers/audio/hda.rs:243-261`). This revision changes only the note; no binary identity is claimed.

Item 5 remains PASS: the explicit exclusions now include intermittent real-entry-only faults, the IDT/EOI
path and real hardware/SMM (`NOTE:108-109`, `:132-140`). Aggregate counters do not prove every real entry
masked, shutdown quiescence or the separate product re-arm race. **Order and cost** (`NOTE:168-175`) retains
the implementation's regression, text-proof and close-gate obligations.

The pitfall item remains PASS for the proposed disposition. **What CP-124 now says** (`NOTE:155-166`)
retains the false-acceptance trap/general rule, replaces the protocol with isolation plus the effect-removed
control, records retirement and points to the separate re-arm fix. The existing entry
(`docs/concurrency-pitfalls.md:5036-5096`) still records the dated incident and original work with
principle-only Dekker/seqlock references. Its old protocol/model/witness claims still require replacement
during implementation; this docs-only revision does not pretend to have updated that entry.

**Verification:** fetched origin; read standing dispatch, relay 1028, prior RETURN, full revised note and
pinned diff; checked the referenced mutex, handler, service, gate, timer, PCI, harness and pitfall source.
`git diff --check 4816d4a56 adb737f14` passed. Semantic search was unavailable; used direct reads.
No build, tests, QEMU, kernel-text comparison or close-gate run; no reported runtime result is adopted as
my own. Only this RETURN is changed on the requested branch, based on origin/main.

**Cleanup:** removed nothing; no throwaway checkout, worktree, build output or other generated artifact was created.
