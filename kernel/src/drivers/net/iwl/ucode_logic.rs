// SPDX-License-Identifier: MPL-2.0
//! OT-131 item 2: the Intel `.ucode` TLV firmware container, parsed and
//! validated, for the BE211 (SC MAC + WH RF). Pure logic, `core` only, no
//! allocation: path-mounted into `tools/iwl-logic-tests` for host KATs.
//!
//! Written from the container *format* (the public header and TLV framing),
//! not from any driver's code. Facts and constants come from the pinned Linux
//! headers (`torvalds/linux` @ `c3500c5ef648855b0063e763d3847688fe68711d`,
//! `drivers/net/wireless/intel/iwlwifi/fw/file.h`: the 88-byte TLV header,
//! the `(u32 type, u32 length)` TLV with 4-byte padding, the TLV type numbers
//! and the two section separators), read for the layout only.
//!
//! What this does **not** do: interpret firmware *contents*. The firmware
//! licence forbids reverse engineering; this module reads container framing
//! (types, lengths, load addresses, the counts the host must hand the device)
//! and never looks inside a section's payload.
//!
//! The pinned image is `intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode` at
//! `linux-firmware` commit [`PIN_LINUX_FIRMWARE_COMMIT`]. The file itself is
//! **not** in this repository (shipping it needs J.c.'s decision); the host
//! tests use a hand-laid fixture, plus an opt-in check against the real file
//! when a path to it is supplied.

#![allow(dead_code)] // host-oracled core; the kernel loader is a later rung

/// `kernel-firmware/linux-firmware` commit the pin was taken from.
pub const PIN_LINUX_FIRMWARE_COMMIT: &str = "f567178d07c4873df35be4c7ae6bf2f3d289e860";
/// Path of the pinned image inside that tree.
pub const PIN_PATH: &str = "intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode";
/// Exact length of the pinned image, in bytes.
pub const PIN_LEN: usize = 2_140_784;
/// SHA-256 of the pinned image (lower-case hex).
pub const PIN_SHA256: &str = "fe8e4cd484c6bfc402a4ef10c1fd6be31f5cc0067665ebe33c066f2f1dabddc8";

/// `IWL_TLV_UCODE_MAGIC` ("IWL\n" little-endian).
pub const TLV_MAGIC: u32 = 0x0a4c_5749;
/// `struct iwl_tlv_ucode_header`: zero(4) magic(4) human_readable(64)
/// ver(4) build(4) ignore(8).
pub const HEADER_LEN: usize = 88;
/// TLV header: type(4) length(4).
pub const TLV_HDR_LEN: usize = 8;

/// The TLV types this driver acts on (`enum iwl_ucode_tlv_type`).
pub mod ty {
    pub const PROBE_MAX_LEN: u32 = 6;
    pub const FLAGS: u32 = 18;
    pub const SEC_RT: u32 = 19;
    pub const SEC_INIT: u32 = 20;
    pub const DEF_CALIB: u32 = 22;
    pub const PHY_SKU: u32 = 23;
    pub const NUM_OF_CPU: u32 = 27;
    pub const API_CHANGES_SET: u32 = 29;
    pub const ENABLED_CAPABILITIES: u32 = 30;
    pub const N_SCAN_CHANNELS: u32 = 31;
    pub const PAGING: u32 = 32;
    pub const FW_VERSION: u32 = 36;
    pub const CMD_VERSIONS: u32 = 48;
    pub const IML: u32 = 52;
    pub const HW_TYPE: u32 = 58;
    pub const PNVM_VERSION: u32 = 62;
    pub const PNVM_SKU: u32 = 64;
    pub const MEM_DESC: u32 = 7;
    pub const PNVM_DATA: u32 = 74;
}

/// Section-offset sentinel between the LMAC (CPU1) and UMAC (CPU2) images.
pub const SEP_CPU1_CPU2: u32 = 0xFFFF_CCCC;
/// Section-offset sentinel before the paging image.
pub const SEP_PAGING: u32 = 0xAAAA_BBBB;
/// Deprecated in-PNVM separator: a PNVM `SEC_RT` whose first word is this is skipped.
pub const PNVM_SEP: u32 = 0xDDDD_EEEE;

