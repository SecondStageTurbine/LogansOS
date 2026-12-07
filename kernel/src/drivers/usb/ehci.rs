// SPDX-License-Identifier: MPL-2.0
//! OT-123 E1: the EHCI host controller, for high-speed devices on root ports
//! (`docs/THINK-2026-12-04-ehci-80e3.md`). Behind `usb-ehci`; off, nothing
//! here is built and every USB path is the xHCI-only one.
//!
//! What E1 drives: the controller (BIOS handoff, reset, schedules), its root
//! ports, and control, bulk and interrupt transfers to HIGH-SPEED devices on
//! a root port, handed to the class drivers through `usb::host`.
//!
//! E2 adds high-speed hubs ([`drive_hub`], over the shared `hub_logic`) and
//! the high-speed devices behind them. E3 adds full- and low-speed devices
//! behind a high-speed hub: every transfer to them is a split transaction
//! through the hub's transaction translator. Their queue heads carry the
//! speed, the hub address and port, the control-endpoint bit on EP0 and no
//! NAK reload; a split interrupt endpoint starts in microframe 0 and
//! completes in microframes 2-4 (`ehci_logic::Target`). A full-speed hub
//! behind a TT is named and not driven. There is no companion controller on the
//! 80E3 (N_CC = 0), so a full- or low-speed device on a root port is named
//! and not driven.
//!
//! **Queues.** Every endpoint has one 4 KiB arena page: its queue head at
//! offset 0 and a ring of [`RING_QTDS`] qTDs after it, each linked to the
//! next, the last to the first. A transfer fills the next qTD and writes its
//! token (Active) last; the controller, which re-reads the next qTD pointer
//! each time it visits an idle queue head, picks it up. A completed qTD is
//! one whose token is no longer Active. At most `RING_QTDS - 1` transfers
//! are in flight, so the controller never laps the consumer.
//!
//! **Polling.** E1 runs without an interrupt line: the class drivers already
//! poll (`host::poll_events`, the input pump). USBINTR stays 0.
//!
//! **I-14.** (a) No ISR, so no lock from interrupt context; the controller
//! list is a plain mutex taken only at init and when an endpoint is linked.
//! (b) Every wait is bounded in TSC time; a dead controller fails its own
//! transfers. (c) Every structure and every buffer the controller sees is in
//! the fenced DMA arena (`dma_arena::fence`), reached through the addressing
//! rule of trap E6; the frame list never holds a bare terminate (trap E1).
//! The 80E3 has no IOMMU, so the arena fence is the whole containment
//! (J.c., 2026-12-04, CLAUDE.md I-14).

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering, compiler_fence};

use spin::Mutex;
use x86_64::VirtAddr;

use super::ehci_logic as logic;
use super::ehci_logic::{Addressing, Eps, Pid};
use super::hub_logic;
use crate::drivers::block::DmaBuffer;
use crate::drivers::dma_arena::{self, FencedDmaAddr};
use crate::drivers::pci::{self, Device as PciDeviceId};

/// The arena size the USB stack fences (the same as xHCI's; whichever
/// driver initialises the arena first sets it, and a second init is a no-op).
const ARENA_PAGES: u64 = 128;
/// The EHCI register window (capability + operational + ports).
const BAR_WINDOW: u32 = 0x1000;
/// qTDs in each endpoint's ring.
pub const RING_QTDS: usize = 32;
/// Where the qTDs start in an endpoint's page, and their stride
/// (`ehci_logic`: past the 64-bit QH, 64 bytes each).
const QTD_BASE: usize = logic::QH_PAGE_QTD_BASE;
const QTD_STRIDE: usize = logic::QH_PAGE_QTD_STRIDE;
// The QH (with its 64-bit overlay) ends before qTD 0, and the ring fits the page.
const _: () = assert!(logic::QH_BYTES_64 <= QTD_BASE);
const _: () = assert!(QTD_BASE + RING_QTDS * QTD_STRIDE <= 4096);
/// A control transfer's data stage starts here in the device's data page;
/// the 8-byte SETUP packet is at 0.
const CONTROL_DATA: usize = 0x100;
const CONTROL_MAX: usize = 0x1000 - CONTROL_DATA;
/// How long one control transfer may take.
const CONTROL_TIMEOUT_MS: u64 = 1000;
/// NAK counter reload for asynchronous (control, bulk) queue heads.
/// At most this many controllers (the 80E3 has two).
const MAX_CONTROLLERS: usize = 4;

const CLASS_SERIAL_BUS: u8 = 0x0c;
const SUBCLASS_USB: u8 = 0x03;
const PROGIF_EHCI: u8 = 0x20;

// --- Time ---------------------------------------------------------------------

fn rdtsc() -> u64 {
    // SAFETY: RDTSC has no side effect.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// TSC cycles in `ms`, at a rate never below the real one, so a wait is at
/// least `ms` long.
fn cycles(ms: u64) -> u64 {
    // The calibrated bound when the LAPIC timer is built; otherwise a TSC
    // faster than any x86 we run on (10 GHz), as the touchpad driver does.
    #[cfg(feature = "lapic-timer")]
    let hz = crate::arch::x86_64::lapic_timer::budget_hz().max(1_000_000_000);
    #[cfg(not(feature = "lapic-timer"))]
    let hz = 10_000_000_000u64;
    ms.saturating_mul(hz / 1000)
}

fn spin_ms(ms: u64) {
    let start = rdtsc();
    let n = cycles(ms);
    while rdtsc().wrapping_sub(start) < n {
        core::hint::spin_loop();
    }
}

/// Poll `done` for up to `ms`; true once it held.
fn wait_ms(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let start = rdtsc();
    let n = cycles(ms);
    loop {
        if done() {
            return true;
        }
        if rdtsc().wrapping_sub(start) > n {
            return done();
        }
        core::hint::spin_loop();
    }
}

// --- MMIO and DMA words ---------------------------------------------------------

fn mmio_read32(base: VirtAddr, offset: usize) -> u32 {
    // SAFETY: `base` is this controller's BAR0 mapping (`pci::map_bar_region`,
    // `BAR_WINDOW` bytes); every offset used is a register inside it.
    unsafe { core::ptr::read_volatile((base.as_u64() + offset as u64) as *const u32) }
}

fn mmio_write32(base: VirtAddr, offset: usize, value: u32) {
    // SAFETY: as `mmio_read32`; register writes are the programming model.
    unsafe { core::ptr::write_volatile((base.as_u64() + offset as u64) as *mut u32, value) }
}

/// The operational registers, for the bring-up sequence in `ehci_logic`.
struct Mmio(VirtAddr);

impl logic::OpRegs for Mmio {
    fn read(&mut self, offset: usize) -> u32 {
        mmio_read32(self.0, offset)
    }
    fn write(&mut self, offset: usize, value: u32) {
        mmio_write32(self.0, offset, value)
    }
    fn wait(&mut self, ms: u64, offset: usize, mask: u32, want: u32) -> bool {
        let op = self.0;
        wait_ms(ms, || mmio_read32(op, offset) & mask == want)
    }
    fn delay(&mut self, ms: u64) {
        spin_ms(ms)
    }
}

/// Log a refused bring-up with the registers as it left them, and return
/// the refusal.
fn refusal(regs: &mut Mmio, f: logic::StartFailure) -> &'static str {
    use logic::OpRegs;
    crate::serial_println!(
        "ehci: bring-up refused at {:?}: cmd={:#x} sts={:#x} halted={}",
        f.step,
        regs.read(logic::OP_USBCMD),
        regs.read(logic::OP_USBSTS),
        f.halted
    );
    f.message()
}

fn dma_read32(buf: &DmaBuffer, offset: usize) -> u32 {
    debug_assert!(offset + 4 <= buf.len());
    // SAFETY: `buf` is an exclusively owned arena page and `offset + 4` is
    // inside it; volatile because the controller writes these words.
    unsafe { core::ptr::read_volatile(buf.as_mut_ptr().add(offset) as *const u32) }
}

fn dma_write32(buf: &DmaBuffer, offset: usize, value: u32) {
    debug_assert!(offset + 4 <= buf.len());
    // SAFETY: as `dma_read32`.
    unsafe { core::ptr::write_volatile(buf.as_mut_ptr().add(offset) as *mut u32, value) }
}

/// One arena page, fenced.
fn arena_page() -> Result<(Arc<DmaBuffer>, FencedDmaAddr), &'static str> {
    let page = DmaBuffer::alloc_in_arena(4096).map_err(|_| "arena exhausted")?;
    let addr = dma_arena::fence(page.physical_addr().as_u64(), page.len() as u64)
        .map_err(|_| "buffer outside the fence")?;
    Ok((page, addr))
}

/// The low 32 bits the controller is given for a fenced address; the high 32
/// bits are the controller's segment (checked).
fn lo(seg: Addressing, phys: u64) -> u32 {
    match seg {
        Addressing::Low => debug_assert!(phys >> 32 == 0),
        Addressing::Segment(hi) => debug_assert!(phys >> 32 == u64::from(hi)),
    }
    phys as u32
}

fn hi(seg: Addressing) -> u32 {
    match seg {
        Addressing::Low => 0,
        Addressing::Segment(hi) => hi,
    }
}

// --- Controllers -------------------------------------------------------------------

