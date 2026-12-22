//! Orgasm for VISF scenes (VISF Teleport Edition).
//!
//! Triggered by a key combo (controller default `LB + D-Pad Up`, keyboard `Alt+O`) once the current
//! position has played for `UNLOCK_AFTER_MS` (counted again after every scene start, position change
//! and orgasm). It then runs on its own on top of the current animation and ends by itself,
//! returning to the normal animation at the previous speed:
//!
//! 1. **Build** (0-4 s): playback speed ramps up towards ~1.6x-2.2x.
//! 2. **Peak**: eases into slow, deep motion while her orgasm clip peaks.
//! 3. **Afterglow** (4.5 s): very slow motion, soft sighs.
//! 4. **Return** (1.2 s): eases back to the speed the position had before.
//!
//! The total length follows her orgasm clip (`total_for_clip`). A position change ends it early.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub const BUILD_MS: u64 = 4_000;
pub const AFTERGLOW_MS: u64 = 4_500;
pub const RETURN_MS: u64 = 1_200;
pub const MIN_TOTAL_MS: u64 = 7_000;
/// From this total on, build-up and afterglow have their full length (`BUILD_MS`,
/// `AFTERGLOW_MS`); a shorter orgasm (a short orgasm clip) scales both down.
pub const FULL_PHASES_FROM_MS: u64 = 13_000;
/// Longest orgasm at all (a long orgasm whose clip runs over a minute).
pub const MAX_TOTAL_MS: u64 = 75_000;
/// Without a clip (native voices only).
pub const DEFAULT_TOTAL_MS: u64 = 15_000;
/// Long orgasm without a clip (native voices only).
pub const LONG_DEFAULT_TOTAL_MS: u64 = 30_000;
/// Share of a long orgasm that is build-up / afterglow: her long clips moan their way up for a
/// long time before she comes, and take their time afterwards.
pub const LONG_BUILD_SHARE: f32 = 0.40;
pub const LONG_AFTERGLOW_SHARE: f32 = 0.22;
/// A position must have played this long before an orgasm can be triggered.
pub const UNLOCK_AFTER_MS: u64 = 15_000;
/// Ease from build speed into peak speed (ms).
const PEAK_EASE_MS: f32 = 900.0;
const PEAK_SPEED: f32 = 0.55;
const AFTERGLOW_SPEED: f32 = 0.42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimaxPhase {
    Build,
    Peak,
    Afterglow,
    Return,
    Done,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The running (or last) orgasm is a long one.
static LONG: AtomicBool = AtomicBool::new(false);
static START_MS: AtomicU64 = AtomicU64::new(0);
static TOTAL_MS: AtomicU64 = AtomicU64::new(DEFAULT_TOTAL_MS);
static SAVED_SPEED_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0
/// `now_ms` when the current position started (scene start, position change, end of an orgasm).
static POSITION_START_MS: AtomicU64 = AtomicU64::new(0);

/// `None` = available now; `Some(s)` = whole seconds left until the position unlocks it.
pub fn seconds_until_available(position_elapsed_ms: u64) -> Option<u64> {
    (position_elapsed_ms < UNLOCK_AFTER_MS).then(|| (UNLOCK_AFTER_MS - position_elapsed_ms).div_ceil(1000))
}

/// Restarts the 15 s countdown (scene start, position change, end of an orgasm).
pub fn mark_position_start(now_ms: u64) {
    POSITION_START_MS.store(now_ms, Ordering::Relaxed);
}

/// Seconds until an orgasm can be triggered now (`None` = ready).
pub fn wait_seconds(now_ms: u64) -> Option<u64> {
    seconds_until_available(now_ms.saturating_sub(POSITION_START_MS.load(Ordering::Relaxed)))
}

/// Milliseconds until an orgasm can be triggered now (`None` = ready).
pub fn wait_ms(now_ms: u64) -> Option<u64> {
    let elapsed = now_ms.saturating_sub(POSITION_START_MS.load(Ordering::Relaxed));
    (elapsed < UNLOCK_AFTER_MS).then(|| UNLOCK_AFTER_MS - elapsed)
}

/// Total orgasm length for her orgasm clip (clip + ~3 s of afterglow), clamped to a sane window.
pub fn total_for_clip(clip_ms: Option<u64>) -> u64 {
    clip_ms.map_or(DEFAULT_TOTAL_MS, |c| c + 3_000).clamp(MIN_TOTAL_MS, MAX_TOTAL_MS)
}

/// Total length of a long orgasm for her long orgasm clip (clip + ~3 s of afterglow).
pub fn total_for_long_clip(clip_ms: Option<u64>) -> u64 {
    clip_ms.map_or(LONG_DEFAULT_TOTAL_MS, |c| c + 3_000).clamp(MIN_TOTAL_MS, MAX_TOTAL_MS)
}

fn share_of(total_ms: u64, share: f32) -> u64 {
    (total_ms.clamp(MIN_TOTAL_MS, MAX_TOTAL_MS) as f32 * share) as u64
}

/// Length of the build-up of an orgasm of `total_ms` (`long`: a long orgasm).
pub fn build_ms_of(total_ms: u64, long: bool) -> u64 {
    if long { share_of(total_ms, LONG_BUILD_SHARE) } else { build_ms(total_ms) }
}

/// Length of the afterglow of an orgasm of `total_ms` (`long`: a long orgasm).
pub fn afterglow_ms_of(total_ms: u64, long: bool) -> u64 {
    if long { share_of(total_ms, LONG_AFTERGLOW_SHARE) } else { afterglow_ms(total_ms) }
}

fn scaled_phase(full_ms: u64, total_ms: u64) -> u64 {
    let total = total_ms.clamp(MIN_TOTAL_MS, MAX_TOTAL_MS);
    if total >= FULL_PHASES_FROM_MS { full_ms } else { full_ms * total / FULL_PHASES_FROM_MS }
}

/// Length of the build-up of an orgasm of `total_ms`.
pub fn build_ms(total_ms: u64) -> u64 {
    scaled_phase(BUILD_MS, total_ms)
}

/// Length of the afterglow of an orgasm of `total_ms`.
pub fn afterglow_ms(total_ms: u64) -> u64 {
    scaled_phase(AFTERGLOW_MS, total_ms)
}


#[cfg(test)]
pub fn phase_at(elapsed_ms: u64, total_ms: u64) -> ClimaxPhase {
    phase_at_of(elapsed_ms, total_ms, false)
}

/// `phase_at` for a normal (`long = false`) or a long orgasm.
pub fn phase_at_of(elapsed_ms: u64, total_ms: u64, long: bool) -> ClimaxPhase {
    let total = total_ms.clamp(MIN_TOTAL_MS, MAX_TOTAL_MS);
    if elapsed_ms >= total {
        ClimaxPhase::Done
    } else if elapsed_ms >= total - RETURN_MS {
        ClimaxPhase::Return
    } else if elapsed_ms >= total - RETURN_MS - afterglow_ms_of(total, long) {
        ClimaxPhase::Afterglow
    } else if elapsed_ms >= build_ms_of(total, long) {
        ClimaxPhase::Peak
    } else {
        ClimaxPhase::Build
    }
}

/// Top speed reached at the end of the build-up for a position playing at `base`.
pub fn build_top_speed(base: f32) -> f32 {
    (base.clamp(0.4, 2.5) * 1.6).clamp(1.6, 2.2)
}

fn smooth(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Effective playback speed `elapsed_ms` into an orgasm of length `total_ms` for a position whose
/// normal speed is `base`. Continuous everywhere (no visible jumps).
#[cfg(test)]
pub fn speed_at(elapsed_ms: u64, base: f32, total_ms: u64) -> f32 {
    speed_at_of(elapsed_ms, base, total_ms, false)
}

/// `speed_at` for a normal (`long = false`) or a long orgasm: the same curve over the long
/// orgasm's own phases (a slow, long rise to the top speed, a long deep peak).
pub fn speed_at_of(elapsed_ms: u64, base: f32, total_ms: u64, long: bool) -> f32 {
    let base = base.clamp(0.4, 2.5);
    let total = total_ms.clamp(MIN_TOTAL_MS, MAX_TOTAL_MS);
    let top = build_top_speed(base);
    let build = build_ms_of(total, long);
    let afterglow_start = total - RETURN_MS - afterglow_ms_of(total, long);
    match phase_at_of(elapsed_ms, total, long) {
        ClimaxPhase::Build => base + (top - base) * smooth(elapsed_ms as f32 / build as f32),
        ClimaxPhase::Peak => top + (PEAK_SPEED - top) * smooth((elapsed_ms - build) as f32 / PEAK_EASE_MS),
        ClimaxPhase::Afterglow => {
            // Peak may be shorter than its ease on short totals: start from wherever the peak ended.
            let from = top + (PEAK_SPEED - top) * smooth((afterglow_start - build) as f32 / PEAK_EASE_MS);
            from + (AFTERGLOW_SPEED - from) * smooth((elapsed_ms - afterglow_start) as f32 / 1_500.0)
        }
        ClimaxPhase::Return => {
            let start = total - RETURN_MS;
            AFTERGLOW_SPEED + (base - AFTERGLOW_SPEED) * smooth((elapsed_ms - start) as f32 / RETURN_MS as f32)
        }
        ClimaxPhase::Done => base,
    }
}

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

pub fn elapsed(now_ms: u64) -> u64 {
    now_ms.saturating_sub(START_MS.load(Ordering::Relaxed))
}

pub fn total_ms() -> u64 {
    TOTAL_MS.load(Ordering::Relaxed)
}

/// Speed of the position before the orgasm started.
pub fn saved_speed() -> f32 {
    f32::from_bits(SAVED_SPEED_BITS.load(Ordering::Relaxed))
}

/// Current effective speed, or `None` when no orgasm is running.
pub fn effective_speed(now_ms: u64) -> Option<f32> {
    is_active().then(|| speed_at_of(elapsed(now_ms), saved_speed(), total_ms(), is_long()))
}

/// `true` once a running orgasm has played to its end (caller then calls `exit`).
pub fn is_finished(now_ms: u64) -> bool {
    is_active() && elapsed(now_ms) >= total_ms().clamp(MIN_TOTAL_MS, MAX_TOTAL_MS)
}

/// The running (or last) orgasm is a long one.
pub fn is_long() -> bool {
    LONG.load(Ordering::Relaxed)
}

/// Starts an orgasm (`long`: a long one) from a position playing at `cur_speed`.
pub fn enter(now_ms: u64, cur_speed: f32, total_ms: u64, long: bool) {
    LONG.store(long, Ordering::Relaxed);
    SAVED_SPEED_BITS.store(cur_speed.clamp(0.4, 2.5).to_bits(), Ordering::Relaxed);
    TOTAL_MS.store(total_ms.clamp(MIN_TOTAL_MS, MAX_TOTAL_MS), Ordering::Relaxed);
    START_MS.store(now_ms, Ordering::Relaxed);
    ACTIVE.store(true, Ordering::Release);
}

/// Ends the orgasm; returns the speed to restore (if one was running).
pub fn exit() -> Option<f32> {
    ACTIVE.swap(false, Ordering::AcqRel).then(saved_speed)
}

// ---------------------------------------------------------------------------
// "Her Auto Orgasm" (VISF+ 2.6.0): the woman of the scene comes by herself now and then
// ---------------------------------------------------------------------------

/// Mod Settings "Her Auto Orgasm": off, or about every 1 / 2 / 5 / 8 minutes.
pub const AUTO_LABELS: [&str; 5] = ["Off", "About every 1 min", "About every 2 min", "About every 5 min", "About every 8 min"];
pub const AUTO_MINUTES: [u64; 5] = [0, 1, 2, 5, 8];
pub const AUTO_DEFAULT: u32 = 0;
/// One in so many automatic orgasms is a long one (`roll % 100 < AUTO_LONG_PCT`).
pub const AUTO_LONG_PCT: u64 = 40;
static AUTO_SETTING: AtomicU32 = AtomicU32::new(AUTO_DEFAULT);
/// When the next one is due (ms of `now_ms`; 0 = not planned), the last frame seen (to hold the
/// time while the game is paused) and the dice.
static AUTO_NEXT_MS: AtomicU64 = AtomicU64::new(0);
static AUTO_LAST_MS: AtomicU64 = AtomicU64::new(0);
static AUTO_RNG: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

pub fn auto_setting() -> u32 {
    AUTO_SETTING.load(Ordering::Relaxed).min(AUTO_LABELS.len() as u32 - 1)
}
pub fn auto_choice_values() -> Vec<String> {
    AUTO_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn auto_choice_get() -> usize {
    auto_setting() as usize
}
pub fn auto_choice_set(i: usize) {
    AUTO_SETTING.store(i.min(AUTO_LABELS.len() - 1) as u32, Ordering::Relaxed);
    // The new interval counts from now.
    auto_plan(crate::now_ms());
    crate::voice_pack::save_settings();
}

/// Pure: `her_orgasms` (0..4) from `intimacy-voices.ini`.
pub fn parse_auto(text: &str) -> Option<u32> {
    text.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            return None;
        }
        let (k, v) = line.split_once('=')?;
        if !k.trim().eq_ignore_ascii_case("her_orgasms") {
            return None;
        }
        v.trim().parse::<u32>().ok().map(|n| n.min(AUTO_LABELS.len() as u32 - 1))
    })
}

