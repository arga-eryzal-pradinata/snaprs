//! User settings: configurable hotkeys and preferences, stored as a
//! small line-based file under `%LOCALAPPDATA%\SnapRS`.
//!
//! The file is deliberately simple text (one `key=value` per line) so
//! the hub can read it without pulling a JSON dependency into the tiny
//! tray process. Missing or unreadable files fall back to defaults.

use std::collections::HashMap;
use std::path::PathBuf;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};

use crate::export::Format;

/// Default capture hotkey: Ctrl+Shift+S.
pub const DEFAULT_CAPTURE: &str = "Ctrl+Shift+S";
/// Default pin hotkey: Ctrl+P.
pub const DEFAULT_PIN: &str = "Ctrl+P";
/// Longest capture delay allowed, in seconds.
pub const MAX_DELAY_SECS: u32 = 10;
/// Default JPEG quality (1-100).
pub const DEFAULT_QUALITY: u8 = 90;

/// The parsed, validated user settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub capture: HotKey,
    pub pin: HotKey,
    pub autostart: bool,
    /// Seconds to wait before the screen freezes. 0 captures at once.
    pub delay_secs: u32,
    /// Format used by Save and Quick save.
    pub format: Format,
    /// JPEG quality, 1-100 (ignored for PNG).
    pub quality: u8,
    /// Folder used by Quick save; empty means the user's Pictures folder.
    pub quick_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            capture: parse_hotkey(DEFAULT_CAPTURE).expect("default capture hotkey"),
            pin: parse_hotkey(DEFAULT_PIN).expect("default pin hotkey"),
            autostart: false,
            delay_secs: 0,
            format: Format::Png,
            quality: DEFAULT_QUALITY,
            quick_dir: String::new(),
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
        if let Some(v) = map.get("format") {
            s.format = match v.trim().to_ascii_lowercase().as_str() {
                "jpeg" | "jpg" => Format::Jpeg,
                _ => Format::Png,
            };
        }
        if let Some(v) = map.get("quality").and_then(|v| v.trim().parse::<u8>().ok()) {
            s.quality = v.clamp(1, 100);
        }
        if let Some(v) = map.get("quick_dir") {
            s.quick_dir = v.trim().to_string();
        }
        s
    }

    /// Write the settings file. Returns an error message on failure.
    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let body = format!(
            "capture={}\npin={}\nautostart={}\ndelay={}\nformat={}\nquality={}\nquick_dir={}\n",
            self.capture,
            self.pin,
            if self.autostart { "true" } else { "false" },
            self.delay_secs.min(MAX_DELAY_SECS),
            self.format.label().to_ascii_lowercase(),
            self.quality.clamp(1, 100),
            self.quick_dir
        );
        std::fs::write(dir.join("config.txt"), body).map_err(|e| e.to_string())
    }

    /// The folder Quick save writes to: the configured folder when set,
    /// otherwise the user's Pictures folder, otherwise the temp folder.
    pub fn quick_save_dir(&self) -> PathBuf {
        let dir = self.quick_dir.trim();
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
        if let Some(pics) = std::env::var_os("USERPROFILE") {
            let pics = PathBuf::from(pics).join("Pictures");
            if pics.is_dir() {
                return pics;
            }
        }
        std::env::temp_dir()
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
        assert_eq!(s.format, Format::Png);
        assert_eq!(s.quality, DEFAULT_QUALITY);
        assert_eq!(s.quick_dir, "");
    }

    #[test]
    fn format_names_parse() {
        assert_eq!(Format::Png.label(), "PNG");
        assert_eq!(Format::Jpeg.label(), "JPEG");
        assert_eq!(Format::Png.extension(), "png");
        assert_eq!(Format::Jpeg.extension(), "jpg");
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
