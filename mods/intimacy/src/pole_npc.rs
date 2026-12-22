//! VISF+ 3.0.2: the stripper pole for women other than the one you play.
//!
//! - **The booked partner** (Jason's date): standing at a stripper pole with her, the prompt
//!   "Pole Dance: <name>" (`bootycall`'s furniture prompt slot) sends her onto the pole. While she
//!   dances the same prompt reads "Stop <name>'s Pole Dance". She dances until stopped, a scene
//!   starts, the booking ends, she gets into a car or the player goes more than `PARTNER_STOP_M`
//!   away.
//! - **The extra girls of a scene** (`extra_girl`): a free pole near the scene is taken by one
//!   girl, who walks over and dances on it instead of playing a solo loop (and does not moan).
//!
//! The moves, the pole search and the placing on the pole are upstream's (`escort`, VISF 0.1.17);
//! this module runs them on another ped. A pole is used by one woman at a time (the player, the
//! partner, or one girl).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::math::Vec3;
use crate::rva::{
    clear_ped_tasks_immediately_real_locked, does_anim_dict_exist_locked, entity_world_pos, get_anim_clip_locked,
    has_anim_dict_loaded_locked, has_current_script_handler_locked, is_ped_dead_or_dying, is_ped_live,
    is_ped_male_human, ped_current_vehicle, request_anim_dict_locked, stop_anim_task_locked,
    task_follow_nav_mesh_to_coord_locked,
};

/// The player stands this close to a pole for the "Pole Dance: <name>" prompt (as upstream's own
/// "Dance on Pole").
pub const PARTNER_PROMPT_POLE_M: f32 = 1.95;
/// While she dances, the stop prompt is shown up to this far from her.
pub const PARTNER_STOP_PROMPT_M: f32 = 8.0;
/// The player went this far away: she stops dancing and follows again.
pub const PARTNER_STOP_M: f32 = 25.0;
/// An extra girl takes a pole up to this far from the scene's centre (the same floor).
pub const SCENE_POLE_M: f32 = 8.0;
/// Two pole positions closer than this are the same pole.
const SAME_POLE_M: f32 = 0.6;
/// She walks to the pole first when she is further than this from her place at it.
const WALK_FROM_M: f32 = 1.5;
/// Close enough to her place at the pole: the dance starts.
const ARRIVED_M: f32 = 0.9;
const WALK_TIMEOUT_MS: u64 = 10_000;
const LOAD_TIMEOUT_MS: u64 = 6_000;
/// A dispatch that failed is tried again after this long; after `MAX_FAILS` she gives up.
const RETRY_MS: u64 = 400;
const MAX_FAILS: u32 = 12;
/// How long one move plays before the next: 15 to 25 s.
const SWITCH_MIN_MS: u64 = 15_000;
const SWITCH_SPAN_MS: u64 = 10_000;
/// How often the pole near the player is looked for while the partner follows on foot.
const SCAN_EVERY_MS: u64 = 700;
/// VISF+ 3.0.6: after a press the pole prompt rests this long (a held button pressed it again
/// and again: start, stop, start, ... every half second in a test).
const PROMPT_REST_MS: u64 = 1_500;

/// A woman's place at a pole: the pole's centre and floor, where she stands and which way she faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoleSpot {
    pub pole: Vec3,
    pub floor_z: f32,
    pub stand: Vec3,
    pub yaw: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// She walks to her place at the pole (`sent`: the walk was asked for; `until_ms`: give-up time).
    Walk { sent: bool, until_ms: u64 },
    /// The move's animation dictionary is asked for (`requested_ms` 0: not yet).
    Load { requested_ms: u64 },
    /// The move plays until `switch_ms`, then the next one.
    Dance { switch_ms: u64 },
}

/// One woman dancing on a pole (or on her way to it).
pub struct PoleDance {
    pub ped: usize,
    pub spot: PoleSpot,
    /// The looping pole moves she goes through, and which of them is next / playing.
    moves: Vec<usize>,
    k: usize,
    step: Step,
    retry_at_ms: u64,
    fails: u32,
    rng: u64,
    /// The animation that plays on her (to stop it cleanly).
    playing: Option<(u32, u32)>,
}

/// Pure: are these two pole positions the same pole?
pub fn same_pole(a: Vec3, b: Vec3) -> bool {
    a.dist_2d(b) < SAME_POLE_M && (a.z - b.z).abs() < 2.5
}

