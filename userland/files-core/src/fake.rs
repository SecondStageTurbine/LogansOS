// SPDX-License-Identifier: MPL-2.0
//! An in-memory volume with F0's rules, for the KATs.
//!
//! - **A handle binds its path** and resolves it at every call, as F0's do
//!   (`fs/mod.rs:656-659`): rename a folder away and its handle is stale (a
//!   file at the path: `ENOTDIR`, also stale); make a new folder at the old
//!   path and the handle acts on the new one.
//! - **A handle's listing is stale once its folder changed by any other
//!   way** (F0's directory generation): a create by path (a paste's), a
//!   replace of a file in it (an editor's save), another process's change,
//!   or a change through another handle makes the next `readdir` `ESTALE`.
//!   A change through the handle itself keeps it current. Each folder path
//!   has a generation ([`FakeFs::touch`]); a handle remembers the one it
//!   last saw.
//! - A folder holds at most 64 entries, names are at most 47 bytes, rename
//!   never replaces, `unlink_at` takes only a file or an empty folder, and a
//!   model can't be unlinked (`EISDIR`).
//! - Errors are F0's errnos: a full folder, a name over 47 bytes and no space
//!   are all `EINVAL` ([`FsError::Invalid`]), never `FolderFull`, `NameTooLong`
//!   or `NoSpace`, so the KATs exercise Files' reading of `EINVAL`.
//! - A file's bytes change only by [`Fs::replace`], whole, as W1's
//!   `sys_file_replace` does: past 4 MiB or past the volume's room it fails
//!   and the file is unchanged.
//! - `readdir` returns entries in the order they were made (the disk's, not
//!   sorted), `batch` at a time.
//! - Any call can be made to fail once ([`FakeFs::fail_next`]; a create is
//!   its own [`Op::Create`]), and a rename
//!   can report `ESTALE` after it commits ([`FakeFs::stale_after_rename`]),
//!   as Muse's observation 2 describes.

use crate::fs::{DirEntry, FOLDER_MAX, Fs, FsError, Kind, NAME_MAX, Rights, Stat};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Dir(Vec<(String, Node)>),
    File { kind: Kind, bytes: Vec<u8> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    OpenDir,
    Readdir,
    Stat,
    Mkdir,
    Unlink,
    Rename,
    OpenFile,
    /// An `open_file` with create (fails before the plain-open `OpenFile`).
    Create,
    Read,
    Replace,
}

/// `sys_file_replace`'s limit: 4 MiB a file.
pub const REPLACE_MAX: usize = 4 * 1024 * 1024;

pub struct FakeFs {
    root: Node,
    /// Each open folder handle: its path and the generation it last saw.
    dirs: Vec<Option<(Vec<String>, u64)>>,
    /// Each folder path's generation (absent: 0).
    gens: BTreeMap<Vec<String>, u64>,
    clock: u64,
    files: Vec<Option<(Vec<String>, usize)>>,
    pub batch: usize,
    fails: Vec<(Op, FsError)>,
    pub stale_after_rename: bool,
    /// Bytes the volume can still take (a replace past it is `EINVAL`).
    pub space: usize,
    /// Paths `unlink_at` and `rename_at` refuse with `EBUSY`.
    pub busy: Vec<Vec<String>>,
    /// Every mutating call made, for KATs that check nothing else happened.
    pub log: Vec<String>,
}

pub fn p(s: &str) -> Vec<String> {
    s.split('/')
        .filter(|c| !c.is_empty())
        .map(String::from)
        .collect()
}

fn children(node: &Node) -> Option<&Vec<(String, Node)>> {
    match node {
        Node::Dir(c) => Some(c),
        Node::File { .. } => None,
    }
}

impl FakeFs {
    pub fn new() -> FakeFs {
        FakeFs {
            root: Node::Dir(Vec::new()),
            dirs: Vec::new(),
            gens: BTreeMap::new(),
            clock: 0,
            files: Vec::new(),
            batch: 3,
            fails: Vec::new(),
            stale_after_rename: false,
            space: usize::MAX,
            busy: Vec::new(),
            log: Vec::new(),
        }
    }

    pub fn fail_next(&mut self, op: Op, e: FsError) {
        self.fails.push((op, e));
    }

    fn injected(&mut self, op: Op) -> Result<(), FsError> {
        match self.fails.iter().position(|&(o, _)| o == op) {
            Some(i) => Err(self.fails.remove(i).1),
            None => Ok(()),
        }
    }

    fn node(&self, path: &[String]) -> Option<&Node> {
        let mut node = &self.root;
        for c in path {
            node = &children(node)?.iter().find(|(n, _)| n == c)?.1;
        }
        Some(node)
    }

