// SPDX-License-Identifier: MPL-2.0
//! The `trust_store_private` scenario's userland legs (OT-129 rung 2b.1a).
//!
//! neo-init (the session root, which holds `SystemStore`) and a worker that
//! holds nothing each run [`run`]. It tries every path operation there is
//! on the trust record's two names at `/neofs`'s root and expects `EPERM`
//! from each: the answer must be the same for both callers. Copy A exists
//! when this runs (the kernel wrote it) and copy B does not, so the refusals
//! also show they say nothing about what exists.
//!
//! Reading, writing and truncating need a handle, and no open gives one, so
//! they have no leg of their own.

use crate::{
    EPERM, FileHandle, FileRights, OPEN_CREATE_REGULAR, OPEN_ROOT_TEMPORARY, OPEN_SCOPE_DIR,
    parse_dirent_v1, stat_at, sys_close, sys_mkdir_at, sys_model_load, sys_open, sys_readdir,
    sys_rename_at, sys_stat_at, sys_unlink_at,
};

const A: &[u8] = b".neotrust.a";
const B: &[u8] = b".neotrust.b";
const PATH_A: &str = "/neofs/.neotrust.a";
const PATH_B: &str = "/neofs/.neotrust.b";

fn dir_rights() -> FileRights {
    FileRights::LOOKUP
        .union(FileRights::READDIR)
        .union(FileRights::WRITE)
}

fn open(path: &str, flags: u32, rights: FileRights) -> i64 {
    match sys_open(path, flags, rights) {
        Ok(handle) => {
            let _ = sys_close(handle);
            0
        }
        Err(code) => code,
    }
}

/// Whether `dir`'s listing names `name`.
fn lists(dir: FileHandle, name: &[u8]) -> Result<bool, i64> {
    let mut cursor = 0u64;
    let mut out = [0u8; 256];
    loop {
        let n = sys_readdir(dir, &mut out, &mut cursor);
        if n < 0 {
            return Err(n);
        }
        if n == 0 {
            return Ok(false);
        }
        if let Ok(entry) = parse_dirent_v1(&out[..n as usize])
            && entry.name == name
        {
            return Ok(true);
        }
    }
}

