//! Club dancers (VISF Teleport Edition): when a scene runs in or at one of the three strip clubs,
//! 2-3 dancers of that club show up after a random 30-120 s, walk over and dance next to the scene.
//!
//! Everything here goes through **ViceHook's public plugin API** (`ViceHook.dll`, MIT, the script
//! hook Kerosene runs on): `scriptRegister` + `scriptWait` for a script fiber, `spawnPed`, and
//! natives by their 64-bit id via `nativeInit` / `nativePush64` / `nativeCall`. No game address is
//! touched from this module. Native ids are from the GTA VI NativeDB (ScriptHook VI, CC BY 4.0) as
//! shipped in the ViceHook SDK; the dance scenario hashes are the game's own scenario names as
//! listed by Kerosene (MIT, `src/animations_data.inc`). Without ViceHook the feature stays off.
//!
//! Cell encoding of the script VM (ViceHook SDK `types.h` / `nativecaller.h`): every argument is
//! one 8-byte cell; an entity reference and a vector take two cells each.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleExW, GetModuleHandleW, GetProcAddress};

use crate::math::Vec3;

// ---- natives (64-bit ids) ---------------------------------------------------------------------
const N_PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
const N_GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const N_DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const N_IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const N_SET_ENTITY_VISIBLE: u64 = 0x37B2_7ED0_E86B_4B03;
const N_SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const N_SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const N_SET_PED_KEEP_TASK: u64 = 0xF043_FD10_68E2_C789;
const N_TASK_FOLLOW_TO_OFFSET_OF_ENTITY: u64 = 0xCA84_7381_CFB5_1BD1;
const N_CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const N_TASK_START_SCENARIO_IN_PLACE_HASH: u64 = 0xEDD6_EAB0_ADB4_ABC9;
const N_DELETE_PED: u64 = 0x066C_9A3A_33F1_0EBF;
// "Clear the club" (VISF+ 1.0.4). Ids, argument lists and confidence as in the native table of
// the ViceHook build this was written against (read from ViceHook.dll's own name table):
//   SET_PED_DENSITY_MULTIPLIER_THIS_FRAME (float)            inferred-medium
//   SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME (float)   corroborated
//   IS_ENTITY_A_MISSION_ENTITY (entity) -> bool              corroborated
//   IS_PED_A_PLAYER (entity) -> bool                         corroborated
const N_SET_PED_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x20E1_0293_D13A_DD21;
const N_SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x5E3F_C767_85AA_9EBC;
const N_IS_ENTITY_A_MISSION_ENTITY: u64 = 0xB24B_442E_EC7E_6F09;
const N_IS_PED_A_PLAYER: u64 = 0x7393_4974_EDAC_B3CB;
// Scene partner hold (VISF+ 2.2.1), same table: SET_ENTITY_AS_NO_LONGER_NEEDED (address of the
// entity reference), corroborated.
const N_SET_ENTITY_AS_NO_LONGER_NEEDED: u64 = 0xE9D4_698B_B68E_2D07;
/// Natives the feature cannot work without.
const REQUIRED: [u64; 8] = [
    N_PLAYER_PED_ID,
    N_GET_ENTITY_COORDS,
    N_DOES_ENTITY_EXIST,
    N_SET_ENTITY_VISIBLE,
    N_SET_ENTITY_AS_MISSION_ENTITY,
    N_TASK_FOLLOW_TO_OFFSET_OF_ENTITY,
    N_TASK_START_SCENARIO_IN_PLACE_HASH,
    N_DELETE_PED,
];

/// Standing female dance scenarios without props (hip-hop, latin, techno, rock "sexy" sets, twerk).
pub const DANCE_SCENARIOS: [u32; 19] = [
    0xCB4A_4E11, // Stand Dance Hiphop Sexy High (Female) #1
    0x8577_605B, // Stand Dance Hiphop Sexy High (Female) #2
    0x1A94_DC17, // Stand Dance Hiphop Sexy Max (Female)
    0x332B_A4D4, // Stand Dance Hiphop Sexy Med (Female)
    0x07A0_3705, // Stand Dance Hiphop Sexy Low (Female, Male)
    0x53C3_0AFB, // Stand Dance Latin Sexy Hands in Air High (Female)
    0x1A2F_6C3C, // Stand Dance Latin Sexy High (Female, Male) #1
    0x92CC_5281, // Stand Dance Latin Sexy High (Female, Male) #2
    0xC698_A304, // Stand Dance Latin Sexy Low (Female, Male)
    0xC8C2_9E86, // Stand Dance Latin High (Female)
    0xEB18_4842, // Stand Dance Techno Sexy High (Female) #1
    0x59CD_7CA6, // Stand Dance Techno Sexy High (Female) #2
    0xD447_AFE4, // Stand Dance Techno Sexy Max (Female)
    0x84B1_1560, // Stand Dance Techno Sexy Med (Female)
    0xF953_2E23, // Stand Dance Twerk (Female)
    0x2C16_D55C, // Stand Dance Sexy Waiting Dancer (Female)
    0xD5B7_3992, // Stand Dance Rock Sexy High (Female, Male)
    0xEF04_8FFD, // Stand Dance Rock Sexy Max (Female, Male)
    0x777E_1C7E, // Stand Dance Rock Sexy Med (Female, Male)
];

/// The calm ones of `DANCE_SCENARIOS` ("low" and "med" sets, the waiting dancer): what a guest
/// dancer of a cleared club dances.
pub const SLOW_DANCE_SCENARIOS: [u32; 6] = [
    0x07A0_3705, // Stand Dance Hiphop Sexy Low
    0x332B_A4D4, // Stand Dance Hiphop Sexy Med
    0xC698_A304, // Stand Dance Latin Sexy Low
    0x84B1_1560, // Stand Dance Techno Sexy Med
    0x2C16_D55C, // Stand Dance Sexy Waiting Dancer
    0x777E_1C7E, // Stand Dance Rock Sexy Med
];

/// `(club position, dancer pool model key, name)`; the same verified models the Fappages roster books.
pub const CLUBS: [(Vec3, u64, &str); 3] = [
    (crate::fappages::CLUB_JACK_OF_HEARTS_POS, 0x4280_DAAF_AEE2_7BD2, "Jack of Hearts"),
    (crate::fappages::CLUB_DELIGHTS_POS, 0x56B0_67BC_55B5_3E42, "Delights Cabaret"),
    (crate::fappages::CLUB_NINE1NINE_POS, 0xE40E_6405_A4E8_DE3C, "NINE1NINE"),
];
/// A scene this close (2D) to a club's position counts as "at the club".
pub const CLUB_RADIUS_M: f32 = 85.0;
pub const DELAY_MIN_MS: u64 = 30_000;
pub const DELAY_MAX_MS: u64 = 120_000;
const SPAWN_RING_M: f32 = 7.5;
/// She starts dancing once she is this close to Jason...
const ARRIVE_M: f32 = 3.2;
/// ...or after this long, wherever she got to.
const WALK_TIMEOUT_MS: u64 = 25_000;
/// After the scene: dancers stay until Jason is this far away, or this long.
const LEAVE_DIST_M: f32 = 30.0;
const LINGER_MS: u64 = 90_000;
/// Where each dancer walks to, in Jason's local space (right, forward, up), about 2.2 m away.
const FOLLOW_OFFSETS: [[f32; 3]; 3] = [[2.1, 0.7, 0.0], [-2.1, 0.7, 0.0], [0.4, -2.2, 0.0]];

