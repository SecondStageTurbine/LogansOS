// SPDX-License-Identifier: MPL-2.0
//! Block-device backed scenario log sink.
//!
//! This is intentionally small and synchronous. It is for bare-metal scenario
//! evidence capture where post-run extraction matters more than latency.

extern crate alloc;

use crate::sync::spin::Mutex;
use alloc::sync::Arc;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::drivers::block::{BlockDevice, BlockError, BlockResult, DmaBuffer};
use crate::serial_println;

pub type BlockDeviceHandle = Arc<dyn BlockDevice>;

/// Single source with the block write guard (`write_guard_logic`).
pub const LOG_MAGIC: &[u8; 11] = crate::drivers::block::write_guard_logic::LOG_MAGIC;
pub const HEADER_SIZE: usize = crate::drivers::block::write_guard_logic::LOG_HEADER_SIZE;
pub const DEFAULT_REGION_OFFSET: u64 = crate::drivers::block::write_guard_logic::LOG_REGION_OFFSET;
pub const DEFAULT_REGION_SIZE: u64 = 16 * 1024 * 1024;
/// v3 adds the BLAKE3 seal in the header's last 32 bytes (the write guard
/// arms the region only on a sealed header).
pub const HEADER_VERSION: u32 = crate::drivers::block::write_guard_logic::LOG_HEADER_VERSION;

const MAGIC_FIELD_LEN: usize = 16;
const BUILD_ID_LEN: usize = 32;
const SCENARIO_NAME_LEN: usize = 64;
const STAGING_SIZE: usize = 4096;
const OFFSET_REGION_SIZE: usize = 0x010;
const OFFSET_WRITE_CURSOR: usize = 0x018;
const OFFSET_BUILD_ID: usize = 0x020;
const OFFSET_SCENARIO_NAME: usize = 0x040;
const OFFSET_START_TIMESTAMP_NS: usize = 0x080;
const OFFSET_HEADER_VERSION: usize = 0x088;
const OFFSET_DEGRADATION_REASON: usize = 0x08c;
const OFFSET_DEGRADATION_OP: usize = 0x090;
const OFFSET_DEGRADATION_LBA: usize = 0x098;
const OFFSET_DEGRADATION_CURSOR: usize = 0x0a0;

static SINK: Mutex<Option<BlockDeviceLogSink>> = Mutex::new(None);
static IN_FLUSH: AtomicBool = AtomicBool::new(false);

/// OT-90: set once the clean shutdown has finished with the sink (after K3's
/// flush, or past its deadline, when an abandoned step may hold [`SINK`] or
/// wait on the sink's disk). From then on nothing here locks or writes, so
/// the power path's own prints and flushes never wait on that disk (Chad
/// #199 item 2, #267 3b); the UART still has every line.
#[cfg(feature = "power-clean")]
static CLOSED: AtomicBool = AtomicBool::new(false);

/// Close the sink for good (see [`CLOSED`]).
#[cfg(feature = "power-clean")]
pub fn close() {
    CLOSED.store(true, Ordering::Release);
}

fn closed() -> bool {
    #[cfg(feature = "power-clean")]
    return CLOSED.load(Ordering::Acquire);
    #[cfg(not(feature = "power-clean"))]
    false
}
static DROPPED_RECURSIVE_LOGS: AtomicU64 = AtomicU64::new(0);
/// Lines dropped because `SINK` was contended (CP-37: this path must never
/// spin — see `write_fmt`). Surfaced with the degradation line so a dropped
/// line is never silent loss.
static DROPPED_CONTENDED_LOGS: AtomicU64 = AtomicU64::new(0);
/// CPUs (bit = `current_cpu_id`) inside a stage-only section (OT-83 F1,
/// CP-71): their lines are staged or dropped, never waited for or flushed.
static STAGE_ONLY_CPUS: AtomicU64 = AtomicU64::new(0);

/// `sink_gate_gs_mask`: set the stage-only mask directly (another CPU's bit).
#[cfg(feature = "neo-test-sink-gate-gs-mask")]
pub fn debug_set_stage_only_mask(mask: u64) {
    STAGE_ONLY_CPUS.store(mask, Ordering::Release);
}
/// Lines were staged without a flush; the next `flush_pending` writes them.
static FLUSH_PENDING: AtomicBool = AtomicBool::new(false);

pub struct BlockDeviceLogSink {
    device: BlockDeviceHandle,
    region_offset: u64,
    region_size: u64,
    write_cursor: AtomicU64,
    inner: Mutex<SinkInner>,
}

struct SinkInner {
    staging: [u8; STAGING_SIZE],
    staged: usize,
    degraded: bool,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u32)]
pub enum DegradationReason {
    None = 0,
    Io = 1,
    InvalidRequest = 2,
    Unsupported = 3,
    Other = 4,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u32)]
