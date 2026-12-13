<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 827 — OT-129 2b.1a THINK, Janus

**Design verdict: FAIL / do not freeze yet.** The kind-4 approach can enforce kernel ownership, and the
one-way compatibility cost is stated honestly. Resolve the visibility contract, the claim of surviving a lost
copy, first-creation semantics, and the literal kill-switch acceptance bar before calling this design closed.
The missing real-write cut exercise is correctly identified as a pre-freeze requirement.

Reviewed `claude/ot129-pq-2b-1a` **at `60b10d178`**, not its later tip. This is a design read of
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md`; the earlier code is evidence of the proposed mechanism,
not a code-review approval. Unless explicitly marked **pre-change `361d08921`**, all file:line references below
are at `60b10d178`. RETURN starts from `origin/main` at `34f6a9a3a`; only this file changes.

## 1. Byte-level format — PASS

THINK §2.1 and §2.2 (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:72`,
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:86`) supply a hand-laid 64-byte directory entry and
256-byte inode independently of an encoder. The name is 11 bytes plus 37 zero bytes; `1c 40` is block 16412;
kind is 4 at entry offset 56 and inode offset 8. `53 28` is 10323 bytes, requiring three 4096-byte data blocks.
Rights at 152 are zero; the content hash covers logical bytes and the inode checksum covers bytes 0..224.
The maximum 171011-byte record needs 42 data blocks and one single-indirect block.

I independently constructed that example in memory from the note, filling the two hash placeholders for
10323 zero payload bytes, without either NeoFS encoder. The Python inspector at this commit decoded the
name, block address, kind, generation, size, block count, direct pointers, absent indirect pointers and entry
count, and verified inode and content hashes. I separately checked the rights bytes. Its pre-change version
also decoded and verified the same example, calling the kind `reserved(4)`. Both passed. The payload was an
opaque storage example, not a valid signed-admission record.

Reader evidence: `tools/neofs-inspect.py:282`, `tools/neofs-inspect.py:310`,
`tools/neofs-inspect.py:357`, `tools/neofs-inspect.py:372`. The seat's independent raw-disk checker also
checks inode fields and hashes (`tools/xtask/src/main.rs:23222`); its inspector/extraction and mkfs checks
are at `tools/xtask/src/main.rs:23126` and `tools/xtask/src/main.rs:23178`. I read those checks, but did not
rerun them against a kernel-written disk. This passes the design's byte-layout check, not the pending
power-loss integration check.

## 2. One-way change and older tools — PASS, with an explicit boundary

**Every older reader does not fail closed.** THINK §4 already says so
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:149`). The defensible guarantee is rejection by the
older NeoFS kernel parser, after every superblock copy durably references a tree containing kind 4.

| Reader/path | Checked result and enforcing reference |
|---|---|
| Kernel without the kind | Directory parsing propagates unknown-kind failure (`kernel/src/fs/neofs/format.rs:314`, `kernel/src/fs/neofs/format.rs:86`). Selection validates each candidate's root tree and rejects failed candidates (`kernel/src/fs/neofs/mount.rs:477`, `kernel/src/fs/neofs/mount.rs:521`), then returns `NoValidSuperblock` if none survive (`kernel/src/fs/neofs/mount.rs:514`). Boot continues without the mount (`kernel/src/fs/mod.rs:1649`). The pre-change parser has the same unknown-kind rejection. |
| Pre-change `neofs-mkfs verify` | Read-only open, then tree parsing; unknown kind is an error, propagated to failure exit. Pre-change `361d08921`: `tools/neofs-mkfs/src/format.rs:1161`, `tools/neofs-mkfs/src/format.rs:187`; CLI error exit `tools/neofs-mkfs/src/main.rs:13`. It is not a repair writer. |
| Pre-change inspector | **Accepts and reads the bytes**, including extraction; my hand-fixture run confirms this. Pre-change `361d08921`: `tools/neofs-inspect.py:280`, `tools/neofs-inspect.py:370`. Target is opened read-only (`tools/neofs-inspect.py:214` at that revision); extraction writes its separately supplied destination. Host inspection is outside the userland NeoFS access boundary. |
| Image recognition/copy paths | These do not universally reject. `tools/xtask/src/vm_image.rs:120` checks magic only. `tools/xtask/src/persist_image.rs:215` checks a sealed superblock and extent, not inode kinds. A raw copy preserves kind 4 and the record. The GPT-repair helper copies the image and adjusts GPT metadata, rather than interpreting NeoFS files (`tools/xtask/src/persist_image.rs:289`). |
| fsck / repair | No separate NeoFS fsck or in-place filesystem repair command found in the repository's magic/parser/tool-use searches. This is a bounded inventory, not a statement about external rescue scripts or all historical binaries. |

