//! Event loop: tray, hotkeys, and the lifecycle of the overlay window.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui_winit::winit::application::ApplicationHandler;
use egui_winit::winit::event::{ElementState, MouseButton, StartCause, WindowEvent};
use egui_winit::winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use egui_winit::winit::window::WindowId;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::gpu::{Gpu, Prepared};
use crate::lang::{self, t};
use crate::overlay::Action;
use crate::pane::{Pane, Shot};
use crate::platform::{self, Preferences};
use crate::settings::{Command, Refusal, Settings, shortcut_label};
use crate::settings_ui::Change;
use crate::settings_window::{Outcome, SettingsWindow};
use crate::tray_icons::{self, Animation, TrayImage};
use crate::{output, warmup};

enum Event {
    Run(Command),
    /// A global shortcut was pressed, by id.
    Hotkey(u32),
    Captured {
        /// One for every display taking part.
        shots: Result<Vec<Shot>, String>,
        command: Command,
        started: Instant,
    },
    Finished(Done),
    /// The clipboard held something that is not a readable image.
    NoImage,
    OpenFolder,
    OpenSettings,
    FolderChosen(PathBuf),
    Quit,
}

/// How a capture ended, shown briefly in the menu bar.
enum Done {
    Copied,
    Saved,
    NoText,
    /// Something the user has to read.
    Message(String),
}

/// How long the overlay takes to disappear.
const FADE: Duration = Duration::from_millis(130);

struct Job {
    displays: Vec<u32>,
    command: Command,
    started: Instant,
}

pub struct App {
    proxy: EventLoopProxy<Event>,
    jobs: mpsc::Sender<Job>,
    gpu: Gpu,
    /// One per display, kept ready for the next capture.
    panes: Vec<Pane>,
    /// While a selection is dragged across displays: the pane whose window gets the
    /// mouse events, and the pane now showing the selection.
    carrying: Option<(usize, usize)>,
    /// When the open capture was asked for, until its panes are visible.
    reveal: Option<Instant>,
    /// The overlays are fading out since then; nothing else uses them any more.
    fading_since: Option<Instant>,
    /// Who had the keyboard before the capture.
    previous_app: Option<platform::UserApp>,
    /// Check once more that the overlay got the keyboard.
    refocus_at: Option<Instant>,
    /// True while OCR models are still being prepared in the background.
    ocr_warming: Arc<AtomicBool>,
    capturing: bool,
    asked_permission: bool,
    notice_until: Option<Instant>,
    tray: Option<TrayIcon>,
    tray_image: Option<Animation>,
    tray_frame_at: Option<Instant>,
    hotkeys: Option<GlobalHotKeyManager>,
    /// The shortcuts currently registered with the system.
    registered: Vec<HotKey>,
    settings: Settings,
    settings_window: Option<SettingsWindow>,
    /// `--bench`: number of captures still to run, each closing itself after a moment.
    bench: u32,
    /// Open the settings once the captures are done.
    settings_after_bench: bool,
    bench_close: Option<Instant>,
}

pub fn run(bench: u32, open_settings: bool) -> Result<(), String> {
    let settings = Settings::load(&Preferences);
    lang::set(settings.lang);
    let mut builder = EventLoop::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use egui_winit::winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
        builder.with_default_menu(false);
    }
    let event_loop: EventLoop<Event> = builder.build().map_err(|e| e.to_string())?;
    let proxy = event_loop.create_proxy();
    let (jobs, queue) = mpsc::channel();
    std::thread::spawn({
        let proxy = proxy.clone();
        move || capture_worker(queue, proxy)
    });
    let mut app = App {
        proxy,
        jobs,
        gpu: Gpu::new()?,
        panes: Vec::new(),
        carrying: None,
        reveal: None,
        fading_since: None,
        previous_app: None,
        refocus_at: None,
        ocr_warming: warmup::start(),
        capturing: false,
        asked_permission: false,
        notice_until: None,
        tray: None,
        tray_image: None,
        tray_frame_at: None,
        hotkeys: None,
        registered: Vec::new(),
        settings,
        settings_window: None,
        bench,
        settings_after_bench: open_settings,
        bench_close: None,
    };
    if open_settings && bench == 0 {
        let _ = app.proxy.send_event(Event::OpenSettings);
    }
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

