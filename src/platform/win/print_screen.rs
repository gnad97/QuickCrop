//! Windows can reserve PrtSc for Snipping Tool before RegisterHotKey runs.
//! Filter only configured PrtSc combinations, without changing the user's registry.
use crate::settings::{Command, Settings};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use std::{
    cell::{Cell, OnceCell},
    sync::mpsc,
    thread,
};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub struct PrintScreenHook {
    id: u32,
    worker: Option<thread::JoinHandle<()>>,
}

struct Bindings {
    keys: Vec<HotKey>,
    // Keep the original decision for repeats and key-up, even if modifiers change.
    held: Cell<Option<bool>>,
    send: Box<dyn Fn(u32)>,
}

thread_local! {
    static BINDINGS: OnceCell<Bindings> = const { OnceCell::new() };
}

impl PrintScreenHook {
    pub fn install(settings: &Settings, send: impl Fn(u32) + Send + 'static) -> Option<Self> {
        let keys: Vec<_> = Command::ALL
            .into_iter()
            .filter_map(|cmd| settings.shortcut(cmd))
            .filter(|key| key.key == Code::PrintScreen)
            .collect();
        if keys.is_empty() {
            return None;
        }
        // Low-level hooks run on the installing thread. Keep it responsive even
        // when the UI is busy capturing a display or opening a modal dialog.
        let (ready, started) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("PrtSc".into())
            .spawn(move || {
                BINDINGS.with(|slot| {
                    let _ = slot.set(Bindings {
                        keys,
                        held: Cell::new(None),
                        send: Box::new(send),
                    });
                });
                unsafe {
                    let mut msg = MSG::default();
                    // Create the message queue before Drop can post WM_QUIT.
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let Ok(module) = GetModuleHandleW(None) else {
                        return;
                    };
                    let Ok(hook) =
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(filter), Some(module.into()), 0)
                    else {
                        return;
                    };
                    if ready.send(GetCurrentThreadId()).is_ok() {
                        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                            DispatchMessageW(&msg);
                        }
                    }
                    let _ = UnhookWindowsHookEx(hook);
                }
            })
            .ok()?;
        Some(Self {
            id: started.recv().ok()?,
            worker: Some(worker),
        })
    }
}

impl Drop for PrintScreenHook {
    fn drop(&mut self) {
        unsafe {
            if PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)).is_ok()
                && let Some(worker) = self.worker.take()
            {
                let _ = worker.join();
            }
        }
    }
}

impl Bindings {
    fn handle(&self, up: bool, mods: Modifiers) -> bool {
        if up {
            return self.held.take().unwrap_or(false);
        }
        if let Some(consumed) = self.held.get() {
            return consumed;
        }
        let key = self.keys.iter().find(|key| key.mods == mods);
        self.held.set(Some(key.is_some()));
        if let Some(key) = key {
            (self.send)(key.id());
        }
        key.is_some()
    }
}

fn modifiers() -> Modifiers {
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) < 0 };
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::SHIFT, down(VK_SHIFT));
    mods.set(Modifiers::CONTROL, down(VK_CONTROL));
    mods.set(Modifiers::ALT, down(VK_MENU));
    mods.set(Modifiers::META, down(VK_LWIN) || down(VK_RWIN));
    mods
}

unsafe extern "system" fn filter(code: i32, msg: WPARAM, data: LPARAM) -> LRESULT {
    // SAFETY: for HC_ACTION Windows supplies a live KBDLLHOOKSTRUCT.
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        if event.vkCode == u32::from(VK_SNAPSHOT.0)
            && BINDINGS.with(|slot| {
                slot.get()
                    .is_some_and(|b| b.handle(event.flags.contains(LLKHF_UP), modifiers()))
            })
        {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, msg, data) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_exact_bindings_consume_a_whole_press() {
        let settings = Settings::default();
        let (tx, rx) = mpsc::channel();
        let bindings = Bindings {
            keys: Command::ALL
                .into_iter()
                .filter_map(|cmd| settings.shortcut(cmd))
                .collect(),
            held: Cell::new(None),
            send: Box::new(move |id| tx.send(id).unwrap()),
        };
        for cmd in [Command::Region, Command::Screen, Command::Ocr] {
            let key = settings.shortcut(cmd).unwrap();
            assert!(bindings.handle(false, key.mods));
            assert!(bindings.handle(false, Modifiers::ALT));
            assert!(bindings.handle(true, Modifiers::empty()));
            assert_eq!(rx.try_recv().unwrap(), key.id());
            assert!(rx.try_recv().is_err());
        }
        for mods in [
            Modifiers::ALT,
            Modifiers::META,
            Modifiers::CONTROL | Modifiers::SHIFT,
        ] {
            assert!(!bindings.handle(false, mods));
            assert!(!bindings.handle(false, Modifiers::empty()));
            assert!(!bindings.handle(true, Modifiers::empty()));
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    #[ignore = "sends PrtSc on an interactive Windows desktop"]
    fn takes_priority_over_an_older_hook_and_releases_it() {
        fn press() {
            unsafe {
                keybd_event(VK_SNAPSHOT.0 as u8, 0x37, KEYEVENTF_EXTENDEDKEY, 0);
                keybd_event(
                    VK_SNAPSHOT.0 as u8,
                    0x37,
                    KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                    0,
                );
            }
        }
        let settings = Settings::default();
        let region = settings.shortcut(Command::Region).unwrap().id();
        let (tx, rx) = mpsc::channel();
        let older = tx.clone();
        let _first = PrintScreenHook::install(&settings, move |id| {
            let _ = older.send((1, id));
        })
        .unwrap();
        let second = PrintScreenHook::install(&settings, move |id| {
            let _ = tx.send((2, id));
        })
        .unwrap();
        press();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok((2, region)));
        drop(second);
        press();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok((1, region)));
    }
}
