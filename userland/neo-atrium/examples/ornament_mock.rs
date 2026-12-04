// SPDX-License-Identifier: MPL-2.0
//! OT-127, backlog B-10: the smallest honest ornament experiment. Can a
//! palette and a motif drawn from Arthur's own model give Home a look of its
//! own? Host only; nothing here ships in an image.
//!
//! `cargo run -p neo-atrium --example ornament_mock -- <fields.bin> <out-dir>`
//!
//! `fields.bin` comes from `tools/quant-drift-tests/examples/ornament_fields.rs`
//! (the kernel's own forward pass over the shipped `.neom`): E, the prompt's
//! embedding rows; W, layer 0's query head 0; A, the residual stream after
//! layer 12 at every prompt position. `docs/design/ornament-2026-12-04/README.md`
//! names the exact model file and prompt.
//!
//! **What is ours, not the model's.** The model gives numbers. Every step from
//! numbers to colour and shape is a rule written here, stated beside it: the
//! diverging map of the raw sheet, the per-dimension features the palette is
//! clustered from, the z-score-to-RGB mapping, the quantile levels of the
//! motif and its mirror symmetry. A different rule would give a different
//! look from the same model.
//!
//! Writes binary PPMs: `fields`, `palette-motifs`, `home-threshold`,
//! `home-derived`.

use neo_atrium::backdrop::{Backdrop, Light, Ring};
use neo_atrium::blur::blur_region;
use neo_atrium::material::{ELECTRIC_BLUE, TrustState, glass};
use neo_atrium::shape::RoundRect;
use neo_atrium::wide::{Wide, dither, mix, widen};
use neo_text::fonts::INTER_REGULAR;
use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};

const W: usize = 1600;
const H: usize = 900;
const TEXT: u32 = 0x00FF_FFFF;
const TEXT2: u32 = 0x00C8_CDD2;
const TEXT3: u32 = 0x0084_8FAE;
/// The palette size.
const K: usize = 6;

/// A row-major f32 grid.
struct Grid {
    rows: usize,
    cols: usize,
    v: Vec<f32>,
}

impl Grid {
    fn at(&self, r: usize, c: usize) -> f32 {
        self.v[r * self.cols + c]
    }
}

fn read_fields(path: &str) -> [Grid; 3] {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    assert_eq!(&b[..5], b"ORNF1", "not an ORNF1 fields file");
    let mut off = 5;
    let u32_at = |o: &mut usize| {
        let x = u32::from_le_bytes(b[*o..*o + 4].try_into().unwrap()) as usize;
        *o += 4;
        x
    };
    let mut grids = Vec::new();
    for _ in 0..3 {
        let rows = u32_at(&mut off);
        let cols = u32_at(&mut off);
        let v = (0..rows * cols)
            .map(|i| f32::from_le_bytes(b[off + 4 * i..off + 4 * i + 4].try_into().unwrap()))
            .collect();
        off += 4 * rows * cols;
        grids.push(Grid { rows, cols, v });
    }
    assert_eq!(off, b.len(), "trailing bytes in the fields file");
    let mut it = grids.into_iter();
    [it.next().unwrap(), it.next().unwrap(), it.next().unwrap()]
}

/// The `q`-quantile of `|v|` (the raw sheet's scale, so a few outlier
/// dimensions don't flatten everything else to black).
fn abs_quantile(v: &[f32], q: f32) -> f32 {
    let mut a: Vec<f32> = v.iter().map(|x| x.abs()).collect();
    a.sort_by(f32::total_cmp);
    a[((a.len() - 1) as f32 * q) as usize].max(1e-9)
}

fn rgb(r: f32, g: f32, b: f32) -> u32 {
    let c = |x: f32| (x.clamp(0.0, 255.0) as u32) & 0xFF;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

fn channels(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 0xFF) as f32,
        ((c >> 8) & 0xFF) as f32,
        (c & 0xFF) as f32,
    ]
}