pub enum DegradationOp {
    Idle = 0,
    ReadBlockForRmw = 1,
    WriteBlockPayload = 2,
    WriteBlockHeaderRewrite = 3,
    DeviceFlushAfterWrite = 4,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct DegradationMarker {
    reason: DegradationReason,
    op: DegradationOp,
    lba: u64,
    cursor: u64,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
struct BlockWriteFailure {
    err: BlockError,
    op: DegradationOp,
    lba: u64,
}

impl BlockDeviceLogSink {
    pub fn new(
        device: BlockDeviceHandle,
        region_offset: u64,
        region_size: u64,
    ) -> BlockResult<Self> {
        let geometry = device.geometry();
        let block_size = geometry.logical_block_size as u64;
        if region_size < HEADER_SIZE as u64
            || block_size == 0
            || !region_offset.is_multiple_of(block_size)
        {
            return Err(BlockError::InvalidRequest);
        }

        let capacity = geometry
            .block_count
            .checked_mul(block_size)
            .ok_or(BlockError::InvalidRequest)?;
        let end = region_offset
            .checked_add(region_size)
            .ok_or(BlockError::InvalidRequest)?;
        if end > capacity {
            return Err(BlockError::InvalidRequest);
        }

        Ok(Self {
            device,
            region_offset,
            region_size,
            write_cursor: AtomicU64::new(0),
            inner: Mutex::new(SinkInner {
                staging: [0; STAGING_SIZE],
                staged: 0,
                degraded: false,
            }),
        })
    }

    pub fn install(self) -> BlockResult<()> {
        if SINK.lock().is_some() {
            return Err(BlockError::Unsupported);
        }

        // Zenbook lane: the region must already carry a sealed v3 header
        // for exactly this region (`cargo xtask log-sink-header`, provisioned
        // on a disk set aside for the log) before the sink writes anything.
        // A disk without one is not ours: refuse.
        let claimed = self.provisioned_region_size();
        if claimed != Some(self.region_size) {
            serial_println!(
                "[ kernel ] block-log-sink: REFUSED: no sealed NEO_LOG_v1 header for a 0x{:x}-byte region at 0x{:x} on driver={} (found {:?}) - not writing this disk",
                self.region_size,
                self.region_offset,
                self.device.identity().driver,
                claimed
            );
            return Err(BlockError::WriteRefused);
        }

        self.rewrite_header(0).map_err(|failure| failure.err)?;
        *SINK.lock() = Some(self);
        // Serial phase A: the UART verdict was decided before any sink was
        // installed; its one delivery here, the sink's first line (the
        // assignment's guard dropped at the end of its statement).
        #[cfg(feature = "serial-probe")]
        crate::drivers::console::serial::presence::deliver_to_sink();
        Ok(())
    }

    /// The region size the sealed header at the region's start claims, if it
    /// validates (`write_guard_logic::log_region_bytes`). Read only.
    fn provisioned_region_size(&self) -> Option<u64> {
        let block_size = self.device.geometry().logical_block_size as usize;
        if block_size == 0 || !HEADER_SIZE.is_multiple_of(block_size) {
            return None;
        }
        let buffer = DmaBuffer::alloc_zeroed(HEADER_SIZE).ok()?;
        self.device
            .read_block(
                self.region_offset / block_size as u64,
                core::slice::from_ref(&buffer),
            )
            .ok()?;
        // SAFETY: filled by the read above; not shared with a request.
        let bytes = unsafe { buffer.as_slice() };
        crate::drivers::block::write_guard_logic::log_region_bytes(bytes.try_into().ok()?)
    }

    fn append(&self, bytes: &[u8]) {
        #[cfg(feature = "neo-test-irq-sink-flush")]
        crate::test_harness::irq_sink_flush::note_step(3);
        let mut degradation = None;
        let mut inner = self.inner.lock();
        let mut remaining = bytes;

        while !remaining.is_empty() {
            if inner.degraded {
                inner.staged = 0;
                break;
            }

            let free = STAGING_SIZE - inner.staged;
            if free == 0 {
                degradation = self.flush_locked(&mut inner);
                if degradation.is_some() || inner.degraded {
                    break;
                }
                continue;
            }

            let take = free.min(remaining.len());
            let start = inner.staged;
            let end = start + take;
            inner.staging[start..end].copy_from_slice(&remaining[..take]);
            inner.staged = end;
            remaining = &remaining[take..];

            if inner.staged == STAGING_SIZE {
                degradation = self.flush_locked(&mut inner);
                if degradation.is_some() || inner.degraded {
                    break;
                }
            }
        }

        drop(inner);
        if let Some(marker) = degradation {
            let _ = self.write_degradation_marker(marker);
        }
    }

    fn flush_locked(&self, inner: &mut SinkInner) -> Option<DegradationMarker> {
        #[cfg(feature = "neo-test-sink-gate-nmi")]
        crate::test_harness::sink_gate_nmi::note_flush();
        #[cfg(feature = "neo-test-irq-sink-flush")]
        crate::test_harness::irq_sink_flush::note_flush();
        #[cfg(feature = "neo-test-irq-sink-flush")]
        crate::test_harness::irq_sink_flush::note_step(4);
        if inner.staged == 0 {
            return None;
        }
        if inner.degraded {
            inner.staged = 0;
            return None;
        }
        // OT-134 F0: after a fatal report begins nothing here reaches the
        // device, by any route (a full staging buffer on another CPU, a
        // test's exit flush). The staged lines are given up, so a caller
        // that flushes to make room still gets its room.
        #[cfg(not(feature = "fatal-report-flushes"))]
        if fatal_report_begun() {
            inner.staged = 0;
            return None;
        }
        // Relay 1069 item 1: nor from a CPU in a terminal trap, whoever
        // called. The lines stay staged for another CPU to write out.
        #[cfg(not(feature = "fatal-report-flushes"))]
        if terminal_cpu_never_flushes() {
            return None;
        }
        #[cfg(any(
            feature = "neo-test-fatal-report-no-flush",
            feature = "neo-test-fatal-report-nmi-sink",
            feature = "neo-test-sink-gate-panic",
            feature = "neo-test-fatal-peer-in-sink",
            feature = "neo-test-fatal-terminal-flush",
            feature = "neo-test-irq-tail-panic"
        ))]
        FLUSHES.fetch_add(1, Ordering::AcqRel);

        let cursor = self.write_cursor.load(Ordering::Acquire);
        let payload_limit = self.region_size.saturating_sub(HEADER_SIZE as u64);
        if cursor >= payload_limit {
            inner.staged = 0;
            return self.mark_degraded_locked(
                inner,
                DegradationMarker {
                    reason: DegradationReason::InvalidRequest,
                    op: DegradationOp::Idle,
                    lba: 0,
                    cursor,
                },
            );
        }

        let writable = (payload_limit - cursor).min(inner.staged as u64) as usize;
        let payload_offset = self.region_offset + HEADER_SIZE as u64 + cursor;
        let staged = inner.staged;
        let bytes = &inner.staging[..writable];

        IN_FLUSH.store(true, Ordering::Release);
        let result =
            match self.write_bytes_at(payload_offset, bytes, DegradationOp::WriteBlockPayload) {
                Ok(()) => {
                    let new_cursor = cursor + writable as u64;
                    self.write_cursor.store(new_cursor, Ordering::Release);
                    match self.rewrite_header(new_cursor) {
                        Ok(()) => {
                            if self.device.supports_flush() {
                                self.device.flush().map_err(|err| BlockWriteFailure {
                                    err,
                                    op: DegradationOp::DeviceFlushAfterWrite,
                                    lba: 0,
                                })
                            } else {
                                Ok(())
                            }
                        }
                        Err(failure) => Err(failure),
                    }
                }
                Err(failure) => Err(failure),
            };
        IN_FLUSH.store(false, Ordering::Release);

