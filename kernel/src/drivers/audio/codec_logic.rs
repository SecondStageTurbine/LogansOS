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
//!
//! Rung 2A (the Lenovo 80E3's Conexant CX20751/2) adds: a speaker route
//! and a headphone route chosen from pin default configs, never from node
//! numbers; attenuation from each amp's reported steps; EAPD tied to
//! START/STOP; a debounced, polled headphone jack; readback expectations
//! for every setting with a get form; and a shape check for the CX20751/2
//! that reports a difference without refusing. Still no vendor verb.

use alloc::vec::Vec;

use super::hda_logic::{verb4, verb12};

/// 12-bit verbs.
pub mod verb {
    pub const GET_CONNECTION_SELECT: u16 = 0xf01;
    pub const GET_CONNECTION_LIST: u16 = 0xf02;
    pub const GET_POWER_STATE: u16 = 0xf05;
    pub const GET_CONVERTER_STREAM: u16 = 0xf06;
    pub const GET_PIN_CONTROL: u16 = 0xf07;
    pub const GET_PIN_SENSE: u16 = 0xf09;
    pub const GET_EAPD: u16 = 0xf0c;
    pub const GET_SUBSYSTEM_ID: u16 = 0xf20;
    pub const GET_CONFIG_DEFAULT: u16 = 0xf1c;
    pub const SET_CONNECTION_SELECT: u16 = 0x701;
    pub const SET_POWER_STATE: u16 = 0x705;
    pub const SET_CONVERTER_STREAM: u16 = 0x706;
    pub const SET_PIN_CONTROL: u16 = 0x707;
    pub const SET_EAPD: u16 = 0x70c;
    /// 4-bit verbs (16-bit payload).
    pub const SET_CONVERTER_FORMAT: u8 = 0x2;
    pub const SET_AMP_GAIN_MUTE: u8 = 0x3;
    pub const GET_CONVERTER_FORMAT: u8 = 0xa;
    pub const GET_AMP_GAIN_MUTE: u8 = 0xb;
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
/// Presence detect capable (pin caps bit 2).
pub const PIN_CAP_PRESENCE: u32 = 1 << 2;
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
/// GetAmpGainMute payload: output amp (else input), left channel (else
/// right), index in bits 3:0.
pub const AMP_GET_OUTPUT: u16 = 0x8000;
pub const AMP_GET_LEFT: u16 = 0x2000;
/// GetPinSense response: presence detect.
pub const PIN_SENSE_PRESENT: u32 = 1 << 31;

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
/// Port connectivity (bits 31:30): 0 a jack, 1 nothing attached, 2 a fixed
/// (internal) device, 3 both.
pub const CONNECTIVITY_JACK: u8 = 0x0;
pub const CONNECTIVITY_NONE: u8 = 0x1;
pub const CONNECTIVITY_FIXED: u8 = 0x2;
pub const CONNECTIVITY_BOTH: u8 = 0x3;

/// Default config misc bit 0 (bit 8): "jack detect override", meaning the
/// jack has no presence detect whatever the pin caps say.
pub const fn pin_no_presence_detect(config: u32) -> bool {
    (config >> 8) & 1 != 0
}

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

/// The amp's highest step (bits 14:8).
pub const fn amp_steps(amp_cap: u32) -> u8 {
    ((amp_cap >> 8) & 0x7f) as u8
}

/// One step's size in 0.25 dB units: bits 22:16, plus one.
pub const fn amp_step_quarter_db(amp_cap: u32) -> u32 {
    ((amp_cap >> 16) & 0x7f) + 1
}

/// Attenuation at START on hardware: 20 dB below 0 dB, in 0.25 dB units.
pub const START_ATTENUATION_QDB: u32 = 80;

/// The step `atten_qdb` (0.25 dB units) below the amp's 0 dB step, rounded
/// to the nearest step, never below step 0. An amp whose 0 dB point lies
/// outside its range (offset above its highest step) stays at its lowest
/// step, as R2A's plan §5 says (Janus, relay 557 F6).
pub const fn attenuated_step(amp_cap: u32, atten_qdb: u32) -> u8 {
    let zero = amp_zero_db_step(amp_cap) as u32;
    let steps = amp_steps(amp_cap) as u32;
    if zero > steps {
        return 0;
    }
    let step = amp_step_quarter_db(amp_cap);
    let down = (atten_qdb + step / 2) / step;
    zero.saturating_sub(down) as u8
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
    avoid: Option<u8>,
    depth: usize,
    path: &mut Vec<Hop>,
) -> Option<u8> {
    let w = widget(widgets, nid)?;
    if dac_plays(w, afg_pcm) {
        // A DAC the other route already plays from is skipped when asked.
        return (avoid != Some(nid)).then_some(nid);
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
        if let Some(dac) = resolve(widgets, next, afg_pcm, avoid, depth + 1, path) {
            return Some(dac);
        }
        path.pop();
    }
    None
}

/// Which output a route drives.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Output {
    Speaker,
    Headphone,
}