fn luma(c: u32) -> f32 {
    let [r, g, b] = channels(c);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn saturation(c: u32) -> f32 {
    let [r, g, b] = channels(c);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx <= 0.0 { 0.0 } else { (mx - mn) / mx }
}

/// Rule: the raw sheet's diverging map. Negative toward Electric Blue,
/// positive toward a warm amber, zero at the Void.
fn diverging(x: f32) -> u32 {
    let t = x.clamp(-1.0, 1.0);
    let (void, cold, warm) = (
        [10.0, 14.0, 39.0],
        [0.0, 133.0, 255.0],
        [255.0, 176.0, 64.0],
    );
    let (to, f) = if t < 0.0 { (cold, -t) } else { (warm, t) };
    rgb(
        void[0] + (to[0] - void[0]) * f,
        void[1] + (to[1] - void[1]) * f,
        void[2] + (to[2] - void[2]) * f,
    )
}

/// Rule: one point per hidden dimension `d` (896 of them), with three
/// features: A's mean over the prompt's positions, E's mean over its tokens,
/// and the L2 norm of W's column `d`. Each feature is z-scored over the
/// dimensions and clipped at ±2.5.
fn dimension_points(e: &Grid, w: &Grid, a: &Grid) -> Vec<[f32; 3]> {
    let n = e.cols;
    let mut feats = vec![[0.0f32; 3]; n];
    for (d, f) in feats.iter_mut().enumerate() {
        f[0] = (0..a.rows).map(|r| a.at(r, d)).sum::<f32>() / a.rows as f32;
        f[1] = (0..e.rows).map(|r| e.at(r, d)).sum::<f32>() / e.rows as f32;
        f[2] = (0..w.rows).map(|r| w.at(r, d).powi(2)).sum::<f32>().sqrt();
    }
    for k in 0..3 {
        let mean = feats.iter().map(|f| f[k]).sum::<f32>() / n as f32;
        let var = feats.iter().map(|f| (f[k] - mean).powi(2)).sum::<f32>() / n as f32;
        let sd = var.sqrt().max(1e-9);
        for f in &mut feats {
            f[k] = ((f[k] - mean) / sd).clamp(-2.5, 2.5);
        }
    }
    feats
}

/// Plain k-means, deterministic: the first centre is the point nearest the
/// mean, each next one the point farthest from the centres so far.
fn kmeans(points: &[[f32; 3]], k: usize) -> (Vec<[f32; 3]>, Vec<usize>) {
    let d2 = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
    let mut mean = [0.0f32; 3];
    for p in points {
        for i in 0..3 {
            mean[i] += p[i] / points.len() as f32;
        }
    }
    let first = (0..points.len())
        .min_by(|&x, &y| d2(&points[x], &mean).total_cmp(&d2(&points[y], &mean)))
        .unwrap();
    let mut centres = vec![points[first]];
    while centres.len() < k {
        let far = (0..points.len())
            .max_by(|&x, &y| {
                let nx = centres
                    .iter()
                    .map(|c| d2(&points[x], c))
                    .fold(f32::MAX, f32::min);
                let ny = centres
                    .iter()
                    .map(|c| d2(&points[y], c))
                    .fold(f32::MAX, f32::min);
                nx.total_cmp(&ny)
            })
            .unwrap();
        centres.push(points[far]);
    }
    let mut label = vec![0usize; points.len()];
    for _ in 0..50 {
        for (i, p) in points.iter().enumerate() {
            label[i] = (0..k)
                .min_by(|&x, &y| d2(p, &centres[x]).total_cmp(&d2(p, &centres[y])))
                .unwrap();
        }
        let mut sum = vec![[0.0f32; 3]; k];
        let mut count = vec![0usize; k];
        for (i, p) in points.iter().enumerate() {
            count[label[i]] += 1;
            for j in 0..3 {
                sum[label[i]][j] += p[j];
            }
        }
        for c in 0..k {
            if count[c] > 0 {
                for j in 0..3 {
                    centres[c][j] = sum[c][j] / count[c] as f32;
                }
            }
        }
    }
    (centres, label)
}

/// Rule: a centre's colour. Its three z-scores become R, G, B on a dark-to-
/// bright ramp (z = -2.5 → 20, z = +2.5 → 235), so the palette spans the
/// features' spread rather than collapsing to mid-grey.
fn centre_colour(c: &[f32; 3]) -> u32 {
    let ch = |z: f32| 20.0 + (z + 2.5) / 5.0 * 215.0;
    rgb(ch(c[0]), ch(c[1]), ch(c[2]))
}

/// Rule: a motif tile. `values` are laid on a `rows × cols` grid, each cell
/// quantised to one of `K` levels by quantile (so outliers take one level,
/// not the whole range) and painted with the palette sorted dark to bright.
fn motif(values: &[f32], rows: usize, cols: usize, palette: &[u32]) -> Vec<u32> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let cut: Vec<f32> = (1..K).map(|i| sorted[i * (sorted.len() - 1) / K]).collect();
    let mut out = Vec::with_capacity(rows * cols);
    for &v in values.iter().take(rows * cols) {
        let level = cut.iter().filter(|&&c| v > c).count();
        out.push(palette[level]);
    }
    out
}

