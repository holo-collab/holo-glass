//! Dropped into a throwaway copy of Holo Manga at cdd0338 (as `crates/ui/src/kit_fixtures.rs`, a
//! child of `draw_ui` so it sees that file's private drawing functions). It draws every kit sample
//! with Holo Manga's own functions and writes, per kind and variant, the picture and the list of
//! instances. Holo Manga draws these pieces inside screens that need a whole `AppState`; here an
//! `AppState` is built only for the palette, the density and the page colour its functions read.
//! Each piece is placed the way the kit's samples place it (the sample words are `kit_values`, the
//! busy page is `kit_page`), with Holo Manga's own layout numbers (`glass_parts`, `ui_parts`).
//!
//! `HG_FIXTURE_OUT=<folder>` says where the files go; the test panics without it.

use super::kit_page::sample_page;
use super::kit_values as v;
use super::*;
use manga_core::model::{Look, ThemeMode};
use manga_core::ui::glass_parts as gp;
use manga_core::ui::ui_parts::{self, label_baseline, ButtonKind, ButtonSize};
use manga_draw::batch::{Batch, Instance};
use manga_platform::gpu::Gl;
use manga_platform::render::{GlassPress, Renderer, RendererConfig};

const W: f32 = 780.0;
const H: f32 = 1688.0;
const D: f32 = 2.0;
const TOP_INS: f32 = 48.0;
const BOT_INS: f32 = 32.0;

/// name, look, dark, frosted (the kit's VARIANTS).
const VARIANTS: [(&str, Look, bool, bool); 4] = [
    ("modern-dark", Look::Modern, true, true),
    ("modern-light", Look::Modern, false, true),
    ("modern-dark-solid", Look::Modern, true, false),
    ("classic", Look::Classic, true, true),
];

/// The kinds, by the kit's `Kind::name`.
const KINDS: [&str; 16] = ["button", "switch", "chips", "segmented", "slider", "rows", "list", "sheet", "alert", "text-dialog", "menu", "top-bar", "tab-bar", "search-field", "toast", "progress"];

/// Kinds drawn on the theme's plain page; the others on the busy picture.
fn on_page(kind: &str) -> bool {
    matches!(kind, "switch" | "chips" | "segmented" | "rows" | "top-bar" | "search-field" | "progress")
}

fn state(variant: usize) -> AppState {
    let (_, look, dark, frosted) = VARIANTS[variant];
    let mut st = AppState::new(D);
    st.settings.look = look;
    st.settings.theme_mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
    st.settings.frosted_glass = frosted;
    st.system_dark = dark;
    st.width = W;
    st.height = H;
    st.top_ins = TOP_INS;
    st.bot_ins = BOT_INS;
    st
}

fn union(rects: &[Rect]) -> Rect {
    let x0 = rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
    let y0 = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let x1 = rects.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
    let y1 = rects.iter().map(|r| r.y + r.h).fold(f32::MIN, f32::max);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn mid(b: Rect) -> (f32, f32) {
    (b.x + b.w * 0.5, b.y + b.h * 0.5)
}

/// What a word measures as the words of a button, a capsule or a chip of `role` (at most 240 dp).
fn label_w(r: &mut Renderer, pal: &Palette, role: Role, text: &str) -> f32 {
    r.measure(text, pal.px(role, D), 240.0 * D, pal.weight(role))
}

/// Where the sample parts start: left edge, top and right edge.
fn column() -> (f32, f32, f32) {
    (v::SIDE_DP * D, TOP_INS + v::HEADER_DP * D, W - v::SIDE_DP * D)
}

struct Ctx<'a> {
    gl: &'a Gl,
    r: &'a mut Renderer,
    st: &'a AppState,
    pal: &'static Palette,
}

impl Ctx<'_> {
    fn fill(&self) -> Fill {
        control_glass(self.st)
    }
    fn under(&self) -> u32 {
        bg(self.st)
    }
}

// ---- Controls ----

