// SPDX-License-Identifier: MPL-2.0
//! The audio playback ABI (OT-126 rung 1B), pure: the `AudioConfigV1`
//! layout, the write arithmetic, the stream state machine and the playback
//! queue that sits between process writes and the DMA ring.
//!
//! The authority for every byte and number here is
//! `docs/THINK-2026-12-04-audio-rung0-hda-design.md` §3.2, as approved by the
//! PM on 2026-12-05 with four departures (no capture surface in rung 1B, no
//! scoped derive, the root only to the neo-test fixture, ENODEV/ENOTSUP added
//! at the Linux values). Host-tested in `tools/audio-hda-logic-tests`
//! against hand-laid bytes that do not come from this file.
//!
//! **Handle lifetime (Dexter, relay 551 item 8).** A stream's authority is
//! its table entries: `SYS_CLOSE` of the last one, a revoke of it or of any
//! ancestor (the cap it was opened under, or that cap's ancestors), or the
//! exit of every process holding it ends the stream. A stream granted to
//! another process outlives its opener's exit until an ancestor is revoked:
//! the opener's exit re-parents the grant, it doesn't revoke it. A cap or
//! stream closes like a file, from any slot.
//!
//! **Errors from `audio_open`.** EINVAL malformed, ENOTSUP unsupported,
//! EBUSY another stream open, ENODEV no running controller or route,
//! EPERM a cap without SUBMIT, EBADF not a playback cap, ENOMEM the
//! stream's charge would pass the caller's object budget (`obj-quota`).

/// Syscall numbers (collision-checked against `main` and the open PRs on
/// 2026-12-05). `0x1D4` is reserved for `audio_read` (rung 3) and is not
/// dispatched: it returns ENOSYS.
pub const SYS_AUDIO_OPEN: u64 = 0x1D0;
pub const SYS_AUDIO_WRITE: u64 = 0x1D1;
pub const SYS_AUDIO_CONTROL: u64 = 0x1D2;
pub const SYS_AUDIO_QUERY: u64 = 0x1D3;

/// Semantic rights of a playback cap and of the streams opened from it
/// (design §3.1). Meta rights are the cap graph's USE/DERIVE/GRANT/REVOKE.
pub mod rights {
    pub const SUBMIT: u8 = 0x01;
    pub const CONTROL: u8 = 0x02;
    pub const QUERY: u8 = 0x04;
    pub const ALL: u8 = SUBMIT | CONTROL | QUERY;
}

/// `AudioConfigV1` is exactly this many bytes.
pub const CONFIG_V1_SIZE: usize = 32;
pub const CONFIG_V1_VERSION: u16 = 1;
pub const DIRECTION_PLAYBACK: u8 = 0;
pub const DIRECTION_CAPTURE: u8 = 1;
pub const FORMAT_S16LE: u8 = 1;

/// What rung 1B supports: 48 kHz, stereo, S16LE, 480-frame periods, four
/// of them.
pub const SUPPORTED_RATE_HZ: u32 = 48_000;
pub const SUPPORTED_CHANNELS: u8 = 2;
pub const SUPPORTED_PERIOD_FRAMES: u32 = 480;
pub const SUPPORTED_PERIOD_COUNT: u32 = 4;
/// Bytes per sample for S16LE.
pub const SAMPLE_BYTES: u32 = 2;

/// Why a request was refused, before it becomes an errno.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum AbiError {
    /// A malformed field: EINVAL.
    Invalid,
    /// Valid, but not supported by this rung: ENOTSUP.
    NotSupported,
    /// Try again (a full queue, or START with too little queued): EAGAIN.
    Again,
    /// The wrong direction for this call: EPERM.
    WrongDirection,
}

/// A validated playback configuration.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Config {
    pub rate_hz: u32,
    pub channels: u8,
    pub period_frames: u32,
    pub period_count: u32,
}

impl Config {
    /// Bytes in one frame (one sample per channel).
    pub const fn frame_bytes(self) -> u32 {
        self.channels as u32 * SAMPLE_BYTES
    }

    /// Bytes in one period.
    pub const fn period_bytes(self) -> u32 {
        self.period_frames * self.frame_bytes()
    }
}

fn le16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn le64(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}

