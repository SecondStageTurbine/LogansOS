<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.3, first half, the stack swap (Seat Q, 2026-12-23)

**Branch:** `claude/ot129-pq-2b-3a`. **Code head:** `226d3e9e8`; the commit that adds this file changes only this
file and two host test files (4.7), so every kernel and userland byte is that head's. **Order built:** the PM's of 2026-12-13 15:12 UTC, after relay 1009 cleared section 3.1 of
`docs/THINK-2026-12-13-ot129-2b3-install-admission.md` (revision 6, on `claude/ot129-pq-2b-think` at `b8575f2b5`).
**No PR was opened and no CI was dispatched**, as ordered. Every run below is local QEMU (TCG, 4 CPUs, no KVM).

## 1. The range to review

`3bcee89b2..` this commit. The build's own commits (the rest of the range is two merges of `main`, the second at
`9e25c1640`):

| Commit | What |
|---|---|
| `69ab34296` | Both signature checks borrow the inference stack through `try_run`; the hashing window; `Refused::Cancelled`; the two install syscalls under `inference_syscall`; the separate verification stack and its feature removed |
| `117b4c269` | 1 MiB of unmapped space below the stack with `signed-install` |
| `8d4f9d855` | Scenario `install_signed_stack` and its two controls; the marker-only park `installer::test_park`; test accessors beside `kill_protected` |
| `bf5ddc048` | `cargo xtask stack-depth`; the inventory's sort replaced (see 4.1) |
| `84ad304a9` | Overflow scenarios on the 1 MiB layout; feature `inference-stack-wide-guard` |
| `226d3e9e8` | With the feature off the changed code is `main`'s text (see 3) |

`main` has moved since the merge. The branch was not merged again in the hour J.c. opened on 2026-12-23.

## 2. The order, item by item

| Item in the order | State | Where |
|---|---|---|
| Two install syscalls under `inference_syscall` on the inference stack | Done | `kernel/src/arch/x86_64/syscall.rs` (`install_syscall`); `kernel/src/signed_install.rs` (`check_under`) |
| Hashing window at the hashing call site | Done | `signed_install.rs` (`hashing_window`) |
| 1 MiB low unmapped extent, placement and guard tests | Done | `kernel/src/mm/inference_stack_logic.rs`; `tools/module-reclaim-logic-tests` runs the same functions under both extents (14 tests) |
| Call-chain depth check and untouched-gap bound, each profile's final code generation | Done, with one declared account (4.2) | `tools/xtask/src/stack_depth.rs`; `cargo xtask stack-depth` |
| Marker-only hook with its three asserted predicates | Done | `kernel/src/installer.rs` (`test_park`): refuses to park unless `park_holds == 0`, `park_owns_state` false, `admission_section` false |
| Per-syscall interrupt-state assertions, LIST as the window-removed control | Done | `install_signed_stack`, `install_signed_stack_window_control` |
| Device-park positive leg | Done | `install_signed_stack`, leg `device_wait` |
| High-water and canary | Done in the gate's code generation only (4.3) | `install_signed_stack` |
| Old separate stack and its feature removed | Done | `69ab34296` |
| CP-74's summary names LIST | Done | `claude/ot129-pq-2b-think` `b8575f2b5` |
| Kill-switch: feature off equals `main` | Shown (3) | |
| Local QEMU for every scenario and control | Done: 18 of 18, first attempt | 5 |
| Close-gate | Its parts run by hand; the script itself needs Docker, which this container lacks (5) | |

## 3. Kill-switch

Built from `main` (`9e25c1640`) and from the branch (`226d3e9e8`) with the same build id, then each loaded
section hashed (`llvm-objcopy -O binary --only-section`).

| Kernel | `.text` | `.rodata` | `.got` | `.data` |
|---|---|---|---|---|
| default features | identical (3,077,380 B) | identical | identical | 357 32-bit words differ |
| `--features installer` | identical (3,393,684 B) | identical | identical | 494 words differ |
| `--features inference-stack` | identical (3,085,636 B) | identical | identical | 367 words differ |
| product image (`cargo xtask image-kernel-build`) | identical (1,625,349 B) | identical | identical | 135 words differ |

Every differing `.data` word is a small integer that changed by one of a few constants (+1, +7, +10, +12, +13,
+52, +56, +58, +61, +120 to +137): the source line numbers in panic locations, moved by lines added above them.
No other word differs.

