// SPDX-License-Identifier: MPL-2.0
//! An executable MODEL of the rules of
//! `docs/THINK-2026-12-13-write-guard-table-wins.md` (revision 3), and the
//! reviewers' counterexamples run against it. **This is not guard code.**
//! It lives in the test crate only; the kernel's guard is unchanged. It
//! exists so each counterexample is a test with a result, not an argument.
//!
//! The model is written the way the note says the guard must be built: as
//! a filter over what `main`'s guard allows (`judge_with_partitions`), so
//! it can only remove permissions.
//!
//! The "live volume" evidence is a [`Witness`]. In the kernel it would come
//! from a read-only mount. Here it comes from [`walk`], a reader written
//! for this model from `docs/specs/neofs-format.md` alone: it does what the
//! kernel's mount does (takes the newest copy whose tree verifies, checks
//! the free map against the reachable set) and two things the kernel's
//! mount does not do today and the note asks for: it hashes every file,
//! and it requires every byte it does not hash to be zero.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use super::gpt_logic::{Layout, gpt_layout};
use super::gpt_oracle::{DISK_GUID, ESP_GUID, NEOFS_GUID};
use super::gpt_tests::Sparse;
use super::write_guard_logic::{
    Arming, Claim, Disk, Extent, LOG_REGION_OFFSET, NEOFS_MAGIC, NEOFS_SUPERBLOCK_OFFSETS, Table,
    WriteMarker, judge_with_partitions, neofs_volume_bytes, partition_claims,
    provisioning_log_header, read_table, scratch_sector, seal,
};

const MIB: u64 = 1024 * 1024;
const BLOCK: u64 = 4096;

// ----------------------------------------------------------- the witness

/// What a read-only mount verified: the superblock copy it selected, and
/// the blocks of its tree. **Every byte of every block in `blocks` has been
/// checked:** it is under a hash the tree carries, or it was read and is
/// zero, or it is a pointer slot in use (a block number checked for range
/// and for a single owner, leading to content under a hash). Block 0 is
/// the one exception: its first sector is the superblock and the rest is
/// rule V's own check. A secondary copy slot that is neither a sealed copy
/// nor all zero is NOT in the set.
#[derive(Clone)]
pub struct Witness {
    pub superblock: [u8; 512],
    pub blocks: BTreeSet<u64>,
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// The walk of one superblock copy's tree.
struct Walk<'a> {
    disk: &'a dyn Disk,
    base: u64,
    total: u64,
    /// The witnessed set.
    blocks: BTreeSet<u64>,
    /// The copy slots: ours by position, so no inode, data, pointer or map
    /// block may be one of them, whether or not the slot is witnessed.
    slots: BTreeSet<u64>,
}

fn all_zero(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| b == 0)
}

impl Walk<'_> {
    fn block(&self, index: u64) -> Option<Vec<u8>> {
        let mut bytes = vec![0u8; BLOCK as usize];
        (index < self.total && self.disk.read(self.base + index * BLOCK, &mut bytes))
            .then_some(bytes)
    }

    /// Account for a block of the tree. A block named twice, a copy slot,
    /// or a block outside the volume ends the walk.
    fn take(&mut self, index: u64) -> Option<()> {
        (index < self.total && !self.slots.contains(&index) && self.blocks.insert(index))
            .then_some(())
    }

    /// An inode and everything below it. The field rules are the kernel
    /// parser's (`kernel/src/fs/neofs/format.rs`, `parse_inode` and
    /// `parse_directory_entries`), plus the zero rule.
    fn inode(&mut self, index: u64, expect_kind: Option<u8>, depth: usize) -> Option<()> {
        if depth > 16 {
            return None;
        }
        self.take(index)?;
        let bytes = self.block(index)?;
        let (inode, padding) = bytes.split_at(256);
        // The inode's checksum covers its first 224 bytes; the rest of its
        // block must be zero.
        if &inode[..8] != b"NEOFSINO" || seal(&inode[..224]) != inode[224..] || !all_zero(padding) {
            return None;
        }
        // type_version 1, flags 0, the reserved field zero, a generation.
        if inode[9] != 1
            || inode[10..12] != [0, 0]
            || !all_zero(&inode[160..224])
            || inode[12..16] == [0; 4]
        {
            return None;
        }
        let kind = inode[8];
        if !matches!(kind, 0 | 1 | 3) || expect_kind.is_some_and(|k| k != kind) {
            return None;
        }
        let size = u64_at(inode, 16);
        let count = u64_at(inode, 24);
        // The model reads direct and single-indirect files only.
        if count != size.div_ceil(BLOCK)
            || count > 520
            || u64_at(inode, 136) != 0
            || u64_at(inode, 144) != 0
        {
            return None;
        }
        let mut data = Vec::new();
        for slot in 0..8u64 {
            let pointer = u64_at(inode, 32 + slot as usize * 8);
            if slot < count {
                data.push(pointer);
            } else if pointer != 0 {
                return None;
            }
        }
        let indirect = u64_at(inode, 96);
        if count > 8 {
            self.take(indirect)?;
            let pointers = self.block(indirect)?;
            for slot in 0..512u64 {
                let pointer = u64_at(&pointers, slot as usize * 8);
                if slot < count - 8 {
                    data.push(pointer);
                } else if pointer != 0 {
                    return None;
                }
            }
        } else if indirect != 0 {
            return None;
        }
        let mut content = Vec::new();
        for pointer in data {
            // Block 0 is the superblock's: never a data block.
            if pointer == 0 {
                return None;
            }
            self.take(pointer)?;
            content.extend(self.block(pointer)?);
        }
        // The hash covers `size` bytes; what follows in the last block must
        // be zero, or it is not ours to vouch for.
        let (hashed, slack) = content.split_at(size as usize);
        if seal(hashed) != inode[104..136] || !all_zero(slack) {
            return None;
        }
        if kind == 1 {
            // The entry count times 64 is the directory's length.
            let entries = u32::from_le_bytes(inode[156..160].try_into().unwrap()) as u64;
            if entries * 64 != size {
                return None;
            }
            for entry in hashed.chunks_exact(64) {
                // A name ends in NUL with zeros after it; the reserved
                // bytes are zero; the name is UTF-8.
                let end = entry[..48].iter().position(|&b| b == 0)?;
                if !all_zero(&entry[end + 1..48])
                    || !all_zero(&entry[57..64])
                    || std::str::from_utf8(&entry[..end]).is_err()
                {
                    return None;
                }
                let child = u64_at(entry, 48);
                if child != 0 {
                    self.inode(child, Some(entry[56]), depth + 1)?;
                }
            }
        }
        Some(())
    }
}

/// The kernel parser's rules for a superblock's fields
/// (`parse_superblock`), after the seal and the versions.
fn superblock_fields_valid(sb: &[u8; 512]) -> bool {
    let (total, next_free, generation, root) = (
        u64_at(sb, 16),
        u64_at(sb, 24),
        u64_at(sb, 32),
        u64_at(sb, 40),
    );
    all_zero(&sb[13..16])
        && u32::from_le_bytes(sb[80..84].try_into().unwrap()) == 256
        && generation != 0
        && total != 0
        && root != 0
        && root < total
        && next_free <= total
}

/// Verify the tree one superblock copy names.
fn verify(disk: &dyn Disk, base: u64, sb: &[u8; 512]) -> Option<BTreeSet<u64>> {
    if !superblock_fields_valid(sb) {
        return None;
    }
    let total = u64_at(sb, 16);
    let next_free = u64_at(sb, 24);
    let mut walk = Walk {
        disk,
        base,
        total,
        blocks: BTreeSet::new(),
        slots: BTreeSet::new(),
    };
    // Block 0: the primary. (Its remainder is rule V's own check.)
    walk.slots.insert(0);
    walk.blocks.insert(0);
    // A secondary slot is witnessed only when every byte of its block is
    // accounted for: a sealed copy with zeros after it, or a block that is
    // zero throughout. Otherwise the slot stays ours by position, but its
    // bytes are not vouched for and the guard's probes see them.
    for offset in &NEOFS_SUPERBLOCK_OFFSETS[1..] {
        let index = offset / BLOCK;
        if index < total {
            walk.slots.insert(index);
            let bytes = walk.block(index)?;
            let copy: &[u8; 512] = bytes[..512].try_into().unwrap();
            if all_zero(&bytes[512..]) && (sealed(copy) || all_zero(copy)) {
                walk.blocks.insert(index);
            }
        }
    }
    // The free map: its blocks, and its hash over all of their bytes. An
    // all-zero extension is the legacy format with no map, which mounts.
    let map = if all_zero(&sb[88..480]) {
        None
    } else {
        let (start, count) = (u64_at(sb, 88), u64_at(sb, 96));
        if !all_zero(&sb[136..480]) || start == 0 || count != total.div_ceil(32_768) {
            return None;
        }
        let mut map = Vec::new();
        for index in start..start.checked_add(count)? {
            walk.take(index)?;
            map.extend(walk.block(index)?);
        }
        if seal(&map) != sb[104..136] {
            return None;
        }
        Some(map)
    };
    // The root, by the superblock's hash of its 256 bytes.
    let root = u64_at(sb, 40);
    if seal(&walk.block(root)?[..256]) != sb[48..80] {
        return None;
    }
    walk.inode(root, Some(1), 0)?;
    // The free map against what was reached: nothing reachable, and no
    // copy slot, is free; nothing past the high-water mark is free.
    if let Some(map) = map {
        for index in 0..total {
            let free = map[(index / 8) as usize] & (1 << (index % 8)) != 0;
            let ours = walk.blocks.contains(&index) || walk.slots.contains(&index);
            if free && (ours || index >= next_free) {
                return None;
            }
        }
    }
    Some(walk.blocks)
}

