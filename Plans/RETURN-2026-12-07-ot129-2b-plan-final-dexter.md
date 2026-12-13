<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 751 — OT-129 rung 2b plan final read with the rung 2a field (Dexter)

**MODEL:** DeepSeek (Dexter), high. Docs-only read: no QEMU, no close-gate run, no disk reclaim.

- **Plan reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `2077818126640749bd57a2dba73f108f932996ca`, one commit over `eb438affa` (the re-stack of the plan I reviewed
  as `90eb588d2`; the file at `eb438affa` is byte-identical to `90eb588d2`, SHA-256 `cacdbf3ee`, so this read is
  the same text plus `207781812`, one file, +104/-13, section 16). All `THINK:` line numbers below are that file at
  `207781812`.
- **Rung 2a read beside it:** `claude/ot129-pq-2a-manifest` `46633e86d..832d71da6` (one commit, seven files,
  +141/-37) and `claude/ot129-pq-2a-signer` @ `c5edbbf3b9a8adb1794da2951a2172451afc7678`. The signer branch was
  re-stacked: `git range-diff 46633e86d..f68911c1a 832d71da6..c5edbbf3b` shows the three earlier signer commits
  content-identical (`5091d566d`, `7cb60b6b5`, `77f52441b`); `c5edbbf3b` is the new field commit. The addendum at
  the end of `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md` on the signer branch is the seat's site list.
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`; the task is the RELAY 751 queue line.
  That dispatch still carries relays 576-578 only, as it did for relay 738, so the queue line is the task text.
- **Prior RETURNs:** `Plans/RETURN-2026-12-07-ot129-2b-plan-reread-dexter.md` (relay 738, sections 4 and 5 are
  the change-set list checked here) and `Plans/RETURN-2026-12-07-ot129-2b-think-recheck2-dexter.md` (relay 723).
- **RETURN branch:** `deepseek/ot129-2b-plan-final-dexter`, based on `origin/main` @
  `3867947317fd239b142d1acd42d8f26d9c8dff18`. This file is the only change.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused). Fell back to `git show`, grep and
  read; not a blocker.

## Verdict

| # | Check | Verdict |
|---|---|---|
| 1 | Each relay-738 item is closed | **PARTIAL.** Section-15 reading, 4.4 manifest hash, `verify_bootable` inputs and three of the four documentation residuals are **CLOSED**. The base-rise item is **OPEN** (the step is stated but not safe), and the accumulated-rotation residual is **OPEN** because the old paragraph was left in place. |
| 2 | 4.1–4.6 are consistent; name any boot of a refused slot or rollback | **OPEN (consistency).** No update-path crash or replay boots an admission-refused slot or rolls a slot back. But 4.1 now carries the anchor section twice, the base-rise step can leave a live slot below the base (4.6's guarantee is false), and the fresh-install first record's manifest hash/anchor fields are not specified. |
| 3 | The 2a field as built matches what the plan needs | **CLOSED.** Name, range and position all match: `kernel_root_version`, 1..=trusted root version, four bytes at body offset 40 after the policy epoch. |
| 4 | The 2a change set is the full relay-738 section 4/5 list | **CLOSED for code and tests; OPEN (docs) on one 2a item.** The 2a THINK's section 4.3 negatives list was not updated, and the 2b plan's section 15 still says "Nothing else in 2a moves". |
| 5 | Relay-578 and 587 passes still hold | **HOLD.** The field adds a post-signature policy compare and no new envelope, seed, allocation or panic path; the zeroization and feature-guard passes are untouched. |

**Overall:** 2b.0 is not blocked, and the 2a code is complete enough to land. Before 2b.4, fix the base-rise
condition and the fresh-install first-record fields; before 2b.1a freezes the record, settle those two sentences.
The remaining plan defects are documentation, but two of them are the exact ones this round claims to have closed.

---

## 1. Relay-738 items (check 1)

| Relay-738 item | Status | Where |
|---|---|---|
| The section-15 reading (record's copy as the boot check's source) withdrawn | **CLOSED** | `THINK:637-638` replaces the old closing paragraph; `THINK:647` records the correction; 4.4 `THINK:271-274` says the record's copy is only for the base rule. |
| 4.4 says the boot check reads the signed slot manifest, and what the record's copy is for | **CLOSED** | `THINK:265-274`: the slot keeps the signed manifest, it is read, hashed and compared with the record's hash; the record's anchor copy exists only so 4.1's base rule can be applied at record-write time. |
| Manifest-hash check at select and at boot, with the replay it stops | **CLOSED (update path)** | `THINK:265-270` says at select and at boot; `THINK:238` has the table row; the same-anchor/lower-sequence replay of relay-738 §2c is refused by the hash mismatch. See the fresh-install gap in §2c below. |
| `verify_bootable`'s inputs in 4.3 | **CLOSED** | `THINK:242-250` lists the root, the manifest object, the record's SHA-512, product/platform/epoch floor, and the running kernel's compiled anchor version; `THINK:252-254` puts both new comparisons inside the function. |
| The base-rise step at placing in 4.1 | **OPEN** | Step present at `THINK:150-157`, but it takes the minimum over the *remaining* live slots only, so it can raise the base above the slot being placed. Concrete sequence in §2b. |
| §12 row 1d's old 4.6 rule | **CLOSED** | `THINK:554` is struck through and marked superseded by sections 13 and 14. |
| §4.2's sealed-region path | **CLOSED** | `THINK:213` now cites `kernel/src/drivers/block/write_guard_logic.rs:11`, `:55-62`. |
| §4.5's "the base has not moved" | **CLOSED** | `THINK:298-299` now says "the base is never above this slot's anchor". |
| The accumulated-rotation sentence | **OPEN (doc)** | The corrected statement is at `THINK:138-148`, but the block it was meant to replace is still in the file at `THINK:159-184`; its old paragraph at `THINK:179-182` still says the cap "binds only when one update carries more than eight rotations above the running kernel's anchor". |

### 1a. The duplicate 4.1 block

`THINK:114-158` and `THINK:159-184` are two copies of "The anchor version": the same heading, the same five
bullets, and the same fresh-install sentence. The first copy has the new cap paragraph; the second has the old
one. The edit inserted the corrected block above the block it supersedes and did not delete the old one. A reader
of 4.1 gets both the true and the false cap rule, in that order. This also means the commit's claimed fix for the
accumulated-rotation sentence is only half applied: the plan contains the new sentence, but the old sentence is
still normative text.

**Fix:** delete `THINK:159-184` (or collapse the two into one block keeping the new text). This is a
documentation edit, not a format change.

### 1b. The base-rise step (OPEN)

`THINK:105-112` says the base "is never above the anchor of a kernel the device may still boot", and
`THINK:349-352` says a slot the record lists as `placed`, `trial` or `good` "never has an anchor below the base".
The step at `THINK:150-157` does not preserve that:

1. clear X's whole entry;
2. take the lowest anchor among the slots **still** in `placed`, `trial` or `good` (X has just been cleared);
3. raise the base to that anchor if it is above the base.

X is not in that minimum, although the `placed` write will shortly make it live at the anchor the signed
manifest names (`THINK:123-125`, `THINK:316`).

**Concrete sequence:**

1. Slot A is `good` at anchor `R5` (the running slot). Slot B is `good` at anchor `R3` (the fallback). The base is
   `R3`, the lowest live anchor (`THINK:108-112`).
2. An update into the inactive slot B carries a manifest with `kernel_root_version = R3`, a sequence above
   `good_sequence`, and no rotations. Admission checks `R3` on the chain and not below the base `R3`
   (`THINK:120-122`); it passes.
3. The `placing` write clears B (`THINK:151`), then step 2 sees only A at `R5`, and step 3 raises the base to `R5`
   (`THINK:152-156`).
4. The `placed` write records B at `R3` (`THINK:123-125`, `THINK:316`). B is now `placed`/`trial` and live, with an
   anchor below the base `R5`.
5. B's boot is refused by the below-base row (`THINK:340`), so 4.6's claim at `THINK:349-352` is false. If A later
   dies, the recorded fallback B cannot boot.

This is not a boot of a slot admission would have refused: B is refused, not booted. It is an admitted slot made
unbootable, and it breaks the base invariant the rest of 4.1/4.6 relies on. The current text relies on the
build-host forward check (`THINK:356-359`) to make the case unreachable, but does not say that check is read
against **the release that remains live**; read against the release in the slot being replaced, it permits the
sequence above.

**Fix (either is sufficient):**

- include X's incoming anchor in the step-2 minimum, so the base can never rise above the slot just placed; or
- state at 4.1/4.5 that admission refuses a new anchor below the lowest anchor of the slots that remain live, and
  say the 4.6 forward check is read against the release that remains live.

The first is mechanical and does not depend on a build-host check; it is the safer choice.

---

## 2. 4.1 to 4.6 read together (check 2)

### 2a. What is consistent

The trusted-copy rule is now stated the same way in 4.1, 4.3, 4.4 and 4.6: the boot check reads the signed
manifest from the slot, hashes it against the record's stored hash, and takes the kernel root version from it; the
record's own copy is only for the base rule (`THINK:123-125`, `238`, `265-274`, `339`). The boot check's inputs
are explicit and the two comparisons are inside `verify_bootable` (`THINK:242-254`). The replay that motivated the
hash check is stopped: an older valid manifest with the same kernel root now fails the record hash before its
artifact list or anchor version is used.

### 2b. The base-rise gap

See §1b. This is the one open consistency defect in the update path. It is an availability/invariant defect, not
a boot of a refused slot.

### 2c. The fresh-install first record (OPEN, spec gap)

4.1's only copy point for the per-slot manifest hash and anchor version is the write that sets the slot `placed`
(`THINK:123-125`). The fresh-install row goes straight to `good`: "Verify the manifest; place and check every
part; sync; then write the first record with the slot `good`" (`THINK:315`). There is no `placed` write.

If implemented exactly as written, the first record has no manifest hash and no anchor version for the slot:
4.4's boot check (`THINK:265-266`) has no record hash to compare, so it either refuses every fresh install (if
the missing hash is treated as a mismatch) or skips the protection (if a missing hash is treated as "no check").
4.1's sentence that a slot in `placed`, `trial` or `good` "always has one" (`THINK:125-126`) is then false for
the `good` slot created by the installer.

**Fix:** make the fresh-install row (`THINK:315`) explicit: the first record writes the slot `good` **with its
manifest SHA-512, its anchor version, and the base set to that anchor**, in the one write. The 2b.3 tests should
include a boot of a fresh install with the hash present, and a negative where the first record's hash is changed.

### 2d. The no-record crash path (OPEN, adjacent to admission)

The fresh-install row says a crash before the record leaves no record and "the installer is run again"
(`THINK:315`). The no-readable-record row says the anchor is trusted, floors unknown, admission off, and "the
running deployment kept" (`THINK:342`). On a fresh install the only deployment is the partially written slot.

**Concrete sequence:** power cut after the manifest and kernel are copied and synced but before the first record
is written (the system volume or another artifact still torn). On reboot there is no record; 4.6's last row
applies; there is no stored manifest hash to compare, and the compiled anchor is trusted. If the torn artifact is
not read on the early boot path, the partial install can reach a booting kernel. The plan does not say the boot
path must run the installer instead of the partial slot in this state.

This is not the update admission rule being bypassed, but it is a crash that boots a slot the install did not
finish admitting. **Fix:** say the no-record row keeps the **installer** (or refuses the slot) when no prior
record has ever existed, or have 2b.3 mark the target unbootable before the first copy and clear that mark only
with the first record. If the PM considers the no-record row a physical-access limit only, say that it does not
cover a fresh install's first-record window.

### 2e. Crash and replay answer

- **Update crash:** no sequence found that boots an admission-refused slot or rolls a slot back. The two-copy
  write means a cut leaves the old record or the new one. The `placing` write clears before any content is
  touched; `placed` is the first write carrying the new hash and anchor, after read-back; `good` shares the same
  content/hash as `trial`. The crash table from relay 738 §3a still holds for the update path.
- **Replay:** the same-anchor/lower-sequence signed-manifest replay is closed by the 4.4 hash check. A replayed
  **record** (a disk snapshot, or both copies restored) is still the accepted physical-access limit
  (`THINK:342`; decision 3(e)); that is not a new finding.
- **Rollback:** no update-path sequence found. The record's copy is not a boot authority (`THINK:271-274`), and
  the below-base row uses the compiled anchor (`THINK:340`). The gap is the base-rise invariant and the
  fresh-install window, not a signed-manifest rollback.

---

## 3. The 2a field as built (check 3) — CLOSED

| What the plan needs | What is built | Evidence |
|---|---|---|
| The plan's "anchor version" is the version of the root the kernel was built against | `ReleaseManifest::kernel_root_version`, documented as exactly that; the plan maps its own term to the code name | `userland/signed-manifest-core/src/release.rs:93-99`; `THINK:661-662` |
| Range: 1 to the trusted root's version | zero is `Malformed` in `check`; above the trusted root is `Error::KernelRoot` after both signatures | `release.rs:229-237`; `verify.rs:200-212`; tests `tests.rs:519-567` (root 1: 1 ok, 2 and `u32::MAX` refused; root 2: 1 and 2 ok, 3 refused; zero cannot encode; field tamper is `BadSignature`) |
| Position in the signed bytes | four bytes at body offset 40, immediately after the policy epoch; `RELEASE_FIXED_LEN` 124; every later fixed offset +4; artifacts start at 124 | `release.rs:6-21` (table), `:44-45`, `:145`, `:173`; oracle `tools/signed-manifest-tests/src/oracle.rs:128-133`; literal probes `tests.rs:186-188`, `:891-952` |

The oracle's bytes were laid out again from the table and are independent of the encoder: the release body has
`0x01,0,0,0` at offset 40, sequence at 44, product at 60, version at 92, created at 102, digest tag at 118, count
at 122 and the first artifact at 124. The fixture changed exactly one line (the release Ed25519 signature), and
the three root signatures are unchanged (`fixtures/ed25519.txt`). The field is covered by both signatures: the
new test flips the byte at `HEADER_LEN + 40` and gets `BadSignature`, which also proves the range rule runs after
the signature check.

---

## 4. The 2a change set against relay-738 sections 4 and 5 (check 4)

### 4a. Present

| Relay-738 §4b item | Present at |
|---|---|
| 1. `release.rs`: length 124, module table, field, encode, decode, check | `release.rs:6-21`, `:44-45`, `:93-99`, `:139-146`, `:168-174`, `:207-222`, `:229-237` |
| 2. `lib.rs`: one new error variant | `userland/signed-manifest-core/src/lib.rs:71-73` (`Error::KernelRoot`) |
| 3. `oracle.rs` release body and `fixtures/ed25519.txt` regenerated | `oracle.rs:128-151`; `ed25519.txt` one line changed; `make-fixtures.sh` unchanged |
| 4. `tests.rs`: 124 assertion, body length, constructor, the literal probes moved +4, new 40/43 probes | `tests.rs:113-119`, `:186-188`, `:891-952` |
| 5. `tools/neo-sign/src/main.rs`: header, `options.only`, construction | `main.rs:12-14`, `:387-403`, `:418-425` |
| 6. `tools/neo-sign/tests/cli.rs`: `RELEASE` is 29, reproduction, missing/zero/above-root negatives | `cli.rs:112-123`, `:232-267`, `:438-443`; reproduction test at `:166-230` |
| 7. The 2a THINK table and policy list | `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:114`, `:126-132`, `:147` |
| 8. The stacked 2b.0 branch re-stacked and rebuilt | `claude/ot129-pq-2b-0` is now `942ad7f23`, on `c5edbbf3b`; the three commits after the 2a tip are `8302fda9c`, `492b206cd`, `942ad7f23` |

No code or test item from relay-738 §4b is missing. The signer's argument is required with no default: the CLI
removes the flag and its value and expects the parser to name `--kernel-root-version`; `0` gives "breaks a rule";
`one` gives "not a valid number"; a release for root 2 is refused by `verify` under root 1 with `KernelRoot`
(`cli.rs:232-267`, `:438-443`).

### 4b. Still missing

1. **The 2a THINK's section 4.3 negatives list was not updated.** The table (`:114`) and the verifier policy list
   (`:147`) name the new field and the upper bound, but the "Negatives" test list at `:170-177` still names only
   the old cases (signatures, sequence, epoch, keys, product, chain, artifacts, truncation, trailing bytes,
   envelope). It does not name the kernel root version, its zero case, or its above-root case. Relay-738 §4b item
   7 explicitly asked for the negatives list, and relay-738 §5 items 2 and 5 make it part of the re-check. The
   code tests do cover it; the 2a design's test inventory does not. This is a docs-only fix: add "kernel root
   version zero or above the trusted root" to `THINK-2a:170-177` (and, if the sentence is meant to be exhaustive,
   say the field is signed).
2. **The 2b plan's section 15 still says "Nothing else in 2a moves"** (`THINK:628-630`) and repeats the narrow
   re-check list (oracle place, one rule, signer argument) that relay 738 showed is incomplete. Section 16
   (`THINK:659-661`) lists the broader set, but does not mark section 15's sentence superseded. This is the same
   class as the duplicate 4.1 block: the new text is present, the old text is still there.
3. **Minor:** at `tools/signed-manifest-tests/src/tests.rs:514-515`, the existing doc comment "Split a rotation
   object into its two envelopes" now sits on the new kernel-root test, and `halves` at `:569` has lost its doc.
   Move the comment back to `halves`. No behaviour change.

The 2b.0 branch is re-stacked in fact (`942ad7f23`), but the plan does not record that its measured tree changed;
that is a status note, not a 2a change-set gap. The 2a addendum's site table is accurate for every code/test site
it lists.

---

## 5. Relay-578 and 587 still hold (check 5)

| Prior item | Status after `832d71da6` / `c5edbbf3b` | Why |
|---|---|---|
| 578 item 1 — no manifest accepted with either signature missing, downgraded or re-paired | **HOLD (PASS)** | The envelope, tags, role and both-signature routine are unchanged. The new field is in the body, so both signatures cover it; the new test flips it and gets `BadSignature`. The range rule is after `check_signatures` (`verify.rs:200-212`). |
| 578 item 2 — replay/rollback | **HOLD (PASS for the rule; anti-rollback state is still 2b)** | `verify_release` still refuses `sequence <= installed_sequence` (`verify.rs:213-215`) and `TooOldToUpgrade` (`:216-218`); the new field adds no path around them. The 2b manifest-hash replay fix is 2b, not 2a. |
| 578 item 3 — signer key handling (was FAIL) | **HOLD (CLOSED by 587)** | `c5edbbf3b` touches only the release argument/construction and its CLI tests; the seed paths (`seed_file`, `keygen`, `SigningPair::generate`) are untouched. Range-diff shows the zeroization commits content-identical. |
| 578 item 4 — no panics, unbounded allocations or timing branches on secret data | **HOLD (PASS)** | The new decode read is the same checked `Reader::u32` as its neighbours; `check` adds one scalar comparison; the verify rule is a public-value compare after signatures. No new allocation, index or secret branch. |
| 587 — zeroization of the three plaintext copies, and the `sign` feature guard | **HOLD (PASS)** | The feature manifest and `sign` module are unchanged; the only new code is the release argument. The source-shape guard still covers the five seed-touching functions. |

No relay-578/587 pass is reopened by the field.

---

## 6. Recommendation

- **2b.0:** proceed. The route is right, and the 2a field it depends on is built with the right name, range and
  position. The measured 2b.0 tree has already been re-stacked onto the 2a tip (`942ad7f23`).
- **Before 2b.4:** fix the base-rise step (§1b) and the fresh-install first-record fields (§2c). The no-record
  fresh-install window (§2d) is a decision for the PM: either the no-record row keeps the installer, or 2b.3
  marks the slot unbootable until the first record. None of these changes the record format, so they do not
  reopen 2b.1a.
- **Before the plan is used by 2b.1/2b.2:** delete the duplicate 4.1 block and correct section 15's "Nothing else
  in 2a moves"; add the field to the 2a THINK's negatives list. These are documentation, but the duplicate block
  is the one that could make a reader implement the old cap rule.
- **2a:** land the code as it stands; the only open 2a item is its design's test list. No relay-578/587 pass is
  reopened.
