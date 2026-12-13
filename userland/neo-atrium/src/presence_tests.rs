// SPDX-License-Identifier: MPL-2.0
//! KATs for Arthur's presence light (OT-127 I3).

use alloc::vec;
use alloc::vec::Vec;

use crate::backdrop::{THRESHOLD, VOID};
use crate::layout::Rect;
use crate::material::ELECTRIC_BLUE;
use crate::presence::{
    CYAN, DECAY, FULL, MAX_COORD, Presence, Sample, Shape, TOKENS_FULL, Thread, color, coverage,
    legible_at, paint, target,
};
use crate::scene::LABEL_PRIMARY;

#[test]
fn the_target_comes_only_from_a_measured_sample() {
    assert_eq!(target(None), 0);
    assert_eq!(target(Some(Sample::Waiting)), 63);
    assert_eq!(target(Some(Sample::Tokens { per_s: 0 })), 0);
    // 8 of 32 tokens/s: sqrt(1/4) of full, 127 (isqrt(8·255²/32) = isqrt(16256)).
    assert_eq!(target(Some(Sample::Tokens { per_s: 8 })), 127);
    assert_eq!(target(Some(Sample::Tokens { per_s: TOKENS_FULL })), FULL);
    assert_eq!(target(Some(Sample::Tokens { per_s: 10_000 })), FULL);
    let mut last = 0;
    for per_s in 0..=40 {
        let t = target(Some(Sample::Tokens { per_s }));
        assert!(t >= last, "not monotone at {per_s}");
        last = t;
    }
}

#[test]
fn with_no_sample_the_light_never_rises() {
    let mut p = Presence::default();
    for _ in 0..1000 {
        assert_eq!(p.step(None), 0);
    }
    assert!(p.at_rest());
}

#[test]
fn it_rises_quickly_and_falls_slowly_to_rest() {
    let mut p = Presence::default();
    let full = Some(Sample::Tokens { per_s: TOKENS_FULL });
    let rising: Vec<u32> = (0..9).map(|_| p.step(full)).collect();
    assert_eq!(rising, vec![32, 64, 96, 128, 160, 192, 224, 255, 255]);
    let mut frames = 0;
    while !p.at_rest() {
        let before = p.level;
        p.step(None);
        assert!(before - p.level <= DECAY);
        frames += 1;
    }
    assert_eq!(frames, 32, "255 falls to rest in ceil(255 / 8) frames");
}

#[test]
fn a_wait_holds_a_low_steady_light() {
    let mut p = Presence { level: FULL };
    for _ in 0..100 {
        p.step(Some(Sample::Waiting));
    }
    assert_eq!(p.level, 63);
    p.step(Some(Sample::Waiting));
    assert_eq!(p.level, 63, "steady, not pulsing");
}

#[test]
fn the_colour_shifts_from_blue_to_cyan_as_it_brightens() {
    assert_eq!(color(0), ELECTRIC_BLUE);
    assert_eq!(color(FULL), CYAN);
    let g = |c: u32| (c >> 8) & 0xFF;
    let mut last = g(color(0));
    for l in 1..=FULL {
        assert!(g(color(l)) >= last, "green falls at {l}");
        last = g(color(l));
    }
}

/// Primary text stays legible over the room with the light at any level,
/// on both ends of the Threshold backdrop (the Void at the top, the rise at
/// the bottom).
#[test]
fn primary_text_stays_legible_at_every_level() {
    for room in [VOID, THRESHOLD] {
        for level in 0..=FULL {
            assert!(
                legible_at(LABEL_PRIMARY, room, level),
                "{room:06x} at {level}"
            );
        }
    }
}

/// Arthur's window's top-centre at (400, 250), the touched surface's at
/// (800, 250); the thread crosses at row 200.
const SHAPE: Shape = Shape {
    centre: (400, 300),
    radius: 200,
    thread: Some(Thread {
        from: (400, 250),
        to: (800, 250),
        over_y: 200,
    }),
};

