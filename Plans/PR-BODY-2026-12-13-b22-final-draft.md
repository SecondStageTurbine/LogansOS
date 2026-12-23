<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- B-22 PR body, final. Sweep and gate filled 2026-12-23 at 72876c9c4. -->
## Design


**The problem.** The loader checks that each `PT_LOAD` lies in the user half and isn't both writable and executable
(`loader/elf.rs`). It doesn't check the heap window `[USER_HEAP_BASE, USER_HEAP_LIMIT)`. Every region, guarded region
and borrowed buffer is placed in that window by a cursor that only moves forward and never checks what is already
there (`pmap.rs`, `allocate_user_region[_guarded]` and the shared-buffer mapper). So an ELF with a segment there has
that segment overwritten by a later region. Today only a `debug_assert` notices; a release build replaces the leaf.
The MAP_REGION windows design (`docs/THINK-2026-12-13-map-region-windows.md` r2) relies on every address the cursor
hands out never having been mapped, so this is its prerequisite.

**What a segment must not overlap.** Above the heap window's base, the user address space holds:
- the heap window;
- the gap above it, left for the heap to grow;
- the main thread's stack `[USER_STACK_TOP − 64 KiB, USER_STACK_TOP)`, its unmapped guard page below, and the page
  above it up to the end of the user half.

Below the base there is no product mapping at a fixed address. The two fixed test pages (`ABI_PROBE_VA`,
`ADMISSION_KILL_VA`) are mapped into processes built by the test harness, which load no ELF. Thread stacks are
guarded regions in the heap window, so they are covered.

**The rule.** A loadable segment must lie wholly below `USER_HEAP_BASE`, after page alignment. That one rule keeps it
out of all of the above:
- const asserts tie the loader's limit to `USER_HEAP_BASE`, and require the stack and the guard below it to lie above
  `USER_HEAP_LIMIT`;
- a later layout change that breaks either fails the build.

The check runs over **every** program header before any segment is mapped. A refused image therefore maps nothing
and takes no frame. The error is `ElfError::SegmentInReservedRange`. `SYS_SPAWN` reports it as `ENOENT`, like every
other malformed-image refusal.

**Off mode.** None in the product. This replaces a silent overwrite (caught only by a debug assert) with a refusal of
an image our build doesn't produce: the seven userland linker scripts place the image at `0x400000`, and the std
targets use rust-lld's default low base. The sweep shows every spawned program still loads. A switch that turns the refusal off
would only re-enable the overwrite. The kill-switch rule is for policy and substrate builds; this is a validity check,
like W^X. What proves the scenario discriminates is a **test-only control**, `neo-test-elf-reserved-range-control`:
it skips the check, and the crafted heap-window image loads.

**Not changed.** Two segments that share a page aren't refused: the later one replaces the earlier leaf, and with
quota on, the old frame is freed. That isn't a safety problem and is outside B-22. A segment at page 0 is likewise
unchanged.

## Evidence

- **Host KAT** `tools/elf-range-tests` (7 tests) mounts `kernel/src/loader/elf_range.rs` unchanged:
  - an ordinary image; a segment ending exactly at the limit (aligned and unaligned);
  - one byte past the limit;
  - every reserved part (heap base, heap end, gap, the guard below the stack, the stack, the page above it);
  - an empty segment in the reserved part;
  - the unchanged user-half refusal, including wrap-around;
  - the limits' order.
