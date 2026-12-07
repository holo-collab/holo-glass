//! Drawing sheets, alerts, the text dialog and menus in both looks, with their open and close
//! motion. Copied from Holo Manga's `title_draw.rs` (the sheet and the menu), `pages_draw.rs` (the
//! alert), `text_dialog.rs` and `grow.rs` at cdd0338: every `&AppState` became the `Ui` the caller
//! passes in. `form` and `grow` are `ui.motion.form(Channel::Sheet)` and `form(Channel::Menu)`;
//! the app aims them and keeps passing the piece while they fall, so closing is drawn live.

use super::grow::{flat_lenses, line_covered, live_of};
use super::overlay_motion;
use super::{Alert, AlertLayout, Menu, MenuLayout, Sheet, SheetLayout, TextEntry};
use crate::controls::{draw_button, Button, ButtonKind, ButtonSize};
use crate::glass::{self, draw_check, is_dark};
use crate::glass_parts::{self as gp, TextDialog};
use crate::icons::draw_icon;
use crate::motion::{menu_shape, MENU_DRAWN_FROM};
use crate::palette::Role;
use crate::text::wrap_note;
use crate::ui::Ui;
use crate::ui_parts::label_baseline;
use holo_glass_draw::{Rect, Rgba};

/// Modern moves its overlays; Classic never does (it draws them whole or not at all).
fn moves(ui: &Ui) -> bool {
    ui.theme.modern()
}

fn screen_rect(ui: &Ui) -> Rect {
    Rect::new(0.0, 0.0, ui.screen.w, ui.screen.h)
}

/// The kit's Secondary button of an alert: a flat capsule in a neutral grey (no glass, no rim)
/// with the normal words. It sits on the alert's own glass, where a glass button would show the
/// page behind the alert.
fn draw_secondary_button(ui: &mut Ui, rect: Rect, label: &str) {
    let (pal, d) = (ui.pal(), ui.d());
    ui.batch.rect(rect, Rgba::hex(if is_dark(pal) { 0x363639 } else { 0xE5E5EA }), rect.h * 0.5);
    let em = pal.px(Role::Button, d);
    let room = (rect.w - 8.0 * d).max(8.0);
    let w = ui.r.measure(label, em, room, pal.weight(Role::Button));
    ui.r.text(ui.gl, ui.batch, label, rect.x + (rect.w - w) * 0.5, label_baseline(rect.y, rect.h, em), em, room, Rgba::hex(pal.text), pal.weight(Role::Button));
}

// ---- Sheet ----

/// The dim, the glass with its grab handle, the title, the rows (the chosen one ticked) and the
/// Cancel button, rising from the bottom (or fading, with Reduce motion) as `form` goes from 0 to 1.
pub fn draw_sheet(ui: &mut Ui, s: &Sheet, l: &SheetLayout, form: f32) {
    draw_sheet_with(ui, s, l, form, |_| {});
}

/// `draw_sheet`, and `extra` draws more into the sheet (a control at the end of a row, say) before
/// the sheet's motion is applied, so it rises, fades and leaves with the sheet.
pub fn draw_sheet_with(ui: &mut Ui, s: &Sheet, l: &SheetLayout, form: f32, extra: impl FnOnce(&mut Ui)) {
    if form <= 0.003 {
        return;
    }
    let (pal, d) = (ui.pal(), ui.d());
    let from = ui.batch.len();
    let sheet = l.sheet;
    glass::draw_scrim(ui.batch, pal, screen_rect(ui));
    glass::draw_sheet_frame(ui.batch, pal, d, sheet, ui.theme.control_fill(), pal.bg);
    let ink = Rgba::hex(pal.text);
    let em = pal.px(Role::SubTitle, d);
    ui.r.text(ui.gl, ui.batch, s.title, sheet.x + 20.0 * d, label_baseline(sheet.y + (8.0 + gp::GRAB_H_DP + 8.0 + 4.0) * d, 21.0 * d, em), em, sheet.w - 40.0 * d, ink, pal.weight(Role::SubTitle));
    let tem = pal.px(Role::RowTitle, d);
    for (i, (row, name)) in l.rows.iter().zip(s.rows.iter()).enumerate() {
        let chosen = s.chosen == Some(i);
        let g = gp::row_grid(*row, gp::RowLead::None, if chosen { gp::RowEnd::Glyph } else { gp::RowEnd::None }, d);
        if i > 0 {
            ui.batch.rect(Rect::new(row.x, row.y, row.w, d), Rgba::hex(pal.text).with_alpha(0.08), 0.0);
        }
        if let Some(e) = g.end {
            draw_check(ui.batch, e.x + e.w * 0.5, e.y + e.h * 0.5, 18.0 * d, 2.0 * d, Rgba::hex(pal.accent));
        }
        let (t, _) = gp::row_baselines_dp(gp::ROW_MIN_TWO_DP, 0);
        ui.r.text(ui.gl, ui.batch, name, g.text_x, row.y + t * d, tem, g.text_w, ink, pal.weight(Role::RowTitle));
    }
    if let (Some(c), Some(label)) = (l.cancel, s.cancel) {
        draw_button(ui, &Button { label, kind: ButtonKind::Quiet, danger: false, size: ButtonSize::Main }, c);
    }
    extra(ui);
    if moves(ui) {
        overlay_motion::finish(ui.batch, from, form, &ui.screen, ui.motion.reduced, false);
    }
}

