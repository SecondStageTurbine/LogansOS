// SPDX-License-Identifier: MPL-2.0
//! Pure logic for the Intel HD Audio controller driver (OT-126, rung 1A).
//!
//! Kernel-free, so the host crate `tools/audio-hda-logic-tests` can test it
//! against hand-laid byte fixtures and a register model: the register map and
//! access widths, the verb packers, the CORB/RIRB ring arithmetic and response
//! matching, the buffer-descriptor layout and geometry checks, the stream
//! format word, and the bring-up sequences themselves (quiesce, controller
//! reset, ring start, one verb, codec discovery, stream reset), written
//! against the [`Hw`] trait. The kernel side (`hda.rs`) supplies MMIO, the
//! fenced DMA memory and the delay behind that trait.
//!
//! Every wait here is bounded by a count of [`Hw::delay_us`] steps, and every
//! failure returns a named [`Stage`].
//!
//! Sources, read for facts only (no code copied): the Intel High Definition
//! Audio specification rev. 1.0a as banked in
//! `docs/THINK-2026-12-04-audio-rung0-hda-design.md` (§1.2, §1.3), FreeBSD
//! `hdac_reg.h` / `hda_reg.h` / `hdac.c` (BSD-2-Clause, commit `de89d4ab`),
//! and QEMU `hw/audio/intel-hda.c` (behaviour of the emulated controller
//! only).

/// MMIO register offsets from BAR0, in bytes. The access width of each is in
/// its comment and is part of the contract: the three stream control bytes sit
/// next to a write-1-to-clear status byte, so a 32-bit store to the control
/// register would also clear status.
pub mod reg {
    /// Global capabilities (16-bit).
    pub const GCAP: usize = 0x00;
    /// Global control (32-bit).
    pub const GCTL: usize = 0x08;
    /// Wake enable (16-bit).
    pub const WAKEEN: usize = 0x0c;
    /// Codec presence, write-1-to-clear (16-bit).
    pub const STATESTS: usize = 0x0e;
    /// Interrupt control (32-bit).
    pub const INTCTL: usize = 0x20;
    /// Interrupt status (32-bit): a read-only summary of the leaf causes.
    pub const INTSTS: usize = 0x24;
    /// CORB base, low and high (32-bit each).
    pub const CORBLBASE: usize = 0x40;
    pub const CORBUBASE: usize = 0x44;
    /// CORB write pointer (16-bit).
    pub const CORBWP: usize = 0x48;
    /// CORB read pointer (16-bit); bit 15 is the reset handshake.
    pub const CORBRP: usize = 0x4a;
    /// CORB control, status and size (8-bit each).
    pub const CORBCTL: usize = 0x4c;
    pub const CORBSTS: usize = 0x4d;
    pub const CORBSIZE: usize = 0x4e;
    /// RIRB base, low and high (32-bit each).
    pub const RIRBLBASE: usize = 0x50;
    pub const RIRBUBASE: usize = 0x54;
    /// RIRB write pointer (16-bit); bit 15 written resets it.
    pub const RIRBWP: usize = 0x58;
    /// Response interrupt count (16-bit).
    pub const RINTCNT: usize = 0x5a;
    /// RIRB control, status and size (8-bit each).
    pub const RIRBCTL: usize = 0x5c;
    pub const RIRBSTS: usize = 0x5d;
    pub const RIRBSIZE: usize = 0x5e;
    /// DMA position buffer base, low and high (32-bit each). Bit 0 of the low
    /// word enables it; rung 1 leaves it zero.
    pub const DPLBASE: usize = 0x70;
    pub const DPUBASE: usize = 0x74;
    /// First stream descriptor, and the size of each.
    pub const SD_BASE: usize = 0x80;
    pub const SD_STRIDE: usize = 0x20;
    /// Within a stream descriptor: control byte 0 (SRST, RUN, enables).
    pub const SD_CTL0: usize = 0x00;
    /// Control byte 2 (stream tag in bits 7:4).
    pub const SD_CTL2: usize = 0x02;
    /// Status byte, write-1-to-clear.
    pub const SD_STS: usize = 0x03;
    /// Link position in buffer (32-bit, read-only).
    pub const SD_LPIB: usize = 0x04;
    /// Cyclic buffer length (32-bit).
    pub const SD_CBL: usize = 0x08;
    /// FIFO size in bytes (16-bit, read-only): how far the link position
    /// can run ahead of what has reached memory (rung 3 capture).
    pub const SD_FIFOS: usize = 0x10;
    /// Last valid index (16-bit).
    pub const SD_LVI: usize = 0x0c;
    /// Stream format (16-bit).
    pub const SD_FMT: usize = 0x12;
    /// Buffer descriptor list base, low and high (32-bit each).
    pub const SD_BDPL: usize = 0x18;
    pub const SD_BDPU: usize = 0x1c;
}

/// Register bits.
pub mod bit {
    pub const GCTL_CRST: u32 = 1 << 0;
    pub const INTCTL_GIE: u32 = 1 << 31;
    pub const INTCTL_CIE: u32 = 1 << 30;
    pub const INTSTS_CIS: u32 = 1 << 30;
    pub const STATESTS_MASK: u16 = 0x7fff;
    pub const CORBRP_RST: u16 = 1 << 15;
    pub const CORBCTL_RUN: u8 = 1 << 1;
    pub const CORBSTS_CMEI: u8 = 1 << 0;
    pub const RIRBWP_RST: u16 = 1 << 15;
    pub const RIRBCTL_RINTCTL: u8 = 1 << 0;
    pub const RIRBCTL_DMAEN: u8 = 1 << 1;
    /// A response was written (and the interrupt count was reached).
    pub const RIRBSTS_RINTFL: u8 = 1 << 0;
    /// The controller overwrote an unread response.
    pub const RIRBSTS_OIS: u8 = 1 << 2;
    pub const SD_CTL_SRST: u8 = 1 << 0;
    pub const SD_CTL_RUN: u8 = 1 << 1;
    pub const SD_CTL_IOCE: u8 = 1 << 2;
    pub const SD_CTL_FEIE: u8 = 1 << 3;
    pub const SD_CTL_DEIE: u8 = 1 << 4;
    /// Buffer completion, FIFO error, descriptor error: all write-1-to-clear.
    pub const SD_STS_BCIS: u8 = 1 << 2;
    pub const SD_STS_FIFOE: u8 = 1 << 3;
    pub const SD_STS_DESE: u8 = 1 << 4;
    pub const SD_STS_RW1C: u8 = SD_STS_BCIS | SD_STS_FIFOE | SD_STS_DESE;
}

// --- timing ------------------------------------------------------------------------------