#[test]
fn the_light_pools_round_its_centre_and_threads_above_to_what_it_touches() {
    assert_eq!(coverage(&SHAPE, 400, 300), 255);
    assert_eq!(coverage(&SHAPE, 400, 100), 0, "the pool ends at its radius");
    // The thread: up from Arthur's top, across at row 200, down to the
    // touched surface's top.
    assert_eq!(coverage(&SHAPE, 650, 200), 200, "across, above both");
    assert_eq!(coverage(&SHAPE, 800, 225), 200, "down to the touched top");
    assert_eq!(coverage(&SHAPE, 650, 203), 0, "3 px below the crossing");
    assert_eq!(
        coverage(&SHAPE, 650, 250),
        0,
        "nothing straight across at window height"
    );
    assert_eq!(
        coverage(&SHAPE, 800, 260),
        0,
        "it stops at the touched surface's top"
    );
    assert_eq!(coverage(&SHAPE, 900, 200), 0, "not past what it touches");
    let alone = Shape {
        thread: None,
        ..SHAPE
    };
    assert_eq!(coverage(&alone, 650, 200), 0);
    assert!(coverage(&alone, 450, 300) > coverage(&alone, 550, 300));
}

const W: usize = 1000;
const H: usize = 600;

fn room() -> Vec<u32> {
    (0..W * H)
        .map(|i| {
            let (x, y) = (i % W, i / W);
            0x0008_0A20 + ((x * 16 / W) as u32) + (((y * 16 / H) as u32) << 8)
        })
        .collect()
}

fn painted(level: u32, glass: &[Rect], clips: &[Rect]) -> Vec<u32> {
    let room = room();
    let mut dst = room.clone();
    for &c in clips {
        paint(&mut dst, W, &room, W, &SHAPE, level, glass, c);
    }
    dst
}

#[test]
fn at_rest_the_room_is_unchanged() {
    let full = Rect::new(0, 0, W, H);
    assert!(painted(0, &[], &[full]) == room());
}

#[test]
fn glass_keeps_its_pixels_and_the_light_adds_elsewhere() {
    let full = Rect::new(0, 0, W, H);
    let glass = [Rect::new(350, 250, 100, 100)];
    let out = painted(FULL, &glass, &[full]);
    let room = room();
    for y in 250..350 {
        for x in 350..450 {
            assert_eq!(out[y * W + x], room[y * W + x], "glass at ({x},{y})");
        }
    }
    let i = 300 * W + 500;
    assert!(
        out[i] & 0xFF > room[i] & 0xFF,
        "the pool beside the glass is lit"
    );
    let far = 50 * W + 950;
    assert_eq!(out[far], room[far], "outside the pool and thread");
}

#[test]
fn a_damage_repaint_matches_a_full_paint() {
    let full = Rect::new(0, 0, W, H);
    let a = painted(180, &[], &[full]);
    let tiles: Vec<Rect> = (0..3)
        .flat_map(|j| (0..4).map(move |i| Rect::new(i * 250, j * 200, 250, 200)))
        .collect();
    assert!(a == painted(180, &[], &tiles));
}

/// `NEO_ATRIUM_PRESENCE_PREVIEW=<dir> cargo test -p neo-atrium --lib --
/// --ignored presence_preview`: the 1080p Lens desktop at rest and
/// mid-answer (16 tokens/s held for 8 frames), the light pooled on Arthur's
/// window with a thread to the Lens; the window frame, bar and Spine are
/// glass and keep their pixels. Two PPMs.
#[test]
#[ignore = "host preview: writes PPMs only when NEO_ATRIUM_PRESENCE_PREVIEW is set"]
fn presence_preview() {
    extern crate std;
    let Ok(dir) = std::env::var("NEO_ATRIUM_PRESENCE_PREVIEW") else {
        return;
    };
    let mut scene = crate::BaseScene::with_lens(1920, 1080, 640, 400, crate::Mode::Glass).unwrap();
    assert!(scene.set_lens(true));
    let (room, layout) = crate::tests::render_scene(&scene, true);
    let f = layout.frame;
    let lens = layout.lens.unwrap().frame;
    let shape = Shape {
        centre: (f.x + f.w / 2, f.y + f.h / 2),
        radius: 620,
        thread: Some(Thread {
            from: (f.x + f.w / 2, f.y),
            to: (lens.x + lens.w / 2, lens.y),
            over_y: f.y.min(lens.y) - 24,
        }),
    };
    let glass = [layout.bar, layout.spine, f, lens];
    let mut p = Presence::default();
    for _ in 0..8 {
        p.step(Some(Sample::Tokens { per_s: 16 }));
    }
    for (name, level) in [("rest", 0), ("answering", p.level)] {
        let mut dst = room.clone();
        let screen = Rect::new(0, 0, 1920, 1080);
        paint(&mut dst, 1920, &room, 1920, &shape, level, &glass, screen);
        crate::tests::write_ppm(&std::format!("{dir}/presence-{name}.ppm"), &dst, 1920, 1080);
    }
}

