<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.2, the admission decision (host only)

**Seat:** Q. **Date:** 2026-12-13. **Branch:** `claude/ot129-pq-2b-2`, stacked on `claude/ot129-pq-2b-1`
(`b0c748794`, cleared). **Plan:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` 4.3, 4.6 and section 7's
row for 2b.2 (on `claude/ot129-pq-2b-think`). No kernel code, no QEMU, no CI dispatched.

## What is built

All in `userland/signed-manifest-core` (`no_std`, no `unsafe`). No cryptographic primitive is written here: the
signature checks are rung 2a's, the hash is `sha2`.

| Function | Question | Where |
|---|---|---|
| `admit(host, update, stack)` | May this update be placed over what is here? Decided in full before anything is written. Returns the verified release, the root it was verified under, and the two records to write (`placing`, `placed`) | `src/admit.rs` |
| `boot_root(anchor, record, slot, stack)` | Which root does this kernel trust for a slot (plan 4.6's table)? | `src/admit.rs` |
| `verify_bootable(root, object, boot, stack)` | May this slot, admitted earlier, still run? | `src/verify.rs` |

`admit`, in order: admission is on and there is a record; the running kernel's anchor is on the record's committed
chain byte for byte and every rotation above it verifies; the update brings at most eight rotations and each
verifies as one step; the manifest verifies under the root they reach (rung 2a's `verify_release`, fed the
record's floors); the record accepts `placing` and then `placed` (rung 2b.1's rules, run here as a dry run).

`verify_bootable`, in order: the object's SHA-512 is the record's, before anything else; the release key and both
signatures; the manifest's epoch is the root's and the root's is not below the floor; product and platform; the
manifest's kernel root version is the running kernel's compiled anchor version. It has no sequence, no
`min_installed_sequence` and no clock parameter. It returns its own type, `BootableRelease`, so a boot check can
never be passed where an admission is wanted.

`boot_root`: no record gives the anchor with floors unknown and admission off; an `empty` or `placing` slot is
refused; an anchor below the base, beyond the record, or differing from the record's root at its version is
refused; otherwise the rotations above the anchor are verified in order (the chain for a `good` slot, the chain
and the pending rotations for a `placed` or `trial` one), and if one fails the root is the highest reached before
it and admission is off.

Two new `Error` values: `NotTheAdmittedManifest`, `NotThisKernel`. New refusal type `Refused` with `Off`
(`Disabled`, `NoRecord`, `ChainDamaged`, `RunningOnTrial`) and `AnchorRefusal` (`BelowBase`, `NotReached`,
`Fork`); verifier errors and record refusals are passed through unchanged inside it.

## Choices made in the build, for the reviewer

- **Admission while running a release that is not yet good is off** (`RunningOnTrial`): the running kernel's
  anchor is then reached only by pending rotations, and `placing` would need the other slot good anyway.
- **The cap is checked twice.** More than eight rotations in one update is refused before any signature is
  checked (it bounds the work an update can ask for); the exact cap, after `placing` has moved the base, is
  `placed`'s.
- **A rotation on the record that fails for lack of stack is an error, not "damaged".** Only a rotation that was
  actually checked and failed shortens the trusted chain.
- **The record's copy of the anchor version is used only for `placing`.** The boot check takes the value from the
  signed manifest and compares it with the compiled anchor (plan 4.4).

## Tests

`tools/signed-manifest-tests/src/admit.rs`, 20 tests; the crate now has 80, all passing. `neo-sign` 9 pass. Clippy
with `-D warnings` on `signed-manifest-core`, `signed-manifest-tests` and `neo-sign`, and `cargo fmt --all
--check`: clean. `tools/pq-probe` (the stack probe, which links
this crate through its own script) was not rebuilt: it does not call the new functions, and their stack use is
2b.3's measurement.

| Gate (research §6, rung 2b) | Test |
|---|---|
| Both signatures, never one | `both_signatures_are_needed`; `the_boot_check_keeps_every_other_gate` |
| Wrong key | `wrong_key` |
| Wrong epoch, platform, product | `wrong_epoch_platform_or_product` |
| Replay, upgrade path | `replay_and_the_upgrade_path` |
| Expiry only with a confirmed clock | `expiry_is_checked_only_when_the_time_is_known` |
| Root rotation (gap, order, bad signature, kernel root not reached, nine at once) | `root_rotation` |
| The cap under a pinned base | `the_cap_binds_when_rotations_pile_up_under_a_pinned_base` |
| A new release key starts at sequence 1 | `the_first_release_under_a_new_release_key_is_admitted_from_sequence_one` |
| Release revocation | `revocation_is_by_epoch` |
| The record's rules (anchor below base, no good slot) | `the_record_refuses_what_it_must` |
| The anchor against the record (below base, not reached, fork, unsigned, on trial) | `the_running_kernels_anchor_must_be_on_the_committed_chain` |
| Recovery: damaged chain | `a_damaged_chain_turns_admission_off_and_trusts_the_proven_prefix` |
| Recovery: no record, slot states | `boot_root_follows_the_slots_state` |
| Boot: older or aged slot runs | `an_older_or_aged_slot_still_boots` |
| Boot: replaced manifest | `manifest_hash_mismatch_refused` |
| Boot: kernel root is the compiled anchor | `kernel_root_not_the_compiled_anchor_refused` |
| Kill-switch (run time) | `admission_off_refuses_a_valid_update_and_never_weakens_a_check` |

Positive paths write the two returned records through rung 2b.1's `check_step` and carry them to `good`.

**Mutation controls.** Fifteen one-line changes to the new code, each run against the 20 tests. Thirteen fail a
test (the kill-switch ignored, a damaged chain still admitting, the fork or below-base comparison removed, the
update's rotations not applied, the sequence floor not passed, a good slot using pending rotations, boot damage
not reported, and each of the five boot-check rules removed). Two do not, and both are equivalent to the
original:

- *The epoch floor not passed to the verifier from `admit`.* A `Record` value always has its floor equal to its
  chain tip's epoch (`Record::check`), and epochs never fall along a chain, so the root the manifest is verified
  under is never below the floor. The check stays as a second layer; the verifier's own floor rule is tested in
  rung 2a.
- *The walk continuing past a rotation that failed.* The next rotation then fails the one-version step from the
  root that did not move.

## Kill-switch (I-2)

- **Run time:** tested above. Off refuses; nothing takes a parameter that skips a check.
- **Build:** not applicable at this rung. No image links these functions yet; the feature that brings them into
  the kernel and the installer is 2b.3's, with its byte-for-byte check.

## Not done

- No kernel caller: 2b.3 (installer) and 2b.4 (boot) call these.
- `select`-time read-back of artifacts is the caller's loop; the admitted release's `check_artifact` is what it
  uses, as in rung 2a.
- No review yet. This rung wants a code review and a security read from another model family.

**Disk reclaim (after the PM confirms merge):** this rung was built in a scratch worktree of the seat's
container; nothing is left on any machine of J.c.'s.
