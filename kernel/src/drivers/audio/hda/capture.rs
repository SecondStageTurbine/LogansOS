// SPDX-License-Identifier: MPL-2.0
//! Rung 3: capture (the microphone), and the indicator's ordering around it.
//!
//! **The rule (rung-3 plan §1).** No capture DMA unless the indicator is
//! visibly on:
//! - START: indicator shown (or refused), then the ADC route unmuted, then
//!   RUN;
//! - STOP, close, revoke, exit: RUN cleared and read back, then muted, then
//!   the capture ring and staging zeroed, then the indicator off;
//! - quarantine: the indicator goes off only if every engine read back
//!   stopped (buffers zeroed first); otherwise it stays on.
//!
//! **"The microphone is quiet" is a hardware fact with its own proof**
//! (Janus F1, relay 712): [`MIC_QUIET`] is cleared before RUN is set and set
//! again only once RUN has read back clear *and* the DMA ring has been
//! zeroed. It is held apart from the queue's software state (a Failed queue
//! after a stop timeout is "not running" but not proven quiet). The
//! indicator goes off only through [`hide_if_quiet`], which reads it.
//!
//! **Private staging is scrubbed before every slot is destroyed** (Janus
//! F2), whatever the hardware stop did: `CaptureSlot`'s `Drop` erases it
//! with stores the optimiser can't remove ([`abi::ByteRing::scrub`]).
//!
//! The device writes the capture ring; the service copies each period the
//! device has finished (the link position held back by the FIFO size) into
//! a private staging ring and zeroes it in the DMA ring; `audio_read` copies
//! only from staging. A reader never sees a period the device may still be
//! writing.

use super::*;
use crate::drivers::audio::indicator;
use crate::drivers::audio::indicator_logic::event;

/// The capture stream's tag (playback uses 1).
const CAPTURE_TAG: u8 = 2;

/// The capture route and its one stream slot.
pub(super) struct Capture {
    cad: u8,
    route: codec::CaptureRoute,
    amps: Vec<(u8, bool, u8, u8)>,
    sd: usize,
    sd_index: u8,
    slot: Option<CaptureSlot>,
}

struct CaptureSlot {
    obj: Arc<AudioStream>,
    queue: abi::CaptureQueue,
    staging: alloc::boxed::Box<abi::ByteRing<{ abi::STAGING_BYTES }>>,
    last_tick: u64,
}

