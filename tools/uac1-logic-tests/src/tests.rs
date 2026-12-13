// SPDX-License-Identifier: MPL-2.0
//! The KATs, one per trap of the R4A bank (`Plans/SURVEY-2026-12-07-ot126-uac1.md`
//! §2, U1 to U14), plus the full headset oracle.

use super::uac1_logic::*;

/// A USB headset, laid out by hand: a microphone to the host, the host to a
/// speaker through a mixer that also takes the microphone (hardware
/// sidetone), one playback interface (alt 0 empty; alt 1 S16 stereo 48 kHz,
/// adaptive; alt 2 24-in-4 stereo, asynchronous with feedback), one capture
/// interface (alt 0 empty; alt 1 S16 mono 16/48 kHz, 9-byte endpoint), and a
/// HID interface for the buttons.
fn headset() -> Vec<u8> {
    let mut v = Vec::new();
    // Configuration (USB 2.0 §9.6.3): 9 bytes; wTotalLength patched below.
    v.extend_from_slice(&[0x09, 0x02, 0x00, 0x00, 0x04, 0x01, 0x00, 0x80, 0x32]);

    // Interface 0, alt 0: audio (1), AudioControl (1), protocol 0.
    v.extend_from_slice(&[0x09, 0x04, 0x00, 0x00, 0x00, 0x01, 0x01, 0x00, 0x00]);
    // AC header, `usb_audio_control_descriptor` (fbsd:92-100), 10 bytes:
    v.extend_from_slice(&[
        0x0a, // bLength (8 + bInCollection)
        0x24, // bDescriptorType CS_INTERFACE (fbsd:48)
        0x01, // bDescriptorSubtype HEADER (fbsd:51)
        0x00, 0x01, // bcdADC 1.00 (fbsd:38)
        0x57, 0x00, // wTotalLength: these 10 + the seven entities below (87)
        0x02, // bInCollection
        0x01, 0x02, // baInterfaceNr: 1, 2
    ]);
    // Input terminal 1, `usb_audio_input_terminal` (fbsd:175-186), 12 bytes:
    v.extend_from_slice(&[
        0x0c, // bLength (NetBSD and QEMU: iTerminal included)
        0x24, 0x02, // CS_INTERFACE, INPUT_TERMINAL (fbsd:52)
        0x01, // bTerminalId
        0x01, 0x02, // wTerminalType MICROPHONE 0x0201 (fbsd:296)
        0x00, // bAssocTerminal
        0x01, // bNrChannels
        0x00, 0x00, // wChannelConfig
        0x00, // iChannelNames
        0x00, // iTerminal
    ]);
    // Feature unit 2 <- 1, `usb_audio_feature_unit` (fbsd:230-239),
    // bControlSize 1, master + 1 channel: 7 + 2 = 9 bytes.
    v.extend_from_slice(&[
        0x09, 0x24, 0x06, // bLength, CS_INTERFACE, FEATURE (fbsd:56)
        0x02, // bUnitId
        0x01, // bSourceId
        0x01, // bControlSize
        0x03, // bmaControls[0] master: mute | volume
        0x00, // bmaControls[1]
        0x00, // iFeature
    ]);
    // Output terminal 3 <- 2, `usb_audio_output_terminal` (fbsd:189-198):
    v.extend_from_slice(&[
        0x09, 0x24, 0x03, // bLength, CS_INTERFACE, OUTPUT_TERMINAL (fbsd:53)
        0x03, // bTerminalId
        0x01, 0x01, // wTerminalType USB_STREAMING 0x0101 (fbsd:292)
        0x00, // bAssocTerminal
        0x02, // bSourceId
        0x00, // iTerminal
    ]);
    // Input terminal 4: USB streaming, 2 channels (12 bytes, as above).
    v.extend_from_slice(&[
        0x0c, 0x24, 0x02, 0x04, 0x01, 0x01, 0x00, 0x02, 0x03, 0x00, 0x00, 0x00,
    ]);
    // Feature unit 5 <- 4 with bControlSize 2 (trap U9): 7 + 3 * 2 = 13.
    v.extend_from_slice(&[
        0x0d, 0x24, 0x06, // bLength, CS_INTERFACE, FEATURE
        0x05, // bUnitId
        0x04, // bSourceId
        0x02, // bControlSize
        0x03, 0x00, // master: mute | volume
        0x02, 0x00, // left: volume
        0x02, 0x00, // right: volume
        0x00, // iFeature
    ]);
    // Mixer unit 6 <- (5, 2), `usb_audio_mixer_unit_0/_1` (fbsd:201-216):
    v.extend_from_slice(&[
        0x0d, 0x24, 0x04, // bLength, CS_INTERFACE, MIXER (fbsd:54)
        0x06, // bUnitId
        0x02, // bNrInPins
        0x05, 0x02, // baSourceId
        0x02, // bNrChannels
        0x03, 0x00, // wChannelConfig L | R
        0x00, // iChannelNames
        0x00, // bmControls (one byte here)
        0x00, // iMixer
    ]);
    // Output terminal 7 <- 6: SPEAKER 0x0301 (fbsd:304).
    v.extend_from_slice(&[0x09, 0x24, 0x03, 0x07, 0x01, 0x03, 0x00, 0x06, 0x00]);

    // Interface 1, alt 0: AudioStreaming (2), no endpoint (trap U1).
    v.extend_from_slice(&[0x09, 0x04, 0x01, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00]);
    // Interface 1, alt 1: one endpoint.
    v.extend_from_slice(&[0x09, 0x04, 0x01, 0x01, 0x01, 0x01, 0x02, 0x00, 0x00]);
    // AS general, `usb_audio_streaming_interface_descriptor` (fbsd:102-109):
    v.extend_from_slice(&[
        0x07, 0x24, 0x01, // bLength, CS_INTERFACE, AS_GENERAL (fbsd:389)
        0x04, // bTerminalLink: input terminal 4
        0x01, // bDelay
        0x01, 0x00, // wFormatTag PCM (fbsd:396)
    ]);
    // Format type I, `usb_audio_streaming_type1_descriptor` (fbsd:130-146),
    // one discrete rate: 8 + 3 = 11 bytes.
    v.extend_from_slice(&[
        0x0b, 0x24, 0x02, // bLength, CS_INTERFACE, FORMAT_TYPE (fbsd:390)
        0x01, // bFormatType I (fbsd:408)
        0x02, // bNrChannels
        0x02, // bSubFrameSize
        0x10, // bBitResolution 16
        0x01, // bSamFreqType: one discrete rate
        0x80, 0xbb, 0x00, // tSamFreq 48,000 (fbsd:140, little endian)
    ]);
    // Endpoint 0x01 OUT, isochronous adaptive: attributes 0x09, 192 bytes,
    // 9 bytes long (`usb_endpoint_descriptor_audio_t`, fbsd:74-90).
    v.extend_from_slice(&[
        0x09, 0x05, // bLength, ENDPOINT
        0x01, // bEndpointAddress OUT 1
        0x09, // bmAttributes: isochronous (1) | adaptive (0x08, usb.h:588)
        0xc0, 0x00, // wMaxPacketSize 192
        0x01, // bInterval
        0x00, // bRefresh
        0x00, // bSynchAddress
    ]);
    // Class endpoint, `usb_audio_streaming_endpoint_descriptor`
    // (fbsd:111-121): sampling-frequency control (fbsd:116).
    v.extend_from_slice(&[
        0x07, 0x25, 0x01, // bLength, CS_ENDPOINT (fbsd:49), EP_GENERAL
        0x01, // bmAttributes: SAMPLING_FREQ control
        0x00, // bLockDelayUnits
        0x00, 0x00, // wLockDelay
    ]);
    // Interface 1, alt 2: 24 bits in 4 bytes, stereo, 44.1/48 kHz,
    // asynchronous with a feedback endpoint (trap U4, U6).
    v.extend_from_slice(&[0x09, 0x04, 0x01, 0x02, 0x02, 0x01, 0x02, 0x00, 0x00]);
    v.extend_from_slice(&[0x07, 0x24, 0x01, 0x04, 0x01, 0x01, 0x00]);
    v.extend_from_slice(&[
        0x0e, 0x24, 0x02, 0x01, // 8 + 2 * 3 = 14; FORMAT_TYPE I
        0x02, // channels
        0x04, // bSubFrameSize 4
        0x18, // bBitResolution 24
        0x02, // two discrete rates
        0x44, 0xac, 0x00, // 44,100
        0x80, 0xbb, 0x00, // 48,000
    ]);
    v.extend_from_slice(&[
        0x09, 0x05, 0x01, // OUT 1
        0x05, // isochronous | asynchronous (0x04, usb.h:587)
        0x88, 0x01, // 392 bytes
        0x01, 0x00, // bInterval, bRefresh
        0x82, // bSynchAddress: feedback endpoint IN 2
    ]);
    v.extend_from_slice(&[0x07, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00]);
    v.extend_from_slice(&[0x09, 0x05, 0x82, 0x11, 0x03, 0x00, 0x01, 0x03, 0x00]);

    // Interface 2, alt 0 and alt 1: capture.
    v.extend_from_slice(&[0x09, 0x04, 0x02, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00]);
    v.extend_from_slice(&[0x09, 0x04, 0x02, 0x01, 0x01, 0x01, 0x02, 0x00, 0x00]);
    v.extend_from_slice(&[0x07, 0x24, 0x01, 0x03, 0x01, 0x01, 0x00]);
    v.extend_from_slice(&[
        0x0e, 0x24, 0x02, 0x01, 0x01, 0x02, 0x10, 0x02, // mono S16, two rates
        0x80, 0x3e, 0x00, // 16,000
        0x80, 0xbb, 0x00, // 48,000
    ]);
    // Endpoint IN 3, isochronous asynchronous, 96 bytes: a 9-byte audio
    // endpoint (trap U2).
    v.extend_from_slice(&[0x09, 0x05, 0x83, 0x05, 0x60, 0x00, 0x01, 0x00, 0x00]);
    v.extend_from_slice(&[0x07, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00]);

    // Interface 3: HID (class 3), the buttons (trap U12).
    v.extend_from_slice(&[0x09, 0x04, 0x03, 0x00, 0x01, 0x03, 0x00, 0x00, 0x00]);
    v.extend_from_slice(&[0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 0x20, 0x00]);
    v.extend_from_slice(&[0x07, 0x05, 0x84, 0x03, 0x04, 0x00, 0x08]);

    let total = (v.len() as u16).to_le_bytes();
    v[2] = total[0];
    v[3] = total[1];
    v
}

