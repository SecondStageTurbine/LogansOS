// SPDX-License-Identifier: MPL-2.0
//! Intel HD Audio controller driver (OT-126). Rung 1A: containment and the
//! command transport. It binds one supported controller, proves its DMA is
//! contained, resets it, starts the command rings, and reads each codec's
//! identity through them. Rung 1B: the codec's playback route (configured
//! muted at bring-up), one output stream over a fixed four-period ring, and
//! the calls the audio syscalls make ([`open`], [`write`], [`control`],
//! [`query`]). Capture is never started.
//!
//! **Kill-switch.** Compiled only under `audio-hda`; off, nothing here exists.
//!
//! **DMA containment (I-14(c)), fail-closed.** Bind clears Bus Master Enable
//! whatever firmware left. The CORB, the RIRB and the buffer descriptor list
//! are allocated in the fenced DMA arena, and the functions that write a
//! base address to the controller take a [`FencedDmaAddr`] and nothing else.
//! Bus Master Enable is set in one place, [`grant_bus_master`], which takes
//! the [`Admitted`] proof. How that proof is earned is decided from the
//! machine's firmware tables, never from a build flag:
//! - **an IOMMU we drive** (a DMAR, `vtd` built): this requester's VT-d
//!   context entry must be proven to name the arena-only fence domain
//!   (`dma=iommu`, (c1) and (c2));
//! - **no IOMMU on the machine** (no DMAR, no IVRS), **or one this kernel
//!   does not drive** (an IVRS; a DMAR without `vtd`): the fenced arena
//!   alone (`dma=arena-only`, (c1)), and the boot log says so once (PL
//!   decisions, 2026-12-04 and 2026-12-05);
//! - **anything else** (a failed or ambiguous remapping check, unreadable
//!   firmware tables): the driver reports the
//!   controller, says why DMA is refused, and stops with bus mastering off
//!   and the rings never started.
//!
//! **Quiescence before release.** A ring's memory is released only after its
//! engine read back stopped. If a stop times out, the controller is
//! quarantined: interrupts masked, bus mastering cleared, and the spans kept
//! for good ([`quarantined_pages`]). Recovery reuses the spans it has; it
//! never allocates more.
//!
//! **Interrupts (I-14(a), (b)).** [`handle_interrupt`] takes no lock at all:
//! it reads the summary, masks the controller's interrupt enables, writes
//! back the leaf status it saw (at most 30 streams and the RIRB) and bumps
//! atomics. Because it masks on entry, the device cannot interrupt again
//! until the service thread re-enables it, once per service interval. The
//! service quarantines the controller after three intervals with interrupts
//! and no progress. INTx is disabled in PCI COMMAND; without MSI the driver
//! polls and says `irq=polled`.
//!
//! **Locks.** One controller lock at
//! [`lock_order::AUDIO_DRIVER`](crate::sync::lock_order::AUDIO_DRIVER), above
//! the whole AI-governance band, so taking a governance lock under it is a
//! lockdep panic. It is held across this controller's MMIO and bounded waits
//! only, never by the interrupt handler.

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering, fence};

use x86_64::VirtAddr;
use x86_64::instructions::port::Port;

use super::abi_logic as abi;
use super::admit_logic::Refusal;
use super::codec_logic as codec;
use super::hda_logic::{self as logic, Hw, Stage, bit, reg};
use super::stream::AudioStream;
use crate::drivers::block::DmaBuffer;
use crate::drivers::dma_arena::{self, FencedDmaAddr};
use crate::drivers::pci::{self, Device, PciBar};
use crate::serial_println;
use crate::sync::SwitchMutex;
use crate::sync::irqsafe_mutex::IrqSafeMutex;

/// The MSI vector (the device vectors 0xf0..0xf6 are taken).
pub const HDA_MSI_VECTOR: u8 = 0xf7;

const PCI_COMMAND: u8 = 0x04;

/// Pages asked of the arena if no earlier driver reserved it.
const ARENA_PAGES: u64 = 64;
/// One page each for the CORB (1 KiB used), the RIRB (2 KiB) and the buffer
/// descriptor list (4 KiB at 256 entries), and two for the playback ring
/// (four 1,920-byte periods, 7,680 bytes). The design's budget is 16 pages a
/// controller.
const RING_PAGE: usize = 4096;
const PCM_BYTES: usize = 7680;
const PERIOD_BYTES: u32 = 1920;
const PERIODS: usize = 4;
#[cfg(not(feature = "audio-capture"))]
pub const DMA_PAGES: u64 = 5;
/// Rung 3: plus the capture ring (two pages) and its descriptor list.
#[cfg(feature = "audio-capture")]
pub const DMA_PAGES: u64 = 8;

/// The playback stream's tag on the link (1..=15; not a descriptor index).
const STREAM_TAG: u8 = 1;
/// The stream format word: 48 kHz, 16-bit, stereo (design §1.2).
const STREAM_FORMAT: u16 = 0x0011;
/// Attenuation at START, 0.25 dB units below each amp's 0 dB step (rung
/// 2A). The emulator's WAV oracle is set at unity (design §4.1), so the
/// test kernels play at 0 dB; nothing but a neo-test build gets 0.
#[cfg(feature = "neo-test")]
const START_ATTENUATION: u32 = 0;
#[cfg(not(feature = "neo-test"))]
const START_ATTENUATION: u32 = codec::START_ATTENUATION_QDB;
/// Ticks between headphone-jack reads (10 ms each).
const JACK_TICKS: u64 = 10;
/// Widgets printed in the bring-up inventory.
const INVENTORY_MAX: usize = 32;
/// Service passes this many ticks apart (30 ms or more) may have let the
/// controller lap the ring, so a stream that saw one stops as an underrun
/// rather than guess which period is safe to refill (design §1.3). With a
/// 10 ms tick, a gap between 20 and 30 ms is not caught by this check.
const LAP_TICKS: u64 = 4;

/// Controllers this rung binds: `(vendor, device)`. Others are reported and
/// left alone; a class match alone is not enough (an HDMI audio function has
/// the same class).
const SUPPORTED: &[(u16, u16)] = &[
    (0x8086, 0x2668), // ICH6 (QEMU `intel-hda`)
    (0x8086, 0x293e), // ICH9 (QEMU `ich9-intel-hda`)
    (0x1022, 0x780d), // AMD "Hudson" FCH (the Lenovo 80E3; rung 2A): needs snoop on
];

/// Timer ticks between service passes. The tick is 10 ms.
const SERVICE_TICKS: u64 = 1;

// --- state the interrupt handler reads (no lock) -----------------------------------------

/// BAR0's kernel address, 0 until the controller may interrupt.
static MMIO: AtomicU64 = AtomicU64::new(0);
/// Stream descriptors the controller has.
static STREAMS: AtomicU8 = AtomicU8::new(0);
/// Interrupt entries, and how many of them masked the controller. With the
/// fix, `MASKS` is published (Release) only once the mask write has
/// completed, and `UNMASKED` counts entries that returned without touching
/// the controller (`MMIO == 0`), so every entry is eventually one or the
/// other. `REARM_WANT` is the entry count a Rearm decision consumed, and
/// `REARM_ARMED` says its enable is still deferred (a flag, not a reserved
/// count, so every count value is usable). The driver has one controller
/// (`CTRL` holds at most one), so one pair suffices; both are written only
/// by the service under `CTRL`, and the flag is cleared at bring-up.
#[cfg(not(feature = "audio-hda-rearm-on-entry"))]
static UNMASKED: AtomicU64 = AtomicU64::new(0);
#[cfg(not(feature = "audio-hda-rearm-on-entry"))]
static REARM_WANT: AtomicU64 = AtomicU64::new(0);
#[cfg(not(feature = "audio-hda-rearm-on-entry"))]
static REARM_ARMED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static IRQS: AtomicU64 = AtomicU64::new(0);
static MASKS: AtomicU64 = AtomicU64::new(0);
/// Events left for the service, at most [`logic::PENDING_MAX`].
static PENDING: AtomicU32 = AtomicU32::new(0);
/// Leaf status the handler acknowledged: RIRB bits, and stream bits OR-ed.
static IRQ_RIRBSTS: AtomicU8 = AtomicU8::new(0);
static IRQ_SDSTS: AtomicU8 = AtomicU8::new(0);

/// Rung 3: capture (the microphone) and its indicator ordering.
#[cfg(feature = "audio-capture")]
mod capture;
#[cfg(all(feature = "audio-capture", feature = "neo-test"))]
#[allow(unused_imports)]
pub use capture::{
    CANARY, StopSite, debug_canary, debug_canary_left, debug_canary_period,
    debug_capture_lose_laps, debug_double_run, debug_empty_overrun, debug_engines_stuck,
    debug_fill, debug_filled_periods, debug_hide_indicator, debug_lose_period,
    debug_phantom_overrun, debug_scrub_counts, debug_staging_is_zero, debug_stop_fails,
    debug_stop_fails_at, debug_stop_injected, mic_quiet,
};
#[cfg(feature = "audio-capture")]
#[allow(unused_imports)] // gate-consumed
pub use capture::{CaptureReport, report as capture_report};

/// Open a capture stream (rung 3).
#[cfg(feature = "audio-capture")]
pub fn open_capture(cfg: abi::Config) -> Result<Arc<AudioStream>, CallError> {
    capture::open(cfg)
}

/// `audio_read` (rung 3): frames copied into `out`.
#[cfg(feature = "audio-capture")]
pub fn read(obj: &AudioStream, frames: u64, out: &mut [u8]) -> Result<u32, CallError> {
    if !obj.is_capture() {
        return Err(CallError::Abi(abi::AbiError::WrongDirection));
    }
    capture::read(obj, frames, out)
}

// --- discriminators ----------------------------------------------------------------------

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum State {
    /// `init` has not run, or found no HD Audio function.
    Absent = 0,
    /// A function is there but is not one this rung binds.
    Unsupported = 1,
    /// Bound; DMA refused. Bus mastering off, rings never started.
    Refused = 2,
    /// Bring-up failed at a named stage. Bus mastering off.
    Failed = 3,
    /// Rings running, codecs identified.
    Running = 4,
    /// Stopped by the storm gate or a failed stop; spans kept.
    Quarantined = 5,
    /// Stopped cleanly; spans released.
    Stopped = 6,
}

static STATE: AtomicU8 = AtomicU8::new(State::Absent as u8);
static BUS_MASTER_GRANTS: AtomicU64 = AtomicU64::new(0);
static QUARANTINED_PAGES: AtomicU64 = AtomicU64::new(0);
static RECOVERIES: AtomicU64 = AtomicU64::new(0);
static SERVICE_PASSES: AtomicU64 = AtomicU64::new(0);
static REARMS: AtomicU64 = AtomicU64::new(0);

/// Why DMA was last refused.
static LAST_REFUSAL: SwitchMutex<Option<Refusal>> = SwitchMutex::new(None);

#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn last_refusal() -> Option<Refusal> {
    *LAST_REFUSAL.lock()
}

pub fn state() -> State {
    match STATE.load(Ordering::Acquire) {
        1 => State::Unsupported,
        2 => State::Refused,
        3 => State::Failed,
        4 => State::Running,
        5 => State::Quarantined,
        6 => State::Stopped,
        _ => State::Absent,
    }
}

fn set_state(s: State) {
    STATE.store(s as u8, Ordering::Release);
}

#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn irqs() -> u64 {
    IRQS.load(Ordering::Relaxed)
}
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn masks() -> u64 {
    MASKS.load(Ordering::Relaxed)
}
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn pending() -> u32 {
    PENDING.load(Ordering::Relaxed)
}
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn bus_master_grants() -> u64 {
    BUS_MASTER_GRANTS.load(Ordering::Relaxed)
}
/// Arena pages held by a quarantined controller (never released).
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn quarantined_pages() -> u64 {
    QUARANTINED_PAGES.load(Ordering::Relaxed)
}
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn recoveries() -> u64 {
    RECOVERIES.load(Ordering::Relaxed)
}
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn service_passes() -> u64 {
    SERVICE_PASSES.load(Ordering::Relaxed)
}
#[allow(dead_code)] // discriminator surface: gate-consumed
pub fn rearms() -> u64 {
    REARMS.load(Ordering::Relaxed)
}

// --- MMIO ----------------------------------------------------------------------------------

/// BAR0, mapped uncached. Offsets are checked against the controller's
/// stream count before they are formed (`Gcap::stream_offset`).
#[derive(Copy, Clone)]
struct Regs {
    base: VirtAddr,
}

impl Regs {
    fn ptr<T>(self, off: usize) -> *mut T {
        (self.base.as_u64() as usize + off) as *mut T
    }
    fn r8(self, off: usize) -> u8 {
        // SAFETY: `off` is a register inside the validated BAR0 mapping.
        unsafe { read_volatile(self.ptr::<u8>(off)) }
    }
    fn r16(self, off: usize) -> u16 {
        // SAFETY: as `r8`.
        unsafe { read_volatile(self.ptr::<u16>(off)) }
    }
    fn r32(self, off: usize) -> u32 {
        // SAFETY: as `r8`.
        unsafe { read_volatile(self.ptr::<u32>(off)) }
    }
    fn w8(self, off: usize, v: u8) {
        // SAFETY: as `r8`.
        unsafe { write_volatile(self.ptr::<u8>(off), v) }
    }
    fn w16(self, off: usize, v: u16) {
        // SAFETY: as `r8`.
        unsafe { write_volatile(self.ptr::<u16>(off), v) }
    }
    fn w32(self, off: usize, v: u32) {
        // SAFETY: as `r8`.
        unsafe { write_volatile(self.ptr::<u32>(off), v) }
    }
}

/// About one microsecond a count: a write to the POST diagnostic port. Only
/// ever bounds a wait.
fn udelay(us: u32) {
    let mut port = Port::<u8>::new(0x80);
    for _ in 0..us {
        // SAFETY: port 0x80 is the POST code port; a write has no effect
        // beyond the bus cycle.
        unsafe { port.write(0) };
    }
}

/// The logic tier's view of the machine: registers only, before the rings
/// exist.
struct RegsOnly(Regs);

/// The same with the ring memory.
struct Bus<'a> {
    regs: Regs,
    corb: &'a DmaBuffer,
    rirb: &'a DmaBuffer,
}

macro_rules! impl_hw_regs {
    ($regs:expr) => {
        fn r8(&mut self, off: usize) -> u8 {
            $regs(self).r8(off)
        }
        fn r16(&mut self, off: usize) -> u16 {
            $regs(self).r16(off)
        }
        fn r32(&mut self, off: usize) -> u32 {
            $regs(self).r32(off)
        }
        fn w8(&mut self, off: usize, v: u8) {
            $regs(self).w8(off, v)
        }
        fn w16(&mut self, off: usize, v: u16) {
            $regs(self).w16(off, v)
        }
        fn w32(&mut self, off: usize, v: u32) {
            $regs(self).w32(off, v)
        }
        fn delay_us(&mut self, us: u32) {
            udelay(us)
        }
        fn take_irq_rirbsts(&mut self) -> u8 {
            IRQ_RIRBSTS.swap(0, Ordering::AcqRel)
        }
    };
}

