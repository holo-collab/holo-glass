//! A glass piece that grows out of the button that opened it and shrinks back into it (the menu).
//! The glass is one shape (`motion::menu_shape`); what is inside is drawn at its finished place
//! and carried along with the glass's top left corner, fading in late and cut off wherever the
//! glass has not yet reached. Copied from Holo Manga's `grow.rs` and `title_draw.rs` at cdd0338.

use crate::motion::MenuShape;
use crate::ui::Ui;
use holo_glass_draw::batch::Instance;
use holo_glass_draw::Rect;

/// What the glass lets the shader know about its moment.
pub fn live_of(shape: &MenuShape) -> holo_glass_draw::glass::Live {
    holo_glass_draw::glass::Live { materialise: shape.materialise, thickness: shape.thickness, ..Default::default() }
}

/// How much of a line the growing glass `m` has come under, 0 to 1: a line shows once the glass
/// has grown under it (never words hanging below the glass), and nothing hangs out of its sides
/// either.
pub fn line_covered(m: Rect, rect: Rect) -> f32 {
    let covered = ((m.y + m.h - (rect.y + rect.h * 0.55)) / (rect.h * 0.45)).clamp(0.0, 1.0);
    covered * ((m.x + m.w - (rect.x + rect.w * 0.9)) / (rect.w * 0.1)).clamp(0.0, 1.0) * ((rect.x + rect.w * 0.1 - m.x) / (rect.w * 0.1)).clamp(0.0, 1.0)
}

/// One piece of content at the glass's moment: carried along by (`dx`, `dy`), faded by `a` and by
/// how far the glass `m` has come over it. None when nothing of it shows.
pub fn content_at(mut i: Instance, dx: f32, dy: f32, m: Rect, a: f32) -> Option<Instance> {
    i.rect[0] += dx;
    i.rect[1] += dy;
    let rect = Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]);
    let k = a * line_covered(m, rect);
    if k <= 0.004 {
        return None;
    }
    for c in &mut i.color {
        *c *= k;
    }
    Some(i)
}

/// Runs `f` with the glass lens off and puts it back after: a panel's content is drawn flat, since
/// a lens there would see the page behind the panel, not the panel's own glass.
pub fn flat_lenses(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    let was = ui.motion.set_lens(false);
    f(ui);
    ui.motion.set_lens(was);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(x: f32, y: f32, w: f32, h: f32) -> Instance {
        Instance { rect: [x, y, w, h], color: [1.0; 4], uv: [0.0; 4], params: [0.0; 4], extra: [0.0; 4] }
    }

    #[test]
    fn content_is_carried_with_the_glass_and_shows_only_where_the_glass_has_reached() {
        let finished = Rect::new(100.0, 100.0, 300.0, 400.0);
        let line = inst(110.0, 120.0, 280.0, 40.0);
        // Glass still the size of a button at the top right: the line is not under it yet.
        let small = Rect::new(340.0, 100.0, 50.0, 40.0);
        let (dx, dy) = (small.x - finished.x, small.y - finished.y);
        assert!(content_at(line, dx, dy, small, 1.0).is_none(), "nothing hangs out of a small glass");
        let l = content_at(line, 0.0, 0.0, finished, 1.0).expect("shows in the finished glass");
        assert_eq!((l.rect, l.color), (line.rect, [1.0; 4]));
        assert_eq!(content_at(line, 0.0, 0.0, finished, 0.5).unwrap().color, [0.5; 4]);
    }

    #[test]
    fn the_lens_is_off_inside_a_panel_and_back_after() {
        let (gl, mut r) = crate::test_gpu::require_gpu();
        let mut m = crate::motion::Motion::new();
        m.set_theme(&crate::theme::Theme { look: crate::theme::Look::Modern, mode: crate::theme::ThemeMode::Dark, system_dark: true, frosted: true, reduce_motion: false });
        let mut batch = holo_glass_draw::batch::Batch::new();
        let screen = crate::screen::Screen { w: 100.0, h: 100.0, d: 1.0, top_ins: 0.0, bot_ins: 0.0, keyboard_h: 0.0 };
        let theme = crate::theme::Theme { look: crate::theme::Look::Modern, mode: crate::theme::ThemeMode::Dark, system_dark: true, frosted: true, reduce_motion: false };
        let mut ui = Ui { gl: &gl, r: &mut r, batch: &mut batch, theme, screen, motion: &mut m };
        assert!(ui.motion.lens_on());
        let mut inside = true;
        flat_lenses(&mut ui, |ui| inside = ui.motion.lens_on());
        assert!(!inside, "no lens while the panel's content is drawn");
        assert!(ui.motion.lens_on(), "and the page's own lenses are as they were after");
    }
}
