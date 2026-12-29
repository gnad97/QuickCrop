use std::sync::mpsc::sync_channel;
use std::time::Duration;

use block2::RcBlock;
use egui_winit::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use egui_winit::winit::window::Window;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSCursor, NSEvent, NSModalResponse,
    NSModalResponseOK, NSOpenPanel, NSPasteboard, NSRunningApplication, NSScreen, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWorkspace,
};
use objc2_core_foundation::{CFNumber, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDataProvider, CGDisplayCopyDisplayMode,
    CGDisplayMode, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGPreflightScreenCaptureAccess,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSNumber, NSString, NSURL, NSUserDefaults,
};
use objc2_image_io::{CGImageSource, kCGImagePropertyPixelHeight, kCGImagePropertyPixelWidth};
use objc2_quartz_core::CATransaction;
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

use super::Frame;

const TIMEOUT: Duration = Duration::from_secs(5);

pub fn has_capture_permission() -> bool {
    CGPreflightScreenCaptureAccess()
}

mod permission;
pub use permission::PermissionGuide;

/// The displays ScreenCaptureKit can see. Slow to query, so callers keep it around.
pub struct Displays(Retained<SCShareableContent>);
// SAFETY: SCShareableContent is an immutable snapshot.
unsafe impl Send for Displays {}
unsafe impl Sync for Displays {}

pub fn query_displays() -> Result<Displays, String> {
    let (tx, rx) = sync_channel(1);
    let handler = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        let result = match (unsafe { Retained::retain(c) }, unsafe { e.as_ref() }) {
            (Some(c), None) => Ok(Displays(c)),
            (_, Some(e)) => Err(e.localizedDescription().to_string()),
            _ => Err("no shareable content".into()),
        };
        let _ = tx.send(result);
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true, true, &handler)
    };
    rx.recv_timeout(TIMEOUT)
        .map_err(|_| "timed out listing displays".to_string())?
}

pub fn capture_display(displays: &Displays, id: u32) -> Result<Frame, String> {
    let list = unsafe { displays.0.displays() };
    let display = list
        .iter()
        .find(|d| unsafe { d.displayID() } == id)
        .ok_or("display not found")?;
    let [w, h] = display_pixels(id).ok_or("display has no mode")?;
    let (w, h) = (w as usize, h as usize);

    let (tx, rx) = sync_channel(1);
    let handler = RcBlock::new(move |image: *mut CGImage, e: *mut NSError| {
        let result = match (unsafe { image.as_ref() }, unsafe { e.as_ref() }) {
            (Some(image), None) => copy_pixels(image),
            (_, Some(e)) => Err(e.localizedDescription().to_string()),
            _ => Err("no image".into()),
        };
        let _ = tx.send(result);
    });
    unsafe {
        let filter = SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::new(),
        );
        let config = SCStreamConfiguration::new();
        config.setWidth(w);
        config.setHeight(h);
        config.setShowsCursor(false);
        config.setPixelFormat(u32::from_be_bytes(*b"BGRA"));
        config.setColorSpaceName(kCGColorSpaceSRGB);
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &config,
            Some(&handler),
        );
    }
    rx.recv_timeout(TIMEOUT)
        .map_err(|_| "timed out capturing".to_string())?
}

fn copy_pixels(image: &CGImage) -> Result<Frame, String> {
    let (w, h) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let stride = CGImage::bytes_per_row(Some(image));
    if CGImage::bits_per_pixel(Some(image)) != 32 {
        return Err("unexpected pixel layout".into());
    }
    let provider = CGImage::data_provider(Some(image)).ok_or("no data provider")?;
    let data = CGDataProvider::data(Some(&provider)).ok_or("no pixel data")?;
    // SAFETY: `data` is not mutated while borrowed.
    let bytes = unsafe { data.as_bytes_unchecked() };
    let row = w * 4;
    if bytes.len() < stride * (h - 1) + row {
        return Err("short pixel buffer".into());
    }
    let mut bgra = Vec::with_capacity(row * h);
    for y in 0..h {
        bgra.extend_from_slice(&bytes[y * stride..y * stride + row]);
    }
    Ok(Frame {
        width: w as u32,
        height: h as u32,
        bgra,
    })
}

