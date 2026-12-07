//! A settled motion store steps and answers without allocating.

use holo_glass::motion::{Channel, Motion};
use holo_glass::theme::{Look, Theme, ThemeMode};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

#[test]
fn a_settled_store_steps_and_answers_without_allocating() {
    let mut m = Motion::new();
    m.set_theme(&Theme { look: Look::Modern, mode: ThemeMode::Dark, system_dark: true, frosted: true, reduce_motion: false });
    m.begin_frame(1, 0.0);
    // 48 knobs and 48 lifts at distinct places (a lift is kept once a pointer has held it).
    for i in 0..48 {
        let (x, y) = (10.0 + 200.0 * i as f32, 20.0);
        m.knob_at(x, y, 0.0);
        m.set_touch(Some((x + 5.0, y + 5.0)));
        m.lift_free((x, y, 50.0, 40.0), None, false);
    }
    m.set_touch(None);
    for ch in [Channel::Menu, Channel::Pop, Channel::Swap, Channel::Sheet, Channel::Toast, Channel::TabX, Channel::Search] {
        m.aim(ch, 1.0);
    }
    for i in 0..48 {
        m.knob_at(10.0 + 200.0 * i as f32, 20.0, 1.0);
    }
    m.advance(3000.0);
    m.step(1.0 / 60.0);
    assert!(!m.moving(), "everything has settled");
    m.frozen = false;
    ALLOCS.store(0, Ordering::SeqCst);
    for i in 0..600 {
        m.step(1.0 / 120.0);
        let _ = m.moving();
        let k = (i % 48) as f32;
        let _ = m.knob_at(10.0 + 200.0 * k, 20.0, 1.0);
    }
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert!(!m.moving());
}
