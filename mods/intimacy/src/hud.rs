//! VISF HUD (VISF Teleport Edition): one small panel at the bottom left of the game window, styled
//! after mod-menu panels (dark translucent panel, title bar with an accent line, label/value rows,
//! toggle pills, key badges in a footer). It replaces every native on-screen toast of the mod.
//!
//! - **In a scene:** her voice, position, speed, the orgasm state (grey "in N s" with a filling bar
//!   while locked, white "READY", pink highlighted row while she comes), dirty talk ON/OFF, and the
//!   current buttons (controller or keyboard, whichever was used last).
//! - **Free roam with a booked partner waiting:** who waits where, how far, and the buttons to
//!   teleport to her or to have her brought to you.
//! - **Messages:** everything the mod used to print as a big native toast appears here as a small
//!   text block for a few seconds.
//!
//! Drawn by a tiny always-on-top, click-through, non-activating layered window owned by its own
//! thread (GDI), so it never takes focus, never shows in the taskbar and never touches game memory.
//! It is only visible while the game window is in the foreground and the game is not paused.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC,
    GetTextExtentPoint32W, InvalidateRect, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, HTTRANSPARENT, HWND_TOPMOST, IsIconic, LWA_ALPHA, MSG, RegisterClassExW,
    SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
    TranslateMessage, WM_NCHITTEST, WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::climax::ClimaxPhase;
use crate::keybinds::{Action, PadAction};

// ============================================================================
// Palette (dark panel, pink / cyan accents)
// ============================================================================

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

pub const PANEL: u32 = rgb(14, 12, 19);
pub const STRIPE: u32 = rgb(21, 18, 28);
pub const TITLE_BG: u32 = rgb(8, 7, 12);
pub const FOOTER_BG: u32 = rgb(8, 7, 12);
pub const BORDER: u32 = rgb(58, 50, 74);
pub const ACCENT: u32 = rgb(255, 62, 165);
pub const ACCENT2: u32 = rgb(46, 230, 255);
/// Row highlight while she comes.
pub const HOT_BG: u32 = rgb(62, 18, 46);
pub const WHITE: u32 = rgb(245, 242, 250);
/// Labels and hint text.
pub const DIM: u32 = rgb(170, 162, 186);
/// "Not yet / off" states.
pub const GREY: u32 = rgb(112, 106, 126);
pub const TRACK: u32 = rgb(42, 37, 54);
pub const BADGE_BG: u32 = rgb(36, 31, 47);
pub const BADGE_BORDER: u32 = rgb(92, 83, 112);
const ALPHA: u8 = 232;

// ============================================================================
// Content model (pure)
// ============================================================================

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub label_color: u32,
    pub value_color: u32,
    /// Draws an ON/OFF pill next to the value.
    pub toggle: Option<bool>,
    /// Progress bar along the bottom of the row: `(0.0..=1.0, colour)`.
    pub bar: Option<(f32, u32)>,
    /// Highlighted row (accent bar on the left, tinted background).
    pub hot: bool,
}

impl Row {
    fn plain(label: &str, value: impl Into<String>) -> Self {
        Self { label: label.to_owned(), value: value.into(), label_color: DIM, value_color: WHITE, toggle: None, bar: None, hot: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub keys: Vec<String>,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    /// Small text on the right of the title bar ("SCENE", "PARTNER", "").
    pub context: String,
    pub rows: Vec<Row>,
    pub notices: Vec<Notice>,
    pub hints: Vec<Hint>,
    /// Place the panel above the minimap instead of in the very corner.
    pub above_map: bool,
    /// Small grey lines under the rows (the audio files that are playing).
    pub footnotes: Vec<String>,
}

/// Sound facts for the panel (see `with_audio`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AudioInfo {
    /// What loops under the position ("Clapping, fast", "off", ...); empty = no row.
    pub sound: String,
    /// Voice volume (%) and, in a scene, the loop volume (%).
    pub voice_pct: u32,
    pub sound_pct: Option<u32>,
    /// Her distance to the camera (m) and the volume it leaves (%); `None` = switch off / unknown.
    pub distance: Option<(f32, u32)>,
    /// "Show Audio Files": the voice clip that plays or played last, and in a scene the loop
    /// file (empty = none).
    pub files: Option<(String, Option<String>)>,
}

/// Pure: the last `max` characters of `s`, with a leading "..." if it was cut (file paths: the
/// file name matters most).
pub fn tail(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_owned();
    }
    let keep = max.saturating_sub(3);
    format!("...{}", s.chars().skip(n - keep).collect::<String>())
}

/// Pure: adds the sound rows (what loops, volumes, distance) and, with "Show Audio Files", the
/// two small file lines to a scene or "with you" panel.
pub fn with_audio(mut c: Content, a: &AudioInfo) -> Content {
    if !a.sound.is_empty() {
        c.rows.push(Row::plain("Sound", truncate(&a.sound, 28)));
    }
    let volume = match a.sound_pct {
        Some(s) => format!("Voice {}%  Sounds {s}%", a.voice_pct),
        None => format!("Voice {}%", a.voice_pct),
    };
    c.rows.push(Row::plain("Volume", volume));
    if let Some((d, pct)) = a.distance {
        let mut row = Row::plain("Distance", format!("{d:.1} m  (volume {pct}%)"));
        if pct < 100 {
            row.value_color = ACCENT2;
        }
        c.rows.push(row);
    }
    if let Some((clip, loop_file)) = &a.files {
        let or_dash = |s: &str| if s.is_empty() { "-".to_owned() } else { tail(s, 44) };
        c.footnotes.push(format!("Voice file: {}", or_dash(clip)));
        if let Some(l) = loop_file {
            c.footnotes.push(format!("Loop file: {}", or_dash(l)));
        }
    }
    c
}

pub(crate) struct PairInfo {
    pub scene: SceneInfo,
    pub voice: String,
    pub orgasm: OrgasmState,
    pub bend: f32,
    pub man: &'static str,
    pub man_changing: bool,
    pub target: &'static str,
    pub audio: AudioInfo,
}

fn pair_content(pair: &PairInfo, binds: &BindNames, notices: Vec<Notice>, kbm: bool, b: &crate::keybinds::Bindings) -> Content {
    let mut c = scene_content(&pair.scene, &pair.voice, pair.orgasm, 0, binds, notices, above_map());
    c.rows.retain(|r| r.label != "Dirty talk");
    let man = truncate(pair.man, 26);
    c.rows.insert(5, Row::plain("Man", if pair.man_changing { format!("{man} ...") } else { man }));
    c.rows.insert(6, Row::plain("Angle", format!("{:+.0}°", pair.bend)));
    c.rows.insert(7, Row::plain("Move", pair.target));
    c.hints.retain(|h| !matches!(h.label.as_str(), "Talk" | "Girls" | "Sounds" | "Tempo" | "420" | "+Girl" | "End"));
    let name = |pa, a| {
        if kbm { key_name(b.get(a)) }
        else if matches!(pa, PadAction::ErectUp | PadAction::ErectDown) { pretty_bind(&b.pair_angle(pa).format_ini()) }
        else { pretty_bind(&b.get_pad(pa).format_ini()) }
    };
    let mv = pretty_bind(&b.get_pad(PadAction::MoveMod).format_ini());
    let target = if kbm { key_name(b.get(Action::NudgeTarget)) } else { format!("{mv}+R3") };
    c.hints.extend([
        hint(&[&name(PadAction::ErectDown, Action::ErectDown), &name(PadAction::ErectUp, Action::ErectUp)], "Angle"),
        hint(&[&name(PadAction::PrevPack, Action::PrevPack), &name(PadAction::NextPack, Action::NextPack)], "Pack"),
        hint(&[&target], "Target"),
        if kbm { None } else { hint(&[&format!("{mv}+Sticks")], "Move") },
        hint(&[&name(PadAction::ResetPos, Action::NudgeReset)], "Reset"),
        hint(&[&name(PadAction::NextGirl, Action::NextGirl)], "Woman"),
        hint(&[&name(PadAction::NextExtras, Action::NextExtras)], "Man"),
        hint(&[&binds.end], "Leave editor"),
    ].into_iter().flatten());
    with_audio(c, &pair.audio)
}

