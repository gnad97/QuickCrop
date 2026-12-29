//! Drag the running application bundle into the macOS Screen Recording list.
use crate::lang::t;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSCursor, NSDragOperation, NSDraggingContext,
    NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent, NSFloatingWindowLevel, NSFont,
    NSImage, NSImageScaling, NSImageView, NSPanel, NSRunningApplication, NSScreen, NSTextField,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_graphics::CGRequestScreenCaptureAccess;
use objc2_foundation::{
    NSArray, NSBundle, NSNumber, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimer,
};

use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType};
use objc2_core_graphics::{
    CGMutablePath, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListOption, kCGWindowBounds, kCGWindowOwnerPID,
};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer,
    kCALineJoinRound, kCAMediaTimingFunctionEaseInEaseOut,
};

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

// System Settings can resize the drag image on entry. Keep the row in a
// mouse-transparent panel and let AppKit handle the URL and drop feedback.
struct DragPreview {
    panel: Retained<NSPanel>,
    grab: NSPoint,
}

impl DragPreview {
    fn new(source: &NSView, grab: NSPoint) -> Self {
        let mtm = source.mtm();
        let bounds = rect(0., 0., 192., 40.);
        // Keep the pointer inside the compact row even when grabbed at the far edge.
        let size = source.bounds().size;
        let grab = NSPoint::new(
            grab.x * bounds.size.width / size.width,
            grab.y * bounds.size.height / size.height,
        );
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            bounds,
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: the drag source owns this panel for the session.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setIgnoresMouseEvents(true);
        panel.setHidesOnDeactivate(false);
        panel.setExcludedFromWindowsMenu(true);
        panel.setLevel(NSFloatingWindowLevel + 1);
        panel.setAlphaValue(0.92);
        let view = app_row(mtm, bounds, &NSBundle::mainBundle().bundlePath(), true);
        panel.setContentView(Some(&view));
        Self { panel, grab }
    }

    fn follow(&self) {
        let cursor = NSEvent::mouseLocation();
        self.panel
            .setFrameOrigin(NSPoint::new(cursor.x - self.grab.x, cursor.y - self.grab.y));
    }
}

impl Drop for DragPreview {
    fn drop(&mut self) {
        self.panel.orderOut(None);
    }
}

fn drag_item(bounds: NSRect) -> Retained<NSDraggingItem> {
    let bundle = NSBundle::mainBundle();
    let url = bundle.bundleURL();
    let item = NSDraggingItem::initWithPasteboardWriter(
        NSDraggingItem::alloc(),
        ProtocolObject::from_ref(&*url),
    );
    // SAFETY: nil explicitly hides the system-managed image.
    unsafe { item.setDraggingFrame_contents(bounds, None) };
    item
}

define_class!(
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = std::cell::RefCell<Option<DragPreview>>]
    struct QuickCropDragSource;

    unsafe impl NSObjectProtocol for QuickCropDragSource {}

    impl QuickCropDragSource {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _: Option<&NSEvent>) -> bool { true }

        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::openHandCursor());
        }

        // Consume the press here so dragging the card never moves its window.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _: &NSEvent) {}

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let grab = self.convertPoint_fromView(event.locationInWindow(), None);
            let preview = DragPreview::new(self, grab);
            preview.follow();
            preview.panel.orderFrontRegardless();
            self.ivars().replace(Some(preview));
            let item = drag_item(self.bounds());
            self.beginDraggingSessionWithItems_event_source(
                &NSArray::from_retained_slice(&[item]), event, ProtocolObject::from_ref(self)
            );
        }
    }

    unsafe impl NSDraggingSource for QuickCropDragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn mask(&self, _: &NSDraggingSession, _: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy | NSDragOperation::Link | NSDragOperation::Generic
        }

        #[unsafe(method(draggingSession:movedToPoint:))]
        fn moved(&self, _: &NSDraggingSession, _: NSPoint) {
            if let Some(preview) = self.ivars().borrow().as_ref() {
                preview.follow();
            }
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _: &NSDraggingSession, _: NSPoint, operation: NSDragOperation) {
            self.ivars().take();
            // A drop doesn't imply access. Keep the card for a cancelled drag.
            if !operation.is_empty() && let Some(window) = self.window() {
                window.orderOut(None);
            }
        }
    }
);

pub struct PermissionGuide(Retained<NSPanel>, Retained<NSTimer>);

impl Drop for PermissionGuide {
    fn drop(&mut self) {
        self.1.invalidate();
        self.0.orderOut(None);
    }
}