impl Drop for CaptureSlot {
    /// Private microphone samples never reach the allocator: scrubbed here,
    /// on every path that destroys a slot (Janus F2).
    fn drop(&mut self) {
        // The ledger (PM ruling on the capture cell): what the stream ends
        // with unread is discarded, and its totals join the device's.
        self.queue.discard_staged();
        let (completed, read, discarded) = self.queue.ledger();
        LEDGER_COMPLETED.fetch_add(completed, Ordering::Relaxed);
        LEDGER_READ.fetch_add(read, Ordering::Relaxed);
        LEDGER_DISCARDED.fetch_add(discarded, Ordering::Relaxed);
        if let Ok(n) = self.queue.query(abi::QUERY_OVERRUNS) {
            LEDGER_OVERRUNS.fetch_add(n, Ordering::Relaxed);
        }
        #[cfg(feature = "neo-test")]
        let held = !self.staging.storage_is_zero();
        self.staging.scrub();
        #[cfg(feature = "neo-test")]
        {
            SLOT_DROPS.fetch_add(1, Ordering::Relaxed);
            if held {
                SLOT_DROPS_HELD_DATA.fetch_add(1, Ordering::Relaxed);
            }
            if !self.staging.storage_is_zero() {
                SLOT_DROPS_DIRTY.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// True while the capture engine is proven stopped: RUN read back clear and
/// the DMA ring zeroed since it last ran. False from just before RUN is set
/// until that proof. Only this lets the indicator go off.
static MIC_QUIET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);

/// Whether the capture engine is proven quiet (gate-read).
#[allow(dead_code)]
pub fn mic_quiet() -> bool {
    MIC_QUIET.load(Ordering::Acquire)
}

/// RUN is about to be set: the microphone is no longer proven quiet.
fn mark_live() {
    MIC_QUIET.store(false, Ordering::Release);
}

/// RUN read back clear and the ring was zeroed just now: quiet is proven.
fn mark_quiet() {
    MIC_QUIET.store(true, Ordering::Release);
}

/// The indicator goes off only on the quiet proof. Without it the indicator
/// stays on: an unresolved warning, never a guess.
fn hide_if_quiet() {
    if MIC_QUIET.load(Ordering::Acquire) {
        indicator::hide();
    } else if indicator::is_on() {
        crate::hda_log!("audio-hda: mic indicator stays on (capture stop not proven)");
    }
}

static CAPTURE_STARTS: AtomicU64 = AtomicU64::new(0);
/// Every ended stream's frame ledger and overruns, summed (the capture
/// cell's accounting; `CaptureQueue::ledger`).
static LEDGER_COMPLETED: AtomicU64 = AtomicU64::new(0);
static LEDGER_READ: AtomicU64 = AtomicU64::new(0);
static LEDGER_DISCARDED: AtomicU64 = AtomicU64::new(0);
static LEDGER_OVERRUNS: AtomicU64 = AtomicU64::new(0);
/// Lost laps that found nothing staged: the only way an overrun can leave
/// the reader nothing to drain (relay 845 ruling on R3's step 55).
static EMPTY_LAPS_LOST: AtomicU64 = AtomicU64::new(0);
/// neo-test only: the next staging-full overrun also discards what was
/// staged, so the reader drains nothing without a lap lost (the control).
#[cfg(feature = "neo-test")]
static DEBUG_EMPTY_OVERRUN: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
/// neo-test only, the capture cell's relay-856 controls: force the next
/// `n` service passes to see a lost lap; leave the canary in the next
/// staged period (as if the device never wrote it); record one RUN twice.
#[cfg(feature = "neo-test")]
static DEBUG_CAPTURE_LOSE_LAPS: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);
/// neo-test only, the START-lock control: force the next `n` service
/// passes to see a lost lap even while playback runs (rapid capture
/// restarts under a playing stream).
#[cfg(feature = "neo-test")]
static DEBUG_CAPTURE_CHURN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// neo-test only: the longest a capture START held the driver lock, in TSC
/// cycles.
#[cfg(feature = "neo-test")]
static START_HOLD_MAX: AtomicU64 = AtomicU64::new(0);
/// neo-test only: a START's longest parts, in TSC cycles: programming the
/// stream, the canary and status writes, the route's verbs, RUN and after.
#[cfg(feature = "neo-test")]
static START_PART_MAX: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// neo-test only: the longest `indicator::show` a START waited for.
#[cfg(feature = "neo-test")]
static SHOW_MAX: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test")]
fn tsc_now() -> u64 {
    // SAFETY: RDTSC has no side effects.
    unsafe { core::arch::x86_64::_rdtsc() }
}
#[cfg(feature = "neo-test")]
static DEBUG_CANARY_PERIOD: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static DEBUG_DOUBLE_RUN: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
/// Test-only faults, the controls of the capture cell's accounting: lose
/// one staged period unaccounted; count one overrun that never happened.
#[cfg(feature = "neo-test")]
static DEBUG_LOSE_PERIOD: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static DEBUG_PHANTOM_OVERRUN: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
static CAPTURE_PERIODS: AtomicU64 = AtomicU64::new(0);
static CAPTURE_TEARDOWNS: AtomicU64 = AtomicU64::new(0);
static INDICATOR_REFUSALS: AtomicU64 = AtomicU64::new(0);
/// The last link position a running pass read, and how many passes ran
/// with RUN set (diagnostics: a stalled device shows a frozen position).
static LAST_LPIB: AtomicU64 = AtomicU64::new(0);
static RUNNING_PASSES: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test")]
static DEBUG_CANARY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static DEBUG_HIDE_INDICATOR: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static CANARY_LEFT: AtomicU64 = AtomicU64::new(0);
/// Test seams for the failure-path cells (Janus F1/F2): capture stops that
/// report failure without touching the hardware, a controller-wide engine
/// stop that reports failure, and staged periods filled with a non-zero
/// pattern (QEMU's input is silence). Scrub checks at slot destruction.
#[cfg(feature = "neo-test")]
static DEBUG_STOP_FAILS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "neo-test")]
static DEBUG_ENGINES_STUCK: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static DEBUG_FILL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "neo-test")]
static FILLED_PERIODS: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test")]
static SLOT_DROPS: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test")]
static SLOT_DROPS_DIRTY: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test")]
static SLOT_DROPS_HELD_DATA: AtomicU64 = AtomicU64::new(0);

/// The canary byte a test START writes over the whole ring: a period staged
/// with it still in place was never written by the device.
#[cfg(feature = "neo-test")]
pub const CANARY: u8 = 0xa5;

/// Find and configure (muted) the capture route from the graph discovery
/// read. No route: capture opens say ENODEV.
pub(super) fn discover(ctrl: &mut Controller) {
    let Some(play) = ctrl.play.as_ref() else {
        crate::hda_log!("audio-hda: capture none (no graph)");
        return;
    };
    let (cad, afg) = (play.cad, play.afg);
    let widgets = play.widgets.clone();
    let afg_amp_in = play.afg_amp_in;
    let Ok(afg_pcm) = ctrl.get_param(cad, afg, codec::param::PCM) else {
        return;
    };
    let Some(route) = codec::find_capture_route(&widgets, afg_pcm) else {
        crate::hda_log!("audio-hda: capture none (no ADC reaches a mic or line in)");
        return;
    };
    let Some(sd_index) = ctrl.gcap.input_index(0) else {
        crate::hda_log!("audio-hda: capture none (no input stream)");
        return;
    };
    let Some(sd) = ctrl.gcap.stream_offset(sd_index) else {
        return;
    };
    let amps = codec::capture_amps(&widgets, &route, afg_amp_in);
    let Some(words) = codec::capture_setup_verbs(
        cad,
        afg,
        &widgets,
        &route,
        &amps,
        STREAM_FORMAT,
        CAPTURE_TAG,
    ) else {
        return;
    };
    if ctrl.send_all(&words).is_err() {
        return;
    }
    // The settings with a get form read back (diagnostics; a transport
    // failure fails discovery).
    let checks = [
        codec::Expect {
            word: logic::verb12(cad, route.pin, codec::verb::GET_PIN_CONTROL, 0).unwrap_or(0),
            mask: 0x27,
            value: route.pin_control as u32,
            nid: route.pin,
            what: "capture-pin-control",
        },
        codec::Expect {
            word: logic::verb12(cad, route.adc, codec::verb::GET_CONVERTER_STREAM, 0).unwrap_or(0),
            mask: 0xff,
            value: (CAPTURE_TAG as u32) << 4,
            nid: route.adc,
            what: "capture-stream",
        },
    ];
    if ctrl.readbacks(&checks).is_err() {
        return;
    }
    let mut path = [0u8; codec::MAX_DEPTH];
    let n = route.hops.len().min(codec::MAX_DEPTH);
    for (slot, hop) in path.iter_mut().zip(&route.hops) {
        *slot = hop.nid;
    }
    crate::hda_log!(
        "audio-hda: capture route adc={:#04x} path={:02x?} pin={:#04x} device={} pin_control={:#04x} amps={} sd={}",
        route.adc,
        &path[..n],
        route.pin,
        route.pin_device,
        route.pin_control,
        amps.len(),
        sd_index
    );
    ctrl.cap = Some(Capture {
        cad,
        route,
        amps,
        sd,
        sd_index,
        slot: None,
    });
}

