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
//! (`audio10.pdf`) when it can be fetched here; until
//! then those three sources are the oracle. No code is copied from any of
//! them.
//!
//! **The rule: refuse, never salvage** (Atlas, relay 764). These bytes come
//! from the device. Any structural inconsistency refuses the whole function
//! with [`UacError::Malformed`]; nothing is read from a valid prefix.
//! Structural means:
//! - the walk: a descriptor under 2 bytes or past the end, a set not
//!   consumed exactly, a set not starting with a configuration descriptor
//!   whose `wTotalLength` is the set's length (trap U10);
//! - counts: an interface whose endpoint count isn't `bNumEndpoints`, a
//!   configuration whose interface count isn't `bNumInterfaces`;
//! - the AudioControl header: not first, not alone, not version 1.00, its
//!   length not 8 + `bInCollection` (at least 1), its `wTotalLength` not the
//!   length of the class descriptors it heads, its collection not exactly
//!   the streaming interfaces;
//! - units: an unknown subtype, a known one with the wrong length, an id of 0
//!   or used twice, a source naming no unit, a feature unit whose bitmaps
//!   don't match its source's channels (where the source's channels are
//!   known: terminals, mixers, and what features and selectors pass on);
//! - streaming: an AS_GENERAL or Format Type I with the wrong length or
//!   repeated, a rate count that doesn't match the length, an impossible
//!   sample width, a range whose minimum is above its maximum, a setting
//!   linked to no terminal, a non-isochronous data endpoint, a PCM setting
//!   with an endpoint and no format, a class endpoint out of place;
//! - endpoint roles, from the class fields, never position (trap U6): see
//!   [`streaming_endpoint`].
//!
//! **Lengths: standard descriptors at least, class-specific exactly** (PM
//! ruling, relay 773). A standard descriptor (configuration, interface,
//! endpoint) longer than the size this file knows is accepted and its extra
//! bytes ignored, as a host must for forward compatibility: FreeBSD's
//! parser takes an interface descriptor at `bLength >= sizeof`
//! (`sys/dev/usb/usb_parse.c:141-142` at `de89d4ab0773`) and calls an
//! endpoint invalid only below its size (`:210`). Shorter refuses. Every
//! class-specific (AudioControl, AudioStreaming, class endpoint) length is
//! exact, as listed above.
//!
//! Not structural, so read as given: descriptors of other classes
//! (only their lengths are checked), format types II and III, and values a
//! device may legitimately choose (rates, packet sizes, terminal types).
//! No index leaves its slice on any input.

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
        /// bNrChannels of its output cluster.
        channels: u8,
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
            UnitKind::Mixer { sources, .. }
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
    /// A structural inconsistency (see the rule at the top of this file);
    /// the whole function is refused. The text names the first one found.
    Malformed(&'static str),
}

use UacError::Malformed as Bad;

/// One descriptor of the walk, with the interface it belongs to.
#[derive(Copy, Clone)]
struct Desc<'a> {
    d: &'a [u8],
}

/// The set as a list of descriptors, or a refusal: every descriptor at
/// least 2 bytes, none past the end, the set consumed exactly, and the
/// configuration descriptor first with `wTotalLength` equal to the set's
/// length (USB 2.0 §9.6.3).
fn walk(bytes: &[u8]) -> Result<Vec<Desc<'_>>, UacError> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off < bytes.len() {
        if off + 2 > bytes.len() {
            return Err(Bad("a descriptor header runs past the set"));
        }
        let len = bytes[off] as usize;
        if len < 2 {
            return Err(Bad("a descriptor shorter than 2 bytes"));
        }
        if off + len > bytes.len() {
            return Err(Bad("a descriptor runs past the set"));
        }
        out.push(Desc {
            d: &bytes[off..off + len],
        });
        off += len;
    }
    match out.first() {
        Some(c) if c.d[1] == 0x02 && c.d.len() >= 9 => {
            if u16::from_le_bytes([c.d[2], c.d[3]]) as usize != bytes.len() {
                return Err(Bad("configuration wTotalLength is not the set's length"));
            }
        }
        _ => {
            return Err(Bad(
                "the set does not start with a configuration descriptor",
            ));
        }
    }
    Ok(out)
}

