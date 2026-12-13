<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 947: write-guard design r3

**Overall: FAIL. Relay-923 item 1 CLOSED; items 3, 4 and 8 OPEN.** The original file-slack
counterexample is closed, with its stored-file control armed. The broader witness claim still fails:
an unsealed secondary's first sector is masked without being verified or checked as zero. The new
walk also lacks an independently authored NeoFS fixture and differs from mount's format validation.

**Review model: GPT-6-Astra, high**, as the queue requests, independently delegated for the source
review. Test execution, source cross-checks and RETURN publication were coordinated by jarvis.
Reviewed exactly `20f445e3e15cb2e097b8f2b1a9e4fdbd6f0086b7`, range
`352aca03d..20f445e3e`, on `claude/write-guard-table-wins`; the fetched tip had advanced to
`ec99cd1243baa64aaeea55d073a0b2a77b4a9e12`, which was not reviewed. RETURN starts from
`origin/main` at `6c6004ba43e1b5285f2fffef8ed65469ff15eb9f` on
`codex/write-guard-r3-jarvis`. Only this RETURN is committed. The range changes the note, model
and test-module declaration, not the guard. The guard blob remains
`384d341eac23eaca7e2bf676ee4dccb654a6143b`, also present on fetched main.

References below: **N** = `docs/THINK-2026-12-13-write-guard-table-wins.md`;
**M** = `tools/block-guard-logic-tests/src/guard_model.rs`. All line numbers are at the reviewed
commit. Semantic search was unavailable; direct file reads were used. Nothing here approves a
guard implementation, changes the format, or adopts a decision for the project lead.

1. **Relay-923 item 1 — CLOSED for the reported test-isolation and host-witness defects.**
   N §§4.1 and 5 now describe a separate reader. M:206 collects individually valid copies,
   M:217 orders by generation, and M:218 tries their trees until one verifies. Unlike the former
   mkfs helper, an unsealed third slot does not prevent selecting a good copy. M:184 checks the
   map hash, M:189 the root hash, M:86 each inode checksum, M:137 logical file hashes and tail
   slack, and M:195 the reachable/high-water free-map conditions. It computes the reachable set
   from the supplied disk instead of returning the original mkfs high-water interval.

   The requested controls are real, and the host run passed them:

   | Case | Enforcement and committed evidence |
   |---|---|
   | Reachable root marked free, with the map hash updated in every copy | M:197 rejects; M:586–597 asserts no witness, main allowance and model refusal. The fresh-volume control is M:667. |
   | One counted copy versus two | M:310; M:740–753 keeps the same complete tree, obtains a real walk witness, refuses both unsealed secondaries and arms with the 1 MiB copy restored. The damaged third copy is tolerated. |
   | Stale copies/root, without a tree | M:549 now keeps **all three** copy slots; M:838–858 asserts main/model results. Failure is no longer merely the old verifier's missing-slot prerequisite. |
   | T-F/I-F signature layer versus missing witness | M:866–891 asserts main allowance and refusal with no witness; M:882 separately supplies the old witness and still refuses. M:900–915 isolates the signature rule on an otherwise verified tree, with displaced-signature positives. |
   | Copy disagreement and damaged-primary repair | M:760–774 and M:805–828 obtain a tree witness independently of the rejected copy condition and include clean controls. |
   | Checksum ending `55 aa` | M:695–709 now uses a live volume, asserts raw-table opacity, main/model equality and model allowance. |
   | Hybrid partition and partition-local V/X | M:1004–1078 checks main/model results and a live whole-partition positive. |
   | Missing witness, sink, scratch and end-md | M:667–673, M:1085–1142 and M:1147–1186 cover the old results and the relevant positives. |

   This is **rule-level isolation**, not a claim that every composite historical disk differs from
   a fresh disk by one byte or only one failed predicate. For example, the original lone-superblock
   partition lacks both copies and a tree; M:1048 now tests the copy rule separately. N:258–261
   distinguishes model-rule tests from walk-only tests and N:275 explains the layered stale-format
   case. Some controls are shared fresh-volume tests rather than adjacent assertions. The zero-root
   variant at M:848–858 also lacks its referenced bitmap, so it can fail before root validation:
   it demonstrates no witness, not an isolated zero-root structural check.

   **Independent fixture: NO.** M:415–430 creates the baseline with mkfs; M:558–575 compares the
   new reader and mkfs verifier on that baseline. Resealed modifications use M:458–515. This is
   useful independent-reader evidence, but no successful, independently laid-out NeoFS tree/map
   fixture is supplied. The independently authored GPT oracle is not a NeoFS witness oracle.
   This remaining validation obligation belongs to item 8; closing the old test defects does not
   certify the walk as kernel-equivalent.

