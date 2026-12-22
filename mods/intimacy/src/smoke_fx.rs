//! The smoke Jason breathes out ("420"), drawn by the mod itself (VISF+ 2.0.0).
//!
//! The one smoke effect of the game whose name is known (`veh_exhaust_misfire`, the chainsaw
//! mod's exhaust puff) starts, but nobody sees it as a breath of smoke. So the breath is a small
//! particle system of the mod's own:
//! - **World:** every puff is a point in the world: it leaves his lips along his face, slows
//!   down, rises, grows and fades (`step`, `look`). `emit` is called by `smoke` while he breathes
//!   out.
//! - **Screen:** the camera of the frame that is shown (`camera::last_cam_view`: its axes, place
//!   and field of view, read in the camera hook) puts each puff on the game window (`project`).
//! - **Picture:** a second click-through overlay window like the HUD's, with per-pixel alpha
//!   (`UpdateLayeredWindow`). About 30 times a second the puffs are drawn as soft discs into a
//!   bitmap the size of their bounding box (at most `MAX_SIDE` square) and shown over the game.
//!
//! The smoke is not hidden by what stands in front of it (it is drawn over the picture). It is
//! not drawn while the game is paused or not the front window.
//!
//! VISF+ 2.5.0:
//! - The breath spreads: the puffs fly apart in a wide cone, travel up to a metre and a half,
//!   live four to six seconds and grow into clouds (before they stayed in one small cloud right
//!   in front of his mouth).
//! - **Screen effects** while he is high ("420: Screen Effects"): the game's own weed picture
//!   effect never shows, because the game keeps its one script timecycle slot busy all the time
//!   (area and weather modifiers). So the mod draws its own over the whole game picture, in a
//!   second overlay window: a colour haze, a dark frame that breathes, rings of light that run
//!   outwards, and an outline that sways. All of it is as strong as the high and gone with it.
//!   A picture is one table lookup per pixel (`screen_table`, `screen_axes`, `fill_screen`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::camera::CamView;
use crate::math::Vec3;

/// The bitmap is at most this many pixels wide and high (the puffs' bounding box is cut to it).
pub const MAX_SIDE: i32 = 2048;
/// A puff is at most this many pixels in radius, however close the camera is.
pub const MAX_RADIUS_PX: f32 = 340.0;
/// How many puffs live at once at most (older ones go first).
pub const MAX_PUFFS: usize = 48;
/// Smoke colour (a light warm grey).
const SMOKE_RGB: (u32, u32, u32) = (228, 226, 220);

/// One puff of smoke in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puff {
    pub pos: Vec3,
    pub vel: Vec3,
    /// How long it has lived and how long it lives (ms of unpaused game).
    pub age_ms: f32,
    pub life_ms: f32,
    /// Its strongest opacity, 0..1.
    pub alpha: f32,
    /// How big it gets (radius in m at the end of its life).
    pub size: f32,
}

static PUFFS: Mutex<Vec<Puff>> = Mutex::new(Vec::new());
#[cfg_attr(test, allow(dead_code))]
static LAST_STEP_MS: AtomicU64 = AtomicU64::new(0);
static EMITTED: AtomicU64 = AtomicU64::new(0);

/// Pure: a new puff at his lips. `face` points out of his face; `roll` makes each one differ a
/// little in direction, speed, size and life.
pub fn new_puff(mouth: Vec3, face: Vec3, roll: u64, alpha: f32) -> Puff {
    let r = |shift: u32| ((roll >> shift) & 0x3FF) as f32 / 1023.0; // 0..1
    let fwd = face.normalize();
    // Two directions across the breath.
    let up = Vec3::new(0.0, 0.0, 1.0);
    let mut side = fwd.cross(up);
    side = if side.len_sq() < 1e-4 { Vec3::new(1.0, 0.0, 0.0) } else { side.normalize() };
    let lift = side.cross(fwd).normalize();
    // A wide cone (2.5.0): fast and slow puffs, clearly to the sides, up and down.
    let speed = 0.55 + 0.80 * r(0);
    let vel = fwd.scale(speed).add(side.scale((r(10) - 0.5) * 1.00)).add(lift.scale((r(20) - 0.5) * 0.60));
    Puff { pos: mouth, vel, age_ms: 0.0, life_ms: 3_800.0 + 2_400.0 * r(30), alpha: alpha.clamp(0.0, 1.0), size: 0.30 + 0.34 * r(40) }
}

/// Pure: the puff `dt_s` seconds later: the breath slows down within two seconds and the warm
/// smoke rises slowly.
pub fn step(mut p: Puff, dt_s: f32) -> Puff {
    let dt = dt_s.clamp(0.0, 0.1);
    let slow = (-1.15 * dt).exp();
    p.vel = p.vel.scale(slow);
    p.vel.z += 0.16 * dt;
    p.pos = p.pos.add(p.vel.scale(dt));
    p.age_ms += dt * 1000.0;
    p
}

/// Pure: how the puff looks now: `(radius in m, opacity 0..1)`. It starts as a small dense wisp,
/// grows to its size and thins out to nothing.
pub fn look(p: &Puff) -> (f32, f32) {
    let t = (p.age_ms / p.life_ms).clamp(0.0, 1.0);
    let radius = 0.025 + (p.size - 0.025) * t.powf(0.65);
    let fade_in = (p.age_ms / 140.0).clamp(0.0, 1.0);
    let opacity = p.alpha * fade_in * (1.0 - t).powf(1.4);
    (radius, opacity)
}