/// Pure: how long a move plays (15 to 25 s).
pub fn switch_delay_ms(roll: u32) -> u64 {
    SWITCH_MIN_MS + u64::from(roll) % (SWITCH_SPAN_MS + 1)
}

/// Pure: the prompt for the partner at a pole.
pub fn partner_prompt_label(name: &str, dancing: bool) -> String {
    if dancing { format!("Stop {name}'s Pole Dance") } else { format!("Pole Dance: {name}") }
}

/// Pure: is a pole free for `me`? Not the player's, not taken by anybody else.
pub fn pole_is_free(pole: Vec3, me: usize, player_pole: Option<Vec3>, claims: &[(usize, Vec3)]) -> bool {
    player_pole.is_none_or(|p| !same_pole(p, pole)) && claims.iter().all(|&(ped, p)| ped == me || !same_pole(p, pole))
}

fn next_rand(rng: &mut u64) -> u32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *rng = x;
    (x >> 32) as u32
}

impl PoleDance {
    /// `ped` dances on the pole of `spot`; she walks there first if she stands away from it.
    pub fn new(ped: usize, spot: PoleSpot, her_pos: Vec3, seed: u64) -> Self {
        let walk = her_pos.dist_2d(spot.stand) > WALK_FROM_M;
        Self {
            ped,
            spot,
            moves: crate::escort::npc_pole_moves(),
            k: 0,
            step: if walk { Step::Walk { sent: false, until_ms: 0 } } else { Step::Load { requested_ms: 0 } },
            retry_at_ms: 0,
            fails: 0,
            rng: seed | 1,
            playing: None,
        }
    }

    /// Starts the current move again (after her look changed, which can end the dance task).
    pub fn restart(&mut self) {
        if !matches!(self.step, Step::Walk { .. }) {
            self.step = Step::Load { requested_ms: 0 };
        }
        self.retry_at_ms = 0;
    }

    fn next_move(&mut self) {
        if !self.moves.is_empty() {
            self.k = (self.k + 1) % self.moves.len();
        }
        self.step = Step::Load { requested_ms: 0 };
    }

    /// One step on the script thread. `false`: she cannot dance (gone, no move works); the caller
    /// lets her go.
    ///
    /// # Safety
    /// Script thread, under `RVA_NATIVES_LOCK`.
    pub unsafe fn step_locked(&mut self, now_ms: u64) -> bool {
        if !is_ped_live(self.ped) || is_ped_dead_or_dying(self.ped) || self.moves.is_empty() || self.fails >= MAX_FAILS {
            return false;
        }
        if now_ms < self.retry_at_ms {
            return true;
        }
        match self.step {
            Step::Walk { sent, until_ms } => {
                let Some(pos) = entity_world_pos(self.ped) else { return false };
                if pos.dist_2d(self.spot.stand) <= ARRIVED_M || (sent && now_ms >= until_ms) {
                    self.step = Step::Load { requested_ms: 0 };
                } else if !sent {
                    let ok = unsafe {
                        task_follow_nav_mesh_to_coord_locked(self.ped, self.spot.stand, 1.0, WALK_TIMEOUT_MS as i32, 0.3, self.spot.yaw)
                    };
                    self.step = if ok {
                        Step::Walk { sent: true, until_ms: now_ms + WALK_TIMEOUT_MS }
                    } else {
                        Step::Load { requested_ms: 0 }
                    };
                }
            }
            Step::Load { requested_ms } => {
                if !unsafe { has_current_script_handler_locked() } {
                    return true;
                }
                let idx = self.moves[self.k];
                let (dict, clip, label) = crate::escort::npc_pole_move(idx);
                if requested_ms == 0 {
                    if !unsafe { does_anim_dict_exist_locked(dict) } {
                        self.fails += 1;
                        self.next_move();
                        return true;
                    }
                    unsafe { request_anim_dict_locked(dict) };
                    self.step = Step::Load { requested_ms: now_ms.max(1) };
                    return true;
                }
                if !unsafe { has_anim_dict_loaded_locked(dict) } {
                    if now_ms.saturating_sub(requested_ms) > LOAD_TIMEOUT_MS {
                        self.fails += 1;
                        self.next_move();
                    }
                    return true;
                }
                let clip_ptr = unsafe { get_anim_clip_locked(dict, clip) };
                let ok = clip_ptr != 0
                    && unsafe {
                        crate::escort::npc_pole_dispatch_locked(self.ped, self.spot.pole, self.spot.floor_z, self.spot.yaw, idx, clip_ptr)
                    };
                if ok {
                    self.playing = Some((dict, clip));
                    self.fails = 0;
                    let wait = switch_delay_ms(next_rand(&mut self.rng));
                    self.step = Step::Dance { switch_ms: now_ms + wait };
                    tracing::info!(
                        "intimacy[pole-npc]: ped {:#x} dances '{label}' at the pole ({:.2},{:.2},{:.2}), next move in {:.0} s",
                        self.ped,
                        self.spot.pole.x,
                        self.spot.pole.y,
                        self.spot.pole.z,
                        wait as f32 / 1000.0
                    );
                } else {
                    self.fails += 1;
                    self.retry_at_ms = now_ms + RETRY_MS;
                    if clip_ptr == 0 {
                        self.next_move();
                    }
                }
            }
            Step::Dance { switch_ms } => {
                if now_ms >= switch_ms {
                    self.next_move();
                }
            }
        }
        true
    }

