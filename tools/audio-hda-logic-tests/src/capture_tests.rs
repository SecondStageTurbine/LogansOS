// SPDX-License-Identifier: MPL-2.0
//! Rung 3 (capture): the capture config, the capture queue, the ADC route
//! and the microphone indicator, against hand-laid words and the exact 80E3
//! graph (`docs/NOTE-2026-12-05-lenovo-80e3-codec-facts.md`).

use super::abi_logic::*;
use super::codec_logic::*;
use super::indicator_logic as lamp;

/// Design §3.2's capture example: the playback fixture with byte 4 = 1.
const CAPTURE_CONFIG: [u8; 32] = [
    0x01, 0x00, 0x20, 0x00, // version 1, size 32
    0x01, 0x01, 0x02, 0x00, // capture, S16LE, 2 channels, reserved
    0x80, 0xbb, 0x00, 0x00, // 48,000 Hz
    0xe0, 0x01, 0x00, 0x00, // 480 frames per period
    0x04, 0x00, 0x00, 0x00, // 4 periods
    0x00, 0x00, 0x00, 0x00, // flags
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // reserved
];

const CFG: Config = Config {
    rate_hz: 48_000,
    channels: 2,
    period_frames: 480,
    period_count: 4,
};

#[test]
fn capture_parses_only_when_the_build_has_capture() {
    assert_eq!(
        parse_config_dir(&CAPTURE_CONFIG, false),
        Err(AbiError::NotSupported)
    );
    assert_eq!(
        parse_config_dir(&CAPTURE_CONFIG, true),
        Ok((DIRECTION_CAPTURE, CFG))
    );
    // The playback wrapper never accepts capture.
    assert_eq!(parse_config(&CAPTURE_CONFIG), Err(AbiError::NotSupported));
    // Mono capture is well formed but not supported.
    let mut mono = CAPTURE_CONFIG;
    mono[6] = 1;
    assert_eq!(parse_config_dir(&mono, true), Err(AbiError::NotSupported));
    // Malformed stays malformed.
    let mut bad = CAPTURE_CONFIG;
    bad[4] = 2;
    assert_eq!(parse_config_dir(&bad, true), Err(AbiError::Invalid));
    assert_eq!(encode_config(DIRECTION_CAPTURE, CFG), CAPTURE_CONFIG);
    assert_eq!(SYS_AUDIO_READ, 0x1D4);
}

#[test]
fn the_capture_ledger_balances_through_reads_overruns_stops_and_failure() {
    // PM ruling on the capture cell: every completed frame was read,
    // discarded by an explicit STOP or failure, or is still staged.
    let balanced = |q: &CaptureQueue| {
        let (c, r, d) = q.ledger();
        c == r + d + q.staged() as u64
    };
    let mut q = CaptureQueue::new(CFG);
    q.start().unwrap();
    for _ in 0..4 {
        q.period_done();
    }
    assert!(balanced(&q));
    // Overrun with staging full: staged stays readable, nothing lost.
    assert_eq!(q.period_done(), Some(CaptureStep::StopOverrun));
    assert!(balanced(&q));
    q.commit_read(480);
    q.commit_read(100);
    assert!(balanced(&q));
    assert_eq!(q.ledger(), (1920, 580, 0));
    // STOP discards what's left, and says so.
    q.stop();
    assert_eq!(q.ledger(), (1920, 580, 1340));
    assert!(balanced(&q));
    // Again, ending in a failure.
    q.start().unwrap();
    q.period_done();
    q.fail();
    assert_eq!(q.ledger(), (2400, 580, 1820));
    assert!(balanced(&q));
    // A stream that ends with frames staged: they are discarded.
    let mut q = CaptureQueue::new(CFG);
    q.start().unwrap();
    q.period_done();
    q.discard_staged();
    assert_eq!(q.ledger(), (480, 0, 480));
    // The control: a period lost unaccounted breaks the balance.
    let mut q = CaptureQueue::new(CFG);
    q.start().unwrap();
    q.period_done();
    q.period_done();
    q.debug_lose(480);
    assert!(!balanced(&q));
    // The other control: an overrun counted without a stop.
    let mut q = CaptureQueue::new(CFG);
    q.debug_count_overrun();
    assert_eq!(q.query(QUERY_OVERRUNS), Ok(1));
    assert_eq!(q.state(), State::Stopped);
}

#[test]
fn the_capture_queue_stages_finished_periods_and_stops_on_overrun() {
    let mut q = CaptureQueue::new(CFG);
    assert_eq!(q.read_span(480), Err(AbiError::Again));
    assert_eq!(q.period_done(), None); // not running
    assert_eq!(q.start(), Ok(true));
    assert_eq!(q.start(), Ok(false));
    for p in 0..4 {
        assert_eq!(q.period_done(), Some(CaptureStep::Stage(p)));
    }
    assert_eq!(q.staged(), 1920);
    // A fifth finished period with staging full: overrun, the hardware
    // stops, what's staged stays readable.
    assert_eq!(q.period_done(), Some(CaptureStep::StopOverrun));
    assert_eq!(q.state(), State::Xrun);
    assert_eq!(q.query(QUERY_OVERRUNS), Ok(1));
    assert_eq!(q.query(QUERY_COMPLETED_FRAMES), Ok(1920));
    assert_eq!(q.read_span(1000), Ok((480, 1920)));
    q.commit_read(480);
    assert_eq!(q.read_span(100), Ok((100, 400)));
    assert_eq!(q.read_span(0), Ok((0, 0)));
    assert_eq!(q.read_span(u64::MAX), Err(AbiError::Invalid));
    // An explicit START restarts at period 0.
    assert_eq!(q.start(), Ok(true));
    assert_eq!(q.next_period(), 0);
    // A lost lap stops at once.
    q.lap_lost();
    assert_eq!(q.state(), State::Xrun);
    assert_eq!(q.query(QUERY_OVERRUNS), Ok(2));
    q.stop();
    assert_eq!((q.state(), q.staged()), (State::Stopped, 0));
    q.fail();
    assert_eq!(q.start(), Err(AbiError::Invalid));
    assert_eq!(q.query(QUERY_UNDERRUNS), Ok(0));
}

