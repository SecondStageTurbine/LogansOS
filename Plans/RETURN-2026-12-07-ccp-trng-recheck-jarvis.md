<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 747: CCP TRNG narrow re-check

Jarvis, 2026-12-07. Reviewed `origin/claude/ot123-ccp-trng` at
`a7b00b56d0575fcc9264a3bb99b739eccc1849fa`, range `92c145631..a7b00b56d`
(`e4abe6049`, `785d9e051`, `a7b00b56d`). Task: the relay-747 queue line;
the named dispatch was fetched and read. References below are at the reviewed
head unless explicitly identified as the comparison revision.

**Verdict: OPEN on requested checks 1 and 3 (old item 6); CLOSED on 2, 4, 5.**
The original undersized-BAR access is addressed, but the stronger configuration
preservation claim fails. Default feature-off section equality and the default
panic-location classification reproduce; the published numeric hashes do not.

## 1. Old item 1 — OPEN: sizing restoration guarantee

The call at `kernel/src/rng/ccp.rs:251` uses `pci::memory_bar_size` before
mapping or MMIO. `kernel/src/rng/ccp_logic.rs:229-234` refuses `None` and sizes
below 16. KAT `an_undersized_bar_is_refused` at
`tools/rng-logic-tests/src/lib.rs:951` covers 8, 15, 16 and larger sizes.
`kernel/src/drivers/pci.rs:603-666` saves both BAR halves when applicable,
clears I/O and memory decode, writes the sizing values, and restores BAR low,
BAR high, then COMMAND. Its ordinary early `None` returns before mutation are
at lines 604, 609 and 614; the later `None` at 663 follows restoration. There
is no ordinary Result/Option exit between disabling decode and restoration.
The bus-master bit is preserved, never enabled by this probe.

Two gaps prevent closing the requested stronger guarantee:

- **A persistent STATUS change even on success.** COMMAND is written via
  `config_write_u16` (`pci.rs:631-637`, `660`). That helper reads and writes
  the entire COMMAND/STATUS dword (`pci.rs:1322-1327`), echoing STATUS's
  write-one-to-clear bits. Concrete input: a matching D0 CCP, BAR 2 at
  `0xfeb00000`, extent `0x2000`, COMMAND `0x0006`, STATUS `0x8000`
  (Detected Parity Error). The first disable operation writes dword
  `0x80000004` at config offset 4. It clears STATUS bit 15; the later
  COMMAND restore cannot restore that recorded error. BAR and COMMAND can
  finish unchanged while configuration STATUS has changed. Thus the broad
  claim at `pci.rs:669-674`, `ccp.rs:14-16`, and THINK section 3 is false.
  Use a real halfword COMMAND write that does not touch STATUS, or otherwise
  avoid writing ones to the adjacent W1C bits.
- **No interrupted/fatal-failure restoration mechanism.** The sizing sequence
  (`pci.rs:631-660`) has no transaction guard, interrupt exclusion, recovery
  hook, or restore verification. Concrete interruption input: with COMMAND
  `0x0006` and BAR 2 `0xfeb00000`, inject a fatal exception after line 639's
  sizing write and before line 650. COMMAND remains `0x0004` and the BAR
  remains in its sizing state; the panic path halts (`kernel/src/panic.rs:82`)
  without restoring either. A returning interrupt normally resumes the
  sequence and is not itself a failure; permanent loss of execution is the
  counterexample to the absolute requirement in this queue line. This was
  established by control-flow inspection, not a hardware fault injection.
  State the supported failure boundary explicitly and provide restoration
  for recoverable failures; a software return-path proof cannot promise
  restoration after arbitrary fatal interruption.

## 2. Old item 2 — CLOSED under the explicitly stated MMIO limit

