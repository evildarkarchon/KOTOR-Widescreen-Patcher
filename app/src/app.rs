//! The window: pick the game folder, pick a screen size, preview the result, apply or undo.

use crate::diagnose;
use crate::display::{self, Mode};
use crate::hud;
use crate::ini::{self, ScreenSettings};
use crate::patch::{self, ExeReport, PatchState};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const GOLD: Color32 = Color32::from_rgb(0xE8, 0xB9, 0x4A);
const PANEL: Color32 = Color32::from_rgb(0x16, 0x1B, 0x26);
const BG: Color32 = Color32::from_rgb(0x0D, 0x11, 0x18);
const OK: Color32 = Color32::from_rgb(0x6C, 0xD4, 0x8A);
const WARN: Color32 = Color32::from_rgb(0xF0, 0x8A, 0x5B);
const MUTED: Color32 = Color32::from_rgb(0x8C, 0x96, 0xA8);

/// Folders a GOG, Steam or disc install commonly lives in; the first with swkotor.exe wins.
const LIKELY_FOLDERS: &[&str] = &[
    r"E:\Games\GOG\Star Wars - KotOR",
    r"C:\GOG Games\Star Wars - KotOR",
    r"C:\Program Files (x86)\GOG Galaxy\Games\Star Wars - KotOR",
    r"C:\Program Files (x86)\Steam\steamapps\common\swkotor",
    r"C:\Program Files (x86)\LucasArts\SWKotOR",
];

/// Which picture the preview shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Preview {
    Before,
    After,
}

/// A message shown under the buttons.
struct Note {
    ok: bool,
    text: String,
}

pub struct WidescreenApp {
    game_dir: String,
    report: Option<Result<ExeReport, String>>,
    modes: Vec<Mode>,
    desktop: Option<(u32, u32, u32)>,
    selected: (u32, u32),
    refresh: u32,
    fullscreen: bool,
    only_wide: bool,
    preview: Preview,
    /// The game's own 800x600 HUD rectangles, read once per folder.
    base_rects: Option<Result<Vec<(String, [i32; 4])>, String>>,
    /// Generated rectangles for `selected`, recomputed when the size changes.
    fitted: Option<((u32, u32), Result<Vec<(String, [i32; 4])>, String>)>,
    hud_installed_for: Option<String>,
    notes: Vec<Note>,
    /// Results of the screenshot crash check; rebuilt by `refresh_game` (read-only checks).
    crash_items: Vec<diagnose::Item>,
    /// Messages from the crash-check buttons.
    crash_notes: Vec<Note>,
    /// Experiment names "Play at ..." also turns on (remembered by prefs.rs).
    play_with: Vec<String>,
    /// Messages from the Experiments section.
    experiment_notes: Vec<Note>,
    /// NVIDIA driver settings for swkotor.exe, read at start and after each change.
    nvidia: Option<Result<crate::nvidia::Status, String>>,
    nvidia_notes: Vec<Note>,
    /// `--screenshot` target and the frame to take it on.
    screenshot: Option<(PathBuf, u64)>,
    frame: u64,
    captured: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    requested: bool,
}

