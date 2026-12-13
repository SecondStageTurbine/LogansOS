// SPDX-License-Identifier: MPL-2.0
//! USB HID boot-protocol keyboard class driver for fd=0.
//!
//! I-14 is inherited from xHCI: the interrupt endpoint uses the existing
//! arena-fenced endpoint pipe, all submitted report buffers are
//! `FencedDmaAddr`s, and the ISR only routes completions into xHCI's bounded
//! per-endpoint queue. No new bus master or DMA path is introduced here.

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::drivers::block::DmaBuffer;
use crate::drivers::dma_arena::{self, FencedDmaAddr};
use crate::sync::irqsafe_mutex::{IrqSafeGuard, IrqSafeMutex};

#[cfg(feature = "usb-halt-recovery")]
use super::halt::{DeviceBudget, Disposition, Guard, Staged};
#[cfg(feature = "usb-halt-recovery")]
use super::halt_logic::{Admit, Outcome, PipeKind};
use super::hid_logic::{BOOT_REPORT_LEN, BootKeyboardDecoder};
#[cfg(feature = "atrium-input-routing")]
use super::hid_logic::{BootKeyEventDecoder, KeyEvent};
use super::host::{Claimed, Pipe};
use super::usb_parse;
use super::{UsbClassDriver, UsbDevice};

/// Report transfers kept posted (lost keys, 2026-12-06: was 16). A key is two
/// reports (press, release), so 48 slots hold 24 keys typed while nothing
/// pumps, on top of the device's own queue (QEMU usb-kbd: 16 events, 8 keys).
/// The interrupt ring is 64 TRBs, one of them the link: 48 posted leave 15
/// free, and a slot is re-posted only after its completion is taken, so the
/// producer never reaches a TRB the controller still owns. The event ring
/// takes them all ([`super::xhci`]'s `EVENT_RING_TRBS`).
pub const REPORT_SLOTS: usize = 48;
/// Event-ring passes per pump: enough to route every posted slot's
/// completion (16 events a pass) and one pass for the mouse and the rest.
const EVENT_PASSES: usize = REPORT_SLOTS / 16 + 1;
const PENDING_MAX: usize = 64;

static REPORTS: AtomicU64 = AtomicU64::new(0);
/// Key presses decoded from the reports (routed path): one per non-modifier
/// key going down. The guest's half of the lost-keys witness: a scenario
/// compares it with the keys its harness sent (`key_presses`).
static KEY_PRESSES: AtomicU64 = AtomicU64::new(0);
/// Lost-keys discriminator (2026-12-06): the most completions one pump took,
/// the pumps that took every posted slot (the device had nowhere to put the
/// next report until this pump), and the longest gap between pumps (ticks).
static PUMP_TAKEN_MAX: AtomicU64 = AtomicU64::new(0);
static SLOTS_EXHAUSTED: AtomicU64 = AtomicU64::new(0);
static PUMP_GAP_MAX: AtomicU64 = AtomicU64::new(0);
static LAST_PUMP: AtomicU64 = AtomicU64::new(0);
/// The same gap in TSC cycles: a long IF=0 stretch takes no timer tick, so
/// the tick gap can read small while the real one was long.
static PUMP_GAP_MAX_TSC: AtomicU64 = AtomicU64::new(0);
static LAST_PUMP_TSC: AtomicU64 = AtomicU64::new(0);
/// The gap before the most recent pump (ticks, TSC cycles).
static GAP_TICKS: AtomicU64 = AtomicU64::new(0);
static GAP_TSC: AtomicU64 = AtomicU64::new(0);
/// Completions the most recent pump took.
static LAST_TAKEN: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static EP_ERRORS: AtomicU64 = AtomicU64::new(0);

pub struct HidKeyboardDriver;

impl UsbClassDriver for HidKeyboardDriver {
    fn name(&self) -> &'static str {
        "hid-keyboard"
    }

    fn probe(&self, device: &UsbDevice) -> bool {
        usb_parse::find_hid_boot_keyboard(&device.configurations).is_some()
    }

    fn bind(&self, device: &Arc<UsbDevice>, claimed: Claimed) -> Result<(), Claimed> {
        match bind_inner(device, claimed) {
            Ok(()) => Ok(()),
            Err((claimed, reason)) => {
                crate::serial_println!(
                    "hid-keyboard: bind failed for vid={:04x} pid={:04x}: {}",
                    device.vendor_id,
                    device.product_id,
                    reason
                );
                crate::log::flush();
                Err(claimed)
            }
        }
    }
}