/// Orgasm state for the status row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OrgasmState {
    /// Position still locked for this long.
    Locked { remaining_ms: u64 },
    Ready,
    /// Running orgasm: phase and overall progress `0.0..=1.0`.
    Active { phase: ClimaxPhase, progress: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneInfo {
    pub stage_label: String,
    pub stage_idx: usize,
    pub stage_total: usize,
    pub speed: f32,
    /// Who she currently looks like ("Original" or a roster girl) and whether a change is running.
    pub girl: String,
    pub girl_changing: bool,
    /// VISF+ 3.1.1: her top, bottom, shoes and tattoos once the clothes keys changed one.
    pub outfit: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PartnerView {
    Waiting { name: String, area: String, dist_m: Option<f32> },
    Coming { name: String },
    /// She follows Jason around (on foot or in his car) and chatters.
    Following { name: String, voice: String, talk_level: u32, in_car: bool },
}

/// Readable bind names for the device used last.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BindNames {
    pub orgasm: String,
    pub voice: String,
    pub talk: String,
    pub speed_up: String,
    pub speed_down: String,
    pub next: String,
    pub prev: String,
    pub end: String,
    pub teleport: String,
    pub call_here: String,
    pub girl: String,
    /// Keyboard only (shown whatever device was used last): loop on/off, loop tempo down / up.
    pub sounds: String,
    pub sound_slower: String,
    pub sound_faster: String,
    /// Keyboard only: animation speed in steps of 0.1, down / up.
    pub speed_fine_down: String,
    pub speed_fine_up: String,
    /// Long orgasm ("hold LB+L3" on a controller).
    pub long_orgasm: String,
    /// Keyboard only: the joint ("-" while "420" is off or the scene is not Jason's).
    pub smoke: String,
    /// Keyboard only: one more extra girl.
    pub call_girl: String,
    /// Only the extra girls around the scene change.
    pub extras: String,
    /// Her top, bottom, shoes and tattoos, one key each ("5 6 Y Z", "RB+Y/A/X/B").
    pub clothes: String,
}

/// Pure: several binds as one short name: "RB+Y/A/X/B" if they share the held button, else one
/// after the other; unbound ones are left out.
pub fn joined_binds(names: &[String]) -> String {
    let bound: Vec<&str> = names.iter().map(String::as_str).filter(|n| *n != "-").collect();
    let Some(first) = bound.first() else { return "-".to_owned() };
    if let Some((held, _)) = first.rsplit_once('+').filter(|(h, _)| !h.is_empty()) {
        let last: Vec<&str> = bound.iter().filter_map(|n| n.strip_prefix(held)?.strip_prefix('+')).collect();
        if last.len() == bound.len() {
            return format!("{held}+{}", last.join("/"));
        }
    }
    bound.join(" ")
}

/// Pure: readable short name of a binding as stored in intimacy-keys.ini (`LB+DpadUp` -> `LB+↑`).
pub fn pretty_bind(raw: &str) -> String {
    let first = raw.split(',').next().unwrap_or("").trim();
    if first.is_empty() || first.eq_ignore_ascii_case("none") {
        return "-".to_owned();
    }
    first
        .split('+')
        .map(|p| match p.trim() {
            "DpadUp" => "↑",
            "DpadDown" => "↓",
            "DpadLeft" => "←",
            "DpadRight" => "→",
            "Back" => "View",
            "Start" => "Menu",
            "Plus" | "NumpadAdd" => "+",
            "Minus" | "NumpadSub" => "-",
            "RightBracket" => "]",
            "LeftBracket" => "[",
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            "Period" => ".",
            "Comma" => ",",
            "Semicolon" => ";",
            "Quote" => "'",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Pure: `s` shortened to `max` characters with an ellipsis.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

pub fn format_distance(m: f32) -> String {
    if m < 1000.0 { format!("{m:.0} m") } else { format!("{:.1} km", m / 1000.0) }
}

fn hint(keys: &[&str], label: &str) -> Option<Hint> {
    let keys: Vec<String> = keys.iter().filter(|k| !k.is_empty() && **k != "-").map(|k| (*k).to_owned()).collect();
    (!keys.is_empty()).then(|| Hint { keys, label: label.to_owned() })
}

/// Pure: the in-scene panel.
pub fn scene_content(
    info: &SceneInfo,
    voice: &str,
    orgasm: OrgasmState,
    talk_level: u32,
    b: &BindNames,
    notices: Vec<Notice>,
    above_map: bool,
) -> Content {
    let unlock = crate::climax::UNLOCK_AFTER_MS as f32;
    let orgasm_row = match orgasm {
        OrgasmState::Locked { remaining_ms } => Row {
            label: "Orgasm".to_owned(),
            value: format!("in {} s", remaining_ms.div_ceil(1000)),
            label_color: GREY,
            value_color: GREY,
            toggle: None,
            bar: Some(((1.0 - remaining_ms as f32 / unlock).clamp(0.0, 1.0), GREY)),
            hot: false,
        },
        OrgasmState::Ready | OrgasmState::Active { phase: ClimaxPhase::Done, .. } => Row {
            label: "Orgasm".to_owned(),
            value: "READY".to_owned(),
            label_color: WHITE,
            value_color: WHITE,
            toggle: None,
            bar: Some((1.0, WHITE)),
            hot: false,
        },
        OrgasmState::Active { phase, progress } => Row {
            label: "Orgasm".to_owned(),
            value: match phase {
                ClimaxPhase::Build => "BUILDING UP",
                ClimaxPhase::Peak => "COMING!",
                _ => "AFTERGLOW",
            }
            .to_owned(),
            label_color: WHITE,
            value_color: ACCENT,
            toggle: None,
            bar: Some((progress.clamp(0.0, 1.0), ACCENT)),
            hot: true,
        },
    };
    let talk_on = talk_level > 0;
    let talk_row = Row {
        label: "Dirty talk".to_owned(),
        value: if talk_on { format!("{talk_level}/{}", crate::voice_pack::TALK_LEVEL_MAX) } else { "OFF".to_owned() },
        label_color: DIM,
        value_color: if talk_on { WHITE } else { GREY },
        toggle: Some(talk_on),
        bar: None,
        hot: false,
    };
    let girl_row = Row {
        label: "Girl".to_owned(),
        value: if info.girl_changing { format!("{} ...", truncate(&info.girl, 22)) } else { truncate(&info.girl, 26) },
        label_color: DIM,
        value_color: if info.girl_changing { ACCENT2 } else { WHITE },
        toggle: None,
        bar: None,
        hot: false,
    };
    let position = format!("{}  {}/{}", truncate(&info.stage_label, 24), info.stage_idx + 1, info.stage_total.max(1));
    Content {
        context: "SCENE".to_owned(),
        rows: vec![
            Row::plain("Voice", truncate(voice, 28)),
            Row::plain("Position", position),
            Row::plain("Speed", format!("{:.1}x", info.speed)),
            orgasm_row,
            talk_row,
            girl_row,
        ]
        .into_iter()
        .chain(info.outfit.iter().map(|(label, what)| Row::plain(label, truncate(what, 30))))
        .collect(),
        notices,
        hints: [
            hint(&[&b.orgasm], "Orgasm"),
            hint(&[&b.long_orgasm], "Long orgasm"),
            hint(&[&b.voice], "Voice"),
            hint(&[&b.talk], "Talk"),
            hint(&[&b.girl, &b.extras], "Girls"),
            hint(&[&b.sounds], "Sounds"),
            hint(&[&b.sound_slower, &b.sound_faster], "Tempo"),
            hint(&[&b.speed_up, &b.speed_down], "Speed"),
            hint(&[&b.speed_fine_down, &b.speed_fine_up], "Speed 0.1"),
            hint(&[&b.smoke], "420"),
            hint(&[&b.call_girl], "+Girl"),

            hint(&[&b.clothes], "Clothes"),
            hint(&[&b.next, &b.prev], "Position"),
            hint(&[&b.end], "End"),
        ]
        .into_iter()
        .flatten()
        .collect(),
        above_map,
        footnotes: Vec::new(),
    }
}

/// Pure: the free-roam panel while a booked partner waits or is on her way.
pub fn partner_content(p: &PartnerView, b: &BindNames, notices: Vec<Notice>, call_fee_usd: u32) -> Content {
    let (rows, hints) = match p {
        PartnerView::Waiting { name, area, dist_m } => {
            let mut rows = vec![Row::plain("Partner", truncate(name, 28)), Row::plain("Waiting at", truncate(area, 36))];
            if let Some(d) = dist_m {
                rows.push(Row::plain("Distance", format_distance(*d)));
            }
            let hints = [
                hint(&[&b.teleport], "Teleport to her"),
                hint(&[&b.call_here], &format!("Bring her here ${call_fee_usd}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            (rows, hints)
        }
        PartnerView::Coming { name } => {
            let mut status = Row::plain("Status", "On her way to you");
            status.value_color = ACCENT2;
            (vec![Row::plain("Partner", truncate(name, 28)), status], Vec::new())
        }
        PartnerView::Following { name, voice, talk_level, in_car } => {
            let talk_on = *talk_level > 0;
            let talk = Row {
                label: "Dirty talk".to_owned(),
                value: if talk_on { format!("{talk_level}/{}", crate::voice_pack::TALK_LEVEL_MAX) } else { "OFF".to_owned() },
                label_color: DIM,
                value_color: if talk_on { WHITE } else { GREY },
                toggle: Some(talk_on),
                bar: None,
                hot: false,
            };
            let rows = vec![
                Row::plain("Partner", truncate(name, 28)),
                Row::plain("Voice", truncate(voice, 28)),
                talk,
                Row::plain("Where", if *in_car { "In the car" } else { "On foot" }),
            ];
            let context = "WITH YOU".to_owned();
            return Content { context, rows, notices, hints: Vec::new(), above_map: true, footnotes: Vec::new() };
        }
    };
    Content { context: "PARTNER".to_owned(), rows, notices, hints, above_map: true, footnotes: Vec::new() }
}

/// Pure: messages only (no scene, no partner).
pub fn notice_content(notices: Vec<Notice>) -> Content {
    Content { context: String::new(), rows: Vec::new(), notices, hints: Vec::new(), above_map: true, footnotes: Vec::new() }
}

// ============================================================================
// Layout plan (pure, given a text measurer)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontId {
    Row,
    RowBold,
    Small,
    SmallBold,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub font_row: i32,
    pub font_small: i32,
    pub font_title: i32,
    pub pad: i32,
    pub gap: i32,
    pub row_h: i32,
    pub title_h: i32,
    pub hint_h: i32,
    pub bar_h: i32,
    pub sel_w: i32,
    pub min_inner: i32,
    pub max_inner: i32,
}

/// Pure: sizes for a game client area height. Everything scales with the resolution (1080p = 1.0).
pub fn metrics(client_h: i32) -> Metrics {
    let s = (client_h as f32 / 1080.0).clamp(0.67, 2.0);
    let px = |v: f32| (v * s).round() as i32;
    Metrics {
        font_row: px(15.0).max(12),
        font_small: px(12.0).max(10),
        font_title: px(12.0).max(10),
        pad: px(10.0).max(6),
        gap: px(6.0).max(4),
        row_h: px(23.0).max(17),
        title_h: px(22.0).max(16),
        hint_h: px(21.0).max(15),
        bar_h: px(3.0).max(2),
        sel_w: px(3.0).max(2),
        min_inner: px(270.0),
        max_inner: px(400.0),
    }
}

#[cfg(test)]
impl Metrics {
    pub fn font_px(&self, f: FontId) -> i32 {
        match f {
            FontId::Row | FontId::RowBold => self.font_row,
            FontId::Small | FontId::SmallBold => self.font_small,
            FontId::Title => self.font_title,
        }
    }
}

pub trait Measure {
    /// `(width, height)` of a single line.
    fn text(&self, font: FontId, s: &str) -> (i32, i32);
    /// Height of `s` word-wrapped to `width`.
    fn wrapped_h(&self, font: FontId, s: &str, width: i32) -> i32;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Fill { x: i32, y: i32, w: i32, h: i32, color: u32 },
    Gradient { x: i32, y: i32, w: i32, h: i32, from: u32, to: u32 },
    Text { x: i32, y: i32, font: FontId, color: u32, text: String },
    Wrapped { x: i32, y: i32, w: i32, h: i32, font: FontId, color: u32, text: String },
}

/// The name in the panel's title bar.
pub const TITLE: &str = "VISF+";

/// Pure: the version next to the name in the title bar, e.g. "v1.0.3".
pub fn version_label() -> String {
    format!("v{}", crate::VISF_PLUS_VERSION)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub w: i32,
    pub h: i32,
    pub m: Metrics,
    pub items: Vec<Item>,
}

/// Pure: complete draw list of the panel (painter's order) and its size.
pub fn build_plan(c: &Content, m: Metrics, ms: &dyn Measure) -> Plan {
    let (pad, gap) = (m.pad, m.gap);
    let tog_h = (m.row_h * 5 / 10).max(8);
    let tog_w = tog_h * 2;
    let badge_pad = (gap * 2 / 3).max(3);

    // Inner width: wide enough for every row, within [min_inner, max_inner].
    let mut inner = m.min_inner;
    for r in &c.rows {
        let lw = ms.text(FontId::Row, &r.label).0;
        let vw = ms.text(FontId::RowBold, &r.value).0;
        let tw = if r.toggle.is_some() { tog_w + gap } else { 0 };
        inner = inner.max(lw + 3 * gap + vw + tw);
    }
    for f in &c.footnotes {
        inner = inner.max(ms.text(FontId::Small, f).0);
    }
    // The title bar: the name, the version next to it (small), the context at the right.
    let (title_w, th) = ms.text(FontId::Title, TITLE);
    let version = version_label();
    let (ver_w, ver_h) = ms.text(FontId::Small, &version);
    let context_w = if c.context.is_empty() { 0 } else { ms.text(FontId::Small, &c.context).0 + 2 * gap };
    inner = inner.max(title_w + gap + ver_w + context_w);
    let inner = inner.min(m.max_inner);
    let w = inner + 2 * pad;
    let mut items = Vec::new();
    let mut y = 0;

    // Title bar with the accent line.
    items.push(Item::Fill { x: 0, y, w, h: m.title_h, color: TITLE_BG });
    items.push(Item::Text { x: pad, y: y + (m.title_h - 2 - th) / 2, font: FontId::Title, color: ACCENT, text: TITLE.to_owned() });
    items.push(Item::Text {
        x: pad + title_w + gap,
        y: y + (m.title_h - 2 - ver_h) / 2,
        font: FontId::Small,
        color: DIM,
        text: version,
    });
    if !c.context.is_empty() {
        let (cw, ch) = ms.text(FontId::Small, &c.context);
        items.push(Item::Text {
            x: w - pad - cw,
            y: y + (m.title_h - 2 - ch) / 2,
            font: FontId::Small,
            color: DIM,
            text: c.context.clone(),
        });
    }
    items.push(Item::Gradient { x: 0, y: m.title_h - 2, w, h: 2, from: ACCENT, to: ACCENT2 });
    y += m.title_h;

    // Rows.
    for (i, r) in c.rows.iter().enumerate() {
        let bg = if r.hot {
            HOT_BG
        } else if i % 2 == 1 {
            STRIPE
        } else {
            PANEL
        };
        items.push(Item::Fill { x: 0, y, w, h: m.row_h, color: bg });
        if r.hot {
            items.push(Item::Fill { x: 0, y, w: m.sel_w, h: m.row_h, color: ACCENT });
        }
        let lift = if r.bar.is_some() { m.bar_h / 2 + 1 } else { 0 };
        let (_, lh) = ms.text(FontId::Row, &r.label);
        items.push(Item::Text { x: pad, y: y + (m.row_h - lh) / 2 - lift, font: FontId::Row, color: r.label_color, text: r.label.clone() });
        let (vw, vh) = ms.text(FontId::RowBold, &r.value);
        let mut right = w - pad;
        if let Some(on) = r.toggle {
            let ty = y + (m.row_h - tog_h) / 2;
            items.push(Item::Fill { x: right - tog_w, y: ty, w: tog_w, h: tog_h, color: if on { ACCENT } else { TRACK } });
            let knob = tog_h - 4;
            let kx = if on { right - 2 - knob } else { right - tog_w + 2 };
            items.push(Item::Fill { x: kx, y: ty + 2, w: knob, h: knob, color: if on { WHITE } else { GREY } });
            right -= tog_w + gap;
        }
        items.push(Item::Text {
            x: right - vw,
            y: y + (m.row_h - vh) / 2 - lift,
            font: FontId::RowBold,
            color: r.value_color,
            text: r.value.clone(),
        });
        if let Some((frac, color)) = r.bar {
            let by = y + m.row_h - m.bar_h - 1;
            items.push(Item::Fill { x: pad, y: by, w: inner, h: m.bar_h, color: TRACK });
            let fw = ((inner as f32) * frac.clamp(0.0, 1.0)).round() as i32;
            if fw > 0 {
                items.push(Item::Fill { x: pad, y: by, w: fw, h: m.bar_h, color });
            }
        }
        y += m.row_h;
    }

    // Footnotes: small grey lines (audio files).
    if !c.footnotes.is_empty() {
        let line_h = ms.text(FontId::Small, "Ag").1 + 2;
        let block_h = c.footnotes.len() as i32 * line_h + pad / 2;
        items.push(Item::Fill { x: 0, y, w, h: block_h, color: PANEL });
        let mut fy = y + pad / 4;
        for f in &c.footnotes {
            items.push(Item::Text { x: pad, y: fy, font: FontId::Small, color: GREY, text: f.clone() });
            fy += line_h;
        }
        y += block_h;
    }

    // Messages.
    if !c.notices.is_empty() {
        let sizes: Vec<(i32, i32)> = c
            .notices
            .iter()
            .map(|n| (ms.text(FontId::SmallBold, &n.title).1, ms.wrapped_h(FontId::Small, &n.body, inner)))
            .collect();
        let block_h = pad / 2 + sizes.iter().map(|(t, b)| t + 2 + b + pad / 2).sum::<i32>();
        items.push(Item::Fill { x: 0, y, w, h: block_h, color: PANEL });
        if !c.rows.is_empty() {
            items.push(Item::Fill { x: 0, y, w, h: 1, color: BORDER });
        }
        let mut ny = y + pad / 2;
        for (n, (t, b)) in c.notices.iter().zip(sizes) {
            items.push(Item::Text { x: pad, y: ny, font: FontId::SmallBold, color: ACCENT2, text: n.title.clone() });
            ny += t + 2;
            items.push(Item::Wrapped { x: pad, y: ny, w: inner, h: b, font: FontId::Small, color: WHITE, text: n.body.clone() });
            ny += b + pad / 2;
        }
        y += block_h;
    }

    // Footer: key badges + labels, flowing into as many lines as needed.
    if !c.hints.is_empty() {
        struct Placed {
            x: i32,
            line: i32,
        }
        let widths: Vec<i32> = c
            .hints
            .iter()
            .map(|h| {
                let keys: i32 = h.keys.iter().map(|k| ms.text(FontId::SmallBold, k).0 + 2 * badge_pad + gap / 2).sum();
                keys + gap / 2 + ms.text(FontId::Small, &h.label).0
            })
            .collect();
        // Each goes into the first line it fits in (VISF+ 3.1.0: a short one fills the gap a long
        // one left, so the panel stays low).
        let mut placed = Vec::with_capacity(c.hints.len());
        let mut ends: Vec<i32> = Vec::new();
        for &hw in &widths {
            let line = ends.iter().position(|x| x + hw <= w - pad).unwrap_or_else(|| {
                ends.push(pad);
                ends.len() - 1
            });
            placed.push(Placed { x: ends[line], line: line as i32 });
            ends[line] += hw + 2 * gap;
        }
        let lines = ends.len() as i32;
        let footer_h = lines * m.hint_h + pad / 2;
        items.push(Item::Fill { x: 0, y, w, h: footer_h, color: FOOTER_BG });
        items.push(Item::Fill { x: 0, y, w, h: 1, color: BORDER });
        for (h, p) in c.hints.iter().zip(&placed) {
            let ly = y + pad / 4 + p.line * m.hint_h;
            let mut hx = p.x;
            for k in &h.keys {
                let (kw, kh) = ms.text(FontId::SmallBold, k);
                let bw = kw + 2 * badge_pad;
                let bh = (kh + 2).min(m.hint_h - 2);
                let by = ly + (m.hint_h - bh) / 2;
                items.push(Item::Fill { x: hx, y: by, w: bw, h: bh, color: BADGE_BORDER });
                items.push(Item::Fill { x: hx + 1, y: by + 1, w: bw - 2, h: bh - 2, color: BADGE_BG });
                items.push(Item::Text { x: hx + badge_pad, y: by + (bh - kh) / 2, font: FontId::SmallBold, color: WHITE, text: k.clone() });
                hx += bw + gap / 2;
            }
            let (_, lh) = ms.text(FontId::Small, &h.label);
            items.push(Item::Text { x: hx + gap / 2, y: ly + (m.hint_h - lh) / 2, font: FontId::Small, color: DIM, text: h.label.clone() });
        }
        y += footer_h;
    }

    // Frame.
    let h = y;
    items.push(Item::Fill { x: 0, y: 0, w, h: 1, color: BORDER });
    items.push(Item::Fill { x: 0, y: h - 1, w, h: 1, color: BORDER });
    items.push(Item::Fill { x: 0, y: 0, w: 1, h, color: BORDER });
    items.push(Item::Fill { x: w - 1, y: 0, w: 1, h, color: BORDER });
    Plan { w, h, m, items }
}

/// Pure: top-left corner of the panel in client coordinates.
pub fn place(client_w: i32, client_h: i32, plan_h: i32, above_map: bool) -> (i32, i32) {
    let x = (client_w / 96).max(8);
    let margin_bottom = if above_map { client_h * 30 / 100 } else { (client_h / 54).max(8) };
    (x, (client_h - margin_bottom - plan_h).max(0))
}

// ============================================================================
// State shared with the frame thread
// ============================================================================

/// "VISF HUD" switch.
static ENABLED: AtomicBool = AtomicBool::new(true);
/// "HUD Above Minimap" switch for the in-scene panel (off = very bottom-left corner).
static ABOVE_MAP: AtomicBool = AtomicBool::new(false);
static CONTENT: Mutex<Option<Content>> = Mutex::new(None);
static NOTICES: Mutex<Vec<(Notice, u64)>> = Mutex::new(Vec::new());
/// `crate::now_ms()` of the last frame-thread update (the panel hides when the game stops updating it).
static LAST_FRAME_MS: AtomicU64 = AtomicU64::new(0);
static LAST_BUILD_MS: AtomicU64 = AtomicU64::new(0);
static STARTED: OnceLock<()> = OnceLock::new();
const STALE_MS: u64 = 1_500;
const MAX_NOTICES: usize = 3;

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        hide();
    }
}
/// "Extended Info": the full panels (see `compact_scene` for what is left without it).
static EXTENDED: AtomicBool = AtomicBool::new(false);

pub fn extended() -> bool {
    EXTENDED.load(Ordering::Relaxed)
}
pub fn set_extended(on: bool) {
    EXTENDED.store(on, Ordering::Relaxed);
}

/// Rows the scene panel keeps with "Extended Info" off (in the panel's own order).
pub const COMPACT_ROWS: [&str; 6] = ["Voice", "Position", "Speed", "Orgasm", "Girl", "Sound"];
/// Shown in both forms, only after the clothes keys were used.
const OUTFIT_ROWS: [&str; 4] = ["Top", "Bottom", "Shoes", "Tattoos"];

/// Pure: the scene panel without "Extended Info": Voice, Position, Speed, Orgasm, Girl (who she
/// is now) and Sound (the loop and its tempo); no Dirty talk, Volume, Distance or file lines. Key
/// hints and messages stay.
pub fn compact_scene(mut c: Content) -> Content {
    c.rows.retain(|r| COMPACT_ROWS.contains(&r.label.as_str()) || OUTFIT_ROWS.contains(&r.label.as_str()) || matches!(r.label.as_str(), "Man" | "Angle" | "Move"));
    c.footnotes.clear();
    c
}

/// Pure: what the HUD shows. `scene` = the scene panel (if a scene runs), `partner` = the panel
/// of a booked partner (waiting / coming / with you). Without "Extended Info" the scene panel is
/// compact and outside scenes there is no panel at all, only messages.
pub fn choose_content(scene: Option<Content>, partner: Option<Content>, notices: Vec<Notice>, extended: bool) -> Option<Content> {
    if let Some(s) = scene {
        return Some(if extended { s } else { compact_scene(s) });
    }
    match partner {
        Some(p) if extended => Some(p),
        _ if !notices.is_empty() => Some(notice_content(notices)),
        _ => None,
    }
}

/// Sound facts right now. Distance and its volume are rounded (0.5 m, 5 %) so the panel does
/// not repaint with every step of the camera.
fn audio_info(scene: bool) -> AudioInfo {
    let distance = if crate::listener::enabled() {
        crate::listener::distance_m().map(|d| ((d * 2.0).round() / 2.0, ((crate::listener::gain() * 20.0).round() * 5.0) as u32))
    } else {
        None
    };
    AudioInfo {
        sound: if scene { crate::scene_sfx::describe_now(crate::climax::is_active()) } else { String::new() },
        voice_pct: crate::voice_pack::volume_pct(),
        sound_pct: scene.then(crate::scene_sfx::volume_pct),
        distance,
        files: Some((crate::voice_pack::last_clip(), scene.then(crate::scene_sfx::now_file))),
    }
}

pub fn above_map() -> bool {
    ABOVE_MAP.load(Ordering::Relaxed)
}
pub fn set_above_map(on: bool) {
    ABOVE_MAP.store(on, Ordering::Relaxed);
}

/// Shows a message in the HUD for `secs` (replaces the native on-screen toast). Any thread.
pub fn notify(title: &str, body: &str, secs: f32) {
    let until = crate::now_ms() + (secs.clamp(2.5, 12.0) * 1000.0) as u64;
    let notice = Notice { title: title.trim().to_owned(), body: body.trim().to_owned() };
    if let Ok(mut n) = NOTICES.lock() {
        push_notice(&mut n, notice, until);
    }
}

/// Pure: appends a message (same text again only extends it), keeping the newest `MAX_NOTICES`.
fn push_notice(list: &mut Vec<(Notice, u64)>, notice: Notice, until_ms: u64) {
    if let Some(existing) = list.iter_mut().find(|(n, _)| *n == notice) {
        existing.1 = existing.1.max(until_ms);
        return;
    }
    list.push((notice, until_ms));
    if list.len() > MAX_NOTICES {
        let extra = list.len() - MAX_NOTICES;
        list.drain(..extra);
    }
}

fn active_notices(now_ms: u64) -> Vec<Notice> {
    let Ok(mut n) = NOTICES.lock() else { return Vec::new() };
    n.retain(|(_, until)| *until > now_ms);
    n.iter().map(|(n, _)| n.clone()).collect()
}

/// Bind names for the device used last (controller or keyboard & mouse).
fn current_binds(kbm: bool) -> BindNames {
    let b = crate::keybinds::current();
    let name = |pa: PadAction, a: Action| {
        if kbm { pretty_bind(&b.get(a).format_ini()) } else { pretty_bind(&b.get_pad(pa).format_ini()) }
    };
    BindNames {
        orgasm: name(PadAction::Orgasm, Action::Orgasm),
        voice: name(PadAction::CycleVoice, Action::CycleVoice),
        talk: name(PadAction::ToggleTalk, Action::ToggleTalk),
        speed_up: name(PadAction::SpeedUp, Action::SpeedUp),
        speed_down: name(PadAction::SpeedDown, Action::SpeedDown),
        next: name(PadAction::NextStage, Action::NextStage),
        prev: name(PadAction::PrevStage, Action::PrevStage),
        end: name(PadAction::EndScene, Action::EndScene),
        teleport: name(PadAction::TeleportToPartner, Action::TeleportToPartner),
        call_here: name(PadAction::CallHere, Action::CallHere),
        girl: name(PadAction::NextGirl, Action::NextGirl),
        extras: name(PadAction::NextExtras, Action::NextExtras),
        // Keyboard-only actions: always their keyboard names.
        sounds: pretty_bind(&b.get(Action::ToggleSounds).format_ini()),
        sound_slower: pretty_bind(&b.get(Action::SoundSlower).format_ini()),
        sound_faster: pretty_bind(&b.get(Action::SoundFaster).format_ini()),
        speed_fine_down: key_name(b.get(Action::SpeedFineDown)),
        speed_fine_up: key_name(b.get(Action::SpeedFineUp)),
        // On a controller the combo has to be held.
        long_orgasm: if kbm {
            pretty_bind(&b.get(Action::LongOrgasm).format_ini())
        } else {
            hold_name(&pretty_bind(&b.get_pad(PadAction::LongOrgasm).format_ini()))
        },
        smoke: if crate::smoke::enabled() { key_name(b.get(Action::Smoke)) } else { "-".to_owned() },
        call_girl: key_name(b.get(Action::CallGirl)),
        clothes: joined_binds(&[
            name(PadAction::ClothesTop, Action::ClothesTop),
            name(PadAction::ClothesBottom, Action::ClothesBottom),
            name(PadAction::ClothesShoes, Action::ClothesShoes),
            name(PadAction::ClothesTattoos, Action::ClothesTattoos),
        ]),
    }
}

/// Pure: how a held combo is shown ("hold LB+L3"; an unbound one stays "-").
pub fn hold_name(bind: &str) -> String {
    if bind == "-" { bind.to_owned() } else { format!("hold {bind}") }
}

/// Name of a keyboard bind; a single plain key gets the character it types on the keyboard
/// layout in use ("Ü" for the key that is ";" on a US keyboard).
fn key_name(kp: crate::keybinds::KeyPair) -> String {
    if kp.1.is_none() && kp.0.modifier == 0 {
        if let Some(n) = layout_char(kp.0.key) {
            return n;
        }
    }
    pretty_bind(&kp.format_ini())
}

/// The character a plain key types on the current keyboard layout, upper case; `None` for keys
/// without a printable character.
fn layout_char(vk: i32) -> Option<String> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MapVirtualKeyW(code: u32, map_type: u32) -> u32;
    }
    // MAPVK_VK_TO_CHAR; the top bit marks a dead key.
    let c = unsafe { MapVirtualKeyW(u32::try_from(vk).ok()?, 2) } & 0x7FFF_FFFF;
    printable_upper(c)
}

/// Pure: `c` as an upper-case string if it is a visible character.
pub fn printable_upper(c: u32) -> Option<String> {
    char::from_u32(c).filter(|c| *c > ' ' && !c.is_control()).map(|c| c.to_uppercase().collect())
}

fn orgasm_state(now_ms: u64) -> OrgasmState {
    if crate::climax::is_active() {
        let (el, total) = (crate::climax::elapsed(now_ms), crate::climax::total_ms().max(1));
        // Quantized so the panel repaints a few times per second, not every frame.
        let progress = ((el as f32 / total as f32).clamp(0.0, 1.0) * 40.0).round() / 40.0;
        OrgasmState::Active { phase: crate::climax::phase_at_of(el, total, crate::climax::is_long()), progress }
    } else {
        match crate::climax::wait_ms(now_ms) {
            Some(ms) => OrgasmState::Locked { remaining_ms: ms.div_ceil(250) * 250 },
            None => OrgasmState::Ready,
        }
    }
}

fn partner_view() -> Option<PartnerView> {
    use crate::bootycall::PartnerHud;
    Some(match crate::bootycall::hud_partner()? {
        PartnerHud::Waiting { name, area, pos } => {
            let dist_m = crate::rva::local_player_ped()
                .and_then(crate::rva::entity_world_pos)
                .map(|p| (p.dist_2d(pos) / 5.0).round() * 5.0);
            PartnerView::Waiting { name: name.to_owned(), area: area.to_owned(), dist_m }
        }
        PartnerHud::Coming { name } => PartnerView::Coming { name: name.to_owned() },
        PartnerHud::Following { name, ped } => PartnerView::Following {
            name: name.to_owned(),
            voice: crate::voice_pack::voice_name_for(ped),
            talk_level: crate::voice_pack::companion_level(),
            in_car: crate::rva::local_player_ped().and_then(crate::rva::ped_current_vehicle).is_some(),
        },
    })
}

/// Frame thread, every frame while the game is in the foreground: rebuilds the panel content at
/// most every 120 ms. `scene_active` selects the in-scene panel.
pub fn update(now_ms: u64, paused: bool, scene_active: bool) {
    LAST_FRAME_MS.store(now_ms.max(1), Ordering::Relaxed);
    if !enabled() || paused {
        hide();
        return;
    }
    let has_content = CONTENT.lock().map(|c| c.is_some()).unwrap_or(false);
    if has_content && now_ms.saturating_sub(LAST_BUILD_MS.load(Ordering::Relaxed)) < 120 {
        return;
    }
    LAST_BUILD_MS.store(now_ms, Ordering::Relaxed);
    let notices = active_notices(now_ms);
    let binds = current_binds(crate::ACTIVE_INPUT_KBM.load(Ordering::Relaxed));
    let pair = if scene_active { None } else { crate::extra_girl::pairs::editor_hud() };
    let scene = if scene_active { crate::hud_scene_info() } else { pair.as_ref().map(|p| p.scene.clone()) };
    let ext = extended();
    let voice = pair.as_ref().map_or_else(crate::voice_pack::scene_voice_name, |p| p.voice.clone());
    // "HUD Auto-Hide": the scene panel goes away a while after the last change (voice, speed,
    // position, girl, scene start); a change or the orgasm brings it back. Messages still show.
    let mut key = scene.as_ref().map(|i| scene_key(i, &voice));
    if let (Some(k), Some(p)) = (&mut key, &pair) {
        k.2.push_str(&format!("|{}|{}|{}|{}|{}", p.man, p.scene.stage_label, p.bend, p.target, p.scene.speed));
    }
    note_scene_key(key, now_ms);
    let hidden = scene.is_some()
        && !pair.as_ref().map_or_else(crate::climax::is_active, |p| matches!(p.orgasm, OrgasmState::Active { .. }))
        && scene_panel_hidden(now_ms, SCENE_CHANGED_MS.load(Ordering::Relaxed), AUTO_HIDE_SECS[auto_hide_setting() as usize]);
    let scene = if hidden { None } else { scene };
    let scene_panel = scene.map(|info| {
        if let Some(p) = &pair {
            return pair_content(p, &binds, notices.clone(), crate::is_kbm_input_active(), &crate::keybinds::current());
        }
        let c = scene_content(
            &info,
            &voice,
            orgasm_state(now_ms),
            crate::voice_pack::talk_level(),
            &binds,
            notices.clone(),
            above_map(),
        );
        with_audio(c, &audio_info(true))
    });
    // The partner panel (waiting / coming / with you) only with "Extended Info" (and never in
    // place of a scene panel that is hidden).
    let partner_panel = if scene_panel.is_none() && ext && !hidden {
        partner_view().map(|p| {
            let c = partner_content(&p, &binds, notices.clone(), crate::bootycall::CALL_HERE_FEE_USD);
            // While she follows Jason around: her chatter clip, the volume and her distance.
            if matches!(p, PartnerView::Following { .. }) { with_audio(c, &audio_info(false)) } else { c }
        })
    } else {
        None
    };
    let content = choose_content(scene_panel, partner_panel, notices, ext);
    let show = content.is_some();
    if let Ok(mut g) = CONTENT.lock() {
        *g = content;
    }
    if show {
        STARTED.get_or_init(|| {
            if let Err(e) = std::thread::Builder::new().name("visf-hud".into()).spawn(window_thread) {
                tracing::warn!("intimacy[hud]: could not start HUD thread: {e}");
            }
        });
    }
}

/// "HUD Auto-Hide" (Mod Settings, VISF+ 2.6.0): in a scene the panel goes away so many seconds
/// after the last change (scene start, voice, speed, position, girl) and comes back with the next
/// one. Messages still show. Default 4 s.
pub const AUTO_HIDE_LABELS: [&str; 4] = ["Off", "After 2 s", "After 4 s", "After 10 s"];
pub const AUTO_HIDE_SECS: [u64; 4] = [0, 2, 4, 10];
pub const AUTO_HIDE_DEFAULT: u32 = 2;
static AUTO_HIDE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(AUTO_HIDE_DEFAULT);
/// What the scene panel showed last time (voice, position, girl) and when that changed.
static SCENE_KEY: Mutex<Option<(String, usize, String)>> = Mutex::new(None);
static SCENE_CHANGED_MS: AtomicU64 = AtomicU64::new(0);

/// A tattoo change may leave the generic "Individual" label unchanged.
pub(crate) fn note_editor_input(now_ms: u64) {
    SCENE_CHANGED_MS.store(now_ms, Ordering::Relaxed);
}

pub fn auto_hide_setting() -> u32 {
    AUTO_HIDE.load(Ordering::Relaxed).min(AUTO_HIDE_LABELS.len() as u32 - 1)
}
pub fn auto_hide_choice_values() -> Vec<String> {
    AUTO_HIDE_LABELS.iter().map(|s| (*s).to_owned()).collect()
}
pub fn auto_hide_choice_get() -> usize {
    auto_hide_setting() as usize
}
pub fn auto_hide_choice_set(i: usize) {
    AUTO_HIDE.store(i.min(AUTO_HIDE_LABELS.len() - 1) as u32, Ordering::Relaxed);
    // Shown again now, so the new setting can be seen at work.
    SCENE_CHANGED_MS.store(crate::now_ms(), Ordering::Relaxed);
    crate::voice_pack::save_settings();
}

/// Pure: `hud_auto_hide` (0..3) from `intimacy-voices.ini`.
pub fn parse_auto_hide(text: &str) -> Option<u32> {
    text.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            return None;
        }
        let (k, v) = line.split_once('=')?;
        if !k.trim().eq_ignore_ascii_case("hud_auto_hide") {
            return None;
        }
        v.trim().parse::<u32>().ok().map(|n| n.min(AUTO_HIDE_LABELS.len() as u32 - 1))
    })
}

