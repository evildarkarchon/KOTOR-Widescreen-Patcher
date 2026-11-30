//! Byte patches for swkotor.exe, built from the findings in MECHANICS.md.
//!
//! Every patch names the exact file offset, the bytes the unmodified game has there and the bytes
//! we write. Before writing, the tool checks the current bytes, so a different game build (or a
//! file another patcher changed) is refused instead of being corrupted.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// SHA-256 of the GOG v1.03 swkotor.exe these offsets were read from.
pub const KNOWN_ORIGINAL_SHA256: &str =
    "9c10e0450a6eeca417e036e3cde7474fed1f0a92aab018446d156944dea91435";

/// One run of bytes inside a patch: where it goes, what the unmodified game has there and what we write.
pub struct Site {
    /// Where the bytes live in memory (for the notes; the file offset is what we write to).
    pub virtual_address: u32,
    pub file_offset: u64,
    pub original: &'static [u8],
    pub patched: &'static [u8],
}

/// One change to the program file, made of one or more sites that only make sense together.
pub struct BytePatch {
    pub name: &'static str,
    pub explanation: &'static str,
    pub sites: &'static [Site],
}

impl BytePatch {
    /// The game addresses this patch changes, for the tool's hover notes.
    pub fn addresses(&self) -> String {
        self.sites.iter().map(|s| format!("0x{:x}", s.virtual_address)).collect::<Vec<_>>().join(", ")
    }
}

/// The resolution whitelist at 0x5f0c60 (`stdcall bool(width, height)`, `ret 8`).
/// Replacing its first instructions with `mov eax,1; ret 8` makes it accept every size while
/// keeping the stack cleanup its two callers expect.
pub const RESOLUTION_GATE: BytePatch = BytePatch {
    name: "Allow every screen size",
    explanation: "The game only accepts 800x600, 1024x768, 1280x960, 1280x1024 and 1600x1200,                   both from its settings file and in its Options menu. This change makes that                   check say yes to every size your monitor offers, including 16:9 and 16:10.",
    sites: &[Site {
        virtual_address: 0x005f_0c60,
        file_offset: 0x001f_0c60,
        original: &[0x8B, 0x44, 0x24, 0x04, 0x3D, 0x20, 0x03, 0x00],
        patched: &[0xB8, 0x01, 0x00, 0x00, 0x00, 0xC2, 0x08, 0x00],
    }],
};

