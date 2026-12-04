<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 466: #154 (OT-125 A0b-1) `arthur-view-core` review (Depak)

**Dispatch:** `Plans/DISPATCH-2026-12-04-relays-464-466-pr138-recheck-pr154.md`, read from `origin/main` at `e81e4246`.
**Reviewed head:** `b918566505e11f0f281b6798ecb583a531a7bcde` on `claude/ot125-a0b-view-core` (PR #154).
**Design:** `docs/THINK-2026-12-04-arthur-acts.md` §A0 at the reviewed head, and the AVM2 seam note the PR body cites
(PR #148, `claude/ot125-avm2-seam` head `84634229`, which adds the AVM2 section to the THINK's §4b; PR #148 is still open).
**CI on the reviewed head:** [run 47333640561](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47333640561) — `completed` / `success`.
**Verdict: PASS.** No blocking finding. Four non-blocking notes are at the end.

Line references are at `b9185665`. The whole diff `db3ca148..b9185665` is additions only: 6 files, +570 / -0
(`Cargo.toml` member, `Cargo.lock` package entry, and the new crate). Nothing that already existed is changed.

## 1. The AVM2 byte example — PASS

- The 79 bytes are a literal, not computed: `userland/arthur-view-core/src/tests.rs:16-22`. The entry they claim to be is built by hand at `tests.rs:24-37`, and the test asserts encode == literal and decode(literal) == entry at `tests.rs:39-45`.
- I parsed the literal field by field independently of the encoder (Python `struct` on the raw bytes): magic `AVM2`, version 2, kind 2 (grant), outcome 0 (active), turn 3, log_seq 17, time 1,796,356,800 (`0x6B123AC0`), action 1, rights 1, scope 2 (standing), both reserved fields 0, path_len 15, intent_len 20, path `/neofs/todo.txt`, intent `read /neofs/todo.txt`; 44 + 15 + 20 = 79. It matches the PR #148 AVM2 table and its hexdump exactly.
- The encoder writes that layout (`lib.rs:151-168`); the decoder reads it (`lib.rs:184-226`). The committed test passes (`cargo test -p arthur-view-core`: 7 passed, 0 failed).
- Note: `tests.rs:3-5` says the example comes from the THINK's §4b table and that the THINK prints these 79 bytes. At `b9185665` the THINK's §4b still prints the 69-byte **AVM1** example (`docs/THINK-2026-12-04-arthur-acts.md:678-710`); the AVM2 table and 79-byte hexdump are in the still-open PR #148 (`84634229`). The literal agrees with that seam note. Land #148 first, or reword the comment to name the seam note, so `main` does not carry a dangling citation.

## 2. Decoder refusals — PASS

- Short buffer: `lib.rs:184-186`; test `tests.rs:55` (`[..43]` → `Short`).
- Bad magic / version: `lib.rs:187-192`; tests `tests.rs:56-57`.
- Unknown kind: `lib.rs:193` with `Kind::from_u8` at `lib.rs:41-49`; test `tests.rs:58` (kind 4).
- Unknown outcome: `lib.rs:194-197` against the per-kind maximum (`lib.rs:51-59`); test `tests.rs:60` (a grant outcome 2).
- Unknown scope: `lib.rs:198` with `Scope::from_u8` at `lib.rs:83-93`; tests `tests.rs:61-63` (3, `0x7f`, `0xfe`).
- Either reserved byte/non-zero word: `lib.rs:199-201`; tests `tests.rs:64-65`.
- Length over `TEXT_MAX`, or a declared length that does not exactly consume the buffer (short **or** oversized): `lib.rs:202-208`; tests `tests.rs:66-67`.
- Invalid UTF-8: `lib.rs:210-214`; test `tests.rs:68` (`0xff` in the path).
- Encode is bounded: over-long path, over-long intent and an outcome the kind doesn't have are refused before any byte is written (`lib.rs:144-150`); the path and outcome halves are tested at `tests.rs:69-75`. Every kind × outcome × scope round-trips (`tests.rs:78-100`).
- **Wrongly accepted input:** I found none. In a temporary test at the reviewed head (not committed) I decoded 200,000 random buffers with magic/version forced on them: no panic, and every accepted record re-encoded to the identical bytes (so decode/encode are canonical). Another 20,000 random valid entries (including multi-byte UTF-8 at the 255-byte boundary) all encoded and decoded back to the same entry. `action` is deliberately not rejected: the seam note says it is AVM1's open `OP_PERMISSION` kind, with later kinds appended (`lib.rs:106`).
- The one test-coverage gap: the committed KAT does not append a trailing byte to prove the **oversized** case, though `lib.rs:206` refuses it. A one-line addition would pin it, e.g. `let mut b = STANDING_TODO.to_vec(); b.push(0); assert_eq!(decode(&b), Err(DecodeError::Length));`. Non-blocking.

## 3. Revoke result and vault-state codes — PASS

- `RevokeResult` has exactly two variants with one meaning each: `Revoked` (this call took it back) and `NotFound` (it was already gone: already revoked, done, or never there) — `lib.rs:250-256`. There is no numeric code, no `from_u8`, and no `unwrap_or(default)`, so an unknown code cannot be represented in safe Rust; if these ever cross a byte seam, that decoder must return an explicit error.
- `GrantId::of` only produces a revoke target for an **active grant** (`lib.rs:239-247`), so a revoked/undo/action entry cannot be offered for revoke. "Revoked" and "nothing to revoke" are distinct values.
- `VaultState` has three distinct variants (`NotSetUp`, `Locked`, `Unlocked { since_s }`) at `lib.rs:258-267`; the test asserts they are distinct (`tests.rs:188-196`). No default mapping exists.
- One design note, not a defect in this image: the seam note says a revoke names `(scope kind, path, rights)`, while `GrantId` uses `standing: bool` (`lib.rs:232-246`), which collapses `ThisRequest` and `ThisTurn`. The seam note's "at most one live cap until turns land" makes that unambiguous today; when per-turn caps coexist, the identity may need the scope value rather than a bool.

## 4. The confirm view — PASS

- Every owner-visible string is either a fixed `&'static str` or a value with known provenance. `Field.name` is `&'static str` (`confirm.rs:46`), `Reason::Fields` carries `&'static str` names (`confirm.rs:38`), and `Act`/`Source` are enums with no payload text (`confirm.rs:11-30`).
- The fields that carry text are: `said` — the owner's own words (`confirm.rs:47-48`), and `about_to` — the value in the structured act (`confirm.rs:49-50`). **`about_to` is the field that carries text Arthur chose** (the structured act's material value, e.g. the amount/payee/item). `said` is the owner's. The module doc says exactly this at `confirm.rs:2-6`, and the drawing split is "you said / about to" at `confirm.rs:86-90`.
- The view therefore marks Arthur's text structurally: it is the `about_to` side of the `said`/`about_to` pair, never mixed into `said` or into a fixed label. There is no separate provenance boolean, so I1c must keep the "about to" label; the data model supports that and has no other free-form string to mislabel.
- `for_fields` lists exactly the fields that differ, in the act's order, and returns `None` when all match (`confirm.rs:69-84`); `matches` is the matcher's post-normalisation comparison (`confirm.rs:53-59`). Tests: `tests.rs:138-161` ((b)), `tests.rs:163-186` ((c) and source distinctness). Non-blocking: the (a) `NotNamed` case has no view-model KAT, only an inequality check at `tests.rs:184`; the seam note says the KATs cover A5.1's three families, so a small `NotNamed` fixture would complete that list.

## 5. `no_std`, dependencies, `unsafe` — PASS

- `#![no_std]` at `lib.rs:16`; only `alloc` (`extern crate alloc` at `lib.rs:20-21`) for `String`/`Vec`. `std` appears only under the test module (`tests.rs:7`, `lib.rs:269-270`).
- `userland/arthur-view-core/Cargo.toml:8` has an empty `[dependencies]`; the crate has no I/O and no syscall.
- No `unsafe` anywhere in the crate (grep over `userland/arthur-view-core`).
- The workspace member is added at `Cargo.toml:26` and the package entry at `Cargo.lock` (`arthur-view-core 0.0.1`).
- Local checks at the reviewed head: `cargo test -p arthur-view-core` → 7 passed; `cargo fmt --all --check` → clean; `cargo clippy -p arthur-view-core --all-targets -- -D warnings` → clean.

## 6. Prior art and "nothing weakened" — PASS

- The prior-art section is present in the design doc: `docs/THINK-2026-12-04-arthur-acts.md:712-790`, including the standing claim "no code is borrowed in Phase 1" (`:714`), the license/aliveness/use tables (`:725-780`) and the decision (`:786-790`). The PR body's own "**Prior art:** none needed; it's our own seam format" is consistent with the crate: zero dependencies, and the AVM2 layout is this project's own.
- The load-bearing claim for this PR — no borrowed code — holds: the crate adds no dependency and no vendored source. I did not re-run all of §5's shallow external clones; that survey is unchanged by this diff.
- Nothing weakened: `git diff --stat db3ca148..b9185665` is +570 / -0 across the two manifests and the three new crate files. No existing test, budget, guard, feature or code path is touched, so the "no scenario change" claim in the PR body matches the tree.

## Non-blocking notes

1. **THINK citation / merge order.** The crate comments point at the THINK's §4b for the AVM2 table and the 79-byte vector (`lib.rs:2-11`, `tests.rs:2-5`), but that section is still PR #148 (`84634229`, open). Land #148 first or name the seam note explicitly.
2. **Oversized-buffer KAT.** `lib.rs:206` refuses trailing bytes; the committed test only covers a declared length past the buffer (`tests.rs:66-67`). Adding the trailing-byte case pins the "oversized" half.
3. **`GrantId` scope identity.** `standing: bool` collapses this-request and this-turn scopes (`lib.rs:232-246`); fine while the seam note's one-live-cap rule holds, but the scope value may be needed once turns coexist.
4. **Confirm (a) KAT.** `for_fields` is tested for (b) and the (c) view is constructed directly; a `Reason::NotNamed` fixture would match the seam note's "three families" claim.

**No changes were made to the reviewed branch.** This RETURN is the only commit on `codex/pr154-view-core-review-depak`.
