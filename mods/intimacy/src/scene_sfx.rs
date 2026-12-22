//! Scene sound loops (VISF Teleport Edition): a looping sound under the running position.
//!
//!   oral positions                      -> wet mouth sounds   `sounds\oral\veryslow|slow|normal|fast\*.wav`
//!   sex positions (missionary, doggy,
//!   cowgirl, reverse cowgirl, ...)      -> skin clapping      `sounds\clap\veryslow|slow|normal|fast\*.wav`
//!   kissing / foreplay, an orgasm       -> nothing
//!
//! The tempo folder follows the animation speed (`tempo_for`). Every file in a tempo folder is one
//! variation; a random one is picked whenever the loop (re)starts. Files are plain WAV (16-bit PCM
//! or mu-law, any rate, mono or stereo) and must loop cleanly; the folder sits next to `voices`
//! and is read when a loop starts, so files can be replaced without a new DLL.
//!
//! Her voice has an output of its own (`voice_pack`), so the loops have theirs: a small streaming
//! mixer (`audio_out`, 22.05 kHz mono, 16 bit). It fades in, fades out and fades between two
//! loops in software, so nothing ever cuts or clicks; files are read on a thread of their own, so
//! that a slow disk never holds the sound up (VISF+ 3.2.3). The device
//! is only open while a loop is audible. If the scene stops telling it what to play (pause menu,
//! scene end, a crash of the scene code) it fades out by itself.
//!
//! The loops belong to no voice: one `sounds` folder serves every voice pack. Each kind has its
//! own mod-menu switch ("Oral Sounds", "Clapping Sounds"); "Scene Sound Volume" sets their level
//! (independent of "Voice Volume"), and like the voices they get quieter with her distance to
//! the camera (`listener`).

use crate::audio::VocalMood;
use crate::audio_out::{Fade, Feed, Limiter, Output, boost_thread, smooth_seam};
use crate::voice_pack::{WAVE_FORMAT_MULAW, WAVE_FORMAT_PCM, parse_wav, ulaw_decode};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

// ============================================================================
// What to play
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Oral,
    Clap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tempo {
    /// For animations slowed down (0.6x and below; "(Slow)" positions from 0.8x).
    VerySlow,
    Slow,
    Normal,
    Fast,
    /// For animations sped up a lot (2.0x and above; "(Slow)" positions never reach it by speed).
    VeryFast,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Oral, Kind::Clap];

    pub const fn dir(self) -> &'static str {
        match self {
            Kind::Oral => "oral",
            Kind::Clap => "clap",
        }
    }

    /// Name in the status panel.
    pub const fn label(self) -> &'static str {
        match self {
            Kind::Oral => "Mouth sounds",
            Kind::Clap => "Clapping",
        }
    }
}

impl Tempo {
    pub const ALL: [Tempo; 5] = [Tempo::VerySlow, Tempo::Slow, Tempo::Normal, Tempo::Fast, Tempo::VeryFast];

    pub const fn dir(self) -> &'static str {
        match self {
            Tempo::VerySlow => "veryslow",
            Tempo::Slow => "slow",
            Tempo::Normal => "normal",
            Tempo::Fast => "fast",
            Tempo::VeryFast => "veryfast",
        }
    }

    /// Folders to try for this tempo: its own first, then the nearest ones.
    pub const fn fallbacks(self) -> [Tempo; 5] {
        match self {
            Tempo::VerySlow => [Tempo::VerySlow, Tempo::Slow, Tempo::Normal, Tempo::Fast, Tempo::VeryFast],
            Tempo::Slow => [Tempo::Slow, Tempo::VerySlow, Tempo::Normal, Tempo::Fast, Tempo::VeryFast],
            Tempo::Normal => [Tempo::Normal, Tempo::Slow, Tempo::Fast, Tempo::VerySlow, Tempo::VeryFast],
            Tempo::Fast => [Tempo::Fast, Tempo::VeryFast, Tempo::Normal, Tempo::Slow, Tempo::VerySlow],
            Tempo::VeryFast => [Tempo::VeryFast, Tempo::Fast, Tempo::Normal, Tempo::Slow, Tempo::VerySlow],
        }
    }

    /// Pure: this tempo moved by `steps` folders (the sound-tempo keys), staying inside the range.
    pub fn shifted(self, steps: i32) -> Tempo {
        Tempo::ALL[(self as i32 + steps).clamp(0, Tempo::ALL.len() as i32 - 1) as usize]
    }
}

/// Pure: the loop kind of a position (`None` for kissing / foreplay).
pub const fn kind_for(mood: VocalMood) -> Option<Kind> {
    match mood {
        VocalMood::Oral => Some(Kind::Oral),
        VocalMood::SlowSex | VocalMood::FastSex => Some(Kind::Clap),
        VocalMood::ForeplayKiss => None,
    }
}

/// Pure: tempo for a position playing at `speed` (0.4 .. 2.5, 1.0 = as authored). The "(Slow)"
/// positions move at about 70 % of the pace of the fast ones at the same speed setting.
pub fn tempo_for(mood: VocalMood, speed: f32) -> Tempo {
    let pace = speed.clamp(0.4, 2.5) * if matches!(mood, VocalMood::SlowSex) { 0.7 } else { 1.0 };
    if pace < 0.65 {
        Tempo::VerySlow
    } else if pace < 0.85 {
        Tempo::Slow
    } else if pace < 1.35 {
        Tempo::Normal
    } else if pace < 1.95 {
        Tempo::Fast
    } else {
        Tempo::VeryFast
    }
}

/// Pure: what should loop right now. Nothing during an orgasm (only her orgasm clip is heard
/// then), nothing for a kind whose switch is off.
pub fn wanted(mood: Option<VocalMood>, speed: f32, orgasm: bool, oral_on: bool, clap_on: bool) -> Option<(Kind, Tempo)> {
    let mood = mood?;
    if orgasm {
        return None;
    }
    let kind = kind_for(mood)?;
    let on = match kind {
        Kind::Oral => oral_on,
        Kind::Clap => clap_on,
    };
    on.then(|| (kind, tempo_for(mood, speed)))
}

const fn encode(t: Option<(Kind, Tempo)>) -> u32 {
    match t {
        None => 0,
        Some((k, t)) => 1 + (k as u32) * 5 + t as u32,
    }
}

const fn decode(v: u32) -> Option<(Kind, Tempo)> {
    let v = v & 0xFF;
    if v == 0 || v > 10 {
        return None;
    }
    let (k, t) = ((v - 1) / 5, (v - 1) % 5);
    Some((Kind::ALL[k as usize], Tempo::ALL[t as usize]))
}

/// Pure: the target code the loop thread watches: the loop (low byte) plus the sound-tempo offset
/// (next byte). A change of either makes the loop thread pick a file again.
const fn target_code(t: Option<(Kind, Tempo)>, offset: i32) -> u32 {
    let base = encode(t);
    if base == 0 { 0 } else { base | (((offset + 16) as u32 & 0xFF) << 8) }
}

// ============================================================================
// Switches & scene interface
// ============================================================================

static ORAL_ON: AtomicBool = AtomicBool::new(true);
static CLAP_ON: AtomicBool = AtomicBool::new(true);
/// Mood of the running position + 1 (0 = no scene).
static MOOD: AtomicU32 = AtomicU32::new(0);
/// `encode()` of the loop the scene wants.
static TARGET: AtomicU32 = AtomicU32::new(0);
/// Mixer clock (ms) of the scene's last `tick`.
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
static THREAD_STARTED: AtomicBool = AtomicBool::new(false);
static LOGGED_TARGET: AtomicU32 = AtomicU32::new(0);

/// Without a `tick` for this long the loop fades out (pause menu, scene gone).
const STALE_MS: u64 = 700;

/// Selectable loop volumes (%), independent of the voice volume.
pub const VOLUME_STEPS: [u32; 8] = [10, 20, 30, 40, 50, 65, 80, 100];
static VOLUME_PCT: AtomicU32 = AtomicU32::new(40);
/// The loop file playing now, relative to the `sounds` folder ("" = none).
static NOW_FILE: Mutex<String> = Mutex::new(String::new());

