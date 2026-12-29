//! User settings persisted through the platform store.

use std::path::PathBuf;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

use crate::lang::{Lang, t};

/// What a global shortcut or menu item starts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Region,
    Screen,
    Ocr,
    /// Edit the image on the clipboard.
    Clipboard,
}

impl Command {
    pub const ALL: [Command; 4] = [
        Command::Region,
        Command::Screen,
        Command::Ocr,
        Command::Clipboard,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Command::Region => "region",
            Command::Screen => "screen",
            Command::Ocr => "ocr",
            Command::Clipboard => "clipboard",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Command::Region => t("Chụp một vùng", "Capture area"),
            Command::Screen => t("Chụp toàn màn hình", "Capture full screen"),
            Command::Ocr => t("Chép chữ từ màn hình (OCR)", "Copy text from screen (OCR)"),
            Command::Clipboard => t("Sửa ảnh từ clipboard", "Edit image from clipboard"),
        }
    }
}

/// Where settings are kept.
pub trait Store {
    fn get(&self, key: &str) -> Option<String>;
    /// `None` removes the value, going back to the default.
    fn set(&mut self, key: &str, value: Option<&str>);
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub lang: Option<Lang>,
    /// In the order of `Command::ALL`.
    shortcuts: [Option<HotKey>; 4],
    /// Where screenshots are saved; the desktop unless chosen otherwise.
    pub folder: Option<PathBuf>,
}

/// Why a shortcut could not be set.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    UsedBy(Command),
    BySystem,
}

impl Default for Settings {
    fn default() -> Self {
        let key = |mods, code| Some(HotKey::new(Some(mods), code));
        let shortcuts = if cfg!(target_os = "macos") {
            let mods = Modifiers::SHIFT | Modifiers::META;
            [key(mods, Code::Digit2), None, key(mods, Code::Digit1), None]
        } else {
            [
                key(Modifiers::empty(), Code::PrintScreen),
                key(Modifiers::SHIFT, Code::PrintScreen),
                key(Modifiers::CONTROL, Code::PrintScreen),
                None,
            ]
        };
        Self {
            lang: None,
            shortcuts,
            folder: None,
        }
    }
}

impl Settings {
    pub fn load(store: &dyn Store) -> Self {
        let lang = match store.get("language").as_deref() {
            Some("en") => Some(Lang::En),
            Some("vi") => Some(Lang::Vi),
            _ => None,
        };
        let mut settings = Self {
            lang,
            ..Self::default()
        };
        for (i, command) in Command::ALL.into_iter().enumerate() {
            if let Some(text) = store.get(&format!("shortcut.{}", command.id())) {
                // An empty value means the user removed the shortcut.
                settings.shortcuts[i] = text.parse().ok();
            }
        }
        settings.folder = store.get("folder").map(PathBuf::from);
        settings
    }

    pub fn save(&self, store: &mut dyn Store) {
        let defaults = Self::default();
        store.set(
            "language",
            self.lang.map(|lang| match lang {
                Lang::Vi => "vi",
                Lang::En => "en",
            }),
        );
        for (i, command) in Command::ALL.into_iter().enumerate() {
            let text = self.shortcuts[i].map(|k| k.to_string()).unwrap_or_default();
            let changed = self.shortcuts[i] != defaults.shortcuts[i];
            store.set(
                &format!("shortcut.{}", command.id()),
                changed.then_some(text.as_str()),
            );
        }
        let folder = self.folder.as_ref().map(|f| f.to_string_lossy());
        store.set("folder", folder.as_deref());
    }

    pub fn save_folder(&self) -> PathBuf {
        let desktop = || {
            dirs::desktop_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_default()
        };
        self.folder.clone().unwrap_or_else(desktop)
    }

    pub fn shortcut(&self, command: Command) -> Option<HotKey> {
        self.shortcuts[command as usize]
    }

    /// Give a command a shortcut, or none. Fails with the command already using it.
    pub fn assign(&mut self, command: Command, key: Option<HotKey>) -> Result<(), Command> {
        let used = |c: &Command| *c != command && key.is_some() && self.shortcut(*c) == key;
        if let Some(other) = Command::ALL.into_iter().find(used) {
            return Err(other);
        }
        self.shortcuts[command as usize] = key;
        Ok(())
    }

