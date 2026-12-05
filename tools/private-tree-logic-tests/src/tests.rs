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

/// FAT's lookup, as `fs::fat::find` runs it over a directory: the first entry
/// `fat_matches` accepts.
fn find<'a>(dir: &[(&'a str, &'a str)], name: &str, refuse: bool) -> Option<&'a str> {
    dir.iter()
        .find(|(long, short)| fat_matches(long, short, name, refuse))
        .map(|(long, _)| *long)
}

#[test]
fn fat_lookup_refuses_a_reserved_entry_by_its_short_name() {
    // A directory whose `.arthur` and `.system` have the short names FAT
    // gives them, then a later entry whose own long name is `ARTHUR~1`.
    let dir = [
        (".arthur", "ARTHUR~1"),
        (".system", "SYSTEM~1"),
        ("notes.txt", "NOTES.TXT"),
        ("ARTHUR~1", "ARTHUR~2"),
    ];
    // On: the short name skips `.arthur` and reaches the later entry, the
    // one whose long name it is; `.system` is not reached at all.
    assert_eq!(find(&dir, "arthur~1", true), Some("ARTHUR~1"));
    assert_eq!(find(&dir, "SYSTEM~1", true), None);
    // By the long name, any case, it still resolves (the path rule sees it).
    assert_eq!(find(&dir, ".ARTHUR", true), Some(".arthur"));
    assert_eq!(find(&dir, "notes.txt", true), Some("notes.txt"));
    assert_eq!(find(&dir, "NOTES.TXT", true), Some("notes.txt"));
    // Off: exactly the old match, either name under the fold, first wins.
    assert_eq!(find(&dir, "arthur~1", false), Some(".arthur"));
    assert_eq!(find(&dir, "SYSTEM~1", false), Some(".system"));
    let old = |long: &str, short: &str, name: &str| fold_eq(long, name) || fold_eq(short, name);
    for (long, short) in dir {
        for name in [
            "arthur~1",
            ".arthur",
            "system~1",
            "NOTES.TXT",
            "x",
            "ARTHUR~2",
        ] {
            assert_eq!(
                fat_matches(long, short, name, false),
                old(long, short, name)
            );
        }
    }
}

/// A tree for the walk: a name and, for a directory, its children.
struct Node {
    name: &'static str,
    kids: Option<Vec<Node>>,
}

fn dir(name: &'static str, kids: Vec<Node>) -> Node {
    Node {
        name,
        kids: Some(kids),
    }
}

fn file(name: &'static str) -> Node {
    Node { name, kids: None }
}

/// An entry the walk owns: a reference into the fixture tree.
struct R<'a>(&'a Node);

fn walk(root: &Node, max_depth: usize) -> Result<bool, &'static str> {
    fn run<'a>(e: &R<'a>, max: usize) -> Result<bool, &'static str> {
        subtree_holds_private(
            e,
            0,
            max,
            &|e: &R<'a>| e.0.name,
            &mut |e: &R<'a>| Ok(e.0.kids.as_ref().map(|k| k.iter().map(R).collect())),
            &|| "too deep",
        )
    }
    run(&R(root), max_depth)
}

#[test]
fn the_ancestor_walk_finds_a_tree_at_any_depth() {
    let attic = dir(
        "attic",
        vec![dir(
            "p",
            vec![dir("a", vec![dir("b", vec![dir(".arthur", vec![])])])],
        )],
    );
    assert_eq!(walk(&attic, 8), Ok(true));
    // In another case, and as a file of that name: still a tree's name.
    let upper = dir("p", vec![file("x"), dir("y", vec![file(".ARTHUR")])]);
    assert_eq!(walk(&upper, 8), Ok(true));
    // The moved entry itself named as a tree.
    assert_eq!(walk(&dir(".Arthur", vec![]), 8), Ok(true));
    // Nothing private: false, every level read.
    let plain = dir(
        "plain",
        vec![dir(
            "sub",
            vec![file("a"), dir("c", vec![file(".arthurx")])],
        )],
    );
    assert_eq!(walk(&plain, 8), Ok(false));
    assert_eq!(walk(&file("f"), 0), Ok(false));
    // Deeper than the bound: the error, not a silent "no tree".
    let deep = dir("1", vec![dir("2", vec![dir("3", vec![dir("4", vec![])])])]);
    assert_eq!(walk(&deep, 2), Err("too deep"));
    assert_eq!(walk(&deep, 3), Ok(false));
}