fn s16(direction: Direction, rate_hz: u32, channels: u8) -> Want {
    Want {
        direction,
        rate_hz,
        channels,
        subframe_size: 2,
        bit_resolution: 16,
    }
}

#[test]
fn the_headset_oracle() {
    let f = parse(&headset()).unwrap();
    assert_eq!(f.control_interface, 0);
    assert_eq!(f.bcd_adc, 0x0100);
    assert_eq!(f.collection, vec![1, 2]);
    assert_eq!(f.units.len(), 7);
    assert_eq!(
        f.units[0],
        Unit {
            id: 1,
            kind: UnitKind::InputTerminal {
                terminal_type: terminal::MICROPHONE,
                channels: 1
            }
        }
    );
    assert_eq!(
        f.units[6],
        Unit {
            id: 7,
            kind: UnitKind::OutputTerminal {
                terminal_type: terminal::SPEAKER,
                source: 6
            }
        }
    );
    assert_eq!(f.units[5].sources(), &[5, 2]);
    // Two streaming interfaces with alt 0 each, three non-zero alts.
    assert_eq!(f.streams.len(), 5);
    let alt1 = &f.streams[1];
    assert_eq!((alt1.interface, alt1.alt, alt1.terminal_link), (1, 1, 4));
    assert_eq!(alt1.format_tag, asd::FORMAT_PCM);
    assert_eq!(
        alt1.format,
        Some(Format {
            channels: 2,
            subframe_size: 2,
            bit_resolution: 16,
            rates: Rates::Discrete(vec![48_000])
        })
    );
    let ep = alt1.endpoint.as_ref().unwrap();
    assert_eq!(
        (ep.address, ep.max_packet, ep.sync()),
        (0x01, 192, Sync::Adaptive)
    );
    assert!(ep.freq_control && !ep.max_packets_only);
    assert_eq!(
        f.others,
        vec![OtherInterface {
            number: 3,
            class: 3
        }]
    );
}

