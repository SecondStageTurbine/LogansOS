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
    let amps = route_amps(&g, &r, 0, 0);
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
    let amps = route_amps(&g, &r, 0, 0);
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
            0x0177_0740, // speaker pin OUT
            0x0177_0c02, // speaker pin EAPD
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
