<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 690 — x87 pointer scrub, information-flow read (Depak)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` (the relay-690 line in
`Plans/RELAY-QUEUE.md`). Same change as relay 689 (Atlas), which covers the switch-path mechanics; this is the
information-flow read.
Branch: `claude/ot123-fxsave-leak` @ `5838d62a988f9913dc25254e0754b9e0c0b86617` (5 commits on base
`8182e773e`, 11 files, +718). All line references below are at `5838d62a9`.
RAG (`http://127.0.0.1:8404/health`) refused the connection (`curl` exit 7); direct reads of the pinned blobs.
No implementation edits.

**Verdict: FAIL.**

| Item | Verdict |
|---|---|
| 1. What ring 3 reads after the scrub | **FAIL**: the FNINIT path leaves zero (for FIP/FDP, measured; FOP unmeasured), but the FILD path's `FIP` is the address of the `FILD` instruction in the KASLR-slid kernel image, not the dummy word's address. |
| 2. The dummy word's HHDM alias | **FAIL as a whole**: the alias itself is `HHDM + phys(word)` and reveals a physical address, not the virtual slide (ADR-008 confirms), but the same FILD path leaks the virtual slide through `FIP`. The code's comment/CP-117 only considers `FDP`. |
| 3. Other leaked state (MXCSR, FSW/FTW, XSAVE header, FOP) | **PASS** for MXCSR, the tag/status words and the XSAVE header (restored per thread / not live); **FAIL/OPEN** for FOP: the code never reads byte 18, and on a real part the FILD sequence can leave the previous thread's FOP. |
| 4. Product feature set / no cost off the leak path | **PASS** feature set (in `product`); **FAIL** the “pays no cost beyond the boot check” claim — the scrub is published nonzero on every part, so every FPU restore runs `fnclex; fninit`/`fild` even on Intel or AMD-with-XSaveErPtr. |
| 5. FNINIT measured, not cited | **PASS for the FNINIT post-state** (`fninit_zeroed` reads FIP/FDP and requires zero); **not a full causal measurement** (the FIP after the load is discarded, so it does not prove FIP was nonzero before FNINIT) and **not sufficient** for FOP or the FILD path. The 80E3 line must show `leak_expected=1 fnstenv=ok fninit_zeroes=1 scrub=fninit` (and `alias=hhdm`) for the post-state. |

## 1. What a ring-3 thread can read back — FAIL on the FILD path

The scrub shim is `fpu.rs:65-87` (macro) inserted at the head of `fpu_restore_area_asm` (`fpu.rs:122-137`).
It publishes one of three codes: 0 = not decided yet, 1 = FNINIT, 2 = dummy load (`fpu.rs:38-44`,
`fpu_logic.rs:177-185`).

**FNINIT path (code 1).** `fpu.rs:82-83` executes `fninit` before the `fxrstor`/`xrstor`. FNINIT resets the x87
environment; the host measurement below saw FIP, FDP and FOP zero after it, and the affected AMD's FNINIT is
expected to do the same, but the boot measurement only reads FIP and FDP. On an affected AMD part the incoming
image's ES bit decides
whether the restore loads the three fields; with ES = 0 (the normal case) it leaves the live zeros in place, and
with ES = 1 it loads the **incoming** thread's own saved fields. A ring-3 reader therefore sees zero for FIP/FDP
(and FOP if FNINIT cleared it) via `FNSTENV`/`FXSAVE`/`XSAVE`; it cannot see the previous thread's values. The
code's only proof is the boot measurement at `fpu.rs:616-619`, and that measurement reads **FIP and FDP only**
(`fpu_logic.rs:225-231`); it never reads FOP at byte 18. So for FIP/FDP this path is proved; for FOP it is
assumed, not proved (see item 3).

**FILD path (code 2).** `fpu.rs:71` runs `fnclex`, `fpu.rs:78` `emms`, `fpu.rs:77-79` loads `rax` from
`FPU_SCRUB_ALIAS` and executes `fild dword ptr [rax]`.

