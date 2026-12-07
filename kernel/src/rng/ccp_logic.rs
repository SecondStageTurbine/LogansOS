// SPDX-License-Identifier: MPL-2.0
//! OT-123: the AMD CCP v3 TRNG as an additional seed source (mixed in, never
//! the seed on its own), minus the hardware.
//! Pure logic (no asm, no MMIO); host-tested by `tools/rng-logic-tests`.
//!
//! Design: `docs/THINK-2026-12-07-ccp-trng.md`. The register offsets and the
//! not-ready policy are restated from Linux's raw `drivers/crypto/ccp/`
//! (`ccp-dev.h`, `ccp-dev.c`, `sp-pci.c` at v6.12, `adc218676eef`), read for the
//! principle only: GPL, no code copied.
//!
//! - **Probe** ([`check_function`], [`check_power`], [`check_bar_size`],
//!   [`check_queues`]): the function is `1022:1537`, class 10:80; memory
//!   decode must already be on, it must be in D0, BAR 2 must be at least
//!   [`MAP_LEN`] bytes (sized with the standard write-and-restore; THINK §3
//!   says what it leaves behind), and the firmware must have made at least
//!   one command queue available, which is Linux's precondition for
//!   registering this RNG.
//! - **Policy** ([`seed_with_ccp_ok`], [`ccp_words_mixed`]): the CCP's words
//!   are mixed into a reseed only on an `Ok` draw, and a reseed goes ahead
//!   only when the base sources (jitter, credited RDRAND) delivered. The CCP
//!   never turns a failed base into a seed: today's fail-closed rule, exactly.
//! - **Reads** ([`draw`]): `TRNG_OUT` returns 0 when no value is ready (or on
//!   a bad-entropy error): retried, never used, and a run of
//!   [`MAX_ZERO_RUN`] ends the draw. All-ones means the function stopped
//!   decoding, and ends it at once.
//! - **Health** ([`WordHealth`]): the SP 800-90B section 4.4 repetition count
//!   test and adaptive proportion test over the 32-bit words, at an assumed
//!   min-entropy of [`H_BITS_PER_WORD`] bits per word. One state serves the
//!   source's whole life (continuous testing).

// The simulated-register test builds don't compile the PCI probe.
#![cfg_attr(feature = "neo-test-rng-ccp-register-sim", allow(dead_code))]

use super::seed_logic::HealthFailure;

pub const VENDOR_AMD: u16 = 0x1022;
/// The PSP / crypto co-processor with the CCP v3 layout (family 16h).
pub const DEVICE_CCP_V3: u16 = 0x1537;
/// Class 10h (encryption/decryption controller), subclass 80h (other).
pub const CLASS: u8 = 0x10;
pub const SUBCLASS: u8 = 0x80;

/// The register window is BAR 2 (Linux `sp-pci.c`, `dev_vdata[0].bar`).
pub const BAR_INDEX: u8 = 2;
/// One bit per command queue the firmware made available (`Q_MASK_REG`).
pub const Q_MASK_REG: u32 = 0x000;
/// One 32-bit random value per read (`TRNG_OUT_REG`).
pub const TRNG_OUT_REG: u32 = 0x00c;
/// Bytes mapped: enough for both registers.
pub const MAP_LEN: u32 = 0x10;

/// PCI COMMAND bit 1: memory space decode.
pub const COMMAND_MEMORY: u16 = 1 << 1;

/// Zeros in a row that end a draw as not ready. Linux returns `-EIO` on the
/// read after more than `TRNG_RETRIES` (10) zeros, i.e. on the twelfth zero;
/// eleven are tolerated, and so here.
pub const MAX_ZERO_RUN: u32 = 12;

/// The wait after each zero, in microseconds of TSC time (CP-80: a latency
/// bound is time, not a spin count). Twelve zeros in a row therefore mean the
/// TRNG gave no value for more than a millisecond. Linux's hwrng core spaces
/// its retries out in time too (it sleeps between failed reads).
pub const ZERO_RETRY_US: u64 = 100;