/// The playback routes a codec offers: a speaker (or line-out) route and a
/// headphone-jack route, each optional but not both absent.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Routes {
    pub speaker: Option<Route>,
    pub headphone: Option<Route>,
    /// The headphone pin reports presence: its caps say so and its default
    /// config doesn't override them.
    pub hp_detect: bool,
}

impl Routes {
    /// The route to play on: headphones when present and detectable, the
    /// speaker otherwise, and whichever exists when only one does.
    pub fn active(&self, hp_present: bool) -> (Output, &Route) {
        match (&self.speaker, &self.headphone) {
            (Some(_), Some(hp)) if hp_present && self.hp_detect => (Output::Headphone, hp),
            (Some(spk), _) => (Output::Speaker, spk),
            (None, Some(hp)) => (Output::Headphone, hp),
            (None, None) => unreachable!("find_routes never returns no route"),
        }
    }

    pub fn get(&self, out: Output) -> Option<&Route> {
        match out {
            Output::Speaker => self.speaker.as_ref(),
            Output::Headphone => self.headphone.as_ref(),
        }
    }
}

fn output_pins(widgets: &[Widget]) -> impl Iterator<Item = &Widget> {
    widgets.iter().filter(|w| {
        w.kind() == WidgetType::Pin
            && w.pin_caps & PIN_CAP_OUTPUT != 0
            && pin_connectivity(w.config) != CONNECTIVITY_NONE
    })
}

fn route_from(widgets: &[Widget], pin: &Widget, afg_pcm: u32, avoid: Option<u8>) -> Option<Route> {
    let mut path = Vec::new();
    let dac = resolve(widgets, pin.nid, afg_pcm, avoid, 0, &mut path)?;
    Some(Route {
        pin: pin.nid,
        pin_device: pin_device(pin.config),
        pin_eapd: pin.pin_caps & PIN_CAP_EAPD != 0,
        hops: path,
        dac,
    })
}

/// The first pin, in node order, among `pins` that reaches a DAC (other
/// than `avoid`).
fn first_route<'a>(
    widgets: &[Widget],
    pins: impl Iterator<Item = &'a Widget>,
    afg_pcm: u32,
    avoid: Option<u8>,
) -> Option<Route> {
    let mut pins: Vec<&Widget> = pins.collect();
    pins.sort_by_key(|w| w.nid);
    pins.into_iter()
        .find_map(|p| route_from(widgets, p, afg_pcm, avoid))
}

