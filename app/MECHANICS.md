# swkotor.exe (GOG v1.03) — screen size and aspect ratio mechanics

Target: `swkotor.exe`, 4,042,752 bytes, SHA-256
`9c10e0450a6eeca417e036e3cde7474fed1f0a92aab018446d156944dea91435`, x86 PE, image base 0x400000.
Everything below was read statically from the decompiled/disassembled program; nothing was run.
Every function named here was read twice: with the built-in lifter/disassembler and with Ghidra
12.1.4 pseudo-C (`native_function_pseudocode`); both readings agree. The Ghidra forms of the key
rules are quoted in section 7.

## 1. The resolution whitelist (the one thing that blocks 16:9)

| What | Where | Value |
|---|---|---|
| Whitelist function | `sub_5f0c60` (file offset `0x1f0c60`) | accepts only 800x600, 1024x768, 1280x960, 1280x1024, 1600x1200 |
| Calling convention | `sub_5f0c60` | `stdcall(width, height)`, returns 1/0, `ret 8` |
| Fallback when rejected | `sub_5f0ce0` | Width=800, Height=600 (0x320 / 0x258) |
| Options-menu filter | `sub_6e0710` → `sub_5ee2b0` → `sub_5f0c60` | every `EnumDisplaySettingsA` mode is dropped unless whitelisted |

Original bytes at file offset `0x1f0c60`: `8B 44 24 04 3D 20 03 00` (`mov eax,[esp+4]; cmp eax,0x320`).

**Patch:** `B8 01 00 00 00 C2 08 00` (`mov eax,1; ret 8`). The function then accepts every size, so
both the ini values and the in-game Options → Resolution list allow every mode the monitor reports.
The remaining bytes of the old function become unreachable; nothing else jumps into its middle
(only two references, both to its entry: `0x5ee2b3`, `0x5f0fa9`).

## 2. Settings read from `.\swkotor.ini` — `sub_5f0ce0`, `sub_5ed860`

Section `[Graphics Options]` (string at `0x73d6ac`), file name string at `0x73d648`.

| Key | Effect | Source |
|---|---|---|
| `Width`, `Height` | screen size; validated by `sub_5f0c60`, stored in globals `0x78d1d4` / `0x78d1d8` | `sub_5f0ce0` |
| `RefreshRate` | stored in `0x78d1dc`; below 60 → 60 | `sub_5f0ce0` |
| `AllowHighMonitorFrequency` | when 0/missing, any RefreshRate above 85 is reset to 60, and the Options list hides modes above 85 Hz (float 85.0 at `0x752c90`) | `sub_5f0ce0`, `sub_6e0710` |
| colour depth | forced to 32 bits | `sub_5f0ce0` |
| `FullScreen` | fullscreen on/off | `sub_5ed860` @ `0x5f8e44` |
| `AllowWindowedMode` | global `0x7a3a30`; when 0 the mode switch (`sub_5f1830`) forces fullscreen | `sub_5ed860` @ `0x5f86a2` |

The Options menu writes `Width`, `Height`, `RefreshRate` back to the ini when a size is picked
(`sub_6df690`).

## 3. 3D picture: already correct for widescreen (no patch)

`sub_45c540` reads `GL_VIEWPORT` (`glGetIntegerv(0xBA2)`), computes
`aspect = viewport_width / viewport_height` and calls `gluPerspective(fovY, aspect, near, far)`
through `sub_45c300`. The field of view is **vertical** (`[camera+0x1d0]`), so a wider screen
shows more to the sides ("Hor+") instead of stretching. Frustum planes use `tan(fovY * 0.5)`
(0.5 at `0x73e9ac`).

## 4. Menus and HUD