/// The link must be held in reset at least 100 us (specification §4.2.2).
/// The kernel's delay unit is an I/O port write, about a microsecond but not
/// calibrated, so both minimum delays carry a 4x margin (CP-80: a minimum
/// time must not rest on an iteration count taken at face value).
pub const RESET_HOLD_US: u32 = 400;
/// Codecs announce themselves within 521 us of reset exit (specification
/// §4.3). FreeBSD waits 1 ms.
pub const CODEC_SETTLE_US: u32 = 2_100;
/// One poll step of a register wait.
pub const POLL_STEP_US: u32 = 100;
/// Software deadlines (ours, not the specification's): the controller
/// reset, a ring engine start or stop, a stream reset, one verb.
pub const RESET_DEADLINE_US: u32 = 100_000;
pub const ENGINE_DEADLINE_US: u32 = 10_000;
pub const STREAM_RESET_DEADLINE_US: u32 = 10_000;
pub const VERB_DEADLINE_US: u32 = 100_000;

const fn polls(deadline_us: u32) -> u32 {
    deadline_us / POLL_STEP_US
}

// --- the hardware seam ---------------------------------------------------------------------

/// What the sequences need from the machine. The kernel implements it over
/// volatile MMIO and the fenced CORB/RIRB memory; the host tests implement a
/// register model.
pub trait Hw {
    fn r8(&mut self, off: usize) -> u8;
    fn r16(&mut self, off: usize) -> u16;
    fn r32(&mut self, off: usize) -> u32;
    fn w8(&mut self, off: usize, v: u8);
    fn w16(&mut self, off: usize, v: u16);
    fn w32(&mut self, off: usize, v: u32);
    /// Wait about `us` microseconds. Bounds a wait; never times audio.
    fn delay_us(&mut self, us: u32);
    /// Store a command word in CORB slot `slot`, published to the device
    /// before this returns.
    fn corb_put(&mut self, slot: u16, word: u32);
    /// Load RIRB entry `slot` as the device last wrote it.
    fn rirb_get(&mut self, slot: u16) -> [u8; 8];
    /// RIRB status bits the interrupt handler saw and acknowledged since the
    /// last call (it clears them, so the caller would otherwise miss them).
    fn take_irq_rirbsts(&mut self) -> u8;
}

/// Where a sequence failed. Each has one label, printed in the stage snapshot.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Stage {
    /// GCAP describes more streams than the 30 interrupt slots, or none.
    BadCapabilities,
    /// BAR0 is shorter than the last stream descriptor GCAP names.
    BarTooShort,
    /// A stream or ring engine did not stop.
    QuiesceTimeout,
    /// GCTL.CRST did not read back 0.
    ResetEnterTimeout,
    /// GCTL.CRST did not read back 1.
    ResetExitTimeout,
    /// No codec set its presence bit after the settle delay.
    NoCodec,
    /// CORBSIZE or RIRBSIZE advertises no size we know.
    RingSizeUnsupported,
    /// A ring base is not 128-byte aligned, or lies above 4 GiB on a
    /// controller without 64-bit addressing.
    RingBaseInvalid,
    /// The CORB read-pointer reset did not complete.
    CorbResetTimeout,
    /// CORB or RIRB did not start.
    RingStartTimeout,
    /// A stream descriptor's reset bit did not read back as written.
    StreamResetTimeout,
    /// The stream is still running; its registers may not be changed.
    StreamBusy,
    /// A stream tag of 0, or a descriptor list base that is misaligned or
    /// out of the controller's address range.
    StreamSetupInvalid,
    /// A verb failed (see [`VerbError`]).
    Verb(VerbError),
    /// A codec reported a node range outside the legal addresses.
    MalformedCodec,
}

impl Stage {
    pub const fn label(self) -> &'static str {
        match self {
            Stage::BadCapabilities => "bad-capabilities",
            Stage::BarTooShort => "bar-too-short",
            Stage::QuiesceTimeout => "quiesce-timeout",
            Stage::ResetEnterTimeout => "reset-enter-timeout",
            Stage::ResetExitTimeout => "reset-exit-timeout",
            Stage::NoCodec => "no-codec",
            Stage::RingSizeUnsupported => "ring-size-unsupported",
            Stage::RingBaseInvalid => "ring-base-invalid",
            Stage::CorbResetTimeout => "corb-reset-timeout",
            Stage::RingStartTimeout => "ring-start-timeout",
            Stage::StreamResetTimeout => "stream-reset-timeout",
            Stage::StreamBusy => "stream-busy",
            Stage::StreamSetupInvalid => "stream-setup-invalid",
            Stage::Verb(VerbError::Timeout) => "verb-timeout",
            Stage::Verb(VerbError::Overrun) => "verb-rirb-overrun",
            Stage::Verb(VerbError::Unexpected) => "verb-unexpected-response",
            Stage::Verb(VerbError::Invalid) => "verb-transport-invalid",
            Stage::Verb(VerbError::BadField) => "verb-bad-field",
            Stage::Verb(VerbError::Unfenced) => "verb-recovery-unfenced",
            Stage::MalformedCodec => "malformed-codec",
        }
    }
}

// --- capabilities --------------------------------------------------------------------------

/// GCAP, decoded.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Gcap {
    /// The controller takes 64-bit DMA addresses.
    pub ok64: bool,
    /// Input, output and bidirectional stream descriptors, in register order.
    pub iss: u8,
    pub oss: u8,
    pub bss: u8,
}

/// INTCTL/INTSTS have 30 stream bits.
pub const MAX_STREAMS: u8 = 30;

impl Gcap {
    pub const fn decode(raw: u16) -> Self {
        Self {
            ok64: raw & 1 != 0,
            bss: ((raw >> 3) & 0x1f) as u8,
            iss: ((raw >> 8) & 0x0f) as u8,
            oss: ((raw >> 12) & 0x0f) as u8,
        }
    }

    pub const fn streams(self) -> u8 {
        self.iss + self.oss + self.bss
    }

    /// Stream counts that fit the interrupt slots.
    pub const fn valid(self) -> bool {
        self.streams() <= MAX_STREAMS
    }

    /// BAR0 must reach the end of the last stream descriptor.
    pub const fn min_bar_len(self) -> usize {
        reg::SD_BASE + reg::SD_STRIDE * self.streams() as usize
    }

    /// Offset of stream descriptor `index` (register order: inputs first).
    pub const fn stream_offset(self, index: u8) -> Option<usize> {
        if index < self.streams() {
            Some(reg::SD_BASE + reg::SD_STRIDE * index as usize)
        } else {
            None
        }
    }

    /// Descriptor index of input stream `n` (rung 3): input descriptors come
    /// first.
    pub const fn input_index(self, n: u8) -> Option<u8> {
        if n < self.iss { Some(n) } else { None }
    }

