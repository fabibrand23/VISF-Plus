//! Extra girls (VISF+): the third reply in a woman's escort / date chat, "Come to me with extra
//! girls", brings one to three more women along: random dancers from the Fappages roster. The
//! whole booking then costs `PACKAGE_USD`.
//!
//! - **In the world** they are spawned next to the booked partner as soon as the partner is there,
//!   one after the other, and are added to the player's group exactly like the partner
//!   (`bootycall::join_group_for_extra`), so the game itself lets them follow on foot and get into
//!   the car. A girl who falls behind (other floor, left outside) is put next to the partner
//!   again. They leave when the partner leaves.
//! - **In a scene** with the partner each stands at a place of her own beside it, is undressed
//!   like the partner, and plays one of the standing solo loops from `mods\intimacy\solo\`
//!   (one-actor `.panim` files, any sub-folder), switching to another one every 5 to 30 seconds.
//!   `skeleton::set_solo` plays the loops (one slot per girl); `undress::request_lock_extra` holds
//!   each in place like a scene actor.
//! - **Their voices**: moan clips of the scene's mood and pace from the `moans\...` folders of the
//!   voice packs (each girl the next pack after the partner's, and a pitch of her own), mixed
//!   over the scene loops on one channel per girl (`scene_sfx::play_once_file`). Each girl's
//!   volume follows her own distance to the camera. Now and then one of them has an orgasm
//!   (a clip from the scene's current voice pack; mod menu "Extra Girl Orgasms").
//!
//! - **Lucia's twin** (VISF+ 2.3.0, "Bring Lucia's Twin" in Lucia's Fappages chat): instead of
//!   dancers exactly one girl comes along, a second ped of Lucia's own model, who gets Lucia's
//!   look with a hairstyle, hair colour and tattoos of her own (`lucia_look::request_twin_for`).
//!   Like Lucia she costs nothing (she is not counted for the package price).
//!
//! - **A scene with one of the girls** (VISF+ 2.4.0): the quick start takes the nearest NPC, also
//!   a girl who came along. She is then the scene's woman (the scene itself holds and undresses
//!   her); the other girls take their places around it as always, and the booked partner does
//!   what they do: for the length of that scene she is a guest in the girls' list (`guest_main`),
//!   in the solo slot of the girl who is in the scene, with a place, a solo loop, moans, a face
//!   and now and then an orgasm. Afterwards she follows again as the booked partner.
//!
//! The script-thread part (`pump_script_thread_locked`) runs right after `bootycall`'s pump and
//! only reads the partner's state from it; the frame-thread part is `tick_frame` / `on_scene_stop`.

pub(crate) mod pairs;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::bootycall::{CompanionSpec, MainForExtra};
use crate::club_clear::ClubAct;
use crate::math::Vec3;
use crate::pack::{ActorClip, StripLevel};
use crate::rva::{
    DEFAULT_NAVMESH_FINAL_HEADING, GroupId16, PinnedPedModelReq, clear_ped_tasks_immediately_locked,
    configure_companion_ped_locked, default_model_look, entity_handle, entity_world_pos, find_model_look_by_outfit,
    has_look_loaded, is_ped_dead_or_dying, is_ped_in_group_of_locked, is_ped_live, is_ped_model, local_player_ped,
    model_look_by_index, ped_current_vehicle, probe_floor_stand_pos, queue_destroy_entity_locked,
    remove_ped_from_group_locked, set_entity_coords_locked, set_ped_never_leaves_group_locked,
    task_leave_vehicle_locked, task_wander_standard_locked,
};
use crate::rva::{entity_to_ref16_locked, task_follow_nav_mesh_to_coord_locked};

/// A dancer who arrives while a scene runs walks to her place; she is put there if she has not
/// reached it after this long.
const APPROACH_TIMEOUT_MS: u64 = 25_000;
/// She has arrived when she is this close to her place.
const APPROACH_DONE_M: f32 = 1.3;
/// A guest dancer says something this long after her last line ended (random in the range).
pub const DANCER_TALK_GAP_MS: [u64; 2] = [10_000, 25_000];

/// Girls asked for with the "call a girl" key and not yet taken up by the script thread.
static CALLS: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
pub(crate) enum CallContext {
    FreeRoam,
    JasonScene,
    LuciaScene,
}

fn call_verdict(context: CallContext, main: MainForExtra, here_or_coming: usize, capacity: usize) -> Result<(), &'static str> {
    match (context, main) {
        (CallContext::FreeRoam, MainForExtra::Following(_)) | (CallContext::JasonScene, MainForExtra::InScene(_)) => {}
        (CallContext::FreeRoam, _) => return Err("Extra girl: meet your booked partner first"),
        (CallContext::JasonScene, _) => return Err("Extra girl: only in a scene with a booked partner"),
        (CallContext::LuciaScene, _) => return Err("Extra girl: only in Jason's scenes"),
    }
    if here_or_coming >= capacity {
        return Err("Extra girl: all available dancers are already here or on their way");
    }
    Ok(())
}

/// Queue a dancer through the current booking. The script thread handles her arrival.
pub(crate) fn call_girl(context: CallContext) -> &'static str {
    let Some((_, main, spec, _)) = crate::bootycall::main_for_extra() else {
        return "Extra girl: try again";
    };
    let Ok(st) = STATE.lock() else { return "Extra girl: try again" };
    let coming = usize::from(st.streaming.is_some()) + st.want.saturating_sub(st.started) + st.pending_calls + CALLS.load(Ordering::Relaxed) as usize;
    let here = st.girls.iter().filter(|g| !g.guest_main).count();
    let capacity = roster_capacity(&spec, twin_is_counted(&st));
    match call_verdict(context, main, here + coming, capacity) {
        Err(text) => text,
        Ok(()) => {
            CALLS.fetch_add(1, Ordering::AcqRel);
            HAS_WORK.store(true, Ordering::Release);
            tracing::info!("intimacy[extra]: one more girl called with the key ({here} here, {coming} coming)");
            "Another girl is on her way"
        }
    }
}

/// Pure: the pause until a guest dancer's next line.
pub fn dancer_talk_gap_ms(roll: u32) -> u64 {
    DANCER_TALK_GAP_MS[0] + roll as u64 % (DANCER_TALK_GAP_MS[1] - DANCER_TALK_GAP_MS[0] + 1)
}

/// Pure: the solo loops a girl may play, by their names: every loop, or only the lying ones
/// (sub-folder `lying`) for a girl of a cleared club; every loop again if there is no lying one.
pub fn loop_candidates(names: &[&str], lying_only: bool) -> Vec<usize> {
    let all: Vec<usize> = (0..names.len()).collect();
    if !lying_only {
        return all;
    }
    let lying: Vec<usize> = all.iter().copied().filter(|&i| names[i].to_ascii_lowercase().starts_with("lying\\")).collect();
    if lying.is_empty() { all } else { lying }
}

/// Pure: `pick_loop` among `candidates` only.
pub fn pick_loop_of(candidates: &[usize], mine: Option<usize>, others: &[usize], roll: u32) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let not_mine: Vec<usize> = candidates.iter().copied().filter(|i| Some(*i) != mine).collect();
    let free: Vec<usize> = not_mine.iter().copied().filter(|i| !others.contains(i)).collect();
    let pool = if !free.is_empty() { free } else if !not_mine.is_empty() { not_mine } else { vec![candidates[0]] };
    Some(pool[roll as usize % pool.len()])
}

/// At most this many girls come along (one solo slot and one sound channel each).
pub const MAX_GIRLS: usize = crate::skeleton::SOLO_SLOTS;
/// How many arrive with a booking that includes dancers.
pub const BOOKED_MAX: usize = 2;
const CLUB_AUTO_DANCERS: usize = 5;

fn solo_channel(slot: usize) -> u8 {
    // Channels 8 and 9 belong to phrases and smoke.
    (slot + if slot >= crate::scene_sfx::CH_PHRASE as usize { 2 } else { 0 }) as u8
}
/// What a booking with extra girls costs in total, whatever the partner's own rate is (charged
/// when she is sent home, like her rate; the ride to the player stays extra).
pub const PACKAGE_USD: u32 = 350;
/// The first girl appears this far to the side of the partner (the second on the other side,
/// the third behind her).
pub const SPAWN_SIDE_M: f32 = 1.3;
const STREAM_TIMEOUT_MS: u64 = 15_000;
/// VISF+ 3.6.5: the pause after somebody appeared before the next girl is sent for. Several
/// women with all their clothes within a few seconds were too much at once for the game.
pub const ARRIVAL_GAP_MS: u64 = 5_000;
/// Following: put next to the partner again when she is this far from the player (or on another
/// floor) for this long, while both are on foot.
pub const CATCHUP_DIST_M: f32 = 40.0;
pub const CATCHUP_DZ_M: f32 = 3.5;
const CATCHUP_AFTER_MS: u64 = 5_000;
/// Leaving: she walks off and is removed at this distance from the player, or after this long.
const LEAVE_DESPAWN_DIST_M: f32 = 38.0;
const LEAVE_MAX_MS: u64 = 25_000;
/// In a scene each girl gets a place at a random angle around its centre, this far away
/// (nearest .. farthest, random too). Near enough to belong to the scene, far enough that a
/// girl who lies down with her feet towards it does not reach the two in the middle.
pub const SCENE_RING_M: [f32; 2] = [1.7, 2.6];
/// So many random places are tried per girl before the fixed ones below are used.
const RING_TRIES: usize = 24;
/// The fixed places, used only where no random one has floor and room: to the scene's sides,
/// at its foot end, then further out to the sides, then at its head end.
pub const SCENE_SIDE_M: [f32; 2] = [2.2, 3.2];
pub const SCENE_END_M: f32 = 2.6;
/// Two girls are never closer together than this (one of them may lie down).
pub const SCENE_GAP_M: f32 = 1.5;
/// She is undressed this long after the scene started (after the actors).
const STRIP_DELAY_MS: u64 = 900;
/// She changes to another solo loop after a random time in this range (2 to 5 minutes).
pub const SWITCH_MIN_MS: u64 = 120_000;
pub const SWITCH_MAX_MS: u64 = 300_000;
/// Her first moan comes this long after her loop started (each further girl a little later).
const FIRST_MOAN_DELAY_MS: u64 = 2_500;
const MOAN_STAGGER_MS: u64 = 900;
/// No orgasm of an extra girl in the first seconds of a scene.
const FIRST_ORGASM_MIN_MS: u64 = 25_000;

// ---- pure helpers -------------------------------------------------------------------------------

/// Pure: how many girls come along: one or two, each as likely.
pub fn extra_count(roll: u32) -> usize {
    1 + roll as usize % BOOKED_MAX
}

/// Pure: what the booking costs when she is sent home: her own rate, or `PACKAGE_USD` if extra
/// girls came along.
pub fn package_price(rate_usd: u32, girls_came: usize) -> u32 {
    if girls_came > 0 { PACKAGE_USD } else { rate_usd }
}

/// Lucia's twin: her name in the log and in the scene's list of girls.
pub const TWIN_NAME: &str = "Lucia's Twin";

/// Pure: the twin's spec: Lucia's own (her model, her default look, her nude pieces, free),
/// under the twin's name.
pub fn twin_spec() -> CompanionSpec {
    let idx = crate::fappages::LUCIA_AD_IDX;
    CompanionSpec { display_name: TWIN_NAME, ..crate::fappages::FAPPAGES_ADS[idx].to_companion_spec(idx) }
}

/// Pure: the message once Lucia's twin is there (or could not come).
pub fn twin_arrival_text(main_name: &str, came: bool) -> String {
    if came { format!("{main_name} brought her twin sister along.") } else { format!("{main_name}'s twin couldn't make it this time.") }
}

/// `(model, outfit, look)`: what tells two roster girls apart.
type Look = (u64, Option<u32>, Option<u32>);

/// Pure: the roster ad (index into `fappages::FAPPAGES_ADS`) of a girl who comes along: random,
/// but never the booked partner herself and never a girl who is there already (`taken`).
/// Only the club dancers come along (the first `DANCER_COUNT` ads): not the Pester women, not Lucia.
fn eligible_dancers<'a>(roll: u32, main: &CompanionSpec, taken: &'a [Look]) -> impl Iterator<Item = usize> + 'a {
    let ads = &crate::fappages::FAPPAGES_ADS;
    let n = crate::fappages::DANCER_COUNT;
    let start = roll as usize % n;
    let main_look = (main.model_key, main.outfit_id, main.look_idx);
    (0..n).map(move |k| (start + k) % n).filter(move |&i| {
        let look = (ads[i].model_key, ads[i].outfit_id, ads[i].look_idx);
        look != main_look && !taken.contains(&look)
    })
}

fn twin_is_counted(st: &State) -> bool {
    st.twin && (st.started < st.booked
        || st.streaming.as_ref().is_some_and(|job| job.twin)
        || st.girls.iter().any(|g| g.name == TWIN_NAME))
}

fn roster_capacity(main: &CompanionSpec, twin: bool) -> usize {
    eligible_dancers(0, main, &[]).count() + usize::from(twin)
}

fn pick_extra_ad(roll: u32, main: &CompanionSpec, taken: &[Look]) -> Option<usize> {
    eligible_dancers(roll, main, taken).next()
}

/// Pure: where girl `slot` appears next to the partner: the first `SPAWN_SIDE_M` to one side (at
/// right angles to the line from the partner to the player, so nobody stands between them), the
/// second on the other side, the third behind the partner.
pub fn spawn_spot(main_pos: Vec3, player_pos: Vec3, slot: usize) -> Vec3 {
    let (dx, dy) = (player_pos.x - main_pos.x, player_pos.y - main_pos.y);
    let len = (dx * dx + dy * dy).sqrt();
    let (tx, ty) = if len > 0.05 { (dx / len, dy / len) } else { (0.0, 1.0) };
    let (ox, oy) = match slot % 3 {
        0 => (-ty * SPAWN_SIDE_M, tx * SPAWN_SIDE_M),
        1 => (ty * SPAWN_SIDE_M, -tx * SPAWN_SIDE_M),
        _ => (-tx * (SPAWN_SIDE_M + 0.2), -ty * (SPAWN_SIDE_M + 0.2)),
    };
    Vec3::new(main_pos.x + ox, main_pos.y + oy, main_pos.z)
}

/// Pure: does a following girl need to be brought back (too far, or on another floor)?
pub fn needs_catch_up(dist: f32, dz: f32) -> bool {
    dist > CATCHUP_DIST_M || dz > CATCHUP_DZ_M
}