/// A read-only mount of `[base, base + len)`: the sealed copies, newest
/// generation first, and the first whose tree verifies.
pub fn walk(disk: &dyn Disk, base: u64, len: u64) -> Option<Witness> {
    let mut copies: Vec<[u8; 512]> = Vec::new();
    for offset in NEOFS_SUPERBLOCK_OFFSETS {
        let mut sb = [0u8; 512];
        if offset + 512 <= len
            && disk.read(base + offset, &mut sb)
            && neofs_volume_bytes(&sb).is_some_and(|bytes| bytes <= len)
        {
            copies.push(sb);
        }
    }
    copies.sort_by_key(|sb| std::cmp::Reverse(u64_at(sb, 32)));
    copies.into_iter().find_map(|superblock| {
        verify(disk, base, &superblock).map(|blocks| Witness { superblock, blocks })
    })
}

// ------------------------------------------------------------- the model

/// A region of a disk with its first sector and every witnessed block
/// reading as zero: what is left once our verified volume is taken away.
struct Blanked<'a> {
    inner: &'a dyn Disk,
    base: u64,
    len: u64,
    blocks: &'a BTreeSet<u64>,
}

impl Disk for Blanked<'_> {
    fn capacity(&self) -> u64 {
        self.len
    }
    fn sector_size(&self) -> u64 {
        self.inner.sector_size()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> bool {
        if offset + out.len() as u64 > self.len || !self.inner.read(self.base + offset, out) {
            return false;
        }
        for (i, b) in out.iter_mut().enumerate() {
            let at = offset + i as u64;
            if at < 512 || self.blocks.contains(&(at / BLOCK)) {
                *b = 0;
            }
        }
        true
    }
}

/// Rule M: an md 1.0 or 0.90 superblock at its place near the end.
fn md_at_end(disk: &dyn Disk) -> bool {
    let cap = disk.capacity();
    let places = [
        (cap & !0xfff).checked_sub(0x2000),
        (cap & !0xffff).checked_sub(0x1_0000),
    ];
    places.into_iter().flatten().any(|at| {
        let mut magic = [0u8; 4];
        at + 4 <= cap
            && (!disk.read(at, &mut magic)
                || magic == [0xfc, 0x4e, 0x2b, 0xa9]
                || magic == [0xa9, 0x2b, 0x4e, 0xfc])
    })
}

/// A sealed superblock under our magic, whatever its versions.
fn sealed(sb: &[u8; 512]) -> bool {
    &sb[..8] == NEOFS_MAGIC && seal(&sb[..480]) == sb[480..]
}

/// Rules V and X over `[base, base + len)`: a valid primary at the start,
/// block 0's remainder zero, every sealed copy naming the same volume, at
/// least two of them, a witness for one of them, and nothing recognised
/// left once the witnessed blocks are taken away.
fn volume(disk: &dyn Disk, base: u64, len: u64, witness: Option<&Witness>) -> Option<u64> {
    let mut primary = [0u8; 512];
    if !disk.read(base, &mut primary) {
        return None;
    }
    let bytes = neofs_volume_bytes(&primary).filter(|&b| b <= len)?;
    let mut rest = [0u8; (BLOCK - 512) as usize];
    if !disk.read(base + 512, &mut rest) || rest.iter().any(|&b| b != 0) {
        return None;
    }
    let mut copies = vec![primary];
    let mut present = 1;
    for offset in &NEOFS_SUPERBLOCK_OFFSETS[1..] {
        if offset + 512 > len {
            continue;
        }
        present += 1;
        let mut sb = [0u8; 512];
        if !disk.read(base + offset, &mut sb) {
            return None;
        }
        if sealed(&sb) {
            // A sealed copy that names another volume, or versions this
            // kernel does not know, is a conflict, not a copy to skip.
            if neofs_volume_bytes(&sb) != Some(bytes) {
                return None;
            }
            copies.push(sb);
        }
    }
    if copies.len() < present.min(2) {
        return None;
    }
    let witness = witness?;
    if !copies.contains(&witness.superblock) || witness.blocks.iter().any(|b| b * BLOCK >= bytes) {
        return None;
    }
    let left = Blanked {
        inner: disk,
        base,
        len,
        blocks: &witness.blocks,
    };
    (read_table(&left) == Table::None && !md_at_end(&left)).then_some(bytes)
}

/// What an MBR at LBA 0 allocates, other than a protective entry.
fn mbr_entries(disk: &dyn Disk) -> Vec<Extent> {
    let ss = disk.sector_size();
    let mut lba0 = [0u8; 512];
    if !disk.read(0, &mut lba0) || lba0[510..] != [0x55, 0xaa] {
        return Vec::new();
    }
    lba0[446..510]
        .chunks_exact(16)
        .filter(|e| e[4] != 0 && e[4] != 0xee)
        .map(|e| {
            let start = u32::from_le_bytes(e[8..12].try_into().unwrap()) as u64;
            let count = u32::from_le_bytes(e[12..16].try_into().unwrap()) as u64;
            Extent {
                start: start * ss,
                end: (start + count) * ss,
            }
        })
        .collect()
}

/// The model's judgement: `main`'s, with claims removed. `whole` is the
/// witness for a whole-disk volume; `parts` maps a partition's start to its
/// own.
pub fn model(disk: &dyn Disk, whole: Option<&Witness>, parts: &BTreeMap<u64, Witness>) -> Arming {
    let old = judge_with_partitions(disk);
    let in_partition: Vec<Extent> = partition_claims(disk).iter().map(|c| c.extent).collect();
    let cap = disk.capacity();
    let mut slot0 = [0u8; 512];
    let primary_sealed = disk.read(0, &mut slot0) && sealed(&slot0);
    let our_magic_anywhere = NEOFS_SUPERBLOCK_OFFSETS.iter().any(|offset| {
        let mut magic = [0u8; 8];
        offset + 8 <= cap && disk.read(*offset, &mut magic) && &magic == NEOFS_MAGIC
    });
    let tableless = old.table.starts_with("none");
    let md = tableless && md_at_end(disk);
    let hybrid = mbr_entries(disk);
    let claims: Vec<Claim> = old
        .claims
        .iter()
        .filter(|claim| match claim.marker {
            WriteMarker::NeoFs if in_partition.contains(&claim.extent) => {
                let e = claim.extent;
                !hybrid.iter().any(|m| m.overlaps(&e))
                    && volume(disk, e.start, e.end - e.start, parts.get(&e.start)).is_some()
            }
            WriteMarker::NeoFs => volume(disk, 0, cap, whole) == Some(claim.extent.end),
            // A sink stands on its own: never beside a superblock at byte 0.
            WriteMarker::LogSink => !primary_sealed && !md,
            // Scratch says "the whole device is scratch": never beside any
            // trace of a volume.
            WriteMarker::Scratch => !our_magic_anywhere && !md,
        })
        .copied()
        .collect();
    Arming {
        blocked_by_table: old.blocked_by_table + (old.claims.len() - claims.len()),
        claims,
        table: old.table,
    }
}

// ------------------------------------------------------------ test disks

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mkfs(args: &[&str]) -> bool {
    Command::new(env!("CARGO"))
        .current_dir(workspace())
        .args(["run", "-q", "-p", "neofs-mkfs", "--"])
        .args(args)
        .output()
        .expect("run neofs-mkfs")
        .status
        .success()
}

fn scratch_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("guard-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

const VOLUME: u64 = 128 * MIB;
const COPY_1: u64 = MIB / BLOCK;
const COPY_2: u64 = 64 * MIB / BLOCK;

/// A fresh 128 MiB volume from the real mkfs: its non-zero blocks.
fn fresh_volume() -> &'static Vec<(u64, Vec<u8>)> {
    static VOLUME_BLOCKS: OnceLock<Vec<(u64, Vec<u8>)>> = OnceLock::new();
    VOLUME_BLOCKS.get_or_init(|| {
        let path = scratch_file("fresh.raw");
        assert!(mkfs(&["create", "--output", path.to_str().unwrap()]));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bytes.len() as u64, VOLUME);
        bytes
            .chunks(BLOCK as usize)
            .enumerate()
            .filter(|(_, b)| b.iter().any(|&x| x != 0))
            .map(|(i, b)| (i as u64, b.to_vec()))
            .collect()
    })
}

fn lay(img: &mut Sparse, base: u64) {
    for (block, bytes) in fresh_volume() {
        img.put(base + block * BLOCK, bytes);
    }
}

/// A `size`-byte disk holding the fresh volume at byte 0.
fn volume_disk(size: u64) -> Sparse {
    let mut img = Sparse::new(size, 512);
    lay(&mut img, 0);
    img
}

/// The volume's primary superblock, as mkfs wrote it.
fn primary() -> [u8; 512] {
    fresh_volume()[0].1[..512].try_into().unwrap()
}

fn get(img: &Sparse, at: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    img.get(at, &mut bytes);
    bytes
}

/// Re-seal a superblock after editing it.
fn reseal_superblock(sb: &mut [u8]) {
    let h = seal(&sb[..480]);
    sb[480..512].copy_from_slice(&h);
}

/// Apply an edit to every sealed copy on the disk and re-seal each.
fn edit_copies(img: &mut Sparse, base: u64, edit: impl Fn(&mut [u8])) {
    for offset in NEOFS_SUPERBLOCK_OFFSETS {
        let mut sb = get(img, base + offset, 512);
        edit(&mut sb);
        reseal_superblock(&mut sb);
        img.put(base + offset, &sb);
    }
}

/// Break a secondary copy's seal without touching its magic.
fn unseal(img: &mut Sparse, at: u64) {
    let mut sb = get(img, at, 512);
    sb[200] ^= 1;
    img.put(at, &sb);
}

fn root_block() -> u64 {
    u64_at(&primary(), 40)
}

