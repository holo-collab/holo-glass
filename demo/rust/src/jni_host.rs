//! The phone's shell around `DemoApp`: the JNI calls the activity makes, one drawing thread fed
//! by a channel, and the calls back into the activity (the next frame, the typing lines).
//! Built for Android only; nothing in here decides what is drawn.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use holo_glass_draw::batch::Batch;
use holo_glass_platform::gl_surface::GlSurface;
use holo_glass_platform::render::{Renderer, RendererConfig};
use jni::objects::{Global, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{jni_sig, jni_str, EnvUnowned, JavaVM};
use ndk_sys::ANativeWindow;

use crate::app::{DemoApp, Field, FieldRequest, TouchKind};

const TAG: &str = "hologlass";

enum Msg {
    Init { activity: Global<JObject<'static>>, density: f32 },
    SurfaceReady(usize),
    SurfaceDestroyed,
    Insets { top: f32, bottom: f32 },
    GestureInsets { left: f32, right: f32 },
    DisplayRate(f32),
    Vsync(i64),
    Touch { kind: i32, x: f32, y: f32 },
    TouchUp { x: f32, y: f32 },
    Back,
    SystemLook(bool),
    ReduceMotion(bool),
    Keyboard(f32),
    PromptText(String),
    PromptDone,
    SearchChanged(String),
    SearchSubmit(String),
}

static TX: OnceLock<Sender<Msg>> = OnceLock::new();
static JVM: OnceLock<JavaVM> = OnceLock::new();
/// The drawing thread wants a frame time for the next refresh too (read by the activity's
/// frame callback, so the chain of callbacks goes on or ends).
static WANT_VSYNC: AtomicBool = AtomicBool::new(false);
/// A frame callback is already on its way (so none is asked for twice).
static CHAIN: AtomicBool = AtomicBool::new(false);

fn send(msg: Msg) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(msg);
    }
}

fn request_vsync(activity: &Global<JObject<'static>>) {
    let Some(vm) = JVM.get() else { return };
    let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        env.call_method(activity.as_obj(), jni_str!("onRequestVsync"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

/// Hands one typing-line request to the activity (HM's two calls, with HM's signatures).
fn show_field(activity: &Global<JObject<'static>>, screen_w: f32, req: &FieldRequest) {
    let Some(vm) = JVM.get() else { return };
    let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let obj = activity.as_obj();
        let ji = env.new_string(&req.text)?;
        let jh = env.new_string(&req.hint)?;
        let r = req.rect;
        match req.field {
            Field::Dialog => {
                env.call_method(
                    obj,
                    jni_str!("onShowPromptInput"),
                    jni_sig!("(ZZZILjava/lang/String;Ljava/lang/String;IIIIII)V"),
                    &[
                        JValue::Bool(req.show),
                        JValue::Bool(req.focus),
                        JValue::Bool(req.reset),
                        JValue::Int(0),
                        JValue::Object(&ji),
                        JValue::Object(&jh),
                        JValue::Int(r.x.round() as i32),
                        JValue::Int(r.y.round() as i32),
                        JValue::Int(r.w.round() as i32),
                        JValue::Int(r.h.round() as i32),
                        JValue::Int(req.text_ink as i32),
                        JValue::Int(req.hint_ink as i32),
                    ],
                )?;
            }
            Field::Search => {
                env.call_method(obj, jni_str!("onSetSearchInk"), jni_sig!("(II)V"), &[JValue::Int(req.text_ink as i32), JValue::Int(req.hint_ink as i32)])?;
                env.call_method(
                    obj,
                    jni_str!("onShowInlineSearch"),
                    jni_sig!("(ZZLjava/lang/String;Ljava/lang/String;IIII)V"),
                    &[
                        JValue::Bool(req.show),
                        JValue::Bool(req.focus),
                        JValue::Object(&ji),
                        JValue::Object(&jh),
                        JValue::Int(r.y.round() as i32),
                        JValue::Int(r.h.round() as i32),
                        JValue::Int(r.x.round() as i32),
                        JValue::Int((screen_w - (r.x + r.w)).round() as i32),
                    ],
                )?;
            }
        }
        Ok(())
    });
}

/// The status and navigation bar icons follow the page: dark icons on a light page.
fn set_system_bars(activity: &Global<JObject<'static>>, page_dark: bool) {
    let Some(vm) = JVM.get() else { return };
    let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        env.call_method(activity.as_obj(), jni_str!("onSetSystemBars"), jni_sig!("(Z)V"), &[JValue::Bool(page_dark)])?;
        Ok(())
    });
}

