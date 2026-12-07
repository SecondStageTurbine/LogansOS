<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 809 — Jarvis: second re-check of OT-129 rungs 2b.0 and 2b.1

Reviewed the exact requested ranges, not later main: `aa1c45efd..4396a8ef5`
(one commit, tip `4396a8ef5fab076322a8fff5400e59ffb6849cf4`) on
`claude/ot129-pq-2b-0`, and `961739ae6..faf67bdd7` (two commits, tip
`faf67bdd7e3ee9d7e19c307a844309d021ec51ad`) on `claude/ot129-pq-2b-1`.
Both fetched branch tips equal the named endpoints. RETURN branch starts at
`origin/main` (`aea77739f`); only this file is delivered. Line references below
are to the corresponding reviewed endpoint.

**Result: items 1 and 2 OPEN; items 3–7 CLOSED.** The original rustdocflags
cases and ordinary missing-config case are fixed. Two valid TOML spellings
still bypass guard 2. No current image crate was missed by the walk; the
second bypass concerns a newly added custom-path binary.

## A. Rung 2b.0

### 1. OPEN — the original cases fail, but not every target section is checked

`tools/xtask/src/serial_pin_tests.rs:51` selects the exact `rustflags` key;
`:60` bounds its array; `:90` requires adjacent, ordered PIN elements.
The tests at `:169` and `:193` pass: empty/missing rustflags with a pin under
rustdocflags, multiline variants, pin after the array, separated/swapped
elements, comments and a similarly prefixed key are rejected.

However, `section_header` at `:42` requires the trimmed line to end with `]`.
A legal trailing TOML comment hides a target section. Concrete input:

```toml
[target.x]
rustflags = ["--cfg", 'curve25519_dalek_backend="serial"']
[target.y] # valid TOML comment
rustflags = []
```

Python `tomllib` accepts this. `sections_without_pin` returns `[]`, although
target.y is unpinned: the scanner treats its lines as part of target.x and
takes target.x's first rustflags array. My additional assertion expecting
`[target.y]` failed. I also appended an unpinned
`[target.relay809_unpinned] # valid TOML comment` to the real neo-shell config
in the disposable checkout: the full `every_image_pins_the_serial_backend`
test still passed. The change was reverted. Parse TOML tables rather than
depending on an uncommented header spelling.

### 2. OPEN — all current images covered, but a declared binary can be skipped

The kernel plus immediate userland crate directories are walked at
`tools/xtask/src/serial_pin_tests.rs:134`. `:121` includes binaries or crates
with readable configs, and `:101` reports missing configs. The existing
missing-config controls at `:222` pass for src/main.rs and an exact `[[bin]]`
line. Independently enumerating all userland manifests with `tomllib`,
including nested manifests, finds 19 current images/config-bearing crates;
all are covered, plus the kernel. **No existing image crate is missed.**

But `has_binary` at `:126` recognizes an explicit bin only when a trimmed
manifest line equals `[[bin]]` exactly (`:130`). Concrete new image missed:
`userland/zz-relay809-commented-bin`, with only this manifest and image.rs:

```toml
[package]
name = "zz-relay809-commented-bin"
version = "0.1.0"
edition = "2024"
[workspace]
[[bin]] # valid TOML comment
name = "zz-relay809-commented-bin"
path = "image.rs"
```

`image.rs` contains `fn main() {}`; there is no src/main.rs, src/bin, or
.cargo/config.toml. `tomllib` recognizes its binary target, but `has_binary`
returns false and `:148` skips it. My additional detection assertion failed;
adding this actual scratch image under userland also left the full image
walk passing. The scratch image was removed. Read bin targets from TOML so
the missing-config rule applies to this binary too.

### 3. CLOSED — harness verdicts now affect measure.sh's result

`tools/pq-probe/measure.sh:26` enables errexit. The fixture invocation at
`:62` is no longer masked; a nonzero exit fails the script. The tampered
invocation at `:64` is tested, and unexpected success exits 1 at `:66`.
I executed the exact verdict stanza with a mock harness: fixture/tampered
statuses 0/3 yield script status 0; 1/3 yields 1; 0/0 yields 1 and the named
ACCEPTED diagnostic. This checks exit propagation, not fresh measurements.
The tampered path accepts any nonzero status, as the updated stanza says;
it does not assert specifically rc=3.

### 4. CLOSED — manifest-path limitation is explicit

`tools/xtask/src/serial_pin_tests.rs:27` states that builds launched outside
an image directory using `--manifest-path` do not read its config. The seat's
`Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md:249` also distinguishes
verifier-linked crates, whose compile guard stops such builds, from TLS-only
curve25519 users, which remain uncovered. This is a documented limitation,
not a claim that guard 2 enforces flags on that build route.

## B. Rung 2b.1

### 5. CLOSED — exhaustive over the stated groups, not every block subset

`tools/signed-manifest-tests/src/trust.rs:1038` names the test
`a_power_cut_in_the_model_leaves_the_old_record_or_the_new_one`.
The model's limits are explicit at `:925` and in
`docs/THINK-2026-12-07-ot129-2b1-trust-record.md:139`.