**Older code can destroy it if asked to write the disk.** Pre-change mkfs `create --output` does not first
verify or reject an existing kind-4 volume: `File::create` truncates the supplied image and writes a new one
(pre-change `361d08921`, `tools/neofs-mkfs/src/format.rs:886`). The installer seeds a new volume before
mounting it (`kernel/src/installer.rs:813`). Whole-disk installation and raw overwrite remain destructive
authorities; no inode kind fences them. Conversely, I found no automatic reformat-on-mount-failure path or
older mounted-file writer that can pass the unknown-kind parser and silently edit the completed volume.
File-level backup omits the private files; restoring files cannot restore trust state (THINK §5,
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:175`).

THINK §1 plainly states all three required consequences: an old stick reports what looks like an empty or
damaged disk, rescue requires sufficiently new media, and downgrade requires a fresh installation
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:40`). Its caveat about the measured parser-switch leg
is accurate: that is the seat's experiment, not my run of an old kernel
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:31`). Do not generalize this to every historical build.

The first-publish exception is real and disclosed (THINK §1,
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:54`): cut after publishing only one superblock; an
older kernel rejects that tree, selects a pre-record copy, and can write from it, losing the new trust state.
Fresh-install publication must therefore finish and sync **all copies before making the target bootable**;
do not promise that an external old rescue stick cannot access an interrupted installation. Later completed
commits retain kind 4 in all trees; there is no ordinary-file downgrade path.

## 3. All userland operations inside NeoFS — FAIL for the unqualified rule

The enforcement belongs in NeoFS, as proposed in THINK §3
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:123`). The syscall diff only maps the filesystem error
to `EPERM` (`kernel/src/arch/x86_64/syscall.rs:8451`); it adds no path-text gate or capability exception.

| Operation | Design/reference assessment |
|---|---|
| Lookup/open for read, write, create, directory scope; model load | Normalized mount-relative lookup refuses the pinned first component before lookup, and every traversed private entry by kind (`kernel/src/fs/neofs/mount.rs:129`, `kernel/src/fs/neofs/inode.rs:393`). No private VFS inode is returned. |
| Create regular file, bulk file, installer directory | Name refusal is inside each NeoFS create path (`kernel/src/fs/neofs/inode.rs:463`, `kernel/src/fs/neofs/inode.rs:560`, `kernel/src/fs/neofs/inode.rs:752`). Traversal refuses private kind (`kernel/src/fs/neofs/inode.rs:1277`). Regular create also checks the existing leaf's kind (`kernel/src/fs/neofs/inode.rs:475`). Bulk/directory creates reject an occupied leaf without granting access, but do not provide the blanket `EPERM` contract for a disguised leaf. |
| `mkdir_at`, `unlink_at`, `stat_at` | Root-name checks precede existence lookup (`kernel/src/fs/neofs/inode/dir_ops.rs:129`, `kernel/src/fs/neofs/inode/dir_ops.rs:176`, `kernel/src/fs/neofs/inode/dir_ops.rs:364`). Unlink/stat also refuse leaf kind (`kernel/src/fs/neofs/inode/dir_ops.rs:195`, `kernel/src/fs/neofs/inode/dir_ops.rs:377`). `mkdir_at` on a disguised object returns `Exists` (`kernel/src/fs/neofs/inode/dir_ops.rs:143`). |
| `rename_at`, both ends and moved entry | Both pinned names are refused; moving private kind is refused (`kernel/src/fs/neofs/inode/dir_ops.rs:251`, `kernel/src/fs/neofs/inode/dir_ops.rs:285`). Destination disguised kind returns `Exists`, not `EPERM` (`kernel/src/fs/neofs/inode/dir_ops.rs:291`). No replacement occurs. |
| Rename/remove a containing directory | A parent may move; the child keeps its kind and remains refused at the new path. Removing its parent returns nonempty (`kernel/src/fs/neofs/inode/dir_ops.rs:208`). Root cannot be moved through these child-name operations. Moving an ordinary nested namesake into a pinned root name is rejected by the destination-name check. |
| Hard links / symlinks | No NeoFS hard-link creation operation; repeated inode ownership is rejected by the live-tree walk (`kernel/src/fs/neofs/inode.rs:3607`). Symlink kind is unsupported (`kernel/src/fs/neofs/format.rs:91`). Thus no supported second-name path bypasses the rule. |
| Existing handles; read/write/truncate/replace/fsync; derived/granted handles | A root or parent handle acquired before creation still submits child operations through the checks above. A file handle to an absent object cannot exist. First creation refuses an ordinary squatter instead of converting its inode (`kernel/src/fs/neofs/inode.rs:1156`); handles do not survive the reboot that changes kernels. No supported transition turns an existing ordinary-file handle into a private-file handle. Writes also compare block and generation before publication (`kernel/src/fs/neofs/inode.rs:1347`). There is no newly obtainable private handle to derive or grant. |
| `readdir` | Kind-4 entries are skipped, with forward progress (`kernel/src/fs/neofs/inode.rs:2325`). **Pinned names occupied by ordinary objects are not skipped.** See failure below. |
| Mount/unmount and raw installation | VFS mount-table operations can shadow a name, but do not edit or expose its NeoFS inode; kernel trust access uses the mounted volume directly (`kernel/src/fs/neofs/mount.rs:255`). Installer/raw disk authority is the separate destructive boundary in item 2. |

**Concrete failure of the pinned-name/listing claim:** format with an older writer and create ordinary root
file `.neotrust.a`; boot a feature-on kernel and list the root. The filter checks only `entry.kind`, so it
returns `.neotrust.a` as a regular file (`kernel/src/fs/neofs/inode.rs:2334`). THINK §3 says every operation
on either name is refused, and the format promises no listing/use of either name
(`docs/specs/neofs-format.md:162`), whereas §6 explicitly permits such old-volume squatters
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:185`). Resolve this cross-section inconsistency: hide
pinned root names regardless of kind, or explicitly narrow and approve the contract. This sequence exposes
the squatter's name, not trust-record contents.