/// Reads the setting from the text of `intimacy-voices.ini` (a missing line keeps the default).
pub fn load_auto(text: &str) {
    if let Some(v) = parse_auto(text) {
        AUTO_SETTING.store(v, Ordering::Relaxed);
    }
}

/// Pure: the time until the next automatic orgasm for a setting: 60 % to 140 % of its minutes,
/// so it never comes like clockwork. `None` = off.
pub fn auto_delay_ms(setting: u32, roll: u64) -> Option<u64> {
    let minutes = *AUTO_MINUTES.get(setting as usize)?;
    if minutes == 0 {
        return None;
    }
    let base = minutes * 60_000;
    Some(base * 6 / 10 + (roll % 1_001) * (base * 8 / 10) / 1_000)
}

/// Pure: is an automatic orgasm with this roll a long one?
pub fn auto_is_long(roll: u64) -> bool {
    (roll >> 20) % 100 < AUTO_LONG_PCT
}

fn auto_roll() -> u64 {
    let mut x = AUTO_RNG.load(Ordering::Relaxed) ^ crate::now_ms().rotate_left(29);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    AUTO_RNG.store(x, Ordering::Relaxed);
    x
}

/// Plans the next automatic orgasm from `now_ms` (scene start, any orgasm, a new setting).
pub fn auto_plan(now_ms: u64) {
    let next = auto_delay_ms(auto_setting(), auto_roll()).map_or(0, |d| now_ms + d);
    AUTO_NEXT_MS.store(next, Ordering::Relaxed);
    AUTO_LAST_MS.store(now_ms, Ordering::Relaxed);
}

