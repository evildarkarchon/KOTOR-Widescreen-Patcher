//! NVIDIA driver settings for swkotor.exe, through NVIDIA's own driver-settings API (NVAPI DRS),
//! the same store the NVIDIA Control Panel's "Program Settings" edit.
//!
//! Why: every game crash Windows recorded on the person's PC (2026-11-25, five so far, with and
//! without this tool's changes) happened inside nvoglv32.dll, NVIDIA's OpenGL driver, four of
//! them at the same offset (0x0089cd2c). Two per-program driver settings are the usual cause of
//! that with old OpenGL games and can be changed for swkotor.exe alone:
//!   * Threaded optimization (OGL_THREAD_CONTROL, 0x20C1221E): 0 auto (default), 1 on, 2 off.
//!   * Vulkan/OpenGL present method (OGL_CPL_PREFER_DXPRESENT, 0x20D690F8): 0 prefer native,
//!     1 prefer layered on DXGI swapchain, 2 auto (default).
//! "Old-game safe" here means threaded optimization off and the native present method. The
//! values found before are remembered (prefs folder, nvidia-undo.txt) so "put back" restores
//! them; a setting that wasn't set is put back to its driver default (auto).
//!
//! Everything goes through `nvapi_QueryInterface` with NVAPI's published function ids; an id the
//! driver doesn't know returns null and is reported, never called.

/// Threaded optimization.
pub const THREADED_OPTIMIZATION: u32 = 0x20C1_221E;
/// Vulkan/OpenGL present method.
pub const PRESENT_METHOD: u32 = 0x20D6_90F8;
/// The values the tool sets: threaded optimization off, present method "prefer native".
pub const SAFE_VALUES: [(u32, u32); 2] = [(THREADED_OPTIMIZATION, 2), (PRESENT_METHOD, 0)];
/// Driver defaults, used to put back a setting that wasn't set before.
pub const DEFAULT_VALUES: [(u32, u32); 2] = [(THREADED_OPTIMIZATION, 0), (PRESENT_METHOD, 2)];

/// What the driver has for swkotor.exe now.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// Whether a driver profile lists swkotor.exe (NVIDIA ships one for KotOR).
    pub has_profile: bool,
    /// Current value of each setting in that profile; `None` = not set there (driver default).
    pub threaded: Option<u32>,
    pub present: Option<u32>,
}

impl Status {
    /// True when both settings already have the old-game-safe values.
    pub fn is_safe(&self) -> bool {
        self.threaded == Some(2) && self.present == Some(0)
    }
}

/// A plain description of a setting's value.
pub fn describe(id: u32, value: Option<u32>) -> String {
    match (id, value) {
        (_, None) => "not set (driver default: auto)".into(),
        (THREADED_OPTIMIZATION, Some(0)) => "auto".into(),
        (THREADED_OPTIMIZATION, Some(1)) => "on".into(),
        (THREADED_OPTIMIZATION, Some(2)) => "off".into(),
        (PRESENT_METHOD, Some(0)) => "prefer native".into(),
        (PRESENT_METHOD, Some(1)) => "prefer layered on DXGI".into(),
        (PRESENT_METHOD, Some(2)) => "auto".into(),
        (_, Some(v)) => format!("value {v}"),
    }
}

/// Reads the two settings for swkotor.exe. Changes nothing.
///
/// # Errors
/// Returns a readable message when there's no NVIDIA driver API or a call fails.
pub fn read_status() -> Result<Status, String> {
    imp::read_status()
}

/// Sets the old-game-safe values for swkotor.exe (making a profile for it if none exists),
/// remembering what was there before so [`put_back`] can restore it.
///
/// # Errors
/// Returns a readable message when the driver API refuses; nothing is half-saved, because the
/// driver only stores the changes at the final save.
pub fn make_safe() -> Result<String, String> {
    let before = imp::read_status()?;
    let undo = format!(
        "{:08x}={}\n{:08x}={}\n",
        THREADED_OPTIMIZATION,
        before.threaded.map_or("default".to_string(), |v| v.to_string()),
        PRESENT_METHOD,
        before.present.map_or("default".to_string(), |v| v.to_string())
    );
    // Only the first "before" is kept: a later one could already hold our own values.
    if !crate::prefs::has_nvidia_undo() {
        crate::prefs::save_nvidia_undo(&undo)?;
    }
    imp::write_values(&SAFE_VALUES)?;
    Ok("NVIDIA driver: threaded optimization off and the native present method for swkotor.exe. Start the game again for it to apply.".into())
}