/// The geometry limits a well-formed request may name at all (anything
/// larger is malformed, whatever the rung supports).
pub const MAX_CHANNELS: u8 = 16;
pub const MAX_PERIOD_COUNT: u32 = 256;

/// Parse and validate `AudioConfigV1` (design §3.2). Malformed requests are
/// `Invalid`; well-formed ones this rung can't serve (another rate, channel
/// count or period geometry, or capture) are `NotSupported`. Every field is
/// checked before support is, so a request is never "not supported" and
/// malformed at once.
pub fn parse_config(bytes: &[u8]) -> Result<Config, AbiError> {
    parse_config_dir(bytes, false).map(|(_, cfg)| cfg)
}

/// [`parse_config`], with capture allowed when `capture` (rung 3, the
/// `audio-capture` build): returns the direction too. Capture supports the
/// same geometry as playback (48 kHz, stereo, S16LE, 480 x 4).
pub fn parse_config_dir(bytes: &[u8], capture: bool) -> Result<(u8, Config), AbiError> {
    if bytes.len() != CONFIG_V1_SIZE {
        return Err(AbiError::Invalid);
    }
    let version = le16(bytes, 0);
    let size = le16(bytes, 2);
    let direction = bytes[4];
    let format = bytes[5];
    let channels = bytes[6];
    let reserved8 = bytes[7];
    let rate_hz = le32(bytes, 8);
    let period_frames = le32(bytes, 12);
    let period_count = le32(bytes, 16);
    let flags = le32(bytes, 20);
    let reserved64 = le64(bytes, 24);

    if version != CONFIG_V1_VERSION || size as usize != CONFIG_V1_SIZE {
        return Err(AbiError::Invalid);
    }
    if reserved8 != 0 || flags != 0 || reserved64 != 0 {
        return Err(AbiError::Invalid);
    }
    if direction != DIRECTION_PLAYBACK && direction != DIRECTION_CAPTURE {
        return Err(AbiError::Invalid);
    }
    if format != FORMAT_S16LE {
        return Err(AbiError::Invalid);
    }
    if channels == 0 || channels > MAX_CHANNELS {
        return Err(AbiError::Invalid);
    }
    if rate_hz == 0 || period_frames == 0 || period_count == 0 {
        return Err(AbiError::Invalid);
    }
    if period_count > MAX_PERIOD_COUNT {
        return Err(AbiError::Invalid);
    }
    // The whole ring must fit a u32 cyclic buffer length.
    let frame_bytes = channels as u32 * SAMPLE_BYTES;
    let Some(period_bytes) = period_frames.checked_mul(frame_bytes) else {
        return Err(AbiError::Invalid);
    };
    if period_bytes.checked_mul(period_count).is_none() {
        return Err(AbiError::Invalid);
    }

    if direction == DIRECTION_CAPTURE && !capture {
        return Err(AbiError::NotSupported);
    }
    if rate_hz != SUPPORTED_RATE_HZ
        || channels != SUPPORTED_CHANNELS
        || period_frames != SUPPORTED_PERIOD_FRAMES
        || period_count != SUPPORTED_PERIOD_COUNT
    {
        return Err(AbiError::NotSupported);
    }
    Ok((
        direction,
        Config {
            rate_hz,
            channels,
            period_frames,
            period_count,
        },
    ))
}

/// Encode a config (for the fixture process and the tests' reverse check;
/// the byte oracle is hand-laid, not this).
pub fn encode_config(direction: u8, cfg: Config) -> [u8; CONFIG_V1_SIZE] {
    let mut b = [0u8; CONFIG_V1_SIZE];
    b[0..2].copy_from_slice(&CONFIG_V1_VERSION.to_le_bytes());
    b[2..4].copy_from_slice(&(CONFIG_V1_SIZE as u16).to_le_bytes());
    b[4] = direction;
    b[5] = FORMAT_S16LE;
    b[6] = cfg.channels;
    b[8..12].copy_from_slice(&cfg.rate_hz.to_le_bytes());
    b[12..16].copy_from_slice(&cfg.period_frames.to_le_bytes());
    b[16..20].copy_from_slice(&cfg.period_count.to_le_bytes());
    b
}

