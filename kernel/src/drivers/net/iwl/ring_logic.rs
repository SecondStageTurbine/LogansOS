// SPDX-License-Identifier: MPL-2.0
//! OT-131 item 4: the BE211 transport's ring logic, pure. The context info
//! (v2, "IPC context info" + peripheral scratch), the TX frame-descriptor
//! (TFD) ring, the RX free/completion rings, their indexes and doorbell
//! values, and the 2^32-boundary rule. `core` only, no allocation; host
//! KATs in `tools/iwl-logic-tests`.
//!
//! Layouts are taken from the pinned Linux headers (`torvalds/linux` @
//! `c3500c5ef648855b0063e763d3847688fe68711d`, iwlwifi `fw/api/ctxt-info.h`,
//! `fw/api/ctxt-info-v2.h`, `iwl-fh.h`, `pcie/internal.h`, `iwl-csr.h`), read
//! for the byte layout only. The code is ours.
//!
//! **The 2^32 rule** (fact-check §7): the device mis-addresses a buffer whose
//! device-visible range crosses a 4 GiB boundary, and the test is on the
//! *end address* `addr + len`, not `addr + len - 1`: a buffer that ends
//! exactly on a boundary also counts. A buffer may sit wholly above 4 GiB.
//! There is no "below 4 GiB" requirement. Every address this module encodes
//! into a descriptor passes [`check_dma`] first; a failure is a refusal (the
//! caller bounces the bytes into a buffer that does not cross), never a
//! silent split.

#![allow(dead_code)] // host-oracled core; the transport is a later rung

/// Why a ring operation or a DMA range was refused.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RingError {
    ZeroLength,
    /// `addr + len` overflows u64.
    Overflow,
    /// The range's end address is in a different 4 GiB window than its start.
    Crosses4G {
        addr: u64,
        len: u64,
    },
    /// A ring size that is not a power of two, or out of the allowed range.
    BadRingSize {
        size: u32,
    },
    RingFull,
    /// More than 25 buffers in one TFD.
    TooManyTbs,
    /// A TB length that does not fit the 16-bit field.
    TbTooLong {
        len: u64,
    },
    /// An index the device reported that is outside the ring.
    BadIndex {
        idx: u32,
    },
}