| What | Where | Rule |
|---|---|---|
| Menu panels | `sub_40ba20` | offset by `-(screenW-640)/2`, `-(screenH-480)/2`: every menu is a 640x480 box centred on the screen |
| HUD layout | `sub_68c100` | width 1600 → `mipc216x12`, 1280 → `mipc212x9`/`mipc212x10` by height, 1024 → `mipc210x7`, any other width → `mipc28x6` (800x600 layout); for width ≥ 1024 the HUD root is sized to the full screen |
| Tooltip layout | `sub_6277c0` | 1600 → `tooltip16X12`, 1280 → `12X9`/`12x10`, 1024 → `10X8`, 800 → `8X6`, other → `tooltip6X4` |
| Font size | `sub_40b360` | width < 1280 → font suffix `a`, ≥ 1280 → `b` (larger) |
| Loading screen | `sub_67a710` → `sub_40a3e0` | picks `load` + size name; unknown sizes use `800x600` art |

## 5. The HUD files and how each part follows the screen

The HUD files (`mipc28x6`, `mipc210x7`, `mipc212x9`, `mipc216x12` in `data/gui.bif`;
`mipc212x10` in `patch.erf`) place every control in absolute pixels for one exact size, and
sub_68c100 sets bit 1 of the panel flags (`or [esi+0x44],1` at `0x68c57d`), which skips the
menu-style centring in sub_40ba20. So at any other size the 800x600 HUD sits in the top-left
800x600 corner of the screen.

Comparing `mipc28x6` (800x600) with `mipc216x12` (1600x1200), control by TAG (108 controls,
same tags), every control moves by 0, ½ or all of the extra width/height (±2 px):

| Share of extra (x, y, w, h) | Controls | Meaning |
|---|---|---|
| (0, 0, 0, 0) | 29 | top-left: minimap, party name/health, target buttons |
| (0, 1, 0, 0) | 38 | bottom-left: party portraits, pause/solo/stealth toggles |
| (1, 1, 0, 0) | 19 | bottom-right: action bar, action description |
| (1, 0, 0, 0) | 9 | top-right: menu buttons (EQU, INV, CHAR, ABI, MSG, JOU, MAP, OPT) |
| (½, 1, 0, 0) | 10 | bottom-centre: combat queue, clear buttons, combat backgrounds |
| (0, 0, 1, 0) | 2 | stretch across: combat message bars |
| (0, 0, 1, 1) | 1 | stretch both: LBL_ARROW_MARGIN |

