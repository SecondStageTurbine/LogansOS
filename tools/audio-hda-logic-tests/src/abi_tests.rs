// SPDX-License-Identifier: MPL-2.0
//! Rung 1B ABI: the hand-laid `AudioConfigV1` and PCM bytes of
//! `docs/THINK-2026-12-04-audio-rung0-hda-design.md` §3.2, copied here as
//! literals (not produced by the encoder under test), the negative fixtures
//! the design lists, and the playback queue's accounting.

use super::abi_logic::*;

/// Design §3.2, "Hand-laid 48 kHz stereo playback config".
const PLAYBACK_CONFIG: [u8; 32] = [
    0x01, 0x00, 0x20, 0x00, 0x00, 0x01, 0x02, 0x00, //
    0x80, 0xbb, 0x00, 0x00, 0xe0, 0x01, 0x00, 0x00, //
    0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
];

/// Design §3.2: four stereo frames (0,0), (4096,-4096), (-32768,32767),
/// (1,-1), interleaved S16LE.
const PCM_FOUR_FRAMES: [u8; 16] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0xf0, //
    0x00, 0x80, 0xff, 0x7f, 0x01, 0x00, 0xff, 0xff, //
];

fn supported() -> Config {
    Config {
        rate_hz: 48_000,
        channels: 2,
        period_frames: 480,
        period_count: 4,
    }
}

#[test]
fn the_hand_laid_playback_config_parses_and_encodes_to_the_same_bytes() {
    assert_eq!(parse_config(&PLAYBACK_CONFIG), Ok(supported()));
    assert_eq!(
        encode_config(DIRECTION_PLAYBACK, supported()),
        PLAYBACK_CONFIG
    );
    assert_eq!(supported().frame_bytes(), 4);
    assert_eq!(supported().period_bytes(), 1920);
}

#[test]
fn the_hand_laid_pcm_bytes_are_interleaved_s16le() {
    let frames: [(i16, i16); 4] = [(0, 0), (4096, -4096), (-32768, 32767), (1, -1)];
    let mut built = Vec::new();
    for (l, r) in frames {
        built.extend_from_slice(&l.to_le_bytes());
        built.extend_from_slice(&r.to_le_bytes());
    }
    assert_eq!(built, PCM_FOUR_FRAMES);
    assert_eq!(PCM_FOUR_FRAMES.len() as u32, 4 * supported().frame_bytes());
}

#[test]
fn mono_capture_differs_in_two_bytes_and_is_not_supported() {
    // Design §3.2: only byte 4 (direction) and byte 6 (channels) change.
    let mut capture = PLAYBACK_CONFIG;
    capture[4] = 0x01;
    capture[6] = 0x01;
    let diff: Vec<usize> = (0..32)
        .filter(|&i| capture[i] != PLAYBACK_CONFIG[i])
        .collect();
    assert_eq!(diff, [4, 6]);
    assert_eq!(parse_config(&capture), Err(AbiError::NotSupported));
}

fn with(f: impl FnOnce(&mut [u8; 32])) -> [u8; 32] {
    let mut b = PLAYBACK_CONFIG;
    f(&mut b);
    b
}

