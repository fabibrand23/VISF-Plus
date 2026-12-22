//! the Xbox title Paired Animation Framework & Mandy Sink Mission (`COM_KBOS_NEIGHB`) Scene Mod.
//!
//! Opt-in via Mod Settings -> "VISF+" tab (`intimacy.enabled` in `mods.ini`) or `BBC_MOD_INTIMACY=1`.
//! Zero edits to `apps/larp`; every target RVA prologue is verified offline and checked at startup
//! before placing any detour (`3/3 hooks placed`).
//!
//! Controls while active (foreground game window only):
//! - `F7`: Accept Mandy during the `COM_KBOS_NEIGHB` post-sink bedroom window (replaces vanilla rejection)
//! - `F8`: Replay / dev trigger with nearby Mandy (or nearest live ped) without replaying the sink minigame
//! - `]` / `[` (or `PageUp` / `PageDown`): Next / Previous animation stage (0.35 s smooth cross-fade)
//! - `+` / `-`: Playback speed up / down (`0.4x`..`2.5x`)
//! - `F6`: Cycle scene camera (`Free Orbit` -> `Jason POV` -> `Cinematic Close-Up`)
//! - `I/J/K/L` + `O/P`: Orbit camera pitch/yaw/zoom; in `Jason POV` they (and the right stick / mouse) turn his view
//! - `F9`: Cycle actor undress level (`Clothed` / `Top Off` / `Full Strip`)
//! - `Numpad 4/6/8/2/7/9`: Nudge active actor X/Y/Z alignment; `Numpad 0`: toggle actor 0/1; `Numpad 5`: reset offset
//! - `Numpad 1` / `Numpad 3`: Adjust Jason's erection angle down / up (`-35..+45 deg`)
//! - `F10` or `Backspace`: End scene cleanly, restore outfits & camera, hand mission back cleanly

mod audio;
mod audio_out;
mod bootycall;
mod camera;
mod climax;
mod clothes_choice;
mod clothes_cycle;
mod clothes_draw;
mod clothes_data;
mod clothes_lucia;
mod clothes_saved;
mod club_clear;
mod club_dancers;
mod companion_talk;
mod extra_girl;
mod dualsense;
mod escort;
mod face;
mod flashlight;
mod fappages;
mod female_skin_table;
mod flirt;
mod furniture;
mod furniture_catalog;
mod gamepad;
mod hud;
mod item_info;
mod haptics;
mod keybinds;
mod listener;
mod lucia_look;
mod mandy_sink;
mod math;
mod mouse;
mod native_ui;
mod pack;
mod partner_swap;
mod pole_npc;
mod pester;
mod phone;
mod prompt;
mod rva;
mod scene_sfx;
mod skeleton;
mod smoke;
mod smoke_fx;
mod twin_items;
mod strip_club;
mod undress;
mod voice_pack;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_E, VK_F, VK_RETURN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WindowFromPoint,
};

use crate::math::Vec3;
use crate::pack::{AnimPack, StripLevel};
use crate::rva::{
    BASE, ENTRY_AI_TASK_UPDATE, ENTRY_ANIM_DIR_UPDATE_MOTION, ENTRY_ANIM_SCENE_ENTITY_STAGE,
    ENTRY_ANIM_SCENE_EVENTS_STAGE, ENTRY_ANIM_SCENE_MGR_UPDATE, ENTRY_ANIM_SCENE_UPDATE_STAGE, ENTRY_AUD_SPEECH_PLAY,
    ENTRY_AUDIO_UNPAUSE, ENTRY_CAN_PED_BE_DELETED, ENTRY_COMPUTE_SPEECH_TIMER_ID, ENTRY_CONV_DIR_UPDATE,
    ENTRY_CR_EXPR_PROCESS_ALL,
    ENTRY_CR_SKELETON_POSE_UPDATE, ENTRY_CR_SKELETON_UPDATE, ENTRY_DESTROY_PED, ENTRY_DESTROY_VEHICLE,
    ENTRY_ENTITY_SET_POSITION, ENTRY_EVERY_FRAME_STREAM,
    ENTRY_NATIVE_GET_GAME_TIMER_SECS, ENTRY_NATIVE_SIMPLE_TIMER, ENTRY_PED_SET_MATRIX, ENTRY_PROPAGATE_FRAME,
    ENTRY_QUEUE_DESTROY_ENTITY,
    ENTRY_SCR_FIBER_DRAIN, ENTRY_SCR_UPDATE_ALL, ENTRY_SECMO_INIT_NODE_FLAGS, ENTRY_SECMO_SYNC_NODE_FLAGS,
    ENTRY_SMH_BUILD_SIM_DISPATCH, ENTRY_SMH_UPDATE_BBOX, ENTRY_STOP_LIVE_SPEECH,
    ENTRY_UI_DATAMODEL_PATH_CANONICALIZE, ENTRY_UI_DATAMODEL_PUSH_PROP, ENTRY_UI_EVENT_BUS_DISPATCH,
    ENTRY_UI_ITEM_CREATOR_COLL_CHANGED, ENTRY_UI_ITEM_CREATOR_FULL_REFRESH, ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH,
    ENTRY_UI_SCRIPT_EVENT_PUSH, ENTRY_UNLOCK, ENTRY_IS_JUMP_OR_CLIMB_BLOCKED,
    ENTRY_IS_POS_IN_RESTRICTED_CLIMB_ZONE, ENTRY_PROCESS_PED_BLOCKING_PUSH_OUT,
    RIP_REL_EVERY_FRAME_STREAM, RVA_AI_TASK_UPDATE, RVA_ANIM_DIR_UPDATE_MOTION, RVA_ANIM_SCENE_ENTITY_STAGE,
    RVA_ANIM_SCENE_EVENTS_STAGE, RVA_ANIM_SCENE_MGR_UPDATE, RVA_ANIM_SCENE_UPDATE_STAGE, RVA_AUD_SPEECH_PLAY,
    RVA_AUDIO_UNPAUSE, RVA_CAN_PED_BE_DELETED, RVA_COMPUTE_SPEECH_TIMER_ID, RVA_CONV_DIR_UPDATE,
    RVA_CR_EXPR_PROCESS_ALL,
    RVA_CR_SKELETON_POSE_UPDATE, RVA_CR_SKELETON_UPDATE, RVA_DESTROY_PED, RVA_DESTROY_VEHICLE,
    RVA_ENTITY_SET_POSITION, RVA_EVERY_FRAME_STREAM,
    RVA_NATIVE_GET_FRAME_COUNT, RVA_NATIVE_GET_GAME_TIMER, RVA_NATIVE_GET_GAME_TIMER_SECS,
    RVA_NATIVE_GET_UNSCALED_TIMER, RVA_PED_SET_MATRIX, RVA_PROPAGATE_FRAME, RVA_QUEUE_DESTROY_ENTITY,
    RVA_SCR_FIBER_DRAIN, RVA_SCR_UPDATE_ALL,
    RVA_SECMO_INIT_NODE_FLAGS, RVA_SECMO_SYNC_NODE_FLAGS, RVA_SMH_BUILD_SIM_DISPATCH, RVA_SMH_UPDATE_BBOX,
    RVA_STOP_LIVE_SPEECH, RVA_UI_DATAMODEL_PATH_CANONICALIZE, RVA_UI_DATAMODEL_PUSH_PROP, RVA_UI_EVENT_BUS_DISPATCH,
    RVA_UI_ITEM_CREATOR_COLL_CHANGED, RVA_UI_ITEM_CREATOR_FULL_REFRESH, RVA_UI_OBJ_TEMPLATE_FULL_REFRESH,
    RVA_UI_SCRIPT_EVENT_PUSH, RVA_UNLOCK, RVA_IS_JUMP_OR_CLIMB_BLOCKED,
    RVA_IS_POS_IN_RESTRICTED_CLIMB_ZONE, RVA_PROCESS_PED_BLOCKING_PUSH_OUT,
    entity_world_pos, entity_yaw, find_mandy_near, find_nearest_ped, is_mandy_ped, is_ped_live, local_player_ped,
    verify_all_entries,
};

static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
static AUTO_UNDRESS: AtomicBool = AtomicBool::new(true);
static SCENE_TOASTS: AtomicBool = AtomicBool::new(true);
/// Show the orgasm / voice buttons when a scene starts (VISF Teleport Edition).
static ORGASM_HINT: AtomicBool = AtomicBool::new(true);

/// Human-readable controller / KB+M binds for an action pair (Xbox naming: `Back` -> `View`).
fn bind_hint(pad: keybinds::PadAction, kb: keybinds::Action) -> String {
    let b = keybinds::current();
    let p = b.get_pad(pad);
    let k = b.get(kb);
    let mut parts: Vec<String> = Vec::new();
    if p.button != 0 {
        parts.push(p.format_ini().replace("Back", "View"));
    }
    if !k.is_none() {
        parts.push(k.format_ini());
    }
    if parts.is_empty() { "unbound".to_owned() } else { parts.join(" / ") }
}

fn orgasm_hint() -> String {
    bind_hint(keybinds::PadAction::Orgasm, keybinds::Action::Orgasm)
}

/// A message that the VISF HUD already shows as a row (voice, orgasm, dirty talk): only posted as
/// a native toast when the HUD is switched off.
fn toast_without_hud(title: &str, body: &str, secs: f32) {
    if !hud::enabled() {
        undress::request_toast(title, body, secs);
    }
}

/// Pure: the animation speed after one key step, on a clean multiple of 0.1 within 0.4x .. 2.5x
/// (the usual speed keys step 0.2, the fine ones 0.1).
fn stepped_speed(cur: f32, delta: f32) -> f32 {
    (((cur + delta) * 10.0).round() / 10.0).clamp(0.4, 2.5)
}

/// The long-orgasm combo (controller default LB + left stick) must stay pressed this long.
const LONG_ORGASM_HOLD_MS: u64 = 700;
/// `hold_step` state of that combo.
static LONG_HOLD_SINCE_MS: AtomicU64 = AtomicU64::new(0);
static GROUP_DISMISS_SINCE: AtomicU64 = AtomicU64::new(0);

fn group_dismiss_step(available: bool, pad: &gamepad::PadState, group: keybinds::PadBind, since: u64, now: u64) -> (bool, u64) {
    let held = available && pad.held(group.modifier | group.button)
        && (since != 0 || pad.bind_pressed_ex(group.modifier, group.button, 0));
    hold_step(held, since, now)
}

/// Pure: a combo that fires once when it has been held `LONG_ORGASM_HOLD_MS`. `since`: 0 = not
/// held, `u64::MAX` = held and already fired, else when the hold began. Returns (fire, new `since`).
fn hold_step(held: bool, since: u64, now_ms: u64) -> (bool, u64) {
    match (held, since) {
        (false, _) => (false, 0),
        (true, 0) => (false, now_ms.max(1)),
        (true, u64::MAX) => (false, u64::MAX),
        (true, s) if now_ms.saturating_sub(s) >= LONG_ORGASM_HOLD_MS => (true, u64::MAX),
        (true, s) => (false, s),
    }
}

/// Position and speed of the running scene for the HUD (`None` when no scene runs).
pub(crate) fn hud_scene_info() -> Option<hud::SceneInfo> {
    let (pack_idx, stage_idx, speed, actor1) = {
        let s = SESSION.lock().ok()?;
        if !s.active {
            return None;
        }
        (s.pack_idx, s.stage_idx, s.speed, s.actor1)
    };
    let (girl, girl_changing) = partner_swap::status(actor1);
    let guard = packs().lock().ok()?;
    let p = guard.get(pack_idx).or_else(|| guard.first())?;
    let stage = p.stages.get(stage_idx)?;
    let outfit = clothes_cycle::hud_rows(actor1);
    Some(hud::SceneInfo { stage_label: stage.label.clone(), stage_idx, stage_total: p.stages.len(), speed, girl, girl_changing, outfit })
}
const HAPTICS_NAMES: &[&str] = &["Off", "Subtle", "Medium", "Strong"];
const HAPTICS_GAINS: &[f32] = &[0.0, 0.55, 0.90, 1.30];
const RUMBLE_NAMES: &[&str] = &["Off", "Low", "Medium", "High"];
const RUMBLE_SCALES: &[f32] = &[0.0, 0.32, 0.62, 1.00];
static DS_HAPTICS_CHOICE: AtomicUsize = AtomicUsize::new(2);
static PELVIS_IMPACT: Mutex<haptics::PelvisImpactTracker> =
    Mutex::new(haptics::PelvisImpactTracker::new());
static LAST_THRUST_RUMBLE_MS: AtomicU64 = AtomicU64::new(0);
static LOGGED_FIRST_THRUST_RUMBLE: AtomicBool = AtomicBool::new(false);
static RUMBLE_CHOICE: AtomicUsize = AtomicUsize::new(1); // 0=Off, 1=Low (default), 2=Medium, 3=High
static DS_TRIGGERS_ON: AtomicBool = AtomicBool::new(true);

fn apply_haptics_setting() {
    let idx = DS_HAPTICS_CHOICE
        .load(Ordering::Acquire)
        .min(HAPTICS_GAINS.len() - 1);
    haptics::set_gain(HAPTICS_GAINS[idx]);
}

/// Computes standard controller rumble intensity (`0..=255`) for all controllers (wired DualSense,
/// Bluetooth DualSense, Xbox, DualShock 4) scaled by `RUMBLE_SCALES` (`Off / Low / Medium / High`).
#[inline]
fn compute_rumble_intensity(rumble_choice: usize, base_intensity: f32) -> i32 {
    if rumble_choice == 0 || !base_intensity.is_finite() {
        return 0;
    }
    let scale = RUMBLE_SCALES[rumble_choice.min(RUMBLE_SCALES.len() - 1)];
    if scale <= 0.001 {
        return 0;
    }
    (base_intensity * scale).round().clamp(0.0, 255.0) as i32
}

/// Fires native `PAD::SET_CONTROL_SHAKE` rumble on wired DualSense, Bluetooth DualSense, Xbox, and
/// other controllers scaled by the `intimacy.rumble_level` (`Off / Low / Medium / High`) setting.
pub(crate) fn trigger_pad_rumble_fallback(duration_ms: i32, base_intensity: f32) -> i32 {
    let intensity = compute_rumble_intensity(
        RUMBLE_CHOICE.load(Ordering::Acquire),
        base_intensity,
    );
    if intensity > 0 {
        rva::set_pad_shake(0, duration_ms, intensity);
    }
    intensity
}

fn mute_dualsense_outputs() {
    haptics::set_state(false, true, 1.0, 0.0, false);
    dualsense::update_triggers(rva::base(), dualsense::IntimacyTriggerState::Off);
}
static PACKS: OnceLock<Mutex<Vec<AnimPack>>> = OnceLock::new();
static SELECTED_PACK: AtomicUsize = AtomicUsize::new(0);
static SELECTED_STAGE: AtomicUsize = AtomicUsize::new(0);
/// Which keybind block the Intimacy pause menu is showing.
/// `0` = Keyboard & Mouse, `1` = Controller. Session-only: not written to mods.ini or intimacy-keys.ini.
static DEVICE_VIEW: AtomicUsize = AtomicUsize::new(0);

fn device_view_get() -> usize {
    DEVICE_VIEW.load(Ordering::Relaxed).min(1)
}

fn device_view_set(index: usize) {
    DEVICE_VIEW.store(index.min(1), Ordering::Relaxed);
}
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_REFRESH_MS: AtomicU64 = AtomicU64::new(0);
static DIAG_FOLLOWUP_AT_MS: AtomicU64 = AtomicU64::new(0);
static POST_EXIT_DIAG_AT_MS: AtomicU64 = AtomicU64::new(0);
static POST_EXIT_PEDS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static LAST_PAD_BTN_MS: AtomicU64 = AtomicU64::new(0);
static LAST_KB_KEY_MS: AtomicU64 = AtomicU64::new(0);
/// Live last-used input device (`true` = Keyboard & Mouse, `false` = Controller) so the game's native
/// `CUiPrompt::m_controls` switches seamlessly between KB+M keycap icons and controller button icons.
static ACTIVE_INPUT_KBM: AtomicBool = AtomicBool::new(true);
/// Keyboard Numpad nudge target: `0` = Actor 0 (Jason), `1` = Actor 1 (Mandy), `2` = Whole Scene (Both).
static NUDGE_MODE: AtomicU8 = AtomicU8::new(2);

/// The VISF+ version, shown in the title bar of the HUD panel ("VISF+ v1.0.3") and in the log.
pub const VISF_PLUS_VERSION: &str = "1.0.0";
/// The Mod Settings tab of this mod (also the title of its first section, in capitals): the
/// name alone, without the version.
pub const VISF_MENU_NAME: &str = "VISF+";

const CLOTHES_BINDS: [(usize, keybinds::Action, keybinds::PadAction); 4] = [
    (clothes_choice::TOPS, keybinds::Action::ClothesTop, keybinds::PadAction::ClothesTop),
    (clothes_choice::BOTTOMS, keybinds::Action::ClothesBottom, keybinds::PadAction::ClothesBottom),
    (clothes_choice::SHOES, keybinds::Action::ClothesShoes, keybinds::PadAction::ClothesShoes),
    (clothes_choice::TATTOOS, keybinds::Action::ClothesTattoos, keybinds::PadAction::ClothesTattoos),
];

fn scene_toast(title: &str, body: &str, duration_secs: f32) {
    if SCENE_TOASTS.load(Ordering::Relaxed) {
        undress::request_toast(title, body, duration_secs);
    }
}

fn apply_scene_nudge(dxyz_world: Vec3, dyaw: f32, reset: bool, immediate_move: bool) -> bool {
    let Some((new_anchor, new_yaw, off, yaw_off)) = skeleton::nudge_scene(dxyz_world, dyaw, reset) else {
        return false;
    };
    camera::update_anchor(new_anchor, new_yaw);
    if let Ok(mut s) = SESSION.lock() {
        if s.active {
            s.anchor = new_anchor;
            s.anchor_yaw = new_yaw;
        }
    }
    for i in 0..2 {
        if let Some((ped, pos, wyaw)) = skeleton::actor_world_transform(i) {
            if immediate_move {
                undress::request_move_actor(ped, pos, wyaw);
            } else {
                undress::update_locked_target(ped, pos, wyaw);
            }
        }
    }
    if reset {
        tracing::info!("intimacy: scene position reset to ({:.2}, {:.2}, {:.2}), yaw={:.2}", new_anchor.x, new_anchor.y, new_anchor.z, new_yaw);
    } else if immediate_move {
        tracing::info!(
            "intimacy: scene offset = ({:+.2}, {:+.2}, {:+.2}), yaw={:+.1}deg",
            off.x,
            off.y,
            off.z,
            yaw_off.to_degrees()
        );
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutfitChoice {
    Auto,
    /// Mandy wears her exact bikini (`0x662d_9bf7` + `0x191c_995c`); Jason strips completely (shirt + pants off).
    MandyBikini,
    /// Both actors strip completely nude.
    FullNude,
}

static SCENE_ACTIVE: AtomicBool = AtomicBool::new(false);
/// The clothes key put the scene's woman back into her clothes (VISF+ 2.5.0: only her; Jason
/// and the girls around stay as they are). A new position, a new pack or a change of girl does
/// not undress her again until the key takes them off or the scene ends.
static HER_DRESSED: AtomicBool = AtomicBool::new(false);
/// VISF+ 3.0.3: whose clothes the next press of the clothes key changes while a girl dances on a
/// pole next to the scene: `false` the scene's woman, `true` the pole dancer (then in turn).
static CLOTHES_KEY_POLE_NEXT: AtomicBool = AtomicBool::new(false);

/// Pure (VISF+ 3.0.3): whose clothes this press changes, and whose turn the next press is.
/// Without a pole dancer it is always the scene's woman. `(pole dancer now, pole dancer next)`.
fn clothes_key_turn(pole_next: bool, pole_dancer: bool) -> (bool, bool) {
    if !pole_dancer {
        (false, false)
    } else if pole_next {
        (true, false)
    } else {
        (false, true)
    }
}

/// Pure: the level the clothes key undresses her to again: the scene's level, or completely
/// nude in a scene that undresses nobody.
pub(crate) fn clothes_key_level(scene_level: StripLevel) -> StripLevel {
    if scene_level == StripLevel::None { StripLevel::Full } else { scene_level }
}

/// Pure: the level a girl is stripped to after she was changed: the scene's level; nothing for
/// the scene's woman while the clothes key keeps her dressed (the girls around are not hers to keep).
fn strip_after_change(who: partner_swap::Who, scene_level: StripLevel, her_dressed: bool) -> StripLevel {
    if who == partner_swap::Who::Partner && her_dressed { StripLevel::None } else { scene_level }
}
/// `now_ms()` when the running (or last) scene started.
static SCENE_STARTED_MS: AtomicU64 = AtomicU64::new(0);
/// The player must have been in a scene this long for her after-sex line when he ends it.
const AFTER_LINE_MIN_SCENE_MS: u64 = 20_000;
/// Post-press delay after tapping the End Scene combination before stopping the animation.
const USER_EXIT_DELAY_MS: u64 = 500;
static PENDING_USER_EXIT_AT_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingExitStep {
    Idle,
    Armed { exit_at_ms: u64 },
    Waiting,
    Fire,
}

/// Advances the post-press delayed scene exit countdown:
/// - When idle (`pending_exit_at_ms == 0`) and `exit_pressed` is true, arms a `USER_EXIT_DELAY_MS`
///   countdown (`500 ms`).
/// - While armed, ignores duplicate exit presses and returns `Fire` once `now_ms >= pending_exit_at_ms`.
#[inline]
fn step_pending_user_exit(now_ms: u64, pending_exit_at_ms: u64, exit_pressed: bool) -> PendingExitStep {
    if pending_exit_at_ms != 0 {
        if now_ms >= pending_exit_at_ms {
            PendingExitStep::Fire
        } else {
            PendingExitStep::Waiting
        }
    } else if exit_pressed {
        PendingExitStep::Armed {
            exit_at_ms: now_ms.saturating_add(USER_EXIT_DELAY_MS).max(1),
        }
    } else {
        PendingExitStep::Idle
    }
}

pub(crate) fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub(crate) fn is_scene_active() -> bool {
    SCENE_ACTIVE.load(Ordering::Acquire)
}

pub(crate) fn is_kbm_input_active() -> bool {
    ACTIVE_INPUT_KBM.load(Ordering::Relaxed)
}

struct SceneSession {
    active: bool,
    from_mandy_sink: bool,
    bikini_mode: bool,
    player_is_actor1: bool,
    anchor_filter: Option<&'static str>,
    car_exit: Option<((Vec3, f32), (Vec3, f32))>,
    locked_vehicle: Option<usize>,
    car_constraint: Option<furniture::CarSceneConstraint>,
    actor0: usize,
    actor1: usize,
    anchor: Vec3,
    anchor_yaw: f32,
    pack_idx: usize,
    stage_idx: usize,
    speed: f32,
    strip_level: StripLevel,
}

static SESSION: Mutex<SceneSession> = Mutex::new(SceneSession {
    active: false,
    from_mandy_sink: false,
    bikini_mode: false,
    player_is_actor1: false,
    anchor_filter: None,
    car_exit: None,
    locked_vehicle: None,
    car_constraint: None,
    actor0: 0,
    actor1: 0,
    anchor: Vec3::ZERO,
    anchor_yaw: 0.0,
    pack_idx: 0,
    stage_idx: 0,
    speed: 1.0,
    strip_level: StripLevel::None,
});

/// Role-decoupled pairing for VISF scenes:
/// - **Jason + Female Partner:** `actor0 = Jason (mr1)`, `actor1 = Partner (fr1)`, `player_is_actor1 = false`.
/// - **Lucia + Male Partner:** `actor0 = Partner (mr1)`, `actor1 = Lucia (fr1)`, `player_is_actor1 = true`.
/// Keeping `actor0 = mr1` and `actor1 = fr1` preserves all 89 existing `.panim` clips, furniture/car/wall
/// anchors, Lucia's breast/butt physics + VICBBE body morphs + `lucia_01`/`lucia_02` VOFX moans, and
/// male erection posing on the male partner!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SceneRoles {
    actor0: usize,
    actor1: usize,
    player_is_actor1: bool,
}

/// Quick start (LB + D-Pad Up): NPCs this far around the player count as "nearby". An NPC who
/// walked off after a scene is still found and brought back to the player's spot.
const QUICK_START_RADIUS_M: f32 = 25.0;
/// The booked partner (or Mandy) is taken instead of the nearest NPC when she is at most this
/// much farther away, so a passer-by or a girl brushing past never takes her place by a step.
const QUICK_START_PARTNER_EDGE_M: f32 = 1.5;

/// Pure: whom the quick start takes. `nearest`: the nearest NPC within the radius and her
/// distance; `partner`: the booked partner or Mandy and her distance (she may be farther than
/// the radius: then she is brought over, as before).
/// - Somebody is nearby: the nearest one, or the partner if she is about as near.
/// - Nobody is nearby: the partner, if there is one.
fn quick_start_partner(nearest: Option<(usize, f32)>, partner: Option<(usize, f32)>) -> Option<usize> {
    match (nearest, partner) {
        (Some((_, near_d)), Some((partner, d))) if d <= near_d + QUICK_START_PARTNER_EDGE_M => Some(partner),
        (Some((ped, _)), _) => Some(ped),
        (None, Some((partner, _))) => Some(partner),
        (None, None) => None,
    }
}

#[inline]
fn resolve_scene_roles_for(player: usize, partner: usize, player_is_lucia: bool) -> SceneRoles {
    if player_is_lucia {
        SceneRoles { actor0: partner, actor1: player, player_is_actor1: true }
    } else {
        SceneRoles { actor0: player, actor1: partner, player_is_actor1: false }
    }
}

#[inline]
fn resolve_scene_roles(player: usize, partner: usize) -> SceneRoles {
    resolve_scene_roles_for(player, partner, rva::is_lucia_ped(player))
}

struct KeyLatch {
    prev: [bool; 256],
    cur: [bool; 256],
    wheel: i32,
}

impl KeyLatch {
    const fn new() -> Self {
        Self { prev: [false; 256], cur: [false; 256], wheel: 0 }
    }

    fn clear(&mut self) {
        self.prev = [false; 256];
        self.cur = [false; 256];
        self.wheel = 0;
    }

    /// Snapshots Win32 keyboard + mouse button state once per frame (mirroring `PadState::poll`),
    /// so multiple actions sharing a modifier or key read consistent, idempotent edges.
    fn poll_frame(&mut self, wheel_delta: i32) {
        self.prev = self.cur;
        self.wheel = wheel_delta;
        self.cur[0] = false;
        for vk in 1..=254usize {
            self.cur[vk] = unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
        }
        self.cur[255] = false;
    }

    #[inline]
    fn held(&self, vk: i32) -> bool {
        if vk <= 0 || vk > 254 {
            return false;
        }
        self.cur[vk as usize]
    }

    #[inline]
    fn prev_held(&self, vk: i32) -> bool {
        if vk <= 0 || vk > 254 {
            return false;
        }
        self.prev[vk as usize]
    }

    #[inline]
    fn pressed(&self, vk: i32) -> bool {
        if vk == keybinds::VK_WHEEL_UP {
            return self.wheel > 0;
        }
        if vk == keybinds::VK_WHEEL_DOWN {
            return self.wheel < 0;
        }
        self.held(vk) && !self.prev_held(vk)
    }

    /// Modifier-aware KB+M chord rising-edge check (exact mirror of `PadState::bind_pressed_ex`):
    /// - 2-input combo (`modifier != 0`): fires on rising edge when BOTH are held (or on wheel tick while modifier is held).
    /// - Singular key/mouse/wheel (`modifier == 0`): fires ONLY when no colliding modifier in `exclude_mods` is held.
    #[inline]
    fn chord_pressed_ex(&self, chord: keybinds::KeyChord, exclude_mods: &[i32]) -> bool {
        if chord.is_none() {
            return false;
        }
        if chord.is_wheel() {
            let fired = (chord.key == keybinds::VK_WHEEL_UP && self.wheel > 0)
                || (chord.key == keybinds::VK_WHEEL_DOWN && self.wheel < 0);
            if !fired {
                return false;
            }
            if chord.modifier != 0 {
                return self.held(chord.modifier);
            }
            return !exclude_mods.iter().any(|&m| m != 0 && self.held(m));
        }
        if chord.modifier != 0 {
            let now_both = self.held(chord.modifier) && self.held(chord.key);
            let prev_both = self.prev_held(chord.modifier) && self.prev_held(chord.key);
            now_both && !prev_both
        } else {
            let excluded = exclude_mods.iter().any(|&m| m != 0 && m != chord.key && self.held(m));
            !excluded && self.held(chord.key) && !self.prev_held(chord.key)
        }
    }

    #[inline]
    fn chord_held(&self, chord: keybinds::KeyChord) -> bool {
        if chord.is_none() || chord.is_wheel() {
            return false;
        }
        if chord.modifier != 0 {
            self.held(chord.modifier) && self.held(chord.key)
        } else {
            self.held(chord.key)
        }
    }

    #[inline]
    fn action_pressed_ex(&self, b: &keybinds::Bindings, a: keybinds::Action, exclude_mods: &[i32]) -> bool {
        let kp = b.get(a);
        self.chord_pressed_ex(kp.0, exclude_mods) || self.chord_pressed_ex(kp.1, exclude_mods)
    }

    #[inline]
    fn any_vk_held(&self, vks: &[i32]) -> bool {
        vks.iter().any(|&vk| vk != 0 && self.held(vk))
    }

    #[inline]
    fn prev_any_vk_held(&self, vks: &[i32]) -> bool {
        vks.iter().any(|&vk| vk != 0 && self.prev_held(vk))
    }

    #[inline]
    fn action_held(&self, b: &keybinds::Bindings, a: keybinds::Action) -> bool {
        let kp = b.get(a);
        self.chord_held(kp.0) || self.chord_held(kp.1)
    }

    /// True if any physical keyboard key, mouse button (`LMB..Mouse5`), or scroll wheel is active.
    fn any_keyboard_key_held(&self) -> bool {
        if self.wheel != 0 {
            return true;
        }
        const RANGES: &[(i32, i32)] = &[
            (0x01, 0x02), // LMB, RMB
            (0x04, 0x06), // MMB, Mouse4, Mouse5
            (0x08, 0x09), // Backspace, Tab
            (0x0D, 0x0D), // Enter
            (0x10, 0x12), // Shift, Ctrl, Alt
            (0x1B, 0x1B), // Esc
            (0x20, 0x2E), // Space, PageUp/Down, End, Home, Arrows, Ins, Del
            (0x30, 0x39), // 0..9
            (0x41, 0x5A), // A..Z
            (0x60, 0x6F), // Numpad
            (0x70, 0x87), // F1..F24
            (0xBA, 0xC0), // OEM ; = , - . / `
            (0xDB, 0xDF), // OEM [ \ ] '
        ];
        for &(lo, hi) in RANGES {
            for vk in lo..=hi {
                if self.held(vk) {
                    return true;
                }
            }
        }
        false
    }

    #[cfg(test)]
    fn from_test_state(prev_vks: &[i32], cur_vks: &[i32], wheel: i32) -> Self {
        let mut s = Self::new();
        for &vk in prev_vks {
            if (1..=254).contains(&vk) {
                s.prev[vk as usize] = true;
            }
        }
        for &vk in cur_vks {
            if (1..=254).contains(&vk) {
                s.cur[vk as usize] = true;
            }
        }
        s.wheel = wheel;
        s
    }
}

/// True ONLY when a physical keyboard key is actively driving the native `CUiPrompt` (and NOT during
/// or right after a controller button press/release, preventing bare `Y`/`X` release-frame lag from
/// ever taking the keyboard prompt fallback).
#[inline]
fn is_kb_prompt_active(
    now_ms: u64,
    pad_now: bool,
    pad_prev: bool,
    last_pad_ms: u64,
    kb_now: bool,
    last_kb_ms: u64,
) -> bool {
    if pad_now || pad_prev {
        return false;
    }
    if last_pad_ms != 0 && now_ms.saturating_sub(last_pad_ms) < 200 {
        return false;
    }
    kb_now || (last_kb_ms != 0 && now_ms.saturating_sub(last_kb_ms) <= 150)
}

/// Suppresses `ioPad` polling while foreground keyboard/mouse keys are held (plus an 80 ms
/// release tail) so Vodka's `bindings.ini` KB+M -> GameInput synthesis never double-fires
/// controller binds or flips `ACTIVE_INPUT_KBM` while using KB+M.
#[inline]
fn should_suppress_iopad(foreground: bool, kb_any: bool, now_ms: u64, last_kb_ms: u64) -> bool {
    foreground && (kb_any || (last_kb_ms != 0 && now_ms.saturating_sub(last_kb_ms) < 80))
}

/// Decides whether the game's native `CUiPrompt` trigger for a crib slot (`0` = Spend Time, `1` = Send Home)
/// should be accepted on this frame:
/// - On keyboard (`kb_active`), allow native default `[F]`/`[Space]` only when that slot has no custom KB key.
/// - On controller with a 2-button combo (`pad_bind.modifier != 0`), allow native `CUiPrompt` ONLY when
///   `slot_pad_matched` is true (so `CUiPrompt::m_controls` holds BOTH controls and `eval_slot_down` requires
///   both simultaneously). When the modifier was stripped to keep both prompts in disjoint `CPromptSystem`
///   buckets (`slot_pad_matched == false`), return `false` so bare `Y`/`X` NEVER fires and XInput handles the combo.
/// - On controller with a singular bind (`PadBind::NONE` default or custom singular button like `Y`/`X`),
///   keep it 100% enabled unless a colliding combo modifier from the other crib prompt is currently held
///   (or was held on the previous frame), preventing any double-trigger or 1-frame release-lag leak.
#[inline]
fn should_allow_native_crib_slot(
    kb_active: bool,
    kb_custom: bool,
    pad_bind: keybinds::PadBind,
    default_pad_btn: u32,
    slot_pad_matched: bool,
    crib_mods: u32,
    pad: &gamepad::PadState,
    crib_kb_mods: &[i32],
    keys: &KeyLatch,
) -> bool {
    if kb_active {
        if kb_custom {
            return false;
        }
        return !(keys.any_vk_held(crib_kb_mods) || keys.prev_any_vk_held(crib_kb_mods));
    }
    if pad_bind.modifier != 0 {
        return slot_pad_matched;
    }
    let matched = pad_bind == keybinds::PadBind::NONE || slot_pad_matched;
    if !matched {
        return false;
    }
    let eff_btn = if pad_bind == keybinds::PadBind::NONE { default_pad_btn } else { pad_bind.button };
    let colliding_mods = crib_mods & !eff_btn;
    !(pad.any_held(colliding_mods) || pad.prev_any_held(colliding_mods))
}

static KEYS: Mutex<KeyLatch> = Mutex::new(KeyLatch::new());
static PAD: Mutex<gamepad::PadState> = Mutex::new(gamepad::PadState::new());

pub(crate) fn now_ms() -> u64 {
    START_INSTANT.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Where the game is for the player this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GameView {
    /// The game has the keyboard: every input counts.
    Front,
    /// Another program has the keyboard (a launcher, a chat, a second screen), but the game is
    /// on screen: the controller still plays the game, so it still counts; the keyboard does not.
    InView,
    /// Minimized or covered: nothing counts, sounds pause.
    Away,
}

/// Pure: `front_is_ours`: the front window belongs to the game; otherwise the game's window was
/// found, is not minimized, and its middle is not covered by another program.
fn game_view_of(front_is_ours: bool, window_found: bool, minimized: bool, middle_is_ours: bool) -> GameView {
    if front_is_ours {
        GameView::Front
    } else if window_found && !minimized && middle_is_ours {
        GameView::InView
    } else {
        GameView::Away
    }
}

/// The game's own window (found when it is not the front one), and when it was last looked for.
static GAME_HWND: AtomicUsize = AtomicUsize::new(0);
static GAME_HWND_SEARCHED_MS: AtomicU64 = AtomicU64::new(0);
static LAST_GAME_VIEW: AtomicU8 = AtomicU8::new(0);

/// `EnumWindows` callback: keeps the largest visible ordinary window of this process (overlays
/// are layered, transparent or tool windows) in the `(window, area)` pair `best` points to.
unsafe extern "system" fn pick_game_window(hwnd: HWND, best: LPARAM) -> i32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT) != 0 {
            return 1;
        }
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(hwnd, &mut r) == 0 {
            return 1;
        }
        let area = (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64;
        let best = &mut *(best as *mut (usize, i64));
        if area > best.1 {
            *best = (hwnd as usize, area);
        }
        1
    }
}

