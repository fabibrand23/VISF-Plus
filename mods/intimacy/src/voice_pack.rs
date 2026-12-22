//! Partner voice pack (VISF Teleport Edition), read from plain WAV files:
//!
//! ```text
//! <VODKA or LARP root>\mods\intimacy\voices\
//!     <Girl>\moans\foreplay|oral|slow|fast\*.wav
//!     <Girl>\phrases\tease|sex\*.wav
//!     <Girl>\orgasm\*.wav
//!     <Girl>\chatter\general|car|pullover\*.wav     (while she follows Jason, see `companion_talk`)
//! ```
//!
//! Every sub-folder of `voices\` is one voice (its folder name is the name shown in the mod), so
//! clips can be listened to, replaced or added by hand; folders whose name starts with "Secret Girl"
//! are only offered with the "Secret Girl Voice" setting, folders whose name contains "Personal"
//! only with "Personal Naming". Supported clips: 16-bit PCM WAV and G.711
//! mu-law WAV (what `tools/voice-gen/generate.ps1` writes); other WAV formats are played unscaled.
//! The folder is rescanned at every scene start.
//!
//! By default only these clips are heard (the native GTA ped moans are off, see "Native GTA Moans").
//! Clips play in a random order that never repeats a clip until every clip of its pool has played.
//! Playback runs on a dedicated thread through an output of its own (`audio_out`, since VISF+
//! 3.2.3; `PlaySoundW` before) at the clip's own rate, from an in-memory 16-bit WAV scaled to the
//! chosen volume. A clip that is stopped goes out within a few milliseconds. Only formats the mod
//! cannot read itself still go through `PlaySoundW`.

use crate::audio_out::{Fade, Feed, Output, boost_thread};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// Voice folders whose name starts with this are hidden unless "Secret Girl Voice" is on.
pub const SECRET_PREFIX: &str = "Secret Girl";
/// Voice folders whose name contains this are hidden unless "Personal Naming" is on.
pub const PERSONAL_MARK: &str = "personal";

/// Which mod setting a voice folder needs to be offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VoiceKind {
    Normal,
    Secret,
    Personal,
    /// The folder `generic`: the voice of the extra girls next to a scene. Never offered as a
    /// partner voice.
    Generic,
}

/// The voice folder of the extra girls (`voices\generic\moans\...` and `voices\generic\orgasm`).
pub const GENERIC_VOICE: &str = "generic";

impl VoiceKind {
    /// Pure: kind of a voice folder from its name.
    pub fn of(name: &str) -> Self {
        let low = name.to_ascii_lowercase();
        if low == GENERIC_VOICE {
            Self::Generic
        } else if low.contains(PERSONAL_MARK) {
            Self::Personal
        } else if low.starts_with(&SECRET_PREFIX.to_ascii_lowercase()) {
            Self::Secret
        } else {
            Self::Normal
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cat {
    Foreplay,
    Oral,
    Slow,
    Fast,
    TalkTease,
    TalkSex,
    Orgasm,
    /// Things she says while following Jason, on foot or in a car.
    ChatGeneral,
    /// ... only while riding in a car.
    ChatCar,
    /// ... "pull over, this spot is fine" (rare, car only).
    ChatPullOver,
    /// Moans for sex positions at normal speed (0.8x .. 1.4x); `Slow` below, `Fast` above.
    Normal,
    /// Said once when a booked woman gets within about 10 m of Jason.
    Greeting,
    /// Said when a scene ends.
    After,
    /// Long orgasm clips (build-up, climax and afterglow in one clip of about half a minute).
    /// A voice needs none: without them a long orgasm uses its longest orgasm clip.
    LongOrgasm,
}

/// Pace of the sex moans, by the animation speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoanPace {
    Slow,
    Normal,
    Fast,
}

/// Pure: slow moans up to 0.8x, fast moans from 1.4x, normal ones in between. (The speed moves in
/// steps of 0.1, so the limits sit between two steps.)
pub fn moan_pace(speed: f32) -> MoanPace {
    if speed < 0.85 {
        MoanPace::Slow
    } else if speed > 1.35 {
        MoanPace::Fast
    } else {
        MoanPace::Normal
    }
}

impl Cat {
    pub const COUNT: usize = 14;
    pub const ALL: [Cat; Cat::COUNT] = [
        Cat::Foreplay,
        Cat::Oral,
        Cat::Slow,
        Cat::Fast,
        Cat::TalkTease,
        Cat::TalkSex,
        Cat::Orgasm,
        Cat::ChatGeneral,
        Cat::ChatCar,
        Cat::ChatPullOver,
        Cat::Normal,
        Cat::Greeting,
        Cat::After,
        Cat::LongOrgasm,
    ];

    pub const fn idx(self) -> usize {
        self as usize
    }

    /// Sub-folder of a voice folder holding this category's clips.
    pub const fn rel_dir(self) -> &'static [&'static str] {
        match self {
            Cat::Foreplay => &["moans", "foreplay"],
            Cat::Oral => &["moans", "oral"],
            Cat::Slow => &["moans", "slow"],
            Cat::Fast => &["moans", "fast"],
            Cat::TalkTease => &["phrases", "tease"],
            Cat::TalkSex => &["phrases", "sex"],
            Cat::Orgasm => &["orgasm"],
            Cat::ChatGeneral => &["chatter", "general"],
            Cat::ChatCar => &["chatter", "car"],
            Cat::ChatPullOver => &["chatter", "pullover"],
            Cat::Normal => &["moans", "normal"],
            Cat::Greeting => &["greeting"],
            Cat::After => &["phrases", "after"],
            Cat::LongOrgasm => &["longOrgasm"],
        }
    }

    /// Moan pools for an `audio::VocalMood` index (ForeplayKiss, Oral, SlowSex, FastSex) at an
    /// animation speed: the fitting pool first, then the closest others (used when a hand-made
    /// voice lacks one). Kissing and oral have their own pool; for every sex position the speed
    /// alone picks slow / normal / fast moans (`moan_pace`), whatever the position is called.
    pub fn moans_for(mood_idx: usize, speed: f32) -> [Cat; 5] {
        match mood_idx {
            0 => [Cat::Foreplay, Cat::Slow, Cat::Normal, Cat::Fast, Cat::Oral],
            1 => [Cat::Oral, Cat::Foreplay, Cat::Slow, Cat::Normal, Cat::Fast],
            _ => match moan_pace(speed) {
                MoanPace::Slow => [Cat::Slow, Cat::Normal, Cat::Foreplay, Cat::Fast, Cat::Oral],
                MoanPace::Normal => [Cat::Normal, Cat::Slow, Cat::Fast, Cat::Foreplay, Cat::Oral],
                MoanPace::Fast => [Cat::Fast, Cat::Normal, Cat::Slow, Cat::Foreplay, Cat::Oral],
            },
        }
    }

    /// Dirty-talk pool for a mood; `None` while her mouth is busy (oral).
    pub const fn talk_for_mood(mood_idx: usize) -> Option<Cat> {
        match mood_idx {
            0 => Some(Cat::TalkTease),
            1 => None,
            _ => Some(Cat::TalkSex),
        }
    }
}

// ============================================================================
// WAV (parse, mu-law, play image)
// ============================================================================

/// G.711 mu-law -> 16-bit linear PCM.
pub const fn ulaw_decode(u: u8) -> i16 {
    let u = !u;
    let sign = u & 0x80;
    let exponent = ((u >> 4) & 0x07) as i32;
    let mantissa = (u & 0x0F) as i32;
    let magnitude = (((mantissa << 3) + 0x84) << exponent) - 0x84;
    if sign != 0 { -magnitude as i16 } else { magnitude as i16 }
}

/// 16-bit linear PCM -> G.711 mu-law (same algorithm as the generator; used by the tests).
#[cfg(test)]
pub const fn ulaw_encode(sample: i16) -> u8 {
    let mut x = sample as i32;
    let sign = if x < 0 {
        x = -x;
        0x80
    } else {
        0
    };
    if x > 32635 {
        x = 32635;
    }
    x += 0x84;
    let mut exponent = 7;
    let mut mask = 0x4000;
    while x & mask == 0 && exponent > 0 {
        exponent -= 1;
        mask >>= 1;
    }
    let mantissa = (x >> (exponent + 3)) & 0x0F;
    !((sign | (exponent << 4) | mantissa) as u8)
}

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_MULAW: u16 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavInfo {
    pub format: u16,
    pub channels: u16,
    pub rate: u32,
    pub bits: u16,
    pub byte_rate: u32,
    pub data_off: usize,
    pub data_len: usize,
}

impl WavInfo {
    pub fn duration_ms(&self) -> u64 {
        let per_sec = if self.byte_rate > 0 {
            self.byte_rate as u64
        } else {
            self.rate as u64 * self.channels.max(1) as u64 * (self.bits.max(8) as u64 / 8)
        };
        if per_sec == 0 { 0 } else { self.data_len as u64 * 1000 / per_sec }
    }
}

fn le16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn le32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Parses a RIFF/WAVE header. `bytes` may be only the beginning of the file (`file_len` = real
/// size); the `data` chunk header must lie inside `bytes`.
pub fn parse_wav(bytes: &[u8], file_len: usize) -> Option<WavInfo> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut off = 12usize;
    let mut fmt: Option<(u16, u16, u32, u32, u16)> = None;
    while let (Some(id), Some(size)) = (bytes.get(off..off + 4), le32(bytes, off + 4)) {
        let size = size as usize;
        let body = off + 8;
        if id == b"fmt " && size >= 16 {
            fmt = Some((le16(bytes, body)?, le16(bytes, body + 2)?, le32(bytes, body + 4)?, le32(bytes, body + 8)?, le16(bytes, body + 14)?));
        } else if id == b"data" {
            let (format, channels, rate, byte_rate, bits) = fmt?;
            if channels == 0 || rate == 0 {
                return None;
            }
            let data_len = size.min(file_len.saturating_sub(body));
            return Some(WavInfo { format, channels, rate, bits, byte_rate, data_off: body, data_len });
        }
        off = body.checked_add(size)?.checked_add(size & 1)?;
    }
    None
}

fn pcm16_header(channels: u16, rate: u32, data_len: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&WAVE_FORMAT_PCM.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out
}

#[inline]
fn scale(sample: i16, volume_pct: u32) -> i16 {
    (sample as i32 * volume_pct.min(100) as i32 / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// How long a clip fades in and out when it is played (a clip that starts or ends in the middle
/// of a wave would click).
pub const CLIP_FADE_MS: u32 = 5;

/// Pure: fades the first and last `fade_frames` frames of interleaved samples in and out. A clip
/// shorter than four fades is left as it is.
pub fn fade_edges(samples: &mut [i16], channels: usize, fade_frames: usize) {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if fade_frames == 0 || frames < fade_frames * 4 {
        return;
    }
    for i in 0..fade_frames {
        let g = i as f32 / fade_frames as f32;
        for c in 0..ch {
            for frame in [i, frames - 1 - i] {
                let s = &mut samples[frame * ch + c];
                *s = (*s as f32 * g).round() as i16;
            }
        }
    }
}

/// A sample this far (16-bit units) from the mean of its two neighbours, while the neighbours are
/// close to each other, is a click, not sound (`declick`).
pub const DECLICK_THRESHOLD: i32 = 6_000;

/// Mod menu "Voice Click Filter" (VISF+ 2.3.2, off by default: the packs play as they are).
static DECLICK_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn declick_enabled() -> bool {
    DECLICK_ON.load(Ordering::Relaxed)
}
pub fn set_declick_enabled(on: bool) {
    DECLICK_ON.store(on, Ordering::Relaxed);
}

/// Pure: takes clicks and crackle out of interleaved samples (`channels` per frame), in place, and
/// returns how many samples it changed. A sample that sticks out from the mean of its two
/// neighbours by more than `DECLICK_THRESHOLD` and by more than three times their own difference
/// is set to that mean, one after the other (each sample sees its already smoothed neighbour
/// before it), in two passes, so a crackle burst (samples that jump up and down every other
/// sample) is smoothed too. Real sound hardly ever looks like that: in clean packs it
/// changes one sample in 50,000 or fewer, in packs with crackle (VISF+ 2.3.2: "Lucia (EN)") every
/// burst.
pub fn declick(samples: &mut [i16], channels: usize) -> usize {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    if frames < 3 {
        return 0;
    }
    let mut changed = 0;
    for _ in 0..2 {
        for c in 0..ch {
            for f in 1..frames - 1 {
                let a = samples[(f - 1) * ch + c] as i32;
                let x = samples[f * ch + c] as i32;
                let b = samples[(f + 1) * ch + c] as i32;
                // Twice the distance to the neighbours' mean, against twice the threshold and six
                // times the neighbours' difference (all in integers).
                let off = (2 * x - (a + b)).abs();
                if off > 2 * DECLICK_THRESHOLD && off > 6 * (a - b).abs() {
                    samples[f * ch + c] = ((a + b) / 2) as i16;
                    changed += 1;
                }
            }
        }
    }
    changed
}

/// Pure: the in-memory WAV handed to the player for a clip file. 16-bit PCM and mu-law clips
/// become 16-bit PCM scaled to `volume_pct`, without clicks (`declick`) and with a short fade at
/// both ends; any other WAV is passed through unchanged.
pub fn build_play_image(file: &[u8], volume_pct: u32) -> Option<Vec<u8>> {
    let info = parse_wav(file, file.len())?;
    let data = file.get(info.data_off..info.data_off + info.data_len)?;
    let mut samples: Vec<i16> = match (info.format, info.bits) {
        (WAVE_FORMAT_PCM, 16) => data.chunks_exact(2).map(|s| scale(i16::from_le_bytes([s[0], s[1]]), volume_pct)).collect(),
        (WAVE_FORMAT_MULAW, 8) => data.iter().map(|&u| scale(ulaw_decode(u), volume_pct)).collect(),
        _ => return Some(file.to_vec()),
    };
    if declick_enabled() {
        declick(&mut samples, info.channels as usize);
    }
    fade_edges(&mut samples, info.channels as usize, (info.rate * CLIP_FADE_MS / 1000) as usize);
    // "420": while he is high her voice sounds muffled too.
    crate::scene_sfx::Muffle::apply(&mut samples, info.channels as usize, info.rate, crate::smoke::muffle());
    let mut out = pcm16_header(info.channels, info.rate, samples.len() as u32 * 2);
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Some(out)
}

/// Clip length from the file header (reads only the first 4 KiB).
pub fn clip_duration_ms(path: &Path) -> Option<u64> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len() as usize;
    let mut head = vec![0u8; len.min(4096)];
    f.read_exact(&mut head).ok()?;
    parse_wav(&head, len).map(|i| i.duration_ms())
}

// ============================================================================
// Switches & Settings
// ============================================================================

/// Selectable clip volumes (%).
pub const VOLUME_STEPS: [u32; 6] = [30, 50, 65, 80, 90, 100];
/// With "Native GTA Moans" on: chance (%) that one of her moan beats uses a voice clip instead.
pub const BUNDLED_MOAN_CHANCE: u32 = 45;
/// Highest "Dirty Talk Frequency" level (0 = off).
pub const TALK_LEVEL_MAX: u32 = 4;
/// No phrase in the first seconds of a scene / position.
pub const TALK_WARMUP_MS: u64 = 6_000;

/// Pure: `(chance % per moan beat, pause after a phrase has ended before the next one, in ms)`
/// for a frequency level; `None` = dirty talk off. (Raised in v1.0.3: level 4 was 40 % with
/// 5.5 s from the START of a phrase, which left long stretches without one. The pause now
/// counts from the end of the phrase, so even the short pause of level 4 never cuts one off.)
pub const fn talk_params(level: u32) -> Option<(u32, u64)> {
    match level {
        0 => None,
        1 => Some((10, 18_000)),
        2 => Some((22, 9_000)),
        3 => Some((40, 5_000)),
        _ => Some((75, 2_000)),
    }
}
const DEFAULT_CLIP_MS: u64 = 2_500;
const DEFAULT_ORGASM_MS: u64 = 12_000;
const MAX_CLIP_MS: u64 = 75_000;

static VARIETY: AtomicBool = AtomicBool::new(true);
/// "Dirty Talk Frequency" 0..=4 (0 = off).
static TALK_LEVEL: AtomicU32 = AtomicU32::new(2);
/// Last non-zero level, restored when dirty talk is toggled back on in a scene.
static TALK_LEVEL_ON: AtomicU32 = AtomicU32::new(2);
/// "Companion Dirty Talk" 0..=4 (0 = off): how often a following partner talks in free roam.
static COMPANION_LEVEL: AtomicU32 = AtomicU32::new(2);
static JASON_VOICE: AtomicBool = AtomicBool::new(true);
/// The ped's own GTA VOFX moans (Jason + her) in the background. Off by default.
static NATIVE_MOANS: AtomicBool = AtomicBool::new(false);
/// "Secret Girl Voice" switch. Off by default.
static SECRET: AtomicBool = AtomicBool::new(false);
/// "Personal Naming" switch. Off by default.
static PERSONAL: AtomicBool = AtomicBool::new(false);
static VOLUME_PCT: AtomicU32 = AtomicU32::new(80);
static LAST_TALK_MS: AtomicU64 = AtomicU64::new(0);
/// `crate::now_ms()` until which a voice clip is still playing.
static BUSY_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static SETTINGS_LOADED: AtomicBool = AtomicBool::new(false);
static WARNED_EMPTY: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<State> = Mutex::new(State::new());

pub fn variety_enabled() -> bool {
    VARIETY.load(Ordering::Relaxed)
}
pub fn set_variety_enabled(on: bool) {
    VARIETY.store(on, Ordering::Relaxed);
}
/// Dirty talk frequency 0..=4 (0 = off).
pub fn talk_level() -> u32 {
    TALK_LEVEL.load(Ordering::Relaxed).min(TALK_LEVEL_MAX)
}
fn store_talk_level(level: u32) {
    let level = level.min(TALK_LEVEL_MAX);
    TALK_LEVEL.store(level, Ordering::Relaxed);
    if level > 0 {
        TALK_LEVEL_ON.store(level, Ordering::Relaxed);
    }
}
pub fn set_talk_level(level: u32) {
    store_talk_level(level);
    save_settings();
}
/// In-scene toggle: off <-> the last non-zero frequency. Returns the new level.
pub fn toggle_talk() -> u32 {
    let next = if talk_level() > 0 { 0 } else { TALK_LEVEL_ON.load(Ordering::Relaxed).clamp(1, TALK_LEVEL_MAX) };
    set_talk_level(next);
    next
}
/// Companion dirty talk frequency 0..=4 (0 = off).
pub fn companion_level() -> u32 {
    COMPANION_LEVEL.load(Ordering::Relaxed).min(TALK_LEVEL_MAX)
}
pub fn companion_choice_get() -> usize {
    companion_level() as usize
}
pub fn companion_choice_set(i: usize) {
    COMPANION_LEVEL.store((i as u32).min(TALK_LEVEL_MAX), Ordering::Relaxed);
    save_settings();
}
pub fn talk_choice_values() -> Vec<String> {
    ["0 (off)", "1 (rare)", "2 (normal)", "3 (often)", "4 (very often)"].iter().map(|s| (*s).to_owned()).collect()
}
pub fn talk_choice_get() -> usize {
    talk_level() as usize
}
pub fn talk_choice_set(i: usize) {
    set_talk_level(i as u32);
}
/// Jason's moans and sighs (native VOFX; only heard with "Native GTA Moans" on).
pub fn jason_voice_enabled() -> bool {
    JASON_VOICE.load(Ordering::Relaxed)
}
pub fn set_jason_voice_enabled(on: bool) {
    JASON_VOICE.store(on, Ordering::Relaxed);
}
/// The ped's own GTA moans in the background (Jason + her). Off = only voice clips are heard.
pub fn native_moans_enabled() -> bool {
    NATIVE_MOANS.load(Ordering::Relaxed)
}
pub fn set_native_moans_enabled(on: bool) {
    NATIVE_MOANS.store(on, Ordering::Relaxed);
}
pub fn volume_pct() -> u32 {
    VOLUME_PCT.load(Ordering::Relaxed)
}
pub fn secret_enabled() -> bool {
    SECRET.load(Ordering::Relaxed)
}

/// "Secret Girl Voice" switch. Turning it off while a secret voice speaks switches her right away to
/// a normal voice.
pub fn set_secret_enabled(on: bool) {
    SECRET.store(on, Ordering::Relaxed);
    leave_hidden_voice(VoiceKind::Secret, on);
}
pub fn personal_enabled() -> bool {
    PERSONAL.load(Ordering::Relaxed)
}
/// "Personal Naming" switch: offers the voices whose folder name contains "Personal" (she says
/// your name). Turning it off while such a voice speaks switches her to a normal voice.
pub fn set_personal_enabled(on: bool) {
    PERSONAL.store(on, Ordering::Relaxed);
    leave_hidden_voice(VoiceKind::Personal, on);
}

/// After a switch went off: if the scene's voice is of the now hidden `kind`, pick another one.
fn leave_hidden_voice(kind: VoiceKind, on: bool) {
    let mut cut = false;
    if let Ok(mut st) = STATE.lock() {
        let on_kind = st.scene_voice.and_then(|i| st.voices.get(i)).is_some_and(|v| v.kind == kind);
        if !on && on_kind {
            st.scene_voice = st.resolve();
            cut = true;
        }
    }
    if cut {
        stop();
    }
}

fn settings_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BBC_INTIMACY_VOICES_INI").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    crate::keybinds::ini_path().and_then(|p| p.parent().map(|d| d.join("intimacy-voices.ini")))
}

/// Pure parser for `intimacy-voices.ini` ->
/// `(volume %, partner voice name; "" = auto, talk level, companion talk level)`.
pub fn parse_settings(text: &str) -> (Option<u32>, Option<String>, Option<u32>, Option<u32>) {
    let (mut vol, mut voice, mut talk, mut companion) = (None, None, None, None);
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "volume" => vol = v.trim_end_matches('%').trim().parse::<u32>().ok().map(|n| n.min(100)),
            "partner_voice" => voice = Some(if v.eq_ignore_ascii_case("auto") { String::new() } else { v.to_owned() }),
            "talk_frequency" => talk = v.parse::<u32>().ok().map(|n| n.min(TALK_LEVEL_MAX)),
            "companion_talk" => companion = v.parse::<u32>().ok().map(|n| n.min(TALK_LEVEL_MAX)),
            _ => {}
        }
    }
    (vol, voice, talk, companion)
}