/// One running controller: what endpoint queues need to be linked in.
struct Controller {
    op: VirtAddr,
    seg: Addressing,
    /// The asynchronous ring's head: an empty queue head that points to
    /// itself; endpoint queue heads are linked after it.
    async_head: Arc<DmaBuffer>,
    /// The inactive dummy queue head every frame-list entry points at
    /// (trap E1); interrupt queue heads are linked after it.
    dummy: Arc<DmaBuffer>,
    _frame_list: Arc<DmaBuffer>,
    /// Every page the controller has been given an address in (each linked
    /// queue head and its qTDs, each control data page). E1 never unlinks
    /// (trap E10), so these stay allocated for the controller's life: a
    /// page the controller can still reach is never returned to the arena
    /// (review 508 on #168). Bounded: port_scan runs once per root port.
    keep: Vec<Arc<DmaBuffer>>,
    next_address: u8,
}

static CONTROLLERS: Mutex<Vec<Controller>> = Mutex::new(Vec::new());

/// Controllers stopped after a failure (host system error, a self-halt, or a
/// schedule that wouldn't pause): nothing more is driven on them.
static DEAD: [AtomicBool; MAX_CONTROLLERS] = [const { AtomicBool::new(false) }; MAX_CONTROLLERS];

/// Serializes USBCMD read-modify-writes (schedule pause and resume, stop)
/// across class drivers.
static CMD_LOCK: Mutex<()> = Mutex::new(());

/// Stop controller `ctrl` for good: clear RS, ASE and PSE, confirm HCHalted
/// (bounded), mark it dead. Its pages stay kept, so even an unconfirmed halt
/// never frees memory it can reach.
fn kill(ctrl: usize, op: VirtAddr, why: &str) {
    let _cmd = CMD_LOCK.lock();
    if DEAD[ctrl].swap(true, Ordering::SeqCst) {
        return;
    }
    let halted = logic::stop(&mut Mmio(op));
    crate::serial_println!(
        "ehci: controller {} stopped ({}): halted={} sts={:#x} - not driven",
        ctrl,
        why,
        halted,
        mmio_read32(op, logic::OP_USBSTS)
    );
}

/// Whether controller `ctrl` may still be driven. A host system error or a
/// controller that halted itself kills it here.
fn healthy(ctrl: usize, op: VirtAddr) -> bool {
    if DEAD[ctrl].load(Ordering::SeqCst) {
        return false;
    }
    let sts = mmio_read32(op, logic::OP_USBSTS);
    if logic::failed(sts) {
        kill(
            ctrl,
            op,
            if sts & logic::STS_HSE != 0 {
                "host system error"
            } else {
                "halted by itself"
            },
        );
        return false;
    }
    true
}

/// Walk controller `ctrl`'s two schedules (the async ring from its head, the
/// periodic chain from the dummy QH) and count the queue heads the
/// controller can reach, and how many of those are not in `keep` (review
/// 508 on #168: never free a page the controller can still see). The
/// `usb_ehci_hs` scenario requires the second number to be 0.
pub fn schedule_audit(ctrl: usize) -> (usize, usize) {
    let list = CONTROLLERS.lock();
    let Some(c) = list.get(ctrl) else {
        return (0, 0);
    };
    let kept = |qh: u32| {
        c.keep
            .iter()
            .any(|p| lo(c.seg, p.physical_addr().as_u64()) == qh)
    };
    let (mut reachable, mut unkept) = (0, 0);
    let head = lo(c.seg, c.async_head.physical_addr().as_u64());
    let dummy = lo(c.seg, c.dummy.physical_addr().as_u64());
    for (start, end) in [(&c.async_head, Some(head)), (&c.dummy, None)] {
        let mut link = dma_read32(start, logic::QH_HLINK);
        let mut hops = 0;
        while link & logic::LINK_TERMINATE == 0 && hops < 256 {
            let qh = link & !0x1f;
            if Some(qh) == end || qh == dummy {
                break;
            }
            reachable += 1;
            if !kept(qh) {
                unkept += 1;
            }
            // Follow the link through the kept page; an unkept one is not
            // ours to read, so the walk stops there.
            let Some(page) = c
                .keep
                .iter()
                .find(|p| lo(c.seg, p.physical_addr().as_u64()) == qh)
            else {
                break;
            };
            link = dma_read32(page, logic::QH_HLINK);
            hops += 1;
        }
    }
    (reachable, unkept)
}

/// Every queue head controller `ctrl` can reach, with the schedule it is on
/// and its characteristics and capabilities words as the controller reads
/// them (relay 649 B2: the scenarios check the real words, not the
/// constructor's arguments). The heads of both schedules are left out.
#[cfg(feature = "neo-test")]
pub fn queue_heads(ctrl: usize) -> Vec<(logic::Schedule, u32, u32)> {
    let list = CONTROLLERS.lock();
    let Some(c) = list.get(ctrl) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let head = lo(c.seg, c.async_head.physical_addr().as_u64());
    let dummy = lo(c.seg, c.dummy.physical_addr().as_u64());
    for (schedule, start, end) in [
        (logic::Schedule::Async, &c.async_head, Some(head)),
        (logic::Schedule::Periodic, &c.dummy, None),
    ] {
        let mut link = dma_read32(start, logic::QH_HLINK);
        let mut hops = 0;
        while link & logic::LINK_TERMINATE == 0 && hops < 256 {
            let qh = link & !0x1f;
            if Some(qh) == end || qh == dummy {
                break;
            }
            let Some(page) = c
                .keep
                .iter()
                .find(|p| lo(c.seg, p.physical_addr().as_u64()) == qh)
            else {
                break;
            };
            out.push((
                schedule,
                dma_read32(page, logic::QH_CHARS),
                dma_read32(page, logic::QH_CAPS),
            ));
            link = dma_read32(page, logic::QH_HLINK);
            hops += 1;
        }
    }
    out
}

/// Keep `page` for the controller's life (see `Controller::keep`).
fn keep(ctrl: usize, page: &Arc<DmaBuffer>) {
    CONTROLLERS.lock()[ctrl].keep.push(page.clone());
}

/// Every EHCI on the bus. No cap: the driver binds at most
/// `MAX_CONTROLLERS`, but the early safety quiesce covers them all (relay
/// 724 F6).
#[cfg(feature = "vtd")]
fn find_all() -> Vec<PciDeviceId> {
    pci::enumerate_all()
        .into_iter()
        .filter(|d| {
            d.class_code == CLASS_SERIAL_BUS
                && d.subclass == SUBCLASS_USB
                && d.prog_if == PROGIF_EHCI
        })
        .collect()
}

/// One EHCI's early quiesce (design §4.5 D), recorded before VT-d's first
/// write: bus mastering read back off, the halt read back (`None`:
/// unreadable), and the confirmed handoff `(released, smi_off)`.
#[cfg(feature = "vtd")]
#[derive(Clone, Copy, Debug)]
pub struct EarlyQuiesce {
    pub bdf: (u8, u8, u8),
    pub bme_off: bool,
    pub halted: Option<bool>,
    pub handoff: Option<(bool, bool)>,
    pub before_vtd: bool,
}

#[cfg(feature = "vtd")]
static EARLY_QUIESCE: Mutex<Vec<EarlyQuiesce>> = Mutex::new(Vec::new());

/// Gate read-back: every EHCI's early quiesce.
#[cfg(all(feature = "vtd", feature = "neo-test"))]
pub fn early_quiesce() -> Vec<EarlyQuiesce> {
    EARLY_QUIESCE.lock().clone()
}

/// Q1–Q4 for an EHCI whose bus mastering E11 already cleared (§4.1: EHCI
/// "follows the same shape"): map the BAR, the confirmed BIOS handoff with
/// the SMI enables read back, interrupts off, then the schedules stopped and
/// HCHalted read back from a readable USBSTS. Returns the halt evidence and
/// the handoff.
#[cfg(feature = "vtd")]
fn quiesce_registers(dev: PciDeviceId) -> (Option<bool>, Option<(bool, bool)>) {
    let Some(base) = pci::map_bar_region(dev, 0, 0, BAR_WINDOW) else {
        return (None, None);
    };
    pci::enable_memory_decode(dev);
    let cap = mmio_read32(base, logic::CAP_CAPLENGTH);
    if cap == u32::MAX {
        return (None, None);
    }
    let caplength = (cap & 0xff) as usize;
    let hcc = logic::hcc_params(mmio_read32(base, logic::CAP_HCCPARAMS));
    let h = legacy_handoff_confirmed(dev, hcc.eecp);
    let op = base + caplength as u64;
    mmio_write32(op, logic::OP_USBINTR, 0);
    let mut regs = Mmio(op);
    let _ = logic::stop(&mut regs);
    let sts = mmio_read32(op, logic::OP_USBSTS);
    let halted = if sts == u32::MAX {
        None
    } else {
        Some(sts & logic::STS_HCH != 0)
    };
    (halted, Some((h.released, h.smi_off)))
}

/// Relay 706 F6: E11's bus-mastering-first quiesce, run in OT-132's early
/// phase (`quiesce::quiesce_all`, before `iommu::init`), so no EHCI or
/// companion can DMA while VT-d turns firmware's translation off and its
/// own on. Only on a row VT-d will drive; elsewhere E1's path is unchanged
/// and runs from `init`.
#[cfg(feature = "vtd")]
pub fn defer_early() {
    if !matches!(plan(crate::drivers::dma_isolation::state()), Plan::Defer) {
        return;
    }
    let found = find_all();
    if found.is_empty() {
        return;
    }
    EARLY.store(true, Ordering::Release);
    defer(found);
}