/// Puts the two settings back to what they were before [`make_safe`].
///
/// # Errors
/// Returns a readable message when nothing was saved to put back or the driver API refuses.
pub fn put_back() -> Result<String, String> {
    let text = crate::prefs::load_nvidia_undo().ok_or("There are no earlier NVIDIA settings to put back.")?;
    let mut values = Vec::new();
    for line in text.lines() {
        let Some((id, v)) = line.split_once('=') else { continue };
        let id = u32::from_str_radix(id.trim(), 16).map_err(|_| "The saved NVIDIA settings are damaged.")?;
        let value = match v.trim() {
            "default" => DEFAULT_VALUES.iter().find(|(d, _)| *d == id).map(|(_, v)| *v).unwrap_or(0),
            n => n.parse().map_err(|_| "The saved NVIDIA settings are damaged.")?,
        };
        values.push((id, value));
    }
    imp::write_values(&values)?;
    crate::prefs::clear_nvidia_undo();
    Ok("NVIDIA driver settings for swkotor.exe are back to how they were.".into())
}

#[cfg(windows)]
mod imp {
    use super::Status;
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Handle = *mut c_void;
    type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
    type FnVoid = unsafe extern "C" fn() -> i32;
    type FnCreateSession = unsafe extern "C" fn(*mut Handle) -> i32;
    type FnSession = unsafe extern "C" fn(Handle) -> i32;
    type FnFindApp = unsafe extern "C" fn(Handle, *const u16, *mut Handle, *mut App) -> i32;
    type FnCreateProfile = unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32;
    type FnCreateApp = unsafe extern "C" fn(Handle, Handle, *mut App) -> i32;
    type FnGetSetting = unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32;
    type FnSetSetting = unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32;

    // Published NVAPI function ids (nvapi_interface.h).
    const ID_INITIALIZE: u32 = 0x0150_E828;
    const ID_CREATE_SESSION: u32 = 0x0694_D52E;
    const ID_DESTROY_SESSION: u32 = 0xDAD9_CFF8;
    const ID_LOAD_SETTINGS: u32 = 0x375D_BD6B;
    const ID_SAVE_SETTINGS: u32 = 0xFCBC_7E14;
    const ID_FIND_APPLICATION_BY_NAME: u32 = 0xEEE5_66B2;
    const ID_CREATE_PROFILE: u32 = 0xCC17_6068;
    const ID_CREATE_APPLICATION: u32 = 0x4347_A9DE;
    const ID_GET_SETTING: u32 = 0x73BF_8338;
    const ID_SET_SETTING: u32 = 0x577D_D202;

    const STRING_LEN: usize = 2048;

    /// NVDRS_APPLICATION_V1.
    #[repr(C)]
    struct App {
        version: u32,
        is_predefined: u32,
        app_name: [u16; STRING_LEN],
        user_friendly_name: [u16; STRING_LEN],
        launcher: [u16; STRING_LEN],
    }

    /// NVDRS_PROFILE_V1.
    #[repr(C)]
    struct Profile {
        version: u32,
        profile_name: [u16; STRING_LEN],
        gpu_support: u32,
        is_predefined: u32,
        num_of_apps: u32,
        num_of_settings: u32,
    }

    /// NVDRS_SETTING_V1 (the value unions are 4100 bytes: a binary blob of 4 + 4096).
    #[repr(C)]
    struct Setting {
        version: u32,
        setting_name: [u16; STRING_LEN],
        setting_id: u32,
        setting_type: u32,
        setting_location: u32,
        is_current_predefined: u32,
        is_predefined_valid: u32,
        predefined: [u8; 4100],
        current: [u8; 4100],
    }

