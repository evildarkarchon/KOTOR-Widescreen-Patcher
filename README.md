# KotOR Widescreen

A desktop widescreen and arbitrary-resolution patcher for **Star Wars: Knights of the Old Republic** (`swkotor.exe` GOG v1.03), built in Rust with `egui` / `eframe`.

KotOR Widescreen removes the original 5-resolution limit, generates a matching edge-anchored HUD and tooltip layout for any resolution your monitor supports, safely updates `swkotor.ini`, and includes driver, input, and crash diagnostics backed by static reverse engineering of the game executable.

![KotOR Widescreen screenshot](checks/round-0/screenshot.png)

---

## Why This Tool Exists

Static analysis of `swkotor.exe` (documented in [app/MECHANICS.md](app/MECHANICS.md)) shows how the original game handles screen sizes:

- **Hardcoded resolution whitelist (`sub_5f0c60`)**: Only `800×600`, `1024×768`, `1280×960`, `1280×1024`, and `1600×1200` are accepted. Any other resolution in `swkotor.ini` falls back to `800×600` and is hidden from the in-game Options menu.
- **Native Hor+ 3D rendering (`sub_45c540`)**: The 3D camera already reads `GL_VIEWPORT` and calls `gluPerspective` with a vertical FOV, so widescreen aspect ratios (`16:9`, `16:10`, `21:9`, `32:9`, etc.) naturally expand horizontal field of view without stretching.
- **Fixed-pixel HUD & width-only routing (`sub_68c100`, `sub_6277c0`)**: HUD layouts are stored as absolute pixel coordinates per resolution, and the chooser inspects width alone—causing sizes like `1280×720` or `1280×800` to load **no HUD or tooltip panel**, and non-standard widths to pin the `800×600` HUD in the top-left corner.

---

## Features

### Core Widescreen Patching
- **Allow every screen size** (`0x5f0c60`) — Bypasses the 5-resolution whitelist so both `swkotor.ini` and the in-game Options → Resolution list accept every 32-bit mode your monitor reports.
- **Dynamic made-to-fit HUD & tooltips** (`0x68c4de`, `0x68c529`, `0x62785f`) — Reads the game's original `mipc28x6.gui` (`800×600`) and `mipc216x12.gui` (`1600×1200`) directly from `chitin.key` and `data/gui.bif`, measures each control's edge/center/stretch anchor (`0`, `½`, or `1`), and writes a resolution-fitted `mipc28x6.gui` and `tooltip6X4.gui` into `Override/`. Built-in resolutions continue using the game's native layouts.
- **Interactive before/after preview** — Visualizes the centered `640×480` menu area and every HUD element at your chosen resolution before you apply changes.
- **Careful `swkotor.ini` editing** — Queries Windows display modes (`EnumDisplaySettingsW`, 32-bit, ≥`640×480`, ≥`60 Hz`), defaults to `60 Hz` with `V-Sync=1` for stability, sets `AllowHighMonitorFrequency=1` automatically above `85 Hz`, and only enables windowed mode (`FullScreen=0`, `AllowWindowedMode=1`) when the desktop is strictly larger than the chosen resolution in both dimensions (matching `sub_5f1830`). Preserves unrelated keys, comments, ordering, and line endings.
- **Safe verification & full undo** — Verifies exact bytes at every patch site before writing (refusing unrecognized binaries rather than corrupting them), saves one-time `.widescreen-backup` copies, tracks generated `Override/` files with a marker file, and lets you toggle each core patch individually or click **Undo everything** to restore the original executable and remove generated HUD files.

### Stability, Driver & Diagnostic Tools
- **NVIDIA driver profile manager** — Uses NVAPI DRS (`nvapi64.dll` / `nvapi.dll`) to inspect and set two per-program OpenGL settings for `swkotor.exe` only:
  - **Threaded optimization** (`0x20C1221E`) → `off`
  - **Vulkan/OpenGL present method** (`0x20D690F8`) → `prefer native`
  - Remembers your previous values so **Put the NVIDIA settings back** restores them cleanly.