/// What `usb::init` does with the controllers, read from the §6 table
/// (EHCI is "as xHCI"): fenced means deferred until VT-d has fenced it
/// (trap E11), arena-only runs now, anything else is refused.
#[cfg(feature = "vtd")]
enum Plan {
    Run,
    Defer,
    Refuse(&'static str),
}

#[cfg(feature = "vtd")]
fn plan(state: crate::drivers::dma_isolation_logic::Isolation) -> Plan {
    use crate::drivers::vtd_policy_logic::{Action, Class, action};
    match action(state, Class::UsbBound) {
        Action::Fence => Plan::Defer,
        Action::ArenaOnly => Plan::Run,
        a => Plan::Refuse(a.line()),
    }
}

/// The early phase ran E11 for every EHCI found (relay 706 F6).
#[cfg(feature = "vtd")]
static EARLY: AtomicBool = AtomicBool::new(false);

/// Gate read-back (relay 706 F6): E11's defer ran before VT-d init.
#[cfg(feature = "vtd")]
static DEFERRED_BEFORE_VTD: AtomicBool = AtomicBool::new(false);

/// Whether E11's defer ran before VT-d init (gate read-back).
#[cfg(all(feature = "vtd", feature = "neo-test"))]
pub fn deferred_before_vtd() -> bool {
    DEFERRED_BEFORE_VTD.load(Ordering::Acquire)
}

/// Bring up every EHCI controller. Called from `usb::init`.
pub fn init() {
    let found: Vec<PciDeviceId> = pci::enumerate_all()
        .into_iter()
        .filter(|d| {
            d.class_code == CLASS_SERIAL_BUS
                && d.subclass == SUBCLASS_USB
                && d.prog_if == PROGIF_EHCI
        })
        .take(MAX_CONTROLLERS)
        .collect();
    if found.is_empty() {
        return;
    }
    // I-14: read the machine-wide isolation state before any controller
    // gets bus mastering (review 508 on #168).
    let state = crate::drivers::dma_isolation::state();
    #[cfg(not(feature = "vtd"))]
    if let Err(why) = logic::isolation_verdict(state) {
        crate::serial_println!(
            "ehci: {} controller(s) found - not driven: {}",
            found.len(),
            why
        );
        REFUSED.store(found.len(), Ordering::SeqCst);
        return;
    }
    #[cfg(feature = "vtd")]
    match plan(state) {
        Plan::Run => {}
        Plan::Refuse(why) => {
            // Relay 707 F3: a controller the early phase deferred has bus
            // mastering read back 0 already (or was reported UNCONTAINED);
            // any other is cleared by the refusal sweep before this runs.
            let early = EARLY.load(Ordering::Acquire);
            DEFERRED.lock().clear();
            crate::serial_println!(
                "ehci: {} controller(s) found - not driven: {} (bus mastering cleared {})",
                found.len(),
                why,
                if early {
                    "before VT-d"
                } else {
                    "by the refusal sweep"
                }
            );
            REFUSED.store(found.len(), Ordering::SeqCst);
            return;
        }
        Plan::Defer => {
            if !EARLY.load(Ordering::Acquire) {
                defer(found);
            }
            return;
        }
    }
    crate::serial_println!(
        "ehci: isolation={} - DMA in the fenced arena only",
        state.name()
    );
    let _ = dma_arena::init(ARENA_PAGES);
    let Some((base, len)) = dma_arena::bounds() else {
        crate::serial_println!("ehci: dma arena unavailable - refusing unfenced bring-up");
        return;
    };
    for dev in found {
        let (b, d, f) = dev.bdf();
        #[cfg(not(feature = "vtd"))]
        let brought = bring_up(dev, base, len);
        #[cfg(feature = "vtd")]
        let brought = bring_up(dev, base, len, None);
        match brought {
            Ok(index) => port_scan(index),
            Err(reason) => {
                crate::serial_println!("ehci: {:02x}:{:02x}.{} not driven: {}", b, d, f, reason);
            }
        }
        crate::log::flush();
    }
}

/// PCI configuration space through the kernel's config mechanism: the
/// deferred path's only access before the fence (trap E11).
#[cfg(feature = "vtd")]
struct PciConfig;

#[cfg(feature = "vtd")]
impl logic::ConfigSpace for PciConfig {
    fn read16(&mut self, bus: u8, device: u8, function: u8, offset: u8) -> u16 {
        pci::config_read16_bdf(bus, device, function, offset)
    }
    fn write16(&mut self, bus: u8, device: u8, function: u8, offset: u8, value: u16) {
        pci::config_write16_bdf(bus, device, function, offset, value)
    }
    fn read32(&mut self, bus: u8, device: u8, function: u8, offset: u8) -> u32 {
        pci::config_read32_bdf(bus, device, function, offset)
    }
}

/// Controllers waiting for VT-d (trap E11), bus mastering already cleared.
#[cfg(feature = "vtd")]
static DEFERRED: Mutex<Vec<PciDeviceId>> = Mutex::new(Vec::new());

/// A requester's source-id: `bus << 8 | device << 3 | function`.
#[cfg(feature = "vtd")]
fn source_id(dev: PciDeviceId) -> u16 {
    let (b, d, f) = dev.bdf();
    ((b as u16) << 8) | ((d as u16) << 3) | f as u16
}

/// Trap E11, before VT-d: per controller, clear bus mastering and read it
/// back first, then quiesce its companions (E13). Config space only: no
/// register write, no handoff, no reset, no DMA structure.
#[cfg(feature = "vtd")]
fn defer(found: Vec<PciDeviceId>) {
    DEFERRED_BEFORE_VTD.store(
        crate::drivers::iommu::outcome().is_none(),
        Ordering::Release,
    );
    let bdfs: Vec<(u8, u8, u8)> = found.iter().map(|d| d.bdf()).collect();
    logic::defer_all(&mut PciConfig, &bdfs, |(b, d, f), outcome| {
        let Some(&dev) = found.iter().find(|x| x.bdf() == (b, d, f)) else {
            return;
        };
        match outcome {
            Ok((companions, n)) => {
                for (cf, kind) in &companions[..n] {
                    crate::serial_println!(
                        "ehci: companion {:02x}:{:02x}.{} {} bme=0 (unclaimed)",
                        b,
                        d,
                        cf,
                        kind.name()
                    );
                }
                // Relay 724 F6: Q1-Q4 too, before VT-d's first write.
                let (halted, handoff) = quiesce_registers(dev);
                EARLY_QUIESCE.lock().push(EarlyQuiesce {
                    bdf: (b, d, f),
                    bme_off: true,
                    halted,
                    handoff,
                    before_vtd: crate::drivers::iommu::outcome().is_none(),
                });
                if halted != Some(true) {
                    crate::serial_println!(
                        "ehci: {:02x}:{:02x}.{} quiesce-failed:halt (halted={:?} handoff={:?}): never driven, identity, bme=0 sid={:#06x}",
                        b,
                        d,
                        f,
                        halted,
                        handoff,
                        source_id(dev)
                    );
                    REFUSED.fetch_add(1, Ordering::SeqCst);
                    return;
                }
                crate::serial_println!(
                    "ehci: {:02x}:{:02x}.{} deferred until VT-d: isolation=remapping bme=0 halted=yes handoff={:?} sid={:#06x}",
                    b,
                    d,
                    f,
                    handoff,
                    source_id(dev)
                );
                DEFERRED.lock().push(dev);
            }
            Err(refusal) => {
                EARLY_QUIESCE.lock().push(EarlyQuiesce {
                    bdf: (b, d, f),
                    bme_off: false,
                    halted: None,
                    handoff: None,
                    before_vtd: crate::drivers::iommu::outcome().is_none(),
                });
                let what = match refusal {
                    logic::QuiesceRefusal::EhciBmeStuck => "bme=stuck",
                    logic::QuiesceRefusal::CompanionBmeStuck(_) => "companion bme=stuck",
                };
                // Relay 707 F3: a bit that won't clear is the uncontained row.
                crate::serial_println!(
                    "ehci: {:02x}:{:02x}.{} UNCONTAINED (bus mastering won't clear): isolation=remapping {} ({:?}) sid={:#06x}",
                    b,
                    d,
                    f,
                    what,
                    refusal,
                    source_id(dev)
                );
                REFUSED.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
}

/// Trap E11, after `iommu::init`: each deferred controller runs only once
/// translation is on and its own requester is in the fence domain; with an
/// RMRR scoped to it (E12, never mapped), only after a confirmed handoff.
/// Bus mastering is granted after the reset, inside `bring_up`.
#[cfg(feature = "vtd")]
pub fn init_after_iommu() {
    use crate::drivers::iommu;
    let mut deferred: Vec<PciDeviceId> = core::mem::take(&mut *DEFERRED.lock());
    if deferred.is_empty() {
        return;
    }
    // Relay 724 F6: past the driver's cap, a quiesced controller is not
    // driven; where the table blocks an unbound USB controller, it is
    // blocked.
    if deferred.len() > MAX_CONTROLLERS {
        use crate::drivers::vtd_policy_logic::{Action, Class, action};
        let blocking =
            action(crate::drivers::dma_isolation::state(), Class::UsbUnbound) == Action::Blocked;
        for dev in deferred.split_off(MAX_CONTROLLERS) {
            let (b, d, f) = dev.bdf();
            let blocked = blocking && iommu::block_source_id(source_id(dev));
            crate::serial_println!(
                "ehci: {:02x}:{:02x}.{} beyond the driver's {} controllers: quiesced, not driven, blocked={} domain={}",
                b,
                d,
                f,
                MAX_CONTROLLERS,
                blocked,
                iommu::domain_name(iommu::context_domain(source_id(dev)))
            );
        }
    }
    let _ = dma_arena::init(ARENA_PAGES);
    let Some((base, len)) = dma_arena::bounds() else {
        crate::serial_println!("ehci: dma arena unavailable - deferred controllers refused");
        REFUSED.fetch_add(deferred.len(), Ordering::SeqCst);
        return;
    };
    for dev in deferred {
        let (b, d, f) = dev.bdf();
        let sid = source_id(dev);
        let rmrrs = crate::acpi::with_dmar(|info| {
            info.rmrrs_for_source_id(sid, |bus, device, function| {
                crate::acpi::dmar_logic::pci_bridge_secondary_bus(|offset| {
                    pci::config_read32_bdf(bus, device, function, offset)
                })
            })
        })
        .flatten();
        // An RMRR whose scopes can't be resolved might be reserved for this
        // controller (trap E12), so it is refused: bus mastering stays 0, as
        // the deferred quiesce left it.
        let Some(rmrrs) = rmrrs else {
            crate::serial_println!(
                "ehci: {:02x}:{:02x}.{} not driven: rmrr=unresolved (a scope list cut short or a bridge unread) sid={:#06x}",
                b,
                d,
                f,
                sid
            );
            REFUSED.fetch_add(1, Ordering::SeqCst);
            continue;
        };
        for (rb, rl) in &rmrrs {
            crate::serial_println!(
                "ehci: rmrr [{:#x},{:#x}] scoped to sid={:#06x} - not mapped (trap E12)",
                rb,
                rl,
                sid
            );
        }
        let enabled = iommu::enabled();
        // The `usb_ehci_vtd_nofence` negative control skips the fence call, so
        // its (c2) leg must see no fault; nothing else ever builds this.
        #[cfg(feature = "neo-test-usb-ehci-vtd-nofence")]
        let fenced = enabled;
        #[cfg(not(feature = "neo-test-usb-ehci-vtd-nofence"))]
        let fenced = enabled && iommu::fence_source_id(sid);
        if let Err(why) = logic::fence_verdict(enabled, fenced) {
            crate::serial_println!(
                "ehci: {:02x}:{:02x}.{} not driven: isolation=remapping {} sid={:#06x}",
                b,
                d,
                f,
                why,
                sid
            );
            REFUSED.fetch_add(1, Ordering::SeqCst);
            continue;
        }
        crate::serial_println!(
            "ehci: {:02x}:{:02x}.{} fenced sid={:#06x} rmrr={}",
            b,
            d,
            f,
            sid,
            rmrrs.len()
        );
        #[cfg(feature = "neo-test")]
        FENCED.fetch_add(1, Ordering::SeqCst);
        match bring_up(dev, base, len, Some(!rmrrs.is_empty())) {
            Ok(index) => port_scan(index),
            Err(reason) => {
                crate::serial_println!("ehci: {:02x}:{:02x}.{} not driven: {}", b, d, f, reason);
                REFUSED.fetch_add(1, Ordering::SeqCst);
            }
        }
        crate::log::flush();
    }
}

/// Controllers that reached the fence and passed it (the `usb_ehci_vtd`
/// scenario).
#[cfg(feature = "neo-test")]
static FENCED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// See [`FENCED`].
#[cfg(feature = "neo-test")]
pub fn fenced() -> usize {
    FENCED.load(Ordering::SeqCst)
}

/// Controllers found but refused by the isolation state.
static REFUSED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// The (c2) poke (`usb_ehci_vtd`): point controller `ctrl`'s async schedule at
/// `phys`, a page outside the arena, so its next fetch is DMA the fence must
/// fault. The async schedule is paused (and confirmed off) around the write.
#[cfg(feature = "neo-test")]
pub fn point_async_at(ctrl: usize, phys: u64) -> bool {
    let op = CONTROLLERS.lock()[ctrl].op;
    let _cmd = CMD_LOCK.lock();
    let mut regs = Mmio(op);
    if !logic::pause(&mut regs, logic::Schedule::Async) {
        return false;
    }
    mmio_write32(op, logic::OP_ASYNCLISTADDR, phys as u32);
    logic::resume(&mut regs, logic::Schedule::Async)
}

/// Controllers the isolation state refused (the `usb_ehci_iommu` scenario).
#[cfg(feature = "neo-test")]
pub fn refused() -> usize {
    REFUSED.load(Ordering::SeqCst)
}

/// Controllers running now (one stopped after a failure no longer counts).
#[allow(dead_code)] // usb_ehci_hs scenario
pub fn controllers() -> usize {
    let n = CONTROLLERS.lock().len();
    (0..n).filter(|&i| !DEAD[i].load(Ordering::SeqCst)).count()
}

/// Bring one controller up. `deferred` is `None` on E1's path (no IOMMU, or one
/// we don't drive), which is unchanged: bus mastering first. On the deferred
/// path (trap E11) it is `Some(rmrr_scoped)`: the requester is already in the
/// fence domain, bus mastering is still 0, the handoff must pass
/// `handoff_verdict`, and bus mastering is granted only after the reset.
fn bring_up(
    dev: PciDeviceId,
    arena_base: u64,
    arena_len: u64,
    #[cfg(feature = "vtd")] deferred: Option<bool>,
) -> Result<usize, &'static str> {
    let (bus, device, function) = dev.bdf();
    let base = pci::map_bar_region(dev, 0, 0, BAR_WINDOW).ok_or("bar0 map failed")?;
    #[cfg(not(feature = "vtd"))]
    pci::enable_memory_and_bus_mastering(dev);
    #[cfg(feature = "vtd")]
    if deferred.is_none() {
        pci::enable_memory_and_bus_mastering(dev);
    } else {
        pci::enable_memory_decode(dev);
    }
    let caplength = (mmio_read32(base, logic::CAP_CAPLENGTH) & 0xff) as usize;
    let hcs = logic::hcs_params(mmio_read32(base, logic::CAP_HCSPARAMS));
    let hcc = logic::hcc_params(mmio_read32(base, logic::CAP_HCCPARAMS));
    let seg = match logic::addressing(arena_base, arena_len, hcc.addr64) {
        Ok(seg) => seg,
        Err(logic::AddressingRefusal::AboveFourGib) => {
            crate::serial_println!(
                "ehci: arena at {:#x} is above 4 GiB and the controller is 32-bit only (trap E6)",
                arena_base
            );
            return Err("cannot reach the dma arena");
        }
        Err(logic::AddressingRefusal::SpansSegments) => {
            return Err("dma arena spans a 4 GiB boundary");
        }
    };
    crate::serial_println!(
        "ehci: found {:02x}:{:02x}.{} {:04x}:{:04x} ports={} ppc={} companions={} addr64={} eecp={:#x} arena={:#x} seg={}",
        bus,
        device,
        function,
        dev.vendor_id,
        dev.device_id,
        hcs.ports,
        hcs.port_power_control,
        hcs.companions,
        hcc.addr64,
        hcc.eecp,
        arena_base,
        hi(seg),
    );
    #[cfg(not(feature = "vtd"))]
    legacy_handoff(dev, hcc.eecp);
    #[cfg(feature = "vtd")]
    match deferred {
        None => legacy_handoff(dev, hcc.eecp),
        Some(rmrr_scoped) => {
            let h = legacy_handoff_confirmed(dev, hcc.eecp);
            logic::handoff_verdict(rmrr_scoped, h.released, h.smi_off)?;
        }
    }

    let op = base + caplength as u64;
    let mut regs = Mmio(op);
    // Halt, then reset; a reset leaves the controller halted, so the `?`
    // refusals below (arena pages) never leave it running.
    logic::halt_and_reset(&mut regs).map_err(|f| refusal(&mut regs, f))?;
    #[cfg(feature = "vtd")]
    if deferred.is_some() {
        // Trap E11: bus mastering only now, on a halted, reset controller
        // whose requester is in the fence domain.
        pci::enable_memory_and_bus_mastering(dev);
        crate::serial_println!(
            "ehci: {:02x}:{:02x}.{} bus mastering granted after the fence and the reset",
            bus,
            device,
            function
        );
    }

    // The periodic schedule: 1024 entries, every one at the dummy QH (E1).
    let (dummy, dummy_addr) = arena_page()?;
    dma_write32(&dummy, logic::QH_HLINK, logic::LINK_TERMINATE);
    dma_write32(
        &dummy,
        logic::QH_OVERLAY + logic::QTD_NEXT,
        logic::LINK_TERMINATE,
    );
    dma_write32(
        &dummy,
        logic::QH_OVERLAY + logic::QTD_ALT_NEXT,
        logic::LINK_TERMINATE,
    );
    let (frame_list, frame_list_addr) = arena_page()?;
    let mut entries = [0u32; logic::FRAME_LIST_ENTRIES];
    logic::fill_frame_list(&mut entries, lo(seg, dummy_addr.phys()));
    for (i, e) in entries.iter().enumerate() {
        dma_write32(&frame_list, i * 4, *e);
    }

    // The asynchronous ring: one empty head-of-reclamation QH linked to itself.
    let (async_head, async_addr) = arena_page()?;
    let head_lo = lo(seg, async_addr.phys());
    dma_write32(&async_head, logic::QH_HLINK, logic::link_qh(head_lo));
    dma_write32(
        &async_head,
        logic::QH_CHARS,
        logic::qh_chars(logic::EndpointChars {
            address: 0,
            endpoint: 0,
            speed: Eps::High,
            toggle_from_qtd: false,
            head_of_list: true,
            max_packet: 64,
            nak_reload: 0,
        }),
    );
    dma_write32(&async_head, logic::QH_CAPS, logic::qh_caps(0, 0, 0, 0));
    dma_write32(
        &async_head,
        logic::QH_OVERLAY + logic::QTD_NEXT,
        logic::LINK_TERMINATE,
    );
    dma_write32(
        &async_head,
        logic::QH_OVERLAY + logic::QTD_ALT_NEXT,
        logic::LINK_TERMINATE,
    );
    // Halted, so the controller never executes the empty head.
    dma_write32(
        &async_head,
        logic::QH_OVERLAY + logic::QTD_TOKEN,
        logic::QTD_HALTED,
    );

    compiler_fence(Ordering::SeqCst);
    mmio_write32(op, logic::OP_CTRLDSSEGMENT, hi(seg));
    mmio_write32(op, logic::OP_USBINTR, 0);
    mmio_write32(
        op,
        logic::OP_PERIODICLISTBASE,
        lo(seg, frame_list_addr.phys()),
    );
    mmio_write32(op, logic::OP_ASYNCLISTADDR, head_lo);
    // Run, then both schedules, each confirmed (trap E5). A failure stops
    // the controller again: a refused bring-up never leaves it running.
    if let Err(f) = logic::start(&mut regs) {
        if !f.halted {
            // The base registers still point at these pages and the halt
            // was not confirmed: never return them to the arena.
            core::mem::forget(dummy);
            core::mem::forget(frame_list);
            core::mem::forget(async_head);
        }
        return Err(refusal(&mut regs, f));
    }
    // Route every port to this controller (trap E7: no companion to hand
    // anything to when N_CC = 0).
    mmio_write32(op, logic::OP_CONFIGFLAG, logic::CONFIGFLAG_CF);
    if hcs.port_power_control {
        for port in 1..=hcs.ports {
            let v = mmio_read32(op, logic::op_portsc(port));
            mmio_write32(
                op,
                logic::op_portsc(port),
                logic::portsc_write(v, logic::PS_PP, 0, 0),
            );
        }
    }
    // Power-on to power-good (USB 2.0 §11.11, hub descriptor bPwrOn2PwrGood
    // is typically 20 ms on root ports).
    spin_ms(20);

    let mut list = CONTROLLERS.lock();
    list.push(Controller {
        op,
        seg,
        async_head,
        dummy,
        _frame_list: frame_list,
        keep: Vec::new(),
        next_address: 1,
    });
    let index = list.len() - 1;
    drop(list);
    crate::serial_println!(
        "ehci: controller {} running ports={} frame_list=dummy-qh(all 1024)",
        index,
        hcs.ports
    );
    PORTS.lock().push(hcs.ports);
    Ok(index)
}

/// Each controller's port count, by index.
static PORTS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Trap E2: take the controller from the BIOS, then turn its SMIs off.
fn legacy_handoff(dev: PciDeviceId, eecp: u8) {
    let mut offset = eecp;
    let mut hops = 0;
    while offset >= 0x40 && hops < 16 {
        let cap = pci::config_read32(dev, offset);
        if (cap & 0xff) as u8 == logic::EC_ID_LEGACY {
            let bios_before = cap & logic::LEGSUP_BIOS_OWNED != 0;
            pci::config_write32(dev, offset, cap | logic::LEGSUP_OS_OWNED);
            let released = wait_ms(logic::HANDOFF_TIMEOUT_MS, || {
                pci::config_read32(dev, offset) & logic::LEGSUP_BIOS_OWNED == 0
            });
            if !released {
                // Take it anyway (as every driver does), and say so.
                let v = pci::config_read32(dev, offset);
                pci::config_write32(
                    dev,
                    offset,
                    (v & !logic::LEGSUP_BIOS_OWNED) | logic::LEGSUP_OS_OWNED,
                );
            }
            // SMI enables (15:0) off; the change bits (31:29) are
            // write-1-to-clear.
            pci::config_write32(dev, offset + logic::LEGCTLSTS_OFFSET, 0xe000_0000);
            crate::serial_println!(
                "ehci: handoff bios_owned_before={} released={} smi=off",
                bios_before,
                released
            );
            return;
        }
        offset = ((cap >> 8) & 0xff) as u8;
        hops += 1;
    }
}

/// The confirmed BIOS handoff, for the deferred path only (trap E12): the same
/// steps as [`legacy_handoff`], over `logic::confirmed_handoff`, which also
/// reads back the SMI enables and tells a clean end of the capability chain
/// from a malformed one (relay 654). E1's own path keeps `legacy_handoff`
/// unchanged.
#[cfg(feature = "vtd")]
fn legacy_handoff_confirmed(dev: PciDeviceId, eecp: u8) -> logic::HandoffResult {
    struct Regs(PciDeviceId);
    impl logic::LegacyRegs for Regs {
        fn read32(&mut self, offset: u8) -> u32 {
            pci::config_read32(self.0, offset)
        }
        fn write32(&mut self, offset: u8, value: u32) {
            pci::config_write32(self.0, offset, value)
        }
        fn wait_released(&mut self, offset: u8, timeout_ms: u64) -> bool {
            let dev = self.0;
            wait_ms(timeout_ms, || {
                pci::config_read32(dev, offset) & logic::LEGSUP_BIOS_OWNED == 0
            })
        }
    }
    let h = logic::confirmed_handoff(&mut Regs(dev), eecp);
    crate::serial_println!(
        "ehci: handoff cap={:?} bios_owned_before={} released={} smi_off={}",
        h.cap,
        h.bios_before,
        h.released,
        h.smi_off
    );
    h
}

// --- Endpoint queues --------------------------------------------------------------

/// One endpoint's queue head and qTD ring (see the module docs).
struct Queue {
    page: Arc<DmaBuffer>,
    page_addr: FencedDmaAddr,
    seg: Addressing,
    ctrl: usize,
    op: VirtAddr,
    schedule: logic::Schedule,
    /// The hub whose TT carries this queue's split transactions (E3).
    tt_hub: Option<u8>,
    /// Next qTD to fill.
    head: usize,
    /// Oldest qTD not yet reported complete.
    tail: usize,
    /// Bytes posted on each qTD (for the short-packet decision).
    posted: [u32; RING_QTDS],
}

impl Queue {
    /// A queue head and its qTD ring for `params` (relay 649 B2: the words
    /// and the schedule come only from `logic::queue_params`).
    fn new(ctrl: usize, params: logic::QueueParams) -> Result<Self, &'static str> {
        let (chars, caps, schedule) = (params.chars(), params.caps(), params.schedule());
        let tt_hub = params.tt_hub();
        let (seg, op) = {
            let list = CONTROLLERS.lock();
            (list[ctrl].seg, list[ctrl].op)
        };
        let (page, page_addr) = arena_page()?;
        let q = Queue {
            page,
            page_addr,
            seg,
            ctrl,
            op,
            schedule,
            tt_hub,
            head: 0,
            tail: 0,
            posted: [0; RING_QTDS],
        };
        for i in 0..RING_QTDS {
            let at = q.qtd_offset(i);
            dma_write32(&q.page, at + logic::QTD_NEXT, q.qtd_lo((i + 1) % RING_QTDS));
            dma_write32(&q.page, at + logic::QTD_ALT_NEXT, logic::LINK_TERMINATE);
            dma_write32(&q.page, at + logic::QTD_TOKEN, 0);
        }
        dma_write32(&q.page, logic::QH_HLINK, logic::LINK_TERMINATE);
        dma_write32(&q.page, logic::QH_CHARS, chars);
        dma_write32(&q.page, logic::QH_CAPS, caps);
        dma_write32(&q.page, logic::QH_CUR_QTD, 0);
        // Overlay: idle (not active, not halted), next = qTD 0.
        dma_write32(&q.page, logic::QH_OVERLAY + logic::QTD_NEXT, q.qtd_lo(0));
        dma_write32(
            &q.page,
            logic::QH_OVERLAY + logic::QTD_ALT_NEXT,
            logic::LINK_TERMINATE,
        );
        dma_write32(&q.page, logic::QH_OVERLAY + logic::QTD_TOKEN, 0);
        Ok(q)
    }

    fn qtd_offset(&self, i: usize) -> usize {
        QTD_BASE + i * QTD_STRIDE
    }

    fn qtd_lo(&self, i: usize) -> u32 {
        lo(self.seg, self.page_addr.phys() + self.qtd_offset(i) as u64) & !0x1f
    }

    fn qh_lo(&self) -> u32 {
        lo(self.seg, self.page_addr.phys())
    }

    fn in_flight(&self) -> usize {
        (self.head + RING_QTDS - self.tail) % RING_QTDS
    }

    /// Queue one transfer; returns its ring slot, or None when the ring is full.
    fn push(&mut self, pid: Pid, phys: u64, len: u32, toggle: bool, ioc: bool) -> Option<usize> {
        if self.in_flight() >= RING_QTDS - 1 {
            return None;
        }
        let buffers = logic::qtd_buffers(lo(self.seg, phys), len)?;
        let i = self.head;
        let at = self.qtd_offset(i);
        for (k, b) in buffers.iter().enumerate() {
            dma_write32(&self.page, at + logic::QTD_BUFFER0 + 4 * k, *b);
            dma_write32(&self.page, at + logic::QTD_BUFFER_HI0 + 4 * k, hi(self.seg));
        }
        dma_write32(&self.page, at + logic::QTD_ALT_NEXT, logic::LINK_TERMINATE);
        self.posted[i] = len;
        compiler_fence(Ordering::SeqCst);
        // Active last: the controller may run it from this write on.
        dma_write32(
            &self.page,
            at + logic::QTD_TOKEN,
            logic::qtd_token(pid, len, toggle, ioc),
        );
        self.head = (i + 1) % RING_QTDS;
        Some(i)
    }

    /// The oldest transfer, if the controller has retired it.
    fn pop(&mut self) -> Option<super::host::Completion> {
        if self.tail == self.head {
            return None;
        }
        let i = self.tail;
        let token = dma_read32(&self.page, self.qtd_offset(i) + logic::QTD_TOKEN);
        let code = logic::qtd_completion(token, self.posted[i])?;
        self.tail = (i + 1) % RING_QTDS;
        Some(super::host::Completion {
            index: Some(i),
            code,
            residue: logic::qtd_residue(token),
        })
    }

    /// Recovery after a halt or a timeout: drop whatever is queued and
    /// restart the queue head idle at the next free qTD (data toggle back to
    /// 0). The descriptors are rewritten only while this queue's schedule is
    /// paused and confirmed off, so never under the controller (review 508
    /// on #168). If the pause isn't confirmed, the controller is stopped and
    /// nothing is rewritten.
    fn reset(&mut self) -> Result<(), &'static str> {
        if !healthy(self.ctrl, self.op) {
            return Err("controller stopped");
        }
        let cmd = CMD_LOCK.lock();
        let mut regs = Mmio(self.op);
        if !logic::pause(&mut regs, self.schedule) {
            drop(cmd);
            kill(self.ctrl, self.op, "schedule would not pause");
            return Err("controller stopped");
        }
        for i in 0..RING_QTDS {
            dma_write32(&self.page, self.qtd_offset(i) + logic::QTD_TOKEN, 0);
        }
        self.tail = self.head;
        compiler_fence(Ordering::SeqCst);
        dma_write32(&self.page, logic::QH_OVERLAY + logic::QTD_TOKEN, 0);
        dma_write32(
            &self.page,
            logic::QH_OVERLAY + logic::QTD_NEXT,
            self.qtd_lo(self.head),
        );
        compiler_fence(Ordering::SeqCst);
        if !logic::resume(&mut regs, self.schedule) {
            drop(cmd);
            kill(self.ctrl, self.op, "schedule would not resume");
            return Err("controller stopped");
        }
        Ok(())
    }

    /// Set EP0's max packet size once the device descriptor gives it.
    fn set_max_packet(&self, max_packet: u16) {
        let chars = dma_read32(&self.page, logic::QH_CHARS);
        dma_write32(
            &self.page,
            logic::QH_CHARS,
            (chars & !(0x7ff << 16)) | (u32::from(max_packet & 0x7ff) << 16),
        );
    }

    fn set_address(&self, address: u8) {
        let chars = dma_read32(&self.page, logic::QH_CHARS);
        dma_write32(
            &self.page,
            logic::QH_CHARS,
            (chars & !0x7f) | u32::from(address & 0x7f),
        );
    }
}

/// Link `queue` after the controller's async head (control and bulk) or
/// after the periodic dummy (interrupt). One 32-bit store publishes it.
fn link(queue: &Queue) {
    let mut list = CONTROLLERS.lock();
    let c = &mut list[queue.ctrl];
    c.keep.push(queue.page.clone());
    let after = match queue.schedule {
        logic::Schedule::Periodic => &c.dummy,
        logic::Schedule::Async => &c.async_head,
    };
    dma_write32(
        &queue.page,
        logic::QH_HLINK,
        dma_read32(after, logic::QH_HLINK),
    );
    compiler_fence(Ordering::SeqCst);
    dma_write32(after, logic::QH_HLINK, logic::link_qh(queue.qh_lo()));
}

// --- Devices --------------------------------------------------------------------

/// A claimed high-speed device: its control queue and data page.
pub struct Device {
    ctrl: usize,
    pub address: u8,
    ep0: Queue,
    data: Arc<DmaBuffer>,
    data_addr: FencedDmaAddr,
    seg: Addressing,
    /// Speed, and the TT a full/low-speed device is reached through (E3).
    target: logic::Target,
}

/// One configured bulk or interrupt endpoint.
pub struct Pipe {
    queue: Queue,
    pid: Pid,
}

impl Device {
    fn new(ctrl: usize, target: logic::Target) -> Result<Self, &'static str> {
        let seg = CONTROLLERS.lock()[ctrl].seg;
        let ep0 = Queue::new(
            ctrl,
            logic::queue_params(target, 0, logic::QueueEndpoint::Control),
        )?;
        let (data, data_addr) = arena_page()?;
        link(&ep0);
        keep(ctrl, &data);
        Ok(Device {
            ctrl,
            address: 0,
            ep0,
            data,
            data_addr,
            seg,
            target,
        })
    }

    /// One control transfer: SETUP, an optional data stage of `len` bytes
    /// (IN when `bm_request_type` bit 7 is set), and the status stage.
    fn control(
        &mut self,
        setup: [u8; 8],
        len: usize,
        out: Option<&[u8]>,
    ) -> Result<usize, &'static str> {
        if len > CONTROL_MAX {
            return Err("control transfer too long");
        }
        if !healthy(self.ctrl, self.ep0.op) {
            return Err("controller stopped");
        }
        if tt_blocked(self.ctrl, self.ep0.tt_hub) {
            return Err("translator blocked (CLEAR_TT_BUFFER failed)");
        }
        let dir_in = setup[0] & 0x80 != 0;
        for (i, b) in setup.iter().enumerate() {
            // SAFETY: the data page is exclusively ours; 8 < 4096.
            unsafe { core::ptr::write_volatile(self.data.as_mut_ptr().add(i), *b) };
        }
        if let Some(bytes) = out {
            for (i, b) in bytes.iter().take(len).enumerate() {
                // SAFETY: CONTROL_DATA + len <= 4096 (checked above).
                unsafe {
                    core::ptr::write_volatile(self.data.as_mut_ptr().add(CONTROL_DATA + i), *b)
                };
            }
        }
        if self.ep0.in_flight() != 0 {
            self.ep0.reset()?;
        }
        let base = self.data_addr.phys();
        self.ep0
            .push(Pid::Setup, base, 8, false, false)
            .ok_or("control ring full")?;
        let mut data_slot = None;
        if len > 0 {
            let pid = if dir_in { Pid::In } else { Pid::Out };
            data_slot = Some(
                self.ep0
                    .push(pid, base + CONTROL_DATA as u64, len as u32, true, false)
                    .ok_or("control ring full")?,
            );
        }
        // Status: the opposite direction (IN when there was no data stage).
        let status_pid = if len > 0 && dir_in { Pid::Out } else { Pid::In };
        let status = self
            .ep0
            .push(status_pid, base, 0, true, true)
            .ok_or("control ring full")?;
        let at = self.ep0.qtd_offset(status);
        let page = self.ep0.page.clone();
        let (ctrl, op) = (self.ctrl, self.ep0.op);
        let finished = wait_ms(CONTROL_TIMEOUT_MS, || {
            let t = dma_read32(&page, at + logic::QTD_TOKEN);
            // Done when the status stage retired, anything halted, or the
            // controller failed.
            t & logic::QTD_ACTIVE == 0 || self_halted(&page) || !healthy(ctrl, op)
        });
        if !healthy(ctrl, op) {
            return Err("controller stopped");
        }
        let mut transferred = 0;
        let mut result = Ok(());
        while let Some(c) = self.ep0.pop() {
            if c.code != super::host::CC_SUCCESS && c.code != super::host::CC_SHORT_PACKET {
                result = Err("control transfer failed");
            }
            if c.index.is_some() && c.index == data_slot {
                transferred = len.saturating_sub(c.residue as usize);
            }
        }
        let end = logic::control_end(
            self.ep0.tt_hub.is_some(),
            finished,
            self.ep0.in_flight(),
            result.is_err(),
        );
        if end.reset_queue {
            self.ep0.reset()?;
        }
        if end.recover_tt {
            recover_tt(&self.ep0, true, dir_in);
        }
        if end.reset_queue {
            return Err(if finished {
                "control transfer halted"
            } else {
                "control transfer timed out"
            });
        }
        result.map(|()| transferred)
    }