**Error-contract failure, already admitted in §5:** for a kind-4 `disguised`, `mkdir_at(root,"disguised")` or
rename of an ordinary file onto it yields `Exists`, while THINK §3 promises `EPERM` under any name
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:130`,
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:169`). Specify refusal-without-access separately from
uniform `EPERM`, or enforce the latter consistently. It is a fixture-reachable contract failure, not a
demonstrated way to alter either production copy.

**Visibility is not non-disclosure of occupancy.** With physical entries `[visible, private, visible]`, a
listing returns cursors 1 then 3. The cursor is exported to userland
(`kernel/src/arch/x86_64/syscall.rs:8308`); arbitrary starting offsets can expose the same gap. EOF still
terminates. For a test directory containing only a private child, `stat_at` reports one entry while listing
returns none (`kernel/src/fs/neofs/inode/dir_ops.rs:650`). No userland NeoFS free-space/statfs or disk-quota
interface was found in the inspected filesystem/syscall surface; debug free-map statistics are test-only
(`kernel/src/fs/neofs/inode.rs:1503`). Root capacity and allocation failure nevertheless reveal consumption:
the two hidden entries reduce usable root capacity to 62, and private blocks consume the shared allocator.
An ordinary file's mount-wide fsync can also drain these writes (`kernel/src/fs/neofs/inode.rs:1224`). None
reads the record. State this permitted metadata/timing visibility in §5; uniform name refusal alone does
not conceal existence. Future disk quotas must account for kernel-owned storage explicitly.

## 4. Before creation; pre-change volumes — PASS for reservation and preservation

