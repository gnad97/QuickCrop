//! X11 backend. XWayland cannot capture native Wayland surfaces.
use super::{Frame, desktop::Monitor};
use egui_winit::winit::window::Window;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{ConnectionExt as _, ImageFormat, ImageOrder, InputFocus},
    },
    rust_connection::RustConnection,
};

pub const UI_FONTS: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
];
pub const SYMBOL_FONTS: &[&str] = &["/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf"];

fn x11() -> Option<(&'static RustConnection, u32)> {
    static X: OnceLock<Option<(RustConnection, usize)>> = OnceLock::new();
    let (c, index) = X.get_or_init(|| x11rb::connect(None).ok()).as_ref()?;
    Some((c, c.setup().roots[*index].root))
}

pub fn check_session() -> Result<(), String> {
    if std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        return Err(
            "QuickCrop requires an X11 login session. Native Wayland capture is not supported yet."
                .into(),
        );
    }
    x11()
        .map(|_| ())
        .ok_or_else(|| "Could not connect to X11".into())
}

pub(super) fn monitors() -> Vec<Monitor> {
    let Some((c, root)) = x11() else {
        return vec![];
    };
    if let Some(reply) = c
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|q| q.reply().ok())
        && !reply.monitors.is_empty()
    {
        return reply
            .monitors
            .into_iter()
            .map(|m| Monitor {
                id: m.name,
                x: m.x.into(),
                y: m.y.into(),
                width: m.width.into(),
                height: m.height.into(),
                primary: m.primary,
            })
            .collect();
    }
    let Some(g) = c.get_geometry(root).ok().and_then(|q| q.reply().ok()) else {
        return vec![];
    };
    vec![Monitor {
        id: root,
        x: 0,
        y: 0,
        width: g.width.into(),
        height: g.height.into(),
        primary: true,
    }]
}

pub(super) fn cursor() -> Option<(i32, i32)> {
    let (c, root) = x11()?;
    let p = c.query_pointer(root).ok()?.reply().ok()?;
    Some((p.root_x.into(), p.root_y.into()))
}

pub(super) fn capture(m: Monitor) -> Result<Frame, String> {
    let (c, root) = x11().ok_or("No X11 connection")?;
    let image = c
        .get_image(
            ImageFormat::Z_PIXMAP,
            root,
            m.x as i16,
            m.y as i16,
            m.width as u16,
            m.height as u16,
            u32::MAX,
        )
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    let setup = c.setup();
    let visual = setup
        .roots
        .iter()
        .flat_map(|s| &s.allowed_depths)
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == image.visual)
        .ok_or("Unknown X11 visual")?;
    if setup.image_byte_order != ImageOrder::LSB_FIRST
        || !setup
            .pixmap_formats
            .iter()
            .any(|f| f.depth == image.depth && f.bits_per_pixel == 32)
        || (visual.red_mask, visual.green_mask, visual.blue_mask) != (0xff0000, 0xff00, 0xff)
        || image.data.len() != m.width as usize * m.height as usize * 4
    {
        return Err("QuickCrop needs an X11 true-color display with 8-bit RGB channels".into());
    }
    let mut bgra = image.data;
    for a in bgra.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    Ok(Frame {
        width: m.width,
        height: m.height,
        bgra,
    })
}

// Override-redirect overlay windows do not receive focus from the WM.
pub(super) fn focus_overlay(window: &Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = window.window_handle()
        && let RawWindowHandle::Xlib(x) = handle.as_raw()
        && let Some((c, _)) = x11()
    {
        let _ = c.set_input_focus(InputFocus::PARENT, x.window as u32, x11rb::CURRENT_TIME);
        let _ = c.flush();
    }
}

pub struct UserApp(u32);
pub fn current_app() -> Option<UserApp> {
    let (c, _) = x11()?;
    let id = c.get_input_focus().ok()?.reply().ok()?.focus;
    (id > 1).then_some(UserApp(id))
}
pub fn give_focus_to(app: &UserApp) {
    if let Some((c, _)) = x11() {
        let _ = c.set_input_focus(InputFocus::PARENT, app.0, x11rb::CURRENT_TIME);
        let _ = c.flush();
    }
}

pub fn open(target: &str) {
    let _ = Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map(|mut child| std::thread::spawn(move || child.wait()));
}
pub fn open_keyboard_settings() {
    for cmd in [
        "gnome-control-center",
        "systemsettings",
        "xfce4-keyboard-settings",
    ] {
        let mut process = Command::new(cmd);
        if cmd == "gnome-control-center" {
            process.arg("keyboard");
        }
        if let Ok(mut child) = process.spawn() {
            std::thread::spawn(move || child.wait());
            break;
        }
    }
}

pub fn choose_folder(_: &Window, start: &Path, done: impl Fn(PathBuf) + Send + 'static) {
    let start = start.to_owned();
    std::thread::spawn(move || {
        let result = Command::new("zenity")
            .args(["--file-selection", "--directory", "--filename"])
            .arg(start.join(""))
            .output()
            .or_else(|_| {
                Command::new("kdialog")
                    .arg("--getexistingdirectory")
                    .arg(&start)
                    .output()
            });
        if let Ok(out) = result
            && out.status.success()
            && let Ok(path) = String::from_utf8(out.stdout)
        {
            let folder = PathBuf::from(path.trim_end_matches('\n'));
            if folder.is_dir() {
                done(folder);
            }
        }
    });
}

fn autostart() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart/quickcrop.desktop"))
}
pub fn launches_at_login() -> bool {
    autostart().is_some_and(|p| p.is_file())
}
pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    let path = autostart().ok_or("Missing configuration directory")?;
    if !on {
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_str().ok_or("Invalid path")?;
    if exe.contains(['\n', '\r']) {
        return Err("Invalid path".into());
    }
    let mut quoted = String::new();
    for ch in exe.chars() {
        if matches!(ch, '"' | '$' | '`' | '\\') {
            quoted.push('\\');
        }
        if ch == '%' {
            quoted.push('%');
        }
        quoted.push(ch);
    }
    let quoted = quoted.replace(char::from(92), r"\\");
    fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| {
            fs::write(
                path,
                format!("[Desktop Entry]\nType=Application\nName=QuickCrop\nExec=\"{quoted}\"\n"),
            )
        })
        .map_err(|e| e.to_string())
}

pub fn ocr_languages() -> Vec<String> {
    Command::new("tesseract")
        .arg("--list-langs")
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .skip(1)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
pub fn recognize_text(png: &[u8]) -> Result<String, String> {
    let available = ocr_languages();
    let mut languages = Vec::new();
    for lang in ["eng", "vie"] {
        if available.iter().any(|s| s == lang) {
            languages.push(lang);
        }
    }
    if languages.is_empty()
        && let Some(lang) = available.iter().find(|s| s.as_str() != "osd")
    {
        languages.push(lang);
    }
    if languages.is_empty() {
        return Err("Install tesseract-ocr and a language pack".into());
    }
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "-l", &languages.join("+")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let sent = child.stdin.take().unwrap().write_all(png);
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    sent.map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