fn zero_ring(ctrl: &Controller) {
    if let Some(pcm) = ctrl.cap_pcm.as_ref() {
        // SAFETY: the capture span is owned by this driver, HHDM-mapped,
        // PCM_BYTES long; the input stream is stopped (or the period zeroed
        // is behind the device's position).
        unsafe { core::ptr::write_bytes(pcm.as_mut_ptr(), 0, PCM_BYTES) };
        fence(Ordering::Release);
    }
    indicator::note(event::ZEROED);
}

/// Program the input descriptor (stopped) with the fenced capture list,
/// fenced again over its whole span.
fn program(ctrl: &mut Controller, sd: usize) -> Result<(), Stage> {
    let geometry = logic::BdlGeometry {
        cbl: PCM_BYTES as u32,
        lvi: (PERIODS - 1) as u16,
    };
    let list_bytes = (geometry.lvi as u64 + 1) * 16;
    let Ok(whole) = dma_arena::fence(ctrl.cap_bdl_addr.phys(), list_bytes) else {
        return Err(Stage::StreamSetupInvalid);
    };
    let setup = logic::StreamSetup {
        tag: CAPTURE_TAG,
        format: STREAM_FORMAT,
        geometry,
        bdl_base: whole.phys(),
    };
    logic::stream_program(&mut RegsOnly(ctrl.regs), sd, setup, ctrl.gcap.ok64)
}

/// Clear RUN (read back), mute, zero the ring and staging. True when RUN
/// read back clear. The indicator is the caller's: off only after this
/// returned true.
fn hw_stop(ctrl: &mut Controller, cap: &mut Capture) -> bool {
    let stopped = capture_stream_stop(ctrl, cap.sd);
    ctrl.intctl &= !(1 << cap.sd_index);
    if let Some(words) = codec::amp_verbs(cap.cad, &cap.amps, true) {
        let _ = ctrl.send_all(&words);
    }
    // Staging is private CPU memory, not a DMA target: it is scrubbed
    // whatever the stop did (Janus F2).
    if let Some(slot) = cap.slot.as_mut() {
        slot.staging.scrub();
    }
    if stopped {
        indicator::note(event::RUN_CLEAR);
        zero_ring(ctrl);
        mark_quiet();
    }
    stopped
}

/// `stream_stop` for the capture descriptor (RUN cleared and read back),
/// with the failure-path cells' injected timeouts.
fn capture_stream_stop(ctrl: &Controller, sd: usize) -> bool {
    #[cfg(feature = "neo-test")]
    if DEBUG_STOP_FAILS
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
        .is_ok()
    {
        crate::hda_log!("audio-hda: capture stop timeout (injected)");
        return false;
    }
    logic::stream_stop(&mut RegsOnly(ctrl.regs), sd)
}

/// Stop for good: RUN cleared, muted, zeroed, then the indicator off; a
/// stream that won't stop quarantines (the indicator stays on).
fn stop_and_hide(ctrl: &mut Controller, cap: &mut Capture) -> bool {
    if hw_stop(ctrl, cap) {
        hide_if_quiet();
        true
    } else {
        if let Some(slot) = cap.slot.as_mut() {
            slot.queue.fail();
        }
        ctrl.quarantine(reason!("capture-stop-timeout"));
        false
    }
}

/// The controller stopped (`stop()`) or was quarantined: the capture stream
/// fails; if every engine read back stopped, the buffers are zeroed and the
/// indicator goes off; otherwise it stays on.
pub(super) fn controller_stopped(ctrl: &mut Controller, engines_stopped: bool) {
    // The slot may be detached (`with_cap` holds it while a step runs); then
    // `with_cap` scrubs it when the step returns.
    if let Some(slot) = ctrl.cap.as_mut().and_then(|c| c.slot.as_mut()) {
        slot.queue.fail();
        slot.staging.scrub();
    }
    if engines_stopped {
        indicator::note(event::RUN_CLEAR);
        zero_ring(ctrl);
        mark_quiet();
    }
    if indicator::is_on() {
        hide_if_quiet();
    }
}

/// The controller-wide engine stop, with the failure-path cells' injected
/// "an engine would not stop".
pub(super) fn engines_stuck() -> bool {
    #[cfg(feature = "neo-test")]
    if DEBUG_ENGINES_STUCK.load(Ordering::Acquire) {
        return true;
    }
    false
}

