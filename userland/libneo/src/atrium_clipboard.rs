// SPDX-License-Identifier: MPL-2.0
//! OT-88 C1: the WM's clipboard store (`docs/THINK-2026-12-04-c1-clipboard.md`
//! §2, §4, §5). Pure: no syscalls, no channel. The WM decodes an
//! `OP_CLIP_SET` or `OP_CLIP_GET` (`atrium_protocol::Clip`), receives a set's
//! raw message, and asks this store; the answer is the reply's status.
//!
//! The rules (§2.1), checked in this order, so a refusal names the first
//! rule broken:
//! 1. the session is locked: both refused (`STATUS_CLIP_LOCKED`); the lock
//!    outranks everything, Arthur included;
//! 2. Arthur reads only through the WM's trusted view, never here
//!    (`STATUS_CLIP_GRANT`, focused or not); he may set while focused, and
//!    every set of his is to be logged;
//! 3. only the client holding the keyboard may set or get
//!    (`STATUS_CLIP_FOCUS`), so a background app can neither read nor swap
//!    what the owner copied;
//! 4. one kind, UTF-8 text (`STATUS_CLIP_KIND`);
//! 5. a set: 1..=`CLIP_MAX` bytes (`STATUS_CLIP_SIZE`) of valid UTF-8
//!    (`STATUS_CLIP_TEXT`), refused whole, the old content kept; a get:
//!    something copied (`STATUS_CLIP_EMPTY`) that fits the asker's
//!    `max_len` (`STATUS_CLIP_SIZE`, never truncated: a cut can end inside
//!    a character).
//!
//! The store holds a copy of the bytes (§2), so its content outlives the
//! client that set it (§5), and so does its source tag (Arthur or an app).
//! It is in memory only, allocated once at its creation (§4), and cleared
//! only by a new set or [`Clipboard::clear`] (logout, shutdown).

use alloc::vec::Vec;

use crate::atrium_protocol::{
    CLIP_KIND_TEXT, CLIP_MAX, STATUS_CLIP_EMPTY, STATUS_CLIP_FOCUS, STATUS_CLIP_GRANT,
    STATUS_CLIP_KIND, STATUS_CLIP_LOCKED, STATUS_CLIP_SIZE, STATUS_CLIP_TEXT,
};

/// Who set the clipboard (§2.2, the source tag; D4's terminal notice reads
/// it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Arthur,
    App,
}

/// The asker, as the WM knows it when it serves the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asker {
    /// Client 0.
    pub arthur: bool,
    /// It holds the keyboard route now.
    pub focused: bool,
    /// The session is locked.
    pub locked: bool,
}

/// A set that was stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Arthur set it: the WM writes one record in his action log.
    pub log: bool,
}

pub struct Clipboard {
    bytes: Vec<u8>,
    source: Option<Source>,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Clipboard {
    /// An empty clipboard, its buffer allocated once at the cap.
    pub fn new() -> Self {
        Clipboard {
            bytes: Vec::with_capacity(CLIP_MAX as usize),
            source: None,
        }
    }

    /// Copy or cut: `bytes` is the set's raw message, already checked by the
    /// WM to be exactly the request's `len`. Refused whole, with the old
    /// content kept, on any rule broken.
    pub fn set(&mut self, asker: Asker, kind: u16, bytes: &[u8]) -> Result<Stored, u32> {
        if asker.locked {
            return Err(STATUS_CLIP_LOCKED);
        }
        if !asker.focused {
            return Err(STATUS_CLIP_FOCUS);
        }
        if kind != CLIP_KIND_TEXT {
            return Err(STATUS_CLIP_KIND);
        }
        if bytes.is_empty() || bytes.len() > CLIP_MAX as usize {
            return Err(STATUS_CLIP_SIZE);
        }
        if core::str::from_utf8(bytes).is_err() {
            return Err(STATUS_CLIP_TEXT);
        }
        self.bytes.clear();
        self.bytes.extend_from_slice(bytes);
        let source = if asker.arthur {
            Source::Arthur
        } else {
            Source::App
        };
        self.source = Some(source);
        Ok(Stored { log: asker.arthur })
    }

    /// Paste: the text, whole, for a client that takes up to `max_len`
    /// bytes.
    pub fn get(&self, asker: Asker, kind: u16, max_len: u32) -> Result<&[u8], u32> {
        if asker.locked {
            return Err(STATUS_CLIP_LOCKED);
        }
        if asker.arthur {
            return Err(STATUS_CLIP_GRANT);
        }
        if !asker.focused {
            return Err(STATUS_CLIP_FOCUS);
        }
        if kind != CLIP_KIND_TEXT {
            return Err(STATUS_CLIP_KIND);
        }
        if self.source.is_none() {
            return Err(STATUS_CLIP_EMPTY);
        }
        if self.bytes.len() > max_len as usize {
            return Err(STATUS_CLIP_SIZE);
        }
        Ok(&self.bytes)
    }

    /// The trusted view's read for Arthur (C1-A), after the owner's yes:
    /// the text and its source, with no focus or Arthur check (the view is
    /// the grant). Still nothing while locked.
    pub fn lend_to_view(&self, locked: bool) -> Result<(&[u8], Source), u32> {
        if locked {
            return Err(STATUS_CLIP_LOCKED);
        }
        match self.source {
            Some(source) => Ok((&self.bytes, source)),
            None => Err(STATUS_CLIP_EMPTY),
        }
    }

    pub fn source(&self) -> Option<Source> {
        self.source
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.source.is_none()
    }

    /// Logout or shutdown: nothing is kept (§2, never persisted).
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.source = None;
    }

    /// The buffer's capacity (a KAT holds it at the cap, never grown).
    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }
}