impl Hw for RegsOnly {
    impl_hw_regs!(|s: &mut RegsOnly| s.0);
    fn corb_put(&mut self, _slot: u16, _word: u32) {}
    fn rirb_get(&mut self, _slot: u16) -> [u8; 8] {
        [0; 8]
    }
}

impl Hw for Bus<'_> {
    impl_hw_regs!(|s: &mut Bus<'_>| s.regs);

    fn corb_put(&mut self, slot: u16, word: u32) {
        let off = slot as usize * 4;
        if off + 4 > self.corb.len() {
            return;
        }
        // SAFETY: the CORB span is owned by this driver, HHDM-mapped, and
        // `off + 4` is inside it.
        unsafe { write_volatile(self.corb.as_mut_ptr().add(off) as *mut u32, word.to_le()) };
        // The entry must be in memory before the write-pointer store that
        // tells the device to fetch it.
        fence(Ordering::Release);
    }

    fn rirb_get(&mut self, slot: u16) -> [u8; 8] {
        let off = slot as usize * 8;
        if off + 8 > self.rirb.len() {
            return [0; 8];
        }
        // The entry read must not pass the write-pointer read before it.
        fence(Ordering::Acquire);
        // SAFETY: the RIRB span is owned by this driver, HHDM-mapped, and
        // `off + 8` is inside it; the device writes it, so the read is
        // volatile.
        unsafe { read_volatile(self.rirb.as_ptr().add(off) as *const [u8; 8]) }
    }
}

// --- containment ---------------------------------------------------------------------------

/// How this controller's DMA is contained.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum DmaMode {
    /// The IOMMU confines the requester to the arena: I-14(c1) and (c2).
    Iommu,
    /// The machine has no IOMMU: the fenced arena alone, I-14(c1).
    ArenaOnlyNoIommu,
    /// The machine has an IOMMU this kernel does not drive: the fenced
    /// arena alone, I-14(c1).
    ArenaOnlyNotDriven,
}

impl DmaMode {
    pub const fn label(self) -> &'static str {
        match self {
            DmaMode::Iommu => "iommu",
            DmaMode::ArenaOnlyNoIommu => "arena-only (no-iommu)",
            DmaMode::ArenaOnlyNotDriven => "arena-only (iommu-not-driven)",
        }
    }
}

/// Proof that the controller may bus-master, and under which containment.
/// Only [`admit`] makes one.
#[derive(Copy, Clone, Debug)]
pub struct Admitted {
    pub mode: DmaMode,
    pub source_id: u16,
    /// The fence domain and its root (0 in arena-only mode).
    pub domain_id: u16,
    pub domain_root: u64,
    pub arena: (u64, u64),
}

#[cfg(feature = "vtd")]
fn admit_remapped(dev: Device) -> Result<Admitted, Refusal> {
    let a = crate::drivers::iommu::admit_audio_requester(dev.bus, dev.device, dev.function)?;
    Ok(Admitted {
        mode: DmaMode::Iommu,
        source_id: a.source_id,
        domain_id: a.domain_id,
        domain_root: a.domain_root,
        arena: a.arena,
    })
}

#[cfg(not(feature = "vtd"))]
fn admit_remapped(_dev: Device) -> Result<Admitted, Refusal> {
    Err(Refusal::NoVtd)
}

/// Decide this controller's containment from the machine-wide isolation
/// state (`drivers::dma_isolation`, decided once at boot from the firmware
/// tables): an IOMMU we drive requires proof of remapping; no IOMMU, or one
/// this kernel does not drive, runs under the fenced arena alone (J.c.,
/// 2026-12-04 and 2026-12-05; the platform prints the notice, not audio);
/// unreadable tables, or a state not yet decided, refuse.
fn admit(dev: Device) -> Result<Admitted, Refusal> {
    use crate::drivers::dma_isolation_logic::Isolation;
    #[allow(unused_mut)]
    let mut isolation = crate::drivers::dma_isolation::state();
    // The admit-fail cell's override (Depak #157 note 3): the machine-wide
    // states the QEMU machine can't produce (unreadable tables, undecided).
    #[cfg(feature = "neo-test-audio-hda-admit-fail")]
    {
        let forced = DEBUG_ISOLATION.load(Ordering::Acquire);
        if forced != DEBUG_ISOLATION_NONE {
            isolation = Isolation::from_code(forced);
        }
    }
    let mode = match isolation {
        Isolation::Unreadable => return Err(Refusal::FirmwareTablesUnreadable),
        Isolation::Unknown => return Err(Refusal::IsolationUnknown),
        Isolation::Remapping => None,
        Isolation::NoIommu => Some(DmaMode::ArenaOnlyNoIommu),
        Isolation::NotDriven => Some(DmaMode::ArenaOnlyNotDriven),
    };
    // The arena, if no earlier driver reserved it (a second init refuses,
    // which is fine). Not reserved for a machine we refuse outright.
    let _ = dma_arena::init(ARENA_PAGES);
    let Some(mode) = mode else {
        return admit_remapped(dev);
    };
    let Some(arena) = dma_arena::bounds() else {
        return Err(Refusal::ArenaUnset);
    };
    Ok(Admitted {
        mode,
        source_id: ((dev.bus as u16) << 8) | ((dev.device as u16) << 3) | dev.function as u16,
        domain_id: 0,
        domain_root: 0,
        arena,
    })
}

#[cfg(feature = "neo-test-audio-hda-admit-fail")]
const DEBUG_ISOLATION_NONE: u8 = 0xff;
#[cfg(feature = "neo-test-audio-hda-admit-fail")]
static DEBUG_ISOLATION: AtomicU8 = AtomicU8::new(DEBUG_ISOLATION_NONE);

/// Make admission see `isolation` instead of the machine's state (`None`
/// restores it). The admit-fail cell only.
#[cfg(feature = "neo-test-audio-hda-admit-fail")]
pub fn debug_force_isolation(isolation: Option<crate::drivers::dma_isolation_logic::Isolation>) {
    DEBUG_ISOLATION.store(
        isolation.map_or(DEBUG_ISOLATION_NONE, |i| i.code()),
        Ordering::Release,
    );
}

/// The single place this driver sets Bus Master Enable. It cannot be called
/// without the admission proof.
fn grant_bus_master(dev: Device, _proof: &Admitted) {
    pci::enable_bus_mastering(dev);
    BUS_MASTER_GRANTS.fetch_add(1, Ordering::AcqRel);
}

fn clear_bus_master(dev: Device) {
    let command = pci::config_read16(dev, PCI_COMMAND);
    pci::config_write16(dev, PCI_COMMAND, command & !logic::PCI_COMMAND_BUS_MASTER);
}

/// Whether PCI COMMAND has Bus Master Enable set (hardware state).
pub fn bus_master_set(dev: Device) -> bool {
    pci::config_read16(dev, PCI_COMMAND) & logic::PCI_COMMAND_BUS_MASTER != 0
}

/// Fence a whole span: the only way an address reaches the controller.
fn fence_span(buf: &DmaBuffer, len: usize) -> Option<FencedDmaAddr> {
    dma_arena::fence(buf.physical_addr().as_u64(), len as u64).ok()
}

/// Program and start both rings. Takes fenced addresses only.
fn start_rings(
    regs: Regs,
    corb: FencedDmaAddr,
    rirb: FencedDmaAddr,
    ok64: bool,
) -> Result<logic::Transport, Stage> {
    logic::rings_start(
        &mut RegsOnly(regs),
        logic::RingBases {
            corb: corb.phys(),
            rirb: rirb.phys(),
        },
        ok64,
    )
}

// --- the controller ------------------------------------------------------------------------

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum IrqMode {
    Msi,
    Polled,
}

struct Controller {
    dev: Device,
    regs: Regs,
    gcap: logic::Gcap,
    admitted: Admitted,
    /// The DMA spans. `None` only after a clean stop released them.
    corb: Option<Arc<DmaBuffer>>,
    rirb: Option<Arc<DmaBuffer>>,
    bdl: Option<Arc<DmaBuffer>>,
    corb_addr: FencedDmaAddr,
    rirb_addr: FencedDmaAddr,
    bdl_addr: FencedDmaAddr,
    /// The playback ring the descriptor list points at.
    pcm: Option<Arc<DmaBuffer>>,
    #[allow(dead_code)] // read back by the gate
    pcm_addr: FencedDmaAddr,
    /// The playback route and the stream on it; `None` when no route.
    play: Option<Playback>,
    /// Rung 3: the capture ring, its descriptor list, and the capture route
    /// and stream; `cap` is `None` when no ADC reaches a usable input pin.
    #[cfg(feature = "audio-capture")]
    cap_bdl: Option<Arc<DmaBuffer>>,
    #[cfg(feature = "audio-capture")]
    cap_bdl_addr: FencedDmaAddr,
    #[cfg(feature = "audio-capture")]
    cap_pcm: Option<Arc<DmaBuffer>>,
    #[cfg(feature = "audio-capture")]
    cap_pcm_addr: FencedDmaAddr,
    #[cfg(feature = "audio-capture")]
    cap: Option<capture::Capture>,
    transport: logic::Transport,
    codecs: Vec<logic::CodecId>,
    irq_mode: IrqMode,
    /// INTCTL when the controller may interrupt.
    intctl: u32,
    gate: logic::StormGate,
    /// The entry count (`IRQS`) the last service pass saw, in both modes.
    seen_irqs: u64,
    seen_answered: u32,
    /// One ring recovery is allowed; a second failure quarantines.
    recovered: bool,
    /// The codec `identify` is reading, with its vendor and revision ids
    /// once read: what a ring restart fences with before the codec is
    /// cached.
    identifying: Option<(u8, Option<u32>, Option<u32>)>,
    /// Pins whose external amplifier (EAPD) may be on: `(cad, pin)`, set
    /// before EAPD is turned on and cleared only when its off was answered.
    /// Stop and quarantine turn them off (Janus, relay 557 F2).
    eapd_on: [Option<(u8, u8)>; 2],
}

/// The driver's lock. Held with interrupts off, by construction (CP-37):
/// the audio syscalls take it at the syscall's IF=0 and the service thread
/// takes it from a preemptible thread, so a plain spinlock could leave a
/// syscall spinning forever behind a holder preempted on its own CPU (the
/// rung-3 capture cell hit exactly that). Nothing under it sleeps, and it
/// never takes the framebuffer lock (`indicator::sync` runs outside it).
static CTRL: IrqSafeMutex<Option<Controller>> =
    IrqSafeMutex::new_ordered(None, crate::sync::lock_order::AUDIO_DRIVER);

impl Controller {
    /// Send one verb; on a transport failure, restart the rings once (with
    /// the spans already held) and try again. A second failure, now or on
    /// any later verb, quarantines the controller.
    fn verb(&mut self, word: u32) -> Result<u32, logic::VerbError> {
        let (Some(corb), Some(rirb)) = (self.corb.clone(), self.rirb.clone()) else {
            return Err(logic::VerbError::Invalid);
        };
        let mut bus = Bus {
            regs: self.regs,
            corb: &corb,
            rirb: &rirb,
        };
        match logic::send_verb(&mut bus, &mut self.transport, word) {
            Ok(v) => Ok(v),
            Err(logic::VerbError::BadField) => Err(logic::VerbError::BadField),
            Err(first) => {
                if self.recovered {
                    self.quarantine(Stage::Verb(first).label());
                    return Err(first);
                }
                self.recovered = true;
                RECOVERIES.fetch_add(1, Ordering::Relaxed);
                serial_println!(
                    "audio-hda: verb {:#010x} failed ({}), restarting the rings once",
                    word,
                    Stage::Verb(first).label()
                );
                match start_rings(self.regs, self.corb_addr, self.rirb_addr, self.gcap.ok64) {
                    Ok(t) => self.transport = t,
                    Err(stage) => {
                        self.quarantine(stage.label());
                        return Err(first);
                    }
                }
                // Depak #157 note 2, Chad relays 550/552: a late answer to
                // the abandoned verb must not complete the resent one, or the
                // verb after it. Re-synchronise with what this codec already
                // answered (its cached identity, or what `identify` has read
                // of it so far); with nothing known yet, recovery is refused
                // and the codec's identification fails (the controller is
                // quarantined, as for a codec that won't answer).
                let cad = (word >> 28) as u8;
                let (vendor, revision) = match self.codecs.iter().find(|c| c.cad == cad) {
                    Some(c) => (Some(c.vendor), Some(c.revision)),
                    None => match self.identifying {
                        Some((c, v, r)) if c == cad => (v, r),
                        _ => (None, None),
                    },
                };
                let (known, n) = logic::fence_known(vendor, revision);
                if let Err(e) = logic::resync(&mut bus, &mut self.transport, cad, &known[..n]) {
                    self.quarantine(Stage::Verb(e).label());
                    return Err(e);
                }
                let second = logic::send_verb(&mut bus, &mut self.transport, word);
                if let Err(again) = second
                    && again != logic::VerbError::BadField
                {
                    self.quarantine(Stage::Verb(again).label());
                }
                second
            }
        }
    }

    fn identify(&mut self, cad: u8) -> Result<logic::CodecId, Stage> {
        // The logic tier's `identify_codec` over this controller's verb
        // path, so the one-recovery rule applies to each verb.
        let get = |c: &mut Controller, nid: u8, param: u8| -> Result<u32, Stage> {
            let word = logic::verb12(cad, nid, logic::VERB_GET_PARAMETER, param)
                .ok_or(Stage::Verb(logic::VerbError::BadField))?;
            c.verb(word).map_err(Stage::Verb)
        };
        // What has been read so far fences a ring restart mid-identify.
        self.identifying = Some((cad, None, None));
        let vendor = get(self, 0, logic::PARAM_VENDOR_ID)?;
        self.identifying = Some((cad, Some(vendor), None));
        let revision = get(self, 0, logic::PARAM_REVISION_ID)?;
        self.identifying = Some((cad, Some(vendor), Some(revision)));
        let nodes = get(self, 0, logic::PARAM_SUB_NODE_COUNT)?;
        let (fg_start, fg_count) = logic::sub_nodes(nodes).ok_or(Stage::MalformedCodec)?;
        let mut audio_fg = None;
        for i in 0..fg_count.min(logic::MAX_FUNCTION_GROUPS) {
            let nid = fg_start + i;
            let kind = get(self, nid, logic::PARAM_FUNCTION_GROUP_TYPE)?;
            if (kind & 0xff) as u8 == logic::FUNCTION_GROUP_AUDIO {
                audio_fg = Some(nid);
                break;
            }
        }
        Ok(logic::CodecId {
            cad,
            vendor,
            revision,
            fg_start,
            fg_count,
            audio_fg,
        })
    }

