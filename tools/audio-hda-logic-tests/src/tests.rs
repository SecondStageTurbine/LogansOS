// SPDX-License-Identifier: MPL-2.0
use super::audio_admit_logic as admit;
use super::hda_logic::*;
use super::model::{Codec, Controller};

const BASES: RingBases = RingBases {
    corb: 0x0010_0000,
    rirb: 0x0010_1000,
};

fn started() -> (Controller, Transport) {
    let mut hw = Controller::qemu();
    let gcap = read_capabilities(&mut hw, 0x4000).unwrap();
    quiesce(&mut hw, gcap).unwrap();
    controller_reset(&mut hw).unwrap();
    let t = rings_start(&mut hw, BASES, gcap.ok64).unwrap();
    (hw, t)
}

// --- byte fixtures (design THINK §1.2, §1.3) -------------------------------------------

#[test]
fn command_word_fixtures() {
    // root GetParameter(vendor): word 000f0000 -> CORB bytes 00 00 0f 00
    let w = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    assert_eq!(w, 0x000f_0000);
    assert_eq!(corb_entry_bytes(w), [0x00, 0x00, 0x0f, 0x00]);

    // DAC 0x11 SetFormat(48k/S16/stereo): word 01120011 -> 11 00 12 01
    let fmt = stream_format(48_000, 16, 2).unwrap();
    let w = verb4(0, 0x11, VERB4_SET_CONVERTER_FORMAT, fmt).unwrap();
    assert_eq!(w, 0x0112_0011);
    assert_eq!(corb_entry_bytes(w), [0x11, 0x00, 0x12, 0x01]);

    // DAC 0x11 SetStream(tag=1,ch=0): word 01170610 -> 10 06 17 01
    let w = verb12(0, 0x11, VERB_SET_CONVERTER_STREAM, 0x10).unwrap();
    assert_eq!(w, 0x0117_0610);
    assert_eq!(corb_entry_bytes(w), [0x10, 0x06, 0x17, 0x01]);
}

#[test]
fn format_word_fixture() {
    // FMT = 0x0011: PCM, 48 kHz base, x1 /1, 16-bit code 1, channels-1 = 1.
    let fmt = stream_format(48_000, 16, 2).unwrap();
    assert_eq!(fmt.to_le_bytes(), [0x11, 0x00]);
    // 44.1 kHz sets the base bit (14) only.
    assert_eq!(stream_format(44_100, 16, 2).unwrap(), 0x4011);
    assert_eq!(stream_format(48_000, 16, 1).unwrap(), 0x0010);
    assert_eq!(stream_format(96_000, 16, 2), None);
    assert_eq!(stream_format(48_000, 12, 2), None);
    assert_eq!(stream_format(48_000, 16, 0), None);
    assert_eq!(stream_format(48_000, 16, 17), None);
}

#[test]
fn rirb_entry_fixture() {
    // Solicited vendor response 0x14f1510f from codec 0.
    let solicited = [0x0f, 0x51, 0xf1, 0x14, 0x00, 0x00, 0x00, 0x00];
    let e = RirbEntry::decode(solicited);
    assert_eq!(
        e,
        RirbEntry {
            response: 0x14f1_510f,
            cad: 0,
            unsolicited: false
        }
    );
    // Extension byte 4 = 0x10 marks it unsolicited.
    let unsolicited = [0x0f, 0x51, 0xf1, 0x14, 0x10, 0x00, 0x00, 0x00];
    let e = RirbEntry::decode(unsolicited);
    assert!(e.unsolicited);
    assert_eq!(e.cad, 0);
    // Codec address is the low nibble.
    let from3 = [0, 0, 0, 0, 0x03, 0, 0, 0];
    assert_eq!(RirbEntry::decode(from3).cad, 3);
}

#[test]
fn bdl_entry_fixture() {
    // A period at 0x00123000, 1920 bytes, interrupt on completion.
    let want: [u8; 16] = [
        0x00, 0x30, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, // address
        0x80, 0x07, 0x00, 0x00, // length 1920
        0x01, 0x00, 0x00, 0x00, // IOC, reserved 0
    ];
    assert_eq!(bdl_entry_bytes(0x0012_3000, 1920, true), want);
    assert_eq!(bdl_entry_bytes(0x0012_3000, 1920, false)[12], 0);

    // Four such periods: CBL 7680 = 00 1e 00 00, LVI 3 = 03 00.
    let buffers = [
        (0x0012_3000u64, 1920u32),
        (0x0012_4000, 1920),
        (0x0012_5000, 1920),
        (0x0012_6000, 1920),
    ];
    let g = bdl_geometry(&buffers, 4, true).unwrap();
    assert_eq!(g.cbl.to_le_bytes(), [0x00, 0x1e, 0x00, 0x00]);
    assert_eq!(g.lvi.to_le_bytes(), [0x03, 0x00]);
}

// --- verb packing ------------------------------------------------------------------------

#[test]
fn verb_fields_are_validated() {
    assert_eq!(verb12(15, 0, VERB_GET_PARAMETER, 0), None); // 15 codec lines: 0..=14
    assert_eq!(verb12(0, 0x80, VERB_GET_PARAMETER, 0), None); // indirect nid
    assert_eq!(verb12(0, 0, 0x1000, 0), None);
    assert_eq!(verb12(0, 0, 0x200, 0), None); // a 4-bit verb in the 12-bit builder
    assert_eq!(verb4(0, 0, 0x7, 0), None); // a 12-bit prefix in the 4-bit builder
    assert_eq!(verb4(0, 0, 0xf, 0), None);
    assert_eq!(verb4(0, 0, 0x10, 0), None);
    assert_eq!(
        verb12(14, 0x7f, 0xfff, 0xff),
        Some(0xe7ff_ffff),
        "all fields at their limits"
    );
}

// --- capabilities ------------------------------------------------------------------------

#[test]
fn gcap_decode_and_stream_offsets() {
    // The emulated controller: 0x4401.
    let g = Gcap::decode(0x4401);
    assert_eq!(
        g,
        Gcap {
            ok64: true,
            iss: 4,
            oss: 4,
            bss: 0
        }
    );
    assert_eq!(g.streams(), 8);
    assert_eq!(g.min_bar_len(), 0x180);
    // The first output descriptor is index ISS, at 0x80 + 4*0x20.
    assert_eq!(g.output_index(0), Some(4));
    assert_eq!(g.stream_offset(4), Some(0x100));
    assert_eq!(g.output_index(4), None);
    assert_eq!(g.stream_offset(8), None);
    // All fields: OSS 15, ISS 15, BSS 31 is 61 streams: more than 30 slots.
    assert!(!Gcap::decode(0xfff8).valid());
}

#[test]
fn capabilities_checked_against_bar() {
    let mut hw = Controller::qemu();
    assert_eq!(read_capabilities(&mut hw, 0x17f), Err(Stage::BarTooShort));
    assert!(read_capabilities(&mut hw, 0x180).is_ok());
    hw.gcap = 0xfff8;
    assert_eq!(
        read_capabilities(&mut hw, 0x4000),
        Err(Stage::BadCapabilities)
    );
    hw.gcap = 0x0001;
    assert_eq!(
        read_capabilities(&mut hw, 0x4000),
        Err(Stage::BadCapabilities)
    );
}

// --- reset -------------------------------------------------------------------------------

#[test]
fn reset_holds_and_settles() {
    let mut hw = Controller::qemu();
    hw.gctl = bit::GCTL_CRST;
    let present = controller_reset(&mut hw).unwrap();
    assert_eq!(present, 0x0001);
    // CRST cleared, then set.
    let gctl: Vec<u32> = hw
        .writes
        .iter()
        .filter(|w| w.0 == reg::GCTL)
        .map(|w| w.2 & 1)
        .collect();
    assert_eq!(gctl, [0, 1]);
    // Held in reset at least 100 us; at least 521 us before STATESTS is trusted.
    assert!(hw.delays.contains(&RESET_HOLD_US));
    const { assert!(RESET_HOLD_US >= 4 * 100) };
    assert!(hw.delays.contains(&CODEC_SETTLE_US));
    const { assert!(CODEC_SETTLE_US >= 4 * 521) };
    // Only the observed presence bits were written back.
    assert!(hw.writes.contains(&(reg::STATESTS, 2, 0x0001)));
    assert_eq!(hw.statests, 0);
}

#[test]
fn reset_timeouts_are_bounded_and_named() {
    let mut hw = Controller::qemu();
    hw.gctl = bit::GCTL_CRST;
    hw.crst_stuck_high = true;
    assert_eq!(controller_reset(&mut hw), Err(Stage::ResetEnterTimeout));
    assert!(hw.elapsed_us <= RESET_DEADLINE_US as u64 + 1_000);
    assert!(hw.elapsed_us >= RESET_DEADLINE_US as u64);

    let mut hw = Controller::qemu();
    hw.crst_stuck_low = true;
    assert_eq!(controller_reset(&mut hw), Err(Stage::ResetExitTimeout));
    assert!(hw.elapsed_us <= 2 * RESET_DEADLINE_US as u64);

    let mut hw = Controller::qemu();
    hw.present_after_reset = 0;
    assert_eq!(controller_reset(&mut hw), Err(Stage::NoCodec));
}