fn game_view() -> GameView {
    let view = unsafe {
        let me = GetCurrentProcessId();
        let pid_of = |hwnd: HWND| {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            pid
        };
        let fg = GetForegroundWindow();
        if !fg.is_null() && pid_of(fg) == me {
            GameView::Front
        } else {
            let mut hwnd = GAME_HWND.load(Ordering::Relaxed) as HWND;
            if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || pid_of(hwnd) != me {
                // Look for the game's window, at most once a second.
                let now = now_ms().max(1);
                let last = GAME_HWND_SEARCHED_MS.load(Ordering::Relaxed);
                if last == 0 || now.saturating_sub(last) >= 1_000 {
                    GAME_HWND_SEARCHED_MS.store(now, Ordering::Relaxed);
                    let mut best: (usize, i64) = (0, 0);
                    EnumWindows(Some(pick_game_window), &mut best as *mut (usize, i64) as LPARAM);
                    GAME_HWND.store(best.0, Ordering::Relaxed);
                    hwnd = best.0 as HWND;
                } else {
                    hwnd = core::ptr::null_mut();
                }
            }
            let found = !hwnd.is_null();
            let minimized = found && IsIconic(hwnd) != 0;
            let mut middle_is_ours = false;
            if found && !minimized {
                let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetWindowRect(hwnd, &mut r) != 0 {
                    let top = WindowFromPoint(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 });
                    middle_is_ours = !top.is_null() && pid_of(top) == me;
                }
            }
            game_view_of(false, found, minimized, middle_is_ours)
        }
    };
    if LAST_GAME_VIEW.swap(view as u8 + 1, Ordering::Relaxed) != view as u8 + 1 {
        tracing::info!(
            "intimacy: game window: {}",
            match view {
                GameView::Front => "in front (keyboard and controller count)",
                GameView::InView => "another program is in front, the game is on screen (the controller still counts, the keyboard does not)",
                GameView::Away => "minimized or covered (no input, sounds pause)",
            }
        );
    }
    view
}

/// Is the game off the screen for the player (sounds pause, no input)?
fn game_away() -> bool {
    game_view() == GameView::Away
}

fn packs() -> &'static Mutex<Vec<AnimPack>> {
    PACKS.get_or_init(|| Mutex::new(pack::load_all_packs()))
}

/// Returns true if `pack` belongs to the active anchor filter.
/// - `Some("bed" | "couch" | "chair" | "table")`: strictly matches `pack.anchor_type`.
/// - `None` (free-standing `Spend Time With <Name>` / `F7` / `F8`): matches general/bed packs (`"bed"` or empty)
///   so furniture-specific couch/chair/table poses never play on an empty floor.
#[inline]
fn pack_matches_anchor(pack: &AnimPack, anchor_filter: Option<&str>) -> bool {
    match anchor_filter {
        Some(want) => pack.anchor_type.eq_ignore_ascii_case(want),
        None => pack.anchor_type.is_empty() || pack.anchor_type.eq_ignore_ascii_case("bed"),
    }
}

/// Counts scene starts (also the restart of a running scene on a pack switch).
static SCENE_EPOCH: AtomicU64 = AtomicU64::new(0);

/// The running scene as the extra girl needs it (`extra_girl`, script thread).
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneForExtra {
    /// Changes with every (re)start of the scene: the actors were locked anew.
    pub epoch: u64,
    pub anchor: Vec3,
    pub anchor_yaw: f32,
    pub actor0: usize,
    pub actor1: usize,
    /// How far the scene undresses its actors right now.
    pub strip: StripLevel,
}

/// `None` when no scene runs (or the session is busy: ask again on the next pump).
pub(crate) fn scene_for_extra() -> Option<SceneForExtra> {
    let s = SESSION.try_lock().ok()?;
    s.active.then(|| SceneForExtra {
        epoch: SCENE_EPOCH.load(Ordering::Acquire),
        anchor: s.anchor,
        anchor_yaw: s.anchor_yaw,
        actor0: s.actor0,
        actor1: s.actor1,
        strip: s.strip_level,
    })
}

/// "All Animations" setting: every scene plays the positions of all packs, whatever the place.
static ALL_ANIMATIONS: AtomicBool = AtomicBool::new(false);

/// Pure: the pack and the position a scene starts with. Normally the pack `select_matching_pack_index`
/// picks, from its first position. With "All Animations" the merged pack, starting at the first
/// position that fits the place.
fn select_scene_start(
    packs: &[AnimPack],
    preferred: usize,
    anchor_filter: Option<&str>,
    all: bool,
    prefer_lucia: bool,
    manual_pack: bool,
) -> Option<(usize, usize)> {
    if all {
        if let Some(idx) = packs.iter().position(|p| p.id == pack::ALL_PACK_ID && !p.stages.is_empty()) {
            let start = pack::merged_start_index(packs, |p| pack_matches_anchor(p, anchor_filter));
            return Some((idx, start.min(packs[idx].stages.len() - 1)));
        }
    }
    select_matching_pack_index(packs, preferred, anchor_filter, prefer_lucia, manual_pack).map(|i| (i, 0))
}

static PACK_MANUALLY_SELECTED: AtomicBool = AtomicBool::new(false);

fn select_matching_pack_index(
    packs: &[AnimPack],
    preferred: usize,
    anchor_filter: Option<&str>,
    prefer_lucia: bool,
    manual_pack: bool,
) -> Option<usize> {
    if manual_pack
        && packs
            .get(preferred)
            .is_some_and(|p| pack_matches_anchor(p, anchor_filter))
    {
        return Some(preferred);
    }
    if prefer_lucia {
        if let Some(idx) = packs
            .iter()
            .position(|p| pack_matches_anchor(p, anchor_filter) && p.id.starts_with("lucia_"))
        {
            return Some(idx);
        }
    }
    if packs
        .get(preferred)
        .is_some_and(|p| pack_matches_anchor(p, anchor_filter))
    {
        return Some(preferred);
    }
    packs.iter().position(|p| pack_matches_anchor(p, anchor_filter))
}

/// Pure helper advancing `delta` (`+1` or `-1`) across ALL packs matching `anchor_filter`,
/// seamlessly stepping into the next/previous matching pack when crossing stage boundaries.
/// Returns `(new_pack_idx, new_stage_idx, pack_pos_1based, matching_pack_total)`.
fn step_stage_across_packs(
    packs: &[AnimPack],
    cur_pack: usize,
    cur_stage: usize,
    anchor_filter: Option<&str>,
    delta: isize,
) -> Option<(usize, usize, usize, usize)> {
    let matching: Vec<usize> = packs
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (pack_matches_anchor(p, anchor_filter) && !p.stages.is_empty()).then_some(i))
        .collect();
    if matching.is_empty() {
        return None;
    }
    let mpos = matching.iter().position(|&i| i == cur_pack).unwrap_or(0);
    let actual_pack = matching[mpos];
    let n = packs[actual_pack].stages.len();
    let raw = cur_stage as isize + delta;
    if raw >= 0 && (raw as usize) < n {
        return Some((actual_pack, raw as usize, mpos + 1, matching.len()));
    }
    if matching.len() == 1 {
        let wrapped = raw.rem_euclid(n as isize) as usize;
        return Some((actual_pack, wrapped, 1, 1));
    }
    if raw >= n as isize {
        let next_mpos = (mpos + 1) % matching.len();
        let next_pack = matching[next_mpos];
        Some((next_pack, 0, next_mpos + 1, matching.len()))
    } else {
        let prev_mpos = (mpos + matching.len() - 1) % matching.len();
        let prev_pack = matching[prev_mpos];
        let last_stage = packs[prev_pack].stages.len().saturating_sub(1);
        Some((prev_pack, last_stage, prev_mpos + 1, matching.len()))
    }
}

/// Pure: the next position for LB+D-Pad. Inside the merged "All Animations" pack it stays in that
/// pack and wraps around (its anchor type matches no place, so `step_stage_across_packs` would leave
/// it); in every other pack it is `step_stage_across_packs`.
fn step_stage(
    packs: &[AnimPack],
    cur_pack: usize,
    cur_stage: usize,
    anchor_filter: Option<&str>,
    delta: isize,
) -> Option<(usize, usize, usize, usize)> {
    if let Some(p) = packs.get(cur_pack).filter(|p| p.id == pack::ALL_PACK_ID) {
        let n = p.stages.len();
        if n == 0 {
            return None;
        }
        let next = (cur_stage as isize + delta).rem_euclid(n as isize) as usize;
        return Some((cur_pack, next, 1, 1));
    }
    step_stage_across_packs(packs, cur_pack, cur_stage, anchor_filter, delta)
}

#[allow(clippy::too_many_arguments)]
fn start_scene(
    actor0: usize,
    actor1: usize,
    player_is_actor1: bool,
    anchor: Vec3,
    anchor_yaw: f32,
    from_mandy_sink: bool,
    outfit_choice: OutfitChoice,
    anchor_filter: Option<&'static str>,
    car_exit: Option<((Vec3, f32), (Vec3, f32))>,
    lock_veh: Option<usize>,
    car_constraint: Option<furniture::CarSceneConstraint>,
) -> bool {
    let preferred_pack = SELECTED_PACK.load(Ordering::Relaxed);
    if extra_girl::pairs::reserved(actor0) || extra_girl::pairs::reserved(actor1) || extra_girl::pairs::editing() {
        return false;
    }
    let all_animations = ALL_ANIMATIONS.load(Ordering::Relaxed);
    let manual_pack = PACK_MANUALLY_SELECTED.load(Ordering::Relaxed);
    let (
        pack_idx,
        start_stage,
        pack_name,
        first_person_pack,
        stage_id,
        stage_label,
        stage_total,
        fps,
        fc,
        looping,
        speed,
        strip,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        contact_mode,
        depth_limit_m,
        clips,
    ) = {
        let Ok(mut guard) = packs().lock() else { return false };
        if pack::sync_merged_pack(&mut guard, all_animations) {
            tracing::info!(
                "intimacy: All Animations {} ({} packs in the list)",
                if all_animations { "on: merged pack built" } else { "off: merged pack removed" },
                guard.len()
            );
        }
        let Some((resolved_idx, start_stage)) =
            select_scene_start(&guard, preferred_pack, anchor_filter, all_animations, player_is_actor1, manual_pack)
        else {
            let hint = pack::expected_packs_dir_hint();
            if let Some(want) = anchor_filter {
                tracing::error!(
                    "intimacy: cannot start '{want}' furniture scene — 0 matching .panim packs loaded! Expected packs in '{}'",
                    hint.display()
                );
                native_ui::dismiss_kitchen_choice_modal();
                undress::request_toast(
                    "VISF+ - MISSING PACK",
                    &format!("No '{want}' furniture animation pack found in mods\\intimacy\\packs\\!"),
                    6.0,
                );
            } else {
                tracing::error!(
                    "intimacy: cannot start scene — 0 .panim animation packs loaded! Expected packs in '{}'",
                    hint.display()
                );
                native_ui::dismiss_kitchen_choice_modal();
                mandy_sink::release_modal_pause_token();
                undress::request_toast(
                    "VISF+ - MISSING PACKS",
                    "Animation packs not found! Extract mods\\intimacy\\packs\\ into your LARP folder or reinstall via BBC Mod Manager.",
                    8.0,
                );
            }
            return false;
        };
        let p = &guard[resolved_idx];
        let stage = &p.stages[start_stage];
        (
            resolved_idx,
            start_stage,
            p.name.clone(),
            pack::is_first_person(&guard, resolved_idx, start_stage),
            stage.id.clone(),
            stage.label.clone(),
            p.stages.len(),
            stage.clip.fps,
            stage.clip.frame_count,
            stage.clip.looping,
            stage.default_speed,
            stage.strip,
            stage.penis_bend_deg,
            stage.oral_mouth_open,
            stage.oral_role,
            stage.contact_mode,
            stage.depth_limit_m,
            stage.clip.actors.clone(),
        )
    };
    SELECTED_PACK.store(pack_idx, Ordering::Relaxed);

    // Capture pre-teleport positions & headings BEFORE binding the skeleton so Pipework returns
    // Mandy to her counter mark and free-standing scenes restore mutually separated exit positions.
    let jason_pre_pos = entity_world_pos(actor0).unwrap_or(anchor);
    let jason_pre_yaw = entity_yaw(actor0);
    let mandy_pre_pos = entity_world_pos(actor1).unwrap_or(anchor);
    let mandy_pre_yaw = entity_yaw(actor1);

    if !skeleton::set_stage(
        anchor,
        anchor_yaw,
        [actor0, actor1],
        fps,
        fc,
        looping,
        &clips,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        contact_mode,
        depth_limit_m,
        car_constraint,
        false,
    ) {
        tracing::warn!("intimacy: failed to bind skeletons for actor0={actor0:#x}, actor1={actor1:#x}");
        return false;
    }

    // Only hide nearby handheld mission props (Mandy's cigar box) during the Pipework sink scene —
    // NEVER hide crib furniture props (beds, couches, chairs, tables, counters) during free-roam scenes!
    if from_mandy_sink {
        undress::request_hide_nearby_props(mandy_pre_pos, anchor);
    }

    // Lock both actors cleanly on the script thread: clear stale AI tasks (on free-roam scenes),
    // disable capsule collision, teleport both peds to their exact shared anchor transform, and freeze solid.
    // Record grounded, mutually separated exit spots (`car_exit`) so `stop_scene` steps both peds cleanly
    // clear of walls, furniture, and vehicles BEFORE re-enabling collision.
    let (_, pos0, yaw0) = skeleton::actor_world_transform(0).unwrap_or((actor0, anchor, anchor_yaw));
    let (_, pos1, yaw1) = skeleton::actor_world_transform(1).unwrap_or((actor1, anchor, anchor_yaw));
    let (restore_a0, restore_a1) = if let Some((e0, e1)) = car_exit {
        // `car_exit` is ordered `(player_exit, companion_exit)`; keep each actor paired with its own exit spot!
        if player_is_actor1 { (Some(e1), Some(e0)) } else { (Some(e0), Some(e1)) }
    } else if from_mandy_sink {
        (None, Some((mandy_pre_pos, mandy_pre_yaw)))
    } else {
        // Free-standing scene: step actors at least 0.90 m apart on exit so ped capsules never overlap.
        let sep_a1 = if jason_pre_pos.dist_2d(mandy_pre_pos) >= 0.85 {
            (mandy_pre_pos, mandy_pre_yaw)
        } else {
            let (sy, cy) = jason_pre_yaw.sin_cos();
            let right = Vec3::new(cy, sy, 0.0);
            (jason_pre_pos.add(right.scale(0.95)), jason_pre_yaw)
        };
        (Some((jason_pre_pos, jason_pre_yaw)), Some(sep_a1))
    };
    undress::request_lock_actors(
        actor0,
        pos0,
        yaw0,
        actor1,
        pos1,
        yaw1,
        restore_a0,
        restore_a1,
        !from_mandy_sink,
    );
    if let Some(veh) = lock_veh {
        undress::request_lock_vehicle(veh);
    }

    let companion_name = bootycall::active_companion_name();
    if player_is_actor1 {
        let male_pov = format!("{companion_name} POV");
        camera::set_pov_labels(&male_pov, "Lucia POV");
    } else {
        let fem_pov = if is_mandy_ped(actor1) {
            "Mandy POV".to_string()
        } else {
            format!("{companion_name} POV")
        };
        camera::set_pov_labels("Jason POV", &fem_pov);
    }
    camera::set_scene(true, anchor, anchor_yaw, actor0, actor1);
    camera::on_pack_stage_changed(first_person_pack, contact_mode, oral_role);
    native_ui::dismiss_kitchen_choice_modal();
    if from_mandy_sink {
        mandy_sink::set_mission_paused(true);
        mandy_sink::set_suppress_reject(true);
    } else if bootycall::active_companion_ped().is_some_and(|p| p == actor0 || p == actor1)
        // A scene with one of the girls who came along (VISF+ 2.4.0) is a scene of the booking
        // too: the booked partner leaves the group and joins the girls around it.
        || (matches!(bootycall::main_for_extra(), Some((_, bootycall::MainForExtra::Following(_), _, _)))
            && (extra_girl::girl_name(actor1).is_some() || extra_girl::girl_name(actor0).is_some()))
    {
        bootycall::on_scene_started();
    }

    // VISF+ 3.1.0: what she wears before the scene undresses her, for the clothes keys' file.
    if !player_is_actor1
        && !SCENE_ACTIVE.load(Ordering::Acquire)
        && !undress::has_target(actor1)
        && !rva::is_lucia_ped(actor1)
        && !undress::keeps_chosen(actor1)
        // (A woman who was turned into another was noted then.)
        && partner_swap::turned_into(actor1).is_none()
    {
        let name = if bootycall::active_companion_ped() == Some(actor1) {
            bootycall::active_companion_name()
        } else {
            extra_girl::girl_name(actor1).unwrap_or("Woman")
        };
        clothes_cycle::note_woman(actor1, name, None);
    }

    // (A pack switch while the clothes key keeps the scene's woman dressed: she stays dressed.)
    let her_dressed = HER_DRESSED.load(Ordering::Relaxed);
    let strip_her = |level: StripLevel| {
        if !her_dressed {
            undress::request_strip(actor1, level, true);
        }
    };
    let (bikini_mode, applied_strip) = match outfit_choice {
        OutfitChoice::MandyBikini => {
            if player_is_actor1 {
                // Lucia + Male Partner ("Have Sex (Keep Outfits)"): keep Lucia's outfit intact and strip
                // male partner's bottoms/underwear only so his shirt/jacket stays on while exposing genitals.
                undress::request_strip(actor0, StripLevel::BottomsOnly, false);
                strip_her(StripLevel::Bikini);
            } else {
                undress::request_strip(actor0, StripLevel::Full, false);
                strip_her(StripLevel::Bikini);
            }
            (true, StripLevel::Bikini)
        }
        OutfitChoice::FullNude => {
            undress::request_strip(actor0, StripLevel::Full, false);
            strip_her(StripLevel::Full);
            (false, StripLevel::Full)
        }
        OutfitChoice::Auto => {
            let lvl = if AUTO_UNDRESS.load(Ordering::Relaxed) { strip } else { StripLevel::None };
            if lvl != StripLevel::None {
                undress::request_strip(actor0, lvl, false);
                strip_her(lvl);
            }
            (false, lvl)
        }
    };
    undress::sync_pov_hide_upper(actor0, camera::should_hide_actor0_upper_for_pov());

    SELECTED_STAGE.store(start_stage, Ordering::Relaxed);
    NUDGE_MODE.store(2, Ordering::Relaxed);
    PENDING_USER_EXIT_AT_MS.store(0, Ordering::Release);
    if let Ok(mut imp) = PELVIS_IMPACT.lock() {
        imp.reset();
    }
    LAST_THRUST_RUMBLE_MS.store(0, Ordering::Release);
    SCENE_ACTIVE.store(true, Ordering::Release);
    if let Ok(mut s) = SESSION.lock() {
        *s = SceneSession {
            active: true,
            from_mandy_sink,
            bikini_mode,
            player_is_actor1,
            anchor_filter,
            car_exit,
            locked_vehicle: lock_veh,
            car_constraint,
            actor0,
            actor1,
            anchor,
            anchor_yaw,
            pack_idx,
            stage_idx: start_stage,
            speed,
            strip_level: applied_strip,
        };
    }
    SCENE_EPOCH.fetch_add(1, Ordering::AcqRel);

    let now = now_ms();
    SCENE_STARTED_MS.store(now, Ordering::Relaxed);
    haptics::ensure_started();
    haptics::trigger_scene_start();
    trigger_pad_rumble_fallback(130, 110.0);
    audio::start_scene_audio(actor0, actor1, &stage_id, &stage_label, oral_mouth_open, oral_role, speed, now);
    climax::exit();
    climax::mark_position_start(now);
    climax::auto_plan(now);
    club_dancers::on_scene_start(anchor, now);
    partner_swap::on_scene_start(actor1);
    // Lucia herself as the scene's woman (an NPC in Jason's story): her look is copied.
    // (Not when she wears what the clothes keys chose.)
    if !undress::keeps_chosen(actor1) {
        lucia_look::copy_from_scene_partner(actor1);
    }
    // A scene with Lucia or Vicki herself, however they met: her own voice folder, if there is one.
    if !player_is_actor1 {
        let needle = if rva::is_lucia_ped(actor1) {
            Some(("Lucia", voice_pack::LUCIA_VOICE_NEEDLE))
        } else if rva::is_ped_model(actor1, rva::VICKI_MODEL_KEY) {
            Some(("Vicki", voice_pack::VICKI_VOICE_NEEDLE))
        } else {
            None
        };
        if let Some((name, needle)) = needle {
            let _ = voice_pack::on_partner_look(name, Some(needle));
        }
    }
    if ORGASM_HINT.load(Ordering::Relaxed) {
        // The VISF HUD shows the buttons permanently; this toast is only for a switched-off HUD.
        toast_without_hud(
            "VISF+",
            &format!(
                "Orgasm: {} (after {} s)   Voice: {} ({})",
                orgasm_hint(),
                climax::UNLOCK_AFTER_MS / 1000,
                bind_hint(keybinds::PadAction::CycleVoice, keybinds::Action::CycleVoice),
                voice_pack::scene_voice_name()
            ),
            4.5,
        );
    }
    face::start_scene(&stage_id, &stage_label, oral_mouth_open, oral_role, speed, now);
    DIAG_FOLLOWUP_AT_MS.store(now + 4500, Ordering::Relaxed);
    let outfit_tag = if bikini_mode {
        " [Bikini]"
    } else if applied_strip == StripLevel::Full {
        " [Nude]"
    } else {
        ""
    };
    let anchor_tag = match anchor_filter {
        Some("bed") => "[Bed] ",
        Some("couch") => "[Couch] ",
        Some("chair") => "[Chair] ",
        Some("table") => "[Table] ",
        Some("wall") => "[Wall] ",
        Some("car_front") => "[Front Seat] ",
        Some("car_rear") => "[Backseat] ",
        _ => "",
    };
    let (pack_pos, pack_total) = packs()
        .lock()
        .ok()
        .map(|guard| {
            let matching: Vec<usize> = guard
                .iter()
                .enumerate()
                .filter_map(|(i, p)| (pack_matches_anchor(p, anchor_filter) && !p.stages.is_empty()).then_some(i))
                .collect();
            let pos = matching.iter().position(|&i| i == pack_idx).map_or(1, |idx| idx + 1);
            (pos, matching.len().max(1))
        })
        .unwrap_or((1, 1));
    let pack_tag = if pack_total > 1 {
        format!("Pack {pack_pos}/{pack_total}: {pack_name} | ")
    } else {
        String::new()
    };
    scene_toast(
        "VISF+",
        &format!(
            "{anchor_tag}{pack_tag}{stage_label}{outfit_tag} [{}/{stage_total}] | LB+D-Pad: stage/pack | RB+Stick: move | LB+B: exit",
            start_stage + 1
        ),
        6.0,
    );
    tracing::info!(
        "intimacy: scene STARTED — pack='{pack_name}', stage='{stage_label}', outfit={outfit_choice:?}, anchor=({:.2}, {:.2}, {:.2}), yaw={:.2}, is_mandy={}, from_mandy_sink={from_mandy_sink}",
        anchor.x,
        anchor.y,
        anchor.z,
        anchor_yaw,
        is_mandy_ped(actor1),
    );
    skeleton::log_diagnostics("start");
    undress::log_worn_summary("start actor0", actor0);
    undress::log_worn_summary("start actor1", actor1);
    true
}