    /// Mask, turn MSI off, stop every engine, and clear bus mastering.
    /// Returns whether all of it read back: MSI Enable clear (when MSI was
    /// in use) and every engine stopped. A `false` quarantines, so
    /// `State::Stopped` alone proves MSI Enable read back clear.
    fn stop_engines(&mut self) -> bool {
        // The external amplifier first, while the command rings still run.
        self.eapd_off_all();
        let regs = self.regs;
        regs.w32(reg::INTCTL, 0);
        // No more messages either: MSI off in the function's capability
        // (with INTCTL masked first, nothing is in flight to lose). The IDT
        // entry for `HDA_MSI_VECTOR` stays installed; see `handle_interrupt`.
        let msi_off = self.irq_mode != IrqMode::Msi || pci::disable_msi(self.dev);
        if !msi_off {
            serial_println!("audio-hda: MSI Enable did not read back clear");
        }
        let mut hw = RegsOnly(regs);
        let mut stopped = msi_off;
        // The capture failure-path cell's engine that will not stop: the
        // stop is not even attempted, so RUN really stays set.
        #[cfg(feature = "audio-capture")]
        let stuck = capture::engines_stuck();
        #[cfg(not(feature = "audio-capture"))]
        let stuck = false;
        for index in 0..self.gcap.streams() {
            if stuck {
                stopped = false;
                break;
            }
            if let Some(sd) = self.gcap.stream_offset(index) {
                stopped &= logic::stream_stop(&mut hw, sd);
            }
        }
        stopped &= logic::rings_stop(&mut hw);
        #[cfg(feature = "neo-test-audio-hda-storm")]
        if DEBUG_STUCK_STOP.load(Ordering::Acquire) {
            stopped = false;
        }
        clear_bus_master(self.dev);
        stopped
    }

    /// Stop for good and keep the spans: they may still be reachable.
    fn quarantine(&mut self, why: &'static str) {
        if state() == State::Quarantined {
            return;
        }
        let stopped = self.stop_engines();
        self.fail_stream();
        // Rung 3: the capture stream fails too; the indicator goes off only
        // if every engine read back stopped (then the private buffers are
        // zeroed first), and stays on otherwise.
        #[cfg(feature = "audio-capture")]
        capture::controller_stopped(self, stopped);
        let held = self.held_pages();
        QUARANTINED_PAGES.store(held, Ordering::Release);
        set_state(State::Quarantined);
        self.snapshot("quarantined");
        serial_println!(
            "audio-hda: quarantined reason={} engines_stopped={} bus_master={} pages_held={}",
            why,
            stopped,
            bus_master_set(self.dev),
            held
        );
    }

    fn held_pages(&self) -> u64 {
        let spans = [&self.corb, &self.rirb, &self.bdl, &self.pcm];
        #[cfg(feature = "audio-capture")]
        let spans = [
            spans[0],
            spans[1],
            spans[2],
            spans[3],
            &self.cap_bdl,
            &self.cap_pcm,
        ];
        spans
            .iter()
            .filter_map(|b| b.as_ref())
            .map(|b| b.len().div_ceil(RING_PAGE) as u64)
            .sum()
    }

    /// One bounded line of state, printed from thread context only.
    fn snapshot(&self, stage: &str) {
        let r = self.regs;
        serial_println!(
            "audio-hda: stage={} sid={:#06x} did={} arena=[{:#x},{:#x}) gctl={:#x} intctl={:#x} intsts={:#x} corbwp={:#x} corbrp={:#x} corbctl={:#x} rirbwp={:#x} rirbctl={:#x} rirbsts={:#x} sw_wp={} sw_rp={} answered={} unsol={} stray={} irqs={} masks={} pending={} bm={} pages={}",
            stage,
            self.admitted.source_id,
            self.admitted.domain_id,
            self.admitted.arena.0,
            self.admitted.arena.0 + self.admitted.arena.1,
            r.r32(reg::GCTL),
            r.r32(reg::INTCTL),
            r.r32(reg::INTSTS),
            r.r16(reg::CORBWP),
            r.r16(reg::CORBRP),
            r.r8(reg::CORBCTL),
            r.r16(reg::RIRBWP),
            r.r8(reg::RIRBCTL),
            r.r8(reg::RIRBSTS),
            self.transport.corb_wp(),
            self.transport.rirb_rp(),
            self.transport.answered,
            self.transport.unsolicited,
            self.transport.stray,
            IRQS.load(Ordering::Relaxed),
            MASKS.load(Ordering::Relaxed),
            PENDING.load(Ordering::Relaxed),
            bus_master_set(self.dev),
            self.held_pages(),
        );
    }
}

// --- bring-up ------------------------------------------------------------------------------

const fn setting(muted: bool, eapd: bool) -> codec::Setting {
    codec::Setting {
        muted,
        eapd,
        format: STREAM_FORMAT,
        tag: STREAM_TAG,
    }
}

const fn output_label(out: codec::Output) -> &'static str {
    match out {
        codec::Output::Speaker => "spk",
        codec::Output::Headphone => "hp",
    }
}

/// One capped line per widget: the actual board's graph, for the photo.
fn print_inventory(widgets: &[codec::Widget]) {
    for w in widgets.iter().take(INVENTORY_MAX) {
        serial_println!(
            "audio-hda: w {:02x} caps={:08x} pin={:08x} cfg={:08x} conn={:02x?}",
            w.nid,
            w.caps,
            w.pin_caps,
            w.config,
            &w.conn[..w.conn.len().min(8)]
        );
    }
    if widgets.len() > INVENTORY_MAX {
        serial_println!("audio-hda: inventory truncated at {}", INVENTORY_MAX);
    }
}

fn print_route(label: &str, r: &codec::Route) {
    let mut path = [0u8; codec::MAX_DEPTH];
    let n = r.hops.len().min(codec::MAX_DEPTH);
    for (slot, hop) in path.iter_mut().zip(&r.hops) {
        *slot = hop.nid;
    }
    serial_println!(
        "audio-hda: route {} pin={:#04x} path={:02x?} dac={:#04x} eapd={}",
        label,
        r.pin,
        &path[..n],
        r.dac,
        r.pin_eapd
    );
}

fn print_routes(routes: &codec::Routes, out: codec::Output, amps: &[(u8, bool, u8, u8)]) {
    if let Some(r) = routes.speaker.as_ref() {
        print_route("spk", r);
    }
    if let Some(r) = routes.headphone.as_ref() {
        print_route("hp", r);
    }
    serial_println!(
        "audio-hda: active={} amps={} attenuation_qdb={} detect={}",
        output_label(out),
        amps.len(),
        START_ATTENUATION,
        routes.hp_detect
    );
}

/// Set the snoop control byte and read it back: `(before, after)`. A
/// 16-bit access at the aligned offset keeps byte 0x43 as it was.
fn set_snoop(dev: Device) -> (u8, u8) {
    let reg = logic::SNOOP_REG & !1;
    let shift = 8 * (logic::SNOOP_REG & 1) as u16;
    let word = pci::config_read16(dev, reg);
    let before = (word >> shift) as u8;
    let byte = logic::snoop_byte(before) as u16;
    pci::config_write16(dev, reg, (word & !(0xff << shift)) | (byte << shift));
    let after = (pci::config_read16(dev, reg) >> shift) as u8;
    (before, after)
}

/// The HD Audio functions on the bus, in bus order.
fn hda_functions() -> Vec<Device> {
    pci::enumerate_all()
        .into_iter()
        .filter(|d| {
            d.class_code == logic::PCI_CLASS_MULTIMEDIA
                && d.subclass == logic::PCI_SUBCLASS_HDA
                && d.prog_if == logic::PCI_PROGIF_HDA
        })
        .collect()
}

/// Probe and bring up the first supported controller. Called once at boot,
/// after `iommu::init()` and `dma_isolation::init()`.
pub fn init() {
    let functions = hda_functions();
    let Some(dev) = functions
        .iter()
        .copied()
        .find(|d| SUPPORTED.contains(&(d.vendor_id, d.device_id)))
    else {
        match functions.first() {
            Some(d) => {
                set_state(State::Unsupported);
                serial_println!(
                    "audio-hda: {:04x}:{:04x} at {:02x}:{:02x}.{} is not a supported controller, not bound",
                    d.vendor_id,
                    d.device_id,
                    d.bus,
                    d.device,
                    d.function
                );
            }
            None => {
                serial_println!("audio-hda: no controller (class 0x040300)");
            }
        }
        return;
    };
    serial_println!(
        "audio-hda: controller {:04x}:{:04x} rev {:#04x} at {:02x}:{:02x}.{}",
        dev.vendor_id,
        dev.device_id,
        dev.revision_id,
        dev.bus,
        dev.device,
        dev.function
    );
    match bring_up(dev) {
        Ok(()) => {}
        Err(Refused::Dma(why)) => {
            *LAST_REFUSAL.lock() = Some(why);
            set_state(State::Refused);
            serial_println!(
                "audio-hda: dma=refused ({}) bus_master={} rings=never-started",
                why.label(),
                bus_master_set(dev)
            );
        }
        Err(Refused::Stage(stage)) => {
            // Bus mastering may have been granted before the failing stage.
            clear_bus_master(dev);
            set_state(State::Failed);
            serial_println!(
                "audio-hda: bring-up failed stage={} bus_master={}",
                stage.label(),
                bus_master_set(dev)
            );
        }
    }
    crate::log::flush();
}

enum Refused {
    Dma(Refusal),
    Stage(Stage),
}

impl From<Stage> for Refused {
    fn from(s: Stage) -> Self {
        Refused::Stage(s)
    }
}

fn bring_up(dev: Device) -> Result<(), Refused> {
    // 1. Memory decode only; Bus Master Enable cleared whatever firmware left.
    let command = pci::config_read16(dev, PCI_COMMAND);
    pci::config_write16(dev, PCI_COMMAND, logic::bind_command(command));

    // 2. Map the fixed registers, read GCAP, then require the BAR to reach
    //    the last stream descriptor GCAP names.
    if !matches!(
        pci::bar(dev, 0),
        Some(PciBar::Memory32 { .. } | PciBar::Memory64 { .. })
    ) {
        return Err(Stage::BarTooShort.into());
    }
    let Some(base) = pci::map_bar_region_validated(dev, 0, 0, reg::SD_BASE as u32) else {
        return Err(Stage::BarTooShort.into());
    };
    let regs = Regs { base };
    let mut hw = RegsOnly(regs);
    let gcap = logic::read_capabilities(&mut hw, usize::MAX)?;
    if pci::map_bar_region_validated(dev, 0, 0, gcap.min_bar_len() as u32).is_none() {
        return Err(Stage::BarTooShort.into());
    }

    // 3. Nothing may interrupt or do DMA while we decide.
    logic::quiesce(&mut hw, gcap)?;

    // 4. Containment, before any DMA structure exists.
    let admitted = admit(dev).map_err(Refused::Dma)?;

    // 4b. AMD/ATI controllers snoop CPU caches only when config byte 0x42
    //     says so, and the arena's buffers are cached memory. Set it, read
    //     it back, and refuse DMA if it didn't take (rung 2A).
    if logic::SNOOP_VENDORS.contains(&dev.vendor_id) {
        let (before, after) = set_snoop(dev);
        serial_println!(
            "audio-hda: snoop {:#04x}={:#04x} (was {:#04x}) {}",
            logic::SNOOP_REG,
            after,
            before,
            if logic::snoop_is_on(after) {
                "set, read back"
            } else {
                "did not read back"
            }
        );
        if !logic::snoop_is_on(after) {
            return Err(Refused::Dma(Refusal::SnoopNotSet));
        }
    }

    // 5. The spans, each fenced whole.
    let alloc = |len| DmaBuffer::alloc_in_arena(len).ok();
    let (Some(corb), Some(rirb), Some(bdl), Some(pcm)) = (
        alloc(RING_PAGE),
        alloc(RING_PAGE),
        alloc(RING_PAGE),
        alloc(PCM_BYTES),
    ) else {
        return Err(Refused::Dma(Refusal::ArenaUnset));
    };
    let (Some(corb_addr), Some(rirb_addr), Some(bdl_addr), Some(pcm_addr)) = (
        fence_span(&corb, RING_PAGE),
        fence_span(&rirb, RING_PAGE),
        fence_span(&bdl, RING_PAGE),
        fence_span(&pcm, PCM_BYTES),
    ) else {
        return Err(Refused::Dma(Refusal::ArenaUnset));
    };
    // The playback descriptor list: four periods, each interrupting on
    // completion. Written once; never changed while a stream runs.
    if !write_playback_bdl(&bdl, pcm_addr, gcap.ok64) {
        return Err(Refused::Dma(Refusal::ArenaUnset));
    }
    // Rung 3: the capture ring and its list, the same geometry, fenced whole.
    #[cfg(feature = "audio-capture")]
    let (cap_bdl, cap_bdl_addr, cap_pcm, cap_pcm_addr) = {
        let (Some(cap_bdl), Some(cap_pcm)) = (alloc(RING_PAGE), alloc(PCM_BYTES)) else {
            return Err(Refused::Dma(Refusal::ArenaUnset));
        };
        let (Some(cap_bdl_addr), Some(cap_pcm_addr)) = (
            fence_span(&cap_bdl, RING_PAGE),
            fence_span(&cap_pcm, PCM_BYTES),
        ) else {
            return Err(Refused::Dma(Refusal::ArenaUnset));
        };
        if !write_playback_bdl(&cap_bdl, cap_pcm_addr, gcap.ok64) {
            return Err(Refused::Dma(Refusal::ArenaUnset));
        }
        (cap_bdl, cap_bdl_addr, cap_pcm, cap_pcm_addr)
    };

    // 6. Reset, then the rings, then (and only then) bus mastering.
    let present = logic::controller_reset(&mut hw)?;
    let transport = match start_rings(regs, corb_addr, rirb_addr, gcap.ok64) {
        Ok(t) => t,
        Err(stage) => {
            // One engine may have started. Bus mastering is still off, so
            // it cannot have reached memory; stop it before the spans it
            // points at are dropped.
            let _ = logic::rings_stop(&mut hw);
            return Err(stage.into());
        }
    };
    let irq_mode = if pci::configure_msi_fixed_vector(dev, HDA_MSI_VECTOR) {
        IrqMode::Msi
    } else {
        IrqMode::Polled
    };
    grant_bus_master(dev, &admitted);

    let intctl = match irq_mode {
        IrqMode::Msi => bit::INTCTL_GIE | bit::INTCTL_CIE,
        IrqMode::Polled => 0,
    };
    let mut ctrl = Controller {
        dev,
        regs,
        gcap,
        admitted,
        corb: Some(corb),
        rirb: Some(rirb),
        bdl: Some(bdl),
        corb_addr,
        rirb_addr,
        bdl_addr,
        pcm: Some(pcm),
        pcm_addr,
        play: None,
        #[cfg(feature = "audio-capture")]
        cap_bdl: Some(cap_bdl),
        #[cfg(feature = "audio-capture")]
        cap_bdl_addr,
        #[cfg(feature = "audio-capture")]
        cap_pcm: Some(cap_pcm),
        #[cfg(feature = "audio-capture")]
        cap_pcm_addr,
        #[cfg(feature = "audio-capture")]
        cap: None,
        transport,
        codecs: Vec::new(),
        irq_mode,
        intctl,
        gate: logic::StormGate::new(),
        seen_irqs: 0,
        seen_answered: 0,
        recovered: false,
        identifying: None,
        eapd_on: [None; 2],
    };
    serial_println!(
        "audio-hda: dma={} sid={:#06x} domain={} bus_master={} irq={} corb={} rirb={} streams={}in/{}out/{}bidi addr64={}",
        admitted.mode.label(),
        admitted.source_id,
        admitted.domain_id,
        bus_master_set(dev),
        match irq_mode {
            IrqMode::Msi => "msi",
            IrqMode::Polled => "polled",
        },
        ctrl.transport.corb_entries(),
        ctrl.transport.rirb_entries(),
        gcap.iss,
        gcap.oss,
        gcap.bss,
        gcap.ok64
    );

    // 7. The handler may now find the controller; then let it interrupt.
    STREAMS.store(gcap.streams(), Ordering::Release);
    MMIO.store(base.as_u64(), Ordering::Release);
    regs.w32(reg::INTCTL, intctl);

    // 8. Every codec that announced itself.
    for cad in 0..logic::MAX_CODECS {
        if present & (1 << cad) == 0 {
            continue;
        }
        match ctrl.identify(cad) {
            Ok(id) => {
                serial_println!(
                    "audio-hda: codec cad={} vendor={:#010x} revision={:#010x} function_groups={}@{} audio_fg={:?}",
                    id.cad,
                    id.vendor,
                    id.revision,
                    id.fg_count,
                    id.fg_start,
                    id.audio_fg
                );
                ctrl.codecs.push(id);
            }
            Err(stage) => {
                ctrl.quarantine(stage.label());
                *CTRL.lock() = Some(ctrl);
                return Ok(());
            }
        }
    }
    // 9. The playback route, configured muted. No route is not a failure:
    //    the controller runs, and opening a stream says ENODEV.
    match ctrl.discover_route() {
        Ok(play) => {
            serial_println!(
                "audio-hda: route cad={} pin={:#04x} device={} dac={:#04x} hops={} amps={} sd={} eapd={}",
                play.cad,
                play.route.pin,
                play.route.pin_device,
                play.route.dac,
                play.route.hops.len(),
                play.amps.len(),
                play.sd_index,
                play.route.pin_eapd
            );
            ctrl.play = Some(play);
        }
        Err(why) => {
            if state() == State::Quarantined {
                *CTRL.lock() = Some(ctrl);
                return Ok(());
            }
            serial_println!("audio-hda: route none ({})", why);
        }
    }
    // Rung 3: the capture route, configured muted (from the graph discovery
    // read). No route is not a failure: opening a capture stream says ENODEV.
    #[cfg(feature = "audio-capture")]
    if state() != State::Quarantined {
        capture::discover(&mut ctrl);
    }
    // A readback during discovery may have quarantined it (Janus F1):
    // never publish Running over that.
    if state() == State::Quarantined {
        *CTRL.lock() = Some(ctrl);
        return Ok(());
    }
    ctrl.seen_answered = ctrl.transport.answered;
    ctrl.snapshot("running");
    // A deferred enable left by a controller that stopped never carries over
    // to this one (the fix; see `deferred_enable`).
    #[cfg(not(feature = "audio-hda-rearm-on-entry"))]
    REARM_ARMED.store(false, Ordering::Relaxed);
    set_state(State::Running);
    *CTRL.lock() = Some(ctrl);
    Ok(())
}

