<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 568, #166 B-9 property-testing pilot (Chad)

Reviewed head: `5173fe4dd9cb18990abbbb09c72202d56d80cd16` (`5173fe4dd`).
Return branch: `codex/pr166-review-chad`, based on `origin/main` at `b5f6201d821a0cc3ca1bee8ef68a23429f2df3b4`.
Dispatch: `Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md`, Section 568.
RAG: `http://127.0.0.1:8404/health` was unavailable; review done from files directly.

## Verdict

| Item | Status |
|---|---|
| 1 — dev-only `proptest`, no `std` feature in the shared no_std graph | **PASS** |
| 2 — survey licence and last-commit claims | **PASS** |
| 3 — meaningful properties, shrinking and F2 regression | **FAIL — PM cleanup instruction not followed** |
| 4 — no weakened tests; lockfile scope | **PASS** |
| 5 — ignored `action_log_core::verify` overflow regression | **PASS** |

## Checklist

### 1 — PASS: `proptest` is dev-only and its no_std feature set does not enable `std` in the shared graph.

- `userland/action-log-core/Cargo.toml:11-16` and `userland/arthur-view-core/Cargo.toml:10-15` put it under
  `[dev-dependencies]`, disable defaults, and request only `alloc` and `no_std`.
- `cargo tree -e features -p action-log-core --edges dev,features` and the matching `arthur-view-core` command
  show only `proptest feature "alloc"` and `proptest feature "no_std"`. The workspace-wide
  `cargo tree -e features -i num-traits --workspace --target all` shows the proptest path uses `libm`, with no
  `num-traits/std` edge. The separate `rand/std` path in the workspace tree comes from `uuid` in host tooling;
  proptest itself requests only `rand/alloc` here. No proptest `std` feature reaches a crate used by the no_std
  product graph.
- `cargo test -p action-log-core -p arthur-view-core --lib` compiled and passed both host test suites (19 passed,
  1 intentionally ignored; 12 passed).

### 2 — PASS: licences and last-commit dates agree with the survey.

- **proptest:** MIT OR Apache-2.0; latest commit `70cf37d46b7d83393b6ed94c611f8c52209f585d`, dated
  2026-10-10. The shortened survey SHA `70cf37d` and date match. The upstream repository has
  [MIT](https://github.com/proptest-rs/proptest/blob/main/LICENSE-MIT) and
  [Apache-2.0](https://github.com/proptest-rs/proptest/blob/main/LICENSE-APACHE) licence files.
- **ephyra:** MIT; latest commit `28159097507ef770f1273020985460d2886969a1`, dated 2026-12-03. This matches
  `docs/BACKLOG.md:21`'s date. Upstream identifies the project as
  [MIT licensed](https://github.com/datadog-labs/ephyra#license).

### 3 — FAIL: property evidence is good, but the PR retains the directory PM explicitly directed it to drop.

- The standing tests assert round trips, decoder refusal/canonicality and format bounds in
  `userland/action-log-core/src/properties.rs` and `userland/arthur-view-core/src/properties.rs`. The format-aware
  component generator reproduces F2 against the labelled pre-fix decoder: `tools/b9-property-pilot/tests/apk1_prefix.rs:357-368`.
  Running `cargo test --manifest-path tools/b9-property-pilot/Cargo.toml -- --nocapture --test-threads 1` found
  the failure on the first two inputs and proptest shrank it to `/neofs/..`, which remains inside the generator's
  `/neofs/` layout.
- **Required cleanup still missing:** PM's 2026-12-06 disposition says “drop `tools/b9-property-pilot/` before
  merge.” It remains in the PR (`git diff origin/main...HEAD --name-status` lists the directory's README, manifest,
  lockfile, decoder copy and both test files). The standalone `tools/b9-property-pilot/Cargo.toml:17-26` also
  still enables `proptest`'s `std` feature and includes `ephyra`, contrary to the adopted setup. **Concrete
  offending input/config:** the PR still contains `tools/b9-property-pilot/Cargo.toml` with
  `features = ["std"]` and `ephyra = "=0.0.1"`. Delete the directory before merge as instructed; the root
  workspace tests and dependencies already carry the adopted proptest pilot.

### 4 — PASS: no existing test was weakened, and the lockfile change is scoped to proptest.

- The PR adds properties and test module declarations; it changes no existing assertions, test cases, timeouts or
  retry counts. `git diff origin/main...HEAD -- userland/*/src/tests.rs` is empty.
- `Cargo.lock` adds `proptest` and its new transitive packages `core_detect`, `rand_xorshift` and `unarray`, plus
  the two crate dependency lists. It has no `ephyra` entry. No unrelated package version changed.

### 5 — PASS: the ignored regression reproduces the described overflow.

- `userland/action-log-core/src/properties.rs:599-621` constructs a rotation marker at `u64::MAX`, followed by one
  correctly chained record, and asserts `verify` returns. The encoded log is exactly 128 bytes.
- I ran `cargo test -p action-log-core --lib properties::verify_returns_on_a_log_whose_sequence_numbers_run_out -- --ignored --exact`.
  It fails as expected with `attempt to add with overflow` at `userland/action-log-core/src/lib.rs:266`, where
  `head.records += 1` overflows. The ignored test documents the independently fixed bug and is intentionally red
  until that fix lands.

