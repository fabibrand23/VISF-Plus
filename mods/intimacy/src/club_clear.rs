//! "Clear the club" (VISF+ 1.0.4): the fourth reply in Vicki's Fappages chat. For `CLUB_USD`
//! Jason is taken to her club, the club and its surroundings are emptied of everybody else, and
//! while the two are there one more dancer after the other shows up (every 2 to 6 minutes),
//! comes over and, when a scene runs, either dances slowly or lies down and pleasures herself.
//!
//! What lives where:
//! - `phone.rs`: the reply bubble; `bootycall.rs`: the booking (he picks her up at the club,
//!   the teleport there, the price), which switches this module on and off.
//! - here: the session's state, the timing of the arrivals, and the sweep that collects the
//!   people to remove (script thread, about every 1.5 s).
//! - `club_dancers.rs` (ViceHook script fiber): keeps new passers-by from being created
//!   (`SET_PED_DENSITY_MULTIPLIER_THIS_FRAME`, `SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME`),
//!   deletes the collected people (`DELETE_PED`) and plays the dance scenarios.
//! - `extra_girl.rs`: the dancers who arrive are extra girls of the booking (spawned, followed,
//!   undressed and voiced there), with a role of their own in a scene.
//!
//! Without ViceHook nobody is removed and nobody dances; the booking, the teleport and the
//! arriving girls (who then all lie down) still work.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::math::Vec3;

/// What the booking costs (instead of her own rate).
pub const CLUB_USD: u32 = 5_000;
/// Everybody on foot within this distance of the club is removed...
pub const CLEAR_RADIUS_M: f32 = 250.0;
/// ...and within this distance also the people the club's own scripts put there (dancers on
/// stage, bar staff, bouncers); further out those are left alone.
pub const INNER_RADIUS_M: f32 = 60.0;
/// The sweep runs this often, and only while Jason is this close to the club.
pub const SWEEP_EVERY_MS: u64 = 1_500;
pub const SWEEP_PLAYER_RANGE_M: f32 = CLEAR_RADIUS_M + 100.0;
/// At most so many people are handed over per sweep (the rest follows in the next one).
pub const SWEEP_BATCH: usize = 48;
/// One more dancer arrives after a random time in this range.
pub const ARRIVAL_MIN_MS: u64 = 120_000;
pub const ARRIVAL_MAX_MS: u64 = 360_000;
/// She appears this far from Jason and walks over.
pub const ARRIVAL_RING_M: [f32; 2] = [9.0, 14.0];

/// What an arriving dancer does while a scene runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClubAct {
    /// Dances slowly at her place and talks now and then.
    Dance,
    /// Lies down and pleasures herself, moaning.
    Solo,
}

/// Pure: the pause until the next dancer arrives.
pub fn arrival_delay_ms(roll: u32) -> u64 {
    ARRIVAL_MIN_MS + roll as u64 % (ARRIVAL_MAX_MS - ARRIVAL_MIN_MS + 1)
}

/// Pure: what an arriving dancer does: either, at even odds. Without the dance scenarios
/// (`can_dance` false: no ViceHook) she lies down.
pub fn pick_act(roll: u32, can_dance: bool) -> ClubAct {
    if can_dance && roll % 2 == 0 { ClubAct::Dance } else { ClubAct::Solo }
}

/// Pure: a place for her to appear at: on a ring around Jason (`ARRIVAL_RING_M`), any direction.
pub fn arrival_spot(player: Vec3, angle_roll: u32, dist_roll: u32) -> Vec3 {
    let angle = (angle_roll % 36_000) as f32 / 36_000.0 * std::f32::consts::TAU;
    let d = ARRIVAL_RING_M[0] + (dist_roll % 1_001) as f32 / 1_000.0 * (ARRIVAL_RING_M[1] - ARRIVAL_RING_M[0]);
    Vec3::new(player.x + angle.cos() * d, player.y + angle.sin() * d, player.z)
}

/// Whom the sweep may never take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// Jason, the booked woman, a girl of the booking.
    Ours,
    /// Sits in a vehicle (removing a driver leaves a car rolling on its own).
    InVehicle,
    /// Too far from the club.
    OutOfRange,
}