// --- interrupt and service -----------------------------------------------------------------

/// The interrupt body (IF=0). No lock. Bounded: one summary read, one mask
/// write and its read-back, at most 30 stream status bytes and the RIRB status byte.
///
/// **After stop.** The vector's IDT entry is installed once at boot and is
/// never removed (the vector is reserved for this driver, and rewriting a
/// live IDT entry under other CPUs buys nothing). A clean stop masks INTCTL,
/// clears MSI Enable (so the device sends nothing more), stops the engines,
/// and then clears `MMIO`: a message already in flight before that finds the
/// registers still mapped and does what any entry does, and any entry after
/// it finds `MMIO == 0`, counts itself and returns, touching no register;
/// the caller's EOI completes it. A quarantined controller also has MSI off;
/// its `MMIO` stays set (its registers are still mapped), so a late entry
/// does what any entry does: read the summary, mask, acknowledge.
pub fn handle_interrupt() {
    IRQS.fetch_add(1, Ordering::Relaxed);
    let base = MMIO.load(Ordering::Acquire);
    if base == 0 {
        // No controller (before bring-up, or after a stop): nothing to mask.
        // Counted, so a deferred enable never waits on this entry.
        #[cfg(not(feature = "audio-hda-rearm-on-entry"))]
        UNMASKED.fetch_add(1, Ordering::Release);
        return;
    }
    let regs = Regs {
        base: VirtAddr::new(base),
    };
    let intsts = regs.r32(reg::INTSTS);
    // The re-arm race cell's seam: hold here, between the entry count and
    // the mask, until the service has finished a pass (the race, made
    // certain; test kernels only, bounded).
    #[cfg(feature = "neo-test-audio-hda-rearm-race")]
    debug_rearm_race_hold();
    // Mask first: nothing more arrives until the service re-enables. The
    // codec-identity control (`neo-test-audio-hda-isr-unmasked`) builds a
    // handler that skips the mask and its count, so the isolated check must
    // catch it; that handler counts the entry in `UNMASKED` instead (below).
    #[cfg(not(feature = "neo-test-audio-hda-isr-unmasked"))]
    {
        regs.w32(reg::INTCTL, 0);
        // The service's deferred enable waits on `MASKS`, a count published
        // only after the mask has reached the controller: the read-back is
        // non-posted, so it can't complete before the mask write has, and
        // the Release orders both before the count (OT-126 re-arm race;
        // CP-124's product finding). Built with `audio-hda-rearm-on-entry`
        // (the off mode), this is today's code: no read-back, a Relaxed
        // count, and the service enables at its Rearm decision.
        #[cfg(not(feature = "audio-hda-rearm-on-entry"))]
        {
            let _ = regs.r32(reg::INTCTL);
            MASKS.fetch_add(1, Ordering::Release);
        }
        #[cfg(feature = "audio-hda-rearm-on-entry")]
        MASKS.fetch_add(1, Ordering::Relaxed);
    }
    // The control's skipped mask is counted as an entry that touched
    // nothing, so a deferred enable never waits on a mask that will not
    // come: a control that never re-armed would look like a hang, not a
    // verdict (PM, 2026-12-25).
    #[cfg(all(
        feature = "neo-test-audio-hda-isr-unmasked",
        not(feature = "audio-hda-rearm-on-entry")
    ))]
    UNMASKED.fetch_add(1, Ordering::Release);

    let plan = logic::isr_plan(intsts, STREAMS.load(Ordering::Acquire));
    let mut streams = plan.streams;
    while streams != 0 {
        let index = streams.trailing_zeros() as usize;
        streams &= streams - 1;
        let sts = reg::SD_BASE + reg::SD_STRIDE * index + reg::SD_STS;
        let seen = regs.r8(sts) & bit::SD_STS_RW1C;
        regs.w8(sts, seen);
        IRQ_SDSTS.fetch_or(seen, Ordering::AcqRel);
    }
    if plan.controller {
        let seen = regs.r8(reg::RIRBSTS) & (bit::RIRBSTS_RINTFL | bit::RIRBSTS_OIS);
        regs.w8(reg::RIRBSTS, seen);
        IRQ_RIRBSTS.fetch_or(seen, Ordering::AcqRel);
    }
    let _ = PENDING.fetch_update(Ordering::AcqRel, Ordering::Acquire, |p| {
        Some(logic::pending_add(p))
    });
}

/// Park for `ticks` timer ticks (`audio-hda` pulls `tick-sleep`, so this
/// is a timed park, never a yield loop: CP-81).
fn nap(ticks: u64) {
    crate::sched::tick_sleep::sleep_ticks(ticks);
}

/// One service pass: drain what the RIRB holds with no verb outstanding,
/// then decide whether the controller may interrupt again.
fn service_pass(ctrl: &mut Controller) {
    SERVICE_PASSES.fetch_add(1, Ordering::Relaxed);
    let irqs = IRQS.load(Ordering::Relaxed);
    let delta = irqs.wrapping_sub(ctrl.seen_irqs);
    ctrl.seen_irqs = irqs;

    let mut drained = 0;
    if let (Some(corb), Some(rirb)) = (ctrl.corb.clone(), ctrl.rirb.clone())
        && !ctrl.transport.invalid()
    {
        let mut bus = Bus {
            regs: ctrl.regs,
            corb: &corb,
            rirb: &rirb,
        };
        drained = logic::drain_idle(&mut bus, &mut ctrl.transport);
    }
    let answered = ctrl.transport.answered;
    #[allow(unused_mut)]
    let mut played = playback_pass(ctrl);
    #[cfg(feature = "audio-capture")]
    {
        played |= capture::pass(ctrl);
    }
    let progress = drained > 0 || answered != ctrl.seen_answered || played;
    ctrl.seen_answered = answered;
    if state() != State::Running {
        return;
    }

    match ctrl.gate.observe(delta, progress) {
        logic::ServiceVerdict::Idle => {}
        logic::ServiceVerdict::Rearm => {
            PENDING.store(0, Ordering::Release);
            IRQ_SDSTS.store(0, Ordering::Release);
            REARMS.fetch_add(1, Ordering::Relaxed);
            // The off mode (today's code) enables now. The fix defers the
            // enable until as many entries have completed as this decision
            // counted (`deferred_enable`, below; an aggregate count, so the
            // re-arm is after the last outstanding mask, eventually);
            // nothing else in this pass changes.
            #[cfg(all(
                feature = "audio-hda-rearm-on-entry",
                feature = "neo-test-audio-hda-rearm-race"
            ))]
            DEBUG_REARM_CONSUMED.store(ctrl.seen_irqs, Ordering::Release);
            #[cfg(feature = "audio-hda-rearm-on-entry")]
            ctrl.regs.w32(reg::INTCTL, ctrl.intctl);
            #[cfg(not(feature = "audio-hda-rearm-on-entry"))]
            {
                REARM_WANT.store(ctrl.seen_irqs, Ordering::Relaxed);
                REARM_ARMED.store(true, Ordering::Relaxed);
            }
        }
        logic::ServiceVerdict::Quarantine => ctrl.quarantine("irq-storm"),
    }
    #[cfg(not(feature = "audio-hda-rearm-on-entry"))]
    deferred_enable(ctrl);
}

/// The fix's one change to the service (OT-126 re-arm race; plan
/// `Plans/PLAN-2026-12-25-ot126-hda-rearm-single-gate.md`): the enable a
/// Rearm decided is written only once as many entries have completed as
/// that decision counted (`REARM_WANT`, an `IRQS` value): masked (`MASKS`,
/// published after the mask's read-back) or returned without touching the
/// controller (`UNMASKED`). It is a count, not a record of which entries:
/// a later entry's mask can stand in for an earlier one still on its way
/// (relay 1041 item 2). That earlier mask may then land after this enable,
/// but the later entry moved `IRQS`, so the next pass decides again
/// (Rearm waits for both, or Quarantine) and the controller is re-armed
/// after the last outstanding mask. Written under `CTRL`, only while
/// Running: stop and quarantine change the state under `CTRL` too, so a
/// deferred enable can never follow them. When nothing is still masking,
/// this is the base's pass and moment.
#[cfg(not(feature = "audio-hda-rearm-on-entry"))]
fn deferred_enable(ctrl: &mut Controller) {
    if !REARM_ARMED.load(Ordering::Relaxed) || state() != State::Running {
        return;
    }
    let want = REARM_WANT.load(Ordering::Relaxed);
    let done = MASKS
        .load(Ordering::Acquire)
        .wrapping_add(UNMASKED.load(Ordering::Acquire));
    if !logic::rearm_enable_due(want, done) {
        return;
    }
    REARM_ARMED.store(false, Ordering::Relaxed);
    // The race cell credits a leg only after the enable that followed its
    // handler's mask (relay 1024 item 5).
    #[cfg(feature = "neo-test-audio-hda-rearm-race")]
    DEBUG_REARM_CONSUMED.store(MASKS.load(Ordering::Acquire), Ordering::Release);
    ctrl.regs.w32(reg::INTCTL, ctrl.intctl);
}

/// Start the service thread, once, if the controller is running. Called
/// after the scheduler is up (`init` runs before it). Until then a
/// controller that interrupted stays masked, which is safe.
pub fn start_service() {
    static STARTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if state() != State::Running || STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::sched::spawn("hda-service", service_thread);
    // The microphone strip follows the state on its own thread: drawing it
    // waits for the framebuffer lock, which another writer can hold for
    // 80-130 ms on QEMU, and the service thread must never wait on that
    // (it starved capture into a lost lap; OT-126 capture cell).
    #[cfg(feature = "audio-capture")]
    crate::sched::spawn("hda-mic-strip", mic_strip_thread);
}

/// Mirror the indicator's state onto the screen, every tick, outside the
/// driver lock. Exits with the service thread's rule.
#[cfg(feature = "audio-capture")]
extern "C" fn mic_strip_thread() -> ! {
    loop {
        nap(SERVICE_TICKS);
        let _ = super::indicator::sync();
        if matches!(state(), State::Quarantined | State::Stopped) {
            crate::sched::exit();
        }
    }
}

/// neo-test only: how long the last service loop's parts took, in TSC
/// cycles (nap, lock wait, pass, the rest of the loop), printed when a lap
/// is lost, so a late pass names what made it late.
#[cfg(feature = "neo-test")]
pub(crate) static LOOP_TSC: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
#[cfg(feature = "neo-test")]
fn tsc() -> u64 {
    // SAFETY: RDTSC has no side effects.
    unsafe { core::arch::x86_64::_rdtsc() }
}
#[cfg(feature = "neo-test")]
pub(crate) fn loop_timing() -> [u64; 4] {
    core::array::from_fn(|i| LOOP_TSC[i].load(Ordering::Relaxed))
}

