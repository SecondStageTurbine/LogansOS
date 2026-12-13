<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 950 — installer admission note, revision 2

**Reviewer:** janus. **Date:** 2026-12-13. **Result: FAIL; revise items 2, 5 and their test obligations before implementation approval.**

Reviewed only the requested note's diff **723c8358b..6e759cbf5** and its complete revision at
**6e759cbf550890dae67ea2a7e7cf4d3e9ffe3b4d**, also the fetched tip of `claude/ot129-pq-2b-think`.
Read relay 933's RETURN and revision 2's section 10. This RETURN starts from `origin/main`
**6c6004ba43e1b5285f2fffef8ed65469ff15eb9f**; unqualified code citations mean that main.
**2b.2** below means **022b447d9e3958a6a10c9df0c4c0f21f0afcef63** on
`claude/ot129-pq-2b-2`; **store** means **9b3d598f7**. Note sections and line numbers mean revision 2.
This is a design review: CLOSED means the stated design fixes a finding, not that implementation has passed.

## 1. Today's syscall and explicit IF discipline — CLOSED

Note **section 2, lines 31–43; section 3.1, line 61; section 10, line 312** correct the factual error.
SFMASK clears IF (`kernel/src/arch/x86_64/syscall.rs:725`); entry loads the thread's kernel RSP and calls the
dispatcher without STI (`:883`, `:928`). The dispatcher and installer arm do not open a compute window
(`:1109`, `:1516`, `:10503`), and `enter_syscall` merely marks the thread
(`kernel/src/sched/scheduler.rs:1704`). `installer_ui::run` synchronously calls preflight then install
(`kernel/src/installer_ui.rs:170`, `:183`). Normal stacks are 32 KiB
(`kernel/src/sched/thread.rs:58`); the real-brain test exception is 256 KiB (`:65`).

The resident bundle and compiled pin remain accurately described (`kernel/src/installer.rs:59`, `:61`,
`:133`, `:144`). Individual I/O waits can park (`kernel/src/drivers/block/virtio_blk.rs:914`); the comments
calling the whole installer IF-on (`kernel/src/installer.rs:30`) do not enforce it.
The proposed runner explicitly establishes and restores IF. Main provides the relevant restoration seams
(`kernel/src/arch/x86_64/mod.rs:518`, `:556`); inference actually enables interrupts around its closure
(`kernel/src/mm/inference_stack.rs:263`, `:359`). Revision 2 correctly proposes a different state for its runner.

## 2. Borrowed stack, lock, size and outstanding evidence — PARTLY CLOSED; OPEN

**Closed scope/lifetime findings:** note **section 3.1, lines 56–82; section 3.4, line 141; section 10,
lines 313–316** now give one scope: anchor and release signature verification, pure kernel-memory work,
IF off, plain spin lock, no sleeping allocation, park, I/O or installer callback. Artifact SHA-512, the claim,
all writes and record construction/persistence stay on the caller's stack outside it. Thus the old sequence
"A parks in W5 holding the verification lock; A is killed; B waits forever" is excluded by the proposed scope.
Main's token park and kill rules are precisely why this matters (`virtio_blk.rs:914`,
`kernel/src/sched/scheduler.rs:1651`, `:1660`). No maskable timer can preempt or migrate the holder, and no
normal same-CPU call can enter it again under these rules. The dispatch must preserve the non-callback rule
through the complete called graph; it must not add diagnostics or an I/O helper inside this scope.

The install claim supplies record-writer exclusion, separate from the stack lock
(`kernel/src/drivers/block/install_claim.rs:305`; note lines 69–72). Independent worker lifetime is no longer
needed for this nonparking signature section. This equivalence does not supply post-boot record serialization,
nor fix the existing installer's teardown behavior outside the signature section.

**Size arithmetic is justified as a starting budget.** 192 KiB = 196,608 B; subtracting the seat's measured dev
159,464 B leaves **37,144 B**. Two 4 KiB guard pages would reserve 204,800 B total, with 196,608 B usable.
The qualification at **1ad67bdd4**, `Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md:56`, `:89`, reports
94,792 B release and 159,464 B dev from a host-run kernel-target probe. These are the seat's measurements.
**2b.2** `userland/signed-manifest-core/src/verify.rs:61`, `:71`, `:74` requires 176 KiB remaining and
provides 192 KiB; main `userland/pq-core/src/mldsa87.rs:36`, `:195` supplies the underlying 160 KiB check.
Real-path dev/release high-water measurement is correctly still owed (note section 5, lines 218–220).
No measured overflow is alleged.

