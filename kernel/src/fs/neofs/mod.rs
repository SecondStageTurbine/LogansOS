// SPDX-License-Identifier: MPL-2.0
//! NeoFS v1 mount support for Phase 3 BUILD-2.
//!
//! This module consumes the 2A on-disk format exactly as specified in
//! `docs/specs/neofs-format.md`. 2B validated read-only mkfs images; 2C adds
//! the first narrow runtime mutation path for small Regular files through the
//! synchronous block-device API and the BUILD-2 bump allocator.

mod alloc_logic;
mod cache;
// The block cache's lookup (pure; host-tested).
mod cache_logic;
// The commit order on a write-back disk (pure; host-tested).
mod commit_logic;
// F0: the directory operations' rules (pure; host-tested).
#[cfg(feature = "neofs-dir-ops")]
pub mod dir_ops_logic;
mod format;
mod inode;
mod mount;
// NFS-W1: the block tree of a file written in one piece (pure).
#[cfg(feature = "neofs-large-write")]
mod tree_logic;

#[cfg(feature = "neo-test")]
pub use cache::{CacheStats, WriteBackWorkerStopReport};

/// OT-100 R3, #110 review F1/F2: hold a mutation just past its
/// `is_writable()` check, so a scenario can flip the volume read-only while
/// the mutation is admitted but has written nothing.
#[cfg(all(feature = "neo-test", feature = "usb-persistence"))]
pub mod admission_hold {
    use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

    /// While set, each admitted create waits at the hold.
    pub static HOLD: AtomicBool = AtomicBool::new(false);
    /// The creates now waiting at the hold.
    pub static ADMITTED: AtomicU32 = AtomicU32::new(0);
    /// Set to let the waiting creates go on.
    pub static RELEASE: AtomicBool = AtomicBool::new(false);

    pub(super) fn point() {
        if !HOLD.load(SeqCst) {
            return;
        }
        ADMITTED.fetch_add(1, SeqCst);
        while !RELEASE.load(SeqCst) {
            crate::sched::yield_now();
        }
    }
}
#[cfg(feature = "neo-test-trust-store")]
pub use format::FORGET_KERNEL_PRIVATE;
#[allow(unused_imports)] // exported ABI tag for callers that inspect mounted volume kind
pub use format::NeoFsKind;
#[cfg(feature = "power-clean")]
pub use inode::ShutdownReport;
#[allow(unused_imports)] // write/GC diagnostics are consumed only by selected scenarios
pub use inode::{FreeMapStats, GcStats};
#[cfg(feature = "neo-test-phase3-umount-drop-outside-mounts")]
pub(crate) use inode::{pause_next_state_drop_for_test, state_drop_paused_for_test};
pub use mount::{MountReport, NeoFs};

/// `boot_neofs_newer_release`: parse the device's first superblock copy,
/// with one byte changed if `bend` names its offset.
#[cfg(feature = "neo-test-boot-neofs-newer-release")]
pub fn debug_parse_first_superblock(
    device: &alloc::sync::Arc<dyn crate::drivers::block::BlockDevice>,
    bend: Option<usize>,
) -> Result<(), NeoFsError> {
    let mut bytes = [0u8; format::SUPERBLOCK_SIZE];
    inode::read_bytes_at(device, format::SUPERBLOCK_COPY_OFFSETS[0], &mut bytes)?;
    if let Some(at) = bend {
        bytes[at] ^= 0x01;
    }
    format::parse_superblock(&bytes, 0).map(|_| ())
}

