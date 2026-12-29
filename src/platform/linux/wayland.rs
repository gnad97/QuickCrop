//! Wayland delegates screen access and global shortcuts to the desktop.
use super::Frame;
use crate::settings::Command;
use ashpd::desktop::{
    ResponseError,
    global_shortcuts::{GlobalShortcuts, NewShortcut},
    screenshot::Screenshot,
};
use futures_lite::StreamExt;
use image::{ImageDecoder, ImageReader};
use std::{fs::File, io::BufReader, path::Path};

pub fn portal_capture(max_side: usize) -> Result<Option<Frame>, String> {
    let response = futures_lite::future::block_on(async {
        Screenshot::request()
            .interactive(false)
            .send()
            .await?
            .response()
    });
    let shot = match response {
        Ok(shot) => shot,
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
        Err(e) => return Err(format!("Screenshot portal: {e}")),
    };
    let path = url::Url::parse(shot.uri().as_str())
        .ok()
        .and_then(|uri| uri.to_file_path().ok())
        .ok_or("Invalid screenshot URI")?;
    // The portal owns the file. Never unlink an arbitrary returned path.
    read_png(&path, max_side).map(Some)
}

fn read_png(path: &Path, max_side: usize) -> Result<Frame, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let reader = ImageReader::with_format(BufReader::new(file), image::ImageFormat::Png);
    let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    if width.max(height) as usize > max_side
        || u64::from(width) * u64::from(height) > 64 * 1024 * 1024
    {
        return Err("Screenshot too large".into());
    }
    let mut bgra = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| e.to_string())?
        .into_rgba8()
        .into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(Frame {
        width,
        height,
        bgra,
    })
}

pub async fn portal_shortcuts(
    run: impl Fn(Command),
    update: impl Fn([String; 4]),
) -> ashpd::Result<()> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(Default::default()).await?;
    let mut events = portal.receive_activated().await?;
    let keys = Command::ALL.map(|cmd| {
        let trigger = match cmd {
            Command::Region => Some("Print"),
            Command::Screen => Some("SHIFT+Print"),
            Command::Ocr => Some("CTRL+Print"),
            Command::Clipboard => None,
        };
        NewShortcut::new(cmd.id(), cmd.label()).preferred_trigger(trigger)
    });
    let bound = portal
        .bind_shortcuts(&session, &keys, None, Default::default())
        .await?
        .response()?;
    update(Command::ALL.map(|cmd| {
        bound
            .shortcuts()
            .iter()
            .find(|s| s.id() == cmd.id())
            .map(|s| s.trigger_description().to_string())
            .unwrap_or_default()
    }));
    while let Some(event) = events.next().await {
        if let Some(cmd) = Command::ALL
            .into_iter()
            .find(|cmd| cmd.id() == event.shortcut_id())
        {
            run(cmd);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portal_png_checks_bounds_and_preserves_colors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test image.png");
        image::RgbaImage::from_pixel(3, 2, image::Rgba([7, 171, 80, 255]))
            .save(&path)
            .unwrap();
        assert!(read_png(&path, 2).is_err());
        let frame = read_png(&path, 3).unwrap();
        assert_eq!((frame.width, frame.height), (3, 2));
        assert_eq!(frame.bgra, [80, 171, 7, 255].repeat(6));
        assert!(path.exists());
    }
}
