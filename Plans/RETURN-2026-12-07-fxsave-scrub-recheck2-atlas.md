<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 710 — x87 pointer scrub round-three re-check (Atlas)

**CLOSED for the requested code re-check.** The QEMU boot blocker is fixed; the full-width observer is safe in its boot-only calling context and supplies the missing high-half discriminator when it validates. This is not an affected-AMD silicon measurement: QEMU reports `wide=unobservable fop=untested`. A target photo/measurement remains necessary for a target-specific full-width/FOP verdict.

Read the requested `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` after `git fetch origin`. The explicit relay-710 request and `Plans/RELAY-QUEUE.md:548` supply this RETURN and branch, superseding the historical relay-580 destinations. Reviewed exactly `631605982..32d865e6c`, one commit on `claude/ot123-fxsave-leak`. Independently ran `git range-diff 1c0117b18..48485751c ba37258e4..631605982`: all six earlier commits are `=`. All implementation line references below are at `32d865e6c`.

## P1 — CLOSED: writable operand, conditional measurement, scenarios reach assertions

`kernel/src/arch/x86_64/fpu.rs:53` now defines `FPU_SCRUB_ENV` as `static mut`. The linked scenario ELF puts its 28 bytes at `ffffffff8034f708` in `.data`; `readelf -SW` reports that section `WA`. Exact-symbol search finds only the definition and the FLDENV read at `:74`, no writer. Making the operand writable satisfies QEMU's erroneous write-access probe without adding a write to the environment.

At `fpu.rs:775`, FLDENV measurement requires `testable && (forced || (needed && !fninit_clears))`. `bool::then` at `:778` is lazy. On the ordinary verified-FNINIT path the FLDENV helper is not called, and the final code is FNINIT (or none if no scrub is needed). The runtime dispatch at `:66`/`:71` jumps past FLDENV. The normal QEMU report confirms `fninit_clears=1 fldenv_clears=- scrub=fninit`.

Both scenarios independently booted and reached PASS under QEMU **10.2.3 (v10.2.3)**, at 1 and 4 CPUs; details below. Forced FLDENV deliberately remains UNVERIFIED on this emulator, and the scenario passes only with the expected surviving FIP/FDP and agreement between the self-test and switch result. This is a passing negative control, not successful scrubbing by QEMU's FLDENV.

Report retention is at `fpu.rs:812`–`:816`; replay follows the identity output in `kernel/src/drivers/fb/progress.rs:64`–`:67`. `fpu.rs:837` draws the report, `:839` separately draws the warning, and `:841` records the combined result. `kernel/src/test_harness.rs:51611` rejects a report that was not drawn; both scenario feature sets bring in that check through `kernel/Cargo.toml:820`/`:824`. Thus their PASS includes the console-draw assertion. No screenshot-based claim is made here.

## Check 6 — CLOSED for observer safety and the conditional full-width verdict

The instruction walk in `kernel/src/arch/x86_64/fpu.rs:607`–`:614` is sound for its callers:

1. FNSTCW saves the original FCW without checking pending exceptions. The seed and clean image have all six masks set, so no unmasked exception is pending on entry.
2. The first FLDCW unmasks the already-set PE. It cannot fault on the previously masked PE before loading the new FCW; the newly pending exception is deferred to a subsequent waiting instruction.
3. FXSAVE64 does not check pending x87 exceptions. It captures the full pointer representation while ES is asserted.
4. FNCLEX is non-waiting and clears the pending exception/ES before the second FLDCW restores the original FCW. No waiting instruction is executed in the hazardous interval.

The non-waiting behavior and AMD's ES-dependent pointer save are documented in [AMD APM volume 5, FXSAVE](https://docs.amd.com/api/khub/documents/w13cmcpL4f9MCT4WPN6eDg/content#page=56); see also [Intel SDM volume 1, x87 exception handling](https://cdrdv2-public.intel.com/843827/253665-sdm-vol-1-dec-24.pdf#page=233). The Rust comment's word “control” alone would not prove safety: FLDCW can check an already pending unmasked exception. Here the ordering and entry masks are the proof.

Interrupt analysis: this private helper is reached only inside the claimed BSP boot self-test (`fpu.rs:723`, `:738`, `:770`, `:779`). Kernel entry has IF=0 and calls `enable_sse` before installing traps (`kernel/src/main.rs:600`–`:640`); timer interrupts, scheduling, and AP startup have not begun. There is therefore no maskable interrupt/context switch in the unmasked interval. An interrupt does not itself execute a waiting x87 instruction or deliver #MF just because ES is set. A hypothetical returning handler would need to avoid waiting x87 operations and preserve the observed state; this helper must not be generalized to arbitrary interrupt-enabled callers on the strength of its current comment. An NMI at this pre-IDT boot point is already outside the boot's recovery contract, not a new schedulable FPU state introduced by this patch.

The helper intentionally clears exception flags rather than preserving all FSW state. That is permitted by the boot reset contract at `fpu.rs:694`; each subsequent candidate re-seeds at `:673`, final FNINIT is at `:783`, and the caller immediately loads kernel FP defaults at `kernel/src/arch/x86_64/mod.rs:228` (FNINIT plus LDMXCSR at `:109`). No thread state exists to lose.