/// The scene ended: nothing planned.
pub fn auto_clear() {
    AUTO_NEXT_MS.store(0, Ordering::Relaxed);
    AUTO_LAST_MS.store(0, Ordering::Relaxed);
}

/// More than this between two frames of a scene: the game was paused (the pause menu stops the
/// scene's input frames altogether), and that time does not count.
pub const AUTO_GAP_MS: u64 = 500;

/// Pure: one frame of the plan. `(next, last)` -> `(fire, next, last)`: a pause (said, or a gap
/// of more than `AUTO_GAP_MS` since the last frame) moves the time on, while she comes or her
/// position is not 15 s old yet it waits, and when it is due it fires once.
pub fn auto_step(next: u64, last: u64, now_ms: u64, paused: bool, busy: bool) -> (bool, u64, u64) {
    if next == 0 {
        return (false, 0, now_ms);
    }
    let dt = now_ms.saturating_sub(if last == 0 { now_ms } else { last });
    if paused || dt > AUTO_GAP_MS {
        return (false, next + dt, now_ms);
    }
    (!busy && now_ms >= next, next, now_ms)
}

/// Every frame of a scene: `Some(long)` when her automatic orgasm is due now. The caller starts
/// it (as the orgasm keys do) and then calls `auto_plan`.
pub fn auto_due(now_ms: u64, paused: bool) -> Option<bool> {
    if auto_setting() == 0 {
        AUTO_NEXT_MS.store(0, Ordering::Relaxed);
        return None;
    }
    let next = AUTO_NEXT_MS.load(Ordering::Relaxed);
    if next == 0 {
        auto_plan(now_ms);
        return None;
    }
    let busy = is_active() || wait_ms(now_ms).is_some();
    let (fire, next, last) = auto_step(next, AUTO_LAST_MS.load(Ordering::Relaxed), now_ms, paused, busy);
    AUTO_NEXT_MS.store(next, Ordering::Relaxed);
    AUTO_LAST_MS.store(last, Ordering::Relaxed);
    fire.then(|| auto_is_long(auto_roll()))
}