- **Scenario `elf_reserved_range`** (local QEMU, `NEO_SMP=4`), on crafted images:
  - refused, with nothing mapped and no frame taken: heap, straddle, heap end, gap, stack, top guard, and a good
    segment followed by a bad one (the good one isn't left behind);
  - loaded: a segment ending exactly at the base;
  - refused, too (relay 1005): the guard page below the main stack;
  - still `SegmentInKernelHalf`, with nothing mapped: a segment whose end overflows, and a segment in the kernel half.
- **Control `elf_reserved_range_control`:** the heap-window image loads.
- **Sweep:** 35/35 pass at `NEO_SMP=4` on `72876c9c4` (main `c230a45f2`), local QEMU: the loader and fault regressions, the SMP and futex set, `elf_reserved_range` and its control, and `login_arthur_permission`.
- **Close-gate:** `scripts/worker-close-gate.sh` SATISFIED (host side) on `72876c9c4`, rebased on main `c230a45f2`, run natively (`CLOSE_GATE_DOCKER=env`); 13 files, +491/-10.

## Review: relay 1005 (Jarvis, cross-family)

**No confirmed implementation defect.** Checks 1–4 and 7 pass:
- the aligned ceiling and the remaining mappings;
- the compile-time layout ties;
- the range refusal comes before any mapping, frame or charge;
- no product off-switch is acceptable for a validity fix;
- the prior-art disposition.

The test and source parts of 5–6 pass. One evidence item was open: the largest built program's highest segment.
That is measured below. Relay 1005 also noted two cases that were host-tested only, the lower stack guard and an
overflowing end. Both are now guest cases.

## Every in-tree program, measured

`tools/elf-range-tests/measure-pt-load.py` reads each built ELF's `PT_LOAD` headers and prints the highest
page-aligned end (the value the loader compares) against the limit `0x4000_0000_0000` (64 TiB).

**How each was built:**
- the product image (`cargo xtask size-budget`, image A) and the default image (`cargo xtask build`);
- the std programs through their xtask builders (`ot61-crt-build`, `ot61-closure-build` with no flag, `--stylo` and
  `--mozjs`, `ot61-swgl-build`);
- the scenario images that stage the rest (`neo-test-build` of `fetch_broker`, `ring3_fault_gp`, `std_real_smoke`,
  `layout_smoke`, `script_layout_smoke`, `webrender_smoke`, `browser_io_smoke`, `desktop_browser_boot`);
- the debug user builds.

One row per program, at its highest across those builds:

| Program | Built in | PT_LOADs | Highest aligned end |
|---|---|---|---|
| `neo-script-layout-probe` | nt-script_layout_smoke | 4 | `0x5c17000` (92.1 MiB) |
| `script-layout-probe` | std-script-closure-probe | 4 | `0x5c17000` (92.1 MiB) |
| `neo-browser` | nt-desktop_browser_boot | 3 | `0x23f3000` (35.9 MiB) |
| `neo-layout-smoke` | nt-layout_smoke | 3 | `0x23f3000` (35.9 MiB) |
| `browser` | std-layout-smoke | 3 | `0x23f3000` (35.9 MiB) |
| `layout-smoke` | std-layout-smoke | 3 | `0x23f3000` (35.9 MiB) |
| `mozjs-smoke` | std-mozjs-smoke | 4 | `0x1339000` (19.2 MiB) |
| `mozjs-smoke-crash` | std-mozjs-smoke | 4 | `0x1339000` (19.2 MiB) |
| `mozjs-smoke-exit` | std-mozjs-smoke | 4 | `0x1339000` (19.2 MiB) |
| `mozjs-smoke-oom` | std-mozjs-smoke | 4 | `0x1339000` (19.2 MiB) |
| `mozjs-smoke-single` | std-mozjs-smoke | 4 | `0x1339000` (19.2 MiB) |
| `neo-webrender-smoke` | nt-webrender_smoke | 3 | `0xed4000` (14.8 MiB) |
| `webrender-smoke` | std-webrender-smoke | 3 | `0xed4000` (14.8 MiB) |
| `stylo-smoke` | std-stylo-smoke | 3 | `0xe13000` (14.1 MiB) |
| `neo-worker` | nt-fetch_broker | 3 | `0x680000` (6.5 MiB) |
| `neo-init` | default | 3 | `0x5ac000` (5.7 MiB) |
| `neo-fetch-broker` | nt-fetch_broker | 3 | `0x58d000` (5.6 MiB) |
| `neo-arthur` | default | 3 | `0x50d000` (5.1 MiB) |
| `servo-closure-smoke` | std-servo-closure-smoke | 3 | `0x419000` (4.1 MiB) |
| `neo-shell` | default | 2 | `0x415000` (4.1 MiB) |
| `neo-fetch-content` | nt-fetch_broker | 3 | `0x40f000` (4.1 MiB) |
| `neo-fault-probe` | nt-ring3_fault_gp | 2 | `0x402000` (4.0 MiB) |
| `neo-fault-probe-ok` | nt-ring3_fault_gp | 2 | `0x402000` (4.0 MiB) |
| `fault-probe-gp` | user-debug | 2 | `0x402000` (4.0 MiB) |
| `fault-probe-ok` | user-debug | 2 | `0x402000` (4.0 MiB) |
| `cxx-runtime-smoke` | std-cxx-runtime-smoke | 4 | `0x325000` (3.1 MiB) |
| `std-real-threads` | std-std-real-smoke | 3 | `0x2bb000` (2.7 MiB) |
| `cxx-hardening-trap` | std-cxx-runtime-smoke | 4 | `0x2a3000` (2.6 MiB) |
| `servo-host-smoke` | std-std-real-smoke | 3 | `0x296000` (2.6 MiB) |
| `neo-std-real-entropy` | nt-std_real_smoke | 3 | `0x28a000` (2.5 MiB) |
| `std-real-entropy` | std-std-real-smoke | 3 | `0x28a000` (2.5 MiB) |
| `neo-std-real-smoke` | nt-std_real_smoke | 3 | `0x289000` (2.5 MiB) |
| `std-real-smoke` | std-std-real-smoke | 3 | `0x289000` (2.5 MiB) |
| `swgl-smoke` | std-swgl-smoke | 3 | `0x288000` (2.5 MiB) |
| `swgl-atrium-smoke` | std-swgl-smoke | 3 | `0x287000` (2.5 MiB) |
| `swgl-grant-client` | std-swgl-smoke | 3 | `0x287000` (2.5 MiB) |
| `std-real-thread-abort` | std-std-real-smoke | 3 | `0x281000` (2.5 MiB) |
| `swgl-grant-compositor` | std-swgl-smoke | 3 | `0x278000` (2.5 MiB) |
| `neo-browser-io-smoke` | nt-browser_io_smoke | 3 | `0x276000` (2.5 MiB) |
| `browser-io-smoke` | std-browser-app | 3 | `0x276000` (2.5 MiB) |
| `std-real-sealed` | std-std-real-smoke | 3 | `0x276000` (2.5 MiB) |
| `neo-browser-io-peer` | nt-browser_io_smoke | 3 | `0x274000` (2.5 MiB) |
| `browser-io-peer` | std-browser-app | 3 | `0x274000` (2.5 MiB) |
| `neo-std-real-panic` | nt-std_real_smoke | 3 | `0x26f000` (2.4 MiB) |
| `std-real-panic` | std-std-real-smoke | 3 | `0x26f000` (2.4 MiB) |

**Highest of all: `0x5c17000` (92.1 MiB)**, in the script/layout probe: about 1/700,000 of the limit. Every program
is below the line.

Two programs have no builder in xtask and ship in no image:
- `std-pal-smoke`, built directly: `0x212000`;
- `template-app`, built directly without its linker script, which produced no `PT_LOAD`. That build says nothing
  about it; its linker script places it at `0x400000`.

## No product off-switch

This is a validity check in the existing loader, like W^X, not a policy or a substrate. The behaviour a switch
would restore is the overwrite itself: a later region silently replaces the segment's pages, caught only by a debug
assert. No in-tree program comes near the limit (table above). Relay 1005 item 4 agrees, on that scoped basis.
The test-only control `neo-test-elf-reserved-range-control` is what proves the scenario discriminates.

## Weakened anything?

No. The only check that moved is the user-half refusal, which is now computed in `elf_range` before the load loop
instead of inside it. Its result is unchanged (host test `the_user_half_refusal_is_unchanged`, and the scenario's
kernel-half case).

## Prior art

Not an unfamiliar feature (a bounds check in our own loader), so there is no survey.

Design notes for the MAP_REGION windows build, which needs this first: `docs/THINK-2026-12-13-map-region-windows.md`
r2.1 (on `claude/if0-syscall-think`).

🤖 Generated with [Claude Code](https://claude.com/claude-code)
