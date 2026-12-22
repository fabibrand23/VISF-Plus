//! Companion dirty talk (VISF Teleport Edition): while a booked partner follows Jason around in
//! free roam, she says a line every now and then, in the voice a scene with her would use:
//!
//! - on foot: general lines (`chatter\general`),
//! - in a car: car lines (`chatter\car`) and general lines,
//! - in a car, rarely: "pull over, this spot is fine" (`chatter\pullover`).
//!
//! How often is the "Companion Dirty Talk" mod setting (0 = off .. 4 = very often, default 2).
//! Nothing is said during scenes, in the pause menu, with the phone or a dialog open, or when she
//! is not close to Jason.
//!
//! Greeting: the first time a booked woman is within `GREETING_DIST_M` of Jason (she came to him,
//! was brought, or he walked up to her), she says one greeting (`greeting`), once per booking.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::voice_pack::Cat;

/// She must be this close to Jason (m) to talk.
const NEAR_M: f32 = 18.0;
/// Chance (%) that a line in a car is a "pull over" one, once `PULLOVER_GAP_MS` has passed.
pub const PULLOVER_CHANCE: u32 = 12;
pub const PULLOVER_GAP_MS: u64 = 240_000;
/// Chance (%) that a line in a car is a car line (otherwise a general one).
pub const CAR_LINE_CHANCE: u32 = 55;
/// A booked woman greets Jason once when she is first this close (m).
pub const GREETING_DIST_M: f32 = 10.0;
/// After a greeting the first chatter line waits at least this long.
const AFTER_GREETING_MS: u64 = 8_000;
/// Checks run this often; a blocked line is retried after `RETRY_MS`.
const POLL_MS: u64 = 500;
const RETRY_MS: u64 = 3_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    General,
    Car,
    PullOver,
}

impl Kind {
    /// Clip pools to try in order (a voice without the special pool still says something).
    pub const fn pools(self) -> &'static [Cat] {
        match self {
            Kind::General => &[Cat::ChatGeneral],
            Kind::Car => &[Cat::ChatCar, Cat::ChatGeneral],
            Kind::PullOver => &[Cat::ChatPullOver, Cat::ChatCar, Cat::ChatGeneral],
        }
    }
}

/// Pure: average pause between two lines for a frequency level; `None` = off.
pub const fn mean_gap_ms(level: u32) -> Option<u64> {
    match level {
        0 => None,
        1 => Some(150_000),
        2 => Some(80_000),
        3 => Some(45_000),
        _ => Some(25_000),
    }
}

/// Pure: pause before the next line, 60-140 % of the level's average (`roll` = any random number).
pub fn next_gap_ms(level: u32, roll: u32) -> Option<u64> {
    mean_gap_ms(level).map(|mean| mean * (60 + roll as u64 % 81) / 100)
}

/// Pure: pause before her first line after she starts following (12-30 s, never longer than a normal gap).
pub fn first_gap_ms(level: u32, roll: u32) -> Option<u64> {
    next_gap_ms(level, roll).map(|gap| (12_000 + roll as u64 % 18_001).min(gap))
}

/// Pure: what kind of line comes next. `roll` is 0..100; "pull over" only in a car and only when
/// the last one was at least `PULLOVER_GAP_MS` ago.
pub fn pick_kind(in_vehicle: bool, roll: u32, since_pullover_ms: u64) -> Kind {
    if !in_vehicle {
        Kind::General
    } else if roll < PULLOVER_CHANCE && since_pullover_ms >= PULLOVER_GAP_MS {
        Kind::PullOver
    } else if roll < CAR_LINE_CHANCE {
        Kind::Car
    } else {
        Kind::General
    }
}

static LAST_POLL_MS: AtomicU64 = AtomicU64::new(0);
/// `crate::now_ms()` of her next line (0 = nothing scheduled: nobody follows).
static NEXT_AT_MS: AtomicU64 = AtomicU64::new(0);
static LAST_PULLOVER_MS: AtomicU64 = AtomicU64::new(0);
static RNG: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

fn rand(now_ms: u64) -> u32 {
    let next = (RNG.load(Ordering::Relaxed) ^ now_ms).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    RNG.store(next, Ordering::Relaxed);
    (next >> 33) as u32
}

static GREETED: AtomicBool = AtomicBool::new(false);