pub fn volume_pct() -> u32 {
    VOLUME_PCT.load(Ordering::Relaxed)
}
/// From `intimacy-voices.ini` (`sound_volume`).
pub fn set_volume_pct(pct: u32) {
    VOLUME_PCT.store(pct.min(100), Ordering::Relaxed);
}
pub fn volume_choice_values() -> Vec<String> {
    let cur = volume_pct();
    let mut v: Vec<String> = VOLUME_STEPS.iter().map(|s| format!("{s}%")).collect();
    if !VOLUME_STEPS.contains(&cur) {
        v.push(format!("Custom ({cur}%)"));
    }
    v
}
pub fn volume_choice_get() -> usize {
    let cur = volume_pct();
    VOLUME_STEPS.iter().position(|&s| s == cur).unwrap_or(VOLUME_STEPS.len())
}
pub fn volume_choice_set(i: usize) {
    if let Some(&v) = VOLUME_STEPS.get(i) {
        VOLUME_PCT.store(v, Ordering::Relaxed);
        crate::voice_pack::save_settings();
    }
}

/// The loop file playing now, e.g. `clap\fast\02.wav` ("" = none).
pub fn now_file() -> String {
    NOW_FILE.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Pure: one status line for the running position: what loops, or why nothing does.
pub fn describe(mood: Option<VocalMood>, target: Option<(Kind, Tempo)>, orgasm: bool, oral_on: bool, clap_on: bool) -> String {
    let Some(mood) = mood else { return String::new() };
    if let Some((kind, tempo)) = target {
        return format!("{}, {}", kind.label(), tempo.dir());
    }
    match kind_for(mood) {
        None => "none (foreplay)".to_owned(),
        Some(_) if orgasm => "paused (orgasm)".to_owned(),
        Some(Kind::Oral) if !oral_on => "off".to_owned(),
        Some(Kind::Clap) if !clap_on => "off".to_owned(),
        Some(_) => "...".to_owned(),
    }
}

/// `describe` for the scene as it is now; a tempo moved with the sound-tempo keys shows its
/// offset, e.g. "Clapping, fast (+1)".
pub fn describe_now(orgasm: bool) -> String {
    let target = decode(TARGET.load(Ordering::Relaxed));
    let mood = mood_from(MOOD.load(Ordering::Relaxed));
    if muted() && !orgasm && mood.and_then(kind_for).is_some() {
        return "off for this position".to_owned();
    }
    let mut s = describe(mood, target, orgasm, oral_enabled(), clap_enabled());
    let offset = tempo_offset();
    if target.is_some() && offset != 0 {
        s.push_str(&format!(" ({offset:+})"));
    }
    s
}

/// Folders the sound-tempo keys moved the loop away from the tempo of the animation speed
/// (0 at every scene start). It never points past veryslow / veryfast.
static TEMPO_OFFSET: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// Tempo folder the animation speed alone asks for (index into `Tempo::ALL`), as of the last tick.
static BASE_TEMPO: AtomicU32 = AtomicU32::new(Tempo::Normal as u32);

pub fn tempo_offset() -> i32 {
    TEMPO_OFFSET.load(Ordering::Relaxed)
}

/// Pure: the offset after a sound-tempo key press (`delta` = +1 / -1; 0 = just tidy up) when the
/// animation speed asks for `base`. The keys walk through the five folders veryslow .. veryfast
/// and stop there: a press at the last folder changes nothing, there are no steps beyond it.
pub fn stepped_offset(base: Tempo, offset: i32, delta: i32) -> i32 {
    let last = Tempo::ALL.len() as i32 - 1;
    let folder = (base as i32 + offset).clamp(0, last);
    (folder + delta).clamp(0, last) - base as i32
}

/// The loop was switched off with the "slower" key below veryslow. It stays off for the running
/// position only: the next position and the next scene play their loop again.
static MUTED: AtomicBool = AtomicBool::new(false);

pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

/// Pure: a sound-tempo key press (`delta` = +1 faster / -1 slower) -> `(new offset, muted)`.
/// "Slower" at veryslow switches the loop off; while it is off, "faster" switches it on again
/// (at veryslow) and "slower" does nothing. Everywhere else the keys walk through the folders.
pub fn tempo_step(base: Tempo, offset: i32, muted: bool, delta: i32) -> (i32, bool) {
    let offset = stepped_offset(base, offset, 0);
    if muted {
        return (offset, delta <= 0);
    }
    if delta < 0 && base.shifted(offset) == Tempo::VerySlow {
        return (offset, true);
    }
    (stepped_offset(base, offset, delta), false)
}

/// Sound-tempo keys: one folder faster (`+1`) or slower (`-1`) while the animation speed stays;
/// below veryslow the loop goes off for the running position. Returns the new offset, the folder
/// and whether the loop is off now.
pub fn shift_tempo(delta: i32) -> (i32, Tempo, bool) {
    let base = Tempo::ALL[(BASE_TEMPO.load(Ordering::Relaxed) as usize).min(Tempo::ALL.len() - 1)];
    let (new, off) = tempo_step(base, tempo_offset(), muted(), delta);
    TEMPO_OFFSET.store(new, Ordering::Relaxed);
    MUTED.store(off, Ordering::Relaxed);
    (new, base.shifted(new), off)
}

/// Sounds key: switches the loop of the running position off or on (while kissing, where
/// nothing loops: both kinds). Returns what was switched and its new state.
pub fn toggle_current() -> (&'static str, bool) {
    match mood_from(MOOD.load(Ordering::Relaxed)).and_then(kind_for) {
        Some(Kind::Oral) => {
            let on = !oral_enabled();
            set_oral_enabled(on);
            ("Mouth sounds", on)
        }
        Some(Kind::Clap) => {
            let on = !clap_enabled();
            set_clap_enabled(on);
            ("Clapping", on)
        }
        None => {
            let on = !(oral_enabled() || clap_enabled());
            set_oral_enabled(on);
            set_clap_enabled(on);
            ("Scene sounds", on)
        }
    }
}

pub fn oral_enabled() -> bool {
    ORAL_ON.load(Ordering::Relaxed)
}
pub fn set_oral_enabled(on: bool) {
    ORAL_ON.store(on, Ordering::Relaxed);
}
pub fn clap_enabled() -> bool {
    CLAP_ON.load(Ordering::Relaxed)
}
pub fn set_clap_enabled(on: bool) {
    CLAP_ON.store(on, Ordering::Relaxed);
}

fn clock_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

const fn mood_from(v: u32) -> Option<VocalMood> {
    match v {
        1 => Some(VocalMood::ForeplayKiss),
        2 => Some(VocalMood::Oral),
        3 => Some(VocalMood::SlowSex),
        4 => Some(VocalMood::FastSex),
        _ => None,
    }
}

/// The scene's position (scene start, position change); `None` when the scene ends.
pub fn set_mood(mood: Option<VocalMood>) {
    MOOD.store(mood.map_or(0, |m| m as u32 + 1), Ordering::Relaxed);
    // A loop switched off below veryslow is off for one position only.
    MUTED.store(false, Ordering::Relaxed);
    if mood.is_none() {
        TARGET.store(0, Ordering::Relaxed);
        TEMPO_OFFSET.store(0, Ordering::Relaxed);
    }
}

/// Once per frame while a scene runs: `speed` is the position's own speed setting (not the
/// orgasm's speed curve); `silent` while an orgasm runs, in the pause menu and while the game is
/// in the background.
pub fn tick(speed: f32, silent: bool) {
    let base = wanted(mood_from(MOOD.load(Ordering::Relaxed)), speed, silent, oral_enabled(), clap_enabled());
    if let Some((_, tempo)) = base {
        // The animation speed may have changed: keep the offset inside the five folders.
        BASE_TEMPO.store(tempo as u32, Ordering::Relaxed);
        TEMPO_OFFSET.store(stepped_offset(tempo, tempo_offset(), 0), Ordering::Relaxed);
    }
    let offset = tempo_offset();
    let want = base.filter(|_| !muted()).map(|(kind, tempo)| (kind, tempo.shifted(offset)));
    let code = target_code(want, offset);
    TARGET.store(code, Ordering::Relaxed);
    LAST_TICK_MS.store(clock_ms(), Ordering::Relaxed);
    if code != 0 {
        ensure_thread();
        if LOGGED_TARGET.swap(code, Ordering::Relaxed) != code {
            tracing::info!("intimacy[sfx]: loop -> {:?} at {speed:.2}x", want);
        }
    } else {
        LOGGED_TARGET.store(0, Ordering::Relaxed);
    }
}

/// `<root>\mods\intimacy\sounds` (next to `voices`).
pub fn sounds_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BBC_INTIMACY_SOUNDS").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    let voices = crate::voice_pack::voices_dir();
    voices.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")).join("sounds")
}

// ============================================================================
// Loop files
// ============================================================================

/// Sample rate of the mixer; loops at another rate are resampled when loaded.
pub const RATE: u32 = 22_050;
const MAX_LOOP_SAMPLES: usize = RATE as usize * 60;

