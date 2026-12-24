//! Graphics for the Holo Glass kit (copied from Holo Manga): the renderer and fonts work
//! on any system with OpenGL ES 3 (or a translation of it); `gl_surface` is the phone's screen.

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod ct_raster;
pub mod fonts;
mod outline;
#[cfg(not(feature = "wgpu"))]
#[path = "gpu_gl.rs"]
pub mod gpu;
#[cfg(all(feature = "wgpu", not(feature = "gl-fallback")))]
#[path = "gpu_wgpu.rs"]
pub mod gpu;
#[cfg(all(feature = "wgpu", feature = "gl-fallback"))]
pub mod gpu_gl;
#[cfg(all(feature = "wgpu", feature = "gl-fallback"))]
pub mod gpu_wgpu;
#[cfg(all(feature = "wgpu", feature = "gl-fallback"))]
#[path = "gpu_hybrid.rs"]
pub mod gpu;
pub use gpu::Gl;
#[cfg(target_os = "android")]
pub mod gl_surface;
pub mod render;
pub mod tier;
pub use tier::{AutoTierGuard, GlassTier, classify_gpu};