/// `.system`'s rule before `arthur-store`, written out independently of
/// the module: a path whose first or second normalized component is
/// `.system` needs the cap.
fn old_system_rule(normalized: Option<&str>, holds: bool) -> bool {
    match normalized {
        None => true,
        Some(p) => {
            let parts: Vec<&str> = p.split('/').collect();
            let under = parts.first() == Some(&".system") || parts.get(1) == Some(&".system");
            holds || !under
        }
    }
}

#[test]
fn with_arthur_store_off_the_check_is_systems_old_rule() {
    let paths = [
        None,
        Some(""),
        Some("neofs"),
        Some("neofs/.system"),
        Some("neofs/.system/user"),
        Some(".system"),
        Some("neofs/a/.system"),
        Some("neofs/.SYSTEM"),
        Some("neofs/.arthur"),
        Some("neofs/.arthur/memory"),
        Some("neofs/home/a/.arthur/g"),
        Some("boot/.system"),
    ];
    for path in paths {
        for holds in [false, true] {
            assert_eq!(
                store_check(path, Some(holds), None),
                old_system_rule(path, holds),
                "{path:?} holds={holds}"
            );
        }
        // Neither store compiled: nothing refused.
        assert!(store_check(path, None, None));
        // `.arthur` alone: exactly what the table answered.
        assert!(store_check(path, None, Some(true)));
        assert_eq!(store_check(path, None, Some(false)), path.is_none());
    }
}

#[test]
fn the_binding_is_byte_exact() {
    // Two trees that differ only in case are two trees (on NeoFS, two
    // directories), so the mint refuses them as two.
    assert_eq!(
        mint_tree(["neofs/.arthur/memory", "neofs/.ARTHUR"]),
        Err(MintError::TwoTrees)
    );
    // A cap bound to `neofs/.arthur` doesn't reach `neofs/.ARTHUR`: the path
    // rule finds the second private (by the fold), the binding compares bytes.
    let bound = Holder::Tree("neofs/.arthur");
    assert!(permits("neofs/.arthur/memory/x", bound, false));
    assert!(!permits("neofs/.ARTHUR/memory/x", bound, false));
    assert!(!permits("neofs/.Arthur", bound, false));
    // The control never widens a bound cap.
    assert!(!permits("neofs/.ARTHUR/memory/x", bound, true));
}

/// The read-only FAT32 mount (`fs::fat32`'s `find_entry`) matches an
/// entry's one name (its long name, or its 8.3 name when it has none) with
/// `eq_ignore_ascii_case`, not `fold_eq`. That is safe for the gate because
/// ASCII case-equality implies the fold's equality: if it resolves an entry
/// that is a tree, the looked-up name folds to `.arthur` too, so the path
/// rule already made the path private. Pinned over ASCII case variants and
/// the characters whose full uppercase is ASCII (`ſ`→`S`, `ı`→`I`, `ﬅ`→`ST`,
/// the Kelvin sign) or changes length (`ß`→`SS`).
#[test]
fn fat32s_ascii_match_never_reaches_a_name_the_fold_misses() {
    let base = [
        ".arthur",
        ".ARTHUR",
        ".Arthur",
        ".arthuR",
        ".system",
        "memory",
        "notes.txt",
        ".arthur ",
        ".arthurx",
        "ARTHUR~1",
        ".ſarthur",
        ".arthur\u{212A}",
        ".ar\u{0131}hur",
        ".arthur\u{00DF}",
        ".arthurss",
        ".arthurSS",
        ".ar\u{FB05}hur",
        ".arstthur",
        "straße",
        "STRASSE",
        "\u{212A}elvin",
        "kelvin",
        "Kelvin",
    ];
    let mut names: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    for s in base {
        names.push(s.to_ascii_uppercase());
        names.push(s.to_ascii_lowercase());
    }
    let mut pairs = 0;
    for a in &names {
        for b in &names {
            if a.eq_ignore_ascii_case(b) {
                pairs += 1;
                assert!(fold_eq(a, b), "{a:?} ~ascii {b:?} but not under the fold");
                assert_eq!(is_private_name(a), is_private_name(b), "{a:?} vs {b:?}");
            }
        }
    }
    assert!(
        pairs > names.len(),
        "the table has case variants to compare"
    );
    // The converse doesn't hold, which is the strict direction: the fold
    // makes more names private than ASCII would match.
    assert!(
        fold_eq("stra\u{00DF}e", "STRASSE") && !"stra\u{00DF}e".eq_ignore_ascii_case("STRASSE")
    );
}