/// Read the audio function from one configuration set (the
/// GET_DESCRIPTOR(CONFIGURATION) blob). Refuses the whole function on any
/// structural inconsistency.
pub fn parse(bytes: &[u8]) -> Result<AudioFunction, UacError> {
    let descs = walk(bytes)?;
    let config_interfaces = descs[0].d[4];
    let mut f = AudioFunction {
        control_interface: 0,
        bcd_adc: 0,
        collection: Vec::new(),
        units: Vec::new(),
        streams: Vec::new(),
        others: Vec::new(),
    };
    let mut seen_control = false;
    let mut header_total: Option<(usize, usize)> = None; // (declared, counted)
    let mut place = Where::Nowhere;
    let mut interface_numbers: Vec<u8> = Vec::new();
    // The interface being read: its declared endpoint count and the count
    // seen so far.
    let mut endpoints: Option<(u8, u8)> = None;
    let close_interface = |e: Option<(u8, u8)>| match e {
        Some((want, got)) if want != got => {
            Err(Bad("an interface's endpoint count is not bNumEndpoints"))
        }
        _ => Ok(()),
    };
    for desc in descs.iter().skip(1) {
        let d = desc.d;
        let len = d.len();
        match d[1] {
            DT_INTERFACE => {
                if len < 9 {
                    return Err(Bad("an interface descriptor shorter than 9 bytes"));
                }
                close_interface(endpoints)?;
                endpoints = Some((d[4], 0));
                let (number, alt, class, sub, proto) = (d[2], d[3], d[5], d[6], d[7]);
                if !interface_numbers.contains(&number) {
                    interface_numbers.push(number);
                }
                place = if class != CLASS_AUDIO {
                    if !f.others.iter().any(|o| o.number == number) {
                        f.others.push(OtherInterface { number, class });
                    }
                    Where::Other
                } else if proto == PROTOCOL_UAC2 {
                    return Err(UacError::Uac2);
                } else if sub == SUBCLASS_CONTROL {
                    if seen_control {
                        return Err(Bad("two AudioControl interfaces"));
                    }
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
                    // MIDI streaming and other audio subclasses: not read.
                    Where::Other
                };
            }
            CS_INTERFACE if place == Where::Control => {
                if len < 3 {
                    return Err(Bad("an AudioControl descriptor shorter than 3 bytes"));
                }
                match &mut header_total {
                    None if d[2] == ac::HEADER => {}
                    None => return Err(Bad("an AudioControl descriptor before the header")),
                    Some(_) if d[2] == ac::HEADER => {
                        return Err(Bad("a second AudioControl header"));
                    }
                    Some((_, counted)) => *counted += len,
                }
                control_entity(d, &mut f, &mut header_total)?;
            }
            CS_INTERFACE if place == Where::Streaming => {
                let s = f.streams.last_mut().ok_or(Bad("no streaming interface"))?;
                streaming_entity(d, s)?;
            }
            DT_ENDPOINT => {
                if let Some((_, got)) = endpoints.as_mut() {
                    *got = got.saturating_add(1);
                }
                if place == Where::Streaming {
                    let s = f.streams.last_mut().ok_or(Bad("no streaming interface"))?;
                    streaming_endpoint(d, s)?;
                }
            }
            // The class endpoint (`uaudioreg.h:111-121`): exactly 7 bytes,
            // right after the data endpoint.
            CS_ENDPOINT if place == Where::Streaming => {
                let s = f.streams.last_mut().ok_or(Bad("no streaming interface"))?;
                if len != 7 || d[2] != asd::EP_GENERAL {
                    return Err(Bad(
                        "a class endpoint descriptor that is not a 7-byte EP_GENERAL",
                    ));
                }
                let ep = match (&mut s.endpoint, s.feedback) {
                    (Some(ep), None) => ep,
                    _ => return Err(Bad("a class endpoint not right after the data endpoint")),
                };
                ep.freq_control = d[3] & 0x01 != 0;
                ep.max_packets_only = d[3] & 0x80 != 0;
            }
            _ => {}
        }
    }
    close_interface(endpoints)?;
    if interface_numbers.len() != config_interfaces as usize {
        return Err(Bad("the interface count is not bNumInterfaces"));
    }
    if !seen_control {
        return Err(UacError::NoAudio);
    }
    let Some((declared, counted)) = header_total else {
        return Err(UacError::NoHeader);
    };
    if declared != counted {
        return Err(Bad(
            "AudioControl wTotalLength is not the class descriptors' length",
        ));
    }
    check_function(&f)?;
    Ok(f)
}