/// Pure: greet now? Once per booking, only while she waits for or follows Jason, never while
/// something blocks talking (pause menu, phone, dialog), and only within `GREETING_DIST_M`.
pub fn greeting_due(greeted: bool, can_greet: bool, dist_m: Option<f32>, blocked: bool) -> bool {
    !greeted && can_greet && !blocked && dist_m.is_some_and(|d| d.is_finite() && d <= GREETING_DIST_M)
}

/// Frame thread, every frame while the game is in the foreground: the one-time greeting.
pub fn tick_greeting(now_ms: u64, scene_active: bool, paused: bool) {
    let Some((partner, can_greet)) = crate::bootycall::tracked_partner() else {
        // No booked woman in the world: the next one greets again.
        GREETED.store(false, Ordering::Relaxed);
        return;
    };
    if GREETED.load(Ordering::Relaxed) {
        return;
    }
    if scene_active {
        // A scene with her started before she could greet: no "there you are" afterwards.
        GREETED.store(true, Ordering::Relaxed);
        return;
    }
    let dist = match (crate::rva::local_player_ped().and_then(crate::rva::entity_world_pos), crate::rva::entity_world_pos(partner)) {
        (Some(p), Some(q)) if crate::rva::is_ped_live(partner) => Some(p.dist(q)),
        _ => None,
    };
    let blocked = paused || crate::rva::is_cellphone_active() || crate::native_ui::is_modal_open();
    if !greeting_due(false, can_greet, dist, blocked) {
        return;
    }
    GREETED.store(true, Ordering::Relaxed);
    let clip_ms = crate::voice_pack::play_greeting(partner, now_ms);
    if let Some(ms) = clip_ms {
        crate::face::start_talk(partner, now_ms, ms); // her mouth moves while she says it
    }
    if let Some(ms) = clip_ms {
        // Her first chatter line waits until the greeting is over.
        let due = NEXT_AT_MS.load(Ordering::Relaxed);
        let earliest = now_ms + ms + AFTER_GREETING_MS;
        if due != 0 && due < earliest {
            NEXT_AT_MS.store(earliest, Ordering::Relaxed);
        }
    }
    tracing::info!(
        "intimacy[companion]: greeting at {:.1} m ({})",
        dist.unwrap_or(0.0),
        if clip_ms.is_some() { "played" } else { "no greeting clip in her voice folder" }
    );
}