/// Choose the routes from the pins' default configs:
/// - speaker: the first connected speaker pin that reaches a DAC, else the
///   first line-out pin that does;
/// - headphone: the first connected headphone pin that reaches a DAC;
/// - **separate DACs when the graph allows them.** If both routes found the
///   same DAC, the speaker is searched again avoiding it, then (failing
///   that) the headphone; only when neither has another DAC do they share
///   one. On the Lenovo 80E3's CX20751/2 both pins list `[0x10, 0x11]`:
///   this gives the speaker `0x11` and the headphone `0x10`, the pairing the
///   firmware selected (`docs/NOTE-2026-12-05-lenovo-80e3-codec-facts.md`).
///   Separate DACs keep a jack switch from touching the stream on the DAC it
///   moves to.
pub fn find_routes(widgets: &[Widget], afg_pcm: u32) -> Result<Routes, RouteError> {
    let of = |d: u8| output_pins(widgets).filter(move |w| pin_device(w.config) == d);
    if of(DEVICE_SPEAKER).next().is_none()
        && of(DEVICE_LINE_OUT).next().is_none()
        && of(DEVICE_HP_OUT).next().is_none()
    {
        return Err(RouteError::NoOutputPin);
    }
    let speaker_with = |avoid| {
        first_route(widgets, of(DEVICE_SPEAKER), afg_pcm, avoid)
            .or_else(|| first_route(widgets, of(DEVICE_LINE_OUT), afg_pcm, avoid))
    };
    let mut speaker = speaker_with(None);
    let mut headphone = first_route(widgets, of(DEVICE_HP_OUT), afg_pcm, None);
    if let (Some(spk), Some(hp)) = (&speaker, &headphone)
        && spk.dac == hp.dac
    {
        if let Some(other) = speaker_with(Some(hp.dac)) {
            speaker = Some(other);
        } else if let Some(other) = first_route(widgets, of(DEVICE_HP_OUT), afg_pcm, Some(spk.dac))
        {
            headphone = Some(other);
        }
    }
    if speaker.is_none() && headphone.is_none() {
        return Err(RouteError::NoDac);
    }
    let hp_detect = headphone
        .as_ref()
        .and_then(|r| widget(widgets, r.pin))
        .is_some_and(|w| w.pin_caps & PIN_CAP_PRESENCE != 0 && !pin_no_presence_detect(w.config));
    Ok(Routes {
        speaker,
        headphone,
        hp_detect,
    })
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
/// index, step)`, the step `atten_qdb` (0.25 dB units) below 0 dB (see
/// [`attenuated_step`]; 0 gives the 0 dB step). A widget's own amp caps
/// when it overrides them, the function group's otherwise.
pub fn route_amps(
    widgets: &[Widget],
    route: &Route,
    afg_amp_out: u32,
    afg_amp_in: u32,
    atten_qdb: u32,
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
        amps.push((d.nid, true, 0, attenuated_step(caps_of(d, true), atten_qdb)));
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
            amps.push((
                w.nid,
                false,
                index,
                attenuated_step(caps_of(w, false), atten_qdb),
            ));
        }
        if w.caps & wcap::OUT_AMP != 0 {
            amps.push((w.nid, true, 0, attenuated_step(caps_of(w, true), atten_qdb)));
        }
    }
    amps
}

/// The verbs that configure the route, muted, for `format` on stream
/// `tag` channel 0: power, selects, pin control, converter format and
/// stream, every amp muted at its step. EAPD is not here: it follows
/// START and STOP ([`eapd_verbs`]). `None` if any field can't be packed.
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
    v.push(verb12(
        cad,
        route.pin,
        verb::SET_PIN_CONTROL,
        pin_control(route),
    )?);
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

/// The pin control a route's pin plays with: OUT, plus HP for a
/// headphone pin.
pub const fn pin_control(route: &Route) -> u8 {
    if route.pin_device == DEVICE_HP_OUT {
        PIN_CONTROL_OUT | PIN_CONTROL_HP
    } else {
        PIN_CONTROL_OUT
    }
}

/// EAPD on (START) or off (STOP) on the route's pin, if the pin has one.
pub fn eapd_verbs(cad: u8, route: &Route, on: bool) -> Option<Vec<u32>> {
    if !route.pin_eapd {
        return Some(Vec::new());
    }
    let payload = if on { EAPD_ENABLE } else { 0 };
    Some(alloc::vec![verb12(
        cad,
        route.pin,
        verb::SET_EAPD,
        payload
    )?])
}