`block_groups` at `tools/signed-manifest-tests/src/trust.rs:898` groups
block 0, each checksum-containing block separately, one middle body block,
and all remaining body blocks. Its sorted concatenation assertion at `:917`
ensures every block occurs exactly once. `:967` iterates every group bitmask
(16 or 32 masks); `:978` iterates every missing block without the former
sampling stride. `:982` covers prefixes of lengths 0 through blocks;
`:985` covers suffix lengths 1 through blocks-1, with the empty and complete
suffix sets already covered by the prefix loop. `:989` accurately labels
the additional 60 seeded random subsets as a sample.

`a_reader_takes_nothing_from_the_body_before_the_checksum` at `:1054` tests
every full body block of all fourteen history records plus MAX_LEN: flip a
byte, replace by zeros, replace by 0xFF; every case must return Torn. It
passed locally, as did the cut test. The implementation supports the
grouping rationale: `userland/signed-manifest-core/src/trust.rs:632` obtains
length from counts in block 0; `:648` reads magic/version and `:656` counts;
`:661` verifies the whole covered region before decoding slots, roots or
rotations (`:665` onward). Thus the body has no pre-checksum semantic role.
This supports representative body grouping under the stated checksum and
whole-block model; it is not enumeration of all independent body subsets
or a proof against hash collisions.

### 6. CLOSED — store obligations are listed, writer order first

`docs/THINK-2026-12-07-ot129-2b1-trust-record.md:164` lists the real writer's
block order first, then torn blocks/current-copy protection, lying sync,
reordering across flush, and hostile rewriting/resealing. It explicitly
requires testing the store writer in its actual block order. The test's
own comment at `tools/signed-manifest-tests/src/trust.rs:927` likewise says
it cuts encode's bytes and exercises no real writer. I checked this against
`Store::cut` at `:862`, which copies only selected chunks into the selected
region; there is no device writer hidden in this test.

### 7. CLOSED — all three additional changes are enforced and tested

- Rotation alone: `userland/signed-manifest-core/src/trust.rs:551`
  unconditionally returns `RotationWithoutRelease`, defined at `:123`.
  `tools/signed-manifest-tests/src/trust.rs:628` tests single/multiple,
  empty and unrelated rotations, both-good/in-flight/fresh records, and a
  positive control admitting rotations with their release. Passed locally.
- Rule 6 alone: `tools/signed-manifest-tests/src/trust.rs:334` changes A
  from good to placed and its sequence from 5 to 6, above good_sequence=5.
  B remains placed with sequence 7; anchors, roots, pending rotation and
  epoch are valid. Both slots meet rule 5, pending still has a candidate,
  and only absence of a good slot fails (`userland/signed-manifest-core/src/trust.rs:440`).
  The test reseals mutations and includes a successful control restoring A
  good with floor 6 at `:338`. Passed locally.
- Nonzero manifest hash: `userland/signed-manifest-core/src/trust.rs:287`
  and `:517` reject first/placed construction with `ManifestHash`; `:434`
  rejects zero hashes in every Live state during record validation, hence
  decoded records too. The constructor tests at
  `tools/signed-manifest-tests/src/trust.rs:654` and resealed-byte negative
  at `:354` passed locally. Empty/placing slot zero fields remain valid.

The range does not change encoding constants, offsets, encode or decode_slot;
the hand-laid layout oracle and size/unique-encoding tests passed. The
prior-art survey is present at
`docs/THINK-2026-12-07-ot129-2b1-trust-record.md:176`, with licences, read date,
freshness limitations and explicit unread AVB disclosure. Its local
fast-forward observation agrees with `check_step` at
`userland/signed-manifest-core/src/trust.rs:823`: good_sequence cannot fall
even after a key rotation. This narrow re-check does not re-audit external
sources or close the separately disclosed fast-forward design question.

## Execution and limits

- A: `cargo test --locked -p xtask serial_pin_tests -- --nocapture`: 4 passed.
- B: `cargo test --locked -p signed-manifest-tests trust:: -- --nocapture`:
  29 passed, including both long cut/body tests; 22 unrelated tests filtered.
- Supplemental standalone rustc test wrapper around the exact A module:
  original 4 tests passed, two added required-behavior assertions failed
  for the commented target/bin cases above. Full-walk mutation controls
  reproduced both bypasses; TOML validity checked with Python tomllib.
- Exact measure.sh verdict stanza exercised for three status pairs as above.
  No full probe measurement, cross-target build, QEMU, or close-gate run.
  Test results here are mine, not copied from the seat's report.
- Semantic-search health at 127.0.0.1:8404 refused connection; direct reads used.

Cleanup: removed relay-created `.relay809-a` and `.relay809-b` worktrees (including their cargo build output and `.review809` controls), ran cargo clean in both before removal, and pruned worktrees; no build output was created outside the worker folder, and pre-existing files/output were left alone.