    /// Descriptor index of output stream `n`. The first output descriptor
    /// is index `iss`; it has nothing to do with the stream tag.
    pub const fn output_index(self, n: u8) -> Option<u8> {
        if n < self.oss {
            Some(self.iss + n)
        } else {
            None
        }
    }
}

// --- verbs -----------------------------------------------------------------------------------

/// 12-bit verb identifiers (8-bit payload).
pub const VERB_GET_PARAMETER: u16 = 0xf00;
pub const VERB_SET_CONVERTER_STREAM: u16 = 0x706;
/// 4-bit verb identifiers (16-bit payload).
pub const VERB4_SET_CONVERTER_FORMAT: u8 = 0x2;

/// GetParameter payloads used in rung 1A.
pub const PARAM_VENDOR_ID: u8 = 0x00;
pub const PARAM_REVISION_ID: u8 = 0x02;
pub const PARAM_SUB_NODE_COUNT: u8 = 0x04;
pub const PARAM_FUNCTION_GROUP_TYPE: u8 = 0x05;

/// Function group type: audio.
pub const FUNCTION_GROUP_AUDIO: u8 = 0x01;

/// Codec addresses are 4 bits; a controller has 15 SDI lines (STATESTS).
pub const MAX_CODECS: u8 = 15;
/// Directly addressed node ids are 7 bits (bit 7 selects indirect addressing).
pub const MAX_NID: u8 = 0x7f;

/// A command with a 12-bit verb and an 8-bit payload:
/// `cad<<28 | nid<<20 | verb<<8 | payload`.
pub const fn verb12(cad: u8, nid: u8, verb: u16, payload: u8) -> Option<u32> {
    if cad >= MAX_CODECS || nid > MAX_NID || verb > 0xfff {
        return None;
    }
    // The 12-bit verbs are the ones whose top nibble is 7 (set) or F (get).
    let top = (verb >> 8) as u8;
    if top != 0x7 && top != 0xf {
        return None;
    }
    Some(((cad as u32) << 28) | ((nid as u32) << 20) | ((verb as u32) << 8) | payload as u32)
}

/// A command with a 4-bit verb and a 16-bit payload:
/// `cad<<28 | nid<<20 | verb<<16 | payload`. Verbs 7 and F are the 12-bit
/// prefixes and are refused here.
pub const fn verb4(cad: u8, nid: u8, verb: u8, payload: u16) -> Option<u32> {
    if cad >= MAX_CODECS || nid > MAX_NID || verb > 0xf || verb == 0x7 || verb == 0xf {
        return None;
    }
    Some(((cad as u32) << 28) | ((nid as u32) << 20) | ((verb as u32) << 16) | payload as u32)
}

/// A CORB entry: the command word, little endian.
pub const fn corb_entry_bytes(word: u32) -> [u8; 4] {
    word.to_le_bytes()
}

/// A RIRB entry, decoded: the response, then the extension word (codec
/// address in bits 3:0, unsolicited flag in bit 4).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct RirbEntry {
    pub response: u32,
    pub cad: u8,
    pub unsolicited: bool,
}

impl RirbEntry {
    pub const fn decode(bytes: [u8; 8]) -> Self {
        let response = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let ex = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        Self {
            response,
            cad: (ex & 0x0f) as u8,
            unsolicited: ex & (1 << 4) != 0,
        }
    }
}

// --- rings -----------------------------------------------------------------------------------

/// The largest ring size a CORBSIZE/RIRBSIZE register advertises (capability
/// bits 7:4: 2, 16 and 256 entries), as `(entries, select)`. `None` when no
/// capability bit is set: a size is never invented.
pub const fn ring_size_choice(size_reg: u8) -> Option<(u16, u8)> {
    if size_reg & 0x40 != 0 {
        Some((256, 0x02))
    } else if size_reg & 0x20 != 0 {
        Some((16, 0x01))
    } else if size_reg & 0x10 != 0 {
        Some((2, 0x00))
    } else {
        None
    }
}

/// Ring bases must be 128-byte aligned, and below 4 GiB to the last byte on
/// a controller without 64-bit addressing.
pub const fn dma_base_ok(base: u64, len: u64, ok64: bool) -> bool {
    if !base.is_multiple_of(128) || len == 0 {
        return false;
    }
    let Some(end) = base.checked_add(len) else {
        return false;
    };
    ok64 || end <= (1 << 32)
}

/// Bytes a CORB of `entries` commands, and a RIRB of `entries` responses, take.
pub const fn corb_bytes(entries: u16) -> u64 {
    entries as u64 * 4
}
pub const fn rirb_bytes(entries: u16) -> u64 {
    entries as u64 * 8
}

/// Why a verb failed. Any of the first three invalidates the transport: no
/// later response may be taken for a later verb until the rings are
/// re-initialised.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum VerbError {
    /// No solicited response from the addressed codec within the deadline.
    Timeout,
    /// The controller reported a response overrun.
    Overrun,
    /// A solicited response arrived from a codec that was not asked.
    Unexpected,
    /// The transport was invalidated by an earlier failure.
    Invalid,
    /// The command's fields do not pack.
    BadField,
    /// A ring restart with nothing to re-synchronise against (no answer of
    /// this codec known yet): recovery is refused (Chad, relay 552).
    Unfenced,
}

/// Responses consumed per poll pass, at most.
pub const RESPONSES_PER_PASS: u32 = 32;

/// The command transport: one solicited verb outstanding, ever.
#[derive(Clone, Debug)]
pub struct Transport {
    corb_entries: u16,
    rirb_entries: u16,
    /// Last CORB slot written (the hardware write pointer).
    corb_wp: u16,
    /// Last RIRB slot consumed.
    rirb_rp: u16,
    invalid: bool,
    /// Unsolicited responses seen and dropped.
    pub unsolicited: u32,
    /// Solicited responses that arrived with no verb outstanding.
    pub stray: u32,
    /// Verbs answered.
    pub answered: u32,
}

impl Transport {
    /// A transport over freshly reset rings: both pointers at 0, so the
    /// first command goes in slot 1.
    pub const fn new(corb_entries: u16, rirb_entries: u16) -> Self {
        Self {
            corb_entries,
            rirb_entries,
            corb_wp: 0,
            rirb_rp: 0,
            invalid: false,
            unsolicited: 0,
            stray: 0,
            answered: 0,
        }
    }

    pub const fn corb_entries(&self) -> u16 {
        self.corb_entries
    }
    pub const fn rirb_entries(&self) -> u16 {
        self.rirb_entries
    }
    pub const fn corb_wp(&self) -> u16 {
        self.corb_wp
    }
    pub const fn rirb_rp(&self) -> u16 {
        self.rirb_rp
    }
    pub const fn invalid(&self) -> bool {
        self.invalid
    }