/// Context-info DRAM map: 64 entries per image (`IWL_MAX_DRAM_ENTRY`).
pub const MAX_DRAM_ENTRIES: usize = 64;
/// Each DRAM map entry is "a DRAM chunk of up to 32 KB".
pub const MAX_SECTION_BYTES: usize = 32 * 1024;
/// PNVM chunks per SKU (`IPC_DRAM_MAP_ENTRY_NUM_MAX`).
pub const MAX_PNVM_CHUNKS: usize = 64;

/// Firmware core range the SC family accepts (`cfg/sc.c`: 102..=109).
pub const SC_CORE_MIN: u32 = 102;
pub const SC_CORE_MAX: u32 = 109;

/// Why a container was rejected. Every variant carries the byte offset it
/// was found at, so a refusal on silicon is localised from one log line.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum UcodeError {
    /// Shorter than the 88-byte header.
    TooShort {
        len: usize,
    },
    /// First word non-zero: a v1/v2 (pre-TLV) header, not supported.
    NotTlvFormat {
        first_word: u32,
    },
    BadMagic {
        magic: u32,
    },
    /// Fewer than 8 bytes left but more than 0: a torn TLV header.
    TornTlvHeader {
        at: usize,
    },
    /// A TLV's length runs past the end of the buffer.
    TlvOverrun {
        at: usize,
        ty: u32,
        len: u32,
    },
    /// The TLV fits but its 4-byte padding does not.
    PaddingOverrun {
        at: usize,
        ty: u32,
        len: u32,
    },
    /// A TLV whose fixed size is wrong (`FW_VERSION` must be 12, etc.).
    BadTlvLen {
        at: usize,
        ty: u32,
        len: u32,
    },
    /// A `SEC_RT` shorter than its 4-byte load-offset word.
    SectionNoOffset {
        at: usize,
    },
    /// A section larger than one 32 KiB DRAM chunk.
    SectionTooBig {
        at: usize,
        len: usize,
    },
    /// A section with no payload.
    SectionEmpty {
        at: usize,
    },
    /// More than 64 sections in one image (LMAC, UMAC or paging).
    TooManySections {
        image: Image,
    },
    /// No CPU1/CPU2 separator, so the UMAC image cannot be located.
    NoCpuSeparator,
    /// A separator out of order or repeated.
    SeparatorOrder {
        at: usize,
    },
    /// The LMAC or UMAC image is empty.
    EmptyImage {
        image: Image,
    },
    MissingIml,
    DuplicateTlv {
        at: usize,
        ty: u32,
    },
    /// No `FW_VERSION` TLV.
    MissingVersion,
    /// The core number is outside the SC family's range.
    CoreOutOfRange {
        core: u32,
    },
    /// The header's `ver` disagrees with the `FW_VERSION` TLV.
    VersionMismatch {
        header: u32,
        tlv: u32,
    },
    /// `SEC_INIT` present: this family has a single (regular) image.
    UnexpectedInitImage {
        at: usize,
    },
    /// Embedded PNVM: a TLV before the first `PNVM_SKU`.
    PnvmOrphanTlv {
        at: usize,
        ty: u32,
    },
    /// Embedded PNVM: a block without a `HW_TYPE` or without any chunk.
    PnvmBlockIncomplete {
        sku_at: usize,
    },
    /// Embedded PNVM: more than 64 chunks in one block.
    PnvmTooManyChunks {
        at: usize,
    },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Image {
    Lmac,
    Umac,
    Paging,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

const fn align4(n: usize) -> usize {
    (n + 3) & !3
}

/// The fixed header fields.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Header<'a> {
    /// The NUL-terminated human-readable build string, without the NULs.
    pub human: &'a [u8],
    pub ver: u32,
    pub build: u32,
}

pub fn parse_header(b: &[u8]) -> Result<Header<'_>, UcodeError> {
    if b.len() < HEADER_LEN {
        return Err(UcodeError::TooShort { len: b.len() });
    }
    let zero = le32(b, 0);
    if zero != 0 {
        return Err(UcodeError::NotTlvFormat { first_word: zero });
    }
    let magic = le32(b, 4);
    if magic != TLV_MAGIC {
        return Err(UcodeError::BadMagic { magic });
    }
    let raw = &b[8..72];
    let n = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    Ok(Header {
        human: &raw[..n],
        ver: le32(b, 72),
        build: le32(b, 76),
    })
}