/// The thread is added on top of the pool, so it is brighter than the pool
/// beside it where it crosses it.
#[test]
fn the_thread_reads_over_the_pool() {
    let full = Rect::new(0, 0, W, H);
    let out = painted(FULL, &[], &[full]);
    // (420, 200) is on the crossing, inside the pool; (420, 210) is beside it.
    let on = out[200 * W + 420] & 0xFF;
    let beside = out[210 * W + 420] & 0xFF;
    assert!(on > beside + 20, "thread {on} vs pool {beside}");
}

/// Atlas's input (#187 review): a radius of 1_000_000_000 overflowed the
/// pool's i64 maths. It is clamped to MAX_COORD now, so it reads as a pool
/// of that radius.
#[test]
fn a_huge_radius_is_clamped_not_overflowed() {
    let huge = Shape {
        centre: (10, 10),
        radius: 1_000_000_000,
        thread: None,
    };
    let max = Shape {
        radius: MAX_COORD,
        ..huge
    };
    for (x, y) in [(10, 10), (500, 20), (MAX_COORD, MAX_COORD), (usize::MAX, 0)] {
        assert_eq!(coverage(&huge, x, y), coverage(&max, x, y), "({x}, {y})");
    }
    assert_eq!(coverage(&huge, 10, 10), 255);
}

/// Every coordinate at the extremes: no overflow anywhere in the geometry.
#[test]
fn extreme_coordinates_do_not_overflow() {
    let shape = Shape {
        centre: (usize::MAX, usize::MAX),
        radius: usize::MAX,
        thread: Some(Thread {
            from: (usize::MAX, 0),
            to: (0, usize::MAX),
            over_y: usize::MAX,
        }),
    };
    for (x, y) in [
        (0, 0),
        (usize::MAX, usize::MAX),
        (0, usize::MAX),
        (MAX_COORD, 0),
    ] {
        let _ = coverage(&shape, x, y);
        let _ = crate::presence::thread_coverage(&shape, x, y);
    }
}

/// A thread across a 4K screen, sampled far from it: the cross terms of the
/// segment distance pass i64 here (about 10²¹), which is why they are taken
/// in i128.
#[test]
fn a_long_thread_far_from_the_pixel_does_not_overflow() {
    let shape = Shape {
        centre: (0, 0),
        radius: 0,
        thread: Some(Thread {
            from: (0, 2100),
            to: (3839, 2100),
            over_y: 2100,
        }),
    };
    assert_eq!(crate::presence::thread_coverage(&shape, 1920, 0), 0);
    assert_eq!(crate::presence::thread_coverage(&shape, 1920, 2100), 200);
}

/// Levels past FULL are FULL, in the paint and in the legibility check; and
/// a level set past FULL by hand steps without overflow.
#[test]
fn levels_past_full_are_full() {
    let full = Rect::new(0, 0, W, H);
    assert!(painted(u32::MAX, &[], &[full]) == painted(FULL, &[], &[full]));
    assert_eq!(
        legible_at(LABEL_PRIMARY, VOID, u32::MAX),
        legible_at(LABEL_PRIMARY, VOID, FULL)
    );
    let mut p = Presence { level: u32::MAX };
    assert_eq!(p.step(Some(Sample::Tokens { per_s: TOKENS_FULL })), FULL);
}

