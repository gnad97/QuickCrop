//! Prepares OCR in the background.
//!
//! macOS compiles the text recognition models for the Neural Engine separately
//! for every build of an app, which takes minutes. Doing it right after the
//! first launch means the user's first OCR does not have to wait. It runs in a
//! child process so the models never count towards the app's own memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use crate::platform::{self, Preferences};
use crate::settings::Store;

/// One short sample per script, most likely first.
const SAMPLES: [&[u8]; 8] = [
    include_bytes!("../assets/ocr-warmup/vi.png"),
    include_bytes!("../assets/ocr-warmup/zh-Hans.png"),
    include_bytes!("../assets/ocr-warmup/ja.png"),
    include_bytes!("../assets/ocr-warmup/ko.png"),
    include_bytes!("../assets/ocr-warmup/ru.png"),
    include_bytes!("../assets/ocr-warmup/th.png"),
    include_bytes!("../assets/ocr-warmup/ar.png"),
    include_bytes!("../assets/ocr-warmup/hi.png"),
];

/// The preference remembering which build OCR was last prepared for.
const PREPARED: &str = "ocr.preparedBuild";

fn this_build() -> Option<String> {
    let modified = std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|m| m.modified())
        .ok()?;
    let stamp = modified.duration_since(UNIX_EPOCH).ok()?.as_millis();
    Some(stamp.to_string())
}

/// Start preparing if this build has not done so. The flag is true while it runs.
pub fn start() -> Arc<AtomicBool> {
    let running = Arc::new(AtomicBool::new(false));
    let build = this_build();
    if build.is_none() || Preferences.get(PREPARED) == build {
        return running;
    }
    let child = std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).arg("--ocr-warmup").spawn());
    if let Ok(mut child) = child {
        running.store(true, Ordering::Relaxed);
        let flag = running.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            flag.store(false, Ordering::Relaxed);
        });
    }
    running
}

/// The child process: recognize every sample, then remember this build.
pub fn run() -> Result<(), String> {
    for sample in SAMPLES {
        platform::recognize_text(sample)?;
    }
    Preferences.set(PREPARED, this_build().as_deref());
    platform::flush_preferences();
    Ok(())
}
