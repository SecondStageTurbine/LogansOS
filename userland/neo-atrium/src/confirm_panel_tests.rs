// SPDX-License-Identifier: MPL-2.0
//! KATs for the confirm panel (OT-127 I1c), drawing Seat L's
//! `arthur_view_core::confirm::ConfirmView`. The 1080p geometry is derived by
//! hand from the module's constants:
//! - panel = ((1920 − 760)/2, (1080 − 360)/2) = (580, 360), 760 × 360;
//! - Cancel = (580 + 760 − 32 − 140, 360 + 280) = (1168, 640), 140 × 44;
//! - Confirm = (1168 − 16 − 140, 640) = (1012, 640), 140 × 44;
//! - side-by-side row i = (580 + 24, 360 + 84 + 36·i), 712 × 30.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use arthur_view_core::confirm::{Act, ConfirmView, Field, Reason, Source};

use crate::confirm_panel::{
    Button, CANCEL, CONFIRM, Geometry, HINTS, Outcome, PanelKey, View, done_line, key, paint,
    source_words,
};
use crate::layout::Rect;

const W: usize = 1920;
const H: usize = 1080;
const SCREEN: Rect = Rect::new(0, 0, W, H);

fn room() -> Vec<u32> {
    let mut px = vec![0u32; W * H];
    for y in 0..H {
        for x in 0..W {
            let r = (x * 255 / W) as u32;
            let g = (y * 255 / H) as u32;
            let b = if (x / 160 + y / 120) % 2 == 0 {
                0x60
            } else {
                0x20
            };
            px[y * W + x] = (r << 16) | (g << 8) | b;
        }
    }
    px
}

fn field(name: &'static str, said: Option<&str>, about_to: &str) -> Field {
    Field {
        name,
        said: said.map(String::from),
        about_to: String::from(about_to),
    }
}

/// Seat L's A5.1 example: the owner said 40.00 USD to Ada, the act is about to
/// pay 45.00 USD to Ada for invoice 1182 (an item he didn't name).
fn pay_mismatch() -> ConfirmView {
    ConfirmView::for_fields(
        Act::Pay,
        vec![
            field("amount", Some("40.00 USD"), "45.00 USD"),
            field("payee", Some("Ada"), "Ada"),
            field("item", None, "invoice 1182"),
        ],
    )
    .expect("two fields differ")
}

fn pay_with(reason: Reason) -> ConfirmView {
    ConfirmView {
        act: Act::Pay,
        fields: vec![
            field("amount", None, "45.00 USD"),
            field("payee", None, "Ada"),
        ],
        reason,
    }
}

fn view(c: &ConfirmView, focus: Button) -> View<'_> {
    View {
        confirm: c,
        working_on: "tidy my downloads",
        focus,
    }
}

fn geometry() -> Geometry {
    Geometry::new(SCREEN).expect("1080p holds the confirm")
}

#[test]
fn the_panel_is_centred_with_cancel_at_the_right() {
    let g = geometry();
    assert_eq!(g.panel, Rect::new(580, 360, 760, 360));
    assert_eq!(g.button(Button::Cancel), Rect::new(1168, 640, 140, 44));
    assert_eq!(g.button(Button::Confirm), Rect::new(1012, 640, 140, 44));
    assert_eq!(g.said_row(0), Rect::new(604, 444, 712, 30));
    assert_eq!(g.said_row(2), Rect::new(604, 516, 712, 30));
    assert!(Geometry::new(Rect::new(0, 0, 800, 600)).is_none());
    assert!(Geometry::new(Rect::new(0, 0, 824, 424)).is_some());
}

#[test]
fn the_act_reads_as_a_field_table() {
    let c = pay_mismatch();
    assert_eq!(
        view(&c, Button::Cancel).act_line(),
        "Pay \u{b7} Amount 45.00 USD \u{b7} Payee Ada \u{b7} Item invoice 1182"
    );
}

#[test]
fn a_mismatch_is_shown_side_by_side_with_one_reason_per_field() {
    let c = pay_mismatch();
    let v = view(&c, Button::Cancel);
    let rows: Vec<_> = v.mismatches().map(|f| v.said_line(f)).collect();
    assert_eq!(
        rows,
        vec![
            "You said 40.00 USD \u{b7} About to pay 45.00 USD",
            "Not in what you said \u{b7} About to pay invoice 1182"
        ]
    );
    assert_eq!(
        v.reason_lines(),
        vec![
            "The amount isn't what you said.",
            "The item wasn't in what you said."
        ]
    );
}

#[test]
fn not_named_and_not_from_owner_have_no_you_said_column() {
    let a = pay_with(Reason::NotNamed);
    let v = view(&a, Button::Cancel);
    assert_eq!(v.mismatches().count(), 0);
    assert_eq!(
        v.reason_lines(),
        vec!["Arthur reached this on its own while working on \u{201c}tidy my downloads\u{201d}."]
    );
    let bare = View {
        working_on: "",
        ..v
    };
    assert_eq!(bare.reason_lines(), vec!["Arthur reached this on its own."]);
    let c = pay_with(Reason::NotFromOwner(Source::Page));
    let v = view(&c, Button::Cancel);
    assert_eq!(v.mismatches().count(), 0);
    assert_eq!(
        v.reason_lines(),
        vec!["This didn't start from you: it came from text on a web page."]
    );
    for (s, words) in [
        (Source::File, "it came from a file"),
        (Source::Message, "it came from a message"),
        (Source::Memory, "it came from Arthur's memory"),
        (Source::NoTurn, "you haven't asked for anything just now"),
        (
            Source::StaleTurn,
            "it comes from a request of yours that has already finished",
        ),
    ] {
        assert_eq!(source_words(s), words);
    }
}

