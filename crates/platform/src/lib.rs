//! Graphics for the Holo Glass kit (copied from Holo Manga): the renderer and fonts work
//! on any system with OpenGL ES 3 (or a translation of it); `gl_surface` is the phone's screen.

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod ct_raster;
pub mod fonts;
#[cfg(not(feature = "wgpu"))]
#[path = "gpu_gl.rs"]
pub mod gpu;
#[cfg(feature = "wgpu")]
#[path = "gpu_wgpu.rs"]
pub mod gpu;
pub use gpu::Gl;
#[cfg(target_os = "android")]
pub mod gl_surface;
pub mod render;
pub mod tier;
pub use tier::{AutoTierGuard, GlassTier, classify_gpu};
