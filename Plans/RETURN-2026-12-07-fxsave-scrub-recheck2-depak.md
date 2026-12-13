<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 711 — x87 pointer scrub round 3, narrow re-check (Depak)

Dispatch: the relay-711 line at `Plans/RELAY-QUEUE.md:549`. The relay names
`Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`; that file is the superseded 579-581 dispatch and
does not contain relay 711, so I followed the queue line, which carries the complete task.
Branch: `claude/ot123-fxsave-leak` @ `32d865e6c78223a6a00387cb68a371b405fe3595`, range
`631605982..32d865e6c` (one commit; the branch was rebased onto main `ba37258e4`, the six earlier commits `=`).
All line references below are at `32d865e6c`. RAG (`http://127.0.0.1:8404/health`) was not needed for this read;
direct reads and exact-symbol searches. No implementation edits.

**Verdict: CLOSED on E1, E2 and E3, and on the 80E3 photo fields. One documented limit is called out at the end
(the low-32-only `verified` result when `wide=unobservable`); the report line itself never claims
`wide=fxsave64` in that state.**

| Item | Verdict |
|---|---|
| E1 — report and WARNING reach the fb console in a product image; failure says so; scenarios fail without it | **PASS** |
| E2 — FOP seeded by an instruction that sets it; `fop=untested` honest; leak observation covers FIP/FOP/FDP against a second seed | **PASS** |
| E3 — 64-bit observer is ring 3's view, validates before counting, both candidates checked in 64 bits when usable, `wide=unobservable` not claimed as wide | **PASS** |
| 4 — the 80E3 line carries the fields for clean / leaking-and-scrubbed / UNVERIFIED | **PASS** (list below) |

## E1 — the report and WARNING reach the framebuffer console

**Which features bring in what.**

- The scrub is in the product set: `kernel/Cargo.toml:168` (`product`) -> `:179` `"fpu-pointer-scrub"`; the
  shipping desktop set composes it at `:266-267` (`desktop = ["product", …]`).
- The product image adds the console explicitly: `tools/xtask/src/main.rs:8967`
  (`PRODUCT_IMAGE_KERNEL_FEATURES`), `:8968` `"desktop"`, `:8978` `"fb-progress-console"`. The bare-metal build
  helper adds `fb-progress-console` too (`:9569-9573`). The scenario feature composes both
  (`kernel/Cargo.toml:820` `neo-test-fpu-pointer-scrub = ["neo-test", "fpu-pointer-scrub",
  "fb-progress-console"]`), so the two scrub scenarios exercise the same delivery path.

**Where the report is made and drawn.**

- `decide_pointer_scrub` runs once on the boot CPU from `enable_sse` (`kernel/src/arch/x86_64/mod.rs:227`, called
  at `kernel/src/main.rs:633`), before any scheduler/thread. It stores the report in `SCRUB_REPORT`
  (`kernel/src/arch/x86_64/fpu.rs:684-685`, `:802-816`) and prints it, and the separate warning, to serial
  (`:812-815`).
- `progress::start` runs later (`kernel/src/main.rs:745-746`). It draws the identity lines first
  (`kernel/src/drivers/fb/progress.rs:64` -> `fb/mod.rs:103-119`, the `cpu:` and `fb:` lines), then calls
  `replay_scrub_report` (`progress.rs:65-67`). So the report is drawn immediately after the `cpu:`/`fb:`
  identity lines.
- `replay_scrub_report` draws the report with `write_fmt_drawn`, and the `WARNING: …` line as its own
  `write_fmt_drawn` call on its own line (`fpu.rs:831-840`). It records whether every glyph was drawn in
  `REPORT_ON_CONSOLE` (`:841`); if not, it prints
  `cpu: the x87 pointer report was not drawn on the progress console` to serial (`:842-846`). `write_fmt_drawn`
  counts undrawn glyph cells and only returns true when the line was fully drawn (`progress.rs:185-204`).
- The scenarios fail if that flag is false: `kernel/src/test_harness.rs:51610-51613`
  (`boot_report_not_drawn_on_the_progress_console`). `neo-test-fpu-pointer-scrub-fldenv` includes
  `neo-test-fpu-pointer-scrub` (`kernel/Cargo.toml:824`), so both the normal and forced-FLDENV scenarios check.

