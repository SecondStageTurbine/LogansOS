<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.3, first half, the stack swap (Seat Q, 2026-12-23)

**Branch:** `claude/ot129-pq-2b-3a`. **Code head:** `226d3e9e8`; the commit that adds this file changes only this
file and two host test files (4.7), so every kernel and userland byte is that head's. **Order built:** the PM's of 2026-12-13 15:12 UTC, after relay 1009 cleared section 3.1 of
`docs/THINK-2026-12-13-ot129-2b3-install-admission.md` (revision 6, on `claude/ot129-pq-2b-think` at `b8575f2b5`).
**No PR was opened and no CI was dispatched**, as ordered. Every run below is local QEMU (TCG, 4 CPUs, no KVM).

**Relay 1026 (2026-12-24) failed the depth proof and the validation closure.** Section 9 is the answer to it.
Where it replaces something in sections 2, 4 and 5, those sections say so; their text is otherwise left as the
reviewer read it.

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
| Call-chain depth check and untouched-gap bound, each profile's final code generation | **Not met.** Relay 1026 failed the declared account; the check now fails on it (9.2, 9.3) | `tools/xtask/src/stack_depth.rs`; `cargo xtask stack-depth` |
| Marker-only hook with its three asserted predicates | Done | `kernel/src/installer.rs` (`test_park`): refuses to park unless `park_holds == 0`, `park_owns_state` false, `admission_section` false |
| Per-syscall interrupt-state assertions, LIST as the window-removed control | Done | `install_signed_stack`, `install_signed_stack_window_control` |
| Device-park positive leg | Done | `install_signed_stack`, leg `device_wait` |
| High-water and canary | Done in the gate's code generation and, since relay 1026, the product's (9.4) | `install_signed_stack` |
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

*Relay 1026 ruled on this departure: FAIL (F1). The account is gone and the check fails instead; the figures
below that include a reserve are withdrawn. See 9.2 and 9.3.*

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

*Since relay 1026 there is a run at the product's code generation: 9.4.*

High-water mark of the borrowed stack after every leg: 64,972 B of 262,144 B, canary intact. The caller's own
stack across the hashing, by fill scan: 23,132 B. That is the whole syscall chain in an unoptimised kernel plus
whatever interrupts arrived; the hashing itself is at most 2,664 B of it. It leaves about 9.6 KiB of a 32 KiB
stack. The scenario's kernel has 256 KiB thread stacks (it is a real-brain test kernel), so nothing was at risk
in the run, and the scenario fails above 24 KiB. **No release or product run was made**: there is no product
scenario with `signed-install`.

### 4.4 The residency daemon's heartbeat reads zero

*Since relay 1026 the daemon runs in the contention legs and its heartbeat is asserted: 9.4.*

The note asked for a heartbeat from the residency daemon across the contention legs. The daemon does not run in
the install test kernel. The legs show ticks on the BSP and waiter rounds instead (10,000-odd rounds with two
CPUs verifying, right verdicts).

### 4.5 `irq_xmm_preserve` and `kill_ready_in_kernel` were run as they are, not with the feature on

*Wrong on one point, and corrected since relay 1026: their kernels can take `signed-install`; what they needed
was a trust anchor at build time. They now run with the feature on, with the extended-state switch test: 9.4.*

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

## 9. Relay 1026: the answer

Reviewer's RETURN: `Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-chad.md` on `main`. Verdict: FAIL the depth
proof and the validation closure; no overflow was observed. I agree with F1, F2 and F3 as findings about the
check. `main` was merged in first (9.6).

### 9.1 What changed, in one table

| Finding | State | Where |
|---|---|---|
| F1: unresolved asynchronous chains accepted | The check **fails** on them; no stand-in number | `tools/xtask/src/stack_depth.rs:1085` to `:1176` |
| F1: an interrupt frame larger than the stack and its guard accepted | The gap takes the largest frame recorded anywhere in the image | `stack_depth.rs:1245`, `:1273` |
| F2: hashing not bounded for the whole caller chain | Bounded from the base of the caller's stack, with an interrupt on top, against 32 KiB | `stack_depth.rs:852` (`above`), `:1331` |
| F3: unannotated assembly guessed | A reviewed account, held to the code, or no number | `stack_depth.rs:80`, `:96`, `:660` |
| 4.3: no optimised run | `install_signed_stack_product` | `tools/xtask/src/main.rs:6448`, `:10576` |
| 4.4: heartbeat not asserted | Asserted in both contention legs | `kernel/src/test_harness.rs:51000`, `:51611`, `:51774`, `:51882` |
| 4.5: IRQ and ready-kill not run with the feature | Three `_signed` scenarios | `kernel/Cargo.toml:1913`; `main.rs:4621`, `:10567` |
| Item 3 wording | 9.5 | |
| Item 8 list | 9.7 | |

### 9.2 The check, as it now is

**F1.** Every function that ends in `iretq` is classified: a maskable interrupt's entry (the timer, the
`_interrupt_entry` and `_ipi_entry` stubs), an exception's entry, or a return to ring 3. Anything else that ends
in `iretq` fails. Each maskable entry is bounded as a whole: its register saves and frame (an account, F3), one
extended-state area, and its handler's entire call chain. An entry that cannot be bounded is a failure; the
reserve is then reported as not bounded and no total includes one (`stack_depth.rs:1127`, `:1174`). A handler
found by name with no stub above it also fails (`:1143`). The reviewer's two inputs are tests and fail:
`reviewer_f1_an_unresolved_call_from_an_oversized_timer_frame_fails` (`:1697`) and
`reviewer_f1_a_recursive_timer_handler_fails` (`:1755`).

**F2.** `Graph::above` computes the deepest chain of direct callers from a stack's base down to the call into
`check_inventory`. The total against the thread stack is that, plus the hashing's own chain, plus the reserve.
A chain of callers is only known if every way into each caller is a direct call, so it fails on: a caller (or
the target) whose address is stored in the image's data or loaded by its code; a caller with no caller that is
not a stack's base (`syscall_entry` is the one base named); a cycle among the callers; a caller whose frame or
stack pointer has no account. The image's data is scanned for code pointers at every byte offset
(`code_pointers_in_data`, `:553`). The reviewer's input is a test (`:1816`): 16,000 under 20,000 fails with the
exact total.

**F3.** A function with no recorded frame gets a number only from an account in `ASSEMBLY` (`:96`), and the
account is checked against the code each run: the body may push and subtract no more than the account says, may
not grow the stack inside a loop, reserves an extended-state area exactly when the account says so, and loads
`rsp` only by the instructions the account lists. A compiled function gets no allowance from an account by
having a matching name. The reviewer's loop is a test (`:1925`): it fails with no account, and still fails under
an accounted name. Accounts exist for the timer's entry, the device and IPI entries, the syscall entry, the two
extended-state helpers and the three context switches. I read each against the product kernel's disassembly;
the check holds each to both code generations on every run.

Two things in the old check were bugs of the same family and are fixed: an `andq` with a negative immediate was
not recognised as a constant alignment, and an operand's trailing `# symbol` comment hid a write to `rsp` from
the parser, so the entry stubs' `sub FPU_SAVE_AREA_SIZE, %rsp` was never seen at all.

**What the check takes on trust, printed on every run:** the extended-state area is 832 bytes (what CPUID
reports for x87, SSE and AVX, the one mask the kernel enables; the kernel refuses no larger report); a thread
stack is 32,768 bytes; one interrupt at a time on a stack. The last is not proved: a lock's conditional `sti`
(restore the saved state) cannot be told from an unconditional one in disassembly. For each bound that holds,
the check prints how large the area could be before it stops holding.

### 9.3 What the honest check says about the kernel: NOT BOUNDED

Run on both code generations at this head. **It fails on both, and that is a design question for the PM and
J.c., not something this rung changed.** No kernel code was touched to make it pass.

Bounded:

| | Gate (dev) | Product |
|---|---|---|
| Anchor entry, with the switch | 61,376 B | 93,024 B |
| Manifest entry, with the switch | 63,040 B | 94,688 B |
| of the borrowed stack | 262,080 B | 262,080 B |
| Largest frame recorded in the image; gap against 1,048,576 B | 43,640 B; 43,648 B | 51,832 B; 51,840 B |
| Hashing: callers above it from `syscall_entry` | 20,143 B, 15 frames | 7,375 B, 4 frames |
| Hashing: its own chain | 2,664 B | 1,368 B |
| Hashing: synchronous total of a 32,768 B thread stack | 22,807 B | 8,743 B |
| Interrupt entries bounded | 6 of 9, at most 1,687 B each | 6 of 11, at most 1,223 B each |