pub fn init() {
    super::register_class_driver(Arc::new(HidKeyboardDriver));
}

// clippy-bank: oversized ClaimedDevice errors are a CB-4 USB error-type refactor.
#[allow(clippy::result_large_err)]
fn bind_inner(
    device: &Arc<UsbDevice>,
    mut claimed: Claimed,
) -> Result<(), (Claimed, &'static str)> {
    let Some(topo) = usb_parse::find_hid_boot_keyboard(&device.configurations) else {
        return Err((claimed, "no boot keyboard topology"));
    };
    crate::serial_println!(
        "hid-keyboard: binding vid={:04x} pid={:04x} config={} interface={} int_ep=0x{:02x}",
        device.vendor_id,
        device.product_id,
        topo.config_value,
        topo.interface,
        topo.int_in.address
    );
    crate::log::flush();

    let Ok(report_buf) = DmaBuffer::alloc_in_arena(4096) else {
        return Err((claimed, "report buffer alloc (arena)"));
    };
    let mut pipes = match claimed.configure_endpoints(&[topo.int_in]) {
        Ok(pipes) => pipes,
        Err(reason) => return Err((claimed, reason)),
    };
    let int_in = pipes.pop().expect("one pipe requested");

    if let Err(reason) = claimed.control_no_data(0x00, 9, topo.config_value as u16, 0) {
        return Err((claimed, reason));
    }
    if let Err(reason) = claimed.control_no_data(0x21, 0x0B, 0, topo.interface as u16) {
        return Err((claimed, reason));
    }
    match claimed.control_no_data(0x21, 0x0A, 0, topo.interface as u16) {
        Ok(()) | Err("control stalled") => {}
        Err(reason) => return Err((claimed, reason)),
    }

    #[cfg(feature = "usb-halt-recovery")]
    let halt = HidHalt {
        guard: Guard::new("hid-keyboard", &claimed, &int_in, PipeKind::Interrupt),
        budget: DeviceBudget::default(),
        held: Vec::new(),
        staged: Vec::new(),
        withdrawn: false,
    };
    let mut inner = Inner {
        claimed: Some(claimed),
        int_in: Some(int_in),
        #[cfg(feature = "usb-halt-recovery")]
        halt,
        report_buf: report_buf.clone(),
        report_table: [const { None }; super::host::SLOT_TABLE],
        decoder: BootKeyboardDecoder::new(),
        #[cfg(feature = "atrium-input-routing")]
        event_decoder: BootKeyEventDecoder::new(),
        #[cfg(feature = "atrium-input-routing")]
        stage: crate::atrium::focus::Stage::with_capacity(
            crate::atrium::focus::INPUT_STAGE_CAPACITY,
        ),
        #[cfg(feature = "atrium-input-routing")]
        sak: crate::atrium::sak_logic::SakFilter::new(),
        #[cfg(feature = "key-autorepeat")]
        repeat: crate::atrium::key_repeat_logic::KeyRepeat::new(),
        pending: Vec::with_capacity(PENDING_MAX),
    };
    for slot in 0..REPORT_SLOTS {
        if let Err(reason) = inner.post_report(slot) {
            crate::serial_println!("hid-keyboard: report post failed: {}", reason);
        }
    }

    let bound = Arc::new(Keyboard {
        inner: IrqSafeMutex::new_ordered(inner, crate::sync::lock_order::USB_DEVICE),
    });
    // B-23: the usb-service thread recovers this keyboard's halted pipe.
    #[cfg(feature = "usb-halt-recovery")]
    super::halt::register(bound.clone());
    // CP-37: `PRIMARY` is only ever held IF=0 (see `primary`).
    #[cfg(not(feature = "usb-hotplug"))]
    crate::arch::x86_64::without_interrupts(|| *primary_slot() = Some(bound));
    // With the port service a re-plugged device binds again and replaces
    // this one. The replaced device is leaked, not dropped: its rings and
    // contexts may still be referenced by the controller (no Disable Slot
    // is issued), so freeing them could let a late DMA write land in reused
    // memory (`xhci::hotplug` module docs).
    #[cfg(feature = "usb-hotplug")]
    if let Some(replaced) =
        crate::arch::x86_64::without_interrupts(|| primary_slot().replace(bound))
    {
        core::mem::forget(replaced);
    }
    crate::serial_println!(
        "hid-keyboard: ready boot_protocol=true report_len={} report_slots={}",
        BOOT_REPORT_LEN,
        REPORT_SLOTS
    );
    crate::serial_println!(
        "hid_keyboard bound vid={:04x} pid={:04x}",
        device.vendor_id,
        device.product_id
    );
    crate::log::flush();
    Ok(())
}