    fn node_mut(&mut self, path: &[String]) -> Option<&mut Node> {
        let mut node = &mut self.root;
        for c in path {
            node = match node {
                Node::Dir(kids) => &mut kids.iter_mut().find(|(n, _)| n == c)?.1,
                Node::File { .. } => return None,
            };
        }
        Some(node)
    }

    /// The entries of the folder at `path`: stale if it isn't one.
    fn dir_mut(&mut self, path: &[String]) -> Result<&mut Vec<(String, Node)>, FsError> {
        match self.node_mut(path) {
            Some(Node::Dir(kids)) => Ok(kids),
            _ => Err(FsError::Stale),
        }
    }

    fn handle_path(&self, dir: &usize) -> Vec<String> {
        self.dirs[*dir].clone().expect("a closed handle used").0
    }

    fn generation(&self, folder: &[String]) -> u64 {
        self.gens.get(folder).copied().unwrap_or(0)
    }

    /// The folder at `folder` changed: its generation moves on, so every
    /// handle on it but the one acting ([`FakeFs::seen_now`]) lists stale.
    pub fn touch(&mut self, folder: &[String]) {
        self.clock += 1;
        self.gens.insert(folder.to_vec(), self.clock);
    }

    /// The folder at `path`, and every folder below it, is now a different
    /// object at that path (moved away, removed, or put there).
    fn touch_tree(&mut self, path: &[String]) {
        let below: Vec<Vec<String>> = self
            .gens
            .keys()
            .filter(|k| k.starts_with(path))
            .cloned()
            .collect();
        for k in below {
            self.touch(&k);
        }
        self.touch(path);
    }

    /// The acting handle stays current after its own change.
    fn seen_now(&mut self, dir: &usize) {
        let path = self.handle_path(dir);
        let now = self.generation(&path);
        if let Some((_, seen)) = self.dirs[*dir].as_mut() {
            *seen = now;
        }
    }

    // ---- Another process's changes ----

    pub fn ext_mkdir(&mut self, path: &str) {
        let mut path = p(path);
        let name = path.pop().unwrap();
        self.dir_mut(&path)
            .expect("parent")
            .push((name.clone(), Node::Dir(Vec::new())));
        self.touch(&path);
        path.push(name);
        self.touch_tree(&path);
    }

    pub fn ext_file(&mut self, path: &str, bytes: &[u8]) {
        self.ext_node(path, Kind::Regular, bytes);
    }

    pub fn ext_node(&mut self, path: &str, kind: Kind, bytes: &[u8]) {
        let mut path = p(path);
        let name = path.pop().unwrap();
        self.dir_mut(&path).expect("parent").push((
            name,
            Node::File {
                kind,
                bytes: bytes.to_vec(),
            },
        ));
        self.touch(&path);
    }

    pub fn ext_remove(&mut self, path: &str) -> Node {
        let mut path = p(path);
        let name = path.pop().unwrap();
        let kids = self.dir_mut(&path).expect("parent");
        let at = kids.iter().position(|(n, _)| *n == name).expect("entry");
        let node = kids.remove(at).1;
        self.touch(&path);
        path.push(name);
        self.touch_tree(&path);
        node
    }

    pub fn ext_rename(&mut self, from: &str, to: &str) {
        let node = self.ext_remove(from);
        let mut to = p(to);
        let name = to.pop().unwrap();
        self.dir_mut(&to)
            .expect("parent")
            .push((name.clone(), node));
        self.touch(&to);
        to.push(name);
        self.touch_tree(&to);
    }

    // ---- What the KATs read ----

    pub fn exists(&self, path: &str) -> bool {
        self.node(&p(path)).is_some()
    }

    pub fn bytes(&self, path: &str) -> Option<&[u8]> {
        match self.node(&p(path))? {
            Node::File { bytes, .. } => Some(bytes),
            Node::Dir(_) => None,
        }
    }

    /// Every path, with its node's kind and size (a folder's entry count).
    pub fn snapshot(&self) -> BTreeMap<String, (Kind, Vec<u8>)> {
        fn walk(prefix: &str, node: &Node, out: &mut BTreeMap<String, (Kind, Vec<u8>)>) {
            if let Node::Dir(kids) = node {
                for (name, kid) in kids {
                    let path = alloc::format!("{prefix}/{name}");
                    match kid {
                        Node::Dir(_) => {
                            out.insert(path.clone(), (Kind::Directory, Vec::new()));
                        }
                        Node::File { kind, bytes } => {
                            out.insert(path.clone(), (*kind, bytes.clone()));
                        }
                    }
                    walk(&path, kid, out);
                }
            }
        }
        let mut out = BTreeMap::new();
        walk("", &self.root, &mut out);
        out
    }

    /// Handles not yet closed.
    pub fn open_handles(&self) -> usize {
        self.dirs.iter().flatten().count() + self.files.iter().flatten().count()
    }