// ---- ViceHook API -----------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entity {
    a: u64,
    b: u64,
}

impl Entity {
    fn valid(&self) -> bool {
        self.a != 0 || self.b != 0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Vector3 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

#[derive(Clone, Copy)]
struct Api {
    script_register: unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn()),
    script_wait: unsafe extern "C" fn(u32),
    native_init: unsafe extern "C" fn(u64),
    native_push64: unsafe extern "C" fn(u64),
    native_call: unsafe extern "C" fn() -> *mut u64,
    native_exists: unsafe extern "C" fn(u64) -> i32,
    spawn_ped: unsafe extern "C" fn(u64, Vector3, f32, *mut Entity) -> i32,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Resolves ViceHook's exports; `None` when ViceHook is not loaded or lacks one of them.
fn resolve_api() -> Option<Api> {
    unsafe {
        let module = GetModuleHandleW(wide("ViceHook.dll").as_ptr());
        if module.is_null() {
            return None;
        }
        macro_rules! export {
            ($name:literal) => {
                std::mem::transmute(GetProcAddress(module, concat!($name, "\0").as_ptr())?)
            };
        }
        Some(Api {
            script_register: export!("scriptRegister"),
            script_wait: export!("scriptWait"),
            native_init: export!("nativeInit"),
            native_push64: export!("nativePush64"),
            native_call: export!("nativeCall"),
            native_exists: export!("nativeExists"),
            spawn_ped: export!("spawnPed"),
        })
    }
}

// ---- cell encoding (pure) ---------------------------------------------------------------------

fn f32_cell(v: f32) -> u64 {
    v.to_bits() as u64
}
fn i32_cell(v: i32) -> u64 {
    v as u32 as u64
}
fn bool_cell(v: bool) -> u64 {
    v as u64
}
fn entity_cells(e: Entity) -> [u64; 2] {
    [e.a, e.b]
}
fn vec_cells(v: Vec3) -> [u64; 2] {
    [v.x.to_bits() as u64 | (v.y.to_bits() as u64) << 32, v.z.to_bits() as u64]
}
fn vec_from_cells(c: [u64; 2]) -> Vec3 {
    Vec3::new(f32::from_bits(c[0] as u32), f32::from_bits((c[0] >> 32) as u32), f32::from_bits(c[1] as u32))
}

/// Calls a native from the script fiber and returns its first two result cells.
unsafe fn call(api: &Api, id: u64, cells: &[u64]) -> [u64; 2] {
    unsafe {
        (api.native_init)(id);
        for &c in cells {
            (api.native_push64)(c);
        }
        let ret = (api.native_call)();
        if ret.is_null() { [0, 0] } else { [*ret, *ret.add(1)] }
    }
}

unsafe fn player(api: &Api) -> Entity {
    let r = unsafe { call(api, N_PLAYER_PED_ID, &[]) };
    Entity { a: r[0], b: r[1] }
}
unsafe fn exists(api: &Api, e: Entity) -> bool {
    e.valid() && unsafe { call(api, N_DOES_ENTITY_EXIST, &entity_cells(e)) }[0] as u32 != 0
}
unsafe fn coords(api: &Api, e: Entity) -> Vec3 {
    let [a, b] = entity_cells(e);
    vec_from_cells(unsafe { call(api, N_GET_ENTITY_COORDS, &[a, b, bool_cell(false)]) })
}
unsafe fn has(api: &Api, id: u64) -> bool {
    unsafe { (api.native_exists)(id) != 0 }
}

// ---- planning (pure) --------------------------------------------------------------------------

fn next_rand(rng: &mut u64) -> u32 {
    *rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*rng >> 33) as u32
}

/// Pure: the club (index into `CLUBS`) a scene at `pos` belongs to.
pub fn club_at(pos: Vec3) -> Option<usize> {
    CLUBS
        .iter()
        .enumerate()
        .map(|(i, (c, _, _))| (i, pos.dist_2d(*c)))
        .filter(|&(_, d)| d <= CLUB_RADIUS_M)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Pure: `(delay until they show up in ms, number of dancers)` for a seed.
pub fn plan(seed: u64) -> (u64, u32) {
    let mut rng = seed ^ 0x9E37_79B9_7F4A_7C15;
    let delay = DELAY_MIN_MS + next_rand(&mut rng) as u64 % (DELAY_MAX_MS - DELAY_MIN_MS + 1);
    (delay, 2 + next_rand(&mut rng) % 2)
}

/// Pure: spawn points on a ring around `center`, evenly spread from a random start angle.
pub fn spawn_ring(center: Vec3, count: u32, seed: u64) -> Vec<Vec3> {
    let mut rng = seed ^ 0xD1B5_4A32_D192_ED03;
    let start = (next_rand(&mut rng) % 360) as f32;
    (0..count)
        .map(|i| {
            let a = (start + i as f32 * 360.0 / count.max(1) as f32).to_radians();
            Vec3::new(center.x + a.cos() * SPAWN_RING_M, center.y + a.sin() * SPAWN_RING_M, center.z)
        })
        .collect()
}

/// Pure: a dance scenario for a seed (callers pass a different seed per dancer and change).
pub fn pick_dance(seed: u64) -> u32 {
    let mut rng = seed ^ 0xA076_1D64_78BD_642F;
    DANCE_SCENARIOS[next_rand(&mut rng) as usize % DANCE_SCENARIOS.len()]
}

/// Pure: a calm dance scenario for a seed.
pub fn pick_slow_dance(seed: u64) -> u32 {
    let mut rng = seed ^ 0xA076_1D64_78BD_642F;
    SLOW_DANCE_SCENARIOS[next_rand(&mut rng) as usize % SLOW_DANCE_SCENARIOS.len()]
}

// ---- "Clear the club": work handed to the script fiber -------------------------------------------

/// The people the sweep of `club_clear` found: Jason's own reference (a check that both sides
/// name entities the same way) and `(reference, stands in the club itself)` per person.
type Sweep = ([u64; 2], Vec<([u64; 2], bool)>);
static SWEEP: Mutex<Option<Sweep>> = Mutex::new(None);
// A native visibility refresh must run on the script fiber. Recheck ownership there:
// the editor may have released the actor while the command was in flight.
static PAIR_VISIBLE: Mutex<Vec<(usize, u32, [u64; 2])>> = Mutex::new(Vec::new());

pub fn restore_pair_visibility(ped: usize, handle: u32, reference: [u64; 2]) {
    if !can_dance() || reference == [0, 0] { return }
    if let Ok(mut q) = PAIR_VISIBLE.lock() {
        q.retain(|(p, _, _)| *p != ped && crate::extra_girl::pairs::posed(*p));
        q.push((ped, handle, reference));
    }
}

unsafe fn pair_visibility_step(api: &Api) {
    let pending = PAIR_VISIBLE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    for (ped, handle, [a,b]) in pending {
        if crate::extra_girl::pairs::posed(ped) && crate::rva::is_ped_live(ped)
            && crate::rva::entity_handle(ped) == Some(handle) && !crate::rva::entity_is_visible(ped)
            && !crate::rva::is_on_mission() && unsafe { exists(api, Entity {a,b}) }
        {
            unsafe { call(api, N_SET_ENTITY_VISIBLE, &[a,b,bool_cell(true)]) };
            tracing::info!("intimacy[pair]: refreshed hidden actor {handle}");
        }
    }
}

/// Guest dancers to start (`true`) or stop: girls of the booking, by their entity reference.
static GUEST_CMDS: Mutex<Vec<([u64; 2], bool)>> = Mutex::new(Vec::new());
/// The fiber runs and the game has every native the dancers need.
static SCRIPT_OK: AtomicBool = AtomicBool::new(false);
static REF_MISMATCH_LOGGED: AtomicBool = AtomicBool::new(false);
static REMOVED_TOTAL: AtomicU64 = AtomicU64::new(0);

/// `club_clear`: registers the script fiber (once). `false` without ViceHook.
pub fn ensure_script_for_club() -> bool {
    ensure_script()
}

/// `smoke` ("420: High"): registers the script fiber (once). `false` without ViceHook.
pub fn ensure_script_for_high() -> bool {
    ensure_script()
}

/// `flashlight` (VISF+ 3.0.4): registers the script fiber (once). `false` without ViceHook.
pub fn ensure_script_for_light() -> bool {
    ensure_script()
}

/// DRAW_LIGHT_WITH_RANGE (position, red, green, blue, range, brightness): ViceHook native table,
/// arguments "viiiff", corroborated. A light for this frame only.
const N_DRAW_LIGHT_WITH_RANGE: u64 = 0xF206_D80B_2D26_1FB3;

/// Script fiber, every frame while the scene flashlight is on: the light at the camera.
unsafe fn light_step(api: &Api) {
    let Some((pos, rgb, range, brightness)) = crate::flashlight::light_now() else { return };
    unsafe {
        if !has(api, N_DRAW_LIGHT_WITH_RANGE) {
            crate::flashlight::unavailable();
            return;
        }
        let [p0, p1] = vec_cells(pos);
        call(
            api,
            N_DRAW_LIGHT_WITH_RANGE,
            &[p0, p1, i32_cell(i32::from(rgb[0])), i32_cell(i32::from(rgb[1])), i32_cell(i32::from(rgb[2])), f32_cell(range), f32_cell(brightness)],
        );
    }
}

/// Jason's intoxication, the game's own. Both natives are in the game program itself (their ids
/// sit in their handlers); the setter's handler reads an entity, a flag and a float.
const N_SET_PED_DRUNKNESS: u64 = 0xA4FB_052C_BF93_30AA;
const N_GET_PED_DRUNKNESS: u64 = 0xB965_4297_9048_9BBD;

/// What the fiber last told the game: who is drunk, and how much.
struct High {
    who: Entity,
    level: f32,
}

/// Script fiber: holds Jason's drunkness at what `smoke` asks for ("420: High"), and switches
/// it off again on the ped it was switched on for.
unsafe fn high_step(api: &Api, held: &mut Option<High>) {
    let want = crate::smoke::high_wanted();
    match (want, held.as_ref()) {
        (None, None) => return,
        (Some(level), Some(h)) if (h.level - level).abs() < 0.005 => return,
        _ => {}
    }
    unsafe {
        if !has(api, N_SET_PED_DRUNKNESS) {
            crate::smoke::high_unavailable();
            *held = None;
            return;
        }
        match want {
            Some(level) => {
                // The player's ped now: Jason, who smokes. A ped held before (a switch of the
                // lead) is sobered first.
                let me = player(api);
                if !exists(api, me) {
                    return;
                }
                if let Some(h) = held.take() {
                    if (h.who.a, h.who.b) != (me.a, me.b) && exists(api, h.who) {
                        let [a, b] = entity_cells(h.who);
                        call(api, N_SET_PED_DRUNKNESS, &[a, b, bool_cell(false), f32_cell(0.0)]);
                    }
                }
                let first = !HIGH_LOGGED.swap(true, Ordering::Relaxed);
                let [a, b] = entity_cells(me);
                call(api, N_SET_PED_DRUNKNESS, &[a, b, bool_cell(true), f32_cell(level)]);
                if first {
                    let back = if has(api, N_GET_PED_DRUNKNESS) {
                        Some(f32::from_bits(call(api, N_GET_PED_DRUNKNESS, &[a, b])[0] as u32))
                    } else {
                        None
                    };
                    tracing::info!("intimacy[420]: the game's drunkness set to {level:.2} for the player; the game reads back {back:?}");
                }
                *held = Some(High { who: me, level });
            }
            None => {
                if let Some(h) = held.take() {
                    if exists(api, h.who) {
                        let [a, b] = entity_cells(h.who);
                        call(api, N_SET_PED_DRUNKNESS, &[a, b, bool_cell(false), f32_cell(0.0)]);
                        tracing::info!("intimacy[420]: the game's drunkness switched off again");
                    }
                }
            }
        }
    }
}
static HIGH_LOGGED: AtomicBool = AtomicBool::new(false);

/// The game's timecycle natives (all in the game program; their handlers pass a 32-bit name hash
/// and floats on).
const N_SET_TRANSITION_TIMECYCLE_MODIFIER: u64 = 0x0B7E_27F3_006D_85F6;
const N_SET_TIMECYCLE_MODIFIER_STRENGTH: u64 = 0x3AB3_C0C8_0248_B363;
const N_SET_TRANSITION_OUT_OF_TIMECYCLE_MODIFIER: u64 = 0xDF26_AA2B_4493_8F80;
const N_GET_TIMECYCLE_MODIFIER_INDEX: u64 = 0x6C1D_4C2C_58FA_C6BD;
/// The effect comes in over this many seconds and goes over that many.
const WEED_FX_IN_S: f32 = 3.0;
const WEED_FX_OUT_S: f32 = 5.0;

/// Pure: the case-sensitive Jenkins hash (`math::joaat32` is the lower-case one).
fn joaat_cs(s: &str) -> u32 {
    let mut h = 0u32;
    for b in s.bytes() {
        h = h.wrapping_add(b as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// What the fiber did with the game's weed effect.
#[derive(Default)]
struct WeedFx {
    /// The modifier's hash and index, once found (`Some(None)`: looked for, not there).
    found: Option<Option<(u32, i32)>>,
    /// The strength it was set to (`None` = off), and when it was switched on.
    shown: Option<f32>,
    since_ms: u64,
}

/// Script fiber: shows the game's own weed effect ("420", with "420: High" on) as strong as the
/// high is, and fades it out when he is sober. A timecycle modifier another script put on (a
/// mission) is never replaced.
unsafe fn weed_fx_step(api: &Api, fx: &mut WeedFx) {
    let want = crate::smoke::weed_fx_wanted();
    if want.is_none() && fx.shown.is_none() {
        return;
    }
    unsafe {
        let found = *fx.found.get_or_insert_with(|| {
            let name = crate::smoke::WEED_FX_NAME;
            let hit = [crate::math::joaat32(name), joaat_cs(name)]
                .into_iter()
                .find_map(|h| crate::rva::timecycle_modifier_index(h).map(|i| (h, i)));
            match hit {
                Some((h, i)) => tracing::info!("intimacy[420]: the game's weed effect '{name}' is timecycle modifier #{i} (hash {h:#010x})"),
                None => tracing::warn!("intimacy[420]: the game's weed effect '{name}' was not found in this build - no screen effect"),
            }
            hit
        });
        let Some((hash, index)) = found else { return };
        if !has(api, N_SET_TRANSITION_TIMECYCLE_MODIFIER) {
            return;
        }
        let now = crate::now_ms();
        match (want, fx.shown) {
            (Some(s), None) => {
                // Not over a modifier of somebody else's.
                let current = call(api, N_GET_TIMECYCLE_MODIFIER_INDEX, &[])[0] as u32 as i32;
                if current >= 0 && current != index {
                    if !WEED_FX_BUSY_LOGGED.swap(true, Ordering::Relaxed) {
                        tracing::info!("intimacy[420]: timecycle modifier #{current} is on (a mission?) - the weed effect waits");
                    }
                    return;
                }
                call(api, N_SET_TRANSITION_TIMECYCLE_MODIFIER, &[hash as u64, f32_cell(WEED_FX_IN_S)]);
                fx.shown = Some(-1.0);
                fx.since_ms = now;
                tracing::info!("intimacy[420]: the game's weed effect comes in (strength {s:.2})");
            }
            (Some(s), Some(shown)) if (s - shown).abs() > 0.01 => {
                // The strength follows the high once the transition is through.
                if now.saturating_sub(fx.since_ms) >= (WEED_FX_IN_S * 1000.0) as u64 {
                    call(api, N_SET_TIMECYCLE_MODIFIER_STRENGTH, &[f32_cell(s)]);
                    fx.shown = Some(s);
                }
            }
            (None, Some(_)) => {
                call(api, N_SET_TRANSITION_OUT_OF_TIMECYCLE_MODIFIER, &[f32_cell(WEED_FX_OUT_S)]);
                fx.shown = None;
                tracing::info!("intimacy[420]: the game's weed effect fades out");
            }
            _ => {}
        }
    }
}
static WEED_FX_BUSY_LOGGED: AtomicBool = AtomicBool::new(false);

/// Can a guest dance (the fiber runs and the natives are there)?
pub fn can_dance() -> bool {
    SCRIPT_OK.load(Ordering::Acquire)
}

/// `club_clear`'s sweep: the people to remove. A sweep that was not worked off is replaced.
pub fn submit_sweep(player_ref: [u64; 2], people: Vec<([u64; 2], bool)>) {
    if let Ok(mut s) = SWEEP.lock() {
        *s = Some((player_ref, people));
    }
}

/// `extra_girl`: a girl of the booking starts or stops dancing at her place.
pub fn guest_dance(ped_ref: [u64; 2], on: bool) {
    if let Ok(mut q) = GUEST_CMDS.lock() {
        q.retain(|(r, _)| *r != ped_ref);
        q.push((ped_ref, on));
    }
}

/// The club session ended: nothing more to remove. (Guests that still dance are stopped by
/// `extra_girl` one by one.)
pub fn drop_club_work() {
    if let Ok(mut s) = SWEEP.lock() {
        *s = None;
    }
    tracing::info!("intimacy[club]: {} people removed in this session", REMOVED_TOTAL.swap(0, Ordering::Relaxed));
}

/// Pure: may the fiber delete a person the sweep found? Never a player; in the club itself
/// everybody else; around it only people no script owns (`mission` unknown = owned).
pub fn may_remove(is_player: bool, inner: bool, mission: Option<bool>) -> bool {
    !is_player && (inner || mission == Some(false))
}

// ---- scene partner hold (VISF+ 2.2.1) ------------------------------------------------------------
//
// A stranger from the street is an ambient ped: the game's population may take him away at any
// time, also mid-scene, and not every way it does that passes `CanPedBeDeleted` or
// `CEntity::QueueDestroy` (the mod's guards there saw nothing when it happened). For the scene the
// fiber makes him a script's own ped - the game never takes those away - and gives him back to
// the street (no longer needed) when the scene is over. A ped another script owns already (a
// booked girl, a mission ped) is left exactly as it is.

/// Scene partners to hold (`Some(reference)`) or to let go (`None`), by their `CPed*`.
static HOLD_CMDS: Mutex<Vec<(usize, Option<[u64; 2]>)>> = Mutex::new(Vec::new());
/// The `CPed*`s the fiber holds right now (made the script's own), for the log.
static HELD_PEDS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static HOLD_UNAVAILABLE_LOGGED: AtomicBool = AtomicBool::new(false);

/// What the fiber does with a scene partner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldPlan {
    /// Make him the script's own for the scene, and give him back afterwards.
    Take,
    /// Already some script's own (or a player): nothing to do, nothing to give back.
    Leave,
}

/// Pure: a player or a ped a script owns is left alone; an ambient ped is taken. If the game
/// cannot say whether a script owns him (`None`), he is left alone too.
pub fn hold_plan(is_player: bool, mission: Option<bool>) -> HoldPlan {
    if !is_player && mission == Some(false) { HoldPlan::Take } else { HoldPlan::Leave }
}

/// Frame thread, when a scene's actors are about to be locked: registers the script fiber (once)
/// so it can hold the partner. `false` without ViceHook.
pub fn ensure_script_for_hold() -> bool {
    let ok = ensure_script();
    if !ok && !HOLD_UNAVAILABLE_LOGGED.swap(true, Ordering::Relaxed) {
        tracing::info!("intimacy[hold]: ViceHook not there - a stranger as scene partner is not held for the game");
    }
    ok
}

/// Script thread (natives lock held): a scene starts with `ped` as a partner. `false` when the
/// fiber is not registered (no ViceHook: then only the mod's own despawn guards protect him).
pub fn hold_scene_ped(ped: usize, ped_ref: [u64; 2]) -> bool {
    if ped == 0 || ped_ref == [0, 0] || API.lock().map(|a| a.is_none()).unwrap_or(true) {
        return false;
    }
    if let Ok(mut q) = HOLD_CMDS.lock() {
        q.push((ped, Some(ped_ref)));
    }
    true
}

/// The scene let `ped` go: the fiber gives him back to the street if it took him.
pub fn release_scene_ped(ped: usize) {
    if ped == 0 || API.lock().map(|a| a.is_none()).unwrap_or(true) {
        return;
    }
    if let Ok(mut q) = HOLD_CMDS.lock() {
        q.push((ped, None));
    }
}

/// Does the fiber hold `ped` right now (for the log)?
pub fn holds(ped: usize) -> bool {
    ped != 0 && HELD_PEDS.lock().is_ok_and(|h| h.contains(&ped))
}

/// One partner the fiber looks after: his `CPed*`, his reference, and whether it took him.
struct Held {
    ped: usize,
    r: Entity,
    ours: bool,
}

/// Script fiber: works off the hold commands, in the order they came.
unsafe fn hold_step(api: &Api, held: &mut Vec<Held>) {
    let cmds: Vec<(usize, Option<[u64; 2]>)> = HOLD_CMDS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    if cmds.is_empty() {
        return;
    }
    for (ped, cmd) in cmds {
        match cmd {
            Some(r) => {
                if held.iter().any(|h| h.ped == ped) {
                    continue;
                }
                let e = Entity { a: r[0], b: r[1] };
                if !unsafe { exists(api, e) } {
                    continue;
                }
                let cells = entity_cells(e);
                let is_player = unsafe { has(api, N_IS_PED_A_PLAYER) && call(api, N_IS_PED_A_PLAYER, &cells)[0] as u32 != 0 };
                let mission = unsafe { has(api, N_IS_ENTITY_A_MISSION_ENTITY) }
                    .then(|| unsafe { call(api, N_IS_ENTITY_A_MISSION_ENTITY, &cells) }[0] as u32 != 0);
                match hold_plan(is_player, mission) {
                    HoldPlan::Take => {
                        let [a, b] = cells;
                        unsafe { call(api, N_SET_ENTITY_AS_MISSION_ENTITY, &[a, b, bool_cell(true), bool_cell(true)]) };
                        let now_owned = unsafe { call(api, N_IS_ENTITY_A_MISSION_ENTITY, &cells) }[0] as u32 != 0;
                        tracing::info!("intimacy[hold]: scene partner ped={ped:#x} held for the scene (the game keeps him: {now_owned})");
                        held.push(Held { ped, r: e, ours: true });
                    }
                    HoldPlan::Leave => {
                        if !is_player {
                            tracing::info!("intimacy[hold]: scene partner ped={ped:#x} already belongs to a script (owned: {mission:?}) - left as is");
                        }
                        held.push(Held { ped, r: e, ours: false });
                    }
                }
            }
            None => {
                let Some(i) = held.iter().position(|h| h.ped == ped) else { continue };
                let h = held.swap_remove(i);
                if h.ours && unsafe { exists(api, h.r) } && unsafe { has(api, N_SET_ENTITY_AS_NO_LONGER_NEEDED) } {
                    // Takes the address of the reference (and may clear it).
                    let mut reference = h.r;
                    unsafe { call(api, N_SET_ENTITY_AS_NO_LONGER_NEEDED, &[&mut reference as *mut Entity as u64]) };
                    tracing::info!("intimacy[hold]: scene partner ped={ped:#x} given back to the street");
                }
            }
        }
    }
    // A partner the game no longer has is forgotten.
    held.retain(|h| unsafe { exists(api, h.r) });
    if let Ok(mut m) = HELD_PEDS.lock() {
        *m = held.iter().filter(|h| h.ours).map(|h| h.ped).collect();
    }
}

// ---- state shared with the frame thread ---------------------------------------------------------

static ENABLED: AtomicBool = AtomicBool::new(true);
static SCENE_ON: AtomicBool = AtomicBool::new(false);
/// `crate::now_ms()` at which the dancers show up (0 = nothing scheduled).
static SPAWN_AT_MS: AtomicU64 = AtomicU64::new(0);
static WANT_COUNT: AtomicU32 = AtomicU32::new(0);
static POOL_KEY: AtomicU64 = AtomicU64::new(0);
static SEED: AtomicU64 = AtomicU64::new(0);
/// `crate::now_ms()` when the last scene ended.
static SCENE_END_MS: AtomicU64 = AtomicU64::new(0);
static API: Mutex<Option<Api>> = Mutex::new(None);
static LOGGED_MISSING: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        SPAWN_AT_MS.store(0, Ordering::Relaxed);
    }
}

/// Resolves ViceHook and registers the script fiber once. `false` = feature unavailable.
fn ensure_script() -> bool {
    let Ok(mut slot) = API.lock() else { return false };
    if slot.is_some() {
        return true;
    }
    let Some(api) = resolve_api() else {
        if !LOGGED_MISSING.swap(true, Ordering::Relaxed) {
            tracing::info!("intimacy[dancers]: ViceHook.dll not loaded (or too old) - club dancers stay off");
        }
        return false;
    };
    let mut module: *mut c_void = std::ptr::null_mut();
    // 4 = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, 2 = ..._UNCHANGED_REFCOUNT: this DLL's own handle.
    unsafe { GetModuleHandleExW(4 | 2, script_main as *const () as *const u16, &mut module) };
    // Stored before registering: the fiber reads it when ViceHook first runs it.
    *slot = Some(api);
    drop(slot);
    unsafe { (api.script_register)(module, script_main) };
    tracing::info!("intimacy[dancers]: script registered with ViceHook (module {module:p})");
    true
}

/// Frame thread: a scene started at `anchor`.
pub fn on_scene_start(anchor: Vec3, now_ms: u64) {
    SCENE_ON.store(true, Ordering::Release);
    SPAWN_AT_MS.store(0, Ordering::Relaxed);
    if !enabled() {
        return;
    }
    let Some(club) = club_at(anchor) else { return };
    if !ensure_script() {
        return;
    }
    let seed = now_ms ^ (anchor.x.to_bits() as u64) << 20 ^ anchor.y.to_bits() as u64;
    let (delay, count) = plan(seed);
    SEED.store(seed, Ordering::Relaxed);
    POOL_KEY.store(CLUBS[club].1, Ordering::Relaxed);
    WANT_COUNT.store(count, Ordering::Relaxed);
    SPAWN_AT_MS.store(now_ms + delay, Ordering::Release);
    tracing::info!(
        "intimacy[dancers]: scene at {} - {count} dancers in {:.0} s",
        CLUBS[club].2,
        delay as f32 / 1000.0
    );
}

/// Frame thread: the scene ended.
pub fn on_scene_stop(now_ms: u64) {
    if SCENE_ON.swap(false, Ordering::AcqRel) {
        SCENE_END_MS.store(now_ms, Ordering::Relaxed);
    }
    SPAWN_AT_MS.store(0, Ordering::Relaxed);
}

// ---- script fiber (game script thread, driven by ViceHook) ------------------------------------

struct Dancer {
    ped: Entity,
    spawned_ms: u64,
    dancing: bool,
    next_dance_ms: u64,
    seed: u64,
    /// A girl of the booking who dances at her place (calm dances; never deleted here).
    guest: bool,
}

unsafe fn start_dance(api: &Api, d: &mut Dancer, now_ms: u64) {
    d.seed = d.seed.wrapping_mul(0x2545_F491_4F6C_DD1D).wrapping_add(now_ms | 1);
    let hash = if d.guest { pick_slow_dance(d.seed) } else { pick_dance(d.seed) };
    let [a, b] = entity_cells(d.ped);
    unsafe {
        if has(api, N_CLEAR_PED_TASKS) {
            call(api, N_CLEAR_PED_TASKS, &[a, b, bool_cell(true), bool_cell(false)]);
        }
        // (ped, scenario, -1, play the enter animation, 0, -1.0, false): as Kerosene plays scenarios.
        call(
            api,
            N_TASK_START_SCENARIO_IN_PLACE_HASH,
            &[a, b, hash as u64, i32_cell(-1), bool_cell(true), 0, f32_cell(-1.0), bool_cell(false)],
        );
    }
    d.dancing = true;
    // A different dance every 35-65 s.
    d.next_dance_ms = now_ms + 35_000 + (d.seed >> 40) % 30_000;
}

unsafe fn delete(api: &Api, ped: Entity) {
    let [a, b] = entity_cells(ped);
    let mut reference = ped;
    unsafe {
        call(api, N_SET_ENTITY_AS_MISSION_ENTITY, &[a, b, bool_cell(true), bool_cell(true)]);
        // DELETE_PED takes the address of the reference and clears it.
        call(api, N_DELETE_PED, &[&mut reference as *mut Entity as u64]);
    }
}

struct GuestSpawn {
    id: u64,
    model: u64,
    pos: Vec3,
    yaw_deg: f32,
    visible: bool,
    started: bool,
    cancelled: bool,
    result: Option<Result<Entity, &'static str>>,
}
static GUEST_SPAWNS: Mutex<Vec<GuestSpawn>> = Mutex::new(Vec::new());
static NEXT_SPAWN_ID: AtomicU64 = AtomicU64::new(1);

/// One request owned by the booking. Cancellation leaves native cleanup to the fiber.
pub(crate) struct GuestSpawnTicket(u64);

impl GuestSpawnTicket {
    pub fn submit(model: u64, pos: Vec3, yaw: f32) -> Option<Self> {
        Self::submit_with_visibility(model, pos, yaw, true)
    }

    pub fn submit_with_visibility(model: u64, pos: Vec3, yaw: f32, visible: bool) -> Option<Self> {
        if !ensure_script() { return None }
        let id = NEXT_SPAWN_ID.fetch_add(1, Ordering::Relaxed);
        GUEST_SPAWNS.lock().ok()?.push(GuestSpawn {
            id, model, pos, yaw_deg: yaw.to_degrees(), visible, started: false, cancelled: false, result: None,
        });
        Some(Self(id))
    }

    fn poll(&self) -> Option<Result<[u64; 2], &'static str>> {
        GUEST_SPAWNS.lock().ok()?.iter().find(|job| job.id == self.0)?.result
            .map(|result| result.map(entity_cells))
    }

    /// Called by the booking pump on the script thread with the natives lock held.
    /// Match the exact script reference so an existing ped of the same model cannot be adopted.
    pub unsafe fn resolve_ped_locked(&self, model: u64) -> Option<Result<(usize, u32), &'static str>> {
        let reference = match self.poll()? {
            Ok(reference) => reference,
            Err(reason) => return Some(Err(reason)),
        };
        let mut spawned = None;
        crate::rva::for_each_live_ped(crate::rva::local_player_ped().unwrap_or(0), |ped, _, _| {
            if spawned.is_none() && crate::rva::is_ped_model(ped, model)
                && unsafe { crate::rva::entity_to_ref16_locked(ped) }.is_some_and(|candidate| candidate.0 == reference)
            {
                spawned = crate::rva::entity_handle(ped).map(|handle| (ped, handle));
            }
        });
        spawned.map(Ok)
    }

