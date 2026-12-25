// SPDX-License-Identifier: MPL-2.0
//! OT-123 (docs/THINK-2026-12-04-lenovo-80e3-bringup.md §5 items 2(a), 5): the
//! boot-identity lines, printed once the fb progress console is up so a photo
//! of the screen carries them. Pure formatting over raw CPUID words and the
//! Limine framebuffer fields; host-tested by `tools/boot-identity-logic-tests`. Printed by
//! `fb::log_identity`, from `progress::start`.
//!
//! - `cpu:` names the vendor, family/model/stepping and the feature bits the
//!   THINK's audit turns on (x2APIC, TSC-deadline, RDRAND, SMEP/SMAP, XSAVE,
//!   AVX/AVX2, invariant TSC), so a photo from an unknown machine says which
//!   CPU paths the kernel took.
//! - `fb:` names the mode, pitch, depth and colour masks, and says plainly
//!   when the layout is not the x8r8g8b8 (`0x00RRGGBB` in a `u32`) every fb
//!   writer assumes: colours would then be wrong, but the boot goes on.

use core::fmt;

/// Raw CPUID words the `cpu:` line is built from. Leaves the CPU doesn't
/// have are `None` (leaf 7 needs max basic leaf ≥ 7; 0x8000_0007 needs max
/// extended leaf ≥ 0x8000_0007).
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuWords {
    /// Leaf 0: EAX (max basic leaf), EBX, EDX, ECX (the vendor string).
    pub leaf0: [u32; 4],
    /// Leaf 1: EAX (signature), ECX, EDX.
    pub leaf1: [u32; 3],
    /// Leaf 7 subleaf 0: EBX.
    pub leaf7_ebx: Option<u32>,
    /// Leaf 0x8000_0007: EDX.
    pub ext7_edx: Option<u32>,
}

/// Family, model and stepping from CPUID.01H:EAX. The extended family is
/// added when the base family is 0xF; the extended model is added when the
/// base family is 0x6 or 0xF (Intel SDM Vol. 2 CPUID; AMD APM Vol. 3).
pub fn signature(eax1: u32) -> (u32, u32, u32) {
    let stepping = eax1 & 0xf;
    let base_model = (eax1 >> 4) & 0xf;
    let base_family = (eax1 >> 8) & 0xf;
    let ext_model = (eax1 >> 16) & 0xf;
    let ext_family = (eax1 >> 20) & 0xff;
    let family = if base_family == 0xf {
        base_family + ext_family
    } else {
        base_family
    };
    let model = if base_family == 0x6 || base_family == 0xf {
        (ext_model << 4) | base_model
    } else {
        base_model
    };
    (family, model, stepping)
}

fn vendor(leaf0: &[u32; 4]) -> &'static str {
    match (leaf0[1], leaf0[2], leaf0[3]) {
        (0x756e_6547, 0x4965_6e69, 0x6c65_746e) => "GenuineIntel",
        (0x6874_7541, 0x6974_6e65, 0x444d_4163) => "AuthenticAMD",
        _ => "other",
    }
}

fn bit(word: u32, n: u32) -> u8 {
    ((word >> n) & 1) as u8
}

/// `Display` for the `build:` line printed just before `cpu:` (without the
/// `[ kernel ]` prefix): the kernel's build id (`NEO_BUILD_ID`), so a photo of
/// the screen names the exact image. The banner prints it too, but before the
/// progress console starts mirroring.
pub struct BuildLine<'a>(pub &'a str);

impl fmt::Display for BuildLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "build: id={}", self.0)
    }
}

/// `Display` for the `cpu:` line (without the `[ kernel ]` prefix).
pub struct CpuLine(pub CpuWords);

impl fmt::Display for CpuLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let w = self.0;
        let (family, model, stepping) = signature(w.leaf1[0]);
        let ecx1 = w.leaf1[1];
        write!(
            f,
            "cpu: vendor={} family={:#x} model={:#x} stepping={} maxleaf={:#x} x2apic={} tsc-deadline={} rdrand={} xsave={} avx={}",
            vendor(&w.leaf0),
            family,
            model,
            stepping,
            w.leaf0[0],
            bit(ecx1, 21),
            bit(ecx1, 24),
            bit(ecx1, 30),
            bit(ecx1, 26),
            bit(ecx1, 28),
        )?;
        match w.leaf7_ebx {
            Some(b) => write!(
                f,
                " avx2={} smep={} smap={} rdseed={}",
                bit(b, 5),
                bit(b, 7),
                bit(b, 20),
                bit(b, 18)
            )?,
            None => write!(f, " leaf7=none")?,
        }
        match w.ext7_edx {
            Some(d) => write!(f, " invtsc={}", bit(d, 8)),
            None => write!(f, " invtsc=?"),
        }
    }
}