    fn check_name(name: &str) -> Result<(), FsError> {
        if name.len() > NAME_MAX
            || name.is_empty()
            || name.contains('/')
            || name.contains('\0')
            || name == "."
            || name == ".."
        {
            Err(FsError::Invalid)
        } else {
            Ok(())
        }
    }
}

fn stat_of(node: &Node) -> Stat {
    match node {
        Node::Dir(kids) => Stat {
            kind: Kind::Directory,
            empty_directory: kids.is_empty(),
            size: kids.len() as u64,
        },
        Node::File { kind, bytes } => Stat {
            kind: *kind,
            empty_directory: false,
            size: bytes.len() as u64,
        },
    }
}

impl Fs for FakeFs {
    type Dir = usize;
    type File = usize;

    fn open_dir(&mut self, path: &[String], _rights: Rights) -> Result<usize, FsError> {
        self.injected(Op::OpenDir)?;
        match self.node(path) {
            Some(Node::Dir(_)) => {}
            Some(Node::File { .. }) => return Err(FsError::Stale),
            None => return Err(FsError::NotFound),
        }
        let now = self.generation(path);
        self.gens.entry(path.to_vec()).or_insert(now);
        self.dirs.push(Some((path.to_vec(), now)));
        Ok(self.dirs.len() - 1)
    }

    fn readdir(
        &mut self,
        dir: &usize,
        cursor: &mut u64,
        out: &mut Vec<DirEntry>,
    ) -> Result<usize, FsError> {
        self.injected(Op::Readdir)?;
        let (path, seen) = self.dirs[*dir].clone().expect("a closed handle used");
        if self.generation(&path) != seen {
            return Err(FsError::Stale);
        }
        let batch = self.batch;
        let kids = self.dir_mut(&path)?;
        let start = *cursor as usize;
        let taken: Vec<DirEntry> = kids
            .iter()
            .skip(start)
            .take(batch)
            .map(|(name, node)| DirEntry {
                name: name.clone(),
                kind: stat_of(node).kind,
            })
            .collect();
        *cursor += taken.len() as u64;
        let n = taken.len();
        out.extend(taken);
        Ok(n)
    }

    fn stat_at(&mut self, dir: &usize, name: &str) -> Result<Stat, FsError> {
        self.injected(Op::Stat)?;
        let path = self.handle_path(dir);
        let kids = self.dir_mut(&path)?;
        kids.iter()
            .find(|(n, _)| n == name)
            .map(|(_, node)| stat_of(node))
            .ok_or(FsError::NotFound)
    }

    fn mkdir_at(&mut self, dir: &usize, name: &str) -> Result<(), FsError> {
        self.injected(Op::Mkdir)?;
        let path = self.handle_path(dir);
        Self::check_name(name)?;
        let kids = self.dir_mut(&path)?;
        if kids.iter().any(|(n, _)| n == name) {
            return Err(FsError::Exists);
        }
        if kids.len() >= FOLDER_MAX {
            return Err(FsError::Invalid);
        }
        kids.push((String::from(name), Node::Dir(Vec::new())));
        self.log.push(alloc::format!("mkdir {path:?} {name}"));
        self.touch(&path);
        let mut made = path.clone();
        made.push(String::from(name));
        self.touch_tree(&made);
        self.seen_now(dir);
        Ok(())
    }

    fn unlink_at(&mut self, dir: &usize, name: &str) -> Result<(), FsError> {
        self.injected(Op::Unlink)?;
        let mut path = self.handle_path(dir);
        path.push(String::from(name));
        if self.busy.contains(&path) {
            return Err(FsError::Busy);
        }
        path.pop();
        let kids = self.dir_mut(&path)?;
        let at = kids
            .iter()
            .position(|(n, _)| n == name)
            .ok_or(FsError::NotFound)?;
        match &kids[at].1 {
            Node::Dir(sub) if !sub.is_empty() => return Err(FsError::NotEmpty),
            Node::File {
                kind: Kind::Model | Kind::Symlink,
                ..
            } => return Err(FsError::Refused),
            _ => {}
        }
        kids.remove(at);
        self.log.push(alloc::format!("unlink {path:?} {name}"));
        self.touch(&path);
        path.push(String::from(name));
        self.touch_tree(&path);
        self.seen_now(dir);
        Ok(())
    }