fn w(nid: u8, caps: u32, pin_caps: u32, config: u32, amp_in: u32, conn: &[u8]) -> Widget {
    Widget {
        nid,
        caps,
        pin_caps,
        config,
        pcm: 0,
        amp_out: 0,
        amp_in,
        conn: conn.to_vec(),
    }
}

/// The emulated `hda-duplex`: ADC 4 <- line-in pin 5 (jack), as the
/// R2A inventory printed it.
fn duplex() -> Vec<Widget> {
    // The ADC overrides its format (caps bit 4): it carries its own PCM word.
    let mut adc = w(0x04, 0x0010_011b, 0, 0, 0x8003_4a4a, &[0x05]);
    adc.pcm = 0x0002_0060;
    vec![adc, w(0x05, 0x0040_0001, 0x20, 0x0080_5020, 0, &[])]
}

const CX_PCM: u32 = 0x000e_0160;

/// The 80E3's capture side, exact from the codec note.
fn cx_capture() -> Vec<Widget> {
    let adc_in = 0x8003_504a;
    let pin_in = 0x002f_0300;
    let mut adc13 = w(0x13, 0x0010_0d1b, 0, 0, adc_in, &[0x18, 0x1a, 0x19]);
    let mut adc14 = w(0x14, 0x0010_0d1b, 0, 0, adc_in, &[0x19, 0x1a, 0x15]);
    adc13.pcm = CX_PCM;
    adc14.pcm = CX_PCM;
    vec![
        adc13,
        adc14,
        w(0x15, 0x0020_050b, 0, 0, 0x8003_4a4a, &[0x10, 0x11]),
        w(0x18, 0x0040_048b, 0x1124, 0x40f0_01f0, pin_in, &[]),
        w(0x19, 0x0040_048b, 0x1124, 0x04a1_1030, pin_in, &[]),
        w(0x1a, 0x0040_048b, 0x0020, 0x95a7_0120, pin_in, &[]),
    ]
}

#[test]
fn the_duplex_capture_route_is_adc_4_from_line_in_5() {
    let g = duplex();
    let r = find_capture_route(&g, 0x0002_0060).unwrap();
    assert_eq!((r.adc, r.pin, r.pin_device), (0x04, 0x05, DEVICE_LINE_IN));
    assert_eq!(r.pin_control, PIN_CONTROL_IN);
    let amps = capture_amps(&g, &r, 0);
    assert_eq!(amps, [(0x04, false, 0, 0x4a)]);
    let v = capture_setup_verbs(0, 1, &g, &r, &amps, 0x0011, 2).unwrap();
    assert_eq!(
        v,
        [
            0x0017_0500, // AFG D0
            0x0043_70ca, // ADC 4 in amp index 0, both, muted at 0x4a
            0x0057_0720, // pin 5 SetPinControl IN
            0x0042_0011, // ADC 4 format 48 kHz S16 stereo
            0x0047_0620, // ADC 4 stream tag 2 channel 0
        ]
    );
    assert_eq!(
        capture_release_verbs(0, &r, &amps).unwrap(),
        [0x0043_70ca, 0x0057_0700, 0x0047_0600]
    );
}

#[test]
fn the_80e3_records_from_its_internal_mic_through_adc_0x13() {
    // ADC 0x13 lists 0x18 (nothing attached), 0x1a (internal mic, the
    // firmware's selection), 0x19 (jack mic). The internal mic wins: no
    // VREF (its pin caps offer none).
    let g = cx_capture();
    let r = find_capture_route(&g, CX_PCM).unwrap();
    assert_eq!((r.adc, r.pin, r.pin_device), (0x13, 0x1a, DEVICE_MIC_IN));
    assert_eq!(r.hops[0].index, 1);
    assert_eq!(r.pin_control, PIN_CONTROL_IN);
    let amps = capture_amps(&g, &r, 0);
    // ADC 0x13 in amp at input 1, 0 dB = step 0x4a; pin 0x1a in amp at 0 dB
    // = step 0 (no boost).
    assert_eq!(amps, [(0x13, false, 1, 0x4a), (0x1a, false, 0, 0)]);
    let v = capture_setup_verbs(0, 1, &g, &r, &amps, 0x0011, 2).unwrap();
    assert_eq!(
        v,
        [
            0x0017_0500, // AFG D0
            0x0137_0500, // ADC 0x13 D0 (power control)
            0x01a7_0500, // pin 0x1a D0 (power control)
            0x0137_0101, // ADC 0x13 select input 1 (0x1a)
            0x0133_71ca, // ADC 0x13 in amp index 1 muted at 0x4a
            0x01a3_7080, // pin 0x1a in amp muted at step 0
            0x01a7_0720, // pin 0x1a IN
            0x0132_0011, // ADC 0x13 format
            0x0137_0620, // ADC 0x13 stream tag 2
        ]
    );
    // Without the internal mic, the jack mic, with VREF 80% (its caps offer
    // it).
    let mut g = cx_capture();
    g.retain(|x| x.nid != 0x1a);
    let r = find_capture_route(&g, CX_PCM).unwrap();
    assert_eq!(r.pin, 0x19);
    assert_eq!(r.pin_control, PIN_CONTROL_IN | PIN_CONTROL_VREF_80);
    // No usable pin: no route (a digital-only graph refuses by name).
    let mut g = cx_capture();
    g.retain(|x| x.nid != 0x1a && x.nid != 0x19);
    assert_eq!(find_capture_route(&g, CX_PCM), None);
}

#[test]
fn the_indicator_strip_sits_in_the_corner_and_draws_only_two_colours() {
    assert_eq!(lamp::strip(1366, 768), Some((1366 - 56 - 4, 4, 56, 20)));
    assert_eq!(lamp::strip(60, 768), None);
    assert_eq!(lamp::strip(1366, 20), None);
    let mut white = 0;
    for dy in 0..lamp::STRIP_H {
        for dx in 0..lamp::STRIP_W {
            let px = lamp::pixel(dx, dy);
            assert!(px == lamp::RED || px == lamp::WHITE);
            white += (px == lamp::WHITE) as usize;
        }
    }
    // The dot (36 px) and the letters: visibly more than a dot.
    assert!(white > 36 + 60, "white pixels: {white}");
    // The corners are red (a solid block).
    assert_eq!(lamp::pixel(0, 0), lamp::RED);
    assert_eq!(lamp::pixel(lamp::STRIP_W - 1, lamp::STRIP_H - 1), lamp::RED);
    assert_eq!(lamp::pixel(5, 7), lamp::WHITE); // the dot
}

