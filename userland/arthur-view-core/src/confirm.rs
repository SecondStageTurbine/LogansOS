// SPDX-License-Identifier: MPL-2.0
//! The view model of a consequential-act confirm (THINK §A5.1, J.c.'s
//! answer to §6 Q3): what the WM shows when an act is not exactly what the
//! owner said. Its values come only from the WM's matcher: `about_to` is the
//! structured act's own field, `said` the owner's own words, never Arthur's.
//! The matcher (A5) fills it; Seat M's I1c draws it.

use alloc::string::String;
use alloc::vec::Vec;

/// The act about to happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pay,
    Send,
    Delete,
    /// Submit, enroll, register, sign up.
    Submit,
}

/// Where an instruction that isn't the owner's came from (J.c.'s (c)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    NoTurn,
    StaleTurn,
    Page,
    File,
    Message,
    Memory,
}

/// Why the confirm is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// (a) The owner's turn doesn't name this act.
    NotNamed,
    /// (b) These material fields differ from, or weren't in, what he said.
    Fields(Vec<&'static str>),
    /// (c) The instruction isn't the owner's on the trusted channel.
    NotFromOwner(Source),
}

/// One material field of the act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    /// The value in the owner's turn, if he gave one.
    pub said: Option<String>,
    /// The value in the structured act.
    pub about_to: String,
}

impl Field {
    /// The owner said this value (compared after the matcher's
    /// normalisation, which the matcher applies before building the view).
    pub fn matches(&self) -> bool {
        self.said.as_deref() == Some(self.about_to.as_str())
    }
}

/// The confirm as a view draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmView {
    pub act: Act,
    pub fields: Vec<Field>,
    pub reason: Reason,
}

impl ConfirmView {
    /// A confirm for (b): the reason lists exactly the fields that don't
    /// match, in the act's order. `None` when every field matches (then
    /// there is no (b) to confirm).
    pub fn for_fields(act: Act, fields: Vec<Field>) -> Option<Self> {
        let mismatched: Vec<&'static str> = fields
            .iter()
            .filter(|f| !f.matches())
            .map(|f| f.name)
            .collect();
        (!mismatched.is_empty()).then_some(Self {
            act,
            fields,
            reason: Reason::Fields(mismatched),
        })
    }

    /// The fields to draw as "you said / about to" (the ones that don't
    /// match); the rest are drawn as agreed.
    pub fn mismatched(&self) -> impl Iterator<Item = &Field> {
        self.fields.iter().filter(|f| !f.matches())
    }
}