    pub fn control_read(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
        len: u16,
        out: &mut [u8],
    ) -> Result<(), &'static str> {
        let setup = setup_packet(bm_request_type, b_request, w_value, w_index, len);
        let got = self.control(setup, len as usize, None)?;
        for (i, b) in out.iter_mut().enumerate().take(got.min(len as usize)) {
            // SAFETY: CONTROL_DATA + i < 4096.
            *b = unsafe { core::ptr::read_volatile(self.data.as_mut_ptr().add(CONTROL_DATA + i)) };
        }
        Ok(())
    }

    pub fn control_no_data(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
    ) -> Result<(), &'static str> {
        self.control(
            setup_packet(bm_request_type, b_request, w_value, w_index, 0),
            0,
            None,
        )
        .map(|_| ())
    }

    pub fn control_write(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let len = data.len().min(64);
        self.control(
            setup_packet(bm_request_type, b_request, w_value, w_index, len as u16),
            len,
            Some(data),
        )
        .map(|_| ())
    }

    pub fn read_string(&mut self, index: u8, out: &mut [u8; 64]) -> Result<(), &'static str> {
        self.control_read(0x80, 6, 0x0300 | u16::from(index), 0x0409, 64, out)
    }

    /// One queue per endpoint, in order: bulk ones on the async ring,
    /// interrupt ones on the periodic schedule (every frame, microframe 0).
    /// This device's place on the bus, as the host seam carries it
    /// (`usb::host::Link`): its address, speed and, below high speed, the TT
    /// (the hub's USB address and port).
    pub fn link(&self) -> super::host::Link {
        super::host::Link {
            address: self.address,
            speed: match self.target.speed {
                Eps::High => super::UsbSpeed::High,
                Eps::Full => super::UsbSpeed::Full,
                Eps::Low => super::UsbSpeed::Low,
            },
            tt: self.target.split().then_some(super::host::TtPort {
                hub: self.target.hub_addr,
                port: self.target.hub_port,
            }),
        }
    }

    pub fn configure_endpoints(
        &mut self,
        endpoints: &[super::UsbEndpoint],
    ) -> Result<Vec<Pipe>, &'static str> {
        // Every queue head is built from the seam's Link (review 485): the
        // address, the speed and, below high speed, the TT for split
        // transactions.
        let seam = self.link();
        let speed = match seam.speed {
            super::UsbSpeed::High => Eps::High,
            super::UsbSpeed::Low => Eps::Low,
            _ => Eps::Full,
        };
        let target = logic::Target::from_link(speed, seam.tt.map(|t| (t.hub, t.port)))
            .ok_or("a full/low-speed device with no transaction translator")?;
        let mut pipes = Vec::new();
        for ep in endpoints {
            if !ep.is_bulk() && !ep.is_interrupt() {
                return Err("only bulk and interrupt endpoints are driven");
            }
            let ep_kind = if ep.is_interrupt() {
                logic::QueueEndpoint::Interrupt {
                    endpoint: ep.number(),
                    max_packet: ep.max_packet,
                }
            } else {
                logic::QueueEndpoint::Bulk {
                    endpoint: ep.number(),
                    max_packet: ep.max_packet,
                }
            };
            let queue = Queue::new(
                self.ctrl,
                logic::queue_params(target, seam.address, ep_kind),
            )?;
            link(&queue);
            pipes.push(Pipe {
                queue,
                pid: if ep.is_in() { Pid::In } else { Pid::Out },
            });
        }
        Ok(pipes)
    }

    /// `CLEAR_FEATURE(ENDPOINT_HALT)` for the endpoint behind `pipe`.
    #[cfg(feature = "usb-storage")]
    pub fn clear_endpoint_halt(&mut self, pipe: &Pipe) -> Result<(), &'static str> {
        let ep = (dma_read32(&pipe.queue.page, logic::QH_CHARS) >> 8) & 0xf;
        let addr = ep as u16 | if matches!(pipe.pid, Pid::In) { 0x80 } else { 0 };
        self.control_no_data(0x02, 0x01, 0, addr)
    }
}

