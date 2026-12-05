// SPDX-License-Identifier: MPL-2.0
//! Rung 1B codec route: graph decoding, route choice and the configuration
//! verbs, against hand-built graphs and hand-laid verb words (bit positions
//! from the HDA specification 1.0a / FreeBSD `hda_reg.h`, not from the
//! builders under test).

use super::codec_logic::*;

const DAC_CAPS: u32 = 0x0000_001d; // AudioOut, format+amp override, out amp, stereo
const PIN_CAPS_WIDGET: u32 = 0x0040_0101; // Pin, connection list, stereo
const SELECTOR_CAPS: u32 = 0x0030_0101;
const MIXER_CAPS: u32 = 0x0020_010b; // Mixer, conn list, amp override, in amp, stereo
const PCM_16_48: u32 = 0x0002_0060;
/// Mute-capable, step size 3, 0x4a steps, 0 dB at step 0x4a.
const AMP_CAPS: u32 = 0x8003_4a4a;
/// Line out on a jack (connectivity 0), green.
const CONFIG_LINE_OUT: u32 = 0x0000_4010;
const CONFIG_SPEAKER_FIXED: u32 = 0x9010_0110; // connectivity 2 (fixed), device 1
const CONFIG_HP_JACK: u32 = 0x0021_4020; // connectivity 0, device 2
const CONFIG_SPEAKER_NONE: u32 = 0x4010_0000; // connectivity 1: nothing attached

/// R1B's single-route choice, as R2A's routes give it with no headphones
/// plugged in.
fn find_route(widgets: &[Widget], afg_pcm: u32) -> Result<Route, RouteError> {
    find_routes(widgets, afg_pcm).map(|r| r.active(false).1.clone())
}

fn w(nid: u8, caps: u32) -> Widget {
    Widget {
        nid,
        caps,
        pin_caps: 0,
        config: 0,
        pcm: 0,
        amp_out: 0,
        amp_in: 0,
        conn: Vec::new(),
    }
}

/// The emulated `hda-duplex`: function group 1, DAC 2, line-out pin 3
/// connected to the DAC, ADC 4, line-in pin 5.
fn duplex() -> Vec<Widget> {
    let mut dac = w(2, DAC_CAPS);
    dac.pcm = PCM_16_48;
    dac.amp_out = AMP_CAPS;
    let mut out = w(3, PIN_CAPS_WIDGET);
    out.pin_caps = PIN_CAP_OUTPUT;
    out.config = CONFIG_LINE_OUT;
    out.conn = vec![2];
    let mut adc = w(4, 0x0010_011b);
    adc.conn = vec![5];
    let mut inp = w(5, 0x0040_0001);
    inp.pin_caps = 1 << 5; // input capable only
    inp.config = 0x0080_4020;
    vec![dac, out, adc, inp]
}

#[test]
fn the_duplex_route_is_pin_3_from_dac_2() {
    let r = find_route(&duplex(), 0).unwrap();
    assert_eq!(r.pin, 3);
    assert_eq!(r.dac, 2);
    assert_eq!(
        r.hops,
        [Hop {
            nid: 3,
            kind: WidgetType::Pin,
            index: 0,
            inputs: 1
        }]
    );
    assert!(!r.pin_eapd);
}

#[test]
fn the_duplex_setup_verbs_are_the_hand_laid_words() {
    let g = duplex();
    let r = find_route(&g, 0).unwrap();
    let amps = route_amps(&g, &r, 0, 0, 0);
    assert_eq!(amps, [(2, true, 0, 0x4a)]);
    let v = setup_verbs(0, 1, &g, &r, &amps, 0x0011, 1).unwrap();
    assert_eq!(
        v,
        [
            0x0017_0500, // AFG 1 SetPowerState D0
            0x0023_b0ca, // DAC 2 output amp, both, muted, gain 0x4a
            0x0037_0740, // pin 3 SetPinControl OUT
            0x0022_0011, // DAC 2 SetConverterFormat 48 kHz S16 stereo
            0x0027_0610, // DAC 2 SetConverterStream tag 1 channel 0
        ]
    );
    assert_eq!(amp_verbs(0, &amps, false).unwrap(), [0x0023_b04a]);
    assert_eq!(amp_verbs(0, &amps, true).unwrap(), [0x0023_b0ca]);
    assert_eq!(release_verbs(0, &r).unwrap(), [0x0027_0600]);
}