    const fn next_corb(&self) -> u16 {
        (self.corb_wp + 1) % self.corb_entries
    }
    const fn next_rirb(&self) -> u16 {
        (self.rirb_rp + 1) % self.rirb_entries
    }
}

/// Send one verb and wait for its solicited response.
///
/// The command is stored, then the write pointer is advanced. Responses are
/// consumed up to the controller's write pointer, at most
/// [`RESPONSES_PER_PASS`] a pass: an unsolicited one is counted and skipped
/// (it never completes the request), a solicited one from another codec
/// fails the verb. RINTFL is written back whenever it is seen, because a
/// controller that counts responses stops fetching commands until it is.
pub fn send_verb<H: Hw>(hw: &mut H, t: &mut Transport, word: u32) -> Result<u32, VerbError> {
    if t.invalid {
        return Err(VerbError::Invalid);
    }
    let cad = (word >> 28) as u8;
    // Anything already in the RIRB answers no one.
    drain_idle(hw, t);

    let slot = t.next_corb();
    hw.corb_put(slot, word);
    hw.w16(reg::CORBWP, slot);
    t.corb_wp = slot;
    await_response(hw, t, cad)
}

/// Wait for the next solicited response from `cad` (one verb outstanding).
/// Unsolicited entries are counted and skipped; a solicited one from
/// another codec, an overrun or the deadline invalidates the transport.
fn await_response<H: Hw>(hw: &mut H, t: &mut Transport, cad: u8) -> Result<u32, VerbError> {
    let mut left = polls(VERB_DEADLINE_US);
    loop {
        let status = hw.r8(reg::RIRBSTS) | hw.take_irq_rirbsts();
        if status & bit::RIRBSTS_OIS != 0 {
            hw.w8(reg::RIRBSTS, bit::RIRBSTS_OIS | bit::RIRBSTS_RINTFL);
            t.invalid = true;
            return Err(VerbError::Overrun);
        }
        let wp = hw.r16(reg::RIRBWP) % t.rirb_entries;
        let mut budget = RESPONSES_PER_PASS;
        while t.rirb_rp != wp && budget > 0 {
            budget -= 1;
            t.rirb_rp = t.next_rirb();
            let entry = RirbEntry::decode(hw.rirb_get(t.rirb_rp));
            if entry.unsolicited {
                t.unsolicited += 1;
                continue;
            }
            hw.w8(reg::RIRBSTS, bit::RIRBSTS_RINTFL);
            if entry.cad != cad {
                t.invalid = true;
                return Err(VerbError::Unexpected);
            }
            t.answered += 1;
            return Ok(entry.response);
        }
        if status & bit::RIRBSTS_RINTFL != 0 {
            hw.w8(reg::RIRBSTS, bit::RIRBSTS_RINTFL);
        }
        if left == 0 {
            t.invalid = true;
            return Err(VerbError::Timeout);
        }
        left -= 1;
        hw.delay_us(POLL_STEP_US);
    }
}

/// Late answers a fence discards before it gives up.
pub const FENCE_STALE_MAX: u32 = 4;

/// After a ring restart, re-synchronise with codec `cad` before any real
/// verb: HDA responses carry no tag, so a late answer to a verb abandoned
/// before the restart would otherwise complete the next verb. For each
/// `(parameter, answer)` in `known` (root-node GetParameter values already
/// read from this codec: its vendor id, then its revision id when known),
/// send that query and discard solicited answers until the known one
/// arrives, at most `FENCE_STALE_MAX` per step (counted in `t.stray`). A
/// codec answers in order, so everything before a known answer is stale.
/// The second step closes the case where a late answer happens to equal
/// the first known value (QEMU's codec answers its subsystem id with its
/// vendor id): the first step's own answer is then still in line, and the
/// second step discards it. Anything else invalidates the transport.
pub fn fence<H: Hw>(
    hw: &mut H,
    t: &mut Transport,
    cad: u8,
    known: &[(u8, u32)],
) -> Result<(), VerbError> {
    for &(param, value) in known {
        let Some(word) = verb12(cad, 0, VERB_GET_PARAMETER, param) else {
            return Err(VerbError::BadField);
        };
        let mut answer = send_verb(hw, t, word)?;
        let mut stale = 0;
        while answer != value {
            if stale == FENCE_STALE_MAX {
                t.invalid = true;
                return Err(VerbError::Unexpected);
            }
            stale += 1;
            t.stray += 1;
            answer = await_response(hw, t, cad)?;
        }
    }
    Ok(())
}

/// After a ring restart, before any verb is resent to codec `cad`: fence
/// with what is known of it (see [`fence`]), or, when nothing is known yet,
/// refuse. Before the first vendor answer there is no reply whose value
/// tells this codec's answers apart: a retried vendor query's own late
/// answer could complete the next, different verb (Chad, relay 552), so the
/// transport is invalidated and the codec's identification fails.
pub fn resync<H: Hw>(
    hw: &mut H,
    t: &mut Transport,
    cad: u8,
    known: &[(u8, u32)],
) -> Result<(), VerbError> {
    if known.is_empty() {
        t.invalid = true;
        return Err(VerbError::Unfenced);
    }
    fence(hw, t, cad, known)
}

/// What a fence can check for codec `cad`: its vendor id once read, and its
/// revision id too when read and different from the vendor id. Returns the
/// steps and how many are used (none when nothing is known yet).
pub fn fence_known(vendor: Option<u32>, revision: Option<u32>) -> ([(u8, u32); 2], usize) {
    let mut v = [(0, 0); 2];
    let Some(vendor) = vendor else {
        return (v, 0);
    };
    v[0] = (PARAM_VENDOR_ID, vendor);
    match revision.filter(|&r| r != vendor) {
        Some(revision) => {
            v[1] = (PARAM_REVISION_ID, revision);
            (v, 2)
        }
        None => (v, 1),
    }
}

/// With no verb outstanding, consume whatever the RIRB holds: unsolicited
/// responses are counted, solicited ones are strays. Bounded. Returns how
/// many entries were consumed.
pub fn drain_idle<H: Hw>(hw: &mut H, t: &mut Transport) -> u32 {
    let wp = hw.r16(reg::RIRBWP) % t.rirb_entries;
    let mut taken = 0;
    while t.rirb_rp != wp && taken < RESPONSES_PER_PASS {
        t.rirb_rp = t.next_rirb();
        let entry = RirbEntry::decode(hw.rirb_get(t.rirb_rp));
        if entry.unsolicited {
            t.unsolicited += 1;
        } else {
            t.stray += 1;
        }
        taken += 1;
    }
    let status = hw.r8(reg::RIRBSTS);
    if status & bit::RIRBSTS_RINTFL != 0 {
        hw.w8(reg::RIRBSTS, bit::RIRBSTS_RINTFL);
    }
    taken
}

// --- bring-up sequences ----------------------------------------------------------------------