/// How many frames one `audio_write(frames)` may copy, and how many bytes
/// that is: at most one period per call, at most the queue's free space,
/// whole frames only. `Ok((0, 0))` for a zero request (no user memory is
/// touched); `Again` when the queue is full; `Invalid` when the request's
/// byte count overflows.
pub fn write_span(cfg: Config, frames: u64, free_frames: u32) -> Result<(u32, u64), AbiError> {
    let frame_bytes = cfg.frame_bytes() as u64;
    // The caller named this many bytes of memory; it must be expressible.
    if frames
        .checked_mul(frame_bytes)
        .is_none_or(|b| b > isize::MAX as u64)
    {
        return Err(AbiError::Invalid);
    }
    if frames == 0 {
        return Ok((0, 0));
    }
    if free_frames == 0 {
        return Err(AbiError::Again);
    }
    let n = frames.min(cfg.period_frames as u64).min(free_frames as u64) as u32;
    Ok((n, n as u64 * frame_bytes))
}

/// `audio_control` actions.
pub const ACTION_START: u64 = 1;
pub const ACTION_STOP: u64 = 2;

/// `audio_query` selectors.
pub const QUERY_STATE: u64 = 0;
pub const QUERY_COMPLETED_FRAMES: u64 = 1;
pub const QUERY_UNDERRUNS: u64 = 2;
pub const QUERY_OVERRUNS: u64 = 3;
pub const QUERY_DISCONTINUITY: u64 = 4;
/// STARTs accepted on this stream after its first.
pub const QUERY_RESTARTS: u64 = 5;
/// Laps this stream lost (progress the service could not account for).
pub const QUERY_LAPS_LOST: u64 = 6;
/// The controller, not the stream: [`controller_word`].
pub const QUERY_CONTROLLER: u64 = 7;
/// The driver's log lines dropped since boot (its queue was full).
pub const QUERY_LOG_DROPPED: u64 = 8;
/// Settings that did not read back as written, since boot (a nonfatal
/// warning: the route stays up, so a verdict can be ok with this set).
pub const QUERY_READBACK_MISMATCHES: u64 = 9;
/// The last of those, as [`readback_word`] (0 if none).
pub const QUERY_LAST_READBACK: u64 = 10;

/// The kinds of setting a route reads back, by code (index + 1).
pub const READBACK_KINDS: [&str; 8] = [
    "power",
    "select",
    "pin-control",
    "eapd",
    "format",
    "stream",
    "amp-left",
    "amp-right",
];

/// The code of a read-back kind (255 if unknown).
pub const fn readback_kind(what: &str) -> u8 {
    let mut i = 0;
    while i < READBACK_KINDS.len() {
        if eq_str(READBACK_KINDS[i], what) {
            return i as u8 + 1;
        }
        i += 1;
    }
    u8::MAX
}

/// `audio_query(LAST_READBACK)`: bits 0-15 the value wanted, bits 16-31 the
/// value read (both under the setting's mask, low 16 bits), bits 32-39 the
/// node, bits 40-47 the kind ([`READBACK_KINDS`]). Worked example: pin
/// control on node 0x17 wanted 0x40, read 0x00 is `0x0000_0317_0000_0040`.
pub const fn readback_word(kind: u8, nid: u8, got: u32, want: u32) -> u64 {
    ((kind as u64) << 40)
        | ((nid as u64) << 32)
        | (((got & 0xffff) as u64) << 16)
        | ((want & 0xffff) as u64)
}

/// `audio_query(CONTROLLER)`: bits 0-7 the controller state (0 absent,
/// 1 unsupported, 2 refused, 3 failed, 4 running, 5 quarantined,
/// 6 stopped), bits 8-15 the quarantine reason ([`quarantine_reason`];
/// 0 while not quarantined). Worked example: quarantined for
/// `stream-stop-timeout` is `0x0000_0000_0000_0705`.
pub const fn controller_word(state: u8, reason: u8) -> u64 {
    (state as u64) | ((reason as u64) << 8)
}