        match result {
            Ok(()) => {
                inner.staged = 0;
                if writable < staged {
                    self.mark_degraded_locked(
                        inner,
                        DegradationMarker {
                            reason: DegradationReason::InvalidRequest,
                            op: DegradationOp::Idle,
                            lba: 0,
                            cursor: cursor + writable as u64,
                        },
                    )
                } else {
                    None
                }
            }
            Err(failure) => {
                inner.staged = 0;
                self.mark_degraded_locked(
                    inner,
                    DegradationMarker {
                        reason: degradation_reason(failure.err),
                        op: failure.op,
                        lba: failure.lba,
                        cursor: self.write_cursor.load(Ordering::Acquire),
                    },
                )
            }
        }
    }

    fn mark_degraded_locked(
        &self,
        inner: &mut SinkInner,
        marker: DegradationMarker,
    ) -> Option<DegradationMarker> {
        if inner.degraded {
            return None;
        }
        inner.degraded = true;
        let dropped = DROPPED_RECURSIVE_LOGS.load(Ordering::Acquire);
        let already_in_flush = IN_FLUSH.swap(true, Ordering::AcqRel);
        serial_println!(
            "[ kernel ] block-log-sink: degraded reason={:?} op={:?} lba={} cursor={} recursive_drops={} contended_drops={}",
            marker.reason,
            marker.op,
            marker.lba,
            marker.cursor,
            dropped,
            DROPPED_CONTENDED_LOGS.load(Ordering::Acquire),
        );
        IN_FLUSH.store(already_in_flush, Ordering::Release);
        Some(marker)
    }

    fn rewrite_header(&self, cursor: u64) -> Result<(), BlockWriteFailure> {
        let mut header = [0u8; HEADER_SIZE];
        serialize_header(
            &mut header,
            self.region_size,
            cursor,
            build_id_bytes(),
            scenario_name_bytes(),
            0,
            DegradationMarker::none(cursor),
        );
        self.write_bytes_at(
            self.region_offset,
            &header,
            DegradationOp::WriteBlockHeaderRewrite,
        )
    }

    fn write_degradation_marker(&self, marker: DegradationMarker) -> BlockResult<()> {
        // OT-134 F0: a caller that left `flush_locked` with a marker to
        // write and then saw a fatal report begin writes nothing.
        #[cfg(not(feature = "fatal-report-flushes"))]
        if fatal_report_begun() || terminal_cpu_never_flushes() {
            return Ok(());
        }
        let block_size = self.device.geometry().logical_block_size as usize;
        if block_size == 0
            || !HEADER_SIZE.is_multiple_of(block_size)
            || !self.region_offset.is_multiple_of(block_size as u64)
        {
            return Err(BlockError::InvalidRequest);
        }

        let buffer = DmaBuffer::alloc_zeroed(HEADER_SIZE).map_err(|_| BlockError::Io)?;
        unsafe {
            serialize_header(
                buffer
                    .as_mut_slice()
                    .try_into()
                    .map_err(|_| BlockError::InvalidRequest)?,
                self.region_size,
                marker.cursor,
                build_id_bytes(),
                scenario_name_bytes(),
                0,
                marker,
            );
        }

        let already_in_flush = IN_FLUSH.swap(true, Ordering::AcqRel);
        let result = self.device.write_block(
            self.region_offset / block_size as u64,
            core::slice::from_ref(&buffer),
        );
        IN_FLUSH.store(already_in_flush, Ordering::Release);
        result
    }

    fn write_bytes_at(
        &self,
        absolute_offset: u64,
        bytes: &[u8],
        write_op: DegradationOp,
    ) -> Result<(), BlockWriteFailure> {
        if bytes.is_empty() {
            return Ok(());
        }

        let block_size = self.device.geometry().logical_block_size as usize;
        if block_size == 0 {
            return Err(BlockWriteFailure {
                err: BlockError::InvalidRequest,
                op: DegradationOp::Idle,
                lba: 0,
            });
        }

        let mut copied = 0usize;
        while copied < bytes.len() {
            let absolute = absolute_offset
                .checked_add(copied as u64)
                .ok_or(BlockWriteFailure {
                    err: BlockError::InvalidRequest,
                    op: write_op,
                    lba: 0,
                })?;
            let lba = absolute / block_size as u64;
            let in_block = (absolute % block_size as u64) as usize;
            let take = (block_size - in_block).min(bytes.len() - copied);
            let buffer = DmaBuffer::alloc_zeroed(block_size).map_err(|_| BlockWriteFailure {
                err: BlockError::Io,
                op: write_op,
                lba,
            })?;

            if in_block != 0 || take != block_size {
                self.device
                    .read_block(lba, core::slice::from_ref(&buffer))
                    .map_err(|err| BlockWriteFailure {
                        err,
                        op: DegradationOp::ReadBlockForRmw,
                        lba,
                    })?;
            }

            unsafe {
                buffer.as_mut_slice()[in_block..in_block + take]
                    .copy_from_slice(&bytes[copied..copied + take]);
            }
            self.device
                .write_block(lba, core::slice::from_ref(&buffer))
                .map_err(|err| BlockWriteFailure {
                    err,
                    op: write_op,
                    lba,
                })?;
            copied += take;
        }

        Ok(())
    }
}

pub fn serialize_header(
    header: &mut [u8; HEADER_SIZE],
    region_size: u64,
    write_cursor: u64,
    build_id: [u8; BUILD_ID_LEN],
    scenario_name: [u8; SCENARIO_NAME_LEN],
    start_timestamp_ns: u64,
    degradation: DegradationMarker,
) {
    header[..MAGIC_FIELD_LEN].fill(0);
    header[..LOG_MAGIC.len()].copy_from_slice(LOG_MAGIC);
    header[OFFSET_REGION_SIZE..OFFSET_REGION_SIZE + 8].copy_from_slice(&region_size.to_le_bytes());
    header[OFFSET_WRITE_CURSOR..OFFSET_WRITE_CURSOR + 8]
        .copy_from_slice(&write_cursor.to_le_bytes());
    header[OFFSET_BUILD_ID..OFFSET_BUILD_ID + BUILD_ID_LEN].copy_from_slice(&build_id);
    header[OFFSET_SCENARIO_NAME..OFFSET_SCENARIO_NAME + SCENARIO_NAME_LEN]
        .copy_from_slice(&scenario_name);
    header[OFFSET_START_TIMESTAMP_NS..OFFSET_START_TIMESTAMP_NS + 8]
        .copy_from_slice(&start_timestamp_ns.to_le_bytes());
    header[OFFSET_HEADER_VERSION..OFFSET_HEADER_VERSION + 4]
        .copy_from_slice(&HEADER_VERSION.to_le_bytes());
    header[OFFSET_DEGRADATION_REASON..OFFSET_DEGRADATION_REASON + 4]
        .copy_from_slice(&(degradation.reason as u32).to_le_bytes());
    header[OFFSET_DEGRADATION_OP..OFFSET_DEGRADATION_OP + 4]
        .copy_from_slice(&(degradation.op as u32).to_le_bytes());
    header[OFFSET_DEGRADATION_LBA..OFFSET_DEGRADATION_LBA + 8]
        .copy_from_slice(&degradation.lba.to_le_bytes());
    header[OFFSET_DEGRADATION_CURSOR..OFFSET_DEGRADATION_CURSOR + 8]
        .copy_from_slice(&degradation.cursor.to_le_bytes());
    crate::drivers::block::write_guard_logic::seal_log_header(header);
}

