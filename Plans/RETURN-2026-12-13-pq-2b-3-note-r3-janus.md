<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 959 — installer admission note, revision 3

**Reviewer:** janus, with the requested GPT-6-Astra / high review pass (different from relays 933/950).
**Date:** 2026-12-13. **Result: PASS as a conditional design; relay-950 findings CLOSED.**
This is not implementation qualification. Kernel timing, compiled-stack evidence and the composed power-cut
scenarios remain build gates. No write-guard change or landing of the blocked half is approved here.

Reviewed the complete `docs/THINK-2026-12-13-ot129-2b3-install-admission.md` at
**7ff5ce98dae0abd957a158b204b6b29561bc53b0**, and the requested file-only range
**6e759cbf550890dae67ea2a7e7cf4d3e9ffe3b4d..7ff5ce98dae0abd957a158b204b6b29561bc53b0**.
The named endpoint was also the fetched tip of `claude/ot129-pq-2b-think`. Read both earlier RETURNs and
section 11's mapping. This RETURN starts from main **7a20de8917362574d6ff8854e6983bc74e473620**;
unqualified code citations below mean that revision. Note line numbers mean the reviewed endpoint.
**2b.2** means **022b447d9e3958a6a10c9df0c4c0f21f0afcef63**, the admission revision cited in relay 950.

**2A. Contention and masked intervals — CLOSED as construction; measured acceptance still owed.**

Note section 3.1, lines 56–67, now requires two separate borrowed-stack entries: one anchor dual-signature
check, then one manifest dual-signature check. Each includes Ed25519, ML-DSA-87 and signature-message hashing.
The distinction agrees with **2b.2** `userland/signed-manifest-core/src/verify.rs:36`, `:43`, `:99`, `:208`.
The runner must open a real interrupt-service window before acquisition, after each failed try, and after
release. Windows belong on the caller's stack with the borrowed stack released; switching back must precede
release. Saving/restoring the original IF state alone is insufficient. Main's actual precedent executes
an instruction between enable and disable (`kernel/src/mm/inference_stack.rs:374`, `:377`, `:378`), and
`docs/concurrency-pitfalls.md:119` explains CP-73's STI-shadow issue. The proposed rule explicitly requires
that instruction, rather than permitting adjacent STI/CLI.

Checked the relay-950 contention schedule with holders A and B and shootdown sender C. A acquires and starts
its one check. B fails a try and opens its window. C sends to A and B: B can ACK at a failed-try window;
A ACKs in its post-release window. B may acquire immediately after A releases, before A's window finishes,
but B's earlier wait has already been interrupted. If C's request instead arrives just after B's last
window and B wins the lock, B withholds that ACK only for B's one check plus runner overhead. A's and B's
checks do not concatenate into one CPU's masked interval. The same argument holds if an unfair third
contender repeatedly wins: a losing waiter keeps opening windows. There is no FIFO or bounded acquisition
latency promise, and the note now says so.

Main acknowledges only when its IPI handler runs (`kernel/src/mm/tlb_shootdown.rs:343`, `:363`), retains
ready CPUs as targets (`:370`), and enforces a 50 ms final deadline (`:21`, `:393`). The windows therefore
repair the prior wait-plus-own-verification counterexample. This proves the runner's contention structure,
not a whole-installer latency bound: artifact SHA-512, claims and I/O remain outside it (note line 63).
The no-park/no-callback/no-sleep/no-mapping-change rule applies through the complete check call graph.

Note section 3.1, lines 69–108, measures the complete anchor-plus-release operation on the host using
kernel-target code. The reported means are **0.81 ms release, 1.21 ms optimised dev, 76.9 ms plain dev**.
Those are the seat's measurements, not mine. They support feasibility and the decision to qualify an
optimised profile; they do **not** demonstrate a maximum of 10 ms for a kernel masked section. Twenty
best/mean samples are not a worst-case bound; dividing the combined time by two does not measure either
check, and best-versus-mean does not establish cold-cache overhead. The QEMU slowdown multipliers are
explicit assumptions, not guest-clock measurements. Do not infer tick progress from those numbers.

The acceptance method in section 5, lines 274–288, is appropriate: timestamp every entire masked interval
and retain the maximum under two/four-CPU contention, with concurrent shootdowns and tick observations.
Include acquisition attempts, stack preparation/high-water scanning, switches, cleanup and release before
the actual service window, not just the crypto closure. Use a calibrated elapsed-time source that advances
while IF is clear; tick counts alone cannot time the interval, and a sub-period check may legitimately
span zero ticks. Exercise first/cold calls, both checks,
valid and refusal paths, and the actual dev/release feature/profile combinations. The required result is
**at most 10 ms per section**, not merely “near” the host mean; section 9, lines 365–368, supplies that
hard gate and requires the interrupts-on redesign if it fails. A 10 ms section leaves margin below 50 ms,
but does not alone prove every device's latency or overall installation responsiveness.

**2, machine check and stack reserve — CLOSED as a requirement; chosen proof still owed.**