    /// NVAPI's MAKE_NVAPI_VERSION: struct size in the low 16 bits, version above.
    const fn version_of<T>(v: u32) -> u32 {
        std::mem::size_of::<T>() as u32 | (v << 16)
    }

    // The driver checks these sizes through the version field; a mismatch would be refused.
    const _: () = assert!(std::mem::size_of::<App>() == 12296);
    const _: () = assert!(std::mem::size_of::<Profile>() == 4116);
    const _: () = assert!(std::mem::size_of::<Setting>() == 12320);

    fn boxed_zeroed<T>() -> Box<T> {
        // SAFETY: every field of these plain C structs is valid when all bytes are zero.
        unsafe { Box::<T>::new_zeroed().assume_init() }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn copy_wide(dst: &mut [u16; STRING_LEN], s: &str) {
        for (d, c) in dst.iter_mut().zip(s.encode_utf16().take(STRING_LEN - 1)) {
            *d = c;
        }
    }

    /// The loaded API and an open settings session, closed on drop.
    struct Session {
        query: QueryInterface,
        handle: Handle,
    }

    impl Session {
        /// Loads nvapi64.dll (or nvapi.dll), initialises it and opens a session with the
        /// current settings loaded.
        fn open() -> Result<Self, String> {
            let names = if cfg!(target_pointer_width = "64") { "nvapi64.dll" } else { "nvapi.dll" };
            let lib_name = wide(names);
            // SAFETY: loading a system DLL by name and looking up one exported function.
            let query: QueryInterface = unsafe {
                let lib = LoadLibraryW(lib_name.as_ptr());
                if lib.is_null() {
                    return Err("No NVIDIA driver API on this PC (nvapi isn't installed).".into());
                }
                let p = GetProcAddress(lib, c"nvapi_QueryInterface".as_ptr().cast());
                let Some(p) = p else { return Err("The NVIDIA driver API has no entry point.".into()) };
                std::mem::transmute::<unsafe extern "system" fn() -> isize, QueryInterface>(p)
            };
            let mut s = Self { query, handle: std::ptr::null_mut() };
            let init: FnVoid = s.func(ID_INITIALIZE)?;
            // SAFETY: NvAPI_Initialize takes no arguments.
            check(unsafe { init() }, "start the NVIDIA driver API")?;
            let create: FnCreateSession = s.func(ID_CREATE_SESSION)?;
            // SAFETY: writes one session handle.
            check(unsafe { create(&mut s.handle) }, "open the driver settings")?;
            let load: FnSession = s.func(ID_LOAD_SETTINGS)?;
            // SAFETY: the session handle was just created.
            check(unsafe { load(s.handle) }, "read the driver settings")?;
            Ok(s)
        }

        /// Looks up one NVAPI function; an id the driver doesn't know is an error, never a call.
        fn func<F: Copy>(&self, id: u32) -> Result<F, String> {
            // SAFETY: nvapi_QueryInterface only maps an id to a function pointer (or null).
            let p = unsafe { (self.query)(id) };
            if p.is_null() {
                return Err(format!("This NVIDIA driver doesn't offer function {id:08X}."));
            }
            assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<*mut c_void>());
            // SAFETY: F is the documented signature of function `id` (see the ids above).
            Ok(unsafe { std::mem::transmute_copy::<*mut c_void, F>(&p) })
        }

        /// The profile that lists swkotor.exe, if any.
        fn find_profile(&self) -> Result<Option<Handle>, String> {
            let find: FnFindApp = self.func(ID_FIND_APPLICATION_BY_NAME)?;
            let mut app = boxed_zeroed::<App>();
            app.version = version_of::<App>(1);
            let name = wide("swkotor.exe");
            let mut profile: Handle = std::ptr::null_mut();
            // SAFETY: valid session, NUL-terminated name, out-pointers to owned memory.
            let r = unsafe { find(self.handle, name.as_ptr(), &mut profile, &mut *app) };
            Ok((r == 0 && !profile.is_null()).then_some(profile))
        }

        /// The current value of a DWORD setting in `profile`, or `None` when it isn't set there.
        fn get(&self, profile: Handle, id: u32) -> Result<Option<u32>, String> {
            let get: FnGetSetting = self.func(ID_GET_SETTING)?;
            let mut s = boxed_zeroed::<Setting>();
            s.version = version_of::<Setting>(1);
            // SAFETY: valid session and profile handles, out-struct with its version set.
            let r = unsafe { get(self.handle, profile, id, &mut *s) };
            Ok((r == 0).then(|| u32::from_le_bytes([s.current[0], s.current[1], s.current[2], s.current[3]])))
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            if self.handle.is_null() {
                return;
            }
            if let Ok(destroy) = self.func::<FnSession>(ID_DESTROY_SESSION) {
                // SAFETY: closes the session this struct opened.
                unsafe { destroy(self.handle) };
            }
        }
    }

