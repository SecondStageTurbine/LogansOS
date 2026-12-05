// SPDX-License-Identifier: MPL-2.0
//! The codec's playback route (OT-126 rung 1B), pure: decode the widget
//! graph a codec reports, choose an output pin and resolve it backward to a
//! DAC, and lay out the verbs that configure, unmute and mute that route.
//!
//! Generic HDA only (design §1.1 items 6 and 7, §1.4): standard verbs and
//! parameters, no vendor verbs, no board script. Bit positions are the
//! Intel HD Audio specification 1.0a's, cross-checked against FreeBSD's
//! `sys/dev/sound/pci/hda/hda_reg.h` at commit
//! `de89d4ab0773cc0b68ed191c2184621e2db060f6` (fetched raw). One
//! difference: that header's `HDA_CMD_SET_AMP_GAIN_MUTE_GAIN_MASK` is
//! `0x0007`; the specification's gain field is bits 6:0, so this file uses
//! `0x7f`.
//!
//! Host-tested in `tools/audio-hda-logic-tests` against a hand-built
//! graph, including the emulated `hda-duplex` shape (pin 3 <- DAC 2) and a
//! laptop-like one with a selector and a mixer between pin and DAC.

use alloc::vec::Vec;

use super::hda_logic::{verb4, verb12};

/// 12-bit verbs.
pub mod verb {
    pub const GET_CONNECTION_LIST: u16 = 0xf02;
    pub const GET_CONFIG_DEFAULT: u16 = 0xf1c;
    pub const SET_CONNECTION_SELECT: u16 = 0x701;
    pub const SET_POWER_STATE: u16 = 0x705;
    pub const SET_CONVERTER_STREAM: u16 = 0x706;
    pub const SET_PIN_CONTROL: u16 = 0x707;
    pub const SET_EAPD: u16 = 0x70c;
    /// 4-bit verbs (16-bit payload).
    pub const SET_CONVERTER_FORMAT: u8 = 0x2;
    pub const SET_AMP_GAIN_MUTE: u8 = 0x3;
}

/// GetParameter ids.
pub mod param {
    pub const AUDIO_WIDGET_CAP: u8 = 0x09;
    pub const PCM: u8 = 0x0a;
    pub const PIN_CAP: u8 = 0x0c;
    pub const AMP_IN_CAP: u8 = 0x0d;
    pub const CONN_LIST_LEN: u8 = 0x0e;
    pub const AMP_OUT_CAP: u8 = 0x12;
}

/// Widget capability bits.
pub mod wcap {
    pub const TYPE_SHIFT: u32 = 20;
    pub const TYPE_MASK: u32 = 0xf;
    pub const IN_AMP: u32 = 1 << 1;
    pub const OUT_AMP: u32 = 1 << 2;
    pub const AMP_OVERRIDE: u32 = 1 << 3;
    pub const FORMAT_OVERRIDE: u32 = 1 << 4;
    pub const CONN_LIST: u32 = 1 << 8;
    pub const POWER_CONTROL: u32 = 1 << 10;
}

pub const PCM_16BIT: u32 = 1 << 17;
pub const PCM_48KHZ: u32 = 1 << 6;
pub const PIN_CAP_OUTPUT: u32 = 1 << 4;
pub const PIN_CAP_EAPD: u32 = 1 << 16;
pub const PIN_CONTROL_OUT: u8 = 0x40;
pub const PIN_CONTROL_HP: u8 = 0x80;
pub const EAPD_ENABLE: u8 = 0x02;
pub const POWER_D0: u8 = 0x00;

pub const AMP_SET_OUTPUT: u16 = 0x8000;
pub const AMP_SET_INPUT: u16 = 0x4000;
pub const AMP_SET_LEFT: u16 = 0x2000;
pub const AMP_SET_RIGHT: u16 = 0x1000;
pub const AMP_SET_INDEX_SHIFT: u16 = 8;
pub const AMP_SET_MUTE: u16 = 0x0080;
pub const AMP_GAIN_MASK: u16 = 0x007f;

/// Widget types (capability bits 23:20).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum WidgetType {
    AudioOut,
    AudioIn,
    Mixer,
    Selector,
    Pin,
    Other(u8),
}