#[test]
fn the_design_oracles_for_dac_0x11_match() {
    // Design §1.2: DAC 0x11 SetFormat word 01120011, SetStream 01170610.
    let mut dac = w(0x11, DAC_CAPS);
    dac.pcm = PCM_16_48;
    let mut pin = w(0x17, PIN_CAPS_WIDGET);
    pin.pin_caps = PIN_CAP_OUTPUT;
    pin.config = CONFIG_SPEAKER_FIXED;
    pin.conn = vec![0x11];
    let g = vec![dac, pin];
    let r = find_route(&g, 0).unwrap();
    let v = setup_verbs(0, 1, &g, &r, &[], 0x0011, 1).unwrap();
    assert!(v.contains(&0x0112_0011));
    assert!(v.contains(&0x0117_0610));
    // The corresponding CORB bytes.
    assert_eq!(0x0112_0011u32.to_le_bytes(), [0x11, 0x00, 0x12, 0x01]);
    assert_eq!(0x0117_0610u32.to_le_bytes(), [0x10, 0x06, 0x17, 0x01]);
}

/// A laptop-like graph: speaker pin 0x17 <- mixer 0x21 <- selector 0x20
/// <- DACs 0x10/0x11; headphone pin 0x16 <- selector 0x20; a speaker pin
/// 0x18 with nothing attached; line-in pin 0x19 into the mixer.
fn laptop() -> Vec<Widget> {
    let mut d10 = w(0x10, DAC_CAPS | wcap::POWER_CONTROL);
    d10.pcm = PCM_16_48;
    d10.amp_out = AMP_CAPS;
    let mut d11 = w(0x11, DAC_CAPS);
    d11.pcm = PCM_16_48;
    let mut sel = w(0x20, SELECTOR_CAPS | wcap::POWER_CONTROL);
    sel.conn = vec![0x10, 0x11];
    let mut mix = w(0x21, MIXER_CAPS);
    mix.amp_in = 0x8005_2717; // 0 dB at step 0x17
    mix.conn = vec![0x19, 0x20];
    let mut spk = w(0x17, PIN_CAPS_WIDGET);
    spk.pin_caps = PIN_CAP_OUTPUT | PIN_CAP_EAPD;
    spk.config = CONFIG_SPEAKER_FIXED;
    spk.conn = vec![0x21];
    let mut hp = w(0x16, PIN_CAPS_WIDGET);
    hp.pin_caps = PIN_CAP_OUTPUT;
    hp.config = CONFIG_HP_JACK;
    hp.conn = vec![0x20];
    let mut dead = w(0x18, PIN_CAPS_WIDGET);
    dead.pin_caps = PIN_CAP_OUTPUT;
    dead.config = CONFIG_SPEAKER_NONE;
    dead.conn = vec![0x10];
    let mut line_in = w(0x19, 0x0040_0001);
    line_in.pin_caps = 1 << 5;
    line_in.config = 0x0080_4030;
    vec![d10, d11, sel, mix, spk, hp, dead, line_in]
}

#[test]
fn the_speaker_is_preferred_and_resolved_through_mixer_and_selector() {
    let g = laptop();
    let r = find_route(&g, 0).unwrap();
    assert_eq!(r.pin, 0x17);
    assert_eq!(r.dac, 0x10);
    assert!(r.pin_eapd);
    assert_eq!(
        r.hops
            .iter()
            .map(|h| (h.nid, h.index, h.inputs))
            .collect::<Vec<_>>(),
        [(0x17, 0, 1), (0x21, 1, 2), (0x20, 0, 2)]
    );
    let amps = route_amps(&g, &r, 0, 0, 0);
    assert_eq!(amps, [(0x10, true, 0, 0x4a), (0x21, false, 1, 0x17)]);
    let v = setup_verbs(0, 1, &g, &r, &amps, 0x0011, 1).unwrap();
    assert_eq!(
        v,
        [
            0x0017_0500, // AFG D0
            0x0207_0500, // selector 0x20 D0 (power control)
            0x0107_0500, // DAC 0x10 D0 (power control)
            0x0207_0100, // selector 0x20 select index 0 (mixer: no select)
            0x0103_b0ca, // DAC 0x10 out amp muted at 0x4a
            0x0213_7197, // mixer 0x21 in amp index 1 muted at 0x17
            0x0177_0740, // speaker pin OUT (EAPD follows START/STOP, rung 2A)
            0x0102_0011, // DAC 0x10 format
            0x0107_0610, // DAC 0x10 stream tag 1
        ]
    );
}

#[test]
fn a_headphone_pin_gets_the_hp_bit_and_unattached_pins_are_skipped() {
    let mut g = laptop();
    g.retain(|w| w.nid != 0x17);
    let r = find_route(&g, 0).unwrap();
    assert_eq!(r.pin, 0x16);
    let v = setup_verbs(0, 1, &g, &r, &[], 0x0011, 1).unwrap();
    assert!(v.contains(&0x0167_07c0));
    // Only the unattached speaker left: no route.
    g.retain(|w| w.nid != 0x16);
    assert_eq!(find_route(&g, 0), Err(RouteError::NoOutputPin));
}