fn capture_worker(jobs: mpsc::Receiver<Job>, proxy: EventLoopProxy<Event>) {
    let mut known = None;
    if platform::has_capture_permission() {
        // The first capture of a process is several times slower; get it out of the way.
        platform::with_pool(|| {
            known = platform::query_displays().ok();
            if let (Some(d), Some(id)) = (&known, platform::main_display()) {
                let _ = platform::capture_display(d, id);
            }
        });
        platform::release_free_memory();
    }
    for Job {
        displays,
        command,
        started,
    } in jobs
    {
        // Without a pool, Objective-C temporaries would pile up on this thread.
        let shots = platform::with_pool(|| take_shots(&mut known, &displays));
        if proxy
            .send_event(Event::Captured {
                shots,
                command,
                started,
            })
            .is_err()
        {
            return;
        }
    }
}

/// Capture several displays at the same moment.
fn take_shots(known: &mut Option<platform::Displays>, ids: &[u32]) -> Result<Vec<Shot>, String> {
    let capture_all = |known: &platform::Displays| -> Result<Vec<Shot>, String> {
        let capture = |display: u32| {
            platform::with_pool(|| {
                let frame = platform::capture_display(known, display)?;
                let width = frame.width;
                let image = Prepared::new(frame, width);
                Ok(Shot { display, image })
            })
        };
        std::thread::scope(|scope| {
            let running: Vec<_> = ids.iter().map(|id| scope.spawn(|| capture(*id))).collect();
            let finish = |r: std::thread::ScopedJoinHandle<'_, _>| {
                r.join().unwrap_or_else(|_| Err("capture crashed".into()))
            };
            running.into_iter().map(finish).collect()
        })
    };
    if let Some(shots) = known.as_ref().and_then(|k| capture_all(k).ok()) {
        return Ok(shots);
    }
    // Displays may have been plugged or unplugged since the last query.
    capture_all(known.insert(platform::query_displays()?))
}