/// The inode block of a root entry, by name.
fn child(img: &Sparse, base: u64, name: &str) -> u64 {
    let root = get(img, base + root_block() * BLOCK, 256);
    let directory = get(img, base + u64_at(&root, 32) * BLOCK, BLOCK as usize);
    directory
        .chunks_exact(64)
        .find(|entry| entry[..48].starts_with(name.as_bytes()) && entry[name.len()] == 0)
        .map(|entry| u64_at(entry, 48))
        .expect("the entry")
}

/// Make `hello.txt` a file of `size` bytes whose one data block is the
/// physical block `at`, with `block` as that block's whole contents. The
/// inode is re-sealed with the hash of the first `size` bytes, as the
/// format says. Nothing else in the tree refers to the inode's bytes, so
/// the volume stays valid if `block[size..]` is zero.
fn store_hello(img: &mut Sparse, base: u64, at: u64, size: u64, block: &[u8]) {
    assert!(size <= BLOCK && block.len() <= BLOCK as usize);
    let inode_block = child(img, base, "hello.txt");
    let mut inode = get(img, base + inode_block * BLOCK, 256);
    inode[16..24].copy_from_slice(&size.to_le_bytes());
    inode[24..32].copy_from_slice(&1u64.to_le_bytes());
    inode[32..96].fill(0);
    inode[32..40].copy_from_slice(&at.to_le_bytes());
    inode[96..104].fill(0);
    inode[104..136].copy_from_slice(&seal(&block[..size as usize]));
    let h = seal(&inode[..224]);
    inode[224..].copy_from_slice(&h);
    img.put(base + inode_block * BLOCK, &inode);
    let mut whole = vec![0u8; BLOCK as usize];
    whole[..block.len()].copy_from_slice(block);
    img.put(base + at * BLOCK, &whole);
}

fn none() -> BTreeMap<u64, Witness> {
    BTreeMap::new()
}

/// Judge a whole-disk layout under both guards with the walk's witness, and
/// check the model only removes: every claim it keeps is one of `main`'s.
fn both(img: &Sparse) -> (Arming, Arming) {
    both_with(img, walk(img, 0, img.capacity).as_ref())
}

fn both_with(img: &Sparse, witness: Option<&Witness>) -> (Arming, Arming) {
    let old = judge_with_partitions(img);
    let new = model(img, witness, &none());
    for claim in &new.claims {
        assert!(old.claims.contains(claim), "the model added {claim:?}");
    }
    (old, new)
}

/// Replace every block of the old volume except the given ones with
/// someone else's bytes.
fn overwrite_except(img: &mut Sparse, base: u64, keep: &[u64]) {
    for (block, _) in fresh_volume() {
        if !keep.contains(block) {
            let foreign: Vec<u8> = (0..BLOCK).map(|i| 0x40 | (i as u8 & 0x1f)).collect();
            img.put(base + block * BLOCK, &foreign);
        }
    }
}

/// All three sealed copies and the root inode: what the stale cases keep.
fn stale_keep() -> [u64; 4] {
    [0, COPY_1, COPY_2, root_block()]
}

// ------------------------------------------------- the walk, on its own

/// The walk and the host verifier agree on the fresh volume, and the walk
/// accounts for exactly the blocks mkfs wrote.
#[test]
fn model_the_walk_reads_a_real_mkfs_volume() {
    let img = volume_disk(VOLUME);
    let witness = walk(&img, 0, VOLUME).expect("the fresh volume verifies");
    assert_eq!(witness.superblock, primary());
    // Every block mkfs wrote a non-zero byte to, and the free map, which
    // on a fresh volume is all zero bits.
    let mut written: BTreeSet<u64> = fresh_volume().iter().map(|(b, _)| *b).collect();
    written.insert(u64_at(&primary(), 88));
    assert_eq!(witness.blocks, written);
    // The host verifier on the same bytes.
    let path = scratch_file("walk.raw");
    let mut bytes = vec![0u8; VOLUME as usize];
    for (block, data) in fresh_volume() {
        let at = (*block * BLOCK) as usize;
        bytes[at..at + data.len()].copy_from_slice(data);
    }
    std::fs::write(&path, &bytes).unwrap();
    assert!(mkfs(&["verify", path.to_str().unwrap()]));
    std::fs::remove_file(&path).unwrap();
}

/// A volume laid out by hand from `docs/specs/neofs-format.md`, byte by
/// byte, by neither the walk nor mkfs: 64 blocks, one copy slot, a free
/// map, a root directory with one entry, one five-byte file.
///
/// | Block | Holds |
/// |---|---|
/// | 0 | the superblock (512 bytes) |
/// | 1 | the free map, all zero |
/// | 2 | the root inode: a directory of one 64-byte entry, data in block 3 |
/// | 3 | the entry: name `a.txt`, child block 4, kind 0 |
/// | 4 | the file's inode: 5 bytes, data in block 5 |
/// | 5 | `hello` |
/// `total` is the volume's block count (the first six blocks are returned;
/// the rest are zero); `map` false lays the legacy format with no free map.
fn hand_laid_blocks(total: u64, map: bool) -> Vec<u8> {
    let block = BLOCK as usize;
    let mut v = vec![0u8; 6 * block];
    let inode = |kind: u8, size: u64, data: u64, entries: u32, hash: [u8; 32]| {
        let mut i = [0u8; 256];
        i[0..8].copy_from_slice(b"NEOFSINO");
        i[8] = kind;
        i[9] = 1; // type_version
        i[12..16].copy_from_slice(&1u32.to_le_bytes()); // generation
        i[16..24].copy_from_slice(&size.to_le_bytes());
        i[24..32].copy_from_slice(&1u64.to_le_bytes()); // block_count
        i[32..40].copy_from_slice(&data.to_le_bytes()); // direct_blocks[0]
        i[104..136].copy_from_slice(&hash);
        i[156..160].copy_from_slice(&entries.to_le_bytes());
        let checksum = seal(&i[..224]);
        i[224..256].copy_from_slice(&checksum);
        i
    };
    // Block 5: the file's bytes. Block 4: its inode.
    v[5 * block..5 * block + 5].copy_from_slice(b"hello");
    let file = inode(0, 5, 5, 0, seal(b"hello"));
    v[4 * block..4 * block + 256].copy_from_slice(&file);
    // Block 3: the directory's one entry. Block 2: the root inode.
    let mut entry = [0u8; 64];
    entry[..5].copy_from_slice(b"a.txt");
    entry[48..56].copy_from_slice(&4u64.to_le_bytes());
    entry[56] = 0;
    v[3 * block..3 * block + 64].copy_from_slice(&entry);
    let root = inode(1, 64, 3, 1, seal(&entry));
    v[2 * block..2 * block + 256].copy_from_slice(&root);
    // Block 0: the superblock.
    let mut sb = [0u8; 512];
    sb[0..8].copy_from_slice(b"NEOFSv1\0");
    sb[8..10].copy_from_slice(&1u16.to_le_bytes()); // format_version
    sb[10..12].copy_from_slice(&12u16.to_le_bytes()); // block_size_log2
    sb[12] = 1; // type_version
    sb[16..24].copy_from_slice(&total.to_le_bytes()); // total_blocks
    sb[24..32].copy_from_slice(&6u64.to_le_bytes()); // next_free_block
    sb[32..40].copy_from_slice(&1u64.to_le_bytes()); // generation
    sb[40..48].copy_from_slice(&2u64.to_le_bytes()); // root_inode_block
    sb[48..80].copy_from_slice(&seal(&root));
    sb[80..84].copy_from_slice(&256u32.to_le_bytes()); // inode_size_bytes
    sb[84..88].copy_from_slice(&2u32.to_le_bytes()); // next_generation
    if map {
        sb[88..96].copy_from_slice(&1u64.to_le_bytes()); // free_map_start_block
        sb[96..104].copy_from_slice(&1u64.to_le_bytes()); // free_map_block_count
        sb[104..136].copy_from_slice(&seal(&vec![0u8; block]));
    }
    let checksum = seal(&sb[..480]);
    sb[480..512].copy_from_slice(&checksum);
    v[..512].copy_from_slice(&sb);
    v
}

/// The 64-block hand-laid volume, whole.
fn hand_laid_volume() -> Vec<u8> {
    let mut v = hand_laid_blocks(64, true);
    v.resize(64 * BLOCK as usize, 0);
    v
}

/// A hand-laid volume of `total` blocks on a disk of exactly that size,
/// with the primary repeated at each secondary slot the volume has.
fn compact_disk(total: u64) -> Sparse {
    let first = hand_laid_blocks(total, true);
    let mut img = Sparse::new(total * BLOCK, 512);
    img.put(0, &first);
    for offset in &NEOFS_SUPERBLOCK_OFFSETS[1..] {
        if offset / BLOCK < total {
            img.put(*offset, &first[..512]);
        }
    }
    img
}

/// `tools/neofs-inspect.py --verify` on a volume image: what it printed.
/// `python3 -S` keeps site packages out, so the reader hashes with its own
/// pure-Python BLAKE3 and not a native library (the report says which, and
/// `python_reader_verified` requires it).
fn python_reader(image: &[u8]) -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = scratch_file(&format!("reader-{n}.raw"));
    std::fs::write(&path, image).unwrap();
    let output = Command::new("python3")
        .arg("-S")
        .arg(workspace().join("tools/neofs-inspect.py"))
        .arg(&path)
        .arg("--verify")
        .output()
        .expect("run neofs-inspect.py");
    std::fs::remove_file(&path).unwrap();
    assert!(
        output.status.success(),
        "the inspector: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Did the Python reader verify the hand-laid volume, by its own report?
/// Every line it must print is required, and nothing that reports a
/// failure, a skip or an unchecked item may appear.
fn python_reader_verified(report: &str) -> Result<(), String> {
    let line = |starts: &str| {
        report
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with(starts))
            .ok_or_else(|| format!("the reader printed no `{starts}` line"))
    };
    let require = |starts: &str, ends: &str| {
        let l = line(starts)?;
        if l.ends_with(ends) {
            Ok(())
        } else {
            Err(format!(
                "the reader's `{starts}` line is `{l}`, not `... {ends}`"
            ))
        }
    };
    if !line("blake3:")?.contains("PURE-PYTHON") {
        return Err("the reader did not use its own BLAKE3".into());
    }
    // The one copy slot a 64-block volume has, sealed; the other two lie
    // past the image's end, and the reader says exactly that.
    require("@         0", "ok")?;
    require("@   1048576", "unreadable (device/image too small)")?;
    require("@  67108864", "unreadable (device/image too small)")?;
    require("free_map", "= MATCHES (1 blocks @ 1)")?;
    require("root_inode_hash", "= MATCHES")?;
    require("/a.txt", "inode ok; CONTENT OK")?;
    for bad in [
        "MISMATCH",
        "ERROR",
        "content unreadable",
        "SKIPPED",
        "not checked",
        "BAD",
    ] {
        if report.contains(bad) {
            return Err(format!("the reader reported `{bad}`"));
        }
    }
    Ok(())
}

