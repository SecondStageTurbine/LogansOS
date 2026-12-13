<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.1, the `NEOTRUST1` record, host only (Seat Q)

Branch `claude/ot129-pq-2b-1`, stacked on `claude/ot129-pq-2b-0` @ `aa1c45efd`. Branch-only under landing mode: no
PR, no CI run. The plan is `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think`
(section 4, and the "what this adds to the build" lines of sections 14 to 17). The layout and its worked example
are `docs/THINK-2026-12-07-ot129-2b1-trust-record.md` on this branch.

## What is built

`userland/signed-manifest-core/src/trust.rs`, a new module of the existing crate (no new crate, no new
dependency; the crypto inventory test is unchanged and passes):

- **The format**: `Record::encode`, `Record::decode`, `Record::decode_region`. One encoding per record.
- **The record's own rules**: `Record::check`, eight rules, run at the end of every decode and every change. The
  base rule's invariant is rule 4. A `Record` value can't be made any other way, so every one satisfies them.
- **The state changes**: `Record::first`, `placing`, `placed`, `trial`, `good`. Each returns a new record with the
  next generation, or a `Refusal` naming the rule.
- **The base rule** is inside `placing`, as one function over the whole record (plan 4.1, steps 1 to 4).
- **Two copies**: `select` picks the readable copy with the higher generation and names the copy to write next.
- **Step rules**: `check_step(old, new)`: the generation rises by one, no floor falls, and the base is the old
  base or a root from the old chain. The writer runs it before every write.

It checks **no signature**. The chain is read for layout and version numbers only; it is re-verified from the
compiled anchor at boot (rung 2b.2 and later).

## Tests: 26 new, `tools/signed-manifest-tests/src/trust.rs`

`cargo test -p signed-manifest-tests`: 48 passed (22 before). Clippy `-D warnings` clean on both crates. The crate
still builds for the kernel target with the verifier (`tools/pq-probe`, serial flag).

| Area | Tests |
|---|---|
| Byte oracle | `hand_laid_record_matches_the_encoder_and_the_decoder` (the layout note's example, written out by hand, checksum from `sha2` directly); `the_sizes_are_the_plans` |
| One encoding | `any_altered_byte_is_refused` (every byte of the header and slots, a sample of the rest, a byte more, a byte less); `the_layout_has_one_encoding` (15 resealed negatives, and an unknown version) |
| The record's rules | `a_record_that_breaks_a_rule_is_not_read`: twelve resealed records across rules 1 and 3 to 8, with a control for the epoch rule. Rule 2 (the cap) is refused earlier, as a count the length does not match |
| The fixtures are real | `the_chain_fixture_verifies_and_a_rotation_starts_with_a_root_object`: the twelve-root chain verifies with rung 2a's verifier, and the first half of a rotation is a root object a kernel can anchor on (which is what the base becomes when it rises) |
| First record | `the_first_record_is_one_good_slot_on_its_own_root` |
| Base rule, the plan's named cases | `anchor_cleared_on_placing`; `base_does_not_rise_above_the_slot_being_placed` (relay 751's sequence); `base_rises_only_to_lowest_live_anchor_on_chain`; `an_abandoned_placing_slot_holds_the_base_until_it_is_placed_again`; `a_pending_anchor_does_not_move_the_base_until_it_is_on_the_chain`; `placed_needs_the_anchor_recorded_at_placing` |
| Refusals | `placing_refuses_an_anchor_below_the_base_and_a_last_good_slot`; `placed_refuses_what_admission_refuses`; `placed_refuses_an_anchor_above_the_root_it_was_admitted_under`; `trial_and_good_follow_in_order`; `good_refuses_an_epoch_below_the_floor_or_below_the_new_root`; `the_generation_cannot_wrap` |
| Floors | `the_floors_and_the_chain_move_at_good_and_not_before` |
| Cap | `cap_refuses_ninth_rotation_under_a_pinned_base` (names slot A as the holder, then shows the way out); `cap_refuses_one_update_with_nine_rotations` |
| Step rules | `check_step_refuses_what_no_change_may_do` |
| Two copies | `select_takes_the_newer_readable_copy_and_writes_the_other` |
| Power cut | `a_power_cut_at_any_write_leaves_the_old_record_or_the_new_one`; `the_power_cut_model_can_see_a_mixed_copy` |