impl PermissionGuide {
    pub fn show() -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let path = NSBundle::mainBundle().bundlePath();
        // Bare cargo binaries have no .app to drag. Use the system prompt instead.
        if !path.to_string().to_ascii_lowercase().ends_with(".app") {
            if !CGRequestScreenCaptureAccess() {
                super::open_permission_settings();
            }
            return None;
        }
        super::open_permission_settings();
        let panel = Self::panel(mtm, &path);
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        if app.isHidden() {
            app.unhideWithoutActivation();
        }
        panel.orderFrontRegardless();
        // System Settings can take a moment to launch or switch panes.
        let guide = panel.clone();
        let follow = block2::RcBlock::new(move |timer: std::ptr::NonNull<NSTimer>| {
            if !guide.isVisible() {
                // SAFETY: the main run loop owns the timer during its callback.
                unsafe { timer.as_ref() }.invalidate();
            } else if let Some(origin) = settings_anchor(mtm)
                && guide.frame().origin != origin
            {
                guide.setFrameOrigin(origin);
            }
        });
        // SAFETY: created and invalidated on the main thread.
        let timer =
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.4, true, &follow) };
        Some(Self(panel, timer))
    }

    fn panel(mtm: MainThreadMarker, path: &NSString) -> Retained<NSPanel> {
        let bounds = rect(0., 0., WIDTH, HEIGHT);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            bounds,
            NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: PermissionGuide owns the panel.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitle(&NSString::from_str(t(
            "QuickCrop · Quyền ghi màn hình",
            "QuickCrop · Screen Recording",
        )));
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setHidesOnDeactivate(false);
        panel.setLevel(NSFloatingWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        panel.setExcludedFromWindowsMenu(true);

        let content = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        let surface = rounded(
            &content,
            16.,
            &NSColor::colorWithSRGBRed_green_blue_alpha(0.18, 0.175, 0.18, 0.99),
        );
        arrow(&surface);
        label(
            &content,
            rect(101., 72., 423., 19.),
            t(
                "Kéo QuickCrop vào danh sách trên để cho phép chụp màn hình",
                "Drag QuickCrop to the list above to allow screenshots",
            ),
            false,
            mtm,
        );
        let back = NSString::from_str(t("Đóng hướng dẫn", "Dismiss guide"));
        if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str("chevron.left"),
            Some(&back),
        ) {
            // SAFETY: NSPanel inherits orderOut: from NSWindow and owns the button.
            let button = unsafe {
                NSButton::buttonWithImage_target_action(
                    &image,
                    Some(&panel),
                    Some(objc2::sel!(orderOut:)),
                    mtm,
                )
            };
            button.setBordered(false);
            button.setContentTintColor(Some(&NSColor::whiteColor()));
            button.setFrame(rect(18., 27., 28., 28.));
            button.setToolTip(Some(&back));
            rounded(&button, 14., &NSColor::colorWithWhite_alpha(1., 0.07));
            content.addSubview(&button);
        }
        let row = rect(62., 20., WIDTH - 74., 42.);
        let card = app_row(mtm, row, path, false);
        content.addSubview(&card);
        let source = QuickCropDragSource::alloc(mtm).set_ivars(Default::default());
        // SAFETY: the transparent drag source inherits NSView's initializer.
        let source: Retained<QuickCropDragSource> =
            unsafe { msg_send![super(source), initWithFrame: card.bounds()] };
        card.addSubview(&source);
        panel.setContentView(Some(&content));
        if let Some(origin) = settings_anchor(mtm) {
            panel.setFrameOrigin(origin);
        } else if let Some(screen) = NSScreen::screens(mtm)
            .iter()
            .find(|s| super::screen_id(s) == super::display_under_cursor())
            .or_else(|| NSScreen::mainScreen(mtm))
        {
            let frame = screen.visibleFrame();
            panel.setFrameOrigin(NSPoint::new(
                frame.origin.x + (frame.size.width - WIDTH) / 2.,
                frame.origin.y + 16.,
            ));
        }
        panel
    }
}

const WIDTH: f64 = 532.;
const HEIGHT: f64 = 110.;

fn app_row(mtm: MainThreadMarker, row: NSRect, path: &NSString, compact: bool) -> Retained<NSView> {
    let card = NSView::initWithFrame(NSView::alloc(mtm), row);
    let border = rounded(
        &card,
        8.,
        &NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.157, 0.16, 1.),
    );
    border.setBorderWidth(1.);
    border.setBorderColor(Some(&NSColor::colorWithWhite_alpha(1., 0.11).CGColor()));
    let icon = NSWorkspace::sharedWorkspace().iconForFile(path);
    let tile = NSImageView::imageViewWithImage(&icon, mtm);
    tile.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    let side = if compact { 24. } else { 32. };
    tile.setFrame(rect(6., (row.size.height - side) / 2., side, side));
    card.addSubview(&tile);
    let x = side + 10.;
    label(
        &card,
        rect(
            x,
            (row.size.height - 20.) / 2.,
            row.size.width - x - 6.,
            19.,
        ),
        "QuickCrop",
        !compact,
        mtm,
    );
    card
}