/// The device-visible range `[addr, addr + len)` is usable for a descriptor:
/// non-empty, no u64 overflow, and `addr >> 32 == (addr + len) >> 32`.
pub fn check_dma(addr: u64, len: u64) -> Result<(), RingError> {
    if len == 0 {
        return Err(RingError::ZeroLength);
    }
    let end = addr.checked_add(len).ok_or(RingError::Overflow)?;
    if addr >> 32 != end >> 32 {
        return Err(RingError::Crosses4G { addr, len });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// TX: the TFH TFD (256 bytes) and the queue's write/read pointers.
// ---------------------------------------------------------------------------

/// `struct iwl_tfh_tfd`: num_tbs(le16) + 25 × tb{len le16, addr le64} + pad(le32).
pub const TFD_LEN: usize = 256;
pub const TFD_MAX_TBS: usize = 25;
pub const TB_LEN: usize = 10;
/// The first TB of every frame or command is 20 bytes (`IWL_FIRST_TB_SIZE`);
/// its per-slot scratch buffer is that rounded to 64.
pub const FIRST_TB_LEN: usize = 20;
pub const FIRST_TB_SLOT: usize = 64;

/// Encode a TFD with the given `(addr, len)` buffers. Each is checked
/// against the 2^32 rule and the 16-bit length field.
pub fn encode_tfd(tbs: &[(u64, u64)], out: &mut [u8; TFD_LEN]) -> Result<(), RingError> {
    if tbs.len() > TFD_MAX_TBS {
        return Err(RingError::TooManyTbs);
    }
    for &(addr, len) in tbs {
        check_dma(addr, len)?;
        if len > u16::MAX as u64 {
            return Err(RingError::TbTooLong { len });
        }
    }
    *out = [0; TFD_LEN];
    out[0..2].copy_from_slice(&(tbs.len() as u16).to_le_bytes());
    for (i, &(addr, len)) in tbs.iter().enumerate() {
        let o = 2 + i * TB_LEN;
        out[o..o + 2].copy_from_slice(&(len as u16).to_le_bytes());
        out[o + 2..o + 10].copy_from_slice(&addr.to_le_bytes());
    }
    Ok(())
}

/// The write/read pointers of one TX queue. Pointers run modulo
/// `PTR_SPACE` (the family's `max_tfd_queue_size`, 65536 for SC); the TFD
/// slot is `ptr & (window - 1)`. One slot is always left empty so a full
/// ring is distinguishable from an empty one.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TxRing {
    pub id: u16,
    window: u32,
    write: u32,
    read: u32,
}

/// SC: `max_tfd_queue_size = 65536`.
pub const PTR_SPACE: u32 = 65536;
/// SC: `min_txq_size = 128` (also the command queue's size).
pub const MIN_TXQ: u32 = 128;
/// The doorbell register for both TX and RX writes on BZ and later.
pub const HBUS_TARG_WRPTR: u32 = 0x460;

impl TxRing {
    pub fn new(id: u16, window: u32) -> Result<Self, RingError> {
        if !window.is_power_of_two() || !(MIN_TXQ..=PTR_SPACE).contains(&window) {
            return Err(RingError::BadRingSize { size: window });
        }
        Ok(Self {
            id,
            window,
            write: 0,
            read: 0,
        })
    }

    pub fn window(&self) -> u32 {
        self.window
    }

    pub fn used(&self) -> u32 {
        self.write.wrapping_sub(self.read) & (PTR_SPACE - 1)
    }

    pub fn free(&self) -> u32 {
        self.window - 1 - self.used()
    }

    /// The slot the next TFD goes in.
    pub fn write_slot(&self) -> u32 {
        self.write & (self.window - 1)
    }

    /// Claim the next slot; returns `(slot, ptr)`.
    pub fn push(&mut self) -> Result<(u32, u32), RingError> {
        if self.free() == 0 {
            return Err(RingError::RingFull);
        }
        let ptr = self.write;
        self.write = (self.write + 1) & (PTR_SPACE - 1);
        Ok((ptr & (self.window - 1), ptr))
    }

    /// Retire every TFD up to (not including) the device's `ssn`. A value
    /// that would retire more than is in flight is refused.
    pub fn reclaim_to(&mut self, ssn: u32) -> Result<u32, RingError> {
        let ssn = ssn & (PTR_SPACE - 1);
        let n = ssn.wrapping_sub(self.read) & (PTR_SPACE - 1);
        if n > self.used() {
            return Err(RingError::BadIndex { idx: ssn });
        }
        self.read = ssn;
        Ok(n)
    }

    /// The value written to `HBUS_TARG_WRPTR` after a push.
    pub fn doorbell(&self) -> u32 {
        (self.write & 0xFFFF) | ((self.id as u32) << 16)
    }

    /// The command sequence number for slot `slot` of this queue:
    /// bits 12:8 queue, 7:0 index (bit 15 is set only by the device).
    pub fn seq(&self, slot: u32) -> u16 {
        ((((self.id as u32) & 0x1F) << 8) | (slot & 0xFF)) as u16
    }
}

/// Decode a sequence number back to `(queue, index)`.
pub fn seq_parts(seq: u16) -> (u16, u16) {
    ((seq >> 8) & 0x1F, seq & 0xFF)
}

/// `TFD_QUEUE_CB_SIZE`: the ring-size field is `log2(size) - 3`.
pub fn tfd_cb_size(size: u32) -> Result<u16, RingError> {
    if !size.is_power_of_two() || size < 8 {
        return Err(RingError::BadRingSize { size });
    }
    Ok((size.trailing_zeros() - 3) as u16)
}

// ---------------------------------------------------------------------------
// RX (multi-queue, BZ and later): free-buffer (transfer) descriptors the host
// posts, completion descriptors the device writes, and a 16-bit closed index.
// ---------------------------------------------------------------------------

/// `struct iwl_rx_transfer_desc`: rbid(le16) reserved(3×le16) addr(le64).
pub const RX_FREE_DESC_LEN: usize = 16;
/// `struct iwl_rx_completion_desc_bz`: rbid(le16) flags(u8) reserved(u8).
pub const RX_USED_DESC_LEN: usize = 4;
pub const RX_CD_FRAGMENTED: u8 = 1;

pub fn encode_rx_free(rbid: u16, addr: u64, buf_len: u64) -> Result<[u8; 16], RingError> {
    check_dma(addr, buf_len)?;
    let mut d = [0u8; 16];
    d[0..2].copy_from_slice(&rbid.to_le_bytes());
    d[8..16].copy_from_slice(&addr.to_le_bytes());
    Ok(d)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RxCompletion {
    pub rbid: u16,
    pub fragmented: bool,
}

pub fn decode_rx_used(d: &[u8; 4]) -> RxCompletion {
    RxCompletion {
        rbid: u16::from_le_bytes([d[0], d[1]]),
        fragmented: d[2] & RX_CD_FRAGMENTED != 0,
    }
}

/// One RX queue's indexes. `size` is the RBD count (a power of two).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RxRing {
    pub id: u16,
    size: u32,
    /// Next completion the host will read.
    read: u32,
    /// Next free descriptor the host will post.
    write: u32,
}

impl RxRing {
    pub fn new(id: u16, size: u32) -> Result<Self, RingError> {
        if !size.is_power_of_two() || !(8..=PTR_SPACE).contains(&size) {
            return Err(RingError::BadRingSize { size });
        }
        Ok(Self {
            id,
            size,
            read: 0,
            write: 0,
        })
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// Completions ready, given the device's closed index (the 16-bit
    /// status word), masked to the ring.
    pub fn ready(&self, closed: u16) -> u32 {
        let r = closed as u32 & (self.size - 1);
        r.wrapping_sub(self.read) & (self.size - 1)
    }

    /// Consume one completion; returns its ring index.
    pub fn take(&mut self, closed: u16) -> Option<u32> {
        if self.ready(closed) == 0 {
            return None;
        }
        let i = self.read;
        self.read = (self.read + 1) & (self.size - 1);
        Some(i)
    }

    /// Post one free descriptor; returns its ring index.
    pub fn post(&mut self) -> u32 {
        let i = self.write;
        self.write = (self.write + 1) & (self.size - 1);
        i
    }

    /// The doorbell: the write index rounded down to a multiple of 8, with
    /// the queue selector `(id + 512) << 16`.
    pub fn doorbell(&self) -> u32 {
        (self.write & !7) | ((self.id as u32 + 512) << 16)
    }

    /// `RX_QUEUE_CB_SIZE`: the completion-ring size field is `log2(size)`.
    pub fn cb_size(&self) -> u16 {
        self.size.trailing_zeros() as u16
    }
}

// ---------------------------------------------------------------------------
// The RX packet frame header the device writes at the start of each buffer.
// ---------------------------------------------------------------------------

/// `len_n_flags` bits 13:0 are the frame length (command header included).
pub const FRAME_SIZE_MASK: u32 = 0x3FFF;
/// The word the device leaves in an unused buffer slot.
pub const FRAME_INVALID: u32 = 0x5555_0000;

/// One packet in an RX buffer: its length (header included) and flags word.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RxFrame {
    pub len_n_flags: u32,
    pub len: u32,
    /// RX queue the frame came on (bits 21:16).
    pub queue: u8,
}

pub fn rx_frame(buf: &[u8]) -> Option<RxFrame> {
    if buf.len() < 4 {
        return None;
    }
    let w = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let len = w & FRAME_SIZE_MASK;
    if w == FRAME_INVALID || len == 0 {
        return None;
    }
    Some(RxFrame {
        len_n_flags: w,
        len,
        queue: ((w >> 16) & 0x3F) as u8,
    })
}

// ---------------------------------------------------------------------------
// The context info (v2) and the peripheral scratch: what the host builds in
// DMA memory and hands the device's ROM to boot the firmware.
// ---------------------------------------------------------------------------

/// `struct iwl_context_info_v2`.
pub const CTXT_INFO_V2_LEN: usize = 104;
/// `struct iwl_prph_scratch_ctrl_cfg`.
pub const PRPH_CTRL_CFG_LEN: usize = 84;
/// `struct iwl_context_info_dram_nonfseq`: umac/lmac/virtual, 64 × le64 each.
pub const DRAM_MAP_LEN: usize = 3 * 64 * 8;
/// `struct iwl_prph_scratch` up to the end of `dram.common` (what is handed
/// over when no external FSEQ image is supplied).
pub const PRPH_SCRATCH_LEN: usize = PRPH_CTRL_CFG_LEN + 4 + 4 + 32 + DRAM_MAP_LEN;
/// With the 8-entry FSEQ map appended.
pub const PRPH_SCRATCH_FULL_LEN: usize = PRPH_SCRATCH_LEN + 8 * 8;
/// `struct iwl_prph_info` (16 bytes) lives at the start of a 4 KiB page; the
/// device also uses offsets 2048 and 3072 of that page as TR/CR tail arrays.
pub const PRPH_INFO_PAGE: usize = 4096;

/// Control-flag bits (`enum iwl_prph_scratch_flags`).
pub mod ctl {
    pub const IMR_DEBUG_EN: u32 = 1 << 1;
    pub const RB_SIZE_4K: u32 = 1 << 16;
    pub const MTR_MODE: u32 = 1 << 17;
    pub const MTR_FORMAT_256B: u32 = 0xC_0000;
    pub const RB_SIZE_EXT_8K: u32 = 8 << 20;
    pub const RB_SIZE_EXT_16K: u32 = 10 << 20;
    pub const TOP_RESET: u32 = 1 << 30;
}

/// The receive-buffer size the host advertises.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RbSize {
    K2,
    K4,
    K8,
    K12,
}