/// One TLV: where its 8-byte header starts, its type, and its payload.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Tlv<'a> {
    pub at: usize,
    pub ty: u32,
    pub data: &'a [u8],
}

/// Walks a TLV stream. `base` is the absolute offset of `buf[0]`, so error
/// offsets are file offsets even for a nested (PNVM) stream. Strict: the
/// stream must end exactly at the end of `buf` (the pinned image does), and a
/// TLV's padding must fit.
pub struct TlvIter<'a> {
    buf: &'a [u8],
    pos: usize,
    base: usize,
    done: bool,
}

impl<'a> TlvIter<'a> {
    pub fn new(buf: &'a [u8], base: usize) -> Self {
        Self {
            buf,
            pos: 0,
            base,
            done: false,
        }
    }
}

impl<'a> Iterator for TlvIter<'a> {
    type Item = Result<Tlv<'a>, UcodeError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let rest = self.buf.len() - self.pos;
        if rest == 0 {
            self.done = true;
            return None;
        }
        let at = self.base + self.pos;
        if rest < TLV_HDR_LEN {
            self.done = true;
            return Some(Err(UcodeError::TornTlvHeader { at }));
        }
        let ty = le32(self.buf, self.pos);
        let len = le32(self.buf, self.pos + 4);
        let avail = rest - TLV_HDR_LEN;
        // `len` is a u32; compare in u64 so a huge length cannot wrap.
        if len as u64 > avail as u64 {
            self.done = true;
            return Some(Err(UcodeError::TlvOverrun { at, ty, len }));
        }
        let len_us = len as usize;
        if align4(len_us) > avail {
            self.done = true;
            return Some(Err(UcodeError::PaddingOverrun { at, ty, len }));
        }
        let start = self.pos + TLV_HDR_LEN;
        let data = &self.buf[start..start + len_us];
        self.pos = start + align4(len_us);
        Some(Ok(Tlv { at, ty, data }))
    }
}

/// The TLV stream of a whole image (after the 88-byte header).
pub fn tlvs(b: &[u8]) -> Result<TlvIter<'_>, UcodeError> {
    parse_header(b)?;
    Ok(TlvIter::new(&b[HEADER_LEN..], HEADER_LEN))
}

/// A byte range in the image: absolute offset and length.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Span {
    pub off: usize,
    pub len: usize,
}

impl Span {
    pub fn of<'a>(&self, b: &'a [u8]) -> &'a [u8] {
        &b[self.off..self.off + self.len]
    }
}

/// Per-image section accounting (what the context info's DRAM map needs).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ImageStats {
    pub count: usize,
    pub bytes: usize,
    /// The largest single section payload.
    pub largest: usize,
}

/// `FW_VERSION` TLV: major (= core), minor, local component.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FwVersion {
    pub major: u32,
    pub minor: u32,
    pub local: u32,
}

/// Everything the loader needs from the container, validated.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ImageInfo {
    pub ver: u32,
    pub build: u32,
    pub version: FwVersion,
    pub lmac: ImageStats,
    pub umac: ImageStats,
    pub paging: ImageStats,
    /// The IML (image loader) blob, handed to the device as-is.
    pub iml: Span,
    /// The embedded PNVM TLV payload, if present.
    pub pnvm: Option<Span>,
    /// The `CMD_VERSIONS` table (4-byte entries), if present.
    pub cmd_versions: Option<Span>,
    /// `PHY_SKU`: the PHY configuration word.
    pub phy_sku: Option<u32>,
    /// `DEF_CALIB`: (ucode type, flow trigger, event trigger).
    pub def_calib: Option<(u32, u32, u32)>,
    pub num_cpus: Option<u32>,
    pub tlv_count: usize,
}

fn put_once<T>(slot: &mut Option<T>, v: T, at: usize, ty: u32) -> Result<(), UcodeError> {
    if slot.is_some() {
        return Err(UcodeError::DuplicateTlv { at, ty });
    }
    *slot = Some(v);
    Ok(())
}

fn fixed(t: &Tlv<'_>, want: usize) -> Result<(), UcodeError> {
    if t.data.len() != want {
        return Err(UcodeError::BadTlvLen {
            at: t.at,
            ty: t.ty,
            len: t.data.len() as u32,
        });
    }
    Ok(())
}