/// TSC cycles in `us` microseconds at `tsc_hz`: multiplied first in u128,
/// rounded up and saturated, so neither a sub-MHz rate nor a non-integral
/// MHz rate truncates the wait (CP-80's two traps). `None` when the rate is
/// unknown (0): the source is then refused ([`CcpStatus::NoClock`]), since
/// a wait that isn't time isn't a bound (relay 729).
pub fn retry_wait_cycles(tsc_hz: u64, us: u64) -> Option<u64> {
    if tsc_hz == 0 {
        return None;
    }
    let cycles = (tsc_hz as u128 * us as u128).div_ceil(1_000_000);
    Some(u64::try_from(cycles).unwrap_or(u64::MAX))
}

/// The assumed min-entropy of one 32-bit word, in bits: a quarter bit per bit.
/// AMD publishes no figure for this TRNG. A design parameter, not a
/// measurement (THINK §8); it sizes the health tests and the words drawn, and
/// it credits nothing, since the CCP is never the seed on its own.
#[allow(dead_code)] // the cutoffs' basis; the host KATs restate them from it
pub const H_BITS_PER_WORD: u32 = 8;

/// RCT cutoffs, SP 800-90B 4.4.1, `C = 1 + ceil(-log2(alpha) / H)`:
/// intermittent at alpha = 2^-30 (1 + ceil(30/8) = 5), permanent at
/// alpha = 2^-60 (1 + ceil(60/8) = 9).
pub const RCT_CUTOFF: u32 = 5;
pub const RCT_CUTOFF_PERMANENT: u32 = 9;

/// APT, SP 800-90B 4.4.2, window 512 (non-binary), by NIST's formula
/// `C = 1 + CRITBINOM(512, 2^-H, 1 - alpha)`, computed exactly with rational
/// arithmetic: 16 at alpha = 2^-30, 25 at alpha = 2^-60. (The test as run
/// counts the base plus 511 words, whose exact cutoffs would be 17 and 26;
/// 16/25 trip one word earlier, the conservative side. Relay 730, note 1a.)
pub const APT_WINDOW: u32 = 512;
pub const APT_CUTOFF: u32 = 16;
pub const APT_CUTOFF_PERMANENT: u32 = 25;

/// SP 800-90B start-up test: words tested, then discarded, before any use.
pub const STARTUP_WORDS: u32 = 1024;

/// Good words mixed into each reseed: `ceil((256 + 65) / H)`, with
/// jitterentropy's 65-bit safety margin.
pub const WORDS_PER_SEED: usize = 41;

/// How the source stands, and the boot line's word for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CcpStatus {
    /// Not built, or not probed yet.
    Disabled,
    /// No `1022:1537` class 10:80 function.
    Absent,
    /// The firmware left memory decode off; we don't turn it on.
    DecodeOff { command: u16 },
    /// BAR 2 missing, or an I/O BAR.
    NoBar,
    /// BAR 2 is smaller than the registers we read ([`MAP_LEN`]).
    BarTooSmall { size: u64 },
    /// No calibrated TSC rate, so a retry wait couldn't be a time bound.
    NoClock,
    /// The PM capability says the function is not in D0 (`state` is PMCSR's
    /// PowerState field, 1..=3). We don't wake it.
    NotD0 { state: u8 },
    /// No command queue available: the firmware disabled the CCP.
    QueuesDisabled { qmr: u32 },
    /// A read returned all-ones: not decoding, or powered down.
    AllOnes,
    /// [`MAX_ZERO_RUN`] zeros in a row.
    NotReady { zeros: u32 },
    /// A health test failed (a permanent one retires the source).
    Failed(HealthFailure),
    /// Delivered; mixed in.
    Ok,
}

impl CcpStatus {
    /// Whether the source is gone for the rest of the boot. Only an
    /// intermittent health failure leaves it in service.
    pub fn retired(self) -> bool {
        !matches!(self, CcpStatus::Ok) && !matches!(self, CcpStatus::Failed(f) if !f.permanent())
    }
}

