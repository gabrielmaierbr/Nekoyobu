//! Display rendering results on windows.
#[cfg(windows)]
pub mod card;
pub mod compositor;

pub use compositor::Compositor;
pub use wgpu::Surface;