/// Reads the setting from the text of `intimacy-voices.ini` (a missing line keeps the default).
pub fn load_auto_hide(text: &str) {
    if let Some(v) = parse_auto_hide(text) {
        AUTO_HIDE.store(v, Ordering::Relaxed);
    }
}

/// Pure: is the scene panel hidden now? `changed_ms` = the last change, `secs` = the setting's
/// seconds (0 = never hidden).
pub fn scene_panel_hidden(now_ms: u64, changed_ms: u64, secs: u64) -> bool {
    secs > 0 && now_ms.saturating_sub(changed_ms) >= secs * 1000
}

/// Pure: the scene panel's key for "did something change". VISF+ 3.0.4: a new speed does not
/// bring the hidden panel back (only a new voice, position or girl).
pub fn scene_key(info: &SceneInfo, voice: &str) -> (String, usize, String) {
    let outfit: String = info.outfit.iter().map(|(_, what)| format!("|{what}")).collect();
    (voice.to_owned(), info.stage_idx, format!("{}{outfit}", info.girl))
}

/// Notes a change of the scene panel (`None` = no scene); true if it changed.
fn note_scene_key(key: Option<(String, usize, String)>, now_ms: u64) -> bool {
    let Ok(mut last) = SCENE_KEY.lock() else { return false };
    if *last == key {
        return false;
    }
    *last = key;
    SCENE_CHANGED_MS.store(now_ms, Ordering::Relaxed);
    true
}