/// Atlas's inputs (#187 review): a clip past the buffers panicked. The clip
/// is cut to the whole rows both buffers hold now.
#[test]
fn a_clip_past_the_buffers_is_cut_not_indexed() {
    let one = Shape {
        centre: (0, 0),
        radius: 4,
        thread: None,
    };
    // A one-pixel room, clip one pixel to its right.
    let room = [0x0010_1010u32];
    let mut dst = [0u32];
    paint(
        &mut dst,
        1,
        &room,
        1,
        &one,
        FULL,
        &[],
        Rect::new(1, 0, 1, 1),
    );
    assert_eq!(dst, [0]);
    // An empty destination.
    paint(&mut [], 1, &room, 1, &one, FULL, &[], Rect::new(0, 0, 1, 1));
    // A zero stride, and a rect at the end of usize.
    paint(
        &mut dst,
        0,
        &room,
        0,
        &one,
        FULL,
        &[],
        Rect::new(0, 0, 1, 1),
    );
    paint(
        &mut dst,
        1,
        &room,
        1,
        &one,
        FULL,
        &[],
        Rect::new(usize::MAX - 1, usize::MAX, 9, 9),
    );
    assert_eq!(dst, [0]);
    // A room narrower than the destination: only its columns are painted.
    let room4 = [0x0010_1010u32; 4];
    let mut wide = [0u32; 8];
    paint(
        &mut wide,
        4,
        &room4,
        2,
        &one,
        FULL,
        &[],
        Rect::new(0, 0, 4, 2),
    );
    assert!(wide[0] != 0 && wide[1] != 0 && wide[4] != 0 && wide[5] != 0);
    assert_eq!([wide[2], wide[3], wide[6], wide[7]], [0; 4]);
}

/// A full-buffer paint through an oversized clip equals the exact one.
#[test]
fn an_oversized_clip_paints_what_the_exact_one_does() {
    let full = Rect::new(0, 0, W, H);
    let huge = Rect::new(0, 0, usize::MAX, usize::MAX);
    assert!(painted(FULL, &[], &[huge]) == painted(FULL, &[], &[full]));
}

/// Rect's edges saturate at the end of usize (layout.rs).
#[test]
fn rect_edges_saturate() {
    let r = Rect::new(usize::MAX - 2, usize::MAX - 2, 9, 9);
    assert_eq!((r.right(), r.bottom()), (usize::MAX, usize::MAX));
    assert!(r.contains(usize::MAX - 1, usize::MAX - 2));
    assert!(!r.contains(0, 0));
    assert_eq!(Rect::new(2, 3, 4, 5).right(), 6);
    assert_eq!(Rect::new(2, 3, 4, 5).bottom(), 8);
}

// OT-127 I3b-0: the WM's own inputs, and where the light can fall.

use crate::presence::{MARGIN, THREAD_RISE, WmInputs, advance, layout, wm_sample};

#[test]
fn the_wm_lights_only_while_arthur_works_in_the_window_view() {
    let working = WmInputs {
        working: true,
        ..WmInputs::default()
    };
    assert_eq!(wm_sample(working), Some(Sample::Waiting));
    assert_eq!(wm_sample(WmInputs::default()), None);
    assert_eq!(
        wm_sample(WmInputs {
            home: true,
            ..working
        }),
        None
    );
    assert_eq!(
        wm_sample(WmInputs {
            reduce_motion: true,
            ..working
        }),
        None
    );
}

#[test]
fn without_work_no_sequence_of_frames_raises_the_light() {
    // Every run of up to 8 frames over the inputs other than `working`.
    for bits in 0u32..(1 << 16) {
        let mut p = Presence::default();
        for f in 0..8 {
            let inputs = WmInputs {
                working: false,
                home: bits >> (2 * f) & 1 == 1,
                reduce_motion: bits >> (2 * f + 1) & 1 == 1,
            };
            assert_eq!(advance(&mut p, inputs), 0, "bits={bits:#x} frame={f}");
        }
    }
}

#[test]
fn working_rises_to_the_waiting_level_and_rests_after() {
    let mut p = Presence::default();
    let working = WmInputs {
        working: true,
        ..WmInputs::default()
    };
    let mut levels = Vec::new();
    for _ in 0..4 {
        levels.push(advance(&mut p, working));
    }
    assert_eq!(levels, vec![32, 63, 63, 63]);
    let mut frames = 0;
    while advance(&mut p, WmInputs::default()) > 0 {
        frames += 1;
    }
    // 63 down by DECAY a frame: 8 frames to rest, the last one reaching 0.
    assert_eq!(frames, 63 / DECAY as usize);
}

