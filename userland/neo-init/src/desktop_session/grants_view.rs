// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1a, the WM half: *What Arthur holds* (`neo_atrium::grants_panel`),
//! opened by Super+G in the WM's own focus.
//!
//! The panel draws only what the WM hands it as plain data (THINK I1 §4: it
//! never reads `.system/` itself). The list and the revoke are Seat L's
//! (A0b-2, THINK-2026-12-04-arthur-acts-A0b2 §1-2): `grants::grants_list`
//! and `grants::revoke` are the seam, Seat L's. Each revoke result is drawn
//! as §2 says:
//! `Revoked` and `NotFound`, the row goes; `Failed`, the row stays and says
//! it couldn't be taken back. After every revoke the rows are Seat L's list
//! again (relay 755: a revoke can take more than the row it named).
//!
//! The trusted-view rule (A0b-2 §2, I1b's picker): no client frame is
//! composited into the view. The glass samples the WM's own base plane, never
//! a client's pixels; the rest of the screen stays as it was drawn.
//!
//! Modal, as the permission picker is: the WM takes the keyboard route, the
//! client is held, Up/Down move the selection, Backspace asks to revoke the
//! selected row (the key decoder has no Delete), Esc closes. The lock
//! outranks it: locked, or locking while it is up, closes it. Closing
//! recomposes the frame without the panel and gives the route back to its
//! owner.

use super::{Rect, Scene, home, home::HomeFocus, lock};
use alloc::string::String;
use alloc::vec::Vec;
use arthur_view_core::{Entry, GrantId, RevokeResult, Scope, VaultState};
use core::fmt::Write;
use libneo::{EAGAIN, Handle, INPUT_EVENT_V1_LEN, sys_input_focus_activate, sys_input_focus_recv};
use neo_atrium::grants_panel::{self, Geometry, Row, RowKey, Section, View};
use neo_atrium::keys::{self, Key};

fn log(line: &[u8]) {
    super::log(line);
}

use super::grants::{grants_list, revoke};

/// The vault's state as plain data. Vault Phase B isn't built: not set up.
fn vault() -> grants_panel::Vault {
    grants_panel::Vault::from_state(VaultState::NotSetUp, |_| (0, 0))
}

/// The view's rows, held while it is open: each entry, its second line (the
/// WM's words) and whether a revoke of it failed.
struct Held {
    entries: Vec<Entry>,
    context: Vec<String>,
    failed: Vec<bool>,
}

impl Held {
    fn new(entries: Vec<Entry>) -> Self {
        let context = entries
            .iter()
            .map(|e| {
                let mut s = String::new();
                let _ = if e.scope == Scope::Standing {
                    write!(s, "granted in turn {}", e.turn)
                } else {
                    write!(s, "turn {}", e.turn)
                };
                s
            })
            .collect();
        let failed = alloc::vec![false; entries.len()];
        Self {
            entries,
            context,
            failed,
        }
    }

    /// The indexes of `section`'s entries, in order.
    fn of(&self, section: Section) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&i| {
                (self.entries[i].scope == Scope::Standing) == (section == Section::Whenever)
            })
            .collect()
    }

    fn rows(&self, section: Section) -> Vec<Row<'_>> {
        self.of(section)
            .into_iter()
            .filter_map(|i| {
                let mut row = Row::from_entry(&self.entries[i], &self.context[i])?;
                row.failed = self.failed[i];
                Some(row)
            })
            .collect()
    }

    /// The rows after a revoke, from Seat L's list again, not by editing
    /// these: a revoke can take more than the row it named (a pending
    /// grant's cap, relay 755), and a row it took must not stay on screen
    /// saying it couldn't be. A row keeps its failed mark only while its
    /// grant is still listed; `failed_now` is the grant whose revoke just
    /// failed, if it did.
    fn refill(&self, entries: Vec<Entry>, failed_now: Option<&GrantId>) -> Self {
        let was_failed: Vec<GrantId> = (0..self.entries.len())
            .filter(|&i| self.failed[i])
            .filter_map(|i| GrantId::of(&self.entries[i]))
            .collect();
        let mut next = Self::new(entries);
        for (i, e) in next.entries.iter().enumerate() {
            if let Some(id) = GrantId::of(e) {
                next.failed[i] = failed_now == Some(&id) || was_failed.contains(&id);
            }
        }
        next
    }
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