/// Pure: the places a girl may stand at in a scene, best first: to the side of the scene she is
/// on already, the other side, its foot end, the two sides further out, its head end. (The
/// scene's yaw: the actors lie along its forward axis.)
pub fn scene_spots(anchor: Vec3, anchor_yaw: f32, her_pos: Vec3) -> [Vec3; 6] {
    let (s, c) = anchor_yaw.sin_cos();
    let (right, fwd) = ((c, s), (-s, c));
    let side_of_her = (her_pos.x - anchor.x) * right.0 + (her_pos.y - anchor.y) * right.1;
    let first = if side_of_her < 0.0 { -1.0 } else { 1.0 };
    let side = |sign: f32, d: f32| Vec3::new(anchor.x + right.0 * sign * d, anchor.y + right.1 * sign * d, anchor.z);
    let end = |sign: f32| Vec3::new(anchor.x + fwd.0 * sign * SCENE_END_M, anchor.y + fwd.1 * sign * SCENE_END_M, anchor.z);
    [side(first, SCENE_SIDE_M[0]), side(-first, SCENE_SIDE_M[0]), end(-1.0), side(first, SCENE_SIDE_M[1]), side(-first, SCENE_SIDE_M[1]), end(1.0)]
}

/// How far a girl's place keeps from the walls of the room: tried in this order, widest first
/// (0 = only "in the same room, not behind or in a wall").
pub const WALL_CLEAR_M: [f32; 3] = [0.6, 0.3, 0.0];
/// A small room: places closer to the scene (or to the player) than the ring, tried when the
/// ring has none in the room.
pub const NEAR_RING_M: [f32; 2] = [0.9, 1.6];
/// Under a roof a girl who is called appears this far from Jason, in his room (not 9-14 m away,
/// which would be another room or the street).
pub const INDOOR_ARRIVAL_M: [f32; 2] = [2.0, 6.0];

/// Pure: a place at any angle around `center`, at a distance within `range`.
pub fn circle_spot(center: Vec3, range: [f32; 2], angle_roll: u32, dist_roll: u32) -> Vec3 {
    let angle = (angle_roll % 36_000) as f32 / 36_000.0 * std::f32::consts::TAU;
    let d = range[0] + (dist_roll % 1_001) as f32 / 1_000.0 * (range[1] - range[0]);
    Vec3::new(center.x + angle.cos() * d, center.y + angle.sin() * d, center.z)
}

/// Pure: the first of `spots` (free of `taken` as in `pick_scene_spot`) that is usable with the
/// widest wall clearance some place allows: every place is tried with `WALL_CLEAR_M[0]`, then
/// every place with the next one. `usable(place, clearance)` returns where she would stand.
pub fn pick_room_spot(spots: &[Vec3], taken: &[Vec3], usable: impl Fn(Vec3, f32) -> Option<Vec3>) -> Option<Vec3> {
    WALL_CLEAR_M.iter().find_map(|&clear| pick_scene_spot(spots, taken, |s| usable(s, clear)))
}

/// A standing place at `s` (solid floor, room for a ped) in the same room as `from` (no wall
/// between the two) that keeps `clear` metres from the walls.
fn room_stand(s: Vec3, from: Vec3, clear: f32) -> Option<Vec3> {
    probe_floor_stand_pos(s.x, s.y, from.z)
        .filter(|p| crate::rva::same_room(from, *p) && crate::rva::walls_clear_around(*p, clear))
}

/// The first of `spots` with solid floor and free room for a ped, in the same room as `from`.
pub(crate) fn first_free_stand(spots: &[Vec3], from: Vec3) -> Option<Vec3> {
    pick_room_spot(spots, &[], |s, clear| room_stand(s, from, clear))
}

/// Where a girl is put down near somebody (`from`: the partner or the player): `first` if it is
/// in that room, else another place close around `from` in the room. Without one (no map
/// around, or the probes found nothing): `first` as before.
fn spot_in_room_of(first: Vec3, from: Vec3, seed: u32) -> Vec3 {
    let mut cands = vec![first];
    cands.extend((0..12u32).map(|i| {
        let r = seed.wrapping_add(i.wrapping_mul(0x9E37_79B9));
        circle_spot(from, NEAR_RING_M, r >> 3, r.rotate_left(11))
    }));
    pick_room_spot(&cands, &[], |c, clear| room_stand(c, from, clear))
        .unwrap_or_else(|| probe_floor_stand_pos(first.x, first.y, from.z).unwrap_or(first))
}

/// Pure: the first of `spots` that keeps `SCENE_GAP_M` to every place another girl has (`taken`)
/// and that `usable` accepts (it returns where she would really stand there).
pub fn pick_scene_spot(spots: &[Vec3], taken: &[Vec3], mut usable: impl FnMut(Vec3) -> Option<Vec3>) -> Option<Vec3> {
    spots.iter().filter(|s| taken.iter().all(|t| t.dist_2d(**s) >= SCENE_GAP_M)).find_map(|s| usable(*s))
}

/// Pure: the next solo loop for a girl out of `count`: never the one she plays (`mine`), and one
/// that no other girl plays right now (`others`) as long as there is such a loop.
/// (The mod itself picks among candidates with `pick_loop_of`; the tests compare the two.)
#[cfg(test)]
pub fn pick_loop(count: usize, mine: Option<usize>, others: &[usize], roll: u32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let not_mine: Vec<usize> = (0..count).filter(|i| Some(*i) != mine).collect();
    let free: Vec<usize> = not_mine.iter().copied().filter(|i| !others.contains(i)).collect();
    let pool = if !free.is_empty() { free } else if !not_mine.is_empty() { not_mine } else { vec![0] };
    Some(pool[roll as usize % pool.len()])
}

/// Pure: after how long (ms) she changes to another loop: `SWITCH_MIN_MS` to `SWITCH_MAX_MS`.
pub fn switch_delay_ms(roll: u32) -> u64 {
    SWITCH_MIN_MS + roll as u64 % (SWITCH_MAX_MS - SWITCH_MIN_MS + 1)
}

/// Pure: the yaw that makes a ped at `from` look at `to` (the game's entity yaw convention).
pub fn yaw_towards(from: Vec3, to: Vec3) -> f32 {
    crate::bootycall::yaw_facing(from, to)
}

/// Pure: a place on the ring around a scene: any angle of the full circle, any distance of
/// `SCENE_RING_M`.
pub fn ring_spot(anchor: Vec3, angle_roll: u32, dist_roll: u32) -> Vec3 {
    circle_spot(anchor, SCENE_RING_M, angle_roll, dist_roll)
}

/// Pure: the entity yaw for a solo loop at `stand` so that the girl in it faces `target`.
/// The solo loops come from `tools/skyrim-port`, which stores every actor turned half a circle
/// about the vertical axis (as the pair packs are): in the file she faces the entity's back.
/// So the entity is turned away from the target, and she looks at it (a girl who lies has her
/// feet towards it).
pub fn solo_yaw_facing(stand: Vec3, target: Vec3) -> f32 {
    let yaw = yaw_towards(stand, target) + std::f32::consts::PI;
    if yaw > std::f32::consts::PI { yaw - std::f32::consts::TAU } else { yaw }
}

/// Pure: the distance factor of one girl's voice: her own place against the camera (the player
/// if the camera is unknown); 1.0 with "Distance Volume" off or without a known place.
pub fn girl_distance_gain(her_pos: Option<Vec3>, cam: Option<Vec3>, player: Option<Vec3>, distance_volume: bool) -> f32 {
    if !distance_volume {
        return 1.0;
    }
    her_pos.and_then(|p| crate::listener::listening_distance(p, cam, player)).map_or(1.0, crate::listener::gain_for_distance)
}

/// Pure: the volume of one of her clips (0..1): the voice volume setting, her share of it
/// (`share_pct`, the "Extra Girl Volume" setting) and her distance factor.
pub fn moan_gain(volume_pct: u32, share_pct: u32, distance_gain: f32) -> f32 {
    (volume_pct.min(100) as f32 / 100.0 * share_pct.min(100) as f32 / 100.0 * distance_gain).clamp(0.0, 1.0)
}

/// Pure: the time (ms) to a girl's next orgasm around `interval_ms`: 60 % to 140 % of it.
pub fn orgasm_delay_ms(interval_ms: u64, roll: u32) -> u64 {
    interval_ms * 6 / 10 + roll as u64 % (interval_ms * 8 / 10 + 1)
}

fn next_rand(rng: &mut u64) -> u32 {
    *rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*rng >> 33) as u32
}

// ---- solo loops ---------------------------------------------------------------------------------

/// One solo loop: a one-actor `.panim`.
pub struct SoloClip {
    /// `<sub-folder>\<file name without .panim>`.
    pub name: String,
    pub fps: f32,
    pub frame_count: u32,
    pub actor: ActorClip,
}

/// `<root>\mods\intimacy\solo` (next to `packs`, `voices` and `sounds`).
pub fn solo_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BBC_INTIMACY_SOLO").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    let voices = crate::voice_pack::voices_dir();
    voices.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")).join("solo")
}

/// Every `.panim` below `dir` (the folder itself and its sub-folders, three levels deep), by path.
fn panim_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for p in rd.flatten().map(|e| e.path()) {
        if p.is_dir() {
            if depth > 0 {
                panim_files(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("panim")) {
            out.push(p);
        }
    }
}

/// Every usable `.panim` below `dir`, by path. Of a file with several actors the woman's rig
/// (`rig_kind` 1) is taken, else the first actor. Files can be added and deleted at will: the
/// folder is read again at every scene start.
pub fn load_solo_clips(dir: &Path) -> Vec<SoloClip> {
    let mut files = Vec::new();
    panim_files(dir, 3, &mut files);
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(dir).unwrap_or(&f).with_extension("");
        let name = rel.to_string_lossy().replace('/', "\\");
        match std::fs::read(&f).map_err(|e| e.to_string()).and_then(|d| crate::pack::parse_panim(&d)) {
            Ok(clip) => {
                let actor = clip.actors.iter().find(|a| a.rig_kind == 1).or_else(|| clip.actors.first()).cloned();
                match actor {
                    Some(actor) if !actor.tracks.is_empty() => out.push(SoloClip { name, fps: clip.fps, frame_count: clip.frame_count, actor }),
                    _ => tracing::warn!("intimacy[extra]: {} has no actor", f.display()),
                }
            }
            Err(e) => tracing::warn!("intimacy[extra]: cannot read {}: {e}", f.display()),
        }
    }
    out
}

static SOLO_CLIPS: Mutex<Vec<SoloClip>> = Mutex::new(Vec::new());
static WARNED_NO_CLIPS: AtomicBool = AtomicBool::new(false);
static LAST_RELOAD_MS: AtomicU64 = AtomicU64::new(0);

/// Reads the solo folder (again): at the start of every scene, so files added or deleted while
/// the game runs count from the next scene on. At most once a second.
fn reload_solo_clips(now_ms: u64) {
    if now_ms.saturating_sub(LAST_RELOAD_MS.swap(now_ms, Ordering::Relaxed)) < 1_000 && !SOLO_CLIPS.lock().is_ok_and(|c| c.is_empty()) {
        return;
    }
    let Ok(mut clips) = SOLO_CLIPS.lock() else { return };
    let dir = solo_dir();
    let names_before: Vec<String> = clips.iter().map(|c| c.name.clone()).collect();
    *clips = load_solo_clips(&dir);
    if clips.is_empty() {
        if !WARNED_NO_CLIPS.swap(true, Ordering::Relaxed) {
            tracing::warn!("intimacy[extra]: no solo loops in {} - the extra girls just stand there", dir.display());
            crate::undress::request_toast("EXTRA GIRLS", "No solo animations in mods\\intimacy\\solo - run Install.bat again.", 6.0);
        }
    } else if clips.iter().map(|c| &c.name).ne(names_before.iter()) {
        tracing::info!(
            "intimacy[extra]: {} solo loop(s) in {}: {}",
            clips.len(),
            dir.display(),
            clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
        );
    }
}

// ---- state --------------------------------------------------------------------------------------

struct Streaming {
    /// A dancer of a cleared club or a girl called with the key: she appears some metres away
    /// and walks over.
    far: bool,
    /// Called with the key: she pleasures herself like a girl of the booking (a club dancer
    /// gets a role of her own).
    called: bool,
    slot: usize,
    req: Box<PinnedPedModelReq>,
    spec: CompanionSpec,
    /// Lucia's twin: she gets her own look once she is in the world.
    twin: bool,
    started_ms: u64,
    look_checked: bool,
    look: Option<[u8; 12]>,
    /// Her look was not loaded yet and was asked for on the main thread.
    preload_requested: bool,
    look_wait_start_ms: u64,
    spawn: Option<crate::club_dancers::GuestSpawnTicket>,
}

/// What she does in the running scene.
struct SceneHold {
    epoch: u64,
    stand: Vec3,
    /// The entity yaw of her solo loops (`solo_yaw_facing`: she faces the scene).
    yaw: f32,
    /// The entity yaw that makes her own body face the scene once the loops are over.
    face_yaw: f32,
    /// She dances at her place instead of playing a solo loop (a guest of a cleared club).
    dancer: bool,
    /// The loop she plays (`None`: none could be started yet).
    clip: Option<usize>,
    /// When she changes to another loop.
    next_switch_ms: u64,
    strip_at_ms: u64,
    stripped: StripLevel,
    /// One log line this long after her loop started: is she being posed, is she where she should be?
    diag_at_ms: u64,
    /// VISF+ 3.0.2: she dances on a stripper pole near the scene instead of a solo loop.
    pole: Option<crate::pole_npc::PoleDance>,
    /// VISF+ 3.0.3: on the pole she keeps her clothes until the clothes key takes them off.
    pole_undressed: bool,
}

/// VISF+ 3.0.6: does `ped` dance on a pole next to the scene?
pub fn is_pole_dancer(ped: usize) -> bool {
    STATE.lock().is_ok_and(|st| st.girls.iter().any(|g| g.ped == ped && g.scene.as_ref().is_some_and(|h| h.pole.is_some())))
}

/// VISF+ 3.0.6 (girl change): her pole dance starts its move again in her new look.
pub fn restart_pole_dance(ped: usize) {
    if let Ok(mut st) = STATE.lock() {
        for g in st.girls.iter_mut().filter(|g| g.ped == ped) {
            if let Some(pd) = g.scene.as_mut().and_then(|h| h.pole.as_mut()) {
                pd.restart();
                tracing::info!("intimacy[extra]: '{}' dances on in her new look", g.name);
            }
        }
    }
}

/// VISF+ 3.0.3: does `ped` dance on a pole with her clothes on (a girl change must not undress her)?
pub fn pole_dancer_dressed(ped: usize) -> bool {
    STATE.lock().is_ok_and(|st| {
        st.girls.iter().any(|g| g.ped == ped && g.scene.as_ref().is_some_and(|h| h.pole.is_some() && !h.pole_undressed))
    })
}

/// VISF+ 3.0.3: does a girl dance on a pole next to the running scene?
pub fn has_pole_dancer() -> bool {
    STATE.lock().is_ok_and(|st| st.girls.iter().any(|g| g.scene.as_ref().is_some_and(|h| h.pole.is_some())))
}

