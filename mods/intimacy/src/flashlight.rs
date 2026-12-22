//! VISF+ 3.0.4: a flashlight in sex scenes, without a lamp.
//!
//! Key 8 (default) steps it Off → 30 % → 60 % → 100 % → Off; key 9 steps its colour warmth. No
//! object is seen: only light, coming from where the camera is and falling onto what it looks at.
//! The game has no lamp for it: every frame the script fiber (`club_dancers`, ViceHook) asks the
//! game for a light at the camera, a little ahead of it in the direction of view, with the game's
//! own `DRAW_LIGHT_WITH_RANGE` (ViceHook native table: arguments "viiiff", corroborated; Kerosene's
//! sandbox uses it the same way). It goes out with the end of the scene.
//!
//! VISF+ 3.0.5: the light is a light of one frame. ViceHook runs its scripts only on frames on
//! which the game script it rides on asks for the player (17-44 of ~30-60 frames a second in a
//! test), so a light drawn from there was missing on some frames: it flickered. Now the mod finds
//! the native's handler in the game itself (the way ViceHook binds natives: every handler's cold
//! block names its 64-bit id) and draws the light once on EVERY game frame, from the script
//! thread under the natives lock. The fiber is only the fallback when the handler is not found.
//!
//! VISF+ 3.1.1: drawn right after the game has run its scripts (`mandy_sink::hook_scr_update_all`),
//! where the game's own scripts draw their lights. Before, it was drawn at the first natives call
//! of a frame, whichever thread and moment that was. The game empties its list of lights once a
//! frame (`game+0x54C1C20`): a light put in before that is gone before anything is drawn, so the
//! flashlight stayed dark whenever some natives call came that early. (The game also fades a light by
//! the script that asks for it; after the scripts there is none.)

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::math::Vec3;

/// Brightness steps: Off, 30 %, 60 %, 100 %.
pub const LEVEL_PCT: [u32; 4] = [0, 30, 60, 100];
/// Colour warmth: the colour temperature of the light.
pub const WARMTH_LABELS: [&str; 4] = ["Neutral (5000 K)", "Warm (3500 K)", "Very Warm (2700 K)", "Cool (6500 K)"];
const WARMTH_RGB: [[u8; 3]; 4] = [[255, 228, 206], [255, 196, 137], [255, 169, 87], [230, 238, 255]];
pub const WARMTH_DEFAULT: u32 = 0;
/// "Flashlight Power" (Mod Settings): a factor on every step, in case the game's light is too weak
/// or too strong at a place.
pub const POWER_LABELS: [&str; 3] = ["Low", "Normal", "High"];
const POWER_FACTOR: [f32; 3] = [0.5, 1.0, 2.0];
pub const POWER_DEFAULT: u32 = 1;
/// The game's brightness of each step at Normal (Kerosene: about 100 is dim, 1000 floods a room).
/// VISF+ 3.1.2: brighter, and every step more than twice the one before it (the eye hardly told
/// the old 120 / 240 / 400 apart).
const INTENSITY: [f32; 4] = [0.0, 200.0, 550.0, 1200.0];
/// How far the light reaches.
const RANGE_M: f32 = 12.0;
/// VISF+ 3.0.6: the light sits a little behind and above the camera (like a lamp on the camera):
/// ahead of it, it ended up inside the woman in Jason's POV (the camera is at his eyes).
const BEHIND_M: f32 = 0.15;
const ABOVE_M: f32 = 0.10;
/// The camera's move of the last frame is carried one frame on (the light is drawn before the
/// camera of this frame is known); a jump (a cut) is not.
const MAX_STEP_M: f32 = 0.5;

static LEVEL: AtomicU32 = AtomicU32::new(0);
static WARMTH: AtomicU32 = AtomicU32::new(WARMTH_DEFAULT);
static POWER: AtomicU32 = AtomicU32::new(POWER_DEFAULT);
static UNAVAILABLE_SAID: AtomicBool = AtomicBool::new(false);

