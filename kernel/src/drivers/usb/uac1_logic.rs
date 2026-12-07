// SPDX-License-Identifier: MPL-2.0
//! OT-126 rung 4, slice R4A: USB Audio Class 1.0 descriptors, pure and
//! host-tested (path-`mod`'d by `tools/uac1-logic-tests`). No transport:
//! isochronous transfers are their own slice (the xHCI ring has no Isoch TRB
//! yet). This file reads a configuration set, finds the audio function,
//! classifies its paths, picks a streaming alternate setting, and builds the
//! sample-rate requests.
//!
//! Layouts (`Plans/SURVEY-2026-12-07-ot126-uac1.md`, PM decision 2026-12-07,
//! option c): FreeBSD `sys/dev/sound/usb/uaudioreg.h` at `de89d4ab0773`
//! (BSD-2-Clause), cross-checked field by field against NetBSD's
//! `uaudioreg.h` at `3c2d7e390edc` and against the descriptor bytes QEMU's
//! `hw/usb/dev-audio.c` (`f210851c088e`) sends. Each offset below names the
//! FreeBSD line. **To be checked against the USB Audio 1.0 specification**
//! (`audio10.pdf`, sections 4.3 to 4.6) when it can be fetched here; until
//! then those three sources are the oracle. No code is copied from any of
//! them.
//!
//! Every walk is total: a descriptor whose bLength is under 2 or runs past
//! the buffer ends the walk (trap U10), and no index leaves its slice.

extern crate alloc;

use alloc::vec::Vec;

/// Standard descriptor types (USB 2.0 §9.4, table 9-5).
const DT_INTERFACE: u8 = 0x04;
const DT_ENDPOINT: u8 = 0x05;
/// Class-specific descriptor types (`uaudioreg.h:48-49`).
pub const CS_INTERFACE: u8 = 0x24;
pub const CS_ENDPOINT: u8 = 0x25;

/// Interface class and subclasses (audio class 1; AudioControl 1,
/// AudioStreaming 2). `bInterfaceProtocol` 0x20 is UAC2 (`uaudioreg.h:42`).
pub const CLASS_AUDIO: u8 = 0x01;
pub const SUBCLASS_CONTROL: u8 = 0x01;
pub const SUBCLASS_STREAMING: u8 = 0x02;
pub const PROTOCOL_UAC2: u8 = 0x20;

/// AudioControl subtypes (`uaudioreg.h:51-58`).
pub mod ac {
    pub const HEADER: u8 = 1;
    pub const INPUT_TERMINAL: u8 = 2;
    pub const OUTPUT_TERMINAL: u8 = 3;
    pub const MIXER: u8 = 4;
    pub const SELECTOR: u8 = 5;
    pub const FEATURE: u8 = 6;
    pub const PROCESSING: u8 = 7;
    pub const EXTENSION: u8 = 8;
}

/// AudioStreaming subtypes (`uaudioreg.h:389-390`) and the class endpoint's
/// one subtype, EP_GENERAL = 1.
pub mod asd {
    pub const GENERAL: u8 = 1;
    pub const FORMAT_TYPE: u8 = 2;
    pub const EP_GENERAL: u8 = 1;
    /// `wFormatTag` PCM (`uaudioreg.h:396`); Format Type I (`:408`).
    pub const FORMAT_PCM: u16 = 0x0001;
    pub const FORMAT_TYPE_I: u8 = 1;
}

/// Terminal types (`uaudioreg.h:291-305`).
pub mod terminal {
    pub const USB_STREAMING: u16 = 0x0101;
    pub const MICROPHONE: u16 = 0x0201;
    pub const MICROPHONE_ARRAY_PROCESSING: u16 = 0x0206;
    pub const SPEAKER: u16 = 0x0301;
    pub const HEADPHONES: u16 = 0x0302;

