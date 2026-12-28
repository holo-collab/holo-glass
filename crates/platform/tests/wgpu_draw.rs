//! The wgpu drawing (desktop) draws what the OpenGL one does. Each test draws into a
//! picture off screen and checks its pixels: `cargo test -p holo-glass-platform --features wgpu`.
//! Needs a graphics card (or a software one); without one the tests say so and pass.
#![cfg(feature = "wgpu")]

use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};
use holo_glass_platform::gpu::{self, Format, Gl, PageDraw, UiPass};

const S: (i32, i32) = (32, 32);

fn gl() -> Option<Gl> {
    let gl = Gl::headless();
    if gl.is_none() {
        eprintln!("no graphics card: skipped");
    }
    gl
}

fn at(px: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * S.0 as usize + x) * 4;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
}

fn atlases(gl: &Gl) -> (gpu::Texture, gpu::Texture) {
    (gpu::texture(gl, Format::Rgba8, (64, 64)), gpu::texture(gl, Format::R8, (64, 64)))
}

#[test]
fn a_rectangle_is_drawn_in_its_color_where_it_is() {
    let Some(gl) = gl() else { return };
    let (icons, glyphs) = atlases(&gl);
    let mut b = Batch::new();
    b.rect(Rect::new(4.0, 4.0, 8.0, 8.0), Rgba::hex(0xFF0000), 0.0);
    gl.begin_frame();
    UiPass::new(&gl).draw(&gl, &icons, &glyphs, b.instances(), S, false);
    let px = gl.capture((S.0 as u32, S.1 as u32));
    assert_eq!(at(&px, 8, 8), [255, 0, 0, 255]);
    assert_eq!(at(&px, 20, 20), [0, 0, 0, 255], "the rest stays black");
}

#[test]
fn clearing_wipes_what_was_drawn_before() {
    let Some(gl) = gl() else { return };
    let (icons, glyphs) = atlases(&gl);
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, 32.0, 32.0), Rgba::hex(0xFF0000), 0.0);
    let mut ui = UiPass::new(&gl);
    gl.begin_frame();
    ui.draw(&gl, &icons, &glyphs, b.instances(), S, false);
    gpu::clear(&gl, S);
    let px = gl.capture((32, 32));
    assert_eq!(at(&px, 16, 16), [0, 0, 0, 255]);
}

#[test]
fn an_icon_shows_its_pixels() {
    let Some(gl) = gl() else { return };
    let (icons, glyphs) = atlases(&gl);
    gpu::write(&gl, &icons, Format::Rgba8, 0, 0, 4, 4, &[0, 255, 0, 255].repeat(16));
    let mut b = Batch::new();
    b.image(Rect::new(0.0, 0.0, 16.0, 16.0), [0.0, 0.0, 4.0 / 64.0, 4.0 / 64.0], 0.0, 1.0);
    gl.begin_frame();
    UiPass::new(&gl).draw(&gl, &icons, &glyphs, b.instances(), S, false);
    let px = gl.capture((32, 32));
    assert_eq!(at(&px, 8, 8), [0, 255, 0, 255]);
}

#[test]
fn a_grown_atlas_keeps_its_pixels() {
    let Some(gl) = gl() else { return };
    let (mut icons, glyphs) = atlases(&gl);
    gpu::write(&gl, &icons, Format::Rgba8, 0, 0, 4, 4, &[0, 0, 255, 255].repeat(16));
    gpu::grow(&gl, &mut icons, Format::Rgba8, 64, 64, 128).unwrap();
    let mut b = Batch::new();
    b.image(Rect::new(0.0, 0.0, 16.0, 16.0), [0.0, 0.0, 4.0 / 64.0, 4.0 / 128.0], 0.0, 1.0);
    gl.begin_frame();
    UiPass::new(&gl).draw(&gl, &icons, &glyphs, b.instances(), S, false);
    let px = gl.capture((32, 32));
    assert_eq!(at(&px, 8, 8), [0, 0, 255, 255]);
}

#[test]
fn a_page_is_drawn_shrunk_into_its_rectangle_and_things_drawn_later_go_on_top() {
    let Some(gl) = gl() else { return };
    let (icons, glyphs) = atlases(&gl);
    let page = gpu::page_tile(&gl, 64, 64, &[0, 0, 255, 255].repeat(64 * 64));
    let mut pages = PageDraw::new(&gl);
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, 4.0, 4.0), Rgba::hex(0xFFFFFF), 0.0);
    gl.begin_frame();
    pages.draw(&gl, (32, 32), &[(&page, Rect::new(0.0, 0.0, 16.0, 16.0))], 1.0);
    UiPass::new(&gl).draw(&gl, &icons, &glyphs, b.instances(), S, false);
    let px = gl.capture((32, 32));
    assert_eq!(at(&px, 8, 8), [0, 0, 255, 255], "the page, shrunk to a quarter");
    assert_eq!(at(&px, 24, 24), [0, 0, 0, 255], "outside the page's rectangle");
    assert_eq!(at(&px, 1, 1), [255, 255, 255, 255], "drawn after the page, so on top");
}

