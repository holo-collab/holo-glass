//! Where a touch goes while something is open over the page.

use holo_glass_draw::Rect;

/// Where a touch lands: the page (nothing open), the open piece, or outside it (which closes it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Page,
    Modal,
    Close,
}

pub fn route(modal: Option<Rect>, x: f32, y: f32) -> Route {
    match modal {
        None => Route::Page,
        Some(r) if r.contains(x, y) => Route::Modal,
        Some(_) => Route::Close,
    }
}

/// The width of the phone's own Back-gesture strip at each side edge, when it has not said.
pub const GESTURE_STRIP_DP: f32 = 24.0;

/// A touch at `x` lands in the system's gesture strip. `insets` is what the host reported
/// (left, right, in pixels); without it the strip is `GESTURE_STRIP_DP` each side.
pub fn in_gesture_strip(x: f32, width: f32, insets: Option<(f32, f32)>, d: f32) -> bool {
    let (l, r) = insets.unwrap_or((GESTURE_STRIP_DP * d, GESTURE_STRIP_DP * d));
    x < l || x > width - r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_sends_touches_by_the_open_shape() {
        let r = Rect::new(100.0, 100.0, 200.0, 100.0);
        assert_eq!(route(None, 150.0, 150.0), Route::Page);
        assert_eq!(route(Some(r), 150.0, 150.0), Route::Modal);
        assert_eq!(route(Some(r), 50.0, 150.0), Route::Close);
        assert_eq!(route(Some(r), r.x + r.w, 150.0), Route::Close);
    }

    #[test]
    fn gesture_strip_defaults_to_24_dp() {
        assert!(in_gesture_strip(10.0, 780.0, None, 2.0));
        assert!(!in_gesture_strip(50.0, 780.0, None, 2.0));
        assert!(in_gesture_strip(735.0, 780.0, None, 2.0));
        assert!(!in_gesture_strip(10.0, 780.0, Some((0.0, 0.0)), 2.0));
    }
}
