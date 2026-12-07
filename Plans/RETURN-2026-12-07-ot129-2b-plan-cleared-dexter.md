<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 758 — OT-129 rung 2b plan cleared for the record-format freeze (Dexter)

**MODEL:** DeepSeek (Dexter), medium. Docs-only read: no QEMU, no close-gate run, no disk reclaim.

- **Plan reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `84da3c94f` (the branch tip), file SHA-256
  `224b6df31a38b53440e32b2f7e320fb04f9564342e2f4ea75889d1747c9015fc`. `cab34964e` is the relay-751 fix (one
  commit over `207781812`, one file; section 17); `84da3c94f` is one more docs commit of two sentences
  (`THINK:187-188`, `:385-388`) and changes no base or anchor rule. All `THINK:` lines below are the file at
  `84da3c94f`.
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`. As for relay 751, that file still carries
  relays 576-578 only, so the task text is the RELAY 758 queue line.
- **Prior RETURN:** `Plans/RETURN-2026-12-07-ot129-2b-plan-final-dexter.md` (relay 751; originally `b2cd07470`,
  banked at `9fc18f2fc`). Its open items are the four checked here.
- **Branch:** `deepseek/ot129-2b-plan-cleared-dexter`, based on `origin/main` @ `38fc2fc45`. This file is the only
  change.
- **RAG:** `http://127.0.0.1:8404/health` refused the connection (curl exit 7). Fell back to `git show`, grep and
  read; not a blocker.

## Verdict

| # | Check | Verdict |
|---|---|---|
| 1 | The new base rule preserves the invariant; my relay-751 §2b sequence is safe; the rise case still rises; abandoned `placing` and pending anchor covered | **CLOSED** |
| 2 | The first record's fields and its single write; the 2d fresh-install cut-short answer is acceptable for a plan | **CLOSED (plan level); 2b.3 must settle the installer order** |
| 3 | 4.1 has one anchor section and no old accumulated-rotation paragraph; section 15 corrected; statements outside 4.1 point to 4.1 | **CLOSED** |
| 4 | 4.1 to 4.7 in order: no crash or replay sequence boots an admission-refused slot or rolls a slot back | **CLOSED** |

**Overall: all four of my relay-751 open items are closed. The plan is cleared for the record-format freeze.**

---

## 1. Item 1 — the base rule (CLOSED)

### 1a. The invariant, stated by me

Let `b` be the version of the base root object `B` the record holds. The invariant is two parts:

1. **On the chain.** `B` is a root object on the record's chain: the base itself, or a root reached from the base
   by verified rotations up to the current root (`THINK:91`, `:138-146`).
2. **No non-empty slot below it.** Every slot whose state is not `empty` has a recorded anchor version `a_s >= b`.
   The states are `placing`, `placed`, `trial`, `good`; an `empty` slot has no anchor (`THINK:95`, `:120-126`).

The plan's own statement is the same (`THINK:135-136`). The word "slot" in part 2 includes the one being written,
not only the ones that can boot; that is the change I asked for in relay 751.

### 1b. Every write in 4.1 to 4.6

