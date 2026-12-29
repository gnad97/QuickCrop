//! The settings window: its own egui context and surface, which exist only while it is open.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_wgpu::wgpu;
use egui_winit::winit::dpi::LogicalSize;
use egui_winit::winit::event::{ElementState, WindowEvent};
use egui_winit::winit::event_loop::ActiveEventLoop;
use egui_winit::winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use egui_winit::winit::window::{Window, WindowId};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};

use crate::gpu::{Gpu, Painter};
use crate::lang::t;
use crate::platform;
use crate::settings::{Settings, is_usable};
use crate::settings_ui::{Change, SIZE, SettingsUi};

pub struct SettingsWindow {
    // Declared first: the surface must go before the window it draws to.
    surface: wgpu::Surface<'static>,
    pub window: Arc<Window>,
    input: egui_winit::State,
    painter: Painter,
    size: [u32; 2],
    mods: ModifiersState,
    pub ui: SettingsUi,
    pub repaint_at: Option<Instant>,
}

/// What the app has to do after an event.
pub enum Outcome {
    Nothing,
    Redraw,
    Close,
    /// A shortcut was typed into the recorder; `None` removes it.
    Recorded(Option<HotKey>),
    StopRecording,
}

impl SettingsWindow {
    pub fn open(event_loop: &ActiveEventLoop, gpu: &Gpu) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title(title())
            .with_inner_size(LogicalSize::new(SIZE.x, SIZE.y))
            .with_resizable(false)
            .with_visible(false);
        let window = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())?;
        let window = Arc::new(window);
        let size = window.inner_size().into();
        let surface = gpu.surface(window.clone(), size)?;
        let painter = gpu.painter();
        let input = egui_winit::State::new(
            painter.ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.max_texture_side()),
        );
        platform::center_window(&window);
        Ok(Self {
            surface,
            window,
            input,
            painter,
            size,
            mods: ModifiersState::empty(),
            ui: SettingsUi::default(),
            repaint_at: Some(Instant::now()),
        })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Read what other apps may have changed meanwhile.
    pub fn refresh(&mut self) {
        self.ui.launch_at_login = platform::launches_at_login();
        self.ui.can_capture = platform::has_capture_permission();
        self.window.set_title(title());
        self.window.request_redraw();
    }

    pub fn on_event(&mut self, event: &WindowEvent) -> Outcome {
        match event {
            WindowEvent::CloseRequested => return Outcome::Close,
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::Focused(true) => self.refresh(),
            // Nothing is drawn while covered, so catch up afterwards.
            WindowEvent::Occluded(false) => return Outcome::Redraw,
            WindowEvent::Focused(false) if self.ui.recording.is_some() => {
                return Outcome::StopRecording;
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if self.ui.recording.is_some() {
                        return self.record(code);
                    }
                    let close = code == KeyCode::KeyW && self.mods == ModifiersState::SUPER;
                    if close || code == KeyCode::Escape {
                        return Outcome::Close;
                    }
                }
            }
            _ => {}
        }
        if self.input.on_window_event(&self.window, event).repaint {
            Outcome::Redraw
        } else {
            Outcome::Nothing
        }
    }

    fn record(&mut self, code: KeyCode) -> Outcome {
        match read_key(self.mods, code) {
            Key::Ignored => Outcome::Nothing,
            Key::Cancel => Outcome::StopRecording,
            Key::Remove => Outcome::Recorded(None),
            Key::Shortcut(key) => Outcome::Recorded(Some(key)),
            Key::NeedsModifier => {
                #[cfg(not(target_os = "macos"))]
                let text = t(
                    "Phím tắt cần có Ctrl, Alt hoặc Super.",
                    "A shortcut needs Ctrl, Alt or Super.",
                );
                #[cfg(target_os = "macos")]
                let text = t(
                    "Phím tắt cần có ⌘, ⌃ hoặc ⌥.",
                    "A shortcut needs ⌘, ⌃ or ⌥.",
                );
                self.ui.error = Some(text.into());
                Outcome::Redraw
            }
        }
    }

    pub fn draw(&mut self, gpu: &Gpu, settings: &Settings) -> Result<Option<Change>, String> {
        let size: [u32; 2] = self.window.inner_size().into();
        if size != self.size {
            self.size = size;
            gpu.configure(&self.surface, size)?;
        }
        let Some(frame) = gpu.frame(&self.surface, size)? else {
            return Ok(None);
        };
        let input = self.input.take_egui_input(&self.window);
        let mut change = None;
        let ctx = self.painter.ctx.clone();
        let output = ctx.run_ui(input, |ui| {
            change = self.ui.ui(ui, settings).or(change.take())
        });
        self.input
            .handle_platform_output(&self.window, output.platform_output.clone());
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.repaint_at = Instant::now().checked_add(delay);
        gpu.present(&mut self.painter, frame, output, size);
        Ok(change)
    }
}

