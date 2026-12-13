// SPDX-License-Identifier: MPL-2.0
//! The rules, case by case, and `StatAtV1` against hand-laid bytes: the
//! kernel's encoder and libneo's decoder, each written on its own.

use crate::dir_ops_logic::{
    self as logic, NameError, RenameRefusal, STAT_AT_V1_LEN, STAT_EMPTY_DIRECTORY, StatAtV1,
};
use crate::libneo_stat_at::{self as libneo, Kind, StatAt};

#[test]
fn names_follow_the_directory_entry() {
    assert_eq!(logic::check_name(b"notes.txt"), Ok("notes.txt"));
    assert_eq!(logic::check_name("año".as_bytes()), Ok("año"));
    assert_eq!(logic::check_name(&[b'n'; 47]).map(str::len), Ok(47));
    assert_eq!(logic::check_name(&[b'n'; 48]), Err(NameError::TooLong));
    assert_eq!(logic::check_name(b""), Err(NameError::Empty));
    assert_eq!(logic::check_name(b"a/b"), Err(NameError::Slash));
    assert_eq!(logic::check_name(b"/"), Err(NameError::Slash));
    assert_eq!(logic::check_name(b"a\0"), Err(NameError::Nul));
    assert_eq!(logic::check_name(b"."), Err(NameError::Dot));
    assert_eq!(logic::check_name(b".."), Err(NameError::Dot));
    assert_eq!(logic::check_name(b"..."), Ok("..."));
    assert_eq!(logic::check_name(b".hidden"), Ok(".hidden"));
    assert_eq!(logic::check_name(&[0xff, 0xfe]), Err(NameError::NotUtf8));
    // 47 bytes of UTF-8 that ends mid-character is not a name.
    let mut cut = [b'n'; 47];
    cut[46] = 0xc3;
    assert_eq!(logic::check_name(&cut), Err(NameError::NotUtf8));
}

#[test]
fn paths_join_from_the_root() {
    assert_eq!(logic::join(None, "a"), "a");
    assert_eq!(logic::join(Some("a/b"), "c"), "a/b/c");
    assert!(logic::components(None).is_empty());
    assert_eq!(logic::components(Some("a/b")), ["a", "b"]);
}

#[test]
fn only_the_roots_required_entries_are_pinned() {
    assert!(logic::is_pinned(&[], "hello.txt"));
    assert!(logic::is_pinned(&[], "model.neom"));
    assert!(!logic::is_pinned(&["a"], "hello.txt"));
    assert!(!logic::is_pinned(&[], "subdir"));
}

#[test]
fn the_trust_records_names_and_objects_are_the_kernels() {
    // The two names, at the root only, compared as bytes.
    for name in [".neotrust.a", ".neotrust.b"] {
        assert!(logic::is_kernel_private(&[], name));
        assert!(!logic::is_kernel_private(&["a"], name));
        // Refused whether or not anything has the name yet.
        assert!(logic::refused_to_userland(&[], name, false));
        assert!(logic::refused_to_userland(&[], name, true));
        // Beneath a directory the name is an ordinary one.
        assert!(!logic::refused_to_userland(&["a"], name, false));
    }
    for name in [
        ".NEOTRUST.A",
        ".neotrust.c",
        ".neotrust",
        ".neotrust.a ",
        "neotrust.a",
    ] {
        assert!(!logic::is_kernel_private(&[], name), "{name}");
        assert!(!logic::refused_to_userland(&[], name, false), "{name}");
    }
    // The object is refused under any name and at any depth.
    assert!(logic::refused_to_userland(&[], "renamed", true));
    assert!(logic::refused_to_userland(&["a", "b"], "renamed", true));
    assert!(!logic::refused_to_userland(&["a", "b"], "renamed", false));
    // The pinned names are another rule: they can be opened and read.
    assert!(!logic::refused_to_userland(&[], "hello.txt", false));

    // A whole path: the name itself, and anything written beneath it.
    // A listing leaves out a kernel-private object wherever it is, and
    // anything with a reserved name at the root, whatever its kind.
    for name in logic::KERNEL_PRIVATE_AT_ROOT {
        assert!(logic::unlisted(true, name, true));
        assert!(logic::unlisted(true, name, false), "an ordinary file there");
        assert!(!logic::unlisted(false, name, false), "the name elsewhere");
    }
    assert!(logic::unlisted(true, "renamed", true));
    assert!(logic::unlisted(false, "renamed", true));
    assert!(!logic::unlisted(true, "hello.txt", false));
    assert!(!logic::unlisted(false, "hello.txt", false));

    assert!(logic::path_refused_to_userland(&[".neotrust.a"]));
    assert!(logic::path_refused_to_userland(&[".neotrust.b", "x"]));
    assert!(!logic::path_refused_to_userland(&["a", ".neotrust.a"]));
    assert!(!logic::path_refused_to_userland(&["hello.txt"]));
    assert!(!logic::path_refused_to_userland(&[]));
}