/// The quarantine reasons, by code: index + 1 (code 0 is "none", 255 a
/// reason this table doesn't know, which the driver can't produce: every
/// literal reason is checked at compile time by `hda::reason!`, and every
/// `Stage` label by a host test that walks every `Stage`). The first nine
/// are the driver's own; the rest are `hda_logic::Stage::label()`, the
/// transport and ring failures a runtime verb or recovery can quarantine
/// with (Chad, relay 911 item 6). Append only: a code, once given, keeps
/// its meaning.
pub const QUARANTINE_REASONS: [&str; 29] = [
    "irq-storm",
    "stop-incomplete",
    "stream-start-failed",
    "stream-descriptor-error",
    "route-switch-failed",
    "capture-start-failed",
    "stream-stop-timeout",
    "capture-stop-timeout",
    "capture-descriptor-error",
    "bad-capabilities",
    "bar-too-short",
    "quiesce-timeout",
    "reset-enter-timeout",
    "reset-exit-timeout",
    "no-codec",
    "ring-size-unsupported",
    "ring-base-invalid",
    "corb-reset-timeout",
    "ring-start-timeout",
    "stream-reset-timeout",
    "stream-busy",
    "stream-setup-invalid",
    "verb-timeout",
    "verb-rirb-overrun",
    "verb-unexpected-response",
    "verb-transport-invalid",
    "verb-bad-field",
    "verb-recovery-unfenced",
    "malformed-codec",
];

/// The code `audio_query(CONTROLLER)` reports for a quarantine reason
/// (255 if the table doesn't have it). `const`, so a literal can be
/// checked at compile time.
pub const fn quarantine_reason(why: &str) -> u8 {
    let mut i = 0;
    while i < QUARANTINE_REASONS.len() {
        if eq_str(QUARANTINE_REASONS[i], why) {
            return i as u8 + 1;
        }
        i += 1;
    }
    u8::MAX
}

/// The label for a code (`None` for 0, 255 or an unknown code).
pub fn quarantine_label(code: u8) -> Option<&'static str> {
    match code {
        0 => None,
        c => QUARANTINE_REASONS.get(usize::from(c) - 1).copied(),
    }
}

const fn eq_str(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Stream states as `audio_query(STATE)` reports them.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum State {
    Stopped = 0,
    Running = 1,
    Xrun = 2,
    Failed = 3,
}

/// Counters saturate here: below the signed-result limit, so a query never
/// returns a value that reads as an error.
pub const COUNTER_MAX: u64 = i64::MAX as u64;

fn sat_add(a: u64, b: u64) -> u64 {
    a.saturating_add(b).min(COUNTER_MAX)
}

/// The playback queue: the staged frames a process has written and the
/// frames each DMA period currently holds.
///
/// The DMA ring has `period_count` periods. While running, the controller
/// plays them in order and interrupts as each completes; the service then
/// refills that period with the next staged period (padded with silence)
/// and counts the real frames it held as completed. START needs two staged
/// periods and fills every period it can, padding the rest with silence.
///
/// Underrun (design §1.3): when a refill leaves the whole ring silent, the
/// hardware keeps running for one more period, a silent one, so the last
/// real period drains out of the controller's FIFO and the codec; when that
/// silent period completes, the hardware stops and the stream goes to XRUN
/// (the underrun is counted then). XRUN therefore always means "stopped by
/// an underrun", and only an explicit START (with two periods staged again)
/// restarts it. Lost progress (more than a lap could
/// have elapsed) stops at once instead, rather than guessing which period
/// is safe.
#[derive(Clone, Debug)]
pub struct Queue {
    cfg: Config,
    state: State,
    /// Frames staged by writes and not yet moved to the ring.
    staged: u32,
    /// Real (non-silence) frames in each ring period.
    in_ring: [u32; SUPPORTED_PERIOD_COUNT as usize],
    /// The ring period the controller completes next.
    next: usize,
    /// RUNNING with nothing real left in the ring: one silent period plays,
    /// then the hardware stops (XRUN).
    draining: bool,
    completed: u64,
    underruns: u64,
    overruns: u64,
    discontinuity: u64,
    /// STARTs that set this stream running.
    starts: u64,
    laps_lost: u64,
}

/// One ring period to fill: copy `frames` staged frames into it (from the
/// front of the staging queue) and fill the rest with silence.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Refill {
    pub period: usize,
    pub frames: u32,
}

