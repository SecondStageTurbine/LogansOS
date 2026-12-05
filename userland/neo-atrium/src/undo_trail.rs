// SPDX-License-Identifier: MPL-2.0
//! OT-127 I2a: the undo trail you drag back along, as a model
//! (`docs/THINK-2026-12-05-interface-i2-undo-trail.md`).
//!
//! One Workfield's trail: a bead per action of its turn, in log order. A bead
//! is *armed* when Seat L's view model has an undo entry for it that is still
//! available, *used* when that entry has been used, and *plain* otherwise.
//! A handle starts at "now" (after the last bead). Dragging it back previews
//! the armed steps after it; nothing changes on disk. Enter asks the WM to
//! undo exactly those steps, newest first ([`Trail::plan`]), through Seat L's
//! `undo`; each result comes back through [`Trail::mark_used`].
//!
//! This module decides nothing about authority: it only says which steps the
//! owner pointed at. An undo entry is matched to its action by `log_seq`, the
//! NAL1 record both come from (Seat L's §4b; confirmed by Seat L: the undo
//! entry carries the Done record's sequence).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use arthur_view_core::{Entry, Kind, outcome};

/// How a bead looks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BeadState {
    /// Changed nothing that can be put back (a read, a listing).
    Plain,
    /// Can still be undone: drawn with the undo shadow.
    Armed,
    /// Already undone: drawn hollow.
    Used,
}

/// One step of the turn.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bead {
    pub log_seq: u64,
    pub state: BeadState,
    /// The file the step touched, as the view model names it.
    pub path: String,
}

/// What Seat L's `undo(log_seq)` returned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UndoResult {
    Undone,
    /// Already used, or evicted: nothing to undo.
    Gone,
    /// Refused by Seat L's guards (a newer change to the same file, or the
    /// file no longer what Arthur wrote).
    Failed,
}

/// One Workfield's trail and its handle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trail {
    pub turn: u64,
    /// The beads the Workfield draws, and only those: at most
    /// [`crate::workfield::MAX_STEPS`], so nothing is ever planned that the
    /// owner can't see.
    pub beads: Vec<Bead>,
    /// Where the handle is: the beads at `point..` are previewed. Equal to
    /// `beads.len()` at "now".
    pub point: usize,
    /// The step whose undo Seat L refused: the plan stops there.
    pub refused: Option<u64>,
}