/// Loads `intimacy-voices.ini` and scans the voice folder once (called from `register_switches`).
pub fn load_settings() {
    if SETTINGS_LOADED.swap(true, Ordering::AcqRel) {
        return;
    }
    let text = settings_path().and_then(|p| std::fs::read_to_string(p).ok());
    let (vol, voice, talk, companion) = text.as_deref().map(parse_settings).unwrap_or((None, None, None, None));
    if let Some(v) = text.as_deref().and_then(parse_sound_volume) {
        crate::scene_sfx::set_volume_pct(v);
    }
    if let Some(v) = text.as_deref().and_then(parse_extra_orgasms) {
        EXTRA_ORGASM_LEVEL.store(v, Ordering::Relaxed);
    }
    // The two "420" selectors live in this file too (selectors are not kept by the mod host).
    if let Some(t) = text.as_deref() {
        crate::smoke::load_levels(t);
        // "Her Auto Orgasm" and "HUD Auto-Hide" (VISF+ 2.6.0) too.
        crate::climax::load_auto(t);
        crate::hud::load_auto_hide(t);
        // The flashlight's colour and power (VISF+ 3.0.4).
        crate::flashlight::load_settings(t);
    }
    if let Some(v) = text.as_deref().and_then(parse_extra_volume) {
        EXTRA_VOLUME_PCT.store(v, Ordering::Relaxed);
    }
    if let Some(v) = vol {
        VOLUME_PCT.store(v, Ordering::Relaxed);
    }
    if text.as_deref().is_some_and(|t| parse_settings_version(t) < 2) {
        // New default of this build, applied once to an older settings file.
        VOLUME_PCT.store(80, Ordering::Relaxed);
    }
    if let Some(c) = companion {
        COMPANION_LEVEL.store(c, Ordering::Relaxed);
    }
    if let Some(t) = talk {
        store_talk_level(t);
    }
    if let Ok(mut st) = STATE.lock() {
        if let Some(v) = voice {
            st.partner_voice = v;
        }
        st.rescan();
        let names: Vec<String> = st.voices.iter().map(|v| v.name.clone()).collect();
        if let Some(new) = replacement_for_retired(&st.partner_voice, &names) {
            tracing::info!("intimacy[voices]: partner voice '{}' is no longer shipped -> '{new}'", st.partner_voice);
            st.partner_voice = new;
        }
        tracing::info!(
            "intimacy[voices]: {} voice(s) in {}: {} | volume {}%, partner voice {}",
            st.voices.len(),
            st.dir.as_deref().map(|d| d.display().to_string()).unwrap_or_default(),
            st.voices.iter().map(|v| format!("{} ({} clips)", v.name, v.clip_count())).collect::<Vec<_>>().join(", "),
            volume_pct(),
            if st.partner_voice.is_empty() { "Auto" } else { &st.partner_voice }
        );
    }
    save_settings();
}

/// Version of the defaults in `intimacy-voices.ini`. A file written by an older build gets the
/// new defaults once (version 2: voice volume 80 %).
pub const SETTINGS_VERSION: u32 = 2;

/// Pure: `settings_version` from `intimacy-voices.ini` (0 = written before versions existed).
pub fn parse_settings_version(text: &str) -> u32 {
    text.lines()
        .find_map(|raw| {
            let (k, v) = raw.trim().split_once('=')?;
            k.trim().eq_ignore_ascii_case("settings_version").then(|| v.trim().parse::<u32>().ok()).flatten()
        })
        .unwrap_or(0)
}

/// Pure: the voice to use instead when the chosen partner voice was a pack that is no longer
/// shipped and is gone from the folder (`None` = keep the setting).
pub fn replacement_for_retired(setting: &str, names: &[String]) -> Option<String> {
    let new = match setting {
        "Madison (EN)" | "Mia (EN)" => "Jessica (EN)",
        _ => return None,
    };
    let has = |n: &str| names.iter().any(|x| x == n);
    (!has(setting) && has(new)).then(|| new.to_owned())
}

/// Pure: `sound_volume` (scene loops, %) from `intimacy-voices.ini`.
pub fn parse_sound_volume(text: &str) -> Option<u32> {
    text.lines().find_map(|raw| {
        let (k, v) = raw.trim().split_once('=')?;
        if !k.trim().eq_ignore_ascii_case("sound_volume") {
            return None;
        }
        v.trim().trim_end_matches('%').trim().parse::<u32>().ok().map(|n| n.min(100))
    })
}

pub fn save_settings() {
    let Some(path) = settings_path() else { return };
    let voice = STATE.lock().map(|st| st.partner_voice.clone()).unwrap_or_default();
    let text = format!(
        "; VISF+ voice settings (Pause Menu > Mod Settings > VISF+, or edit here).\r\n\
         ; volume = 0..100      partner_voice = auto | <name of a folder in mods\\intimacy\\voices>\r\n\
         ; talk_frequency = 0..4 (dirty talk in scenes: 0 off, 1 rare, 2 normal, 3 often, 4 very often)\r\n\
         ; companion_talk = 0..4 (dirty talk of a partner who follows you, on foot and in the car)\r\n\
         ; sound_volume = 0..100 (mouth and clapping loops under a scene)\r\n\
         ; extra_orgasms = 0..4 (orgasms of the extra girls next to a scene: 0 never, 1 rare, 4 very often)\r\n\
         ; extra_volume = 20 | 40 | 60 | 80 | 100 (how loud the extra girls are, in percent of volume)\r\n\
         ; smoke_amount = 0..3 (420: the smoke Jason breathes out: 0 off, 1 light, 2 normal, 3 thick)\r\n\
         ; smoke_high = 0..3 (420: the game's own intoxication from the joint: 0 off, 1 light, 2 medium, 3 strong)\r\n\
         ; smoke_fade = 0..2 (420: everything wears off within 0 = 30 s, 1 = 45 s, 2 = 60 s after the joint is put away)\r\n\
         ; smoke_screen = 0..3 (420: the mod's screen effects while high: 0 off, 1 light, 2 medium, 3 strong)\r\n\
         ; smoke_colours = 0..3 (420: their colours: 0 rainbow, 1 green haze, 2 purple haze, 3 warm glow)\r\n\
         ; her_orgasms = 0..4 (the woman of a scene comes by herself: 0 off, about every 1 = 1 min, 2 = 2 min, 3 = 5 min, 4 = 8 min)\r\n\
         ; hud_auto_hide = 0..3 (the scene panel goes away after the last change: 0 never, 1 = 2 s, 2 = 4 s, 3 = 10 s)\r\n\
         ; flashlight_warmth = 0..3 (scene flashlight colour: 0 neutral 5000 K, 1 warm 3500 K, 2 very warm 2700 K, 3 cool 6500 K)\r\n\
         ; flashlight_power = 0..2 (scene flashlight strength: 0 low, 1 normal, 2 high)\r\n\r\n\
         volume = {}\r\npartner_voice = {}\r\ntalk_frequency = {}\r\ncompanion_talk = {}\r\nsound_volume = {}\r\nextra_orgasms = {}\r\nextra_volume = {}\r\nsmoke_amount = {}\r\nsmoke_high = {}\r\nsmoke_fade = {}\r\nsmoke_screen = {}\r\nsmoke_colours = {}\r\nher_orgasms = {}\r\nhud_auto_hide = {}\r\nflashlight_warmth = {}\r\nflashlight_power = {}\r\nsettings_version = {}\r\n",
        volume_pct(),
        if voice.is_empty() { "auto" } else { &voice },
        talk_level(),
        companion_level(),
        crate::scene_sfx::volume_pct(),
        extra_orgasm_level(),
        extra_volume_pct(),
        crate::smoke::smoke_amount(),
        crate::smoke::high_setting(),
        crate::smoke::fade_setting(),
        crate::smoke::screen_setting(),
        crate::smoke::colour_setting(),
        crate::climax::auto_setting(),
        crate::hud::auto_hide_setting(),
        crate::flashlight::warmth(),
        crate::flashlight::power(),
        SETTINGS_VERSION
    );
    if let Err(e) = std::fs::write(&path, text) {
        tracing::warn!("intimacy[voices]: could not write {}: {e}", path.display());
    }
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
        save_settings();
    }
}

const AUTO_LABEL: &str = "Auto (fixed per woman)";