/// What the service does after a period completes.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Step {
    /// Refill this period and keep running.
    Refill(Refill),
    /// Nothing real is left in the ring: stop the hardware now (XRUN).
    StopUnderrun,
}

impl Queue {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            state: State::Stopped,
            staged: 0,
            in_ring: [0; SUPPORTED_PERIOD_COUNT as usize],
            next: 0,
            draining: false,
            completed: 0,
            underruns: 0,
            overruns: 0,
            discontinuity: 0,
            starts: 0,
            laps_lost: 0,
        }
    }

    pub fn config(&self) -> Config {
        self.cfg
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Whether the hardware should be running (RUNNING, which includes the
    /// silent period that drains before an underrun stop).
    pub fn hardware_running(&self) -> bool {
        self.state == State::Running
    }

    /// The ring period the controller completes next.
    pub fn next_period(&self) -> usize {
        self.next
    }

    /// Staging holds at most this many frames (as many as the ring).
    pub fn capacity(&self) -> u32 {
        self.cfg.period_frames * self.cfg.period_count
    }

    pub fn free_frames(&self) -> u32 {
        if self.state == State::Failed {
            0
        } else {
            self.capacity() - self.staged
        }
    }

    pub fn staged(&self) -> u32 {
        self.staged
    }

    /// Record `frames` copied in by a write (already bounded by
    /// [`write_span`] against [`Queue::free_frames`]).
    pub fn commit_write(&mut self, frames: u32) {
        debug_assert!(frames <= self.free_frames());
        self.staged += frames.min(self.free_frames());
    }

    /// START, from STOPPED or XRUN: needs two staged periods. Returns the
    /// ring periods to fill, in order, from period 0; the controller is then
    /// started. `None` when already running (a no-op).
    #[allow(clippy::type_complexity)]
    pub fn start(&mut self) -> Result<Option<[Refill; SUPPORTED_PERIOD_COUNT as usize]>, AbiError> {
        match self.state {
            State::Failed => return Err(AbiError::Invalid),
            State::Running => return Ok(None),
            State::Stopped | State::Xrun => {}
        }
        if self.staged < 2 * self.cfg.period_frames {
            return Err(AbiError::Again);
        }
        let mut plan = [Refill {
            period: 0,
            frames: 0,
        }; SUPPORTED_PERIOD_COUNT as usize];
        for (p, slot) in plan.iter_mut().enumerate() {
            let take = self.staged.min(self.cfg.period_frames);
            self.staged -= take;
            self.in_ring[p] = take;
            *slot = Refill {
                period: p,
                frames: take,
            };
        }
        self.next = 0;
        self.state = State::Running;
        self.starts = sat_add(self.starts, 1);
        Ok(Some(plan))
    }

    /// The controller completed ring period `self.next`. Count its real
    /// frames and decide what follows. `None` when the hardware is stopped.
    pub fn period_done(&mut self) -> Option<Step> {
        if self.state != State::Running {
            return None;
        }
        if self.draining {
            // The silent period after the last real one has played: stop.
            self.draining = false;
            self.underrun();
            self.next = 0;
            return Some(Step::StopUnderrun);
        }
        let p = self.next;
        self.completed = sat_add(self.completed, self.in_ring[p] as u64);
        let take = self.staged.min(self.cfg.period_frames);
        self.staged -= take;
        self.in_ring[p] = take;
        self.next = (p + 1) % self.cfg.period_count as usize;
        if self.in_ring.iter().all(|&f| f == 0) {
            // Silence from here on: let one silent period play so the last
            // real one drains, then stop as an underrun.
            self.draining = true;
        }
        Some(Step::Refill(Refill {
            period: p,
            frames: take,
        }))
    }

    /// Progress was lost (more than a lap could have elapsed): stop as an
    /// underrun, dropping what the ring held, rather than guess.
    pub fn lap_lost(&mut self) {
        if self.state == State::Running {
            self.laps_lost = sat_add(self.laps_lost, 1);
            self.in_ring = [0; SUPPORTED_PERIOD_COUNT as usize];
            self.underrun();
        }
        self.draining = false;
        self.next = 0;
    }

    fn underrun(&mut self) {
        self.underruns = sat_add(self.underruns, 1);
        self.discontinuity = sat_add(self.discontinuity, 1);
        self.state = State::Xrun;
    }

    /// STOP: discard everything staged or in the ring. Authority is kept; a
    /// new START may follow once two periods are staged again.
    pub fn stop(&mut self) {
        if self.state == State::Failed {
            return;
        }
        self.draining = false;
        if self.staged != 0 || self.in_ring.iter().any(|&f| f != 0) {
            self.discontinuity = sat_add(self.discontinuity, 1);
        }
        self.staged = 0;
        self.in_ring = [0; SUPPORTED_PERIOD_COUNT as usize];
        self.next = 0;
        self.state = State::Stopped;
    }

    /// The device failed or was quarantined: nothing more plays or stages.
    pub fn fail(&mut self) {
        self.draining = false;
        self.staged = 0;
        self.in_ring = [0; SUPPORTED_PERIOD_COUNT as usize];
        self.state = State::Failed;
    }

    /// The controller reported a FIFO error on this stream.
    pub fn note_overrun(&mut self) {
        self.overruns = sat_add(self.overruns, 1);
    }

    /// `audio_query(selector)`.
    pub fn query(&self, selector: u64) -> Result<u64, AbiError> {
        Ok(match selector {
            QUERY_STATE => self.state as u64,
            QUERY_COMPLETED_FRAMES => self.completed,
            QUERY_UNDERRUNS => self.underruns,
            QUERY_OVERRUNS => self.overruns,
            QUERY_DISCONTINUITY => self.discontinuity,
            QUERY_RESTARTS => self.starts.saturating_sub(1),
            QUERY_LAPS_LOST => self.laps_lost,
            _ => return Err(AbiError::Invalid),
        })
    }
}

/// `audio_control(action)` on a queue: returns the refill plan for START.
pub fn control_action(action: u64) -> Result<u64, AbiError> {
    match action {
        ACTION_START | ACTION_STOP => Ok(action),
        _ => Err(AbiError::Invalid),
    }
}

/// The rights a stream opened from a cap with `cap_semantic` rights gets:
/// never more than the cap has.
pub const fn stream_rights(cap_semantic: u8) -> u8 {
    cap_semantic & rights::ALL
}

/// The staging queue's bytes: a fixed-capacity ring, written by publishes
/// and read by the service's refills.
#[derive(Clone, Debug)]
pub struct ByteRing<const N: usize> {
    buf: [u8; N],
    head: usize,
    len: usize,
}

impl<const N: usize> Default for ByteRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> ByteRing<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            head: 0,
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn free(&self) -> usize {
        N - self.len
    }

    /// Append what fits of `bytes`; returns how many were taken.
    pub fn push(&mut self, bytes: &[u8]) -> usize {
        let n = bytes.len().min(self.free());
        let tail = (self.head + self.len) % N.max(1);
        let first = n.min(N - tail);
        self.buf[tail..tail + first].copy_from_slice(&bytes[..first]);
        self.buf[..n - first].copy_from_slice(&bytes[first..n]);
        self.len += n;
        n
    }

    /// Move up to `out.len()` bytes from the front into `out`; returns how
    /// many were moved.
    pub fn pop_into(&mut self, out: &mut [u8]) -> usize {
        let n = out.len().min(self.len);
        let first = n.min(N - self.head);
        out[..first].copy_from_slice(&self.buf[self.head..self.head + first]);
        out[first..n].copy_from_slice(&self.buf[..n - first]);
        self.head = (self.head + n) % N.max(1);
        self.len -= n;
        if self.len == 0 {
            self.head = 0;
        }
        n
    }

    /// [`pop_into`](Self::pop_into), then erase the bytes taken from the
    /// ring (a fill kept by `black_box`, as [`scrub`](Self::scrub)), so a
    /// sample handed to its reader is no longer held here (Depak, check 4).
    pub fn pop_scrub_into(&mut self, out: &mut [u8]) -> usize {
        let start = self.head;
        let n = self.pop_into(out);
        let first = n.min(N - start.min(N));
        self.buf[start..start + first].fill(0);
        self.buf[..n - first].fill(0);
        // Keeps the stores: the ring is observed after them.
        core::hint::black_box(&self.buf);
        n
    }

    /// Discard everything and zero the storage (private PCM is cleared at
    /// STOP and teardown).
    pub fn clear(&mut self) {
        self.buf = [0; N];
        self.head = 0;
        self.len = 0;
    }

    /// [`clear`](Self::clear) with stores the optimiser can't remove, even
    /// when the ring is freed straight after (OT-126 R3, Janus F2: private
    /// microphone samples are erased before every staging ring is dropped).
    pub fn scrub(&mut self) {
        self.buf.fill(0);
        // `black_box` counts as a read of the zeroed storage, so the stores
        // stay even when the ring is freed straight after.
        core::hint::black_box(&self.buf);
        self.head = 0;
        self.len = 0;
    }

    /// Whether every stored byte is zero (read volatile: the gate's look at
    /// the backing storage itself, not the length).
    pub fn storage_is_zero(&self) -> bool {
        self.buf
            .iter()
            // SAFETY: an in-bounds read of a byte this ring owns.
            .all(|b| unsafe { core::ptr::read_volatile(b) } == 0)
    }
}