#[test]
fn quiesce_masks_stops_and_waits() {
    let mut hw = Controller::qemu();
    hw.intctl = 0xc000_00ff;
    hw.corb_ctl = bit::CORBCTL_RUN;
    hw.rirb_ctl = bit::RIRBCTL_DMAEN;
    hw.sd_ctl0[5] = bit::SD_CTL_RUN | bit::SD_CTL_IOCE;
    hw.dplbase = 1;
    let gcap = Gcap::decode(hw.gcap);
    quiesce(&mut hw, gcap).unwrap();
    assert_eq!(hw.intctl, 0);
    assert_eq!(hw.corb_ctl & bit::CORBCTL_RUN, 0);
    assert_eq!(hw.rirb_ctl & bit::RIRBCTL_DMAEN, 0);
    assert_eq!(hw.sd_ctl0[5], 0);
    assert_eq!(hw.dplbase, 0);
    // The interrupt mask is the first write.
    assert_eq!(hw.writes[0], (reg::INTCTL, 4, 0));

    let mut hw = Controller::qemu();
    hw.corb_ctl = bit::CORBCTL_RUN;
    hw.engines_stuck_on = true;
    assert_eq!(quiesce(&mut hw, gcap), Err(Stage::QuiesceTimeout));

    let mut hw = Controller::qemu();
    hw.sd_ctl0[4] = bit::SD_CTL_RUN;
    hw.stream_run_stuck = true;
    assert_eq!(quiesce(&mut hw, gcap), Err(Stage::QuiesceTimeout));
}

// --- rings -------------------------------------------------------------------------------

#[test]
fn ring_size_choice_takes_the_largest_advertised() {
    assert_eq!(ring_size_choice(0x42), Some((256, 2)));
    assert_eq!(ring_size_choice(0x70), Some((256, 2)));
    assert_eq!(ring_size_choice(0x30), Some((16, 1)));
    assert_eq!(ring_size_choice(0x10), Some((2, 0)));
    // No capability bit: no size is invented, whatever the select field says.
    assert_eq!(ring_size_choice(0x02), None);
    assert_eq!(ring_size_choice(0x00), None);
}

#[test]
fn ring_bases_alignment_and_width() {
    assert!(dma_base_ok(0x1000, 1024, false));
    assert!(!dma_base_ok(0x1040, 1024, false)); // 64-byte aligned only
    assert!(dma_base_ok(0x1080, 1024, false));
    assert!(dma_base_ok(0xffff_f000, 0x1000, false)); // ends exactly at 4 GiB
    assert!(!dma_base_ok(0xffff_f000, 0x1001, false));
    assert!(dma_base_ok(0x1_0000_0000, 1024, true));
    assert!(!dma_base_ok(0x1_0000_0000, 1024, false));
    assert!(!dma_base_ok(u64::MAX - 127, 4096, true)); // overflow
    assert!(!dma_base_ok(0x1000, 0, true));
}

#[test]
fn rings_start_order_and_first_slot() {
    let (mut hw, mut t) = started();
    assert_eq!(hw.corb_base, BASES.corb);
    assert_eq!(hw.rirb_base, BASES.rirb);
    assert_eq!((t.corb_entries(), t.rirb_entries()), (256, 256));
    assert_eq!(hw.rint_cnt, 1);

    // The CORBRP handshake: 0x8000 written, then 0.
    let rp: Vec<u32> = hw
        .writes
        .iter()
        .filter(|w| w.0 == reg::CORBRP)
        .map(|w| w.2)
        .collect();
    assert_eq!(rp, [0x8000, 0]);

    // The receiver is enabled before the sender, and bases are written
    // while both are stopped.
    let pos = |off: usize, pred: &dyn Fn(u32) -> bool| {
        hw.writes
            .iter()
            .rposition(|w| w.0 == off && pred(w.2))
            .unwrap()
    };
    let rirb_on = pos(reg::RIRBCTL, &|v| v & bit::RIRBCTL_DMAEN as u32 != 0);
    let corb_on = pos(reg::CORBCTL, &|v| v & bit::CORBCTL_RUN as u32 != 0);
    assert!(rirb_on < corb_on);
    assert!(pos(reg::CORBLBASE, &|_| true) < rirb_on);
    assert!(pos(reg::RIRBLBASE, &|_| true) < rirb_on);
    // The response interrupt control is on (RINTFL reports only with it).
    assert_eq!(hw.rirb_ctl, bit::RIRBCTL_DMAEN | bit::RIRBCTL_RINTCTL);

    // The first command occupies CORB slot 1, not 0.
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x1af4_0022));
    assert_eq!(hw.corb[0], 0);
    assert_eq!(hw.corb[1], word);
    assert_eq!(t.corb_wp(), 1);
    assert_eq!(t.rirb_rp(), 1);
}

#[test]
fn rings_start_failures_are_named() {
    let mut hw = Controller::qemu();
    hw.corb_size = 0x02; // select says 256, capability says nothing
    assert_eq!(
        rings_start(&mut hw, BASES, true).unwrap_err(),
        Stage::RingSizeUnsupported
    );

    let mut hw = Controller::qemu();
    let bad = RingBases {
        corb: 0x0010_0040,
        rirb: BASES.rirb,
    };
    assert_eq!(
        rings_start(&mut hw, bad, true).unwrap_err(),
        Stage::RingBaseInvalid
    );
    // Nothing was programmed for a refused base.
    assert!(!hw.writes.iter().any(|w| w.0 == reg::CORBLBASE));

    let mut hw = Controller::qemu();
    let high = RingBases {
        corb: 0x1_0000_0000,
        rirb: BASES.rirb,
    };
    assert_eq!(
        rings_start(&mut hw, high, false).unwrap_err(),
        Stage::RingBaseInvalid
    );

    let mut hw = Controller::qemu();
    hw.corbrp_rst_dead = true;
    assert_eq!(
        rings_start(&mut hw, BASES, true).unwrap_err(),
        Stage::CorbResetTimeout
    );

    let mut hw = Controller::qemu();
    hw.corb_run_dead = true;
    assert_eq!(
        rings_start(&mut hw, BASES, true).unwrap_err(),
        Stage::RingStartTimeout
    );
}

#[test]
fn verbs_wrap_both_rings() {
    // 600 verbs through 256-entry rings: two wraps, and the count-gated
    // controller keeps fetching because RINTFL is written back each time.
    let (mut hw, mut t) = started();
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    for i in 0..600u32 {
        assert_eq!(
            send_verb(&mut hw, &mut t, word),
            Ok(0x1af4_0022),
            "verb {i}"
        );
    }
    assert_eq!(t.answered, 600);
    assert_eq!(t.corb_wp(), (600 % 256) as u16);
    assert_eq!(t.rirb_rp(), (600 % 256) as u16);
    assert_eq!(hw.commands.len(), 600);

    // The same through the smallest rings.
    let mut hw = Controller::qemu();
    hw.corb_size = 0x10;
    hw.rirb_size = 0x10;
    controller_reset(&mut hw).unwrap();
    let mut t = rings_start(&mut hw, BASES, true).unwrap();
    assert_eq!((t.corb_entries(), t.rirb_entries()), (2, 2));
    for _ in 0..9 {
        assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x1af4_0022));
    }
    assert_eq!(t.corb_wp(), 1);
}

#[test]
fn unsolicited_response_does_not_complete_a_verb() {
    let (mut hw, mut t) = started();
    hw.unsolicited_first = 3;
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    // The three unsolicited entries (response 0xdead0000) are skipped; the
    // answer is the solicited one.
    // The model reports RINTFL only after all four responses here.
    hw.rint_cnt = 4;
    assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x1af4_0022));
    assert_eq!(t.unsolicited, 3);

    // Only unsolicited entries, and a codec that never answers: timeout.
    let (mut hw, mut t) = started();
    hw.codecs.get_mut(&0).unwrap().mute = true;
    hw.rirb[1] = [0x0f, 0x51, 0xf1, 0x14, 0x10, 0, 0, 0];
    hw.rirb_wp = 1;
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Timeout));
}

#[test]
fn verb_timeout_is_bounded_and_invalidates() {
    let (mut hw, mut t) = started();
    hw.codecs.get_mut(&0).unwrap().mute = true;
    let before = hw.elapsed_us;
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Timeout));
    let waited = hw.elapsed_us - before;
    assert_eq!(waited, VERB_DEADLINE_US as u64);
    assert!(t.invalid());

    // The codec answers late. The next verb must not take that response.
    hw.codecs.get_mut(&0).unwrap().mute = false;
    let commands = hw.commands.len();
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Invalid));
    assert_eq!(
        hw.commands.len(),
        commands,
        "nothing sent on an invalid transport"
    );

    // Re-initialising the rings makes a fresh transport.
    let mut t = rings_start(&mut hw, BASES, true).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x1af4_0022));
}

