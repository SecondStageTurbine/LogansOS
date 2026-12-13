<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.0 review (Jarvis)

Reviewed `claude/ot129-pq-2b-0`, `c5edbbf3b..aa1c45efd`, on the exact branch-only base named by the dispatch. I read Seat Q's `Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md` first.

## 1. Serial pin reaches every current image build

**PASS for the checked in build paths.** The kernel's target config carries the pin at `kernel/.cargo/config.toml:16`; all 19 userland image configs carry it in their target rustflags (for example, `userland/neo-init/.cargo/config.toml:14` and `userland/std-real-smoke/.cargo/config.toml:18`). The product kernel CI build runs with `working-directory: kernel` (`.github/workflows/ci.yml:1354-1356`), and direct userland CI commands change into each image directory (for example, `.github/workflows/ci.yml:1454-1458`), so Cargo loads those configs. xtask's image builds likewise set each image directory as `current_dir` (`tools/xtask/src/main.rs:8921` onward for the kernel; userland build helper at `tools/xtask/src/main.rs:12270` onward).

No current CI, xtask, or product build path I found bypasses these configs. A direct invocation from the repository root using `--manifest-path userland/fetch-broker/Cargo.toml --target userland/x86_64-neoplutarch-user.json` would bypass the image-local Cargo config; if built without another rustflags source, it can select the vector backend. The existing unpinned fetch-broker control described in Seat Q's RETURN demonstrates the pre-pin `simd` selection. This is an out-of-config invocation, not one of the checked-in CI or product paths.

## 2. Pin guards

**Guard 1 PASS. Guard 2 FAIL.** `signed-manifest-core/src/lib.rs:39-46` rejects targets with `target_os = "none"` or `"neoplutarch"` unless the serial cfg is present. The three image JSON targets use those OS values; host Linux builds are exempt. The compile-time check is appropriately scoped to the verifier's image targets.

The host test's present controls pass (`tools/xtask/src/serial_pin_tests.rs:96-113`), including unpinned, half-pinned, commented and wrong-valued examples. But `sections_without_pin` accepts the exact pin anywhere in a target section (`tools/xtask/src/serial_pin_tests.rs:32-40`), without checking that it is a `rustflags` entry. For example, this target section passes the scanner even though normal rustc builds receive no pin:

```toml
[target.x86_64-neoplutarch-user]
rustdocflags = ["--cfg", 'curve25519_dalek_backend="serial"']
rustflags = []
```

The image walk also silently skips userland directories without `.cargo/config.toml` (`tools/xtask/src/serial_pin_tests.rs:47-57`). A new `userland/new-image/` with a binary `Cargo.toml` and no `.cargo/config.toml` leaves the current count at 20, so the `>= 20` check passes and the new image is unexamined. Thus it does not guarantee a newly added image config is pinned. The focused xtask tests pass, but do not cover these cases.

## 3. Does the pin change current image code?

**PASS, with a scope qualification.** I built fetch-broker with and without the pin and searched both linked ELFs for `curve25519_dalek::backend::vector`: neither contains vector-backend symbols. Both contain the serial field operations used by TLS's X25519 path. Current images do not link the Ed25519 verifier, whose Edwards operations would make the selected backend relevant. This supports the claim that current image behavior does not execute vector-backend code. The ELFs were not byte-identical, so this check does not establish whole-file identity; it confirms the specific backend code path the pin is intended to control is not present in today's linked image.

## 4. `Secret::fill_with` and migration

**PASS, with the acknowledged backend temporary.** `fill_with` writes into `Secret`'s own array and returns errors through `?`; on error the local `Secret` drops and zeroizes (`userland/pq-core/src/secret.rs:22-25,59-62`). `SigningPair::generate` draws the two seeds directly into `Secret` (`userland/signed-manifest-core/src/sign.rs:54-63`). neo-sign's seed file remains a `Zeroizing<[u8; 64]>`; `split_seeds` borrows slices into `Secret::copy_from` (`tools/neo-sign/src/main.rs:232-243`). The two ML-KEM call sites copy into `Secret` (`userland/pq-core/src/mlkem768.rs:61-65,84-88`); the source `k` is a backend-produced temporary and is not a caller-owned buffer that this API can wipe. The private-seed copy used to construct the backend key is explicitly wiped (`userland/pq-core/src/mlkem768.rs:90-99`). I found no non-test `Secret::from_bytes` call in the migrated lane. The compiler-move limitation is documented on `Secret` itself; the migration does not claim to remove that.

`cargo test -p pq-logic-tests` passed all 49 tests, including the constructor and source-guard tests.

## 5. Size and stack probe

**PASS for the stated measurement and proposed margin; not an in-kernel stack result.** `tools/pq-probe/measure.sh` writes the oracle's real signed fixture, changes one byte in a copied release, builds the verifier probe, and runs it on the marked 1 MiB pthread stack (`tools/pq-probe/measure.sh:34-62`; `tools/pq-probe/harness.c:12-25`). I ran it in release and dev profiles. Release reproduced 94,792 bytes (92.6 KiB) on both image targets; the real fixture returned `rc=0` and the tampered release returned `rc=3`. Dev reproduced 159,464 bytes (155.7 KiB) on the kernel target and 159,432 bytes (155.7 KiB) on the user target; the fixtures passed/refused respectively. The proposed 192 KiB stack is 37,144 bytes (about 36.3 KiB) above the larger dev measurement. The dev probe has no workspace profile overrides, so this is the unoptimised measurement, not an exact gate-kernel profile; interrupts and an in-kernel run are also absent, as Seat Q says.

One automation limitation: the shell script uses `|| true` for both harness invocations (`tools/pq-probe/measure.sh:59-60`), so a future acceptance/refusal regression prints a nonzero `rc` but does not fail the script. The current run did show the expected results; the command alone is not a regression gate.

## 6. Scope and 2a base

**PASS for range scope.** The range begins at the stated `c5edbbf3b` signer commit. The diff is limited to the documented probe, serial pin and guards, and secret-constructor migration, plus Seat Q's qualification RETURN. The 2a verifier, manifest encoding, and root/release logic are unchanged. The signer seed-generation call site and inventory assertion are intentionally updated for the in-place secret migration; those are the only 2a-related source changes I found. No unrelated changes appear in the range.

## Verification run

- `tools/pq-probe/measure.sh` — both release targets accepted the fixture and refused the tampered release at the reported stack high-water marks.
- `PROFILE=dev tools/pq-probe/measure.sh` — both targets accepted/refused as expected; kernel maximum 159,464 bytes.
- `cargo test -p xtask serial_pin_tests -- --nocapture` — 2 passed; the uncovered guard cases above are not in the test inputs.
- `cargo test -p pq-logic-tests` — 49 passed.