/// Above the menu bar and Dock, but below input method popups.
const OVERLAY_LEVEL: isize = 30;

fn ns_window(window: &Window) -> Retained<NSWindow> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().expect("window handle").as_raw()
    else {
        unreachable!("macOS windows are AppKit windows")
    };
    // SAFETY: winit guarantees a live NSView, and we are on the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    view.window().expect("view is in a window")
}

pub fn prepare_overlay(window: &Window) {
    let w = ns_window(window);
    w.setLevel(OVERLAY_LEVEL);
    w.setHasShadow(false);
    w.setAnimationBehavior(NSWindowAnimationBehavior::None);
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    // Notice the pointer arriving even while another of our windows has the keyboard.
    if let Some(view) = w.contentView() {
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the view owns the area and handles its events.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                view.bounds(),
                options,
                Some(&view),
                None,
            )
        };
        view.addTrackingArea(&area);
    }
}

fn screen_id(screen: &NSScreen) -> Option<u32> {
    screen
        .deviceDescription()
        .objectForKey(&NSString::from_str("NSScreenNumber"))?
        .downcast::<NSNumber>()
        .ok()
        .map(|n| n.unsignedIntValue())
}

/// The size of a display in physical pixels.
pub fn display_pixels(id: u32) -> Option<[u32; 2]> {
    let mode = CGDisplayCopyDisplayMode(id)?;
    let (w, h) = (
        CGDisplayMode::pixel_width(Some(&mode)),
        CGDisplayMode::pixel_height(Some(&mode)),
    );
    Some([w as u32, h as u32])
}

/// Every connected display.
pub fn displays() -> Vec<u32> {
    let Some(main_thread) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let screens = NSScreen::screens(main_thread);
    screens.iter().filter_map(|s| screen_id(&s)).collect()
}

pub fn display_under_cursor() -> Option<u32> {
    let mouse = NSEvent::mouseLocation();
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    let hit = screens.iter().find(|s| {
        let f = s.frame();
        (f.origin.x..=f.origin.x + f.size.width).contains(&mouse.x)
            && (f.origin.y..=f.origin.y + f.size.height).contains(&mouse.y)
    });
    screen_id(&*hit.or_else(|| screens.firstObject())?)
}

/// Cover the display with a still-invisible window; `reveal_overlay` makes it visible.
pub fn place_overlay(window: &Window, display: u32) {
    let w = ns_window(window);
    let screens = NSScreen::screens(MainThreadMarker::new().expect("main thread"));
    if let Some(screen) = screens.iter().find(|s| screen_id(s) == Some(display)) {
        w.setFrame_display(screen.frame(), false);
    }
    w.setAlphaValue(0.0);
    w.setIgnoresMouseEvents(false);
    w.orderFrontRegardless();
}

/// The pointer position in points from the window's top-left corner.
pub fn pointer_in(window: &Window) -> (f32, f32) {
    let w = ns_window(window);
    let p = w.mouseLocationOutsideOfEventStream();
    (p.x as f32, (w.frame().size.height - p.y) as f32)
}

/// Show the crosshair at once; AppKit otherwise waits for the mouse to move.
pub fn show_crosshair() {
    NSCursor::crosshairCursor().set();
}

pub fn set_opacity(window: &Window, opacity: f32) {
    ns_window(window).setAlphaValue(opacity as f64);
}

/// Send window changes to the screen without waiting for the event loop.
pub fn show_changes_now() {
    CATransaction::flush();
}

/// Let clicks through to whatever is below.
pub fn ignore_mouse(window: &Window) {
    ns_window(window).setIgnoresMouseEvents(true);
}

/// The app the user is working in, unless that is this one.
pub struct UserApp(Retained<NSRunningApplication>);

pub fn current_app() -> Option<UserApp> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let ours = app.processIdentifier() == std::process::id() as i32;
    (!ours).then_some(UserApp(app))
}