/// Hides the panel (pause menu, switch off).
pub fn hide() {
    if let Ok(mut g) = CONTENT.lock() {
        *g = None;
    }
}

// ============================================================================
// GDI: fonts, measuring, painting
// ============================================================================

type Hdc = *mut core::ffi::c_void;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Fonts([*mut core::ffi::c_void; 5]);

impl Fonts {
    fn new(m: &Metrics) -> Self {
        let face = wide("Segoe UI");
        let mk = |px: i32, weight: i32| unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr()) };
        Self([mk(m.font_row, 400), mk(m.font_row, 600), mk(m.font_small, 400), mk(m.font_small, 700), mk(m.font_title, 800)])
    }

    fn get(&self, f: FontId) -> *mut core::ffi::c_void {
        self.0[match f {
            FontId::Row => 0,
            FontId::RowBold => 1,
            FontId::Small => 2,
            FontId::SmallBold => 3,
            FontId::Title => 4,
        }]
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in self.0 {
            if !f.is_null() {
                unsafe { DeleteObject(f) };
            }
        }
    }
}

struct GdiMeasure<'a> {
    dc: Hdc,
    fonts: &'a Fonts,
}

impl Measure for GdiMeasure<'_> {
    fn text(&self, font: FontId, s: &str) -> (i32, i32) {
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut sz = SIZE { cx: 0, cy: 0 };
        unsafe {
            let old = SelectObject(self.dc, self.fonts.get(font));
            GetTextExtentPoint32W(self.dc, t.as_ptr(), t.len() as i32, &mut sz);
            SelectObject(self.dc, old);
        }
        (sz.cx, sz.cy)
    }

    fn wrapped_h(&self, font: FontId, s: &str, width: i32) -> i32 {
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut rc = RECT { left: 0, top: 0, right: width.max(1), bottom: 0 };
        unsafe {
            let old = SelectObject(self.dc, self.fonts.get(font));
            let h = DrawTextW(self.dc, t.as_ptr(), t.len() as i32, &mut rc, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(self.dc, old);
            h.max(0)
        }
    }
}

