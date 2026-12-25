//! Global hotkeys.
//!
//! Native Windows builds register system-wide show/hide and quick-capture
//! shortcuts on a dedicated message-pump thread. On Linux/WSLg and other
//! platforms the service is inert (in-app shortcuts still work while focused).

use std::sync::mpsc::Receiver;

pub const DEFAULT_QUICK_CAPTURE_HOTKEY: &str = "Ctrl+Shift+S";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleWindow,
    QuickCapture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyKey {
    Letter(char),
    Digit(char),
    Function(u8),
    Space,
    Tab,
    Enter,
    Escape,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    pub key: HotkeyKey,
}

impl HotkeySpec {
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.win {
            parts.push("Win");
        }
        let key = match self.key {
            HotkeyKey::Letter(c) => c.to_string(),
            HotkeyKey::Digit(c) => c.to_string(),
            HotkeyKey::Function(n) => format!("F{n}"),
            HotkeyKey::Space => "Space".into(),
            HotkeyKey::Tab => "Tab".into(),
            HotkeyKey::Enter => "Enter".into(),
            HotkeyKey::Escape => "Esc".into(),
            HotkeyKey::Backspace => "Backspace".into(),
            HotkeyKey::Delete => "Delete".into(),
            HotkeyKey::Up => "Up".into(),
            HotkeyKey::Down => "Down".into(),
            HotkeyKey::Left => "Left".into(),
            HotkeyKey::Right => "Right".into(),
        };
        parts.push(&key);
        parts.join("+")
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn windows_parts(&self) -> (u32, u32) {
        use windows::Win32::UI::Input::KeyboardAndMouse;

        let mut modifiers = 0u32;
        if self.alt {
            modifiers |= KeyboardAndMouse::MOD_ALT.0;
        }
        if self.ctrl {
            modifiers |= KeyboardAndMouse::MOD_CONTROL.0;
        }
        if self.shift {
            modifiers |= KeyboardAndMouse::MOD_SHIFT.0;
        }
        if self.win {
            modifiers |= KeyboardAndMouse::MOD_WIN.0;
        }
        // Do not spam repeated toggle events while a key is held down.
        modifiers |= KeyboardAndMouse::MOD_NOREPEAT.0;

        let vk = match self.key {
            HotkeyKey::Letter(c) => c.to_ascii_uppercase() as u32,
            HotkeyKey::Digit(c) => c as u32,
            HotkeyKey::Function(n) => 0x70 + u32::from(n.saturating_sub(1)),
            HotkeyKey::Space => 0x20,
            HotkeyKey::Tab => 0x09,
            HotkeyKey::Enter => 0x0D,
            HotkeyKey::Escape => 0x1B,
            HotkeyKey::Backspace => 0x08,
            HotkeyKey::Delete => 0x2E,
            HotkeyKey::Up => 0x26,
            HotkeyKey::Down => 0x28,
            HotkeyKey::Left => 0x25,
            HotkeyKey::Right => 0x27,
        };
        (modifiers, vk)
    }
}

/// Parse an accelerator such as `Ctrl+Shift+Space` or `Ctrl+Shift+S`.
/// Requires at least one modifier and exactly one key.
pub fn parse_hotkey(spec: &str) -> Result<HotkeySpec, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Hotkey is empty.".into());
    }
    if trimmed.chars().count() > 64 {
        return Err("Hotkey is too long.".into());
    }
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut win = false;
    let mut key = None;
    for token in trimmed.split('+').map(str::trim).filter(|t| !t.is_empty()) {
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "shift" => shift = true,
            "alt" | "option" => alt = true,
            "win" | "super" | "meta" | "cmd" | "command" => win = true,
            _ => {
                if key.is_some() {
                    return Err(format!(
                        "Hotkey {trimmed:?} has more than one non-modifier key."
                    ));
                }
                key = Some(parse_key(token)?);
            }
        }
    }
    if !(ctrl || shift || alt || win) {
        return Err(format!("Hotkey {trimmed:?} needs at least one modifier."));
    }
    let key = key.ok_or_else(|| format!("Hotkey {trimmed:?} has no key."))?;
    Ok(HotkeySpec {
        ctrl,
        shift,
        alt,
        win,
        key,
    })
}

