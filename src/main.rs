#![cfg_attr(windows, windows_subsystem = "windows")]

mod annotate;
mod app;
mod gpu;
mod lang;
mod output;
mod overlay;
mod pane;
mod platform;
mod settings;
mod settings_ui;
mod settings_window;
mod tray_icons;
mod update;
#[cfg(target_os = "macos")]
mod warmup;

#[cfg(feature = "tools")]
use egui::{Pos2, Rect, pos2, vec2};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        #[cfg(feature = "tools")]
        ["--demo", input, out_dir] => demo(input, out_dir),
        #[cfg(not(feature = "tools"))]
        ["--demo" | "--bench" | "--bench-pipeline", ..] => {
            Err("Build with --features tools to use this command".into())
        }
        ["--version" | "-V"] => {
            println!("QuickCrop {}", update::VERSION);
            Ok(())
        }
        ["--ocr", input] => ocr(input),
        #[cfg(target_os = "macos")]
        ["--ocr-warmup"] => warmup::run(),
        ["--ocr-languages"] => {
            println!("{}", platform::ocr_languages().join(" "));
            Ok(())
        }
        #[cfg(feature = "tools")]
        ["--bench-pipeline"] => bench_pipeline(),
        #[cfg(feature = "tools")]
        ["--bench", count] => app::run(count.parse().unwrap_or(3), false),
        #[cfg(feature = "tools")]
        ["--bench", count, "--settings"] => app::run(count.parse().unwrap_or(3), true),
        ["--launch-at-login", wanted] => launch_at_login(wanted),
        ["--after-update"] => {
            // The old instance holds the other end until it exits.
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            app::run(0, false)
        }
        ["--settings"] => app::run(0, true),
        // Finder and `open` may pass arguments of their own.
        _ => app::run(0, false),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// `on`, `off` or `status`.
fn launch_at_login(wanted: &str) -> Result<(), String> {
    if wanted != "status" {
        platform::set_launch_at_login(wanted == "on")?;
    }
    println!("{}", platform::launches_at_login());
    Ok(())
}

fn ocr(input: &str) -> Result<(), String> {
    let png = std::fs::read(input).map_err(|e| e.to_string())?;
    println!("{}", platform::recognize_text(&png)?);
    Ok(())
}

/// Render the editor and an export from a PNG, without touching the screen.
#[cfg(feature = "tools")]
fn demo(input: &str, out_dir: &str) -> Result<(), String> {
    let source = image::open(input).map_err(|e| e.to_string())?.into_rgba8();
    let (width, height) = source.dimensions();
    let bgra = source
        .pixels()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let mut gpu = gpu::Gpu::new()?;
    let frame = platform::Frame {
        width,
        height,
        bgra,
    };
    let mut painter = gpu.painter();
    let images = gpu.upload(&mut painter, &gpu::Prepared::new(frame, width));
    let (w, h) = (width as f32, height as f32);
    let crop = Rect::from_min_max(pos2(w * 0.03, h * 0.05), pos2(w * 0.97, h * 0.9)).round();

    let mut overlay = overlay::Overlay::new(images.screen.0, images.screen.1, images.size);
    overlay.edit(crop);
    overlay.tool = overlay::Tool::Arrow;
    for shape in annotate::samples(w, h) {
        overlay.doc.push(shape);
    }
    let ctx = painter.ctx.clone();
    let mut render = |overlay: &mut overlay::Overlay, pointer: Pos2| {
        let mut last = Err("nothing rendered".to_string());
        // The first pass only measures the toolbar.
        for _ in 0..3 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h) / 2.0)),
                max_texture_side: Some(gpu.max_texture_side()),
                events: vec![egui::Event::PointerMoved(pointer)],
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(2.0);
            let (output, _) = overlay.run(&ctx, input);
            if let Some((region, tx)) = overlay.request_pixels() {
                tx.send(gpu.read_crop(&images, region)?.read()).unwrap();
            }
            last = gpu.snapshot(&mut painter, output, [width, height]);
        }
        last
    };
    let mut waiting = overlay::Overlay::new(images.screen.0, images.screen.1, images.size);
    let select = render(&mut waiting, pos2(w * 0.2, h * 0.2))?;
    waiting.selection =
        Some(Rect::from_min_max(pos2(w * 0.12, h * 0.25), pos2(w * 0.88, h * 0.71)).round());
    let selection = render(&mut waiting, pos2(w * 0.44, h * 0.355))?;
    overlay.select(0);
    let hover = render(&mut overlay, pos2(w * 0.1875, h * 0.2875))?;
    overlay.select(3);
    let editor = render(&mut overlay, pos2(w * 0.195, h * 0.05))?;
    let mut framed = overlay::Overlay::new(images.screen.0, images.screen.1, images.size);
    framed.edit_framed();
    let framed = render(&mut framed, pos2(5.0, 5.0))?;
    let mut measuring = overlay::Overlay::new(images.screen.0, images.screen.1, images.size);
    measuring.edit(crop);
    measuring.toggle_ruler(&ctx, 2.);
    let ruler = render(&mut measuring, pos2(w * 0.25, h * 0.25))?;
    let mut settings_images = Vec::new();
    for (name, lang, about) in [
        ("settings-vi.png", lang::Lang::Vi, false),
        ("about-vi.png", lang::Lang::Vi, true),
        ("about-en.png", lang::Lang::En, true),
        ("settings-en.png", lang::Lang::En, false),
    ] {
        lang::set(lang);
        let recording = (lang == lang::Lang::En).then_some(settings::Command::Screen);
        let state = settings_ui::SettingsUi {
            about,
            recording,
            can_capture: recording.is_none(),
            ..Default::default()
        };
        let folder =
            recording.map(|_| "/Users/me/Some very long folder name for screenshots".into());
        let mut values = settings::Settings::default();
        values.lang = recording.map(|_| lang);
        values.folder = folder;
        let size = settings_ui::SIZE;
        let mut image = None;
        for _ in 0..2 {
            let mut input = egui::RawInput {
                events: vec![egui::Event::PointerGone],
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                max_texture_side: Some(gpu.max_texture_side()),
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(2.0);
            let output = ctx.run_ui(input, |ui| {
                state.ui(ui, &values);
            });
            image =
                Some(gpu.snapshot(&mut painter, output, [size.x as u32 * 2, size.y as u32 * 2])?);
        }
        settings_images.extend(image.map(|i| (name, i)));
    }
    let dir = std::path::Path::new(out_dir);
    let save =
        |name: &str, image: image::RgbaImage| image.save(dir.join(name)).map_err(|e| e.to_string());
    for (name, image) in settings_images {
        save(name, image)?;
    }
    save("tray.png", tray_preview())?;
    save("framed.png", framed)?;
    save("select.png", select)?;
    save("selection.png", selection)?;
    save("hover.png", hover)?;
    save("editor.png", editor)?;
    save("ruler.png", ruler)?;
    save(
        "export.png",
        gpu.export(&images, crop, &overlay.doc.shapes)?,
    )
}

