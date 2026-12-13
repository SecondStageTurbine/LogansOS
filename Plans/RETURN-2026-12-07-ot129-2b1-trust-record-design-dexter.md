<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 783 — OT-129 rung 2b.1, the `NEOTRUST1` trust record, design read (Dexter)

**MODEL:** DeepSeek (Dexter), high. Docs-only design read: no QEMU, no close-gate run, no disk reclaim.

- **Record reviewed:** `claude/ot129-pq-2b-1` @ `961739ae6`, range `aa1c45efd..961739ae6` (four commits,
  +2013/-5). The code is `userland/signed-manifest-core/src/trust.rs` (806 lines) and
  `tools/signed-manifest-tests/src/trust.rs` (960 lines); the layout and worked example are
  `docs/THINK-2026-12-07-ot129-2b1-trust-record.md` (128 lines) on the same branch.
- **Plan:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `84da3c94f` — the plan this seat cleared in relay 758. Section 4 is the anti-rollback state; section 7
  is the rung table; section 8 is the prior art.
- **Seat's account:** `Plans/RETURN-2026-12-07-seat-q-pq-2b-1-trust-record.md` @ `961739ae6`.
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`; the task is the RELAY 783
  queue line. (The dispatch file still carries relays 576-578, as it did for relay 751; the queue line
  is the task text.)
- **Prior read:** `Plans/RETURN-2026-12-07-ot129-2b-plan-final-dexter.md` (relay 751). Its sequence is
  now the test `base_does_not_rise_above_the_slot_being_placed`
  (`tools/signed-manifest-tests/src/trust.rs:464-475`).
- **RETURN branch:** `deepseek/ot129-2b1-trust-record-design-dexter`, based on `origin/main` @
  `4ffb547fc2d4f5fd4c3622c09b749886534d4ea7`. This file is the only change.
- **Run:** `cargo test -p signed-manifest-tests` in a detached worktree at `961739ae6`:
  **48 passed, 0 failed** (39.24 s). The crate still builds for the kernel target with the verifier
  (`tools/pq-probe`, serial flag) as the seat reports. This is not the close-gate; the branch is stacked
  and host-only.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused). Fell back to `git show`,
  grep and read; not a blocker.

## Verdict

| # | Check | Verdict |
|---|---|---|
| 1 | Each of the eight choices against the plan | **Six accepted; one accepted with a plan-text change (choice 1); one open as a plan departure (choice 2).** Choice 1 is a safe narrowing, but rule 6 is not a plan invariant and the plan's named test is stale. Choice 2 drops plan 4.5's "a rotation with no release is stored as pending". Choice 3 is a necessary argument, not a departure; choices 4 to 8 are safe or consistent. |
| 2 | The eight rules are the plan's invariants; every transition preserves them; relay-751 sequence | **PARTIAL.** Rules 1-5 and 8 are the plan's rules. Rule 6 is choice 1's stronger invariant, not in the plan; rule 7 is choice 2's narrowing and contradicts plan 4.5. Every transition does call `check`, and every `Record` value satisfies the implemented eight. Relay-751's sequence passes for the right reason; the mutation control fails six tests. The "no good slot" negative is ambiguous with rule 5. |
| 3 | Two-copy selection and the power-cut model | **ACCEPT with a scope limit.** For a write after a record exists, the model leaves the old or the new record, never a mix; the first write may leave neither, which is the plan's "no readable record" row. 512-byte subsets cover reordered whole-block writes, not intra-sector tears, a lying sync, or a prior write landing late. The checksum covers a torn sector in the copy being written; the old copy's stability is the store's barrier (2b.1a). A store writer can make the selection prefer an older copy (copy the older record over the newer, or reseal it with a higher generation); that is the plan's accepted disk-attacker limit, not something the format prevents. |
| 4 | Nothing in the format prevents the later stages | **ACCEPT.** The slot carries the manifest SHA-512, state, anchor/root versions and sequence; `decode_region`/`select` take two regions; the store can be a NeoFS object or a sealed region; the boot check has the hash and the chain it needs. One minor: a live slot's manifest hash is not required nonzero by `check`, but the boot check's compare refuses a zero hash (safe). |
| 5 | What is stated as not done, and whether it must precede the freeze | **Store's pure rule: must precede the freeze** (the plan freezes at 2b.1a, and 2b.1a depends on 2b.1's pure rule); it does not change the bytes. **Prior-art read: should precede the freeze or be explicitly waived**; it is a plan gate (section 8), not a byte-layout blocker. The seat's 403 is not universal — this session fetched the AVB README (HTTP 200), so the read is routeable. |

**Overall: the byte layout is sound; the format can be frozen at 2b.1a once that rung's store pure rule
passes, provided the PM dispositions choice 2 (implement or amend 4.5), records choice 1 as rule 6 and
retires the stale section-16 test name, and does or waives the prior-art read. None of these needs a byte
change; the layout itself is cleared for 2b.1a.**

---

## 1. The eight choices

The seat lists them at `Plans/RETURN-2026-12-07-seat-q-pq-2b-1-trust-record.md:65-89`. I give each a
disposition, the plan reference, and the class: **safe narrowing**, **departure** (changes what the plan
guarantees), or **gap**.

### 1.1 Choice 1 — `placing` refused unless the other slot is good (`NoGoodSlot`) — **ACCEPT, with a plan-text change**

`trust.rs:462-464` refuses when `!self.slot(slot.other()).is_good()`; the test is
`placing_refuses_an_anchor_below_the_base_and_a_last_good_slot`
(`tests.rs:537-554`). The record therefore always has at least one good slot (rule 6,
`trust.rs:423-424`).

- **Class: safe narrowing.** It refuses a write that would clear the only bootable slot. It does not
  weaken any plan guarantee; it strengthens the state invariant. The update path still works: the normal
  update goes into the slot that is not the good fallback (plan 4.5), and the fresh-install case has one
  good slot plus one empty slot, so `placing` into the empty slot is allowed
  (`tests.rs:550-553`).
- **The plan does not state rule 6.** Plan 4.1's base rule (the invariant at 4.1 and the step at
  "The base rule") never says a record must have a good slot; 4.6 only says "the other slot, *if* it is
  good". The layout note's rule 6 (`THINK-2b1:114`) is the seat's addition. The plan should state it, or
  the PM should reverse choice 1 and accept records with no good slot; the code would then have to relax
  `check` and the `placing` refusal.
- **The stale named test.** Section 16 (`THINK-2b:685-688`) named
  `base_stays_when_no_live_slot_remains`. The seat is right that it has no case, but the cause is not
  only choice 1: section 17's rewritten base rule puts the slot being placed into the minimum
  (`THINK-2b:142`), so there is no "no live slot" special case at `placing` even without choice 1. The
  plan should retire or rename the section-16 name; the replacement is
  `base_does_not_rise_above_the_slot_being_placed`, which is my relay-751 sequence. This is a
  documentation correction, not a format change.

### 1.2 Choice 2 — pending rotations written only by `placed`, cleared by `placing` — **OPEN: a departure from plan 4.5**

`placing` clears `pending` (`trust.rs:467`); `placed` is the only writer
(`trust.rs:505-506`); `good` appends pending to the chain (`trust.rs:564`). The record's rule 7
(`trust.rs:391`, `:424`) allows pending only while a slot is `placed` or `trial`.

- **Class: departure that changes what the plan guarantees, and a gap against a stated plan sentence.**
  Plan 4.5 says, in terms: "**A rotation with no release** is stored as pending and has no effect until a
  release under it is marked good" (`THINK-2b:319`). The implementation has no state change that can
  store a rotation without a release: the only pending writer requires a `placing` slot and an
  `Admitted` release. A root-only update carrying a rotation is therefore refused (or never
  representable), not stored. That is conservative — the device stays as it was — but it is not what the
  plan says.
- **Concrete sequence.** A device with both slots `good` (A running, B fallback) receives a root-only
  update carrying rotation R(n→n+1), no release. Plan 4.5 stores R pending; the device keeps booting A
  under the current root. The code has no call that can put R into `pending` without a `placing` +
  `placed` of a release; `placing` clears pending, and `placed` needs a release whose sequence is above
  `good_sequence`. The rotation is either refused by the caller or dropped. If the caller tries to use
  `placing`/`placed` with a dummy release, that is a different (and sequence-checked) operation.
- **Disposition.** Either (a) add one state change, e.g. `stage_rotation(rotation)` that appends to
  `pending`, and relax rule 7 to allow pending with no placed/trial slot (or to allow it while a good
  slot exists), with the plan's "no effect until a release under it is marked good" semantics; or
  (b) amend plan 4.5 to say a rotation is accepted only with a release and a rotation-only update is
  refused. Do not freeze the *plan's guarantee* with the sentence still saying the opposite.
- **Does it block the byte freeze?** The bytes already have `p` and the pending list
  (`THINK-2b1:25`, `:31`, `:38`), so the layout can represent it. Adding the state change changes the
  API/invariant, not the layout. The byte format can be frozen with this open, but the plan's guarantee
  is not met until (a) or (b). I would not call this a format blocker; I would call it an open design
  item the PM must disposition before the plan is used by 2b.2.

### 1.3 Choice 3 — `good` only from `trial`, and takes the manifest's policy epoch as an argument — **ACCEPT**

`good` matches `Slot::Live { state: Trial, .. }` (`trust.rs:546-553`), refuses an epoch below the old
floor (`:554-556`), sets the slot good, raises `good_sequence` and the epoch, appends pending to the
chain, and refuses an epoch below the new chain tip's own epoch (`:557-567`). The plan's update order is
`placing` → `placed` → S13 selects (`trial`) → on "boot good", `good`, the floors and the chain in one
write (`THINK-2b:331`); `first` creates the fresh-install good slot directly
(`trust.rs:262-299`), so the lifecycle is not lost.

- **Class: not a departure; a necessary argument.** Plan 4.1's slot table keeps no per-slot epoch
  (`THINK-2b:95`), and 4.5 says the floors rise to the manifest's epoch at mark good
  (`THINK-2b:306`). The only way to do that is to pass the epoch from the signed manifest. The record
  cannot verify it is the manifest's value; the floor is "provenance only" (plan 4.1's table), and the
  kernel worker is the one writer (4.2). The lower-bound checks it *can* make are the two it makes. The
  plan should say the epoch is an argument from the signed manifest, not a record field.
- **Not a narrowing that loses a plan case.** The only direct-to-good path is the fresh install, and it
  uses `first`; every update path has `trial`. Accept.

### 1.4 Choice 4 — `placed` repeats two admission checks — **ACCEPT**

`placed` checks the sequence is above `good_sequence` (`trust.rs:497-499`) and the release's root is
reached by the chain and the given rotations (`:500-517`), then calls `next.checked()` (`:522`).

- **Class: safe strengthening.** These are redundant with `check` rule 5, but they give a specific
  refusal instead of a generic `Inconsistent`, and they keep rule 5 true whatever the caller checked.
  The checks do not replace admission: product/platform, expiry, the exact root used and the artifact
  read-back are 2b.2/2b.4's. The plan says `placed` records the manifest hash and the rest
  (`THINK-2b:331`); nothing there forbids the extra checks.
- **Note, not an open item.** `placed` allows `release.root_version <= pending_tip` rather than
  `== pending_tip`; a slot under an older root on the chain is the fallback case the plan keeps after a
  rotation (`THINK-2b:313-318`), and the boot check uses the signed manifest, not this field
  (`THINK-2b:286-289`). The caller (admission) must set `root_version` to the root it used. Accept.

### 1.5 Choice 5 — `placing` cannot check that an anchor above the chain is reached — **ACCEPT**

`placing` only checks `anchor_version != 0` and not below the base (`trust.rs:458-460`); it does not
check the anchor is on the chain or the pending rotations. The rotations arrive at `placed`, and the
plan's "A pending anchor" paragraph says the base cannot rise to a root that is not on the chain yet
(`THINK-2b:175-177`). Admission checks reachability before `placing` (plan 4.1, "The anchor version of a
slot", checked at admission).

- **Class: consistent with the plan, not a gap in the record's own rules.** A `placing` slot with an
  unreachable anchor is a valid record and holds the base down until the next `placing`, which is the
  conservative behavior plan 4.1 describes. It is never bootable. The record cannot do better without
  the rotations, which are a `placed` argument. Accept.

### 1.6 Choice 6 — rules 5 to 8 checked when a copy is read, not only when written — **ACCEPT**

`decode` calls `checked()` (`trust.rs:661`), so `decode_region`/`select` treat a copy that breaks a rule
as unreadable. The layout note says exactly this: "A copy that breaks one is not a record. With both
copies unreadable the device is in the plan's 'no readable record' row (4.6)" (`THINK-2b1:118-119`).

- **Class: consistent with the plan.** It also means an attacker who can write the store can force the
  "no readable record" row by resealing both copies with a rule break; that is the same disk-attacker
  class as deleting the record, which plan 4.6 accepts (last row). The kernel-private store is 2b.1a.
  Accept.

### 1.7 Choice 7 — format details (10-byte magic, two slots with count, SHA-512 checksum, region per copy, equal generations take A) — **ACCEPT**

The layout note has the magic and counts (`THINK-2b1:17`, `:23-25`); the checksum is SHA-512
(`:32`); the regions are 171,011 bytes each (`:50-51`); equal generations take A
(`trust.rs:773-780`).

- **Class: safe format choices.** The plan does not state them, but none changes a guarantee. SHA-512
  is already linked; the checksum is explicitly not a security boundary (`THINK-2b1:53-55`); a correct
  writer never produces equal generations, so the tie-break is only for a malformed/attacked store. The
  region size is the largest record, which is what a store must hold (two copies, 342,022 bytes). Accept.
- **One minor hardening, not an open item:** the layout note says a live slot has "none of the two
  versions or the sequence" zero (`THINK-2b1:48`), but `decode_slot` does not require the manifest hash
  nonzero (`trust.rs:718-724`). A zero hash is refused by the boot check's comparison (`4.4`), so it is
  safe; add the check only if "every field" is meant literally.

### 1.8 Choice 8 — a module of `signed-manifest-core`, not a new crate — **ACCEPT**

`userland/signed-manifest-core/src/lib.rs` adds `pub mod trust;` (one line in the diff); the crate has no
new dependency (the module uses `sha2`, which is already a dependency). Plan 4.3 puts
`verify_bootable` in the same crate, and 2b.2's admission function needs the record.

- **Class: consistent with the plan.** No new crate, no new dependency, no image change. The crypto
  inventory test is unchanged and passes (the seat's RETURN; the test run above). Accept.

---

## 2. The eight rules

`Record::check` is `trust.rs:393-430`; the layout note lists the same eight at `THINK-2b1:103-119`.
`first`, `placing`, `placed`, `trial`, `good` and `decode` all end in `checked()`
(`trust.rs:298`, `:480`, `:522`, `:539`, `:568`, `:661`), so every `Record` value satisfies them; the
fields are private and there is no other constructor.

| Rule | In the plan? | Enforced by | Preserved by every transition? |
|---|---|---|---|
| 1. generation >= 1 | Format rule; plan 4.1 calls generation "not a security boundary" | `check` `:394`; `first` = 1; `next` checked_add `:438-442` | Yes. |
| 2. *c* + *p* <= 8 | Yes: plan 4.1 "The cap" (`THINK-2b:185-198`) | `check` `:394`; `placed` `:500-504`; `placing` clears pending `:467`; `good` appends `:564` | Yes. |
| 3. base is a root object; each rotation one version above the one before | Yes: plan 4.1 "The root chain" (`THINK-2b:91`, `:102-104`) | `versions` `:349-374`; `placing` slices the chain object and drops through it `:474-479` | Yes. |
| 4. no non-empty slot's anchor is below the base | Yes: plan 4.1 "The base rule", the invariant (`THINK-2b:135-136`) | `check` `:399-404`; `placing` sets the base to the minimum anchor `:468-479`; `placed`/`trial`/`good` do not change an anchor | Yes. |
| 5. a live slot's anchor <= its admitted root; the root is on the chain (good) or reached by chain + pending (placed/trial); sequence <= good_sequence iff good | Yes: plan 4.1/4.6 (`THINK-2b:120-131`, `:362-366`) | `check` `:405-421`; `placed` `:513-517`; `good` raises good_sequence `:562` | Yes. |
| 6. at least one slot is good | **No.** It is choice 1, not a plan invariant; the plan's 4.6 only says "the other slot, *if* it is good" (`THINK-2b:370`) | `check` `:423-424`; `placing` refuses unless the other is good `:462-464` | Yes, by construction. |
| 7. pending only while a slot is placed or trial | **No.** It is choice 2's narrowing, and it contradicts plan 4.5's rotation-only sentence (`THINK-2b:319`) | `check` `:424`; `placing` clears pending; `placed` sets it with a placed slot; `good` clears it | Yes, but it excludes the plan's rotation-only case. |
| 8. epoch floor >= chain tip's own epoch | Yes: plan 4.1 says the floor's one signed lower bound is the current root's own epoch (`THINK-2b:93`) | `check` `:425`; `first` `:273-275`; `good` after appending `:565-567`; `placing` re-checks after a base change | Yes. |

**The task's premise needs one correction:** the eight are not all "the plan's invariants". Rules 1-5
and 8 are; rule 6 is a stronger implementation invariant from choice 1; rule 7 is an implementation
narrowing from choice 2 and is the one that conflicts with plan 4.5. That is not a defect in the code —
the code is consistent with its own choices — but the plan and the layout note should say which rules are
the plan's and which are the rung's choices, or a later reader will treat rule 7 as a plan requirement.

**Relay-751's sequence passes for the right reason.** `a5_b3()` gives A good at anchor 5, B good at
anchor 3, base 3, chain rotations 4 and 5 (`tests.rs:135-144`). The plan's sequence was: update B at
anchor 3; under the old rule the minimum over the *remaining* slots is 5, so the base rises to 5 and B is
live below it. Under the new rule `placing` records B's incoming 3 and takes the minimum over all
non-empty slots, B included: min(5, 3) = 3, so the base stays 3. The test
`base_does_not_rise_above_the_slot_being_placed` (`tests.rs:464-475`) asserts base 3, chain length 2,
the placed B anchor 3, and `base_holder` B. The mutation control (minimum over the other slot only) fails
six tests including this one and `base_rises_only_to_lowest_live_anchor_on_chain`
(seat's RETURN:62). That is the right reason: the test fails when the bug is reintroduced, not because it
asserts a constant.

**One test-quality note.** The "no good slot" negative in `a_record_that_breaks_a_rule_is_not_read`
(`tests.rs:332`) changes slot A from `good` to `trial` while A's sequence is 5 and `good_sequence` is 5.
That also breaks rule 5's "a non-good slot is above good_sequence" (`trust.rs:418`), so it does not
isolate rule 6. A rule-6-only record would have both slots `placed` with sequences above
`good_sequence`, no pending; the code would refuse it at `:423-424`. This is test evidence, not a code
defect; add the isolated case if the plan wants one negative per rule.

---

## 3. Two-copy selection and the power-cut model

**What the model does.** The store is two `MAX_LEN` regions (`tests.rs:792-823`). For each of 14 writes
(the fresh install, three updates, an abandoned `placing`, the base rising twice), `write_with_cuts`
encodes the new record, writes whole 512-byte blocks of that image to the copy `select` says is not
current, and checks every prefix, every suffix, every-block-but-one (a sample) and 60 seeded random
subsets (`tests.rs:840-893`; the floor is 2,000 cuts at `:938-940`). It asserts the reader sees the old
record or the new one, never a mix; after a partial cut it asserts the next write goes to the torn copy.
The selection it calls is the crate's `select` (`:804-806`), and the image is the crate's `encode`, so
the model and the crate are the same code path.

**Does it hold?** For a write after a record exists, yes: the target copy is the one not holding the
current record; the current copy is untouched; a target that is not byte-for-byte the new image fails
the checksum (or decodes to the old generation), so the current copy wins. The test's `whole` check is
by bytes, not by "every block landed", which is correct: a block that did not "land" may already hold
the new byte, and the record on disk is still whole (`tests.rs:849-851`). The control
`the_power_cut_model_can_see_a_mixed_copy` (`:943-959`) splices two records and shows the checksum is
what refuses the mix.

**The "never neither" qualification.** The first write has `old = None`. A cut there can leave the target
copy untorn-but-not-whole and the other copy empty; `select` returns `None`. The test's `check` allows
this (`read == old`, i.e. `None`, at `:858`), and the plan's "no readable record" row covers it
(`THINK-2b:368`). So the precise property is: **after the first record exists, a cut leaves the old or
the new record, never a mix and never neither; the first write can leave neither, and the plan says what
that means.** If the task's "never neither" is meant to include the first write, that is false and the
plan's 4.5 order (make the target bootable only after the first record is synced) is what covers it, not
the format.

**Does 512-byte block subsets cover a real device?** It covers:

- **reordered writes of whole blocks** — any subset of blocks, in any order, is tested (prefix, suffix,
  one-missing, random); a real device may commit blocks in any order;
- **a lost flush that leaves some or none of the blocks** — the subset with no blocks landed is tested
  (`n = 0`), and any subset is tested.

It does **not** cover:

- **a torn sector** — the model takes a 512-byte sector as atomic (`trust.rs` test comment and the seat's
  RETURN:55-56). The checksum makes a torn sector in the copy being written unreadable, so the old copy
  wins; that is a consequence of the checksum, not of the 512-byte model. A torn sector in the *current*
  copy is outside the write model (the current copy is not written), and a torn sector that still
  produces a valid checksum is the checksum's collision bound, not a design case.
- **a sync that lies / a lost flush across writes** — the model assumes a block that "landed" is durable
  and that the previous write's blocks do not land later. If a previous write's block lands after the
  current write, it can corrupt the current or old copy; the format's two-copy argument relies on the
  store honoring the write/sync barrier. The seat says this explicitly (RETURN:55-56: "a sync that
  lies"), and the plan's 4.5 write rule assumes it (`THINK-2b:344`).
- **the store's object commit** — the model is two flat regions, not NeoFS's object metadata/superblock
  commit. The plan leaves two objects vs one object with two halves to 2b.1a (`THINK-2b1:127-128`), and
  NeoFS's own commit logic has its own power-cut tests (`THINK-2b:37`). The format-level model cannot
  substitute for the store-level one.

**Conclusion for (3):** the format is correct for a store that gives whole-sector-or-torn, honest-sync,
ordered-write semantics, and the checksum closes the torn-sector-in-the-written-copy case. The 512-byte
model is a good test of the format, not a proof about the device. 2b.1a must test the barrier and the
store's actual commit, including a prior write landing late, or the format's old/new claim is conditional.

**Can an attacker who can write the store make the selection prefer an older copy?** Yes. `select` takes
the readable copy with the higher generation (`trust.rs:770-781`); the generation is a plain field and
the checksum is not a MAC (`THINK-2b1:53-55`). Two concrete ways:

1. **Copy the older record over the newer copy.** Both copies then hold the older record (equal
   generation); `select` returns A, which is the older record. No reseal needed.
2. **Reseal the older record with a higher generation.** Flip the generation field, recompute the SHA-512
   (anyone can), and write it to either copy; `select` prefers it.

This is the plan's accepted limit: section 1 says the anti-rollback state "stops a remote attacker, not
someone holding the disk", and 4.6's last row says someone with the disk can delete the record; decision
3(e) accepts it. The mitigation is the kernel-private store (2b.1a), not the format. The boot check's
signed-manifest hash compare (4.4) does not help against a store writer who can replace the record and the
slot's manifest together; it helps against a *replayed slot manifest* when the record is not writable.
The format should not be frozen with a claim that `select` is rollback-resistant to a store writer.

---

## 4. Does anything prevent the later stages?

**Kernel-private store (2b.1a).** The format has no path, object id or filesystem assumption. `encode`
returns a byte vector; `decode_region` takes a slice; `select` takes two slices
(`trust.rs:571-594`, `:600-610`, `:770-781`). A store can keep the record as a NeoFS object, two objects,
or one object with two halves; `MAX_LEN` is 171,011 per copy and two copies need 342,022
(`trust.rs:83`, `THINK-2b1:50-51`). Nothing in the format names or constrains the store. **No obstacle.**

**Boot check reading the signed manifest and comparing the hash (2b.2/4.3/4.4).** The slot carries the
state, anchor version, admitted root version, sequence and the 64-byte manifest SHA-512
(`THINK-2b1:36-44`; `trust.rs:698-733`). `verify_bootable`'s inputs include the record's SHA-512 and the
running kernel's compiled anchor (`THINK-2b:257-265`); the function hashes the manifest object and
refuses a mismatch before anything else, and the record's own anchor copy is only for the base rule
(`THINK-2b:286-289`). The chain is stored as signed root/rotation envelopes, which `advance_all` can
re-verify (`trust.rs:232-253`; plan 4.1's table). **No obstacle.**
- The `placing` state has a zero hash and is not bootable; the boot check must skip it. The state field
  makes that possible; the plan says a `placing` slot is never bootable (`THINK-2b:291`).
- The live-slot hash is not required nonzero by `check` (see 1.7); a zero hash is refused by the boot
  check's compare, so it is a liveness/format-hardening note, not a boot-check obstacle.

**One subtlety that is not a format blocker:** the record's slot `root_version` is the value the caller
says the release was admitted under (`trust.rs:166-167`, `:513-517`); the boot check uses the signed
manifest and the current/pending root, not this field (`THINK-2b:286-289`). The format can hold the value,
and 2b.2's admission function must set it to the root it actually used. The record's `check` only bounds
it by the reachable tip and the anchor, which is enough for the base rule; it is not a trust authority.

---

## 5. What is stated as not done, and whether it must precede the freeze

### 5.1 The store's pure rule — **must precede the freeze**

The seat says plan 4.2 puts the pure rule's host test in 2b.1 "beside `store_check`", but defers it to
2b.1a because its shape depends on how NeoFS names the record's object (RETURN:93-95). Plan 4.2 says the
rule's pure decision is host-tested in 2b.1, and 2b.1a's dependency is "2b.1's pure rule"
(`THINK-2b:222-225`, `:473`). The plan freezes the format only when 2b.1a passes its per-syscall negative
tests (`THINK-2b:491-492`), so the pure rule is a precondition of the freeze by the plan's own order.

- **It does not change the record's bytes**, so it is not a layout question; it is the security claim
  ("only the kernel can write this") that the format's threat model relies on. The record's checksum is
  explicitly not a security boundary (`THINK-2b1:53-55`).
- **The deferral is acceptable only if the PM re-baselines the rung boundary:** 2b.1a starts with the pure
  rule and its host test, then the mechanism, then the QEMU negatives. If the PM wants 2b.1 as written,
  the pure rule is missing from the rung. Either way, it must be done and green before the freeze; the
  seat's "I will write it there, with its host test, before the mechanism" (RETURN:95) is the right
  sequence if that is the accepted boundary.

### 5.2 The prior-art read — **should precede the freeze, or be explicitly waived**

Plan section 8 says two designs "2b.1 and 2b.4 need before they are dispatched": Android Verified Boot's
rollback index (when it advances relative to a successful boot) and a TPM NV counter
(`THINK-2b:504-512`). The seat could not read AVB at source: `android.googlesource.com` returned 403 at
the proxy (RETURN:96-100). I did not complete the read either, but the host is not universally blocked:
[the AVB README](https://android.googlesource.com/platform/external/avb/+/android-8.0.0_r33/README.md)
returned HTTP 200 from this session, so the read is routeable to a seat with web access.

- **It is not a byte-layout blocker.** The record already has the generation, the floors, the states and
  the chain; AVB's timing question is about *when* the floor advances, which plan 4.5 already decides
  ("at mark good") and the record's state machine encodes. A prior-art read is unlikely to add a field.
- **It is a plan gate.** Section 8 says it is needed before 2b.1, and the freeze is after 2b.1a. If the
  PM wants the plan's own gate honored, do the read or record an explicit waiver before the freeze. The
  concrete next step: a seat with web access reads AVB's "Updating Stored Rollback Indexes" and the TPM
  NV counter's monotonicity/ownership, compares with 4.5/4.6, and records the result in the plan; if it
  confirms the mark-good choice, freeze; if not, amend 4.5 before 2b.2.

### 5.3 The close-gate and "no image links this" — **not freeze blockers**

The branch is stacked on rung 2a's branches and landing mode holds; the seat ran the test crate, clippy on
the two crates, `cargo fmt`, and the kernel-target build, not the full workspace tests or QEMU
(RETURN:101-105). The module is host-only and nothing calls it; the kill-switch applies from 2b.2/2b.3.
This is the right scope for 2b.1; the 2b.1a gate is the first kernel gate and will carry the QEMU
negatives. Accept as stated.

---

## 6. Recommendation to the PM

1. **Accept the byte layout for 2b.1a.** It matches the plan's base rule, and the 48-test host run passes;
   the relay-751 sequence is a real regression test.
2. **Record choice 1 as rule 6** in the plan and in the layout note, and retire the section-16
   `base_stays_when_no_live_slot_remains` name (it is stale under section 17's rule, not only under
   choice 1).
3. **Disposition choice 2 before 2b.2:** either add the rotation-only `stage_rotation` state change and
   relax rule 7, or amend plan 4.5 to refuse a rotation without a release. It does not change the bytes,
   so it does not have to block the layout freeze, but the plan's sentence must stop saying the
   opposite.
4. **Accept choice 3** and say in the plan that the epoch is an argument from the signed manifest (the
   record has no per-slot epoch and the floor is provenance only).
5. **Accept choices 4-8** with the notes above; add the nonzero-hash check only if "every field" is
   literal.
6. **Do the store's pure rule before the freeze** (2b.1a, per the plan's order), and **do or explicitly
   waive the AVB/TPM NV prior-art read** before the freeze. The format is otherwise ready; the power-cut
   claim should be scoped to the store's barrier, and 2b.1a should test a prior write landing late and a
   torn sector, not only the 512-byte subset model.
7. **Do not claim `select` resists a store writer.** It does not; the plan's disk-attacker limit and
   2b.1a's kernel-private store are the answer.