fn lerp_color(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) << shift
    };
    ch(0) | ch(8) | ch(16)
}

unsafe fn fill(dc: Hdc, x: i32, y: i32, w: i32, h: i32, color: u32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let rc = RECT { left: x, top: y, right: x + w, bottom: y + h };
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &rc, brush);
        DeleteObject(brush);
    }
}

/// Paints `plan` at the origin of `dc`.
unsafe fn paint_plan(dc: Hdc, plan: &Plan, fonts: &Fonts) {
    unsafe {
        fill(dc, 0, 0, plan.w, plan.h, PANEL);
        SetBkMode(dc, TRANSPARENT as _);
        let old = SelectObject(dc, fonts.get(FontId::Row));
        for item in &plan.items {
            match item {
                Item::Fill { x, y, w, h, color } => fill(dc, *x, *y, *w, *h, *color),
                Item::Gradient { x, y, w, h, from, to } => {
                    let step = 4;
                    let mut gx = 0;
                    while gx < *w {
                        let t = gx as f32 / (*w).max(1) as f32;
                        fill(dc, x + gx, *y, step.min(w - gx), *h, lerp_color(*from, *to, t));
                        gx += step;
                    }
                }
                Item::Text { x, y, font, color, text } => {
                    SelectObject(dc, fonts.get(*font));
                    SetTextColor(dc, *color);
                    let t: Vec<u16> = text.encode_utf16().collect();
                    TextOutW(dc, *x, *y, t.as_ptr(), t.len() as i32);
                }
                Item::Wrapped { x, y, w, h, font, color, text } => {
                    SelectObject(dc, fonts.get(*font));
                    SetTextColor(dc, *color);
                    let t: Vec<u16> = text.encode_utf16().collect();
                    let mut rc = RECT { left: *x, top: *y, right: x + w, bottom: y + h };
                    DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut rc, DT_WORDBREAK | DT_NOPREFIX);
                }
            }
        }
        SelectObject(dc, old);
    }
}

/// Builds the plan for `content` with real GDI text metrics.
fn plan_for(hwnd: HWND, content: &Content, client_h: i32) -> Plan {
    let m = metrics(client_h);
    let fonts = Fonts::new(&m);
    unsafe {
        let dc = GetDC(hwnd);
        let plan = build_plan(content, m, &GdiMeasure { dc, fonts: &fonts });
        ReleaseDC(hwnd, dc);
        plan
    }
}

// ============================================================================
// Overlay window
// ============================================================================