/// Bytes of staging for the supported configuration (four periods).
pub const STAGING_BYTES: usize =
    (SUPPORTED_PERIOD_FRAMES * SUPPORTED_PERIOD_COUNT * SUPPORTED_CHANNELS as u32 * SAMPLE_BYTES)
        as usize;

// --- capture (rung 3) ----------------------------------------------------------------------

/// The capture queue: which DMA periods the device has finished writing,
/// and how many frames wait in staging for `audio_read`.
///
/// While running, the controller writes the ring's periods in order. The
/// service moves each finished period into staging (a private kernel copy)
/// and counts it completed. A reader takes whole frames from staging only:
/// it never sees a period the device may still be writing.
///
/// **Overrun.** When staging can't take the next finished period (the
/// reader fell a whole ring behind), or progress was lost (more than a lap
/// could have elapsed, so a period may have been overwritten unread), the
/// stream stops as XRUN; only an explicit START restarts it. What staging
/// held stays readable; nothing is guessed.
#[derive(Clone, Debug)]
pub struct CaptureQueue {
    cfg: Config,
    state: State,
    /// Frames staged and not yet read.
    staged: u32,
    /// The ring period the controller finishes next.
    next: usize,
    completed: u64,
    overruns: u64,
    discontinuity: u64,
    /// Frames handed to the reader.
    read: u64,
    /// Frames discarded by STOP, a failure or the stream's end.
    discarded: u64,
    /// STARTs that set this stream running.
    starts: u64,
    laps_lost: u64,
}