#[cfg(test)]
mod auto_tests {
    use super::*;

    #[test]
    fn her_automatic_orgasm_comes_about_as_often_as_set() {
        assert_eq!(AUTO_LABELS[AUTO_DEFAULT as usize], "Off");
        assert_eq!(AUTO_MINUTES, [0, 1, 2, 5, 8]);
        // Off: never.
        assert_eq!(auto_delay_ms(0, 12_345), None);
        assert_eq!(auto_delay_ms(9, 12_345), None, "a setting that does not exist");
        // Each setting: 60 % to 140 % of its minutes, the whole range used.
        for (setting, &minutes) in AUTO_MINUTES.iter().enumerate().skip(1) {
            let base = minutes * 60_000;
            for roll in [0u64, 1, 500, 999, 1_000, 1_001, u64::MAX] {
                let d = auto_delay_ms(setting as u32, roll).unwrap();
                assert!((base * 6 / 10..=base * 14 / 10).contains(&d), "{minutes} min: {d} ms");
            }
            assert_eq!(auto_delay_ms(setting as u32, 0), Some(base * 6 / 10));
            assert_eq!(auto_delay_ms(setting as u32, 1_000), Some(base * 14 / 10));
        }
        assert_eq!(auto_delay_ms(1, 500), Some(60_000), "1 min on average");
        // About 40 % are long ones.
        let long = (0..10_000u64).filter(|i| auto_is_long(i.wrapping_mul(0x9E37_79B9_7F4A_7C15))).count();
        assert!((3_500..=4_500).contains(&long), "{long} of 10000");
        // The settings file.
        assert_eq!(parse_auto("volume = 80\r\nher_orgasms = 3\r\n"), Some(3));
        assert_eq!(parse_auto("Her_Orgasms=9"), Some(4));
        assert_eq!(parse_auto("; her_orgasms = 2"), None);
        assert_eq!(parse_auto("her_orgasms = often"), None);
        assert_eq!(parse_auto("volume = 80"), None);
    }

