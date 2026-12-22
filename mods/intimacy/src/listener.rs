//! Distance-based volume (VISF Teleport Edition).
//!
//! The built-in voices and the scene loops are played by the mod itself, not by the game's 3D
//! audio, so on their own they would be equally loud wherever she is. Here her distance to the
//! camera sets a volume factor for all of them: full volume up to `REF_DIST_M` (2 m), then halved
//! with every doubling of the distance (4 m = 50 %, 8 m = 25 %), never below `MIN_GAIN`.
//!
//! `update` runs once per frame with her position (the scene partner, or the booked partner who
//! follows Jason) and the camera position of the last frame. Voice clips take the factor when
//! they start; the loops follow it continuously. Mod menu: "Distance Volume".

use crate::math::Vec3;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Up to this distance (m) everything plays at full volume: the scene camera close to the pair.
/// At twice the distance (4 m) the level is half.
pub const REF_DIST_M: f32 = 2.0;
/// Quietest factor (far away she is faint, never silent).
pub const MIN_GAIN: f32 = 0.05;
/// A larger "distance" means a position was not valid: it is ignored.
const MAX_PLAUSIBLE_M: f32 = 150.0;

static ENABLED: AtomicBool = AtomicBool::new(true);
static GAIN_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0
/// Distance in metres as f32 bits; NaN = unknown.
static DIST_BITS: AtomicU32 = AtomicU32::new(0x7FC0_0000);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Pure: volume factor for a distance in metres.
pub fn gain_for_distance(d: f32) -> f32 {
    if !d.is_finite() || d <= REF_DIST_M { 1.0 } else { (REF_DIST_M / d).max(MIN_GAIN) }
}

/// Pure: her distance to the listener: the camera; if the camera position is missing or not
/// plausible, Jason himself; `None` if neither is known.
pub fn listening_distance(source: Vec3, cam: Option<Vec3>, player: Option<Vec3>) -> Option<f32> {
    let dist = |p: Vec3| Some(p.dist(source)).filter(|d| d.is_finite() && *d <= MAX_PLAUSIBLE_M);
    cam.and_then(dist).or_else(|| player.and_then(dist))
}

/// Pure: a voice volume (%) with the distance factor applied (at least 1 %).
pub fn apply_to_pct(volume_pct: u32, gain: f32) -> u32 {
    ((volume_pct.min(100) as f32 * gain.clamp(0.0, 1.0)).round() as u32).clamp(1, 100)
}

/// Once per frame: `source` is her position (`None` = nobody to hear), `cam` the camera position.
pub fn update(source: Option<Vec3>, cam: Option<Vec3>, player: Option<Vec3>) {
    let d = source.and_then(|s| listening_distance(s, cam, player));
    DIST_BITS.store(d.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
    GAIN_BITS.store(d.map_or(1.0, gain_for_distance).to_bits(), Ordering::Relaxed);
}

/// Volume factor for a sound of hers right now (1.0 with the switch off or an unknown distance).
pub fn gain() -> f32 {
    if enabled() { f32::from_bits(GAIN_BITS.load(Ordering::Relaxed)) } else { 1.0 }
}

/// Her distance to the camera in metres, if known.
pub fn distance_m() -> Option<f32> {
    Some(f32::from_bits(DIST_BITS.load(Ordering::Relaxed))).filter(|d| d.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_falls_with_distance_like_a_real_voice() {
        for d in [0.0, 0.5, 1.15, 2.0] {
            assert_eq!(gain_for_distance(d), 1.0, "{d} m is close");
        }
        assert!((gain_for_distance(4.0) - 0.5).abs() < 1e-6, "4 m: half the level");
        assert!((gain_for_distance(4.5) - 0.444).abs() < 1e-3);
        assert!((gain_for_distance(8.0) - 0.25).abs() < 1e-6, "double the distance, half the level");
        assert_eq!(gain_for_distance(500.0), MIN_GAIN, "far away: faint, not silent");
        assert_eq!(gain_for_distance(f32::NAN), 1.0);
        let mut prev = 1.0;
        for step in 0..400 {
            let g = gain_for_distance(step as f32 * 0.25);
            assert!(g <= prev && (MIN_GAIN..=1.0).contains(&g), "never louder further away");
            prev = g;
        }
    }

    #[test]
    fn the_camera_is_the_listener_with_jason_as_fallback() {
        let her = Vec3::new(10.0, 0.0, 0.0);
        let cam = Vec3::new(10.0, 6.0, 0.0);
        let jason = Vec3::new(11.0, 0.0, 0.0);
        assert_eq!(listening_distance(her, Some(cam), Some(jason)), Some(6.0));
        assert_eq!(listening_distance(her, None, Some(jason)), Some(1.0));
        assert_eq!(listening_distance(her, None, None), None);
        // A camera position that cannot be right (garbage read) is ignored.
        let bogus = Vec3::new(90_000.0, 0.0, 0.0);
        assert_eq!(listening_distance(her, Some(bogus), Some(jason)), Some(1.0));
        assert_eq!(listening_distance(her, Some(Vec3::new(f32::NAN, 0.0, 0.0)), None), None);
    }

    #[test]
    fn voice_volume_takes_the_factor() {
        assert_eq!(apply_to_pct(80, 1.0), 80);
        assert_eq!(apply_to_pct(80, 0.5), 40);
        assert_eq!(apply_to_pct(50, MIN_GAIN), 3);
        assert_eq!(apply_to_pct(80, gain_for_distance(4.0)), 40);
        assert_eq!(apply_to_pct(30, 0.0), 1, "never rounds down to silence");
        assert_eq!(apply_to_pct(250, 2.0), 100);
    }
}
