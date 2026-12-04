// SPDX-License-Identifier: MPL-2.0
//! S2 check 7's predicate, pure so xtask's host tests can include it
//! (`#[path]`, the `*_logic.rs` precedent) without Servo.
//!
//! Check 7 asks for a display list the script thread sent *after the page's
//! script changed the DOM*, not just any display list. The anchor is the
//! script's `console.log`, which it sends right after its mutation: a list
//! sent after it laid out the post-mutation DOM, since the page's rectangle
//! queries build no display list (`layout_impl.rs:2120-2136`; a
//! `NodesFromPointQuery` would, `:2117-2119`, and the page makes none: Janus's
//! re-check of #129, item 4). A list sent only before the anchor fails, and so does a run
//! with no anchor (Janus's review of #129, relay 437, and the PM's ruling on
//! its anchor: `LoadStatus::Complete` comes after the one display list, so it
//! can't be the anchor). Both times are stamped on the script thread when the
//! message is sent (the paint callback and the embedder channel's waker run
//! during the send), so they are in that thread's program order.

/// Whether some display list was sent strictly after `anchor`. `false` when
/// there is no anchor.
pub fn displayed_after<T: PartialOrd + Copy>(lists: &[T], anchor: Option<T>) -> bool {
    match anchor {
        Some(a) => lists.iter().any(|&t| t > a),
        None => false,
    }
}
