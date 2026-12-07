// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1a, the WM half: *What Arthur holds* (`neo_atrium::grants_panel`),
//! opened by Super+G in the WM's own focus, over the frame as it stood.
//!
//! The panel draws only what the WM hands it as plain data (THINK I1 §4: it
//! never reads `.system/` itself). The list and the revoke are Seat L's
//! (A0b-2, THINK-2026-12-04-arthur-acts-A0b2 §1-2); until that lands the WM
//! has no rows to give, so the panel shows its two empty lines and the vault
//! line, and the revoke key answers that nothing is selected.
//!
//! Modal, as the permission picker is: the WM takes the keyboard route, the
//! client is held, Up/Down move the selection, Backspace asks to revoke the
//! selected row, Esc closes. The lock outranks it: locked, or locking while
//! it is up, closes it. Closing recomposes the frame without the panel and
//! gives the route back to its owner.

use super::{Rect, Scene, home, home::HomeFocus, lock};
use alloc::vec::Vec;
use arthur_view_core::VaultState;
use libneo::{EAGAIN, Handle, INPUT_EVENT_V1_LEN, sys_input_focus_activate, sys_input_focus_recv};
use neo_atrium::grants_panel::{self, Geometry, Row, View};
use neo_atrium::keys::{self, Key};

fn log(line: &[u8]) {
    super::log(line);
}

/// The rows the panel shows: lent now, and whenever. Seat L's A0b-2 fills
/// them; until it lands there are none (the honest answer: the WM has no
/// view model to read).
fn rows() -> (Vec<Row<'static>>, Vec<Row<'static>>) {
    (Vec::new(), Vec::new())
}

/// The vault's state as plain data. Vault Phase B isn't built: not set up.
fn vault() -> grants_panel::Vault {
    grants_panel::Vault::from_state(VaultState::NotSetUp, |_| (0, 0))
}

fn atrium(r: Rect) -> neo_atrium::Rect {
    neo_atrium::Rect::new(r.x, r.y, r.w, r.h)
}

fn wm(r: neo_atrium::Rect) -> Rect {
    Rect::new(r.x, r.y, r.w, r.h)
}

/// Paint `clips` of the panel over `room` into the output plane and present
/// them.
fn paint(
    scene: &mut Scene,
    room: &[u32],
    view: &View<'_>,
    g: &Geometry,
    clips: &[neo_atrium::Rect],
) -> Result<(), i32> {
    let screen = atrium(scene.geo.screen);
    let stride = screen.w;
    let mut shown = Vec::with_capacity(clips.len());
    for &c in clips {
        let c = c.intersect(&screen);
        if c.is_empty() {
            continue;
        }
        grants_panel::paint(
            scene.out.slice_mut(),
            stride,
            screen,
            room,
            stride,
            view,
            g,
            c,
        );
        shown.push(wm(c));
    }
    if shown.is_empty() {
        return Ok(());
    }
    scene.commit_present_rects(&shown).map_err(|c| 100 + c)
}

/// Open *What Arthur holds* until Esc or the lock. `owner` is the route to
/// give back on close (the client's activator, or the WM's own focus when
/// the keyboard was already the WM's).
pub fn open(scene: &mut Scene, focus: &HomeFocus, owner: Handle) -> Result<(), i32> {
    if lock::locked() {
        log(b"GRANTS view refused reason=locked\n");
        return Ok(());
    }
    let screen = atrium(scene.geo.screen);
    let Some(g) = Geometry::new(screen) else {
        log(b"GRANTS view refused reason=screen\n");
        return Ok(());
    };
    let g = g.with_mode(super::glass::material().0);
    if sys_input_focus_activate(focus.activator) != 0 {
        return Err(260);
    }
    home::discard_queued(focus, b"grants");
    // The room the panel stands over: the frame as it stood, held while the
    // panel is up (the client is held too).
    let room: Vec<u32> = scene.out.slice().to_vec();
    let (lent, whenever) = rows();
    let view = View {
        vault: vault(),
        lent: &lent,
        whenever: &whenever,
        selected: None,
    };
    paint(scene, &room, &view, &g, &[g.frame()])?;
    // Keys typed while the panel was drawn are dropped: an act on it is a
    // key pressed with it on screen.
    home::discard_queued(focus, b"grants-drawn");
    super::Line::new()
        .s(b"GRANTS view open lent=")
        .n(lent.len() as u64)
        .s(b" whenever=")
        .n(whenever.len() as u64)
        .s(b" vault=")
        .s(match view.vault {
            grants_panel::Vault::NotSetUp => b"not-set-up" as &[u8],
            grants_panel::Vault::Locked => b"locked",
            grants_panel::Vault::Unlocked { .. } => b"unlocked",
        })
        .s(b"\n")
        .emit();
    let mut selected: Option<grants_panel::RowKey> = None;
    let closed_by_lock = loop {
        if lock::service(scene)? {
            break true;
        }
        let mut event = [0u8; INPUT_EVENT_V1_LEN];
        match sys_input_focus_recv(focus.events, &mut event) {
            0 => {}
            EAGAIN => {
                #[cfg(feature = "desktop-pointer")]
                scene.pointer_idle();
                libneo::sys_sched_yield();
                continue;
            }
            _ => return Err(261),
        }
        match keys::decode(event) {
            Some(Key::Escape) => break false,
            Some(key @ (Key::Up | Key::Down)) => {
                let current = View {
                    vault: view.vault,
                    lent: &lent,
                    whenever: &whenever,
                    selected: selected.as_ref(),
                };
                let Some(next) = grants_panel::step(&current, key == Key::Down) else {
                    continue;
                };
                let before = selected.replace(next);
                let old = View {
                    vault: view.vault,
                    lent: &lent,
                    whenever: &whenever,
                    selected: before.as_ref(),
                };
                let new = View {
                    vault: view.vault,
                    lent: &lent,
                    whenever: &whenever,
                    selected: selected.as_ref(),
                };
                let damage = g.damage(&old, &new);
                paint(scene, &room, &new, &g, &damage)?;
            }
            Some(Key::Backspace) => {
                // Seat L's revoke (A0b-2) decides and does it; the panel
                // draws its result. With no rows there is nothing to revoke.
                let current = View {
                    vault: view.vault,
                    lent: &lent,
                    whenever: &whenever,
                    selected: selected.as_ref(),
                };
                match grants_panel::revoke_target(&current) {
                    None => log(b"GRANTS revoke none-selected\n"),
                    Some(_) => log(b"GRANTS revoke unavailable reason=seam\n"),
                }
            }
            _ => {}
        }
    };
    if !closed_by_lock {
        // The frame without the panel, then the route back to its owner.
        let frame = wm(g.frame());
        let whole = scene.home.is_none();
        scene.present(whole, frame).map_err(|c| 100 + c)?;
        home::swap_to(owner, 262)?;
    }
    super::Line::new()
        .s(if closed_by_lock {
            b"GRANTS view closed by=lock\n" as &[u8]
        } else {
            b"GRANTS view closed by=esc\n"
        })
        .emit();
    Ok(())
}
