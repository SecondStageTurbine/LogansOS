<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 587 — narrow re-check of relay 578 item 3 (OT-129 rung 2a signer)

**MODEL:** DeepSeek (Dexter), high. This is the narrow re-check of my own relay-578 item 3, not a new full
security read. The original read is `Plans/RETURN-2026-12-06-pq2a-security-dexter.md` (banked on `main`).

- **Reviewed branch / head:** `claude/ot129-pq-2a-signer` @ `074d05783`
  (`074d057831cb9b35737311caecfb18298f34bffb`).
- **Range:** `c6fc6c0a2..074d05783`, two commits: `9be8edd81` (the zeroization fix) and `074d05783` (the rotation
  refusal plus the THINK's carried 2b requirements; it does not change seed handling).
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`, relay 587 queue line. Design/evidence:
  `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md` and
  `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md`, both at the head.
- **RETURN base:** `c3f19a6f4` (`origin/main`), on `codex/pq2a-recheck-dexter`.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused); fell back to `git show`, grep and
  read. Not a blocker.

## Verdict

**Item 3: PASS / CLOSED for the three copies relay 578 named.** Every temporary seed buffer is `Zeroizing`,
and the two `Secret<32>` copies are wiped by `Secret::drop`. The one remaining by-value move is the residual
already recorded as rung 2b requirement 2, not a live unwiped buffer (below). The changed feature guard keeps
its property: signing is still behind an off-by-default feature, and `sign` enables only the optional `zeroize`
dependency; the linked closure gains no new crate.

| Relay-578 copy | At `074d05783` | Evidence |
|---|---|---|
| `keygen`'s 64-byte entropy buffer | `Zeroizing<[u8; 64]>`, filled directly from the entropy source, dropped and wiped on every return | `tools/neo-sign/src/main.rs:263-278` |
| `signing_pair`'s `Vec` plus 64-byte stack copy | `seed_file` reads exactly 64 bytes with `read_exact` into `Zeroizing<[u8; 64]>`; the longer-file probe is `Zeroizing<[u8; 1]>`; there is no `Vec` on the seed path | `main.rs:214-227`, `:239-243` |
| `SigningPair::generate`'s 32-byte temporary | `Zeroizing<[u8; 32]>` per seed, wiped on the fill-error path and at each iteration's end | `userland/signed-manifest-core/src/sign.rs:55-67` |

## The three copies, checked

**`neo-sign` reading a seed file.** `seed_file` returns `Zeroizing<[u8; 64]>` (`main.rs:214`) and allocates it
at `:217`. It uses `read_exact` (`:218`), so a short file fails with the buffer dropped and wiped; the one-byte
longer-file probe at `:221-226` is itself a `Zeroizing<[u8; 1]>`. `signing_pair` is the only caller (`:239-243`)
and `split_seeds` only borrows that buffer (`:231-237`). `read()` (`:172-174`) is still used for public, root,
rotation, manifest and artifact files, never a seed path. A seed is written only by `write_private` to
`--out-seed` (`:181-192`, called at `:273`).

**`keygen`.** `let mut seeds = Zeroizing::new([0u8; 64])` (`main.rs:266`); `FileEntropy::fill` writes into that
buffer's slice (`:267-269`); the `SigningPair` copies are taken at `:270-272`; `write_private` gets a slice of
the same buffer (`:273`). Every `?` after the fill returns through the `Zeroizing` destructor, so the success and
every error path both wipe it.

**`SigningPair::generate`.** Each 32-byte seed is drawn into `Zeroizing::new([0u8; 32])` (`sign.rs:60`); a fill
failure's `?` drops and wipes it (`:61-63`), and the copy into the `Secret` at `:64` is followed by the
`Zeroizing` destructor at the iteration's end. The `[0u8; 32]` arrays at `:56-57` are zero initializers, not
seed material.

**The copies that remain.** `split_seeds` still hands `Secret::from_bytes` an array by value (`main.rs:231-237`;
`userland/pq-core/src/secret.rs:14-16`), so the compiler may leave a moved copy of a 32-byte seed in a dead stack
slot. That is the residual I named in relay 578, and it is now recorded as requirement 2 of "Carried into rung
2b" (`docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:205-217`) with the fill-in-place constructor. It is a
compiler-level copy, not a live unwiped buffer, and this fix neither introduces nor worsens it. The `Secret`
fields of `SigningPair` are wiped by `Secret::drop` (`userland/pq-core/src/secret.rs:32-36`), and the Ed25519
`SigningKey` remains built with the backend's `zeroize` feature
(`userland/signed-manifest-core/Cargo.toml:19`).

## The changed guard

`userland/signed-manifest-core/Cargo.toml:12-14` keeps `default = []` and changes the feature to
`sign = ["dep:zeroize"]`; `:22` declares `zeroize` with `optional = true` and `default-features = false`. The
`sign` module is still `#[cfg(feature = "sign")]` (`userland/signed-manifest-core/src/lib.rs:37-38`).
`tools/signed-manifest-tests/src/inventory.rs:177-185` pins the default-empty feature line, the exact
`sign = ["dep:zeroize"]` text, and `optional = true`, so a future change that removes the dependency boundary,
makes the dependency unconditional or moves signing into the default fails the test. The test does not just
match the old `sign = []` text: it was tightened to the new line and the optional flag.

I ran the guards, not only read them (detached worktree at `074d05783`, `--offline --locked`):

- `cargo test -p neo-sign --test cli every_plaintext_seed_buffer_is_wiped` — 1 passed.
- `cargo test -p signed-manifest-tests inventory::` — 3 passed.
- `cargo tree -p signed-manifest-core -e normal` — no new crate appears in the default closure; `zeroize` was
  already linked through `pq-core` and `ed25519-dalek`.

**One non-blocking wording correction.** The comment at `tools/signed-manifest-tests/src/inventory.rs:178-179`
says "a device build links neither." That is not literally true: a default build of `signed-manifest-core`
already links `zeroize` through `pq-core`'s `pq` feature and `ed25519-dalek`'s `zeroize` feature, and
`zeroize` is already in `userland/pq-core/crypto-inventory.json` (role `erasure`). What the feature gate keeps
out is the `sign` module, not the `zeroize` crate. The property the guard protects — signing is off by default,
and `sign` turns on only an optional dependency — is intact, and the inventory's linked closure is unchanged.
Suggested wording: "a device build links no signing code; zeroize is already in pq-core's inventory."

## What I ran and what this does not cover

- Read both commits and the head files; ran the two host tests above. No QEMU and no close-gate run: this is a
  docs-only RETURN, and I do not claim the PR's gate.
- `every_plaintext_seed_buffer_is_wiped` (`tools/neo-sign/tests/cli.rs:466-524`) is a source-shape guard, not a
  runtime memory test: it checks the five seed-touching functions for a plain `[0u8;`, a `Vec`, a whole-file
  `read`, and for `seed_file` being the only seed-file opener. Seat Q states the same limit in its RETURN. It
  catches the class of regression that caused the relay-578 finding; it does not prove what the compiled frame
  holds after a move.
- No seed is written outside the intended `--out-seed` file, and no logging or error path prints seed bytes;
  error strings in this area name paths and error enums only (`main.rs:214-226`).
- RAG was down, as noted above.

## Recommendation

Accept relay-578 item 3 as closed. Keep the fill-in-place `Secret` constructor as a rung 2b condition (it is
already requirement 2 of the THINK's carried list). The only follow-up in this range is the comment wording
above; it changes no code, no dependency and no test.