#[test]
fn malformed_configs_are_invalid() {
    use AbiError::Invalid;
    // Wrong length, either way.
    assert_eq!(parse_config(&PLAYBACK_CONFIG[..31]), Err(Invalid));
    let mut long = PLAYBACK_CONFIG.to_vec();
    long.push(0);
    assert_eq!(parse_config(&long), Err(Invalid));
    let cases: &[(&str, [u8; 32])] = &[
        // Swapped endianness: version and size read as big endian.
        (
            "endian",
            with(|b| {
                b[0] = 0x00;
                b[1] = 0x01;
                b[2] = 0x00;
                b[3] = 0x20;
            }),
        ),
        ("version 2", with(|b| b[0] = 2)),
        ("version 0", with(|b| b[0] = 0)),
        ("size 31", with(|b| b[2] = 31)),
        ("reserved byte 7", with(|b| b[7] = 1)),
        ("flags", with(|b| b[20] = 1)),
        ("flags high", with(|b| b[23] = 0x80)),
        ("reserved u64 low", with(|b| b[24] = 1)),
        ("reserved u64 high", with(|b| b[31] = 0x80)),
        ("direction 2", with(|b| b[4] = 2)),
        ("format 0", with(|b| b[5] = 0)),
        ("format 2", with(|b| b[5] = 2)),
        ("channels 0", with(|b| b[6] = 0)),
        ("channels 17", with(|b| b[6] = 17)),
        ("rate 0", with(|b| b[8..12].copy_from_slice(&[0; 4]))),
        (
            "period frames 0",
            with(|b| b[12..16].copy_from_slice(&[0; 4])),
        ),
        (
            "period count 0",
            with(|b| b[16..20].copy_from_slice(&[0; 4])),
        ),
        (
            "period count 257",
            with(|b| b[16..20].copy_from_slice(&257u32.to_le_bytes())),
        ),
        // period_frames * 4 overflows u32.
        (
            "period bytes overflow",
            with(|b| b[12..16].copy_from_slice(&0x4000_0000u32.to_le_bytes())),
        ),
        // The ring (period bytes * count) overflows u32.
        (
            "ring overflow",
            with(|b| {
                b[12..16].copy_from_slice(&0x0100_0000u32.to_le_bytes());
                b[16..20].copy_from_slice(&256u32.to_le_bytes());
            }),
        ),
    ];
    for (name, bytes) in cases {
        assert_eq!(parse_config(bytes), Err(Invalid), "{name}");
    }
}

#[test]
fn well_formed_but_unsupported_configs_are_not_supported() {
    use AbiError::NotSupported;
    let cases: &[(&str, [u8; 32])] = &[
        (
            "44.1 kHz",
            with(|b| b[8..12].copy_from_slice(&44_100u32.to_le_bytes())),
        ),
        ("mono", with(|b| b[6] = 1)),
        ("6 channels", with(|b| b[6] = 6)),
        (
            "240-frame periods",
            with(|b| b[12..16].copy_from_slice(&240u32.to_le_bytes())),
        ),
        (
            "8 periods",
            with(|b| b[16..20].copy_from_slice(&8u32.to_le_bytes())),
        ),
        ("capture", with(|b| b[4] = 1)),
    ];
    for (name, bytes) in cases {
        assert_eq!(parse_config(bytes), Err(NotSupported), "{name}");
    }
    // Malformed wins over unsupported: capture with a bad reserved byte.
    assert_eq!(
        parse_config(&with(|b| {
            b[4] = 1;
            b[7] = 1;
        })),
        Err(AbiError::Invalid)
    );
}

#[test]
fn write_span_is_one_period_at_most_and_whole_frames() {
    let c = supported();
    assert_eq!(write_span(c, 0, 0), Ok((0, 0)));
    assert_eq!(write_span(c, 0, 1920), Ok((0, 0)));
    assert_eq!(write_span(c, 1, 1920), Ok((1, 4)));
    assert_eq!(write_span(c, 480, 1920), Ok((480, 1920)));
    // More than a period: one period.
    assert_eq!(write_span(c, 96_000, 1920), Ok((480, 1920)));
    // Less free space than a period: what fits.
    assert_eq!(write_span(c, 480, 100), Ok((100, 400)));
    // A full queue.
    assert_eq!(write_span(c, 480, 0), Err(AbiError::Again));
    // A byte count that can't be expressed.
    assert_eq!(write_span(c, u64::MAX, 1920), Err(AbiError::Invalid));
    assert_eq!(
        write_span(c, u64::MAX / 4 + 1, 1920),
        Err(AbiError::Invalid)
    );
    assert_eq!(
        write_span(c, (isize::MAX as u64) / 4 + 1, 1920),
        Err(AbiError::Invalid)
    );
    assert_eq!(
        write_span(c, (isize::MAX as u64) / 4, 1920),
        Ok((480, 1920))
    );
}