/// The cross-descriptor rules: the collection names exactly the streaming
/// interfaces; unit ids are unique and non-zero and every source names a
/// unit; a feature unit's channel bitmaps match its source's channels; a
/// streaming setting links to a terminal; an alternate setting other than
/// 0 that carries an endpoint carries a format, and its data endpoint is
/// isochronous.
fn check_function(f: &AudioFunction) -> Result<(), UacError> {
    let mut streaming: Vec<u8> = f.streams.iter().map(|s| s.interface).collect();
    streaming.dedup();
    let mut named = f.collection.clone();
    named.sort_unstable();
    streaming.sort_unstable();
    if named != streaming {
        return Err(Bad(
            "the AudioControl collection does not name the streaming interfaces",
        ));
    }
    for (i, u) in f.units.iter().enumerate() {
        if u.id == 0 {
            return Err(Bad("a unit id of 0"));
        }
        if f.units[..i].iter().any(|o| o.id == u.id) {
            return Err(Bad("two units with one id"));
        }
    }
    for u in &f.units {
        if u.sources()
            .iter()
            .any(|s| !f.units.iter().any(|o| o.id == *s))
        {
            return Err(Bad("a source that names no unit"));
        }
        if let UnitKind::Feature {
            source, controls, ..
        } = &u.kind
            && let Some(ch) = channels_of(f, *source, 0)
            && controls.len() != ch as usize + 1
        {
            return Err(Bad(
                "a feature unit's controls do not match its source's channels",
            ));
        }
    }
    for s in &f.streams {
        if s.alt != 0 || s.endpoint.is_some() || s.format.is_some() {
            let linked = f.units.iter().any(|u| {
                u.id == s.terminal_link
                    && matches!(
                        u.kind,
                        UnitKind::InputTerminal { .. } | UnitKind::OutputTerminal { .. }
                    )
            });
            if !linked {
                return Err(Bad("a streaming setting that links to no terminal"));
            }
        }
        if let Some(ep) = &s.endpoint {
            if !ep.is_isochronous() {
                return Err(Bad("a streaming data endpoint that is not isochronous"));
            }
            if s.format_tag == asd::FORMAT_PCM && s.format.is_none() {
                return Err(Bad("a PCM setting with an endpoint and no Format Type I"));
            }
        }
    }
    Ok(())
}

/// The channel count arriving at unit `id`: an input terminal's or a
/// mixer's own; a feature unit or a selector passes its (first) source's
/// through. `None` where UAC1 needs more than this file reads (processing
/// and extension units): those aren't checked.
fn channels_of(f: &AudioFunction, id: u8, depth: usize) -> Option<u8> {
    if depth > f.units.len() {
        return None;
    }
    match &f.units.iter().find(|u| u.id == id)?.kind {
        UnitKind::InputTerminal { channels, .. } => Some(*channels),
        UnitKind::Mixer { channels, .. } => Some(*channels),
        UnitKind::Feature { source, .. } => channels_of(f, *source, depth + 1),
        UnitKind::Selector { sources } => channels_of(f, *sources.first()?, depth + 1),
        _ => None,
    }
}