One declared difference, approved earlier (relay 984, choice b): `sha2` is built at `opt-level = 3` in the dev
profile. A kernel that links `sha2` therefore differs from `main`'s in dev builds. Measured on
`--features kernel-rng`: `.text` 3,128,916 B on `main`, 3,107,444 B on the branch; 69 symbols differ, 26 named
for SHA-2 and 43 `core` helpers that the unoptimised SHA-2 instantiated; none in the kernel crate.

## 4. Findings and limits to weigh

### 4.1 The depth check found recursion in this rung's own code

`check_inventory` ordered its items with the library's `sort_by_key`, which recurses, so the hashing chain had no
static bound. It is now an insertion sort by hand (at most 256 items), with host tests for equal lengths and
reversed input. `check_inventory` is marked `#[inline(never)]` so the check can name it in every code generation.

### 4.2 The timer's handler cannot be bounded by the check

`cargo xtask stack-depth` bounds the two entries on the stack and the hashing chain. It **cannot** bound the
timer's Rust body, nor three other interrupt bodies (reschedule, AHCI, and in the product build xHCI and I2C-HID):
they reach recursion (drop glue for sockets), indirect calls (lazy initialisers, the block log sink) and
`sched::exit`. That code is on `main` and runs on every thread's stack today. The check accounts each such body
at a thread stack's size, 32,768 B, and prints that this is **a declared account, not a derived bound**. The
design note asked that an unbounded chain fail the check; for the asynchronous reserve it does not fail, it is
accounted and labelled. That is a departure for the reviewer to rule on.

| Code generation | Anchor entry | Manifest entry | Largest frame | With switch (24 B) and reserve (49,391 B) | Of |
|---|---|---|---|---|---|
| Gate (dev) | 61,352 B | 63,016 B | 43,640 B | 112,431 B | 262,080 B |
| Product (opt 3, one codegen unit, UB checks off) | 93,000 B | 94,664 B | 51,832 B | 144,079 B | 262,080 B |

The reserve is the timer's entry (239 B), a ceiling of 16 KiB for the extended-state area, and the 32,768 B
account. Largest untouched gap against the 1 MiB extent: 43,648 B and 51,840 B. Hashing chain on the caller's
stack: 2,664 B (dev), 1,368 B (product).

The product figures come from a kernel with the product image's features plus `signed-install`, built against the
test root: no shipped image has `signed-install` yet.

The check is a command, not yet a gate step. Wiring it into CI changes `.github/`, which the PM lands separately.

### 4.3 Measured figures are from the gate's code generation only

High-water mark of the borrowed stack after every leg: 64,972 B of 262,144 B, canary intact. The caller's own
stack across the hashing, by fill scan: 23,132 B. That is the whole syscall chain in an unoptimised kernel plus
whatever interrupts arrived; the hashing itself is at most 2,664 B of it. It leaves about 9.6 KiB of a 32 KiB
stack. The scenario's kernel has 256 KiB thread stacks (it is a real-brain test kernel), so nothing was at risk
in the run, and the scenario fails above 24 KiB. **No release or product run was made**: there is no product
scenario with `signed-install`.

### 4.4 The residency daemon's heartbeat reads zero

The note asked for a heartbeat from the residency daemon across the contention legs. The daemon does not run in
the install test kernel. The legs show ticks on the BSP and waiter rounds instead (10,000-odd rounds with two
CPUs verifying, right verdicts).

### 4.5 `irq_xmm_preserve` and `kill_ready_in_kernel` were run as they are, not with the feature on

The note asked that they pass "with the feature on". Their kernels cannot take `signed-install` without an
install medium. They were run unchanged, to show no regression. The evidence that extended state survives
interrupts during a check is indirect: every verdict in `install_signed_stack` was right under preemption and
shootdowns.

### 4.6 A slip in an earlier commit

`117b4c269` broke workspace clippy (an undeclared `cfg` name in a host crate); it was not run then. Fixed in
`84ad304a9`, and removed altogether in `226d3e9e8`.

### 4.7 A second slip, found by the full host run