#[test]
fn response_from_another_codec_fails_the_verb() {
    let (mut hw, mut t) = started();
    hw.answer_as = Some(2);
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Unexpected));
    assert!(t.invalid());
}

#[test]
fn overrun_fails_the_verb_even_when_the_isr_acknowledged_it() {
    let (mut hw, mut t) = started();
    hw.overrun_next = true;
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Overrun));
    assert_eq!(hw.rirb_sts & bit::RIRBSTS_OIS, 0, "acknowledged");

    // The interrupt handler saw and cleared the bit before the poll read it.
    let (mut hw, mut t) = started();
    hw.irq_seen = bit::RIRBSTS_OIS;
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Overrun));
}

#[test]
fn stale_entries_are_drained_before_a_verb() {
    let (mut hw, mut t) = started();
    // A solicited response with no verb outstanding, and an unsolicited one.
    hw.rirb[1] = [1, 0, 0, 0, 0x00, 0, 0, 0];
    hw.rirb[2] = [2, 0, 0, 0, 0x10, 0, 0, 0];
    hw.rirb_wp = 2;
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x1af4_0022));
    assert_eq!((t.stray, t.unsolicited), (1, 1));
    assert_eq!(t.rirb_rp(), 3);
}

#[test]
fn rings_stop_reports_whether_they_stopped() {
    let (mut hw, _t) = started();
    assert!(rings_stop(&mut hw));
    let (mut hw, _t) = started();
    hw.engines_stuck_on = true;
    let before = hw.elapsed_us;
    assert!(!rings_stop(&mut hw));
    assert!(hw.elapsed_us - before <= 2 * ENGINE_DEADLINE_US as u64);
}

// --- discovery ---------------------------------------------------------------------------

#[test]
fn identify_the_emulated_codec() {
    let (mut hw, mut t) = started();
    let id = identify_codec(&mut hw, &mut t, 0).unwrap();
    assert_eq!(
        id,
        CodecId {
            cad: 0,
            vendor: 0x1af4_0022,
            revision: 0x0010_0101,
            fg_start: 1,
            fg_count: 1,
            audio_fg: Some(1),
        }
    );
    // The commands on the link, as words.
    assert_eq!(
        hw.commands,
        [0x000f_0000, 0x000f_0002, 0x000f_0004, 0x001f_0005]
    );
}

#[test]
fn discovery_is_bounded_and_refuses_malformed_ranges() {
    assert_eq!(sub_nodes(0x0001_0001), Some((1, 1)));
    assert_eq!(sub_nodes(0x0002_007e), Some((2, 0x7e)));
    assert_eq!(sub_nodes(0x0002_007f), None); // 2 + 127 - 1 = 0x80
    assert_eq!(sub_nodes(0x0000_0001), None); // node 0 is the root
    assert_eq!(sub_nodes(0x0005_0000), Some((5, 0)));

    let (mut hw, mut t) = started();
    hw.codecs.get_mut(&0).unwrap().root_nodes = 0x0070_0020;
    assert_eq!(
        identify_codec(&mut hw, &mut t, 0),
        Err(Stage::MalformedCodec)
    );

    // 40 non-audio function groups: only MAX_FUNCTION_GROUPS are asked.
    let (mut hw, mut t) = started();
    let mut codec = Codec::qemu_duplex();
    codec.root_nodes = 0x0001_0028;
    codec.fg_types.clear();
    hw.codecs.insert(0, codec);
    let id = identify_codec(&mut hw, &mut t, 0).unwrap();
    assert_eq!(id.audio_fg, None);
    assert_eq!(hw.commands.len(), 3 + MAX_FUNCTION_GROUPS as usize);

    // A codec that is absent: timeout, named.
    let (mut hw, mut t) = started();
    assert_eq!(
        identify_codec(&mut hw, &mut t, 5),
        Err(Stage::Verb(VerbError::Timeout))
    );
}

// --- buffer descriptor list --------------------------------------------------------------

#[test]
fn bdl_geometry_negatives() {
    let ok = [(0x1000u64, 1920u32), (0x2000, 1920)];
    assert!(bdl_geometry(&ok, 4, true).is_ok());
    assert_eq!(bdl_geometry(&ok[..1], 4, true), Err(BdlError::Count));
    let many = vec![(0x1000u64, 4u32); 257];
    assert_eq!(bdl_geometry(&many, 4, true), Err(BdlError::Count));
    assert_eq!(
        bdl_geometry(&[(0x1040, 1920), (0x2000, 1920)], 4, true),
        Err(BdlError::Alignment)
    );
    assert_eq!(
        bdl_geometry(&[(0x1000, 0), (0x2000, 1920)], 4, true),
        Err(BdlError::Length)
    );
    assert_eq!(
        bdl_geometry(&[(0x1000, 1921), (0x2000, 1920)], 1, true),
        Err(BdlError::Length),
        "odd length"
    );
    assert_eq!(
        bdl_geometry(&[(0x1000, 1922), (0x2000, 1920)], 4, true),
        Err(BdlError::Length),
        "not whole frames"
    );
    assert_eq!(bdl_geometry(&ok, 0, true), Err(BdlError::Length));
    assert_eq!(
        bdl_geometry(&[(0x1000, 1920), (0xffff_ff80, 1920)], 4, false),
        Err(BdlError::Range),
        "the last byte, not the first, is checked against 4 GiB"
    );
    // Ending exactly at 4 GiB is allowed.
    assert!(bdl_geometry(&[(0x1000, 1920), (0xffff_f880, 1920)], 4, false).is_ok());
    assert!(bdl_geometry(&[(0x1000, 1920), (0xffff_f900, 1920)], 4, false).is_err());
    assert_eq!(
        bdl_geometry(&[(0x1000, 1920), (u64::MAX - 127, 1920)], 4, true),
        Err(BdlError::Range)
    );
    assert_eq!(
        bdl_geometry(&[(0x1000, 1920), (0x1700, 1920)], 4, true),
        Err(BdlError::Overlap)
    );
    assert_eq!(
        bdl_geometry(&[(0x1000, 1920), (0x1000, 1920)], 4, true),
        Err(BdlError::Overlap)
    );
    // Adjacent is not overlapping.
    assert!(bdl_geometry(&[(0x1000, 0x780), (0x1780, 0x780)], 4, true).is_ok());
    assert_eq!(
        bdl_geometry(
            &[(0x1_0000_0000, 0x8000_0000), (0x2_0000_0000, 0x8000_0000)],
            4,
            true
        ),
        Err(BdlError::Total)
    );
}

#[test]
fn stream_program_order_and_widths() {
    let mut hw = Controller::qemu();
    let gcap = Gcap::decode(hw.gcap);
    let sd = gcap.stream_offset(gcap.output_index(0).unwrap()).unwrap();
    assert_eq!(sd, 0x100);
    hw.sd_ctl0[4] = bit::SD_CTL_RUN;
    hw.sd_sts[4] = bit::SD_STS_BCIS;
    let setup = StreamSetup {
        tag: 1,
        format: 0x0011,
        geometry: BdlGeometry { cbl: 7680, lvi: 3 },
        bdl_base: 0x0012_0000,
    };
    stream_program(&mut hw, sd, setup, true).unwrap();
    // Left stopped: RUN is never written set.
    assert!(
        !hw.writes
            .iter()
            .any(|w| w.0 == sd && w.2 & bit::SD_CTL_RUN as u32 != 0)
    );
    assert_eq!(hw.sd_ctl0[4], 0);
    // Control and status are byte accesses only: no 16- or 32-bit store
    // lands on the control bytes or the status byte.
    assert!(
        hw.writes
            .iter()
            .filter(|w| w.0 >= sd && w.0 < sd + 4)
            .all(|w| w.1 == 1)
    );
    // RUN clear, SRST set, SRST clear, in that order.
    let ctl: Vec<u32> = hw
        .writes
        .iter()
        .filter(|w| w.0 == sd)
        .map(|w| w.2)
        .collect();
    assert_eq!(ctl, [0, 1, 0]);
    assert_eq!(hw.sd_cbl[4], 7680);
    assert_eq!(hw.sd_lvi[4], 3);
    assert_eq!(hw.sd_fmt[4], 0x0011);
    assert_eq!(hw.sd_bdl[4], 0x0012_0000);
    assert_eq!(hw.sd_ctl2[4], 0x10, "tag 1 in bits 7:4 of control byte 2");
    assert_eq!(hw.sd_sts[4], 0, "old status acknowledged");

    let bad_tag = StreamSetup { tag: 0, ..setup };
    assert_eq!(
        stream_program(&mut hw, sd, bad_tag, true),
        Err(Stage::StreamSetupInvalid)
    );
    let bad_base = StreamSetup {
        bdl_base: 0x0012_0010,
        ..setup
    };
    assert_eq!(
        stream_program(&mut hw, sd, bad_base, true),
        Err(Stage::StreamSetupInvalid)
    );

    let mut hw = Controller::qemu();
    hw.sd_ctl0[4] = bit::SD_CTL_RUN;
    hw.stream_run_stuck = true;
    assert_eq!(
        stream_program(&mut hw, sd, setup, true),
        Err(Stage::StreamBusy)
    );
    assert_eq!(
        hw.sd_cbl[4], 0,
        "a running stream's registers are not touched"
    );
    assert!(!stream_stop(&mut hw, sd));

    let mut hw = Controller::qemu();
    hw.stream_srst_dead = true;
    assert_eq!(
        stream_program(&mut hw, sd, setup, true),
        Err(Stage::StreamResetTimeout)
    );
}

