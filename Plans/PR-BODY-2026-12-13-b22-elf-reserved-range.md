<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PR body draft: B-22, the ELF loader refuses a segment in the heap window or above

*(Branch `claude/b22-elf-heap-window`, one commit `22db7b677`, rebased on main `8cefdfde8`. Not opened. Kernel-touching,
contained: the loader only.)*

## Design (half a page)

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
  - still `SegmentInKernelHalf`: a segment in the kernel half.
- **Control `elf_reserved_range_control`:** the heap-window image loads.
- **Sweep** (`NEO_SMP=4`, on the rebased tree): the smoke list plus `mem_quota`, `login_arthur_permission` and the two
  B-22 scenarios, 35 of 35 pass. Every program those scenarios spawn still loads.
- **Close-gate:** satisfied (host side).

## Weakened anything?

No. The only check that moved is the user-half refusal, which is now computed in `elf_range` before the load loop
instead of inside it. Its result is unchanged (host test `the_user_half_refusal_is_unchanged`, and the scenario's
kernel-half case).

## Prior art

Not an unfamiliar feature (a bounds check in our own loader), so there is no survey.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