impl RbSize {
    /// Bytes per receive buffer (12K buffers are 16 KiB).
    pub fn bytes(self) -> u64 {
        match self {
            RbSize::K2 => 2048,
            RbSize::K4 => 4096,
            RbSize::K8 => 8192,
            RbSize::K12 => 16384,
        }
    }

    fn flags(self) -> u32 {
        match self {
            RbSize::K2 => 0,
            RbSize::K4 => ctl::RB_SIZE_4K,
            RbSize::K8 => ctl::RB_SIZE_4K | ctl::RB_SIZE_EXT_8K,
            RbSize::K12 => ctl::RB_SIZE_4K | ctl::RB_SIZE_EXT_16K,
        }
    }
}

/// Everything the boot structures point at. All addresses are
/// device-visible (IOVA under VT-d) and are checked by [`check_dma`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BootAddrs {
    pub prph_info: u64,
    pub prph_scratch: u64,
    /// The RX completion-ring closed index (`rb_stts`, 2 bytes used).
    pub rb_stts: u64,
    /// The command queue's TFD ring.
    pub cmdq_tfds: u64,
    pub cmdq_size: u32,
    /// The default RX queue's free and used descriptor rings.
    pub rx_free: u64,
    pub rx_used: u64,
    pub num_rbds: u32,
}