// --- interrupt pass and storm gate -------------------------------------------------------

#[test]
fn isr_plan_visits_only_real_streams() {
    let p = isr_plan(0xc000_0111, 8);
    assert_eq!(p.streams, 0x11); // bit 8 is not one of 8 descriptors
    assert!(p.controller);
    let p = isr_plan(0xffff_ffff, 30);
    assert_eq!(p.streams, 0x3fff_ffff);
    assert_eq!(isr_plan(0xffff_ffff, 200).streams, 0x3fff_ffff);
    assert_eq!(isr_plan(0x8000_00ff, 0).streams, 0);
    assert!(!isr_plan(0x8000_00ff, 0).controller);
}

#[test]
fn pending_saturates() {
    let mut p = 0;
    for _ in 0..1000 {
        p = pending_add(p);
    }
    assert_eq!(p, PENDING_MAX);
}

#[test]
fn storm_gate_quarantines_after_three_fruitless_passes() {
    let mut g = StormGate::new();
    assert_eq!(g.observe(0, false), ServiceVerdict::Idle);
    assert_eq!(g.observe(1, true), ServiceVerdict::Rearm);
    // Two fruitless passes, then progress: the count starts again.
    assert_eq!(g.observe(5, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(5, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(5, true), ServiceVerdict::Rearm);
    assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
    assert!(!g.quarantined());
    assert_eq!(g.observe(1, false), ServiceVerdict::Quarantine);
    assert!(g.quarantined());
    // It stays quarantined, whatever follows.
    assert_eq!(g.observe(0, false), ServiceVerdict::Quarantine);
    assert_eq!(g.observe(1, true), ServiceVerdict::Quarantine);

    // A quiet pass between fruitless ones resets the count.
    let mut g = StormGate::new();
    for _ in 0..10 {
        assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
        assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
        assert_eq!(g.observe(0, false), ServiceVerdict::Idle);
    }
    assert!(!g.quarantined());
}

#[test]
fn bind_command_clears_bus_master() {
    // Firmware left I/O, memory and bus master on.
    assert_eq!(bind_command(0x0007), 0x0402);
    assert_eq!(bind_command(0x0000), 0x0402);
    assert_eq!(bind_command(0xffff) & PCI_COMMAND_BUS_MASTER, 0);
}

#[test]
fn every_stage_has_a_distinct_label() {
    let stages = [
        Stage::BadCapabilities,
        Stage::BarTooShort,
        Stage::QuiesceTimeout,
        Stage::ResetEnterTimeout,
        Stage::ResetExitTimeout,
        Stage::NoCodec,
        Stage::RingSizeUnsupported,
        Stage::RingBaseInvalid,
        Stage::CorbResetTimeout,
        Stage::RingStartTimeout,
        Stage::StreamResetTimeout,
        Stage::StreamBusy,
        Stage::StreamSetupInvalid,
        Stage::Verb(VerbError::Timeout),
        Stage::Verb(VerbError::Overrun),
        Stage::Verb(VerbError::Unexpected),
        Stage::Verb(VerbError::Invalid),
        Stage::Verb(VerbError::BadField),
        Stage::Verb(VerbError::Unfenced),
        Stage::MalformedCodec,
    ];
    let mut labels: Vec<&str> = stages.iter().map(|s| s.label()).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), stages.len());
}

// --- audio admission ---------------------------------------------------------------------

const GOOD: admit::Topology = admit::Topology {
    units: 1,
    covers: true,
    segment: 0,
    rmrr: admit::RmrrVerdict::Clear,
};
const ARENA: Option<(u64, u64)> = Some((0x0100_0000, 0x4_0000));

#[test]
fn admission_precheck_refusals_in_order() {
    use admit::{Refusal, RmrrVerdict, Topology, precheck};
    assert_eq!(precheck(GOOD, true, ARENA, 39), Ok(()));
    assert_eq!(
        precheck(Topology { units: 0, ..GOOD }, true, ARENA, 39),
        Err(Refusal::NotInitialised)
    );
    assert_eq!(
        precheck(Topology { units: 2, ..GOOD }, true, ARENA, 39),
        Err(Refusal::MultipleUnits)
    );
    assert_eq!(
        precheck(
            Topology {
                covers: false,
                ..GOOD
            },
            true,
            ARENA,
            39
        ),
        Err(Refusal::UnitDoesNotCoverDevice)
    );
    assert_eq!(
        precheck(Topology { segment: 1, ..GOOD }, true, ARENA, 39),
        Err(Refusal::Segment)
    );
    assert_eq!(
        precheck(
            Topology {
                rmrr: RmrrVerdict::Unparsed,
                ..GOOD
            },
            true,
            ARENA,
            39
        ),
        Err(Refusal::RmrrUnparsed)
    );
    assert_eq!(
        precheck(
            Topology {
                rmrr: RmrrVerdict::NamesDevice,
                ..GOOD
            },
            true,
            ARENA,
            39
        ),
        Err(Refusal::RmrrNamesDevice)
    );
    // Another unit translating does not help: this is the unit's own bit.
    assert_eq!(
        precheck(GOOD, false, ARENA, 39),
        Err(Refusal::UnitNotTranslating)
    );
    assert_eq!(precheck(GOOD, true, None, 39), Err(Refusal::ArenaUnset));
    assert_eq!(
        precheck(GOOD, true, Some((0x1000, 0)), 39),
        Err(Refusal::ArenaUnset)
    );
    // The arena's last byte must be below 2^width.
    assert_eq!(
        precheck(GOOD, true, Some(((1 << 39) - 0x1000, 0x1000)), 39),
        Ok(())
    );
    assert_eq!(
        precheck(GOOD, true, Some(((1 << 39) - 0x1000, 0x2000)), 39),
        Err(Refusal::AddressWidth)
    );
    assert_eq!(
        precheck(GOOD, true, Some((u64::MAX - 0xfff, 0x2000)), 48),
        Err(Refusal::AddressWidth)
    );
    assert_eq!(precheck(GOOD, true, ARENA, 0), Err(Refusal::AddressWidth));
    // A width past 63 bits can't be a shift count: refused, not wrapped.
    assert_eq!(precheck(GOOD, true, ARENA, 64), Err(Refusal::AddressWidth));
    assert_eq!(precheck(GOOD, true, ARENA, 63), Ok(()));
    // The first failing check is the one reported.
    assert_eq!(
        precheck(
            Topology {
                units: 2,
                covers: false,
                segment: 3,
                rmrr: RmrrVerdict::NamesDevice
            },
            false,
            None,
            0
        ),
        Err(Refusal::MultipleUnits)
    );
}

#[test]
fn admission_postcheck_reads_the_context_entry() {
    use admit::{Refusal, postcheck};
    // Hand-laid legacy context entry: second-level root 0x0234_5000, present,
    // type 00; domain id 2 in high bits 23:8, address width 2 in bits 2:0.
    let root = 0x0234_5000u64;
    let good = [root | 1, (2u64 << 8) | 2];
    assert_eq!(good[0].to_le_bytes(), [0x01, 0x50, 0x34, 0x02, 0, 0, 0, 0]);
    assert_eq!(good[1].to_le_bytes(), [0x02, 0x02, 0, 0, 0, 0, 0, 0]);
    assert_eq!(postcheck(good, root, 2, true, true), Ok(()));

    // Not present.
    assert_eq!(
        postcheck([root, good[1]], root, 2, true, true),
        Err(Refusal::ContextMismatch)
    );
    // The identity domain's id (1) or another root.
    assert_eq!(
        postcheck([good[0], (1u64 << 8) | 2], root, 2, true, true),
        Err(Refusal::ContextMismatch)
    );
    assert_eq!(
        postcheck([0x0999_9000 | 1, good[1]], root, 2, true, true),
        Err(Refusal::ContextMismatch)
    );
    // Pass-through translation type (10) is not the fence.
    assert_eq!(
        postcheck([good[0] | (0b10 << 2), good[1]], root, 2, true, true),
        Err(Refusal::ContextMismatch)
    );
    // Either invalidation timing out refuses.
    assert_eq!(
        postcheck(good, root, 2, false, true),
        Err(Refusal::InvalidationTimeout)
    );
    assert_eq!(
        postcheck(good, root, 2, true, false),
        Err(Refusal::InvalidationTimeout)
    );
}

