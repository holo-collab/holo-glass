//! Classic's drawings of the small line icons (and of the tab icons as outlines), and the dots
//! of More. Copied from Holo Manga's `glass.rs` and `draw_ui.rs` at cdd0338. Modern swaps in
//! its rounder drawings (`round.rs`) for the icons that have one.

use super::{LineIcon, TabShape};
use crate::glass::arc_pts;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};


/// Draws `icon` centred at (`cx`, `cy`), `size` wide, in `col`. The strokes are 1.9 on the
/// 24 grid (2.4 for the arc), as in the mockup. These are Classic's drawings; Modern swaps in
/// its rounded ones (`round.rs`) for the icons that have one.
pub fn draw_line_icon(batch: &mut Batch, icon: LineIcon, cx: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    let k = size / 24.0;
    let w = if icon == LineIcon::Arc { 2.4 * k } else { 1.9 * k };
    let (ox, oy) = (cx - 12.0 * k, cy - 12.0 * k);
    // Modern has its own, rounder drawing of the angular ones.
    if round && super::round::draw(&mut super::round::Pen { batch, ox, oy, k, w, col }, icon) {
        return;
    }
    use std::f32::consts::{FRAC_PI_2, PI};
    let p = |x: f32, y: f32| (ox + x * k, oy + y * k);
    let line = |batch: &mut Batch, pts: &[(f32, f32)]| {
        for pair in pts.windows(2) {
            let (a, b) = (p(pair[0].0, pair[0].1), p(pair[1].0, pair[1].1));
            batch.stroke(a.0, a.1, b.0, b.1, w, col);
        }
    };
    match icon {
        LineIcon::Book => {
            batch.outline_raw(Rect::new(ox + 5.0 * k, oy + 3.0 * k, 14.0 * k, 16.0 * k), col, 2.0 * k, w);
            line(batch, &[(9.0, 7.0), (15.0, 7.0)]);
            line(batch, &[(5.0, 19.0), (7.0, 21.5), (19.0, 21.5)]);
        }
        LineIcon::Select => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(8.0, 12.5), (11.0, 15.5), (16.0, 9.0)]);
        }
        LineIcon::Eye | LineIcon::EyeOff => {
            // M2.5 12S6 6 12 6s9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6z: a lens, upper then lower edge.
            let cubic = |p: [(f32, f32); 4]| -> Vec<(f32, f32)> {
                (0..=10)
                    .map(|i| {
                        let t = i as f32 / 10.0;
                        let u = 1.0 - t;
                        let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        (b0 * p[0].0 + b1 * p[1].0 + b2 * p[2].0 + b3 * p[3].0, b0 * p[0].1 + b1 * p[1].1 + b2 * p[2].1 + b3 * p[3].1)
                    })
                    .collect()
            };
            let mut upper = cubic([(2.5, 12.0), (2.5, 12.0), (6.0, 6.0), (12.0, 6.0)]);
            upper.extend(cubic([(12.0, 6.0), (18.0, 6.0), (21.5, 12.0), (21.5, 12.0)]));
            let lower: Vec<(f32, f32)> = upper.iter().rev().map(|&(x, y)| (x, 24.0 - y)).collect();
            line(batch, &upper);
            line(batch, &lower);
            batch.outline_raw(Rect::new(ox + 9.5 * k, oy + 9.5 * k, 5.0 * k, 5.0 * k), col, 2.5 * k, w);
            if icon == LineIcon::EyeOff {
                line(batch, &[(3.0, 3.0), (21.0, 21.0)]);
            }
        }
        LineIcon::Down => {
            line(batch, &[(12.0, 4.0), (12.0, 15.0)]);
            line(batch, &[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
            line(batch, &[(5.0, 20.0), (19.0, 20.0)]);
        }
        LineIcon::Tag => {
            line(batch, &[(3.0, 12.0), (3.0, 4.0), (11.0, 4.0), (21.0, 14.0), (13.0, 22.0), (3.0, 12.0)]);
            batch.circle(ox + 7.5 * k, oy + 8.0 * k, 1.0 * k, col);
        }
        LineIcon::Trash => {
            line(batch, &[(4.0, 7.0), (20.0, 7.0)]);
            line(batch, &[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)]);
            line(batch, &[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)]);
        }
        LineIcon::PhoneDown => {
            batch.outline_raw(Rect::new(ox + 7.0 * k, oy + 3.0 * k, 10.0 * k, 18.0 * k), col, 1.5 * k, w);
            line(batch, &[(12.0, 7.5), (12.0, 13.5)]);
            line(batch, &[(9.5, 11.0), (12.0, 13.5), (14.5, 11.0)]);
        }
        LineIcon::Filter => {
            line(batch, &[(4.0, 7.0), (20.0, 7.0)]);
            line(batch, &[(7.0, 12.0), (17.0, 12.0)]);
            line(batch, &[(10.0, 17.0), (14.0, 17.0)]);
        }
        LineIcon::Clock => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(12.0, 7.5), (12.0, 12.0), (15.0, 14.0)]);
        }
        LineIcon::Globe => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(3.0, 12.0), (21.0, 12.0)]);
            let mer: Vec<(f32, f32)> = arc_pts(12.0, 12.0, 1.0, 0.0, 2.0 * PI, 28).into_iter().map(|(x, y)| (12.0 + (x - 12.0) * 3.7, 12.0 + (y - 12.0) * 9.0)).collect();
            line(batch, &mer);
        }
        LineIcon::Puzzle => {
            // M10 4a2 2 0 1 1 4 0v2h4v4h-2a2 2 0 1 0 0 4h2v4h-4v-2a2 2 0 1 0-4 0v2H6v-4h2a2 2 0 1 0 0-4H6V6h4z
            let mut pts: Vec<(f32, f32)> = vec![(10.0, 6.0), (10.0, 4.0)];
            pts.extend(arc_pts(12.0, 4.0, 2.0, PI, 2.0 * PI, 10));
            pts.extend([(14.0, 6.0), (18.0, 6.0), (18.0, 10.0), (16.0, 10.0)]);
            pts.extend(arc_pts(16.0, 12.0, 2.0, -FRAC_PI_2, FRAC_PI_2, 10));
            pts.extend([(18.0, 14.0), (18.0, 18.0), (14.0, 18.0), (14.0, 16.0)]);
            pts.extend(arc_pts(12.0, 16.0, 2.0, 0.0, PI, 10));
            pts.extend([(10.0, 18.0), (6.0, 18.0), (6.0, 14.0), (8.0, 14.0)]);
            pts.extend(arc_pts(8.0, 12.0, 2.0, FRAC_PI_2, 3.0 * FRAC_PI_2, 10));
            pts.extend([(6.0, 10.0), (6.0, 6.0), (10.0, 6.0)]);
            line(batch, &pts);
        }
        LineIcon::Pin | LineIcon::PinFilled => {
            // M9 3h6l-1 6 3 3v2H7v-2l3-3zM12 14v7
            let outline = [(9.0, 3.0), (15.0, 3.0), (14.0, 9.0), (17.0, 12.0), (17.0, 14.0), (7.0, 14.0), (7.0, 12.0), (10.0, 9.0), (9.0, 3.0)];
            if icon == LineIcon::PinFilled {
                // Filled in rows a half step apart: the left and right edge at each height.
                let edges = |y: f32| -> (f32, f32) {
                    if y <= 9.0 {
                        let t = (y - 3.0) / 6.0;
                        (9.0 + t, 15.0 - t)
                    } else if y <= 12.0 {
                        let t = (y - 9.0) / 3.0;
                        (10.0 - 3.0 * t, 14.0 + 3.0 * t)
                    } else {
                        (7.0, 17.0)
                    }
                };
                let mut y = 3.0;
                while y < 14.0 {
                    let (a, b) = edges(y + 0.25);
                    let (x0, y0) = p(a, y);
                    batch.rect(Rect::new(x0, y0, (b - a) * k, 0.5 * k + 0.5), col, 0.0);
                    y += 0.5;
                }
            }
            line(batch, &outline);
            line(batch, &[(12.0, 14.0), (12.0, 21.0)]);
        }
        LineIcon::Retry => {
            // M4.5 12a7.5 7.5 0 1 0 2.2-5.3 M4.5 4v4h4: three quarters of a circle, then the head.
            let arc = arc_pts(12.0, 12.0, 7.5, PI, -0.75 * PI, 24);
            line(batch, &arc);
            line(batch, &[(4.5, 4.0), (4.5, 8.0), (8.5, 8.0)]);
        }
        LineIcon::Alert => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(12.0, 7.5), (12.0, 13.0)]);
            batch.circle(ox + 12.0 * k, oy + 16.5 * k, 1.1 * k, col);
        }
        LineIcon::Rotate => {
            let (arc, head) = super::round::rotate_arrow();
            batch.outline(Rect::new(ox + 4.5 * k, oy + 9.5 * k, 8.0 * k, 12.0 * k), col, 1.0 * k, w);
            line(batch, &arc);
            line(batch, &head);
        }
        LineIcon::Expand => {
            line(batch, &[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            line(batch, &[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)]);
            line(batch, &[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            line(batch, &[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)]);
        }
        LineIcon::Shrink => {
            line(batch, &[(4.0, 9.0), (9.0, 9.0), (9.0, 4.0)]);
            line(batch, &[(15.0, 4.0), (15.0, 9.0), (20.0, 9.0)]);
            line(batch, &[(20.0, 15.0), (15.0, 15.0), (15.0, 20.0)]);
            line(batch, &[(9.0, 20.0), (9.0, 15.0), (4.0, 15.0)]);
        }
        LineIcon::Chev => line(batch, &[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        LineIcon::Plus => {
            line(batch, &[(12.0, 5.0), (12.0, 19.0)]);
            line(batch, &[(5.0, 12.0), (19.0, 12.0)]);
        }
        LineIcon::Search => {
            batch.outline_raw(Rect::new(ox + 4.0 * k, oy + 4.0 * k, 14.0 * k, 14.0 * k), col, 7.0 * k, w);
            line(batch, &[(16.4, 16.4), (20.0, 20.0)]);
        }
        LineIcon::PlayOutline => line(batch, &[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0), (8.0, 5.0)]),
        LineIcon::Copy => {
            batch.outline_raw(Rect::new(ox + 9.0 * k, oy + 9.0 * k, 11.0 * k, 11.0 * k), col, 2.0 * k, w);
            line(batch, &[(5.0, 15.0), (5.0, 5.0), (15.0, 5.0)]);
        }
        LineIcon::Lock => {
            // M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3
            batch.outline_raw(Rect::new(ox + 6.0 * k, oy + 11.0 * k, 12.0 * k, 9.0 * k), col, 1.5 * k, w);
            let mut pts = vec![(8.5, 11.0), (8.5, 8.0)];
            pts.extend(arc_pts(12.0, 8.0, 3.5, PI, 2.0 * PI, 12));
            pts.push((15.5, 11.0));
            line(batch, &pts);
        }
        LineIcon::LockOpen => {
            // The Lock's body; the shackle's right end up in the air.
            batch.outline_raw(Rect::new(ox + 6.0 * k, oy + 11.0 * k, 12.0 * k, 9.0 * k), col, 1.5 * k, w);
            let mut pts = vec![(8.5, 11.0), (8.5, 8.0)];
            pts.extend(arc_pts(12.0, 8.0, 3.5, PI, 1.85 * PI, 10));
            line(batch, &pts);
        }
        LineIcon::Gear => {
            // A ring with eight short rays.
            batch.outline_raw(Rect::new(ox + 9.0 * k, oy + 9.0 * k, 6.0 * k, 6.0 * k), col, 3.0 * k, w);
            for (a, b) in [((12.0, 2.5), (12.0, 5.5)), ((12.0, 18.5), (12.0, 21.5)), ((2.5, 12.0), (5.5, 12.0)), ((18.5, 12.0), (21.5, 12.0)), ((5.3, 5.3), (7.4, 7.4)), ((16.6, 16.6), (18.7, 18.7)), ((5.3, 18.7), (7.4, 16.6)), ((16.6, 7.4), (18.7, 5.3))] {
                line(batch, &[a, b]);
            }
        }
        LineIcon::Info => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(12.0, 11.0), (12.0, 17.0)]);
            batch.circle(ox + 12.0 * k, oy + 7.5 * k, 1.1 * k, col);
        }
        LineIcon::Palette => {
            // The round palette: a circle with a thumb notch at the lower right, and three dots.
            let mut pts = arc_pts(12.0, 12.0, 9.0, -FRAC_PI_2, -1.5 * PI, 30);
            pts.extend([(13.0, 19.0), (13.2, 17.6), (14.5, 16.5), (17.0, 16.5)]);
            pts.extend(arc_pts(17.0, 12.5, 4.0, FRAC_PI_2, 0.0, 8));
            pts.extend(arc_pts(12.0, 12.0, 9.0, 0.0, -FRAC_PI_2, 8));
            line(batch, &pts);
            for (x, y) in [(7.5, 11.0), (10.0, 7.5), (14.5, 7.5)] {
                batch.circle(ox + x * k, oy + y * k, 1.1 * k, col);
            }
        }
        LineIcon::Data => {
            batch.outline_raw(Rect::new(ox + 4.0 * k, oy + 5.0 * k, 16.0 * k, 6.0 * k), col, 1.5 * k, w);
            batch.outline_raw(Rect::new(ox + 4.0 * k, oy + 13.0 * k, 16.0 * k, 6.0 * k), col, 1.5 * k, w);
            batch.circle(ox + 8.0 * k, oy + 8.0 * k, 1.0 * k, col);
            batch.circle(ox + 8.0 * k, oy + 16.0 * k, 1.0 * k, col);
        }
        LineIcon::Translate => {
            line(batch, &[(4.0, 5.0), (13.0, 5.0)]);
            line(batch, &[(8.5, 3.0), (8.5, 5.0)]);
            line(batch, &[(6.0, 5.0), (6.6, 8.0), (9.0, 11.5), (12.0, 13.0)]);
            line(batch, &[(11.0, 5.0), (10.2, 8.5), (7.5, 11.8), (4.0, 13.0)]);
            line(batch, &[(13.0, 21.0), (17.0, 12.0), (21.0, 21.0)]);
            line(batch, &[(14.5, 18.0), (19.5, 18.0)]);
        }
        LineIcon::Reader => {
            // Two open pages, each with a rounded inner edge: M3 5h7a2 2 0 0 1 2 2v12a2 2 0 0 0-2-2H3z, and its mirror.
            let mut left = vec![(3.0, 5.0), (10.0, 5.0)];
            left.extend(arc_pts(10.0, 7.0, 2.0, -FRAC_PI_2, 0.0, 6));
            left.push((12.0, 19.0));
            left.extend(arc_pts(10.0, 19.0, 2.0, 0.0, -FRAC_PI_2, 6));
            left.extend([(3.0, 17.0), (3.0, 5.0)]);
            let right: Vec<(f32, f32)> = left.iter().map(|&(x, y)| (24.0 - x, y)).collect();
            line(batch, &left);
            line(batch, &right);
        }
        LineIcon::Player => {
            batch.outline_raw(Rect::new(ox + 4.0 * k, oy + 5.0 * k, 16.0 * k, 14.0 * k), col, 1.5 * k, w);
            line(batch, &[(10.0, 9.0), (15.0, 12.0), (10.0, 15.0), (10.0, 9.0)]);
        }
        LineIcon::Sliders => {
            line(batch, &[(4.0, 7.0), (14.0, 7.0)]);
            line(batch, &[(18.0, 7.0), (20.0, 7.0)]);
            line(batch, &[(4.0, 17.0), (8.0, 17.0)]);
            line(batch, &[(12.0, 17.0), (20.0, 17.0)]);
            line(batch, &[(14.0, 5.0), (14.0, 9.0)]);
            line(batch, &[(8.0, 15.0), (8.0, 19.0)]);
        }
        LineIcon::SkipPrev => {
            line(batch, &[(6.0, 5.0), (6.0, 19.0)]);
            line(batch, &[(18.0, 5.0), (9.0, 12.0), (18.0, 19.0), (18.0, 5.0)]);
        }
        LineIcon::SkipNext => {
            line(batch, &[(18.0, 5.0), (18.0, 19.0)]);
            line(batch, &[(6.0, 5.0), (15.0, 12.0), (6.0, 19.0), (6.0, 5.0)]);
        }
        LineIcon::Pause => {
            line(batch, &[(8.0, 5.0), (8.0, 19.0)]);
            line(batch, &[(16.0, 5.0), (16.0, 19.0)]);
        }
        LineIcon::Play => {
            line(batch, &[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0), (8.0, 5.0)]);
        }
        LineIcon::Chapters => {
            // Classic: a small square for each bullet, then its line.
            for y in [6.5, 12.0, 17.5] {
                batch.outline_raw(Rect::new(ox + 3.2 * k, oy + (y - 1.7) * k, 3.4 * k, 3.4 * k), col, 0.0, w);
                line(batch, &[(9.5, y), (20.5, y)]);
            }
        }
        LineIcon::List => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 5.0 * k, 18.0 * k, 14.0 * k), col, 0.0, w);
            line(batch, &[(6.0, 12.0), (11.0, 12.0)]);
            line(batch, &[(13.0, 12.0), (18.0, 12.0)]);
            line(batch, &[(6.0, 15.5), (18.0, 15.5)]);
        }
        LineIcon::Compass => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(15.5, 8.5), (13.5, 13.5), (8.5, 15.5), (10.5, 10.5), (15.5, 8.5)]);
        }
        LineIcon::Arc => {
            // From the top, clockwise, round to the left of the top: 289 degrees.
            let n = 26;
            let mut prev = p(12.0, 3.0);
            for i in 1..=n {
                let a = -std::f32::consts::FRAC_PI_2 + (289.0f32.to_radians()) * i as f32 / n as f32;
                let next = p(12.0 + 9.0 * a.cos(), 12.0 + 9.0 * a.sin());
                batch.stroke(prev.0, prev.1, next.0, next.1, w, col);
                prev = next;
            }
        }
    }
}


