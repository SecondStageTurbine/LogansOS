// SPDX-License-Identifier: MPL-2.0
//! The TCP connections table (`tcp::connections`), in a module of its own so
//! that no other code can name the table (tcp-close-fin §9a, relay 908 item
//! 4). Its public operations are the whole of what can be done to it:
//!
//! - [`insert`], the one way in;
//! - with tcp-close-fin, [`retire`], the one way out: by identity, inserting
//!   the TIME-WAIT entry the connection is owed in the same step;
//! - without tcp-close-fin, the older removers ([`remove`], [`remove_this`]),
//!   compiled only there;
//! - readers that copy out (`get`, `len`, the tick's snapshots), which
//!   cannot change the table.
//!
//! xtask's `tcp_connections_have_one_remover` holds this list exactly: a new
//! public operation fails it until it is classified there.

use super::{FourTuple, TcpError, TcpSocket};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
#[cfg(not(feature = "net-tick"))]
use alloc::vec::Vec;
use spin::{Lazy, Mutex};

static CONNECTIONS: Lazy<Mutex<BTreeMap<FourTuple, Arc<TcpSocket>>>> =
    Lazy::new(|| Mutex::new(BTreeMap::new()));

/// #175 item 4: where the tick's last round over the table stopped.
#[cfg(feature = "net-tick")]
static CONNECTION_CURSOR: Mutex<Option<FourTuple>> = Mutex::new(None);

/// Insert `socket` under its tuple: `Busy` if a connection holds it, or (with
/// tcp-close-fin) if the tuple is in TIME-WAIT and this is a passive open.
/// Our own active open (SYN-SENT, reusing an ephemeral port) supersedes the
/// TIME-WAIT entry. Checked under `CONNECTIONS` (then `TIME_WAITS`), the
/// lock [`retire`] holds, so a retirement and an insert are ordered.
pub(super) fn insert(socket: Arc<TcpSocket>) -> Result<(), TcpError> {
    let tuple = socket.tuple();
    // Read before `CONNECTIONS`, so no lock order `CONNECTIONS` -> `inner`.
    #[cfg(feature = "tcp-close-fin")]
    let active_open = socket.state() == super::TcpState::SynSent;
    let mut table = CONNECTIONS.lock();
    if table.contains_key(&tuple) {
        return Err(TcpError::Busy);
    }
    #[cfg(feature = "tcp-close-fin")]
    {
        let mut waits = super::TIME_WAITS.lock();
        if waits.contains_key(&tuple) {
            if !active_open {
                return Err(TcpError::Busy);
            }
            waits.remove(&tuple);
        }
    }
    table.insert(tuple, socket);
    Ok(())
}

/// tcp-close-fin §9a: the one function that takes a connection out of the
/// table. Under `CONNECTIONS`: remove the entry for its tuple if it is this
/// socket, and if this call removed it and it is owed TIME-WAIT, insert the
/// entry in the same step (`CONNECTIONS`, then `TIME_WAITS`). A second call
/// finds it gone and does nothing. The caller that removed it releases its
/// orphan slot, after `CONNECTIONS`. Every caller has recorded what the
/// connection is owed under `inner` first, and released `inner`; a
/// connection with nothing recorded is kept, counted (§9a point 4).
#[cfg(feature = "tcp-close-fin")]
pub(super) fn retire(socket: &TcpSocket) {
    let owed = socket.owed();
    if crate::net::tcp_close_logic::retire_keeps(owed) {
        super::note_unrecorded_retire();
        return;
    }
    let removed = {
        let mut table = CONNECTIONS.lock();
        let removed = match table.get(&socket.tuple) {
            Some(entry) if core::ptr::eq(Arc::as_ptr(entry), socket) => table.remove(&socket.tuple),
            _ => None,
        };
        if let Some((seq, ack)) =
            crate::net::tcp_close_logic::retire_inserts(removed.is_some(), owed)
        {
            super::insert_time_wait(socket.tuple, socket.owner, seq, ack);
        }
        removed
    };
    if removed.is_some() {
        socket.release_orphan();
    }
    drop(removed);
}

/// Without tcp-close-fin: remove whatever holds `tuple` (main's behaviour).
#[cfg(not(feature = "tcp-close-fin"))]
pub(super) fn remove(tuple: FourTuple) -> Option<Arc<TcpSocket>> {
    CONNECTIONS.lock().remove(&tuple)
}

/// Without tcp-close-fin: remove `socket` if the entry for its tuple is still
/// this socket (a later connection may reuse the tuple).
#[cfg(not(feature = "tcp-close-fin"))]
pub(super) fn remove_this(socket: &TcpSocket) -> Option<Arc<TcpSocket>> {
    let mut table = CONNECTIONS.lock();
    match table.get(&socket.tuple) {
        Some(entry) if core::ptr::eq(Arc::as_ptr(entry), socket) => table.remove(&socket.tuple),
        _ => None,
    }
}

/// The connection holding `tuple`, if any (a clone).
pub(super) fn get(tuple: FourTuple) -> Option<Arc<TcpSocket>> {
    CONNECTIONS.lock().get(&tuple).cloned()
}

pub(super) fn len() -> usize {
    CONNECTIONS.lock().len()
}

/// The tick's connections, without the periodic tick: all of them (clones).
#[cfg(not(feature = "net-tick"))]
pub(super) fn snapshot() -> Vec<Arc<TcpSocket>> {
    CONNECTIONS.lock().values().cloned().collect()
}

/// #175 item 4: the tick's connections with the periodic tick: one round of
/// at most `TICK_BUDGET`, resuming where the last stopped (clones).
#[cfg(feature = "net-tick")]
pub(super) fn round_snapshot() -> alloc::vec::Vec<Arc<TcpSocket>> {
    super::round(&CONNECTIONS.lock(), &CONNECTION_CURSOR, |_, s| s.clone())
}
