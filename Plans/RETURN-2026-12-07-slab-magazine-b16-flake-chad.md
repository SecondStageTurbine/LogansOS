<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay: B-16 slab-magazine host-test flake

Reviewed branch `claude/slab-magazine-b16-flake`, commit `656e4d25e`, range
`e270bd8d9..656e4d25e`.

## Review

1. **PASS — the stated cause is real, and the thread-local fix removes it.**

   In the old code, `TRACKING`, `TRACKED_PTR`, and `TRACKED_SIZE` were
   process-global atomics (`tools/slab-magazine-tests/src/lib.rs:59-75` in
   `e270bd8d9`). For example, thread A calls `track_on()`, then thread B's
   allocation observes the global tracking flag and stores pointer B; A's
   allocation can then store pointer A and size A, or the two separate pointer
   and size stores can interleave as pointer B, size A. The record can therefore
   describe no allocation, and the guard check can read the wrong live block.
   In `656e4d25e`, the four window fields are `Cell`s in `thread_local!`
   (`tools/slab-magazine-tests/src/lib.rs:69-74`), and the hook accesses them
   only through the current thread (`:192-205`), so another test or harness
   thread cannot enter this window or overwrite its record.

2. **PASS — initialization and allocator-hook re-entry are safe.**

   All four new window cells use `const { Cell::new(...) }`
   (`tools/slab-magazine-tests/src/lib.rs:69-74`). `Cell<bool>` and
   `Cell<usize>` have no destructor, so these TLS values do not register
   thread-exit destructors. The hook performs only TLS `Cell` reads/writes
   around the underlying `System.alloc`/`System.dealloc`
   (`:178-206`, `:209-235`); the const TLS initialization and `Cell` accesses
   do not allocate or recursively invoke the allocator, including during
   thread exit. `Magazine::new` has one direct buffer allocation and otherwise
   constructs the magazine in place (`kernel/src/mm/slab.rs:250-268`).

3. **PASS — B-16 still detects the large-element stride bug, with the same
   red-zone coverage.**

   `Big` remains 24 bytes and the test still creates capacity 9, whose buffer
   is 9 pointer slots = 72 bytes (`tools/slab-magazine-tests/src/lib.rs:292-310`).
   With the buggy `push` stride, the fourth push uses byte offset
   `3 * 24 = 72`, exactly the first byte after that buffer; the six pushes
   exercise this and later out-of-bounds offsets. The red-zone remains 128
   sentinel bytes and is checked across the complete `[size, size + 128)`
   tail (`:66-67`, `:97-112`), before the magazine is dropped
   (`:327-365`). The round-trip assertion remains, but the red-zone check is
   still the actual OOB oracle.

4. **PASS — the exactly-one-capture assertion cannot be tripped by another
   thread or by the test harness on this thread.**

   `track_on()` resets the per-thread record and count, and the allocator
   increments `WINDOW_ALLOCS` only for successful allocations made by that
   same thread while its window is enabled (`tools/slab-magazine-tests/src/lib.rs:78-95`,
   `:192-205`). The window covers only `Magazine::new(9)` in the test
   (`:305-313`); that constructor performs the one direct allocation noted
   above and has no allocation-producing helper. Libtest is not executing
   another harness operation inside the test function on that same thread,
   while allocations on other threads see their own disabled TLS window.
   The existing non-vacuous `tracked_ptr() != 0` assertion also rejects an
   allocation failure or missed capture (`:314-317`), and `window_allocs() == 1`
   rejects any second same-thread capture (`:319-325`).

5. **PASS — scope and test strength are preserved.**

   `git diff --name-status e270bd8d9..656e4d25e` reports only
   `M tools/slab-magazine-tests/src/lib.rs`. The other Drop test and its
   assertions are unchanged; B-16's FIFO, non-overflow, non-vacuous pointer,
   capture-count, and full red-zone assertions remain present. No kernel file,
   production allocator code, or unrelated test was changed or weakened.

## Verification

- `cargo test -p slab-magazine-tests -- --test-threads=8` — 2 passed.
- The exact B-16 test binary was run 1,000 times with
  `--test-threads=8` — 1,000 passed.

Overall verdict: **PASS**.