**Evidence.** QEMU 10.2.3 (v10.2.3, CI's version) via the `neoplutarch-dev:latest` image, `-cpu
qemu64,+rdrand,+smep,+smap -display none`, `NEO_SMP=4 cargo neo-test fpu_pointer_scrub --no-meta`: **PASS**, with
the serial report `cpu: x87 pointers leak_expected=1 leak_seen=1 fnstenv=ok fop=untested wide=unobservable
fninit_clears=1 fldenv_clears=- scrub=fninit` and the scenario line `PASS … scrub=1 verified=1`. The same
scenario with `NEO_SMP=1` also passed. The forced `fpu_pointer_scrub_fldenv` passed with the report and the
separate `WARNING: x87 pointer scrub UNVERIFIED: …` line (`fninit_clears=1 fldenv_clears=0 scrub=fldenv
UNVERIFIED`), and the no-scrub control `fpu_pointer_scrub_off` still saw the leak (`leaked_fip=1
leaked_fdp=1 scrub=0 verified=0`). The scenario's PASS means `REPORT_ON_CONSOLE` was true, i.e. every glyph of
the report was drawn, not merely that the console existed.

The 80E3 line may scroll off before the run stops; the runbook already tells the operator to photograph the
early identity block, or say it scrolled off (`docs/runbook-baremetal-lenovo-80e3.md:114-124`). That is a photo
instruction, not a missing delivery path.

## E2 — FOP is seeded, honestly reported, and included in the leak observation

- The seed is `FNINIT; FLD [A]; FDIV [THREE]` (`kernel/src/arch/x86_64/fpu.rs:628-641`). FDIV is the last x87
  instruction, so FIP names the FDIV, FDP names `SELFTEST_THREE`, and FOP is the FDIV opcode where the part
  records it; 1.0/3.0 is inexact, so PE is set with the exceptions still masked.
- `fnstenv_ok` requires FIP non-zero and FDP naming the FDIV operand (`:739`); `fop_seeded = fnstenv_ok &&
  seeded.1 != 0` (`:740`). The line prints `fop=seeded|untested` (`kernel/src/arch/x86_64/fpu_logic.rs:269-277`).
  A part (or TCG) that does not record FOP therefore says `untested`, which is honest: the FOP clear check is
  vacuous there, not a claimed pass. The QEMU run above printed `fop=untested` and the scenario's
  `fop_power=0`.
- The leak observation now uses a second, different seed: `seed_b` is `FNINIT; FLD [B]` (`fpu.rs:646-656`); the
  image is saved after B (`:759-760`), the live unit is seeded with A (`:761`), restored with no scrub (`:762`),
  and the result is compared with A's FIP, FOP and FDP:
  `observed = after.0 == seeded.0 || after.2 == seeded.2 || (fop_seeded && after.1 == seeded.1)`
  (`:764-765`). B's instruction (FLD) and operand (B) differ from A's (FDIV, THREE), so a restore that loads B
  is clean and a restore that leaves A is the leak; all three fields are covered.
- The KATs at `tools/fpu-logic-tests/src/lib.rs:293-382` cover the exact `fop=seeded`/`fop=untested` line, the
  FOP warning line, the `fxsave64_pointers` offsets and `FSW_PE = 0x20`; `cargo test -p fpu-logic-tests
  --offline` at `32d865e6c` gave **28 passed, 0 failed**.

Limit (not a new E2 FAIL): the leak observation uses the 32-bit FNSTENV view. A high-half-only leak on a part
whose CPUID says no leak is still not observed; the target A8's CPUID says leak, so a scrub is published
regardless. This is the same CPUID-fallback limit the relay-701 RETURN recorded, not a regression.

## E3 — the 64-bit observer

- `wide_pointers` (`kernel/src/arch/x86_64/fpu.rs:598-622`) reads the state the way ring 3 can: `FNSTCW`,
  clear the low six exception-mask bits, `FLDCW` (so a pending PE raises ES), `FXSAVE64`, `FNCLEX`, restore the
  old CW. FLDCW/FNCLEX are unprivileged control instructions and FXSAVE64 is ring 3's own route to the high
  halves; the observer uses the same state.
- It counts only after validation (`:736-744`): `wide = fnstenv_ok && wide_seed.2 == addr(SELFTEST_THREE) &&
  wide_seed.0 as u32 == seeded.0 && wide_seed.0 >> 32 != 0`. That is the seed's full 64-bit FDP and a non-zero
  high half of FIP (with the low half also matching the FNSTENV read). `fxsave64_pointers` reads offsets 6/8/16
  as FOP/FIP/FDP, all 64 bits (`fpu_logic.rs:338-345`); the KAT lays the bytes by hand (`lib.rs:365-380`).
- Each candidate is checked through the real restore shim (`fpu.rs:672-680`): it seeds A, publishes the code,
  calls `fpu_restore_area_asm`, then requires the low-32 read to be zero and, when `wide`, the 64-bit
  `wide_pointers() == (0, 0, 0)`. Both FNINIT and FLDENV go through this function (`:770`, `:778-779`). The
  clean image gets PE set in FSW (`:767-769`) so the observer has a pending flag after the restore.
- `wide=unobservable` is never turned into `wide=fxsave64`: the flag starts false and only the validated probe
  sets it; when false, `scrub_clears` skips the 64-bit comparison. The QEMU 10.2.3 runs printed
  `wide=unobservable` (QEMU does not store the pointers in FXSAVE), and the code did not claim otherwise. The
  report's `wide=unobservable` is the marker the 80E3 runbook uses to say "only the low 32 bits were checked"
  (`docs/runbook-baremetal-lenovo-80e3.md:144`).

Documented limit (not counted as a FAIL): when `wide=false`, `scrub_clears` returns the low-32 result
(`fpu.rs:678-679`), and `choose_scrub` can publish FLDENV as `verified` from `fldenv_clears`
(`fpu.rs:775-797`, `fpu_logic.rs:191-209`). The report line still says `wide=unobservable`, and the runbook
says `scrub=fldenv` is "fine only with `wide=fxsave64`, otherwise report it" (`:144`); the boot does not append
`UNVERIFIED` for that combination. If "never treated as a pass" is meant to make the *decision* unverified for
FLDENV when `wide=false`, the one-line tightening is to require `wide` for `fldenv_clears` (or set
`verified=false` and emit the warning in that case). As written, the observer is never counted as wide; the
`verified` flag is scoped to the observable view, which is what the line reports.

## 4 — what the 80E3 photo must show

The line is one logical line (it may wrap; photograph the whole line, and the line below it):

```
cpu: x87 pointers leak_expected=<0|1> leak_seen=<0|1> fnstenv=<ok|unusable> fop=<seeded|untested> wide=<fxsave64|unobservable> fninit_clears=<0|1> fldenv_clears=<0|1|-> scrub=<none|fninit|fldenv>[ UNVERIFIED]
```

When the scrub is unverified, the *next* line is the separate warning:

```
WARNING: x87 pointer scrub UNVERIFIED: the self-test did not see it clear the pointers; another thread's x87 pointers may be visible
```

| Case | What the photo must show | Reading |
|---|---|---|
| **Clean, no scrub needed** (e.g. Intel, or AMD with XSaveErPtr) | `leak_expected=0 leak_seen=0 fnstenv=ok fop=<seeded\|untested> wide=<fxsave64\|unobservable> … scrub=none`; no `UNVERIFIED`, no WARNING | The CPUID prediction and the self-test agree there is no leak, so no scrub is published. On the A8 this is *not* the expected line (`leak_expected` should be 1); if seen, record it as a surprise. |
| **Leaking-and-scrubbed** (the 80E3's expected case) | `leak_expected=1 leak_seen=1 fnstenv=ok fop=<seeded\|untested> wide=<fxsave64\|unobservable>` and either `fninit_clears=1 fldenv_clears=- scrub=fninit` (the expected first choice) or `fninit_clears=0 fldenv_clears=1 scrub=fldenv` (FNINIT failed, FLDENV verified). No `UNVERIFIED`, no WARNING. | `leak_seen=1` is the expected leak and proves the test has power. `fninit_clears=1` (or `fldenv_clears=1`) says the chosen scrub left the pointers at zero in the checked view. **For a full-width verdict the photo must also show `wide=fxsave64`.** If `wide=unobservable`, only the low 32 bits were checked; that is a low-32 verdict, not a full 64-bit one, and must be reported. `fop=untested` means FOP clearing was not measured; `fop=seeded` means it was covered. |
| **UNVERIFIED** | `… fninit_clears=0` and `fldenv_clears=<0\|->`, `scrub=fninit`, the report line ends ` UNVERIFIED`, and the next line is the `WARNING: x87 pointer scrub UNVERIFIED: …` line. | No scrub was seen to clear the pointers. The code still publishes FNINIT (fail closed, per the vendor manuals), but another thread's x87 pointers may be visible; record and report. `fnstenv=unusable` means nothing could be measured, so `leak_seen=0` then means "not measured", not "no leak". |

The new fields are exactly the ones needed for the three calls: `leak_expected`/`leak_seen` (is this the
predicted leak and did the test see it), `fnstenv` (did the 32-bit read work), `fop` (was FOP exercised),
`wide` (were the 64-bit high halves checked), `fninit_clears`/`fldenv_clears` (did the candidate clear),
`scrub` (which was published), and the `UNVERIFIED`/WARNING pair (did the boot see it work).

## What I ran

- `cargo test -p fpu-logic-tests --offline` at `32d865e6c`: **28 passed, 0 failed** (including the exact boot
  line, the warning line, the `fxsave64` byte layout and `FSW_PE`).
- QEMU 10.2.3 built from the v10.2.3 tag (`qemu-system-x86_64 --version` -> `10.2.3 (v10.2.3)`, the
  `neoplutarch-dev:latest` image), Limine from `/tmp/atlas-fxsave-limine`:
  - `NEO_SMP=4 cargo neo-test fpu_pointer_scrub --no-meta` -> **PASS** (7.3 s QEMU), report line as above.
  - `NEO_SMP=1 cargo neo-test fpu_pointer_scrub --no-meta` -> **PASS** (7.0 s QEMU), same report line.
  - `NEO_SMP=4 cargo neo-test fpu_pointer_scrub_fldenv --no-meta` -> **PASS** (6.5 s QEMU), `scrub=fldenv
    UNVERIFIED` plus the WARNING line; scenario `leaked_fip=1 leaked_fdp=1 scrub=2 verified=0`.
  - `NEO_SMP=4 cargo neo-test fpu_pointer_scrub_off --no-meta` -> **PASS** (7.4 s QEMU), control leak
    (`leaked_fip=1 leaked_fdp=1 scrub=0 verified=0`).
- No bare-metal run and no full product-image boot (the product feature graph above is the delivered path; the
  scenario boots with both features and exercises the same `progress::start` -> `replay_scrub_report` code).
- No close-gate run (docs-only RETURN), no disk reclaim.