/// Take a route out of use when the other one takes over: its pin stops
/// driving (pin control 0), and its DAC leaves the stream when the next
/// route doesn't share it. Its amps were muted first by the caller.
pub fn deselect_verbs(cad: u8, route: &Route, next_dac: u8) -> Option<Vec<u32>> {
    let mut v = alloc::vec![verb12(cad, route.pin, verb::SET_PIN_CONTROL, 0)?];
    if route.dac != next_dac {
        v.push(verb12(cad, route.dac, verb::SET_CONVERTER_STREAM, 0)?);
    }
    Some(v)
}

/// One readback: send `word`, then `response & mask` must equal `value`.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Expect {
    pub word: u32,
    pub mask: u32,
    pub value: u32,
    pub nid: u8,
    pub what: &'static str,
}

/// The state a route was left in, for [`expectations`].
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Setting {
    pub muted: bool,
    pub eapd: bool,
    pub format: u16,
    pub tag: u8,
}

/// What a configured route reads back: power state D0 (actual state, bits
/// 7:4) where power is controllable, each selector's choice, the pin
/// control bits we set, the converter's format and stream, every amp's
/// mute and gain on both channels, and EAPD, as `set` says. "Answered" is
/// not "took"; these are the readbacks that tell them apart.
pub fn expectations(
    cad: u8,
    afg: u8,
    widgets: &[Widget],
    route: &Route,
    amps: &[(u8, bool, u8, u8)],
    set: Setting,
) -> Option<Vec<Expect>> {
    let Setting {
        muted,
        eapd,
        format,
        tag,
    } = set;
    let mut v = Vec::new();
    let power = |nid: u8| -> Option<Expect> {
        Some(Expect {
            word: verb12(cad, nid, verb::GET_POWER_STATE, 0)?,
            mask: 0xf0,
            value: (POWER_D0 as u32) << 4,
            nid,
            what: "power",
        })
    };
    v.push(power(afg)?);
    for nid in route.hops.iter().map(|h| h.nid).chain([route.dac]) {
        if widget(widgets, nid).is_some_and(|w| w.caps & wcap::POWER_CONTROL != 0) {
            v.push(power(nid)?);
        }
    }
    for hop in &route.hops {
        if hop.kind != WidgetType::Mixer && hop.inputs > 1 {
            v.push(Expect {
                word: verb12(cad, hop.nid, verb::GET_CONNECTION_SELECT, 0)?,
                mask: 0xff,
                value: hop.index as u32,
                nid: hop.nid,
                what: "select",
            });
        }
    }
    v.push(Expect {
        word: verb12(cad, route.pin, verb::GET_PIN_CONTROL, 0)?,
        mask: (PIN_CONTROL_OUT | PIN_CONTROL_HP) as u32,
        value: pin_control(route) as u32,
        nid: route.pin,
        what: "pin-control",
    });
    if route.pin_eapd {
        v.push(Expect {
            word: verb12(cad, route.pin, verb::GET_EAPD, 0)?,
            mask: EAPD_ENABLE as u32,
            value: if eapd { EAPD_ENABLE as u32 } else { 0 },
            nid: route.pin,
            what: "eapd",
        });
    }
    v.push(Expect {
        word: verb4(cad, route.dac, verb::GET_CONVERTER_FORMAT, 0)?,
        mask: 0xffff,
        value: format as u32,
        nid: route.dac,
        what: "format",
    });
    v.push(Expect {
        word: verb12(cad, route.dac, verb::GET_CONVERTER_STREAM, 0)?,
        mask: 0xff,
        value: (tag as u32) << 4,
        nid: route.dac,
        what: "stream",
    });
    for &(nid, out, index, gain) in amps {
        for left in [true, false] {
            let payload = if out { AMP_GET_OUTPUT } else { 0 }
                | if left { AMP_GET_LEFT } else { 0 }
                | (index as u16 & 0xf);
            v.push(Expect {
                word: verb4(cad, nid, verb::GET_AMP_GAIN_MUTE, payload)?,
                mask: 0xff,
                value: if muted { AMP_SET_MUTE as u32 } else { 0 } | gain as u32,
                nid,
                what: if left { "amp-left" } else { "amp-right" },
            });
        }
    }
    Some(v)
}