pub fn write_fmt(args: fmt::Arguments<'_>) {
    #[cfg(feature = "neo-test-irq-sink-flush")]
    crate::test_harness::irq_sink_flush::note_step(1);
    if closed() {
        return;
    }
    if IN_FLUSH.load(Ordering::Acquire) {
        DROPPED_RECURSIVE_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    }
    if on_stage_only_cpu() {
        write_fmt_staged(args);
        return;
    }

    // NEVER block here (OT-61 C1.1, CP-37). `SINK` is a plain `spin::Mutex`, and
    // this function is reached from BOTH:
    //   - kernel context at IF=1 — every `serial_println!` (`serial::_print`
    //     calls `log::write_fmt` *outside* its `without_interrupts` block), which
    //     is therefore fully preemptible while holding `SINK`; and
    //   - a syscall body at IF=0 — `sys_write` → `serial::write_bytes` → here,
    //     where `SYSCALL` masked interrupts and nothing can preempt us.
    // That is the CP-37 asymmetry exactly: a kernel printer preempted mid-section
    // leaves `SINK` held by an off-CPU thread, and a `sys_write` on the SAME cpu
    // then spins for it with interrupts masked — so the holder can never be
    // rescheduled to release it. Unbreakable, silent, and the guest wedges until
    // the harness times out. Observed on the `threads_futex` gate scenario after
    // the pmap instance of CP-37 was fixed and the battery began getting far
    // enough to do heavy `sys_write` logging.
    //
    // Making `SINK` IRQ-safe was rejected: the flush path performs block-device
    // I/O, and holding it with interrupts masked across a completion wait would
    // trade this deadlock for a worse one (CP-2/CP-3).
    //
    // So a contended acquire DROPS the line rather than waiting — the same
    // posture this module already takes for recursion (`IN_FLUSH` above). The
    // serial UART, which is the primary channel, has already received these bytes
    // before we are called; this sink is the durable/bare-metal copy. Drops are
    // COUNTED and reported (see `note_degraded`) so loss is never silent.
    let Some(guard) = SINK.try_lock() else {
        DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    };
    #[cfg(feature = "neo-test-irq-sink-flush")]
    crate::test_harness::irq_sink_flush::note_step(2);
    let Some(sink) = guard.as_ref() else {
        return;
    };
    // B-38 (CP-130): never start block I/O for the log while this thread
    // holds a block gate (a virtio-blk `io_gate`): the line only stages. On
    // the sink's own device the flush would wait for the gate this thread
    // holds, for good; on another device, taking a second gate at the same
    // level trips the lock-order check. The line stays in the staging buffer
    // with every other line and goes out at the next flush (a print that
    // fills the buffer, `flush_pending`, `flush`, or the panic path's drain).
    #[cfg(not(feature = "sink-gate-stage-off"))]
    if crate::drivers::block::virtio_blk::gate_state()
        != crate::drivers::block::virtio_blk::GateState::NotHeld
    {
        let Some(mut inner) = sink.inner.try_lock() else {
            DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
            return;
        };
        let mut stage = StageOnly(&mut inner);
        let _ = stage.write_fmt(args);
        FLUSH_PENDING.store(true, Ordering::Release);
        #[cfg(feature = "neo-test-sink-gate-flush")]
        crate::test_harness::sink_gate_flush::note_gate_staged();
        #[cfg(feature = "neo-test-sink-gate-gs")]
        crate::test_harness::sink_gate_gs::note_gate_staged();
        return;
    }

    let mut writer = SinkWriter { sink };
    let _ = writer.write_fmt(args);
}

/// Serial phase A: stage one line in the installed sink, waiting for `SINK`
/// (never use at IF=0: CP-71). Only a successful `install`'s delivery uses
/// it, from its caller's normal context. True when the sink took the line
/// (installed and not degraded).
#[cfg(feature = "serial-probe")]
pub fn write_fmt_waiting(args: fmt::Arguments<'_>) -> bool {
    debug_assert!(
        x86_64::instructions::interrupts::are_enabled(),
        "write_fmt_waiting at IF=0 (CP-71)"
    );
    let guard = SINK.lock();
    let Some(sink) = guard.as_ref() else {
        return false;
    };
    // `serial_probe_sink_failed`: the sink degraded between install and this
    // delivery (as a printer filling it on a failing disk would leave it).
    #[cfg(feature = "neo-test-serial-probe-sink-failed")]
    {
        sink.inner.lock().degraded = true;
    }
    let mut writer = SinkWriter { sink };
    let _ = writer.write_fmt(args);
    !sink.inner.lock().degraded
}

/// How long the panic path tries a sink lock before giving up, in spin
/// iterations (well over a millisecond; the holder may be the CPU that
/// panicked, so this can never become a wait).
#[cfg(any(feature = "fb-progress-console", serial_b0))]
const PANIC_LOCK_SPINS: u32 = 1_000_000;

/// `try_lock`, retried for a bounded number of spins.
#[cfg(any(feature = "fb-progress-console", serial_b0))]
fn try_lock_bounded<T>(lock: &Mutex<T>) -> Option<crate::sync::spin::MutexGuard<'_, T>> {
    for _ in 0..PANIC_LOCK_SPINS {
        if let Some(guard) = lock.try_lock() {
            return Some(guard);
        }
        core::hint::spin_loop();
    }
    None
}

/// Panic path (R1 pass 2): stage the line without ever blocking or flushing
/// inline. Both locks are tried with a bounded wait, and what does not fit in
/// the staging buffer is dropped, counted. `panic_flush` writes it out once.
#[cfg(any(feature = "fb-progress-console", serial_b0))]
pub fn write_fmt_panicking(args: fmt::Arguments<'_>) {
    if closed() {
        return;
    }
    if IN_FLUSH.load(Ordering::Acquire) {
        DROPPED_RECURSIVE_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    }
    let Some(guard) = try_lock_bounded(&SINK) else {
        DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    };
    let Some(sink) = guard.as_ref() else {
        return;
    };
    let Some(mut inner) = try_lock_bounded(&sink.inner) else {
        DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    };
    let mut stage = StageOnly(&mut inner);
    let _ = stage.write_fmt(args);
}

/// Copies into the staging buffer and never flushes.
struct StageOnly<'a>(&'a mut SinkInner);

impl Write for StageOnly<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let inner = &mut *self.0;
        if inner.degraded {
            return Ok(());
        }
        let take = (STAGING_SIZE - inner.staged).min(s.len());
        inner.staging[inner.staged..inner.staged + take].copy_from_slice(&s.as_bytes()[..take]);
        inner.staged += take;
        if take < s.len() {
            DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

/// OT-134 F0: a fatal report has begun (a ring-0 trap, a stack canary).
/// Whatever was interrupted may hold an allocator or a driver lock, or be
/// in the middle of a request, so this report does no block I/O at all:
/// [`panic_flush`] is skipped. The panic's lines are on the serial port and
/// the screen; this one panic's durable copy is given up.
///
/// OT-134 F0b: the word lives in `neo_fatal::marks` with its setter, so a
/// fatal entry's path holds no panic edge in any code generation; readers
/// are here, as before. With `fatal-report-via-panic` it is here.
#[cfg(not(feature = "fatal-report-via-panic"))]
use neo_fatal::marks::FATAL_REPORT;
#[cfg(all(
    not(feature = "fatal-report-flushes"),
    feature = "fatal-report-via-panic"
))]
static FATAL_REPORT: AtomicBool = AtomicBool::new(false);
/// Panic flushes skipped because of [`FATAL_REPORT`].
#[cfg(not(feature = "fatal-report-flushes"))]
static PANIC_FLUSHES_SKIPPED: AtomicU64 = AtomicU64::new(0);
/// Flushes that reached the device ([`BlockDeviceLogSink::flush_locked`]),
/// for `fatal_report_no_flush` and `fatal_report_nmi_sink`.
#[cfg(any(
    feature = "neo-test-fatal-report-no-flush",
    feature = "neo-test-fatal-report-nmi-sink",
    feature = "neo-test-sink-gate-panic",
    feature = "neo-test-fatal-peer-in-sink",
    feature = "neo-test-fatal-terminal-flush",
    feature = "neo-test-irq-tail-panic"
))]
static FLUSHES: AtomicU64 = AtomicU64::new(0);