/// `trust_store_power_cut`: the device's superblock copy `slot`, rewritten
/// with another type version and a fresh checksum, and the sector it
/// starts at. `None` if the copy does not parse.
#[cfg(feature = "neo-test-trust-store-cut")]
pub fn debug_superblock_copy_as_type_version(
    device: &alloc::sync::Arc<dyn crate::drivers::block::BlockDevice>,
    slot: usize,
    type_version: u8,
) -> Option<(u64, [u8; format::SUPERBLOCK_SIZE])> {
    let offset = format::SUPERBLOCK_COPY_OFFSETS[slot];
    let mut bytes = [0u8; format::SUPERBLOCK_SIZE];
    inode::read_bytes_at(device, offset, &mut bytes).ok()?;
    let mut superblock = format::parse_superblock(&bytes, slot).ok()?;
    superblock.type_version = type_version;
    let sector = offset / u64::from(device.geometry().logical_block_size);
    Some((sector, format::write_superblock(&superblock)))
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum NeoFsError {
    NoBlockDevice,
    BlockDevice,
    InvalidDeviceGeometry,
    NoValidSuperblock,
    InvalidSuperblock,
    /// A superblock with NeoFS's magic and a valid checksum whose format or
    /// type version is above the ones this kernel knows: the volume was
    /// made by a newer release. It is not mounted and nothing on it is
    /// changed. Damage does not produce this: it fails the checksum.
    NewerFormat,
    InvalidInode,
    InvalidDirectory,
    UnsupportedType,
    ContentHashMismatch,
    RootHashMismatch,
    RootNotDirectory,
    DirectoryTypeMismatch,
    FileTooLarge,
    NoSpace,
    NotFound,
    ReadOnly,
    /// A writable mount needs a device that can flush its write cache: the
    /// commit order rests on flushes (`commit_logic`).
    NoDurableFlush,
    /// F0: the name is taken (a rename never replaces).
    #[cfg(feature = "neofs-dir-ops")]
    Exists,
    /// F0: `unlink_at` of a directory with entries.
    #[cfg(feature = "neofs-dir-ops")]
    NotEmpty,
    /// F0: the directory a handle names is no longer the version it holds.
    #[cfg(feature = "neofs-dir-ops")]
    Stale,
    /// F0: an entry mount requires (`dir_ops_logic::PINNED_AT_ROOT`).
    #[cfg(feature = "neofs-dir-ops")]
    Pinned,
    /// F0: past the depth mount walks (`dir_ops_logic::MAX_DEPTH`).
    #[cfg(feature = "neofs-dir-ops")]
    TooDeep,
    /// F0: a rename into itself or beneath itself.
    #[cfg(feature = "neofs-dir-ops")]
    IntoItself,
    /// The `.arthur` gate: a cap-less directory move whose subtree holds a
    /// private tree (THINK §1.4).
    #[cfg(feature = "arthur-store")]
    PrivateTree,
    /// OT-129 rung 2b.1a: the name or the object is the kernel's
    /// (`dir_ops_logic::refused_to_userland`). `EPERM`, for every caller.
    #[cfg(feature = "trust-store")]
    KernelPrivate,
    /// F0: commits kept landing between an operation's reads and its lock
    /// (`EAGAIN`; the caller retries).
    #[cfg(feature = "neofs-dir-ops")]
    Contended,
}

/// F0's F2 legs: (device reads during F0 operations, of them made with the
/// namespace lock held, operations refused as contended, interleaved
/// commits made), counted since the last call.
#[cfg(feature = "neo-test-neofs-dir-ops")]
pub fn debug_dir_op_reads() -> (u64, u64, u64, u64) {
    inode::dir_ops_probe::take()
}

/// `usb_persist_flip_race_throttle`: throttling drains started so far.
#[cfg(feature = "neo-test-usb-persist-flip-throttle")]
pub fn debug_throttle_drains() -> u64 {
    inode::THROTTLE_DRAINS.load(core::sync::atomic::Ordering::SeqCst)
}

/// OT-101's scenario (`fs::debug_neofs_entries_waits`).
#[cfg(feature = "neo-test-phase3-neofs-entries-park")]
pub fn debug_entries_waits() -> (u64, u64) {
    use core::sync::atomic::Ordering::SeqCst;
    let probe = &inode::ENTRIES_PROBE;
    (
        probe.parks.swap(0, SeqCst),
        probe.spin_rounds.swap(0, SeqCst),
    )
}

#[cfg(feature = "neo-test-phase3-neofs-entries-park")]
pub fn debug_entries_spin_instead(spin: bool) {
    inode::ENTRIES_PROBE
        .spin_instead
        .store(spin, core::sync::atomic::Ordering::SeqCst);
}

#[cfg(feature = "neo-test-phase3-neofs-entries-park")]
pub fn debug_hold_next(read: bool, ticks: u64) {
    use core::sync::atomic::Ordering::SeqCst;
    cache::hold::GATE.store(cache::hold::IDLE, SeqCst);
    if read {
        cache::hold::READ_TICKS.store(ticks, SeqCst);
    } else {
        cache::hold::ENTRIES_HELD_AT_WRITE.store(false, SeqCst);
        cache::hold::WRITE_TICKS.store(ticks, SeqCst);
    }
}

#[cfg(feature = "neo-test-phase3-neofs-entries-park")]
pub fn debug_hold_state() -> (u8, bool, u64) {
    use core::sync::atomic::Ordering::SeqCst;
    (
        cache::hold::GATE.load(SeqCst),
        cache::hold::ENTRIES_HELD_AT_WRITE.load(SeqCst),
        inode::THROTTLE_DRAINS.load(SeqCst),
    )
}

/// F0's read-boundary leg: see `dir_ops::probe::commit_at_reads`;
/// returns the commits made since the last call.
#[cfg(feature = "neo-test-neofs-dir-ops")]
pub fn debug_commit_at_dir_op_reads(reads: u32) -> u64 {
    inode::dir_ops_probe::commit_at_reads(reads);
    inode::dir_ops_probe::take_at_read()
}

/// F0's contention leg: see `dir_ops::probe::interleave_commits`.
#[cfg(feature = "neo-test-neofs-dir-ops")]
pub fn debug_interleave_dir_op_commits(commits: u32) {
    inode::dir_ops_probe::interleave_commits(commits);
}

/// F0's cut: the next directory operation writes its whole commit but the
/// superblocks (then the scenario drains to the barrier and ends the boot).
#[cfg(feature = "neo-test-neofs-dir-ops")]
pub fn debug_stop_next_dir_op_before_publish() {
    inode::STOP_NEXT_BEFORE_PUBLISH.store(true, core::sync::atomic::Ordering::SeqCst);
}

/// NFS-W1: the next large write stops before its commit (the scenario's cut).
#[cfg(feature = "neo-test-neofs-large-write")]
pub fn debug_stop_next_large_write_before_commit() {
    inode::LARGE_WRITE_STOP_BEFORE_COMMIT.store(true, core::sync::atomic::Ordering::Release);
}

/// NFS-W1: the next large write fails its first data write.
#[cfg(feature = "neo-test-neofs-large-write")]
pub fn debug_fail_next_large_write() {
    inode::LARGE_WRITE_FAIL_FIRST_WRITE.store(true, core::sync::atomic::Ordering::Release);
}

/// NFS-W1: the last large write's run: (first block, block count).
#[cfg(feature = "neo-test-neofs-large-write")]
pub fn debug_last_large_write_run() -> (u64, u64) {
    let v = inode::LAST_LARGE_WRITE_RUN.load(core::sync::atomic::Ordering::Acquire);
    (v >> 32, v & 0xffff_ffff)
}