/// DRAW_LIGHT_WITH_RANGE: its 64-bit id (ViceHook native table, "viiiff", corroborated).
pub const DRAW_LIGHT_ID: u64 = 0xF206_D80B_2D26_1FB3;
/// Its handler in the game (0 = not looked for yet, 1 = not found).
static HANDLER: AtomicUsize = AtomicUsize::new(0);
/// The system frame the light was last drawn on directly (once per frame).
static DRAWN_FRAME: AtomicU32 = AtomicU32::new(u32::MAX);

/// Pure: the 64-bit id a native handler names, from its first bytes `f` (up to 0x50) and the
/// cold block it jumps to (`cold(offset from the start of f)` gives 24 bytes there). Every
/// handler opens with `cmp dword [rcx+10h], 0` (its argument count) and a `js` to a cold block
/// that loads the handler's own id with `mov r64, imm64` (ViceHook's binding, checked by its
/// author against all 6,829 handlers of the game build).
pub fn native_id_in(f: &[u8], cold: impl Fn(isize) -> Option<[u8; 24]>) -> Option<u64> {
    let len = f.len().min(0x50);
    for o in 0..len.saturating_sub(3) {
        if f[o] != 0x83 || f[o + 1] != 0x79 || f[o + 2] != 0x10 || f[o + 3] != 0x00 {
            continue;
        }
        let mut target = None;
        let mut k = o + 4;
        while k < o + 16 && k + 6 <= f.len() {
            if f[k] == 0x78 {
                target = Some(k as isize + 2 + f[k + 1] as i8 as isize);
                break;
            }
            if f[k] == 0x0F && f[k + 1] == 0x88 {
                let rel = i32::from_le_bytes([f[k + 2], f[k + 3], f[k + 4], f[k + 5]]);
                target = Some(k as isize + 6 + rel as isize);
                break;
            }
            k += 1;
        }
        let bytes = cold(target?)?;
        for k in 0..14 {
            if (bytes[k] == 0x48 || bytes[k] == 0x49) && (0xB8..=0xBF).contains(&bytes[k + 1]) {
                let mut id = [0u8; 8];
                id.copy_from_slice(&bytes[k + 2..k + 10]);
                return Some(u64::from_le_bytes(id));
            }
        }
        return None;
    }
    None
}

/// Finds the handler of native `id` in the game image (its exception table lists every
/// function; the handlers are recognised by `native_id_in`). `None` if not found or ambiguous.
fn find_native_handler(id: u64) -> Option<usize> {
    use crate::rva::{base, rd};
    let b = base();
    if b == 0 {
        return None;
    }
    unsafe {
        let nt = b + rd::<u32>(b + 0x3C)? as usize;
        if rd::<u32>(nt)? != 0x0000_4550 {
            return None;
        }
        let sections = rd::<u16>(nt + 6)? as usize;
        let opt = nt + 24;
        let opt_size = rd::<u16>(nt + 20)? as usize;
        if rd::<u16>(opt)? != 0x20B {
            return None;
        }
        let (exc_rva, exc_size) = (rd::<u32>(opt + 112 + 3 * 8)? as usize, rd::<u32>(opt + 112 + 3 * 8 + 4)? as usize);
        let mut text = None;
        for i in 0..sections {
            let sh = opt + opt_size + i * 40;
            if rd::<[u8; 8]>(sh)?.starts_with(b".text\0") {
                let (vsize, va) = (rd::<u32>(sh + 8)? as usize, rd::<u32>(sh + 12)? as usize);
                text = Some((va, va + vsize));
            }
        }
        let (t0, t1) = text?;
        if exc_rva == 0 || exc_size == 0 {
            return None;
        }
        let mut found = None;
        for i in 0..exc_size / 12 {
            let e = b + exc_rva + i * 12;
            let (begin, end) = (rd::<u32>(e)? as usize, rd::<u32>(e + 4)? as usize);
            if begin < t0 || end > t1 || end < begin + 0x10 {
                continue;
            }
            let len = (end - begin).min(0x50);
            let f = std::slice::from_raw_parts((b + begin) as *const u8, len);
            let fstart = b + begin;
            let cold = |off: isize| -> Option<[u8; 24]> {
                let at = fstart as isize + off;
                if at < (b + t0) as isize || at + 24 > (b + t1) as isize {
                    return None;
                }
                rd::<[u8; 24]>(at as usize)
            };
            if native_id_in(f, cold) == Some(id) {
                if found.is_some() {
                    return None; // ambiguous: never bound
                }
                found = Some(fstart);
            }
        }
        found
    }
}

