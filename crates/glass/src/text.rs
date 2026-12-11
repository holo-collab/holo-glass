//! Text helpers the pieces share: wrapping words into lines with the real font, a row's name
//! and grey line, a group's label. Copied from Holo Manga's `parts.rs` at cdd0338.

use crate::glass_parts as gp;
use crate::palette::{Palette, Role};
pub use crate::ui_parts::label_baseline;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::Rgba;
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;


/// Fully round in Modern, a plain box in Classic.
pub fn pill_r(pal: &Palette, h: f32) -> f32 {
    if pal.round { h * 0.5 } else { 0.0 }
}

/// A small grey capital label that opens a group. Not accent: blue means chosen or
/// tappable, and a label is neither.
#[allow(clippy::too_many_arguments)]
pub fn draw_section_label(gl: &Gl, r: &mut Renderer, batch: &mut Batch, pal: &Palette, d: f32, text: &str, x: f32, baseline: f32, max_w: f32) {
    let em = pal.px(Role::SectionLabel, d);
    if pal.round {
        // Modern: 13 semi-bold grey in plain words (the boards' labels are not capitals).
        r.text(gl, batch, text, x, baseline, em, max_w, Rgba::hex(pal.sub), pal.weight(Role::SectionLabel));
        return;
    }
    let up = text.to_uppercase();
    r.text_spaced(gl, batch, &up, x, baseline, em, 0.7 * d, max_w, Rgba::hex(pal.sub), pal.weight(Role::SectionLabel));
}

/// A section label placed inside the shared 18 dp label box at `left + LABEL_X_DP`.
#[allow(clippy::too_many_arguments)]
pub fn draw_section_label_box(gl: &Gl, r: &mut Renderer, batch: &mut Batch, pal: &Palette, d: f32, left: f32, box_top: f32, max_w: f32, text: &str) {
    let em = pal.px(Role::SectionLabel, d);
    draw_section_label(gl, r, batch, pal, d, text, left + gp::LABEL_X_DP * d, label_baseline(box_top, gp::LABEL_H_DP * d, em), max_w);
}

/// Sets `text` on at most two lines in `w_px` with the real font: `(lines, byte offset of
/// the second line)`. Slices only, nothing is allocated.
pub fn wrap_two(r: &mut Renderer, text: &str, em_px: f32, w_px: f32, weight: holo_glass_platform::fonts::Weight) -> (usize, usize) {
    if r.measure(text, em_px, w_px * 4.0, weight) <= w_px {
        return (1, 0);
    }
    // The longest run of whole words that fits; at least one word.
    let mut split = 0;
    for (i, c) in text.char_indices() {
        if c == ' ' && i > 0 {
            if r.measure(&text[..i], em_px, w_px * 4.0, weight) <= w_px {
                split = i + 1;
            } else {
                break;
            }
        }
    }
    if split == 0 {
        split = text.find(' ').map_or(text.len(), |i| i + 1);
    }
    (2, split.min(text.len()))
}

/// A Settings note broken into at most `max_lines` lines of whole words: each line's byte
/// range in `text`. The last line is what is left, and the text drawing cuts it with an
/// ellipsis if it is still too long. Empty text has no line.
pub fn wrap_note(r: &mut Renderer, text: &str, em_px: f32, w_px: f32, weight: holo_glass_platform::fonts::Weight, max_lines: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let rest = &text[start..];
        if out.len() + 1 >= max_lines || r.measure(rest, em_px, w_px * 4.0, weight) <= w_px {
            out.push((start, text.len()));
            break;
        }
        // The longest run of whole words that fits; at least one word.
        let mut split = 0;
        for (i, c) in rest.char_indices() {
            if c == ' ' && i > 0 {
                if r.measure(&rest[..i], em_px, w_px * 4.0, weight) <= w_px {
                    split = i;
                } else {
                    break;
                }
            }
        }
        if split == 0 {
            split = rest.find(' ').unwrap_or(rest.len());
        }
        out.push((start, start + split));
        start += split;
        while text[start..].starts_with(' ') {
            start += 1;
        }
    }
    out
}

/// True when the last line of a wrapped note is still wider than its room (it will be cut).
pub fn note_is_cut(r: &mut Renderer, text: &str, lines: &[(usize, usize)], em_px: f32, w_px: f32, weight: holo_glass_platform::fonts::Weight) -> bool {
    lines.last().is_some_and(|&(a, b)| r.measure(text[a..b].trim_end(), em_px, f32::MAX, weight) > w_px)
}

/// A row's name and its grey line, which may use two lines before it is cut. `lines` and
/// `split` are the measured answer the row's height was made from.
#[allow(clippy::too_many_arguments)]
pub fn draw_row_text(gl: &Gl, r: &mut Renderer, batch: &mut Batch, pal: &Palette, d: f32, x: f32, top: f32, w: f32, title: &str, desc: &str, lines: usize, split: usize) {
    let (te, de) = (pal.px(Role::RowTitle, d), pal.px(Role::RowDesc, d));
    // Modern: the glass grid's rows (the name 15, the grey lines 13 on an 18 line, the block
    // centred in a row 60 high or as tall as its lines); Classic: where it always was.
    let (title_base, desc_base, line_h) = if pal.round {
        // A row with no grey line (52 high) centres its name alone.
        let n = if desc.is_empty() { 0 } else { lines.max(1) };
        let (t, ds) = gp::row_baselines_for_em_dp(gp::row_min_dp(n), n, te / d, de / d);
        (top + t * d, top + ds * d, gp::ROW_DESC_LINE_DP * d)
    } else if desc.is_empty() {
        (top + 34.0 * d, top + 44.0 * d, de * 1.3)
    } else {
        (top + 25.0 * d, top + 44.0 * d, de * 1.3)
    };
    r.text(gl, batch, title, x, title_base, te, w, Rgba::hex(pal.text), pal.weight(Role::RowTitle));
    let col = Rgba::hex(pal.sub);
    if lines <= 1 || split == 0 || split >= desc.len() {
        r.text(gl, batch, desc, x, desc_base, de, w, col, pal.weight(Role::RowDesc));
    } else {
        r.text(gl, batch, desc[..split].trim_end(), x, desc_base, de, w, col, pal.weight(Role::RowDesc));
        r.text(gl, batch, &desc[split..], x, desc_base + line_h, de, w, col, pal.weight(Role::RowDesc));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{CLASSIC, MODERN_DARK, MODERN_LIGHT};

    #[test]
    fn classic_parts_stay_square_and_modern_ones_are_pills() {
        for h in [36.0_f32, 40.0, 54.0, 100.0] {
            assert_eq!(pill_r(&CLASSIC, h), 0.0);
            assert_eq!(pill_r(&MODERN_DARK, h), h * 0.5);
            assert_eq!(pill_r(&MODERN_LIGHT, h), h * 0.5);
        }
        assert_eq!([CLASSIC.r_cover, CLASSIC.r_card, CLASSIC.r_button, CLASSIC.r_sheet], [0.0; 4]);
    }
}