/// Pure: a loop file as mono 16-bit samples at `RATE`, scaled by `gain_pct`. `None` for a file
/// that is not a usable WAV (or is empty).
pub fn decode_loop(file: &[u8], gain_pct: i32) -> Option<Vec<i16>> {
    let info = parse_wav(file, file.len())?;
    let data = file.get(info.data_off..info.data_off + info.data_len)?;
    let ch = info.channels.max(1) as usize;
    let frames: Vec<i32> = match (info.format, info.bits) {
        (WAVE_FORMAT_PCM, 16) => data
            .chunks_exact(2 * ch)
            .map(|f| f.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as i32).sum::<i32>() / ch as i32)
            .collect(),
        (WAVE_FORMAT_MULAW, 8) => data.chunks_exact(ch).map(|f| f.iter().map(|&u| ulaw_decode(u) as i32).sum::<i32>() / ch as i32).collect(),
        _ => return None,
    };
    if frames.is_empty() || info.rate == 0 {
        return None;
    }
    let scale = |v: i32| (v * gain_pct / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    let mut out: Vec<i16> = if info.rate == RATE {
        frames.iter().map(|&v| scale(v)).collect()
    } else if info.rate > RATE {
        // Fewer samples (e.g. 44.1 kHz voices): each output sample is the mean of the input frames
        // it stands for. Picking single frames would fold the high tones back down (a harsh,
        // metallic sound).
        let n = ((frames.len() as u64 * RATE as u64) / info.rate as u64).max(1) as usize;
        let step = info.rate as f64 / RATE as f64;
        (0..n)
            .map(|i| {
                let a = (i as f64 * step).floor() as usize;
                let b = (((i + 1) as f64 * step).floor() as usize).clamp(a + 1, frames.len().max(a + 1));
                let window = &frames[a.min(frames.len() - 1)..b.min(frames.len())];
                let sum: i64 = window.iter().map(|&v| v as i64).sum();
                scale((sum as f64 / window.len().max(1) as f64).round() as i32)
            })
            .collect()
    } else {
        // Linear resampling; the loop wraps, so the last frame interpolates towards the first.
        let n = ((frames.len() as u64 * RATE as u64) / info.rate as u64).max(1) as usize;
        (0..n)
            .map(|i| {
                let pos = i as f64 * info.rate as f64 / RATE as f64;
                let a = pos.floor() as usize % frames.len();
                let b = (a + 1) % frames.len();
                let t = pos - pos.floor();
                scale((frames[a] as f64 * (1.0 - t) + frames[b] as f64 * t).round() as i32)
            })
            .collect()
    };
    out.truncate(MAX_LOOP_SAMPLES);
    // "Voice Click Filter": clicks and crackle in a file are smoothed out (`voice_pack::declick`).
    if crate::voice_pack::declick_enabled() {
        crate::voice_pack::declick(&mut out, 1);
    }
    Some(out)
}

fn list_wavs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The variations of a kind and tempo: the tempo's own folder, else the nearest tempo that has files.
pub fn variations(root: &Path, kind: Kind, tempo: Tempo) -> Vec<PathBuf> {
    for t in tempo.fallbacks() {
        let files = list_wavs(&root.join(kind.dir()).join(t.dir()));
        if !files.is_empty() {
            return files;
        }
    }
    Vec::new()
}

/// Pure: index of the next variation out of `count`, never the one that just played (if there is a choice).
pub fn next_variation(count: usize, last: Option<usize>, roll: u32) -> Option<usize> {
    match count {
        0 => None,
        1 => Some(0),
        n => {
            let pick = roll as usize % n;
            Some(if Some(pick) == last { (pick + 1 + (roll as usize / n) % (n - 1)) % n } else { pick })
        }
    }
}

// ============================================================================
// Mixer (pure)
// ============================================================================

/// Fade length in samples (120 ms).
const FADE_SAMPLES: f32 = RATE as f32 * 0.12;

/// Loops one source; a new source (or silence) is faded to: the old one fades out, then the new
/// one starts at its beginning and fades in.
pub struct Mixer {
    cur: Option<Arc<Vec<i16>>>,
    pos: usize,
    gain: f32,
    /// A requested switch: `Some(None)` = to silence.
    next: Option<Option<Arc<Vec<i16>>>>,
    /// Volume at the end of the last `fill` (negative = none yet).
    volume: f32,
    /// One-shot clips mixed on top of the loop (the extra girls' moans), one per channel.
    once: Vec<OnceVoice>,
    /// The state of the "muffled" filter ("420" high).
    muffle: Muffle,
    /// All of it together never gets too loud.
    limiter: Limiter,
}

/// "420": a muffled, slightly bassy sound, as through a wall: a low-pass whose corner falls
/// from 6 kHz to 600 Hz, the lows lifted a little, quieter overall. At 0 the sound is untouched.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Muffle {
    lp: f32,
    lp2: f32,
}

impl Muffle {
    pub const fn new() -> Self {
        Self { lp: 0.0, lp2: 0.0 }
    }

    /// Pure: the filter's step for `amount` (0..1) at `rate` Hz: `(alpha, dry, wet, gain)`.
    pub fn coefficients(amount: f32, rate: u32) -> (f32, f32, f32, f32) {
        let m = amount.clamp(0.0, 1.0);
        let corner = 6_000.0 * (1.0 - m) + 600.0 * m;
        let alpha = 1.0 - (-std::f32::consts::TAU * corner / rate.max(1) as f32).exp();
        (alpha, 1.0 - m, m * (1.0 + 0.45 * m), 1.0 - 0.35 * m)
    }

    /// One sample through the filter (two one-pole stages for a softer, darker top).
    pub fn step(&mut self, x: f32, k: (f32, f32, f32, f32)) -> f32 {
        let (alpha, dry, wet, gain) = k;
        self.lp += alpha * (x - self.lp);
        self.lp2 += alpha * (self.lp - self.lp2);
        (x * dry + self.lp2 * wet) * gain
    }

    /// A whole clip of interleaved samples (`channels` per frame) muffled by `amount`.
    pub fn apply(samples: &mut [i16], channels: usize, rate: u32, amount: f32) {
        if amount <= 0.001 || channels == 0 {
            return;
        }
        let k = Self::coefficients(amount, rate);
        let mut state = vec![Self::new(); channels];
        for (i, s) in samples.iter_mut().enumerate() {
            let y = state[i % channels].step(*s as f32, k);
            *s = y.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        }
    }
}

/// A one-shot clip that is playing on a channel (one channel per extra girl).
struct OnceVoice {
    channel: u8,
    data: Arc<Vec<i16>>,
    pos: usize,
    gain: f32,
    /// It was cut: it is going out.
    cut: Option<Fade>,
}

/// Pure: `samples` played `factor` times as fast (1.06 = a little higher and shorter, 0.94 = a
/// little lower and longer): gives two women with the same voice pack a voice of their own.
pub fn resample_pitch(samples: &[i16], factor: f32) -> Vec<i16> {
    let factor = factor.clamp(0.5, 2.0);
    if samples.is_empty() || (factor - 1.0).abs() < 0.001 {
        return samples.to_vec();
    }
    let n = ((samples.len() as f64 / factor as f64).floor() as usize).max(1);
    (0..n)
        .map(|i| {
            let pos = i as f64 * factor as f64;
            let a = (pos.floor() as usize).min(samples.len() - 1);
            let b = (a + 1).min(samples.len() - 1);
            let t = pos - pos.floor();
            (samples[a] as f64 * (1.0 - t) + samples[b] as f64 * t).round() as i16
        })
        .collect()
}

impl Mixer {
    pub const fn new() -> Self {
        Self { cur: None, pos: 0, gain: 0.0, next: None, volume: -1.0, once: Vec::new(), muffle: Muffle::new(), limiter: Limiter::new(RATE) }
    }

    /// Plays `src` once on `channel`, on top of whatever loops and of the other channels, at
    /// `gain` (0..1, on its own: the loop volume does not apply). A clip that is still playing
    /// on the same channel goes out; the other channels play on.
    pub fn play_once(&mut self, channel: u8, src: Arc<Vec<i16>>, gain: f32) {
        self.cut_where(|c| c == channel);
        if !src.is_empty() {
            self.once.push(OnceVoice { channel, data: src, pos: 0, gain: gain.clamp(0.0, 1.0), cut: None });
        }
    }

    /// Cuts every one-shot clip (pause menu, scene end).
    pub fn stop_once(&mut self) {
        self.cut_where(|_| true);
    }