    fn rename_at(
        &mut self,
        dir: &usize,
        name: &str,
        to: &usize,
        to_name: &str,
    ) -> Result<(), FsError> {
        self.injected(Op::Rename)?;
        let from_dir = self.handle_path(dir);
        let to_dir = self.handle_path(to);
        Self::check_name(to_name)?;
        let mut src = from_dir.clone();
        src.push(String::from(name));
        if self.busy.contains(&src) {
            return Err(FsError::Busy);
        }
        // Resolve both folders before changing anything.
        self.dir_mut(&to_dir)?;
        let kids = self.dir_mut(&from_dir)?;
        if !kids.iter().any(|(n, _)| n == name) {
            return Err(FsError::NotFound);
        }
        let mut dst = to_dir.clone();
        dst.push(String::from(to_name));
        if dst.starts_with(&src) && dst != src {
            return Err(FsError::Invalid);
        }
        let dst_kids = self.dir_mut(&to_dir)?;
        if dst_kids.iter().any(|(n, _)| n == to_name) {
            return Err(FsError::Exists);
        }
        if from_dir != to_dir && dst_kids.len() >= FOLDER_MAX {
            return Err(FsError::Invalid);
        }
        let kids = self.dir_mut(&from_dir)?;
        let at = kids.iter().position(|(n, _)| n == name).unwrap();
        let (_, node) = kids.remove(at);
        self.dir_mut(&to_dir)?.push((String::from(to_name), node));
        self.log.push(alloc::format!(
            "rename {from_dir:?} {name} {to_dir:?} {to_name}"
        ));
        self.touch(&from_dir);
        self.touch(&to_dir);
        self.touch_tree(&src);
        self.touch_tree(&dst);
        self.seen_now(dir);
        self.seen_now(to);
        if self.stale_after_rename {
            // Committed, but the source handle's reload failed (Muse obs. 2).
            return Err(FsError::Stale);
        }
        Ok(())
    }

    fn open_file(
        &mut self,
        path: &[String],
        create: bool,
        rights: Rights,
    ) -> Result<usize, FsError> {
        self.injected(if create { Op::Create } else { Op::OpenFile })?;
        let (name, parent) = path.split_last().ok_or(FsError::Refused)?;
        let kids = match self.node_mut(parent) {
            Some(Node::Dir(kids)) => kids,
            Some(Node::File { .. }) => return Err(FsError::Stale),
            None => return Err(FsError::NotFound),
        };
        match kids.iter().find(|(n, _)| n == name) {
            Some((_, Node::Dir(_))) => return Err(FsError::Refused),
            Some(_) if create => return Err(FsError::Exists),
            Some(_) => {}
            None if !create => return Err(FsError::NotFound),
            None => {
                Self::check_name(name)?;
                if kids.len() >= FOLDER_MAX {
                    return Err(FsError::Invalid);
                }
                if !rights.contains(Rights::WRITE) {
                    return Err(FsError::Refused);
                }
                kids.push((
                    name.clone(),
                    Node::File {
                        kind: Kind::Regular,
                        bytes: Vec::new(),
                    },
                ));
                self.log.push(alloc::format!("create {path:?}"));
                // A create by path: every handle on the folder lists stale.
                let folder = parent.to_vec();
                self.touch(&folder);
            }
        }
        self.files.push(Some((path.to_vec(), 0)));
        Ok(self.files.len() - 1)
    }

    fn read(&mut self, file: &usize, buf: &mut [u8]) -> Result<usize, FsError> {
        self.injected(Op::Read)?;
        let (path, pos) = self.files[*file].clone().expect("a closed file used");
        let Some(Node::File { bytes, .. }) = self.node(&path) else {
            return Err(FsError::Stale);
        };
        let n = buf.len().min(bytes.len().saturating_sub(pos)).min(4096);
        buf[..n].copy_from_slice(&bytes[pos..pos + n]);
        self.files[*file].as_mut().unwrap().1 += n;
        Ok(n)
    }

    fn replace(&mut self, file: &usize, buf: &[u8]) -> Result<(), FsError> {
        self.injected(Op::Replace)?;
        let (path, _) = self.files[*file].clone().expect("a closed file used");
        let space = self.space;
        let Some(Node::File { bytes, .. }) = self.node_mut(&path) else {
            return Err(FsError::Stale);
        };
        // The old bytes' room comes back; one commit, whole or not at all.
        let room = space.saturating_add(bytes.len());
        if buf.len() > REPLACE_MAX || buf.len() > room {
            return Err(FsError::Invalid);
        }
        *bytes = buf.to_vec();
        self.space = room - buf.len();
        // F0's replace commits a new entry in the folder (an editor's save
        // is enough to make Files' listing stale).
        let folder = path[..path.len() - 1].to_vec();
        self.touch(&folder);
        self.log
            .push(alloc::format!("replace {path:?} {} bytes", buf.len()));
        Ok(())
    }

    fn close_dir(&mut self, dir: usize) {
        assert!(self.dirs[dir].take().is_some(), "a folder closed twice");
    }

    fn close_file(&mut self, file: usize) {
        assert!(self.files[file].take().is_some(), "a file closed twice");
    }
}