/// Every menu bar icon on the first row, then the change to "copied" step by step.
#[cfg(feature = "tools")]
fn tray_preview() -> image::RgbaImage {
    use tray_icons::{SIZE, TrayImage::*, blend};
    let still = [Idle, Copied, Saved, Working, Nothing].map(|i| i.rgba());
    let steps = (0..10).map(|i| blend(Idle, Copied, i as f32 / 9.0));
    let steps = steps.enumerate().map(|(i, icon)| (i + 10, icon));
    let background = image::Rgba([85, 105, 150, 255]);
    let mut sheet = image::RgbaImage::from_pixel(SIZE * 10, SIZE * 2, background);
    for (cell, icon) in still.into_iter().enumerate().chain(steps) {
        let (left, top) = (cell as u32 % 10 * SIZE, cell as u32 / 10 * SIZE);
        for (i, alpha) in icon.iter().skip(3).step_by(4).enumerate() {
            let (x, y) = (i as u32 % SIZE, i as u32 / SIZE);
            for c in &mut sheet.get_pixel_mut(left + x, top + y).0[..3] {
                *c += ((255 - *c) as u32 * *alpha as u32 / 255) as u8;
            }
        }
    }
    sheet
}

/// Time the capture and full-frame export without ever saving or copying pixels.
#[cfg(feature = "tools")]
fn bench_pipeline() -> Result<(), String> {
    use std::time::Instant;
    let mut gpu = gpu::Gpu::new()?;
    let mut painter = gpu.painter();
    let display = if platform::has_capture_permission() {
        Some((
            platform::query_displays()?,
            platform::main_display().ok_or("no display")?,
        ))
    } else {
        println!("No screen recording permission. Using synthetic 4K input for export only.");
        None
    };
    for run in 1..=6 {
        let start = Instant::now();
        let frame = match &display {
            Some((screens, id)) => platform::with_pool(|| platform::capture_display(screens, *id))?,
            None => platform::Frame {
                width: 3840,
                height: 2160,
                bgra: vec![128; 3840 * 2160 * 4],
            },
        };
        let capture = start.elapsed();
        let (w, h) = (frame.width, frame.height);
        let images = gpu.upload(&mut painter, &gpu::Prepared::new(frame, w));
        let crop = Rect::from_min_size(Pos2::ZERO, images.size);
        let start = Instant::now();
        let pending = gpu.submit_export(&images, crop, &[])?;
        let submit = start.elapsed();
        let result = std::thread::spawn(move || pending.read())
            .join()
            .map_err(|_| "readback thread failed")??;
        let total = start.elapsed();
        assert_eq!(result.dimensions(), (w, h));
        let source = if display.is_some() {
            "capture"
        } else {
            "synthetic"
        };
        println!("{run} {w}x{h} {source} {capture:.2?}, submit {submit:.2?}, export {total:.2?}");
        gpu.release(&mut painter, images);
    }
    Ok(())
}