/// What the service does after a capture period finishes.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum CaptureStep {
    /// Copy this ring period into staging and keep running.
    Stage(usize),
    /// Staging is full: stop the hardware now (XRUN, an overrun).
    StopOverrun,
}

impl CaptureQueue {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            state: State::Stopped,
            staged: 0,
            next: 0,
            completed: 0,
            overruns: 0,
            discontinuity: 0,
            read: 0,
            discarded: 0,
            starts: 0,
            laps_lost: 0,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// The frame ledger (PM ruling on the capture cell): every frame the
    /// device completed was read, discarded by an explicit STOP or failure,
    /// or is still staged; `(completed, read, discarded)`. A frame lost
    /// any other way breaks `completed == read + discarded + staged`.
    pub fn ledger(&self) -> (u64, u64, u64) {
        (self.completed, self.read, self.discarded)
    }

    /// Discard what's staged (the stream ends with it unread).
    pub fn discard_staged(&mut self) {
        self.discarded = sat_add(self.discarded, self.staged as u64);
        self.staged = 0;
    }

    /// Test-only fault (the ledger's control): lose `frames` staged frames
    /// without accounting for them.
    pub fn debug_lose(&mut self, frames: u32) {
        self.staged -= frames.min(self.staged);
    }

    /// Test-only fault (the counter control): count an overrun that never
    /// stopped the stream.
    pub fn debug_count_overrun(&mut self) {
        self.overruns = sat_add(self.overruns, 1);
    }

    pub fn hardware_running(&self) -> bool {
        self.state == State::Running
    }

    pub fn next_period(&self) -> usize {
        self.next
    }

    pub fn staged(&self) -> u32 {
        self.staged
    }