- **FDP** becomes the operand's effective address, i.e. `FPU_SCRUB_ALIAS` = `hhdm_offset + phys(word)`
  (`fpu.rs:666-686`). This is the dummy word's address, as intended.
- **FIP** becomes the address of the `FILD` **instruction**, not the operand. That instruction is inside
  `fpu_restore_area_asm` in the kernel's `.text`, so its address is `virt_base + a fixed link-time offset` — the
  executable image's KASLR-slid virtual address. The code never measures or checks this: `live_pointers`
  (`fpu.rs:550-563`) returns only FIP and FDP, the scenario's `live_fdp` returns only bytes 20–23
  (`test_harness.rs:51459-51473`), and the forced-FILD check compares only FDP to the alias
  (`test_harness.rs:51551-51554`). The `Scrub::Fild` comment says “so the pointers name that word”
  (`fpu_logic.rs:157-160`); that is true for FDP, false for FIP. The `FPU_SCRUB_WORD` comment
  (`fpu.rs:46-48`) and CP-117 (`docs/concurrency-pitfalls.md:4965-4967`) make the same mistake: they protect the
  *operand* address (FDP) from naming the kernel image, while the *instruction* address (FIP) is the kernel image
  by construction.
- **FOP** becomes the FILD opcode where the part updates it. Where the part does not update FOP, the previous
  thread's FOP survives (see item 3).

A ring-3 thread reads all three with `FNSTENV` (FIP low 32 bits at byte 12, FOP at byte 18, FDP low 32 bits at
byte 20; layout `fpu_logic.rs:225-231`) or `FXSAVE`/`XSAVE` (64-bit FIP at offset 8, FOP at 6, 64-bit FDP at
16). So on an affected AMD part whose boot self-test selects `scrub=fild-hhdm`, a reader that runs immediately
after a switch can read `FIP = virt_base + offset(fild)`, recover the executable slide (the image's link-time
offsets are in the public product ELF), and also read the HHDM/physical FDP. It does not read the **previous**
thread's FIP/FDP — the FILD overwrote FIP and (where the part updates it) FDP — but it reads a kernel address,
which is the leak the HHDM design was meant to avoid.

**Measurement on a real x86-64 part (host, not the A8-6410).** A non-PIE C program on the host Intel i5-6500T
ran `fnclex; emms; fildl (%rax)` after setting FIP/FDP/FOP via `fldenv`, then `fnstenv`. The FIP read back as
`0x40125c`, which is exactly the address of the `fildl` instruction in the disassembly (`fildl (%rax)` at
`0x40125c`), not the operand (`word` at `0x404028`). FNCLEX/EMMS left the previous FOP (`0x2aa`) and, on that
part, the previous FDP (`0x22222222`) in place. This is a host measurement, not the affected AMD; it shows the
FIP result is architectural (FILD sets it) and that “FILD updates FDP/FOP” is not a portable assumption. The QEMU
`fpu_pointer_scrub_fild` scenario would catch the FDP half if QEMU behaved this way; it cannot catch the FIP
leak at all because it never reads FIP.

**Concrete failing input.** Boot the product on a part where `decide_pointer_scrub` selects `Fild` (for example,
`fninit_zeroes=0`, or `fnstenv=unusable` because the FNSTENV FDP readback failed), let a kernel thread with a
non-init FPU image run, switch to a ring-3 thread, and have that thread execute `fnstenv`/`fxsave` first thing.
Its FIP is the `FILD` instruction's kernel virtual address; with the known link-time offset it yields the
executable slide. The normal `fpu_pointer_scrub` scenario passes because it reads only FDP
(`test_harness.rs:51481-51482, 51521-51523`).

## 2. The HHDM alias — the alias is physical, but the path leaks the slide through FIP

`set_scrub_alias` (`fpu.rs:666-686`) computes
`hhdm_offset + (phys_base + (word - virt_base))`, i.e. `hhdm_offset + phys(word)`, then reads the four bytes back
through the alias and refuses to publish it if they are not `FPU_SCRUB_WORD` (`fpu.rs:678-685`). That is the
correct physical-to-direct-map conversion.