/// A headphone jack polled from the service thread: a change counts only
/// after two equal reads in a row.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Jack {
    present: bool,
    pending: Option<bool>,
}

impl Jack {
    pub const fn new(present: bool) -> Self {
        Self {
            present,
            pending: None,
        }
    }

    pub const fn present(&self) -> bool {
        self.present
    }

    /// Feed one read; `Some(new state)` when a change is confirmed.
    pub fn sample(&mut self, present: bool) -> Option<bool> {
        if present == self.present {
            self.pending = None;
            return None;
        }
        if self.pending == Some(present) {
            self.present = present;
            self.pending = None;
            return Some(present);
        }
        self.pending = Some(present);
        None
    }
}

/// Codec vendor ids of the Conexant CX20751/2 (the Lenovo 80E3's codec).
pub const CX20751_2: [u32; 2] = [0x14f1_510f, 0x14f1_5110];

/// The CX20751/2's expected shape: a fixed (internal) speaker pin and a
/// headphone jack pin with presence detect, each reaching a DAC. A
/// difference is reported, never refused: a BIOS pin-config variation must
/// not look like a dead codec.
pub fn cx20751_2_shape(widgets: &[Widget], routes: &Routes) -> Result<(), &'static str> {
    let Some(spk) = &routes.speaker else {
        return Err("no-speaker-route");
    };
    if spk.pin_device != DEVICE_SPEAKER {
        return Err("speaker-route-is-line-out");
    }
    if widget(widgets, spk.pin).map(|w| pin_connectivity(w.config)) != Some(CONNECTIVITY_FIXED) {
        return Err("speaker-pin-not-fixed");
    }
    let Some(hp) = &routes.headphone else {
        return Err("no-headphone-route");
    };
    if !matches!(
        widget(widgets, hp.pin).map(|w| pin_connectivity(w.config)),
        Some(CONNECTIVITY_JACK | CONNECTIVITY_BOTH)
    ) {
        return Err("headphone-pin-not-a-jack");
    }
    if !routes.hp_detect {
        return Err("headphone-no-presence-detect");
    }
    Ok(())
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

// --- route transitions (Janus, relay 557 F1, F2, F5) ---------------------------------------

/// The codec command path a transition runs over. `Err` means the command
/// transport failed (the driver has quarantined, or will), not that a
/// setting read back different.
pub trait CodecIo {
    fn verb(&mut self, word: u32) -> Result<u32, ()>;
}

/// Why a transition stopped. Every one leaves the caller to fail closed.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum RouteFail {
    /// A command got no answer: the transport is gone.
    Transport,
    /// A field didn't pack (a bad graph value).
    BadField,
    /// The old route's pin still drives after it was turned off, so the
    /// new route can't safely be opened (a shared DAC would feed both).
    OldPinStillDriving,
}

fn send_words(io: &mut impl CodecIo, words: Option<Vec<u32>>) -> Result<(), RouteFail> {
    for w in words.ok_or(RouteFail::BadField)? {
        io.verb(w).map_err(|()| RouteFail::Transport)?;
    }
    Ok(())
}

/// Send each readback; a transport failure is fatal, a value that differs is
/// a diagnostic, reported through `mismatch` and counted.
pub fn run_checks(
    io: &mut impl CodecIo,
    checks: &[Expect],
    mismatch: &mut impl FnMut(&Expect, u32),
) -> Result<u32, RouteFail> {
    let mut bad = 0;
    for e in checks {
        let got = io.verb(e.word).map_err(|()| RouteFail::Transport)?;
        if got & e.mask != e.value {
            bad += 1;
            mismatch(e, got & e.mask);
        }
    }
    Ok(bad)
}

