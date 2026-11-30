//! The tool's own remembered choices: which experiments "Play at ..." should also turn on.
//!
//! Kept in `%APPDATA%\kotor-widescreen\play-with.txt` (one experiment name per line), never in
//! the game folder, and only written when the person changes a choice.

use std::fs;
use std::path::PathBuf;

/// Where the choices live; `None` when the system gives no per-user folder.
fn file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).or_else(|| {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").into_os_string())
    })?;
    Some(PathBuf::from(base).join("kotor-widescreen").join("play-with.txt"))
}

/// The experiment names "Play at ..." should turn on (empty when nothing was chosen yet).
pub fn load_play_with() -> Vec<String> {
    file()
        .and_then(|f| fs::read_to_string(f).ok())
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

/// Saves the experiment names "Play at ..." should turn on.
///
/// # Errors
/// Returns a readable message when the folder or file can't be written.
pub fn save_play_with(names: &[String]) -> Result<(), String> {
    let f = file().ok_or("No folder for the tool's settings on this system.")?;
    if let Some(dir) = f.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Couldn't save the choice: {e}"))?;
    }
    fs::write(&f, names.join("\n")).map_err(|e| format!("Couldn't save the choice: {e}"))
}

/// The history of which changes were on in swkotor.exe, one line per change of state:
/// `YYYY-MM-DD HH:MM:SS<TAB>summary`, in the PC's local time: `wevtutil /f:text` prints crash
/// times in local time (with a misleading `Z`; they match Get-WinEvent's local TimeCreated).
fn history_file() -> Option<PathBuf> {
    file().map(|f| f.with_file_name("history.txt"))
}

/// Appends `summary` with the current local time, unless it equals the last recorded summary.
///
/// # Errors
/// Returns a readable message when the file can't be written.
pub fn record_state(summary: &str) -> Result<(), String> {
    let f = history_file().ok_or("No folder for the tool's settings on this system.")?;
    let old = fs::read_to_string(&f).unwrap_or_default();
    if old.lines().last().and_then(|l| l.split_once('\t')).map(|(_, s)| s) == Some(summary) {
        return Ok(());
    }
    if let Some(dir) = f.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let line = format!("{}\t{}\n", local_now(), summary);
    use std::io::Write;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&f)
        .and_then(|mut h| h.write_all(line.as_bytes()))
        .map_err(|e| e.to_string())
}

/// What was on at `when` (`YYYY-MM-DD HH:MM:SS`, local time): the last history line at or before it.
pub fn state_at(when: &str) -> Option<String> {
    let t = fs::read_to_string(history_file()?).ok()?;
    t.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(stamp, _)| *stamp <= when)
        .last()
        .map(|(_, s)| s.to_string())
}

/// The current local time as `YYYY-MM-DD HH:MM:SS` (string order = time order).
#[cfg(windows)]
fn local_now() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: GetLocalTime only fills the SYSTEMTIME it is given.
    let t: SYSTEMTIME = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Other systems have no Windows crash log to match against, so UTC is good enough there.
#[cfg(not(windows))]
fn local_now() -> String {
    utc_now()
}

/// The current time in UTC as `YYYY-MM-DD HH:MM:SS`.
#[cfg_attr(windows, allow(dead_code))]
fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_utc(secs)
}

/// Formats seconds since 1970 as a UTC date and time (civil-from-days, proleptic Gregorian).
fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Where the NVIDIA settings found before the tool changed them are kept.
fn nvidia_undo_file() -> Option<PathBuf> {
    file().map(|f| f.with_file_name("nvidia-undo.txt"))
}

/// True when earlier NVIDIA settings are saved to put back.
pub fn has_nvidia_undo() -> bool {
    nvidia_undo_file().is_some_and(|f| f.exists())
}

/// Saves the NVIDIA settings found before the tool changed them.
///
/// # Errors
/// Returns a readable message when the file can't be written.
pub fn save_nvidia_undo(text: &str) -> Result<(), String> {
    let f = nvidia_undo_file().ok_or("No folder for the tool's settings on this system.")?;
    if let Some(dir) = f.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(f, text).map_err(|e| format!("Couldn't remember the NVIDIA settings: {e}"))
}

/// The saved earlier NVIDIA settings, if any.
pub fn load_nvidia_undo() -> Option<String> {
    fs::read_to_string(nvidia_undo_file()?).ok()
}

/// Forgets the saved earlier NVIDIA settings once they have been put back.
pub fn clear_nvidia_undo() {
    if let Some(f) = nvidia_undo_file() {
        // Nothing to do when it's already gone.
        let _ = fs::remove_file(f);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_utc() {
        assert_eq!(super::format_utc(0), "1970-01-01 00:00:00");
        assert_eq!(super::format_utc(1_795_663_565), "2026-11-26 03:26:05");
    }
}
