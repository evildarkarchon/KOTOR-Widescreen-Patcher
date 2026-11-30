//! End-to-end check of the full "Play at WxH" and "Undo" flow on a throwaway copy of the game.
//! Runs only when KOTOR_SCRATCH points at such a copy (swkotor.exe, swkotor.ini, chitin.key,
//! data/gui.bif); it is never pointed at the real install.

use crate::{hud, ini, patch};
use std::path::Path;

#[test]
fn full_flow_on_scratch_copy() {
    let Ok(dir) = std::env::var("KOTOR_SCRATCH") else { return };
    let game = Path::new(&dir);
    let exe = game.join("swkotor.exe");
    let ini_path = game.join("swkotor.ini");

    assert!(patch::inspect(&exe).unwrap().is_known_original());
    patch::apply(&exe, true).unwrap();
    assert!(patch::inspect(&exe).unwrap().all_patched());

    hud::install(game, 2560, 1080).unwrap();
    assert!(game.join("Override/mipc28x6.gui").exists());
    assert_eq!(hud::installed_for(game).as_deref(), Some("2560x1080"));

    let s = ini::ScreenSettings { width: 2560, height: 1080, refresh: 144, fullscreen: true };
    ini::save_screen(&ini_path, &s).unwrap();
    let text = std::fs::read_to_string(&ini_path).unwrap();
    assert_eq!(ini::get(&text, "Graphics Options", "Width").as_deref(), Some("2560"));
    assert_eq!(ini::get(&text, "Graphics Options", "AllowHighMonitorFrequency").as_deref(), Some("1"));
    assert_eq!(ini::get(&text, "Sound Options", "Music Volume").as_deref(), Some("85"));

    // A size with a built-in HUD removes our files again.
    hud::install(game, 1024, 768).unwrap();
    assert!(!game.join("Override/mipc28x6.gui").exists());

    patch::apply(&exe, false).unwrap();
    let back = std::fs::read(&exe).unwrap();
    let orig = std::fs::read(patch::backup_path(&exe)).unwrap();
    assert_eq!(back, orig, "undo must give back the exact original file");
}