/// Frame thread, every frame while the game is in the foreground.
pub fn tick(now_ms: u64, scene_active: bool, paused: bool) {
    if now_ms.saturating_sub(LAST_POLL_MS.load(Ordering::Relaxed)) < POLL_MS {
        return;
    }
    LAST_POLL_MS.store(now_ms, Ordering::Relaxed);
    let level = crate::voice_pack::companion_level();
    let follower = if scene_active || level == 0 { None } else { crate::bootycall::following_companion() };
    let Some(partner) = follower else {
        // Nobody follows (or a scene runs): start over with a first-line pause afterwards.
        NEXT_AT_MS.store(0, Ordering::Relaxed);
        return;
    };
    let due = NEXT_AT_MS.load(Ordering::Relaxed);
    if due == 0 {
        if let Some(gap) = first_gap_ms(level, rand(now_ms)) {
            NEXT_AT_MS.store(now_ms + gap, Ordering::Relaxed);
        }
        return;
    }
    if paused || now_ms < due {
        return;
    }
    // Not while the phone or a dialog is open, while a clip still plays, or when she is far away.
    let blocked = crate::rva::is_cellphone_active() || crate::native_ui::is_modal_open() || crate::voice_pack::is_busy(now_ms);
    let player = crate::rva::local_player_ped();
    let near = match (player.and_then(crate::rva::entity_world_pos), crate::rva::entity_world_pos(partner)) {
        (Some(p), Some(q)) => crate::rva::is_ped_live(partner) && p.dist(q) <= NEAR_M,
        _ => false,
    };
    if blocked || !near {
        NEXT_AT_MS.store(now_ms + RETRY_MS, Ordering::Relaxed);
        return;
    }
    let in_vehicle = player.and_then(crate::rva::ped_current_vehicle).is_some();
    let since_pullover = now_ms.saturating_sub(LAST_PULLOVER_MS.load(Ordering::Relaxed));
    let kind = pick_kind(in_vehicle, rand(now_ms) % 100, since_pullover);
    let clip_ms = crate::voice_pack::play_chatter(kind.pools(), partner, now_ms);
    if let Some(ms) = clip_ms {
        crate::face::start_talk(partner, now_ms, ms); // her mouth moves while she says it
    }
    if kind == Kind::PullOver && clip_ms.is_some() {
        LAST_PULLOVER_MS.store(now_ms, Ordering::Relaxed);
    }
    let gap = next_gap_ms(level, rand(now_ms)).unwrap_or(80_000);
    NEXT_AT_MS.store(now_ms + clip_ms.unwrap_or(0) + gap, Ordering::Relaxed);
    tracing::info!(
        "intimacy[companion]: {kind:?} line ({}), next in {:.0} s (in_vehicle={in_vehicle}, level={level})",
        if clip_ms.is_some() { "played" } else { "no clip in her voice folder" },
        gap as f32 / 1000.0
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn she_greets_once_within_ten_metres() {
        assert!(greeting_due(false, true, Some(9.5), false));
        assert!(greeting_due(false, true, Some(GREETING_DIST_M), false));
        assert!(!greeting_due(false, true, Some(10.5), false), "still too far");
        assert!(!greeting_due(false, true, Some(180.0), false));
        assert!(!greeting_due(true, true, Some(2.0), false), "only once per booking");
        assert!(!greeting_due(false, false, Some(2.0), false), "not while she leaves or in a scene");
        assert!(!greeting_due(false, true, Some(2.0), true), "not in the pause menu / with the phone open");
        assert!(!greeting_due(false, true, None, false), "position unknown");
        assert!(!greeting_due(false, true, Some(f32::NAN), false));
    }

    #[test]
    fn frequency_levels_get_denser_and_zero_is_off() {
        assert_eq!(mean_gap_ms(0), None);
        assert_eq!(next_gap_ms(0, 5), None);
        assert_eq!(first_gap_ms(0, 5), None);
        let mut prev = u64::MAX;
        for level in 1..=4 {
            let mean = mean_gap_ms(level).unwrap();
            assert!(mean < prev, "level {level} talks more often");
            prev = mean;
            for roll in 0..500u32 {
                let gap = next_gap_ms(level, roll.wrapping_mul(2_654_435_761)).unwrap();
                assert!(gap >= mean * 60 / 100 && gap <= mean * 140 / 100, "level {level}: {gap}");
                let first = first_gap_ms(level, roll.wrapping_mul(40_503)).unwrap();
                assert!((12_000..=30_000).contains(&first), "first line after {first} ms");
            }
        }
        assert_eq!(mean_gap_ms(2), Some(80_000), "default: about every 80 s");
        assert_eq!(mean_gap_ms(9), mean_gap_ms(4));
        assert!(mean_gap_ms(4).unwrap() * 60 / 100 >= 15_000, "never back to back");
    }

    #[test]
    fn kinds_depend_on_vehicle_and_pull_over_is_rare() {
        for roll in 0..100 {
            assert_eq!(pick_kind(false, roll, u64::MAX), Kind::General, "on foot only general lines");
        }
        let count = |since: u64, kind: Kind| (0..100).filter(|&r| pick_kind(true, r, since) == kind).count() as u32;
        assert_eq!(count(PULLOVER_GAP_MS, Kind::PullOver), PULLOVER_CHANCE);
        assert_eq!(count(PULLOVER_GAP_MS, Kind::Car), CAR_LINE_CHANCE - PULLOVER_CHANCE);
        assert_eq!(count(PULLOVER_GAP_MS, Kind::General), 100 - CAR_LINE_CHANCE);
        // Right after a "pull over" line there is no second one; those rolls become car lines.
        assert_eq!(count(PULLOVER_GAP_MS - 1, Kind::PullOver), 0);
        assert_eq!(count(PULLOVER_GAP_MS - 1, Kind::Car), CAR_LINE_CHANCE);
        assert!(PULLOVER_CHANCE <= 15, "rare");
        // Every kind falls back to the general pool.
        for kind in [Kind::General, Kind::Car, Kind::PullOver] {
            assert_eq!(kind.pools().last(), Some(&Cat::ChatGeneral));
        }
        assert_eq!(Kind::PullOver.pools()[0], Cat::ChatPullOver);
        assert_eq!(Kind::Car.pools()[0], Cat::ChatCar);
    }
}