/// Whether a queue head's overlay is halted.
fn self_halted(page: &DmaBuffer) -> bool {
    dma_read32(page, logic::QH_OVERLAY + logic::QTD_TOKEN) & logic::QTD_HALTED != 0
}

fn setup_packet(bm: u8, req: u8, value: u16, index: u16, len: u16) -> [u8; 8] {
    let v = value.to_le_bytes();
    let i = index.to_le_bytes();
    let l = len.to_le_bytes();
    [bm, req, v[0], v[1], i[0], i[1], l[0], l[1]]
}

impl Pipe {
    pub fn submit(&mut self, addr: FencedDmaAddr, len: u32) -> usize {
        // Refusals are reported as a slot that never completes, so the class
        // driver's own timeout ends the wait: a full ring (a class-driver
        // bug: each posts fewer than RING_QTDS - 1), a length past the fenced
        // buffer or past one qTD's reach (review 508 on #168), or a stopped
        // controller.
        if logic::transfer_buffers(addr.len(), lo(self.queue.seg, addr.phys()), len).is_none() {
            crate::serial_println!(
                "ehci: submit of {} bytes refused: the fenced buffer is {} bytes",
                len,
                addr.len()
            );
            return RING_QTDS - 1;
        }
        if !healthy(self.queue.ctrl, self.queue.op) {
            return RING_QTDS - 1;
        }
        if tt_blocked(self.queue.ctrl, self.queue.tt_hub) {
            return RING_QTDS - 1;
        }
        self.queue
            .push(self.pid, addr.phys(), len, false, true)
            .unwrap_or(RING_QTDS - 1)
    }