    /// Any input type in the 0x02xx block (a microphone of some kind).
    pub fn is_input_kind(t: u16) -> bool {
        t >> 8 == 0x02
    }
    /// Any output type in the 0x03xx block (a speaker of some kind).
    pub fn is_output_kind(t: u16) -> bool {
        t >> 8 == 0x03
    }
}

/// Class requests (`uaudioreg.h:354-361`), the sampling-frequency control
/// selector (`:404`), and the request-type bytes (FreeBSD `usb.h:157-180`:
/// class 0x20, endpoint 0x02, read 0x80).
pub mod req {
    pub const SET_CUR: u8 = 0x01;
    pub const GET_CUR: u8 = 0x81;
    pub const GET_MIN: u8 = 0x82;
    pub const GET_MAX: u8 = 0x83;
    pub const GET_RES: u8 = 0x84;
    pub const SAMPLING_FREQ_CONTROL: u8 = 0x01;
    pub const VOLUME_CONTROL: u8 = 0x02;
    pub const WRITE_CLASS_ENDPOINT: u8 = 0x22;
    pub const READ_CLASS_ENDPOINT: u8 = 0xA2;
    pub const WRITE_CLASS_INTERFACE: u8 = 0x21;
    pub const READ_CLASS_INTERFACE: u8 = 0xA1;
}

/// Isochronous synchronisation type, bmAttributes bits 3:2 (FreeBSD
/// `usb.h:586-590`).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Sync {
    None,
    Async,
    Adaptive,
    Synchronous,
}

impl Sync {
    pub fn from_attributes(a: u8) -> Self {
        match a & 0x0c {
            0x04 => Sync::Async,
            0x08 => Sync::Adaptive,
            0x0c => Sync::Synchronous,
            _ => Sync::None,
        }
    }
}

#[derive(Clone, Eq, PartialEq, Debug)]
pub enum UnitKind {
    InputTerminal {
        terminal_type: u16,
        channels: u8,
    },
    OutputTerminal {
        terminal_type: u16,
        source: u8,
    },
    Mixer {
        sources: Vec<u8>,
    },
    Selector {
        sources: Vec<u8>,
    },
    /// `control_size` bytes per channel bitmap (trap U9: 1 or 2 seen);
    /// `controls[0]` is the master channel.
    Feature {
        source: u8,
        control_size: u8,
        controls: Vec<u16>,
    },
    /// Processing and extension units: their sources only.
    Other {
        subtype: u8,
        sources: Vec<u8>,
    },
}

/// One terminal or unit of the AudioControl interface.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Unit {
    pub id: u8,
    pub kind: UnitKind,
}

impl Unit {
    /// The ids this entity takes input from.
    pub fn sources(&self) -> &[u8] {
        match &self.kind {
            UnitKind::InputTerminal { .. } => &[],
            UnitKind::OutputTerminal { source, .. } | UnitKind::Feature { source, .. } => {
                core::slice::from_ref(source)
            }
            UnitKind::Mixer { sources }
            | UnitKind::Selector { sources }
            | UnitKind::Other { sources, .. } => sources,
        }
    }
}

/// Sample rates of a Format Type I descriptor (trap U3).
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum Rates {
    Continuous { min: u32, max: u32 },
    Discrete(Vec<u32>),
}

impl Rates {
    pub fn supports(&self, hz: u32) -> bool {
        match self {
            Rates::Continuous { min, max } => *min <= hz && hz <= *max,
            Rates::Discrete(list) => list.contains(&hz),
        }
    }
}

#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Format {
    pub channels: u8,
    /// Bytes per sample in the stream (trap U4: may exceed the resolution).
    pub subframe_size: u8,
    pub bit_resolution: u8,
    pub rates: Rates,
}

/// The audio data endpoint: the standard fields, the audio-only 8th and 9th
/// bytes when present (trap U2), and the class endpoint that follows it.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct AudioEndpoint {
    pub address: u8,
    pub attributes: u8,
    pub max_packet: u16,
    pub interval: u8,
    pub refresh: Option<u8>,
    pub synch_address: Option<u8>,
    /// Class endpoint bmAttributes bit 0 (`uaudioreg.h:116`): the endpoint
    /// takes SET_CUR(SAMPLING_FREQ).
    pub freq_control: bool,
    pub max_packets_only: bool,
}