/// The HUD chooser in sub_68c100. Originally it looks at the width alone (1024 -> mipc210x7,
/// 1280 -> mipc212x9/mipc212x10 by height, 1600 -> mipc216x12, else mipc28x6), so 1280x720 loads
/// no HUD at all and 1600x900 gets a 1600x1200 HUD. The rewrite reads width and height as one
/// 32-bit value (`[mgr+0x6c]` short width, `[mgr+0x6e]` short height) and only uses a built-in
/// layout on an exact size match; every other size falls to the mipc28x6 block, which loads the
/// generated Override file. It keeps `mov bl,0x29; mov [esp+0x1d4],bl` and every jump target.
///
/// Site 1 (0x68c4de, 34 bytes):
///   b3 29 / 88 9c 24 d4 01 00 00     mov bl,0x29 ; mov [esp+0x1d4],bl
///   8b 41 6c                         mov eax,[ecx+0x6c]
///   3d 00 04 00 03 / 74 72           cmp eax,768<<16|1024  ; je 0x68c563 (mipc210x7)
///   3d 40 06 b0 04 / 74 1d           cmp eax,1200<<16|1600 ; je 0x68c515 (mipc216x12)
///   eb 2f                            jmp 0x68c529
///   90 x6                            (unused)
/// Site 2 (0x68c529, 16 bytes):
///   3d 00 05 c0 03 / 74 1e           cmp eax,960<<16|1280  ; je 0x68c54e (mipc212x9)
///   3d 00 05 00 04 / 75 c9           cmp eax,1024<<16|1280 ; jne 0x68c500 (mipc28x6)
///   90 90                            fall into 0x68c539 (mipc212x10)
pub const HUD_ROUTING: BytePatch = BytePatch {
    name: "Use the made-to-fit HUD for other sizes",
    explanation: "The game picks its HUD by screen width only, so at sizes like 1280x720 it shows                   no HUD and at 1600x900 a HUD made for a taller screen. This change keeps the                   game's own HUDs for its five sizes and uses the HUD this tool makes for any other.",
    sites: &[
        Site {
            virtual_address: 0x0068_c4de,
            file_offset: 0x0028_c4de,
            original: &[
                0x0F, 0xBF, 0x41, 0x6C, 0x3D, 0x00, 0x04, 0x00, 0x00, 0xB3, 0x29, 0x88, 0x9C, 0x24,
                0xD4, 0x01, 0x00, 0x00, 0x74, 0x71, 0x3D, 0x00, 0x05, 0x00, 0x00, 0x74, 0x30, 0x3D,
                0x40, 0x06, 0x00, 0x00, 0x74, 0x15,
            ],
            patched: &[
                0xB3, 0x29, 0x88, 0x9C, 0x24, 0xD4, 0x01, 0x00, 0x00, 0x8B, 0x41, 0x6C, 0x3D, 0x00,
                0x04, 0x00, 0x03, 0x74, 0x72, 0x3D, 0x40, 0x06, 0xB0, 0x04, 0x74, 0x1D, 0xEB, 0x2F,
                0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
            ],
        },
        Site {
            virtual_address: 0x0068_c529,
            file_offset: 0x0028_c529,
            original: &[
                0x0F, 0xBF, 0x41, 0x6E, 0x2D, 0xC0, 0x03, 0x00, 0x00, 0x74, 0x1A, 0x83, 0xE8, 0x40,
                0x75, 0x44,
            ],
            patched: &[
                0x3D, 0x00, 0x05, 0xC0, 0x03, 0x74, 0x1E, 0x3D, 0x00, 0x05, 0x00, 0x04, 0x75, 0xC9,
                0x90, 0x90,
            ],
        },
    ],
};

/// The tooltip chooser in sub_6277c0: at width 1280 with a height other than 960/1024 it skipped
/// loading any tooltip panel (`jne 0x6278ba`). Pointing that jump at the tooltip6X4 block
/// (0x6278a0) gives those sizes the generated full-screen tooltip panel like every other size.
pub const TOOLTIP_ROUTING: BytePatch = BytePatch {
    name: "Load tooltips at 1280-wide sizes",
    explanation: "At 1280x720 and 1280x800 the game loads no tooltip panel. This points those                   sizes at the same tooltip panel the tool makes for other sizes.",
    sites: &[Site {
        virtual_address: 0x0062_785f,
        file_offset: 0x0022_785f,
        original: &[0x75, 0x59],
        patched: &[0x75, 0x3F],
    }],
};

/// All patches the tool knows about, in the order they are applied.
pub const ALL_PATCHES: &[&BytePatch] = &[&RESOLUTION_GATE, &HUD_ROUTING, &TOOLTIP_ROUTING];

/// The PE header's Characteristics word (file offset 0x926 = e_lfanew 0x910 + 0x16) is `0x010F`
/// in v1.03: no IMAGE_FILE_LARGE_ADDRESS_AWARE (0x0020), so the 32-bit game gets only 2 GB of
/// address space. The screenshot code allocates its picture buffers with `operator new` and
/// never checks for failure (sub_4211a0, sub_420f20, sub_45dad0, sub_45f2a0): at 2560x1440 one
/// capture holds up to four 2560x1440x3 copies (about 44 MB) at once, against 23 MB at 1600x1200,
/// so a nearly full 2 GB space makes a failed allocation, and a crash, more likely at bigger sizes.
/// Setting the flag lets 64-bit Windows give the game 4 GB. Windows doesn't check the header
/// checksum of programs, so only the flag changes. Optional; never applied with the others.
pub const LARGE_ADDRESS: BytePatch = BytePatch {
    name: "Let the game use up to 4 GB of memory",
    explanation: "The game can only use 2 GB of memory. Big screen sizes make its screenshots and \
                  pictures use more, and the game doesn't check when memory runs out. This marks \
                  the game as able to use 4 GB, a common fix for crashes in older games.",
    sites: &[Site {
        virtual_address: 0x0040_0926,
        file_offset: 0x0000_0926,
        original: &[0x0F, 0x01],
        patched: &[0x2F, 0x01],
    }],
};

