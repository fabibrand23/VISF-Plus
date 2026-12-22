//! Where the bundle keeps its own files (VISF+ 3.4.0).
//!
//! - The DLL lies in a mods folder (`<vodka>\mods\bbc_mods.dll`, loaded by VODKA itself): everything
//!   lies beside it, settings and lists in `<mods>\intimacy\settings\`, logs in
//!   `<mods>\intimacy\logs\`. Nothing is written outside that folder.
//! - The DLL lies beside the game's program or in `bin\` (the old layout with the `xinput1_4.dll`
//!   loader): the launcher's root folder, and its `logs\`.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleExW(flags: u32, module_name: *const c_void, out_module: *mut *mut c_void) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, size: u32) -> u32;
}

/// The file this code was loaded from (the DLL; in the unit tests the test program).
fn own_file() -> Option<PathBuf> {
    const FROM_ADDRESS: u32 = 4;
    const UNCHANGED_REFCOUNT: u32 = 2;
    let mut module: *mut c_void = std::ptr::null_mut();
    let at = own_file as *const () as *const c_void;
    if unsafe { GetModuleHandleExW(FROM_ADDRESS | UNCHANGED_REFCOUNT, at, &mut module) } == 0 || module.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn is_bin(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"))
}

/// Pure: the mods folder the DLL lies in, if it is one (neither the program's own folder nor `bin\`).
fn mods_folder(dll: &Path, exe: &Path) -> Option<PathBuf> {
    let dir = dll.parent()?;
    let exe_dir = exe.parent()?;
    (!same_dir(dir, exe_dir) && !is_bin(dir)).then(|| dir.to_path_buf())
}

/// Pure: the launcher's root folder (the parent of `bin\`, or the program's folder).
fn launcher_root(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    Some(if is_bin(dir) { dir.parent().unwrap_or(dir) } else { dir }.to_path_buf())
}

/// The mods folder this DLL was loaded from (`None` in the old layout).
pub fn own_mods_folder() -> Option<PathBuf> {
    mods_folder(&own_file()?, &std::env::current_exe().ok()?)
}

/// A settings file or list of the bundle, by its file name. The folder is there afterwards.
pub fn settings_file(name: &str) -> Option<PathBuf> {
    let dir = match own_mods_folder() {
        Some(mods) => {
            let dir = mods.join("intimacy").join("settings");
            let _ = std::fs::create_dir_all(&dir);
            dir
        }
        None => launcher_root(&std::env::current_exe().ok()?)?,
    };
    Some(dir.join(name))
}

/// A log file of the bundle, by its file name. The folder is there afterwards.
pub fn log_file(name: &str) -> Option<PathBuf> {
    let dir = match own_mods_folder() {
        Some(mods) => mods.join("intimacy").join("logs"),
        None => launcher_root(&std::env::current_exe().ok()?)?.join("logs"),
    };
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dll_in_a_mods_folder_keeps_everything_beside_it() {
        let exe = Path::new(r"E:\Games\vodka-win64\vodka.exe");
        let found = |dll: &str| mods_folder(Path::new(dll), exe);
        assert_eq!(found(r"E:\Games\vodka-win64\mods\bbc_mods.dll"), Some(PathBuf::from(r"E:\Games\vodka-win64\mods")));
        assert_eq!(found(r"D:\My mods\bbc_mods.dll"), Some(PathBuf::from(r"D:\My mods")), "VODKA's extra folder");
        // The old layout: beside the program (whatever the case of its path), or in bin\.
        assert_eq!(found(r"e:\games\VODKA-win64\bbc_mods.dll"), None);
        assert_eq!(mods_folder(Path::new(r"C:\LARP\bin\bbc_mods.dll"), Path::new(r"C:\LARP\bin\larp.exe")), None);
        assert_eq!(launcher_root(exe), Some(PathBuf::from(r"E:\Games\vodka-win64")));
        assert_eq!(launcher_root(Path::new(r"C:\LARP\bin\larp.exe")), Some(PathBuf::from(r"C:\LARP")));
        // The unit tests run from a program of their own: the old layout.
        assert_eq!(own_mods_folder(), None);
    }
}