    /// Ends her dance: the animation stops and she stands at the pole, free to walk again.
    ///
    /// # Safety
    /// Script thread, under `RVA_NATIVES_LOCK`.
    pub unsafe fn stop_locked(&mut self) {
        if !is_ped_live(self.ped) {
            return;
        }
        if let Some((dict, clip)) = self.playing.take() {
            unsafe { stop_anim_task_locked(self.ped, dict, clip, -4.0) };
        }
        unsafe { clear_ped_tasks_immediately_real_locked(self.ped, false) };
    }
}

// ---- which woman uses which pole ----------------------------------------------------------------

/// The poles taken by the partner and the extra girls: `(ped, pole)`.
static CLAIMS: Mutex<Vec<(usize, Vec3)>> = Mutex::new(Vec::new());

fn claims() -> Vec<(usize, Vec3)> {
    CLAIMS.lock().map(|c| c.clone()).unwrap_or_default()
}

/// `ped` uses `pole` from now on.
pub fn claim(ped: usize, pole: Vec3) {
    if let Ok(mut c) = CLAIMS.lock() {
        c.retain(|&(p, _)| p != ped);
        c.push((ped, pole));
    }
}

/// `ped` uses no pole any more.
pub fn release(ped: usize) {
    if let Ok(mut c) = CLAIMS.lock() {
        c.retain(|&(p, _)| p != ped);
    }
}

/// A free pole within `max_dist` of `near` (the same floor), with the place at it of a woman
/// coming from `from`. `me`: the woman asking (her own pole counts as free).
pub fn find_free_spot(near: Vec3, max_dist: f32, from: Vec3, me: usize) -> Option<PoleSpot> {
    let (pole, floor_z) = crate::escort::find_pole_near(near, max_dist)?;
    if !pole_is_free(pole, me, crate::escort::player_pole(), &claims()) {
        return None;
    }
    let (stand, yaw) = crate::escort::npc_pole_stand(pole, floor_z, from);
    Some(PoleSpot { pole, floor_z, stand, yaw })
}

// ---- the booked partner -------------------------------------------------------------------------

/// What the prompt last offered: `(partner, pole, floor)` for "Pole Dance", or the partner who
/// dances (pole `None`) for "Stop".
#[derive(Clone, Copy, Debug)]
struct Offer {
    partner: usize,
    pole: Option<(Vec3, f32)>,
}

enum Want {
    Start { partner: usize, pole: Vec3, floor_z: f32 },
    Stop,
}

static PARTNER: Mutex<Option<PoleDance>> = Mutex::new(None);
static WANT: Mutex<Option<Want>> = Mutex::new(None);
static OFFER: Mutex<Option<Offer>> = Mutex::new(None);
static PROMPT_SHOWN: AtomicBool = AtomicBool::new(false);
static LAST_PRESS_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Pure: does the prompt rest after a press at `last_ms` (0 = never pressed)?
pub fn prompt_resting(now_ms: u64, last_ms: u64) -> bool {
    last_ms != 0 && now_ms.saturating_sub(last_ms) < PROMPT_REST_MS
}
static HAS_WORK: AtomicBool = AtomicBool::new(false);
/// The last pole search next to the player: `(when, player position, result)`.
static SCAN: Mutex<(u64, Vec3, Option<(Vec3, f32)>)> = Mutex::new((0, Vec3::ZERO, None));

