//! Clipboard, files and OCR. Runs off the main thread.

use std::path::{Path, PathBuf};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};

pub fn png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn copy_image(image: RgbaImage) -> Result<(), String> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let data = arboard::ImageData {
        width,
        height,
        bytes: image.into_raw().into(),
    };
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_image(data))
        .map_err(|e| e.to_string())
}

pub fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| e.to_string())
}

pub fn save(image: &RgbaImage, folder: &Path) -> Result<PathBuf, String> {
    let name = chrono::Local::now().format("QuickCrop %Y-%m-%d %H.%M.%S%.3f.png");
    let path = folder.join(name.to_string());
    std::fs::write(&path, png(image)?).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_straight_into_an_existing_folder_only() {
        let folder = std::env::temp_dir().join(format!("quickcrop-test-{}", std::process::id()));
        let image = RgbaImage::from_fn(20, 10, |x, y| image::Rgba([x as u8, y as u8, 7, 255]));
        assert!(save(&image, &folder).is_err());
        assert!(
            !folder.exists(),
            "a missing folder is reported, not created"
        );

        std::fs::create_dir(&folder).unwrap();
        let path = save(&image, &folder).unwrap();
        assert_eq!(path.parent(), Some(folder.as_path()));
        assert_eq!(image::open(&path).unwrap().into_rgba8(), image);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