fn wait8<H: Hw>(hw: &mut H, off: usize, mask: u8, want: u8, deadline_us: u32) -> bool {
    let mut left = polls(deadline_us);
    loop {
        if hw.r8(off) & mask == want {
            return true;
        }
        if left == 0 {
            return false;
        }
        left -= 1;
        hw.delay_us(POLL_STEP_US);
    }
}

fn wait16<H: Hw>(hw: &mut H, off: usize, mask: u16, want: u16, deadline_us: u32) -> bool {
    let mut left = polls(deadline_us);
    loop {
        if hw.r16(off) & mask == want {
            return true;
        }
        if left == 0 {
            return false;
        }
        left -= 1;
        hw.delay_us(POLL_STEP_US);
    }
}

fn wait32<H: Hw>(hw: &mut H, off: usize, mask: u32, want: u32, deadline_us: u32) -> bool {
    let mut left = polls(deadline_us);
    loop {
        if hw.r32(off) & mask == want {
            return true;
        }
        if left == 0 {
            return false;
        }
        left -= 1;
        hw.delay_us(POLL_STEP_US);
    }
}

/// Read and check GCAP against the mapped BAR length.
pub fn read_capabilities<H: Hw>(hw: &mut H, bar_len: usize) -> Result<Gcap, Stage> {
    let gcap = Gcap::decode(hw.r16(reg::GCAP));
    if !gcap.valid() || gcap.streams() == 0 {
        return Err(Stage::BadCapabilities);
    }
    if bar_len < gcap.min_bar_len() {
        return Err(Stage::BarTooShort);
    }
    Ok(gcap)
}

/// Stop everything that can interrupt or do DMA: mask the controller's
/// interrupts, clear RUN and the interrupt enables on every stream, stop both
/// ring engines, and turn the position buffer off. Waits for each engine to
/// read back stopped.
pub fn quiesce<H: Hw>(hw: &mut H, gcap: Gcap) -> Result<(), Stage> {
    hw.w32(reg::INTCTL, 0);
    let run_bits = bit::SD_CTL_RUN | bit::SD_CTL_IOCE | bit::SD_CTL_FEIE | bit::SD_CTL_DEIE;
    let mut index = 0;
    while index < gcap.streams() {
        if let Some(sd) = gcap.stream_offset(index) {
            let ctl = hw.r8(sd + reg::SD_CTL0);
            hw.w8(sd + reg::SD_CTL0, ctl & !run_bits);
        }
        index += 1;
    }
    hw.w8(reg::CORBCTL, 0);
    hw.w8(reg::RIRBCTL, 0);
    hw.w32(reg::DPLBASE, 0);
    hw.w32(reg::DPUBASE, 0);

    if !wait8(hw, reg::CORBCTL, bit::CORBCTL_RUN, 0, ENGINE_DEADLINE_US)
        || !wait8(hw, reg::RIRBCTL, bit::RIRBCTL_DMAEN, 0, ENGINE_DEADLINE_US)
    {
        return Err(Stage::QuiesceTimeout);
    }
    let mut index = 0;
    while index < gcap.streams() {
        if let Some(sd) = gcap.stream_offset(index)
            && !wait8(
                hw,
                sd + reg::SD_CTL0,
                bit::SD_CTL_RUN,
                0,
                ENGINE_DEADLINE_US,
            )
        {
            return Err(Stage::QuiesceTimeout);
        }
        index += 1;
    }
    Ok(())
}

/// Reset the controller and the link. Returns the codec presence bits
/// (STATESTS), which are acknowledged here: only the bits that were read.
pub fn controller_reset<H: Hw>(hw: &mut H) -> Result<u16, Stage> {
    let gctl = hw.r32(reg::GCTL);
    hw.w32(reg::GCTL, gctl & !bit::GCTL_CRST);
    if !wait32(hw, reg::GCTL, bit::GCTL_CRST, 0, RESET_DEADLINE_US) {
        return Err(Stage::ResetEnterTimeout);
    }
    hw.delay_us(RESET_HOLD_US);
    let gctl = hw.r32(reg::GCTL);
    hw.w32(reg::GCTL, gctl | bit::GCTL_CRST);
    if !wait32(
        hw,
        reg::GCTL,
        bit::GCTL_CRST,
        bit::GCTL_CRST,
        RESET_DEADLINE_US,
    ) {
        return Err(Stage::ResetExitTimeout);
    }
    hw.delay_us(CODEC_SETTLE_US);
    let present = hw.r16(reg::STATESTS) & bit::STATESTS_MASK;
    if present != 0 {
        hw.w16(reg::STATESTS, present);
    }
    if present == 0 {
        return Err(Stage::NoCodec);
    }
    Ok(present)
}

/// Where the two rings live. The kernel builds this only from fenced arena
/// addresses.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct RingBases {
    pub corb: u64,
    pub rirb: u64,
}

/// Ring sizes for this controller: `(corb entries, corb select, rirb
/// entries, rirb select)`.
pub fn ring_sizes<H: Hw>(hw: &mut H) -> Result<(u16, u8, u16, u8), Stage> {
    let Some((corb, corb_sel)) = ring_size_choice(hw.r8(reg::CORBSIZE)) else {
        return Err(Stage::RingSizeUnsupported);
    };
    let Some((rirb, rirb_sel)) = ring_size_choice(hw.r8(reg::RIRBSIZE)) else {
        return Err(Stage::RingSizeUnsupported);
    };
    Ok((corb, corb_sel, rirb, rirb_sel))
}