/// Return the keyboard to an app, unless something else took it from us already.
pub fn give_focus_to(app: &UserApp) {
    let ours = NSApplication::sharedApplication(MainThreadMarker::new().expect("main thread"));
    if ours.isActive() {
        ours.yieldActivationToApplication(&app.0);
        app.0
            .activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

pub fn hide_window(window: &Window) {
    ns_window(window).orderOut(None);
}

/// Hide all our windows and hand the focus back to the app the user was in.
pub fn hide_app() {
    NSApplication::sharedApplication(MainThreadMarker::new().expect("main thread")).hide(None);
}

/// Drop the Metal layers left in the window once its surface is gone; each one
/// would otherwise keep its full-screen buffers alive.
pub fn remove_surface_layers(window: &Window) {
    let layer = ns_window(window).contentView().and_then(|v| v.layer());
    // SAFETY: only layers added by wgpu live here, and their surface was dropped.
    if let Some(sublayers) = layer.and_then(|l| unsafe { l.sublayers() }) {
        for sublayer in sublayers.to_vec() {
            sublayer.removeFromSuperlayer();
        }
    }
}

fn open_permission_settings() {
    open("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture");
}

pub fn open(target: &str) -> bool {
    let value = NSString::from_str(target);
    let url = if std::path::Path::new(target).is_absolute() {
        NSURL::fileURLWithPath(&value)
    } else if let Some(url) = NSURL::URLWithString(&value) {
        url
    } else {
        return false;
    };
    NSWorkspace::sharedWorkspace().openURL(&url)
}

/// A small text font covering Latin (including Vietnamese), Greek and Cyrillic.
pub const UI_FONTS: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/SFNS.ttf",
];

/// Small fonts with the symbols Arial lacks, such as ⇧⌘.
pub const SYMBOL_FONTS: &[&str] = &[
    "/System/Library/Fonts/SFNSMono.ttf",
    "/System/Library/Fonts/Apple Symbols.ttf",
];

fn text_request() -> Retained<VNRecognizeTextRequest> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);
    request
}

pub fn ocr_languages() -> Vec<String> {
    let languages = unsafe { text_request().supportedRecognitionLanguagesAndReturnError() };
    languages
        .map(|l| l.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

/// Recognize text in a PNG, entirely on this device.
pub fn recognize_text(png: &[u8]) -> Result<String, String> {
    let data = NSData::with_bytes(png);
    let handler = VNImageRequestHandler::initWithData_options(
        VNImageRequestHandler::alloc(),
        &data,
        &NSDictionary::new(),
    );
    recognize(&handler)
}

/// Pass the cropped RGBA pixels to Vision without a PNG encode/decode round trip.
pub fn recognize_image(image: &image::RgbaImage) -> Result<String, String> {
    use objc2_core_foundation::CFData;
    use objc2_core_graphics::{CGBitmapInfo, CGColorRenderingIntent};

    let (w, h) = image.dimensions();
    let data = CFData::from_bytes(image.as_raw());
    let provider = CGDataProvider::with_cf_data(Some(&data)).ok_or("Invalid OCR buffer")?;
    let space =
        CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).ok_or("Missing sRGB")?;
    // SAFETY: RgbaImage is tightly packed, with straight alpha in byte 4.
    // The provider retains its own copy for the lifetime of the CGImage.
    let source = unsafe {
        CGImage::new(
            w as usize,
            h as usize,
            8,
            32,
            w as usize * 4,
            Some(&space),
            CGBitmapInfo(CGImageAlphaInfo::Last.0 | CGImageByteOrderInfo::Order32Big.0),
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .ok_or("Invalid OCR image")?;
    // SAFETY: source is a valid CGImage and options is empty.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &source,
            &NSDictionary::new(),
        )
    };
    recognize(&handler)
}

fn recognize(handler: &VNImageRequestHandler) -> Result<String, String> {
    let message = |e: Retained<NSError>| e.localizedDescription().to_string();
    let request = text_request();
    request.setAutomaticallyDetectsLanguage(true);
    let requests: Retained<NSArray<VNRequest>> =
        NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(
            request.clone(),
        ))]);
    handler.performRequests_error(&requests).map_err(message)?;

    let mut text = String::new();
    let mut previous: Option<CGRect> = None;
    for observation in request.results().iter().flat_map(|r| r.iter()) {
        let Some(best) = observation.topCandidates(1).firstObject() else {
            continue;
        };
        let bounds = unsafe { observation.boundingBox() };
        if let Some(p) = previous {
            // Pieces that continue the same visual line stay on one line.
            let middle = bounds.origin.y + bounds.size.height / 2.0;
            let same_line = middle > p.origin.y
                && middle < p.origin.y + p.size.height
                && bounds.origin.x >= p.origin.x + p.size.width;
            text.push(if same_line { ' ' } else { '\n' });
        }
        text.push_str(&best.string().to_string());
        previous = Some(bounds);
    }
    Ok(text)
}

