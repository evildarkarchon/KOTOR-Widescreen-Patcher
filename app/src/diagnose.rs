//! Crash check for the game's screenshot key, built from how the game takes pictures.
//!
//! What the code does (see MECHANICS.md, "Screenshots"): the screenshot action (sub_621210,
//! action 0x50) only sets a flag and a file name `KotOR%04i.tga`; the next frame (sub_5ed7d0 at
//! 0x603e2b) calls sub_4211a0. That reads the viewport, rounds the width up to a multiple of 4
//! and then either
//!   * "with HUD": reads the finished frame (glReadPixels, GL_RGB), flips it and writes the TGA, or
//!   * "without HUD": calls sub_420f20, which looks up the scene object "camera" and calls it
//!     **without checking it exists**, draws the scene again, reads it, resizes it (sub_45dad0)
//!     and writes the TGA.
//! The TGA writer (sub_45f2a0) uses the result of fopen without checking it, and every buffer
//! comes from `operator new` without a check. None of these steps involves the code this tool
//! changes; the sizes involved simply grow with the screen.
//!
//! So the realistic causes are: another program grabbing Print Screen or hooking the picture
//! (Windows' Snipping Tool, overlays), memory running out in the 2 GB game, the folder not
//! being writable, or the no-HUD path running where there's no "camera".

use std::path::Path;

/// One line of the crash check.
pub struct Item {
    /// True when this looks fine; false when it's a likely suspect.
    pub ok: bool,
    pub text: String,
}

/// Programs known to hook a game's picture or the Print Screen key, with a plain name.
/// Matched against running process names, case-insensitively, by prefix.
const SUSPECTS: &[(&str, &str)] = &[
    ("snippingtool", "Windows Snipping Tool"),
    ("screenclippinghost", "Windows screen capture"),
    ("discord", "Discord (in-game overlay)"),
    ("galaxyclient", "GOG Galaxy (in-game overlay)"),
    ("nvidia overlay", "NVIDIA overlay (GeForce Experience / NVIDIA app)"),
    ("steam", "Steam (overlay, if the game was started from Steam)"),
    ("xboxgamebar", "Xbox Game Bar"),
    ("gamebar", "Xbox Game Bar"),
    ("rtss", "RivaTuner Statistics Server"),
    ("msiafterburner", "MSI Afterburner"),
    ("obs", "OBS Studio"),
    ("medal", "Medal"),
    ("fraps", "Fraps"),
    ("sharex", "ShareX"),
    ("lightshot", "Lightshot"),
    ("greenshot", "Greenshot"),
];

/// Plain names of suspect programs that are running now (each listed once).
pub fn running_suspects() -> Vec<String> {
    let names = imp::process_names();
    let mut out: Vec<String> = Vec::new();
    for (prefix, label) in SUSPECTS {
        let hit = names.iter().any(|n| n.to_ascii_lowercase().starts_with(prefix));
        if hit && !out.iter().any(|o| o == label) {
            out.push(label.to_string());
        }
    }
    out
}

/// Whether Windows opens its screen capture on Print Screen.
/// `Some(true/false)` from HKCU\Control Panel\Keyboard\PrintScreenKeyForSnippingEnabled; `None`
/// when the value isn't stored, which on current Windows 11 means the default: on.
pub fn print_screen_opens_snipping() -> Option<bool> {
    imp::snipping_setting()
}

/// Opens the Windows Settings page that has "Use the Print screen key to open screen capture".
pub fn open_keyboard_settings() -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg("ms-settings:easeofaccess-keyboard")
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't open Settings: {e}"))
}

/// Windows keyboard settings that change what a game receives: Filter Keys ignores short or
/// repeated presses, Sticky Keys turns Shift/Ctrl/Alt into toggles. Each `Flags` value has bit 0
/// set when the feature is on (HKCU\Control Panel\Accessibility\<name>\Flags).
pub fn keyboard_check() -> Vec<Item> {
    let mut items = Vec::new();
    for (key, name, effect) in [
        ("Keyboard Response", "Filter Keys", "ignores short or repeated key presses"),
        ("StickyKeys", "Sticky Keys", "makes Shift, Ctrl and Alt stay pressed"),
    ] {
        match imp::accessibility_flags(key) {
            Some(f) if f & 1 != 0 => items.push(Item { ok: false, text: format!("{name} is on: it {effect}. Turn it off in Settings → Accessibility → Keyboard.") }),
            Some(_) => items.push(Item { ok: true, text: format!("{name} is off.") }),
            None => {}
        }
    }
    let suspects = running_suspects();
    if !suspects.is_empty() {
        items.push(Item {
            ok: false,
            text: format!("Overlays can hold keys for their own shortcuts while the game runs: {}.", suspects.join(", ")),
        });
    }
    items
}