    /// Like `assign`, but undone if `refused` reports that the system would not
    /// take the new shortcut. `refused` is told about the settings to put in place.
    pub fn try_assign(
        &mut self,
        command: Command,
        key: Option<HotKey>,
        mut refused: impl FnMut(&Settings) -> Vec<Command>,
    ) -> Result<(), Refusal> {
        let before = self.clone();
        self.assign(command, key).map_err(Refusal::UsedBy)?;
        if refused(self).contains(&command) {
            *self = before;
            refused(self);
            return Err(Refusal::BySystem);
        }
        Ok(())
    }

    /// Reset all shortcuts together, restoring the previous bindings on refusal.
    pub fn try_reset_shortcuts(
        &mut self,
        mut register: impl FnMut(&Settings) -> Vec<Command>,
    ) -> Result<(), Command> {
        let previous = self.shortcuts;
        self.shortcuts = Self::default().shortcuts;
        if let Some(&conflict) = register(self).first() {
            self.shortcuts = previous;
            register(self);
            return Err(conflict);
        }
        Ok(())
    }

    pub fn command_for(&self, hotkey_id: u32) -> Option<Command> {
        let matches = |c: &Command| self.shortcut(*c).is_some_and(|k| k.id() == hotkey_id);
        Command::ALL.into_iter().find(matches)
    }
}

/// Reserved only while the tray icon is hidden.
pub fn settings_key() -> HotKey {
    let main = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    HotKey::new(Some(main | Modifiers::ALT | Modifiers::SHIFT), Code::KeyK)
}

/// Whether a key combination is safe to grab from every other app.
pub fn is_usable(mods: Modifiers, code: Code) -> bool {
    let name = code.to_string();
    let function = name
        .strip_prefix('F')
        .is_some_and(|n| n.parse::<u8>().is_ok());
    code == Code::PrintScreen
        || function
        || mods.intersects(Modifiers::META | Modifiers::CONTROL | Modifiers::ALT)
}