impl WidgetType {
    pub const fn decode(caps: u32) -> Self {
        match ((caps >> wcap::TYPE_SHIFT) & wcap::TYPE_MASK) as u8 {
            0 => WidgetType::AudioOut,
            1 => WidgetType::AudioIn,
            2 => WidgetType::Mixer,
            3 => WidgetType::Selector,
            4 => WidgetType::Pin,
            t => WidgetType::Other(t),
        }
    }
}

/// Pin default-configuration device codes (bits 23:20) this rung plays to,
/// in order of preference.
pub const DEVICE_LINE_OUT: u8 = 0x0;
pub const DEVICE_SPEAKER: u8 = 0x1;
pub const DEVICE_HP_OUT: u8 = 0x2;
/// Port connectivity (bits 31:30): 1 means nothing is attached.
pub const CONNECTIVITY_NONE: u8 = 0x1;

pub const fn pin_device(config: u32) -> u8 {
    ((config >> 20) & 0xf) as u8
}

pub const fn pin_connectivity(config: u32) -> u8 {
    (config >> 30) as u8
}

/// The amp capability's 0 dB step: its offset (bits 6:0).
pub const fn amp_zero_db_step(amp_cap: u32) -> u8 {
    (amp_cap & 0x7f) as u8
}

/// One widget as the codec reported it.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Widget {
    pub nid: u8,
    pub caps: u32,
    /// Pin capabilities (pins only; 0 otherwise).
    pub pin_caps: u32,
    /// Default configuration (pins only; 0 otherwise).
    pub config: u32,
    /// Supported PCM sizes and rates (0 when the widget inherits the
    /// function group's).
    pub pcm: u32,
    pub amp_out: u32,
    pub amp_in: u32,
    /// Connection list, in index order, ranges already expanded.
    pub conn: Vec<u8>,
}

impl Widget {
    pub fn kind(&self) -> WidgetType {
        WidgetType::decode(self.caps)
    }
}

/// The connection-list length parameter: `(long form, length)`.
pub const fn conn_list_len(param: u32) -> (bool, u8) {
    (param & 0x80 != 0, (param & 0x7f) as u8)
}

/// Maximum connection-list entries this driver reads for one widget.
pub const MAX_CONNECTIONS: usize = 32;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ConnError {
    /// A long-form list (16-bit entries): not supported in rung 1B.
    LongForm,
    /// More entries than this driver reads.
    TooLong,
    /// A range entry with no entry before it, or running backwards, or
    /// expanding past the limit.
    BadRange,
    /// A node id of 0, or above the 7-bit limit.
    BadNid,
}

/// Expand a short-form connection list from its GetConnectionList
/// responses (four 8-bit entries each; bit 7 marks "range from the previous
/// entry to this one").
pub fn expand_conn_list(len_param: u32, responses: &[u32]) -> Result<Vec<u8>, ConnError> {
    let (long, len) = conn_list_len(len_param);
    if long {
        return Err(ConnError::LongForm);
    }
    let len = len as usize;
    if len > MAX_CONNECTIONS {
        return Err(ConnError::TooLong);
    }
    let mut out: Vec<u8> = Vec::new();
    for i in 0..len {
        let Some(&word) = responses.get(i / 4) else {
            return Err(ConnError::TooLong);
        };
        let entry = (word >> (8 * (i % 4))) as u8;
        let nid = entry & 0x7f;
        if nid == 0 {
            return Err(ConnError::BadNid);
        }
        if entry & 0x80 != 0 {
            let Some(&prev) = out.last() else {
                return Err(ConnError::BadRange);
            };
            if nid <= prev {
                return Err(ConnError::BadRange);
            }
            for n in prev + 1..=nid {
                if out.len() >= MAX_CONNECTIONS {
                    return Err(ConnError::BadRange);
                }
                out.push(n);
            }
        } else {
            if out.len() >= MAX_CONNECTIONS {
                return Err(ConnError::TooLong);
            }
            out.push(nid);
        }
    }
    Ok(out)
}

/// One hop of a route, from the pin toward the DAC.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Hop {
    pub nid: u8,
    pub kind: WidgetType,
    /// The connection index this widget takes its input from.
    pub index: u8,
    /// How many connections it has (a select is needed when more than one).
    pub inputs: u8,
}

/// The playback route: output pin, the widgets between, and the DAC.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Route {
    pub pin: u8,
    pub pin_device: u8,
    pub pin_eapd: bool,
    /// From the pin (first) to the widget feeding the DAC (last).
    pub hops: Vec<Hop>,
    pub dac: u8,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum RouteError {
    /// No pin can output to a connected speaker, headphone or line out.
    NoOutputPin,
    /// No pin reaches a DAC that plays 48 kHz 16-bit within the depth limit.
    NoDac,
}

