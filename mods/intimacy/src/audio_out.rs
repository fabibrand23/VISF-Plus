//! The mod's sound outputs (VISF+ 3.2.3): a stream of 16-bit samples to the default audio device
//! (`waveOut`), used by the loops and extra voices (`scene_sfx`) and by her voice (`voice_pack`).
//!
//! Crackle has three causes outside the sound files, and each has its answer here:
//! - **The stream runs dry** because its thread comes too late (the game keeps every core busy
//!   while it loads): the threads that feed an output ask Windows for the priority it has for
//!   sound (`boost_thread`), and they never read files while something plays.
//! - **A sound is cut off** in the middle of a wave: `Fade` takes it out within 15 ms.
//! - **Several sounds together are too loud** and are cut flat: `Limiter` turns them down.
//!
//! When a stream still runs dry it is written to the log (`Feed`).

use std::time::Instant;
use windows_sys::Win32::Media::Audio::{
    HWAVEOUT, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_INQUEUE, waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset,
    waveOutUnprepareHeader, waveOutWrite,
};

const WAVE_FORMAT_PCM: u16 = 1;
const HEADER: u32 = size_of::<WAVEHDR>() as u32;

/// An open output with a queue of `count` buffers.
pub struct Output {
    h: HWAVEOUT,
    // (Windows keeps the addresses of both until the output is closed: they never move.)
    hdrs: Box<[WAVEHDR]>,
    bufs: Vec<Box<[i16]>>,
    pub rate: u32,
    pub channels: u16,
    /// The buffer that is refilled next: they play in the order they were written.
    next: usize,
}

impl Output {
    /// `chunk_ms` per buffer, `count` buffers.
    pub fn open(rate: u32, channels: u16, chunk_ms: u32, count: usize) -> Option<Self> {
        if rate == 0 || channels == 0 || count == 0 {
            return None;
        }
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * channels as u32 * 2,
            nBlockAlign: channels * 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut h: HWAVEOUT = std::ptr::null_mut();
        // SAFETY: a plain open with our format and no callback.
        let rc = unsafe { waveOutOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, 0) };
        if rc != 0 || h.is_null() {
            return None;
        }
        let len = (rate * chunk_ms / 1_000).max(1) as usize * channels as usize;
        let mut out = Self {
            h,
            hdrs: vec![WAVEHDR::default(); count].into_boxed_slice(),
            bufs: (0..count).map(|_| vec![0i16; len].into_boxed_slice()).collect(),
            rate,
            channels,
            next: 0,
        };
        for i in 0..count {
            out.hdrs[i].lpData = out.bufs[i].as_mut_ptr().cast();
            out.hdrs[i].dwBufferLength = (len * 2) as u32;
            // SAFETY: header and buffer live as long as the output (`Drop` takes them back first).
            if unsafe { waveOutPrepareHeader(out.h, &mut out.hdrs[i], HEADER) } != 0 {
                return None; // `Drop` closes the output
            }
        }
        Some(out)
    }

    fn queued(&self, i: usize) -> bool {
        // The audio system clears this flag from its own thread when the buffer has played.
        // (`WAVEHDR` is a packed struct: read the field through a raw pointer.)
        // SAFETY: a field of our own header.
        let flags = unsafe { std::ptr::addr_of!(self.hdrs[i].dwFlags).read_volatile() };
        flags & WHDR_INQUEUE != 0
    }

    /// Nothing is waiting to be played.
    pub fn all_played(&self) -> bool {
        (0..self.hdrs.len()).all(|i| !self.queued(i))
    }

    /// Refills every buffer that has played, in order. Returns how many, or `None` if the device
    /// refused one (it is gone, e.g. another output was chosen in Windows).
    pub fn pump(&mut self, mut fill: impl FnMut(&mut [i16])) -> Option<usize> {
        let mut done = 0;
        while done < self.hdrs.len() && !self.queued(self.next) {
            let i = self.next;
            fill(&mut self.bufs[i]);
            // SAFETY: a prepared header of ours that is not queued.
            if unsafe { waveOutWrite(self.h, &mut self.hdrs[i], HEADER) } != 0 {
                return None;
            }
            self.next = (i + 1) % self.hdrs.len();
            done += 1;
        }
        Some(done)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: our own output; the reset takes every buffer out of the queue first.
        unsafe {
            waveOutReset(self.h);
            for hdr in self.hdrs.iter_mut() {
                waveOutUnprepareHeader(self.h, hdr, HEADER);
            }
            waveOutClose(self.h);
        }
    }
}

