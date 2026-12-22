//! The mod is called `VISF+.dll` (3.4.1); the other BBC plugins look for `bbc_mods.dll`. The small
//! file `intimacy\bbc_mods.dll` (crate `bridge`) answers to that name and passes their calls on.

use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

/// The name the plugins look for.
pub const PLUGIN_NAME: &str = "bbc_mods.dll";

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

/// Makes the plugin functions known under the old name. Called before the plugins are started.
pub fn connect() {
    let Some(mods) = bbc_mods::paths::own_mods_folder() else { return };
    if !unsafe { GetModuleHandleW(wide(PLUGIN_NAME.as_ref()).as_ptr()) }.is_null() {
        // This DLL itself (an old name), or the official one was put there again.
        tracing::info!("plugins: a {PLUGIN_NAME} is loaded already");
        return;
    }
    let path = mods.join("intimacy").join(PLUGIN_NAME);
    let module = unsafe { LoadLibraryW(wide(path.as_os_str()).as_ptr()) };
    if module.is_null() {
        tracing::warn!("plugins: {} is missing; Chainsaw, Custom Radio and the other BBC plugins have no menu or do not start", path.display());
        return;
    }
    let functions: [usize; 6] = [
        crate::bbc_sdk_version as *const () as usize,
        crate::bbc_sdk_detour as *const () as usize,
        crate::bbc_sdk_set_dynamic_label as *const () as usize,
        crate::bbc_sdk_register_switch as *const () as usize,
        crate::bbc_sdk_register_choice as *const () as usize,
        crate::bbc_sdk_log as *const () as usize,
    ];
    let connected = unsafe { GetProcAddress(module, c"visf_bridge_connect".as_ptr().cast()) }.is_some_and(|f| {
        let f: unsafe extern "C" fn(*const usize, usize) -> bool = unsafe { std::mem::transmute(f) };
        unsafe { f(functions.as_ptr(), functions.len()) }
    });
    if connected {
        tracing::info!("plugins: {} passes their calls on", path.display());
    } else {
        tracing::warn!("plugins: {} does not belong to this version of VISF+", path.display());
    }
}