2. **Relay-923 item 3 — OPEN overall; the original EOF-slack case is CLOSED.**
   N §§3, 4.1 and 4.2 now explicitly bound the claim to checked evidence. For file data the new
   enforcement is real: M:136 splits logical bytes from slack, M:137 rejects either a bad hash or
   nonzero slack. M:925–968 tests real files at the ISO and btrfs probe positions, refuses the
   signature beyond EOF, asserts main's allowance there, and arms the matching within-EOF file.
   M:966 also demonstrates that a careless supplied witness would still mask the signature.

   **The copy-block row breaks the claimed single meaning.** M:165–171 puts every in-volume
   secondary slot into the witnessed set and checks only bytes 512–4095. M:301–308 ignores an
   unsealed sector. Its first 512 bytes can therefore be nonzero, unsealed and not under any
   checked hash, yet M:247 masks them. The committed two-copy positive itself illustrates the
   premise: M:750 leaves a nonzero damaged 64 MiB sector and M:753 arms it. Rule V's decision not
   to count that copy is not verification of its bytes.

   **Concrete disk layout (source-derived, not executed):** a 512-byte-sector disk and volume of
   **64 MiB + 8192 bytes**, or 16,386 filesystem blocks. Put two agreeing, valid copies at block 0
   and block 256; place a valid compact tree and its one-block free map below block 16,384, with
   no reachable block marked free and a suitable high-water mark. At block 16,384, the 64 MiB
   copy slot, place unsealed foreign md-1.0 metadata in the first sector and leave bytes 512–4095
   zero. Block 0's remainder is zero and no other probe matches. The end-md probe lands exactly
   at that secondary slot: `(capacity & !0xfff) - 0x2000 = 64 MiB`. The two valid copies satisfy
   M:310; the walk accounts for the unsealed slot; M:247 hides its md bytes; M:323 sees no residual
   signature. Main's primary claim and the model both allow the volume. The raw md check does
   not veto NeoFS claims globally: M:372 routes them through the masked `volume` check, while
   M:374–377 use the raw end-md result for sink/scratch.

   This is a known signature at a checked offset hidden by an unjustified witness, not section 6's
   unknown-format residue. The narrowed claim box at N:85–92 is better scoped but its hashed-or-zero
   assertion remains unsupported. Unverified copy sectors must remain visible to residual probes,
   or acquire a separately justified check; tolerating a damaged third copy need not imply masking it.