/// The mouse-look facts that matter for "keys don't move me", read from swkotor.ini.
///
/// The game turns mouse look on when the `Mouse Look` option differs from whether a
/// "Lookabout" key is held (keymap.2da rows 219/220, Left/Right Ctrl by default; FUN_006227e0).
/// Its keyboard is DirectInput "foreground" (FUN_005e3e80, level 6): keys only arrive while the
/// game window is in front, so losing the front while Ctrl is down can leave mouse look stuck on.
pub fn mouse_look_check(ini: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    let option = crate::ini::read_value(ini, "Game Options", "Mouse Look").and_then(|v| v.parse::<i32>().ok());
    items.push(match option {
        Some(0) => Item { ok: true, text: "Mouse Look is off in the game's settings.".into() },
        Some(_) => Item { ok: false, text: "Mouse Look is ON in the game's settings, so the mouse turns the view and keys strafe.".into() },
        None => Item { ok: true, text: "Mouse Look isn't set, so the game's default (off) applies.".into() },
    });
    let left = crate::ini::read_value(ini, "Keymapping", "Action219");
    let right = crate::ini::read_value(ini, "Keymapping", "Action220");
    let default_keys = matches!((left.as_deref(), right.as_deref()), (None | Some("28"), None | Some("29")));
    items.push(if default_keys {
        Item {
            ok: true,
            text: "Holding Left or Right Ctrl switches mouse look on (the game's default keys).".into(),
        }
    } else {
        Item {
            ok: false,
            text: format!(
                "The \"look about\" keys were changed (codes {} and {}); holding them switches mouse look on.",
                left.unwrap_or_else(|| "default".into()),
                right.unwrap_or_else(|| "default".into())
            ),
        }
    });
    items.push(Item {
        ok: false,
        text: "The game only reads the keyboard while its window is in front. If an overlay, the Snipping Tool or Game Bar takes the front while Ctrl is down, \
               the game keeps \"holding\" Ctrl: mouse look stays on and keys stop. Press and release both Ctrl keys, or Alt+Tab out and back."
            .into(),
    });
    items
}