Every change in every test goes through a helper that also runs `check_step`, `check`, and an encode/decode round
trip on the result.

**The power-cut model.** Two regions of 171,011 bytes. Fourteen writes: a fresh install, an update with two
rotations, an update where the base rises, an abandoned `placing`, and another update. For each write the model
cuts the power with: the first *n* 512-byte blocks landed, for every *n*; the last *n* landed, for every *n*; every
block but one (a sample of 40); and 60 seeded random subsets. After each cut it reads both copies and requires the
old record exactly, or the new one when every byte is in place, and that the next write goes to the torn copy. It
fails if fewer than 2,000 cuts ran. **What it does not model:** a block that is itself half written (a sector is
taken as atomic), a sync that lies, or bytes outside the record's two regions.

**Two mutation controls, run and then reverted.**

| Mutation | Tests that failed |
|---|---|
| The minimum in `placing` taken over the other slot only (the rule relay 751 rejected) | 6, among them `base_does_not_rise_above_the_slot_being_placed` and `base_rises_only_to_lowest_live_anchor_on_chain` |
| The checksum not checked | 4: the power-cut test, its control, `select…` and `any_altered_byte_is_refused` |

## Choices I made that the plan does not state. Each is for the reviewer to accept or reverse

1. **`placing` is refused unless the other slot is good** (`Refusal::NoGoodSlot`). Without it a `placing` write
   could clear the only slot the device can boot. So rule 6 (at least one good slot) holds of every record.
   Consequence: the plan's named test `base_stays_when_no_live_slot_remains` (section 16) has no case left to
   test: the slot being placed is in the minimum (section 17), and the other slot is good. I wrote the refusal's
   test in its place.
2. **Pending rotations are written only by `placed` and cleared by `placing`.** Plan 4.5 says "a rotation with no
   release is stored as pending". Nothing here stores one: with two slots, pending rotations belong to the one
   update in flight, and an update must bring the rotations that reach its root anyway. If a rotation must be
   storable on its own, that is one more state change, and rule 7 changes.
3. **`good` is only reached from `trial`**, and takes the manifest's policy epoch as an argument (the record does
   not keep a slot's epoch; plan 4.1's table lists none). It refuses an epoch below the floor, and one below the
   new chain tip's own epoch.
4. **`placed` repeats two of admission's checks**: the sequence is above `good_sequence`, and the root the release
   was admitted under is reached by the chain and the rotations given. They are cheap, and they keep rule 5 true of
   every record whatever the caller checked.
5. **`placing` cannot check that an anchor above the chain is reached**: the rotations arrive at `placed`.
   Admission checks it (plan 4.1). If `placed` never comes, the slot stays `placing` and holds the base down.
6. **Rules 5 to 8 are checked when a copy is read**, not only when it is written. A copy that breaks one is
   unreadable, which is the plan's "no readable record" row if both do.
7. **Format details**: a 10-byte magic; exactly two slots, with the count stored; SHA-512 as the checksum (the
   crate already links it); a region per copy of the largest record's size; equal generations take copy A.
8. **The code is a module of `signed-manifest-core`**, not a new crate. Rung 2b.2's admission function and
   `verify_bootable` go in the same crate by the plan, and they need the record.

## Not done, and why

- **The kernel-private store's pure rule** (plan 4.2 puts its host test in 2b.1, "beside `store_check`"). It is
  kernel code whose shape depends on how NeoFS names the record's object, which is the unknown rung 2b.1a opens
  with. I will write it there, with its host test, before the mechanism.
- **The prior-art reads the plan's section 8 asks for before 2b.1**: Android Verified Boot's rollback index, and a
  TPM NV counter. I could not read AVB at source: `android.googlesource.com` is refused by this session's network
  rules (HTTP 403 at the proxy on `git clone`). I have not read it another way and claim nothing from it. No code
  is borrowed in this rung. If the read is wanted before the format freezes at 2b.1a, it needs a seat that can
  reach that host.