/// Take the capture slot out, run `f`, put it back (failed if the
/// controller stopped meanwhile).
fn with_cap<R>(
    ctrl: &mut Controller,
    f: impl FnOnce(&mut Controller, &mut Capture) -> R,
) -> Option<R> {
    let mut cap = ctrl.cap.take()?;
    let r = f(ctrl, &mut cap);
    if state() != State::Running
        && let Some(slot) = cap.slot.as_mut()
    {
        slot.queue.fail();
        slot.staging.scrub();
    }
    if ctrl.cap.is_none() {
        ctrl.cap = Some(cap);
    }
    Some(r)
}

/// Tear the open stream down (its authority ended): stop, zero, indicator
/// off, slot gone.
fn teardown(ctrl: &mut Controller, cap: &mut Capture) {
    if cap.slot.is_none() {
        return;
    }
    let stopped = stop_and_hide(ctrl, cap);
    // Dropping the slot scrubs its staging (`Drop for CaptureSlot`).
    let slot = cap.slot.take();
    CAPTURE_TEARDOWNS.fetch_add(1, Ordering::Relaxed);
    crate::hda_log!(
        "audio-hda: capture gen={} closed stopped={} completed={}",
        slot.as_ref().map_or(0, |s| s.obj.generation()),
        stopped,
        slot.as_ref()
            .and_then(|s| s.queue.query(abi::QUERY_COMPLETED_FRAMES).ok())
            .unwrap_or(0)
    );
}

fn slot_generation(cap: &Capture) -> u64 {
    cap.slot.as_ref().map_or(0, |s| s.obj.generation())
}

/// The service's capture step. Returns whether the stream made progress.
pub(super) fn pass(ctrl: &mut Controller) -> bool {
    with_cap(ctrl, step).unwrap_or(false)
}

fn step(ctrl: &mut Controller, cap: &mut Capture) -> bool {
    let Some(slot) = cap.slot.as_ref() else {
        return false;
    };
    if !slot.obj.alive() {
        teardown(ctrl, cap);
        return true;
    }
    // While on, the strip thread (`hda-mic-strip`) redraws the indicator
    // every tick (`indicator::sync`, outside this lock).
    let sdsts = ctrl.regs.r8(cap.sd + reg::SD_STS);
    if sdsts & bit::SD_STS_DESE != 0 {
        if let Some(slot) = cap.slot.as_mut() {
            slot.queue.fail();
        }
        ctrl.quarantine(reason!("capture-descriptor-error"));
        return false;
    }
    if sdsts & (bit::SD_STS_BCIS | bit::SD_STS_FIFOE) != 0 {
        ctrl.regs.w8(cap.sd + reg::SD_STS, sdsts & bit::SD_STS_RW1C);
    }
    let Some(slot) = cap.slot.as_mut() else {
        return false;
    };
    if !slot.queue.hardware_running() {
        return false;
    }
    let now = crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
    let elapsed = now.wrapping_sub(slot.last_tick);
    slot.last_tick = now;
    // The injected laps fire only while no playback stream is open (the
    // bring-up's quiet leg), so the controls test capture's handling alone.
    #[cfg(feature = "neo-test")]
    let forced = (ctrl.play.as_ref().is_none_or(|p| p.slot.is_none())
        && DEBUG_CAPTURE_LOSE_LAPS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok())
        || DEBUG_CAPTURE_CHURN
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok();
    #[cfg(not(feature = "neo-test"))]
    let forced = false;
    if elapsed >= LAP_TICKS || forced {
        // A period may have been overwritten unread: stop, never guess.
        crate::hda_log!(
            "audio-hda: capture lap lost (service {} ticks late{}); stopped as an overrun",
            elapsed,
            if forced { ", injected" } else { "" }
        );
        #[cfg(feature = "neo-test")]
        {
            let [nap, wait, pass, sync] = super::loop_timing();
            crate::hda_log!(
                "audio-hda: last service loop (TSC cycles; nap is one tick): nap={} lock_wait={} pass={} rest={}",
                nap,
                wait,
                pass,
                sync
            );
        }
        if slot.staging.is_empty() {
            EMPTY_LAPS_LOST.fetch_add(1, Ordering::Relaxed);
        }
        slot.queue.lap_lost();
        if !hw_stop_keep_staging(ctrl, cap) {
            ctrl.quarantine(reason!("capture-stop-timeout"));
        }
        return true;
    }
    let lpib = ctrl.regs.r32(cap.sd + reg::SD_LPIB);
    let fifos = ctrl.regs.r16(cap.sd + reg::SD_FIFOS) as u32;
    LAST_LPIB.store(lpib as u64, Ordering::Relaxed);
    RUNNING_PASSES.fetch_add(1, Ordering::Relaxed);
    let Some(slot) = cap.slot.as_mut() else {
        return false;
    };
    let mut done = logic::capture_done(
        lpib,
        fifos,
        PERIOD_BYTES,
        PERIODS as u32,
        slot.queue.next_period() as u32,
    );
    let mut staged = false;
    while done > 0 {
        done -= 1;
        let Some(slot) = cap.slot.as_mut() else {
            break;
        };
        match slot.queue.period_done() {
            Some(abi::CaptureStep::Stage(p)) => {
                stage_period(ctrl, slot, p);
                CAPTURE_PERIODS.fetch_add(1, Ordering::Relaxed);
                staged = true;
            }
            Some(abi::CaptureStep::StopOverrun) => {
                #[cfg(feature = "neo-test")]
                if DEBUG_EMPTY_OVERRUN.swap(false, Ordering::AcqRel) {
                    slot.queue.discard_staged();
                    slot.staging.clear();
                }
                if !hw_stop_keep_staging(ctrl, cap) {
                    ctrl.quarantine(reason!("capture-stop-timeout"));
                }
                return true;
            }
            None => break,
        }
    }
    staged
}