impl core::fmt::Display for CcpStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            CcpStatus::Disabled => write!(f, "disabled"),
            CcpStatus::Absent => write!(f, "absent"),
            CcpStatus::DecodeOff { command } => write!(f, "decode-off cmd={:#06x}", command),
            CcpStatus::NoBar => write!(f, "no-bar"),
            CcpStatus::BarTooSmall { size } => write!(f, "bar-too-small size={:#x}", size),
            CcpStatus::NoClock => write!(f, "no-clock"),
            CcpStatus::NotD0 { state } => write!(f, "not-d0 state={}", power_state_name(state)),
            CcpStatus::QueuesDisabled { qmr } => write!(f, "queues-disabled qmr={:#x}", qmr),
            CcpStatus::AllOnes => write!(f, "all-ones"),
            CcpStatus::NotReady { zeros } => write!(f, "not-ready zeros={}", zeros),
            CcpStatus::Failed(h) => write!(f, "FAIL {} count={}", h.test(), h.count()),
            CcpStatus::Ok => write!(f, "ok"),
        }
    }
}

/// Is this PCI function the CCP v3, and may we read it? `command` is its PCI
/// COMMAND register. `Err` is the status to report.
pub fn check_function(
    vendor: u16,
    device: u16,
    class: u8,
    subclass: u8,
    command: u16,
) -> Result<(), CcpStatus> {
    if vendor != VENDOR_AMD || device != DEVICE_CCP_V3 || class != CLASS || subclass != SUBCLASS {
        return Err(CcpStatus::Absent);
    }
    if command & COMMAND_MEMORY == 0 {
        return Err(CcpStatus::DecodeOff { command });
    }
    Ok(())
}

/// PMCSR's PowerState field (bits 1:0): D0, D1, D2, D3hot.
pub const PMCSR_POWER_STATE: u16 = 0x0003;

/// The power state's name for the boot line.
pub fn power_state_name(state: u8) -> &'static str {
    match state & 3 {
        0 => "D0",
        1 => "D1",
        2 => "D2",
        _ => "D3hot",
    }
}

/// The function's power state, from its PMCSR (a configuration read; `None`:
/// no PM capability, so it is always in D0). Anything but D0 is reported by
/// name instead of being inferred from all-ones reads.
pub fn check_power(pmcsr: Option<u16>) -> Result<(), CcpStatus> {
    match pmcsr.map(|v| (v & PMCSR_POWER_STATE) as u8) {
        None | Some(0) => Ok(()),
        Some(state) => Err(CcpStatus::NotD0 { state }),
    }
}

/// The line printed just before the first MMIO read of the function, so a
/// read that never completes leaves it as the last line on screen:
/// `rng: ccp reading 00:08.0 bar2=0xfeb00000 cmd=0x0006`.
pub struct ReadingLine {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub bar2: u64,
    pub command: u16,
}

impl core::fmt::Display for ReadingLine {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "rng: ccp reading {:02x}:{:02x}.{} bar2={:#x} cmd={:#06x}",
            self.bus, self.device, self.function, self.bar2, self.command
        )
    }
}

/// BAR 2's size, from the standard sizing write-and-restore (`None`: not a
/// memory BAR, or unimplemented). It must hold every register we read.
pub fn check_bar_size(size: Option<u64>) -> Result<(), CcpStatus> {
    match size {
        None => Err(CcpStatus::NoBar),
        Some(size) if size < MAP_LEN as u64 => Err(CcpStatus::BarTooSmall { size }),
        Some(_) => Ok(()),
    }
}

/// The queue mask, read once after mapping: at least one queue, and not the
/// all-ones a non-decoding function returns.
pub fn check_queues(qmr: u32) -> Result<(), CcpStatus> {
    match qmr {
        u32::MAX => Err(CcpStatus::AllOnes),
        0 => Err(CcpStatus::QueuesDisabled { qmr }),
        _ => Ok(()),
    }
}

/// The SP 800-90B RCT and APT over 32-bit words.
#[derive(Clone, Debug)]
pub struct WordHealth {
    last: Option<u32>,
    rct_run: u32,
    apt_base: Option<u32>,
    apt_count: u32,
    apt_observations: u32,
    /// Longest identical run and highest APT count seen (for the boot line).
    pub rct_max: u32,
    pub apt_max: u32,
    /// Words tested.
    pub words: u64,
}

impl Default for WordHealth {
    fn default() -> Self {
        Self::new()
    }
}

