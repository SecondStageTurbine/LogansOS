// SPDX-License-Identifier: MPL-2.0
//! KATs for the confirm panel (OT-127 I1c), drawing Seat L's
//! `arthur_view_core::confirm::ConfirmView`. The 1080p geometry is derived by
//! hand from the module's constants:
//! - panel = ((1920 − 760)/2, (1080 − 420)/2) = (580, 330), 760 × 420;
//! - Cancel = (580 + 760 − 32 − 140, 330 + 340) = (1168, 670), 140 × 44;
//! - Confirm = (1168 − 16 − 140, 670) = (1012, 670), 140 × 44;
//! - side-by-side row i = (580 + 24, 330 + 84 + 36·i), 712 × 30, for i < 3.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use arthur_view_core::confirm::{Act, ConfirmView, Field, Reason, Source};

use crate::confirm_panel::{
    Button, CANCEL, CONFIRM, Geometry, HINTS, MAX_SAID, NOT_SHOWN, Outcome, PanelKey, View,
    done_line, fit, key, lines, paint, paint_ground, source_words,
};
use crate::contrast::ratio;
use crate::layout::Rect;
use crate::material::Mode as Material;
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};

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
    assert_eq!(g.panel, Rect::new(580, 330, 760, 420));
    assert_eq!(g.button(Button::Cancel), Rect::new(1168, 670, 140, 44));
    assert_eq!(g.button(Button::Confirm), Rect::new(1012, 670, 140, 44));
    assert_eq!(g.said_row(0), Some(Rect::new(604, 414, 712, 30)));
    assert_eq!(g.said_row(2), Some(Rect::new(604, 486, 712, 30)));
    assert_eq!(g.said_row(3), None);
    assert!(Geometry::new(Rect::new(0, 0, 800, 600)).is_none());
    assert!(Geometry::new(Rect::new(0, 0, 824, 484)).is_some());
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
    assert_eq!(key(Button::Cancel, PanelKey::Enter, true), Outcome::Cancel);
    assert_eq!(key(Button::Cancel, PanelKey::Escape, true), Outcome::Cancel);
    assert_eq!(
        key(Button::Confirm, PanelKey::Escape, true),
        Outcome::Cancel
    );
    assert_eq!(
        key(Button::Cancel, PanelKey::Tab, true),
        Outcome::Focus(Button::Confirm)
    );
    assert_eq!(
        key(Button::Confirm, PanelKey::Tab, true),
        Outcome::Focus(Button::Cancel)
    );
    assert_eq!(
        key(Button::Confirm, PanelKey::Enter, true),
        Outcome::Confirm
    );
}

/// Chad's input: Shift+Tab from the opening focus, then Enter, cancels.
/// Shift+Tab never moves to Confirm, from either button.
#[test]
fn shift_tab_then_enter_cancels() {
    assert_eq!(
        key(Button::Cancel, PanelKey::BackTab, true),
        Outcome::Focus(Button::Cancel)
    );
    assert_eq!(key(Button::Cancel, PanelKey::Enter, true), Outcome::Cancel);
    assert_eq!(
        key(Button::Confirm, PanelKey::BackTab, true),
        Outcome::Focus(Button::Cancel)
    );
}

