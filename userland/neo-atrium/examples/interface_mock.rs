// SPDX-License-Identifier: MPL-2.0
//! OT-127 Phase 1: the look-and-feel options for J.c., drawn with the Atrium's
//! own code (the Threshold backdrop, the cached region blur, the glass formula
//! and trust-state table, the rounded-rect coverage, and neo-text's Inter and
//! Plex faces). Host only; nothing here ships in an image.
//!
//! `cargo run -p neo-atrium --example interface_mock -- <out-dir>` writes one
//! binary PPM per picture; `docs/design/interface-2026-12-04/README.md` says
//! how they were turned into the PNGs in the THINK.

// Mock-up drawing helpers take a box and a style; a struct per call adds nothing.
#![allow(clippy::too_many_arguments)]

use neo_atrium::backdrop::Backdrop;
use neo_atrium::blur::blur_region;
use neo_atrium::material::{ELECTRIC_BLUE, INACTIVE_BLUE, MAGENTA, TrustState, glass};
use neo_atrium::shape::RoundRect;
use neo_atrium::wide::{Wide, dither, mix, widen};
use neo_text::fonts::{INTER_REGULAR, PLEX_MONO_REGULAR};
use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};

const W: usize = 1600;
const H: usize = 900;
const TEXT: u32 = 0x00FF_FFFF;
const TEXT2: u32 = 0x00C8_CDD2;
const TEXT3: u32 = 0x0084_8FAE;
const UNDO_GOLD: u32 = 0x00F2_C14E;

struct Img {
    px: Vec<u32>,
    bd: Backdrop,
}

impl Img {
    /// The Threshold backdrop; `arthur` scales its central light (0 = rest).
    fn new(arthur: u32) -> Self {
        let mut bd = Backdrop::new(W, H);
        for c in 0..3 {
            bd.lights[0].peak[c] = bd.lights[0].peak[c] * (100 + arthur) / 100;
            bd.rings[0].peak[c] = bd.rings[0].peak[c] * (100 + arthur / 2) / 100;
        }
        let mut px = vec![0u32; W * H];
        for y in 0..H {
            for x in 0..W {
                px[y * W + x] = dither(bd.pixel(x, y), x, y);
            }
        }
        Self { px, bd }
    }

    fn blend(&mut self, x: usize, y: usize, color: u32, a: u32) {
        if x < W && y < H && a > 0 {
            let p = &mut self.px[y * W + x];
            *p = dither(mix(widen(color), widen(*p), a.min(255)), x, y);
        }
    }

    /// A glass panel in `state`, over the blurred backdrop (as the WM draws it).
    fn glass(&mut self, x: usize, y: usize, w: usize, h: usize, r: usize, state: TrustState) {
        let t = state.tint();
        let bd = self.bd;
        let blurred = blur_region(|sx, sy| bd.pixel(sx, sy), W, H, (x, y, w, h));
        let rr = RoundRect::new(x, y, w, h, r);
        for py in y..(y + h).min(H) {
            for px in x..(x + w).min(W) {
                let c = rr.coverage(px, py);
                if c > 0 {
                    let g = glass(blurred.at(px, py), t.frost, t.vibrancy, t.vibrancy_color);
                    let below: Wide = widen(self.px[py * W + px]);
                    self.px[py * W + px] = dither(mix(g, below, c), px, py);
                }
            }
        }
        self.outline(x, y, w, h, r, 0x00FF_FFFF, 40, 0);
    }

    /// An opaque content floor inside a panel.
    fn floor(&mut self, x: usize, y: usize, w: usize, h: usize, r: usize, color: u32, a: u32) {
        let rr = RoundRect::new(x, y, w, h, r);
        for py in y..(y + h).min(H) {
            for px in x..(x + w).min(W) {
                let c = rr.coverage(px, py) * a / 255;
                self.blend(px, py, color, c);
            }
        }
    }