/// Parse and validate the whole container. Total: every input either yields
/// an `ImageInfo` or one `UcodeError`, never a panic.
pub fn validate(b: &[u8]) -> Result<ImageInfo, UcodeError> {
    let hdr = parse_header(b)?;
    let mut info = ImageInfo {
        ver: hdr.ver,
        build: hdr.build,
        ..ImageInfo::default()
    };
    let mut image = Image::Lmac;
    let mut seen_cpu_sep = false;
    let mut version: Option<FwVersion> = None;
    let mut iml: Option<Span> = None;
    let mut pnvm: Option<Span> = None;
    let mut cmdv: Option<Span> = None;
    let mut phy: Option<u32> = None;
    let mut calib: Option<(u32, u32, u32)> = None;
    let mut cpus: Option<u32> = None;

    for t in TlvIter::new(&b[HEADER_LEN..], HEADER_LEN) {
        let t = t?;
        info.tlv_count += 1;
        let payload = t.at + TLV_HDR_LEN;
        match t.ty {
            ty::SEC_RT => {
                if t.data.len() < 4 {
                    return Err(UcodeError::SectionNoOffset { at: t.at });
                }
                let load = le32(t.data, 0);
                match load {
                    SEP_CPU1_CPU2 => {
                        if image != Image::Lmac {
                            return Err(UcodeError::SeparatorOrder { at: t.at });
                        }
                        image = Image::Umac;
                        seen_cpu_sep = true;
                        continue;
                    }
                    SEP_PAGING => {
                        if image != Image::Umac {
                            return Err(UcodeError::SeparatorOrder { at: t.at });
                        }
                        image = Image::Paging;
                        continue;
                    }
                    _ => {}
                }
                let n = t.data.len() - 4;
                if n == 0 {
                    return Err(UcodeError::SectionEmpty { at: t.at });
                }
                if n > MAX_SECTION_BYTES {
                    return Err(UcodeError::SectionTooBig { at: t.at, len: n });
                }
                let s = match image {
                    Image::Lmac => &mut info.lmac,
                    Image::Umac => &mut info.umac,
                    Image::Paging => &mut info.paging,
                };
                if s.count == MAX_DRAM_ENTRIES {
                    return Err(UcodeError::TooManySections { image });
                }
                s.count += 1;
                s.bytes += n;
                s.largest = s.largest.max(n);
            }
            ty::SEC_INIT => return Err(UcodeError::UnexpectedInitImage { at: t.at }),
            ty::IML => {
                if t.data.is_empty() {
                    return Err(UcodeError::BadTlvLen {
                        at: t.at,
                        ty: t.ty,
                        len: 0,
                    });
                }
                let sp = Span {
                    off: payload,
                    len: t.data.len(),
                };
                put_once(&mut iml, sp, t.at, t.ty)?;
            }
            ty::PNVM_DATA => {
                let sp = Span {
                    off: payload,
                    len: t.data.len(),
                };
                put_once(&mut pnvm, sp, t.at, t.ty)?;
            }
            ty::CMD_VERSIONS => {
                if t.data.len() % 4 != 0 {
                    return Err(UcodeError::BadTlvLen {
                        at: t.at,
                        ty: t.ty,
                        len: t.data.len() as u32,
                    });
                }
                let sp = Span {
                    off: payload,
                    len: t.data.len(),
                };
                put_once(&mut cmdv, sp, t.at, t.ty)?;
            }
            ty::FW_VERSION => {
                fixed(&t, 12)?;
                let v = FwVersion {
                    major: le32(t.data, 0),
                    minor: le32(t.data, 4),
                    local: le32(t.data, 8),
                };
                put_once(&mut version, v, t.at, t.ty)?;
            }
            ty::PHY_SKU => {
                fixed(&t, 4)?;
                put_once(&mut phy, le32(t.data, 0), t.at, t.ty)?;
            }
            ty::DEF_CALIB => {
                fixed(&t, 12)?;
                let c = (le32(t.data, 0), le32(t.data, 4), le32(t.data, 8));
                put_once(&mut calib, c, t.at, t.ty)?;
            }
            ty::NUM_OF_CPU => {
                fixed(&t, 4)?;
                put_once(&mut cpus, le32(t.data, 0), t.at, t.ty)?;
            }
            // Every other TLV (capabilities, debug, ini) is accepted and
            // ignored here; later rungs read the ones they need.
            _ => {}
        }
    }

    if !seen_cpu_sep {
        return Err(UcodeError::NoCpuSeparator);
    }
    if info.lmac.count == 0 {
        return Err(UcodeError::EmptyImage { image: Image::Lmac });
    }
    if info.umac.count == 0 {
        return Err(UcodeError::EmptyImage { image: Image::Umac });
    }
    let v = version.ok_or(UcodeError::MissingVersion)?;
    if v.major < SC_CORE_MIN || v.major > SC_CORE_MAX {
        return Err(UcodeError::CoreOutOfRange { core: v.major });
    }
    if hdr.ver != v.major {
        return Err(UcodeError::VersionMismatch {
            header: hdr.ver,
            tlv: v.major,
        });
    }
    info.version = v;
    info.iml = iml.ok_or(UcodeError::MissingIml)?;
    if let Some(p) = pnvm {
        pnvm_check(b, p)?;
    }
    info.pnvm = pnvm;
    info.cmd_versions = cmdv;
    info.phy_sku = phy;
    info.def_calib = calib;
    info.num_cpus = cpus;
    Ok(info)
}