- **The close-gate.** This branch is stacked on rung 2a's branches, which are not rebased onto `main` while
  landing mode holds. Run so far: the test crate, clippy on the two crates, `cargo fmt`, and the kernel-target
  build. Not run: the full workspace tests, any QEMU scenario.
- **No image links this yet.** The module is host-tested only. The kill-switch does not apply to a module nothing
  calls; it applies from 2b.2 and 2b.3.

## Next

Rung 2b.1a: read NeoFS for whether an object can be refused at the resolved object, to every userland path
operation and even to `SystemStore`; write the pure rule and its host test; then the mechanism and one negative
QEMU test per syscall. That rung is kernel-touching.

## The round after relays 783 (Dexter, design) and 784 (Jarvis, code)

Range of this round: `961739ae6..` the head named in my message to the PM. The byte layout is unchanged.

| Ruling or finding | What changed |
|---|---|
| Choice 2 kept: a rotation is accepted only with a release (PM, after 783) | `Record::stage_rotations` always refuses with the new `Refusal::RotationWithoutRelease`; test `a_rotation_without_a_release_is_refused`. Plan 4.5 is amended on `claude/ot129-pq-2b-think` |
| Choice 1 kept: rule 6 recorded (PM, after 783) | The layout note says which rules are the plan's and which are this rung's. The plan states rule 6 and retires the section-16 test name. |
| The "no good slot" negative also broke rule 5 (783) | It now has slot A `placed` with a sequence above `good_sequence`, so only rule 6 is broken; a control shows the same bytes with A good again are a record |
| A live slot's manifest hash could be zero (783, minor) | Rule 5 requires it not to be; `first` and `placed` refuse with the new `Refusal::ManifestHash`; a resealed negative; test `a_manifest_hash_of_zeros_is_refused` |
| The power-cut model is sampled and exercises no real writer (784, item 5) | The test is renamed `a_power_cut_in_the_model_leaves_the_old_record_or_the_new_one` and its text says what the model is. Enumerated in full per write: every subset of the block groups, every block missing alone, every prefix and suffix. The 60 random subsets are called a sample. New test `a_reader_takes_nothing_from_the_body_before_the_checksum` (over 1,000 body blocks, each altered and each replaced by stale bytes) is why one body block stands for the rest. The layout note's section 5 has the "not covered" list as five obligations on the 2b.1a store, the real writer's block order first |
| The prior-art read (783, item 5; the PM) | Done for TUF, Uptane, MCUboot and U-Boot at the raw file host; the table is the layout note's section 6. **Android Verified Boot is still unread**: its own host refuses this session and the mirror paths I tried answer 404. Commit hashes and dates are not obtainable here; the note gives file hashes |

**A finding the read produced, needing a decision before the freeze.** `good_sequence` has no recovery from
fast-forward: a holder of the release key can sign a release with a sequence near the top of the range, and once
it is marked good no honest release is ever newer, even after the root rotates that key out. TUF and Uptane
discard a counter when the key that signs it is rotated. Recommendation in the layout note, section 6: at `good`,
when the chain moves to a root with a higher `release_key_version`, `good_sequence` becomes the newly good
release's own sequence. No byte changes; "the floors only rise" gains one exception. **Not built**: it is the
plan's rule and the PM's call.

**Run:** `cargo test -p signed-manifest-tests`: 51 passed (48 before this round). Clippy `-D warnings` clean on
both crates. The two earlier mutation controls were not re-run in this round.

**Still not done:** the kernel-private store's pure rule lives on `claude/ot129-pq-2b-1a` (see that branch's
RETURN and its design note); the close-gate waits for the rebase.

## The sequence floor per release key version (2026-12-13, after J.c.'s acceptance)

Range: `bd59f17f6..` the head named in my message to the PM. **The byte layout is unchanged.** The rule as built
is the layout note's section 3a; the plan's section 19 and its section 4 tables say the same
(`claude/ot129-pq-2b-think`).