extern "C" fn service_thread() -> ! {
    loop {
        #[cfg(feature = "neo-test")]
        let t0 = tsc();
        nap(SERVICE_TICKS);
        #[cfg(feature = "neo-test")]
        let t1 = tsc();
        // The recovery cell's missed-service injection: one long nap, as a
        // starved service thread would take.
        #[cfg(any(
            feature = "neo-test-audio-hda-recovery",
            feature = "neo-test-audio-hda-revoke"
        ))]
        {
            let stall = DEBUG_STALL_TICKS.swap(0, Ordering::AcqRel);
            if stall != 0 {
                nap(stall);
            }
        }
        // The revoke cell's race leg holds the driver lock inside a publish
        // window for as long as the test chooses; the service stays off the
        // lock meanwhile (it would wait with interrupts off, and on the
        // timer CPU that would stop the ticks the leg's own waits use).
        #[cfg(feature = "neo-test")]
        if DEBUG_PAUSE.load(Ordering::Acquire) {
            DEBUG_PAUSED.store(true, Ordering::Release);
            continue;
        }
        let mut guard = CTRL.lock();
        #[cfg(feature = "neo-test")]
        let t2 = tsc();
        if let Some(ctrl) = guard.as_mut()
            && state() == State::Running
        {
            service_pass(ctrl);
        }
        drop(guard);
        #[cfg(feature = "neo-test")]
        let t3 = tsc();
        #[cfg(feature = "neo-test")]
        {
            let t4 = tsc();
            for (i, d) in [t1 - t0, t2 - t1, t3 - t2, t4 - t3].into_iter().enumerate() {
                LOOP_TSC[i].store(d, Ordering::Relaxed);
            }
        }
        if matches!(state(), State::Quarantined | State::Stopped) {
            crate::sched::exit();
        }
    }
}

// --- stop ----------------------------------------------------------------------------------

/// Stop the controller. If MSI Enable read back clear and every engine read
/// back stopped, the spans are released and the result is `Stopped`; if not,
/// the controller is quarantined and keeps them.
#[allow(dead_code)] // the stop path: gate-consumed until a later rung calls it
pub fn stop() -> State {
    let mut guard = CTRL.lock();
    let Some(ctrl) = guard.as_mut() else {
        return state();
    };
    if state() != State::Running {
        return state();
    }
    let stopped = ctrl.stop_engines();
    ctrl.fail_stream();
    #[cfg(feature = "audio-capture")]
    capture::controller_stopped(ctrl, stopped);
    if stopped {
        MMIO.store(0, Ordering::Release);
        #[cfg(feature = "audio-capture")]
        {
            ctrl.cap_bdl = None;
            ctrl.cap_pcm = None;
        }
        ctrl.corb = None;
        ctrl.rirb = None;
        ctrl.bdl = None;
        ctrl.pcm = None;
        set_state(State::Stopped);
        serial_println!(
            "audio-hda: stopped bus_master={} pages_held=0",
            bus_master_set(ctrl.dev)
        );
    } else {
        ctrl.quarantine("stop-incomplete");
    }
    state()
}

// --- playback (rung 1B) ---------------------------------------------------------------------

/// The playback route and its one stream slot.
struct Playback {
    cad: u8,
    afg: u8,
    widgets: Vec<codec::Widget>,
    afg_amp_out: u32,
    afg_amp_in: u32,
    /// The speaker and headphone routes the codec offers.
    routes: codec::Routes,
    /// The one playing now, and its amps.
    out: codec::Output,
    route: codec::Route,
    amps: Vec<(u8, bool, u8, u8)>,
    /// The headphone jack, when the codec reports presence on it.
    jack: Option<codec::Jack>,
    jack_tick: u64,
    /// The first output stream descriptor: its register offset and index.
    sd: usize,
    sd_index: u8,
    slot: Option<Slot>,
}

/// The one open stream (design §3.1: one active playback stream).
struct Slot {
    obj: Arc<AudioStream>,
    queue: abi::Queue,
    staging: alloc::boxed::Box<abi::ByteRing<{ abi::STAGING_BYTES }>>,
    last_tick: u64,
    /// The lap-lost branch fired on this stream (relay 856: the bring-up
    /// retries a repeat only when this is behind its refused START).
    lap_lost: bool,
}

/// STARTs refused on a stream whose lap-lost branch had fired.
static LAP_LOST_REFUSED: AtomicU64 = AtomicU64::new(0);
static STREAM_STARTS: AtomicU64 = AtomicU64::new(0);
static STREAM_STOPS: AtomicU64 = AtomicU64::new(0);
static TEARDOWNS: AtomicU64 = AtomicU64::new(0);
static PERIODS_PLAYED: AtomicU64 = AtomicU64::new(0);
static LAPS_LOST: AtomicU64 = AtomicU64::new(0);
/// Playback streams stopped as XRUN (a drain's end, an underrun or a lost
/// lap): every START after the first of a stream follows one.
static PLAY_XRUNS: AtomicU64 = AtomicU64::new(0);
/// Test-only fault, the bring-up retry's control: the next `n` playback
/// streams each lose one lap, once some frames have played.
#[cfg(feature = "neo-test")]
static DEBUG_LOSE_LAPS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "neo-test")]
static DEBUG_LAST_LOST_GEN: AtomicU64 = AtomicU64::new(0);

static READBACK_MISMATCHES: AtomicU64 = AtomicU64::new(0);
static EAPD_UNCONFIRMED: AtomicU64 = AtomicU64::new(0);

/// The codec command path for `codec_logic`'s transitions: this
/// controller's `verb`, with its one recovery and its quarantine on failure.
struct Io<'a>(&'a mut Controller);

impl codec::CodecIo for Io<'_> {
    fn verb(&mut self, word: u32) -> Result<u32, ()> {
        self.0.verb(word).map_err(|_| ())
    }
}

fn report_mismatch(e: &codec::Expect, got: u32) {
    serial_println!(
        "audio-hda: readback {} nid={:#04x} got={:#x} want={:#x} mask={:#x}",
        e.what,
        e.nid,
        got,
        e.value,
        e.mask
    );
}
static ROUTE_SWITCHES: AtomicU64 = AtomicU64::new(0);

/// Write the four playback descriptors into the list. Each period starts on
/// a 128-byte boundary (1,920 = 15 x 128) inside the fenced span.
fn write_playback_bdl(bdl: &DmaBuffer, pcm: FencedDmaAddr, ok64: bool) -> bool {
    let base = pcm.phys();
    let buffers: Vec<(u64, u32)> = (0..PERIODS)
        .map(|i| (base + (i as u64) * PERIOD_BYTES as u64, PERIOD_BYTES))
        .collect();
    let Ok(geometry) = logic::bdl_geometry(&buffers, 4, ok64) else {
        return false;
    };
    if geometry.cbl as usize != PCM_BYTES || geometry.lvi as usize != PERIODS - 1 {
        return false;
    }
    for (i, &(addr, len)) in buffers.iter().enumerate() {
        let entry = logic::bdl_entry_bytes(addr, len, true);
        // SAFETY: the list span is owned by this driver, HHDM-mapped, and
        // four 16-byte entries fit its page; the controller is not running
        // any stream yet.
        unsafe { core::ptr::copy_nonoverlapping(entry.as_ptr(), bdl.as_mut_ptr().add(i * 16), 16) };
    }
    fence(Ordering::Release);
    true
}

