// SPDX-License-Identifier: MPL-2.0
//! Intel HD Audio controller driver, rung 1A (OT-126): containment and the
//! command transport. It binds one supported controller, proves its DMA is
//! contained, resets it, starts the command rings, and reads each codec's
//! identity through them. No stream runs, nothing plays, and there is no
//! process interface: those are later rungs.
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

use super::admit_logic::Refusal;
use super::hda_logic::{self as logic, Hw, Stage, bit, reg};
use crate::drivers::block::DmaBuffer;
use crate::drivers::dma_arena::{self, FencedDmaAddr};
use crate::drivers::pci::{self, Device, PciBar};
use crate::serial_println;
use crate::sync::SwitchMutex;

/// The MSI vector (the device vectors 0xf0..0xf6 are taken).
pub const HDA_MSI_VECTOR: u8 = 0xf7;

const PCI_COMMAND: u8 = 0x04;

/// Pages asked of the arena if no earlier driver reserved it.
const ARENA_PAGES: u64 = 64;
/// One page each for the CORB (1 KiB used), the RIRB (2 KiB) and the buffer
/// descriptor list (4 KiB at 256 entries). The design's budget is 16 pages a
/// controller.
const RING_PAGE: usize = 4096;
pub const DMA_PAGES: u64 = 3;

/// Controllers this rung binds: `(vendor, device)`. Others are reported and
/// left alone; a class match alone is not enough (an HDMI audio function has
/// the same class).
const SUPPORTED: &[(u16, u16)] = &[
    (0x8086, 0x2668), // ICH6 (QEMU `intel-hda`)
    (0x8086, 0x293e), // ICH9 (QEMU `ich9-intel-hda`)
];

/// Timer ticks between service passes. The tick is 10 ms.
const SERVICE_TICKS: u64 = 1;

// --- state the interrupt handler reads (no lock) -----------------------------------------

/// BAR0's kernel address, 0 until the controller may interrupt.
static MMIO: AtomicU64 = AtomicU64::new(0);
/// Stream descriptors the controller has.
static STREAMS: AtomicU8 = AtomicU8::new(0);
/// Interrupt entries, and how many of them masked the controller.
static IRQS: AtomicU64 = AtomicU64::new(0);
static MASKS: AtomicU64 = AtomicU64::new(0);
/// Events left for the service, at most [`logic::PENDING_MAX`].
static PENDING: AtomicU32 = AtomicU32::new(0);
/// Leaf status the handler acknowledged: RIRB bits, and stream bits OR-ed.
static IRQ_RIRBSTS: AtomicU8 = AtomicU8::new(0);
static IRQ_SDSTS: AtomicU8 = AtomicU8::new(0);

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
    // OT-132 §6 (relay 724 (a)): the mode is the table's action; the state
    // only names which arena-only notice, or which refusal.
    #[cfg(feature = "vtd")]
    let mode = {
        use crate::drivers::vtd_policy_logic::{Action, Class, action};
        let state = crate::drivers::dma_isolation::state();
        match action(state, Class::Audio) {
            Action::Fence => None,
            Action::ArenaOnly => Some(if state == Isolation::NoIommu {
                DmaMode::ArenaOnlyNoIommu
            } else {
                DmaMode::ArenaOnlyNotDriven
            }),
            _ => {
                return Err(match state {
                    Isolation::Unreadable => Refusal::FirmwareTablesUnreadable,
                    Isolation::Unknown => Refusal::IsolationUnknown,
                    _ => Refusal::NotInitialised,
                });
            }
        }
    };
    #[cfg(not(feature = "vtd"))]
    let mode = match crate::drivers::dma_isolation::state() {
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
    #[allow(dead_code)] // programmed by the stream path (the DMA-fault cell today)
    bdl_addr: FencedDmaAddr,
    transport: logic::Transport,
    codecs: Vec<logic::CodecId>,
    irq_mode: IrqMode,
    /// INTCTL when the controller may interrupt.
    intctl: u32,
    gate: logic::StormGate,
    seen_irqs: u64,
    seen_answered: u32,
    /// One ring recovery is allowed; a second failure quarantines.
    recovered: bool,
}