#[test]
fn the_indicator_is_visible_only_once_its_latest_request_was_drawn() {
    let mut l = lamp::Lamp::new();
    assert!(!l.visible());
    let g1 = l.request();
    assert!(!l.visible());
    l.drawn(g1);
    assert!(l.visible());
    // A new request isn't visible until it is drawn.
    let g2 = l.request();
    assert!(!l.visible());
    l.drawn(g1); // a stale draw doesn't count
    assert!(!l.visible());
    l.drawn(g2);
    assert!(l.visible());
    l.off();
    assert!(!l.visible() && !l.on());
    // A draw after off doesn't turn it back on.
    l.drawn(g2 + 1);
    assert!(!l.visible());
}

// --- capture positions -----------------------------------------------------------------------

const PB: u32 = 1920;
const FIFO: u32 = 256;

#[test]
fn capture_done_counts_nothing_at_start() {
    // The QEMU regression: LPIB 0 at START, held back by the FIFO, must not
    // read as three periods done.
    assert_eq!(super::hda_logic::capture_done(0, FIFO, PB, 4, 0), 0);
    assert_eq!(super::hda_logic::capture_done(FIFO, FIFO, PB, 4, 0), 0);
}

#[test]
fn capture_done_waits_for_the_fifo_past_a_period_end() {
    use super::hda_logic::capture_done;
    assert_eq!(capture_done(PB, FIFO, PB, 4, 0), 0);
    assert_eq!(capture_done(PB + FIFO - 1, FIFO, PB, 4, 0), 0);
    assert_eq!(capture_done(PB + FIFO, FIFO, PB, 4, 0), 1);
    assert_eq!(capture_done(3 * PB + FIFO, FIFO, PB, 4, 0), 3);
    // Counted from `next`: periods 0 and 1 already taken.
    assert_eq!(capture_done(3 * PB + FIFO, FIFO, PB, 4, 2), 1);
    assert_eq!(capture_done(2 * PB + 10, FIFO, PB, 4, 2), 0);
}

#[test]
fn capture_done_across_the_wrap() {
    use super::hda_logic::capture_done;
    // Period 3 ends at the ring's end (7,680): LPIB has wrapped to 100,
    // still inside the FIFO hold-back, so nothing yet.
    assert_eq!(capture_done(100, FIFO, PB, 4, 3), 0);
    assert_eq!(capture_done(FIFO, FIFO, PB, 4, 3), 1);
    // Periods 3 and 0 done.
    assert_eq!(capture_done(PB + FIFO, FIFO, PB, 4, 3), 2);
    // LPIB beyond the ring is taken modulo it.
    assert_eq!(capture_done(4 * PB + PB + FIFO, FIFO, PB, 4, 0), 1);
}

#[test]
fn capture_done_refuses_nonsense_geometry() {
    use super::hda_logic::capture_done;
    assert_eq!(capture_done(5000, FIFO, 0, 4, 0), 0);
    assert_eq!(capture_done(5000, FIFO, PB, 0, 0), 0);
    assert_eq!(capture_done(5000, FIFO, PB, 4, 4), 0);
    assert_eq!(capture_done(5000, u32::MAX, PB, 4, 0), 0);
    assert_eq!(capture_done(5000, FIFO, u32::MAX, 4, 0), 0);
}

// --- the privacy ordering record ----------------------------------------------------------------

#[test]
fn ordering_accepts_the_rule() {
    // open (zeroed), shown, run, stop: clear, zeroed, off.
    assert_eq!(lamp::ordering(b"ZSRCZO"), Ok(()));
    // Refused (not shown), then a real run.
    assert_eq!(lamp::ordering(b"ZSXOSRCZO"), Ok(()));
    // An overrun stops and zeroes the ring, the indicator stays on; STOP
    // later turns it off.
    assert_eq!(lamp::ordering(b"ZSRCZCZO"), Ok(()));
    assert_eq!(lamp::ordering(b""), Ok(()));
}

#[test]
fn ordering_refuses_each_break() {
    // RUN without the indicator shown.
    assert_eq!(lamp::ordering(b"ZR"), Err(1));
    // RUN after the indicator went off.
    assert_eq!(lamp::ordering(b"SOR"), Err(2));
    // Off before RUN read back clear.
    assert_eq!(lamp::ordering(b"SRO"), Err(2));
    // Off with RUN clear but the ring not zeroed.
    assert_eq!(lamp::ordering(b"SRCO"), Err(3));
    // Zeroing while RUN is set.
    assert_eq!(lamp::ordering(b"SRZ"), Err(2));
    // A zero from before the stop doesn't count.
    assert_eq!(lamp::ordering(b"ZSRZCO"), Err(3));
    // Ended running, or with the indicator on.
    assert_eq!(lamp::ordering(b"SR"), Err(2));
    assert_eq!(lamp::ordering(b"S"), Err(1));
    // Overflow / unknown.
    assert_eq!(lamp::ordering(b"S?"), Err(1));
}

// --- source guards: the lock discipline and the indicator ordering ------------------------------

const HDA_RS: &str = include_str!("../../../kernel/src/drivers/audio/hda.rs");
const CAPTURE_RS: &str = include_str!("../../../kernel/src/drivers/audio/hda/capture.rs");
const INDICATOR_RS: &str = include_str!("../../../kernel/src/drivers/audio/indicator.rs");

/// `src` as a capture build compiles it: every item or statement under
/// `#[cfg(not(feature = "audio-capture"))]` removed (to its `;` or its
/// matching `}`).
fn capture_build(src: &str) -> String {
    let attr = "#[cfg(not(feature = \"audio-capture\"))]";
    let mut out = String::new();
    let mut rest = src;
    while let Some(i) = rest.find(attr) {
        out.push_str(&rest[..i]);
        let after = &rest[i + attr.len()..];
        let mut depth = 0usize;
        let mut end = after.len();
        for (k, c) in after.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = k + 1;
                        break;
                    }
                }
                ';' if depth == 0 => {
                    end = k + 1;
                    break;
                }
                _ => {}
            }
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// The body of `fn <name>` in `src` (to its first line that is exactly `}`).
fn body<'a>(src: &'a str, signature: &str) -> &'a str {
    let start = src
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let rest = &src[start..];
    let end = rest.find("\n}\n").expect("function end");
    &rest[..end]
}