#[test]
fn depth_leaves_room_for_the_entries_below() {
    let fifteen = ["d"; 15];
    let fourteen = ["d"; 14];
    // A file at depth 16 is the deepest mount accepts.
    assert!(logic::depth_fits(&fifteen, 0));
    assert!(!logic::depth_fits(&["d"; 16], 0));
    // An empty directory (height 1) may sit at depth 15, not 16.
    assert!(logic::depth_fits(&fourteen, 1));
    assert!(!logic::depth_fits(&fifteen, 1));
    assert!(logic::depth_fits(&[], logic::MAX_DEPTH - 1));
    assert!(!logic::depth_fits(&[], logic::MAX_DEPTH));
}

#[test]
fn a_rename_never_goes_into_itself() {
    // In place, and across: the length of the shared prefix.
    assert_eq!(logic::rename_check(&["a"], "b", &["a"], "c"), Ok(1));
    assert_eq!(logic::rename_check(&["a", "x"], "n", &["c"], "m"), Ok(0));
    assert_eq!(logic::rename_check(&["a", "b"], "n", &["a"], "n"), Ok(1));
    assert_eq!(logic::rename_check(&[], "c", &["a", "b"], "c"), Ok(0));
    // Onto itself, into itself, beneath itself.
    assert_eq!(
        logic::rename_check(&["a"], "b", &["a"], "b"),
        Err(RenameRefusal::IntoItself)
    );
    assert_eq!(
        logic::rename_check(&[], "a", &["a"], "x"),
        Err(RenameRefusal::IntoItself)
    );
    assert_eq!(
        logic::rename_check(&["p"], "a", &["p", "a", "b"], "x"),
        Err(RenameRefusal::IntoItself)
    );
    // A sibling that shares a prefix of the name is not beneath it.
    assert_eq!(logic::rename_check(&[], "a", &["ab"], "x"), Ok(0));
}

#[test]
fn remove_keeps_the_others_in_order() {
    let mut entries = vec!["a", "b", "c"];
    assert_eq!(logic::remove_named(&mut entries, "b", |e| e), Some("b"));
    assert_eq!(entries, ["a", "c"]);
    assert_eq!(logic::remove_named(&mut entries, "z", |e| e), None);
}

/// The byte oracle: replies laid out here by hand (kind u32 LE at 0, flags
/// u32 LE at 4, size u64 LE at 8), not by either side's code.
#[test]
fn stat_at_v1_matches_hand_laid_bytes() {
    let empty_dir: [u8; 16] = [
        0x01, 0x00, 0x00, 0x00, // kind 1, a directory
        0x01, 0x00, 0x00, 0x00, // flags: empty
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 0 entries
    ];
    let file: [u8; 16] = [
        0x02, 0x00, 0x00, 0x00, // kind 2, a regular file
        0x00, 0x00, 0x00, 0x00, // no flags
        0x34, 0x12, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // 0x1_0000_1234 bytes
    ];
    let model: [u8; 16] = [
        0x04, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x00, 0x00, 0x40, 0, 0, 0, 0,
    ];
    assert_eq!(STAT_AT_V1_LEN, 16);
    assert_eq!(libneo::LEN, 16);
    let cases = [
        (
            empty_dir,
            StatAtV1 {
                kind: logic::KIND_DIRECTORY,
                flags: STAT_EMPTY_DIRECTORY,
                size: 0,
            },
            StatAt {
                kind: Kind::Directory,
                empty_directory: true,
                size: 0,
            },
        ),
        (
            file,
            StatAtV1 {
                kind: logic::KIND_REGULAR,
                flags: 0,
                size: 0x1_0000_1234,
            },
            StatAt {
                kind: Kind::Regular,
                empty_directory: false,
                size: 0x1_0000_1234,
            },
        ),
        (
            model,
            StatAtV1 {
                kind: logic::KIND_MODEL,
                flags: 0,
                size: 0x4000_0000,
            },
            StatAt {
                kind: Kind::Model,
                empty_directory: false,
                size: 0x4000_0000,
            },
        ),
    ];
    for (bytes, kernel, user) in cases {
        assert_eq!(kernel.encode(), bytes);
        assert_eq!(StatAtV1::decode(&bytes), Some(kernel));
        assert_eq!(StatAt::decode(&bytes), Some(user));
    }
    assert_eq!(libneo::FLAG_EMPTY_DIRECTORY, STAT_EMPTY_DIRECTORY);
}