#[test]
fn u1_alt_zero_is_never_the_stream() {
    let f = parse(&headset()).unwrap();
    assert!(
        f.streams
            .iter()
            .filter(|s| s.alt == 0)
            .all(|s| s.endpoint.is_none())
    );
    let c = choose(&f, s16(Direction::Out, 48_000, 2)).unwrap();
    assert_eq!((c.interface, c.alt), (1, 1));
    // A function whose playback interface has only alt 0: no stream.
    let mut only0 = headset();
    let from = find(&only0, &[0x09, 0x04, 0x01, 0x01]).unwrap();
    let to = find(&only0, &[0x09, 0x04, 0x02, 0x00]).unwrap();
    only0.drain(from..to);
    retotal(&mut only0);
    let f = parse(&only0).unwrap();
    assert_eq!(choose(&f, s16(Direction::Out, 48_000, 2)), None);
}

#[test]
fn u2_the_audio_endpoint_is_seven_or_nine_bytes() {
    let f = parse(&headset()).unwrap();
    let cap = f.streams[4].endpoint.as_ref().unwrap();
    assert_eq!((cap.refresh, cap.synch_address), (Some(0), Some(0)));
    let fb = f.streams[2].endpoint.as_ref().unwrap();
    assert_eq!(fb.synch_address, Some(0x82));
    // The same endpoint at the standard 7 bytes: no audio fields.
    let mut seven = headset();
    let at = find(&seven, &[0x09, 0x05, 0x83, 0x05]).unwrap();
    seven[at] = 0x07;
    seven.drain(at + 7..at + 9);
    retotal(&mut seven);
    let f = parse(&seven).unwrap();
    let ep = f.streams[4].endpoint.as_ref().unwrap();
    assert_eq!(
        (ep.address, ep.max_packet, ep.refresh, ep.synch_address),
        (0x83, 96, None, None)
    );
    // ... and its class endpoint still attaches after it.
    assert!(ep.freq_control);
}

