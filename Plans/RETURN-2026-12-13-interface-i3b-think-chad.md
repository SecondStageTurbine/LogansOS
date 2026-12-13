<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 846 — I3b presence THINK review

Reviewed `docs/THINK-2026-12-13-interface-i3b-presence-live.md` at `ac9ae6379` on `claude/ot127-i3b-think`, not a later branch tip. Design read only; no code changes, build, or tests. The semantic-search service was unavailable, so I used direct reads of the pinned source and referenced docs.

## 1. Measurement sources — PASS, with a semantic note

- `docs/THINK-2026-12-13-interface-i3b-presence-live.md:43-47` assigns turn state and trusted panels to the WM, decode count and phase to the kernel, and the Workfield member to the WM. There is no client-supplied presence sample.
- The pinned WM has a `workfield::Turn` in its own scene and starts it when dispatching the intent (`userland/neo-init/src/desktop_session.rs:356-358,2641-2643`); the WM workfield module records surfaces and the `neo-atrium` room owns member identity (`userland/neo-init/src/desktop_session.rs:11168-11334`; `userland/neo-atrium/src/workfield.rs:43-76`). A client can request a real action that changes this measured state, but cannot directly write the WM's turn or room ledger.
- The turn predicate is a WM-observed handoff without a matching done (`:43`); a client/Arthur can delay completion by continuing work or failing to finish, but the light then reports a real in-flight turn at the waiting level. It cannot manufacture the higher decode-rate level from that state alone (`:97-98`, `:115-122`). The picker is WM-owned (`:44`).
- The process counter and phase are kernel atomics written only by the generating thread (`:56-61`). The client controls neither field. Generation code is the only proposed source of counter growth; a cancelled/erroring call may still leave a nonzero count for tokens it already produced.
- The thread endpoint is described as the newest Workfield member (`:26-27`, `:47`), which is a WM-measured proxy, not necessarily proof of the surface actually focused or touched. Keep that distinction explicit in the implementation and user-facing claim; the note currently calls it “touching.”

## 2. Counter, authority, leakage, and cost — PASS, measurement still required

- The existing real-LM loop is `generate_inventory_greedy` in `kernel/src/arch/x86_64/syscall.rs:4696-4737`; the token loop has a per-step hook at `:4737`. The proposal places one atomic increment per successfully decoded token there and requires coverage of the plain, constrained, masked, and real-LM paths (`docs/THINK-2026-12-13-interface-i3b-presence-live.md:60-61,170-173`). Increment after a token is actually produced so an error at the start of a step cannot count a token that was never produced.
- Userland cannot write a `Process` field through its address space; the proposed fields live in the kernel process object (`:56-61`; `kernel/src/sched/process.rs:509-565`). The process struct and decode loop are the right ownership boundary. Ensure every compiled generation path increments, including any non-inventory `sys_generate` implementation, not only the gate image path.
- `SYS_INSPECT` checks `process_rights::INSPECT` before looking up a target (`kernel/src/arch/x86_64/syscall.rs:9252-9260`); the process right is capability-defined (`kernel/src/sched/process.rs:154-159`). Thus a caller without an inspect capability cannot read another process's snapshot. The v2 extension will disclose progress to holders of that authority, so the WM must keep Arthur's inspect handle private and must not grant it to ordinary clients.
- One relaxed atomic read-modify-write per output token is not literally free, and the WM's frame polling can move the cache line across CPUs. The forward-time comparison in `docs/THINK-2026-12-13-interface-i3b-presence-live.md:128-130` is the right discriminator; the overhead remains unmeasured until that gate runs. No test or performance result was run for this design review.

## 3. `SYS_INSPECT` v2 ABI — FAIL overall

The compatibility direction is sound: current `sys_inspect_impl` accepts exactly the 68-byte v1 length and constructs the v1 record (`kernel/src/arch/x86_64/syscall.rs:9241-9283`); dispatching 68 bytes to that same writer preserves v1 output unchanged (`docs/THINK-2026-12-13-interface-i3b-presence-live.md:62-65,123-124`). Reject all other unsupported sizes rather than treating arbitrary larger buffers as v2.

