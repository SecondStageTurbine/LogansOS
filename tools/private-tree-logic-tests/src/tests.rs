// SPDX-License-Identifier: MPL-2.0
use crate::logic::*;

/// `fs::normalize_absolute_path`'s rule, restated for the KATs (the kernel's
/// own is `pub(crate)`): `//`, `.` and `..` folded, no leading `/`.
fn norm(path: &str) -> String {
    assert!(path.starts_with('/'));
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

#[test]
fn the_private_paths() {
    for path in [
        "/neofs/.arthur",
        "/neofs/.arthur/memory/x",
        "/neofs/home/a/.arthur/g",
        // After syntax.
        "/neofs//.arthur",
        "/neofs/./.arthur/x",
        "/neofs/x/../.arthur",
        // By the case fold.
        "/neofs/.ARTHUR/x",
        "/neofs/.Arthur",
    ] {
        assert!(tree_of(&norm(path)).is_some(), "{path}");
    }
    for path in [
        "/neofs/.arthurx",
        "/neofs/Documents/arthur",
        "/neofs/arthur",
        "/neofs/.arthur./x",
        "/neofs/.arthur /x",
        // Different bytes after the fold: a decomposed or look-alike spelling.
        "/neofs/.\u{0430}rthur",
        "/neofs/.arthu\u{0072}\u{0301}",
    ] {
        assert!(tree_of(&norm(path)).is_none(), "{path}");
    }
    // A name with no leading `/` is not a path the rule is asked about.
    assert!(tree_of(".arthur").is_some());
}

#[test]
fn the_tree_is_the_first_arthur() {
    assert_eq!(tree_of("neofs/.arthur/memory/x"), Some("neofs/.arthur"));
    assert_eq!(tree_of("neofs/.arthur/x/.arthur/y"), Some("neofs/.arthur"));
    assert_eq!(
        tree_of("neofs/home/a/.arthur/g"),
        Some("neofs/home/a/.arthur")
    );
    assert_eq!(tree_of(".arthur/x"), Some(".arthur"));
    assert_eq!(tree_of("neofs"), None);
    assert_eq!(tree_of(""), None);
}

#[test]
fn the_long_path_rows() {
    // A 47-byte dir-op name ending `.arthur` is not private (one component).
    let name = format!("{}.arthur", "x".repeat(47 - 7));
    assert_eq!(name.len(), 47);
    assert!(tree_of(&format!("neofs/{name}")).is_none());
    // A 256-byte path whose last component is `.arthur` is private.
    let lead = "a/".repeat(123);
    let path = format!("/{lead}x/.arthur");
    assert_eq!(path.len(), 256);
    assert!(tree_of(&norm(&path)).is_some());
}

#[test]
fn the_check() {
    let a = "neofs/home/a/.arthur";
    for control in [false, true] {
        // Not private: everyone.
        assert!(permits("neofs/Documents/x", Holder::Nothing, control));
        // The every-tree cap: every tree.
        assert!(permits(
            "neofs/home/b/.arthur/g",
            Holder::EveryTree,
            control
        ));
        // A bound cap: its own tree only, in both builds.
        assert!(permits("neofs/home/a/.arthur/g", Holder::Tree(a), control));
        assert!(permits("neofs/home/a/.arthur", Holder::Tree(a), control));
        assert!(!permits("neofs/home/b/.arthur/g", Holder::Tree(a), control));
        assert!(!permits("neofs/home/a/.ARTHUR/g", Holder::Tree(a), control));
        // Nested in its own tree: the first `.arthur` is the tree.
        assert!(permits(
            "neofs/home/a/.arthur/x/.arthur/y",
            Holder::Tree(a),
            control
        ));
    }
    // No cap: refused, except under the control.
    assert!(!permits("neofs/.arthur/m", Holder::Nothing, false));
    assert!(permits("neofs/.arthur/m", Holder::Nothing, true));
}

#[test]
fn the_mint_needs_one_tree() {
    // Arthur's real spawn: his memory folder, his scope, and /boot.
    assert_eq!(
        mint_tree(["neofs/.arthur/memory", "neofs/.arthur", "boot"]),
        Ok(String::from("neofs/.arthur"))
    );
    assert_eq!(
        mint_tree(["neofs/home/a/.arthur", "neofs/home"]),
        Ok(String::from("neofs/home/a/.arthur"))
    );
    assert_eq!(
        mint_tree(["neofs/.arthur", "neofs/home/a/.arthur"]),
        Err(MintError::TwoTrees)
    );
    assert_eq!(
        mint_tree(["neofs/home", "boot"]),
        Err(MintError::NoPrivateScope)
    );
    assert_eq!(mint_tree([]), Err(MintError::NoPrivateScope));
}

#[test]
fn fat_short_names_never_reach_a_reserved_entry() {
    // `.arthur`, found by its short name only: refused (the lookup goes on).
    assert!(short_name_refused(".arthur", false, true));
    assert!(short_name_refused(".ARTHUR", false, true));
    assert!(short_name_refused(".system", false, true));
    // By its long name (any case, as FAT folds): it resolves, and the path
    // rule makes it private.
    assert!(!short_name_refused(".arthur", true, true));
    assert!(!short_name_refused(".arthur", true, false));
    // Another entry's short name: not this rule's.
    assert!(!short_name_refused("notes.txt", false, true));
    assert!(!short_name_refused(".arthurx", false, true));
}

#[test]
fn the_fold_is_fats() {
    assert!(fold_eq(".arthur", ".ARTHUR"));
    assert!(fold_eq("straße", "STRASSE"));
    assert!(!fold_eq(".arthur", ".arthur "));
    assert!(!fold_eq(".arthur", ".\u{0430}rthur"));
}