    pub fn claim(self) {
        if let Ok(mut jobs) = GUEST_SPAWNS.lock() { jobs.retain(|job| job.id != self.0); }
    }
}

impl Drop for GuestSpawnTicket {
    fn drop(&mut self) {
        if let Ok(mut jobs) = GUEST_SPAWNS.lock() {
            if let Some(job) = jobs.iter_mut().find(|job| job.id == self.0) {
                job.cancelled = true;
            }
        }
    }
}

unsafe fn guest_spawn_step(api: &Api) {
    let (next, discard) = {
        let Ok(mut jobs) = GUEST_SPAWNS.lock() else { return };
        let discard: Vec<_> = jobs.extract_if(.., |job| job.cancelled)
            .filter_map(|job| job.result.and_then(Result::ok)).collect();
        let next = jobs.iter_mut().find(|job| !job.started).map(|job| {
            job.started = true;
            (job.id, job.model, job.pos, job.yaw_deg, job.visible)
        });
        (next, discard)
    };
    for ped in discard {
        if unsafe { exists(api, ped) } { unsafe { delete(api, ped) }; }
    }
    let Some((id, model, pos, yaw_deg, visible)) = next else { return };
    let result = if !unsafe { has(api, N_DOES_ENTITY_EXIST) && has(api, N_SET_ENTITY_VISIBLE)
        && has(api, N_SET_ENTITY_AS_MISSION_ENTITY) && has(api, N_DELETE_PED) }
    {
        Err("ViceHook is missing a required native")
    } else {
        let mut ped = Entity::default();
        tracing::info!("intimacy[spawn]: request {id} async create model={model:#018x}");
        // spawnPed yields via scriptWait. No VISF lock may be held across this call.
        let ok = unsafe { (api.spawn_ped)(model, Vector3 { x: pos.x, y: pos.y, z: pos.z, w: 0.0 }, yaw_deg, &mut ped) };
        if ok != 0 && unsafe { exists(api, ped) } {
            let [a, b] = entity_cells(ped);
            unsafe {
                call(api, N_SET_ENTITY_AS_MISSION_ENTITY, &[a, b, bool_cell(true), bool_cell(true)]);
                call(api, N_SET_ENTITY_VISIBLE, &[a, b, bool_cell(visible)]);
            }
            tracing::info!("intimacy[spawn]: request {id} async create returned");
            Ok(ped)
        } else {
            if unsafe { exists(api, ped) } { unsafe { delete(api, ped) }; }
            Err("ViceHook could not create the guest")
        }
    };
    if let Ok(mut jobs) = GUEST_SPAWNS.lock() {
        if let Some(job) = jobs.iter_mut().find(|job| job.id == id) {
            job.result = Some(result);
        }
    }
}

