<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 972 — secret-pages design revision 3

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: FAIL / revise before build.**

Reviewed Seat R's `docs/DESIGN-2026-12-13-secret-pages.md` on
`claude/ot131-secret-pages`, exactly **aa18e219f..3ec4eb0da**, including the
complete final note. The fetched review tip was **3ec4eb0dad89bae00a2fefe7b924adb9824574d2**.
This RETURN starts from fetched main **9b2528ac6b8f0df720f3928f41b766945257bc05**;
all main file references below use that revision. CLOSED means an adequate
design contract or verified main fact, not an implemented or measured result.

Both original frame-ownership windows are CLOSED by the proposed token
contract. Global retirement capacity, charge transfer, IF precondition, and
the honest deferred-erasure promise are CLOSED. The shutdown fallback is
OPEN: it does not obtain ownership from an active worker and incorrectly
assumes K1 reaped everyone. The retirement-test rendezvous is still OPEN as
written because its target and increment sites disagree. Those two items stop
a build dispatch. Search completeness also needs the small correction below.
No judgment is made about needing, adding, or allocating a new ledger row.

## Search and copy scope — CLOSED in substance; literal search claim OPEN

**Note §3.0 (lines 71–97).** Re-ran its two commands on the pinned main:

```sh
git grep -n -E "\.set_addr\(|\.set_flags\(|\.set_unused\(|\.map_to\(|map_to_with_table_flags|update_flags\(|\.zero\(\)" -- kernel/src
git grep -n -E "as_mut_ptr::<PageTable>|new_pml4\[|pml4\[[^]]*\] *=" -- kernel/src
```

They find every listed **writer function**, but do not print every actual
page-table store. `set_addr` sometimes constructs a local entry; publication
is a later assignment. The missed writes are:

| Main store missed by both searches | Operation |
|---|---|
| `kernel/src/mm/pmap.rs:687` | `current[idx] = entry`, intermediate table publication |
| `kernel/src/mm/pmap.rs:700` | `current[leaf_idx] = entry`, user data-leaf publication |
| `kernel/src/mm/pmap.rs:1063` | `*leaf = entry`, same-frame protection rewrite |
| `kernel/src/mm/mod.rs:558` | `*entry = new_entry`, kernel MMIO intermediate table publication |

Concrete witnesses are a successful fresh user map, protection change, or
MMIO map requiring a new intermediate table: execution reaches these stores,
but neither regex matches the store text. I found them with direct function
reads and re-ran this supplementary search:

```sh
git grep -n -E 'current\[.*\] *=|\*leaf *=|\*entry *=' -- kernel/src/mm
```

No additional production user-data installer was found. The four calls to
`map_user_locked` remain `kernel/src/mm/pmap.rs:561`, `:851`, `:914`, `:1261`.
The constructor zeroes the new root at `:432` and copies only indices 256–511
at `:436`; it does not clone user leaves. `collect_pdpt`, `collect_pd`, and
`collect_pt` at `:1665`, `:1684`, `:1702` read ownership for destruction, not
installation. No user-page-table clone or process-fork helper was found.

Kernel HHDM repair (`kernel/src/mm/mod.rs:311`), MMIO (`:558`, `:573`, `:575`),
global reflagging (`kernel/src/mm/paging.rs:107`, `:130`, `:151`), boot heap
(`kernel/src/mm/heap.rs:200`), and inference stack
(`kernel/src/mm/inference_stack.rs:102`) are outside the user-leaf installer.
That is consistent with §7's HHDM exception, not an unhandled user clone.
The tensor `.zero()` hit is unrelated. Correct §3.0 to say the searches locate
writer functions whose bodies must then be read, or include the assignment
search. This documentation correction does not reopen the alias design.

## 4. Frame ownership — CLOSED as a design contract

**Note §3.1, §3.4 (lines 106–113, 277).** The important change is that a raw PFN
no longer authorizes installation. An owned installer consumes a move-only
`UserFrameToken`; only fresh user allocation or removal of an owned ordinary
leaf can produce one. A borrowed install requires `BorrowedFrames` produced
by the actual buffer owner, retaining that owner's lifetime. No safe raw-PFN
constructor, `Clone`, or `Copy` may duplicate owned authority. Main currently
takes raw frames (`kernel/src/mm/pmap.rs:542`, `:645`, `:1201`), so this is
required implementation work, not something main already enforces.