#[test]
fn a_video_frame_is_drawn_and_each_new_frame_replaces_it() {
    let Some(gl) = gl() else { return };
    let frame = gpu::frame_tile(&gl, 16, 16);
    let mut pages = PageDraw::new(&gl);
    for (rgba, name) in [([255, 0, 0, 255], "the first frame"), ([0, 255, 0, 255], "the next frame, written over it")] {
        gpu::write_frame(&gl, &frame, 16, 16, &rgba.repeat(16 * 16));
        gl.begin_frame();
        pages.draw(&gl, (32, 32), &[(&frame, Rect::new(0.0, 0.0, 32.0, 32.0))], 1.0);
        let px = gl.capture((32, 32));
        assert_eq!(at(&px, 16, 16), rgba, "{name}");
    }
}

/// Left half red, right half blue, then a frosted square over the middle.
fn draw_split_with_frost(gl: &Gl, with_frost: bool) -> Vec<u8> {
    let (icons, glyphs) = atlases(gl);
    let frost = Rect::new(8.0, 8.0, 16.0, 16.0);
    let mut ui = UiPass::new(gl);
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, 16.0, 32.0), Rgba::hex(0xFF0000), 0.0);
    b.rect(Rect::new(16.0, 0.0, 16.0, 32.0), Rgba::hex(0x0000FF), 0.0);
    gl.begin_frame();
    ui.draw(gl, &icons, &glyphs, b.instances(), S, false);
    if with_frost {
        ui.capture_backdrop(gl, S, &[frost], 8.0);
        let mut f = Batch::new();
        f.frost(frost, 0.0, Rgba::hex(0x000000).with_alpha(0.0));
        ui.draw(gl, &icons, &glyphs, f.instances(), S, false);
    }
    gl.capture((S.0 as u32, S.1 as u32))
}

#[test]
fn frost_blurs_what_was_drawn_under_it() {
    let Some(gl) = gl() else { return };
    let px = draw_split_with_frost(&gl, true);
    let c = at(&px, 16, 16);
    assert!(c[0] > 40 && c[2] > 40, "the red and the blue run together at the seam: {c:?}");
    assert_eq!(at(&px, 2, 2), [255, 0, 0, 255], "far from the frost stays pure red");
    assert_eq!(at(&px, 29, 29), [0, 0, 255, 255], "far from the frost stays pure blue");
}

#[test]
fn frost_outside_its_rect_changes_nothing() {
    let Some(gl) = gl() else { return };
    let plain = draw_split_with_frost(&gl, false);
    let frosted = draw_split_with_frost(&gl, true);
    let mut changed_inside = false;
    for y in 0..S.1 as usize {
        for x in 0..S.0 as usize {
            let inside = (8..24).contains(&x) && (8..24).contains(&y);
            if inside {
                changed_inside |= at(&plain, x, y) != at(&frosted, x, y);
            } else {
                assert_eq!(at(&plain, x, y), at(&frosted, x, y), "pixel {x},{y} is outside the frost");
            }
        }
    }
    assert!(changed_inside, "the frost does change what is inside it");
}

/// A frost that fades out downward (a header's edge over a scrolling page): blurred at the top,
/// the page as it is at the bottom.
#[test]
fn a_fading_frost_is_blurred_at_the_top_and_gone_at_the_bottom() {
    let Some(gl) = gl() else { return };
    let (icons, glyphs) = atlases(&gl);
    let region = Rect::new(0.0, 0.0, 32.0, 32.0);
    let mut ui = UiPass::new(&gl);
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, 16.0, 32.0), Rgba::hex(0xFF0000), 0.0);
    b.rect(Rect::new(16.0, 0.0, 16.0, 32.0), Rgba::hex(0x0000FF), 0.0);
    gl.begin_frame();
    ui.draw(&gl, &icons, &glyphs, b.instances(), S, false);
    ui.capture_backdrop(&gl, S, &[region], 8.0);
    let mut f = Batch::new();
    f.frost_fade(region, Rgba::hex(0x000000).with_alpha(0.0), 0.3);
    ui.draw(&gl, &icons, &glyphs, f.instances(), S, false);
    let px = gl.capture((S.0 as u32, S.1 as u32));
    let top = at(&px, 15, 1);
    assert!(top[0] > 40 && top[2] > 40, "blurred at the top: {top:?}");
    let bottom = at(&px, 15, 31);
    assert!(bottom[0] > 230 && bottom[2] < 25, "the page itself at the bottom: {bottom:?}");
}