The THINK says the v2 oracle will be hand-laid but gives no byte example. Here is an independent tail example for the proposed `repr(C)` v1-prefix-plus-fields layout on x86_64: v1 ends at byte 67; C alignment inserts bytes 68-71 before the `u64`; choose `decoded = 0x0102030405060708`, `infer_phase = 2`, `_pad = 0`. Then bytes 68-87 must be:

```text
00 00 00 00  08 07 06 05 04 03 02 01  02 00 00 00  00 00 00 00
| alignment |       decoded u64       |  phase  |      pad      |
```

This implies an 88-byte v2 record. Add this (and a hand-laid full-prefix example or offset table) beside the v1 oracle; do not derive expected bytes from the Rust struct under test.

## 4. Rejected alternatives — PASS

- Self-reporting is correctly rejected because it gives Arthur control over the signal and cannot report while blocked in `sys_generate` (`docs/THINK-2026-12-13-interface-i3b-presence-live.md:70-72`).
- One token per syscall is correctly rejected: it loses the per-call KV cache and changes the scope of the repetition guard, so it costs more and can change output (`:73-75`).
- Writable shared progress memory is correctly rejected because Arthur could overwrite the same mapping (`:76-78`). The global watchdog count is also correctly rejected because it is not process-attributed (`:79-80`).

## 5. Slices, switches, and tests — FAIL overall

- **I3b-0 classification: PASS.** It uses WM state only and has no kernel change (`docs/THINK-2026-12-13-interface-i3b-presence-live.md:143-150`). **I3b-1 classification: PASS.** It adds process fields, decode-path updates, and an ABI extension, but not scheduler/SMP-core work (`:56-65,91-92,146-147`). Cross-CPU atomics still need the stated ordering review.
- **I3b-0 switch: PASS.** `desktop-presence` has an off behavior and named legacy witnesses `desktop_home_boot` and `desktop_workfield_boot` (`:104-106`); the on-path falsifier is `desktop_presence_boot` (`:115-122`).
- **I3b-1 switch: FAIL.** `inference-progress` is named and has an off contract (`:107-108`), but no named test proves off leaves the fields unwritten and v2 reads them as zero. The v1 oracle only proves v1 ABI preservation. Add a named off-mode test for the counter and phase, plus a v2-zero assertion.

## 6. Pitfalls, park rule, prior art — FAIL overall

- The table names relevant classes and discriminators: CP-11 atomic ordering, CP-13 multi-field snapshot, CP-14 park/wakeup, and CP-66 killed-process cleanup (`docs/THINK-2026-12-13-interface-i3b-presence-live.md:82-92`). CP-11's monotonic-reader test and comment match the relaxed-counter invariant; CP-13 explicitly accepts a one-frame stale phase because no value is derived from the pair; CP-14 names a frame-gap failure; CP-66 fails closed on inspect failure.
- Seat J's single new input is clearly stated: `PresenceAnimating` in `PendingWork`, adding the next-frame deadline while light remains nonzero or the turn remains in flight (`:88,168-169`). That is the necessary park-rule seam for decay after a turn ends.
- The survey gives a licence for each entry (proprietary, MIT, GPL-2.0) and an overall check date (`:152-161`), but explicitly says the candidates' last-commit dates were not checked (`:163-164`). Since the checklist asks for dates, this is incomplete. Record candidate/source dates or mark those entries undated and verify them before relying on the survey.

## 7. Invariants and J.c. — PASS, with J.c. review required

No stated invariant is relaxed: the light remains measurement-driven, level zero adds nothing, and off mode retains today's behavior (`docs/THINK-2026-12-13-interface-i3b-presence-live.md:7-9,19-25,104-109`). The explicit unresolved question—whether the look reads as presence rather than decoration—requires J.c. to review the rest/mid-answer captures (`:135-139`). J.c. should also confirm that “newest Workfield member” is an acceptable stand-in for the claimed touched surface (`:26-27`).

## Review execution

Read the pinned THINK, `kernel/src/arch/x86_64/syscall.rs`, `kernel/src/sched/process.rs`, `docs/concurrency-pitfalls.md`, and `docs/THINK-2026-12-04-interface-gap-and-ladder.md`. No tests or builds were run because this was a design-only review. Main open points are the missing independent v2 byte oracle, missing inference-progress off-mode test, and missing prior-art dates.

Cleanup: removed this relay's throwaway worktree; no build output was created.