/// An overrun or lost lap: stop the hardware (RUN read back), mute, zero
/// the DMA ring; staging (already captured, the reader's) stays readable.
/// The indicator stays on while the stream is open.
fn hw_stop_keep_staging(ctrl: &mut Controller, cap: &mut Capture) -> bool {
    let stopped = capture_stream_stop(ctrl, cap.sd);
    ctrl.intctl &= !(1 << cap.sd_index);
    if let Some(words) = codec::amp_verbs(cap.cad, &cap.amps, true) {
        let _ = ctrl.send_all(&words);
    }
    if stopped {
        indicator::note(event::RUN_CLEAR);
        zero_ring(ctrl);
        mark_quiet();
    } else if let Some(slot) = cap.slot.as_mut() {
        slot.queue.fail();
    }
    stopped
}

/// Copy finished period `p` from the DMA ring into staging, then zero it in
/// the ring.
fn stage_period(ctrl: &Controller, slot: &mut CaptureSlot, p: usize) {
    let Some(pcm) = ctrl.cap_pcm.as_ref() else {
        return;
    };
    let mut period = [0u8; PERIOD_BYTES as usize];
    let off = p * PERIOD_BYTES as usize;
    // The device's writes are in memory before they are read (snoop is on,
    // R2A; this orders the CPU's reads after the position read).
    fence(Ordering::Acquire);
    // SAFETY: the capture span is owned by this driver, HHDM-mapped, and
    // `off + 1920` is inside its 7,680 bytes; the device has finished this
    // period (its position is past it by the FIFO size).
    unsafe {
        core::ptr::copy_nonoverlapping(
            pcm.as_mut_ptr().add(off),
            period.as_mut_ptr(),
            period.len(),
        );
        core::ptr::write_bytes(pcm.as_mut_ptr().add(off), 0, period.len());
    }
    #[cfg(feature = "neo-test")]
    if DEBUG_CANARY_PERIOD.swap(false, Ordering::AcqRel) {
        period.fill(CANARY);
    }
    #[cfg(feature = "neo-test")]
    if period.contains(&CANARY) {
        CANARY_LEFT.fetch_add(1, Ordering::Relaxed);
    }
    #[cfg(feature = "neo-test")]
    if DEBUG_FILL.load(Ordering::Acquire) {
        // Stand-in microphone content (QEMU's input is silence).
        period.fill(0x5a);
        FILLED_PERIODS.fetch_add(1, Ordering::Relaxed);
    }
    let pushed = slot.staging.push(&period);
    debug_assert_eq!(pushed, period.len());
    #[cfg(feature = "neo-test")]
    {
        if DEBUG_LOSE_PERIOD.swap(false, Ordering::AcqRel) {
            slot.queue.debug_lose(period.len() as u32 / 4);
        }
        if DEBUG_PHANTOM_OVERRUN.swap(false, Ordering::AcqRel) {
            slot.queue.debug_count_overrun();
        }
    }
    // The stack copy held the period's samples too (Depak, check 4).
    period.fill(0);
    core::hint::black_box(&period);
}

// --- the public calls ------------------------------------------------------------------------

/// Open the one capture stream. The caller installs the handle; if that
/// fails it calls [`abandon`].
pub(super) fn open(cfg: abi::Config) -> Result<Arc<AudioStream>, CallError> {
    let mut guard = CTRL.lock();
    let ctrl = guard.as_mut().ok_or(CallError::NoDevice)?;
    if state() != State::Running {
        return Err(CallError::NoDevice);
    }
    with_cap(ctrl, |ctrl, cap| {
        if let Some(slot) = cap.slot.as_ref() {
            if slot.obj.alive() {
                return Err(CallError::Busy);
            }
            teardown(ctrl, cap);
            if state() != State::Running {
                return Err(CallError::NoDevice);
            }
        }
        program(ctrl, cap.sd).map_err(|_| CallError::NoDevice)?;
        zero_ring(ctrl);
        let obj = Arc::new(AudioStream::new_capture());
        cap.slot = Some(CaptureSlot {
            obj: obj.clone(),
            queue: abi::CaptureQueue::new(cfg),
            staging: alloc::boxed::Box::new(abi::ByteRing::new()),
            last_tick: 0,
        });
        crate::hda_log!("audio-hda: capture gen={} opened", obj.generation());
        Ok(obj)
    })
    .unwrap_or(Err(CallError::NoDevice))
}

pub(super) fn abandon(obj: &AudioStream) {
    obj.kill();
    let mut guard = CTRL.lock();
    if let Some(ctrl) = guard.as_mut() {
        with_cap(ctrl, |ctrl, cap| {
            if cap
                .slot
                .as_ref()
                .is_some_and(|s| core::ptr::eq(Arc::as_ptr(&s.obj), obj))
            {
                teardown(ctrl, cap);
            }
        });
    }
}

