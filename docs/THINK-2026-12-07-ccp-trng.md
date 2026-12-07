<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK — the AMD CCP v3 TRNG as an additional seed source (OT-123 Phase 2, item 1 follow-up)

Seat K, 2026-12-07. Parent: `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §4.1 and §5 ("the CCP TRNG … joins at
the first reseed in its own follow-up PR, with the same health tests on its raw output").

**Policy, after relay 730 and the PM's ruling (2026-12-07): the CCP is additive only.** Its words are mixed into a
reseed that the base sources (jitter, credited RDRAND) already allow; it never makes a failed base proceed, so
today's fail-closed rule stands exactly and nothing is relaxed. Letting the CCP seed alone would be a change to the
seed policy that only J.c. can accept; the PM puts it to him as an option, and it is not built.

## 1. What the part is

The Lenovo 80E3 (AMD A8-6410, family 16h model 30h) has the PSP / crypto co-processor at `00:08.0`, **`1022:1537`**,
class `10:80`, on every probe in the THINK's mirror. Its TRNG is one 32-bit MMIO register:

| Item | Value | Source (raw, principle only) |
|---|---|---|
| Register window | BAR 2 (memory) | Linux `drivers/crypto/ccp/sp-pci.c:460,524` (`dev_vdata[0].bar = 2` for `0x1537`) |
| `Q_MASK_REG` | offset `0x000`: one bit per command queue the firmware made available | `ccp-dev.h:41`; read at `ccp-dev-v3.c:380` |
| `TRNG_OUT_REG` | offset `0x00c`: one 32-bit read, one value | `ccp-dev.h:42`; `ccp-dev.c:515` |
| Not ready | the read returns 0 ("no data available, or a bad-entropy error"); Linux gives up after more than 10 zeros in a row | `ccp-dev.c:516-524`, `TRNG_RETRIES = 10` (`ccp-dev.h:35`) |
| Linux's credit | `ccp_register_rng` sets no `quality`, so the hwrng core's `default_quality = 1024` applies. That is Linux's default for any driver that sets none, not evidence about this part | `drivers/char/hw_random/core.c:46` |
| Linux's precondition | the RNG is registered only after `ccp_init` found at least one queue in `Q_MASK_REG`; zero queues is `-EIO` and no RNG | `ccp-dev-v3.c:380` (queue mask), `:434` (no queues → `-EIO`), `:489` (`ccp_register_rng`) |

Linux files are GPL: read for the principle and the register offsets only; no code is copied. Offsets come from the
raw files fetched with `curl` (tag v6.12, `adc218676eef`, 2024-11-17).

## 2. Prior-art survey

| Candidate | What it does | Fit | Licence | Snapshot (checked 2026-12-07) | Take |
|---|---|---|---|---|---|
| Linux `drivers/crypto/ccp/` (`ccp-dev.c`, `ccp-dev-v3.c`, `sp-pci.c`) + `hw_random/core.c` | CCP v3/v5 driver; TRNG as an hwrng | The only driver that binds `1022:1537` | GPL-2.0 | v6.12, `adc218676eef`, 2024-11-17; actively maintained | Principle and offsets only (never code) |
| FreeBSD `sys/crypto/ccp/ccp.c` | CCP driver with a `random_source` ("AMD CCP TRNG") | Binds CCP-5a and 5b (`0x1456`, `0x1468`, `0x15df`; `ccp.c:77-79`), not our v3 `0x1537` | BSD-2-Clause | `main` `ba5f4f4a9ee3`, 2026-12-06; maintained | Design confirmation: a TRNG register as a pure random source |
| crates.io (`ccp`, `amd-ccp`, `psp`) | — | No bare-metal CCP crate found | — | searched 2026-12-07 | Nothing; writing our own (a register read) is justified |
| NIST SP 800-90B §4.4 | RCT and APT continuous health tests | Already used for the jitter source | public | — | The tests and their cutoff formulas |

## 3. Design

- **Feature `rng-ccp-trng`** (in the image feature list, `PRODUCT_IMAGE_KERNEL_FEATURES`). Off: none of this is
  compiled, and the seed path is unchanged (the kill-switch; §7 has the section hashes).
- **Probe, once, right after `sched::init_bsp()`**, which starts the LAPIC timer and publishes the calibrated TSC
  rate. In order:
  1. find `1022:1537` class `10:80` (`absent` otherwise);
  2. COMMAND must already decode memory (`decode-off`; we never turn it on);
  3. PMCSR (a configuration *read*) must say D0 (`not-d0 state=…`; we never wake it);
  4. BAR 2 must be a memory BAR (`no-bar`) of at least 16 bytes (`bar-too-small size=…`). It is sized with the
     standard write-and-restore (`pci::memory_bar_size`: decode off around it, the BAR and COMMAND put back), not "no
     configuration write" (relay 729 item 1, the PM's option (a): a check beats an argument). What it leaves behind
     is in §3.3: nothing, once the halfword configuration write on `claude/pci-cap-extent-check` (`f2e5daba9`) lands, which this depends on;
  5. map 16 bytes, print `rng: ccp reading <bdf> bar2=… cmd=…`, then read `Q_MASK_REG` (`all-ones`, or
     `queues-disabled qmr=0x0`);
  6. a calibrated TSC rate must exist (`no-clock`): the not-ready retry waits time, and with no rate it couldn't, so
     the source is refused rather than given a spin count (relay 729 item 2; CP-80).
- **Start-up test** (SP 800-90B §4.4): 1024 words through the health tests, then discarded. Any failure here,
  intermittent or not, keeps the source out for the boot.
- **Reads:** a 0 is "not ready": retried, never used, and the twelfth 0 in a row ends the draw (`not-ready`), as
  Linux does (it returns `-EIO` once more than 10 retries have failed). Each retry first waits **100 µs of TSC
  time** at the calibrated rate, so `not-ready` means more than 1.1 ms without a value. The cycle count multiplies
  first in u128, rounds up and saturates (CP-80's truncation traps). `0xFFFF_FFFF` ends the draw at once
  (`all-ones`).
- **Health tests on the 32-bit words**, persistent for the life of the source (continuous testing), at an assumed
  min-entropy **H = 8 bits per 32-bit word**:
  - RCT (§4.4.1), `C = 1 + ⌈−log2 α / H⌉`: intermittent at α = 2⁻³⁰ → **5**, permanent at α = 2⁻⁶⁰ → **9**.
  - APT (§4.4.2), window W = 512. **Authority: NIST's formula** `C = 1 + CRITBINOM(W, 2⁻ᴴ, 1 − α)`, computed exactly
    with rational arithmetic: intermittent **16**, permanent **25**. The test as run counts the window's base plus
    511 words, whose exact cutoffs would be 17 and 26; 16/25 trip one word earlier, the conservative side, with
    false-positive rates 2⁻²⁸·²¹ and 2⁻⁵⁸·⁵³ (relay 730, note 1a).
- **What H means now:** it sizes the health tests and the number of words drawn per reseed,
  `⌈(256 + 65) / 8⌉ = 41`. It **credits nothing**: the reseed's go-ahead comes from the base sources alone. So an
  H that is wrong, or a part that returns a counter (which passes RCT and APT, relay 730 §2), cannot make a reseed
  proceed with too little entropy; at worst it adds nothing to a seed that was already sufficient.
- **Joining:** the boot seed runs before PCI and is unchanged. When the probe passes, it forces one reseed, which
  first passes today's `seed_decision` and then mixes in 41 CCP words; every later reseed does the same. The probe
  reports `mixed into the seed` only when that reseed's draw really was `Ok` and was mixed in, and otherwise
  `NOT mixed at its first reseed: ccp=<verdict> (retired)` (relay 730 item 4).
- **Mixing:** the CCP words go into the same SHA-256 seed hash, after the jitter digest and the RDRAND words,
  under their own domain tag, only on an `Ok` draw.
- **Lock order:** `KERNEL_RNG` → the CCP state lock. The probe takes only the CCP lock, publishes, drops it, then
  reseeds.
- **Test-only simulator:** `neo-test-rng-ccp-register-sim` (and `-stuck`, `-late-fail`) replaces the register.
  It is in the `neo-test` family, so the product-root walk covers it (the walk now also covers any `test-*`
  feature), and `rng/mod.rs` refuses it without `neo-test`, which no shipped image has: the guard fires for every
  image's feature set, not only `product` (relay 730 item 5).
- **Boot lines**, on the progress console like every `rng:` line:
  `rng: ccp reading <bdf> bar2=… cmd=…` (just before the first MMIO read),
  `rng: ccp startup qmr=… words=… rct_max=… apt_max=… -> <verdict>`,
  `rng: ccp=<ok|absent|decode-off cmd=…|not-d0 state=…|no-bar|bar-too-small size=…|no-clock|queues-disabled qmr=…|not-ready zeros=…|all-ones|FAIL <test> count=n>`,
  then `rng: ccp mixed into the seed (reseeds mixing it: 1)` or `rng: ccp NOT mixed at its first reseed: …`.
  A later change of state prints `rng: ccp=<verdict> (at reseed)`.

### 3.1 A failing or absent CCP changes nothing about today's seed path

- **Feature off:** `.text` and `.rodata` byte-identical to `main` in three builds (§7, with the hashes and commands).
- **Feature on:** the boot seed is untouched (it runs before the probe). Every reseed first runs today's
  `seed_decision(inputs)?`, on the same line as on `main`; only after it passes is the CCP drawn. With the CCP
  absent or failed, no CCP word enters the hash, so the same inputs give the same seed bytes and the same
  fail-closed verdict. With the CCP `Ok`, the seed hash gains its words; the go-ahead is unchanged.

### 3.2 Health-test outcomes, at boot and at a reseed

| When | Result | What happens |
|---|---|---|
| Start-up (1024 words, at the probe) | any failure (intermittent or permanent), `not-ready`, `all-ones` | never published; never read again this boot; `rng: ccp startup … -> <verdict>` and `rng: ccp=<verdict>` |
| A reseed (41 words) | intermittent RCT/APT | this draw is not mixed in (the reseed goes ahead on the base sources, as today); the source stays, with its health state, for the next reseed |
| A reseed | permanent RCT/APT, `not-ready`, `all-ones` | retired for the rest of the boot; one `rng: ccp=<verdict> (at reseed)` line |
| A reseed | `Ok` | 41 words mixed into the seed hash |
| Any reseed | the base sources failed | fails closed exactly as today, whatever the CCP did |

### 3.3 The MMIO access: bounds, power and clock, exclusivity

- **Bounds:** BAR 2 is sized and must be at least 16 bytes; one 16-byte mapping at offset 0; reads at `0x000`
  (once) and `0x00c` only, 32-bit aligned. No MMIO write. The only configuration writes are the sizing
  write-and-restore.
- **What the sizing leaves behind, and its dependency (relay 747 item 1a).** On every returning path the BAR and
  COMMAND are put back. STATUS is kept only with a true 16-bit configuration write: `main`'s `config_write_u16`
  reads, modifies and writes the whole COMMAND/STATUS dword, so each COMMAND write echoes STATUS and clears its
  write-one-to-clear bits (a recorded Detected Parity Error, for one). That is a shared defect on `main` (every
  COMMAND write in the tree has it), fixed on its own branch: the halfword configuration write on `claude/pci-cap-extent-check` (`f2e5daba9`), with KATs that keep STATUS `0x8000`
  across a COMMAND write. **The claim "no persistent configuration change" depends on that fix**; until it lands,
  the claim is "the BAR and COMMAND are restored; STATUS's W1C bits may be cleared, as by every COMMAND write today".
- **The boundary of restoration (relay 747 item 1b).** Restoration holds on every path that returns. If execution
  is lost for good in the middle of the sizing (a fatal exception or a machine check between the decode-off write
  and the restore), decode stays off and the BAR holds its sizing value; that is the end of the boot anyway, and
  nothing in software can promise more. No mechanism is added for it.
- **Power and clock:** we don't change the function's power state (Linux's `pcim_enable_device` brings it to D0;
  we don't). PMCSR is read before mapping: D1, D2 or D3hot is reported as `rng: ccp=not-d0 state=D3hot` and the
  source stays off. A function whose clock the PSP has gated while it claims D0 answers MMIO with all-ones or never
  produces a value: `all-ones` or `not-ready`, never mixed in.
- **Exclusivity:** nothing else in the kernel touches the PSP or `1022:1537` (`git grep` of `kernel/src` on `main`:
  no match outside this module). The PSP's own firmware keeps running; Linux reads `TRNG_OUT` while it does, so a
  host read of that register alongside the PSP is the normal case, not a new one.
- **Stated limit: the facts rest on Linux alone.** The family 16h models 30h–3Fh BKDG (52740) could not be fetched
  from the container (as for the parent THINK, §6), and AMD does not publicly document the PSP's CCP registers. The
  offsets and the not-ready semantics rest on the Linux driver alone (§1), read for principle. The 80E3's boot lines
  (§9, B1–B10) are its check. (For the PR body.)

## 4. Trap bank (failure modes and their discriminators)

| # | Trap | What the screen shows | Discriminator |
|---|---|---|---|
| CC1 | Firmware leaves the CCP disabled (`Q_MASK_REG` = 0; Linux registers no RNG then) | `rng: ccp=queues-disabled qmr=0x0` | `qmr=` printed; not mixed in |
| CC2 | TRNG not running, or a bad-entropy error (reads return 0) | `rng: ccp=not-ready zeros=12` | the zero run printed; not mixed in |
| CC3 | Function powered down or not decoding | `rng: ccp=not-d0 state=…` (PMCSR), or `rng: ccp=all-ones` | not mixed in, boot goes on |
| CC4 | Memory decode left off by firmware | `rng: ccp=decode-off cmd=0x…` | we don't turn decode on; not mixed in |
| CC5 | BAR 2 missing, I/O, or smaller than the registers | `rng: ccp=no-bar`, `rng: ccp=bar-too-small size=…` | sized, never over-read; not mixed in |
| CC5a | No calibrated TSC rate (a build without the LAPIC timer, or its calibration failed) | `rng: ccp=no-clock` | refused: a retry wait must be time |
| CC6 | Stuck or biased output | `rng: ccp=FAIL rct[-permanent]` or `apt[-permanent] count=n` | the counts; permanent retires it |
| CC7 | The CCP hides behind the PSP on other AMD generations (`1022:1456` CCP-5a etc.) | `ccp=absent` | matched on `1537` only: the one ID with this register layout here |
| CC8 | A reseed's reads keep returning "not ready" (device gone mid-boot) | the reseed takes longer, never hangs | every draw is bounded: 41 words plus at most 11 zeros (and 100 µs waits) before each, then `not-ready`, which retires the source. A *single* read that never completes is not bounded (§6) |

## 5. Concurrency pitfall bank (`docs/concurrency-pitfalls.md`)

The change adds one spin lock (the CCP state) and a bounded wait under `KERNEL_RNG`.

| Class | Introduce / guard / N/A | How |
|---|---|---|
| CP-1 lock order | guard | One order, `KERNEL_RNG` → CCP (`draw_for_seed` under the reseed). The probe takes the CCP lock alone, drops it, then calls `reseed_now` |
| CP-3 a lock held across an unbounded wait | guard | Every draw is bounded: 41 words, at most 11 waits of 100 µs before each, then `not-ready` retires the source. The jitter collection already holds `KERNEL_RNG` for comparable time |
| CP-37 one non-IRQ-safe lock from preemptible and IF=0 contexts | N/A | The CCP lock is taken only by the boot thread (probe) and under `KERNEL_RNG` (reseeds); no interrupt path reaches either |
| CP-71 a log write under another lock | unchanged class | `rng:` lines are already printed under `KERNEL_RNG` by the seed path; the CCP adds a state-change line there. No path takes a log lock and then the CCP lock |
| CP-80 a wait counted in spins | guard | The retry wait is TSC time at the calibrated rate, and with no rate the source is refused (no spin backstop at all). Host KAT: `the_retry_wait_is_time_rounded_up_never_truncated`; QEMU: the scenarios build the LAPIC timer, and `rng_ccp_sim` returns "not ready" on every fourth read, so the timed wait runs 368 times per run with a calibrated rate (it fails if `tsc_hz` is 0) |

## 6. I-14 (fault containment)

- (a) **Lock isolation:** no interrupt handler; no AI-governance lock is taken. The reads run under `KERNEL_RNG` and
  the CCP's own lock only.
- (b) **Liveness:** every draw is bounded (CC8); a dead CCP costs at most a few hundred MMIO reads once, then is retired.
  - **An interrupt storm:** we never enable or route the CCP's interrupt. No handler, no MSI/MSI-X programming,
    and no I/O APIC entry is routed for it (`ioapic.rs` routes only the i8042 pin; the other pins keep firmware's
    state, masked on every platform we boot; the 8259 is fully masked by `pic::init`). Linux masks the queue
    interrupts itself (`IRQ_MASK_REG` ← 0, `ccp-dev-v3.c:316`, called at `:442`) before it requests an IRQ; we write
    nothing, so the device's own mask is whatever firmware left. A storm would need firmware to have left both the
    device's interrupt and its I/O APIC pin enabled: a platform risk shared by every unclaimed function, not one
    this change adds.
  - **Stated limit: a single stalled read.** No kernel can put a deadline on one synchronous MMIO load, and every
    driver in the tree has the same property; we invent no mechanism for it. A read of a function that has stopped
    decoding normally completes as all-ones, which ends the draw. If the fabric never completed it, that CPU would
    stay in the instruction. What the user sees: at the probe, `rng: ccp reading 00:08.0 bar2=0x… cmd=0x…` is the
    last line on screen and the corner overlay freezes (B9); at a later reseed, the tick-gap witness line, once that
    lands. Everything around the load is bounded: retries count reads, and each wait is time.
- (c) **Memory isolation:** **no device-initiated DMA.** Bus mastering is never enabled; the only configuration
  writes are BAR 2's sizing write-and-restore, with decode off around it; the driver reads two registers. No
  `dma_arena` buffer is needed.

## 7. Kill-switch and tests

**Kill-switch evidence** (relay 729 item 6). **The claim is equality between the two sides, built in one
environment**, not particular hash values: section hashes depend on the build path and environment (the reviewer's
rebuild confirmed the equality and the `.data` classification, with different values). Feature off, branch at its
head against `origin/main` `6232d2fcf` (the branch's code base is `e270bd8d9`; main gained only docs since),
`rustc 1.97.0-nightly (e8e4541ff 2026-04-15)`. Each side built in its own worktree with one shared target directory:

```
cd kernel && NEO_BUILD_ID=fixed CARGO_TARGET_DIR=<shared> cargo build -Zjson-target-spec --bin kernel [--features <set>]
objcopy -O binary --only-section=<sec> <shared>/x86_64-neoplutarch/debug/kernel <sec>.bin && sha256sum <sec>.bin
```

The values below are one environment's (Seat K's container), recorded only to show that the two sides agreed
there; another environment gives other values and must compare its own two builds:

| Features | Section | Bytes | SHA-256 (first 16 hex), branch = main, in that environment |
|---|---|---:|---|
| default | `.text` | 3,043,780 | `a8e120fe258aa4d9` |
| default | `.rodata` | 191,065 | `81ed775267f0f107` |
| `rng-jitter-seed` | `.text` | 3,104,980 | `1c02c851fd351f91` |
| `rng-jitter-seed` | `.rodata` | 194,457 | `94e7c9916d358f40` |
| `rng-jitter-seed,lapic-timer` | `.text` | 3,143,956 | `c4461fa013b4a196` |
| `rng-jitter-seed,lapic-timer` | `.rodata` | 198,369 | `540b22c17f616ce6` |

`.data` is the same size and differs only in panic-location line numbers. In the default build, 32 dwords, all
in `kernel/src/drivers/pci.rs` (path length 25): +8 (the `memory_bar_size` wrapper's lines) and +11 (the
power-management gate lines). The RNG builds add the `rng/mod.rs` lines above `fill_random`'s assert.

- **Host KATs** (`tools/rng-logic-tests`, 46): the cutoffs recomputed from the formulas; the word health tests
  (stuck, biased, alternating, clean); the zero-retry, timed-wait and all-ones policy; probe status from register
  values (decode, power, BAR size, queues); **the CCP never makes a failed base proceed, for every status**; only
  an `Ok` draw is mixed; and the boot-line text.
- **QEMU** (10.2.3, CI's version) has no CCP. All four scenarios build the LAPIC timer:
  - `rng_ccp_absent`: the probe finds nothing and says `ccp=absent`; reseeds are unchanged.
  - `rng_ccp_sim`: a good simulated register ("not ready" on every fourth read). The timed wait runs (368) at a
    calibrated rate; the start-up test passes; the probe's forced reseed mixes it in and says so; a second reseed
    mixes it in again.
  - `rng_ccp_sim_stuck`: one constant word; the RCT fails the start-up test at 5, nothing is published or mixed.
  - `rng_ccp_sim_late_fail`: passes the start-up test, then never ready. The probe's forced reseed goes ahead on
    jitter alone, the source is retired (`not-ready zeros=12`), nothing is mixed, and the probe must print `NOT mixed`
    (relay 730 item 4).
- **What QEMU cannot show:** the register layout, the queue-mask semantics, the TRNG's real timing, and H. The
  80E3's lines show behaviour, not entropy; with the CCP additive, H is no longer load-bearing for the seed.

## 8. Open for J.c. (not built)

- **The CCP alone seeding a reseed.** Rejected for now (relay 730 F1, the PM's ruling): it would let an unmeasured
  source carry the seed when jitter fails, which is a change to the seed policy. If J.c. wants that availability,
  it needs a measured or conservative lower-bound H for this part (a raw-word capture from the 80E3 and an SP
  800-90B assessment), not the 8-bit design parameter.
- **H = 8 bits per 32-bit word** stays a design parameter: AMD publishes no figure. It sizes the health tests and
  the words drawn; it credits nothing.

## 9. The 80E3 blind-run table (what the photo of the screen says)

Every row's discriminator is a line on the progress console. The `rng: ccp` lines come after the scheduler's
lines (`sched:` / smoke test) and before USB.

| # | What happened | On screen | Next step |
|---|---|---|---|
| B1 | The CCP works | `rng: ccp reading 00:08.0 …`, `rng: ccp startup qmr=0x… words=1024 rct_max=… apt_max=… -> ok`, `rng: ccp=ok`, `rng: ccp mixed into the seed (reseeds mixing it: 1)` | record `qmr`, `rct_max`, `apt_max`; nothing to fix |
| B2 | Firmware disabled the CCP | `rng: ccp=queues-disabled qmr=0x0` (no startup line) | none; jitter seeds as today. A firmware setting, if any, would be in the PSP/security menu |
| B3 | Decode off | `rng: ccp=decode-off cmd=0x…` | none; we don't enable it |
| B4 | Powered down / gated | `rng: ccp=not-d0 state=D3hot` (PMCSR, before any MMIO); or, gated while claiming D0, `rng: ccp=all-ones` after the `reading` line, or a startup line ending `-> not-ready zeros=12` | none; never mixed in |
| B5 | TRNG never ready | `rng: ccp startup … -> not-ready zeros=12` | none; the source stays off. More than 1.1 ms (eleven 100 µs waits) without a value |
| B6 | Bad output | `rng: ccp startup … rct_max=… apt_max=… -> FAIL rct|apt count=n` | the counts are the evidence; never mixed in |
| B7 | Fails at the probe's own reseed, or later | `rng: ccp=<verdict> (at reseed)`, and at the probe `rng: ccp NOT mixed at its first reseed: ccp=<verdict> (retired)` | retired; jitter carries on as today |
| B8 | Absent | `rng: ccp=absent` | not this machine, or the function is hidden by firmware |
| B9 | Hang in the first MMIO read | the last line is `rng: ccp reading 00:08.0 bar2=0x… cmd=0x…` | the corner overlay frozen confirms a hang; rebuild without `rng-ccp-trng` |
| B10 | Jitter fails at a later reseed while the CCP is healthy | the jitter `rng: cpu=… jitter=FAIL …` line, then `rng: FAIL-CLOSED at reseed: …` and the panic screen | as today: the CCP never carries a reseed alone (§8) |
| B11 | No clock | `rng: ccp=no-clock` | the LAPIC timer's calibration failed (its own `timer:` lines say why); the CCP stays off |
| B12 | BAR 2 too small | `rng: ccp=bar-too-small size=0x…` | none; never over-read |