fn button_specs() -> [(&'static str, ButtonKind, bool, ButtonSize); 4] {
    [
        (v::BUTTON_PRIMARY, ButtonKind::Primary, false, ButtonSize::Main),
        (v::BUTTON_TINTED, ButtonKind::Tinted, false, ButtonSize::Row),
        (v::BUTTON_QUIET, ButtonKind::Quiet, false, ButtonSize::Standard),
        (v::BUTTON_DANGER, ButtonKind::Quiet, true, ButtonSize::Row),
    ]
}

/// The button parts left to right, wrapped at the right edge, as the kit's sample lays them.
fn button_parts(c: &mut Ctx, guess: bool) -> Vec<Rect> {
    let (left, top, right) = column();
    let gap = v::STACK_GAP_DP * D;
    let pal = c.pal;
    let mut ws: Vec<f32> = Vec::new();
    for (label, kind, _, _) in button_specs() {
        let role = if kind == ButtonKind::Primary { Role::PrimaryButton } else { Role::Button };
        ws.push(if guess { label.chars().count() as f32 * v::LETTER_DP * D } else { label_w(c.r, pal, role, label) });
    }
    let tw = if guess { v::BUTTON_TEXT_CAPSULE.chars().count() as f32 * v::LETTER_DP * D } else { label_w(c.r, pal, Role::Button, v::BUTTON_TEXT_CAPSULE) };
    let specs = button_specs();
    let make = |i: usize, right: f32, cy: f32| -> Rect {
        match i {
            0..=3 => {
                let (_, _, _, size) = specs[i];
                let w = ui_parts::button_width(ws[i], 0.0, D);
                ui_parts::button_rect(right, cy, w, ui_parts::button_h_dp(size, pal.round), D)
            }
            4 => gp::capsule(right, cy, v::CAPSULE_BUTTONS, D).rect,
            5 => gp::round_button(right - 44.0 * D, cy, D),
            _ => gp::text_capsule(right, cy, tw, D),
        }
    };
    let (mut x, mut y, mut row_h) = (left, top, 0.0f32);
    let mut out = Vec::new();
    for i in 0..7 {
        let probe = make(i, 0.0, 0.0);
        if x > left && x + probe.w > right {
            x = left;
            y += row_h + gap;
            row_h = 0.0;
        }
        out.push(make(i, x + probe.w, y + probe.h * 0.5));
        x += probe.w + gap;
        row_h = row_h.max(probe.h);
    }
    out
}

fn draw_buttons(c: &mut Ctx, b: &mut Batch) {
    let (pal, fill, under) = (c.pal, c.fill(), c.under());
    let parts = button_parts(c, false);
    for (i, (label, kind, danger, _)) in button_specs().into_iter().enumerate() {
        glass::draw_button(c.gl, c.r, b, pal, D, parts[i], label, kind, danger);
    }
    let cap = parts[4];
    let capsule = gp::capsule(cap.x + cap.w, cap.y + cap.h * 0.5, v::CAPSULE_BUTTONS, D);
    glass::draw_capsule(b, pal, D, capsule.rect, fill, under);
    let ink = glass::glass_ink(pal, false);
    let (x, y) = mid(capsule.boxes[0]);
    glass::draw_line_icon(b, LineIcon::Search, x, y, 20.0 * D, ink);
    let (x, y) = mid(capsule.boxes[1]);
    glass::draw_line_icon(b, LineIcon::Filter, x, y, 20.0 * D, ink);
    let (x, y) = mid(capsule.boxes[2]);
    glass::draw_dots(b, x, y, 20.0 * D, ink);
    let round = parts[5];
    glass::draw_capsule(b, pal, D, round, fill, under);
    glass::draw_back_chevron(b, round.x + round.w * 0.5, round.y + round.h * 0.5, D, ink);
    glass::draw_text_capsule(c.gl, c.r, b, pal, D, parts[6], v::BUTTON_TEXT_CAPSULE, fill, under, ink);
}

fn switch_parts() -> Vec<Rect> {
    let (_, top, right) = column();
    let row = 56.0 * D;
    let mut out = Vec::new();
    for i in 0..v::SWITCH_ROWS.len() {
        let (w, h) = (gp::SWITCH_W_DP * D, gp::SWITCH_H_DP * D);
        out.push(Rect::new(right - w, top + row * (i as f32 + 0.5) - h * 0.5, w, h));
    }
    for i in 0..v::TICK_ROWS.len() {
        let n = (v::SWITCH_ROWS.len() + i) as f32;
        let s = gp::TICK_DP * D;
        let (cx, cy) = (right - 12.0 * D, top + row * (n + 0.5));
        out.push(Rect::new(cx - s * 0.5, cy - s * 0.5, s, s));
    }
    out
}

fn draw_switches(c: &mut Ctx, b: &mut Batch) {
    let parts = switch_parts();
    let n = v::SWITCH_ROWS.len();
    for (i, on) in v::SWITCH_ROWS.into_iter().enumerate() {
        glass::draw_switch(b, c.pal, D, parts[i], on);
    }
    for (i, selected) in v::TICK_ROWS.into_iter().enumerate() {
        let t = parts[n + i];
        glass::draw_tick(b, c.pal, D, t.x + t.w * 0.5, t.y + t.h * 0.5, selected);
    }
}

fn draw_chips(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    let (left, top, _) = column();
    let right = W;
    let ws: Vec<f32> = v::CHIPS.iter().map(|t| label_w(c.r, pal, Role::Chip, t)).collect();
    let mut at = left;
    let mut rects = Vec::new();
    for w in ws {
        let r = gp::chip_rect(at, top, w, D);
        at = r.x + r.w + gp::CHIP_GAP_DP * D;
        rects.push(r);
    }
    let fade = rects.last().is_some_and(|r| r.x + r.w > right);
    for (i, (rect, label)) in rects.iter().zip(v::CHIPS).enumerate() {
        if rect.x + rect.w <= 0.0 || rect.x >= right {
            continue;
        }
        glass::draw_row_chip(c.gl, c.r, b, pal, D, *rect, label, i == v::CHIP_CHOSEN, c.st.settings.frosted_glass);
    }
    if pal.round && fade {
        glass::draw_chip_fade(b, D, right, rects[0].y, rects[0].h, pal.bg);
    }
}

fn draw_segmented(c: &mut Ctx, b: &mut Batch) {
    let (left, top, _) = column();
    let seg = gp::segmented(left, top, v::SEGMENT_W_DP * D, v::SEGMENTS.len(), D);
    glass::draw_segmented(c.gl, c.r, b, c.pal, D, &seg, &v::SEGMENTS, v::SEGMENT_ACTIVE);
}

fn draw_slider(c: &mut Ctx, b: &mut Batch) {
    let (left, top, right) = column();
    let touch = Rect::new(left, top, right - left, 44.0 * D);
    crate::media_draw::slider_for(b, c.st, touch, v::SLIDER_FRAC, false, false);
}

// ---- Lists ----

struct Rows {
    card: Rect,
    label: Rect,
    rows: Vec<(Rect, gp::RowGrid)>,
    note: gp::NoteLine,
}

fn rows_ends() -> [gp::RowEnd; 5] {
    [gp::RowEnd::None, gp::RowEnd::Glyph, gp::RowEnd::Switch, gp::RowEnd::Switch, gp::RowEnd::Glyph]
}

fn rows_leads() -> [gp::RowLead; 5] {
    [gp::RowLead::Icon, gp::RowLead::None, gp::RowLead::None, gp::RowLead::None, gp::RowLead::None]
}

/// The card laid out from the description lines the drawing measured.
fn rows_layout(lines: &[usize; 5]) -> Rows {
    let (_, mut top, _) = column();
    if W > H {
        top = TOP_INS - gp::LABEL_TOP_DP * D;
    }
    let mut y = top + gp::LABEL_TOP_DP * D;
    let label = Rect::new(gp::LABEL_X_DP * D, y, (W - 32.0 * D).max(1.0), gp::LABEL_H_DP * D);
    y += (gp::LABEL_H_DP + gp::LABEL_BOTTOM_DP) * D;
    let side = ui_parts::MARGIN_DP * D;
    let (cx, cw) = (side, (W - 2.0 * side).max(1.0));
    let card_top = y;
    let (ends, leads) = (rows_ends(), rows_leads());
    let mut rows = Vec::new();
    for i in 0..5 {
        let h = gp::row_min_dp(lines[i]) * D;
        let r = Rect::new(cx, y, cw, h);
        rows.push((r, gp::row_grid(r, leads[i], ends[i], D)));
        y += h;
    }
    let card = Rect::new(cx, card_top, cw, y - card_top);
    let note = gp::note_line(0.0, y + gp::NOTE_TOP_DP * D, W, false, D);
    Rows { card, label, rows, note }
}

fn draw_rows(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    let em = pal.px(Role::RowDesc, D);
    // The description lines as the drawing sets them.
    let side = ui_parts::MARGIN_DP * D;
    let cw = (W - 2.0 * side).max(1.0);
    let mut lines = [0usize; 5];
    for i in 0..5 {
        if v::ROWS_DESCS[i].is_empty() {
            continue;
        }
        let g = gp::row_grid(Rect::new(0.0, 0.0, cw, gp::row_min_dp(0) * D), rows_leads()[i], rows_ends()[i], D);
        lines[i] = crate::parts::wrap_two(c.r, v::ROWS_DESCS[i], em, g.text_w, pal.weight(Role::RowDesc)).0;
    }
    let l = rows_layout(&lines);
    glass::draw_label(c.gl, c.r, b, pal, D, 0.0, l.label.y, l.label.w, v::ROWS_LABEL);
    b.rect(Rect::new(l.card.x, l.card.y, l.card.w, l.card.h - D), Rgba::hex(pal.card), pal.r_card * D);
    for (i, (rect, g)) in l.rows.iter().copied().enumerate() {
        if i > 0 {
            crate::settings_draw::rule_from(b, pal, D, rect, rect.y, g.text_x);
        }
        if i == 0 {
            draw_grid_ends(b, pal, D, &g, Some(LineIcon::Palette), None);
            // The row has no end part here: its grid has none, so only the icon was drawn.
        }
        let desc = v::ROWS_DESCS[i];
        let (n, split) = if desc.is_empty() { (0, 0) } else { crate::parts::wrap_two(c.r, desc, em, g.text_w, pal.weight(Role::RowDesc)) };
        crate::parts::draw_row_text(c.gl, c.r, b, pal, D, g.text_x, rect.y, g.text_w, v::ROWS_TITLES[i], desc, n, split);
        let Some(e) = g.end else { continue };
        match i {
            1 => {
                draw_row_chevron(b, pal, D, e);
                let value_w = c.r.measure(v::ROWS_VALUE, pal.px(Role::RowValue, D), 132.0 * D, pal.weight(Role::RowValue));
                c.r.text(c.gl, b, v::ROWS_VALUE, row_value_right(e, D, false) - value_w, rect.y + rect.h * 0.5 + 0.36 * pal.px(Role::RowValue, D), pal.px(Role::RowValue, D), 132.0 * D, Rgba::hex(pal.sub), pal.weight(Role::RowValue));
            }
            2 => glass::draw_switch(b, pal, D, e, true),
            3 => glass::draw_switch(b, pal, D, e, false),
            _ => glass::draw_tick(b, pal, D, e.x + e.w * 0.5, e.y + e.h * 0.5, true),
        }
    }
    glass::draw_note(c.gl, c.r, b, pal, D, 0.0, l.card.y + l.card.h + gp::NOTE_TOP_DP * D, W, v::ROWS_NOTE, None);
}

/// The sample list: a sheet along the bottom of 40 rows, three with their own looks.
fn list_frame() -> (gp::ListFrame, f32) {
    let w = (W - 2.0 * gp::SHEET_SIDE_DP * D).min(520.0 * D).max(1.0);
    let row_h = gp::LIST_ROW_DP * D;
    let body = v::LIST_ROWS as f32 * row_h;
    let h = (gp::list_chrome_dp(true) * D + body).min(H * 0.62);
    let bottom = H - BOT_INS - gp::SHEET_BOTTOM_DP * D;
    (gp::list_frame(Rect::new((W - w) * 0.5, bottom - h, w, h), true, D), row_h)
}

fn draw_list(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    let (frame, row_h) = list_frame();
    // The panel's glass as the panel draws it grown (Holo Manga's `grow::finish`).
    let m = frame.panel;
    let shape = manga_core::motion::menu_shape(1.0, false, [m.x, m.y, m.w, m.h], gp::SHEET_R_DP * D, [m.x, m.y, m.w, m.h], gp::SHEET_R_DP * D);
    let live = manga_draw::glass::Live { materialise: shape.materialise, thickness: shape.thickness, ..Default::default() };
    glass::draw_menu_frame_live(b, pal, D, m, shape.radius, c.fill(), c.under(), live);
    let names: Vec<String> = (1..=v::LIST_ROWS).map(|i| format!("{} {i}", v::LIST_NAME)).collect();
    let line = |i: usize| {
        let heading = v::LIST_HEADINGS.iter().position(|&h| h == i);
        crate::list_part::ListLine {
            name: heading.map_or(names[i].as_str(), |h| v::LIST_HEADING_NAMES[h]),
            sub: "",
            current: i == v::LIST_CURRENT,
            read: false,
            downloaded: i == v::LIST_MARKED,
            heading: heading.is_some(),
            wrap: false,
        }
    };
    let (ink, soft) = (Rgba::hex(pal.text), glass::glass_ink(pal, false));
    let spec = crate::list_part::ListSpec { title: v::LIST_TITLE, count: v::LIST_COUNT, frame, row_h, scroll: 0.0, rows: v::LIST_ROWS, line: &line, bar_fill: c.fill(), bar_under: c.under() };
    crate::list_part::draw_list(c.gl, c.r, b, c.st, pal, ink, soft, &spec);
}

// ---- Overlays ----

fn scrim(c: &Ctx, b: &mut Batch) {
    glass::draw_scrim(b, c.pal, Rect::new(0.0, 0.0, W, H));
}

fn draw_sheet(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    let lift = if BOT_INS > 32.0 * D { BOT_INS } else { 0.0 };
    let row_h = 60.0 * D;
    let n = v::SHEET_ROWS.len();
    let rows_h = n as f32 * row_h;
    let sheet = gp::sheet(W, H - lift, rows_h, D);
    let top = gp::sheet_rows_top(sheet, D);
    let rows: Vec<Rect> = (0..n).map(|i| Rect::new(sheet.x, top + i as f32 * row_h, sheet.w, row_h)).collect();
    let cancel = gp::sheet_cancel(sheet, rows_h, D);
    scrim(c, b);
    if pal.round {
        glass::draw_sheet_frame(b, pal, D, sheet, c.fill(), c.under());
    } else {
        b.rect(sheet, Rgba::hex(pal.menu), 0.0);
        b.outline(sheet, Rgba::hex(pal.accent).with_alpha(0.55), 0.0, D);
    }
    let ink = Rgba::hex(pal.text);
    let em = pal.px(Role::SubTitle, D);
    c.r.text(c.gl, b, v::SHEET_TITLE, sheet.x + 20.0 * D, label_baseline(sheet.y + (8.0 + gp::GRAB_H_DP + 8.0 + 4.0) * D, 21.0 * D, em), em, sheet.w - 40.0 * D, ink, pal.weight(Role::SubTitle));
    let tem = pal.px(Role::RowTitle, D);
    for (i, (row, name)) in rows.iter().zip(v::SHEET_ROWS).enumerate() {
        let chosen = i == v::SHEET_CHOSEN;
        let g = gp::row_grid(*row, gp::RowLead::None, if chosen { gp::RowEnd::Glyph } else { gp::RowEnd::None }, D);
        if i > 0 {
            b.rect(Rect::new(row.x, row.y, row.w, D), Rgba::hex(pal.text).with_alpha(0.08), 0.0);
        }
        if let Some(e) = g.end {
            glass::draw_check(b, e.x + e.w * 0.5, e.y + e.h * 0.5, 18.0 * D, 2.0 * D, Rgba::hex(pal.accent));
        }
        let (t, _) = gp::row_baselines_dp(gp::ROW_MIN_TWO_DP, 0);
        c.r.text(c.gl, b, name, g.text_x, row.y + t * D, tem, g.text_w, ink, pal.weight(Role::RowTitle));
    }
    crate::parts::draw_button(c.gl, c.r, b, pal, D, cancel, v::SHEET_CANCEL, ButtonKind::Quiet, false);
}

fn draw_alert(c: &mut Ctx, b: &mut Batch) {
    let room_dp = (W - 2.0 * gp::DIALOG_SIDE_DP * D) / D - 2.0 * gp::DIALOG_PAD_DP;
    let lines = gp::alert_lines(v::ALERT_MESSAGE, room_dp);
    let (panel, [cancel, go]) = gp::dialog(W, H, lines, D);
    crate::pages_draw::draw_alert_with(c.gl, c.r, b, c.st, panel, Some(cancel), go, v::ALERT_TITLE, v::ALERT_MESSAGE, v::ALERT_GO, lines, true);
}

fn draw_text_dialog(c: &mut Ctx, b: &mut Batch) {
    let room_dp = (W - 2.0 * gp::DIALOG_SIDE_DP * D).min(gp::TEXT_DIALOG_W_DP * D) / D - 2.0 * gp::DIALOG_PAD_DP;
    let lines = gp::alert_lines(v::TEXT_MESSAGE, room_dp).min(2);
    let p = gp::text_dialog_lines(W, H, lines, D);
    let mut dy = 0.0;
    let top_min = TOP_INS + 8.0 * D;
    if p.panel.y < top_min {
        dy = top_min - p.panel.y;
    }
    if p.panel.y + p.panel.h + dy > H {
        dy = H - (p.panel.y + p.panel.h);
    }
    let t = p.moved(dy);
    crate::text_dialog::draw_text_dialog_at(c.gl, c.r, b, c.st, t, v::TEXT_TITLE, v::TEXT_MESSAGE, false);
    // The typed words are the system's own text box in Holo Manga; the kit draws them itself,
    // one line in the body size at the field's inset, so the same words go here.
    let pal = c.pal;
    let bem = pal.px(Role::Body, D);
    let x = t.field.x + gp::TEXT_FIELD_PAD_DP * D;
    let fw = (t.field.w - 2.0 * gp::TEXT_FIELD_PAD_DP * D).max(8.0);
    c.r.text(c.gl, b, v::TEXT_VALUE, x, label_baseline(t.field.y, t.field.h, bem), bem, fw, Rgba::hex(pal.text), pal.weight(Role::Body));
}

fn menu_icons() -> [LineIcon; 5] {
    [LineIcon::Copy, LineIcon::Copy, LineIcon::Down, LineIcon::Tag, LineIcon::Trash]
}

fn draw_menu(c: &mut Ctx, b: &mut Batch) {
    let side = gp::SIDE_DP * D;
    let anchor = gp::capsule(W - side, gp::header_cy(TOP_INS, D), 1, D).rect;
    let n = v::MENU_LABELS.len();
    let rules = 1;
    let w = (v::MENU_W_DP * D).min(W - 2.0 * side).max(1.0);
    let h = gp::menu(0.0, 0.0, w, n, rules, D).h;
    let hi = (W - w - side).max(side);
    let x = (anchor.x + anchor.w - w).clamp(side.min(hi), hi);
    let top = TOP_INS + 8.0 * D;
    let bottom = H - BOT_INS - 8.0 * D;
    let below = anchor.y + anchor.h + 6.0 * D;
    let above = anchor.y - h - 6.0 * D;
    let y = if below + h <= bottom {
        below
    } else if above >= top && above + h <= bottom {
        above
    } else {
        below.min(bottom - h).max(top)
    };
    let menu = gp::menu(x, y, w, n, rules, D);
    let mut before = 0;
    let icons = menu_icons();
    let lines: Vec<crate::title_draw::GlassLine> = (0..n)
        .map(|i| {
            before += (i == v::MENU_RULE_BEFORE) as usize;
            crate::title_draw::GlassLine {
                rect: gp::menu_item(menu, i, before, D),
                label: v::MENU_LABELS[i].to_string(),
                icon: Some(icons[i]),
                lock: false,
                danger: i == v::MENU_DANGER,
                heading: false,
                tick: None,
                rule_before: i == v::MENU_RULE_BEFORE,
                rule_tight: false,
                note: None,
            }
        })
        .collect();
    let shape = manga_core::motion::menu_shape(1.0, false, [anchor.x, anchor.y, anchor.w, anchor.h], anchor.h * 0.5, [menu.x, menu.y, menu.w, menu.h], gp::MENU_GROWN_R_DP * D);
    crate::title_draw::draw_glass_lines(c.gl, c.r, b, c.st, menu, &shape, &lines);
}

// ---- Bars ----

fn draw_top_bar(c: &mut Ctx, b: &mut Batch) {
    let (pal, fill, under) = (c.pal, c.fill(), c.under());
    b.mark_controls();
    let ink = glass::glass_ink(pal, false);
    // A tab page's header: the 26 dp title, three icons in a capsule.
    let tab = gp::header(gp::HeaderKind::Tab, 0.0, W, gp::header_cy(TOP_INS, D), D, gp::Trailing::Icons(v::TOPBAR_ICONS));
    if let Some(t) = tab.trailing {
        glass::draw_capsule(b, pal, D, t, fill, under);
    }
    glass::draw_header_title(c.gl, c.r, b, pal, D, &tab, v::TOPBAR_TAB_TITLE, Role::PageTitle, pal.px(Role::PageTitle, D), Rgba::hex(pal.text));
    let (x, y) = mid(tab.boxes[0]);
    draw_search_icon(b, x, y, D, ink);
    let (x, y) = mid(tab.boxes[1]);
    draw_filter_icon(b, x, y, D, ink);
    let (x, y) = mid(tab.boxes[2]);
    glass::draw_line_icon(b, LineIcon::Gear, x, y, 20.0 * D, ink);
    // An opened page's header, one row lower: Back, the 17 dp title, a text capsule.
    let text_w = glass::text_capsule_words(c.r, pal, D, v::TOPBAR_OPENED_TEXT);
    let opened = gp::header(gp::HeaderKind::Opened, 0.0, W, gp::header_cy(TOP_INS + gp::HEADER_ROW_DP * D, D), D, gp::Trailing::Text(text_w));
    if let Some(back) = opened.lead {
        glass::draw_capsule_formed(b, pal, D, back, fill, under, 1.0);
        glass::draw_back_chevron(b, back.x + back.w * 0.5, back.y + back.h * 0.5, D, ink);
    }
    let role = Role::SubTitle;
    let w = c.r.measure(v::TOPBAR_OPENED_TITLE, pal.px(role, D), f32::MAX, pal.weight(role));
    let em = crate::palette::sub_title_dp(pal.ty.size(role), w, opened.title_room) * D;
    glass::draw_header_title(c.gl, c.r, b, pal, D, &opened, v::TOPBAR_OPENED_TITLE, role, em, Rgba::hex(pal.text));
    glass::draw_text_capsule(c.gl, c.r, b, pal, D, opened.boxes[0], v::TOPBAR_OPENED_TEXT, fill, under, ink);
}

fn draw_tab_bar(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    b.mark_controls();
    let bar = gp::tab_bar(W, H, BOT_INS, D);
    glass::draw_bar(b, pal, D, bar, bar_glass(c.st), c.under());
    let n = v::TAB_LABELS.len();
    let sel = v::TAB_CHOSEN as f32;
    let it0 = gp::bar_item(bar, 0, n, D);
    let mark = Rect::new(it0.x + sel * it0.w, it0.y, it0.w, it0.h);
    glass::draw_tab_mark(b, pal, D, mark, bar, 1.0, false);
    let em = pal.px(Role::NavLabel, D);
    let tabs = MainTab::ALL;
    for i in 0..n {
        let item = gp::bar_item(bar, i, n, D);
        let near = (1.0 - (sel - i as f32).abs()).clamp(0.0, 1.0);
        let (ink, chosen) = (glass::tab_ink(pal, false), glass::tab_ink(pal, true));
        let mixc = |a: f32, bb: f32| a + (bb - a) * near;
        let col = Rgba([mixc(ink.0[0], chosen.0[0]), mixc(ink.0[1], chosen.0[1]), mixc(ink.0[2], chosen.0[2]), 1.0]);
        let (icy, wtop) = gp::bar_item_content(item, D);
        let (cx, cy) = (item.x + item.w * 0.5, icy - 8.0 * D);
        draw_tab_icon_filled(b, tabs[i], cx, cy + 8.0 * D, D, BAR_ICON_FILLED_DP, col);
        let room = (item.w - 4.0 * D).max(8.0);
        let label = v::TAB_LABELS[i];
        let tw = c.r.measure(label, em, room, pal.weight(Role::NavLabel));
        c.r.text(c.gl, b, label, item.x + item.w * 0.5 - tw * 0.5, label_baseline(wtop, gp::BAR_WORD_H_DP * D, em), em, room, col, pal.weight(Role::NavLabel));
    }
}

fn draw_search(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    b.mark_controls();
    let side = gp::SIDE_DP * D;
    let cy = gp::header_cy(TOP_INS, D);
    let f = Rect::new(side, cy - 22.0 * D, (W - 2.0 * side).max(1.0), 44.0 * D);
    // Holo Manga's inline field, grown (`draw_inline_field` at 1): the capsule, the Back chevron,
    // the clear disc. The system's text box lies over the middle, so the kit's own words and
    // line are drawn here the way the kit places them.
    glass::draw_search_field(b, pal, D, f, f.h * 0.5, 1.0);
    let ink = glass::glass_ink(pal, false);
    glass::draw_back_chevron(b, f.x + 22.0 * D, f.y + f.h * 0.5, D, ink);
    let em = pal.px(Role::Body, D);
    let clear_x = f.x + f.w - 44.0 * D;
    let x = f.x + 48.0 * D;
    let room = (clear_x - x).max(8.0);
    let wd = c.r.text(c.gl, b, v::SEARCH_TEXT, x, label_baseline(f.y, f.h, em), em, room, Rgba::hex(pal.text), pal.weight(Role::Body));
    b.rect(Rect::new(x + wd.min(room), f.y + 11.0 * D, 2.0 * D, f.h - 22.0 * D), Rgba::hex(pal.accent), D);
    glass::draw_clear_disc(b, pal, D, f.x + f.w - 22.0 * D, f.y + f.h * 0.5);
}

fn draw_toast(c: &mut Ctx, b: &mut Batch) {
    let pal = c.pal;
    let em = Role::Chip;
    let (tw, aw) = (label_w(c.r, pal, em, v::TOAST_TEXT), label_w(c.r, pal, em, v::TOAST_ACTION));
    let bar_top = gp::tab_bar(W, H, BOT_INS, D).y;
    let room = (W - 32.0 * D - gp::toast_pill_chrome(aw, D)).max(40.0 * D);
    let lines = ((tw / room).ceil() as usize).clamp(1, 3);
    let tw = tw.min(room * lines as f32);
    let bottom = bar_top - gp::PILL_GAP_ABOVE_BAR_DP * D;
    let (pill, action) = gp::toast_pill(0.0, W, bottom, tw, aw, lines, D);
    // Holo Manga's message pill path: the words wrap, the pill is `glass_surface` with the
    // control glass.
    let emp = pal.px(Role::Chip, D);
    let radius = if pal.round { (pill.h * 0.5).min(24.0 * D) } else { 0.0 };
    glass::glass_surface(b, pal, D, pill, radius, c.fill(), c.under(), false);
    let ink = glass::glass_ink(pal, false);
    let stop = action.map_or(pill.x + pill.w - 16.0 * D, |a| a.x - 12.0 * D);
    let room = (stop - (pill.x + 16.0 * D)).max(8.0);
    let wrapped = wrap_lines(c.r, v::TOAST_TEXT, emp, room, 3, pal.weight(Role::Chip));
    let lh = 18.0 * D;
    let first = pill.y + (pill.h - wrapped.len() as f32 * lh) * 0.5;
    for (i, line) in wrapped.iter().enumerate() {
        c.r.text(c.gl, b, line, pill.x + 16.0 * D, label_baseline(first + i as f32 * lh, lh, emp), emp, room, ink, pal.weight(Role::Chip));
    }
    if let Some(a) = action {
        let w = c.r.measure(v::TOAST_ACTION, emp, a.w, pal.weight(Role::Chip));
        c.r.text(c.gl, b, v::TOAST_ACTION, a.x + (a.w - w) * 0.5, label_baseline(a.y, a.h, emp), emp, a.w, Rgba::hex(pal.accent), pal.weight(Role::Button));
    }
}

fn draw_progress(c: &mut Ctx, b: &mut Batch) {
    let s = gp::SPINNER_LARGE_DP * D;
    let (cx, cy) = (W * 0.5, H * 0.5);
    let spin = Rect::new(cx - s * 0.5, cy - s * 0.5, s, s);
    let bar = Rect::new(cx - 140.0 * D * 0.5, spin.y + s + 20.0 * D, 140.0 * D, 4.0 * D);
    crate::loading::draw_activity(b, c.pal, 0.0, spin.x + spin.w * 0.5, spin.y + spin.h * 0.5, spin.w.min(spin.h));
    crate::loading::draw_bar(b, c.pal, bar, v::PROGRESS_FRAC);
}

// ---- The harness ----

fn build(kind: &str, c: &mut Ctx, b: &mut Batch) {
    match kind {
        "button" => draw_buttons(c, b),
        "switch" => draw_switches(c, b),
        "chips" => draw_chips(c, b),
        "segmented" => draw_segmented(c, b),
        "slider" => draw_slider(c, b),
        "rows" => draw_rows(c, b),
        "list" => draw_list(c, b),
        "sheet" => draw_sheet(c, b),
        "alert" => draw_alert(c, b),
        "text-dialog" => draw_text_dialog(c, b),
        "menu" => draw_menu(c, b),
        "top-bar" => draw_top_bar(c, b),
        "tab-bar" => draw_tab_bar(c, b),
        "search-field" => draw_search(c, b),
        "toast" => draw_toast(c, b),
        "progress" => draw_progress(c, b),
        other => panic!("unknown kind {other}"),
    }
}

fn fmt(i: &Instance) -> String {
    let f = |a: &[f32; 4]| format!("{:.3} {:.3} {:.3} {:.3}", a[0], a[1], a[2], a[3]);
    format!("rect {} | color {} | params {} | uv {} | extra {}", f(&i.rect), f(&i.color), f(&i.params), f(&i.uv), f(&i.extra))
}

#[test]
fn export_kit_fixtures() {
    let out = std::env::var("HG_FIXTURE_OUT").expect("HG_FIXTURE_OUT must name the folder for the fixtures");
    std::fs::create_dir_all(&out).unwrap();
    let gl = Gl::headless().expect("no graphics card (set VK_DRIVER_FILES)");
    let mut count = 0;
    for (vi, (vname, ..)) in VARIANTS.iter().enumerate() {
        let st = state(vi);
        let pal = palette(&st);
        for kind in KINDS {
            // A fresh renderer for each picture, so the letters sit in the same places of the atlas as in the kit's.
            let mut r = Renderer::new(&gl, RendererConfig::LAUNCHER);
            r.load_fonts();
            r.set_glyph_budget(std::time::Duration::from_secs(30));
            // Holo Manga's per-frame switches, as `draw_app` sets them.
            manga_core::motion::set_frame(false, 0, 0.0);
            manga_core::motion::set_touch(None);
            manga_core::motion::set_lens(glass_on(&st));
            let modern = pal.round && !pal.square;
            glass::set_round_icons(modern);
            r.press = GlassPress { scale: 1.0, ..GlassPress::default() };
            let mut before_len = 0;
            let mut b = Batch::new();
            // A first pass places what sits at rest (the knobs) and fills the glyph atlas.
            for pass in 0..2 {
                r.begin_frame();
                b.clear();
                manga_draw::batch::set_square(pal.square);
                if on_page(kind) {
                    b.rect(Rect::new(0.0, 0.0, W, H), Rgba::hex(bg(&st)), 0.0);
                } else {
                    sample_page(&mut b, W, H, D);
                }
                before_len = b.len();
                let mut c = Ctx { gl: &gl, r: &mut r, st: &st, pal };
                build(kind, &mut c, &mut b);
                r.draw(&gl, &b, (W as i32, H as i32));
                if pass == 1 {
                    r.begin_frame();
                    r.draw(&gl, &b, (W as i32, H as i32));
                }
                manga_draw::batch::set_square(false);
            }
            let img = gl.capture((W as u32, H as u32));
            let piece: Vec<Instance> = b.instances()[before_len..].to_vec();
            // The crop: what the piece drew (less anything as big as the screen: the dim), grown by 24 dp.
            let parts: Vec<Rect> = piece.iter().filter(|i| i.color[3] > 0.0 && i.rect[2] > 0.0 && i.rect[3] > 0.0 && i.rect[2] < W * 0.99).map(|i| Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3])).collect();
            let u = union(&parts);
            let g = 24.0 * D;
            let (x0, y0) = ((u.x - g).max(0.0).floor(), (u.y - g).max(0.0).floor());
            let (x1, y1) = ((u.x + u.w + g).min(W).ceil(), (u.y + u.h + g).min(H).ceil());
            let (cw, ch) = ((x1 - x0) as u32, (y1 - y0) as u32);
            let full = image::RgbaImage::from_raw(W as u32, H as u32, img).unwrap();
            image::imageops::crop_imm(&full, x0 as u32, y0 as u32, cw, ch).to_image().save(format!("{out}/{kind}-{vname}.png")).unwrap();
            let mut txt = format!("crop {} {} {} {}\n", x0, y0, cw, ch);
            for i in &piece {
                txt.push_str(&fmt(i));
                txt.push('\n');
            }
            std::fs::write(format!("{out}/{kind}-{vname}.txt"), txt).unwrap();
            count += 1;
        }
    }
    eprintln!("wrote {count} fixtures to {out}");
    assert_eq!(count, 64);
}