/// The walk's own byte fixture (the PM's caution, relay 945's dispatch):
/// the walk reads a volume that neither it nor mkfs produced, and accounts
/// for exactly its six blocks. A third reader, `tools/neofs-inspect.py`
/// with its own pure-Python BLAKE3, verifies the same bytes. Then one byte
/// at a time is moved off the layout, and the walk refuses each.
#[test]
fn model_the_walk_reads_a_hand_laid_volume() {
    let bytes = hand_laid_volume();
    let len = bytes.len() as u64;
    let mut img = Sparse::new(len, 512);
    img.put(0, &bytes);
    let witness = walk(&img, 0, len).expect("the hand-laid volume verifies");
    assert_eq!(witness.blocks, (0..6).collect::<BTreeSet<u64>>());
    assert_eq!(&witness.superblock[..], &bytes[..512]);

    // The third reader's own results, not merely that it ran (relay 966):
    // its report is read line by line.
    let report = python_reader(&bytes);
    python_reader_verified(&report).unwrap_or_else(|why| panic!("{why}\n{report}"));
    // The reader exits 0 and still lists `a.txt` when a hash does not
    // match, so each of these must be caught by what its report says: a
    // file byte, a free-map byte and a root-inode byte changed, with every
    // recorded hash left as it was.
    for (what, at) in [
        ("file content", 5 * BLOCK as usize),
        ("the free map", BLOCK as usize + 9),
        ("the root inode", 2 * BLOCK as usize + 20),
    ] {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        let report = python_reader(&changed);
        assert!(
            python_reader_verified(&report).is_err(),
            "{what}: the reader's report passed\n{report}"
        );
    }

    // Each field the walk depends on, displaced: a value the layout does
    // not allow, with no re-sealing, so the hash over it is what refuses.
    let block = BLOCK as usize;
    for at in [
        40,              // superblock: root_inode_block
        48,              // superblock: root_inode_hash
        104,             // superblock: free_map_hash
        2 * block + 16,  // root inode: file_size
        2 * block + 32,  // root inode: direct_blocks[0]
        2 * block + 104, // root inode: content_hash
        3 * block + 48,  // directory entry: child_block
        4 * block + 8,   // file inode: kind
        4 * block + 224, // file inode: checksum
        5 * block,       // file content
        5 * block + 5,   // one byte past the file's end
    ] {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        let mut img = Sparse::new(len, 512);
        img.put(0, &changed);
        // A superblock edit breaks its seal, so there is no copy at all;
        // every other edit leaves a sealed copy whose tree fails.
        assert!(walk(&img, 0, len).is_none(), "byte {at}");
    }
}