#[test]
fn u3_rates_are_triplets_discrete_or_a_range() {
    let f = parse(&headset()).unwrap();
    assert_eq!(
        f.streams[2].format.as_ref().unwrap().rates,
        Rates::Discrete(vec![44_100, 48_000])
    );
    assert_eq!(
        f.streams[4].format.as_ref().unwrap().rates,
        Rates::Discrete(vec![16_000, 48_000])
    );
    // bSamFreqType 0: a continuous range, 8,000 to 96,000.
    let mut d = headset();
    let at = find(&d, &[0x0b, 0x24, 0x02, 0x01, 0x02, 0x02, 0x10, 0x01]).unwrap();
    let range = [
        0x0e, 0x24, 0x02, 0x01, 0x02, 0x02, 0x10, 0x00, // type 0
        0x40, 0x1f, 0x00, // 8,000
        0x00, 0x77, 0x01, // 96,000
    ];
    d.splice(at..at + 11, range);
    retotal(&mut d);
    let f = parse(&d).unwrap();
    let r = &f.streams[1].format.as_ref().unwrap().rates;
    assert_eq!(
        *r,
        Rates::Continuous {
            min: 8_000,
            max: 96_000
        }
    );
    assert!(r.supports(44_100) && !r.supports(192_000));
    // A discrete count that doesn't match the length: refused.
    let mut short = headset();
    let at = find(&short, &[0x0b, 0x24, 0x02, 0x01, 0x02, 0x02, 0x10, 0x01]).unwrap();
    short[at + 7] = 5;
    assert!(refused(&short));
    // A range whose minimum is above its maximum: refused.
    let mut inv = d.clone();
    let at = find(&inv, &[0x0e, 0x24, 0x02, 0x01, 0x02, 0x02, 0x10, 0x00]).unwrap();
    inv[at + 8..at + 14].copy_from_slice(&[0x00, 0x77, 0x01, 0x40, 0x1f, 0x00]);
    assert!(refused(&inv));
}

#[test]
fn u4_subframe_size_and_resolution_are_both_matched() {
    let f = parse(&headset()).unwrap();
    // 24 bits in 4 bytes at 48 kHz: alt 2, never alt 1 (S16).
    let want = Want {
        direction: Direction::Out,
        rate_hz: 48_000,
        channels: 2,
        subframe_size: 4,
        bit_resolution: 24,
    };
    assert_eq!(choose(&f, want).map(|c| c.alt), Some(2));
    // 24 bits in 3 bytes: nothing offers it.
    assert_eq!(
        choose(
            &f,
            Want {
                subframe_size: 3,
                ..want
            }
        ),
        None
    );
    // S16 at 44.1 kHz: alt 2 has the rate, but not the width.
    assert_eq!(choose(&f, s16(Direction::Out, 44_100, 2)), None);
}

