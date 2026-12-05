// SPDX-License-Identifier: MPL-2.0
//! The `.arthur` gate's rules, pure: no locks, no I/O, host-tested by
//! `tools/private-tree-logic-tests`. The design is
//! `docs/THINK-2026-12-04-arthur-private-tree-gate.md` (§1.1 names, §1.2 the
//! mint, §1.5 the binding, §4 the control).
//!
//! **One fold.** A name is compared with case folded exactly as FAT folds it
//! (`char::to_uppercase`, character by character, both sides) and otherwise
//! as bytes. FAT's own lookup (`fs::fat`'s `same_name`) calls [`fold_eq`] too,
//! so no name FAT would resolve to `.arthur` escapes the path rule. Nothing
//! here normalizes Unicode, because no filesystem in the tree does; a
//! filesystem that resolves a name by anything but its own bytes may not be
//! mounted until it applies the same refusal (the mount condition, §1.1).

use alloc::string::String;

/// The private tree's name.
pub const ARTHUR: &str = ".arthur";

/// The sign-in store's name (`.system`), reserved by FAT's short-name rule
/// as well (§1.1, Q3).
pub const SYSTEM: &str = ".system";

/// `a` and `b` are the same name under FAT's case fold. The one fold the
/// path rule and FAT's lookup share.
pub fn fold_eq(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_uppercase)
        .eq(b.chars().flat_map(char::to_uppercase))
}

/// Whether one path component names a private tree (`.arthur`, any case).
pub fn is_private_name(name: &str) -> bool {
    fold_eq(name, ARTHUR)
}

/// The tree of a normalized path (no leading `/`; `fs::normalize_absolute_path`
/// gives one): the path up to and including its **first** private component.
/// `None` when no component is private. A nested `.arthur` never selects a
/// second tree: `neofs/.arthur/x/.arthur/y` is in `neofs/.arthur`.
pub fn tree_of(normalized: &str) -> Option<&str> {
    let mut start = 0usize;
    for part in normalized.split('/') {
        let end = start + part.len();
        if is_private_name(part) {
            return Some(&normalized[..end]);
        }
        start = end + 1;
    }
    None
}

/// What the caller holds, for the check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Holder<'a> {
    /// No `ArthurStore` cap.
    Nothing,
    /// The session root's cap: every tree.
    EveryTree,
    /// A cap bound to one tree (its normalized path).
    Tree(&'a str),
}

/// Whether a caller holding `holder` may reach the normalized `path`.
///
/// - Not private: yes.
/// - The every-tree cap: yes.
/// - A bound cap: only within its own tree, compared as bytes. A tree that
///   differs only in case is a different directory on NeoFS, so it is
///   refused.
/// - No cap: refused, unless `control` (the test-only
///   `neo-test-arthur-store-control`). The control lifts only this case:
///   a bound cap is still checked against its tree, so the cross-account
///   leg reads the same in both builds (§4).
pub fn permits(path: &str, holder: Holder<'_>, control: bool) -> bool {
    let Some(tree) = tree_of(path) else {
        return true;
    };
    match holder {
        Holder::EveryTree => true,
        Holder::Tree(bound) => bound == tree,
        Holder::Nothing => control,
    }
}

/// Why the mint refused (`SYS_SPAWN_ARTHUR_STORE`'s condition 3).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MintError {
    /// No inherited directory cap is private.
    NoPrivateScope,
    /// The inherited private scopes name two trees.
    TwoTrees,
}

/// Condition 3 (§1.2): the inherited directory caps' scopes (normalized)
/// that are private must all lie in one tree, and there must be at least
/// one. Returns that tree, the one the minted cap is bound to. Scopes that
/// aren't private (`boot`) are ignored. Arthur's real spawn passes his
/// memory folder and his `.arthur` scope: two scopes, one tree.
pub fn mint_tree<'a>(scopes: impl IntoIterator<Item = &'a str>) -> Result<String, MintError> {
    let mut found: Option<&str> = None;
    for scope in scopes {
        let Some(tree) = tree_of(scope) else {
            continue;
        };
        match found {
            None => found = Some(tree),
            Some(t) if t == tree => {}
            Some(_) => return Err(MintError::TwoTrees),
        }
    }
    found.map(String::from).ok_or(MintError::NoPrivateScope)
}

/// FAT's short-name refusal (§1.1): a lookup that matched an entry only by
/// its 8.3 short name, where the entry's long name is reserved (`.arthur`
/// or `.system`, any case), must not resolve to it. The lookup skips that
/// entry and keeps looking; the entry is still found by its long name,
/// which the path rule sees.
pub fn short_name_refused(long_name: &str, by_long: bool, by_short: bool) -> bool {
    by_short && !by_long && (fold_eq(long_name, ARTHUR) || fold_eq(long_name, SYSTEM))
}
