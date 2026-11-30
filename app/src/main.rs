//! KotOR Widescreen: lets Star Wars: Knights of the Old Republic (swkotor.exe v1.03) run at every
//! screen size the monitor offers, with a HUD laid out for that size.
//!
//! See MECHANICS.md for the addresses and rules found in the game's code.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
#[cfg(test)]
mod e2e_tests;
mod diagnose;
mod display;
mod hud;
mod nvidia;
mod ini;
mod patch;
mod prefs;

use std::path::PathBuf;

/// Frames drawn before the picture is taken in `--screenshot` mode.
const SCREENSHOT_FRAME: u64 = 120;

fn main() -> eframe::Result {
    // Read-only check of the NVIDIA driver settings for swkotor.exe, printed to the console.
    if std::env::args().any(|a| a == "--nvidia-status") {
        match nvidia::read_status() {
            Ok(st) => println!(
                "profile for swkotor.exe: {}
threaded optimization: {}
present method: {}",
                st.has_profile,
                nvidia::describe(nvidia::THREADED_OPTIMIZATION, st.threaded),
                nvidia::describe(nvidia::PRESENT_METHOD, st.present)
            ),
            Err(e) => println!("error: {e}"),
        }
        return Ok(());
    }
    let screenshot = screenshot_arg();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("KotOR Widescreen")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([900.0, 600.0]);
    if screenshot.is_some() {
        // A check run must never take focus from what the person is doing.
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            // A covered window keeps drawing on Windows, so it can sit behind everything.
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|b| {
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native(
        "KotOR Widescreen",
        options,
        Box::new(move |cc| Ok(Box::new(app::WidescreenApp::new(cc, screenshot.map(|p| (p, SCREENSHOT_FRAME)))))),
    )
}

/// The path after `--screenshot`, if given.
fn screenshot_arg() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--screenshot" {
            return args.next().map(PathBuf::from);
        }
        if let Some(rest) = a.strip_prefix("--screenshot=") {
            return Some(PathBuf::from(rest));
        }
    }
    None
}