| Write | What changes | Why parts 1 and 2 hold |
|---|---|---|
| **First record** (`THINK:179-183`, order at `:330`) | One slot set `good`; its manifest SHA-512; its anchor version `a`; the floors; the base `B` = the root object at `a` | `b = a`; the only non-empty slot is at `a >= b`; the chain is that one root, so `B` is on it. |
| **`placing`** (`THINK:138-146`) | X cleared, then set `placing` at the incoming anchor `v`; `m` = lowest anchor over **all** non-empty slots, X included; base becomes `m` if `m > b` and root `m` is on the chain, else stays `b` | Admission has already refused `v < b` (`THINK:117-119`), so `v >= b`; the other non-empty slots were `>= b` by the invariant. Hence `b <= m <= v`. If the base moves, `b' = m <= v` and every non-empty slot is `>= m = b'`; part 1 holds because root `m` is on the chain. If it stays, `b' = b` and every non-empty slot is `>= b`. The base never falls (`m >= b`, and it moves only when `m > b`). |
| **`placed`** (`THINK:123-124`, `:331`) | X's manifest SHA-512 and the rest of its entry; X's anchor must equal the one recorded at `placing`; base unchanged | X's anchor is unchanged, so part 2 is unchanged; the base is unchanged, so part 1 is unchanged. |
| **`trial`** (`THINK:331`) | X's state only | No anchor and no base change; parts 1 and 2 unchanged. |
| **`good`** (`THINK:331`) | X's state; the floors; the chain advances by the pending rotations | X's anchor and the base are unchanged. The chain extends above the old tip, so `B` remains on it (part 1); part 2 is unchanged. |
| **Chain repair** (`THINK:367`) | Trusted root becomes the highest root the rotations verifiably reach from the anchor; base unchanged | The below-base row guarantees `anchor >= b`; `B` is at or below the anchor and remains on the repaired chain; no anchor changes, so part 2 holds. |
| **Recovery installer** (`THINK:370-373`) | A new record, by the first-record rules | As the first record. |
| **No readable record** (`THINK:368`) | No record write | The invariant is about a record; this is the accepted physical-access row, not a write. |
| **Crash in any write** (`THINK:168-169`, `:344-345`) | The old record or the new one is left; the write is to the copy not holding the current record, then sync | Each side satisfies the invariant by induction. A `placing` cut leaves either the old X (old state/anchor, old base) or the new X (`placing` at `v`, new base `m`); both are covered above. |

Two write-like cases get their own treatment:

- **Abandoned `placing` slot** (`THINK:171-173`). A crash or failed copy leaves X `placing` at `v`. It is never
  bootable (`THINK:171-172`, `:291`), and `v >= b`, so part 2 holds. It stays in the `m` minimum for later
  `placing` writes, so the base cannot rise above `v` until X is cleared. That is conservative in the direction
  the plan says: it can only keep the base lower.
- **Incoming anchor reached only through pending rotations** (`THINK:175-177`). If `v` is not on the chain, step 4
  cannot move the base to it; the base stays `b`, and `b <= v`, so X at `v` is not below it and the other slots are
  still `>= b`. After the release is marked good the pending rotations join the chain (`THINK:310-312`), and a
  later `placing` write can raise the base to `v`. This is the correct conservative behavior: the base never
  becomes a root the record cannot prove.
- **Select-failure demotion to `placing`** (`THINK:291`, `:280-293`). If an artifact mismatch at select sets a
  slot back to `placing`, it is a `placing` write with that slot's own anchor, which is in the `m` minimum. The
  base can only move to the minimum over all non-empty slots, so no slot is left below it; the slot is not
  bootable. This write does not break the invariant (and is consistent with the rule that only a `placing` write
  moves the base).

### 1c. My relay-751 §2b sequence, re-run

A `good` at anchor 5 (running), B `good` at anchor 3 (the fallback), base 3. An update into B carries anchor 3,
no rotations; admission passes because 3 is on the chain and not below base 3.

1. `placing` B clears B, then records B `placing` at 3 (`THINK:140-141`).
2. `m = min(5, 3) = 3` over all non-empty slots, B included (`THINK:142`).
3. `m` is not above base 3, so the base stays 3 (`THINK:143-144`).
4. `placed` B records B at 3, base 3 (`THINK:123-124`).
5. B's anchor 3 is not below base 3; B boots. The old step that saw only A at 5 and raised the base to 5 is gone.

This is exactly the table at `THINK:154-159`; the "wrong" rows are the superseded rule shown for contrast.

**The rise case still rises.** A `good` at 5 running, B `good` at 3, base 3; an update into B carries anchor 5,
and root 5 is on the chain. `placing` B: `m = min(5, 5) = 5`, above 3, and root 5 is on the chain, so the base
becomes 5 and the rotations at or below it are dropped; every non-empty slot is at 5 (`THINK:161-163`). `placed` B
keeps 5. The base rose because no live slot is below 5.

