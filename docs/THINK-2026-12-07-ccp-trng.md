<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK — the AMD CCP v3 TRNG as a credited seed source (OT-123 Phase 2, item 1 follow-up)

Seat K, 2026-12-07. Parent: `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §4.1 and §5 ("the CCP TRNG … joins at
the first reseed in its own follow-up PR, with the same health tests on its raw output"). J.c.'s RNG decision
(THINK §6, 2026-12-04) lists the CCP TRNG as a credited source when present and healthy; this note is the design
for that, not a new policy.

## 1. What the part is

The Lenovo 80E3 (AMD A8-6410, family 16h model 30h) has the PSP / crypto co-processor at `00:08.0`, **`1022:1537`**,
class `10:80`, on every probe in the THINK's mirror. Its TRNG is one 32-bit MMIO register:

| Item | Value | Source (raw, principle only) |
|---|---|---|
| Register window | BAR 2 (memory) | Linux `drivers/crypto/ccp/sp-pci.c:460,524` (`dev_vdata[0].bar = 2` for `0x1537`) |
| `Q_MASK_REG` | offset `0x000`: one bit per command queue the firmware made available | `ccp-dev.h:41`; read at `ccp-dev-v3.c:380` |
| `TRNG_OUT_REG` | offset `0x00c`: one 32-bit read, one value | `ccp-dev.h:42`; `ccp-dev.c:515` |
| Not ready | the read returns 0 ("no data available, or a bad-entropy error"); Linux gives up after more than 10 zeros in a row | `ccp-dev.c:516-524`, `TRNG_RETRIES = 10` (`ccp-dev.h:35`) |
| Linux's credit | `ccp_register_rng` sets no `quality`, so the hwrng core's `default_quality = 1024` applies: fully credited | `drivers/char/hw_random/core.c:46` |
| Linux's precondition | the RNG is registered only after `ccp_init` found at least one queue in `Q_MASK_REG`; zero queues is `-EIO` and no RNG | `ccp-dev-v3.c:380` (queue mask), `:434` (no queues → `-EIO`), `:489` (`ccp_register_rng`) |

Linux files are GPL: read for the principle and the register offsets only; no code is copied. Offsets come from the
raw files fetched with `curl` (tag v6.12, `adc218676eef`, 2024-11-17).

## 2. Prior-art survey

| Candidate | What it does | Fit | Licence | Snapshot (checked 2026-12-07) | Take |
|---|---|---|---|---|---|
| Linux `drivers/crypto/ccp/` (`ccp-dev.c`, `ccp-dev-v3.c`, `sp-pci.c`) + `hw_random/core.c` | CCP v3/v5 driver; TRNG as an hwrng | The only driver that binds `1022:1537` | GPL-2.0 | v6.12, `adc218676eef`, 2024-11-17; actively maintained | Principle and offsets only (never code) |
| FreeBSD `sys/crypto/ccp/ccp.c` | CCP driver with a `random_source` ("AMD CCP TRNG") | Binds CCP-5a (`0x1456`) only, not our v3 part | BSD-2-Clause | `main` `ba5f4f4a9ee3`, 2026-12-06; maintained | Design confirmation: a TRNG register as a pure random source |
| crates.io (`ccp`, `amd-ccp`, `psp`) | — | No bare-metal CCP crate found | — | searched 2026-12-07 | Nothing; writing our own (a register read) is justified |
| NIST SP 800-90B §4.4 | RCT and APT continuous health tests | Already used for the jitter source | public | — | The tests and their cutoff formulas |

## 3. Design

- **Feature `rng-ccp-trng`** (in `product`). Off: none of this is compiled, and `collect_entropy_32` is unchanged
  (the kill-switch, checked bit-for-bit on the sections).
- **Probe, once, after `mm::init`** (just before `drivers::block::init`): find `1022:1537` class `10:80`; read
  COMMAND, BAR 2 and `Q_MASK_REG`. **No configuration writes at all**: we never enable decode or bus mastering. If
  the firmware left memory decode off, the source is skipped and the line says `decode-off`.
- **Map 16 bytes** of BAR 2 (`map_bar_region`, which does not size the BAR, so no scratch writes either).
- **Start-up test** (SP 800-90B §4.4): 1024 words through the health tests, then discarded. Any failure here,
  intermittent or not, keeps the source out for the boot.
- **Reads:** a 0 is "not ready": retried, never used, and the twelfth 0 in a row ends the draw (`not-ready`), as
  Linux does (it returns `-EIO` once more than 10 retries have failed). `0xFFFF_FFFF` ends it at once (`all-ones`: the function stopped decoding or is powered down).
- **Health tests on the 32-bit words**, persistent for the life of the source (continuous testing), assumed
  min-entropy **H = 8 bits per 32-bit word** (a quarter bit per bit; jitterentropy's own assumption is a third):
  - RCT (§4.4.1), `C = 1 + ⌈−log2 α / H⌉`: intermittent at α = 2⁻³⁰ → **5**, permanent at α = 2⁻⁶⁰ → **9** identical
    words in a row.
  - APT (§4.4.2), window W = 512, `C = 1 + CRITBINOM(W, 2⁻ᴴ, 1 − α)`: intermittent **16**, permanent **25**
    (computed exactly with rational arithmetic, not looked up).
- **Credit:** `⌈(256 + 65) / 8⌉ = 41` good words per seed (jitterentropy's 65-bit safety margin). An intermittent
  failure withholds that draw's credit; a permanent one retires the source for the rest of the boot (logged once).
- **Joining:** the boot seed runs before PCI, so it is unchanged (jitter credited, RDRAND mixed). When the probe
  passes, it forces one reseed, which mixes jitter, RDRAND and 41+ CCP words; every later reseed does the same. A
  reseed succeeds when jitter **or** the CCP delivered credited bits, so a jitter health failure at a later reseed
  no longer stops the machine while the CCP is healthy (and still fails closed when neither is).
- **Mixing:** the CCP words go into the same SHA-256 seed hash, under their own domain tag.
- **Lock order:** `KERNEL_RNG` → the CCP state lock. The probe takes only the CCP lock, publishes, drops it, then
  reseeds.
- **Boot lines**, on the progress console like every `rng:` line:
  `rng: ccp startup qmr=… words=… rct_max=… apt_max=… -> <verdict>` (when the function was found and mapped),
  `rng: ccp=<ok|absent|decode-off cmd=…|no-bar|queues-disabled qmr=…|not-ready zeros=…|all-ones|FAIL <test> count=n>`,
  and on success `rng: ccp joined the seed (reseeds crediting it: 1)`. A later change of state prints
  `rng: ccp=<verdict> (at reseed)`.

## 4. Trap bank (failure modes and their discriminators)

| # | Trap | What the screen shows | Discriminator |
|---|---|---|---|
| CC1 | Firmware leaves the CCP disabled (`Q_MASK_REG` = 0; Linux registers no RNG then) | `rng: ccp=queues-disabled qmr=0x0` | `qmr=` printed; not credited |
| CC2 | TRNG not running, or a bad-entropy error (reads return 0) | `rng: ccp=not-ready zeros=11` | the zero run printed; not credited |
| CC3 | Function powered down or not decoding (reads return all-ones) | `rng: ccp=all-ones` | not credited, boot goes on |
| CC4 | Memory decode left off by firmware | `rng: ccp=decode-off cmd=0x…` | we never write COMMAND; not credited |
| CC5 | BAR 2 missing or I/O | `rng: ccp=no-bar` | not credited |
| CC6 | Stuck or biased output | `rng: ccp=FAIL rct[-permanent]` or `apt[-permanent] count=n` | the counts; permanent retires it |
| CC7 | The CCP hides behind the PSP on other AMD generations (`1022:1456` CCP-5a etc.) | `ccp=absent` | matched on `1537` only: the one ID with this register layout here |
| CC8 | A reseed's MMIO reads stall (device gone mid-boot) | the reseed takes longer, never hangs | every draw is bounded: 41 words plus at most 11 zeros before each, then `not-ready` (the twelfth zero), which retires the source |

## 5. I-14 (fault containment)

- (a) **Lock isolation:** no interrupt handler; no AI-governance lock is taken. The reads run under `KERNEL_RNG` and
  the CCP's own lock only.
- (b) **Liveness:** every draw is bounded (CC8); a dead CCP costs at most a few hundred MMIO reads once, then is retired.
- (c) **Memory isolation:** **no device-initiated DMA.** Bus mastering is never enabled, the probe writes nothing to
  the device, and the driver only reads two registers. No `dma_arena` buffer is needed.

## 6. Kill-switch and tests

- **Kill-switch:** with `rng-ccp-trng` off, `.text`/`.rodata` are byte-identical to `main` (checked like the x87 scrub).
- **Host KATs** (`tools/rng-logic-tests`): the cutoffs restated from the formulas, the word health tests
  (stuck, biased, alternating, clean), the zero-retry and all-ones policy, probe status from register values, the
  decision with and without the CCP, and the boot-line text.
- **QEMU** (10.2.3, CI's version) has no CCP, so:
  - `rng_ccp_absent`: the probe finds nothing and says `ccp=absent`; the boot is unchanged.
  - `rng_ccp_sim` and `rng_ccp_sim_stuck` (test-only feature): the 32-bit read is replaced by a simulated register
    (a good generator, and a stuck one), and everything after it runs as on silicon: start-up test, publish, forced
    reseed, credit. The stuck one must fail RCT, credit nothing and keep booting on jitter.
- **Silicon:** the 80E3 photo's `rng: ccp=` line is the evidence; the runbook gets a row.

## 7. Open for the reviewer

- The assumed min-entropy, **8 bits per 32-bit word**, is a design parameter, not a measurement: AMD does not publish
  one for this TRNG, and Linux credits it fully. It is one constant, beside `RDRAND_CREDIT_PRE_ZEN_AMD`.