pub fn voice_choice_values() -> Vec<String> {
    let Ok(st) = STATE.lock() else { return vec![AUTO_LABEL.to_owned()] };
    std::iter::once(AUTO_LABEL.to_owned()).chain(st.offered().into_iter().map(|i| st.voices[i].name.clone())).collect()
}
pub fn voice_choice_get() -> usize {
    let Ok(st) = STATE.lock() else { return 0 };
    if st.partner_voice.is_empty() {
        return 0;
    }
    st.offered().iter().position(|&i| st.voices[i].name.eq_ignore_ascii_case(&st.partner_voice)).map_or(0, |p| p + 1)
}
pub fn voice_choice_set(i: usize) {
    let mut changed = false;
    if let Ok(mut st) = STATE.lock() {
        let value = match i {
            0 => Some(String::new()),
            n => st.offered().get(n - 1).map(|&v| st.voices[v].name.clone()),
        };
        if let Some(v) = value {
            st.partner_voice = v;
            changed = true;
        }
    }
    if changed {
        save_settings();
    }
}

// ============================================================================
// Voice Library
// ============================================================================

/// Random no-repeat order over a pool of clip files.
#[derive(Default)]
struct Bag {
    pool: Vec<PathBuf>,
    order: Vec<usize>,
    last: Option<usize>,
}

impl Bag {
    fn next_index(&mut self, rng: &mut u64) -> Option<usize> {
        if self.pool.is_empty() {
            return None;
        }
        if self.order.is_empty() {
            self.order = (0..self.pool.len()).collect();
            for i in (1..self.order.len()).rev() {
                let j = (next_rand(rng) as usize) % (i + 1);
                self.order.swap(i, j);
            }
            // `order` is consumed from the back: never start a round with the clip that just played.
            if self.order.len() > 1 && self.order.last().copied() == self.last {
                let n = self.order.len();
                self.order.swap(n - 1, 0);
            }
        }
        let idx = self.order.pop()?;
        self.last = Some(idx);
        Some(idx)
    }

    fn next(&mut self, rng: &mut u64) -> Option<PathBuf> {
        self.next_index(rng).and_then(|i| self.pool.get(i).cloned())
    }
}

pub struct VoiceSet {
    pub name: String,
    pub kind: VoiceKind,
    bags: [Bag; Cat::COUNT],
}

impl VoiceSet {
    #[cfg(test)]
    pub fn count(&self, cat: Cat) -> usize {
        self.bags[cat.idx()].pool.len()
    }
    pub fn clip_count(&self) -> usize {
        self.bags.iter().map(|b| b.pool.len()).sum()
    }
    #[cfg(test)]
    pub fn clips(&self, cat: Cat) -> &[PathBuf] {
        &self.bags[cat.idx()].pool
    }
    fn same_files(&self, other: &VoiceSet) -> bool {
        self.name == other.name && self.bags.iter().zip(&other.bags).all(|(a, b)| a.pool == b.pool)
    }
}

fn is_wav(p: &Path) -> bool {
    p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

fn list_wavs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| is_wav(p)).collect();
    v.sort();
    v
}

/// Pure-ish: every sub-folder of `dir` with at least one clip: normal voices (A-Z), then secret,
/// then personal ones.
pub fn scan_voices(dir: &Path) -> Vec<VoiceSet> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<VoiceSet> = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
        let mut bags: [Bag; Cat::COUNT] = Default::default();
        for cat in Cat::ALL {
            let sub = cat.rel_dir().iter().fold(path.clone(), |p, s| p.join(s));
            bags[cat.idx()].pool = list_wavs(&sub);
        }
        let set = VoiceSet { kind: VoiceKind::of(&name), name, bags };
        if set.clip_count() > 0 {
            out.push(set);
        }
    }
    out.sort_by(|a, b| (a.kind, a.name.to_ascii_lowercase()).cmp(&(b.kind, b.name.to_ascii_lowercase())));
    out
}

/// `<root>\mods\intimacy\voices` (sibling of the active `packs` folder).
pub fn voices_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("BBC_INTIMACY_VOICES").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    crate::pack::packs_dir()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .or_else(|| crate::pack::expected_packs_dir_hint().parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("voices")
}

/// Pure: indices of the voices on offer (secret / personal ones only with their switch on).
pub fn allowed_voices(kinds: &[VoiceKind], secret_on: bool, personal_on: bool) -> Vec<usize> {
    kinds
        .iter()
        .enumerate()
        .filter(|&(_, &k)| match k {
            VoiceKind::Normal => true,
            VoiceKind::Secret => secret_on,
            VoiceKind::Personal => personal_on,
            VoiceKind::Generic => false,
        })
        .map(|(i, _)| i)
        .collect()
}

/// Pure: voice for a scene among the `allowed` ones. `setting` "" = Auto (stable per partner
/// model); a name picks that voice (falls back to Auto when it is not on offer).
pub fn resolve_voice(setting: &str, names: &[&str], partner_model_key: u64, allowed: &[usize]) -> Option<usize> {
    if allowed.is_empty() {
        return None;
    }
    if !setting.is_empty() {
        if let Some(&i) = allowed.iter().find(|&&i| names.get(i).is_some_and(|n| n.eq_ignore_ascii_case(setting))) {
            return Some(i);
        }
    }
    let h = partner_model_key ^ (partner_model_key >> 29) ^ (partner_model_key >> 47);
    Some(allowed[(h % allowed.len() as u64) as usize])
}

/// Pure: the first voice on offer whose folder name contains `needle` (case ignored), in the
/// order the folders are offered (A-Z, as in the voices folder).
pub fn first_voice_containing(names: &[&str], offered: &[usize], needle: &str) -> Option<usize> {
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    offered.iter().copied().find(|&i| names.get(i).is_some_and(|n| n.to_lowercase().contains(&needle)))
}

/// Pure: the Partner Voice setting after a booking, and what to remember for the next one.
/// `remembered` = `(setting before, setting a booking put in)` from an earlier booking.
/// - `wanted` = `Some(name)` (Vicki booked, her folder found): the setting becomes `name`; the
///   setting from before the first such booking is kept for later.
/// - `wanted` = `None` (another girl): a setting a booking put in goes back to what it was
///   before, unless it was changed by hand since.
pub fn booking_voice_setting(current: &str, remembered: Option<&(String, String)>, wanted: Option<&str>) -> (String, Option<(String, String)>) {
    let untouched = remembered.is_some_and(|(_, set)| set.eq_ignore_ascii_case(current));
    match wanted {
        Some(name) => {
            let before = if untouched { remembered.map(|(b, _)| b.clone()).unwrap_or_default() } else { current.to_owned() };
            (name.to_owned(), Some((before, name.to_owned())))
        }
        None if untouched => (remembered.map(|(b, _)| b.clone()).unwrap_or_default(), None),
        None => (current.to_owned(), None),
    }
}

/// The folder-name parts that pick a girl's voice by themselves: Vicki's and Lucia's.
pub const VICKI_VOICE_NEEDLE: &str = "vicki";
pub const LUCIA_VOICE_NEEDLE: &str = "lucia";

/// Pure: the folder-name part of the voice a girl brings along, if she has one of her own:
/// Vicki ("vicki") and Lucia ("lucia"), told by her name or by her model.
pub fn own_voice_needle(display_name: &str, model_key: u64) -> Option<&'static str> {
    // By her whole name only (VISF+ 2.6.3): "Vicki's Mother" is not Vicki. Lucia's twin has
    // Lucia's model, so she is Lucia's by the model.
    let name = display_name.trim().to_lowercase();
    if model_key == crate::rva::VICKI_MODEL_KEY || name == VICKI_VOICE_NEEDLE {
        Some(VICKI_VOICE_NEEDLE)
    } else if model_key == crate::rva::LUCIA_MODEL_KEY || name == LUCIA_VOICE_NEEDLE {
        Some(LUCIA_VOICE_NEEDLE)
    } else {
        None
    }
}

/// A girl was booked in the app. For a girl with a voice of her own (`needle`: Vicki, Lucia) the
/// Partner Voice becomes the first voice folder with that in its name; for anyone else a voice
/// such a booking put in goes back to the setting from before. Returns a text for the player
/// when the voice was set.
pub fn on_booking(display_name: &str, needle: Option<&'static str>) -> Option<String> {
    voice_for_girl(display_name, needle, "booked")
}

/// The scene's woman was turned into another girl (`partner_swap`). Vicki and Lucia get the
/// first voice folder with their name in it, at once in the running scene; anyone else gives a
/// voice that was put in this way back to the setting from before. Returns a text for the
/// player when the voice was set.
pub fn on_partner_look(display_name: &str, needle: Option<&'static str>) -> Option<String> {
    voice_for_girl(display_name, needle, "is the scene's woman now")
}

fn voice_for_girl(display_name: &str, needle: Option<&'static str>, why: &str) -> Option<String> {
    let mut changed = false;
    let mut said = None;
    if let Ok(mut st) = STATE.lock() {
        st.rescan();
        let wanted = needle.and_then(|needle| {
            let names: Vec<&str> = st.voices.iter().map(|v| v.name.as_str()).collect();
            first_voice_containing(&names, &st.offered(), needle).map(|i| names[i].to_owned())
        });
        if let (Some(needle), None) = (needle, wanted.as_ref()) {
            tracing::info!("intimacy[voices]: '{display_name}' {why}; no voice folder with '{needle}' in its name, voice left as it is");
        }
        let (setting, remember) = booking_voice_setting(&st.partner_voice, st.booking_voice.as_ref(), wanted.as_deref());
        if setting != st.partner_voice {
            tracing::info!(
                "intimacy[voices]: '{display_name}' {why}: partner voice '{}' -> '{}'",
                if st.partner_voice.is_empty() { AUTO_LABEL } else { st.partner_voice.as_str() },
                if setting.is_empty() { AUTO_LABEL } else { setting.as_str() }
            );
            st.partner_voice = setting;
            // A scene that runs hears the new voice from its next clip on.
            if st.scene_voice.is_some() {
                st.scene_voice = st.resolve();
            }
            changed = true;
        }
        if let Some(name) = wanted {
            said = Some(format!("{display_name}: voice {name}"));
        }
        st.booking_voice = remember;
    }
    if changed {
        save_settings();
    }
    said
}

/// Pure: next voice after `cur` among the `allowed` ones (wraps around).
pub fn next_voice(cur: Option<usize>, allowed: &[usize]) -> Option<usize> {
    if allowed.is_empty() {
        return None;
    }
    Some(match cur.and_then(|c| allowed.iter().position(|&v| v == c)) {
        Some(i) => allowed[(i + 1) % allowed.len()],
        None => allowed[0],
    })
}

struct State {
    dir: Option<PathBuf>,
    voices: Vec<VoiceSet>,
    rng: u64,
    /// Chosen Partner Voice (folder name); empty = Auto.
    partner_voice: String,
    scene_voice: Option<usize>,
    scene_key: u64,
    /// `(Partner Voice before, Partner Voice a Vicki booking put in)`; `None` = no booking changed it.
    booking_voice: Option<(String, String)>,
}

impl State {
    const fn new() -> Self {
        Self {
            dir: None,
            voices: Vec::new(),
            rng: 0x2545_F491_4F6C_DD1D,
            partner_voice: String::new(),
            scene_voice: None,
            scene_key: 0,
            booking_voice: None,
        }
    }

    fn offered(&self) -> Vec<usize> {
        let kinds: Vec<VoiceKind> = self.voices.iter().map(|v| v.kind).collect();
        allowed_voices(&kinds, secret_enabled(), personal_enabled())
    }

    fn resolve(&self) -> Option<usize> {
        let names: Vec<&str> = self.voices.iter().map(|v| v.name.as_str()).collect();
        resolve_voice(&self.partner_voice, &names, self.scene_key, &self.offered())
    }

    /// Re-reads the voice folder; keeps the shuffle state when nothing changed on disk.
    fn rescan(&mut self) {
        let dir = voices_dir();
        let scanned = scan_voices(&dir);
        let same = self.dir.as_deref() == Some(dir.as_path())
            && self.voices.len() == scanned.len()
            && self.voices.iter().zip(&scanned).all(|(a, b)| a.same_files(b));
        if !same {
            let current = self.scene_voice.and_then(|i| self.voices.get(i)).map(|v| v.name.clone());
            self.voices = scanned;
            self.scene_voice = current.and_then(|n| self.voices.iter().position(|v| v.name == n));
            self.dir = Some(dir);
        }
        self.rng ^= crate::now_ms().wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn pick(&mut self, cats: &[Cat]) -> Option<PathBuf> {
        let v = self.scene_voice.or_else(|| self.resolve())?;
        let mut rng = self.rng;
        let out = cats.iter().find_map(|c| self.voices.get_mut(v)?.bags[c.idx()].next(&mut rng));
        self.rng = rng;
        out
    }
}

#[inline]
fn next_rand(rng: &mut u64) -> u32 {
    *rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*rng >> 33) as u32
}

/// Scene start: rescans the folder, picks the partner's voice and resets phrase timing.
pub fn begin_scene(partner_ped: usize, now_ms: u64) {
    let key = crate::rva::entity_model_key64_and_aabb(partner_ped)
        .map(|(k, _, _)| k)
        .or_else(|| crate::rva::ped_model_number(partner_ped).map(u64::from))
        .unwrap_or(0);
    // A companion line from free roam never runs into the scene.
    stop();
    let mut empty = false;
    if let Ok(mut st) = STATE.lock() {
        st.rescan();
        st.scene_key = key;
        st.scene_voice = st.resolve();
        empty = st.scene_voice.is_none();
        tracing::info!(
            "intimacy[voices]: scene voice = {} of {} voice(s) (model {key:#018x})",
            st.scene_voice.and_then(|i| st.voices.get(i)).map_or("none", |v| v.name.as_str()),
            st.voices.len()
        );
    }
    LAST_TALK_MS.store(talk_clock_for_warmup(now_ms, talk_params(talk_level()).map_or(TALK_WARMUP_MS, |(_, c)| c)), Ordering::Relaxed);
    BUSY_UNTIL_MS.store(0, Ordering::Relaxed);
    if empty && !WARNED_EMPTY.swap(true, Ordering::Relaxed) {
        crate::undress::request_toast("VOICES", "No voice files found in mods\\intimacy\\voices - run Install.bat again.", 6.0);
    }
}

/// Pure: the "last phrase ended" time that lets the next phrase come `TALK_WARMUP_MS` from
/// `now_ms`, whatever the level's own pause is (shorter or longer than the warm-up).
pub fn talk_clock_for_warmup(now_ms: u64, cooldown_ms: u64) -> u64 {
    (now_ms + TALK_WARMUP_MS).saturating_sub(cooldown_ms)
}

/// Position change: no phrase right away in the new position.
pub fn on_stage_change(now_ms: u64) {
    let cooldown = talk_params(talk_level()).map_or(TALK_WARMUP_MS, |(_, c)| c);
    LAST_TALK_MS.store(talk_clock_for_warmup(now_ms, cooldown), Ordering::Relaxed);
}

/// Name of the voice the current scene uses ("-" when no voice files exist).
pub fn scene_voice_name() -> String {
    STATE
        .lock()
        .ok()
        .and_then(|st| st.scene_voice.and_then(|i| st.voices.get(i)).map(|v| v.name.clone()))
        .unwrap_or_else(|| "-".to_owned())
}

/// Name of the voice a partner would speak with (free roam HUD); "-" when no voice files exist.
pub fn voice_name_for(partner_ped: usize) -> String {
    let key = crate::rva::entity_model_key64_and_aabb(partner_ped)
        .map(|(k, _, _)| k)
        .or_else(|| crate::rva::ped_model_number(partner_ped).map(u64::from))
        .unwrap_or(0);
    let Ok(st) = STATE.lock() else { return "-".to_owned() };
    let names: Vec<&str> = st.voices.iter().map(|v| v.name.as_str()).collect();
    resolve_voice(&st.partner_voice, &names, key, &st.offered())
        .and_then(|i| st.voices.get(i))
        .map_or_else(|| "-".to_owned(), |v| v.name.clone())
}