**The pending case.** The same rise attempt, but anchor 5 is reached only by the update's pending rotations, so
root 5 is not on the chain. Step 4 leaves base 3; B is `placing` at 5 and A at 5, both `>= 3` (`THINK:175-177`).
The base stays. After B is marked good, the rotations join the chain and a later `placing` write can raise the base
to 5. This is the case the task asked me to check explicitly; the invariant holds, and the "rise" is deferred
rather than done to an unproven root.

**Verdict: CLOSED.** The base cannot rise above any non-empty slot, including the one being placed; my sequence
is blocked at the `placing` write; the legitimate rise still happens.

---

## 2. Item 2 — the first record and the 2d window (CLOSED at plan level)

### 2a. The first record

`THINK:179-183` says one write creates the record with:

- the slot **`good`**;
- its **manifest's SHA-512**;
- its **anchor version**, from the verified manifest;
- the **floors** from that manifest;
- the **base**, the root object at that anchor version.

The chain is that one root object (no rotations). The installer refuses a bundle whose manifest names an anchor
version other than its own compiled anchor, so the anchor and the base are the same root (`THINK:181-182`). The
fresh-install order at `THINK:330` writes that record after the parts are placed and checked, syncs it, and only
then makes the target bootable. That is the single write my relay-751 §2c asked for, with the fields I named.

### 2b. The 2d point

My relay-751 2d sequence was: power cut after the manifest and kernel are copied and synced but before the first
record; on reboot there is no record, the "no readable record" row trusts the compiled anchor, and a partial
install can reach a booting kernel. `THINK:333-342` now answers it:

- Until the first record exists there is no hash to hold the slot to (`THINK:280-285`, `:333-334`), and the "no
  readable record" row would trust the compiled anchor (`THINK:368`).
- So the order ends with **"make the target bootable"**: whatever step lets firmware start the installed system
  (the boot entry, the loader's configuration) comes **after** the first record is synced (`THINK:335-337`).
- A cut before that leaves a disk that does not start the installed kernel; the installer is run again
  (`THINK:336-337`).
- The plan says plainly that it has **not read** the installer's present write order, and names the two build
  options: reorder it, or write an "install incomplete" mark first that the kernel refuses to boot past and that
  only the first record's write clears; 2b.3's dispatch settles which, with a power-cut test at every step
  (`THINK:337-340`).
- It scopes the "no readable record" row to a device that had a record and lost it, not this window
  (`THINK:340-342`).

### 2c. Is that acceptable for a plan?

**Yes.** A plan has to state the required end state and the test that proves it; it does not have to have read the
installer's present order, and this plan does not pretend it has. The requirement is the right one: no boot before
a durable first record. The two options cover both an installer that can be reordered and one where the boot entry
already exists (the mark is then the enforcement). Deferring the choice to 2b.3 is the right stage, because 2b.3
is the rung that builds fresh-install admission and owns the installer changes. What would *not* be acceptable is
a plan that assumed the present order already ends that way, or left the window to the "no readable record" row;
this plan explicitly does neither.

### 2d. What the build stage must settle

2b.3 must:

1. **Read the installer's actual write order** and identify the exact step that makes the target bootable (boot
   entry, loader configuration, or a slot-active flag). If that step is already after the first record sync, say
   so and test it; if not, reorder or use the mark.
2. **If the mark is used:** say where it lives, write and sync it before any slot content, make the kernel/boot
   path refuse while it is set, and clear it only as part of/after the first record's durable write. A cut between
   the record sync and the mark clear must not boot the partial install (keeping the refusal and rerunning the
   installer is fine).
3. **Add the power-cut tests at every step:** after artifacts synced before the first record; during the first
   record write; after the record sync before the target is bootable; after bootable. The first two must not boot
   the installed kernel; the last must boot the good slot with the hash present. Section 17 already promises the
   "power cut before the first record that must not boot" test (`THINK:723-725`).
4. **Confirm a normal power cut cannot reach the "no readable record" row on a fresh install.** The first record
   write is two-copy; before it there is no record and the target is not bootable; a torn first write leaves no
   record or the complete one (`THINK:344-345`). If the mark is used, it must survive that cut.
5. **Carry this as a named 2b.3 dispatch item.** Section 7's "Two things 2b.3's dispatch must settle"
   (`THINK:482-489`) does not list it; 4.5 says 2b.3's dispatch settles it, so the dispatch must include it.