/// CP-37/CP-56 (#55): `IrqSafeMutex`, like the device lock below, so an
/// acquisition is IF=0 by construction, not by each caller remembering.
static PRIMARY: IrqSafeMutex<Option<Arc<Keyboard>>> = IrqSafeMutex::new(None);

/// The bound device. CP-37: `PRIMARY` is a spinning lock taken by
/// the RECV pump with interrupts OFF, so every acquisition is IF=0 too —
/// an fd-0 reader preempted while holding it at IF=1 would deadlock a
/// pump spinning on the same CPU (Jarvis, #44 RETURN F2).
fn primary() -> Option<Arc<Keyboard>> {
    // The discriminator's control: main's acquisition shape (IF as the
    // caller has it); `hid_contention` must then FAIL.
    #[cfg(feature = "neo-test-hid-mixed-if-control")]
    return {
        let guard = PRIMARY.lock_as_caller();
        note_acquisition();
        guard.clone()
    };
    #[cfg(not(feature = "neo-test-hid-mixed-if-control"))]
    crate::arch::x86_64::without_interrupts(|| primary_slot().clone())
}

/// Every `PRIMARY` acquisition but the mixed-IF control's (the bind and
/// every `primary`), sampled by the CP-37 witness (Jarvis N1).
#[track_caller]
fn primary_slot() -> IrqSafeGuard<'static, Option<Arc<Keyboard>>> {
    #[cfg(feature = "neo-test-hid-contention")]
    note_acquisition();
    PRIMARY.lock()
}

/// Test-only CP-37 witness: acquisitions of `PRIMARY` or a HID device lock
/// made with interrupts ON (each must be zero; see `hid_contention`). Both
/// drivers sample it in their only acquisition paths (`primary_slot`,
/// `device`), so no acquisition goes unsampled (Jarvis N1), and sample it
/// *before* acquiring: `IrqSafeMutex::lock` masks IF itself, so a sample
/// taken after it could only ever see a `lock_as_caller` site. Sampled
/// first, it sees the caller's IF: a call site that stops masking fires it.
#[cfg(feature = "neo-test-hid-contention")]
static IF_ON_ACQUISITIONS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[cfg(feature = "neo-test-hid-contention")]
pub(crate) fn note_acquisition() {
    if x86_64::instructions::interrupts::are_enabled() {
        IF_ON_ACQUISITIONS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(feature = "neo-test-hid-contention")]
pub fn debug_if_on_acquisitions() -> u64 {
    IF_ON_ACQUISITIONS.load(core::sync::atomic::Ordering::Relaxed)
}

struct Keyboard {
    inner: IrqSafeMutex<Inner>,
}

impl Keyboard {
    /// The device lock: every acquisition goes through here and is sampled
    /// by the CP-37 witness (Jarvis N1).
    #[track_caller]
    fn device(&self) -> IrqSafeGuard<'_, Inner> {
        #[cfg(feature = "neo-test-hid-contention")]
        note_acquisition();
        self.inner.lock()
    }
}