/// Releases the game's "held" input flags whenever input comes back after a focus change.
///
/// Every screen-size change rebuilds the game window and its input object (FUN_00403800), and on
/// getting focus back the input layer (sub_5e3c20, active = 1) throws away the queued keyboard
/// and mouse events (sub_5e3010 / sub_5e3080 read them with INFINITE and drop them). A key-up or
/// button-up that happens across that gap is never seen, so these globals stay set:
///   0x8338F0  "look about" hold (Left/Right Ctrl, actions 0xDB/0xDC): mouse look on
///   0x8338F4  mouse button held (action 0x43, FUN_0061f880 / FUN_00620530)
///   0x8338F8  alternate-actions hold (Left/Right Shift, actions 0xDD/0xDE)
/// The mouse-button flag 0x8338F4 is deliberately left alone (since 2026-11-25 evening): the
/// person saw a crash while clicking a dialogue choice with the first version, which also
/// cleared it. Windows recorded that crash inside NVIDIA's OpenGL driver at the same offset as a
/// crash from before this patch existed, so the patch is unlikely to be the cause, but a click
/// is the one thing that flag tracks, so it is no longer touched. Its 7 bytes are now NOPs.
///
/// The hook turns the activation path's `call 0x5e3010` (at 0x5e3ca7, reached only when input is
/// switched on) into a call to a small routine in the unused zero bytes at the end of .text
/// (0x73cf00, inside the mapped, executable section): it clears the three flags and jumps on to
/// 0x5e3010, which returns to the original caller, so nothing else changes. The game's own debug
/// console does the same for 0x8338F0 when it opens (sub_402240).
pub const RELEASE_HELD_KEYS: BytePatch = BytePatch {
    name: "Release held keys when the game gets focus back",
    explanation: "Changing the screen size rebuilds the game's window, and the game throws away key \
                  releases that happen meanwhile. Then it can act as if Ctrl (mouse look) or Shift is \
                  still held. This makes it let go of those two every time it gets focus back. Mouse \
                  buttons are left alone.",
    sites: &[
        Site {
            virtual_address: 0x005e_3ca7,
            file_offset: 0x001e_3ca7,
            original: &[0xE8, 0x64, 0xF3, 0xFF, 0xFF],
            patched: &[0xE8, 0x54, 0x92, 0x15, 0x00],
        },
        Site {
            virtual_address: 0x0073_cf00,
            file_offset: 0x0033_cf00,
            original: &[0; 26],
            patched: &[
                0x83, 0x25, 0xF0, 0x38, 0x83, 0x00, 0x00, // and dword [0x8338f0], 0
                0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, // (was: and dword [0x8338f4], 0)
                0x83, 0x25, 0xF8, 0x38, 0x83, 0x00, 0x00, // and dword [0x8338f8], 0
                0xE9, 0xF6, 0x60, 0xEA, 0xFF, // jmp 0x5e3010
            ],
        },
    ],
};