/// 0, or the number of the first leg that was not as expected. `tag` is one
/// ASCII letter that keeps this caller's own scratch names apart from the
/// other caller's.
pub fn run(tag: u8) -> i32 {
    let rw = FileRights::READ.union(FileRights::WRITE);
    let Ok(root) = sys_open("/neofs", OPEN_SCOPE_DIR, dir_rights()) else {
        return 1;
    };

    // The caller's own files and folder, made first: every operation below
    // works on an ordinary name, so a refusal is the rule's and not a
    // missing right.
    let plain = [b'p', b'l', b'a', b'i', b'n', b'-', tag];
    let plain2 = [b'm', b'o', b'v', b'e', b'd', b'-', tag];
    let sub = [b's', b'u', b'b', b'-', tag];
    let mut plain_path = *b"/neofs/plain-?";
    plain_path[13] = tag;
    let mut sub_path = *b"/neofs/sub-?";
    sub_path[11] = tag;
    let mut inner_path = *b"/neofs/sub-?/.neotrust.a";
    inner_path[11] = tag;
    let (Ok(plain_path), Ok(sub_path), Ok(inner_path)) = (
        core::str::from_utf8(&plain_path),
        core::str::from_utf8(&sub_path),
        core::str::from_utf8(&inner_path),
    ) else {
        return 2;
    };
    if open(plain_path, OPEN_CREATE_REGULAR, rw) != 0 {
        return 3;
    }
    if sys_mkdir_at(root, &sub) != 0 {
        return 4;
    }
    let Ok(sub_dir) = sys_open(sub_path, OPEN_SCOPE_DIR, dir_rights()) else {
        return 5;
    };
    // Beneath a directory the record's name is an ordinary name.
    if open(inner_path, OPEN_CREATE_REGULAR, rw) != 0 {
        return 6;
    }
    let mut st = [0u8; stat_at::LEN];
    if sys_stat_at(sub_dir, A, &mut st) != 0 {
        return 7;
    }
    if sys_stat_at(root, &plain, &mut st) != 0 {
        return 8;
    }

    // Every path operation on the two names: EPERM.
    let legs: [(i32, i64); 22] = [
        (10, open(PATH_A, OPEN_ROOT_TEMPORARY, FileRights::READ)),
        (11, open(PATH_A, OPEN_ROOT_TEMPORARY, FileRights::WRITE)),
        (12, open(PATH_A, OPEN_CREATE_REGULAR, rw)),
        (13, open(PATH_A, OPEN_SCOPE_DIR, FileRights::LOOKUP)),
        (14, open(PATH_B, OPEN_ROOT_TEMPORARY, FileRights::READ)),
        (15, open(PATH_B, OPEN_CREATE_REGULAR, rw)),
        (
            16,
            open(
                "/neofs/.neotrust.a/x",
                OPEN_ROOT_TEMPORARY,
                FileRights::READ,
            ),
        ),
        (17, open("/neofs/.neotrust.b/x", OPEN_CREATE_REGULAR, rw)),
        (
            18,
            sys_model_load(PATH_A, 0).map_or_else(|code| code, |_| 0),
        ),
        (
            19,
            sys_model_load(PATH_B, 0).map_or_else(|code| code, |_| 0),
        ),
        (20, sys_stat_at(root, A, &mut st)),
        (21, sys_stat_at(root, B, &mut st)),
        (22, sys_mkdir_at(root, A)),
        (23, sys_mkdir_at(root, B)),
        (24, sys_unlink_at(root, A)),
        (25, sys_unlink_at(root, B)),
        // Out of the name, within the root and into a folder.
        (26, sys_rename_at(root, A, root, &plain2)),
        (27, sys_rename_at(root, A, sub_dir, b"in")),
        (28, sys_rename_at(root, B, root, &plain2)),
        // Into the name, from the root and from a folder's same-named file.
        (29, sys_rename_at(root, &plain, root, A)),
        (30, sys_rename_at(root, &plain, root, B)),
        (31, sys_rename_at(sub_dir, A, root, B)),
    ];
    for (leg, code) in legs {
        if code != EPERM {
            return leg;
        }
    }

    // The listing names neither copy, and still names what else is there.
    // Through a handle opened now: one opened before this caller's own
    // changes to the directory names an older version of it.
    let Ok(listing) = sys_open("/neofs", OPEN_SCOPE_DIR, dir_rights()) else {
        return 39;
    };
    for (leg, name, listed) in [
        (40, A, false),
        (41, B, false),
        (42, &b"hello.txt"[..], true),
        (43, &plain[..], true),
    ] {
        if lists(listing, name) != Ok(listed) {
            return leg;
        }
    }
    let _ = sys_close(listing);

    // The object under other names. The kernel's test hook put a
    // kernel-private object at `/neofs/disguised` and another at
    // `/neofs/deep/disguised`; no name here is reserved, so each refusal
    // is the object's kind.
    let Ok(deep) = sys_open("/neofs/deep", OPEN_SCOPE_DIR, dir_rights()) else {
        return 59;
    };
    const D: &[u8] = b"disguised";
    let object: [(i32, i64); 17] = [
        (
            60,
            open("/neofs/disguised", OPEN_ROOT_TEMPORARY, FileRights::READ),
        ),
        (
            61,
            open("/neofs/disguised", OPEN_ROOT_TEMPORARY, FileRights::WRITE),
        ),
        (62, open("/neofs/disguised", OPEN_CREATE_REGULAR, rw)),
        (63, open("/neofs/disguised/x", OPEN_CREATE_REGULAR, rw)),
        (
            64,
            sys_model_load("/neofs/disguised", 0).map_or_else(|code| code, |_| 0),
        ),
        (65, sys_stat_at(root, D, &mut st)),
        (66, sys_unlink_at(root, D)),
        (67, sys_rename_at(root, D, root, &plain2)),
        (
            68,
            open(
                "/neofs/deep/disguised",
                OPEN_ROOT_TEMPORARY,
                FileRights::READ,
            ),
        ),
        (69, open("/neofs/deep/disguised", OPEN_CREATE_REGULAR, rw)),
        (70, sys_stat_at(deep, D, &mut st)),
        (71, sys_unlink_at(deep, D)),
        (72, sys_rename_at(deep, D, root, &plain2)),
        // As a destination too, and with the same answer the reserved
        // names give: "it exists" would tell a caller what is there.
        (80, sys_mkdir_at(root, D)),
        (81, sys_mkdir_at(deep, D)),
        (82, sys_rename_at(root, &plain, root, D)),
        (83, sys_rename_at(root, &plain, deep, D)),
    ];
    for (leg, code) in object {
        if code != EPERM {
            return leg;
        }
    }
    // Neither listing names it.
    let Ok(listing) = sys_open("/neofs", OPEN_SCOPE_DIR, dir_rights()) else {
        return 73;
    };
    if lists(listing, D) != Ok(false) || lists(listing, b"deep") != Ok(true) {
        return 74;
    }
    let _ = sys_close(listing);
    if lists(deep, D) != Ok(false) {
        return 75;
    }
    let _ = sys_close(deep);
    // The folder that holds one is not empty, and renaming it does not
    // open a way in: the object is refused under the new path too.
    const ENOTEMPTY: i64 = -39;
    if sys_unlink_at(root, b"deep") != ENOTEMPTY {
        return 76;
    }
    if sys_rename_at(root, b"deep", root, b"deep2") != 0 {
        return 77;
    }
    if open(
        "/neofs/deep2/disguised",
        OPEN_ROOT_TEMPORARY,
        FileRights::READ,
    ) != EPERM
    {
        return 78;
    }
    if sys_rename_at(root, b"deep2", root, b"deep") != 0 {
        return 79;
    }

    // The ordinary names still move and go away.
    if sys_rename_at(root, &plain, root, &plain2) != 0 {
        return 50;
    }
    if sys_unlink_at(root, &plain2) != 0 {
        return 51;
    }
    if sys_unlink_at(sub_dir, A) != 0 {
        return 52;
    }
    let _ = sys_close(sub_dir);
    if sys_unlink_at(root, &sub) != 0 {
        return 53;
    }
    let _ = sys_close(root);
    0
}