struct Inner {
    /// The device and its interrupt pipe; out only while the usb-service
    /// thread recovers the pipe (B-23 §3.2), when a missing pipe is held.
    claimed: Option<Claimed>,
    int_in: Option<Pipe>,
    #[cfg(feature = "usb-halt-recovery")]
    halt: HidHalt,
    report_buf: Arc<DmaBuffer>,
    report_table: [Option<usize>; super::host::SLOT_TABLE],
    decoder: BootKeyboardDecoder,
    #[cfg(feature = "atrium-input-routing")]
    event_decoder: BootKeyEventDecoder,
    /// S1-F1: decoded events not yet in `DELIVERY` (bounded).
    #[cfg(feature = "atrium-input-routing")]
    stage: crate::atrium::focus::Stage,
    /// SAK swallow-release state (this device's lock).
    #[cfg(feature = "atrium-input-routing")]
    sak: crate::atrium::sak_logic::SakFilter,
    /// Key auto-repeat (a USB keyboard never repeats by itself).
    #[cfg(feature = "key-autorepeat")]
    repeat: crate::atrium::key_repeat_logic::KeyRepeat,
    pending: Vec<u8>,
}

impl Inner {
    fn post_report(&mut self, slot: usize) -> Result<(), &'static str> {
        // B-23: a halted, recovering or withdrawn pipe takes no new report;
        // the slot waits in the held list.
        #[cfg(feature = "usb-halt-recovery")]
        if self.halt.guard.held() {
            self.halt.held.push(slot);
            return Ok(());
        }
        let addr = fence_report_slot(&self.report_buf, slot)?;
        let pipe = self
            .int_in
            .as_mut()
            .ok_or("interrupt pipe out for recovery")?;
        let index = pipe.submit(addr, BOOT_REPORT_LEN as u32);
        self.report_table[index] = Some(slot);
        Ok(())
    }

    fn drain(&mut self) {
        super::host::poll_events_passes(EVENT_PASSES);
        #[cfg(feature = "key-autorepeat")]
        let now_ns = crate::atrium::key_repeat::now_ns();
        let mut taken = 0;
        let Some(events) = self.int_in.as_mut().map(|p| p.completions()) else {
            return;
        };
        for event in events {
            taken += 1;
            let Some(index) = event.index else {
                continue;
            };
            let Some(slot) = self.report_table[index].take() else {
                continue;
            };
            let code = event.code;
            #[cfg(feature = "usb-halt-recovery")]
            {
                let (disposition, line) = self.halt.guard.on_completion(code);
                self.halt.staged.push(line);
                if disposition == Disposition::Hold {
                    EP_ERRORS.fetch_add(1, Ordering::Relaxed);
                    self.halt.held.push(slot);
                    continue;
                }
            }
            if code == super::host::CC_SUCCESS || code == super::host::CC_SHORT_PACKET {
                let report = read_report(&self.report_buf, slot);
                REPORTS.fetch_add(1, Ordering::Relaxed);
                #[cfg(feature = "atrium-input-routing")]
                if crate::atrium::input_routing_enabled() {
                    let mut events = [KeyEvent {
                        keycode: 0,
                        modifiers: 0,
                        pressed: false,
                    }; 12];
                    let n = self.event_decoder.decode_report(&report, &mut events);
                    // Byte 0 is the modifier byte: a change ends a repeat.
                    #[cfg(feature = "key-autorepeat")]
                    self.repeat.on_modifiers(report[0]);
                    for event in &events[..n] {
                        if event.pressed {
                            KEY_PRESSES.fetch_add(1, Ordering::Relaxed);
                        }
                        let locks = crate::drivers::key_locks::on_key(event.keycode, event.pressed);
                        let event = crate::atrium::input_logic::InputEventV1::key_locked(
                            event.keycode,
                            event.modifiers,
                            locks,
                            event.pressed,
                        );
                        // DI-1 SAK (`atrium-sak`): a chord goes to the
                        // lock-free command latch, never a queue.
                        if cfg!(feature = "atrium-sak") {
                            use crate::atrium::sak_logic::SakVerdict;
                            match self.sak.filter(event) {
                                SakVerdict::Chord(key) => {
                                    crate::atrium::focus::latch_sak(key);
                                    continue;
                                }
                                SakVerdict::Swallow => continue,
                                SakVerdict::Pass => {}
                            }
                        }
                        #[cfg(feature = "key-autorepeat")]
                        crate::atrium::key_repeat::on_event(&mut self.repeat, event, now_ns);
                        // S1-F1: stage, then flush below; the legacy switch
                        // restores the direct route (lossy under contention).
                        if cfg!(feature = "atrium-input-stage-legacy") {
                            crate::atrium::focus::route_event(event);
                        } else {
                            crate::atrium::focus::stage_event(&mut self.stage, event);
                        }
                    }
                    let _ = self.decoder.decode_report(&report, &mut []);
                    let _ = self.post_report(slot);
                    continue;
                }
                let mut decoded = [0u8; BOOT_REPORT_LEN];
                let n = self.decoder.decode_report(&report, &mut decoded);
                for &byte in &decoded[..n] {
                    if self.pending.len() < PENDING_MAX {
                        self.pending.push(byte);
                        BYTES.fetch_add(1, Ordering::Relaxed);
                    }
                }
            } else {
                EP_ERRORS.fetch_add(1, Ordering::Relaxed);
                crate::serial_println!("hid-keyboard: interrupt completion code={}", code);
            }
            let _ = self.post_report(slot);
        }
        note_pump(taken);
        // Key auto-repeat: the repeat due now (see the i8042 pump).
        #[cfg(feature = "key-autorepeat")]
        if crate::atrium::input_routing_enabled()
            && let Some((event, epoch)) = crate::atrium::key_repeat::poll(&mut self.repeat, now_ns)
        {
            crate::atrium::key_repeat::deliver(&mut self.stage, event, epoch);
        }
        // Every pump retries what an earlier contended flush left staged.
        #[cfg(feature = "atrium-input-routing")]
        crate::atrium::focus::flush_staged(&mut self.stage);
    }
}