fn switch_pack_delta(delta: isize) {
    let (
        actor0,
        actor1,
        player_is_actor1,
        anchor,
        anchor_yaw,
        from_mandy_sink,
        bikini_mode,
        anchor_filter,
        car_exit,
        locked_vehicle,
        car_constraint,
        cur_pack,
    ) = {
        let Ok(s) = SESSION.lock() else { return };
        if !s.active {
            return;
        }
        (
            s.actor0,
            s.actor1,
            s.player_is_actor1,
            s.anchor,
            s.anchor_yaw,
            s.from_mandy_sink,
            s.bikini_mode,
            s.anchor_filter,
            s.car_exit,
            s.locked_vehicle,
            s.car_constraint,
            s.pack_idx,
        )
    };
    // All Animations: the "next pack" key jumps to the first position of the next pack inside the
    // merged list (bed -> car -> chair -> ...), without restarting the scene.
    let cur_stage = SESSION.lock().map(|s| s.stage_idx).unwrap_or(0);
    let jump = {
        let Ok(guard) = packs().lock() else { return };
        if guard.get(cur_pack).is_some_and(|p| p.id == pack::ALL_PACK_ID) {
            let to = if delta < 0 { pack::merged_prev_pack_start(&guard, cur_stage) } else { pack::merged_next_pack_start(&guard, cur_stage) };
            Some(to as isize - cur_stage as isize)
        } else {
            None
        }
    };
    if let Some(delta) = jump {
        if delta != 0 {
            switch_stage(delta);
        }
        return;
    }
    let next = {
        let Ok(guard) = packs().lock() else { return };
        let matching: Vec<usize> = guard
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (pack_matches_anchor(p, anchor_filter) && !p.stages.is_empty()).then_some(i))
            .collect();
        if matching.len() <= 1 {
            return;
        }
        let pos = matching.iter().position(|&i| i == cur_pack).unwrap_or(0);
        let idx = (pos as isize + delta).rem_euclid(matching.len() as isize) as usize;
        matching[idx]
    };
    PACK_MANUALLY_SELECTED.store(true, Ordering::Relaxed);
    SELECTED_PACK.store(next, Ordering::Relaxed);
    let (live_anchor, live_yaw) = skeleton::current_scene_anchor().unwrap_or((anchor, anchor_yaw));
    let choice = if bikini_mode { OutfitChoice::MandyBikini } else { OutfitChoice::Auto };
    start_scene(
        actor0,
        actor1,
        player_is_actor1,
        live_anchor,
        live_yaw,
        from_mandy_sink,
        choice,
        anchor_filter,
        car_exit,
        locked_vehicle,
        car_constraint,
    );
}

fn switch_stage(delta: isize) {
    let (
        actor0,
        actor1,
        anchor,
        anchor_yaw,
        pack_idx,
        cur_stage,
        cur_strip,
        bikini_mode,
        anchor_filter,
        car_constraint,
    ) = {
        let Ok(s) = SESSION.lock() else { return };
        if !s.active {
            return;
        }
        (
            s.actor0,
            s.actor1,
            s.anchor,
            s.anchor_yaw,
            s.pack_idx,
            s.stage_idx,
            s.strip_level,
            s.bikini_mode,
            s.anchor_filter,
            s.car_constraint,
        )
    };

    let (
        new_pack_idx,
        pack_pos,
        pack_total,
        pack_name,
        first_person_pack,
        new_idx,
        stage_total,
        stage_id,
        label,
        fps,
        fc,
        looping,
        speed,
        strip,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        contact_mode,
        depth_limit_m,
        clips,
    ) = {
        let Ok(guard) = packs().lock() else { return };
        let Some((next_pack, next_stage, p_pos, p_total)) =
            step_stage(&guard, pack_idx, cur_stage, anchor_filter, delta)
        else {
            return;
        };
        let p = &guard[next_pack];
        let st = &p.stages[next_stage];
        (
            next_pack,
            p_pos,
            p_total,
            p.name.clone(),
            pack::is_first_person(&guard, next_pack, next_stage),
            next_stage,
            p.stages.len(),
            st.id.clone(),
            st.label.clone(),
            st.clip.fps,
            st.clip.frame_count,
            st.clip.looping,
            st.default_speed,
            st.strip,
            st.penis_bend_deg,
            st.oral_mouth_open,
            st.oral_role,
            st.contact_mode,
            st.depth_limit_m,
            st.clip.actors.clone(),
        )
    };

    if skeleton::set_stage(
        anchor,
        anchor_yaw,
        [actor0, actor1],
        fps,
        fc,
        looping,
        &clips,
        penis_bend_deg,
        oral_mouth_open,
        oral_role,
        contact_mode,
        depth_limit_m,
        car_constraint,
        true,
    ) {
        let crossed_pack = new_pack_idx != pack_idx;
        if crossed_pack {
            SELECTED_PACK.store(new_pack_idx, Ordering::Relaxed);
        }
        SELECTED_STAGE.store(new_idx, Ordering::Relaxed);
        if let Some((ped0, pos0, yaw0)) = skeleton::actor_world_transform(0) {
            undress::update_locked_target(ped0, pos0, yaw0);
        }
        if let Some((ped1, pos1, yaw1)) = skeleton::actor_world_transform(1) {
            undress::update_locked_target(ped1, pos1, yaw1);
        }
        // Never downgrade from Full Nude to Top when seamlessly flowing into another pack's Stage 0.
        let effective_strip = if cur_strip == StripLevel::Full { StripLevel::Full } else { strip };
        if !bikini_mode
            && AUTO_UNDRESS.load(Ordering::Relaxed)
            && effective_strip != StripLevel::None
            && effective_strip != cur_strip
        {
            undress::request_strip(actor0, effective_strip, false);
            // (Not while the clothes key keeps the scene's woman dressed.)
            if !HER_DRESSED.load(Ordering::Relaxed) {
                undress::request_strip(actor1, effective_strip, true);
            }
        }
        camera::on_pack_stage_changed(first_person_pack, contact_mode, oral_role);
        undress::sync_pov_hide_upper(actor0, camera::should_hide_actor0_upper_for_pov());
        if let Ok(mut s) = SESSION.lock() {
            s.pack_idx = new_pack_idx;
            s.stage_idx = new_idx;
            s.speed = speed;
            if !bikini_mode && AUTO_UNDRESS.load(Ordering::Relaxed) && effective_strip != StripLevel::None {
                s.strip_level = effective_strip;
            }
        }
        let now = now_ms();
        if climax::exit().is_some() {
            audio::stop_climax(now, true);
        }
        climax::mark_position_start(now);
        let toast_body = if crossed_pack && pack_total > 1 {
            format!("{pack_name} (Pack {pack_pos}/{pack_total}) — {label} [{}/{stage_total}]", new_idx + 1)
        } else if pack_total > 1 {
            format!("{label} [{}/{stage_total}] (Pack {pack_pos}/{pack_total})", new_idx + 1)
        } else {
            format!("{label} [{}/{stage_total}]", new_idx + 1)
        };
        scene_toast(
            "VISF+",
            &format!("{toast_body}   Orgasm: {}", orgasm_hint()),
            if crossed_pack { 4.5 } else { 3.5 },
        );
        haptics::trigger_stage_pulse();
        trigger_pad_rumble_fallback(75, 95.0);
        audio::update_stage(&stage_id, &label, oral_mouth_open, oral_role, speed, now);
        face::update_stage(&stage_id, &label, oral_mouth_open, oral_role, speed, now);
        if crossed_pack {
            tracing::info!(
                "intimacy: seamlessly advanced to pack #{new_pack_idx} '{pack_name}' ({pack_pos}/{pack_total}) stage #{new_idx} '{label}' (speed={speed:.2}x, mouth_open={oral_mouth_open:.2}, oral_role={oral_role:?})"
            );
        } else {
            tracing::info!(
                "intimacy: switched to stage #{new_idx} '{label}' (speed={speed:.2}x, mouth_open={oral_mouth_open:.2}, oral_role={oral_role:?})"
            );
        }
    }
}

fn stop_scene(reason: &str) {
    SCENE_ACTIVE.store(false, Ordering::Release);
    PENDING_USER_EXIT_AT_MS.store(0, Ordering::Release);
    if let Ok(mut imp) = PELVIS_IMPACT.lock() {
        imp.reset();
    }
    mute_dualsense_outputs();
    flashlight::on_scene_stop();
    HER_DRESSED.store(false, Ordering::Relaxed);
    CLOTHES_KEY_POLE_NEXT.store(false, Ordering::Relaxed);
    climax::exit();
    hud::hide();
    club_dancers::on_scene_stop(now_ms());
    partner_swap::on_scene_stop();
    let (was_active, was_from_mandy_sink, a0, a1, her_is_player) = {
        let Ok(mut s) = SESSION.lock() else { return };
        let a = s.active;
        let ms = s.from_mandy_sink;
        let p0 = s.actor0;
        let p1 = s.actor1;
        s.active = false;
        s.from_mandy_sink = false;
        s.bikini_mode = false;
        s.anchor_filter = None;
        s.car_exit = None;
        s.locked_vehicle = None;
        s.car_constraint = None;
        (a, ms, p0, p1, s.player_is_actor1)
    };
    if !was_active {
        clothes_cycle::reset();
        return;
    }
    skeleton::clear();
    extra_girl::on_scene_stop();
    smoke::on_scene_stop();
    climax::auto_clear();
    face::clear();
    audio::request_stop_scene_audio();
    // The player ended a scene that ran for a while: she says an after-sex line.
    {
        let now = now_ms();
        let ran_ms = now.saturating_sub(SCENE_STARTED_MS.load(Ordering::Relaxed));
        if reason == "user exit" && ran_ms >= AFTER_LINE_MIN_SCENE_MS {
            let after_ms = voice_pack::play_after(now);
            if let Some(ms) = after_ms {
                face::start_talk(a1, now, ms); // her mouth moves while she says it
            }
            let played = after_ms.is_some();
            tracing::info!("intimacy: after-sex line ({})", if played { "played" } else { "no clip in her voice folder" });
        }
    }
    camera::set_scene(false, Vec3::ZERO, 0.0, 0, 0);
    // Queue clothing restoration BEFORE unlocking so `request_unlock_all` sees pending restore
    // batches and holds `EntityCmd::Unlock` until clothes re-apply (~220 ms), preventing
    // `CEventShockingSeenNaked` flee triggers on companion peds right after scene exit.
    // VISF+ 3.1.2: the woman goes on in the clothes and tattoos chosen with the clothes keys (not
    // Mandy in the middle of her mission). VISF+ 3.2.0: the Lucia you play too, if she keeps them.
    let keeps = (!was_from_mandy_sink && (!her_is_player || clothes_lucia::keeps(a1))).then_some(a1);
    if let Some(her) = keeps {
        clothes_cycle::note_kept(her);
    }
    clothes_cycle::reset();
    undress::request_restore_all_but(keeps);
    undress::request_unlock_all();
    undress::request_restore_hidden_props();
    let now = now_ms();
    POST_EXIT_PEDS[0].store(a0, Ordering::Release);
    POST_EXIT_PEDS[1].store(a1, Ordering::Release);
    POST_EXIT_DIAG_AT_MS.store(now.saturating_add(1500), Ordering::Release);
    if was_from_mandy_sink {
        undress::arm_post_resume_warp_watch(a1, 3500);
        mandy_sink::mark_completed_mission_scene(now);
    }
    mandy_sink::release_modal_pause_token();
    mandy_sink::set_suppress_reject(false);
    mandy_sink::set_mission_paused(false);
    bootycall::on_scene_stopped(reason == "user exit");
    escort::on_scene_stopped(reason == "user exit");
    strip_club::on_scene_stopped(reason == "user exit");
    scene_toast("VISF+", "Scene ended - outfits & controls restored", 3.0);
    tracing::info!("intimacy: scene STOPPED ({reason}); outfits & camera restored");
}

/// Launches VISF's native scene for Lucia's Street Escort loop once the male client has parked at a
/// secluded spot — supports inside-car (`CarFront`, `CarRear`), pickup `TruckBed`, exterior parked
/// car (`CarHood`, `CarTrunk`, `CarSide`), alley/building `Wall`, indoor furniture, OR open public
/// street (`target == None`, `WorldProbe`-adjusted at Lucia's standing position).
pub(crate) fn start_escort_scene(
    client_ped: usize,
    client_veh: usize,
    naked: bool,
    target: Option<furniture::FurnitureTarget>,
) -> bool {
    let Some(player) = local_player_ped() else {
        return false;
    };
    if !is_ped_live(client_ped) {
        return false;
    }
    let Some(ppos) = entity_world_pos(player) else {
        return false;
    };
    let outfit = if naked {
        OutfitChoice::FullNude
    } else {
        OutfitChoice::MandyBikini
    };
    let roles = resolve_scene_roles(player, client_ped);
    let (anchor, yaw, anchor_filter, exit_spots, lock_veh, car_constraint, kind_label) = if let Some(ft) = target {
        let veh = if ft.kind.is_car() && ft.entity != 0 && rva::is_vehicle_live(ft.entity) {
            Some(ft.entity)
        } else if ft.kind.is_car() && client_veh != 0 && rva::is_vehicle_live(client_veh) {
            Some(client_veh)
        } else {
            None
        };
        tracing::info!(
            "intimacy[escort]: launching {:?} scene (client={client_ped:#x}, veh={:?}, anchor=({:.2},{:.2},{:.2}), yaw={:.2}, floor_z={:.2}, surf_z={:.2}, naked={naked})",
            ft.kind,
            veh,
            ft.anchor_pos.x,
            ft.anchor_pos.y,
            ft.anchor_pos.z,
            ft.anchor_yaw,
            ft.floor_z,
            ft.surface_z,
        );
        (
            ft.anchor_pos,
            ft.anchor_yaw,
            Some(ft.kind.anchor_type()),
            ft.exit_spots,
            veh,
            ft.car_constraint,
            ft.kind.prompt_noun(),
        )
    } else {
        let y = entity_yaw(player);
        let adj = rva::adjust_anchor_for_boundaries(ppos, y);
        tracing::info!(
            "intimacy[escort]: launching public/street scene (client={client_ped:#x}, anchor=({:.2},{:.2},{:.2}), yaw={:.2}, naked={naked})",
            adj.x,
            adj.y,
            adj.z,
            y,
        );
        (adj, y, None, None, None, None, "Public")
    };
    let ok = start_scene(
        roles.actor0,
        roles.actor1,
        roles.player_is_actor1,
        anchor,
        yaw,
        false,
        outfit,
        anchor_filter,
        exit_spots,
        lock_veh,
        car_constraint,
    );
    if !ok {
        tracing::warn!("intimacy[escort]: start_scene returned false for kind={kind_label}");
    }
    ok
}

