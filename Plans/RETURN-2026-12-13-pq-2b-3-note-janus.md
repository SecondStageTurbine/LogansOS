<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 933 — rung 2b.3 installer admission design

**Reviewer:** janus. **Date:** 2026-12-13. **Result: FAIL; revise the design before dispatching its implementation.**

Read the standing dispatch and relay 933 after fetching. Reviewed the requested note,
`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, at **723c8358b**, not an inferred later revision.
The RETURN branch starts at `origin/main` **e4b06edccd05699792362294ae2fc86c04261ad1**.
Code citations below are at that main unless prefixed **2b.2**
(`claude/ot129-pq-2b-2`, **4e4cd98f39906c295a1ce3ec2bf2971459470cb4**), **store**
(`claude/ot129-pq-2b-1a-r2`, **9b3d598f7ca74dcb7894cf85a95ebba935bedc89**), or **guard design/model**
(**352aca03d**). Parent-plan citations are from the note's tree at 723c8358b. I also read the qualification
RETURN at **1ad67bdd4**; its measurements are the seat's evidence, not measurements made for this review.

The guard remains entirely outside this change. None of the remedies below authorises changing it.

## 1. Today's installer — FAIL on the interrupt qualification; the three named facts PASS

Note **§2**, lines 27–34:

- The caller runs the synchronous install on its own kernel stack. `SYS_INSTALL_RUN` directly calls
  `installer_ui::run` (`kernel/src/arch/x86_64/syscall.rs:10503`); that calls preflight and install directly
  (`kernel/src/installer_ui.rs:170`, `:183`). Entry loads the current thread's kernel RSP
  (`kernel/src/arch/x86_64/syscall.rs:883`). The ordinary stack is 32 KiB
  (`kernel/src/sched/thread.rs:58`); the 256 KiB real-brain test exception is explicit at `:64`.
- The bundle is the resident boot module, obtained by `boot_modules::find`
  (`kernel/src/installer.rs:59`, `:133`), rather than read from the boot disk during installation.
- Its whole-bundle BLAKE3 pin is compiled in and checked before parsing/part hashes
  (`kernel/src/installer.rs:61`, `:134`, `:144`, `:147`). Staging checks the same pin
  (`tools/xtask/src/install_bundle.rs:98`). The five parts and 32/96-byte layout agree with
  `kernel/src/install_bundle_logic.rs:61`, `:76`.

**Concrete correction:** the note also says today's syscall runs “with interrupts enabled.” A ring-3
`SYS_INSTALL_RUN` enters with IF cleared by SFMASK (`kernel/src/arch/x86_64/syscall.rs:725`), and entry,
dispatcher and install arm do not enable it before preflight (`:928`, `:1109`, `:1516`, `:10503`).
`enter_syscall` marks the thread but does not enable interrupts (`kernel/src/sched/scheduler.rs:1704`).
The process-context comments in `installer.rs:30` and `installer_ui.rs:17` state an expectation, not an
enforcing wrapper. Individual waits can open interrupt windows; that does not make the whole syscall IF-on.
The new borrowed-stack call must explicitly establish and restore IF, as the inference precedent does
(`kernel/src/mm/inference_stack.rs:263`, `:359`). Do not rely on the note's current factual premise.

## 2. Stack, lock, queue, worker properties / decision 1 — FAIL

Note **§3.1**, lines 46–68, **§5**, lines 179–191, and **§6**, line 197, identify the right mechanism and
some of its obligations, but do not settle them sufficiently to claim all worker properties survive.

**Size: useful measured evidence, incomplete headroom rule.** The qualification RETURN's release/dev figures
are 94,792/159,464 bytes (`Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md:56`, `:89` at 1ad67bdd4).
192 KiB leaves 37,144 bytes above that measured dev use. The 176 KiB entry threshold and 192 KiB provision
follow from **2b.2** `userland/signed-manifest-core/src/verify.rs:61`, `:71`, `:74` and
`userland/pq-core/src/mldsa87.rs:36`. These are credible starting figures, not a demonstrated bound on
the full new `admit_fresh`/record/store call path with interrupts. “192 KiB usable plus headroom” supplies
no numeric interrupt reserve, maximum nesting assumption or total mapped size. Measuring it before closure
is correctly owed, but §6's claim that excessive interrupt usage becomes `StackTooSmall` is wrong:
**a timer interrupt at the deepest verifier frame arrives after the entry check passed**. That check cannot
predict it. The inference precedent explicitly documents the timer-frame-copy fault and lack of stack probes
(`kernel/src/mm/inference_stack.rs:42`). Specify the reserve/bound and the overflow outcome; measure dev and
release on the complete kernel path. I do not claim that 192 KiB has been shown to overflow.

**Concrete lifetime failure:** implement the proposed stack and yielding lock alone; caller A owns it and
parks in W5's record I/O; caller B waits for it; A's process is force-killed. Block I/O really can token-park
(`kernel/src/drivers/block/virtio_blk.rs:914`). The token-table kill scan takes a parked thread unless
`kill_protected` applies (`kernel/src/sched/scheduler.rs:1390`, `:1651`); the ordinary in-syscall protection
is explicitly only for Ready threads (`:1655`). A new installer participant has neither the inference
lifecycle marker nor the accelerator admission marker. Its lock guard can be discarded without Drop, leaving
B waiting forever. Merely copying `run_checked` does not install the inference syscall's lifecycle wrapper.
The qualification already required choosing the kill rule (`Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md:158`
at 1ad67bdd4). The note lists the pitfall but does not choose a rule for holder, waiter and parked holder.

The underlying CAS/yield/release precedent serialises two callers safely in ordinary execution
(`kernel/src/mm/inference_stack.rs:311`, `:341`, `:346`, `:374`). It is not a FIFO queue, nor a bound on
buffers held by waiting callers. Preserve the parent's bounded-copy and one-in-flight requirement explicitly
(`docs/THINK-2026-12-06-ot129-2b-signed-admission.md`, §3, lines 74–77).

The lock scope also needs one unambiguous rule: §3.1 says decision and persistence are one locked section,
whereas §3.4 enters for admission in W0 and writes the record in W5. Say whether the outer lock spans that
interval, where the stack switches back, and which helper may acquire it. A non-recursive stack runner entered
again while that same outer lock is held will wait on itself. Prohibit recursive entry and require that every
I/O completion/writeback/cancellation dependency runs without this lock. Today's virtio completion has just
such a documented exclusion for its own gate (`kernel/src/drivers/block/virtio_blk.rs:639`); I found no
existing completion dependency on the proposed, nonexistent verification lock. That absence is not a proof
of the future lock order, and is not reported here as an observed current deadlock.

**Decision 1:** changing the word “worker” can preserve enforcement, exclusive stack use, one record
transaction at a time and kernel-owned bounded inputs. It loses the worker's independent lifetime unless
the caller receives an explicit lifecycle/cancellation rule. Approve equivalence only with that rule,
the lock scope/dependency invariant and the stack bound above. The global stack size need not change.

## 3. Sixth part, complete artifact coverage, unchanged 2a — FAIL

Note **§3.2**, lines 72–95, correctly uses the five existing kinds. **2b.2**
`userland/signed-manifest-core/src/release.rs:49`, `:58`, `:239`, `:247` supports the proposed names,
lengths, digests and sorted unique entries without any 2a format extension. The deployment's kernel and four
modules are correctly identified (`kernel/src/installer.rs:64`, `:166`); models/vocabs must be included too
(`:219`, `:240`, `:733`). Nevertheless, the proposed construction has two independent cycles:

1. **Manifest/table cycle.** A six-part table is 32 + 6 × 96 = 608 bytes. Its sixth row contains the stored
   manifest's BLAKE3 at bytes 576–607. The encoder fills that hash from the complete stored part
   (`kernel/src/install_bundle_logic.rs:424`, `:436`, `:442`). Sign manifest M over SHA-512(table T), then
   insert M: T changes because its sixth-row hash changes; M's table artifact no longer matches. Signing a
   replacement M changes T again. Lengths can be precomputed; this digest cycle cannot. The raw-table promise
   needs a defined acyclic construction and byte oracle, such as a separately specified canonical table
   representation with the self-reference treated explicitly. Do not quietly change what “stored bytes” means.
2. **Kernel/bundle-pin cycle.** The bundle is built before the installer kernel and its hash is compiled into
   that kernel (`tools/xtask/src/install_bundle.rs:6`, `:20`; `kernel/src/installer.rs:61`). Now the manifest
   inside that bundle names the exact running kernel, which is what is installed (`kernel/src/installer.rs:167`).
   Build K with pin P, sign SHA-512(K) into M, assemble B containing M: B's pin is generally not P. Rebuilding K
   with B's actual pin changes SHA-512(K), invalidating M. Specify how installer image and signed deployment
   inputs are separated or otherwise constructed without this cycle while retaining the required pin.

There is also a coverage mismatch inside the prose. §3.2's table lists model/vocab artifacts, but §3.4's W0
algorithm explicitly checks bundle parts and deployment files only. A changed model with its legacy BLAKE3
pin also rebuilt can reach `w5_files` without a stated SHA-512 manifest check. State “all `pinned_sources`”
as well as deployment, validate `install.table` explicitly, and check both directions of the complete inventory.
`check_artifact` only checks the artifact requested; it does not enforce completeness automatically
(**2b.2** `userland/signed-manifest-core/src/verify.rs:388`, `:398`).

## 4. Fresh admission and existing installations — PASS within the existing target boundary

Note **§3.3**, lines 99–112, specifies the anchor self-check, AND of both release signatures, authorised
release key, equal root epoch, device labels, confirmed-time expiry, exact kernel-root equality and
`min_installed_sequence == 0`. These fit **2b.2** `userland/signed-manifest-core/src/verify.rs:92`, `:202`,
`:208`, `:214`, `:244`, `:247`. Equality is deliberately stronger than its existing upper-bound-only root
check (`:221`). Constructing the first record through `Record::first` preserves generation 1, slot A good,
empty other slot, anchor base, manifest hash and floors (**2b.2** `userland/signed-manifest-core/src/trust.rs:293`).

This pure function cannot determine whether a disk is fresh. The installer supplies that boundary:
`kernel/src/installer.rs:471`, `:476` calls `kernel/src/drivers/block/install_logic.rs:177`, which accepts
only Blank/Fresh or Incomplete/Finish. Installed/Fresh and Installed/Finish are both refused, irrespective
of whether a trust record is readable. §5's “every existing install refusal stays” preserves this.
Do not add a “record absent, therefore fresh” fallback or expose this as a record-reset syscall.

Concrete checked case: a completed sequence-100 install, including one whose two records are unreadable,
cannot be replaced by sequence 1 through either current start mode. An owner who externally erases/recreates
the disk can install older signed media; the inherited parent explicitly accepts disk-holder rollback and
physical recovery replacing history (parent §§1, 4.6, lines 24–26 and 396–399). This is the owner's destructive
reinstall, not protection supplied by `min_installed_sequence == 0`. Carry that limit into the implementation
dispatch; the proposed function introduces no authority to erase an existing installation.

## 5. Verify-before-write, record-before-completion, power loss — FAIL

Note **§3.4**, lines 118–132. W0 is the right place for all content checks, once item 3's gaps are fixed.
W5 record writes/readback before W6 preserve the state machine's **classified Installed implies durable record**
ordering: W3–W5 each write/flush/verify/flush, then W6 writes the complete tables
(`kernel/src/drivers/block/install_logic.rs:342`, `:348`). **Store** `kernel/src/fs/neofs/inode.rs:1278`
commits and fsyncs a private replacement. A failed record write must prevent W6.

**The final step is not the step that first makes the disk bootable.** W2 already publishes the ESP partition;
W3 writes its loader, `limine.conf` and usable slot-A files (`kernel/src/installer.rs:599`, `:629`, `:661`).
The template configuration directly names `slot/A/kernel` and its modules
(`tools/xtask/src/esp_template.rs:48`, `:59`, `:63`). INCOMPLETE is checked on the NeoFS partition by our
classifier/guard (`kernel/src/drivers/block/install_logic.rs:206`;
`kernel/src/drivers/block/write_guard_logic.rs:483`); it is not a loader gate on the ESP.

**Concrete power-loss case:** cut after W3's successful flush/readback and boot the target's ESP. The installed
kernel and modules can already load, with no first record. After W4 the same window additionally has a grown
seed; during W5 it has progressively more deployment data before the first record is durable. The parent
requires making the target bootable only after the first record is synced, or an incomplete marker that the
kernel refuses to boot past (parent §4.5, lines 359–365). The missing-record behavior in **2b.2**
`userland/signed-manifest-core/src/admit.rs:358` returns the anchor with admission off; it is not that refusal.

Thus **W3 through the first durable W5 record** is the bootable-system-without-record window. No W6-completed
installation lacks its record under the proposed successful ordering. Those are different properties.
Move the actual boot-enabling operation last, or specify and gate an enforced boot refusal for INCOMPLETE.
That can be designed without changing the block write guard.

Cuts in W1/W2 can also leave a foreign/unrecognisable table, not an installed system; the parser may refuse
rather than offer Finish (`kernel/src/drivers/block/install_logic.rs:154`). W3–W5 leave an incomplete target;
a cut between record copies leaves one usable copy. W6 may select an incomplete primary or a complete backup,
but both follow durable W5. Consequently “every failure classifies incomplete and Finish works” (§2) is too
broad; safe refusal and partial tables must be included in the power-cut outcomes.

## 6. Twelve guard dependencies — PASS as a dependency inventory, not as executed validation

Note **§8**, lines 221–235, keeps the guard work parked and identifies the relevant consequences:

| Items | Checked against code / design | Verdict |
|---|---|---|
| 1–2: type-2 recognition, including typed partitions | `kernel/src/drivers/block/write_guard_logic.rs:52`, `:161`, `:501`; guard design §4.7 at `docs/THINK-2026-12-13-write-guard-table-wins.md:172` | PASS. Today's exact type-1 check rejects a sealed type-2 superblock through either route. A completed ordinary type-2 installed partition cannot arm and cannot write its own volume. Installer claims are a separate path. |
| 3–5: shared-file feature declarations, host matrix, feature-off measurement | Guard file is shared with host tools (`kernel/src/drivers/block/write_guard_logic.rs:2`); proposed feature ceiling is guard design `:174` | PASS as work owed when that validator is approved. No such change is authorised here; no new test/measurement result is claimed. |
| 6–7: private-store positive gate and landing | **Store** `kernel/src/fs/neofs/inode.rs:1185` requires type 2; today's guard rejects it | PASS dependency. The reported scenario failure/pass is the seat's report, not a rerun here. |
| 8: private inode/data/pointer blocks in both witness producers | **Store** `kernel/src/fs/neofs/mount.rs:543`, `:545`, `:566`, `:590`; `inode.rs:3696`, `:3737`, `:3750`; host `tools/neofs-mkfs/src/format.rs:192`, `:204` | PASS requirement. Mount already follows all directory children and marks non-directory file blocks without filtering private names. Host decoding recognises kind 4, but that alone is not a verified witness/live set. The guard model still substitutes mkfs allocation ranges (`tools/block-guard-logic-tests/src/r2_model.rs:263`, `:294`, guard model). Validate actual record objects through both full walks, including indirect blocks and alias/corruption refusal. |
| 9: post-boot record writes follow read-only verification/arming | Guard design `docs/THINK-2026-12-13-write-guard-table-wins.md:180`; installer writes through ClaimDevice (`kernel/src/installer.rs:376`) | PASS sequencing distinction. A normal post-boot write cannot borrow the installer's claim exemption. |
| 10: copies/grow and interrupted grow | `kernel/src/installer.rs:802`, `:818`; `kernel/src/fs/neofs/inode.rs:1836`, `:3605`; guard design `:120` | PASS dependency. A completed grow writes the copies; a cut must be recovered under the install claim. This does not establish the missing W3 boot barrier from item 5. |
| 11–12: future type-2 persistence gates; signed installer completion | Typed-partition rule `kernel/src/drivers/block/write_guard_logic.rs:466`; **store** private-write type gate `inode.rs:1185` | PASS. Type-1 images need not move; shipping a completed type-2 installation must wait for its supported normal write path. |

No additional guard relaxation is needed to repair the design failures in items 1–5 or to build a genuinely
non-writing first half. Witness correctness is required; hiding `.neotrust.*` from userland must never hide
its blocks from either verifier.

## 7. Split / decision 2 — FAIL as specified; useful after an explicit no-write terminal result

Note **§7**, lines 204–213, and **§9 decision 2**. The pure function, acyclic mapping oracle, stack scenario,
builder checks and W0 rejection paths can all be useful and tested without changing the guard.

**Concrete missing case:** a valid signed bundle passes the first half's W0. Today successful preflight
returns Prepared (`kernel/src/installer.rs:518`) and `installer_ui::run` immediately calls install
(`kernel/src/installer_ui.rs:183`), which runs through W6. If only steps 1–4 are implemented, there is no
record-writing step to run: this can report a completed signed installation without its record. Rejection
tests alone do not expose that path.

Define the first half as a verification-only result which cannot produce runnable Prepared/write authority,
or require an explicit “record installation unavailable” refusal **for valid inputs too**, before W1.
Exercise it through LIST and RUN and verify zero target writes, no record, no completion and no retained
claim. It must not return an “admitted and persisted” verdict. With that boundary decision 2 is useful;
without it, the proposed split leaves exactly the half-admitted state the checklist forbids.

## 8. Tests, pitfalls, off mode, seven scenarios, prior art — FAIL on completeness

Note **§4**, lines 152–173, has the seven requested scenario names and meaningful host negatives, including
kernel-root equality and minimum sequence zero. **§3.6** correctly requires feature-off dependency/transcript/
disk identity and prohibits a runtime unsigned bypass. **§5** correctly chooses SMP-core/full-alone,
cross-family review, and names I/O, interrupt, recursion, kill and mapping pitfall classes. Those portions PASS
as obligations, not evidence that tests ran.

Missing discriminators are concrete consequences of the earlier failures:

- Add two contending callers, holder/waiter teardown (especially token-parked W5), reentrant entry refusal,
  waker independence, migration/preemption and cross-CPU stack/guard visibility. Killing A at the park in
  `kernel/src/drivers/block/virtio_blk.rs:914` while B waits must terminate safely without an orphaned lock.
- Measure dev/release full-path stack use under interrupts and test too-short bounds independently; the entry
  check in **2b.2** `verify.rs:61` cannot test subsequent interrupt headroom.
- Supply a constructible byte oracle, then mutate table metadata, each bundle part, a deployment file, a
  pinned model/vocab, and either direction of inventory coverage. Recompute the outer pin when needed so the
  intended signed-artifact check, rather than `kernel/src/installer.rs:144`, is what rejects the mutation.
- Test Installed targets with intact and missing records through both start modes. Preserve
  `kernel/src/drivers/block/install_logic.rs:177`; test physical erase/reinstall separately as an owner act.
- Cut at every write/flush boundary through W1–W6 and attempt boot after W3/W4 and during W5. The single
  `install_signed_power_cut` cut after one record copy misses the earlier bootability window. Exercise both
  sector sizes, failure/readback/flush refusals, repeated Finish, copies rules, private-object witness accounting
  and feature-off behavior. Existing pure power-cut tests use abstract payloads; they do not prove the newly
  composed ESP/store/boot behavior (`kernel/src/drivers/block/install_logic.rs:229`).
- Add the valid-input first-half-only no-write case from item 7; otherwise all five rejection scenarios can
  pass while valid input installs without a record.

**Prior art is not supplied with the requested licences and dates.** §5, lines 187–188, only points to earlier
designs and says the stack form copies inference. The inherited parent §8
(`docs/THINK-2026-12-06-ot129-2b-signed-admission.md:537`) explicitly claims no per-rung survey and says AVB
was not read there; its later discussion credits a reviewer. The 2a table (§2,
`docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:25`) has licences/version dates for dependencies but no
dated source revision/licence for the AVB state design or the borrowed-stack lifetime design. A precise
reference to a completed applicable survey would suffice; these references do not supply it. Concrete missing
row: the AVB rollback-state source §5 says it uses, with revision/commit date, licence and relevant rule.
The in-tree precedent is MPL-2.0 (`kernel/src/mm/inference_stack.rs:1`) and its lifetime/interrupt limitations
are documented at `:16`, `:28`, `:42`; record the source revision and applicability too. No external licence
or upstream implementation claim was independently verified for this review.

## Work performed and remaining limits

Ran `git fetch origin`, read the exact dispatch/queue line and pinned Git objects, and performed direct
line-numbered source review and manual construction/interleaving/power-loss traces. Semantic search health
was unavailable; used direct reads and exact-symbol searches.

No build, host suite, QEMU, close-gate, benchmark or fault injection was run. No reviewed branch, implementation,
guard file or disk image was changed. The seat's qualification and guard/store scenario results remain
attributed evidence; this RETURN reports a design review, not a successful implementation gate.

Cleanup: no throwaway checkouts/worktrees, build output or other temporary artifacts were created; nothing required removal.