#[test]
fn a_dac_without_48k_16_bit_is_not_chosen() {
    let mut g = duplex();
    g[0].pcm = 0x0002_0020; // 16-bit, 44.1 kHz only
    assert_eq!(find_route(&g, 0), Err(RouteError::NoDac));
    // Without its own format override, the function group's PCM decides.
    g[0].caps &= !wcap::FORMAT_OVERRIDE;
    assert_eq!(find_route(&g, PCM_16_48).unwrap().dac, 2);
}

#[test]
fn a_cycle_or_a_long_chain_ends_without_a_route() {
    let mut a = w(0x20, SELECTOR_CAPS);
    a.conn = vec![0x21];
    let mut b = w(0x21, SELECTOR_CAPS);
    b.conn = vec![0x20];
    let mut pin = w(0x17, PIN_CAPS_WIDGET);
    pin.pin_caps = PIN_CAP_OUTPUT;
    pin.config = CONFIG_SPEAKER_FIXED;
    pin.conn = vec![0x20];
    assert_eq!(find_route(&[a, b, pin], 0), Err(RouteError::NoDac));
    // pin -> s1 -> s2 -> s3 -> DAC is one hop too deep.
    let mut s1 = w(0x20, SELECTOR_CAPS);
    s1.conn = vec![0x21];
    let mut s2 = w(0x21, SELECTOR_CAPS);
    s2.conn = vec![0x22];
    let mut s3 = w(0x22, SELECTOR_CAPS);
    s3.conn = vec![0x10];
    let mut dac = w(0x10, DAC_CAPS);
    dac.pcm = PCM_16_48;
    let mut pin = w(0x17, PIN_CAPS_WIDGET);
    pin.pin_caps = PIN_CAP_OUTPUT;
    pin.config = CONFIG_SPEAKER_FIXED;
    pin.conn = vec![0x20];
    assert_eq!(
        find_route(&[s1, s2, s3, dac, pin], 0),
        Err(RouteError::NoDac)
    );
}

#[test]
fn connection_lists_expand_short_form_and_ranges() {
    // Three entries: 0x02, 0x05, range to 0x08 (0x88).
    assert_eq!(
        expand_conn_list(3, &[0x0088_0502]),
        Ok(vec![0x02, 0x05, 0x06, 0x07, 0x08])
    );
    // Five entries over two responses.
    assert_eq!(
        expand_conn_list(5, &[0x1413_1211, 0x0000_0015]),
        Ok(vec![0x11, 0x12, 0x13, 0x14, 0x15])
    );
    assert_eq!(expand_conn_list(0x81, &[0x0002]), Err(ConnError::LongForm));
    assert_eq!(
        expand_conn_list(1, &[0x0000_0082]),
        Err(ConnError::BadRange)
    );
    assert_eq!(
        expand_conn_list(2, &[0x0000_8205]),
        Err(ConnError::BadRange)
    );
    assert_eq!(expand_conn_list(1, &[0]), Err(ConnError::BadNid));
    assert_eq!(expand_conn_list(5, &[0x1413_1211]), Err(ConnError::TooLong));
    assert_eq!(expand_conn_list(33, &[0; 9]), Err(ConnError::TooLong));
    // A range that would pass the limit.
    assert_eq!(
        expand_conn_list(2, &[0x0000_ff01]),
        Err(ConnError::BadRange)
    );
}

#[test]
fn amp_payload_bits_are_the_specification_s() {
    assert_eq!(amp_payload(true, 0, false, 0x4a), 0xb04a);
    assert_eq!(amp_payload(true, 0, true, 0x4a), 0xb0ca);
    assert_eq!(amp_payload(false, 1, true, 0x17), 0x7197);
    // Gain is 7 bits; index is 4.
    assert_eq!(amp_payload(true, 0x1f, false, 0xff), 0xbf7f);
    assert_eq!(amp_zero_db_step(AMP_CAPS), 0x4a);
}

// --- rung 2A: the Lenovo 80E3's CX20751/2 shape ------------------------------------------------

const CONFIG_HP_JACK_DETECT: u32 = 0x0221_4020; // jack, HP, misc 0 (detect allowed)
const CONFIG_HP_JACK_NO_DETECT: u32 = 0x0221_4120; // misc bit 0: jack detect override

