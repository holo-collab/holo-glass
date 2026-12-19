//! The icons: their names, and their drawing in Classic's and in Modern's manner.

pub(crate) mod filled;
pub(crate) mod line;
pub(crate) mod round;
#[cfg(test)]
mod filled_icon_tests;
#[cfg(test)]
mod icon_style_tests;

pub use line::{draw_dots, draw_line_icon, draw_tab_icon};

use holo_glass_draw::batch::Batch;
use holo_glass_draw::Rgba;
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;

/// The small icons of the Library's notes, menu, tray and empty page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineIcon {
    Book,
    Select,
    Eye,
    EyeOff,
    Down,
    Tag,
    Trash,
    PhoneDown,
    Filter,
    /// A circle missing a quarter: the pill's "working" mark.
    Arc,
    /// A clock face (the note on Updates).
    Clock,
    /// A puzzle piece (Extensions).
    Puzzle,
    /// A globe (Languages).
    Globe,
    /// A pin, outlined; and a filled one for a pinned source.
    Pin,
    PinFilled,
    /// An arrow round a circle (try again).
    Retry,
    /// A circle with an exclamation mark.
    Alert,
    /// A chevron pointing right.
    Chev,
    Plus,
    Search,
    /// A play triangle, outlined.
    PlayOutline,
    /// Two sheets (copy).
    Copy,
    /// The outline icons of the More and Settings rows.
    Lock,
    /// The same padlock with its shackle lifted: the Private chip while it is unlocked.
    LockOpen,
    Gear,
    Info,
    Palette,
    Data,
    Translate,
    Reader,
    Player,
    Compass,
    /// Two sliders (reader settings).
    Sliders,
    /// An arrow against a bar, pointing left: previous chapter, back some seconds.
    SkipPrev,
    /// The same pointing right.
    SkipNext,
    /// Two upright bars.
    Pause,
    /// A play triangle, stroked.
    Play,
    /// A captions box.
    List,
    /// Three bullets with a line each (the chapter and episode list): round dots in Modern, small
    /// squares in Classic.
    Chapters,
    /// Four corners pointing out (go full screen) and in (leave it).
    Expand,
    Shrink,
    /// A phone with an arrow bending round it: turn the screen (the player's rotate button).
    Rotate,
}

/// The five shapes of the bottom bar's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabShape {
    Books,
    Bell,
    Clock,
    Compass,
    Dots,
}

/// Any icon the kit draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Line(LineIcon),
    Tab(TabShape),
}

/// Draws `icon` centred at (`cx`, `cy`), `size` across, in `col`. `round` is Modern's manner: the
/// rounded drawing where an icon has one, else the Classic one; a tab icon is then the filled
/// shape of the glass tab bars, and in Classic its outline.
pub fn draw_icon(batch: &mut Batch, icon: Icon, cx: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    match icon {
        Icon::Line(l) => line::draw_line_icon(batch, l, cx, cy, size, col, round),
        Icon::Tab(t) if round => filled::draw(batch, t, cx, cy, size, col),
        // Classic's outline icons sit in a box 22 across (its density is the size over 22).
        Icon::Tab(t) => {
            let d = size / BAR_ICON_FILLED_DP;
            line::draw_tab_icon(batch, t, cx, cy - 8.0 * d, d, col, false);
        }
    }
}

/// How wide the phone's bottom bar draws its filled icons.
pub const BAR_ICON_FILLED_DP: f32 = 26.0;

/// A tab's icon as the glass tab bars draw it: a filled shape in Modern, or its 22 dp outline
/// in Classic, `size_dp` across, centred on (`cx`, `cy`).
pub fn draw_tab_icon_filled(batch: &mut Batch, t: TabShape, cx: f32, cy: f32, d: f32, size_dp: f32, col: Rgba, round: bool) {
    if !round {
        let dd = d * size_dp / BAR_ICON_FILLED_DP;
        draw_tab_icon(batch, t, cx, cy - 8.0 * dd, dd, col, false);
        return;
    }
    filled::draw(batch, t, cx, cy, size_dp * d, col);
}

/// Fast-path filled tab icon: rasterizes once into the renderer's R8 glyph atlas and emits a
/// single tinted quad per frame (instead of ~350 per-scanline rectangles + allocations).
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_icon_filled_cached(gl: &Gl, r: &mut Renderer, batch: &mut Batch, t: TabShape, cx: f32, cy: f32, d: f32, size_dp: f32, col: Rgba, round: bool) {
    if !round {
        let dd = d * size_dp / BAR_ICON_FILLED_DP;
        draw_tab_icon(batch, t, cx, cy - 8.0 * dd, dd, col, false);
        return;
    }
    let px = (size_dp * d).round().max(1.0) as u32;
    let key = 0x5441_4249_434F_4E00u64 | (t as u64);
    let x = (cx - px as f32 * 0.5).round();
    let y = (cy - px as f32 * 0.5).round();
    if !r.mask(gl, batch, key, px, px, x, y, col, || filled::rasterize_mask(t, px)) {
        filled::draw(batch, t, cx, cy, size_dp * d, col);
    }
}