// ---- Alert ----

/// The dim, the glass box with its bold title and grey message at the left, and two capsules (the
/// one that backs out grey, the action filled, red when it is a danger), forming in place as `form`
/// goes from 0 to 1.
pub fn draw_alert(ui: &mut Ui, a: &Alert, l: &AlertLayout, form: f32) {
    if form <= 0.003 {
        return;
    }
    let (pal, d) = (ui.pal(), ui.d());
    let from = ui.batch.len();
    let b = l.panel;
    glass::draw_scrim(ui.batch, pal, screen_rect(ui));
    glass::draw_dialog_frame(ui.batch, pal, d, b, ui.theme.control_fill(), pal.bg);
    let pad = gp::DIALOG_PAD_DP * d;
    let room = b.w - 2.0 * pad;
    let (tem, bem) = (pal.px(Role::Heading, d), pal.px(Role::Body, d));
    ui.r.text(ui.gl, ui.batch, a.title, b.x + pad, label_baseline(b.y + pad, 22.0 * d, tem), tem, room, Rgba::hex(pal.text), pal.weight(Role::Heading));
    let lines = wrap_note(ui.r, a.message, bem, room, pal.weight(Role::Body), l.lines.max(1));
    for (i, &(x0, x1)) in lines.iter().enumerate() {
        let top = b.y + (gp::DIALOG_PAD_DP + 22.0 + 6.0) * d + i as f32 * gp::ALERT_LINE_DP * d;
        ui.r.text(ui.gl, ui.batch, a.message[x0..x1].trim_end(), b.x + pad, label_baseline(top, gp::ALERT_LINE_DP * d, bem), bem, room, Rgba::hex(pal.sub), pal.weight(Role::Body));
    }
    // Cancel is the flat grey Secondary, the action the filled capsule. Drawn flat: a lens inside
    // the alert would show the page behind it.
    if let (Some(c), Some(label)) = (l.cancel, a.cancel) {
        draw_secondary_button(ui, c, label);
    }
    flat_lenses(ui, |ui| draw_button(ui, &Button { label: a.go, kind: ButtonKind::Primary, danger: a.danger, size: ButtonSize::Main }, l.go));
    if moves(ui) {
        overlay_motion::finish(ui.batch, from, form, &ui.screen, ui.motion.reduced, false);
    }
}

// ---- Text dialog ----