/// Pure: where the world point `p` is on a game picture of `w` x `h` pixels:
/// `(x, y, pixels per metre at its depth)`. `None` behind the camera or closer than 12 cm.
pub fn project(view: &CamView, p: Vec3, w: f32, h: f32) -> Option<(f32, f32, f32)> {
    let rel = p.sub(view.pos);
    let depth = rel.dot(view.fwd);
    if !(depth > 0.12) || !(view.fov_deg > 1.0 && view.fov_deg < 170.0) {
        return None;
    }
    let focal = (h * 0.5) / (view.fov_deg.to_radians() * 0.5).tan();
    let x = w * 0.5 + rel.dot(view.right) / depth * focal;
    let y = h * 0.5 - rel.dot(view.up) / depth * focal;
    (x.is_finite() && y.is_finite()).then_some((x, y, focal / depth))
}

/// Pure: draws one soft disc into a premultiplied ARGB picture (`buf`: rows of `stride` pixels,
/// `w` x `h` used): opacity `alpha` (0..1) in the middle, falling smoothly to nothing at
/// `radius`. "Over" blending, so discs add up to denser smoke.
pub fn blend_disc(buf: &mut [u32], stride: usize, w: i32, h: i32, cx: f32, cy: f32, radius: f32, alpha: f32) {
    if !(radius > 0.5) || !(alpha > 0.002) || w <= 0 || h <= 0 {
        return;
    }
    let (x0, x1) = (((cx - radius).floor() as i32).max(0), ((cx + radius).ceil() as i32).min(w - 1));
    let (y0, y1) = (((cy - radius).floor() as i32).max(0), ((cy + radius).ceil() as i32).min(h - 1));
    let inv_r2 = 1.0 / (radius * radius);
    let peak = alpha.clamp(0.0, 1.0) * 255.0;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        let row = y as usize * stride;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let q = 1.0 - (dx * dx + dy * dy) * inv_r2;
            if q <= 0.0 {
                continue;
            }
            let a = (peak * q * q) as u32; // 0..255
            if a == 0 {
                continue;
            }
            let Some(px) = buf.get_mut(row + x as usize) else { continue };
            let keep = 255 - a;
            let d = *px;
            let mix = |src: u32, dst: u32| (src * a + dst * keep + 127) / 255;
            let da = d >> 24;
            let (dr, dg, db) = ((d >> 16) & 0xFF, (d >> 8) & 0xFF, d & 0xFF);
            // Premultiplied: the source channel is colour * a / 255, written as `mix(colour, dst)`.
            let na = (a * 255 + da * keep + 127) / 255;
            *px = (na.min(255) << 24) | (mix(SMOKE_RGB.0, dr).min(255) << 16) | (mix(SMOKE_RGB.1, dg).min(255) << 8) | mix(SMOKE_RGB.2, db).min(255);
        }
    }
}

/// A puff as it is drawn: middle, radius (px), opacity.
type Disc = (f32, f32, f32, f32);

/// Pure: the puffs on a game picture of `w` x `h` pixels, and the box around them cut to the
/// picture and to `MAX_SIDE`: `(discs, left, top, width, height)`. `None` when nothing shows.
pub fn layout(puffs: &[Puff], view: &CamView, w: i32, h: i32) -> Option<(Vec<Disc>, i32, i32, i32, i32)> {
    let mut discs: Vec<Disc> = Vec::new();
    for p in puffs {
        let (radius_m, opacity) = look(p);
        if opacity <= 0.004 {
            continue;
        }
        let Some((x, y, px_per_m)) = project(view, p.pos, w as f32, h as f32) else { continue };
        let r = (radius_m * px_per_m).clamp(3.0, MAX_RADIUS_PX);
        if x + r < 0.0 || y + r < 0.0 || x - r > w as f32 || y - r > h as f32 {
            continue;
        }
        discs.push((x, y, r, opacity));
    }
    if discs.is_empty() {
        return None;
    }
    let left = discs.iter().map(|d| d.0 - d.2).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
    let top = discs.iter().map(|d| d.1 - d.2).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
    let right = (discs.iter().map(|d| d.0 + d.2).fold(f32::MIN, f32::max).ceil() as i32).min(w);
    let bottom = (discs.iter().map(|d| d.1 + d.2).fold(f32::MIN, f32::max).ceil() as i32).min(h);
    let (bw, bh) = ((right - left).min(MAX_SIDE), (bottom - top).min(MAX_SIDE));
    (bw > 0 && bh > 0).then_some((discs, left, top, bw, bh))
}

// ---------------------------------------------------------------------------
// Screen effects while he is high
// ---------------------------------------------------------------------------

/// The picture effect is a function of one number per pixel (how far from the middle it is,
/// swayed a little): so many table entries cover 0..`SCREEN_V_MAX`.
pub const SCREEN_TABLE: usize = 2048;
/// The middle of the picture is 0, the middle of an edge 1, a corner 2; the sway adds a little.
pub const SCREEN_V_MAX: f32 = 2.4;
/// The game picture is at most this big (pixels); a bigger one gets no screen effect.
pub const SCREEN_MAX_PIXELS: i64 = 3840 * 2160;

