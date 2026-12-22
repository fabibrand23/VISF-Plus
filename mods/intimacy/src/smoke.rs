//! VISF+ "420": a joint for Jason while a scene runs.
//!
//! A key (default B) puts a joint between the index and the middle finger of his right hand;
//! the same key puts it away again. While he holds it he takes a drag every now and then: his
//! right arm brings the joint to his mouth, holds it there, comes back down, and he breathes
//! out smoke.
//!
//! How it is built:
//! - The joint is the game's own prop `prop_am_joint_01a`, created as a normal `CObject` with
//!   the engine calls the chainsaw mod of this repository uses for its prop (model request,
//!   object creation, `CEntity::SetMatrix`). Every one of those calls is checked against its
//!   known entry bytes before the first use; if one does not match, the feature says so and
//!   stays off for this run of the game.
//! - `skeleton.rs` knows where his fingers and his lips are and bends the arm during a drag.
//!   It publishes the joint's place after every posed frame; the script-thread pump here moves
//!   the object there.
//! - The breath of smoke: the game's own cigarette exhale (`ent_anm_smoking_cig_exhale_mth`), plus the drawn smoke.
//!
//! The game's own free-roam smoking animation is not used: a scene's actors have their own
//! animation tasks switched off and get every bone from the scene's `.panim`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::math::{Vec3, joaat32, pack_world_pos};
use crate::rva::{
    MI_BB_MAX_OFF, MI_BB_MIN_OFF, RVA_MODEL_REQ_HAS_LOADED, RVA_MODEL_REQ_REQUEST, RVA_OBJECT_POOL,
    RVA_SET_ENTITY_COLLISION, RVA_STR_REQ_HAS_LOADED, RVA_STR_REQ_MODEL, RVA_STR_REQ_TAG, base, check_bytes,
    is_ped_live, is_valid_ptr, queue_destroy_entity_locked, rd,
};
use crate::skeleton::{SMOKE_MOUTH_END_M, SmokePose};

// ---------------------------------------------------------------------------
// The prop
// ---------------------------------------------------------------------------

/// `prop_am_joint_01a` (Kerosene's object list, "Valuables & Contraband").
pub const JOINT_MODEL_NAME: &str = "prop_am_joint_01a";
/// Its model key: the low half of MurmurHash3 x64-128 (seed 0) of the name, the way the game
/// keys every model (`prop_am_chainsaw_01a` -> `0xCBDE_FCAE_0147_919B`, see the tests).
pub const JOINT_MODEL_KEY: u64 = 0x9549_72CC_6147_0DE4;

/// Pure: the game's 64-bit model key of a model name (the tests check `JOINT_MODEL_KEY` with it).
#[cfg(test)]
pub fn model_key(name: &str) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    }
    let data = name.as_bytes();
    let (mut h1, mut h2) = (0u64, 0u64);
    let mut chunks = data.chunks_exact(16);
    for c in &mut chunks {
        let mut k1 = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        let mut k2 = u64::from_le_bytes([c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]]);
        k1 = k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        h1 ^= k1;
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        k2 = k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        h2 ^= k2;
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let tail = chunks.remainder();
    let (mut k1, mut k2) = (0u64, 0u64);
    for (i, b) in tail.iter().enumerate() {
        if i < 8 {
            k1 |= u64::from(*b) << (8 * i);
        } else {
            k2 |= u64::from(*b) << (8 * (i - 8));
        }
    }
    if tail.len() > 8 {
        h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    }
    if !tail.is_empty() {
        h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    }
    h1 ^= data.len() as u64;
    h2 ^= data.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}

// ---------------------------------------------------------------------------
// Engine calls (addresses and entry bytes as in `mods/chainsaw/src/rva.rs`, game 1.0.2.1)
// ---------------------------------------------------------------------------

const RVA_GET_CURRENT_SCRIPT_HANDLER: usize = 0x00A5_4D90;
const RVA_SET_ENTITY_MATRIX_FAST: usize = 0x0011_D0A0;
const RVA_LOOKUP_MODEL_BY_KEY: usize = 0x000B_F810;
const RVA_COBJ_DATA_INIT: usize = 0x0068_DE80;
const RVA_COBJ_CREATE_SYNC: usize = 0x00BE_1DF0;
const RVA_COBJ_ADD_WORLD_SYNC: usize = 0x00BA_2920;
const RVA_GAMEWORLD_ADD: usize = 0x0509_C0B0;
const RVA_COBJECT_VTABLE: usize = 0x0633_E180;
const RVA_REQ_NAMED_PTFX: usize = 0x0446_BB40;
const RVA_HAS_NAMED_PTFX: usize = 0x0446_CA30;
const RVA_USE_PTFX_ASSET: usize = 0x03C2_1790;
const RVA_START_PTFX_NL_COORD: usize = 0x03C2_30B0;

/// The calls this feature adds to the mod, each with the first bytes of its function. (The
/// model request, collision and destroy calls it shares with the rest of the mod are checked
/// at the mod's start.)
const ENTRIES: &[(&str, usize, &[u8])] = &[
    ("GetCurrentScriptHandler", RVA_GET_CURRENT_SCRIPT_HANDLER, &[0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x8D, 0x74, 0x24, 0x2C]),
    ("CEntity::SetMatrix", RVA_SET_ENTITY_MATRIX_FAST, &[0xC5, 0xFC, 0x10, 0x02, 0xC5, 0xFC, 0x10, 0x4A, 0x20, 0xC5]),
    ("LookupModelByKey", RVA_LOOKUP_MODEL_BY_KEY, &[0x56, 0x57, 0x55, 0x53, 0x48, 0x85, 0xC9, 0x74, 0x4B, 0x44]),
    ("CObject create data", RVA_COBJ_DATA_INIT, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0xC5, 0xFA, 0x10]),
    ("CObject create", RVA_COBJ_CREATE_SYNC, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81]),
    ("CObject add to world", RVA_COBJ_ADD_WORLD_SYNC, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x50]),
    ("CGameWorld::Add", RVA_GAMEWORLD_ADD, &[0x48, 0x83, 0xEC, 0x58, 0x31, 0xC0, 0x44, 0x88]),
    ("RequestNamedPtfxAsset", RVA_REQ_NAMED_PTFX, &[0x56, 0x48, 0x83, 0xEC, 0x60, 0x89, 0xCE, 0xE8, 0x24, 0xE8]),
    ("HasNamedPtfxAssetLoaded", RVA_HAS_NAMED_PTFX, &[0x48, 0x83, 0xEC, 0x28, 0xE8, 0xE7, 0x70, 0x51, 0xFE, 0x48]),
    ("UsePtfxAsset", RVA_USE_PTFX_ASSET, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE, 0xE8, 0xD4, 0x8B]),
    ("StartPtfxNonLoopedAtCoord", RVA_START_PTFX_NL_COORD, &[0x56, 0x48, 0x81, 0xEC, 0x90, 0x00, 0x00, 0x00, 0xC4, 0xC1]),
];

const NO_MODEL: u32 = 0x003F_FFFF;
const ENT_INTERIOR_LOC_OFF: usize = 0xA0;
const NO_INTERIOR: u32 = 0xFFFC_FFFF;
const ENT_MODEL_INFO_OFF: usize = 0x20;

/// `true` on a thread that runs game script right now (object creation and effects need it).
fn has_current_script_handler(b: usize) -> bool {
    let f: extern "win64" fn() -> usize = unsafe { std::mem::transmute(b + RVA_GET_CURRENT_SCRIPT_HANDLER) };
    is_valid_ptr(f())
}

/// `(model number, model info)` of a model key the game has mounted.
fn lookup_prop_model(b: usize, key: u64) -> Option<(u32, usize)> {
    let lookup: extern "win64" fn(u64, *mut u32, u8) -> usize = unsafe { std::mem::transmute(b + RVA_LOOKUP_MODEL_BY_KEY) };
    let mut idx: u32 = NO_MODEL;
    let mi = lookup(key, &mut idx, 0);
    (is_valid_ptr(mi) && (idx & NO_MODEL) != NO_MODEL).then_some((idx & NO_MODEL, mi))
}

/// Is `ent` a live `CObject` of the object pool?
fn is_live_cobject(b: usize, ent: usize) -> bool {
    if !is_valid_ptr(ent) {
        return false;
    }
    unsafe {
        let Some(pool) = rd::<usize>(b + RVA_OBJECT_POOL) else { return false };
        if !is_valid_ptr(pool) {
            return false;
        }
        let (Some(storage), Some(stride), Some(count), Some(flags_ptr), Some(live_mask)) =
            (rd::<usize>(pool), rd::<u32>(pool + 0x08), rd::<u32>(pool + 0x0C), rd::<usize>(pool + 0x28), rd::<u32>(pool + 0x30))
        else {
            return false;
        };
        let (stride, count) = (stride as usize, count as usize);
        if !is_valid_ptr(storage) || !is_valid_ptr(flags_ptr) || stride == 0 || stride > 0x10000 || ent < storage {
            return false;
        }
        let off = ent - storage;
        if off % stride != 0 || off / stride >= count {
            return false;
        }
        let Some(fl) = rd::<u32>(flags_ptr + (off / stride) * 4) else { return false };
        (!fl & live_mask) == 0 && rd::<usize>(ent) == Some(b + RVA_COBJECT_VTABLE)
    }
}

/// The two streaming requests of the prop. The game keeps the addresses, so the value lives in
/// a `Box` and is kept for the rest of the game's run (as the chainsaw mod keeps its own).
struct PropRequest {
    ityp_req: [u8; 0x20],
    drawable_req: u32,
    stage1_issued: bool,
    drawable_issued: bool,
}

impl PropRequest {
    fn new() -> Box<Self> {
        let mut r = Box::new(Self { ityp_req: [0u8; 0x20], drawable_req: 0, stage1_issued: false, drawable_issued: false });
        unsafe { std::ptr::write_unaligned(r.ityp_req.as_mut_ptr().add(0x08) as *mut u16, 1u16) };
        r
    }