#[test]
fn u5_packet_size_is_checked_against_the_rate() {
    // 48 frames of 4 bytes; 44.1 kHz needs 45 frames in some packets.
    assert_eq!(packet_bytes(48_000, 2, 2), 192);
    assert_eq!(packet_bytes(44_100, 2, 2), 180);
    assert_eq!(packet_bytes(16_000, 1, 2), 32);
    let f = parse(&headset()).unwrap();
    let c = choose(&f, s16(Direction::Out, 48_000, 2)).unwrap();
    assert_eq!((c.packet_bytes_needed, c.packet_too_small), (192, false));
    // The same endpoint declaring 190 bytes: flagged.
    let mut d = headset();
    let at = find(&d, &[0x09, 0x05, 0x01, 0x09, 0xc0, 0x00]).unwrap();
    d[at + 4] = 190;
    let f = parse(&d).unwrap();
    assert!(
        choose(&f, s16(Direction::Out, 48_000, 2))
            .unwrap()
            .packet_too_small
    );
}

#[test]
fn u6_async_out_needs_feedback_and_is_not_preferred() {
    let f = parse(&headset()).unwrap();
    let c = choose(
        &f,
        Want {
            direction: Direction::Out,
            rate_hz: 48_000,
            channels: 2,
            subframe_size: 4,
            bit_resolution: 24,
        },
    )
    .unwrap();
    assert_eq!(
        (c.sync, c.needs_feedback, c.feedback),
        (Sync::Async, true, Some(0x82))
    );
    // The feedback endpoint is recorded, never taken for the data endpoint.
    let alt2 = &f.streams[2];
    assert_eq!(alt2.endpoint.as_ref().unwrap().address, 0x01);
    assert_eq!(alt2.feedback, Some(0x82));
    // Async IN needs no feedback endpoint.
    let c = choose(&f, s16(Direction::In, 16_000, 1)).unwrap();
    assert_eq!((c.interface, c.alt, c.endpoint), (2, 1, 0x83));
    assert_eq!((c.sync, c.needs_feedback), (Sync::Async, false));
    // Two alts that fit: the adaptive one wins over the asynchronous one.
    let mut d = headset();
    let at = find(&d, &[0x0e, 0x24, 0x02, 0x01, 0x02, 0x04, 0x18, 0x02]).unwrap();
    d[at + 5] = 2; // alt 2 becomes S16 too
    d[at + 6] = 16;
    let f = parse(&d).unwrap();
    let c = choose(&f, s16(Direction::Out, 48_000, 2)).unwrap();
    assert_eq!((c.alt, c.sync), (1, Sync::Adaptive));
}

#[test]
fn u7_the_rate_requests_byte_for_byte() {
    // SET_CUR(SAMPLING_FREQ) to endpoint 0x01 at 48,000 Hz, laid out from
    // FreeBSD `uaudio.c:5434-5442` and `usb.h:157-180`.
    let [set, get] = sampling_rate_requests(0x01, 48_000);
    assert_eq!(
        set.setup,
        [
            0x22, // bmRequestType: write | class | endpoint
            0x01, // SET_CUR (fbsd:354)
            0x00, 0x01, // wValue: SAMPLING_FREQ_CONTROL (fbsd:404) << 8
            0x01, 0x00, // wIndex: the endpoint
            0x03, 0x00, // wLength 3
        ]
    );
    assert_eq!((set.data, set.data_len), ([0x80, 0xbb, 0x00], 3));
    assert_eq!(get.setup, [0xa2, 0x81, 0x00, 0x01, 0x01, 0x00, 0x03, 0x00]);
    assert_eq!(get.data_len, 0);
    assert_eq!(rate_from_reply([0x44, 0xac, 0x00]), 44_100);
    // Only an endpoint that declares the control gets them.
    let f = parse(&headset()).unwrap();
    assert!(choose(&f, s16(Direction::Out, 48_000, 2)).unwrap().set_rate);
    let mut d = headset();
    let at = find(&d, &[0x07, 0x25, 0x01, 0x01]).unwrap();
    d[at + 3] = 0;
    let f = parse(&d).unwrap();
    assert!(!choose(&f, s16(Direction::Out, 48_000, 2)).unwrap().set_rate);
}

#[test]
fn u8_sidetone_is_a_monitor_path_not_playback() {
    let f = parse(&headset()).unwrap();
    let mut p = paths(&f);
    p.sort_by_key(|p| (p.input, p.output));
    assert_eq!(
        p,
        vec![
            Path {
                input: 1,
                output: 3,
                kind: PathKind::Capture
            },
            Path {
                input: 1,
                output: 7,
                kind: PathKind::Monitor
            },
            Path {
                input: 4,
                output: 7,
                kind: PathKind::Playback
            },
        ]
    );
}