/// **SHAPE-ONLY FIXTURE (PM decision B, 2026-12-05). Not the board's bytes.**
/// The CX20751/2 shape from research §1 (an ALSA dump of an 80E3): speaker
/// pin 0x17 (fixed) and headphone pin 0x16 (jack, presence detect), DACs
/// 0x10 and 0x11, mic pins 0x19/0x1a into ADCs 0x13/0x14. The caps and
/// configs below are the HDA specification's encodings of that shape; the
/// raw dump couldn't be fetched (Launchpad is refused here and at the PM).
/// The gate that supplies the real graph is the first Lenovo boot's
/// `audio-hda: w ...` inventory lines, recorded in the R2 run before any
/// route is called proven. If the raw attachment is fetched later, its
/// SHA-256 must match design §8 [H] before this fixture is made exact, and
/// only codec node caps and config bytes are copied (nothing that
/// identifies a machine).
fn cx20751() -> Vec<Widget> {
    let mut d10 = w(0x10, DAC_CAPS | wcap::POWER_CONTROL);
    d10.pcm = PCM_16_48;
    d10.amp_out = AMP_CAPS;
    let mut d11 = w(0x11, DAC_CAPS | wcap::POWER_CONTROL);
    d11.pcm = PCM_16_48;
    d11.amp_out = AMP_CAPS;
    let mut hp = w(0x16, PIN_CAPS_WIDGET);
    hp.pin_caps = PIN_CAP_OUTPUT | PIN_CAP_PRESENCE | PIN_CAP_EAPD;
    hp.config = CONFIG_HP_JACK_DETECT;
    hp.conn = vec![0x10, 0x11];
    let mut spk = w(0x17, PIN_CAPS_WIDGET);
    spk.pin_caps = PIN_CAP_OUTPUT | PIN_CAP_EAPD;
    spk.config = CONFIG_SPEAKER_FIXED;
    // Research §1's one known edge: the speaker plays from converter 0x11
    // (Janus, relay 557 F4). The headphone's inputs aren't known; it is
    // given both DACs, so the default shape has separate DACs.
    spk.conn = vec![0x11];
    let mut ext_mic = w(0x19, 0x0040_0001);
    ext_mic.pin_caps = 1 << 5;
    ext_mic.config = 0x02a1_4030;
    let mut int_mic = w(0x1a, 0x0040_0001);
    int_mic.pin_caps = 1 << 5;
    int_mic.config = 0x90a7_0140;
    let mut adc13 = w(0x13, 0x0010_011b);
    adc13.conn = vec![0x19, 0x1a];
    let mut adc14 = w(0x14, 0x0010_011b);
    adc14.conn = vec![0x19, 0x1a];
    vec![d10, d11, adc13, adc14, hp, spk, ext_mic, int_mic]
}

#[test]
fn the_cx20751_shape_gives_a_speaker_and_a_detecting_headphone_route() {
    let g = cx20751();
    let r = find_routes(&g, 0).unwrap();
    let spk = r.speaker.as_ref().unwrap();
    let hp = r.headphone.as_ref().unwrap();
    assert_eq!(
        (spk.pin, spk.dac, spk.pin_device),
        (0x17, 0x11, DEVICE_SPEAKER)
    );
    assert_eq!((hp.pin, hp.dac, hp.pin_device), (0x16, 0x10, DEVICE_HP_OUT));
    assert!(r.hp_detect);
    assert_eq!(cx20751_2_shape(&g, &r), Ok(()));
    assert_eq!(r.active(false).0, Output::Speaker);
    assert_eq!(r.active(true).0, Output::Headphone);
    // The headphone pin has two inputs, so it selects (index 0, DAC 0x10);
    // the speaker pin has one and doesn't.
    let v = setup_verbs(0, 1, &g, hp, &[], 0x0011, 1).unwrap();
    assert!(v.contains(&0x0167_0100)); // pin 0x16 select index 0
    assert!(v.contains(&0x0167_07c0)); // pin 0x16 OUT|HP
}

#[test]
fn shape_differences_are_named() {
    let base = cx20751();
    let check = |g: &Vec<Widget>| find_routes(g, 0).map(|r| cx20751_2_shape(g, &r));
    let mut g = base.clone();
    g.iter_mut().find(|w| w.nid == 0x17).unwrap().config = CONFIG_SPEAKER_NONE;
    assert_eq!(check(&g), Ok(Err("no-speaker-route")));
    let mut g = base.clone();
    g.iter_mut().find(|w| w.nid == 0x17).unwrap().config = 0x0110_0110; // jack speaker
    assert_eq!(check(&g), Ok(Err("speaker-pin-not-fixed")));
    let mut g = base.clone();
    g.iter_mut().find(|w| w.nid == 0x16).unwrap().config = CONFIG_HP_JACK_NO_DETECT;
    assert_eq!(check(&g), Ok(Err("headphone-no-presence-detect")));
    let mut g = base.clone();
    g.iter_mut().find(|w| w.nid == 0x16).unwrap().pin_caps &= !PIN_CAP_PRESENCE;
    assert_eq!(check(&g), Ok(Err("headphone-no-presence-detect")));
    let mut g = base.clone();
    g.retain(|w| w.nid != 0x16);
    assert_eq!(check(&g), Ok(Err("no-headphone-route")));
    // The emulated duplex: line out only, so not the CX shape, but a route.
    let d = duplex();
    assert_eq!(check(&d), Ok(Err("speaker-route-is-line-out")));
}

