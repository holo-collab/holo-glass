//! CoreText / CoreGraphics glyph rasteriser fallback for Apple system fonts whose outlines
//! use proprietary `hvgl` tables that `ab_glyph` cannot decode (e.g. iOS 18+ `PingFangUI.ttc`).
//! Only invoked lazily when `ab_glyph::Font::outline_glyph` returns `None`.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use holo_glass_draw::font::GlyphBitmap;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

const K_CF_NUMBER_SINT32_TYPE: isize = 3;
const K_CF_NUMBER_FLOAT64_TYPE: isize = 6;
const K_CT_FONT_ORIENTATION_DEFAULT: u32 = 0;
const K_CG_IMAGE_ALPHA_NONE: u32 = 0;
const WGHT_TAG: i32 = 0x7767_6874; // 'wght'

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFAllocatorNull: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;

    fn CFDataCreateWithBytesNoCopy(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        bytes_deallocator: *const c_void,
    ) -> *const c_void;
    fn CFArrayGetCount(the_array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
    fn CFNumberCreate(allocator: *const c_void, the_type: isize, value_ptr: *const c_void) -> *const c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontVariationAttribute: *const c_void;

    fn CTFontManagerCreateFontDescriptorsFromData(data: *const c_void) -> *const c_void;
    fn CTFontDescriptorCreateCopyWithAttributes(
        original: *const c_void,
        attributes: *const c_void,
    ) -> *const c_void;
    fn CTFontCreateWithFontDescriptor(
        descriptor: *const c_void,
        size: f64,
        matrix: *const c_void,
    ) -> *const c_void;
    fn CTFontGetBoundingRectsForGlyphs(
        font: *const c_void,
        orientation: u32,
        glyphs: *const u16,
        bounding_rects: *mut CGRect,
        count: isize,
    ) -> CGRect;
    fn CTFontDrawGlyphs(
        font: *const c_void,
        glyphs: *const u16,
        positions: *const CGPoint,
        count: usize,
        context: *mut c_void,
    );
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceGray() -> *mut c_void;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGContextSetShouldAntialias(c: *mut c_void, should_antialias: bool);
    fn CGContextSetAllowsAntialiasing(c: *mut c_void, allows_antialiasing: bool);
    fn CGContextSetShouldSmoothFonts(c: *mut c_void, should_smooth: bool);
    fn CGContextSetGrayFillColor(c: *mut c_void, gray: f64, alpha: f64);
    fn CGContextRelease(c: *mut c_void);
}