/// A named edit to a superblock, an inode or a directory entry.
type Edit = (&'static str, fn(&mut [u8]));

/// The kernel parser's field rules, one at a time (relay 947, item 8).
/// Each edit is re-sealed along the chain it sits under, so the field's own
/// rule is what refuses and not a checksum. `main`'s guard reads none of
/// these fields, so it arms every one of these disks.
#[test]
fn model_the_walk_keeps_the_kernel_parsers_field_rules() {
    // Superblock fields, set in all three copies and re-sealed.
    let superblock_edits: [Edit; 6] = [
        ("generation zero", |sb| sb[32..40].fill(0)),
        ("a reserved flag byte", |sb| sb[13] = 1),
        ("inode size not 256", |sb| {
            sb[80..84].copy_from_slice(&512u32.to_le_bytes())
        }),
        ("root block zero", |sb| sb[40..48].fill(0)),
        ("root block past the end", |sb| {
            sb[40..48].copy_from_slice(&(VOLUME / BLOCK).to_le_bytes())
        }),
        ("high-water mark past the end", |sb| {
            sb[24..32].copy_from_slice(&(VOLUME / BLOCK + 1).to_le_bytes())
        }),
    ];
    for (what, edit) in superblock_edits {
        let mut img = volume_disk(VOLUME);
        edit_copies(&mut img, 0, edit);
        assert!(walk(&img, 0, VOLUME).is_none(), "{what}");
        let (old, new) = both(&img);
        assert!(old.allows(0, VOLUME), "{what}: main");
        assert!(new.claims.is_empty(), "{what}");
    }

    // Inode fields, on `hello.txt`'s inode, re-sealed. (The directory does
    // not hash its children's inodes, so nothing above needs updating.)
    let inode_edits: [Edit; 4] = [
        ("type version", |i| i[9] = 2),
        ("flags", |i| i[10] = 1),
        ("the reserved field", |i| i[200] = 1),
        ("generation zero", |i| i[12..16].fill(0)),
    ];
    for (what, edit) in inode_edits {
        let mut img = volume_disk(VOLUME);
        let at = child(&img, 0, "hello.txt") * BLOCK;
        let mut inode = get(&img, at, 256);
        edit(&mut inode);
        let h = seal(&inode[..224]);
        inode[224..].copy_from_slice(&h);
        img.put(at, &inode);
        assert!(walk(&img, 0, VOLUME).is_none(), "{what}");
    }

    // Directory entry fields, on the hand-laid volume: the entry is
    // changed, then the root's content hash, the root's checksum and the
    // superblock's root hash are redone, so every hash above it holds.
    let entry_edits: [Edit; 3] = [
        ("a reserved entry byte", |e| e[60] = 1),
        ("bytes after the name's end", |e| e[20] = b'x'),
        ("a name with no end", |e| e[..48].fill(b'a')),
    ];
    let block = BLOCK as usize;
    for (what, edit) in entry_edits {
        let mut v = hand_laid_volume();
        edit(&mut v[3 * block..3 * block + 64]);
        let content = seal(&v[3 * block..3 * block + 64]);
        v[2 * block + 104..2 * block + 136].copy_from_slice(&content);
        let checksum = seal(&v[2 * block..2 * block + 224]);
        v[2 * block + 224..2 * block + 256].copy_from_slice(&checksum);
        let root = seal(&v[2 * block..2 * block + 256]);
        v[48..80].copy_from_slice(&root);
        let sb = seal(&v[..480]);
        v[480..512].copy_from_slice(&sb);
        let mut img = Sparse::new(v.len() as u64, 512);
        img.put(0, &v);
        assert!(walk(&img, 0, v.len() as u64).is_none(), "{what}");
    }
    // The control for that chain: the same re-sealing with no edit.
    let v = hand_laid_volume();
    let mut img = Sparse::new(v.len() as u64, 512);
    img.put(0, &v);
    assert!(walk(&img, 0, v.len() as u64).is_some());

    // The legacy format with no free map still mounts (format spec 3.3);
    // the witnessed set is the tree without a map block.
    let mut v = hand_laid_blocks(64, false);
    v.resize(64 * block, 0);
    let mut img = Sparse::new(v.len() as u64, 512);
    img.put(0, &v);
    let witness = walk(&img, 0, v.len() as u64).expect("the legacy volume verifies");
    assert_eq!(witness.blocks, BTreeSet::from([0, 2, 3, 4, 5]));

    // The zero-root forgery, isolated: the whole volume is intact, bitmap
    // included; only the root block is zeroed, and every copy names it
    // with the hash of 256 zero bytes. The hash holds; it is not an inode.
    let mut img = volume_disk(VOLUME);
    img.put(root_block() * BLOCK, &vec![0u8; block]);
    let zeros = seal(&[0u8; 256]);
    edit_copies(&mut img, 0, |sb| sb[48..80].copy_from_slice(&zeros));
    assert!(walk(&img, 0, VOLUME).is_none());
}

/// Relay 947's hole: a secondary copy slot is in the witnessed set only
/// when every byte of its block is accounted for. A slot that holds
/// anything else is ours by position and nothing more: the probes see it.
#[test]
fn model_an_unverified_copy_slot_is_not_witnessed() {
    // On the fresh volume: sealed with zeros after it, witnessed.
    let img = volume_disk(VOLUME);
    assert!(walk(&img, 0, VOLUME).unwrap().blocks.contains(&COPY_2));
    // Zero throughout: witnessed.
    let mut img = volume_disk(VOLUME);
    img.put(COPY_2 * BLOCK, &vec![0u8; BLOCK as usize]);
    assert!(walk(&img, 0, VOLUME).unwrap().blocks.contains(&COPY_2));
    // Unsealed (a damaged copy); a sealed copy with a byte after it: the
    // volume still verifies, and the slot is not witnessed.
    let mut damaged = volume_disk(VOLUME);
    unseal(&mut damaged, COPY_2 * BLOCK);
    let mut tail = volume_disk(VOLUME);
    tail.put(COPY_2 * BLOCK + 600, &[7]);
    for img in [&damaged, &tail] {
        let witness = walk(img, 0, VOLUME).expect("the tree verifies");
        assert!(!witness.blocks.contains(&COPY_2));
        assert!(witness.blocks.contains(&COPY_1));
        // Two counted copies, nothing recognised in the slot: it arms.
        assert!(both_with(img, Some(&witness)).1.allows(0, VOLUME));
    }

    // The reviewer's layout. A volume of 64 MiB + 8,192 bytes (16,386
    // blocks), so that md 1.0's place at the end of the disk is exactly the
    // 64 MiB copy slot. Valid copies at 0 and 1 MiB, a valid tree and map.
    let total = 16_386u64;
    let cap = total * BLOCK;
    assert_eq!((cap & !0xfff) - 0x2000, 64 * MIB);
    // The control: the third copy in place. Armed.
    let clean = compact_disk(total);
    let (old, new) = both(&clean);
    assert!(old.allows(0, cap));
    assert_eq!(new.claims, old.claims);
    // The slot holds an md 1.0 superblock's magic instead: refused.
    let mut md = compact_disk(total);
    let mut sector = [0u8; 512];
    sector[..4].copy_from_slice(&[0xfc, 0x4e, 0x2b, 0xa9]);
    md.put(64 * MIB, &sector);
    let witness = walk(&md, 0, cap).expect("two copies and a tree");
    assert!(!witness.blocks.contains(&COPY_2));
    let (old, new) = both_with(&md, Some(&witness));
    assert!(old.allows(0, cap), "main");
    assert!(new.claims.is_empty(), "{new:?}");
    // The slot holds other bytes that are no signature: armed. So it is
    // the signature that refuses, and a damaged copy is still tolerated.
    let mut junk = compact_disk(total);
    sector[..4].copy_from_slice(b"junk");
    junk.put(64 * MIB, &sector);
    assert!(both(&junk).1.allows(0, cap));
}

/// What the walk refuses that a looser reader accepts. Each case changes
/// one thing on a volume that otherwise verifies.
#[test]
fn model_the_walk_refuses_what_a_mount_must() {
    // Relay 923, item 8: the reachable root inode marked free in the
    // bitmap, the bitmap's hash updated in all three copies. (The host
    // verifier accepts this; the kernel's mount does not.)
    let mut img = volume_disk(VOLUME);
    let map_block = u64_at(&primary(), 88);
    let mut map = get(&img, map_block * BLOCK, BLOCK as usize);
    let root = root_block();
    map[(root / 8) as usize] |= 1 << (root % 8);
    img.put(map_block * BLOCK, &map);
    let hash = seal(&map);
    edit_copies(&mut img, 0, |sb| sb[104..136].copy_from_slice(&hash));
    assert!(walk(&img, 0, VOLUME).is_none());
    let (old, new) = both(&img);
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty());

    // A free bit past the high-water mark, hash updated likewise.
    let mut img = volume_disk(VOLUME);
    let mut map = get(&img, map_block * BLOCK, BLOCK as usize);
    let past = u64_at(&primary(), 24) + 5;
    map[(past / 8) as usize] |= 1 << (past % 8);
    img.put(map_block * BLOCK, &map);
    let hash = seal(&map);
    edit_copies(&mut img, 0, |sb| sb[104..136].copy_from_slice(&hash));
    assert!(walk(&img, 0, VOLUME).is_none());

    // One byte of a file's contents changed: its hash no longer holds.
    let mut img = volume_disk(VOLUME);
    let hello = child(&img, 0, "hello.txt");
    let data = u64_at(&get(&img, hello * BLOCK, 256), 32);
    let mut byte = get(&img, data * BLOCK, 1);
    byte[0] ^= 1;
    img.put(data * BLOCK, &byte);
    assert!(walk(&img, 0, VOLUME).is_none());

    // A non-zero byte in an inode block's padding.
    let mut img = volume_disk(VOLUME);
    img.put(hello * BLOCK + 300, &[7]);
    assert!(walk(&img, 0, VOLUME).is_none());

    // A data pointer that names a copy slot: the slots are never the
    // tree's, witnessed or not.
    let mut img = volume_disk(VOLUME);
    let mut inode = get(&img, hello * BLOCK, 256);
    inode[32..40].copy_from_slice(&COPY_1.to_le_bytes());
    let h = seal(&inode[..224]);
    inode[224..].copy_from_slice(&h);
    img.put(hello * BLOCK, &inode);
    assert!(walk(&img, 0, VOLUME).is_none(), "a file in a copy slot");

    // The same with the slot unwitnessed (its copy damaged) and the file
    // made to match the slot's bytes exactly, so that every hash holds and
    // only "a copy slot is never the tree's" refuses it.
    let mut img = volume_disk(VOLUME);
    unseal(&mut img, COPY_1 * BLOCK);
    let slot = get(&img, COPY_1 * BLOCK, BLOCK as usize);
    let mut inode = get(&img, hello * BLOCK, 256);
    inode[16..24].copy_from_slice(&BLOCK.to_le_bytes());
    inode[24..32].copy_from_slice(&1u64.to_le_bytes());
    inode[32..96].fill(0);
    inode[32..40].copy_from_slice(&COPY_1.to_le_bytes());
    inode[104..136].copy_from_slice(&seal(&slot));
    let h = seal(&inode[..224]);
    inode[224..].copy_from_slice(&h);
    img.put(hello * BLOCK, &inode);
    assert!(
        walk(&img, 0, VOLUME).is_none(),
        "a file made of a copy slot"
    );

    // An inode field changed without re-sealing the inode.
    let mut img = volume_disk(VOLUME);
    img.put(hello * BLOCK + 12, &[9]);
    assert!(walk(&img, 0, VOLUME).is_none(), "the inode's checksum");

    // The root inode changed and re-sealed, so it is a valid inode, but
    // not the one the superblock's hash names.
    let mut img = volume_disk(VOLUME);
    let mut inode = get(&img, root * BLOCK, 256);
    inode[12] = 5; // another generation: still a valid inode
    let h = seal(&inode[..224]);
    inode[224..].copy_from_slice(&h);
    img.put(root * BLOCK, &inode);
    assert!(walk(&img, 0, VOLUME).is_none(), "the root's hash");

    // A free bit set for a block nothing reaches, below the high-water
    // mark: allowed by the map's rules, so only the map's hash refuses it.
    // With the hash updated in the copies, the volume verifies again.
    let mut img = volume_disk(VOLUME);
    let mut map = get(&img, map_block * BLOCK, BLOCK as usize);
    map[1] |= 1; // block 8
    img.put(map_block * BLOCK, &map);
    assert!(walk(&img, 0, VOLUME).is_none(), "the free map's hash");
    let hash = seal(&map);
    edit_copies(&mut img, 0, |sb| sb[104..136].copy_from_slice(&hash));
    assert!(walk(&img, 0, VOLUME).is_some(), "the control");

    // The newest copy's tree is gone; an older sealed copy's tree is whole:
    // the walk takes the older one, as mount does.
    let mut img = volume_disk(VOLUME);
    let mut newer = get(&img, COPY_2 * BLOCK, 512);
    newer[32..40].copy_from_slice(&99u64.to_le_bytes());
    newer[40..48].copy_from_slice(&300u64.to_le_bytes());
    reseal_superblock(&mut newer);
    img.put(COPY_2 * BLOCK, &newer);
    assert_eq!(walk(&img, 0, VOLUME).map(|w| w.superblock), Some(primary()));
}

// ------------------------------------------------- positives and residue

#[test]
fn model_a_live_volume_arms_exactly_as_main_does() {
    let img = volume_disk(VOLUME);
    let (old, new) = both(&img);
    assert_eq!(new.claims, old.claims);
    assert!(new.allows(0, VOLUME));
    // Without a witness the same disk is only a candidate.
    assert!(both_with(&img, None).1.claims.is_empty());
}

/// The stated residue: an intact old volume, and foreign bytes of no format
/// we know, only in blocks the volume does not account for. No check on the
/// disk can tell this from our own free space.
#[test]
fn model_residue_unknown_foreign_bytes_in_unaccounted_blocks_still_arm() {
    let mut img = volume_disk(VOLUME);
    img.put(
        100 * BLOCK,
        b"someone else's data, in no format we recognise",
    );
    let (old, new) = both(&img);
    assert!(old.allows(100 * BLOCK, 101 * BLOCK));
    assert!(new.allows(100 * BLOCK, 101 * BLOCK));
}

/// The sector-0 mimic, positively: a live volume whose primary's checksum
/// ends `55 aa`. Read as a table, the raw disk is opaque; the model arms
/// it, because sector 0 is a verified superblock.
#[test]
fn model_a_live_volume_whose_primary_ends_55aa_arms() {
    let mut img = volume_disk(VOLUME);
    // `next_generation` (offset 84) is free to vary: search it.
    let found = (1u32..).find(|candidate| {
        let mut sb = primary();
        sb[84..88].copy_from_slice(&candidate.to_le_bytes());
        seal(&sb[..480])[30..] == [0x55, 0xaa]
    });
    let value = found.unwrap().to_le_bytes();
    edit_copies(&mut img, 0, |sb| sb[84..88].copy_from_slice(&value));
    assert_eq!(get(&img, 510, 2), [0x55, 0xaa]);
    assert!(format!("{:?}", read_table(&img)).starts_with("Opaque("));
    let (old, new) = both(&img);
    assert_eq!(new.claims, old.claims);
    assert!(new.allows(0, VOLUME));
}

// ------------------------------------ rule V, each part with its control

/// Block 0's remainder. The volume verifies either way (the walk leaves
/// block 0's remainder to this rule); only the stray bytes differ.
#[test]
fn model_block_zero_remainder_must_be_zero() {
    for (at, bytes) in [
        (1080u64, &[0x53, 0xef][..]),
        (512, &b"LABELONE"[..]),
        (4095, &[1][..]),
    ] {
        let mut img = volume_disk(VOLUME);
        img.put(at, bytes);
        assert!(
            walk(&img, 0, VOLUME).is_some(),
            "the walk does not look there"
        );
        let (old, new) = both(&img);
        assert!(old.allows(0, VOLUME));
        assert!(new.claims.is_empty(), "{at}");
    }
}