fn rounded(view: &NSView, radius: f64, color: &NSColor) -> Retained<CALayer> {
    view.setWantsLayer(true);
    let layer = view.layer().expect("layer-backed view");
    layer.setCornerRadius(radius);
    layer.setBackgroundColor(Some(&color.CGColor()));
    layer
}

fn label(parent: &NSView, frame: NSRect, text: &str, bold: bool, mtm: MainThreadMarker) {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    let font = if bold {
        NSFont::boldSystemFontOfSize(13.)
    } else {
        NSFont::systemFontOfSize(13.)
    };
    field.setFont(Some(&font));
    field.setTextColor(Some(&NSColor::colorWithWhite_alpha(
        1.,
        if bold { 0.96 } else { 0.83 },
    )));
    field.setFrame(frame);
    parent.addSubview(&field);
}

fn arrow(parent: &CALayer) {
    let shape = CAShapeLayer::layer();
    let path = CGMutablePath::new();
    // SAFETY: null selects the identity transform. Only this function mutates the path.
    unsafe {
        CGMutablePath::move_to_point(Some(&path), std::ptr::null(), 14., 29.);
        for (x, y) in [
            (26., 16.),
            (19., 16.),
            (19., 2.),
            (9., 2.),
            (9., 16.),
            (2., 16.),
        ] {
            CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), x, y);
        }
    }
    CGMutablePath::close_subpath(Some(&path));
    shape.setFrame(rect(68., 68., 28., 31.));
    shape.setPath(Some(&path));
    shape.setFillColor(Some(&NSColor::systemBlueColor().CGColor()));
    shape.setStrokeColor(Some(&NSColor::whiteColor().CGColor()));
    shape.setLineWidth(2.);
    shape.setLineJoin(unsafe { kCALineJoinRound });
    parent.addSublayer(&shape);
    if !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
        let bounce = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(
            "transform.translation.y",
        )));
        // SAFETY: a translation animation takes numeric values in points.
        unsafe {
            bounce.setFromValue(Some(&NSNumber::numberWithDouble(-2.)));
            bounce.setToValue(Some(&NSNumber::numberWithDouble(2.)));
            bounce.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(
                kCAMediaTimingFunctionEaseInEaseOut,
            )));
        }
        bounce.setDuration(0.72);
        bounce.setAutoreverses(true);
        bounce.setRepeatCount(f32::INFINITY);
        shape.addAnimation_forKey(&bounce, Some(&NSString::from_str("guide")));
    }
}

// Window metadata lets us align the card before screen capture has been granted.
fn settings_anchor(mtm: MainThreadMarker) -> Option<NSPoint> {
    let pid = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
        "com.apple.systempreferences",
    ))
    .firstObject()?
    .processIdentifier();
    let screens = NSScreen::screens(mtm);
    let top = screens.firstObject()?.frame().size.height;
    let windows = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0)?;
    // SAFETY: Core Graphics returns dictionaries keyed by CFString with CFType values.
    let windows = unsafe { windows.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    for info in windows.iter() {
        if info
            .get(unsafe { kCGWindowOwnerPID })
            .and_then(|v| v.downcast_ref::<CFNumber>()?.as_i64())
            != Some(i64::from(pid))
        {
            continue;
        }
        let bounds = info.get(unsafe { kCGWindowBounds })?;
        let mut frame = NSRect::default();
        // SAFETY: bounds is a Core Graphics rectangle dictionary and frame is writable.
        if !unsafe {
            CGRectMakeWithDictionaryRepresentation(
                Some(bounds.downcast_ref::<CFDictionary>()?),
                &mut frame,
            )
        } || frame.size.width < WIDTH
            || frame.size.height < 360.
        {
            continue;
        }
        let x = frame.origin.x + frame.size.width - WIDTH - 10.;
        let y = top - frame.origin.y - frame.size.height + 76.;
        let screen = screens.iter().find(|s| {
            objc2_core_graphics::CGRectContainsPoint(
                s.frame(),
                NSPoint::new(x + WIDTH / 2., y + HEIGHT / 2.),
            )
        })?;
        let visible = screen.visibleFrame();
        return Some(NSPoint::new(
            x.clamp(
                visible.origin.x,
                visible.origin.x + (visible.size.width - WIDTH).max(0.),
            ),
            y.clamp(
                visible.origin.y,
                visible.origin.y + (visible.size.height - HEIGHT).max(0.),
            ),
        ));
    }
    None
}
