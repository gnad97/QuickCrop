//! Everything that differs per operating system lives behind this module.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(not(target_os = "macos"))]
compile_error!("QuickCrop currently only has a macOS backend; Windows and Linux are planned.");

/// A captured display: tightly packed BGRA8 pixels in sRGB.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}
