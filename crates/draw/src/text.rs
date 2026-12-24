//! Single-line text layout: place characters by advance, cut with "…".
//! No complex shaping: each character sits at the sum of the advances before it.

pub const ELLIPSIS: char = '…';

pub trait GlyphMetrics {
    fn advance(&self, c: char, px: f32) -> f32;
}

#[derive(Debug, Default, PartialEq)]
pub struct LineLayout {
    /// Each character and its x from the start of the line.
    pub glyphs: Vec<(char, f32)>,
    pub width: f32,
    pub truncated: bool,
}

/// Lay out a single line into a caller-owned buffer (reusing its allocation across frames).
/// Returns `(width, truncated)`.
pub fn layout_line_into(
    text: &str,
    px: f32,
    max_width: f32,
    m: &impl GlyphMetrics,
    out: &mut Vec<(char, f32)>,
) -> (f32, bool) {
    out.clear();
    let mut x = 0.0;
    for c in text.chars() {
        out.push((c, x));
        x += m.advance(c, px);
    }
    if x <= max_width {
        return (x, false);
    }
    let ellipsis = m.advance(ELLIPSIS, px);
    if ellipsis > max_width {
        out.clear();
        return (0.0, true);
    }
    let mut keep = out.len();
    for i in 0..out.len() {
        let right = out.get(i + 1).map_or(x, |n| n.1);
        if right + ellipsis > max_width {
            keep = i;
            break;
        }
    }
    let cut_x = if keep == 0 { 0.0 } else { out.get(keep).map_or(x, |n| n.1) };
    out.truncate(keep);
    out.push((ELLIPSIS, cut_x));
    (cut_x + ellipsis, true)
}

/// Width of a single line without allocating a glyph vector.
pub fn measure_line(text: &str, px: f32, max_width: f32, m: &impl GlyphMetrics) -> f32 {
    let mut total = 0.0;
    for c in text.chars() {
        total += m.advance(c, px);
    }
    if total <= max_width {
        return total;
    }
    let ellipsis = m.advance(ELLIPSIS, px);
    if ellipsis > max_width {
        return 0.0;
    }
    let mut x = 0.0;
    for c in text.chars() {
        let a = m.advance(c, px);
        if x + a + ellipsis > max_width {
            break;
        }
        x += a;
    }
    x + ellipsis
}

pub fn layout_line(text: &str, px: f32, max_width: f32, m: &impl GlyphMetrics) -> LineLayout {
    let mut glyphs = Vec::new();
    let (width, truncated) = layout_line_into(text, px, max_width, m, &mut glyphs);
    LineLayout { glyphs, width, truncated }
}

/// One line made of a start and an end that must stay whole (", page 4"): when the two
/// don't fit together, the start is cut with "…" and the end kept. Returns the text to draw.
pub fn shorten_keeping_end(start: &str, end: &str, px: f32, max_width: f32, m: &impl GlyphMetrics) -> String {
    let whole = layout_line(&format!("{start}{end}"), px, max_width, m);
    let end_w: f32 = end.chars().map(|c| m.advance(c, px)).sum();
    if !whole.truncated || end_w + m.advance(ELLIPSIS, px) > max_width {
        return whole.glyphs.iter().map(|g| g.0).collect();
    }
    let start = layout_line(start, px, max_width - end_w, m);
    start.glyphs.iter().map(|g| g.0).chain(end.chars()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character is 10 px wide, whatever the size.
    struct Fixed;
    impl GlyphMetrics for Fixed {
        fn advance(&self, _c: char, _px: f32) -> f32 {
            10.0
        }
    }

    fn chars(l: &LineLayout) -> String {
        l.glyphs.iter().map(|g| g.0).collect()
    }

    #[test]
    fn fits_whole() {
        let l = layout_line("hello", 12.0, 100.0, &Fixed);
        assert_eq!(chars(&l), "hello");
        assert_eq!(l.glyphs.iter().map(|g| g.1).collect::<Vec<_>>(), vec![0.0, 10.0, 20.0, 30.0, 40.0]);
        assert_eq!(l.width, 50.0);
        assert!(!l.truncated);
    }

    #[test]
    fn keeps_the_end_and_shortens_the_start() {
        assert_eq!(shorten_keeping_end("Read · Ch 1", ", p 4", 12.0, 200.0, &Fixed), "Read · Ch 1, p 4", "fits whole");
        assert_eq!(shorten_keeping_end("Read · A very long name", ", p 4", 12.0, 130.0, &Fixed), "Read · …, p 4");
        assert_eq!(shorten_keeping_end("Read", "", 12.0, 30.0, &Fixed), "Re…", "no end to keep");
        assert_eq!(shorten_keeping_end("Read", ", page 4", 12.0, 50.0, &Fixed), "Read…", "end too wide: cut as one line");
    }

    #[test]
    fn cuts_with_ellipsis() {
        let l = layout_line("hello world", 12.0, 60.0, &Fixed);
        assert_eq!(chars(&l), "hello…");
        assert_eq!(l.width, 60.0);
        assert!(l.truncated);
    }

    #[test]
    fn empty_text() {
        let l = layout_line("", 12.0, 60.0, &Fixed);
        assert!(l.glyphs.is_empty());
        assert_eq!(l.width, 0.0);
        assert!(!l.truncated);
    }

    #[test]
    fn not_even_the_ellipsis_fits() {
        let l = layout_line("abc", 12.0, 5.0, &Fixed);
        assert!(l.glyphs.is_empty());
        assert!(l.truncated);
    }

    #[test]
    fn japanese_cut() {
        let l = layout_line("設定アプリ", 12.0, 30.0, &Fixed);
        assert_eq!(chars(&l), "設定…");
    }

    #[test]
    fn layout_line_into_reuses_buffer_and_matches_measure_line() {
        let mut buf = Vec::new();
        for (text, max_w) in [
            ("hello", 100.0),
            ("hello world", 60.0),
            ("", 60.0),
            ("abc", 5.0),
            ("abc", 12.0),
            ("設定アプリ", 30.0),
            ("short", 50.0),
        ] {
            let expected = layout_line(text, 12.0, max_w, &Fixed);
            let (w, trunc) = layout_line_into(text, 12.0, max_w, &Fixed, &mut buf);
            assert_eq!(buf, expected.glyphs, "glyphs for {text:?} max_w={max_w}");
            assert_eq!(w, expected.width, "width for {text:?} max_w={max_w}");
            assert_eq!(trunc, expected.truncated, "truncated for {text:?} max_w={max_w}");
            assert_eq!(measure_line(text, 12.0, max_w, &Fixed), expected.width, "measure_line for {text:?} max_w={max_w}");
        }
    }
}