3. **Relay-923 item 4 — OPEN overall; stored-file EOF handling is CLOSED.**
   N §4.3 says the exemption is exactly a signature inside a file's hashed length. M:247 instead
   masks every witnessed metadata block as well as file blocks. The secondary/md layout above
   demonstrates a non-file, unverified exemption and applies directly to this item too.

   There are two further wording boundaries. N:118 says a wrong used indirect pointer fails the
   content hash, but M:116–137 hashes the referred-to data, not the pointer bytes. Two distinct
   blocks holding identical data can be substituted without changing that hash; with a consistent
   allocation map and no duplicate reachability, the walk accepts either pointer. This validates
   the resulting logical content, not the asserted literal hash coverage of the pointer block.
   Also, a checked free-map block is metadata, not a stored file: M:180–185 hashes it and M:247
   hides it. Hash coverage alone does not imply that every matching byte belongs to a file.
   The note must distinguish verified metadata from hashed file content and specify the intended
   probe exemptions, rather than deriving a file-only exemption from membership in one block set.

   **Zero-rule judgment:** N:126–130 and decision 7 correctly call this a new format decision,
   with the all-writer audit still owed. The cited writer really starts each data block with a
   zeroed buffer (`kernel/src/fs/neofs/inode.rs:3186`). That is evidence for that path, not inode,
   pointer, copy, partial-write, truncation and reuse paths collectively. A writer leaving nonzero
   tail or metadata padding can produce an otherwise valid old-format volume that the proposed
   witness refuses: it loses ordinary write availability on remount, including persistence, until
   an explicitly authorised rewrite. This is not evidence that its logical content is corrupt.
   Conversely, accepting and masking those bytes would reopen the gap.

   The rule is checkable during a read-only mount: enumerate the reachable layout, hash the
   prescribed content and compare each uncovered span with zero, binding the result to the same
   verified state. It requires additional reads and a complete definition for every block kind;
   the model already checks inode padding (M:87), file slack (M:137), unused indirect slots
   (M:122) and secondary-block tails (M:169). It does not yet satisfy its promise for damaged
   copy sectors or literally hash used indirect pointers. Eager hashing reads all file contents;
   the lazy alternative must omit unchecked file blocks and hash/check slack before excusing a
   probe hit. It is a proposed alternative, not exercised by this model.

4. **Relay-923 item 8 — OPEN: the expanded list is useful but not complete.**
   N:292–311 now names type 2 and both feature selections, statelessness and witness lifetime,
   direct/single-indirect and kind-4 limits, lazy hashing, crossing-EOF/pointer padding cases,
   nested/model-file coverage, 4 KiB sectors, read failures, small/truncated regions, exact ends,
   table variants, arithmetic and a real post-GC stored image. N:421–426 additionally owes the
   real persistence/installer transitions and scenario runs. Those are appropriately explicit.

   Still missing are the independent NeoFS fixture described in item 1, the unchecked secondary
   sectors in items 2–3, and specific format-parser differences. **Concrete parser layout:** take
   the otherwise intact 128 MiB baseline, set the superblock generation to zero in all three
   copies and reseal them; leave the tree, bitmap and padding unchanged. M:206–219 uses the
   guard's limited `neofs_volume_bytes` validator, sorts generation zero and verifies the tree;
   M:153–201 never rejects that generation. M:285 and M:304 likewise accept those headers, so
   main and model arm. Kernel `parse_superblock` rejects generation zero at
   `kernel/src/fs/neofs/format.rs:160`. This is a source-derived model/mount mismatch, not a claim
   that the running kernel accepts it. The walk also always requires a free map at M:176, whereas
   `docs/specs/neofs-format.md:92` preserves mountability of the legacy absent-map format.
   The blanket statement that agreement is shown only on tested cases does not identify these
   concrete byte-parser obligations. N:417–418 correctly calls the handoff an interface, but the
   newly introduced **walk is a byte-layout reader** and needs its own independent fixture.