pub fn main_display() -> Option<u32> {
    Some(objc2_core_graphics::CGMainDisplayID())
}

/// Run `f`, then free the temporary Objective-C objects it created.
pub fn with_pool<T>(f: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| f())
}

/// Return freed screenshot-sized allocations to the system instead of caching them.
pub fn release_free_memory() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: a null zone means all zones; the call only drops unused pages.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

/// The system's preferences for this app: a single file managed by macOS.
pub struct Preferences;

impl crate::settings::Store for Preferences {
    fn get(&self, key: &str) -> Option<String> {
        let value = NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str(key));
        value.map(|v| v.to_string())
    }

    fn set(&mut self, key: &str, value: Option<&str>) {
        let defaults = NSUserDefaults::standardUserDefaults();
        let key = NSString::from_str(key);
        match value {
            // SAFETY: strings are valid property list values.
            Some(v) => unsafe { defaults.setObject_forKey(Some(&NSString::from_str(v)), &key) },
            None => defaults.removeObjectForKey(&key),
        }
    }
}

/// Write preferences out now; needed only right before exiting.
pub fn flush_preferences() {
    NSUserDefaults::standardUserDefaults().synchronize();
}

pub fn center_window(window: &Window) {
    let w = ns_window(window);
    w.setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace);
    w.center();
}

/// Bring a normal window to the front, even if the app was hidden.
pub fn show_window(window: &Window) {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("main thread"));
    app.unhide(None);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    ns_window(window).makeKeyAndOrderFront(None);
}

/// Let the user pick a folder. Returns at once; `done` runs later on the main thread.
pub fn choose_folder(
    window: &Window,
    start: &std::path::Path,
    done: impl Fn(std::path::PathBuf) + 'static,
) {
    let panel = NSOpenPanel::openPanel(MainThreadMarker::new().expect("main thread"));
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(true);
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(
        &start.to_string_lossy(),
    ))));
    let picked = panel.clone();
    let handler = RcBlock::new(move |response: NSModalResponse| {
        if response == NSModalResponseOK
            && let Some(path) = picked.URL().and_then(|u| u.path())
        {
            done(path.to_string().into());
        }
    });
    panel.beginSheetModalForWindow_completionHandler(&ns_window(window), &handler);
}