    pub fn completions(&mut self) -> Vec<super::host::Completion> {
        // A host system error is noticed here too, between transfers.
        let _ = healthy(self.queue.ctrl, self.queue.op);
        let mut out = Vec::new();
        while let Some(c) = self.queue.pop() {
            out.push(c);
        }
        out
    }

    /// Restart a halted queue empty (bulk recovery, `msc`). On a stopped
    /// controller nothing is rewritten; the next transfer fails the same way.
    pub fn requeue(&mut self) {
        if self.queue.reset().is_ok() {
            recover_tt(&self.queue, false, matches!(self.pid, Pid::In));
        }
    }
}

// --- Root ports and enumeration ---------------------------------------------------

fn port_scan(ctrl: usize) {
    let (op, ports) = {
        let list = CONTROLLERS.lock();
        (list[ctrl].op, PORTS.lock()[ctrl])
    };
    for port in 1..=ports {
        let v = mmio_read32(op, logic::op_portsc(port));
        if logic::port_state(v) == logic::PortState::Empty {
            continue;
        }
        if logic::port_state(v) == logic::PortState::LowSpeed {
            crate::serial_println!(
                "ehci: controller {} port {} low-speed device: no companion controller - not driven",
                ctrl,
                port
            );
            continue;
        }
        match logic::reset_port(&mut Mmio(op), port) {
            logic::PortReset::Enabled => {}
            logic::PortReset::NotEnabled => {
                crate::serial_println!(
                    "ehci: controller {} port {} full-speed device: no companion controller - not driven",
                    ctrl,
                    port
                );
                continue;
            }
            logic::PortReset::Stuck => {
                crate::serial_println!(
                    "ehci: controller {} port {} reset did not complete (PR stuck) - not driven",
                    ctrl,
                    port
                );
                continue;
            }
        }
        if let Err(reason) = enumerate(ctrl, port) {
            crate::serial_println!(
                "ehci: controller {} port {} enumeration failed: {}",
                ctrl,
                port,
                reason
            );
        }
        crate::log::flush();
    }
}

