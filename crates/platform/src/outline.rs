//! Zero-overdraw decomposition of square stroked outlines into non-overlapping flat edge rects.
//!
//! Performed inside `UiPass::draw` rather than `Batch::outline` so `Batch::instances()` stays
//! untouched (preserving unit tests like `the_focus_frame_is_one_scaled_square_outline`) while
//! every backend eliminates ~98% transparent bounding-box fragment overdraw and merges Classic
//! outlines into the fast flat-rect draw bucket.

use holo_glass_draw::batch::{Instance, KIND_SHAPE};

/// Decomposes a square, non-soft, single-radius outline instance into 1 solid rect (when stroke
/// covers the interior) or 4 strictly non-overlapping `Fast` edge rects (top, bottom, left, right).
/// Returns `None` for any instance that is not a qualifying square outline.
#[inline]
pub(crate) fn expand_square_outline(inst: &Instance) -> Option<([Instance; 4], usize)> {
    if inst.params[3] != KIND_SHAPE
        || inst.params[0] > 0.0
        || inst.params[1] < 0.9
        || inst.params[2] > 0.0
        || inst.extra[3] > 0.5
        || inst.uv[0] > 0.5
    {
        return None;
    }
    let [x, y, w, h] = inst.rect;
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    let sw = inst.params[1];
    if !sw.is_finite() {
        return None;
    }
    let flat = |rect: [f32; 4]| Instance {
        rect,
        color: inst.color,
        uv: [0.0; 4],
        params: [0.0, 0.0, 0.0, KIND_SHAPE],
        extra: [0.0; 4],
    };
    if 2.0 * sw >= w || 2.0 * sw >= h {
        let zero = flat([0.0; 4]);
        return Some(([flat([x, y, w, h]), zero, zero, zero], 1));
    }
    let inner_h = h - 2.0 * sw;
    Some((
        [
            flat([x, y, w, sw]),
            flat([x, y + h - sw, w, sw]),
            flat([x, y + sw, sw, inner_h]),
            flat([x + w - sw, y + sw, sw, inner_h]),
        ],
        4,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_square_outline_into_four_non_overlapping_edges() {
        let inst = Instance {
            rect: [10.0, 20.0, 100.0, 40.0],
            color: [1.0, 0.5, 0.25, 0.5],
            uv: [0.0; 4],
            params: [0.0, 2.0, 0.0, KIND_SHAPE],
            extra: [0.0; 4],
        };
        let (edges, n) = expand_square_outline(&inst).expect("square outline");
        assert_eq!(n, 4);
        assert_eq!(edges[0].rect, [10.0, 20.0, 100.0, 2.0]);
        assert_eq!(edges[1].rect, [10.0, 58.0, 100.0, 2.0]);
        assert_eq!(edges[2].rect, [10.0, 22.0, 2.0, 36.0]);
        assert_eq!(edges[3].rect, [108.0, 22.0, 2.0, 36.0]);
        for e in &edges[..n] {
            assert_eq!(e.params, [0.0, 0.0, 0.0, KIND_SHAPE]);
            assert_eq!(e.color, inst.color);
        }
    }

    #[test]
    fn collapses_thick_square_outline_to_one_rect() {
        let inst = Instance {
            rect: [0.0, 0.0, 6.0, 4.0],
            color: [1.0; 4],
            uv: [0.0; 4],
            params: [0.0, 2.5, 0.0, KIND_SHAPE],
            extra: [0.0; 4],
        };
        let (edges, n) = expand_square_outline(&inst).expect("thick outline");
        assert_eq!(n, 1);
        assert_eq!(edges[0].rect, [0.0, 0.0, 6.0, 4.0]);
    }

    #[test]
    fn skips_rounded_or_soft_or_filled_shapes() {
        let base = Instance {
            rect: [0.0, 0.0, 50.0, 50.0],
            color: [1.0; 4],
            uv: [0.0; 4],
            params: [0.0, 1.0, 0.0, KIND_SHAPE],
            extra: [0.0; 4],
        };
        assert!(expand_square_outline(&Instance { params: [4.0, 1.0, 0.0, KIND_SHAPE], ..base }).is_none());
        assert!(expand_square_outline(&Instance { params: [0.0, 1.0, 1.0, KIND_SHAPE], ..base }).is_none());
        assert!(expand_square_outline(&Instance { params: [0.0, 0.0, 0.0, KIND_SHAPE], ..base }).is_none());
        assert!(expand_square_outline(&Instance { extra: [0.0, 0.0, 0.0, 1.0], ..base }).is_none());
    }
}