5. **Additional requested checks.**

   - **Section 4.8 — PASS as a proposed protocol, not implementation evidence.** N:221–241 binds
     the in-memory handoff to device, region, mount attempt and verified state, and voids it on
     outside writes, media change and re-registration. M:313 requires a witness; M:314 checks its
     selected copy and block bounds; M:673 tests no-witness refusal. M:45's plain public value
     cannot demonstrate identity, invalidation or locking. The note explicitly owes those states
     and interleavings. Disk contents cannot manufacture the trusted callback, but a genuine
     callback can still attest a disk someone constructed; it is not provenance.
   - **Section 6 — PASS on the stated residue and narrowing.** M:680–688 arms unknown foreign
     bytes in unaccounted block 100. N:337–341 properly identifies more signatures and authorised
     zeroing of unaccounted space as narrower policies, with whole-volume-read and deleted-data
     costs. N:332 explicitly says a copied partition GUID proves nothing. Installer targeting and
     confirmation outside the candidate disk are the right provenance boundary. Neither a GUID
     nor more self-consistent on-disk hashes proves freshness or owner intent.
   - **Three survey corrections — PASS.** N §9 now separates libblkid's LGPL-2.1-or-later licence
     from wipefs's GPL-2.0-or-later licence and cites the former's own COPYING/header; limits
     repart's no-delete statement to ordinary operation and names factory reset; and gives the
     OpenZFS commit date as December 12 UTC, adding the MMP tie-break. Independently fetched the
     pinned [libblkid COPYING](https://github.com/util-linux/util-linux/blob/4eceaacc1c1dc4007acbd6fdd3bd789ccfd45a9b/libblkid/COPYING),
     [wipefs header](https://github.com/util-linux/util-linux/blob/4eceaacc1c1dc4007acbd6fdd3bd789ccfd45a9b/misc-utils/wipefs.c),
     [repart manual](https://github.com/systemd/systemd/blob/ca10c5696ac14441d78741048244ef2f0b9c9bfb/man/systemd-repart.xml),
     and [OpenZFS commit metadata](https://github.com/openzfs/zfs/commit/47e36ce1d587e8048b2a0596c4c95e95a932c99d).
     Both OpenZFS dates are `2026-12-12T02:39:17Z`. The MMP detail agrees with relay 923's source
     review; it was not fetched afresh here. Other survey rows were not independently revalidated.
   - **23 mutation controls — reported, not independently reproduced.** N:287–290 says 13 rule
     mutations plus 10 walk mutations, initially 18 caught and 5 surviving, then all 23 caught.
     The five added discriminators are present: selected-copy identity and out-of-volume block
     at M:781–799, inode checksum at M:626–629, root hash at M:631–639, and map hash with a
     repaired positive at M:641–651. They passed in the unmutated suite. The reviewed range does
     not supply the exact 23 diffs/runner, and this review did not rerun them; **23/23 remains the
     seat's result**. The existing differential mutation sweep is a different test. Killing the
     reported mutations does not test the secondary-sector masking case above.
   - **Seven decisions — PASS on retaining lead authority.** N:430–452 states recommendations
     for explicit repair, witness-qualified probes, copy redundancy, invalid GPT evidence,
     confirmation/GUID targeting, product scratch policy, and the new zero/hash rule. Decision 7
     is not silently treated as an established format invariant; N §12 remains conditional on
     approval. Decisions 2, 4 and 7 need the metadata/copy exemption corrected before adoption,
     and decision 7 must choose eager versus lazy hashing and audit all writers. Decision 5
     explicitly leaves the residue standing until its follow-up. No choice is adopted here.

Validation: ran `cargo test -p block-guard-logic-tests` in the exact reviewed worktree with the
original workspace manifest and unmodified sources. **95 passed, 0 failed**, including **18/18
guard-model tests**; **0 doctests**. Test execution reported 29.98 seconds. No temporary test or
guard-source changes were made. The new copy-slot and generation-zero layouts above were checked
by source reasoning, not executed as additional fixtures. No QEMU, kernel build, feature matrix,
physical-media test, real mount/GC test, scenario census, 23-rule mutation rerun, close-gate or
disk-reclaim task was run. Only the docs RETURN is published; production integration remains
subject to the project lead's word.

Cleanup: removed this relay's detached review worktree and its Cargo build output, removed the empty temporary model-image directory created by the host tests, and pruned worktree metadata; left pre-existing work untouched.
