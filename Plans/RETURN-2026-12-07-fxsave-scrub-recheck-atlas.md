<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 700 — x87 pointer scrub fix re-check (Atlas)

**OPEN / do not land this head yet.** The original FILD kernel-address injection, alias-dependent choice substitution, and inaccurate preservation contract are corrected. However, the new unconditional FLDENV candidate measurement faults on QEMU 10.2.3 TCG because its constant environment is read-only. The normal and forced-FLDENV scenarios cannot reach their assertions. The affected-AMD high-half question also remains unverified; FNINIT-first is selection priority, not an FNINIT prefix on the FLDENV path.

Read the requested `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` after fetching origin. Its old relay-580 destinations are superseded by this request and the matching relay-700 row at `Plans/RELAY-QUEUE.md:538`: branch `codex/fxsave-scrub-recheck-atlas`, this RETURN. Reviewed fix `0b29d527c984f59fd4a9f65ab5efb9431a834751..48485751cb231ed440e178fc4efee78448423227`, exactly one commit. The base is main `1c0117b1820dfdb9f409dfc7ec5fa0a19839d907`. Independently ran `git range-diff 8182e773e3..5838d62a9 1c0117b18..0b29d527c`: all five earlier commits `=`. Implementation references below are at `48485751c`, not the RETURN branch's newer main ancestry.

## Requested checks