/// An RMRR structure, laid out by hand from ACPICA's
/// `ACPI_DMAR_RESERVED_MEMORY` and `ACPI_DMAR_DEVICE_SCOPE`: type 1, length,
/// reserved, segment, base, end; then scopes of type, length, flags,
/// reserved, enumeration id, bus, and (device, function) pairs.
fn rmrr(segment: u16, scopes: &[&[u8]]) -> Vec<u8> {
    let mut b = vec![0x01, 0x00, 0, 0, 0, 0];
    b.extend_from_slice(&segment.to_le_bytes());
    b.extend_from_slice(&0x000e_0000u64.to_le_bytes());
    b.extend_from_slice(&0x000e_ffffu64.to_le_bytes());
    for s in scopes {
        b.extend_from_slice(s);
    }
    let len = b.len() as u16;
    b[2..4].copy_from_slice(&len.to_le_bytes());
    b
}

#[test]
fn rmrr_scopes() {
    use admit::{RmrrVerdict, rmrr_verdict};
    // Endpoint 00:1b.0 (the usual HDA address), one hop.
    let hda: &[u8] = &[0x01, 0x08, 0, 0, 0, 0x00, 0x1b, 0x00];
    // Endpoint 00:14.0 (USB).
    let usb: &[u8] = &[0x01, 0x08, 0, 0, 0, 0x00, 0x14, 0x00];
    // An I/O APIC scope: not a PCI requester.
    let ioapic: &[u8] = &[0x03, 0x08, 0, 0, 2, 0xf0, 0x1f, 0x07];
    // A bridge, and an endpoint two hops deep.
    let bridge: &[u8] = &[0x02, 0x08, 0, 0, 0, 0x00, 0x1c, 0x00];
    let deep: &[u8] = &[0x01, 0x0a, 0, 0, 0, 0x00, 0x1c, 0x00, 0x00, 0x00];

    assert_eq!(
        rmrr_verdict(&rmrr(0, &[usb]), 0, 0x1b, 0),
        RmrrVerdict::Clear
    );
    assert_eq!(
        rmrr_verdict(&rmrr(0, &[usb, hda]), 0, 0x1b, 0),
        RmrrVerdict::NamesDevice
    );
    assert_eq!(
        rmrr_verdict(&rmrr(0, &[ioapic, usb]), 0, 0x1b, 0),
        RmrrVerdict::Clear
    );
    assert_eq!(rmrr_verdict(&rmrr(0, &[]), 0, 0x1b, 0), RmrrVerdict::Clear);
    // Another segment's RMRR is not about a segment-0 requester.
    assert_eq!(
        rmrr_verdict(&rmrr(1, &[hda]), 0, 0x1b, 0),
        RmrrVerdict::Clear
    );
    // What cannot be resolved refuses.
    assert_eq!(
        rmrr_verdict(&rmrr(0, &[bridge]), 0, 0x1b, 0),
        RmrrVerdict::Unparsed
    );
    assert_eq!(
        rmrr_verdict(&rmrr(0, &[deep]), 0, 0x1b, 0),
        RmrrVerdict::Unparsed
    );
    // Truncated scope, zero length, odd path length, short structure.
    let mut cut = rmrr(0, &[hda]);
    cut.truncate(cut.len() - 1);
    assert_eq!(rmrr_verdict(&cut, 0, 0x1b, 0), RmrrVerdict::Unparsed);
    assert_eq!(
        rmrr_verdict(&rmrr(0, &[&[0x01, 0x00, 0, 0, 0, 0]]), 0, 0x1b, 0),
        RmrrVerdict::Unparsed
    );
    assert_eq!(
        rmrr_verdict(&rmrr(0, &[&[0x01, 0x07, 0, 0, 0, 0, 0x1b]]), 0, 0x1b, 0),
        RmrrVerdict::Unparsed
    );
    assert_eq!(rmrr_verdict(&[0u8; 10], 0, 0x1b, 0), RmrrVerdict::Unparsed);

    use admit::combine;
    assert_eq!(combine([].into_iter()), RmrrVerdict::Clear);
    assert_eq!(
        combine([RmrrVerdict::Clear, RmrrVerdict::NamesDevice].into_iter()),
        RmrrVerdict::NamesDevice
    );
    assert_eq!(
        combine([RmrrVerdict::NamesDevice, RmrrVerdict::Unparsed].into_iter()),
        RmrrVerdict::Unparsed
    );
}

/// A DRHD structure, laid out by hand from ACPICA's
/// `ACPI_DMAR_HARDWARE_UNIT`: type 0, length, flags, reserved, segment,
/// register base; then device scopes.
fn drhd(flags: u8, segment: u16, scopes: &[&[u8]]) -> Vec<u8> {
    let mut b = vec![0x00, 0x00, 0, 0, flags, 0];
    b.extend_from_slice(&segment.to_le_bytes());
    b.extend_from_slice(&0xfed9_0000u64.to_le_bytes());
    for s in scopes {
        b.extend_from_slice(s);
    }
    let len = b.len() as u16;
    b[2..4].copy_from_slice(&len.to_le_bytes());
    b
}

#[test]
fn drhd_coverage_by_flag_or_by_scope() {
    use admit::drhd_coverage;
    let hda: &[u8] = &[0x01, 0x08, 0, 0, 0, 0x00, 0x04, 0x00];
    let other: &[u8] = &[0x01, 0x08, 0, 0, 0, 0x00, 0x1f, 0x02];
    let ioapic: &[u8] = &[0x03, 0x08, 0, 0, 0, 0xff, 0x00, 0x00];
    let bridge: &[u8] = &[0x02, 0x08, 0, 0, 0, 0x00, 0x1c, 0x00];

    // INCLUDE_PCI_ALL covers everything on its segment.
    assert_eq!(drhd_coverage(&drhd(1, 0, &[]), 0, 4, 0), (0, true));
    assert_eq!(drhd_coverage(&drhd(1, 2, &[]), 0, 4, 0), (2, true));
    // The emulated unit: flags 0, one scope per root-bus function.
    assert_eq!(
        drhd_coverage(&drhd(0, 0, &[ioapic, other, hda]), 0, 4, 0),
        (0, true)
    );
    // Not named: not covered, whether or not a bridge is listed.
    assert_eq!(
        drhd_coverage(&drhd(0, 0, &[ioapic, other]), 0, 4, 0),
        (0, false)
    );
    assert_eq!(
        drhd_coverage(&drhd(0, 0, &[bridge, other]), 0, 4, 0),
        (0, false)
    );
    assert_eq!(drhd_coverage(&drhd(0, 0, &[]), 0, 4, 0), (0, false));
    // Same device and function on another bus is another requester.
    assert_eq!(drhd_coverage(&drhd(0, 0, &[hda]), 1, 4, 0), (0, false));
    // A scope list cut short before the match does not match.
    let mut cut = drhd(0, 0, &[other, hda]);
    cut.truncate(cut.len() - 3);
    assert_eq!(drhd_coverage(&cut, 0, 4, 0), (0, false));
    assert_eq!(drhd_coverage(&[0u8; 8], 0, 4, 0), (0xffff, false));
}

#[test]
fn every_refusal_has_a_distinct_label() {
    use admit::Refusal::*;
    let all = [
        FirmwareTablesUnreadable,
        IsolationUnknown,
        SnoopNotSet,
        NoVtd,
        NotInitialised,
        MultipleUnits,
        UnitDoesNotCoverDevice,
        Segment,
        RmrrUnparsed,
        RmrrNamesDevice,
        UnitNotTranslating,
        ArenaUnset,
        AddressWidth,
        DomainUnavailable,
        ContextMismatch,
        InvalidationTimeout,
    ];
    let mut labels: Vec<&str> = all.iter().map(|r| r.label()).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), all.len());
}

// --- source checks on the kernel-side driver (I-14(a), (c1)) ---------------------------------

const HDA_RS: &str = include_str!("../../../kernel/src/drivers/audio/hda.rs");