/// The Limine framebuffer fields the `fb:` line reports.
#[derive(Clone, Copy, Debug, Default)]
pub struct FbMode {
    pub width: u64,
    pub height: u64,
    pub pitch: u64,
    pub bpp: u16,
    /// (size, shift) for red, green, blue.
    pub red: (u8, u8),
    pub green: (u8, u8),
    pub blue: (u8, u8),
}

impl FbMode {
    /// The layout every fb writer assumes: 32 bpp, `0x00RRGGBB` in a `u32`.
    pub fn is_xrgb8888(&self) -> bool {
        self.bpp == 32 && self.red == (8, 16) && self.green == (8, 8) && self.blue == (8, 0)
    }
}

/// `Display` for the `fb:` line (without the `[ kernel ]` prefix).
pub struct FbLine(pub FbMode);

impl fmt::Display for FbLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.0;
        write!(
            f,
            "fb: {}x{} pitch={} ({} px) bpp={} r={}@{} g={}@{} b={}@{}",
            m.width,
            m.height,
            m.pitch,
            if m.bpp >= 8 {
                m.pitch / (m.bpp as u64 / 8)
            } else {
                0
            },
            m.bpp,
            m.red.0,
            m.red.1,
            m.green.0,
            m.green.1,
            m.blue.0,
            m.blue.1,
        )?;
        if m.is_xrgb8888() {
            write!(f, " layout=xrgb8888")
        } else {
            write!(f, " layout=OTHER (colours will be wrong; we draw xrgb8888)")
        }
    }
}

/// Review #140, item 2: the order `fb::init` takes its steps in, so a mode we
/// can't draw on is still named on screen before the boot stops. `fb::init`
/// runs exactly these steps; `tools/boot-identity-logic-tests` pins them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitStep {
    /// Keep the mode for the `fb:` line (`log_identity` prints it later).
    RecordMode,
    /// Draw the `fb:` line and [`RefusalLine`] straight into the framebuffer
    /// with [`draw_text`], which works at any depth, and print both.
    ShowRefusal,
    /// Stop the boot: the existing 32-bpp assertion, now after the lines.
    Refuse,
    /// Go on and bring the framebuffer up as before.
    Continue,
}

/// The only depth every fb writer handles: `u32` pixels.
pub const SUPPORTED_BPP: u16 = 32;

pub const fn init_plan(bpp: u16) -> &'static [InitStep] {
    if bpp == SUPPORTED_BPP {
        &[InitStep::RecordMode, InitStep::Continue]
    } else {
        &[
            InitStep::RecordMode,
            InitStep::ShowRefusal,
            InitStep::Refuse,
        ]
    }
}

/// The second line drawn for a mode we refuse.
pub struct RefusalLine(pub FbMode);

impl fmt::Display for RefusalLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "fb: REFUSED bpp={} - this kernel draws {}-bpp only; boot stops here",
            self.0.bpp, SUPPORTED_BPP
        )
    }
}

/// Draw `text` as text row `row` (16 px per row) at the left edge of a
/// framebuffer of any depth from 8 bpp up, through `put(byte_offset, value)`.
/// A lit pixel sets all its bytes to 0xFF and an unlit one to 0x00: white
/// and black in every RGB layout, so no mask is needed. Characters past the
/// right edge and rows past the bottom are clipped. `glyph` gives 16 rows
/// of 8 pixels, MSB on the left (the kernel's `font::glyph`).
pub fn draw_text(
    mode: FbMode,
    row: usize,
    text: &str,
    glyph: impl Fn(char) -> [u8; 16],
    mut put: impl FnMut(usize, u8),
) {
    let bytes_pp = (mode.bpp as usize) / 8;
    if bytes_pp == 0 {
        return;
    }
    let (width, height, pitch) = (
        mode.width as usize,
        mode.height as usize,
        mode.pitch as usize,
    );
    let cols = width / 8;
    for (col, c) in text.chars().take(cols).enumerate() {
        let rows = glyph(c);
        for (dy, bits) in rows.iter().enumerate() {
            let y = row * 16 + dy;
            if y >= height {
                return;
            }
            for dx in 0..8 {
                let lit = bits & (0x80 >> dx) != 0;
                let at = y * pitch + (col * 8 + dx) * bytes_pp;
                for b in 0..bytes_pp {
                    put(at + b, if lit { 0xFF } else { 0x00 });
                }
            }
        }
    }
}

/// A fixed line buffer for formatting before the heap exists (the refusal is
/// drawn from `fb::init`). Text past its capacity is cut, never an error.
pub struct LineBuf {
    bytes: [u8; 160],
    len: usize,
}

impl LineBuf {
    pub const fn new() -> Self {
        Self {
            bytes: [0; 160],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        // Only whole `str`s are written, cut at a char boundary.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl Default for LineBuf {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Write for LineBuf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = self.bytes.len() - self.len;
        let mut take = s.len().min(room);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        self.bytes[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}