fn title() -> &'static str {
    t("Cài đặt QuickCrop", "QuickCrop Settings")
}

/// What a key press means to the shortcut recorder.
#[derive(Debug, PartialEq)]
enum Key {
    Ignored,
    Cancel,
    Remove,
    NeedsModifier,
    Shortcut(HotKey),
}

/// Physical keys are used so that input methods and Shift cannot change the result.
fn read_key(held: ModifiersState, code: KeyCode) -> Key {
    match code {
        KeyCode::Escape if held.is_empty() => return Key::Cancel,
        KeyCode::Backspace | KeyCode::Delete if held.is_empty() => return Key::Remove,
        _ => {}
    }
    // Modifier keys on their own are not shortcuts: wait for the key that goes with them.
    let name = format!("{code:?}");
    let modifiers = ["Shift", "Control", "Alt", "Super", "Meta", "CapsLock", "Fn"];
    if modifiers.iter().any(|m| name.starts_with(m)) {
        return Key::Ignored;
    }
    // Both crates name keys after the same web standard.
    let Ok(code) = name.parse::<Code>() else {
        return Key::Ignored;
    };
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::SHIFT, held.shift_key());
    mods.set(Modifiers::CONTROL, held.control_key());
    mods.set(Modifiers::ALT, held.alt_key());
    mods.set(Modifiers::META, held.super_key());
    if is_usable(mods, code) {
        Key::Shortcut(HotKey::new(Some(mods), code))
    } else {
        Key::NeedsModifier
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::shortcut_label;

    #[test]
    fn key_presses_become_shortcuts() {
        let none = ModifiersState::empty();
        let (shift, cmd) = (ModifiersState::SHIFT, ModifiersState::SUPER);
        assert_eq!(read_key(none, KeyCode::Escape), Key::Cancel);
        assert_eq!(read_key(none, KeyCode::Backspace), Key::Remove);
        assert_eq!(read_key(cmd, KeyCode::SuperLeft), Key::Ignored);
        assert_eq!(read_key(shift, KeyCode::ShiftRight), Key::Ignored);
        assert_eq!(read_key(shift, KeyCode::KeyA), Key::NeedsModifier);
        for (held, code, want) in [
            (shift | cmd, KeyCode::Digit4, "⇧⌘4"),
            (ModifiersState::ALT, KeyCode::KeyS, "⌥S"),
            (none, KeyCode::F5, "F5"),
            (none, KeyCode::PrintScreen, "PrtSc"),
            (shift, KeyCode::PrintScreen, "⇧PrtSc"),
            (cmd, KeyCode::Escape, "⌘Escape"),
            (ModifiersState::CONTROL, KeyCode::BracketRight, "⌃]"),
            (cmd, KeyCode::ArrowUp, "⌘↑"),
        ] {
            let Key::Shortcut(key) = read_key(held, code) else {
                panic!("{code:?} was not accepted");
            };
            let want = if cfg!(target_os = "macos") {
                want.to_string()
            } else {
                want.replace('⇧', "Shift+")
                    .replace('⌘', "Super+")
                    .replace('⌥', "Alt+")
                    .replace('⌃', "Ctrl+")
            };
            assert_eq!(shortcut_label(key), want);
            // It must also survive being stored as text.
            assert_eq!(key.to_string().parse::<HotKey>().unwrap(), key);
        }
    }
}