impl AudioEndpoint {
    pub fn is_in(&self) -> bool {
        self.address & 0x80 != 0
    }
    pub fn is_isochronous(&self) -> bool {
        self.attributes & 0x03 == 1
    }
    pub fn sync(&self) -> Sync {
        Sync::from_attributes(self.attributes)
    }
}

/// One AudioStreaming alternate setting.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct StreamAlt {
    pub interface: u8,
    pub alt: u8,
    pub terminal_link: u8,
    pub format_tag: u16,
    pub format: Option<Format>,
    /// The data endpoint: the first endpoint of the setting.
    pub endpoint: Option<AudioEndpoint>,
    /// A second endpoint is the explicit feedback endpoint of an
    /// asynchronous OUT stream (trap U6); its address.
    pub feedback: Option<u8>,
}

/// A non-audio interface of the same configuration (trap U12: listed,
/// never bound here).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct OtherInterface {
    pub number: u8,
    pub class: u8,
}

/// The audio function of one configuration.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct AudioFunction {
    pub control_interface: u8,
    pub bcd_adc: u16,
    pub collection: Vec<u8>,
    pub units: Vec<Unit>,
    /// Every streaming alternate setting, alt 0 included (it has no
    /// endpoint: trap U1).
    pub streams: Vec<StreamAlt>,
    pub others: Vec<OtherInterface>,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum UacError {
    /// No AudioControl interface in the set.
    NoAudio,
    /// A UAC2 function (protocol 0x20): declined by name, never parsed as
    /// UAC1 (trap U11).
    Uac2,
    /// An AudioControl interface without a class header.
    NoHeader,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Where {
    Nowhere,
    Control,
    Streaming,
    Other,
}

/// Read the audio function from one configuration set (the
/// GET_DESCRIPTOR(CONFIGURATION) blob).
pub fn parse(bytes: &[u8]) -> Result<AudioFunction, UacError> {
    let mut f = AudioFunction {
        control_interface: 0,
        bcd_adc: 0,
        collection: Vec::new(),
        units: Vec::new(),
        streams: Vec::new(),
        others: Vec::new(),
    };
    let mut seen_control = false;
    let mut seen_header = false;
    let mut place = Where::Nowhere;
    let mut off = 0usize;
    while off + 2 <= bytes.len() {
        let len = bytes[off] as usize;
        if len < 2 || off + len > bytes.len() {
            break;
        }
        let d = &bytes[off..off + len];
        match d[1] {
            DT_INTERFACE if len >= 9 => {
                let (number, alt, class, sub, proto) = (d[2], d[3], d[5], d[6], d[7]);
                place = if class != CLASS_AUDIO {
                    if !f.others.iter().any(|o| o.number == number) {
                        f.others.push(OtherInterface { number, class });
                    }
                    Where::Other
                } else if proto == PROTOCOL_UAC2 {
                    return Err(UacError::Uac2);
                } else if sub == SUBCLASS_CONTROL {
                    seen_control = true;
                    f.control_interface = number;
                    Where::Control
                } else if sub == SUBCLASS_STREAMING {
                    f.streams.push(StreamAlt {
                        interface: number,
                        alt,
                        terminal_link: 0,
                        format_tag: 0,
                        format: None,
                        endpoint: None,
                        feedback: None,
                    });
                    Where::Streaming
                } else {
                    Where::Other
                };
            }
            CS_INTERFACE if place == Where::Control && len >= 3 => {
                if let Some(u) = control_entity(d, &mut f, &mut seen_header) {
                    f.units.push(u);
                }
            }
            CS_INTERFACE if place == Where::Streaming && len >= 3 => {
                if let Some(s) = f.streams.last_mut() {
                    streaming_entity(d, s);
                }
            }
            DT_ENDPOINT if place == Where::Streaming && len >= 7 => {
                if let Some(s) = f.streams.last_mut() {
                    if s.endpoint.is_some() {
                        // Not a second data endpoint: the feedback one.
                        s.feedback.get_or_insert(d[2]);
                        off += len;
                        continue;
                    }
                    // `usb_endpoint_descriptor_audio_t` (`uaudioreg.h:74-90`):
                    // the standard 7, then bRefresh (8th) and bSynchAddress
                    // (9th) when bLength says so (`UEP_HAS_*`, `:69-71`).
                    s.endpoint = Some(AudioEndpoint {
                        address: d[2],
                        attributes: d[3],
                        max_packet: u16::from_le_bytes([d[4], d[5]]),
                        interval: d[6],
                        refresh: (len >= 8).then(|| d[7]),
                        synch_address: (len >= 9).then(|| d[8]),
                        freq_control: false,
                        max_packets_only: false,
                    });
                }
            }
            // The class endpoint (`uaudioreg.h:111-121`): bmAttributes at 3.
            // It follows the data endpoint, before any feedback endpoint.
            CS_ENDPOINT if place == Where::Streaming && len >= 7 && d[2] == asd::EP_GENERAL => {
                if let Some(ep) = f
                    .streams
                    .last_mut()
                    .filter(|s| s.feedback.is_none())
                    .and_then(|s| s.endpoint.as_mut())
                {
                    ep.freq_control = d[3] & 0x01 != 0;
                    ep.max_packets_only = d[3] & 0x80 != 0;
                }
            }
            _ => {}
        }
        off += len;
    }
    if !seen_control {
        return Err(UacError::NoAudio);
    }
    if !seen_header {
        return Err(UacError::NoHeader);
    }
    Ok(f)
}

/// One AudioControl class descriptor. The header fills `f`; every other
/// known subtype becomes a [`Unit`]. Short descriptors are skipped.
fn control_entity(d: &[u8], f: &mut AudioFunction, seen_header: &mut bool) -> Option<Unit> {
    let len = d.len();
    match d[2] {
        // `usb_audio_control_descriptor` (`uaudioreg.h:92-100`): bcdADC 3-4,
        // wTotalLength 5-6, bInCollection 7, baInterfaceNr 8..
        ac::HEADER if len >= 8 => {
            *seen_header = true;
            f.bcd_adc = u16::from_le_bytes([d[3], d[4]]);
            let n = d[7] as usize;
            f.collection = d[8..len.min(8 + n)].to_vec();
            None
        }
        // `usb_audio_input_terminal` (`uaudioreg.h:175-186`): id 3, type 4-5,
        // assoc 6, channels 7, config 8-9, names 10; iTerminal 11 (left out
        // of FreeBSD's struct, `:185`; NetBSD `:239` and QEMU's 12-byte
        // descriptor carry it).
        ac::INPUT_TERMINAL if len >= 11 => Some(Unit {
            id: d[3],
            kind: UnitKind::InputTerminal {
                terminal_type: u16::from_le_bytes([d[4], d[5]]),
                channels: d[7],
            },
        }),
        // `usb_audio_output_terminal` (`uaudioreg.h:189-198`): id 3, type
        // 4-5, assoc 6, source 7, iTerminal 8.
        ac::OUTPUT_TERMINAL if len >= 9 => Some(Unit {
            id: d[3],
            kind: UnitKind::OutputTerminal {
                terminal_type: u16::from_le_bytes([d[4], d[5]]),
                source: d[7],
            },
        }),
        // Mixer (`uaudioreg.h:201-216`) and selector (`:219-227`): id 3,
        // bNrInPins 4, baSourceId 5.. Processing (`:242-251`) has its
        // process type at 4-5 and pins at 6; extension (`:268-277`) its
        // code at 4-5 and pins at 6.
        ac::MIXER | ac::SELECTOR if len >= 5 => {
            let sources = pins(d, 4)?;
            Some(Unit {
                id: d[3],
                kind: if d[2] == ac::MIXER {
                    UnitKind::Mixer { sources }
                } else {
                    UnitKind::Selector { sources }
                },
            })
        }
        ac::PROCESSING | ac::EXTENSION if len >= 7 => Some(Unit {
            id: d[3],
            kind: UnitKind::Other {
                subtype: d[2],
                sources: pins(d, 6)?,
            },
        }),
        // `usb_audio_feature_unit` (`uaudioreg.h:230-239`): id 3, source 4,
        // bControlSize 5, bmaControls 6.. (one bitmap per channel, master
        // first), iFeature last. bLength = 7 + (channels + 1) * size.
        ac::FEATURE if len >= 7 => {
            let size = d[5] as usize;
            if size == 0 || size > 2 {
                return None;
            }
            let controls = d[6..len - 1]
                .chunks_exact(size)
                .map(|c| {
                    if size == 1 {
                        c[0] as u16
                    } else {
                        u16::from_le_bytes([c[0], c[1]])
                    }
                })
                .collect();
            Some(Unit {
                id: d[3],
                kind: UnitKind::Feature {
                    source: d[4],
                    control_size: d[5],
                    controls,
                },
            })
        }
        _ => None,
    }
}

/// `bNrInPins` at `at`, then that many source ids (None if they run past
/// the descriptor).
fn pins(d: &[u8], at: usize) -> Option<Vec<u8>> {
    let n = *d.get(at)? as usize;
    d.get(at + 1..at + 1 + n).map(|s| s.to_vec())
}

/// One AudioStreaming class descriptor into the alternate setting it
/// follows.
fn streaming_entity(d: &[u8], s: &mut StreamAlt) {
    let len = d.len();
    match d[2] {
        // `usb_audio_streaming_interface_descriptor` (`uaudioreg.h:102-109`):
        // bTerminalLink 3, bDelay 4, wFormatTag 5-6.
        asd::GENERAL if len >= 7 => {
            s.terminal_link = d[3];
            s.format_tag = u16::from_le_bytes([d[5], d[6]]);
        }
        // `usb_audio_streaming_type1_descriptor` (`uaudioreg.h:130-146`):
        // bFormatType 3, bNrChannels 4, bSubFrameSize 5, bBitResolution 6,
        // bSamFreqType 7, tSamFreq 8.. in 3-byte little-endian triplets
        // (`UA_GETSAMP`, `:140`); type 0 is a (min, max) range (`:139`).
        asd::FORMAT_TYPE if len >= 8 && d[3] == asd::FORMAT_TYPE_I => {
            let kind = d[7] as usize;
            let triplets: Vec<u32> = d[8..]
                .chunks_exact(3)
                .map(|t| t[0] as u32 | (t[1] as u32) << 8 | (t[2] as u32) << 16)
                .collect();
            let rates = if kind == 0 {
                match triplets.as_slice() {
                    [min, max, ..] => Rates::Continuous {
                        min: *min,
                        max: *max,
                    },
                    _ => return,
                }
            } else {
                if triplets.len() < kind {
                    return;
                }
                Rates::Discrete(triplets[..kind].to_vec())
            };
            s.format = Some(Format {
                channels: d[4],
                subframe_size: d[5],
                bit_resolution: d[6],
                rates,
            });
        }
        _ => {}
    }
}

// --- paths ---------------------------------------------------------------------------------------

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum PathKind {
    /// USB streaming in → a speaker-kind output.
    Playback,
    /// A microphone-kind input → USB streaming out.
    Capture,
    /// A microphone-kind input → a speaker-kind output without the host:
    /// hardware sidetone (trap U8). Never a playback path.
    Monitor,
    Other,
}

/// One input terminal reaching one output terminal through the unit graph.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Path {
    pub input: u8,
    pub output: u8,
    pub kind: PathKind,
}

