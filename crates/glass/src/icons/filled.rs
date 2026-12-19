//! The tab icons of Modern's glass tab bars, filled: our own drawings in the manner of Apple's
//! tab bars (soft solid shapes), on the 24 grid. Where a shape has something cut out of it (the
//! clock's hands, the compass's needle) the cut is a real hole, so whatever the bar is made of
//! shows through: nothing is painted over it in a "background" colour.
//!
//! A shape is a few polygons to add and a few to take away. It is painted in thin rows (the
//! batch has no polygon fill): for each row the stretches inside the added polygons, less the
//! stretches inside the cut ones, become rectangles that overlap their neighbours a little so
//! no seam shows between rows.

use super::round::round_path;
use super::TabShape;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};
use std::f32::consts::PI;
use std::sync::OnceLock;

/// One drawing on the 24 grid.
#[derive(Default)]
pub(crate) struct Shape {
    /// Closed polygons that are filled (their stretches are joined).
    pub add: Vec<Vec<(f32, f32)>>,
    /// Closed polygons cut out of everything added.
    pub cut: Vec<Vec<(f32, f32)>>,
    /// Soft-cornered boxes (left, top, right, bottom, radius) drawn whole, never cut.
    pub boxes: Vec<(f32, f32, f32, f32, f32)>,
    /// Round dots (x, y, radius) drawn whole, never cut.
    pub dots: Vec<(f32, f32, f32)>,
}

/// A circle as a polygon.
fn disc(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    (0..72).map(|i| {
        let a = i as f32 / 72.0 * 2.0 * PI;
        (cx + r * a.cos(), cy + r * a.sin())
    }).collect()
}

/// A stroke from `a` to `b` of width `2 r` with round ends, as a polygon.
fn capsule(a: (f32, f32), b: (f32, f32), r: f32) -> Vec<(f32, f32)> {
    let ang = (b.1 - a.1).atan2(b.0 - a.0);
    let mut pts = Vec::with_capacity(26);
    for i in 0..=12 {
        let t = ang - PI * 0.5 + PI * i as f32 / 12.0;
        pts.push((b.0 + r * t.cos(), b.1 + r * t.sin()));
    }
    for i in 0..=12 {
        let t = ang + PI * 0.5 + PI * i as f32 / 12.0;
        pts.push((a.0 + r * t.cos(), a.1 + r * t.sin()));
    }
    pts
}

/// The five tabs' drawings.
pub(crate) fn shape(t: TabShape) -> Shape {
    let mut s = Shape::default();
    match t {
        TabShape::Books => {
            // Two books standing and a third leaning on them, each a soft-cornered block.
            s.boxes.push((2.3, 3.5, 7.5, 20.5, 1.9));
            s.boxes.push((8.5, 3.5, 13.7, 20.5, 1.9));
            let (px, py) = (17.9, 19.5);
            let (sin, cos) = 12.0f32.to_radians().sin_cos();
            let local = [(-0.95, 0.95), (4.15, 0.95), (4.15, -14.55), (-0.95, -14.55)];
            let turned: Vec<(f32, f32)> = local.iter().map(|&(x, y)| (px + x * cos + y * sin, py - x * sin + y * cos)).collect();
            s.add.push(round_path(&turned, 1.9, true));
        }
        TabShape::Bell => {
            // The bell: a dome, flared sides and a flat rim, with the clapper hanging clear of it.
            let mut pts = vec![(2.4, 17.2), (4.2, 14.8), (5.2, 11.4), (5.1, 8.4)];
            for i in 0..=14 {
                let a = PI + PI * i as f32 / 14.0;
                pts.push((12.0 + 6.9 * a.cos(), 8.4 + 6.9 * a.sin()));
            }
            pts.extend([(18.8, 11.4), (19.8, 14.8), (21.6, 17.2)]);
            s.add.push(round_path(&pts, 1.7, true));
            s.dots.push((12.0, 20.3, 2.1));
        }
        TabShape::Clock => {
            s.add.push(disc(12.0, 12.0, 10.3));
            s.cut.push(capsule((12.0, 6.9), (12.0, 12.0), 1.05));
            s.cut.push(capsule((12.0, 12.0), (15.9, 14.5), 1.05));
        }
        TabShape::Compass => {
            s.add.push(disc(12.0, 12.0, 10.3));
            // The needle: a long diamond along the diagonal, its north half kept solid inside.
            s.cut.push(round_path(&[(16.9, 7.1), (13.5, 13.5), (7.1, 16.9), (10.5, 10.5)], 0.4, true));
        }
        TabShape::Dots => {
            for x in [4.9, 12.0, 19.1] {
                s.dots.push((x, 12.0, 2.2));
            }
        }
    }
    s
}