/// Close a route: mute its amps, then EAPD off. Best effort: every word is
/// tried even after one fails. True only if every word was answered.
pub fn close_route(
    io: &mut impl CodecIo,
    cad: u8,
    route: &Route,
    amps: &[(u8, bool, u8, u8)],
) -> bool {
    let mut ok = true;
    let words = amp_verbs(cad, amps, true)
        .into_iter()
        .flatten()
        .chain(eapd_verbs(cad, route, false).into_iter().flatten());
    for w in words {
        ok &= io.verb(w).is_ok();
    }
    ok && amp_verbs(cad, amps, true).is_some() && eapd_verbs(cad, route, false).is_some()
}

/// Open a configured route for START: EAPD on, unmute, then the readbacks.
/// Any failure closes the route again (amps muted, EAPD off) before it
/// returns, so a failed START never leaves the amplifier on. `Ok` carries
/// the readback mismatches (diagnostics).
#[allow(clippy::too_many_arguments)]
pub fn start_route(
    io: &mut impl CodecIo,
    cad: u8,
    afg: u8,
    widgets: &[Widget],
    route: &Route,
    amps: &[(u8, bool, u8, u8)],
    set: Setting,
    mismatch: &mut impl FnMut(&Expect, u32),
) -> Result<u32, RouteFail> {
    let opened = send_words(io, eapd_verbs(cad, route, true))
        .and_then(|()| send_words(io, amp_verbs(cad, amps, false)))
        .and_then(|()| {
            let checks =
                expectations(cad, afg, widgets, route, amps, set).ok_or(RouteFail::BadField)?;
            run_checks(io, &checks, mismatch)
        });
    if opened.is_err() {
        close_route(io, cad, route, amps);
    }
    opened
}

/// Move playback from `from` to `to`, in three phases, each checked before
/// the next:
/// 1. close `from` (amps muted, EAPD off);
/// 2. take `from` out (pin control 0; its DAC off the stream unless shared)
///    and read its pin control back: it must be 0, or a shared DAC would
///    feed both outputs;
/// 3. configure `to` (muted) and, when the stream is running, open it.
///
/// On `Err` nothing is committed: the caller keeps `from` as the recorded
/// route (both are cleaned up by quarantine) and fails closed. A failure in
/// phase 3 closes `to` again first. `Ok` carries readback mismatches.
#[allow(clippy::too_many_arguments)]
pub fn switch_route(
    io: &mut impl CodecIo,
    cad: u8,
    afg: u8,
    widgets: &[Widget],
    from: (&Route, &[(u8, bool, u8, u8)]),
    to: (&Route, &[(u8, bool, u8, u8)]),
    format: u16,
    tag: u8,
    running: bool,
    mismatch: &mut impl FnMut(&Expect, u32),
) -> Result<u32, RouteFail> {
    let (old, old_amps) = from;
    let (new, new_amps) = to;
    if !close_route(io, cad, old, old_amps) {
        return Err(RouteFail::Transport);
    }
    if old.pin != new.pin {
        send_words(io, deselect_verbs(cad, old, new.dac))?;
        let word = verb12(cad, old.pin, verb::GET_PIN_CONTROL, 0).ok_or(RouteFail::BadField)?;
        let pin_ctl = io.verb(word).map_err(|()| RouteFail::Transport)?;
        if pin_ctl & (PIN_CONTROL_OUT | PIN_CONTROL_HP) as u32 != 0 {
            return Err(RouteFail::OldPinStillDriving);
        }
    }
    let setup = send_words(
        io,
        setup_verbs(cad, afg, widgets, new, new_amps, format, tag),
    );
    if let Err(e) = setup {
        close_route(io, cad, new, new_amps);
        return Err(e);
    }
    let set = Setting {
        muted: !running,
        eapd: running,
        format,
        tag,
    };
    if running {
        start_route(io, cad, afg, widgets, new, new_amps, set, mismatch)
    } else {
        let checks =
            expectations(cad, afg, widgets, new, new_amps, set).ok_or(RouteFail::BadField)?;
        run_checks(io, &checks, mismatch)
    }
}