/// The most recent crashes of swkotor.exe that Windows recorded (Application log, event 1000),
/// newest first: when, and which program file the fault happened in. A fault inside
/// swkotor.exe points at the game (or a patch); one inside a driver such as nvoglv32.dll
/// (NVIDIA OpenGL) points at the driver. Reads the log with `wevtutil`; nothing is changed.
pub fn last_game_crashes(max: usize) -> Result<Vec<(String, String, String)>, String> {
    let out = std::process::Command::new("wevtutil")
        .args(["qe", "Application", "/q:*[System[(EventID=1000)]]", "/c:50", "/rd:true", "/f:text"])
        .output()
        .map_err(|e| format!("Couldn't read the Windows crash log: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_crash_events(&text).into_iter().take(max).collect())
}

/// Picks (date, faulting module, fault offset) of swkotor.exe crashes out of `wevtutil /f:text`.
fn parse_crash_events(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for block in text.split("Event[").skip(1) {
        let field = |name: &str| {
            block
                .lines()
                .find_map(|l| l.trim().strip_prefix(name).map(|v| v.trim().to_string()))
                .unwrap_or_default()
        };
        if !field("Faulting application name:").to_ascii_lowercase().starts_with("swkotor.exe") {
            continue;
        }
        let date = field("Date:").replace('T', " ");
        let date = date.split('.').next().unwrap_or("").to_string();
        let module = field("Faulting module name:").split(',').next().unwrap_or("").to_string();
        out.push((date, module, field("Fault offset:")));
    }
    out
}

/// Tries to create and delete a file in the game folder, as the TGA writer needs to.
/// Only called when the person presses the button, so a check run never writes there.
pub fn folder_writable(game: &Path) -> Result<(), String> {
    let probe = game.join("kotor-widescreen-write-test.tmp");
    std::fs::write(&probe, b"test").map_err(|e| e.to_string())?;
    std::fs::remove_file(&probe).map_err(|e| e.to_string())
}

/// Builds the read-only part of the check (nothing is written).
pub fn quick_check(large_address: bool, hud_in_screenshots: Option<bool>, patched: bool) -> Vec<Item> {
    let mut items = Vec::new();
    match print_screen_opens_snipping() {
        Some(false) => items.push(Item { ok: true, text: "Print Screen doesn't open Windows' screen capture.".into() }),
        Some(true) => items.push(Item {
            ok: false,
            text: "Print Screen opens Windows' Snipping Tool, which takes the key and the screen away from a full-screen game.".into(),
        }),
        None => items.push(Item {
            ok: false,
            text: "Print Screen probably opens Windows' Snipping Tool (the Windows 11 default), which takes the key and the screen away from a full-screen game.".into(),
        }),
    }
    let suspects = running_suspects();
    if suspects.is_empty() {
        items.push(Item { ok: true, text: "No overlay or capture program found running.".into() });
    } else {
        items.push(Item {
            ok: false,
            text: format!("Running now, and able to hook the game's picture or keys: {}.", suspects.join(", ")),
        });
    }
    items.push(if large_address {
        Item { ok: true, text: "The game may use up to 4 GB of memory.".into() }
    } else {
        Item {
            ok: false,
            text: "The game can only use 2 GB of memory, and its screenshot code doesn't check for running out.".into(),
        }
    });
    items.push(match hud_in_screenshots {
        Some(true) => Item { ok: true, text: "Screenshots include the HUD: the game uses its simple capture.".into() },
        _ => Item {
            ok: false,
            text: "Screenshots without the HUD make the game draw the scene again through code that can crash where there's no 3D scene (menus, loading).".into(),
        },
    });
    if patched {
        items.push(Item {
            ok: true,
            text: "The screenshot code isn't touched by this mod's changes; only the picture size grows with the screen.".into(),
        });
    }
    items
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn process_names() -> Vec<String> {
        let mut out = Vec::new();
        // SAFETY: a process snapshot is read with a correctly sized PROCESSENTRY32W and closed after.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return out;
            }
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                out.push(String::from_utf16_lossy(&e.szExeFile[..len]));
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        out
    }

    /// The `Flags` string value of an accessibility feature, parsed as a number.
    pub fn accessibility_flags(name: &str) -> Option<u32> {
        use windows_sys::Win32::System::Registry::RRF_RT_REG_SZ;
        let key = wide(&format!(r"Control Panel\Accessibility\{name}"));
        let value = wide("Flags");
        let mut buf = [0u16; 32];
        let mut size = std::mem::size_of_val(&buf) as u32;
        // SAFETY: reads one short string into a fixed local buffer of the stated size.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if r != 0 {
            return None;
        }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().parse().ok()
    }

    pub fn snipping_setting() -> Option<bool> {
        let key = wide(r"Control Panel\Keyboard");
        let name = wide("PrintScreenKeyForSnippingEnabled");
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: reads one DWORD into a local of the stated size; strings are NUL-terminated.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut value as *mut u32).cast(),
                &mut size,
            )
        };
        (r == 0).then_some(value != 0)
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn process_names() -> Vec<String> {
        Vec::new()
    }
    pub fn snipping_setting() -> Option<bool> {
        Some(false)
    }
    pub fn accessibility_flags(_name: &str) -> Option<u32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_crash_log() {
        let t = "Event[0]\n  Date: 2026-11-25T05:33:28.7890000Z\n  Description: \nFaulting application name: swkotor.exe, version: 1.0.3.0\nFaulting module name: nvoglv32.dll, version: 32.0.16.2101\nFault offset: 0x0089cd2c\n\nEvent[1]\n  Date: 2026-11-25T05:00:00.0Z\nFaulting application name: other.exe, version: 1\n";
        let v = parse_crash_events(t);
        assert_eq!(v, vec![("2026-11-25 05:33:28".to_string(), "nvoglv32.dll".to_string(), "0x0089cd2c".to_string())]);
    }

    #[test]
    fn quick_check_flags_known_risks() {
        let items = quick_check(false, None, true);
        assert!(items.iter().any(|i| !i.ok && i.text.contains("2 GB")));
        assert!(items.iter().any(|i| !i.ok && i.text.contains("draw the scene again")));
        let items = quick_check(true, Some(true), false);
        assert!(items.iter().any(|i| i.ok && i.text.contains("4 GB")));
    }
}