**OPEN A — the masked interval is not bounded by one verification.** Note lines 62 and 67 count one holder's
work, but a waiter masks interrupts while acquiring the lock and then performs its own verification. Even
two callers give a waiter's interval of approximately **wait + own verification + runner overhead**; a plain
spin lock supplies no FIFO or starvation bound. Restoring an IF-off caller also supplies no interrupt-service
window by itself. This is the specific CP-63/64/74 class (`docs/concurrency-pitfalls.md:109`, `:110`, `:120`).
Main's shootdown final deadline is **50 ms** (`kernel/src/mm/tlb_shootdown.rs:21`, `:393`); CPUs remain targets
while ready (`:370`), and the IPI must execute to acknowledge (`:343`, `:363`).

Concrete admissible timing case, not a benchmark: A takes 30 ms, B masks just after A acquires and then takes
30 ms itself. C sends B a shootdown just after B masks. Each verification is below 50 ms, yet B cannot ACK
for nearly 60 ms and C panics. More contenders can extend the wait further. The note's tests can obtain both
correct verdicts and still miss this interleaving. Measure the entire uninterrupted IF-off interval, including
contention, stack preparation/checking and return; define a bound with margin below the shootdown deadline
and an explicit tick/device-latency budget. Prove the contention bound or design interruptible/bounded
acquisition. Exercise concurrent shootdowns and tick progress. **Two post-quantum verifications with IF off
are not established acceptable by the present evidence.** Merely measuring an uncontended closure is inadequate.
An interruptible fallback needs the full reserve/lifecycle design already required by section 9, decision 1.
The absence of a measured time is an explicit uncertainty, not itself this failure; the incorrect interval and
unbounded acquisition claim are the design defects.

There are two ML-DSA verifications here, plus two Ed25519 verifications: **2b.2** `verify.rs:92`, `:99`, `:208`
each invoke `check_signatures`, which runs both algorithms (`:36`, `:43`). Measure the complete anchor-plus-
release operation, including signature-message hashing, rather than interpreting "two signatures" as two
algorithm calls. The hashing excluded from the borrowed stack is the artifact inventory hashing.

**Exception-stack uncertainty is the right second axis, and main already answers part of it.** The per-CPU
TSS has dedicated NMI and double-fault stacks (`kernel/src/arch/x86_64/gdt.rs:100`), selected by the IDT
(`kernel/src/arch/x86_64/idt.rs:297`, `:300`). **Machine check has no IST selection** (`:291`); its fatal handler
uses the interrupted stack (`:1167`). IF off does not exclude it. Note line 65 correctly allows a measured,
stated frame allowance when an exception has no separate stack. Resolve that alternative explicitly, including
the fatal path, or provide and prove a separate stack on every CPU. Section 5 currently instead demands that
machine check use its own stack. Do not report all three as already independent. These are outstanding build
evidence requirements, not an observed overflow or a reason to change the write guard.

**OPEN B — a one-page guard does not establish the claimed overflow outcome.** Note line 66 and the inference
prior-art row at line 260 promise a fault/stop and say IF off avoids the precedent's limits. Main explicitly
says there are **no stack probes** and that a sufficiently large frame can step past its guard
(`kernel/src/mm/inference_stack.rs:42`, `:47`); disabling interrupts does not change that. Concrete frame
case: RSP is 2 KiB above the usable bottom; an 8 KiB decrement first touches 6 KiB below it, beyond a 4 KiB
low guard. If mapped memory lies there, the guard does not trap that write. This is a counterexample to the
unconditional guarantee, not a claim that the measured verifier currently takes that path. Prove the compiled
path's maximum unprobed decrements/accesses and surrounding mapping suffice, or specify probing/a sufficient
unmapped extent. The entry check cannot prove this property. Retain the corrected distinction between an entry
`StackTooSmall` and a later fault, and allow #DF as well as #PF as the precedent documents.

## 3. Manifest transport, build order and inventory — CLOSED

Note **section 3.2, lines 90–114; section 10, lines 317–318** removes both cycles. Main builds the five-part
bundle from loader/seed inputs before compiling its pin into the kernel (`tools/xtask/src/install_bundle.rs:6`,
`:31`, `:46`, `:98`; `kernel/src/installer.rs:61`). A separate signed module may then name the completed kernel;
assembling the image changes neither kernel nor bundle. The order **bundle → pin → kernel → manifest → image**
is acyclic. The manifest does not name itself as an artifact.