/// Plays movies at the current screen size instead of switching to 640x480 and back.
///
/// sub_403cf0 switches to 640x480 before every movie unless it's already there (`push 0` at
/// 0x403d87 starts the FUN_0044f2f0 + FUN_00403800(640,480,32,1,0) call); sub_403de0 switches
/// back afterwards unless the saved size is 640x480 (`cmp [0x78d1f0],0x280` at 0x403ea7), else it
/// takes the "already right" path (`jmp 0x401e00` at 0x403ecc). Each switch destroys and
/// recreates the window, which takes focus away. The patch jumps over the first switch
/// (`EB 1D` → 0x403da6).
///
/// After the movie it compares the screen's real size (`[0x78d1d4]`/`[0x78d1d8]`, kept by the
/// graphics device's size callback at 0x44e9e0) with the wanted size (`[0x78d1f0]`/`[0x78d1f4]`,
/// which 0x403e63..0x403e90 has just re-read from swkotor.ini when a reload is pending) and
/// switches only when they differ; otherwise it takes the "already right" path. The first version
/// always took that path (`EB 1F`), which also skipped the one switch the game needs at startup,
/// from its first window to the size in swkotor.ini: the main menu, laid out for the wanted size,
/// then showed only its top-left corner (reported 2026-11-25). Site 2 (0x403ea7, 33 bytes):
///   a1 d4 d1 78 00 / 3b 05 f0 d1 78 00 / 75 1d   real width  != wanted width  → switch (0x403ed1)
///   a1 d8 d1 78 00 / 3b 05 f4 d1 78 00 / 75 10   real height != wanted height → switch
///   90 x7                                        fall into 0x403ec8 (no switch)
/// Colour depth isn't compared: swkotor.ini's is always forced to 32 (sub_5f0ce0). `eax` is free
/// here: both following paths reload or don't use it.
pub const MOVIES_KEEP_SCREEN: BytePatch = BytePatch {
    name: "Keep the screen size for movies and area loads",
    // sub_403cf0 is shared by the movie player (sub_602af0) and the module loader (sub_4ba920 → sub_5edb20).
    explanation: "Before every movie, cutscene and area load the game switches the screen to 640x480 and \
                  back afterwards, rebuilding \
                  its window and its 3D drawing each time. All game crashes Windows recorded happened \
                  inside NVIDIA's OpenGL driver, and a dialogue choice that starts a cutscene or an area \
                  load goes through this switch. This keeps your screen size instead; movies may show \
                  smaller than the screen.",
    sites: &[
        Site {
            virtual_address: 0x0040_3d87,
            file_offset: 0x0000_3d87,
            original: &[0x6A, 0x00],
            patched: &[0xEB, 0x1D],
        },
        Site {
            virtual_address: 0x0040_3ea7,
            file_offset: 0x0000_3ea7,
            original: &[
                0x81, 0x3D, 0xF0, 0xD1, 0x78, 0x00, 0x80, 0x02, 0x00, 0x00, 0x75, 0x1E, 0x81, 0x3D, 0xF4, 0xD1,
                0x78, 0x00, 0xE0, 0x01, 0x00, 0x00, 0x75, 0x12, 0x80, 0x3D, 0xF8, 0xD1, 0x78, 0x00, 0x20, 0x75,
                0x09,
            ],
            patched: &[
                0xA1, 0xD4, 0xD1, 0x78, 0x00, // mov eax, [0x78d1d4]   real width
                0x3B, 0x05, 0xF0, 0xD1, 0x78, 0x00, // cmp eax, [0x78d1f0]   wanted width
                0x75, 0x1D, // jne 0x403ed1 (switch)
                0xA1, 0xD8, 0xD1, 0x78, 0x00, // mov eax, [0x78d1d8]   real height
                0x3B, 0x05, 0xF4, 0xD1, 0x78, 0x00, // cmp eax, [0x78d1f4]   wanted height
                0x75, 0x10, // jne 0x403ed1 (switch)
                0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, // fall into 0x403ec8 (no switch)
            ],
        },
    ],
};

/// Changes still being tested: off until switched on, each on its own, and only part of
/// "Play at ..." when the person chooses so (see prefs.rs).
pub const EXPERIMENTS: &[&BytePatch] = &[&RELEASE_HELD_KEYS, &MOVIES_KEEP_SCREEN];

/// Patches the person turns on one by one; "Undo everything" removes them too.
/// LARGE_ADDRESS stays first: the crash check reads its state as `optional_states[0]`.
pub const OPTIONAL_PATCHES: &[&BytePatch] = &[&LARGE_ADDRESS, &RELEASE_HELD_KEYS, &MOVIES_KEEP_SCREEN];

/// What the bytes of a patch currently are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchState {
    Original,
    Patched,
    /// Some sites original, some patched (an interrupted write); still safe to finish or undo.
    Partial,
    /// At least one site holds other bytes: another game version, or changed by something else.
    /// We never write to such a file.
    Unknown,
}

/// Facts about the chosen swkotor.exe.
#[derive(Clone, Debug)]
pub struct ExeReport {
    pub sha256: String,
    pub states: Vec<PatchState>,
    /// States of `OPTIONAL_PATCHES`, in the same order.
    pub optional_states: Vec<PatchState>,
    pub backup_exists: bool,
}