/// The copy count (relay 923, item 1). A complete, verified volume with
/// both secondaries unsealed has one counted copy: refused. With the 1 MiB
/// copy sealed again it has two: armed. The witness is the walk's in both,
/// and the tree is the same in both.
#[test]
fn model_one_counted_copy_is_refused_and_two_arm() {
    let mut img = volume_disk(VOLUME);
    unseal(&mut img, COPY_1 * BLOCK);
    unseal(&mut img, COPY_2 * BLOCK);
    let witness = walk(&img, 0, VOLUME).expect("the tree verifies from the primary");
    let (old, new) = both_with(&img, Some(&witness));
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty(), "one copy");

    let mut two = volume_disk(VOLUME);
    unseal(&mut two, COPY_2 * BLOCK);
    let witness = walk(&two, 0, VOLUME).expect("verifies");
    let (_, new) = both_with(&two, Some(&witness));
    assert!(new.allows(0, VOLUME), "a damaged third copy is tolerated");
}

/// A sealed copy that names another size beside a valid primary is a
/// conflict. The witness is the walk's own (it takes the primary's tree),
/// and the control is the same disk without the odd copy.
#[test]
fn model_copies_that_disagree_arm_nothing() {
    let mut img = volume_disk(256 * MIB);
    let mut bigger = primary();
    bigger[16..24].copy_from_slice(&49_152u64.to_le_bytes());
    reseal_superblock(&mut bigger);
    img.put(COPY_2 * BLOCK, &bigger);
    // The odd copy's own tree does not verify (its free map is the wrong
    // size), so the walk settles on the primary.
    let witness = walk(&img, 0, 256 * MIB).expect("the primary's tree");
    assert_eq!(witness.superblock, primary());
    let (old, new) = both_with(&img, Some(&witness));
    assert!(old.allows(0, VOLUME), "main takes the primary alone");
    assert!(new.claims.is_empty(), "{new:?}");
    let clean = volume_disk(256 * MIB);
    assert!(both(&clean).1.allows(0, VOLUME));
}

/// The witness must be for a copy that is on this disk. A witness whose
/// superblock is another volume's (here: the same volume one generation
/// on) is refused; the same blocks with this disk's superblock arm.
#[test]
fn model_a_witness_for_another_superblock_is_refused() {
    let img = volume_disk(VOLUME);
    let own = walk(&img, 0, VOLUME).expect("verifies");
    let mut other = primary();
    other[32..40].copy_from_slice(&7u64.to_le_bytes());
    reseal_superblock(&mut other);
    let foreign = Witness {
        superblock: other,
        blocks: own.blocks.clone(),
    };
    let (old, new) = both_with(&img, Some(&foreign));
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty());
    assert!(both_with(&img, Some(&own)).1.allows(0, VOLUME));

    // A witness that vouches for a block past the volume's end.
    let mut wide = own.clone();
    wide.blocks.insert(VOLUME / BLOCK);
    assert!(both_with(&img, Some(&wide)).1.claims.is_empty());
}

/// D-F and r1's repair case: a damaged primary never arms, whatever is
/// behind it.
#[test]
fn model_a_damaged_primary_never_arms() {
    let mut damaged = primary();
    damaged[100] ^= 1;
    // D-F: sealed secondaries naming 32,768 and 49,152 blocks.
    let mut img = volume_disk(256 * MIB);
    img.put(0, &damaged);
    let mut bigger = primary();
    bigger[16..24].copy_from_slice(&49_152u64.to_le_bytes());
    reseal_superblock(&mut bigger);
    img.put(COPY_2 * BLOCK, &bigger);
    let (old, new) = both(&img);
    assert!(old.claims.is_empty(), "main refuses unequal secondaries");
    assert!(new.claims.is_empty());

    // A fully live volume behind a damaged primary: the walk verifies it
    // from a secondary, `main` arms it, the model does not. The control is
    // the same disk with the primary intact.
    let mut img = volume_disk(VOLUME);
    img.put(0, &damaged);
    let witness = walk(&img, 0, VOLUME).expect("verifies from a secondary");
    let (old, new) = both_with(&img, Some(&witness));
    assert!(old.allows(0, VOLUME), "main arms from the secondaries");
    assert!(new.claims.is_empty(), "{new:?}");
    assert!(both(&volume_disk(VOLUME)).1.allows(0, VOLUME));
}

// --------------------------------- the witness: stale leftovers (relay 900)

/// N-F. All three sealed copies and the old root inode are kept; the
/// root's directory block, the children and the free map are replaced. The
/// copies rule is satisfied, so what refuses is the missing witness. The
/// control is the untouched volume.
#[test]
fn model_nf_stale_copies_and_root_without_a_tree() {
    let mut img = volume_disk(VOLUME);
    overwrite_except(&mut img, 0, &stale_keep());
    assert!(walk(&img, 0, VOLUME).is_none());
    let (old, new) = both(&img);
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty(), "{new:?}");

    // The forged form: three copies naming a zero block as the root, with
    // the hash of 256 zero bytes.
    let mut forged = primary();
    forged[40..48].copy_from_slice(&300u64.to_le_bytes());
    forged[48..80].copy_from_slice(&seal(&[0u8; 256]));
    reseal_superblock(&mut forged);
    let mut img = Sparse::new(VOLUME, 512);
    for offset in NEOFS_SUPERBLOCK_OFFSETS {
        img.put(offset, &forged);
    }
    let (old, new) = both(&img);
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty(), "{new:?}");
}

/// T-F and I-F: the same stale leftovers under an md 1.2 superblock, an
/// ISO descriptor, a btrfs superblock. Two layers refuse independently,
/// and each is shown alone: with the walk's (absent) witness; and, handing
/// the model the witness of the volume as it was, by the signature.
#[test]
fn model_tf_and_if_foreign_formats_over_old_witnesses() {
    let before = walk(&volume_disk(VOLUME), 0, VOLUME).expect("verifies");
    for (at, magic) in [
        (4096u64, &[0xfc, 0x4e, 0x2b, 0xa9][..]),
        (32_769, &b"CD001"[..]),
        (0x1_0040, &b"_BHRfS_M"[..]),
    ] {
        let mut img = volume_disk(256 * MIB);
        overwrite_except(&mut img, 0, &stale_keep());
        img.put(at, magic);
        let probed = at / BLOCK * BLOCK;
        let (old, new) = both(&img);
        assert!(old.allows(probed, probed + BLOCK), "{at}: main");
        assert!(new.claims.is_empty(), "{at}: no witness");
        // A stale witness would not help: the signature is in no block the
        // old volume accounted for.
        assert!(both_with(&img, Some(&before)).1.claims.is_empty(), "{at}");
    }
    // T-F with a retained scratch marker: `main` arms the whole disk.
    let mut img = volume_disk(256 * MIB);
    overwrite_except(&mut img, 0, &stale_keep());
    img.put(4096, &[0xfc, 0x4e, 0x2b, 0xa9]);
    img.put(256 * MIB - 512, &scratch_sector(256 * MIB));
    let (old, new) = both(&img);
    assert!(old.allows(200 * MIB, 200 * MIB + 512));
    assert!(new.claims.is_empty(), "{new:?}");
}

// ------------------------------------------------ rule X and its exemption

/// A recognised signature in a block the volume does not account for
/// removes the claim, though the volume itself verifies. The control is the
/// same bytes one block away from any probe.
#[test]
fn model_a_signature_in_an_unaccounted_block_is_refused() {
    for (at, magic) in [
        (4096u64, &[0xfc, 0x4e, 0x2b, 0xa9][..]),
        (32_769, &b"CD001"[..]),
        (0x1_0040, &b"_BHRfS_M"[..]),
        (0x2_0000, &[0x0c, 0xb1, 0xba, 0x00][..]),
    ] {
        let mut img = volume_disk(VOLUME);
        img.put(at, magic);
        assert!(walk(&img, 0, VOLUME).is_some());
        let (old, new) = both(&img);
        assert!(old.allows(0, VOLUME), "{at}: main");
        assert!(new.claims.is_empty(), "{at}");
        let mut elsewhere = volume_disk(VOLUME);
        elsewhere.put(at + 40 * BLOCK, magic);
        assert!(both(&elsewhere).1.allows(0, VOLUME), "{at}: control");
    }
}

/// The exemption, with real files. A signature that is inside a stored
/// file's hashed bytes is that file's content: the volume arms. The same
/// signature just past the file's end (relay 923, item 3) is not under any
/// hash: the walk refuses the volume, because what it does not hash must be
/// zero. `hello.txt` is moved onto the probed block for each format.
#[test]
fn model_a_signature_is_excused_only_inside_a_files_hashed_bytes() {
    for (block, within, magic) in [
        (1u64, 0usize, &[0xfc, 0x4e, 0x2b, 0xa9][..]),
        (8, 1, &b"CD001"[..]),
        (16, 0x40, &b"_BHRfS_M"[..]),
        (32, 0, &[0x0c, 0xb1, 0xba, 0x00][..]),
    ] {
        let mut content = vec![1u8; within];
        content.extend_from_slice(magic);

        // Stored: the file's length covers the signature.
        let mut stored = volume_disk(VOLUME);
        store_hello(&mut stored, 0, block, content.len() as u64, &content);
        let witness = walk(&stored, 0, VOLUME).expect("a file with those bytes");
        assert!(witness.blocks.contains(&block));
        let (old, new) = both_with(&stored, Some(&witness));
        assert_eq!(new.claims, old.claims, "block {block}");
        assert!(new.allows(0, VOLUME), "block {block}: stored content");

        // Slack: the file ends just before the signature. (For the two
        // formats whose magic starts the block the file is empty of it: one
        // byte long, with the magic moved one byte in is not the probe's
        // place, so those are covered by the ISO and btrfs rows.)
        if within > 0 {
            let mut slack = volume_disk(VOLUME);
            store_hello(&mut slack, 0, block, within as u64, &content);
            assert!(
                walk(&slack, 0, VOLUME).is_none(),
                "block {block}: bytes past the file's end are not zero"
            );
            let (old, new) = both(&slack);
            assert!(old.allows(block * BLOCK, (block + 1) * BLOCK), "main");
            assert!(new.claims.is_empty(), "block {block}: slack");
            // Even handed a witness that names the block, the model's view
            // is only as good as the witness: this is the case the walk's
            // zero rule exists for, shown by what a careless witness does.
            let careless = Witness {
                blocks: witness.blocks.clone(),
                superblock: primary(),
            };
            assert!(
                model(&slack, Some(&careless), &none()).allows(0, VOLUME),
                "a witness that vouched for unhashed bytes would hide it"
            );
        }
    }
}

