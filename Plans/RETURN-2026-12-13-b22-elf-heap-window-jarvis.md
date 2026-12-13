<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1005 — B-22 ELF heap-window review — Jarvis

Reviewed the single commit `22db7b677e326f2795a10392e2724804d24fc89e`, range
`8cefdfde8..22db7b677`, on `origin/claude/b22-elf-heap-window`. Read the design in
`Plans/PR-BODY-2026-12-13-b22-elf-reserved-range.md` on `origin/claude/pr-bodies`
at `c377a6621`. Code locations below refer to the reviewed commit; PR-body
locations refer to that separate draft. This RETURN starts from fetched
`origin/main` at `7f40551b9`. Despite the queue's parenthetical "on main", the
reviewed commit is not an ancestor of that main tip: their merge base is
`8cefdfde8`. I reviewed the named commit, not main's older loader.

**Verdict: no confirmed implementation defect. Checks 1–4 and 7 PASS; the test
and source portions of 5–6 PASS, with an OPEN evidence note for the requested
largest-built-image measurement and independently repeated integration sweep.**
These are evidence limitations, not speculative failures. I did not observe a
concrete image wrongly refused by the new check.

1. **PASS — aligned image ceiling and remaining mappings.**
   `kernel/src/loader/elf_range.rs:46` first uses `checked_add` for
   `p_vaddr + p_memsz`. At `:50` it refuses a start at/above the user-half
   limit or a byte end beyond it, before the reserved-range test. At `:53`
   masking rounds the start down without addition, so start rounding cannot
   overflow. At `:55` rounding the end up cannot overflow either: the preceding
   check bounds the addend to `0x0000_8000_0000_0000`, far below `u64::MAX`.
   At `:56` the required conditions are `start < IMAGE_LIMIT` and
   `end <= IMAGE_LIMIT`. Thus the final mapped byte is below the 64 TiB
   heap base (`:25`), and an end exactly at the base is accepted. Empty
   segments starting in the reserved range are deliberately refused too.

   This excludes the entire heap window, the gap, the main stack and both
   adjacent guard pages. The heap base and limit are
   `kernel/src/mm/pmap.rs:96` and `:101`; the stack constants are
   `kernel/src/sched/process.rs:4622` and `:4625`. The lower guard begins at
   `0x0000_7fff_fffe_e000`, the stack at `0x0000_7fff_fffe_f000`, and the upper
   guard at `0x0000_7fff_ffff_f000`.

   Other mapping inventory: `ABI_PROBE_VA = 0x0000_0010_0000_0000` and
   `ADMISSION_KILL_VA = 0x0000_0011_0000_0000` are **below** the line, so this
   rule alone would allow a segment over either page. Their actual builders
   create fresh, ELF-free fixture processes
   (`kernel/src/arch/x86_64/syscall.rs:3320`, `:3338`, `:4170`, `:4202`);
   there is no collision in those address spaces. Shared pixel buffers are
   cursor allocations in the heap window (`kernel/src/mm/pmap.rs:1235`), as
   are guarded secondary stacks/regions (`:884`), so the ceiling covers them.
   I found no installed vDSO/vvar-like user page or secret-page region in this
   revision. Fresh pmaps have an empty lower half (`:425`), and I checked the
   user-mapping call sites, not just mapping names. Any future fixed mapping
   below the line would require a separate exclusion; this check does not
   claim to reserve such a future page.

2. **PASS — compile-time layout ties.**
   `kernel/src/sched/process.rs:4630` is an unconditional const assertion
   block: `IMAGE_LIMIT == USER_HEAP_BASE` (`:4633`), stack bottom minus one
   guard page at/above `USER_HEAP_LIMIT` (`:4634`), and stack top below the
   user-half limit (`:4635`). Breaking those relationships fails const
   evaluation, rather than waiting for a scenario. The host tests also check
   page alignment and ordering (`tools/elf-range-tests/src/lib.rs:97`), but
   the loader/heap equality comes from actual kernel constants, not the
   host test's copied heap-limit constant.

3. **PASS — range rejection precedes mappings, frames and charges.**
   `kernel/src/loader/elf.rs:168` checks every PT_LOAD, including a bad
   segment following a good one, before entering the load loop at `:174`.
   The first uncharged leaf allocation is at `:212`, the charged allocation
   at `:217`, and the map at `:251`. Page-table allocations are downstream
   of mapping (`kernel/src/mm/pmap.rs:666`). Hence a B-22 range refusal
   cannot allocate a leaf/table or charge the account, even transiently.
   Charge-before-allocation is explicit at `kernel/src/mm/pmap.rs:490`;
   frame-counter increments/decrements are at
   `kernel/src/mm/frame.rs:635` and `:512`. The kernel-half classification
   still precedes the reserved-range classification for each segment
   (`kernel/src/loader/elf_range.rs:47`, `:50`; error conversion at
   `kernel/src/loader/elf.rs:284`).

   Scope matters: `spawn_user_body!` creates its pmap **before** calling the
   loader (`kernel/src/sched/process.rs:4668`). That allocates the PML4
   (`kernel/src/mm/pmap.rs:394`), and a charged pmap charges it (`:456`).
   A range refusal adds nothing to that baseline; the failed spawn drops
   the local pmap, frees its PML4 (`:1582`) and releases its ledger (`:1589`).
   The scenario deliberately samples after pmap creation
   (`kernel/src/test_harness.rs:46085`). It measures net live frames, not
   allocation-call history; the preflight ordering proves the stronger
   no-allocation claim. Its pmap is uncharged, so the no-charge conclusion
   is a code/accounting check, not an exercised quota assertion. Also, this
   is range-error atomicity: unrelated existing late errors such as W+X in
   a later segment or a bad entry are not made transactional by B-22.