ADR-008 (`docs/ADR-008-phase-1-security-close-out.md:62-67`) is explicit: on this boot path the HHDM is fixed at
`0xffff_8000_0000_0000`, not secret; a leak of an HHDM address does **not** reveal the executable slide, but it
does reveal the fixed direct-map base. So `FDP` reveals at most a physical address. What that address lets a user
infer:

- `phys(word) = FDP - hhdm_offset`. `FPU_SCRUB_WORD` is a static whose offset inside the image is fixed and
  public in the product ELF, so `phys(word) - offset = phys_base`, the kernel image's **physical load base** (a
  physical-KASLR/layout leak if Limine randomizes it).
- The physical page/placement of the kernel image, useful for physical-memory attacks and side channels, and
  confirmation of the fixed HHDM base.
- It does **not**, by itself, reveal the virtual executable slide; the FIP from the same FILD sequence does
  (item 1). The code comment that only the word's image address would put the slide in FDP
  (`fpu.rs:46-48`; `docs/concurrency-pitfalls.md:4966-4967`) is therefore incomplete: the `FILD` instruction's
  own address is the leak.

The alias fallback is also worth naming: until the alias is published, or if the read-back fails, the shim's
`cmp qword ptr [FPU_SCRUB_ALIAS], 0; je 4f` (`fpu.rs:74-75`) runs FNINIT even when the decision was `Fild`
(`fpu.rs:55`). If the self-test chose `Fild` because FNINIT was **not** verified (`fninit_zeroes=0`), this
fallback uses the unverified FNINIT. The boot line would say `scrub=fild-hhdm` while the shim actually runs
FNINIT. Normally `set_scrub_alias` is called before the scheduler (`main.rs:935-944`), so this only bites when
the Limine executable response is absent or the read-back mismatches; the line then says `alias=none`
(`main.rs:940-943`), which the runbook should treat as an error to investigate, not as a normal outcome.

## 3. Other state the scrub does not touch — MXCSR/tag/status/header PASS, FOP FAIL/OPEN

- **MXCSR.** The scrub does not modify it. The restore loads it from the incoming thread's image: `fxrstor`
  in the FXSAVE fallback and `xrstor` in the XSAVE path (`fpu.rs:128-136`); `new_initial` sets
  `KERNEL_MXCSR` from constants, not the creator's live MXCSR (`fpu.rs:190-206`, `context.rs:202-220`). It is
  per thread and cannot cross.
- **x87 tag/status words.** FXRSTOR/XRSTOR load FSW/FTW from the incoming image; the AMD XSaveErPtr defect is
  specifically FIP/FDP/FOP (`fpu_logic.rs:117-120`), not the status/tag words. The scrub's `fninit`/`emms`
  changes live FSW/FTW, but the restore overwrites them from the incoming image. Per thread.
- **XSAVE header bits (`XSTATE_BV`, `XCOMP_BV`, reserved bytes).** These are not live CPU registers; they are
  part of each thread's `FpuState` image. The save path clears the buffer before `xsave`
  (`fpu.rs:106-118`) so reserved bytes cannot carry stale stack data, and `new_initial` builds the header from
  constants (`fpu.rs:190-206`). A ring-3 thread cannot read another thread's save area. Per thread.
- **Last-opcode FOP.** This is the third field the AMD restore skips (`fpu_logic.rs:117-120`), and the scrub is
  the only thing that can clear it. The code never reads it: `live_pointers` (`fpu.rs:550-563`) returns only
  FIP/FDP, `env_pointers` reads bytes 12 and 20 only (`fpu_logic.rs:229-231`), the KAT
  `env_pointers_reads_fip_at_12_and_fdp_at_20` (`tools/fpu-logic-tests/src/lib.rs:287-302`) reads only those
  two, the scenario's `live_fdp` returns only bytes 20–23 (`test_harness.rs:51459-51473`), and the
  forced-FILD check compares only FDP (`test_harness.rs:51551-51554`). On the host measurement above, the
  `FNCLEX; EMMS; FILD` sequence left the previous nonzero FOP (`0x2aa`) in place; FNINIT zeroed it on the same
  host, but the code never measures that either. So the “never the previous thread's FOP” half of item 1 is
  **not proved**, and on a part where FILD does not update FOP the previous FOP crosses. It is an 11-bit opcode,
  not an address, so its severity is lower than the FIP leak, but it is the same class and the task names it.