/// Every input terminal → output terminal path, by walking each output's
/// sources back. A cycle or a missing id ends that branch (the walk visits
/// at most `units.len()` entities per branch).
pub fn paths(f: &AudioFunction) -> Vec<Path> {
    let mut out = Vec::new();
    for u in &f.units {
        let UnitKind::OutputTerminal {
            terminal_type: ot, ..
        } = u.kind
        else {
            continue;
        };
        let mut inputs = Vec::new();
        walk_back(f, u.id, 0, &mut inputs);
        for i in inputs {
            let Some(UnitKind::InputTerminal {
                terminal_type: it, ..
            }) = f.units.iter().find(|x| x.id == i).map(|x| &x.kind)
            else {
                continue;
            };
            let kind = if *it == terminal::USB_STREAMING && terminal::is_output_kind(ot) {
                PathKind::Playback
            } else if terminal::is_input_kind(*it) && ot == terminal::USB_STREAMING {
                PathKind::Capture
            } else if terminal::is_input_kind(*it) && terminal::is_output_kind(ot) {
                PathKind::Monitor
            } else {
                PathKind::Other
            };
            if !out.iter().any(|p: &Path| p.input == i && p.output == u.id) {
                out.push(Path {
                    input: i,
                    output: u.id,
                    kind,
                });
            }
        }
    }
    out
}