fn with_slot<R>(
    obj: &AudioStream,
    f: impl FnOnce(&mut Controller, &mut Capture) -> Result<R, CallError>,
) -> Result<R, CallError> {
    let mut guard = CTRL.lock();
    let ctrl = guard.as_mut().ok_or(CallError::NoDevice)?;
    with_cap(ctrl, |ctrl, cap| match cap.slot.as_ref() {
        Some(slot) if core::ptr::eq(Arc::as_ptr(&slot.obj), obj) && obj.alive() => {
            if state() == State::Running {
                f(ctrl, cap)
            } else {
                Err(CallError::NoDevice)
            }
        }
        _ => Err(CallError::Gone),
    })
    .unwrap_or(Err(CallError::Gone))
}

/// `audio_read`: copy whole frames from staging into `out` (at most one
/// period), inside the stream's publish window (CP-117: a revoke waits it
/// out). Returns frames copied.
pub(super) fn read(obj: &AudioStream, frames: u64, out: &mut [u8]) -> Result<u32, CallError> {
    with_slot(obj, |_ctrl, cap| {
        let slot = cap.slot.as_mut().ok_or(CallError::Gone)?;
        let (n, len) = slot.queue.read_span(frames).map_err(CallError::Abi)?;
        if n == 0 {
            return Ok(0);
        }
        let len = len as usize;
        let CaptureSlot { queue, staging, .. } = slot;
        obj.publish(|| {
            let got = staging.pop_scrub_into(&mut out[..len]);
            debug_assert_eq!(got, len);
            queue.commit_read(n);
        })
        .ok_or(CallError::Gone)?;
        Ok(n)
    })
}

/// START or STOP on a capture stream.
///
/// Called with no lock held. START shows the indicator first, with
/// interrupts on and before the driver lock (it takes the framebuffer lock,
/// CP-37), then checks under the lock that it is still visibly on. On the
/// way out the strip is brought in line with the state ([`indicator::sync`]):
/// a STOP's clear lands here, a failed START's too.
/// neo-test only: times a START's hold of the driver lock (from inside the
/// locked closure to its end) into `START_HOLD_MAX`.
#[cfg(feature = "neo-test")]
struct HoldTimer(Option<u64>);
#[cfg(feature = "neo-test")]
impl HoldTimer {
    fn new(on: bool) -> Self {
        // SAFETY: RDTSC has no side effects.
        Self(on.then(|| unsafe { core::arch::x86_64::_rdtsc() }))
    }
}
#[cfg(feature = "neo-test")]
impl Drop for HoldTimer {
    fn drop(&mut self) {
        if let Some(t0) = self.0 {
            // SAFETY: as above.
            let d = unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(t0);
            START_HOLD_MAX.fetch_max(d, Ordering::Relaxed);
        }
    }
}

pub(super) fn control(obj: &AudioStream, action: u64) -> Result<(), CallError> {
    abi::control_action(action).map_err(CallError::Abi)?;
    #[cfg(feature = "neo-test")]
    let s0 = tsc_now();
    let shown = action == abi::ACTION_START
        && crate::arch::x86_64::with_interrupts_enabled(indicator::show);
    #[cfg(feature = "neo-test")]
    if action == abi::ACTION_START {
        SHOW_MAX.fetch_max(tsc_now() - s0, Ordering::Relaxed);
    }
    let r = control_locked(obj, action, shown);
    if r.is_err() && action == abi::ACTION_START {
        settle_indicator();
    }
    crate::arch::x86_64::with_interrupts_enabled(indicator::sync);
    r
}

/// A START that failed: the indicator goes off only on the hardware quiet
/// proof, never because the queue says "not running" (a Failed queue after
/// a stop timeout is not running and not proven quiet: Janus F1).
fn settle_indicator() {
    let _guard = CTRL.lock();
    if indicator::is_on() {
        hide_if_quiet();
    }
}

