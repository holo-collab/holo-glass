//! The host picture path: draws the demo through the very `DemoApp::draw` the phone runs, on the
//! real graphics card with no window, and hands back the pixels. Never skips quietly: without a
//! card it panics, unless `HG_ALLOW_NO_GPU=1` says a skip is fine.

use crate::app::DemoApp;
use holo_glass_draw::batch::Batch;
use holo_glass_platform::render::{Renderer, RendererConfig};
use holo_glass_platform::Gl;

pub fn require_gpu() -> (Gl, Renderer) {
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

pub fn new_renderer(gl: &Gl) -> Renderer {
    let mut r = Renderer::new(gl, RendererConfig::LAUNCHER);
    r.load_fonts();
    // Every letter is made in the first frame (the phone spreads them over frames).
    r.set_glyph_budget(std::time::Duration::from_secs(30));
    r
}

/// The app's picture as it stands: drawn twice (the first frame of a renderer can lose letters
/// it made in that same frame), then read back. Also the instances of the last frame.
pub fn render(app: &mut DemoApp, gl: &Gl, r: &mut Renderer, batch: &mut Batch) -> Vec<u8> {
    app.draw(gl, r, batch);
    app.draw(gl, r, batch);
    let s = app.screen();
    gl.capture((s.w as u32, s.h as u32))
}

pub fn save_png(dir: &str, name: &str, w: u32, h: u32, rgba: &[u8]) {
    std::fs::create_dir_all(dir).expect("shots folder");
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).expect("picture size");
    img.save(format!("{dir}/{name}.png")).expect("save png");
}