static CTRL: SwitchMutex<Option<Controller>> =
    SwitchMutex::new_ordered(None, crate::sync::lock_order::AUDIO_DRIVER);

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
        let vendor = get(self, 0, logic::PARAM_VENDOR_ID)?;
        let revision = get(self, 0, logic::PARAM_REVISION_ID)?;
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

    /// Mask, stop every engine, and clear bus mastering. Returns whether
    /// every engine read back stopped.
    fn stop_engines(&mut self) -> bool {
        let regs = self.regs;
        regs.w32(reg::INTCTL, 0);
        // No more messages either: MSI off in the function's capability
        // (with INTCTL masked first, nothing is in flight to lose). The IDT
        // entry for `HDA_MSI_VECTOR` stays installed; see `handle_interrupt`.
        if self.irq_mode == IrqMode::Msi && !pci::disable_msi(self.dev) {
            serial_println!("audio-hda: MSI Enable did not read back clear");
        }
        let mut hw = RegsOnly(regs);
        let mut stopped = true;
        for index in 0..self.gcap.streams() {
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
        [&self.corb, &self.rirb, &self.bdl]
            .iter()
            .filter(|b| b.is_some())
            .count() as u64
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

    // 5. The spans, each fenced whole.
    let alloc = || DmaBuffer::alloc_in_arena(RING_PAGE).ok();
    let (Some(corb), Some(rirb), Some(bdl)) = (alloc(), alloc(), alloc()) else {
        return Err(Refused::Dma(Refusal::ArenaUnset));
    };
    let (Some(corb_addr), Some(rirb_addr), Some(bdl_addr)) = (
        fence_span(&corb, RING_PAGE),
        fence_span(&rirb, RING_PAGE),
        fence_span(&bdl, RING_PAGE),
    ) else {
        return Err(Refused::Dma(Refusal::ArenaUnset));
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
        transport,
        codecs: Vec::new(),
        irq_mode,
        intctl,
        gate: logic::StormGate::new(),
        seen_irqs: 0,
        seen_answered: 0,
        recovered: false,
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
    ctrl.seen_answered = ctrl.transport.answered;
    ctrl.snapshot("running");
    set_state(State::Running);
    *CTRL.lock() = Some(ctrl);
    Ok(())
}

// --- interrupt and service -----------------------------------------------------------------

/// The interrupt body (IF=0). No lock. Bounded: one summary read, one mask
/// write, at most 30 stream status bytes and the RIRB status byte.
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
        return;
    }
    let regs = Regs {
        base: VirtAddr::new(base),
    };
    let intsts = regs.r32(reg::INTSTS);
    // Mask first: nothing more arrives until the service re-enables.
    regs.w32(reg::INTCTL, 0);
    MASKS.fetch_add(1, Ordering::Relaxed);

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
    let progress = drained > 0 || answered != ctrl.seen_answered;
    ctrl.seen_answered = answered;

    match ctrl.gate.observe(delta, progress) {
        logic::ServiceVerdict::Idle => {}
        logic::ServiceVerdict::Rearm => {
            PENDING.store(0, Ordering::Release);
            IRQ_SDSTS.store(0, Ordering::Release);
            REARMS.fetch_add(1, Ordering::Relaxed);
            ctrl.regs.w32(reg::INTCTL, ctrl.intctl);
        }
        logic::ServiceVerdict::Quarantine => ctrl.quarantine("irq-storm"),
    }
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
}

extern "C" fn service_thread() -> ! {
    loop {
        nap(SERVICE_TICKS);
        let mut guard = CTRL.lock();
        if let Some(ctrl) = guard.as_mut()
            && state() == State::Running
        {
            service_pass(ctrl);
        }
        drop(guard);
        if matches!(state(), State::Quarantined | State::Stopped) {
            crate::sched::exit();
        }
    }
}

// --- stop ----------------------------------------------------------------------------------

/// Stop the controller. If every engine read back stopped, the spans are
/// released; if not, the controller is quarantined and keeps them.
#[allow(dead_code)] // the stop path: gate-consumed until a later rung calls it
pub fn stop() -> State {
    let mut guard = CTRL.lock();
    let Some(ctrl) = guard.as_mut() else {
        return state();
    };
    if state() != State::Running {
        return state();
    }
    if ctrl.stop_engines() {
        MMIO.store(0, Ordering::Release);
        ctrl.corb = None;
        ctrl.rirb = None;
        ctrl.bdl = None;
        set_state(State::Stopped);
        serial_println!(
            "audio-hda: stopped bus_master={} pages_held=0",
            bus_master_set(ctrl.dev)
        );
    } else {
        ctrl.quarantine("stop-timeout");
    }
    state()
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

/// The storm seam: one interrupt-handler pass, callable in a tight loop.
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