/// VISF+ 3.0.3 (clothes key): the pole dancers' clothes off (to `level`) or back on. `Some(true)`:
/// now off, `Some(false)`: now on, `None`: nobody dances on a pole.
pub fn toggle_pole_clothes(level: StripLevel) -> Option<bool> {
    let Ok(mut st) = STATE.lock() else { return None };
    let mut result = None;
    for g in st.girls.iter_mut() {
        let ped = g.ped;
        let Some(hold) = g.scene.as_mut().filter(|h| h.pole.is_some()) else { continue };
        let off = !hold.pole_undressed;
        hold.pole_undressed = off;
        if off {
            crate::undress::request_strip_no_lock(ped, level, true);
            hold.stripped = level;
        } else {
            crate::undress::request_restore_ped(ped);
            hold.stripped = StripLevel::None;
        }
        tracing::info!("intimacy[extra]: '{}' on the pole: clothes {}", g.name, if off { "off" } else { "on" });
        result = Some(off);
    }
    result
}

struct Girl {
    /// 0..MAX_GIRLS: her solo slot, her sound channel, her place next to the partner.
    slot: usize,
    ped: usize,
    handle: u32,
    model_key: u64,
    look: Look,
    name: &'static str,
    /// Keeps her model in memory while she is in the world.
    req: Box<PinnedPedModelReq>,
    group: Option<GroupId16>,
    last_group_check_ms: u64,
    far_since_ms: u64,
    scene: Option<SceneHold>,
    /// A dancer of a cleared club: what she does in a scene (`None`: a girl of the booking,
    /// who plays any solo loop).
    club_act: Option<ClubAct>,
    /// She walks to this place of the running scene (place, give-up time).
    approach: Option<(Vec3, u64)>,
    /// She appeared some metres away (a club dancer, a girl called with the key): she walks to
    /// her place at a scene instead of being put there.
    walks_in: bool,
    /// The booked partner herself, as a guest for a scene with one of the girls: `bootycall`
    /// owns her (her model, her group, her leaving); here she only plays the solo part.
    guest_main: bool,
}

struct Leaver {
    ped: usize,
    handle: u32,
    model_key: u64,
    req: Box<PinnedPedModelReq>,
    started_ms: u64,
    asked_out_of_vehicle: bool,
    wandering: bool,
}

struct State {
    visits: pairs::Visits,
    streaming: Option<Streaming>,
    girls: Vec<Girl>,
    leavers: Vec<Leaver>,
    /// The partner ped the girls of this booking were chosen for.
    served_main: usize,
    /// How many girls come along with this booking, and how many of them were sent for already.
    want: usize,
    started: usize,
    announced: bool,
    names: Vec<&'static str>,
    rng: u64,
    /// A cleared club: when the next dancer is sent for.
    next_club_ms: u64,
    /// Not before this time is the next girl sent for (`ARRIVAL_GAP_MS`).
    next_send_ms: u64,
    /// How many girls came with the booking itself.
    booked: usize,
    /// Girls called with the key: taken over from `CALLS`, not yet counted into `want`...
    pending_calls: usize,
    /// ...and counted into `want`, not yet sent for.
    calls_open: usize,
    /// This booking's girl is Lucia's twin (VISF+ 2.3.0).
    twin: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    visits: pairs::Visits::new(),
    streaming: None,
    girls: Vec::new(),
    leavers: Vec::new(),
    served_main: 0,
    want: 0,
    started: 0,
    announced: false,
    names: Vec::new(),
    rng: 0x9E37_79B9_7F4A_7C15,
    next_club_ms: 0,
    next_send_ms: 0,
    booked: 0,
    pending_calls: 0,
    calls_open: 0,
    twin: false,
});
static HAS_WORK: AtomicBool = AtomicBool::new(false);
static LAST_PUMP_MS: AtomicU64 = AtomicU64::new(0);
/// How many girls came along with the running booking (for the price).
static CAME_COUNT: AtomicUsize = AtomicUsize::new(0);
/// Where each girl stands in the running scene (for her own distance to the camera).
static SLOT_POS: Mutex<[Option<Vec3>; MAX_GIRLS]> = Mutex::new([None; MAX_GIRLS]);
static NEXT_MOAN_MS: [AtomicU64; MAX_GIRLS] = [const { AtomicU64::new(0) }; MAX_GIRLS];
static NEXT_ORGASM_MS: [AtomicU64; MAX_GIRLS] = [const { AtomicU64::new(0) }; MAX_GIRLS];
/// Which slots hold a guest dancer of a cleared club (she talks instead of moaning).
static SLOT_DANCER: [AtomicBool; MAX_GIRLS] = [const { AtomicBool::new(false) }; MAX_GIRLS];
static WAS_SILENT: AtomicBool = AtomicBool::new(false);
static SOUND_RNG: AtomicU64 = AtomicU64::new(0x2545_F491_4F6C_DD1D);
static SOUND_LOGS: AtomicU64 = AtomicU64::new(0);

/// `bootycall`: extra girls were asked for; the pump has to run.
pub fn wake() {
    HAS_WORK.store(true, Ordering::Release);
}

#[inline]
pub fn has_script_work() -> bool {
    HAS_WORK.load(Ordering::Acquire)
}

/// The extra girls who are part of the running scene: `(ped, name)`. (Not the booked partner
/// when she is a guest next to a scene: she keeps her own look.)
pub fn scene_girls() -> Vec<(usize, &'static str)> {
    STATE.lock().map(|st| st.girls.iter().filter(|g| g.scene.is_some() && !g.guest_main).map(|g| (g.ped, g.name)).collect()).unwrap_or_default()
}

/// Every ped of this module that is in the world: the girls and the ones walking away.
/// (`club_clear` never removes them.)
pub fn our_peds() -> Vec<usize> {
    STATE
        .lock()
        .map(|st| st.girls.iter().filter(|g| !g.guest_main).map(|g| g.ped).chain(st.leavers.iter().map(|l| l.ped)).chain(st.visits.men()).collect())
        .unwrap_or_default()
}

/// The girls who are walking away (the booking is over): nobody starts a scene with them.
pub fn leaving_peds() -> Vec<usize> {
    STATE.lock().map(|st| st.leavers.iter().map(|l| l.ped).collect()).unwrap_or_default()
}

/// Is `ped` one of the girls who came along (and stays)? `Some(her name)`.
pub fn girl_name(ped: usize) -> Option<&'static str> {
    if ped == 0 {
        return None;
    }
    STATE.lock().ok()?.girls.iter().find(|g| g.ped == ped && !g.guest_main).map(|g| g.name)
}

/// Pure: who of `girls` (their peds) is one of the scene's two actors: a scene with a girl who
/// came along. The booked partner is never meant (`main`).
pub fn girl_in_scene(girls: &[usize], actor0: usize, actor1: usize, main: Option<usize>) -> Option<usize> {
    girls.iter().copied().find(|&g| g != 0 && Some(g) != main && (g == actor1 || g == actor0))
}

/// Pure: is the booked partner a guest next to this scene? Only in a scene with one of the
/// girls, while the booking says she is "in a scene" and she is not an actor herself.
pub fn main_is_guest(girl_in_scene: Option<usize>, main_in_scene: Option<usize>, actor0: usize, actor1: usize) -> bool {
    match (girl_in_scene, main_in_scene) {
        (Some(_), Some(m)) => m != 0 && m != actor0 && m != actor1,
        _ => false,
    }
}

/// Is `ped` an extra girl who plays a solo loop next to the running scene?
pub fn is_scene_girl(ped: usize) -> bool {
    ped != 0 && (0..MAX_GIRLS).any(|slot| crate::skeleton::solo_ped(slot) == ped)
}

/// How many girls came along with the running booking.
pub fn came_along() -> usize {
    CAME_COUNT.load(Ordering::Acquire)
}

fn set_slot_pos(slot: usize, pos: Option<Vec3>) {
    if let Ok(mut p) = SLOT_POS.lock() {
        if let Some(e) = p.get_mut(slot) {
            *e = pos;
        }
    }
}

fn tracked(ped: usize, handle: u32, model_key: u64) -> bool {
    ped != 0 && handle != 0 && local_player_ped() != Some(ped) && is_ped_live(ped) && entity_handle(ped) == Some(handle) && is_ped_model(ped, model_key)
}

// ---- script thread ------------------------------------------------------------------------------