fn walk_back(f: &AudioFunction, id: u8, depth: usize, inputs: &mut Vec<u8>) {
    if depth > f.units.len() {
        return;
    }
    let Some(u) = f.units.iter().find(|x| x.id == id) else {
        return;
    };
    if let UnitKind::InputTerminal { .. } = u.kind {
        if !inputs.contains(&id) {
            inputs.push(id);
        }
        return;
    }
    for &s in u.sources() {
        walk_back(f, s, depth + 1, inputs);
    }
}

// --- choosing a streaming alternate setting ------------------------------------------------------

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Direction {
    /// Host → device (a speaker).
    Out,
    /// Device → host (a microphone).
    In,
}

/// What the stream wants: PCM at this rate, channel count and sample width
/// (the subframe size and the resolution both: trap U4).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Want {
    pub direction: Direction,
    pub rate_hz: u32,
    pub channels: u8,
    pub subframe_size: u8,
    pub bit_resolution: u8,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Choice {
    pub interface: u8,
    pub alt: u8,
    pub endpoint: u8,
    pub sync: Sync,
    /// Bytes one 1 ms full-speed packet must hold at this rate (trap U5).
    pub packet_bytes_needed: u16,
    /// The endpoint declares less than that: flagged, never trusted.
    pub packet_too_small: bool,
    /// Asynchronous OUT needs a feedback endpoint (trap U6).
    pub needs_feedback: bool,
    /// The feedback endpoint the setting names: its bSynchAddress, or the
    /// setting's second endpoint.
    pub feedback: Option<u8>,
    /// SET_CUR(SAMPLING_FREQ) goes to the endpoint (trap U7).
    pub set_rate: bool,
}