Not bounded, with every reason the check gives:

| Entry | Gate (dev) | Product |
|---|---|---|
| `timer_isr_entry` | 34 reasons | 22 reasons |
| `reschedule_ipi_entry` | `sched::exit` and a scheduler closure never return | `sched::exit` never returns |
| `ahci_msi_interrupt_entry` | an indirect call in a lazy initialiser | the same, inside `spin::Once` |
| `xhci_msi_interrupt_entry` | bounded (1,511 B) | three indirect calls inside `spin::Once` |
| `i2c_hid_interrupt_entry` | not in this build | 21 reasons, the timer's set |

The timer's reasons, by kind (the handler runs the scheduler, which reaps, frees and logs):

- **recursion:** the frame allocator (`Zone::allocate_block`, `free_block`), drop glue for `Box<Thread>` and
  `Arc<Socket>`, `serial::_print`, `yield_now_recording`, BLAKE3's `compress_subtree_wide`;
- **indirect calls:** the block log sink's device calls, `core::fmt::write`, drop of `dyn Inode` and of an
  accelerator's storage, lazy initialisers of five tables;
- **never returns, not a panic:** `sched::exit` and two scheduler closures;
- **assembly with no account:** seven BLAKE3 routines.

So the capacity claim for the borrowed stack stands on the synchronous chains only: at most 94,688 B used of
262,080 B, leaving 167,392 B for an interrupt whose depth this check cannot state. The same handlers run today
on every 32 KiB thread stack, on top of whatever that thread was doing, with the same absence of a bound; that
is where the exposure is smallest in margin (9,961 B left in the dev kernel's install syscall), and it is on
`main`, not introduced here. Whether an overflow is caught rather than silent is a separate property and it
holds: no frame in either image is within a factor of twenty of the 1 MiB extent.

**The ways forward I can see, for the decision** (none started):

1. Bound the handlers for real: make the timer's path free of recursion and of unresolved indirect calls (reap
   and free outside the interrupt, a table of the log sink's possible targets the check can read). Deep work in
   the scheduler and allocator; SMP-core.
2. Give interrupts their own stack while a thread is on a borrowed or nearly full stack, so the handler's depth
   is charged to a stack sized for it. Changes the entry stubs and the switch; SMP-core.
3. An enforced budget instead of a derived bound: the entry stub checks the room left below the interrupted
   stack pointer and halts with a named message if it is under a fixed reserve, and the handlers' high-water is
   measured against that reserve in the gate. That turns "cannot be bounded" into "is stopped, by name, before
   it can matter", which is fail-stop but not a proof of availability.
4. Accept the residual explicitly: record that handler depth is unbounded by analysis, that the guard makes an
   overflow a halt and not corruption, and that the measured high-water is the evidence. That amends the design
   note's requirement and is J.c.'s to decide.

A cap on the extended-state area at boot (refuse to bring a CPU up if CPUID reports more than the account) would
remove one of the three things taken on trust. It is one comparison in `arch/x86_64/fpu.rs`; I did not add it.

### 9.4 The section 4 points

**4.3, the optimised run.** `install_signed_stack_product` is the same scenario and the same kernel features
with the kernel built as the product image's is: opt-level 3, one codegen unit, core's UB checks off
(`PRODUCT_CODEGEN_SCENARIOS`). It is the test kernel at the product's code generation, not the product's feature
set: a product-featured kernel does not run the test harness.

| Measured, one run each | Gate (dev) | Product code generation |
|---|---|---|
| High-water of the borrowed stack, canary | 64,160 B, intact | 95,664 B, intact |
| Static bound for the same chain, without an interrupt | 63,040 B | 94,688 B |
| Caller's stack across the hashing (fill scan) | 23,132 B | 9,472 B |
| Verdicts wrong under contention | 0 | 0 |

Both high-water marks are above the static synchronous bound by about a thousand bytes: that is an interrupt's
entry and handler on top of the deepest frame, which is what the reserve is for.

**4.4, the heartbeat.** The residency daemon parks until it is kicked, so a counter read around a leg said
nothing. The scenario now starts the daemon for the two contention legs and the waiting thread kicks it at every
poll, noting the heartbeat each time it finds the stack held (`wait_with_daemon`). Asserted: with two CPUs
verifying, at least one whole daemon cycle between two instants at which the stack was held; behind a holder
parked on the stack with a second arrival waiting, at least two. Measured: 96 and 4, 4 (dev); 20 and 4, 4
(product). **Shown to fail:** with the daemon not started (a local edit, not committed) the scenario fails with
`reason=stack_daemon_heartbeat_stalled_under_contention`.

**4.5, with the feature on.** `irq_xmm_preserve_signed`, `kill_ready_in_kernel_signed` and
`xsave_ymm_context_switch_signed` are the three existing discriminators, unchanged, on a kernel with
`signed-install` on (the wide guard, the install arms under the marker). All three pass. What they show is that
the feature leaves those batteries intact. They do not interrupt a signature check at its deepest instruction
with a register pattern live; nothing here does (9.7).

### 9.5 Item 3: what a forced kill frees

"Frees both stacks exactly once" is the relay line's wording (`Plans/RELAY-QUEUE.md`, relay 1026), not this
build's, and the reviewer is right that it describes something that must not happen. There is one borrowed
stack for the whole kernel. Its 64 frames are allocated at boot and never freed. A kill releases the **lease**
on it, once, by the holder's own `Held` going out of scope after its check returns; and the thread's own kernel
stack is reclaimed once, by the reaper, after the thread has switched off it. Nothing outside the holder
releases the lease, and nothing frees the borrowed stack.

### 9.6 The merge

`main` at `ae3d866f5` was merged in. Rung 2a had landed there (`0e2420cc1`) as a rebased copy of this branch's
own 2a commits, so eleven files conflicted as added on both sides. Each was compared between this branch's 2a
tip (`c5edbbf3b`) and `main`: the ten code files are identical there, so this branch's later text was kept; the
2a design note differs by one sentence and takes `main`'s; the lockfile takes `main`'s and regains this
branch's three lines.

### 9.7 What the local scenarios do not cover (the reviewer's item 8, carried, with what has changed)

Still not covered:

- a bound for the handlers (9.3): F1 is answered by a check that fails, not by a bound;
- a sustained real-model generation against an install: the generation legs use the small fixture and two new
  tokens, not the product model at load;
- a real ring 3 `SYSCALL` and `IRET` around the install arms: the stand-in callers enter the dispatcher from
  kernel threads with interrupts off, which tests the arms but not the transition or user register patterns;
- forced migration of a holder with live frames on the borrowed stack, and unlike CPUs;
- an interrupt injected at each instruction of the switch and return, or exactly at maximum depth, with a
  register pattern live in the interrupted check;
- both fault classes in the overflow-under-interrupts scenario: its oracle accepts either and a run need not
  exercise both; and when it reports the timer's frame copy it does not check the saved instruction pointer;
- recovery from a panic (there is none: the kernel halts), an all-CPU halt proof, a per-allocation count of
  stack frees, a bound on kill latency when a device never completes, and starvation freedom of the yielding
  lock;
- a valid signed medium installed end to end, trust-record persistence and power-cut recovery: the second half
  of 2b.3.

Now covered, since the review: the optimised code generation's high-water and canary; the daemon's heartbeat;
the IRQ, ready-kill and extended-state batteries with the feature on.

Each scenario was run once per head. That is one observation each, not a rate.

### 9.8 Weakened or allowed in this answer, for the standing item

| What | Why |
|---|---|
| The extended-state account went from a 16 KiB ceiling to 832 B | The ceiling was a guess that made two areas alone fill a thread stack; 832 is the architectural size for the mask the kernel enables. It is printed as taken on trust, with the room each bound has |
| The old test `assembly_without_a_recorded_frame_counts_what_it_pushes` is removed | It asserted the behaviour F3 fails. `reviewer_f3_assembly_without_an_account_fails` and `an_account_holds_the_assembly_to_it` replace it |
| The rule "the hashing's own chain is under half a thread stack" is removed | Replaced by the whole chain against the whole stack, which is stricter |
| `cargo xtask stack-depth` now exits non-zero on this kernel | That is F1's answer. It is a command, in no gate |
| The three `_signed` scenarios' kernels are built against the test root | They install nothing; a `signed-install` kernel needs an anchor to compile |
| Exceptions are listed, not bounded | A fault inside a check or the hashing is a fault in that code and stops the machine; the design note's "machine check's depth is part of the reserve" is not implemented. Say if it should fail instead |
| Kernel clippy with a `neo-test-*` feature fails on dead code | So does `main`'s base feature, with the same 15 errors (`neo-test-irq-xmm-preserve`); those configurations are not linted in the gate |

No test was ignored or loosened, and no timeout or budget was raised.

### 9.9 Pitfalls consulted for what this answer touches

Only test and host code changed, so the classes are few: **CP-63** (a waiter must not stall the daemon: now
asserted, 9.4); **CP-74** (a depth bound is per chain and must fail when it cannot be made: 9.2); **CP-38 and
CP-41** (extended state across an interrupt: the `_signed` runs); **CP-95** (a kill of a thread Ready in a
syscall: `kill_ready_in_kernel_signed`). One for the bank, at the PM's choice of number: *a tool that prints
"declared, not derived" and still exits zero has not failed; and a disassembly parser that drops what it cannot
parse turns an unknown into a pass.*

### 9.10 What was run for this answer

Local QEMU (TCG, 4 CPUs) on the tree of this commit, 2026-12-24, each scenario once. **23 of 23 passed on the
first attempt:** `install_signed_stack`, `install_signed_stack_product`, `install_signed_stack_marker_control`,
`install_signed_stack_window_control`, `irq_xmm_preserve_signed`, `kill_ready_in_kernel_signed`,
`xsave_ymm_context_switch_signed`, `irq_xmm_preserve`, `kill_ready_in_kernel`, `xsave_ymm_context_switch`,
`install_verify_only`, `install_verify_only_control`, `install_unsigned`, `inference_stack_overflow`,
`inference_stack_overflow_wide`, `inference_stack_overflow_irq`, `inference_stack_kill`,
`inference_stack_kill_control`, `inference_stack_shootdown`, `inference_stack_shootdown_control`,
`real_lm_generate_boot`, `install_refusals`, `install_fresh`. The four `_control` scenarios pass by showing the
failure they exist to show. One further run, on a local edit that is not committed, failed as intended (9.4).

By hand, the close-gate's parts (the script needs Docker, which this container lacks):

- `cargo fmt --all --check`: clean.
- `cargo test --workspace --exclude neoplutarch-kernel --no-fail-fast`: 199 result lines, 3,001 passed, 0
  failed, 9 ignored (none of the nine is this branch's).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- Kernel clippy `-D warnings`: clean with default features and with `signed-install`.
- `cargo xtask shard-coverage 8`: 613 scenarios, each in exactly one shard.
- `cargo test -p xtask stack_depth`: 27 passed (12 before this answer; one removed, 16 added).
- `cargo xtask stack-depth`: **exits 1 on both code generations**, as 9.3 describes.
- No new source file, so no new SPDX header.

No CI was dispatched and no PR was opened.

## 10. Relay 1030: the second answer (checker only)

Reviewer's RETURN: `Plans/RETURN-2026-12-24-ot129-2b3a-depth-recheck-chad.md` on `main`. F1, F2, 4.3, 4.4, 4.5
and the list in 9.3 are closed. Open were F3 (two ways of lowering `rsp` that no account was held to), the
machine check (absent from the inventory), and the premises. This answer changes one file,
`tools/xtask/src/stack_depth.rs`. No kernel code, test harness or scenario changed, so no QEMU run was repeated.

### 10.1 F3: every constant lowering of `rsp` is read

The parser no longer waves through an instruction for its mnemonic (`stack_depth.rs:486`):

| Instruction into `rsp` | Now |
|---|---|
| `add $-n` | A subtraction of `n` |
| `sub $-n` | Raises `rsp`; nothing counted |
| `lea -n(%rsp)` | A subtraction of `n`. With an index register: a run-time move, which fails |
| `and $-2^k` | An alignment: up to `2^k - 1` bytes, added up per function |
| `and` with any other mask | A run-time move, which fails |
| `mov %rbp` and `lea -n(%rbp)` | Allowed only after the function has done `mov %rsp, %rbp`; `n` is held to the frame |
| `lea +n(%rbp)`, `xchg` with `rsp` | A run-time move, which fails |
| `pop %rsp` | Allowed once per stack switch of the accounted shape in the same function; otherwise fails |

An account gains `align`, the total alignment its function may apply, and is held to it (`:836`); what was
"pushes" now holds every constant lowering. A compiled function's recorded frame gains its own alignment, and
`rsp` set further below its frame pointer than its frame goes fails. The gap takes the largest single step of
any kind. The reviewer's two inputs are tests and fail: `reviewer_f3_an_alignment_wider_than_the_account_fails`
(`:2259`) and `reviewer_f3_a_downward_lea_is_held_to_the_account` (`:2284`). Each form in the table has a case in
`every_way_of_lowering_the_stack_pointer_is_read` (`:2305`).

On the two real kernels this changes no figure and adds no failure: no function in either image aligns by more
than its account, and none uses the refused forms.

### 10.2 The machine check: the inventory is the interrupt table

The inventory no longer starts from functions that end in `iretq`. It starts from the function that fills the
interrupt table (`IDT_BUILDER`, `:237`): every code address that function loads is an installed handler
(`:1273`). The assembly stubs are loaded through words of data, so the image's data is read for them; and since
the kernel is position-independent, **a pointer in its data is written at load from a relative relocation, and
the file's bytes there are zero**. The check now reads those relocations. That also repairs something I claimed
in 9.2 and had not delivered: the scan for "a caller reached through a pointer" (F2) saw only pointers present
in the file's bytes. With relocations read, the hashing's caller chain is unchanged on both kernels: none of its
callers is pointed at.

Each installed entry is then one of:

- a maskable interrupt's entry: bounded, as before;
- **the machine check, or the shutdown's stop IPI** (`ARRIVES_AND_HALTS`, `:243`): asynchronous, on the
  interrupted stack, never returns. Bounded like an interrupt, and part of the reserve; not bounded is a failure;
- the non-maskable interrupt and the double fault (`OWN_STACK`, `:247`): counted, and **taken on trust** as
  having stacks of their own, because the stack index is written into the table at run time;
- a synchronous fault: counted, not in the reserve;
- anything else the builder loads: a failure.

In the other direction, a function that ends in `iretq` and that the table does not reach fails if anything in
the image holds its address, and is reported as "not installed" if nothing does (`:1380`). That found something:
**the `virtio_blk` and `virtio_accel` stubs, and in the dev kernel the `xhci` stub, are in the image and not
installed in these builds.** Section 9.3 counted them as bounded entries. They cannot arrive, so they are no
longer counted. A machine-check handler that no installed entry reaches fails by name (`:1402`), which is the
reviewer's fixture: `reviewer_h_a_machine_check_path_is_part_of_the_reserve` (`:2188`).

What it says about the kernel:

| | Gate (dev) | Product |
|---|---|---|
| Installed entries | 24 | 28 |
| Maskable, bounded | 3: shootdown, NVMe, spurious (at most 1,687 B) | 4: those and `i8042` (at most 1,223 B) |
| Maskable, not bounded | 3: timer, reschedule, AHCI | 5: those, xHCI, I2C-HID |
| Machine check | **not bounded**: `machine_check` never returns and is not a panic path | 479 B: its shim (79) and its own frame (392) |
| Synchronous faults; own-stack entries | 15; 2 | 16; 2 |
| Stubs in the image, not installed | 3 | 2 |

The product figure needs its limit said: in that build `machine_check` calls only panic entry points, and the
check does not follow a chain into the panic handler (an overflow on a path that is already a halt is a halt).
So 479 B is the handler's frame before it starts to halt, not the depth of the halt's printing. In the dev build
the handler reaches `fatal_kernel_trap`, which is not a panic entry by name, and the check refuses it. The
machine check is therefore one more entry with no bound in the dev kernel, beside the five in 9.3.

### 10.3 The premises

- **One interrupt at a time:** still printed as taken on trust, still not proved. The reviewer's fixture (a
  timer handler that does `sti; nop; retq`) is a test that passes with no failure and says so in its name and
  comment: `reviewer_g_nesting_is_a_premise_the_check_prints_and_does_not_prove` (`:2406`).
- **Own stacks for the non-maskable interrupt and the double fault:** a fourth premise, now printed.
- **832 bytes:** unchanged, still not enforced. The cap is not added; the PM has asked for a note on it first.

### 10.4 Corrections to section 9

- 9.2 said the image's data is scanned for code pointers. It was, but in a position-independent image that
  finds almost none. Fixed in 10.2.
- 9.3's table said 6 of 9 (dev) and 6 of 11 (product) entries are bounded. Three and two of those are stubs
  that are not installed. Of installed maskable entries, 3 of 6 and 4 of 9 are bounded.
- 9.3 said catching an overflow "holds" because the largest recorded frame is small. The reviewer is right that
  recorded frames alone did not cover assembly. With 10.1 the gap covers every constant step in assembly too
  (largest: 895 B, an entry stub's alignment and extended-state area), and fails on any run-time one outside an
  account. It still rests on the 832-byte premise.

### 10.5 Weakened or allowed in this answer

| What | Why |
|---|---|
| The test `an_iretq_this_check_does_not_know_fails` is replaced by `the_inventory_is_what_the_interrupt_table_installs` | The rule it tested changed: an `iretq` function fails only if something holds its address. The new test covers both outcomes, an unknown installed entry, and no table |
| An interrupt stub nothing refers to is "not installed", not a failure | It cannot be entered. Before, such stubs were counted as bounded entries |
| A halting handler's chain is not followed into the panic handler | The existing rule (`PANIC_PATHS`), now also deciding the product machine check's figure; said in 10.2 |

No test was ignored, and no budget or timeout was raised.

### 10.6 What was run

- `cargo test -p xtask`: 358 passed, 0 failed, 1 ignored (main's). The depth check's own: 34 (27 before; one
  replaced, seven added).
- `cargo clippy -p xtask --all-targets -- -D warnings`: clean. `cargo fmt --all --check`: clean.
- `cargo xtask stack-depth --elf` on both kernels built for section 9 (the kernel is unchanged since): exits 1
  on both, with 4 failures (dev) and 5 (product), as the table in 10.2 gives.
- Nothing else: no kernel build, no QEMU, no workspace-wide run. Only this one host file changed.

### 10.7 Relay 1035: `leave`, and the machine check is not bounded on either kernel

Reviewer's RETURN: `Plans/RETURN-2026-12-24-ot129-2b3a-depth-recheck2-chad.md` (branch
`codex/ot129-2b3a-depth-recheck2-chad`). The two F3 inputs of relay 1030 are closed and F2 stays closed with
relocations read. Two things were open; both are answered in the checker only.

**`leave`.** It is `mov %rbp, %rsp; pop %rbp` in one instruction with no `rsp` operand, so the parser did not
see it. It now follows the explicit restore's rule: allowed only in a function that has set its frame pointer,
otherwise a run-time move, which fails. `enter` is read too (it sets the frame pointer and lowers `rsp` by its
operand; a nesting level other than zero fails). The reviewer's input is a test,
`reviewer_f3_a_leave_without_a_frame_pointer_fails`, for both spellings. No function in either kernel is newly
refused.

**The machine check (h).** Section 10.2 reported 479 B for the product kernel and said that figure stops where
the panic begins. The reviewer rejects stopping there, and is right: the panic handler prints, draws and
flushes on the interrupted stack, and a prefix of the path is not its depth. The check no longer offers the
prefix as a bound. For a handler that arrives and halts, if the chain ends in a panic the result is NOT
BOUNDED, with the reason and the prefix stated as a prefix (`stops_at_a_panic`). I did not try to bound the
panic handler: that is the same unbounded printing and formatting the timer's path already fails on.

As the rules stand, **no handler that arrives and halts can be bounded by this check**: a function that never
returns is refused unless it is a panic path, and a panic path is not followed. So the honest result is:

| Arrivals with no bound | Gate (dev) | Product |
|---|---|---|
| Maskable interrupts | timer, reschedule, AHCI | timer, reschedule, AHCI, xHCI, I2C-HID |
| Machine check | yes: `machine_check` never returns and is not a panic path | **yes**: its halt is a panic; 479 B down to the panic's entry |
| Failures printed | 4 | 6 |

That is the case for giving the machine check a stack of its own (an IST slot, as the non-maskable interrupt
and the double fault have) in the work item J.c. is deciding: on its own stack it leaves this reserve
altogether, and no bound of its halt is needed here. Until then the machine check is one of the unbounded
arrivals on both kernels.

The reviewer's input (a 392-byte handler whose panic entry has a 65,536-byte frame, which printed 479 bytes and
passed) is now in `reviewer_h_a_machine_check_path_is_part_of_the_reserve` and fails.

**Changed expectation, for the standing item:** that test used to assert that a machine-check handler halting
in a panic *is* bounded and sets the reserve. It now asserts the opposite. That is the reviewer's ruling, not a
loosening: the check refuses more than before.

Run for this: `cargo test -p xtask stack_depth`, 35 passed (34 before; one added); clippy on xtask and
`cargo fmt --all --check` clean; `cargo xtask stack-depth` on both kernels rebuilt at this head: exits 1, with 4
failures (dev) and 6 (product). No kernel code changed; no QEMU run was repeated.

### 10.8 The 832-byte figure is now the kernel's cap (2026-12-25)

PR #262 landed on `main` as `6e7aac8d8`: the boot CPU publishes no extended-state area larger than 832 bytes
and falls back to FXSAVE's 512 if CPUID asks for more. `main` was merged into this branch (two conflicts, each
this branch's addition and `main`'s side by side: the harness's `irq_xmm_preserve` scenario name, and xtask's
oracles).