enum StreamStep {
    Pending,
    Failed(&'static str),
    Spawned(usize, u32),
}

unsafe fn advance_streaming(s: &mut Streaming, main_ped: usize, ppos: Vec3, now_ms: u64) -> StreamStep {
    unsafe { advance_streaming_at(s, main_ped, ppos, now_ms, None) }
}

unsafe fn advance_streaming_at(
    s: &mut Streaming, main_ped: usize, ppos: Vec3, now_ms: u64, replacement: Option<(Vec3, f32)>,
) -> StreamStep {
    if now_ms.saturating_sub(s.started_ms) > STREAM_TIMEOUT_MS {
        return StreamStep::Failed("model stream timeout");
    }
    let Some(model_idx) = (unsafe { s.req.poll_ready_locked(s.spec.model_key) }) else {
        return StreamStep::Pending;
    };
    // Her look is resolved and streamed on the main thread first, exactly as for the partner
    // (`bootycall`, `Phase::StreamingModel`): the ped is only created once the look is loaded.
    if !s.look_checked {
        s.look_checked = true;
        s.look = s
            .spec
            .outfit_id
            .and_then(|oid| find_model_look_by_outfit(model_idx, oid))
            .or_else(|| s.spec.look_idx.and_then(|idx| model_look_by_index(model_idx, idx)))
            .or_else(|| default_model_look(model_idx, 0));
        match s.look {
            Some(l) => {
                if !has_look_loaded(model_idx, &l) {
                    crate::undress::request_preload_look(model_idx, l);
                    s.preload_requested = true;
                    s.look_wait_start_ms = 0;
                    return StreamStep::Pending;
                }
            }
            None => return StreamStep::Failed("no valid look descriptor"),
        }
    } else if let Some(l) = s.look {
        if !s.preload_requested {
            // The look was loaded already: nothing to wait for.
        } else if s.look_wait_start_ms == 0 {
            match crate::undress::take_preloaded_look(model_idx) {
                Some((resolved, loaded_now)) => {
                    s.look = Some(resolved);
                    s.look_wait_start_ms = now_ms.max(1);
                    if !loaded_now {
                        return StreamStep::Pending;
                    }
                }
                None => return StreamStep::Pending,
            }
        } else if !has_look_loaded(model_idx, &l) {
            return StreamStep::Pending;
        }
    } else {
        return StreamStep::Failed("missing look descriptor");
    }

    if let Some(ticket) = &s.spawn {
        let (ped, handle) = match unsafe { ticket.resolve_ped_locked(s.spec.model_key) } {
            None => return StreamStep::Pending,
            Some(Ok(spawned)) => spawned,
            Some(Err(reason)) => return StreamStep::Failed(reason),
        };
        let Some(look) = s.look else { return StreamStep::Failed("missing guest outfit") };
        if !has_look_loaded(model_idx, &look) {
            return StreamStep::Pending;
        }
        crate::lucia_look::leave_alone(ped);
        tracing::info!("intimacy[spawn]: dressing {} (handle={handle:#x})", s.spec.display_name);
        if !unsafe { crate::rva::dress_spawned_ped_locked(ped, &look) } {
            return StreamStep::Failed("the game rejected the loaded guest outfit");
        }
        if let Some(ticket) = s.spawn.take() { ticket.claim(); }
        let pos = entity_world_pos(ped).unwrap_or(ppos);
        if let Some(profile) = s.spec.male_nude_profile {
            crate::undress::register_ped_male_nude_profile(ped, profile);
            crate::undress::request_preload_male_files(ped);
            unsafe { crate::rva::configure_escort_client_ped_locked(ped, true) };
            tracing::info!("intimacy[pair]: invited {} @ {ped:#x}", s.spec.display_name);
        } else {
            crate::undress::register_ped_nude_profile(ped, s.spec.nude_profile);
            crate::undress::request_preload_mandy_files(ped);
            unsafe { configure_companion_ped_locked(ped, true) };
            tracing::info!("intimacy[extra]: spawned '{}' (girl {}, handle={handle:#x}) at {pos:?}", s.spec.display_name, s.slot + 1);
        }
        return StreamStep::Spawned(ped, handle);
    }
    if let Some((pos, yaw)) = replacement {
        s.spawn = crate::club_dancers::GuestSpawnTicket::submit_with_visibility(s.spec.model_key, pos, yaw, false);
        return if s.spawn.is_some() {
            StreamStep::Pending
        } else {
            StreamStep::Failed("the asynchronous ViceHook spawner is unavailable")
        };
    }
    let Some(mpos) = entity_world_pos(main_ped) else { return StreamStep::Pending };
    // A girl of the booking appears next to the partner. A dancer of a cleared club appears
    // some metres from Jason (the first of a few random places with floor) and walks over.
    // Never in or behind a wall: under a roof (Jason's or Lucia's home, a club) she appears in
    // the room he is in; in the open at a place with no wall right next to it.
    let seed = (now_ms as u32).wrapping_mul(2_654_435_761) ^ (s.slot as u32) << 7;
    let roll = |i: u32| seed.wrapping_add(i.wrapping_mul(0x9E37_79B9));
    let indoors = crate::rva::is_indoors(ppos);
    // (VISF+ 3.6.5: the girls of the booking, too. The place next to the partner is the last resort.)
    let far_spot = (!s.spec.is_male()).then(|| {
        if indoors {
            // As far from him as his room allows, so that she still comes over.
            let mut cands: Vec<Vec3> = (0..16u32).map(|i| circle_spot(ppos, INDOOR_ARRIVAL_M, roll(i) >> 3, roll(i).rotate_left(11))).collect();
            cands.sort_by(|a, b| b.dist_2d(ppos).total_cmp(&a.dist_2d(ppos)));
            pick_room_spot(&cands, &[], |c, clear| room_stand(c, ppos, clear))
        } else {
            let floor = |i: u32| {
                let p = crate::club_clear::arrival_spot(ppos, roll(i) >> 3, roll(i).rotate_left(11));
                probe_floor_stand_pos(p.x, p.y, ppos.z)
            };
            (0..12u32)
                .find_map(|i| floor(i).filter(|p| crate::rva::walls_clear_around(*p, WALL_CLEAR_M[0])))
                .or_else(|| (0..12u32).find_map(floor))
        }
    });
    let spot = spawn_spot(mpos, ppos, s.slot);
    let pos = if s.spec.male_nude_profile.is_some() {
        let Some(p) = pairs::nearby_stand(mpos, seed, [3.0, 6.0])
            .or_else(|| pairs::nearby_stand(mpos, seed, [1.7, 3.0])) else {
            return StreamStep::Failed("no clear arrival point");
        };
        p
    } else { far_spot.flatten().unwrap_or_else(|| spot_in_room_of(spot, mpos, seed)) };
    tracing::info!(
        "intimacy[extra]: place for guest {}: {} ({:.1} m from the player, under a roof: {indoors}, same room: {}, walls clear by 0.3 m: {})",
        s.slot + 1,
        if s.spec.is_male() { "invited guest" } else { "she walks over" },
        pos.dist_2d(ppos),
        crate::rva::same_room(ppos, pos),
        crate::rva::walls_clear_around(pos, WALL_CLEAR_M[1])
    );
    let yaw = yaw_towards(pos, ppos);
    s.spawn = crate::club_dancers::GuestSpawnTicket::submit(s.spec.model_key, pos, yaw);
    if s.spawn.is_some() {
        StreamStep::Pending
    } else {
        StreamStep::Failed("the asynchronous ViceHook spawner is unavailable")
    }
}

unsafe fn leave_group(g: &mut Girl) {
    unsafe {
        if let Some(gr) = g.group.take() {
            let _ = set_ped_never_leaves_group_locked(g.ped, &gr, false);
        }
        let _ = remove_ped_from_group_locked(g.ped);
    }
}

/// Where she is in a scene: a random place on the ring around it (`ring_spot`) that no other
/// girl is near and that has solid floor and free room for a ped. Without one: the first of the
/// fixed `scene_spots` with floor, then where she is (if that is beside the scene and free),
/// then the first free fixed spot at scene height.
fn scene_stand(anchor: Vec3, anchor_yaw: f32, her_pos: Vec3, taken: &[Vec3], rng: &mut u64) -> Vec3 {
    let ring: Vec<Vec3> = (0..RING_TRIES).map(|_| ring_spot(anchor, next_rand(rng), next_rand(rng))).collect();
    let near: Vec<Vec3> = (0..RING_TRIES).map(|_| circle_spot(anchor, NEAR_RING_M, next_rand(rng), next_rand(rng))).collect();
    let spots = scene_spots(anchor, anchor_yaw, her_pos);
    // In the scene's own room and away from its walls: the ring, the fixed places, and in a
    // small room a place closer to the scene. Only if the room has none of them: as before.
    let in_room = |s: Vec3, clear: f32| room_stand(s, anchor, clear);
    pick_room_spot(&ring, taken, in_room)
        .or_else(|| pick_room_spot(&spots, taken, in_room))
        .or_else(|| pick_room_spot(&near, taken, in_room))
        .or_else(|| {
            if taken.len() < CLUB_AUTO_DANCERS - 1 { return None }
            let outer: Vec<_> = (0..RING_TRIES * 2)
                .map(|_| circle_spot(anchor, [3.0, 6.0], next_rand(rng), next_rand(rng)))
                .collect();
            pick_room_spot(&outer, taken, in_room)
        })
        .or_else(|| pick_scene_spot(&ring, taken, |s| probe_floor_stand_pos(s.x, s.y, anchor.z)))
        .or_else(|| pick_scene_spot(&spots, taken, |s| probe_floor_stand_pos(s.x, s.y, anchor.z)))
        .or_else(|| {
            let d = her_pos.dist_2d(anchor);
            let free = taken.iter().all(|t| t.dist_2d(her_pos) >= SCENE_GAP_M);
            ((1.4..=5.0).contains(&d) && (her_pos.z - anchor.z).abs() < 1.5 && free).then_some(her_pos)
        })
        .or_else(|| pick_scene_spot(&spots, taken, Some))
        .unwrap_or(if taken.len() >= CLUB_AUTO_DANCERS { her_pos } else { spots[0] })
}

/// Starts another solo loop on her (see `pick_loop`) and sets the time of the next change.
/// `lying_only`: a girl of a cleared club lies down (the loops of the sub-folder `lying`).
fn start_solo_loop(slot: usize, ped: usize, hold: &mut SceneHold, others: &[usize], lying_only: bool, now_ms: u64, rng: &mut u64) {
    let Ok(clips) = SOLO_CLIPS.lock() else { return };
    let names: Vec<&str> = clips.iter().map(|c| c.name.as_str()).collect();
    let Some(idx) = pick_loop_of(&loop_candidates(&names, lying_only), hold.clip, others, next_rand(rng)) else { return };
    let c = &clips[idx];
    if crate::skeleton::set_solo(slot, ped, &c.actor, c.fps, c.frame_count, hold.stand, hold.yaw) {
        hold.clip = Some(idx);
        hold.next_switch_ms = now_ms + switch_delay_ms(next_rand(rng));
        tracing::info!(
            "intimacy[extra]: girl {} solo loop '{}' (next change in {:.0} s)",
            slot + 1,
            c.name,
            (hold.next_switch_ms - now_ms) as f32 / 1000.0
        );
    }
}

/// What the other girls do in the scene right now: where they stand and which loops they play.
struct Others {
    stands: Vec<Vec3>,
    clips: Vec<usize>,
    /// The girl who is the scene's woman herself (a scene with one of the girls).
    girl_in_scene: Option<usize>,
}

unsafe fn tick_scene(g: &mut Girl, main_ped: usize, gpos: Vec3, others: &Others, now_ms: u64, rng: &mut u64) {
    if g.group.is_some() {
        unsafe { leave_group(g) };
    }
    if others.girl_in_scene == Some(g.ped) {
        // She is the scene's woman: the scene holds, poses and undresses her. Whatever she
        // had as a girl next to a scene is over.
        if g.scene.is_some() {
            unsafe { end_scene_hold(g) };
        }
        if crate::skeleton::solo_ped(g.slot) == g.ped {
            crate::skeleton::clear_solo(g.slot);
        }
        g.approach = None;
        return;
    }
    // The scene the partner is in. Not yet running: nothing to do. No longer running: once she is
    // released with the actors, a scene that starts right after begins afresh for her too (her
    // clothes were put back with theirs).
    let Some(sc) = crate::scene_for_extra() else {
        if g.scene.is_some()
            && !crate::is_scene_active()
            && !crate::undress::has_pending_entity_cmds()
            && !crate::undress::is_locked_for_scene(g.ped)
        {
            unsafe { end_scene_hold(g) };
        }
        g.approach = None;
        return;
    };
    // A scene of the booking: with the partner, or with one of the girls.
    if sc.actor0 != main_ped && sc.actor1 != main_ped && others.girl_in_scene.is_none() {
        return;
    }
    if g.scene.is_none() && !g.guest_main && g.approach.is_none() {
        // VISF+ 3.0.2: a free stripper pole near the scene (one girl per pole): she walks over and
        // dances on it instead of pleasuring herself, and she does not moan.
        if let Some(spot) = crate::pole_npc::find_free_spot(sc.anchor, crate::pole_npc::SCENE_POLE_M, gpos, g.ped) {
            crate::pole_npc::claim(g.ped, spot.pole);
            g.scene = Some(SceneHold {
                epoch: sc.epoch,
                stand: spot.stand,
                yaw: spot.yaw,
                face_yaw: spot.yaw,
                dancer: false,
                clip: None,
                next_switch_ms: 0,
                strip_at_ms: now_ms + STRIP_DELAY_MS,
                stripped: StripLevel::None,
                diag_at_ms: 0,
                pole: Some(crate::pole_npc::PoleDance::new(g.ped, spot, gpos, now_ms ^ g.ped as u64)),
                pole_undressed: false,
            });
            set_slot_pos(g.slot, Some(spot.stand));
            SLOT_DANCER[g.slot].store(true, Ordering::Relaxed);
            tracing::info!(
                "intimacy[extra]: '{}' (girl {}) takes the pole at ({:.2},{:.2},{:.2}), {:.1} m from the scene's centre",
                g.name,
                g.slot + 1,
                spot.pole.x,
                spot.pole.y,
                spot.pole.z,
                spot.pole.dist_2d(sc.anchor)
            );
        }
    }
    if g.scene.is_none() {
        // A dancer of a cleared club who is still some way off walks to her place first.
        let stand = match g.approach {
            Some((spot, _)) => spot,
            None => scene_stand(sc.anchor, sc.anchor_yaw, gpos, &others.stands, rng),
        };
        if g.walks_in {
            match g.approach {
                None if gpos.dist_2d(stand) > APPROACH_DONE_M + 1.0 => {
                    let walking = unsafe {
                        clear_ped_tasks_immediately_locked(g.ped);
                        task_follow_nav_mesh_to_coord_locked(g.ped, stand, 1.0, APPROACH_TIMEOUT_MS as i32, 0.4, yaw_towards(stand, sc.anchor))
                    };
                    if walking {
                        g.approach = Some((stand, now_ms + APPROACH_TIMEOUT_MS));
                        tracing::info!("intimacy[extra]: '{}' walks {:.1} m to her place at the scene", g.name, gpos.dist_2d(stand));
                        return;
                    }
                }
                Some((_, give_up)) if gpos.dist_2d(stand) > APPROACH_DONE_M && now_ms < give_up => return,
                _ => {}
            }
            g.approach = None;
        }
        let (yaw, face_yaw) = (solo_yaw_facing(stand, sc.anchor), yaw_towards(stand, sc.anchor));
        // No dance scenarios (ViceHook gone): she lies down instead.
        let dancer = g.club_act == Some(ClubAct::Dance) && crate::club_dancers::can_dance();
        g.scene = Some(SceneHold {
            epoch: 0,
            stand,
            yaw,
            face_yaw,
            dancer,
            clip: None,
            next_switch_ms: 0,
            strip_at_ms: now_ms + STRIP_DELAY_MS,
            stripped: StripLevel::None,
            diag_at_ms: now_ms + 3_000,
            pole: None,
            pole_undressed: false,
        });
        set_slot_pos(g.slot, Some(stand));
        tracing::info!(
            "intimacy[extra]: '{}' (girl {}) joins the scene at ({:.2},{:.2},{:.2}), {:.1} m from its centre",
            g.name,
            g.slot + 1,
            stand.x,
            stand.y,
            stand.z,
            stand.dist_2d(sc.anchor)
        );
    }
    let (ped, slot) = (g.ped, g.slot);
    let lying_only = g.club_act.is_some();
    let Some(hold) = g.scene.as_mut() else { return };
    if let Some(pd) = hold.pole.as_mut() {
        if unsafe { pd.step_locked(now_ms) } {
            // VISF+ 3.0.3: she keeps her clothes on the pole, also in the sex scene; only the
            // clothes key (`toggle_pole_clothes`) takes them off and puts them back on.
            return;
        }
        // The pole did not work out: the usual part next to the scene, where she stands now.
        unsafe { pd.stop_locked() };
        crate::pole_npc::release(ped);
        hold.pole = None;
        hold.epoch = u64::MAX;
        hold.clip = None;
        SLOT_DANCER[slot].store(false, Ordering::Relaxed);
        if let Some(p) = entity_world_pos(ped) {
            hold.stand = p;
            hold.yaw = solo_yaw_facing(p, sc.anchor);
            hold.face_yaw = yaw_towards(p, sc.anchor);
        }
        tracing::info!("intimacy[extra]: girl {} could not dance on the pole: solo part instead", slot + 1);
    }
    if hold.dancer {
        // A guest dancer: on her place, facing the two, dancing a calm dance (ViceHook scenario).
        // She is not frozen like the others; the scenario keeps her where she is.
        if hold.epoch != sc.epoch {
            hold.epoch = sc.epoch;
            unsafe {
                clear_ped_tasks_immediately_locked(ped);
                if gpos.dist_2d(hold.stand) > APPROACH_DONE_M {
                    set_entity_coords_locked(ped, hold.stand, hold.face_yaw);
                }
                if let Some(r) = entity_to_ref16_locked(ped) {
                    crate::club_dancers::guest_dance(r.0, true);
                }
            }
            SLOT_DANCER[slot].store(true, Ordering::Relaxed);
            tracing::info!("intimacy[extra]: girl {} dances at her place", slot + 1);
        }
        if sc.strip == StripLevel::None {
            // The clothes are back on (clothes key): she is undressed again with the pair.
            hold.stripped = StripLevel::None;
        }
        if now_ms >= hold.strip_at_ms && sc.strip != StripLevel::None && hold.stripped != sc.strip {
            hold.stripped = sc.strip;
            crate::undress::request_strip_no_lock(ped, sc.strip, true);
            tracing::info!("intimacy[extra]: girl {} (dancing) undressed to {:?}", slot + 1, sc.strip);
        }
        return;
    }
    if hold.epoch != sc.epoch {
        // Scene start, and every restart of it (pack switch): lock her where she stands.
        hold.epoch = sc.epoch;
        // After the scene she is put back on her spot, her own body facing the two.
        crate::undress::request_lock_extra(ped, hold.stand, hold.yaw, Some((hold.stand, hold.face_yaw)));
    }
    if hold.clip.is_none() || crate::skeleton::solo_ped(slot) != ped {
        hold.clip = None;
        start_solo_loop(slot, ped, hold, &others.clips, lying_only, now_ms, rng);
    } else if now_ms >= hold.next_switch_ms {
        // Every 2 to 5 minutes: another loop (cross-faded; standing and lying ones mix, so she
        // lies down and gets up again).
        start_solo_loop(slot, ped, hold, &others.clips, lying_only, now_ms, rng);
        if now_ms >= hold.next_switch_ms {
            // No other loop could be started: try again later, not on every pump.
            hold.next_switch_ms = now_ms + switch_delay_ms(next_rand(rng));
        }
    }
    if sc.strip == StripLevel::None {
        // The clothes are back on (clothes key): she is undressed again with the pair.
        hold.stripped = StripLevel::None;
    }
    if now_ms >= hold.strip_at_ms && sc.strip != StripLevel::None && hold.stripped != sc.strip {
        hold.stripped = sc.strip;
        crate::undress::request_strip_no_lock(ped, sc.strip, true);
        tracing::info!("intimacy[extra]: girl {} undressed to {:?}", slot + 1, sc.strip);
    }
    if hold.diag_at_ms != 0 && now_ms >= hold.diag_at_ms {
        hold.diag_at_ms = 0;
        tracing::info!(
            "intimacy[extra][diag] girl {} t+3s: posed {} times, face written {} times, strand hair looked after {} times, {:.2} m from her spot, locked={}, loop={:?}, voice={} (pitch {:.2})",
            slot + 1,
            crate::skeleton::solo_hits(slot),
            crate::face::solo_face_hits(slot),
            crate::skeleton::solo_hair_hits(slot),
            gpos.dist(hold.stand),
            crate::undress::is_locked_for_scene(ped),
            hold.clip,
            crate::voice_pack::extra_voice_name(slot),
            crate::voice_pack::extra_pitch(slot)
        );
    }
}

unsafe fn tick_girl(g: &mut Girl, main: MainForExtra, player: usize, ppos: Vec3, others: &Others, now_ms: u64, rng: &mut u64) {
    let Some(gpos) = entity_world_pos(g.ped) else { return };
    if g.guest_main {
        // The booked partner as a guest: only the solo part. Her group and her following are
        // `bootycall`'s (it takes her back into the group when the scene has let her go).
        match main {
            MainForExtra::InScene(main_ped) => unsafe { tick_scene(g, main_ped, gpos, others, now_ms, rng) },
            _ => {
                if g.scene.is_some()
                    && !crate::is_scene_active()
                    && !crate::undress::has_pending_entity_cmds()
                    && !crate::undress::is_locked_for_scene(g.ped)
                {
                    unsafe { end_scene_hold(g) };
                }
            }
        }
        return;
    }
    match main {
        MainForExtra::Waiting(_) => {
            // The partner waits at her spot: she waits next to her, outside the group.
            if g.group.is_some() {
                unsafe { leave_group(g) };
            }
        }
        MainForExtra::Following(main_ped) => {
            if g.scene.is_none() && crate::undress::is_locked_for_scene(g.ped) {
                // She was the scene's woman herself and is not released yet: nothing until then
                // (the follow AI must never start on a frozen ped).
                return;
            }
            if g.scene.is_some() {
                // The scene is over: she is released together with the actors. Only then back
                // into the group, so the follow AI never starts on a frozen ped.
                if crate::is_scene_active() || crate::undress::has_pending_entity_cmds() || crate::undress::is_locked_for_scene(g.ped) {
                    return;
                }
                unsafe { end_scene_hold(g) };
                g.last_group_check_ms = 0;
            }
            g.approach = None;
            if g.last_group_check_ms == 0 || now_ms.saturating_sub(g.last_group_check_ms) >= 2_000 {
                g.last_group_check_ms = now_ms;
                let still_in = g.group.is_some_and(|gr| unsafe { is_ped_in_group_of_locked(g.ped, &gr, false) });
                if !still_in {
                    g.group = unsafe { crate::bootycall::join_group_for_extra(player, g.ped) };
                }
            }
            // Fallen behind (other floor, left outside, did not fit into the car): once the player
            // is on foot again she is put next to the partner.
            let both_on_foot = ped_current_vehicle(player).is_none() && ped_current_vehicle(g.ped).is_none();
            if both_on_foot && g.group.is_none() && g.last_group_check_ms == now_ms && gpos.dist(ppos) > 2.8 {
                // A full game group can refuse additional members. They can still
                // keep up on foot using the same navmesh task as the invited guests.
                unsafe {
                    task_follow_nav_mesh_to_coord_locked(g.ped, ppos, 2.0, 2_500, 2.0, DEFAULT_NAVMESH_FINAL_HEADING);
                }
            }
            if both_on_foot && !crate::is_scene_active() && needs_catch_up(ppos.dist(gpos), (ppos.z - gpos.z).abs()) {
                if g.far_since_ms == 0 {
                    g.far_since_ms = now_ms.max(1);
                } else if now_ms.saturating_sub(g.far_since_ms) >= CATCHUP_AFTER_MS {
                    g.far_since_ms = 0;
                    let near_main = entity_world_pos(main_ped).filter(|m| m.dist(ppos) < 15.0);
                    let spot = match near_main {
                        Some(m) => spawn_spot(m, ppos, g.slot),
                        None => spawn_spot(ppos, Vec3::new(ppos.x, ppos.y + 1.0, ppos.z), g.slot),
                    };
                    // Next to him in his room, never behind a wall.
                    let spot = Vec3::new(spot.x, spot.y, ppos.z);
                    let pos = spot_in_room_of(spot, ppos, (now_ms as u32).wrapping_mul(2_654_435_761) ^ (g.slot as u32) << 7);
                    unsafe {
                        clear_ped_tasks_immediately_locked(g.ped);
                        set_entity_coords_locked(g.ped, pos, yaw_towards(pos, ppos));
                        g.group = crate::bootycall::join_group_for_extra(player, g.ped);
                    }
                    g.last_group_check_ms = now_ms;
                    tracing::info!("intimacy[extra]: '{}' fell behind ({:.0} m) -> next to the partner again", g.name, ppos.dist(gpos));
                }
            } else {
                g.far_since_ms = 0;
            }
        }
        MainForExtra::InScene(main_ped) => unsafe { tick_scene(g, main_ped, gpos, others, now_ms, rng) },
        MainForExtra::None | MainForExtra::Leaving => {}
    }
}

/// She is gone from the world (despawned, dead): forget her without touching her ped.
/// Her part in a scene is over: a guest dancer stops dancing; her place and her sound slot are free.
unsafe fn end_scene_hold(g: &mut Girl) {
    if let Some(mut pd) = g.scene.as_mut().and_then(|h| h.pole.take()) {
        unsafe { pd.stop_locked() };
    }
    crate::pole_npc::release(g.ped);
    if g.scene.as_ref().is_some_and(|h| h.dancer) {
        unsafe {
            if let Some(r) = entity_to_ref16_locked(g.ped) {
                crate::club_dancers::guest_dance(r.0, false);
            }
            clear_ped_tasks_immediately_locked(g.ped);
        }
    }
    SLOT_DANCER[g.slot].store(false, Ordering::Relaxed);
    g.scene = None;
    set_slot_pos(g.slot, None);
}

/// The booked partner's time as a guest next to a scene is over: only what this module gave
/// her goes (her solo slot, her place); the ped and her nude profile are `bootycall`'s.
unsafe fn drop_guest(mut g: Girl, why: &str) {
    crate::pole_npc::release(g.ped);
    if crate::skeleton::solo_ped(g.slot) == g.ped {
        crate::skeleton::clear_solo(g.slot);
    }
    SLOT_DANCER[g.slot].store(false, Ordering::Relaxed);
    set_slot_pos(g.slot, None);
    unsafe { g.req.release_locked() };
    tracing::info!("intimacy[extra]: the booked partner '{}' is no longer a guest next to the scene ({why})", g.name);
}

unsafe fn drop_girl(mut g: Girl, why: &str) {
    crate::pole_npc::release(g.ped);
    if crate::skeleton::solo_ped(g.slot) == g.ped {
        crate::skeleton::clear_solo(g.slot);
    }
    SLOT_DANCER[g.slot].store(false, Ordering::Relaxed);
    set_slot_pos(g.slot, None);
    crate::undress::clear_ped_nude_profile(g.ped);
    unsafe { g.req.release_locked() };
    tracing::info!("intimacy[extra]: '{}' is gone ({why})", g.name);
}

/// The partner left (sent home, booking over): she walks off and is removed out of sight.
unsafe fn start_leaving(leavers: &mut Vec<Leaver>, mut g: Girl, now_ms: u64) {
    unsafe {
        end_scene_hold(&mut g);
        leave_group(&mut g);
    }
    if crate::skeleton::solo_ped(g.slot) == g.ped {
        crate::skeleton::clear_solo(g.slot);
    }
    set_slot_pos(g.slot, None);
    tracing::info!("intimacy[extra]: '{}' is leaving", g.name);
    leavers.push(Leaver { ped: g.ped, handle: g.handle, model_key: g.model_key, req: g.req, started_ms: now_ms, asked_out_of_vehicle: false, wandering: false });
}

unsafe fn tick_leavers(st: &mut State, ppos: Vec3, now_ms: u64) {
    let mut i = 0;
    while i < st.leavers.len() {
        let l = &mut st.leavers[i];
        let gone = if !tracked(l.ped, l.handle, l.model_key) {
            true
        } else if crate::undress::is_locked_for_scene(l.ped) || crate::undress::has_pending_entity_cmds() {
            // Still held by a scene that is ending: wait for the unlock.
            false
        } else {
            let dist = entity_world_pos(l.ped).map_or(f32::MAX, |p| p.dist(ppos));
            if dist >= LEAVE_DESPAWN_DIST_M || now_ms.saturating_sub(l.started_ms) >= LEAVE_MAX_MS {
                crate::undress::clear_ped_nude_profile(l.ped);
                unsafe {
                    clear_ped_tasks_immediately_locked(l.ped);
                    queue_destroy_entity_locked(l.ped);
                }
                true
            } else {
                if let Some(veh) = ped_current_vehicle(l.ped) {
                    if !l.asked_out_of_vehicle {
                        l.asked_out_of_vehicle = true;
                        unsafe {
                            let _ = task_leave_vehicle_locked(l.ped, veh, 0);
                        }
                    }
                } else if !l.wandering {
                    l.wandering = true;
                    unsafe {
                        let _ = task_wander_standard_locked(l.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0);
                    }
                }
                false
            }
        };
        if gone {
            let mut l = st.leavers.swap_remove(i);
            unsafe { l.req.release_locked() };
        } else {
            i += 1;
        }
    }
}

fn reset_booking(st: &mut State) {
    st.served_main = 0;
    st.want = 0;
    st.started = 0;
    st.announced = false;
    st.names.clear();
    st.next_club_ms = 0;
    st.booked = 0;
    st.pending_calls = 0;
    st.calls_open = 0;
    st.twin = false;
    CALLS.store(0, Ordering::Release);
    CAME_COUNT.store(0, Ordering::Release);
}

/// Save load / world teardown: nothing of the old world is touched any more.
unsafe fn forget_all(st: &mut State, why: &str) {
    unsafe { st.visits.clear(false) };
    let had = !st.girls.is_empty() || st.streaming.is_some() || !st.leavers.is_empty();
    if let Some(mut s) = st.streaming.take() {
        unsafe { s.req.release_locked() };
    }
    for mut g in st.girls.drain(..) {
        unsafe { g.req.release_locked() };
    }
    for mut l in st.leavers.drain(..) {
        unsafe { l.req.release_locked() };
    }
    reset_booking(st);
    crate::skeleton::clear_all_solo();
    if let Ok(mut p) = SLOT_POS.lock() {
        *p = [None; MAX_GIRLS];
    }
    if had {
        tracing::info!("intimacy[extra]: reset ({why})");
    }
}

/// Pure: the message once all girls of a booking are there.
pub fn arrival_text(main_name: &str, names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => format!("{main_name} brought {one} along."),
        [first, rest @ ..] => {
            let (last, middle) = rest.split_last().expect("at least two names");
            let mut list = (*first).to_owned();
            for n in middle {
                list += ", ";
                list += n;
            }
            format!("{main_name} brought {} girls along: {list} and {last}.", names.len())
        }
    }
}

