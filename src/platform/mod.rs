//! Everything that differs per operating system lives behind this module.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(any(target_os = "linux", windows))]
mod desktop;
#[cfg(any(target_os = "linux", windows))]
pub use desktop::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
pub use win::*;

/// A captured display: tightly packed BGRA8 pixels in sRGB.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[cfg(not(target_os = "linux"))]
pub fn is_wayland() -> bool {
    false
}