/// One AudioControl class descriptor (the header, or a terminal or unit).
/// A known subtype with the wrong length, or an unknown subtype, refuses.
fn control_entity(
    d: &[u8],
    f: &mut AudioFunction,
    header: &mut Option<(usize, usize)>,
) -> Result<(), UacError> {
    let len = d.len();
    let unit = match d[2] {
        // `usb_audio_control_descriptor` (`uaudioreg.h:92-100`): bcdADC 3-4,
        // wTotalLength 5-6, bInCollection 7, baInterfaceNr 8..; bLength is
        // exactly 8 + bInCollection, and bInCollection is at least 1.
        ac::HEADER => {
            if len < 8 || d[7] == 0 || len != 8 + d[7] as usize {
                return Err(Bad(
                    "an AudioControl header whose length is not 8 + bInCollection",
                ));
            }
            f.bcd_adc = u16::from_le_bytes([d[3], d[4]]);
            if f.bcd_adc != 0x0100 {
                return Err(Bad("an AudioControl header that is not version 1.00"));
            }
            f.collection = d[8..].to_vec();
            *header = Some((u16::from_le_bytes([d[5], d[6]]) as usize, len));
            return Ok(());
        }
        // `usb_audio_input_terminal` (`uaudioreg.h:175-186`): id 3, type 4-5,
        // assoc 6, channels 7, config 8-9, names 10; iTerminal 11 (left out
        // of FreeBSD's struct, `:185`; NetBSD `:239` and QEMU's 12-byte
        // descriptor carry it). 11 or 12 bytes.
        ac::INPUT_TERMINAL => {
            if len != 11 && len != 12 {
                return Err(Bad("an input terminal that is not 11 or 12 bytes"));
            }
            if d[7] == 0 {
                return Err(Bad("an input terminal with no channels"));
            }
            Unit {
                id: d[3],
                kind: UnitKind::InputTerminal {
                    terminal_type: u16::from_le_bytes([d[4], d[5]]),
                    channels: d[7],
                },
            }
        }
        // `usb_audio_output_terminal` (`uaudioreg.h:189-198`): id 3, type
        // 4-5, assoc 6, source 7, iTerminal 8. Exactly 9 bytes.
        ac::OUTPUT_TERMINAL => {
            if len != 9 {
                return Err(Bad("an output terminal that is not 9 bytes"));
            }
            Unit {
                id: d[3],
                kind: UnitKind::OutputTerminal {
                    terminal_type: u16::from_le_bytes([d[4], d[5]]),
                    source: d[7],
                },
            }
        }
        // Mixer (`uaudioreg.h:201-216`): id 3, bNrInPins 4, baSourceId 5..,
        // then bNrChannels, wChannelConfig, iChannelNames, bmControls and
        // iMixer: at least 10 + pins bytes.
        ac::MIXER => {
            let p = pin_count(d, 4)?;
            if len < 10 + p {
                return Err(Bad(
                    "a mixer unit shorter than its pins and channel cluster",
                ));
            }
            Unit {
                id: d[3],
                kind: UnitKind::Mixer {
                    sources: d[5..5 + p].to_vec(),
                    channels: d[5 + p],
                },
            }
        }
        // Selector (`uaudioreg.h:219-227`): id 3, bNrInPins 4, baSourceId
        // 5.., iSelector: exactly 6 + pins bytes.
        ac::SELECTOR => {
            let p = pin_count(d, 4)?;
            if len != 6 + p {
                return Err(Bad("a selector unit that is not 6 + pins bytes"));
            }
            Unit {
                id: d[3],
                kind: UnitKind::Selector {
                    sources: d[5..5 + p].to_vec(),
                },
            }
        }
        // Processing (`uaudioreg.h:242-251`) and extension (`:268-277`):
        // id 3, a 2-byte type or code at 4-5, bNrInPins 6, sources 7..:
        // the pins must fit.
        ac::PROCESSING | ac::EXTENSION => {
            let p = pin_count(d, 6)?;
            if len < 7 + p {
                return Err(Bad("a processing or extension unit shorter than its pins"));
            }
            Unit {
                id: d[3],
                kind: UnitKind::Other {
                    subtype: d[2],
                    sources: d[7..7 + p].to_vec(),
                },
            }
        }
        // `usb_audio_feature_unit` (`uaudioreg.h:230-239`): id 3, source 4,
        // bControlSize 5 (1 or 2 here, trap U9), bmaControls 6.. (master
        // first), iFeature last: bLength = 7 + (channels + 1) * size.
        ac::FEATURE => {
            if len < 7 {
                return Err(Bad("a feature unit shorter than 7 bytes"));
            }
            let size = d[5] as usize;
            if size == 0 || size > 2 {
                return Err(Bad("a feature unit with bControlSize other than 1 or 2"));
            }
            let maps = &d[6..len - 1];
            if maps.is_empty() || !maps.len().is_multiple_of(size) {
                return Err(Bad("a feature unit whose controls are not whole bitmaps"));
            }
            let controls = maps
                .chunks_exact(size)
                .map(|c| {
                    if size == 1 {
                        c[0] as u16
                    } else {
                        u16::from_le_bytes([c[0], c[1]])
                    }
                })
                .collect();
            Unit {
                id: d[3],
                kind: UnitKind::Feature {
                    source: d[4],
                    control_size: d[5],
                    controls,
                },
            }
        }
        _ => return Err(Bad("an unknown AudioControl descriptor subtype")),
    };
    f.units.push(unit);
    Ok(())
}

/// `bNrInPins` at `at`, refusing a count that runs past the descriptor.
fn pin_count(d: &[u8], at: usize) -> Result<usize, UacError> {
    let p = *d.get(at).ok_or(Bad("a unit too short for its pin count"))? as usize;
    if at + 1 + p > d.len() {
        return Err(Bad("a unit whose pins run past it"));
    }
    Ok(p)
}

