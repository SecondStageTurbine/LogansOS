// SPDX-License-Identifier: MPL-2.0
//! OT-123: the AMD CCP v3 TRNG (`1022:1537`, the Lenovo 80E3's `00:08.0`) as an
//! additional seed source: its words are mixed into reseeds, and it never
//! makes a reseed proceed on its own. Design: `docs/THINK-2026-12-07-ccp-trng.md`;
//! the policy and the health tests are `ccp_logic`'s (host-tested).
//!
//! The probe runs once, after the scheduler has started the timer, so a zero
//! read's retry waits calibrated time (CP-80); with no calibrated rate the
//! source is refused. The boot seed (before PCI) is not changed. When the
//! source passes its start-up test the probe forces one reseed, and every
//! later reseed draws from it too.
//!
//! Containment (I-14): no interrupt handler, no AI-governance lock, and no
//! DMA. Bus mastering and decode are never enabled. The only configuration
//! writes are BAR 2's standard sizing write-and-restore (decode off around
//! it, the BAR and COMMAND put back). That leaves no configuration change
//! once the 16-bit configuration write is a true halfword access (the PCI
//! fix on `claude/pci-cap-extent-check`); until then, each COMMAND write
//! echoes STATUS and clears its write-one-to-clear bits (relay 747). Two
//! registers are read through a 16-byte mapping, after BAR 2 is shown to hold
//! them. Every draw is bounded (`ccp_logic::draw`); a single MMIO load that
//! never completes cannot be bounded by any kernel (THINK §6).

use core::sync::atomic::{AtomicU32, Ordering};

use spin::Mutex;

use super::ccp_logic::{self, CcpStatus, WordHealth};

/// Where words come from: the mapped register, or (test builds only) a
/// simulated one.
enum Reg {
    #[cfg_attr(feature = "neo-test-rng-ccp-register-sim", allow(dead_code))]
    Mmio(u64),
    #[cfg(feature = "neo-test-rng-ccp-register-sim")]
    Sim { state: u64, reads: u64, good: u64 },
}

impl Reg {
    fn read(&mut self, offset: u32) -> u32 {
        match self {
            // SAFETY: `base` is the start of a live mapping of `MAP_LEN`
            // bytes of BAR 2, whose size was checked to be at least that
            // (`find_and_map`), and both offsets used are aligned 32-bit
            // registers inside it. A read has no side effect beyond taking
            // one TRNG value.
            Reg::Mmio(base) => unsafe {
                core::ptr::read_volatile((*base + offset as u64) as *const u32)
            },
            #[cfg(feature = "neo-test-rng-ccp-register-sim")]
            Reg::Sim { state, reads, good } => sim_read(state, reads, good, offset),
        }
    }
}

struct Ccp {
    reg: Reg,
    health: WordHealth,
    /// The last draw's verdict; a retired source is never read again.
    status: CcpStatus,
}

/// Lock order: `KERNEL_RNG` → this. The probe takes only this one.
static CCP: Mutex<Option<Ccp>> = Mutex::new(None);

/// The probe's verdict (for the scenarios).
#[cfg(feature = "neo-test")]
static PROBED: Mutex<CcpStatus> = Mutex::new(CcpStatus::Disabled);

/// Whether the probe printed that the CCP was mixed into its first reseed
/// (for the scenarios).
#[cfg(feature = "neo-test")]
static JOINED_REPORTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Reseeds the CCP's words were mixed into.
static MIXED_RESEEDS: AtomicU32 = AtomicU32::new(0);

/// The calibrated TSC rate, or 0 (none, or no LAPIC timer in this build).
fn tsc_hz() -> u64 {
    #[cfg(feature = "lapic-timer")]
    return crate::arch::x86_64::lapic_timer::tsc_hz();
    #[cfg(not(feature = "lapic-timer"))]
    return 0;
}

