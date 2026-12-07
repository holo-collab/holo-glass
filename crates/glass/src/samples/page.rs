//! A busy made-up picture for the pieces to sit over.

use holo_glass_draw::{batch::Batch, Rect, Rgba};

/// Coloured blocks, stripes 12 px apart, discs and a few thin white bars over the whole screen.
pub fn sample_page(b: &mut Batch, w: f32, h: f32, d: f32) {
    const BLOCKS: [u32; 6] = [0xD9534F, 0x3B82C4, 0xE8B931, 0x4CAF7A, 0x8E5BC2, 0x2D3A4A];
    let cols = 4usize;
    let rows = 8usize;
    let (cw, ch) = (w / cols as f32, h / rows as f32);
    for r in 0..rows {
        for c in 0..cols {
            let colour = Rgba::hex(BLOCKS[(r * 3 + c) % BLOCKS.len()]);
            b.rect(Rect::new(c as f32 * cw, r as f32 * ch, cw, ch), colour, 0.0);
        }
    }
    let mut y = 0.0;
    while y + 2.0 <= h {
        b.rect(Rect::new(0.0, y, w, 2.0), Rgba([0.0, 0.0, 0.0, 0.18]), 0.0);
        y += 12.0;
    }
    for i in 0..6 {
        let f = i as f32;
        let rad = (28.0 + 9.0 * f) * d;
        let cx = (0.15 + 0.14 * f) * w;
        let cy = (0.12 + 0.15 * f) * h;
        b.circle(cx.clamp(rad, w - rad), cy.clamp(rad, h - rad), rad, Rgba::hex(0xF4F1EA).with_alpha(0.55));
    }
    for i in 0..4 {
        let f = i as f32;
        b.rect(Rect::new(0.08 * w, (0.2 + 0.2 * f) * h, 0.84 * w, 3.0 * d), Rgba::hex(0xFFFFFF), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_page_is_busy_and_covers_the_screen() {
        let mut b = Batch::new();
        sample_page(&mut b, 780.0, 1688.0, 2.0);
        assert!(b.len() > 40, "only {} instances", b.len());
        let mut colours: Vec<[u32; 4]> = Vec::new();
        for i in b.instances() {
            let [x, y, w, h] = i.rect;
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 780.0 + 0.01 && y + h <= 1688.0 + 0.01, "outside: {:?}", i.rect);
            let c = i.color.map(|v| (v * 255.0).round() as u32);
            if !colours.contains(&c) {
                colours.push(c);
            }
        }
        assert!(colours.len() >= 6, "{} colours", colours.len());
    }
}