/// Runs on the game's script thread, right after `bootycall::pump_script_thread_locked` (natives
/// locked). About ten times a second.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    if now_ms.saturating_sub(LAST_PUMP_MS.load(Ordering::Relaxed)) < 100 {
        return;
    }
    let Ok(mut guard) = STATE.try_lock() else { return };
    let st: &mut State = &mut guard;
    let Some((wanted, main, main_spec, twin_wanted)) = crate::bootycall::main_for_extra() else { return };
    LAST_PUMP_MS.store(now_ms, Ordering::Relaxed);

    let Some(player) = local_player_ped().filter(|&p| is_ped_live(p)) else {
        unsafe { forget_all(st, "player ped gone (save load / world teardown)") };
        HAS_WORK.store(wanted, Ordering::Release);
        return;
    };
    let Some(ppos) = entity_world_pos(player) else { return };

    unsafe { tick_leavers(st, ppos, now_ms) };

    let main_ped = match main {
        MainForExtra::Waiting(p) | MainForExtra::Following(p) | MainForExtra::InScene(p) => Some(p),
        MainForExtra::None | MainForExtra::Leaving => None,
    };

    unsafe { st.visits.pump(&mut st.girls, &mut st.leavers, main, player, ppos, now_ms, &mut st.rng, st.streaming.is_none()) };

    // A scene with one of the girls (VISF+ 2.4.0): she is an actor, and the booked partner is a
    // guest next to it for as long as it runs.
    let scene_now = crate::scene_for_extra();
    let girl_peds: Vec<usize> = st.girls.iter().filter(|g| !g.guest_main).map(|g| g.ped).collect();
    let in_scene_girl = scene_now.as_ref().and_then(|sc| girl_in_scene(&girl_peds, sc.actor0, sc.actor1, main_ped));
    let main_in_scene = match main {
        MainForExtra::InScene(p) => Some(p),
        _ => None,
    };
    let guest_wanted = scene_now.as_ref().is_some_and(|sc| main_is_guest(in_scene_girl, main_in_scene, sc.actor0, sc.actor1));
    if let (true, Some(mp), false) = (guest_wanted, main_in_scene, st.girls.iter().any(|g| g.guest_main)) {
        if let (Some(handle), Some(slot)) = (entity_handle(mp), st.girls.iter().find(|g| Some(g.ped) == in_scene_girl).map(|g| g.slot)) {
            tracing::info!(
                "intimacy[extra]: a scene with one of the girls: the booked partner '{}' joins the girls around it (slot {})",
                main_spec.display_name,
                slot + 1
            );
            st.girls.push(Girl {
                // The slot of the girl who is in the scene: she needs none while she is an actor.
                slot,
                ped: mp,
                handle,
                model_key: main_spec.model_key,
                look: (main_spec.model_key, main_spec.outfit_id, main_spec.look_idx),
                name: main_spec.display_name,
                // Never asked for: `bootycall` keeps her model in memory.
                req: PinnedPedModelReq::new_boxed(),
                group: None,
                last_group_check_ms: 0,
                far_since_ms: 0,
                scene: None,
                club_act: None,
                approach: None,
                walks_in: false,
                guest_main: true,
            });
        }
    }

    // 1) The girls who are in the world.
    let mut alive: Vec<Girl> = Vec::with_capacity(st.girls.len());
    for g in std::mem::take(&mut st.girls) {
        if g.guest_main {
            // The booked partner as a guest: gone with the booking, or when her part is over.
            if main_ped != Some(g.ped) || !tracked(g.ped, g.handle, g.model_key) {
                unsafe { drop_guest(g, "the booking changed") };
            } else if !guest_wanted && g.scene.is_none() {
                unsafe { drop_guest(g, "the scene is over") };
            } else {
                alive.push(g);
            }
        } else if !tracked(g.ped, g.handle, g.model_key) {
            unsafe { drop_girl(g, "despawned") };
        } else if is_ped_dead_or_dying(g.ped) {
            unsafe { drop_girl(g, "dead") };
        } else if main_ped.is_none() {
            unsafe { start_leaving(&mut st.leavers, g, now_ms) };
        } else {
            alive.push(g);
        }
    }
    if matches!(main, MainForExtra::InScene(_)) && alive.iter().any(|g| g.scene.is_none()) && crate::is_scene_active() {
        reload_solo_clips(now_ms);
    }
    let mut rng = st.rng;
    for i in 0..alive.len() {
        let others = Others {
            // Also the places other girls are still walking to.
            stands: alive
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .filter_map(|(_, o)| if pairs::busy(o.ped) { entity_world_pos(o.ped) }
                    else { o.scene.as_ref().map(|h| h.stand).or(o.approach.map(|a| a.0)) })
                .collect(),
            clips: alive.iter().enumerate().filter(|(j, _)| *j != i).filter_map(|(_, o)| o.scene.as_ref().and_then(|h| h.clip)).collect(),
            girl_in_scene: in_scene_girl,
        };
        let follows = matches!(main, MainForExtra::Following(_)) && st.visits.follows_player(&alive[i]);
        if !pairs::busy(alive[i].ped) || follows {
            unsafe { tick_girl(&mut alive[i], main, player, ppos, &others, now_ms, &mut rng) };
        }
    }
    st.rng = rng;
    st.girls = alive;

    // Girls called with the key since the last pump.
    st.pending_calls += CALLS.swap(0, Ordering::AcqRel) as usize;

    // 2) The girl who is on her way, and the next one to send for.
    if main_ped.is_none() {
        if let Some(mut s) = st.streaming.take() {
            // The booking ended while her model was loading.
            unsafe { s.req.release_locked() };
        }
        reset_booking(st);
    } else if let (Some(mut s), Some(mp)) = (st.streaming.take(), main_ped) {
        match unsafe { advance_streaming(&mut s, mp, ppos, now_ms) } {
            StreamStep::Pending => st.streaming = Some(s),
            StreamStep::Failed(why) => {
                unsafe { s.req.release_locked() };
                tracing::warn!("intimacy[extra]: '{}' could not come along: {why}", s.spec.display_name);
            }
            StreamStep::Spawned(ped, handle) => {
                st.next_send_ms = now_ms + ARRIVAL_GAP_MS;
                // The character swap of `undress-wardrobe` leaves her outfits alone.
                crate::lucia_look::leave_alone(ped);
                if s.twin {
                    // Lucia's twin: free like Lucia (not counted for the package price); her own
                    // hair, hair colour and tattoos go on once her default look is on.
                    let seed = st.rng ^ now_ms.rotate_left(21) ^ (ped as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    st.rng = st.rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(seed | 1);
                    crate::lucia_look::request_twin_for(ped, now_ms, seed);
                    tracing::info!("intimacy[extra]: Lucia's twin is in the world @ {ped:#x} (look seed {seed:#018x})");
                } else {
                    CAME_COUNT.fetch_add(1, Ordering::AcqRel);
                }
                // VISF+ 3.1.3: the clothes and tattoos chosen for her in an earlier scene.
                crate::clothes_cycle::on_woman_appears(ped, s.spec.display_name, now_ms);
                st.names.push(s.spec.display_name);
                // A dancer of a cleared club: what she does in a scene is decided when she arrives.
                let club_act = (s.far && !s.called).then(|| {
                    let mut rng = st.rng;
                    let act = crate::club_clear::pick_act(next_rand(&mut rng), crate::club_dancers::can_dance());
                    st.rng = rng;
                    act
                });
                if s.called {
                    crate::undress::request_toast("EXTRA GIRL", &format!("{} comes over.", s.spec.display_name), 4.0);
                    tracing::info!("intimacy[extra]: called girl '{}' arrived", s.spec.display_name);
                }
                if let Some(act) = club_act {
                    let what = if act == ClubAct::Dance { "to dance" } else { "to play with herself" };
                    crate::undress::request_toast("CLUB", &format!("{} comes over {what}.", s.spec.display_name), 4.5);
                    tracing::info!("intimacy[extra]: club dancer '{}' arrived ({act:?})", s.spec.display_name);
                }
                st.girls.push(Girl {
                    slot: s.slot,
                    ped,
                    handle,
                    model_key: s.spec.model_key,
                    look: (s.spec.model_key, s.spec.outfit_id, s.spec.look_idx),
                    name: s.spec.display_name,
                    req: s.req,
                    group: None,
                    last_group_check_ms: 0,
                    far_since_ms: 0,
                    scene: None,
                    club_act,
                    approach: None,
                    walks_in: true,
                    guest_main: false,
                });
            }
        }
    } else if let (true, Some(mp)) = (wanted || st.pending_calls > 0 || st.started < st.want, main_ped) {
        let club = crate::club_clear::active();
        if st.served_main != mp {
            // A new booking: how many girls come along is decided once, when the partner is there.
            // (A girl called with the key just now is kept.)
            let called = st.pending_calls;
            reset_booking(st);
            st.pending_calls = called;
            st.served_main = mp;
            st.next_send_ms = now_ms + ARRIVAL_GAP_MS;
            st.rng ^= now_ms.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ mp as u64;
            let mut rng = st.rng;
            if club {
                // A cleared club: nobody comes with her; dancers arrive one by one later.
                st.want = 0;
                st.announced = true;
                st.next_club_ms = now_ms + crate::club_clear::arrival_delay_ms(next_rand(&mut rng));
                tracing::info!(
                    "intimacy[extra]: cleared club: the first dancer arrives in {:.0} s",
                    (st.next_club_ms - now_ms) as f32 / 1000.0
                );
            } else if wanted && twin_wanted {
                // "Bring Lucia's Twin": exactly one girl, her twin sister.
                st.want = 1;
                st.booked = 1;
                st.twin = true;
                tracing::info!("intimacy[extra]: '{}' brings her twin sister along", main_spec.display_name);
            } else if wanted {
                st.want = extra_count(next_rand(&mut rng));
                st.booked = st.want;
                tracing::info!("intimacy[extra]: '{}' brings {} girl(s) along", main_spec.display_name, st.want);
            } else {
                // A booking without extra girls: only girls called with the key will come.
                st.want = 0;
                st.announced = true;
            }
            st.rng = rng;
        }
        // Girls called with the key in a scene: one more each, as far as there is room.
        if st.pending_calls > 0 {
            let here = st.girls.iter().filter(|g| !g.guest_main).count();
            let room = roster_capacity(&main_spec, twin_is_counted(st)).saturating_sub(here + st.want.saturating_sub(st.started));
            let add = st.pending_calls.min(room);
            st.pending_calls = 0;
            st.want += add;
            st.calls_open += add;
        }
        // A cleared club: one more dancer every 2 to 6 minutes while the partner is with Jason,
        // until every place is taken.
        let with_him = matches!(main, MainForExtra::Following(_) | MainForExtra::InScene(_));
        if club
            && with_him
            && st.next_club_ms != 0
            && now_ms >= st.next_club_ms
            && st.started >= st.want
            && st.girls.iter().filter(|g| !g.guest_main).count() < CLUB_AUTO_DANCERS
        {
            st.want += 1;
            let mut rng = st.rng;
            st.next_club_ms = now_ms + crate::club_clear::arrival_delay_ms(next_rand(&mut rng));
            st.rng = rng;
            tracing::info!(
                "intimacy[extra]: cleared club: dancer {} is sent for (the next one in {:.0} s)",
                st.want,
                (st.next_club_ms - now_ms) as f32 / 1000.0
            );
        }
        let free_slot = (0..MAX_GIRLS).find(|s| st.girls.iter().all(|g| g.slot != *s));
        match free_slot {
            Some(slot) if st.started < st.want && !st.visits.streaming() && now_ms >= st.next_send_ms => {
                st.started += 1;
                // After the girls of the booking itself: called with the key, or a dancer of a
                // cleared club.
                let far = st.started > st.booked;
                let called = far && st.calls_open > 0;
                if called {
                    st.calls_open -= 1;
                }
                // Lucia's twin is the girl of the booking itself; whoever is called with the key
                // later is a dancer of the roster as always.
                let twin = st.twin && !far;
                let (idx, spec) = if twin {
                    (crate::fappages::LUCIA_AD_IDX, twin_spec())
                } else {
                    let taken: Vec<Look> = st.girls.iter().map(|g| g.look).collect();
                    let mut rng = st.rng;
                    let Some(idx) = pick_extra_ad(next_rand(&mut rng), &main_spec, &taken) else {
                        tracing::warn!("intimacy[extra]: no unused dancer remains in the roster");
                        return;
                    };
                    st.rng = rng;
                    (idx, crate::fappages::FAPPAGES_ADS[idx].to_companion_spec(idx))
                };
                tracing::info!(
                    "intimacy[extra]: girl {} of {}: '{}' (roster #{idx}, model {:#018x}) - streaming",
                    st.started,
                    st.want,
                    spec.display_name,
                    spec.model_key
                );
                st.streaming = Some(Streaming {
                    far,
                    called,
                    slot,
                    req: PinnedPedModelReq::new_boxed(),
                    spec,
                    twin,
                    started_ms: now_ms,
                    look_checked: false,
                    look: None,
                    preload_requested: false,
                    look_wait_start_ms: 0,
                    spawn: None,
                });
            }
            _ => {
                if !st.announced && st.started >= st.want {
                    // All of them were sent for: say who came.
                    st.announced = true;
                    if st.twin {
                        let came = st.names.contains(&TWIN_NAME);
                        crate::undress::request_toast("LUCIA'S TWIN", &twin_arrival_text(main_spec.display_name, came), 5.0);
                    } else if st.names.is_empty() {
                        crate::undress::request_toast("EXTRA GIRLS", "The extra girls couldn't make it this time.", 4.5);
                    } else {
                        crate::undress::request_toast("EXTRA GIRLS", &arrival_text(main_spec.display_name, &st.names), 5.5);
                    }
                }
            }
        }
    }

    HAS_WORK.store(
        wanted || st.visits.active() || !st.girls.is_empty() || st.streaming.is_some() || !st.leavers.is_empty() || st.pending_calls > 0 || st.started < st.want,
        Ordering::Release,
    );
}