pub fn launches_at_login() -> bool {
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

pub fn set_launch_at_login(on: bool) -> Result<(), String> {
    let service = unsafe { SMAppService::mainAppService() };
    let result = unsafe {
        if on {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    result.map_err(|e| e.localizedDescription().to_string())?;
    if on && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
        unsafe { SMAppService::openSystemSettingsLoginItems() };
        let text = crate::lang::t(
            "Hãy bật QuickCrop trong mục Mở khi đăng nhập của macOS.",
            "Turn on QuickCrop under Login Items in System Settings.",
        );
        return Err(text.into());
    }
    Ok(())
}

pub fn open_keyboard_settings() {
    open("x-apple.systempreferences:com.apple.Keyboard-Settings.extension");
}

// Bound both encoded data and the expanded BGRA buffer (256 MiB).
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_PIXELS: usize = 64 * 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum ClipboardImage {
    File(String),
    Bytes(Vec<u8>),
}

pub fn clipboard_image() -> Option<ClipboardImage> {
    image_on(&NSPasteboard::generalPasteboard())
}

fn image_on(clipboard: &NSPasteboard) -> Option<ClipboardImage> {
    // A copied file comes with an icon. Capture the path now, open it on the worker.
    if let Some(url) = clipboard.stringForType(&NSString::from_str("public.file-url")) {
        let url = NSURL::URLWithString(&url)?;
        if !url.isFileURL() {
            return None;
        }
        return Some(ClipboardImage::File(url.path()?.to_string()));
    }
    ["public.png", "public.tiff", "public.jpeg", "public.heic"]
        .iter()
        .find_map(|kind| clipboard.dataForType(&NSString::from_str(kind)))
        .filter(|data| data.length() <= MAX_BYTES)
        .map(|data| ClipboardImage::Bytes(data.to_vec()))
}

fn valid_size(w: usize, h: usize, max_side: usize) -> bool {
    w > 0 && h > 0 && w.max(h) <= max_side && w <= MAX_PIXELS / h
}

/// ImageIO probes the file format and dimensions before decoding any pixels.
pub fn decode_image(data: ClipboardImage, max_side: usize) -> Option<Frame> {
    let source = match data {
        ClipboardImage::File(path) => {
            let meta = std::fs::metadata(&path).ok()?;
            if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
                return None;
            }
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path));
            // SAFETY: a local file URL, with default options.
            unsafe { CGImageSource::with_url(NSURL::as_ref(&url), None)? }
        }
        ClipboardImage::Bytes(bytes) => {
            if bytes.len() > MAX_BYTES {
                return None;
            }
            // SAFETY: no options dictionary. ImageIO retains the data.
            unsafe { CGImageSource::with_data(NSData::as_ref(&NSData::from_vec(bytes)), None)? }
        }
    };
    // SAFETY: ImageIO property keys are strings and values are CF objects.
    // The numeric types are checked before reading either dimension.
    let (w, h) = unsafe {
        let props = source.properties_at_index(0, None)?;
        let props = props.cast_unchecked::<CFString, CFType>();
        let dimension = |key: &CFString| {
            usize::try_from(props.get(key)?.downcast_ref::<CFNumber>()?.as_i64()?).ok()
        };
        (
            dimension(kCGImagePropertyPixelWidth)?,
            dimension(kCGImagePropertyPixelHeight)?,
        )
    };
    if !valid_size(w, h, max_side) {
        return None;
    }
    // SAFETY: use default decoding options for the same frame.
    let image = unsafe { source.image_at_index(0, None)? };
    if (CGImage::width(Some(&image)), CGImage::height(Some(&image))) != (w, h) {
        return None;
    }
    let mut bgra = vec![0u8; w * h * 4];
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let layout = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: the buffer has exactly the size described and outlives the context.
    let context = unsafe {
        CGBitmapContextCreate(
            bgra.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            Some(&space),
            layout,
        )
    }?;
    let all = CGRect::new(CGPoint::ZERO, CGSize::new(w as f64, h as f64));
    CGContext::set_rgb_fill_color(Some(&context), 1.0, 1.0, 1.0, 1.0);
    CGContext::fill_rect(Some(&context), all);
    CGContext::draw_image(Some(&context), all, Some(&image));
    drop(context);
    Some(Frame {
        width: w as u32,
        height: h as u32,
        bgra,
    })
}

// Finder sends the running accessory app a 'rapp' Apple event on a second launch.
// Winit owns the app delegate, so listen for just this event.
pub struct ReopenHandler {
    _target: Retained<objc2_foundation::NSObject>,
}

impl Drop for ReopenHandler {
    fn drop(&mut self) {
        // SAFETY: Remove the registration before releasing its target.
        unsafe {
            let _: () = objc2::msg_send![&*objc2_foundation::NSAppleEventManager::sharedAppleEventManager(),
                removeEventHandlerForEventClass: u32::from_be_bytes(*b"aevt"),
                andEventID: u32::from_be_bytes(*b"rapp")
            ];
        }
    }
}

