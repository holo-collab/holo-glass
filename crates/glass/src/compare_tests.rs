//! Every piece, in every look, drawn by the kit and by Holo Manga's own functions at cdd0338
//! (`fixtures/hm`, made by `tools/make-hm-fixtures.sh`), and compared pixel by pixel in the crop
//! each fixture names. A pair must match exactly, or be listed in `ALLOWED` with the reason.
//! `HG_COMPARE_OUT=<folder>` writes, per pair, `<kind>-<variant>-pair.png` (Holo Manga | kit |
//! difference, 8 times stronger) and `compare.txt` (kind | variant | differing pixels | largest
//! difference | verdict). A failing pair also prints the first instance that differs.

use crate::kind::Kind;
use crate::motion::Motion;
use crate::samples::{self, Size, Words, VARIANTS};
use crate::test_gpu::{new_renderer, require_gpu, shot};
use holo_glass_draw::batch::Instance;
use holo_glass_draw::Rect;

/// Pairs that are allowed to differ: (kind, variant, note). Anti-aliasing only; each with its reason.
/// A listed pair may differ in at most 0.5% of the crop's pixels and by at most 48 in a channel.
const ALLOWED: &[(Kind, &str, &str)] = &[];

fn fmt(i: &Instance) -> String {
    let f = |a: &[f32; 4]| format!("{:.3} {:.3} {:.3} {:.3}", a[0], a[1], a[2], a[3]);
    format!("rect {} | color {} | params {} | uv {} | extra {}", f(&i.rect), f(&i.color), f(&i.params), f(&i.uv), f(&i.extra))
}

fn blank() -> samples::Drawn {
    samples::Drawn { kind: Kind::Button, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
}

#[test]
fn every_piece_matches_holo_manga() {
    let dir = format!("{}/../../fixtures/hm", env!("CARGO_MANIFEST_DIR"));
    let out = std::env::var("HG_COMPARE_OUT").ok();
    if let Some(o) = &out {
        std::fs::create_dir_all(o).unwrap();
    }
    let (gl, _) = require_gpu();
    let mut table = Vec::new();
    let mut failures = Vec::new();
    for kind in Kind::ALL {
        for (vi, &(vname, ..)) in VARIANTS.iter().enumerate() {
            let setup = samples::setup(vi, Size::Phone);
            let stem = format!("{dir}/{}-{vname}", kind.name());
            let hm = image::open(format!("{stem}.png")).unwrap_or_else(|e| panic!("{stem}.png: {e} (run tools/make-hm-fixtures.sh)")).to_rgba8();
            let txt = std::fs::read_to_string(format!("{stem}.txt")).unwrap();
            let mut lines = txt.lines();
            let crop: Vec<u32> = lines.next().unwrap().split_whitespace().skip(1).map(|s| s.parse().unwrap()).collect();
            let (cx, cy, cw, ch) = (crop[0], crop[1], crop[2], crop[3]);
            assert_eq!((hm.width(), hm.height()), (cw, ch), "{stem}: the picture is not the size its crop says");
            // A fresh renderer, as the exporter has: the letters sit in the same places of the atlas.
            let mut r = new_renderer(&gl);
            // The kit's picture: the first sight places what sits at rest; the second is the one kept.
            let mut m = Motion::new();
            m.frozen = true;
            m.set_theme(&setup.theme);
            shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
            let (img, all, _) = shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
            let (_, before, _) = shot(&gl, &mut r, &setup, &mut Motion::new(), |ui| {
                samples::draw_backdrop(ui, kind);
                blank()
            });
            let full = image::RgbaImage::from_raw(setup.screen.w as u32, setup.screen.h as u32, img).unwrap();
            let kit = image::imageops::crop_imm(&full, cx, cy, cw, ch).to_image();
            let (mut differing, mut largest) = (0usize, 0u32);
            let mut diff = image::RgbaImage::new(cw, ch);
            for (x, y, p) in kit.enumerate_pixels() {
                let q = hm.get_pixel(x, y);
                let dmax = (0..3).map(|k| (p.0[k] as i32 - q.0[k] as i32).unsigned_abs()).max().unwrap();
                if dmax > 0 {
                    differing += 1;
                }
                largest = largest.max(dmax);
                let v = (dmax * 8).min(255) as u8;
                diff.put_pixel(x, y, image::Rgba([v, v, v, 255]));
            }
            let total = (cw * ch) as usize;
            let allowed = ALLOWED.iter().find(|(k, v, _)| *k == kind && *v == vname);
            let ok = differing == 0 || allowed.is_some() && differing * 1000 <= total * 5 && largest <= 48;
            let verdict = if differing == 0 { "exact".to_string() } else if let Some((_, _, note)) = allowed.filter(|_| ok) { format!("allowed: {note}") } else { "DIFFERENT".to_string() };
            table.push(format!("{} | {vname} | {differing} of {total} | {largest} | {verdict}", kind.name()));
            if let Some(o) = &out {
                let mut pair = image::RgbaImage::new(cw * 3 + 8, ch);
                for p in pair.pixels_mut() {
                    *p = image::Rgba([255, 0, 255, 255]);
                }
                image::imageops::replace(&mut pair, &hm, 0, 0);
                image::imageops::replace(&mut pair, &kit, cw as i64 + 4, 0);
                image::imageops::replace(&mut pair, &diff, 2 * cw as i64 + 8, 0);
                pair.save(format!("{o}/{}-{vname}-pair.png", kind.name())).unwrap();
            }
            if !ok {
                let piece: Vec<String> = all.iter().filter(|i| !before.contains(i)).map(fmt).collect();
                let want: Vec<&str> = lines.collect();
                let first = piece.iter().zip(want.iter()).position(|(a, b)| a != *b);
                let note = match first {
                    Some(n) => format!("first differing instance #{n}:\n    kit: {}\n    HM : {}", piece[n], want[n]),
                    None => format!("same instances as far as both go ({} kit, {} HM)", piece.len(), want.len()),
                };
                failures.push(format!("{} {vname}: {differing} pixels differ, largest {largest}\n  {note}", kind.name()));
            }
        }
    }
    if let Some(o) = &out {
        std::fs::write(format!("{o}/compare.txt"), table.join("\n")).unwrap();
    }
    assert!(failures.is_empty(), "{} pairs differ:\n{}", failures.len(), failures.join("\n"));
}