/// A fatal report begins on this machine. One store; no lock, no per-CPU
/// state (the caller may be on any stack, with any GS base).
#[cfg(not(feature = "fatal-report-flushes"))]
pub fn fatal_report_begins() {
    #[cfg(not(feature = "fatal-report-via-panic"))]
    neo_fatal::marks::fatal_report_begins();
    #[cfg(feature = "fatal-report-via-panic")]
    FATAL_REPORT.store(true, Ordering::Release);
}

/// `fatal_report_holding_sink`: take the sink's lock and never give it
/// back, as code that faults inside a print's sink section leaves it.
#[cfg(any(
    feature = "neo-test-fatal-report-holding-sink",
    feature = "neo-test-fatal-peer-in-sink"
))]
pub fn hold_sink_lock_for_test() {
    core::mem::forget(SINK.lock());
}

/// Whether a fatal report has begun.
#[cfg(not(feature = "fatal-report-flushes"))]
pub fn fatal_report_begun() -> bool {
    FATAL_REPORT.load(Ordering::Acquire)
}

/// OT-134 F0a (relay 1069 item 1): this CPU is in a terminal trap (an NMI,
/// a fatal kernel trap), so no flush may start from it: not an explicit
/// one (a test kernel's exit, a scenario's phase), not the panic's, not a
/// deferred one. #271 made such a CPU's prints stage; this is the same rule
/// for the calls that are not prints. The terminal NMI no longer sets the
/// machine-wide flag, so without this its CPU could still flush. Atomics
/// and CPUID only: no lock, no GS.
///
/// Off with #271's own switches, which make a terminal CPU unremarkable
/// (`sink-gate-stage-off`, `sink-gate-nmi-unstaged`), and with this rule's
/// control, `fatal-report-terminal-flushes`.
#[cfg(not(feature = "fatal-report-flushes"))]
pub fn terminal_cpu_never_flushes() -> bool {
    #[cfg(all(
        not(feature = "sink-gate-stage-off"),
        not(feature = "sink-gate-nmi-unstaged"),
        not(feature = "fatal-report-terminal-flushes")
    ))]
    {
        in_terminal_trap()
    }
    #[cfg(not(all(
        not(feature = "sink-gate-stage-off"),
        not(feature = "sink-gate-nmi-unstaged"),
        not(feature = "fatal-report-terminal-flushes")
    )))]
    {
        false
    }
}

/// `fatal_report_no_flush`, `fatal_report_nmi_sink`: (panic flushes skipped,
/// flushes that reached the device).
#[cfg(any(
    feature = "neo-test-fatal-report-no-flush",
    feature = "neo-test-fatal-report-nmi-sink",
    feature = "neo-test-sink-gate-panic",
    feature = "neo-test-fatal-peer-in-sink",
    feature = "neo-test-fatal-terminal-flush",
    feature = "neo-test-irq-tail-panic"
))]
pub fn device_flushes_for_test() -> &'static AtomicU64 {
    &FLUSHES
}

/// As above, with the count of panic flushes skipped.
#[cfg(any(
    feature = "neo-test-fatal-report-no-flush",
    feature = "neo-test-fatal-report-nmi-sink"
))]
pub fn fatal_report_counts_for_test() -> (u64, u64) {
    #[cfg(not(feature = "fatal-report-flushes"))]
    let skipped = PANIC_FLUSHES_SKIPPED.load(Ordering::Acquire);
    #[cfg(feature = "fatal-report-flushes")]
    let skipped = 0;
    (skipped, FLUSHES.load(Ordering::Acquire))
}

/// OT-134 P0b: panic drains [`panic_flush`] refused because the panic came
/// from inside a handler body (`irq_tail_panic`'s witness).
#[cfg(feature = "neo-test-irq-tail-panic")]
pub static PANIC_DRAINS_REFUSED_IN_IRQ: AtomicU64 = AtomicU64::new(0);

/// Panic path: one attempt to write the staged lines out, taking each lock
/// only by a bounded try. Skipped if the panic came from inside a flush
/// (its device I/O may be what failed, or hold the driver's lock). No
/// degradation marker is written: that would be a second I/O.
#[cfg(any(feature = "fb-progress-console", serial_b0))]
pub fn panic_flush() {
    if closed() {
        return;
    }
    #[cfg(not(feature = "fatal-report-flushes"))]
    if fatal_report_begun() {
        PANIC_FLUSHES_SKIPPED.fetch_add(1, Ordering::AcqRel);
        // B-38's scenarios witness that the drain was skipped where its
        // own rule (below) forbids it. This return is earlier and skips
        // more; where that rule holds too, its witness is still given.
        #[cfg(all(
            not(feature = "sink-gate-stage-off"),
            not(feature = "sink-gate-panic-by-id"),
            any(
                feature = "neo-test-sink-gate-panic",
                feature = "neo-test-sink-gate-gs"
            )
        ))]
        if crate::arch::x86_64::per_cpu::kernel_gs_slot().is_none()
            || crate::drivers::block::virtio_blk::any_io_gate_held()
        {
            #[cfg(feature = "neo-test-sink-gate-panic")]
            crate::test_harness::sink_gate_panic::note_drain_skipped();
            #[cfg(feature = "neo-test-sink-gate-gs")]
            crate::test_harness::sink_gate_gs::note_drain_skipped();
        }
        return;
    }
    // Relay 1069 item 1: a panic on a CPU in a terminal trap that did not
    // set the flag (the NMI) does not drain either.
    #[cfg(not(feature = "fatal-report-flushes"))]
    if terminal_cpu_never_flushes() {
        return;
    }
    // OT-134 P0b (CP-132): not from inside a handler body. A panic there
    // would start block I/O in the interrupt (the drain's device write, and
    // the log's hashing), with whatever driver or allocator lock the
    // interrupted code holds. The lines stay staged and the panic's serial
    // and screen copies are the record; see `PANIC_DRAINS_REFUSED_IN_IRQ`.
    #[cfg(not(any(feature = "irq-tail-off", feature = "panic-flush-in-interrupt")))]
    if crate::arch::x86_64::per_cpu::in_interrupt() {
        #[cfg(feature = "neo-test-irq-tail-panic")]
        PANIC_DRAINS_REFUSED_IN_IRQ.fetch_add(1, Ordering::AcqRel);
        return;
    }
    if IN_FLUSH.load(Ordering::Acquire) {
        return;
    }
    let Some(guard) = try_lock_bounded(&SINK) else {
        return;
    };
    let Some(sink) = guard.as_ref() else {
        return;
    };
    let Some(mut inner) = try_lock_bounded(&sink.inner) else {
        return;
    };
    // B-38 (CP-130): no block drain unless it is known safe. The lines stay
    // staged and the panic's serial copy is the record:
    // - (relay 1057 F1) the CPU isn't on a kernel GS this code can name (a
    //   fatal trap from ring 3): no block I/O at all from there;
    // - (relay 1057 F2) any virtio-blk `io_gate` is held, by any thread: the
    //   panicking thread may be its holder even when the published current
    //   id says otherwise (a stack canary stop sits between the scheduler's
    //   publication of the next thread and the switch), and its own gate, or
    //   a second gate at the same level, would stop the drain for good.
    #[cfg(all(
        not(feature = "sink-gate-stage-off"),
        not(feature = "sink-gate-panic-by-id")
    ))]
    if crate::arch::x86_64::per_cpu::kernel_gs_slot().is_none()
        || crate::drivers::block::virtio_blk::any_io_gate_held()
    {
        #[cfg(feature = "neo-test-sink-gate-panic")]
        crate::test_harness::sink_gate_panic::note_drain_skipped();
        #[cfg(feature = "neo-test-sink-gate-gs")]
        crate::test_harness::sink_gate_gs::note_drain_skipped();
        return;
    }
    // Test-only control: the reviewed commit's check, by the published id.
    #[cfg(feature = "sink-gate-panic-by-id")]
    if crate::drivers::block::virtio_blk::gate_state()
        == crate::drivers::block::virtio_blk::GateState::Held
    {
        return;
    }
    let _ = sink.flush_locked(&mut inner);
}

