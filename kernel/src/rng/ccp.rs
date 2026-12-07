// SPDX-License-Identifier: MPL-2.0
//! OT-123: the AMD CCP v3 TRNG (`1022:1537`, the Lenovo 80E3's `00:08.0`) as a
//! credited seed source. Design: `docs/THINK-2026-12-07-ccp-trng.md`; the
//! policy and the health tests are `ccp_logic`'s (host-tested).
//!
//! The probe runs once, after the scheduler has started the timer (so a zero
//! read's retry waits real time, CP-80); the boot seed (before PCI) is not
//! changed. When the source passes its start-up test the probe forces one
//! reseed, and every later reseed draws from it too.
//!
//! Containment (I-14): no interrupt handler, no AI-governance lock, and no
//! DMA. The probe writes nothing to the device: it never enables decode or
//! bus mastering, and it reads two registers through a 16-byte mapping.
//! Every draw is bounded (`ccp_logic::draw`).

use spin::Mutex;

use super::ccp_logic::{self, CcpStatus, WordHealth};

/// Where words come from: the mapped register, or (test builds only) a
/// simulated one.
enum Reg {
    #[cfg_attr(feature = "test-rng-ccp-sim", allow(dead_code))]
    Mmio(u64),
    #[cfg(feature = "test-rng-ccp-sim")]
    Sim { state: u64, reads: u64 },
}

impl Reg {
    fn read(&mut self, offset: u32) -> u32 {
        match self {
            // SAFETY: `base` is the start of a live mapping of at least
            // `MAP_LEN` bytes of BAR 2 (`probe`), and both offsets used are
            // aligned 32-bit registers inside it. A read has no side effect
            // beyond taking one TRNG value.
            Reg::Mmio(base) => unsafe {
                core::ptr::read_volatile((*base + offset as u64) as *const u32)
            },
            #[cfg(feature = "test-rng-ccp-sim")]
            Reg::Sim { state, reads } => sim_read(state, reads, offset),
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

/// Reseeds that credited the CCP (for the scenarios and the boot line).
static CREDITED_RESEEDS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Probe, start-up test, publish, then force one reseed. Prints one line.
pub fn probe() {
    let status = match find_and_map() {
        Ok((reg, qmr)) => start(reg, qmr),
        Err(s) => s,
    };
    crate::serial_println!("[ kernel ] rng: ccp={}", status);
    #[cfg(feature = "neo-test")]
    {
        *PROBED.lock() = status;
    }
    if status == CcpStatus::Ok {
        super::reseed_now();
        crate::serial_println!(
            "[ kernel ] rng: ccp joined the seed (reseeds crediting it: {})",
            CREDITED_RESEEDS.load(core::sync::atomic::Ordering::Acquire)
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

/// Draw one seed's worth of words into `out`, under `KERNEL_RNG`. Returns
/// the verdict (`Disabled` when there is no live source). A failure is
/// logged once, when the status changes.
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
    if status == CcpStatus::Ok {
        CREDITED_RESEEDS.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    }
    status
}

/// For the scenarios: the probe's verdict, the live source's last verdict
/// (`None` when nothing was published), and how many reseeds credited it.
#[cfg(feature = "neo-test")]
pub fn state_for_test() -> (CcpStatus, Option<CcpStatus>, u32) {
    (
        *PROBED.lock(),
        CCP.lock().as_ref().map(|c| c.status),
        CREDITED_RESEEDS.load(core::sync::atomic::Ordering::Acquire),
    )
}

/// The wait after a zero read: [`ccp_logic::ZERO_RETRY_US`] of TSC time at
/// the LAPIC timer's calibrated rate (the probe runs after the scheduler has
/// started it), or the spin backstop when no rate is known.
fn retry_wait() {
    #[cfg(feature = "lapic-timer")]
    let hz = crate::arch::x86_64::lapic_timer::tsc_hz();
    #[cfg(not(feature = "lapic-timer"))]
    let hz = 0;
    match ccp_logic::retry_wait_cycles(hz, ccp_logic::ZERO_RETRY_US) {
        Some(cycles) => {
            // SAFETY: RDTSC reads the time-stamp counter; no memory access.
            let start = unsafe { core::arch::x86_64::_rdtsc() };
            // SAFETY: as above.
            while unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) < cycles {
                core::hint::spin_loop();
            }
        }
        None => {
            for _ in 0..ccp_logic::ZERO_RETRY_BACKSTOP_SPINS {
                core::hint::spin_loop();
            }
        }
    }
}

/// Zero reads the simulated register returned (each one waited), for the
/// scenario.
#[cfg(feature = "test-rng-ccp-sim")]
pub static RETRY_WAITS_FOR_TEST: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);

/// Find the function and map its registers. No configuration write.
#[cfg(not(feature = "test-rng-ccp-sim"))]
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
#[cfg(feature = "test-rng-ccp-sim")]
fn find_and_map() -> Result<(Reg, u32), CcpStatus> {
    // SAFETY: RDTSC reads the time-stamp counter; no memory access.
    let seed = unsafe { core::arch::x86_64::_rdtsc() } | 1;
    Ok((
        Reg::Sim {
            state: seed,
            reads: 0,
        },
        0x1f,
    ))
}

/// The simulated `TRNG_OUT`: xorshift64* (`test-rng-ccp-sim`), with every
/// fourth read "not ready" (0) so the timed retry wait runs; or one constant
/// word (`test-rng-ccp-sim-stuck`), which the RCT must catch.
#[cfg(feature = "test-rng-ccp-sim")]
fn sim_read(state: &mut u64, reads: &mut u64, offset: u32) -> u32 {
    if offset != ccp_logic::TRNG_OUT_REG {
        return 0x1f;
    }
    if cfg!(feature = "test-rng-ccp-sim-stuck") {
        return 0x5eed_5eed;
    }
    *reads += 1;
    if (*reads).is_multiple_of(4) {
        RETRY_WAITS_FOR_TEST.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        return 0;
    }
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
}