#[test]
fn without_detect_the_speaker_plays_even_with_headphones_reported() {
    let mut g = cx20751();
    g.iter_mut().find(|w| w.nid == 0x16).unwrap().config = CONFIG_HP_JACK_NO_DETECT;
    let r = find_routes(&g, 0).unwrap();
    assert!(!r.hp_detect);
    assert_eq!(r.active(true).0, Output::Speaker);
    // Headphones only: they play whatever the sense says.
    g.retain(|w| w.nid != 0x17);
    let r = find_routes(&g, 0).unwrap();
    assert_eq!(r.active(false).0, Output::Headphone);
}

#[test]
fn an_hdmi_only_codec_has_no_route() {
    // A digital-out pin (device 0x5, "Digital other out") to a DAC.
    let mut dac = w(0x02, DAC_CAPS);
    dac.pcm = PCM_16_48;
    let mut pin = w(0x03, PIN_CAPS_WIDGET);
    pin.pin_caps = PIN_CAP_OUTPUT;
    pin.config = 0x1856_0010;
    pin.conn = vec![0x02];
    assert_eq!(find_routes(&[dac, pin], 0), Err(RouteError::NoOutputPin));
}

#[test]
fn separate_dacs_leave_the_stream_on_deselect_and_a_shared_one_does_not() {
    // The default shape: speaker on DAC 0x11, headphone on DAC 0x10.
    let r = find_routes(&cx20751(), 0).unwrap();
    let spk = r.speaker.as_ref().unwrap();
    let hp = r.headphone.as_ref().unwrap();
    assert_eq!((spk.dac, hp.dac), (0x11, 0x10));
    // Speaker out: pin 0x17 control 0, DAC 0x11 off the stream.
    assert_eq!(
        deselect_verbs(0, spk, hp.dac).unwrap(),
        [0x0177_0700, 0x0117_0600]
    );
    // Shared: the headphone also plays from 0x11, which stays on.
    let mut g = cx20751();
    g.iter_mut().find(|w| w.nid == 0x16).unwrap().conn = vec![0x11];
    let r = find_routes(&g, 0).unwrap();
    assert_eq!(r.headphone.as_ref().unwrap().dac, 0x11);
    let spk = r.speaker.as_ref().unwrap();
    assert_eq!(deselect_verbs(0, spk, 0x11).unwrap(), [0x0177_0700]);
}

#[test]
fn eapd_follows_start_and_stop_only_where_the_pin_has_it() {
    let r = find_routes(&cx20751(), 0).unwrap();
    let spk = r.speaker.as_ref().unwrap();
    assert_eq!(eapd_verbs(0, spk, true).unwrap(), [0x0177_0c02]);
    assert_eq!(eapd_verbs(0, spk, false).unwrap(), [0x0177_0c00]);
    let d = find_route(&duplex(), 0).unwrap();
    assert!(eapd_verbs(0, &d, true).unwrap().is_empty());
}

#[test]
fn attenuation_is_counted_in_the_amp_s_own_steps() {
    // Step size field 3: 1 dB steps; 0 dB at 0x4a; 0x4a steps.
    assert_eq!(attenuated_step(AMP_CAPS, 0), 0x4a);
    assert_eq!(attenuated_step(AMP_CAPS, START_ATTENUATION_QDB), 0x4a - 20);
    // Step size field 0x27: 10 dB steps, 0 dB at 3, 4 steps: 20 dB is two
    // steps down.
    let coarse = (0x27 << 16) | (4 << 8) | 3;
    assert_eq!(amp_step_quarter_db(coarse), 40);
    assert_eq!(attenuated_step(coarse, START_ATTENUATION_QDB), 1);
    // Rounded to the nearest step: 0.75 dB steps (field 2), 20 dB = 26.67
    // steps, so 27 down.
    let fine = (2 << 16) | (0x7f << 8) | 0x40;
    assert_eq!(attenuated_step(fine, START_ATTENUATION_QDB), 0x40 - 27);
    // Not enough range below 0 dB: the lowest step.
    let short = (3 << 16) | (0x10 << 8) | 0x08;
    assert_eq!(attenuated_step(short, START_ATTENUATION_QDB), 0);
    // 0 dB outside the range (offset above the highest step): the lowest
    // step, as the plan says (Janus F6's input).
    let high = (3 << 16) | (0x10 << 8) | 0x40;
    assert_eq!(attenuated_step(high, START_ATTENUATION_QDB), 0);
    assert_eq!(attenuated_step(high, 0), 0);
    // 0.25 dB steps (field 0), 0 dB at 100 of 127: 80 steps down.
    let quarter = (0x7f << 8) | 100;
    assert_eq!(attenuated_step(quarter, START_ATTENUATION_QDB), 20);
    // A fixed-gain amp (no steps).
    assert_eq!(attenuated_step(0x8000_0000, START_ATTENUATION_QDB), 0);
    // Through the route: the speaker's DAC 0x11 out amp 20 steps down.
    let g = cx20751();
    let r = find_routes(&g, 0).unwrap();
    let amps = route_amps(&g, r.speaker.as_ref().unwrap(), 0, 0, START_ATTENUATION_QDB);
    assert_eq!(amps, [(0x11, true, 0, 0x4a - 20)]);
}

