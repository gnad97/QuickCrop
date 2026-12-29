//! Interface language. Every text is given in both languages where it is used,
//! so a missing translation does not compile.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Vi,
    En,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::En, Ordering::Relaxed);
}

/// Pick the text for the current language.
pub fn t(vi: &'static str, en: &'static str) -> &'static str {
    if ENGLISH.load(Ordering::Relaxed) {
        en
    } else {
        vi
    }
}

fn from_locale(locale: &str) -> Lang {
    match locale.split(['-', '_', '.', '@', ':']).next() {
        Some(code) if code.eq_ignore_ascii_case("vi") => Lang::Vi,
        _ => Lang::En,
    }
}

#[cfg(target_os = "macos")]
pub fn system() -> Lang {
    objc2_foundation::NSLocale::preferredLanguages()
        .firstObject()
        .map_or(Lang::En, |locale| from_locale(&locale.to_string()))
}

#[cfg(windows)]
pub fn system() -> Lang {
    use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut locale = [0u16; 85];
    // A LANGID with the default sort order is an LCID.
    let len = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage().into(), Some(&mut locale), 0) };
    if len <= 1 {
        return Lang::En;
    }
    from_locale(&String::from_utf16_lossy(&locale[..len as usize - 1]))
}

#[cfg(target_os = "linux")]
pub fn system() -> Lang {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|value| !value.is_empty())
        .map_or(Lang::En, |locale| from_locale(&locale))
}

#[test]
fn language_uses_the_language_tag_not_the_country() {
    for locale in ["vi", "vi-VN", "vi_VN.UTF-8", "VI:en"] {
        assert_eq!(from_locale(locale), Lang::Vi);
    }
    for locale in ["en-VN", "ja_JP", "C", ""] {
        assert_eq!(from_locale(locale), Lang::En);
    }
}
