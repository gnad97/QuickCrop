//! Window placement, image conversion and preferences for Windows and X11.
use super::{Frame, cursor, monitors};
use egui_winit::winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    window::{Window, WindowLevel},
};
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Monitor {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

#[cfg(any(target_os = "linux", test))]
impl Monitor {
    fn contains(self, (x, y): (i32, i32)) -> bool {
        x >= self.x
            && y >= self.y
            && x - self.x < self.width as i32
            && y - self.y < self.height as i32
    }
}

pub fn displays() -> Vec<u32> {
    // A portal provides one composite image, independent of physical outputs.
    if super::is_wayland() {
        return vec![0];
    }
    monitors().into_iter().map(|m| m.id).collect()
}

fn monitor(id: u32) -> Option<Monitor> {
    monitors().into_iter().find(|m| m.id == id)
}

pub fn display_pixels(id: u32) -> Option<[u32; 2]> {
    monitor(id).map(|m| [m.width, m.height])
}

pub fn main_display() -> Option<u32> {
    let all = monitors();
    all.iter()
        .find(|m| m.primary)
        .or_else(|| all.first())
        .map(|m| m.id)
}

#[cfg(windows)]
pub fn display_under_cursor() -> Option<u32> {
    // This runs for every pointer move when dragging across displays.
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint},
    };
    let (x, y) = cursor()?;
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) };
    (!monitor.is_invalid()).then_some(monitor.0 as u32)
}

#[cfg(target_os = "linux")]
pub fn display_under_cursor() -> Option<u32> {
    if super::is_wayland() {
        return Some(0);
    }
    let p = cursor()?;
    monitors().into_iter().find(|m| m.contains(p)).map(|m| m.id)
}

// Resolve the monitor again at capture time so resolution changes cannot reuse old bounds.
pub struct Displays;
pub fn query_displays() -> Result<Displays, String> {
    if monitors().is_empty() {
        Err("No display available".into())
    } else {
        Ok(Displays)
    }
}

pub fn capture_display(_: &Displays, id: u32) -> Result<Frame, String> {
    let m = monitor(id).ok_or("Display disconnected")?;
    super::capture(m)
}

pub fn prepare_overlay(window: &Window) {
    #[cfg(windows)]
    super::win::disable_overlay_transitions(window);
    window.set_window_level(WindowLevel::AlwaysOnTop);
}

pub fn place_overlay(window: &Window, id: u32) {
    if let Some(m) = monitor(id) {
        window.set_outer_position(PhysicalPosition::new(m.x, m.y));
        let _ = window.request_inner_size(PhysicalSize::new(m.width, m.height));
        let _ = window.set_cursor_hittest(true);
    }
}

pub fn pointer_in(window: &Window) -> (f32, f32) {
    let Ok(origin) = window.inner_position() else {
        return (-1., -1.);
    };
    let Some((x, y)) = cursor() else {
        return (-1., -1.);
    };
    let scale = window.scale_factor() as f32;
    ((x - origin.x) as f32 / scale, (y - origin.y) as f32 / scale)
}

pub fn center_window(window: &Window) {
    if let Some(m) = display_under_cursor().and_then(monitor) {
        let size = window.outer_size();
        window.set_outer_position(PhysicalPosition::new(
            m.x + m.width.saturating_sub(size.width) as i32 / 2,
            m.y + m.height.saturating_sub(size.height) as i32 / 2,
        ));
    }
}

pub fn show_window(window: &Window) {
    window.set_visible(true);
    window.focus_window();
    #[cfg(target_os = "linux")]
    super::focus_overlay(window);
}
pub fn hide_window(window: &Window) {
    window.set_visible(false);
}
pub fn ignore_mouse(window: &Window) {
    let _ = window.set_cursor_hittest(false);
}
// Show only after the first rendered frame. No layered window is needed for a fade.
pub fn set_opacity(window: &Window, opacity: f32) {
    if opacity >= 1. {
        window.set_visible(true);
    } else if window.is_visible() != Some(false) {
        hide_window(window);
    }
}
pub fn has_capture_permission() -> bool {
    !super::is_wayland()
}
pub fn hide_app() {}
pub fn show_changes_now() {}
pub fn show_crosshair() {}
pub fn remove_surface_layers(_: &Window) {}
pub fn with_pool<T>(f: impl FnOnce() -> T) -> T {
    f()
}
pub fn release_free_memory() {}

pub type ClipboardImage = arboard::ImageData<'static>;
pub fn clipboard_image() -> Option<ClipboardImage> {
    arboard::Clipboard::new().ok()?.get_image().ok()
}

pub fn decode_image(data: ClipboardImage, max_side: usize) -> Option<Frame> {
    let (w, h) = (data.width, data.height);
    let count = w.checked_mul(h)?;
    if count == 0
        || count > 64 * 1024 * 1024
        || w.max(h) > max_side
        || data.bytes.len() != count * 4
    {
        return None;
    }
    let mut bgra = data.bytes.into_owned();
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        let alpha = u16::from(p[3]);
        if alpha != 255 {
            for c in &mut p[..3] {
                *c = 255 - (((255 - u16::from(*c)) * alpha + 127) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    Some(Frame {
        width: w as u32,
        height: h as u32,
        bgra,
    })
}

pub struct Preferences;
fn file(key: &str) -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("QuickCrop").join(key))
}
impl crate::settings::Store for Preferences {
    fn get(&self, key: &str) -> Option<String> {
        fs::read_to_string(file(key)?).ok()
    }
    fn set(&mut self, key: &str, value: Option<&str>) {
        let Some(path) = file(key) else { return };
        let result = match value {
            Some(value) => {
                fs::create_dir_all(path.parent().unwrap()).and_then(|_| fs::write(path, value))
            }
            None if path.exists() => fs::remove_file(path),
            None => Ok(()),
        };
        if let Err(e) = result {
            eprintln!("Saving {key}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_edges_are_exclusive() {
        let m = Monitor {
            id: 1,
            x: -1200,
            y: 20,
            width: 1200,
            height: 900,
            primary: false,
        };
        assert!(m.contains((-1200, 20)) && m.contains((-1, 919)));
        assert!(!m.contains((0, 20)) && !m.contains((-1, 920)));
    }
    #[test]
    fn rgba_clipboard_becomes_opaque_bgra() {
        let data = ClipboardImage {
            width: 2,
            height: 1,
            bytes: vec![1, 2, 3, 255, 4, 5, 6, 0].into(),
        };
        assert!(decode_image(data.clone(), 1).is_none());
        assert_eq!(
            decode_image(data, 2).unwrap().bgra,
            [3, 2, 1, 255, 255, 255, 255, 255]
        );
    }
}
