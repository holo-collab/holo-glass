//! The Holo Glass demo: one app that shows every piece of the kit on seven screens. The code
//! that decides what is drawn and what a touch does is in `app` and `screens` and has no Android
//! in it; `jni_host` is the phone's shell around it.

pub mod app;
pub mod screens;
#[cfg(target_os = "android")]
mod jni_host;
#[cfg(test)]
mod shots;
#[cfg(test)]
mod tests;
