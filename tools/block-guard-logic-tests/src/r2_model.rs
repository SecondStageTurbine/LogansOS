// SPDX-License-Identifier: MPL-2.0
//! An executable MODEL of the r2 rules of
//! `docs/THINK-2026-12-13-write-guard-table-wins.md`, and relay 900's
//! counterexamples run against it. **This is not guard code.** It lives in
//! the test crate only; the kernel's guard is unchanged. It exists so each
//! counterexample is a test with a result, not an argument.
//!
//! The model is written the way r2 says the guard must be built: as a
//! filter over what `main`'s guard allows (`judge_with_partitions`), so it
//! can only remove permissions. Every test checks that containment.
//!
//! The "live volume" evidence is a [`Witness`]: in the kernel it would come
//! from a read-only mount's full verification; here it comes from the host
//! verifier, `neofs-mkfs verify`, run on the volume's bytes.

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

// ------------------------------------------------------------- the model

/// What a read-only mount verified: the superblock copy it selected, and
/// the blocks its verified tree accounts for (volume-relative).
#[derive(Clone)]
pub struct Witness {
    pub superblock: [u8; 512],
    pub live: BTreeSet<u64>,
}

/// A region of a disk with its first sector and every live block reading
/// as zero: what is left once our verified volume is taken away.
struct Blanked<'a> {
    inner: &'a dyn Disk,
    base: u64,
    len: u64,
    live: &'a BTreeSet<u64>,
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
            if at < 512 || self.live.contains(&(at / BLOCK)) {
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

/// The r2 volume rule over `[base, base + len)`: a valid primary at the
/// start, block 0's remainder zero, every sealed copy naming the same
/// volume, at least two of them, a witness for one of them, and nothing
/// foreign left once the live blocks are taken away.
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
    if !copies.contains(&witness.superblock) || witness.live.iter().any(|b| b * BLOCK >= bytes) {
        return None;
    }
    let left = Blanked {
        inner: disk,
        base,
        len,
        live: &witness.live,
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

/// The r2 judgement: `main`'s, with claims removed. `whole` is the witness
/// for a whole-disk volume; `parts` maps a partition's start to its own.
pub fn r2(disk: &dyn Disk, whole: Option<&Witness>, parts: &BTreeMap<u64, Witness>) -> Arming {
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
    let dir = std::env::temp_dir().join(format!("r2-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

const VOLUME: u64 = 128 * MIB;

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

fn field(sb: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(sb[at..at + 8].try_into().unwrap())
}

/// The volume's primary superblock, as mkfs wrote it.
fn primary() -> [u8; 512] {
    fresh_volume()[0].1[..512].try_into().unwrap()
}

/// The blocks mkfs's tree uses: the three copies, then the free map, the
/// root inode and everything up to the high-water mark.
fn mkfs_live() -> BTreeSet<u64> {
    let sb = primary();
    let (next_free, free_map) = (field(&sb, 24), field(&sb, 88));
    [0, MIB / BLOCK, 64 * MIB / BLOCK]
        .into_iter()
        .chain(free_map..next_free)
        .collect()
}

/// Ask the host verifier whether `[base, base + 128 MiB)` is a volume. A
/// witness only if it verifies.
fn witness(img: &Sparse, base: u64, tag: &str) -> Option<Witness> {
    use std::io::{Seek, SeekFrom, Write};
    let path = scratch_file(&format!("{tag}.raw"));
    let mut file = std::fs::File::create(&path).unwrap();
    file.set_len(VOLUME).unwrap();
    let mut block = vec![0u8; BLOCK as usize];
    for index in 0..VOLUME / BLOCK {
        img.get(base + index * BLOCK, &mut block);
        if block.iter().any(|&b| b != 0) {
            file.seek(SeekFrom::Start(index * BLOCK)).unwrap();
            file.write_all(&block).unwrap();
        }
    }
    drop(file);
    let ok = mkfs(&["verify", path.to_str().unwrap()]);
    std::fs::remove_file(&path).unwrap();
    let mut superblock = [0u8; 512];
    img.get(base, &mut superblock);
    ok.then(|| Witness {
        superblock,
        live: mkfs_live(),
    })
}

fn none() -> BTreeMap<u64, Witness> {
    BTreeMap::new()
}

/// Judge a whole-disk layout under both guards, and check the model only
/// removes: every claim it keeps is one of `main`'s.
fn both(img: &Sparse, tag: &str) -> (Arming, Arming) {
    let old = judge_with_partitions(img);
    let new = r2(img, witness(img, 0, tag).as_ref(), &none());
    for claim in &new.claims {
        assert!(old.claims.contains(claim), "{tag}: r2 added {claim:?}");
    }
    (old, new)
}

/// Replace everything of the old volume except the given blocks with
/// someone else's bytes, block by block.
fn overwrite_except(img: &mut Sparse, base: u64, keep: &[u64]) {
    for (block, _) in fresh_volume() {
        if !keep.contains(block) {
            let foreign: Vec<u8> = (0..BLOCK).map(|i| 0x40 | (i as u8 & 0x1f)).collect();
            img.put(base + block * BLOCK, &foreign);
        }
    }
}

fn root_block() -> u64 {
    field(&primary(), 40)
}

// ------------------------------------------------- positives and residue

#[test]
fn r2_a_live_volume_arms_exactly_as_main_does() {
    let mut img = Sparse::new(VOLUME, 512);
    lay(&mut img, 0);
    let (old, new) = both(&img, "live");
    assert_eq!(new.claims, old.claims);
    assert!(new.allows(0, VOLUME));
}

/// The stated residue: an intact old volume, and foreign bytes of no format
/// we know, only in blocks the volume had free. No check on the disk can
/// tell this from our own free space. It is the installer's and the
/// first-boot confirmation's to handle, not the guard's.
#[test]
fn r2_residue_unknown_foreign_bytes_in_our_free_blocks_still_arm() {
    let mut img = Sparse::new(VOLUME, 512);
    lay(&mut img, 0);
    img.put(
        100 * BLOCK,
        b"someone else's data, in no format we recognise",
    );
    let (_, new) = both(&img, "residue");
    assert!(new.allows(100 * BLOCK, 101 * BLOCK));
}

/// Block 0's remainder is ours and always zero. An intact volume with an
/// ext superblock magic at 1080, an LVM label at 512, or one stray byte at
/// 4095 is refused, although the volume still verifies.
#[test]
fn r2_block_zero_remainder_must_be_zero() {
    for (at, bytes) in [
        (1080u64, &[0x53, 0xef][..]),
        (512, &b"LABELONE"[..]),
        (4095, &[1][..]),
    ] {
        let mut img = Sparse::new(VOLUME, 512);
        lay(&mut img, 0);
        img.put(at, bytes);
        assert!(
            witness(&img, 0, "rem").is_some(),
            "the verifier does not look there"
        );
        let (old, new) = both(&img, "remainder");
        assert!(old.allows(0, VOLUME));
        assert!(new.claims.is_empty(), "{at}");
    }
}

// --------------------------------------------- relay 900's counterexamples

/// T-F. A 256 MiB disk: old sealed copies at 0 and 1 MiB naming 128 MiB,
/// block 0's remainder zero, the old root inode kept; an md 1.2 superblock
/// at 4096; the old directory, children and free map replaced. Then the
/// same with a retained scratch marker.
#[test]
fn r2_tf_md_member_over_old_witnesses() {
    let mut img = Sparse::new(256 * MIB, 512);
    lay(&mut img, 0);
    overwrite_except(&mut img, 0, &[0, MIB / BLOCK, root_block()]);
    img.put(4096, &[0xfc, 0x4e, 0x2b, 0xa9]);
    let (old, new) = both(&img, "tf");
    assert!(
        old.allows(4096, 8192),
        "main lets the md metadata be written"
    );
    assert!(new.claims.is_empty(), "{new:?}");

    img.put(256 * MIB - 512, &scratch_sector(256 * MIB));
    let (old, new) = both(&img, "tf-scratch");
    assert!(
        old.allows(200 * MIB, 200 * MIB + 512),
        "main: the whole disk"
    );
    assert!(new.claims.is_empty(), "{new:?}");
}

/// N-F. Copies at 0 and 1 MiB and the old root inode; the root's directory
/// block, the children and the free map replaced. And the forged form: two
/// copies naming a zero block as the root, with the hash of 256 zero bytes.
#[test]
fn r2_nf_stale_copies_and_root_without_a_tree() {
    let mut img = Sparse::new(VOLUME, 512);
    lay(&mut img, 0);
    overwrite_except(&mut img, 0, &[0, MIB / BLOCK, root_block()]);
    let (old, new) = both(&img, "nf");
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty(), "{new:?}");

    let mut forged = primary();
    forged[40..48].copy_from_slice(&300u64.to_le_bytes());
    forged[48..80].copy_from_slice(&seal(&[0u8; 256]));
    let h = seal(&forged[..480]);
    forged[480..].copy_from_slice(&h);
    let mut img = Sparse::new(VOLUME, 512);
    img.put(0, &forged);
    img.put(MIB, &forged);
    let (old, new) = both(&img, "nf-zero-root");
    assert!(old.allows(0, VOLUME));
    assert!(new.claims.is_empty(), "{new:?}");
}

/// I-F. A 128 MiB ISO with our old primary in its system area, the old
/// copy at 1 MiB and the old root inode in its file extents; its descriptor
/// at sector 16. And btrfs laid without wiping: its superblock at 64 KiB.
#[test]
fn r2_if_iso_and_btrfs_over_old_witnesses() {
    for (tag, at, magic) in [
        ("if-iso", 32_769u64, &b"CD001"[..]),
        ("if-btrfs", 0x1_0040, &b"_BHRfS_M"[..]),
    ] {
        let mut img = Sparse::new(VOLUME, 512);
        lay(&mut img, 0);
        overwrite_except(&mut img, 0, &[0, MIB / BLOCK, root_block()]);
        img.put(at, magic);
        let (old, new) = both(&img, tag);
        assert!(
            old.allows(at / BLOCK * BLOCK, at / BLOCK * BLOCK + BLOCK),
            "{tag}"
        );
        assert!(new.claims.is_empty(), "{tag}: {new:?}");
    }
}

/// The same signatures over a volume that is otherwise fully intact, in a
/// block the volume has free: still refused. And in a block the verified
/// tree accounts for (a stored file's content): ours, so it arms.
#[test]
fn r2_a_foreign_signature_counts_only_outside_our_live_blocks() {
    for (at, magic) in [
        (4096u64, &[0xfc, 0x4e, 0x2b, 0xa9][..]),
        (32_769, &b"CD001"[..]),
        (0x1_0040, &b"_BHRfS_M"[..]),
        (0x2_0000, &[0x0c, 0xb1, 0xba, 0x00][..]),
    ] {
        let mut img = Sparse::new(VOLUME, 512);
        lay(&mut img, 0);
        img.put(at, magic);
        let honest = witness(&img, 0, "sig").expect("the volume itself verifies");
        assert!(r2(&img, Some(&honest), &none()).claims.is_empty(), "{at}");
        // Stand-in for a volume whose verified tree holds that block.
        let mut holds = honest.clone();
        holds.live.insert(at / BLOCK);
        assert!(r2(&img, Some(&holds), &none()).allows(0, VOLUME), "{at}");
    }
}

/// D-F. Magic intact but checksum damaged at the primary; sealed
/// secondaries naming 32,768 and 49,152 blocks. `main` refuses, so the
/// model cannot arm. And the repair case r1 proposed: a damaged primary
/// over two good, equal copies and a live tree. `main` arms it; r2 has no
/// repair path, so it does not.
#[test]
fn r2_df_a_damaged_primary_never_arms() {
    let mut img = Sparse::new(256 * MIB, 512);
    lay(&mut img, 0);
    let mut damaged = primary();
    damaged[100] ^= 1;
    img.put(0, &damaged);
    let mut bigger = primary();
    bigger[16..24].copy_from_slice(&49_152u64.to_le_bytes());
    let h = seal(&bigger[..480]);
    bigger[480..].copy_from_slice(&h);
    img.put(64 * MIB, &bigger);
    let (old, new) = both(&img, "df");
    assert!(old.claims.is_empty(), "main refuses unequal secondaries");
    assert!(new.claims.is_empty());

    let mut img = Sparse::new(VOLUME, 512);
    lay(&mut img, 0);
    img.put(0, &damaged);
    let (old, new) = both(&img, "df-repair");
    assert!(old.allows(0, VOLUME), "main arms from the secondaries");
    assert!(new.claims.is_empty(), "{new:?}");
}

/// A sealed copy that names another size beside a valid primary is a
/// conflict: nothing arms, not the smaller, not the larger.
#[test]
fn r2_copies_that_disagree_arm_nothing() {
    let mut img = Sparse::new(256 * MIB, 512);
    lay(&mut img, 0);
    let mut bigger = primary();
    bigger[16..24].copy_from_slice(&49_152u64.to_le_bytes());
    let h = seal(&bigger[..480]);
    bigger[480..].copy_from_slice(&h);
    img.put(64 * MIB, &bigger);
    let old = judge_with_partitions(&img);
    assert!(old.allows(0, VOLUME), "main takes the primary alone");
    // The witness is given by hand, as a mount that selected the primary
    // and verified its tree would give it, so that the copies' rule is what
    // answers and not the host verifier's view of the odd copy.
    let mount = Witness {
        superblock: primary(),
        live: mkfs_live(),
    };
    let new = r2(&img, Some(&mount), &none());
    assert!(new.claims.is_empty(), "{new:?}");
    // The control: the same witness on the same disk without the odd copy.
    let mut clean = Sparse::new(256 * MIB, 512);
    lay(&mut clean, 0);
    assert!(r2(&clean, Some(&mount), &none()).allows(0, VOLUME));
}

// ------------------------------------------------------------ partitions

const GIB4: u64 = 4 * 1024 * MIB;

fn layout() -> Layout {
    gpt_layout(512, GIB4 / 512 - 1, DISK_GUID, ESP_GUID, NEOFS_GUID, false).unwrap()
}

fn partition_start(l: &Layout) -> u64 {
    l.neofs.0 * 512
}

fn judge_partition(img: &Sparse, l: &Layout, tag: &str) -> (Arming, Arming) {
    let start = partition_start(l);
    let mut parts = none();
    if let Some(w) = witness(img, start, tag) {
        parts.insert(start, w);
    }
    let old = judge_with_partitions(img);
    let new = r2(img, None, &parts);
    for claim in &new.claims {
        assert!(old.claims.contains(claim), "{tag}: r2 added {claim:?}");
    }
    (old, new)
}

/// P-F. The oracle GPT with a live volume in the typed partition, and a
/// second MBR entry, type 07, from LBA 1,050,624 for 8,192 sectors, over
/// the partition's first 4 MiB. Without the entry the whole span arms.
#[test]
fn r2_pf_a_hybrid_mbr_entry_over_the_typed_partition() {
    let l = layout();
    let start = partition_start(&l);
    assert_eq!(start, 537_919_488);
    let mut img = Sparse::with_layout(GIB4, &l);
    lay(&mut img, start);
    let (old, new) = judge_partition(&img, &l, "pf-clean");
    assert_eq!(new.claims, old.claims);
    assert!(new.allows(start, (l.neofs.1 + 1) * 512), "the whole span");

    let mut mbr = l.mbr.clone();
    let entry = &mut mbr[446 + 16..446 + 32];
    entry[4] = 0x07;
    entry[8..12].copy_from_slice(&1_050_624u32.to_le_bytes());
    entry[12..16].copy_from_slice(&8_192u32.to_le_bytes());
    img.put(0, &mbr);
    let (old, new) = judge_partition(&img, &l, "pf");
    assert!(
        old.allows(start, start + 512),
        "main writes under the entry"
    );
    assert!(new.claims.is_empty(), "{new:?}");
}

/// D, and the second additive layout: a typed partition with one
/// superblock; with a damaged primary over two good copies; with stale
/// copies and root but no tree.
#[test]
fn r2_a_typed_partition_needs_a_live_volume() {
    let l = layout();
    let start = partition_start(&l);
    let mut img = Sparse::with_layout(GIB4, &l);
    img.put(start, &primary());
    let (old, new) = judge_partition(&img, &l, "d");
    assert_eq!(old.claims.len(), 1);
    assert!(new.claims.is_empty());

    let mut img = Sparse::with_layout(GIB4, &l);
    lay(&mut img, start);
    let mut damaged = primary();
    damaged[100] ^= 1;
    img.put(start, &damaged);
    let (old, new) = judge_partition(&img, &l, "d-damaged");
    assert!(old.claims.is_empty(), "main needs the partition's primary");
    assert!(new.claims.is_empty());

    let mut img = Sparse::with_layout(GIB4, &l);
    lay(&mut img, start);
    overwrite_except(&mut img, start, &[0, MIB / BLOCK, root_block()]);
    let (old, new) = judge_partition(&img, &l, "d-stale");
    assert_eq!(old.claims.len(), 1);
    assert!(new.claims.is_empty());
}

// ------------------------------------------- sink, scratch, md at the end

/// Rule M and rule S on the model: the sink disk arms; with an md
/// superblock at the end it does not; beside a volume it does not, and the
/// volume still does.
#[test]
fn r2_sink_and_md_at_the_end() {
    let cap = 288 * MIB;
    let mut img = Sparse::new(cap, 512);
    img.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
    let (_, new) = both(&img, "sink");
    assert!(new.allows(LOG_REGION_OFFSET, LOG_REGION_OFFSET + 512));
    for (at, magic) in [
        ((cap & !0xfff) - 0x2000, [0xfc, 0x4e, 0x2b, 0xa9]),
        ((cap & !0xffff) - 0x1_0000, [0xfc, 0x4e, 0x2b, 0xa9]),
        ((cap & !0xffff) - 0x1_0000, [0xa9, 0x2b, 0x4e, 0xfc]),
    ] {
        let mut md = Sparse::new(cap, 512);
        md.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
        md.put(at, &magic);
        let (old, new) = both(&md, "sink-md");
        assert_eq!(old.claims.len(), 1, "main arms the sink");
        assert!(new.claims.is_empty(), "{at}");
    }
    // The same four bytes 4,096 lower are no superblock's place.
    let mut near = Sparse::new(cap, 512);
    near.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
    near.put((cap & !0xfff) - 0x3000, &[0xfc, 0x4e, 0x2b, 0xa9]);
    assert_eq!(both(&near, "sink-near").1.claims.len(), 1);

    // A live volume and a sealed sink header on one disk: the volume, alone.
    let mut img = Sparse::new(512 * MIB, 512);
    lay(&mut img, 0);
    img.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
    let (old, new) = both(&img, "volume-sink");
    assert_eq!(old.claims.len(), 2);
    assert_eq!(new.claims.len(), 1);
    assert_eq!(new.claims[0].marker, WriteMarker::NeoFs);

    // An md member at the end of a live volume's disk, in a free block.
    let mut img = Sparse::new(VOLUME, 512);
    lay(&mut img, 0);
    img.put(VOLUME - 0x2000, &[0xfc, 0x4e, 0x2b, 0xa9]);
    assert!(both(&img, "volume-md").1.claims.is_empty());
}

/// Inputs B, C and C-prime on the model.
#[test]
fn r2_the_first_reviews_inputs() {
    // B: a live volume written over the start of a GPT disk.
    let l = layout();
    let mut img = Sparse::with_layout(GIB4, &l);
    lay(&mut img, 0);
    let (old, new) = both(&img, "b");
    assert!(old.allows(512, 1024), "main: the GPT header");
    assert!(new.claims.is_empty(), "{new:?}");

    // C: one superblock and a sink header.
    let mut img = Sparse::new(512 * MIB, 512);
    img.put(0, &primary());
    img.put(LOG_REGION_OFFSET, &provisioning_log_header(16 * MIB));
    let (old, new) = both(&img, "c");
    assert_eq!(old.claims.len(), 2);
    assert!(new.claims.is_empty(), "{new:?}");

    // C-prime: the scratch marker behind a superblock.
    let mut img = Sparse::new(512 * MIB, 512);
    img.put(0, &primary());
    img.put(512 * MIB - 512, &scratch_sector(512 * MIB));
    let (old, new) = both(&img, "c-prime");
    assert!(old.allows(300 * MIB, 300 * MIB + 512));
    assert!(new.claims.is_empty(), "{new:?}");

    // A: a lone copy at 1 MiB under foreign text.
    let mut img = Sparse::new(VOLUME, 512);
    img.put(0, b"used data; no live NeoFS metadata");
    img.put(MIB, &primary());
    let (old, new) = both(&img, "a");
    assert!(old.allows(0, 512));
    assert!(new.claims.is_empty());
}