    /// A one-pixel ring; `dash` = 0 solid, else the on/off period (on = 6/10).
    fn outline(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        r: usize,
        color: u32,
        a: u32,
        dash: usize,
    ) {
        let outer = RoundRect::new(x, y, w, h, r);
        let inner = outer.inset1();
        for py in y..(y + h).min(H) {
            for px in x..(x + w).min(W) {
                let c = outer
                    .coverage(px, py)
                    .saturating_sub(inner.coverage(px, py));
                if c == 0 {
                    continue;
                }
                if dash > 0 {
                    let along = if py <= y + 1 || py + 2 >= y + h {
                        px
                    } else {
                        py
                    };
                    if along % dash >= dash * 6 / 10 {
                        continue;
                    }
                }
                self.blend(px, py, color, c * a / 255);
            }
        }
    }

    /// A Cap Halo outside the panel, its form from the trust-state table.
    fn halo(&mut self, x: usize, y: usize, w: usize, h: usize, r: usize, state: TrustState) {
        let (hx, hy, hw, hh) = (x - 6, y - 6, w + 12, h + 12);
        match state {
            TrustState::Owned | TrustState::UndoArmed => {
                self.outline(hx, hy, hw, hh, r + 6, ELECTRIC_BLUE, 200, 0);
                for (cx, cy) in [
                    (hx, hy),
                    (hx + hw - 12, hy),
                    (hx, hy + hh - 3),
                    (hx + hw - 12, hy + hh - 3),
                ] {
                    self.rect(cx, cy, 12, 3, ELECTRIC_BLUE, 255);
                }
            }
            TrustState::Tethered => self.outline(hx, hy, hw, hh, r + 6, ELECTRIC_BLUE, 190, 10),
            TrustState::Denied => {
                self.outline(hx, hy, hw, hh, r + 6, MAGENTA, 160, 0);
                self.rect(x - 6, y + 10, 4, h - 20, MAGENTA, 230);
            }
            TrustState::Untrusted => self.outline(hx, hy, hw, hh, r + 6, 0x00A0_A6B4, 150, 4),
        }
    }

    /// The Undo Shadow: the one drop shadow, warm, below and right. Drawn
    /// before the glass, so only the part outside the panel shows.
    fn undo_shadow(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let (sx, sy, spread) = (x as f32 + 14.0, y as f32 + 18.0, 30.0f32);
        let (ex, ey) = (sx + w as f32, sy + h as f32);
        for py in y..((ey + spread) as usize).min(H) {
            for px in x..((ex + spread) as usize).min(W) {
                let (fx, fy) = (px as f32, py as f32);
                let dx = (sx - fx).max(fx - ex).max(0.0);
                let dy = (sy - fy).max(fy - ey).max(0.0);
                let d = (dx * dx + dy * dy).sqrt() / spread;
                if d < 1.0 {
                    self.blend(px, py, UNDO_GOLD, ((1.0 - d).powi(2) * 0.32 * 255.0) as u32);
                }
            }
        }
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: u32, a: u32) {
        for py in y..y + h {
            for px in x..x + w {
                self.blend(px, py, color, a);
            }
        }
    }