    /// Cuts the one-shot clips of the channels whose bit is set in `mask`.
    pub fn stop_once_channels(&mut self, mask: u32) {
        self.cut_where(|c| c < 32 && mask & (1 << c) != 0);
    }

    /// A cut clip goes out within a few milliseconds (cut off in the middle of a wave it clicks).
    fn cut_where(&mut self, which: impl Fn(u8) -> bool) {
        for v in self.once.iter_mut().filter(|v| v.cut.is_none() && which(v.channel)) {
            v.cut = Some(Fade::out(RATE));
        }
    }

    /// Fades to `src` (`None` = silence).
    pub fn switch_to(&mut self, src: Option<Arc<Vec<i16>>>) {
        let src = src.filter(|s| !s.is_empty());
        if src.is_none() && self.cur.is_none() {
            self.next = None; // silence to silence: nothing to do (and no reason to open the device)
            return;
        }
        self.next = Some(src);
    }

    /// Nothing playing, nothing pending.
    pub fn is_idle(&self) -> bool {
        self.cur.is_none() && self.next.is_none() && self.once.is_empty()
    }

    /// Writes the next `out.len()` samples. The volume glides from the last call's `volume` to
    /// this one across the buffer, so a volume change (setting, distance) never steps.
    pub fn fill(&mut self, out: &mut [i16], volume: f32) {
        let step = 1.0 / FADE_SAMPLES;
        let volume = volume.clamp(0.0, 1.0);
        let from = if self.volume < 0.0 { volume } else { self.volume };
        let n = out.len().max(1) as f32;
        self.volume = volume;
        let muffle = crate::smoke::muffle();
        let k = Muffle::coefficients(muffle, RATE);
        for (i, o) in out.iter_mut().enumerate() {
            let volume = from + (volume - from) * (i + 1) as f32 / n;
            if self.next.is_some() {
                self.gain -= step;
                if self.gain <= 0.0 || self.cur.is_none() {
                    self.gain = 0.0;
                    self.cur = self.next.take().flatten();
                    self.pos = 0;
                }
            } else if self.gain < 1.0 {
                self.gain = (self.gain + step).min(1.0);
            }
            let mut sum = match &self.cur {
                Some(d) => {
                    let v = d[self.pos];
                    self.pos += 1;
                    if self.pos >= d.len() {
                        self.pos = 0;
                    }
                    v as f32 * self.gain * volume
                }
                None => 0.0,
            };
            // The one-shot clips on top (short fade at both ends against clicks).
            if !self.once.is_empty() {
                const EDGE: usize = 220; // 10 ms
                for v in &mut self.once {
                    let edge = v.pos.min(v.data.len() - 1 - v.pos).min(EDGE) as f32 / EDGE as f32;
                    let cut = v.cut.as_mut().map_or(1.0, Fade::step);
                    sum += v.data[v.pos] as f32 * v.gain * edge * cut;
                    v.pos += 1;
                }
                self.once.retain(|v| v.pos < v.data.len() && !v.cut.is_some_and(|c| c.is_over()));
            }
            if muffle > 0.001 {
                sum = self.muffle.step(sum, k);
            }
            *o = self.limiter.step(sum) as i16;
        }
    }
}

// ============================================================================
// One-shot clips (the extra girl's moans)
// ============================================================================

/// Clips waiting for the mixer thread: channel, file, gain (0..1) and pitch factor.
static ONCE_QUEUE: Mutex<Vec<(u8, PathBuf, f32, f32)>> = Mutex::new(Vec::new());
static ONCE_STOP: AtomicBool = AtomicBool::new(false);

fn ensure_thread() {
    if !THREAD_STARTED.swap(true, Ordering::AcqRel) {
        if let Err(e) = std::thread::Builder::new().name("visf-scene-sfx".into()).spawn(mixer_thread) {
            THREAD_STARTED.store(false, Ordering::Release);
            tracing::warn!("intimacy[sfx]: could not start the loop thread: {e}");
        }
    }
}

/// Plays a WAV file once on `channel` of the loop mixer's output, on top of the loop and of the
/// other channels (the voices' own player can only play one clip at a time, so the extra girls'
/// moans go through here, one channel per girl). The file is read and decoded on the mixer
/// thread. `gain` is the finished volume (0..1), `pitch` the playback speed (`resample_pitch`).
pub fn play_once_file(channel: u8, path: PathBuf, gain: f32, pitch: f32) {
    if let Ok(mut q) = ONCE_QUEUE.lock() {
        q.retain(|e| e.0 != channel);
        q.push((channel, path, gain, pitch));
    }
    // (A stop asked for just before still counts for what plays: the queue was emptied with it.)
    ensure_thread();
}

/// Cuts every one-shot clip that is playing or waiting (pause menu, scene end).
pub fn stop_once() {
    if let Ok(mut q) = ONCE_QUEUE.lock() {
        q.clear();
    }
    ONCE_STOP.store(true, Ordering::Release);
}

/// One-shot channels of the mixer: 0..2 are the extra girls' moans.
/// Her phrase on top of her moans ("Phrases Over Moans").
pub const CH_PHRASE: u8 = 8;
/// The drag on the joint ("420").
pub const CH_SMOKE: u8 = 9;
/// Channels to cut on the mixer thread's next round (bit = channel).
static ONCE_STOP_CHANNELS: AtomicU32 = AtomicU32::new(0);

/// Cuts the one-shot clip of one channel, playing or waiting.
pub fn stop_once_channel(channel: u8) {
    if let Ok(mut q) = ONCE_QUEUE.lock() {
        q.retain(|e| e.0 != channel);
    }
    if channel < 32 {
        ONCE_STOP_CHANNELS.fetch_or(1 << channel, Ordering::AcqRel);
    }
}

// ============================================================================
// Output Device (waveOut) & Thread
// ============================================================================

/// 40 ms per buffer, five buffers queued: about 200 ms from a decision to the speakers.
const CHUNK_MS: u32 = 40;
const NBUF: usize = 5;

fn load_variation(kind: Kind, tempo: Tempo, last: &mut Option<PathBuf>, rng: &mut u64) -> Option<Arc<Vec<i16>>> {
    let files = variations(&sounds_dir(), kind, tempo);
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    let last_idx = last.as_ref().and_then(|l| files.iter().position(|f| f == l));
    let Some(idx) = next_variation(files.len(), last_idx, (*rng >> 24) as u32) else {
        tracing::warn!("intimacy[sfx]: no loop files for {kind:?} in {}", sounds_dir().join(kind.dir()).display());
        return None;
    };
    let path = &files[idx];
    let samples = std::fs::read(path).ok().and_then(|bytes| decode_loop(&bytes, 100));
    match samples {
        Some(mut s) => {
            smooth_seam(&mut s, RATE);
            *last = Some(path.clone());
            set_now_file(&relative_name(path));
            Some(Arc::new(s))
        }
        None => {
            tracing::warn!("intimacy[sfx]: could not read {}", path.display());
            None
        }
    }
}

/// Pure: `kind\tempo\file.wav` of a loop file (its last three path components).
pub fn relative_name(path: &Path) -> String {
    let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    parts[parts.len().saturating_sub(3)..].join("\\")
}

fn set_now_file(name: &str) {
    if let Ok(mut g) = NOW_FILE.lock() {
        if *g != name {
            name.clone_into(&mut g);
        }
    }
}

/// What the loader thread is to read; `turn` tells the mixer whether it is still wanted then.
enum Job {
    Loop { turn: u32, kind: Kind, tempo: Tempo },
    Once { turn: u32, channel: u8, path: PathBuf, gain: f32, pitch: f32 },
}

enum Loaded {
    Loop { turn: u32, src: Option<Arc<Vec<i16>>> },
    Once { turn: u32, channel: u8, src: Option<Arc<Vec<i16>>>, gain: f32 },
}

/// Reads and decodes files. The disk may be busy with the game: the mixer never waits for it.
fn loader_thread(jobs: Receiver<Job>, loaded: Sender<Loaded>) {
    let mut last_file: Option<PathBuf> = None;
    let mut rng = 0x9E37_79B9_7F4A_7C15u64 ^ clock_ms().wrapping_mul(0x2545_F491_4F6C_DD1D) | 1;
    while let Ok(job) = jobs.recv() {
        let done = match job {
            Job::Loop { turn, kind, tempo } => {
                let src = load_variation(kind, tempo, &mut last_file, &mut rng);
                if src.is_none() {
                    set_now_file("");
                }
                Loaded::Loop { turn, src }
            }
            Job::Once { turn, channel, path, gain, pitch } => {
                let src = std::fs::read(&path).ok().and_then(|bytes| decode_loop(&bytes, 100)).map(|mut samples| {
                    // A clip, not a loop: no click where it starts and ends.
                    crate::voice_pack::fade_edges(&mut samples, 1, (RATE * crate::voice_pack::CLIP_FADE_MS / 1000) as usize);
                    Arc::new(resample_pitch(&samples, pitch))
                });
                if src.is_none() {
                    tracing::warn!("intimacy[sfx]: could not read {}", path.display());
                }
                Loaded::Once { turn, channel, src, gain }
            }
        };
        if loaded.send(done).is_err() {
            return;
        }
    }
}