/// Pure: is a ped at `dist_m` from the club to be removed? `Ok(inner)`: yes, and `inner` says
/// whether it stands in the club itself (there the club's own staff goes too).
pub fn sweep_verdict(dist_m: f32, ours: bool, in_vehicle: bool) -> Result<bool, Keep> {
    if ours {
        Err(Keep::Ours)
    } else if !(dist_m <= CLEAR_RADIUS_M) {
        Err(Keep::OutOfRange)
    } else if in_vehicle {
        Err(Keep::InVehicle)
    } else {
        Ok(dist_m <= INNER_RADIUS_M)
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static CENTER: Mutex<Vec3> = Mutex::new(Vec3::ZERO);
static LAST_SWEEP_MS: AtomicU64 = AtomicU64::new(0);
static SWEEPS: AtomicU64 = AtomicU64::new(0);
static HANDED_OVER: AtomicU64 = AtomicU64::new(0);

/// Is a "Clear the club" booking running?
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// The club of the running session.
pub fn center() -> Vec3 {
    CENTER.lock().map(|c| *c).unwrap_or(Vec3::ZERO)
}

/// The booking starts: the club at `club_pos` is kept empty from now on.
pub fn begin(club_pos: Vec3) {
    if let Ok(mut c) = CENTER.lock() {
        *c = club_pos;
    }
    LAST_SWEEP_MS.store(0, Ordering::Relaxed);
    SWEEPS.store(0, Ordering::Relaxed);
    HANDED_OVER.store(0, Ordering::Relaxed);
    let script = crate::club_dancers::ensure_script_for_club();
    ACTIVE.store(true, Ordering::Release);
    tracing::info!(
        "intimacy[club]: clear the club at ({:.1},{:.1},{:.1}): {CLEAR_RADIUS_M:.0} m around it, ViceHook script: {script}",
        club_pos.x,
        club_pos.y,
        club_pos.z
    );
    if !script {
        crate::undress::request_toast("CLUB", "ViceHook is not loaded: the club cannot be emptied (the rest works).", 6.0);
    }
}

/// The booking is over (she was sent home, the world was torn down).
pub fn end(reason: &str) {
    if ACTIVE.swap(false, Ordering::AcqRel) {
        tracing::info!(
            "intimacy[club]: session over ({reason}): {} sweep(s), {} people handed over for removal",
            SWEEPS.load(Ordering::Relaxed),
            HANDED_OVER.load(Ordering::Relaxed)
        );
        crate::club_dancers::drop_club_work();
    }
}

/// Script thread (natives locked), from the unlock hook while a session runs: collects the
/// people around the club and hands them to the ViceHook fiber, which removes them.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    if !active() || now_ms.saturating_sub(LAST_SWEEP_MS.load(Ordering::Relaxed)) < SWEEP_EVERY_MS {
        return;
    }
    LAST_SWEEP_MS.store(now_ms, Ordering::Relaxed);
    if crate::rva::is_on_mission() {
        return; // a mission's people are not touched
    }
    let Some(player) = crate::rva::local_player_ped().filter(|&p| crate::rva::is_ped_live(p)) else { return };
    let Some(ppos) = crate::rva::entity_world_pos(player) else { return };
    let club = center();
    if ppos.dist_2d(club) > SWEEP_PLAYER_RANGE_M {
        return;
    }
    let partner = crate::bootycall::active_companion_ped().unwrap_or(0);
    let girls = crate::extra_girl::our_peds();
    let mut found: Vec<(usize, bool)> = Vec::new();
    crate::rva::for_each_live_ped(player, |ped, pos, _| {
        if found.len() >= SWEEP_BATCH {
            return;
        }
        let ours = ped == partner || girls.contains(&ped);
        // The cheap checks first; the vehicle is only asked for candidates.
        let dist = pos.dist_2d(club);
        if ours || !(dist <= CLEAR_RADIUS_M) {
            return;
        }
        if let Ok(inner) = sweep_verdict(dist, false, crate::rva::ped_current_vehicle(ped).is_some()) {
            found.push((ped, inner));
        }
    });
    let Some(player_ref) = (unsafe { crate::rva::entity_to_ref16_locked(player) }) else { return };
    let list: Vec<([u64; 2], bool)> =
        found.iter().filter_map(|&(ped, inner)| unsafe { crate::rva::entity_to_ref16_locked(ped) }.map(|r| (r.0, inner))).collect();
    let n = SWEEPS.fetch_add(1, Ordering::Relaxed) + 1;
    HANDED_OVER.fetch_add(list.len() as u64, Ordering::Relaxed);
    if n <= 3 || (!list.is_empty() && n % 20 == 0) {
        tracing::info!("intimacy[club]: sweep {n}: {} people around the club to remove", list.len());
    }
    crate::club_dancers::submit_sweep(player_ref.0, list);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dancer_arrives_every_two_to_six_minutes_and_dances_or_lies_down() {
        let (mut lo, mut hi) = (u64::MAX, 0);
        for roll in 0..300_000u32 {
            let d = arrival_delay_ms(roll.wrapping_mul(2_654_435_761));
            assert!((ARRIVAL_MIN_MS..=ARRIVAL_MAX_MS).contains(&d));
            lo = lo.min(d);
            hi = hi.max(d);
        }
        assert_eq!((ARRIVAL_MIN_MS, ARRIVAL_MAX_MS), (120_000, 360_000));
        assert!(lo < 121_000 && hi > 359_000, "the whole range is used ({lo}..{hi})");
        // Either role, at even odds; without the dance scenarios she lies down.
        let dancers = (0..1_000u32).filter(|r| pick_act(*r, true) == ClubAct::Dance).count();
        assert_eq!(dancers, 500);
        assert!((0..100).all(|r| pick_act(r, false) == ClubAct::Solo));
        // She appears 9 to 14 m from him, in any direction, at his height.
        let me = Vec3::new(-6360.0, 3590.0, 7.8);
        let mut sectors = [false; 8];
        for i in 0..2_000u32 {
            let p = arrival_spot(me, i.wrapping_mul(2_654_435_761), i.wrapping_mul(40_503));
            let d = p.dist_2d(me);
            assert!((ARRIVAL_RING_M[0] - 1e-3..=ARRIVAL_RING_M[1] + 1e-3).contains(&d) && p.z == me.z);
            let a = (p.y - me.y).atan2(p.x - me.x).rem_euclid(std::f32::consts::TAU);
            sectors[((a / std::f32::consts::TAU * 8.0) as usize).min(7)] = true;
        }
        assert!(sectors.iter().all(|s| *s));
        assert_eq!(CLUB_USD, 5_000);
    }

    #[test]
    fn the_sweep_takes_everybody_on_foot_but_never_our_own() {
        // In the club itself: everybody, also the club's own staff.
        assert_eq!(sweep_verdict(12.0, false, false), Ok(true));
        assert_eq!(sweep_verdict(INNER_RADIUS_M, false, false), Ok(true));
        // Around it: passers-by only.
        assert_eq!(sweep_verdict(INNER_RADIUS_M + 1.0, false, false), Ok(false));
        assert_eq!(sweep_verdict(CLEAR_RADIUS_M, false, false), Ok(false));
        // Never: Jason's company, people in vehicles, people further away.
        assert_eq!(sweep_verdict(3.0, true, false), Err(Keep::Ours));
        assert_eq!(sweep_verdict(3.0, true, true), Err(Keep::Ours));
        assert_eq!(sweep_verdict(40.0, false, true), Err(Keep::InVehicle));
        assert_eq!(sweep_verdict(CLEAR_RADIUS_M + 0.1, false, false), Err(Keep::OutOfRange));
        assert_eq!(sweep_verdict(f32::NAN, false, false), Err(Keep::OutOfRange), "an unreadable place is no reason to remove");
        assert!(INNER_RADIUS_M < CLEAR_RADIUS_M && SWEEP_PLAYER_RANGE_M > CLEAR_RADIUS_M);
        assert!((200.0..=400.0).contains(&CLEAR_RADIUS_M), "a few hundred metres");
    }

    #[test]
    fn a_session_is_switched_on_and_off() {
        assert!(!active());
        // `begin` needs the game (ViceHook); the switch itself is plain state.
        ACTIVE.store(true, Ordering::Release);
        assert!(active());
        ACTIVE.store(false, Ordering::Release);
        end("test");
        assert!(!active());
    }
}