impl WordHealth {
    pub const fn new() -> Self {
        WordHealth {
            last: None,
            rct_run: 0,
            apt_base: None,
            apt_count: 0,
            apt_observations: 0,
            rct_max: 0,
            apt_max: 0,
            words: 0,
        }
    }

    /// Test one word. `Err` is the first failure it caused.
    pub fn insert(&mut self, word: u32) -> Result<(), HealthFailure> {
        self.words += 1;
        // RCT (4.4.1): the run of identical consecutive words.
        self.rct_run = match self.last {
            Some(last) if last == word => self.rct_run + 1,
            _ => 1,
        };
        self.last = Some(word);
        self.rct_max = self.rct_max.max(self.rct_run);
        if self.rct_run >= RCT_CUTOFF_PERMANENT {
            return Err(HealthFailure::Rct {
                permanent: true,
                count: self.rct_run,
            });
        }
        if self.rct_run >= RCT_CUTOFF {
            return Err(HealthFailure::Rct {
                permanent: false,
                count: self.rct_run,
            });
        }

        // APT (4.4.2): the window's first word is its base and counts once;
        // every later word counts toward the window, a failing one included.
        match self.apt_base {
            None => {
                self.apt_base = Some(word);
                self.apt_count = 1;
                self.apt_observations = 1;
                Ok(())
            }
            Some(base) => {
                let mut failure = None;
                if word == base {
                    self.apt_count += 1;
                    self.apt_max = self.apt_max.max(self.apt_count);
                    if self.apt_count >= APT_CUTOFF_PERMANENT {
                        failure = Some(HealthFailure::Apt {
                            permanent: true,
                            count: self.apt_count,
                        });
                    } else if self.apt_count >= APT_CUTOFF {
                        failure = Some(HealthFailure::Apt {
                            permanent: false,
                            count: self.apt_count,
                        });
                    }
                }
                self.apt_observations += 1;
                if self.apt_observations >= APT_WINDOW {
                    self.apt_base = None;
                }
                failure.map_or(Ok(()), Err)
            }
        }
    }
}

/// Draw `wanted` good words: each non-zero, non-all-ones read is tested and
/// handed to `keep`. `read` is one `TRNG_OUT` read; `wait` runs after each
/// zero ([`ZERO_RETRY_US`]). Bounded: at most `wanted` words plus
/// [`MAX_ZERO_RUN`] - 1 zeros (and waits) before each. `Ok` only when all
/// `wanted` words passed; any failure ends the draw.
pub fn draw(
    mut read: impl FnMut() -> u32,
    mut wait: impl FnMut(),
    health: &mut WordHealth,
    wanted: u32,
    mut keep: impl FnMut(u32),
) -> CcpStatus {
    let mut got = 0;
    let mut zeros = 0;
    while got < wanted {
        let word = read();
        if word == 0 {
            zeros += 1;
            if zeros >= MAX_ZERO_RUN {
                return CcpStatus::NotReady { zeros };
            }
            wait();
            continue;
        }
        zeros = 0;
        if word == u32::MAX {
            return CcpStatus::AllOnes;
        }
        if let Err(f) = health.insert(word) {
            return CcpStatus::Failed(f);
        }
        keep(word);
        got += 1;
    }
    CcpStatus::Ok
}

/// Whether a reseed may go ahead: only when the base sources (jitter,
/// credited RDRAND) delivered, whatever the CCP did. `base_ok` is
/// `seed_logic::seed_decision(..).is_ok()`. The CCP is additive: its words
/// never turn a failed base into a seed (the PM's ruling on relay 730: a CCP
/// that may seed alone is a seed-policy change only J.c. can accept).
/// The seed path applies it by running `seed_decision(..)?` first, as without
/// the CCP; this states the rule for the KATs.
#[allow(dead_code)]
pub const fn seed_with_ccp_ok(base_ok: bool, _ccp: CcpStatus) -> bool {
    base_ok
}

/// Whether this draw's words go into the seed hash: only an `Ok` draw.
pub const fn ccp_words_mixed(ccp: CcpStatus) -> bool {
    matches!(ccp, CcpStatus::Ok)
}
