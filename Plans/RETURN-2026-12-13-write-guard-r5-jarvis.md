<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 983: write-guard design r5

**Relay 966's three items are CLOSED as design/test corrections. Section 11 remains
OPEN as a standalone decision brief:** decisions 2, 3, 6 and 7 need the qualifications
below. The pointer policy remains the project lead's choice, not an ownership finding.
Nothing in this RETURN approves adoption, guard changes or landing the proposal.

Reviewed exactly `067338f89..ae5dd0143` on `claude/write-guard-table-wins`: model
`dfe444eb7`, control correction `5ade56319`, note `ae5dd0143`. RETURN starts from
`origin/main` at `3ad04ac09431cbea0e8ce343df33b4b755ab1903` on
`codex/write-guard-r5-jarvis`. Only this RETURN is changed on that branch.

References below: **N** = `docs/THINK-2026-12-13-write-guard-table-wins.md`,
**M** = `tools/block-guard-logic-tests/src/guard_model.rs`, **R** =
`tools/block-guard-logic-tests/model-mutations.py`, all at `ae5dd0143` before mutations.
**G** = `kernel/src/drivers/block/write_guard_logic.rs` on the fetched main above.
Semantic search was unavailable; direct source reads were used.

## 1. Pointer exception and main: CLOSED; policy awaits the lead

N §4.1, decision 7b and §6 residue 4 now expressly distinguish structural validity
from ownership. They give both costs and the third way: accept the exception and
miss another interpretation of those bytes; expose them and sometimes refuse a
healthy volume; or change the format to checksum the pointer list, with migration.
This closes the prior request to present the exception as a choice. A checksum
would remove the special unhashed exception, not establish freshness or ownership.

The named test at M:1792 exercises the requested layout. M:1673–1772 constructs a
64 GiB volume with primary and secondary copies at 0, 1 MiB and 64 MiB, root inode
2, directory 3, file inode 4, direct data 40–47, indirect block 32 (byte `0x20000`),
and a 512-block map starting at block 1024. The first indirect slot names block
12,235,020; its four low bytes match the existing ZFS probe. All map bits are zero.
M:1809–1833 verifies and arms the typed partition on a 66 GiB disk with that block
witnessed, then refuses the identical disk with the pointer block left visible.
M:1857–1868 repeats the positive and visible-pointer refusal on a whole disk.
These assertions ran successfully in the full host suite.

M:1836–1854 tests all four no-witness controls: outside-volume target, copy-slot
target, duplicate target and nonzero unused slot. Enforcement is M:83 (range,
reserved copy slots, unique ownership), M:135–154 (indirect traversal and unused
slots), M:160 (content and slack). The duplicate case now hashes nine full blocks,
with its last block repeating its first (M:1707–1732); it no longer overwrites the
first block while retaining a hash of its former contents. The copy-slot control
also fails its hash, explicitly disclosed; the separate slot-bytes fixture supplies
the isolated rule control. The outside-volume predicate has equivalent read-time
enforcement at M:76, as R:125–128 discloses.

**Confirmed against main, not just the note:** G:531–555 validates copies and takes
the primary's extent; G:586–590 chooses `Table::None` without calling `read_table`
when that primary is valid. Thus the whole-disk probe never gets to veto this
volume. The reviewed branch and fetched main have the identical guard blob
`384d341eac23eaca7e2bf676ee4dccb654a6143b`; the test crate imports that actual file
at `tools/block-guard-logic-tests/src/lib.rs:8`. No guard code changed in the range.

## 2. Independent reader: CLOSED

N §5's first row accurately describes M:745–854. M:750–756 launches `python3 -S`
with `--verify`; M:789 explicitly requires the `PURE-PYTHON` backend, so an
unexpected native backend fails rather than silently weakening independence.
M:794–799 requires the sealed primary line, the two precisely out-of-image copy
lines, the free-map match, root-inode-hash match and `/a.txt` inode/content success.
M:800–810 rejects mismatch, error, unreadable content, skipped, unchecked and bad
reports. Process success alone is insufficient.

The unchanged 64-block fixture passes. M:838–850 flips exactly one byte in each of
three separate volumes: data block 5 offset 0, map block 1 offset 9, root-inode
block 2 offset 20. Recorded hashes remain unchanged; each resulting report must
fail the parser. All three controls ran and passed. This closes the previous
exit-zero/file-name-only oracle defect. It does not add a printed verdict for the
root inode's own checksum or the directory content hash; N §5 still discloses that
limit and attributes the previous manual seven-digest comparison to relay 966.
I did not repeat that separate manual comparison.