// ------------------------------------------------------------ partitions

const GIB4: u64 = 4 * 1024 * MIB;

fn layout() -> Layout {
    gpt_layout(512, GIB4 / 512 - 1, DISK_GUID, ESP_GUID, NEOFS_GUID, false).unwrap()
}

fn partition_start(l: &Layout) -> u64 {
    l.neofs.0 * 512
}

fn judge_partition(img: &Sparse, l: &Layout) -> (Arming, Arming) {
    let start = partition_start(l);
    let mut parts = none();
    if let Some(w) = walk(img, start, (l.neofs.1 + 1) * 512 - start) {
        parts.insert(start, w);
    }
    let old = judge_with_partitions(img);
    let new = model(img, None, &parts);
    for claim in &new.claims {
        assert!(old.claims.contains(claim), "the model added {claim:?}");
    }
    (old, new)
}

/// P-F. The oracle GPT with a live volume in the typed partition, and a
/// second MBR entry, type 07, from LBA 1,050,624 for 8,192 sectors, over
/// the partition's first 4 MiB. The control is the same disk without the
/// entry: the whole span arms.
#[test]
fn model_pf_a_hybrid_mbr_entry_over_the_typed_partition() {
    let l = layout();
    let start = partition_start(&l);
    assert_eq!(start, 537_919_488);
    let mut img = Sparse::with_layout(GIB4, &l);
    lay(&mut img, start);
    let (old, new) = judge_partition(&img, &l);
    assert_eq!(new.claims, old.claims);
    assert!(new.allows(start, (l.neofs.1 + 1) * 512), "the whole span");

    let mut mbr = l.mbr.clone();
    let entry = &mut mbr[446 + 16..446 + 32];
    entry[4] = 0x07;
    entry[8..12].copy_from_slice(&1_050_624u32.to_le_bytes());
    entry[12..16].copy_from_slice(&8_192u32.to_le_bytes());
    img.put(0, &mbr);
    let (old, new) = judge_partition(&img, &l);
    assert!(
        old.allows(start, start + 512),
        "main writes under the entry"
    );
    assert!(new.claims.is_empty(), "{new:?}");
}

/// Inside a typed partition, each rule with its control (the live volume in
/// the partition, which arms, is the control for all of them).
#[test]
fn model_a_typed_partition_needs_a_live_volume() {
    let l = layout();
    let start = partition_start(&l);
    let live = || {
        let mut img = Sparse::with_layout(GIB4, &l);
        lay(&mut img, start);
        img
    };
    assert_eq!(judge_partition(&live(), &l).1.claims.len(), 1, "control");

    // D: one superblock, nothing else.
    let mut img = Sparse::with_layout(GIB4, &l);
    img.put(start, &primary());
    let (old, new) = judge_partition(&img, &l);
    assert_eq!(old.claims.len(), 1);
    assert!(new.claims.is_empty());

    // The copy count alone: a whole tree, both secondaries unsealed.
    let mut img = live();
    unseal(&mut img, start + COPY_1 * BLOCK);
    unseal(&mut img, start + COPY_2 * BLOCK);
    assert!(walk(&img, start, VOLUME).is_some(), "the tree verifies");
    let (old, new) = judge_partition(&img, &l);
    assert_eq!(old.claims.len(), 1);
    assert!(new.claims.is_empty(), "one copy");

    // The second additive layout: a damaged primary over two good copies.
    let mut img = live();
    let mut damaged = primary();
    damaged[100] ^= 1;
    img.put(start, &damaged);
    let (old, new) = judge_partition(&img, &l);
    assert!(old.claims.is_empty(), "main needs the partition's primary");
    assert!(new.claims.is_empty());

    // Stale: all copies and the root kept, the tree replaced.
    let mut img = live();
    overwrite_except(&mut img, start, &stale_keep());
    let (old, new) = judge_partition(&img, &l);
    assert_eq!(old.claims.len(), 1);
    assert!(new.claims.is_empty());

    // The partition's own block-0 remainder.
    let mut img = live();
    img.put(start + 1080, &[0x53, 0xef]);
    let (old, new) = judge_partition(&img, &l);
    assert_eq!(old.claims.len(), 1);
    assert!(new.claims.is_empty());
}

// ------------------------------------------- sink, scratch, md at the end

/// Rule M and rule S on the model.
#[test]
fn model_sink_scratch_and_md_at_the_end() {
    let cap = 288 * MIB;
    let sink_disk = || {
        let mut img = Sparse::new(cap, 512);
        img.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
        img
    };
    let (old, new) = both(&sink_disk());
    assert_eq!(new.claims, old.claims);
    assert!(new.allows(LOG_REGION_OFFSET, LOG_REGION_OFFSET + 512));
    for (at, magic) in [
        ((cap & !0xfff) - 0x2000, [0xfc, 0x4e, 0x2b, 0xa9]),
        ((cap & !0xffff) - 0x1_0000, [0xfc, 0x4e, 0x2b, 0xa9]),
        ((cap & !0xffff) - 0x1_0000, [0xa9, 0x2b, 0x4e, 0xfc]),
    ] {
        let mut md = sink_disk();
        md.put(at, &magic);
        let (old, new) = both(&md);
        assert_eq!(old.claims.len(), 1, "main arms the sink");
        assert!(new.claims.is_empty(), "{at}");
    }
    // The same four bytes 4,096 lower are no superblock's place.
    let mut near = sink_disk();
    near.put((cap & !0xfff) - 0x3000, &[0xfc, 0x4e, 0x2b, 0xa9]);
    assert_eq!(both(&near).1.claims.len(), 1);

    // A live volume and a sealed sink header on one disk: the volume, alone.
    let mut img = volume_disk(512 * MIB);
    img.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
    let (old, new) = both(&img);
    assert_eq!(old.claims.len(), 2);
    assert_eq!(new.claims.len(), 1);
    assert_eq!(new.claims[0].marker, WriteMarker::NeoFs);

    // An md superblock at the end of a live volume's disk, in a block the
    // volume does not account for; and the control without it.
    let mut img = volume_disk(VOLUME);
    img.put(VOLUME - 0x2000, &[0xfc, 0x4e, 0x2b, 0xa9]);
    let (old, new) = both(&img);
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty());

    // Scratch alone arms; scratch beside an unsealed remnant of our magic
    // at a copy slot does not.
    let scratch_disk = || {
        let mut img = Sparse::new(16 * MIB, 512);
        img.put(0, b"scratch seed");
        img.put(16 * MIB - 512, &scratch_sector(16 * MIB));
        img
    };
    let (old, new) = both(&scratch_disk());
    assert_eq!(old.claims.len(), 1);
    assert_eq!(new.claims, old.claims);
    let mut remnant = scratch_disk();
    remnant.put(MIB, NEOFS_MAGIC);
    let (old, new) = both(&remnant);
    assert_eq!(old.claims.len(), 1, "main: scratch");
    assert!(new.claims.is_empty());
}

/// Inputs A, B, C and C-prime on the model, each with a control.
#[test]
fn model_the_first_reviews_inputs() {
    // B: a live volume written over the start of a GPT disk. The control is
    // the same volume on a disk with no table.
    let l = layout();
    let mut img = Sparse::with_layout(GIB4, &l);
    lay(&mut img, 0);
    let witness = walk(&img, 0, GIB4).expect("the volume itself verifies");
    let (old, new) = both_with(&img, Some(&witness));
    assert!(old.allows(512, 1024), "main: the GPT header");
    assert!(new.claims.is_empty(), "{new:?}");
    assert!(both(&volume_disk(GIB4)).1.allows(0, VOLUME));

    // C: a live volume and a sink header: the sink goes, the volume stays.
    // (With one superblock and no tree, as relay 892 had it, nothing arms.)
    let mut img = Sparse::new(512 * MIB, 512);
    img.put(0, &primary());
    img.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
    let (old, new) = both(&img);
    assert_eq!(old.claims.len(), 2);
    assert!(new.claims.is_empty(), "{new:?}");

    // C-prime: the scratch marker beside a live volume. The volume arms;
    // the whole-device claim does not.
    let mut img = volume_disk(512 * MIB);
    img.put(512 * MIB - 512, &scratch_sector(512 * MIB));
    let (old, new) = both(&img);
    assert!(
        old.allows(300 * MIB, 300 * MIB + 512),
        "main: the whole disk"
    );
    assert!(!new.allows(300 * MIB, 300 * MIB + 512));
    assert!(new.allows(0, VOLUME));

    // A: a lone copy at 1 MiB under foreign text.
    let mut img = Sparse::new(VOLUME, 512);
    img.put(0, b"used data; no live NeoFS metadata");
    img.put(MIB, &primary());
    let (old, new) = both(&img);
    assert!(old.allows(0, 512));
    assert!(new.claims.is_empty());
}

// ------------------------------------------------- the pointer exception

const BIG_TOTAL: u64 = 64 * 1024 * MIB / BLOCK;
/// A valid block number on a 64 GiB volume whose little-endian bytes begin
/// `0c b1 ba 00`: the ZFS uberblock magic the guard probes for.
const ZFS_BLOCK: u64 = 12_235_020;
/// The pointer block: byte 0x20000 of the volume, where that probe looks.
const POINTER_BLOCK: u64 = 32;
const BIG_MAP_AT: u64 = 1024;
const BIG_DIRECT: u64 = 40;