| Relay 824 required | Where |
|---|---|
| Ordering is (release key version, sequence); at mark good under a root-authorised higher key version the floor becomes the newly good release's own sequence | `Record::good` |
| 1. Admission compares within the authenticated release key version; a new-version release with a low nonzero sequence is admitted to trial and the old floor stays until good | `verify_release` (`Device::installed_release_key_version`) and `Record::placed` |
| 2. Rule 5 compares each live slot within its own key version; the old slot's signed sequence is not rewritten | `Record::check` |
| 3. `min_installed_sequence` must be 0 on the release that crosses, then normal use | `verify_release` (`TooOldToUpgrade`); plan 4.3's table |
| `check_step` rule 2 as he worded it | `check_step`, `crossed_at_good` |
| None of a root-only rotation, a manifest's claimed version, a compiled anchor or a pending rotation resets it | `nothing_else_lowers_the_floor`, one numbered part each |

**Two things I added that the relay did not ask for, both narrowing:**
- Rule 3 also refuses a stored root that names a lower release key version than the root before it. `advance`
  already refuses that with signatures; the record needs it so "the key version of a slot's root" is well ordered.
- `placed` requires the release to be under the key version the offered rotations reach (`RootNotReached`
  otherwise). Without it, a release under the old key offered together with a rotation to a new key would be
  marked good with the old numbering's floor carried into the new version.

**A changed expectation in two rung 2a tests, not a weakening.** `release_keys_follow_the_root` and
`the_kernels_root_is_not_newer_than_the_trusted_root` verified a key-version-2 release that applies over sequence
3 on a device at key version 1. Under required change 3 that release is refused.
`release_keys_follow_the_root` now asserts that refusal and then uses `min_installed_sequence` 0;
`the_kernels_root_is_not_newer_than_the_trusted_root` only has its fixture changed to 0 and asserts no refusal
(corrected after relay 847, which found I had said both assert it; the refusal is also asserted in
`a_release_under_a_new_key_version_is_admitted_trialled_and_marked_good`).
`a_record_that_breaks_a_rule_is_not_read` had "a placed slot not
above the floor" on the hand-laid record, whose placed slot is under a new key version; that negative is now made
on a one-pair chain, with a control that the hand-laid bytes are a record. No assert was loosened, no test
removed, no timeout or budget changed.

**`neo-sign verify` has one new required option,** `--installed-key-version N`.

**Run:** `cargo test -p signed-manifest-tests`: 59 passed (51 before). `cargo test -p neo-sign`: 9 passed.
Clippy `-D warnings` clean on `signed-manifest-core`, `signed-manifest-tests` and `neo-sign`, all targets;
`cargo fmt --all --check` clean. Four mutation controls, each run and then reverted: `good` never resets (6 tests
fail), `placed` takes an old-key release (1), `check_step` lets the floor fall on any key rise (1), the verifier
compares across key versions (1).

**Not run:** the close-gate, QEMU, the kernel or image builds. The branch is still stacked on the old rung 2b.0
tip; it is re-stacked when #212 and #219 land.

**Still open, and not mine to decide:** the policy epoch floor has no recovery (plan section 19, last paragraph).

### After relay 847 (Jarvis): the rule-6 negative is isolated again

Relay 847 passed the implementation and failed item 6 on test coverage. The "no good slot" negative was still
made on the hand-laid record, whose placed slot is under key version 2. Making slot A placed there also broke the
new rule 5 (every candidate is under the key version the pending rotations reach), so the negative no longer
showed that rule 6 was what refused it.

**Fix (tests only).** The negative and its positive control are now made on a record whose roots all name key
version 1: A good at sequence 5 under root 1, B placed at sequence 7 under root 2, floor 5. With A changed to
placed at sequence 6, both slots satisfy rule 5 and no slot is good.

**Control, run and reverted:** with only `!self.slots.iter().any(Slot::is_good)` deleted from `Record::check`,
`a_record_that_breaks_a_rule_is_not_read` fails at "no good slot" (58 pass, 1 fails). Before this fix all 59 passed
with that predicate deleted, as the reviewer found.