`kernel/src/rng/ccp.rs:86-89` returns `NoClock` before startup/publication
when the calibrated rate is zero. Its display is `no-clock`; the line at
`ccp.rs:91` therefore says `rng: ccp=no-clock`. Without `lapic-timer`,
`tsc_hz()` returns zero (`ccp.rs:75-80`). `retry_wait` at `ccp.rs:201-215`
uses a calibrated TSC duration; the old fixed-count PAUSE fallback is gone.
The remaining `spin_loop` is inside an elapsed-TSC loop, not a spin budget.

The clock check follows `find_and_map`: the queue-mask MMIO read can still
happen with no calibrated rate (`ccp.rs:267`), but no TRNG startup or draw is
admitted. This matches THINK section 3's stated ordering.

The synchronous load remains at `ccp.rs:45`; it has no cancellation or timeout.
`docs/THINK-2026-12-07-ccp-trng.md:165-170` explicitly states that limit:
a non-completing load stalls the CPU. At the first read the user sees the
`rng: ccp reading 00:08.0 ...` line and a frozen overlay; B9 at line 239 says
to rebuild without the feature. The later-reseed witness is explicitly future
work, not evidence of current recovery. Closure accepts this documented limit;
it does not establish an absolute wall-clock bound on a draw.

## 3. Old item 6 — OPEN for the literal published hashes; default equality verified

THINK section 7 (`docs/THINK-2026-12-07-ccp-trng.md:177-197`) identifies the
comparison main commit `6232d2fcf`, compiler, default features and two additional
feature sets, shared target directory, fixed build ID and section extraction.
The comparison's kernel/config/lockfile contents match the branch base
`e270bd8d9`; the main changes between those revisions are documentation only.

This environment **does allow a kernel build**, unlike relay 729. I built the
default feature-off pair successfully using the stated compiler:
`rustc 1.97.0-nightly (e8e4541ff 2026-04-15)`. Exact commands, run first at
`a7b00b56d` and then at `6232d2fcf` in a detached review worktree, saving each
side's extracted sections before the next build:

```sh
cd /tmp/jarvis-ccp-r747/kernel
NEO_BUILD_ID=fixed CARGO_TARGET_DIR=/tmp/jarvis-ccp-r747-target cargo build -Zjson-target-spec --bin kernel
# For each of .text, .rodata, .data, replacing SECTION and OUTPUT:
objcopy -O binary --only-section=SECTION /tmp/jarvis-ccp-r747-target/x86_64-neoplutarch/debug/kernel OUTPUT
sha256sum OUTPUT
wc -c OUTPUT
```

| Section | Bytes on both sides | SHA-256 on both sides |
|---|---:|---|
| `.text` | 3,043,780 | `86f2c91c6e35eb4bbb51385585e09af0bd055eb3e88077f31065a58a85909623` |
| `.rodata` | 191,961 | `c771781bb706f73c15c0a5f9e3f4a5efbd6b414e0308577198bb84052460dfce` |

`.data` is 158,880 bytes on both sides. Branch SHA-256:
`1930f2836fb37e3046b5fc4dd1149fe2f5ea2d044048164f4d7a92b6b4754766`;
main SHA-256:
`0effd4a4d89ce810f44a46c85e44733eda0957c879987f62dbbcc8b0c49e3701`.
I compared every dword: exactly 32 differ. Resolving each containing
panic-location structure's filename pointer through `.rela.dyn` into `.rodata`
identifies `kernel/src/drivers/pci.rs` (length 25) every time: 23 line-number
fields increase by 8; nine increase by 11. The column/filename/length fields
are unchanged. This reproduces the default `.data` classification exactly.

Concrete non-reproducing input: the default command above, at the exact
reviewed head and compiler, gives `.text` prefix `86f2c91c6e35eb4b` rather than
the published `a8e120fe258aa4d9`, and `.rodata` prefix `c771781bb706f73c`
with 191,961 bytes rather than `81ed775267f0f107` with 191,065 bytes.
The documented recipe does not pin/remap build and dependency source paths or
otherwise describe all inputs needed to recover its numeric hashes. The cause
of this mismatch was not isolated. Record the missing reproducibility inputs
or qualify the hashes as environment-specific evidence. I did not reproduce
the other two build pairs or their `.data` classification; source gating and
one equal pair are not independent reproduction of all three table rows.
Boot ordering remains unchanged (`kernel/src/main.rs:755`, `935-943`).

