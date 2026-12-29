//! The overlay on one display. A capture opens one on every display at once, so
//! the selection can start on any of them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::pos2;
use egui_wgpu::wgpu;
use egui_winit::winit::event::WindowEvent;
use egui_winit::winit::event_loop::ActiveEventLoop;
use egui_winit::winit::window::{CursorIcon, Window};

use crate::gpu::{Gpu, Images, Painter, Prepared};
use crate::overlay::{Action, Carried, Overlay};
use crate::platform;
use crate::settings::Command;

/// A captured display, or an image to edit on that display.
pub struct Shot {
    pub display: u32,
    pub image: Prepared,
}

pub struct Pane {
    pub display: u32,
    /// Only exists while open: an idle one pins a full-screen buffer. Declared
    /// before the window because it has to go first.
    surface: Option<wgpu::Surface<'static>>,
    pub window: Arc<Window>,
    input: egui_winit::State,
    painter: Painter,
    session: Option<Session>,
    pub repaint_at: Option<Instant>,
}

/// Everything that exists only while the pane is open.
struct Session {
    overlay: Overlay,
    images: Images,
    size: [u32; 2],
    /// Whether the first frame has been drawn.
    drawn: bool,
}

impl Pane {
    pub fn new(event_loop: &ActiveEventLoop, gpu: &Gpu, display: u32) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title("QuickCrop")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false);
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes
                .with_skip_taskbar(true)
                .with_undecorated_shadow(false)
        };
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::x11::WindowAttributesExtX11;
            if platform::is_wayland() {
                attributes.with_fullscreen(Some(winit::window::Fullscreen::Borderless(None)))
            } else {
                attributes.with_override_redirect(true)
            }
        };
        let window = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())?;
        platform::prepare_overlay(&window);
        let painter = gpu.painter();
        let input = egui_winit::State::new(
            painter.ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            None,
            None,
            Some(gpu.max_texture_side()),
        );
        Ok(Self {
            display,
            surface: None,
            window: Arc::new(window),
            input,
            painter,
            session: None,
            repaint_at: None,
        })
    }

    /// Load an image and place the window, still invisible, over the display.
    pub fn open(&mut self, gpu: &mut Gpu, shot: Shot, command: Command) -> Result<(), String> {
        // The native window survives a capture. Clear the previous tool's cursor
        // before the window is ever visible, even if the mouse has not moved.
        if matches!(command, Command::Region | Command::Ocr) {
            self.window.set_cursor(CursorIcon::Crosshair);
        }
        platform::place_overlay(&self.window, self.display);
        let size = if platform::is_wayland() {
            self.window.inner_size().into()
        } else {
            platform::display_pixels(self.display).ok_or("display not found")?
        };
        self.surface = Some(gpu.surface(self.window.clone(), size)?);
        let images = gpu.upload(&mut self.painter, &shot.image);
        let mut overlay = Overlay::new(images.screen.0, images.screen.1, images.size);
        #[cfg(target_os = "linux")]
        if platform::is_wayland() {
            overlay.fit_portal_image();
        }
        match command {
            Command::Region => {}
            Command::Screen => overlay.edit_everything(),
            Command::Ocr => overlay.ocr_only = true,
            Command::Clipboard => overlay.edit_framed(),
        }
        // The window may have moved to a display with another scale, and no mouse
        // event has reached it yet.
        let scale = self.window.scale_factor() as f32;
        let (x, y) = platform::pointer_in(&self.window);
        let input = self.input.egui_input_mut();
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(scale);
        input.events.clear();
        // Seed egui-winit as well as egui. Without a native pointer position
        // egui-winit skips applying the first frame's cursor to the window.
        let _ = self.input.on_window_event(
            &self.window,
            &WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::LogicalPosition::new(x, y).to_physical(scale as f64),
            },
        );
        // The pane is reused. Cmd+C / Cmd+S can close it before winit delivers
        // the modifier release, and hidden panes do not receive input.
        let _ = self.input.on_window_event(
            &self.window,
            &WindowEvent::ModifiersChanged(Default::default()),
        );
        self.session = Some(Session {
            overlay,
            images,
            size,
            drawn: false,
        });
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }

    /// Open, but nothing has been selected or is being dragged yet.
    pub fn is_waiting(&self) -> bool {
        let waiting = |o: &Overlay| !o.is_editing() && !o.is_dragging() && !o.is_parked();
        self.session.as_ref().is_some_and(|s| waiting(&s.overlay))
    }

    pub fn is_editing(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.overlay.is_editing())
    }

    /// Another display got the selection. Stay around, in case it is moved here.
    pub fn park(&mut self) {
        if let Some(session) = &mut self.session
            && !session.overlay.is_parked()
        {
            session.overlay.park();
            self.window.set_cursor(CursorIcon::Default);
            self.window.request_redraw();
        }
    }

    pub fn is_parked(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.overlay.is_parked())
    }

    pub fn is_moving_selection(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.overlay.is_moving_selection())
    }

    /// The overlay, the pointer in points, and the image pixels per point.
    fn at_pointer(&mut self) -> Option<(&mut Overlay, egui::Pos2, f32)> {
        let session = self.session.as_mut()?;
        let (x, y) = platform::pointer_in(&self.window);
        let width = session.size[0] as f32 / self.window.scale_factor() as f32;
        Some((
            &mut session.overlay,
            pos2(x, y),
            session.images.size.x / width,
        ))
    }

    pub fn give_selection(&mut self) -> Option<Carried> {
        self.window.request_redraw();
        let (overlay, _, px) = self.at_pointer()?;
        overlay.give_selection(px)
    }

    pub fn take_selection(&mut self, carried: Carried) {
        if let Some((overlay, pointer, px)) = self.at_pointer() {
            overlay.take_selection(carried, pointer, px);
        }
        self.window.request_redraw();
    }

    /// Follow the pointer with a selection picked up on another display.
    pub fn carry(&mut self) {
        if let Some((overlay, pointer, px)) = self.at_pointer() {
            overlay.carry_to(pointer, px);
        }
        self.window.request_redraw();
    }

    pub fn drop_carried(&mut self) {
        if let Some((overlay, _, px)) = self.at_pointer() {
            overlay.drop_carried(px);
        }
        self.window.request_redraw();
    }

    /// Whether the window has something to show.
    pub fn is_drawn(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.drawn)
    }

    /// Give this display the keyboard and the selection cursor.
    pub fn take_focus(&self) {
        // A tray command can open the editor while the app is still hidden.
        // Explicitly unhide it before asking for the keyboard.
        if self.is_editing() || cfg!(target_os = "linux") {
            platform::show_window(&self.window);
        } else {
            self.window.focus_window();
        }
        if self.is_waiting() {
            self.window.set_cursor(CursorIcon::Crosshair);
            platform::show_crosshair();
        }
    }

    pub fn on_event(&mut self, event: &WindowEvent) {
        if self.is_waiting()
            && matches!(
                event,
                WindowEvent::CursorEntered { .. } | WindowEvent::Focused(true)
            )
        {
            self.window.set_cursor(CursorIcon::Crosshair);
            platform::show_crosshair();
        }
        let repaint = self.input.on_window_event(&self.window, event).repaint;
        // Nothing follows the pointer until the drag starts: the system draws the cursor.
        let moved = matches!(event, WindowEvent::CursorMoved { .. });
        if repaint && !(moved && self.is_waiting()) {
            self.window.request_redraw();
        }
    }

    pub fn draw(&mut self, gpu: &Gpu) -> Result<Option<Action>, String> {
        let (Some(session), Some(surface)) = (&mut self.session, &self.surface) else {
            return Ok(None);
        };
        if platform::is_wayland() {
            let size: [u32; 2] = self.window.inner_size().into();
            if size.contains(&0) {
                return Ok(None);
            }
            if size != session.size {
                gpu.configure(surface, size)?;
                session.size = size;
            }
        }
        // Getting a frame waits for the display. While dragging, do that before
        // looking at the pointer, to draw it where it is now. Otherwise do it last,
        // so that keys and clicks take effect at once.
        let mut frame = None;
        if session.overlay.is_dragging() {
            frame = gpu.frame(surface, session.size)?;
            if frame.is_none() {
                self.repaint_at = Some(Instant::now() + Duration::from_millis(4));
                return Ok(None);
            }
            let events = &mut self.input.egui_input_mut().events;
            let is_button = |e: &egui::Event| matches!(e, egui::Event::PointerButton { .. });
            if !platform::is_wayland() && !events.iter().any(is_button) {
                let (x, y) = platform::pointer_in(&self.window);
                events.push(egui::Event::PointerMoved(pos2(x, y)));
            }
        }
        let input = self.input.take_egui_input(&self.window);
        let overlay = &mut session.overlay;
        let ctx = self.painter.ctx.clone();
        let (output, action) = overlay.run(&ctx, input);
        self.input
            .handle_platform_output(&self.window, output.platform_output.clone());
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.repaint_at = Instant::now().checked_add(delay);
        if action.is_some() {
            gpu.skip(&mut self.painter, output);
            return Ok(action);
        }
        // One asynchronous read per settled crop for both HEX and ruler.
        if let Some((crop, tx)) = overlay.request_pixels() {
            let pending = gpu.read_crop(&session.images, crop);
            std::thread::spawn(move || {
                let _ = tx.send(pending.and_then(crate::gpu::Readback::read));
            });
            self.repaint_at = Some(Instant::now() + Duration::from_millis(5));
        }
        if frame.is_none() {
            frame = gpu.frame(surface, session.size)?;
        }
        if let Some(frame) = frame {
            gpu.present(&mut self.painter, frame, output, session.size);
            session.drawn = true;
        } else {
            gpu.skip(&mut self.painter, output);
            self.repaint_at = Some(Instant::now() + Duration::from_millis(4));
        }
        Ok(action)
    }

    /// The selected part as an image, if the action needs one.
    pub fn export(
        &self,
        gpu: &mut Gpu,
        action: Action,
    ) -> Option<Result<crate::gpu::Readback, String>> {
        let session = self.session.as_ref()?;
        let crop = session.overlay.selection?;
        match action {
            Action::Cancel | Action::CopyHex(_) => None,
            // Annotations would only get in the way of recognizing text.
            Action::Ocr => Some(gpu.submit_export(&session.images, crop, &[])),
            Action::Copy | Action::Save => {
                Some(gpu.submit_export(&session.images, crop, &session.overlay.doc.shapes))
            }
        }
    }

    /// Take the window off the display and free everything it showed.
    pub fn close(&mut self, gpu: &mut Gpu) {
        platform::hide_window(&self.window);
        self.repaint_at = None;
        self.surface = None;
        platform::remove_surface_layers(&self.window);
        if let Some(session) = self.session.take() {
            gpu.release(&mut self.painter, session.images);
        }
    }
}