/// The handler of DRAW_LIGHT_WITH_RANGE, looked for once.
fn draw_light_handler() -> Option<usize> {
    match HANDLER.load(Ordering::Acquire) {
        0 => {
            let h = find_native_handler(DRAW_LIGHT_ID);
            HANDLER.store(h.unwrap_or(1), Ordering::Release);
            match h {
                Some(h) => tracing::info!("intimacy[light]: DRAW_LIGHT_WITH_RANGE handler at game+{:#x}: drawn on every frame", h - crate::rva::base()),
                None => tracing::warn!("intimacy[light]: DRAW_LIGHT_WITH_RANGE handler not found: drawn by the ViceHook script (may flicker)"),
            }
            h
        }
        1 => None,
        h => Some(h),
    }
}

/// The number of lights in the game's list for this frame (`draw_direct_locked` checks with it
/// that the game took the flashlight).
const RVA_LIGHT_COUNT: usize = 0x088C_D814;
/// The level whose first light was logged (`u32::MAX`: none yet), and the frames the game took it
/// and did not.
static LOGGED_LEVEL: AtomicU32 = AtomicU32::new(u32::MAX);
static TAKEN: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// The main thread, right after the game's scripts ran: the light of this frame.
pub fn draw_after_scripts() {
    if level() > 0 && HANDLER.load(Ordering::Acquire) > 1 && crate::is_scene_active() {
        crate::undress::with_natives_lock(|| unsafe { draw_direct_locked() });
    }
}

/// Script thread, under the natives lock (`draw_after_scripts`): draws the light once per
/// game frame through the native's own handler.
///
/// # Safety
/// Script thread, under `RVA_NATIVES_LOCK`.
pub unsafe fn draw_direct_locked() {
    let handler = HANDLER.load(Ordering::Acquire);
    if handler <= 1 {
        return;
    }
    let b = crate::rva::base();
    let Some(frame) = (unsafe { crate::rva::rd::<u32>(b + crate::rva::RVA_SYS_CLOCK_MAIN + 4) }) else { return };
    if DRAWN_FRAME.swap(frame, Ordering::AcqRel) == frame {
        return;
    }
    let Some((pos, rgb, range, brightness)) = light_params() else { return };
    #[repr(C)]
    struct NativeContext {
        args: *mut u64,
        ret: *mut u64,
        argc: i32,
        retc: i32,
    }
    let mut args = light_cells(pos, rgb, range, brightness);
    let mut ret = [0u64; 16];
    let mut ctx = NativeContext { args: args.as_mut_ptr(), ret: ret.as_mut_ptr(), argc: args.len() as i32, retc: 4 };
    let f: unsafe extern "win64" fn(*mut NativeContext) = unsafe { std::mem::transmute(handler) };
    let lights = || unsafe { crate::rva::rd::<i32>(b + RVA_LIGHT_COUNT) }.unwrap_or(-1);
    let before = lights();
    unsafe { f(&mut ctx) };
    let after = lights();
    if after > before { &TAKEN } else { &REFUSED }.fetch_add(1, Ordering::Relaxed);
    if LOGGED_LEVEL.swap(level(), Ordering::Relaxed) != level() {
        tracing::info!(
            "intimacy[light]: light at ({:.2}, {:.2}, {:.2}), brightness {brightness:.0}, range {range:.0} m; the game's lights {before} -> {after}",
            pos.x,
            pos.y,
            pos.z
        );
    }
}

/// The light went out: how many frames had it (for the log).
fn log_frames() {
    LOGGED_LEVEL.store(u32::MAX, Ordering::Relaxed);
    let (taken, refused) = (TAKEN.swap(0, Ordering::Relaxed), REFUSED.swap(0, Ordering::Relaxed));
    if taken + refused > 0 {
        tracing::info!("intimacy[light]: lit on {taken} frames, not taken by the game on {refused}");
    }
}