## 4. PMCSR and the pre-read line — CLOSED

`kernel/src/drivers/pci.rs:925-927` finds the PM capability and performs only
a configuration read; it never calls `write_power_management_csr`.
`kernel/src/rng/ccp_logic.rs:199-203` admits D0 (or no PM capability) and
refuses D1, D2 and D3hot. `ccp.rs:244` applies that decision before BAR sizing,
so a reported non-D0 device receives no configuration write and no MMIO read.
The host KAT at `tools/rng-logic-tests/src/lib.rs:650` exercises these states.

Every real-MMIO path goes through `ccp.rs:256-265`'s synchronous print before
its first load at line 267. Earlier refusals do no MMIO. Startup and later
draws use only the register obtained by that path. The simulator path
(`ccp.rs:275-285`) has no device MMIO, so it needs no first-MMIO announcement.
This ordering proves the announcement precedes the read; unrelated logging
can still follow it on other execution paths/CPUs.

## 5. Additive seed policy and earlier passes — CLOSED

`kernel/src/rng/entropy.rs:142` now unconditionally runs the original
`seed_logic::seed_decision(inputs)?` before any CCP draw (`entropy.rs:152`).
Only an `Ok` draw contributes words (`entropy.rs:153`, `164-169`).
`kernel/src/rng/ccp_logic.rs:386-387` returns `base_ok` for every CCP status;
the policy KAT at `tools/rng-logic-tests/src/lib.rs:933` exercises both base
outcomes across the status table. No seed inputs, base decision function,
jitter collector or DRBG were changed in this range.

Earlier relay-729 passes retain their substance, with item 4 strengthened to
the now-required additive policy:

- **3, persistent health/all-or-nothing mixing:** startup publishes its
  `WordHealth` (`ccp.rs:140-145`); draws reuse it (`155-179`), and partial or
  failed draws never enter the seed hash (`entropy.rs:153`, `164`).
- **4, fail closed:** a failed base returns at `entropy.rs:142` even with a
  healthy CCP. The old base-or-CCP rule has intentionally been replaced;
  neither source delivering still fails closed.
- **5, lock order:** `KERNEL_RNG` precedes CCP (`rng/mod.rs:93-97`, `105-107`;
  `ccp.rs:156`). Startup drops its CCP guard before forced reseeding
  (`ccp.rs:140-147`, `100`). No new IRQ caller or reverse lock edge appears.
- **7, simulator excluded from product:** the renamed simulator is refused
  without `neo-test` (`rng/mod.rs:33-36`); the product feature walk now also
  checks `test-*` (`tools/xtask/src/product_features_tests.rs:99-106`). I reran
  `cargo check -p neoplutarch-kernel --target x86_64-unknown-none --no-default-features --features product,neo-test-rng-ccp-register-sim`;
  it failed solely at the intended simulator compile guard.
- **8, independently computed cutoffs:** formula and binomial-tail checks
  remain at `tools/rng-logic-tests/src/lib.rs:575-614`.
- **9, existing behavior/tests:** the feature-off base decision is preserved,
  and the production policy is stricter with CCP enabled. The former
  CCP-alone-success assertion was deliberately replaced to implement that
  policy, rather than silently dropped. The guard was strengthened and the
  BAR/power/reporting cases added. No unrelated existing test was weakened.

`cargo test -p rng-logic-tests` at `a7b00b56d`: **46 passed, 0 failed**.
No hardware run or QEMU scenario was performed. RAG health at
`http://127.0.0.1:8404/health` returned connection refused. This RETURN is
docs-only; no close-gate run or disk reclaim was performed.