## 4. Product feature set — PASS; “no cost beyond the boot check” — FAIL

The feature is in the product image's set: `kernel/Cargo.toml:168-180` lists `fpu-pointer-scrub` in `product`;
`kernel/Cargo.toml:266-268` makes `desktop` include `product`; `PRODUCT_IMAGE_KERNEL_FEATURES`
(`tools/xtask/src/main.rs:8967-8968`) builds image A with `desktop`; and `kernel/Cargo.toml:392-397` defines
`fpu-pointer-scrub = ["xsave-fpu"]`. So `iso --with-model` / `image-kernel-build` compiles it. PASS.

The cost claim is not what the code does. `decide_pointer_scrub` always publishes a nonzero code
(`fpu.rs:641-650`); `choose_scrub` decides only between FNINIT and FILD and never consults `expected`
(`fpu_logic.rs:164-175`); the shim runs `fnclex` and then `fninit`/`fild` on **every** restore whenever
`FPU_PTR_SCRUB != 0` (`fpu.rs:69-84`). On an Intel part, or an AMD part with XSaveErPtr, `leak_expected=0` but
the boot line still publishes a nonzero scrub (`scrub=fninit`, or `scrub=fild-hhdm` where the self-test fails),
and every context switch executes `fnclex` plus `fninit`/`fild`. The fail-closed
design deliberately refuses to let the self-test turn the scrub off, so this is a per-switch cost, not “no cost
beyond the boot check”. If the intended claim is only “no extra *boot* cost on a non-leaking part”, say that;
otherwise the claim should be dropped or the decision must be allowed to publish 0 when `!expected` (which
weakens the fail-closed property). This is a claim/documentation FAIL, not the security defect.

## 5. FNINIT measured, not cited — PASS for FIP/FDP, not sufficient for FOP/FILD

The measurement is a real boot-CPU measurement, not a citation:

- `load_from(&SELFTEST_MARK_A)` then `fnstenv_ok = live_pointers().1 == low32(&SELFTEST_MARK_A)`
  (`fpu.rs:613-614`): after a load, the FNSTENV FDP names the loaded word.
- `load_from(&SELFTEST_MARK_A)`, `fninit`, then `fninit_zeroed = live_pointers() == (0, 0)`
  (`fpu.rs:616-619`): FNINIT zeroed FIP and FDP.
- `choose_scrub(fnstenv_ok, fninit_zeroed)` (`fpu_logic.rs:164-175`): FNINIT only when both are true; anything
  else takes FILD.

So for the **FNINIT post-state** — after FNINIT, FIP and FDP read zero — the measurement is sufficient on the
affected part: `fninit_zeroed` reads the actual FIP and FDP back through FNSTENV and requires both zero, and the
result gates the choice. It is not a vendor-manual citation. It is **not** a full causal measurement of “FNINIT
clears”: the load’s `live_pointers()` result is discarded except for `.1` (FDP), so the code never checks that FIP
was nonzero before FNINIT (nor that FNSTENV can read FIP); a stuck-zero FIP field would pass. It also does not
cover FOP (byte 18 is never read) or the FILD path’s effect on the silicon (the forced-FILD scenario runs under
QEMU, not on the A8-6410). The short-circuit at `fpu.rs:622` also means a `fnstenv=unusable` part reports
`leak_seen=0` without measuring the leak; that line must not be read as “no leak”.

**What the 80E3 line must show to confirm the FNINIT claim.** The first line must read, at least:

```
cpu: x87 pointers leak_expected=1 leak_seen=1 fnstenv=ok fninit_zeroes=1 scrub=fninit
```

and the second line `cpu: x87 pointer scrub alias=hhdm`. `leak_expected=1` identifies the A8-6410 (CPUID
8000_0008h EBX bit 2 clear); `fnstenv=ok` says FNSTENV could read the FDP back; `fninit_zeroes=1` says FNINIT
zeroed FIP and FDP; `scrub=fninit` says that path was selected. `leak_seen=1` is the expected cross-check that
the restore really skipped the pointers on this part; if `leak_expected=1` but `leak_seen=0`, investigate (the
self-test image's ES bit, or a part that restores despite the CPUID bit). If the line shows
`scrub=fild-hhdm`, FNINIT is **not** confirmed and the FIP leak of item 1 is live; if it shows `alias=none`,
the shim is falling back to FNINIT even though the decision said Fild, which is the fail-open noted in item 2.
The runbook's table currently accepts `scrub=fninit` **or** `scrub=fild-hhdm` as normal
(`docs/runbook-baremetal-lenovo-80e3.md:136`); with the FIP leak, `fild-hhdm` should be a warning, not a normal
outcome.

## What I ran

- `cargo test -p fpu-logic-tests --offline` at `5838d62a9`: **21 passed, 0 failed** (includes the seven new
  `pointer_leak` KATs; they test the decision table, the scrub codes, the boot-line text and the FNSTENV
  offsets, not hardware).
- Host measurement (Intel i5-6500T, outside the repo, non-PIE C): after `fnclex; emms; fildl (%rax)` the
  FNSTENV FIP was `0x40125c`, exactly the `fildl` instruction’s address (`objdump`: `40125c: db 00 fildl
  (%rax)`), while the operand was at `0x404028`; the previous FOP (`0x2aa`) and (on that host) FDP
  (`0x22222222`) survived. `fninit` zeroed FIP/FDP/FOP. This is a host measurement, not the A8-6410; the FIP
  result is architectural, the FDP/FOP result is the reason the code must measure, not assume, FILD’s effect.
- No QEMU, no bare-metal run (docs-only review; the change’s own scenarios were not re-run). RAG down
  (`curl` exit 7).

## Named fix direction (for the author; not applied)

1. Make the FILD path’s FIP non-secret: execute the dummy load from a fixed-address stub/trampoline, or use a
   zeroed `FLDENV` control load, so the instruction pointer does not name the KASLR image. Alternatively use
   FNINIT whenever it is verified and do not use FILD on a part where it is not; but the fallback must still be
   proved to clear FIP/FDP/FOP.
2. Read and report FOP (byte 18) in `live_pointers`/`env_pointers`, the boot line, and the
   `fpu_pointer_scrub_fild` scenario; add a FIP check there too, so the test fails on the leak.
3. Correct the `Scrub::Fild` comment and CP-117: FDP names the word; FIP names the FILD instruction.
4. Decide the cost claim: either drop “no cost beyond the boot check”, or let the decision publish 0 when
   `!expected` and document the trade against fail-closed.
5. If `set_scrub_alias` fails, do not silently run unverified FNINIT behind a `scrub=fild-hhdm` line; either
   fail the boot check loudly or use a verified zeroing path.

## Adjacent, not counted as new findings

- The `Scrub::Fild` doc (`fpu_logic.rs:157-160`) and CP-117 (`docs/concurrency-pitfalls.md:4965-4967`) are the
  root of the confusion: they say “the pointers name that word” and worry only about FDP’s image address. The
  FIP is the instruction pointer from `fpu.rs:79`.
- The runbook’s `scrub=fninit` **or** `scrub=fild-hhdm` acceptance (`docs/runbook-baremetal-lenovo-80e3.md:136`)
  should distinguish them until the FIP issue is fixed.
- The alias-failure fallback (`fpu.rs:74-75`, `fpu.rs:55`) is a fail-open only when the alias is missing; the
  `main.rs:940-943` line already prints `alias=none`, so the runbook can gate on it.
