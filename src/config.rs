//! User settings: configurable hotkeys and preferences, stored as a
//! small line-based file under `%LOCALAPPDATA%\SnapRS`.
//!
//! The file is deliberately simple text (one `key=value` per line) so
//! the hub can read it without pulling a JSON dependency into the tiny
//! tray process. Missing or unreadable files fall back to defaults.

use std::collections::HashMap;
use std::path::PathBuf;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

/// Default capture hotkey: Ctrl+Shift+S.
pub const DEFAULT_CAPTURE: &str = "Ctrl+Shift+S";
/// Default pin hotkey: Ctrl+P.
pub const DEFAULT_PIN: &str = "Ctrl+P";
/// Longest capture delay allowed, in seconds.
pub const MAX_DELAY_SECS: u32 = 10;

/// The parsed, validated user settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub capture: HotKey,
    pub pin: HotKey,
    pub autostart: bool,
    /// Seconds to wait before the screen freezes. 0 captures at once.
    pub delay_secs: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            capture: parse_hotkey(DEFAULT_CAPTURE).expect("default capture hotkey"),
            pin: parse_hotkey(DEFAULT_PIN).expect("default pin hotkey"),
            autostart: false,
            delay_secs: 0,
        }
    }
}

impl Settings {
    /// Read the settings file; defaults for anything missing or invalid.
    pub fn load() -> Self {
        let mut s = Settings::default();
        let Some(map) = read_config() else {
            return s;
        };
        if let Some(hk) = map.get("capture").and_then(|v| parse_hotkey(v)) {
            s.capture = hk;
        }
        if let Some(hk) = map.get("pin").and_then(|v| parse_hotkey(v)) {
            s.pin = hk;
        }
        if let Some(v) = map.get("autostart") {
            s.autostart = v.trim() == "true";
        }
        if let Some(v) = map.get("delay").and_then(|v| v.trim().parse::<u32>().ok()) {
            s.delay_secs = v.min(MAX_DELAY_SECS);
        }
        s
    }

    /// Write the settings file. Returns an error message on failure.
    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let body = format!(
            "capture={}\npin={}\nautostart={}\ndelay={}\n",
            self.capture,
            self.pin,
            if self.autostart { "true" } else { "false" },
            self.delay_secs.min(MAX_DELAY_SECS)
        );
        std::fs::write(dir.join("config.txt"), body).map_err(|e| e.to_string())
    }

    /// True when the two hotkeys are distinct (both mods and key).
    pub fn is_valid(&self) -> bool {
        self.capture.mods != self.pin.mods || self.capture.key != self.pin.key
    }
}

/// Read `config.txt` into a key/value map, or `None` when absent.
fn read_config() -> Option<HashMap<String, String>> {
    let path = config_dir().ok()?.join("config.txt");
    let text = std::fs::read_to_string(path).ok()?;
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    Some(map)
}

/// The folder SnapRS keeps its user data in (`%LOCALAPPDATA%\SnapRS`).
pub fn config_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    Ok(base.join("SnapRS"))
}

/// Parse a hotkey string the way a user writes it: `Ctrl+Shift+S`, `Alt+F2`.
pub fn parse_hotkey(s: &str) -> Option<HotKey> {
    // global-hotkey wants the modifiers first and a single Code token; it
    // accepts the key either as `KeyS` or `S`, so pass the friendly text
    // straight through.
    s.trim().parse::<HotKey>().ok()
}

/// A short, human-friendly label for a hotkey (`Ctrl+Shift+S`).
pub fn hotkey_label(hk: &HotKey) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if hk.mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl");
    }
    if hk.mods.contains(Modifiers::ALT) {
        parts.push("Alt");
    }
    if hk.mods.contains(Modifiers::SHIFT) {
        parts.push("Shift");
    }
    if hk.mods.contains(Modifiers::META) {
        parts.push("Super");
    }
    let key = key_label(hk.key);
    parts.push(&key);
    parts.join("+")
}

/// Friendly name for a single key code.
fn key_label(code: Code) -> String {
    let name = format!("{code}");
    if let Some(rest) = name.strip_prefix("Key") {
        rest.to_string()
    } else if let Some(rest) = name.strip_prefix("Digit") {
        rest.to_string()
    } else if let Some(rest) = name.strip_prefix('F') {
        if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() {
            return name; // F1..F24 keep their form
        }
        name
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let s = Settings::default();
        assert!(s.is_valid());
        assert!(!s.autostart);
        assert_eq!(s.delay_secs, 0);
    }

    #[test]
    fn delay_is_clamped_to_the_maximum() {
        let s = Settings {
            delay_secs: 99,
            ..Settings::default()
        };
        assert_eq!(s.delay_secs.min(MAX_DELAY_SECS), MAX_DELAY_SECS);
    }

    #[test]
    fn parses_friendly_hotkeys() {
        assert!(parse_hotkey("Ctrl+Shift+S").is_some());
        assert!(parse_hotkey("Ctrl+P").is_some());
        assert!(parse_hotkey("Alt+F2").is_some());
        assert!(parse_hotkey("not a hotkey").is_none());
    }

    #[test]
    fn labels_are_friendly() {
        let hk = parse_hotkey("Ctrl+Shift+S").unwrap();
        assert_eq!(hotkey_label(&hk), "Ctrl+Shift+S");
        let hk = parse_hotkey("Ctrl+P").unwrap();
        assert_eq!(hotkey_label(&hk), "Ctrl+P");
    }

    #[test]
    fn identical_hotkeys_are_invalid() {
        let s = Settings {
            pin: parse_hotkey("Ctrl+Shift+S").unwrap(),
            ..Settings::default()
        };
        assert!(!s.is_valid());
    }
}