#[test]
fn start_needs_two_periods_and_fills_the_ring() {
    let mut q = Queue::new(supported());
    assert_eq!(q.capacity(), 1920);
    q.commit_write(959);
    assert_eq!(q.start(), Err(AbiError::Again));
    assert_eq!(q.state(), State::Stopped);
    q.commit_write(1);
    let plan = q.start().unwrap().unwrap();
    assert_eq!(
        plan.map(|r| (r.period, r.frames)),
        [(0, 480), (1, 480), (2, 0), (3, 0)]
    );
    assert_eq!(q.state(), State::Running);
    assert_eq!(q.staged(), 0);
    // Starting a running stream is a no-op.
    assert_eq!(q.start(), Ok(None));
    assert_eq!(q.state(), State::Running);
}

fn refill(period: usize, frames: u32) -> Option<Step> {
    Some(Step::Refill(Refill { period, frames }))
}

#[test]
fn completed_frames_count_only_real_audio_and_underrun_drains_then_stops() {
    let mut q = Queue::new(supported());
    q.commit_write(1920);
    q.start().unwrap();
    // One more period staged while the first four play.
    q.commit_write(480);
    assert_eq!(q.period_done(), refill(0, 480));
    assert_eq!(q.query(QUERY_COMPLETED_FRAMES), Ok(480));
    for p in 1..4 {
        assert_eq!(q.period_done(), refill(p, 0));
        assert_eq!(
            q.state(),
            State::Running,
            "period {p}: ring still has audio"
        );
    }
    assert_eq!(q.query(QUERY_COMPLETED_FRAMES), Ok(1920));
    // Period 0 (refilled with the fifth period) plays, and its refill
    // leaves nothing real in the ring: the hardware runs one more (silent)
    // period so the last real one drains; the stream still reads RUNNING.
    assert_eq!(q.period_done(), refill(0, 0));
    assert_eq!(q.query(QUERY_COMPLETED_FRAMES), Ok(2400));
    assert_eq!(q.state(), State::Running);
    assert!(q.hardware_running());
    assert_eq!(q.query(QUERY_UNDERRUNS), Ok(0));
    // START while that silent period plays is a no-op; data staged now is
    // kept for after the stop.
    q.commit_write(960);
    assert_eq!(q.start(), Ok(None));
    // The silent period completes: stop, XRUN, the underrun counted.
    assert_eq!(q.period_done(), Some(Step::StopUnderrun));
    assert_eq!(q.state(), State::Xrun);
    assert!(!q.hardware_running());
    assert_eq!(q.query(QUERY_UNDERRUNS), Ok(1));
    assert_eq!(q.query(QUERY_DISCONTINUITY), Ok(1));
    assert_eq!(q.query(QUERY_COMPLETED_FRAMES), Ok(2400));
    assert_eq!(q.staged(), 960);
    // Stopped hardware completes nothing.
    assert_eq!(q.period_done(), None);
    // An explicit START, with two periods staged, restarts it.
    let plan = q.start().unwrap().unwrap();
    assert_eq!(plan.map(|r| r.frames), [480, 480, 0, 0]);
    assert_eq!(q.state(), State::Running);
    assert_eq!(q.next_period(), 0);
}

#[test]
fn a_short_final_period_plays_before_the_underrun() {
    let mut q = Queue::new(supported());
    q.commit_write(960 + 100);
    q.start().unwrap();
    assert_eq!(q.period_done(), refill(0, 0));
    assert_eq!(q.period_done(), refill(1, 0));
    // Period 2 held the 100-frame tail; its refill empties the ring, and
    // the next (silent) period drains before the stop.
    assert_eq!(q.period_done(), refill(2, 0));
    assert_eq!(q.state(), State::Running);
    assert_eq!(q.query(QUERY_COMPLETED_FRAMES), Ok(1060));
    assert_eq!(q.period_done(), Some(Step::StopUnderrun));
    assert_eq!(q.state(), State::Xrun);
}

#[test]
fn lost_progress_stops_as_an_underrun() {
    let mut q = Queue::new(supported());
    q.commit_write(1920);
    q.start().unwrap();
    q.lap_lost();
    assert_eq!(q.state(), State::Xrun);
    assert_eq!(q.query(QUERY_UNDERRUNS), Ok(1));
    assert_eq!(q.period_done(), None);
    // Not running: nothing to lose.
    q.lap_lost();
    assert_eq!(q.query(QUERY_UNDERRUNS), Ok(1));
}