// --- capture route (rung 3) ----------------------------------------------------------------

/// Pin capabilities: input capable (bit 5); VREF 80% supported (bit 12 of
/// the VREF field, bits 15:8).
pub const PIN_CAP_INPUT: u32 = 1 << 5;
pub const PIN_CAP_VREF_80: u32 = 1 << 12;
/// Pin control: input enable; VREF field (bits 2:0) value for 80%.
pub const PIN_CONTROL_IN: u8 = 0x20;
pub const PIN_CONTROL_VREF_80: u8 = 0x04;
/// Pin default-configuration device codes for capture.
pub const DEVICE_LINE_IN: u8 = 0x8;
pub const DEVICE_MIC_IN: u8 = 0xa;

/// The capture route: an ADC, the widgets between it and an input pin
/// (`hops[0]` is the ADC, each with the connection index it takes), and the
/// pin.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct CaptureRoute {
    pub adc: u8,
    pub hops: Vec<Hop>,
    pub pin: u8,
    pub pin_device: u8,
    /// The pin's control value: IN, plus VREF 80% when the pin offers it.
    pub pin_control: u8,
}

/// Whether `w` is an ADC that records 48 kHz, 16-bit.
fn adc_records(w: &Widget, afg_pcm: u32) -> bool {
    if w.kind() != WidgetType::AudioIn {
        return false;
    }
    let pcm = if w.caps & wcap::FORMAT_OVERRIDE != 0 {
        w.pcm
    } else {
        afg_pcm
    };
    pcm & PCM_16BIT != 0 && pcm & PCM_48KHZ != 0
}

/// A usable capture pin: input-capable, connected, a mic or line in.
fn capture_pin_rank(w: &Widget) -> Option<u8> {
    if w.kind() != WidgetType::Pin
        || w.pin_caps & PIN_CAP_INPUT == 0
        || pin_connectivity(w.config) == CONNECTIVITY_NONE
    {
        return None;
    }
    let fixed = pin_connectivity(w.config) == CONNECTIVITY_FIXED;
    match (pin_device(w.config), fixed) {
        (DEVICE_MIC_IN, true) => Some(0),
        (DEVICE_MIC_IN, false) => Some(1),
        (DEVICE_LINE_IN, _) => Some(2),
        _ => None,
    }
}

/// Depth-first from `nid` (the ADC or a widget behind it) toward an input
/// pin, in connection order; every reachable pin is offered to `found`
/// with the path taken.
fn capture_walk(
    widgets: &[Widget],
    nid: u8,
    depth: usize,
    path: &mut Vec<Hop>,
    found: &mut impl FnMut(&Widget, &[Hop]),
) {
    let Some(w) = widget(widgets, nid) else {
        return;
    };
    if w.kind() == WidgetType::Pin {
        found(w, path);
        return;
    }
    if depth + 1 >= MAX_DEPTH {
        return;
    }
    match w.kind() {
        WidgetType::AudioIn | WidgetType::Mixer | WidgetType::Selector => {}
        _ => return,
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
        capture_walk(widgets, next, depth + 1, path, found);
        path.pop();
    }
}