Note section 3.1, lines 64–65, and section 5, line 288, now agree. Main installs distinct per-CPU NMI and
double-fault stacks (`kernel/src/arch/x86_64/gdt.rs:100`, `:101`, `:102`) and selects them in the IDT
(`kernel/src/arch/x86_64/idt.rs:297`, `:300`). Machine check has no IST selection (`:291`) and reaches
its fatal path on the interrupted stack (`:1167`). IF masking does not exclude it. The build must either
measure the entire exception entry/handler/fatal path against the verifier's remaining stack, or provide
and verify its own stack on every CPU. No longer does the test list assume the latter already exists.

192 KiB minus the earlier plain-dev measured 159,464 B leaves 37,144 B, a starting reserve rather than a
proof of exception headroom. The optimised profile changes the measured use, so remeasure the actual
runner and compiled path. Main's ordinary thread stack remains 32 KiB (`kernel/src/sched/thread.rs:58`);
the borrowed-stack size does not enlarge all threads. Test the exception rule at deepest verifier use,
on each CPU, including the fatal path. This is explicitly owed evidence, not an observed overflow.

**2B. Overflow guard and compiled frame bound — CLOSED as a conditional rule.**

Note section 3.1, line 66, section 5, lines 276–277, and section 6, line 328, withdraw the one-page
guarantee. Main states that it emits no stack probes and that a frame can skip its guard
(`kernel/src/mm/inference_stack.rs:42`, `:47`). The proposed 1 MiB unmapped lower extent plus a demonstrated
compiled-path maximum frame below that extent addresses the earlier guard-skip case; IF masking by itself
does not. The extent must remain unmapped in every relevant page table, and the compiler/disassembly
audit must cover the actual runner and complete reachable path, including assembly/dynamic stack changes
where a frame-size report alone is insufficient. High-water measurements complement that audit; they do
not replace it. With the bound established, the stated outcome is #PF or #DF and stop. Without it the note
claims no overflow outcome. `StackTooSmall` remains an entry refusal only. No compiled-frame bound was
measured or certified by this review.

**5. Eight cut rows, record ordering and boot barrier — CLOSED.**

Note section 3.4, lines 182–227, now gives relay 950's eight rows, explicitly for a fresh blank target on
readable media. Checked each against main's ordering and classifier:

| Note row / cut | Checked outcome and enforcing source on main |
|---|---|
| 1: W1 before a valid durable backup header | Blank/Fresh if blank-prefix/signature checks pass; otherwise Foreign/refuse. `kernel/src/drivers/block/install_logic.rs:154`, `:164`, `:177`. No installed loader yet. |
| 2: W1 backup durable; W2 with that backup intact | Incomplete/Finish even with absent or partial primary. W1 backup publication at `install_logic.rs:322`, `:432`; fallback at `kernel/src/drivers/block/gpt_logic.rs:275`, `:285`; classification at `install_logic.rs:206`. |
| 3: W3 through its successful end | Incomplete/Finish. ESP/template and slot-A writes are `kernel/src/installer.rs:599`, `:661`; a kernel that loads must stop at the proposed barrier. |
| 4: W4, W5 deployment/manifest, through first-copy durability | Incomplete/Finish; zero or one valid record copy; barrier stops. Payload stages precede W6 at `install_logic.rs:342`, `:348`; new record ordering is note line 188. |
| 5: First copy durable, through the second | Incomplete/Finish; at least one valid record copy; barrier still stops. Same stage order, with both individual record syncs required by note line 188. |
| 6: Both copies durable/read back, remaining W5 and before W6 | Incomplete/Finish despite a complete record; barrier stops. W5 write/flush/verify/flush must finish before W6 (`install_logic.rs:342`). |
| 7: W6 while primary validates incomplete | Incomplete/Finish; barrier stops despite complete backup. Backup-first writes at `install_logic.rs:348`; valid-primary preference at `gpt_logic.rs:282`. |
| 8: W6 primary invalid and complete backup selected, or complete primary; after W6 | Installed; neither Fresh nor Finish (`install_logic.rs:177`, `:206`). Record already durable. Arrays precede headers (`install_logic.rs:423`, `:432`). |

The last two rows correctly distinguish a valid incomplete primary from an invalid primary falling back
to a complete backup. Record write, sync or readback failure prevents W6 by the new W5 contract; main's
state machine already propagates payload/flush/verify errors before advancing (`install_logic.rs:343`).
There is no claimed current record implementation on main. Under the specified barrier and record-before-
clear order, I find no listed cut that runs an installed system without its record while INCOMPLETE is clear.
W3 through pre-record W5 can load a kernel without a record, but the marker remains and that kernel stops.

Section 3.4, lines 196–203, now binds the barrier to the kernel's boot disk, using the identity seam at
`kernel/src/boot_medium.rs:23`, and places it before boot mounts (`kernel/src/main.rs:970`) and userland
(`:1130`). Main instead skips incomplete partitions (`kernel/src/fs/mod.rs:1269`, `:1499`) and can continue
without a valid volume (`:1645`). That is correctly distinguished from stopping before any mount or write.
Check with two disks in reversed enumeration order: an incomplete unrelated disk must not stop a complete
boot disk; an incomplete boot disk must stop even when another complete volume could be mounted.
Missing/ambiguous boot identity must not silently become permission to bypass the barrier.