The tool measures these shares from the two files at run time and writes
`left + share_x × (W − 800)` etc. into a copy of `mipc28x6` (EXTENT LEFT/TOP/WIDTH/HEIGHT are
GFF INT fields stored in the field table, so the file is changed in place, same 76,322 bytes),
with the root panel set to W×H. `tooltip6X4` gets its root panel set to W×H (the tooltip label
is moved to the pointer by the game). Both go to `Override\`, with a marker file
`kotor-widescreen-files.txt` so Undo only removes the tool's own files.

### HUD routing patch (sub_68c100, two sites)

The original chooser looks at the width only, so 1280x720/1280x800 load **no** HUD (the 1280
branch `jne 0x68c57d` skips the load) and 1600x900 or 1024x600 get a HUD for a taller screen.
The patch reads `[mgr+0x6c]` (width) and `[mgr+0x6e]` (height) as one dword and only takes a
built-in layout on an exact match; anything else falls to the `mipc28x6` block = the generated file.

| Site | File offset | Original | Patched |
|---|---|---|---|
| 0x68c4de | 0x28c4de | `0F BF 41 6C 3D 00 04 00 00 B3 29 88 9C 24 D4 01 00 00 74 71 3D 00 05 00 00 74 30 3D 40 06 00 00 74 15` | `B3 29 88 9C 24 D4 01 00 00 8B 41 6C 3D 00 04 00 03 74 72 3D 40 06 B0 04 74 1D EB 2F 90 90 90 90 90 90` |
| 0x68c529 | 0x28c529 | `0F BF 41 6E 2D C0 03 00 00 74 1A 83 E8 40 75 44` | `3D 00 05 C0 03 74 1E 3D 00 05 00 04 75 C9 90 90` |

Jump targets kept: 0x68c563 (mipc210x7), 0x68c515 (mipc216x12), 0x68c54e (mipc212x9),
0x68c539 (mipc212x10), 0x68c500 (mipc28x6). The function's block list shows no other entry
into the rewritten bytes (only 0x68c4f7 jumped to 0x68c529).

### Tooltip routing patch (sub_6277c0)

At width 1280 with a height other than 960/1024, `jne 0x6278ba` at `0x62785f` skipped loading a
tooltip panel. `75 59` → `75 3F` sends it to the tooltip6X4 block at `0x6278a0`.

## 6. What the patcher tool does with this

* Checks the exe's bytes at `0x1f0c60` and its SHA-256 before touching anything.
* Backs up `swkotor.exe` and `swkotor.ini` once, then writes the three patches above (every site re-checked first).
* Lists the monitor's own modes (32-bit) with their aspect ratio, and writes `Width`, `Height`,
  `RefreshRate`, `FullScreen`, `AllowWindowedMode` and, above 85 Hz, `AllowHighMonitorFrequency=1`.
* For sizes without a built-in HUD, writes the made-to-fit HUD and tooltip panel to Override;
  for the five built-in sizes it removes them again.
* Undo restores the original bytes (byte-identical to the backup) and removes its Override files.

## 7. Rules confirmed in Ghidra pseudo-C (and what the tool does with each)

| Function | Rule as decompiled | Used in the tool |
|---|---|---|
| `FUN_005f0c60` | `(800,600) (1024,768) (1280,960) (1280,1024) (1600,1200)` → 1, else 0 | patched to always 1; `display::allowed_by_original_game` greys these five |
| `FUN_005f0ce0` | reads Width, Height, AllowHighMonitorFrequency (`[obj+0x4c0] = value != 0`), RefreshRate from `[Graphics Options]` of `.\swkotor.ini`; if `FUN_005f0c60(w,h)==0` → 800x600; bpp forced to `' '` (32); `if (hz < 0x3c) hz = 0x3c`; `if (!allowHigh && 0x55 < hz) hz = 0x3c` | ini writer; `MAX_HZ_WITHOUT_HIGH_FREQUENCY = 85`; `AllowHighMonitorFrequency=1` written only above 85 |
| `FUN_006e0710` | Options list from `EnumDisplaySettingsA`: rate 0/1 → `"%d x %d"`; else needs `bpp==32 && 0x3b < rate` and the whitelist; without allowHigh a rate is skipped when `> 85.0` (`0x752c90`), kept when `<= 85`; label `"%d x %d @ %d Hz"` | `display::game_accepts_refresh` hides 2–59 Hz modes, same 32-bit filter |
| `FUN_005f1830` | windowed only if `DAT_007a3a30` (AllowWindowedMode) `!= 0`, desktop `>= 640x480`, and desktop `bottom > H && right > W`; otherwise `local_cc = 1` (full screen) | `display::windowed_possible`; "In a window" is disabled and FullScreen=1 saved when it would be ignored |
| `FUN_006df690` | picking a size in Options writes Width, Height (`%d`, `0x73d720`) and RefreshRate back to the ini | the tool writes the same three keys |
| `FUN_0045c540` | `aspect = (float)vpW / (float)vpH`; `[cam+0x1d8] = vpH * 0.01`; if FOV `[cam+0x1d0] <= 0.0` (`0x73d700`) an orthographic view `aspect*[cam+0x1d8]` wide, else `FUN_0045c300` → `gluPerspective(fov, aspect, near, far)` | no patch needed (Hor+); stated in the tool's "What the game does" list |
| `FUN_0040ba20` | unless panel flag bit 1: `x -= (DAT_0078d1d4 - 0x280)/2; y -= (DAT_0078d1d8 - 0x1e0)/2` | preview draws the 640x480 menu box centred |
| `FUN_0068c100` | `short w = [mgr+0x6c]`: 0x400 → 10x7; 0x500 → `[mgr+0x6e]` 0x3c0 → 12x9, 0x400 → 12x10, else **no HUD** (`goto LAB_0068c57d`); 0x640 → 16x12; else 8x6; then `flags |= 1`; arrow area = `(ARROW_MARGIN.left, MENUBG.top+MENUBG.h, w − 2·ARROW_MARGIN.left, TB_PAUSE.top − (MENUBG.top+MENUBG.h))`; `if (0x3ff < w)` root sized to `DAT_0078d1d4 x DAT_0078d1d8` | HUD routing patch + generated HUD (ARROW_MARGIN, MENUBG and TB_PAUSE all move with their edges, so the arrow area follows) |
| `FUN_006277c0` | tooltips: 0x640 → 16X12; 0x500 → 960: 12X9, 1024: 12x10, else none; 0x400 → 10X8; 800 → 8X6; else 6X4 | tooltip routing patch + generated tooltip panel |
| `FUN_0040b360` | font suffix: option byte `[cfg+0x80]` 1 → `a`, 2 → `b`; otherwise width `< 0x500` → `a`, else `b` | not changed by the tool |
| `FUN_0040a3e0` | loading-screen size name: exact 1024x768 / 1280x960 / 1280x1024 / 1600x1200, else `"800x600"` | not changed (see unknowns) |

## Still unknown

* Which setting fills the font option byte `[cfg+0x80]` read by `FUN_0040b360`. "Use Small
  Fonts" (`[Game Options]`) is read in `sub_61dbe0` into a flag bit (`0x100` of `[obj+0x14]`),
  not obviously that byte.

* Not yet seen in the running game: the generated HUD, dialogue letterbox bars and the
  loading-screen picture at widescreen sizes (the loading picture uses the 800x600 art,
  sub_67a710/sub_40a3e0).
* Switching to another non-standard size in the in-game Options menu keeps the HUD made for the
  size chosen in the tool until the tool is run again.

## 8. Screenshots (why one can crash)

Read with Ghidra pseudo-C and disassembly. Nothing here is touched by the tool's patches.

| Step | Where | What it does / where it can crash |
|---|---|---|
| Screenshot action | `FUN_00621210`, action `0x50` | sets `[game+0x150]=1` and a name `KotOR%04i.tga` (`KotOR%04i%c.tga` with `a`–`z` if taken) in `[game+0x158]` |
| Next frame | `sub_5ed7d0` @ `0x603e2b` | if the flag is set, calls `sub_4211a0(name, withHud)`; `withHud` = bit 0 of `[opts+0x5c]` (read from `[Game Options] GUIsInScreenShot` in `sub_61dbe0` @ `0x61f67f`; link inferred from the field offsets) or `[+0x274]+0x71` |
| Capture | `FUN_004211a0` | `glGetIntegerv(GL_VIEWPORT)`; width rounded **up** to a multiple of 4; with HUD: `operator new(w4*h*3)` (unchecked), `glReadPixels(0,0,w4,h,GL_RGB=0x1907,GL_UNSIGNED_BYTE)`, flip (`FUN_0045d990`, another `w4*h*3`), write, free |
| Without HUD | `FUN_00420f20` | `FUN_00440460("camera")` and calls `camera->vtbl[2]` **without a null check** (crash where there's no 3D scene); re-draws, reads `w4*h*3`, flips, resizes with `FUN_0045dad0` (output `w4*h*3` + accumulator `w4*3*4`), writes |
| TGA writer | `FUN_0045f2a0` | 18-byte header (width/height as u16), `fopen(name,"wb")` result **not checked** before `fwrite` (crash when the file can't be created), one more `w*h*3` copy, flip, BGR swap (`FUN_0045da80`) |

Memory per capture: up to four `w4*h*3` buffers alive at once: 1600x1200 = 23 MB, 2560x1440 = 44 MB.
The exe's PE Characteristics are `0x010F` (no Large Address Aware), so the game has 2 GB.

On the person's PC (read-only check, 2026-11-25): Windows' "Print Screen opens screen capture"
isn't stored (Windows 11 default: on) and SnippingTool, Discord, GOG Galaxy, NVIDIA Overlay,
Steam and Xbox Game Bar were running. The tool's crash check lists these, offers
`GUIsInScreenShot=1` (simple capture path), the optional Large Address Aware patch
(`0x926`: `0F 01` → `2F 01`), a writable-folder test, and the way to tell mod from game:
Undo everything, play at 1600x1200, take a screenshot.

## 9. Keyboard input and frame rate

| What | Where | Rule |
|---|---|---|
| Keyboard device | `FUN_005e3e80` | `DirectInput8Create` (version 0x800, falls back to 0x300); GUID `0x74d694` = GUID_SysKeyboard (6F1D2B61-…), data format `0x74d8fc`, cooperative level 6 = non-exclusive + **foreground** (keys only arrive while the game window is in front), 256-event buffer (`DIPROP_BUFFERSIZE`, `0x100`) |
| Mouse device | `sub_5e3fa0` (made on first use by `0x5e4050`) | GUID `0x74d6a4` = GUID_SysMouse (6F1D2B60-…), data format `0x74db04`, window `DAT_007a39d8`, cooperative level `0xA` = non-exclusive + background, 256-event buffer; read with GetDeviceState(16 bytes) at `0x5e4077`, re-acquired on DIERR_INPUTLOST / DIERR_NOTACQUIRED; deltas ÷ 100.0 (`0x7a2278`) clamped to ±1 (`sub_5df620`) |

(Earlier versions of this table had the two devices swapped; the GUIDs settle it.)
| Timer | `0x5ec210` | `QueryPerformanceCounter × scale`, or `GetTickCount × 1000` (microseconds) |
| Fixed frame rate | `FUN_005ee4a0` | debug console command only ("Frame rate set." / "Fixed frame rate off."); no ini key |
| V-Sync | `sub_5ed860` @ `0x5f9064` | `[Graphics Options] V-Sync`; with it on, frames = refresh rate |

None of these uses the screen size globals (`0x78d1d4/0x78d1d8`) or any byte the tool patches.
The person reported (2026-11-25): crash at 240 Hz stopped when capped at 60 frames a second;
keyboard controls fail even when capped. The tool now defaults to 60 Hz (`SAFE_HZ`), writes
`V-Sync=1`, warns above 60, lets each change be switched off alone (HUD routing together with
its Override files), and checks Filter Keys / Sticky Keys (`HKCU\Control Panel\Accessibility\
<name>\Flags` bit 0) and running overlays. On this PC both are off.


## 10. Mouse look

| What | Where | Rule |
|---|---|---|
| Option | `sub_61dbe0` @ `0x61dd77` | `[Game Options] Mouse Look` → bit `0x2` of `[opts+8]` |
| Hold keys | `FUN_00621210` actions `0xDB`/`0xDC` | `DAT_008338f0 = pressed` — keymap.2da rows 219 "LeftLookabout" (Left Ctrl) and 220 "RightLookabout" (Right Ctrl); `[Keymapping] Action219/220` in swkotor.ini |
| Mouse look active | `FUN_006227e0`, `FUN_0061f880`, `FUN_00620530` | `look = DAT_008338f0`; if option bit set and mode not 2/3, `look = !look` — i.e. *option XOR Ctrl held* |
| While looking | `FUN_006227e0` end | cursor warped every frame to (`[gui+0x6c]/2`, `[gui+0x6e]/2`) via `sub_5df5d0` (`SetCursorPos`, y flipped `H − y − 1`) |
| Free look key | keymap.2da row 208 | "Freelook", Caps Lock |
| LBL_ARROW_MARGIN | `0x688c64`, `0x68a788` | only bounds the arrows pointing at off-screen targets; not a mouse-look trigger |

Generated HUD check (read-only, 2026-11-25): the Override `mipc28x6.gui` differs from the
game's own file in exactly 111 EXTENT values (LEFT/TOP/WIDTH/HEIGHT) and no other byte.

Reported: mouse look acts as always on (keyboard movement dead) with the mod; fine with the
original files (which can't run at 2560x1440, so size, HUD and exe change together). Because
the keyboard is foreground-only, a lost front window while Ctrl is down leaves the hold flag
set (mouse look stuck on) and stops all keys: consistent with the report, but unproven.

## 11. Focus changes during screen switches

| What | Where | Rule |
|---|---|---|
| Screen switch | `FUN_00403800` | destroys the window, creates a new one (`SetCapture` on it) and a new input object (`FUN_005df3f0` → `DAT_007a39e4`); hides/re-shows the taskbar around full-screen switches |
| Movies | `sub_403cf0` / `sub_403de0` | before each movie: switch to 640x480x32 unless already there (`0x403d87`); after: switch back unless the saved size is 640x480 (`0x403ea7`), else `jmp 0x401e00` |
| Input on/off | `sub_5e3c20` (via `sub_5df540`) | off: Unacquire all; on: Acquire keyboard (unless console-suspended, `[input+8]`), mouse, joysticks, then **flush** queued events (`sub_5e3010` keyboard, `sub_5e3080` mouse: GetDeviceData INFINITE) |
| Console suspend | `0x5e3be0` / `0x5e3c00` | sets/clears `[input+8]` and (un)acquires the keyboard; only from the debug console (`sub_402240`, `EnableCheats`), which also clears `0x8338F0` |
| Held flags | globals | `0x8338F0` look-about hold (Ctrl), `0x8338F4` mouse button held, `0x8338F8` alternate-actions hold (Shift); never cleared on focus changes |

The person reported (2026-11-25) that the game loses and regains focus during the size changes.
A release that happens across a window rebuild is flushed away, which leaves a hold flag set:
mouse look stuck on.

Optional patches (off until switched on in the tool):

* `RELEASE_HELD_KEYS`: `0x5e3ca7` `E8 64 F3 FF FF` → `E8 54 92 15 00` (call 0x73cf00); `0x73cf00`
  (26 unused zero bytes at the end of .text, characteristics 0x60000020) →
  `and [0x8338f0],0; and [0x8338f4],0; and [0x8338f8],0; jmp 0x5e3010`.
* `MOVIES_KEEP_SCREEN`: `0x403d87` `6A 00` → `EB 1D`; `0x403ea7` `81 3D` → `EB 1F`.

Both checked by disassembling a patched copy; neither has been seen in the running game.

### Experiments workflow (tool)

`patch::EXPERIMENTS` = `RELEASE_HELD_KEYS`, `MOVIES_KEEP_SCREEN`. In the tool's "Experiments
(for testing)" section each one is off until switched on, switches off on its own, and joins
"Play at ..." only when its "Also turn on with Play" box is ticked (remembered in
`%APPDATA%\kotor-widescreen\play-with.txt`). Play never switches an experiment off; Undo
everything switches all of them off.

Crash records: Windows' Application log (event 1000) showed both 2026-11-25 game crashes inside
`nvoglv32.dll` 32.0.16.2101 (NVIDIA OpenGL), offsets `0x0089cd2c` and `0x005aff0b`, not in
swkotor.exe (`research/crash-events.txt`). The tool's "Find the game's last crashes" reads the
same log with `wevtutil`.

### Dialogue-choice crash (2026-11-25, 19:34 local)

* Reported with the key-release experiment on, while clicking a dialogue choice.
* Windows' record: inside `nvoglv32.dll` at offset `0x0089cd2c`, the same module and offset as
  the 05:33 crash, which happened before the experiment existed. All three recorded game crashes
  are in NVIDIA's OpenGL driver; none is in swkotor.exe.
* `sub_403cf0` (switch to 640x480, rebuild window + GL context) is reached from the movie player
  (`sub_602af0` ← `sub_5edb30` ← `sub_6dcf10`) and the module loader (`sub_4ba920` →
  `sub_5edb20`), so a dialogue choice that starts a cutscene or an area load rebuilds the
  window. `MOVIES_KEEP_SCREEN` skips exactly that switch; renamed "Keep the screen size for
  movies and area loads".
* `RELEASE_HELD_KEYS` no longer clears the mouse-button flag `0x8338F4` (the bytes are NOPs);
  the earlier version is still recognised (`LEGACY_PATCHED`) so it can be switched off or
  upgraded.
* The tool now keeps a history of which changes were on (`%APPDATA%\kotor-widescreen\history.txt`,
  local time; `wevtutil /f:text` prints local time with a `Z`), and "Find the game's last crashes"
  says what was on at each crash and whether crashes share a spot.

### Movie patch, second version (main menu in the top-left corner)

Reported: with "Keep the screen size for movies and area loads" on, the main menu showed only
its top-left corner. Cause: the first version always skipped the switch after a movie, but the
game *needs* that switch once at startup: `sub_403de0` re-reads Width/Height from swkotor.ini
(0x403e63..0x403e90, when `DAT_0078d1fc` is set) and switches from the first window to that size.
The real screen size lives in `0x78d1d4/0x78d1d8`, written only by the device size callback
(0x44e9e0) and the mode code (sub_5f1830, sub_5f5ab0, sub_68f…). Site 2 now compares real vs
wanted width and height and switches only when they differ (33 bytes at 0x403ea7; see
`MOVIES_KEEP_SCREEN` in patch.rs). The first version (`EB 1F`) is in `LEGACY_PATCHED`, so it is
recognised and can be switched off or upgraded.

## 12. NVIDIA driver settings

All five game crashes Windows recorded (2026-11-25 05:13, 05:33, 19:34, 19:52 and earlier) are
access violations inside `nvoglv32.dll` 32.0.16.2101; four at offset `0x0089cd2c`, the 19:52
one with none of this tool's experiments on. Not in swkotor.exe, so not in any patched byte.

The tool reads and sets two per-program driver settings for swkotor.exe through NVAPI DRS
(`nvapi64.dll` → `nvapi_QueryInterface`; ids: Initialize 0x0150E828, CreateSession 0x0694D52E,
LoadSettings 0x375DBD6B, FindApplicationByName 0xEEE566B2, GetSetting 0x73BF8338,
SetSetting 0x577DD202, SaveSettings 0xFCBC7E14, CreateProfile 0xCC176068,
CreateApplication 0x4347A9DE, DestroySession 0xDAD9CFF8; structs NVDRS_APPLICATION_V1 12296
bytes, NVDRS_PROFILE_V1 4116, NVDRS_SETTING_V1 12320):

| Setting | Id | Values | On this PC (read 2026-11-25) | Old-game-safe |
|---|---|---|---|---|
| Threaded optimization | `0x20C1221E` | 0 auto, 1 on, 2 off | **on** (NVIDIA's own KotOR profile) | 2 off |
| Vulkan/OpenGL present method | `0x20D690F8` | 0 prefer native, 1 prefer layered on DXGI, 2 auto | not set (auto) | 0 prefer native |

The read path was run here (`--nvidia-status`) and works; the write path (button) has not been
run, so the person's driver settings are unchanged. Values found before are kept in
`%APPDATA%\kotor-widescreen\nvidia-undo.txt` for "Put the NVIDIA settings back" (an unset
setting goes back to its default, auto). After saving, the tool reads the values back and
reports any the driver didn't take. That these two settings cause this crash is the usual
explanation for old OpenGL games, not proven here.