Validation at `fpu.rs:741` requires the exact full 64-bit FDP of the higher-half THREE static, matching low FIP, and a nonzero FIP high half. A zero-only or truncated observer cannot validate. The decoder at `kernel/src/arch/x86_64/fpu_logic.rs:338` reads all eight bytes of both pointers and the architectural eleven FOP bits. With `wide=true`, `fpu.rs:679` requires both the low tuple and the full tuple to be zero. Its short-circuit on a failed low check cannot falsely pass. The restored candidate image supplies PE just as the seed did, so the candidate read cannot silently fall back to an ES=0 save that leaves the zero-initialized output untouched. Check 3 establishes that prerequisite.

Qualification retained: `wide=false` explicitly permits only the low-width check at `:679`; it is reported as `wide=unobservable`, not evidence of clear high halves. Similarly `fop_seeded` at `:740` distinguishes a meaningful FOP test from a zero that was never seeded. A `scrub=fninit` line alone is not a measured full-width/FOP verdict. The old missing-observer code issue is closed; no claim that affected silicon has actually passed is made.

## Check 3 — CLOSED: masked PE does not bypass the ES=0 restore case

`seed_b` at `kernel/src/arch/x86_64/fpu.rs:646` executes FNINIT then an exact FLD of 2.0. Its saved FCW is 0x037f, FSW has no exception/ES, and its x87 stack is nonempty. The image is saved before seed A runs (`:759`–`:761`). The clean-image edits clear bytes 6..24 and OR only PE (bit 5) into FSW (`:767`–`:769`); they do not set ES (bit 7) or unmask PE. Neither candidate modifies that saved image.

FXRSTOR (`fpu.rs:121`) therefore restores masked PE with ES=0. For XRSTOR (`:126`), seed B makes the x87 component non-init and the save records its presence in XSTATE_BV, so the edited x87 component is loaded rather than replaced by init state. Its FCW still masks PE and ES remains 0. Neither restore raises #MF. The following FNSTENV/FCW restoration at `:576`–`:577` also leaves PE masked. Only the explicit observer unmask at `:611` makes ES=1. Consequently the test continues to exercise the leaking ES=0 restore condition on both backends, while still enabling an ES=1 observation afterwards.

## Check 4 — CLOSED: prior fixes and switch ordering retained

The assembly scrub body at `kernel/src/arch/x86_64/fpu.rs:63`–`:85` is unchanged in this round. It still precedes the backend choice and FXRSTOR/XRSTOR at `:117`–`:126`. No switch, scheduler, syscall or IRQ entry assembly changed. F1 remains closed: no dummy data instruction injects a new kernel pointer during the runtime scrub. F2 remains closed: no alias-based substitution; the published byte selects the stated operation. F3 remains closed: reset-only BSP test, final reset, then kernel control load. Completion publication at `:800` remains before scheduler admission, and the unchanged feature-gated assertion is at `kernel/src/sched/scheduler.rs:575` before `Thread::adopt_current` at `:580`.

The feature-off macro at `fpu.rs:80` remains empty. New executable boot-test/report code and the mutable operand are feature-gated; the progress replay call is gated too. The Cargo change adds the framebuffer console to the test feature only. No feature-off switch behavior changes. Relay 700's binary-equality test was not repeated against this different main base; this round's kill-switch conclusion is from the scoped diff and gates, not a newly claimed binary comparison.

## Validation

- `cargo test -p fpu-logic-tests`: **28 passed, 0 failed**, including the full-width decoder and PE-bit tests.
- QEMU wrapper reports `QEMU emulator version 10.2.3 (v10.2.3)`; same existing container-backed emulator/boot tooling as relay 700.
- Ran `PATH=/tmp/atlas-fxsave-bin:$PATH LIMINE_DIR=/tmp/atlas-fxsave-limine NEO_SMP=<1 or 4> cargo neo-test <scenario> --no-meta` in the clean detached review worktree at `32d865e6c`:

| Scenario | CPUs | Backend | Result |
|---|---:|---|---|
| `fpu_pointer_scrub` | 1 | FXRSTOR | PASS; scrub=1 verified=1; no FIP/FDP leak |
| `fpu_pointer_scrub` | 4 | FXRSTOR | PASS; same verdict |
| `fpu_pointer_scrub_fldenv` | 1 | FXRSTOR | PASS; scrub=2 verified=0; FIP/FDP leak detected |
| `fpu_pointer_scrub_fldenv` | 4 | FXRSTOR | PASS; same negative-control verdict |

Also booted the saved normal-scenario ISO directly with `-machine q35 -cpu max -smp 4 -m 512M` and the debug-exit device under the same QEMU: **PASS, exit 33**, with `FPU save=xsave area=832 mask=0x7`, exercising XRSTOR. All QEMU runs report `fop=untested wide=unobservable`; these are explicitly not high-half/FOP silicon measurements. Logs are retained locally under `/tmp/atlas-710-*` and the review worktree's `target/neo-test/`.

RAG health refused the connection at `127.0.0.1:8404` (curl exit 7); used direct reads and exact-symbol searches. No implementation edits, close-gate run, or disk reclaim. RETURN branch: `codex/fxsave-scrub-recheck2-atlas`.