/// The dim, the panel, the title, the message line (red for an error), the field with its words
/// (or its hint in grey), Cancel and OK. On the phone the typing line lies over `l.field`; the
/// words drawn here are the kit's own. Modern's panel is the glass colour, solid, as Holo Manga
/// draws it over the finished window; Classic's is square and flat with the accent line under the
/// field.
pub fn draw_text_entry(ui: &mut Ui, t: &TextEntry, l: &TextDialog, form: f32) {
    if form <= 0.003 {
        return;
    }
    let (pal, d) = (ui.pal(), ui.d());
    let from = ui.batch.len();
    glass::draw_scrim(ui.batch, pal, screen_rect(ui));
    if !pal.square {
        glass::draw_dialog_frame(ui.batch, pal, d, l.panel, crate::theme::Fill::Solid, pal.bg);
    } else {
        ui.batch.rect(l.panel, Rgba::hex(pal.menu), 0.0);
        ui.batch.outline(l.panel, Rgba::hex(pal.accent).with_alpha(0.55), 0.0, d);
    }
    let pad = gp::DIALOG_PAD_DP * d;
    let room = l.panel.w - 2.0 * pad;
    let (tem, bem) = (pal.px(Role::Heading, d), pal.px(Role::Body, d));
    ui.r.text(ui.gl, ui.batch, t.title, l.panel.x + pad, label_baseline(l.panel.y + pad, 22.0 * d, tem), tem, room, Rgba::hex(pal.text), pal.weight(Role::Heading));
    if !t.message.is_empty() {
        let top = l.panel.y + (gp::DIALOG_PAD_DP + 22.0 + 6.0) * d;
        let ink = if t.error { pal.error_text } else { pal.sub };
        for (i, &(x0, x1)) in wrap_note(ui.r, t.message, bem, room, pal.weight(Role::Body), 2).iter().enumerate() {
            let y = top + i as f32 * gp::ALERT_LINE_DP * d;
            ui.r.text(ui.gl, ui.batch, t.message[x0..x1].trim_end(), l.panel.x + pad, label_baseline(y, gp::ALERT_LINE_DP * d, bem), bem, room, Rgba::hex(ink), pal.weight(Role::Body));
        }
    }
    if !pal.square {
        glass::draw_search_field(ui.batch, pal, d, l.field, l.field.h * 0.5, 1.0);
        draw_secondary_button(ui, l.cancel, t.cancel);
        flat_lenses(ui, |ui| draw_button(ui, &Button { label: t.go, kind: ButtonKind::Primary, danger: false, size: ButtonSize::Main }, l.ok));
    } else {
        // A dark well with the accent line under it; Cancel a flat lighter square.
        ui.batch.rect(l.field, Rgba::hex(pal.bg), 0.0);
        ui.batch.rect(Rect::new(l.field.x, l.field.y + l.field.h - 2.0 * d, l.field.w, 2.0 * d), Rgba::hex(pal.accent), 0.0);
        ui.batch.rect(l.cancel, Rgba::hex(pal.div), 0.0);
        let em = pal.px(Role::Button, d);
        let lw = ui.r.measure(t.cancel, em, l.cancel.w, pal.weight(Role::Button));
        ui.r.text(ui.gl, ui.batch, t.cancel, l.cancel.x + (l.cancel.w - lw) * 0.5, label_baseline(l.cancel.y, l.cancel.h, em), em, l.cancel.w, Rgba::hex(pal.text), pal.weight(Role::Button));
        draw_button(ui, &Button { label: t.go, kind: ButtonKind::Primary, danger: false, size: ButtonSize::Main }, l.ok);
    }
    // The field's words: what is typed, else the hint in grey.
    let (words, ink) = if t.text.is_empty() { (t.hint, Rgba::hex(pal.sub)) } else { (t.text, Rgba::hex(pal.text)) };
    let x = l.field.x + gp::TEXT_FIELD_PAD_DP * d;
    let fw = (l.field.w - 2.0 * gp::TEXT_FIELD_PAD_DP * d).max(8.0);
    ui.r.text(ui.gl, ui.batch, words, x, label_baseline(l.field.y, l.field.h, bem), bem, fw, ink, pal.weight(Role::Body));
    if moves(ui) {
        overlay_motion::finish(ui.batch, from, form, &ui.screen, ui.motion.reduced, false);
    }
}

// ---- Menu ----

/// The glass menu: one shape that grows out of its button as `grow` goes from 0 to 1 (place, size
/// and corner move together, thicker as it grows), its lines carried along with the glass's top
/// left corner and arriving late. Nothing is drawn before the glass has formed. Reduced motion
/// shows the finished menu in place and only fades it. Classic opens whole at once.
pub fn draw_menu(ui: &mut Ui, m: &Menu, l: &MenuLayout, grow: f32) {
    let (pal, d) = (ui.pal(), ui.d());
    let (a, t) = (l.anchor, l.menu);
    let shape = menu_shape(grow, ui.motion.reduced, [a.x, a.y, a.w, a.h], a.h * 0.5, [t.x, t.y, t.w, t.h], gp::MENU_GROWN_R_DP * d);
    // Not yet formed (or just gone): the button is all there is.
    if shape.materialise < MENU_DRAWN_FROM {
        return;
    }
    let g = Rect::new(shape.x, shape.y, shape.w, shape.h);
    glass::draw_menu_frame_live(ui.batch, pal, d, g, shape.radius, ui.theme.control_fill(), pal.bg, live_of(&shape));
    if shape.words <= 0.01 {
        return;
    }
    // The lines keep their places in the finished menu, carried along with the glass's corner.
    let (dx, dy) = (g.x - t.x, g.y - t.y);
    let em = pal.px(Role::RowTitle, d);
    for (item, rect) in m.items.iter().zip(l.items.iter()) {
        let rect = Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h);
        let aa = shape.words * line_covered(g, rect);
        if aa <= 0.004 {
            continue;
        }
        if item.rule_before {
            glass::draw_menu_rule(ui.batch, pal, d, g, rect.y - gp::MENU_RULE_DP * d, aa);
        }
        let ink = if item.danger { Rgba::hex(pal.red) } else { Rgba::hex(pal.text) };
        let col = ink.with_alpha(ink.0[3] * aa);
        let mut x = rect.x + 16.0 * d;
        if let Some(icon) = item.icon {
            draw_icon(ui.batch, icon, x + 10.0 * d, rect.y + rect.h * 0.5, 20.0 * d, col, pal.round && !pal.square);
            x += 32.0 * d;
        }
        let room = (rect.x + rect.w - 16.0 * d - x).max(8.0);
        ui.r.text(ui.gl, ui.batch, item.label, x, label_baseline(rect.y, rect.h, em), em, room, col, pal.weight(Role::RowTitle));
    }
}