impl Controller {
    fn get_param(&mut self, cad: u8, nid: u8, param: u8) -> Result<u32, &'static str> {
        let word = logic::verb12(cad, nid, logic::VERB_GET_PARAMETER, param).ok_or("bad-field")?;
        self.verb(word).map_err(|_| "verb-failed")
    }

    fn send_all(&mut self, words: &[u32]) -> Result<(), &'static str> {
        for &w in words {
            self.verb(w).map_err(|_| "verb-failed")?;
        }
        Ok(())
    }

    /// Read the first audio function group's widgets, choose the route and
    /// configure it muted, on stream tag 1 at 48 kHz/16-bit/stereo.
    fn discover_route(&mut self) -> Result<Playback, &'static str> {
        let Some((cad, afg)) = self
            .codecs
            .iter()
            .find_map(|c| c.audio_fg.map(|fg| (c.cad, fg)))
        else {
            return Err("no-audio-function-group");
        };
        let afg_pcm = self.get_param(cad, afg, codec::param::PCM)?;
        let afg_amp_out = self.get_param(cad, afg, codec::param::AMP_OUT_CAP)?;
        let afg_amp_in = self.get_param(cad, afg, codec::param::AMP_IN_CAP)?;
        let nodes = self.get_param(cad, afg, logic::PARAM_SUB_NODE_COUNT)?;
        let (start, count) = logic::sub_nodes(nodes).ok_or("malformed-node-count")?;
        let mut widgets = Vec::new();
        for i in 0..count {
            let Some(nid) = start.checked_add(i).filter(|&n| n <= logic::MAX_NID) else {
                break;
            };
            let caps = self.get_param(cad, nid, codec::param::AUDIO_WIDGET_CAP)?;
            let kind = codec::WidgetType::decode(caps);
            let mut w = codec::Widget {
                nid,
                caps,
                pin_caps: 0,
                config: 0,
                pcm: 0,
                amp_out: 0,
                amp_in: 0,
                conn: Vec::new(),
            };
            if kind == codec::WidgetType::Pin {
                w.pin_caps = self.get_param(cad, nid, codec::param::PIN_CAP)?;
                let word = logic::verb12(cad, nid, codec::verb::GET_CONFIG_DEFAULT, 0)
                    .ok_or("bad-field")?;
                w.config = self.verb(word).map_err(|_| "verb-failed")?;
            }
            // Rung 3: an ADC's own PCM word too (capture formats).
            let converter = kind == codec::WidgetType::AudioOut
                || (cfg!(feature = "audio-capture") && kind == codec::WidgetType::AudioIn);
            if converter && caps & codec::wcap::FORMAT_OVERRIDE != 0 {
                w.pcm = self.get_param(cad, nid, codec::param::PCM)?;
            }
            if caps & codec::wcap::AMP_OVERRIDE != 0 {
                w.amp_out = self.get_param(cad, nid, codec::param::AMP_OUT_CAP)?;
                w.amp_in = self.get_param(cad, nid, codec::param::AMP_IN_CAP)?;
            }
            if caps & codec::wcap::CONN_LIST != 0 {
                let len = self.get_param(cad, nid, codec::param::CONN_LIST_LEN)?;
                let (long, n) = codec::conn_list_len(len);
                if !long && (n as usize) <= codec::MAX_CONNECTIONS {
                    let mut responses = Vec::new();
                    for index in (0..n).step_by(4) {
                        let word = logic::verb12(cad, nid, codec::verb::GET_CONNECTION_LIST, index)
                            .ok_or("bad-field")?;
                        responses.push(self.verb(word).map_err(|_| "verb-failed")?);
                    }
                    // A list that doesn't decode leaves the widget unconnected.
                    w.conn = codec::expand_conn_list(len, &responses).unwrap_or_default();
                }
            }
            widgets.push(w);
        }
        let vendor = self
            .codecs
            .iter()
            .find(|c| c.cad == cad)
            .map_or(0, |c| c.vendor);
        let ssid_word =
            logic::verb12(cad, afg, codec::verb::GET_SUBSYSTEM_ID, 0).ok_or("bad-field")?;
        let ssid = self.verb(ssid_word).map_err(|_| "verb-failed")?;
        serial_println!(
            "audio-hda: codec cad={} {:08x} ssid={:04x}:{:04x} afg={:#04x} widgets={}",
            cad,
            vendor,
            ssid >> 16,
            ssid & 0xffff,
            afg,
            widgets.len()
        );
        print_inventory(&widgets);
        let routes = codec::find_routes(&widgets, afg_pcm).map_err(|e| match e {
            codec::RouteError::NoOutputPin => "no-output-pin",
            codec::RouteError::NoDac => "no-dac",
        })?;
        if codec::CX20751_2.contains(&vendor)
            && let Err(what) = codec::cx20751_2_shape(&widgets, &routes)
        {
            serial_println!("audio-hda: graph differs from CX20751/2 profile: {}", what);
        }
        let mut jack = None;
        if routes.hp_detect
            && let Some(hp) = routes.headphone.as_ref()
        {
            let sense = self.pin_sense(cad, hp.pin)?;
            jack = Some(codec::Jack::new(sense & codec::PIN_SENSE_PRESENT != 0));
            serial_println!(
                "audio-hda: jack pin={:#04x} sense={:#010x} hp={}",
                hp.pin,
                sense,
                if sense & codec::PIN_SENSE_PRESENT != 0 {
                    "in"
                } else {
                    "out"
                }
            );
        } else {
            serial_println!("audio-hda: jack no-detect");
        }
        let (out, route) = routes.active(jack.is_some_and(|j| j.present()));
        let route = route.clone();
        let amps = codec::route_amps(&widgets, &route, afg_amp_out, afg_amp_in, START_ATTENUATION);
        // The other route's pin stops driving before this one is set up.
        let other = match out {
            codec::Output::Speaker => routes.headphone.as_ref(),
            codec::Output::Headphone => routes.speaker.as_ref(),
        };
        if let Some(o) = other.filter(|o| o.pin != route.pin) {
            let words = codec::deselect_verbs(cad, o, route.dac).ok_or("bad-field")?;
            self.send_all(&words)?;
        }
        let words =
            codec::setup_verbs(cad, afg, &widgets, &route, &amps, STREAM_FORMAT, STREAM_TAG)
                .ok_or("bad-field")?;
        self.send_all(&words)?;
        let checks = codec::expectations(cad, afg, &widgets, &route, &amps, setting(true, false))
            .ok_or("bad-field")?;
        // A readback whose transport failed quarantined the controller:
        // discovery fails with it (Janus, relay 557 F1).
        self.readbacks(&checks).map_err(|_| "readback-transport")?;
        if state() == State::Quarantined {
            return Err("quarantined");
        }
        print_routes(&routes, out, &amps);
        let sd_index = self.gcap.output_index(0).ok_or("no-output-stream")?;
        let sd = self
            .gcap
            .stream_offset(sd_index)
            .ok_or("no-output-stream")?;
        Ok(Playback {
            cad,
            afg,
            widgets,
            afg_amp_out,
            afg_amp_in,
            routes,
            out,
            route,
            amps,
            jack,
            jack_tick: 0,
            sd,
            sd_index,
            slot: None,
        })
    }

    /// The pin's GetPinSense response.
    fn pin_sense(&mut self, cad: u8, pin: u8) -> Result<u32, &'static str> {
        let word = logic::verb12(cad, pin, codec::verb::GET_PIN_SENSE, 0).ok_or("bad-field")?;
        self.verb(word).map_err(|_| "verb-failed")
    }

    /// Send each readback and compare. A mismatch prints the node, what was
    /// read and what was expected, and is counted (a diagnostic). A command
    /// that got no answer is `Err`: the transport failed and the controller
    /// is quarantined (Janus, relay 557 F1).
    fn readbacks(&mut self, checks: &[codec::Expect]) -> Result<u64, codec::RouteFail> {
        let bad = codec::run_checks(&mut Io(self), checks, &mut report_mismatch)?;
        READBACK_MISMATCHES.fetch_add(bad as u64, Ordering::Relaxed);
        Ok(bad as u64)
    }

    /// Note that `route`'s pin may have its amplifier on (before turning it
    /// on), so stop and quarantine can turn it off.
    fn track_eapd(&mut self, cad: u8, route: &codec::Route) {
        if !route.pin_eapd || self.eapd_on.contains(&Some((cad, route.pin))) {
            return;
        }
        if let Some(slot) = self.eapd_on.iter_mut().find(|s| s.is_none()) {
            *slot = Some((cad, route.pin));
        }
    }

    /// `route`'s amplifier was turned off and the codec answered.
    fn untrack_eapd(&mut self, cad: u8, route: &codec::Route) {
        for slot in self.eapd_on.iter_mut() {
            if *slot == Some((cad, route.pin)) {
                *slot = None;
            }
        }
    }

    /// Turn off every amplifier that may be on, straight over the command
    /// rings (no recovery: this runs on the way to a stop or quarantine). A
    /// pin whose off can't be confirmed (the transport is gone) is printed
    /// and counted: stopping DMA does not turn an amplifier off, so that is
    /// reported, never assumed.
    fn eapd_off_all(&mut self) {
        let (Some(corb), Some(rirb)) = (self.corb.clone(), self.rirb.clone()) else {
            return;
        };
        for i in 0..self.eapd_on.len() {
            let Some((cad, pin)) = self.eapd_on[i] else {
                continue;
            };
            let mut bus = Bus {
                regs: self.regs,
                corb: &corb,
                rirb: &rirb,
            };
            let ok = logic::verb12(cad, pin, codec::verb::SET_EAPD, 0)
                .is_some_and(|w| logic::send_verb(&mut bus, &mut self.transport, w).is_ok());
            if ok {
                self.eapd_on[i] = None;
            } else {
                EAPD_UNCONFIRMED.fetch_add(1, Ordering::Relaxed);
                serial_println!(
                    "audio-hda: eapd-off not confirmed cad={} pin={:#04x} (the command transport is gone)",
                    cad,
                    pin
                );
            }
        }
    }

    /// Move playback to the other route (the jack changed), as
    /// `codec::switch_route`'s three checked phases. Only a switch that
    /// completed is recorded; any failure keeps the old route recorded,
    /// marks both amplifiers as possibly on, and quarantines (fail closed:
    /// the stream fails, both amplifiers are turned off) (Janus, relay 557
    /// F5).
    fn switch_route(&mut self, play: &mut Playback, to: codec::Output) {
        let Some(next) = play.routes.get(to).cloned() else {
            return;
        };
        if to == play.out {
            return;
        }
        let running = play
            .slot
            .as_ref()
            .is_some_and(|s| s.queue.hardware_running());
        let cad = play.cad;
        let next_amps = codec::route_amps(
            &play.widgets,
            &next,
            play.afg_amp_out,
            play.afg_amp_in,
            START_ATTENUATION,
        );
        self.track_eapd(cad, &next);
        let result = codec::switch_route(
            &mut Io(self),
            cad,
            play.afg,
            &play.widgets,
            (&play.route, &play.amps),
            (&next, &next_amps),
            STREAM_FORMAT,
            STREAM_TAG,
            running,
            &mut report_mismatch,
        );
        ROUTE_SWITCHES.fetch_add(1, Ordering::Relaxed);
        serial_println!(
            "audio-hda: route switch to={} pin={:#04x} dac={:#04x} running={} result={:?}",
            output_label(to),
            next.pin,
            next.dac,
            running,
            result
        );
        match result {
            Ok(bad) if state() == State::Running => {
                READBACK_MISMATCHES.fetch_add(bad as u64, Ordering::Relaxed);
                self.untrack_eapd(cad, &play.route);
                if !running {
                    self.untrack_eapd(cad, &next);
                }
                play.out = to;
                play.route = next;
                play.amps = next_amps;
            }
            _ => {
                self.track_eapd(cad, &play.route.clone());
                self.quarantine("route-switch-failed");
            }
        }
    }

    /// Program the output descriptor (stopped) with the fenced list. The
    /// list's whole span (every entry the controller will fetch, not just
    /// its base) is fenced again here, and only that fenced address reaches
    /// the controller (Depak #157 note 1).
    fn program_stream(&mut self, play: &Playback, bdl: FencedDmaAddr) -> Result<(), Stage> {
        let geometry = logic::BdlGeometry {
            cbl: PCM_BYTES as u32,
            lvi: (PERIODS - 1) as u16,
        };
        let list_bytes = (geometry.lvi as u64 + 1) * 16;
        let Ok(whole) = dma_arena::fence(bdl.phys(), list_bytes) else {
            return Err(Stage::StreamSetupInvalid);
        };
        let setup = logic::StreamSetup {
            tag: STREAM_TAG,
            format: STREAM_FORMAT,
            geometry,
            bdl_base: whole.phys(),
        };
        logic::stream_program(&mut RegsOnly(self.regs), play.sd, setup, self.gcap.ok64)
    }

    /// Fill one ring period: `frames` staged frames, then silence.
    fn fill_period(&self, slot: &mut Slot, refill: abi::Refill) {
        let Some(pcm) = self.pcm.as_ref() else {
            return;
        };
        let mut period = [0u8; PERIOD_BYTES as usize];
        let want = refill.frames as usize * 4;
        let got = slot.staging.pop_into(&mut period[..want]);
        debug_assert_eq!(got, want);
        let off = refill.period * PERIOD_BYTES as usize;
        // SAFETY: the PCM span is owned by this driver, HHDM-mapped, and
        // `off + 1920` is inside its 7,680 bytes. The controller is not
        // fetching this period: it was just completed, or the stream is
        // stopped.
        unsafe {
            core::ptr::copy_nonoverlapping(
                period.as_ptr(),
                pcm.as_mut_ptr().add(off),
                PERIOD_BYTES as usize,
            )
        };
        // The samples are in memory before the controller can reach them.
        fence(Ordering::Release);
    }

    fn mute(&mut self, play: &Playback, mute: bool) -> bool {
        match codec::amp_verbs(play.cad, &play.amps, mute) {
            Some(words) => self.send_all(&words).is_ok(),
            None => false,
        }
    }

    /// Open the route and set RUN. False, with RUN never written, if a verb
    /// failed or the controller is no longer running.
    fn hw_start(&mut self, play: &Playback) -> bool {
        let regs = self.regs;
        regs.w8(play.sd + reg::SD_STS, bit::SD_STS_RW1C);
        IRQ_SDSTS.store(0, Ordering::Release);
        self.intctl |= 1 << play.sd_index;
        if self.irq_mode == IrqMode::Msi {
            regs.w32(reg::INTCTL, self.intctl);
        }
        // EAPD before the amps open, so the external amplifier is powered
        // when the signal arrives; then the readbacks. Any failure closes
        // the route again (amps muted, EAPD off) and RUN is never written
        // (Janus, relay 557 F1, F2).
        self.track_eapd(play.cad, &play.route);
        #[allow(unused_mut)]
        let mut opened = codec::start_route(
            &mut Io(self),
            play.cad,
            play.afg,
            &play.widgets,
            &play.route,
            &play.amps,
            setting(false, true),
            &mut report_mismatch,
        );
        #[cfg(feature = "neo-test-audio-hda-revoke")]
        if DEBUG_FAIL_UNMUTE.swap(false, Ordering::AcqRel) {
            codec::close_route(&mut Io(self), play.cad, &play.route, &play.amps);
            opened = Err(codec::RouteFail::Transport);
        }
        match opened {
            Ok(bad) => {
                READBACK_MISMATCHES.fetch_add(bad as u64, Ordering::Relaxed);
            }
            Err(_) => {
                self.intctl &= !(1 << play.sd_index);
                return false;
            }
        }
        // Last check before RUN: nothing above quarantined the controller.
        if state() != State::Running {
            self.intctl &= !(1 << play.sd_index);
            return false;
        }
        regs.w8(
            play.sd + reg::SD_CTL0,
            bit::SD_CTL_RUN | bit::SD_CTL_IOCE | bit::SD_CTL_FEIE | bit::SD_CTL_DEIE,
        );
        STREAM_STARTS.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Stop the converter's stream and mute the route. False if the stream
    /// did not read back stopped.
    fn hw_stop(&mut self, play: &Playback) -> bool {
        #[allow(unused_mut)]
        let mut stopped = logic::stream_stop(&mut RegsOnly(self.regs), play.sd);
        // The recovery cell's last leg: a stream that won't stop.
        #[cfg(feature = "neo-test-audio-hda-recovery")]
        if DEBUG_STUCK_STREAM.load(Ordering::Acquire) {
            stopped = false;
        }
        // The revoke cell (Dexter F2): when RUN read back clear, and a
        // stalled mute verb after it (the mute isn't DMA, so it sits
        // outside the 100 ms bound).
        #[cfg(feature = "neo-test-audio-hda-revoke")]
        {
            if stopped {
                RUN_CLEAR_TICK.store(
                    crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed),
                    Ordering::Release,
                );
            }
            let stall = DEBUG_STALL_MUTE_MS.load(Ordering::Acquire);
            if stall != 0 {
                udelay(stall * 1_000);
            }
        }
        self.intctl &= !(1 << play.sd_index);
        // Amps muted, then EAPD off; a confirmed off untracks the pin.
        if codec::close_route(&mut Io(self), play.cad, &play.route, &play.amps) {
            self.untrack_eapd(play.cad, &play.route);
        }
        STREAM_STOPS.fetch_add(1, Ordering::Relaxed);
        stopped
    }

    /// Stop and forget the slot: staging and the ring are cleared. A stream
    /// that won't stop quarantines the controller (its spans are kept).
    fn teardown(&mut self, play: &mut Playback) {
        let Some(mut slot) = play.slot.take() else {
            return;
        };
        let stopped = self.hw_stop(play);
        slot.staging.clear();
        if let Some(pcm) = self.pcm.as_ref() {
            // SAFETY: as in `fill_period`; the stream is stopped.
            unsafe { core::ptr::write_bytes(pcm.as_mut_ptr(), 0, PCM_BYTES) };
        }
        TEARDOWNS.fetch_add(1, Ordering::Relaxed);
        serial_println!(
            "audio-hda: stream gen={} closed stopped={} completed={}",
            slot.obj.generation(),
            stopped,
            slot.queue.query(abi::QUERY_COMPLETED_FRAMES).unwrap_or(0)
        );
        if !stopped {
            // The ring may still be reachable: keep every span.
            self.quarantine("stream-stop-timeout");
        }
    }

    /// The controller stopped or was quarantined: the open stream fails.
    fn fail_stream(&mut self) {
        if let Some(slot) = self.play.as_mut().and_then(|p| p.slot.as_mut()) {
            slot.queue.fail();
            slot.staging.clear();
        }
    }
}

/// Put the playback slot back after it was taken out for a call or a
/// service pass. If the controller stopped or was quarantined meanwhile
/// (`quarantine`'s own `fail_stream` couldn't see the slot then), the
/// stream fails here: it reads FAILED, never RUNNING or STOPPED (Chad,
/// relay 550 item 4).
fn restore(ctrl: &mut Controller, mut play: Playback) {
    if state() != State::Running
        && let Some(slot) = play.slot.as_mut()
    {
        slot.queue.fail();
        slot.staging.clear();
    }
    if ctrl.play.is_none() {
        ctrl.play = Some(play);
    }
}

/// Stop the stream's converter; if RUN doesn't read back clear, the
/// stream fails and the controller is quarantined (its spans are kept).
fn stop_or_quarantine(ctrl: &mut Controller, play: &mut Playback) -> bool {
    if ctrl.hw_stop(play) {
        return true;
    }
    if let Some(slot) = play.slot.as_mut() {
        slot.queue.fail();
        slot.staging.clear();
    }
    ctrl.quarantine("stream-stop-timeout");
    false
}

/// The service's playback step. Returns whether the stream made progress.
fn playback_pass(ctrl: &mut Controller) -> bool {
    let Some(mut play) = ctrl.play.take() else {
        return false;
    };
    jack_step(ctrl, &mut play);
    let progress = playback_step(ctrl, &mut play);
    restore(ctrl, play);
    progress
}

/// Read the headphone jack every `JACK_TICKS`; a confirmed change moves
/// playback to the other route.
fn jack_step(ctrl: &mut Controller, play: &mut Playback) {
    let Some(pin) = play.routes.headphone.as_ref().map(|r| r.pin) else {
        return;
    };
    if play.jack.is_none() {
        return;
    }
    let now = crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
    if now.wrapping_sub(play.jack_tick) < JACK_TICKS {
        return;
    }
    play.jack_tick = now;
    let Ok(sense) = ctrl.pin_sense(play.cad, pin) else {
        return;
    };
    let Some(present) = play
        .jack
        .as_mut()
        .and_then(|j| j.sample(sense & codec::PIN_SENSE_PRESENT != 0))
    else {
        return;
    };
    serial_println!(
        "audio-hda: jack pin={:#04x} sense={:#010x} hp={}",
        pin,
        sense,
        if present { "in" } else { "out" }
    );
    let (to, _) = play.routes.active(present);
    ctrl.switch_route(play, to);
}

fn playback_step(ctrl: &mut Controller, play: &mut Playback) -> bool {
    let Some(slot) = play.slot.as_ref() else {
        return false;
    };
    if !slot.obj.alive() {
        #[cfg(feature = "neo-test-audio-hda-revoke")]
        REVOKE_SEEN_TICK.store(
            crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed),
            Ordering::Release,
        );
        ctrl.teardown(play);
        return true;
    }
    let sdsts = IRQ_SDSTS.swap(0, Ordering::AcqRel) | ctrl.regs.r8(play.sd + reg::SD_STS);
    if sdsts & bit::SD_STS_DESE != 0 {
        // The controller could not fetch a descriptor: never guess.
        ctrl.quarantine("stream-descriptor-error");
        return false;
    }
    let Some(slot) = play.slot.as_mut() else {
        return false;
    };
    if sdsts & bit::SD_STS_FIFOE != 0 {
        slot.queue.note_overrun();
    }
    if !slot.queue.hardware_running() {
        return false;
    }
    let now = crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
    let elapsed = now.wrapping_sub(slot.last_tick);
    slot.last_tick = now;
    #[cfg(feature = "neo-test")]
    let forced = slot.queue.query(abi::QUERY_COMPLETED_FRAMES).unwrap_or(0) > 0
        && DEBUG_LAST_LOST_GEN.load(Ordering::Acquire) != slot.obj.generation()
        && DEBUG_LOSE_LAPS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok();
    #[cfg(feature = "neo-test")]
    if forced {
        DEBUG_LAST_LOST_GEN.store(slot.obj.generation(), Ordering::Release);
    }
    #[cfg(not(feature = "neo-test"))]
    let forced = false;
    if elapsed >= LAP_TICKS || forced {
        // PM ruling on the capture cell: the case names itself.
        serial_println!(
            "audio-hda: playback lap lost (service {} ticks late{}); the ring's frames are dropped",
            elapsed,
            if forced { ", injected" } else { "" }
        );
        slot.queue.lap_lost();
        slot.lap_lost = true;
        LAPS_LOST.fetch_add(1, Ordering::Relaxed);
        PLAY_XRUNS.fetch_add(1, Ordering::Relaxed);
        stop_or_quarantine(ctrl, play);
        return true;
    }
    let lpib = ctrl.regs.r32(play.sd + reg::SD_LPIB);
    let current = ((lpib / PERIOD_BYTES) as usize).min(PERIODS - 1);
    let mut done = (current + PERIODS - slot.queue.next_period()) % PERIODS;
    let mut played = false;
    while done > 0 {
        done -= 1;
        let Some(slot) = play.slot.as_mut() else {
            break;
        };
        match slot.queue.period_done() {
            Some(abi::Step::Refill(r)) => {
                ctrl.fill_period(slot, r);
                PERIODS_PLAYED.fetch_add(1, Ordering::Relaxed);
                played = true;
            }
            Some(abi::Step::StopUnderrun) => {
                PERIODS_PLAYED.fetch_add(1, Ordering::Relaxed);
                PLAY_XRUNS.fetch_add(1, Ordering::Relaxed);
                stop_or_quarantine(ctrl, play);
                return true;
            }
            None => break,
        }
    }
    played
}