/// The partner who dances on a pole right now.
pub fn partner_dancing() -> Option<usize> {
    PARTNER.lock().ok().and_then(|p| p.as_ref().map(|d| d.ped))
}

/// Is the pole prompt ("Pole Dance: <name>" / "Stop ...") showing?
pub fn prompt_shown() -> bool {
    PROMPT_SHOWN.load(Ordering::Acquire)
}

/// No pole prompt is showing (another prompt or none).
pub fn clear_prompt() {
    PROMPT_SHOWN.store(false, Ordering::Release);
    if let Ok(mut o) = OFFER.lock() {
        *o = None;
    }
}

pub fn has_script_work() -> bool {
    HAS_WORK.load(Ordering::Acquire)
}

fn pole_near_player(ppos: Vec3, now_ms: u64) -> Option<(Vec3, f32)> {
    let Ok(mut scan) = SCAN.lock() else { return None };
    if now_ms.saturating_sub(scan.0) >= SCAN_EVERY_MS || scan.1.dist(ppos) > 0.5 {
        *scan = (now_ms, ppos, crate::escort::find_pole_near(ppos, PARTNER_PROMPT_POLE_M));
    }
    scan.2
}

/// `bootycall` (script thread, the partner follows): the pole prompt for this frame, if any.
/// Jason (any male player) with a female partner: "Pole Dance: <name>" when he stands at a free
/// pole with her on foot, "Stop <name>'s Pole Dance" while she dances near him.
pub fn partner_prompt(player: usize, partner: usize, name: &str, ppos: Vec3, mpos: Vec3, on_foot: bool, now_ms: u64) -> Option<String> {
    let offer = if prompt_resting(now_ms, LAST_PRESS_MS.load(Ordering::Relaxed)) {
        None
    } else if partner_dancing() == Some(partner) {
        (ppos.dist(mpos) <= PARTNER_STOP_PROMPT_M).then_some(Offer { partner, pole: None })
    } else if on_foot && is_ped_male_human(player) && !is_ped_male_human(partner) {
        pole_near_player(ppos, now_ms)
            .filter(|&(pole, _)| pole_is_free(pole, partner, crate::escort::player_pole(), &claims()))
            .map(|p| Offer { partner, pole: Some(p) })
    } else {
        None
    };
    PROMPT_SHOWN.store(offer.is_some(), Ordering::Release);
    if let Ok(mut o) = OFFER.lock() {
        *o = offer;
    }
    offer.map(|o| partner_prompt_label(name, o.pole.is_none()))
}

/// The pole prompt was pressed: she goes to the pole, or stops dancing.
pub fn on_prompt_pressed() {
    let now = crate::now_ms();
    if prompt_resting(now, LAST_PRESS_MS.load(Ordering::Relaxed)) {
        return;
    }
    let Some(offer) = OFFER.lock().ok().and_then(|o| *o) else { return };
    LAST_PRESS_MS.store(now.max(1), Ordering::Relaxed);
    let want = match offer.pole {
        Some((pole, floor_z)) => Want::Start { partner: offer.partner, pole, floor_z },
        None => Want::Stop,
    };
    if let Ok(mut w) = WANT.lock() {
        *w = Some(want);
        HAS_WORK.store(true, Ordering::Release);
    }
    clear_prompt();
}