THINK §6 (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:177`) correctly reserves both root names
with the feature on even when neither exists. `is_kernel_private` depends only on root/name, not disk state
(`kernel/src/fs/neofs/dir_ops_logic.rs:94`); the lookup and directory-operation checks cited above happen
before existence tests. Ordinary nested namesakes remain ordinary names.

A pre-change volume without kind 4 remains parseable; no rewrite/migration is needed just to mount it. A
pre-existing regular file or directory at a pinned name is preserved, hidden from path access, and rejected
by trust read/replace as the wrong kind (`kernel/src/fs/neofs/inode.rs:1127`,
`kernel/src/fs/neofs/inode.rs:1163`). That prevents forging the store. It does not make the store usable,
nor justify claiming the older volume behaves identically: its two names have changed meaning. Listing
the squatter remains the item-3 exception. Writing the first record onto an existing installation stays an
explicit future decision; it must not strand a relied-on older fallback kernel.

## 5. Read/replace, cuts and freeze — FAIL overall; pre-freeze cut requirement PASS

THINK §10 accurately labels the missing composition as **not done**
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:250`); §11.5 correctly requires it before freeze
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:274`). Generic file-replace cut tests and a record-byte
model are not evidence for their composition.

`trust_read` looks up only copy 0/1, requires private kind, and verifies file content; record parsing and
selection belong to its caller (`kernel/src/fs/neofs/inode.rs:1123`). An **existing** copy's replace allocates
new data/pointers/inode, publishes through the directory compare-and-swap, then drains with fsync
(`kernel/src/fs/neofs/inode.rs:1046`, `kernel/src/fs/neofs/inode.rs:1166`). Flush-before-superblock and
deferred reuse are existing rules (`kernel/src/fs/neofs/commit_logic.rs:7`,
`kernel/src/fs/neofs/commit_logic.rs:68`). Writable mount requires flush support
(`kernel/src/fs/neofs/mount.rs:62`). These are the right ingredients.

Two design qualifications must be resolved before freezing:

1. **First use has two namespace commits.** On absence, `trust_replace` commits an empty private file through
   `create_file` (`kernel/src/fs/neofs/inode.rs:1158`, `kernel/src/fs/neofs/inode.rs:519`) before committing
   its content. A cut after the empty-file commit can leave a valid kind-4 volume with an unreadable record;
   allocation failure during the following replace can also leave the empty entry. “One commit then fsync”
   applies only to replacement of an existing copy. Specify empty/absent/failed-first-create recovery and
   publication ordering; either create the initial content atomically or include both commits in the model.
2. **A lost file does not necessarily leave a selectable other copy.** THINK §10 says the second copy
   survives loss of one file (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:256`). Concrete
   counterexample: sync both copies so all superblocks name the current root; corrupt a data byte of A,
   leaving B intact; reboot. `validate_children` verifies every non-model root child's content
   (`kernel/src/fs/neofs/mount.rs:558`, `kernel/src/fs/neofs/mount.rs:582`). A's hash failure rejects each
   candidate before `trust_read(B)` can run (`kernel/src/fs/neofs/mount.rs:495`). Corrupt inode metadata
   can likewise prevent mounting. There is no independent record selection in that case. Correct the
   claimed availability/recovery contract and test it. Do not silently exempt private files from existing
   mount integrity checks; that would be a separate invariant/validation change requiring review.

Before freeze, require the real writer's write/flush trace through cold remount **and actual record decode
and selection**, including first A/B creation, min/max sizes, growth/shrink, alternating replacements,
partial superblock publication, torn device writes, flush/write failures and deferred block reuse. Separate
cuts before success from the durable guarantee after successful fsync. Require old-or-new valid selection
where a prior valid record exists, and explicitly defined recovery where it does not. The seat's patterned
file scenario is not a signed-record selection test.

Also settle the item-3 visibility/error contract, the item-6 kill-switch bar, the prior-art gap below, the
single kernel-worker ownership contract, both root entries/capacity at initial publication, and the
fresh-install “all copies synced before bootability” rule. Agreeing to defer installer wiring to 2b.3 must
not defer deciding these storage contracts. At maximum size, two live files use 84 data + 2 inode + 2
pointer blocks = 360448 bytes, before directory/free-map metadata and temporary CoW/deferred versions;
342022 is logical payload, not a complete allocation or update-headroom budget (§5,
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:172`).

## 6. Locks, I-14 and kill-switch — PASS / PASS / FAIL against literal byte equality

**Locks PASS.** THINK §7 (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:194`) adds no production
lock or lock-order edge: pure name/kind predicates; existing read phases in `after_reads`
(`kernel/src/fs/neofs/inode/dir_ops.rs:94`); sequential create/replace/fsync calls without an outer new
lock (`kernel/src/fs/neofs/inode.rs:1151`). Preserve the stated single-writer construction when wiring the
worker; this API alone does not serialize a record read/decision/write transaction across multiple writers.

**I-14 PASS for this rung's scope.** No new driver, DMA programming, interrupt callback or governance-lock
acquisition is introduced. The existing cache/block driver/write guard retains responsibility for I/O.
This does not promise that an arbitrary NeoFS bug is isolated from the rest of the kernel. The applicable
ledger rows remain I-5 and I-14 (`docs/complexity-governance.md:76`,
`docs/complexity-governance.md:85`); no relaxation is proposed here.