/// Every run of up to five keys from the opening focus: it confirms only if
/// a Tab (not Shift+Tab) put the focus on Confirm before the Enter, and
/// never when the panel isn't confirmable.
#[test]
fn only_tab_then_enter_can_confirm() {
    const KEYS: [PanelKey; 4] = [
        PanelKey::Enter,
        PanelKey::Escape,
        PanelKey::Tab,
        PanelKey::BackTab,
    ];
    for len in 1..=5u32 {
        for code in 0..4usize.pow(len) {
            for confirmable in [true, false] {
                let mut focus = Button::Cancel;
                let mut c = code;
                let mut tabbed = false;
                for _ in 0..len {
                    let k = KEYS[c % 4];
                    c /= 4;
                    match key(focus, k, confirmable) {
                        Outcome::Focus(f) => {
                            tabbed = k == PanelKey::Tab && f == Button::Confirm;
                            focus = f;
                        }
                        Outcome::Confirm => {
                            assert!(confirmable && tabbed && k == PanelKey::Enter, "{code}");
                            break;
                        }
                        Outcome::Cancel => break,
                    }
                }
            }
        }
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
    assert_eq!(g.hit(1200, 690), Some(Button::Cancel));
    assert_eq!(g.hit(1050, 690), Some(Button::Confirm));
    assert_eq!(g.hit(1160, 690), None);
    assert_eq!(g.hit(700, 690), None);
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
/// mismatch the same pixel isn't. (604, 429) is row 0's left edge.
#[test]
fn a_mismatched_field_is_outlined_as_denied() {
    let magenta = |c: u32| {
        let (r, g, b) = ((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF);
        r > g + 80 && b > g + 80
    };
    let c = pay_mismatch();
    let with = painted(&view(&c, Button::Cancel), &[SCREEN])[429 * W + 604];
    let n = pay_with(Reason::NotNamed);
    let without = painted(&view(&n, Button::Cancel), &[SCREEN])[429 * W + 604];
    assert!(magenta(with), "{with:06x}");
    assert!(!magenta(without), "{without:06x}");
}

/// The focused button is filled brighter. (1175, 676) is inside Cancel,
/// clear of its word.
#[test]
fn the_focused_button_is_lit() {
    let c = pay_mismatch();
    let at = |f: Button| painted(&view(&c, f), &[SCREEN])[676 * W + 1175];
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

/// Chad's input: four mismatched fields. Three get rows; the fourth is
/// counted on the panel, and Confirm is off, so the owner can never confirm
/// over a difference the panel doesn't show.
#[test]
fn a_mismatch_with_no_row_is_counted_and_confirm_is_off() {
    let c = ConfirmView::for_fields(
        Act::Pay,
        vec![
            field("amount", Some("40.00 USD"), "45.00 USD"),
            field("payee", Some("Ada"), "Bob"),
            field("item", Some("invoice 1"), "invoice 2"),
            field("date", Some("today"), "tomorrow"),
        ],
    )
    .unwrap();
    let v = view(&c, Button::Cancel);
    assert_eq!(v.mismatches().count(), MAX_SAID);
    assert_eq!(v.hidden_mismatches(), 1);
    assert!(!v.confirmable());
    assert_eq!(
        v.reason_display().last().map(String::as_str),
        Some("And 1 more difference not shown here.")
    );
    assert_eq!(
        key(Button::Cancel, PanelKey::Tab, v.confirmable()),
        Outcome::Focus(Button::Cancel)
    );
    assert_eq!(
        key(Button::Confirm, PanelKey::Enter, v.confirmable()),
        Outcome::Cancel
    );
    let three = ConfirmView::for_fields(Act::Pay, c.fields[..3].to_vec()).unwrap();
    assert!(view(&three, Button::Cancel).confirmable());
}

/// Chad's input: an amount of 2000 characters. The line is cut with "…" to
/// the panel's width, and the panel won't confirm what it can't show whole.
#[test]
fn a_line_too_long_to_show_whole_is_marked_and_confirm_is_off() {
    let long = "X".repeat(2000);
    let c =
        ConfirmView::for_fields(Act::Pay, vec![field("amount", Some("40.00 USD"), &long)]).unwrap();
    let v = view(&c, Button::Cancel);
    assert!(!v.confirmable());
    let (cut, was_cut) = fit(&v.act_line(), 20.0, 696);
    assert!(was_cut);
    assert!(cut.ends_with('\u{2026}'));
    assert!(cut.chars().count() < 2000);
    let (short, was) = fit("Pay \u{b7} Amount 45.00 USD", 20.0, 696);
    assert!(!was);
    assert_eq!(short, "Pay \u{b7} Amount 45.00 USD");
    let out = painted(&v, &[SCREEN]);
    assert_eq!(out.len(), W * H, "painted without a panic");
    assert!(NOT_SHOWN.contains("Confirm is off"));
}

/// Chad's inputs: a screen at the far end of the address range, and a row
/// index past the last. Both are refused, not computed.
#[test]
fn geometry_refuses_what_would_overflow() {
    assert!(Geometry::new(Rect::new(usize::MAX - 100, 0, 824, 484)).is_none());
    assert!(Geometry::new(Rect::new(0, usize::MAX - 100, 824, 484)).is_none());
    let g = geometry();
    assert_eq!(g.said_row(usize::MAX), None);
    assert_eq!(g.said_row(MAX_SAID), None);
}

/// A focus change repaints only the buttons (`focus_damage`), and that
/// gives the same pixels as a full paint with the new focus.
#[test]
fn a_focus_change_repaint_matches_a_full_paint() {
    let c = pay_mismatch();
    let room = room();
    let g = geometry();
    let mut dst = room.clone();
    paint(
        &mut dst,
        W,
        SCREEN,
        &room,
        W,
        &view(&c, Button::Cancel),
        &g,
        SCREEN,
    );
    paint(
        &mut dst,
        W,
        SCREEN,
        &room,
        W,
        &view(&c, Button::Confirm),
        &g,
        g.focus_damage(),
    );
    let full = painted(&view(&c, Button::Confirm), &[SCREEN]);
    assert!(dst == full);
}

fn painted_in(v: &View<'_>, g: &Geometry, room: &[u32], clips: &[Rect]) -> Vec<u32> {
    let mut dst = room.to_vec();
    for &c in clips {
        paint(&mut dst, W, SCREEN, room, W, v, g, c);
    }
    dst
}

fn rt_geometry() -> Geometry {
    geometry().with_mode(Material::ReduceTransparency)
}

/// Reduce Transparency: wholly inside the panel, the pixels are the same
/// over a white room and the busy gradient; in Glass they are not (the
/// discriminator: the room does show through glass).
#[test]
fn reduce_transparency_panel_ignores_the_room() {
    let c = pay_mismatch();
    let v = view(&c, Button::Cancel);
    let white = vec![0x00FF_FFFF; W * H];
    let busy = room();
    let g = rt_geometry();
    let (a, b) = (
        painted_in(&v, &g, &white, &[SCREEN]),
        painted_in(&v, &g, &busy, &[SCREEN]),
    );
    let p = g.panel;
    let inner = Rect::new(p.x + 20, p.y + 20, p.w - 40, p.h - 40);
    for y in inner.y..inner.bottom() {
        for x in inner.x..inner.right() {
            let k = y * W + x;
            assert_eq!(a[k], b[k], "({x},{y}) shows the room");
        }
    }
    let gg = geometry();
    let (a, b) = (
        painted_in(&v, &gg, &white, &[SCREEN]),
        painted_in(&v, &gg, &busy, &[SCREEN]),
    );
    let k = (p.y + 30) * W + p.x + 400;
    assert_ne!(a[k], b[k], "glass should carry the room");
    // Off the panel the room is dimmed exactly as in Glass.
    let rt = painted_in(&v, &g, &busy, &[SCREEN]);
    for (x, y) in [(10, 10), (1900, 1070), (300, 700)] {
        assert_eq!(rt[y * W + x], b[y * W + x], "({x},{y})");
    }
}

/// In Reduce Transparency every word sits on one of three fixed grounds:
/// the panel, the unfocused button and the focused one. Each is sampled
/// where no word falls, and each text colour drawn on it clears 4.5:1.
/// Secondary text is drawn on the panel only (the reason, the hints, and
/// Confirm when it is off, which has no fill).
#[test]
fn reduce_transparency_text_contrast() {
    let c = pay_mismatch();
    let g = rt_geometry();
    let cancel = g.button(Button::Cancel);
    let clear = (cancel.x + 7, cancel.y + 6);
    let at = |f: Button, (x, y): (usize, usize)| {
        painted_in(&view(&c, f), &g, &room(), &[SCREEN])[y * W + x]
    };
    let panel = at(Button::Cancel, (g.panel.x + 400, g.panel.y + 70));
    let focused = at(Button::Cancel, clear);
    let unfocused = at(Button::Confirm, clear);
    assert!(
        panel != unfocused && unfocused != focused,
        "grounds not sampled"
    );
    for (name, ground, colours) in [
        ("panel", panel, &[LABEL_PRIMARY, LABEL_SECONDARY][..]),
        ("focused button", focused, &[LABEL_PRIMARY][..]),
        ("other button", unfocused, &[LABEL_PRIMARY][..]),
    ] {
        for &ink in colours {
            let r = ratio(ink, ground);
            assert!(r >= 4.5, "{ink:06x} on {name} {ground:06x}: {r:.2}:1");
        }
    }
}

#[test]
fn reduce_transparency_damage_repaint_equals_a_full_paint() {
    let c = pay_mismatch();
    let g = rt_geometry();
    let busy = room();
    let v = view(&c, Button::Confirm);
    let full = painted_in(&v, &g, &busy, &[SCREEN]);
    let tiles: Vec<Rect> = (0..4)
        .flat_map(|j| (0..4).map(move |i| Rect::new(i * 480, j * 270, 480, 270)))
        .collect();
    assert!(full == painted_in(&v, &g, &busy, &tiles), "tiled differs");
    // A focus change repaints only the buttons.
    let mut dst = painted_in(&view(&c, Button::Cancel), &g, &busy, &[SCREEN]);
    paint(&mut dst, W, SCREEN, &busy, W, &v, &g, g.focus_damage());
    assert!(dst == full, "focus repaint differs");
}

/// Every line of words, in both materials, over a white, a black and the
/// busy room, for each focus, each reason and the "can't show it all" form:
/// the ground under the line's whole ink box (the panel with its buttons,
/// outlines and hairlines, without the words) is at least 4.5:1 from the
/// line's colour at every pixel.
#[test]
fn every_text_pixel_background_meets_4_5_to_1() {
    let rooms: [(&str, Vec<u32>); 3] = [
        ("white", vec![0x00FF_FFFF; W * H]),
        ("black", vec![0; W * H]),
        ("busy", room()),
    ];
    let hidden = ConfirmView::for_fields(
        Act::Pay,
        vec![
            field("amount", Some("40.00 USD"), "45.00 USD"),
            field("payee", Some("Ada"), "Bob"),
            field("item", Some("invoice 1"), "invoice 2"),
            field("date", Some("today"), "tomorrow"),
        ],
    )
    .unwrap();
    let confirms = [
        ("mismatch", pay_mismatch()),
        ("not named", pay_with(Reason::NotNamed)),
        ("from a page", pay_with(Reason::NotFromOwner(Source::Page))),
        ("too much to show", hidden),
    ];
    for (room_name, room) in &rooms {
        for (name, c) in &confirms {
            for focus in [Button::Cancel, Button::Confirm] {
                let v = view(c, focus);
                for mode in [Material::Glass, Material::ReduceTransparency] {
                    let g = geometry().with_mode(mode);
                    let mut ground = vec![0u32; W * H];
                    paint_ground(&mut ground, W, SCREEN, room, W, &v, &g, SCREEN);
                    for l in lines(&v, &g) {
                        let b = l.ink_box().intersect(&g.panel);
                        assert!(!b.is_empty(), "{name}: `{}` has no box", l.text);
                        let mut worst = f64::INFINITY;
                        for y in b.y..b.bottom() {
                            for x in b.x..b.right() {
                                worst = worst.min(ratio(l.color, ground[y * W + x]));
                            }
                        }
                        assert!(
                            worst >= 4.5,
                            "{room_name} room, {name}, {focus:?}, {mode:?}: `{}` at {worst:.2}:1",
                            l.text
                        );
                    }
                }
            }
        }
    }
}

/// `paint` is `paint_ground` with `lines` drawn over it: the lines are the
/// words the panel shows (the KAT above checks the right list).
#[test]
fn the_lines_are_what_paint_draws() {
    let c = pay_mismatch();
    let v = view(&c, Button::Cancel);
    let g = geometry();
    let busy = room();
    let mut ground = busy.clone();
    paint_ground(&mut ground, W, SCREEN, &busy, W, &v, &g, SCREEN);
    let full = painted(&v, &[SCREEN]);
    let ls = lines(&v, &g);
    assert!(ls.iter().any(|l| l.text == CANCEL));
    assert!(ls.iter().any(|l| l.text == CONFIRM));
    assert!(ls.iter().any(|l| l.text == HINTS));
    for y in 0..H {
        for x in 0..W {
            let k = y * W + x;
            if full[k] != ground[k] {
                assert!(
                    ls.iter().any(|l| l.ink_box().contains(x, y)),
                    "({x},{y}) is ink outside every line's box"
                );
            }
        }
    }
}