/// The bring-up retry's control: the next `n` running playback passes
/// count as lost laps.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_lose_laps(n: u32) {
    DEBUG_LOSE_LAPS.store(n, Ordering::Release);
}

/// Why a stream call failed, before it becomes an errno.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum CallError {
    /// No controller running, or no playback route: ENODEV.
    NoDevice,
    /// Another stream is open: EBUSY.
    Busy,
    /// This stream's authority ended (closed or revoked): EBADF.
    Gone,
    Abi(abi::AbiError),
}

fn with_slot<R>(
    obj: &AudioStream,
    f: impl FnOnce(&mut Controller, &mut Playback) -> Result<R, CallError>,
) -> Result<R, CallError> {
    let mut guard = CTRL.lock();
    let ctrl = guard.as_mut().ok_or(CallError::NoDevice)?;
    let mut play = ctrl.play.take().ok_or(CallError::NoDevice)?;
    let result = match play.slot.as_ref() {
        Some(slot) if core::ptr::eq(Arc::as_ptr(&slot.obj), obj) && obj.alive() => {
            if state() == State::Running {
                f(ctrl, &mut play)
            } else {
                // The controller stopped under the stream: it reads FAILED.
                Err(CallError::NoDevice)
            }
        }
        _ => Err(CallError::Gone),
    };
    restore(ctrl, play);
    result
}

/// Open the one playback stream for a validated configuration. The caller
/// installs the handle; if that fails it calls [`abandon`].
pub fn open(cfg: abi::Config) -> Result<Arc<AudioStream>, CallError> {
    let mut guard = CTRL.lock();
    let ctrl = guard.as_mut().ok_or(CallError::NoDevice)?;
    if state() != State::Running {
        return Err(CallError::NoDevice);
    }
    let mut play = ctrl.play.take().ok_or(CallError::NoDevice)?;
    let result = (|| {
        if let Some(slot) = play.slot.as_ref() {
            if slot.obj.alive() {
                return Err(CallError::Busy);
            }
            // Dead but not yet torn down by the service: do it now.
            ctrl.teardown(&mut play);
            if state() != State::Running {
                return Err(CallError::NoDevice);
            }
        }
        ctrl.program_stream(&play, ctrl.bdl_addr)
            .map_err(|_| CallError::NoDevice)?;
        let obj = Arc::new(AudioStream::new());
        play.slot = Some(Slot {
            obj: obj.clone(),
            queue: abi::Queue::new(cfg),
            staging: alloc::boxed::Box::new(abi::ByteRing::new()),
            last_tick: 0,
            lap_lost: false,
        });
        serial_println!("audio-hda: stream gen={} opened", obj.generation());
        Ok(obj)
    })();
    restore(ctrl, play);
    result
}

/// The handle never made it into a table: end the stream now.
pub fn abandon(obj: &AudioStream) {
    #[cfg(feature = "audio-capture")]
    if obj.is_capture() {
        return capture::abandon(obj);
    }
    obj.kill();
    let mut guard = CTRL.lock();
    if let Some(ctrl) = guard.as_mut()
        && let Some(mut play) = ctrl.play.take()
    {
        if play
            .slot
            .as_ref()
            .is_some_and(|s| core::ptr::eq(Arc::as_ptr(&s.obj), obj))
        {
            ctrl.teardown(&mut play);
        }
        restore(ctrl, play);
    }
}

/// Publish `pcm` (whole frames, at most one period, already copied out of
/// the caller's memory) into the stream's staging. Returns frames taken.
pub fn write(obj: &AudioStream, pcm: &[u8]) -> Result<u32, CallError> {
    if obj.is_capture() {
        return Err(CallError::Abi(abi::AbiError::WrongDirection));
    }
    with_slot(obj, |_ctrl, play| {
        let slot = play.slot.as_mut().ok_or(CallError::Gone)?;
        let frames = (pcm.len() / 4) as u32;
        let free = slot.queue.free_frames();
        if frames == 0 {
            return Ok(0);
        }
        if free == 0 {
            return Err(CallError::Abi(abi::AbiError::Again));
        }
        let n = frames.min(free);
        let bytes = &pcm[..n as usize * 4];
        let queue = &mut slot.queue;
        let staging = &mut slot.staging;
        // Revalidated inside the publish window: a revoke that returned
        // first wins, and one that starts now waits for this copy.
        obj.publish(|| {
            let pushed = staging.push(bytes);
            debug_assert_eq!(pushed, bytes.len());
            queue.commit_write(n);
        })
        .ok_or(CallError::Gone)?;
        Ok(n)
    })
}

/// START or STOP.
pub fn control(obj: &AudioStream, action: u64) -> Result<(), CallError> {
    #[cfg(feature = "audio-capture")]
    if obj.is_capture() {
        return capture::control(obj, action);
    }
    abi::control_action(action).map_err(CallError::Abi)?;
    with_slot(obj, |ctrl, play| {
        let slot = play.slot.as_mut().ok_or(CallError::Gone)?;
        if action == abi::ACTION_START {
            let plan = match slot.queue.start() {
                Ok(plan) => plan,
                Err(e) => {
                    if slot.lap_lost {
                        LAP_LOST_REFUSED.fetch_add(1, Ordering::Relaxed);
                    }
                    return Err(CallError::Abi(e));
                }
            };
            let Some(plan) = plan else {
                return Ok(());
            };
            for r in plan {
                ctrl.fill_period(slot, r);
            }
            // The descriptor was reset at open or by the last stop.
            if ctrl.program_stream(play, ctrl.bdl_addr).is_err() {
                if let Some(slot) = play.slot.as_mut() {
                    slot.queue.fail();
                }
                return Err(CallError::NoDevice);
            }
            if !ctrl.hw_start(play) {
                // The route didn't open (a verb failed, or the controller
                // was quarantined by it): RUN was never written.
                if let Some(slot) = play.slot.as_mut() {
                    slot.queue.fail();
                    slot.staging.clear();
                }
                if state() == State::Running {
                    ctrl.quarantine("stream-start-failed");
                }
                return Err(CallError::NoDevice);
            }
            // The lap clock starts at RUN (as capture's): programming and the
            // route's verbs, which wait for their responses, come before it
            // and can't let the ring lap.
            if let Some(slot) = play.slot.as_mut() {
                slot.last_tick = crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
            }
        } else {
            slot.queue.stop();
            slot.staging.clear();
            if !stop_or_quarantine(ctrl, play) {
                return Err(CallError::NoDevice);
            }
        }
        Ok(())
    })
}

/// `audio_query`.
pub fn query(obj: &AudioStream, selector: u64) -> Result<u64, CallError> {
    #[cfg(feature = "audio-capture")]
    if obj.is_capture() {
        return capture::query(obj, selector);
    }
    let mut guard = CTRL.lock();
    let ctrl = guard.as_mut().ok_or(CallError::NoDevice)?;
    let slot = ctrl
        .play
        .as_ref()
        .and_then(|p| p.slot.as_ref())
        .filter(|s| core::ptr::eq(Arc::as_ptr(&s.obj), obj) && obj.alive())
        .ok_or(CallError::Gone)?;
    // A stream whose controller stopped still answers: it reads FAILED.
    slot.queue.query(selector).map_err(CallError::Abi)
}

/// What the playback cells read back.
#[derive(Copy, Clone, Debug, Default)]
#[allow(dead_code)] // gate-consumed
pub struct PlaybackReport {
    pub route: Option<(u8, u8)>,
    pub readback_mismatches: u64,
    pub route_switches: u64,
    pub open: bool,
    pub starts: u64,
    pub stops: u64,
    pub teardowns: u64,
    pub periods: u64,
    pub laps_lost: u64,
    /// STARTs refused on a stream whose lap-lost branch had fired.
    pub lap_lost_refused: u64,
    pub xruns: u64,
    pub converter_running: bool,
}

#[allow(dead_code)] // gate-consumed
pub fn playback_report() -> PlaybackReport {
    let guard = CTRL.lock();
    let mut r = PlaybackReport {
        starts: STREAM_STARTS.load(Ordering::Relaxed),
        stops: STREAM_STOPS.load(Ordering::Relaxed),
        teardowns: TEARDOWNS.load(Ordering::Relaxed),
        periods: PERIODS_PLAYED.load(Ordering::Relaxed),
        laps_lost: LAPS_LOST.load(Ordering::Relaxed),
        lap_lost_refused: LAP_LOST_REFUSED.load(Ordering::Relaxed),
        xruns: PLAY_XRUNS.load(Ordering::Relaxed),
        readback_mismatches: READBACK_MISMATCHES.load(Ordering::Relaxed),
        route_switches: ROUTE_SWITCHES.load(Ordering::Relaxed),
        ..Default::default()
    };
    if let Some(ctrl) = guard.as_ref()
        && let Some(play) = ctrl.play.as_ref()
    {
        r.route = Some((play.route.pin, play.route.dac));
        r.open = play.slot.is_some();
        r.converter_running = ctrl.regs.r8(play.sd + reg::SD_CTL0) & bit::SD_CTL_RUN != 0;
    }
    r
}

// --- gate seams ----------------------------------------------------------------------------

/// What the scenarios read back.
#[derive(Clone, Debug)]
#[allow(dead_code)] // gate-consumed
pub struct Report {
    pub dev: Device,
    pub irq_mode: IrqMode,
    pub codecs: Vec<logic::CodecId>,
    pub admitted: Admitted,
    pub intctl_now: u32,
    pub intctl_enabled: u32,
    pub corb_run: bool,
    pub rirb_run: bool,
    pub answered: u32,
    pub corb_phys: u64,
    pub rirb_phys: u64,
    pub bdl_phys: u64,
}

#[allow(dead_code)] // gate-consumed
pub fn report() -> Option<Report> {
    let guard = CTRL.lock();
    let c = guard.as_ref()?;
    Some(Report {
        dev: c.dev,
        irq_mode: c.irq_mode,
        codecs: c.codecs.clone(),
        admitted: c.admitted,
        intctl_now: c.regs.r32(reg::INTCTL),
        intctl_enabled: c.intctl,
        corb_run: c.regs.r8(reg::CORBCTL) & bit::CORBCTL_RUN != 0,
        rirb_run: c.regs.r8(reg::RIRBCTL) & bit::RIRBCTL_DMAEN != 0,
        answered: c.transport.answered,
        corb_phys: c.corb_addr.phys(),
        rirb_phys: c.rirb_addr.phys(),
        bdl_phys: c.bdl_addr.phys(),
    })
}

/// The first HD Audio function on the bus, bound or not (for the refusal
/// scenarios, which read its PCI COMMAND).
#[allow(dead_code)] // gate-consumed
pub fn first_function() -> Option<Device> {
    hda_functions().into_iter().next()
}

/// Whether the CORB and RIRB engines of `dev` are running, read from its
/// registers (for a function this driver refused or never bound).
#[cfg(feature = "neo-test")]
pub fn debug_rings_running(dev: Device) -> Option<(bool, bool)> {
    let base = pci::map_bar_region_validated(dev, 0, 0, reg::SD_BASE as u32)?;
    let regs = Regs { base };
    Some((
        regs.r8(reg::CORBCTL) & bit::CORBCTL_RUN != 0,
        regs.r8(reg::RIRBCTL) & bit::RIRBCTL_DMAEN != 0,
    ))
}

/// Read a codec's vendor word again through the command rings.
#[cfg(feature = "neo-test")]
pub fn debug_read_vendor(cad: u8) -> Result<u32, Stage> {
    let mut guard = CTRL.lock();
    let Some(ctrl) = guard.as_mut() else {
        return Err(Stage::NoCodec);
    };
    let word = logic::verb12(cad, 0, logic::VERB_GET_PARAMETER, logic::PARAM_VENDOR_ID)
        .ok_or(Stage::Verb(logic::VerbError::BadField))?;
    ctrl.verb(word).map_err(Stage::Verb)
}

/// The re-arm race cell's seam (test kernels only): armed once per verb by
/// the cell; the next handler entry holds between its entry count and its
/// mask until a service pass has started and finished after the entry, so
/// that pass saw the entry count first. Bounded: a hold that runs out is
/// counted and fails the cell.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_RACE_ARM: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_RACE_ENTERED: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_RACE_HELD: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_RACE_TIMEOUTS: AtomicU64 = AtomicU64::new(0);
/// `MASKS` when the held entry took the seam: its own mask publication is
/// the first one past this value.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_RACE_ENTRY_MASKS: AtomicU64 = AtomicU64::new(0);
/// The count the service's last re-arm consumed (`seen_irqs` after it).
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_CONSUMED: AtomicU64 = AtomicU64::new(0);
/// The falsification seam for the cell's crediting (relay 1024 item 5):
/// after the hold is counted, wait for more service passes before masking,
/// so a cell that credits on INTCTL alone credits a leg that has not masked.
#[cfg(feature = "neo-test-audio-hda-rearm-race-late-mask")]
static DEBUG_REARM_RACE_LATE_MASK_SEEN_ENABLED: AtomicU64 = AtomicU64::new(0);
/// How long the hold may wait, in TSC cycles (CP-80: a spin count's length
/// depends on the CPU; the TSC's doesn't). About 2 s at 2 GHz.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
const DEBUG_REARM_RACE_HOLD_TSC: u64 = 4_000_000_000;