#[test]
fn libneo_refuses_what_it_does_not_know() {
    let mut bytes = [0u8; 16];
    bytes[0] = 2;
    assert!(StatAt::decode(&bytes).is_some());
    assert_eq!(StatAt::decode(&bytes[..15]), None);
    bytes[0] = 5;
    assert_eq!(StatAt::decode(&bytes), None);
    bytes[0] = 0;
    assert_eq!(StatAt::decode(&bytes), None);
    bytes[0] = 2;
    bytes[4] = 0x02;
    assert_eq!(StatAt::decode(&bytes), None);
}

/// #106 F1: a handle publishes a reload only when it is newer. Chad's
/// schedule on one shared handle, as stores to the handle's state: operation
/// 2's reload (generation 7) lands first, then operation 1's older reload
/// (generation 5), then operation 2's delayed generation store. With "store
/// whatever arrives" the listing ends at 5 under generation 7 (a stale
/// listing that passes the check); with `newer_generation` both end at 7.
#[test]
fn a_late_older_reload_never_replaces_a_newer_one() {
    fn publish(held: &mut Option<u32>, new: Option<u32>) {
        if logic::newer_generation(new, *held) {
            *held = new;
        }
    }
    let (op1, op2) = (Some(5), Some(7));
    // The inode's listing, then the handle's generation.
    let mut listing = Some(3);
    let mut handle = Some(3);
    publish(&mut listing, op2);
    publish(&mut listing, op1);
    publish(&mut handle, op1);
    publish(&mut handle, op2);
    assert_eq!((listing, handle), (op2, op2));

    // The unguarded stores Chad's finding describes, for contrast: each
    // field keeps the last store, so the listing is operation 1's and the
    // generation operation 2's.
    let last = |stores: &[Option<u32>]| stores.last().copied().flatten();
    assert_ne!(last(&[op2, op1]), last(&[op1, op2]));

    assert!(logic::newer_generation(Some(1), None));
    assert!(!logic::newer_generation(None, Some(1)));
    assert!(!logic::newer_generation(Some(4), Some(4)));
}

/// #106 relay 405: the blocks F0 pins are exactly the superblock copies the
/// commit publishes. Both use `superblock_copy_on_device`; a writable mount
/// refuses a device where a copy fits but its 4 KiB block does not. The
/// offsets and sizes are the format's (`docs/specs/neofs-format.md` §3),
/// written out here, not taken from the kernel.
#[test]
fn pinned_superblock_blocks_are_the_published_copies() {
    use crate::commit_logic::{
        superblock_copies_pinnable, superblock_copy_block_on_device, superblock_copy_on_device,
    };
    const OFFSETS: [u64; 3] = [0, 1 << 20, 64 << 20];
    const COPY: u64 = 512;
    const BLOCK: u64 = 4096;
    let pinnable = |bytes: u64| superblock_copies_pinnable(&OFFSETS, COPY, BLOCK, bytes);

    // Chad's geometry: 64 MiB plus 512 bytes. The third copy fits, so the
    // commit would publish it, but its block (16384) does not: no pin, so
    // the writable mount is refused.
    let chad = (64 << 20) + 512;
    assert!(superblock_copy_on_device(64 << 20, COPY, chad));
    assert!(!superblock_copy_block_on_device(64 << 20, BLOCK, chad));
    assert!(!pinnable(chad));
    // The same at the second copy: 1 MiB plus 512 to 1 MiB plus 4095.
    assert!(!pinnable((1 << 20) + 512));
    assert!(!pinnable((1 << 20) + 4095));
    assert!(!pinnable((64 << 20) + 4095));
    // A copy that doesn't fit isn't published, so needs no pin.
    assert!(pinnable(64 << 20));
    assert!(pinnable((64 << 20) + 511));
    assert!(pinnable((1 << 20) + 511));
    assert!(pinnable(1 << 20));
    // Whole blocks: pinnable.
    assert!(pinnable((64 << 20) + 4096));
    assert!(pinnable(128 << 20));
    assert!(pinnable(4096));
    // Below one block the first copy fits but its block doesn't.
    assert!(!pinnable(512));
    assert!(pinnable(511));
    // Nothing overflows near the top.
    assert!(!superblock_copy_on_device(u64::MAX - 100, COPY, u64::MAX));
    assert!(pinnable(u64::MAX));

    // Over every size in 512-byte steps around each copy: when the mount
    // is allowed, every copy the commit publishes has its whole block on
    // the device (the pin covers it), and vice versa for refused ones.
    for &offset in &OFFSETS {
        for step in 0..=24u64 {
            let bytes = (offset + step * 512).max(1);
            let published: alloc::vec::Vec<u64> = OFFSETS
                .iter()
                .copied()
                .filter(|&o| superblock_copy_on_device(o, COPY, bytes))
                .collect();
            let whole = published
                .iter()
                .all(|&o| superblock_copy_block_on_device(o, BLOCK, bytes));
            assert_eq!(pinnable(bytes), whole, "device of {bytes} bytes");
        }
    }
}