/// The firmware image's sections in DMA memory, `(addr, len)` each, in
/// image order: what the scratch's DRAM map points the ROM at.
#[derive(Copy, Clone, Debug)]
pub struct DramMap<'a> {
    pub lmac: &'a [(u64, u64)],
    pub umac: &'a [(u64, u64)],
    pub paging: &'a [(u64, u64)],
}

/// Encode the peripheral scratch. `CSR_HW_REV` truncated to 16 bits is its
/// `mac_id`; the DRAM map takes each section's `(addr, len)` so every entry
/// is checked against the 2^32 rule before it is written.
pub fn encode_prph_scratch(
    hw_rev: u32,
    rb: RbSize,
    rx_free: u64,
    num_rbds: u32,
    map: &DramMap<'_>,
    out: &mut [u8; PRPH_SCRATCH_LEN],
) -> Result<(), RingError> {
    let (lmac, umac, paging) = (map.lmac, map.umac, map.paging);
    if lmac.len() > 64 || umac.len() > 64 || paging.len() > 64 {
        return Err(RingError::TooManyTbs);
    }
    check_dma(rx_free, num_rbds as u64 * RX_FREE_DESC_LEN as u64)?;
    for &(a, l) in lmac.iter().chain(umac).chain(paging) {
        check_dma(a, l)?;
    }
    *out = [0; PRPH_SCRATCH_LEN];
    // version: mac_id, version(0), size in dwords (of the full struct), reserved
    out[0..2].copy_from_slice(&(hw_rev as u16).to_le_bytes());
    out[4..6].copy_from_slice(&((PRPH_SCRATCH_FULL_LEN / 4) as u16).to_le_bytes());
    // control
    let flags = rb.flags() | ctl::MTR_MODE | ctl::MTR_FORMAT_256B;
    out[8..12].copy_from_slice(&flags.to_le_bytes());
    // pnvm_cfg [16..32) and hwm_cfg [32..48) stay zero at boot
    // rbd_cfg: free_rbd_addr
    out[48..56].copy_from_slice(&rx_free.to_le_bytes());
    // uefi_cfg [60..76), step_cfg [76..84) zero
    // fseq_override, step_analog_params, reserved[8]: zero
    let dram = PRPH_CTRL_CFG_LEN + 4 + 4 + 32;
    for (base, list) in [(0usize, umac), (64, lmac), (128, paging)] {
        for (i, (a, _)) in list.iter().enumerate() {
            let o = dram + (base + i) * 8;
            out[o..o + 8].copy_from_slice(&a.to_le_bytes());
        }
    }
    Ok(())
}