/// One `CMD_VERSIONS` entry.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CmdVersion {
    pub cmd: u8,
    pub group: u8,
    pub cmd_ver: u8,
    pub notif_ver: u8,
}

/// Look up a command's declared versions in the image's table. `None` means
/// the image does not declare it; a pinned-image host then refuses the
/// command rather than guessing a layout.
pub fn cmd_version(b: &[u8], table: Span, group: u8, cmd: u8) -> Option<CmdVersion> {
    let t = table.of(b);
    t.chunks_exact(4).find_map(|e| {
        (e[0] == cmd && e[1] == group).then_some(CmdVersion {
            cmd: e[0],
            group: e[1],
            cmd_ver: e[2],
            notif_ver: e[3],
        })
    })
}

/// The section load addresses and payload spans, in image order, without
/// allocation: calls `f(image, index, load_addr, payload_span)` for each.
pub fn for_each_section(
    b: &[u8],
    mut f: impl FnMut(Image, usize, u32, Span),
) -> Result<(), UcodeError> {
    let mut image = Image::Lmac;
    let mut idx = 0usize;
    for t in tlvs(b)? {
        let t = t?;
        if t.ty != ty::SEC_RT {
            continue;
        }
        if t.data.len() < 4 {
            return Err(UcodeError::SectionNoOffset { at: t.at });
        }
        let load = le32(t.data, 0);
        match load {
            SEP_CPU1_CPU2 => {
                image = Image::Umac;
                idx = 0;
            }
            SEP_PAGING => {
                image = Image::Paging;
                idx = 0;
            }
            _ => {
                let sp = Span {
                    off: t.at + TLV_HDR_LEN + 4,
                    len: t.data.len() - 4,
                };
                f(image, idx, load, sp);
                idx += 1;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The embedded PNVM (`PNVM_DATA` payload): a TLV stream of SKU blocks.
// Each block: `PNVM_SKU` (12 bytes: sku_id[3]) then, until the next
// `PNVM_SKU`, `HW_TYPE` (u16 mac type, u16 rf type, ...), `PNVM_VERSION`
// (u32) and `SEC_RT` chunks (u32 offset word, then the chunk bytes).
// The device's ALIVE reports its sku_id; the host loads the block whose
// SKU and HW type both match, or nothing.
// ---------------------------------------------------------------------------

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PnvmError {
    Tlv(UcodeError),
    /// A `PNVM_SKU` TLV shorter than 12 bytes.
    BadSkuLen {
        at: usize,
    },
    /// A block with more than 64 chunks.
    TooManyChunks {
        at: usize,
    },
    /// The ALIVE sku_id is all-zero: the device asks for no PNVM.
    NoSkuRequested,
    /// No block matched both the SKU and the HW type.
    NoMatch,
}

impl From<UcodeError> for PnvmError {
    fn from(e: UcodeError) -> Self {
        PnvmError::Tlv(e)
    }
}

/// The selected PNVM block.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PnvmSelection {
    /// File offset of the block's `PNVM_SKU` TLV header.
    pub sku_at: usize,
    pub version: Option<u32>,
    pub chunks: [Span; MAX_PNVM_CHUNKS],
    pub n_chunks: usize,
}

impl PnvmSelection {
    pub fn total_bytes(&self) -> usize {
        self.chunks[..self.n_chunks].iter().map(|s| s.len).sum()
    }
}

/// One SKU block as listed by [`pnvm_blocks`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PnvmBlock {
    pub sku_at: usize,
    pub sku: [u32; 3],
    pub hw: Option<(u16, u16)>,
    pub version: Option<u32>,
    pub n_chunks: usize,
    pub chunk_bytes: usize,
}

/// The fixed payload lengths inside the embedded PNVM. `HW_TYPE` carries
/// the MAC type and RF type (2 × u16) that are read; the pinned image's
/// `HW_TYPE` TLVs are 12 bytes (those two fields, then two more words), so
/// exactly 4 or 12 is accepted.
pub const PNVM_SKU_LEN: usize = 12;
pub const PNVM_VERSION_LEN: usize = 4;
pub fn hw_type_len_ok(n: usize) -> bool {
    n == 4 || n == 12
}

/// Validate the whole embedded PNVM stream, to its end, before anything
/// reads it: strict TLV framing (as for the outer stream), a `PNVM_SKU` first,
/// the fixed lengths above, every chunk 1 byte to 32 KiB, at most 64 chunks
/// per block, and every block with a `HW_TYPE` and at least one chunk.
/// Returns the number of blocks. [`validate`] runs this; [`pnvm_blocks`] and
/// [`pnvm_select`] run it again, so neither acts on an unchecked stream.
pub fn pnvm_check(b: &[u8], pnvm: Span) -> Result<usize, UcodeError> {
    let mut blocks = 0usize;
    // (sku_at, has_hw, chunks) of the open block
    let mut cur: Option<(usize, bool, usize)> = None;
    let close = |c: Option<(usize, bool, usize)>| -> Result<(), UcodeError> {
        match c {
            Some((sku_at, hw, n)) if !hw || n == 0 => {
                Err(UcodeError::PnvmBlockIncomplete { sku_at })
            }
            _ => Ok(()),
        }
    };
    let bad = |t: &Tlv<'_>| UcodeError::BadTlvLen {
        at: t.at,
        ty: t.ty,
        len: t.data.len() as u32,
    };
    for t in TlvIter::new(pnvm.of(b), pnvm.off) {
        let t = t?;
        if t.ty == ty::PNVM_SKU {
            if t.data.len() != PNVM_SKU_LEN {
                return Err(bad(&t));
            }
            close(cur.take())?;
            cur = Some((t.at, false, 0));
            blocks += 1;
            continue;
        }
        let Some(c) = cur.as_mut() else {
            return Err(UcodeError::PnvmOrphanTlv { at: t.at, ty: t.ty });
        };
        match t.ty {
            ty::HW_TYPE => {
                if !hw_type_len_ok(t.data.len()) {
                    return Err(bad(&t));
                }
                c.1 = true;
            }
            ty::PNVM_VERSION if t.data.len() != PNVM_VERSION_LEN => return Err(bad(&t)),
            ty::SEC_RT => {
                if t.data.len() < 4 {
                    return Err(UcodeError::SectionNoOffset { at: t.at });
                }
                if le32(t.data, 0) == PNVM_SEP {
                    continue;
                }
                let n = t.data.len() - 4;
                if n == 0 {
                    return Err(UcodeError::SectionEmpty { at: t.at });
                }
                if n > MAX_SECTION_BYTES {
                    return Err(UcodeError::SectionTooBig { at: t.at, len: n });
                }
                if c.2 == MAX_PNVM_CHUNKS {
                    return Err(UcodeError::PnvmTooManyChunks { at: t.at });
                }
                c.2 += 1;
            }
            // Other TLV types (e.g. MEM_DESC) are framed and skipped.
            _ => {}
        }
    }
    close(cur)?;
    Ok(blocks)
}

/// Walk the blocks of a PNVM payload. `pnvm` is the span from
/// [`ImageInfo::pnvm`]; `f` sees each block in order.
pub fn pnvm_blocks(b: &[u8], pnvm: Span, mut f: impl FnMut(PnvmBlock)) -> Result<(), PnvmError> {
    pnvm_check(b, pnvm)?;
    let mut cur: Option<PnvmBlock> = None;
    for t in TlvIter::new(pnvm.of(b), pnvm.off) {
        let t = t?;
        match t.ty {
            ty::PNVM_SKU => {
                if t.data.len() < 12 {
                    return Err(PnvmError::BadSkuLen { at: t.at });
                }
                if let Some(blk) = cur.take() {
                    f(blk);
                }
                cur = Some(PnvmBlock {
                    sku_at: t.at,
                    sku: [le32(t.data, 0), le32(t.data, 4), le32(t.data, 8)],
                    hw: None,
                    version: None,
                    n_chunks: 0,
                    chunk_bytes: 0,
                });
            }
            ty::HW_TYPE if t.data.len() >= 4 => {
                if let Some(blk) = cur.as_mut() {
                    // The first HW_TYPE in a block counts.
                    if blk.hw.is_none() {
                        blk.hw = Some((le16(t.data, 0), le16(t.data, 2)));
                    }
                }
            }
            ty::PNVM_VERSION if t.data.len() >= 4 => {
                if let Some(blk) = cur.as_mut() {
                    blk.version = Some(le32(t.data, 0));
                }
            }
            ty::SEC_RT => {
                if let Some(blk) = cur.as_mut() {
                    if t.data.len() < 4 {
                        return Err(UcodeError::SectionNoOffset { at: t.at }.into());
                    }
                    if le32(t.data, 0) == PNVM_SEP {
                        continue;
                    }
                    if blk.n_chunks == MAX_PNVM_CHUNKS {
                        return Err(PnvmError::TooManyChunks { at: t.at });
                    }
                    blk.n_chunks += 1;
                    blk.chunk_bytes += t.data.len() - 4;
                }
            }
            _ => {}
        }
    }
    if let Some(blk) = cur {
        f(blk);
    }
    Ok(())
}

/// Select the PNVM block for a device: `sku` from ALIVE, `mac_type` =
/// `CSR_HW_REV` bits 15:4, `rf_type` = `CSR_HW_RF_ID` bits 23:12. First
/// block whose SKU matches exactly, whose HW type matches, and which has at
/// least one chunk, wins.
pub fn pnvm_select(
    b: &[u8],
    pnvm: Span,
    sku: [u32; 3],
    mac_type: u16,
    rf_type: u16,
) -> Result<PnvmSelection, PnvmError> {
    if sku == [0, 0, 0] {
        return Err(PnvmError::NoSkuRequested);
    }
    pnvm_check(b, pnvm)?;
    let mut sel = PnvmSelection {
        sku_at: 0,
        version: None,
        chunks: [Span::default(); MAX_PNVM_CHUNKS],
        n_chunks: 0,
    };
    let mut in_match = false;
    let mut hw_ok = false;
    let mut found = false;
    for t in TlvIter::new(pnvm.of(b), pnvm.off) {
        let t = t?;
        if found {
            break;
        }
        match t.ty {
            ty::PNVM_SKU => {
                if t.data.len() < 12 {
                    return Err(PnvmError::BadSkuLen { at: t.at });
                }
                if in_match && hw_ok && sel.n_chunks > 0 {
                    found = true;
                    break;
                }
                let s = [le32(t.data, 0), le32(t.data, 4), le32(t.data, 8)];
                in_match = s == sku;
                hw_ok = false;
                sel.sku_at = t.at;
                sel.version = None;
                sel.n_chunks = 0;
            }
            _ if !in_match => {}
            ty::HW_TYPE
                if t.data.len() >= 4
                    && le16(t.data, 0) == mac_type
                    && le16(t.data, 2) == rf_type =>
            {
                hw_ok = true;
            }
            ty::PNVM_VERSION if t.data.len() >= 4 => sel.version = Some(le32(t.data, 0)),
            ty::SEC_RT => {
                if t.data.len() < 4 {
                    return Err(UcodeError::SectionNoOffset { at: t.at }.into());
                }
                if le32(t.data, 0) == PNVM_SEP {
                    continue;
                }
                if sel.n_chunks == MAX_PNVM_CHUNKS {
                    return Err(PnvmError::TooManyChunks { at: t.at });
                }
                sel.chunks[sel.n_chunks] = Span {
                    off: t.at + TLV_HDR_LEN + 4,
                    len: t.data.len() - 4,
                };
                sel.n_chunks += 1;
            }
            _ => {}
        }
    }
    if found || (in_match && hw_ok && sel.n_chunks > 0) {
        Ok(sel)
    } else {
        Err(PnvmError::NoMatch)
    }
}