/// Retains a `CTFontDescriptorRef` (stored as `usize` for `Send`) for `(bytes_ptr, face_index, wght)`.
fn cached_descriptor(bytes: &'static [u8], face_index: u32, wght: f32) -> Option<*const c_void> {
    static DESCS: OnceLock<Mutex<HashMap<(usize, u32, i32), usize>>> = OnceLock::new();
    let key = (bytes.as_ptr() as usize, face_index, wght.round() as i32);
    let mut map = DESCS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
    if let Some(&ptr_val) = map.get(&key) {
        return (ptr_val != 0).then_some(ptr_val as *const c_void);
    }
    let desc = unsafe {
        let cf_data = CFDataCreateWithBytesNoCopy(
            ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            kCFAllocatorNull,
        );
        if cf_data.is_null() {
            map.insert(key, 0);
            return None;
        }
        let arr = CTFontManagerCreateFontDescriptorsFromData(cf_data);
        CFRelease(cf_data);
        if arr.is_null() {
            map.insert(key, 0);
            return None;
        }
        let count = CFArrayGetCount(arr);
        let idx = (face_index as isize).min(count - 1);
        let picked = if count > 0 && idx >= 0 {
            let base = CFArrayGetValueAtIndex(arr, idx);
            if !base.is_null() {
                // Apply the requested `wght` axis for variable fonts like `PingFangUI.ttc`.
                let axis_val = WGHT_TAG;
                let wght_val = wght as f64;
                let cf_axis = CFNumberCreate(ptr::null(), K_CF_NUMBER_SINT32_TYPE, &axis_val as *const i32 as *const c_void);
                let cf_wght = CFNumberCreate(ptr::null(), K_CF_NUMBER_FLOAT64_TYPE, &wght_val as *const f64 as *const c_void);
                let var_keys = [cf_axis];
                let var_vals = [cf_wght];
                let var_dict = CFDictionaryCreate(
                    ptr::null(),
                    var_keys.as_ptr(),
                    var_vals.as_ptr(),
                    1,
                    &kCFTypeDictionaryKeyCallBacks as *const c_void,
                    &kCFTypeDictionaryValueCallBacks as *const c_void,
                );
                let attr_keys = [kCTFontVariationAttribute];
                let attr_vals = [var_dict];
                let attr_dict = CFDictionaryCreate(
                    ptr::null(),
                    attr_keys.as_ptr(),
                    attr_vals.as_ptr(),
                    1,
                    &kCFTypeDictionaryKeyCallBacks as *const c_void,
                    &kCFTypeDictionaryValueCallBacks as *const c_void,
                );
                let varied = if !attr_dict.is_null() {
                    CTFontDescriptorCreateCopyWithAttributes(base, attr_dict)
                } else {
                    ptr::null()
                };
                if !attr_dict.is_null() { CFRelease(attr_dict); }
                if !var_dict.is_null() { CFRelease(var_dict); }
                if !cf_wght.is_null() { CFRelease(cf_wght); }
                if !cf_axis.is_null() { CFRelease(cf_axis); }
                if !varied.is_null() { varied } else { CFRetain(base) }
            } else {
                ptr::null()
            }
        } else {
            ptr::null()
        };
        CFRelease(arr);
        picked
    };
    map.insert(key, desc as usize);
    (!desc.is_null()).then_some(desc)
}

fn cached_ct_font(bytes: &'static [u8], face_index: u32, wght: f32, em_px: f32) -> Option<*const c_void> {
    static FONTS: OnceLock<Mutex<HashMap<(usize, u32, i32, u32), usize>>> = OnceLock::new();
    let size_key = (em_px * 2.0).round() as u32;
    let key = (bytes.as_ptr() as usize, face_index, wght.round() as i32, size_key);
    {
        let map = FONTS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
        if let Some(&ptr_val) = map.get(&key) {
            return (ptr_val != 0).then_some(ptr_val as *const c_void);
        }
    }
    let desc = cached_descriptor(bytes, face_index, wght)?;
    let ct_font = unsafe { CTFontCreateWithFontDescriptor(desc, em_px as f64, ptr::null()) };
    let mut map = FONTS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
    if let Some(&existing) = map.get(&key) {
        if !ct_font.is_null() {
            unsafe { CFRelease(ct_font) };
        }
        return (existing != 0).then_some(existing as *const c_void);
    }
    map.insert(key, ct_font as usize);
    (!ct_font.is_null()).then_some(ct_font)
}

fn gray_space() -> *mut c_void {
    static SPACE: OnceLock<usize> = OnceLock::new();
    *SPACE.get_or_init(|| unsafe { CGColorSpaceCreateDeviceGray() as usize }) as *mut c_void
}