/// B-37 confirmation: free bytes in the staging buffer, if the sink is
/// installed and both locks are free.
#[cfg(any(
    feature = "neo-test-irq-sink-flush",
    feature = "neo-test-sink-gate-flush",
    feature = "neo-test-sink-gate-gs",
    feature = "neo-test-sink-gate-nmi",
    feature = "neo-test-sink-gate-panic",
    feature = "neo-test-fatal-peer-in-sink",
    feature = "neo-test-irq-tail-panic"
))]
pub fn debug_staging_free() -> Option<usize> {
    let guard = SINK.try_lock()?;
    let sink = guard.as_ref()?;
    let inner = sink.inner.try_lock()?;
    Some(STAGING_SIZE - inner.staged)
}

/// Enter a stage-only section on this CPU (OT-83 F1, CP-71). Until
/// [`leave_stage_only`], every line this CPU logs is staged or dropped
/// (counted) without waiting for a lock or doing block I/O, and the durable
/// write is left to [`flush_pending`] in normal context. For paths that run
/// at IF=0 where a `SINK` holder may be preempted on this same CPU (the ring-3
/// exception kill). Call with interrupts disabled. Returns whether this CPU
/// was already in a section.
///
/// Precondition (relay 1033): this CPU's own kernel GS is valid, because the
/// bit is found from this CPU's id. The global readiness state is not
/// consulted: a remote fatal mark doesn't invalidate this CPU's base, and the
/// identity is needed to keep the mask right. A caller on an entry path that
/// can run with an unknown local GS must establish kernel GS first.
pub fn enter_stage_only() -> bool {
    let bit = cpu_bit();
    STAGE_ONLY_CPUS.fetch_or(bit, Ordering::AcqRel) & bit != 0
}

/// Leave the section entered by [`enter_stage_only`], passing back what it
/// returned so a nested section does not end its caller's.
pub fn leave_stage_only(was_stage_only: bool) {
    if !was_stage_only {
        STAGE_ONLY_CPUS.fetch_and(!cpu_bit(), Ordering::AcqRel);
    }
}

fn cpu_bit() -> u64 {
    1u64 << (crate::arch::x86_64::per_cpu::current_cpu_id() as u64 % 64)
}

fn on_stage_only_cpu() -> bool {
    // B-37 (CP-129): a maskable interrupt's body is a stage-only section, so a
    // handler's line is staged or dropped (counted), and never flushed (a
    // block write, and with virtio-blk a yield or a park) inside the handler.
    // `flush_pending`, a later print that fills the buffer, or `flush` writes
    // it from thread context.
    #[cfg(not(feature = "irq-depth-off"))]
    if crate::arch::x86_64::per_cpu::in_interrupt() {
        return true;
    }
    // B-38 (relay 1061 open 2): a CPU in a terminal trap (an NMI, a fatal
    // kernel trap) only stages. Those prints can land between the
    // scheduler's publication of the next thread and the switch, where the
    // gate query would name the wrong thread; they never return to retry.
    #[cfg(all(
        not(feature = "sink-gate-stage-off"),
        not(feature = "sink-gate-nmi-unstaged")
    ))]
    if in_terminal_trap() {
        return true;
    }
    // The mask is zero outside a kill, so early boot (GS not yet wired) never
    // reads the CPU id.
    // Relay 999 F6: and never while GS can't be trusted (a fatal trap after
    // the unknown-GS mark, or an AP bringup that never published READY).
    // Relay 1021 R3.1: then the line is STAGED, not written: this CPU may be the
    // one in the section, and only the stage path is safe there.
    let mask = STAGE_ONLY_CPUS.load(Ordering::Acquire);
    // B-38 (relay 1061 open 1, CP-44): another CPU's bit says nothing about
    // this CPU's GS (a ring-3 NMI arrives on the user's GS), so name this CPU
    // through the checked GS base, and stage when it can't be named.
    // Relay 1061 open 1 (a ring-3 NMI printing while another CPU's bit is
    // set) is closed by #265's route: such a handler marks GS unknown first,
    // so `must_stage` stages without reading this CPU's bit.
    super::stage_route::must_stage(mask, crate::sync::held::per_cpu_is_ready(), cpu_bit)
}

/// B-38 (relay 1061 open 2): CPUs in a terminal trap, by APIC id plus one,
/// read through CPUID (no GS: an NMI or a fatal trap may run on the user's
/// GS). Set once on entry; the trap never returns. Past the table's end every
/// CPU stages (`TERMINAL_TRAPS > TERMINAL_SLOTS`).
///
/// OT-134 F0b: the table, its count and the entry's store live in
/// `neo_fatal::marks`, so that a fatal entry's path holds no panic edge in
/// any code generation. The reader is here, as before. With the kill-switch
/// `fatal-report-via-panic` they are here, as they were.
#[cfg(all(
    not(feature = "sink-gate-stage-off"),
    not(feature = "fatal-report-via-panic")
))]
use neo_fatal::marks::{TERMINAL_SLOTS, TERMINAL_TRAP_CPUS, TERMINAL_TRAPS};
#[cfg(all(
    not(feature = "sink-gate-stage-off"),
    feature = "fatal-report-via-panic"
))]
static TERMINAL_TRAP_CPUS: [core::sync::atomic::AtomicU32; TERMINAL_SLOTS] =
    [const { core::sync::atomic::AtomicU32::new(0) }; TERMINAL_SLOTS];