/// Hops searched from the pin before giving up (pin, selector, mixer, DAC).
pub const MAX_DEPTH: usize = 4;

fn widget(widgets: &[Widget], nid: u8) -> Option<&Widget> {
    widgets.iter().find(|w| w.nid == nid)
}

/// Whether `w` is a DAC that plays 48 kHz, 16-bit (its own PCM parameter,
/// or the function group's when it doesn't override it).
fn dac_plays(w: &Widget, afg_pcm: u32) -> bool {
    if w.kind() != WidgetType::AudioOut {
        return false;
    }
    let pcm = if w.caps & wcap::FORMAT_OVERRIDE != 0 {
        w.pcm
    } else {
        afg_pcm
    };
    pcm & PCM_16BIT != 0 && pcm & PCM_48KHZ != 0
}

/// Depth-first, in connection order, from `nid` toward a DAC. Fills `path`
/// with the hops taken (the DAC excluded) and returns the DAC.
fn resolve(
    widgets: &[Widget],
    nid: u8,
    afg_pcm: u32,
    depth: usize,
    path: &mut Vec<Hop>,
) -> Option<u8> {
    let w = widget(widgets, nid)?;
    if dac_plays(w, afg_pcm) {
        return Some(nid);
    }
    if depth + 1 >= MAX_DEPTH {
        return None;
    }
    match w.kind() {
        WidgetType::Pin | WidgetType::Mixer | WidgetType::Selector => {}
        _ => return None,
    }
    for (i, &next) in w.conn.iter().enumerate() {
        if path.iter().any(|h| h.nid == next) || next == nid {
            continue;
        }
        path.push(Hop {
            nid,
            kind: w.kind(),
            index: i as u8,
            inputs: w.conn.len() as u8,
        });
        if let Some(dac) = resolve(widgets, next, afg_pcm, depth + 1, path) {
            return Some(dac);
        }
        path.pop();
    }
    None
}

/// Choose the playback route: the first output-capable, connected pin in
/// preference order (speaker, headphone, line out; then node order) that
/// reaches a DAC.
pub fn find_route(widgets: &[Widget], afg_pcm: u32) -> Result<Route, RouteError> {
    let mut pins: Vec<&Widget> = widgets
        .iter()
        .filter(|w| {
            w.kind() == WidgetType::Pin
                && w.pin_caps & PIN_CAP_OUTPUT != 0
                && pin_connectivity(w.config) != CONNECTIVITY_NONE
                && matches!(
                    pin_device(w.config),
                    DEVICE_LINE_OUT | DEVICE_SPEAKER | DEVICE_HP_OUT
                )
        })
        .collect();
    if pins.is_empty() {
        return Err(RouteError::NoOutputPin);
    }
    let rank = |d: u8| match d {
        DEVICE_SPEAKER => 0,
        DEVICE_HP_OUT => 1,
        _ => 2,
    };
    pins.sort_by_key(|w| (rank(pin_device(w.config)), w.nid));
    for pin in pins {
        let mut path = Vec::new();
        if let Some(dac) = resolve(widgets, pin.nid, afg_pcm, 0, &mut path) {
            return Ok(Route {
                pin: pin.nid,
                pin_device: pin_device(pin.config),
                pin_eapd: pin.pin_caps & PIN_CAP_EAPD != 0,
                hops: path,
                dac,
            });
        }
    }
    Err(RouteError::NoDac)
}

/// The SetAmpGainMute payload for both channels.
pub const fn amp_payload(output: bool, index: u8, mute: bool, gain: u8) -> u16 {
    let dir = if output {
        AMP_SET_OUTPUT
    } else {
        AMP_SET_INPUT
    };
    dir | AMP_SET_LEFT
        | AMP_SET_RIGHT
        | ((index as u16 & 0xf) << AMP_SET_INDEX_SHIFT)
        | if mute { AMP_SET_MUTE } else { 0 }
        | (gain as u16 & AMP_GAIN_MASK)
}