`tools/pq-logic-tests` pins which crates depend on `pq-core`. xtask has depended on it since `2cfdc0596` (before
this range), to sign the test images' manifest; I updated the matching guard in `signed-manifest-tests` then and
missed this one, because the whole workspace's tests were not run. Two tests failed. The guard's list now names
xtask, with the reason beside it, and its feature comparison leaves xtask out of the "without" side as it does
the other post-quantum crates. With that, the comparison reports no new feature change in any shared crate.
A second guard of the same kind, in `tools/signed-manifest-tests`, pins the exact text of the kernel's
`signed-install` feature line; `84ad304a9` added `inference-stack-wide-guard` to that line and the pin was not
updated. It now is. **Both edits change a guard's expectation**, so they are listed in section 6.

## 5. What was run

Local QEMU on `226d3e9e8` (merged with `main` `9e25c1640`), 2026-12-23, each scenario once:

| Scenario | Result | Failed attempts before it |
|---|---|---|
| `install_signed_stack` | pass | 0 |
| `install_signed_stack_marker_control` | pass | 0 |
| `install_signed_stack_window_control` | pass | 0 |
| `install_verify_only` | pass | 0 |
| `install_unsigned` | pass | 0 |
| `inference_stack_overflow_wide` | pass | 0 |
| `inference_stack_overflow` | pass | 0 |
| `inference_stack_kill` | pass | 0 |
| `inference_stack_shootdown` | pass | 0 |
| `install_refusals` | pass | 0 |
| `install_verify_only_control` | pass | 0 |
| `inference_stack_overflow_irq` | pass | 0 |
| `inference_stack_kill_control` | pass | 0 |
| `inference_stack_shootdown_control` | pass | 0 |
| `irq_xmm_preserve` | pass | 0 |
| `kill_ready_in_kernel` | pass | 0 |
| `real_lm_generate_boot` | pass | 0 |
| `install_fresh` | pass | 0 |

All 18 passed on the first attempt. The three `_control` scenarios pass by showing the failure they exist to show.

By hand, on `226d3e9e8`: `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings`
clean; kernel clippy `-D warnings` clean with default features, `signed-install`, `inference-stack`,
`inference-stack-wide-guard` and `installer`; SPDX headers on every new file. `cargo test --workspace --exclude neoplutarch-kernel --no-fail-fast`, final run: 197 result lines,
2,934 passed, 1 failed, 9 ignored; the one failure was the second guard in 4.7, fixed in the same commit as this
line, after which `signed-manifest-tests` passes 97 of 97 on its own. The first run of the day (without
`--no-fail-fast`) had stopped at `pq-logic-tests`, which is how the first guard was found.

## 6. Weakened or allowed, for the reviewer's standing item

| What | Why |
|---|---|
| `#[allow(clippy::duplicate_mod)]` on two module declarations in `tools/module-reclaim-logic-tests` | The layout file is included twice on purpose, once per extent, so the same functions are tested with both |
| `sha2` and `signed-manifest-core` at `opt-level = 3` in the dev profile | Approved in relay 984; consumers listed in section 3 |
| `phase9-data-driven-config` added to the stack scenario's kernel | The generation legs use the small fixture model, which that kernel otherwise refuses; the product image has the feature |
| `tools/pq-logic-tests`: xtask added to the list of crates that may depend on `pq-core`, and to the crates left out of the "without" side of the feature comparison | xtask signs and checks the test images' manifest; it is a host tool and is in no image (4.7) |
| `tools/signed-manifest-tests`: the pinned text of the `signed-install` feature line now includes `inference-stack-wide-guard` | The feature gained that entry in `84ad304a9` (4.7) |
| `neo-test-inference-kill` hooks moved behind `neo-test-inference-kill-hooks` | So two scenarios share them; `inference_stack_kill` enables it as before |

No test was removed, ignored or loosened, and no timeout or budget was raised.

## 7. Prior art and pitfalls

The CP table is section 3.1 of the design note (CP-63, 64, 65, 95, 30, 114, 66, 74, 2, 37, 73, 91, 111, 38, 41,
79), each with its discriminator; the scenarios above are those discriminators. Two things learned on the gate
that the bank might take, at the PM's choice of number:

- A depth bound argued from the largest frame is not a bound; a library sort recurses; and an optimised build
  can remove the very path being checked (here a missing bundle pin made the installer refuse early, and the
  signed check vanished as dead code), so a static check must fail when its entries are absent. This one does.
- A scenario that waits for "parked with the claim held" can catch an earlier park inside the claim itself. The
  wait must name the point it means.

## 8. Next

The build review (core SMP, cross-family), then the second half of 2b.3, which waits on the write-guard build.