/// For the lead's eye only (not compared): Holo Manga's own samples of a few of its panels, drawn
/// by its whole screen code, in Modern dark and Classic, to `HG_OWN_OUT` when that is set.
#[test]
fn export_holo_manga_own_samples() {
    let Ok(out) = std::env::var("HG_OWN_OUT") else { return };
    std::fs::create_dir_all(&out).unwrap();
    let gl = Gl::headless().expect("no graphics card (set VK_DRIVER_FILES)");
    for (name, kind) in [("history", manga_core::ui::ModalKind::History), ("choice", manga_core::ui::ModalKind::Choice), ("jump", manga_core::ui::ModalKind::Jump), ("title-menu", manga_core::ui::ModalKind::TitleMenu)] {
        for (lname, look) in [("modern-dark", Look::Modern), ("classic", Look::Classic)] {
            let mut r = Renderer::new(&gl, RendererConfig::LAUNCHER);
            r.load_fonts();
            r.set_glyph_budget(std::time::Duration::from_secs(30));
            let mut pages = manga_platform::page_pass::PagePass::new(&gl);
            let s = manga_core::ui::modal_samples::SampleSetup { look, frosted: true, width: W, height: H, density: D, desktop: false };
            let (_db, mut st) = manga_core::ui::modal_samples::modal_sample(kind, s);
            let mut b = Batch::new();
            for _ in 0..30 {
                st.advance_motion_ms(100.0);
                draw_app(&gl, &mut r, &mut pages, &mut b, &mut st);
            }
            let img = gl.capture((W as u32, H as u32));
            image::RgbaImage::from_raw(W as u32, H as u32, img).unwrap().save(format!("{out}/{name}-{lname}.png")).unwrap();
        }
    }
}