/// Probe, start-up test, publish, then force one reseed and report whether
/// the CCP was really mixed into it.
pub fn probe() {
    let status = match find_and_map() {
        Ok(_) if tsc_hz() == 0 => CcpStatus::NoClock,
        Ok((reg, qmr)) => start(reg, qmr),
        Err(s) => s,
    };
    crate::serial_println!("[ kernel ] rng: ccp={}", status);
    #[cfg(feature = "neo-test")]
    {
        *PROBED.lock() = status;
    }
    if status != CcpStatus::Ok {
        return;
    }
    let before = MIXED_RESEEDS.load(Ordering::Acquire);
    super::reseed_now();
    let after = MIXED_RESEEDS.load(Ordering::Acquire);
    let live = CCP
        .lock()
        .as_ref()
        .map_or(CcpStatus::Disabled, |c| c.status);
    if after > before && live == CcpStatus::Ok {
        crate::serial_println!(
            "[ kernel ] rng: ccp mixed into the seed (reseeds mixing it: {})",
            after
        );
        #[cfg(feature = "neo-test")]
        JOINED_REPORTED.store(true, Ordering::Release);
    } else {
        crate::serial_println!(
            "[ kernel ] rng: ccp NOT mixed at its first reseed: ccp={}{}",
            live,
            if live.retired() { " (retired)" } else { "" }
        );
    }
}

/// Run the start-up test on a mapped source and publish it if it passed.
fn start(mut reg: Reg, qmr: u32) -> CcpStatus {
    let mut health = WordHealth::new();
    let status = ccp_logic::draw(
        || reg.read(ccp_logic::TRNG_OUT_REG),
        retry_wait,
        &mut health,
        ccp_logic::STARTUP_WORDS,
        |_| {},
    );
    crate::serial_println!(
        "[ kernel ] rng: ccp startup qmr={:#x} words={} rct_max={} apt_max={} -> {}",
        qmr,
        health.words,
        health.rct_max,
        health.apt_max,
        status
    );
    if status == CcpStatus::Ok {
        *CCP.lock() = Some(Ccp {
            reg,
            health,
            status,
        });
    }
    status
}

/// Draw one reseed's worth of words into `out`, under `KERNEL_RNG`. Returns
/// the verdict (`Disabled` when there is no live source). A failure is
/// logged once, when the status changes. The caller mixes the words in only
/// on `Ok` (`ccp_logic::ccp_words_mixed`), and only when its base sources
/// delivered (`ccp_logic::seed_with_ccp_ok`).
pub fn draw_for_seed(out: &mut [u32; ccp_logic::WORDS_PER_SEED]) -> CcpStatus {
    let mut guard = CCP.lock();
    let Some(ccp) = guard.as_mut() else {
        return CcpStatus::Disabled;
    };
    if ccp.status.retired() {
        return ccp.status;
    }
    let mut n = 0;
    let Ccp { reg, health, .. } = ccp;
    let status = ccp_logic::draw(
        || reg.read(ccp_logic::TRNG_OUT_REG),
        retry_wait,
        health,
        ccp_logic::WORDS_PER_SEED as u32,
        |w| {
            out[n] = w;
            n += 1;
        },
    );
    if status != ccp.status {
        crate::serial_println!("[ kernel ] rng: ccp={} (at reseed)", status);
    }
    ccp.status = status;
    status
}

/// The seed path's report that a draw's words were mixed into a reseed that
/// went ahead.
pub fn note_mixed() {
    MIXED_RESEEDS.fetch_add(1, Ordering::AcqRel);
}

/// For the scenarios: the probe's verdict, the live source's last verdict
/// (`None` when nothing was published), how many reseeds mixed it in, and
/// whether the probe reported it mixed.
#[cfg(feature = "neo-test")]
pub fn state_for_test() -> (CcpStatus, Option<CcpStatus>, u32, bool) {
    (
        *PROBED.lock(),
        CCP.lock().as_ref().map(|c| c.status),
        MIXED_RESEEDS.load(Ordering::Acquire),
        JOINED_REPORTED.load(Ordering::Acquire),
    )
}

/// The wait after a zero read: [`ccp_logic::ZERO_RETRY_US`] of TSC time at
/// the LAPIC timer's calibrated rate. The probe refuses the source when no
/// rate is known, so there is no spin backstop; if the rate were ever 0 here
/// the wait is skipped, which only ends a not-ready run sooner.
fn retry_wait() {
    if let Some(cycles) = ccp_logic::retry_wait_cycles(tsc_hz(), ccp_logic::ZERO_RETRY_US) {
        // SAFETY: RDTSC reads the time-stamp counter; no memory access.
        let start = unsafe { core::arch::x86_64::_rdtsc() };
        // SAFETY: as above.
        while unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) < cycles {
            core::hint::spin_loop();
        }
        #[cfg(feature = "neo-test-rng-ccp-register-sim")]
        RETRY_WAITS_FOR_TEST.fetch_add(1, Ordering::Relaxed);
    }
}