/// Per-pair selection. Never changes the player's voice choice or the partner audio device.
pub fn pair_voice(cur: Option<usize>, slot: usize, cycle: bool) -> (Option<usize>, String) {
    let Ok(st) = STATE.lock() else { return (None, "-".into()) };
    let allowed = st.offered();
    let idx = if cycle { next_voice(cur, &allowed) } else {
        cur.filter(|i| allowed.contains(i)).or_else(|| extra_voice(st.scene_voice.or_else(|| st.resolve()), &allowed, slot))
    };
    (idx, idx.and_then(|i| st.voices.get(i)).map_or_else(|| "-".into(), |v| v.name.clone()))
}

pub fn pair_clip(idx: usize, mood: usize, speed: f32, climax: Option<bool>) -> Option<PathBuf> {
    let mut st = STATE.lock().ok()?;
    if !st.offered().contains(&idx) { return None }
    let cats = Cat::moans_for(mood, speed);
    let pool: &[Cat] = match climax {
        Some(true) => &[Cat::LongOrgasm, Cat::Orgasm],
        Some(false) => &[Cat::Orgasm],
        None => &cats,
    };
    let mut rng = st.rng;
    let out = pool.iter().find_map(|c| st.voices.get_mut(idx)?.bags[c.idx()].next(&mut rng));
    st.rng = rng;
    out
}

/// In-scene voice cycling: switches her to the next voice right away (the current clip is cut) and
/// keeps it as the chosen Partner Voice. Returns the new voice's name.
pub fn cycle_voice() -> String {
    let mut name = "-".to_owned();
    if let Ok(mut st) = STATE.lock() {
        let next = next_voice(st.scene_voice, &st.offered());
        st.scene_voice = next;
        if let Some(v) = next.and_then(|i| st.voices.get(i)) {
            name = v.name.clone();
            st.partner_voice = v.name.clone();
        }
    }
    save_settings();
    stop();
    name
}

/// Pure: the moan folders for the extra girl who pleasures herself next to the scene. She follows
/// the scene's mood and pace, but her mouth is free: in an oral position she gets the moans of
/// the pace instead of the muffled oral ones.
pub fn extra_moans_for(mood_idx: usize, speed: f32) -> [Cat; 5] {
    Cat::moans_for(if mood_idx == 1 { 2 } else { mood_idx }, speed)
}

/// Pure: the voice of extra girl number `slot` (0, 1, 2): the offered voices in turn, starting
/// after the scene partner's, so the women next to each other sound different as far as there
/// are voices; with fewer voices than women they come round again (`extra_pitch` tells those apart).
pub fn extra_voice(scene_voice: Option<usize>, allowed: &[usize], slot: usize) -> Option<usize> {
    if allowed.is_empty() {
        return None;
    }
    let start = scene_voice.and_then(|c| allowed.iter().position(|&v| v == c)).map_or(0, |i| i + 1);
    Some(allowed[(start + slot) % allowed.len()])
}

/// Playback speed of each extra girl's clips: a little higher or lower than recorded, and never
/// 1.0, so a girl who shares a voice pack with the partner (or with another girl) still has a
/// voice of her own.
pub const EXTRA_PITCH: [f32; 3] = [1.04, 0.95, 1.09];

/// Pure: `EXTRA_PITCH` of a slot (slots beyond the third come round again).
pub const fn extra_pitch(slot: usize) -> f32 {
    EXTRA_PITCH[slot % EXTRA_PITCH.len()]
}

/// Pure: the index of the extra girls' own voice among `voices` given as `(kind, clips in the
/// wanted folders)`: the `generic` folder, if it has such clips.
pub fn generic_voice_index(voices: &[(VoiceKind, usize)]) -> Option<usize> {
    voices.iter().position(|&(kind, clips)| kind == VoiceKind::Generic && clips > 0)
}

impl State {
    /// The `generic` voice, if its folder has a clip in one of `cats`.
    fn generic_with(&self, cats: &[Cat]) -> Option<usize> {
        let list: Vec<(VoiceKind, usize)> =
            self.voices.iter().map(|v| (v.kind, cats.iter().map(|c| v.bags[c.idx()].pool.len()).sum())).collect();
        generic_voice_index(&list)
    }
}

/// A moan clip for extra girl `slot`: only wordless `moans\...` clips, never phrases. With a
/// `voices\generic` folder that has moans, ONLY its clips are used (the folder of the scene's
/// pace first, then any other moan folder it has); without one, the offered voices in turn
/// (`extra_voice`). `None` when there is no voice folder.
pub fn pick_extra_moan(slot: usize, mood_idx: usize, speed: f32) -> Option<PathBuf> {
    let mut st = STATE.lock().ok()?;
    let cats = extra_moans_for(mood_idx, speed);
    let v = match st.generic_with(&cats) {
        Some(g) => g,
        None => {
            let scene = st.scene_voice.or_else(|| st.resolve());
            extra_voice(scene, &st.offered(), slot)?
        }
    };
    let mut rng = st.rng;
    let out = cats.iter().find_map(|c| st.voices.get_mut(v)?.bags[c.idx()].next(&mut rng));
    st.rng = rng;
    out
}

/// An orgasm clip for an extra girl: from `voices\generic\orgasm` if that folder has clips,
/// else from the voice pack the scene uses right now. Her own pitch makes it hers.
pub fn pick_extra_orgasm() -> Option<PathBuf> {
    {
        let mut st = STATE.lock().ok()?;
        if let Some(g) = st.generic_with(&[Cat::Orgasm]) {
            let mut rng = st.rng;
            let out = st.voices.get_mut(g).and_then(|v| v.bags[Cat::Orgasm.idx()].next(&mut rng));
            st.rng = rng;
            return out;
        }
    }
    pick(&[Cat::Orgasm])
}

/// A line for a guest dancer of a cleared club: from `voices\generic\chatter\general`. `None`
/// when that folder has no clip (she then dances without a word).
pub fn pick_extra_chatter() -> Option<PathBuf> {
    let mut st = STATE.lock().ok()?;
    let g = st.generic_with(&[Cat::ChatGeneral])?;
    let mut rng = st.rng;
    let out = st.voices.get_mut(g).and_then(|v| v.bags[Cat::ChatGeneral.idx()].next(&mut rng));
    st.rng = rng;
    out
}

/// Name of extra girl `slot`'s voice in the running scene ("-" when there is none).
pub fn extra_voice_name(slot: usize) -> String {
    STATE
        .lock()
        .ok()
        .and_then(|st| {
            if let Some(g) = st.generic_with(&extra_moans_for(2, 1.0)) {
                return st.voices.get(g).map(|v| v.name.clone());
            }
            let scene = st.scene_voice.or_else(|| st.resolve());
            extra_voice(scene, &st.offered(), slot).and_then(|i| st.voices.get(i)).map(|v| v.name.clone())
        })
        .unwrap_or_else(|| "-".to_owned())
}

/// How loud the extra girls are, in percent of the voice volume. Mod menu "Extra Girl Volume".
pub const EXTRA_VOLUME_STEPS: [u32; 5] = [20, 40, 60, 80, 100];
pub const EXTRA_VOLUME_DEFAULT: u32 = 40;
static EXTRA_VOLUME_PCT: AtomicU32 = AtomicU32::new(EXTRA_VOLUME_DEFAULT);

pub fn extra_volume_pct() -> u32 {
    EXTRA_VOLUME_PCT.load(Ordering::Relaxed).clamp(0, 100)
}
pub fn extra_volume_choice_values() -> Vec<String> {
    EXTRA_VOLUME_STEPS.iter().map(|s| format!("{s}%")).collect()
}
pub fn extra_volume_choice_get() -> usize {
    nearest_step(&EXTRA_VOLUME_STEPS, extra_volume_pct())
}
pub fn extra_volume_choice_set(i: usize) {
    EXTRA_VOLUME_PCT.store(EXTRA_VOLUME_STEPS[i.min(EXTRA_VOLUME_STEPS.len() - 1)], Ordering::Relaxed);
    save_settings();
}

/// Pure: the index of the step nearest to `value` (the lower one on a tie).
pub fn nearest_step(steps: &[u32], value: u32) -> usize {
    (0..steps.len()).min_by_key(|&i| (steps[i].abs_diff(value), i)).unwrap_or(0)
}

/// Pure: `extra_volume` (percent of the voice volume) from `intimacy-voices.ini`.
pub fn parse_extra_volume(text: &str) -> Option<u32> {
    text.lines().find_map(|raw| {
        let (k, v) = raw.trim().split_once('=')?;
        if !k.trim().eq_ignore_ascii_case("extra_volume") {
            return None;
        }
        v.trim().trim_end_matches('%').trim().parse::<u32>().ok().map(|n| n.min(100))
    })
}

/// How often an extra girl has an orgasm of her own during a scene, 0..=4 (0 = never). Mod menu
/// "Extra Girl Orgasms"; default 1 (rare).
static EXTRA_ORGASM_LEVEL: AtomicU32 = AtomicU32::new(1);

pub fn extra_orgasm_level() -> u32 {
    EXTRA_ORGASM_LEVEL.load(Ordering::Relaxed).min(TALK_LEVEL_MAX)
}
pub fn extra_orgasm_choice_values() -> Vec<String> {
    ["0 (off)", "1 (rare)", "2 (sometimes)", "3 (often)", "4 (very often)"].iter().map(|s| (*s).to_owned()).collect()
}
pub fn extra_orgasm_choice_get() -> usize {
    extra_orgasm_level() as usize
}
pub fn extra_orgasm_choice_set(i: usize) {
    EXTRA_ORGASM_LEVEL.store((i as u32).min(TALK_LEVEL_MAX), Ordering::Relaxed);
    save_settings();
}

/// Pure: about how long (ms) one extra girl goes between two orgasms at a level; `None` = never.
pub const fn extra_orgasm_interval_ms(level: u32) -> Option<u64> {
    match level {
        1 => Some(240_000),
        2 => Some(120_000),
        3 => Some(60_000),
        4 => Some(30_000),
        _ => None,
    }
}

/// Pure: `extra_orgasms` (0..4) from `intimacy-voices.ini`.
pub fn parse_extra_orgasms(text: &str) -> Option<u32> {
    text.lines().find_map(|raw| {
        let (k, v) = raw.trim().split_once('=')?;
        if !k.trim().eq_ignore_ascii_case("extra_orgasms") {
            return None;
        }
        v.trim().parse::<u32>().ok().map(|n| n.min(TALK_LEVEL_MAX))
    })
}

/// Pause (ms range) after one of her moans before the next beat, per mood, when the native moans
/// are off: short breaths when it gets fast, longer pauses in foreplay.
pub const fn rest_gap_range(mood_idx: usize) -> (u64, u64) {
    match mood_idx {
        0 => (900, 2_200),
        1 => (600, 1_500),
        3 => (250, 800),
        _ => (700, 1_800),
    }
}

/// Pure: may she say a phrase now, at dirty talk frequency `level`?
pub fn decide_talk(level: u32, mood_idx: usize, since_last_ms: u64, roll: u32) -> bool {
    match talk_params(level) {
        Some((chance, cooldown)) => Cat::talk_for_mood(mood_idx).is_some() && since_last_ms >= cooldown && roll < chance,
        None => false,
    }
}

/// Pure: with the native moans on, should this moan beat use a voice clip?
pub fn decide_bundled_moan(variety: bool, roll: u32) -> bool {
    variety && roll < BUNDLED_MOAN_CHANCE
}

/// True while a voice clip is still playing (her next beat waits for it).
pub fn is_busy(now_ms: u64) -> bool {
    BUSY_UNTIL_MS.load(Ordering::Relaxed) > now_ms
}

fn pick(cats: &[Cat]) -> Option<PathBuf> {
    STATE.lock().ok()?.pick(cats)
}

fn play(path: PathBuf, default_ms: u64, now_ms: u64) -> u64 {
    play_at_least(path, default_ms, now_ms, 0.0)
}

/// `play`, with the distance factor never below `min_gain`.
fn play_at_least(path: PathBuf, default_ms: u64, now_ms: u64, min_gain: f32) -> u64 {
    let ms = clip_duration_ms(&path).filter(|&m| m > 0).unwrap_or(default_ms).min(MAX_CLIP_MS);
    BUSY_UNTIL_MS.store(now_ms + ms + 40, Ordering::Relaxed);
    if let Ok(mut last) = LAST_CLIP.lock() {
        *last = relative_clip_name(&path);
    }
    // Her distance to the camera right now sets the level of the whole clip.
    let gain = crate::listener::gain().max(min_gain);
    send(Cmd::Play(path, crate::listener::apply_to_pct(volume_pct(), gain)));
    ms
}

/// The clip that plays now or played last, e.g. `Roxy (EN)\phrases\sex\05.wav`.
static LAST_CLIP: Mutex<String> = Mutex::new(String::new());

