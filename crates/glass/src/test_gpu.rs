//! The headless picture harness: draws a sample into a picture off screen on the real graphics
//! card and hands back its pixels. Never skips quietly: without a card it panics, unless
//! `HG_ALLOW_NO_GPU=1` says a skip is fine (then the test that asked ends at once).

use crate::motion::Motion;
use crate::samples::{Drawn, SampleSetup};
use crate::ui::Ui;
use holo_glass_draw::batch::{Batch, Instance};
use holo_glass_platform::render::{Renderer, RendererConfig};
use holo_glass_platform::Gl;

/// A card and a renderer with its fonts loaded.
pub(crate) fn require_gpu() -> (Gl, Renderer) {
    let Some(gl) = Gl::headless() else {
        if std::env::var("HG_ALLOW_NO_GPU").as_deref() == Ok("1") {
            eprintln!("no graphics card: skipped (HG_ALLOW_NO_GPU=1)");
            std::process::exit(0);
        }
        panic!("no graphics card (set VK_DRIVER_FILES, or HG_ALLOW_NO_GPU=1 to skip)");
    };
    let r = new_renderer(&gl);
    (gl, r)
}

/// A new renderer with its fonts loaded: a fresh glyph atlas, so letters sit where Holo Manga's
/// own fresh renderer puts them.
pub(crate) fn new_renderer(gl: &Gl) -> Renderer {
    let mut r = Renderer::new(gl, RendererConfig::LAUNCHER);
    r.load_fonts();
    // Every glyph is drawn in the first frame (the phone spreads them over frames).
    r.set_glyph_budget(std::time::Duration::from_secs(30));
    r
}

/// Draws what `build` puts on a screen of the sample's size and returns the picture (RGBA, the
/// screen's width by height), the instances drawn and what `build` answered.
pub(crate) fn shot(
    gl: &Gl,
    r: &mut Renderer,
    s: &SampleSetup,
    motion: &mut Motion,
    build: impl FnOnce(&mut Ui) -> Drawn,
) -> (Vec<u8>, Vec<Instance>, Drawn) {
    let (w, h) = (s.screen.w as u32, s.screen.h as u32);
    let mut batch = Batch::new();
    r.begin_frame();
    // Classic on a Modern layout draws square.
    holo_glass_draw::batch::set_square(s.theme.palette().square);
    let drawn = {
        let mut ui = Ui { gl, r: &mut *r, batch: &mut batch, theme: s.theme, screen: s.screen, motion };
        build(&mut ui)
    };
    // The very first frame of a renderer can lose letters it rasterised in that same frame, so
    // the frame is drawn twice: the letters are in the atlas by the second.
    r.draw(gl, &batch, (w as i32, h as i32));
    r.begin_frame();
    r.draw(gl, &batch, (w as i32, h as i32));
    holo_glass_draw::batch::set_square(false);
    (gl.capture((w, h)), batch.instances().to_vec(), drawn)
}

/// Saves a picture as `$HG_SHOTS/<name>.png`, only when `HG_SHOTS` is set.
pub(crate) fn save_png(name: &str, w: u32, h: u32, rgba: &[u8]) {
    let Ok(dir) = std::env::var("HG_SHOTS") else { return };
    std::fs::create_dir_all(&dir).expect("HG_SHOTS folder");
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).expect("picture size");
    img.save(format!("{dir}/{name}.png")).expect("save png");
}