**Creation window CLOSED.** The allocating operation owns the sole token
while it prepares tables. A second Pmap cannot obtain a legitimate token to
read-clear, pause, and install that same frame after secret publication.
All fallible preparation precedes setting the bit; the set and leaf write
then occur under the destination's `inner`. Main's fallible intermediate
allocation is at `kernel/src/mm/pmap.rs:673`, actual publication at `:700`.
Thus an intermediate-table failure cannot leave a marked frame to ordinary
`UnmappedFrame::drop` (`:1503`). Published prefixes still retire through the
queue; unused reservations return, as §3.1 specifies.

**Retirement window CLOSED.** The leaf owns the token, then the removed-frame
record across shootdown, then the queue/worker, then `free_secret` consumes it.
No other installer owns it during zero or free. Clearing the bit and publishing
to the free list occur in the same allocator section
(`kernel/src/mm/mod.rs:461`, `:484`, `:495`; current free at
`kernel/src/mm/frame.rs:509`). A fresh allocation can acquire the frame only
after that section. A lockless bitmap reader could still see clear before
allocator unlock; it lacks a token and cannot install. Ownership, not atomic
memory ordering alone, closes that case. The bitmap is a second guard.

All named callers can supply appropriate authority after conversion:

| Caller on main | Evidence and necessary conversion |
|---|---|
| ELF segments and stack | `kernel/src/loader/elf.rs:211`, `:245`, `:293`, `:303` already have fresh `UnmappedFrame` guards with `mem-quota`; without it, fresh allocation is at `:206`, `:289`. Make the token allocator available in both builds and move the token into install instead of passing `frame()` and later calling `mapped()`. |
| Anonymous region helpers | `kernel/src/mm/pmap.rs:840`, `:851`, `:904`, `:914`: freshly allocated pages can transfer tokens through the same private installer. |
| Atrium buffer | `kernel/src/arch/x86_64/syscall.rs:9708`, `:9709` has the real `Arc<SharedPixelBuffer>`. The object owns buddy frames (`kernel/src/atrium/buffer.rs:177`, `:196`) or an arena/GPU backing object (`:164`, `:197`, `:223`, `:235`). It can mint a borrowed authority bound to this backing and pin. |
| ABI test helper | `kernel/src/arch/x86_64/syscall.rs:3320`, `:3325` receives a raw fresh frame from `kernel/src/test_harness.rs:47690` or `:48207`; move creation into the helper after making its Pmap, or propagate allocator-created tokens through the fixture. |
| Admission test helper | `kernel/src/arch/x86_64/syscall.rs:4166`, `:4171` receives fresh allocations from `kernel/src/test_harness.rs:22235`, `:23485`, `:23612`; the same conversion works. |

The last two are feature-gated test helpers, not production callers. They
cannot simply wrap their present raw arguments in a safe constructor. Retained
PFNs for test HHDM access are observations, not additional install authority.
Other `test_harness.rs` direct installs must compile through the new API too.

Borrowed authority must bind frames and pin together; retaining today's
independent arbitrary `Arc<dyn Any>` argument would not prove ownership.
Preserve pin-before-first-leaf on partial failure
(`kernel/src/mm/pmap.rs:1244`, `:1252`) and removal/shootdown-before-unpin
(`:1281`, `:1311`). Buffer destruction already waits for the last pin
(`kernel/src/atrium/buffer.rs:770`). These are concrete conversion obligations;
no production caller needs an arbitrary incoming PFN escape hatch.

## 5. Deferred retirement — capacity, accounting and promise CLOSED