#[cfg(all(
    not(feature = "sink-gate-stage-off"),
    feature = "fatal-report-via-panic"
))]
const TERMINAL_SLOTS: usize = 8;
#[cfg(all(
    not(feature = "sink-gate-stage-off"),
    feature = "fatal-report-via-panic"
))]
static TERMINAL_TRAPS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// This CPU's APIC id, without GS (serial B0's derivation).
#[cfg(not(feature = "sink-gate-stage-off"))]
fn apic_id_by_cpuid() -> u32 {
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    let max_leaf = __cpuid(0).eax;
    let (leaf_b_ebx, leaf_b_edx) = if max_leaf >= 0xb {
        let leaf_b = __cpuid_count(0xb, 0);
        (leaf_b.ebx, leaf_b.edx)
    } else {
        (0, 0)
    };
    crate::drivers::fb::progress_logic::panic_cpu_id(
        max_leaf,
        leaf_b_ebx,
        leaf_b_edx,
        __cpuid(1).ebx,
    )
}

/// B-38 (relay 1061 open 2): an NMI or a fatal kernel trap, first thing:
/// every line this CPU logs from here is staged, never flushed. Lock-free, no
/// GS.
#[cfg(not(feature = "sink-gate-stage-off"))]
pub fn enter_terminal_trap() {
    #[cfg(not(feature = "fatal-report-via-panic"))]
    neo_fatal::marks::enter_terminal_trap(neo_fatal::cpu::apic_id());
    #[cfg(feature = "fatal-report-via-panic")]
    {
        let n = TERMINAL_TRAPS.fetch_add(1, Ordering::AcqRel);
        if n < TERMINAL_SLOTS {
            TERMINAL_TRAP_CPUS[n].store(apic_id_by_cpuid().wrapping_add(1), Ordering::Release);
        }
    }
}

#[cfg(not(feature = "sink-gate-stage-off"))]
fn in_terminal_trap() -> bool {
    let n = TERMINAL_TRAPS.load(Ordering::Acquire);
    if n == 0 {
        return false;
    }
    if n > TERMINAL_SLOTS {
        return true;
    }
    let me = apic_id_by_cpuid().wrapping_add(1);
    TERMINAL_TRAP_CPUS[..n]
        .iter()
        .any(|slot| slot.load(Ordering::Acquire) == me)
}

/// Stage a line without waiting or flushing: both locks are tried once, and a
/// contended lock or a full staging buffer drops the line, counted.
fn write_fmt_staged(args: fmt::Arguments<'_>) {
    let Some(guard) = SINK.try_lock() else {
        DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    };
    #[cfg(feature = "neo-test-sink-gate-gs")]
    crate::test_harness::sink_gate_gs::note_stage_only_staged();
    #[cfg(feature = "neo-test-sink-gate-nmi")]
    crate::test_harness::sink_gate_nmi::note_staged();
    let Some(sink) = guard.as_ref() else {
        return;
    };
    let Some(mut inner) = sink.inner.try_lock() else {
        DROPPED_CONTENDED_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    };
    let mut stage = StageOnly(&mut inner);
    let _ = stage.write_fmt(args);
    FLUSH_PENDING.store(true, Ordering::Release);
    #[cfg(feature = "neo-test-irq-sink-flush")]
    crate::test_harness::irq_sink_flush::note_staged();
}

/// The durable copy's one route into the log (OT-134 F0b; relay 1072 item
/// 7): put a published fatal record's **whole** line into the staging
/// buffer, or put nothing and say so. Unlike [`write_fmt`], which may drop a
/// line it cannot take, this reports whether the line was accepted, so the
/// reader commits a record only when it was.
///
/// It never waits and never starts block I/O: both locks are tried once,
/// and the line only stages (the flush that writes it out is
/// [`flush_pending`]'s own). Refused, with nothing staged: the sink is
/// closed or not installed, a flush is in progress on this CPU's path
/// (`IN_FLUSH`), either lock is held, the sink is degraded, or the buffer
/// has no room for the whole line (the flush flag is set so room is made).
/// After acceptance the line is an ordinary staged line: a device failure
/// at its flush is the sink's ordinary limit.
#[cfg(not(feature = "fatal-report-via-panic"))]
fn accept_fatal_record_line(line: &[u8]) -> bool {
    if closed() || IN_FLUSH.load(Ordering::Acquire) {
        return false;
    }
    let Some(guard) = SINK.try_lock() else {
        return false;
    };
    let Some(sink) = guard.as_ref() else {
        return false;
    };
    let Some(mut inner) = sink.inner.try_lock() else {
        return false;
    };
    if inner.degraded {
        return false;
    }
    if STAGING_SIZE - inner.staged < line.len() {
        FLUSH_PENDING.store(true, Ordering::Release);
        return false;
    }
    let at = inner.staged;
    inner.staging[at..at + line.len()].copy_from_slice(line);
    inner.staged += line.len();
    FLUSH_PENDING.store(true, Ordering::Release);
    true
}

/// `sink_gate_nmi_stage`: lines of published fatal records the log
/// accepted, and refused.
#[cfg(feature = "neo-test-sink-gate-nmi")]
static FATAL_LINES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// `(accepted, refused)`.
#[cfg(feature = "neo-test-sink-gate-nmi")]
pub fn fatal_line_counts_for_test() -> (u64, u64) {
    (
        FATAL_LINES[0].load(Ordering::Acquire),
        FATAL_LINES[1].load(Ordering::Acquire),
    )
}

/// `sink_gate_nmi_stage`: run `f` with the sink's outer lock held, as a
/// printer on another CPU would hold it, and give it back.
#[cfg(feature = "neo-test-sink-gate-nmi")]
pub fn with_sink_held_for_test<R>(f: impl FnOnce() -> R) -> R {
    let _guard = SINK.lock();
    f()
}