fn vault_word(v: grants_panel::Vault) -> &'static [u8] {
    match v {
        grants_panel::Vault::NotSetUp => b"not-set-up",
        grants_panel::Vault::Locked => b"locked",
        grants_panel::Vault::Unlocked { .. } => b"unlocked",
    }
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
    // The glass stands over the WM's own base plane: no client frame.
    let room: Vec<u32> = scene.base.slice().to_vec();
    let vault = vault();
    let mut held = Held::new(grants_list());
    let mut selected: Option<RowKey> = None;
    {
        let (lent, whenever) = (held.rows(Section::Lent), held.rows(Section::Whenever));
        let view = View {
            vault,
            lent: &lent,
            whenever: &whenever,
            selected: None,
        };
        paint(scene, &room, &view, &g, &[g.frame()])?;
        super::Line::new()
            .s(b"GRANTS view open lent=")
            .n(lent.len() as u64)
            .s(b" whenever=")
            .n(whenever.len() as u64)
            .s(b" vault=")
            .s(vault_word(vault))
            .s(b"\n")
            .emit();
    }
    // Keys typed while the panel was drawn are dropped: an act on it is a
    // key pressed with it on screen.
    home::discard_queued(focus, b"grants-drawn");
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
        let key = keys::decode(event);
        if key == Some(Key::Escape) {
            break false;
        }
        // The view before this key, and after it.
        let (lent, whenever) = (held.rows(Section::Lent), held.rows(Section::Whenever));
        let before = View {
            vault,
            lent: &lent,
            whenever: &whenever,
            selected: selected.as_ref(),
        };
        let after_selected = match key {
            Some(k @ (Key::Up | Key::Down)) => match grants_panel::step(&before, k == Key::Down) {
                Some(next) => Some(next),
                None => continue,
            },
            Some(Key::Backspace) => {
                let Some(target) = grants_panel::revoke_target(&before) else {
                    log(b"GRANTS revoke none-selected\n");
                    continue;
                };
                let i = held.of(target.section)[target.index];
                let Some(id) = GrantId::of(&held.entries[i]) else {
                    continue;
                };
                let result = revoke(&id);
                super::Line::new()
                    .s(b"GRANTS revoke result=")
                    .s(match result {
                        RevokeResult::Revoked => b"revoked" as &[u8],
                        RevokeResult::NotFound => b"not-found",
                        RevokeResult::Failed => b"failed",
                    })
                    .s(b"\n")
                    .emit();
                drop((lent, whenever));
                let failed_now = (result == RevokeResult::Failed).then_some(&id);
                let old = core::mem::replace(&mut held, Held::new(Vec::new()));
                held = old.refill(grants_list(), failed_now);
                let (ol, ow) = (old.rows(Section::Lent), old.rows(Section::Whenever));
                let (nl, nw) = (held.rows(Section::Lent), held.rows(Section::Whenever));
                let old_view = View {
                    vault,
                    lent: &ol,
                    whenever: &ow,
                    selected: selected.as_ref(),
                };
                // The selection follows its row by identity while it failed
                // and is still listed; a row taken back leaves nothing
                // selected (so a held Backspace takes back at most one).
                let still = selected.clone().filter(|k| {
                    result == RevokeResult::Failed
                        && (nl.iter().map(|r| r.key(Section::Lent)))
                            .chain(nw.iter().map(|r| r.key(Section::Whenever)))
                            .any(|n| &n == k)
                });
                let new_view = View {
                    vault,
                    lent: &nl,
                    whenever: &nw,
                    selected: still.as_ref(),
                };
                let damage = g.damage(&old_view, &new_view);
                paint(scene, &room, &new_view, &g, &damage)?;
                selected = still;
                continue;
            }
            _ => continue,
        };
        let after = View {
            vault,
            lent: &lent,
            whenever: &whenever,
            selected: after_selected.as_ref(),
        };
        let damage = g.damage(&before, &after);
        paint(scene, &room, &after, &g, &damage)?;
        selected = after_selected;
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