#[test]
fn readback_expectations_are_the_hand_laid_get_words() {
    let g = cx20751();
    let r = find_routes(&g, 0).unwrap();
    let spk = r.speaker.as_ref().unwrap();
    let amps = [(0x11u8, true, 0u8, 0x36u8)];
    let e = expectations(
        0,
        1,
        &g,
        spk,
        &amps,
        Setting {
            muted: false,
            eapd: true,
            format: 0x0011,
            tag: 1,
        },
    )
    .unwrap();
    let words: Vec<(u32, u32, u32, &str)> = e
        .iter()
        .map(|x| (x.word, x.mask, x.value, x.what))
        .collect();
    assert_eq!(
        words,
        [
            (0x001f_0500, 0xf0, 0x00, "power"),       // AFG 1 GetPowerState
            (0x011f_0500, 0xf0, 0x00, "power"),       // DAC 0x11 GetPowerState
            (0x017f_0700, 0xc0, 0x40, "pin-control"), // pin 0x17 GetPinControl
            (0x017f_0c00, 0x02, 0x02, "eapd"),        // pin 0x17 GetEAPD
            (0x011a_0000, 0xffff, 0x11, "format"),    // DAC 0x11 GetConverterFormat
            (0x011f_0600, 0xff, 0x10, "stream"),      // DAC 0x11 GetConverterStream
            (0x011b_a000, 0xff, 0x36, "amp-left"),    // out, left, index 0
            (0x011b_8000, 0xff, 0x36, "amp-right"),   // out, right, index 0
        ]
    );
    // Muted, EAPD off.
    let e = expectations(
        0,
        1,
        &g,
        spk,
        &amps,
        Setting {
            muted: true,
            eapd: false,
            format: 0x0011,
            tag: 1,
        },
    )
    .unwrap();
    assert!(e.iter().any(|x| x.what == "amp-left" && x.value == 0xb6));
    assert!(e.iter().any(|x| x.what == "eapd" && x.value == 0));
    // An input amp on a mixer reads with its index and no output bit.
    let l = laptop();
    let r = find_route(&l, 0).unwrap();
    let a = route_amps(&l, &r, 0, 0, 0);
    let e = expectations(
        0,
        1,
        &l,
        &r,
        &a,
        Setting {
            muted: true,
            eapd: false,
            format: 0x0011,
            tag: 1,
        },
    )
    .unwrap();
    assert!(e.iter().any(|x| x.word == 0x021b_2001 && x.value == 0x97));
}

#[test]
fn the_jack_changes_after_two_equal_reads() {
    let mut j = Jack::new(false);
    assert_eq!(j.sample(true), None);
    assert_eq!(j.sample(false), None); // a glitch resets
    assert_eq!(j.sample(true), None);
    assert_eq!(j.sample(true), Some(true));
    assert!(j.present());
    assert_eq!(j.sample(true), None);
    assert_eq!(j.sample(false), None);
    assert_eq!(j.sample(false), Some(false));
}

// --- route transitions under failure (Janus, relay 557 F1, F2, F5) -------------------------

/// A codec that keeps the state the SET verbs write and answers the GETs
/// from it. It can fail the n-th command (no answer: the transport is
/// gone) and can ignore pin-control writes to one pin (answered, not
/// taken).
#[derive(Default)]
struct Mock {
    log: Vec<u32>,
    fail_at: Option<usize>,
    ignore_pin_ctl: Option<u8>,
    pin_ctl: std::collections::HashMap<u8, u32>,
    eapd: std::collections::HashMap<u8, u32>,
    amp: std::collections::HashMap<(u8, bool, bool, u8), u32>,
    stream: std::collections::HashMap<u8, u32>,
    format: std::collections::HashMap<u8, u32>,
    select: std::collections::HashMap<u8, u32>,
}