impl ExeReport {
    /// True when the file is byte-for-byte the build the offsets were taken from.
    pub fn is_known_original(&self) -> bool {
        self.sha256 == KNOWN_ORIGINAL_SHA256
    }

    /// True when every patch site is either original or already patched (safe to toggle).
    pub fn all_sites_recognised(&self) -> bool {
        self.states.iter().all(|s| *s != PatchState::Unknown)
    }

    #[cfg(test)]
    pub fn all_patched(&self) -> bool {
        self.states.iter().all(|s| *s == PatchState::Patched)
    }
}

/// Name of the one-time backup written next to the exe before the first patch.
pub fn backup_path(exe: &Path) -> PathBuf {
    exe.with_file_name("swkotor.exe.widescreen-backup")
}

/// Reads the exe and reports its hash and the state of every patch site.
///
/// # Errors
/// Returns a readable message if the file can't be opened or read.
pub fn inspect(exe: &Path) -> Result<ExeReport, String> {
    let bytes = fs::read(exe).map_err(|e| format!("Couldn't read {}: {e}", exe.display()))?;
    let sha256 = hex(&Sha256::digest(&bytes));
    let states = ALL_PATCHES.iter().map(|p| state_in(&bytes, p)).collect();
    let optional_states = OPTIONAL_PATCHES.iter().map(|p| state_in(&bytes, p)).collect();
    Ok(ExeReport {
        sha256,
        states,
        optional_states,
        backup_exists: backup_path(exe).exists(),
    })
}

/// Bytes earlier versions of this tool wrote at a site, by file offset. A site holding one of
/// these counts as "patched", so switching it off or Undo puts the original bytes back, and
/// switching it on rewrites it with the current version.
const LEGACY_PATCHED: &[(u64, &[u8])] = &[(
    // RELEASE_HELD_KEYS routine before it stopped clearing the mouse-button flag 0x8338F4.
    0x0033_cf00,
    &[
        0x83, 0x25, 0xF0, 0x38, 0x83, 0x00, 0x00, 0x83, 0x25, 0xF4, 0x38, 0x83, 0x00, 0x00, 0x83, 0x25,
        0xF8, 0x38, 0x83, 0x00, 0x00, 0xE9, 0xF6, 0x60, 0xEA, 0xFF,
    ],
), (
    // MOVIES_KEEP_SCREEN site 2 before it compared sizes: `EB 1F` over the first two bytes.
    0x0000_3ea7,
    &[
        0xEB, 0x1F, 0xF0, 0xD1, 0x78, 0x00, 0x80, 0x02, 0x00, 0x00, 0x75, 0x1E, 0x81, 0x3D, 0xF4, 0xD1,
        0x78, 0x00, 0xE0, 0x01, 0x00, 0x00, 0x75, 0x12, 0x80, 0x3D, 0xF8, 0xD1, 0x78, 0x00, 0x20, 0x75,
        0x09,
    ],
)];

/// True when `found` is what an earlier version of the tool wrote at `site`.
fn is_legacy_patched(site: &Site, found: &[u8]) -> bool {
    LEGACY_PATCHED.iter().any(|(off, b)| *off == site.file_offset && *b == found)
}

fn site_bytes<'a>(bytes: &'a [u8], site: &Site) -> Option<&'a [u8]> {
    let start = site.file_offset as usize;
    bytes.get(start..start + site.original.len())
}

fn state_in(bytes: &[u8], patch: &BytePatch) -> PatchState {
    let mut originals = 0;
    let mut patched = 0;
    for site in patch.sites {
        match site_bytes(bytes, site) {
            Some(found) if found == site.original => originals += 1,
            Some(found) if found == site.patched || is_legacy_patched(site, found) => patched += 1,
            _ => return PatchState::Unknown,
        }
    }
    match (originals, patched) {
        (_, 0) => PatchState::Original,
        (0, _) => PatchState::Patched,
        _ => PatchState::Partial,
    }
}