/// Pure: the argument cells of DRAW_LIGHT_WITH_RANGE (a vector is two cells: x|y and z).
pub fn light_cells(pos: Vec3, rgb: [u8; 3], range: f32, brightness: f32) -> [u64; 7] {
    [
        u64::from(pos.x.to_bits()) | u64::from(pos.y.to_bits()) << 32,
        u64::from(pos.z.to_bits()),
        u64::from(rgb[0]),
        u64::from(rgb[1]),
        u64::from(rgb[2]),
        u64::from(range.to_bits()),
        u64::from(brightness.to_bits()),
    ]
}

/// Pure: the next brightness step (Off → 30 → 60 → 100 → Off).
pub fn next_level(level: u32) -> u32 {
    (level + 1) % LEVEL_PCT.len() as u32
}

/// Pure: the next colour warmth.
pub fn next_warmth(warmth: u32) -> u32 {
    (warmth + 1) % WARMTH_LABELS.len() as u32
}

/// Pure: the game's brightness for a step and a power setting (0 = off).
pub fn intensity(level: u32, power: u32) -> f32 {
    INTENSITY[(level as usize).min(INTENSITY.len() - 1)] * POWER_FACTOR[(power as usize).min(POWER_FACTOR.len() - 1)]
}

/// Pure: where the light is for a camera at `pos` looking along `fwd` (a unit vector), one
/// frame after it was at `prev_pos` looking along `prev_fwd`: the camera's move is carried on by
/// one frame, then the light sits a little behind and above it.
pub fn light_pos(pos: Vec3, fwd: Vec3, prev_pos: Vec3, prev_fwd: Vec3) -> Vec3 {
    let step = pos.sub(prev_pos);
    let step = if step.len_sq() <= MAX_STEP_M * MAX_STEP_M { step } else { Vec3::ZERO };
    let turned = fwd.add(fwd.sub(prev_fwd));
    let dir = if turned.len_sq() > 0.25 && fwd.sub(prev_fwd).len_sq() < 0.25 { turned.normalize() } else { fwd };
    pos.add(step).sub(dir.scale(BEHIND_M)).add(Vec3::new(0.0, 0.0, ABOVE_M))
}

pub fn level() -> u32 {
    LEVEL.load(Ordering::Relaxed).min(LEVEL_PCT.len() as u32 - 1)
}
pub fn warmth() -> u32 {
    WARMTH.load(Ordering::Relaxed).min(WARMTH_LABELS.len() as u32 - 1)
}
pub fn power() -> u32 {
    POWER.load(Ordering::Relaxed).min(POWER_LABELS.len() as u32 - 1)
}
pub fn is_on() -> bool {
    level() > 0
}

/// Key 8 in a scene: the next brightness. Returns the text for the HUD.
pub fn step_level() -> String {
    let lvl = next_level(level());
    // The handler first (drawn on every frame); without it, the ViceHook script draws it.
    if lvl > 0 && draw_light_handler().is_none() && !crate::club_dancers::ensure_script_for_light() {
        LEVEL.store(0, Ordering::Relaxed);
        return "Flashlight needs ViceHook (Kerosene)".to_owned();
    }
    LEVEL.store(lvl, Ordering::Relaxed);
    tracing::info!("intimacy[light]: flashlight {}% ({})", LEVEL_PCT[lvl as usize], WARMTH_LABELS[warmth() as usize]);
    if lvl == 0 {
        log_frames();
    }
    if lvl == 0 { "Flashlight: off".to_owned() } else { format!("Flashlight: {}%", LEVEL_PCT[lvl as usize]) }
}

/// Key 9 in a scene: the next colour warmth. Returns the text for the HUD.
pub fn step_warmth() -> String {
    let w = next_warmth(warmth());
    WARMTH.store(w, Ordering::Relaxed);
    crate::voice_pack::save_settings();
    tracing::info!("intimacy[light]: flashlight colour {}", WARMTH_LABELS[w as usize]);
    format!("Flashlight colour: {}{}", WARMTH_LABELS[w as usize], if is_on() { "" } else { " (light is off)" })
}