1. **F1 original injection CLOSED; full-width confidentiality qualification in check 6.** `kernel/src/arch/x86_64/fpu.rs:63` skips for code 0, otherwise executes FNCLEX, then FNINIT for code 1 (`:68`) or FLDENV for code 2 (`:71`). There is no non-control x87 load in the runtime scrub. FLDENV loads pointer values from its operand image; it does not record the address of its own instruction or operand as FIP/FDP. Thus placing the environment in the kernel image does not recreate FILD's address injection. AMD's [APM volume 5, FLDENV, printed page 268](https://kib.kiev.ua/x86docs/AMD/AMD64/26569_APM_v5-r3.16.pdf#page=298) describes loading the environment, including the pointers and opcode.

   The 28 bytes are defined at `kernel/src/arch/x86_64/fpu_logic.rs:285` and instantiated as `FPU_SCRUB_ENV` at `fpu.rs:50`:

   ```text
   offset 00: 7f 03 00 00    FCW = 0x037f
   offset 04: 00 00 00 00    FSW = 0
   offset 08: ff ff 00 00    FTW = 0xffff (all empty)
   offset 0c: 00 00 00 00    FIP low
   offset 10: 00 00 00 00    FCS / FOP
   offset 14: 00 00 00 00    FDP low
   offset 18: 00 00 00 00    FDS
   ```

   Confirmed those bytes in the linked scenario ELF's `.rodata` at `0xffffffff802f8677`. The self-test clears save-image bytes 6..24 (`fpu.rs:680`, `fpu_logic.rs:298`) and tests all three reported fields through the real restore helper (`fpu.rs:607`). The forced scenario now captures FIP/FOP/FDP (`kernel/src/test_harness.rs:51515`), compares against the reader's own tuple or all zero (`:51607`), and requires the self-test verdict to match switch cleanliness (`:51620`), plus code 2 and an armed unverified control. This closes the old FDP-only assertion gap **in source**. It is not an executed PASS at this head: see the boot failure below. QEMU's absent FOP recording also leaves its FOP comparisons without discriminatory power, as the scenario documents at `:51439`.

2. **F2 CLOSED under the revised, explicit UNVERIFIED policy.** Exact-symbol searches find no `FPU_SCRUB_ALIAS`, `FPU_SCRUB_WORD`, or `set_scrub_alias` in kernel source. `git diff 1c0117b18 48485751c -- kernel/src/main.rs` is empty. The helper directly dispatches the published byte at `fpu.rs:63`; no alias-zero condition silently substitutes a different operation.

   Production selection at `fpu.rs:691` passes `expected || observed` to `choose_scrub`. `fpu_logic.rs:186` selects none if unnecessary, otherwise the first verified candidate (FNINIT then FLDENV), otherwise FNINIT with `verified=false`. `fpu_logic.rs:258` prints `UNVERIFIED` and explicitly warns about surviving pointers. This last row is intentionally **not** a measured-success guarantee; it is the policy the new request expressly allows. The forced test override at `fpu.rs:695` is explicit and also reports FLDENV's measured verdict. Temporary byte stores during candidate measurement occur before admission; final publication is `:703` followed by completion at `:705`.

3. **F3 CLOSED for the stated boot contract and valid ordering.** `fpu.rs:621` expressly says boot CPU, before any scheduler/thread, reset rather than preserve. The once claim is separate (`:644`) from completion (`:705`); the actual final reset is `:688`. The caller tests immediately before `load_kernel_fp_control` (`kernel/src/arch/x86_64/mod.rs:227`, `:230`). Every per-CPU scheduler acquires completion and asserts it before `Thread::adopt_current` (`kernel/src/sched/scheduler.rs:575`, `:580`).

   The BSP calls `enable_sse` at `kernel/src/main.rs:633`, finishes the decision synchronously, and only much later launches APs at `:922`; its scheduler follows at `:935`. An AP calls `enable_sse` at `kernel/src/arch/x86_64/smp.rs:320`, returns from the already-claimed decision without resetting the test area, then reaches its scheduler through `scheduler.rs:487`. Hence APs may construct schedulers before the BSP's scheduler exists, but **after the BSP's scrub completion**. The assertion cannot fire on an admitted AP in that valid order. It is an order assertion, not an independent check of caller identity or heterogeneous-CPU scrub efficacy.

4. **CLOSED.** Relative to both the fix parent and rebased main, `kernel/src/sched/scheduler.rs:572` adds exactly eight lines: three comment lines, the feature gate, and the four-line assert. No scheduling logic, allocation, thread state, or ordering changed. Feature-off compilation removes the assert.

5. **CLOSED; feature-off binary equality reproduced.** Same temporary worktree path, installed `nightly-2026-04-16`, default features without `fpu-pointer-scrub`, and `NEO_BUILD_ID=atlas-fxsave-recheck-700`; ran `cargo build -Zjson-target-spec --bin kernel` from `kernel/` at the fix head and rebased main. Extracted sections with objcopy and compared with cmp:

   | Section | Bytes | SHA-256 on both revisions |
   |---|---:|---|
   | `.text` | 3,043,780 | `aeae539daf00bb0a75b0116cb13164a516cff00dd0342ba6d3c00ea8440ac574` |
   | `.rodata` | 192,025 | `fd2cb4e2b4a3033dafe25f2c2f04479c480a0909b803c6cd4954ade6fd2333d5` |

   This comparison is against the supplied rebased main base, not a later moving `origin/main`, and uses matching build IDs/configurations.

6. **OPEN for a definite affected-AMD silicon verdict; no demonstrated high-half leak in this review.** A 32-bit image alone is not proof that high halves survive: Intel explicitly specifies that FLDENV loads the low halves and clears the upper halves ([SDM volume 1 §8.1.8, printed page 8-9](https://kib.kiev.ua/x86docs/Intel/SDMs/253665-060.pdf#page=201)). On that specified behavior the answer is **no**: the zero image clears the full pointers. The AMD FLDENV description and [APM volume 2 environment formats, printed page 313](https://kib.kiev.ua/x86docs/AMD/AMD64/24593_APM_v2-r3.25.pdf#page=361) establish truncated image fields but do not supply an explicit upper-half clearing rule for the affected parts. I did not establish that those parts retain high halves, nor obtain a target measurement proving they clear them. Do not turn the image width into an asserted AMD hardware bug or treat Intel's statement as an AMD measurement.

   The branch cannot measure this distinction: `fpu.rs:564` returns `(u32,u16,u32)` from FNSTENV; `scrub_clears` at `:613` can declare success with both high halves unobserved. `fpu_logic.rs:159` acknowledges the image width but provides no full-width discriminator. **If an affected implementation retains upper bits, FNINIT-first does not cover the FLDENV fallback**: choosing `(needed=true, fninit_clears=false, fldenv_clears=true)` selects code 2, and `fpu.rs:67` jumps past FNINIT on every such restore. A boot-time FNINIT cannot clear bits left by a later outgoing thread.

   Concrete discriminator: outgoing thread A sets FIP/FDP above 4 GiB with nonzero high halves and distinct low halves; restore B's non-init ES=0 image via forced FLDENV; capture the complete live pointers before any new data instruction. On these parts a plain ES=0 FXSAVE64 is itself an unreliable observer; use a validated full-width observer (for example an explicitly validated unmasked-exception/ES=1 save probe). Require zero or B's complete pointers. This is an unperformed target check, not a claimed reproduction.

## New reproduced blocker: FLDENV candidate crashes boot on the stated QEMU version

**OPEN / P1, `kernel/src/arch/x86_64/fpu.rs:50`, `:71`, `:682`.** Every testable feature-on boot measures FLDENV, even when FNINIT already verified. The operand is immutable `.rodata`. QEMU v10.2's [helper_fldenv](https://github.com/qemu/qemu/blob/v10.2.0/target/i386/tcg/fpu_helper.c#L2425) calls `access_prepare(..., MMU_DATA_STORE, ...)`, incorrectly demanding write permission for this architectural load. Consequently CR0.WP plus the read-only environment faults before the decision/report, with the IDT still absent. This is a QEMU compatibility blocker, not evidence that real FLDENV writes its operand on silicon.

Concrete input: unmodified head, QEMU 10.2.3 TCG, four CPUs, the normal `fpu_pointer_scrub` scenario. Runner invocation used `PATH=/tmp/atlas-fxsave-bin:$PATH LIMINE_DIR=/tmp/atlas-fxsave-limine NEO_SMP=4 cargo neo-test fpu_pointer_scrub --no-meta`. All four runner attempts exited 0 after only Limine module-loading lines, with no kernel boot report or scenario PASS. The forced-FLDENV scenario likewise failed on its single requested attempt. The feature-off control ran separately and **passed** on one attempt: `leaked_fip=1 leaked_fop=0 leaked_fdp=1 scrub=0 verified=0`, exit status 33. Thus the control remains armed and the same boot toolchain runs the kernel when the scrub feature is absent.

A separate QEMU diagnostic boot of the same normal-scenario ISO (`-cpu qemu64 -smp 4 -m 512M -d int`) recorded:

```text
#PF error=0003 (present, write, supervisor)
RIP=ffffffff81cc2878  CR2=ffffffff81e54677
CR0=80010033  IDT base=0 limit=0
then #DF, then triple fault
```

The matching ELF disassembly places FLDENV at `fpu_restore_area_asm+0x18 = 0xffffffff80166878`, operand `FPU_SCRUB_ENV = 0xffffffff802f8677`. Both diagnostic addresses differ by the same KASLR slide `0x1b5c000`. The fault is therefore exactly this FLDENV and its read-only operand. The compatibility issue must be addressed before claiming the forced scenario reaches its new assertions or the normal feature-on boot publishes any scrub on this emulator.

## Validation and limits

`cargo test -p fpu-logic-tests`: **25 passed, 0 failed**, including all decision rows, exact verified/UNVERIFIED reports, pointer offsets, clean save-image range, and the all-empty FLDENV image. Feature-off builds passed and sections matched as above; feature-on scenario builds assembled and linked. No implementation edits were made. RAG health at `http://127.0.0.1:8404/health` refused the connection (curl exit 7); used direct reads and exact-symbol searches. No close-gate run or disk reclaim. This RETURN closes the three original defects within the revised contract, but does not clear landing because of the reproduced feature-on QEMU boot failure and the explicitly unresolved affected-part high-half verification.