/// The body of the top-level function whose signature line is `signature`.
fn fn_body(signature: &str) -> &'static str {
    let start = HDA_RS
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` not found in hda.rs"));
    let rest = &HDA_RS[start..];
    let end = rest.find("\n}\n").expect("function end");
    &rest[..end]
}

#[test]
fn interrupt_handler_takes_no_lock_and_does_no_slow_work() {
    // I-14(a): the handler reaches no lock (so no governance lock), does not
    // print, allocate, wait or send a verb. It reads and writes this
    // controller's registers and bumps atomics.
    let body = fn_body("pub fn handle_interrupt() {");
    for forbidden in [
        ".lock(",
        "CTRL",
        "serial_println",
        "format!",
        "Vec",
        "Box",
        "Arc",
        "udelay",
        "send_verb",
        "yield_now",
        "nap(",
        "dma_arena",
        "crate::ai",
    ] {
        assert!(
            !body.contains(forbidden),
            "handle_interrupt must not use `{forbidden}`"
        );
    }
    // It masks the controller before acknowledging anything.
    let mask = body.find("regs.w32(reg::INTCTL, 0)").expect("masks INTCTL");
    let first_ack = body.find("regs.w8(").expect("acknowledges leaf status");
    assert!(mask < first_ack);
    // Its loops are bounded by the plan (at most 30 stream bits).
    assert!(body.contains("logic::isr_plan("));
    assert_eq!(body.matches("while ").count(), 1);
    assert_eq!(body.matches("for ").count(), 0);
    assert_eq!(body.matches("loop ").count(), 0);
}

#[test]
fn the_window_protocol_is_test_only_and_its_waits_are_bounded() {
    // CP-124: the handler's window helpers and the enabling writes' wait
    // exist only in test kernels, and every wait in them is bounded.
    for item in [
        "fn isr_window_open() {",
        "fn isr_window_close(read: u32) -> bool {",
        "fn isr_witness(",
        "static ISR_WINDOW:",
        "static INTCTL_ENABLES:",
        "static ISR_WITNESS:",
    ] {
        let at = HDA_RS.find(item).unwrap_or_else(|| panic!("{item}"));
        let before = &HDA_RS[..at];
        let attr = before.rfind("#[cfg(").unwrap();
        assert!(
            before[attr..].starts_with("#[cfg(feature = \"neo-test\")]"),
            "{item} is not test-only"
        );
    }
    // One budget across the handler's retries (relay 920 item 2): the spin
    // count is declared once, before the loop, never reset inside it, and
    // every way round the loop spends it. The shape the reviewer found
    // unbounded (a fresh count per retry) fails here.
    let open = fn_body("fn isr_window_open() {");
    let decl = open.find("let mut spins = 0u32;").expect("one budget");
    let lp = open.find("loop {").expect("the retry loop");
    assert!(decl < lp, "the budget is declared before the retry loop");
    assert_eq!(open.matches("let mut spins").count(), 1);
    assert!(
        !open[lp..].contains("spins = 0"),
        "the budget is never reset"
    );
    assert_eq!(open.matches("loop {").count(), 1);
    assert_eq!(open.matches("while ").count(), 1);
    // The retry path spends the budget even when its wait is short, and the
    // exhausted budget counts a timeout and returns.
    let retry = &open[open.find("ISR_WINDOW_RETRIES.fetch_add").unwrap()..];
    let after_wait = &retry[retry.find("spin_loop();").unwrap()..];
    assert!(after_wait.contains("spins += 1;"));
    assert!(after_wait.contains("WINDOW_WAIT_TIMEOUTS.fetch_add(1, Ordering::SeqCst);"));
    let close = fn_body("fn isr_window_close(read: u32) -> bool {");
    assert!(!close.contains("while ") && !close.contains("loop"));
    // The handler calls them, test kernels only, around the mask, and
    // records its witness after the RIRB acknowledgement.
    let body = fn_body("pub fn handle_interrupt() {");
    let open_at = body.find("isr_window_open();").unwrap();
    let mask = body.find("regs.w32(reg::INTCTL, 0)").unwrap();
    let close_at = body
        .find("let masked = isr_window_close(regs.r32(reg::INTCTL));")
        .unwrap();
    let rirb_ack = body.find("regs.w8(reg::RIRBSTS, seen);").unwrap();
    let witness = body.find("isr_witness(rirbwp, rintfl, masked);").unwrap();
    assert!(open_at < mask && mask < close_at && rirb_ack < witness);
    // The enabling writes' wait.
    let mac = &HDA_RS[HDA_RS.find("macro_rules! intctl_enable {").unwrap()..];
    let mac = &mac[..mac.find("\n}\n").unwrap()];
    assert_eq!(mac.matches("while ").count(), 1);
    assert!(mac.contains("if spins >= WINDOW_WAIT_SPINS {"));
    assert_eq!(mac.matches("#[cfg(feature = \"neo-test\")]").count(), 2);
    // The check re-reads the sticky counts after stop (relay 920 item 2).
    let harness = include_str!("../../../kernel/src/test_harness.rs");
    let stop = harness.find("if hda::stop() != State::Stopped {").unwrap();
    let after = &harness[stop..];
    assert!(
        after[..after.find("bus_master_set").unwrap()].contains(
            "let (masked_end, unmasked_end, _, timeouts_end) = hda::isr_mask_readbacks();"
        )
    );
}

#[test]
fn bus_mastering_is_set_in_one_place_behind_the_proof() {
    // I-14(c): exactly one call sets Bus Master Enable, inside
    // `grant_bus_master`, which cannot be called without an `Admitted`.
    assert_eq!(HDA_RS.matches("pci::enable_bus_mastering(").count(), 1);
    assert_eq!(HDA_RS.matches("enable_memory_and_bus_mastering").count(), 0);
    let grant = fn_body("fn grant_bus_master(dev: Device, _proof: &Admitted) {");
    assert!(grant.contains("pci::enable_bus_mastering(dev)"));
    assert_eq!(
        HDA_RS.matches("grant_bus_master(dev, &admitted)").count(),
        1
    );
    // `Admitted` is constructed only by the two admission paths.
    assert_eq!(HDA_RS.matches("Ok(Admitted {").count(), 2);
    assert_eq!(HDA_RS.matches("Admitted {").count(), 3); // + the struct itself
}

#[test]
fn ring_bases_reach_the_controller_only_as_fenced_addresses() {
    // I-14(c1): outside the DMA-fault scenario's module, the only caller of
    // the ring-start sequence is `start_rings`, whose base arguments are
    // `FencedDmaAddr`.
    let (production, test_only) = HDA_RS
        .split_once("pub mod debug_raw {")
        .expect("the test-only raw module");
    assert_eq!(production.matches("logic::rings_start(").count(), 1);
    let start_rings = fn_body("fn start_rings(");
    assert!(start_rings.contains("corb: FencedDmaAddr"));
    assert!(start_rings.contains("rirb: FencedDmaAddr"));
    assert!(start_rings.contains("logic::rings_start("));
    // Rung 1B programs and runs one stream. The stream's descriptor list
    // reaches the controller only as the fenced `bdl_addr`, from exactly one
    // production call; RUN is set in exactly one place; and the list's
    // entries are written only from a `FencedDmaAddr` (the PCM span).
    assert_eq!(production.matches("logic::stream_program(").count(), 1);
    let program = fn_body("fn program_stream(");
    assert!(program.contains("logic::stream_program("));
    assert!(program.contains("bdl: FencedDmaAddr"));
    assert!(program.contains("dma_arena::fence(bdl.phys(), list_bytes)"));
    assert!(program.contains("bdl_base: whole.phys()"));
    // Every caller passes the controller's fenced list.
    assert_eq!(
        HDA_RS.matches(".program_stream(").count(),
        HDA_RS.matches("ctrl.bdl_addr)").count()
    );
    assert!(HDA_RS.contains("bdl_addr: FencedDmaAddr,"));
    let start = fn_body("fn hw_start(");
    assert!(start.contains("bit::SD_CTL_RUN"));
    // SD_CTL_RUN is set (OR-ed into a write) only in `hw_start`; elsewhere it
    // is only cleared or read.
    assert_eq!(production.matches("bit::SD_CTL_RUN | ").count(), 1);
    let bdl = fn_body("fn write_playback_bdl(");
    assert!(bdl.contains("pcm: FencedDmaAddr"));
    assert!(bdl.contains("logic::bdl_entry_bytes("));
    assert_eq!(production.matches("logic::bdl_entry_bytes(").count(), 1);
    // The raw module exists only under the scenario's feature.
    let gate = production
        .rfind("#[cfg(feature = \"neo-test-audio-hda-dma-fault\")]")
        .expect("feature gate on debug_raw");
    assert!(
        production[gate..]
            .trim_end()
            .ends_with("#[cfg(feature = \"neo-test-audio-hda-dma-fault\")]")
    );
    assert!(test_only.contains("logic::rings_start("));
}

#[test]
fn a_fence_discards_late_answers_before_the_known_one() {
    // Depak #157 note 2: after a ring restart, late answers to abandoned
    // verbs arrive before the fence's own; they are discarded, counted, and
    // the next real verb gets its own answer.
    let (mut hw, mut t) = started();
    hw.stale_first = vec![0x0000_0001, 0x0000_0040];
    hw.rint_cnt = 3;
    assert_eq!(
        fence(&mut hw, &mut t, 0, &[(PARAM_VENDOR_ID, 0x1af4_0022)]),
        Ok(())
    );
    assert_eq!(t.stray, 2);
    hw.rint_cnt = 1;
    let word = verb12(0, 0, VERB_GET_PARAMETER, PARAM_REVISION_ID).unwrap();
    assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x0010_0101));

    // Without the fence, the first late answer would complete the verb.
    let (mut hw, mut t) = started();
    hw.stale_first = vec![0x0000_0001];
    hw.rint_cnt = 2;
    assert_eq!(send_verb(&mut hw, &mut t, word), Ok(0x0000_0001));

    // More late answers than the bound, or a codec that never gives the
    // known one: the transport is invalid, never resynchronised by guess.
    let (mut hw, mut t) = started();
    hw.stale_first = vec![1; FENCE_STALE_MAX as usize + 1];
    hw.rint_cnt = 1;
    assert_eq!(
        fence(&mut hw, &mut t, 0, &[(PARAM_VENDOR_ID, 0x1af4_0022)]),
        Err(VerbError::Unexpected)
    );
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Invalid));
    // The known answer never comes: the fence waits for it, times out, and
    // the transport is invalid.
    let (mut hw, mut t) = started();
    assert_eq!(
        fence(&mut hw, &mut t, 0, &[(PARAM_VENDOR_ID, 0x1234_5678)]),
        Err(VerbError::Timeout)
    );
    assert_eq!(send_verb(&mut hw, &mut t, word), Err(VerbError::Invalid));
}

#[test]
fn chads_ordered_sequence_during_first_identify_is_fenced() {
    // Chad, relay 550 item 6: during codec 0's first identify the vendor
    // query succeeds, the revision query is abandoned at a ring restart, and
    // its late answer is waiting; the retry's own answer is slow.
    let vendor_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    let revision_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_REVISION_ID).unwrap();
    let nodes_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_SUB_NODE_COUNT).unwrap();

    // Unfenced (what R1B did before a codec was cached): the retry takes
    // the late answer, its own answer completes the node-count query, and
    // that is decoded as start=0x10, count=1. Every reply is solicited,
    // from codec 0 and in order.
    let (mut hw, mut t) = started();
    assert_eq!(send_verb(&mut hw, &mut t, vendor_q), Ok(0x1af4_0022));
    hw.stale_first = vec![0x0010_0101];
    hw.defer_next = true;
    hw.rint_cnt = 2;
    assert_eq!(send_verb(&mut hw, &mut t, revision_q), Ok(0x0010_0101));
    hw.rint_cnt = 2;
    let wrong = send_verb(&mut hw, &mut t, nodes_q).unwrap();
    assert_eq!(wrong, 0x0010_0101);
    assert_eq!(sub_nodes(wrong), Some((0x10, 1)));

    // Fenced with what identify has read (the vendor id): the late answer
    // is discarded before the fence's own, and every later query gets its
    // own answer.
    let (mut hw, mut t) = started();
    assert_eq!(send_verb(&mut hw, &mut t, vendor_q), Ok(0x1af4_0022));
    hw.stale_first = vec![0x0010_0101];
    hw.rint_cnt = 2;
    let (known, n) = fence_known(Some(0x1af4_0022), None);
    assert_eq!(n, 1);
    assert_eq!(fence(&mut hw, &mut t, 0, &known[..n]), Ok(()));
    assert_eq!(t.stray, 1);
    hw.rint_cnt = 1;
    assert_eq!(send_verb(&mut hw, &mut t, revision_q), Ok(0x0010_0101));
    assert_eq!(send_verb(&mut hw, &mut t, nodes_q), Ok(0x0001_0001));
}

#[test]
fn a_late_answer_equal_to_the_vendor_id_is_caught_by_the_second_step() {
    // QEMU's codec answers its subsystem id with its vendor id. If that
    // answer is the late one, the vendor step ends on it with its own
    // answer still in line; the revision step discards that.
    let nodes_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_SUB_NODE_COUNT).unwrap();
    let (mut hw, mut t) = started();
    // The late answer is waiting, and the fence's own vendor answer is
    // slow: it arrives only once the next query is posted.
    hw.stale_first = vec![0x1af4_0022];
    hw.defer_next = true;
    hw.rint_cnt = 3; // the late answer, then both steps' own
    let (known, n) = fence_known(Some(0x1af4_0022), Some(0x0010_0101));
    assert_eq!(n, 2);
    assert_eq!(fence(&mut hw, &mut t, 0, &known[..n]), Ok(()));
    hw.rint_cnt = 1;
    assert_eq!(send_verb(&mut hw, &mut t, nodes_q), Ok(0x0001_0001));
    // With the vendor step alone, the next verb would get the vendor id.
    let (mut hw, mut t) = started();
    hw.stale_first = vec![0x1af4_0022];
    hw.defer_next = true;
    hw.rint_cnt = 3;
    assert_eq!(
        fence(&mut hw, &mut t, 0, &[(PARAM_VENDOR_ID, 0x1af4_0022)]),
        Ok(())
    );
    assert_eq!(send_verb(&mut hw, &mut t, nodes_q), Ok(0x1af4_0022));
    // Nothing known: no steps. A revision equal to the vendor adds none.
    assert_eq!(fence_known(None, Some(1)).1, 0);
    assert_eq!(fence_known(Some(7), Some(7)).1, 1);
}

#[test]
fn relay552_first_vendor_retry_leaks_into_revision() {
    // Chad, relay 552: codec 0's first vendor query timed out and the rings
    // restarted. The original query's late answer is waiting, and a retry's
    // own answer would be slow.
    let vendor_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_VENDOR_ID).unwrap();
    let revision_q = verb12(0, 0, VERB_GET_PARAMETER, PARAM_REVISION_ID).unwrap();

    // What an unfenced vendor retry did: it takes the late answer, and its
    // own answer completes the revision query (0x1af40022, not 0x00100101).
    let (mut hw, mut t) = started();
    hw.stale_first = vec![0x1af4_0022];
    hw.defer_next = true;
    hw.rint_cnt = 2;
    assert_eq!(send_verb(&mut hw, &mut t, vendor_q), Ok(0x1af4_0022));
    assert_eq!(send_verb(&mut hw, &mut t, revision_q), Ok(0x1af4_0022));

    // Now: nothing is known of codec 0, so the re-synchronisation refuses.
    // No verb is resent; every later verb is refused, never answered with a
    // wrong value (the driver quarantines on this error).
    let (mut hw, mut t) = started();
    hw.stale_first = vec![0x1af4_0022];
    hw.defer_next = true;
    hw.rint_cnt = 2;
    let (known, n) = fence_known(None, None);
    assert_eq!(n, 0);
    let sent_before = hw.commands.len();
    assert_eq!(
        resync(&mut hw, &mut t, 0, &known[..n]),
        Err(VerbError::Unfenced)
    );
    assert_eq!(hw.commands.len(), sent_before);
    assert_eq!(
        send_verb(&mut hw, &mut t, vendor_q),
        Err(VerbError::Invalid)
    );
    assert_eq!(
        send_verb(&mut hw, &mut t, revision_q),
        Err(VerbError::Invalid)
    );

    // With the vendor id known, the same restart re-synchronises through
    // the fence and the revision query gets its own answer.
    let (mut hw, mut t) = started();
    hw.stale_first = vec![0x1af4_0022];
    hw.rint_cnt = 2;
    let (known, n) = fence_known(Some(0x1af4_0022), None);
    assert_eq!(resync(&mut hw, &mut t, 0, &known[..n]), Ok(()));
    hw.rint_cnt = 1;
    assert_eq!(send_verb(&mut hw, &mut t, revision_q), Ok(0x0010_0101));
}

#[test]
fn the_driver_recovers_only_through_resync() {
    // The driver's verb path resends nothing until `resync` succeeded, and
    // quarantines when it doesn't: no vendor-query exception remains.
    let body = &HDA_RS[HDA_RS.find("    fn verb(&mut self, word: u32)").unwrap()..];
    let body = &body[..body.find("\n    }\n").unwrap()];
    let resync_at = body
        .find("if let Err(e) = logic::resync(&mut bus, &mut self.transport, cad, &known[..n]) {")
        .expect("resync");
    let resend_at = body
        .find("let second = logic::send_verb(&mut bus, &mut self.transport, word);")
        .expect("resend");
    assert!(resync_at < resend_at);
    assert!(body[resync_at..resend_at].contains("self.quarantine(Stage::Verb(e).label());"));
    assert!(!body.contains("vendor_query"));
    assert!(!body.contains("logic::fence("));
    assert!(body.contains("None => match self.identifying {"));
    let identify = &HDA_RS[HDA_RS.find("    fn identify(&mut self, cad: u8)").unwrap()..];
    let vendor_at = identify
        .find("self.identifying = Some((cad, Some(vendor), None));")
        .unwrap();
    let revision_read = identify
        .find("let revision = get(self, 0, logic::PARAM_REVISION_ID)?;")
        .unwrap();
    assert!(vendor_at < revision_read);
}

// --- rung 2A: AMD/ATI snoop ---------------------------------------------------------------------

#[test]
fn the_snoop_byte_keeps_bits_7_to_3_and_sets_2_to_0_to_on() {
    // Values from FreeBSD hdac.c's table (reg 0x42, keep 0xf8, enable
    // 0x02), not from the builder.
    assert_eq!((SNOOP_REG, SNOOP_KEEP, SNOOP_ON), (0x42, 0xf8, 0x02));
    assert_eq!(snoop_byte(0x00), 0x02);
    assert_eq!(snoop_byte(0xff), 0xfa);
    assert_eq!(snoop_byte(0x05), 0x02);
    assert_eq!(snoop_byte(0xa8), 0xaa);
    assert!(snoop_is_on(0xaa));
    assert!(snoop_is_on(0x02));
    assert!(!snoop_is_on(0x00));
    assert!(!snoop_is_on(0x03)); // another low value is not "on"
    assert!(!snoop_is_on(0xf8));
    assert_eq!(SNOOP_VENDORS, [0x1002, 0x1022]);
}

#[test]
fn rung_2a_controller_and_codec_rules_hold_in_the_source() {
    // TCSEL (PCI config 0x44) is never written: Linux skips it for the AMD
    // preset, and nothing here needs it.
    assert!(!HDA_RS.contains("TCSEL"));
    assert!(!HDA_RS.contains("config_write16(dev, 0x44"));
    // The snoop byte is written in one place, only for the snoop vendors,
    // and refuses DMA when it doesn't read back.
    assert_eq!(HDA_RS.matches("set_snoop(dev)").count(), 1);
    assert!(HDA_RS.contains("if logic::SNOOP_VENDORS.contains(&dev.vendor_id) {"));
    assert!(HDA_RS.contains("return Err(Refused::Dma(Refusal::SnoopNotSet));"));
    // Attenuation 0 (unity) only in a neo-test build.
    let unity = HDA_RS
        .find("const START_ATTENUATION: u32 = 0;")
        .expect("test attenuation");
    assert!(HDA_RS[..unity].ends_with("#[cfg(feature = \"neo-test\")]\n"));
    assert!(HDA_RS.contains(
        "#[cfg(not(feature = \"neo-test\"))]\nconst START_ATTENUATION: u32 = codec::START_ATTENUATION_QDB;"
    ));
}

const CODEC_RS: &str = include_str!("../../../kernel/src/drivers/audio/codec_logic.rs");

#[test]
fn no_vendor_verb_is_sent() {
    // Every 12-bit verb the codec module names is in the specification's
    // generic range (0x7xx set, 0xfxx get); the 4-bit ones are 0x2, 0x3,
    // 0xa and 0xb. A vendor verb (e.g. Linux's 0x410 headset mode for this
    // codec) would fall outside.
    let verbs = &CODEC_RS[CODEC_RS.find("pub mod verb {").unwrap()..];
    let verbs = &verbs[..verbs.find("\n}\n").unwrap()];
    for line in verbs.lines().filter(|l| l.contains("pub const")) {
        let value = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
        let v = u16::from_str_radix(value.trim_start_matches("0x"), 16).unwrap();
        let generic = (0x700..=0x7ff).contains(&v)
            || (0xf00..=0xfff).contains(&v)
            || [0x2, 0x3, 0xa, 0xb].contains(&v);
        assert!(generic, "non-generic verb: {line}");
        assert_ne!(v, 0x410);
    }
    // And the driver builds verbs only from that module or the transport's
    // GetParameter.
    assert!(!HDA_RS.contains("0x410"));
}

#[test]
fn no_image_a_user_runs_holds_the_playback_root() {
    // PM decision A (2026-12-05): the root goes only to a neo-test fixture
    // or the Lenovo bring-up step, and never into the product image.
    let cargo = include_str!("../../../kernel/Cargo.toml");
    let main = include_str!("../../../kernel/src/main.rs");
    assert!(main.contains(
        "#[cfg(all(feature = \"audio-playback-root\", feature = \"product\"))]\ncompile_error!("
    ));
    // Every feature that pulls the root is a neo-test cell or audio-bringup.
    for line in cargo.lines().filter(|l| !l.trim_start().starts_with('#')) {
        let Some((name, deps)) = line.split_once(" = [") else {
            continue;
        };
        if deps.contains("\"audio-playback-root\"") || deps.contains("\"audio-bringup\"") {
            let name = name.trim();
            // Rung 3 adds the capture variant of the same bring-up image.
            assert!(
                name.starts_with("neo-test-audio-hda-")
                    || name == "audio-bringup"
                    || name == "audio-bringup-capture",
                "`{name}` pulls the playback root"
            );
        }
    }
    // And the product feature list names neither.
    let start = cargo.find("\nproduct = [").expect("product feature");
    let product = &cargo[start..];
    let product = &product[..product.find(']').expect("product list end")];
    assert!(product.lines().count() > 1, "the product list spans lines");
    assert!(!product.contains("audio-playback-root") && !product.contains("audio-bringup"));
}

#[test]
fn the_driver_fails_closed_around_the_route_transitions() {
    // Janus, relay 557 F1: a readback that lost the transport fails START
    // before RUN, and fails discovery before Running is published.
    let start = fn_body_method("    fn hw_start(&mut self, play: &Playback) -> bool {");
    let open = start.find("codec::start_route(").expect("start_route");
    let err = start.find("Err(_) => {").expect("start failure arm");
    let last = start
        .find("if state() != State::Running {")
        .expect("state check");
    let run = start
        .find("bit::SD_CTL_RUN | bit::SD_CTL_IOCE")
        .expect("RUN write");
    assert!(open < err && err < last && last < run);
    let discover =
        fn_body_method("    fn discover_route(&mut self) -> Result<Playback, &'static str> {");
    assert!(discover.contains(".map_err(|_| \"readback-transport\")?;"));
    let bring = &HDA_RS[HDA_RS.find("fn bring_up(dev: Device)").unwrap()..];
    let quarantined = bring
        .find("// A readback during discovery may have quarantined it")
        .unwrap();
    let running = bring.find("set_state(State::Running);").unwrap();
    assert!(quarantined < running);
    // F2: every stop and quarantine turns the tracked amplifiers off first,
    // while the rings run.
    let stop = fn_body_method("    fn stop_engines(&mut self) -> bool {");
    let off = stop.find("self.eapd_off_all();").expect("eapd off");
    assert!(off < stop.find("regs.w32(reg::INTCTL, 0);").unwrap());
    assert!(off < stop.find("logic::rings_stop(").unwrap());
    // F5: the route is recorded only in the switch's success arm.
    let switch =
        fn_body_method("    fn switch_route(&mut self, play: &mut Playback, to: codec::Output) {");
    let ok_arm = switch
        .find("Ok(bad) if state() == State::Running => {")
        .unwrap();
    let commit = switch.find("play.route = next;").unwrap();
    let fail_arm = switch
        .find("self.quarantine(\"route-switch-failed\");")
        .unwrap();
    assert!(ok_arm < commit && commit < fail_arm);
    assert_eq!(switch.matches("play.route = ").count(), 1);
}

/// The body of an `impl` method whose signature line is `signature`.
fn fn_body_method(signature: &str) -> &'static str {
    let start = HDA_RS
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` not found in hda.rs"));
    let rest = &HDA_RS[start..];
    let end = rest.find("\n    }\n").expect("method end");
    &rest[..end]
}