unsafe fn spawn_group(api: &Api, dancers: &mut Vec<Dancer>) {
    let me = unsafe { player(api) };
    if !unsafe { exists(api, me) } {
        return;
    }
    let center = unsafe { coords(api, me) };
    let (key, count, seed) = (POOL_KEY.load(Ordering::Relaxed), WANT_COUNT.load(Ordering::Relaxed).min(3), SEED.load(Ordering::Relaxed));
    let [ma, mb] = entity_cells(me);
    for (i, pos) in spawn_ring(center, count, seed).into_iter().enumerate() {
        let mut ped = Entity::default();
        // spawnPed waits a few frames itself (it calls scriptWait) and logs to ViceHook.log on failure.
        let ok = unsafe { (api.spawn_ped)(key, Vector3 { x: pos.x, y: pos.y, z: pos.z, w: 0.0 }, 0.0, &mut ped) };
        if ok == 0 || !ped.valid() {
            tracing::warn!("intimacy[dancers]: ViceHook could not spawn dancer {i} (model {key:#018x}); see ViceHook.log");
            continue;
        }
        let [a, b] = entity_cells(ped);
        let off = FOLLOW_OFFSETS[i % FOLLOW_OFFSETS.len()];
        let [o0, o1] = vec_cells(Vec3::new(off[0], off[1], off[2]));
        unsafe {
            // The game's async create leaves new peds invisible until a script shows them.
            call(api, N_SET_ENTITY_VISIBLE, &[a, b, bool_cell(true)]);
            call(api, N_SET_ENTITY_AS_MISSION_ENTITY, &[a, b, bool_cell(true), bool_cell(true)]);
            if has(api, N_SET_BLOCKING_OF_NON_TEMPORARY_EVENTS) {
                call(api, N_SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[a, b, bool_cell(true)]);
            }
            if has(api, N_SET_PED_KEEP_TASK) {
                call(api, N_SET_PED_KEEP_TASK, &[a, b, bool_cell(true)]);
            }
            // Walk to a spot next to Jason (ped, leader, offset, pace, -1, 0.75, true, false x4): as
            // Kerosene's bodyguards follow.
            call(
                api,
                N_TASK_FOLLOW_TO_OFFSET_OF_ENTITY,
                &[a, b, ma, mb, o0, o1, f32_cell(1.0), i32_cell(-1), f32_cell(0.75), 1, 0, 0, 0, 0],
            );
        }
        dancers.push(Dancer { ped, spawned_ms: crate::now_ms(), dancing: false, next_dance_ms: 0, seed: seed.wrapping_add(i as u64 * 7919), guest: false });
    }
    if !dancers.is_empty() {
        tracing::info!("intimacy[dancers]: {} dancer(s) spawned, walking over", dancers.len());
        crate::undress::request_toast("CLUB", &format!("{} dancers are coming over to watch.", dancers.len()), 4.0);
    }
}