/// Program and start the command rings. Both engines must be stopped (they
/// are stopped again here first). The RIRB receiver is started before the
/// CORB sender. The response interrupt control is always on: it is what
/// makes RINTFL report at all, so it stays on in polled mode too (whether
/// the controller may interrupt is INTCTL's business).
pub fn rings_start<H: Hw>(hw: &mut H, bases: RingBases, ok64: bool) -> Result<Transport, Stage> {
    hw.w8(reg::CORBCTL, 0);
    hw.w8(reg::RIRBCTL, 0);
    if !wait8(hw, reg::CORBCTL, bit::CORBCTL_RUN, 0, ENGINE_DEADLINE_US)
        || !wait8(hw, reg::RIRBCTL, bit::RIRBCTL_DMAEN, 0, ENGINE_DEADLINE_US)
    {
        return Err(Stage::QuiesceTimeout);
    }
    let (corb, corb_sel, rirb, rirb_sel) = ring_sizes(hw)?;
    if !dma_base_ok(bases.corb, corb_bytes(corb), ok64)
        || !dma_base_ok(bases.rirb, rirb_bytes(rirb), ok64)
    {
        return Err(Stage::RingBaseInvalid);
    }

    // CORB: size, base, then the read-pointer reset handshake (write 1, read
    // 1, write 0, read 0), then write pointer 0.
    let size = hw.r8(reg::CORBSIZE);
    hw.w8(reg::CORBSIZE, (size & !0x03) | corb_sel);
    hw.w32(reg::CORBLBASE, bases.corb as u32);
    hw.w32(reg::CORBUBASE, (bases.corb >> 32) as u32);
    hw.w16(reg::CORBRP, bit::CORBRP_RST);
    if !wait16(
        hw,
        reg::CORBRP,
        bit::CORBRP_RST,
        bit::CORBRP_RST,
        ENGINE_DEADLINE_US,
    ) {
        return Err(Stage::CorbResetTimeout);
    }
    hw.w16(reg::CORBRP, 0);
    if !wait16(
        hw,
        reg::CORBRP,
        bit::CORBRP_RST | 0xff,
        0,
        ENGINE_DEADLINE_US,
    ) {
        return Err(Stage::CorbResetTimeout);
    }
    hw.w16(reg::CORBWP, 0);
    hw.w8(reg::CORBSTS, bit::CORBSTS_CMEI);

    // RIRB: size, base, write-pointer reset, one response per interrupt,
    // old status acknowledged.
    let size = hw.r8(reg::RIRBSIZE);
    hw.w8(reg::RIRBSIZE, (size & !0x03) | rirb_sel);
    hw.w32(reg::RIRBLBASE, bases.rirb as u32);
    hw.w32(reg::RIRBUBASE, (bases.rirb >> 32) as u32);
    hw.w16(reg::RIRBWP, bit::RIRBWP_RST);
    hw.w16(reg::RINTCNT, 1);
    hw.w8(reg::RIRBSTS, bit::RIRBSTS_RINTFL | bit::RIRBSTS_OIS);

    // Receiver first, then the sender.
    hw.w8(reg::RIRBCTL, bit::RIRBCTL_DMAEN | bit::RIRBCTL_RINTCTL);
    if !wait8(
        hw,
        reg::RIRBCTL,
        bit::RIRBCTL_DMAEN,
        bit::RIRBCTL_DMAEN,
        ENGINE_DEADLINE_US,
    ) {
        return Err(Stage::RingStartTimeout);
    }
    hw.w8(reg::CORBCTL, bit::CORBCTL_RUN);
    if !wait8(
        hw,
        reg::CORBCTL,
        bit::CORBCTL_RUN,
        bit::CORBCTL_RUN,
        ENGINE_DEADLINE_US,
    ) {
        return Err(Stage::RingStartTimeout);
    }
    Ok(Transport::new(corb, rirb))
}

/// Stop both ring engines and wait for them. `true` when both read back
/// stopped: only then may their memory be released.
pub fn rings_stop<H: Hw>(hw: &mut H) -> bool {
    hw.w8(reg::CORBCTL, 0);
    hw.w8(reg::RIRBCTL, 0);
    let corb = wait8(hw, reg::CORBCTL, bit::CORBCTL_RUN, 0, ENGINE_DEADLINE_US);
    let rirb = wait8(hw, reg::RIRBCTL, bit::RIRBCTL_DMAEN, 0, ENGINE_DEADLINE_US);
    corb && rirb
}

// --- codec discovery -------------------------------------------------------------------------

/// Function groups examined per codec, at most.
pub const MAX_FUNCTION_GROUPS: u8 = 8;

/// What rung 1A learns about one codec.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct CodecId {
    pub cad: u8,
    /// Vendor (bits 31:16) and device (15:0).
    pub vendor: u32,
    pub revision: u32,
    /// First function group node and how many.
    pub fg_start: u8,
    pub fg_count: u8,
    /// The first audio function group's node id, if any.
    pub audio_fg: Option<u8>,
}

/// GetParameter on one node.
pub fn get_parameter<H: Hw>(
    hw: &mut H,
    t: &mut Transport,
    cad: u8,
    nid: u8,
    param: u8,
) -> Result<u32, VerbError> {
    let Some(word) = verb12(cad, nid, VERB_GET_PARAMETER, param) else {
        return Err(VerbError::BadField);
    };
    send_verb(hw, t, word)
}

/// A subordinate-node-count response, decoded and checked: `(start, count)`
/// with every node id directly addressable. `None` is a malformed codec.
pub const fn sub_nodes(response: u32) -> Option<(u8, u8)> {
    let start = ((response >> 16) & 0xff) as u8;
    let count = (response & 0xff) as u8;
    if count == 0 {
        return Some((start, 0));
    }
    if start == 0 || start as u16 + count as u16 - 1 > MAX_NID as u16 {
        return None;
    }
    Some((start, count))
}

/// Identify the codec at `cad`: vendor and revision from the root node, the
/// function-group range, and the first audio function group. Bounded to
/// [`MAX_FUNCTION_GROUPS`] groups.
pub fn identify_codec<H: Hw>(hw: &mut H, t: &mut Transport, cad: u8) -> Result<CodecId, Stage> {
    let vendor = get_parameter(hw, t, cad, 0, PARAM_VENDOR_ID).map_err(Stage::Verb)?;
    let revision = get_parameter(hw, t, cad, 0, PARAM_REVISION_ID).map_err(Stage::Verb)?;
    let nodes = get_parameter(hw, t, cad, 0, PARAM_SUB_NODE_COUNT).map_err(Stage::Verb)?;
    let Some((fg_start, fg_count)) = sub_nodes(nodes) else {
        return Err(Stage::MalformedCodec);
    };
    let mut audio_fg = None;
    let mut i = 0;
    while i < fg_count && i < MAX_FUNCTION_GROUPS {
        let nid = fg_start + i;
        let kind =
            get_parameter(hw, t, cad, nid, PARAM_FUNCTION_GROUP_TYPE).map_err(Stage::Verb)?;
        if (kind & 0xff) as u8 == FUNCTION_GROUP_AUDIO {
            audio_fg = Some(nid);
            break;
        }
        i += 1;
    }
    Ok(CodecId {
        cad,
        vendor,
        revision,
        fg_start,
        fg_count,
        audio_fg,
    })
}

// --- buffer descriptor list and stream format ------------------------------------------------

/// One buffer descriptor: address (u64), length (u32), then a word whose
/// only allowed bit is 0 (interrupt on completion). Little endian.
pub const fn bdl_entry_bytes(addr: u64, len: u32, ioc: bool) -> [u8; 16] {
    let a = addr.to_le_bytes();
    let l = len.to_le_bytes();
    [
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], l[0], l[1], l[2], l[3], ioc as u8, 0, 0, 0,
    ]
}

