// SPDX-License-Identifier: MPL-2.0
//! OT-123: the AMD CCP v3 TRNG as a credited seed source, minus the hardware.
//! Pure logic (no asm, no MMIO); host-tested by `tools/rng-logic-tests`.
//!
//! Design: `docs/THINK-2026-12-07-ccp-trng.md`. The register offsets and the
//! not-ready policy are restated from Linux's raw `drivers/crypto/ccp/`
//! (`ccp-dev.h`, `ccp-dev.c`, `sp-pci.c` at v6.12, `adc218676eef`), read for the
//! principle only: GPL, no code copied.
//!
//! - **Probe** ([`check_function`], [`check_queues`]): the function is
//!   `1022:1537`, class 10:80; memory decode must already be on (we never
//!   write the device's configuration) and the firmware must have made at
//!   least one command queue available, which is Linux's precondition for
//!   registering this RNG.
//! - **Reads** ([`draw`]): `TRNG_OUT` returns 0 when no value is ready (or on
//!   a bad-entropy error): retried, never used, and a run of
//!   [`MAX_ZERO_RUN`] ends the draw. All-ones means the function stopped
//!   decoding, and ends it at once.
//! - **Health** ([`WordHealth`]): the SP 800-90B section 4.4 repetition count
//!   test and adaptive proportion test over the 32-bit words, at an assumed
//!   min-entropy of [`H_BITS_PER_WORD`] bits per word. One state serves the
//!   source's whole life (continuous testing).

// The simulated-register test builds don't compile the PCI probe.
#![cfg_attr(feature = "test-rng-ccp-sim", allow(dead_code))]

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

/// The backstop when the TSC rate is unknown: this many `PAUSE`s per wait.
/// Nothing depends on its length (CP-80).
pub const ZERO_RETRY_BACKSTOP_SPINS: u32 = 20_000;

/// TSC cycles in `us` microseconds at `tsc_hz`: multiplied first in u128,
/// rounded up and saturated, so neither a sub-MHz rate nor a non-integral
/// MHz rate truncates the wait (CP-80's two traps). `None` when the rate is
/// unknown (0): the caller uses the spin backstop.
pub fn retry_wait_cycles(tsc_hz: u64, us: u64) -> Option<u64> {
    if tsc_hz == 0 {
        return None;
    }
    let cycles = (tsc_hz as u128 * us as u128).div_ceil(1_000_000);
    Some(u64::try_from(cycles).unwrap_or(u64::MAX))
}

/// The assumed min-entropy of one 32-bit word, in bits: a quarter bit per bit.
/// AMD publishes no figure for this TRNG; Linux credits it fully. A design
/// parameter, not a measurement (THINK §8). The cutoffs below follow from it.
#[allow(dead_code)] // the cutoffs' basis; the host KATs restate them from it
pub const H_BITS_PER_WORD: u32 = 8;

/// RCT cutoffs, SP 800-90B 4.4.1, `C = 1 + ceil(-log2(alpha) / H)`:
/// intermittent at alpha = 2^-30 (1 + ceil(30/8) = 5), permanent at
/// alpha = 2^-60 (1 + ceil(60/8) = 9).
pub const RCT_CUTOFF: u32 = 5;
pub const RCT_CUTOFF_PERMANENT: u32 = 9;

/// APT, SP 800-90B 4.4.2, window 512 (non-binary),
/// `C = 1 + CRITBINOM(512, 2^-H, 1 - alpha)`, computed exactly with rational
/// arithmetic: 16 at alpha = 2^-30, 25 at alpha = 2^-60.
pub const APT_WINDOW: u32 = 512;
pub const APT_CUTOFF: u32 = 16;
pub const APT_CUTOFF_PERMANENT: u32 = 25;

/// SP 800-90B start-up test: words tested, then discarded, before any use.
pub const STARTUP_WORDS: u32 = 1024;

/// Good words credited per seed: `ceil((256 + 65) / H)`, with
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
    /// No command queue available: the firmware disabled the CCP.
    QueuesDisabled { qmr: u32 },
    /// A read returned all-ones: not decoding, or powered down.
    AllOnes,
    /// [`MAX_ZERO_RUN`] zeros in a row.
    NotReady { zeros: u32 },
    /// A health test failed (a permanent one retires the source).
    Failed(HealthFailure),
    /// Delivered; credited.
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

/// The reseed decision with the CCP: the base sources (jitter, credited
/// RDRAND) or the CCP must have delivered. `base_ok` is
/// `seed_logic::seed_decision(..).is_ok()`.
pub const fn seed_with_ccp_ok(base_ok: bool, ccp: CcpStatus) -> bool {
    base_ok || matches!(ccp, CcpStatus::Ok)
}