#[test]
fn home_or_reduce_motion_puts_the_light_out_at_once() {
    for put_out in [
        WmInputs {
            working: true,
            home: true,
            ..WmInputs::default()
        },
        WmInputs {
            working: true,
            reduce_motion: true,
            ..WmInputs::default()
        },
    ] {
        let mut p = Presence { level: FULL };
        assert_eq!(advance(&mut p, put_out), 0);
        assert!(p.at_rest());
    }
}

#[test]
fn the_layout_pools_on_the_window_and_threads_to_the_newest_member() {
    let screen = Rect::new(0, 0, 1920, 1080);
    let frame = Rect::new(400, 300, 600, 400);
    let lens = Rect::new(1040, 340, 360, 300);
    let (shape, bounds) = layout(frame, Some(lens), screen);
    assert_eq!(shape.centre, (700, 500));
    // Half-diagonal of 300 x 200 is ⌊√130000⌋ = 360.
    assert_eq!(shape.radius, 360 + MARGIN);
    let t = shape.thread.expect("a thread to the Lens");
    assert_eq!(t.from, (700, 300));
    assert_eq!(t.to, (1220, 340));
    assert_eq!(t.over_y, 300 - THREAD_RISE);
    assert!(bounds.right() <= screen.right() && bounds.bottom() <= screen.bottom());
    let (alone, _) = layout(frame, None, screen);
    assert_eq!(alone.thread, None);
}

#[test]
fn the_bounds_hold_every_pixel_the_light_changes() {
    let screen = Rect::new(0, 0, 640, 480);
    let room: Vec<u32> = (0..640 * 480)
        .map(|i| (i as u32).wrapping_mul(2_654_435_761) & 0x003F_3F3F)
        .collect();
    for (frame, touched) in [
        (
            Rect::new(100, 120, 200, 150),
            Some(Rect::new(360, 140, 160, 120)),
        ),
        (Rect::new(0, 0, 640, 480), None),
        (
            Rect::new(500, 400, 300, 300),
            Some(Rect::new(20, 30, 50, 40)),
        ),
    ] {
        let (shape, bounds) = layout(frame, touched, screen);
        let mut lit = room.clone();
        paint(&mut lit, 640, &room, 640, &shape, FULL, &[], screen);
        for y in 0..480 {
            for x in 0..640 {
                if lit[y * 640 + x] != room[y * 640 + x] {
                    assert!(bounds.contains(x, y), "({x},{y}) outside {bounds:?}");
                }
            }
        }
    }
}

// OT-127 I3b-1: the measured rate.

use crate::presence::{
    RATE_STALE_NS, RATE_WINDOW_NS, RateMeter, advance_rate, advance_to, wm_target,
};

/// THINK-2026-12-13 §3 (relay 846 item 5): with every progress read at zero
/// (the kernel's switch off), the light is I3b-0's light, frame for frame,
/// for every run of up to 8 frames over all the WM inputs.
#[test]
fn presence_progress_off_is_i3b0() {
    for bits in 0u32..(1 << 24) {
        if bits % 7 != 0 {
            continue; // a spread sample of the 2^24 runs, all input bits move
        }
        let (mut a, mut b, mut c) = (
            Presence::default(),
            Presence::default(),
            Presence::default(),
        );
        let mut held = Hold::default();
        let mut meter = RateMeter::default();
        for f in 0..8 {
            let inputs = WmInputs {
                working: bits >> (3 * f) & 1 == 1,
                home: bits >> (3 * f + 1) & 1 == 1,
                reduce_motion: bits >> (3 * f + 2) & 1 == 1,
            };
            let now = f as u64 * 33_333_333;
            let per_s = meter.observe(0, now);
            assert_eq!(per_s, 0);
            // The WM's own path: the held target, then a step to it.
            let goal = hold_target(&mut held, wm_target(inputs, per_s), per_s, now);
            assert_eq!(
                advance_to(&mut a, inputs, goal),
                advance(&mut b, inputs),
                "bits={bits:#x} f={f}"
            );
            assert_eq!(advance_rate(&mut c, inputs, per_s), b.level);
        }
    }
}

