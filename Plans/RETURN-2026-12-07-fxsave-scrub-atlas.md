<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 689 — OT-123 Phase 2 x87 pointer scrub (Atlas)

**FAIL — do not land this head.** The dummy-load fallback replaces the old FIP with a kernel text address. Moving its operand into the HHDM fixes FDP, but not FIP. The existing forced-FILD scenario passes while exposing that address. Alias setup failure also continues boot using an unverified FNINIT. Publication is race-free in the current boot order; the self-test resets the FPU rather than preserving its incoming state.

Dispatch read as instructed: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`. Relay 689's actual assignment is the row in `Plans/RELAY-QUEUE.md:527`, matching the supplied request; the old dispatch's relay-580 branch/file names do not replace relay 689's names.

Reviewed `claude/ot123-fxsave-leak`, pinned at `5838d62a988f9913dc25254e0754b9e0c0b86617`, against `8182e773e3fbed8792e3ec47b6ed0b0ec3418294`: five commits, eleven files, +718. All implementation line references below refer to that pinned head. Read CP-45 (`docs/concurrency-pitfalls.md:2380`), CP-108 (`:4768`), and CP-117 (`:4949`). This RETURN is docs-only, on `codex/fxsave-scrub-atlas`; no implementation fix or PR is included.

## Findings and concrete sequences

### F1 — FAIL / P1: the FILD fallback exposes the executable slide through FIP

`kernel/src/arch/x86_64/fpu.rs:79` executes FILD in kernel text. Its operand at `:77` is the HHDM alias, but FIP records the **instruction** address. On the restore behavior this mitigation targets, the following FXRSTOR/XRSTOR does not replace that pointer for an incoming non-init x87 image with ES=0. The incoming thread can execute FNSTENV without privilege and recover the low 32 bits of kernel text. `fpu_logic.rs:157` describes the pointers collectively as naming the HHDM word; that is wrong for FIP.

Concrete sequence: select `Scrub::Fild` (an inconclusive self-test does this in production, or use `neo-test-fpu-pointer-scrub-fild`); publish a valid alias; switch to a reader whose saved x87 state is non-init with ES=0; let `fpu_restore_area_asm` execute FNCLEX, EMMS, FILD, then restore; read FNSTENV bytes 12–15 before executing another x87 data instruction. They identify the shim's FILD, not the reader's saved FIP or a public address.

**Reproduced under QEMU TCG with four CPUs.** A temporary audit-only edit captured bytes 12–15 alongside the existing FDP capture in `test_harness.rs:51460` and printed them after the reader completed. No scrub code or scenario assertions changed. The retained serial capture and matching helper disassembly were rechecked before committing this RETURN. Result:

```text
limine executable virt=0xffffffffc8146000
reader_fip=0xc817c25c
fpu_restore_area_asm=0xffffffffc817c234
scrub_fild_low32=0xc817c25c
reader_fdp=0x1d9fccb4 alias=0xffff80001d9fccb4 leaked=0 scrub=2
NEO_TEST/1 event=PASS name=fpu_pointer_scrub_fild leaked=0 scrub=2
```

Objdump places FILD at `fpu_restore_area_asm+0x28`, linked address `0xffffffff8003625c`. Subtracting its low 32 bits from `reader_fip` recovers slide `0x48146000`, agreeing with the boot's executable virtual base. This is an instruction-pointer disclosure even though the operand-pointer assertion passes. The capture was from the scenario's kernel reader; the inference to ring 3 uses FNSTENV's unprivileged availability, not a claim that this run contained a user-mode exploit probe. The temporary source edit was restored.

The tests only retain FDP (`test_harness.rs:51443`, `:51472`, `:51482`) and the forced leg checks only that FDP equals the alias (`:51551`). Add a discriminator for FIP as well as FDP, including a first ring-3 observation. The fallback needs an address-safe instruction location or another verified method; changing the operand alias alone cannot fix it. A [primary Linux patch report](https://lkml.iu.edu/hypermail/linux/kernel/2610.0/11306.html) independently describes the same FILD instruction-address exposure; that report is corroboration, not an 80E3 measurement.

### F2 — FAIL / P2: alias setup failure keeps unverified FNINIT active after boot

`fpu.rs:74` branches to FNINIT at `:83` whenever the alias is zero, regardless of the self-test's choice. `set_scrub_alias` returns false on a failed check (`:666`, `:681`), and `main.rs:939` merely prints `alias=none` before proceeding to `sched::init_bsp` at `:945`. There is no distinction between the explicitly allowed temporary pre-alias FNINIT and a permanent alias-setup failure.

Concrete failure input/sequence: `fnstenv_ok=true`, `fninit_zeroed=false` selects code 2; make the alias readback disagree with `FPU_SCRUB_WORD`, so `set_scrub_alias` returns false and the alias remains zero; continue boot as the caller does; outgoing thread A loads an x87 marker and switches to B with ES=0. The shim takes FNINIT, whose pointer-clearing property this boot already failed to verify, then the affected restore leaves the surviving pointers visible to B. An unusable FNSTENV result gives the same unjustified choice. This is an error-path analysis, not an observed FNINIT failure on QEMU or the laptop.

For a fault-injection discriminator, force alias readback failure after selection of FILD and require boot to refuse thread admission or establish a verified safe alternative. The healthy boot's earlier executable-response `expect` (`main.rs:680`) makes a missing response an unsuitable normal-boot reproduction; the explicit readback-failure path is the relevant one. Retaining FNINIT only during the early, pre-admission window is consistent with the dispatch.

### F3 — FAIL to the literal state-preservation requirement; current boot resets are intentional

`decide_pointer_scrub` never saves its incoming FPU image. Its save at `fpu.rs:630` saves **mark B**, and its restore at `:632` restores that test image. It finishes with FNINIT at `:639`. Concrete sequence: enter it with FCW=0x027f and an occupied x87 stack containing 7; after it returns, FCW is 0x037f and the stack is tagged empty. That is reset, not restoration of the state disturbed by the test.

This is not evidence of current live-thread corruption: the BSP calls it at `arch/x86_64/mod.rs:226` before adopting any thread, then deliberately loads kernel FP defaults at `:229`. APs skip the test. Resetting is sensible at that location, and the test does not leave mark B tagged live. Nevertheless, criterion (4)'s explicit preservation claim does not hold; either preserve the incoming image or state the narrower boot-reset contract. No claim of a transparently reusable self-test is justified.

## The six requested checks

1. **PASS — feature-on restore coverage.** `fpu-pointer-scrub` implies `xsave-fpu` (`kernel/Cargo.toml:398`), so both runtime save policies go through `fpu_restore_area_asm`: its scrub precedes FXRSTOR at `fpu.rs:130` and XRSTOR at `:135`. All three context-switch variants call it (`context.rs:124`, `:154`, `:186`), as do syscall return (`syscall.rs:1034`), timer return (`timer.rs:299`), and common IRQ return (`idt.rs:434`). First switch-in restores the constructed `FpuState::new_initial` image (`fpu.rs:173`). No feature-on inter-thread restore bypass was found, apart from the deliberate undecided-code-0 self-test restore before thread admission.

   The compile-time non-XSAVE user-entry leg is `context.rs:253`: FNINIT then direct FXRSTOR. It is unreachable with this feature enabled, so it does not use the newly selected scrub. The other direct FXRSTORs (`syscall.rs:932`, `timer.rs:164`, `idt.rs:407`) are likewise feature-off legs. There is no sigreturn implementation or separate signal FPU image restore. Returning breakpoint/user-copy exception paths resume the same thread and have no x87 image restore; page-fault process death switches through the scheduler. Do not describe feature-on runtime FXSAVE fallback as the compile-time non-XSAVE build.

2. **PASS — ordering, exception handling, saved image and caller registers, within the running kernel's eager-FPU state; F1 still fails confidentiality.** FNCLEX at `fpu.rs:71` precedes EMMS/FILD, so an outgoing pending unmasked x87 exception is cleared before the waiting instructions. EMMS empties the tags; loading a readable int32 is exact and has stack room. The scrub changes no save-buffer bytes and runs before the full restore. Push/pop preserves the RAX borrowed for the alias (`:76`, `:80`); the existing XRSTOR mask setup separately clobbers EAX/EDX, and syscall return already preserves its result in R15 (`syscall.rs:1032`). A blanket claim that the entire restore helper preserves RAX would be false.

   EM is explicitly cleared at `mod.rs:157`. No lazy-FPU code sets TS during scheduling. **Inherited boot limitation:** `enable_sse` does not explicitly clear CR0.TS (`mod.rs:156`); TS=1 would cause #NM, including in the old boot FNINIT path. The successful boots establish TS=0 for these runs, not an all-handoff-state guarantee. This branch does not introduce a TS transition, and the scrub is legal in the runtime TS=0/EM=0 state.

3. **PASS for the decision table and early fallback; FAIL end-to-end because of F1/F2.** `choose_scrub` (`fpu_logic.rs:169`) chooses FNINIT only for `(true,true)` and FILD for all three other rows. CPUID prediction and observed leak are reporting-only; no self-test result publishes code 0. Before alias publication, the shim does use FNINIT as requested. That permitted window must not silently extend through failed alias setup and user admission.

4. **PASS for race-free choice publication; FAIL for literal self-test preservation (F3).** BSP testing completes near entry (`main.rs:633`) before AP launch (`:922`); `SCRUB_DECIDED.swap` therefore cannot race the BSP test with an AP test. The selected byte is stored once with Release (`fpu.rs:650`); AP calls return at `:600` and never republish it or touch the test area. APs do RMW the once guard, so “read only” applies to the selected policy, not every related atomic. The alias is separately published once at `:684`; aligned x86 assembly loads see a coherent old/new value. It is published before the BSP scheduler, **after AP bootstrap schedulers already exist** (`sched/scheduler.rs:485`), explaining the early alias-zero fallback. This is not a claim that every scheduler is created after alias publication. The FNINIT choice is measured on the BSP only; this review does not establish that a heterogeneous AP necessarily has identical pointer-reset behavior.

5. **PASS — kill-switch byte comparison reproduced against the pinned main base.** The audit builds used the same temporary worktree path, same installed `nightly-2026-04-16`, same default feature set without `fpu-pointer-scrub`, and `NEO_BUILD_ID=atlas-fxsave-audit`. Build command: `cargo build -Zjson-target-spec --bin kernel` from `kernel/`; sections extracted with objcopy. The retained sections' lengths and hashes were rechecked before committing this RETURN. Both revisions produced:

   | Section | Bytes | SHA-256, identical on both revisions |
   |---|---:|---|
   | `.text` | 3,043,780 | `2c5cfe8056e282b97708a6c2b414c0126a096a57a1d18e6badc49aae3e396284` |
   | `.rodata` | 192,025 | `b4e8c1c9f87ae4e4ae5f7c7337364fa187e50cf90fb26dd4f689d22adf45f211` |

   This verifies the default feature-off build, not equality between differently configured product images or differing embedded build IDs. The feature-on kernel also assembled and linked successfully.

6. **PASS — host decision KATs and armed control; incomplete pointer confidentiality coverage (F1).** `cargo test -p fpu-logic-tests`, rerun at the pinned head before committing this RETURN: **21 passed, 0 failed**. Tests cover AMD/no-leaf/no-bit/other-bits, AMD with XSaveErPtr, Intel/unknown vendor (`lib.rs:224`, `:235`); all four selection rows (`:244`); both codes (`:254`); exact report payloads for both formatting alternatives (`:262`); and hand-laid FNSTENV offsets (`:288`). No existing KAT was removed or weakened. These pure KATs do not exercise alias-failure assembly behavior or incoming-state restoration.

   Unmodified scenarios, each one attempt under QEMU 10.2.3 TCG, `NEO_SMP=4`, `--no-meta`:

   | Scenario | Result | Observation |
   |---|---|---|
   | `fpu_pointer_scrub` | PASS | FDP=0, `scrub=1`, `leaked=0` |
   | `fpu_pointer_scrub_fild` | PASS | FDP equals HHDM alias, `scrub=2`, `leaked=0` |
   | `fpu_pointer_scrub_off` | PASS | FDP=`main_mark=0x8c369268`, `scrub=0`, `leaked=1` |

   The runner selects qemu64 for all three (`tools/xtask/src/main.rs:18451`, `:18591`): their boot logs say `save=fxsave area=512 mask=0x3`. They do not exercise actual XSAVE by default. I additionally booted the original forced-FILD ISO with `-cpu max -smp 4`: PASS, `save=xsave area=832 mask=0x7`, FDP equal to the alias. The temporary FIP capture described in F1 is a separate diagnostic run and also retained the original scenario PASS.

## Bounds and disposition

The scenario comments (`test_harness.rs:51411`) and CP-117 explicitly limit their claim to QEMU plumbing; none claims a silicon verdict. That scope statement is correct, but passing the FDP-only scenario does not demonstrate FIP confidentiality even on QEMU. The 80E3 boot photo must record `leak_expected`, `leak_seen`, `fnstenv`, `fninit_zeroes`, `scrub`, and the alias line; no laptop measurement was available in this review. A silicon boot report cannot close F1's demonstrated unsafe fallback or F2's error path by itself.

RAG health at `http://127.0.0.1:8404/health` refused the connection (curl exit 7); used direct source reads and exact-symbol searches. QEMU/xorriso came from the already installed `neoplutarch-dev:latest` container; builds used the host's pinned Rust toolchain. No close-gate run, disk reclaim, or implementation changes in the RETURN commit. **Landing remains blocked by F1; F2 also needs a fail-closed error policy.**