fn mixer_thread() {
    boost_thread("loops and extra voices");
    let (jobs, for_loader) = channel::<Job>();
    let (to_mixer, loaded) = channel::<Loaded>();
    if let Err(e) = std::thread::Builder::new().name("visf-sfx-files".into()).spawn(move || loader_thread(for_loader, to_mixer)) {
        tracing::warn!("intimacy[sfx]: could not start the file thread: {e}");
        THREAD_STARTED.store(false, Ordering::Release);
        return;
    }
    let mut mixer = Mixer::new();
    let mut dev: Option<Output> = None;
    let mut feed = Feed::new("loops and extra voices");
    let mut playing = 0u32; // `encode()` of what the mixer was last told to play
    let mut loop_turn = 0u32;
    let mut once_turns = [0u32; 256];
    let mut loading = 0usize;
    let mut open_failed_at = 0u64;
    loop {
        let now = clock_ms();
        let mut want = TARGET.load(Ordering::Relaxed);
        if want != 0 && now.saturating_sub(LAST_TICK_MS.load(Ordering::Relaxed)) > STALE_MS {
            want = 0;
        }
        if want != playing {
            playing = want;
            loop_turn = loop_turn.wrapping_add(1);
            match decode(want) {
                // (What plays now goes on until the new loop is read.)
                Some((kind, tempo)) => {
                    if jobs.send(Job::Loop { turn: loop_turn, kind, tempo }).is_ok() {
                        loading += 1;
                    }
                }
                None => {
                    set_now_file("");
                    mixer.switch_to(None);
                }
            }
        }
        if ONCE_STOP.swap(false, Ordering::AcqRel) {
            mixer.stop_once();
            once_turns.iter_mut().for_each(|t| *t = t.wrapping_add(1));
        }
        let cut = ONCE_STOP_CHANNELS.swap(0, Ordering::AcqRel);
        if cut != 0 {
            mixer.stop_once_channels(cut);
            for c in (0..32).filter(|c| cut & (1 << c) != 0) {
                once_turns[c] = once_turns[c].wrapping_add(1);
            }
        }
        let waiting: Vec<(u8, PathBuf, f32, f32)> = ONCE_QUEUE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        for (channel, path, gain, pitch) in waiting {
            let turn = &mut once_turns[channel as usize];
            *turn = turn.wrapping_add(1);
            if jobs.send(Job::Once { turn: *turn, channel, path, gain, pitch }).is_ok() {
                loading += 1;
            }
        }
        while let Ok(l) = loaded.try_recv() {
            loading = loading.saturating_sub(1);
            match l {
                Loaded::Loop { turn, src } if turn == loop_turn => mixer.switch_to(src),
                Loaded::Once { turn, channel, src: Some(src), gain } if turn == once_turns[channel as usize] => {
                    mixer.play_once(channel, src, gain);
                }
                _ => {} // no longer wanted, or it could not be read
            }
        }
        if mixer.is_idle() {
            feed.rest();
            // Let the tail play out, then give the device back.
            if dev.as_ref().is_some_and(Output::all_played) {
                dev = None;
            }
            std::thread::sleep(Duration::from_millis(if loading > 0 { 3 } else if dev.is_some() { 10 } else { 40 }));
            continue;
        }
        if dev.is_none() {
            if open_failed_at != 0 && now.saturating_sub(open_failed_at) < 5_000 {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            dev = Output::open(RATE, 1, CHUNK_MS, NBUF);
            feed.rest();
            if dev.is_none() {
                if open_failed_at == 0 {
                    tracing::warn!("intimacy[sfx]: no audio output for the scene loops (waveOutOpen failed)");
                }
                open_failed_at = now.max(1);
                continue;
            }
            open_failed_at = 0;
        }
        let volume = volume_pct().min(100) as f32 / 100.0 * crate::listener::gain();
        if let Some(d) = dev.as_mut() {
            feed.before(d);
            if d.pump(|buf| mixer.fill(buf, volume)).is_none() {
                dev = None; // device lost (e.g. output switched): reopen on the next round
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm_wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        w.extend_from_slice(&(channels * 2).to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_len.to_le_bytes());
        for s in samples {
            w.extend_from_slice(&s.to_le_bytes());
        }
        w
    }

    fn shipped_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds")
    }

    #[test]
    fn positions_map_to_kind_and_tempo() {
        use VocalMood::*;
        assert_eq!(kind_for(Oral), Some(Kind::Oral));
        assert_eq!(kind_for(SlowSex), Some(Kind::Clap));
        assert_eq!(kind_for(FastSex), Some(Kind::Clap));
        assert_eq!(kind_for(ForeplayKiss), None);
        // Oral and the fast positions: the speed setting alone decides.
        for mood in [Oral, FastSex] {
            assert_eq!(tempo_for(mood, 0.4), Tempo::VerySlow);
            assert_eq!(tempo_for(mood, 0.6), Tempo::VerySlow);
            assert_eq!(tempo_for(mood, 0.6000001), Tempo::VerySlow);
            assert_eq!(tempo_for(mood, 0.8), Tempo::Slow);
            assert_eq!(tempo_for(mood, 1.0), Tempo::Normal);
            assert_eq!(tempo_for(mood, 1.2), Tempo::Normal);
            assert_eq!(tempo_for(mood, 1.4), Tempo::Fast);
            assert_eq!(tempo_for(mood, 1.8), Tempo::Fast);
            assert_eq!(tempo_for(mood, 2.0), Tempo::VeryFast);
            assert_eq!(tempo_for(mood, 2.5), Tempo::VeryFast);
        }
        // "(Slow)" positions are slower at the same setting.
        assert_eq!(tempo_for(SlowSex, 0.6), Tempo::VerySlow);
        assert_eq!(tempo_for(SlowSex, 0.8), Tempo::VerySlow);
        assert_eq!(tempo_for(SlowSex, 1.0), Tempo::Slow);
        assert_eq!(tempo_for(SlowSex, 1.4), Tempo::Normal);
        assert_eq!(tempo_for(SlowSex, 2.0), Tempo::Fast);
        // Speed never makes the tempo go down.
        for mood in [Oral, SlowSex, FastSex] {
            let mut prev = Tempo::VerySlow as u32;
            for step in 0..=21 {
                let t = tempo_for(mood, 0.4 + step as f32 * 0.1) as u32;
                assert!(t >= prev);
                prev = t;
            }
        }
    }

    #[test]
    fn nothing_loops_during_an_orgasm_or_with_the_switch_off() {
        use VocalMood::*;
        assert_eq!(wanted(Some(Oral), 1.0, false, true, true), Some((Kind::Oral, Tempo::Normal)));
        assert_eq!(wanted(Some(FastSex), 1.6, false, true, true), Some((Kind::Clap, Tempo::Fast)));
        assert_eq!(wanted(Some(SlowSex), 1.0, false, true, true), Some((Kind::Clap, Tempo::Slow)));
        assert_eq!(wanted(Some(ForeplayKiss), 1.0, false, true, true), None);
        assert_eq!(wanted(None, 1.0, false, true, true), None, "no scene");
        for mood in [Oral, SlowSex, FastSex] {
            assert_eq!(wanted(Some(mood), 1.0, true, true, true), None, "orgasm: only her orgasm clip");
        }
        // Separate switches.
        assert_eq!(wanted(Some(Oral), 1.0, false, false, true), None);
        assert_eq!(wanted(Some(FastSex), 1.0, false, false, true), Some((Kind::Clap, Tempo::Normal)));
        assert_eq!(wanted(Some(FastSex), 1.0, false, true, false), None);
        assert_eq!(wanted(Some(Oral), 1.0, false, true, false), Some((Kind::Oral, Tempo::Normal)));
    }

    #[test]
    fn status_line_says_what_loops_or_why_not() {
        use VocalMood::*;
        assert_eq!(describe(None, None, false, true, true), "");
        assert_eq!(describe(Some(FastSex), Some((Kind::Clap, Tempo::Fast)), false, true, true), "Clapping, fast");
        assert_eq!(describe(Some(Oral), Some((Kind::Oral, Tempo::Slow)), false, true, true), "Mouth sounds, slow");
        assert_eq!(describe(Some(ForeplayKiss), None, false, true, true), "none (foreplay)");
        assert_eq!(describe(Some(SlowSex), None, true, true, true), "paused (orgasm)");
        assert_eq!(describe(Some(Oral), None, false, false, true), "off");
        assert_eq!(describe(Some(SlowSex), None, false, true, false), "off");
        assert_eq!(relative_name(Path::new(r"C:\x\mods\intimacy\sounds\clap\fast\02.wav")), r"clap\fast\02.wav");
        assert_eq!(relative_name(Path::new("02.wav")), "02.wav");
        // The volume steps are ascending and contain the default.
        assert!(VOLUME_STEPS.windows(2).all(|w| w[0] < w[1]) && VOLUME_STEPS.contains(&40));
    }

    #[test]
    fn target_codes_round_trip() {
        assert_eq!(decode(encode(None)), None);
        // The offset is part of the watched code; the loop itself decodes unchanged.
        let top = Some((Kind::Clap, Tempo::VeryFast));
        assert_ne!(target_code(top, 2), target_code(top, 3));
        assert_eq!(decode(target_code(top, 3)), top);
        assert_eq!(decode(target_code(top, -4)), top);
        assert_eq!(target_code(None, 3), 0, "silence stays silence");
        let codes: std::collections::HashSet<u32> = (-4..=4).map(|o| target_code(top, o)).collect();
        assert_eq!(codes.len(), 9);
        let mut seen = std::collections::HashSet::new();
        for k in Kind::ALL {
            for t in Tempo::ALL {
                let c = encode(Some((k, t)));
                assert!(c != 0 && seen.insert(c));
                assert_eq!(decode(c), Some((k, t)));
            }
        }
        assert_eq!(decode(11), None);
        // The sound-tempo keys move through the folders and stop at both ends.
        assert_eq!(Tempo::Normal.shifted(1), Tempo::Fast);
        assert_eq!(Tempo::Normal.shifted(2), Tempo::VeryFast);
        assert_eq!(Tempo::Normal.shifted(-1), Tempo::Slow);
        assert_eq!(Tempo::Normal.shifted(-2), Tempo::VerySlow);
        assert_eq!(Tempo::Fast.shifted(3), Tempo::VeryFast);
        assert_eq!(Tempo::VerySlow.shifted(-3), Tempo::VerySlow);
        assert_eq!(Tempo::VerySlow.shifted(4), Tempo::VeryFast);
        // The keys walk through the five folders and stop at the ends: no steps beyond them.
        use Tempo::*;
        let mut off = 0;
        let mut seen = vec![Normal];
        for _ in 0..5 {
            off = stepped_offset(Normal, off, 1);
            seen.push(Normal.shifted(off));
        }
        assert_eq!(seen, [Normal, Fast, VeryFast, VeryFast, VeryFast, VeryFast]);
        assert_eq!(off, 2, "the offset stops with the last folder (no +3, +4)");
        assert_eq!(stepped_offset(Normal, off, -1), 1, "one press back is fast again at once");
        let mut off = 0;
        for _ in 0..6 {
            off = stepped_offset(Normal, off, -1);
        }
        assert_eq!((off, Normal.shifted(off)), (-2, VerySlow));
        assert_eq!(stepped_offset(VeryFast, 0, 1), 0, "already the fastest folder");
        assert_eq!(stepped_offset(VerySlow, 0, -1), 0, "already the slowest folder");
        assert_eq!(stepped_offset(VerySlow, 0, 1), 1);
        // From every folder, four presses reach either end, and each press moves exactly one folder.
        for base in Tempo::ALL {
            let mut o = 0;
            let mut prev = base;
            for _ in 0..4 {
                o = stepped_offset(base, o, 1);
                let now = base.shifted(o);
                assert!(now as i32 - prev as i32 <= 1);
                prev = now;
            }
            assert_eq!(base.shifted(o), VeryFast);
        }
        // The animation speed changed while an offset was set: the offset is tidied (delta 0).
        assert_eq!(stepped_offset(Fast, 3, 0), 1, "slow +3 was veryfast; at fast that is +1");
        assert_eq!(stepped_offset(VerySlow, -2, 0), 0);
        // With the scene state: the default base is normal.
        TEMPO_OFFSET.store(0, Ordering::Relaxed);
        BASE_TEMPO.store(Normal as u32, Ordering::Relaxed);
        // Below veryslow: "slower" switches the loop off, "faster" brings it back at veryslow.
        assert_eq!(tempo_step(Normal, -1, false, -1), (-2, false), "slow -> veryslow");
        assert_eq!(tempo_step(Normal, -2, false, -1), (-2, true), "veryslow -> off");
        assert_eq!(tempo_step(Normal, -2, true, -1), (-2, true), "off stays off");
        assert_eq!(tempo_step(Normal, -2, true, 1), (-2, false), "faster: on again at veryslow");
        assert_eq!(tempo_step(Normal, -2, false, 1), (-1, false), "then slow");
        assert_eq!(tempo_step(VerySlow, 0, false, -1), (0, true), "a slow animation: off at the first press");
        assert_eq!(tempo_step(VeryFast, 0, false, 1), (0, false), "the fast end never switches off");
        // With the scene state: the default base is normal.
        TEMPO_OFFSET.store(0, Ordering::Relaxed);
        MUTED.store(false, Ordering::Relaxed);
        BASE_TEMPO.store(Normal as u32, Ordering::Relaxed);
        assert_eq!(shift_tempo(-1), (-1, Slow, false));
        assert_eq!(shift_tempo(-1), (-2, VerySlow, false));
        assert_eq!(shift_tempo(-1), (-2, VerySlow, true));
        assert!(muted());
        assert_eq!(shift_tempo(1), (-2, VerySlow, false));
        assert_eq!(shift_tempo(100), (2, VeryFast, false));
        assert_eq!(shift_tempo(1), (2, VeryFast, false));
        assert_eq!(shift_tempo(-1), (1, Fast, false));
        // A new position (or the end of the scene) switches a muted loop on again.
        MUTED.store(true, Ordering::Relaxed);
        set_mood(Some(VocalMood::FastSex));
        assert!(!muted());
        set_mood(None);
        TEMPO_OFFSET.store(0, Ordering::Relaxed);
        for t in Tempo::ALL {
            assert_eq!(t.shifted(0), t);
            assert_eq!(t.fallbacks()[0], t);
            let mut all: Vec<u32> = t.fallbacks().iter().map(|x| *x as u32).collect();
            all.sort_unstable();
            assert_eq!(all, [0, 1, 2, 3, 4], "every folder is a fallback");
        }
        for (i, m) in [VocalMood::ForeplayKiss, VocalMood::Oral, VocalMood::SlowSex, VocalMood::FastSex].into_iter().enumerate() {
            assert_eq!(m as u32, i as u32);
            assert_eq!(mood_from(m as u32 + 1), Some(m));
        }
        assert_eq!(mood_from(0), None);
    }

    #[test]
    fn variations_never_repeat_back_to_back() {
        assert_eq!(next_variation(0, None, 5), None);
        assert_eq!(next_variation(1, Some(0), 5), Some(0));
        for n in 2..6usize {
            for last in 0..n {
                for roll in 0..200u32 {
                    let p = next_variation(n, Some(last), roll).unwrap();
                    assert!(p < n && p != last, "n={n} last={last} roll={roll} -> {p}");
                }
            }
            let all: std::collections::HashSet<_> = (0..200u32).filter_map(|r| next_variation(n, None, r)).collect();
            assert_eq!(all.len(), n, "every variation can come up");
        }
    }

    #[test]
    fn loops_decode_from_pcm_mulaw_stereo_and_other_rates() {
        let mono = pcm_wav(1, RATE, &[1000, -2000, 3000, -4000]);
        assert_eq!(decode_loop(&mono, 100).unwrap(), [1000, -2000, 3000, -4000]);
        assert_eq!(decode_loop(&mono, 50).unwrap(), [500, -1000, 1500, -2000]);
        let stereo = pcm_wav(2, RATE, &[1000, 3000, -2000, -4000]);
        assert_eq!(decode_loop(&stereo, 100).unwrap(), [2000, -3000], "stereo is mixed down");
        // Twice the rate: the mean of each two frames; half the rate: twice as many, interpolated.
        let fast = pcm_wav(1, RATE * 2, &[0, 100, 200, 300, 400, 500]);
        assert_eq!(decode_loop(&fast, 100).unwrap(), [50, 250, 450]);
        // A tone at 15 kHz in a 44.1 kHz file is above what 22.05 kHz can hold: it must come out
        // much weaker, not folded down to a loud 7 kHz tone.
        let tone: Vec<i16> = (0..44_100).map(|i| ((i as f64 * 15_000.0 * std::f64::consts::TAU / 44_100.0).sin() * 20_000.0) as i16).collect();
        let d = decode_loop(&pcm_wav(1, 44_100, &tone), 100).unwrap();
        assert_eq!(d.len(), 22_050);
        let rms = (d.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / d.len() as f64).sqrt();
        assert!(rms < 20_000.0 / 2f64.sqrt() * 0.6, "rms {rms}");
        // A low tone (500 Hz) passes almost unchanged.
        let low: Vec<i16> = (0..44_100).map(|i| ((i as f64 * 500.0 * std::f64::consts::TAU / 44_100.0).sin() * 20_000.0) as i16).collect();
        let d = decode_loop(&pcm_wav(1, 44_100, &low), 100).unwrap();
        let rms = (d.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / d.len() as f64).sqrt();
        assert!(rms > 20_000.0 / 2f64.sqrt() * 0.97, "rms {rms}");
        // Not a whole multiple (48 kHz) still gives the right length.
        assert_eq!(decode_loop(&pcm_wav(1, 48_000, &vec![100i16; 48_000]), 100).unwrap().len(), 22_050);
        let slow = pcm_wav(1, RATE / 2, &[0, 1000]);
        assert_eq!(decode_loop(&slow, 100).unwrap(), [0, 500, 1000, 500], "the end interpolates towards the start");
        // mu-law file as written by the generator.
        let ulaw: Vec<u8> = [0i16, 8000, -8000, 100].iter().map(|&s| crate::voice_pack::ulaw_encode(s)).collect();
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(4 + 26 + 8 + ulaw.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&18u32.to_le_bytes());
        w.extend_from_slice(&7u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&RATE.to_le_bytes());
        w.extend_from_slice(&RATE.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&8u16.to_le_bytes());
        w.extend_from_slice(&0u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(ulaw.len() as u32).to_le_bytes());
        w.extend_from_slice(&ulaw);
        let d = decode_loop(&w, 100).unwrap();
        assert_eq!(d.len(), 4);
        assert!((d[1] - 8000).abs() < 300 && (d[2] + 8000).abs() < 300 && d[0].abs() < 10);
        assert!(decode_loop(b"not a wav", 100).is_none());
        assert!(decode_loop(&pcm_wav(1, RATE, &[]), 100).is_none(), "empty loop");
    }

    #[test]
    fn mixer_fades_in_loops_and_fades_between_sources() {
        let fade = FADE_SAMPLES.ceil() as usize;
        let a = Arc::new(vec![10_000i16; 1000]);
        let b = Arc::new(vec![-10_000i16; 777]);
        let mut m = Mixer::new();
        assert!(m.is_idle());
        let mut out = vec![1i16; 500];
        m.fill(&mut out, 1.0);
        assert!(out.iter().all(|&s| s == 0), "idle is silent");

        // Fade in: starts near zero, rises monotonically, reaches full level, then loops forever.
        m.switch_to(Some(a.clone()));
        assert!(!m.is_idle());
        let mut out = vec![0i16; fade + 3000];
        m.fill(&mut out, 1.0);
        assert!(out[0].abs() < 50, "no click at the start ({})", out[0]);
        assert!(out.windows(2).all(|w| w[1] >= w[0]), "rises");
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() < 50), "smooth");
        assert_eq!(out[fade + 10], 10_000);
        assert_eq!(*out.last().unwrap(), 10_000, "keeps looping past the source length");

        // A volume change glides across one buffer, then holds.
        let mut half = vec![0i16; 100];
        m.fill(&mut half, 0.5);
        assert!(half[0] > 9_900 && *half.last().unwrap() == 5_000, "{} .. {}", half[0], half[99]);
        assert!(half.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 60), "glides down");
        m.fill(&mut half, 0.5);
        assert!(half.iter().all(|&s| s == 5_000));
        m.fill(&mut half, 1.0);
        m.fill(&mut half, 1.0);
        assert!(half.iter().all(|&s| s == 10_000));

        // Switch: the old source fades to zero, then the new one fades in from zero.
        m.switch_to(Some(b.clone()));
        let mut out = vec![0i16; 2 * fade + 500];
        m.fill(&mut out, 1.0);
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() < 50), "no jump while switching");
        assert!(out[..fade - 5].iter().all(|&s| s >= 0), "old source on the way out");
        assert!(out[fade + 5..].iter().all(|&s| s <= 0), "new source on the way in");
        assert_eq!(*out.last().unwrap(), -10_000);

        // To silence: fades out, then idle.
        m.switch_to(None);
        assert!(!m.is_idle(), "still fading");
        let mut out = vec![0i16; fade + 200];
        m.fill(&mut out, 1.0);
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() < 50));
        assert_eq!(*out.last().unwrap(), 0);
        assert!(m.is_idle());

        // A switch while idle starts the new source right away (nothing to fade out).
        m.switch_to(Some(a));
        let mut out = vec![0i16; 10];
        m.fill(&mut out, 1.0);
        assert!(out[9] > 0);
        // An empty source counts as silence.
        m.switch_to(Some(Arc::new(Vec::new())));
        let mut out = vec![0i16; fade + 200];
        m.fill(&mut out, 1.0);
        assert!(m.is_idle());
        // Silence requested while silent: stays idle (the output device is not even opened).
        m.switch_to(None);
        assert!(m.is_idle());
        m.switch_to(Some(Arc::new(Vec::new())));
        assert!(m.is_idle());
    }

    #[test]
    fn shipped_sound_folder_has_three_clean_loops_per_kind_and_tempo() {
        let root = shipped_dir();
        let mut total = 0;
        for kind in Kind::ALL {
            for tempo in Tempo::ALL {
                let files = list_wavs(&root.join(kind.dir()).join(tempo.dir()));
                assert!(files.len() >= 9, "{kind:?} {tempo:?}: only {} loop(s)", files.len());
                assert_eq!(variations(&root, kind, tempo), files);
                for f in files {
                    total += 1;
                    let bytes = std::fs::read(&f).unwrap();
                    let info = parse_wav(&bytes, bytes.len()).unwrap_or_else(|| panic!("bad WAV {}", f.display()));
                    assert_eq!((info.format, info.channels, info.bits, info.rate), (WAVE_FORMAT_MULAW, 1, 8, RATE), "{}", f.display());
                    let s = decode_loop(&bytes, 100).unwrap();
                    let secs = s.len() as f32 / RATE as f32;
                    assert!((3.0..=20.0).contains(&secs), "{} is {secs:.1} s", f.display());
                    let rms = (s.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
                    assert!(rms > 400.0, "{} is too quiet (rms {rms:.0})", f.display());
                    // The seam (last sample -> first sample) is no rougher than the loop itself.
                    let inside = s.windows(2).map(|w| (w[1] as i32 - w[0] as i32).abs()).max().unwrap();
                    let seam = (s[0] as i32 - s[s.len() - 1] as i32).abs();
                    assert!(seam <= inside, "{}: seam jump {seam} > {inside}", f.display());
                }
            }
        }
        assert_eq!(total, 90, "two kinds, five tempo folders, nine loops each");
    }

    /// Opens the real audio output and streams one second of silence through the mixer path.
    /// (`cargo test -- --ignored sfx_device`)
    #[test]
    #[ignore]
    fn sfx_device_smoke() {
        let mut dev = Output::open(RATE, 1, CHUNK_MS, NBUF).expect("waveOutOpen");
        let mut m = Mixer::new();
        m.switch_to(Some(Arc::new(vec![0i16; 4000])));
        let start = Instant::now();
        let mut writes = 0;
        while start.elapsed() < Duration::from_millis(1000) {
            writes += dev.pump(|b| m.fill(b, 1.0)).expect("waveOutWrite");
            std::thread::sleep(Duration::from_millis(5));
        }
        // One second at 40 ms per buffer: about 25 buffers must have gone through.
        assert!((20..=32).contains(&writes), "{writes} buffers in 1 s");
        m.switch_to(None);
        let deadline = Instant::now() + Duration::from_millis(1500);
        while !(m.is_idle() && dev.all_played()) {
            if !m.is_idle() {
                dev.pump(|b| m.fill(b, 1.0));
            }
            assert!(Instant::now() < deadline, "tail never finished");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod once_tests {
    use super::*;

    #[test]
    fn one_channel_can_be_cut_without_the_others() {
        // Her phrase over the moans, the drag on the joint and an extra girl's moan at once.
        let mut m = Mixer::new();
        m.play_once(CH_PHRASE, Arc::new(vec![4_000i16; 4_000]), 1.0);
        m.play_once(CH_SMOKE, Arc::new(vec![2_000i16; 4_000]), 1.0);
        m.play_once(0, Arc::new(vec![1_000i16; 4_000]), 1.0);
        let mut out = vec![0i16; 600];
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 7_000, "all three add up");
        // The orgasm cuts the phrase; the other two play on.
        m.stop_once_channels(1 << CH_PHRASE);
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 3_000);
        m.stop_once_channels((1 << CH_SMOKE) | 1);
        assert!(!m.is_idle(), "they go out, they are not cut off");
        m.fill(&mut out, 0.0);
        assert!(out.windows(2).all(|w| (w[0] - w[1]).abs() < 60), "without a step");
        assert!(m.is_idle());
        assert!(CH_PHRASE != CH_SMOKE && CH_PHRASE >= 3 && CH_SMOKE >= 3, "0..2 belong to the extra girls");
        // The request from another thread: the channel's waiting clip is dropped at once, the
        // playing one on the mixer thread's next round.
        ONCE_STOP_CHANNELS.store(0, Ordering::Relaxed);
        stop_once_channel(CH_PHRASE);
        assert_eq!(ONCE_STOP_CHANNELS.load(Ordering::Relaxed), 1 << CH_PHRASE);
        ONCE_STOP_CHANNELS.store(0, Ordering::Relaxed);
    }

    #[test]
    fn a_one_shot_clip_plays_once_on_top_of_the_loop() {
        // Alone: it opens the mixer, plays its samples at its own gain and ends.
        let mut m = Mixer::new();
        assert!(m.is_idle());
        m.play_once(0, Arc::new(vec![10_000i16; 1_000]), 0.5);
        assert!(!m.is_idle());
        let mut out = vec![0i16; 600];
        m.fill(&mut out, 0.0);
        assert_eq!(out[0], 0, "fades in from silence");
        assert_eq!(out[300], 5_000, "its own gain, whatever the loop volume");
        assert!(!m.is_idle());
        m.fill(&mut out, 0.0);
        assert_eq!(out[100], 5_000);
        assert!(out[398] > 0 && out[398] < 50, "nearly faded out one sample before the end: {}", out[398]);
        assert_eq!(out[399], 0, "the last sample is silent");
        assert_eq!(out[400], 0, "over after 1000 samples");
        assert!(m.is_idle(), "and the mixer is idle again");
        // On top of a loop: the two add up and never wrap around.
        let mut m = Mixer::new();
        m.switch_to(Some(Arc::new(vec![20_000i16; 64])));
        let mut warm = vec![0i16; (FADE_SAMPLES as usize) * 2 + 10];
        m.fill(&mut warm, 1.0);
        assert_eq!(*warm.last().unwrap(), 20_000);
        m.play_once(0, Arc::new(vec![20_000i16; 2_000]), 1.0);
        let mut out = vec![0i16; 1_000];
        m.fill(&mut out, 1.0);
        assert!((30_900..=31_000).contains(&out[500]), "turned down, not wrapped and not cut flat: {}", out[500]);
        m.stop_once();
        let mut long = vec![0i16; RATE as usize * 2];
        m.fill(&mut long, 1.0);
        assert!((long[long.len() - 1] - 20_000).abs() <= 2, "cut: only the loop is left, at its own volume again");
        // A new clip replaces the one that plays on its channel; an empty one is nothing.
        m.play_once(0, Arc::new(vec![1_000i16; 5_000]), 1.0);
        m.play_once(0, Arc::new(Vec::new()), 1.0);
        m.fill(&mut out, 1.0);
        assert!((out[500] - 20_000).abs() <= 2);
    }

    #[test]
    fn three_girls_moan_at_the_same_time_on_their_own_channels() {
        let mut m = Mixer::new();
        m.play_once(0, Arc::new(vec![1_000i16; 4_000]), 1.0);
        m.play_once(1, Arc::new(vec![2_000i16; 2_000]), 0.5);
        m.play_once(2, Arc::new(vec![4_000i16; 3_000]), 1.0);
        let mut out = vec![0i16; 1_000];
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 1_000 + 1_000 + 4_000, "the three add up, each at its own gain");
        // One girl starts another clip: only her channel is replaced.
        m.play_once(1, Arc::new(vec![8_000i16; 3_000]), 1.0);
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 1_000 + 8_000 + 4_000);
        // Each ends on its own: channel 2 after its 3000 samples, channels 0 and 1 a fill later.
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 1_000 + 8_000 + 4_000);
        assert!(!m.is_idle());
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 1_000 + 8_000, "channel 2 is over, the other two play on");
        assert!(m.is_idle(), "all three have played to their end");
        m.fill(&mut out, 0.0);
        assert_eq!(out[500], 0);
        m.play_once(0, Arc::new(vec![1i16; 10]), 1.0);
        m.play_once(2, Arc::new(vec![1i16; 10]), 1.0);
        m.stop_once();
        m.fill(&mut out, 0.0);
        assert!(m.is_idle(), "pause: all of them are cut");
    }

    #[test]
    fn pitch_makes_a_clip_higher_and_shorter_or_lower_and_longer() {
        let clip: Vec<i16> = (0..2_000).map(|i| (i % 100) as i16 * 10).collect();
        assert_eq!(resample_pitch(&clip, 1.0), clip, "1.0 is the clip itself");
        let high = resample_pitch(&clip, 1.06);
        let low = resample_pitch(&clip, 0.94);
        assert_eq!(high.len(), (2_000.0f64 / 1.06f32 as f64).floor() as usize);
        assert_eq!(low.len(), (2_000.0f64 / 0.94f32 as f64).floor() as usize);
        assert!(high.len() < clip.len() && low.len() > clip.len());
        // Same sound, only stretched: the levels stay inside the clip's range.
        assert!(high.iter().chain(&low).all(|&v| (0..=990).contains(&v)));
        assert_eq!(high[0], clip[0]);
        assert!(resample_pitch(&[], 1.2).is_empty());
        assert_eq!(resample_pitch(&[5], 1.5), vec![5]);
        // Out-of-range factors are limited, never a crash or an endless clip.
        assert_eq!(resample_pitch(&clip, 100.0).len(), 1_000);
        assert_eq!(resample_pitch(&clip, 0.0).len(), 4_000);
    }
}