/// The stretches (left, right) of the polygon's inside along the line `y` (even-odd).
fn stretches(poly: &[(f32, f32)], y: f32, out: &mut Vec<(f32, f32)>) {
    let mut xs: Vec<f32> = Vec::new();
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.1 <= y) != (b.1 <= y) {
            xs.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
        }
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    for pair in xs.chunks_exact(2) {
        out.push((pair[0], pair[1]));
    }
}

/// Joins overlapping stretches.
fn joined(mut v: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(v.len());
    for (l, r) in v {
        match out.last_mut() {
            Some(last) if l <= last.1 => last.1 = last.1.max(r),
            _ => out.push((l, r)),
        }
    }
    out
}

/// `from` less the stretches in `cut` (both joined and in order).
fn less(from: &[(f32, f32)], cut: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for &(l, r) in from {
        let mut at = l;
        for &(cl, cr) in cut {
            if cr <= at || cl >= r {
                continue;
            }
            if cl > at {
                out.push((at, cl));
            }
            at = at.max(cr);
        }
        if at < r {
            out.push((at, r));
        }
    }
    out
}

/// Subsamples taken down each pixel row.
const SUBS: usize = 4;

/// Cached shapes for the five tabs (built once on the 24 grid).
pub(crate) fn cached_shape(t: TabShape) -> &'static Shape {
    static SHAPES: OnceLock<[Shape; 5]> = OnceLock::new();
    let all = SHAPES.get_or_init(|| [
        shape(TabShape::Books),
        shape(TabShape::Bell),
        shape(TabShape::Clock),
        shape(TabShape::Compass),
        shape(TabShape::Dots),
    ]);
    &all[t as usize]
}