impl CodecIo for Mock {
    fn verb(&mut self, word: u32) -> Result<u32, ()> {
        let n = self.log.len();
        self.log.push(word);
        if self.fail_at.is_some_and(|f| n >= f) {
            return Err(());
        }
        let nid = ((word >> 20) & 0x7f) as u8;
        if (word >> 16) & 0xf != 0xf && (word >> 16) & 0xf != 0x7 {
            // A 4-bit verb (16-bit payload).
            let verb = (word >> 16) & 0xf;
            let p = word & 0xffff;
            match verb {
                0x2 => {
                    self.format.insert(nid, p);
                }
                0x3 => {
                    let idx = (p >> 8) as u8 & 0xf;
                    for left in [true, false] {
                        if p & if left { 0x2000 } else { 0x1000 } != 0 {
                            self.amp.insert((nid, p & 0x8000 != 0, left, idx), p & 0xff);
                        }
                    }
                }
                0xa => return Ok(*self.format.get(&nid).unwrap_or(&0)),
                0xb => {
                    let key = (nid, p & 0x8000 != 0, p & 0x2000 != 0, p as u8 & 0xf);
                    return Ok(*self.amp.get(&key).unwrap_or(&0x80));
                }
                _ => {}
            }
            return Ok(0);
        }
        let verb = (word >> 8) & 0xfff;
        let p = word & 0xff;
        match verb {
            0x701 => {
                self.select.insert(nid, p);
            }
            0x706 => {
                self.stream.insert(nid, p);
            }
            0x707 if self.ignore_pin_ctl != Some(nid) => {
                self.pin_ctl.insert(nid, p);
            }
            0x70c => {
                self.eapd.insert(nid, p);
            }
            0xf01 => return Ok(*self.select.get(&nid).unwrap_or(&0)),
            0xf05 => return Ok(0),
            0xf06 => return Ok(*self.stream.get(&nid).unwrap_or(&0)),
            0xf07 => return Ok(*self.pin_ctl.get(&nid).unwrap_or(&0)),
            0xf0c => return Ok(*self.eapd.get(&nid).unwrap_or(&0)),
            _ => {}
        }
        Ok(0)
    }
}

type Amps = Vec<(u8, bool, u8, u8)>;

/// The CX shape's graph, then its speaker and headphone routes with amps.
fn cx_routes() -> (Vec<Widget>, Route, Amps, Route, Amps) {
    let g = cx20751();
    let r = find_routes(&g, 0).unwrap();
    let spk = r.speaker.clone().unwrap();
    let hp = r.headphone.clone().unwrap();
    let spk_amps = route_amps(&g, &spk, 0, 0, START_ATTENUATION_QDB);
    let hp_amps = route_amps(&g, &hp, 0, 0, START_ATTENUATION_QDB);
    (g, spk, spk_amps, hp, hp_amps)
}

const RUNNING: Setting = Setting {
    muted: false,
    eapd: true,
    format: 0x0011,
    tag: 1,
};

fn nothing(_: &Expect, _: u32) {}

/// Configure `route` (muted) the way discovery does.
fn setup(io: &mut Mock, g: &[Widget], route: &Route, amps: &[(u8, bool, u8, u8)]) {
    for w in setup_verbs(0, 1, g, route, amps, 0x0011, 1).unwrap() {
        io.verb(w).unwrap();
    }
}

#[test]
fn a_start_that_fails_after_eapd_on_turns_it_off_again() {
    // F2: EAPD on is answered; the unmute after it gets no answer. The
    // route is closed again: the speaker's EAPD-off word is sent.
    let (g, spk, amps, _, _) = cx_routes();
    let mut io = Mock {
        fail_at: Some(1),
        ..Default::default()
    };
    let r = start_route(&mut io, 0, 1, &g, &spk, &amps, RUNNING, &mut nothing);
    assert_eq!(r, Err(RouteFail::Transport));
    assert_eq!(io.log[0], 0x0177_0c02); // EAPD on
    assert!(io.log[1..].contains(&0x0177_0c00)); // EAPD off tried after
    // With a codec that answers, the off is taken.
    let mut io = Mock::default();
    setup(&mut io, &g, &spk, &amps);
    assert_eq!(
        start_route(&mut io, 0, 1, &g, &spk, &amps, RUNNING, &mut nothing),
        Ok(0)
    );
    assert_eq!(io.eapd.get(&0x17), Some(&0x02));
    assert!(close_route(&mut io, 0, &spk, &amps));
    assert_eq!(io.eapd.get(&0x17), Some(&0x00));
}

#[test]
fn a_readback_without_an_answer_fails_the_start_and_a_wrong_value_only_counts() {
    // F1: the transport failing during the readbacks is fatal (the driver
    // then never writes RUN); a value that differs is a diagnostic.
    let (g, spk, amps, _, _) = cx_routes();
    let opened_words =
        eapd_verbs(0, &spk, true).unwrap().len() + amp_verbs(0, &amps, false).unwrap().len();
    let mut io = Mock::default();
    setup(&mut io, &g, &spk, &amps);
    io.fail_at = Some(io.log.len() + opened_words); // the first readback
    assert_eq!(
        start_route(&mut io, 0, 1, &g, &spk, &amps, RUNNING, &mut nothing),
        Err(RouteFail::Transport)
    );
    // A pin that ignores its control: answered, read back wrong, counted.
    let mut io = Mock {
        ignore_pin_ctl: Some(0x17),
        ..Default::default()
    };
    setup(&mut io, &g, &spk, &amps);
    let mut seen = Vec::new();
    let r = start_route(
        &mut io,
        0,
        1,
        &g,
        &spk,
        &amps,
        RUNNING,
        &mut |e: &Expect, got| seen.push((e.what, e.nid, got)),
    );
    assert_eq!(r, Ok(1));
    assert_eq!(seen, [("pin-control", 0x17, 0)]);
}