pub fn try_read_byte() -> Option<u8> {
    let keyboard = primary()?;
    // CP-37: fd-0 reads with interrupts ON, the RECV pump with them OFF; the
    // device lock (and `DELIVERY` under it) is only ever held IF=0.
    crate::arch::x86_64::without_interrupts(|| {
        let mut inner = keyboard.device();
        inner.drain();
        if inner.pending.is_empty() {
            None
        } else {
            Some(inner.pending.remove(0))
        }
    })
}

// --- B-23: halted-endpoint recovery ---------------------------------------------

/// The interrupt pipe's recovery state, the device's budget, the report slots
/// held while it is halted, and the lines staged under the device lock (which
/// runs with interrupts off, CP-71).
#[cfg(feature = "usb-halt-recovery")]
struct HidHalt {
    guard: Guard,
    budget: DeviceBudget,
    held: Vec<usize>,
    staged: Vec<Staged>,
    /// Withdrawn from the input route after a give-up (§3.4).
    withdrawn: bool,
}

#[cfg(feature = "usb-halt-recovery")]
impl Inner {
    /// Every slot the old ring held, and each the drain kept, is posted again
    /// on the restarted ring (§3.2 step 4).
    fn reclaim(&mut self) {
        let mut back: Vec<usize> = core::mem::take(&mut self.halt.held);
        back.extend(self.report_table.iter_mut().filter_map(Option::take));
        for slot in back {
            let _ = self.post_report(slot);
        }
    }

    /// The pipe was given up on (§3.4): release every held key (an all-zero
    /// report through the same decoders gives the releases), end any repeat,
    /// drop what is staged, and take the keyboard out of the input route. Its
    /// DMA buffers are kept: the controller may still reference them.
    fn withdraw(&mut self) {
        if self.halt.withdrawn {
            return;
        }
        self.halt.withdrawn = true;
        let zero = [0u8; BOOT_REPORT_LEN];
        #[cfg(feature = "atrium-input-routing")]
        if crate::atrium::input_routing_enabled() {
            let mut events = [KeyEvent {
                keycode: 0,
                modifiers: 0,
                pressed: false,
            }; 12];
            let n = self.event_decoder.decode_report(&zero, &mut events);
            for event in &events[..n] {
                let locks = crate::drivers::key_locks::on_key(event.keycode, event.pressed);
                crate::atrium::focus::stage_event(
                    &mut self.stage,
                    crate::atrium::input_logic::InputEventV1::key_locked(
                        event.keycode,
                        event.modifiers,
                        locks,
                        event.pressed,
                    ),
                );
            }
            crate::atrium::focus::flush_staged(&mut self.stage);
        }
        #[cfg(feature = "key-autorepeat")]
        {
            self.repeat = crate::atrium::key_repeat_logic::KeyRepeat::new();
        }
        let _ = self.decoder.decode_report(&zero, &mut []);
        self.pending.clear();
        // Under the device lock (IF=0): staged, printed later (CP-71).
        let stage_only = crate::log::enter_stage_only();
        crate::serial_println!("hid-keyboard: withdrawn from input - replug the keyboard");
        crate::log::leave_stage_only(stage_only);
    }
}