/// One AudioStreaming class descriptor into the alternate setting it
/// follows.
fn streaming_entity(d: &[u8], s: &mut StreamAlt) -> Result<(), UacError> {
    let len = d.len();
    if len < 3 {
        return Err(Bad("an AudioStreaming descriptor shorter than 3 bytes"));
    }
    match d[2] {
        // `usb_audio_streaming_interface_descriptor` (`uaudioreg.h:102-109`):
        // bTerminalLink 3, bDelay 4, wFormatTag 5-6. Exactly 7 bytes, once.
        asd::GENERAL => {
            if len != 7 {
                return Err(Bad("an AS_GENERAL descriptor that is not 7 bytes"));
            }
            if s.format_tag != 0 || s.terminal_link != 0 {
                return Err(Bad("a second AS_GENERAL in one setting"));
            }
            s.terminal_link = d[3];
            s.format_tag = u16::from_le_bytes([d[5], d[6]]);
        }
        // `usb_audio_streaming_type1_descriptor` (`uaudioreg.h:130-146`):
        // bFormatType 3, bNrChannels 4, bSubFrameSize 5, bBitResolution 6,
        // bSamFreqType 7, tSamFreq 8.. in 3-byte little-endian triplets
        // (`UA_GETSAMP`, `:140`); type 0 is a (min, max) range (`:139`).
        asd::FORMAT_TYPE => {
            if len < 4 {
                return Err(Bad("a FORMAT_TYPE descriptor shorter than 4 bytes"));
            }
            if d[3] != asd::FORMAT_TYPE_I {
                // Types II and III (non-PCM): not read.
                return Ok(());
            }
            if s.format.is_some() {
                return Err(Bad("a second Format Type I in one setting"));
            }
            if len < 8 {
                return Err(Bad("a Format Type I shorter than 8 bytes"));
            }
            let kind = d[7] as usize;
            let want = if kind == 0 { 8 + 6 } else { 8 + 3 * kind };
            if len != want {
                return Err(Bad(
                    "a Format Type I whose length does not match its rate count",
                ));
            }
            let (channels, subframe, bits) = (d[4], d[5], d[6]);
            if channels == 0
                || !(1..=4).contains(&subframe)
                || bits == 0
                || bits as usize > 8 * subframe as usize
            {
                return Err(Bad(
                    "a Format Type I with an impossible sample width or channel count",
                ));
            }
            let triplets: Vec<u32> = d[8..]
                .chunks_exact(3)
                .map(|t| t[0] as u32 | (t[1] as u32) << 8 | (t[2] as u32) << 16)
                .collect();
            let rates = if kind == 0 {
                if triplets[0] > triplets[1] {
                    return Err(Bad(
                        "a continuous rate range whose minimum is above its maximum",
                    ));
                }
                Rates::Continuous {
                    min: triplets[0],
                    max: triplets[1],
                }
            } else {
                Rates::Discrete(triplets)
            };
            s.format = Some(Format {
                channels,
                subframe_size: subframe,
                bit_resolution: bits,
                rates,
            });
        }
        // FORMAT_SPECIFIC and others: not read.
        _ => {}
    }
    Ok(())
}

/// A standard endpoint in a streaming setting. The first is the data
/// endpoint (`usb_endpoint_descriptor_audio_t`, `uaudioreg.h:74-90`: the
/// standard 7, then bRefresh and bSynchAddress when bLength is 9,
/// `UEP_HAS_*` `:69-71`). A second is accepted only as the data endpoint's
/// synch (feedback) endpoint, by the class fields (trap U6): the data
/// endpoint is an asynchronous OUT whose bSynchAddress names it, and it is
/// an isochronous IN endpoint with no synchronisation type of its own. Any
/// other second endpoint, and any third, refuses.
fn streaming_endpoint(d: &[u8], s: &mut StreamAlt) -> Result<(), UacError> {
    let len = d.len();
    // A standard descriptor: at least 7 bytes; bRefresh from 8 and
    // bSynchAddress from 9 (`UEP_HAS_*`, `uaudioreg.h:69-71`); more ignored.
    if len < 7 {
        return Err(Bad("an endpoint descriptor shorter than 7 bytes"));
    }
    let ep = AudioEndpoint {
        address: d[2],
        attributes: d[3],
        max_packet: u16::from_le_bytes([d[4], d[5]]),
        interval: d[6],
        refresh: (len >= 8).then(|| d[7]),
        synch_address: (len >= 9).then(|| d[8]),
        freq_control: false,
        max_packets_only: false,
    };
    let Some(data) = &s.endpoint else {
        s.endpoint = Some(ep);
        return Ok(());
    };
    let names_it = data
        .synch_address
        .is_some_and(|a| a != 0 && a == ep.address);
    let is_feedback = ep.is_in() && ep.is_isochronous() && ep.sync() == Sync::None;
    if s.feedback.is_some()
        || !names_it
        || !is_feedback
        || data.is_in()
        || data.sync() != Sync::Async
    {
        return Err(Bad(
            "a second endpoint that is not the data endpoint's feedback endpoint",
        ));
    }
    s.feedback = Some(ep.address);
    Ok(())
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Where {
    Nowhere,
    Control,
    Streaming,
    Other,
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
            feedback: s.feedback,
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