/// Plan currently shown (read by WM_PAINT).
static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
/// Content + client size the current plan was built for.
static PLAN_KEY: Mutex<Option<(Content, i32, i32)>> = Mutex::new(None);
static LAST_PLACED: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
static TICKS: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
static TEST_HOST: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The game window if it is in the foreground (any foreground window of this process but the HUD).
pub(crate) fn foreground_game_window(own: HWND) -> Option<HWND> {
    #[cfg(test)]
    {
        let host = TEST_HOST.load(Ordering::Relaxed);
        if host != 0 {
            return Some(host as HWND);
        }
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == own || IsIconic(fg) != 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        (pid == GetCurrentProcessId()).then_some(fg)
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as i32 as LRESULT,
        WM_TIMER => {
            reposition(hwnd);
            0
        }
        WM_PAINT => {
            unsafe { paint(hwnd) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Double-buffered paint of the current plan.
unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let dc = unsafe { BeginPaint(hwnd, &mut ps) };
    if dc.is_null() {
        return;
    }
    let plan = PLAN.lock().ok().and_then(|p| p.clone());
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe {
        GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right.max(1), rc.bottom.max(1));
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, w, h);
        let old = SelectObject(mem, bmp);
        fill(mem, 0, 0, w, h, PANEL);
        if let Some(plan) = plan {
            let fonts = Fonts::new(&plan.m);
            paint_plan(mem, &plan, &fonts);
        }
        BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        EndPaint(hwnd, &ps);
    }
}

fn hide_window(hwnd: HWND) {
    if let Ok(mut l) = LAST_PLACED.lock() {
        *l = None;
    }
    unsafe { ShowWindow(hwnd, SW_HIDE) };
}

/// Places the panel over the bottom left of the game window, or hides it.
fn reposition(hwnd: HWND) {
    let fresh = crate::now_ms().saturating_sub(LAST_FRAME_MS.load(Ordering::Relaxed)) <= STALE_MS;
    let content = if fresh { CONTENT.lock().ok().and_then(|g| g.clone()) } else { None };
    let (Some(c), Some(game)) = (content, foreground_game_window(hwnd)) else {
        hide_window(hwnd);
        return;
    };
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut origin = POINT { x: 0, y: 0 };
    let ok = unsafe { GetClientRect(game, &mut rc) != 0 && ClientToScreen(game, &mut origin) != 0 };
    let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
    if !ok || cw < 320 || ch < 200 {
        hide_window(hwnd);
        return;
    }
    let key = (c, cw, ch);
    let rebuilt = PLAN_KEY.lock().map(|k| k.as_ref() != Some(&key)).unwrap_or(true);
    if rebuilt {
        let plan = plan_for(hwnd, &key.0, ch);
        if let Ok(mut p) = PLAN.lock() {
            *p = Some(plan);
        }
    }
    let Some((pw, ph)) = PLAN.lock().ok().and_then(|p| p.as_ref().map(|p| (p.w, p.h))) else { return };
    let (x, y) = place(cw, ch, ph, key.0.above_map);
    let placed = (origin.x + x, origin.y + y, pw, ph);
    let moved = LAST_PLACED.lock().map(|l| *l != Some(placed)).unwrap_or(true);
    // Re-assert the topmost order about once a second even when nothing changed.
    let refresh = TICKS.fetch_add(1, Ordering::Relaxed) % 10 == 0;
    if moved || refresh {
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, placed.0, placed.1, pw, ph, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        if let Ok(mut l) = LAST_PLACED.lock() {
            *l = Some(placed);
        }
    }
    if rebuilt {
        if let Ok(mut k) = PLAN_KEY.lock() {
            *k = Some(key);
        }
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

fn window_thread() {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("VISF_HUD");
        let title = wide("VISF+ HUD");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            tracing::warn!("intimacy[hud]: could not create the HUD window");
            return;
        }
        SetLayeredWindowAttributes(hwnd, 0, ALPHA, LWA_ALPHA);
        SetTimer(hwnd, 1, 100, None);
        tracing::info!("intimacy[hud]: HUD window ready");
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod auto_hide_tests {
    use super::*;

    #[test]
    fn the_scene_panel_goes_away_after_the_chosen_time_without_a_change() {
        assert_eq!(AUTO_HIDE_LABELS[AUTO_HIDE_DEFAULT as usize], "After 4 s");
        assert_eq!(AUTO_HIDE_SECS, [0, 2, 4, 10]);
        // Off: never hidden.
        assert!(!scene_panel_hidden(1_000_000, 0, 0));
        // 4 s: shown for 4 s after the last change, then hidden.
        assert!(!scene_panel_hidden(13_999, 10_000, 4));
        assert!(scene_panel_hidden(14_000, 10_000, 4));
        assert!(!scene_panel_hidden(11_999, 10_000, 2) && scene_panel_hidden(12_000, 10_000, 2));
        assert!(!scene_panel_hidden(19_999, 10_000, 10) && scene_panel_hidden(20_000, 10_000, 10));
        // A change: voice, position or girl; the speed (VISF+ 3.0.4), the orgasm countdown or
        // the sound do not count.
        let info = SceneInfo { stage_label: "A".into(), stage_idx: 2, stage_total: 9, speed: 1.0, girl: "Original".into(), girl_changing: false, outfit: vec![] };
        let k = scene_key(&info, "Vicki (EN)");
        assert_ne!(k, scene_key(&info, "Lucia (EN)"));
        assert_eq!(k, scene_key(&SceneInfo { speed: 1.1, ..info.clone() }, "Vicki (EN)"), "a new speed keeps it hidden");
        assert_eq!(k, scene_key(&SceneInfo { speed: 2.4, ..info.clone() }, "Vicki (EN)"));
        assert_ne!(k, scene_key(&SceneInfo { stage_idx: 3, ..info.clone() }, "Vicki (EN)"));
        assert_ne!(k, scene_key(&SceneInfo { girl: "Vicki".into(), ..info.clone() }, "Vicki (EN)"));
        assert_ne!(k, scene_key(&SceneInfo { outfit: vec![("Top", "Off".into())], ..info.clone() }, "Vicki (EN)"), "new clothes show it");
        assert_eq!(k, scene_key(&SceneInfo { stage_label: "A".into(), girl_changing: true, ..info.clone() }, "Vicki (EN)"));
        // The settings file.
        assert_eq!(parse_auto_hide("volume = 80\r\nhud_auto_hide = 3\r\n"), Some(3));
        assert_eq!(parse_auto_hide("HUD_Auto_Hide=7"), Some(3));
        assert_eq!(parse_auto_hide("; hud_auto_hide = 1"), None);
        assert_eq!(parse_auto_hide("volume = 80"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic text metrics for layout tests (roughly Segoe UI proportions).
    struct FakeMeasure(Metrics);

    impl Measure for FakeMeasure {
        fn text(&self, font: FontId, s: &str) -> (i32, i32) {
            let px = self.0.font_px(font);
            (s.chars().count() as i32 * px * 55 / 100, px * 133 / 100)
        }
        fn wrapped_h(&self, font: FontId, s: &str, width: i32) -> i32 {
            let (w, h) = self.text(font, s);
            ((w + width - 1) / width.max(1)).max(1) * h
        }
    }

    fn binds() -> BindNames {
        BindNames {
            orgasm: "LB+↑".into(),
            voice: "LB+A".into(),
            talk: "LB+View".into(),
            speed_up: "LB+R3".into(),
            speed_down: "LB+↓".into(),
            next: "RB+RT".into(),
            prev: "LB+LT".into(),
            end: "LB+B".into(),
            teleport: "LB+↓".into(),
            call_here: "LB+→".into(),
            girl: "LB+→".into(),
            sounds: "Alt+S".into(),
            sound_slower: ",".into(),
            sound_faster: ".".into(),
            speed_fine_down: "T".into(),
            speed_fine_up: "U".into(),
            long_orgasm: "hold LB+L3".into(),
            smoke: "B".into(),
            call_girl: "1".into(),
            clothes: joined_binds(&["RB+Y".into(), "RB+A".into(), "RB+X".into(), "RB+B".into()]),
            extras: "LB+←".into(),
        }
    }

    fn info() -> SceneInfo {
        SceneInfo { stage_label: "Cowgirl".into(), stage_idx: 2, stage_total: 11, speed: 1.2, girl: "Original".into(), girl_changing: false, outfit: vec![] }
    }

    fn notice() -> Notice {
        Notice { title: "ZARIA".into(), body: "Zaria is waiting outside The Jack of Hearts in Crosstown — go pick her up.".into() }
    }

    #[test]
    fn scene_rows_show_voice_position_speed_orgasm_and_talk() {
        let c = scene_content(&info(), "Madison (EN)", OrgasmState::Locked { remaining_ms: 11_250 }, 2, &binds(), vec![], false);
        assert_eq!(c.context, "SCENE");
        let labels: Vec<&str> = c.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Voice", "Position", "Speed", "Orgasm", "Dirty talk", "Girl"]);
        assert_eq!((c.rows[5].value.as_str(), c.rows[5].value_color), ("Original", WHITE));
        let changing = SceneInfo { girl: "Stripgirl #12".into(), girl_changing: true, ..info() };
        let cc = scene_content(&changing, "x", OrgasmState::Ready, 2, &binds(), vec![], false);
        assert_eq!((cc.rows[5].value.as_str(), cc.rows[5].value_color), ("Stripgirl #12 ...", ACCENT2));
        assert_eq!(c.rows[0].value, "Madison (EN)");
        assert_eq!(c.rows[1].value, "Cowgirl  3/11");
        assert_eq!(c.rows[2].value, "1.2x");
        // Locked: whole row grey, countdown, partly filled grey bar.
        let o = &c.rows[3];
        assert_eq!((o.value.as_str(), o.label_color, o.value_color, o.hot), ("in 12 s", GREY, GREY, false));
        let (frac, col) = o.bar.unwrap();
        assert!((frac - 0.25).abs() < 1e-3 && col == GREY);
        assert_eq!((c.rows[4].value.as_str(), c.rows[4].toggle, c.rows[4].value_color), ("2/4", Some(true), WHITE));
        assert_eq!(
            c.hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
            ["Orgasm", "Long orgasm", "Voice", "Talk", "Girls", "Sounds", "Tempo", "Speed", "Speed 0.1", "420", "+Girl", "Clothes", "Position", "End"]
        );
        assert_eq!(c.hints[11].keys, ["RB+Y/A/X/B"]);
        let names = |v: &[&str]| joined_binds(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!((names(&["5", "6", "Y", "Z"]), names(&["5", "-", "Alt+Y"]), names(&["-", "-"])), ("5 6 Y Z".into(), "5 Alt+Y".into(), "-".into()));
        assert_eq!(c.hints[1].keys, ["hold LB+L3"]);
        assert_eq!(c.hints[5].keys, ["Alt+S"]);
        assert_eq!(c.hints[6].keys, [",", "."]);
        assert_eq!((pretty_bind("Period"), pretty_bind("Comma")), (".".to_owned(), ",".to_owned()));
        assert_eq!(c.hints[7].keys, ["LB+R3", "LB+↓"]);
        assert_eq!(c.hints[8].keys, ["T", "U"]);
        // Names of the new binds: a held combo says so, an unbound one stays "-"; a plain key
        // shows the character of the keyboard layout (Ü / Ä on a German one), else its US name.
        assert_eq!((hold_name("LB+L3"), hold_name("-")), ("hold LB+L3".to_owned(), "-".to_owned()));
        assert_eq!((pretty_bind("Semicolon"), pretty_bind("Quote"), pretty_bind("Alt+Plus")), (";".to_owned(), "'".to_owned(), "Alt++".to_owned()));
        assert_eq!(printable_upper(0xFC), Some("Ü".to_owned()));
        assert_eq!(printable_upper(0xE4), Some("Ä".to_owned()));
        assert_eq!(printable_upper(u32::from(b';')), Some(";".to_owned()));
        assert_eq!((printable_upper(0), printable_upper(u32::from(b' ')), printable_upper(0x1B)), (None, None, None));
    }

    #[test]
    fn orgasm_row_jumps_from_grey_to_white_and_turns_pink_while_she_comes() {
        let ready = scene_content(&info(), "x", OrgasmState::Ready, 0, &binds(), vec![], false);
        let o = &ready.rows[3];
        assert_eq!((o.value.as_str(), o.label_color, o.value_color, o.bar, o.hot), ("READY", WHITE, WHITE, Some((1.0, WHITE)), false));
        assert_eq!((ready.rows[4].value.as_str(), ready.rows[4].toggle, ready.rows[4].value_color), ("OFF", Some(false), GREY));
        for (phase, txt) in [
            (ClimaxPhase::Build, "BUILDING UP"),
            (ClimaxPhase::Peak, "COMING!"),
            (ClimaxPhase::Afterglow, "AFTERGLOW"),
            (ClimaxPhase::Return, "AFTERGLOW"),
        ] {
            let c = scene_content(&info(), "x", OrgasmState::Active { phase, progress: 0.5 }, 2, &binds(), vec![], false);
            let o = &c.rows[3];
            assert_eq!((o.value.as_str(), o.value_color, o.hot, o.bar), (txt, ACCENT, true, Some((0.5, ACCENT))));
        }
    }

    #[test]
    fn partner_panel_and_helpers() {
        let p = PartnerView::Waiting { name: "Zaria".into(), area: "The Jack of Hearts in Crosstown".into(), dist_m: Some(1234.0) };
        let c = partner_content(&p, &binds(), vec![], 150);
        assert_eq!(c.context, "PARTNER");
        assert!(c.above_map);
        assert_eq!(c.rows.iter().map(|r| (r.label.as_str(), r.value.as_str())).collect::<Vec<_>>(), [
            ("Partner", "Zaria"),
            ("Waiting at", "The Jack of Hearts in Crosstown"),
            ("Distance", "1.2 km"),
        ]);
        assert_eq!(c.hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(), ["Teleport to her", "Bring her here $150"]);
        let coming = partner_content(&PartnerView::Coming { name: "Zaria".into() }, &binds(), vec![], 150);
        assert_eq!(coming.rows[1].value, "On her way to you");
        assert!(coming.hints.is_empty());
        // While she follows Jason: who, which voice, how much she talks, and where.
        let with = partner_content(
            &PartnerView::Following { name: "Zaria".into(), voice: "Madison (EN)".into(), talk_level: 2, in_car: true },
            &binds(),
            vec![],
            150,
        );
        assert_eq!(with.context, "WITH YOU");
        assert_eq!(with.rows.iter().map(|r| (r.label.as_str(), r.value.as_str())).collect::<Vec<_>>(), [
            ("Partner", "Zaria"),
            ("Voice", "Madison (EN)"),
            ("Dirty talk", "2/4"),
            ("Where", "In the car"),
        ]);
        assert_eq!(with.rows[2].toggle, Some(true));
        let quiet = partner_content(
            &PartnerView::Following { name: "Zaria".into(), voice: "-".into(), talk_level: 0, in_car: false },
            &binds(),
            vec![],
            150,
        );
        assert_eq!((quiet.rows[2].value.as_str(), quiet.rows[2].toggle, quiet.rows[3].value.as_str()), ("OFF", Some(false), "On foot"));
        // Unbound actions get no hint.
        let mut b = binds();
        b.call_here = "-".into();
        assert_eq!(partner_content(&p, &b, vec![], 150).hints.len(), 1);

        assert_eq!(format_distance(412.4), "412 m");
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("A very long position label here", 12), "A very long…");
        assert_eq!(pretty_bind("LB+DpadUp"), "LB+↑");
        assert_eq!(pretty_bind("LB+Back"), "LB+View");
        assert_eq!(pretty_bind("Plus, NumpadAdd"), "+");
        assert_eq!(pretty_bind("None"), "-");
    }

    #[test]
    fn notices_dedupe_extend_and_keep_the_newest_three() {
        let mut list = Vec::new();
        let n = |i: usize| Notice { title: format!("T{i}"), body: "b".into() };
        push_notice(&mut list, n(1), 100);
        push_notice(&mut list, n(1), 300);
        push_notice(&mut list, n(1), 200);
        assert_eq!(list, vec![(n(1), 300)], "same message only extends");
        for i in 2..=5 {
            push_notice(&mut list, n(i), 400);
        }
        assert_eq!(list.iter().map(|(n, _)| n.title.as_str()).collect::<Vec<_>>(), ["T3", "T4", "T5"]);
    }

    fn check_plan(c: &Content, client_h: i32) -> Plan {
        let m = metrics(client_h);
        let plan = build_plan(c, m, &FakeMeasure(m));
        assert!(plan.w >= m.min_inner + 2 * m.pad && plan.w <= m.max_inner + 2 * m.pad, "width {}", plan.w);
        assert!(plan.h > m.title_h);
        for item in &plan.items {
            match item {
                Item::Fill { x, y, w, h, .. } | Item::Gradient { x, y, w, h, .. } | Item::Wrapped { x, y, w, h, .. } => {
                    assert!(*x >= 0 && *y >= 0 && x + w <= plan.w && y + h <= plan.h, "{item:?} outside {}x{}", plan.w, plan.h);
                }
                Item::Text { x, y, font, .. } => {
                    assert!(*x >= 0 && *y >= 0 && *x < plan.w && y + m.font_px(*font) <= plan.h, "{item:?} outside");
                }
            }
        }
        plan
    }

    #[test]
    fn pair_panel_shows_its_own_controls_and_outfit_in_both_sizes() {
        let outfit = OUTFIT_ROWS.iter().map(|&name| (name, "Individual".to_owned())).collect();
        let data = PairInfo {
            scene: SceneInfo { outfit, ..info() }, voice: "Pair voice".into(),
            man: "Guest", man_changing: false, target: "Dancer", bend: -5., orgasm: OrgasmState::Ready,
            audio: AudioInfo { sound: String::new(), sound_pct: None, voice_pct: 45, distance: Some((2.,85)), files: None }
        };
        let b = crate::keybinds::Bindings::parse_ini("erect_down = Down\nerect_up = Up");
        for kbm in [true, false] {
            let full = pair_content(&data, &binds(), vec![], kbm, &b);
            for panel in [compact_scene(full.clone()),full] {
                assert_eq!(panel.context,"SCENE");
                assert!(panel.rows.iter().any(|r| r.label == "Angle" && r.value == "-5°"));
                assert!(panel.rows.iter().any(|r| r.label == "Move" && r.value == "Dancer"));
                for label in OUTFIT_ROWS { assert!(panel.rows.iter().any(|r| r.label == label)); }
                for label in ["Angle","Clothes","Leave editor","Target","Position","Voice","Woman","Man"] {
                    assert!(panel.hints.iter().any(|h| h.label == label), "{label}");
                }
                assert!(!panel.hints.iter().any(|h| matches!(h.label.as_str(), "End" | "Talk" | "Girls")));
                for h in [720,1080,1440,2160] { assert!(check_plan(&panel,h).h < h * 7 / 10); }
            }
        }
    }

    #[test]
    fn plans_stay_inside_the_panel_and_scale_with_resolution() {
        let scene = scene_content(&info(), "Secret Girl (DE)", OrgasmState::Active { phase: ClimaxPhase::Peak, progress: 0.6 }, 2, &binds(), vec![notice()], false);
        let partner = partner_content(
            &PartnerView::Waiting { name: "Zaria".into(), area: "The Jack of Hearts in Crosstown".into(), dist_m: Some(412.0) },
            &binds(),
            vec![notice(), notice()],
            150,
        );
        let only = notice_content(vec![notice()]);
        let mut last_h = 0;
        for ch in [720, 1080, 1440, 2160] {
            let p = check_plan(&scene, ch);
            check_plan(&partner, ch);
            check_plan(&only, ch);
            assert!(p.h > last_h, "taller at higher resolution");
            last_h = p.h;
            // Small: the in-scene panel stays under a third of the screen height (under 2/5 while a
            // message is shown) and a quarter of 16:9 width.
            let plain = Content { notices: Vec::new(), ..scene.clone() };
            let q = check_plan(&plain, ch);
            assert!(q.h * 3 < ch, "{}px tall at {ch}p", q.h);
            assert!(p.h * 5 < ch * 2, "{}px tall with a message at {ch}p", p.h);
            assert!(p.w * 4 < ch * 16 / 9 + 4, "{}px wide at {ch}p", p.w);
            for above in [false, true] {
                let (x, y) = place(ch * 16 / 9, ch, p.h, above);
                assert!(x >= 0 && x < ch / 10 && y >= 0 && y + p.h <= ch);
                if above {
                    assert!(y + p.h <= ch - ch * 30 / 100, "clears the minimap");
                }
            }
        }
        // With her clothes shown (VISF+ 3.1.1) it is taller, but stays under half the screen.
        let outfit = vec![("Top", "Zip Bustier, Black Leather".to_owned()), ("Bottom", "Latex Pants".to_owned()), ("Shoes", "Off".to_owned()), ("Tattoos", "Individual".to_owned())];
        let dressed = scene_content(&SceneInfo { outfit, ..info() }, "Secret Girl (DE)", OrgasmState::Ready, 2, &binds(), vec![], false);
        assert_eq!(dressed.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>()[6..], OUTFIT_ROWS);
        assert_eq!(compact_scene(dressed.clone()).rows.len(), 9, "in the compact panel too");
        for ch in [720, 1080, 1440, 2160] {
            let p = check_plan(&dressed, ch);
            assert!(p.h * 2 < ch, "{}px tall at {ch}p", p.h);
        }
        // The hot row is highlighted with the accent colour.
        let p = check_plan(&scene, 1080);
        assert!(p.items.iter().any(|i| matches!(i, Item::Fill { color, .. } if *color == HOT_BG)));
        assert!(p.items.iter().any(|i| matches!(i, Item::Gradient { .. })));
    }

    #[test]
    fn audio_rows_and_file_lines() {
        let base = scene_content(&info(), "Secret Girl V1 (DE)", OrgasmState::Ready, 2, &binds(), vec![], false);
        let rows_before = base.rows.len();
        let full = AudioInfo {
            sound: "Clapping, fast".into(),
            voice_pct: 50,
            sound_pct: Some(40),
            distance: Some((7.0, 50)),
            files: Some((r"Secret Girl V1 (DE)\phrases\sex\05.wav".into(), Some(r"clap\fast\02.wav".into()))),
        };
        let c = with_audio(base.clone(), &full);
        let row = |c: &Content, label: &str| c.rows.iter().find(|r| r.label == label).map(|r| r.value.clone());
        assert_eq!(c.rows.len(), rows_before + 3);
        assert_eq!(row(&c, "Sound").as_deref(), Some("Clapping, fast"));
        assert_eq!(row(&c, "Volume").as_deref(), Some("Voice 50%  Sounds 40%"));
        assert_eq!(row(&c, "Distance").as_deref(), Some("7.0 m  (volume 50%)"));
        assert_eq!(c.rows.iter().find(|r| r.label == "Distance").unwrap().value_color, ACCENT2, "quieter: highlighted");
        assert_eq!(c.footnotes, [r"Voice file: Secret Girl V1 (DE)\phrases\sex\05.wav", r"Loop file: clap\fast\02.wav"]);
        // "Show Audio Files" off: no file lines. Distance switch off: no distance row.
        let quiet = with_audio(base.clone(), &AudioInfo { files: None, distance: None, ..full.clone() });
        assert!(quiet.footnotes.is_empty() && row(&quiet, "Distance").is_none());
        // Close by: full volume, not highlighted. Nothing played yet: a dash.
        let near = with_audio(base.clone(), &AudioInfo { distance: Some((1.0, 100)), files: Some((String::new(), Some(String::new()))), ..full.clone() });
        assert_eq!(near.rows.iter().find(|r| r.label == "Distance").unwrap().value_color, WHITE);
        assert_eq!(near.footnotes, ["Voice file: -", "Loop file: -"]);
        // "With you" panel: voice only (no loops in free roam).
        let p = PartnerView::Following { name: "Zaria".into(), voice: "Secret Girl V1 (DE)".into(), talk_level: 4, in_car: true };
        let roam = AudioInfo { sound: String::new(), sound_pct: None, files: Some((r"Secret Girl V1 (DE)\chatter\car\03.wav".into(), None)), ..full.clone() };
        let w = with_audio(partner_content(&p, &binds(), vec![], 150), &roam);
        assert_eq!(row(&w, "Volume").as_deref(), Some("Voice 50%"));
        assert!(row(&w, "Sound").is_none());
        assert_eq!(w.footnotes, [r"Voice file: Secret Girl V1 (DE)\chatter\car\03.wav"]);
        // Long paths keep their end.
        assert_eq!(tail("abcdef", 10), "abcdef");
        assert_eq!(tail("0123456789abcdef", 10), "...9abcdef");
        let long = with_audio(base.clone(), &AudioInfo { files: Some(("x".repeat(40) + r"\phrases\sex\05.wav", None)), ..full.clone() });
        assert!(long.footnotes[0].ends_with(r"\phrases\sex\05.wav") && long.footnotes[0].chars().count() <= 12 + 44);
        // The complete panel still fits: inside the panel, under 2/5 of the screen height.
        for ch in [720, 1080, 1440, 2160] {
            let p = check_plan(&c, ch);
            assert!(p.h * 5 < ch * 2, "{}px tall at {ch}p", p.h);
            assert!(p.w * 4 < ch * 16 / 9 + 4, "{}px wide at {ch}p", p.w);
            let plain = check_plan(&base, ch);
            assert!(p.h > plain.h, "rows and file lines add height");
            assert!(p.items.iter().any(|i| matches!(i, Item::Text { color, text, .. } if *color == GREY && text.starts_with("Loop file:"))));
        }
    }

    #[test]
    fn extended_info_off_keeps_the_scene_panel_small_and_hides_the_rest() {
        let audio = AudioInfo {
            sound: "Clapping, fast".into(),
            voice_pct: 80,
            sound_pct: Some(40),
            distance: Some((5.5, 65)),
            files: Some((r"Secret Girl V1 (DE)\phrases\sex\05.wav".into(), Some(r"clap\fast\02.wav".into()))),
        };
        let full = with_audio(scene_content(&info(), "Secret Girl V1 (DE)", OrgasmState::Ready, 4, &binds(), vec![notice()], false), &audio);
        let labels = |c: &Content| c.rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>();
        assert_eq!(labels(&full), ["Voice", "Position", "Speed", "Orgasm", "Dirty talk", "Girl", "Sound", "Volume", "Distance"]);
        // Off: Voice, Position, Speed, Orgasm; no file lines; keys and messages stay.
        let small = choose_content(Some(full.clone()), None, vec![notice()], false).unwrap();
        assert_eq!(labels(&small), COMPACT_ROWS);
        assert!(small.footnotes.is_empty());
        assert_eq!(small.hints, full.hints);
        assert_eq!(small.notices, full.notices);
        // On: everything.
        assert_eq!(choose_content(Some(full.clone()), None, vec![], true).unwrap(), full);
        // Outside scenes: the partner panel only with Extended Info; otherwise just messages.
        let p = partner_content(
            &PartnerView::Following { name: "Zaria".into(), voice: "Secret Girl V1 (DE)".into(), talk_level: 4, in_car: true },
            &binds(),
            vec![],
            150,
        );
        assert_eq!(choose_content(None, Some(p.clone()), vec![], true), Some(p.clone()));
        assert_eq!(choose_content(None, Some(p.clone()), vec![], false), None, "no panel without a scene");
        assert_eq!(choose_content(None, Some(p), vec![notice()], false), Some(notice_content(vec![notice()])), "messages still show");
        assert_eq!(choose_content(None, None, vec![], false), None);
        // The compact panel is smaller.
        for ch in [1080, 2160] {
            assert!(check_plan(&small, ch).h < check_plan(&full, ch).h);
        }
    }

    #[test]
    fn hints_wrap_onto_more_lines_instead_of_overflowing() {
        let m = metrics(1080);
        let c = scene_content(&info(), "x", OrgasmState::Ready, 2, &binds(), vec![], false);
        let plan = build_plan(&c, m, &FakeMeasure(m));
        let badge_right = plan
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill { x, w, color, .. } if *color == BADGE_BORDER => Some(x + w),
                _ => None,
            })
            .max()
            .unwrap();
        assert!(badge_right <= plan.w - m.pad, "badges stay inside the padding");
        let badge_ys: std::collections::BTreeSet<i32> = plan
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill { y, color, .. } if *color == BADGE_BORDER => Some(*y),
                _ => None,
            })
            .collect();
        assert!(badge_ys.len() >= 2, "six hints need more than one line");
    }

    fn save_bmp(path: &str, w: i32, h: i32, bgra: &[u8]) {
        let row = ((w * 3 + 3) / 4 * 4) as usize;
        let mut out = Vec::with_capacity(54 + row * h as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&((54 + row * h as usize) as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 24]);
        for y in (0..h as usize).rev() {
            let start = out.len();
            for x in 0..w as usize {
                out.extend_from_slice(&bgra[(y * w as usize + x) * 4..][..3]);
            }
            out.resize(start + row, 0);
        }
        std::fs::write(path, out).unwrap();
    }

    fn preview_dir() -> String {
        std::env::var("VISF_HUD_PREVIEW_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string())
    }

    fn preview_states() -> Vec<(&'static str, Content)> {
        let audio = AudioInfo {
            sound: "Clapping, fast".into(),
            voice_pct: 50,
            sound_pct: Some(40),
            distance: Some((5.5, 65)),
            files: Some((r"Secret Girl V1 (DE)\phrases\sex\05.wav".into(), Some(r"clap\fast\02.wav".into()))),
        };
        let roam = AudioInfo { sound: String::new(), sound_pct: None, files: Some((r"Secret Girl V1 (DE)\chatter\car\03.wav".into(), None)), ..audio.clone() };
        vec![
            (
                "scene-compact",
                compact_scene(with_audio(scene_content(&info(), "Secret Girl V1 (DE)", OrgasmState::Ready, 4, &binds(), vec![], false), &audio)),
            ),
            ("scene-audio", with_audio(scene_content(&info(), "Secret Girl V1 (DE)", OrgasmState::Ready, 4, &binds(), vec![], false), &audio)),
            (
                "with-you-audio",
                with_audio(
                    partner_content(
                        &PartnerView::Following { name: "Zaria".into(), voice: "Secret Girl V1 (DE)".into(), talk_level: 4, in_car: true },
                        &binds(),
                        vec![],
                        150,
                    ),
                    &roam,
                ),
            ),
            ("scene-locked", scene_content(&info(), "Madison (EN)", OrgasmState::Locked { remaining_ms: 9_000 }, 2, &binds(), vec![], false)),
            ("scene-ready", scene_content(&info(), "Jessica (EN)", OrgasmState::Ready, 0, &binds(), vec![], false)),
            (
                "scene-orgasm",
                scene_content(&info(), "Secret Girl (DE)", OrgasmState::Active { phase: ClimaxPhase::Peak, progress: 0.55 }, 2, &binds(), vec![], false),
            ),
            (
                "partner",
                partner_content(
                    &PartnerView::Waiting { name: "Zaria".into(), area: "The Jack of Hearts in Crosstown".into(), dist_m: Some(412.0) },
                    &binds(),
                    vec![notice()],
                    150,
                ),
            ),
        ]
    }

    /// Renders the panel states off-screen (as at 1080p) to `VISF_HUD_PREVIEW_DIR`:
    /// `cargo test --lib hud::tests::render_preview -- --ignored`.
    #[test]
    #[ignore]
    fn render_preview() {
        use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS};
        for (name, c) in preview_states() {
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let m = metrics(1080);
                let fonts = Fonts::new(&m);
                let plan = build_plan(&c, m, &GdiMeasure { dc, fonts: &fonts });
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = plan.w;
                bmi.bmiHeader.biHeight = -plan.h;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                assert!(!bmp.is_null() && !bits.is_null());
                let old = SelectObject(dc, bmp);
                paint_plan(dc, &plan, &fonts);
                let px = std::slice::from_raw_parts(bits as *const u8, (plan.w * plan.h * 4) as usize);
                save_bmp(&format!("{}/visf-hud-{name}.bmp", preview_dir()), plan.w, plan.h, px);
                SelectObject(dc, old);
                DeleteObject(bmp);
                DeleteDC(dc);
            }
        }
    }

    /// Real-window smoke test: a stand-in "game" window, the actual HUD thread on top of it, and a
    /// screen capture of the result. Checks that the HUD shows at the bottom left, is painted, and
    /// never takes the foreground. `cargo test --lib hud::tests::live_window_smoke -- --ignored`.
    #[test]
    #[ignore]
    fn live_window_smoke() {
        use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS};
        use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyWindow, FindWindowW, GetWindowRect, IsWindowVisible, PM_REMOVE, PeekMessageW, WS_VISIBLE};
        const HOST_BG: u32 = rgb(40, 90, 60);
        unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if msg == WM_PAINT {
                unsafe {
                    let mut ps: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut ps);
                    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    GetClientRect(hwnd, &mut rc);
                    fill(dc, 0, 0, rc.right, rc.bottom, HOST_BG);
                    EndPaint(hwnd, &ps);
                }
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        let (hw, hh) = (1280, 720);
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class = wide("VISF_TestHost");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(host_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            let host = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                40,
                40,
                hw,
                hh,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            assert!(!host.is_null());
            let fg_before = GetForegroundWindow();
            TEST_HOST.store(host as isize, Ordering::Relaxed);
            let content = scene_content(&info(), "Madison (EN)", OrgasmState::Active { phase: ClimaxPhase::Peak, progress: 0.55 }, 2, &binds(), vec![notice()], false);
            *CONTENT.lock().unwrap() = Some(content.clone());
            STARTED.get_or_init(|| {
                std::thread::Builder::new().name("visf-hud".into()).spawn(window_thread).unwrap();
            });
            // Keep the content fresh and the host painted for 1.5 s.
            let t0 = std::time::Instant::now();
            let mut msg: MSG = std::mem::zeroed();
            while t0.elapsed().as_millis() < 1500 {
                LAST_FRAME_MS.store(crate::now_ms().max(1), Ordering::Relaxed);
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            let hud = FindWindowW(wide("VISF_HUD").as_ptr(), std::ptr::null());
            assert!(!hud.is_null(), "HUD window exists");
            assert!(IsWindowVisible(hud) != 0, "HUD window is visible");
            let mut hr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetWindowRect(hud, &mut hr);
            let plan = PLAN.lock().unwrap().clone().expect("plan built");
            let (px, py) = place(hw, hh, plan.h, false);
            assert_eq!((hr.left, hr.top, hr.right - hr.left, hr.bottom - hr.top), (40 + px, 40 + py, plan.w, plan.h), "HUD sits at the bottom left of the host");
            assert_eq!(GetForegroundWindow(), fg_before, "HUD never takes the foreground");

            // Capture the host area from the screen.
            let screen = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = hw;
            bmi.bmiHeader.biHeight = -hh;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let old = SelectObject(mem, bmp);
            BitBlt(mem, 0, 0, hw, hh, screen, 40, 40, SRCCOPY | 0x4000_0000 /* CAPTUREBLT: include layered windows */);
            let px_data = std::slice::from_raw_parts(bits as *const u8, (hw * hh * 4) as usize);
            save_bmp(&format!("{}/visf-hud-live.bmp", preview_dir()), hw, hh, px_data);
            // The panel area on screen is the dark panel (blended), not the host's green.
            let at = |x: i32, y: i32| {
                let p = &px_data[((y * hw + x) * 4) as usize..][..3];
                (p[2] as i32, p[1] as i32, p[0] as i32)
            };
            let inside = at(px + plan.w - 6, py + plan.m.title_h + plan.m.row_h + 3);
            let outside = at(px + plan.w + 40, py + 10);
            assert!(inside.1 < 60, "panel pixel should be dark, got {inside:?}");
            assert!((outside.1 - 90).abs() < 12, "host pixel should be the host green, got {outside:?}");
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);

            // Content gone (or stale) -> the HUD hides.
            *CONTENT.lock().unwrap() = None;
            let t1 = std::time::Instant::now();
            while t1.elapsed().as_millis() < 400 {
                LAST_FRAME_MS.store(crate::now_ms().max(1), Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            assert!(IsWindowVisible(hud) == 0, "HUD hides without content");
            TEST_HOST.store(0, Ordering::Relaxed);
            DestroyWindow(host);
        }
    }
}