#[test]
fn u9_feature_controls_of_one_or_two_bytes() {
    let f = parse(&headset()).unwrap();
    assert_eq!(
        f.units[1].kind,
        UnitKind::Feature {
            source: 1,
            control_size: 1,
            controls: vec![0x03, 0x00]
        }
    );
    assert_eq!(
        f.units[4].kind,
        UnitKind::Feature {
            source: 4,
            control_size: 2,
            controls: vec![0x0003, 0x0002, 0x0002]
        }
    );
    // bControlSize 0 or 3: refused.
    for size in [0u8, 3] {
        let mut d = headset();
        let at = find(&d, &[0x0d, 0x24, 0x06, 0x05, 0x04, 0x02]).unwrap();
        d[at + 5] = size;
        assert!(refused(&d), "{size}");
    }
}

#[test]
fn u10_every_truncation_and_bad_length_is_refused() {
    let d = headset();
    assert!(parse(&d).is_ok());
    // Every strict prefix: refused (never read as a shorter function).
    for n in 0..d.len() {
        assert!(parse(&d[..n]).is_err(), "prefix {n}");
    }
    // bLength 0 and 1: refused where they are.
    for bad in [0u8, 1] {
        let mut e = d.clone();
        let at = find(&e, &[0x09, 0x04, 0x01, 0x00]).unwrap();
        e[at] = bad;
        assert!(refused(&e), "{bad}");
    }
    // A bLength past the end: refused (Atlas, relay 764, item 1).
    let mut e = d.clone();
    let last = e.len() - 7;
    e[last] = 0x40;
    assert!(refused(&e));
    // Trailing bytes after the last descriptor: refused.
    let mut e = d.clone();
    e.push(0x00);
    retotal(&mut e);
    assert!(refused(&e));
    // Every single-byte change of every byte: no panic, whatever the answer.
    for i in 0..d.len() {
        for v in [0x00u8, 0x01, 0x02, 0x07, 0x24, 0x25, 0x7f, 0xff] {
            let mut e = d.clone();
            e[i] = v;
            let _ = parse(&e).map(|f| (paths(&f), choose(&f, s16(Direction::Out, 48_000, 2))));
        }
    }
}

/// Atlas (relay 764, item 1): each of the reviewer's inputs, refused.
#[test]
fn atlas_malformed_inputs_are_refused() {
    // Configuration wTotalLength 9, the rest of the bytes kept.
    let mut d = headset();
    d[2] = 9;
    d[3] = 0;
    assert_eq!(
        parse(&d),
        Err(UacError::Malformed(
            "configuration wTotalLength is not the set's length"
        ))
    );
    let h = find(&headset(), &[0x0a, 0x24, 0x01]).unwrap();
    // AudioControl header wTotalLength 0, its descriptors in place.
    let mut d = headset();
    d[h + 5] = 0;
    d[h + 6] = 0;
    assert_eq!(
        parse(&d),
        Err(UacError::Malformed(
            "AudioControl wTotalLength is not the class descriptors' length"
        ))
    );
    // bInCollection 0.
    let mut d = headset();
    d[h + 7] = 0;
    assert_eq!(
        parse(&d),
        Err(UacError::Malformed(
            "an AudioControl header whose length is not 8 + bInCollection"
        ))
    );
    // Input terminal 1 with 255 channels, its feature unit still two
    // one-byte bitmaps.
    let mut d = headset();
    let it = find(&d, &[0x0c, 0x24, 0x02, 0x01]).unwrap();
    d[it + 7] = 255;
    assert_eq!(
        parse(&d),
        Err(UacError::Malformed(
            "a feature unit's controls do not match its source's channels"
        ))
    );
}

