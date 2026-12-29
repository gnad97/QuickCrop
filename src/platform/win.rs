//! Windows desktop capture, native folder picker and Windows OCR.
mod print_screen;
use super::{Frame, desktop::Monitor};
use egui_winit::winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
pub use print_screen::PrintScreenHook;
use std::path::{Path, PathBuf};
use windows::{
    Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat},
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::*,
        System::{Com::*, Registry::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, w},
};

pub const UI_FONTS: &[&str] = &[r"C:\Windows\Fonts\segoeui.ttf"];
pub const SYMBOL_FONTS: &[&str] = &[r"C:\Windows\Fonts\seguisym.ttf"];

/// DWM animates the first show of each window, scaling the captured desktop
/// over the real one. Subsequent shows reuse the HWND and skip that animation.
pub(super) fn disable_overlay_transitions(window: &Window) {
    use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    let disabled = BOOL(1);
    // SAFETY: the window and BOOL remain live throughout the synchronous call.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            std::ptr::from_ref(&disabled).cast(),
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

pub(super) fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, ctx: LPARAM) -> BOOL {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: EnumDisplayMonitors calls this synchronously with the Vec below.
        unsafe {
            if GetMonitorInfoW(handle, &mut info).as_bool() {
                let r = info.rcMonitor;
                let list = &mut *(ctx.0 as *mut Vec<Monitor>);
                list.push(Monitor {
                    id: handle.0 as u32,
                    x: r.left,
                    y: r.top,
                    width: (r.right - r.left) as u32,
                    height: (r.bottom - r.top) as u32,
                    primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        BOOL(1)
    }
    let mut list = Vec::new();
    // SAFETY: the callback borrows list only for this call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut list) as isize),
        );
    }
    list
}

pub(super) fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p).ok()?;
    }
    Some((p.x, p.y))
}

pub(super) fn capture(m: Monitor) -> Result<Frame, String> {
    let (width, height) = (m.width, m.height);
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    // SAFETY: the top-down 32-bit DIB has no row padding. Keep it selected only
    // during the blit and flush GDI before reading its storage on this thread.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("GetDC failed".into());
        }
        let dc = CreateCompatibleDC(Some(screen));
        if dc.is_invalid() {
            let _ = ReleaseDC(None, screen);
            return Err("CreateCompatibleDC failed".into());
        }
        let mut bits = std::ptr::null_mut();
        let result = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .and_then(|bitmap| {
                let old = SelectObject(dc, bitmap.into());
                let copied = if old.is_invalid() {
                    Err(windows::core::Error::from_thread())
                } else {
                    let status = BitBlt(
                        dc,
                        0,
                        0,
                        width as i32,
                        height as i32,
                        Some(screen),
                        m.x,
                        m.y,
                        SRCCOPY | CAPTUREBLT,
                    );
                    let _ = SelectObject(dc, old);
                    status.and_then(|_| GdiFlush().ok())
                };
                let frame = copied.map(|_| {
                    // Set the unused DIB alpha byte while copying, so a 4K
                    // capture doesn't need a second pass over another 32 MiB.
                    let pixels = std::slice::from_raw_parts(
                        bits.cast::<[u8; 4]>(),
                        width as usize * height as usize,
                    );
                    let bgra = pixels
                        .iter()
                        .map(|&[b, g, r, _]| [b, g, r, 255])
                        .collect::<Vec<_>>()
                        .into_flattened();
                    Frame {
                        width,
                        height,
                        bgra,
                    }
                });
                let _ = DeleteObject(bitmap.into());
                frame
            });
        let _ = DeleteDC(dc);
        let _ = ReleaseDC(None, screen);
        result.map_err(|e| e.to_string())
    }
}

pub struct UserApp(HWND);
pub fn current_app() -> Option<UserApp> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then_some(UserApp(hwnd))
}
pub fn give_focus_to(app: &UserApp) {
    unsafe {
        let _ = SetForegroundWindow(app.0);
    }
}

pub fn open(target: &str) -> bool {
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            None,
            None,
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}
pub fn open_keyboard_settings() {
    open("ms-settings:easeofaccess-keyboard");
}

pub fn choose_folder(window: &Window, start: &Path, done: impl Fn(PathBuf) + 'static) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let owner = HWND(handle.hwnd.get() as *mut _);
    fn choose(owner: HWND, start: &Path) -> windows::core::Result<PathBuf> {
        // SAFETY: run the dialog on its owner's UI thread, free the shell string
        // after copying it and release all COM interfaces before uninitializing.
        unsafe {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            let item: windows::core::Result<IShellItem> =
                SHCreateItemFromParsingName(&HSTRING::from(start.as_os_str()), None);
            if let Ok(item) = item {
                let _ = dialog.SetFolder(&item);
            }
            dialog.Show(Some(owner))?;
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(PathBuf::from(path?))
        }
    }
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            let result = choose(owner, start);
            CoUninitialize();
            if let Ok(path) = result {
                done(path);
            }
        }
    }
}

const RUN: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub fn launches_at_login() -> bool {
    let mut len = 0;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            w!("QuickCrop"),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut len),
        )
        .is_ok()
    }
}
pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    if !on {
        if !launches_at_login() {
            return Ok(());
        }
        return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("QuickCrop")) }
            .ok()
            .map_err(|e| e.to_string());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = HSTRING::from(format!("\"{}\"", exe.display()));
    // SAFETY: HSTRING stores a trailing NUL and stays live throughout the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            w!("QuickCrop"),
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            ((command.len() + 1) * 2) as u32,
        )
    }
    .ok()
    .map_err(|e| e.to_string())
}

pub fn ocr_languages() -> Vec<String> {
    OcrEngine::AvailableRecognizerLanguages()
        .into_iter()
        .flatten()
        .filter_map(|lang| lang.LanguageTag().ok().map(|s| s.to_string()))
        .collect()
}

pub fn recognize_text(png: &[u8]) -> Result<String, String> {
    fn recognize(png: &[u8]) -> windows::core::Result<String> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(png)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let bitmap = decoder
            .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore)?
            .join()?;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            lines.push(line.Text()?.to_string());
        }
        Ok(lines.join("\n"))
    }
    recognize(png).map_err(|e| format!("Windows OCR: {e}"))
}

/// A second launch wakes the existing instance in this desktop session.
pub fn forward_reopen(reopen: impl Fn() + Send + 'static) -> Result<bool, String> {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    };
    // SAFETY: The auto-reset event is owned by either this branch or the waiting thread.
    unsafe {
        let event = CreateEventW(None, false, false, w!("Local\\QuickCrop.Reopen"))
            .map_err(|e| e.to_string())?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let sent = SetEvent(event);
            let _ = CloseHandle(event);
            return sent.map(|_| true).map_err(|e| e.to_string());
        }
        let raw = event.0 as usize;
        std::thread::spawn(move || {
            let event = HANDLE(raw as _);
            while WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0 {
                reopen();
            }
            let _ = CloseHandle(event);
        });
    }
    Ok(false)
}