/// Rule: average `g`'s columns in blocks of `block` (W is 896 wide; a tile
/// wants it narrower).
fn block_cols(g: &Grid, block: usize) -> Vec<f32> {
    let cols = g.cols / block;
    let mut out = Vec::with_capacity(g.rows * cols);
    for r in 0..g.rows {
        for c in 0..cols {
            out.push((0..block).map(|i| g.at(r, c * block + i)).sum::<f32>() / block as f32);
        }
    }
    out
}

struct Img {
    px: Vec<u32>,
    bd: Backdrop,
}

impl Img {
    fn new(bd: Backdrop) -> Self {
        let mut px = vec![0u32; W * H];
        for y in 0..H {
            for x in 0..W {
                px[y * W + x] = dither(bd.pixel(x, y), x, y);
            }
        }
        Self { px, bd }
    }

    fn flat(color: u32) -> Self {
        Self {
            px: vec![color; W * H],
            bd: Backdrop::new(W, H),
        }
    }

    fn blend(&mut self, x: usize, y: usize, color: u32, a: u32) {
        if x < W && y < H && a > 0 {
            let p = &mut self.px[y * W + x];
            *p = dither(mix(widen(color), widen(*p), a.min(255)), x, y);
        }
    }

    fn put(&mut self, x: usize, y: usize, color: u32) {
        if x < W && y < H {
            self.px[y * W + x] = color;
        }
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: u32, a: u32) {
        for py in y..y + h {
            for px in x..x + w {
                self.blend(px, py, color, a);
            }
        }
    }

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
    }

    #[allow(clippy::too_many_arguments)] // a box plus a style, as in interface_mock
    fn floor(&mut self, x: usize, y: usize, w: usize, h: usize, r: usize, color: u32, a: u32) {
        let rr = RoundRect::new(x, y, w, h, r);
        for py in y..(y + h).min(H) {
            for px in x..(x + w).min(W) {
                let c = rr.coverage(px, py) * a / 255;
                self.blend(px, py, color, c);
            }
        }
    }

    fn sans(&mut self, size: f32, s: &str, x: f32, baseline: i32, color: u32) -> f32 {
        let Some(mut font) = Font::from_bytes(INTER_REGULAR) else {
            return 0.0;
        };
        if let Some(mut canvas) = Canvas::new(&mut self.px, W, H, W) {
            let clip = neo_text::Rect::new(0, 0, W as i32, H as i32);
            draw_line(&mut canvas, &mut font, size, s, x, baseline, color, clip);
        }
        measure(&font, size, s)
    }

    /// A grid of colours, each cell `cw × ch` pixels, at `(x, y)`.
    fn cells(&mut self, x: usize, y: usize, cols: usize, cs: &[u32], cw: usize, ch: usize) {
        for (i, &c) in cs.iter().enumerate() {
            let (r, k) = (i / cols, i % cols);
            for py in 0..ch {
                for px in 0..cw {
                    self.put(x + k * cw + px, y + r * ch + py, c);
                }
            }
        }
    }

    /// Rule: a frieze. The tile and its left-right mirror alternate along
    /// the band (the frieze group with vertical mirror lines).
    #[allow(clippy::too_many_arguments)] // a band plus its tile, as in interface_mock
    fn frieze(
        &mut self,
        x0: usize,
        y: usize,
        w: usize,
        tile: &[u32],
        cols: usize,
        cell: usize,
        a: u32,
    ) {
        let rows = tile.len() / cols;
        let unit = cols * cell;
        for px in 0..w {
            let k = px / unit;
            let mut c = (px % unit) / cell;
            if k % 2 == 1 {
                c = cols - 1 - c;
            }
            for r in 0..rows * cell {
                self.blend(x0 + px, y + r, tile[(r / cell) * cols + c], a);
            }
        }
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

/// The raw fields, as the model holds them, before any ornament rule but the
/// diverging map.
fn fields_sheet(dir: &str, [e, w, a]: &[Grid; 3]) {
    let mut img = Img::flat(0x000A_0E27);
    img.sans(20.0, "Arthur's model, raw: three fields", 40.0, 44, TEXT);
    img.sans(
        13.0,
        "896 hidden dimensions across. Blue below zero, amber above, scaled to each field's 99th percentile of |value|.",
        40.0,
        68,
        TEXT2,
    );
    let mut y = 100;
    for (g, title, rh) in [
        (
            e,
            "E: the input embedding of each of the prompt's 31 tokens (one row each)",
            7usize,
        ),
        (w, "W: layer 0, query head 0, its 64 output rows", 3),
        (
            a,
            "A: the residual stream after layer 12, at each of the 31 positions",
            7,
        ),
    ] {
        img.sans(14.0, title, 40.0, y as i32 + 14, TEXT2);
        y += 24;
        let s = abs_quantile(&g.v, 0.99);
        let cs: Vec<u32> = g.v.iter().map(|&v| diverging(v / s)).collect();
        img.cells(40, y, g.cols, &cs, 1, rh);
        y += g.rows * rh + 28;
    }
    img.write(dir, "fields");
}

fn palette_sheet(
    dir: &str,
    palette: &[u32],
    counts: &[usize],
    tiles: &[(&str, &[u32], usize, usize)],
    control: (&str, &[u32], usize, usize),
) {
    let mut img = Img::flat(0x000A_0E27);
    img.sans(20.0, "Derived: a palette and two motifs", 40.0, 44, TEXT);
    img.sans(
        13.0,
        "Palette: the 896 dimensions clustered into 6 by (A mean, E mean, W column norm); each centre's z-scores read as R, G, B.",
        40.0,
        68,
        TEXT2,
    );
    for (i, (&c, &n)) in palette.iter().zip(counts).enumerate() {
        let x = 40 + i * 150;
        img.floor(x, 96, 130, 90, 10, c, 255);
        img.sans(12.0, &format!("#{c:06X}"), x as f32, 206, TEXT2);
        img.sans(12.0, &format!("{n} dims"), x as f32, 222, TEXT3);
    }
    let mut x = 40;
    for (title, tile, cols, cell) in tiles {
        let rows = tile.len() / cols;
        img.sans(14.0, title, x as f32, 262, TEXT2);
        img.cells(x, 276, *cols, tile, *cell, *cell);
        img.sans(
            12.0,
            "as a frieze (tile, then its mirror):",
            x as f32,
            300 + (rows * cell) as i32,
            TEXT3,
        );
        img.frieze(x, 310 + rows * cell, 700, tile, *cols, 2, 255);
        x += 760;
    }
    let (title, tile, cols, cell) = control;
    img.sans(14.0, title, 40.0, 742, TEXT2);
    img.cells(40, 756, cols, tile, cell, cell);
    img.frieze(
        40 + cols * cell + 40,
        756,
        1400 - cols * cell,
        tile,
        cols,
        2,
        255,
    );
    img.write(dir, "palette-motifs");
}

/// Home, as the WM draws it: craft bar, Spine with chips, the intent field.
/// `ornament` adds the frieze under the bar and above the field.
fn home(dir: &str, name: &str, bd: Backdrop, ornament: Option<(&[u32], usize)>, note: &str) {
    let mut img = Img::new(bd);
    img.glass(0, 0, W, 36, 0, TrustState::Owned);
    img.sans(14.0, "LogansOS", 98.0, 24, TEXT2);
    img.sans(
        14.0,
        "Friday 4 December \u{b7} 20:40",
        W as f32 - 220.0,
        24,
        TEXT2,
    );
    img.glass(0, 36, 84, H - 36, 0, TrustState::Owned);
    for (i, l) in ["A", "L", "T", "E", "F", "B"].iter().enumerate() {
        let y = 50 + i * 72;
        img.floor(14, y, 56, 56, 12, 0x0022_2A3C, 230);
        if i == 0 {
            img.rect(14, y + 12, 3, 32, ELECTRIC_BLUE, 255);
        }
        img.sans(20.0, l, 36.0, y as i32 + 36, TEXT);
    }
    let (fx, fy, fw, fh) = (500, 400, 760, 64);
    img.sans(30.0, "Good evening.", fx as f32, fy as i32 - 40, TEXT);
    img.glass(fx, fy, fw, fh, 14, TrustState::Owned);
    img.sans(
        17.0,
        "Type what you want\u{2026}",
        fx as f32 + 24.0,
        fy as i32 + 39,
        TEXT3,
    );
    if let Some((tile, cols)) = ornament {
        img.frieze(84, 36, W - 84, tile, cols, 2, 150);
        img.frieze(fx, fy - 18, fw, tile, cols, 2, 110);
    }
    img.floor(W - 520, H - 60, 500, 40, 8, 0x0000_0000, 150);
    img.sans(13.0, note, (W - 506) as f32, H as i32 - 34, TEXT2);
    img.write(dir, name);
}

/// Rule: the derived backdrop keeps the Threshold's geometry and its Void
/// ground; only the lights' and rings' colours change, to the two most
/// saturated palette entries, dimmed to the Threshold's own peak brightness.
fn derived_backdrop(palette: &[u32]) -> Backdrop {
    let mut by_sat: Vec<u32> = palette.to_vec();
    by_sat.sort_by(|a, b| saturation(*b).total_cmp(&saturation(*a)));
    let dim = |c: u32, peak: u32| -> [u32; 3] {
        let ch = channels(c);
        let m = ch[0].max(ch[1]).max(ch[2]).max(1.0);
        [0, 1, 2].map(|i| (ch[i] / m * peak as f32) as u32)
    };
    let mut bd = Backdrop::new(W, H);
    let (one, two) = (by_sat[0], by_sat[1]);
    bd.lights = [
        Light {
            peak: dim(one, 86),
            ..bd.lights[0]
        },
        Light {
            peak: dim(two, 44),
            ..bd.lights[1]
        },
    ];
    bd.rings = [
        Ring {
            peak: dim(one, 96),
            ..bd.rings[0]
        },
        Ring {
            peak: dim(two, 70),
            ..bd.rings[1]
        },
    ];
    bd
}

fn main() {
    let mut args = std::env::args().skip(1);
    let fields = args.next().expect("usage: <fields.bin> <out-dir>");
    let dir = args.next().unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&dir).expect("out dir");
    let grids = read_fields(&fields);
    let [e, w, a] = &grids;
    assert!(
        e.cols == 896 && w.cols == 896 && a.cols == 896,
        "expected 896-wide fields"
    );

    fields_sheet(&dir, &grids);

    let points = dimension_points(e, w, a);
    let (centres, label) = kmeans(&points, K);
    let mut order: Vec<usize> = (0..K).collect();
    order.sort_by(|&x, &y| {
        luma(centre_colour(&centres[x])).total_cmp(&luma(centre_colour(&centres[y])))
    });
    let palette: Vec<u32> = order.iter().map(|&c| centre_colour(&centres[c])).collect();
    let counts: Vec<usize> = order
        .iter()
        .map(|&c| label.iter().filter(|&&l| l == c).count())
        .collect();
    println!(
        "palette (dark to bright): {:06X?}, dims per entry {counts:?}",
        palette
    );

    // Motif 1: the state after the whole prompt (A's last row), 28 x 32.
    let last = &a.v[(a.rows - 1) * a.cols..];
    let m1 = motif(last, 28, 32, &palette);
    // Motif 2: W's head, columns averaged in blocks of 14: 64 x 64.
    let m2 = motif(&block_cols(w, 14), 64, 64, &palette);
    // The control: the same 896 values in a fixed shuffled order. If motif 1
    // cannot be told from this, the motif carries no structure of the model's.
    let mut shuffled = last.to_vec();
    let mut seed: u64 = 0x5EED_0127;
    for i in (1..shuffled.len()).rev() {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        shuffled.swap(i, (seed >> 33) as usize % (i + 1));
    }
    let control = motif(&shuffled, 4, 32, &palette);
    palette_sheet(
        &dir,
        &palette,
        &counts,
        &[
            (
                "A, last position, as 28 x 32 (6 levels by quantile)",
                &m1,
                32,
                8,
            ),
            ("W, head 0, 64 x 64 (columns averaged by 14)", &m2, 64, 4),
        ],
        (
            "Control: A's last position shuffled (fixed seed), first 4 rows, beside its frieze",
            &control,
            32,
            8,
        ),
    );

    // Home's frieze: the first 4 rows of motif 1 (a band 8 px tall at 2 px a cell).
    let band: Vec<u32> = m1[..4 * 32].to_vec();
    home(
        &dir,
        "home-threshold",
        Backdrop::new(W, H),
        None,
        "Today: the Threshold backdrop, no ornament.",
    );
    home(
        &dir,
        "home-derived",
        derived_backdrop(&palette),
        Some((&band, 32)),
        "Derived: palette lights and rings; frieze from layer 12's state.",
    );
}