#[test]
fn stop_discards_and_allows_a_new_start() {
    let mut q = Queue::new(supported());
    q.commit_write(1920);
    q.start().unwrap();
    q.stop();
    assert_eq!(q.state(), State::Stopped);
    assert_eq!(q.staged(), 0);
    assert_eq!(q.period_done(), None);
    assert_eq!(q.query(QUERY_DISCONTINUITY), Ok(1));
    q.commit_write(960);
    assert!(q.start().is_ok());
    // A stopped, empty stream stops without a new discontinuity.
    let mut e = Queue::new(supported());
    e.stop();
    assert_eq!(e.query(QUERY_DISCONTINUITY), Ok(0));
}

#[test]
fn a_failed_stream_takes_nothing_and_cannot_start() {
    let mut q = Queue::new(supported());
    q.commit_write(960);
    q.fail();
    assert_eq!(q.free_frames(), 0);
    assert_eq!(q.start(), Err(AbiError::Invalid));
    assert_eq!(q.query(QUERY_STATE), Ok(State::Failed as u64));
    q.stop();
    assert_eq!(q.state(), State::Failed);
}

#[test]
fn queries_and_actions_reject_unknown_values() {
    let q = Queue::new(supported());
    assert_eq!(q.query(11), Err(AbiError::Invalid));
    // 7-10 are the driver's, never a queue's.
    for sel in 7..=10 {
        assert_eq!(q.query(sel), Err(AbiError::Invalid), "{sel}");
    }
    // 5 and 6 are the stream's; 7 and 8 the driver's, never a queue's.
    assert_eq!(q.query(QUERY_CONTROLLER), Err(AbiError::Invalid));
    assert_eq!(q.query(u64::MAX), Err(AbiError::Invalid));
    assert_eq!(control_action(0), Err(AbiError::Invalid));
    assert_eq!(control_action(3), Err(AbiError::Invalid));
    assert_eq!(control_action(ACTION_START), Ok(1));
    assert_eq!(control_action(ACTION_STOP), Ok(2));
}

#[test]
fn stream_rights_never_exceed_the_cap() {
    for cap in 0..=u8::MAX {
        let s = stream_rights(cap);
        assert_eq!(s & !cap, 0, "{cap:#x}");
        assert_eq!(s & !rights::ALL, 0, "{cap:#x}");
    }
    assert_eq!(rights::SUBMIT, 0x01);
    assert_eq!(rights::CONTROL, 0x02);
    assert_eq!(rights::QUERY, 0x04);
}

#[test]
fn syscall_numbers_are_the_approved_block() {
    assert_eq!(
        [
            SYS_AUDIO_OPEN,
            SYS_AUDIO_WRITE,
            SYS_AUDIO_CONTROL,
            SYS_AUDIO_QUERY
        ],
        [0x1D0, 0x1D1, 0x1D2, 0x1D3]
    );
}

#[test]
fn the_byte_ring_wraps_and_never_overfills() {
    let mut r: ByteRing<8> = ByteRing::new();
    assert_eq!(r.push(&[1, 2, 3, 4, 5]), 5);
    let mut out = [0u8; 3];
    assert_eq!(r.pop_into(&mut out), 3);
    assert_eq!(out, [1, 2, 3]);
    // Wraps: 2 left + 6 pushed = 8, the 7th is refused.
    assert_eq!(r.push(&[6, 7, 8, 9, 10, 11, 12]), 6);
    assert_eq!(r.len(), 8);
    assert_eq!(r.free(), 0);
    let mut all = [0u8; 10];
    assert_eq!(r.pop_into(&mut all), 8);
    assert_eq!(&all[..8], &[4, 5, 6, 7, 8, 9, 10, 11]);
    assert!(r.is_empty());
    r.push(&[1, 2]);
    r.clear();
    assert!(r.is_empty());
    assert_eq!(STAGING_BYTES, 7680);
}