    /// Staging holds at most one ring's worth.
    pub fn capacity(&self) -> u32 {
        self.cfg.period_frames * self.cfg.period_count
    }

    /// START, from STOPPED or XRUN: the ring restarts at period 0.
    pub fn start(&mut self) -> Result<bool, AbiError> {
        match self.state {
            State::Failed => Err(AbiError::Invalid),
            State::Running => Ok(false),
            State::Stopped | State::Xrun => {
                self.next = 0;
                self.state = State::Running;
                self.starts = sat_add(self.starts, 1);
                Ok(true)
            }
        }
    }

    /// The controller finished ring period `self.next`.
    pub fn period_done(&mut self) -> Option<CaptureStep> {
        if self.state != State::Running {
            return None;
        }
        if self.staged + self.cfg.period_frames > self.capacity() {
            self.overrun();
            return Some(CaptureStep::StopOverrun);
        }
        let p = self.next;
        self.staged += self.cfg.period_frames;
        self.completed = sat_add(self.completed, self.cfg.period_frames as u64);
        self.next = (p + 1) % self.cfg.period_count as usize;
        Some(CaptureStep::Stage(p))
    }

    /// Progress was lost: a period may have been overwritten before it was
    /// staged. Stop as an overrun.
    pub fn lap_lost(&mut self) {
        if self.state == State::Running {
            self.laps_lost = sat_add(self.laps_lost, 1);
            self.overrun();
        }
    }

    fn overrun(&mut self) {
        self.overruns = sat_add(self.overruns, 1);
        self.discontinuity = sat_add(self.discontinuity, 1);
        self.next = 0;
        self.state = State::Xrun;
    }

    /// How many frames one `audio_read(frames)` copies: at most one period,
    /// at most what's staged. `Ok((0, 0))` for a zero request; `Again` with
    /// nothing staged; `Invalid` when the byte count overflows.
    pub fn read_span(&self, frames: u64) -> Result<(u32, u64), AbiError> {
        let frame_bytes = self.cfg.frame_bytes() as u64;
        if frames
            .checked_mul(frame_bytes)
            .is_none_or(|b| b > isize::MAX as u64)
        {
            return Err(AbiError::Invalid);
        }
        if frames == 0 {
            return Ok((0, 0));
        }
        if self.staged == 0 {
            return Err(AbiError::Again);
        }
        let n = frames
            .min(self.cfg.period_frames as u64)
            .min(self.staged as u64) as u32;
        Ok((n, n as u64 * frame_bytes))
    }

    pub fn commit_read(&mut self, frames: u32) {
        let n = frames.min(self.staged);
        self.staged -= n;
        self.read = sat_add(self.read, n as u64);
    }

    /// STOP: what's staged is discarded (the driver zeroes it).
    pub fn stop(&mut self) {
        if self.state == State::Failed {
            return;
        }
        if self.staged != 0 {
            self.discontinuity = sat_add(self.discontinuity, 1);
        }
        self.discard_staged();
        self.next = 0;
        self.state = State::Stopped;
    }

    pub fn fail(&mut self) {
        self.discard_staged();
        self.state = State::Failed;
    }

    /// `audio_query(selector)` (underruns are always 0 for capture).
    pub fn query(&self, selector: u64) -> Result<u64, AbiError> {
        match selector {
            QUERY_STATE => Ok(self.state as u64),
            QUERY_COMPLETED_FRAMES => Ok(self.completed),
            QUERY_UNDERRUNS => Ok(0),
            QUERY_OVERRUNS => Ok(self.overruns),
            QUERY_DISCONTINUITY => Ok(self.discontinuity),
            QUERY_RESTARTS => Ok(self.starts.saturating_sub(1)),
            QUERY_LAPS_LOST => Ok(self.laps_lost),
            _ => Err(AbiError::Invalid),
        }
    }
}

/// Capture rights (design §3.1): READ shares SUBMIT's bit; the direction is
/// the stream's, checked separately.
pub mod capture_rights {
    pub const READ: u8 = 0x01;
    pub const CONTROL: u8 = 0x02;
    pub const QUERY: u8 = 0x04;
}

/// `audio_read` (reserved in rung 1; dispatched with `audio-capture`).
pub const SYS_AUDIO_READ: u64 = 0x1D4;