#[test]
fn structural_inconsistencies_are_refused() {
    let base = headset();
    let edit = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut d = base.clone();
        f(&mut d);
        d
    };
    let at = |pat: &[u8]| find(&base, pat).unwrap();
    // A unit id of 0, and two units with one id.
    assert!(refused(
        &edit(&|d| d[at(&[0x09, 0x24, 0x06, 0x02]) + 3] = 0)
    ));
    assert!(refused(
        &edit(&|d| d[at(&[0x09, 0x24, 0x06, 0x02]) + 3] = 1)
    ));
    // A source that names no unit.
    assert!(refused(
        &edit(&|d| d[at(&[0x09, 0x24, 0x03, 0x03]) + 7] = 9)
    ));
    // An unknown AudioControl subtype.
    assert!(refused(&edit(
        &|d| d[at(&[0x09, 0x24, 0x03, 0x03]) + 2] = 0x0b
    )));
    // An output terminal of the wrong length (its trailing byte cut).
    let mut d = base.clone();
    let o = at(&[0x09, 0x24, 0x03, 0x03]);
    d[o] = 8;
    d.remove(o + 8);
    retotal(&mut d);
    assert!(refused(&d));
    // An interface whose endpoint count isn't bNumEndpoints.
    assert!(refused(
        &edit(&|d| d[at(&[0x09, 0x04, 0x02, 0x01]) + 4] = 2)
    ));
    // A configuration whose interface count isn't bNumInterfaces.
    assert!(refused(&edit(&|d| d[4] = 3)));
    // A version other than 1.00.
    assert!(refused(&edit(&|d| d[at(&[0x0a, 0x24, 0x01]) + 4] = 0x02)));
    // A collection that doesn't name the streaming interfaces.
    assert!(refused(&edit(&|d| d[at(&[0x0a, 0x24, 0x01]) + 9] = 3)));
    // A streaming setting linked to no terminal.
    assert!(refused(&edit(&|d| d
        [at(&[0x07, 0x24, 0x01, 0x04, 0x01]) + 3] =
        9)));
    // An impossible sample width: 24 bits in 2 bytes.
    assert!(refused(&edit(&|d| d
        [at(&[0x0b, 0x24, 0x02, 0x01, 0x02, 0x02, 0x10]) + 6] =
        24)));
    // A non-isochronous data endpoint (bulk).
    assert!(refused(&edit(
        &|d| d[at(&[0x09, 0x05, 0x01, 0x09]) + 3] = 0x02
    )));
    // A class endpoint of the wrong length.
    assert!(refused(&edit(
        &|d| d[at(&[0x07, 0x25, 0x01, 0x01]) + 2] = 0x02
    )));
}

/// Relay 773 (PM ruling): a standard descriptor may be longer than its
/// defined size (extra bytes ignored); shorter refuses. Class-specific
/// lengths stay exact.
#[test]
fn standard_descriptors_may_be_longer_never_shorter() {
    let base = headset();
    let want = parse(&base).unwrap();
    // Atlas's input: the configuration descriptor at 10 bytes (one byte
    // inserted), wTotalLength one more.
    let mut long = base.clone();
    long.insert(9, 0xee);
    long[0] = 10;
    retotal(&mut long);
    assert_eq!(parse(&long), Ok(want.clone()));
    // An interface descriptor and an endpoint descriptor one byte longer.
    for pat in [
        &[0x09u8, 0x04, 0x01, 0x01][..],
        &[0x09, 0x05, 0x83, 0x05][..],
    ] {
        let mut d = base.clone();
        let at = find(&d, pat).unwrap();
        d.insert(at + 9, 0xee);
        d[at] = 10;
        retotal(&mut d);
        assert_eq!(parse(&d), Ok(want.clone()), "{pat:02x?}");
    }
    // The configuration descriptor at 8 bytes: refused.
    let mut short = base.clone();
    short.remove(8);
    short[0] = 8;
    retotal(&mut short);
    assert!(refused(&short));
    // An interface descriptor at 8 bytes: refused.
    let mut short = base.clone();
    let at = find(&short, &[0x09, 0x04, 0x01, 0x01]).unwrap();
    short.remove(at + 8);
    short[at] = 8;
    retotal(&mut short);
    assert!(refused(&short));
    // A class-specific descriptor one byte longer (the output terminal):
    // refused.
    let mut d = base.clone();
    let at = find(&d, &[0x09, 0x24, 0x03, 0x03]).unwrap();
    d.insert(at + 9, 0x00);
    d[at] = 10;
    retotal(&mut d);
    assert!(refused(&d));
}

/// Atlas (relay 764, item 2): endpoint roles come from the class fields.
#[test]
fn endpoint_roles_follow_the_class_fields() {
    let base = headset();
    let fb = find(&base, &[0x09, 0x05, 0x82, 0x11]).unwrap();
    // The reviewer's input: the second endpoint becomes OUT 0x02 while the
    // data endpoint still names 0x82.
    let mut d = base.clone();
    d[fb + 2] = 0x02;
    assert_eq!(
        parse(&d),
        Err(UacError::Malformed(
            "a second endpoint that is not the data endpoint's feedback endpoint"
        ))
    );
    // An IN endpoint the data endpoint doesn't name.
    let mut d = base.clone();
    d[fb + 2] = 0x85;
    assert!(refused(&d));
    // The named endpoint, but with a synchronisation type of its own.
    let mut d = base.clone();
    d[fb + 3] = 0x05;
    assert!(refused(&d));
    // The named endpoint, but not isochronous.
    let mut d = base.clone();
    d[fb + 3] = 0x03;
    assert!(refused(&d));
    // A data endpoint that isn't asynchronous OUT has no feedback endpoint.
    let mut d = base.clone();
    let data = find(&d, &[0x09, 0x05, 0x01, 0x05]).unwrap();
    d[data + 3] = 0x09; // adaptive
    assert!(refused(&d));
    // The fixture as laid out: the feedback endpoint is recorded.
    assert_eq!(parse(&base).unwrap().streams[2].feedback, Some(0x82));
}