/// See [`flush_pending`]. Not on a fatal path: this is ordinary kernel code
/// and may lock like any other log line.
///
/// Each record is **reserved** by one reader (a compare-exchange in the
/// reporter's crate), offered to the log whole, and marked logged only when
/// the log accepted it. If the log refused it the reservation is given back
/// and the loop stops: a later drain tries again. So a record is delivered
/// at most once, and is not consumed by a drain that could not deliver it.
#[cfg(all(
    not(feature = "fatal-report-via-panic"),
    not(feature = "fatal-slot-log-off")
))]
fn log_published_fatal_records() {
    if !neo_fatal::slots::any_unlogged() {
        return;
    }
    // A CPU in a terminal trap, or after a fatal report began, writes
    // nothing; the record stays for a CPU that may.
    #[cfg(not(feature = "fatal-report-flushes"))]
    if fatal_report_begun() || terminal_cpu_never_flushes() {
        return;
    }
    while let Some((slot, record)) = neo_fatal::slots::reserve_unlogged() {
        let mut line = [0u8; 224];
        let len = neo_fatal::report::line_into(&record, slot, &mut line[..223]);
        line[len] = b'\n';
        // (`fatal-slot-log-drops` is the control relay 1072 asked for: the
        // record is marked logged and its line is never delivered.)
        let accepted =
            cfg!(feature = "fatal-slot-log-drops") || accept_fatal_record_line(&line[..len + 1]);
        #[cfg(feature = "neo-test-sink-gate-nmi")]
        if !cfg!(feature = "fatal-slot-log-drops") {
            FATAL_LINES[if accepted { 0 } else { 1 }].fetch_add(1, Ordering::AcqRel);
        }
        if accepted {
            neo_fatal::slots::commit_logged(slot);
        } else {
            neo_fatal::slots::release_unlogged(slot);
            break;
        }
    }
}

/// Normal context: write out lines a stage-only section left staged. Never
/// waits — if either sink lock is held the flag stays set for the next call (the holder
/// is running and will itself flush when its staging fills).
pub fn flush_pending() {
    if closed() {
        return;
    }
    // OT-134 F0b: the durable copy of a fatal record another CPU published
    // (a terminal NMI's, or a CPU that lost the claim). That CPU has halted
    // and reached no device; this one, in ordinary context on its own stack
    // and locks, stages the record's line in the log, and the flush below
    // writes it out. A record is marked logged only when the log accepted
    // its whole line, and only a slot that reads READY is read.
    #[cfg(all(
        not(feature = "fatal-report-via-panic"),
        not(feature = "fatal-slot-log-off")
    ))]
    log_published_fatal_records();
    flush_pending_staged();
    // A record the buffer had no room for is offered again now that the
    // flush made room; its line goes out at the next call.
    #[cfg(all(
        not(feature = "fatal-report-via-panic"),
        not(feature = "fatal-slot-log-off")
    ))]
    log_published_fatal_records();
}

/// [`flush_pending`]'s flush. (Inlined under the kill switch, where it is
/// the whole of `flush_pending`, as before F0b.)
#[cfg_attr(feature = "fatal-report-via-panic", inline(always))]
fn flush_pending_staged() {
    if !FLUSH_PENDING.load(Ordering::Acquire) || IN_FLUSH.load(Ordering::Acquire) {
        return;
    }
    // Relay 1069 item 1: not from a CPU in a terminal trap; the flag stays
    // set for a CPU that may.
    #[cfg(not(feature = "fatal-report-flushes"))]
    if terminal_cpu_never_flushes() {
        return;
    }
    let Some(guard) = SINK.try_lock() else {
        return;
    };
    if let Some(sink) = guard.as_ref() {
        // B-38 (CP-130): no flush while this thread holds a block gate; the
        // flag stays set for the next call.
        #[cfg(not(feature = "sink-gate-stage-off"))]
        if crate::drivers::block::virtio_blk::gate_state()
            != crate::drivers::block::virtio_blk::GateState::NotHeld
        {
            return;
        }
        // Try-lock too: a held `inner` leaves the flag set for the next call.
        let Some(mut inner) = sink.inner.try_lock() else {
            return;
        };
        FLUSH_PENDING.store(false, Ordering::Release);
        let degradation = sink.flush_locked(&mut inner);
        drop(inner);
        if let Some(marker) = degradation {
            let _ = sink.write_degradation_marker(marker);
        }
    }
}

/// Test-only: hold `SINK` as a preempted logger would (the OT-83 F1
/// discriminator).
#[cfg(feature = "neo-test-admission-park-kill-sink-held")]
pub fn hold_sink_for_test() -> crate::sync::spin::MutexGuard<'static, Option<BlockDeviceLogSink>> {
    SINK.lock()
}

pub fn flush() {
    if closed() {
        return;
    }
    // OT-134 F0: no wait for the sink's locks, and no write, once a fatal
    // report has begun (a test kernel's exit flushes; so may another CPU).
    #[cfg(not(feature = "fatal-report-flushes"))]
    if fatal_report_begun() {
        return;
    }
    // Relay 1069 item 1: nor from a CPU in a terminal trap (the NMI sets no
    // flag; its test tail and the test exit call this). Before the waiting
    // locks: the interrupted code may hold either.
    #[cfg(not(feature = "fatal-report-flushes"))]
    if terminal_cpu_never_flushes() {
        return;
    }
    if IN_FLUSH.load(Ordering::Acquire) {
        DROPPED_RECURSIVE_LOGS.fetch_add(1, Ordering::AcqRel);
        return;
    }

    let mut degradation = None;
    let guard = SINK.lock();
    if let Some(sink) = guard.as_ref() {
        let mut inner = sink.inner.lock();
        degradation = sink.flush_locked(&mut inner);
    }
    drop(guard);

    if let Some(marker) = degradation {
        let guard = SINK.lock();
        if let Some(sink) = guard.as_ref() {
            let _ = sink.write_degradation_marker(marker);
        }
    }
}

struct SinkWriter<'a> {
    sink: &'a BlockDeviceLogSink,
}

impl Write for SinkWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.sink.append(s.as_bytes());
        Ok(())
    }
}

fn build_id_bytes() -> [u8; BUILD_ID_LEN] {
    let mut out = [0u8; BUILD_ID_LEN];
    copy_ascii_prefix(&mut out, env!("NEO_BUILD_ID").as_bytes());
    out
}

#[cfg(feature = "neo-test")]
fn scenario_name_bytes() -> [u8; SCENARIO_NAME_LEN] {
    let mut out = [0u8; SCENARIO_NAME_LEN];
    copy_ascii_prefix(&mut out, crate::test_harness::scenario_name().as_bytes());
    out
}

#[cfg(not(feature = "neo-test"))]
fn scenario_name_bytes() -> [u8; SCENARIO_NAME_LEN] {
    let mut out = [0u8; SCENARIO_NAME_LEN];
    copy_ascii_prefix(&mut out, b"kernel");
    out
}

fn copy_ascii_prefix(out: &mut [u8], input: &[u8]) {
    for (dst, src) in out.iter_mut().zip(input.iter().copied()) {
        *dst = if src.is_ascii() && !src.is_ascii_control() {
            src
        } else {
            b'?'
        };
    }
}

impl DegradationMarker {
    const fn none(cursor: u64) -> Self {
        Self {
            reason: DegradationReason::None,
            op: DegradationOp::Idle,
            lba: 0,
            cursor,
        }
    }
}

fn degradation_reason(err: BlockError) -> DegradationReason {
    match err {
        BlockError::Io => DegradationReason::Io,
        BlockError::InvalidRequest => DegradationReason::InvalidRequest,
        BlockError::Unsupported => DegradationReason::Unsupported,
        BlockError::NoDevice | BlockError::WriteRefused => DegradationReason::Other,
    }
}