#[cfg(feature = "usb-halt-recovery")]
impl super::halt::Service for Keyboard {
    fn service(&self) {
        // Record any halt waiting in the queue, then take, recover, return
        // (§3.2). The device lock is IF=0, so nothing is printed under it.
        let staged = {
            let mut inner = self.device();
            inner.drain();
            core::mem::take(&mut inner.halt.staged)
        };
        for line in staged {
            line.emit();
        }
        let (mut claimed, mut pipe, mut plan, k) = {
            let mut inner = self.device();
            let now = super::halt::ticks();
            let mut budget = core::mem::take(&mut inner.halt.budget);
            let (admit, line) = inner.halt.guard.admit(&mut budget, now);
            inner.halt.budget = budget;
            let k = match admit {
                Admit::Go { k } => k,
                Admit::GiveUp { .. } => {
                    inner.withdraw();
                    drop(inner);
                    line.emit();
                    return;
                }
                Admit::Wait => return,
            };
            let (Some(claimed), Some(pipe)) = (inner.claimed.take(), inner.int_in.take()) else {
                let line = inner
                    .halt
                    .guard
                    .finish(Outcome::Failed(super::halt_logic::Stage::Admission), k);
                drop(inner);
                line.emit();
                return;
            };
            let plan = inner.halt.guard.plan(&claimed, &pipe);
            (claimed, pipe, plan, k)
        };
        let outcome = super::halt::attempt(&mut claimed, &mut pipe, &mut plan);
        let line = {
            let mut inner = self.device();
            inner.claimed = Some(claimed);
            inner.int_in = Some(pipe);
            inner.halt.guard.absorb(&plan);
            let line = inner.halt.guard.finish(outcome, k);
            if outcome == Outcome::Recovered {
                inner.reclaim();
            } else if inner.halt.guard.dead() {
                inner.withdraw();
            }
            line
        };
        line.emit();
    }
}