    /// An anti-aliased segment of width `wd`.
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, wd: f32, color: u32, a: f32) {
        let (minx, maxx) = (x0.min(x1) - wd - 1.0, x0.max(x1) + wd + 1.0);
        let (miny, maxy) = (y0.min(y1) - wd - 1.0, y0.max(y1) + wd + 1.0);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for py in miny.max(0.0) as usize..(maxy as usize).min(H) {
            for px in minx.max(0.0) as usize..(maxx as usize).min(W) {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                let t = (((fx - x0) * dx + (fy - y0) * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (x0 + t * dx - fx, y0 + t * dy - fy);
                let d = (qx * qx + qy * qy).sqrt();
                let cov = (wd / 2.0 + 0.5 - d).clamp(0.0, 1.0);
                self.blend(px, py, color, (cov * a * 255.0) as u32);
            }
        }
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32, color: u32, a: f32) {
        for py in (cy - r - 1.0).max(0.0) as usize..((cy + r + 2.0) as usize).min(H) {
            for px in (cx - r - 1.0).max(0.0) as usize..((cx + r + 2.0) as usize).min(W) {
                let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
                let cov = (r + 0.5 - d).clamp(0.0, 1.0);
                self.blend(px, py, color, (cov * a * 255.0) as u32);
            }
        }
    }

    /// A soft radial light (Arthur's presence, the liveness glow).
    fn glow(&mut self, cx: f32, cy: f32, r: f32, color: u32, a: f32) {
        for py in (cy - r).max(0.0) as usize..((cy + r) as usize).min(H) {
            for px in (cx - r).max(0.0) as usize..((cx + r) as usize).min(W) {
                let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt() / r;
                if d < 1.0 {
                    let f = (1.0 - d) * (1.0 - d);
                    self.blend(px, py, color, (f * a * 255.0) as u32);
                }
            }
        }
    }

    fn text(&mut self, face: &[u8], size: f32, s: &str, x: f32, baseline: i32, color: u32) -> f32 {
        let Some(mut font) = Font::from_bytes(face) else {
            return 0.0;
        };
        if let Some(mut canvas) = Canvas::new(&mut self.px, W, H, W) {
            let clip = neo_text::Rect::new(0, 0, W as i32, H as i32);
            draw_line(&mut canvas, &mut font, size, s, x, baseline, color, clip);
        }
        measure(&font, size, s)
    }

    fn sans(&mut self, size: f32, s: &str, x: f32, baseline: i32, color: u32) -> f32 {
        self.text(INTER_REGULAR, size, s, x, baseline, color)
    }

    fn mono(&mut self, size: f32, s: &str, x: f32, baseline: i32, color: u32) -> f32 {
        self.text(PLEX_MONO_REGULAR, size, s, x, baseline, color)
    }

    /// A caption plate (top-left) naming the option, outside the design itself.
    fn caption(&mut self, title: &str, sub: &str) {
        self.floor(16, 16, 560, 58, 10, 0x0000_0000, 150);
        self.sans(17.0, title, 30.0, 40, TEXT);
        self.sans(13.0, sub, 30.0, 62, TEXT2);
    }

    fn write(&self, dir: &str, name: &str) {
        let mut out = format!("P6\n{W} {H}\n255\n").into_bytes();
        for p in &self.px {
            out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
        }
        let path = format!("{dir}/{name}.ppm");
        std::fs::write(&path, out).unwrap_or_else(|e| panic!("write {path}: {e}"));
    }
}

/// One cap-surface: glass, halo, title with its grant, and body lines.
fn surface(
    img: &mut Img,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    state: TrustState,
    title: &str,
    grant: &str,
    body: &[&str],
    mono: bool,
) {
    if state == TrustState::UndoArmed {
        img.undo_shadow(x, y, w, h);
    }
    img.glass(x, y, w, h, 14, state);
    img.halo(x, y, w, h, 14, state);
    let tw = img.sans(15.0, title, x as f32 + 16.0, y as i32 + 26, TEXT);
    let gcol = match state {
        TrustState::Denied => 0x00FF_7AD9,
        TrustState::Untrusted => TEXT3,
        _ => 0x009C_C4FF,
    };
    img.sans(12.0, grant, x as f32 + 24.0 + tw, y as i32 + 26, gcol);
    img.floor(x + 8, y + 40, w - 16, h - 48, 9, 0x000A_0E27, 215);
    for (i, line) in body.iter().enumerate() {
        let bl = y as i32 + 66 + i as i32 * 22;
        if mono {
            img.mono(13.0, line, x as f32 + 22.0, bl, TEXT2);
        } else {
            img.sans(14.0, line, x as f32 + 22.0, bl, TEXT2);
        }
    }
}

const INTENT: &str = "Tidy my Downloads: put the PDFs in Papers";
const TURN: &str = "Arthur: I'll move 14 PDFs into Papers. You can undo it.";

/// The undo trail as a ribbon of beads, newest on the right; `armed` = last.
fn ribbon(img: &mut Img, x: f32, y: f32, w: f32, beads: &[&str], scrub: usize) {
    img.line(x, y, x + w, y, 2.0, 0x009C_C4FF, 0.45);
    let step = w / (beads.len() as f32 - 1.0).max(1.0);
    for (i, label) in beads.iter().enumerate() {
        let bx = x + step * i as f32;
        let last = i + 1 == beads.len();
        let col = if last { UNDO_GOLD } else { ELECTRIC_BLUE };
        img.disc(bx, y, if last { 7.0 } else { 5.5 }, col, 1.0);
        let lw = measure(
            &Font::from_bytes(INTER_REGULAR).expect("inter"),
            12.0,
            label,
        );
        img.sans(
            12.0,
            label,
            bx - lw / 2.0,
            y as i32 + 26,
            if i <= scrub { TEXT2 } else { TEXT3 },
        );
    }
    let sx = x + step * scrub as f32;
    img.line(sx, y - 16.0, sx, y + 8.0, 2.0, TEXT, 0.9);
    img.disc(sx, y - 18.0, 4.0, TEXT, 1.0);
}

const BEADS: [&str; 4] = ["asked", "opened Downloads", "made Papers", "moved 14 PDFs"];

/// Q1-A: the constellation. The intent is a line of light; its surfaces float
/// around it in the open room, each tethered to it.
fn q1_constellation(dir: &str) {
    let mut img = Img::new(25);
    let (ax, ay) = (800.0, 176.0);
    img.glow(ax, ay, 260.0, ELECTRIC_BLUE, 0.18);
    let iw = measure(
        &Font::from_bytes(INTER_REGULAR).expect("inter"),
        30.0,
        INTENT,
    );
    img.sans(30.0, INTENT, ax - iw / 2.0, 170, TEXT);
    img.line(
        ax - iw / 2.0,
        ay + 14.0,
        ax + iw / 2.0,
        ay + 14.0,
        1.5,
        ELECTRIC_BLUE,
        0.8,
    );
    let tw = measure(&Font::from_bytes(INTER_REGULAR).expect("inter"), 16.0, TURN);
    img.sans(16.0, TURN, ax - tw / 2.0, 222, TEXT2);
    let s = [
        (140usize, 300usize, 420usize, 300usize),
        (620, 330, 360, 250),
        (1040, 300, 420, 300),
    ];
    for &(x, y, w, _) in &s {
        img.line(
            ax,
            ay + 60.0,
            x as f32 + w as f32 / 2.0,
            y as f32 - 8.0,
            1.2,
            ELECTRIC_BLUE,
            0.5,
        );
    }
    surface(
        &mut img,
        s[0].0,
        s[0].1,
        s[0].2,
        s[0].3,
        TrustState::Tethered,
        "Downloads",
        "· read + move, lent",
        &[
            "report-q3.pdf",
            "taxes-2026.pdf",
            "manual.pdf",
            "… 11 more PDFs",
            "photo.jpg  (stays)",
        ],
        false,
    );
    surface(
        &mut img,
        s[1].0,
        s[1].1,
        s[1].2,
        s[1].3,
        TrustState::Owned,
        "neo>",
        "· the exact command",
        &[
            "mv ~/Downloads/*.pdf \\",
            "   ~/Papers/",
            "# 14 files, 31 MB",
            "# undo: mv back",
        ],
        true,
    );
    surface(
        &mut img,
        s[2].0,
        s[2].1,
        s[2].2,
        s[2].3,
        TrustState::UndoArmed,
        "Papers",
        "· owned, undo armed",
        &["report-q3.pdf", "taxes-2026.pdf", "manual.pdf", "… 11 more"],
        false,
    );
    // The Liveness Thread: a real channel, here "disk write 9/14".
    img.line(260.0, 668.0, 1340.0, 668.0, 2.0, INACTIVE_BLUE, 0.9);
    img.line(
        260.0,
        668.0,
        260.0 + 1080.0 * 9.0 / 14.0,
        668.0,
        3.0,
        ELECTRIC_BLUE,
        1.0,
    );
    img.sans(13.0, "disk write · 9 of 14 · measured", 260.0, 690, TEXT3);
    ribbon(&mut img, 300.0, 780.0, 1000.0, &BEADS, 3);
    img.caption(
        "Q1 · option A: the constellation",
        "The intent is a line of light; its surfaces float around it, tethered.",
    );
    img.write(dir, "q1a-workfield-constellation");
}

/// Q1-B: the slab. One glass body holds the intent, the surfaces and the trail.
fn q1_slab(dir: &str) {
    let mut img = Img::new(25);
    img.glass(120, 110, 1360, 720, 22, TrustState::Owned);
    img.sans(28.0, INTENT, 160.0, 168, TEXT);
    img.sans(15.0, TURN, 160.0, 200, TEXT2);
    img.line(160.0, 222.0, 1440.0, 222.0, 1.0, 0x00FF_FFFF, 0.15);
    surface(
        &mut img,
        160,
        250,
        400,
        300,
        TrustState::Tethered,
        "Downloads",
        "· read + move, lent",
        &[
            "report-q3.pdf",
            "taxes-2026.pdf",
            "manual.pdf",
            "… 11 more PDFs",
            "photo.jpg  (stays)",
        ],
        false,
    );
    surface(
        &mut img,
        600,
        250,
        400,
        300,
        TrustState::Owned,
        "neo>",
        "· the exact command",
        &[
            "mv ~/Downloads/*.pdf \\",
            "   ~/Papers/",
            "# 14 files, 31 MB",
            "# undo: mv back",
        ],
        true,
    );
    surface(
        &mut img,
        1040,
        250,
        400,
        300,
        TrustState::UndoArmed,
        "Papers",
        "· owned, undo armed",
        &["report-q3.pdf", "taxes-2026.pdf", "manual.pdf", "… 11 more"],
        false,
    );
    img.line(160.0, 612.0, 1440.0, 612.0, 2.0, INACTIVE_BLUE, 0.9);
    img.line(
        160.0,
        612.0,
        160.0 + 1280.0 * 9.0 / 14.0,
        612.0,
        3.0,
        ELECTRIC_BLUE,
        1.0,
    );
    img.sans(13.0, "disk write · 9 of 14 · measured", 160.0, 634, TEXT3);
    ribbon(&mut img, 260.0, 730.0, 1080.0, &BEADS, 3);
    img.caption(
        "Q1 · option B: the slab",
        "One glass body holds the intent, its surfaces and its trail.",
    );
    img.write(dir, "q1b-workfield-slab");
}

/// Q2-A: the undo trail as a ribbon you scrub; scrubbed back one step, the
/// moved files show as ghosts returning.
fn q2_ribbon(dir: &str) {
    let mut img = Img::new(10);
    img.sans(22.0, INTENT, 160.0, 120, TEXT2);
    surface(
        &mut img,
        160,
        170,
        600,
        330,
        TrustState::Tethered,
        "Downloads",
        "· as it was before step 4",
        &[
            "report-q3.pdf      ← returns",
            "taxes-2026.pdf     ← returns",
            "manual.pdf         ← returns",
            "… 11 more",
            "photo.jpg",
        ],
        false,
    );
    surface(
        &mut img,
        840,
        170,
        600,
        330,
        TrustState::UndoArmed,
        "Papers",
        "· step 4 previewed out",
        &["(empty before step 4)"],
        false,
    );
    ribbon(&mut img, 260.0, 640.0, 1080.0, &BEADS, 2);
    img.sans(
        15.0,
        "Scrubbed to step 3. Release to keep this past; Enter undoes step 4.",
        360.0,
        730,
        TEXT2,
    );
    img.caption(
        "Q2 · option A: the ribbon",
        "A timeline under the Workfield; drag the handle back, the room previews it.",
    );
    img.write(dir, "q2a-undo-ribbon");
}

/// Q2-B: the past recedes up and to the left, as copies at depth.
fn q2_depth(dir: &str) {
    let mut img = Img::new(10);
    let steps = [
        ("asked", 0x0050_5A78u32),
        ("opened Downloads", 0x0060_6C8C),
        ("made Papers", 0x0080_8CAC),
    ];
    for (i, (label, col)) in steps.iter().enumerate() {
        let k = 3 - i;
        let (x, y) = (520 - k * 120, 330 - k * 80);
        img.floor(x, y, 640 - k * 40, 380 - k * 30, 16, 0x0016_2040, 150);
        img.outline(x, y, 640 - k * 40, 380 - k * 30, 16, *col, 160, 0);
        img.sans(13.0, label, x as f32 + 16.0, y as i32 + 24, *col);
    }
    surface(
        &mut img,
        560,
        370,
        680,
        400,
        TrustState::UndoArmed,
        "Papers",
        "· now: moved 14 PDFs, undo armed",
        &["report-q3.pdf", "taxes-2026.pdf", "manual.pdf", "… 11 more"],
        false,
    );
    img.sans(15.0, "Step back into a layer to return to it; the Undo Shadow marks the one that can still be undone.", 300.0, 840, TEXT2);
    img.caption(
        "Q2 · option B: depth",
        "The past is up and to the left, each step a layer you can step into.",
    );
    img.write(dir, "q2b-undo-depth");
}

/// Q3-A: Arthur as the room's light, at work: the central light swells and a
/// thread of light runs to the surface he is touching.
fn q3_light(dir: &str) {
    let mut img = Img::new(90);
    img.glow(992.0, 432.0, 520.0, ELECTRIC_BLUE, 0.22);
    surface(
        &mut img,
        220,
        300,
        520,
        300,
        TrustState::Tethered,
        "Downloads",
        "· read + move, lent",
        &["report-q3.pdf", "taxes-2026.pdf", "…"],
        false,
    );
    img.line(992.0, 432.0, 740.0, 450.0, 2.0, 0x009C_C4FF, 0.7);
    img.glow(740.0, 450.0, 60.0, 0x009C_C4FF, 0.5);
    img.sans(
        14.0,
        "Arthur is working: the light gathers and points at what he touches.",
        220.0,
        680,
        TEXT2,
    );
    img.sans(
        13.0,
        "Brightness follows tokens per second; the thread exists only while a call runs.",
        220.0,
        704,
        TEXT3,
    );
    img.caption(
        "Q3 · option A: the room's light",
        "No face. The backdrop's own light is Arthur.",
    );
    img.write(dir, "q3a-arthur-light");
}

/// Q3-B: Arthur as a horizon, a band of light low in the room that brightens
/// and moves with real work.
fn q3_horizon(dir: &str) {
    let mut img = Img::new(0);
    for x in 0..W {
        let t = x as f32 / W as f32;
        let a = 0.25 + 0.6 * (1.0 - ((t - 0.62) * 2.2).abs()).max(0.0);
        for d in 0..90usize {
            let f = 1.0 - d as f32 / 90.0;
            img.blend(x, H - 1 - d, 0x003C_8EF4, (a * f * f * 255.0) as u32);
        }
    }
    img.line(
        0.0,
        (H - 40) as f32,
        W as f32,
        (H - 40) as f32,
        1.0,
        0x009C_C4FF,
        0.35,
    );
    surface(
        &mut img,
        540,
        260,
        520,
        300,
        TrustState::Tethered,
        "Downloads",
        "· read + move, lent",
        &["report-q3.pdf", "taxes-2026.pdf", "…"],
        false,
    );
    img.sans(
        14.0,
        "Arthur is a horizon: the band brightens where and while he works.",
        540.0,
        640,
        TEXT2,
    );
    img.caption(
        "Q3 · option B: the horizon",
        "A band of light low in the room; quiet when he rests.",
    );
    img.write(dir, "q3b-arthur-horizon");
}

/// Q4-A: the Spine lists Workfields by their intent, not apps.
fn q4_spine(dir: &str) {
    let mut img = Img::new(25);
    img.glass(0, 0, 300, H, 0, TrustState::Owned);
    img.sans(13.0, "WORKFIELDS", 24.0, 40, TEXT3);
    let items = [
        ("Tidy my Downloads", "moving 9 of 14", true),
        ("Draft the letter to the landlord", "held", false),
        ("What's using the disk?", "done · 2 grants", false),
        ("neo> cargo build", "running", false),
    ];
    for (i, (t, s, on)) in items.iter().enumerate() {
        let y = 64 + i * 78;
        if *on {
            img.floor(12, y, 276, 66, 10, ELECTRIC_BLUE, 60);
            img.rect(12, y + 10, 3, 46, ELECTRIC_BLUE, 255);
        }
        img.sans(15.0, t, 28.0, y as i32 + 28, if *on { TEXT } else { TEXT2 });
        img.sans(12.0, s, 28.0, y as i32 + 50, TEXT3);
    }
    img.sans(
        13.0,
        "Type or say what you want…",
        28.0,
        H as i32 - 32,
        TEXT3,
    );
    img.sans(24.0, INTENT, 360.0, 120, TEXT);
    surface(
        &mut img,
        360,
        170,
        380,
        300,
        TrustState::Tethered,
        "Downloads",
        "· lent",
        &["report-q3.pdf", "…"],
        false,
    );
    surface(
        &mut img,
        780,
        170,
        380,
        300,
        TrustState::Owned,
        "neo>",
        "· exact",
        &["mv ~/Downloads/*.pdf ~/Papers/"],
        true,
    );
    surface(
        &mut img,
        1200,
        170,
        360,
        300,
        TrustState::UndoArmed,
        "Papers",
        "· undo armed",
        &["report-q3.pdf", "…"],
        false,
    );
    ribbon(&mut img, 440.0, 620.0, 1040.0, &BEADS, 3);
    img.caption(
        "Q4 · option A: a Spine of intents",
        "The side rail lists what you asked for, not which apps are open.",
    );
    img.write(dir, "q4a-spine-of-intents");
}

/// Q4-B: no rail; zoom out and the room shows every Workfield at depth.
fn q4_room(dir: &str) {
    let mut img = Img::new(25);
    let tiles = [
        (
            180usize,
            200usize,
            "Tidy my Downloads",
            "moving 9 of 14",
            TrustState::UndoArmed,
        ),
        (
            640,
            160,
            "Draft the letter to the landlord",
            "held",
            TrustState::Owned,
        ),
        (
            1100,
            220,
            "What's using the disk?",
            "done",
            TrustState::Owned,
        ),
        (360, 520, "neo> cargo build", "running", TrustState::Owned),
        (
            860,
            540,
            "Open the photo from the camera",
            "needs a grant",
            TrustState::Denied,
        ),
    ];
    for (x, y, t, s, st) in tiles {
        if st == TrustState::UndoArmed {
            img.undo_shadow(x, y, 360, 200);
        }
        img.glass(x, y, 360, 200, 16, st);
        img.halo(x, y, 360, 200, 16, st);
        img.sans(17.0, t, x as f32 + 18.0, y as i32 + 34, TEXT);
        img.sans(13.0, s, x as f32 + 18.0, y as i32 + 58, TEXT2);
        for k in 0..3usize {
            img.floor(x + 18 + k * 112, y + 80, 100, 96, 8, 0x000A_0E27, 200);
        }
    }
    img.sans(
        14.0,
        "Pinch out or press Super: the whole room at once. Click one to fly into it.",
        460.0,
        820,
        TEXT2,
    );
    img.caption(
        "Q4 · option B: the room",
        "No rail. Zoom out and every Workfield is a place in the room.",
    );
    img.write(dir, "q4b-room-overview");
}

/// Reference (ratified, not a question): the five trust materials as the WM's
/// own table renders them; only `Owned` is drawn on a live screen today.
fn materials(dir: &str) {
    let mut img = Img::new(15);
    let states = [
        (TrustState::Owned, "owned", "yours"),
        (
            TrustState::Tethered,
            "tethered",
            "lent to it; cut to revoke",
        ),
        (
            TrustState::UndoArmed,
            "undo armed",
            "a reversible change is pending",
        ),
        (
            TrustState::Denied,
            "denied",
            "needs a grant you haven't given",
        ),
        (
            TrustState::Untrusted,
            "untrusted",
            "from someone not verified",
        ),
    ];
    for (i, (st, name, what)) in states.iter().enumerate() {
        let x = 70 + i * 300;
        if *st == TrustState::UndoArmed {
            img.undo_shadow(x, 300, 260, 260);
        }
        img.glass(x, 300, 260, 260, 16, *st);
        img.halo(x, 300, 260, 260, 16, *st);
        img.sans(18.0, name, x as f32 + 18.0, 340, TEXT);
        img.sans(12.0, what, x as f32 + 18.0, 364, TEXT2);
    }
    img.caption(
        "Reference: the five trust materials",
        "The WM's TrustState table (material.rs), each with its halo.",
    );
    img.write(dir, "ref-trust-materials");
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&dir).expect("out dir");
    q1_constellation(&dir);
    q1_slab(&dir);
    q2_ribbon(&dir);
    q2_depth(&dir);
    q3_light(&dir);
    q3_horizon(&dir);
    q4_spine(&dir);
    q4_room(&dir);
    materials(&dir);
}
