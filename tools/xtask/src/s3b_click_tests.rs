// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3b's pure logic (`script-closure-probe`'s `click_logic.rs`,
//! `#[path]`-included as `s3_teardown_tests` includes check 11's): how a
//! forwarded pointer event is read, what counts as one click, and the
//! hand-derived frame F2 and its recorded hash.

#[path = "../../../userland/script-closure-probe/src/click_logic.rs"]
mod click_logic;

use click_logic::{
    CLICK_AT, F2_HASH, H, Pointer, W, decode, f2_frame, first_difference, fnv1a, one_click_at,
};

/// A kind-3 event as the kernel encodes it (`encode_event`): kind, buttons,
/// phase (LE), x (LE), y (LE).
fn abs(buttons: u8, phase: u16, x: i16, y: i16) -> [u8; 8] {
    let [p0, p1] = phase.to_le_bytes();
    let [x0, x1] = x.to_le_bytes();
    let [y0, y1] = y.to_le_bytes();
    [3, buttons, p0, p1, x0, x1, y0, y1]
}

#[test]
fn decodes_the_three_phases_of_a_primary_click() {
    assert_eq!(
        decode(abs(0, 2, 50, 50)),
        Some(Pointer::Move {
            x: 50,
            y: 50,
            primary: false
        })
    );
    assert_eq!(
        decode(abs(1, 1, 50, 50)),
        Some(Pointer::Down { x: 50, y: 50 })
    );
    assert_eq!(
        decode(abs(0, 3, 50, 50)),
        Some(Pointer::Up { x: 50, y: 50 })
    );
    // A drag's move carries the held button.
    assert_eq!(
        decode(abs(1, 2, 60, 55)),
        Some(Pointer::Move {
            x: 60,
            y: 55,
            primary: true
        })
    );
}

#[test]
fn ignores_what_is_not_a_primary_pointer_event() {
    // A key event, a raw kind-2 report, and a kernel record (kind 4).
    assert_eq!(decode([1, 0, 0x1e, 0, 0, 0, 0, 0]), None);
    assert_eq!(decode([2, 1, 0, 0, 5, 0, 3, 0]), None);
    assert_eq!(decode([4, 1, 7, 0, 5, 0, 3, 0]), None);
    // The secondary button's press, and an "up" with a button still held.
    assert_eq!(decode(abs(2, 1, 50, 50)), None);
    assert_eq!(decode(abs(2, 3, 50, 50)), None);
    // An unknown phase.
    assert_eq!(decode(abs(0, 9, 50, 50)), None);
}

#[test]
fn decodes_negative_and_wide_coordinates() {
    assert_eq!(
        decode(abs(1, 1, -3, 700)),
        Some(Pointer::Down { x: -3, y: 700 })
    );
}

#[test]
fn one_click_needs_one_press_then_one_release_at_the_point() {
    let mv = Pointer::Move {
        x: 50,
        y: 50,
        primary: false,
    };
    let down = Pointer::Down { x: 50, y: 50 };
    let up = Pointer::Up { x: 50, y: 50 };
    assert!(one_click_at(&[mv, down, up], CLICK_AT));
    assert!(one_click_at(&[down, up], CLICK_AT));
    // No release, no press, or the release first.
    assert!(!one_click_at(&[mv, down], CLICK_AT));
    assert!(!one_click_at(&[mv, up], CLICK_AT));
    assert!(!one_click_at(&[up, down], CLICK_AT));
    assert!(!one_click_at(&[], CLICK_AT));
    // A doubled press (a replayed record would be this), or two clicks.
    assert!(!one_click_at(&[down, down, up], CLICK_AT));
    assert!(!one_click_at(&[down, up, down, up], CLICK_AT));
    // Anywhere else.
    let off = Pointer::Down { x: 51, y: 50 };
    assert!(!one_click_at(&[off, up], CLICK_AT));
    assert!(!one_click_at(
        &[down, Pointer::Up { x: 50, y: 49 }],
        CLICK_AT
    ));
}

#[test]
fn f2_is_the_hand_derived_frame_and_its_hash_is_the_recorded_one() {
    let frame = f2_frame();
    assert_eq!(frame.len(), W * H * 4);
    // CSS (x, y) in GL row order, as render.rs reads it.
    let at = |x: usize, y: usize| {
        let i = (H - 1 - y) * W * 4 + x * 4;
        [frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]
    };
    let blue = [0xFF, 0x00, 0x00, 0xFF];
    let white = [0xFF; 4];
    // THINK §4's probes, and the box's corners from both sides.
    assert_eq!(at(50, 50), blue);
    assert_eq!(at(150, 50), blue);
    assert_eq!(at(250, 50), white);
    assert_eq!(at(50, 150), white);
    assert_eq!(at(0, 0), blue);
    assert_eq!(at(199, 99), blue);
    assert_eq!(at(200, 99), white);
    assert_eq!(at(199, 100), white);
    assert_eq!(at(799, 599), white);
    let blue_pixels = frame.chunks_exact(4).filter(|p| *p == blue).count();
    assert_eq!(blue_pixels, 200 * 100);
    assert_eq!(fnv1a(&frame), F2_HASH);
}

#[test]
fn first_difference_names_the_pixel_in_css_coordinates() {
    let want = f2_frame();
    assert_eq!(first_difference(&want, &want), None);
    let mut got = want.clone();
    // CSS (3, 2): GL row H - 1 - 2.
    let i = (H - 1 - 2) * W * 4 + 3 * 4;
    got[i] = 0;
    assert_eq!(first_difference(&got, &want), Some(((3, 2), 1)));
    // A frame of another size (nothing drawn) is a mismatch.
    assert_eq!(first_difference(&[], &want), Some(((0, 0), W * H)));
}

#[test]
fn fnv1a_matches_its_published_vectors() {
    // FNV-1a 64: "" and "a" (the FNV reference's test vectors).
    assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
}