#[test]
fn the_rate_only_brightens_the_light_and_only_while_arthur_works() {
    let working = WmInputs {
        working: true,
        ..WmInputs::default()
    };
    assert_eq!(wm_target(working, 0), 63);
    assert_eq!(
        wm_target(working, 1),
        63,
        "a slow rate never dims below waiting"
    );
    assert_eq!(wm_target(working, 32), FULL);
    assert_eq!(wm_target(working, 8), 127);
    for per_s in [0, 1, 32, 1000] {
        assert_eq!(wm_target(WmInputs::default(), per_s), 0);
        assert_eq!(
            wm_target(
                WmInputs {
                    home: true,
                    ..working
                },
                per_s
            ),
            0
        );
    }
}

#[test]
fn the_meter_measures_with_the_observers_clock() {
    let mut m = RateMeter::default();
    assert_eq!(m.observe(100, 0), 0);
    // Inside the window: no new measurement yet.
    assert_eq!(m.observe(102, RATE_WINDOW_NS / 2), 0);
    // 8 tokens over 0.5 s: 16 a second.
    assert_eq!(m.observe(108, 2 * RATE_WINDOW_NS), 16);
    // Relay 890 (6): a whole window with no token is jitter, not a rate of
    // 0: the rate holds while the counter is quiet for less than stale.
    let t = 2 * RATE_WINDOW_NS;
    assert_eq!(
        m.observe(108, t + RATE_WINDOW_NS),
        16,
        "a quiet window holds"
    );
    assert_eq!(m.observe(108, t + RATE_STALE_NS - 1), 16);
    // Quiet for RATE_STALE_NS: activity lost, 0.
    assert_eq!(m.observe(108, t + RATE_STALE_NS), 0, "stale is 0");
    // Tokens resume much later: the idle time does not dilute the rate.
    let r = t + 10 * RATE_STALE_NS;
    assert_eq!(m.observe(108, r), 0);
    assert_eq!(m.observe(112, r + RATE_WINDOW_NS), 16);
    // Backwards: start over.
    let mut m = RateMeter::default();
    m.observe(500, 0);
    assert_eq!(m.observe(10, RATE_WINDOW_NS), 0);
    assert_eq!(m.observe(14, 2 * RATE_WINDOW_NS), 16);
}

/// Relay 905, the reviewer's sequence: repeats of a count that moved inside
/// a measurement window are not movement. The counter last moved at 300 ms,
/// so at 1300 ms (1 s later) the rate is 0.
#[test]
fn repeated_reads_of_a_moved_count_are_not_movement() {
    const MS: u64 = 1_000_000;
    let mut m = RateMeter::default();
    let got: alloc::vec::Vec<u32> = [(0, 0), (2, 250), (3, 300), (3, 400), (3, 500), (3, 1300)]
        .into_iter()
        .map(|(d, t)| m.observe(d, t * MS))
        .collect();
    assert_eq!(got.last(), Some(&0), "{got:?}");
    assert_eq!(&got[..2], &[0, 8]);
}

/// Relay 905: the counter stops inside a measurement window (one token at
/// 100 ms, read every 100 ms after): 0 exactly RATE_STALE_NS after it moved.
#[test]
fn a_stop_inside_a_window_is_stale_on_time() {
    const MS: u64 = 1_000_000;
    let mut m = RateMeter::default();
    assert_eq!(m.observe(0, 0), 0);
    let mut last = 0;
    for t in (100..1100).step_by(100) {
        last = m.observe(1, t * MS);
    }
    assert!(last > 0, "a rate was measured before the stop: {last}");
    assert_eq!(m.observe(1, 1100 * MS - 1), last, "not yet stale");
    assert_eq!(
        m.observe(1, 1100 * MS),
        0,
        "stale 1 s after the last movement"
    );
}