fn enumerate(ctrl: usize, port: u8) -> Result<(), &'static str> {
    enumerate_device(ctrl, port, 0, None, logic::Target::HIGH)
}

/// Address and describe the high-speed device now answering at address 0,
/// and hand it on: a hub to [`drive_hub`], anything else to the class
/// drivers. `root_port` is the root port it hangs from; `parent` is the hub
/// address and port it sits on, if any; `depth` counts the hubs above it;
/// `target` is its speed and, below high speed, its TT (E3).
fn enumerate_device(
    ctrl: usize,
    root_port: u8,
    depth: u8,
    parent: Option<(u8, u8)>,
    target: logic::Target,
) -> Result<(), &'static str> {
    let port = root_port;
    let mut dev = Device::new(ctrl, target)?;
    let mut desc = [0u8; 18];
    if target.split() {
        // Below high speed EP0 starts at 8 bytes: read the first 8 of the
        // device descriptor for bMaxPacketSize0 (USB 2.0 §9.6.1).
        dev.control_read(0x80, 6, 0x0100, 0, 8, &mut desc)?;
        dev.ep0
            .set_max_packet(logic::ep0_max_packet(target.speed, desc[7]));
    }
    dev.control_read(0x80, 6, 0x0100, 0, 18, &mut desc)?;
    let address = {
        let mut list = CONTROLLERS.lock();
        let a = list[ctrl].next_address;
        if a > 63 {
            return Err("no device address left");
        }
        list[ctrl].next_address += 1;
        a
    };
    dev.control_no_data(0x00, 5, u16::from(address), 0)?;
    spin_ms(2); // SET_ADDRESS recovery (USB 2.0 §9.2.6.3)
    dev.ep0.set_address(address);
    dev.address = address;
    dev.control_read(0x80, 6, 0x0100, 0, 18, &mut desc)?;
    let vendor_id = u16::from_le_bytes([desc[8], desc[9]]);
    let product_id = u16::from_le_bytes([desc[10], desc[11]]);
    let (class, subclass, protocol) = (desc[4], desc[5], desc[6]);
    let num_configs = desc[17].clamp(1, 4);
    if class == hub_logic::CLASS_HUB {
        if target.split() {
            crate::serial_println!(
                "ehci: controller {} port {} address {} {:04x}:{:04x}: a full-speed hub behind a TT - not driven",
                ctrl,
                port,
                address,
                vendor_id,
                product_id
            );
            return Ok(());
        }
        return drive_hub(ctrl, root_port, depth, dev, vendor_id, product_id);
    }
    let mut configurations = Vec::new();
    for idx in 0..num_configs {
        let mut head = [0u8; 9];
        dev.control_read(0x80, 6, 0x0200 | u16::from(idx), 0, 9, &mut head)?;
        let total = u16::from_le_bytes([head[2], head[3]]).clamp(9, CONTROL_MAX as u16);
        let mut raw = alloc::vec![0u8; total as usize];
        dev.control_read(0x80, 6, 0x0200 | u16::from(idx), 0, total, &mut raw)?;
        configurations.push(super::usb_parse::parse_configuration_set(&raw));
    }
    let device = super::UsbDevice {
        slot_id: logic::host_slot_id(ctrl as u8, address),
        port,
        #[cfg(feature = "usb-hotplug")]
        route: 0,
        speed: match target.speed {
            Eps::High => super::UsbSpeed::High,
            Eps::Full => super::UsbSpeed::Full,
            Eps::Low => super::UsbSpeed::Low,
        },
        vendor_id,
        product_id,
        class,
        subclass,
        protocol,
        configurations,
    };
    match parent {
        None => {
            crate::serial_println!(
                "ehci: controller {} port {} address {} {} {:04x}:{:04x}",
                ctrl,
                port,
                address,
                speed_name(target.speed),
                vendor_id,
                product_id
            );
        }
        Some((hub, hub_port)) => {
            crate::serial_println!(
                "ehci: controller {} port {} hub {} port {} address {} {} {:04x}:{:04x}",
                ctrl,
                port,
                hub,
                hub_port,
                address,
                speed_name(target.speed),
                vendor_id,
                product_id
            );
        }
    }
    // An unclaimed device keeps its idle control queue linked (E1 does not
    // unlink: that needs the async-advance doorbell, trap E10). Its pages are
    // kept by the controller (`Controller::keep`), so dropping `dev` frees
    // nothing the controller can reach; it costs two arena pages and nothing
    // runs on it.
    let _ = super::offer_device(device, super::host::Claimed::Ehci(dev));
    Ok(())
}