// ---- frame thread -------------------------------------------------------------------------------

fn reset_sound_timers() {
    for slot in 0..MAX_GIRLS {
        NEXT_MOAN_MS[slot].store(0, Ordering::Relaxed);
        NEXT_ORGASM_MS[slot].store(0, Ordering::Relaxed);
    }
}

/// The scene ended: the loops and voices stop (locks and clothes go back with the actors').
pub fn on_scene_stop() {
    crate::skeleton::clear_all_solo();
    for slot in 0..MAX_GIRLS {
        crate::scene_sfx::stop_once_channel(solo_channel(slot));
    }
    reset_sound_timers();
}

/// Once per frame: the girls' moans (and now and then an orgasm) while their loops run. `silent`
/// in the pause menu and while the game is in the background.
pub fn tick_frame(now_ms: u64, scene_active: bool, silent: bool) {
    let any_dancer = SLOT_DANCER.iter().any(|d| d.load(Ordering::Relaxed));
    if !scene_active || !(crate::skeleton::any_solo() || any_dancer) {
        reset_sound_timers();
        return;
    }
    if silent {
        if !WAS_SILENT.swap(true, Ordering::Relaxed) {
            crate::scene_sfx::stop_once();
        }
        return;
    }
    WAS_SILENT.store(false, Ordering::Relaxed);
    let Some((mood, speed)) = crate::audio::scene_mood_and_speed() else { return };
    let cam = crate::camera::last_cam_pos();
    let player = local_player_ped().and_then(entity_world_pos);
    let places = SLOT_POS.lock().map(|p| *p).unwrap_or([None; MAX_GIRLS]);
    let volume = crate::voice_pack::volume_pct();
    let share = crate::voice_pack::extra_volume_pct();
    let distance_volume = crate::listener::enabled();
    let orgasm_interval = crate::voice_pack::extra_orgasm_interval_ms(crate::voice_pack::extra_orgasm_level());
    let mut rng = SOUND_RNG.load(Ordering::Relaxed) ^ now_ms;

    for slot in 0..MAX_GIRLS {
        if SLOT_DANCER[slot].load(Ordering::Relaxed) {
            // A guest dancer: no moans; she says a line of `voices\generic\chatter\general`
            // now and then (her own pitch, her own distance to the camera).
            NEXT_ORGASM_MS[slot].store(0, Ordering::Relaxed);
            let next = NEXT_MOAN_MS[slot].load(Ordering::Relaxed);
            if next == 0 {
                let first = DANCER_TALK_GAP_MS[0] / 2 + next_rand(&mut rng) as u64 % DANCER_TALK_GAP_MS[0];
                NEXT_MOAN_MS[slot].store(now_ms + first, Ordering::Relaxed);
            } else if now_ms >= next {
                let pitch = crate::voice_pack::extra_pitch(slot);
                match crate::voice_pack::pick_extra_chatter() {
                    Some(path) => {
                        let ms = crate::voice_pack::clip_duration_ms(&path).filter(|&m| m > 0).unwrap_or(3_000).min(30_000);
                        let ms = (ms as f32 / pitch) as u64;
                        let gain = moan_gain(volume, share, girl_distance_gain(places[slot], cam, player, distance_volume));
                        if SOUND_LOGS.fetch_add(1, Ordering::Relaxed) < 12 {
                            tracing::info!(
                                "intimacy[extra]: girl {} (dancing) says '{}' ({ms} ms, gain {gain:.2})",
                                slot + 1,
                                crate::voice_pack::relative_clip_name(&path)
                            );
                        }
                        crate::scene_sfx::play_once_file(solo_channel(slot), path, gain, pitch);
                        NEXT_MOAN_MS[slot].store(now_ms + ms + dancer_talk_gap_ms(next_rand(&mut rng)), Ordering::Relaxed);
                    }
                    // No lines in the folder: she dances without a word.
                    None => NEXT_MOAN_MS[slot].store(now_ms + 30_000, Ordering::Relaxed),
                }
            }
            continue;
        }
        if crate::skeleton::solo_ped(slot) == 0 {
            NEXT_MOAN_MS[slot].store(0, Ordering::Relaxed);
            NEXT_ORGASM_MS[slot].store(0, Ordering::Relaxed);
            continue;
        }
        // Her orgasm timer follows the mod menu setting (off: no timer).
        let mut orgasm_at = NEXT_ORGASM_MS[slot].load(Ordering::Relaxed);
        match orgasm_interval {
            None => {
                orgasm_at = 0;
                NEXT_ORGASM_MS[slot].store(0, Ordering::Relaxed);
            }
            Some(iv) if orgasm_at == 0 => {
                orgasm_at = now_ms + orgasm_delay_ms(iv, next_rand(&mut rng)).max(FIRST_ORGASM_MIN_MS);
                NEXT_ORGASM_MS[slot].store(orgasm_at, Ordering::Relaxed);
            }
            Some(_) => {}
        }
        let next = NEXT_MOAN_MS[slot].load(Ordering::Relaxed);
        if next == 0 {
            NEXT_MOAN_MS[slot].store(now_ms + FIRST_MOAN_DELAY_MS + slot as u64 * MOAN_STAGGER_MS, Ordering::Relaxed);
            continue;
        }
        if now_ms < next {
            continue; // her last clip still plays, or she catches her breath
        }
        // Each girl on her own: her place against the camera.
        let gain = moan_gain(volume, share, girl_distance_gain(places[slot], cam, player, distance_volume));
        let pitch = crate::voice_pack::extra_pitch(slot);
        let length_of = |path: &Path, fallback: u64| -> u64 {
            let ms = crate::voice_pack::clip_duration_ms(path).filter(|&m| m > 0).unwrap_or(fallback).min(75_000);
            (ms as f32 / pitch) as u64
        };
        if let (Some(iv), true) = (orgasm_interval, orgasm_at != 0 && now_ms >= orgasm_at) {
            match crate::voice_pack::pick_extra_orgasm() {
                Some(path) => {
                    let ms = length_of(&path, 12_000);
                    tracing::info!(
                        "intimacy[extra]: girl {} orgasm '{}' ({ms} ms, gain {gain:.2}, pitch {pitch:.2})",
                        slot + 1,
                        crate::voice_pack::relative_clip_name(&path)
                    );
                    crate::scene_sfx::play_once_file(solo_channel(slot), path, gain, pitch);
                    // Her face shows it for as long as the clip plays.
                    crate::face::solo_vocal(slot, now_ms, ms, true);
                    NEXT_MOAN_MS[slot].store(now_ms + ms + 1_500, Ordering::Relaxed);
                    NEXT_ORGASM_MS[slot].store(now_ms + ms + orgasm_delay_ms(iv, next_rand(&mut rng)), Ordering::Relaxed);
                    continue;
                }
                None => NEXT_ORGASM_MS[slot].store(now_ms + 60_000, Ordering::Relaxed),
            }
        }
        let Some(path) = crate::voice_pack::pick_extra_moan(slot, mood, speed) else {
            NEXT_MOAN_MS[slot].store(now_ms + 5_000, Ordering::Relaxed);
            continue;
        };
        let ms = length_of(&path, 2_000);
        let (lo, hi) = crate::voice_pack::rest_gap_range(mood);
        let gap = lo + next_rand(&mut rng) as u64 % (hi - lo + 1);
        if SOUND_LOGS.fetch_add(1, Ordering::Relaxed) < 6 {
            tracing::info!(
                "intimacy[extra]: girl {} moan '{}' ({ms} ms, gain {gain:.2}, pitch {pitch:.2}, mood {mood})",
                slot + 1,
                crate::voice_pack::relative_clip_name(&path)
            );
        }
        crate::scene_sfx::play_once_file(solo_channel(slot), path, gain, pitch);
        // Her mouth moves with the moan.
        crate::face::solo_vocal(slot, now_ms, ms, false);
        NEXT_MOAN_MS[slot].store(now_ms + ms + gap, Ordering::Relaxed);
    }
    SOUND_RNG.store(rng, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped_solo_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("solo")
    }

    #[test]
    #[ignore = "needs the solo loops converted with tools/skyrim-port (not shipped)"]
    fn the_solo_loops_are_shipped_in_their_folders_and_usable() {
        let clips = load_solo_clips(&shipped_solo_dir());
        let names: Vec<&str> = clips.iter().map(|c| c.name.as_str()).collect();
        // The sub-folders `lying` (nine loops on the floor) and `standing` (the first of the
        // original five, "soft", was taken out).
        assert_eq!(
            names,
            [
                "lying\\01_lying_fingering_1",
                "lying\\02_lying_fingering_2",
                "lying\\03_lying_fingering_3",
                "lying\\04_lying_fingering_4",
                "lying\\05_lying_solo_1",
                "lying\\06_lying_solo_2",
                "lying\\07_lying_solo_3",
                "lying\\08_lying_solo_4",
                "lying\\09_lying_solo_5",
                "standing\\01_standing_solo_slow",
                "standing\\02_standing_solo_belly",
                "standing\\03_standing_solo_behind",
                "standing\\04_standing_solo_wide"
            ]
        );
        assert!(clips.len() > BOOKED_MAX, "booked dancers can start with different loops and still change");
        let h_root = crate::math::joaat32("SKEL_ROOT");
        for c in &clips {
            let lying = c.name.starts_with("lying\\");
            assert_eq!(c.actor.rig_kind, 1, "{}: the woman's rig", c.name);
            assert!((c.fps - 30.0).abs() < 0.5, "{}: {} fps", c.name, c.fps);
            // Four to ten seconds each, so a loop does not look like a short twitch.
            assert!((120..=300).contains(&c.frame_count), "{}: {} frames", c.name, c.frame_count);
            assert!(c.actor.tracks.len() >= 50, "{}: {} tracks", c.name, c.actor.tracks.len());
            for t in &c.actor.tracks {
                if let Some(r) = &t.rot {
                    assert_eq!(r.len() as u32, c.frame_count, "{}: a track of another length", c.name);
                }
            }
            // Standing: the hips stay between 0.70 and 0.90 m above the floor the whole loop
            // (SKEL_ROOT is stored relative to the standing height 0.965 m), and she stays on
            // her spot: the loop's offset puts her mean place onto it, and she never wanders
            // more than 5 cm from it.
            let root = c.actor.tracks.iter().find(|t| t.bone_hash == h_root).and_then(|t| t.trans.as_ref()).expect("root motion");
            let n = root.len() as f32;
            let (mx, my) = (root.iter().map(|v| v.x).sum::<f32>() / n, root.iter().map(|v| v.y).sum::<f32>() / n);
            assert!((mx + c.actor.root_offset.x).abs() < 0.002 && (my + c.actor.root_offset.y).abs() < 0.002, "{}: not centred", c.name);
            // Lying: the hips stay 5 to 35 cm above the floor, on the same spot.
            let hips_m = if lying { 0.05..=0.35 } else { 0.70..=0.90 };
            for v in root {
                let hip = v.z + 0.965;
                assert!(hips_m.contains(&hip), "{}: hips at {hip:.2} m", c.name);
                assert!(((v.x - mx).powi(2) + (v.y - my).powi(2)).sqrt() < 0.05, "{}: wanders", c.name);
            }
            // The height correction of the pair packs: 6 to 10 cm up for a standing woman,
            // next to nothing for one on the floor.
            let lift_m = if lying { -0.01..=0.03 } else { 0.06..=0.10 };
            assert!(lift_m.contains(&c.actor.root_offset.z), "{}: lift {}", c.name, c.actor.root_offset.z);
            // On top of it comes the floor lift of lying poses when the loop is started: none
            // for a standing loop, up to 10 cm for one flat on the floor.
            let floor_lift = crate::skeleton::solo_clip_with_floor_lift(&c.actor).root_offset.z - c.actor.root_offset.z;
            if lying {
                assert!((0.0..=0.10).contains(&floor_lift), "{}: floor lift {floor_lift}", c.name);
            } else {
                assert_eq!(floor_lift, 0.0, "{}", c.name);
            }
            // A closed loop: the last frame is close to the first.
            for t in &c.actor.tracks {
                if let Some(r) = &t.rot {
                    let (a, b) = (r[0], r[r.len() - 1]);
                    let dot = (a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w).abs();
                    assert!(dot > 0.995, "{}: bone {:#010x} jumps at the loop point (dot {dot:.4})", c.name, t.bone_hash);
                }
            }
        }
        // No two loops start in the same pose.
        for (i, a) in clips.iter().enumerate() {
            for b in &clips[i + 1..] {
                let differs = a.actor.tracks.iter().zip(&b.actor.tracks).any(|(x, y)| match (&x.rot, &y.rot) {
                    (Some(p), Some(q)) => (p[0].x * q[0].x + p[0].y * q[0].y + p[0].z * q[0].z + p[0].w * q[0].w).abs() < 0.999,
                    _ => false,
                });
                assert!(differs, "{} and {} start alike", a.name, b.name);
            }
        }
        // The sub-folder alone works too (files directly in the folder that is read), and a
        // folder that does not exist is simply empty.
        assert_eq!(load_solo_clips(&shipped_solo_dir().join("standing")).len(), 4);
        assert_eq!(load_solo_clips(&shipped_solo_dir().join("lying")).len(), 9);
        assert_eq!(load_solo_clips(&shipped_solo_dir().join("standing"))[0].name, "01_standing_solo_slow");
        assert!(load_solo_clips(Path::new("Z:\\no\\such\\folder")).is_empty());
    }

    #[test]
    fn one_more_girl_can_be_called_in_free_roam_or_in_jasons_booked_scene() {
        use CallContext::{FreeRoam, JasonScene, LuciaScene};
        for phase in [MainForExtra::None, MainForExtra::Waiting(1), MainForExtra::Leaving] {
            assert!(call_verdict(FreeRoam, phase, 0, MAX_GIRLS).is_err());
            assert!(call_verdict(JasonScene, phase, 0, MAX_GIRLS).is_err());
        }
        let following = MainForExtra::Following(1);
        let in_scene = MainForExtra::InScene(1);
        assert!(call_verdict(FreeRoam, in_scene, 0, MAX_GIRLS).is_err());
        assert!(call_verdict(JasonScene, following, 0, MAX_GIRLS).is_err());
        assert!(call_verdict(LuciaScene, in_scene, 0, MAX_GIRLS).is_err());
        for (context, phase) in [(FreeRoam, following), (JasonScene, in_scene)] {
            for n in 0..MAX_GIRLS {
                assert_eq!(call_verdict(context, phase, n, MAX_GIRLS), Ok(()));
            }
            assert!(call_verdict(context, phase, MAX_GIRLS, MAX_GIRLS).is_err());
        }
    }

    #[test]
    fn a_girl_of_a_cleared_club_lies_down_and_a_dancer_talks_now_and_then() {
        let names = ["lying\\01_lying_fingering_1", "lying\\05_lying_solo_1", "standing\\01_standing_solo_slow", "Lying\\mine", "own\\x"];
        // A girl of the booking: every loop. A girl of a cleared club: only the lying ones.
        assert_eq!(loop_candidates(&names, false), [0, 1, 2, 3, 4]);
        assert_eq!(loop_candidates(&names, true), [0, 1, 3]);
        // No lying loop in the folder (deleted by hand): any loop is better than none.
        assert_eq!(loop_candidates(&["standing\\a", "standing\\b"], true), [0, 1]);
        assert!(loop_candidates(&[], true).is_empty());
        // Among the lying ones: never her own, one no other girl plays as long as there is one.
        for roll in 0..60 {
            let next = pick_loop_of(&[0, 1, 3], Some(1), &[0], roll).unwrap();
            assert_eq!(next, 3);
            assert!([0, 1, 3].contains(&pick_loop_of(&[0, 1, 3], None, &[], roll).unwrap()));
        }
        assert_eq!(pick_loop_of(&[1], Some(1), &[], 7), Some(1), "a single loop is played on");
        assert_eq!(pick_loop_of(&[], None, &[], 7), None);
        // The same rule as for all loops.
        for roll in 0..40 {
            assert_eq!(pick_loop_of(&[0, 1, 2, 3], Some(1), &[0, 3], roll), pick_loop(4, Some(1), &[0, 3], roll));
        }
        // With the solo loops converted locally (not shipped), a club girl really lies down.
        let clips = load_solo_clips(&shipped_solo_dir());
        if !clips.is_empty() {
            let shipped: Vec<&str> = clips.iter().map(|c| c.name.as_str()).collect();
            let lying = loop_candidates(&shipped, true);
            assert_eq!(lying.len(), 9);
            assert!(lying.iter().all(|&i| shipped[i].starts_with("lying\\")));
        }
        // A dancer's lines come 10 to 25 s apart.
        for roll in [0u32, 1, 14_999, 15_000, 15_001, u32::MAX] {
            assert!((DANCER_TALK_GAP_MS[0]..=DANCER_TALK_GAP_MS[1]).contains(&dancer_talk_gap_ms(roll)));
        }
        assert!(APPROACH_TIMEOUT_MS >= 15_000 && APPROACH_DONE_M < SCENE_GAP_M);
    }

    #[test]
    fn one_or_two_girls_come_along_for_the_package_price() {
        let mut seen = [0usize; MAX_GIRLS + 1];
        for roll in 0..300u32 {
            let n = extra_count(roll);
            assert!((1..=BOOKED_MAX).contains(&n));
            seen[n] += 1;
        }
        assert_eq!(seen[..3], [0, 150, 150], "one and two are equally likely");
        assert_eq!((BOOKED_MAX, CLUB_AUTO_DANCERS), (2, 5));
        // The whole booking costs 350 when girls came along, whatever her own rate is.
        assert_eq!(PACKAGE_USD, 350);
        for rate in [0, 150, 250, 350] {
            assert_eq!(package_price(rate, 0), rate, "no extra girl: her own rate");
            for girls in 1..=3 {
                assert_eq!(package_price(rate, girls), 350);
            }
        }
        // The message when they are there.
        assert_eq!(arrival_text("Vicki", &[]), "");
        assert_eq!(arrival_text("Vicki", &["Zaria"]), "Vicki brought Zaria along.");
        assert_eq!(arrival_text("Vicki", &["Zaria", "Amber"]), "Vicki brought 2 girls along: Zaria and Amber.");
        assert_eq!(arrival_text("Vicki", &["Zaria", "Amber", "Stripgirl #5"]), "Vicki brought 3 girls along: Zaria, Amber and Stripgirl #5.");
    }

    #[test]
    fn a_scene_with_one_of_the_girls_makes_the_partner_a_guest_around_it() {
        let (jason, main, zara, amber) = (0x10usize, 0x20usize, 0x30usize, 0x40usize);
        let girls = [zara, amber];
        // The scene's woman is one of the girls (whichever actor she is).
        assert_eq!(girl_in_scene(&girls, jason, amber, Some(main)), Some(amber));
        assert_eq!(girl_in_scene(&girls, zara, jason, Some(main)), Some(zara));
        // A scene with the partner, or with a stranger: none of the girls is in it.
        assert_eq!(girl_in_scene(&girls, jason, main, Some(main)), None);
        assert_eq!(girl_in_scene(&girls, jason, 0x99, Some(main)), None);
        // The partner is never taken for one of the girls, and no ped is ped 0.
        assert_eq!(girl_in_scene(&[main, 0], jason, main, Some(main)), None);
        assert_eq!(girl_in_scene(&[0], 0, 0, None), None);
        // She is a guest only next to a scene with a girl, while the booking has her "in a scene".
        assert!(main_is_guest(Some(amber), Some(main), jason, amber));
        assert!(!main_is_guest(None, Some(main), jason, main), "her own scene: she is the scene's woman");
        assert!(!main_is_guest(Some(amber), None, jason, amber), "no booking in a scene");
        assert!(!main_is_guest(Some(amber), Some(main), jason, main), "never a guest and an actor at once");
        assert!(!main_is_guest(Some(amber), Some(0), jason, amber));
    }

    #[test]
    fn lucias_twin_is_lucia_under_her_own_name_and_free() {
        let lucia_idx = crate::fappages::LUCIA_AD_IDX;
        let lucia = crate::fappages::FAPPAGES_ADS[lucia_idx].to_companion_spec(lucia_idx);
        let twin = twin_spec();
        assert_eq!(lucia.display_name, "Lucia");
        assert_eq!(twin.display_name, TWIN_NAME);
        // Lucia's model, her default look and her nude pieces; a woman; free.
        assert_eq!(twin.model_key, crate::rva::LUCIA_MODEL_KEY);
        assert_eq!((twin.model_key, twin.outfit_id, twin.look_idx), (lucia.model_key, lucia.outfit_id, lucia.look_idx));
        assert_eq!(twin.nude_profile, lucia.nude_profile);
        assert!(!twin.is_male() && twin.rate_usd == 0);
        // She is not on the dancers' list an extra girl is picked from.
        assert!(lucia_idx >= crate::fappages::DANCER_COUNT);
        // The messages.
        assert_eq!(twin_arrival_text("Lucia", true), "Lucia brought her twin sister along.");
        assert_eq!(twin_arrival_text("Lucia", false), "Lucia's twin couldn't make it this time.");
    }

    #[test]
    fn the_girls_who_come_along_are_never_the_partner_and_never_twice_the_same() {
        let ads = &crate::fappages::FAPPAGES_ADS;
        let look = |i: usize| -> Look { (ads[i].model_key, ads[i].outfit_id, ads[i].look_idx) };
        for (i, ad) in ads.iter().enumerate() {
            let main = ad.to_companion_spec(i);
            let mut seen = std::collections::HashSet::new();
            for roll in 0..(ads.len() as u32 * 3) {
                let first = pick_extra_ad(roll, &main, &[]).unwrap();
                assert!(first < crate::fappages::DANCER_COUNT, "roll {roll}: a dancer, never a Pester woman or Lucia");
                assert_ne!(first, i, "roll {roll}: the partner herself");
                seen.insert(first);
                // The second and the third girl: nobody who is there already.
                let second = pick_extra_ad(roll.wrapping_mul(7) + 3, &main, &[look(first)]).unwrap();
                assert!(second != i && second != first, "roll {roll}");
                let third = pick_extra_ad(roll.wrapping_mul(13) + 5, &main, &[look(first), look(second)]).unwrap();
                assert!(third != i && third != first && third != second, "roll {roll}");
            }
            // Every dancer but the partner herself; with Lucia as the partner, every dancer.
            let dancers = crate::fappages::DANCER_COUNT;
            let others = if i < dancers { dancers - 1 } else { dancers };
            assert_eq!(seen.len(), others, "every other dancer can come along");
        }
        // A partner who is not on the roster (Mandy): any girl.
        let mandy = CompanionSpec::mandy();
        assert_eq!(pick_extra_ad(7, &mandy, &[]), Some(7));
        assert_eq!(pick_extra_ad(crate::fappages::DANCER_COUNT as u32 + 3, &mandy, &[]), Some(3));
        assert_eq!(pick_extra_ad(3, &mandy, &[look(3)]), Some(4));
        let full_roster: Vec<_> = (0..crate::fappages::DANCER_COUNT).map(look).collect();
        assert_eq!(full_roster.iter().copied().collect::<std::collections::HashSet<_>>().len(), full_roster.len());
        assert_eq!(pick_extra_ad(0, &mandy, &full_roster), None);
    }

    #[test]
    fn they_appear_around_the_partner_and_not_between_her_and_the_player() {
        let main = Vec3::new(10.0, 20.0, 5.0);
        for player in [Vec3::new(14.0, 20.0, 5.0), Vec3::new(10.0, 12.0, 5.0), Vec3::new(7.0, 23.0, 6.0)] {
            let spots = [spawn_spot(main, player, 0), spawn_spot(main, player, 1), spawn_spot(main, player, 2)];
            let to_player = (player.x - main.x, player.y - main.y);
            for (slot, s) in spots.iter().enumerate() {
                assert_eq!(s.z, main.z);
                let d = s.dist_2d(main);
                assert!((SPAWN_SIDE_M - 1e-3..=SPAWN_SIDE_M + 0.21).contains(&d), "girl {slot}: {d} m from the partner");
                // Never on the player's side of the partner.
                let dot = (s.x - main.x) * to_player.0 + (s.y - main.y) * to_player.1;
                assert!(dot < 1e-3, "girl {slot} stands between them ({dot})");
            }
            // Left, right, behind: three different places, well apart.
            assert!(spots[0].dist_2d(spots[1]) > 2.0 && spots[0].dist_2d(spots[2]) > 1.5 && spots[1].dist_2d(spots[2]) > 1.5);
        }
        // The player on top of the partner: still definite places.
        assert!((spawn_spot(main, main, 0).dist_2d(main) - SPAWN_SIDE_M).abs() < 1e-3);
        assert!(spawn_spot(main, main, 0).dist_2d(spawn_spot(main, main, 1)) > 2.0);
    }

    #[test]
    fn each_girl_gets_a_place_of_her_own_beside_the_scene() {
        let anchor = Vec3::new(100.0, 50.0, 10.0);
        // Scene yaw 0: forward is +y, right is +x.
        let her_right = Vec3::new(101.0, 49.0, 10.0);
        let s = scene_spots(anchor, 0.0, her_right);
        assert!((s[0].x - 102.2).abs() < 1e-3 && (s[0].y - 50.0).abs() < 1e-3, "her side first");
        assert!((s[1].x - 97.8).abs() < 1e-3, "then the other side");
        assert!((s[2].x - 100.0).abs() < 1e-3 && (s[2].y - 47.4).abs() < 1e-3, "then the foot end");
        assert!((s[3].x - 103.2).abs() < 1e-3 && (s[4].x - 96.8).abs() < 1e-3, "then further out");
        assert!((s[5].y - 52.6).abs() < 1e-3, "the head end last");
        let her_left = Vec3::new(98.0, 53.0, 10.0);
        assert!((scene_spots(anchor, 0.0, her_left)[0].x - 97.8).abs() < 1e-3);
        // Turned scene: all at scene height and outside the scene.
        for p in scene_spots(anchor, 1.1, her_right) {
            assert_eq!(p.z, anchor.z);
            assert!(p.dist_2d(anchor) >= SCENE_SIDE_M[0] - 1e-3, "outside the scene");
        }
        // The ring: every angle of the circle and every distance of the range come up, at scene
        // height.
        let (mut near, mut far) = (f32::MAX, 0.0f32);
        let mut sectors = [false; 12];
        for i in 0..5_000u32 {
            let p = ring_spot(anchor, i.wrapping_mul(2_654_435_761), i.wrapping_mul(40_503).wrapping_add(i >> 3));
            let d = p.dist_2d(anchor);
            assert!((SCENE_RING_M[0] - 1e-3..=SCENE_RING_M[1] + 1e-3).contains(&d) && p.z == anchor.z, "{d}");
            near = near.min(d);
            far = far.max(d);
            let angle = (p.y - anchor.y).atan2(p.x - anchor.x).rem_euclid(std::f32::consts::TAU);
            sectors[((angle / std::f32::consts::TAU * 12.0) as usize).min(11)] = true;
        }
        assert!(near < SCENE_RING_M[0] + 0.05 && far > SCENE_RING_M[1] - 0.05, "{near}..{far}");
        assert!(sectors.iter().all(|s| *s), "all around the scene: {sectors:?}");
        assert!(SCENE_RING_M[1] < SCENE_SIDE_M[1], "closer than the places of before");
        // Three girls on random ring places keep their distance to each other.
        let mut ring_taken: Vec<Vec3> = Vec::new();
        let mut roll = 12_345u32;
        for _ in 0..BOOKED_MAX {
            let ring: Vec<Vec3> = (0..RING_TRIES)
                .map(|_| {
                    roll = roll.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    ring_spot(anchor, roll >> 8, roll.rotate_left(13))
                })
                .collect();
            let p = pick_scene_spot(&ring, &ring_taken, Some).expect("a ring place");
            assert!(ring_taken.iter().all(|t| t.dist_2d(p) >= SCENE_GAP_M));
            ring_taken.push(p);
        }
        // In a room: the place with the widest wall clearance wins over an earlier one that is
        // only "not in the wall"; a place behind a wall (never usable) is never taken.
        let places = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(5.0, 0.0, 0.0), Vec3::new(9.0, 0.0, 0.0)];
        let room = |p: Vec3, clear: f32| -> Option<Vec3> {
            // The first hugs a wall (0.1 m), the second has 0.4 m, the third is behind a wall.
            let free = if p.x < 2.0 { 0.1 } else if p.x < 6.0 { 0.4 } else { -1.0 };
            (free >= clear && free >= 0.0).then_some(p)
        };
        assert_eq!(pick_room_spot(&places, &[], room), Some(places[1]), "0.3 m clear beats 0.1 m");
        assert_eq!(pick_room_spot(&places[..1], &[], room), Some(places[0]), "a tight place is still in the room");
        assert_eq!(pick_room_spot(&places[2..], &[], room), None, "behind a wall: never");
        assert_eq!(pick_room_spot(&places, &[places[1]], room), Some(places[0]), "the better place is taken");
        assert!(WALL_CLEAR_M.windows(2).all(|w| w[0] > w[1]) && WALL_CLEAR_M[2] == 0.0);
        // Places close around a point for small rooms, and the indoor arrival: within their ranges.
        for i in 0..200u32 {
            let r = i.wrapping_mul(2_654_435_761);
            let near = circle_spot(anchor, NEAR_RING_M, r >> 3, r.rotate_left(11)).dist_2d(anchor);
            assert!((NEAR_RING_M[0] - 1e-3..=NEAR_RING_M[1] + 1e-3).contains(&near));
            let arrive = circle_spot(anchor, INDOOR_ARRIVAL_M, r >> 3, r.rotate_left(11)).dist_2d(anchor);
            assert!((INDOOR_ARRIVAL_M[0] - 1e-3..=INDOOR_ARRIVAL_M[1] + 1e-3).contains(&arrive));
        }
        assert!(NEAR_RING_M[1] < SCENE_RING_M[0] && INDOOR_ARRIVAL_M[1] < 9.0, "closer than the ring / than the arrival in the open");
        // Three girls, every place usable: three different places, at least SCENE_GAP_M apart.
        let mut taken: Vec<Vec3> = Vec::new();
        for _ in 0..3 {
            let p = pick_scene_spot(&s, &taken, Some).expect("a place");
            assert!(taken.iter().all(|t| t.dist_2d(p) >= SCENE_GAP_M));
            taken.push(p);
        }
        assert_eq!(taken, [s[0], s[1], s[2]]);
        // A wall on her side: the first usable place is taken instead, and "usable" may move her
        // onto the floor there.
        let floor = |p: Vec3| (p.x < 101.0).then_some(Vec3::new(p.x, p.y, 9.5));
        let p = pick_scene_spot(&s, &[], floor).unwrap();
        assert!((p.x - 97.8).abs() < 1e-3 && p.z == 9.5);
        // The second girl then takes the next one: the foot end.
        let q = pick_scene_spot(&s, &[p], floor).unwrap();
        assert!((q.x - 100.0).abs() < 1e-3 && (q.y - 47.4).abs() < 1e-3);
        assert_eq!(pick_scene_spot(&s, &[], |_| None), None, "nothing usable");
        // She looks at the scene from her spot.
        let yaw = yaw_towards(s[0], anchor);
        let look = (-yaw.sin(), yaw.cos());
        assert!(look.0 < -0.99 && look.1.abs() < 0.05, "{look:?}");
        // In a solo loop she is stored turned half a circle: the entity points away from the
        // scene, so that she faces it. From every side, and the yaw stays in (-pi, pi].
        for i in 0..36 {
            let p = ring_spot(anchor, i * 1_000, 500);
            let solo = solo_yaw_facing(p, anchor);
            assert!(solo > -std::f32::consts::PI - 1e-4 && solo <= std::f32::consts::PI + 1e-4);
            let entity_fwd = (-solo.sin(), solo.cos());
            let to_scene = ((anchor.x - p.x) / p.dist_2d(anchor), (anchor.y - p.y) / p.dist_2d(anchor));
            assert!(entity_fwd.0 * to_scene.0 + entity_fwd.1 * to_scene.1 < -0.999, "entity turned away at {i}");
        }
    }

    #[test]
    fn loops_change_every_2_to_5_minutes_to_another_one() {
        let (mut lo, mut hi) = (u64::MAX, 0);
        for roll in 0..200_000u32 {
            let d = switch_delay_ms(roll.wrapping_mul(2_654_435_761));
            assert!((SWITCH_MIN_MS..=SWITCH_MAX_MS).contains(&d));
            lo = lo.min(d);
            hi = hi.max(d);
        }
        assert_eq!((SWITCH_MIN_MS, SWITCH_MAX_MS), (120_000, 300_000));
        assert!(lo < 121_000 && hi > 299_000, "the whole range is used ({lo}..{hi})");
        // Never the loop she plays; one no other girl plays, as long as there is one.
        for roll in 0..40 {
            let next = pick_loop(4, Some(1), &[0, 3], roll).unwrap();
            assert_eq!(next, 2, "the only loop that is free");
            let next = pick_loop(4, Some(1), &[0], roll).unwrap();
            assert!(next == 2 || next == 3);
            let next = pick_loop(4, Some(1), &[0, 2, 3], roll).unwrap();
            assert!(next != 1, "all taken: any but her own");
            assert!(pick_loop(4, None, &[], roll).unwrap() < 4);
            assert_eq!(pick_loop(2, Some(0), &[], roll), Some(1));
        }
        // All free loops come up.
        let seen: std::collections::HashSet<usize> = (0..40).filter_map(|r| pick_loop(4, Some(0), &[], r)).collect();
        assert_eq!(seen.len(), 3);
        assert_eq!(pick_loop(1, Some(0), &[], 5), Some(0), "one file only: it goes on");
        assert_eq!(pick_loop(0, None, &[], 5), None);
    }

    #[test]
    fn every_girl_is_heard_by_her_own_distance_and_quieter_than_the_partner() {
        let cam = Some(Vec3::new(0.0, 0.0, 0.0));
        let (near, far) = (Some(Vec3::new(1.5, 0.0, 0.0)), Some(Vec3::new(8.0, 0.0, 0.0)));
        assert_eq!(girl_distance_gain(near, cam, None, true), 1.0);
        assert!((girl_distance_gain(far, cam, None, true) - 0.25).abs() < 1e-6, "8 m: a quarter");
        assert_eq!(girl_distance_gain(far, cam, None, false), 1.0, "Distance Volume off");
        assert_eq!(girl_distance_gain(None, cam, None, true), 1.0, "place unknown");
        // Without a camera position the player is the listener.
        assert!((girl_distance_gain(far, None, Some(Vec3::new(4.0, 0.0, 0.0)), true) - 0.5).abs() < 1e-6);
        // Two girls at different places differ in volume; both stay below the partner's voice.
        let (g_near, g_far) =
            (moan_gain(80, 60, girl_distance_gain(near, cam, None, true)), moan_gain(80, 60, girl_distance_gain(far, cam, None, true)));
        assert!((g_near - 0.48).abs() < 1e-6 && (g_far - 0.12).abs() < 1e-6);
        // The "Extra Girl Volume" setting: her share of the voice volume, 40 % by default.
        assert!((moan_gain(100, crate::voice_pack::EXTRA_VOLUME_DEFAULT, 1.0) - 0.4).abs() < 1e-6);
        assert!((moan_gain(80, 20, 1.0) - 0.16).abs() < 1e-6 && (moan_gain(80, 100, 1.0) - 0.8).abs() < 1e-6);
        assert_eq!(moan_gain(0, 100, 1.0), 0.0);
        assert!(moan_gain(250, 400, 3.0) <= 1.0);
        assert!(!needs_catch_up(12.0, 0.5));
        assert!(needs_catch_up(41.0, 0.0) && needs_catch_up(6.0, 4.0));
    }

    #[test]
    fn orgasms_of_the_girls_come_around_the_interval_of_the_setting() {
        for (level, mean) in [(1u32, 240_000u64), (2, 120_000), (3, 60_000), (4, 30_000)] {
            let iv = crate::voice_pack::extra_orgasm_interval_ms(level).unwrap();
            assert_eq!(iv, mean);
            let (mut lo, mut hi, mut sum) = (u64::MAX, 0u64, 0u64);
            for roll in 0..50_000u32 {
                let d = orgasm_delay_ms(iv, roll.wrapping_mul(2_654_435_761));
                assert!(d >= iv * 6 / 10 && d <= iv * 14 / 10);
                lo = lo.min(d);
                hi = hi.max(d);
                sum += d;
            }
            let avg = sum / 50_000;
            assert!(avg.abs_diff(iv) < iv / 20, "level {level}: mean {avg} ms");
            assert!(lo < iv * 62 / 100 && hi > iv * 138 / 100);
        }
        assert!(crate::voice_pack::extra_orgasm_interval_ms(0).is_none(), "off");
    }
}
