<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 701 — x87 pointer scrub fix round, narrow re-check (Depak)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md` (the relay-701 line in
`Plans/RELAY-QUEUE.md`).
Branch: `claude/ot123-fxsave-leak` @ `48485751c` (fix range `0b29d527c..48485751c`, one commit; the branch was
rebased onto main `1c0117b18`, the five earlier commits `=`). All line references below are at `48485751c`.
RAG (`http://127.0.0.1:8404/health`) refused the connection (`curl` exit 7); direct reads of the pinned blobs.
No implementation edits.

**Verdict: OPEN.** The relay-690 FIP/FDP finding is closed: the FILD-through-alias fallback is gone, and the
restore shim now runs only `FNCLEX; FNINIT` or `FNCLEX; FLDENV` of an all-zero environment. On the target
(A8-6410, CPUID expects the leak) FNINIT is the first verified choice and zeroes FIP, FOP and FDP with no kernel
address; FLDENV is selected only if FNINIT fails to verify and FLDENV does, and the fail-closed case still runs
FNINIT. What keeps the lane open is evidence, not a re-introduced FIP/FDP leak:

- **E1 (item 6, fails the photo requirement).** The boot report is printed before the fb progress console
  starts, and `progress::write_fmt` drops it while `ACTIVE` is false. The 80E3 has no serial port, so the line
  the runbook orders photographed is not on the screen at all. `UNVERIFIED` is therefore never delivered on the
  target.
- **E2 (item 5, FOP causality).** FOP is read and compared, but the self-test never seeds it non-zero: `load_from`
  starts with `fninit`, and on the host Intel a following `fld`/`fild` left FXSAVE FOP at 0. `fninit_clears=1`
  can therefore be true on a part whose FNINIT does not touch FOP. The leak observation (`observed`) still reads
  only FDP.