/// How a shortcut is written in menus, like ⇧⌘2.
pub fn shortcut_label(key: HotKey) -> String {
    let mut text = String::new();
    #[cfg(not(target_os = "macos"))]
    let labels = [
        (Modifiers::CONTROL, "Ctrl+"),
        (Modifiers::ALT, "Alt+"),
        (Modifiers::SHIFT, "Shift+"),
        (Modifiers::META, "Super+"),
    ];
    #[cfg(target_os = "macos")]
    let labels = [
        (Modifiers::CONTROL, "⌃"),
        (Modifiers::ALT, "⌥"),
        (Modifiers::SHIFT, "⇧"),
        (Modifiers::META, "⌘"),
    ];
    for (modifier, symbol) in labels {
        if key.mods.contains(modifier) {
            text.push_str(symbol);
        }
    }
    let name = key.key.to_string();
    let short = name
        .strip_prefix("Digit")
        .or_else(|| name.strip_prefix("Key"))
        .unwrap_or(&name);
    text.push_str(match short {
        "PrintScreen" => "PrtSc",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Backslash" => "\\",
        "Backquote" => "`",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        other => other,
    });
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Memory(HashMap<String, String>);

    impl Store for Memory {
        fn get(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set(&mut self, key: &str, value: Option<&str>) {
            match value {
                Some(v) => self.0.insert(key.into(), v.into()),
                None => self.0.remove(key),
            };
        }
    }

    #[test]
    fn explicit_languages_and_automatic_are_distinct() {
        let mut store = Memory::default();
        for lang in [None, Some(Lang::Vi), Some(Lang::En), None] {
            Settings {
                lang,
                ..Default::default()
            }
            .save(&mut store);
            assert_eq!(Settings::load(&store).lang, lang);
        }
        assert!(!store.0.contains_key("language"));
    }

    #[test]
    fn settings_survive_a_restart() {
        let mut store = Memory::default();
        Settings::default().save(&mut store);
        assert!(store.0.is_empty(), "defaults are not written");
        assert_eq!(Settings::load(&store), Settings::default());

        let mut s = Settings {
            lang: Some(Lang::En),
            folder: Some("/tmp/x y".into()),
            ..Default::default()
        };
        s.assign(Command::Region, None).unwrap();
        for (command, mods, code) in [
            (Command::Screen, Modifiers::empty(), Code::F6),
            (
                Command::Ocr,
                Modifiers::META | Modifiers::ALT,
                Code::BracketLeft,
            ),
        ] {
            s.assign(command, Some(HotKey::new(Some(mods), code)))
                .unwrap();
        }
        s.save(&mut store);
        assert_eq!(Settings::load(&store), s);
        s.try_reset_shortcuts(|_| vec![]).unwrap();
        s.save(&mut store);
        assert_eq!(
            Settings::load(&store).shortcuts,
            Settings::default().shortcuts
        );
    }

    #[test]
    fn failed_reset_restores_all_bindings() {
        let mut settings = Settings::default();
        settings.assign(Command::Region, None).unwrap();
        settings
            .assign(Command::Screen, Some(HotKey::new(None, Code::F6)))
            .unwrap();
        let before = settings.clone();
        let mut attempts = Vec::new();
        let result = settings.try_reset_shortcuts(|wanted| {
            attempts.push(wanted.clone());
            if wanted == &before {
                vec![]
            } else {
                vec![Command::Region]
            }
        });
        assert_eq!(result, Err(Command::Region));
        assert_eq!(attempts, vec![Settings::default(), before.clone()]);
        assert_eq!(settings, before);
    }

    #[test]
    fn a_shortcut_belongs_to_one_command() {
        let mut s = Settings::default();
        let region = s.shortcut(Command::Region);
        assert_eq!(s.assign(Command::Ocr, region), Err(Command::Region));
        assert_eq!(
            s,
            Settings::default(),
            "a refused change leaves everything alone"
        );
        assert_eq!(s.assign(Command::Region, region), Ok(()));
        assert_eq!(s.command_for(region.unwrap().id()), Some(Command::Region));
        s.assign(Command::Region, None).unwrap();
        assert_eq!(
            s.assign(Command::Screen, None),
            Ok(()),
            "several commands may have none"
        );
        assert_eq!(s.command_for(region.unwrap().id()), None);
    }

    #[test]
    fn a_refused_shortcut_brings_the_old_one_back() {
        let mut s = Settings::default();
        let new = Some(HotKey::new(Some(Modifiers::ALT), Code::KeyS));
        let mut active = Vec::new();
        let result = s.try_assign(Command::Region, new, |wanted| {
            active.push(wanted.shortcut(Command::Region));
            if wanted.shortcut(Command::Region) == new {
                vec![Command::Region]
            } else {
                vec![]
            }
        });
        assert_eq!(result, Err(Refusal::BySystem));
        assert_eq!(s, Settings::default());
        assert_eq!(
            active.last(),
            Some(&s.shortcut(Command::Region)),
            "the old one is active again"
        );

        // Trouble with some other shortcut does not matter here.
        assert_eq!(
            s.try_assign(Command::Region, new, |_| vec![Command::Ocr]),
            Ok(())
        );
        assert_eq!(s.shortcut(Command::Region), new);
        let taken = s.try_assign(Command::Ocr, new, |_| panic!("nothing to register"));
        assert_eq!(taken, Err(Refusal::UsedBy(Command::Region)));
    }

    #[test]
    fn capture_defaults_are_distinct_and_recordable() {
        let defaults = Settings::default();
        let labels = if cfg!(target_os = "macos") {
            ["⇧⌘2", "", "⇧⌘1", ""]
        } else {
            ["PrtSc", "Shift+PrtSc", "Ctrl+PrtSc", ""]
        };
        for (command, label) in Command::ALL.into_iter().zip(labels) {
            let key = defaults.shortcut(command);
            assert_eq!(key.map(shortcut_label).unwrap_or_default(), label);
            if let Some(key) = key {
                assert!(is_usable(key.mods, key.key));
                assert_eq!(defaults.command_for(key.id()), Some(command));
                assert_eq!(key.to_string().parse::<HotKey>().unwrap(), key);
            }
        }
    }

    #[test]
    fn shortcut_rules_and_labels() {
        assert!(!is_usable(Modifiers::empty(), Code::KeyA));
        assert!(
            !is_usable(Modifiers::SHIFT, Code::KeyA),
            "that is just typing"
        );
        assert!(is_usable(Modifiers::ALT, Code::KeyA) && is_usable(Modifiers::empty(), Code::F13));
        let label = |mods, code| shortcut_label(HotKey::new(Some(mods), code));
        assert_eq!(
            label(Modifiers::SHIFT | Modifiers::META, Code::Digit2),
            if cfg!(target_os = "macos") {
                "⇧⌘2"
            } else {
                "Shift+Super+2"
            }
        );
        assert_eq!(
            label(Modifiers::CONTROL | Modifiers::ALT, Code::Slash),
            if cfg!(target_os = "macos") {
                "⌃⌥/"
            } else {
                "Ctrl+Alt+/"
            }
        );
    }
}