unsafe fn step(api: &Api, dancers: &mut Vec<Dancer>) {
    let now = crate::now_ms();
    let scene = SCENE_ON.load(Ordering::Acquire) && enabled();
    let due = SPAWN_AT_MS.load(Ordering::Acquire);
    if scene && due != 0 && now >= due {
        SPAWN_AT_MS.store(0, Ordering::Release);
        if dancers.is_empty() {
            unsafe { spawn_group(api, dancers) };
        }
    }
    if dancers.is_empty() {
        return;
    }
    let me = unsafe { player(api) };
    let my_pos = if unsafe { exists(api, me) } { Some(unsafe { coords(api, me) }) } else { None };
    let dead_native = unsafe { has(api, N_IS_PED_DEAD_OR_DYING) };
    let ended_for = now.saturating_sub(SCENE_END_MS.load(Ordering::Relaxed));
    let mut i = 0;
    while i < dancers.len() {
        let ped = dancers[i].ped;
        let [a, b] = entity_cells(ped);
        if !unsafe { exists(api, ped) } {
            dancers.swap_remove(i);
            continue;
        }
        let dead = dead_native && unsafe { call(api, N_IS_PED_DEAD_OR_DYING, &[a, b, bool_cell(true)]) }[0] as u32 != 0;
        let dist = my_pos.map(|p| p.dist_2d(unsafe { coords(api, ped) }));
        // After the scene (or with the feature switched off): they stay until Jason walks away.
        let leave = !scene && (!enabled() || ended_for >= LINGER_MS || dist.is_none_or(|d| d >= LEAVE_DIST_M));
        if dead || leave {
            if !dead {
                unsafe { delete(api, ped) };
            }
            dancers.swap_remove(i);
            continue;
        }
        let d = &mut dancers[i];
        if !d.dancing {
            if dist.is_some_and(|x| x <= ARRIVE_M) || now.saturating_sub(d.spawned_ms) >= WALK_TIMEOUT_MS {
                unsafe { start_dance(api, d, now) };
            }
        } else if now >= d.next_dance_ms {
            unsafe { start_dance(api, d, now) };
        }
        i += 1;
    }
}