/// Three filled dots (More): radius 1.8 on a 24 grid.
pub fn draw_dots(batch: &mut Batch, cx: f32, cy: f32, size: f32, col: Rgba) {
    let k = size / 24.0;
    for x in [-7.0, 0.0, 7.0] {
        batch.circle(cx + x * k, cy, 1.8 * k, col);
    }
}


/// A tab's icon, drawn as the boards draw it: a 22 dp outline icon (stroke 1.9 on a 24 grid,
/// round ends), the three dots of More filled. `iy` is the top of the icon's old 16 dp
/// glyph; the 22 dp box is centred on it.
pub fn draw_tab_icon(batch: &mut Batch, t: TabShape, cx: f32, iy: f32, d: f32, col: Rgba, modern: bool) {
    let k = 22.0 * d / 24.0;
    let (ox, oy) = (cx - 11.0 * d, iy - 3.0 * d);
    let w = 1.9 * k;
    // Polyline through points on the 24 grid.
    let line = |batch: &mut Batch, pts: &[(f32, f32)]| {
        for p in pts.windows(2) {
            batch.stroke(ox + p[0].0 * k, oy + p[0].1 * k, ox + p[1].0 * k, oy + p[1].1 * k, w, col);
        }
    };
    // An arc of a circle (angles in degrees, y down), as short strokes.
    let arc = |batch: &mut Batch, (cx_, cy_, r): (f32, f32, f32), a0: f32, a1: f32| {
        let n = 10;
        let mut prev = None;
        for i in 0..=n {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            let p = (cx_ + r * a.cos(), cy_ + r * a.sin());
            if let Some(q) = prev {
                line(batch, &[q, p]);
            }
            prev = Some(p);
        }
    };
    match t {
        // Modern: books on a shelf, and a bell with a soft rim.
        TabShape::Books if modern => super::round::library_tab(&mut super::round::Pen { batch, ox, oy, k, w, col }),
        TabShape::Bell if modern => super::round::bell_tab(&mut super::round::Pen { batch, ox, oy, k, w, col }),
        TabShape::Books => {
            // The book: its page block and the foot of its cover.
            batch.outline_raw(Rect::new(ox + 4.0 * k, oy + 3.0 * k, 15.0 * k, 16.0 * k), col, 2.0 * k, w);
            line(batch, &[(4.0, 19.5), (5.0, 21.3), (6.6, 19.2)]);
            line(batch, &[(8.0, 7.0), (15.0, 7.0)]);
        }
        TabShape::Bell => {
            // The bell: dome, flared sides, rim, and the clapper.
            arc(batch, (12.0, 8.0, 6.0), 180.0, 360.0);
            line(batch, &[(18.0, 8.0), (18.6, 11.5), (19.6, 14.8), (21.0, 17.0), (3.0, 17.0), (4.4, 14.8), (5.4, 11.5), (6.0, 8.0)]);
            arc(batch, (12.0, 19.1, 1.9), 180.0, 0.0);
        }
        TabShape::Clock => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(12.0, 7.0), (12.0, 12.0), (15.0, 14.0)]);
        }
        TabShape::Compass => {
            batch.outline_raw(Rect::new(ox + 3.0 * k, oy + 3.0 * k, 18.0 * k, 18.0 * k), col, 9.0 * k, w);
            line(batch, &[(15.5, 8.5), (13.5, 13.5), (8.5, 15.5), (10.5, 10.5), (15.5, 8.5)]);
        }
        // Three filled dots. Modern's are the glass icons' (radius 1.8); Classic keeps its 1.7.
        TabShape::Dots if modern => draw_dots(batch, cx, iy + 8.0 * d, 22.0 * d, col),
        TabShape::Dots => {
            for x in [5.0, 12.0, 19.0] {
                batch.circle(ox + x * k, oy + 12.0 * k, 1.7 * k, col);
            }
        }
    }
}