fn parse_key(token: &str) -> Result<HotkeyKey, String> {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() == 1 {
        let ch = chars[0];
        if ch.is_ascii_alphabetic() {
            return Ok(HotkeyKey::Letter(ch.to_ascii_uppercase()));
        }
        if ch.is_ascii_digit() {
            return Ok(HotkeyKey::Digit(ch));
        }
    }
    let upper = token.to_ascii_uppercase();
    if let Some(number) = upper.strip_prefix('F') {
        if let Ok(n) = number.parse::<u8>() {
            if (1..=24).contains(&n) {
                return Ok(HotkeyKey::Function(n));
            }
        }
    }
    match upper.as_str() {
        "SPACE" | "SPACEBAR" => Ok(HotkeyKey::Space),
        "TAB" => Ok(HotkeyKey::Tab),
        "ENTER" | "RETURN" => Ok(HotkeyKey::Enter),
        "ESC" | "ESCAPE" => Ok(HotkeyKey::Escape),
        "BACKSPACE" => Ok(HotkeyKey::Backspace),
        "DELETE" | "DEL" => Ok(HotkeyKey::Delete),
        "UP" | "ARROWUP" => Ok(HotkeyKey::Up),
        "DOWN" | "ARROWDOWN" => Ok(HotkeyKey::Down),
        "LEFT" | "ARROWLEFT" => Ok(HotkeyKey::Left),
        "RIGHT" | "ARROWRIGHT" => Ok(HotkeyKey::Right),
        _ => Err(format!("Unsupported hotkey key {token:?}.")),
    }
}

/// Running global hotkey listener. Poll [`GlobalHotkeys::drain`] from the UI loop.
pub struct GlobalHotkeys {
    receiver: Option<Receiver<HotkeyAction>>,
    warnings: Vec<String>,
    #[cfg(target_os = "windows")]
    thread: Option<HotkeyThread>,
}

#[cfg(target_os = "windows")]
struct HotkeyThread {
    thread_id: u32,
    join: std::thread::JoinHandle<()>,
}

impl GlobalHotkeys {
    /// Start the listener. On non-Windows platforms this returns an inert handle
    /// with an explanatory warning instead of failing.
    pub fn start(show_hide: &str, quick_capture: &str) -> Self {
        #[cfg(target_os = "windows")]
        {
            start_windows(show_hide, quick_capture)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (show_hide, quick_capture);
            Self {
                receiver: None,
                warnings: vec![
                    "Global show/hide and quick-capture hotkeys are only available on native Windows builds; in-app shortcuts work while the window is focused."
                        .into(),
                ],
            }
        }
    }

    pub fn drain(&self) -> Vec<HotkeyAction> {
        let Some(receiver) = &self.receiver else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        while let Ok(action) = receiver.try_recv() {
            actions.push(action);
        }
        actions
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn is_active(&self) -> bool {
        self.receiver.is_some()
    }
}

impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(thread) = self.thread.take() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    thread.thread_id,
                    windows::Win32::UI::WindowsAndMessaging::WM_QUIT,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
            let _ = thread.join.join();
        }
    }
}