#[test]
fn u11_uac2_is_declined_by_name() {
    let mut d = headset();
    let at = find(&d, &[0x09, 0x04, 0x00, 0x00, 0x00, 0x01, 0x01, 0x00]).unwrap();
    d[at + 7] = PROTOCOL_UAC2;
    assert_eq!(parse(&d), Err(UacError::Uac2));
    // No audio control at all: a configuration with only the HID interface.
    let mut hid = headset();
    let at = find(&hid, &[0x09, 0x04, 0x03, 0x00]).unwrap();
    hid.drain(9..at);
    hid[4] = 1;
    retotal(&mut hid);
    assert_eq!(parse(&hid), Err(UacError::NoAudio));
    // An AudioControl interface with no header: its class descriptors
    // removed (the streaming settings still link to terminals that are now
    // gone, but the missing header is named first).
    let mut nohead = headset();
    let from = find(&nohead, &[0x0a, 0x24, 0x01]).unwrap();
    let to = find(&nohead, &[0x09, 0x04, 0x01, 0x00]).unwrap();
    nohead.drain(from..to);
    retotal(&mut nohead);
    assert_eq!(parse(&nohead), Err(UacError::NoHeader));
}

#[test]
fn u12_other_interfaces_are_listed_never_parsed() {
    let f = parse(&headset()).unwrap();
    assert_eq!(
        f.others,
        vec![OtherInterface {
            number: 3,
            class: 3
        }]
    );
    // The HID endpoint never lands on a stream.
    assert!(
        f.streams
            .iter()
            .all(|s| s.endpoint.as_ref().is_none_or(|e| e.address != 0x84))
    );
}

#[test]
fn u13_volume_in_256ths_of_a_db() {
    assert_eq!(volume_millidb(0), 0);
    assert_eq!(volume_millidb(256), 1_000);
    assert_eq!(volume_millidb(-256 * 12), -12_000);
    assert_eq!(volume_millidb(i16::MIN), -128_000); // 0x8000: -128 dB (silence)
    assert_eq!(volume_millidb(128), 500);
    assert_eq!(volume_step(Some(64)), 64);
    assert_eq!(volume_step(None), 256);
    assert_eq!(volume_step(Some(0)), 256);
}

#[test]
fn the_input_terminal_is_read_at_eleven_or_twelve_bytes() {
    // FreeBSD's struct stops at iChannelNames (11 bytes); the real
    // descriptor carries iTerminal (12). Both parse the same.
    let mut d = headset();
    let at = find(&d, &[0x0c, 0x24, 0x02, 0x01]).unwrap();
    d[at] = 0x0b;
    d.remove(at + 11);
    retotal(&mut d);
    let f = parse(&d).unwrap();
    assert_eq!(f.units[0], parse(&headset()).unwrap().units[0]);
    // Ten bytes: too short, refused.
    d[at] = 0x0a;
    d.remove(at + 10);
    retotal(&mut d);
    assert!(refused(&d));
}

/// After a test edits lengths: the configuration's wTotalLength and the
/// AudioControl header's, recomputed by this test's own walk (never by the
/// code under test). The header is the first `0a 24 01`; its total runs to
/// the next interface descriptor.
fn retotal(v: &mut [u8]) {
    let total = (v.len() as u16).to_le_bytes();
    v[2] = total[0];
    v[3] = total[1];
    if let Some(h) = find(v, &[0x0a, 0x24, 0x01]) {
        let mut off = h;
        let mut sum = 0usize;
        while off < v.len() && v[off + 1] != 0x04 {
            sum += v[off] as usize;
            off += v[off] as usize;
        }
        let t = (sum as u16).to_le_bytes();
        v[h + 5] = t[0];
        v[h + 6] = t[1];
    }
}

fn refused(d: &[u8]) -> bool {
    matches!(parse(d), Err(UacError::Malformed(_)))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