/// Rasterizes `t` into a tightly packed `size x size` R8 alpha coverage mask (4x vertical
/// supersampling + exact analytical horizontal coverage) so the renderer caches each filled
/// tab icon once in the glyph atlas and draws it as 1 quad per frame instead of ~350 strips.
pub(crate) fn rasterize_mask(t: TabShape, size: u32) -> Vec<u8> {
    let w = size as usize;
    if w == 0 {
        return Vec::new();
    }
    let k = size as f32 / 24.0;
    let s = cached_shape(t);
    let to_px = |polys: &[Vec<(f32, f32)>]| -> Vec<Vec<(f32, f32)>> {
        polys.iter().map(|p| p.iter().map(|&(x, y)| (x * k, y * k)).collect()).collect()
    };
    let (add, cut) = (to_px(&s.add), to_px(&s.cut));
    let boxes: Vec<(f32, f32, f32, f32, f32)> = s.boxes.iter().map(|&(x0, y0, x1, y1, r)| (x0 * k, y0 * k, x1 * k, y1 * k, r * k)).collect();
    let dots: Vec<(f32, f32, f32)> = s.dots.iter().map(|&(cx, cy, r)| (cx * k, cy * k, r * k)).collect();
    let mut out = vec![0u8; w * w];
    let mut cov_row = vec![0.0f32; w];
    let mut a_spans: Vec<(f32, f32)> = Vec::new();
    let mut c_spans: Vec<(f32, f32)> = Vec::new();
    for row in 0..w {
        cov_row.fill(0.0);
        for sub in 0..SUBS {
            let y = row as f32 + (sub as f32 + 0.5) / SUBS as f32;
            a_spans.clear();
            for p in &add {
                stretches(p, y, &mut a_spans);
            }
            c_spans.clear();
            for p in &cut {
                stretches(p, y, &mut c_spans);
            }
            let mut spans = if a_spans.is_empty() {
                Vec::new()
            } else {
                less(&joined(std::mem::take(&mut a_spans)), &joined(std::mem::take(&mut c_spans)))
            };
            for &(x0, y0, x1, y1, r0) in &boxes {
                if y < y0 || y > y1 {
                    continue;
                }
                let r = r0.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
                let dy = if y < y0 + r {
                    (y0 + r) - y
                } else if y > y1 - r {
                    y - (y1 - r)
                } else {
                    0.0
                };
                let inset = if dy > 0.0 { r - (r * r - dy * dy).max(0.0).sqrt() } else { 0.0 };
                let (l, rr) = (x0 + inset, x1 - inset);
                if rr > l {
                    spans.push((l, rr));
                }
            }
            for &(cx, cy, r) in &dots {
                let dy = (y - cy).abs();
                if dy < r {
                    let dx = (r * r - dy * dy).max(0.0).sqrt();
                    spans.push((cx - dx, cx + dx));
                }
            }
            if spans.is_empty() {
                continue;
            }
            for (l, rr) in joined(spans) {
                let px0 = (l.floor() as isize).max(0) as usize;
                let px1 = (rr.ceil() as isize).clamp(0, w as isize) as usize;
                for px in px0..px1 {
                    let ol = (rr.min((px + 1) as f32) - l.max(px as f32)).max(0.0);
                    cov_row[px] += ol;
                }
            }
        }
        let base = row * w;
        let inv = 255.0 / SUBS as f32;
        for px in 0..w {
            out[base + px] = (cov_row[px] * inv).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Draws `t` filled in `col`, `size` pixels across, centred on (`cx`, `cy`).
///
/// The batch has no polygon fill, so the shape is painted one whole pixel row at a time. In each
/// row the stretches inside the shape are found at `SUBS` heights; where all of them are inside,
/// the pixel is solid, where some are, it is that share of `col` (the shape's top and bottom
/// edges are smooth). The pieces of one row never overlap, so a see-through `col` (an icon that
/// is fading) shows no stripes and no seams.
pub(crate) fn draw(batch: &mut Batch, t: TabShape, cx: f32, cy: f32, size: f32, col: Rgba) {
    let k = size / 24.0;
    let (ox, oy) = (cx - size * 0.5, cy - size * 0.5);
    let s = cached_shape(t);
    for &(x0, y0, x1, y1, r) in &s.boxes {
        batch.rect(Rect::new(ox + x0 * k, oy + y0 * k, (x1 - x0) * k, (y1 - y0) * k), col, r * k);
    }
    for &(x, y, r) in &s.dots {
        batch.circle(ox + x * k, oy + y * k, r * k, col);
    }
    let to_px = |polys: &[Vec<(f32, f32)>]| -> Vec<Vec<(f32, f32)>> { polys.iter().map(|p| p.iter().map(|&(x, y)| (ox + x * k, oy + y * k)).collect()).collect() };
    let (add, cut) = (to_px(&s.add), to_px(&s.cut));
    let (mut top, mut bottom) = (f32::MAX, f32::MIN);
    for p in &add {
        for &(_, y) in p {
            top = top.min(y);
            bottom = bottom.max(y);
        }
    }
    if bottom <= top {
        return;
    }
    for row in (top.floor() as i32)..(bottom.ceil() as i32) {
        let mut per_sample: Vec<Vec<(f32, f32)>> = Vec::with_capacity(SUBS);
        let mut edges: Vec<f32> = Vec::new();
        for sub in 0..SUBS {
            let y = row as f32 + (sub as f32 + 0.5) / SUBS as f32;
            let mut a = Vec::new();
            for p in &add {
                stretches(p, y, &mut a);
            }
            let mut c = Vec::new();
            for p in &cut {
                stretches(p, y, &mut c);
            }
            let inside = less(&joined(a), &joined(c));
            for &(l, r) in &inside {
                edges.push(l);
                edges.push(r);
            }
            per_sample.push(inside);
        }
        edges.sort_by(|a, b| a.total_cmp(b));
        edges.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        // The pieces between neighbouring edges, each with the share of samples that cover it;
        // neighbours with the same share are one piece.
        let mut run: Option<(f32, f32, usize)> = None;
        let flush = |batch: &mut Batch, run: &mut Option<(f32, f32, usize)>| {
            if let Some((l, r, m)) = run.take() {
                let alpha = col.0[3] * m as f32 / SUBS as f32;
                batch.rect(Rect::new(l, row as f32, r - l, 1.0), col.with_alpha(alpha), 0.0);
            }
        };
        for w in edges.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let m = per_sample.iter().filter(|st| st.iter().any(|&(l, r)| l <= mid && mid <= r)).count();
            match &mut run {
                Some((_, r, rm)) if *rm == m && (w[0] - *r).abs() < 0.02 => *r = w[1],
                _ => {
                    flush(batch, &mut run);
                    if m > 0 {
                        run = Some((w[0], w[1], m));
                    }
                }
            }
        }
        flush(batch, &mut run);
    }
}