/// Runs once per frame from the `PropagateFrame` camera tick.
fn tick_frame() {
    let now = now_ms();
    let prev = LAST_TICK_MS.swap(now, Ordering::Relaxed);
    let dt = if prev == 0 { 0.016 } else { ((now.saturating_sub(prev)) as f32 / 1000.0).clamp(0.001, 0.1) };

    if !ENABLED.load(Ordering::Relaxed) {
        stop_scene("mod disabled");
        bootycall::request_abort();
        escort::request_abort("mod disabled");
        flirt::request_abort("mod disabled");
        strip_club::request_abort("mod disabled");
        return;
    }

    phone::tick();
    fappages::tick();
    pester::tick();

    // Validate live actors while scene is running.
    let (active, speed, actor0, actor1) = {
        let Ok(s) = SESSION.lock() else { return };
        (s.active, s.speed, s.actor0, s.actor1)
    };
    // Pause menu, map, mod settings: every voice clip stops (the loops fade out, see below).
    voice_pack::set_paused(rva::is_game_paused());
    // Her distance to the camera sets the volume of her voice and of the scene loops: the scene
    // partner, or the booked partner while she is in the world (waiting, following).
    {
        let her = if active { Some(actor1).filter(|&p| is_ped_live(p)) } else { bootycall::tracked_partner().map(|(ped, _)| ped) };
        listener::update(
            her.and_then(rva::entity_world_pos),
            camera::last_cam_pos(),
            rva::local_player_ped().and_then(rva::entity_world_pos),
        );
    }
    if active {
        if !is_ped_live(actor0) || !is_ped_live(actor1) {
            let gone = if !is_ped_live(actor0) { actor0 } else { actor1 };
            let (del_blocks, qd_blocks, _, _) = undress::despawn_block_counts();
            tracing::warn!(
                "intimacy: scene ped={gone:#x} is gone from the world (held by the script: {}, despawn blocks can_del={del_blocks} queue_destroy={qd_blocks})",
                club_dancers::holds(gone)
            );
            stop_scene("actor despawned");
            return;
        }
        // A running orgasm ends by itself: back to the position at its previous speed.
        if climax::is_finished(now) {
            if let Some(restore) = climax::exit() {
                audio::stop_climax(now, false);
                face::update_speed(restore);
                climax::mark_position_start(now);
                tracing::info!("intimacy: orgasm finished (speed back to {restore:.2}x)");
            }
        }
        // Sound loop under the position (mouth sounds / clapping), by the position's own speed;
        // silent during an orgasm.
        scene_sfx::tick(speed, climax::is_active() || rva::is_game_paused() || game_away());
        // An orgasm drives the playback speed (build-up -> peak -> afterglow -> return) on top of any stage.
        let speed = match climax::effective_speed(now) {
            Some(eff) => {
                face::update_speed(eff);
                eff
            }
            None => speed,
        };
        skeleton::advance_clock(dt, speed);
        // The extra girls' solo loops run on the same clock (and speed up with an orgasm).
        skeleton::advance_solo(dt, speed);
        camera::update_collision_probe();
        undress::sync_pov_hide_upper(actor0, camera::should_hide_actor0_upper_for_pov());
        if skeleton::take_cabin_auto_dirty() {
            if let Some((ped0, pos0, yaw0)) = skeleton::actor_world_transform(0) {
                undress::update_locked_target(ped0, pos0, yaw0);
            }
            if let Some((ped1, pos1, yaw1)) = skeleton::actor_world_transform(1) {
                undress::update_locked_target(ped1, pos1, yaw1);
            }
        }
        if now.saturating_sub(LAST_REFRESH_MS.load(Ordering::Relaxed)) >= 1000 {
            LAST_REFRESH_MS.store(now, Ordering::Relaxed);
            skeleton::refresh_attached_bones();
        }
        let diag_at = DIAG_FOLLOWUP_AT_MS.load(Ordering::Relaxed);
        if diag_at != 0 && now >= diag_at && DIAG_FOLLOWUP_AT_MS.swap(0, Ordering::Relaxed) != 0 {
            skeleton::refresh_attached_bones();
            skeleton::log_diagnostics("t+2.5s");
            undress::log_worn_summary("t+2.5s actor0", actor0);
            undress::log_worn_summary("t+2.5s actor1", actor1);
            let (ev_skips, ent_skips, task_skips, anim_skips) = mandy_sink::pause_skip_counts();
            let pos_blocks = undress::pos_block_count();
            let (del_blocks, qd_blocks, dp_blocks, dv_blocks) = undress::despawn_block_counts();
            tracing::info!(
                "intimacy[diag] t+2.5s mission_lock: events_stage_skips={ev_skips} entity_stage_skips={ent_skips} ai_task_skips={task_skips} anim_dir_skips={anim_skips} pos_blocks={pos_blocks} despawn_blocks=(can_del={del_blocks}, queue_destroy={qd_blocks}, destroy_ped={dp_blocks}, destroy_veh={dv_blocks})"
            );
        }
    }

    // The extra girls' own moans while their solo loops run next to the scene.
    extra_girl::tick_frame(now, active, rva::is_game_paused() || game_away());
    extra_girl::pairs::tick(now, dt, rva::is_game_paused() || game_away());
    // Lucia's story look is copied while the player is Lucia.
    lucia_look::tick(now, active);
    // "420": the drags of the joint in Jason's hand. With "420" on, his new scenes light it by itself.
    let jason_scene = active && SESSION.lock().map(|s| !s.player_is_actor1).unwrap_or(false);
    smoke::auto_light(active, jason_scene);
    if let Some(text) = smoke::tick_frame(now, active, rva::is_game_paused() || game_away()) {
        scene_toast("VISF+", text, 3.0);
    }

    let view = game_view();
    // The controller plays the game also while another program has the keyboard.
    let pad_only = view == GameView::InView;
    if view == GameView::Away {
        GROUP_DISMISS_SINCE.store(0, Ordering::Relaxed);
        extra_girl::pairs::reset_dismiss_hold();
        mouse::set_capture(false);
        let _ = mouse::take_bind_wheel();
        let _ = mouse::take_mouse_activity();
        if let Ok(mut keys) = KEYS.lock() {
            keys.clear();
        }
        mute_dualsense_outputs();
        bootycall::tick_frame(false, false, false, false, false);
        strip_club::tick_frame(false, false, active);
        escort::tick_frame(false, false, active, false);
        flirt::tick_frame(false, false, active);
        return;
    }
    let foreground = !pad_only;

    let game_paused = rva::is_game_paused();
    // VISF HUD (bottom left): scene panel, waiting-partner panel and all messages.
    hud::update(now, game_paused, active);
    // A partner who follows Jason says a dirty line now and then (on foot and in the car).
    companion_talk::tick(now, active, game_paused);
    // A booked woman greets Jason once when she is first within about 10 m.
    companion_talk::tick_greeting(now, active, game_paused);
    // A change of the woman's character that is in progress (in-scene "next girl").
    partner_swap::tick(now, active, actor1, extra_girl::is_scene_girl);
    // A chosen piece of clothing whose files have just come in (VISF+ 3.1.0).
    if let Some((title, text)) = clothes_cycle::tick(active, actor1, now) {
        scene_toast(title, &text, 3.0);
    }
    // The Lucia you play wears what was saved for her (VISF+ 3.2.0).
    if let Some((title, text)) = clothes_lucia::tick(active, game_paused, now) {
        scene_toast(title, &text, 3.0);
    }
    let binds = keybinds::current();
    let wheel_delta = mouse::take_bind_wheel();
    let mouse_active = mouse::take_mouse_activity();
    // Another program has the keyboard and the mouse: what is typed and clicked there is not ours.
    let (wheel_delta, mouse_active) = if pad_only { (0, false) } else { (wheel_delta, mouse_active) };

    let Ok(mut keys) = KEYS.lock() else { return };
    let Ok(mut pad) = PAD.lock() else { return };
    if foreground {
        keys.poll_frame(wheel_delta);
    } else {
        keys.clear();
    }

    let kb_any = foreground && keys.any_keyboard_key_held();
    let stamp = now.max(1);
    if kb_any {
        LAST_KB_KEY_MS.store(stamp, Ordering::Relaxed);
    }
    let suppress_iopad = should_suppress_iopad(
        foreground,
        kb_any,
        stamp,
        LAST_KB_KEY_MS.load(Ordering::Relaxed),
    );
    pad.poll(suppress_iopad, foreground);

    let pad_any = pad.any_input_active();
    if kb_any || mouse_active {
        ACTIVE_INPUT_KBM.store(true, Ordering::Relaxed);
    } else if pad_any {
        ACTIVE_INPUT_KBM.store(false, Ordering::Relaxed);
    }

    let kb_move_held = foreground && active && !game_paused && keys.action_held(&binds, keybinds::Action::MoveMod);
    let pole_cam_orbit = foreground
        && !active
        && !game_paused
        && !native_ui::is_modal_open()
        && escort::is_pole_cam_active();
    let want_mouse = (foreground
        && active
        && !game_paused
        && ((camera::enabled() && camera::mode().is_steerable()) || kb_move_held))
        || pole_cam_orbit;
    mouse::set_capture(want_mouse);

    let fappages_book_visible = !active && !game_paused && fappages::wants_book_prompt();
    let pester_match_visible = !active && !game_paused && pester::wants_match_message_prompt();
    if fappages_book_visible || pester_match_visible {
        let prompt_fired = prompt::poll_phone_book_triggered();
        let any_held = pad.held(gamepad::BTN_A)
            || pad.held(gamepad::BTN_Y)
            || keys.held(VK_RETURN as i32)
            || keys.held(VK_SPACE as i32)
            || keys.held(VK_E as i32)
            || keys.held(VK_F as i32);
        let any_pressed = pad.pressed(gamepad::BTN_A)
            || pad.pressed(gamepad::BTN_Y)
            || keys.pressed(VK_RETURN as i32)
            || keys.pressed(VK_SPACE as i32)
            || keys.pressed(VK_E as i32)
            || keys.pressed(VK_F as i32);
        if fappages_book_visible && fappages::step_book_input(now, any_held, any_pressed, prompt_fired) {
            fappages::on_book_prompt_triggered();
        } else if pester_match_visible && pester::step_match_message_input(now, any_held, any_pressed, prompt_fired) {
            pester::on_match_message_triggered();
        }
    } else {
        prompt::reset_phone_book_latch();
    }

    let crib_mods = binds.crib_used_pad_modifiers();
    let freeroam_mods = binds.freeroam_used_pad_modifiers();
    let scene_mods = binds.scene_used_pad_modifiers();
    let crib_kb_mods = binds.crib_used_kb_modifiers();
    let freeroam_kb_mods = binds.freeroam_used_kb_modifiers();
    let scene_kb_mods = binds.scene_used_kb_modifiers();
    let pad_act_ex = |a: keybinds::PadAction, exclude_mods: u32| {
        let pb = binds.get_pad(a);
        pad.bind_pressed_ex(pb.modifier, pb.button, exclude_mods)
    };
    let kb_act_ex = |a: keybinds::Action, exclude_mods: &keybinds::KbModSet| {
        keys.action_pressed_ex(&binds, a, exclude_mods.as_slice())
    };
    // Proximity alone never diverts movement or animation keys. The editor owns them
    // only after explicit entry and never while the player's own scene is running.
    let dancer_controls = !active && !game_paused && !extra_girl::pairs::editing()
        && !native_ui::is_modal_open() && !rva::is_cellphone_active();
    if !dancer_controls {
        GROUP_DISMISS_SINCE.store(0, Ordering::Relaxed);
    }
    if foreground && dancer_controls && kb_act_ex(keybinds::Action::CallGirl, &freeroam_kb_mods) {
        let message = extra_girl::call_girl(extra_girl::CallContext::FreeRoam);
        undress::request_toast("VISF+", message, 3.0);
    }
    let group = binds.group_dismiss();
    if extra_girl::pairs::hold_dismiss(dancer_controls && prompt::dancer_dismiss_visible(), &pad, group, now) {
        GROUP_DISMISS_SINCE.store(0, Ordering::Relaxed);
        return;
    }
    if !active && extra_girl::pairs::editing() {
        if !game_paused && !native_ui::is_modal_open() {
            extra_girl::pairs::controls(now, dt, &pad, &binds,
                |a| kb_act_ex(a, &scene_kb_mods), |a| pad_act_ex(a, scene_mods));
        }
        return;
    }
    if dancer_controls
        && extra_girl::pairs::request(pad_act_ex(keybinds::PadAction::PairToggle, freeroam_mods | group.modifier),
            pad_act_ex(keybinds::PadAction::PairEdit, freeroam_mods), false) {
        GROUP_DISMISS_SINCE.store(0, Ordering::Relaxed);
        return;
    }
    let pair_prompt = prompt::pair_prompt_visible();
    let crib_vis = !active && !game_paused && !pair_prompt && bootycall::crib_prompts_visible();
    let spend_k = binds.get(keybinds::Action::SpendTime);
    let spend_kb_custom = !spend_k.is_none();
    let spend_p = binds.get_pad(keybinds::PadAction::SpendTime);
    let dismiss_k = binds.get(keybinds::Action::SendHome);
    let dismiss_kb_custom = !dismiss_k.is_none();
    let dismiss_kb_is_combo = dismiss_k.0.modifier != 0 || dismiss_k.1.modifier != 0;
    let dismiss_p = binds.get_pad(keybinds::PadAction::SendHome);

    let spend_custom = crib_vis
        && (kb_act_ex(keybinds::Action::SpendTime, &crib_kb_mods)
            || pad_act_ex(keybinds::PadAction::SpendTime, crib_mods));
    let dismiss_kb_pressed = !active && !game_paused && kb_act_ex(keybinds::Action::SendHome, &crib_kb_mods);
    let guarded = extra_girl::came_along() > 0;
    let since = GROUP_DISMISS_SINCE.load(Ordering::Relaxed);
    let available = guarded && crib_vis && bootycall::dismiss_prompt_visible()
        && !native_ui::is_modal_open() && !rva::is_cellphone_active();
    let (dismiss_group, since) = group_dismiss_step(available, &pad, group, since, now);
    GROUP_DISMISS_SINCE.store(since, Ordering::Relaxed);
    let dismiss_pad_pressed = !guarded && !active && !game_paused && pad_act_ex(keybinds::PadAction::SendHome, crib_mods);
    // Singular binds (e.g. `R`/`V`/`C` on KB or `Y`/`X` on pad) only dismiss at the crib while the
    // prompt is shown so reloading, entering cars, or jumping outside the crib never accidentally
    // dismisses Mandy/escorts; 2-input combos (e.g. `Ctrl+R`, `LB+X`, `LT+X`) dismiss anytime.
    let dismiss_crib = crib_vis && (dismiss_kb_pressed || dismiss_pad_pressed);
    let dismiss_anytime = !active
        && !game_paused
        && !pair_prompt
        && bootycall::active_companion_ped().is_some()
        && ((dismiss_kb_is_combo && dismiss_kb_pressed) || (dismiss_p.modifier != 0 && dismiss_pad_pressed));
    let pad_now = pad.any_button_held();
    let pad_prev = pad.prev_any_button_held();
    if pad_now || pad_prev {
        LAST_PAD_BTN_MS.store(stamp, Ordering::Relaxed);
    }
    let kb_active = is_kb_prompt_active(
        stamp,
        pad_now,
        pad_prev,
        LAST_PAD_BTN_MS.load(Ordering::Relaxed),
        kb_any,
        LAST_KB_KEY_MS.load(Ordering::Relaxed),
    );
    let (prompt_primary, prompt_secondary) = if crib_vis {
        prompt::poll_triggered(kb_active)
    } else {
        prompt::reset_trigger_latches();
        (false, false)
    };
    let (furn_primary, furn_secondary) = if !active
        && !game_paused
        && !pair_prompt
        && bootycall::furniture_prompt_visible()
        && (furniture::has_active_target() || pole_npc::prompt_shown())
    {
        prompt::poll_furniture_triggered()
    } else {
        prompt::reset_furniture_latch();
        (false, false)
    };
    let allow_native_primary = should_allow_native_crib_slot(
        kb_active,
        spend_kb_custom,
        spend_p,
        gamepad::BTN_Y,
        prompt::slot_pad_matched(0),
        crib_mods,
        &pad,
        crib_kb_mods.as_slice(),
        &keys,
    );
    let allow_native_secondary = should_allow_native_crib_slot(
        kb_active,
        dismiss_kb_custom,
        dismiss_p,
        gamepad::BTN_X,
        prompt::slot_pad_matched(1),
        crib_mods,
        &pad,
        crib_kb_mods.as_slice(),
        &keys,
    );
    bootycall::tick_frame(
        (prompt_primary && allow_native_primary) || spend_custom,
        (prompt_secondary && allow_native_secondary && (!guarded || kb_active)) || dismiss_crib || dismiss_group,
        furn_primary,
        furn_secondary,
        dismiss_anytime,
    );

    let kb_twerk_toggle = !active
        && !game_paused
        && !keys.held(keybinds::VK_CONTROL)
        && !keys.held(keybinds::VK_MENU)
        && !keys.held(VK_SHIFT as i32)
        && keys.pressed(b'T' as i32);
    // VISF+: the controller twerk toggle is LB + D-Pad Left (upstream: LB + D-Pad Down, which stays
    // VISF+'s "teleport to her" in free roam). Keyboard T is upstream's (in a scene T is VISF+'s speed).
    let pad_twerk_toggle =
        !active && !game_paused && pad.bind_pressed_ex(gamepad::BTN_LB, gamepad::BTN_DPAD_LEFT, 0);
    strip_club::tick_frame(true, game_paused, active);
    escort::tick_frame(true, game_paused, active, kb_twerk_toggle || pad_twerk_toggle);
    flirt::tick_frame(true, game_paused, active);

    if !active {
        let post_diag = POST_EXIT_DIAG_AT_MS.load(Ordering::Acquire);
        if post_diag != 0 && now >= post_diag && POST_EXIT_DIAG_AT_MS.swap(0, Ordering::AcqRel) != 0 {
            let p0 = POST_EXIT_PEDS[0].swap(0, Ordering::AcqRel);
            let p1 = POST_EXIT_PEDS[1].swap(0, Ordering::AcqRel);
            if p0 != 0 && is_ped_live(p0) {
                undress::log_worn_summary("post-exit actor0", p0);
            }
            if p1 != 0 && is_ped_live(p1) {
                undress::log_worn_summary("post-exit actor1", p1);
                if let Some(pos) = entity_world_pos(p1) {
                    tracing::info!(
                        "intimacy[diag] post-exit actor1 pos=({:.2}, {:.2}, {:.2})",
                        pos.x,
                        pos.y,
                        pos.z
                    );
                }
            }
        }

        // VISF+ 3.2.0: the clothes keys (keyboard only: RB + a button is the game's own here) for
        // the Lucia you play, while "Keep Lucia's Clothes and Tattoos" is on.
        if !game_paused && !native_ui::is_modal_open() && clothes_lucia::keys_work() {
            for (cat, key) in [
            (clothes_choice::TOPS, keybinds::Action::ClothesTop),
            (clothes_choice::BOTTOMS, keybinds::Action::ClothesBottom),
            (clothes_choice::SHOES, keybinds::Action::ClothesShoes),
            (clothes_choice::TATTOOS, keybinds::Action::ClothesTattoos),
            ] {
                if let Some(turn) = clothes_cycle::turn(cat, kb_act_ex(key, &scene_kb_mods), now) {
                    if let Some((title, text)) = clothes_lucia::press(cat, turn, now) {
                        scene_toast(title, &text, 3.0);
                    }
                }
            }
            if kb_act_ex(keybinds::Action::ClothesDelete, &scene_kb_mods) {
                if let Some((title, text)) = clothes_lucia::delete_worn(now) {
                    scene_toast(title, &text, 4.0);
                }
            }
        }

        // 0) Fire any scheduled post-sink cigar-box modal (`ig7_crash1_10 + 6.0 s`).
        mandy_sink::poll_pending_modal();

        // 1) Process any selection made on the game's native Modal Choice Dialog (works on KB+M & Controller).
        if let Some((choice, from_mission)) = native_ui::take_choice() {
            match choice {
                native_ui::KitchenChoice::Decline => {
                    furniture::clear_pending_scene();
                    if from_mission {
                        mandy_sink::mark_declined(now);
                    }
                    tracing::info!("intimacy: player declined native choice modal (from_mission={from_mission})");
                }
                native_ui::KitchenChoice::Bikini | native_ui::KitchenChoice::Nude => {
                    let pending_furniture = if !from_mission {
                        furniture::take_pending_scene()
                    } else {
                        furniture::clear_pending_scene();
                        None
                    };
                    if let Some(player) = local_player_ped() {
                        if let Some(ppos) = entity_world_pos(player) {
                            let bootycall_partner = if !from_mission {
                                bootycall::active_scene_partner_ped()
                                    .and_then(|ped| entity_world_pos(ped).map(|pos| (ped, pos)))
                            } else {
                                None
                            };
                            let partner = bootycall_partner
                                .or_else(|| find_mandy_near(player, ppos, 16.0))
                                .or_else(|| find_nearest_ped(player, ppos, 10.0));
                            if let Some((ped, _mpos)) = partner {
                                let (anchor, yaw, anchor_filter, exit_spots, lock_veh, car_constraint) = if let Some(ft) = pending_furniture {
                                    let veh = (ft.kind.is_car() && ft.entity != 0).then_some(ft.entity);
                                    tracing::info!(
                                        "intimacy: launching {:?} context scene (anchor_type='{}', key={:#018x}, anchor=({:.2},{:.2},{:.2}), yaw={:.2}, exit_spots={}, lock_veh={:?})",
                                        ft.kind,
                                        ft.kind.anchor_type(),
                                        ft.key64,
                                        ft.anchor_pos.x,
                                        ft.anchor_pos.y,
                                        ft.anchor_pos.z,
                                        ft.anchor_yaw,
                                        ft.exit_spots.is_some(),
                                        veh,
                                    );
                                    (ft.anchor_pos, ft.anchor_yaw, Some(ft.kind.anchor_type()), ft.exit_spots, veh, ft.car_constraint)
                                } else {
                                    let y = entity_yaw(player);
                                    (rva::adjust_anchor_for_boundaries(ppos, y), y, None, None, None, None)
                                };
                                let outfit = if choice == native_ui::KitchenChoice::Bikini {
                                    OutfitChoice::MandyBikini
                                } else {
                                    OutfitChoice::FullNude
                                };
                                let roles = resolve_scene_roles(player, ped);
                                if !start_scene(
                                    roles.actor0,
                                    roles.actor1,
                                    roles.player_is_actor1,
                                    anchor,
                                    yaw,
                                    from_mission,
                                    outfit,
                                    anchor_filter,
                                    exit_spots,
                                    lock_veh,
                                    car_constraint,
                                ) && from_mission
                                {
                                    undress::request_unlock_all();
                                    mandy_sink::set_mission_paused(false);
                                }
                            } else if from_mission {
                                undress::request_unlock_all();
                                mandy_sink::set_mission_paused(false);
                            }
                        } else if from_mission {
                            undress::request_unlock_all();
                            mandy_sink::set_mission_paused(false);
                        }
                    } else if from_mission {
                        undress::request_unlock_all();
                        mandy_sink::set_mission_paused(false);
                    }
                }
            }
            return;
        }

        // While the native in-game choice dialog is open, let the game's native modal UI own all input.
        if native_ui::is_modal_open() {
            return;
        }

        if game_paused {
            return;
        }
        // Gamepad moving / repositioning controls during solo Pole Dancing and Private VIP Lap Dancing:
        // Hold pad_move_mod (RB by default) + Left Stick (XY), Right Stick / D-Pad (Z + Yaw),
        // or ResetPos (RB + L3) to snap back to default alignment.
        if escort::is_pole_dancing().is_some() || strip_club::is_lap_dancing() {
            let mv_mod = binds.move_mod_mask();
            if pad_act_ex(keybinds::PadAction::ResetPos, freeroam_mods) {
                if escort::nudge_active_pole_dance(Vec3::ZERO, 0.0, true) {
                    undress::request_toast("POSITION", "Pole dance position reset", 2.0);
                } else if strip_club::nudge_active_lap_dance(Vec3::ZERO, 0.0, true) {
                    undress::request_toast("POSITION", "Lap dance position reset", 2.0);
                }
            } else if pad.connected() && mv_mod != 0 && pad.held(mv_mod) {
                let (lx, ly) = pad.left_stick();
                let (rx, ry) = pad.right_stick();
                let dpad_z = (if pad.held(gamepad::BTN_DPAD_UP) { 1.0f32 } else { 0.0 })
                    - (if pad.held(gamepad::BTN_DPAD_DOWN) { 1.0f32 } else { 0.0 });
                let dpad_yaw = (if pad.held(gamepad::BTN_DPAD_LEFT) { 1.0f32 } else { 0.0 })
                    - (if pad.held(gamepad::BTN_DPAD_RIGHT) { 1.0f32 } else { 0.0 });
                let dz_in = if ry.abs() > 0.0 { ry } else { dpad_z };
                let yaw_in = if rx.abs() > 0.0 { -rx } else { dpad_yaw };
                if lx != 0.0 || ly != 0.0 || dz_in != 0.0 || yaw_in != 0.0 {
                    let (cam_right, cam_fwd) = camera::horizontal_basis();
                    let move_speed = 0.85 * dt;
                    let z_speed = 0.65 * dt;
                    let yaw_speed = 1.50 * dt;
                    let dxyz = cam_right
                        .scale(lx * move_speed)
                        .add(cam_fwd.scale(ly * move_speed))
                        .add(Vec3::new(0.0, 0.0, dz_in * z_speed));
                    let dyaw = yaw_in * yaw_speed;
                    if !escort::nudge_active_pole_dance(dxyz, dyaw, false) {
                        let _ = strip_club::nudge_active_lap_dance(dxyz, dyaw, false);
                    }
                }
            } else if pole_cam_orbit {
                // Native `camScriptDirector` third-person pole camera orbit (Mouse + Wheel, Right Stick + LT/RT)
                let (mdx, mdy, mwheel) = mouse::take_deltas();
                let mut dyaw = 0.0f32;
                let mut dpitch = 0.0f32;
                let mut ddist = 0.0f32;
                if mdx != 0 {
                    dyaw += (mdx as f32) * 0.0042;
                }
                if mdy != 0 {
                    dpitch += (mdy as f32) * 0.0034;
                }
                if mwheel != 0 {
                    ddist -= (mwheel as f32 / 120.0) * 0.14;
                }
                if pad.connected() && !binds.any_action_mod_held(&pad) {
                    let (rx, ry) = pad.right_stick();
                    let (lt, rt) = pad.triggers();
                    dyaw += rx * 2.1 * dt;
                    dpitch += ry * 1.45 * dt;
                    ddist += (lt - rt) * 1.2 * dt;
                }
                if dyaw != 0.0 || dpitch != 0.0 || ddist != 0.0 {
                    escort::adjust_pole_cam_orbit(dyaw, dpitch, ddist);
                }
            }
        }
        // Open Choice Dialog (KB default F7 / VODKA-Safe F5, optional custom KB+M or controller bind)
        let quick_uses_shift = binds.get(keybinds::Action::QuickStart).0.modifier == keybinds::VK_SHIFT
            || binds.get(keybinds::Action::QuickStart).1.modifier == keybinds::VK_SHIFT;
        let shift_held = !quick_uses_shift && keys.held(VK_SHIFT as i32);
        if kb_act_ex(keybinds::Action::OpenModal, &freeroam_kb_mods)
            || pad_act_ex(keybinds::PadAction::OpenModal, freeroam_mods)
        {
            if let Some(player) = local_player_ped() {
                if let Some(ppos) = entity_world_pos(player) {
                    let partner = bootycall::active_scene_partner_ped()
                        .and_then(|ped| entity_world_pos(ped).map(|pos| (ped, pos)))
                        .or_else(|| find_mandy_near(player, ppos, 16.0))
                        .or_else(|| find_nearest_ped(player, ppos, 10.0));
                    if let Some((ped, _)) = partner {
                        let is_lucia = rva::is_lucia_ped(player);
                        let in_house = !is_lucia && mandy_sink::is_in_mandy_house(ppos);
                        if in_house {
                            undress::request_freeze_for_modal(player, ped);
                            mandy_sink::set_mission_paused(true);
                            native_ui::open_kitchen_choice_modal(true);
                        } else if is_lucia {
                            let name = if rva::is_jason_ped(ped) { "Jason" } else { bootycall::active_companion_name() };
                            native_ui::open_companion_crib_choice_modal(name, false, true);
                        } else if !is_mandy_ped(ped) {
                            // Any other woman: the companion dialog ("Completely Nude" on A, VISF+ 2.3.1),
                            // not Mandy's dialog with her bikini on A.
                            let name = if bootycall::active_companion_ped() == Some(ped) {
                                bootycall::active_companion_name()
                            } else if rva::is_lucia_ped(ped) {
                                "Lucia"
                            } else {
                                "Partner"
                            };
                            native_ui::open_companion_crib_choice_modal(name, false, false);
                        } else {
                            native_ui::open_kitchen_choice_modal(false);
                        }
                    } else {
                        undress::request_toast("VISF+", "No partner NPC nearby", 3.0);
                    }
                }
            }
        }
        // Quick Start (KB default F8, Controller default LB+DpadUp): instant start / replay with
        // the nearest NPC around the player, in every situation (after any scene, booked or not).
        let quick_start = kb_act_ex(keybinds::Action::QuickStart, &freeroam_kb_mods)
            || pad_act_ex(keybinds::PadAction::QuickStart, freeroam_mods);
        if quick_start {
            if let Some(player) = local_player_ped() {
                if let Some(ppos) = entity_world_pos(player) {
                    // The booked partner (wherever she is), the live Lucia / Jason nearby, or Mandy...
                    let booked = bootycall::active_scene_partner_ped()
                        .and_then(|ped| entity_world_pos(ped).map(|pos| (ped, pos)))
                        .or_else(|| find_mandy_near(player, ppos, 14.0))
                        .map(|(ped, pos)| (ped, pos.dist(ppos)));
                    // ...and the nearest NPC around, whoever it is: since VISF+ 2.4.0 also a girl
                    // who came along (the others and the booked partner then pleasure themselves
                    // around the scene). Only a girl who is walking away is left out.
                    let leaving = extra_girl::leaving_peds();
                    // Only living humans (no animals, nobody dead or dying).
                    let nearest = rva::find_nearest_ped_where(player, ppos, QUICK_START_RADIUS_M, |ped| {
                        !leaving.contains(&ped) && !extra_girl::pairs::reserved(ped) && rva::is_living_human(ped)
                    });
                    let partner = quick_start_partner(nearest, booked);
                    if let Some(ped) = partner {
                        tracing::info!(
                            "intimacy: quick start with ped {ped:#x} (nearest NPC {:?}, booked partner {:?})",
                            nearest.map(|(p, d)| format!("{p:#x} at {d:.1} m")),
                            booked.map(|(p, d)| format!("{p:#x} at {d:.1} m"))
                        );
                        // Anchor directly where player is standing, refined via native WorldProbe against
                        // floor surface height and nearby walls/furniture.
                        let yaw = entity_yaw(player);
                        let anchor = rva::adjust_anchor_for_boundaries(ppos, yaw);
                        let roles = resolve_scene_roles(player, ped);
                        let in_house = !roles.player_is_actor1 && mandy_sink::is_in_mandy_house(ppos);
                        let choice = if shift_held { OutfitChoice::MandyBikini } else { OutfitChoice::Auto };
                        start_scene(
                            roles.actor0,
                            roles.actor1,
                            roles.player_is_actor1,
                            anchor,
                            yaw,
                            in_house,
                            choice,
                            None,
                            None,
                            None,
                            None,
                        );
                    } else {
                        undress::request_toast("VISF+", "No NPC nearby (within 25 m)", 3.0);
                        tracing::info!("intimacy: quick-start pressed but no NPC within {QUICK_START_RADIUS_M} m and no booked partner");
                    }
                }
            }
        }
        // Teleport To Partner (VISF Teleport Edition; Controller default LB+DpadDown, KB default Alt+T):
        // jumps Jason next to a booked Fappages / Pester / Mandy partner who waits at her pickup spot.
        if kb_act_ex(keybinds::Action::TeleportToPartner, &freeroam_kb_mods)
            || pad_act_ex(keybinds::PadAction::TeleportToPartner, freeroam_mods)
        {
            bootycall::request_teleport_to_companion();
        }
        // Bring Her Here (VISF Teleport Edition; Controller default LB+DpadRight, KB default Alt+C):
        // a booked partner who waits at her pickup spot is dropped off near Jason for $150.
        if kb_act_ex(keybinds::Action::CallHere, &freeroam_kb_mods)
            || pad_act_ex(keybinds::PadAction::CallHere, freeroam_mods)
        {
            bootycall::request_call_here();
        }
        mute_dualsense_outputs();
        return;
    }

    // Active scene controls (Keyboard + Mouse + XInput / DualSense Controller — all customizable via intimacy-keys.ini).
    // Yield completely while the game's Pause Menu / Mod Settings is open so menu navigation never triggers scene binds.
    if game_paused {
        mute_dualsense_outputs();
        return;
    }
    let mut wheel_consumed = false;
    let check_kb_scene = |a: keybinds::Action, wc: &mut bool| -> bool {
        let hit = kb_act_ex(a, &scene_kb_mods);
        if hit && binds.get(a).uses_wheel() {
            *wc = true;
        }
        hit
    };
    let exit_pressed = check_kb_scene(keybinds::Action::EndScene, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::EndScene, scene_mods);
    match step_pending_user_exit(
        now,
        PENDING_USER_EXIT_AT_MS.load(Ordering::Acquire),
        exit_pressed,
    ) {
        PendingExitStep::Fire => {
            PENDING_USER_EXIT_AT_MS.store(0, Ordering::Release);
            stop_scene("user exit");
            return;
        }
        PendingExitStep::Armed { exit_at_ms } => {
            PENDING_USER_EXIT_AT_MS.store(exit_at_ms, Ordering::Release);
            scene_toast("VISF+", "Ending scene...", 0.6);
            tracing::info!(
                "intimacy: user exit requested -> ending scene in {USER_EXIT_DELAY_MS}ms"
            );
        }
        PendingExitStep::Waiting | PendingExitStep::Idle => {}
    }
    // A pad combo that also changes girls (LB+D-Pad Right / Left) belongs to the girls alone:
    // the position is then changed with its keyboard keys or another pad combo.
    let stage_pad = |a: keybinds::PadAction| !binds.pad_taken_by_girl_change(a) && pad_act_ex(a, scene_mods);
    if check_kb_scene(keybinds::Action::NextStage, &mut wheel_consumed) || stage_pad(keybinds::PadAction::NextStage) {
        switch_stage(1);
    } else if check_kb_scene(keybinds::Action::PrevStage, &mut wheel_consumed) || stage_pad(keybinds::PadAction::PrevStage) {
        switch_stage(-1);
    }
    if check_kb_scene(keybinds::Action::NextPack, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::NextPack, scene_mods)
    {
        switch_pack_delta(1);
    } else if check_kb_scene(keybinds::Action::PrevPack, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::PrevPack, scene_mods)
    {
        switch_pack_delta(-1);
    }
    // Orgasm (VISF Teleport Edition; Controller default LB+D-Pad Up, KB default Alt+O): in every
    // position of every pack once it has played 15 s (the status box shows the countdown). It runs by
    // itself (build-up, peak with her built-in orgasm clip, afterglow) and then returns to the normal
    // animation. Checked before speed-up so that an old `pad_speed_up = LB+DpadUp` in
    // intimacy-keys.ini can never fire both at once.
    let orgasm_kb = check_kb_scene(keybinds::Action::Orgasm, &mut wheel_consumed);
    let orgasm_pad = pad_act_ex(keybinds::PadAction::Orgasm, scene_mods);
    // Long orgasm (keyboard default Alt+L; controller default LB + left stick pressed in and HELD
    // for 0.7 s): the same rules, with a clip of her `longOrgasm` folder and long phases.
    let long_kb = check_kb_scene(keybinds::Action::LongOrgasm, &mut wheel_consumed);
    let long_pad = {
        let pb = binds.get_pad(keybinds::PadAction::LongOrgasm);
        let held = pb.button != 0 && pad.held(pb.modifier | pb.button);
        let (fire, since) = hold_step(held, LONG_HOLD_SINCE_MS.load(Ordering::Relaxed), now_ms());
        LONG_HOLD_SINCE_MS.store(since, Ordering::Relaxed);
        fire
    };
    // "Her Auto Orgasm" (VISF+ 2.6.0): she comes by herself about as often as set, a normal or a
    // long orgasm by chance; only when the keys could start one (her position 15 s old, not coming).
    let auto = climax::auto_due(now_ms(), game_away());
    let long_orgasm = long_kb || long_pad || auto == Some(true);
    if orgasm_kb || orgasm_pad || long_orgasm || auto.is_some() {
        let t = now_ms();
        if climax::is_active() {
            // Already coming: ignore repeated presses.
        } else if let Some(wait) = climax::wait_seconds(t) {
            toast_without_hud("ORGASM", &format!("Not yet - ready in {wait} s."), 2.0);
        } else {
            let cur = SESSION.lock().map(|s| s.speed).unwrap_or(1.0);
            let clip_ms = audio::start_climax(t, long_orgasm);
            let total = if long_orgasm { climax::total_for_long_clip(clip_ms) } else { climax::total_for_clip(clip_ms) };
            climax::enter(t, cur, total, long_orgasm);
            // The next automatic one counts from this one (also after one started with the keys).
            climax::auto_plan(t);
            let double = !long_orgasm && clip_ms.is_some() && voice_pack::last_orgasm_was_double();
            let text = if long_orgasm {
                "She's coming... long and hard"
            } else if double {
                "She's coming... twice"
            } else {
                "She's coming..."
            };
            toast_without_hud("ORGASM", text, 3.0);
            tracing::info!(
                "intimacy: {}{}{}orgasm started (from {cur:.2}x, total {total} ms, clip {clip_ms:?})",
                if auto.is_some() { "automatic " } else { "" },
                if long_orgasm { "long " } else { "" },
                if double { "double " } else { "" }
            );
        }
    }
    let speed_up_shadowed = (orgasm_pad
        && binds.get_pad(keybinds::PadAction::SpeedUp) == binds.get_pad(keybinds::PadAction::Orgasm))
        || (orgasm_kb && binds.get(keybinds::Action::SpeedUp) == binds.get(keybinds::Action::Orgasm));
    // Next girl, right in the scene. Controller LB+D-Pad Right / KB Alt+G: only the scene's woman
    // turns into a random other girl (the Fappages roster with Vicki, or Lucia). Controller
    // LB+D-Pad Left / KB 2: only the extra girls around the scene do.
    let next_partner = check_kb_scene(keybinds::Action::NextGirl, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::NextGirl, scene_mods);
    let next_extras = check_kb_scene(keybinds::Action::NextExtras, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::NextExtras, scene_mods);
    for who in [(next_partner, partner_swap::Who::Partner), (next_extras, partner_swap::Who::Extras)]
        .into_iter()
        .filter_map(|(pressed, who)| pressed.then_some(who))
    {
        let (a1, strip, lucia) = SESSION
            .lock()
            .map(|s| (s.actor1, s.strip_level, s.player_is_actor1))
            .unwrap_or((0, StripLevel::None, false));
        if lucia {
            // With Lucia as the player, actor1 is Lucia herself: her look is not swapped.
            scene_toast("VISF+", "Next girl: only in Jason's scenes", 3.0);
        } else {
            // (In a scene with one of the girls the scene's woman is she, not the booked partner.)
            let own = extra_girl::girl_name(a1).unwrap_or_else(bootycall::active_companion_name);
            let strip = strip_after_change(who, strip, HER_DRESSED.load(Ordering::Relaxed));
            partner_swap::request_next(who, a1, own, &extra_girl::scene_girls(), strip, now_ms());
        }
    }
    // The direct keys (keyboard defaults 3 and 4): the scene's woman turns into Lucia / Vicki.
    for (action, name) in [(keybinds::Action::GirlLucia, "Lucia"), (keybinds::Action::GirlVicki, "Vicki")] {
        if check_kb_scene(action, &mut wheel_consumed) {
            let (a1, strip, lucia) = SESSION
                .lock()
                .map(|s| (s.actor1, s.strip_level, s.player_is_actor1))
                .unwrap_or((0, StripLevel::None, false));
            if lucia {
                scene_toast("VISF+", "Next girl: only in Jason's scenes", 3.0);
            } else {
                let own = extra_girl::girl_name(a1).unwrap_or_else(bootycall::active_companion_name);
                let strip = strip_after_change(partner_swap::Who::Partner, strip, HER_DRESSED.load(Ordering::Relaxed));
                partner_swap::request_girl(name, a1, own, strip, now_ms());
            }
        }
    }
    // Clothes on / off (keyboard default 7): the scene's woman only (VISF+ 2.5.0; before it
    // dressed everybody around, Jason and the extra girls too). One press puts what the scene
    // took off her back on, the next takes it off again. VISF+ 3.0.3: while a girl dances on a
    // pole next to the scene, the presses take turns: the scene's woman, the pole dancer, the
    // scene's woman, ... (the pole dancer starts dressed).
    let clothes_key = check_kb_scene(keybinds::Action::ClothesToggle, &mut wheel_consumed);
    let (pole_turn, pole_next) =
        clothes_key_turn(CLOTHES_KEY_POLE_NEXT.load(Ordering::Relaxed), extra_girl::has_pole_dancer());
    if clothes_key {
        CLOTHES_KEY_POLE_NEXT.store(pole_next, Ordering::Relaxed);
    }
    if clothes_key && pole_turn {
        let scene_level = SESSION.lock().map(|s| s.strip_level).unwrap_or(StripLevel::None);
        let label = match extra_girl::toggle_pole_clothes(clothes_key_level(scene_level)) {
            Some(true) => "Pole dancer's clothes: off",
            Some(false) => "Pole dancer's clothes: on",
            None => "No pole dancer",
        };
        scene_toast("OUTFIT", label, 2.5);
        tracing::info!("intimacy: clothes key -> {label}");
    } else if clothes_key {
        let scene_level = SESSION.lock().map(|s| s.strip_level).unwrap_or(StripLevel::None);
        let dressed = !HER_DRESSED.load(Ordering::Relaxed);
        HER_DRESSED.store(dressed, Ordering::Relaxed);
        let label = if dressed {
            if undress::request_restore_ped(actor1) { "Her clothes: on" } else { "Her clothes: on (she had nothing taken off)" }
        } else {
            undress::request_strip_fresh(actor1, clothes_key_level(scene_level), true);
            "Her clothes: off"
        };
        scene_toast("OUTFIT", label, 2.5);
        tracing::info!("intimacy: clothes key -> {label} (ped={actor1:#x}, scene level={scene_level:?})");
    }
    // VISF+ 3.0.4: the flashlight from the camera (keyboard default 8: Off / 30 / 60 / 100 %) and
    // its colour warmth (default 9).
    if check_kb_scene(keybinds::Action::Flashlight, &mut wheel_consumed) {
        scene_toast("LIGHT", &flashlight::step_level(), 2.5);
    }
    if check_kb_scene(keybinds::Action::FlashlightWarmth, &mut wheel_consumed) {
        scene_toast("LIGHT", &flashlight::step_warmth(), 2.5);
    }
    // VISF+ 3.1.0: what the scene's woman wears, one category per key (keyboard defaults 5, 6, Y,
    // Z; controller RB + Y, A, X, B): off, as before, the pieces of intimacy-clothes.txt.
    for (cat, key, combo) in CLOTHES_BINDS {
        // (One press: the next piece, a moment later; two quick ones: the piece before.)
        let pressed = check_kb_scene(key, &mut wheel_consumed) || pad_act_ex(combo, scene_mods);
        if let Some(turn) = clothes_cycle::turn(cat, pressed, now_ms()) {
            if partner_swap::status(actor1).1 {
                scene_toast("OUTFIT", "Wait: she is changing right now", 2.0);
            } else if let Some((title, text)) = clothes_cycle::press(cat, actor1, turn, now_ms()) {
                scene_toast(title, &text, 3.0);
            }
        }
    }
    // VISF+ 3.5.0: the piece the last clothes key brought leaves intimacy-clothes.txt for good
    // (keyboard default Delete, controller RB + LT; the first press asks).
    if check_kb_scene(keybinds::Action::ClothesDelete, &mut wheel_consumed) || pad_act_ex(keybinds::PadAction::ClothesDelete, scene_mods) {
        if partner_swap::status(actor1).1 {
            scene_toast("OUTFIT", "Wait: she is changing right now", 2.0);
        } else {
            let (title, text) = clothes_cycle::delete_worn(actor1, now_ms());
            scene_toast(title, &text, 4.0);
        }
    }
    // One more extra girl (keyboard default 1): she comes over and pleasures herself next to
    // the scene like the girls of a booking "with extra girls".
    if check_kb_scene(keybinds::Action::CallGirl, &mut wheel_consumed) {
        let lucia = SESSION.lock().map(|s| s.player_is_actor1).unwrap_or(false);
        let context = if lucia { extra_girl::CallContext::LuciaScene } else { extra_girl::CallContext::JasonScene };
        scene_toast("VISF+", extra_girl::call_girl(context), 3.0);
    }
    // "420" (keyboard default B): a joint for Jason's right hand, or away with it.
    if check_kb_scene(keybinds::Action::Smoke, &mut wheel_consumed) {
        let lucia = SESSION.lock().map(|s| s.player_is_actor1).unwrap_or(false);
        scene_toast("VISF+", smoke::on_key(!lucia), 3.0);
    }
    // Voice (VISF Teleport Edition; Controller default LB+A, KB default Alt+V): her next built-in voice.
    if check_kb_scene(keybinds::Action::CycleVoice, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::CycleVoice, scene_mods)
    {
        let name = voice_pack::cycle_voice();
        toast_without_hud("VOICE", &name, 2.0);
        tracing::info!("intimacy: partner voice -> {name}");
    }
    // Dirty talk on/off (VISF Teleport Edition; Controller default LB+View, KB default Alt+P):
    // switches between off and the chosen Dirty Talk Frequency (saved in intimacy-voices.ini).
    if check_kb_scene(keybinds::Action::ToggleTalk, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::ToggleTalk, scene_mods)
    {
        let level = voice_pack::toggle_talk();
        let text = if level > 0 { format!("ON ({level}/{})", voice_pack::TALK_LEVEL_MAX) } else { "OFF".to_owned() };
        toast_without_hud("DIRTY TALK", &text, 2.0);
        tracing::info!("intimacy: dirty talk frequency -> {level}");
    }
    // Scene sounds (keyboard; defaults Alt+S, Period, Comma): the loop of the running
    // position off / on, and one tempo folder faster / slower while the animation speed stays.
    if check_kb_scene(keybinds::Action::ToggleSounds, &mut wheel_consumed) {
        let (what, on) = scene_sfx::toggle_current();
        toast_without_hud("SOUNDS", &format!("{what}: {}", if on { "ON" } else { "OFF" }), 2.0);
        tracing::info!("intimacy: {what} -> {}", if on { "on" } else { "off" });
    }
    let sound_step = i32::from(check_kb_scene(keybinds::Action::SoundFaster, &mut wheel_consumed))
        - i32::from(check_kb_scene(keybinds::Action::SoundSlower, &mut wheel_consumed));
    if sound_step != 0 {
        let (offset, tempo, off) = scene_sfx::shift_tempo(sound_step);
        if off {
            toast_without_hud("SOUNDS", "Loop off for this position", 2.0);
        } else {
            toast_without_hud("SOUNDS", &format!("Sound tempo: {} ({offset:+}; animation speed unchanged)", tempo.dir()), 2.0);
        }
        tracing::info!("intimacy: sound tempo -> {} (offset {offset:+}, off={off})", tempo.dir());
    }
    if !speed_up_shadowed
        && (check_kb_scene(keybinds::Action::SpeedUp, &mut wheel_consumed)
            || pad_act_ex(keybinds::PadAction::SpeedUp, scene_mods))
    {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = stepped_speed(s.speed, 0.2);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            // The HUD's Speed row shows the new value at once; a message only without the HUD.
            toast_without_hud("VISF+", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x", s.speed);
        }
    } else if check_kb_scene(keybinds::Action::SpeedDown, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::SpeedDown, scene_mods)
    {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = stepped_speed(s.speed, -0.2);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            toast_without_hud("VISF+", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x", s.speed);
        }
    }
    // Fine speed steps of 0.1 (keyboard; defaults U = faster, T = slower).
    let fine_step = i32::from(check_kb_scene(keybinds::Action::SpeedFineUp, &mut wheel_consumed))
        - i32::from(check_kb_scene(keybinds::Action::SpeedFineDown, &mut wheel_consumed));
    if fine_step != 0 {
        if let Ok(mut s) = SESSION.lock() {
            s.speed = stepped_speed(s.speed, 0.1 * fine_step as f32);
            audio::update_speed(s.speed);
            face::update_speed(s.speed);
            toast_without_hud("VISF+", &format!("Speed: {:.1}x", s.speed), 2.0);
            tracing::info!("intimacy: speed -> {:.2}x (fine step)", s.speed);
        }
    }

    if check_kb_scene(keybinds::Action::CycleCamera, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::CycleCamera, scene_mods)
    {
        let m = camera::cycle_mode();
        let lbl = m.label();
        scene_toast("CAMERA", &lbl, 2.5);
        tracing::info!("intimacy: camera -> {lbl}");
    }
    if check_kb_scene(keybinds::Action::CycleOutfit, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::CycleOutfit, scene_mods)
    {
        let (next, bikini_mode, player_is_actor1) = {
            let Ok(mut s) = SESSION.lock() else { return };
            let (nl, bm) = match s.strip_level {
                StripLevel::None => (StripLevel::Bikini, true),
                StripLevel::Bikini => (StripLevel::Top, false),
                StripLevel::Top => (StripLevel::Full, false),
                _ => (StripLevel::None, false),
            };
            s.strip_level = nl;
            s.bikini_mode = bm;
            (nl, bm, s.player_is_actor1)
        };
        // The outfit key decides for both from here on (not the clothes key's "she stays dressed").
        HER_DRESSED.store(false, Ordering::Relaxed);
        CLOTHES_KEY_POLE_NEXT.store(false, Ordering::Relaxed);
        let toast_label = if bikini_mode {
            if player_is_actor1 {
                undress::request_strip(actor0, StripLevel::BottomsOnly, false);
                undress::request_strip_fresh(actor1, StripLevel::Bikini, true);
                "Keep Outfits"
            } else {
                undress::request_strip(actor0, StripLevel::Full, false);
                undress::request_strip_fresh(actor1, StripLevel::Bikini, true);
                if is_mandy_ped(actor1) { "Mandy's Bikini" } else { "Partner's Outfit" }
            }
        } else if next == StripLevel::None {
            undress::request_restore_all();
            "Original Outfits"
        } else if next == StripLevel::Top {
            undress::request_strip(actor0, StripLevel::Top, false);
            undress::request_strip_fresh(actor1, StripLevel::Top, true);
            "Top Off"
        } else {
            undress::request_strip(actor0, StripLevel::Full, false);
            undress::request_strip_fresh(actor1, StripLevel::Full, true);
            "Completely Nude"
        };
        scene_toast("OUTFIT", toast_label, 2.5);
        tracing::info!("intimacy: outfit mode -> {toast_label} (level={next:?}, bikini_mode={bikini_mode})");
    }

    // Drain raw mouse deltas once so orbit camera & optional `kb_move_mod` never fight over them.
    let (mdx, mdy, mwheel) = if want_mouse { mouse::take_deltas() } else { (0, 0, 0) };

    // Orbit camera: Mouse move + Mouse Wheel zoom, I/J/K/L + O/P keys, and Controller Right Stick + LT/RT
    let mut dyaw = 0.0f32;
    let mut dpitch = 0.0f32;
    let mut dpitch_mouse = 0.0f32;
    let mut ddist = 0.0f32;
    if want_mouse && !kb_move_held && camera::enabled() && camera::mode().is_steerable() {
        if mdx != 0 {
            dyaw += (mdx as f32) * 0.0045;
        }
        if mdy != 0 {
            dpitch_mouse = (mdy as f32) * 0.0038;
            dpitch += dpitch_mouse;
        }
        if mwheel != 0 && !wheel_consumed {
            // Scroll up (+120) zooms in (-dist), scroll down (-120) zooms out (+dist).
            ddist -= (mwheel as f32 / 120.0) * 0.18;
        }
    }
    if !kb_move_held {
        if keys.action_held(&binds, keybinds::Action::CamYawLeft) { dyaw -= 1.6 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamYawRight) { dyaw += 1.6 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamPitchUp) { dpitch += 1.2 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamPitchDown) { dpitch -= 1.2 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamZoomIn) { ddist -= 1.5 * dt; }
        if keys.action_held(&binds, keybinds::Action::CamZoomOut) { ddist += 1.5 * dt; }
    }
    if pad.connected()
        && !binds.any_action_mod_held(&pad)
        && camera::mode().is_steerable()
    {
        let (rx, ry) = pad.right_stick();
        let (lt, rt) = pad.triggers();
        dyaw += rx * 2.0 * dt;
        dpitch += ry * 1.4 * dt;
        ddist += (lt - rt) * 1.6 * dt;
    }
    if dyaw != 0.0 || dpitch != 0.0 || ddist != 0.0 {
        // Free Orbit: orbit and zoom. Jason POV / Close-Up: turn the view (zoom input is ignored there).
        camera::adjust_view(dyaw, dpitch, dpitch_mouse, ddist);
    }
    // Free Orbit: LB + RIGHT stick pans the view right / left / up / down; the camera keeps its
    // place (VISF+ 2.5.0; LB + left stick in 2.4.0). The right stick alone orbits (above); with
    // LB held it does nothing else. Not while the move modifier (RB) is held.
    if pad.connected() && camera::enabled() && camera::mode() == camera::CamMode::Orbit {
        let (act, mv) = (binds.action_mod_mask(), binds.move_mod_mask());
        if pad.held(act) && !(mv != 0 && mv != act && pad.held(mv)) {
            let (rx, ry) = pad.right_stick();
            if rx != 0.0 || ry != 0.0 {
                camera::adjust_orbit_look(rx * 1.5 * dt, ry * 1.1 * dt);
            }
            // LB + left stick up: a wider field of view; down: a narrower one (VISF+ 2.6.1).
            // Sideways does nothing. (Pressing the stick in and holding it stays the long orgasm.)
            let (_, ly) = pad.left_stick();
            if ly != 0.0 {
                camera::adjust_orbit_fov(ly * camera::ORBIT_FOV_DEG_PER_S * dt);
            }
        }
    }

    // Whole-scene positioning on KB+M: Hold `kb_move_mod` + WASD (move), E/Space (up), Q/C (down), Mouse X (rotate).
    if kb_move_held {
        let kx = (if keys.held(b'D' as i32) { 1.0f32 } else { 0.0 })
            - (if keys.held(b'A' as i32) { 1.0f32 } else { 0.0 });
        let ky = (if keys.held(b'W' as i32) { 1.0f32 } else { 0.0 })
            - (if keys.held(b'S' as i32) { 1.0f32 } else { 0.0 });
        let kz = (if keys.held(b'E' as i32) || keys.held(VK_SPACE as i32) { 1.0f32 } else { 0.0 })
            - (if keys.held(b'Q' as i32) || keys.held(b'C' as i32) { 1.0f32 } else { 0.0 });
        let kyaw = -(mdx as f32) * 0.0055;
        if kx != 0.0 || ky != 0.0 || kz != 0.0 || kyaw != 0.0 {
            let (cam_right, cam_fwd) = camera::horizontal_basis();
            let move_speed = 1.10 * dt;
            let z_speed = 0.85 * dt;
            let dxyz = cam_right
                .scale(kx * move_speed)
                .add(cam_fwd.scale(ky * move_speed))
                .add(Vec3::new(0.0, 0.0, kz * z_speed));
            apply_scene_nudge(dxyz, kyaw, false, false);
        }
    }

    // Whole-scene & individual-actor positioning on Controller:
    // - `RB + R3`: cycle nudge target (Whole Scene -> Actor 1 -> Actor 0 -> Whole Scene)
    // - `RB + L3` (`ResetPos`): reset active target (whole scene or selected actor)
    // - Hold `pad_move_mod` (`RB` by default) + Left Stick (XY), Right Stick / D-Pad (Z + Yaw)
    let mv_mod = binds.move_mod_mask();
    let cycle_nudge_target = || {
        let prev = NUDGE_MODE.load(Ordering::Relaxed);
        let next = match prev {
            2 => 1,
            1 => 0,
            _ => 2,
        };
        NUDGE_MODE.store(next, Ordering::Relaxed);
        let p_is_a1 = SESSION.lock().map(|s| s.player_is_actor1).unwrap_or(false);
        let lbl = match (next, p_is_a1) {
            (2, _) => "Whole Scene (Both)",
            (1, true) => "Player (Lucia)",
            (0, true) => "Partner",
            (1, false) => "Partner",
            _ => "Player (Jason)",
        };
        scene_toast("POSITION", &format!("Nudge target: {lbl}"), 2.0);
        tracing::info!("intimacy: alignment nudge target -> {lbl} ({next})");
    };
    if pad.connected()
        && mv_mod != 0
        && pad.bind_pressed_ex(mv_mod, gamepad::BTN_RTHUMB, scene_mods & !mv_mod)
    {
        cycle_nudge_target();
    }
    if pad_act_ex(keybinds::PadAction::ResetPos, scene_mods) {
        let cur_mode = NUDGE_MODE.load(Ordering::Relaxed);
        if cur_mode == 2 {
            if apply_scene_nudge(Vec3::ZERO, 0.0, true, true) {
                scene_toast("POSITION", "Scene position reset", 2.0);
            }
        } else {
            let target = cur_mode as usize;
            let _ = skeleton::nudge_actor(target, Vec3::ZERO, 0.0, true);
            if let Some((ped, pos, wyaw)) = skeleton::actor_world_transform(target) {
                undress::request_move_actor(ped, pos, wyaw);
            }
            scene_toast("POSITION", "Actor position reset", 2.0);
        }
    } else if pad.connected() && mv_mod != 0 && pad.held(mv_mod) {
        let (lx, ly) = pad.left_stick();
        let (rx, ry) = pad.right_stick();
        let dpad_z = (if pad.held(gamepad::BTN_DPAD_UP) { 1.0f32 } else { 0.0 })
            - (if pad.held(gamepad::BTN_DPAD_DOWN) { 1.0f32 } else { 0.0 });
        let dpad_yaw = (if pad.held(gamepad::BTN_DPAD_LEFT) { 1.0f32 } else { 0.0 })
            - (if pad.held(gamepad::BTN_DPAD_RIGHT) { 1.0f32 } else { 0.0 });
        let dz_in = if ry.abs() > 0.0 { ry } else { dpad_z };
        let yaw_in = if rx.abs() > 0.0 { -rx } else { dpad_yaw };
        if lx != 0.0 || ly != 0.0 || dz_in != 0.0 || yaw_in != 0.0 {
            let (cam_right, cam_fwd) = camera::horizontal_basis();
            let cur_mode = NUDGE_MODE.load(Ordering::Relaxed);
            if cur_mode == 2 {
                let move_speed = 1.10 * dt;
                let z_speed = 0.85 * dt;
                let yaw_speed = 1.65 * dt;
                let dxyz = cam_right
                    .scale(lx * move_speed)
                    .add(cam_fwd.scale(ly * move_speed))
                    .add(Vec3::new(0.0, 0.0, dz_in * z_speed));
                let dyaw = yaw_in * yaw_speed;
                apply_scene_nudge(dxyz, dyaw, false, false);
            } else {
                let target = cur_mode as usize;
                let move_speed = 0.38 * dt;
                let z_speed = 0.30 * dt;
                let yaw_speed = 1.20 * dt;
                let dxyz_w = cam_right
                    .scale(lx * move_speed)
                    .add(cam_fwd.scale(ly * move_speed))
                    .add(Vec3::new(0.0, 0.0, dz_in * z_speed));
                let (_, anchor_yaw) = skeleton::current_scene_anchor().unwrap_or((Vec3::ZERO, 0.0));
                let local_dxyz = dxyz_w.rotate_z(-anchor_yaw);
                let dyaw = yaw_in * yaw_speed;
                let _ = skeleton::nudge_actor(target, local_dxyz, dyaw, false);
                if let Some((ped, pos, wyaw)) = skeleton::actor_world_transform(target) {
                    undress::request_move_actor(ped, pos, wyaw);
                }
            }
        }
    }

    // Live erection angle adjustment (KB default Numpad 1/3 + optional KB+M combo or controller binds)
    if check_kb_scene(keybinds::Action::ErectDown, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::ErectDown, scene_mods)
    {
        let deg = skeleton::adjust_penis_bend(-5.0);
        tracing::info!("intimacy: penis bend -> {deg:+.0} deg");
    } else if check_kb_scene(keybinds::Action::ErectUp, &mut wheel_consumed)
        || pad_act_ex(keybinds::PadAction::ErectUp, scene_mods)
    {
        let deg = skeleton::adjust_penis_bend(5.0);
        tracing::info!("intimacy: penis bend -> {deg:+.0} deg");
    }

    // Live scene & actor alignment nudge (default Numpad, or Arrow/TKL preset, or custom intimacy-keys.ini)
    if check_kb_scene(keybinds::Action::NudgeTarget, &mut wheel_consumed) {
        cycle_nudge_target();
    }
    let shift_scene = keys.held(VK_SHIFT as i32)
        && !scene_kb_mods.as_slice().contains(&keybinds::VK_SHIFT);
    let mode = if shift_scene { 2 } else { NUDGE_MODE.load(Ordering::Relaxed) };
    let step = if mode == 2 { 0.05f32 } else { 0.02f32 };
    let mut n = Vec3::ZERO;
    if check_kb_scene(keybinds::Action::NudgeLeft, &mut wheel_consumed) { n.x -= step; }
    if check_kb_scene(keybinds::Action::NudgeRight, &mut wheel_consumed) { n.x += step; }
    if check_kb_scene(keybinds::Action::NudgeForward, &mut wheel_consumed) { n.y += step; }
    if check_kb_scene(keybinds::Action::NudgeBack, &mut wheel_consumed) { n.y -= step; }
    if check_kb_scene(keybinds::Action::NudgeDown, &mut wheel_consumed) { n.z -= step; }
    if check_kb_scene(keybinds::Action::NudgeUp, &mut wheel_consumed) { n.z += step; }
    let mut rot_step = 0.0f32;
    if check_kb_scene(keybinds::Action::NudgeRotLeft, &mut wheel_consumed) { rot_step += 15.0f32.to_radians(); }
    if check_kb_scene(keybinds::Action::NudgeRotRight, &mut wheel_consumed) { rot_step -= 15.0f32.to_radians(); }
    let reset = check_kb_scene(keybinds::Action::NudgeReset, &mut wheel_consumed);
    if reset || n != Vec3::ZERO || rot_step != 0.0 {
        if mode == 2 {
            let (cam_right, cam_fwd) = camera::horizontal_basis();
            let dxyz = cam_right
                .scale(n.x)
                .add(cam_fwd.scale(n.y))
                .add(Vec3::new(0.0, 0.0, n.z));
            if apply_scene_nudge(dxyz, rot_step, reset, true) && reset {
                scene_toast("POSITION", "Scene position reset", 2.0);
            }
        } else {
            let target = mode as usize;
            let (off, yaw) = skeleton::nudge_actor(target, n, rot_step, reset);
            if let Some((ped, pos, wyaw)) = skeleton::actor_world_transform(target) {
                undress::request_move_actor(ped, pos, wyaw);
            }
            tracing::info!(
                "intimacy: actor {target} alignment offset = ({:.3}, {:.3}, {:.3}), yaw={:.2}",
                off.x,
                off.y,
                off.z,
                yaw
            );
        }
    }

    // Drive DualSense USB HD Haptics & Adaptive Triggers synced to live scene state.
    let (cur_speed, cur_pack_idx, cur_stage_idx) = SESSION
        .lock()
        .map(|s| (s.speed, s.pack_idx, s.stage_idx))
        .unwrap_or((1.0, 0, 0));
    let stage_total = packs()
        .lock()
        .ok()
        .and_then(|g| g.get(cur_pack_idx).map(|p| p.stages.len().max(1)))
        .unwrap_or(1);
    let intensity = ((cur_stage_idx + 1) as f32 / stage_total as f32).clamp(0.25, 1.0);
    let blending = skeleton::is_blending();
    let orbit_zoom_active = camera::enabled()
        && camera::mode() == camera::CamMode::Orbit
        && pad.connected()
        && !binds.any_action_mod_held(&pad)
        && {
            let (lt, rt) = pad.triggers();
            lt > 0.05 || rt > 0.05
        };
    if !blending {
        let pelvis_dist = skeleton::actor_pelvis_distance();
        let mut fired_impact = false;
        if let Some(dist) = pelvis_dist {
            if let Ok(mut imp) = PELVIS_IMPACT.lock() {
                if let Some(strength) = imp.step(dist, dt, now) {
                    fired_impact = true;
                    LAST_THRUST_RUMBLE_MS.store(now, Ordering::Release);
                    haptics::trigger_impact_pulse(strength);
                    let rumble = trigger_pad_rumble_fallback(125, 110.0 + 135.0 * strength);
                    if !LOGGED_FIRST_THRUST_RUMBLE.swap(true, Ordering::AcqRel) {
                        tracing::info!(
                            "intimacy[rumble]: first thrust rumble fired (source=pelvis, dist={dist:.3}m, strength={strength:.2}, rumble={rumble})"
                        );
                    }
                }
            }
        }
        // Rhythmic fallback for poses where pelvises move together or stay close (e.g. oral/grinding):
        // ensures a steady speed-synced beat pulse if no discrete pelvis bottom-out fired recently.
        if !fired_impact {
            let cadence_ms = ((820.0 / cur_speed.clamp(0.4, 2.5)) as u64).clamp(280, 1400);
            let last_ms = LAST_THRUST_RUMBLE_MS.load(Ordering::Acquire);
            if last_ms == 0 || now.saturating_sub(last_ms) >= cadence_ms {
                LAST_THRUST_RUMBLE_MS.store(now, Ordering::Release);
                let beat_strength = (0.45 + 0.40 * intensity).clamp(0.45, 0.90);
                haptics::trigger_impact_pulse(beat_strength);
                let rumble = trigger_pad_rumble_fallback(105, 95.0 + 115.0 * intensity);
                if !LOGGED_FIRST_THRUST_RUMBLE.swap(true, Ordering::AcqRel) {
                    tracing::info!(
                        "intimacy[rumble]: first thrust rumble fired (source=rhythm, dist={pelvis_dist:?}, intensity={intensity:.2}, rumble={rumble})"
                    );
                }
            }
        }
    }
    haptics::set_state(true, false, cur_speed, intensity, blending);
    let trig_state = dualsense::classify_trigger_state(
        true,
        false,
        DS_TRIGGERS_ON.load(Ordering::Acquire),
        orbit_zoom_active,
        blending,
        cur_speed,
        intensity,
    );
    dualsense::update_triggers(rva::base(), trig_state);
}