pub fn last_clip() -> String {
    LAST_CLIP.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Pure: a clip's path from its voice folder on (`<Girl>\...\file.wav`): everything after the
/// last `voices` folder in the path, else the file name.
pub fn relative_clip_name(path: &Path) -> String {
    let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    match parts.iter().rposition(|p| p.eq_ignore_ascii_case("voices")) {
        Some(i) if i + 1 < parts.len() => parts[i + 1..].join("\\"),
        _ => parts.last().cloned().unwrap_or_default(),
    }
}

/// Her moan beat: maybe a phrase, else a moan clip (always when the native moans are off,
/// otherwise `BUNDLED_MOAN_CHANCE`). Returns `true` if a clip started.
pub fn try_female_beat(mood_idx: usize, speed: f32, talk_roll: u32, moan_roll: u32, native: bool, now_ms: u64) -> bool {
    if !may_speak_now(crate::climax::is_active(), is_paused()) {
        return false;
    }
    let since = now_ms.saturating_sub(LAST_TALK_MS.load(Ordering::Relaxed));
    let mut phrase_over_moans = false;
    if decide_talk(talk_level(), mood_idx, since, talk_roll) {
        if let Some(clip) = Cat::talk_for_mood(mood_idx).and_then(|c| pick(&[c])) {
            // The pause to the next phrase counts from this one's end.
            let clip_ms = clip_duration_ms(&clip).filter(|&m| m > 0).unwrap_or(DEFAULT_CLIP_MS).min(MAX_CLIP_MS);
            LAST_TALK_MS.store(now_ms + clip_ms, Ordering::Relaxed);
            if !phrase_overlay_enabled() {
                play(clip, DEFAULT_CLIP_MS, now_ms);
                return true;
            }
            // On top of the moans: the phrase goes to its own mixer channel and the moan beat
            // carries on below.
            tracing::debug!("intimacy[voices]: phrase over moans: {}", relative_clip_name(&clip));
            crate::scene_sfx::play_once_file(
                crate::scene_sfx::CH_PHRASE,
                clip,
                overlay_phrase_gain(volume_pct(), crate::listener::gain()),
                1.0,
            );
            phrase_over_moans = true;
        }
    }
    if !native || decide_bundled_moan(variety_enabled(), moan_roll) {
        if let Some(clip) = pick(&Cat::moans_for(mood_idx, speed)) {
            play(clip, DEFAULT_CLIP_MS, now_ms);
            return true;
        }
    }
    phrase_over_moans
}

/// Pure: during an orgasm nothing but her orgasm clip is played: no moan clips, no phrases, no
/// companion chatter (each of them would also cut the orgasm clip off). In the pause menu and
/// on the map nothing is played at all.
pub const fn may_speak_now(orgasm_running: bool, paused: bool) -> bool {
    !orgasm_running && !paused
}

/// A normal orgasm becomes a double orgasm this often (percent): two different orgasm clips of
/// her voice, one after the other.
pub const DOUBLE_ORGASM_CHANCE_PCT: u32 = 25;
/// The breath between the two clips of a double orgasm.
pub const DOUBLE_ORGASM_GAP_MS: u64 = 250;
static LAST_ORGASM_DOUBLE: AtomicBool = AtomicBool::new(false);

/// Pure: does this orgasm become a double one? `first_ms` / `second_ms`: the lengths of the two
/// clips (`None`: her voice has no second, different clip). Both must fit into the longest
/// orgasm the scene plays (`max_total_ms`, with its 3 s of afterglow).
pub fn decide_double_orgasm(roll: u32, first_ms: u64, second_ms: Option<u64>, max_total_ms: u64) -> bool {
    let Some(second_ms) = second_ms else { return false };
    roll % 100 < DOUBLE_ORGASM_CHANCE_PCT && first_ms + DOUBLE_ORGASM_GAP_MS + second_ms + 3_000 <= max_total_ms
}

/// Was the orgasm that started last a double one?
pub fn last_orgasm_was_double() -> bool {
    LAST_ORGASM_DOUBLE.load(Ordering::Relaxed)
}

/// Orgasm: starts a random orgasm clip of her voice, with `DOUBLE_ORGASM_CHANCE_PCT` a second,
/// different one right after it; returns the length of what plays (ms).
pub fn play_orgasm(now_ms: u64) -> Option<u64> {
    let first = pick(&[Cat::Orgasm])?;
    LAST_TALK_MS.store(now_ms, Ordering::Relaxed);
    LAST_ORGASM_DOUBLE.store(false, Ordering::Relaxed);
    stop_overlay_phrase();
    let roll = STATE.lock().map(|mut st| next_rand(&mut st.rng)).unwrap_or(u32::MAX);
    if roll % 100 < DOUBLE_ORGASM_CHANCE_PCT {
        // The clips are drawn without repeats, so the next one is another clip unless the
        // folder holds just one.
        let second = pick(&[Cat::Orgasm]).filter(|s| *s != first);
        let len = |p: &Path, default_ms: u64| clip_duration_ms(p).filter(|&m| m > 0).unwrap_or(default_ms);
        let first_ms = len(&first, DEFAULT_ORGASM_MS);
        let second_ms = second.as_deref().map(|p| len(p, DEFAULT_ORGASM_MS));
        if let (true, Some(second), Some(second_ms)) =
            (decide_double_orgasm(roll, first_ms, second_ms, crate::climax::MAX_TOTAL_MS.min(MAX_CLIP_MS)), second, second_ms)
        {
            let ms = first_ms + DOUBLE_ORGASM_GAP_MS + second_ms;
            BUSY_UNTIL_MS.store(now_ms + ms + 40, Ordering::Relaxed);
            if let Ok(mut last) = LAST_CLIP.lock() {
                *last = format!("{} + {}", relative_clip_name(&first), relative_clip_name(&second));
            }
            tracing::info!(
                "intimacy[voices]: double orgasm: {} then {} ({ms} ms)",
                relative_clip_name(&first),
                relative_clip_name(&second)
            );
            LAST_ORGASM_DOUBLE.store(true, Ordering::Relaxed);
            let gain = crate::listener::gain();
            send(Cmd::PlayTwo(first, second, crate::listener::apply_to_pct(volume_pct(), gain)));
            return Some(ms);
        }
    }
    Some(play(first, DEFAULT_ORGASM_MS, now_ms))
}

/// Pure: two play images (as `build_play_image` makes them) as one: the first, `gap_ms` of
/// silence, the second. `None` if they are not both 16-bit PCM of the same rate and channels.
pub fn join_play_images(first: &[u8], second: &[u8], gap_ms: u64) -> Option<Vec<u8>> {
    let (a, b) = (parse_wav(first, first.len())?, parse_wav(second, second.len())?);
    let same = (a.format, a.bits) == (WAVE_FORMAT_PCM, 16) && (b.format, b.bits) == (WAVE_FORMAT_PCM, 16) && a.channels == b.channels && a.rate == b.rate;
    if !same {
        return None;
    }
    let (da, db) = (first.get(a.data_off..a.data_off + a.data_len)?, second.get(b.data_off..b.data_off + b.data_len)?);
    let gap = (a.rate as u64 * gap_ms / 1000) as usize * a.channels as usize * 2;
    let mut out = pcm16_header(a.channels, a.rate, (da.len() + gap + db.len()) as u32);
    out.extend_from_slice(da);
    out.resize(out.len() + gap, 0);
    out.extend_from_slice(db);
    Some(out)
}

/// In a scene her phrases play on top of her moans (a channel of the loop mixer) instead of
/// in place of them. Mod Settings "Phrases Over Moans", default on.
static PHRASE_OVERLAY: AtomicBool = AtomicBool::new(true);

pub fn phrase_overlay_enabled() -> bool {
    PHRASE_OVERLAY.load(Ordering::Relaxed)
}
pub fn set_phrase_overlay_enabled(on: bool) {
    PHRASE_OVERLAY.store(on, Ordering::Relaxed);
    if !on {
        stop_overlay_phrase();
    }
}

/// Cuts a phrase that plays on top of the moans (orgasm, pause, scene end).
fn stop_overlay_phrase() {
    crate::scene_sfx::stop_once_channel(crate::scene_sfx::CH_PHRASE);
}

/// Pure: the mixer volume (0..1) of a phrase over the moans: the voice volume and her distance.
pub fn overlay_phrase_gain(volume_pct: u32, distance_gain: f32) -> f32 {
    (volume_pct.min(100) as f32 / 100.0 * distance_gain.clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// Pure: the longest of `clips` (`(clip, length in ms)`), the first one on a tie.
fn longest_clip<T>(clips: impl IntoIterator<Item = (T, u64)>) -> Option<T> {
    let mut best: Option<(T, u64)> = None;
    for (clip, ms) in clips {
        if best.as_ref().is_none_or(|b| ms > b.1) {
            best = Some((clip, ms));
        }
    }
    best.map(|b| b.0)
}

/// Long orgasm: a random clip of her `longOrgasm` folder; a voice without that folder uses the
/// longest clip of its orgasm folder. Returns the clip length (ms).
pub fn play_long_orgasm(now_ms: u64) -> Option<u64> {
    let clip = pick(&[Cat::LongOrgasm]).or_else(|| {
        let st = STATE.lock().ok()?;
        let v = st.scene_voice.or_else(|| st.resolve())?;
        let pool = &st.voices.get(v)?.bags[Cat::Orgasm.idx()].pool;
        longest_clip(pool.iter().map(|p| (p.clone(), clip_duration_ms(p).unwrap_or(0))))
    })?;
    LAST_TALK_MS.store(now_ms, Ordering::Relaxed);
    LAST_ORGASM_DOUBLE.store(false, Ordering::Relaxed);
    stop_overlay_phrase();
    Some(play(clip, DEFAULT_ORGASM_MS, now_ms))
}

/// Free roam: the partner who follows Jason says a line from the first of `cats` her voice has.
/// Her voice is the one a scene with her would use. Returns the clip length (ms).
pub fn play_chatter(cats: &[Cat], partner_ped: usize, now_ms: u64) -> Option<u64> {
    play_line_of(cats, partner_ped, now_ms, 0.0)
}

/// A greeting is called out: it never plays below this share of the voice volume, however far
/// away she still is.
pub const GREETING_MIN_GAIN: f32 = 0.5;

/// Free roam: a booked woman greets Jason (once, when she gets close). Returns the clip length.
pub fn play_greeting(partner_ped: usize, now_ms: u64) -> Option<u64> {
    play_line_of(&[Cat::Greeting], partner_ped, now_ms, GREETING_MIN_GAIN)
}

/// A scene just ended: she says an after-sex line in the voice the scene used (the voice may
/// have been changed with the voice key). Returns the clip length.
pub fn play_after(now_ms: u64) -> Option<u64> {
    if !may_speak_now(crate::climax::is_active(), is_paused()) {
        return None;
    }
    let clip = pick(&[Cat::After])?;
    LAST_TALK_MS.store(now_ms, Ordering::Relaxed);
    Some(play(clip, DEFAULT_CLIP_MS, now_ms))
}

fn play_line_of(cats: &[Cat], partner_ped: usize, now_ms: u64, min_gain: f32) -> Option<u64> {
    if !may_speak_now(crate::climax::is_active(), is_paused()) {
        return None;
    }
    let key = crate::rva::entity_model_key64_and_aabb(partner_ped)
        .map(|(k, _, _)| k)
        .or_else(|| crate::rva::ped_model_number(partner_ped).map(u64::from))
        .unwrap_or(0);
    let clip = {
        let mut st = STATE.lock().ok()?;
        if st.voices.is_empty() {
            st.rescan();
        }
        st.scene_key = key;
        st.scene_voice = st.resolve();
        st.pick(cats)?
    };
    Some(play_at_least(clip, DEFAULT_CLIP_MS, now_ms, min_gain))
}

/// Pause menu, map, mod settings: every clip stops at once and nothing new starts until the game
/// runs again. Called every frame with the game's pause state.
pub fn set_paused(paused: bool) {
    if PAUSED.swap(paused, Ordering::AcqRel) != paused && paused {
        stop();
    }
}

pub fn is_paused() -> bool {
    PAUSED.load(Ordering::Acquire)
}

static PAUSED: AtomicBool = AtomicBool::new(false);

/// Stops any playing clip (scene end, position change during an orgasm, voice change).
pub fn stop() {
    BUSY_UNTIL_MS.store(0, Ordering::Relaxed);
    crate::face::stop_talk();
    stop_overlay_phrase();
    if PLAYER.get().is_some() {
        send(Cmd::Stop);
    }
}

// ============================================================================
// Player Thread
// ============================================================================

enum Cmd {
    Play(PathBuf, u32),
    /// Two clips in a row (double orgasm).
    PlayTwo(PathBuf, PathBuf, u32),
    Stop,
}

static PLAYER: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

fn send(cmd: Cmd) {
    let tx = PLAYER.get_or_init(|| {
        let (tx, rx) = channel::<Cmd>();
        if let Err(e) = std::thread::Builder::new().name("visf-voices".into()).spawn(move || player_loop(rx)) {
            tracing::warn!("intimacy[voices]: could not start player thread: {e}");
        }
        Mutex::new(tx)
    });
    if let Ok(t) = tx.lock() {
        let _ = t.send(cmd);
    }
}

fn stop_playback() {
    unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
}

/// A clip on its way to the speakers.
struct Clip {
    samples: Vec<i16>,
    channels: u16,
    rate: u32,
    pos: usize,
    /// It was stopped: it is going out.
    cut: Option<Fade>,
}

impl Clip {
    /// The samples of a play image; `None` for a format only Windows can read.
    fn of_image(image: &[u8]) -> Option<Self> {
        let info = parse_wav(image, image.len())?;
        if (info.format, info.bits) != (WAVE_FORMAT_PCM, 16) {
            return None;
        }
        let data = image.get(info.data_off..info.data_off + info.data_len)?;
        let samples = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        Some(Self { samples, channels: info.channels, rate: info.rate, pos: 0, cut: None })
    }

    fn stop(&mut self) {
        self.cut.get_or_insert_with(|| Fade::out(self.rate));
    }

    fn is_over(&self) -> bool {
        self.pos >= self.samples.len() || self.cut.is_some_and(|c| c.is_over())
    }

    /// The next samples; silence behind the end.
    fn fill(&mut self, out: &mut [i16]) {
        let ch = self.channels.max(1) as usize;
        for frame in out.chunks_mut(ch) {
            if self.is_over() {
                frame.fill(0);
                continue;
            }
            let gain = self.cut.as_mut().map(Fade::step);
            for (c, s) in frame.iter_mut().enumerate() {
                let v = self.samples.get(self.pos + c).copied().unwrap_or(0);
                *s = gain.map_or(v, |g| (v as f32 * g) as i16);
            }
            self.pos += ch;
        }
    }
}

/// Her voice: 30 ms per buffer, six buffers queued.
const VOICE_CHUNK_MS: u32 = 30;
const VOICE_NBUF: usize = 6;

/// The clip of a command as a play image, with its file.
fn image_of(cmd: Cmd) -> Option<(PathBuf, Option<Vec<u8>>)> {
    let img = |p: &Path, vol| std::fs::read(p).ok().and_then(|bytes| build_play_image(&bytes, vol));
    match cmd {
        Cmd::PlayTwo(first, second, vol) => {
            // Clips that cannot be joined (different formats): just the first one.
            let a = img(&first, vol);
            let joined = a.as_deref().zip(img(&second, vol).as_deref()).and_then(|(a, b)| join_play_images(a, b, DOUBLE_ORGASM_GAP_MS));
            Some((first, joined.or(a)))
        }
        Cmd::Play(path, vol) => {
            let image = img(&path, vol);
            Some((path, image))
        }
        Cmd::Stop => None,
    }
}

fn player_loop(rx: Receiver<Cmd>) {
    boost_thread("her voice");
    let mut feed = Feed::new("her voice");
    let mut out: Option<Output> = None;
    let mut clip: Option<Clip> = None; // playing
    let mut next: Option<Cmd> = None; // the newest order, not read yet
    let mut ready: Option<(PathBuf, Clip)> = None; // read, waiting for the output
    // A WAV image must stay alive while PlaySoundW plays it; it is only replaced after a stop.
    let mut by_windows: Vec<u8> = Vec::new();
    let mut warned = 0u32;
    let mut failed = |path: &Path| {
        BUSY_UNTIL_MS.store(0, Ordering::Relaxed);
        if warned < 5 {
            warned += 1;
            tracing::warn!("intimacy[voices]: could not play {}", path.display());
        }
    };
    loop {
        let busy = out.is_some() || clip.is_some() || next.is_some() || ready.is_some();
        let cmd = if busy {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        };
        if let Some(cmd) = cmd {
            // What plays goes out; the newest order counts.
            if let Some(c) = clip.as_mut() {
                c.stop();
            }
            if !by_windows.is_empty() {
                stop_playback();
                by_windows.clear();
            }
            ready = None;
            next = (!matches!(cmd, Cmd::Stop)).then_some(cmd);
        }
        if clip.as_ref().is_some_and(Clip::is_over) {
            clip = None;
            feed.rest();
        }
        if clip.is_none() {
            // (The file is read now, when nothing of hers plays any more.)
            if let Some((path, image)) = next.take().and_then(image_of) {
                match image {
                    None => failed(&path),
                    Some(image) => match Clip::of_image(&image) {
                        Some(c) => ready = Some((path, c)),
                        None => {
                            by_windows = image;
                            // SAFETY: a WAV file in memory that lives until the next stop.
                            let ok = unsafe {
                                PlaySoundW(by_windows.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) != 0
                            };
                            if !ok {
                                by_windows.clear();
                                failed(&path);
                            }
                        }
                    },
                }
            }
            if let Some((path, c)) = ready.take() {
                let fits = out.as_ref().is_some_and(|o| o.rate == c.rate && o.channels == c.channels);
                if !fits && out.as_ref().is_some_and(|o| !o.all_played()) {
                    ready = Some((path, c)); // the end of the last clip plays out first
                } else {
                    if !fits {
                        drop(out.take()); // (the old one first)
                        out = Output::open(c.rate, c.channels, VOICE_CHUNK_MS, VOICE_NBUF);
                    }
                    if out.is_some() { clip = Some(c) } else { failed(&path) }
                }
            }
        }
        match (out.as_mut(), clip.as_mut()) {
            (Some(o), Some(c)) => {
                feed.before(o);
                if o.pump(|buf| c.fill(buf)).is_none() {
                    // The device is gone (another output was chosen): on with the new one.
                    drop(out.take());
                    out = Output::open(c.rate, c.channels, VOICE_CHUNK_MS, VOICE_NBUF);
                    feed.rest();
                    if out.is_none() {
                        clip = None;
                        BUSY_UNTIL_MS.store(0, Ordering::Relaxed);
                    }
                }
            }
            (Some(o), None) if ready.is_none() && o.all_played() => out = None,
            _ => {}
        }
        if out.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    stop_playback();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_clip_goes_out_and_an_ended_one_is_followed_by_silence() {
        let image = build_play_image(&pcm_wav(2, 44_100, &vec![10_000i16; 20_000], false), 100).unwrap();
        let mut c = Clip::of_image(&image).unwrap();
        assert_eq!((c.channels, c.rate, c.samples.len()), (2, 44_100, 20_000));
        let mut buf = vec![0i16; 2_000];
        c.fill(&mut buf);
        assert_eq!((buf[0], buf[1], buf[1_998], buf[1_999]), (0, 0, 10_000, 10_000), "fades in, then as it is");
        c.stop();
        c.fill(&mut buf);
        assert!(c.is_over(), "15 ms later");
        assert_eq!((buf[0], buf[1]), (10_000, 10_000));
        assert!(buf.chunks(2).all(|f| f[0] == f[1]), "both channels alike");
        assert!(buf.chunks(2).zip(buf.chunks(2).skip(1)).all(|(a, b)| a[0] - b[0] < 40), "without a step");
        assert_eq!(buf[1_999], 0);
        // To its end: silence behind it, and it is over.
        let mut c = Clip::of_image(&image).unwrap();
        let mut all = vec![7i16; 21_000];
        c.fill(&mut all);
        assert!(c.is_over());
        assert!(all[20_000..].iter().all(|s| *s == 0));
        assert_eq!(all[10_000], 10_000);
        // A format the mod cannot read is left to Windows.
        assert!(Clip::of_image(&ulaw_wav(22_050, &[1; 100])).is_none());
    }

    /// Her voice through the real output: silence, a stop in the middle, another format.
    /// (`cargo test -- --ignored voice_device`)
    #[test]
    #[ignore]
    fn voice_device_smoke() {
        let dir = std::env::temp_dir().join("visf-voice-smoke");
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        std::fs::write(&a, pcm_wav(1, 22_050, &vec![0i16; 22_050 * 5], false)).unwrap();
        std::fs::write(&b, pcm_wav(2, 44_100, &vec![0i16; 44_100], false)).unwrap();
        let (tx, rx) = channel();
        let start = std::time::Instant::now();
        let t = std::thread::spawn(move || player_loop(rx));
        tx.send(Cmd::Play(a, 100)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        tx.send(Cmd::Play(b, 100)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1_200));
        tx.send(Cmd::Stop).unwrap();
        drop(tx);
        t.join().expect("the player ends cleanly");
        assert!(start.elapsed() < std::time::Duration::from_secs(4));
    }

    #[test]
    fn clicks_and_crackle_come_out_and_clean_sound_stays() {
        // A single click in a quiet stretch: set to its neighbours' mean.
        let mut s = vec![100i16, 120, 140, 20_000, 160, 180, 200];
        assert_eq!(declick(&mut s, 1), 1);
        assert_eq!(s, [100, 120, 140, 150, 160, 180, 200]);
        // A crackle burst (up and down every other sample, as in the "Lucia (EN)" files): smoothed.
        let mut burst: Vec<i16> = (0..40).map(|i| if i % 2 == 0 { 3_000 } else { -9_000 }).collect();
        burst.splice(0..0, [0i16; 5]);
        burst.extend([0i16; 5]);
        assert!(declick(&mut burst, 1) > 0);
        let worst = burst.windows(3).map(|w| (2 * w[1] as i32 - (w[0] as i32 + w[2] as i32)).abs()).max().unwrap();
        assert!(worst <= 2 * DECLICK_THRESHOLD, "a spike is left: {worst}");
        // Clean sound is not touched: full-scale tones up to 2 kHz, and a 5 kHz tone (an "s") at
        // a normal level, at 22 kHz. (Only a very loud tone that high would be softened.)
        for (freq, amp) in [(440.0f32, 32_000.0f32), (2_000.0, 32_000.0), (5_000.0, 6_000.0)] {
            let tone: Vec<i16> = (0..22_050).map(|i| (amp * (std::f32::consts::TAU * freq * i as f32 / 22_050.0).sin()) as i16).collect();
            let mut t = tone.clone();
            assert_eq!(declick(&mut t, 1), 0, "{freq} Hz");
            assert_eq!(t, tone);
        }
        // Stereo: each channel on its own (a click on the left, the right is a steady loud signal).
        let mut st = vec![0i16, 25_000, 0, 25_000, 15_000, 25_000, 0, 25_000, 0, 25_000];
        assert_eq!(declick(&mut st, 2), 1);
        assert_eq!(st, [0, 25_000, 0, 25_000, 0, 25_000, 0, 25_000, 0, 25_000]);
        // Too short to judge: untouched.
        let mut short = vec![0i16, 30_000];
        assert_eq!(declick(&mut short, 1), 0);
        // The clip player: with the switch off (the default) a clip plays as it is; with it on
        // the click is gone and the rest is kept.
        assert!(!declick_enabled(), "off by default");
        let mut clip = vec![500i16; 2_000];
        clip[1_000] = 30_000;
        let play = |on: bool| -> Vec<i16> {
            set_declick_enabled(on);
            let img = build_play_image(&pcm_wav(1, 22_050, &clip, false), 100).unwrap();
            set_declick_enabled(false);
            img[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
        };
        assert_eq!(play(false)[1_000], 30_000);
        let out = play(true);
        assert_eq!(out[1_000], 500);
        assert_eq!(out[500], 500);
    }

    fn pcm_wav(channels: u16, rate: u32, samples: &[i16], extra_chunk: bool) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        out.extend_from_slice(&(channels * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        if extra_chunk {
            out.extend_from_slice(b"LIST");
            out.extend_from_slice(&5u32.to_le_bytes());
            out.extend_from_slice(b"abcde\0"); // odd size + pad byte
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    fn ulaw_wav(rate: u32, ulaw: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&18u32.to_le_bytes());
        out.extend_from_slice(&7u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(b"fact");
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&(ulaw.len() as u32).to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(ulaw.len() as u32).to_le_bytes());
        out.extend_from_slice(ulaw);
        out
    }

    /// The voice folder shipped with the mod (installed to `mods\intimacy\voices`).
    fn shipped_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("voices")
    }

    #[test]
    fn shipped_voice_folder_is_complete_and_every_clip_is_valid() {
        let voices = scan_voices(&shipped_dir());
        let of = |k: VoiceKind| voices.iter().filter(|v| v.kind == k).collect::<Vec<_>>();
        let (normal, secret, personal) = (of(VoiceKind::Normal), of(VoiceKind::Secret), of(VoiceKind::Personal));
        let names = |l: &[&VoiceSet]| l.iter().map(|v| v.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&normal), ["Jessica (EN)", "Roxy (EN)"], "two English voices");
        assert!(secret.is_empty(), "no secret pack is shipped");
        assert!(personal.is_empty(), "no pack of the personal kind is shipped any more");
        assert!(voices.windows(2).all(|w| w[0].kind <= w[1].kind), "normal, then secret, then personal");
        // Clips per folder, in the order of `Cat::ALL`: foreplay, oral, slow, fast moans, tease and
        // sex phrases, orgasm, chatter (general, car, pull over), normal moans, greeting, after
        // sex, long orgasm.
        let want: [(&str, [usize; Cat::COUNT]); 2] = [
            ("Jessica (EN)", [6, 6, 6, 6, 10, 16, 12, 5, 5, 5, 6, 5, 5, 0]),
            ("Roxy (EN)", [5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 0]),
        ];
        assert_eq!(voices.len(), want.len());
        for (name, counts) in want {
            let v = voices.iter().find(|v| v.name == name).unwrap_or_else(|| panic!("{name} is missing"));
            for (cat, n) in Cat::ALL.iter().zip(counts) {
                assert_eq!(v.count(*cat), n, "{name} {cat:?}");
            }
            assert_eq!(v.clip_count(), counts.iter().sum::<usize>(), "{name}");
        }
        // A voice without the long-orgasm folder falls back to its longest orgasm clip.
        assert_eq!(longest_clip([("a", 4_000u64), ("b", 9_500), ("c", 9_500), ("d", 7_000)]), Some("b"));
        assert_eq!(longest_clip(Vec::<(&str, u64)>::new()), None);
        let mut total = 0;
        for v in &voices {
            for cat in [Cat::Foreplay, Cat::Oral, Cat::Slow, Cat::Normal, Cat::Fast] {
                assert!(v.count(cat) >= 5, "{} has only {} {cat:?} moans", v.name, v.count(cat));
            }
            assert!(v.count(Cat::TalkTease) >= 3 && v.count(Cat::TalkSex) >= 5, "{} phrases", v.name);
            assert!(v.count(Cat::Orgasm) >= 4, "{} orgasm clips", v.name);
            assert!(v.count(Cat::Greeting) >= 5 && v.count(Cat::After) >= 5, "{} greetings and after-sex lines", v.name);
            for cat in Cat::ALL {
                for clip in v.clips(cat) {
                    total += 1;
                    let bytes = std::fs::read(clip).unwrap();
                    let info = parse_wav(&bytes, bytes.len()).unwrap_or_else(|| panic!("bad WAV {}", clip.display()));
                    assert_eq!((info.format, info.channels, info.bits), (WAVE_FORMAT_MULAW, 1, 8), "{}", clip.display());
                    assert_eq!(info.data_off + info.data_len + (info.data_len & 1), bytes.len(), "{}", clip.display());
                    let ms = info.duration_ms();
                    assert_eq!(clip_duration_ms(clip), Some(ms), "header-only read agrees");
                    match cat {
                        Cat::Orgasm => assert!((3_500..=30_000).contains(&ms), "{} is {ms} ms", clip.display()),
                        Cat::LongOrgasm => assert!((12_000..=60_000).contains(&ms), "{} is {ms} ms", clip.display()),
                        Cat::TalkTease | Cat::TalkSex | Cat::ChatGeneral | Cat::ChatCar | Cat::ChatPullOver => {
                            assert!((1_000..=12_000).contains(&ms), "{} is {ms} ms", clip.display())
                        }
                        Cat::Greeting | Cat::After => assert!((600..=10_000).contains(&ms), "{} is {ms} ms", clip.display()),
                        _ => assert!((1_000..=10_000).contains(&ms), "{} is {ms} ms", clip.display()),
                    }
                    let img = build_play_image(&bytes, 80).unwrap();
                    let out = parse_wav(&img, img.len()).unwrap();
                    assert_eq!((out.format, out.bits, out.rate), (WAVE_FORMAT_PCM, 16, info.rate));
                    assert_eq!(out.data_len, info.data_len * 2);
                }
            }
        }
        assert_eq!(total, 93 + 65);
    }

    #[test]
    fn wav_parsing_handles_extra_chunks_prefixes_and_garbage() {
        let w = pcm_wav(2, 44_100, &[1, 2, 3, 4, 5, 6, 7, 8], true);
        let info = parse_wav(&w, w.len()).unwrap();
        assert_eq!((info.format, info.channels, info.rate, info.bits), (1, 2, 44_100, 16));
        assert_eq!(info.data_len, 16);
        assert_eq!(&w[info.data_off..info.data_off + 4], &[1, 0, 2, 0]);
        // Header-only read of a long file: length comes from the real file size.
        let long = pcm_wav(1, 22_050, &vec![0i16; 22_050], false);
        let info = parse_wav(&long[..64], long.len()).unwrap();
        assert_eq!(info.duration_ms(), 1_000);
        // A data chunk that claims more than the file holds is clamped.
        let mut lying = pcm_wav(1, 22_050, &[0; 10], false);
        let n = lying.len();
        lying[40..44].copy_from_slice(&1_000_000u32.to_le_bytes());
        assert_eq!(parse_wav(&lying, n).unwrap().data_len, 20);
        assert!(parse_wav(b"not a wav file at all", 21).is_none());
        assert!(parse_wav(&w[..20], w.len()).is_none(), "no data chunk in the prefix");
        assert!(parse_wav(&[], 0).is_none());
    }

    #[test]
    fn play_image_scales_pcm_and_mulaw_and_passes_other_formats_through() {
        let w = pcm_wav(1, 22_050, &[1000, -1000, i16::MAX, i16::MIN], false);
        let img = build_play_image(&w, 50).unwrap();
        let info = parse_wav(&img, img.len()).unwrap();
        let s = |img: &[u8], off: usize, i: usize| i16::from_le_bytes([img[off + 2 * i], img[off + 2 * i + 1]]);
        assert_eq!(
            (0..4).map(|i| s(&img, info.data_off, i)).collect::<Vec<_>>(),
            vec![500, -500, i16::MAX / 2, i16::MIN / 2]
        );
        assert_eq!(build_play_image(&w, 100).unwrap()[44..], w[44..]);

        let ulaw = [ulaw_encode(1000), ulaw_encode(-1000), 0x80, 0x00, 0xFF];
        let img = build_play_image(&ulaw_wav(22_050, &ulaw), 50).unwrap();
        let info = parse_wav(&img, img.len()).unwrap();
        assert_eq!((info.format, info.bits, info.channels, info.rate, info.data_len), (1, 16, 1, 22_050, 10));
        for (i, &u) in ulaw.iter().enumerate() {
            assert_eq!(s(&img, info.data_off, i), (ulaw_decode(u) as i32 * 50 / 100) as i16);
        }
        let silent = build_play_image(&ulaw_wav(22_050, &ulaw), 0).unwrap();
        assert!(silent[44..].iter().all(|&b| b == 0), "volume 0 is silent");

        // A clip that starts and ends loud (44.1 kHz, as from other generators) fades in and out
        // over 5 ms instead of clicking; the middle is untouched.
        let loud = vec![12_000i16; 44_100];
        let img = build_play_image(&pcm_wav(1, 44_100, &loud, false), 100).unwrap();
        let info = parse_wav(&img, img.len()).unwrap();
        let out: Vec<i16> = (0..44_100).map(|i| s(&img, info.data_off, i)).collect();
        assert_eq!((out[0], out[44_099]), (0, 0));
        assert!(out[..220].windows(2).all(|w| w[1] >= w[0]), "rises evenly");
        assert_eq!((out[220], out[22_050], out[44_099 - 220]), (12_000, 12_000, 12_000));
        // Stereo: both channels of a frame get the same gain.
        let mut st = vec![8_000i16; 2 * 4_000];
        fade_edges(&mut st, 2, 100);
        assert!(st.chunks(2).all(|f| f[0] == f[1]) && st[0] == 0 && st[2 * 50] == 4_000);

        // 8-bit PCM is not rescaled, just handed to Windows as it is.
        let mut eight = pcm_wav(1, 22_050, &[0, 0], false);
        eight[34..36].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(build_play_image(&eight, 50).unwrap(), eight);
        assert!(build_play_image(b"junk", 50).is_none());
    }

    #[test]
    fn voice_folders_are_scanned_sorted_and_secret_flagged() {
        let root = std::env::temp_dir().join(format!("visf-voices-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mk = |rel: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        };
        mk("Zoe/moans/slow/01.wav");
        mk("Zoe/moans/slow/02.WAV");
        mk("Zoe/moans/slow/notes.txt");
        mk("Zoe/orgasm/01.wav");
        mk("amy/phrases/sex/01.wav");
        mk("Secret Girl (EN)/moans/fast/01.wav");
        mk("secret girl two/orgasm/01.wav");
        mk("Anna Personal/orgasm/01.wav");
        mk("Secret Girl Personal/orgasm/01.wav");
        mk("Empty/readme.txt");
        mk("loose.wav");
        let v = scan_voices(&root);
        assert_eq!(
            v.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            ["amy", "Zoe", "Secret Girl (EN)", "secret girl two", "Anna Personal", "Secret Girl Personal"]
        );
        use VoiceKind::{Normal, Personal, Secret};
        assert_eq!(v.iter().map(|v| v.kind).collect::<Vec<_>>(), [Normal, Normal, Secret, Secret, Personal, Personal]);
        assert_eq!((v[1].count(Cat::Slow), v[1].count(Cat::Orgasm), v[1].clip_count()), (2, 1, 3));
        assert_eq!(v[0].count(Cat::TalkSex), 1);
        assert!(scan_voices(&root.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn shuffle_bag_never_repeats_within_a_round_or_back_to_back() {
        let mut bag = Bag { pool: (0..7).map(|i| PathBuf::from(format!("{i}.wav"))).collect(), ..Bag::default() };
        let mut rng = 7u64;
        let mut prev = None;
        for _ in 0..25 {
            let mut seen = std::collections::HashSet::new();
            for _ in 0..7 {
                let p = bag.next(&mut rng).unwrap();
                assert_ne!(Some(&p), prev.as_ref());
                assert!(seen.insert(p.clone()));
                prev = Some(p);
            }
        }
        assert!(Bag::default().next(&mut rng).is_none());
    }

    #[test]
    fn voice_resolution_cycling_and_secret_filter() {
        let names = ["Jessica (EN)", "Laura (EN)", "Secret Girl (DE)", "Secret Girl (EN)", "My DE Personal"];
        let kinds = [VoiceKind::Normal, VoiceKind::Normal, VoiceKind::Secret, VoiceKind::Secret, VoiceKind::Personal];
        let open = allowed_voices(&kinds, false, false);
        let all = allowed_voices(&kinds, true, false);
        assert_eq!((open.clone(), all.clone()), (vec![0, 1], vec![0, 1, 2, 3]));
        // "Personal Naming" adds only the personal voice; it does not need the secret switch.
        assert_eq!(allowed_voices(&kinds, false, true), vec![0, 1, 4]);
        assert_eq!(allowed_voices(&kinds, true, true), vec![0, 1, 2, 3, 4]);
        assert_eq!(resolve_voice("my de personal", &names, 5, &allowed_voices(&kinds, false, true)), Some(4));
        assert_eq!(VoiceKind::of("My DE Personal"), VoiceKind::Personal);
        assert_eq!(VoiceKind::of("Secret Girl (DE)"), VoiceKind::Secret);
        assert_eq!(VoiceKind::of("Secret Girl V2 (DE)"), VoiceKind::Secret, "every Secret Girl pack is behind its switch");
        assert_eq!(VoiceKind::of("secret girl v3"), VoiceKind::Secret);
        assert_eq!(VoiceKind::of("Jessica (EN)"), VoiceKind::Normal);
        for key in [0u64, 1, 0x9546_0BFD_B390_7738, u64::MAX] {
            let a = resolve_voice("", &names, key, &open).unwrap();
            assert!(a < 2, "auto never picks a secret voice while it is off");
            assert_eq!(Some(a), resolve_voice("", &names, key, &open), "auto is stable per model");
        }
        assert_eq!(resolve_voice("laura (en)", &names, 5, &open), Some(1));
        assert_eq!(resolve_voice("Secret Girl (DE)", &names, 5, &all), Some(2));
        // A chosen secret voice falls back to Auto once the switch is off; unknown names too.
        assert_eq!(resolve_voice("Secret Girl (DE)", &names, 5, &open), resolve_voice("", &names, 5, &open));
        assert_eq!(resolve_voice("Nobody", &names, 5, &open), resolve_voice("", &names, 5, &open));
        assert_eq!(resolve_voice("", &names, 5, &[]), None);

        assert_eq!(next_voice(Some(0), &all), Some(1));
        assert_eq!(next_voice(Some(3), &all), Some(0));
        assert_eq!(next_voice(Some(1), &open), Some(0));
        assert_eq!(next_voice(Some(3), &open), Some(0), "a voice no longer on offer restarts the cycle");
        assert_eq!(next_voice(None, &open), Some(0));
        assert_eq!(next_voice(Some(0), &[]), None);
    }

    #[test]
    fn talk_and_moan_decisions() {
        let (chance2, cool2) = talk_params(2).unwrap();
        assert!(decide_talk(2, 2, cool2, 0));
        assert!(!decide_talk(0, 2, 600_000, 0), "frequency 0 = off");
        assert!(!decide_talk(2, 1, cool2, 0), "never during oral");
        assert!(!decide_talk(2, 2, cool2 - 1, 0), "cooldown");
        assert!(!decide_talk(2, 0, cool2, chance2));
        // Higher frequency = more likely and sooner; levels above the maximum behave like the maximum.
        assert_eq!(talk_params(0), None);
        for level in 1..TALK_LEVEL_MAX {
            let ((c0, g0), (c1, g1)) = (talk_params(level).unwrap(), talk_params(level + 1).unwrap());
            assert!(c1 > c0 && g1 < g0, "level {level} -> {}", level + 1);
        }
        assert_eq!(talk_params(9), talk_params(TALK_LEVEL_MAX));
        // The pause counts from the end of a phrase, so even the highest level leaves a breath.
        assert!(talk_params(TALK_LEVEL_MAX).unwrap().1 >= 1_500, "never back to back");
        // More often than before v1.0.3 at every level (then: 8/24 s, 14/14 s, 24/9 s, 40/5.5 s).
        for (level, (old_chance, old_gap)) in [(1u32, (8u32, 24_000u64)), (2, (14, 14_000)), (3, (24, 9_000)), (4, (40, 5_500))] {
            let (chance, gap) = talk_params(level).unwrap();
            assert!(chance > old_chance && gap < old_gap, "level {level}");
        }
        assert_eq!(talk_params(4), Some((75, 2_000)));
        // Scene start and position change: the first phrase comes after the warm-up at every
        // level, not after the level's own (now shorter) pause.
        for level in 1..=TALK_LEVEL_MAX {
            let (_, gap) = talk_params(level).unwrap();
            let last = talk_clock_for_warmup(100_000, gap);
            assert!(!decide_talk(level, 2, (100_000 + TALK_WARMUP_MS - 1).saturating_sub(last), 0), "level {level}: too early");
            assert!(decide_talk(level, 2, (100_000 + TALK_WARMUP_MS).saturating_sub(last), 0), "level {level}: due");
        }
        assert!(decide_bundled_moan(true, BUNDLED_MOAN_CHANCE - 1));
        assert!(!decide_bundled_moan(true, BUNDLED_MOAN_CHANCE));
        assert!(!decide_bundled_moan(false, 0));
        // Kissing and oral have their own pool; sex positions go by speed alone, whatever the
        // position is called: slow up to 0.8x, normal 1.0x and 1.2x, fast from 1.4x.
        assert_eq!(Cat::moans_for(0, 1.0)[0], Cat::Foreplay);
        assert_eq!(Cat::moans_for(1, 2.0)[0], Cat::Oral);
        for mood in [2, 3] {
            for (speed, first) in [
                (0.4, Cat::Slow),
                (0.6, Cat::Slow),
                (0.8, Cat::Slow),
                (0.8000001, Cat::Slow),
                (1.0, Cat::Normal),
                (1.2, Cat::Normal),
                (1.3999999, Cat::Fast),
                (1.4, Cat::Fast),
                (2.5, Cat::Fast),
            ] {
                assert_eq!(Cat::moans_for(mood, speed)[0], first, "mood {mood} at {speed}x");
            }
        }
        // Stepping the speed up and down in 0.2 steps (as the keys do) lands on the same pools.
        let mut s = 1.0f32;
        for _ in 0..3 {
            s = (s - 0.2).clamp(0.4, 2.5);
        }
        assert_eq!(moan_pace(s), MoanPace::Slow);
        for _ in 0..2 {
            s = (s + 0.2).clamp(0.4, 2.5);
        }
        assert_eq!((s * 10.0).round(), 8.0);
        assert_eq!(moan_pace(s), MoanPace::Slow);
        s = (s + 0.2).clamp(0.4, 2.5);
        assert_eq!(moan_pace(s), MoanPace::Normal);
        for _ in 0..2 {
            s = (s + 0.2).clamp(0.4, 2.5);
        }
        assert_eq!(moan_pace(s), MoanPace::Fast, "1.4x");
        for (mood, speed) in [(0, 1.0), (1, 1.0), (2, 0.6), (2, 1.0), (3, 2.0)] {
            let mut sorted: Vec<usize> = Cat::moans_for(mood, speed).iter().map(|c| c.idx()).collect();
            sorted.sort_unstable();
            let mut all = vec![Cat::Foreplay.idx(), Cat::Oral.idx(), Cat::Slow.idx(), Cat::Fast.idx(), Cat::Normal.idx()];
            all.sort_unstable();
            assert_eq!(sorted, all, "every moan pool is a fallback");
        }
        for m in 0..4 {
            let (lo, hi) = rest_gap_range(m);
            assert!(lo >= 200 && lo < hi && hi <= 3_000);
        }
        assert!(rest_gap_range(3).1 < rest_gap_range(0).1, "fast breathes quicker than foreplay");
    }

    #[test]
    fn ulaw_matches_g711_and_the_generator() {
        // Reference bytes produced by tools/voice-gen/generate.ps1 (ConvertTo-Ulaw).
        let cases: [(i16, u8); 13] = [
            (0, 0xFF),
            (1, 0xFF),
            (-1, 0x7F),
            (100, 0xF2),
            (-100, 0x72),
            (1000, 0xCE),
            (-1000, 0x4E),
            (12345, 0x97),
            (-12345, 0x17),
            (32767, 0x80),
            (-32768, 0x00),
            (8159, 0x9F),
            (8160, 0x9F),
        ];
        for (s, u) in cases {
            assert_eq!(ulaw_encode(s), u, "encode {s}");
        }
        assert_eq!(ulaw_decode(0xFF), 0);
        assert_eq!(ulaw_decode(0x80), 32124);
        assert_eq!(ulaw_decode(0x00), -32124);
        for s in (-32768i32..=32767).step_by(7) {
            let s = s as i16;
            let back = ulaw_decode(ulaw_encode(s)) as i32;
            let err = (back - s as i32).abs();
            let tol = ((s as i32).abs() / 16).max(8) + 132;
            assert!(err <= tol, "{s} -> {back} (err {err})");
        }
    }

    #[test]
    fn sound_volume_and_clip_names() {
        assert_eq!(parse_sound_volume("volume = 50\r\nsound_volume = 65\r\n"), Some(65));
        assert_eq!(parse_sound_volume("Sound_Volume=30%"), Some(30));
        assert_eq!(parse_sound_volume("sound_volume = 400"), Some(100));
        assert_eq!(parse_sound_volume("volume = 50\npartner_voice = auto"), None, "older file without the key");
        assert_eq!(parse_sound_volume("sound_volume = loud"), None);
        // The older keys are still read from a file that has the new one.
        assert_eq!(parse_settings("volume = 50\nsound_volume = 65\ntalk_frequency = 3").0, Some(50));
        let p = Path::new(r"E:\Games\GTA\mods\intimacy\voices\Roxy (EN)\phrases\sex\05.wav");
        assert_eq!(relative_clip_name(p), r"Roxy (EN)\phrases\sex\05.wav");
        assert_eq!(relative_clip_name(Path::new(r"C:\voices\x\voices\Mia (EN)\orgasm\01.wav")), r"Mia (EN)\orgasm\01.wav");
        assert_eq!(relative_clip_name(Path::new(r"C:\elsewhere\01.wav")), "01.wav");
        // During an orgasm nothing else may speak; in the pause menu / on the map nothing at all.
        assert!(may_speak_now(false, false) && !may_speak_now(true, false) && !may_speak_now(false, true));
        // Settings version and retired packs.
        assert_eq!(parse_settings_version("volume = 50\r\npartner_voice = auto\r\n"), 0);
        assert_eq!(parse_settings_version("volume = 50\nsettings_version = 2\n"), 2);
        assert_eq!(parse_settings_version("Settings_Version = x"), 0);
        let have: Vec<String> = ["Jessica (EN)", "Roxy (EN)"].iter().map(|s| s.to_string()).collect();
        for gone in ["Madison (EN)", "Mia (EN)"] {
            assert_eq!(replacement_for_retired(gone, &have).as_deref(), Some("Jessica (EN)"), "{gone}");
        }
        assert_eq!(replacement_for_retired("Roxy (EN)", &have), None);
        assert_eq!(replacement_for_retired("", &have), None, "Auto stays Auto");
        assert_eq!(replacement_for_retired("My Own Voice", &have), None);
        let still: Vec<String> = ["Madison (EN)", "Jessica (EN)"].iter().map(|s| s.to_string()).collect();
        assert_eq!(replacement_for_retired("Madison (EN)", &still), None, "a pack that is still there is kept");
    }

    #[test]
    fn settings_parse() {
        let (v, p, t, c) = parse_settings("; x\r\nvolume = 65%\r\npartner_voice = Madison (EN)\r\nmode = mix\r\ntalk_frequency = 3\r\ncompanion_talk = 4\r\n");
        assert_eq!(v, Some(65));
        assert_eq!(p.as_deref(), Some("Madison (EN)"));
        assert_eq!((t, c), (Some(3), Some(4)));
        assert_eq!(parse_settings("companion_talk = 0").3, Some(0));
        assert_eq!(parse_settings("partner_voice = AUTO").1.as_deref(), Some(""));
        assert_eq!(parse_settings("volume = 400").0, Some(100));
        assert_eq!(parse_settings("talk_frequency = 9").2, Some(TALK_LEVEL_MAX));
        assert_eq!(parse_settings("garbage"), (None, None, None, None));
    }
}

#[cfg(test)]
mod extra_girl_tests {
    use super::*;

    /// A mono 16-bit PCM WAV.
    fn pcm_wav_for_tests(rate: u32, samples: &[i16]) -> Vec<u8> {
        let mut out = pcm16_header(1, rate, samples.len() as u32 * 2);
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn the_extra_girls_use_only_the_generic_folder_when_it_has_clips() {
        use VoiceKind::{Generic, Normal, Secret};
        // The folder `generic` (any case) is its own kind, never offered as a partner voice.
        assert_eq!(VoiceKind::of("generic"), Generic);
        assert_eq!(VoiceKind::of("Generic"), Generic);
        assert_eq!(VoiceKind::of("Generic Girl (EN)"), Normal, "only the folder named exactly so");
        assert_eq!(allowed_voices(&[Normal, Generic, Secret], true, true), [0, 2]);
        assert_eq!(allowed_voices(&[Generic], true, true), Vec::<usize>::new());
        // Used when it has clips of the wanted kind; an empty one is as good as none.
        assert_eq!(generic_voice_index(&[(Normal, 30), (Generic, 6)]), Some(1));
        assert_eq!(generic_voice_index(&[(Normal, 30), (Generic, 0)]), None);
        assert_eq!(generic_voice_index(&[(Normal, 30), (Secret, 9)]), None);
        // A folder with only `moans\normal` serves every mood and pace: the moan folders are
        // tried in the order of the scene, and `normal` is among them every time.
        for mood in 0..4 {
            for speed in [0.5, 1.0, 2.0] {
                assert!(extra_moans_for(mood, speed).contains(&Cat::Normal), "mood {mood} speed {speed}");
            }
        }
        // A real folder on disk: scanned as the generic voice with its moans and orgasms.
        let dir = std::env::temp_dir().join(format!("visf_generic_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (sub, n) in [("generic\\moans\\normal", 2), ("generic\\orgasm", 3), ("Amber (EN)\\moans\\slow", 1)] {
            let d = sub.split('\\').fold(dir.clone(), |p, s| p.join(s));
            std::fs::create_dir_all(&d).unwrap();
            for i in 0..n {
                std::fs::write(d.join(format!("{:02}.wav", i + 1)), pcm_wav_for_tests(22_050, &[100; 2_205])).unwrap();
            }
        }
        let voices = scan_voices(&dir);
        assert_eq!(voices.iter().map(|v| (v.name.as_str(), v.kind)).collect::<Vec<_>>(), [("Amber (EN)", Normal), ("generic", Generic)]);
        assert_eq!((voices[1].count(Cat::Normal), voices[1].count(Cat::Orgasm), voices[1].count(Cat::Slow)), (2, 3, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_extra_girls_volume_is_a_share_of_the_voice_volume() {
        assert_eq!(EXTRA_VOLUME_STEPS, [20, 40, 60, 80, 100]);
        assert_eq!(EXTRA_VOLUME_DEFAULT, 40);
        assert_eq!(extra_volume_choice_values(), ["20%", "40%", "60%", "80%", "100%"]);
        assert_eq!(nearest_step(&EXTRA_VOLUME_STEPS, 40), 1);
        assert_eq!(nearest_step(&EXTRA_VOLUME_STEPS, 55), 2);
        assert_eq!(nearest_step(&EXTRA_VOLUME_STEPS, 50), 1, "a tie goes to the lower step");
        assert_eq!(nearest_step(&EXTRA_VOLUME_STEPS, 0), 0);
        assert_eq!(nearest_step(&EXTRA_VOLUME_STEPS, 100), 4);
        assert_eq!(parse_extra_volume("volume = 80\r\nextra_volume = 60\r\n"), Some(60));
        assert_eq!(parse_extra_volume("Extra_Volume = 80%"), Some(80));
        assert_eq!(parse_extra_volume("extra_volume = 400"), Some(100));
        assert_eq!(parse_extra_volume("; extra_volume = 20\nvolume = 80"), None, "a comment is no setting");
        assert_eq!(parse_extra_volume("extra_volume = loud"), None);
        // An older settings file without the line keeps the default.
        assert_eq!(parse_extra_volume("volume = 80\nextra_orgasms = 1\n"), None);
    }

    #[test]
    fn one_orgasm_in_four_is_a_double_one_if_two_clips_fit() {
        let max = crate::climax::MAX_TOTAL_MS;
        // The roll decides: 25 of 100.
        let doubles = (0..1_000u32).filter(|r| decide_double_orgasm(*r, 12_000, Some(9_000), max)).count();
        assert_eq!(doubles, 250);
        assert_eq!(DOUBLE_ORGASM_CHANCE_PCT, 25);
        // No second, different clip (a folder with one file): never.
        assert!((0..100).all(|r| !decide_double_orgasm(r, 12_000, None, max)));
        // Two clips that would run past the longest orgasm the scene plays: never.
        assert!(decide_double_orgasm(0, 30_000, Some(30_000), max));
        assert!(!decide_double_orgasm(0, 40_000, Some(40_000), max));
        // The two clips become one sound: first, a breath of silence, second.
        let a = build_play_image(&pcm_wav_for_tests(22_050, &[1_000; 2_000]), 100).unwrap();
        let b = build_play_image(&pcm_wav_for_tests(22_050, &[-2_000; 3_000]), 100).unwrap();
        let joined = join_play_images(&a, &b, DOUBLE_ORGASM_GAP_MS).unwrap();
        let info = parse_wav(&joined, joined.len()).unwrap();
        let gap = 22_050 * DOUBLE_ORGASM_GAP_MS as usize / 1000;
        assert_eq!((info.format, info.channels, info.rate, info.bits), (WAVE_FORMAT_PCM, 1, 22_050, 16));
        assert_eq!(info.data_len, (2_000 + gap + 3_000) * 2);
        let s = |i: usize| i16::from_le_bytes([joined[info.data_off + 2 * i], joined[info.data_off + 2 * i + 1]]);
        assert_eq!((s(1_000), s(2_000 + gap / 2), s(2_000 + gap + 1_500)), (1_000, 0, -2_000));
        assert_eq!(info.duration_ms(), (2_000 + gap as u64 + 3_000) * 1000 / 22_050);
        // Clips of different rates cannot be joined (then only the first one plays).
        let c = build_play_image(&pcm_wav_for_tests(44_100, &[500; 2_000]), 100).unwrap();
        assert!(join_play_images(&a, &c, DOUBLE_ORGASM_GAP_MS).is_none());
        assert!(join_play_images(&a, b"junk", DOUBLE_ORGASM_GAP_MS).is_none());
    }

    #[test]
    fn a_phrase_over_the_moans_is_as_loud_as_the_voice() {
        assert_eq!(overlay_phrase_gain(80, 1.0), 0.8);
        assert_eq!(overlay_phrase_gain(80, 0.5), 0.4);
        assert_eq!(overlay_phrase_gain(250, 3.0), 1.0);
        assert_eq!(overlay_phrase_gain(0, 1.0), 0.0);
        // On by default; switching it off and on again.
        assert!(phrase_overlay_enabled());
        set_phrase_overlay_enabled(false);
        assert!(!phrase_overlay_enabled());
        set_phrase_overlay_enabled(true);
        assert!(phrase_overlay_enabled());
    }

    #[test]
    fn lucia_and_vicki_bring_a_voice_of_their_own() {
        // By name, whatever the case, or by model; nobody else has one.
        assert_eq!(own_voice_needle("Lucia", 0), Some("lucia"));
        assert_eq!(own_voice_needle("LUCIA", 0), Some("lucia"));
        assert_eq!(own_voice_needle("Partner", crate::rva::LUCIA_MODEL_KEY), Some("lucia"));
        assert_eq!(own_voice_needle("Vicki", 0), Some("vicki"));
        assert_eq!(own_voice_needle("Stripgirl #5", crate::rva::VICKI_MODEL_KEY), Some("vicki"));
        assert_eq!(own_voice_needle("Jada Watts", 0x1234), None);
        assert_eq!(own_voice_needle(crate::extra_girl::TWIN_NAME, crate::rva::LUCIA_MODEL_KEY), Some("lucia"));
        assert_eq!(own_voice_needle("Vicki's Mother", 0x56B0_67BC_55B5_3E42), None, "not Vicki: no Vicki voice");
        assert_eq!(own_voice_needle("Vicki Mother", 0), None);
        let mother = &crate::fappages::FAPPAGES_ADS[1];
        assert_eq!(own_voice_needle(mother.display_name, mother.model_key), None, "{}", mother.display_name);
        assert_eq!(own_voice_needle("Mandy", 0), None);
        // The first folder with "lucia" in its name, in folder order, whatever the case.
        let names = ["Jessica (EN)", "Roxy (EN)", "Lucia (EN)", "lucia soft (DE)", "Vicki (EN)"];
        assert_eq!(first_voice_containing(&names, &[0, 1, 2, 3, 4], LUCIA_VOICE_NEEDLE), Some(2));
        assert_eq!(first_voice_containing(&names, &[0, 1, 3, 4], LUCIA_VOICE_NEEDLE), Some(3));
        assert_eq!(first_voice_containing(&names, &[0, 1, 4], LUCIA_VOICE_NEEDLE), None, "no Lucia folder: nothing changes");
        // Meeting Lucia puts her voice in and remembers the one from before; the next girl
        // without a voice of her own gets that one back.
        let (set, kept) = booking_voice_setting("Roxy (EN)", None, Some("Lucia (EN)"));
        assert_eq!(set, "Lucia (EN)");
        let (back, kept2) = booking_voice_setting(&set, kept.as_ref(), None);
        assert_eq!((back.as_str(), kept2), ("Roxy (EN)", None));
        // From Lucia straight to Vicki: Vicki's voice, and the voice from before Lucia is still remembered.
        let (vicki, kept3) = booking_voice_setting(&set, kept.as_ref(), Some("Vicki (EN)"));
        assert_eq!(vicki, "Vicki (EN)");
        assert_eq!(booking_voice_setting(&vicki, kept3.as_ref(), None).0, "Roxy (EN)");
    }

    #[test]
    fn booking_vicki_picks_the_first_folder_with_vicki_in_its_name() {
        let names = ["Jessica (EN)", "Roxy (EN)", "Roxy (EN)", "Vicki (EN)", "vicki 2 (DE)", "Secret Vicki (EN)"];
        // Offered in folder order; the secret one only with its switch on.
        assert_eq!(first_voice_containing(&names, &[0, 1, 2, 3, 4], "vicki"), Some(3));
        assert_eq!(first_voice_containing(&names, &[0, 1, 2, 4], "Vicki"), Some(4), "case does not matter");
        assert_eq!(first_voice_containing(&names, &[0, 1, 2, 5], VICKI_VOICE_NEEDLE), Some(5));
        assert_eq!(first_voice_containing(&names, &[0, 1, 2], "vicki"), None);
        assert_eq!(first_voice_containing(&names, &[0, 1, 2, 3], ""), None);
        // The order of the folders on offer decides, not the order of the indices.
        assert_eq!(first_voice_containing(&names, &[4, 3], "vicki"), Some(4));
    }

    #[test]
    fn a_vicki_booking_sets_the_voice_and_the_next_booking_gives_the_old_one_back() {
        // Auto before: Vicki's folder, then back to Auto.
        let (s, r) = booking_voice_setting("", None, Some("Vicki (EN)"));
        assert_eq!((s.as_str(), r.clone()), ("Vicki (EN)", Some((String::new(), "Vicki (EN)".to_owned()))));
        let (s2, r2) = booking_voice_setting(&s, r.as_ref(), None);
        assert_eq!((s2.as_str(), r2), ("", None));
        // Vicki twice in a row keeps the setting from before the first time.
        let (s, r) = booking_voice_setting("Roxy (EN)", None, Some("Vicki (EN)"));
        let (s, r) = booking_voice_setting(&s, r.as_ref(), Some("Vicki (EN)"));
        assert_eq!(r.as_ref().map(|(b, _)| b.as_str()), Some("Roxy (EN)"));
        assert_eq!(booking_voice_setting(&s, r.as_ref(), None).0, "Roxy (EN)");
        // Changed by hand while Vicki was booked: the hand-made choice stays.
        let (_, r) = booking_voice_setting("Roxy (EN)", None, Some("Vicki (EN)"));
        assert_eq!(booking_voice_setting("Jessica (EN)", r.as_ref(), None), ("Jessica (EN)".to_owned(), None));
        // Changed by hand and then Vicki again: what was chosen by hand comes back afterwards.
        let (s, r) = booking_voice_setting("Jessica (EN)", r.as_ref(), Some("Vicki (EN)"));
        assert_eq!(booking_voice_setting(&s, r.as_ref(), None).0, "Jessica (EN)");
        // Other bookings without an earlier Vicki booking change nothing.
        assert_eq!(booking_voice_setting("Roxy (EN)", None, None), ("Roxy (EN)".to_owned(), None));
        assert_eq!(booking_voice_setting("", None, None), (String::new(), None));
    }

    #[test]
    fn the_extra_girl_moans_with_another_voice_and_a_free_mouth() {
        // Her folders follow the scene's mood and pace...
        assert_eq!(extra_moans_for(0, 1.0), Cat::moans_for(0, 1.0));
        assert_eq!(extra_moans_for(0, 1.0)[0], Cat::Foreplay);
        assert_eq!(extra_moans_for(3, 2.0)[0], Cat::Fast);
        assert_eq!(extra_moans_for(2, 0.6)[0], Cat::Slow);
        // ...but in an oral position she is not the one with her mouth full: moans by pace.
        for speed in [0.5, 1.0, 1.6, 2.2] {
            assert_eq!(extra_moans_for(1, speed), Cat::moans_for(2, speed));
            assert_ne!(extra_moans_for(1, speed)[0], Cat::Oral, "at {speed}x");
        }
        // Never a phrase, an orgasm or chatter folder.
        for mood in 0..4 {
            for c in extra_moans_for(mood, 1.0) {
                assert_eq!(c.rel_dir()[0], "moans", "{c:?}");
            }
        }
        // Their voices: the offered ones in turn, starting after the partner's.
        assert_eq!(extra_voice(Some(0), &[0, 1, 2], 0), Some(1));
        assert_eq!(extra_voice(Some(0), &[0, 1, 2], 1), Some(2));
        assert_eq!(extra_voice(Some(0), &[0, 1, 2], 2), Some(0), "three girls, three voices: the third shares the partner's");
        assert_eq!(extra_voice(Some(2), &[0, 1, 2], 0), Some(0));
        // Two voices (Jessica, Roxy), partner Jessica: Roxy, Jessica, Roxy.
        assert_eq!([0, 1, 2].map(|s| extra_voice(Some(0), &[0, 1], s)), [Some(1), Some(0), Some(1)]);
        assert_eq!(extra_voice(Some(0), &[0], 2), Some(0));
        assert_eq!(extra_voice(None, &[3, 4], 0), Some(3));
        assert_eq!(extra_voice(None, &[3, 4], 1), Some(4));
        assert_eq!(extra_voice(Some(0), &[], 0), None);
        // Each girl's pitch differs from the recording (the partner) and from the other girls'.
        for a in 0..3 {
            assert!((extra_pitch(a) - 1.0).abs() >= 0.03 && (0.9..=1.1).contains(&extra_pitch(a)));
            for b in a + 1..3 {
                assert!((extra_pitch(a) - extra_pitch(b)).abs() >= 0.04, "slots {a} and {b}");
            }
        }
        assert_eq!(extra_pitch(3), extra_pitch(0));
    }

    #[test]
    fn extra_girl_orgasms_are_rare_by_default_and_follow_the_setting() {
        assert_eq!(extra_orgasm_level(), 1, "default: rare");
        assert_eq!(extra_orgasm_interval_ms(0), None, "off");
        assert_eq!(extra_orgasm_interval_ms(1), Some(240_000), "rare: about every four minutes per girl");
        let mut prev = u64::MAX;
        for level in 1..=4 {
            let ms = extra_orgasm_interval_ms(level).unwrap();
            assert!(ms < prev, "a higher level is more often");
            prev = ms;
        }
        assert_eq!(extra_orgasm_interval_ms(9), None);
        assert_eq!(extra_orgasm_choice_values().len(), 5);
        assert_eq!(parse_extra_orgasms("volume = 80\r\nextra_orgasms = 3\r\n"), Some(3));
        assert_eq!(parse_extra_orgasms("Extra_Orgasms=9"), Some(4));
        assert_eq!(parse_extra_orgasms("volume = 80\n; extra_orgasms = 2\n"), None, "a comment is no setting");
        assert_eq!(parse_extra_orgasms("extra_orgasms = often"), None);
    }
}