Section 5, line 302, now makes this exact table the power-cut oracle, including cuts inside and between
the record's two writes and syncs, followed by classification and target boot. Both sector sizes, record
failure/readback failure and repeated Finish remain required (lines 303–309). These are test obligations;
no disk cuts or boot tests were run for this RETURN.

**3 and 8. Mapping, tests, prior art and dependencies — CLOSED, with two wording notes.**

Section 3.2, lines 149–157, explicitly calls dotted manifest names a new mapping. Main's names remain
hyphenated (`kernel/src/install_bundle_logic.rs:71`), with a 32-byte header and five 96-byte rows (`:61`,
`:76`). The byte oracle must fix the mapping and SHA-512s. The separate-module order remains acyclic:
bundle, pin, kernel, manifest, image (`tools/xtask/src/install_bundle.rs:6`, `:98`). Inventory checks both
directions over the table, every stored part, deployment and all pinned sources; compare
`kernel/src/installer.rs:166`, `:219`, `:240`, `:733`. This does not rename bundle parts or alter rung 2a.

Section 5 now explicitly covers maximum masked intervals with shootdowns/ticks, IF-on and IF-off
restoration, per-CPU exception choice, compiled frames and mappings. The failing entry test is **176 KiB
minus one page remaining**, not 192 KiB minus one page (line 284). Main's underlying ML-DSA check is
`userland/pq-core/src/mldsa87.rs:36`, `:195`; the additional 16 KiB margin is **2b.2**
`userland/signed-manifest-core/src/verify.rs:61`, `:71`. This closes the incorrect test threshold.

The pitfall/prior-art section is present (section 6, lines 311–330), with the in-tree stack's MPL-2.0
licence, revision/date, and now-correct no-probes limitation. The inherited TUF reference is identified;
AVB remains explicitly unverified by the seat, without an invented licence/date. This review confirms the
local precedent and disclosure; it does not certify the external claims or supply missing upstream evidence.

Two nonblocking wording corrections should accompany the implementation dispatch:

- Section 3.1's CP-73 row, line 102, still says “one section per install; not in a loop.” The normative
  rule is two checks with windows plus retry windows; use that wording. The explicit rule at line 62
  closes the finding despite this stale summary.
- Line 79's “dev, as the workspace builds it today” is not established by the presented probe recipe.
  Main already optimises `pq-core`, `ml-dsa` and much of their dependency closure (`Cargo.toml:245`,
  `:250`, `:254`, `:272`), whereas the note's optimised comparison uses every dependency at level 3.
  Record the exact probe manifest/profile and qualify the final kernel dependency closure; do not call
  76.9 ms a measured current-main kernel time, or assume optimising only a named subset reproduces 1.21 ms.

Section 8's twelve guard dependencies are unchanged in substance across the requested diff. The type-2
normal-write blocker still exists: `kernel/src/drivers/block/write_guard_logic.rs:52`, `:161`, `:466`, `:501`
accept type 1 through both whole-volume and typed-partition routes. Private objects still must be accounted
for by both witnesses, not just decoded or hidden from users; main's mount validation walks children and
checks the live set (`kernel/src/fs/neofs/mount.rs:488`, `:490`, `:511`). No new guard validation is claimed.

The earlier closures are retained: section 2 correctly describes SFMASK IF-off entry
(`kernel/src/arch/x86_64/syscall.rs:725`) and synchronous execution (`:10503`,
`kernel/src/installer_ui.rs:170`, `:183`). Section 3.3 preserves Installed refusal regardless of record
readability (`kernel/src/drivers/block/install_logic.rs:177`). Section 4's verify-only RUN refuses even a
valid bundle before W1, returns no prepared write state and retains no claim; it cannot fall through to
main's immediate install after preflight (`kernel/src/installer_ui.rs:183`). Feature-off identity and
no runtime unsigned bypass remain explicit obligations in section 3.6.

**Work performed and remaining gates.** Fetched, read the standing dispatch/queue and repository guidance,
reviewed the exact note range and complete revision, and manually traced line-numbered main and the cited
2b.2 code. Used the requested different-model review pass. Semantic-search health was unavailable; used
direct reads and exact-symbol searches. No build, host test, QEMU, close-gate, benchmark, fault injection
or external prior-art fetch ran. Host figures are the seat's reported evidence.

There is no remaining relay-950 design failure requiring a counterexample schedule. Before qualifying the
build: establish the exact optimised profiles; measure the complete kernel masked intervals under the A/B/C
schedule above; demonstrate stack high-water, exception reserve/IST and compiled-frame bounds; run the
eight-row cut oracle, two-disk boot-barrier cases, negative controls and feature-off checks. The record half
continues to wait on section 8. Only this RETURN is changed.

Cleanup: no throwaway checkouts/worktrees, temporary files or build output were created; nothing required removal.