extern "C" fn hook_propagate_frame_with_tick(frame: usize) {
    tick_frame();
    camera::hook_propagate_frame(frame);
}

fn env_on(name: &str) -> Option<bool> {
    std::env::var(name).ok().map(|v| {
        let s = v.trim();
        s == "1" || s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes")
    })
}

fn register_switches() {
    use bbc_mods::switches::{Choice, Switch, register, register_choice};

    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.enabled",
        label: "Intimacy Framework",
        help: "Enable paired animation framework (F7 after Mandy's sink, F8 replay near Mandy/NPC, [ ] stages, F6 camera, F10 exit).",
        get: || ENABLED.load(Ordering::Relaxed),
        set: |on| {
            ENABLED.store(on, Ordering::Relaxed);
            if !on {
                stop_scene("switch off");
                bootycall::request_abort();
                escort::request_abort("switch off");
                strip_club::request_abort("switch off");
            }
        },
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.lucia_keep_clothes",
        label: "Keep Lucia's Clothes and Tattoos",
        help: "While you play as Lucia: she always wears the outfit saved for her under [Lucia] in intimacy-clothes-saved.txt (chosen with the clothes keys, in a scene or while walking around; keyboard defaults 5, 6, Y, Z), also after loading and restarting. Off: she gets her own clothes and tattoos back.",
        get: clothes_lucia::enabled,
        set: clothes_lucia::set_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.escort_dance",
        label: "Pole Dance & Street Twerk (Lucia)",
        help: "Let Lucia/Mandy/Vicki dance on real stripper poles ([Y/E]) and twerk anywhere on foot (T / LB+D-Pad Left).",
        get: escort::enabled,
        set: escort::set_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.escort_solicit",
        label: "Street Escort Solicitation",
        help: "When Lucia twerks outdoors by a road, a passing male NPC driver can pull up, negotiate a rate, drive to a secluded spot, engage in car sex, and pay real Wallet cash.",
        get: escort::solicit_enabled,
        set: escort::set_solicit_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.strip_club_job",
        label: "Strip Club Job (The Jack of Hearts)",
        help: "Let Lucia/Mandy/Vicki clock in at The Jack of Hearts, perform stage pole shifts for live patron crowd tips, invite customers to native VIP lap dances, and offer VISF VIP happy endings for real Wallet cash.",
        get: strip_club::enabled,
        set: strip_club::set_enabled,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.lucia_fappages_mode",
        label: "Lucia Fappages Mode",
        help: "Choose whether Lucia's Fappages app lists her as an escort/dancer taking paying apartment incall clients (earn cash + 3D tips) or hires male escorts (pay cash).",
        values: || vec![
            "Take Paying Clients (Earn Cash)".to_owned(),
            "Hire Male Escorts (Pay Cash)".to_owned(),
        ],
        get: fappages::lucia_fappages_mode_choice,
        set: fappages::set_lucia_fappages_mode_choice,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.mandy_sink",
        label: "Mandy Sink Mission Hook",
        help: "Offer to stay with Mandy after fixing her sink (COM_KBOS_NEIGHB) instead of Jason rejecting her.",
        get: mandy_sink::trigger_enabled,
        set: mandy_sink::set_trigger_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.mandy_bootycall",
        label: "Mandy Phone Contact (Bootycall)",
        help: "Add Mandy to Jason's native Contacts & WhatUp! apps after Pipework (COM_KBOS_NEIGHB) so you can text her anytime in free-roam.",
        get: phone::enabled,
        set: phone::set_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.safehouse_interactions",
        label: "Apartment Furniture Prompts",
        help: "Show contextual intimacy prompts on apartment & safehouse beds, couches, chairs, tables, counters, and walls (turn OFF to keep only Spend Time, cars/outdoors, and native bed/couch/TV prompts).",
        get: bootycall::safehouse_interactions_enabled,
        set: bootycall::set_safehouse_interactions_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.auto_undress",
        label: "Auto Undress Actors",
        help: "Automatically strip clothing layers defined by each stage, add Mandy's nude body pieces, and restore original outfits on exit.",
        get: || AUTO_UNDRESS.load(Ordering::Relaxed),
        set: |on| AUTO_UNDRESS.store(on, Ordering::Relaxed),
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.erect_pose",
        label: "Male Genital Rig Posing",
        help: "Pose Jason's embedded MH_C_PenisBase..Tip bones upright during active scenes (Numpad 1/3 adjusts angle live).",
        get: skeleton::erect_enabled,
        set: skeleton::set_erect_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.breast_physics",
        label: "Breast Jiggle Physics",
        help: "Real-time 3D spring-damper physics on female SEC_L/R_Full_Breast and SEC_L/R_Mid_Breast bones.",
        get: skeleton::breast_physics_enabled,
        set: skeleton::set_breast_physics_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.butt_physics",
        label: "Booty Jiggle Physics",
        help: "Real-time 3D spring-damper physics on female MH_L_Butt, MH_R_Butt, and BM_pelvisRear bones.",
        get: skeleton::butt_physics_enabled,
        set: skeleton::set_butt_physics_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.auto_size_align",
        label: "Auto Size & Clip Alignment",
        help: "Live VICBBE/OBody-aware torso/limb clearance, vaginal/oral shaft aiming, and anti-protrusion depth guard.",
        get: skeleton::auto_size_align_enabled,
        set: skeleton::set_auto_size_align_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.scene_camera",
        label: "Scene Orbit & POV Camera",
        help: "Allow F6 / LB+RB to cycle Free Orbit, Jason POV and Cinematic Close-Up during scenes (in POV and Close-Up the right stick / mouse look around and RT / LT zoom).",
        get: camera::enabled,
        set: camera::set_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.scene_toasts",
        label: "Scene Status Notifications",
        help: "Show on-screen popups when starting a scene or switching stage, camera/POV, speed, or outfit (turn OFF for a clean HUD).",
        get: || SCENE_TOASTS.load(Ordering::Relaxed),
        set: |on| SCENE_TOASTS.store(on, Ordering::Relaxed),
    });
    // ---- VISF Teleport Edition: built-in voices & orgasm ----
    voice_pack::load_settings();
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.status_box",
        label: "VISF+ HUD",
        help: "Small panel at the bottom left: scene status (voice, position, speed, orgasm, dirty talk, buttons), waiting partner, and all mod messages. OFF = GTA's native toasts.",
        get: hud::enabled,
        set: hud::set_enabled,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.hud_auto_hide",
        label: "HUD Auto-Hide",
        help: "In a scene the VISF+ panel goes away this long after the last change and comes back with the next one: a new voice, position or girl, the scene start, her orgasm (not a new speed). Messages still show. Off / After 2 s / After 4 s (default) / After 10 s.",
        values: hud::auto_hide_choice_values,
        get: hud::auto_hide_choice_get,
        set: hud::auto_hide_choice_set,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.status_box_above_map",
        label: "HUD Above Minimap",
        help: "In scenes: ON moves the HUD up so it never covers the minimap; OFF keeps it in the bottom-left corner.",
        get: hud::above_map,
        set: hud::set_above_map,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.native_moans",
        label: "Native GTA Moans",
        help: "The characters' own GTA background moans (Jason and her). OFF (default) = only the built-in voices are heard.",
        get: voice_pack::native_moans_enabled,
        set: voice_pack::set_native_moans_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.jason_voice",
        label: "Jason Voice",
        help: "Jason's native moans and sighs (only with Native GTA Moans ON). OFF keeps Jason silent.",
        get: voice_pack::jason_voice_enabled,
        set: voice_pack::set_jason_voice_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.voice_variety",
        label: "Extra Voice Variety",
        help: "With Native GTA Moans ON: mix the built-in moans into her native moans, plus sighs, double moans and a build-up.",
        get: voice_pack::variety_enabled,
        set: voice_pack::set_variety_enabled,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.companion_talk",
        label: "Companion Dirty Talk",
        help: "How often a booked partner who follows you talks dirty, on foot and in the car (rarely: asks you to pull over). 0 = never, 2 = about every 80 s, 4 = very often.",
        values: voice_pack::talk_choice_values,
        get: voice_pack::companion_choice_get,
        set: voice_pack::companion_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.her_auto_orgasm",
        label: "Her Auto Orgasm",
        help: "The woman of the scene comes by herself, at random times about this often: Off (default) / About every 1, 2, 5 or 8 min (each time 60-140 % of it). By chance a normal or (4 in 10) a long orgasm, exactly as with the orgasm keys: only once her position has played 15 s, never during another one. An orgasm started with the keys starts the count anew.",
        values: climax::auto_choice_values,
        get: climax::auto_choice_get,
        set: climax::auto_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.extra_orgasms",
        label: "Extra Girl Orgasms",
        help: "Extra girls next to a scene (chat reply \"... with extra girls\"): how often one of them has an orgasm of her own, with a clip from the current voice pack. 0 = never, 1 = rare (about every 4 minutes per girl), 4 = very often (about every 30 s).",
        values: voice_pack::extra_orgasm_choice_values,
        get: voice_pack::extra_orgasm_choice_get,
        set: voice_pack::extra_orgasm_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.extra_volume",
        label: "Extra Girl Volume",
        help: "How loud the extra girls next to a scene are, in percent of Voice Volume: 20 / 40 / 60 / 80 / 100. Default 40. Their clips come from the folder voices\\generic (moans and orgasm) if it has clips.",
        values: voice_pack::extra_volume_choice_values,
        get: voice_pack::extra_volume_choice_get,
        set: voice_pack::extra_volume_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.talk_frequency",
        label: "Dirty Talk Frequency",
        help: "How often she talks during scenes: 0 = never, 2 = normal, 4 = very often (at 4 three of four moan beats bring a phrase, 2 s after the last one ended; never during oral). In a scene LB+View / Alt+P switches it off and on.",
        values: voice_pack::talk_choice_values,
        get: voice_pack::talk_choice_get,
        set: voice_pack::talk_choice_set,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.oral_sounds",
        label: "Oral Sounds",
        help: "Oral positions: a looping wet mouth sound in the tempo of the animation (slow / normal / fast). Files: mods\\intimacy\\sounds\\oral.",
        get: scene_sfx::oral_enabled,
        set: scene_sfx::set_oral_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.clap_sounds",
        label: "Clapping Sounds",
        help: "Sex positions (missionary, doggy, cowgirl, ...): a looping skin-clapping sound in the tempo of the animation. Files: mods\\intimacy\\sounds\\clap.",
        get: scene_sfx::clap_enabled,
        set: scene_sfx::set_clap_enabled,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.sound_volume",
        label: "Scene Sound Volume",
        help: "Volume of the mouth and clapping loops (independent of Voice Volume).",
        values: scene_sfx::volume_choice_values,
        get: scene_sfx::volume_choice_get,
        set: scene_sfx::volume_choice_set,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.distance_volume",
        label: "Distance Volume",
        help: "Her voice, her chatter and the scene loops get quieter the further she is from the camera (full volume up to 2 m, half at 4 m, a quarter at 8 m). OFF = always full volume.",
        get: listener::enabled,
        set: listener::set_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.all_animations",
        label: "All Animations",
        help: "Every scene plays the positions of ALL packs (bed, couch, chair, table, wall, car), one after the other; it starts with the ones made for the place. Positions made for other furniture may need moving with RB + left stick. OFF = only the pack of the place.",
        get: || ALL_ANIMATIONS.load(Ordering::Relaxed),
        set: |on| ALL_ANIMATIONS.store(on, Ordering::Relaxed),
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.hud_extended",
        label: "Extended Info",
        help: "VISF+ HUD. OFF (default): in a scene Voice, Position, Speed, Orgasm, Girl and Sound (plus keys and messages); outside scenes no panel, only messages. ON: also Dirty talk, Volume, Distance, the playing audio files, and the partner panel outside scenes.",
        get: hud::extended,
        set: hud::set_extended,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.phrases_over_moans",
        label: "Phrases Over Moans",
        help: "ON (default): in a scene her phrases play on top of her moans, the moaning goes on. OFF: a phrase plays alone and the moaning waits until it is over.",
        get: voice_pack::phrase_overlay_enabled,
        set: voice_pack::set_phrase_overlay_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.phone_auto_close",
        label: "Phone: Close After Booking",
        help: "ON (default): after her answer to your booking reply the phone backs out of the chat and is put away by itself (about 2.5 s later). OFF: it stays open until you put it away.",
        get: phone::auto_close_enabled,
        set: phone::set_auto_close_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420",
        label: "420",
        help: "ON (default): in one of Jason's scenes the joint key (keyboard, default B) switches 420 on: a joint in his right hand, a drag every 5-10 s, smoke breathed out, also in all his next scenes (a new scene lights it by itself). The key again switches 420 off and puts the joint away. OFF: the key does nothing.",
        get: smoke::enabled,
        set: smoke::set_enabled,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_amount",
        label: "420: Smoke",
        help: "How much smoke Jason breathes out after a drag: Off / Light / Normal (default) / Thick.",
        values: smoke::smoke_choice_values,
        get: smoke::smoke_choice_get,
        set: smoke::smoke_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_high",
        label: "420: High",
        help: "The joint makes Jason high with the game's own intoxication (swaying camera): every drag adds to it, up to the setting (Off / Light / Medium (default) / Strong). Muffled sound and screen effects follow it. Once the joint is put away, all of it wears off within \"420: Wear-off Time\". Off: no high, no effects. Needs ViceHook.",
        values: smoke::high_choice_values,
        get: smoke::high_choice_get,
        set: smoke::high_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_screen",
        label: "420: Screen Effects",
        help: "The mod's own picture effects while Jason is high: a colour haze over the picture, a dark frame that breathes, rings of light that run outwards. Off / Light / Medium (default) / Strong. They come in with the drags, are as strong as the high and are gone with it. Works at once.",
        values: smoke::screen_choice_values,
        get: smoke::screen_choice_get,
        set: smoke::screen_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_colours",
        label: "420: Screen Colours",
        help: "The colours of \"420: Screen Effects\": Rainbow (default; slowly goes around all colours) / Green Haze / Purple Haze / Warm Glow. Works at once.",
        values: smoke::colour_choice_values,
        get: smoke::colour_choice_get,
        set: smoke::colour_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_fade",
        label: "420: Wear-off Time",
        help: "Once the joint is put away (or the scene ends), ALL effects of the high fade evenly and are completely gone after this time: the swaying camera, the muffled sound, the screen effects. 30 s / 45 s (default) / 60 s.",
        values: smoke::fade_choice_values,
        get: smoke::fade_choice_get,
        set: smoke::fade_choice_set,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_screen_fx",
        label: "420: Game Screen Effect",
        help: "ON (default): while Jason is high the game's own weed picture effect (washed-out colours, bloom) is asked for as well. The game only shows it where no area or weather effect of its own is active, which is rare - \"420: Screen Effects\" are the ones you always see.",
        get: smoke::visual_enabled,
        set: smoke::set_visual_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.voice_click_filter",
        label: "Voice Click Filter",
        help: "OFF (default): the voice packs and sounds play exactly as their files are. ON: clicks and crackle inside a file (single samples that stick out, harsh crackle bursts) are smoothed while it plays; clean sound is left alone. Try it if her voice, the chatter or the moans crackle. Takes effect with the next clip.",
        get: voice_pack::declick_enabled,
        set: voice_pack::set_declick_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_muffled",
        label: "420: Muffled Sound",
        help: "ON (default): while Jason is high the mod's own sounds (her voice, the loops, the extra girls) sound muffled, slightly bassy and quieter, as strong as the high is.",
        get: smoke::muffle_enabled,
        set: smoke::set_muffle_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.smoke_420_turned",
        label: "420: Turn Joint Around",
        help: "Turn this on if the joint sits in his hand the wrong way round (burning end at his mouth). Works at once, also while he holds it.",
        get: smoke::turned,
        set: smoke::set_turned,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.club_dancers",
        label: "Club Dancers",
        help: "Scenes at a strip club (Jack of Hearts, Delights, NINE1NINE): after 30-120 s, 2-3 dancers walk over and dance next to you. Needs ViceHook (comes with Kerosene).",
        get: club_dancers::enabled,
        set: club_dancers::set_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.personal_naming",
        label: "Personal Naming",
        help: "Adds voice folders whose name contains \"Personal\" (your own packs; none is shipped any more) to Partner Voice, Auto and LB+A / Alt+V cycling. OFF by default.",
        get: voice_pack::personal_enabled,
        set: voice_pack::set_personal_enabled,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.orgasm_hint",
        label: "Button Hint Toast (HUD off)",
        help: "Only with VISF+ HUD off: show the orgasm and voice buttons as a toast when a scene starts.",
        get: || ORGASM_HINT.load(Ordering::Relaxed),
        set: |on| ORGASM_HINT.store(on, Ordering::Relaxed),
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.secret_voice",
        label: "Secret Girl Voice",
        help: "Adds your own voice folders whose name starts with \"Secret Girl\" to Partner Voice, Auto and LB+A / Alt+V cycling. OFF by default.",
        get: voice_pack::secret_enabled,
        set: voice_pack::set_secret_enabled,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.partner_voice",
        label: "Partner Voice",
        help: "Built-in voice for her moans, phrases and orgasms (in a scene: LB+A / Alt+V cycles). Auto gives every woman her own fixed voice.",
        values: voice_pack::voice_choice_values,
        get: voice_pack::voice_choice_get,
        set: voice_pack::voice_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.voice_volume",
        label: "Voice Volume",
        help: "Volume of the built-in moans, phrases and orgasm sounds (native GTA voices follow the game volume).",
        values: voice_pack::volume_choice_values,
        get: voice_pack::volume_choice_get,
        set: voice_pack::volume_choice_set,
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.flirt",
        label: "Club & Street Flirting (Jason)",
        help: "Show native Flirt prompts on women in Vice City clubs & on the streets — smooth or bold lines with real rejection odds; take her home if she's into you!",
        get: || flirt::is_enabled(),
        set: |on| flirt::set_enabled(on),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.flirt_difficulty",
        label: "Flirt Rejection Chance",
        help: "Adjust how often club & street women reject Jason's flirting (Pester dating app matches NEVER reject).",
        values: || flirt::FlirtDifficulty::labels().iter().map(|&s| s.to_owned()).collect(),
        get: || flirt::difficulty_idx(),
        set: |i| flirt::set_difficulty_idx(i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.rumble_level",
        label: "Controller Rumble",
        help: "Vibration strength (Off / Low / Medium / High) for thrust impacts, scene start, stage switches, and Flirt accepts across DualSense, Xbox, and Bluetooth controllers.",
        values: || RUMBLE_NAMES.iter().map(|&s| s.to_owned()).collect(),
        get: || RUMBLE_CHOICE.load(Ordering::Acquire),
        set: |i| RUMBLE_CHOICE.store(i.min(RUMBLE_NAMES.len() - 1), Ordering::Release),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.dismiss_all_followers",
        label: "Dismiss All Followers",
        help: "Immediately dismiss your active companion and remove ALL NPC followers from the player's group.",
        values: || vec![
            "Ready (Step Right to Dismiss)".to_owned(),
            "Dismissing All Followers...".to_owned(),
        ],
        get: || usize::from(bootycall::is_dismiss_all_pending()),
        set: |i| {
            if i == 1 {
                if is_scene_active() {
                    stop_scene("dismiss all followers");
                }
                bootycall::request_dismiss_all_followers();
            }
        },
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.ds_haptics",
        label: "DualSense HD Haptics",
        help: "Strength of 48 kHz DualSense USB voice-coil haptic feedback synced to scene rhythm and stage transitions.",
        values: || HAPTICS_NAMES.iter().map(|&s| s.to_owned()).collect(),
        get: || DS_HAPTICS_CHOICE.load(Ordering::Acquire),
        set: |i| {
            DS_HAPTICS_CHOICE.store(i.min(HAPTICS_NAMES.len() - 1), Ordering::Release);
            apply_haptics_setting();
        },
    });
    register(Switch {
        group: VISF_MENU_NAME,
        key: "intimacy.ds_triggers",
        label: "DualSense Adaptive Triggers",
        help: "Drives L2/R2 adaptive trigger feedback during active Intimacy scenes on PlayStation DualSense controllers.",
        get: || DS_TRIGGERS_ON.load(Ordering::Acquire),
        set: |on| {
            DS_TRIGGERS_ON.store(on, Ordering::Release);
            if !on {
                dualsense::update_triggers(rva::base(), dualsense::IntimacyTriggerState::Off);
            }
        },
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pack",
        label: "Animation Pack",
        help: "Choose which drop-in animation pack from mods/intimacy/packs/ plays when a scene starts.",
        values: || {
            let Ok(g) = packs().lock() else { return vec!["default".into()] };
            if g.is_empty() {
                return vec!["MISSING! Extract mods/intimacy/packs/".into()];
            }
            g.iter().map(|p| format!("{} ({} stages)", p.name, p.stages.len())).collect()
        },
        get: || SELECTED_PACK.load(Ordering::Relaxed),
        set: |i| {
            SELECTED_PACK.store(i, Ordering::Relaxed);
            SELECTED_STAGE.store(0, Ordering::Relaxed);
            // A pack picked here wins over the automatic choice (also over Lucia's own packs).
            PACK_MANUALLY_SELECTED.store(true, Ordering::Relaxed);
        },
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.device_view",
        label: "Show Keybinds",
        help: "Shows only keyboard & mouse binds or only controller binds. Does not change presets or intimacy-keys.ini.",
        values: || vec!["Keyboard & Mouse".to_owned(), "Controller".to_owned()],
        get: device_view_get,
        set: device_view_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_preset",
        label: "KB+M Preset",
        help: "Switch all VISF+ keyboard & mouse binds at once (Default Full KB, TKL/60% without Numpad, VODKA-Safe without F7/F10, or Custom in intimacy-keys.ini / BBC Mod Manager).",
        values: || vec![
            keybinds::Preset::Default.label().to_owned(),
            keybinds::Preset::Tkl.label().to_owned(),
            keybinds::Preset::VodkaSafe.label().to_owned(),
            keybinds::Preset::VodkaTkl.label().to_owned(),
            keybinds::Preset::Custom.label().to_owned(),
        ],
        get: || keybinds::current().preset as usize,
        set: |i| keybinds::apply_preset(keybinds::Preset::from_choice_idx(i)),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.controller_swap",
        label: "Controller Preset",
        help: "Switch all VISF+ controller binds at once (Standard LB Actions / RB Move, Swapped RB Actions / LB Move, or Custom in BBC Mod Manager).",
        values: || vec![
            "Standard (L1/LB Actions / R1/RB Move)".to_owned(),
            "Swapped (R1/RB Actions / L1/LB Move)".to_owned(),
            "Custom (intimacy-keys.ini)".to_owned(),
        ],
        get: || match keybinds::current().detect_pad_preset() {
            "standard" => 0,
            "swapped" => 1,
            _ => 2,
        },
        set: |i| match i {
            0 => keybinds::set_controller_swap(false),
            1 => keybinds::set_controller_swap(true),
            _ => {}
        },
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_spend_time",
        label: "Pad: Spend Time (Partner)",
        help: "Optional custom controller combo for 'Spend Time With Mandy / Escort' at a safehouse.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SpendTime),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SpendTime),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SpendTime, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_send_home",
        label: "Pad: Dismiss Partner",
        help: "Optional custom controller combo to Send Mandy / Escort Home anytime during a hangout.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SendHome),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SendHome),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SendHome, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_pair_toggle",
        label: "Pad: Invite Boy / Stop Intimacy",
        help: "Near an extra dancer, invite a Fappages partner or release her. Only in free roam. Default X.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::PairToggle),
        get: || keybinds::pad_choice_get(keybinds::PadAction::PairToggle),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::PairToggle, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_pair_edit",
        label: "Pad: Edit Extra Pair",
        help: "Edit the nearby pair. End Scene leaves editing and both continue.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::PairEdit),
        get: || keybinds::pad_choice_get(keybinds::PadAction::PairEdit),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::PairEdit, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_quick_start",
        label: "Pad: Quick Start",
        help: "Controller combo that starts a scene with the nearest NPC around you (within 25 m), after any scene and in any situation; a booked partner is preferred only when she is about as near (saved in intimacy-keys.ini).",
        values: || keybinds::pad_choice_values(keybinds::PadAction::QuickStart),
        get: || keybinds::pad_choice_get(keybinds::PadAction::QuickStart),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::QuickStart, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_end_scene",
        label: "Pad: End Scene",
        help: "Controller combo to end an active scene and restore outfits & camera.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::EndScene),
        get: || keybinds::pad_choice_get(keybinds::PadAction::EndScene),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::EndScene, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_open_modal",
        label: "Pad: Choice Dialog",
        help: "Optional controller combo to open the native Choice Dialog.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::OpenModal),
        get: || keybinds::pad_choice_get(keybinds::PadAction::OpenModal),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::OpenModal, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_next_stage",
        label: "Pad: Next Stage",
        help: "Controller combo to advance to the next animation stage.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::NextStage),
        get: || keybinds::pad_choice_get(keybinds::PadAction::NextStage),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::NextStage, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_prev_stage",
        label: "Pad: Previous Stage",
        help: "Controller combo to go back to the previous animation stage.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::PrevStage),
        get: || keybinds::pad_choice_get(keybinds::PadAction::PrevStage),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::PrevStage, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_speed_up",
        label: "Pad: Speed Up",
        help: "Controller combo to increase scene playback speed.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SpeedUp),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SpeedUp),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SpeedUp, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_speed_down",
        label: "Pad: Speed Down",
        help: "Controller combo to decrease scene playback speed.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::SpeedDown),
        get: || keybinds::pad_choice_get(keybinds::PadAction::SpeedDown),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::SpeedDown, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_cycle_camera",
        label: "Pad: Cycle Camera",
        help: "Controller combo to cycle Orbit / POV / Close-Up camera angles.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::CycleCamera),
        get: || keybinds::pad_choice_get(keybinds::PadAction::CycleCamera),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::CycleCamera, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_teleport_to_partner",
        label: "Pad: Teleport To Partner",
        help: "Free-roam: teleport next to a booked Fappages / Pester / Mandy partner waiting at her pickup spot (on foot).",
        values: || keybinds::pad_choice_values(keybinds::PadAction::TeleportToPartner),
        get: || keybinds::pad_choice_get(keybinds::PadAction::TeleportToPartner),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::TeleportToPartner, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_call_here",
        label: "Pad: Bring Partner Here ($150)",
        help: "Free-roam: a booked partner who waits at her pickup spot is dropped off near you for $150 and walks over.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::CallHere),
        get: || keybinds::pad_choice_get(keybinds::PadAction::CallHere),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::CallHere, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_orgasm",
        label: "Pad: Orgasm",
        help: "In a scene, once the position has played 15 s: she comes (runs by itself, then the position continues).",
        values: || keybinds::pad_choice_values(keybinds::PadAction::Orgasm),
        get: || keybinds::pad_choice_get(keybinds::PadAction::Orgasm),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::Orgasm, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_long_orgasm",
        label: "Pad: Long Orgasm (hold)",
        help: "In a scene, once the position has played 15 s: hold this combo for 0.7 s and she comes long (a clip of her longOrgasm folder, or her longest orgasm clip).",
        values: || keybinds::pad_choice_values(keybinds::PadAction::LongOrgasm),
        get: || keybinds::pad_choice_get(keybinds::PadAction::LongOrgasm),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::LongOrgasm, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_cycle_voice",
        label: "Pad: Next Voice",
        help: "In a scene: switch her to the next built-in voice.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::CycleVoice),
        get: || keybinds::pad_choice_get(keybinds::PadAction::CycleVoice),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::CycleVoice, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_next_girl",
        label: "Pad: Next Girl",
        help: "In a scene: only the woman you are with turns into a random other girl: one of the Fappages roster (Vicki is one of them) or Lucia. A position change on the same combo is switched off.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::NextGirl),
        get: || keybinds::pad_choice_get(keybinds::PadAction::NextGirl),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::NextGirl, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_next_extras",
        label: "Pad: Next Extra Girls",
        help: "In a scene: only the extra girls around the scene turn into random other girls (Fappages roster with Vicki, or Lucia), one after the other. A position change on the same combo is switched off.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::NextExtras),
        get: || keybinds::pad_choice_get(keybinds::PadAction::NextExtras),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::NextExtras, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_clothes_top",
        label: "Pad: Her Top",
        help: "In a scene: her next top (off, as before, intimacy-clothes.txt), by chance. Default RB+Y. If you pick a combo another action has, both happen.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::ClothesTop),
        get: || keybinds::pad_choice_get(keybinds::PadAction::ClothesTop),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::ClothesTop, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_clothes_bottom",
        label: "Pad: Her Bottom",
        help: "In a scene: her next pants, skirt or panties, by chance. Default RB+A.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::ClothesBottom),
        get: || keybinds::pad_choice_get(keybinds::PadAction::ClothesBottom),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::ClothesBottom, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_clothes_shoes",
        label: "Pad: Her Shoes",
        help: "In a scene: her next shoes, by chance. Default RB+X.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::ClothesShoes),
        get: || keybinds::pad_choice_get(keybinds::PadAction::ClothesShoes),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::ClothesShoes, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_clothes_tattoos",
        label: "Pad: Her Tattoos",
        help: "In a scene: her next set of tattoos, by chance. Default RB+B.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::ClothesTattoos),
        get: || keybinds::pad_choice_get(keybinds::PadAction::ClothesTattoos),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::ClothesTattoos, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_clothes_delete",
        label: "Pad: Delete This Piece",
        help: "In a scene: the piece the last clothes combo brought leaves intimacy-clothes.txt for good. Asks first: press twice. Default RB+LT.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::ClothesDelete),
        get: || keybinds::pad_choice_get(keybinds::PadAction::ClothesDelete),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::ClothesDelete, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_toggle_talk",
        label: "Pad: Dirty Talk On/Off",
        help: "In a scene: turn her phrases on or off (same as the Dirty Talk switch).",
        values: || keybinds::pad_choice_values(keybinds::PadAction::ToggleTalk),
        get: || keybinds::pad_choice_get(keybinds::PadAction::ToggleTalk),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::ToggleTalk, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_cycle_outfit",
        label: "Pad: Cycle Outfit",
        help: "Controller combo to cycle Bikini / Top Off / Full Nude / Original Outfits.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::CycleOutfit),
        get: || keybinds::pad_choice_get(keybinds::PadAction::CycleOutfit),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::CycleOutfit, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_next_pack",
        label: "Pad: Next Pack",
        help: "Controller combo to jump to the next animation pack mid-scene.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::NextPack),
        get: || keybinds::pad_choice_get(keybinds::PadAction::NextPack),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::NextPack, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_prev_pack",
        label: "Pad: Previous Pack",
        help: "Controller combo to jump to the previous animation pack mid-scene.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::PrevPack),
        get: || keybinds::pad_choice_get(keybinds::PadAction::PrevPack),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::PrevPack, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.pad_move_mod",
        label: "Pad: Move Scene (Hold)",
        help: "Controller button held with sticks/D-pad to move, lift, and rotate the whole scene.",
        values: || keybinds::pad_choice_values(keybinds::PadAction::MoveMod),
        get: || keybinds::pad_choice_get(keybinds::PadAction::MoveMod),
        set: |i| keybinds::pad_choice_set(keybinds::PadAction::MoveMod, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_spend_time",
        label: "KB+M: Spend Time (Partner)",
        help: "Native keycap KB+M bind (e.g. Game Prompt F, E, Ctrl+E, Q+E) for 'Spend Time With Mandy / Escort' at a safehouse.",
        values: || keybinds::choice_values(keybinds::Action::SpendTime),
        get: || keybinds::choice_get(keybinds::Action::SpendTime),
        set: |i| keybinds::choice_set(keybinds::Action::SpendTime, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_send_home",
        label: "KB+M: Dismiss Partner",
        help: "Native keycap KB+M bind (e.g. Game Prompt Space, Ctrl+R, Shift+R, Q+R) to Send Mandy / Escort Home.",
        values: || keybinds::choice_values(keybinds::Action::SendHome),
        get: || keybinds::choice_get(keybinds::Action::SendHome),
        set: |i| keybinds::choice_set(keybinds::Action::SendHome, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_quick_start",
        label: "KB+M: Quick Start",
        help: "KB+M key, combo, or mouse button to quick-start or replay a scene near Mandy or an escort (saved in intimacy-keys.ini).",
        values: || keybinds::choice_values(keybinds::Action::QuickStart),
        get: || keybinds::choice_get(keybinds::Action::QuickStart),
        set: |i| keybinds::choice_set(keybinds::Action::QuickStart, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_end_scene",
        label: "KB+M: End Scene",
        help: "KB+M key, combo, or mouse button to end an active scene and restore outfits & camera.",
        values: || keybinds::choice_values(keybinds::Action::EndScene),
        get: || keybinds::choice_get(keybinds::Action::EndScene),
        set: |i| keybinds::choice_set(keybinds::Action::EndScene, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_open_modal",
        label: "KB+M: Choice Dialog",
        help: "KB+M key or combo to open the native Choice Dialog (saved in intimacy-keys.ini).",
        values: || keybinds::choice_values(keybinds::Action::OpenModal),
        get: || keybinds::choice_get(keybinds::Action::OpenModal),
        set: |i| keybinds::choice_set(keybinds::Action::OpenModal, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_next_stage",
        label: "KB+M: Next Stage",
        help: "KB+M key, combo, mouse button, or scroll wheel to advance to the next animation stage.",
        values: || keybinds::choice_values(keybinds::Action::NextStage),
        get: || keybinds::choice_get(keybinds::Action::NextStage),
        set: |i| keybinds::choice_set(keybinds::Action::NextStage, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_prev_stage",
        label: "KB+M: Previous Stage",
        help: "KB+M key, combo, mouse button, or scroll wheel to go back to the previous animation stage.",
        values: || keybinds::choice_values(keybinds::Action::PrevStage),
        get: || keybinds::choice_get(keybinds::Action::PrevStage),
        set: |i| keybinds::choice_set(keybinds::Action::PrevStage, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_speed_up",
        label: "KB+M: Speed Up",
        help: "KB+M key, combo, or scroll wheel to increase scene playback speed.",
        values: || keybinds::choice_values(keybinds::Action::SpeedUp),
        get: || keybinds::choice_get(keybinds::Action::SpeedUp),
        set: |i| keybinds::choice_set(keybinds::Action::SpeedUp, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_speed_down",
        label: "KB+M: Speed Down",
        help: "KB+M key, combo, or scroll wheel to decrease scene playback speed.",
        values: || keybinds::choice_values(keybinds::Action::SpeedDown),
        get: || keybinds::choice_get(keybinds::Action::SpeedDown),
        set: |i| keybinds::choice_set(keybinds::Action::SpeedDown, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_cycle_camera",
        label: "KB+M: Cycle Camera",
        help: "KB+M key, combo, or mouse button to cycle Orbit / POV / Close-Up camera angles.",
        values: || keybinds::choice_values(keybinds::Action::CycleCamera),
        get: || keybinds::choice_get(keybinds::Action::CycleCamera),
        set: |i| keybinds::choice_set(keybinds::Action::CycleCamera, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_teleport_to_partner",
        label: "KB+M: Teleport To Partner",
        help: "Free-roam: teleport next to a booked Fappages / Pester / Mandy partner waiting at her pickup spot (on foot).",
        values: || keybinds::choice_values(keybinds::Action::TeleportToPartner),
        get: || keybinds::choice_get(keybinds::Action::TeleportToPartner),
        set: |i| keybinds::choice_set(keybinds::Action::TeleportToPartner, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_call_here",
        label: "KB+M: Bring Partner Here ($150)",
        help: "Free-roam: a booked partner who waits at her pickup spot is dropped off near you for $150 and walks over.",
        values: || keybinds::choice_values(keybinds::Action::CallHere),
        get: || keybinds::choice_get(keybinds::Action::CallHere),
        set: |i| keybinds::choice_set(keybinds::Action::CallHere, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_orgasm",
        label: "KB+M: Orgasm",
        help: "In a scene, once the position has played 15 s: she comes (runs by itself, then the position continues).",
        values: || keybinds::choice_values(keybinds::Action::Orgasm),
        get: || keybinds::choice_get(keybinds::Action::Orgasm),
        set: |i| keybinds::choice_set(keybinds::Action::Orgasm, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_long_orgasm",
        label: "KB+M: Long Orgasm",
        help: "In a scene, once the position has played 15 s: she comes long (a clip of her longOrgasm folder, or her longest orgasm clip).",
        values: || keybinds::choice_values(keybinds::Action::LongOrgasm),
        get: || keybinds::choice_get(keybinds::Action::LongOrgasm),
        set: |i| keybinds::choice_set(keybinds::Action::LongOrgasm, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_clothes_toggle",
        label: "KB+M: Her Clothes On / Off",
        help: "In a scene: one press puts the clothes back on the woman you are with (only her: you and the girls around stay as you are), the next takes them off again. While they are on, a new position or a change of girl does not undress her. Default 7.",
        values: || keybinds::choice_values(keybinds::Action::ClothesToggle),
        get: || keybinds::choice_get(keybinds::Action::ClothesToggle),
        set: |i| keybinds::choice_set(keybinds::Action::ClothesToggle, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_flashlight",
        label: "KB+M: Flashlight",
        help: "In a scene: a light from the camera onto what you look at (no lamp to be seen). Each press: Off -> 30% -> 60% -> 100% -> Off. It goes out when the scene ends. Needs ViceHook (Kerosene). Default 8.",
        values: || keybinds::choice_values(keybinds::Action::Flashlight),
        get: || keybinds::choice_get(keybinds::Action::Flashlight),
        set: |i| keybinds::choice_set(keybinds::Action::Flashlight, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_flashlight_warmth",
        label: "KB+M: Flashlight Colour",
        help: "In a scene: the flashlight's colour warmth, one step per press: Neutral (5000 K) -> Warm (3500 K) -> Very Warm (2700 K) -> Cool (6500 K). Default 9.",
        values: || keybinds::choice_values(keybinds::Action::FlashlightWarmth),
        get: || keybinds::choice_get(keybinds::Action::FlashlightWarmth),
        set: |i| keybinds::choice_set(keybinds::Action::FlashlightWarmth, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_clothes_top",
        label: "KB+M: Her Top",
        help: "In a scene, or anywhere while you play as Lucia: her next top, bra or dress: off -> as before -> the entries under [Tops] in intimacy-clothes.txt (next to the game, edit it with any text editor). Press twice quickly for the one before. Default 5.",
        values: || keybinds::choice_values(keybinds::Action::ClothesTop),
        get: || keybinds::choice_get(keybinds::Action::ClothesTop),
        set: |i| keybinds::choice_set(keybinds::Action::ClothesTop, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_clothes_bottom",
        label: "KB+M: Her Bottom",
        help: "In a scene, or anywhere while you play as Lucia: her next pants, skirt or panties: a random entry under [Bottoms] in intimacy-clothes.txt, none twice before all were there. Press twice quickly to go back (the last pieces, her own, off). Default 6.",
        values: || keybinds::choice_values(keybinds::Action::ClothesBottom),
        get: || keybinds::choice_get(keybinds::Action::ClothesBottom),
        set: |i| keybinds::choice_set(keybinds::Action::ClothesBottom, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_clothes_shoes",
        label: "KB+M: Her Shoes",
        help: "In a scene, or anywhere while you play as Lucia: her next shoes, heels or boots: a random entry under [Shoes] in intimacy-clothes.txt, none twice before all were there. Press twice quickly to go back (the last pieces, her own, off). Default Y.",
        values: || keybinds::choice_values(keybinds::Action::ClothesShoes),
        get: || keybinds::choice_get(keybinds::Action::ClothesShoes),
        set: |i| keybinds::choice_set(keybinds::Action::ClothesShoes, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_clothes_tattoos",
        label: "KB+M: Her Tattoos",
        help: "In a scene, or anywhere while you play as Lucia: her next set of tattoos (all of them at once): a random entry under [Tattoos] in intimacy-clothes.txt, none twice before all were there. Press twice quickly to go back (the last pieces, her own, off). Default Z.",
        values: || keybinds::choice_values(keybinds::Action::ClothesTattoos),
        get: || keybinds::choice_get(keybinds::Action::ClothesTattoos),
        set: |i| keybinds::choice_set(keybinds::Action::ClothesTattoos, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_clothes_delete",
        label: "KB+M: Delete This Piece",
        help: "Takes the piece (or tattoo set) the last clothes key brought out of intimacy-clothes.txt, so that it never comes again. Asks first: press twice. The line is kept in intimacy-clothes-deleted.txt. Default Delete.",
        values: || keybinds::choice_values(keybinds::Action::ClothesDelete),
        get: || keybinds::choice_get(keybinds::Action::ClothesDelete),
        set: |i| keybinds::choice_set(keybinds::Action::ClothesDelete, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.flashlight_colour",
        label: "Flashlight Colour",
        help: "The colour warmth of the scene flashlight (also with its key, default 9): Neutral (5000 K, default) / Warm (3500 K) / Very Warm (2700 K) / Cool (6500 K).",
        values: flashlight::warmth_choice_values,
        get: flashlight::warmth_choice_get,
        set: flashlight::warmth_choice_set,
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.flashlight_power",
        label: "Flashlight Power",
        help: "How strong the scene flashlight is at every step (30 / 60 / 100%): Low (half), Normal (default) or High (double). For places where it is too weak or too strong.",
        values: flashlight::power_choice_values,
        get: flashlight::power_choice_get,
        set: flashlight::power_choice_set,
    });

    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_call_girl",
        label: "KB+M: Call Extra Girl",
        help: "In one of Jason's scenes with a booked partner: one more girl of the Fappages roster comes over, undresses and pleasures herself next to the scene (moans, now and then an orgasm). Every press brings one more, five at most. Default 1.",
        values: || keybinds::choice_values(keybinds::Action::CallGirl),
        get: || keybinds::choice_get(keybinds::Action::CallGirl),
        set: |i| keybinds::choice_set(keybinds::Action::CallGirl, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_smoke",
        label: "KB+M: Joint (420)",
        help: "In one of Jason's scenes: a joint in his right hand, or away with it. Default B. Needs the 420 switch.",
        values: || keybinds::choice_values(keybinds::Action::Smoke),
        get: || keybinds::choice_get(keybinds::Action::Smoke),
        set: |i| keybinds::choice_set(keybinds::Action::Smoke, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_speed_fine_up",
        label: "KB+M: Speed +0.1",
        help: "In a scene: animation speed up in a fine step of 0.1 (the usual speed keys step 0.2). Default U.",
        values: || keybinds::choice_values(keybinds::Action::SpeedFineUp),
        get: || keybinds::choice_get(keybinds::Action::SpeedFineUp),
        set: |i| keybinds::choice_set(keybinds::Action::SpeedFineUp, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_speed_fine_down",
        label: "KB+M: Speed -0.1",
        help: "In a scene: animation speed down in a fine step of 0.1. Default T.",
        values: || keybinds::choice_values(keybinds::Action::SpeedFineDown),
        get: || keybinds::choice_get(keybinds::Action::SpeedFineDown),
        set: |i| keybinds::choice_set(keybinds::Action::SpeedFineDown, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_cycle_voice",
        label: "KB+M: Next Voice",
        help: "In a scene: switch her to the next built-in voice.",
        values: || keybinds::choice_values(keybinds::Action::CycleVoice),
        get: || keybinds::choice_get(keybinds::Action::CycleVoice),
        set: |i| keybinds::choice_set(keybinds::Action::CycleVoice, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_toggle_sounds",
        label: "KB+M: Scene Sounds On/Off",
        help: "In a scene: the mouth / clapping loop of the running position off and on.",
        values: || keybinds::choice_values(keybinds::Action::ToggleSounds),
        get: || keybinds::choice_get(keybinds::Action::ToggleSounds),
        set: |i| keybinds::choice_set(keybinds::Action::ToggleSounds, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_sound_faster",
        label: "KB+M: Sound Tempo Up",
        help: "In a scene: the loop one tempo folder faster (veryslow > slow > normal > fast); the animation speed stays.",
        values: || keybinds::choice_values(keybinds::Action::SoundFaster),
        get: || keybinds::choice_get(keybinds::Action::SoundFaster),
        set: |i| keybinds::choice_set(keybinds::Action::SoundFaster, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_sound_slower",
        label: "KB+M: Sound Tempo Down",
        help: "In a scene: the loop one tempo folder slower; the animation speed stays.",
        values: || keybinds::choice_values(keybinds::Action::SoundSlower),
        get: || keybinds::choice_get(keybinds::Action::SoundSlower),
        set: |i| keybinds::choice_set(keybinds::Action::SoundSlower, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_next_girl",
        label: "KB+M: Next Girl",
        help: "In a scene: only the woman you are with turns into a random other girl: one of the Fappages roster (Vicki is one of them) or Lucia.",
        values: || keybinds::choice_values(keybinds::Action::NextGirl),
        get: || keybinds::choice_get(keybinds::Action::NextGirl),
        set: |i| keybinds::choice_set(keybinds::Action::NextGirl, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_girl_lucia",
        label: "KB+M: Partner = Lucia",
        help: "In a scene: the woman you are with turns into Lucia. She gets the hair, tattoos and clothes Lucia has in your story (copied whenever you play as Lucia); until then the default look of her model. Default 3.",
        values: || keybinds::choice_values(keybinds::Action::GirlLucia),
        get: || keybinds::choice_get(keybinds::Action::GirlLucia),
        set: |i| keybinds::choice_set(keybinds::Action::GirlLucia, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_girl_vicki",
        label: "KB+M: Partner = Vicki",
        help: "In a scene: the woman you are with turns into Vicki, and the Partner Voice becomes the first voice folder with \"Vicki\" in its name. Default 4.",
        values: || keybinds::choice_values(keybinds::Action::GirlVicki),
        get: || keybinds::choice_get(keybinds::Action::GirlVicki),
        set: |i| keybinds::choice_set(keybinds::Action::GirlVicki, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_next_extras",
        label: "KB+M: Next Extra Girls",
        help: "In a scene: only the extra girls around the scene turn into random other girls (Fappages roster with Vicki, or Lucia), one after the other. Default 2.",
        values: || keybinds::choice_values(keybinds::Action::NextExtras),
        get: || keybinds::choice_get(keybinds::Action::NextExtras),
        set: |i| keybinds::choice_set(keybinds::Action::NextExtras, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_toggle_talk",
        label: "KB+M: Dirty Talk On/Off",
        help: "In a scene: turn her phrases on or off (same as the Dirty Talk switch).",
        values: || keybinds::choice_values(keybinds::Action::ToggleTalk),
        get: || keybinds::choice_get(keybinds::Action::ToggleTalk),
        set: |i| keybinds::choice_set(keybinds::Action::ToggleTalk, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_cycle_outfit",
        label: "KB+M: Cycle Outfit",
        help: "KB+M key, combo, or mouse button to cycle Bikini / Top Off / Full Nude / Original Outfits.",
        values: || keybinds::choice_values(keybinds::Action::CycleOutfit),
        get: || keybinds::choice_get(keybinds::Action::CycleOutfit),
        set: |i| keybinds::choice_set(keybinds::Action::CycleOutfit, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_next_pack",
        label: "KB+M: Next Pack",
        help: "KB+M key, combo, or mouse button to jump to the next animation pack mid-scene.",
        values: || keybinds::choice_values(keybinds::Action::NextPack),
        get: || keybinds::choice_get(keybinds::Action::NextPack),
        set: |i| keybinds::choice_set(keybinds::Action::NextPack, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_prev_pack",
        label: "KB+M: Previous Pack",
        help: "KB+M key, combo, or mouse button to jump to the previous animation pack mid-scene.",
        values: || keybinds::choice_values(keybinds::Action::PrevPack),
        get: || keybinds::choice_get(keybinds::Action::PrevPack),
        set: |i| keybinds::choice_set(keybinds::Action::PrevPack, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_move_mod",
        label: "KB+M: Move Scene (Hold)",
        help: "Optional KB+M modifier (Alt, Ctrl, Shift, RMB, Mouse4/5) held with WASD / E / Q + mouse drag to move, lift, and rotate the whole scene.",
        values: || keybinds::choice_values(keybinds::Action::MoveMod),
        get: || keybinds::choice_get(keybinds::Action::MoveMod),
        set: |i| keybinds::choice_set(keybinds::Action::MoveMod, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_nudge_reset",
        label: "KB+M: Reset Position",
        help: "KB+M key, combo, or mouse button to reset scene & actor alignment offsets.",
        values: || keybinds::choice_values(keybinds::Action::NudgeReset),
        get: || keybinds::choice_get(keybinds::Action::NudgeReset),
        set: |i| keybinds::choice_set(keybinds::Action::NudgeReset, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_erect_up",
        label: "KB+M: Erection Up",
        help: "KB+M key or combo to angle male genital pose upward during active scenes.",
        values: || keybinds::choice_values(keybinds::Action::ErectUp),
        get: || keybinds::choice_get(keybinds::Action::ErectUp),
        set: |i| keybinds::choice_set(keybinds::Action::ErectUp, i),
    });
    register_choice(Choice {
        group: VISF_MENU_NAME,
        key: "intimacy.key_erect_down",
        label: "KB+M: Erection Down",
        help: "KB+M key or combo to angle male genital pose downward during active scenes.",
        values: || keybinds::choice_values(keybinds::Action::ErectDown),
        get: || keybinds::choice_get(keybinds::Action::ErectDown),
        set: |i| keybinds::choice_set(keybinds::Action::ErectDown, i),
    });
}

/// Installs the Intimacy Framework hooks before the title starts.
pub fn install(base: usize) {
    let _ = START_INSTANT.set(Instant::now());
    tracing::info!("intimacy: VISF+ v{VISF_PLUS_VERSION}");
    keybinds::init();
    if env_on("BBC_MOD_INTIMACY") == Some(false) {
        tracing::info!("intimacy: disabled by BBC_MOD_INTIMACY=0 (no hooks placed)");
        return;
    }
    if env_on("BBC_MOD_INTIMACY") == Some(true) {
        ENABLED.store(true, Ordering::Relaxed);
    }
    clothes_cycle::ensure_file();

    let hooks: &[(&str, usize, &[u8], usize, &AtomicUsize)] = &[
        (
            "crSkeleton::Update",
            RVA_CR_SKELETON_UPDATE,
            ENTRY_CR_SKELETON_UPDATE,
            skeleton::hook_skel_update as *const () as usize,
            &skeleton::ORIG_SKEL_UPDATE,
        ),
        (
            "crSkeleton::PoseAndUpdateFused",
            RVA_CR_SKELETON_POSE_UPDATE,
            ENTRY_CR_SKELETON_POSE_UPDATE,
            skeleton::hook_pose_update as *const () as usize,
            &skeleton::ORIG_POSE_UPDATE,
        ),
        (
            "crExpressions::ProcessAll (FaceEngine)",
            RVA_CR_EXPR_PROCESS_ALL,
            ENTRY_CR_EXPR_PROCESS_ALL,
            skeleton::hook_expr_process_all as *const () as usize,
            &skeleton::ORIG_EXPR_PROCESS_ALL,
        ),
        (
            "smhGroomInstance::UpdateBBox",
            RVA_SMH_UPDATE_BBOX,
            ENTRY_SMH_UPDATE_BBOX,
            skeleton::hook_update_groom_bbox as *const () as usize,
            &skeleton::ORIG_SMH_UPDATE_BBOX,
        ),
        (
            "smhGroomInstance::BuildSimDispatch (scene strand-hair sim suppression)",
            RVA_SMH_BUILD_SIM_DISPATCH,
            ENTRY_SMH_BUILD_SIM_DISPATCH,
            skeleton::hook_smh_build_sim_dispatch as *const () as usize,
            &skeleton::ORIG_SMH_BUILD_SIM_DISPATCH,
        ),
        (
            "CAnimDirectorComponentSecMo::SyncNodeFlags (scene cloth/secmo suppression)",
            RVA_SECMO_SYNC_NODE_FLAGS,
            ENTRY_SECMO_SYNC_NODE_FLAGS,
            skeleton::hook_secmo_sync_node_flags as *const () as usize,
            &skeleton::ORIG_SECMO_SYNC_NODE_FLAGS,
        ),
        (
            "CAnimDirectorComponentSecMo::InitNodeFlags (scene cloth/secmo init suppression)",
            RVA_SECMO_INIT_NODE_FLAGS,
            ENTRY_SECMO_INIT_NODE_FLAGS,
            skeleton::hook_secmo_init_node_flags as *const () as usize,
            &skeleton::ORIG_SECMO_INIT_NODE_FLAGS,
        ),
        (
            "camManager::PropagateFrame",
            RVA_PROPAGATE_FRAME,
            ENTRY_PROPAGATE_FRAME,
            hook_propagate_frame_with_tick as *const () as usize,
            &camera::ORIG_PROPAGATE,
        ),
        (
            "aud_speech_line_play_q",
            RVA_AUD_SPEECH_PLAY,
            ENTRY_AUD_SPEECH_PLAY,
            mandy_sink::hook_speech_line_play as *const () as usize,
            &mandy_sink::ORIG_SPEECH_PLAY,
        ),
        (
            "scrThread::UpdateAll (Pipework mission pause)",
            RVA_SCR_UPDATE_ALL,
            ENTRY_SCR_UPDATE_ALL,
            mandy_sink::hook_scr_update_all as *const () as usize,
            &mandy_sink::ORIG_SCR_UPDATE_ALL,
        ),
        (
            "CControl::Update (scene gameplay control lock)",
            rva::RVA_CONTROL_UPDATE,
            rva::ENTRY_CONTROL_UPDATE,
            mandy_sink::hook_control_update as *const () as usize,
            &mandy_sink::ORIG_CONTROL_UPDATE,
        ),
        (
            "scrFiberScheduler::DrainPending (Pipework async fibers)",
            RVA_SCR_FIBER_DRAIN,
            ENTRY_SCR_FIBER_DRAIN,
            mandy_sink::hook_scr_fiber_drain as *const () as usize,
            &mandy_sink::ORIG_SCR_FIBER_DRAIN,
        ),
        (
            "CConversationDirector::Update (Pipework dialogue pause)",
            RVA_CONV_DIR_UPDATE,
            ENTRY_CONV_DIR_UPDATE,
            mandy_sink::hook_conv_dir_update as *const () as usize,
            &mandy_sink::ORIG_CONV_DIR_UPDATE,
        ),
        (
            "audNorthAudioEngine::UnPause (Phase B speech-only audio pause)",
            RVA_AUDIO_UNPAUSE,
            ENTRY_AUDIO_UNPAUSE,
            mandy_sink::hook_audio_unpause as *const () as usize,
            &mandy_sink::ORIG_AUDIO_UNPAUSE,
        ),
        (
            "ComputeSpeechTimerId (isolate gameplay speech onto Timer[6])",
            RVA_COMPUTE_SPEECH_TIMER_ID,
            ENTRY_COMPUTE_SPEECH_TIMER_ID,
            mandy_sink::hook_compute_speech_timer_id as *const () as usize,
            &mandy_sink::ORIG_COMPUTE_SPEECH_TIMER_ID,
        ),
        (
            "StopLiveSpeech (intimacy vocalization stop-reason observer)",
            RVA_STOP_LIVE_SPEECH,
            ENTRY_STOP_LIVE_SPEECH,
            audio::hook_stop_live_speech as *const () as usize,
            &audio::ORIG_STOP_LIVE_SPEECH,
        ),
        (
            "CAnimSceneManager::Update (Pipework AnimScene pause)",
            RVA_ANIM_SCENE_MGR_UPDATE,
            ENTRY_ANIM_SCENE_MGR_UPDATE,
            mandy_sink::hook_anim_scene_mgr_update as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_MGR_UPDATE,
        ),
        (
            "CAnimSceneManager::UpdateStage (Pipework AnimScene transform pause)",
            RVA_ANIM_SCENE_UPDATE_STAGE,
            ENTRY_ANIM_SCENE_UPDATE_STAGE,
            mandy_sink::hook_anim_scene_update_stage as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_UPDATE_STAGE,
        ),
        (
            "CAnimSceneManager::UpdateEventsStage (Pipework AnimScene events 0..8)",
            RVA_ANIM_SCENE_EVENTS_STAGE,
            ENTRY_ANIM_SCENE_EVENTS_STAGE,
            mandy_sink::hook_anim_scene_events_stage as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_EVENTS_STAGE,
        ),
        (
            "CAnimSceneEntity::UpdateAllStages (Pipework AnimSceneEntity list)",
            RVA_ANIM_SCENE_ENTITY_STAGE,
            ENTRY_ANIM_SCENE_ENTITY_STAGE,
            mandy_sink::hook_anim_scene_entity_stage as *const () as usize,
            &mandy_sink::ORIG_ANIM_SCENE_ENTITY_STAGE,
        ),
        (
            "aiTaskTree::UpdateTask (per-actor CTask freeze)",
            RVA_AI_TASK_UPDATE,
            ENTRY_AI_TASK_UPDATE,
            mandy_sink::hook_ai_task_update as *const () as usize,
            &mandy_sink::ORIG_AI_TASK_UPDATE,
        ),
        (
            "fwAnimDirector::UpdateMotionTree (per-actor clip freeze)",
            RVA_ANIM_DIR_UPDATE_MOTION,
            ENTRY_ANIM_DIR_UPDATE_MOTION,
            mandy_sink::hook_anim_dir_update_motion as *const () as usize,
            &mandy_sink::ORIG_ANIM_DIR_UPDATE_MOTION,
        ),
        (
            "Native::GET_GAME_TIMER (script pause-delta compensation)",
            RVA_NATIVE_GET_GAME_TIMER,
            ENTRY_NATIVE_SIMPLE_TIMER,
            mandy_sink::hook_native_get_game_timer as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_GAME_TIMER,
        ),
        (
            "Native::GET_UNSCALED_TIMER (script pause-delta compensation)",
            RVA_NATIVE_GET_UNSCALED_TIMER,
            ENTRY_NATIVE_SIMPLE_TIMER,
            mandy_sink::hook_native_get_unscaled_timer as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_UNSCALED_TIMER,
        ),
        (
            "Native::GET_FRAME_COUNT (script pause-delta compensation)",
            RVA_NATIVE_GET_FRAME_COUNT,
            ENTRY_NATIVE_SIMPLE_TIMER,
            mandy_sink::hook_native_get_frame_count as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_FRAME_COUNT,
        ),
        (
            "Native::GET_GAME_TIMER_SECS (script pause-delta compensation)",
            RVA_NATIVE_GET_GAME_TIMER_SECS,
            ENTRY_NATIVE_GET_GAME_TIMER_SECS,
            mandy_sink::hook_native_get_game_timer_secs as *const () as usize,
            &mandy_sink::ORIG_NATIVE_GET_GAME_TIMER_SECS,
        ),
        (
            "CPed::SetMatrix (locked actor snap-back guard)",
            RVA_PED_SET_MATRIX,
            ENTRY_PED_SET_MATRIX,
            undress::hook_ped_set_matrix as *const () as usize,
            &undress::ORIG_PED_SET_MATRIX,
        ),
        (
            "CEntity::SetPosition (locked actor snap-back guard)",
            RVA_ENTITY_SET_POSITION,
            ENTRY_ENTITY_SET_POSITION,
            undress::hook_entity_set_position as *const () as usize,
            &undress::ORIG_ENTITY_SET_POSITION,
        ),
        (
            "CanPedBeDeleted (active scene partner despawn guard)",
            RVA_CAN_PED_BE_DELETED,
            ENTRY_CAN_PED_BE_DELETED,
            undress::hook_can_ped_be_deleted as *const () as usize,
            &undress::ORIG_CAN_PED_BE_DELETED,
        ),
        (
            "CEntity::QueueDestroy (active scene partner destroy guard)",
            RVA_QUEUE_DESTROY_ENTITY,
            ENTRY_QUEUE_DESTROY_ENTITY,
            undress::hook_queue_destroy_entity as *const () as usize,
            &undress::ORIG_QUEUE_DESTROY_ENTITY,
        ),
        (
            "CPed::Destroy (direct ped destroy guard)",
            RVA_DESTROY_PED,
            ENTRY_DESTROY_PED,
            undress::hook_destroy_ped as *const () as usize,
            &undress::ORIG_DESTROY_PED,
        ),
        (
            "CVehicle::Destroy (direct vehicle destroy guard)",
            RVA_DESTROY_VEHICLE,
            ENTRY_DESTROY_VEHICLE,
            undress::hook_destroy_vehicle as *const () as usize,
            &undress::ORIG_DESTROY_VEHICLE,
        ),
        (
            "ReqApply (own atomic outfit allow-list)",
            rva::RVA_REQ_APPLY,
            rva::ENTRY_REQ_APPLY,
            undress::hook_req_apply as *const () as usize,
            &undress::ORIG_REQ_APPLY,
        ),
        (
            "APPLY_OUTFIT (stripped scene actor anti-redress guard)",
            rva::RVA_APPLY_OUTFIT,
            rva::ENTRY_APPLY_OUTFIT,
            undress::hook_apply_outfit as *const () as usize,
            &undress::ORIG_APPLY_OUTFIT,
        ),
        (
            "PedSystem::StartJob (no endless wait while a ped is created)",
            rva::RVA_PED_JOB_START,
            rva::ENTRY_PED_JOB_START,
            rva::hook_ped_job_start as *const () as usize,
            &rva::ORIG_PED_JOB_START,
        ),
        (
            "RVA_UNLOCK (standalone script pump)",
            RVA_UNLOCK,
            ENTRY_UNLOCK,
            undress::hook_unlock as *const () as usize,
            &undress::ORIG_UNLOCK,
        ),
        (
            "UIEventBus::Dispatch (native modal choice)",
            RVA_UI_EVENT_BUS_DISPATCH,
            ENTRY_UI_EVENT_BUS_DISPATCH,
            native_ui::hook_ui_event_dispatch as *const () as usize,
            &native_ui::ORIG_UI_EVENT_DISPATCH,
        ),
        (
            "UIItemCreator::OnFullRefresh (native Contacts & WhatUp! Mandy injection)",
            RVA_UI_ITEM_CREATOR_FULL_REFRESH,
            ENTRY_UI_ITEM_CREATOR_FULL_REFRESH,
            phone::hook_ui_item_creator_full_refresh as *const () as usize,
            &phone::ORIG_UI_ITEM_CREATOR_FULL_REFRESH,
        ),
        (
            "UIItemCreator::OnCollectionChanged (Mandy chatroom protection)",
            RVA_UI_ITEM_CREATOR_COLL_CHANGED,
            ENTRY_UI_ITEM_CREATOR_COLL_CHANGED,
            phone::hook_ui_item_creator_coll_changed as *const () as usize,
            &phone::ORIG_UI_ITEM_CREATOR_COLL_CHANGED,
        ),
        (
            "UIObjTemplate::OnFullRefresh (Mandy phone binding probe)",
            RVA_UI_OBJ_TEMPLATE_FULL_REFRESH,
            ENTRY_UI_OBJ_TEMPLATE_FULL_REFRESH,
            phone::hook_ui_obj_template_full_refresh as *const () as usize,
            &phone::ORIG_UI_OBJ_TEMPLATE_FULL_REFRESH,
        ),
        (
            "UIDataModelPath::Canonicalize (Mandy chatroom native binding router)",
            RVA_UI_DATAMODEL_PATH_CANONICALIZE,
            ENTRY_UI_DATAMODEL_PATH_CANONICALIZE,
            phone::hook_ui_datamodel_path_canonicalize as *const () as usize,
            &phone::ORIG_UI_DATAMODEL_PATH_CANONICALIZE,
        ),
        (
            "UIDataModel::PushPropertyToTarget (Fappages home screen app banner)",
            RVA_UI_DATAMODEL_PUSH_PROP,
            ENTRY_UI_DATAMODEL_PUSH_PROP,
            fappages::hook_ui_datamodel_push_prop as *const () as usize,
            &fappages::ORIG_UI_DATAMODEL_PUSH_PROP,
        ),
        (
            "IsJumpOrClimbBlocked (club shift stage climb unlock)",
            RVA_IS_JUMP_OR_CLIMB_BLOCKED,
            ENTRY_IS_JUMP_OR_CLIMB_BLOCKED,
            strip_club::hook_is_jump_or_climb_blocked as *const () as usize,
            &strip_club::ORIG_IS_JUMP_OR_CLIMB_BLOCKED,
        ),
        (
            "IsPosInRestrictedClimbZone (club shift stage ledge unlock)",
            RVA_IS_POS_IN_RESTRICTED_CLIMB_ZONE,
            ENTRY_IS_POS_IN_RESTRICTED_CLIMB_ZONE,
            strip_club::hook_is_pos_in_restricted_climb_zone as *const () as usize,
            &strip_club::ORIG_IS_POS_IN_RESTRICTED_CLIMB_ZONE,
        ),
        (
            "ProcessPedBlockingVolumePushOut (club shift stage surface unlock)",
            RVA_PROCESS_PED_BLOCKING_PUSH_OUT,
            ENTRY_PROCESS_PED_BLOCKING_PUSH_OUT,
            strip_club::hook_process_ped_blocking_push_out as *const () as usize,
            &strip_club::ORIG_PROCESS_PED_BLOCKING_PUSH_OUT,
        ),
    ];

    let total_hooks = hooks.len() + 2;
    BASE.store(base, Ordering::Release);
    if let Err(e) = verify_all_entries(base) {
        tracing::warn!(
            "intimacy: entry-byte check failed ({e}) — 0/{total_hooks} hooks placed (different game build?)"
        );
        return;
    }

    let mut placed = 0usize;
    for &(name, rva, entry, hook_fn, orig) in hooks {
        match bbc_mods::host::detour(base + rva, entry, hook_fn, orig) {
            Ok(()) => placed += 1,
            Err(e) => tracing::warn!("intimacy: failed to hook {name} (+{rva:#x}): {e}"),
        }
    }
    let push_was_hooked = !rva::check_bytes(base + RVA_UI_SCRIPT_EVENT_PUSH, ENTRY_UI_SCRIPT_EVENT_PUSH);
    match bbc_mods::host::detour(
        base + RVA_UI_SCRIPT_EVENT_PUSH,
        ENTRY_UI_SCRIPT_EVENT_PUSH,
        phone::hook_ui_script_event_push as *const () as usize,
        &phone::ORIG_UI_SCRIPT_EVENT_PUSH,
    ) {
        Ok(()) => {
            placed += 1;
            if push_was_hooked {
                tracing::info!("intimacy: chained UIScriptEventMgr::PushEvent (+{RVA_UI_SCRIPT_EVENT_PUSH:#x}) cleanly ahead of existing detour");
            }
        }
        Err(e) => tracing::warn!("intimacy: failed to hook UIScriptEventMgr::PushEvent (+{RVA_UI_SCRIPT_EVENT_PUSH:#x}): {e}"),
    }
    match bbc_mods::host::detour_rip(
        base + RVA_EVERY_FRAME_STREAM,
        ENTRY_EVERY_FRAME_STREAM,
        RIP_REL_EVERY_FRAME_STREAM,
        undress::hook_every_frame_stream as *const () as usize,
        &undress::ORIG_EVERY_FRAME_STREAM,
    ) {
        Ok(()) => placed += 1,
        Err(e) => tracing::warn!(
            "intimacy: failed to hook EveryFrameStreamTick (+{RVA_EVERY_FRAME_STREAM:#x}): {e}"
        ),
    }

    native_ui::register_labels();
    phone::register_labels();
    fappages::register_labels();
    pester::register_labels();
    let pack_count = packs().lock().map(|g| g.len()).unwrap_or(0);
    mouse::start();
    let (pad_ok, ds_trig_ok) = dualsense::install_pad_hooks(base);
    register_switches();
    apply_haptics_setting();
    let _ = Duration::from_millis(0);
    let ini_display = bbc_mods::switches::resolved_ini_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "<none>".into());
    tracing::info!(
        "intimacy: {placed}/{total_hooks} hooks placed + pad={pad_ok} ds_trig={ds_trig_ok} ({pack_count} animation pack(s) ready, enabled={}, phone={}, fappages={}, pester={}, ds_haptics={}, ds_triggers={}, ini={ini_display})",
        is_enabled(),
        phone::enabled(),
        fappages::is_enabled(),
        pester::is_enabled(),
        HAPTICS_NAMES[DS_HAPTICS_CHOICE.load(Ordering::Acquire)],
        DS_TRIGGERS_ON.load(Ordering::Acquire),
    );
}

#[cfg(test)]
mod anchor_filter_tests {
    use super::*;

    fn stub_pack(id: &str, anchor_type: &str) -> AnimPack {
        AnimPack {
            id: id.into(),
            name: id.into(),
            anchor_type: anchor_type.into(),
            first_person_pack: false,
            stages: Vec::new(),
        }
    }

    /// A pack with `n` empty positions named `<id>/<k>`.
    fn pack_with(id: &str, anchor_type: &str, n: usize) -> AnimPack {
        let stage = |k: usize| pack::Stage {
            id: format!("{id}/{k}"),
            label: format!("{id} {k}"),
            default_speed: 1.0,
            strip: pack::StripLevel::Full,
            penis_bend_deg: 0.0,
            oral_mouth_open: 0.0,
            oral_role: pack::OralRole::None,
            contact_mode: pack::ContactMode::None,
            depth_limit_m: 0.0,
            clip: pack::PanimClip { fps: 30.0, frame_count: 1, looping: true, duration: 0.0, actors: Vec::new() },
        };
        AnimPack { id: id.into(), name: id.into(), anchor_type: anchor_type.into(), first_person_pack: false, stages: (0..n).map(stage).collect() }
    }

    #[test]
    fn speed_steps_stay_on_clean_tenths() {
        // The usual keys step 0.2, the fine ones 0.1; both land on multiples of 0.1.
        assert_eq!(stepped_speed(1.0, 0.2), 1.2);
        assert_eq!(stepped_speed(1.0, 0.1), 1.1);
        assert_eq!(stepped_speed(1.1, 0.2), 1.3);
        assert_eq!(stepped_speed(1.0, -0.1), 0.9);
        // Many fine steps never drift off the grid: 0.4 up to 2.5 and back in 21 steps each.
        let mut s = 0.4f32;
        for i in 1..=21 {
            s = stepped_speed(s, 0.1);
            assert!((s - (0.4 + 0.1 * i as f32)).abs() < 1e-4, "step {i}: {s}");
            assert_eq!(format!("{s:.1}"), format!("{:.1}", 0.4 + 0.1 * i as f32));
        }
        assert_eq!(s, 2.5);
        assert_eq!(stepped_speed(2.5, 0.1), 2.5, "stops at 2.5x");
        for _ in 0..21 {
            s = stepped_speed(s, -0.1);
        }
        assert_eq!(s, 0.4);
        assert_eq!(stepped_speed(0.4, -0.1), 0.4, "stops at 0.4x");
        // The moans follow the fine steps: slow up to 0.8x, normal 0.9x .. 1.3x, fast from 1.4x.
        use voice_pack::{MoanPace, moan_pace};
        let mut s = 0.4f32;
        while s < 2.5 {
            let want = if s < 0.85 { MoanPace::Slow } else if s > 1.35 { MoanPace::Fast } else { MoanPace::Normal };
            assert_eq!(moan_pace(s), want, "{s}");
            s = stepped_speed(s, 0.1);
        }
        assert_eq!((moan_pace(0.8), moan_pace(0.9), moan_pace(1.3), moan_pace(1.4)), (MoanPace::Slow, MoanPace::Normal, MoanPace::Normal, MoanPace::Fast));
    }

    #[test]
    fn long_orgasm_combo_fires_once_after_being_held() {
        // Not held: nothing. Pressed: the clock starts. A short press never fires.
        assert_eq!(hold_step(false, 0, 1_000), (false, 0));
        let (fire, since) = hold_step(true, 0, 1_000);
        assert_eq!((fire, since), (false, 1_000));
        assert_eq!(hold_step(true, since, 1_300), (false, 1_000));
        assert_eq!(hold_step(false, since, 1_400), (false, 0), "released early: reset");
        // Held 0.7 s: fires exactly once, however long it stays pressed.
        assert_eq!(hold_step(true, since, 1_699), (false, 1_000));
        assert_eq!(hold_step(true, since, 1_700), (true, u64::MAX));
        assert_eq!(hold_step(true, u64::MAX, 5_000), (false, u64::MAX));
        assert_eq!(hold_step(false, u64::MAX, 5_100), (false, 0), "released: ready for the next hold");
        // A hold that begins at time 0 still counts.
        assert_eq!(hold_step(true, 0, 0), (false, 1));
        assert_eq!(hold_step(true, 1, 701), (true, u64::MAX));
    }

    #[test]
    fn all_animations_plays_every_position_and_starts_with_the_ones_for_the_place() {
        let mut list = vec![
            pack_with("billyy_extended", "bed", 8),
            pack_with("car_front", "car_front", 8),
            pack_with("car_rear", "car_rear", 8),
            pack_with("crib_bed_extra", "bed", 10),
            pack_with("crib_chair", "chair", 10),
            pack_with("crib_couch", "couch", 10),
            pack_with("crib_table", "table", 12),
            pack_with("mandy_bedroom_core", "bed", 11),
            pack_with("public_wall", "wall", 12),
        ];
        // Setting off: nothing changes, the usual pack of the place from its first position.
        assert!(!pack::sync_merged_pack(&mut list, false));
        assert_eq!(list.len(), 9);
        assert_eq!(select_scene_start(&list, 0, Some("couch"), false, false, false), Some((5, 0)));
        assert_eq!(select_scene_start(&list, 0, Some("couch"), true, false, false), Some((5, 0)), "no merged pack yet: the usual pack");
        // Setting on: one more pack with all 89 positions, in pack order, each exactly once.
        assert!(pack::sync_merged_pack(&mut list, true));
        assert!(!pack::sync_merged_pack(&mut list, true), "built once");
        assert_eq!(list.len(), 10);
        let all = &list[9];
        assert_eq!((all.id.as_str(), all.stages.len()), (pack::ALL_PACK_ID, 89));
        assert_eq!(all.name, "All Animations (89 positions)");
        let ids: Vec<&str> = all.stages.iter().map(|s| s.id.as_str()).collect();
        let want: Vec<String> = list[..9].iter().flat_map(|p| p.stages.iter().map(|s| s.id.clone())).collect();
        assert_eq!(ids, want.iter().map(String::as_str).collect::<Vec<_>>());
        // Every scene uses it and starts with the first position made for the place.
        assert_eq!(select_scene_start(&list, 0, None, true, false, false), Some((9, 0)), "free-standing / bed: billyy_extended first");
        assert_eq!(select_scene_start(&list, 3, Some("bed"), true, false, false), Some((9, 0)));
        assert_eq!(select_scene_start(&list, 0, Some("car_front"), true, false, false), Some((9, 8)));
        assert_eq!(select_scene_start(&list, 0, Some("car_rear"), true, false, false), Some((9, 16)));
        assert_eq!(select_scene_start(&list, 0, Some("chair"), true, false, false), Some((9, 34)));
        assert_eq!(select_scene_start(&list, 0, Some("couch"), true, false, false), Some((9, 44)));
        assert_eq!(select_scene_start(&list, 0, Some("table"), true, false, false), Some((9, 54)));
        assert_eq!(select_scene_start(&list, 0, Some("wall"), true, false, false), Some((9, 77)));
        assert_eq!(all.stages[77].id, "public_wall/0");
        assert_eq!(select_scene_start(&list, 0, Some("hot_tub"), true, false, false), Some((9, 0)), "an unknown place still gets every position");
        // The "next pack" key walks through the packs inside the merged list and wraps around.
        assert_eq!(pack::merged_next_pack_start(&list, 0), 8);
        assert_eq!(pack::merged_next_pack_start(&list, 7), 8);
        assert_eq!(pack::merged_next_pack_start(&list, 8), 16);
        assert_eq!(pack::merged_next_pack_start(&list, 76), 77);
        assert_eq!(pack::merged_next_pack_start(&list, 77), 0, "after the last pack: back to the first");
        assert_eq!(pack::merged_next_pack_start(&list, 88), 0);
        // And back: the beginning of the pack before, whatever position of a pack she is in.
        assert_eq!(pack::merged_prev_pack_start(&list, 8), 0);
        assert_eq!(pack::merged_prev_pack_start(&list, 15), 0);
        assert_eq!(pack::merged_prev_pack_start(&list, 16), 8);
        assert_eq!(pack::merged_prev_pack_start(&list, 88), pack::merged_prev_pack_start(&list, 77));
        assert_eq!(pack::merged_prev_pack_start(&list, 3), 77, "before the first pack: the last one");
        // The first-person view follows the pack a position comes from.
        let mut list = list;
        list[1].first_person_pack = true;
        let all = list.iter().position(|p| p.id == pack::ALL_PACK_ID).unwrap_or(0);
        assert!(pack::is_first_person(&list, 1, 0) && !pack::is_first_person(&list, 0, 0));
        assert!(!pack::is_first_person(&list, all, 7) && pack::is_first_person(&list, all, 8));
        assert!(pack::is_first_person(&list, all, 15) && !pack::is_first_person(&list, all, 16));
        // LB+D-Pad stays inside the merged pack, whatever the place, and wraps around.
        assert_eq!(step_stage(&list, 9, 44, Some("couch"), 1), Some((9, 45, 1, 1)));
        assert_eq!(step_stage(&list, 9, 88, Some("couch"), 1), Some((9, 0, 1, 1)));
        assert_eq!(step_stage(&list, 9, 0, None, -1), Some((9, 88, 1, 1)));
        // In a normal pack it steps on into the next pack of the same place (upstream VISF 0.1.9);
        // the merged pack ("all") never joins that round.
        assert_eq!(step_stage(&list, 0, 7, None, 1), Some((3, 0, 2, 3)));
        assert_eq!(step_stage(&list, 7, 10, Some("bed"), 1), Some((0, 0, 1, 3)));
        assert_eq!(step_stage(&list, 0, 0, None, -1), Some((7, 10, 3, 3)));
        assert_eq!(step_stage(&list, 5, 9, Some("couch"), 1), Some((5, 0, 1, 1)), "one couch pack: wraps");
        // With the merged pack in the list but the setting off, no place ever picks it.
        for place in [None, Some("bed"), Some("couch"), Some("chair"), Some("table"), Some("wall"), Some("car_front"), Some("car_rear")] {
            let (idx, start) = select_scene_start(&list, 9, place, false, false, false).unwrap();
            assert!(idx < 9 && start == 0, "{place:?} -> pack {idx}");
        }
        assert_eq!(select_scene_start(&list, 9, Some("hot_tub"), false, false, false), None);
        // Setting off again: the merged pack leaves, the other packs keep their index.
        assert!(pack::sync_merged_pack(&mut list, false));
        assert_eq!(list.len(), 9);
        assert_eq!(list[8].id, "public_wall");
        // Nothing to merge: no empty merged pack.
        let mut empty: Vec<AnimPack> = Vec::new();
        assert!(!pack::sync_merged_pack(&mut empty, true));
        assert!(empty.is_empty());
    }

    #[test]
    fn anchor_filter_selects_strictly_matching_packs() {
        let list = vec![
            stub_pack("mandy_bedroom_core", "bed"),
            stub_pack("crib_couch", "couch"),
            stub_pack("crib_chair", "chair"),
            stub_pack("crib_table", "table"),
            stub_pack("crib_bed_extra", "bed"),
            stub_pack("public_wall", "wall"),
            stub_pack("car_front", "car_front"),
            stub_pack("car_rear", "car_rear"),
        ];
        // Standing/free-roam (`None`) must return bed/general packs, never couch/chair/table/wall/car.
        assert_eq!(select_matching_pack_index(&list, 1, None, false, false), Some(0));
        assert_eq!(select_matching_pack_index(&list, 4, None, false, false), Some(4));
        // Context-specific furniture, wall & car filters strictly select matching anchor_type.
        assert_eq!(select_matching_pack_index(&list, 0, Some("couch"), false, false), Some(1));
        assert_eq!(select_matching_pack_index(&list, 0, Some("chair"), false, false), Some(2));
        assert_eq!(select_matching_pack_index(&list, 0, Some("table"), false, false), Some(3));
        assert_eq!(select_matching_pack_index(&list, 1, Some("bed"), false, false), Some(0));
        assert_eq!(select_matching_pack_index(&list, 0, Some("wall"), false, false), Some(5));
        assert_eq!(select_matching_pack_index(&list, 0, Some("car_front"), false, false), Some(6));
        assert_eq!(select_matching_pack_index(&list, 0, Some("car_rear"), false, false), Some(7));
        // Unknown anchor_type must return None (zero silent fallback).
        assert_eq!(select_matching_pack_index(&list, 0, Some("hot_tub"), false, false), None);

        // Role-decoupled pairing check: Jason -> (player, partner), Lucia -> (partner, player)
        let j_roles = resolve_scene_roles_for(0x1000, 0x2000, false);
        assert_eq!(j_roles, SceneRoles { actor0: 0x1000, actor1: 0x2000, player_is_actor1: false });
        let l_roles = resolve_scene_roles_for(0x1000, 0x2000, true);
        assert_eq!(l_roles, SceneRoles { actor0: 0x2000, actor1: 0x1000, player_is_actor1: true });

        // Lucia auto-prioritizes `lucia_*` packs unless the player manually switched packs.
        let mut with_lucia = list;
        with_lucia.push(stub_pack("lucia_pleasure_bed", "bed"));
        with_lucia.push(stub_pack("lucia_furniture_pleasure", "couch"));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, None, true, false), Some(8));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, Some("bed"), true, false), Some(8));
        assert_eq!(select_matching_pack_index(&with_lucia, 1, Some("couch"), true, false), Some(9));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, None, true, true), Some(0));
        assert_eq!(select_matching_pack_index(&with_lucia, 0, None, false, false), Some(0));

        // Seamless cross-pack stage cycling across matching bed packs (Lucia -> Jason bedroom packs).
        let stub_with_stages = |id: &str, anchor: &str, count: usize| {
            let mut p = stub_pack(id, anchor);
            p.stages = (0..count)
                .map(|i| crate::pack::Stage {
                    id: format!("s{i}"),
                    label: format!("Stage {i}"),
                    strip: crate::pack::StripLevel::Full,
                    default_speed: 1.0,
                    penis_bend_deg: 0.0,
                    oral_mouth_open: 0.0,
                    oral_role: crate::pack::OralRole::None,
                    contact_mode: crate::pack::ContactMode::Vaginal,
                    depth_limit_m: 0.145,
                    clip: crate::pack::PanimClip { fps: 30.0, frame_count: 1, duration: 0.0, looping: true, actors: Vec::new() },
                })
                .collect();
            p
        };
        let multi = vec![
            stub_with_stages("mandy_bedroom_core", "bed", 11),
            stub_with_stages("lucia_pleasure_bed", "bed", 14),
            stub_with_stages("crib_couch", "couch", 10),
            stub_with_stages("lucia_femdom_riding", "bed", 12),
        ];
        // Within `lucia_pleasure_bed` (idx 1, bed pack 2/3)
        assert_eq!(step_stage_across_packs(&multi, 1, 0, None, 1), Some((1, 1, 2, 3)));
        // Past last stage of `lucia_pleasure_bed` -> seamlessly enters `lucia_femdom_riding` (idx 3, stage 0)
        assert_eq!(step_stage_across_packs(&multi, 1, 13, None, 1), Some((3, 0, 3, 3)));
        // Past last stage of `lucia_femdom_riding` -> seamlessly enters `mandy_bedroom_core` (idx 0, stage 0)
        assert_eq!(step_stage_across_packs(&multi, 3, 11, None, 1), Some((0, 0, 1, 3)));
        // Stepping backward from stage 0 of `mandy_bedroom_core` -> wraps to last stage of `lucia_femdom_riding`
        assert_eq!(step_stage_across_packs(&multi, 0, 0, None, -1), Some((3, 11, 3, 3)));
        // Single matching couch pack wraps within itself
        assert_eq!(step_stage_across_packs(&multi, 2, 9, Some("couch"), 1), Some((2, 0, 1, 1)));
    }
}

#[cfg(test)]
mod clothes_key_tests {
    use super::clothes_key_turn;

    #[test]
    fn with_a_pole_dancer_the_presses_take_turns() {
        // No pole dancer: always the scene's woman.
        assert_eq!(clothes_key_turn(false, false), (false, false));
        assert_eq!(clothes_key_turn(true, false), (false, false), "a dancer who left: back to her");
        // A pole dancer: her, the dancer, her, the dancer, ...
        let mut next = false;
        let mut whose = Vec::new();
        for _ in 0..4 {
            let (pole, n) = clothes_key_turn(next, true);
            whose.push(pole);
            next = n;
        }
        assert_eq!(whose, [false, true, false, true]);
    }
}

#[cfg(test)]
mod device_view_tests {
    use super::{device_view_get, device_view_set, DEVICE_VIEW};
    use std::sync::atomic::Ordering;

    #[test]
    fn device_view_clamps_to_keyboard_or_controller() {
        DEVICE_VIEW.store(0, Ordering::Relaxed);
        assert_eq!(device_view_get(), 0);
        device_view_set(1);
        assert_eq!(device_view_get(), 1);
        device_view_set(4);
        assert_eq!(device_view_get(), 1);
        device_view_set(0);
        assert_eq!(device_view_get(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_kb_prompt_active, should_allow_native_crib_slot, should_suppress_iopad};
    use crate::gamepad::{BTN_LB, BTN_LT, BTN_X, BTN_Y, PadState};
    use crate::keybinds::PadBind;
    use crate::prompt::slots_share_physical_button;

    #[test]
    fn unfocused_window_keeps_iopad_live_while_foreground_kbm_suppresses_it() {
        assert!(!should_suppress_iopad(false, false, 1000, 995));
        assert!(!should_suppress_iopad(false, true, 1000, 1000));
        assert!(should_suppress_iopad(true, true, 1000, 1000));
        assert!(should_suppress_iopad(true, false, 1050, 1000));
        assert!(!should_suppress_iopad(true, false, 1080, 1000));
    }

    #[test]
    fn kb_prompt_active_never_fires_on_controller_release_frame() {
        // Controller pressed Y at t=1000, released at t=1016 (no KB key held).
        assert!(!is_kb_prompt_active(1000, true, false, 1000, false, 0));
        assert!(!is_kb_prompt_active(1016, false, true, 1016, false, 0));
        assert!(!is_kb_prompt_active(1050, false, false, 1016, false, 0));
        assert!(!is_kb_prompt_active(2000, false, false, 1016, false, 0));
        // Even if a KB key had been pressed earlier, pad release cooldown (<200ms) keeps kb_active=false.
        assert!(!is_kb_prompt_active(1100, false, false, 1016, true, 1100));
        // Pure keyboard player pressing F (with optional 1-frame release lag) activates cleanly.
        assert!(is_kb_prompt_active(5000, false, false, 0, true, 5000));
        assert!(is_kb_prompt_active(5016, false, false, 0, false, 5000));
        assert!(!is_kb_prompt_active(5200, false, false, 0, false, 5000));
        // Switching from controller to keyboard after >=200ms works immediately.
        assert!(is_kb_prompt_active(1300, false, false, 1016, true, 1300));
    }

    #[test]
    fn crib_slot_rules_preserve_singular_binds_and_prevent_combo_double_glitch() {
        use super::KeyLatch;
        use crate::keybinds::VK_CONTROL;
        let idle_keys = KeyLatch::from_test_state(&[], &[], 0);
        let no_kb_mods: &[i32] = &[];

        // Case 1: Spend = Y (singular), Dismiss = LT+X (combo)
        let spend_p = PadBind::single(BTN_Y);
        let dismiss_p = PadBind::combo(BTN_LT, BTN_X);
        assert!(!slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        let tap_y = PadState::from_masks(0, BTN_Y);
        let tap_x = PadState::from_masks(0, BTN_X);
        let combo_lt_x = PadState::from_masks(BTN_LT, BTN_LT | BTN_X);
        assert!(should_allow_native_crib_slot(false, false, spend_p, BTN_Y, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(tap_y.bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(!tap_x.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));
        assert!(combo_lt_x.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 2: Spend = LT+X (combo), Dismiss = Y (singular) -> bare Y dismisses cleanly!
        let spend_p = PadBind::combo(BTN_LT, BTN_X);
        let dismiss_p = PadBind::single(BTN_Y);
        assert!(!slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        assert!(should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(tap_y.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 3: Spend = LT+Y (combo), Dismiss = Y (singular) sharing Y!
        // Native FLAG_ALLOW_SHARED_CONTROL keeps BOTH prompts visible with full glyphs;
        // bare Y -> Dismiss ONLY; LT+Y -> Spend ONLY (no double glitch, including 1-frame release lag!).
        let spend_p = PadBind::combo(BTN_LT, BTN_Y);
        let dismiss_p = PadBind::single(BTN_Y);
        assert!(slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        let combo_lt_y = PadState::from_masks(BTN_LT, BTN_LT | BTN_Y);
        let release_lt_lag = PadState::from_masks(BTN_LT | BTN_Y, BTN_Y);
        assert!(!tap_y.bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(tap_y.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));
        assert!(combo_lt_y.bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(!should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &combo_lt_y, no_kb_mods, &idle_keys));
        assert!(!combo_lt_y.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));
        assert!(!should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &release_lt_lag, no_kb_mods, &idle_keys));
        assert!(!release_lt_lag.bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 4: Shared modifier Spend = LB+Y, Dismiss = LB+X -> BOTH keep full native 2-control
        // glyphs via FLAG_ALLOW_SHARED_CONTROL (flag 13); bare Y/X blocked by eval_slot_down(2,...)
        // and bind_pressed_ex; combos & default KB still fire cleanly!
        let spend_p = PadBind::combo(BTN_LB, BTN_Y);
        let dismiss_p = PadBind::combo(BTN_LB, BTN_X);
        assert!(slots_share_physical_button(spend_p, dismiss_p));
        let mods = spend_p.modifier | dismiss_p.modifier;
        assert!(should_allow_native_crib_slot(false, false, spend_p, BTN_Y, true, mods, &tap_y, no_kb_mods, &idle_keys));
        assert!(should_allow_native_crib_slot(false, false, dismiss_p, BTN_X, true, mods, &tap_x, no_kb_mods, &idle_keys));
        assert!(should_allow_native_crib_slot(true, false, spend_p, BTN_Y, true, mods, &PadState::from_masks(0, 0), no_kb_mods, &idle_keys));
        assert!(should_allow_native_crib_slot(true, false, dismiss_p, BTN_X, true, mods, &PadState::from_masks(0, 0), no_kb_mods, &idle_keys));
        assert!(PadState::from_masks(BTN_LB, BTN_LB | BTN_Y).bind_pressed_ex(spend_p.modifier, spend_p.button, mods));
        assert!(PadState::from_masks(BTN_LB, BTN_LB | BTN_X).bind_pressed_ex(dismiss_p.modifier, dismiss_p.button, mods));

        // Case 5: KB default slot (`F`) must NOT fire when another KB crib combo holds `Ctrl` (e.g. `Ctrl+F`)!
        let ctrl_f = KeyLatch::from_test_state(&[VK_CONTROL], &[VK_CONTROL, b'F' as i32], 0);
        let kb_mods = [VK_CONTROL];
        assert!(!should_allow_native_crib_slot(true, false, spend_p, BTN_Y, true, mods, &PadState::from_masks(0, 0), &kb_mods, &ctrl_f));
        let bare_f = KeyLatch::from_test_state(&[], &[b'F' as i32], 0);
        assert!(should_allow_native_crib_slot(true, false, spend_p, BTN_Y, true, mods, &PadState::from_masks(0, 0), &kb_mods, &bare_f));
    }

    #[test]
    fn kbm_chords_combos_mouse_and_wheel_coexist_without_double_trigger() {
        use super::KeyLatch;
        use crate::keybinds::{KeyChord, VK_CONTROL, VK_MENU, VK_WHEEL_UP, VK_XBUTTON1};

        let alt_e = KeyChord::combo(VK_MENU, b'E' as i32);
        let bare_e = KeyChord::single(b'E' as i32);
        let mouse4 = KeyChord::single(VK_XBUTTON1);
        let ctrl_wheel = KeyChord::combo(VK_CONTROL, VK_WHEEL_UP);
        let bare_wheel = KeyChord::single(VK_WHEEL_UP);
        let mods = [VK_MENU, VK_CONTROL];

        // Bare E fires when no modifier held, does NOT fire Alt+E.
        let k_e = KeyLatch::from_test_state(&[], &[b'E' as i32], 0);
        assert!(k_e.chord_pressed_ex(bare_e, &mods));
        assert!(!k_e.chord_pressed_ex(alt_e, &mods));

        // Alt+E fires Alt+E and suppresses bare E!
        let k_alt_e = KeyLatch::from_test_state(&[VK_MENU], &[VK_MENU, b'E' as i32], 0);
        assert!(k_alt_e.chord_pressed_ex(alt_e, &mods));
        assert!(!k_alt_e.chord_pressed_ex(bare_e, &mods));
        // Holding Alt+E next frame does not re-fire.
        let k_held = KeyLatch::from_test_state(&[VK_MENU, b'E' as i32], &[VK_MENU, b'E' as i32], 0);
        assert!(!k_held.chord_pressed_ex(alt_e, &mods));

        // Mouse4 single click fires cleanly.
        let k_m4 = KeyLatch::from_test_state(&[], &[VK_XBUTTON1], 0);
        assert!(k_m4.chord_pressed_ex(mouse4, &mods));

        // Ctrl+WheelUp fires Ctrl+WheelUp and suppresses bare WheelUp; bare WheelUp fires without Ctrl.
        let k_cw = KeyLatch::from_test_state(&[VK_CONTROL], &[VK_CONTROL], 120);
        assert!(k_cw.chord_pressed_ex(ctrl_wheel, &mods));
        assert!(!k_cw.chord_pressed_ex(bare_wheel, &mods));
        let k_w = KeyLatch::from_test_state(&[], &[], 120);
        assert!(k_w.chord_pressed_ex(bare_wheel, &mods));
        assert!(!k_w.chord_pressed_ex(ctrl_wheel, &mods));
    }

    #[test]
    fn user_exit_waits_for_post_press_delay_before_stopping() {
        use super::{PendingExitStep, USER_EXIT_DELAY_MS, step_pending_user_exit};

        assert_eq!(step_pending_user_exit(1000, 0, false), PendingExitStep::Idle);
        let armed = step_pending_user_exit(1000, 0, true);
        assert_eq!(
            armed,
            PendingExitStep::Armed {
                exit_at_ms: 1000 + USER_EXIT_DELAY_MS,
            }
        );
        let exit_at = 1000 + USER_EXIT_DELAY_MS;
        // Mid-countdown frames wait and ignore duplicate presses without extending the timer.
        assert_eq!(
            step_pending_user_exit(1000 + USER_EXIT_DELAY_MS / 3, exit_at, false),
            PendingExitStep::Waiting
        );
        assert_eq!(
            step_pending_user_exit(1000 + (USER_EXIT_DELAY_MS * 2) / 3, exit_at, true),
            PendingExitStep::Waiting
        );
        assert_eq!(
            step_pending_user_exit(exit_at - 1, exit_at, false),
            PendingExitStep::Waiting
        );
        // Once the delay elapses, exit fires cleanly.
        assert_eq!(step_pending_user_exit(exit_at, exit_at, false), PendingExitStep::Fire);
        assert_eq!(
            step_pending_user_exit(exit_at + 40, exit_at, false),
            PendingExitStep::Fire
        );
    }

    #[test]
    fn standard_rumble_scales_for_all_controllers_and_respects_toggle() {
        use super::compute_rumble_intensity;

        // Off (0) stays silent.
        assert_eq!(compute_rumble_intensity(0, 240.0), 0);
        // Low (1) < Medium (2) < High (3) with clear spacing and safe 0..=255 clamp.
        let low = compute_rumble_intensity(1, 220.0);
        let med = compute_rumble_intensity(2, 220.0);
        let high = compute_rumble_intensity(3, 220.0);
        assert!(low > 0 && low < 90, "expected gentle low rumble, got {low}");
        assert!(med > low + 40 && med < 170, "expected balanced medium rumble, got {med}");
        assert_eq!(high, 220);
        assert_eq!(compute_rumble_intensity(3, 300.0), 255);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn the_clothes_key_is_for_the_scenes_woman_only() {
        // Off again: to the scene's level; completely nude in a scene that undresses nobody.
        for level in [StripLevel::Full, StripLevel::Top, StripLevel::Bikini, StripLevel::BottomsOnly] {
            assert_eq!(clothes_key_level(level), level);
        }
        assert_eq!(clothes_key_level(StripLevel::None), StripLevel::Full);
        // While she is kept dressed, a change of girl does not undress her; the girls around
        // are undressed to the scene's level as always.
        use partner_swap::Who;
        assert_eq!(strip_after_change(Who::Partner, StripLevel::Full, true), StripLevel::None);
        assert_eq!(strip_after_change(Who::Partner, StripLevel::Full, false), StripLevel::Full);
        assert_eq!(strip_after_change(Who::Extras, StripLevel::Full, true), StripLevel::Full);
        assert_eq!(strip_after_change(Who::Extras, StripLevel::Top, false), StripLevel::Top);
    }

    #[test]
    fn the_controller_counts_while_another_program_has_the_keyboard() {
        // The game in front: everything counts.
        assert_eq!(game_view_of(true, true, false, true), GameView::Front);
        assert_eq!(game_view_of(true, false, false, false), GameView::Front);
        // A launcher, a chat or a second screen has the keyboard, the game is on screen:
        // the controller still counts (booking with A in the phone worked only in front before).
        assert_eq!(game_view_of(false, true, false, true), GameView::InView);
        // Minimized, covered by the other program, or no game window found: nothing counts.
        assert_eq!(game_view_of(false, true, true, true), GameView::Away);
        assert_eq!(game_view_of(false, true, false, false), GameView::Away);
        assert_eq!(game_view_of(false, false, false, true), GameView::Away);
    }

    #[test]
    fn quick_start_takes_the_nearest_npc_and_keeps_the_booked_partner_when_she_is_as_near() {
        let (npc, girl) = (0x1000usize, 0x2000usize);
        // No booking: the nearest NPC, wherever in the radius she stands.
        assert_eq!(quick_start_partner(Some((npc, 0.8)), None), Some(npc));
        assert_eq!(quick_start_partner(Some((npc, 24.0)), None), Some(npc));
        assert_eq!(quick_start_partner(None, None), None, "nobody around: nothing starts");
        // A booked partner who is the nearest one herself.
        assert_eq!(quick_start_partner(Some((girl, 2.0)), Some((girl, 2.0))), Some(girl));
        // Somebody a step nearer than her does not take her place...
        assert_eq!(quick_start_partner(Some((npc, 1.0)), Some((girl, 2.4))), Some(girl));
        // ...but an NPC who is clearly nearer is the one.
        assert_eq!(quick_start_partner(Some((npc, 1.0)), Some((girl, 6.0))), Some(npc));
        // Nobody nearby, the partner far away: she is brought over, as before.
        assert_eq!(quick_start_partner(None, Some((girl, 300.0))), Some(girl));
        // An NPC who walked off after a scene is still "nearby" (the old limit was 8 m).
        assert!(QUICK_START_RADIUS_M >= 20.0 && QUICK_START_PARTNER_EDGE_M < 3.0);
    }

    #[test]
    fn the_hud_shows_the_version_and_the_menu_tab_only_the_name() {
        assert_eq!(VISF_PLUS_VERSION, "1.0.0");
        assert_eq!(VISF_MENU_NAME, "VISF+");
        assert_eq!(format!("{} {}", hud::TITLE, hud::version_label()), "VISF+ v1.0.0");
    }
}