- **Experimental fixes (opt-in)** — Disabled by default, individually toggleable, and optionally included in **Play at W×H** via *Also turn on with Play*:
  - **Release held keys when the game gets focus back** (`0x5e3ca7`, `0x73cf00`) — Clears stuck Ctrl (look-about, `0x8338F0`) and Shift (`0x8338F8`) flags after window rebuilds/focus loss (leaves mouse buttons untouched).
  - **Keep the screen size for movies and area loads** (`0x403d87`, `0x403ea7`) — Skips redundant `640×480` resolution switches and OpenGL context rebuilds during movies, cutscenes, and area loads while keeping the initial startup size switch.
- **Keyboard & mouse-look check** — Reads `Mouse Look` and look-about bindings (`Action219`/`Action220`) from `swkotor.ini`, checks Windows Filter Keys / Sticky Keys flags, and lists running overlays that can intercept input.
- **Screenshot & crash diagnostics** — Detects Windows Print Screen Snipping Tool capture and running overlay/capture apps, offers one-click `GUIsInScreenShot=1` and the optional **Large Address Aware (4 GB)** PE header flag (`0x926`), tests game folder write permissions, and reads Windows Application Event Log crashes (Event ID `1000` via `wevtutil`) for `swkotor.exe` correlated with your patch history.

---

## Requirements