**Note §3.2, §3.2b (lines 148–208).** A static 1024-entry ring plus a reserved
slot for every admitted secret page bounds the aggregate across dead Pmaps.
The reservation must remain outstanding through preparation, mapping,
post-removal/shootdown transit, queued residence, and worker ownership until
free. Then an entry being pushed owns a reservation that is not in the ring:
at most 1023 other entries can occupy it. Popping does not return admission
capacity early. Unpublished rollback returns its unused reservations.
This closes the previous full-queue schedule without allocating or waiting
for the worker during unmap/exit. The cap is 4 MiB of retained data frames;
page tables and metadata still have their ordinary accounting.

The explicit ledger-to-entry charge transfer closes early uncharging at
Pmap destruction. Main's `release_all` at `kernel/src/mm/pmap.rs:1589` and
automatic ledger drop at `kernel/src/mm/mem_account_logic.rs:338` must see
only the remaining balance. `ChargeLedger::release` at `:312` is not a
transfer: it uncharges the account at `:324`. Implement a transfer that
subtracts ledger ownership without changing account usage, retaining an account
reference in the retirement entry. Free precedes releasing charge/count/slot.

The IF=1 entry assertion, pop/unlock, interruptible zero, and one allocator
free section meet the requested interrupt-state contract. Main unmap still
clears, unlocks, and shoots down at `kernel/src/mm/pmap.rs:966`, `:972`, `:979`;
drop shoots down before its free loop at `:1573`, `:1577`. New zeroing belongs
in neither loop. Lock release alone does not establish IF=1
(`kernel/src/mm/tlb_shootdown.rs:275`).

The new promise is honest and sufficient for the stated network-key
requirement: **revoke access on unmap/exit; retain ownership and charge until
deferred zero; never reuse before zero; no erasure deadline and no panic or
power-loss wipe.** The dependency in the note's opening requires zero before
reallocation. This does not promise prompt destruction of a key in RAM.
The application's in-place wipe between uses and treatment of copied keys
remain necessary for its separate lifecycle requirements.

After completed removal/shootdown, neither the old user VA nor normal
VA-based copies can reach the retained bytes. IPC HHDM copies and
`write_user_bytes` finish under `inner` before removal
(`kernel/src/mm/pmap.rs:1371`, `:1117`, `:1144`). Teardown still relies on
thread-held Pmap references and off-CPU release
(`kernel/src/sched/thread.rs:99`, `:258`, `:263`), plus the live-root check
(`kernel/src/mm/pmap.rs:1536`). Arbitrary kernel HHDM reads, physical capture,
debuggers, snapshots, and uncontrolled DMA remain the stated exclusions.
Requested copies can persist in their own destinations. A worker that never
runs leaves the secret retained indefinitely, exactly as the revised promise
now admits. None of these closures relies on the shutdown fallback below.

## Shutdown drain — OPEN, blocks build

**Note §3.2b lines 209–220; §4 lines 361–362.** Placing the step before K4
is correct: main stops other CPUs at `kernel/src/acpi/shutdown.rs:183`, `:184`,
and closes shootdowns at `:278`. However, setting `DRAINING`, waking the
worker, waiting for an empty ring, and scanning bits is not yet a handshake
that transfers or pins frame ownership.

Concrete worker/scan schedule: the worker pops F, leaving the ring empty,
and pauses before zero/free. Shutdown observes empty, reads F's set bit, and
pauses before its HHDM zero. The worker resumes, zeroes F and consumes its
token in `free_secret`; the allocator can hand F to another owner. Shutdown
then resumes its raw-PFN zero of F. A bitmap observation did not retain F,
so the scan can overwrite a new allocation (or allocator metadata). The
atomic clear/free section does not serialize the scan's earlier observation
with its later memory write. Main exposes exactly those allocation/free
boundaries at `kernel/src/mm/pmap.rs:502`, `kernel/src/mm/frame.rs:509`.
Even without reuse, simultaneous worker and scanner writes have no exclusive
ownership proof. Holding the worker only before its first pop misses this.

Concrete K1-survivor schedule: a non-caller process still owns a secret leaf
when K1's timer expires. Main explicitly returns surviving process count
(`kernel/src/acpi/shutdown.rs:364`, `:370`) and proceeds (`:207`, `:209`).
The proposed scan excludes only mappings in the kept caller, so it may zero
this survivor's still-mapped frame while a thread or protected kernel copy
continues to use it. That contradicts §3.2a's own writer-exclusion proof.
K1 is not proof that all non-caller secret frames have been queued. A still
running caller can also initiate new allocation/retirement; `DRAINING` needs
defined admission/producer semantics, not just a name.