#[test]
fn an_act_done_on_the_owners_word_leaves_a_line() {
    assert_eq!(
        done_line("Paid $40.00 to Ada", "pay the $40 invoice to Ada"),
        "Paid $40.00 to Ada \u{b7} as you said: \u{201c}pay the $40 invoice to Ada\u{201d}"
    );
}

#[test]
fn cancel_is_the_default_and_esc_always_cancels() {
    assert_eq!(key(Button::Cancel, PanelKey::Enter), Outcome::Cancel);
    assert_eq!(key(Button::Cancel, PanelKey::Escape), Outcome::Cancel);
    assert_eq!(key(Button::Confirm, PanelKey::Escape), Outcome::Cancel);
    assert_eq!(
        key(Button::Cancel, PanelKey::Tab),
        Outcome::Focus(Button::Confirm)
    );
    assert_eq!(
        key(Button::Confirm, PanelKey::BackTab),
        Outcome::Focus(Button::Cancel)
    );
    assert_eq!(key(Button::Confirm, PanelKey::Enter), Outcome::Confirm);
    // A stray Enter can't confirm: from the opening focus, any run of Enters
    // or Escapes cancels at its first key.
    for k in [PanelKey::Enter, PanelKey::Escape] {
        assert_eq!(key(Button::Cancel, k), Outcome::Cancel);
    }
}

#[test]
fn the_panel_never_offers_always() {
    for s in [CANCEL, CONFIRM, HINTS] {
        let l = s.to_lowercase();
        assert!(!l.contains("always") && !l.contains("whenever"), "{s}");
    }
}

#[test]
fn a_click_lands_on_a_button_only() {
    let g = geometry();
    assert_eq!(g.hit(1200, 660), Some(Button::Cancel));
    assert_eq!(g.hit(1050, 660), Some(Button::Confirm));
    assert_eq!(g.hit(1160, 660), None);
    assert_eq!(g.hit(700, 660), None);
}

fn painted(v: &View<'_>, clips: &[Rect]) -> Vec<u32> {
    let room = room();
    let mut dst = room.clone();
    let g = geometry();
    for &c in clips {
        paint(&mut dst, W, SCREEN, &room, W, v, &g, c);
    }
    dst
}

#[test]
fn a_damage_repaint_matches_a_full_paint() {
    let c = pay_mismatch();
    let v = view(&c, Button::Confirm);
    let full = painted(&v, &[SCREEN]);
    let tiles: Vec<Rect> = (0..4)
        .flat_map(|j| (0..4).map(move |i| Rect::new(i * 480, j * 270, 480, 270)))
        .collect();
    assert!(full == painted(&v, &tiles), "a tiled repaint differs");
    let split = painted(
        &v,
        &[Rect::new(0, 0, 1100, H), Rect::new(1100, 0, W - 1100, H)],
    );
    assert!(full == split, "a split through the buttons differs");
}

#[test]
fn the_room_behind_is_dimmed() {
    let c = pay_mismatch();
    let out = painted(&view(&c, Button::Cancel), &[SCREEN]);
    let room = room();
    let luma = |c: u32| ((c >> 16) & 0xFF) + ((c >> 8) & 0xFF) + (c & 0xFF);
    for (x, y) in [(10, 10), (1900, 1070), (300, 700)] {
        assert!(
            luma(out[y * W + x]) < luma(room[y * W + x]),
            "({x},{y}) not dimmed"
        );
    }
}

/// A mismatched field's row is outlined in the denied colour; with no
/// mismatch the same pixel isn't. (604, 459) is row 0's left edge.
#[test]
fn a_mismatched_field_is_outlined_as_denied() {
    let magenta = |c: u32| {
        let (r, g, b) = ((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF);
        r > g + 80 && b > g + 80
    };
    let c = pay_mismatch();
    let with = painted(&view(&c, Button::Cancel), &[SCREEN])[459 * W + 604];
    let n = pay_with(Reason::NotNamed);
    let without = painted(&view(&n, Button::Cancel), &[SCREEN])[459 * W + 604];
    assert!(magenta(with), "{with:06x}");
    assert!(!magenta(without), "{without:06x}");
}

/// The focused button is filled brighter. (1175, 646) is inside Cancel,
/// clear of its word.
#[test]
fn the_focused_button_is_lit() {
    let c = pay_mismatch();
    let at = |f: Button| painted(&view(&c, f), &[SCREEN])[646 * W + 1175];
    let focused = at(Button::Cancel);
    let other = at(Button::Confirm);
    assert!(
        (focused & 0xFF) > (other & 0xFF) + 30,
        "{focused:06x} vs {other:06x}"
    );
}

/// `NEO_ATRIUM_CONFIRM_PREVIEW=out.ppm cargo test -p neo-atrium --lib --
/// --ignored confirm_preview`: Seat L's A5.1 example over the desktop.
#[test]
#[ignore = "host preview: writes a PPM only when NEO_ATRIUM_CONFIRM_PREVIEW is set"]
fn confirm_preview() {
    extern crate std;
    let Ok(path) = std::env::var("NEO_ATRIUM_CONFIRM_PREVIEW") else {
        return;
    };
    let scene = crate::BaseScene::new(W, H, 640, 400, crate::Mode::Glass).unwrap();
    let (room, _) = crate::tests::render_scene(&scene, true);
    let mut dst = room.clone();
    paint(
        &mut dst,
        W,
        SCREEN,
        &room,
        W,
        &view(&pay_mismatch(), Button::Cancel),
        &geometry(),
        SCREEN,
    );
    crate::tests::write_ppm(&path, &dst, W, H);
}