impl Trail {
    /// The trail of `turn` from the view model's entries: its actions in log
    /// order, the first [`crate::workfield::MAX_STEPS`] (the beads the
    /// Workfield draws). A bead is armed only when its action completed
    /// (`ACTION_DONE`) and the undo entry with its `log_seq` is available.
    pub fn of_turn(entries: &[Entry], turn: u64) -> Self {
        let mut actions: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.turn == turn && e.kind == Kind::Action)
            .collect();
        actions.sort_by_key(|e| e.log_seq);
        let beads: Vec<Bead> = actions
            .iter()
            .map(|a| {
                let undo = entries
                    .iter()
                    .find(|e| e.kind == Kind::Undo && e.log_seq == a.log_seq && a.log_seq != 0);
                let state = match undo.map(|u| u.outcome) {
                    _ if a.outcome != outcome::ACTION_DONE => BeadState::Plain,
                    Some(outcome::UNDO_AVAILABLE) => BeadState::Armed,
                    Some(_) => BeadState::Used,
                    None => BeadState::Plain,
                };
                Bead {
                    log_seq: a.log_seq,
                    state,
                    path: a.path.clone(),
                }
            })
            .take(crate::workfield::MAX_STEPS)
            .collect();
        let point = beads.len();
        Self {
            turn,
            beads,
            point,
            refused: None,
        }
    }

    /// The handle is at "now".
    pub fn at_now(&self) -> bool {
        self.point == self.beads.len()
    }

    /// Move the handle back over the next armed step (Left, or a drag one
    /// step left). Plain and used beads are passed over; with no armed step
    /// before the handle it stays.
    pub fn back(&mut self) {
        if let Some(i) = (0..self.point)
            .rev()
            .find(|&i| self.beads[i].state == BeadState::Armed)
        {
            self.point = i;
        }
    }

    /// Move the handle forward over the next armed step (Right), or to "now"
    /// when none is left.
    pub fn forward(&mut self) {
        self.point = (self.point + 1..self.beads.len())
            .find(|&i| self.beads[i].state == BeadState::Armed)
            .unwrap_or(self.beads.len());
    }

    /// Back to "now" (release, Esc); a refusal is cleared.
    pub fn reset(&mut self) {
        self.point = self.beads.len();
        self.refused = None;
    }

    /// Where a drag at fraction `num / den` of the trail's width puts the
    /// handle: the armed step nearest at or after it, or "now".
    pub fn drag_to(&mut self, num: usize, den: usize) {
        let n = self.beads.len();
        if den == 0 || n == 0 {
            return;
        }
        // In u128: `num · n` can't overflow (both fit in 64 bits).
        let at = ((num.min(den) as u128 * n as u128 + den as u128 / 2) / den as u128) as usize;
        self.point = (at..n)
            .find(|&i| self.beads[i].state == BeadState::Armed)
            .unwrap_or(n);
    }

    /// The steps previewed: the armed beads at or after the handle, oldest
    /// first (for drawing).
    pub fn previewed(&self) -> impl Iterator<Item = &Bead> {
        self.beads[self.point..]
            .iter()
            .filter(|b| b.state == BeadState::Armed)
    }

    /// What Enter asks the WM to undo: the previewed steps' log sequences,
    /// newest first, so no step is undone behind a newer one. Nothing after
    /// a refusal, until the handle is reset.
    pub fn plan(&self) -> Vec<u64> {
        if self.refused.is_some() {
            return Vec::new();
        }
        let mut seqs: Vec<u64> = self.previewed().map(|b| b.log_seq).collect();
        seqs.reverse();
        seqs
    }

    /// Take Seat L's result for `log_seq`; whether the WM may go on to the
    /// next step of the plan. `Undone` and `Gone` mark the bead used;
    /// `Failed` records the refusal and stops the plan there.
    pub fn apply(&mut self, log_seq: u64, result: UndoResult) -> bool {
        match result {
            UndoResult::Undone | UndoResult::Gone => {
                self.mark_used(log_seq);
                true
            }
            UndoResult::Failed => {
                self.refused = Some(log_seq);
                false
            }
        }
    }

    /// The line the trail shows after a refusal ([`FAILED`]), if any.
    pub fn refused_line(&self) -> Option<&'static str> {
        self.refused.map(|_| FAILED)
    }

    /// Seat L's `undo(log_seq)` returned `Undone` or `Gone`: the bead is used.
    pub fn mark_used(&mut self, log_seq: u64) {
        if let Some(b) = self.beads.iter_mut().find(|b| b.log_seq == log_seq)
            && b.state == BeadState::Armed
        {
            b.state = BeadState::Used;
        }
    }

    /// The heading's line while the handle is back:
    /// `Back 2 steps: notes.txt and plan.txt as they were before turn 4`.
    /// `None` at "now" or with nothing previewed.
    pub fn back_line(&self) -> Option<String> {
        let steps: Vec<&Bead> = self.previewed().collect();
        if steps.is_empty() {
            return None;
        }
        let mut names: Vec<&str> = Vec::new();
        for b in &steps {
            let name = b.path.rsplit('/').next().unwrap_or(&b.path);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let mut s = String::new();
        let n = steps.len();
        let _ = write!(s, "Back {n} step{}: ", if n == 1 { "" } else { "s" });
        match names.as_slice() {
            [one] => s.push_str(one),
            [rest @ .., last] => {
                s.push_str(&rest.join(", "));
                let _ = write!(s, " and {last}");
            }
            [] => {}
        }
        let _ = write!(
            s,
            " as {} before turn {}",
            if names.len() == 1 {
                "it was"
            } else {
                "they were"
            },
            self.turn
        );
        Some(s)
    }
}

impl Trail {
    /// How the Workfield draws this trail: each bead's look and the handle.
    pub fn marks(&self) -> crate::workfield::Marks {
        use crate::workfield::Mark;
        crate::workfield::Marks {
            beads: self
                .beads
                .iter()
                .map(|b| match b.state {
                    BeadState::Plain => Mark::Plain,
                    BeadState::Armed => Mark::Armed,
                    BeadState::Used => Mark::Used,
                })
                .collect(),
            point: self.point,
        }
    }
}

/// What the trail says when Seat L's `undo` returns `Failed`: its two guards
/// refuse when a newer, not-undone change to the same file exists, or when
/// the file no longer matches what Arthur wrote. Either way, the file has
/// changed since. (`Gone`, an entry already used or evicted, is drawn as used:
/// [`Trail::mark_used`].)
pub const FAILED: &str = "can't undo: the file has changed since";

/// The trail's last bead after an undo: `you undid 2 steps`.
pub fn undid_line(n: usize) -> String {
    let mut s = String::new();
    let _ = write!(s, "you undid {n} step{}", if n == 1 { "" } else { "s" });
    s
}