/// Pure: can the screen effects be drawn over a game picture of `w` x `h` pixels?
pub fn screen_picture_ok(w: i32, h: i32) -> bool {
    w >= 320 && h >= 200 && w as i64 * h as i64 <= SCREEN_MAX_PIXELS
}

/// Pure: a colour from hue (degrees), saturation and value (0..1).
pub fn hsv(h_deg: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (r + m, g + m, b + m)
}

/// Pure: `(the light colour of haze and rings, the dark colour of the frame)` (0..1 each) of a
/// "Screen Colours" setting at `t_s` seconds. "Rainbow" goes once around the colours in 24 s.
pub fn screen_colours(setting: u32, t_s: f32) -> ((f32, f32, f32), (f32, f32, f32)) {
    match setting {
        1 => ((0.45, 1.0, 0.58), (0.02, 0.16, 0.07)),  // Green Haze
        2 => ((0.80, 0.48, 1.0), (0.12, 0.02, 0.20)),  // Purple Haze
        3 => ((1.0, 0.74, 0.36), (0.20, 0.08, 0.02)),  // Warm Glow
        _ => {
            let hue = t_s * 15.0;
            (hsv(hue, 0.62, 1.0), hsv(hue + 150.0, 0.85, 0.22))
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Pure: `(opacity of the light layer, opacity of the dark frame)` at the distance `r` from the
/// middle of the picture (0 = middle, 1 = middle of an edge, 1.41 = corner), `t_s` seconds on,
/// at the effect strength `k` (`smoke::screen_fx_now`, 0..1.15):
/// - a haze over everything, a little stronger while he "breathes";
/// - rings of light that run outwards (one every three seconds or so), none in the very middle;
/// - a dark frame from the edges inwards whose inner edge breathes.
pub fn screen_layers(r: f32, t_s: f32, k: f32) -> (f32, f32) {
    let k = k.clamp(0.0, 1.5);
    let breath = 0.5 + 0.5 * (t_s * 1.1).sin();
    let haze = 0.075 * (0.75 + 0.25 * breath);
    let wave = 0.5 + 0.5 * (r * 13.0 - t_s * 2.1).sin();
    let rings = 0.12 * wave * wave * smoothstep(0.12, 0.75, r);
    let frame = 0.62 * smoothstep(0.38 + 0.07 * breath, 1.36, r);
    (((haze + rings) * k).clamp(0.0, 0.6), (frame * k).clamp(0.0, 0.85))
}

/// Pure: the table of one picture: premultiplied ARGB for every `v` (0..`SCREEN_V_MAX`, the
/// squared distance from the middle): the dark frame over the light layer.
pub fn screen_table(k: f32, colours: u32, t_s: f32) -> Vec<u32> {
    let (light, dark) = screen_colours(colours, t_s);
    (0..SCREEN_TABLE)
        .map(|i| {
            let v = i as f32 * SCREEN_V_MAX / (SCREEN_TABLE - 1) as f32;
            let (al, ad) = screen_layers(v.sqrt(), t_s, k);
            // "Over": the frame covers its share of the light layer.
            let a = ad + al * (1.0 - ad);
            let ch = |l: f32, d: f32| ((d * ad + l * al * (1.0 - ad)) * 255.0).round().clamp(0.0, 255.0) as u32;
            let alpha = (a * 255.0).round().clamp(0.0, 255.0) as u32;
            // Premultiplied: no channel above the alpha.
            (alpha << 24) | (ch(light.0, dark.0).min(alpha) << 16) | (ch(light.1, dark.1).min(alpha) << 8) | ch(light.2, dark.2).min(alpha)
        })
        .collect()
}

/// Pure: for a picture of `w` x `h` pixels the table index parts of every column and every row
/// (a pixel's index is their sum, see `fill_screen`): the squared distance from the middle, and
/// a slow sway of the outline that grows with the strength `k`.
pub fn screen_axes(w: usize, h: usize, t_s: f32, k: f32) -> (Vec<i32>, Vec<i32>) {
    let scale = (SCREEN_TABLE - 1) as f32 / SCREEN_V_MAX;
    let sway = 0.05 * k.clamp(0.0, 1.5);
    let axis = |n: usize, freq: f32, speed: f32| -> Vec<i32> {
        (0..n)
            .map(|i| {
                let u = if n > 1 { (i as f32 + 0.5) / n as f32 * 2.0 - 1.0 } else { 0.0 };
                ((u * u + sway * (u * freq + t_s * speed).sin()) * scale).round() as i32
            })
            .collect()
    };
    (axis(w, 5.0, 0.9), axis(h, 4.0, -0.7))
}

/// Pure: fills a picture (`buf`: rows of `stride` pixels) from the table: one lookup per pixel.
pub fn fill_screen(buf: &mut [u32], stride: usize, ax: &[i32], by: &[i32], table: &[u32]) {
    let Some(top) = table.len().checked_sub(1) else { return };
    for (y, &b) in by.iter().enumerate() {
        let Some(row) = buf.get_mut(y * stride..y * stride + ax.len()) else { return };
        for (px, &a) in row.iter_mut().zip(ax) {
            *px = table[((a + b).max(0) as usize).min(top)];
        }
    }
}

/// Starts the overlay thread (the smoke's and the screen effects' windows) if it does not run.
pub fn ensure_overlay() {
    #[cfg(not(test))]
    window::ensure_started();
}

/// Frame thread: one more puff leaves his lips (`mouth`, world) along `face`.
pub fn emit(mouth: Vec3, face: Vec3, roll: u64, alpha: f32) {
    if !(mouth.x.is_finite() && mouth.y.is_finite() && mouth.z.is_finite()) || face.len_sq() < 1e-6 {
        return;
    }
    if let Ok(mut puffs) = PUFFS.lock() {
        if puffs.len() >= MAX_PUFFS {
            puffs.remove(0);
        }
        puffs.push(new_puff(mouth, face, roll, alpha));
    }
    if EMITTED.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!("intimacy[420]: first puff of drawn smoke at ({:.2},{:.2},{:.2})", mouth.x, mouth.y, mouth.z);
    }
    #[cfg(not(test))]
    window::ensure_started();
}

#[cfg_attr(test, allow(dead_code))]
/// Overlay thread: moves the puffs on (not while the game is paused) and returns the living ones.
fn advance(now_ms: u64, paused: bool) -> Vec<Puff> {
    let last = LAST_STEP_MS.swap(now_ms, Ordering::Relaxed);
    let dt = if last == 0 || paused { 0.0 } else { now_ms.saturating_sub(last).min(100) as f32 / 1000.0 };
    let Ok(mut puffs) = PUFFS.lock() else { return Vec::new() };
    if dt > 0.0 {
        for p in puffs.iter_mut() {
            *p = step(*p, dt);
        }
        puffs.retain(|p| p.age_ms < p.life_ms);
    }
    puffs.clone()
}

#[cfg(not(test))]
mod window {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteObject, SelectObject,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, HTTRANSPARENT, HWND_TOPMOST, MSG, RegisterClassExW,
        SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
        UpdateLayeredWindow, WM_NCHITTEST, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    use super::{MAX_SIDE, advance, blend_disc, fill_screen, layout, screen_axes, screen_table};

    static STARTED: OnceLock<()> = OnceLock::new();
    static SHOWN: AtomicBool = AtomicBool::new(false);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    /// The screen effects' window is shown; its pictures so far.
    static SCREEN_SHOWN: AtomicBool = AtomicBool::new(false);
    static SCREEN_FRAMES: AtomicU64 = AtomicU64::new(0);
    /// The timers of the two windows.
    const TIMER_SMOKE: usize = 1;
    const TIMER_SCREEN: usize = 2;

    /// The screen effects' bitmap: as big as the game picture, made anew when that changes.
    /// Only the overlay thread touches it.
    struct ScreenSurface {
        dc: usize,
        bmp: usize,
        bits: usize,
        w: i32,
        h: i32,
    }
    static SCREEN_SURFACE: std::sync::Mutex<Option<ScreenSurface>> = std::sync::Mutex::new(None);
    static SCREEN_BITMAP_WARNED: AtomicBool = AtomicBool::new(false);

    /// The bitmap the smoke is drawn into, and the memory DC it is selected in.
    struct Surface {
        dc: usize,
        bits: usize,
    }
    static SURFACE: OnceLock<Surface> = OnceLock::new();

    pub fn ensure_started() {
        STARTED.get_or_init(|| {
            let _ = std::thread::Builder::new().name("visf-smoke".into()).spawn(window_thread);
        });
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn hide(hwnd: HWND) {
        if SHOWN.swap(false, Ordering::Relaxed) {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
    }

    fn hide_screen(hwnd: HWND, why: &str) {
        if SCREEN_SHOWN.swap(false, Ordering::Relaxed) {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            tracing::info!("intimacy[420]: screen effects off ({why}; {} pictures so far)", SCREEN_FRAMES.load(Ordering::Relaxed));
        }
    }

    /// A top-down 32-bit bitmap with per-pixel alpha of `w` x `h` pixels in `dc`: `(bitmap, bits)`.
    unsafe fn new_bitmap(dc: *mut core::ffi::c_void, w: i32, h: i32) -> Option<(usize, usize)> {
        unsafe {
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc as _, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            (!bmp.is_null() && !bits.is_null()).then_some((bmp as usize, bits as usize))
        }
    }

    /// One picture of the screen effects over the whole game picture, as strong as the high is.
    unsafe fn draw_screen(hwnd: HWND) {
        let k = crate::smoke::screen_fx_now();
        if k <= 0.004 {
            hide_screen(hwnd, "sober, or switched off");
            return;
        }
        if crate::rva::is_game_paused() {
            hide_screen(hwnd, "game paused");
            return;
        }
        let Some(game) = crate::hud::foreground_game_window(hwnd) else {
            hide_screen(hwnd, "the game is not the front window");
            return;
        };
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut origin = POINT { x: 0, y: 0 };
        let ok = unsafe { GetClientRect(game, &mut rc) != 0 && ClientToScreen(game, &mut origin) != 0 };
        let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
        if !ok || !super::screen_picture_ok(cw, ch) {
            hide_screen(hwnd, "no usable game picture");
            return;
        }
        let Ok(mut slot) = SCREEN_SURFACE.lock() else { return };
        // The bitmap as big as the game picture (made anew when the picture's size changed).
        if slot.as_ref().is_none_or(|s| s.w != cw || s.h != ch) {
            unsafe {
                // The memory DC is made once and kept; a fresh bitmap goes into it first, then
                // the old one can go.
                let (dc, old_bmp) = match slot.take() {
                    Some(old) => (old.dc, old.bmp),
                    None => (CreateCompatibleDC(std::ptr::null_mut()) as usize, 0),
                };
                if dc == 0 {
                    return;
                }
                let Some((bmp, bits)) = new_bitmap(dc as _, cw, ch) else {
                    // (No surface: tried again with the next picture; the DC is kept in a
                    // surface without a size.)
                    *slot = Some(ScreenSurface { dc, bmp: old_bmp, bits: 0, w: 0, h: 0 });
                    if !SCREEN_BITMAP_WARNED.swap(true, Ordering::Relaxed) {
                        tracing::warn!("intimacy[420]: could not create the screen effects' bitmap ({cw}x{ch})");
                    }
                    return;
                };
                SelectObject(dc as _, bmp as _);
                if old_bmp != 0 {
                    DeleteObject(old_bmp as _);
                }
                *slot = Some(ScreenSurface { dc, bmp, bits, w: cw, h: ch });
            }
        }
        let Some(surface) = slot.as_ref().filter(|s| s.bits != 0 && s.w == cw && s.h == ch) else { return };
        // (Within an hour, so the seconds keep their fine steps as a float.)
        let t_s = (crate::now_ms() % 3_600_000) as f32 / 1000.0;
        let table = screen_table(k, crate::smoke::colour_setting(), t_s);
        let (ax, by) = screen_axes(cw as usize, ch as usize, t_s, k);
        let buf = unsafe { std::slice::from_raw_parts_mut(surface.bits as *mut u32, cw as usize * ch as usize) };
        fill_screen(buf, cw as usize, &ax, &by, &table);
        let size = SIZE { cx: cw, cy: ch };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &origin, &size, surface.dc as _, &src, 0, &blend, ULW_ALPHA);
            if !SCREEN_SHOWN.swap(true, Ordering::Relaxed) {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                tracing::info!(
                    "intimacy[420]: screen effects on (strength {k:.2}, colours {}, picture {cw}x{ch})",
                    crate::smoke::COLOUR_LABELS[crate::smoke::colour_setting() as usize]
                );
            }
            // Stay above the game (and re-assert it about once a second).
            if SCREEN_FRAMES.fetch_add(1, Ordering::Relaxed) % 20 == 0 {
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// One picture: the puffs as they are now, over the game window.
    unsafe fn draw(hwnd: HWND) {
        let paused = crate::rva::is_game_paused();
        let puffs = advance(crate::now_ms(), paused);
        let (Some(surface), false, false) = (SURFACE.get(), puffs.is_empty(), paused) else {
            hide(hwnd);
            return;
        };
        let (Some(game), Some(view)) = (crate::hud::foreground_game_window(hwnd), crate::camera::last_cam_view()) else {
            hide(hwnd);
            return;
        };
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut origin = POINT { x: 0, y: 0 };
        let ok = unsafe { GetClientRect(game, &mut rc) != 0 && ClientToScreen(game, &mut origin) != 0 };
        let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
        if !ok || cw < 320 || ch < 200 {
            hide(hwnd);
            return;
        }
        let Some((discs, left, top, w, h)) = layout(&puffs, &view, cw, ch) else {
            hide(hwnd);
            return;
        };
        let stride = MAX_SIDE as usize;
        let buf = unsafe { std::slice::from_raw_parts_mut(surface.bits as *mut u32, stride * MAX_SIDE as usize) };
        for row in 0..h as usize {
            buf[row * stride..row * stride + w as usize].fill(0);
        }
        for (x, y, r, a) in discs {
            blend_disc(buf, stride, w, h, x - left as f32, y - top as f32, r, a);
        }
        let dst = POINT { x: origin.x + left, y: origin.y + top };
        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &dst, &size, surface.dc as _, &src, 0, &blend, ULW_ALPHA);
            if !SHOWN.swap(true, Ordering::Relaxed) {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            // Stay above the game (and re-assert it about once a second).
            if FRAMES.fetch_add(1, Ordering::Relaxed) % 30 == 0 {
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_NCHITTEST => HTTRANSPARENT as i32 as LRESULT,
            WM_TIMER => {
                if wparam == TIMER_SCREEN {
                    unsafe { draw_screen(hwnd) };
                } else {
                    unsafe { draw(hwnd) };
                }
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn window_thread() {
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class = wide("VISF_SMOKE");
            let title = wide("VISF+ Smoke");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                16,
                16,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                tracing::warn!("intimacy[420]: could not create the smoke window");
                return;
            }
            // A top-down 32-bit bitmap with per-pixel alpha, `MAX_SIDE` square.
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: MAX_SIDE,
                biHeight: -MAX_SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if dc.is_null() || bmp.is_null() || bits.is_null() {
                tracing::warn!("intimacy[420]: could not create the smoke bitmap");
                return;
            }
            SelectObject(dc, bmp);
            let _ = SURFACE.set(Surface { dc: dc as usize, bits: bits as usize });
            SetTimer(hwnd, TIMER_SMOKE, 33, None);
            tracing::info!("intimacy[420]: smoke window ready");
            // The screen effects' window: the same kind, over the whole game picture, 20 pictures
            // a second (its effects are slow).
            let screen_title = wide("VISF+ 420");
            let screen = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                screen_title.as_ptr(),
                WS_POPUP,
                0,
                0,
                16,
                16,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if screen.is_null() {
                tracing::warn!("intimacy[420]: could not create the screen effects' window");
            } else {
                SetTimer(screen, TIMER_SCREEN, 50, None);
                tracing::info!("intimacy[420]: screen effects' window ready");
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> CamView {
        // At the origin, looking along +Y, upright, 42 degrees: the scene camera's view.
        CamView { right: Vec3::new(1.0, 0.0, 0.0), fwd: Vec3::new(0.0, 1.0, 0.0), up: Vec3::new(0.0, 0.0, 1.0), pos: Vec3::ZERO, fov_deg: 42.0 }
    }

    #[test]
    fn a_puff_leaves_his_lips_slows_down_rises_grows_and_fades() {
        let mouth = Vec3::new(10.0, 20.0, 1.6);
        let face = Vec3::new(0.0, 1.0, 0.0);
        let p0 = new_puff(mouth, face, 0x1234_5678_9ABC, 0.5);
        assert_eq!(p0.pos, mouth);
        assert!(p0.vel.y > 0.35, "it goes out of his face");
        assert!((3_800.0..=6_200.0).contains(&p0.life_ms) && (0.30..=0.64).contains(&p0.size));
        // New: a tiny wisp that is not there yet.
        let (r0, a0) = look(&p0);
        assert!(r0 < 0.03 && a0 == 0.0);
        // A quarter of a second later: clearly there, small, in front of his mouth.
        let mut p = p0;
        for _ in 0..15 {
            p = step(p, 1.0 / 60.0);
        }
        let (r1, a1) = look(&p);
        assert!(p.pos.y > mouth.y + 0.07 && a1 > 0.3 && r1 > r0);
        // It slows down: the second second carries it much less far than the first.
        let at = |seconds: f32| {
            let mut q = p0;
            for _ in 0..(seconds * 60.0) as usize {
                q = step(q, 1.0 / 60.0);
            }
            q
        };
        let (one, two) = (at(1.0), at(2.0));
        assert!(one.pos.y - mouth.y > 2.5 * (two.pos.y - one.pos.y));
        // It rises and it grows while it thins out.
        assert!(two.pos.z > one.pos.z && one.pos.z > mouth.z - 0.05);
        assert!(look(&two).0 > look(&one).0 && look(&two).1 < look(&one).1);
        // At the end of its life it is gone, and never bigger than its size.
        let end = at(p0.life_ms / 1000.0 + 0.1);
        assert!(end.age_ms >= end.life_ms && look(&end).1 == 0.0 && look(&end).0 <= p0.size + 1e-4);
        // Never more than its strongest opacity; every puff differs from the last.
        assert!((0..300).all(|i| look(&at(i as f32 * 0.01)).1 <= 0.5));
        assert_ne!(new_puff(mouth, face, 1, 0.5), new_puff(mouth, face, 0xFFFF_FFFF_FFFF, 0.5));
        // A pause in the game (no time passes) leaves it where it is.
        assert_eq!(step(one, 0.0), one);
    }

    #[test]
    fn a_breath_spreads_around_him() {
        // Thirty puffs of one breath, three seconds later: a cloud a good metre wide and deep,
        // not one small ball in front of his mouth.
        let mouth = Vec3::new(0.0, 0.0, 1.6);
        let face = Vec3::new(0.0, 1.0, 0.0);
        // (Rolls as `smoke` makes them: an xorshift step per puff.)
        let mut rng = 0x2545_F491_4F6C_DD1Du64;
        let after: Vec<Puff> = (0..30u64)
            .map(|_| {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let mut p = new_puff(mouth, face, rng, 0.5);
                for _ in 0..180 {
                    p = step(p, 1.0 / 60.0);
                }
                p
            })
            .collect();
        let span = |f: fn(&Puff) -> f32| {
            let (lo, hi) = after.iter().map(f).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            hi - lo
        };
        assert!(span(|p| p.pos.x) > 0.6, "sideways: {} m", span(|p| p.pos.x));
        assert!(span(|p| p.pos.z) > 0.3, "up and down: {} m", span(|p| p.pos.z));
        let reach = after.iter().map(|p| p.pos.y).fold(f32::MIN, f32::max);
        let near = after.iter().map(|p| p.pos.y).fold(f32::MAX, f32::min);
        assert!(reach > 0.9 && reach < 1.6 && near > 0.3, "forward: {near}..{reach} m");
        // All of them still there, as clouds of a third of a metre and more.
        assert!(after.iter().all(|p| p.age_ms < p.life_ms && look(p).1 > 0.0 && look(p).0 > 0.2));
    }

    #[test]
    fn the_screen_effects_are_as_strong_as_the_high_and_gone_with_it() {
        let alpha = |px: u32| px >> 24;
        // Sober: nothing at all on the picture.
        assert!(screen_table(0.0, 0, 12.3).iter().all(|&px| px == 0));
        for colours in 0..4u32 {
            for &t in &[0.0f32, 3.7, 11.1, 1234.5] {
                let weak = screen_table(0.4, colours, t);
                let strong = screen_table(1.15, colours, t);
                assert_eq!(strong.len(), SCREEN_TABLE);
                let at = |r: f32| (((r * r) / SCREEN_V_MAX) * (SCREEN_TABLE - 1) as f32) as usize;
                // A haze in the middle that leaves the scene well visible; a dark frame at the
                // edges; the corners darkest; stronger with the strength; never opaque.
                let (mid, edge, corner) = (alpha(strong[at(0.0)]), alpha(strong[at(1.0)]), alpha(strong[at(1.41)]));
                assert!((8..=40).contains(&mid), "middle {mid}");
                assert!(edge > 3 * mid && corner >= edge, "edge {edge}, corner {corner}");
                assert!(strong.iter().all(|&px| alpha(px) <= 225));
                assert!(alpha(weak[at(1.0)]) < edge && alpha(weak[at(0.0)]) < mid && alpha(weak[at(0.0)]) > 0);
                // Premultiplied: no channel above the alpha.
                for &px in strong.iter().chain(weak.iter()) {
                    let a = alpha(px);
                    assert!(((px >> 16) & 0xFF) <= a && ((px >> 8) & 0xFF) <= a && (px & 0xFF) <= a);
                }
            }
        }
        // It moves: the rings run, the frame breathes, the rainbow turns.
        assert_ne!(screen_table(1.0, 1, 0.0), screen_table(1.0, 1, 0.7));
        assert_ne!(screen_colours(0, 0.0), screen_colours(0, 6.0));
        assert_eq!(screen_colours(1, 0.0), screen_colours(1, 6.0), "a fixed colour stays");
        // Rings: between the middle and the edge the light layer goes up and down several times.
        let ups = (1..200).filter(|&i| {
            let l = |j: i32| screen_layers(0.2 + j as f32 * 0.003, 5.0, 1.0).0;
            l(i) > l(i - 1) && l(i) >= l(i + 1)
        });
        assert!(ups.count() >= 1);
        // Colours: each in range, the frame dark, the light layer bright.
        for setting in 0..4u32 {
            let (light, dark) = screen_colours(setting, 9.0);
            for c in [light.0, light.1, light.2, dark.0, dark.1, dark.2] {
                assert!((0.0..=1.0).contains(&c));
            }
            assert!(light.0.max(light.1).max(light.2) > 0.9 && dark.0.max(dark.1).max(dark.2) < 0.3);
        }
        assert_eq!(hsv(0.0, 1.0, 1.0), (1.0, 0.0, 0.0));
        let (r, g, b) = hsv(120.0, 1.0, 1.0);
        assert!(r < 1e-5 && (g - 1.0).abs() < 1e-5 && b < 1e-5);
    }

    #[test]
    fn a_screen_picture_is_filled_from_the_table() {
        let (w, h) = (344usize, 144usize);
        let (ax, by) = screen_axes(w, h, 2.0, 1.0);
        assert_eq!((ax.len(), by.len()), (w, h));
        // The index grows from the middle to the edges and stays inside the table (the sway is small).
        assert!(ax[w / 2] < ax[w / 8] && ax[w / 2] < ax[w - 1 - w / 8] && by[h / 2] < by[0] && by[h / 2] < by[h - 1]);
        let top = (SCREEN_TABLE - 1) as i32;
        let (max_a, max_b) = (*ax.iter().max().unwrap(), *by.iter().max().unwrap());
        assert!(max_a + max_b <= top, "{max_a} + {max_b}");
        // No sway without strength: the same on both sides of the middle.
        let (ax0, _) = screen_axes(w, h, 2.0, 0.0);
        assert!((0..w / 2).all(|i| ax0[i] == ax0[w - 1 - i]));
        // The picture: every pixel of the used part from the table, nothing beyond it.
        let table = screen_table(1.0, 2, 2.0);
        let stride = w + 8;
        let mut buf = vec![0xDEAD_BEEFu32; stride * (h + 2)];
        fill_screen(&mut buf, stride, &ax, &by, &table);
        for y in [0usize, 17, h - 1] {
            for x in [0usize, 100, w - 1] {
                assert_eq!(buf[y * stride + x], table[((ax[x] + by[y]).max(0) as usize).min(SCREEN_TABLE - 1)]);
            }
            assert_eq!(buf[y * stride + w], 0xDEAD_BEEF, "beyond the row's used part");
        }
        assert!(buf[h * stride..].iter().all(|&px| px == 0xDEAD_BEEF));
        // The middle of the picture is the clearest, the corners the darkest.
        let alpha = |x: usize, y: usize| buf[y * stride + x] >> 24;
        assert!(alpha(w / 2, h / 2) < alpha(2, h / 2) && alpha(2, h / 2) <= alpha(1, 1) + 12);
        // Pictures the effects are drawn over: a window up to 4K; nothing tiny, nothing bigger.
        assert!(screen_picture_ok(3440, 1440) && screen_picture_ok(3840, 2160) && screen_picture_ok(1280, 720));
        assert!(!screen_picture_ok(300, 720) && !screen_picture_ok(1280, 100) && !screen_picture_ok(5120, 2160) && !screen_picture_ok(-5, -5));
        // A buffer that is too small or an empty table: no panic.
        let mut small = vec![0u32; 10];
        fill_screen(&mut small, stride, &ax, &by, &table);
        fill_screen(&mut buf, stride, &ax, &by, &[]);
    }

    #[test]
    fn the_camera_puts_a_puff_on_the_picture() {
        let v = view();
        let (w, h) = (3440.0, 1440.0);
        // Straight ahead: the middle of the picture.
        let (x, y, ppm) = project(&v, Vec3::new(0.0, 2.0, 0.0), w, h).unwrap();
        assert!((x - 1720.0).abs() < 0.01 && (y - 720.0).abs() < 0.01);
        // 42 degrees up and down: a point at the edge of the view is at the edge of the picture.
        let edge = 2.0 * (21.0f32).to_radians().tan();
        let (_, top, _) = project(&v, Vec3::new(0.0, 2.0, edge), w, h).unwrap();
        assert!(top.abs() < 0.5, "{top}");
        // Right of the camera is right on the picture, above is above; twice as far is half as big.
        let (rx, ry, _) = project(&v, Vec3::new(0.3, 2.0, 0.2), w, h).unwrap();
        assert!(rx > 1720.0 && ry < 720.0);
        let (_, _, far) = project(&v, Vec3::new(0.0, 4.0, 0.0), w, h).unwrap();
        assert!((ppm / far - 2.0).abs() < 1e-3);
        // Behind the camera or right at the lens: not drawn.
        assert!(project(&v, Vec3::new(0.0, -1.0, 0.0), w, h).is_none());
        assert!(project(&v, Vec3::new(0.0, 0.05, 0.0), w, h).is_none());
        // A camera that looks another way sees the same point elsewhere.
        let turned = CamView { right: Vec3::new(0.0, -1.0, 0.0), fwd: Vec3::new(1.0, 0.0, 0.0), ..v };
        assert!(project(&turned, Vec3::new(0.0, 2.0, 0.0), w, h).is_none(), "now it is beside the camera");
        assert!(project(&turned, Vec3::new(2.0, 0.0, 0.0), w, h).is_some());
    }

    #[test]
    fn a_disc_is_dense_in_the_middle_soft_at_the_edge_and_stays_in_its_box() {
        let (stride, w, h) = (64usize, 64, 48);
        let mut buf = vec![0u32; stride * 64];
        blend_disc(&mut buf, stride, w, h, 32.0, 24.0, 16.0, 0.5);
        let alpha_of = |buf: &[u32], x: usize, y: usize| buf[y * stride + x] >> 24;
        let mid = alpha_of(&buf, 32, 24);
        assert!((120..=128).contains(&mid), "half opaque in the middle: {mid}");
        assert!(alpha_of(&buf, 40, 24) < mid && alpha_of(&buf, 40, 24) > 0, "thinner towards the edge");
        assert!(alpha_of(&buf, 47, 24) < 8 && alpha_of(&buf, 50, 24) == 0, "nothing beyond its radius");
        // Premultiplied: no colour channel above the alpha, and it is the smoke's grey.
        for px in &buf {
            let (a, r, g, b) = (px >> 24, (px >> 16) & 0xFF, (px >> 8) & 0xFF, px & 0xFF);
            assert!(r <= a && g <= a && b <= a);
        }
        let px = buf[24 * stride + 32];
        assert!(((px >> 16) & 0xFF) > 100, "light smoke, not black");
        // Rows below the used height are never written, also for a disc that hangs over.
        blend_disc(&mut buf, stride, w, h, 32.0, 46.0, 16.0, 0.9);
        assert!(buf[48 * stride..].iter().all(|p| *p == 0));
        // Two discs on top of each other are denser than one, and never more than opaque.
        let before = alpha_of(&buf, 32, 24);
        for _ in 0..30 {
            blend_disc(&mut buf, stride, w, h, 32.0, 24.0, 16.0, 0.5);
        }
        assert!(alpha_of(&buf, 32, 24) > before && alpha_of(&buf, 32, 24) <= 255);
        // Nothing to draw: nothing drawn.
        let mut empty = vec![0u32; stride * 64];
        blend_disc(&mut empty, stride, w, h, 32.0, 24.0, 0.2, 0.9);
        blend_disc(&mut empty, stride, w, h, 32.0, 24.0, 16.0, 0.0);
        assert!(empty.iter().all(|p| *p == 0));
    }

    #[test]
    fn the_box_around_the_puffs_stays_on_the_picture() {
        let v = view();
        let mouth = Vec3::new(0.0, 1.2, 0.1);
        let mut puffs: Vec<Puff> = (0..10u64).map(|i| new_puff(mouth, Vec3::new(1.0, 0.0, 0.0), i.wrapping_mul(0x9E37_79B9_7F4A_7C15), 0.5)).collect();
        // Just born: nothing to see yet.
        assert!(layout(&puffs, &v, 3440, 1440).is_none());
        for p in puffs.iter_mut() {
            for _ in 0..40 {
                *p = step(*p, 1.0 / 60.0);
            }
        }
        let (discs, left, top, w, h) = layout(&puffs, &v, 3440, 1440).unwrap();
        assert_eq!(discs.len(), 10);
        assert!(left >= 0 && top >= 0 && left + w <= 3440 && top + h <= 1440);
        assert!(w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE);
        for (x, y, r, a) in &discs {
            assert!(*r >= 3.0 && *r <= MAX_RADIUS_PX && *a > 0.0 && *a <= 0.5);
            assert!(*x + *r >= left as f32 && *y + *r >= top as f32);
        }
        // The same puffs behind the camera: nothing.
        let behind = CamView { fwd: Vec3::new(0.0, -1.0, 0.0), ..v };
        assert!(layout(&puffs, &behind, 3440, 1440).is_none());
        // Dead puffs: nothing.
        let dead: Vec<Puff> = puffs.iter().map(|p| Puff { age_ms: p.life_ms, ..*p }).collect();
        assert!(layout(&dead, &v, 3440, 1440).is_none());
    }
}