/// A 64 GiB volume laid out by hand at `base` (relay 966's case): a root
/// directory with one file of nine blocks. Eight are direct (blocks 40 to
/// 47); the ninth is reached through the pointer block at block 32, whose
/// first slot holds `ninth` and whose second holds `unused` (zero on a
/// valid volume). The free map (512 blocks from block 1,024) is all zero:
/// nothing is free. Sealed copies sit at both secondary slots.
fn lay_large(img: &mut Sparse, base: u64, ninth: u64, unused: u64) {
    let block = BLOCK as usize;
    let at = |index: u64| base + index * BLOCK;
    let inode = |kind: u8, size: u64, count: u64, entries: u32, hash: [u8; 32]| {
        let mut i = [0u8; 256];
        i[0..8].copy_from_slice(b"NEOFSINO");
        i[8] = kind;
        i[9] = 1;
        i[12..16].copy_from_slice(&1u32.to_le_bytes());
        i[16..24].copy_from_slice(&size.to_le_bytes());
        i[24..32].copy_from_slice(&count.to_le_bytes());
        i[104..136].copy_from_slice(&hash);
        i[156..160].copy_from_slice(&entries.to_le_bytes());
        i
    };
    let checksum = |i: &mut [u8; 256]| {
        let h = seal(&i[..224]);
        i[224..256].copy_from_slice(&h);
    };
    // The file: eight whole blocks and five bytes of a ninth. When the
    // ninth pointer names the first direct block again, the file is nine
    // whole blocks whose last repeats its first, so that every hash is
    // right and only the one-owner rule can refuse it.
    let twice = ninth == BIG_DIRECT;
    let size = if twice { 9 * BLOCK } else { 8 * BLOCK + 5 };
    let mut content = Vec::new();
    for n in 0..8u8 {
        let data = vec![0x61 + n; block];
        img.put(at(BIG_DIRECT + u64::from(n)), &data);
        content.extend(data);
    }
    if twice {
        content.extend(vec![0x61u8; block]);
    } else {
        content.extend(b"tail!");
        if ninth < BIG_TOTAL {
            img.put(at(ninth), b"tail!");
        }
    }
    let mut pointers = vec![0u8; block];
    pointers[..8].copy_from_slice(&ninth.to_le_bytes());
    pointers[8..16].copy_from_slice(&unused.to_le_bytes());
    img.put(at(POINTER_BLOCK), &pointers);
    let mut file = inode(0, size, 9, 0, seal(&content));
    for n in 0..8u64 {
        let slot = 32 + n as usize * 8;
        file[slot..slot + 8].copy_from_slice(&(BIG_DIRECT + n).to_le_bytes());
    }
    file[96..104].copy_from_slice(&POINTER_BLOCK.to_le_bytes());
    checksum(&mut file);
    img.put(at(4), &file);
    // The root directory: one entry.
    let mut entry = [0u8; 64];
    entry[..7].copy_from_slice(b"big.bin");
    entry[48..56].copy_from_slice(&4u64.to_le_bytes());
    img.put(at(3), &entry);
    let mut root = inode(1, 64, 1, 1, seal(&entry));
    root[32..40].copy_from_slice(&3u64.to_le_bytes());
    checksum(&mut root);
    img.put(at(2), &root);
    // The superblock, at all three slots.
    let map_blocks = BIG_TOTAL.div_ceil(32_768);
    let mut sb = [0u8; 512];
    sb[0..8].copy_from_slice(b"NEOFSv1\0");
    sb[8..10].copy_from_slice(&1u16.to_le_bytes());
    sb[10..12].copy_from_slice(&12u16.to_le_bytes());
    sb[12] = 1;
    sb[16..24].copy_from_slice(&BIG_TOTAL.to_le_bytes());
    sb[24..32].copy_from_slice(&(ZFS_BLOCK + 1).to_le_bytes());
    sb[32..40].copy_from_slice(&1u64.to_le_bytes());
    sb[40..48].copy_from_slice(&2u64.to_le_bytes());
    sb[48..80].copy_from_slice(&seal(&root));
    sb[80..84].copy_from_slice(&256u32.to_le_bytes());
    sb[84..88].copy_from_slice(&2u32.to_le_bytes());
    sb[88..96].copy_from_slice(&BIG_MAP_AT.to_le_bytes());
    sb[96..104].copy_from_slice(&map_blocks.to_le_bytes());
    sb[104..136].copy_from_slice(&seal(&vec![0u8; (map_blocks * BLOCK) as usize]));
    reseal_superblock(&mut sb);
    for offset in NEOFS_SUPERBLOCK_OFFSETS {
        img.put(base + offset, &sb);
    }
}

/// Relay 966's large-volume case: the pointer exception at work, named.
///
/// A used slot of a pointer block is the one place the walk accepts bytes
/// that no hash covers and that are not zero: it checks what the number
/// names (in range, not a copy slot, owned once, and the content reached
/// has the file's hash), not what the eight bytes would mean to another
/// system. On a large volume a valid block number can spell another
/// system's signature. Here block 12,235,020 is `0c b1 ba 00 ..`, the ZFS
/// uberblock magic, in the pointer block at byte 0x20000 of the volume,
/// which is where the guard looks for it.
///
/// In a typed partition `main` does not look inside the partition, so it
/// arms. The model does look, and with the exception as proposed it arms
/// too: the pointer block is witnessed, so it is taken away before the
/// probes. That is the choice put to the project lead (decision 7); this
/// test records what the proposal does, not that it is right.
///
/// The controls: the same disk with the pointer block left out of the
/// witness is refused (the probe sees the magic), and a pointer block that
/// breaks any of the three structural rules gives no witness at all.
#[test]
fn model_pointer_exception_a_block_number_that_spells_a_signature() {
    assert_eq!(ZFS_BLOCK.to_le_bytes()[..4], [0x0c, 0xb1, 0xba, 0x00]);
    assert_eq!(POINTER_BLOCK * BLOCK, 0x2_0000);
    const { assert!(ZFS_BLOCK < BIG_TOTAL) };

    // A 66 GiB disk; the typed partition holds the 64 GiB volume.
    let disk = 66 * 1024 * MIB;
    let l = gpt_layout(512, disk / 512 - 1, DISK_GUID, ESP_GUID, NEOFS_GUID, false).unwrap();
    let start = partition_start(&l);
    let len = (l.neofs.1 + 1) * 512 - start;
    assert!(len >= BIG_TOTAL * BLOCK);
    let build = |ninth: u64, unused: u64| {
        let mut img = Sparse::with_layout(disk, &l);
        lay_large(&mut img, start, ninth, unused);
        img
    };

    // The positive: the walk accounts for the pointer block, and the model
    // arms the partition as `main` does.
    let img = build(ZFS_BLOCK, 0);
    let witness = walk(&img, start, len).expect("the large volume verifies");
    assert!(witness.blocks.contains(&POINTER_BLOCK));
    assert!(witness.blocks.contains(&ZFS_BLOCK));
    assert_eq!(get(&img, start + 0x2_0000, 4), [0x0c, 0xb1, 0xba, 0x00]);
    let old = judge_with_partitions(&img);
    assert_eq!(old.claims.len(), 1, "main arms: it does not look inside");
    let mut parts = none();
    parts.insert(start, witness.clone());
    let new = model(&img, None, &parts);
    assert_eq!(new.claims, old.claims, "the exception: the model arms too");

    // Without the exception: the same witness minus the pointer block. The
    // probe then reads the magic at 0x20000 of the partition and refuses.
    let mut without = witness.clone();
    without.blocks.remove(&POINTER_BLOCK);
    let mut parts = none();
    parts.insert(start, without);
    assert!(
        model(&img, None, &parts).claims.is_empty(),
        "pointer bytes left visible: an otherwise valid volume is refused"
    );

    // The structural rules the exception rests on, each broken in turn.
    // None gives a witness, so none arms.
    for (what, ninth, unused) in [
        // The same four low bytes, naming a block past the volume's end.
        ("a target outside the volume", ZFS_BLOCK + (1 << 32), 0),
        // A copy slot is never a data block. (Here the content hash would
        // refuse it as well; the rule's own test is the file made of a
        // slot's bytes in `model_the_walk_refuses_what_a_mount_must`.)
        ("a target that is a copy slot", COPY_2, 0),
        // The first direct block again: one block, two owners, and a file
        // whose content hash is right for exactly that.
        ("a target owned twice", BIG_DIRECT, 0),
        // A number in a slot the file does not use.
        ("bytes in an unused slot", ZFS_BLOCK, ZFS_BLOCK),
    ] {
        let img = build(ninth, unused);
        assert!(walk(&img, start, len).is_none(), "{what}");
        let (old, new) = judge_partition(&img, &l);
        assert_eq!(old.claims.len(), 1, "{what}: main");
        assert!(new.claims.is_empty(), "{what}");
    }

    // The same volume on a whole disk. `main` arms it too: a superblock at
    // byte 0 is judged before any foreign signature is looked for. The
    // model arms with the pointer block witnessed, and refuses without.
    let mut whole = Sparse::new(BIG_TOTAL * BLOCK, 512);
    lay_large(&mut whole, 0, ZFS_BLOCK, 0);
    let witness = walk(&whole, 0, whole.capacity).expect("the whole-disk volume verifies");
    let (old, new) = both_with(&whole, Some(&witness));
    assert_eq!(old.claims.len(), 1, "main, on a whole disk");
    assert_eq!(new.claims, old.claims, "the exception, on a whole disk");
    let mut without = witness.clone();
    without.blocks.remove(&POINTER_BLOCK);
    assert!(both_with(&whole, Some(&without)).1.claims.is_empty());
}