pub fn on_reopen(callback: impl Fn() + 'static) -> ReopenHandler {
    use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject};
    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = Box<dyn Fn()>]
        struct QuickCropReopen;

        impl QuickCropReopen {
            #[unsafe(method(handleReopen:withReplyEvent:))]
            fn reopen(&self, _event: &NSAppleEventDescriptor, _reply: Option<&NSAppleEventDescriptor>) {
                (self.ivars())();
            }
        }
    );
    let mtm = MainThreadMarker::new().expect("main event loop");
    let handler = QuickCropReopen::alloc(mtm).set_ivars(Box::new(callback));
    // SAFETY: ReopenHandler keeps the target alive. Both descriptors arrive on the main thread.
    unsafe {
        let handler: Retained<QuickCropReopen> = msg_send![super(handler), init];
        let _: () = msg_send![&*NSAppleEventManager::sharedAppleEventManager(),
            setEventHandler: &*handler,
            andSelector: sel!(handleReopen:withReplyEvent:),
            forEventClass: u32::from_be_bytes(*b"aevt"),
            andEventID: u32::from_be_bytes(*b"rapp")
        ];
        ReopenHandler {
            _target: handler.into_super(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "runs real Vision OCR and can trigger first-use model compilation"]
    fn vision_crop_matches_png() {
        let png = include_bytes!("../../assets/ocr-warmup/vi.png");
        let image = image::load_from_memory(png).unwrap().into_rgba8();
        let expected = recognize_text(png).unwrap();
        assert!(expected.contains("Hà Nội"));
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let raw = with_pool(|| recognize_image(&image)).unwrap();
            let crop_time = start.elapsed();
            assert_eq!(raw, expected);
            let start = std::time::Instant::now();
            let encoded = crate::output::png(&image).unwrap();
            let encode_time = start.elapsed();
            assert_eq!(with_pool(|| recognize_text(&encoded)).unwrap(), expected);
            eprintln!(
                "RGBA {crop_time:?}, PNG path {:?} (encode {encode_time:?})",
                start.elapsed()
            );
        }
    }

    #[test]
    fn limits_decoded_pixels() {
        assert!(valid_size(8192, 8192, 16384));
        assert!(!valid_size(8192, 8193, 16384));
        assert!(!valid_size(usize::MAX, usize::MAX, usize::MAX));
        assert!(!valid_size(1, 0, 16384));
    }

    #[test]
    fn decodes_images_the_right_way_up() {
        let mut image = image::RgbaImage::from_pixel(7, 5, image::Rgba([255, 0, 0, 255]));
        image.put_pixel(0, 0, image::Rgba([0, 0, 255, 255]));
        image.put_pixel(6, 4, image::Rgba([0, 0, 0, 0]));
        let png = crate::output::png(&image).unwrap();
        assert!(decode_image(ClipboardImage::Bytes(png.clone()), 6).is_none());
        let frame = decode_image(ClipboardImage::Bytes(png), 7).unwrap();
        assert_eq!((frame.width, frame.height), (7, 5));
        let at = |x: usize, y: usize| &frame.bgra[(y * 7 + x) * 4..][..4];
        assert_eq!(at(0, 0), [255, 0, 0, 255], "blue, stored as BGRA");
        assert_eq!(at(3, 2), [0, 0, 255, 255]);
        assert_eq!(at(6, 4), [255, 255, 255, 255], "transparent becomes white");
        assert!(decode_image(ClipboardImage::Bytes(b"not an image".to_vec()), 8192).is_none());
    }

    #[test]
    fn finds_copied_images_and_copied_image_files() {
        // A clipboard of our own, so the user's is left alone.
        let clipboard = NSPasteboard::pasteboardWithUniqueName();
        let put = |kind: &str, data: &[u8]| {
            clipboard.clearContents();
            let kind = NSString::from_str(kind);
            assert!(clipboard.setData_forType(Some(&NSData::with_bytes(data)), &kind));
        };
        put("public.utf8-plain-text", b"just text");
        assert_eq!(image_on(&clipboard), None);

        let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255]));
        let png = crate::output::png(&image).unwrap();
        put("public.png", &png);
        assert_eq!(
            image_on(&clipboard),
            Some(ClipboardImage::Bytes(png.clone()))
        );

        let path = std::env::temp_dir().join(format!("ảnh thử {}.png", std::process::id()));
        std::fs::write(&path, &png).unwrap();
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let url = url.absoluteString().unwrap().to_string();
        put("public.file-url", url.as_bytes());
        let file = image_on(&clipboard).unwrap();
        assert!(matches!(file, ClipboardImage::File(_)));
        assert_eq!(decode_image(file, 8192).unwrap().width, 3);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_BYTES as u64 + 1)
            .unwrap();
        assert!(decode_image(image_on(&clipboard).unwrap(), 8192).is_none());
        std::fs::remove_file(path).unwrap();
        clipboard.clearContents();
    }
}