    /// Asks for the model and its drawable; `Some(model number)` once both are loaded.
    fn poll_ready(&mut self, b: usize) -> Option<u32> {
        if !self.stage1_issued {
            let request: extern "win64" fn(*mut u8, u64) -> u8 = unsafe { std::mem::transmute(b + RVA_MODEL_REQ_REQUEST) };
            let ok = request(self.ityp_req.as_mut_ptr(), JOINT_MODEL_KEY) != 0;
            self.stage1_issued = true;
            tracing::info!("intimacy[420]: model request for {JOINT_MODEL_NAME} ({JOINT_MODEL_KEY:#018x}) -> ok={ok}");
        }
        let (model_idx, _) = lookup_prop_model(b, JOINT_MODEL_KEY)?;
        if !self.drawable_issued {
            let is_requested: extern "win64" fn(*const u32) -> u8 = unsafe { std::mem::transmute(b + RVA_STR_REQ_HAS_LOADED) };
            if is_requested(&self.drawable_req) == 0 {
                let zero_u32: u32 = 0;
                let zero_u128: [u8; 16] = [0u8; 16];
                let str_request: extern "win64" fn(*mut u32, *const u32, usize, *const u32, u8, u8, u8, *const [u8; 16]) =
                    unsafe { std::mem::transmute(b + RVA_STR_REQ_MODEL) };
                str_request(&mut self.drawable_req, &model_idx, b + RVA_STR_REQ_TAG, &zero_u32, 0x16, 1, 0, &zero_u128);
            }
            self.drawable_issued = true;
            tracing::info!("intimacy[420]: drawable request (model {model_idx}) -> handle={:#06x}", self.drawable_req);
        }
        // A prop is ready when its model request has loaded and the drawable request carries the
        // "loaded" bit (`CModelInfo::HasLoaded` only answers for peds and vehicles).
        let has_loaded: extern "win64" fn(*const u8) -> u8 = unsafe { std::mem::transmute(b + RVA_MODEL_REQ_HAS_LOADED) };
        (has_loaded(self.ityp_req.as_ptr()) != 0 && (self.drawable_req & 0x8000) != 0).then_some(model_idx)
    }
}

/// Creates the joint as a `CObject` with the given axes and position, without collision.
unsafe fn create_joint(b: usize, model_idx: u32, axes: [Vec3; 3], pos: Vec3, interior_loc: u32) -> Option<usize> {
    #[repr(C, align(16))]
    struct CreateData([u8; 0xA0]);
    let mut data = CreateData([0u8; 0xA0]);
    unsafe {
        let init: extern "win64" fn(*mut u8, u32, u32) -> *mut u8 = std::mem::transmute(b + RVA_COBJ_DATA_INIT);
        let create: extern "win64" fn(*const u8, u8) -> usize = std::mem::transmute(b + RVA_COBJ_CREATE_SYNC);
        let add_world: extern "win64" fn(usize, *const u8) = std::mem::transmute(b + RVA_COBJ_ADD_WORLD_SYNC);
        let gameworld_add: extern "win64" fn(usize, u32, u8, u8) = std::mem::transmute(b + RVA_GAMEWORLD_ADD);
        let set_collision: extern "win64" fn(usize, u8, u8, u8) = std::mem::transmute(b + RVA_SET_ENTITY_COLLISION);

        let dp = data.0.as_mut_ptr();
        init(dp, model_idx, 4);
        std::ptr::write_unaligned(dp.add(0x00) as *mut [f32; 4], [axes[0].x, axes[0].y, axes[0].z, 0.0]);
        std::ptr::write_unaligned(dp.add(0x10) as *mut [f32; 4], [axes[1].x, axes[1].y, axes[1].z, 0.0]);
        std::ptr::write_unaligned(dp.add(0x20) as *mut [f32; 4], [axes[2].x, axes[2].y, axes[2].z, 0.0]);
        std::ptr::write_unaligned(dp.add(0x30) as *mut [f32; 4], [pos.x, pos.y, pos.z, 0.0]);
        std::ptr::write_unaligned(dp.add(0x40), 2u8);
        std::ptr::write_unaligned(dp.add(0x50) as *mut u64, JOINT_MODEL_KEY);
        std::ptr::write_unaligned(dp.add(0x68) as *mut f32, 1.0f32);

        let cobj = create(dp, 1);
        if !is_live_cobject(b, cobj) {
            return None;
        }
        add_world(cobj, dp);
        if !is_live_cobject(b, cobj) {
            return None;
        }
        gameworld_add(cobj, interior_loc, 0, 0);
        if !is_live_cobject(b, cobj) {
            return None;
        }
        set_collision(cobj, 0, 0, 1);
        Some(cobj)
    }
}

/// Moves a live `CObject` (`CEntity::SetMatrix`).
unsafe fn set_joint_matrix(b: usize, cobj: usize, axes: [Vec3; 3], pos: Vec3) {
    #[repr(C, align(32))]
    struct Mat34VPacked {
        r: [f32; 4],
        f: [f32; 4],
        u: [f32; 4],
        p: [u32; 4],
    }
    let mtx = Mat34VPacked {
        r: [axes[0].x, axes[0].y, axes[0].z, 0.0],
        f: [axes[1].x, axes[1].y, axes[1].z, 0.0],
        u: [axes[2].x, axes[2].y, axes[2].z, 0.0],
        p: pack_world_pos(pos),
    };
    let set_matrix: extern "win64" fn(usize, *const Mat34VPacked, u8, u8, u8) =
        unsafe { std::mem::transmute(b + RVA_SET_ENTITY_MATRIX_FAST) };
    set_matrix(cobj, &mtx, 1, 0, 0);
}

/// One small puff of smoke at a world position. `true` if the game started the effect.
unsafe fn smoke_puff(b: usize, pos: Vec3, scale: f32) -> bool {
    #[repr(C, align(16))]
    struct Vec4A([f32; 4]);
    let p4 = Vec4A([pos.x, pos.y, pos.z, 0.0]);
    let r4 = Vec4A([0.0; 4]);
    let use_asset: extern "win64" fn(u32) = unsafe { std::mem::transmute(b + RVA_USE_PTFX_ASSET) };
    let start: extern "win64" fn(u32, *const [f32; 4], *const [f32; 4], f32, u8, u8, u8, u32) -> u8 =
        unsafe { std::mem::transmute(b + RVA_START_PTFX_NL_COORD) };
    use_asset(joaat32(PTFX_ASSET));
    start(joaat32(PTFX_SMOKE), &p4.0, &r4.0, scale, 0, 0, 0, 0) != 0
}

/// The game's `core` effect file and the game's own cigarette exhale from the mouth (the name is
/// in the game's effect data; that `core` holds it is not proven: the log line "first breath of
/// smoke: ... started=" tells). The exhaust puff used before was never visible as a breath; the
/// smoke the mod draws itself (`smoke_fx`) does not depend on this.
const PTFX_ASSET: &str = "core";
const PTFX_SMOKE: &str = "ent_anm_smoking_cig_exhale_mth";

// ---------------------------------------------------------------------------
// Settings: how much smoke, how high
// ---------------------------------------------------------------------------

/// "420: Smoke" (Mod Settings): how much smoke he breathes out.
pub const SMOKE_LABELS: [&str; 4] = ["Off", "Light", "Normal", "Thick"];
pub const SMOKE_DEFAULT: u32 = 2;
/// "420: High" (Mod Settings): how strong the game's own intoxication gets.
pub const HIGH_LABELS: [&str; 4] = ["Off", "Light", "Medium", "Strong"];
pub const HIGH_DEFAULT: u32 = 2;

static SMOKE_AMOUNT: AtomicU32 = AtomicU32::new(SMOKE_DEFAULT);
static HIGH_SETTING: AtomicU32 = AtomicU32::new(HIGH_DEFAULT);

/// Pure: `(puffs at each of the breath's moments, size of a puff)` for a smoke setting.
/// "Light" is the small breath of v1.0.2; the others are clearly visible clouds.
pub fn smoke_plan(amount: u32) -> (u32, f32) {
    match amount {
        0 => (0, 0.0),
        1 => (1, 0.16),
        2 => (1, 0.32),
        _ => (2, 0.48),
    }
}

/// The breath of smoke the mod draws itself (`smoke_fx`): he breathes out during this part of a
/// drag (ms from its start), the puffs spread evenly over it.
pub const EXHALE_MS: [u64; 2] = [3_250, 4_150];

/// Pure: `(puffs in one breath, their strongest opacity)` of the drawn smoke for a smoke setting.
pub fn fx_plan(amount: u32) -> (u32, f32) {
    // (More puffs since 2.5.0: they fly apart and spread around him instead of staying in one
    // small cloud in front of his mouth.)
    match amount {
        0 => (0, 0.0),
        1 => (10, 0.36),
        2 => (18, 0.50),
        _ => (28, 0.64),
    }
}

/// Pure: how many of the `count` puffs of a breath are out `elapsed_ms` into the drag.
pub fn fx_puffs_due(elapsed_ms: u64, count: u32) -> u32 {
    if count == 0 || elapsed_ms < EXHALE_MS[0] {
        return 0;
    }
    let span = EXHALE_MS[1] - EXHALE_MS[0];
    let into = (elapsed_ms - EXHALE_MS[0]).min(span);
    ((into * count as u64 / span) as u32 + 1).min(count)
}

/// Pure: `(what one drag adds, the most he gets)` of the game's drunkness (0..1) for a "High"
/// setting.
pub fn high_plan(setting: u32) -> (f32, f32) {
    match setting {
        0 => (0.0, 0.0),
        1 => (0.06, 0.25),
        2 => (0.10, 0.50),
        _ => (0.16, 0.85),
    }
}

/// "420: Wear-off Time" (Mod Settings, VISF+ 2.5.0): once the joint is put away, EVERYTHING the
/// high does (the game's intoxication with its swaying camera, the muffled sound, the screen
/// effects) fades evenly and is completely gone after this time, however high he was. (Before,
/// "Strong" took more than three and a half minutes.)
pub const FADE_LABELS: [&str; 3] = ["30 s", "45 s", "60 s"];
pub const FADE_SECONDS: [f32; 3] = [30.0, 45.0, 60.0];
pub const FADE_DEFAULT: u32 = 1;
static FADE_SETTING: AtomicU32 = AtomicU32::new(FADE_DEFAULT);

/// "420: Screen Effects" (Mod Settings, VISF+ 2.5.0): the mod's own picture effects while he is
/// high (`smoke_fx`): a colour haze, a breathing dark frame, rings that run outwards.
pub const SCREEN_LABELS: [&str; 4] = ["Off", "Light", "Medium", "Strong"];
pub const SCREEN_DEFAULT: u32 = 2;
/// How strong the picture effects are at the top of the high, per setting.
pub const SCREEN_FACTOR: [f32; 4] = [0.0, 0.5, 0.8, 1.15];
static SCREEN_SETTING: AtomicU32 = AtomicU32::new(SCREEN_DEFAULT);