/// Asks Windows to run the calling thread ahead of ordinary work, as sound programs do. The
/// thread may only do short work from then on.
pub fn boost_thread(what: &str) {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    type Characteristics = unsafe extern "system" fn(*const u16, *mut u32) -> *mut core::ffi::c_void;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: documented calls with names of ours; `avrt.dll` stays loaded.
    let mmcss = unsafe {
        let dll = LoadLibraryW(wide("avrt.dll").as_ptr());
        let set = if dll.is_null() { None } else { GetProcAddress(dll, c"AvSetMmThreadCharacteristicsW".as_ptr().cast()) };
        set.is_some_and(|f| {
            let f: Characteristics = std::mem::transmute(f);
            let mut task = 0u32;
            !f(wide("Audio").as_ptr(), &mut task).is_null()
        })
    };
    // SAFETY: the calling thread itself.
    let raised = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) } != 0;
    tracing::info!("intimacy[sound]: {what}: thread runs as sound (mmcss={mmcss}, priority raised={raised})");
}

// ---------------------------------------------------------------------------------------------
// Watching the stream

/// How often the log says that a stream ran dry, at most.
const TELL_EVERY_MS: u64 = 10_000;

/// Pure part of `Feed`: what happened since the last line in the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Dry {
    times: u32,
    longest_ms: u64,
    total: u32,
    told_ms: Option<u64>,
}

impl Dry {
    /// The stream ran dry after `pause_ms` without a refill. `Some((times, longest pause, times
    /// in all))`: tell it now.
    fn note(&mut self, pause_ms: u64, now_ms: u64) -> Option<(u32, u64, u32)> {
        self.times += 1;
        self.total += 1;
        self.longest_ms = self.longest_ms.max(pause_ms);
        if self.told_ms.is_some_and(|t| now_ms.saturating_sub(t) < TELL_EVERY_MS) {
            return None;
        }
        let told = (self.times, self.longest_ms, self.total);
        *self = Self { total: self.total, told_ms: Some(now_ms), ..Self::default() };
        Some(told)
    }
}

/// Watches one stream: did its thread come in time?
pub struct Feed {
    what: &'static str,
    start: Instant,
    last: Option<Instant>,
    dry: Dry,
}

impl Feed {
    pub fn new(what: &'static str) -> Self {
        Self { what, start: Instant::now(), last: None, dry: Dry::default() }
    }

    /// Before a refill of an output that should be playing.
    pub fn before(&mut self, out: &Output) {
        let now = Instant::now();
        if let Some(last) = self.last.filter(|_| out.all_played()) {
            let pause = now.duration_since(last).as_millis() as u64;
            if let Some((times, longest, total)) = self.dry.note(pause, now.duration_since(self.start).as_millis() as u64) {
                tracing::warn!("intimacy[sound]: {}: the sound ran dry {times}x (up to {longest} ms late; {total}x in all)", self.what);
            }
        }
        self.last = Some(now);
    }

    /// Nothing is to be played any more: the next start is no pause.
    pub fn rest(&mut self) {
        self.last = None;
    }
}

// ---------------------------------------------------------------------------------------------
// Pure: fades and the limiter

/// A sound that is taken away goes out within this time.
pub const CUT_MS: u32 = 15;

/// Counts a sound out: 1 at first, 0 after `frames` steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fade {
    left: u32,
    frames: u32,
}

impl Fade {
    pub fn out(rate: u32) -> Self {
        let frames = (rate * CUT_MS / 1_000).max(1);
        Self { left: frames, frames }
    }

    /// The gain of the next frame.
    pub fn step(&mut self) -> f32 {
        let g = self.left as f32 / self.frames as f32;
        self.left = self.left.saturating_sub(1);
        g
    }

    pub fn is_over(&self) -> bool {
        self.left == 0
    }
}

/// Turns a sum of sounds down while it is too loud, instead of cutting its tops off (which
/// crackles). Quiet enough sound passes untouched.
#[derive(Clone, Copy, Debug)]
pub struct Limiter {
    gain: f32,
    back: f32,
}

impl Limiter {
    /// Nothing gets louder than this.
    const TOP: f32 = 31_000.0;

    pub const fn new(rate: u32) -> Self {
        // Back to full volume within about a quarter of a second.
        Self { gain: 1.0, back: 8.0 / rate as f32 }
    }

