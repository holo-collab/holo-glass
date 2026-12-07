//! Buttons, switches, chips, the segmented picker and the slider: where each sits and what a
//! touch lands on. Drawing comes later; the numbers are Holo Manga's (`glass_parts`, `ui_parts`).

use crate::glass_parts as gp;
use crate::theme::Theme;
use crate::ui_parts;
use holo_glass_draw::Rect;

mod draw;
pub use draw::*;

pub use crate::glass_parts::{Capsule, Segmented, capsule, round_button, segmented, switch_knob, text_capsule};
pub use crate::ui_parts::{ButtonKind, ButtonSize};

/// What the app says about a button.
#[derive(Clone, Copy, Debug)]
pub struct Button<'a> {
    pub label: &'a str,
    pub kind: ButtonKind,
    pub danger: bool,
    pub size: ButtonSize,
}

/// The button's rectangle: as wide as its words (`label_w`, pixels) plus the padding, as high as
/// its size asks in this look, right edge at `right`, centred on `cy`.
pub fn button_rect(b: &Button, right: f32, cy: f32, label_w: f32, theme: &Theme, d: f32) -> Rect {
    let w = ui_parts::button_width(label_w, 0.0, d);
    ui_parts::button_rect(right, cy, w, ui_parts::button_h_dp(b.size, theme.modern()), d)
}

/// A switch: 64 by 28 dp, right edge at `right`, centred on `cy`.
pub fn switch_rect(right: f32, cy: f32, d: f32) -> Rect {
    let (w, h) = (gp::SWITCH_W_DP * d, gp::SWITCH_H_DP * d);
    Rect::new(right - w, cy - h * 0.5, w, h)
}

/// A tick (selected or empty ring): a square centred on (`cx`, `cy`).
pub fn tick_rect(cx: f32, cy: f32, d: f32) -> Rect {
    let s = gp::TICK_DP * d;
    Rect::new(cx - s * 0.5, cy - s * 0.5, s, s)
}

/// A row of chips, in pixels, after its scroll.
#[derive(Clone, Debug, PartialEq)]
pub struct ChipRow {
    pub rects: Vec<Rect>,
    pub right: f32,
    /// The last chip runs past `right`: the end of the row fades out.
    pub fade: bool,
}

/// Chips left to right from `x`, one per entry of `label_ws` (their words' widths), 8 dp apart,
/// all shifted left by `scroll`. The row is cut at `right`.
pub fn chip_row(x: f32, y: f32, right: f32, label_ws: &[f32], scroll: f32, d: f32) -> ChipRow {
    let mut rects = Vec::with_capacity(label_ws.len());
    let mut at = x;
    for &w in label_ws {
        let r = gp::chip_rect(at, y, w, d);
        at = r.x + r.w + gp::CHIP_GAP_DP * d;
        rects.push(Rect { x: r.x - scroll, ..r });
    }
    let fade = rects.last().is_some_and(|r| r.x + r.w > right);
    ChipRow { rects, right, fade }
}

impl ChipRow {
    /// The chip a point is on, if any (a chip cut off by the row's end does not count past it).
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if x >= self.right {
            return None;
        }
        self.rects.iter().position(|r| r.contains(x, y))
    }
}

/// What the app says about a slider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slider {
    pub frac: f32,
    pub from_right: bool,
    pub held: bool,
}

/// The value a finger at `x` means on a slider whose touch area is `touch`: 0 at its left edge,
/// 1 at its right (turned round when `from_right`), clamped.
pub fn slider_value_at(touch: Rect, x: f32, from_right: bool) -> f32 {
    let v = ((x - touch.x) / touch.w.max(1.0)).clamp(0.0, 1.0);
    if from_right { 1.0 - v } else { v }
}

#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "wgpu", feature = "samples"))]
mod draw_tests;