pub const BDL_MIN_ENTRIES: usize = 2;
pub const BDL_MAX_ENTRIES: usize = 256;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum BdlError {
    /// Fewer than 2 or more than 256 entries.
    Count,
    /// A buffer does not start on a 128-byte boundary.
    Alignment,
    /// A zero or odd length, or one that is not whole frames.
    Length,
    /// A buffer's last byte overflows, or lies above 4 GiB on a controller
    /// without 64-bit addressing.
    Range,
    /// Two buffers overlap.
    Overlap,
    /// The total does not fit the 32-bit cyclic buffer length.
    Total,
}

/// What the stream descriptor is programmed with for a valid list.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct BdlGeometry {
    /// Cyclic buffer length in bytes.
    pub cbl: u32,
    /// Last valid index.
    pub lvi: u16,
}

/// Check a list of `(address, length)` buffers. `frame_bytes` is one PCM
/// frame (channels x bytes per sample).
pub fn bdl_geometry(
    buffers: &[(u64, u32)],
    frame_bytes: u32,
    ok64: bool,
) -> Result<BdlGeometry, BdlError> {
    if buffers.len() < BDL_MIN_ENTRIES || buffers.len() > BDL_MAX_ENTRIES {
        return Err(BdlError::Count);
    }
    if frame_bytes == 0 {
        return Err(BdlError::Length);
    }
    let mut total: u32 = 0;
    for (i, &(addr, len)) in buffers.iter().enumerate() {
        if !addr.is_multiple_of(128) {
            return Err(BdlError::Alignment);
        }
        if len == 0 || !len.is_multiple_of(2) || !len.is_multiple_of(frame_bytes) {
            return Err(BdlError::Length);
        }
        let Some(end) = addr.checked_add(len as u64) else {
            return Err(BdlError::Range);
        };
        if !ok64 && end > (1 << 32) {
            return Err(BdlError::Range);
        }
        for &(other, other_len) in &buffers[..i] {
            // `other + other_len` was checked on its own iteration.
            if addr < other + other_len as u64 && other < end {
                return Err(BdlError::Overlap);
            }
        }
        total = total.checked_add(len).ok_or(BdlError::Total)?;
    }
    Ok(BdlGeometry {
        cbl: total,
        lvi: (buffers.len() - 1) as u16,
    })
}

/// The 16-bit stream format word for PCM: bit 14 selects the 44.1 kHz base
/// (clear is 48 kHz), bits 6:4 the sample size code, bits 3:0 channels minus
/// one. Multiplier and divisor are 1. Only what rung 1 needs is accepted.
pub const fn stream_format(rate_hz: u32, bits: u8, channels: u8) -> Option<u16> {
    let base = match rate_hz {
        48_000 => 0u16,
        44_100 => 1 << 14,
        _ => return None,
    };
    let size = match bits {
        8 => 0u16,
        16 => 1,
        20 => 2,
        24 => 3,
        32 => 4,
        _ => return None,
    };
    if channels == 0 || channels > 16 {
        return None;
    }
    Some(base | (size << 4) | (channels as u16 - 1))
}

/// Control byte 2 for a stream tag (bits 7:4). Tag 0 means "no stream".
pub const fn stream_ctl2(tag: u8) -> Option<u8> {
    if tag == 0 || tag > 15 {
        None
    } else {
        Some(tag << 4)
    }
}

/// What a stopped stream descriptor is programmed with.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct StreamSetup {
    pub tag: u8,
    pub format: u16,
    pub geometry: BdlGeometry,
    /// The descriptor list's base. The kernel passes a fenced arena address.
    pub bdl_base: u64,
}

/// Stop, reset and program one stream descriptor at offset `sd`. It is left
/// stopped: this never sets RUN. Order: RUN clear and read back, SRST set
/// and read back, SRST clear and read back, then the registers, with the
/// three control bytes and the status byte written one byte at a time.
pub fn stream_program<H: Hw>(
    hw: &mut H,
    sd: usize,
    setup: StreamSetup,
    ok64: bool,
) -> Result<(), Stage> {
    let Some(ctl2) = stream_ctl2(setup.tag) else {
        return Err(Stage::StreamSetupInvalid);
    };
    let bdl_len = (setup.geometry.lvi as u64 + 1) * 16;
    if !dma_base_ok(setup.bdl_base, bdl_len, ok64) {
        return Err(Stage::StreamSetupInvalid);
    }
    let ctl = hw.r8(sd + reg::SD_CTL0);
    hw.w8(sd + reg::SD_CTL0, ctl & !bit::SD_CTL_RUN);
    if !wait8(
        hw,
        sd + reg::SD_CTL0,
        bit::SD_CTL_RUN,
        0,
        STREAM_RESET_DEADLINE_US,
    ) {
        return Err(Stage::StreamBusy);
    }
    hw.w8(sd + reg::SD_CTL0, bit::SD_CTL_SRST);
    if !wait8(
        hw,
        sd + reg::SD_CTL0,
        bit::SD_CTL_SRST,
        bit::SD_CTL_SRST,
        STREAM_RESET_DEADLINE_US,
    ) {
        return Err(Stage::StreamResetTimeout);
    }
    hw.w8(sd + reg::SD_CTL0, 0);
    if !wait8(
        hw,
        sd + reg::SD_CTL0,
        bit::SD_CTL_SRST,
        0,
        STREAM_RESET_DEADLINE_US,
    ) {
        return Err(Stage::StreamResetTimeout);
    }
    hw.w32(sd + reg::SD_CBL, setup.geometry.cbl);
    hw.w16(sd + reg::SD_LVI, setup.geometry.lvi);
    hw.w16(sd + reg::SD_FMT, setup.format);
    hw.w32(sd + reg::SD_BDPL, setup.bdl_base as u32);
    hw.w32(sd + reg::SD_BDPU, (setup.bdl_base >> 32) as u32);
    hw.w8(sd + reg::SD_CTL2, ctl2);
    hw.w8(sd + reg::SD_STS, bit::SD_STS_RW1C);
    Ok(())
}

/// Stop one stream and wait for RUN to read back clear.
pub fn stream_stop<H: Hw>(hw: &mut H, sd: usize) -> bool {
    let ctl = hw.r8(sd + reg::SD_CTL0);
    hw.w8(
        sd + reg::SD_CTL0,
        ctl & !(bit::SD_CTL_RUN | bit::SD_CTL_IOCE | bit::SD_CTL_FEIE | bit::SD_CTL_DEIE),
    );
    wait8(
        hw,
        sd + reg::SD_CTL0,
        bit::SD_CTL_RUN,
        0,
        STREAM_RESET_DEADLINE_US,
    )
}

// --- the interrupt pass and the storm gate (I-14(b)) -----------------------------------------

/// Events the interrupt handler may leave pending for the service, at most.
pub const PENDING_MAX: u32 = 32;
/// Service passes in a row with interrupts but no progress before the
/// controller is quarantined.
pub const FRUITLESS_LIMIT: u8 = 3;