/// Rasterises one glyph via CoreText into an 8-bit coverage bitmap aligned to the baseline pen.
pub fn raster_glyph(bytes: &'static [u8], face_index: u32, wght: f32, glyph_id: u16, em_px: f32) -> Option<GlyphBitmap> {
    if glyph_id == 0 || !em_px.is_finite() || em_px <= 0.5 {
        return None;
    }
    let ct_font = cached_ct_font(bytes, face_index, wght, em_px)?;
    let mut bbox = CGRect::default();
    unsafe {
        CTFontGetBoundingRectsForGlyphs(ct_font, K_CT_FONT_ORIENTATION_DEFAULT, &glyph_id, &mut bbox, 1);
    }
    if bbox.size.width <= 0.0 || bbox.size.height <= 0.0 {
        return None;
    }
    let x0 = bbox.origin.x.floor() - 1.0;
    let y0 = bbox.origin.y.floor() - 1.0;
    let x1 = (bbox.origin.x + bbox.size.width).ceil() + 1.0;
    let y1 = (bbox.origin.y + bbox.size.height).ceil() + 1.0;
    let w = (x1 - x0) as u32;
    let h = (y1 - y0) as u32;
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let mut coverage = vec![0u8; (w * h) as usize];
    let space = gray_space();
    if space.is_null() {
        return None;
    }
    unsafe {
        let ctx = CGBitmapContextCreate(
            coverage.as_mut_ptr() as *mut c_void,
            w as usize,
            h as usize,
            8,
            w as usize,
            space,
            K_CG_IMAGE_ALPHA_NONE,
        );
        if ctx.is_null() {
            return None;
        }
        CGContextSetAllowsAntialiasing(ctx, true);
        CGContextSetShouldAntialias(ctx, true);
        CGContextSetShouldSmoothFonts(ctx, false);
        CGContextSetGrayFillColor(ctx, 1.0, 1.0);
        let pos = CGPoint { x: -x0, y: -y0 };
        CTFontDrawGlyphs(ct_font, &glyph_id, &pos, 1, ctx);
        CGContextRelease(ctx);
    }
    if !coverage.iter().any(|&v| v > 0) {
        return None;
    }
    // `CGBitmapContext` stores row 0 as the top edge (`y_up = y1`), so in Y-down coordinates
    // relative to the baseline, `top = -y1`.
    Some(GlyphBitmap { w, h, left: x0 as f32, top: -(y1 as f32), coverage })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::Font;

    #[test]
    fn coretext_rasterises_pingfang_hvgl_and_kohinoor_shapes_hindi() {
        // Test CoreText fallback on any Apple hvgl or system font (including PingFangUI.ttc on iOS/macOS).
        let candidates = [
            "/System/Library/PrivateFrameworks/FontServices.framework/CorePrivate/PingFangUI.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
        ];
        if let Some(path) = candidates.iter().find(|p| std::path::Path::new(p).exists()) {
            let bytes: &'static [u8] = Box::leak(std::fs::read(path).unwrap().into_boxed_slice());
            let f = ab_glyph::FontRef::try_from_slice_and_index(bytes, 0).unwrap();
            let gid = f.glyph_id('简');
            assert_ne!(gid.0, 0, "{path} should map 简");
            let bmp = raster_glyph(bytes, 0, 400.0, gid.0, 32.0).expect("CoreText must rasterise 简");
            assert!(bmp.w > 8 && bmp.h > 8, "w={} h={}", bmp.w, bmp.h);
            assert!(bmp.coverage.iter().any(|&v| v > 180));
            assert!(bmp.top < 0.0, "top={} should sit above baseline", bmp.top);
        }

        // Verify Devanagari shaping reorders short-i matra (ि) before ह in "हिन्दी".
        let dev_path = "/System/Library/Fonts/Kohinoor.ttc";
        if std::path::Path::new(dev_path).exists() {
            let bytes: &'static [u8] = Box::leak(std::fs::read(dev_path).unwrap().into_boxed_slice());
            let f = ab_glyph::FontRef::try_from_slice_and_index(bytes, 0).unwrap();
            let ha_gid = f.glyph_id('ह').0;
            let set = holo_glass_draw::font::FontSet::new_with_sources(
                vec![holo_glass_draw::font::FontSource { font: f, bytes, index: 0, wght: 400.0 }],
                Some(raster_glyph),
            );
            let shaped = set.shape_line("हिन्दी", 32.0, 500.0);
            assert!(shaped.glyphs.len() >= 3, "shaped glyphs: {:?}", shaped.glyphs);
            assert_ne!(
                shaped.glyphs[0].id, ha_gid,
                "Devanagari short-i matra (ि) must be reordered visually BEFORE ह (ha_gid={ha_gid}, shaped={:?})",
                shaped.glyphs
            );
            assert!(shaped.width > 15.0);
        }
    }
}
