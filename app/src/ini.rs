//! A small, careful editor for swkotor.ini.
//!
//! The game reads its settings with Windows' private-profile functions, so the file is plain
//! `[Section]` / `Key=Value` text. We only touch the keys we set and keep every other line,
//! comment, ordering and the file's own line endings as they were.

use std::fs;
use std::path::{Path, PathBuf};

/// The section the game reads screen settings from (string at 0x73d6ac).
pub const GRAPHICS_SECTION: &str = "Graphics Options";

/// Name of the one-time copy of the settings file made before the first save.
pub fn backup_path(ini: &Path) -> PathBuf {
    ini.with_file_name("swkotor.ini.widescreen-backup")
}

/// Returns the value of `key` in `[section]`, matching names without regard to case like Windows.
pub fn get(text: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for line in text.lines() {
        let t = line.trim();
        if let Some(name) = section_name(t) {
            in_section = name.eq_ignore_ascii_case(section);
            continue;
        }
        if in_section {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Returns `text` with `key=value` set in `[section]`: replaced in place when the key exists,
/// otherwise added after the section's last setting, and the section added at the end when missing.
pub fn set(text: &str, section: &str, key: &str, value: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut in_section = false;
    let mut section_found = false;
    // Index after the last key=value line of the section, where a new key goes.
    let mut insert_at = None;
    for (i, line) in lines.iter_mut().enumerate() {
        let t = line.trim();
        if let Some(name) = section_name(t) {
            in_section = name.eq_ignore_ascii_case(section);
            if in_section {
                section_found = true;
                insert_at = Some(i + 1);
            }
            continue;
        }
        if in_section {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    *line = format!("{}={value}", k.trim());
                    return join(&lines, newline, text);
                }
                insert_at = Some(i + 1);
            }
        }
    }
    let entry = format!("{key}={value}");
    if section_found {
        lines.insert(insert_at.unwrap_or(lines.len()), entry);
    } else {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(format!("[{section}]"));
        lines.push(entry);
    }
    join(&lines, newline, text)
}

fn section_name(trimmed: &str) -> Option<&str> {
    trimmed.strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

/// Joins lines back, keeping a trailing newline if the original file ended with one.
fn join(lines: &[String], newline: &str, original: &str) -> String {
    let mut out = lines.join(newline);
    if original.ends_with('\n') || original.is_empty() {
        out.push_str(newline);
    }
    out
}

/// The screen settings the tool writes.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenSettings {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    pub fullscreen: bool,
}

/// Writes the screen settings into swkotor.ini, making a one-time backup first.
///
/// Above 85 Hz the game resets the rate to 60 unless `AllowHighMonitorFrequency` is set
/// (sub_5f0ce0), and windowed play needs `AllowWindowedMode` (sub_5ed860 / sub_5f1830), so
/// those keys are written to match the choice.
///
/// # Errors
/// Returns a readable message when the file can't be read or written.
pub fn save_screen(ini: &Path, s: &ScreenSettings) -> Result<String, String> {
    let original = fs::read_to_string(ini).unwrap_or_default();
    let backup = backup_path(ini);
    if ini.exists() && !backup.exists() {
        fs::copy(ini, &backup).map_err(|e| format!("Couldn't back up the settings file: {e}"))?;
    }
    let mut t = original.clone();
    let sec = GRAPHICS_SECTION;
    t = set(&t, sec, "Width", &s.width.to_string());
    t = set(&t, sec, "Height", &s.height.to_string());
    t = set(&t, sec, "RefreshRate", &s.refresh.to_string());
    t = set(&t, sec, "FullScreen", if s.fullscreen { "1" } else { "0" });
    // V-Sync (read in sub_5ed860) ties the frame rate to the refresh rate, so the chosen rate
    // is also the frame cap.
    t = set(&t, sec, "V-Sync", "1");
    if !s.fullscreen {
        t = set(&t, sec, "AllowWindowedMode", "1");
    }
    if s.refresh > crate::display::MAX_HZ_WITHOUT_HIGH_FREQUENCY {
        t = set(&t, sec, "AllowHighMonitorFrequency", "1");
    }
    fs::write(ini, t).map_err(|e| format!("Couldn't write {}: {e}", ini.display()))?;
    Ok(format!(
        "Saved {}x{} at {} Hz, {} to the game's settings.",
        s.width,
        s.height,
        s.refresh,
        if s.fullscreen { "full screen" } else { "in a window" }
    ))
}

/// Sets one key in swkotor.ini, making the same one-time backup as [`save_screen`].
///
/// # Errors
/// Returns a readable message when the file can't be read or written.
pub fn save_key(ini: &Path, section: &str, key: &str, value: &str) -> Result<String, String> {
    let original = fs::read_to_string(ini).unwrap_or_default();
    let backup = backup_path(ini);
    if ini.exists() && !backup.exists() {
        fs::copy(ini, &backup).map_err(|e| format!("Couldn't back up the settings file: {e}"))?;
    }
    fs::write(ini, set(&original, section, key, value)).map_err(|e| format!("Couldn't write {}: {e}", ini.display()))?;
    Ok(format!("Saved {key}={value} in the game's settings."))
}

/// Whether screenshots include the HUD (`[Game Options] GUIsInScreenShot`, read in sub_61dbe0);
/// `None` when the key isn't there and the game uses its built-in default.
pub fn hud_in_screenshots(ini: &Path) -> Option<bool> {
    let t = fs::read_to_string(ini).ok()?;
    get(&t, "Game Options", "GUIsInScreenShot").and_then(|v| v.parse::<i32>().ok()).map(|v| v != 0)
}

/// Reads one value from swkotor.ini (`None` when the file or the key is missing).
pub fn read_value(ini: &Path, section: &str, key: &str) -> Option<String> {
    let t = fs::read_to_string(ini).ok()?;
    get(&t, section, key)
}

/// Reads the screen settings currently in swkotor.ini, if it has them.
pub fn read_screen(ini: &Path) -> Option<ScreenSettings> {
    let t = fs::read_to_string(ini).ok()?;
    let num = |k: &str| get(&t, GRAPHICS_SECTION, k).and_then(|v| v.parse::<u32>().ok());
    Some(ScreenSettings {
        width: num("Width")?,
        height: num("Height")?,
        refresh: num("RefreshRate").unwrap_or(60),
        fullscreen: num("FullScreen").unwrap_or(1) != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_adds_and_keeps_crlf() {
        let src = "[Sound Options]\r\nMusic Volume=85\r\n\r\n[Graphics Options]\r\nV-Sync=1\r\nFullScreen=1\r\n\r\n[Other]\r\nA=1\r\n";
        let out = set(src, "Graphics Options", "FullScreen", "0");
        let out = set(&out, "graphics options", "Width", "1920");
        assert!(out.contains("FullScreen=0\r\nWidth=1920\r\n\r\n[Other]"));
        assert!(out.contains("Music Volume=85\r\n"));
        assert_eq!(get(&out, "Graphics Options", "width").as_deref(), Some("1920"));
    }

    #[test]
    fn adds_missing_section() {
        let out = set("[A]\nx=1\n", "Graphics Options", "Height", "1080");
        assert_eq!(out, "[A]\nx=1\n\n[Graphics Options]\nHeight=1080\n");
    }
}