/// The puzzle piece's outline on the 24 grid: one clean shape for both looks.
pub fn puzzle_points() -> Vec<(f32, f32)> {
    use crate::glass::arc_pts;
    use std::f32::consts::PI;
    let (x0, x1, y0, y1, r) = (4.0_f32, 18.0, 7.0, 21.0, 2.5);
    let mut p = vec![(x0, y0), (10.0 - r + 1.0, y0)];
    p.extend(arc_pts(11.0, y0, r, PI, 2.0 * PI, 12));
    p.extend([(x1, y0), (x1, 14.0 - r)]);
    p.extend(arc_pts(x1, 14.0, r, -PI / 2.0, PI / 2.0, 12));
    p.extend([(x1, y1), (11.0 + r, y1)]);
    p.extend(arc_pts(11.0, y1, r, 0.0, -PI, 12));
    p.extend([(x0, y1), (x0, 14.0 + r)]);
    p.extend(arc_pts(x0, 14.0, r, PI / 2.0, -PI / 2.0, 12));
    p.extend([(x0, y0)]);
    p
}

fn ink_span(batch: &Batch, from: usize) -> Option<(f32, f32)> {
    let mut span: Option<(f32, f32)> = None;
    for i in &batch.instances()[from.min(batch.len())..] {
        let (l, r) = (i.rect[0], i.rect[0] + i.rect[2]);
        span = Some(span.map_or((l, r), |(a, b)| (a.min(l), b.max(r))));
    }
    span
}

/// Moves what was drawn since `from` so its ink starts at `x`.
pub fn snap_ink_left(batch: &mut Batch, from: usize, x: f32) {
    if let Some((l, _)) = ink_span(batch, from) {
        batch.shift_x(from, x - l);
    }
}

/// Moves what was drawn since `from` up or down so the middle of its ink is at `y`.
pub fn snap_ink_centre_y(batch: &mut Batch, from: usize, y: f32) {
    if let Some((t, b)) = ink_rows(batch, from) {
        batch.shift_y(from, y - (t + b) * 0.5);
    }
}

/// Moves what was drawn since `from` so its ink ends at `x`.
pub fn snap_ink_right(batch: &mut Batch, from: usize, x: f32) {
    if let Some((_, r)) = ink_span(batch, from) {
        batch.shift_x(from, x - r);
    }
}

fn ink_rows(batch: &Batch, from: usize) -> Option<(f32, f32)> {
    let mut span: Option<(f32, f32)> = None;
    for i in &batch.instances()[from.min(batch.len())..] {
        let (t, b) = (i.rect[1], i.rect[1] + i.rect[3]);
        span = Some(span.map_or((t, b), |(a, c)| (a.min(t), c.max(b))));
    }
    span
}

const LEAD_INK_H_DP: f32 = 18.0;
const LEAD_ICON_PX_DP: f32 = 22.0;

/// A row's lead icon: its ink starts at `left` and sits centred on `cy`, scaled to 18 dp tall.
pub fn draw_lead_icon(batch: &mut Batch, icon: LineIcon, left: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    let from = batch.len();
    draw_line_icon(batch, icon, left + size * 0.5, cy, size, col, round);
    if let Some((t, b)) = ink_rows(batch, from) {
        let k = (LEAD_INK_H_DP * size / LEAD_ICON_PX_DP / (b - t)).clamp(0.8, 1.25);
        batch.scale_about(from, left, (t + b) * 0.5, k);
    }
    snap_ink_left(batch, from, left);
    snap_ink_centre_y(batch, from, cy);
}

/// A row's end icon: its ink ends at `right`.
pub fn draw_end_icon(batch: &mut Batch, icon: LineIcon, right: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    let from = batch.len();
    draw_line_icon(batch, icon, right - size * 0.5, cy, size, col, round);
    snap_ink_right(batch, from, right);
}