/// Script thread (`undress::hook_unlock`, after `bootycall`): starts, runs and ends the partner's dance.
///
/// # Safety
/// Script thread, under `RVA_NATIVES_LOCK`.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    let want = WANT.lock().ok().and_then(|mut w| w.take());
    let Ok(mut slot) = PARTNER.lock() else { return };
    match want {
        Some(Want::Stop) => {
            if let Some(mut d) = slot.take() {
                unsafe { d.stop_locked() };
                release(d.ped);
                tracing::info!("intimacy[pole-npc]: partner {:#x} stops her pole dance", d.ped);
            }
        }
        Some(Want::Start { partner, pole, floor_z }) => {
            if let Some(mut d) = slot.take() {
                unsafe { d.stop_locked() };
                release(d.ped);
            }
            if let Some(mpos) = entity_world_pos(partner) {
                let (stand, yaw) = crate::escort::npc_pole_stand(pole, floor_z, mpos);
                let spot = PoleSpot { pole, floor_z, stand, yaw };
                claim(partner, pole);
                // She leaves whatever she does (following) for the walk to the pole.
                unsafe { clear_ped_tasks_immediately_real_locked(partner, false) };
                *slot = Some(PoleDance::new(partner, spot, mpos, now_ms ^ partner as u64));
                tracing::info!(
                    "intimacy[pole-npc]: partner {partner:#x} goes to the pole ({:.2},{:.2},{:.2}), {:.1} m away",
                    pole.x,
                    pole.y,
                    pole.z,
                    mpos.dist_2d(stand)
                );
            }
        }
        None => {}
    }
    if let Some(d) = slot.as_mut() {
        let player = crate::rva::local_player_ped();
        let near = player
            .and_then(entity_world_pos)
            .zip(entity_world_pos(d.ped))
            .is_some_and(|(p, m)| p.dist(m) <= PARTNER_STOP_M);
        let booked = crate::bootycall::active_companion_ped() == Some(d.ped);
        let why = if crate::is_scene_active() {
            Some("a scene starts")
        } else if !booked {
            Some("the booking is over")
        } else if !near {
            Some("the player went away")
        } else if ped_current_vehicle(d.ped).is_some() {
            Some("she is in a car")
        } else {
            None
        };
        let keep = why.is_none() && unsafe { d.step_locked(now_ms) };
        if !keep {
            if let Some(mut d) = slot.take() {
                if crate::is_scene_active() {
                    // The scene holds and poses her: only our animation goes.
                    if let Some((dict, clip)) = d.playing.take() {
                        unsafe { stop_anim_task_locked(d.ped, dict, clip, -4.0) };
                    }
                } else {
                    unsafe { d.stop_locked() };
                }
                release(d.ped);
                tracing::info!("intimacy[pole-npc]: partner {:#x} stops dancing ({})", d.ped, why.unwrap_or("the dance could not go on"));
            }
        }
    }
    HAS_WORK.store(slot.is_some() || WANT.lock().is_ok_and(|w| w.is_some()), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_woman_per_pole() {
        let pole = Vec3::new(-469.0, 1240.6, 8.4);
        let other = Vec3::new(-460.0, 1240.6, 8.4);
        assert!(same_pole(pole, Vec3::new(-469.2, 1240.5, 8.3)));
        assert!(!same_pole(pole, other));
        assert!(!same_pole(pole, Vec3::new(-469.0, 1240.6, 12.0)), "a floor above is another pole");
        // Nobody on it: free. The player dances on it: taken for everybody else.
        assert!(pole_is_free(pole, 1, None, &[]));
        assert!(!pole_is_free(pole, 1, Some(pole), &[]));
        assert!(pole_is_free(other, 1, Some(pole), &[]));
        // A girl on it: taken for the others, still hers.
        let claims = [(7usize, pole)];
        assert!(!pole_is_free(pole, 1, None, &claims));
        assert!(pole_is_free(pole, 7, None, &claims));
        assert!(pole_is_free(other, 1, None, &claims));
    }

    #[test]
    fn moves_change_every_15_to_25_seconds() {
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..500 {
            let d = switch_delay_ms(next_rand(&mut rng));
            assert!((15_000..=25_000).contains(&d), "{d}");
        }
        assert_eq!(switch_delay_ms(0), 15_000);
    }

    #[test]
    fn a_held_button_does_not_press_the_prompt_again() {
        assert!(!prompt_resting(10_000, 0), "never pressed");
        assert!(prompt_resting(10_400, 10_000) && prompt_resting(11_499, 10_000));
        assert!(!prompt_resting(11_500, 10_000));
    }

    #[test]
    fn the_prompt_names_her() {
        assert_eq!(partner_prompt_label("Vicki", false), "Pole Dance: Vicki");
        assert_eq!(partner_prompt_label("Hot Cherry", true), "Stop Hot Cherry's Pole Dance");
    }

    #[test]
    fn claims_are_per_woman() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        claim(0x10, a);
        claim(0x10, a);
        claim(0x20, Vec3::new(9.0, 2.0, 3.0));
        assert_eq!(claims().iter().filter(|(p, _)| *p == 0x10).count(), 1);
        release(0x10);
        release(0x20);
        assert!(claims().iter().all(|(p, _)| *p != 0x10 && *p != 0x20));
    }
}