Before build, specify an acknowledged worker state covering **queued and
in-flight** ownership, an admission boundary, and an exclusive transfer or
pin for any fallback work. A bitmap scan may discover candidates but must
not authorize a write by itself. Do not zero while holding `FRAME_ALLOC` or
the queue's IF=0 leaf lock. Handle K1 survivors and a worker that does not
acknowledge by reporting an incomplete drain and retaining their ownership,
or provide a separate bounded, proved revocation/handoff protocol. Never
assume a timed-out holder has surrendered its token. Define a real wait
deadline/poll bound: 1024 pages bounds work volume, not scheduling time.
Main can abandon the clean thread on its outer deadline (`shutdown.rs:151`,
`:156`, `:176`), so the shutdown claim must cover that outcome too.

The held-worker acceptance leg must include a pause after pop and before
free, not only an idle worker. Add K1-survivor and drain-timeout outcomes.
`remaining=0` must mean positively verified completion for the declared
scope, not merely an empty ring. Since the fallback says zero without free,
its bits remain set; also define how the log distinguishes zeroed-retained
frames, live/exempt frames and unzeroed frames. The kept caller's exception
precludes an unqualified promise to drain every secret frame on shutdown.

## Test rendezvous and new legs — partly CLOSED; target accounting OPEN

**Note §4 lines 307–329; main `kernel/src/mm/pmap.rs:985`, `:1579`.** Waiting
for generation-specific retirement, treating timeout and `ENOENT` as failure,
and waiting for Pmap destruction first on exit runs are the right corrections.
They remove relay 961's early-probe race in principle. As written, however:

- Run (a) reports **two PFNs**, unmaps only the secret page, and keeps the
  child alive until after the probe. The worker quarantines one frame and
  increments to 1. The parent waits for 2; the ordinary page remains mapped
  until after a probe the parent never reaches. Every correct run times out.
- Runs (b)–(d) retire both pages, but only `secret-zero` is stated to increment
  the counter. The ordinary control bypasses it at main's two direct free
  paths. Both frames can be in quarantine while the worker counter is still
  1, again below the target of 2.

Define the expected PFN set per phase: only the secret PFN for (a), both
recorded PFNs for (b)–(d). Publish completion once per expected PFN through a
common quarantine insertion helper used by both secret and ordinary paths,
with publication ordering before the parent observes completion. Ignore
unrecorded page-table/stack frames in this counter. Preserve positive presence,
generation checks and timeout failure. That closes the rendezvous precisely.

**Forged-token legs — CLOSED for the second guard, with a naming correction.**
§4 lines 341–353 covers live-secret installs in both Pmaps and borrowed form,
post-bit-set/pre-leaf publication, queued residence, and post-zero/pre-free.
The latter two windows keep the bit set. The leg named "check-before-set"
actually starts **after** the set; it tests unpublished-but-marked refusal,
not a raw mapper paused after reading clear. Ownership rules out the original
legal-client schedule. Compile-fail/API checks must establish non-duplication,
private construction, token-consuming install, and no ordinary/borrowed raw
constructor; an unsafe forgery after free cannot be required to fail a bitmap
check. Main's raw signatures at `pmap.rs:545`, `:649`, `:1203` are the seams
these checks must replace. Do not claim the forged leg alone proves ownership.

**Stalled worker/cap — admission leg CLOSED; quarantine release phase needs
correction.** §4 lines 354–360 specifies the useful 1024-page fill, successful
exits, next-allocation `ENOMEM`, and retained account balance. But it also
expects every frame to remain in quarantine while the account and all slots
have already returned. §4 says quarantine owns frames until probe release;
§3.2 releases charges/slots only after free. Concrete schedule: resume the
worker, quarantine all 1024 frames, withhold probe release. Under that
contract no frame has been freed, so expecting baseline charges/free slots
already is inconsistent. Add explicit probe/verification, quarantine release
and actual free, then assert baseline account/count/slots. This is part of
the test-accounting blocker, not an argument against reserved ring capacity.