#[test]
fn a_switch_commits_only_when_every_phase_completed() {
    let (g, spk, spk_amps, hp, hp_amps) = cx_routes();
    let run = |io: &mut Mock| {
        // The speaker is playing first.
        let set = setup_verbs(0, 1, &g, &spk, &spk_amps, 0x0011, 1).unwrap();
        for w in set {
            io.verb(w).unwrap();
        }
        start_route(io, 0, 1, &g, &spk, &spk_amps, RUNNING, &mut nothing).unwrap();
        let before = io.log.len();
        (
            before,
            switch_route(
                io,
                0,
                1,
                &g,
                (&spk, &spk_amps),
                (&hp, &hp_amps),
                0x0011,
                1,
                true,
                &mut nothing,
            ),
        )
    };
    // A clean switch: the speaker muted, EAPD off, pin 0, DAC 0x11 off the
    // stream; the headphone set up, EAPD on, unmuted.
    let mut io = Mock::default();
    let (_, r) = run(&mut io);
    assert_eq!(r, Ok(0));
    assert_eq!(io.eapd.get(&0x17), Some(&0));
    assert_eq!(io.pin_ctl.get(&0x17), Some(&0));
    assert_eq!(io.stream.get(&0x11), Some(&0));
    assert_eq!(io.pin_ctl.get(&0x16), Some(&0xc0));
    assert_eq!(io.eapd.get(&0x16), Some(&0x02));
    assert_eq!(io.stream.get(&0x10), Some(&0x10));

    // F5: the speaker's EAPD-off gets no answer. The switch fails before it
    // touches the headphone: nothing of the new route is sent.
    let mut probe = Mock::default();
    let (before, _) = run(&mut probe);
    let eapd_off_at = probe.log[before..]
        .iter()
        .position(|&w| w == 0x0177_0c00)
        .unwrap()
        + before;
    let mut io = Mock {
        fail_at: Some(eapd_off_at),
        ..Default::default()
    };
    // `run` fails the switch at that command (the earlier ones answer).
    let (before, r) = run(&mut io);
    assert_eq!(r, Err(RouteFail::Transport));
    assert!(!io.log[before..].iter().any(|&w| (w >> 20) & 0x7f == 0x16));

    // F5, shared DAC: the old pin acknowledges pin control 0 but keeps
    // driving. The switch stops there: the shared DAC is never unmuted into
    // both pins.
    let mut g2 = g.clone();
    g2.iter_mut().find(|w| w.nid == 0x16).unwrap().conn = vec![0x11];
    let r2 = find_routes(&g2, 0).unwrap();
    let hp2 = r2.headphone.clone().unwrap();
    assert_eq!(hp2.dac, spk.dac);
    let hp2_amps = route_amps(&g2, &hp2, 0, 0, START_ATTENUATION_QDB);
    let mut io = Mock {
        ignore_pin_ctl: Some(0x17),
        ..Default::default()
    };
    io.pin_ctl.insert(0x17, 0x40); // playing
    start_route(&mut io, 0, 1, &g2, &spk, &spk_amps, RUNNING, &mut nothing).unwrap_or(0);
    let before = io.log.len();
    let r = switch_route(
        &mut io,
        0,
        1,
        &g2,
        (&spk, &spk_amps),
        (&hp2, &hp2_amps),
        0x0011,
        1,
        true,
        &mut nothing,
    );
    assert_eq!(r, Err(RouteFail::OldPinStillDriving));
    // After the refusal the shared DAC's amp was never unmuted again.
    let unmute = amp_verbs(0, &hp2_amps, false).unwrap();
    assert!(!io.log[before..].iter().any(|w| unmute.contains(w)));

    // A failure while opening the new route closes it again.
    let mut probe = Mock::default();
    let (before, _) = run(&mut probe);
    let hp_eapd_on = probe.log[before..]
        .iter()
        .position(|&w| w == 0x0167_0c02)
        .unwrap()
        + before;
    let mut io = Mock {
        fail_at: Some(hp_eapd_on + 1),
        ..Default::default()
    };
    let (_, r) = run(&mut io);
    assert_eq!(r, Err(RouteFail::Transport));
    assert!(io.log.contains(&0x0167_0c00)); // the headphone's EAPD off tried
}
