//! The screen modes the monitor reports, the same way the game's Options menu asks for them
//! (EnumDisplaySettings, 32-bit colour only — see sub_6e0710).

/// One width x height the monitor can show, with every refresh rate it offers at that size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    /// Sorted, highest first.
    pub refresh_rates: Vec<u32>,
}

impl Mode {
    /// A short aspect-ratio name such as "16:9", or the reduced fraction for unusual sizes.
    pub fn aspect_name(&self) -> String {
        aspect_name(self.width, self.height)
    }
}

/// Names the shape of a width x height picture.
pub fn aspect_name(w: u32, h: u32) -> String {
    if h == 0 {
        return "?".into();
    }
    let r = w as f32 / h as f32;
    // Common screens whose exact pixel counts don't reduce neatly (1366x768, 1360x768, 2560x1080...).
    let named = [
        (16.0 / 9.0, "16:9"),
        (16.0 / 10.0, "16:10"),
        (4.0 / 3.0, "4:3"),
        (5.0 / 4.0, "5:4"),
        (21.0 / 9.0, "21:9"),
        (32.0 / 9.0, "32:9"),
        (3.0 / 2.0, "3:2"),
    ];
    for (value, name) in named {
        // Relative tolerance: "21:9" screens range from 2.33 (2560x1080 is 2.37) to 2.39 (3440x1440).
        if (r - value).abs() < value * 0.03 {
            return name.into();
        }
    }
    let g = gcd(w, h);
    format!("{}:{}", w / g, h / g)
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

/// True when the game's Options list would offer a mode at this refresh rate (sub_6e0710):
/// 0 and 1 mean "hardware default" and are always listed; otherwise only 60 Hz and up
/// (`0x3b < dmDisplayFrequency`). The settings reader (sub_5f0ce0) also lifts anything under 60
/// to 60, so lower rates would never be used anyway. The 85 Hz ceiling is lifted by
/// `AllowHighMonitorFrequency=1`, which the tool writes when needed, so it isn't applied here.
pub fn game_accepts_refresh(hz: u32) -> bool {
    hz <= 1 || hz >= 60
}

/// The refresh rate the tool picks by default. With `V-Sync=1` in full screen the game draws one
/// frame per refresh, so this is also its frame rate. The person's game crashed at 240 Hz and
/// stopped crashing when capped to 60 frames a second (reported, 2026-11-25); the game was made
/// for 60.
pub const SAFE_HZ: u32 = 60;

/// The highest refresh rate the game keeps without `AllowHighMonitorFrequency` (float 85.0 at
/// 0x752c90; sub_6e0710 keeps a rate equal to it, sub_5f0ce0 resets anything above it to 60).
pub const MAX_HZ_WITHOUT_HIGH_FREQUENCY: u32 = 85;

/// True when the game would have accepted this size before the patch (sub_5f0c60).
pub fn allowed_by_original_game(w: u32, h: u32) -> bool {
    matches!((w, h), (800, 600) | (1024, 768) | (1280, 960) | (1280, 1024) | (1600, 1200))
}

/// Whether the game will really open in a window at `size` (sub_5f1830): it forces full screen
/// unless `AllowWindowedMode` is set, the desktop is at least 640x480, and the desktop is larger
/// than the game in both directions (`desktop.bottom > height && desktop.right > width`).
/// With an unknown desktop the tool can't tell, so it doesn't block the choice.
pub fn windowed_possible(size: (u32, u32), desktop: Option<(u32, u32)>) -> bool {
    match desktop {
        Some((dw, dh)) => dw >= 640 && dh >= 480 && dw > size.0 && dh > size.1,
        None => true,
    }
}

/// The current desktop size and refresh rate of the main monitor, if the system says.
pub fn current_mode() -> Option<(u32, u32, u32)> {
    imp::current_mode()
}

/// Every 32-bit mode of the main monitor, largest first. Falls back to a common list when the
/// system can't be asked (other operating systems).
pub fn list_modes() -> Vec<Mode> {
    let mut raw = imp::raw_modes();
    if raw.is_empty() {
        raw = fallback_modes();
    }
    group(raw)
}

fn group(raw: Vec<(u32, u32, u32)>) -> Vec<Mode> {
    let mut modes: Vec<Mode> = Vec::new();
    for (w, h, hz) in raw {
        // The game refuses anything smaller than 640x480 for its menus, so don't offer it.
        if w < 640 || h < 480 {
            continue;
        }
        match modes.iter_mut().find(|m| m.width == w && m.height == h) {
            Some(m) => {
                if !m.refresh_rates.contains(&hz) {
                    m.refresh_rates.push(hz);
                }
            }
            None => modes.push(Mode { width: w, height: h, refresh_rates: vec![hz] }),
        }
    }
    for m in &mut modes {
        m.refresh_rates.sort_unstable_by(|a, b| b.cmp(a));
    }
    modes.sort_by(|a, b| (b.width * b.height, b.width).cmp(&(a.width * a.height, a.width)));
    modes
}

fn fallback_modes() -> Vec<(u32, u32, u32)> {
    [
        (3840, 2160),
        (2560, 1440),
        (2560, 1080),
        (1920, 1200),
        (1920, 1080),
        (1680, 1050),
        (1600, 1200),
        (1600, 900),
        (1440, 900),
        (1366, 768),
        (1280, 1024),
        (1280, 960),
        (1280, 800),
        (1280, 720),
        (1024, 768),
        (800, 600),
    ]
    .into_iter()
    .map(|(w, h)| (w, h, 60))
    .collect()
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};

    fn query(index: u32) -> Option<DEVMODEW> {
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        // SAFETY: dm is a properly sized DEVMODEW with dmSize set, as the API requires; a null
        // device name means the primary display, as the game itself does.
        let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), index, &mut dm) };
        (ok != 0).then_some(dm)
    }

    pub fn current_mode() -> Option<(u32, u32, u32)> {
        query(ENUM_CURRENT_SETTINGS).map(|d| (d.dmPelsWidth, d.dmPelsHeight, d.dmDisplayFrequency))
    }

    pub fn raw_modes() -> Vec<(u32, u32, u32)> {
        let mut out = Vec::new();
        let mut i = 0;
        while let Some(d) = query(i) {
            if d.dmBitsPerPel == 32 && super::game_accepts_refresh(d.dmDisplayFrequency) {
                // 0 and 1 mean "hardware default"; the game treats them as acceptable too.
                let hz = if d.dmDisplayFrequency <= 1 { 60 } else { d.dmDisplayFrequency };
                out.push((d.dmPelsWidth, d.dmPelsHeight, hz));
            }
            i += 1;
            // Guards against a driver that never says "no more modes".
            if i > 4096 {
                break;
            }
        }
        out
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn current_mode() -> Option<(u32, u32, u32)> {
        None
    }
    pub fn raw_modes() -> Vec<(u32, u32, u32)> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_aspects() {
        assert_eq!(aspect_name(1920, 1080), "16:9");
        assert_eq!(aspect_name(1366, 768), "16:9");
        assert_eq!(aspect_name(1920, 1200), "16:10");
        assert_eq!(aspect_name(1024, 768), "4:3");
        assert_eq!(aspect_name(1280, 1024), "5:4");
        assert_eq!(aspect_name(3440, 1440), "21:9");
    }

    #[test]
    fn refresh_rule_matches_options_list() {
        assert!(game_accepts_refresh(0) && game_accepts_refresh(1) && game_accepts_refresh(60) && game_accepts_refresh(240));
        assert!(!game_accepts_refresh(50) && !game_accepts_refresh(59));
    }

    #[test]
    fn windowed_needs_room() {
        assert!(windowed_possible((1920, 1080), Some((2560, 1440))));
        assert!(!windowed_possible((2560, 1440), Some((2560, 1440))));
        assert!(!windowed_possible((1920, 1440), Some((2560, 1440))));
        assert!(windowed_possible((1280, 720), None));
    }

    #[test]
    fn groups_refresh_rates() {
        let m = group(vec![(1920, 1080, 60), (1920, 1080, 144), (800, 600, 60), (320, 200, 60)]);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].refresh_rates, vec![144, 60]);
    }
}