#[test]
fn lite_glass_blurs_backdrop_with_single_tap_shader() {
    let Some(gl) = Gl::headless() else { return };
    let cfg = holo_glass_platform::render::RendererConfig { image_atlas: (64, 64), image_atlas_max_h: 64, glyph_atlas: (64, 64) };
    let mut r = holo_glass_platform::render::Renderer::new(&gl, cfg);
    r.glass_tier = holo_glass_platform::GlassTier::Lite;
    let scr = (160i32, 160i32);
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, 80.0, 160.0), Rgba::hex(0xFF0000), 0.0);
    b.rect(Rect::new(80.0, 0.0, 80.0, 160.0), Rgba::hex(0x0000FF), 0.0);
    b.glass_frosted(
        Rect::new(20.0, 50.0, 120.0, 60.0),
        20.0,
        holo_glass_draw::glass::tint(true),
        true,
        1.0,
        holo_glass_draw::glass::Live::default(),
        0.0,
    );
    r.begin_frame();
    r.draw(&gl, &b, scr);
    let px = gl.capture((scr.0 as u32, scr.1 as u32));
    let seam = |x: usize, y: usize| {
        let i = (y * scr.0 as usize + x) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    let mid = seam(79, 80);
    // At the red/blue seam under Lite glass, both red and blue channels must bleed through softly.
    assert!(mid[0] > 25 && mid[2] > 25, "expected blurred seam under Lite glass, got {mid:?}");
    let rim = seam(80, 51);
    assert!(rim[0] > mid[0] || rim[1] > mid[1], "expected specular rim on Lite glass, rim={rim:?} mid={mid:?}");
}

#[test]
fn fake_glass_draws_translucent_specular_without_backdrop_capture() {
    let Some(gl) = Gl::headless() else { return };
    let cfg = holo_glass_platform::render::RendererConfig { image_atlas: (64, 64), image_atlas_max_h: 64, glyph_atlas: (64, 64) };
    let mut r = holo_glass_platform::render::Renderer::new(&gl, cfg);
    r.glass_tier = holo_glass_platform::GlassTier::Fake;
    let scr = (160i32, 160i32);
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, 80.0, 160.0), Rgba::hex(0xFF0000), 0.0);
    b.rect(Rect::new(80.0, 0.0, 80.0, 160.0), Rgba::hex(0x0000FF), 0.0);
    b.glass_frosted(
        Rect::new(20.0, 50.0, 120.0, 60.0),
        20.0,
        holo_glass_draw::glass::tint(true),
        true,
        1.0,
        holo_glass_draw::glass::Live::default(),
        0.0,
    );
    r.begin_frame();
    r.draw(&gl, &b, scr);
    let px = gl.capture((scr.0 as u32, scr.1 as u32));
    let at_xy = |x: usize, y: usize| {
        let i = (y * scr.0 as usize + x) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    let left_body = at_xy(50, 80);
    let right_body = at_xy(110, 80);
    // Fake glass is translucent (~84% dark glass): red bleeds through on left, blue on right.
    assert!(left_body[0] > right_body[0] + 15, "left should show red bleed: L={left_body:?} R={right_body:?}");
    assert!(right_body[2] > left_body[2] + 15, "right should show blue bleed: L={left_body:?} R={right_body:?}");
    // Top rim + specular sheen must be brighter than the bottom interior.
    let top_rim = at_xy(80, 51);
    let bot_mid = at_xy(80, 100);
    assert!(top_rim[1] > bot_mid[1] + 5, "expected specular top rim + sheen: top={top_rim:?} bot={bot_mid:?}");
}