/// Record one pump: its gap since the last, and how many completions it took.
/// Under the device lock, so pumps are serialized and the maxima exact.
fn note_pump(taken: usize) {
    let now = crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
    let last = LAST_PUMP.swap(now, Ordering::Relaxed);
    if last != 0 {
        PUMP_GAP_MAX.fetch_max(now.saturating_sub(last), Ordering::Relaxed);
        GAP_TICKS.store(now.saturating_sub(last), Ordering::Relaxed);
    }
    // SAFETY: RDTSC reads a counter; no memory effect.
    let tsc = unsafe { core::arch::x86_64::_rdtsc() };
    let last_tsc = LAST_PUMP_TSC.swap(tsc, Ordering::Relaxed);
    if last_tsc != 0 {
        PUMP_GAP_MAX_TSC.fetch_max(tsc.saturating_sub(last_tsc), Ordering::Relaxed);
        GAP_TSC.store(tsc.saturating_sub(last_tsc), Ordering::Relaxed);
    }
    PUMP_TAKEN_MAX.fetch_max(taken as u64, Ordering::Relaxed);
    LAST_TAKEN.store(taken as u64, Ordering::Relaxed);
    if taken >= REPORT_SLOTS {
        SLOTS_EXHAUSTED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Key presses decoded so far ([`KEY_PRESSES`]).
#[cfg(feature = "neo-test")]
pub fn key_presses() -> u64 {
    KEY_PRESSES.load(Ordering::Relaxed)
}

/// The discriminator's counters: (pumps that found every slot used, most
/// completions in one pump, longest gap between pumps in ticks).
pub fn pump_stats() -> (u64, u64, u64) {
    (
        SLOTS_EXHAUSTED.load(Ordering::Relaxed),
        PUMP_TAKEN_MAX.load(Ordering::Relaxed),
        PUMP_GAP_MAX.load(Ordering::Relaxed),
    )
}

/// Production Slice-4 pull-pump, independent of the legacy fd-0 consumer.
#[cfg(feature = "atrium-input-routing")]
pub fn pump_routed_events() {
    let Some(keyboard) = primary() else {
        return;
    };
    // CP-37: the device lock is only ever held IF=0, whoever pumps.
    let exhausted = SLOTS_EXHAUSTED.load(Ordering::Relaxed);
    let gap_max = PUMP_GAP_MAX_TSC.load(Ordering::Relaxed);
    crate::arch::x86_64::without_interrupts(|| {
        let mut inner = keyboard.device();
        inner.drain();
    });
    // The discriminator's line, once per pump that found every slot used. A
    // syscall may be at IF=0 here, so the line is staged (CP-71).
    let now_exhausted = SLOTS_EXHAUSTED.load(Ordering::Relaxed);
    if now_exhausted != exhausted {
        let (_, taken, gap) = pump_stats();
        let stage_only = crate::log::enter_stage_only();
        crate::serial_println!(
            "hid-keyboard: report slots exhausted count={} gap_ticks={} gap_mcycles={} taken_max={} gap_max_ticks={} gap_max_mcycles={}",
            now_exhausted,
            GAP_TICKS.load(Ordering::Relaxed),
            GAP_TSC.load(Ordering::Relaxed) / 1_000_000,
            taken,
            gap,
            PUMP_GAP_MAX_TSC.load(Ordering::Relaxed) / 1_000_000
        );
        crate::log::leave_stage_only(stage_only);
    }
    // The other line: a new longest gap between pumps, once it passes
    // `GAP_LOGGED_CYCLES`. The witness that a run met a long stall at all
    // (a long IF=0 present), so a run without exhaustion proves something.
    let now_gap_max = PUMP_GAP_MAX_TSC.load(Ordering::Relaxed);
    if now_gap_max > gap_max && now_gap_max >= GAP_LOGGED_CYCLES {
        let stage_only = crate::log::enter_stage_only();
        crate::serial_println!(
            "hid-keyboard: pump gap max mcycles={} ticks={} taken={}",
            now_gap_max / 1_000_000,
            GAP_TICKS.load(Ordering::Relaxed),
            LAST_TAKEN.load(Ordering::Relaxed)
        );
        crate::log::leave_stage_only(stage_only);
    }
}

/// A pump gap worth a line: 500 M TSC cycles (about 0.2 s at 2.3 GHz).
const GAP_LOGGED_CYCLES: u64 = 500_000_000;

/// True once a keyboard has bound.
#[cfg(any(
    feature = "neo-test-hid-contention",
    feature = "neo-test-usb-ehci-hid",
    feature = "xhci-silicon"
))]
pub fn is_bound() -> bool {
    primary().is_some()
}

#[cfg(any(feature = "neo-test", feature = "xhci-silicon"))]
pub fn debug_counters() -> (u64, u64, u64) {
    (
        REPORTS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
        EP_ERRORS.load(Ordering::Relaxed),
    )
}

fn fence_report_slot(buffer: &DmaBuffer, slot: usize) -> Result<FencedDmaAddr, &'static str> {
    let offset = slot
        .checked_mul(BOOT_REPORT_LEN)
        .ok_or("report slot offset overflow")?;
    if offset + BOOT_REPORT_LEN > buffer.len() {
        return Err("report slot out of buffer bounds");
    }
    dma_arena::fence(
        buffer.physical_addr().as_u64() + offset as u64,
        BOOT_REPORT_LEN as u64,
    )
    .map_err(|_| "report slot outside the fence")
}

fn read_report(buffer: &DmaBuffer, slot: usize) -> [u8; BOOT_REPORT_LEN] {
    let mut report = [0u8; BOOT_REPORT_LEN];
    let offset = slot * BOOT_REPORT_LEN;
    // SAFETY: `report_buf` is an exclusively owned arena page; `slot` is one
    // of REPORT_SLOTS posted by this driver, so the 8-byte read is in-bounds.
    unsafe {
        let base = buffer.as_ptr().add(offset);
        for (idx, byte) in report.iter_mut().enumerate() {
            *byte = core::ptr::read_volatile(base.add(idx));
        }
    }
    report
}