#[test]
fn the_bring_up_step_is_the_only_thing_its_image_runs() {
    // PM, relay 557 item 7: with `audio-bringup`, neo-init runs no other
    // scenario after the step (it idles; the QEMU cell ends with the
    // verdict), and the root is closed and probed on every path.
    let init = include_str!("../../../userland/neo-init/src/main.rs");
    let start = &init[init.find("pub extern \"C\" fn _start() -> ! {").unwrap()..];
    let start = &start[..start.find("\n}\n").unwrap()];
    // The Lenovo image: the step, then idle; no scenario in that branch.
    let lenovo = start
        .find("#[cfg(all(feature = \"audio-bringup\", not(feature = \"audio-bringup-test\")))]\n    {\n        audio_bringup::run();\n        audio_bringup::idle()\n    }")
        .expect("the Lenovo branch: run, then idle");
    let others = start
        .find(
            "#[cfg(not(all(feature = \"audio-bringup\", not(feature = \"audio-bringup-test\"))))]",
        )
        .unwrap();
    assert!(lenovo < others);
    assert_eq!(start.matches("run_selected_scenario()").count(), 1);
    assert!(start[others..].contains("let code = run_selected_scenario();"));
    let module = &init[init.find("mod audio_bringup {").unwrap()..];
    let inner = &module[module.find("fn run_inner()").unwrap()..];
    let inner = &inner[..inner.find("\n    }\n").unwrap()];
    // After the repeats, no `?` or `return` before the close and the probe.
    let after_loop = &inner[inner.find("RESTARTS.store(").unwrap()..];
    let close = after_loop
        .find("let closed = sys_close(FileHandle(cap)) == 0;")
        .unwrap();
    let probe = after_loop
        .find("let gone = sys_audio_open(cap, &config()) == EBADF")
        .unwrap();
    assert!(close < probe);
    let code = |text: &str| -> String {
        text.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let before_probe = code(&after_loop[..probe]);
    assert!(!before_probe.contains("return") && !before_probe.contains('?'));
    // The repeats loop breaks, never returns, on failure, and a repeat that
    // lost audio is not played again (PM, 2026-12-13: the retry came out).
    let repeats = &inner
        [inner.find("for _ in 0..REPEATS {").unwrap()..inner.find("RESTARTS.store(").unwrap()];
    let repeats = code(repeats);
    assert!(!repeats.contains("return") && !repeats.contains('?'));
    assert!(!repeats.contains("LOST_AUDIO") && !repeats.contains("continue"));
    // A repeat counts only when every frame completed.
    let play = &module[module.find("fn play_once(cap: u32)").unwrap()..];
    assert!(play.contains("if done >= fixture::FRAMES as i64 {\n                break;"));
    assert!(play.contains("if sys_audio_control(s, abi::ACTION_STOP) != 0 {"));
}