**ACK latency — CLOSED as a proposed test, unmeasured.** §4 lines 370–380
now synchronizes the real shootdown send to the measured queue/inline-zero
phase, includes unmap and reaper teardown, times lock acquisition/contention,
records IF, compares ordinary memory, and requires the inline-zero control
to show added delay. It addresses the early-ACK loophole. At implementation,
record that the IPI is pending/sent before the measured phase ends; a
one-way "started" notification alone must not permit a late send to pass.
Use equivalent phase boundaries for the ordinary control. Main's ACK wait
is `kernel/src/mm/tlb_shootdown.rs:264`; the timing motivation remains
`docs/concurrency-pitfalls.md:3057`, `:3493`. No timing pass is claimed.

## Prior art, retained guards, and readiness

**Note §2 and §6 — present; prior-art facts rechecked.** Direct primary-source
and commit-metadata reads confirmed the three pins and their 2026-12-13 UTC
times: Linux `09a36f3815fa` at 02:30:45, OpenBSD `0e4e76f4286b` at 04:29:04,
FreeBSD `fc71b89d21ee` at 06:00:22. The GPL-2.0
[Linux source](https://github.com/torvalds/linux/blob/09a36f3815fa2b8b490d085bd52abe1817fe9b25/mm/secretmem.c)
supports direct-map removal/restoration, zero on free, dump exclusion,
migration refusal, shared mapping restriction, and default enablement.
The advice header and `init_on_free` reference check out.
[OpenBSD](https://github.com/openbsd/src/blob/0e4e76f4286b2de326e4dc72a32013bfe8d76064/sys/sys/mman.h)
and its `uvm_mmap.c` support the BSD conceal/dump-exclusion claim;
[FreeBSD](https://github.com/freebsd/freebsd-src/blob/fc71b89d21ee2ef577faf1854315ed46e490c81a/sys/sys/mman.h)
has the named nocore flags and BSD-3-Clause header. Those mechanisms are not
offered as evidence of scrubbing. GPL was read for principle only; no source
was copied. libsodium remains explicitly an unverified lead.

The pitfall table retains the IF/ACK, idle-worker, charge-lifetime,
kill/reap and copy/unmap guards. The three writer/lifetime guards of §3.2a,
protect preflight/marker preservation (`kernel/src/mm/pmap.rs:1013`, `:1063`),
secret replacement/single-removal refusal (`:561`, `:715`), and no huge secret
leaves (`:1673`, `:1691`) remain adequate specified requirements. The shutdown
scan must obey those same guards. Feature-off equivalence and all runtime
latency targets remain future acceptance checks.

**Not ready for a build dispatch as written.** First revise the shutdown
ownership/completion protocol and its timeout/survivor scope; then correct
the retirement expected sets, ordinary completion publisher, and quarantine
release phase. Fold in the exact-write search correction. The accepted token,
capacity and deferred-erasure contracts can be retained. No new ledger-row
decision is an acceptance condition in this RETURN.

## Work performed and limits

Ran fetch, the standing-dispatch and queue reads, read both prior RETURNs,
checked out the named RETURN branch from fetched main, read the exact design
range and final note, re-ran both stated searches and the supplementary
assignment/caller searches, and directly inspected mapping, allocator,
loader, buffer, accounting, shootdown, copy, thread-lifetime and shutdown
code. The cited MM, loader, syscall, buffer and shutdown paths have no diff
from relay 961's main pin. Semantic search was unavailable; used direct reads.
Web-tool retrieval failed; direct HTTPS primary-source and metadata retrieval
succeeded. No build, QEMU, runtime scenario, host test, timing measurement,
feature-off binary comparison, close gate or disk reclaim was run. No
seat-reported runtime result is adopted as my own.

Only this RETURN is changed; existing untracked material was left alone and
the reviewed branch was not modified.

Cleanup: no throwaway checkout/worktree, build output or temporary artifact was created; nothing removed.
