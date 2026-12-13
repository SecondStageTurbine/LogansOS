// SPDX-License-Identifier: MPL-2.0
//! A block device that loses power at a chosen write or flush
//! (`trust_store_power_cut`, OT-129 rung 2b.1a). Test-only.
//!
//! The filesystem under test runs its real write path on this device. The
//! device keeps every write in memory, over a base device it only reads:
//!
//! - **durable**: sectors written and then flushed. They survive a cut.
//! - **pending**: the writes since the last flush, in order. A device with a
//!   volatile write cache may have put any of them on the medium, or none.
//!
//! Each write and each flush is one **event**. With `cut_at = n`, the n-th
//! event does not complete: the device answers it with an error, and every
//! later request too, as a disk that has lost power does. [`CutDevice::views`]
//! then gives the states the medium may be in:
//!
//! | View | What reached the medium |
//! |---|---|
//! | `none` | nothing since the last flush |
//! | `torn` | every pending write, and the first half of the cut write's sectors |
//! | `landed` | every pending write and the whole cut write (the answer was lost) |
//! | `subset` | some pending writes and not others (two draws) |
//!
//! "Every pending write, and not the cut one" is not a view of its own: it
//! is `landed` at the event before, or `none` when the event before was a
//! flush. `none` is the same medium for every cut between two flushes, so
//! [`CutDevice::flushes`] lets a caller check it once per flush.
//!
//! **What this is not:** a real disk. A sector is whole or absent (512 bytes
//! are never half written), nothing outside the written sectors is damaged,
//! and a flush that the device answered did happen.

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::dma::DmaBuffer;
use super::{
    BlockDevice, BlockDeviceIdentity, BlockError, BlockGeometry, BlockOp, BlockRequest, BlockResult,
};

/// Sector number to the sector's bytes.
pub type Sectors = BTreeMap<u64, Vec<u8>>;

/// The device underneath, read and never written, with what was read kept.
pub struct CutBase {
    inner: Arc<dyn BlockDevice>,
    read: spin::Mutex<BTreeMap<(u64, usize), Vec<u8>>>,
}

impl CutBase {
    pub fn new(inner: Arc<dyn BlockDevice>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            read: spin::Mutex::new(BTreeMap::new()),
        })
    }

    fn read(&self, lba: u64, len: usize) -> BlockResult<Vec<u8>> {
        if let Some(bytes) = self.read.lock().get(&(lba, len)) {
            return Ok(bytes.clone());
        }
        let buffer = DmaBuffer::alloc_zeroed(len).map_err(|_| BlockError::Io)?;
        self.inner.read_block(lba, core::slice::from_ref(&buffer))?;
        // SAFETY: the read has completed and nothing else holds the buffer.
        let bytes = unsafe { buffer.as_slice() }.to_vec();
        self.read.lock().insert((lba, len), bytes.clone());
        Ok(bytes)
    }
}

#[derive(Clone)]
struct Write {
    lba: u64,
    data: Vec<u8>,
}

struct State {
    durable: Sectors,
    pending: Vec<Write>,
    events: u64,
    flushes: u64,
    cut_at: u64,
    dead: bool,
    cut_write: Option<Write>,
}

pub struct CutDevice {
    base: Arc<CutBase>,
    identity: BlockDeviceIdentity,
    sector: usize,
    state: spin::Mutex<State>,
}

impl CutDevice {
    /// A device whose medium holds `durable` over the base. `cut_at` is the
    /// event that loses power, counted from 1; 0 never cuts.
    pub fn new(base: Arc<CutBase>, durable: Sectors, cut_at: u64) -> Arc<Self> {
        let sector = base.inner.geometry().logical_block_size as usize;
        Arc::new(Self {
            base,
            identity: BlockDeviceIdentity {
                driver: "cut",
                name: "power-cut-model",
                pci_bdf: None,
            },
            sector,
            state: spin::Mutex::new(State {
                durable,
                pending: Vec::new(),
                events: 0,
                flushes: 0,
                cut_at,
                dead: false,
                cut_write: None,
            }),
        })
    }

    /// Writes and flushes asked for so far, the cut one included.
    pub fn events(&self) -> u64 {
        self.state.lock().events
    }

    /// Flushes that completed.
    pub fn flushes(&self) -> u64 {
        self.state.lock().flushes
    }

    pub fn was_cut(&self) -> bool {
        self.state.lock().dead
    }

    /// The medium with every write so far on it: what a device that was not
    /// cut holds once it is idle.
    pub fn settled(&self) -> Sectors {
        let state = self.state.lock();
        let mut medium = state.durable.clone();
        for write in &state.pending {
            apply(&mut medium, write, self.sector, usize::MAX);
        }
        medium
    }