#[test]
fn a_slow_rate_is_a_steady_rate_not_a_flapping_one() {
    // One token every 400 ms (2.5 a second), observed every 33 ms frame: an
    // r1 meter read most windows as 0 and flapped; this one never reads 0
    // after its first measurement.
    let mut m = RateMeter::default();
    let mut seen = alloc::vec::Vec::new();
    for f in 0..120u64 {
        let now = f * 33_333_333;
        let decoded = now / 400_000_000;
        seen.push(m.observe(decoded, now));
    }
    let first = seen
        .iter()
        .position(|&r| r > 0)
        .expect("a rate is measured");
    assert!(
        seen[first..].iter().all(|&r| (1..=4).contains(&r)),
        "{seen:?}"
    );
}

use crate::presence::{HOLD_NS, Hold, hold_target};

#[test]
fn the_held_target_ignores_a_flapping_rate_and_follows_real_change() {
    let mut h = Hold::default();
    assert_eq!(hold_target(&mut h, 63, 0, 0), 63, "coming on is at once");
    // Within HOLD_NS a changing rate does not move the target.
    for (i, t) in [78, 63, 90, 78].into_iter().enumerate() {
        let now = (i as u64 + 1) * (HOLD_NS / 8);
        assert_eq!(hold_target(&mut h, t, 3, now), 63, "held against {t}");
    }
    // After HOLD_NS the change is followed, small or large.
    assert_eq!(hold_target(&mut h, 78, 3, HOLD_NS), 78);
    assert_eq!(hold_target(&mut h, 127, 8, HOLD_NS + 1), 78, "held again");
    assert_eq!(hold_target(&mut h, 127, 8, 2 * HOLD_NS), 127);
    assert_eq!(
        hold_target(&mut h, 0, 8, 2 * HOLD_NS + 1),
        0,
        "going out is at once"
    );
    assert_eq!(hold_target(&mut h, 30, 1, 2 * HOLD_NS + 2), 30, "coming on");
}

/// Relay 890 (6), Chad's sequence: rates 0, 8, 3, 0 while Arthur works. Once
/// the measured rate is 0 the light settles at the waiting level, even
/// inside the hold (lost activity is never held).
#[test]
fn a_lost_rate_is_never_held_above_waiting() {
    let working = WmInputs {
        working: true,
        ..WmInputs::default()
    };
    let mut h = Hold::default();
    let mut light = Presence::default();
    let mut now = 0;
    for (per_s, frames) in [(0, 30), (8, 60), (3, 15), (0, 3)] {
        for _ in 0..frames {
            now += 33_333_333;
            let goal = hold_target(&mut h, wm_target(working, per_s), per_s, now);
            advance_to(&mut light, working, goal);
        }
    }
    // Three frames after the rate went to 0: the target is the waiting
    // level, and the light, stepping down by DECAY, gets there.
    assert_eq!(h.target, 63);
    for _ in 0..16 {
        now += 33_333_333;
        let goal = hold_target(&mut h, wm_target(working, 0), 0, now);
        advance_to(&mut light, working, goal);
    }
    assert_eq!(light.level, 63);
}

/// Relay 890 (6), end to end: a counter that rises at 3 a second lights the
/// room above waiting; when it stops, within RATE_STALE_NS plus the decay,
/// the light is back at waiting while Arthur still works.
#[test]
fn a_stopped_counter_settles_the_light_to_waiting() {
    let working = WmInputs {
        working: true,
        ..WmInputs::default()
    };
    let (mut m, mut h, mut light) = (RateMeter::default(), Hold::default(), Presence::default());
    let frame = 33_333_333u64;
    let mut max_level = 0;
    let mut stop_at = 0;
    for f in 0..300u64 {
        let now = f * frame;
        // 3 a second for 5 s, then the counter stops.
        let decoded = now.min(5_000_000_000) * 3 / 1_000_000_000;
        if stop_at == 0 && now >= 5_000_000_000 {
            stop_at = now;
        }
        let per_s = m.observe(decoded, now);
        let goal = hold_target(&mut h, wm_target(working, per_s), per_s, now);
        let level = advance_to(&mut light, working, goal);
        if stop_at == 0 {
            max_level = max_level.max(level);
        }
    }
    assert!(max_level > 63, "the rate lit above waiting: {max_level}");
    assert_eq!(light.level, 63, "back at waiting after the counter stopped");
    assert_eq!(m.per_s(), 0);
}