- **OS**: Windows (primary target; Win32 display enumeration, registry checks, Event Log queries, and NVAPI DRS require Windows).
- **Game**: *Star Wars: Knights of the Old Republic* **GOG v1.03** (`swkotor.exe`, 4,042,752 bytes, SHA-256 `9c10e0450a6eeca417e036e3cde7474fed1f0a92aab018446d156944dea91435`).
- **Build toolchain**: [Rust](https://www.rust-lang.org/tools/install) supporting **Edition 2024** (Rust 1.85+).

---

## Building & Running

```powershell
cd app
cargo run --release
```

To build a standalone executable without launching it:

```powershell
cd app
cargo build --release
# Output: app\target\release\kotor-widescreen.exe
```

### Usage

1. **Select your game folder**: On startup, the app searches common GOG, Steam, and LucasArts installation directories for `swkotor.exe`. You can also paste any folder path and click **Look again**.
2. **Pick a resolution & refresh rate**: Choose any mode supported by your monitor (toggle **Only widescreen sizes** to filter, or pick `60 Hz` for best stability).
3. **Preview & apply**: Toggle between **Original game** and **With this mod** in the preview pane, then click **Play at W×H** to patch `swkotor.exe`, generate the HUD files in `Override/`, and save `swkotor.ini`.
4. **Optional troubleshooting**: Use the **NVIDIA driver**, **Experiments (for testing)**, **Keyboard not responding?**, and **Screenshot crashed the game?** panels on the left if you encounter driver crashes, stuck mouse-look, or screenshot issues.
5. **Revert anytime**: Click **Undo everything** to restore `swkotor.exe` (including all optional/experimental patches) and delete the generated `Override/` files.

### CLI Options

| Flag | Description |
|---|---|
| `--nvidia-status` | Read-only console check of the NVIDIA driver profile for `swkotor.exe` (run with a debug build `cargo run -- --nvidia-status` so stdout is attached to the console). |
| `--screenshot <path>` / `--screenshot=<path>` | Opens the window without stealing focus, captures a PNG screenshot after 120 frames, and exits without modifying game files or history. |

---

## Files Touched & Backups

### Inside the Game Folder
- `swkotor.exe` — Patched in place after byte verification.
- `swkotor.exe.widescreen-backup` — One-time backup of the unmodified executable created before the first patch.
- `swkotor.ini` — Updates screen/graphics (and optionally `GUIsInScreenShot`) settings.
- `swkotor.ini.widescreen-backup` — One-time backup of `swkotor.ini` created before the first edit.
- `Override/mipc28x6.gui`, `Override/tooltip6X4.gui`, `Override/kotor-widescreen-files.txt` — Generated only for non-built-in resolutions. The tool refuses to overwrite existing HUD files from other mods and only removes files listed in its marker file.

### Per-User Tool State (`%APPDATA%\kotor-widescreen\`)
- `play-with.txt` — Experiments enabled with **Also turn on with Play**.
- `history.txt` — Timestamped history of active patches used by **Find the game's last crashes**.
- `nvidia-undo.txt` — Saved pre-change NVIDIA driver settings for **Put the NVIDIA settings back**.

---

## Testing

Run the unit tests from `app/`:

```powershell
cd app
cargo test
```

Optional environment variables enable tests against a game installation (skipped automatically when unset):

- `KOTOR_DIR=<path-to-game>` — Runs a **read-only** HUD generation test (`hud::tests::generates_from_real_game_when_available`) against a real KotOR folder.
- `KOTOR_SCRATCH=<path-to-copy>` — Runs the end-to-end patch, HUD, INI, and undo round-trip test (`e2e_tests::full_flow_on_scratch_copy`) against a **throwaway copy** containing `swkotor.exe`, `swkotor.ini`, `chitin.key`, and `data/gui.bif`. Do not point `KOTOR_SCRATCH` at your live installation.

---

## Repository Layout

```text
.
├── app/
│   ├── Cargo.toml           # Rust package manifest (kotor-widescreen)
│   ├── MECHANICS.md         # Reverse-engineering notes, addresses, and patch details
│   ├── mechanics.json       # Structured mechanics reference
│   ├── src/
│   │   ├── main.rs          # Entry point, window setup, CLI flags
│   │   ├── app.rs           # egui UI, workflow orchestration, HUD preview renderer
│   │   ├── patch.rs         # Verified binary patches, backups, legacy patch detection
│   │   ├── hud.rs           # KEY/BIF/GFF reader and anchor-based HUD/tooltip generator
│   │   ├── display.rs       # Windows display mode enumeration and aspect/refresh rules
│   │   ├── ini.rs           # Format-preserving swkotor.ini reader/writer
│   │   ├── nvidia.rs        # NVAPI DRS reader/writer for per-app OpenGL settings
│   │   ├── diagnose.rs      # Overlay, registry, mouse-look, writability, and crash log checks
│   │   ├── prefs.rs         # Per-user settings, patch history, and NVIDIA undo store
│   │   └── e2e_tests.rs     # Optional scratch-copy end-to-end test
│   └── tools/
│       ├── dump_gui.py      # Read-only Python helper to dump .gui (GFF V3.2) control rects
│       └── dump_2da.py      # Read-only Python helper to dump binary .2da (2DA V2.b) tables
├── capture/                 # Binary inspection metadata
├── checks/                  # Verification screenshots
└── investigation.cany/      # Reverse-engineering evidence and investigation notes
```

### Python Research Helpers

Two standalone read-only Python 3 scripts live in `app/tools/` for inspecting game archives without modifying them:

```powershell
python -I app/tools/dump_gui.py "<game-folder>" mipc28x6 mipc216x12
python -I app/tools/dump_2da.py "<game-folder>" keymap look
```

---

## Known Limitations

- **GOG v1.03 only**: Patch offsets are verified against the GOG v1.03 `swkotor.exe` build. Other builds (such as Steam builds with different offsets or DRM wrappers) will be safely rejected without modifying the executable.
- **In-game resolution switching**: Changing to another non-standard resolution from inside the game's Options menu keeps using the `Override/` HUD generated for the resolution last applied in KotOR Widescreen until you re-apply in the tool.
- **Menus & loading screens**: In-game menus remain centered `640×480` boxes (`sub_40ba20`), and loading screens at non-standard sizes continue using the `800×600` background art (`sub_40a3e0`).