The raw table really is 32 + 5 × 96 = 512 bytes (`kernel/src/install_bundle_logic.rs:61`, `:76`, `:424`);
each stored part's digest is in it (`:442`). The inventory explicitly covers that table, all five stored parts,
the kernel/four deployment modules (`kernel/src/installer.rs:166`), and **every** returned pinned source
(`:219`, `:240`, `:733`), with length and SHA-512 in both directions. Changed model/vocab content and extra
or omitted artifacts therefore cannot pass the proposed W0 inventory. The proposed dotted names are a new
manifest mapping, not a change to main's hyphenated bundle names (`install_bundle_logic.rs:71`). Fix that map
in the promised byte oracle. The five existing artifact kinds and sorted unique entries suffice without a 2a
format change (**2b.2** `userland/signed-manifest-core/src/release.rs:49`, `:247`); `check_artifact` alone is
not completeness enforcement (**2b.2** `verify.rs:398`), which the new two-way loop correctly acknowledges.

## 5. Record ordering and boot barrier — CORE GAP CLOSED; CUT TABLE OPEN

Note **section 3.4, lines 141–159; section 10, lines 320–322** now correctly places bootability at W3.
Main writes the loader/template then slot-A sources (`kernel/src/installer.rs:599`, `:629`, `:661`), and the
configuration directly names them (`tools/xtask/src/esp_template.rs:48`, `:59`, `:63`). The proposed installed
kernel stops on its boot disk's INCOMPLETE partition **before userland, mounting nothing and writing nothing**.
That is a valid design repair. Main's current behavior merely skips incomplete partitions and can continue
booting (`kernel/src/fs/mod.rs:1269`, `:1499`, `:1645`); reusing that behavior would not implement this barrier.
Use boot-medium identity (`kernel/src/boot_medium.rs:23`), not the first unrelated incomplete disk. The new
check must precede normal boot mounts (`kernel/src/main.rs:970`) and userland (`:1130`).

W5 now requires the manifest object, both record writes/syncs and both readbacks, with any failure preventing
W6. This fits main's propagation of payload/flush/verify failure before advancing
(`kernel/src/drivers/block/install_logic.rs:342`, `:348`) and the store's commit-plus-fsync
(**store** `kernel/src/fs/neofs/inode.rs:1278`). W6 alone publishes complete tables, backup then primary
(`install_logic.rs:348`). **Under the proposed barrier and durability ordering, I find no cut that leaves a
bootable running system without its record and without INCOMPLETE.** W3 through pre-record W5 remains loader-
bootable, but marked and stopped. This is a design conclusion, not a power-cut test result.

**OPEN — section 3.4's cut table, lines 165–171, is neither complete nor correct row for row.** A concrete
counterexample to the W1/W2 "Refused" row is a cut just after W1's backup header flush, or during W2 before
its primary header: the backup table is valid and incomplete, so **Finish is offered**. Main writes that backup
in W1 (`install_logic.rs:322`, `:432`); GPT reading falls back to it (`gpt_logic.rs:275`); classification and
admission select Incomplete/Finish (`install_logic.rs:151`, `:206`, `:177`). An earlier W1 cut can still be
Blank and offer Fresh. Even the existing sector-subset model checks these outcomes
(`tools/install-state-logic-tests/src/tests.rs:128`, `:196`), rather than universally refusing W1/W2.

Replace the table with outcomes at least as precise as these (fresh install from a blank disk, readable media;
the existing sector-write model, with invalid/unreadable GPT handled separately):

| Cut | Installer offer | Target boot outcome with the proposed barrier |
|---|---|---|
| W1 before a valid backup header persists | Blank/Fresh if the blank-prefix/signature checks still pass; Foreign/refuse if a torn/unreadable GPT fails those checks | No installed loader |
| W1 after valid backup publication; W2 throughout with that backup intact | Incomplete/Finish, even if the primary is absent/partial | No installed loader yet |
| W3, including its successful end | Incomplete/Finish | May fail to load; if our kernel loads, stop at barrier |
| W4; W5 deployment/manifest; before or during first record-copy durability | Incomplete/Finish | Stop; zero or one durable valid record copy |
| First record durable, including during the second copy | Incomplete/Finish | Stop; at least one valid copy |
| Both copies durable/read back, remaining W5 barriers, and before W6 | Incomplete/Finish | Stop despite a complete record |
| W6 while primary still validates as incomplete | Incomplete/Finish; a complete backup does not override a valid primary | Stop; record already durable |
| W6 once primary invalidates and complete backup is selected, or complete primary validates; after W6 | Installed; neither Fresh nor Finish | Boot with record |

GPT copy preference is `kernel/src/drivers/block/gpt_logic.rs:282`; W6's arrays precede their headers with
flushes (`install_logic.rs:423`). Its early cuts can leave both tables incomplete or invalidate the backup
while primary is still incomplete, not only "one complete, one not." The note omits the after-both-records/
before-W6 interval and does not explicitly cover cuts inside either record write. Its W6 offer, "table rules
pick the valid one," is not an offer: state Installed/refuse versus Incomplete/Finish explicitly. These errors
do not reopen the repaired record-before-clear invariant, but they make the stated test oracle wrong.