- **E3 (items 1/2, FLDENV high halves).** The self-test reads the 32-bit FNSTENV image, so it sees only the low
  32 bits of FIP/FDP. A ring-3 `fxsave`/`xsave` reads the full 64. If FNINIT fails and FLDENV is selected, the
  high halves are not measured on the affected part. The Intel host measurement cleared them, so this is a
  conditional target path (only if the A8's FNINIT fails and its FLDENV verifies), not the expected one.

| Item | Verdict |
|---|---|
| 1, 2 — what ring 3 reads after either scrub | **PASS for FNINIT** (zero or its own; no FILD/kernel address); **OPEN for FLDENV high 32** (32-bit FNSTENV self-test cannot see it) |
| 3 — FOP read/checked/KAT | **PASS**: read at `fpu_logic.rs:276-279`, checked in the self-test (`fpu.rs:607-614`), reported through `fninit_clears`/`fldenv_clears` (`fpu_logic.rs:246-256`), checked in the scenario (`test_harness.rs:51506-51521, 51579, 51607-51638`); the hand-laid KAT bytes are right (`tools/fpu-logic-tests/src/lib.rs:344-362`). Caveat E2: the test's FOP starts at 0. |
| 4 — no scrub cost on a part that does not leak | **PASS**: `choose_scrub(false, ..)` is `None` (`fpu_logic.rs:188-191`), code 0 (`210-216`), and the shim's `je 6f` skips (`fpu.rs:63-64`). CPUID-trust residual below. |
| 5 — measurement sufficient | **PASS on the stated conditions** (`fnstenv_ok` = FIP non-zero and FDP naming A, `fpu.rs:657-659`; `scrub_clears` runs the real `fpu_restore_area_asm` and requires `(0,0,0)`, `fpu.rs:607-614`); **OPEN on E2/E1** (FOP not seeded; the only silicon report is not delivered). |
| 6 — fail-closed behaviour / line conspicuous | **PASS for the action** (FNINIT is the vendor-backstopped choice; never no scrub); **FAIL for the delivery** (E1: the line is not on the 80E3 screen; the runbook/CP-117 say it is). |

## 1, 2 — What ring 3 reads after the scrub

The shim is `fpu.rs:60-84`: on a non-zero code it runs `fnclex`, then `fninit` for code 1 or
`fldenv [rip + FPU_SCRUB_ENV]` for code 2, then the normal `fxrstor`/`xrstor` (`fpu.rs:110-127`). The FILD path,
`FPU_SCRUB_ALIAS`, `FPU_SCRUB_WORD` and `set_scrub_alias` are gone (`grep` over `fpu.rs`, `fpu_logic.rs` and
`main.rs`); `kernel/src/main.rs` has no diff against main `1c0117b18`. The environment is the constant
`SCRUB_ENV` (`fpu_logic.rs:285-293`): FCW 0x037F, FSW 0, FTW 0xFFFF, and FIP, FCS/FOP, FDP and FDS all 0. FLDENV
is a control instruction, so it loads those fields rather than naming its own address or operand.

**FNINIT path (the first verified choice).** `fninit` sets FIP, FDP and FOP to 0 (`fpu.rs:68`). The following
`fxrstor`/`xrstor` loads the incoming thread's image; on a leaking part with ES clear it leaves the zeros, and
on a saving part (or ES set) it loads the incoming thread's own saved fields. The reader therefore sees zero or
its own pointers, never the previous thread's. `scrub_clears` proves the post-state through the real shim for
all three (`fpu.rs:607-614`). On the A8 `expected=1` (`fpu.rs:655`), so `choose_scrub` takes FNINIT when
`fninit_clears`, FLDENV when only `fldenv_clears`, and FNINIT unverified when neither (`fpu_logic.rs:186-205`).
This closes the relay-690 FILD/FIP finding: there is no non-control x87 instruction left in the scrub, so no
FIP can name the kernel image.

**FLDENV path (the second verified choice).** `fldenv` loads the zero pointer fields and zero FOP from
`SCRUB_ENV`, then the restore either leaves them or loads the incoming thread's own. The low 32 bits of FIP/FDP
and all of FOP read 0. This path can be selected on the A8 if its FNINIT fails to verify and its FLDENV does; it
is not a non-target-only path.
The open sub-case is the full 64-bit view: the env is the 28-byte 32-bit FNSTENV layout, and the self-test reads
it with `live_pointers` (`fpu.rs:564-577`) -> `env_pointers` (`fpu_logic.rs:276-279`, bytes 12/16/20). A ring-3
`fxsave`/`xsave` reads 64-bit FIP at offset 8 and FDP at 16, so it can see high halves the self-test never
looked at. The code's own comment says FNINIT comes first because the image carries only the low halves
(`fpu_logic.rs:156-160`).

I measured the Intel host i5-6500T (not the A8): after `fninit; rex.W fxrstor` of an image with FIP/FDP/FOP set,
a 32-bit `fldenv` of an all-zero env left FXSAVE64 with FIP=0, FDP=0, FOP=0. So on this part FLDENV clears the
full 64-bit fields, not only the low halves. That is a host measurement, not the affected AMD, and the self-test
does not check it. If a part selects FLDENV (FNINIT failed) and its FLDENV leaves the high halves, a ring-3
FXSAVE sees a value that is neither zero nor its own. The runbook currently calls `scrub=fldenv` "also fine"
(`docs/runbook-baremetal-lenovo-80e3.md:140-143`); that is only true if the high halves are cleared, which the
boot self-test does not establish.

**Concrete input for the FLDENV sub-case.** A part where `fninit_clears=0` and `fldenv_clears=1` (so the
decision is `Scrub::Fldenv`), whose FLDENV zero-extends the low 32 bits but leaves the high 32 of FIP/FDP. Boot
the product, let a kernel thread leave a non-zero high half, switch to a ring-3 thread, and have it `fxsave`
first thing: the low 32 read 0 and the high 32 read the previous value. The self-test's
`live_pointers` cannot see this (`fpu.rs:564-577`). A fix is to read the full 64-bit pointers with
`fxsave`/`xsave` in `scrub_clears` (or to use FNINIT only and treat FLDENV as unverified for the 64-bit view).

## 3 — FOP is read and checked; the KAT bytes are right

- `env_pointers` reads the dword at byte 16 and takes bits 16..26 (`(dword >> 16) & 0x7ff`) as FOP
  (`fpu_logic.rs:276-279`). That is the 11-bit FOP, with bits 0..15 FCS and bits 27..31 not part of it.
- The self-test returns `(FIP, FOP, FDP)` (`fpu.rs:564-577`) and `scrub_clears` requires all three zero
  (`fpu.rs:607-614`). `fnstenv_ok` uses FIP non-zero and FDP naming mark A (`fpu.rs:657-659`).
- The boot line prints `fninit_clears=` and `fldenv_clears=` (`fpu_logic.rs:246-256`), each of which includes
  FOP; a part whose published scrub leaves FOP non-zero prints 0 there. It does not print the raw FOP value.
- The scenario reads FOP with the same mask (`test_harness.rs:51518-51521`), prints `fop=` for the main, own and
  seen values (`51589`), compares `leaked_fop` (`51579`) and includes it in the fail checks (`51607-51638`).
- The KAT's hand-laid 32-bit image is right (`tools/fpu-logic-tests/src/lib.rs:344-362`): bytes 16..20 =
  `[0x08, 0x00, 0x23, 0x01]` -> dword 0x0123_0008 -> FCS 0x0008, FOP 0x0123; the second case `[0x08, 0x00, 0xff,
  0xff]` -> 0xFFFF_0008 -> FOP 0x7ff, proving the mask. `SCRUB_ENV` is the hand-laid all-empty image
  (`fpu_logic.rs:285-293`, KAT `364-374`), and `FXSAVE_POINTERS = 6..24` covers FOP 6..8, FIP 8..16 and FDP
  16..24 (`fpu_logic.rs:295-298`, KAT `376-381`).

**Caveat E2.** The check is present but not causal for FOP. `load_from` is `fninit; fld` (`fpu.rs:581-591`);
`fninit` zeroes FOP, and on the host Intel the `fld`/`fild` did not set it (FXSAVE64 FOP stayed 0). The
`observed` leak check reads only FDP (`fpu.rs:678`). So a part whose FNINIT clears FIP/FDP but not FOP would
still report `fninit_clears=1` if its FLD does not record FOP. The scenario's `leaked_fop` requires
`main.1 != own.1` (`51579`); if both are 0 (QEMU always, and the host Intel for FLD/FILD), it has no power.
QEMU never records FOP, as the scenario/CP-117 say; the gap is that silicon only exercises FOP if its FLD
records it.

## 4 — No scrub on a part that does not leak; can CPUID trust miss a leaking part?

`choose_scrub(false, ..)` returns `Decision { scrub: None, verified: true }` (`fpu_logic.rs:188-191`);
`scrub_code(None)=0` (`210-216`); the shim's first `cmp byte ptr [FPU_PTR_SCRUB], 0; je 6f` (`fpu.rs:63-64`)
skips the `fnclex` and both scrubs. The restore then costs one load and one branch, no x87 work. That is item 4
as written. CP-117's "pay nothing" is a slight overstatement (the load/branch remains), but not a defect.

**The CPUID-trust answer.** The self-test runs even when `expected=0`, so a misreported XSaveErPtr bit is
overridden when the test can see the leak. It cannot always see it:

- `testable = fnstenv_ok && save_area_size() <= 4096` (`fpu.rs:662`). If `fnstenv_ok` is false (FIP zero, or
  FDP not naming the loaded word, `fpu.rs:657-659`; the host Intel's FLD/FILD did not set FDP, so it would be
  false there), or the area is larger than 4096, `observed` stays false (`fpu.rs:663-684`) and
  `choose_scrub(false, ..)` publishes 0.
- Even when testable, `observed` is `live_pointers().2 == low32(&SELFTEST_MARK_A)` (`fpu.rs:678`), i.e. **FDP
  only**. A part that leaks only FIP or FOP, or whose restore loads FDP but not FIP/FOP, is not observed.

So yes: trusting the CPUID bit can leave a leaking part unscrubbed when the self-test is unusable (the
`fnstenv=unusable` line) or blind to the leaking field. On the target the bit is clear (`expected=1`;
`pointer_leak_expected` KAT at `tools/fpu-logic-tests/src/lib.rs:224-232`), so this is a non-target part hole.
If the PM wants the self-test to be a complete fallback, it needs to observe FIP and FOP too, not only FDP.

## 5 — Is the measurement sufficient?

The two stated conditions are implemented exactly:

- `fnstenv_ok = fip != 0 && fdp == low32(&SELFTEST_MARK_A)` (`fpu.rs:657-659`): FNSTENV is usable only when it
  read a non-zero FIP and an FDP naming the loaded word.
- `scrub_clears` loads mark A, publishes the candidate code, calls the **real** `fpu_restore_area_asm` (the
  shim a context switch uses), restores the code to 0 and requires `live_pointers() == (0, 0, 0)`
  (`fpu.rs:607-614`). Both candidates go through it (`fpu.rs:680-682`), and the image's pointer fields are
  zeroed with `FXSAVE_POINTERS` (`fpu.rs:680`).

That is sufficient for the FNINIT post-state on the low-32 view, and it is a real measurement, not a citation:
the function runs the same shim and reads the result. The two limits are E2 (FOP starts at 0 and `observed` is
FDP-only) and E3 (the read is the 32-bit FNSTENV image, so the 64-bit high halves are not measured). For the
80E3, the line that would confirm the FNINIT result is not delivered (E1), so the silicon evidence is still
missing even though the code path is measured under QEMU/host.

**What the 80E3 line must show.** If it were on screen, the normal A8 result should be:

```
cpu: x87 pointers leak_expected=1 leak_seen=1 fnstenv=ok fninit_clears=1 fldenv_clears=… scrub=fninit
```

(`leak_seen=1` is the expected cross-check that the restore really skipped FDP; `fnstenv=ok` says the self-test
could read the pointers; `fninit_clears=1` says FNINIT left FIP/FOP/FDP at 0 through the shim.) `scrub=fldenv`
would mean FNINIT failed; the runbook currently accepts it, but E3 says the high halves are not measured.
`UNVERIFIED` means neither candidate was seen to work; the code still runs FNINIT. `fnstenv=unusable` means
nothing was measured, and `leak_seen=0` then means "not measured", not "no leak". The line does not have a raw
`fop=` field; FOP is reflected only through the two `*_clears` flags.

## 6 — The fail-closed case and the 80E3 photo

`choose_scrub(true, false, false)` returns `Some(Fninit), verified: false` (`fpu_logic.rs:200-203`), so a part
that needs a scrub and verifies neither still gets FNINIT, and the `Display` appends
` UNVERIFIED: the self-test did not see this scrub clear the pointers; another thread's x87 pointers may be
visible` (`fpu_logic.rs:258-263`). The report is printed once at `kernel/src/arch/x86_64/mod.rs:227-228`.

**Is that the safest available behaviour?** Running FNINIT is the safest *action* in this design: the code's
stated basis is that both vendors' manuals say FNINIT clears the pointers (`fpu_logic.rs:182-184`), it cannot
leave a kernel address (unlike the removed FILD), and never publishing a scrub would be worse. Refusing to
boot, or refusing ring-3 until verification, would be a stronger fail-closed posture, but it would also brick a
machine whose only defect is an unmeasured self-test. Given the fail-closed action plus a warning, FNINIT is a
defensible choice. The weakness is that the warning is not delivered.

**Is the line conspicuous enough for the 80E3 photo? No — it is not on the screen.** `enable_sse` runs at
`kernel/src/main.rs:633`; the report prints at `mod.rs:227-228`; `initialize_framebuffer` and
`drivers::fb::progress::start()` run much later, at `main.rs:745-746`. `progress::write_fmt` returns immediately
when `!ACTIVE` (`kernel/src/drivers/fb/progress.rs:204-207`), and `start()` does not replay earlier lines
(`progress.rs:42-63`). The 80E3 has no serial port, so the line exists only in the serial log. The runbook's
"Photograph this line on every run" (`docs/runbook-baremetal-lenovo-80e3.md:121-124`) cannot be followed, and
CP-117's "The boot log (mirrored to the fb console) reports it" (`docs/concurrency-pitfalls.md:4973-4975`) is
false. The runbook's own "from just after memory init" (`docs/runbook-baremetal-lenovo-80e3.md:112`) is
consistent with the failure: the x87 line is printed before `mm::init` (`kernel/src/main.rs:736`), so it
predates the mirror even by the runbook's description. The `UNVERIFIED` warning is therefore invisible on the
target, which is the opposite of conspicuous.

Even if the line were moved after `progress::start`, it is a long line (~170 bytes) and the `UNVERIFIED`
sentence is a suffix; on the 1366-wide console it will wrap, so a separate `WARNING`/`UNVERIFIED` line (or a
leading marker) would be easier to photograph. The first fix is to deliver it: call the report print after
`progress::start` (the decision can still be made early, or the report can be replayed), before `sched::init_bsp`.

**Concrete input for E1.** Boot a product image with `fpu-pointer-scrub` and `fb-progress-console` on the 80E3
(or any machine with no serial). The serial log has `[ kernel ] cpu: x87 pointers ...`; the screen's first
kernel lines start with `fb:`/`fb-progress:` and never show the x87 line. The runbook's step 2 cannot be
satisfied, so the silicon evidence the dispatch asks for is unobtainable on this target.

## What QEMU cannot show, and whether a scenario claims more

QEMU TCG's `do_fldenv` loads only FCW, FSW and the tags (Seat K); it does not load FIP/FDP/FOP, and TCG never
records FOP. Therefore QEMU cannot show:

- that FLDENV clears FIP/FDP on the affected AMD (under TCG it leaves them; `fpu_pointer_scrub_fldenv` is the
  unverified branch, `test_harness.rs:51431-51437`);
- any FOP preservation/clearing (`fop=` is always 0; `leaked_fop` has no power, `test_harness.rs:51439-51441,
  51579`);
- the A8's restore-skip itself, or that its FNINIT clears; TCG's FNINIT/restore are QEMU's, not the silicon's;
- the 80E3's CPUID prediction (`expected`) and the high 32 bits of a 32-bit FLDENV;
- the fail-closed `UNVERIFIED` path on a part where neither candidate works.

The scenario comments are honest about this: `fpu_pointer_scrub` says it is no verdict on the leak itself and
that QEMU never records FOP (`test_harness.rs:51411-51441`); `fpu_pointer_scrub_fldenv` says QEMU is the
unverified case and "on silicon it should be the verified one" (`51431-51437`) — a prediction, not a QEMU
result; `fpu_pointer_scrub_off` uses TCG's own restore skip as the control, not the AMD's. I did not find a
scenario that claims QEMU shows FLDENV pointer loading or FOP. The overclaims are in the docs: the "mirrored to
the fb console" sentence (CP-117) and the runbook's photo instruction, plus the runbook's "`scrub=fldenv` is
also fine" without the E3 high-half caveat.

## What I ran

- `cargo test -p fpu-logic-tests --offline` at `48485751c`: **25 passed, 0 failed** (the pointer-leak KATs
  include the boot-line text, the scrub codes, the FOP-offset reader, the hand-laid FLDENV image and the
  FXSAVE pointer range; they test the decision table and text, not hardware).
- Host measurement (Intel i5-6500T, outside the repo, PIE C): a 32-bit `fldenv` of an all-zero 28-byte env
  after `fninit; rex.W fxrstor` of an image with FIP/FDP/FOP set left FXSAVE64 with FIP=0, FDP=0, FOP=0; a 32-bit
  `fnstenv` then read low FIP/FDP/FOP 0. Real `fld`/`fild` on this host set FIP but left FDP and FOP at 0, so
  `fnstenv_ok` would be false on this part (not the A8).
- No QEMU and no bare-metal run (docs-only review; the fix's own scenarios were not re-run). The KATs are host
  tests only.

## Named fix directions (for the author; not applied)

1. Deliver the report on the target: move the `serial_println!` of the `ScrubReport` after
   `initialize_framebuffer`/`progress::start` (e.g. store the report and print it before `sched::init_bsp`), or
   replay it; keep the decision before any scheduler. This closes E1 and makes the `UNVERIFIED` warning real.
2. Seed FOP non-zero before `scrub_clears` (e.g. a 64-bit `fldenv`/`frstor` image with FOP set, or an x87
   exception) and check it in `observed` as well, so `fninit_clears` is a causal FOP measurement. The scenario
   should assert `main.1 != 0` before claiming FOP power. This closes E2.
3. For the FLDENV path, read the full 64-bit FIP/FDP with `fxsave`/`xsave` in the self-test and require zero, or
   make FLDENV an explicitly unverified-for-64-bit fallback and stop calling `scrub=fldenv` "also fine" in the
   runbook. This closes E3.
4. If the CPUID bit is to be a complete fallback, observe FIP and FOP in the leak test, not only FDP
   (`fpu.rs:678`); otherwise document the `fnstenv=unusable`/FDP-only blind spots in CP-117 and the runbook.

## Adjacent notes (not counted as new findings)

- The shim comment says FLDENV is "a waiting instruction" (`fpu.rs:56`); FLDENV is not waiting
  (the next x87 instruction is). FNCLEX before it is still correct, so this is a doc nit.
- The boot line has no raw `fop=` field; FOP is visible only through `fninit_clears`/`fldenv_clears`. On the
  80E3 photo, a reader cannot tell whether FOP was exercised or was zero already; a raw `fop=` value (or a
  `fop_seen=` flag) would make E2 visible.
- `fnstenv_ok` is intentionally strict (FDP must name the loaded word). On a part like the host Intel, where
  `fld`/`fild` do not update FDP, the self-test is unusable and a CPUID-expected part gets FNINIT unverified.
  That is safe (FNINIT is the manual-backed choice) but it means `fnstenv=ok` may not appear on the A8; the
  runbook already treats `fnstenv=unusable` as "not measured".
