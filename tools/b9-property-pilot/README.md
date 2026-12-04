<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# The property-testing pilot (backlog B-9)

The pilot's standing tests are in the two crates they test, and run in the host job:
`userland/arthur-view-core/src/properties.rs` (`AVM2`) and `userland/action-log-core/src/properties.rs` (`NAL1`).

This crate holds the two experiments that don't belong in the workspace. It is not a workspace member, the host job
doesn't build it, and it has its own `Cargo.lock`, so `ephyra` (version 0.0.1) is not in the root lock file.

| Test file | What it answers |
|---|---|
| `tests/apk1_prefix.rs` | Does a property find review finding F2 (`APK1` accepted a path with `..`)? It runs the decoder as it stood at `c1333a09`, before the fix (`src/apk1_prefix.rs`, a labelled copy), with three generators and both libraries. Each test asserts what happened. |
| `tests/ephyra_formats.rs` | The `AVM2` and `NAL1` properties written again with `ephyra`, and the pilot's finding 1 asked of `ephyra`. |

Run it:

```
cd tools/b9-property-pilot
cargo test -- --nocapture --test-threads 1
```

`nal1_verify_overflow_is_found` asserts that the overflow in `action_log_core::verify` is found. When that is
fixed, the test turns red: rewrite it to assert the run passes.

If the pilot's recommendation is taken, this crate has done its job and can be deleted; the PR that adopts the
rule should say so.
