<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — CCP v3 TRNG seed source (OT-123 Phase 2)

Reviewer: Jarvis. Reviewed `claude/ot123-ccp-trng` at `92c145631`, range
`e270bd8d9..92c145631` (five commits, 13 files).

**Verdict: FAIL.** Findings 1 and 2 below fail the requested bounds and liveness
checks. The other logic checks pass; the feature-off section equality remains
open because the kernel codegen build failed in this environment.

## Checks

1. **FAIL — no CCP config writes or bus mastering; BAR extent is not checked.**
   `kernel/src/rng/ccp.rs:185-215` only enumerates/reads the function, checks
   its existing memory-decode bit, reads BAR 2 and maps length `MAP_LEN`; this
   path never enables bus mastering or writes PCI configuration. However, the
   call at `ccp.rs:210` uses `pci::map_bar_region`, which does not check the
   advertised BAR size (`kernel/src/drivers/pci.rs:678-686`). Its
   `map_bar_region_validated` counterpart documents the missing extent check
   (`pci.rs:689-700`), but determines BAR size through configuration writes.
   Concrete failing input: a memory BAR 2 whose advertised size is 8 bytes;
   this code maps 16 bytes and reads `TRNG_OUT_REG` at offset `0x0c` without
   proving that access lies inside the BAR.

2. **FAIL — bounded retries do not bound a stalled MMIO read.**
   `kernel/src/rng/ccp_logic.rs:270-305` bounds the number of reads and retry
   waits. The MMIO read itself is a synchronous `read_volatile`
   (`kernel/src/rng/ccp.rs:29-40`), with no deadline or recovery around it.
   Concrete failing input: after publication, the CCP stops completing a read
   of `TRNG_OUT_REG`; the current CPU can remain inside that load beyond the
   retry limit. When the TSC rate is unknown, `ccp.rs:157-175` bounds the
   fallback by 20,000 PAUSE instructions, not elapsed time.

3. **PASS — persistent health state and all-or-nothing credit.** Startup
   health state is retained when the source is published (`ccp.rs:82-107`) and
   reused for subsequent draws (`ccp.rs:113-140`). Entropy includes CCP words
   only when the draw returned `CcpStatus::Ok` (`kernel/src/rng/entropy.rs:149-173`);
   partial words from an interrupted draw are discarded. The CCP reseed
   counter also advances only on `Ok` (`ccp.rs:136-139`).

4. **PASS — fail closed when neither source delivers.**
   `entropy.rs:149-157` accepts a reseed only when the existing base decision
   succeeds or CCP status is `Ok`; otherwise `base?` returns its fail-closed
   error. The logic KAT covers this decision.

5. **PASS — lock order and interrupt isolation.** The reseed path holds
   `KERNEL_RNG` before `draw_for_seed` takes `CCP` (`kernel/src/rng/mod.rs:77-85`,
   `ccp.rs:110-124`). Probe/startup takes only the CCP lock and drops it before
   `reseed_now` (`ccp.rs:62-107`). Call sites found for `KERNEL_RNG` are the
   random syscall and boot/reseed paths; neither lock is taken by an interrupt
   handler.

6. **OPEN — kill-switch section equality not verified; boot-seed ordering
   passes.** The CCP modules/call are feature-gated (`kernel/src/rng/mod.rs:10-14`,
   `main.rs:938-943`), and the initial `rng::init()` remains at `main.rs:749-756`,
   before the post-scheduler CCP probe. The feature-off `cargo build` needed to
   compare `.text` and `.rodata` failed in LLVM codegen in this environment
   (`SIGILL` while compiling `poly1305`; retry failed with “Do not know how to
   split the result of this operator!” while compiling `sha2`). Source gating
   alone does not establish byte equality.

7. **PASS — simulated register feature is refused with `product`.**
   `kernel/src/rng/mod.rs:30-33` has the compile error. Verified with
   `cargo check -p neoplutarch-kernel --target x86_64-unknown-none
   --no-default-features --features product,test-rng-ccp-sim`; compilation
   failed at that guard as intended.

8. **PASS — KATs recompute the RCT/APT cutoffs.** The tests derive RCT values
   from `1 + ceil(a/H)` and verify APT tails at each cutoff and its predecessor
   (`tools/rng-logic-tests/src/lib.rs`, CCP test module). The test suite passed:
   `cargo test -p rng-logic-tests` — 42 passed, 0 failed.

9. **PASS — no existing behavior or test was weakened in this range.** The
   existing entropy decision is retained under `not(feature = "rng-ccp-trng")`
   (`kernel/src/rng/entropy.rs:142-143`); the other removals in the diff are
   cfg-wrapped equivalent code or the visibility change needed for the forced
   reseed. The host suite retains its prior tests and adds the CCP cases.

The feature-on kernel also passed `cargo check` with
`kernel-rng,rng-jitter-seed,rng-ccp-trng`. The local RAG endpoint was unavailable
during review.