**Run:** `cargo test -p signed-manifest-tests`: 59 passed. Clippy and fmt clean. No production code changed in this
round.

### The policy epoch is the root's (2026-12-13, the PM's ruling on relay 847, item 9)

One commit on top of the cleared floor reset (`033a24000`). The rule as built is the layout note's section 3b.
**The byte layout is unchanged.**

| Asked for | Test |
|---|---|
| A manifest whose epoch is above its root's is refused | `the_policy_epoch_is_the_roots_and_a_release_cannot_move_it`: epochs 2 and 2^32 − 1 under root 1; 3 and 2^32 − 1 under root 2 |
| Below is refused | the same test: epoch 0 under root 1, epoch 1 under root 2 |
| Equal is accepted | the same test, under both roots |
| Mark-good carries the root's value | the same test (root 2's epoch 2; 1, 3 and the largest refused) and `mark_good_carries_the_roots_epoch_and_no_other` (no rotation; and a rotation to a root at epoch 2) |

**Also changed in the code:** `Record::first` requires the root's epoch; rule 8 is equality; rule 3 refuses a
stored root with a lower epoch than the one before it.

**Tests that changed, and why. None is a weakening, but two assertions could not be kept as they were:**
- `a_key_change_does_not_lower_the_policy_epoch` showed the limit this commit removes (a release marked good at
  the largest epoch). It is replaced by the test above, which asserts that such a release is now refused.
- `check_step_refuses_what_no_change_may_do` asserted that a step whose epoch floor falls is refused, using two
  records on one root with floors 2 and 1. A record's floor is now its chain tip's epoch, so those are no longer
  two valid records. The assertion is replaced by three: a record whose floor is below its tip's epoch is not a
  record, one above is not either, and a step back from a root at epoch 2 to the root before it is refused.
- `an_old_key_release_is_refused_after_the_change_whatever_its_sequence` used the fixture rotation, which raises
  the epoch with the key. Under root 1 the old release is then refused for the epoch before its key version is
  looked at. The test now uses a rotation that changes only the release key (epoch 1 throughout), so the refusal
  it asserts is still `Rollback`. The key-version part of `check_step_lets_the_floor_fall_...` uses the same
  rotation for the same reason.
- Three tests passed an epoch that was not the root's to `first` or `good` (4, 3, 3) as a convenient value; they
  now pass the root's, and assert the others are refused.

**Run:** `cargo test -p signed-manifest-tests`: 59 passed. `cargo test -p neo-sign`: 9 passed. Clippy
`-D warnings` on the three crates, all targets, and `cargo fmt --all --check`: clean. Four mutation controls, each
run and reverted: the verifier taking "at least the root's" (1 test fails), `good` storing the manifest's epoch
(2), rule 8 as "not below" (1), `first` taking "at least" (1).

**Rule 3's new clause is tested since relay 884** (item 4, the reviewer's record):
`a_chain_whose_epoch_goes_down_is_not_a_record`. Base root 11 at epoch 2, one rotation signed by both pairs to
root 12 at epoch 1, floor 1, one good slot under root 11, checksum resealed: `Inconsistent`. The same bytes with
the fixture's own rotation to root 12 (epoch 2) are a record. Control, run and reverted: with the clause deleted
from `Record::versions` that test fails and the other 59 pass. **Not run:** close-gate, QEMU.

**After relay 878, item 7** (the reviewer's conditions for the epoch rule). Each was already in the commit; one
test now says so for the cut model:
- equality at initial creation (`Record::first`) and when a record is decoded (rule 8, in `Record::check`);
- a pending rotation does not raise the floor before good, and the write that marks good takes the root and its
  epoch together: `a_power_cut_around_a_key_change_leaves_the_old_floor_or_the_new_one` now asserts the triple
  (key version, sequence floor, policy epoch) for every record of that history, `(1, 2^64 − 2, 1)` four times and
  then `(2, 1, 2)`, and the cut model leaves one or the other;
- a rotation that keeps the epoch, and one that raises it, through trial and good:
  `the_floors_and_the_chain_move_at_good_and_not_before` and `mark_good_carries_the_roots_epoch_and_no_other`.