**Verdict: CLOSED at plan level.** The 2d window is answered, not deferred to the no-record row; the remaining
work is a named 2b.3 build obligation, not a plan defect.

---

## 3. Item 3 — one statement, no duplicates (CLOSED)

### 3a. 4.1 has one copy of each rule

The headings are one `The anchor version of a slot` (`THINK:110`), one `The base rule` (`THINK:133`) and one
`The cap` (`THINK:185`). The relay-751 duplicate — the second anchor block with the old cap paragraph — is gone.
The old "When the base advances" paragraph and the old "The base-rise step, exactly" block are gone; the base rule
is the one block at `THINK:133-177`. The old accumulated-rotation paragraph ("The cap therefore binds only when one
update carries more than eight rotations above the running kernel's anchor") is gone; the cap now says it counts
the rotations on the chain and the pending ones together and keeps the accumulation case (`THINK:187-192`). The
tip's two sentences (`THINK:187-188`, `:385-388`) are consistent with this.

### 3b. Section 15's sentence

The false sentence "Nothing else in 2a moves" is gone. The Review bullet now carries an explicit retraction:
"This understated it. The full change set ... also has `RELEASE_FIXED_LEN`, the literal offset probes, the
regenerated fixture, the CLI reproduction and negatives, and the 2a plan; rung 2a's RETURN addendum lists each"
(`THINK:657-661`). The earlier claim is corrected in place. The "of exactly" phrase remains before the
parenthetical, but the parenthetical immediately says it understated the set; I read the correction as clear.

### 3c. Statements outside 4.1

In the normative text:

- 4.3's table row: "on the chain or reached by the pending rotations; not below the base (4.1)" (`THINK:254`).
- 4.4: the record's copy of the anchor version exists only for the base rule (4.1) and is never the boot
  authority (`THINK:286-289`).
- 4.5's opening: the base moves only in a `placing` write, by the base rule in 4.1 (`THINK:303-304`); the update
  row points to 4.1 for what the `placing` write records (`THINK:331`).
- 4.6's below-base row, rollback paragraph and build-host consequence point to 4.1 (`THINK:366`, `:375-378`,
  `:387-388`).

None restates the rule differently. Sections 12-16 are change history; 4.1's note says so and says where they
differ, 4.1 is the rule (`THINK:106-108`). The only old-rule text left is in those history sections (for example,
section 14's row at `THINK:620` quotes the relay-715 rule as what changed then). That is correct as history, not a
normative restatement. If the PM wants the history to stop quoting the old rule, that is an editorial choice; it
does not affect the format or the rule.

**Verdict: CLOSED.** The duplicate and the old cap paragraph are gone, section 15 is corrected, and the normative
statements outside 4.1 point to 4.1 and agree with it.

---

## 4. Item 4 — 4.1 to 4.7 in order (CLOSED)

I read 4.1 to 4.7 in order at the tip. The write-and-crash invariant checks are in section 1 above; this section
is the boot/selection and replay read.

### 4a. Crashes

- **`placing` / `placed` / `trial` / `good`:** every record write is to the copy not holding the current record,
  then sync; a cut leaves the old record or the new one (`THINK:344-345`). Each state is either not bootable
  (`placing`; `THINK:171-172`, `:291`) or carries the hash and anchor of the admitted manifest (`placed` /
  `trial` / `good`). No cut leaves a slot live below the base; section 1 covers each old/new pair.
- **`placed` anchor check:** the manifest's anchor must equal the one recorded at `placing` (`THINK:123-124`), so
  a cut cannot pair a new anchor with an old manifest. The `placed` write records the admitted manifest's hash;
  the boot check hashes the slot's manifest against it (`THINK:280-285`, `:290-293`).
- **`good`:** the state, floors and chain are one record write (`THINK:331`); a cut leaves `trial` (old floors,
  slot bootable under the current root) or `good` (new floors, chain advanced). Both are admitted states; the old
  slot's fallback is governed by 4.5's rotation analysis (`THINK:313-318`).
- **Fresh install:** the first record is written after the parts are placed and checked and before the target is
  bootable (`THINK:330`). A cut before the record leaves the target not bootable; a cut during the record leaves
  no record or the complete record. This is the 2d answer; the build stage must make the installer's order match
  it (section 2). At plan level, no crash boots the partial install.
- **Chain repair:** the damaged-chain row trusts the highest proven prefix from the anchor, never below the
  anchor or the base (`THINK:367`). The base is at or below the anchor, so it remains on the chain; the floors are
  kept and admission is off. No slot is booted under a root below the base.
- **No readable record:** no record write; this is the physical-access row (`THINK:368`), scoped away from the
  fresh-install window by 4.5 (`THINK:340-342`).

### 4b. Replay

- **An older, validly signed manifest with the same kernel root** cannot be substituted: the record's hash for
  the slot is checked at select and at boot before anything else (`THINK:280-285`). The boot check deliberately
  does not compare sequences (`THINK:249`, `:252`), so the hash is what ties the slot to the admitted release. A
  different manifest, even one signed under the same root, fails the hash.
- **A replayed record** (a disk snapshot, or restoring both copies) still rolls back floors and the base. That is
  the stated physical-access limit, not a new finding: section 1 says the NeoFS counter stops a remote attacker,
  not someone holding the disk (`THINK:24-26`), and 4.6's no-readable-record row says the same (`THINK:368`;
  decision 3(e)). Within the software model (no disk write access) I found no replay that boots a refused slot or
  rolls a slot back.