#[cfg(test)]
mod muffle_tests {
    use super::*;

    /// The level of a sine of `hz` after the filter at `amount`, relative to before.
    fn gain_at(hz: f32, amount: f32) -> f32 {
        let n = RATE as usize / 2;
        let mut clip: Vec<i16> = (0..n).map(|i| ((i as f32 * std::f32::consts::TAU * hz / RATE as f32).sin() * 10_000.0) as i16).collect();
        let before: f32 = clip[n / 2..].iter().map(|s| (*s as f32).abs()).sum();
        Muffle::apply(&mut clip, 1, RATE, amount);
        let after: f32 = clip[n / 2..].iter().map(|s| (*s as f32).abs()).sum();
        after / before
    }

    #[test]
    fn high_sound_is_muffled_and_bassy_and_sober_sound_untouched() {
        // Sober: nothing changes, not one sample.
        let mut clip: Vec<i16> = (0..2_000).map(|i| ((i * 37) % 2_000) as i16 - 1_000).collect();
        let copy = clip.clone();
        Muffle::apply(&mut clip, 1, RATE, 0.0);
        assert_eq!(clip, copy);
        // High: the highs are gone, the lows stay (a little louder than the highs by far), and
        // the stronger the high, the more muffled.
        let (low, high) = (gain_at(120.0, 1.0), gain_at(5_000.0, 1.0));
        assert!(low > 0.8, "the bass stays: {low}");
        assert!(high < 0.15, "the treble is muffled: {high}");
        assert!(gain_at(5_000.0, 0.5) > high && gain_at(5_000.0, 0.5) < 0.9);
        // Quieter overall, never louder than the input by much.
        assert!(gain_at(1_000.0, 1.0) < 0.8 && low < 1.2);
        // Stereo: each channel is filtered on its own.
        let mut st: Vec<i16> = (0..4_000).map(|i| if i % 2 == 0 { 8_000 } else { -8_000 }).collect();
        Muffle::apply(&mut st, 2, RATE, 1.0);
        assert!(st[3_998] > 0 && st[3_999] < 0, "left and right are not mixed");
    }
}