    /// The states the medium may be in after the cut (the module text).
    /// `seed` picks the two subsets.
    pub fn views(&self, seed: u64) -> Vec<(&'static str, Sectors)> {
        let state = self.state.lock();
        let with = |keep: &dyn Fn(usize) -> bool, cut_sectors: usize| {
            let mut medium = state.durable.clone();
            for (index, write) in state.pending.iter().enumerate() {
                if keep(index) {
                    apply(&mut medium, write, self.sector, usize::MAX);
                }
            }
            if let Some(write) = &state.cut_write {
                apply(&mut medium, write, self.sector, cut_sectors);
            }
            medium
        };
        let mut views = Vec::new();
        views.push(("none", with(&|_| false, 0)));
        if let Some(write) = &state.cut_write {
            let sectors = write.data.len() / self.sector;
            if sectors >= 2 {
                views.push(("torn", with(&|_| true, sectors / 2)));
            }
            views.push(("landed", with(&|_| true, usize::MAX)));
        }
        if state.pending.len() >= 2 {
            for draw in 0..2u64 {
                let bits = mix(seed ^ (draw + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let keep = move |index: usize| mix(bits ^ index as u64) & 1 == 1;
                let cut = if mix(bits ^ 0xC0) & 1 == 1 {
                    usize::MAX
                } else {
                    0
                };
                views.push(("subset", with(&keep, cut)));
            }
        }
        views
    }

    fn read(&self, lba: u64, buffers: &[Arc<DmaBuffer>]) -> BlockResult<()> {
        let len: usize = buffers.iter().map(|buffer| buffer.len()).sum();
        if len == 0 || !len.is_multiple_of(self.sector) {
            return Err(BlockError::InvalidRequest);
        }
        if self.state.lock().dead {
            return Err(BlockError::Io);
        }
        let mut data = self.base.read(lba, len)?;
        {
            let state = self.state.lock();
            if state.dead {
                return Err(BlockError::Io);
            }
            for (index, sector) in data.chunks_mut(self.sector).enumerate() {
                let at = lba + index as u64;
                let pending = state.pending.iter().rev().find_map(|write| {
                    let offset = at.checked_sub(write.lba)? as usize * self.sector;
                    write.data.get(offset..offset + self.sector)
                });
                if let Some(bytes) = pending.or_else(|| state.durable.get(&at).map(Vec::as_slice)) {
                    sector.copy_from_slice(bytes);
                }
            }
        }
        let mut offset = 0;
        for buffer in buffers {
            // SAFETY: the caller gave these buffers to this read.
            unsafe { buffer.as_mut_slice() }.copy_from_slice(&data[offset..offset + buffer.len()]);
            offset += buffer.len();
        }
        Ok(())
    }

    fn write(&self, lba: u64, buffers: &[Arc<DmaBuffer>]) -> BlockResult<()> {
        let mut data = Vec::new();
        for buffer in buffers {
            // SAFETY: the caller gave these buffers to this write.
            data.extend_from_slice(unsafe { buffer.as_slice() });
        }
        if data.is_empty() || !data.len().is_multiple_of(self.sector) {
            return Err(BlockError::InvalidRequest);
        }
        let mut state = self.state.lock();
        if state.dead {
            return Err(BlockError::Io);
        }
        state.events += 1;
        let write = Write { lba, data };
        if state.events == state.cut_at {
            state.dead = true;
            state.cut_write = Some(write);
            return Err(BlockError::Io);
        }
        state.pending.push(write);
        Ok(())
    }
}

/// Put the first `sectors` sectors of `write` on `medium`.
fn apply(medium: &mut Sectors, write: &Write, sector: usize, sectors: usize) {
    for (index, bytes) in write.data.chunks(sector).enumerate().take(sectors) {
        medium.insert(write.lba + index as u64, bytes.to_vec());
    }
}

/// SplitMix64's output step: enough to pick subsets.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

impl BlockDevice for CutDevice {
    fn identity(&self) -> &BlockDeviceIdentity {
        &self.identity
    }

    fn geometry(&self) -> BlockGeometry {
        self.base.inner.geometry()
    }

    fn submit(&self, request: BlockRequest<'_>) -> BlockResult<()> {
        match request.op {
            BlockOp::Read => self.read(request.lba, request.buffers),
            BlockOp::Write => self.write(request.lba, request.buffers),
            BlockOp::Flush => self.flush(),
        }
    }

    fn supports_flush(&self) -> bool {
        true
    }

    fn flush(&self) -> BlockResult<()> {
        let mut state = self.state.lock();
        if state.dead {
            return Err(BlockError::Io);
        }
        state.events += 1;
        if state.events == state.cut_at {
            state.dead = true;
            return Err(BlockError::Io);
        }
        state.flushes += 1;
        let pending = core::mem::take(&mut state.pending);
        for write in &pending {
            apply(&mut state.durable, write, self.sector, usize::MAX);
        }
        Ok(())
    }
}