- **Booting an older `good` slot** is the designed fallback, not an attack: 4.3 deliberately does not compare
  sequence at boot (`THINK:249`), 4.6's rollback paragraph keeps a slot the record still lists above the base
  (`THINK:375-378`), and the epoch floor keeps a revoked policy from coming back (`THINK:271-273`). The manifest
  hash prevents swapping in a different older manifest.
- **Select-failure demotion** (`THINK:291`) leaves the slot `placing`, which is never bootable; it cannot boot a
  refused slot. If it is treated as a `placing` write, the base invariant holds for the reason in section 1
  (the slot's own anchor is in the minimum).

### 4c. Verdict

**CLOSED.** I found no sequence in the model that boots a slot the admission rules would refuse. The two cases
outside the model are both stated: the disk-snapshot record replay (accepted physical access) and the
degraded-chain proven-prefix row (a disk attacker who can damage the record could delete it; `THINK:367` says
so). The fresh-install window is closed at plan level by 4.5's order and is a named 2b.3 build obligation
(section 2).

---

## 5. Recommendation

All four relay-751 open items are closed. **The plan is cleared for the record-format freeze.**

- The base rule is stated once and is sound over every write, including the abandoned `placing` slot and the
  pending anchor. My relay-751 sequence is blocked at the `placing` write; the legitimate rise still happens.
- The first record is fully specified in one write (slot `good`, manifest hash, anchor, floors, base), and the 2d
  window is answered by making the target bootable only after the first record is synced—acceptable for a plan,
  with the installer-order/incomplete-mark choice and the power-cut tests named as 2b.3's to settle.
- 4.1 has one anchor section, one base rule and one cap; the old accumulated-rotation paragraph is gone; section
  15's false sentence is corrected; the normative statements outside 4.1 point to 4.1 and agree with it.
- 4.1 to 4.7 contain no crash or replay sequence (within the stated physical-access model) that boots a refused
  slot or rolls a slot back.

The freeze itself stays where the plan puts it: after 2b.1a passes, not at 2b.1 (`THINK:224-225`, `:491-493`).
Two build-stage obligations are named, not open plan items:

- **2b.3** must settle the installer's write order and the incomplete-mark/reorder choice, with the power-cut
  tests at every step (`THINK:333-342`; section 2 above).
- **2b.1** must include the cases section 17 lists: `base_does_not_rise_above_the_slot_being_placed`, the rising
  case, an abandoned `placing` slot, a pending anchor, and the invariant checked after every write in the
  power-cut model (`THINK:720-725`).

No code, QEMU or gate work: docs-only.