/// "420: Screen Colours" (Mod Settings): the colours of the picture effects.
pub const COLOUR_LABELS: [&str; 4] = ["Rainbow", "Green Haze", "Purple Haze", "Warm Glow"];
pub const COLOUR_DEFAULT: u32 = 0;
static COLOUR_SETTING: AtomicU32 = AtomicU32::new(COLOUR_DEFAULT);

/// Pure: his level after one more drag.
pub fn high_after_drag(level: f32, setting: u32) -> f32 {
    let (per_drag, cap) = high_plan(setting);
    (level + per_drag).min(cap).max(0.0)
}

/// Pure: his level `elapsed_ms` after the joint was put away at the level `from`, with a
/// wear-off time of `fade_s` seconds: an even fade that ends at exactly zero.
pub fn high_fade_level(from: f32, elapsed_ms: u64, fade_s: f32) -> f32 {
    let total_ms = (fade_s.max(1.0) * 1000.0) as u64;
    if elapsed_ms >= total_ms {
        return 0.0;
    }
    (from * (1.0 - elapsed_ms as f32 / total_ms as f32)).max(0.0)
}

/// Pure: one of the two selectors (`smoke_amount`, `smoke_high`: 0..3) from the settings file.
pub fn parse_level(text: &str, key: &str) -> Option<u32> {
    text.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            return None;
        }
        let (k, v) = line.split_once('=')?;
        if !k.trim().eq_ignore_ascii_case(key) {
            return None;
        }
        v.trim().parse::<u32>().ok().map(|n| n.min(3))
    })
}

/// Reads both selectors from the text of `intimacy-voices.ini` (a missing line keeps the default).
pub fn load_levels(text: &str) {
    if let Some(v) = parse_level(text, "smoke_amount") {
        SMOKE_AMOUNT.store(v, Ordering::Relaxed);
    }
    if let Some(v) = parse_level(text, "smoke_high") {
        HIGH_SETTING.store(v, Ordering::Relaxed);
    }
    if let Some(v) = parse_level(text, "smoke_fade") {
        FADE_SETTING.store(v.min(FADE_LABELS.len() as u32 - 1), Ordering::Relaxed);
    }
    if let Some(v) = parse_level(text, "smoke_screen") {
        SCREEN_SETTING.store(v, Ordering::Relaxed);
    }
    if let Some(v) = parse_level(text, "smoke_colours") {
        COLOUR_SETTING.store(v, Ordering::Relaxed);
    }
}