/// "Clear the club", every script tick while a session runs: no new passers-by, and the people
/// the sweep found are deleted.
unsafe fn club_step(api: &Api) {
    if !crate::club_clear::active() {
        return;
    }
    // Only around the club: once Jason leaves with her, the world outside is as it always is.
    let me_now = unsafe { player(api) };
    if !unsafe { exists(api, me_now) }
        || unsafe { coords(api, me_now) }.dist_2d(crate::club_clear::center()) > crate::club_clear::SWEEP_PLAYER_RANGE_M
    {
        return;
    }
    unsafe {
        if has(api, N_SET_PED_DENSITY_MULTIPLIER_THIS_FRAME) {
            call(api, N_SET_PED_DENSITY_MULTIPLIER_THIS_FRAME, &[f32_cell(0.0)]);
        }
        if has(api, N_SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME) {
            call(api, N_SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME, &[f32_cell(0.0)]);
        }
    }
    let Some((player_ref, people)) = SWEEP.lock().ok().and_then(|mut s| s.take()) else { return };
    // Both sides must name entities the same way: Jason's reference from the sweep has to be
    // the one the game's own PLAYER_PED_ID gives. If not, nobody is deleted.
    let me = unsafe { player(api) };
    if entity_cells(me) != player_ref {
        if !REF_MISMATCH_LOGGED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "intimacy[club]: entity references differ (sweep {:#x}:{:#x}, game {:#x}:{:#x}) - nobody is removed",
                player_ref[0],
                player_ref[1],
                me.a,
                me.b
            );
        }
        return;
    }
    let (has_player, has_mission) = unsafe { (has(api, N_IS_PED_A_PLAYER), has(api, N_IS_ENTITY_A_MISSION_ENTITY)) };
    let mut removed = 0u64;
    for (r, inner) in people {
        let ped = Entity { a: r[0], b: r[1] };
        if ped == me || !unsafe { exists(api, ped) } {
            continue;
        }
        let cells = entity_cells(ped);
        let is_player = has_player && unsafe { call(api, N_IS_PED_A_PLAYER, &cells) }[0] as u32 != 0;
        let mission = has_mission.then(|| unsafe { call(api, N_IS_ENTITY_A_MISSION_ENTITY, &cells) }[0] as u32 != 0);
        if may_remove(is_player, inner, mission) {
            unsafe { delete(api, ped) };
            removed += 1;
        }
    }
    if removed > 0 {
        let total = REMOVED_TOTAL.fetch_add(removed, Ordering::Relaxed) + removed;
        if total == removed || total % 25 < removed {
            tracing::info!("intimacy[club]: {removed} people removed ({total} so far)");
        }
    }
}