## 3. Legacy free-map wording: CLOSED

N §3 now says "when the volume has a free map" and explicitly states the remaining
legacy guarantee: no reached block is multiply owned or a copy slot, with no claim
about which blocks are free. M:241 accepts the all-zero legacy extension;
M:253 verifies a map only when present; M:266–273 applies its allocation checks
conditionally. M:83 enforces the ownership/reservation rules in either format.
M:960–967 executes the 64-block legacy fixture: primary 0, root 2, directory 3,
file inode 4, data 5, no witnessed map block. The test passed. The map-present
claim is a one-way consistency check, not proof that every unreachable block is free.

## 4. Mutation controls

**PASS: 39 of 39 caught at `ae5dd0143`, exit 0.** I ran the unchanged runner as
`CARGO_PROFILE_DEV_OPT_LEVEL=2 python3 tools/block-guard-logic-tests/model-mutations.py`.
Both pointer mutations were caught by the named pointer test, including the rebuilt
duplicate-owner control. All 39 had actual failed tests; there were no build-only
failures or surviving controls. The three equivalent predicates in R:127–128 are
not counted. A tracked diff after completion confirmed exact source restoration.

The historical first-run **38/39** is the author's report in N §5 and commit
`5ade56319`, not a run I independently repeated at `dfe444eb7`. The diff verifies
the reported correction: the old duplicate-target fixture changed the first direct
block's bytes without making its content hash agree; the corrected fixture repeats
that block's full original contents in the logical file and hashes those contents.
R:112–114 disables only unique insertion for that mutation. R:143–153 counts an
actual failed test, not a compiler error, and R:155–156 restores the model.

## 5. Section 11: each decision, options and costs

The lead should not have to reconcile these qualifications with other sections.
These are decision-brief corrections, not newly found production guard defects.

**1 — CLOSED, accurately scoped to a damaged primary.** N §4.2 and M:359 require
the primary, independently of backup availability; M:1287 tests refusal with a
damaged primary. Read-only plus owner-invoked repair versus automatic repair states
the relevant availability/safety tradeoff. "Can still be read" is conditional on
a surviving readable tree, not a recovery guarantee. The separate repair tool is
an implementation obligation, not something this model supplies.

**2 — OPEN: timing and ownership wording overstate the result.** Its options match
N §§4.1–4.3, but "a moment later" is not a bounded cost. An otherwise valid volume
holding a multi-gigabyte model must read its used data before arming under eager
hashing; under lazy hashing, a probe hit in that file can still require hashing the
whole file. M:148–160 hashes full logical contents; N:236–242 already explains this.
No throughput claim is established by the small model fixtures. Say "after
verification, potentially a substantial read" and explicitly limit the search to
listed offsets/signatures. "Checked ... that those bytes belong" must say
"pass our hash/zero checks, or the structural exception in 7b". The existing 64 GiB
pointer layout above is the concrete case: M:321 hides the pointer even though no
hash establishes its bytes' meaning. Option B's format-change cost is valid; reserving
probe locations still neither proves ownership nor finds unrecognised data elsewhere.

**3 — OPEN: 'matching' and the unconditional two-copy rule are inaccurate.** N §4.2
requires compatible supported versions and equal volume size, not identical headers
or identical roots/generations. M:375–388 counts copies by `neofs_volume_bytes`, then
requires the witness to equal one counted copy. A concrete 128 MiB volume can keep
valid copies at 0 and 1 MiB and a sealed 64 MiB copy with generation 99 and root 300;
the older tree still supplies the witness (M:1135–1143), and the same-size copy is
not a conflict at M:378 (full arming for this example is source-derived). Section 11's "if two intact copies disagree" would suggest
refusal. Also, a 64-block whole disk has only the primary slot and can satisfy
M:384's `present.min(2)` with one copy; N:254 states this exception, §11 does not.
State both qualifications. Missing availability cost: a cut during grow can leave
different sizes and require completion under the installer's claim (N:261–262),
even when no copy is damaged. A valid 128 MiB volume with a sealed secondary naming
49,152 blocks on a 256 MiB disk is the existing refusal at M:1242–1256.
Option B's "one stray sector" cost describes today's guard, not that option with
the other proposed rules retained: M:387 still requires a verified tree. Removing
the copy-count condition alone loses redundancy; it does not remove the witness.
Option C correctly costs availability but should retain the valid-primary rule and
say how devices with fewer than three slots are treated.

**4 — CLOSED, with a scope clarification.** N §4.3 and M:391–397 implement the
stated refusal and the deliberate-preparation cost. The stored-file example now
properly allows verified metadata as well as content. Say "recognisable remains
at the checked locations" rather than imply a scan of all bytes; this is the same
bounded-search qualification as decision 2. No additional defect is established.