impl App {
    fn setup(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        for display in platform::displays() {
            self.panes.push(Pane::new(event_loop, &self.gpu, display)?);
        }
        self.hotkeys = Some(GlobalHotKeyManager::new().map_err(|e| e.to_string())?);
        let proxy = self.proxy.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state() == HotKeyState::Pressed {
                let _ = proxy.send_event(Event::Hotkey(e.id()));
            }
        }));

        let proxy = self.proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let id = e.id().as_ref();
            let command = Command::ALL.into_iter().find(|c| c.id() == id);
            let event = match (command, id) {
                (Some(command), _) => Event::Run(command),
                (None, "folder") => Event::OpenFolder,
                (None, "settings") => Event::OpenSettings,
                _ => Event::Quit,
            };
            let _ = proxy.send_event(event);
        })));
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(self.menu()?))
            .with_tooltip("QuickCrop")
            .with_icon_templated(tray_icon(TrayImage::Idle.rgba())?);
        self.tray = Some(tray.build().map_err(|e| e.to_string())?);
        if let Some((command, _)) = self.register_hotkeys().first() {
            let text = t(
                "Phím tắt đang bị app khác dùng",
                "Shortcut used by another app",
            );
            self.notice(format!("{text}: {}", command.label()));
        }
        Ok(())
    }

    /// The tray menu in the current language, with the current shortcuts.
    fn menu(&self) -> Result<Menu, String> {
        let menu = Menu::new();
        let add = |id: &str, label: &str| {
            menu.append(&MenuItem::with_id(id, label, true, None))
                .map_err(|e| e.to_string())
        };
        let separate = || {
            menu.append(&PredefinedMenuItem::separator())
                .map_err(|e| e.to_string())
        };
        for command in Command::ALL {
            let key = self.settings.shortcut(command).map(shortcut_label);
            let label = format!("{}    {}", command.label(), key.unwrap_or_default());
            add(command.id(), label.trim_end())?;
        }
        separate()?;
        add("folder", t("Mở thư mục lưu ảnh", "Open save folder"))?;
        add("settings", t("Cài đặt…", "Settings…"))?;
        separate()?;
        add("quit", t("Thoát QuickCrop", "Quit QuickCrop"))?;
        Ok(menu)
    }

    /// Make the system's shortcuts match the settings. Returns the ones it refused.
    fn register_hotkeys(&mut self) -> Vec<(Command, String)> {
        self.release_hotkeys();
        let mut refused = Vec::new();
        let Some(manager) = &self.hotkeys else {
            return refused;
        };
        for command in Command::ALL {
            let Some(key) = self.settings.shortcut(command) else {
                continue;
            };
            match manager.register(key) {
                Ok(()) => self.registered.push(key),
                Err(e) => refused.push((command, e.to_string())),
            }
        }
        refused
    }

    fn release_hotkeys(&mut self) {
        if let Some(manager) = &self.hotkeys {
            for key in self.registered.drain(..) {
                let _ = manager.unregister(key);
            }
        }
    }

    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        self.end_fade();
        if self.is_open() {
            return;
        }
        if self.settings_window.is_none() {
            match SettingsWindow::open(event_loop, &self.gpu) {
                Ok(window) => self.settings_window = Some(window),
                Err(e) => return eprintln!("could not open settings: {e}"),
            }
        }
        if let Some(settings) = &mut self.settings_window {
            settings.refresh();
            platform::show_window(&settings.window);
        }
    }

    fn close_settings(&mut self) {
        self.stop_recording();
        self.settings_window = None;
        if !self.is_open() {
            platform::hide_app(); // Give the focus back to the previous app.
        }
        platform::release_free_memory();
    }

    fn stop_recording(&mut self) {
        let Some(window) = &mut self.settings_window else {
            return;
        };
        window.ui.error = None;
        window.window.request_redraw();
        if window.ui.recording.take().is_some() {
            self.register_hotkeys();
        }
    }

    /// Store changed settings and show them everywhere.
    fn apply_settings(&mut self) {
        self.settings.save(&mut Preferences);
        lang::set(self.settings.lang);
        if let (Some(tray), Ok(menu)) = (&self.tray, self.menu()) {
            tray.set_menu(Some(Box::new(menu)));
        }
        if let Some(window) = &mut self.settings_window {
            window.refresh();
        }
    }

    fn assign(&mut self, command: Command, key: Option<HotKey>) {
        let mut settings = self.settings.clone();
        let result = settings.try_assign(command, key, |wanted| {
            self.settings = wanted.clone();
            let refused = self.register_hotkeys();
            refused.into_iter().map(|(command, _)| command).collect()
        });
        self.settings = settings;
        let error = result.err().map(|refusal| match refusal {
            Refusal::UsedBy(other) => {
                let text = t("Phím này đang dùng cho", "Already used for");
                format!("{text}: {}", other.label())
            }
            Refusal::BySystem => t(
                "Không đặt được: phím này đang bị app khác dùng.",
                "Could not set it: another app is using this shortcut.",
            )
            .into(),
        });
        self.stop_recording();
        self.apply_settings();
        if let Some(window) = &mut self.settings_window {
            window.ui.error = error;
        }
    }

    fn change(&mut self, change: Change) {
        if !matches!(change, Change::Record(_)) {
            self.stop_recording();
        }
        match change {
            Change::Language(lang) => self.settings.lang = lang,
            Change::ResetFolder => self.settings.folder = None,
            Change::Clear(command) => return self.assign(command, None),
            Change::ResetShortcuts => {
                self.settings.reset_shortcuts();
                self.register_hotkeys();
            }
            Change::Record(command) => {
                // Otherwise pressing a current shortcut would run it.
                self.release_hotkeys();
                if let Some(window) = &mut self.settings_window {
                    window.ui.error = None;
                    window.ui.recording = Some(command);
                    window.window.request_redraw();
                }
                return;
            }
            Change::ChooseFolder => {
                if let Some(window) = &self.settings_window {
                    let proxy = self.proxy.clone();
                    let start = self.settings.save_folder();
                    platform::choose_folder(&window.window, &start, move |folder| {
                        let _ = proxy.send_event(Event::FolderChosen(folder));
                    });
                }
                return;
            }
            Change::LaunchAtLogin(on) => {
                let result = platform::set_launch_at_login(on);
                if let Some(window) = &mut self.settings_window {
                    window.refresh();
                    window.ui.error = result.err();
                }
                return;
            }
            Change::AllowCapture => {
                if !platform::request_capture_permission() {
                    platform::open_permission_settings();
                }
                return;
            }
            Change::Quit => {
                let _ = self.proxy.send_event(Event::Quit);
                return;
            }
            Change::OpenKeyboardSettings => return platform::open_keyboard_settings(),
        }
        self.apply_settings();
    }

    fn draw_settings(&mut self) {
        let Some(window) = &mut self.settings_window else {
            return;
        };
        match window.draw(&self.gpu, &self.settings) {
            Ok(Some(change)) => self.change(change),
            Ok(None) => {}
            Err(e) => eprintln!("drawing settings failed: {e}"),
        }
    }

    fn settings_event(&mut self, event: &WindowEvent) {
        if *event == WindowEvent::RedrawRequested {
            return self.draw_settings();
        }
        let Some(window) = &mut self.settings_window else {
            return;
        };
        match window.on_event(event) {
            Outcome::Nothing => {}
            Outcome::Redraw => window.window.request_redraw(),
            Outcome::Close => self.close_settings(),
            Outcome::StopRecording => self.stop_recording(),
            Outcome::Recorded(key) => {
                if let Some(command) = window.ui.recording {
                    self.assign(command, key);
                }
            }
        }
    }

    /// Show a message next to the menu bar icon for a few seconds.
    fn notice(&mut self, text: String) {
        println!("{text}");
        self.show_in_tray(TrayImage::Idle, None);
        self.set_tray_text(Some(text));
        self.notice_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn set_tray_text(&mut self, text: Option<String>) {
        self.notice_until = None;
        if let Some(tray) = &self.tray {
            tray.set_title(text.map(|t| format!(" {t}")));
        }
    }

    /// Change the menu bar icon for a moment.
    fn flash(&mut self, image: TrayImage) {
        self.set_tray_text(None);
        self.show_in_tray(image, Some(Duration::from_millis(1200)));
    }

    /// Change the menu bar icon smoothly; without `hold` it stays that way.
    fn show_in_tray(&mut self, image: TrayImage, hold: Option<Duration>) {
        let current = self
            .tray_image
            .as_ref()
            .map_or(TrayImage::Idle, Animation::target);
        if current == image && hold.is_none() {
            return;
        }
        self.tray_image = Some(Animation::new(current, image, hold));
        self.tray_frame_at = Some(Instant::now());
    }

    fn draw_tray(&mut self, now: Instant) {
        self.tray_frame_at = None;
        if let (Some(tray), Some(animation)) = (&self.tray, &mut self.tray_image) {
            let (rgba, next) = animation.step(now);
            if let Ok(icon) = tray_icon(rgba) {
                let _ = tray.set_icon_templated(Some(icon));
            }
            self.tray_frame_at = next;
        }
    }

    fn is_open(&self) -> bool {
        self.panes.iter().any(Pane::is_open)
    }

    fn capture(&mut self, command: Command) {
        self.end_fade();
        if self.is_open() || self.capturing {
            return;
        }
        self.previous_app = platform::current_app();
        if command == Command::Clipboard {
            return self.load_clipboard();
        }
        if !platform::has_capture_permission() {
            // The system prompt only ever appears once; after that, lead to Settings.
            if self.asked_permission {
                platform::open_permission_settings();
            } else {
                platform::request_capture_permission();
            }
            self.asked_permission = true;
            self.notice(
                t(
                    "Cần cấp quyền Ghi màn hình rồi mở lại app",
                    "Allow Screen Recording, then reopen the app",
                )
                .into(),
            );
            return;
        }
        let displays = match command {
            // The whole screen means the one being used.
            Command::Screen => platform::display_under_cursor().into_iter().collect(),
            _ => platform::displays(),
        };
        self.capturing = self
            .jobs
            .send(Job {
                displays,
                command,
                started: Instant::now(),
            })
            .is_ok();
    }

    /// Decode the clipboard's image in the background, then edit it like a capture.
    fn load_clipboard(&mut self) {
        let (Some(display), Some(data)) = (
            platform::display_under_cursor(),
            platform::clipboard_image(),
        ) else {
            return self.flash(TrayImage::Nothing);
        };
        let screen_width = platform::display_pixels(display).map_or(0, |[w, _]| w);
        self.capturing = true;
        let proxy = self.proxy.clone();
        let started = Instant::now();
        std::thread::spawn(move || {
            let event = match platform::with_pool(|| platform::decode_image(&data)) {
                Some(frame) => Event::Captured {
                    shots: Ok(vec![Shot {
                        display,
                        image: Prepared::new(frame, screen_width),
                    }]),
                    command: Command::Clipboard,
                    started,
                },
                None => Event::NoImage,
            };
            let _ = proxy.send_event(event);
        });
    }

    /// Show the captured displays, all at once.
    fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
        shots: Vec<Shot>,
        command: Command,
        started: Instant,
    ) -> Result<(), String> {
        let captured = started.elapsed();
        let connected = platform::displays();
        self.panes.retain(|p| connected.contains(&p.display));
        self.reveal = Some(started);
        for shot in shots {
            if shot.image.largest_side() as usize > self.gpu.max_texture_side() {
                return Err(t("ảnh quá lớn", "the image is too large").into());
            }
            let display = shot.display;
            if !self.panes.iter().any(|p| p.display == display) {
                let pane = Pane::new(event_loop, &self.gpu, display)?;
                self.panes.push(pane);
            }
            let pane = self.panes.iter_mut().find(|p| p.display == display);
            pane.ok_or("no window")?
                .open(&mut self.gpu, shot, command)?;
        }
        println!(
            "capture {:.0} ms, upload {:.0} ms",
            ms(captured),
            ms(started.elapsed() - captured)
        );
        for i in 0..self.panes.len() {
            self.draw(i);
        }
        Ok(())
    }

    fn draw(&mut self, i: usize) {
        let action = match self.panes[i].draw(&self.gpu) {
            Ok(action) => action,
            Err(e) => {
                eprintln!("draw failed: {e}");
                Some(Action::Cancel)
            }
        };
        let mut open = self.panes.iter().filter(|p| p.is_open());
        if self.reveal.is_some() && open.all(Pane::is_drawn) {
            self.reveal();
        }
        if let Some(action) = action {
            return self.finish(i, action);
        }
        if self.panes[i].is_editing() {
            for (other, pane) in self.panes.iter_mut().enumerate() {
                if other != i {
                    pane.park();
                }
            }
        }
    }

    /// While the mouse button is held, the window it was pressed in gets all events,
    /// even on another display. Hand the selection to the display under the pointer.
    fn carry_selection(&mut self, pressed_in: usize, event: &WindowEvent) {
        let holder = self.carrying.map_or(pressed_in, |(_, holder)| holder);
        match event {
            WindowEvent::CursorMoved { .. } if self.panes[holder].is_moving_selection() => {
                let display = platform::display_under_cursor();
                let here = |p: &Pane| p.is_open() && Some(p.display) == display;
                if let Some(next) = self.panes.iter().position(here)
                    && next != holder
                    && let Some(carried) = self.panes[holder].give_selection()
                {
                    self.panes[next].take_selection(carried);
                    self.carrying = (next != pressed_in).then_some((pressed_in, next));
                }
                if let Some((_, holder)) = self.carrying {
                    self.panes[holder].carry();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if let Some((_, holder)) = self.carrying.take() {
                    self.panes[holder].drop_carried();
                    self.panes[holder].take_focus();
                }
            }
            _ => {}
        }
    }

    fn reveal(&mut self) {
        for pane in self.panes.iter().filter(|p| p.is_open()) {
            platform::set_opacity(&pane.window, 1.0);
        }
        self.focus_pane_under_cursor();
        self.refocus_at = Some(Instant::now() + Duration::from_millis(120));
        if let Some(started) = self.reveal.take() {
            println!("hotkey to overlay: {:.0} ms", ms(started.elapsed()));
        }
        if self.bench > 0 {
            self.bench_close = Some(Instant::now() + Duration::from_secs(1));
        }
    }

    fn focus_pane_under_cursor(&self) {
        let display = platform::display_under_cursor();
        let open = || self.panes.iter().filter(|p| p.is_open());
        let pane = open().find(|p| Some(p.display) == display);
        if let Some(pane) = pane.or_else(|| open().next()) {
            pane.take_focus();
        }
    }

    /// The picture on the overlay is from when the capture started. Fading hides the
    /// jump to what the screen shows by now.
    fn fade(&mut self, now: Instant) {
        let Some(since) = self.fading_since else {
            return;
        };
        let t = now.duration_since(since).as_secs_f32() / FADE.as_secs_f32();
        if t >= 1.0 {
            return self.end_fade();
        }
        let opacity = (1.0 - t).powi(2);
        for pane in self.panes.iter().filter(|p| p.is_open()) {
            platform::set_opacity(&pane.window, opacity);
        }
    }

    fn end_fade(&mut self) {
        if self.fading_since.is_none() {
            return;
        }
        self.close_panes();
        if self.settings_window.is_none() {
            platform::hide_app();
        }
    }

    fn close_panes(&mut self) {
        for pane in self.panes.iter_mut().filter(|p| p.is_open()) {
            pane.close(&mut self.gpu);
        }
        self.fading_since = None;
        self.carrying = None;
        self.reveal = None;
        self.refocus_at = None;
        platform::release_free_memory();
    }

    fn bench_next(&self) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let _ = proxy.send_event(Event::Run(Command::Region));
        });
    }

    /// End the capture on all displays, using the selection made on one of them.
    fn finish(&mut self, pane: usize, action: Action) {
        if self.fading_since.is_some() || !self.is_open() {
            return;
        }
        // Show at once that it is over; the rest takes a moment.
        let now = Instant::now();
        self.fading_since = Some(now);
        self.fade(now + Duration::from_millis(12));
        platform::show_changes_now();
        for pane in self.panes.iter().filter(|p| p.is_open()) {
            platform::ignore_mouse(&pane.window);
        }
        if let Some(app) = self.previous_app.take()
            && self.settings_window.is_none()
        {
            platform::give_focus_to(&app);
        }
        let result = self
            .panes
            .get(pane)
            .and_then(|p| p.export(&mut self.gpu, action));

        let Some(result) = result else { return };
        // Normally instant; only the very first time is worth showing.
        if action == Action::Ocr && self.ocr_warming.load(Ordering::Relaxed) {
            self.show_in_tray(TrayImage::Working, None);
        }
        let proxy = self.proxy.clone();
        let folder = self.settings.save_folder();
        std::thread::spawn(move || {
            let done = platform::with_pool(|| {
                result.and_then(|image| match action {
                    Action::Save => output::save(&image, &folder).map(|_| Done::Saved),
                    Action::Ocr => {
                        let text = platform::recognize_text(&output::png(&image)?)?;
                        if text.is_empty() {
                            return Ok(Done::NoText);
                        }
                        output::copy_text(text).map(|_| Done::Copied)
                    }
                    _ => output::copy_image(image).map(|_| Done::Copied),
                })
            });
            let failed = |e| Done::Message(format!("{}: {e}", t("Lỗi", "Error")));
            let _ = proxy.send_event(Event::Finished(done.unwrap_or_else(failed)));
            platform::release_free_memory();
        });
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn tray_icon(rgba: Vec<u8>) -> Result<Icon, String> {
    let size = tray_icons::SIZE;
    Icon::from_rgba(rgba, size, size).map_err(|e| e.to_string())
}

impl ApplicationHandler<Event> for App {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        // Tray icons may only be created once the event loop is running.
        if cause == StartCause::Init && self.bench > 0 {
            self.bench_next();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.tray.is_none()
            && let Err(e) = self.setup(event_loop)
        {
            eprintln!("QuickCrop could not start: {e}");
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::Run(command) => self.capture(command),
            Event::Hotkey(id) => {
                if let Some(command) = self.settings.command_for(id) {
                    self.capture(command);
                }
            }
            Event::OpenSettings => self.open_settings(event_loop),
            Event::FolderChosen(folder) => {
                self.settings.folder = Some(folder);
                self.apply_settings();
            }
            Event::Captured {
                shots,
                command,
                started,
            } => {
                self.capturing = false;
                if let Err(e) = shots.and_then(|s| self.open(event_loop, s, command, started)) {
                    self.close_panes();
                    self.notice(format!(
                        "{}: {e}",
                        t("Không mở được ảnh", "Could not open the image")
                    ));
                }
            }
            Event::NoImage => {
                self.capturing = false;
                self.flash(TrayImage::Nothing);
            }
            Event::Finished(done) => match done {
                Done::Copied => self.flash(TrayImage::Copied),
                Done::Saved => self.flash(TrayImage::Saved),
                Done::NoText => self.flash(TrayImage::Nothing),
                Done::Message(text) => self.notice(text),
            },
            Event::OpenFolder => platform::open(&self.settings.save_folder().to_string_lossy()),
            Event::Quit => event_loop.exit(),
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.settings_window.as_ref().is_some_and(|w| w.id() == id) {
            return self.settings_event(&event);
        }
        let of_window = |p: &Pane| p.is_open() && p.window.id() == id;
        if self.fading_since.is_some() {
            return;
        }
        let Some(mut i) = self.panes.iter().position(of_window) else {
            return;
        };
        match event {
            WindowEvent::RedrawRequested => return self.draw(i),
            // Until a selection starts, the keyboard follows the pointer across displays.
            WindowEvent::CursorEntered { .. } if self.reveal.is_none() => {
                let undecided = self.panes.iter().filter(|p| p.is_open());
                if undecided.clone().count() > 1 && undecided.clone().all(Pane::is_waiting) {
                    self.panes[i].take_focus();
                }
            }
            _ => {}
        }
        self.carry_selection(i, &event);
        if self.panes[i].is_parked()
            && let Some(editing) = self.panes.iter().position(Pane::is_editing)
        {
            match event {
                // Typing always goes to the display being edited.
                WindowEvent::KeyboardInput { .. }
                | WindowEvent::ModifiersChanged(_)
                | WindowEvent::Ime(_) => i = editing,
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } => self.panes[editing].take_focus(),
                _ => {}
            }
        }
        self.panes[i].on_event(&event);
        // Keys act now rather than with the next redraw.
        if matches!(event, WindowEvent::KeyboardInput { .. }) && self.reveal.is_none() {
            self.draw(i);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        self.fade(now);
        for i in 0..self.panes.len() {
            if self.fading_since.is_none() && self.panes[i].repaint_at.is_some_and(|t| t <= now) {
                self.panes[i].repaint_at = None;
                // A hidden first frame gets no redraw events, so draw it directly.
                if self.reveal.is_some() {
                    self.draw(i);
                } else {
                    self.panes[i].window.request_redraw();
                }
            }
        }
        if self.refocus_at.is_some_and(|t| t <= now) {
            self.refocus_at = None;
            let mut open = self.panes.iter().filter(|p| p.is_open());
            if self.is_open() && !open.any(|p| p.window.has_focus()) {
                self.focus_pane_under_cursor();
            }
        }
        if let Some(settings) = &mut self.settings_window
            && settings.repaint_at.is_some_and(|t| t <= now)
        {
            settings.repaint_at = None;
            settings.window.request_redraw();
        }
        if self.notice_until.is_some_and(|t| t <= now) {
            self.set_tray_text(None);
        }
        if self.tray_frame_at.is_some_and(|t| t <= now) {
            self.draw_tray(now);
        }
        if self.bench_close.is_some_and(|t| t <= now) {
            self.bench_close = None;
            for pane in self.panes.iter().filter(|p| p.is_open()) {
                println!(
                    "display {}, focused: {}",
                    pane.display,
                    pane.window.has_focus()
                );
            }
            self.finish(0, Action::Cancel);
            self.bench -= 1;
            if self.bench > 0 {
                self.bench_next();
            } else if self.settings_after_bench {
                let _ = self.proxy.send_event(Event::OpenSettings);
            }
        }
        let settings_repaint = self.settings_window.as_ref().and_then(|w| w.repaint_at);
        let pane_repaint = match self.fading_since {
            Some(_) => Some(now + Duration::from_millis(8)),
            None => self.panes.iter().filter_map(|p| p.repaint_at).min(),
        };
        let next = [
            pane_repaint,
            self.refocus_at,
            settings_repaint,
            self.notice_until,
            self.tray_frame_at,
            self.bench_close,
        ]
        .into_iter()
        .flatten()
        .min();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