fn speed_name(speed: Eps) -> &'static str {
    match speed {
        Eps::High => "high-speed",
        Eps::Full => "full-speed (split)",
        Eps::Low => "low-speed (split)",
    }
}

// --- E2: hubs ---------------------------------------------------------------------

/// Hubs on EHCI, kept for the system's lifetime: their control queues stay
/// linked, and nothing polls their status-change endpoint (no hotplug yet).
static HUBS: Mutex<Vec<Device>> = Mutex::new(Vec::new());

/// Send one hub-class request; `out` receives an IN data stage.
fn hub_request(
    dev: &mut Device,
    req: hub_logic::Request,
    out: &mut [u8],
) -> Result<(), &'static str> {
    if req.bm_request_type & 0x80 != 0 {
        dev.control_read(
            req.bm_request_type,
            req.b_request,
            req.w_value,
            req.w_index,
            req.w_length,
            out,
        )
    } else {
        dev.control_no_data(req.bm_request_type, req.b_request, req.w_value, req.w_index)
    }
}

/// A registered hub's control pipe, found in `HUBS` for each request (the
/// port walk's transport, and TT recovery's). The lock is held for one
/// request at a time, never across a child's enumeration, so a child's TT
/// recovery can reach its parent hub mid-walk.
struct HubRef {
    ctrl: usize,
    address: u8,
}

impl hub_logic::HubTransport for HubRef {
    fn request(&mut self, req: hub_logic::Request, data: &mut [u8]) -> Result<(), &'static str> {
        let mut hubs = HUBS.lock();
        let hub = hubs
            .iter_mut()
            .find(|h| h.ctrl == self.ctrl && h.address == self.address)
            .ok_or("hub not registered")?;
        hub_request(hub, req, data)
    }
    fn delay_ms(&mut self, ms: u64) {
        spin_ms(ms);
    }
    fn now_ms(&mut self) -> u64 {
        rdtsc() / cycles(1).max(1)
    }
}

/// Translators blocked after a failed CLEAR_TT_BUFFER (relay 649 B1).
static TT_BLOCKED: Mutex<logic::TtBlocks> = Mutex::new(logic::TtBlocks::new());

fn tt_blocked(ctrl: usize, hub: Option<u8>) -> bool {
    hub.is_some_and(|h| TT_BLOCKED.lock().is_blocked(ctrl as u8, h))
}

/// After an interrupted or failed control/bulk split transaction on `q`
/// (its host side already reset): CLEAR_TT_BUFFER to the parent hub. If the
/// hub doesn't accept it, the translator is blocked: every later transfer
/// through it is refused. Interrupt (periodic) queues and high-speed queues
/// have no TT buffer to clear.
fn recover_tt(q: &Queue, control: bool, dir_in: bool) {
    let Some(hub) = q.tt_hub else {
        return;
    };
    if !matches!(q.schedule, logic::Schedule::Async) {
        return;
    }
    let chars = dma_read32(&q.page, logic::QH_CHARS);
    let (address, endpoint) = ((chars & 0x7f) as u8, ((chars >> 8) & 0xf) as u8);
    // A control transfer clears both of its buffers and needs both
    // accepted; bulk clears its one direction (relay 656).
    let (values, n) = hub_logic::tt_clear_values(address, endpoint, control, dir_in);
    let cleared = hub_logic::clear_tt_all(
        &mut HubRef {
            ctrl: q.ctrl,
            address: hub,
        },
        &values[..n],
    );
    if !cleared {
        TT_BLOCKED.lock().block(q.ctrl as u8, hub);
    }
    crate::serial_println!(
        "ehci: controller {} hub {} TT buffer for device {} ep {}: {}",
        q.ctrl,
        hub,
        address,
        endpoint,
        if cleared {
            "cleared"
        } else {
            "clear failed - translator blocked"
        }
    );
}

/// Log one port's outcome from the walk.
fn log_port(ctrl: usize, hub: u8, port: u8, outcome: hub_logic::PortOutcome) {
    use hub_logic::PortOutcome as O;
    match outcome {
        O::Empty | O::Enumerated(_) => {}
        O::StatusFailed => {
            crate::serial_println!(
                "ehci: controller {} hub {} port {} status failed",
                ctrl,
                hub,
                port
            );
        }
        O::OverCurrent(status) => {
            crate::serial_println!(
                "ehci: controller {} hub {} port {} over-current (status={:#06x}) - not driven",
                ctrl,
                hub,
                port,
                status
            );
        }
        O::ResetFailed { isolated } => {
            crate::serial_println!(
                "ehci: controller {} hub {} port {} reset request failed - isolated={}",
                ctrl,
                hub,
                port,
                isolated
            );
        }
        O::NotEnabled { status, isolated } => {
            crate::serial_println!(
                "ehci: controller {} hub {} port {} reset did not enable the device (status={:#06x}) - isolated={}",
                ctrl,
                hub,
                port,
                status,
                isolated
            );
        }
        O::EnumerationFailed { isolated } => {
            crate::serial_println!(
                "ehci: controller {} hub {} port {} enumeration failed - isolated={}",
                ctrl,
                hub,
                port,
                isolated
            );
        }
    }
    crate::log::flush();
}

/// Drive a high-speed hub (USB 2.0 §11): configure it, power every port, wait
/// for power-good, then reset each connected port in turn and enumerate the
/// high-speed device behind it. A full- or low-speed device needs split
/// transactions through the hub's TT (E3) and is named, not driven. Each wait
/// is bounded in TSC time, and one bad port never stops the others.
fn drive_hub(
    ctrl: usize,
    root_port: u8,
    depth: u8,
    mut hub: Device,
    vendor_id: u16,
    product_id: u16,
) -> Result<(), &'static str> {
    let address = hub.address;
    if depth + 1 >= hub_logic::MAX_HUB_DEPTH {
        crate::serial_println!(
            "ehci: controller {} hub {} {:04x}:{:04x}: too many hub tiers - not driven",
            ctrl,
            address,
            vendor_id,
            product_id
        );
        return Ok(());
    }
    let mut config = [0u8; 9];
    hub.control_read(0x80, 6, 0x0200, 0, 9, &mut config)?;
    hub.control_no_data(0x00, 9, u16::from(config[5]), 0)?;
    let mut raw = [0u8; hub_logic::HUB_DESCRIPTOR_LEN as usize];
    hub_request(&mut hub, hub_logic::get_hub_descriptor(), &mut raw)?;
    let desc = hub_logic::HubDescriptor::parse(&raw)?;
    crate::serial_println!(
        "ehci: controller {} port {} hub {} {:04x}:{:04x} ports={} tt_think={} power_good={}ms",
        ctrl,
        root_port,
        address,
        vendor_id,
        product_id,
        desc.ports,
        desc.tt_think_bits(),
        desc.power_good_ms()
    );
    for p in 1..=desc.ports {
        if let Err(reason) = hub_request(
            &mut hub,
            hub_logic::set_port_feature(p, hub_logic::FEAT_PORT_POWER),
            &mut [],
        ) {
            crate::serial_println!(
                "ehci: controller {} hub {} port {} power failed: {}",
                ctrl,
                address,
                p,
                reason
            );
        }
    }
    spin_ms(desc.power_good_ms());

    // Relay 649 (A1): every port given up on is isolated, and the walk stops
    // at the first one whose isolation can't be confirmed, before any later
    // port's device is reset to the default address.
    // Registered before the walk, so a child's TT recovery can reach it
    // (relay 649 B1).
    HUBS.lock().push(hub);
    let walk = hub_logic::walk_ports(
        &mut HubRef { ctrl, address },
        desc.ports,
        |_, p, speed| {
            let target = match hub_logic::ehci_child_plan(speed) {
                hub_logic::ChildPlan::Direct => logic::Target::HIGH,
                hub_logic::ChildPlan::ThroughTt(speed) => logic::Target {
                    speed: match speed {
                        hub_logic::ChildSpeed::Low => Eps::Low,
                        _ => Eps::Full,
                    },
                    hub_addr: address,
                    hub_port: p,
                },
            };
            enumerate_device(ctrl, root_port, depth + 1, Some((address, p)), target).map(|_| ())
        },
        |p, outcome| log_port(ctrl, address, p, outcome),
    );
    if let Err(p) = walk {
        crate::serial_println!(
            "ehci: controller {} hub {} port {}: isolation not confirmed - later ports not reset",
            ctrl,
            address,
            p
        );
    }
    Ok(())
}