    pub fn step(&mut self, x: f32) -> f32 {
        self.gain += (1.0 - self.gain) * self.back;
        if self.gain > 0.9999 {
            self.gain = 1.0;
        }
        let loud = x.abs() * self.gain;
        if loud > Self::TOP {
            self.gain *= Self::TOP / loud;
        }
        x * self.gain
    }
}

/// Pure: takes the step out of the place where a loop begins again. Only if it is clearly
/// rougher than the sound around it: then both ends go to silence within 4 ms.
pub fn smooth_seam(samples: &mut [i16], rate: u32) -> bool {
    let n = samples.len();
    if n < 400 {
        return false;
    }
    let step = |a: i16, b: i16| (a as i32 - b as i32).abs();
    let near: i32 = samples[..40].windows(2).chain(samples[n - 40..].windows(2)).map(|w| step(w[0], w[1])).sum::<i32>() / 78;
    let seam = step(samples[0], samples[n - 1]);
    if seam < 1_500 || seam * 2 < near * 3 {
        return false;
    }
    crate::voice_pack::fade_edges(samples, 1, (rate * 4 / 1_000) as usize);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_sound_goes_out_without_a_step() {
        let mut f = Fade::out(22_050);
        let gains: Vec<f32> = std::iter::from_fn(|| (!f.is_over()).then(|| f.step())).collect();
        assert_eq!(gains.len(), 330, "15 ms");
        assert_eq!(gains[0], 1.0);
        assert!(gains.windows(2).all(|w| w[0] > w[1] && w[0] - w[1] < 0.004));
        assert!(*gains.last().unwrap() < 0.004);
        assert_eq!(f.step(), 0.0);
    }

    #[test]
    fn loud_sums_are_turned_down_and_not_cut_flat() {
        let mut l = Limiter::new(22_050);
        // Normal sound: untouched.
        for x in [0.0f32, 12_000.0, -30_000.0, 500.0] {
            assert_eq!(l.step(x), x);
        }
        // Three sounds at once: a tone with twice the room there is.
        let tone = |i: usize| 62_000.0 * (std::f32::consts::TAU * 300.0 * i as f32 / 22_050.0).sin();
        let out: Vec<f32> = (0..22_050).map(|i| l.step(tone(i))).collect();
        assert!(out.iter().all(|v| v.abs() <= 31_000.5));
        // No flat tops: cutting them off would leave more than half of the samples at the limit.
        let flat = out[2_000..].iter().filter(|v| v.abs() > 30_900.0).count();
        assert!(flat * 10 < out.len(), "{flat} samples at the limit");
        // And it comes back.
        for _ in 0..22_050 {
            l.step(0.0);
        }
        assert!((l.step(10_000.0) - 10_000.0).abs() < 20.0);
    }

    #[test]
    fn only_a_rough_seam_is_smoothed() {
        // A tone that ends at its top: a click every round.
        let mut rough: Vec<i16> = (0..5_000).map(|i| (12_000.0 * (i as f32 * 0.0503).sin()) as i16).collect();
        let cut = rough.iter().position(|v| *v > 11_900).unwrap() + 1;
        rough.truncate(4_000 + cut);
        let (a, b) = (rough[0] as i32, rough[rough.len() - 1] as i32);
        let middle = rough[2_000];
        if (a - b).abs() >= 1_500 {
            assert!(smooth_seam(&mut rough, 22_050));
            assert_eq!((rough[0], rough[rough.len() - 1], rough[2_000]), (0, 0, middle));
        }
        let mut forced: Vec<i16> = vec![0; 1_000];
        forced.extend(vec![9_000i16; 1_000]);
        assert!(smooth_seam(&mut forced, 22_050));
        assert_eq!((forced[0], forced[1_999]), (0, 0));
        // Noise whose seam is no rougher than itself, and a clean loop: left alone.
        let mut noise: Vec<i16> = (0..2_000).map(|i| if i % 2 == 0 { 4_000 } else { -4_000 }).collect();
        let before = noise.clone();
        assert!(!smooth_seam(&mut noise, 22_050));
        assert_eq!(noise, before);
        assert!(!smooth_seam(&mut vec![0i16; 2_000], 22_050));
    }

    #[test]
    fn the_log_hears_of_a_dry_stream_once_in_a_while() {
        let mut d = Dry::default();
        assert_eq!(d.note(210, 1_000), Some((1, 210, 1)), "the first one at once");
        assert_eq!(d.note(300, 2_000), None);
        assert_eq!(d.note(250, 5_000), None);
        assert_eq!(d.note(220, 11_000), Some((3, 300, 4)));
        assert_eq!(d.note(220, 12_000), None);
    }
}