impl WidescreenApp {
    /// Builds the app, finds the game and the monitor's modes. Nothing is written here.
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<(PathBuf, u64)>) -> Self {
        style(&cc.egui_ctx);
        let game_dir = LIKELY_FOLDERS
            .iter()
            .find(|f| Path::new(f).join("swkotor.exe").exists())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let modes = display::list_modes();
        let desktop = display::current_mode();
        let mut app = Self {
            game_dir,
            report: None,
            modes,
            desktop,
            selected: (1920, 1080),
            refresh: 60,
            fullscreen: true,
            only_wide: false,
            preview: Preview::After,
            base_rects: None,
            fitted: None,
            hud_installed_for: None,
            notes: Vec::new(),
            crash_items: Vec::new(),
            crash_notes: Vec::new(),
            play_with: crate::prefs::load_play_with(),
            experiment_notes: Vec::new(),
            nvidia: Some(crate::nvidia::read_status()),
            nvidia_notes: Vec::new(),
            screenshot,
            frame: 0,
            captured: Arc::new(Mutex::new(None)),
            requested: false,
        };
        app.refresh_game();
        app.pick_default_size();
        app
    }

    fn exe_path(&self) -> PathBuf {
        Path::new(&self.game_dir).join("swkotor.exe")
    }

    fn ini_path(&self) -> PathBuf {
        Path::new(&self.game_dir).join("swkotor.ini")
    }

    /// Re-reads the exe, the HUD files and the settings for the current folder.
    fn refresh_game(&mut self) {
        let exe = self.exe_path();
        if self.game_dir.trim().is_empty() || !exe.exists() {
            self.report = Some(Err("No swkotor.exe in this folder.".into()));
            self.base_rects = None;
            self.hud_installed_for = None;
            return;
        }
        self.report = Some(patch::inspect(&exe));
        self.base_rects = Some(hud::base_rects(Path::new(&self.game_dir)));
        self.fitted = None;
        self.hud_installed_for = hud::installed_for(Path::new(&self.game_dir));
        self.run_quick_check();
        self.record_history();
    }

    /// Turns one main change on or off by itself, so a problem can be traced to one change.
    /// The HUD routing and the made-to-fit HUD files only make sense together, so they move
    /// together; switching the size check off also takes the HUD out (it only matters then).
    fn toggle_patch(&mut self, index: usize, on: bool) {
        self.notes.clear();
        let exe = self.exe_path();
        let game = PathBuf::from(&self.game_dir);
        let p = patch::ALL_PATCHES[index];
        self.notes.push(note(patch::apply_optional(&exe, p, on)));
        if std::ptr::eq(p, &patch::HUD_ROUTING) {
            let r = if on {
                let (w, h) = self.selected;
                hud::install(&game, w, h)
            } else {
                hud::remove_ours(&game.join("Override")).map(|()| "Removed the made-to-fit HUD files.".to_string())
            };
            self.notes.push(note(r));
        }
        self.refresh_game();
    }

    /// Notes which of the tool's changes are on in the exe, so a later crash can be matched to
    /// them. Skipped in `--screenshot` runs, which must not write anything.
    fn record_history(&self) {
        if self.screenshot.is_some() {
            return;
        }
        let Some(Ok(r)) = &self.report else { return };
        let mut on: Vec<&str> = Vec::new();
        for (p, st) in patch::ALL_PATCHES.iter().zip(&r.states).chain(patch::OPTIONAL_PATCHES.iter().zip(&r.optional_states)) {
            if *st == PatchState::Patched {
                on.push(p.name);
            }
        }
        if self.hud_installed_for.is_some() {
            on.push("Made-to-fit HUD files");
        }
        let summary = if on.is_empty() { "nothing on (original game)".to_string() } else { on.join("; ") };
        // A failed history write only weakens the crash report; it must not stop the tool.
        let _ = crate::prefs::record_state(&summary);
    }

    /// The read-only part of the screenshot crash check (writes nothing).
    fn run_quick_check(&mut self) {
        let (large, patched) = match &self.report {
            Some(Ok(r)) => (
                r.optional_states.first() == Some(&PatchState::Patched),
                r.states.iter().any(|s| *s == PatchState::Patched),
            ),
            _ => (false, false),
        };
        self.crash_items = diagnose::quick_check(large, ini::hud_in_screenshots(&self.ini_path()), patched);
    }

    /// Starts on the size in the game's settings if it has one, else the desktop size.
    fn pick_default_size(&mut self) {
        if let Some(s) = ini::read_screen(&self.ini_path()) {
            if self.modes.iter().any(|m| (m.width, m.height) == (s.width, s.height)) {
                self.selected = (s.width, s.height);
                self.refresh = s.refresh;
                self.fullscreen = s.fullscreen;
                self.fix_refresh();
                return;
            }
        }
        if let Some((w, h, _)) = self.desktop {
            self.selected = (w, h);
            // Not the desktop's own rate: the game is safest at 60 frames a second.
            self.refresh = display::SAFE_HZ;
        } else if let Some(m) = self.modes.iter().find(|m| display::aspect_name(m.width, m.height) == "16:9") {
            self.selected = (m.width, m.height);
        }
        self.fix_refresh();
    }

    /// Keeps the refresh rate one the chosen size actually offers, preferring 60 Hz when the
    /// current one isn't offered (high frame rates crashed this game; see SAFE_HZ).
    fn fix_refresh(&mut self) {
        if let Some(m) = self.mode(self.selected) {
            if !m.refresh_rates.contains(&self.refresh) {
                self.refresh = if m.refresh_rates.contains(&display::SAFE_HZ) {
                    display::SAFE_HZ
                } else {
                    m.refresh_rates.iter().copied().filter(|r| *r <= display::SAFE_HZ).max().or(m.refresh_rates.last().copied()).unwrap_or(60)
                };
            }
        }
    }

    /// True when the game would honour "In a window" at the chosen size on this desktop.
    fn windowed_ok(&self) -> bool {
        display::windowed_possible(self.selected, self.desktop.map(|(w, h, _)| (w, h)))
    }

    fn mode(&self, size: (u32, u32)) -> Option<&Mode> {
        self.modes.iter().find(|m| (m.width, m.height) == size)
    }

    fn fitted_rects(&mut self) -> Option<&Result<Vec<(String, [i32; 4])>, String>> {
        let ready = matches!(self.report, Some(Ok(_)));
        if !ready {
            return None;
        }
        if self.fitted.as_ref().map(|f| f.0) != Some(self.selected) {
            let (w, h) = self.selected;
            let r = hud::generate(Path::new(&self.game_dir), w, h).map(|g| g.rects);
            self.fitted = Some((self.selected, r));
        }
        self.fitted.as_ref().map(|f| &f.1)
    }

    /// Patches the exe, writes the HUD files and the settings, in that order; stops at the first failure.
    fn apply(&mut self) {
        self.notes.clear();
        let (w, h) = self.selected;
        let game = PathBuf::from(&self.game_dir);
        let chosen: Vec<&'static patch::BytePatch> =
            patch::EXPERIMENTS.iter().copied().filter(|p| self.play_with.iter().any(|n| n == p.name)).collect();
        let steps: [Box<dyn Fn() -> Result<String, String>>; 4] = [
            Box::new({
                let exe = self.exe_path();
                move || patch::apply(&exe, true)
            }),
            // Only experiments the person picked for Play are switched on; the others keep
            // whatever state they were left in while testing.
            Box::new({
                let exe = self.exe_path();
                move || {
                    let mut said = Vec::new();
                    for p in &chosen {
                        patch::apply_optional(&exe, p, true)?;
                        said.push(p.name);
                    }
                    Ok(if said.is_empty() {
                        "No experiments are part of Play.".to_string()
                    } else {
                        format!("Also on, as chosen: {}.", said.join("; "))
                    })
                }
            }),
            Box::new({
                let game = game.clone();
                move || hud::install(&game, w, h)
            }),
            Box::new({
                let ini_path = self.ini_path();
                // The game forces full screen when a window wouldn't fit (sub_5f1830), so save what it will do.
                let fullscreen = self.fullscreen || !self.windowed_ok();
                let s = ScreenSettings { width: w, height: h, refresh: self.refresh, fullscreen };
                move || ini::save_screen(&ini_path, &s)
            }),
        ];
        for step in steps {
            match step() {
                Ok(t) => self.notes.push(Note { ok: true, text: t }),
                Err(t) => {
                    self.notes.push(Note { ok: false, text: t });
                    break;
                }
            }
        }
        self.refresh_game();
    }

    /// Puts the original code back and removes the HUD files this tool wrote.
    fn undo(&mut self) {
        self.notes.clear();
        match patch::apply(&self.exe_path(), false) {
            Ok(t) => self.notes.push(Note { ok: true, text: t }),
            Err(t) => self.notes.push(Note { ok: false, text: t }),
        }
        for p in patch::OPTIONAL_PATCHES {
            if let Err(t) = patch::apply_optional(&self.exe_path(), p, false) {
                self.notes.push(Note { ok: false, text: t });
            }
        }
        match hud::remove_ours(&Path::new(&self.game_dir).join("Override")) {
            Ok(()) => self.notes.push(Note { ok: true, text: "Removed the HUD files this tool made.".into() }),
            Err(t) => self.notes.push(Note { ok: false, text: t }),
        }
        self.notes.push(Note {
            ok: true,
            text: "The settings file keeps your size; the original game turns sizes it doesn't know into 800x600 by itself.".into(),
        });
        self.refresh_game();
    }

    /// Drives `--screenshot`: asks for a picture on the chosen frame, saves it and closes.
    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some((path, at)) = self.screenshot.clone() else { return };
        self.frame += 1;
        ctx.request_repaint();
        if self.frame >= at && !self.requested {
            self.requested = true;
            let slot = self.captured.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
            });
        }
        let taken = self.captured.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = taken {
            if let Err(e) = save_png(&path, &img) {
                eprintln!("Couldn't save the screenshot: {e}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Writes an egui image as PNG, making the folder if needed.
fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in &img.pixels {
        rgba.extend_from_slice(&p.to_array());
    }
    image::save_buffer(path, &rgba, w as u32, h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
}

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.selection.bg_fill = GOLD.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, GOLD);
    v.hyperlink_color = GOLD;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x26, 0x2E, 0x3E);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1E, 0x25, 0x33);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
    });
}