/// Guest dancers (girls of the booking): start, change the dance now and then, stop.
unsafe fn guest_step(api: &Api, guests: &mut Vec<Dancer>) {
    let now = crate::now_ms();
    let cmds: Vec<([u64; 2], bool)> = GUEST_CMDS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    for (r, on) in cmds {
        let ped = Entity { a: r[0], b: r[1] };
        guests.retain(|d| d.ped != ped);
        if !unsafe { exists(api, ped) } {
            continue;
        }
        if on {
            let mut d = Dancer { ped, spawned_ms: now, dancing: false, next_dance_ms: 0, seed: r[0] ^ now.rotate_left(17), guest: true };
            unsafe { start_dance(api, &mut d, now) };
            guests.push(d);
        }
        // "Stop": she is only taken off the list; `extra_girl` ends her dance itself (it clears
        // her tasks at once, before she joins Jason's group again).
    }
    let mut i = 0;
    while i < guests.len() {
        if !unsafe { exists(api, guests[i].ped) } {
            guests.swap_remove(i);
            continue;
        }
        if now >= guests[i].next_dance_ms {
            unsafe { start_dance(api, &mut guests[i], now) };
        }
        i += 1;
    }
}

/// ViceHook script main: runs as a fiber on the game's script thread and never returns.
unsafe extern "C" fn script_main() {
    // ViceHook itself runs this, so its exports resolve; `API` was stored before registering.
    let Some(api) = API.lock().ok().and_then(|a| *a).or_else(resolve_api) else { return };
    let ok = REQUIRED.iter().all(|&id| unsafe { has(&api, id) });
    if !ok {
        tracing::warn!("intimacy[dancers]: this game build lacks a native the dancers need - feature off");
    }
    SCRIPT_OK.store(ok, Ordering::Release);
    let mut dancers: Vec<Dancer> = Vec::new();
    let mut guests: Vec<Dancer> = Vec::new();
    let mut high: Option<High> = None;
    let mut weed_fx = WeedFx::default();
    let mut held: Vec<Held> = Vec::new();
    let mut last_step_ms = 0u64;
    loop {
        unsafe { guest_spawn_step(&api) };
        // "420: High" needs none of the dancers' natives.
        unsafe { high_step(&api, &mut high) };
        // The flashlight is a light of one frame: drawn on every tick while it is on.
        unsafe { light_step(&api) };
        unsafe { weed_fx_step(&api, &mut weed_fx) };
        // The scene partner hold needs its own natives only (`hold_step` asks for each).
        if unsafe { has(&api, N_SET_ENTITY_AS_MISSION_ENTITY) && has(&api, N_DOES_ENTITY_EXIST) } {
            unsafe { hold_step(&api, &mut held) };
        }
        if ok {
            // The club dancers and the guests are looked after four times a second; a cleared
            // club needs every script tick (the density natives hold for one frame only).
            let now = crate::now_ms();
            if now.saturating_sub(last_step_ms) >= 250 {
                last_step_ms = now;
                unsafe {
                    step(&api, &mut dancers);
                    guest_step(&api, &mut guests);
                    pair_visibility_step(&api);
                }
            }
            unsafe { club_step(&api) };
        }
        unsafe { (api.script_wait)(if crate::club_clear::active() || crate::flashlight::is_on() { 0 } else { 250 }) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_stranger_nobody_owns_is_held_for_the_scene() {
        // A stranger from the street: taken for the scene (and given back afterwards).
        assert_eq!(hold_plan(false, Some(false)), HoldPlan::Take);
        // A booked girl or a mission ped belongs to a script already: left as is.
        assert_eq!(hold_plan(false, Some(true)), HoldPlan::Leave);
        // A player is never touched; nor is a ped whose owner the game cannot tell.
        assert_eq!(hold_plan(true, Some(false)), HoldPlan::Leave);
        assert_eq!(hold_plan(false, None), HoldPlan::Leave);
        // Without the fiber nothing is queued.
        assert!(!hold_scene_ped(0x1234, [1, 2]));
        assert!(!hold_scene_ped(0, [1, 2]));
        assert!(!holds(0x1234));
    }

    #[test]
    fn a_cleared_club_keeps_players_and_script_people_outside_it() {
        // In the club itself everybody goes, whoever owns them.
        assert!(may_remove(false, true, Some(true)) && may_remove(false, true, Some(false)) && may_remove(false, true, None));
        // Around it: passers-by only; people a script owns stay, and so do people whose owner
        // cannot be told.
        assert!(may_remove(false, false, Some(false)));
        assert!(!may_remove(false, false, Some(true)) && !may_remove(false, false, None));
        // Never a player.
        assert!(!may_remove(true, true, Some(false)) && !may_remove(true, false, Some(false)));
        // The calm dances are a part of the dance list, and a guest gets one of them.
        for h in SLOW_DANCE_SCENARIOS {
            assert!(DANCE_SCENARIOS.contains(&h), "{h:#010x}");
        }
        let mut seen = std::collections::HashSet::new();
        for seed in 0..500u64 {
            let h = pick_slow_dance(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            assert!(SLOW_DANCE_SCENARIOS.contains(&h));
            seen.insert(h);
        }
        assert_eq!(seen.len(), SLOW_DANCE_SCENARIOS.len(), "every calm dance comes up");
        // Work for the fiber: the newest sweep replaces an older one; a guest's last command counts.
        submit_sweep([1, 2], vec![([3, 4], true)]);
        submit_sweep([1, 2], vec![([5, 6], false), ([7, 8], true)]);
        assert_eq!(SWEEP.lock().unwrap().as_ref().map(|s| s.1.len()), Some(2));
        drop_club_work();
        assert!(SWEEP.lock().unwrap().is_none());
        guest_dance([9, 9], true);
        guest_dance([9, 9], false);
        assert_eq!(*GUEST_CMDS.lock().unwrap(), vec![([9, 9], false)]);
        GUEST_CMDS.lock().unwrap().clear();
        assert!(!can_dance(), "no script fiber in a test");
    }

    #[test]
    fn cells_match_the_script_vm_layout() {
        assert_eq!(std::mem::size_of::<Entity>(), 16);
        assert_eq!(std::mem::size_of::<Vector3>(), 16);
        assert_eq!(f32_cell(1.0), 0x3F80_0000);
        assert_eq!(f32_cell(-1.0), 0xBF80_0000);
        assert_eq!(i32_cell(-1), 0xFFFF_FFFF, "ints are 4 bytes in a zeroed cell");
        assert_eq!((bool_cell(true), bool_cell(false)), (1, 0));
        assert_eq!(entity_cells(Entity { a: 7, b: 9 }), [7, 9]);
        // x and y share the first cell, z is the low half of the second.
        let v = Vec3::new(1.0, -2.5, 30.25);
        let c = vec_cells(v);
        assert_eq!(c[0] as u32, 1.0f32.to_bits());
        assert_eq!((c[0] >> 32) as u32, (-2.5f32).to_bits());
        assert_eq!(c[1], 30.25f32.to_bits() as u64);
        assert_eq!(vec_from_cells(c), v);
        // Same bytes as the SDK's 16-byte Vector3 {x, y, z, _w}.
        let raw: [u64; 2] = unsafe { std::mem::transmute(Vector3 { x: 1.0, y: -2.5, z: 30.25, w: 0.0 }) };
        assert_eq!(raw, c);
        assert!(!Entity::default().valid() && Entity { a: 0, b: 1 }.valid());
    }

    #[test]
    fn clubs_are_detected_by_distance() {
        for (i, (pos, key, _)) in CLUBS.iter().enumerate() {
            assert_ne!(*key, 0);
            assert_eq!(club_at(*pos), Some(i));
            assert_eq!(club_at(Vec3::new(pos.x + 60.0, pos.y - 40.0, pos.z + 12.0)), Some(i), "inside the building, any floor");
            assert_eq!(club_at(Vec3::new(pos.x + CLUB_RADIUS_M + 5.0, pos.y, pos.z)), None);
        }
        assert_eq!(club_at(Vec3::new(0.0, 0.0, 0.0)), None);
        // The dancer pools are exactly the models the Fappages roster already books from each club.
        for (pos, key, _) in CLUBS {
            assert!(crate::fappages::FAPPAGES_ADS.iter().any(|ad| ad.model_key == key && ad.pickup_pos == pos));
        }
    }

    #[test]
    fn plan_ring_and_dances_stay_in_range() {
        let mut counts = std::collections::HashSet::new();
        let (mut lo, mut hi) = (u64::MAX, 0);
        for seed in 0..4000u64 {
            let (delay, count) = plan(seed.wrapping_mul(0x9E37_79B9));
            assert!((DELAY_MIN_MS..=DELAY_MAX_MS).contains(&delay));
            assert!((2..=3).contains(&count));
            counts.insert(count);
            lo = lo.min(delay);
            hi = hi.max(delay);
            assert!(DANCE_SCENARIOS.contains(&pick_dance(seed)));
        }
        assert_eq!(counts.len(), 2, "both 2 and 3 dancers occur");
        assert!(lo < 35_000 && hi > 115_000, "delays spread over 30-120 s ({lo}..{hi})");
        let center = Vec3::new(100.0, -50.0, 7.0);
        for count in [2u32, 3] {
            let ring = spawn_ring(center, count, 42);
            assert_eq!(ring.len(), count as usize);
            for p in &ring {
                assert!((p.dist_2d(center) - SPAWN_RING_M).abs() < 1e-3);
                assert_eq!(p.z, center.z);
            }
            assert!(ring[0].dist_2d(ring[1]) > SPAWN_RING_M, "spread around, not bunched");
        }
        let unique: std::collections::HashSet<u32> = DANCE_SCENARIOS.iter().copied().collect();
        assert_eq!(unique.len(), DANCE_SCENARIOS.len());
        assert!(FOLLOW_OFFSETS.iter().all(|o| (1.8..=2.6).contains(&(o[0] * o[0] + o[1] * o[1]).sqrt())));
    }
}