#[test]
fn a_scrubbing_read_leaves_no_sample_in_the_ring() {
    // Depak check 4: what a reader took is erased from the ring at once,
    // across the wrap; a plain pop leaves it in the storage.
    let mut r: ByteRing<8> = ByteRing::new();
    r.push(&[1, 2, 3, 4, 5]);
    let mut out = [0u8; 3];
    assert_eq!(r.pop_scrub_into(&mut out), 3);
    assert_eq!(out, [1, 2, 3]);
    r.push(&[6, 7, 8, 9, 10, 11]);
    let mut all = [0u8; 8];
    assert_eq!(r.pop_scrub_into(&mut all), 8);
    assert_eq!(all, [4, 5, 6, 7, 8, 9, 10, 11]);
    assert!(r.storage_is_zero());
    let mut plain: ByteRing<8> = ByteRing::new();
    plain.push(&[9; 5]);
    plain.pop_into(&mut [0u8; 5]);
    assert!(!plain.storage_is_zero());
    plain.scrub();
    assert!(plain.storage_is_zero() && plain.is_empty());
}

/// `audio_query(CONTROLLER)`'s word, laid out by hand: state in bits 0-7,
/// the quarantine reason in bits 8-15.
#[test]
fn controller_word_layout_and_reason_codes() {
    // Quarantined (5) for stream-stop-timeout (code 7).
    assert_eq!(controller_word(5, 7), 0x0000_0000_0000_0705);
    // Running (4), no reason.
    assert_eq!(controller_word(4, 0), 0x0000_0000_0000_0004);
    assert_eq!(controller_word(0xff, 0xff), 0x0000_0000_0000_ffff);
    assert_eq!(quarantine_reason("irq-storm"), 1);
    assert_eq!(quarantine_reason("stream-stop-timeout"), 7);
    assert_eq!(quarantine_reason("capture-descriptor-error"), 9);
    assert_eq!(quarantine_reason("no-such-reason"), 255);
    assert_eq!(
        (
            QUERY_RESTARTS,
            QUERY_LAPS_LOST,
            QUERY_CONTROLLER,
            QUERY_LOG_DROPPED
        ),
        (5, 6, 7, 8)
    );
}

/// Every reason the driver quarantines with has a code (relay 911 item 6).
/// Literal reasons go through `reason!`, which refuses to build without a
/// code; this also checks that no `quarantine(` call passes anything but
/// `reason!(...)` or `stage_reason(...)`, and that every `Stage` label has
/// a code (the match below fails to build when a `Stage` is added).
#[test]
fn every_quarantine_call_site_has_a_reason_code() {
    let sources = [
        include_str!("../../../kernel/src/drivers/audio/hda.rs"),
        include_str!("../../../kernel/src/drivers/audio/hda/capture.rs"),
    ];
    let mut literals = 0;
    let mut stages = 0;
    for src in sources {
        for (i, _) in src.match_indices(".quarantine(") {
            let rest = &src[i + ".quarantine(".len()..];
            if let Some(lit) = rest.strip_prefix("reason!(\"") {
                let why = &lit[..lit.find('"').unwrap()];
                assert_ne!(quarantine_reason(why), 255, "no code for {why}");
                literals += 1;
            } else {
                assert!(
                    rest.starts_with("stage_reason("),
                    "a quarantine call passes something else: {}",
                    &rest[..rest.find(')').unwrap_or(rest.len())]
                );
                stages += 1;
            }
        }
    }
    assert!(
        literals >= 9 && stages >= 5,
        "{literals} literal and {stages} stage call sites"
    );
}