The depth check no longer takes 832 on trust. It includes the kernel's `fpu_logic.rs` and uses
`XSAVE_AREA_CAP` itself, so the figure cannot drift from the rule that enforces it, and its report says so in a
line of its own. The one condition printed with it: a kernel built with the cap's kill-switch,
`xsave-area-uncapped`, which is never in an image. Three premises remain on the "taken on trust" line: a thread
stack is 32,768 bytes; the non-maskable interrupt and the double fault have their own stacks; one interrupt at a
time on a stack.

Run on the merged tree: `cargo test -p xtask`, 359 passed (the depth check's own: 35); clippy on xtask and
`cargo fmt --all --check` clean; `irq_xmm_preserve`, `irq_xmm_preserve_signed`, `xsave_area_over_cap` and
`install_signed_stack` in local QEMU, each once, first attempt; `cargo xtask stack-depth` on both kernels
rebuilt with the cap in them: every figure in 9.3 and 10.7 unchanged, exits 1 with the same 4 and 6 failures.
The other scenarios of 9.10 were not rerun after this merge.

## 11. The residual this rung lands with (2026-12-25)

J.c. has decided the open question of 9.3: "yes, go with the interrupt stack and guard pages as follow-on"
(recorded on `main`, `Plans/PM-STATE.md`, `2a84a86dc`). That is **OT-134** (a per-CPU interrupt stack and a
machine-check stack of its own) and, after it, **OT-135** (guard pages under kernel thread stacks). This rung
lands before them, with the gap stated here and in the design note.

**What is proved for this rung.** On both code generations: each signature check's call chain on the borrowed
stack (at most 94,688 B of 262,080 B); the hashing's whole caller chain from the base of the caller's stack
(22,807 B dev, 8,743 B product, of 32,768 B); every frame and every constant step in assembly against the 1 MiB
unmapped extent (largest 51,832 B); the extended-state area at the kernel's own cap.

**What is not.** What an asynchronous arrival adds on top of those. The check's list, as it is today:

| Arrival with no bound | Gate (dev) | Product | Why, in one line |
|---|---|---|---|
| `timer_isr_entry` | yes | yes | its handler runs the scheduler: recursion, indirect calls, `sched::exit`, unaccounted BLAKE3 assembly |
| `reschedule_ipi_entry` | yes | yes | `sched::exit` never returns and is not a panic |
| `ahci_msi_interrupt_entry` | yes | yes | an indirect call in a lazy initialiser |
| `xhci_msi_interrupt_entry` | not installed | yes | indirect calls in `spin::Once` |
| `i2c_hid_interrupt_entry` | not installed | yes | the timer's set |
| the machine check | yes | yes | it halts through code the check does not follow |

So the totals above are without a reserve: the borrowed stack has 167,392 B left for an arrival whose depth is
not stated, and a thread stack under the hashing has 9,961 B (dev) or 24,025 B (product). The same arrivals run
on every kernel thread stack today, with or without this rung. **OT-134 closes this list:** on their own
stacks these arrivals stop being charged to the interrupted stack, and the reserve becomes the entry stub's
frame, which the check bounds now. Until OT-134 lands, an overflow of the borrowed stack is still a named halt
on its guard, and (PR #268) an overflow of a thread stack is a named halt at the next timer tick or switch,
after the fact.

**The check as a report.** `cargo xtask stack-depth` no longer fails on that recorded list:

| Exit | Meaning |
|---|---|
| 0 | Every bound the check can make holds. Unbounded arrivals are printed and counted, and each is on the recorded list (`stack_depth::RECORDED_UNBOUNDED`) |
| 1 | A bound it made does not hold, or what it was given is wrong: an entry missing, an unknown installed handler, assembly that breaks its account (even on a recorded arrival), or the check could not run |
| 2 | Every bound made holds, and an arrival has no bound and is **not** on the recorded list: a new gap. With `--strict`, any unbounded arrival: what the gate asks for once OT-134 has landed, when the recorded list is emptied |

A recorded arrival does not excuse broken assembly: if the timer's stub pushes more than its account allows,
that is exit 1 although the timer is on the list
(`a_recorded_arrival_does_not_excuse_assembly_that_breaks_its_account`). On the two kernels today: exit 0, with
4 (dev) and 6 (product) unbounded arrivals, none unrecorded; `--strict` exits 2.

**Changed for the standing item:** the command went from "exits 1 on the unbounded arrivals" (9.3, 10.7) to
"exits 0 and lists them". That is a loosening of an exit code, by the PM's order and with the list recorded in
the tool; what the check refuses is unchanged, and `--strict` is the old strictness.

Run for this: `cargo test -p xtask`, 362 passed (the depth check's own: 38); clippy on xtask and
`cargo fmt --all --check` clean; the command on both kernels as above. No kernel code changed.


## 12. Relay 1044: three contract fails in the report, and what fixing the third one found

Relay 1044 (cross-family, range `0b36ad7f0..71106d68d`): not clear, three findings, all in the report's
classification. Each is fixed with the reviewer's own input kept as a test.

| Finding | What was wrong | Fix | Test |
|---|---|---|---|
| F1 | An arrival that **has** a bound dropped out of every capacity check as soon as another arrival had none: the reserve became "none" and took the bounded depth with it. A bounded arrival of 300,008 B exited 0 | The deepest bounded arrival is kept apart from the reserve. Every total is held to it when the reserve is unbounded, and each bounded arrival is also held, alone, to a thread stack | `reviewer_1044_f1_a_bounded_arrival_too_deep_fails_beside_a_recorded_one` |
| F2 | A direct call to an address the image has no function at was filed as a reason for a missing bound, which the recorded list then excused | It is a wrong input: a failure, on a recorded arrival too | `reviewer_1044_f2_a_call_to_a_missing_function_fails_on_a_recorded_arrival` |
| F3 | Exception handlers were recognised by a name's beginning and ending. A handler under a new name inside the namespace was counted as a synchronous fault and not looked at; one ending in `::machine_check` was filed under the recorded machine check | Every exception handler `idt.rs` installs is listed by its **whole** name (`EXCEPTION_HANDLERS`: two that arrive and halt, two with stacks of their own, fifteen faults). An installed exception entry must be, or reach through its shim, exactly one of them, or the check fails. The recorded list holds the machine check's whole name | `reviewer_1044_f3_a_handler_under_another_name_is_not_one_this_check_knows` |

Hard failures still come before exit 2, with `--strict` too (`cmd_stack_depth` tests the failures first).

**What F3's fix found, in the real product kernel.** The shutdown's stop IPI handler is
`kernel::arch::x86_64::cpu_stop::stop_ipi`: it is not in the `idt` namespace. Under the old name test it
therefore matched neither "arrives and halts" list entry, fell through to the default, and **was counted as a
synchronous fault**: the product build's report said "28 entries installed; 16 are synchronous faults", and
the stop IPI was one of the 16 that are not in the reserve. That was wrong: it is a maskable interrupt, installed through an
exception shim, it arrives on the interrupted stack, and it never returns. (The dev build has no stop IPI:
`power-stop-cpus` is a product feature.)

With whole names the check now says, on the product kernel:

- installed entries 28: **15** synchronous faults (was reported as 16), 2 with stacks of their own, and the
  rest arrivals;
- **7 unbounded arrivals, one of them not recorded: the stop IPI** ("`stop_ipi` never returns and is not a
  known panic path"). Exit code **2** on the product kernel, where section 11 said 0. The dev kernel is
  unchanged: exit 0, 4 unbounded arrivals, none unrecorded.

I did **not** add the stop IPI to the recorded list: that list is the residual the PM accepted, and widening it
is not mine to do. Two ways to close it, for the PM:

1. **Bound it.** In truth it is small: an EOI, then `cpu_stop::park`, which stores one byte and loops on
   `cli; hlt`. The check refuses it only because it refuses every function that never returns unless it is a
   panic path. A narrow rule would do: a function that never returns, makes only direct calls, and whose last
   stop is a `hlt` loop is a halt with a depth (its frames). That is new checker code and another re-check.
2. **Record it**, with the machine check, as an arrival that halts on the interrupted stack; OT-134's
   interrupt stack then has to count it (it is installed through an exception shim, so it is not one of the
   `swapgs_irq_entry` stubs the OT-134 note's census lists: that census needs it too).

Until one is chosen the product kernel exits 2, which is the report telling the truth.

**Also changed:** the reserve line, when unbounded, now says what the totals are held to (the deepest bounded
arrival: 1,687 B dev, 1,223 B product). The synchronous totals of sections 10 and 11 do not move.

Run for this: `cargo test -p xtask` 365 passed, 0 failed, 1 ignored (the depth check's own: 41); clippy on
xtask and `cargo fmt --all --check` clean; the command on both kernels' existing builds: dev exit 0 (strict 2),
product exit 2 (strict 2). No kernel code changed. Nothing weakened: the three fixes each turn an exit 0 into
an exit 1, and the product kernel's exit went from 0 to 2.

### 12.1 The stop IPI is bounded, not recorded (the PM's choice, 2026-12-25)

**The rule, and nothing wider.** A function that never returns is accepted as a halt with a depth only when
it makes direct calls only and either

- its **last instruction** (padding aside) is a jump back over a span that holds a `cli` and a `hlt` and
  holds no call and nothing that grows the stack; or
- its last instruction is a direct call to a function of that first kind (one level, no further).

Its depth is then computed like any other function's: its frame and its direct callees'. Every other function
that never returns is refused as before, unless it is a panic path (which is still not followed).

**On the product kernel:** the stop IPI is `shim` → `cpu_stop::stop_ipi` → `cpu_stop::park`: **495 B** below
the interrupted stack pointer, over 5 frames. The product kernel is back to 6 unbounded arrivals, all
recorded, exit 0 (`--strict` 2); the dev kernel is unchanged (it has no stop IPI). The recorded list is as the
PM approved it.

**A slip caught by its own test.** My first version let a halting function's callees be opened but did not
add them to its depth (the summing step skipped every function that never returns), so it reported 415 B for
the stop IPI: its shim and its own frame only. `a_halt_of_the_accepted_shape_has_a_depth` failed on exactly
that (256 where 320), and the summing step now includes a halt of the accepted shape. 495 B is the corrected
figure.

Tests: `a_halt_of_the_accepted_shape_has_a_depth`; `a_function_that_never_returns_any_other_way_is_still_refused`
(seven ways to miss the shape: no `hlt`; no `cli`; a call in the loop; a push in the loop; code after the
loop; the halting call not last; two levels down); `a_halt_loop_reached_through_an_indirect_call_is_refused`
(the call to it indirect; an indirect call inside it). The existing
`a_diverging_function_must_be_a_known_panic_path` still passes.

Run: `cargo test -p xtask` 368 passed, 0 failed, 1 ignored (the depth check's own: 44); clippy on xtask and
fmt clean; the command on both kernels' existing builds as above. No kernel code changed. **Loosened, by the
PM's order:** one shape of non-returning function now gets a bound where before it was refused.

### 12.2 Relay 1048: the halt's closing jump must be unconditional

Relay 1048 (re-check of `71106d68d..61dfd7b51`): F1 to F3 closed; one finding on the halt rule of 12.1. It
accepted a loop closed by a **conditional** branch. The reviewer's input: `cli; hlt; xor eax, eax; jne` back
to the top, followed by another symbol that returns. After an NMI wakes the `hlt`, the `xor` sets the zero
flag, the branch is not taken, and execution falls through and returns: not a halt, and the check gave it a
depth.

Fix: the jump that closes the loop must be an unconditional `jmp`, it must be the function's last
instruction, and no other branch in the function may land beyond it, so nothing after the loop can be
reached by any edge. The parser now keeps which jumps are unconditional (it had kept only source and
destination).

Tests: `reviewer_1048_a_halt_loop_closed_by_a_conditional_branch_is_refused` (the reviewer's input; the same
body with `jmp` accepted; a branch that lands past the closing jump refused) and
`reviewer_1048_a_false_halt_as_the_stop_ipi_is_an_unrecorded_gap` (the reviewer's whole-report form: under
the stop IPI's real name it gets no bound and is an arrival that is not recorded).

Not changed, and said: the general test for "never returns" (no return instruction, no jump out) still does
not look for a fall-through off the end of a function. For a halt that is now closed by the rule above; for
a panic path it does not matter to a bound, since a panic path is not followed and is given no depth.

Real kernels, existing builds: unchanged from 12.1. Product: the stop IPI 495 B over 5 frames, 6 unbounded
arrivals, all recorded, exit 0; dev exit 0. Run: `cargo test -p xtask` 370 passed, 0 failed, 1 ignored (the
depth check's own: 46); clippy on xtask and fmt clean. Nothing loosened: this narrows 12.1's rule.

### 12.3 Main merged (with the stack canary, #268), and what that changed in the check

Merged `origin/main` at `883f8424d` (it now has #267 and #268). No conflicts. Two things in the check had to
follow the canary, and both are checker-only:

1. **A thread stack is 64 bytes smaller.** The canary occupies the stack's lowest 64 bytes, so the capacity
   the check holds the hashing and each bounded arrival to is `32 KiB − 64 = 32,704 B`, taken from the
   kernel's own constant (`sched::stack_canary_logic::BYTES`, included as the cap and the inference-stack
   layout are). The totals do not move: hashing 22,807 B (dev) and 8,743 B (product), now "of 32,704".
2. **The check caught the canary's own failure path, correctly.** `stack_canary::overflowed` loads the
   timer stack into `rsp` at run time, and the timer's handler reaches it, so both kernels failed with "the
   stack pointer is set at run time in `kernel::sched::stack_canary::overflowed`". That is the rule working:
   nobody had accounted for that move. It now has a reviewed account, **by whole name and held to its
   shape** (`LEAVES_ITS_STACK`): the function never returns, makes direct calls only, moves the stack
   pointer exactly once, the move comes straight after a `cli`, and its last instruction is a direct call.
   What follows the move is on another stack and is a halt. Any other run-time move of the stack pointer,
   and that shape under any other name or with any part missing, is still a failure
   (`the_one_reviewed_way_to_leave_a_stack_is_held_to_its_shape`: the shape accepted, eight ways refused).

   What this does **not** count: on that path, before the move, the function's own frame (16 B in the
   product build, about 120 B unoptimised, section 10 of PR #268) and, unoptimised, one small helper call
   are on the interrupted stack and are not added to the timer's depth, because a function that never
   returns is not followed. The timer's arrival is unbounded and recorded in any case.

On the rebuilt kernels: dev exit 0, 4 unbounded arrivals, none unrecorded; product exit 0, 6 unbounded, none
unrecorded, the stop IPI 495 B; `--strict` 2 on both; entries and gap as in section 10.8.

3. **The canary caught this rung's own measurement, and it was right to.** The scenario's caller-stack
   measurement (`signed_install::witness::measure_caller_stack`) fills the unused part of the calling
   thread's stack with a marker before the hashing and scans it afterwards. It filled from the stack's
   lowest byte, which is now the canary: on the merged tree `install_signed_stack` and
   `install_signed_stack_product` stopped with `kernel thread stack overflow: thread 13 'list' ... canary
   word 3 ... holds 0xa5a5...` at the next timer tick. Nothing overflowed; test code wrote over the canary.
   The fill now starts above the canary. This is scenario instrumentation only (the function exists in
   `neo-test` builds).

Run on the merged tree (`883f8424d` merged), local, first attempt each: `install_signed_stack` and
`install_signed_stack_product` pass after that fix (product: high-water 95,424 B of 262,144, canary intact;
caller stack across the hashing 9,568 B); `irq_xmm_preserve_signed`, `kill_ready_in_kernel_signed`,
`xsave_ymm_context_switch_signed`, `kthread_stack_overflow`, `kthread_stack_overflow_exhausted` pass. The
23-scenario set of section 9 was **not** rerun (the PM: the PR's own full run covers it). `cargo test -p
xtask` 378 passed, 0 failed, 1 ignored; clippy on xtask clean; kernel clippy clean
with `signed-install`, and with `signed-install` and the canary's kill-switch; fmt clean.

### 12.4 Relay 1053: one property for "never returns", everywhere (the root, not another shape)

Relay 1053 (re-check of `61dfd7b51..b6ed30ed2`): the conditional-jump finding closed; two open, one root. F1:
a wrapper whose last instruction calls a real halt loop was accepted although a branch skips the call and
control runs into the next symbol's `ret`. F2: a function was inferred to be a panic path from "has no
return instruction" and its callees' names, with a path round the panic call that runs into a returning
function with a 256-byte frame, which the bound then omitted. Both came from one test, "no return
instruction and no jump out", standing in for "never returns". That test is gone.

**The property.** For every function the check records what control does after each instruction (next;
return; `ud2`; direct call; `jmp`; conditional branch; jump table; unknown jump) and computes, over **every
path from the entry**, the ways control can leave: a return, an unknown jump, a direct jump to another
function, or **running past the last instruction into the next symbol**. Then:

- **`never_returns`**: no return and no unknown jump is reachable, and every way out (a jump to another
  function, running into the next symbol) goes to a function that also never returns. A direct call to a
  never-returning function ends its path; any other call, an indirect call included, is taken to return.
  `hlt` and `int3` are not ends: an interrupt, or the breakpoint handler, comes back to what follows.
- It is the **greatest** set consistent with that rule, not the least. The least cannot enter a cycle, and
  there is a real one: the panic handler's own overflow checks call the panic entry again. The greatest is
  sound: if a member did return in some run, the first member to do so made no call to a member that had
  returned, so its path to `ret` passes only calls to non-members and that `ret` is reachable in the
  analysis, which would have struck it out. (The comment in `Graph::settle` carries the same argument.)
- Nothing qualifies **by name**. The panic list's names also match functions that check and return
  (`precondition_check`); a first attempt that seeded the set by name made every caller of one "never
  return", and was dropped.
- **`ends_here`**: `never_returns`, and the function does not hand control on by a jump out or by running
  into the next symbol. A function that never returns only because of where it jumps to is followed there.
- **Running off the end is an edge**, like a jump to the next symbol: that symbol is followed and its depth
  is in the bound. With no symbol after it, the function is a wrong input and fails.

**Every place the check stops following a function, and what it now requires:**

| Place | Before | Now |
|---|---|---|
| `is_panic_path`, the inferred wrapper | no `ret`, no jump out, all callees panic paths | `ends_here`, all callees panic paths (F2) |
| `stops_at_a_panic` | no `ret`, no jump out | `ends_here` |
| `halts_for_good`, the loop function and the wrapper that calls it last | no `ret`, no jump out | `ends_here` for both (F1); the loop's own rules of 12.1 and 12.2 unchanged |
| `leaves_its_stack_for_good`, the canary's account (12.3) | no `ret`, no jump out | `ends_here` |
| `bound`, opening a function | no `ret`, no jump out ⇒ not followed (a panic path) or refused | `ends_here` ⇒ the same; otherwise every callee is followed, the next symbol included when control can run into it |
| `bound`, summing depth | the same test | the same property |
| The handlers listed as "arrives and halts" | taken on the list's word | **must be `never_returns`**, or the check fails: a handler said to halt that can return is not the handler the list describes |

There is no other place: the caller walk above the hashing (`Graph::above`) stops at nothing; it now sees
the run-into-the-next-symbol edges too.

**Tests.** The reviewer's inputs: `reviewer_1053_f1_a_branch_past_the_halting_call_is_not_a_halt` (not a
halt; in the whole report, a failure) and `reviewer_1053_f2_a_wrapper_that_can_skip_its_panic_is_followed`
(not a panic path; the entry's bound is 280 B with the 256 in it, where it was 16). One per clause:
`never_returns_is_proven_over_every_path` (fourteen bodies: each kind of last instruction, a branch onto
padding, a return on one path only, an unreachable return, jumps out to a returning and to a
never-returning function, an unknown jump, an indirect call, `hlt`);
`running_off_the_end_is_followed_or_refused`; `a_cycle_with_no_way_out_never_returns`; and a branch round
the call added to the canary account's refusals (nine now). Three existing tests changed with reasons
written in them: unconditional recursion is now refused as "never returns" (it is true) and the same
recursion behind a branch as recursion; the 1048 input is now followed into its successor, and as an
installed stop handler it is a failure. One fixture (`SMALL`) had a panic call on every path of a function
that was meant to return; it has the branch real code has.

**What the real kernels do under the stricter rule** (the merged tree's builds):

| | dev | product |
|---|---|---|
| Functions | 13,987 | 2,217 |
| Proven never to return | 110 | 103 |
| Classified differently from the old test | 4 | 4 |
| The check's report | **identical, line for line** | **identical, line for line** |

The four are the same in both, and all are assembly written as several labels, which the old test called
"never returns" and which in fact run into the next label: `syscall_entry` → `syscall_exit_swapgs` →
`syscall_exit_iretq`, `neo_user_copy` → `neo_user_copy_insn`, `neo_user_load_u32` →
`neo_user_load_u32_insn`. No function is newly refused. Exit codes unchanged: 0 and 0, `--strict` 2 and 2;
the stop IPI 495 B.

**A diagnostic added:** `cargo xtask stack-depth --why <part of a name>` prints, for each matching function,
whether it is proven never to return and otherwise each way control leaves it. It checks nothing and changes
no exit code. It is how the cycle and the by-name mistake above were found.

Run: `cargo test -p xtask` 383 passed, 0 failed, 1 ignored (the depth check's own: 52); clippy on xtask and
fmt clean. No kernel code changed. Nothing loosened: every change here refuses or follows something that
was silently bounded.

### 12.5 After relay 1056: every mnemonic is classified, and the canary's `cli` is its move's only way in

Relay 1056 (`Plans/RETURN-2026-12-25-ot129-2b3a-never-returns-property-chad.md` on `main`): the fixed point
is sound for the control flow the parser represents; two things it did not represent.

**F1, the root: no instruction is read by the shape of its name any more.** The parser took a branch to be
any mnemonic starting with `j`, a return any starting with `ret`, and everything else to fall through. So
`loop`, `loope` and `loopne` lost their taken edge. Now each instruction's mnemonic is looked up in three
tables in the source (`stack_depth.rs`, `Kind`, `PREFIXES`, `TRANSFERS`, `PLAIN`):

- **`TRANSFERS`, 57 entries: every instruction that transfers control**, modelled or refused. Modelled:
  the conditional branches (the sixteen `j..` the disassembler prints, `jrcxz`, `jecxz`, `loop`, `loope`,
  `loopne`: all a taken edge and a fall-through), `jmp`/`jmpq`, `callq`, the returns (`retq`, `iretq`,
  `iretl`, `iretw`, `sysretq`, `sysretl`), `ud2`, `int3`. Refused: `int`, far jumps and calls, `syscall`,
  `sysenter`, `sysexit`, `xbegin`, `xabort`, the `vm..` family, `rsm`, `uiret`, `erets`, `eretu`, `ud1`.
- **`PREFIXES`, 5:** `lock`, `rep`, `repne`, `addr32`, `{vex}`.
- **`PLAIN`, 378: every other mnemonic in the two kernels**, none of which transfers control.
- **A mnemonic in none of them is not guessed at.** Its function is refused (it proves nothing, it is never
  "never returns", it has no bound) **and the whole check fails**, reached by a bound or not. A new
  compiler, target feature or piece of assembly is a loud failure until someone classifies what it brought.

How the tables were derived:

- The spellings of the transfers are the pinned `llvm-objdump`'s own: a file with one of each (93 instructions,
  including the aliases `jc`, `jz`, `loopz` and so on) was assembled with GNU as 2.42 and disassembled with
  the toolchain's `llvm-objdump`. It prints the aliases under 16 canonical `j..` names; `int1`, `ud0` and a
  stray byte as `<unknown>` (in no table, so refused); `into` does not assemble in 64-bit mode. A test holds
  every spelling it printed to a non-plain class.
- `PLAIN` is every distinct mnemonic in the disassembly of the two kernels (the gate's and the product
  image's code generation, 837,271 and 446,240 lines), with prefixes taken off, less the transfers:
  **403 distinct mnemonics**, of which 24 transfer control, 1 is a prefix alone on its line (`lock`) and
  378 are plain.
- **Unmodelled transfers found in the real kernels: one, `lretq`** (once in each, in
  `gdt::init_for_cpu`, the reload of CS: `lea next(%rip), %rax; push %rax; lretq`). The old parser read it
  as a plain instruction, which happened to be right. It is now read only in that shape and only when the
  address pushed is the next instruction; any other far return is refused.

Three more things the same pass found, all of the "silently not read" kind:

- **A prefix on the same line hid the instruction.** The disassembler writes `rep<tab><tab>movsb`, and the
  first word was taken as the mnemonic: `rep retq` would have been a plain instruction. Prefixes are now
  taken off first. (My first enumeration made the same mistake and missed `movsb`, `movsq`, `stosb`,
  `stosq`, `vpdpbusd` and `xaddw`; the refusal caught it on the first run against the real kernels, which
  failed with 19 and 22 unread instructions until those six were classified.)
- **Lines that are not instructions were skipped.** There is one such shape in the kernels, 41 and 378
  times: the second comment of an instruction with an immediate and a memory operand, on a line of its
  own (`# 0x... <symbol>`). It is now read (the address is added to what the function names). Any other
  line inside a function refuses the function.
- **A write through `%esp`, `%sp` or `%spl`** was not seen as a write of the stack pointer. Neither kernel
  has one. It is now a run-time move, like any the check cannot follow.

**F2: the canary account's `cli`.** "Straight after a `cli`" was a check on the text. It is now a check on
the paths: the `cli` is the instruction before the move, no direct jump or call from any function lands on
the move, the function has no jump table and no jump to an unknown target (either can land anywhere),
nothing unread, and nothing takes the move's address. Otherwise the move is an ordinary run-time move and
the function is refused.

**Tests** (9 added; the checker's own are 61, `cargo test -p xtask` 392 passed, 0 failed, 1 ignored):
the reviewer's F1 input with `loop`, `loope`, `loopne`, `jrcxz`, `jecxz` and `jne` (each: not "never
returns", not a panic path, 280 bytes in the whole report); the reviewer's F2 input, and the same with
`loop`, `jrcxz`, `jmp`, a jump and a call from another function, the address taken, a jump table; the
tables sorted, disjoint, and no plain mnemonic with a transfer's spelling; the disassembler's printed
spellings; eight unmodelled or unknown instructions, each refusing its function and failing the report
though nothing bounded reaches it; prefixes; lines that are not instructions; the far return's shape and
five ways to miss it; the sub-register writes.

**The real kernels** (the builds of 12.4, unchanged source): the report for each is line-for-line what it
was, plus one line: `instructions: every mnemonic is classified (57 that transfer control, 5 prefixes, 378
that do not); unread: 0`. Dev exit 0 (4 unbounded arrivals, none unrecorded), product exit 0 (6, none
unrecorded), `--strict` 2 for both. `cargo clippy -p xtask --all-targets -- -D warnings` and
`cargo fmt --all --check` are clean. No scenario was re-run: this range changes `tools/xtask` only.

**What this does not do.** It classifies by mnemonic what control does. It does not prove the table of
plain mnemonics against the instruction set's definition (it is the 378 seen, and the complete list of
transfers is what keeps an unseen one from being called plain: an unseen plain one is refused, which is the
safe side). Faults raised by an instruction are arrivals, counted where the report counts exceptions, not
edges here. Jump tables are still recognised by their three-instruction shape.

### 12.6 After relay 1060: accepted shapes have one way in, proven against the image

Relay 1060 (`Plans/RETURN-2026-12-25-ot129-2b3a-mnemonic-table-chad.md` on `main`): the tables and the
default refusal hold. Four things open, all fixed here.

**Two corrections to 12.5, which claimed too much.**

- "Every instruction that transfers control" was wrong: the reviewer found six the table lacked (`vmrun`,
  `retw`, `lretw`, `lcallw`, `ljmpw`, `enclu`). They are added, with others of their families (72 entries
  now), and **the table no longer claims to be a census**. What keeps an unlisted transfer from being read
  as plain is that a mnemonic in no table is refused; 12.5's last paragraph gave the transfer list that job,
  which it cannot do. An entry in the table only makes the refusal say why.
- "Any other line inside a function refuses the function" was not true of lines beginning `# `: all were
  discarded. A comment line is now read only as `# 0x<hex>` or `# 0x<hex> <symbol>`, after an instruction
  of the function; anything else refuses.

**One rule for every shape read from its neighbours** (`Graph::hold_shapes`). Three places read a short
run of instructions as one thing because of what the earlier ones set up: the stack switch (four
instructions, then `callq *%rdx`), the stack left after `cli`, and the far return that reloads CS. 12.5
proved the paths into the second only, and only against the code. All three are now held to **one way
in**, or are read as what their last instruction is without the setup (a run-time move of the stack
pointer; a far return to an unknown place, which refuses the function):

- the instructions are consecutive;
- nothing lands on any but the first: no direct jump or call from any function, no address named in code,
  **no code pointer in the image's data** (the reviewer's item 5: `check` had that map and did not use it
  here), and **no jump-table entry** (below);
- the function has no jump to an unknown place and nothing unread;
- the far return is `lretq` only (`lretl` is refused: the reviewer's second input), and goes on at the
  instruction after it.

**Jump tables are read from the image for this.** The first run of the stricter rule against the real
kernels failed the product kernel: the stack switch is inlined into `installer::preflight`, which also has
a jump table, and "a table can land anywhere" refused it. Rather than exempt it, the check reads where the
tables land (`jump_table_landings`): a table is the position-independent kind (32-bit entries relative to
the table's own address, which is what the recognised three-instruction shape computes), its address is
one the function names, so every address the function names that lies in the image's data is tried as a
table and read for as long as each entry lands on an instruction of that function. A real table's entries
all do, so none is missed; reading past a table's end, or trying an address that is no table, can only add
landings. Without an image (the parser alone, as most tests use it) a shape in a function with a table is
not held.

**The report names what it accepted.** One line: `accepted shapes, each with one way in (taken as what
they set up, not followed): N; <what> in <function>; ...`. Dev: 4 (the canary's stack leave, two stack
switches, the CS reload). Product: 9 (seven stack switches, the canary's, the CS reload).

**Tests** (6 added; the checker's own are 67, `cargo test -p xtask` 398 passed, 0 failed, 1 ignored):
each of the reviewer's inputs (the six transfers; the branch onto the far return's `push`, and onto the
`lret`, and a data pointer to the `push`; `lretl`; `# garbage` and five more malformed comments, with four
well-formed ones; the data pointer to the canary's move, with a pointer to the `cli` itself still
accepted); the stack switch entered after its first instruction; a jump table that lands before the
canary's `cli` (held) and on its move (revoked), with the table reader's own stop rule, on an ELF file
built by hand.

One thing the reviewer's item 5 input shows that is not a defect of this change: with the canary's move
revoked, the reviewer's fixture still reported nothing, because its caller reached the function on every
path and was therefore a panic path itself, which no bound follows (12.4). The test calls it on one path
only, and then the chain fails as it should.

**The real kernels** (the builds of 12.4): each report is what it was plus the two lines above; `unread:
0`; dev exit 0, product exit 0, `--strict` 2 for both. `cargo clippy -p xtask --all-targets -- -D
warnings` and `cargo fmt --all --check` clean. This range changes `tools/xtask` only.

**What is still read from text and not proven** (so that the next reader does not have to find it):

- **That a jump table is one** (printed in the report's "taken on trust" line, with the next; the PM accepted both as stated assumptions, 2026-12-25)**.** `jmpq *%r` is taken to stay inside its function when a `movslq (..,4)` and
  an `addq` are among the three instructions before it. Nothing holds *that* run to one way in: the rule
  above cannot be applied to it without first knowing where tables land, which is what it decides.
- **Stack effects by name:** pushes, `enter`, `leave`, and writes to `rsp` are recognised by mnemonic and
  operand text. An instruction that moved the stack pointer in a way none of those patterns sees would be
  counted as moving nothing. The mnemonic tables say what control does, not what the stack does.
- **`ud2` ends a path** (a fatal trap in ring 0), and `hlt` and `int3` go on.

### 12.7 After relay 1062: the table reader assumes no bounds; shapes are held to a fixed point

Relay 1062 (`Plans/RETURN-2026-12-25-ot129-2b3a-hold-shapes-chad.md` on `main`): three things open.

- **The table reader was not a superset** (item 6). 12.6 argued "a real table's entries all land in the
  function, so reading until one misses loses none". That is wrong: a slot no index selects can sit before
  one that is selected, and the reader stopped there. **It now assumes nothing about a table's bounds or
  which slots are selectable.** For each address the function names that lies in a data section, every
  4-byte slot of that whole section on that address's 4-byte grid, before the address and after it, is read
  as an entry relative to that address; each that lands on an instruction of the function is a landing. A
  real entry is one of those slots whatever its index. Only functions that have an accepted shape are asked
  about, which is what keeps this cheap.
- **Cost on the two real kernels:** none that shows. The reports are line-for-line what they were (dev 4
  shapes held, product 9; no shape lost to the wider set of landings), and the whole check takes 18.4 s
  against 19.3 s before on the dev kernel and 9.7 s against 10.2 s on the product kernel (one run each, the
  difference is noise).
- **The comment line's number** (item 3) took a second `0x` or a sign, through the general hex reader. It
  is now exactly one `0x` and then hexadecimal digits.
- **Shapes were decided once, in the order found** (item 5B), so a far return revoked second left a stack
  leave found first in the same function held, in a function that had just become unread. Holding now runs
  to a fixed point: after any revocation every remaining shape is looked at again.

**Tests** (2 added, 2 extended; the checker's own are 69, `cargo test -p xtask` 400 passed, 0 failed, 1
ignored): the reviewer's whole-check input for item 6 (`[-0xfeb, 0x7000, -0xfe9]`: fails with the run-time
move; with no slot on the move, clean); a slot before the named address; a function with no shape is not
asked about; the reviewer's item 5B input, and the same two shapes in the other order; four malformed
numbers in a comment line. The test that asserted the old stop rule now asserts every slot is read.

`cargo clippy -p xtask --all-targets -- -D warnings` and `cargo fmt --all --check` clean. Both real kernels:
dev exit 0, product exit 0, reports unchanged. This range changes `tools/xtask` only.

### 12.8 After relay 1064: cleared, with one more printed limit

Relay 1064 closed all three items of 12.7 and cleared the checker for its PR, with one residual on a
hand-built image: a table whose selected slot lies in a **different data section** from the address the
function names for it. The reader looks only in the section that holds that address, so that landing is
missed. 12.7's "a real entry is one of those slots whatever its index" was true only within one section.

By the PM's ruling it is not fixed now. The report's "taken on trust" line states it ("where a jump table
can land is read only from the data section that holds the address the function names for it"), the
reviewer's two-section input is a test that records today's behaviour (the shape is held, nothing fails),
and it is backlog row B-41. `cargo test -p xtask`: 400 passed, 0 failed, 1 ignored.