/// Timed retry waits that ran, for the scenario.
#[cfg(feature = "neo-test-rng-ccp-register-sim")]
pub static RETRY_WAITS_FOR_TEST: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);

/// Find the function, check it, size BAR 2 and map its registers.
#[cfg(not(feature = "neo-test-rng-ccp-register-sim"))]
fn find_and_map() -> Result<(Reg, u32), CcpStatus> {
    use crate::drivers::pci;
    let dev = pci::enumerate_all()
        .into_iter()
        .find(|d| {
            d.vendor_id == ccp_logic::VENDOR_AMD
                && d.device_id == ccp_logic::DEVICE_CCP_V3
                && d.class_code == ccp_logic::CLASS
                && d.subclass == ccp_logic::SUBCLASS
        })
        .ok_or(CcpStatus::Absent)?;
    let command = pci::command_register_at(dev.bus, dev.device, dev.function);
    ccp_logic::check_function(
        dev.vendor_id,
        dev.device_id,
        dev.class_code,
        dev.subclass,
        command,
    )?;
    ccp_logic::check_power(pci::power_management_csr(dev))?;
    let bar2 = match pci::bar(dev, ccp_logic::BAR_INDEX) {
        Some(pci::PciBar::Memory32 { base, .. } | pci::PciBar::Memory64 { base, .. }) => base,
        _ => return Err(CcpStatus::NoBar),
    };
    // The extent check (relay 729): the standard sizing write-and-restore,
    // with decode off around it (STATUS kept only with the halfword
    // configuration write; THINK §3).
    ccp_logic::check_bar_size(pci::memory_bar_size(dev, ccp_logic::BAR_INDEX))?;
    let base = pci::map_bar_region(dev, ccp_logic::BAR_INDEX, 0, ccp_logic::MAP_LEN)
        .ok_or(CcpStatus::NoBar)?;
    // Printed before the first MMIO read: a read that never completes leaves
    // this as the last line on screen (THINK §9, B9).
    crate::serial_println!(
        "[ kernel ] {}",
        ccp_logic::ReadingLine {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            bar2,
            command,
        }
    );
    let mut reg = Reg::Mmio(base.as_u64());
    let qmr = reg.read(ccp_logic::Q_MASK_REG);
    ccp_logic::check_queues(qmr)?;
    Ok((reg, qmr))
}

/// Test builds: a simulated CCP in place of the PCI function. Everything
/// after the register read runs as on silicon.
#[cfg(feature = "neo-test-rng-ccp-register-sim")]
fn find_and_map() -> Result<(Reg, u32), CcpStatus> {
    // SAFETY: RDTSC reads the time-stamp counter; no memory access.
    let seed = unsafe { core::arch::x86_64::_rdtsc() } | 1;
    Ok((
        Reg::Sim {
            state: seed,
            reads: 0,
            good: 0,
        },
        0x1f,
    ))
}

/// The simulated `TRNG_OUT`:
/// - `neo-test-rng-ccp-register-sim`: xorshift64*, "not ready" (0) on every
///   fourth read, so the timed retry wait runs;
/// - `-stuck`: one constant word, which the RCT must catch at start-up;
/// - `-late-fail`: as the good one for the start-up test's 1024 words, then
///   never ready, so the probe's forced reseed retires it.
#[cfg(feature = "neo-test-rng-ccp-register-sim")]
fn sim_read(state: &mut u64, reads: &mut u64, good: &mut u64, offset: u32) -> u32 {
    if offset != ccp_logic::TRNG_OUT_REG {
        return 0x1f;
    }
    if cfg!(feature = "neo-test-rng-ccp-register-sim-stuck") {
        return 0x5eed_5eed;
    }
    if cfg!(feature = "neo-test-rng-ccp-register-sim-late-fail")
        && *good >= ccp_logic::STARTUP_WORDS as u64
    {
        return 0;
    }
    *reads += 1;
    if (*reads).is_multiple_of(4) {
        return 0;
    }
    *good += 1;
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
}