#[cfg(target_os = "windows")]
fn start_windows(show_hide: &str, quick_capture: &str) -> GlobalHotkeys {
    use std::sync::mpsc::sync_channel;
    use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;

    let mut warnings = Vec::new();
    let mut parsed = Vec::new();
    for (action, label, spec) in [
        (HotkeyAction::ToggleWindow, "Show/hide", show_hide),
        (HotkeyAction::QuickCapture, "Quick capture", quick_capture),
    ] {
        match parse_hotkey(spec) {
            Ok(parsed_spec) => parsed.push((action, label, parsed_spec)),
            Err(error) => warnings.push(format!("{label} hotkey {spec:?} is invalid: {error}")),
        }
    }
    if parsed.is_empty() {
        return GlobalHotkeys {
            receiver: None,
            warnings,
            thread: None,
        };
    }

    let (action_tx, action_rx) = std::sync::mpsc::channel();
    let (ready_tx, ready_rx) = sync_channel::<Result<(u32, Vec<String>, bool), String>>(1);

    let join = std::thread::Builder::new()
        .name("larpy-hotkeys".into())
        .spawn(move || unsafe {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::System::Threading::GetCurrentThreadId;
            use windows::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
            use windows::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, GetMessageW, TranslateMessage, MSG, WM_HOTKEY,
            };

            let thread_id = GetCurrentThreadId();
            let mut registered: Vec<i32> = Vec::new();
            let mut thread_warnings = Vec::new();
            for (index, (action, label, spec)) in parsed.iter().enumerate() {
                let id = index as i32 + 1;
                let (modifiers, vk) = spec.windows_parts();
                match RegisterHotKey(
                    None,
                    id,
                    windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS(modifiers),
                    vk,
                ) {
                    Ok(()) => registered.push(id),
                    Err(error) => thread_warnings.push(format!(
                        "{label} hotkey {} could not be registered (it may already be in use): {error}",
                        spec.label()
                    )),
                }
                let _ = action;
            }
            let active = !registered.is_empty();
            let _ = ready_tx.send(Ok((thread_id, thread_warnings, active)));

            if !active {
                return;
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_HOTKEY {
                    let id = message.wParam.0 as i32;
                    if let Some((action, _, _)) = parsed.get((id - 1).max(0) as usize) {
                        let _ = action_tx.send(*action);
                    }
                    continue;
                }
                let _ = TranslateMessage(&message);
                let _ = DispatchMessageW(&message);
            }
            for id in registered {
                let _ = UnregisterHotKey(None, id);
            }
            let _ = (LPARAM(0), WPARAM(0));
        });

    match join {
        Ok(join) => match ready_rx.recv() {
            Ok(Ok((thread_id, thread_warnings, active))) => {
                warnings.extend(thread_warnings);
                if active {
                    GlobalHotkeys {
                        receiver: Some(action_rx),
                        warnings,
                        thread: Some(HotkeyThread { thread_id, join }),
                    }
                } else {
                    let _ = join.join();
                    GlobalHotkeys {
                        receiver: None,
                        warnings,
                        thread: None,
                    }
                }
            }
            Ok(Err(error)) => {
                warnings.push(format!("Global hotkeys could not start: {error}"));
                GlobalHotkeys {
                    receiver: None,
                    warnings,
                    thread: None,
                }
            }
            Err(error) => {
                warnings.push(format!("Global hotkeys could not start: {error}"));
                GlobalHotkeys {
                    receiver: None,
                    warnings,
                    thread: None,
                }
            }
        },
        Err(error) => {
            warnings.push(format!("Global hotkey thread could not start: {error}"));
            GlobalHotkeys {
                receiver: None,
                warnings,
                thread: None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_hotkey_accelerators() {
        let spec = parse_hotkey("Ctrl+Shift+Space").unwrap();
        assert!(spec.ctrl && spec.shift && !spec.alt && !spec.win);
        assert_eq!(spec.key, HotkeyKey::Space);
        assert_eq!(spec.label(), "Ctrl+Shift+Space");

        let spec = parse_hotkey("ctrl+alt+l").unwrap();
        assert!(spec.ctrl && spec.alt);
        assert_eq!(spec.key, HotkeyKey::Letter('L'));

        let spec = parse_hotkey("Win+Shift+S").unwrap();
        assert!(spec.win && spec.shift);
        assert_eq!(spec.key, HotkeyKey::Letter('S'));

        let spec = parse_hotkey("Ctrl+F12").unwrap();
        assert_eq!(spec.key, HotkeyKey::Function(12));
    }

    #[test]
    fn rejects_invalid_hotkey_specs() {
        for bad in [
            "",
            "Space",
            "Ctrl+",
            "Ctrl+Shift+A+B",
            "Ctrl+F25",
            "Ctrl+Banana",
        ] {
            assert!(parse_hotkey(bad).is_err(), "{bad:?} should be rejected");
        }
    }
}