/// Bytes in one 1 ms packet at `rate_hz`: the frames per millisecond,
/// rounded up (a 44,100 Hz stream sends 45 frames in some packets), times
/// the frame size. Full speed only; high-speed microframes are R4B.
pub fn packet_bytes(rate_hz: u32, channels: u8, subframe_size: u8) -> u32 {
    rate_hz.div_ceil(1000) * channels as u32 * subframe_size as u32
}

/// Pick the alternate setting for `want`. Alt 0 never qualifies (it has no
/// endpoint, trap U1); only PCM Format Type I with an isochronous endpoint
/// of the right direction does. For playback an adaptive or synchronous
/// endpoint is preferred over an asynchronous one (which needs feedback).
pub fn choose(f: &AudioFunction, want: Want) -> Option<Choice> {
    let mut best: Option<(u8, Choice)> = None;
    for s in &f.streams {
        if s.alt == 0 || s.format_tag != asd::FORMAT_PCM {
            continue;
        }
        let (Some(fmt), Some(ep)) = (&s.format, &s.endpoint) else {
            continue;
        };
        let dir_ok = match want.direction {
            Direction::In => ep.is_in(),
            Direction::Out => !ep.is_in(),
        };
        if !dir_ok
            || !ep.is_isochronous()
            || fmt.channels != want.channels
            || fmt.subframe_size != want.subframe_size
            || fmt.bit_resolution != want.bit_resolution
            || !fmt.rates.supports(want.rate_hz)
        {
            continue;
        }
        let need = packet_bytes(want.rate_hz, want.channels, want.subframe_size);
        let sync = ep.sync();
        let needs_feedback = want.direction == Direction::Out && sync == Sync::Async;
        let choice = Choice {
            interface: s.interface,
            alt: s.alt,
            endpoint: ep.address,
            sync,
            packet_bytes_needed: need.min(u16::MAX as u32) as u16,
            packet_too_small: ((ep.max_packet & 0x7ff) as u32) < need,
            needs_feedback,
            feedback: ep.synch_address.filter(|&a| a != 0).or(s.feedback),
            set_rate: ep.freq_control,
        };
        // Lower is better: a fitting packet first, then no feedback needed.
        let rank = (choice.packet_too_small as u8) * 2 + needs_feedback as u8;
        if best.as_ref().is_none_or(|(r, _)| rank < *r) {
            best = Some((rank, choice));
        }
    }
    best.map(|(_, c)| c)
}