/// Code only: `//` comments dropped, so a guard never matches prose.
fn code(src: &str) -> String {
    src.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_driver_lock_is_held_with_interrupts_off() {
    // CP-37 (rung 3): syscalls take CTRL at IF=0 and the service thread from
    // a preemptible thread; a plain spinlock deadlocked the capture cell.
    assert!(HDA_RS.contains("static CTRL: IrqSafeMutex<Option<Controller>>"));
    assert!(!HDA_RS.contains("static CTRL: SwitchMutex"));
}

#[test]
fn the_framebuffer_lock_is_never_taken_under_the_driver_lock() {
    // The compositor holds the framebuffer lock with interrupts on and can be
    // preempted (CP-56): the driver never touches it; the indicator draws only
    // in `sync`, called with interrupts on and no driver lock held.
    assert!(!code(HDA_RS).contains("fb::"));
    assert!(!code(CAPTURE_RS).contains("fb::"));
    let indicator = code(INDICATOR_RS);
    // Two: `sync` and `show`, both run with interrupts on and no driver lock.
    assert_eq!(indicator.matches("fb::").count(), 2);
    assert!(body(&indicator, "pub fn sync()").contains("fb::mic_sync"));
    assert!(body(&indicator, "pub fn show()").contains("fb::mic_sync_checked"));
    assert!(!body(&indicator, "pub fn hide()").contains("sync()"));
    // The capture module shows and syncs only with interrupts on, outside
    // the lock: in `control`, before and after `control_locked`.
    let capture = code(CAPTURE_RS);
    assert_eq!(capture.matches("indicator::show").count(), 1);
    assert_eq!(capture.matches("indicator::sync").count(), 1);
    let control = body(&capture, "pub(super) fn control(");
    assert!(control.contains("with_interrupts_enabled(indicator::show)"));
    assert!(control.contains("with_interrupts_enabled(indicator::sync)"));
    assert!(!control.contains("CTRL.lock()"));
    // The strip has its own thread, which takes no driver lock; the service
    // thread never draws it (a framebuffer wait there starved capture into
    // a lost lap: the capture cell, 2026-12-13).
    let service = code(body(HDA_RS, "extern \"C\" fn service_thread()"));
    assert!(!service.contains("indicator::sync"));
    let strip = code(body(HDA_RS, "extern \"C\" fn mic_strip_thread()"));
    assert!(strip.contains("super::indicator::sync()"));
    assert!(!strip.contains("CTRL.lock()"));
    assert!(code(HDA_RS).contains("crate::sched::spawn(\"hda-mic-strip\", mic_strip_thread);"));
}

#[test]
fn no_capture_dma_before_the_indicator_and_no_indicator_off_before_stop() {
    let capture = code(CAPTURE_RS);
    // RUN is written in exactly one place, after the visibility check
    // (the other mention is the report's read).
    let run_write = "bit::SD_CTL_RUN | bit::SD_CTL_DEIE";
    assert_eq!(capture.matches(run_write).count(), 1);
    assert_eq!(capture.matches("bit::SD_CTL_RUN").count(), 2);
    let locked = body(&capture, "fn control_locked(");
    let check = locked
        .find("if !shown || !indicator::visible()")
        .expect("check");
    let run = locked.find(run_write).expect("run");
    assert!(check < run);
    // The microphone is proven quiet only by hardware (Janus F1): the flag
    // drops just before the RUN write and rises only after RUN read back
    // clear and the ring was zeroed. The indicator goes off in exactly one
    // place, `hide_if_quiet`, which checks that flag; no path hides on a
    // queue state ("not running" is not "quiet").
    assert_eq!(capture.matches("indicator::hide()").count(), 1);
    assert!(body(&capture, "fn hide_if_quiet(").contains("indicator::hide()"));
    assert!(body(&capture, "fn hide_if_quiet(").contains("if MIC_QUIET.load("));
    assert_eq!(capture.matches("mark_live();").count(), 1);
    assert!(locked.find("mark_live()").unwrap() < run);
    // `mark_quiet` is called only right after a ring zero that followed a
    // stop read back clear: in `hw_stop`, `hw_stop_keep_staging` and the
    // controller stop when every engine read back stopped.
    assert_eq!(capture.matches("mark_quiet();").count(), 3);
    for f in ["fn hw_stop(", "fn hw_stop_keep_staging("] {
        let b = body(&capture, f);
        let ok = b.find("if stopped {").expect(f);
        assert!(ok < b.find("zero_ring(ctrl);").unwrap(), "{f}");
        assert!(
            b.find("zero_ring(ctrl);").unwrap() < b.find("mark_quiet();").unwrap(),
            "{f}"
        );
    }
    let stopped = body(&capture, "pub(super) fn controller_stopped(");
    let ok = stopped
        .find("if engines_stopped {")
        .expect("engines_stopped");
    assert!(ok < stopped.find("zero_ring(ctrl);").unwrap());
    assert!(stopped.find("zero_ring(ctrl);").unwrap() < stopped.find("mark_quiet();").unwrap());
    assert!(stopped.find("mark_quiet();").unwrap() < stopped.find("hide_if_quiet()").unwrap());
    // Staging is scrubbed in the controller stop whatever the engines did
    // (Janus F2), before the quiet check.
    assert!(stopped.find("staging.scrub()").unwrap() < ok);
    // The stop path and the START failure paths hide only through the check.
    let stop = body(&capture, "fn stop_and_hide(");
    assert!(stop.find("hw_stop(ctrl, cap, site)").unwrap() < stop.find("hide_if_quiet()").unwrap());
    // Depak relay 742, item 3: a refused START discards what an XRUN left
    // staged before the indicator can go off.
    let refused = locked
        .find("capture refused: indicator not shown")
        .expect("refusal");
    let tail = &locked[refused..];
    let stop = tail.find("slot.queue.stop();").expect("discard");
    let scrub = tail.find("slot.staging.scrub();").expect("scrub");
    assert!(stop < tail.find("hide_if_quiet()").unwrap());
    assert!(scrub < tail.find("hide_if_quiet()").unwrap());
    let settle = body(&capture, "fn settle_indicator(");
    assert!(settle.contains("hide_if_quiet()"));
    assert!(!settle.contains("running"));
    // `hw_stop` clears staging and zeroes the ring only once RUN read back
    // clear.
    let hw = body(&capture, "fn hw_stop(");
    assert!(hw.find("capture_stream_stop(").unwrap() < hw.find("if stopped {").unwrap());
    assert!(hw.find("if stopped {").unwrap() < hw.find("zero_ring(ctrl)").unwrap());
    // ... while staging (private CPU memory) is scrubbed whatever the stop
    // did, and only with the volatile scrub.
    assert!(hw.find("staging.scrub()").unwrap() < hw.find("if stopped {").unwrap());
    assert!(body(&capture, "fn capture_stream_stop(").contains("logic::stream_stop"));
}

#[test]
fn the_canary_is_laid_before_run_and_read_before_the_zero() {
    // Depak F4: the canary means something only if it is in the ring at
    // START and a period is copied out before its slot is zeroed. A removed
    // fill or a reversed copy and zero fails here.
    let capture = code(CAPTURE_RS);
    let locked = body(&capture, "fn control_locked(");
    let fill = locked
        .find("write_bytes(pcm.as_mut_ptr(), CANARY, PCM_BYTES)")
        .expect("canary fill");
    assert!(locked[..fill].contains("DEBUG_CANARY.load("));
    assert!(fill < locked.find("bit::SD_CTL_RUN | bit::SD_CTL_DEIE").unwrap());
    let stage = body(&capture, "fn stage_period(");
    let copy = stage.find("copy_nonoverlapping(").expect("copy");
    let zero = stage
        .find("write_bytes(pcm.as_mut_ptr().add(off), 0")
        .expect("zero");
    let check = stage.find("period.contains(&CANARY)").expect("check");
    let push = stage.find("staging.push(&period)").expect("push");
    assert!(copy < zero && zero < check && check < push);
    // ... and the stack copy is erased after it was staged.
    let scrub = stage.rfind("period.fill(0);").expect("scrub");
    assert!(push < scrub && scrub < stage.rfind("black_box(&period)").expect("kept"));
    // A reader's bytes leave the ring as they are read.
    assert!(capture.contains("staging.pop_scrub_into("));
    assert!(!capture.contains("staging.pop_into("));
}

#[test]
fn microphone_authority_stays_with_the_process_it_was_installed_in() {
    // Depak F5: the capture root carries no GRANT or DERIVE, and spawn,
    // grant and derive each refuse the cap and its streams by kind.
    let process = code(include_str!("../../../kernel/src/sched/process.rs"));
    let root = body(&process, "pub fn root_audio_capture_cap(");
    assert!(root.contains("meta_rights::USE | meta_rights::REVOKE,"));
    assert!(!root.contains("meta_rights::GRANT") && !root.contains("meta_rights::DERIVE"));
    let kind = body(&process, "pub fn is_capture_authority(");
    assert!(kind.contains("Handle::AudioCapture { .. } => true"));
    assert!(kind.contains("stream.is_capture()"));
    let derive = body(&process, "pub fn derive_handle(");
    let refused = derive
        .find("if is_capture_authority(&parent)")
        .expect("derive refusal");
    assert!(refused < derive.find("has_meta(meta_rights::DERIVE)").unwrap());
    let syscall = code(include_str!("../../../kernel/src/arch/x86_64/syscall.rs"));
    let spawn = body(&syscall, "fn sys_spawn_impl(");
    let refused = spawn
        .find("Some(h) if process::is_capture_authority(&h) => return Err(EPERM)")
        .expect("spawn refusal");
    assert!(
        refused
            < spawn
                .find("Some(h) if h.rights().has_meta(meta_rights::GRANT)")
                .unwrap()
    );
    let grant = body(&syscall, "fn sys_grant_impl(");
    assert!(grant.contains("if process::is_capture_authority(&source)"));
    // Depak relay 742: the second grant syscall, and the install every grant
    // goes through.
    let try_grant = body(&syscall, "fn sys_try_grant_impl(");
    assert!(try_grant.contains("if process::is_capture_authority(&source)"));
    let install = body(&process, "pub fn complete_grant(");
    assert!(install.contains("if is_capture_authority(&source)"));
}

#[test]
fn split_span_never_returns_a_strip_pixel_and_drops_nothing_else() {
    // Relay 762: every span store of a capture build goes through
    // `split_span`. Exhaustive on a small screen: each column of each row
    // is returned exactly when it is outside the kept rectangle.
    use crate::indicator_logic::{in_keep, split_span};
    for keep in [
        None,
        Some((5usize, 2usize, 4usize, 3usize)),
        Some((0, 0, 3, 1)),
        Some((7, 4, 5, 2)),
    ] {
        for y in 0..8 {
            for x0 in 0..=12 {
                for x1 in x0..=12 {
                    let parts = split_span(keep, y, x0, x1);
                    for x in 0..12 {
                        let got = parts.iter().filter(|(a, b)| *a <= x && x < *b).count();
                        let want = usize::from(x0 <= x && x < x1 && !in_keep(keep, x, y));
                        assert_eq!(got, want, "{keep:?} y={y} {x0}..{x1} x={x}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_watchdog_never_writes_the_strip_even_if_capture_starts_mid_paint() {
    // Janus relay 762, item 2: the paint used to sample the indicator once.
    // Replay his sequence on a 1024x80 screen (four watchdog lines reach
    // rows 12..75; the strip is rows 4..23): the paint begins with the
    // indicator off, a START on another CPU draws the strip part-way
    // through, and the paint resumes. The strip must be intact at the end.
    use crate::indicator_logic as lamp;
    use crate::watchdog_paint_logic as wd;
    let (w, h) = (1024usize, 80usize);
    let (sx, sy, sw, sh) = lamp::strip(w, h).unwrap();
    let draw_strip = |fb: &mut Vec<u32>| {
        for dy in 0..sh {
            for dx in 0..sw {
                fb[(sy + dy) * w + sx + dx] = lamp::pixel(dx, dy);
            }
        }
    };
    let intact = |fb: &Vec<u32>| {
        (0..sh).all(|dy| (0..sw).all(|dx| fb[(sy + dy) * w + sx + dx] == lamp::pixel(dx, dy)))
    };
    let text = [b'#'; 192];
    let lines: Vec<(&[u8], usize)> = (0..4).map(|_| (&text[..], 192)).collect();
    let glyph = |_: u8| [0xffu8; 16];
    let run = |keep: lamp::Keep| {
        let mut fb = vec![0u32; w * h];
        let mut stores = 0usize;
        wd::paint(w, h, &lines, &glyph, keep, &mut |x, y, v| {
            stores += 1;
            if stores == 1000 {
                // The other CPU's START: strip drawn and read back.
                draw_strip(&mut fb);
                assert!(intact(&fb));
            }
            fb[y * w + x] = v;
        });
        assert!(
            stores > 1000,
            "the paint must still be running when capture starts"
        );
        intact(&fb)
    };
    assert!(run(wd::keep(w, h)), "the watchdog covered a live strip");
    // With the skip removed (no rectangle kept) the same sequence covers it.
    assert!(!run(None));
}

#[test]
fn every_framebuffer_writer_keeps_the_microphone_strip() {
    // Janus F3 (relays 712, 741): while the indicator is on, no framebuffer
    // writer covers its strip. The writers are listed in one place, the
    // `fb-store:` lines in `fb/mod.rs`; this test holds the list complete.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src");
    let fb_src = std::fs::read_to_string(root.join("drivers/fb/mod.rs")).unwrap();
    let listed: Vec<(String, String, String)> = fb_src
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("// fb-store: "))
        .map(|l| {
            let f: Vec<&str> = l.split(" | ").map(str::trim).collect();
            (f[0].to_string(), f[1].to_string(), f[2].to_string())
        })
        .collect();
    assert!(listed.len() >= 12, "the fb-store list is missing");

    // 1. Only `fb/mod.rs`, `watchdog.rs` and `main.rs` touch the address,
    //    and `main.rs` only to print it.
    let markers = [
        "framebuffer.address()",
        "FB_BASE",
        "publish_framebuffer",
        "base.as_ptr()",
    ];
    let mut touching = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = code(&std::fs::read_to_string(&path).unwrap());
                if markers.iter().any(|m| text.contains(m)) {
                    let rel = path
                        .strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    touching.push((rel, text));
                }
            }
        }
    }
    let mut names: Vec<&str> = touching.iter().map(|(r, _)| r.as_str()).collect();
    names.sort();
    assert_eq!(names, ["drivers/fb/mod.rs", "main.rs", "watchdog.rs"]);
    let main = &touching.iter().find(|(r, _)| r == "main.rs").unwrap().1;
    for (i, _) in main.match_indices("framebuffer.address()") {
        assert!(
            main[i..].starts_with("framebuffer.address() as usize"),
            "main.rs uses the address"
        );
    }

    // 2. In the two writer files, every raw store site of the capture
    //    build lies in a function listed `store`, `strip`, `boot` or
    //    `logic`; a `keep` writer has none and stores through a primitive;
    //    every listed function exists.
    let stores = ["write_volatile(", "ptr::copy(", ".fill(", "write_bytes("];
    for file in ["drivers/fb/mod.rs", "watchdog.rs"] {
        let full = &touching.iter().find(|(r, _)| r == file).unwrap().1;
        let text = capture_build(full);
        let mine: Vec<&(String, String, String)> =
            listed.iter().filter(|(f, _, _)| f == file).collect();
        let mut current = String::new();
        for line in text.lines() {
            let t = line.trim_start();
            if [
                "fn ",
                "pub fn ",
                "unsafe fn ",
                "pub unsafe fn ",
                "const fn ",
                "pub const fn ",
            ]
            .iter()
            .any(|p| t.starts_with(p))
            {
                current = t.to_string();
            }
            let deref_store = t.starts_with('*') && t.contains(" = ");
            if stores.iter().any(|p| line.contains(p)) || deref_store {
                let entry = mine
                    .iter()
                    .find(|(_, sig, _)| current.starts_with(sig.as_str()));
                match entry {
                    Some((_, _, kind))
                        if ["store", "strip", "boot", "logic"].contains(&kind.as_str()) => {}
                    Some((_, sig, kind)) => panic!("a raw store in `{kind}` writer {sig}: {t}"),
                    None => panic!("unlisted framebuffer store in {file}: {current}"),
                }
            }
        }
        let text = text + "\n";
        for (_, sig, kind) in &mine {
            let b = body(&text, sig);
            match kind.as_str() {
                "store" => assert!(
                    b.contains("split_span(mic_keep(s)") || b.contains("in_keep(mic_keep(s)"),
                    "{sig}: a primitive that doesn't decide the strip itself"
                ),
                "keep" => assert!(
                    b.contains("fill_row_keep(")
                        || b.contains("store_px(")
                        || b.contains("copy_span("),
                    "{sig}: a writer that doesn't store through a primitive"
                ),
                "logic" => assert!(b.contains("watchdog_paint_logic::keep(width, height)")),
                "strip" | "boot" => {}
                other => panic!("{sig}: unknown kind {other}"),
            }
        }
    }
    let fb = code(&fb_src);
    assert!(body(&fb, "fn mic_keep(").contains("indicator::is_on()"));
    let present = body(&fb, "pub fn with_present<");
    assert!(present.find("let r = f(").unwrap() < present.find("draw_mic(s, true)").unwrap());
}

#[test]
fn no_image_a_user_runs_holds_the_capture_root() {
    // As for playback (PM decision A): the capture root goes only to a
    // neo-test fixture or the Lenovo bring-up step, never into the product
    // image. Giving capture to a product process is the wake-word rung's
    // decision (D3).
    let cargo = include_str!("../../../kernel/Cargo.toml");
    let main = include_str!("../../../kernel/src/main.rs");
    assert!(main.contains(
        "#[cfg(all(feature = \"audio-capture-root\", feature = \"product\"))]\ncompile_error!("
    ));
    let mut pullers = Vec::new();
    for line in cargo.lines().filter(|l| !l.trim_start().starts_with('#')) {
        let Some((name, deps)) = line.split_once(" = [") else {
            continue;
        };
        if deps.contains("\"audio-capture-root\"") || deps.contains("\"audio-bringup-capture\"") {
            let name = name.trim();
            assert!(
                name.starts_with("neo-test-audio-hda-") || name == "audio-bringup-capture",
                "`{name}` pulls the capture root"
            );
            pullers.push(name);
        }
    }
    assert!(pullers.contains(&"audio-bringup-capture"));
    let start = cargo.find("\nproduct = [").expect("product feature");
    let product = &cargo[start..];
    let product = &product[..product.find(']').expect("product list end")];
    assert!(!product.contains("audio-capture") && !product.contains("audio-bringup"));
}

// --- R3B: the decimator's measured response -----------------------------------------------------

/// Amplitude of `freq` in 16 kHz `y`, by a floating-point DFT over whole
/// samples (an oracle independent of the integer code under test).
fn amplitude_16k(y: &[i16], freq: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, &v) in y.iter().enumerate() {
        let a = 2.0 * core::f64::consts::PI * freq * n as f64 / 16_000.0;
        re += v as f64 * a.cos();
        im += v as f64 * a.sin();
    }
    2.0 * (re * re + im * im).sqrt() / y.len() as f64
}

/// A 48 kHz stereo tone (both channels), amplitude `amp`, as S16LE bytes.
fn tone_48k(freq: f64, amp: f64, frames: usize) -> Vec<u8> {
    let mut b = Vec::with_capacity(frames * 4);
    for n in 0..frames {
        let v =
            (amp * (2.0 * core::f64::consts::PI * freq * n as f64 / 48_000.0).sin()).round() as i16;
        b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

fn decimate(pcm: &[u8]) -> Vec<i16> {
    let mut d = super::audio_resample::Decimator::new();
    let mut out = vec![0i16; pcm.len() / 12 + 1];
    let (n, dropped) = d.process(pcm, &mut out);
    assert_eq!(dropped, 0);
    out.truncate(n);
    // Drop the filter's start-up (63 taps = 21 outputs).
    out.split_off(32)
}

#[test]
fn decimator_passband_keeps_level_to_6khz() {
    // 0.5 dB = a factor of 0.944..1.059. Each tone is a whole number of
    // cycles over the 16 kHz window, so the DFT bin is exact.
    for f in [500.0, 1000.0, 3000.0, 6000.0] {
        let y = decimate(&tone_48k(f, 16_000.0, 48_096));
        let y = &y[..15_936];
        let a = amplitude_16k(y, f);
        assert!(
            (16_000.0 * 0.944..=16_000.0 * 1.059).contains(&a),
            "{f} Hz: {a}"
        );
    }
}

#[test]
fn decimator_removes_what_would_fold_into_the_passband() {
    // 10, 12 and 15 kHz fold to 6, 4 and 1 kHz at 16 kHz: each must come
    // out at least 60 dB (a factor of 1,000) below its input level.
    for (f, alias) in [
        (10_000.0, 6_000.0),
        (12_000.0, 4_000.0),
        (15_000.0, 1_000.0),
    ] {
        let y = decimate(&tone_48k(f, 30_000.0, 48_096));
        let y = &y[..15_936];
        let a = amplitude_16k(y, alias);
        assert!(a <= 30.0, "{f} Hz folds to {alias} Hz at {a}");
    }
}

/// The taps' own response at `f` Hz (48 kHz), in dB relative to DC, by a
/// float DFT of the committed table (the generator's measurement, made here
/// so the documented limits are asserted, not just claimed).
fn taps_db(f: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, &t) in super::audio_resample::TAPS.iter().enumerate() {
        let a = 2.0 * core::f64::consts::PI * f * n as f64 / 48_000.0;
        re += t as f64 * a.cos();
        im += t as f64 * a.sin();
    }
    20.0 * ((re * re + im * im).sqrt() / 32_768.0).max(1e-12).log10()
}

#[test]
fn decimator_taps_meet_the_documented_limits_across_the_band() {
    // Documented in audio_resample.rs: within 0.0022 dB to 6 kHz (measured
    // worst 0.00216 dB; the earlier 0.002 dB claim was below it, relay 802),
    // at least
    // 71.8 dB down from 10 kHz to Nyquist. Swept every 10 Hz (the worst
    // stopband point, -71.88 dB, sits between the generator's 50 Hz steps).
    let mut worst_pass = 0.0f64;
    for f in (0..=600).map(|k| k as f64 * 10.0) {
        worst_pass = worst_pass.max(taps_db(f).abs());
    }
    assert!(worst_pass <= 0.0022, "passband ripple {worst_pass} dB");
    let mut worst_stop = f64::MIN;
    for f in (1_000..=2_400).map(|k| k as f64 * 10.0) {
        worst_stop = worst_stop.max(taps_db(f));
    }
    assert!(worst_stop <= -71.8, "stopband {worst_stop} dB");
}

<<<<<<< HEAD
// --- B-31: the capture ledger and the staging ring stay in step ----------------------------

/// One driver path over the real `CaptureQueue` (the ledger) and the real
/// `ByteRing` (staging), as `capture.rs` composes them.
#[derive(Clone, Copy, Debug)]
enum CapOp {
    /// `step`: a finished period is staged (`stage_period` pushes it), or
    /// the queue stops as an overrun and staging is kept.
    PeriodDone,
    /// `read`: `read_span`, then `pop_scrub_into` and `commit_read`.
    Read(u64),
    /// The holder's STOP: `queue.stop()`, then `hw_stop` scrubs staging.
    Stop,
    /// A START refused while the indicator isn't shown: stop and scrub.
    RefusedStart,
    /// A lost lap: `lap_lost`, staging kept.
    LapLost,
    /// START: from STOPPED or XRUN; staging kept.
    Start,
    /// A failed stop or start: `fail`, and quarantine scrubs staging.
    Fail,
    /// The lose control's effect on the ledger (B-31): frames leave the
    /// ledger and their bytes stay in the ring. Not a product path; used
    /// only to show the search finds a parting.
    LoseControl,
}

type Staging = ByteRing<STAGING_BYTES>;

/// Applies `op`; `Err` names what broke.
fn cap_apply(q: &mut CaptureQueue, ring: &mut Staging, op: CapOp) -> Result<(), &'static str> {
    let fb = CFG.frame_bytes() as usize;
    match op {
        CapOp::PeriodDone => {
            if let Some(CaptureStep::Stage(_)) = q.period_done() {
                let period = [0x5au8; 480 * 4];
                if ring.push(&period) != period.len() {
                    return Err("staged a period the ring had no room for");
                }
            }
        }
        CapOp::Read(frames) => {
            if let Ok((n, len)) = q.read_span(frames)
                && n > 0
            {
                let mut out = [0u8; 480 * 4];
                if ring.pop_scrub_into(&mut out[..len as usize]) != len as usize {
                    return Err("the ledger offered bytes the ring didn't hold");
                }
                q.commit_read(n);
            }
        }
        CapOp::Stop | CapOp::RefusedStart => {
            q.stop();
            ring.scrub();
        }
        CapOp::LapLost => q.lap_lost(),
        CapOp::Start => {
            let _ = q.start();
        }
        CapOp::Fail => {
            q.fail();
            ring.scrub();
        }
        CapOp::LoseControl => {
            if q.staged() >= 480 {
                q.commit_read(480);
            }
        }
    }
    if ring.len() != q.staged() as usize * fb {
        return Err("the ledger and the ring disagree");
    }
    Ok(())
}

/// Every state reachable from a fresh stream by `ops`, closed under them
/// (deduplicated on what the transitions read). `Err` is the first
/// violation, with the path to it.
fn cap_search(ops: &[CapOp]) -> Result<usize, (&'static str, Vec<CapOp>)> {
    use std::collections::{HashSet, VecDeque};
    let key =
        |q: &CaptureQueue, r: &Staging| (q.state() as u8, q.staged(), q.next_period(), r.len());
    let q = CaptureQueue::new(CFG);
    let r = Staging::new();
    let mut seen = HashSet::new();
    seen.insert(key(&q, &r));
    let mut todo = VecDeque::from([(q, Box::new(r), Vec::new())]);
    while let Some((q, r, path)) = todo.pop_front() {
        for &op in ops {
            let (mut q2, mut r2) = (q.clone(), r.clone());
            let mut p2 = path.clone();
            p2.push(op);
            cap_apply(&mut q2, &mut r2, op).map_err(|e| (e, p2.clone()))?;
            if seen.insert(key(&q2, &r2)) {
                todo.push_back((q2, r2, p2));
            }
        }
    }
    Ok(seen.len())
}

const CAP_PRODUCT_OPS: [CapOp; 11] = [
    CapOp::PeriodDone,
    CapOp::Read(1),
    CapOp::Read(240),
    CapOp::Read(479),
    CapOp::Read(480),
    CapOp::Read(4096),
    CapOp::Stop,
    CapOp::RefusedStart,
    CapOp::LapLost,
    CapOp::Start,
    CapOp::Fail,
];

/// B-31's question about the product: no sequence of the driver's own
/// paths parts the ledger from the ring, so no product path can stage a
/// period the ring can't take.
#[test]
fn b31_no_product_path_parts_the_capture_ledger_from_the_ring() {
    let states = cap_search(&CAP_PRODUCT_OPS).unwrap_or_else(|(e, p)| panic!("{e}: {p:?}"));
    // The search is not vacuous: XRUN, partial reads and every staged
    // level were reached.
    assert!(states > 40, "{states}");
}

/// The relay 1041 reviewer's replay (B-31): with the lose control's ledger
/// drop and no reader, the fifth period is admitted from the ledger and the
/// full ring takes none of it.
#[test]
fn b31_the_lose_control_parts_them_and_the_fifth_period_is_clamped() {
    let mut q = CaptureQueue::new(CFG);
    let mut r = Staging::new();
    q.start().unwrap();
=======
/// B-31, through the real lose control (`CaptureQueue::debug_lose`, armed
/// once by `debug_lose_period` and applied in `stage_period` right after
/// the push). One drop leaves the ledger a period short for good; with no
/// reader, the ring fills at four periods while the ledger counts three,
/// so `period_done` admits a fifth that `ByteRing::push` clamps to 0: the
/// `debug_assert_eq!(pushed, period.len())` in `stage_period`.
#[test]
fn b31_one_lose_control_drop_lets_a_fifth_period_into_a_full_ring() {
    let mut q = CaptureQueue::new(CFG);
    let mut ring = ByteRing::<STAGING_BYTES>::new();
    q.start().unwrap();
    let mut armed = true;
>>>>>>> bdcfd5693 (B-31: the lose control's replay through the real debug_lose (one drop lets a fifth period into a full ring))
    let mut pushed = Vec::new();
    for _ in 0..5 {
        let Some(CaptureStep::Stage(_)) = q.period_done() else {
            panic!("the ledger refused period {}", pushed.len() + 1);
        };
<<<<<<< HEAD
        pushed.push(r.push(&[0x5a; 480 * 4]));
        if q.staged() >= 480 {
            q.commit_read(480); // the control's drop, bytes left in the ring
        }
    }
    assert_eq!(pushed, [1920, 1920, 1920, 1920, 0]);
    assert_eq!(r.len(), STAGING_BYTES);
    // And the search finds the same parting once the control is allowed.
    let mut ops = CAP_PRODUCT_OPS.to_vec();
    ops.push(CapOp::LoseControl);
    let (e, path) = cap_search(&ops).unwrap_err();
    assert_eq!(e, "the ledger and the ring disagree", "{path:?}");
    assert!(matches!(path.last(), Some(CapOp::LoseControl)), "{path:?}");
=======
        let period = [0x5au8; 480 * 4];
        pushed.push(ring.push(&period));
        if std::mem::replace(&mut armed, false) {
            q.debug_lose(period.len() as u32 / 4);
        }
    }
    assert_eq!(pushed, [1920, 1920, 1920, 1920, 0]);
    assert_eq!(ring.len(), STAGING_BYTES);
    assert_eq!(
        q.staged() as usize * 4,
        STAGING_BYTES,
        "the ledger caught up only by the clamped period"
    );
    // Without the drop the ledger refuses the fifth as an overrun.
    let mut q = CaptureQueue::new(CFG);
    q.start().unwrap();
    for _ in 0..4 {
        assert!(matches!(q.period_done(), Some(CaptureStep::Stage(_))));
    }
    assert_eq!(q.period_done(), Some(CaptureStep::StopOverrun));
>>>>>>> bdcfd5693 (B-31: the lose control's replay through the real debug_lose (one drop lets a fifth period into a full ring))
}
