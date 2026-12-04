// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3b's pure logic, shared with xtask's host tests
//! (`tools/xtask/src/s3b_click_tests.rs`): what a forwarded pointer event
//! means, and the hand-derived frame F2 is checked against.
//!
//! Nothing here touches Servo, WebRender or the kernel, so the host tests run
//! the same code the probe runs.

/// A forwarded pointer event for a client (`INPUT_EVENT_POINTER_ABS`, the
/// kernel's `pointer_route_logic.rs`): `flags` = buttons, `code` = phase,
/// `x`/`y` = surface-local.
pub const EVENT_POINTER_ABS: u8 = 3;
/// Its phases (`pointer_route_logic.rs`: `PHASE_DOWN`, `PHASE_MOVE`,
/// `PHASE_UP`).
pub const PHASE_DOWN: u16 = 1;
pub const PHASE_MOVE: u16 = 2;
pub const PHASE_UP: u16 = 3;
/// Bit 0 of `buttons`: the primary (left) button, as the usb-mouse reports it.
pub const BUTTON_PRIMARY: u8 = 1;

/// What the host sends Servo for one forwarded event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    /// The pointer moved to (x, y); `primary` is whether the button is held.
    Move { x: i16, y: i16, primary: bool },
    /// The primary button went down at (x, y).
    Down { x: i16, y: i16 },
    /// The primary button came up at (x, y).
    Up { x: i16, y: i16 },
}

/// Decode one input event. `None` for anything that is not a forwarded
/// pointer event (a key, a raw kind-2 report) or a press or release of a
/// button other than the primary one.
pub fn decode(event: [u8; 8]) -> Option<Pointer> {
    if event[0] != EVENT_POINTER_ABS {
        return None;
    }
    let buttons = event[1];
    let phase = u16::from_le_bytes([event[2], event[3]]);
    let x = i16::from_le_bytes([event[4], event[5]]);
    let y = i16::from_le_bytes([event[6], event[7]]);
    let primary = buttons & BUTTON_PRIMARY != 0;
    match phase {
        PHASE_MOVE => Some(Pointer::Move { x, y, primary }),
        PHASE_DOWN if primary => Some(Pointer::Down { x, y }),
        // The record after a release carries no buttons: its phase is UP
        // whichever button it was, so an UP is the primary's only if no
        // other button is still down.
        PHASE_UP if buttons == 0 => Some(Pointer::Up { x, y }),
        _ => None,
    }
}

/// The click THINK §4 sends: at (50, 50), inside `#a` before and after it
/// widens.
pub const CLICK_AT: (i16, i16) = (50, 50);

/// Whether the events the probe received are one click at `CLICK_AT`: a press
/// there, then a release there, with nothing pressed in between and no
/// second press.
pub fn one_click_at(events: &[Pointer], at: (i16, i16)) -> bool {
    let downs: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Pointer::Down { .. }))
        .map(|(i, _)| i)
        .collect();
    let ups: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Pointer::Up { .. }))
        .map(|(i, _)| i)
        .collect();
    let [down] = downs[..] else { return false };
    let [up] = ups[..] else { return false };
    down < up
        && events[down] == Pointer::Down { x: at.0, y: at.1 }
        && events[up] == Pointer::Up { x: at.0, y: at.1 }
}

/// The frame's size, as `render.rs` draws it.
pub const W: usize = 800;
pub const H: usize = 600;

/// F2, by hand (THINK §4): white, and `#a` blue over CSS x 0..200, y 0..100
/// (the click widened it from 100 to 200). SWGL's bytes in memory order
/// (B, G, R, A), rows in GL order (bottom row first), as `render.rs` reads
/// them. Built from the rectangle alone: it shares no code with the renderer
/// or the probes.
pub fn f2_frame() -> Vec<u8> {
    const BLUE: [u8; 4] = [0xFF, 0x00, 0x00, 0xFF];
    const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
    let mut frame = Vec::with_capacity(W * H * 4);
    for row in 0..H {
        let y = H - 1 - row;
        for x in 0..W {
            frame.extend_from_slice(if x < 200 && y < 100 { &BLUE } else { &WHITE });
        }
    }
    frame
}

/// F2's FNV-1a hash, the regression value S3b records (THINK §4). Computed
/// from `f2_frame` outside this code (a separate script over the same
/// rectangle) and pinned; the host tests recompute it.
pub const F2_HASH: u64 = 0x4f8b_eaff_c285_c765;

/// FNV-1a over a frame's bytes (the same function as `render::fnv1a`,
/// restated so the host tests need no renderer).
pub fn fnv1a(buf: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in buf {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The first pixel where `got` differs from `want` (CSS x, y), and how many
/// differ. `None` if they're equal. Frames of another size are a mismatch at
/// (0, 0).
pub fn first_difference(got: &[u8], want: &[u8]) -> Option<((usize, usize), usize)> {
    if got.len() != want.len() {
        return Some(((0, 0), W * H));
    }
    let mut first = None;
    let mut count = 0usize;
    for (i, (g, w)) in got.chunks_exact(4).zip(want.chunks_exact(4)).enumerate() {
        if g != w {
            count += 1;
            if first.is_none() {
                let (row, x) = (i / W, i % W);
                first = Some((x, H - 1 - row));
            }
        }
    }
    first.map(|at| (at, count))
}