**Literal feature-off byte-for-byte kernel acceptance FAIL / unclosed.** The kind and entry points are
feature-gated (`kernel/src/fs/neofs/format.rs:82`, `kernel/src/fs/neofs/inode.rs:1122`), and the feature
definition does not enable itself in an image (`kernel/Cargo.toml:2228`). The source supports preserving
old filesystem behavior and bytes. But THINK §7 expressly supplies only that weaker claim and acknowledges
that kernel-image equality was not shown, with moved panic locations
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:200`,
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:211`). Existing feature-off scenario passes are the
seat's reports, not a binary equality check. This fails closure of the relay's literal acceptance item; it
does **not** establish that I-2's prior-layer behavior is violated. Supply the requested reproducible
comparison or explicitly approve a narrower artifact/output equality criterion. Do not silently substitute
“same disk bytes” for “today's kernel, byte for byte” (I-2, `docs/complexity-governance.md:73`).

## 7. The six §11 decisions — PASS as recommendations, subject to the blockers above

| Decision and reference | Agree/disagree | Existing invariant or contract changed? |
|---|---|---|
| 1. One-way format (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:262`) | **Agree conditionally:** fresh installs only, all copies synced before publication, no old fallback relied upon, recovery cost explicitly accepted. | Changes disk compatibility, rescue and downgrade contracts irreversibly once written. It preserves fail-closed kernel ownership and does not itself relax I-1..I-16. Treat that irreversible compatibility choice as an explicit decision, not reviewer authorization to ship. |
| 2. Clearer refusal (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:266`) | **Agree.** Preserve the reason through candidate validation; report it when all copies fail for unknown kind. Distinguish unknown format from corruption without accepting an unsupported tree. | Changes diagnostic/error behavior; no integrity invariant relaxed. Compiling the new message/error path with the feature off would also need consideration under the literal kill-switch requirement. |
| 3. Leave squatters (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:269`) | **Agree.** Preserve bytes and refuse trust use; no silent deletion or conversion. Fix or explicitly narrow the listing promise. | Root-name reservation changes access to old user files; it does not relax ownership/integrity. Deleting them instead would add a destructive migration policy. |
| 4. Create both copies initially (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:272`) | **Agree.** Complete both entries before exposing the installed root to userland or marking it bootable; failure must prevent publication. Two separately created copies are not automatically one transaction. | Reserves two of the existing 64 entries, reducing user capacity to 62. No capacity guard or ownership invariant should be relaxed. |
| 5. Real-write cuts before freeze (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:274`) | **Agree.** Include first creation and the mount/selection composition in item 5. | Strengthens evidence for durability; moving it after freeze would weaken the stated validation gate. No invariant relaxation recommended. |
| 6. File-level backup (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:278`) | **Agree.** No backup implementation in this rung; document omission and installer recovery in any backup design before promising system restore. | Changes the meaning of a file backup as a complete system backup. It preserves kernel-only read/write ownership. Any future export/import bypass would be a new authority requiring its own review. |

None of these six recommendations authorizes weakening mount hashes, the name/kind access rule, flush
ordering, or lock discipline. Accepting metadata visibility is compatible with ownership of contents, but
changes an interpretation that “invisible” means no existence signal. Weakening the kill-switch acceptance
criterion or skipping required cut evidence must be named separately.

## Standing prior-art check — FAIL for survey; pitfall section present

The seat supplies a concurrency table in
`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md:133`: CP-56/37 existing lock/IF
discipline, CP-114 deferred worker ownership, CP-74 no new syscall verification, and no new wake/teardown
path. Those scope claims fit the inspected design. No driver trap bank is needed for this filesystem rung.

The required unfamiliar-feature survey is absent: the seat expressly says other systems' mechanisms were
not read (`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md:145`); THINK §8 is an
internal alternatives table, not a source/licence/freshness survey
(`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:217`). The standing rule applies to a new format or
feature even if no code is borrowed (`CLAUDE.md:1054`, `CLAUDE.md:1058`, `CLAUDE.md:1067`). Supply
the relevant comparison with licences and checked commit dates/SHAs, or cite an explicitly applicable
existing survey. “Nothing borrowed” does not establish that this required design comparison happened.
No claim about an upstream licence or freshness is verified by this RETURN.

## Verification and limits

Ran fetch, the standing-dispatch and queue-line reads, exact-commit source/diff reads, reader/magic/tool-use
searches, and the in-memory hand-fixture experiment described in item 1. Semantic-search health check failed;
used direct reads. No source changes, kernel build, Cargo tests, QEMU, actual old-kernel boot, real-disk cut
exercise, close-gate, or disk reclaim. QEMU/clippy/test counts in the THINK and seat RETURN remain **the
seat's evidence**. The corruption and namespace sequences above are source-derived counterexamples, not
claims that I ran those kernel scenarios. No test, timeout, budget or production guard was weakened by this
docs-only relay.

Cleanup: no throwaway checkout/worktree, build output or temporary file was created; nothing removed.