fn run(rx: Receiver<Msg>) {
    let mut app: Option<DemoApp> = None;
    let mut activity: Option<Global<JObject<'static>>> = None;
    let mut gfx: Option<GlSurface> = None;
    let mut renderer: Option<Renderer> = None;
    let mut batch = Batch::new();
    let mut hz = 0f32;
    let mut asked_hz = -1f32;
    let (mut frames, mut logged, mut last_log) = (0u64, 0u64, Instant::now() - Duration::from_secs(10));
    // The system's light/dark and Reduce motion can arrive before the app exists.
    let (mut sys_dark, mut sys_reduce) = (true, false);
    while let Ok(first) = rx.recv() {
        let mut msgs = vec![first];
        msgs.extend(rx.try_iter());
        for msg in msgs {
            match msg {
                Msg::Init { activity: a, density } => {
                    let mut x = DemoApp::new(density);
                    x.set_native_text(true);
                    x.set_system(sys_dark, sys_reduce);
                    app = Some(x);
                    activity = Some(a);
                }
                Msg::SurfaceReady(ptr) => {
                    let ptr = ptr as *mut ANativeWindow;
                    asked_hz = -1.0;
                    let res = unsafe {
                        match gfx.as_mut() {
                            Some(g) => g.resume(ptr),
                            None => GlSurface::new(ptr).map(|g| gfx = Some(g)),
                        }
                    };
                    if let Err(e) = res {
                        log::error!("GlSurface error: {e}");
                    }
                    if let Some(g) = gfx.as_ref().filter(|g| g.has_surface()) {
                        let (w, h) = g.size();
                        if let Some(a) = app.as_mut() {
                            a.resize(w.max(1) as f32, h.max(1) as f32);
                        }
                        if renderer.is_none() {
                            let mut r = Renderer::new(g.gl(), RendererConfig::LAUNCHER);
                            r.load_fonts();
                            renderer = Some(r);
                        }
                    }
                    unsafe { ndk_sys::ANativeWindow_release(ptr) };
                }
                Msg::SurfaceDestroyed => {
                    if let Some(g) = gfx.as_mut() {
                        g.suspend();
                    }
                }
                Msg::DisplayRate(h) => {
                    hz = h;
                    asked_hz = -1.0;
                    if let Some(a) = app.as_mut() {
                        a.set_display_rate(h);
                    }
                }
                Msg::SystemLook(dark) => {
                    sys_dark = dark;
                    if let Some(a) = app.as_mut() {
                        a.set_system(sys_dark, sys_reduce);
                    }
                }
                Msg::ReduceMotion(on) => {
                    sys_reduce = on;
                    if let Some(a) = app.as_mut() {
                        a.set_system(sys_dark, sys_reduce);
                    }
                }
                other => {
                    let Some(a) = app.as_mut() else { continue };
                    match other {
                        Msg::Insets { top, bottom } => a.set_insets(top, bottom),
                        Msg::GestureInsets { left, right } => a.set_gesture_insets(left, right),
                        Msg::Touch { kind, x, y } => {
                            let k = match kind {
                                0 | 4 => TouchKind::Down,
                                1 => TouchKind::Move,
                                _ => TouchKind::Cancel,
                            };
                            a.touch(k, x, y);
                        }
                        Msg::TouchUp { x, y } => a.touch(TouchKind::Up, x, y),
                        Msg::Back => {
                            a.back();
                        }
                        Msg::Keyboard(h) => a.set_keyboard(h),
                        Msg::PromptText(t) => a.text_changed(Field::Dialog, &t),
                        Msg::PromptDone => a.text_done(Field::Dialog),
                        Msg::SearchChanged(t) => a.text_changed(Field::Search, &t),
                        Msg::SearchSubmit(t) => {
                            a.text_changed(Field::Search, &t);
                            a.text_done(Field::Search);
                        }
                        Msg::Vsync(ns) => {
                            a.step_frame(ns);
                            if a.take_draw() {
                                if let (Some(g), Some(r)) = (gfx.as_ref().filter(|g| g.has_surface()), renderer.as_mut()) {
                                    if asked_hz != hz {
                                        asked_hz = hz;
                                        g.set_frame_rate_with(hz, 0);
                                    }
                                    a.draw(g.gl(), r, &mut batch);
                                    let _ = g.swap();
                                    // Letters still being made: one more frame.
                                    if r.wants_redraw() {
                                        a.ask_redraw();
                                    }
                                    frames += 1;
                                    if frames != logged && last_log.elapsed() >= Duration::from_secs(5) {
                                        log::info!("frames: {frames}");
                                        logged = frames;
                                        last_log = Instant::now();
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let (Some(a), Some(act)) = (app.as_mut(), activity.as_ref()) else { continue };
        let w = gfx.as_ref().map_or(a.screen().w, |g| g.size().0 as f32);
        while let Some(req) = a.take_field_request() {
            show_field(act, w, &req);
        }
        if let Some(dark) = a.take_system_bars() {
            set_system_bars(act, dark);
        }
        let want = a.needs_frame();
        WANT_VSYNC.store(want, Ordering::Relaxed);
        if want && !CHAIN.swap(true, Ordering::Relaxed) {
            request_vsync(act);
        }
    }
}

// --- JNI exports ---

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeInit(mut env: EnvUnowned<'_>, _cls: JClass<'_>, activity: JObject<'_>, density: jfloat) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag(TAG));
    let _ = env.with_env(|env| -> jni::errors::Result<()> {
        let vm = env.get_java_vm()?;
        let _ = JVM.set(vm);
        let global = env.new_global_ref(&activity)?;
        if TX.get().is_none() {
            let (tx, rx) = channel();
            let _ = TX.set(tx);
            std::thread::Builder::new().name("hologlass-gl".into()).spawn(move || run(rx)).expect("spawn the drawing thread");
        }
        send(Msg::Init { activity: global, density: density.max(1.0) });
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeSurfaceReady(mut env: EnvUnowned<'_>, _cls: JClass<'_>, surface: JObject<'_>) {
    let _ = env.with_env(|env| -> jni::errors::Result<()> {
        let win = unsafe { ndk_sys::ANativeWindow_fromSurface(env.get_raw().cast(), surface.as_raw().cast()) };
        if !win.is_null() {
            send(Msg::SurfaceReady(win as usize));
        }
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeSurfaceDestroyed(_env: EnvUnowned<'_>, _cls: JClass<'_>) {
    send(Msg::SurfaceDestroyed);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeInsets(_env: EnvUnowned<'_>, _cls: JClass<'_>, top: jint, bottom: jint) {
    send(Msg::Insets { top: top.max(0) as f32, bottom: bottom.max(0) as f32 });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeGestureInsets(_env: EnvUnowned<'_>, _cls: JClass<'_>, left: jint, right: jint) {
    send(Msg::GestureInsets { left: left.max(0) as f32, right: right.max(0) as f32 });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeDisplayRate(_env: EnvUnowned<'_>, _cls: JClass<'_>, hz: jfloat) {
    log::info!("display: fastest mode at this size runs {hz} Hz");
    send(Msg::DisplayRate(hz.max(0.0)));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeVsync(_env: EnvUnowned<'_>, _cls: JClass<'_>, frame_time_ns: jlong) -> jboolean {
    let want = WANT_VSYNC.load(Ordering::Relaxed);
    // If the answer is yes the activity posts the next callback itself.
    CHAIN.store(want, Ordering::Relaxed);
    send(Msg::Vsync(frame_time_ns));
    want
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeTouch(_env: EnvUnowned<'_>, _cls: JClass<'_>, kind: jint, x: jfloat, y: jfloat) {
    send(Msg::Touch { kind, x, y });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeTouchUp(_env: EnvUnowned<'_>, _cls: JClass<'_>, x: jfloat, y: jfloat) {
    send(Msg::TouchUp { x, y });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeBack(_env: EnvUnowned<'_>, _cls: JClass<'_>) {
    send(Msg::Back);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeSetSystemLook(_env: EnvUnowned<'_>, _cls: JClass<'_>, dark: jboolean) {
    send(Msg::SystemLook(dark));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeSetReduceMotion(_env: EnvUnowned<'_>, _cls: JClass<'_>, on: jboolean) {
    send(Msg::ReduceMotion(on));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeKeyboard(_env: EnvUnowned<'_>, _cls: JClass<'_>, height: jint) {
    send(Msg::Keyboard(height.max(0) as f32));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativePromptText(mut env: EnvUnowned<'_>, _cls: JClass<'_>, text: JString<'_>) {
    let _ = env.with_env(|_env| -> jni::errors::Result<()> {
        send(Msg::PromptText(text.to_string()));
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativePromptDone(_env: EnvUnowned<'_>, _cls: JClass<'_>) {
    send(Msg::PromptDone);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeInlineSearchChanged(mut env: EnvUnowned<'_>, _cls: JClass<'_>, text: JString<'_>) {
    let _ = env.with_env(|_env| -> jni::errors::Result<()> {
        send(Msg::SearchChanged(text.to_string()));
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_hologlass_demo_MainActivity_nativeInlineSearchSubmit(mut env: EnvUnowned<'_>, _cls: JClass<'_>, text: JString<'_>) {
    let _ = env.with_env(|_env| -> jni::errors::Result<()> {
        send(Msg::SearchSubmit(text.to_string()));
        Ok(())
    });
}