/// The scene ended: the light goes out.
pub fn on_scene_stop() {
    if LEVEL.swap(0, Ordering::Relaxed) != 0 {
        tracing::info!("intimacy[light]: flashlight off (scene over)");
        log_frames();
    }
}

/// Script fiber (only when the handler was not found): the light to draw now,
/// `(position, colour, range, brightness)`.
pub fn light_now() -> Option<(Vec3, [u8; 3], f32, f32)> {
    if HANDLER.load(Ordering::Acquire) > 1 {
        return None; // drawn directly on every frame; never twice
    }
    light_params()
}

/// The light of this frame, `(position, colour, range, brightness)`, if it is on in a scene.
fn light_params() -> Option<(Vec3, [u8; 3], f32, f32)> {
    let lvl = level();
    if lvl == 0 || !crate::is_scene_active() {
        return None;
    }
    let (pos, fwd, prev_pos, prev_fwd) = crate::camera::light_pose()?;
    Some((light_pos(pos, fwd, prev_pos, prev_fwd), WARMTH_RGB[warmth() as usize], RANGE_M, intensity(lvl, power())))
}

/// The fiber found no `DRAW_LIGHT_WITH_RANGE` in this game build.
pub fn unavailable() {
    LEVEL.store(0, Ordering::Relaxed);
    if !UNAVAILABLE_SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!("intimacy[light]: this game build has no DRAW_LIGHT_WITH_RANGE - flashlight off");
        crate::undress::request_toast("VISF+", "Flashlight: this game version has no light for it", 4.0);
    }
}

// ---- settings (intimacy-voices.ini: flashlight_warmth, flashlight_power) --------------------------

fn parse_key(text: &str, key: &str, max: u32) -> Option<u32> {
    text.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            return None;
        }
        let (k, v) = line.split_once('=')?;
        if !k.trim().eq_ignore_ascii_case(key) {
            return None;
        }
        v.trim().parse::<u32>().ok().map(|n| n.min(max))
    })
}

/// Pure: `(warmth, power)` from the text of `intimacy-voices.ini` (missing lines: `None`).
pub fn parse_settings(text: &str) -> (Option<u32>, Option<u32>) {
    (
        parse_key(text, "flashlight_warmth", WARMTH_LABELS.len() as u32 - 1),
        parse_key(text, "flashlight_power", POWER_LABELS.len() as u32 - 1),
    )
}

pub fn load_settings(text: &str) {
    let (w, p) = parse_settings(text);
    if let Some(w) = w {
        WARMTH.store(w, Ordering::Relaxed);
    }
    if let Some(p) = p {
        POWER.store(p, Ordering::Relaxed);
    }
}