/// Writes every main patch (`enable = true`) or puts the original bytes back (`enable = false`).
///
/// # Errors
/// See [`apply_set`].
pub fn apply(exe: &Path, enable: bool) -> Result<String, String> {
    apply_set(exe, ALL_PATCHES, enable)?;
    Ok(if enable {
        "Patched: the game accepts every screen size and uses the made-to-fit HUD."
    } else {
        "Restored the game's original code."
    }
    .into())
}

/// Turns one optional patch on or off.
///
/// # Errors
/// See [`apply_set`].
pub fn apply_optional(exe: &Path, patch: &'static BytePatch, enable: bool) -> Result<String, String> {
    apply_set(exe, std::slice::from_ref(&patch), enable)?;
    Ok(format!("{}: {}.", patch.name, if enable { "on" } else { "off" }))
}

/// Writes (`enable = true`) or reverts every site of `set`; returns how many sites changed.
///
/// Makes the one-time backup before the first write to an unchanged file. Every site is checked
/// against one fresh read before anything is written, so a site holding unexpected bytes stops
/// the whole run with nothing written.
///
/// # Errors
/// Returns a readable message for an unrecognised site or any I/O failure.
fn apply_set(exe: &Path, set: &[&BytePatch], enable: bool) -> Result<usize, String> {
    if enable {
        let backup = backup_path(exe);
        let report = inspect(exe)?;
        let untouched = report.states.iter().chain(&report.optional_states).all(|s| *s == PatchState::Original);
        // Only a backup of the unchanged file is useful; a later one could already hold a patch.
        if !backup.exists() && untouched {
            fs::copy(exe, &backup)
                .map_err(|e| format!("Couldn't make the backup {}: {e}", backup.display()))?;
        }
    }
    // Decide every write from one fresh read before touching the file, so a site that doesn't
    // match stops the whole run with nothing written.
    let bytes = fs::read(exe).map_err(io_msg)?;
    let mut writes: Vec<(u64, &[u8])> = Vec::new();
    for patch in set {
        for site in patch.sites {
            let current = site_bytes(&bytes, site).unwrap_or(&[]);
            let (want, other) = if enable { (site.patched, site.original) } else { (site.original, site.patched) };
            let legacy = is_legacy_patched(site, current);
            // Turning on over an older version rewrites it; turning off treats it as patched.
            if current == want && !(enable && legacy) {
                continue;
            }
            if current != other && !legacy {
                return Err(format!(
                    "This swkotor.exe has different bytes where \"{}\" goes. It may be another version \
                     of the game, or another mod changed it. Nothing was written.",
                    patch.name
                ));
            }
            writes.push((site.file_offset, want));
        }
    }
    if writes.is_empty() {
        return Ok(0);
    }
    let count = writes.len();
    let mut file = fs::OpenOptions::new().write(true).open(exe).map_err(|e| {
        format!(
            "Couldn't open {} for writing (is the game running, or is the folder read-only?): {e}",
            exe.display()
        )
    })?;
    for (offset, want) in writes {
        file.seek(SeekFrom::Start(offset)).map_err(io_msg)?;
        file.write_all(want).map_err(io_msg)?;
    }
    file.flush().map_err(io_msg)?;
    Ok(count)
}