/// Software-rasterizes monochrome `KIND_SHAPE` instances from a temporary `Batch` into a tightly
/// packed R8 coverage mask matching `UI_SHAPE_WGSL` (used once per `(LineIcon, px, round)` to
/// cache 50-300 circle-dot stroke icons as a single `KIND_GLYPH` quad in the glyph atlas).
fn rasterize_line_batch(b: &Batch, w: u32, h: u32) -> Vec<u8> {
    let (wi, hi) = (w as usize, h as usize);
    let mut acc = vec![0.0f32; wi * hi];
    for inst in b.instances() {
        let [rx, ry, rw, rh] = inst.rect;
        if rw <= 0.0 || rh <= 0.0 || inst.color[3] <= 0.0001 {
            continue;
        }
        let hx = rw * 0.5;
        let hy = rh * 0.5;
        let cx = rx + hx;
        let cy = ry + hy;
        let rad_top = inst.params[0];
        let stroke_w = inst.params[1];
        let soft = inst.params[2];
        let own_tb = inst.extra[3] > 0.5;
        let rad_bot = inst.extra[2];
        let pad = soft.max(1.5);
        let x0 = ((rx - pad).floor().max(0.0) as usize).min(wi);
        let y0 = ((ry - pad).floor().max(0.0) as usize).min(hi);
        let x1 = ((rx + rw + pad).ceil().max(0.0) as usize).min(wi);
        let y1 = ((ry + rh + pad).ceil().max(0.0) as usize).min(hi);
        let alpha_in = inst.color[3];
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let rad = if own_tb && dy > 0.0 { rad_bot } else { rad_top }.min(hx.min(hy));
            let qy = dy.abs() - hy + rad;
            let row = py * wi;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let qx = dx.abs() - hx + rad;
                let d = if qx > 0.0 && qy > 0.0 {
                    (qx * qx + qy * qy).sqrt() - rad
                } else {
                    qx.max(qy) - rad
                };
                let mut a = if soft > 0.0 {
                    let t = ((d + soft) / soft).clamp(0.0, 1.0);
                    1.0 - t * t * (3.0 - 2.0 * t)
                } else {
                    (0.5 - d).clamp(0.0, 1.0)
                };
                if stroke_w > 0.0 {
                    a *= (0.5 + d + stroke_w).clamp(0.0, 1.0);
                }
                let s = a * alpha_in;
                if s > 0.0001 {
                    let dst = &mut acc[row + px];
                    *dst = *dst + s * (1.0 - *dst);
                }
            }
        }
    }
    acc.into_iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect()
}

/// Fast-path cached line icon: rasterizes once into the renderer's R8 glyph atlas and emits a
/// single `KIND_GLYPH` quad on `UI_FAST_WGSL` instead of 50-250 overlapping `UiShape` stroke dots.
#[allow(clippy::too_many_arguments)]
pub fn draw_line_icon_cached(gl: &Gl, r: &mut Renderer, batch: &mut Batch, icon: LineIcon, cx: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    let s_px = size.round().max(1.0) as u32;
    let box_px = s_px + 4;
    let key = 0x4C49_4E45_4943_0000u64 | ((round as u64) << 16) | (icon as u64);
    let x = (cx - box_px as f32 * 0.5).round();
    let y = (cy - box_px as f32 * 0.5).round();
    if !r.mask(gl, batch, key, box_px, box_px, x, y, col, || {
        let mut tmp = Batch::new();
        let half = box_px as f32 * 0.5;
        draw_line_icon(&mut tmp, icon, half, half, s_px as f32, Rgba::hex(0xFFFFFF), round);
        rasterize_line_batch(&tmp, box_px, box_px)
    }) {
        draw_line_icon(batch, icon, cx, cy, size, col, round);
    }
}

/// Fast-path cached right-aligned end icon (matches `draw_end_icon`'s right-ink snap).
#[allow(clippy::too_many_arguments)]
pub fn draw_end_icon_cached(gl: &Gl, r: &mut Renderer, batch: &mut Batch, icon: LineIcon, right: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    let s_px = size.round().max(1.0) as u32;
    let box_px = s_px + 4;
    let key = 0x4C49_4E45_454E_0000u64 | ((round as u64) << 16) | (icon as u64);
    let pad_r = 2.0f32;
    let x = (right + pad_r - box_px as f32).round();
    let y = (cy - box_px as f32 * 0.5).round();
    if !r.mask(gl, batch, key, box_px, box_px, x, y, col, || {
        let mut tmp = Batch::new();
        let half = box_px as f32 * 0.5;
        draw_end_icon(&mut tmp, icon, box_px as f32 - pad_r, half, s_px as f32, Rgba::hex(0xFFFFFF), round);
        rasterize_line_batch(&tmp, box_px, box_px)
    }) {
        draw_end_icon(batch, icon, right, cy, size, col, round);
    }
}