/// The amps on a route that are set at START and STOP: `(nid, output,
/// index, 0 dB step)`. A widget's own amp caps when it overrides them, the
/// function group's otherwise.
pub fn route_amps(
    widgets: &[Widget],
    route: &Route,
    afg_amp_out: u32,
    afg_amp_in: u32,
) -> Vec<(u8, bool, u8, u8)> {
    let mut amps = Vec::new();
    let caps_of = |w: &Widget, out: bool| {
        if w.caps & wcap::AMP_OVERRIDE != 0 {
            if out { w.amp_out } else { w.amp_in }
        } else if out {
            afg_amp_out
        } else {
            afg_amp_in
        }
    };
    if let Some(d) = widget(widgets, route.dac)
        && d.caps & wcap::OUT_AMP != 0
    {
        amps.push((d.nid, true, 0, amp_zero_db_step(caps_of(d, true))));
    }
    for hop in route.hops.iter().rev() {
        let Some(w) = widget(widgets, hop.nid) else {
            continue;
        };
        if w.caps & wcap::IN_AMP != 0 {
            // A mixer's input amp is per input; others have one.
            let index = if hop.kind == WidgetType::Mixer {
                hop.index
            } else {
                0
            };
            amps.push((w.nid, false, index, amp_zero_db_step(caps_of(w, false))));
        }
        if w.caps & wcap::OUT_AMP != 0 {
            amps.push((w.nid, true, 0, amp_zero_db_step(caps_of(w, true))));
        }
    }
    amps
}

/// The verbs that configure the route, muted, for `format` on stream
/// `tag` channel 0: power, selects, pin control, EAPD, converter format and
/// stream, every amp muted at its 0 dB step. `None` if any field can't be
/// packed.
pub fn setup_verbs(
    cad: u8,
    afg: u8,
    widgets: &[Widget],
    route: &Route,
    amps: &[(u8, bool, u8, u8)],
    format: u16,
    tag: u8,
) -> Option<Vec<u32>> {
    let mut v = Vec::new();
    v.push(verb12(cad, afg, verb::SET_POWER_STATE, POWER_D0)?);
    for hop in &route.hops {
        if let Some(w) = widget(widgets, hop.nid)
            && w.caps & wcap::POWER_CONTROL != 0
        {
            v.push(verb12(cad, hop.nid, verb::SET_POWER_STATE, POWER_D0)?);
        }
    }
    if let Some(d) = widget(widgets, route.dac)
        && d.caps & wcap::POWER_CONTROL != 0
    {
        v.push(verb12(cad, route.dac, verb::SET_POWER_STATE, POWER_D0)?);
    }
    for hop in &route.hops {
        // Mixers sum every input; pins and selectors take the chosen one.
        if hop.kind != WidgetType::Mixer && hop.inputs > 1 {
            v.push(verb12(
                cad,
                hop.nid,
                verb::SET_CONNECTION_SELECT,
                hop.index,
            )?);
        }
    }
    v.extend(amp_verbs(cad, amps, true)?);
    let pin_ctl = if route.pin_device == DEVICE_HP_OUT {
        PIN_CONTROL_OUT | PIN_CONTROL_HP
    } else {
        PIN_CONTROL_OUT
    };
    v.push(verb12(cad, route.pin, verb::SET_PIN_CONTROL, pin_ctl)?);
    if route.pin_eapd {
        v.push(verb12(cad, route.pin, verb::SET_EAPD, EAPD_ENABLE)?);
    }
    v.push(verb4(cad, route.dac, verb::SET_CONVERTER_FORMAT, format)?);
    if tag == 0 || tag > 15 {
        return None;
    }
    v.push(verb12(
        cad,
        route.dac,
        verb::SET_CONVERTER_STREAM,
        tag << 4,
    )?);
    Some(v)
}

/// Mute (STOP) or unmute (START) every amp on the route.
pub fn amp_verbs(cad: u8, amps: &[(u8, bool, u8, u8)], mute: bool) -> Option<Vec<u32>> {
    amps.iter()
        .map(|&(nid, out, index, gain)| {
            verb4(
                cad,
                nid,
                verb::SET_AMP_GAIN_MUTE,
                amp_payload(out, index, mute, gain),
            )
        })
        .collect()
}

/// Detach the converter from the stream (stream 0) at teardown.
pub fn release_verbs(cad: u8, route: &Route) -> Option<Vec<u32>> {
    Some(alloc::vec![verb12(
        cad,
        route.dac,
        verb::SET_CONVERTER_STREAM,
        0
    )?])
}