    #[test]
    fn a_planned_orgasm_waits_for_pauses_and_for_a_free_moment() {
        // Not planned: nothing.
        assert_eq!(auto_step(0, 0, 5_000, false, false), (false, 0, 5_000));
        // Before it is due: nothing; due: it fires.
        assert_eq!(auto_step(10_000, 8_984, 9_000, false, false), (false, 10_000, 9_000));
        assert_eq!(auto_step(10_000, 9_984, 10_000, false, false), (true, 10_000, 10_000));
        // Due while she comes already or her position is young: it waits and fires afterwards.
        assert_eq!(auto_step(10_000, 11_984, 12_000, false, true), (false, 10_000, 12_000));
        assert_eq!(auto_step(10_000, 12_000, 12_016, false, false), (true, 10_000, 12_016));
        // A pause moves it on by the paused time: said, or a gap without frames (pause menu).
        assert_eq!(auto_step(10_000, 7_984, 8_000, true, false), (false, 10_016, 8_000));
        assert_eq!(auto_step(10_000, 5_000, 8_000, false, false), (false, 13_000, 8_000));
        let (fire, next, _) = auto_step(13_000, 12_983, 12_999, false, false);
        assert!(!fire && next == 13_000);
        // Frames of normal games (60 down to 3 per second) count.
        assert_eq!(auto_step(10_000, 9_700, 10_000, false, false), (true, 10_000, 10_000));
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn unlock_after_15_seconds_in_a_position() {
        assert_eq!(seconds_until_available(0), Some(15));
        assert_eq!(seconds_until_available(14_001), Some(1));
        assert_eq!(seconds_until_available(14_999), Some(1));
        assert_eq!(seconds_until_available(15_000), None);
        assert_eq!(seconds_until_available(60_000), None);
    }

    #[test]
    fn total_follows_clip_length() {
        assert_eq!(total_for_clip(None), DEFAULT_TOTAL_MS);
        assert_eq!(total_for_clip(Some(12_000)), 15_000);
        assert_eq!(total_for_clip(Some(2_000)), MIN_TOTAL_MS);
        // Short orgasm clips (4 - 8 s) get a short orgasm, not 13 s with a long silence.
        assert_eq!(total_for_clip(Some(4_000)), 7_000);
        assert_eq!(total_for_clip(Some(4_800)), 7_800);
        assert_eq!(total_for_clip(Some(8_000)), 11_000);
        assert_eq!(total_for_clip(Some(60_000)), 63_000);
        assert_eq!(total_for_clip(Some(90_000)), MAX_TOTAL_MS);
    }

    #[test]
    fn long_orgasm_follows_its_long_clip_with_long_phases() {
        assert_eq!(total_for_long_clip(None), LONG_DEFAULT_TOTAL_MS);
        assert_eq!(total_for_long_clip(Some(27_400)), 30_400);
        assert_eq!(total_for_long_clip(Some(39_000)), 42_000);
        assert_eq!(total_for_long_clip(Some(120_000)), MAX_TOTAL_MS);
        for total in [MIN_TOTAL_MS, 15_000, 30_400, 42_000, MAX_TOTAL_MS] {
            let (b, a) = (build_ms_of(total, true), afterglow_ms_of(total, true));
            // 40 % build-up, 22 % afterglow, the rest (minus the return) is the peak.
            assert!((b as f32 - total as f32 * 0.40).abs() <= 1.0 && (a as f32 - total as f32 * 0.22).abs() <= 1.0, "total {total}");
            let afterglow_start = total - RETURN_MS - a;
            assert!(afterglow_start >= b + 1_000, "total {total}: at least 1 s of peak");
            assert_eq!(phase_at_of(0, total, true), ClimaxPhase::Build);
            assert_eq!(phase_at_of(b - 1, total, true), ClimaxPhase::Build);
            assert_eq!(phase_at_of(b, total, true), ClimaxPhase::Peak);
            assert_eq!(phase_at_of(afterglow_start, total, true), ClimaxPhase::Afterglow);
            assert_eq!(phase_at_of(total - RETURN_MS, total, true), ClimaxPhase::Return);
            assert_eq!(phase_at_of(total, total, true), ClimaxPhase::Done);
            // The same smooth speed curve, from the position's speed and back to it.
            for base in [0.4f32, 1.0, 2.5] {
                assert!((speed_at_of(0, base, total, true) - base).abs() < 1e-4);
                assert!((speed_at_of(b - 1, base, total, true) - build_top_speed(base)).abs() < 0.01);
                assert_eq!(speed_at_of(total, base, total, true), base);
                let mut prev = speed_at_of(0, base, total, true);
                let mut t = 0;
                while t <= total {
                    t += 16;
                    let s = speed_at_of(t, base, total, true);
                    assert!((s - prev).abs() < 0.06, "jump at {t} ms (total {total}, base {base}): {prev} -> {s}");
                    assert!((0.4..=2.5).contains(&s));
                    prev = s;
                }
            }
        }
        // A normal orgasm of the same length keeps its short build-up.
        assert_eq!(build_ms_of(30_400, false), BUILD_MS);
        assert_eq!(phase_at_of(5_000, 30_400, false), ClimaxPhase::Peak);
        assert_eq!(phase_at_of(5_000, 30_400, true), ClimaxPhase::Build);
    }

    #[test]
    fn phases_follow_timeline() {
        let t = 15_000;
        assert_eq!(phase_at(0, t), ClimaxPhase::Build);
        assert_eq!(phase_at(BUILD_MS, t), ClimaxPhase::Peak);
        assert_eq!(phase_at(t - RETURN_MS - AFTERGLOW_MS, t), ClimaxPhase::Afterglow);
        assert_eq!(phase_at(t - RETURN_MS, t), ClimaxPhase::Return);
        assert_eq!(phase_at(t, t), ClimaxPhase::Done);
    }

    #[test]
    fn short_orgasms_scale_build_up_and_afterglow() {
        // From 13 s on: the full phases, exactly as before.
        for t in [FULL_PHASES_FROM_MS, 15_000, MAX_TOTAL_MS, 90_000] {
            assert_eq!((build_ms(t), afterglow_ms(t)), (BUILD_MS, AFTERGLOW_MS));
        }
        // Shorter: both shrink with the total, every phase still exists and they stay in order.
        for t in [MIN_TOTAL_MS, 7_800, 9_000, 11_000, 12_999, 1_000] {
            let total = t.clamp(MIN_TOTAL_MS, MAX_TOTAL_MS);
            let (b, a) = (build_ms(t), afterglow_ms(t));
            assert!(b < BUILD_MS && a < AFTERGLOW_MS && b >= 2_000 && a >= 2_000, "total {t}: build {b}, afterglow {a}");
            let afterglow_start = total - RETURN_MS - a;
            assert!(afterglow_start >= b + 1_000, "total {t}: at least 1 s of peak");
            assert_eq!(phase_at(0, t), ClimaxPhase::Build);
            assert_eq!(phase_at(b - 1, t), ClimaxPhase::Build);
            assert_eq!(phase_at(b, t), ClimaxPhase::Peak);
            assert_eq!(phase_at(afterglow_start, t), ClimaxPhase::Afterglow);
            assert_eq!(phase_at(total - RETURN_MS, t), ClimaxPhase::Return);
            assert_eq!(phase_at(total, t), ClimaxPhase::Done);
        }
    }

    #[test]
    fn speed_curve_is_continuous_and_returns_to_base() {
        for total in [MIN_TOTAL_MS, 7_800, 9_000, 11_000, 12_999, FULL_PHASES_FROM_MS, 15_000, 21_000, MAX_TOTAL_MS] {
            for base in [0.4f32, 0.8, 1.0, 1.4, 2.5] {
                assert!((speed_at(0, base, total) - base).abs() < 1e-4, "starts at position speed");
                assert!((speed_at(build_ms(total) - 1, base, total) - build_top_speed(base)).abs() < 0.01);
                assert!((speed_at(total - 1, base, total) - base).abs() < 0.01, "ends at position speed");
                assert_eq!(speed_at(total, base, total), base);
                let mut prev = speed_at(0, base, total);
                let mut t = 0;
                while t <= total {
                    t += 16;
                    let s = speed_at(t, base, total);
                    assert!((s - prev).abs() < 0.06, "jump at {t}ms (total {total}, base {base}): {prev} -> {s}");
                    assert!((0.4..=2.5).contains(&s));
                    prev = s;
                }
            }
        }
    }

    #[test]
    fn enter_finish_exit() {
        enter(1_000, 1.3, 15_000, false);
        assert!(is_active());
        assert!(!is_finished(1_000 + 14_999));
        assert!(is_finished(1_000 + 15_000));
        assert_eq!(exit(), Some(1.3));
        assert!(!is_active());
        assert!(!is_finished(100_000));
        assert_eq!(exit(), None);
        assert_eq!(effective_speed(5_000), None);
    }
}