/// Offset of `pnvm_cfg` inside the scratch: set after ALIVE.
pub const PRPH_PNVM_CFG_OFF: usize = 16;

/// Write the PNVM base and size into an encoded scratch (after ALIVE).
pub fn set_pnvm(out: &mut [u8; PRPH_SCRATCH_LEN], base: u64, size: u32) -> Result<(), RingError> {
    check_dma(base, size as u64)?;
    out[16..24].copy_from_slice(&base.to_le_bytes());
    out[24..28].copy_from_slice(&size.to_le_bytes());
    Ok(())
}

pub fn encode_ctxt_info_v2(
    a: &BootAddrs,
    out: &mut [u8; CTXT_INFO_V2_LEN],
) -> Result<(), RingError> {
    check_dma(a.prph_info, PRPH_INFO_PAGE as u64)?;
    check_dma(a.prph_scratch, PRPH_SCRATCH_LEN as u64)?;
    check_dma(a.rb_stts, 2)?;
    check_dma(a.cmdq_tfds, a.cmdq_size as u64 * TFD_LEN as u64)?;
    check_dma(a.rx_used, a.num_rbds as u64 * RX_USED_DESC_LEN as u64)?;
    let mtr = tfd_cb_size(a.cmdq_size)?;
    if !a.num_rbds.is_power_of_two() || a.num_rbds < 8 {
        return Err(RingError::BadRingSize { size: a.num_rbds });
    }
    let mcr = a.num_rbds.trailing_zeros() as u16;
    *out = [0; CTXT_INFO_V2_LEN];
    // version, size, config: left zero (as the reference driver does)
    out[8..16].copy_from_slice(&a.prph_info.to_le_bytes());
    out[16..24].copy_from_slice(&a.rb_stts.to_le_bytes()); // cr_head_idx_arr
    out[24..32].copy_from_slice(&(a.prph_info + 2048).to_le_bytes()); // tr_tail
    out[32..40].copy_from_slice(&(a.prph_info + 3072).to_le_bytes()); // cr_tail
    // tr_head [40..48), cr/tr idx arr sizes [48..52): zero
    out[52..60].copy_from_slice(&a.cmdq_tfds.to_le_bytes()); // mtr_base
    out[60..68].copy_from_slice(&a.rx_used.to_le_bytes()); // mcr_base
    out[68..70].copy_from_slice(&mtr.to_le_bytes());
    out[70..72].copy_from_slice(&mcr.to_le_bytes());
    // doorbell/msi vectors, opt sizes, flags [72..88): zero
    out[88..96].copy_from_slice(&a.prph_scratch.to_le_bytes());
    out[96..100].copy_from_slice(&(PRPH_SCRATCH_LEN as u32).to_le_bytes());
    Ok(())
}

/// The handoff registers (`iwl-csr.h` / `ctxt-info-v2.h`).
pub mod csr {
    pub const CTXT_INFO_BOOT_CTRL: u32 = 0x000;
    pub const CTXT_INFO_ADDR: u32 = 0x118;
    pub const IML_DATA_ADDR: u32 = 0x120;
    pub const IML_SIZE_ADDR: u32 = 0x128;
    pub const AUTO_FUNC_BOOT_ENA: u32 = 1 << 1;
}

/// One register write of the kick: `(offset, value, width_bits)`. A
/// `SetBits` write is a read-modify-write that ORs `value` in.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RegWrite {
    W32(u32, u32),
    W64(u32, u64),
    SetBits32(u32, u32),
}

/// The firmware self-load kick, in order: context-info address, IML
/// address, IML size, then the boot-enable bit. (Interrupt enabling for the
/// ALIVE cause is the transport's job and precedes this.)
pub fn kick_plan(ctxt: u64, iml: u64, iml_len: u32) -> Result<[RegWrite; 4], RingError> {
    check_dma(ctxt, CTXT_INFO_V2_LEN as u64)?;
    check_dma(iml, iml_len as u64)?;
    Ok([
        RegWrite::W64(csr::CTXT_INFO_ADDR, ctxt),
        RegWrite::W64(csr::IML_DATA_ADDR, iml),
        RegWrite::W32(csr::IML_SIZE_ADDR, iml_len),
        RegWrite::SetBits32(csr::CTXT_INFO_BOOT_CTRL, csr::AUTO_FUNC_BOOT_ENA),
    ])
}
