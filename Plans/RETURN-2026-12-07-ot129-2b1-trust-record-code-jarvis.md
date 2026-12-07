<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.1 NEOTRUST1 code review (Jarvis)

Reviewed `claude/ot129-pq-2b-1`, `aa1c45efd..961739ae6`, including
`userland/signed-manifest-core/src/trust.rs`,
`tools/signed-manifest-tests/src/trust.rs`, and
`docs/THINK-2026-12-07-ot129-2b1-trust-record.md`.

## Review items

1. **PASS — byte format and independent worked example.** I reconstructed the documented example from its layout table: the 40-byte header ends at offset 40; slot A occupies 40–127; slot B occupies 128–215; the 10,043-byte base starts at 216 and ends at 10,258; the 20,086-byte pending rotation starts at 10,259 and ends at 30,344; SHA-512 occupies 30,345–30,408, for 30,409 bytes total. The header values are generation `3` at 16 (`03 00 00 00 00 00 00 00`), good sequence `5` at 24, epoch `1` at 32, and counts `0,1` at 37–38. Slot A encodes good/anchor 1/root 1/sequence 5; B encodes placed/anchor 1/root 2/sequence 7. This agrees with the hand-laid oracle at `tools/signed-manifest-tests/src/trust.rs:151-189`, which builds those bytes directly and computes SHA-512 through `sha2`, separately from `Record::encode`. Fixed widths and order are specified in the layout note (`docs/THINK-2026-12-07-ot129-2b1-trust-record.md:13-48`); integer encoding is little-endian. Reserved header and slot bytes are checked by the decoder (`trust.rs:633-644`, `698-708`).

2. **PASS — decoder refuses malformed inputs without panicking.** `decode` checks magic, version, bounded rotation count, exact length, checksum, reserved bytes, slot encodings, and then all record rules (`trust.rs:613-662`). `decode_region` bounds counts before computing the selected record slice (`600-610`); the record is capped at eight rotations. The tests include bad magic, version 2, mismatched counts/length, unknown state 5, nonzero reserved bytes, a bad checksum, and resealed values violating rules 1 and 3–8 (`tools/signed-manifest-tests/src/trust.rs:264-380`). Rule 2 is rejected by the count/length bound. The layout-only root and rotation decoders use the existing bounded `Envelope::decode` (`trust.rs:232-253`).

3. **PASS — transitions preserve the eight rules and avoid counter/version wrap.** `first`, `placing`, `placed`, `trial`, and `good` return only through `checked()` (`trust.rs:262-299`, `457-480`, `483-523`, `526-569`); `check` is the single base-rule validator (`393-430`). The only base movement is in `placing`, which takes the minimum anchor over all nonempty slots after replacing the selected slot (`457-480`). Generation increments use `checked_add` and refuse exhaustion (`438-442`); chain version adjacency uses `checked_add(1)` (`357-361`). The base-index subtraction occurs only after `lowest > base` and `lowest <= chain_tip` (`474-478`). `check_step` also uses checked generation arithmetic (`790-805`).

4. **PASS — both mutation controls reproduced.** In a detached worktree at the reviewed commit, I changed the `placing` minimum to consider only the other slot (`trust.rs:468-473`) and ran `cargo test -p signed-manifest-tests --lib`: exactly six tests failed: `an_abandoned_placing_slot_holds_the_base_until_it_is_placed_again`, `anchor_cleared_on_placing`, `base_does_not_rise_above_the_slot_being_placed`, `base_rises_only_to_lowest_live_anchor_on_chain`, `check_step_refuses_what_no_change_may_do`, and `placed_needs_the_anchor_recorded_at_placing`. I restored the source, removed the checksum comparison (`trust.rs:629-632`), and reran the same command: exactly four failed: `any_altered_byte_is_refused`, `a_power_cut_at_any_write_leaves_the_old_record_or_the_new_one`, `select_takes_the_newer_readable_copy_and_writes_the_other`, and `the_power_cut_model_can_see_a_mixed_copy`. The source was restored before the unmutated run.

5. **FAIL — the power-cut model is representative, not exhaustive, and does not exercise a real writer.** The history contains fourteen records/writes (`tools/signed-manifest-tests/src/trust.rs:895-940`). For each it checks every prefix and suffix length, samples missing-block cases, and tries 60 deterministic random subsets (`871-887`); it does not enumerate every subset of 512-byte blocks. For example, a cut of write 1 with only blocks `{1, 3, 5}` landed is not explicitly enumerated; random trials are not an exhaustive guarantee. The simulated `Store::cut` copies selected chunks from `Record::encode()` directly (`808-822`); this range has no storage writer to compare its actual write order against. The selection function under test is the crate's `select` (`804-805`, implementation `trust.rs:770-780`), and under this model each tested cut returns the old record or the new record. The model also documents its atomic-sector assumption in Seat Q's RETURN. It supports the stated representative-cut claim, not the stronger queue criterion of every subset and comparison with a real writer.

6. **PASS — target build, dependencies, and scope.** `cargo check -Zjson-target-spec --package neoplutarch-kernel` from `kernel/` passed using the kernel's `x86_64-neoplutarch` configuration. I also checked `signed-manifest-core` for `x86_64-unknown-none` with the required `curve25519_dalek_backend="serial"` flag; it passed. No Cargo manifest or lockfile changed in the range. The only changes besides the new trust module and note are test registration and widening four existing test helpers to `pub(crate)` for reuse. No 2a implementation files or 2b.0 files changed.

## Verification summary

- Unmutated `cargo test -p signed-manifest-tests --lib`: 48 passed, 0 failed.
- Other-slot-only minimum mutation: 6 failed, as reported by Seat Q.
- Skipped-checksum mutation: 4 failed, as reported by Seat Q.
- Kernel target `cargo check`: passed.
- `git diff --check aa1c45efd..961739ae6`: passed.