// --- requests ------------------------------------------------------------------------------------

/// A control transfer: the 8-byte setup packet and, for a write, its data.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Request {
    pub setup: [u8; 8],
    pub data: [u8; 3],
    pub data_len: u8,
}

fn setup(request_type: u8, request: u8, value: u16, index: u16, length: u16) -> [u8; 8] {
    let v = value.to_le_bytes();
    let i = index.to_le_bytes();
    let l = length.to_le_bytes();
    [request_type, request, v[0], v[1], i[0], i[1], l[0], l[1]]
}

/// The sample-rate sequence for an endpoint that declares the control
/// (trap U7): SET_CUR(SAMPLING_FREQ) with the rate as three little-endian
/// bytes (FreeBSD `uaudio.c:5427-5443`), then GET_CUR of the same control
/// to read it back (Linux `sound/usb/clock.c:485-521`, read for behaviour
/// only: some devices apply the rate only then, and a few fail the read,
/// which the caller logs and accepts).
pub fn sampling_rate_requests(endpoint: u8, rate_hz: u32) -> [Request; 2] {
    let value = (req::SAMPLING_FREQ_CONTROL as u16) << 8;
    let rate = rate_hz.to_le_bytes();
    [
        Request {
            setup: setup(
                req::WRITE_CLASS_ENDPOINT,
                req::SET_CUR,
                value,
                endpoint as u16,
                3,
            ),
            data: [rate[0], rate[1], rate[2]],
            data_len: 3,
        },
        Request {
            setup: setup(
                req::READ_CLASS_ENDPOINT,
                req::GET_CUR,
                value,
                endpoint as u16,
                3,
            ),
            data: [0; 3],
            data_len: 0,
        },
    ]
}

/// The rate a GET_CUR(SAMPLING_FREQ) answered.
pub fn rate_from_reply(reply: [u8; 3]) -> u32 {
    reply[0] as u32 | (reply[1] as u32) << 8 | (reply[2] as u32) << 16
}

/// A feature unit's volume (UAC1 §5.2.2.4.3.2 as `uaudioreg.h:367` names
/// it): a signed 16-bit value in 1/256 dB (trap U13). In millidecibels,
/// rounded toward zero.
pub fn volume_millidb(raw: i16) -> i32 {
    raw as i32 * 1000 / 256
}

/// The step to use: GET_RES's answer, or 1 dB (256) when the device failed
/// it or answered zero (trap U13).
pub fn volume_step(res: Option<i16>) -> i16 {
    match res {
        Some(r) if r > 0 => r,
        _ => 256,
    }
}