impl eframe::App for WidescreenApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.screenshot_step(&ctx);

        egui::Panel::top("title").frame(egui::Frame::new().fill(BG).inner_margin(14)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("KotOR Widescreen").size(24.0).strong().color(GOLD));
                ui.add_space(10.0);
                ui.label(RichText::new("Every screen size your monitor offers, with a HUD that fits it").size(14.0).color(MUTED));
            });
        });

        egui::Panel::left("game").exact_size(360.0).frame(egui::Frame::new().fill(PANEL).inner_margin(14)).show(ui, |ui| {
            self.game_panel(ui);
        });

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(14)).show(ui, |ui| {
            self.size_panel(ui);
        });
    }
}

impl WidescreenApp {
    fn game_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().id_salt("left").show(ui, |ui| self.game_panel_inner(ui));
    }

    fn game_panel_inner(&mut self, ui: &mut egui::Ui) {
        heading(ui, "1  Your game");
        ui.label(RichText::new("Game folder").color(MUTED));
        let edit = ui.add(egui::TextEdit::singleline(&mut self.game_dir).desired_width(f32::INFINITY));
        if edit.lost_focus() || ui.button("Look again").clicked() {
            self.refresh_game();
        }
        ui.add_space(6.0);
        // A switch flipped while drawing the report is applied after it, when the report isn't borrowed.
        let mut pending_toggle: Option<(usize, bool)> = None;
        match &self.report {
            Some(Ok(r)) => {
                status(ui, true, "Found swkotor.exe");
                if r.is_known_original() {
                    status(ui, true, "Recognised: the unmodified v1.03 game");
                } else if r.all_sites_recognised() {
                    status(ui, true, "Recognised the parts this tool changes");
                } else {
                    status(ui, false, "This copy differs where the changes go; it will be left alone");
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Changes to the game").strong());
                ui.label(
                    RichText::new("Switch any of them off on its own to find which one a problem comes from.")
                        .small()
                        .color(MUTED),
                );
                let states = r.states.clone();
                let mut toggle: Option<(usize, bool)> = None;
                for (i, (p, s)) in patch::ALL_PATCHES.iter().zip(&states).enumerate() {
                    let mut on = *s == PatchState::Patched;
                    let known = *s != PatchState::Unknown;
                    ui.horizontal(|ui| {
                        let label = match s {
                            PatchState::Partial => format!("{} (half done)", p.name),
                            PatchState::Unknown => format!("{} (can't tell)", p.name),
                            _ => p.name.to_string(),
                        };
                        let resp = ui
                            .add_enabled(known, egui::Checkbox::new(&mut on, label))
                            .on_hover_text(format!("{}\n\nChanges the game code at {}.", p.explanation, p.addresses()));
                        if resp.changed() {
                            toggle = Some((i, on));
                        }
                    });
                }
                pending_toggle = toggle;
                ui.horizontal(|ui| {
                    let (txt, col) = match &self.hud_installed_for {
                        Some(s) => (format!("for {s}"), OK),
                        None => ("none".to_string(), MUTED),
                    };
                    ui.label(RichText::new(txt).color(col).monospace());
                    ui.label("Made-to-fit HUD files");
                });
                if r.backup_exists {
                    ui.label(RichText::new("A copy of the original game file is kept beside it.").small().color(MUTED));
                }
            }
            Some(Err(e)) => status(ui, false, e),
            None => {}
        }
        if let Some((i, on)) = pending_toggle {
            self.toggle_patch(i, on);
        }

        ui.add_space(12.0);
        // The driver settings come first: every recorded crash was inside NVIDIA's driver.
        self.nvidia_panel(ui);
        ui.add_space(8.0);
        self.experiments_panel(ui);
        ui.add_space(8.0);
        self.keyboard_panel(ui);
        ui.add_space(8.0);
        self.crash_panel(ui);

        ui.add_space(12.0);
        egui::CollapsingHeader::new(RichText::new("What the game does (found in its code)").strong())
            .default_open(false)
            .show(ui, |ui| {
                for line in [
                    "Only five sizes pass a check: 800x600, 1024x768, 1280x960, 1280x1024, 1600x1200. Anything else becomes 800x600.",
                    "The 3D view already widens with the screen, so 16:9 shows more to the sides instead of stretching.",
                    "Menus are 640x480 boxes centred on the screen at every size.",
                    "The HUD is one fixed-pixel file per size; other sizes got the 800x600 one stuck in the top-left corner.",
                    "Above 85 Hz the game falls back to 60 Hz unless told it may use more.",
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("•").color(GOLD));
                        ui.label(RichText::new(line).size(13.0));
                    });
                }
            });
    }

    /// "Experiments": changes still being tested. Each is off until switched on, can be switched
    /// off again on its own, and becomes part of "Play at ..." only when its second box is ticked
    /// (remembered between runs), so a winner can join the main workflow without new code.
    fn experiments_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Experiments (for testing)").strong())
            .default_open(true)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "Fixes for the keyboard and mouse-look trouble, still being tested. They are off until you switch them on, \
                         and Play leaves them as they are unless you tick \"Also turn on with Play\". Undo everything switches them off.",
                    )
                    .small()
                    .color(MUTED),
                );
                let Some(Ok(r)) = &self.report else {
                    ui.label(RichText::new("Pick the game folder first.").color(MUTED));
                    return;
                };
                let states: Vec<PatchState> = patch::EXPERIMENTS
                    .iter()
                    .map(|e| {
                        patch::OPTIONAL_PATCHES
                            .iter()
                            .position(|p| std::ptr::eq(*p, *e))
                            .and_then(|i| r.optional_states.get(i).copied())
                            .unwrap_or(PatchState::Unknown)
                    })
                    .collect();
                let mut flip: Option<(&'static patch::BytePatch, bool)> = None;
                let mut play_changed = false;
                for (e, st) in patch::EXPERIMENTS.iter().zip(&states) {
                    ui.add_space(4.0);
                    let mut on = *st == PatchState::Patched;
                    let resp = ui
                        .add_enabled(*st != PatchState::Unknown, egui::Checkbox::new(&mut on, RichText::new(e.name).strong()))
                        .on_hover_text(format!("{}\n\nChanges the game code at {}.", e.explanation, e.addresses()));
                    if resp.changed() {
                        flip = Some((*e, on));
                    }
                    ui.indent(e.name, |ui| {
                        ui.label(RichText::new(e.explanation).small().color(MUTED));
                        let mut with_play = self.play_with.iter().any(|n| n == e.name);
                        if ui.checkbox(&mut with_play, "Also turn on with Play").changed() {
                            self.play_with.retain(|n| n != e.name);
                            if with_play {
                                self.play_with.push(e.name.to_string());
                            }
                            play_changed = true;
                        }
                    });
                }
                if let Some((p, on)) = flip {
                    self.experiment_notes = vec![note(patch::apply_optional(&self.exe_path(), p, on))];
                    self.refresh_game();
                }
                if play_changed {
                    self.experiment_notes = vec![match crate::prefs::save_play_with(&self.play_with) {
                        Ok(()) if self.play_with.is_empty() => Note { ok: true, text: "Play now leaves every experiment as it is.".into() },
                        Ok(()) => Note { ok: true, text: format!("Play will also turn on: {}.", self.play_with.join("; ")) },
                        Err(t) => Note { ok: false, text: t },
                    }];
                }
                for n in &self.experiment_notes {
                    status(ui, n.ok, &n.text);
                }
            });
    }

    /// "NVIDIA driver": the two per-program driver settings for swkotor.exe that commonly make
    /// old OpenGL games crash inside nvoglv32.dll, with one button to set the old-game-safe
    /// values and one to put back what was there.
    fn nvidia_panel(&mut self, ui: &mut egui::Ui) {
        use crate::nvidia;
        egui::CollapsingHeader::new(RichText::new("NVIDIA driver").strong())
            .default_open(true)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "Every game crash Windows recorded on this PC happened inside NVIDIA's OpenGL driver, with and without this mod's changes. \
                         These two driver settings for the game are the usual cause in old OpenGL games.",
                    )
                    .small()
                    .color(MUTED),
                );
                let mut refresh = false;
                match &self.nvidia {
                    Some(Ok(st)) => {
                        if !st.has_profile {
                            status(ui, true, "The driver has no profile for the game yet; one is made when you change these.");
                        }
                        status(
                            ui,
                            st.threaded == Some(2),
                            &format!("Threaded optimization: {}", nvidia::describe(nvidia::THREADED_OPTIMIZATION, st.threaded)),
                        );
                        status(
                            ui,
                            st.present == Some(0),
                            &format!("OpenGL present method: {}", nvidia::describe(nvidia::PRESENT_METHOD, st.present)),
                        );
                        let safe = st.is_safe();
                        ui.horizontal_wrapped(|ui| {
                            let make = ui
                                .add_enabled(!safe, egui::Button::new("Use old-game-safe NVIDIA settings for KotOR"))
                                .on_hover_text("Threaded optimization off and the native present method, for swkotor.exe only (the same as setting them in the NVIDIA Control Panel's Program Settings). The values found now are remembered.");
                            if make.clicked() {
                                self.nvidia_notes = vec![note(nvidia::make_safe())];
                                refresh = true;
                            }
                            let back = ui.add_enabled(crate::prefs::has_nvidia_undo(), egui::Button::new("Put the NVIDIA settings back"));
                            if back.clicked() {
                                self.nvidia_notes = vec![note(nvidia::put_back())];
                                refresh = true;
                            }
                        });
                    }
                    Some(Err(e)) => status(ui, false, e),
                    None => {}
                }
                if refresh {
                    self.nvidia = Some(nvidia::read_status());
                }
                for n in &self.nvidia_notes {
                    status(ui, n.ok, &n.text);
                }
            });
    }

    /// "Keyboard not responding?": what the game's input code depends on (nothing this mod
    /// changes), the Windows keyboard settings that can swallow keys, and how to find the cause.
    fn keyboard_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Keyboard not responding?").strong())
            .default_open(true)
            .show(ui, |ui| {
                status(
                    ui,
                    true,
                    "The game's keyboard and mouse-look code doesn't use the screen size, and none of this mod's changes touch it.",
                );
                for item in diagnose::mouse_look_check(&self.ini_path()) {
                    status(ui, item.ok, &item.text);
                }
                status(
                    ui,
                    false,
                    "Screen-size changes rebuild the game's window, and the game can keep acting as if Ctrl (mouse look) is held. Try the Experiments above.",
                );
                for item in diagnose::keyboard_check() {
                    status(ui, item.ok, &item.text);
                }
                ui.label(
                    RichText::new(
                        "To find the cause, change one thing at a time and try the keys: 1) switch off \"Use the made-to-fit HUD\" above \
                         (the game's own HUD comes back, in the top-left corner); 2) play at a size other than your desktop's, e.g. 1920x1080, \
                         so the game switches the screen itself; 3) quit overlays. If keys still fail with everything off (Undo everything), it isn't this mod.",
                    )
                    .small()
                    .color(MUTED),
                );
            });
    }

    /// "Screenshot crashed the game?": what the game's capture code can trip on, what is set up
    /// that way on this PC now, and the fixes the person can choose.
    fn crash_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Screenshot crashed the game?").strong())
            .default_open(true)
            .show(ui, |ui| {
                for item in &self.crash_items {
                    status(ui, item.ok, &item.text);
                }
                ui.add_space(4.0);
                let ready = matches!(&self.report, Some(Ok(_)));
                let large_on = matches!(&self.report, Some(Ok(r)) if r.optional_states.first() == Some(&PatchState::Patched));
                ui.add_enabled_ui(ready, |ui| {
                    if ui
                        .button("Turn off Print Screen opening the Snipping Tool…")
                        .on_hover_text("Opens Windows Settings → Accessibility → Keyboard. Switch off \"Use the Print screen key to open screen capture\".")
                        .clicked()
                    {
                        let r = diagnose::open_keyboard_settings();
                        self.crash_notes = vec![match r {
                            Ok(()) => Note { ok: true, text: "Opened Settings: switch off \"Use the Print screen key to open screen capture\".".into() },
                            Err(t) => Note { ok: false, text: t },
                        }];
                    }
                    if ui
                        .button("Include the HUD in screenshots (simpler, safer capture)")
                        .on_hover_text("Sets GUIsInScreenShot=1 in the game's settings, so the game saves the frame as shown instead of drawing the scene again.")
                        .clicked()
                    {
                        let r = ini::save_key(&self.ini_path(), "Game Options", "GUIsInScreenShot", "1");
                        self.crash_notes = vec![note(r)];
                        self.run_quick_check();
                    }
                    let label = if large_on { "Back to 2 GB of memory" } else { "Let the game use up to 4 GB of memory" };
                    if ui.button(label).on_hover_text(patch::LARGE_ADDRESS.explanation).clicked() {
                        let r = patch::apply_optional(&self.exe_path(), &patch::LARGE_ADDRESS, !large_on);
                        self.crash_notes = vec![note(r)];
                        self.refresh_game();
                    }
                    if ui
                        .button("Find the game's last crashes")
                        .on_hover_text("Reads Windows' own crash records for swkotor.exe and says which program file the crash happened in.")
                        .clicked()
                    {
                        self.crash_notes = match diagnose::last_game_crashes(5) {
                            Ok(list) if list.is_empty() => vec![Note { ok: true, text: "Windows has no recorded crash of the game.".into() }],
                            Ok(list) => {
                                let all = list.clone();
                                list.into_iter()
                                .map(|(when, module, offset)| {
                                    let same = all.iter().filter(|(w, m, o)| *w != when && *m == module && *o == offset).count();
                                    let in_game = module.eq_ignore_ascii_case("swkotor.exe");
                                    let whose = if in_game {
                                        "inside the game itself".to_string()
                                    } else if module.to_ascii_lowercase().starts_with("nvogl") {
                                        format!("inside {module}, NVIDIA's OpenGL driver, not the game")
                                    } else {
                                        format!("inside {module}, not the game")
                                    };
                                    let mut text = format!("{when}: crashed {whose} (offset {offset}).");
                                    if same > 0 {
                                        text.push_str(&format!(" Same spot as {same} other crash(es) listed."));
                                    }
                                    match crate::prefs::state_at(&when) {
                                        Some(st) => text.push_str(&format!(" On at the time: {st}.")),
                                        None => text.push_str(" (From before the tool kept a history.)"),
                                    }
                                    Note { ok: !in_game, text }
                                })
                                .collect()
                            }
                            Err(t) => vec![Note { ok: false, text: t }],
                        };
                    }
                    if ui.button("Check the game folder accepts new files").clicked() {
                        self.crash_notes = vec![match diagnose::folder_writable(Path::new(&self.game_dir)) {
                            Ok(()) => Note { ok: true, text: "The game folder accepts new files, so saving the picture isn't the problem.".into() },
                            Err(e) => Note {
                                ok: false,
                                text: format!("The game can't create files here ({e}); its screenshot code crashes when that happens. Allow the folder in Windows Security's ransomware protection, or move the game."),
                            },
                        }];
                    }
                });
                for n in &self.crash_notes {
                    status(ui, n.ok, &n.text);
                }
                ui.label(
                    RichText::new(
                        "To tell whether this mod is the cause: press Undo everything, play at 1600x1200 and take a screenshot. \
                         If it still crashes, it's the original game or another program.",
                    )
                    .small()
                    .color(MUTED),
                );
            });
    }

    fn size_panel(&mut self, ui: &mut egui::Ui) {
        heading(ui, "2  Screen size");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.only_wide, "Only widescreen sizes");
            if let Some((w, h, hz)) = self.desktop {
                ui.label(RichText::new(format!("Your desktop: {w}x{h} at {hz} Hz")).color(MUTED));
            }
        });
        let modes: Vec<Mode> = self
            .modes
            .iter()
            .filter(|m| !self.only_wide || (m.width as f32 / m.height as f32) > 1.4)
            .cloned()
            .collect();
        egui::ScrollArea::horizontal().id_salt("modes").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(ui.available_width().max(600.0));
                for m in &modes {
                    let size = (m.width, m.height);
                    let label = format!("{}x{}  {}", m.width, m.height, m.aspect_name());
                    let mut text = RichText::new(label).monospace();
                    if display::allowed_by_original_game(m.width, m.height) {
                        text = text.color(MUTED);
                    }
                    let resp = ui.selectable_label(self.selected == size, text);
                    if resp.clicked() {
                        self.selected = size;
                        self.fix_refresh();
                    }
                }
            });
        });
        ui.label(RichText::new("Grey sizes already worked in the original game.").small().color(MUTED));

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Refresh rate");
            let rates = self.mode(self.selected).map(|m| m.refresh_rates.clone()).unwrap_or_else(|| vec![60]);
            egui::ComboBox::from_id_salt("hz").selected_text(format!("{} Hz", self.refresh)).show_ui(ui, |ui| {
                for r in rates {
                    let label = if r > display::SAFE_HZ { format!("{r} Hz (may crash)") } else { format!("{r} Hz") };
                    ui.selectable_value(&mut self.refresh, r, label);
                }
            });
            ui.add_space(16.0);
            ui.radio_value(&mut self.fullscreen, true, "Full screen");
            let windowed_ok = self.windowed_ok();
            if !windowed_ok {
                self.fullscreen = true;
            }
            ui.add_enabled_ui(windowed_ok, |ui| {
                ui.radio_value(&mut self.fullscreen, false, "In a window");
            })
            .response
            .on_disabled_hover_text("The game only opens in a window when your desktop is bigger than the game in both directions; otherwise it goes full screen.");
        });
        if self.refresh > display::SAFE_HZ {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "At {} Hz the game runs at {} frames a second; on this PC it crashed above 60 until the frame rate was capped.",
                        self.refresh, self.refresh
                    ))
                    .small()
                    .color(WARN),
                );
                if ui.small_button("Use 60 Hz").clicked() {
                    self.refresh = display::SAFE_HZ;
                    self.fix_refresh();
                }
            });
        } else {
            ui.label(RichText::new("60 Hz with V-Sync on keeps the game at 60 frames a second, which this game handles best.").small().color(MUTED));
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            heading(ui, "3  Preview");
            ui.add_space(12.0);
            ui.selectable_value(&mut self.preview, Preview::Before, "Original game");
            ui.selectable_value(&mut self.preview, Preview::After, "With this mod");
        });
        let avail = ui.available_size();
        // Leaves room for the caption line and the buttons under the preview.
        let preview_h = (avail.y - 96.0).max(180.0);
        self.draw_preview(ui, Vec2::new(avail.x, preview_h));

        ui.add_space(10.0);
        let can_apply = matches!(&self.report, Some(Ok(r)) if r.all_sites_recognised());
        ui.horizontal(|ui| {
            let (w, h) = self.selected;
            let apply = egui::Button::new(RichText::new(format!("Play at {w}x{h}")).size(16.0).strong().color(BG))
                .fill(GOLD)
                .min_size(Vec2::new(200.0, 36.0));
            if ui.add_enabled(can_apply, apply).on_hover_text("Changes the game file (a copy of the original is kept), makes the HUD and saves the size in the game's settings.").clicked() {
                self.apply();
            }
            let undo = egui::Button::new(RichText::new("Undo everything").size(14.0)).min_size(Vec2::new(150.0, 36.0));
            if ui.add_enabled(can_apply, undo).clicked() {
                self.undo();
            }
        });
        for n in &self.notes {
            status(ui, n.ok, &n.text);
        }
    }

    /// Draws the chosen screen with the centred menu box and the HUD, before or after the mod.
    fn draw_preview(&mut self, ui: &mut egui::Ui, max: Vec2) {
        let (w, h) = self.selected;
        let preview = self.preview;
        let rects: Result<Vec<(String, [i32; 4])>, String> = match preview {
            Preview::Before => self.base_rects.clone().unwrap_or_else(|| Err("Pick the game folder to see its HUD.".into())),
            Preview::After => {
                if hud::has_builtin_hud(w, h) {
                    // The game's own HUD for this size; the 800x600 one scaled up shows its shape well.
                    self.base_rects.clone().map(|r| r.map(|v| scale_rects(v, w, h))).unwrap_or_else(|| Err("Pick the game folder to see its HUD.".into()))
                } else {
                    self.fitted_rects().cloned().unwrap_or_else(|| Err("Pick the game folder to see its HUD.".into()))
                }
            }
        };
        // In the original game every unknown size became 800x600.
        let shown = match preview {
            Preview::Before if !display::allowed_by_original_game(w, h) => (800, 600),
            _ => (w, h),
        };

        let aspect = shown.0 as f32 / shown.1 as f32;
        let mut size = Vec2::new(max.x, max.x / aspect);
        if size.y > max.y {
            size = Vec2::new(max.y * aspect, max.y);
        }
        let mut size = size;
        size.y -= 22.0; // caption line under the picture
        size.x = size.y * aspect;
        let (outer, _) = ui.allocate_exact_size(Vec2::new(max.x, size.y + 22.0), egui::Sense::hover());
        let screen = Rect::from_min_size(Pos2::new(outer.center().x - size.x / 2.0, outer.min.y), size);
        let p = ui.painter_at(outer);
        let k = size.x / shown.0 as f32;
        let to = |r: [i32; 4]| {
            Rect::from_min_size(
                screen.min + Vec2::new(r[0] as f32 * k, r[1] as f32 * k),
                Vec2::new(r[2] as f32 * k, r[3] as f32 * k),
            )
        };

        // A simple night-sky gradient stands in for the game's 3D view.
        let top = Color32::from_rgb(0x1B, 0x2A, 0x45);
        let bottom = Color32::from_rgb(0x3A, 0x2A, 0x22);
        let bands = 24;
        for i in 0..bands {
            let t0 = i as f32 / bands as f32;
            let t1 = (i + 1) as f32 / bands as f32;
            let c = lerp(top, bottom, t0);
            let band = Rect::from_min_max(
                Pos2::new(screen.min.x, screen.min.y + screen.height() * t0),
                Pos2::new(screen.max.x, screen.min.y + screen.height() * t1 + 1.0),
            );
            p.rect_filled(band, CornerRadius::ZERO, c);
        }
        p.rect_stroke(screen, CornerRadius::same(2), Stroke::new(2.0, GOLD.gamma_multiply(0.8)), StrokeKind::Outside);

        // Menus: a 640x480 box in the middle (sub_40ba20).
        let menu = to([(shown.0 as i32 - 640) / 2, (shown.1 as i32 - 480) / 2, 640, 480]);
        p.rect_stroke(menu, CornerRadius::same(4), Stroke::new(1.0, Color32::from_white_alpha(70)), StrokeKind::Inside);
        p.text(menu.center_bottom() - Vec2::new(0.0, 8.0), egui::Align2::CENTER_BOTTOM, "menus appear here", egui::FontId::proportional(12.0), Color32::from_white_alpha(90));

        match rects {
            Ok(list) => {
                for (tag, r) in &list {
                    if tag.contains("ARROW_MARGIN") || tag.contains("CMBTMSG") || tag.contains("CMBTMODE") || tag == "LBL_MAP" {
                        continue; // invisible helpers or full-width messages; they'd hide the rest
                    }
                    let rr = to(*r);
                    let c = if tag.starts_with("BTN") || tag.starts_with("TB_") { GOLD } else { Color32::from_rgb(0x8F, 0xC7, 0xFF) };
                    p.rect_filled(rr, CornerRadius::same(2), c.gamma_multiply(0.25));
                    p.rect_stroke(rr, CornerRadius::same(2), Stroke::new(1.0, c.gamma_multiply(0.9)), StrokeKind::Inside);
                }
            }
            Err(e) => {
                p.text(screen.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(14.0), MUTED);
            }
        }

        let caption = match preview {
            Preview::Before if !display::allowed_by_original_game(w, h) => {
                format!("Original game: {w}x{h} isn't allowed, so it runs at 800x600")
            }
            Preview::Before => format!("Original game at {w}x{h}"),
            Preview::After if hud::has_builtin_hud(w, h) => format!("{w}x{h}: the game's own HUD for this size"),
            Preview::After => format!("{w}x{h} ({}) with a HUD made for it", display::aspect_name(w, h)),
        };
        p.text(screen.center_bottom() + Vec2::new(0.0, 6.0), egui::Align2::CENTER_TOP, caption, egui::FontId::proportional(13.0), Color32::WHITE);
    }
}

/// The 800x600 HUD stretched to another size (only used to sketch the game's own layouts).
fn scale_rects(v: Vec<(String, [i32; 4])>, w: u32, h: u32) -> Vec<(String, [i32; 4])> {
    let sx = w as f32 / 800.0;
    let sy = h as f32 / 600.0;
    v.into_iter()
        .map(|(t, r)| {
            let r = [
                (r[0] as f32 * sx) as i32,
                (r[1] as f32 * sy) as i32,
                (r[2] as f32 * sx.min(sy)) as i32,
                (r[3] as f32 * sx.min(sy)) as i32,
            ];
            (t, r)
        })
        .collect()
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Turns a step result into a message line.
fn note(r: Result<String, String>) -> Note {
    match r {
        Ok(text) => Note { ok: true, text },
        Err(text) => Note { ok: false, text },
    }
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(17.0).strong().color(GOLD));
}

fn status(ui: &mut egui::Ui, ok: bool, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(if ok { "✔" } else { "✖" }).color(if ok { OK } else { WARN }));
        ui.label(text);
    });
}