/// OT-126 re-arm: whether a deferred INTCTL enable that waits for `want`
/// completed entries is due, `done` entries (masks plus early returns)
/// having completed. Both are free-running `u64` counters that wrap, so the
/// test is the wrapping distance: due once `done` has reached `want`,
/// counted forward. Correct while the two are less than 2^63 apart, an
/// assumption, not a derived bound (relay 1050): reaching it would take 2^63
/// handler entries between a Rearm decision and the check that serves it.
pub fn rearm_enable_due(want: u64, done: u64) -> bool {
    (done.wrapping_sub(want) as i64) >= 0
}

/// What one interrupt pass acknowledges: the streams whose summary bit is
/// set (only descriptors that exist, at most 30), and whether the controller
/// summary (the RIRB) is.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct IsrPlan {
    pub streams: u32,
    pub controller: bool,
}

pub const fn isr_plan(intsts: u32, stream_count: u8) -> IsrPlan {
    let count = if stream_count > MAX_STREAMS {
        MAX_STREAMS
    } else {
        stream_count
    };
    let mask = if count == 0 { 0 } else { (1u32 << count) - 1 };
    IsrPlan {
        streams: intsts & mask,
        controller: intsts & bit::INTSTS_CIS != 0,
    }
}

/// Add one pending event, saturating at [`PENDING_MAX`].
pub const fn pending_add(current: u32) -> u32 {
    if current >= PENDING_MAX {
        PENDING_MAX
    } else {
        current + 1
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ServiceVerdict {
    /// No interrupt since the last pass: nothing to re-enable.
    Idle,
    /// Interrupts were taken and masked: re-enable the local sources.
    Rearm,
    /// Interrupts keep arriving with no progress: stop the controller.
    Quarantine,
}

/// The service's view of the interrupt source. The handler masks the
/// controller's interrupt enables on its first entry in a service interval;
/// the service decides, once per interval, whether to turn them back on.
#[derive(Clone, Debug, Default)]
pub struct StormGate {
    fruitless: u8,
    quarantined: bool,
}

impl StormGate {
    pub const fn new() -> Self {
        Self {
            fruitless: 0,
            quarantined: false,
        }
    }

    pub const fn quarantined(&self) -> bool {
        self.quarantined
    }

    /// One service pass: how many interrupt entries happened since the last
    /// pass, and whether anything moved (a response arrived, a stream
    /// position advanced).
    pub fn observe(&mut self, irqs: u64, progress: bool) -> ServiceVerdict {
        if self.quarantined {
            return ServiceVerdict::Quarantine;
        }
        if irqs == 0 {
            self.fruitless = 0;
            return ServiceVerdict::Idle;
        }
        if progress {
            self.fruitless = 0;
            return ServiceVerdict::Rearm;
        }
        self.fruitless += 1;
        if self.fruitless >= FRUITLESS_LIMIT {
            self.quarantined = true;
            return ServiceVerdict::Quarantine;
        }
        ServiceVerdict::Rearm
    }
}

// --- PCI bind --------------------------------------------------------------------------------

/// PCI class, subclass and programming interface of an HD Audio controller.
pub const PCI_CLASS_MULTIMEDIA: u8 = 0x04;
pub const PCI_SUBCLASS_HDA: u8 = 0x03;
pub const PCI_PROGIF_HDA: u8 = 0x00;

pub const PCI_COMMAND_BUS_MASTER: u16 = 1 << 2;

/// The PCI COMMAND value written at bind: memory decode on, I/O decode off,
/// INTx disabled (the driver uses MSI or polls), and Bus Master Enable
/// cleared whatever firmware left. Bus mastering is granted separately,
/// after admission.
pub const fn bind_command(current: u16) -> u16 {
    const IO: u16 = 1 << 0;
    const MEMORY: u16 = 1 << 1;
    const INTX_DISABLE: u16 = 1 << 10;
    (current | MEMORY | INTX_DISABLE) & !(IO | PCI_COMMAND_BUS_MASTER)
}

// --- AMD/ATI snoop (rung 2A) -------------------------------------------------------------------

/// PCI vendors whose HD Audio controllers keep a snoop control in config
/// byte `0x42` (ATI SB450 onward and AMD "Hudson" FCH, `1022:780d`).
pub const SNOOP_VENDORS: [u16; 2] = [0x1002, 0x1022];
/// The config byte, the bits it owns (2:0) and the "snoop on" value.
/// Provenance: FreeBSD `sys/dev/sound/pci/hda/hdac.c` (`hdac_pcie_snoop`:
/// register 0x42, keep mask 0xf8, enable 0x02; BSD-2-Clause) at
/// `de89d4ab0773cc0b68ed191c2184621e2db060f6` (file SHA-256
/// `7f6069563b2c3bf21c45632f8700d285c4a80a65baebacfc8085c60fe7dc394a`,
/// fetched raw); Linux's HDA controller
/// driver agrees (read for behaviour only).
pub const SNOOP_REG: u8 = 0x42;
pub const SNOOP_KEEP: u8 = 0xf8;
pub const SNOOP_ON: u8 = 0x02;

/// The byte to write: bits 7:3 kept, bits 2:0 set to "snoop on".
pub const fn snoop_byte(current: u8) -> u8 {
    (current & SNOOP_KEEP) | SNOOP_ON
}

/// Whether a readback shows snoop on.
pub const fn snoop_is_on(readback: u8) -> bool {
    readback & !SNOOP_KEEP == SNOOP_ON
}

// --- capture positions (rung 3) --------------------------------------------------------------

/// How many capture periods are finished and safe to copy, counted from
/// period `next` (the first not yet taken) around a ring of `periods`
/// periods of `period_bytes`.
///
/// The device's link position `lpib` is measured forward from the start of
/// `next`; a period counts only once the position is past its end by the
/// FIFO size (`fifos`), so every byte of it has reached memory. Measuring
/// from `next` (not "lpib - fifos" around the ring) keeps a position just
/// past a period's start, held back by the FIFO, from reading as nearly a
/// whole lap done (QEMU, rung 3: at START, LPIB 0 counted three periods
/// the device had not written; the canary caught it). The device can't be
/// a lap ahead unseen: the service stops a stream whose pass came a lap
/// late.
pub const fn capture_done(
    lpib: u32,
    fifos: u32,
    period_bytes: u32,
    periods: u32,
    next: u32,
) -> u32 {
    if period_bytes == 0 || periods == 0 || next >= periods {
        return 0;
    }
    let Some(cbl) = period_bytes.checked_mul(periods) else {
        return 0;
    };
    let start = next * period_bytes;
    let ahead = (lpib % cbl + cbl - start) % cbl;
    if ahead < fifos {
        return 0;
    }
    (ahead - fifos) / period_bytes
}