#[test]
fn tab_lens_overlay_preserves_icon_across_all_tiers_and_retained_capture() {
    let Some(gl) = Gl::headless() else { return };
    let cfg = holo_glass_platform::render::RendererConfig { image_atlas: (64, 64), image_atlas_max_h: 64, glyph_atlas: (64, 64) };
    let mut r = holo_glass_platform::render::Renderer::new(&gl, cfg);
    let scr = (200i32, 160i32);
    let bar = Rect::new(10.0, 60.0, 180.0, 60.0);
    let icon = Rect::new(82.0, 72.0, 36.0, 36.0);
    let lens = Rect::new(58.0, 56.0, 84.0, 68.0);
    for (tier, pre_capture, label) in [
        (holo_glass_platform::GlassTier::Full, false, "Full (fresh)"),
        (holo_glass_platform::GlassTier::Full, true, "Full (retained pre-capture)"),
        (holo_glass_platform::GlassTier::Lite, false, "Lite (fresh)"),
        (holo_glass_platform::GlassTier::Lite, true, "Lite (retained pre-capture)"),
        (holo_glass_platform::GlassTier::Fake, false, "Fast (fake)"),
    ] {
        r.glass_tier = tier;
        r.begin_frame();
        if pre_capture {
            let mut bg = Batch::new();
            // Non-black card behind the bar so a stale pre-bar backdrop would visibly erase the blue icon.
            bg.rect(Rect::new(0.0, 0.0, 200.0, 160.0), Rgba::hex(0x2A2A2D), 0.0);
            r.capture_backdrop(&gl, &mut bg, scr, &[bar]);
        }
        let mut b = Batch::new();
        if !pre_capture {
            b.rect(Rect::new(0.0, 0.0, 200.0, 160.0), Rgba::hex(0x2A2A2D), 0.0);
        }
        b.glass_frosted(
            bar,
            30.0,
            holo_glass_draw::glass::tint(true),
            true,
            1.0,
            holo_glass_draw::glass::Live::default(),
            0.0,
        );
        // Bright blue active tab icon drawn after the bar, underneath the lifted overlay lens.
        b.rect(icon, Rgba::hex(0x0A84FF), 6.0);
        // Lifted Liquid Glass overlay droplet (`params.z = 3.0`, `lift = 1.0`, `fade = 1.0`).
        b.glass_tab_overlay(lens, 34.0, [0.22, 0.22, 0.25, 0.18], true, 1.0, 1.0, 1.0, 1.0);
        r.draw(&gl, &b, scr);
        let px = gl.capture((scr.0 as u32, scr.1 as u32));
        let i = (90 * scr.0 as usize + 100) * 4;
        let center = [px[i], px[i + 1], px[i + 2], px[i + 3]];
        assert!(
            center[2] > 140 && center[2] > center[0].saturating_add(60),
            "{label}: tab icon must stay brightly visible under lifted overlay lens, got {center:?}"
        );
    }
}

#[test]
fn tab_lens_overlay_captures_at_1to1_native_resolution_on_large_screens() {
    let Some(gl) = Gl::headless() else { return };
    let cfg = holo_glass_platform::render::RendererConfig { image_atlas: (64, 64), image_atlas_max_h: 64, glyph_atlas: (64, 64) };
    let mut r = holo_glass_platform::render::Renderer::new(&gl, cfg);
    // 1206x1206 triggers grab_div=4 on the normal frosted grab buffer; overlay MUST still capture 1:1.
    let scr = (1206i32, 1206i32);
    let bar = Rect::new(40.0, 1020.0, 1126.0, 140.0);
    let lens = Rect::new(460.0, 1004.0, 286.0, 172.0);
    r.glass_tier = holo_glass_platform::GlassTier::Full;
    r.begin_frame();
    let mut b = Batch::new();
    b.rect(Rect::new(0.0, 0.0, scr.0 as f32, scr.1 as f32), Rgba::hex(0x000000), 0.0);
    b.glass_frosted(bar, 70.0, holo_glass_draw::glass::tint(true), true, 3.0, holo_glass_draw::glass::Live::default(), 0.0);
    // Thin crisp 4px white vertical bar + 4px dark gap alternating across the center of the lens.
    for k in -4..=4i32 {
        let x = 603.0 + (k as f32) * 8.0 - 2.0;
        b.rect(Rect::new(x, 1060.0, 4.0, 60.0), Rgba::hex(0xFFFFFF), 0.0);
    }
    b.glass_tab_overlay(lens, 86.0, [0.16, 0.18, 0.22, 0.05], true, 3.0, 1.0, 1.0, 1.0);
    r.draw(&gl, &b, scr);
    let px = gl.capture((scr.0 as u32, scr.1 as u32));
    // Measure horizontal luminance swing across the center row (y = 1090).
    let mut lo = 255u8;
    let mut hi = 0u8;
    for x in 575..631usize {
        let i = (1090 * scr.0 as usize + x) * 4;
        let l = px[i].max(px[i + 1]).max(px[i + 2]);
        lo = lo.min(l);
        hi = hi.max(l);
    }
    assert!(
        hi.saturating_sub(lo) > 150,
        "1:1 droplet capture must preserve sharp alternating 4px stripes (lo={lo}, hi={hi})"
    );
}