pub fn warmth_choice_values() -> Vec<String> {
    WARMTH_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn warmth_choice_get() -> usize {
    warmth() as usize
}
pub fn warmth_choice_set(i: usize) {
    WARMTH.store(i.min(WARMTH_LABELS.len() - 1) as u32, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}
pub fn power_choice_values() -> Vec<String> {
    POWER_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn power_choice_get() -> usize {
    power() as usize
}
pub fn power_choice_set(i: usize) {
    POWER.store(i.min(POWER_LABELS.len() - 1) as u32, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_steps_off_30_60_100_off() {
        let mut lvl = 0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            lvl = next_level(lvl);
            seen.push(LEVEL_PCT[lvl as usize]);
        }
        assert_eq!(seen, [30, 60, 100, 0, 30]);
    }

    #[test]
    fn brightness_follows_the_step_and_the_power() {
        assert_eq!(intensity(0, POWER_DEFAULT), 0.0);
        assert_eq!((intensity(1, POWER_DEFAULT), intensity(2, POWER_DEFAULT), intensity(3, POWER_DEFAULT)), (200.0, 550.0, 1200.0));
        assert!((2..4).all(|l| intensity(l, 1) > 2.0 * intensity(l - 1, 1)), "steps one can tell apart");
        assert_eq!((intensity(3, 0), intensity(3, 2)), (600.0, 2400.0));
        assert!(intensity(9, 9) > 0.0, "out of range values are clamped, not a panic");
    }

    #[test]
    fn warmth_goes_round_and_the_light_sits_ahead_of_the_camera() {
        let mut w = WARMTH_DEFAULT;
        for _ in 0..WARMTH_LABELS.len() {
            w = next_warmth(w);
        }
        assert_eq!(w, WARMTH_DEFAULT);
        // Warmer = less blue.
        assert!(WARMTH_RGB[1][2] < WARMTH_RGB[0][2] && WARMTH_RGB[2][2] < WARMTH_RGB[1][2]);
        assert!(WARMTH_RGB[3][2] > WARMTH_RGB[0][2], "cool is bluer than neutral");
        // A still camera: a little behind and above it.
        let (c, f) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
        let p = light_pos(c, f, c, f);
        assert!(p.x == 1.0 && (p.y - (2.0 - BEHIND_M)).abs() < 1e-5 && (p.z - (3.0 + ABOVE_M)).abs() < 1e-5);
        // A moving camera: one frame further on.
        let p = light_pos(c, f, Vec3::new(1.0, 1.9, 3.0), f);
        assert!((p.y - (2.1 - BEHIND_M)).abs() < 1e-5);
        // A cut (a jump of metres): not carried on.
        let p = light_pos(c, f, Vec3::new(9.0, 9.0, 9.0), f);
        assert!(p.x == 1.0 && (p.y - (2.0 - BEHIND_M)).abs() < 1e-5);
    }

    #[test]
    fn a_handler_names_its_own_id() {
        // cmp dword [rcx+10h],0 ; js +0x20 -> the cold block: mov rax, imm64 (the id).
        let mut f = vec![0x83, 0x79, 0x10, 0x00, 0x78, 0x20];
        f.resize(0x40, 0x90);
        let id = DRAW_LIGHT_ID;
        let cold = |off: isize| -> Option<[u8; 24]> {
            assert_eq!(off, 6 + 0x20);
            let mut b = [0x90u8; 24];
            b[3] = 0x48;
            b[4] = 0xB8;
            b[5..13].copy_from_slice(&id.to_le_bytes());
            Some(b)
        };
        assert_eq!(native_id_in(&f, cold), Some(id));
        // The long form of js (0F 88 rel32) too.
        let mut g = vec![0x48, 0x83, 0x79, 0x10, 0x00, 0x0F, 0x88, 0x10, 0x01, 0x00, 0x00];
        g.resize(0x40, 0x90);
        let cold2 = |off: isize| -> Option<[u8; 24]> {
            assert_eq!(off, 11 + 0x110);
            let mut b = [0u8; 24];
            b[0] = 0x49;
            b[1] = 0xBA;
            b[2..10].copy_from_slice(&7u64.to_le_bytes());
            Some(b)
        };
        assert_eq!(native_id_in(&g, cold2), Some(7));
        // Not a handler.
        assert_eq!(native_id_in(&[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57], |_| None), None);
    }

    #[test]
    fn the_light_cells_are_the_natives_arguments() {
        let c = light_cells(Vec3::new(1.0, -2.0, 3.5), [255, 196, 137], 12.0, 400.0);
        assert_eq!(c[0] as u32, 1.0f32.to_bits());
        assert_eq!((c[0] >> 32) as u32, (-2.0f32).to_bits());
        assert_eq!(c[1] as u32, 3.5f32.to_bits());
        assert_eq!(&c[2..5], &[255, 196, 137]);
        assert_eq!((c[5] as u32, c[6] as u32), (12.0f32.to_bits(), 400.0f32.to_bits()));
    }

    #[test]
    fn settings_are_read_from_the_file() {
        assert_eq!(parse_settings("volume = 80\r\nflashlight_warmth = 2\r\nflashlight_power = 0\r\n"), (Some(2), Some(0)));
        assert_eq!(parse_settings("flashlight_warmth = 9\nflashlight_power = 7"), (Some(3), Some(2)));
        assert_eq!(parse_settings("; flashlight_warmth = 1\r\n"), (None, None));
    }
}