pub fn fade_setting() -> u32 {
    FADE_SETTING.load(Ordering::Relaxed).min(FADE_LABELS.len() as u32 - 1)
}
/// The wear-off time in seconds.
pub fn fade_seconds() -> f32 {
    FADE_SECONDS[fade_setting() as usize]
}
pub fn fade_choice_values() -> Vec<String> {
    FADE_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn fade_choice_get() -> usize {
    fade_setting() as usize
}
pub fn fade_choice_set(i: usize) {
    FADE_SETTING.store(i.min(FADE_LABELS.len() - 1) as u32, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}
pub fn screen_setting() -> u32 {
    SCREEN_SETTING.load(Ordering::Relaxed).min(3)
}
pub fn screen_choice_values() -> Vec<String> {
    SCREEN_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn screen_choice_get() -> usize {
    screen_setting() as usize
}
pub fn screen_choice_set(i: usize) {
    SCREEN_SETTING.store(i.min(3) as u32, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}
pub fn colour_setting() -> u32 {
    COLOUR_SETTING.load(Ordering::Relaxed).min(3)
}
pub fn colour_choice_values() -> Vec<String> {
    COLOUR_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn colour_choice_get() -> usize {
    colour_setting() as usize
}
pub fn colour_choice_set(i: usize) {
    COLOUR_SETTING.store(i.min(3) as u32, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}

/// Pure: how strong the mod's picture effects are (0 = none) at a strength of the high
/// (`weed_fx_strength`, 0..1) with a "Screen Effects" setting.
pub fn screen_fx_strength(high_strength: f32, setting: u32) -> f32 {
    high_strength.clamp(0.0, 1.0) * SCREEN_FACTOR[setting.min(3) as usize]
}

/// How strong the mod's picture effects are right now (0 = none: sober, or switched off).
#[cfg_attr(test, allow(dead_code))]
pub fn screen_fx_now() -> f32 {
    screen_fx_strength(weed_fx_now(), screen_setting())
}

pub fn smoke_amount() -> u32 {
    SMOKE_AMOUNT.load(Ordering::Relaxed).min(3)
}
pub fn high_setting() -> u32 {
    HIGH_SETTING.load(Ordering::Relaxed).min(3)
}
pub fn smoke_choice_values() -> Vec<String> {
    SMOKE_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn smoke_choice_get() -> usize {
    smoke_amount() as usize
}
pub fn smoke_choice_set(i: usize) {
    SMOKE_AMOUNT.store(i.min(3) as u32, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}
pub fn high_choice_values() -> Vec<String> {
    HIGH_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn high_choice_get() -> usize {
    high_setting() as usize
}
pub fn high_choice_set(i: usize) {
    let setting = i.min(3) as u32;
    HIGH_SETTING.store(setting, Ordering::Relaxed);
    // Lower or off: he is at most as high as the new setting allows, at once.
    let cap = (high_plan(setting).1 * 1000.0) as u32;
    HIGH_MILLI.fetch_min(cap, Ordering::Relaxed);
    crate::voice_pack::save_settings();
}

/// His level right now, in thousandths of the game's drunkness (frame thread writes it).
static HIGH_MILLI: AtomicU32 = AtomicU32::new(0);
/// The frame clock of the last `high_tick` (0 = none yet).
static HIGH_LAST_MS: AtomicU64 = AtomicU64::new(0);
/// The wear-off: the level it began at (thousandths; 0 = he smokes, or he is sober) and the
/// unpaused time since.
static HIGH_FADE_FROM: AtomicU32 = AtomicU32::new(0);
static HIGH_FADE_MS: AtomicU64 = AtomicU64::new(0);
/// The game lacks the intoxication native, or ViceHook is not there: said once in the log.
static HIGH_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// The game's own weed effect ("Consume_Weed": the timecycle modifier of the game's weed
/// consumable: washed-out colours, lens distortion, bloom, brighter) and how strong it is at a
/// level of the high: full strength at 0.6 and above.
pub const WEED_FX_NAME: &str = "Consume_Weed";
pub const WEED_FX_FULL_AT: f32 = 0.6;

/// Pure: the strength (0..1) of the game's weed effect and of the muffled sound at `level`.
pub fn weed_fx_strength(level: f32) -> f32 {
    (level / WEED_FX_FULL_AT).clamp(0.0, 1.0)
}

/// The strength of the effects now (0 = sober).
pub fn weed_fx_now() -> f32 {
    weed_fx_strength(HIGH_MILLI.load(Ordering::Relaxed) as f32 / 1000.0)
}

/// How muffled the mod's own sounds are now (0..1), or 0 with "420: Muffled Sound" off.
pub fn muffle() -> f32 {
    if MUFFLE_ON.load(Ordering::Relaxed) { weed_fx_now() } else { 0.0 }
}

static MUFFLE_ON: AtomicBool = AtomicBool::new(true);
static VISUAL_ON: AtomicBool = AtomicBool::new(true);

pub fn muffle_enabled() -> bool {
    MUFFLE_ON.load(Ordering::Relaxed)
}
pub fn set_muffle_enabled(on: bool) {
    MUFFLE_ON.store(on, Ordering::Relaxed);
}
pub fn visual_enabled() -> bool {
    VISUAL_ON.load(Ordering::Relaxed)
}
pub fn set_visual_enabled(on: bool) {
    VISUAL_ON.store(on, Ordering::Relaxed);
}

/// What the script fiber should show of the game's weed effect: `None` = nothing.
pub fn weed_fx_wanted() -> Option<f32> {
    let s = weed_fx_now();
    (visual_enabled() && s > 0.02).then(|| (s * 20.0).round() / 20.0)
}

/// What the script fiber should hold Jason's drunkness at: `None` = sober (switch it off).
/// In steps of 0.02, so the game is told only when it changed noticeably.
pub fn high_wanted() -> Option<f32> {
    let milli = HIGH_MILLI.load(Ordering::Relaxed);
    let step = (milli + 10) / 20;
    (step > 0).then(|| step as f32 * 0.02)
}

/// Script fiber: this game build cannot do it. The level is dropped and nothing is asked again.
pub fn high_unavailable() {
    if !HIGH_UNAVAILABLE.swap(true, Ordering::Relaxed) {
        tracing::warn!("intimacy[420]: the game's intoxication cannot be set in this build - \"420: High\" has no effect");
    }
    HIGH_MILLI.store(0, Ordering::Relaxed);
}

/// Frame thread: he breathes out a drag.
fn high_on_drag() {
    let setting = high_setting();
    if setting == 0 || HIGH_UNAVAILABLE.load(Ordering::Relaxed) {
        return;
    }
    // The natives run on ViceHook's script fiber (the one the club dancers use).
    if !crate::club_dancers::ensure_script_for_high() {
        high_unavailable();
        return;
    }
    let before = HIGH_MILLI.load(Ordering::Relaxed) as f32 / 1000.0;
    let after = high_after_drag(before, setting);
    HIGH_MILLI.store((after * 1000.0).round() as u32, Ordering::Relaxed);
    // A drag starts the wear-off anew.
    HIGH_FADE_FROM.store(0, Ordering::Relaxed);
    // The picture effects are drawn by the smoke's overlay thread (also with "420: Smoke" off).
    crate::smoke_fx::ensure_overlay();
    tracing::info!(
        "intimacy[420]: high {before:.2} -> {after:.2} (setting {}; screen effects {}, {}; wears off in {})",
        HIGH_LABELS[setting as usize],
        SCREEN_LABELS[screen_setting() as usize],
        COLOUR_LABELS[colour_setting() as usize],
        FADE_LABELS[fade_setting() as usize]
    );
}

/// Pure: one step of the wear-off. `(level now, level the wear-off began at, time since)` in
/// thousandths / ms -> the same after `dt_ms` more (0 for the beginning = not begun yet).
/// While he smokes the level holds and nothing has begun; afterwards it falls evenly from the
/// level it had when the joint was put away to exactly zero within `fade_s` seconds. A level
/// lowered from outside (the "High" setting) is never raised again.
pub fn high_wear_off(milli: u32, from: u32, elapsed_ms: u64, dt_ms: u64, smoking: bool, fade_s: f32) -> (u32, u32, u64) {
    if milli == 0 || smoking {
        return (milli, 0, 0);
    }
    let (from, elapsed) = if from == 0 { (milli, dt_ms) } else { (from, elapsed_ms + dt_ms) };
    let level = (high_fade_level(from as f32 / 1000.0, elapsed, fade_s) * 1000.0).round() as u32;
    let level = level.min(milli);
    if level == 0 { (0, 0, 0) } else { (level, from, elapsed) }
}

/// Frame thread, every frame: the high wears off once the joint is away. A paused game holds it.
fn high_tick(now_ms: u64, paused: bool, smoking: bool) {
    let last = HIGH_LAST_MS.swap(now_ms, Ordering::Relaxed);
    let milli = HIGH_MILLI.load(Ordering::Relaxed);
    if milli == 0 || smoking {
        HIGH_FADE_FROM.store(0, Ordering::Relaxed);
        return;
    }
    if last == 0 || paused {
        return;
    }
    let dt = now_ms.saturating_sub(last).min(1_000);
    let from = HIGH_FADE_FROM.load(Ordering::Relaxed);
    let (level, new_from, elapsed) = high_wear_off(milli, from, HIGH_FADE_MS.load(Ordering::Relaxed), dt, false, fade_seconds());
    if from == 0 && new_from != 0 {
        tracing::info!("intimacy[420]: the joint is away at {:.2}: everything wears off within {:.0} s", milli as f32 / 1000.0, fade_seconds());
    }
    HIGH_FADE_FROM.store(new_from, Ordering::Relaxed);
    HIGH_FADE_MS.store(elapsed, Ordering::Relaxed);
    if level != milli {
        HIGH_MILLI.store(level, Ordering::Relaxed);
        if level == 0 {
            tracing::info!("intimacy[420]: sober again - sway, muffled sound and screen effects are gone");
        }
    }
}

// ---------------------------------------------------------------------------
// Pure: where the prop goes
// ---------------------------------------------------------------------------

fn comp(v: Vec3, i: usize) -> f32 {
    match i {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

/// Pure: the long axis of a model's bounding box: `(index 0..2, length)`.
pub fn long_axis(bb_min: Vec3, bb_max: Vec3) -> (usize, f32) {
    let ext = bb_max.sub(bb_min);
    let mut best = 0;
    for i in 1..3 {
        if comp(ext, i) > comp(ext, best) {
            best = i;
        }
    }
    (best, comp(ext, best))
}

/// Pure: the object matrix (model X, Y and Z axes in the world, and the model origin's world
/// position) that lays the joint's long axis along `axis` (mouth end to burning end) with the
/// fingers holding it `SMOKE_MOUTH_END_M` from its mouth end at `grip`. `turned` swaps the two
/// ends. `side` is any direction not along the joint; it only fixes the roll of a round prop.
pub fn joint_matrix(grip: Vec3, axis: Vec3, side: Vec3, bb_min: Vec3, bb_max: Vec3, turned: bool) -> Option<([Vec3; 3], Vec3)> {
    let finite = |v: Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
    if !(finite(grip) && finite(axis) && finite(bb_min) && finite(bb_max)) || axis.len_sq() < 1e-8 {
        return None;
    }
    let (li, len) = long_axis(bb_min, bb_max);
    if !(len > 0.0) {
        return None;
    }
    let sign = if turned { -1.0 } else { 1.0 };
    let along = axis.normalize().scale(sign); // the model's +long axis in the world
    let mut across = along.cross(side);
    if across.len_sq() < 1e-6 {
        across = along.cross(Vec3::new(0.0, 0.0, 1.0));
    }
    if across.len_sq() < 1e-6 {
        across = along.cross(Vec3::new(1.0, 0.0, 0.0));
    }
    let across = across.normalize();
    // A right-handed set of axes with `along` in the long axis' place.
    let axes = match li {
        0 => [along, across, along.cross(across)],
        1 => [along.cross(across), along, across],
        _ => [across, along.cross(across), along],
    };
    // The point of the model the fingers hold, in model space.
    let centre = bb_min.add(bb_max).scale(0.5);
    let hold = SMOKE_MOUTH_END_M.min(len * 0.45);
    let held_long = comp(centre, li) + sign * (hold - len * 0.5);
    let held = match li {
        0 => Vec3::new(held_long, centre.y, centre.z),
        1 => Vec3::new(centre.x, held_long, centre.z),
        _ => Vec3::new(centre.x, centre.y, held_long),
    };
    let origin = grip.sub(axes[0].scale(held.x)).sub(axes[1].scale(held.y)).sub(axes[2].scale(held.z));
    finite(origin).then_some((axes, origin))
}

// ---------------------------------------------------------------------------
// Pure: the drag
// ---------------------------------------------------------------------------

/// One drag, in milliseconds from its start: the arm goes up, holds the joint at the lips,
/// comes down, and he breathes out.
pub const DRAG_RAISE_MS: u64 = 900;
pub const DRAG_HOLD_MS: u64 = 1700;
pub const DRAG_LOWER_MS: u64 = 1000;
/// The breath of smoke: puffs at these times of a drag.
pub const DRAG_PUFFS_MS: [u64; 3] = [3250, 3500, 3800];
pub const DRAG_TOTAL_MS: u64 = 4300;
/// The first drag starts this long after he got the joint.
pub const FIRST_DRAG_MS: u64 = 1200;
/// The drag's sound (a pull on the joint, then a slow breath out) starts this long into a
/// drag, when the joint is nearly at his lips. One clip of `sounds\420\exhales`, played once.
pub const DRAG_SOUND_MS: u64 = 700;
/// The folder of the drag sounds below the generic sounds folder.
pub const DRAG_SOUND_DIR: [&str; 2] = ["420", "exhales"];
static DRAG_SOUNDS_ASKED: AtomicU64 = AtomicU64::new(0);
static LAST_DRAG_SOUND: AtomicU32 = AtomicU32::new(u32::MAX);
static WARNED_NO_DRAG_SOUND: AtomicBool = AtomicBool::new(false);

/// Pure: which of `count` drag sounds plays next: any but the one that played last (`last`),
/// as long as there is more than one.
pub fn pick_drag_sound(count: usize, last: Option<usize>, roll: u64) -> Option<usize> {
    match count {
        0 => None,
        1 => Some(0),
        _ => {
            let pool: Vec<usize> = (0..count).filter(|i| Some(*i) != last).collect();
            Some(pool[(roll % pool.len() as u64) as usize])
        }
    }
}

/// Pure: the mixer volume (0..1) of the drag sound: the scene sounds' volume, silent while the
/// scene sounds are muted.
pub fn drag_sound_gain(sound_volume_pct: u32, muted: bool) -> f32 {
    if muted { 0.0 } else { sound_volume_pct.min(100) as f32 / 100.0 }
}

/// Plays one drag sound, once (`sounds\420\exhales\*.wav`, read anew every time, so files can
/// be added and deleted while the game runs).
fn play_drag_sound(roll: u64) {
    DRAG_SOUNDS_ASKED.fetch_add(1, Ordering::Relaxed);
    if cfg!(test) {
        return; // the tests count the request, they make no sound
    }
    let dir = DRAG_SOUND_DIR.iter().fold(crate::scene_sfx::sounds_dir(), |p, s| p.join(s));
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))).collect())
        .unwrap_or_default();
    files.sort();
    let last = LAST_DRAG_SOUND.load(Ordering::Relaxed);
    let Some(idx) = pick_drag_sound(files.len(), (last != u32::MAX).then_some(last as usize), roll) else {
        if !WARNED_NO_DRAG_SOUND.swap(true, Ordering::Relaxed) {
            tracing::warn!("intimacy[420]: no drag sounds in {} - the drags stay silent", dir.display());
        }
        return;
    };
    LAST_DRAG_SOUND.store(idx as u32, Ordering::Relaxed);
    let gain = drag_sound_gain(crate::scene_sfx::volume_pct(), crate::scene_sfx::muted());
    if gain > 0.0 {
        tracing::info!("intimacy[420]: drag sound {} (volume {:.2})", crate::scene_sfx::relative_name(&files[idx]), gain);
        crate::scene_sfx::play_once_file(crate::scene_sfx::CH_SMOKE, files[idx].clone(), gain, 1.0);
    }
}
/// How long the key waits for the object before it gives up.
pub const NO_JOINT_TIMEOUT_MS: u64 = 15_000;

/// Pure: how far the arm is into the drag (0 = down, 1 = joint at the lips).
pub fn drag_weight(elapsed_ms: u64) -> f32 {
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    if elapsed_ms < DRAG_RAISE_MS {
        smooth(elapsed_ms as f32 / DRAG_RAISE_MS as f32)
    } else if elapsed_ms < DRAG_RAISE_MS + DRAG_HOLD_MS {
        1.0
    } else {
        1.0 - smooth((elapsed_ms - DRAG_RAISE_MS - DRAG_HOLD_MS) as f32 / DRAG_LOWER_MS as f32)
    }
}

/// Pure: how many of the drag's puffs are due at `elapsed_ms`.
pub fn puffs_due(elapsed_ms: u64) -> u32 {
    DRAG_PUFFS_MS.iter().filter(|&&t| elapsed_ms >= t).count() as u32
}

/// Pure: the pause until the next drag, 5-10 s (VISF+ 2.6.0; before 12-28 s): with "420" on he
/// smokes all the time.
pub fn next_drag_delay_ms(roll: u64) -> u64 {
    5_000 + roll % 5_001
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

static ENABLED: AtomicBool = AtomicBool::new(true);
static TURNED: AtomicBool = AtomicBool::new(false);
/// He should hold a joint (the key, while a scene runs).
static WANT: AtomicBool = AtomicBool::new(false);
/// The script thread has something to do: create, move or remove the object.
static HAS_WORK: AtomicBool = AtomicBool::new(false);
/// The object is in the world.
static HAVE_JOINT: AtomicBool = AtomicBool::new(false);
/// Puffs the frame thread asked for and the script thread has not made yet.
static PUFFS_PENDING: AtomicU32 = AtomicU32::new(0);
/// A text for the player from the script thread (shown by the frame thread).
static NOTE: Mutex<Option<&'static str>> = Mutex::new(None);
static SCRIPT: Mutex<Script> = Mutex::new(Script::new());
static FRAME: Mutex<Frame> = Mutex::new(Frame::new());
static CLOCK_MS: AtomicU64 = AtomicU64::new(0);

/// What the script thread keeps.
struct Script {
    /// `None` = not checked yet.
    entries_ok: Option<bool>,
    request: Option<Box<PropRequest>>,
    cobj: usize,
    bb: Option<(Vec3, Vec3)>,
    wanted_since_ms: u64,
    last_poll_ms: u64,
    last_seq: u64,
    ptfx_requested: bool,
    ptfx_loaded: bool,
    puffs_made: u64,
    puffs_failed: u64,
    moves: u64,
}

impl Script {
    const fn new() -> Self {
        Self {
            entries_ok: None,
            request: None,
            cobj: 0,
            bb: None,
            wanted_since_ms: 0,
            last_poll_ms: 0,
            last_seq: 0,
            ptfx_requested: false,
            ptfx_loaded: false,
            puffs_made: 0,
            puffs_failed: 0,
            moves: 0,
        }
    }
}

/// What the frame thread keeps: the drag's clock (it stands still while the game is paused).
struct Frame {
    last_now_ms: u64,
    /// `now_ms` since when he waits for the object (0 = not waiting).
    waiting_since_ms: u64,
    /// Clock time the running drag started at.
    drag_started_ms: Option<u64>,
    /// Clock time the next drag starts at (0 = not planned yet).
    next_drag_ms: u64,
    puffs_asked: u32,
    /// Puffs of drawn smoke that left his lips in the running drag.
    fx_emitted: u32,
    /// The running drag's sound was started.
    sound_asked: bool,
    was_paused: bool,
    rng: u64,
}

impl Frame {
    const fn new() -> Self {
        Self {
            last_now_ms: 0,
            waiting_since_ms: 0,
            drag_started_ms: None,
            next_drag_ms: 0,
            puffs_asked: 0,
            sound_asked: false,
            was_paused: false,
            fx_emitted: 0,
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        MODE.store(false, Ordering::Relaxed);
        put_away();
    }
}

pub fn turned() -> bool {
    TURNED.load(Ordering::Relaxed)
}

pub fn set_turned(on: bool) {
    TURNED.store(on, Ordering::Relaxed);
    // Lay the joint anew on the next pump.
    if let Ok(mut s) = SCRIPT.try_lock() {
        s.last_seq = 0;
    }
}

/// Is the joint wanted right now (he holds it or is about to)?
#[cfg(test)]
pub fn active() -> bool {
    WANT.load(Ordering::Relaxed)
}

pub fn has_script_work() -> bool {
    HAS_WORK.load(Ordering::Acquire)
}

fn note(text: &'static str) {
    if let Ok(mut n) = NOTE.lock() {
        *n = Some(text);
    }
}

fn put_away() {
    WANT.store(false, Ordering::Relaxed);
    PUFFS_PENDING.store(0, Ordering::Relaxed);
    crate::skeleton::set_smoke(false, 0.0);
    crate::scene_sfx::stop_once_channel(crate::scene_sfx::CH_SMOKE);
    if let Ok(mut f) = FRAME.lock() {
        f.drag_started_ms = None;
        f.next_drag_ms = 0;
        f.puffs_asked = 0;
        f.sound_asked = false;
    }
    // The object, if there is one, is removed by the script thread.
}

/// The key. `jason_scene`: a scene runs and Jason is its man. Returns the text for the player.
/// "420" is on (VISF+ 2.6.0): the key switched it on and not off again. Jason then holds a joint
/// and smokes in this scene and in every scene of his after it, until the key switches it off.
static MODE: AtomicBool = AtomicBool::new(false);
/// The joint was lit in the running scene (by the key or by `auto_light`): `auto_light` does not
/// light it again in this scene (a joint the game would not give is not asked for over and over).
static LIT_THIS_SCENE: AtomicBool = AtomicBool::new(false);

/// What the key says.
pub const KEY_ON_TEXT: &str = "420 on: he smokes until you press the key again";
pub const KEY_OFF_TEXT: &str = "420 off: joint put away";

/// Is "420" switched on?
#[cfg(test)]
pub fn mode_on() -> bool {
    MODE.load(Ordering::Relaxed)
}

/// The joint key: switches "420" on (a joint in his hand, a drag every 5-10 s, also in his next
/// scenes) or off (the joint is put away and stays away).
pub fn on_key(jason_scene: bool) -> &'static str {
    if !enabled() {
        return "420 is off (Mod Settings)";
    }
    if !jason_scene {
        return "Joint: only in Jason's scenes";
    }
    if MODE.load(Ordering::Relaxed) && WANT.load(Ordering::Relaxed) {
        MODE.store(false, Ordering::Relaxed);
        put_away();
        tracing::info!("intimacy[420]: 420 off (key) - joint put away");
        return KEY_OFF_TEXT;
    }
    // On (or on already, but the joint is gone: it failed): light it.
    MODE.store(true, Ordering::Relaxed);
    light();
    tracing::info!("intimacy[420]: 420 on (key) - joint wanted; he smokes until the key again");
    KEY_ON_TEXT
}

/// Every frame: with "420" on, a new scene of Jason's lights the joint by itself, once per scene.
pub fn auto_light(scene_active: bool, jason_scene: bool) {
    if !scene_active || !jason_scene || !MODE.load(Ordering::Relaxed) || !enabled() {
        return;
    }
    if WANT.load(Ordering::Relaxed) || LIT_THIS_SCENE.load(Ordering::Relaxed) {
        return;
    }
    light();
    tracing::info!("intimacy[420]: 420 is on - joint lit for the new scene");
}

/// A joint in his hand, the drags start.
fn light() {
    LIT_THIS_SCENE.store(true, Ordering::Relaxed);
    if let Ok(mut f) = FRAME.lock() {
        f.drag_started_ms = None;
        f.next_drag_ms = 0;
        f.puffs_asked = 0;
        f.waiting_since_ms = 0;
    }
    PUFFS_PENDING.store(0, Ordering::Relaxed);
    WANT.store(true, Ordering::Relaxed);
    HAS_WORK.store(true, Ordering::Release);
    crate::skeleton::set_smoke(true, 0.0);
}

/// The scene ended: the joint goes with it ("420" stays on for his next scene).
pub fn on_scene_stop() {
    if WANT.load(Ordering::Relaxed) {
        tracing::info!(
            "intimacy[420]: joint put away (scene ended){}",
            if MODE.load(Ordering::Relaxed) { "; 420 stays on for his next scene" } else { "" }
        );
    }
    LIT_THIS_SCENE.store(false, Ordering::Relaxed);
    put_away();
}

/// Every frame. Runs the drags while he holds the joint; `paused` stops their clock.
/// Returns a text for the player when the script thread left one.
pub fn tick_frame(now_ms: u64, scene_active: bool, paused: bool) -> Option<&'static str> {
    let said = NOTE.lock().ok().and_then(|mut n| n.take());
    high_tick(now_ms, paused, WANT.load(Ordering::Relaxed) && scene_active);
    if !WANT.load(Ordering::Relaxed) {
        return said;
    }
    if !scene_active {
        on_scene_stop();
        return said;
    }
    let Ok(mut f) = FRAME.lock() else { return said };
    let dt = if f.last_now_ms == 0 || paused { 0 } else { now_ms.saturating_sub(f.last_now_ms).min(100) };
    f.last_now_ms = now_ms;
    let clock = CLOCK_MS.fetch_add(dt, Ordering::Relaxed) + dt;

    if !HAVE_JOINT.load(Ordering::Relaxed) {
        // No object yet (or not any more): the arm stays where the position has it.
        f.drag_started_ms = None;
        f.next_drag_ms = 0;
        crate::skeleton::set_smoke(true, 0.0);
        // The script thread makes the object within a few frames. If nothing came after 15 s
        // of running game, say so instead of leaving him empty-handed without a word.
        if paused || f.waiting_since_ms == 0 {
            f.waiting_since_ms = now_ms;
        } else if now_ms.saturating_sub(f.waiting_since_ms) > NO_JOINT_TIMEOUT_MS {
            drop(f);
            tracing::warn!("intimacy[420]: no joint object after {} s; giving up (420 off)", NO_JOINT_TIMEOUT_MS / 1000);
            MODE.store(false, Ordering::Relaxed);
            put_away();
            return said.or(Some("Joint: the game gave no joint (see log)"));
        }
        return said;
    }
    f.waiting_since_ms = 0;
    if f.next_drag_ms == 0 && f.drag_started_ms.is_none() {
        f.next_drag_ms = clock + FIRST_DRAG_MS;
    }
    if f.drag_started_ms.is_none() && clock >= f.next_drag_ms {
        f.drag_started_ms = Some(clock);
        f.puffs_asked = 0;
        f.fx_emitted = 0;
        f.sound_asked = false;
    }
    // Pause menu: the drag's clock stands still, and so does its sound.
    if paused && !f.was_paused {
        crate::scene_sfx::stop_once_channel(crate::scene_sfx::CH_SMOKE);
    }
    f.was_paused = paused;
    let mut weight = 0.0;
    if let Some(started) = f.drag_started_ms {
        let elapsed = clock.saturating_sub(started);
        weight = drag_weight(elapsed);
        if !f.sound_asked && elapsed >= DRAG_SOUND_MS && !paused {
            f.sound_asked = true;
            f.rng ^= f.rng << 13;
            f.rng ^= f.rng >> 7;
            f.rng ^= f.rng << 17;
            play_drag_sound(f.rng ^ now_ms);
        }
        // The breath the mod draws itself: puff after puff from his lips, along his face.
        let (fx_count, fx_alpha) = fx_plan(smoke_amount());
        let fx_due = fx_puffs_due(elapsed, fx_count);
        if fx_due > f.fx_emitted && !paused {
            if let Some(pose) = crate::skeleton::smoke_pose() {
                for _ in f.fx_emitted..fx_due {
                    f.rng ^= f.rng << 13;
                    f.rng ^= f.rng >> 7;
                    f.rng ^= f.rng << 17;
                    crate::smoke_fx::emit(pose.lips.add(pose.face.scale(0.04)), pose.face, f.rng ^ now_ms, fx_alpha);
                }
            }
            f.fx_emitted = fx_due;
        }
        let due = puffs_due(elapsed);
        if due > f.puffs_asked {
            if f.puffs_asked == 0 {
                // He breathes out: the drag is in.
                high_on_drag();
            }
            PUFFS_PENDING.fetch_add((due - f.puffs_asked) * smoke_plan(smoke_amount()).0, Ordering::Relaxed);
            f.puffs_asked = due;
        }
        if elapsed >= DRAG_TOTAL_MS {
            f.drag_started_ms = None;
            f.rng ^= f.rng << 13;
            f.rng ^= f.rng >> 7;
            f.rng ^= f.rng << 17;
            f.next_drag_ms = clock + next_drag_delay_ms(f.rng ^ now_ms);
            weight = 0.0;
        }
    }
    crate::skeleton::set_smoke(true, weight);
    said
}

/// Script thread (inside the natives-lock hook, many times per frame while there is work):
/// creates the joint, moves it to his fingers after every posed frame, makes the puffs, and
/// removes it when it is no longer wanted.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    let b = base();
    if b == 0 {
        return;
    }
    let Ok(mut guard) = SCRIPT.try_lock() else { return };
    let s: &mut Script = &mut guard;

    if !WANT.load(Ordering::Relaxed) {
        if s.cobj != 0 {
            if is_live_cobject(b, s.cobj) {
                let ok = unsafe { queue_destroy_entity_locked(s.cobj) };
                tracing::info!(
                    "intimacy[420]: joint removed (ok={ok}, moved {} times, puffs {} made / {} refused, arm misses {})",
                    s.moves,
                    s.puffs_made,
                    s.puffs_failed,
                    crate::skeleton::smoke_ik_fails()
                );
            }
            s.cobj = 0;
        }
        s.wanted_since_ms = 0;
        s.last_seq = 0;
        HAVE_JOINT.store(false, Ordering::Relaxed);
        HAS_WORK.store(false, Ordering::Release);
        return;
    }

    // Once per run of the game: are the engine calls where they are expected?
    let entries_ok = *s.entries_ok.get_or_insert_with(|| {
        let mut ok = true;
        for (name, rva, bytes) in ENTRIES {
            if !check_bytes(b + rva, bytes) {
                ok = false;
                tracing::warn!("intimacy[420]: {name} (+{rva:#x}) does not look as expected; the joint stays off");
            }
        }
        if ok {
            tracing::info!("intimacy[420]: {} engine calls verified", ENTRIES.len());
        }
        ok
    });
    if !entries_ok {
        WANT.store(false, Ordering::Relaxed);
        note("Joint: not available with this game version");
        return;
    }
    if !has_current_script_handler(b) {
        return;
    }
    if s.wanted_since_ms == 0 {
        s.wanted_since_ms = now_ms;
    }

    // The object.
    if s.cobj != 0 && !is_live_cobject(b, s.cobj) {
        tracing::info!("intimacy[420]: the joint object is gone; making a new one");
        s.cobj = 0;
        s.last_seq = 0;
        HAVE_JOINT.store(false, Ordering::Relaxed);
    }
    if s.cobj == 0 {
        if now_ms.saturating_sub(s.last_poll_ms) < 30 {
            return;
        }
        s.last_poll_ms = now_ms;
        let ready = s.request.get_or_insert_with(PropRequest::new).poll_ready(b);
        let pose = crate::skeleton::smoke_pose();
        let (Some(model_idx), Some(pose)) = (ready, pose) else {
            if now_ms.saturating_sub(s.wanted_since_ms) > 10_000 {
                tracing::warn!(
                    "intimacy[420]: no joint after 10 s (model loaded: {}, hand found: {}); giving up",
                    ready.is_some(),
                    pose.is_some()
                );
                WANT.store(false, Ordering::Relaxed);
                note(if ready.is_none() { "Joint: the game did not load the prop" } else { "Joint: his hand was not found" });
            }
            return;
        };
        let Some((_, mi)) = lookup_prop_model(b, JOINT_MODEL_KEY) else { return };
        let bb = unsafe { (rd::<[f32; 3]>(mi + MI_BB_MIN_OFF), rd::<[f32; 3]>(mi + MI_BB_MAX_OFF)) };
        let (Some(lo), Some(hi)) = bb else { return };
        let (lo, hi) = (Vec3::new(lo[0], lo[1], lo[2]), Vec3::new(hi[0], hi[1], hi[2]));
        let Some((axes, origin)) = joint_matrix(pose.grip, pose.axis, pose.side, lo, hi, turned()) else {
            tracing::warn!("intimacy[420]: the prop's box is unusable (min={lo:?} max={hi:?})");
            WANT.store(false, Ordering::Relaxed);
            note("Joint: the prop could not be placed");
            return;
        };
        let ped = crate::skeleton::actor_world_transform(0).map_or(0, |(ped, _, _)| ped);
        let interior = if is_ped_live(ped) {
            match unsafe { rd::<u32>(ped + ENT_INTERIOR_LOC_OFF) } {
                Some(0) | None => NO_INTERIOR,
                Some(loc) => loc,
            }
        } else {
            NO_INTERIOR
        };
        let Some(cobj) = (unsafe { create_joint(b, model_idx, axes, origin, interior) }) else {
            tracing::warn!("intimacy[420]: the game did not create the joint object");
            WANT.store(false, Ordering::Relaxed);
            note("Joint: the game did not create the prop");
            return;
        };
        let (li, len) = long_axis(lo, hi);
        let key_ok = unsafe { rd::<usize>(cobj + ENT_MODEL_INFO_OFF) } == Some(mi);
        tracing::info!(
            "intimacy[420]: joint created {cobj:#x} (model {model_idx}, model info matches: {key_ok}, interior {interior:#010x}, box min=({:.3},{:.3},{:.3}) max=({:.3},{:.3},{:.3}), long axis {} = {:.3} m, turned={})",
            lo.x, lo.y, lo.z, hi.x, hi.y, hi.z,
            ["X", "Y", "Z"][li],
            len,
            turned()
        );
        s.cobj = cobj;
        s.bb = Some((lo, hi));
        s.last_seq = pose.seq;
        s.moves = 0;
        s.puffs_made = 0;
        s.puffs_failed = 0;
        HAVE_JOINT.store(true, Ordering::Relaxed);
        if !s.ptfx_requested {
            let request: extern "win64" fn(u32) = unsafe { std::mem::transmute(b + RVA_REQ_NAMED_PTFX) };
            request(joaat32(PTFX_ASSET));
            s.ptfx_requested = true;
        }
        return;
    }

    // Follow his fingers.
    let Some(pose): Option<SmokePose> = crate::skeleton::smoke_pose() else { return };
    if pose.seq != s.last_seq {
        s.last_seq = pose.seq;
        if let Some((lo, hi)) = s.bb {
            if let Some((axes, origin)) = joint_matrix(pose.grip, pose.axis, pose.side, lo, hi, turned()) {
                unsafe { set_joint_matrix(b, s.cobj, axes, origin) };
                s.moves += 1;
            }
        }
    }

    // His breath of smoke.
    if PUFFS_PENDING.load(Ordering::Relaxed) > 0 {
        if !s.ptfx_loaded {
            let loaded: extern "win64" fn(u32) -> u8 = unsafe { std::mem::transmute(b + RVA_HAS_NAMED_PTFX) };
            s.ptfx_loaded = loaded(joaat32(PTFX_ASSET)) != 0;
        }
        PUFFS_PENDING.fetch_sub(1, Ordering::Relaxed);
        if s.ptfx_loaded {
            let at = pose.lips.add(pose.face.scale(0.05));
            if unsafe { smoke_puff(b, at, smoke_plan(smoke_amount()).1.max(0.16)) } {
                s.puffs_made += 1;
            } else {
                s.puffs_failed += 1;
            }
        } else {
            s.puffs_failed += 1;
        }
        if s.puffs_made + s.puffs_failed == 1 {
            tracing::info!(
                "intimacy[420]: first breath of smoke: effects loaded={}, started={}",
                s.ptfx_loaded,
                s.puffs_made == 1
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3, eps: f32) -> bool {
        a.sub(b).len_sq().sqrt() < eps
    }

    #[test]
    fn the_model_key_is_the_games_hash_of_the_name() {
        // Two keys this repository knows from the game's files.
        assert_eq!(model_key("prop_am_chainsaw_01a"), 0xCBDE_FCAE_0147_919B);
        assert_eq!(model_key("prop_am_bed_twin_03a"), 0xCBDE_31F1_588F_3ECD);
        assert_eq!(model_key(JOINT_MODEL_NAME), JOINT_MODEL_KEY);
        // Every tail length of the hash is exercised (0..15 bytes after the 16-byte blocks).
        let keys: Vec<u64> = (0..40).map(|n| model_key(&"abcdefghijklmnopqrstuvwxyz0123456789_-+*"[..n])).collect();
        for (i, a) in keys.iter().enumerate() {
            assert!(keys[i + 1..].iter().all(|b| b != a), "length {i} collides");
        }
    }

    #[test]
    fn every_engine_call_is_listed_once_with_entry_bytes() {
        for (i, (name, rva, bytes)) in ENTRIES.iter().enumerate() {
            assert!(bytes.len() >= 8, "{name}");
            assert!(ENTRIES[i + 1..].iter().all(|(n, r, _)| n != name && r != rva), "{name} is listed twice");
        }
        assert_eq!(ENTRIES.len(), 11);
    }

    #[test]
    fn the_joint_lies_along_the_fingers_axis_with_its_mouth_end_out_of_the_palm() {
        let grip = Vec3::new(10.0, -4.0, 2.0);
        let axis = Vec3::new(0.3, -0.5, 0.8).normalize();
        let side = Vec3::new(0.0, 1.0, 0.0);
        // Boxes with the long side on each axis, and one whose origin is not in the middle.
        let boxes = [
            (Vec3::new(-0.04, -0.004, -0.004), Vec3::new(0.04, 0.004, 0.004)),
            (Vec3::new(-0.004, -0.04, -0.004), Vec3::new(0.004, 0.04, 0.004)),
            (Vec3::new(-0.004, -0.004, -0.04), Vec3::new(0.004, 0.004, 0.04)),
            (Vec3::new(-0.003, 0.0, -0.005), Vec3::new(0.005, 0.07, 0.003)),
        ];
        for (lo, hi) in boxes {
            for turned in [false, true] {
                let (axes, origin) = joint_matrix(grip, axis, side, lo, hi, turned).expect("placed");
                let world = |m: Vec3| origin.add(axes[0].scale(m.x)).add(axes[1].scale(m.y)).add(axes[2].scale(m.z));
                // A proper rotation: unit axes, right-handed.
                for a in axes {
                    assert!((a.len_sq() - 1.0).abs() < 1e-4);
                }
                assert!(close(axes[0].cross(axes[1]), axes[2], 1e-4), "{lo:?} turned={turned}");
                let (li, len) = long_axis(lo, hi);
                let centre = lo.add(hi).scale(0.5);
                let end = |s: f32| match li {
                    0 => Vec3::new(centre.x + s * len * 0.5, centre.y, centre.z),
                    1 => Vec3::new(centre.x, centre.y + s * len * 0.5, centre.z),
                    _ => Vec3::new(centre.x, centre.y, centre.z + s * len * 0.5),
                };
                let (mouth_end, burning_end) = if turned { (end(1.0), end(-1.0)) } else { (end(-1.0), end(1.0)) };
                assert!(close(world(mouth_end), grip.sub(axis.scale(SMOKE_MOUTH_END_M)), 1e-4), "{lo:?} turned={turned}");
                assert!(close(world(burning_end), grip.add(axis.scale(len - SMOKE_MOUTH_END_M)), 1e-4), "{lo:?} turned={turned}");
            }
        }
        // A very short prop is held near its middle, never past its end.
        let (lo, hi) = (Vec3::new(-0.01, -0.002, -0.002), Vec3::new(0.01, 0.002, 0.002));
        let (axes, origin) = joint_matrix(grip, axis, side, lo, hi, false).unwrap();
        assert!(close(origin.add(axes[0].scale(-0.01)), grip.sub(axis.scale(0.009)), 1e-4));
        // `side` along the joint still gives a matrix; nonsense input gives none.
        assert!(joint_matrix(grip, axis, axis, boxes[0].0, boxes[0].1, false).is_some());
        assert!(joint_matrix(grip, Vec3::ZERO, side, boxes[0].0, boxes[0].1, false).is_none());
        assert!(joint_matrix(grip, axis, side, Vec3::ZERO, Vec3::ZERO, false).is_none());
        assert!(joint_matrix(Vec3::new(f32::NAN, 0.0, 0.0), axis, side, boxes[0].0, boxes[0].1, false).is_none());
    }

    #[test]
    fn a_drag_goes_up_holds_comes_down_and_breathes_out() {
        assert_eq!(drag_weight(0), 0.0);
        assert!(drag_weight(DRAG_RAISE_MS / 2) > 0.4 && drag_weight(DRAG_RAISE_MS / 2) < 0.6);
        assert_eq!(drag_weight(DRAG_RAISE_MS), 1.0);
        assert_eq!(drag_weight(DRAG_RAISE_MS + DRAG_HOLD_MS - 1), 1.0);
        assert!(drag_weight(DRAG_RAISE_MS + DRAG_HOLD_MS + DRAG_LOWER_MS / 2) < 0.6);
        assert_eq!(drag_weight(DRAG_RAISE_MS + DRAG_HOLD_MS + DRAG_LOWER_MS), 0.0);
        assert_eq!(drag_weight(DRAG_TOTAL_MS + 5_000), 0.0);
        // Never jumps: 10 ms steps change the weight by little.
        let mut last = 0.0;
        for t in (0..=DRAG_TOTAL_MS).step_by(10) {
            let w = drag_weight(t);
            assert!((0.0..=1.0).contains(&w) && (w - last).abs() < 0.03, "t={t}");
            last = w;
        }
        // The smoke comes while the hand goes down and after, never while the joint is at the lips.
        assert_eq!(puffs_due(DRAG_RAISE_MS + DRAG_HOLD_MS), 0);
        assert_eq!(puffs_due(DRAG_PUFFS_MS[0]), 1);
        assert_eq!(puffs_due(DRAG_TOTAL_MS), 3);
        assert!(DRAG_PUFFS_MS[0] > DRAG_RAISE_MS + DRAG_HOLD_MS && DRAG_PUFFS_MS[2] < DRAG_TOTAL_MS);
        assert!(DRAG_TOTAL_MS >= DRAG_RAISE_MS + DRAG_HOLD_MS + DRAG_LOWER_MS);
        // 5-10 s between two drags (2.6.0), the whole range used.
        for roll in [0u64, 1, 4_999, 5_000, 5_001, 16_001, u64::MAX] {
            assert!((5_000..=10_000).contains(&next_drag_delay_ms(roll)));
        }
        assert_eq!((next_drag_delay_ms(0), next_drag_delay_ms(5_000)), (5_000, 10_000));
    }

    #[test]
    fn the_drag_sound_starts_before_the_breath_of_smoke_and_never_repeats_at_once() {
        // It starts while the joint goes up, so the pull is heard with the joint at his lips
        // and the breath out with the smoke.
        assert!(DRAG_SOUND_MS < DRAG_RAISE_MS && DRAG_SOUND_MS + 1_500 < DRAG_PUFFS_MS[0]);
        assert_eq!(pick_drag_sound(0, None, 7), None);
        assert_eq!(pick_drag_sound(1, Some(0), 7), Some(0), "a single file is played every time");
        for roll in 0..200u64 {
            for last in 0..5 {
                let next = pick_drag_sound(5, Some(last), roll.wrapping_mul(0x9E37_79B9)).unwrap();
                assert!(next < 5 && next != last);
            }
        }
        let firsts: std::collections::BTreeSet<usize> = (0..100u64).filter_map(|r| pick_drag_sound(5, None, r)).collect();
        assert_eq!(firsts.len(), 5, "every file comes up");
        assert_eq!(drag_sound_gain(65, false), 0.65);
        assert_eq!(drag_sound_gain(65, true), 0.0, "muted with the scene sounds");
        assert_eq!(drag_sound_gain(400, false), 1.0);
        // The five shipped sounds: readable WAVs of 3 to 6 seconds that the mixer can decode.
        let dir = DRAG_SOUND_DIR.iter().fold(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds"), |p, s| p.join(s));
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        assert_eq!(files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), ["01.wav", "02.wav", "03.wav", "04.wav", "05.wav"]);
        for f in files {
            let bytes = std::fs::read(&f).unwrap();
            let info = crate::voice_pack::parse_wav(&bytes, bytes.len()).unwrap();
            assert_eq!((info.channels, info.rate, info.bits), (1, 22_050, 16), "{}", f.display());
            assert!((3_000..=6_000).contains(&info.duration_ms()), "{}: {} ms", f.display(), info.duration_ms());
            let samples = crate::scene_sfx::decode_loop(&bytes, 100).unwrap();
            let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!((8_000..=20_000).contains(&peak), "{}: peak {peak}", f.display());
        }
    }

    #[test]
    fn the_key_gives_the_joint_and_takes_it_away() {
        // One test owns the module's switches (they are process-wide).
        set_enabled(true);
        on_scene_stop();
        assert_eq!(on_key(false), "Joint: only in Jason's scenes");
        assert!(!active() && !mode_on());
        assert_eq!(on_key(true), KEY_ON_TEXT);
        assert!(active() && has_script_work() && mode_on());
        // No object yet: the arm stays down and no drag starts.
        assert_eq!(tick_frame(1_000, true, false), None);
        assert_eq!(PUFFS_PENDING.load(Ordering::Relaxed), 0);
        assert_eq!(on_key(true), KEY_OFF_TEXT);
        assert!(!active() && !mode_on());
        // The scene's end takes the joint away (420 stays on), and so does switching the feature off.
        assert_eq!(on_key(true), KEY_ON_TEXT);
        assert_eq!(tick_frame(2_000, false, false), None);
        assert!(!active() && mode_on());
        // 420 on, joint gone (scene over, or it failed): the key lights it again.
        assert_eq!(on_key(true), KEY_ON_TEXT);
        set_enabled(false);
        assert!(!active() && !mode_on());
        // No object within 15 s of running game: he is told, the joint is no longer wanted, 420 is off.
        set_enabled(true);
        assert_eq!(on_key(true), KEY_ON_TEXT);
        assert_eq!(tick_frame(3_000, true, false), None);
        assert_eq!(tick_frame(3_000 + NO_JOINT_TIMEOUT_MS, true, false), None);
        // A pause does not count.
        assert_eq!(tick_frame(60_000, true, true), None);
        assert_eq!(tick_frame(60_000 + NO_JOINT_TIMEOUT_MS, true, false), None);
        assert!(active());
        assert_eq!(tick_frame(60_001 + NO_JOINT_TIMEOUT_MS, true, false), Some("Joint: the game gave no joint (see log)"));
        assert!(!active() && !mode_on());
        set_enabled(false);
        assert_eq!(on_key(true), "420 is off (Mod Settings)");
        assert!(!active());
        set_enabled(true);

        // 420 stays on across scenes (2.6.0): the next scene of Jason's lights the joint by itself,
        // once per scene; not in Lucia's scenes, not without a scene.
        on_scene_stop();
        assert_eq!(on_key(true), KEY_ON_TEXT);
        on_scene_stop();
        assert!(!active() && mode_on());
        auto_light(true, false);
        assert!(!active(), "not in Lucia's scenes");
        auto_light(false, true);
        assert!(!active(), "not without a scene");
        auto_light(true, true);
        assert!(active());
        // Switched off with the key: the next scene does not light it.
        assert_eq!(on_key(true), KEY_OFF_TEXT);
        on_scene_stop();
        auto_light(true, true);
        assert!(!active() && !mode_on());
        // A joint that went away within a scene (the game would not give one) is not asked for again
        // in that scene; the next scene tries again.
        assert_eq!(on_key(true), KEY_ON_TEXT);
        put_away();
        auto_light(true, true);
        assert!(!active());
        on_scene_stop();
        auto_light(true, true);
        assert!(active());
        // The feature switched off in the menu: 420 is off too.
        set_enabled(false);
        assert!(!active() && !mode_on());
        set_enabled(true);
        on_scene_stop();

        // With the object in the world a drag runs on the frame clock and asks for three puffs.
        assert_eq!(on_key(true), KEY_ON_TEXT);
        HAVE_JOINT.store(true, Ordering::Relaxed);
        let mut now = 10_000;
        tick_frame(now, true, false);
        let mut peak: f32 = 0.0;
        let mut paused_checked = false;
        for _ in 0..400 {
            now += 16;
            tick_frame(now, true, false);
            let w = crate::skeleton::smoke_weight_for_tests();
            peak = peak.max(w);
            if w > 0.99 && !paused_checked {
                // A paused game holds the drag where it is, however long the pause.
                paused_checked = true;
                tick_frame(now + 60_000, true, true);
                now += 60_000;
                assert!(crate::skeleton::smoke_weight_for_tests() > 0.99);
            }
        }
        assert!(peak > 0.99, "the arm reached the mouth");
        assert!(paused_checked);
        assert_eq!(PUFFS_PENDING.load(Ordering::Relaxed), 3 * smoke_plan(SMOKE_DEFAULT).0);
        assert_eq!(smoke_amount(), SMOKE_DEFAULT);
        // Without ViceHook (as in this test) nobody can make him high: the level stays at zero.
        assert_eq!(high_wanted(), None);
        // One drag: its sound was asked for exactly once.
        assert_eq!(DRAG_SOUNDS_ASKED.load(Ordering::Relaxed), 1);
        assert_eq!(crate::skeleton::smoke_weight_for_tests(), 0.0, "the arm is down again");
        HAVE_JOINT.store(false, Ordering::Relaxed);
        on_scene_stop();
        assert_eq!(PUFFS_PENDING.load(Ordering::Relaxed), 0);
        assert!(!active());
    }

    #[test]
    fn the_drawn_breath_comes_puff_after_puff_while_he_breathes_out() {
        // Off: nothing. Every step up: more puffs and denser ones.
        assert_eq!(fx_plan(0), (0, 0.0));
        for a in 1..=3u32 {
            assert!(fx_plan(a).0 > fx_plan(a - 1).0 && fx_plan(a).1 > fx_plan(a - 1).1);
            assert!(fx_plan(a).1 <= 0.7);
        }
        assert_eq!(fx_plan(9), fx_plan(3));
        // Nothing before he breathes out; the first puff with the first breath; all of them by
        // the end; never more; and the breath ends before the arm is down.
        let n = fx_plan(SMOKE_DEFAULT).0;
        assert_eq!(fx_puffs_due(EXHALE_MS[0] - 1, n), 0);
        assert_eq!(fx_puffs_due(EXHALE_MS[0], n), 1);
        assert_eq!(fx_puffs_due(EXHALE_MS[1], n), n);
        assert_eq!(fx_puffs_due(DRAG_TOTAL_MS + 5_000, n), n);
        assert!((EXHALE_MS[0]..=EXHALE_MS[1]).all(|t| fx_puffs_due(t, n) >= fx_puffs_due(t.saturating_sub(1), n)));
        let half = fx_puffs_due((EXHALE_MS[0] + EXHALE_MS[1]) / 2, n);
        assert!(half > n / 3 && half < n, "spread over the breath, not all at once ({half} of {n})");
        assert_eq!(fx_puffs_due(EXHALE_MS[1], 0), 0);
        assert!(EXHALE_MS[0] == DRAG_PUFFS_MS[0] && EXHALE_MS[1] < DRAG_TOTAL_MS);
    }

    #[test]
    fn the_smoke_setting_goes_from_nothing_to_thick_clouds() {
        assert_eq!(SMOKE_LABELS, ["Off", "Light", "Normal", "Thick"]);
        assert_eq!(SMOKE_LABELS[SMOKE_DEFAULT as usize], "Normal");
        // Off: no puff at all. Light: the small breath of v1.0.2.
        assert_eq!(smoke_plan(0), (0, 0.0));
        assert_eq!(smoke_plan(1), (1, 0.16));
        // Every step up is more smoke: bigger puffs, and at the top twice as many.
        let amount = |a: u32| smoke_plan(a).0 as f32 * smoke_plan(a).1;
        assert!(amount(1) < amount(2) && amount(2) < amount(3));
        assert_eq!(smoke_plan(3).0, 2);
        assert_eq!(smoke_plan(9), smoke_plan(3), "anything above the list is the top");
    }

    #[test]
    fn every_drag_makes_him_higher_up_to_the_setting_and_it_wears_off_afterwards() {
        assert_eq!(HIGH_LABELS, ["Off", "Light", "Medium", "Strong"]);
        assert_eq!(HIGH_LABELS[HIGH_DEFAULT as usize], "Medium");
        // Off: never anything.
        assert_eq!(high_after_drag(0.0, 0), 0.0);
        assert_eq!(high_after_drag(0.4, 0), 0.0, "switched off while high: sober at once");
        // Each setting: a drag adds its share, up to its top, and a stronger setting is stronger.
        for setting in 1..=3u32 {
            let (per_drag, cap) = high_plan(setting);
            assert!(per_drag > 0.0 && cap <= 1.0 && per_drag < cap);
            let mut level = 0.0;
            let mut drags = 0;
            while level < cap - 1e-6 {
                let next = high_after_drag(level, setting);
                assert!(next > level && next <= cap + 1e-6);
                level = next;
                drags += 1;
                assert!(drags < 20);
            }
            assert!(drags >= 4, "{}: not at the top after a drag or two", HIGH_LABELS[setting as usize]);
            assert_eq!(high_after_drag(level, setting), cap, "the top is the top");
            if setting > 1 {
                assert!(high_plan(setting).0 > high_plan(setting - 1).0 && cap > high_plan(setting - 1).1);
            }
        }
        // A lower setting while he is higher than it allows: down to its top.
        assert_eq!(high_after_drag(0.8, 1), high_plan(1).1);
    }

    #[test]
    fn everything_wears_off_within_the_chosen_time_and_is_gone() {
        assert_eq!(FADE_LABELS, ["30 s", "45 s", "60 s"]);
        assert_eq!(FADE_SECONDS, [30.0, 45.0, 60.0]);
        assert_eq!(FADE_LABELS[FADE_DEFAULT as usize], "45 s");
        // An even fade from the level the joint was put away at, to exactly zero.
        assert_eq!(high_fade_level(0.8, 0, 45.0), 0.8);
        assert!((high_fade_level(0.8, 22_500, 45.0) - 0.4).abs() < 1e-4);
        assert_eq!(high_fade_level(0.8, 45_000, 45.0), 0.0);
        assert_eq!(high_fade_level(0.8, 600_000, 45.0), 0.0);
        // Frame by frame (60 fps), every setting and every level, also the smallest one: sober
        // after the chosen time, never earlier than a moment before it, never rising on the way.
        for &fade_s in &FADE_SECONDS {
            for start in [60u32, 100, 250, 500, 850] {
                let (mut milli, mut from, mut elapsed) = (start, 0u32, 0u64);
                let mut frames = 0u64;
                while milli > 0 {
                    let (m, f, e) = high_wear_off(milli, from, elapsed, 16, false, fade_s);
                    assert!(m <= milli, "the level rose");
                    (milli, from, elapsed) = (m, f, e);
                    frames += 1;
                    assert!(frames < 10_000, "never sober (start {start}, {fade_s} s)");
                }
                let took_s = frames as f32 * 0.016;
                assert!(took_s <= fade_s + 0.05 && took_s >= fade_s * 0.97, "start {start}: {took_s} s of {fade_s} s");
                assert_eq!((from, elapsed), (0, 0), "ready for the next joint");
            }
        }
        // While he smokes the level holds and no wear-off has begun; a drag in between starts it anew.
        assert_eq!(high_wear_off(500, 0, 0, 16, true, 45.0), (500, 0, 0));
        assert_eq!(high_wear_off(500, 500, 20_000, 16, true, 45.0), (500, 0, 0));
        // Sober: nothing to do.
        assert_eq!(high_wear_off(0, 0, 0, 16, false, 45.0), (0, 0, 0));
        // The "High" setting lowered the level on the way: it is not raised again.
        let (m, _, _) = high_wear_off(100, 800, 1_000, 16, false, 45.0);
        assert_eq!(m, 100);
        // The picture effects: none when sober or switched off; stronger with the setting and the high.
        assert_eq!(SCREEN_LABELS[SCREEN_DEFAULT as usize], "Medium");
        assert_eq!(COLOUR_LABELS[COLOUR_DEFAULT as usize], "Rainbow");
        assert_eq!(screen_fx_strength(1.0, 0), 0.0);
        assert_eq!(screen_fx_strength(0.0, 3), 0.0);
        assert!(screen_fx_strength(1.0, 1) < screen_fx_strength(1.0, 2) && screen_fx_strength(1.0, 2) < screen_fx_strength(1.0, 3));
        assert!(screen_fx_strength(0.5, 2) < screen_fx_strength(1.0, 2));
        assert_eq!(screen_fx_strength(7.0, 9), SCREEN_FACTOR[3]);
        // The three new selectors are read from the settings file like the old ones.
        let text = "smoke_fade = 2\r\nsmoke_screen = 3\r\nsmoke_colours = 1\r\n";
        assert_eq!((parse_level(text, "smoke_fade"), parse_level(text, "smoke_screen"), parse_level(text, "smoke_colours")), (Some(2), Some(3), Some(1)));
    }

    #[test]
    fn the_two_selectors_are_read_from_the_settings_file() {
        let text = "; smoke_amount = 0..3 (comment)\r\nvolume = 80\r\nsmoke_amount = 3\r\nSmoke_High = 1\r\n";
        assert_eq!(parse_level(text, "smoke_amount"), Some(3));
        assert_eq!(parse_level(text, "smoke_high"), Some(1));
        assert_eq!(parse_level("smoke_amount = 9", "smoke_amount"), Some(3), "above the list: the top");
        assert_eq!(parse_level("smoke_amount = thick", "smoke_amount"), None);
        assert_eq!(parse_level("volume = 80\r\n", "smoke_high"), None, "an older file: the default stays");
        assert_eq!(parse_level("smoke_high_extra = 2", "smoke_high"), None);
        // What the fiber is asked to hold: nothing while sober, else steps of 0.02.
        for (milli, want) in [(0u32, None), (9, None), (10, Some(0.02f32)), (100, Some(0.10)), (505, Some(0.50)), (850, Some(0.86))] {
            let step = (milli + 10) / 20;
            let got = (step > 0).then(|| step as f32 * 0.02);
            match (got, want) {
                (None, None) => {}
                (Some(g), Some(w)) => assert!((g - w).abs() < 1e-6, "{milli}: {g} vs {w}"),
                other => panic!("{milli}: {other:?}"),
            }
        }
    }
}

#[cfg(test)]
mod weed_fx_tests {
    use super::*;

    #[test]
    fn the_games_weed_effect_follows_the_high() {
        assert_eq!(weed_fx_strength(0.0), 0.0);
        assert_eq!(weed_fx_strength(WEED_FX_FULL_AT), 1.0);
        assert_eq!(weed_fx_strength(0.85), 1.0, "never above full");
        // Every "High" setting shows it: Light a little, Medium clearly, Strong fully.
        let at_cap = |s: u32| weed_fx_strength(high_plan(s).1);
        assert!(at_cap(1) > 0.3 && at_cap(1) < at_cap(2) && at_cap(2) < at_cap(3) && at_cap(3) == 1.0);
        // One drag of Medium is already noticeable.
        assert!(weed_fx_strength(high_plan(2).0) > 0.1);
        assert_eq!(WEED_FX_NAME, "Consume_Weed");
    }
}