fn control_locked(obj: &AudioStream, action: u64, shown: bool) -> Result<(), CallError> {
    // Logged after the driver lock is dropped: printing takes the serial
    // lock and writes COM1 byte by byte, which held this lock for 20-35 ms
    // on QEMU and starved the other stream's service (capture START lock,
    // 2026-12-13).
    let mut started: Option<u64> = None;
    let r = with_slot(obj, |ctrl, cap| {
        #[cfg(feature = "neo-test")]
        let _hold = HoldTimer::new(action == abi::ACTION_START);
        let slot = cap.slot.as_mut().ok_or(CallError::Gone)?;
        if action == abi::ACTION_START {
            if slot.queue.hardware_running() {
                return Ok(());
            }
            // The indicator first: visibly on, or no capture.
            #[allow(unused_mut)]
            let mut shown = shown;
            #[cfg(feature = "neo-test")]
            if DEBUG_HIDE_INDICATOR.swap(false, Ordering::AcqRel) {
                shown = false;
            }
            if !shown || !indicator::visible() {
                INDICATOR_REFUSALS.fetch_add(1, Ordering::Relaxed);
                indicator::note(event::REFUSED);
                crate::hda_log!("audio-hda: capture refused: indicator not shown");
                // Depak (relay 742, item 3): after an XRUN the stream may
                // still hold staged samples. The indicator can't be shown,
                // so they are discarded here, before it can go off: nothing
                // is readable once it is off.
                slot.queue.stop();
                slot.staging.scrub();
                hide_if_quiet();
                return Err(CallError::NoDevice);
            }
            slot.queue.start().map_err(CallError::Abi)?;
            #[cfg(feature = "neo-test")]
            let p0 = tsc_now();
            if program(ctrl, cap.sd).is_err() {
                if let Some(slot) = cap.slot.as_mut() {
                    slot.queue.fail();
                    slot.staging.scrub();
                }
                hide_if_quiet();
                return Err(CallError::NoDevice);
            }
            #[cfg(feature = "neo-test")]
            if DEBUG_CANARY.load(Ordering::Acquire)
                && let Some(pcm) = ctrl.cap_pcm.as_ref()
            {
                // SAFETY: as `zero_ring`; the stream is stopped.
                unsafe { core::ptr::write_bytes(pcm.as_mut_ptr(), CANARY, PCM_BYTES) };
                fence(Ordering::Release);
            }
            #[cfg(feature = "neo-test")]
            let p1 = tsc_now();
            let regs = ctrl.regs;
            regs.w8(cap.sd + reg::SD_STS, bit::SD_STS_RW1C);
            #[cfg(feature = "neo-test")]
            let p2 = tsc_now();
            let opened = match codec::amp_verbs(cap.cad, &cap.amps, false) {
                Some(words) => ctrl.send_all(&words).is_ok(),
                None => false,
            };
            #[cfg(feature = "neo-test")]
            let p3 = tsc_now();
            if !opened || state() != State::Running {
                if let Some(slot) = cap.slot.as_mut() {
                    slot.queue.fail();
                }
                if state() == State::Running {
                    ctrl.quarantine(reason!("capture-start-failed"));
                }
                return Err(CallError::NoDevice);
            }
            indicator::note(event::RUN);
            #[cfg(feature = "neo-test")]
            if DEBUG_DOUBLE_RUN.swap(false, Ordering::AcqRel) {
                indicator::note(event::RUN);
            }
            mark_live();
            regs.w8(cap.sd + reg::SD_CTL0, bit::SD_CTL_RUN | bit::SD_CTL_DEIE);
            // The lap clock starts at RUN: the ring can't lap before it, and
            // the setup above (programming, codec verbs that wait for their
            // responses) took long enough on QEMU that a clock started
            // before it made the first pass look like a lost lap.
            if let Some(slot) = cap.slot.as_mut() {
                slot.last_tick = crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
            }
            CAPTURE_STARTS.fetch_add(1, Ordering::Relaxed);
            started = Some(slot_generation(cap));
            #[cfg(feature = "neo-test")]
            {
                let p4 = tsc_now();
                for (i, d) in [p1 - p0, p2 - p1, p3 - p2, p4 - p3].into_iter().enumerate() {
                    START_PART_MAX[i].fetch_max(d, Ordering::Relaxed);
                }
            }
        } else {
            slot.queue.stop();
            if !stop_and_hide(ctrl, cap) {
                return Err(CallError::NoDevice);
            }
        }
        Ok(())
    });
    if let Some(generation) = started {
        crate::hda_log!("audio-hda: capture gen={} running", generation);
    }
    r
}

pub(super) fn query(obj: &AudioStream, selector: u64) -> Result<u64, CallError> {
    let mut guard = CTRL.lock();
    let ctrl = guard.as_mut().ok_or(CallError::NoDevice)?;
    let slot = ctrl
        .cap
        .as_ref()
        .and_then(|c| c.slot.as_ref())
        .filter(|s| core::ptr::eq(Arc::as_ptr(&s.obj), obj) && obj.alive())
        .ok_or(CallError::Gone)?;
    slot.queue.query(selector).map_err(CallError::Abi)
}

/// What the capture cells read back.
#[derive(Copy, Clone, Debug, Default)]
#[allow(dead_code)] // gate-consumed
pub struct CaptureReport {
    /// The ledger, ended streams plus the open one: frames completed, read,
    /// discarded, still staged; and overruns.
    pub ledger: (u64, u64, u64, u64),
    pub overruns: u64,
    /// Lost laps that found nothing staged.
    pub empty_laps_lost: u64,
    pub route: Option<(u8, u8)>,
    pub open: bool,
    pub running: bool,
    pub starts: u64,
    pub periods: u64,
    pub teardowns: u64,
    pub indicator_on: bool,
    pub indicator_refusals: u64,
    pub ring_zero: bool,
    pub last_lpib: u64,
    pub running_passes: u64,
    pub sd_ctl: u32,
    pub sd_sts: u8,
    pub state: u64,
}