    fn check(status: i32, what: &str) -> Result<(), String> {
        if status == 0 { Ok(()) } else { Err(format!("Couldn't {what} (NVIDIA status {status}).")) }
    }

    pub fn read_status() -> Result<Status, String> {
        let s = Session::open()?;
        match s.find_profile()? {
            None => Ok(Status { has_profile: false, threaded: None, present: None }),
            Some(p) => Ok(Status {
                has_profile: true,
                threaded: s.get(p, super::THREADED_OPTIMIZATION)?,
                present: s.get(p, super::PRESENT_METHOD)?,
            }),
        }
    }

    pub fn write_values(values: &[(u32, u32)]) -> Result<(), String> {
        let s = Session::open()?;
        let profile = match s.find_profile()? {
            Some(p) => p,
            None => {
                // No profile lists the game: make one just for it.
                let create_profile: FnCreateProfile = s.func(ID_CREATE_PROFILE)?;
                let create_app: FnCreateApp = s.func(ID_CREATE_APPLICATION)?;
                let mut prof = boxed_zeroed::<Profile>();
                prof.version = version_of::<Profile>(1);
                copy_wide(&mut prof.profile_name, "KotOR Widescreen - swkotor.exe");
                let mut handle: Handle = std::ptr::null_mut();
                // SAFETY: valid session, filled profile struct, out-handle.
                check(unsafe { create_profile(s.handle, &mut *prof, &mut handle) }, "make a driver profile for the game")?;
                let mut app = boxed_zeroed::<App>();
                app.version = version_of::<App>(1);
                copy_wide(&mut app.app_name, "swkotor.exe");
                // SAFETY: valid session and the profile just made.
                check(unsafe { create_app(s.handle, handle, &mut *app) }, "add the game to its driver profile")?;
                handle
            }
        };
        let set: FnSetSetting = s.func(ID_SET_SETTING)?;
        for (id, value) in values {
            let mut st = boxed_zeroed::<Setting>();
            st.version = version_of::<Setting>(1);
            st.setting_id = *id;
            st.setting_type = 0; // NVDRS_DWORD_TYPE
            st.current[..4].copy_from_slice(&value.to_le_bytes());
            // SAFETY: valid session and profile handles, filled setting struct.
            check(unsafe { set(s.handle, profile, &mut *st) }, "change a driver setting")?;
        }
        let save: FnSession = s.func(ID_SAVE_SETTINGS)?;
        // SAFETY: saves the session opened above.
        check(unsafe { save(s.handle) }, "save the driver settings")?;
        // Read back what the driver now reports, so a refused value never looks like success.
        for (id, value) in values {
            let now = s.get(profile, *id)?;
            if now != Some(*value) {
                return Err(format!(
                    "The driver saved setting {id:08X} as {} instead of {}.",
                    now.map_or("unset".into(), |v| v.to_string()),
                    value
                ));
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Status;
    pub fn read_status() -> Result<Status, String> {
        Err("NVIDIA driver settings can only be changed on Windows.".into())
    }
    pub fn write_values(_: &[(u32, u32)]) -> Result<(), String> {
        Err("NVIDIA driver settings can only be changed on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_values() {
        assert_eq!(describe(THREADED_OPTIMIZATION, Some(2)), "off");
        assert_eq!(describe(PRESENT_METHOD, Some(0)), "prefer native");
        assert!(describe(PRESENT_METHOD, None).contains("default"));
        assert!(Status { has_profile: true, threaded: Some(2), present: Some(0) }.is_safe());
    }
}