## 7. Verify-only half — CLOSED

Note **section 4, lines 193–206; section 10, line 323** explicitly refuses **every** RUN before W1, including
valid signed inputs, returns no Prepared, retains no claim, and submits no writes. LIST only reports verification.
That closes relay 933's valid-input fall-through to `installer_ui::run`'s existing immediate install
(`kernel/src/installer_ui.rs:170`, `:183`; `kernel/src/installer.rs:518`). Main already drops LIST preflights
and releases their claims (`installer_ui.rs:109`, `:139`; `install_claim.rs:185`). The new terminal RUN
refusal must retain that release behavior. The proposed valid LIST/RUN scenario explicitly observes it.

## 8. Tests, prior art and section 8 dependencies — PARTLY CLOSED; TEST COMPLETENESS OPEN

Note **section 5, lines 210–241; section 6, lines 245–262; section 10, lines 324–325** adds meaningful owed
tests: real-path dev/release stack depth, two CPUs and mappings, signed-artifact mutations with the outer pin
recomputed, both inventory directions, existing-install refusal with unreadable records, every write/flush cut
and target boot, failed record/readback, repeated Finish, both sector sizes, valid verify-only RUN refusal,
and feature-off transcript/disk identity. These close the corresponding missing-test findings as obligations.
Section 3.3 also preserves the already-passed fresh boundary; main still refuses Installed in both start modes
(`kernel/src/drivers/block/install_logic.rs:177`).

**Open concrete cases:** the 30 ms holder + 30 ms waiter/shootdown sequence above is not covered by two correct
verdicts; add a bounded total masked interval with shootdown/tick discrimination. The unprobed guard-skip case
is not tested by refusing too-short entry bounds. Include IF restoration for IF-on and IF-off callers, and the
chosen NMI/#MC/#DF stack rule on every CPU. Define "one page too short" relative to the 176 KiB remaining
requirement: 192 KiB minus one page is still 188 KiB and is not itself a failing entry bound
(**2b.2** `verify.rs:61`). Finally, `install_signed_power_cut` currently demands the incorrect section 3.4
table "row for row" (line 234); the durable-W1-backup case would fail that oracle despite correct behavior.
Use the corrected cases above, including all record sync/flush failure boundaries. Main's abstract payload
tests (`tools/install-state-logic-tests/src/tests.rs:30`) are not proof of real ESP/store/barrier composition.

**Prior-art disclosure CLOSED:** the table exists, identifies the in-tree MPL-2.0 stack revision/date and its
limits, and explicitly marks AVB as not fetched, with no invented licence/date. Its inherited TUF reference is
identified. I did not fetch AVB or independently verify its upstream licence/date; that evidence remains
unavailable, as the table says. Correct the inference row's assertion that IF off avoids the no-probes limit
(item 2B); main's header directly contradicts that (`kernel/src/mm/inference_stack.rs:47`).

**Guard dependency inventory CLOSED, unchanged in substance:** compared all twelve rows in revision 1 and
revision 2's **section 8, lines 273–293**. Recognition for whole/typed type-2 volumes, feature declarations and
both feature-state tests, off measurement, private-store/landing gates, both witnesses' private inode/data/
pointer blocks, post-boot ordering, grow/copy recovery, future persistence gates and first-record installation
all remain blocked as before. Main still accepts exactly type 1 (`kernel/src/drivers/block/write_guard_logic.rs:52`,
`:161`) and uses that validator for typed partitions (`:466`, `:501`); no guard relaxation is authorized here.
Mount's all-child content/live-set checks are at `kernel/src/fs/neofs/mount.rs:488`, `:490`, `:511`, and
`kernel/src/fs/neofs/inode.rs:3401`. The note's kind-4 host decoder is on the **store** branch
(`tools/neofs-mkfs/src/format.rs:192`, `:204`), not main, whose decoder rejects it (`:187`). Decoder support
alone still does not prove either witness accounts for private objects and rejects aliases/corruption.
Shortening these rows supplies no new validation and does not authorize landing the guarded half early.

## Work performed and limits

Ran `git fetch origin`, read the standing dispatch and relays 950/933, the exact note range and complete
revision, and line-numbered source at the pinned revisions; manually traced concurrency, build dependencies
and power cuts. Semantic search health was unavailable; used direct reads and exact-symbol searches.
No build, host suite, QEMU, close-gate, benchmark, fault injection or external prior-art fetch was run.
Measurements and scenario results cited from earlier reports belong to their authors. Only this RETURN changed;
no implementation, reviewed branch, guard or disk image was modified.

Cleanup: no throwaway checkouts/worktrees, temporary files or build output were created; nothing required removal.