/// Choose the capture route: among every (ADC, input pin) pair reachable
/// within the depth limit, the best pin (an internal mic, then a jack mic,
/// then line in), then the lowest ADC, then the first path found. Generic:
/// no node numbers. `None` when no ADC reaches a usable pin.
pub fn find_capture_route(widgets: &[Widget], afg_pcm: u32) -> Option<CaptureRoute> {
    let mut best: Option<(u8, CaptureRoute)> = None;
    let mut adcs: Vec<&Widget> = widgets.iter().filter(|w| adc_records(w, afg_pcm)).collect();
    adcs.sort_by_key(|w| w.nid);
    for adc in adcs {
        let mut path = Vec::new();
        capture_walk(widgets, adc.nid, 0, &mut path, &mut |pin, hops| {
            let Some(rank) = capture_pin_rank(pin) else {
                return;
            };
            if best.as_ref().is_some_and(|(r, _)| *r <= rank) {
                return;
            }
            let vref = if pin.pin_caps & PIN_CAP_VREF_80 != 0 {
                PIN_CONTROL_VREF_80
            } else {
                0
            };
            best = Some((
                rank,
                CaptureRoute {
                    adc: adc.nid,
                    hops: hops.to_vec(),
                    pin: pin.nid,
                    pin_device: pin_device(pin.config),
                    pin_control: PIN_CONTROL_IN | vref,
                },
            ));
        });
    }
    best.map(|(_, r)| r)
}

/// The capture amps opened at START and closed at STOP: `(nid, output,
/// index, step)`, each at its 0 dB step (no boost): every hop's input amp
/// at the connection it takes (an ADC's or mixer's amp is per input), and
/// the pin's input amp.
pub fn capture_amps(
    widgets: &[Widget],
    route: &CaptureRoute,
    afg_amp_in: u32,
) -> Vec<(u8, bool, u8, u8)> {
    let caps_in = |w: &Widget| {
        if w.caps & wcap::AMP_OVERRIDE != 0 {
            w.amp_in
        } else {
            afg_amp_in
        }
    };
    let mut amps = Vec::new();
    for hop in &route.hops {
        if let Some(w) = widget(widgets, hop.nid)
            && w.caps & wcap::IN_AMP != 0
        {
            let index = if hop.kind == WidgetType::Selector {
                0
            } else {
                hop.index
            };
            amps.push((w.nid, false, index, attenuated_step(caps_in(w), 0)));
        }
    }
    if let Some(p) = widget(widgets, route.pin)
        && p.caps & wcap::IN_AMP != 0
    {
        amps.push((p.nid, false, 0, attenuated_step(caps_in(p), 0)));
    }
    amps
}

/// The verbs that configure the capture route, muted, for `format` on
/// stream `tag`: power, selects, pin control (IN, VREF), every amp muted,
/// the ADC's format and stream.
pub fn capture_setup_verbs(
    cad: u8,
    afg: u8,
    widgets: &[Widget],
    route: &CaptureRoute,
    amps: &[(u8, bool, u8, u8)],
    format: u16,
    tag: u8,
) -> Option<Vec<u32>> {
    if tag == 0 || tag > 15 {
        return None;
    }
    let mut v = Vec::new();
    v.push(verb12(cad, afg, verb::SET_POWER_STATE, POWER_D0)?);
    for nid in route.hops.iter().map(|h| h.nid).chain([route.pin]) {
        if widget(widgets, nid).is_some_and(|w| w.caps & wcap::POWER_CONTROL != 0) {
            v.push(verb12(cad, nid, verb::SET_POWER_STATE, POWER_D0)?);
        }
    }
    for hop in &route.hops {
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
    v.push(verb12(
        cad,
        route.pin,
        verb::SET_PIN_CONTROL,
        route.pin_control,
    )?);
    v.push(verb4(cad, route.adc, verb::SET_CONVERTER_FORMAT, format)?);
    v.push(verb12(
        cad,
        route.adc,
        verb::SET_CONVERTER_STREAM,
        tag << 4,
    )?);
    Some(v)
}

/// Take the capture route out at teardown: amps muted, the pin's input off,
/// the ADC off the stream.
pub fn capture_release_verbs(
    cad: u8,
    route: &CaptureRoute,
    amps: &[(u8, bool, u8, u8)],
) -> Option<Vec<u32>> {
    let mut v = amp_verbs(cad, amps, true)?;
    v.push(verb12(cad, route.pin, verb::SET_PIN_CONTROL, 0)?);
    v.push(verb12(cad, route.adc, verb::SET_CONVERTER_STREAM, 0)?);
    Some(v)
}