fn io_msg(e: std::io::Error) -> String {
    format!("Reading or writing the game file failed: {e}")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a fake exe big enough to hold every patch site, with each site's original bytes
    /// (or `fill` for the first site when given).
    fn fake_exe(dir: &Path, fill: Option<&[u8]>) -> PathBuf {
        let end = ALL_PATCHES.iter().chain(OPTIONAL_PATCHES).flat_map(|p| p.sites).map(|s| s.file_offset as usize + s.original.len()).max().unwrap();
        let mut bytes = vec![0u8; end + 64];
        for site in ALL_PATCHES.iter().chain(OPTIONAL_PATCHES).flat_map(|p| p.sites) {
            let o = site.file_offset as usize;
            bytes[o..o + site.original.len()].copy_from_slice(site.original);
        }
        if let Some(f) = fill {
            let o = RESOLUTION_GATE.sites[0].file_offset as usize;
            bytes[o..o + f.len()].copy_from_slice(f);
        }
        let p = dir.join("swkotor.exe");
        fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn site_lengths_match() {
        for p in ALL_PATCHES.iter().chain(OPTIONAL_PATCHES) {
            for s in p.sites {
                assert_eq!(s.original.len(), s.patched.len(), "{}", p.name);
                assert_eq!(s.virtual_address as u64 - 0x40_0000, s.file_offset, "{}", p.name);
            }
        }
    }

    #[test]
    fn patch_and_restore_round_trip() {
        let dir = std::env::temp_dir().join(format!("kotorws-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = fake_exe(&dir, None);
        assert!(inspect(&exe).unwrap().states.iter().all(|s| *s == PatchState::Original));
        apply(&exe, true).unwrap();
        assert!(inspect(&exe).unwrap().all_patched());
        assert!(backup_path(&exe).exists());
        apply(&exe, false).unwrap();
        assert!(inspect(&exe).unwrap().states.iter().all(|s| *s == PatchState::Original));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn optional_patch_toggles_alone() {
        let dir = std::env::temp_dir().join(format!("kotorws-test3-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = fake_exe(&dir, None);
        let original = fs::read(&exe).unwrap();
        for (i, p) in OPTIONAL_PATCHES.iter().enumerate() {
            apply_optional(&exe, p, true).unwrap();
            let r = inspect(&exe).unwrap();
            for (j, st) in r.optional_states.iter().enumerate() {
                let want = if i == j { PatchState::Patched } else { PatchState::Original };
                assert_eq!(*st, want, "{} after turning on {}", OPTIONAL_PATCHES[j].name, p.name);
            }
            assert!(r.states.iter().all(|s| *s == PatchState::Original));
            apply_optional(&exe, p, false).unwrap();
            assert_eq!(fs::read(&exe).unwrap(), original, "{} must undo exactly", p.name);
        }
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn legacy_release_patch_is_recognised_and_undone() {
        let dir = std::env::temp_dir().join(format!("kotorws-test4-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = fake_exe(&dir, None);
        let original = fs::read(&exe).unwrap();
        // Write the old version of the key-release patch by hand.
        let mut b = original.clone();
        let hook = &RELEASE_HELD_KEYS.sites[0];
        b[hook.file_offset as usize..hook.file_offset as usize + 5].copy_from_slice(hook.patched);
        let (off, old) = LEGACY_PATCHED[0];
        b[off as usize..off as usize + old.len()].copy_from_slice(old);
        fs::write(&exe, &b).unwrap();
        assert_eq!(inspect(&exe).unwrap().optional_states[1], PatchState::Patched);
        // Switching on again upgrades it to the current bytes.
        apply_optional(&exe, &RELEASE_HELD_KEYS, true).unwrap();
        let now = fs::read(&exe).unwrap();
        let cave = &RELEASE_HELD_KEYS.sites[1];
        assert_eq!(&now[cave.file_offset as usize..cave.file_offset as usize + cave.patched.len()], cave.patched);
        // Writing the old bytes again and switching off restores the original exactly.
        fs::write(&exe, &b).unwrap();
        apply_optional(&exe, &RELEASE_HELD_KEYS, false).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), original);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn legacy_movie_patch_is_recognised() {
        let dir = std::env::temp_dir().join(format!("kotorws-test5-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = fake_exe(&dir, None);
        let original = fs::read(&exe).unwrap();
        let mut b = original.clone();
        let first = &MOVIES_KEEP_SCREEN.sites[0];
        b[first.file_offset as usize..first.file_offset as usize + 2].copy_from_slice(first.patched);
        let (off, old) = LEGACY_PATCHED[1];
        b[off as usize..off as usize + old.len()].copy_from_slice(old);
        fs::write(&exe, &b).unwrap();
        assert_eq!(inspect(&exe).unwrap().optional_states[2], PatchState::Patched);
        apply_optional(&exe, &MOVIES_KEEP_SCREEN, false).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), original);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn refuses_unknown_bytes() {
        let dir = std::env::temp_dir().join(format!("kotorws-test2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = fake_exe(&dir, Some(&[0x90; 8]));
        assert!(apply(&exe, true).is_err());
        assert!(!backup_path(&exe).exists());
        fs::remove_dir_all(&dir).ok();
    }
}