#[cfg(feature = "neo-test-audio-hda-rearm-race")]
fn debug_rearm_race_hold() {
    if !DEBUG_REARM_RACE_ARM.swap(false, Ordering::AcqRel) {
        return;
    }
    DEBUG_REARM_RACE_CPU.store(
        crate::arch::x86_64::per_cpu::current_cpu_id() as u64,
        Ordering::Release,
    );
    DEBUG_REARM_RACE_ENTRY_MASKS.store(MASKS.load(Ordering::Acquire), Ordering::Release);
    DEBUG_REARM_RACE_ENTERED.fetch_add(1, Ordering::Release);
    // A pass that starts after this point has read the entry count already
    // bumped above; two starts mean one such pass has completed.
    let start = SERVICE_PASSES.load(Ordering::Acquire);
    if !debug_wait_passes(start + 2) {
        DEBUG_REARM_RACE_TIMEOUTS.fetch_add(1, Ordering::Release);
        return;
    }
    DEBUG_REARM_RACE_HELD.fetch_add(1, Ordering::Release);
    // Falsification: hold on past the counted hold, for three more passes,
    // and record whether INTCTL read enabled meanwhile (it does, since this
    // handler hasn't masked): a cell crediting on INTCTL alone would credit
    // this leg now.
    #[cfg(feature = "neo-test-audio-hda-rearm-race-late-mask")]
    {
        let after = SERVICE_PASSES.load(Ordering::Acquire);
        if let Some(base) = core::num::NonZeroU64::new(MMIO.load(Ordering::Acquire)) {
            let regs = Regs {
                base: VirtAddr::new(base.get()),
            };
            if regs.r32(reg::INTCTL) != 0 {
                DEBUG_REARM_RACE_LATE_MASK_SEEN_ENABLED.fetch_add(1, Ordering::Release);
            }
        }
        let _ = debug_wait_passes(after + 3);
    }
}

/// Spin until `SERVICE_PASSES` reaches `target`, bounded by a TSC deadline.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
fn debug_wait_passes(target: u64) -> bool {
    let deadline = tsc().wrapping_add(DEBUG_REARM_RACE_HOLD_TSC);
    loop {
        if SERVICE_PASSES.load(Ordering::Acquire) >= target {
            return true;
        }
        if tsc() > deadline {
            return false;
        }
        core::hint::spin_loop();
    }
}

/// Take the controller's interrupt on `cpu` instead of the BSP. The service
/// thread lives on the BSP (spawned there at boot; token wakes keep it
/// there) and its pass holds the driver lock with interrupts off, so with
/// the interrupt also on the BSP the handler and a pass can't overlap and
/// the race can't occur. On another CPU they can.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
pub fn debug_retarget_msi(cpu: u32) -> bool {
    let guard = CTRL.lock();
    let Some(ctrl) = guard.as_ref() else {
        return false;
    };
    let Some(address) = crate::arch::x86_64::apic::msi_address_for_cpu(cpu) else {
        return false;
    };
    pci::set_msi_address_for_test(ctrl.dev, address)
}

/// The CPU the last held handler entry ran on.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
static DEBUG_REARM_RACE_CPU: AtomicU64 = AtomicU64::new(u64::MAX);
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
pub fn debug_rearm_race_cpu() -> u64 {
    DEBUG_REARM_RACE_CPU.load(Ordering::Acquire)
}

/// Arm the seam for the next handler entry.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
pub fn debug_arm_rearm_race() {
    DEBUG_REARM_RACE_ARM.store(true, Ordering::Release);
}

/// `MASKS` at the held entry, and the count the last re-arm consumed.
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
pub fn debug_rearm_race_marks() -> (u64, u64) {
    (
        DEBUG_REARM_RACE_ENTRY_MASKS.load(Ordering::Acquire),
        DEBUG_REARM_CONSUMED.load(Ordering::Acquire),
    )
}

/// Late-mask holds during which INTCTL read enabled before the mask.
#[cfg(feature = "neo-test-audio-hda-rearm-race-late-mask")]
pub fn debug_late_mask_seen_enabled() -> u64 {
    DEBUG_REARM_RACE_LATE_MASK_SEEN_ENABLED.load(Ordering::Acquire)
}

/// (holds entered, holds that saw a service pass, holds that ran out)
#[cfg(feature = "neo-test-audio-hda-rearm-race")]
pub fn debug_rearm_race_counts() -> (u64, u64, u64) {
    (
        DEBUG_REARM_RACE_ENTERED.load(Ordering::Acquire),
        DEBUG_REARM_RACE_HELD.load(Ordering::Acquire),
        DEBUG_REARM_RACE_TIMEOUTS.load(Ordering::Acquire),
    )
}

/// The storm seam: one interrupt-handler pass, callable in a tight loop.
/// The recovery cell's seams (design §4.3, underflow row): a FIFO error as
/// the controller would report it, and a service pass that comes late
/// enough that the ring could have lapped.
#[cfg(any(
    feature = "neo-test-audio-hda-recovery",
    feature = "neo-test-audio-hda-revoke"
))]
static DEBUG_STALL_TICKS: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "neo-test")]
static DEBUG_PAUSE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static DEBUG_PAUSED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Keep the service off the driver lock (`true`), or let it run again
/// (the revoke cell's race leg, and the codec-identity check).
/// [`debug_service_paused`] says the service has seen the pause (it is
/// between passes, not waiting on the lock).
#[cfg(feature = "neo-test")]
pub fn debug_pause_service(on: bool) {
    DEBUG_PAUSED.store(false, Ordering::Release);
    DEBUG_PAUSE.store(on, Ordering::Release);
}

#[cfg(feature = "neo-test")]
pub fn debug_service_paused() -> bool {
    DEBUG_PAUSED.load(Ordering::Acquire)
}

/// What the isolated mask check saw: the enable value written, what INTCTL
/// read back before the call (did the enable take), what it read after the
/// direct handler call, and how far the two counters moved across it.
#[cfg(feature = "neo-test")]
pub struct IsolatedMaskCheck {
    pub enabled: u32,
    pub took: u32,
    pub after: u32,
    pub irqs_delta: u64,
    pub masks_delta: u64,
}

/// The codec-identity check (`Plans/NOTE-2026-12-13-ot126-codec-identity-redesign.md`),
/// steps 2-6, run with the service already paused. The driver lock is taken
/// with `try_lock`, at most `ATTEMPTS` times, yielding with interrupts on
/// between attempts (a failed attempt restores IF), so interrupts are off
/// only while the lock is held. Under it: the CPU and the MSI routing are
/// checked, INTCTL is enabled and read back, the handler is called directly,
/// INTCTL is read again and restored. Nothing waits, allocates or prints
/// while the lock is held; the caller prints.
#[cfg(feature = "neo-test")]
pub fn debug_isolated_mask_check() -> Result<IsolatedMaskCheck, &'static str> {
    const ATTEMPTS: u32 = 1_000;
    let mut held = None;
    for _ in 0..ATTEMPTS {
        if let Some(guard) = CTRL.try_lock() {
            held = Some(guard);
            break;
        }
        crate::sched::yield_now();
    }
    let Some(guard) = held else {
        return Err("audio_hda_ctrl_busy");
    };
    let result = match guard.as_ref() {
        None => Err("audio_hda_no_controller"),
        Some(ctrl) => isolated_mask_check_locked(ctrl),
    };
    drop(guard);
    result
}

#[cfg(feature = "neo-test")]
fn isolated_mask_check_locked(ctrl: &Controller) -> Result<IsolatedMaskCheck, &'static str> {
    if crate::arch::x86_64::per_cpu::current_cpu_id() != 0 {
        return Err("audio_hda_check_not_on_msi_cpu");
    }
    let want =
        crate::arch::x86_64::apic::msi_address_for_bsp().ok_or("audio_hda_check_not_on_msi_cpu")?;
    match pci::msi_address_readback(ctrl.dev) {
        Some((address, true)) if address == want => {}
        _ => return Err("audio_hda_check_not_on_msi_cpu"),
    }
    let regs = ctrl.regs;
    let enabled = ctrl.intctl;
    regs.w32(reg::INTCTL, enabled);
    let took = regs.r32(reg::INTCTL);
    let (irqs0, masks0) = (IRQS.load(Ordering::SeqCst), MASKS.load(Ordering::SeqCst));
    handle_interrupt();
    let after = regs.r32(reg::INTCTL);
    let (irqs1, masks1) = (IRQS.load(Ordering::SeqCst), MASKS.load(Ordering::SeqCst));
    regs.w32(reg::INTCTL, enabled);
    Ok(IsolatedMaskCheck {
        enabled,
        took,
        after,
        irqs_delta: irqs1.wrapping_sub(irqs0),
        masks_delta: masks1.wrapping_sub(masks0),
    })
}

#[cfg(feature = "neo-test-audio-hda-recovery")]
pub fn debug_inject_fifo_error() {
    IRQ_SDSTS.fetch_or(bit::SD_STS_FIFOE, Ordering::AcqRel);
}

#[cfg(any(
    feature = "neo-test-audio-hda-recovery",
    feature = "neo-test-audio-hda-revoke"
))]
pub fn debug_stall_service(ticks: u64) {
    DEBUG_STALL_TICKS.store(ticks, Ordering::Release);
}

#[cfg(feature = "neo-test-audio-hda-recovery")]
static DEBUG_STUCK_STREAM: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "neo-test-audio-hda-recovery")]
pub fn debug_stuck_stream(stuck: bool) {
    DEBUG_STUCK_STREAM.store(stuck, Ordering::Release);
}

/// The revoke cell's seams and readings (Dexter F2, Chad item 4).
#[cfg(feature = "neo-test-audio-hda-revoke")]
static DEBUG_STALL_MUTE_MS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "neo-test-audio-hda-revoke")]
static DEBUG_FAIL_UNMUTE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test-audio-hda-revoke")]
static REVOKE_SEEN_TICK: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-audio-hda-revoke")]
static RUN_CLEAR_TICK: AtomicU64 = AtomicU64::new(0);

/// Every mute after a stream stop takes this long first (a codec that
/// stalls the mute verbs).
#[cfg(feature = "neo-test-audio-hda-revoke")]
pub fn debug_stall_mute(ms: u32) {
    DEBUG_STALL_MUTE_MS.store(ms, Ordering::Release);
}

/// The next START's unmute fails (as a verb that timed out would).
#[cfg(feature = "neo-test-audio-hda-revoke")]
pub fn debug_fail_unmute() {
    DEBUG_FAIL_UNMUTE.store(true, Ordering::Release);
}

/// `(tick the service saw the stream dead, tick RUN read back clear)`.
#[cfg(feature = "neo-test-audio-hda-revoke")]
pub fn debug_revoke_ticks() -> (u64, u64) {
    (
        REVOKE_SEEN_TICK.load(Ordering::Acquire),
        RUN_CLEAR_TICK.load(Ordering::Acquire),
    )
}

#[cfg(feature = "neo-test-audio-hda-storm")]
pub fn debug_simulate_isr_pass() {
    handle_interrupt();
}

/// The stuck-stop seam: the next stop reports its engines still running.
#[cfg(feature = "neo-test-audio-hda-storm")]
static DEBUG_STUCK_STOP: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "neo-test-audio-hda-storm")]
pub fn debug_set_stuck_stop(stuck: bool) {
    DEBUG_STUCK_STOP.store(stuck, Ordering::Release);
}

/// The negative control of the DMA-fault cell, and nothing else: point one
/// ring, or a stream's descriptor list, at a raw physical address. There is
/// no such path outside this scenario's feature, and it cannot make a
/// [`FencedDmaAddr`].
#[cfg(feature = "neo-test-audio-hda-dma-fault")]
pub mod debug_raw {
    use super::*;

    #[derive(Copy, Clone, Eq, PartialEq, Debug)]
    pub enum Target {
        /// The RIRB: the controller writes a response there.
        RirbWrite,
        /// The CORB: the controller reads a command from there.
        CorbRead,
        /// A stream's descriptor list: the controller reads it at RUN.
        BdlRead,
    }

    /// Stop the rings, point `target` at `phys`, and make the controller
    /// use it once. The rings are left stopped and the transport invalid;
    /// [`restore`] puts the fenced addresses back.
    pub fn poke(target: Target, phys: u64) -> bool {
        let mut guard = CTRL.lock();
        let Some(ctrl) = guard.as_mut() else {
            return false;
        };
        let regs = ctrl.regs;
        let mut hw = RegsOnly(regs);
        regs.w32(reg::INTCTL, 0);
        if !logic::rings_stop(&mut hw) {
            return false;
        }
        match target {
            Target::RirbWrite | Target::CorbRead => {
                let bases = logic::RingBases {
                    corb: if target == Target::CorbRead {
                        phys
                    } else {
                        ctrl.corb_addr.phys()
                    },
                    rirb: if target == Target::RirbWrite {
                        phys
                    } else {
                        ctrl.rirb_addr.phys()
                    },
                };
                let Ok(mut t) = logic::rings_start(&mut hw, bases, ctrl.gcap.ok64) else {
                    return false;
                };
                let (Some(corb), Some(rirb)) = (ctrl.corb.clone(), ctrl.rirb.clone()) else {
                    return false;
                };
                // One verb: with a raw CORB the command fetch is the stray
                // read; with a raw RIRB the response store is the stray
                // write. Its result is not used.
                let mut bus = Bus {
                    regs,
                    corb: &corb,
                    rirb: &rirb,
                };
                let word = logic::verb12(0, 0, logic::VERB_GET_PARAMETER, 0).unwrap_or(0);
                let _ = logic::send_verb(&mut bus, &mut t, word);
                let _ = logic::rings_stop(&mut hw);
            }
            Target::BdlRead => {
                let Some(index) = ctrl.gcap.output_index(0) else {
                    return false;
                };
                let Some(sd) = ctrl.gcap.stream_offset(index) else {
                    return false;
                };
                let setup = logic::StreamSetup {
                    tag: 1,
                    format: 0x0011,
                    geometry: logic::BdlGeometry { cbl: 7680, lvi: 3 },
                    bdl_base: phys,
                };
                if logic::stream_program(&mut hw, sd, setup, ctrl.gcap.ok64).is_err() {
                    return false;
                }
                // RUN makes the controller fetch the descriptor list.
                regs.w8(sd + reg::SD_CTL0, bit::SD_CTL_RUN);
                udelay(2_000);
                let _ = logic::stream_stop(&mut hw, sd);
            }
        }
        true
    }

    /// Put the fenced ring addresses back and restart the rings.
    pub fn restore() -> bool {
        let mut guard = CTRL.lock();
        let Some(ctrl) = guard.as_mut() else {
            return false;
        };
        match start_rings(ctrl.regs, ctrl.corb_addr, ctrl.rirb_addr, ctrl.gcap.ok64) {
            Ok(t) => {
                ctrl.transport = t;
                true
            }
            Err(_) => false,
        }
    }
}