**5 — CLOSED on options and relative costs; carry the follow-up's limits into it.**
N §6 and M:1162–1170 exhibit the residual acceptance: an intact 128 MiB volume plus
unknown foreign bytes in unaccounted block 100 still arms. Deferring confirmation
leaves that gap; integrating it enlarges the change; never implementing it leaves
the gap permanently. Those costs are accurate. Missing follow-up costs are user
interaction and keeping trusted "seen before" state outside the candidate disk.
Partition-GUID selection narrows exposure but a copied GUID is not owner approval
(N §6). The assurance that nothing is currently exposed is the lead's reported
deployment fact, not something this review or model independently establishes.

**6 — OPEN: 'one question left open' understates the retained risk.** N §4.4 and
M:430–451 reject a scratch claim beside NeoFS magic or recognised foreign evidence;
they do not verify the rest of a scratch disk. Concrete layout: the existing 16 MiB
scratch fixture (M:1611–1618), with its valid final-sector label and no recognised
signatures, can also contain unrelated bytes in unprobed block 100. The label still
permits the whole-device extent; unknown data there receives no protection. This
is source-derived, not a newly executed fixture. Option A retains possible writing
over such data, in addition to deferring the shipping-policy decision. Name that
cost directly. Option B's unknown compatibility cost is honestly disclosed. Neither
this RETURN nor the note establishes which shipped consumers rely on the label.

**7 — mixed; 7b CLOSED as the requested choice, 7a/7c need precision.**

- **7a OPEN as an unqualified rule for all blocks.** Format compatibility and
  read-only-until-rewritten are real costs for tree padding and block 0 (M:99,
  M:160, M:361). Secondary copy tails differ. On an otherwise valid 128 MiB volume,
  a nonzero byte at offset 600 of the 64 MiB copy block merely excludes that block
  from the witness (M:234); absent a recognised signature the volume can still arm
  (M:989–1002). N §4.1a states this explicitly. Section 11 must distinguish that
  behavior from its blanket "a volume that breaks this is read-only". Also retain
  N §4.1a's limits: the writer conclusion is a main-source reading, excludes the
  branch-only put and driver verification, and still owes readback tests.
- **7b CLOSED.** All three options and their principal costs match the named
  fixture and N §§4.1/6. Add "not a copy slot" and "unused slots zero" to make
  the structural checklist complete (M:83, M:141). A future checksum removes
  the unhashed-pointer exception; it still cannot prove freshness or ownership.
  "More likely as disks get larger" is not quantified by this single fixture;
  addressability is established, frequency is not. No policy choice is made here.
- **7c OPEN on completeness of its cost statement, not on describing the two
  options.** N:238–242 explicitly leaves un-hashed files outside the witness and
  hashes a whole file when a probe hits it; M:148–160 implements only eager hashing.
  "More parts, and tests still owed" omits that lazy verification may still pay
  whole-file I/O and can leave corruption in an unprobed file undetected at arming.
  Concrete source-derived lazy-policy case: an otherwise valid tree has a file
  wholly away from probe locations and a changed data byte with its old content
  hash retained. Lazy arming need not discover it; the eager model rejects it at
  M:160. This is the stated lazy-policy boundary, not an executed lazy-model test.
  Option B correctly names whole-used-volume boot I/O. State explicitly that only
  B is implemented in the model, while A still needs design and validation.

## Scope, prior art and execution

N §9 retains its prior-art table with commits, dates, licences and comparison limits.
The range introduces no production driver/concurrency implementation or new imported
code. I checked presence and unchanged scope, not the upstream repositories again;
the earlier review's accepted survey scope stands. N §10 still owes the concurrency
pitfall review when the real candidate/witness lifecycle is built.

- `cargo test -p block-guard-logic-tests`: **99 passed**, including the 22 model tests;
  0 failed/ignored; doc tests 0. This runs the pointer and independent-reader controls.
- Mutation result and command: item 4 above. The initial default-profile mutation
  invocation was interrupted to rerun with compiler optimisation; its partial output
  is not counted. Restoration was checked before restarting.
- Not run: kernel build, QEMU, hardware, writer readback/power-cut tests, real mount/
  arming lifecycle, lazy witness, type-2/feature matrix, or close gate. No such result
  is inferred from model success. No guard code was changed or submitted.

Cleanup: removed the relay review worktree, its logs and Cargo build output, and its empty temporary fixture directories; pruned worktrees. Pre-existing work was left alone.