#[allow(dead_code)] // gate-consumed
pub fn report() -> CaptureReport {
    let guard = CTRL.lock();
    let mut r = CaptureReport {
        ledger: (
            LEDGER_COMPLETED.load(Ordering::Relaxed),
            LEDGER_READ.load(Ordering::Relaxed),
            LEDGER_DISCARDED.load(Ordering::Relaxed),
            0,
        ),
        overruns: LEDGER_OVERRUNS.load(Ordering::Relaxed),
        empty_laps_lost: EMPTY_LAPS_LOST.load(Ordering::Relaxed),
        starts: CAPTURE_STARTS.load(Ordering::Relaxed),
        periods: CAPTURE_PERIODS.load(Ordering::Relaxed),
        teardowns: CAPTURE_TEARDOWNS.load(Ordering::Relaxed),
        indicator_on: indicator::is_on(),
        indicator_refusals: INDICATOR_REFUSALS.load(Ordering::Relaxed),
        last_lpib: LAST_LPIB.load(Ordering::Relaxed),
        running_passes: RUNNING_PASSES.load(Ordering::Relaxed),
        ..Default::default()
    };
    if let Some(ctrl) = guard.as_ref() {
        if let Some(cap) = ctrl.cap.as_ref() {
            r.route = Some((cap.route.adc, cap.route.pin));
            r.open = cap.slot.is_some();
            r.running = ctrl.regs.r8(cap.sd + reg::SD_CTL0) & bit::SD_CTL_RUN != 0;
            r.sd_ctl = ctrl.regs.r32(cap.sd + reg::SD_CTL0);
            r.sd_sts = ctrl.regs.r8(cap.sd + reg::SD_STS);
            r.state = cap
                .slot
                .as_ref()
                .and_then(|s| s.queue.query(abi::QUERY_STATE).ok())
                .unwrap_or(u64::MAX);
            if let Some(slot) = cap.slot.as_ref() {
                let (c, rd, d) = slot.queue.ledger();
                r.ledger.0 += c;
                r.ledger.1 += rd;
                r.ledger.2 += d;
                r.ledger.3 += slot.queue.staged() as u64;
                r.overruns += slot.queue.query(abi::QUERY_OVERRUNS).unwrap_or(0);
            }
        }
        r.ring_zero = ctrl.cap_pcm.as_ref().is_none_or(|pcm| {
            // SAFETY: owned, HHDM-mapped span of PCM_BYTES; read only.
            let bytes = unsafe { core::slice::from_raw_parts(pcm.as_mut_ptr(), PCM_BYTES) };
            bytes.iter().all(|&b| b == 0)
        });
    }
    r
}

/// Relay 856 controls (see the statics above).
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_capture_lose_laps(n: u32) {
    DEBUG_CAPTURE_LOSE_LAPS.store(n, Ordering::Release);
}
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_capture_churn(n: u32) {
    DEBUG_CAPTURE_CHURN.store(n, Ordering::Release);
}
/// The longest a capture START held the driver lock (TSC cycles).
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_start_hold_max() -> u64 {
    START_HOLD_MAX.load(Ordering::Relaxed)
}
/// A START's longest parts (TSC cycles): program, canary+status, verbs,
/// RUN and after.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_start_parts_max() -> [u64; 5] {
    let mut v = [0; 5];
    for (i, x) in v.iter_mut().take(4).enumerate() {
        *x = START_PART_MAX[i].load(Ordering::Relaxed);
    }
    v[4] = SHOW_MAX.load(Ordering::Relaxed);
    v
}
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_canary_period() {
    DEBUG_CANARY_PERIOD.store(true, Ordering::Release);
}
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_double_run() {
    DEBUG_DOUBLE_RUN.store(true, Ordering::Release);
}

/// R3's raw-overrun control: the next staging-full overrun also discards
/// what was staged, so the reader drains nothing with no lap lost.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_empty_overrun() {
    DEBUG_EMPTY_OVERRUN.store(true, Ordering::Release);
}

/// The capture cell's controls: lose the next staged period unaccounted;
/// count one overrun that never happened.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_lose_period() {
    DEBUG_LOSE_PERIOD.store(true, Ordering::Release);
}

#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_phantom_overrun() {
    DEBUG_PHANTOM_OVERRUN.store(true, Ordering::Release);
}

/// The test seams: fill the ring with the canary at the next START; make
/// the next START's indicator count as not shown; how many staged periods
/// still held the canary.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_canary(on: bool) {
    DEBUG_CANARY.store(on, Ordering::Release);
}

#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_hide_indicator() {
    DEBUG_HIDE_INDICATOR.store(true, Ordering::Release);
}

#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_canary_left() -> u64 {
    CANARY_LEFT.load(Ordering::Relaxed)
}

/// Failure-path seams (neo-test): the next `n` capture stops report a
/// timeout without touching the hardware; the controller-wide engine stop
/// reports an engine that would not stop; staged periods carry a non-zero
/// pattern.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_stop_fails(n: u32) {
    DEBUG_STOP_FAILS.store(n, Ordering::Release);
}

#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_engines_stuck(on: bool) {
    DEBUG_ENGINES_STUCK.store(on, Ordering::Release);
}

#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_fill(on: bool) {
    DEBUG_FILL.store(on, Ordering::Release);
}

/// `(slots dropped, of which held non-zero staging before the scrub, of
/// which still non-zero after it)`: the backing storage, read volatile.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_scrub_counts() -> (u64, u64, u64) {
    (
        SLOT_DROPS.load(Ordering::Relaxed),
        SLOT_DROPS_HELD_DATA.load(Ordering::Relaxed),
        SLOT_DROPS_DIRTY.load(Ordering::Relaxed),
    )
}

#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_filled_periods() -> u64 {
    FILLED_PERIODS.load(Ordering::Relaxed)
}

/// The open slot's private staging, read volatile: `Some(true)` when every
/// byte is zero, `None` with no slot.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn debug_staging_is_zero() -> Option<bool> {
    let guard = CTRL.lock();
    let slot = guard.as_ref()?.cap.as_ref()?.slot.as_ref()?;
    Some(slot.staging.storage_is_zero())
}
