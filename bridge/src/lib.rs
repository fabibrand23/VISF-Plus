//! `mods\intimacy\bbc_mods.dll`: the mod itself is called `VISF+.dll` (VISF+ 3.4.1), but Chainsaw,
//! Custom Radio, Salon Plus, Lucia Emotes, Car Wardrobe and Body Studio look for a loaded module
//! named `bbc_mods.dll` and call its `bbc_sdk_*` functions. `VISF+.dll` loads this little file before
//! it starts them and hands over its own functions; every call is passed on as it is.
//!
//! It has no `bbc_mod_init` and does nothing by itself.

use std::ffi::c_char;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The functions of `VISF+.dll`, in the order of `payload/src/bridge.rs`.
const COUNT: usize = 6;
static FUNCTIONS: [AtomicUsize; COUNT] = [const { AtomicUsize::new(0) }; COUNT];

/// Called once by `VISF+.dll`. `false`: the two files do not belong together.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn visf_bridge_connect(functions: *const usize, count: usize) -> bool {
    if functions.is_null() || count != COUNT {
        return false;
    }
    for (i, slot) in FUNCTIONS.iter().enumerate() {
        slot.store(unsafe { *functions.add(i) }, Ordering::Release);
    }
    true
}

/// Passes a call on (`$none` before `VISF+.dll` has connected).
macro_rules! pass_on {
    ($at:literal, $none:expr, $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name($($arg: $ty),*) -> $ret {
            let f = FUNCTIONS[$at].load(Ordering::Acquire);
            if f == 0 {
                return $none;
            }
            let f: unsafe extern "C" fn($($ty),*) -> $ret = unsafe { std::mem::transmute(f) };
            unsafe { f($($arg),*) }
        }
    };
}

pass_on!(0, 0, bbc_sdk_version() -> u32);
pass_on!(1, -1, bbc_sdk_detour(target: usize, entry: *const u8, entry_len: usize, rip_rel: *const usize, rip_rel_len: usize, hook: usize, original: *mut usize) -> i32);
pass_on!(2, (), bbc_sdk_set_dynamic_label(hash: u32, text: *const u8, len: usize) -> ());
pass_on!(3, (), bbc_sdk_register_switch(group: *const c_char, key: *const c_char, label: *const c_char, help: *const c_char, get: usize, set: usize) -> ());
pass_on!(4, (), bbc_sdk_register_choice(group: *const c_char, key: *const c_char, label: *const c_char, help: *const c_char, values: usize, get: usize, set: usize) -> ());
pass_on!(5, (), bbc_sdk_log(text: *const u8, len: usize) -> ());

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn version() -> u32 {
        7
    }
    unsafe extern "C" fn detour(a: usize, b: *const u8, c: usize, d: *const usize, e: usize, f: usize, g: *mut usize) -> i32 {
        unsafe { *g = a + b as usize + c + d as usize + e + f };
        -2
    }

    #[test]
    fn calls_arrive_as_they_were_made() {
        let mut out = 0;
        assert_eq!(unsafe { bbc_sdk_version() }, 0, "nobody there yet");
        assert_eq!(unsafe { bbc_sdk_detour(1, std::ptr::null(), 0, std::ptr::null(), 0, 0, &mut out) }, -1);
        let table = [version as *const () as usize, detour as *const () as usize, 0, 0, 0, 0];
        assert!(!unsafe { visf_bridge_connect(table.as_ptr(), 5) });
        assert!(unsafe { visf_bridge_connect(table.as_ptr(), 6) });
        assert_eq!(unsafe { bbc_sdk_version() }, 7);
        assert_eq!(unsafe { bbc_sdk_detour(1, 20 as *const u8, 300, 4000 as *const usize, 50_000, 600_000, &mut out) }, -2);
        assert_eq!(out, 654_321, "all seven values, in their places");
        unsafe { bbc_sdk_log(std::ptr::null(), 0) };
    }
}