4. **PASS — no product off-switch is acceptable for this fix.**
   `docs/complexity-governance.md:114` and `CLAUDE.md:956` require disabled
   equivalence for policy/substrate builds. This adds a validity check to
   the existing loader, not a new optional policy or substrate. The previous
   behavior for the newly rejected image is the overwrite defect itself;
   preserving a product path to that defect would not supply a sound simpler
   core. The rationale at PR-body `:37` is acceptable on that scoped basis,
   not as a general exemption for memory-policy work.

   The control feature depends on `neo-test` through
   `kernel/Cargo.toml:2558`. It bypasses only `RangeError::Reserved`
   (`kernel/src/loader/elf.rs:287`), retaining user-half rejection. The
   crafted heap-base image must both return success and translate as mapped
   (`kernel/src/test_harness.rs:46098`). That demonstrates the negative
   control's intended behavior in code; the successful guest run is Seat L's
   report (PR-body `:62`), not a run I performed.

5. **PASS — host boundary tests and guest oracle; OPEN — largest image evidence.**
   I ran the seven unchanged host tests from the named commit, mounting the
   unchanged range module: **7 passed, 0 failed**. These cover rounding,
   exact-end acceptance, a one-byte crossing, all reserved parts including
   the lower stack guard, empty segments, overflow and kernel-half ordering
   (`tools/elf-range-tests/src/lib.rs:20`, `:26`, `:39`, `:52`, `:69`, `:75`).

   The guest scenario checks seven reserved images for the specific error,
   absent probe mappings and unchanged live-frame count
   (`kernel/src/test_harness.rs:46107`): heap, straddle, heap end, gap,
   stack, upper guard, and valid-prefix/invalid-suffix. The prefix case
   probes both segments (`:46137`). Exact-end acceptance is checked at
   `:46144`, and kernel-half classification at `:46154`. The xtask oracle
   requires each diagnostic (`tools/xtask/src/main.rs:26364`). Lower-guard
   and arithmetic-overflow cases are host-tested rather than among these
   seven guest images.

   I found no plausible ordinary in-tree link layout that needs the excluded
   range: all seven custom scripts start at `0x400000`
   (`userland/neo-init/linker.ld:28`, `userland/neo-worker/linker.ld:17`,
   `userland/neo-shell/linker.ld:17`, `userland/neo-arthur/linker.ld:17`,
   `userland/fetch-broker/linker.ld:13`, `userland/fault-probe/linker.ld:13`,
   `userland/template-app/linker.ld:13`); both user targets use static,
   small-model linking (`userland/x86_64-neoplutarch-user.json:15`,
   `userland/x86_64-unknown-neoplutarch.json:17`). The ceiling is 64 TiB,
   rather than a tight executable-size budget. However, low link origins
   and code-model settings are not a measured highest PT_LOAD end. No built
   program artifacts or largest-image segment inventory were available in
   this checkout or the cited evidence. I did not build the full program
   set and therefore cannot identify and quote the largest program's actual
   highest aligned segment. That requested empirical comparison remains
   **OPEN**, not a demonstrated false refusal.

6. **PASS — inspected existing fixture/layout compatibility; sweep is reported evidence.**
   In addition to the seven link scripts above, I checked the pre-existing
   hand-built loader fixture in `kernel/src/test_harness.rs:51258`: its
   PT_LOAD is `[0x400000, 0x401000)`, so it still reaches the intended quota
   failure at the page-table allocation, not a new reserved-range error.
   Fixed-page fixture builders load no ELF, as checked in item 1. No
   pre-existing test image inspected acquires a new range refusal.
   PR-body `:63` reports **35/35 on four CPUs**, including `mem_quota`,
   `login_arthur_permission` and both B-22 scenarios. I did not repeat that
   sweep; it proves the programs exercised by those scenarios, and should
   not be expanded into an independently verified inventory of every
   feature-specific executable. The largest-image evidence note in item 5
   remains applicable.

7. **PASS — required prior-art disposition present and appropriate.**
   The PR-body has a Prior art section at `:73`, explaining that this is a
   bounds correction in an existing loader. That matches the actual diff:
   no driver, protocol, new format implementation, cross-CPU algorithm,
   locking change or scheduler behavior change. The constant block's
   placement in `sched/process.rs` does not make it an SMP change. Thus the
   driver trap bank, concurrency pitfall table and unfamiliar-feature survey
   triggers (`CLAUDE.md:1021`, `:1043`, `:1063`) do not apply. No borrowed
   implementation, license/freshness assertion or missing applicable survey
   was found. The local overwrite pitfall is documented in
   `kernel/src/loader/elf_range.rs:14` and the PR-body design at `:9`.

Validation performed: fetched dispatch and queue line; read exact-commit diff,
loader, layout and accounting paths, fixed-page fixture builders, existing ELF
fixture, scenario/oracle and separate PR-body draft. Extracted only the two
unchanged host source files into `.relay1005-artifacts` and ran
`rustc --edition=2024 --test .relay1005-artifacts/tools/elf-range-tests/src/lib.rs
-o .relay1005-artifacts/elf-range-tests`, then that binary (7/7 PASS).
No kernel build, full userland build, QEMU run, close-gate or integration sweep
was performed; QEMU was unavailable. Semantic search was unavailable; used
direct reads. No implementation changes or changes to the reviewed branch.

Cleanup: removed `.relay1005-artifacts` (extracted host sources and test binary); ran worker cargo clean against the relay's dedicated target directory; created no throwaway checkout/worktree or build output outside the worker folder, and removed no pre-existing files.