#[test]
fn every_stage_has_a_quarantine_code() {
    use super::hda_logic::{Stage, VerbError};
    let all = [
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
    for stage in all {
        // Exhaustive: a new `Stage` or `VerbError` breaks this match, so it
        // can't be left out of the list above.
        match stage {
            Stage::BadCapabilities
            | Stage::BarTooShort
            | Stage::QuiesceTimeout
            | Stage::ResetEnterTimeout
            | Stage::ResetExitTimeout
            | Stage::NoCodec
            | Stage::RingSizeUnsupported
            | Stage::RingBaseInvalid
            | Stage::CorbResetTimeout
            | Stage::RingStartTimeout
            | Stage::StreamResetTimeout
            | Stage::StreamBusy
            | Stage::StreamSetupInvalid
            | Stage::MalformedCodec
            | Stage::Verb(
                VerbError::Timeout
                | VerbError::Overrun
                | VerbError::Unexpected
                | VerbError::Invalid
                | VerbError::BadField
                | VerbError::Unfenced,
            ) => {}
        }
        let code = quarantine_reason(stage.label());
        assert_ne!(code, 255, "no code for {}", stage.label());
        assert_eq!(quarantine_label(code), Some(stage.label()));
    }
    // Chad's case: a runtime verb timeout quarantines as code 23, not 255.
    assert_eq!(quarantine_reason("verb-timeout"), 23);
    assert_eq!(controller_word(5, 23), 0x0000_0000_0000_1705);
    // Codes are unique.
    for (i, a) in QUARANTINE_REASONS.iter().enumerate() {
        assert_eq!(quarantine_reason(a), i as u8 + 1, "{a} listed twice");
    }
}

/// The last read-back word, laid out by hand.
#[test]
fn readback_word_layout_and_kinds() {
    // Pin control (3) on node 0x17: wanted 0x40, read 0x00.
    assert_eq!(readback_word(3, 0x17, 0x00, 0x40), 0x0000_0317_0000_0040);
    // Format (5) on node 0x02: wanted 0x0011, read 0x4011.
    assert_eq!(
        readback_word(5, 0x02, 0x4011, 0x0011),
        0x0000_0502_4011_0011
    );
    assert_eq!(readback_kind("pin-control"), 3);
    assert_eq!(readback_kind("nothing"), 255);
    assert_eq!((QUERY_READBACK_MISMATCHES, QUERY_LAST_READBACK), (9, 10));
    // Every kind the route reads back has a code.
    let codec = include_str!("../../../kernel/src/drivers/audio/codec_logic.rs");
    let mut seen = 0;
    for (i, _) in codec.match_indices("what: ") {
        let rest = &codec[i + "what: ".len()..];
        for (j, _) in rest[..rest.find(',').unwrap()].match_indices('"') {
            let lit = &rest[j + 1..];
            if let Some(end) = lit.find('"') {
                let w = &lit[..end];
                if !w.is_empty() && !w.contains(' ') {
                    assert_ne!(readback_kind(w), 255, "no code for {w}");
                    seen += 1;
                }
            }
        }
    }
    assert!(seen >= READBACK_KINDS.len(), "only {seen} kinds found");
}

#[test]
fn restarts_and_laps_lost_count_per_stream() {
    let mut q = Queue::new(supported());
    assert_eq!(q.query(QUERY_RESTARTS), Ok(0));
    q.commit_write(1920);
    q.start().unwrap();
    assert_eq!(q.query(QUERY_RESTARTS), Ok(0));
    // A START on a running stream is a no-op, not a restart.
    assert_eq!(q.start(), Ok(None));
    assert_eq!(q.query(QUERY_RESTARTS), Ok(0));
    q.lap_lost();
    assert_eq!(q.query(QUERY_LAPS_LOST), Ok(1));
    assert_eq!(q.state(), State::Xrun);
    // A lap lost on a stream that isn't running isn't counted.
    q.lap_lost();
    assert_eq!(q.query(QUERY_LAPS_LOST), Ok(1));
    q.commit_write(1920);
    q.start().unwrap();
    assert_eq!(q.query(QUERY_RESTARTS), Ok(1));
    // The controller's selectors are the driver's, not the queue's.
    assert_eq!(q.query(QUERY_CONTROLLER), Err(AbiError::Invalid));
    assert_eq!(q.query(QUERY_LOG_DROPPED), Err(AbiError::Invalid));

    let mut c = CaptureQueue::new(Config {
        rate_hz: 48_000,
        channels: 2,
        period_frames: 480,
        period_count: 4,
    });
    c.start().unwrap();
    c.lap_lost();
    assert_eq!(c.query(QUERY_LAPS_LOST), Ok(1));
    assert_eq!(c.query(QUERY_OVERRUNS), Ok(1));
    c.lap_lost();
    c.start().unwrap();
    c.start().unwrap();
    assert_eq!(c.query(QUERY_RESTARTS), Ok(1));
    assert_eq!(c.query(QUERY_CONTROLLER), Err(AbiError::Invalid));
}
