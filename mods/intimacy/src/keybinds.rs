//! Customizable keyboard & controller bindings for VISF (`mods/intimacy`).
//!
//! Persists to `<launcher_root>\intimacy-keys.ini` (parent of `bin\` on LARP, or beside `vodka.exe`
//! on flat VODKA layouts; override with `BBC_INTIMACY_KEYS_INI`). Supports:
//! - 4 built-in keyboard presets (`Default`, `TKL / 60% (No Numpad)`, `VODKA-Safe (No F7/F10)`,
//!   and `VODKA + TKL`), plus per-action live rebinding from Pause Menu > Mod Settings > Intimacy
//!   or BBC Mod Manager.
//! - Automatic hot-reload whenever `intimacy-keys.ini` changes on disk (every ~1.5s).
//! - Controller modifier swap (`LB Actions / RB Move` vs `RB Actions / LB Move`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use crate::gamepad;

/// Win32 mouse & modifier virtual-key codes + synthetic wheel codes for KB+M bindings.
pub const VK_LBUTTON: i32 = 0x01;
pub const VK_RBUTTON: i32 = 0x02;
pub const VK_MBUTTON: i32 = 0x04;
pub const VK_XBUTTON1: i32 = 0x05;
pub const VK_XBUTTON2: i32 = 0x06;
pub const VK_SHIFT: i32 = 0x10;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12; // Alt
/// Synthetic virtual-key codes for raw mouse scroll-wheel detents (outside Win32's 0..=0xFE range).
pub const VK_WHEEL_UP: i32 = 0x101;
pub const VK_WHEEL_DOWN: i32 = 0x102;

#[inline]
pub const fn is_wheel_vk(vk: i32) -> bool {
    vk == VK_WHEEL_UP || vk == VK_WHEEL_DOWN
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenModal,
    QuickStart,
    EndScene,
    SpendTime,
    SendHome,
    NextStage,
    PrevStage,
    NextPack,
    PrevPack,
    SpeedUp,
    SpeedDown,
    CycleCamera,
    CycleOutfit,
    MoveMod,
    CamYawLeft,
    CamYawRight,
    CamPitchUp,
    CamPitchDown,
    CamZoomIn,
    CamZoomOut,
    ErectDown,
    ErectUp,
    NudgeTarget,
    NudgeLeft,
    NudgeRight,
    NudgeForward,
    NudgeBack,
    NudgeDown,
    NudgeUp,
    NudgeRotLeft,
    NudgeRotRight,
    NudgeReset,
    TeleportToPartner,
    Orgasm,
    CycleVoice,
    ToggleTalk,
    CallHere,
    NextGirl,
    /// In-scene: only the extra girls next to the scene turn into other girls.
    NextExtras,
    /// In-scene: the scene's woman turns into Lucia (her story look if it is known).
    GirlLucia,
    /// In-scene: the scene's woman turns into Vicki (and gets Vicki's voice).
    GirlVicki,
    /// In-scene (VISF+ 2.4.0): the scene's woman gets her clothes back on with one press, off
    /// again with the next.
    ClothesToggle,
    /// In-scene: the loop of the running position (mouth sounds / clapping) off and on.
    ToggleSounds,
    /// In-scene: the loop one tempo folder faster / slower; the animation speed stays.
    SoundFaster,
    SoundSlower,
    /// In-scene: animation speed in fine steps of 0.1 (the usual speed keys step 0.2).
    SpeedFineUp,
    SpeedFineDown,
    /// In-scene: a long orgasm (her long orgasm clip; unlocks like the orgasm).
    LongOrgasm,
    /// In-scene ("420"): gives Jason a joint, or puts it away again.
    Smoke,
    /// In-scene: one more extra girl comes over and pleasures herself next to the scene.
    CallGirl,
    /// In-scene (VISF+ 3.0.4): the flashlight from the camera, Off / 30 / 60 / 100 %.
    Flashlight,
    /// In-scene (VISF+ 3.0.4): the flashlight's colour warmth.
    FlashlightWarmth,
    /// In-scene (VISF+ 3.1.0): the next top / bottom / shoes / tattoos of the scene's woman
    /// (off, as before, the entries of intimacy-clothes.txt).
    ClothesTop,
    ClothesBottom,
    ClothesShoes,
    ClothesTattoos,
    /// In-scene, and for the Lucia you play (VISF+ 3.5.0): the piece the last clothes key brought
    /// leaves intimacy-clothes.txt (asks first).
    ClothesDelete,
}

impl Action {
    pub const ALL: &'static [Action] = &[
        Action::OpenModal,
        Action::QuickStart,
        Action::EndScene,
        Action::SpendTime,
        Action::SendHome,
        Action::NextStage,
        Action::PrevStage,
        Action::NextPack,
        Action::PrevPack,
        Action::SpeedUp,
        Action::SpeedDown,
        Action::CycleCamera,
        Action::CycleOutfit,
        Action::MoveMod,
        Action::CamYawLeft,
        Action::CamYawRight,
        Action::CamPitchUp,
        Action::CamPitchDown,
        Action::CamZoomIn,
        Action::CamZoomOut,
        Action::ErectDown,
        Action::ErectUp,
        Action::NudgeTarget,
        Action::NudgeLeft,
        Action::NudgeRight,
        Action::NudgeForward,
        Action::NudgeBack,
        Action::NudgeDown,
        Action::NudgeUp,
        Action::NudgeRotLeft,
        Action::NudgeRotRight,
        Action::NudgeReset,
        Action::TeleportToPartner,
        Action::Orgasm,
        Action::CycleVoice,
        Action::ToggleTalk,
        Action::CallHere,
        Action::NextGirl,
        Action::NextExtras,
        Action::GirlLucia,
        Action::GirlVicki,
        Action::ToggleSounds,
        Action::SoundFaster,
        Action::SoundSlower,
        Action::SpeedFineUp,
        Action::SpeedFineDown,
        Action::LongOrgasm,
        Action::Smoke,
        Action::CallGirl,
        Action::ClothesToggle,
        Action::Flashlight,
        Action::FlashlightWarmth,
        Action::ClothesTop,
        Action::ClothesBottom,
        Action::ClothesShoes,
        Action::ClothesTattoos,
        Action::ClothesDelete,
    ];

    pub const fn ini_key(self) -> &'static str {
        match self {
            Self::OpenModal => "open_modal",
            Self::QuickStart => "quick_start",
            Self::EndScene => "end_scene",
            Self::SpendTime => "spend_time",
            Self::SendHome => "send_home",
            Self::NextStage => "next_stage",
            Self::PrevStage => "prev_stage",
            Self::NextPack => "next_pack",
            Self::PrevPack => "prev_pack",
            Self::SpeedUp => "speed_up",
            Self::SpeedDown => "speed_down",
            Self::CycleCamera => "cycle_camera",
            Self::CycleOutfit => "cycle_outfit",
            Self::MoveMod => "kb_move_mod",
            Self::CamYawLeft => "cam_yaw_left",
            Self::CamYawRight => "cam_yaw_right",
            Self::CamPitchUp => "cam_pitch_up",
            Self::CamPitchDown => "cam_pitch_down",
            Self::CamZoomIn => "cam_zoom_in",
            Self::CamZoomOut => "cam_zoom_out",
            Self::ErectDown => "erect_down",
            Self::ErectUp => "erect_up",
            Self::NudgeTarget => "nudge_target",
            Self::NudgeLeft => "nudge_left",
            Self::NudgeRight => "nudge_right",
            Self::NudgeForward => "nudge_forward",
            Self::NudgeBack => "nudge_back",
            Self::NudgeDown => "nudge_down",
            Self::NudgeUp => "nudge_up",
            Self::NudgeRotLeft => "nudge_rot_left",
            Self::NudgeRotRight => "nudge_rot_right",
            Self::NudgeReset => "nudge_reset",
            Self::TeleportToPartner => "teleport_to_partner",
            Self::Orgasm => "orgasm",
            Self::CycleVoice => "cycle_voice",
            Self::ToggleTalk => "toggle_talk",
            Self::CallHere => "call_here",
            Self::NextGirl => "next_girl",
            Self::NextExtras => "next_extras",
            Self::GirlLucia => "girl_lucia",
            Self::GirlVicki => "girl_vicki",
            Self::ToggleSounds => "toggle_sounds",
            Self::SoundFaster => "sound_faster",
            Self::SoundSlower => "sound_slower",
            Self::SpeedFineUp => "speed_fine_up",
            Self::SpeedFineDown => "speed_fine_down",
            Self::LongOrgasm => "long_orgasm",
            Self::Smoke => "smoke_joint",
            Self::CallGirl => "call_girl",
            Self::ClothesToggle => "clothes_toggle",
            Self::Flashlight => "flashlight",
            Self::FlashlightWarmth => "flashlight_warmth",
            Self::ClothesTop => "clothes_top",
            Self::ClothesBottom => "clothes_bottom",
            Self::ClothesShoes => "clothes_shoes",
            Self::ClothesTattoos => "clothes_tattoos",
            Self::ClothesDelete => "clothes_delete",
        }
    }

    pub const fn idx(self) -> usize {
        self as usize
    }

    pub fn from_ini_key(k: &str) -> Option<Self> {
        let low = k.trim().to_ascii_lowercase();
        Self::ALL.iter().copied().find(|a| a.ini_key() == low)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Default = 0,
    Tkl = 1,
    VodkaSafe = 2,
    VodkaTkl = 3,
    Custom = 4,
}

impl Preset {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Tkl => "tkl",
            Self::VodkaSafe => "vodka_safe",
            Self::VodkaTkl => "vodka_tkl",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Default (Full KB)",
            Self::Tkl => "TKL / 60% (No Numpad)",
            Self::VodkaSafe => "VODKA-Safe (No F7/F10)",
            Self::VodkaTkl => "VODKA + TKL",
            Self::Custom => "Custom (intimacy-keys.ini)",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "tkl" | "60" | "no_numpad" => Some(Self::Tkl),
            "vodka" | "vodka_safe" | "vodka-safe" => Some(Self::VodkaSafe),
            "vodka_tkl" | "vodka-tkl" => Some(Self::VodkaTkl),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub fn from_choice_idx(i: usize) -> Self {
        match i {
            0 => Self::Default,
            1 => Self::Tkl,
            2 => Self::VodkaSafe,
            3 => Self::VodkaTkl,
            _ => Self::Custom,
        }
    }
}

/// Single KB+M input or 2-input combo (`modifier` + `key`; `0` = none).
/// Supports keyboard keys, mouse buttons (`LMB`, `RMB`, `MMB`, `Mouse4`, `Mouse5`),
/// scroll wheel (`WheelUp`, `WheelDown`), and combos (`Alt+E`, `Ctrl+G`, `Shift+Mouse4`, `RMB+E`, `Ctrl+WheelUp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChord {
    pub modifier: i32,
    pub key: i32,
}

impl KeyChord {
    pub const NONE: Self = Self { modifier: 0, key: 0 };

    pub const fn single(vk: i32) -> Self {
        Self { modifier: 0, key: vk }
    }

    pub const fn combo(modifier: i32, key: i32) -> Self {
        if key == 0 {
            Self::NONE
        } else if modifier == 0 || modifier == key || is_wheel_vk(modifier) {
            Self { modifier: 0, key }
        } else {
            Self { modifier, key }
        }
    }

    #[inline]
    pub const fn is_none(self) -> bool {
        self.key == 0
    }

    #[inline]
    pub const fn is_wheel(self) -> bool {
        is_wheel_vk(self.key)
    }

    pub fn format_ini(self) -> String {
        match (self.modifier, self.key) {
            (_, 0) => "None".to_owned(),
            (0, k) => vk_to_name(k),
            (m, k) => format!("{}+{}", vk_to_name(m), vk_to_name(k)),
        }
    }

    pub fn parse_ini(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("none") || t == "0" {
            return Some(Self::NONE);
        }
        // Standalone "+" means the Plus (=) key, not a combo separator.
        if t != "+"
            && let Some((m_s, k_s)) = t.split_once('+')
            && !m_s.trim().is_empty()
            && !k_s.trim().is_empty()
        {
            let m = name_to_vk(m_s)?;
            let k = name_to_vk(k_s)?;
            if k == 0 {
                return Some(Self::NONE);
            }
            return Some(Self::combo(m, k));
        }
        let k = name_to_vk(t)?;
        Some(if k == 0 { Self::NONE } else { Self::single(k) })
    }
}

/// Up to 2 KB+M chords per action (`KeyChord::NONE` = unbound), preserving dual-key presets
/// (e.g. `RightBracket, PageUp`) while supporting combos & mouse buttons (`Alt+E`, `Mouse4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPair(pub KeyChord, pub KeyChord);

impl KeyPair {
    pub const NONE: Self = Self(KeyChord::NONE, KeyChord::NONE);

    pub const fn single(vk: i32) -> Self {
        Self(KeyChord::single(vk), KeyChord::NONE)
    }

    pub const fn combo(modifier: i32, vk: i32) -> Self {
        Self(KeyChord::combo(modifier, vk), KeyChord::NONE)
    }

    pub const fn dual(a: i32, b: i32) -> Self {
        Self(KeyChord::single(a), KeyChord::single(b))
    }

    #[inline]
    pub const fn is_none(self) -> bool {
        self.0.is_none() && self.1.is_none()
    }

    #[inline]
    pub const fn uses_wheel(self) -> bool {
        self.0.is_wheel() || self.1.is_wheel()
    }

    pub fn format_ini(self) -> String {
        match (self.0.is_none(), self.1.is_none()) {
            (true, true) => "None".to_owned(),
            (false, true) => self.0.format_ini(),
            (true, false) => self.1.format_ini(),
            (false, false) => format!("{}, {}", self.0.format_ini(), self.1.format_ini()),
        }
    }

    pub fn parse_ini(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") || trimmed == "0" {
            return Some(Self::NONE);
        }
        // Note: a standalone "," is the Comma key (`0xBC`), not a separator.
        if trimmed == "," {
            return Some(Self::single(0xBC));
        }
        let mut parts = trimmed.split(',').map(str::trim).filter(|s| !s.is_empty());
        let first = KeyChord::parse_ini(parts.next()?)?;
        let second = match parts.next() {
            Some(s) => KeyChord::parse_ini(s).unwrap_or(KeyChord::NONE),
            None => KeyChord::NONE,
        };
        if first.is_none() && !second.is_none() {
            Some(Self(second, KeyChord::NONE))
        } else if first == second {
            Some(Self(first, KeyChord::NONE))
        } else {
            Some(Self(first, second))
        }
    }
}

/// Zero-allocation stack set of active KB+M combo modifier VKs for `exclude_mods` collision guard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KbModSet {
    vks: [i32; 16],
    len: usize,
}

impl KbModSet {
    pub const EMPTY: Self = Self { vks: [0; 16], len: 0 };

    #[inline]
    pub fn push(&mut self, vk: i32) {
        if vk <= 0 || is_wheel_vk(vk) || self.len >= self.vks.len() {
            return;
        }
        if !self.vks[..self.len].contains(&vk) {
            self.vks[self.len] = vk;
            self.len += 1;
        }
    }

    #[inline]
    pub fn push_pair_mods(&mut self, kp: KeyPair) {
        self.push(kp.0.modifier);
        self.push(kp.1.modifier);
    }

    #[inline]
    pub fn as_slice(&self) -> &[i32] {
        &self.vks[..self.len]
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadAction {
    SpendTime,
    SendHome,
    OpenModal,
    QuickStart,
    EndScene,
    NextStage,
    PrevStage,
    NextPack,
    PrevPack,
    SpeedUp,
    SpeedDown,
    CycleCamera,
    CycleOutfit,
    MoveMod,
    ResetPos,
    ErectUp,
    ErectDown,
    TeleportToPartner,
    Orgasm,
    CycleVoice,
    ToggleTalk,
    CallHere,
    NextGirl,
    /// In-scene: only the extra girls next to the scene turn into other girls.
    NextExtras,
    /// In-scene: long orgasm; the combo must be HELD (see `lib.rs::hold_step`).
    LongOrgasm,
    /// In-scene (VISF+ 3.1.0): the next top / bottom / shoes / tattoos of the scene's woman.
    ClothesTop,
    ClothesBottom,
    ClothesShoes,
    ClothesTattoos,
    /// In-scene (VISF+ 3.5.0): the piece the last clothes key brought leaves the list (asks first).
    ClothesDelete,
    PairToggle,
    PairEdit,
}

impl PadAction {
    pub const ALL: &'static [PadAction] = &[
        PadAction::SpendTime,
        PadAction::SendHome,
        PadAction::OpenModal,
        PadAction::QuickStart,
        PadAction::EndScene,
        PadAction::NextStage,
        PadAction::PrevStage,
        PadAction::NextPack,
        PadAction::PrevPack,
        PadAction::SpeedUp,
        PadAction::SpeedDown,
        PadAction::CycleCamera,
        PadAction::CycleOutfit,
        PadAction::MoveMod,
        PadAction::ResetPos,
        PadAction::ErectUp,
        PadAction::ErectDown,
        PadAction::TeleportToPartner,
        PadAction::Orgasm,
        PadAction::CycleVoice,
        PadAction::ToggleTalk,
        PadAction::CallHere,
        PadAction::NextGirl,
        PadAction::NextExtras,
        PadAction::LongOrgasm,
        PadAction::ClothesTop,
        PadAction::ClothesBottom,
        PadAction::ClothesShoes,
        PadAction::ClothesTattoos,
        PadAction::ClothesDelete,
        PadAction::PairToggle,
        PadAction::PairEdit,
    ];

    pub const fn ini_key(self) -> &'static str {
        match self {
            Self::SpendTime => "pad_spend_time",
            Self::SendHome => "pad_send_home",
            Self::OpenModal => "pad_open_modal",
            Self::QuickStart => "pad_quick_start",
            Self::EndScene => "pad_end_scene",
            Self::NextStage => "pad_next_stage",
            Self::PrevStage => "pad_prev_stage",
            Self::NextPack => "pad_next_pack",
            Self::PrevPack => "pad_prev_pack",
            Self::SpeedUp => "pad_speed_up",
            Self::SpeedDown => "pad_speed_down",
            Self::CycleCamera => "pad_cycle_camera",
            Self::CycleOutfit => "pad_cycle_outfit",
            Self::MoveMod => "pad_move_mod",
            Self::ResetPos => "pad_reset_pos",
            Self::ErectUp => "pad_erect_up",
            Self::ErectDown => "pad_erect_down",
            Self::TeleportToPartner => "pad_teleport_to_partner",
            Self::Orgasm => "pad_orgasm",
            Self::CycleVoice => "pad_cycle_voice",
            Self::ToggleTalk => "pad_toggle_talk",
            Self::CallHere => "pad_call_here",
            Self::NextGirl => "pad_next_girl",
            Self::NextExtras => "pad_next_extras",
            Self::LongOrgasm => "pad_long_orgasm",
            Self::ClothesTop => "pad_clothes_top",
            Self::ClothesBottom => "pad_clothes_bottom",
            Self::ClothesShoes => "pad_clothes_shoes",
            Self::ClothesTattoos => "pad_clothes_tattoos",
            Self::ClothesDelete => "pad_clothes_delete",
            Self::PairToggle => "pad_pair_toggle",
            Self::PairEdit => "pad_pair_edit",
        }
    }

    pub const fn idx(self) -> usize {
        self as usize
    }

    pub fn from_ini_key(k: &str) -> Option<Self> {
        let low = k.trim().to_ascii_lowercase();
        Self::ALL.iter().copied().find(|a| a.ini_key() == low)
    }
}

/// Controller binding: optional `modifier` bit + primary `button` bit (0 = unbound).
/// Supports single buttons (`Y`, `R3`, `RB`) and 2-button combos (`LB+DpadUp`, `LB+B`, `RB+L3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadBind {
    pub modifier: u32,
    pub button: u32,
}

impl PadBind {
    pub const NONE: Self = Self { modifier: 0, button: 0 };

    pub const fn single(button: u32) -> Self {
        Self { modifier: 0, button }
    }

    pub const fn combo(modifier: u32, button: u32) -> Self {
        Self { modifier, button }
    }

    pub fn format_ini(self) -> String {
        match (self.modifier, self.button) {
            (_, 0) => "None".to_owned(),
            (0, b) => pad_btn_to_name(b).to_owned(),
            (m, b) => format!("{}+{}", pad_btn_to_name(m), pad_btn_to_name(b)),
        }
    }

    /// Dual PlayStation + Xbox label for Pause Menu / Mod Settings UI display.
    pub fn format_display(self) -> String {
        match (self.modifier, self.button) {
            (_, 0) => "None".to_owned(),
            (0, b) => pad_btn_to_display_name(b).to_owned(),
            (m, b) => format!("{}+{}", pad_btn_to_display_name(m), pad_btn_to_display_name(b)),
        }
    }

    pub fn parse_ini(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("none") || t == "0" {
            return Some(Self::NONE);
        }
        if let Some((m_s, b_s)) = t.split_once('+') {
            let m = name_to_pad_btn(m_s)?;
            let b = name_to_pad_btn(b_s)?;
            if b == 0 {
                return Some(Self::NONE);
            }
            if m == 0 || m == b {
                return Some(Self::single(b));
            }
            Some(Self::combo(m, b))
        } else {
            let b = name_to_pad_btn(t)?;
            Some(Self::single(b))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings {
    pub preset: Preset,
    pub controller_swap_modifiers: bool,
    pub keys: [KeyPair; Action::ALL.len()],
    pub pad: [PadBind; PadAction::ALL.len()],
}

impl Bindings {
    pub fn for_preset(preset: Preset) -> Self {
        let mut keys = [KeyPair::NONE; Action::ALL.len()];
        // Core actions (Default)
        keys[Action::OpenModal.idx()] = KeyPair::single(0x76); // F7
        keys[Action::QuickStart.idx()] = KeyPair::single(0x77); // F8
        keys[Action::EndScene.idx()] = KeyPair::dual(0x08, 0x79); // Backspace, F10
        // Bootycall hangout prompts: None = use the Xbox title native CUiPrompt button ([Y/F] and [X/R]);
        // bind any key here (e.g. E / G) to also trigger with a custom keyboard hotkey.
        keys[Action::SpendTime.idx()] = KeyPair::NONE;
        keys[Action::SendHome.idx()] = KeyPair::NONE;
        keys[Action::NextStage.idx()] = KeyPair::dual(0xDD, 0x21); // ], PageUp
        keys[Action::PrevStage.idx()] = KeyPair::dual(0xDB, 0x22); // [, PageDown
        // VISF+: plain keys that nothing else uses (upstream's Insert reloads ViceHook's plugins).
        keys[Action::NextPack.idx()] = KeyPair::single(b'0' as i32); // 0 ("Digit0" in the key file)
        keys[Action::PrevPack.idx()] = KeyPair::single(b'M' as i32); // M
        keys[Action::SpeedUp.idx()] = KeyPair::dual(0xBB, 0x6B); // Plus (=), NumpadAdd
        keys[Action::SpeedDown.idx()] = KeyPair::dual(0xBD, 0x6D); // Minus (-), NumpadSub
        keys[Action::CycleCamera.idx()] = KeyPair::single(0x75); // F6
        keys[Action::CycleOutfit.idx()] = KeyPair::single(0x78); // F9

        // Orbit camera (I/J/K/L + O/P)
        keys[Action::CamYawLeft.idx()] = KeyPair::single(b'J' as i32);
        keys[Action::CamYawRight.idx()] = KeyPair::single(b'L' as i32);
        keys[Action::CamPitchUp.idx()] = KeyPair::single(b'I' as i32);
        keys[Action::CamPitchDown.idx()] = KeyPair::single(b'K' as i32);
        keys[Action::CamZoomIn.idx()] = KeyPair::single(b'O' as i32);
        keys[Action::CamZoomOut.idx()] = KeyPair::single(b'P' as i32);

        // Positioning & erection (Full KB Numpad)
        keys[Action::ErectDown.idx()] = KeyPair::single(0x61); // Numpad1
        keys[Action::ErectUp.idx()] = KeyPair::single(0x63); // Numpad3
        keys[Action::NudgeTarget.idx()] = KeyPair::single(0x60); // Numpad0
        keys[Action::NudgeLeft.idx()] = KeyPair::single(0x64); // Numpad4
        keys[Action::NudgeRight.idx()] = KeyPair::single(0x66); // Numpad6
        keys[Action::NudgeForward.idx()] = KeyPair::single(0x68); // Numpad8
        keys[Action::NudgeBack.idx()] = KeyPair::single(0x62); // Numpad2
        keys[Action::NudgeDown.idx()] = KeyPair::single(0x67); // Numpad7
        keys[Action::NudgeUp.idx()] = KeyPair::single(0x69); // Numpad9
        keys[Action::NudgeRotLeft.idx()] = KeyPair::single(0x6F); // NumpadDiv
        keys[Action::NudgeRotRight.idx()] = KeyPair::single(0x6A); // NumpadMul
        keys[Action::NudgeReset.idx()] = KeyPair::single(0x65); // Numpad5

        // VISF Teleport Edition additions. Alt combos on purpose: Kerosene's "auto" hotkeys use
        // F2/F3/F4/F11/F12 under VODKA, so plain F-keys would collide.
        // Free-roam: teleport to a booked partner waiting at her pickup spot (Fappages / Pester / Mandy).
        keys[Action::TeleportToPartner.idx()] = KeyPair::combo(VK_MENU, b'T' as i32); // Alt+T
        // Free-roam: have a waiting partner brought to Jason for $150.
        keys[Action::CallHere.idx()] = KeyPair::combo(VK_MENU, b'C' as i32); // Alt+C
        // In-scene: orgasm once the position has played 15 s (runs by itself).
        keys[Action::Orgasm.idx()] = KeyPair::combo(VK_MENU, b'O' as i32); // Alt+O
        // In-scene: dirty talk on/off.
        keys[Action::ToggleTalk.idx()] = KeyPair::combo(VK_MENU, b'P' as i32); // Alt+P
        // In-scene: turn her into the next girl of the roster.
        keys[Action::NextGirl.idx()] = KeyPair::combo(VK_MENU, b'G' as i32); // Alt+G
        keys[Action::NextExtras.idx()] = KeyPair::single(b'2' as i32); // 2
        keys[Action::GirlLucia.idx()] = KeyPair::single(b'3' as i32); // 3
        keys[Action::GirlVicki.idx()] = KeyPair::single(b'4' as i32); // 4
        // In-scene: mouth / clapping loop of the running position off and on.
        keys[Action::ToggleSounds.idx()] = KeyPair::combo(VK_MENU, b'S' as i32); // Alt+S
        // In-scene: the loop one tempo folder faster / slower (animation speed unchanged). One plain
        // key each (PageUp / PageDown already change the position in this preset).
        keys[Action::SoundFaster.idx()] = KeyPair::single(0xBE); // Period (.)
        keys[Action::SoundSlower.idx()] = KeyPair::single(0xBC); // Comma (,)
        // In-scene: animation speed in steps of 0.1. Plain letters that every keyboard layout and
        // every controller-macro tool knows (no umlaut / punctuation keys), and that neither a
        // scene action nor the keyboard stand-ins for pad buttons use.
        keys[Action::SpeedFineUp.idx()] = KeyPair::single(b'U' as i32); // U
        keys[Action::SpeedFineDown.idx()] = KeyPair::single(b'T' as i32); // T
        // In-scene: long orgasm.
        keys[Action::LongOrgasm.idx()] = KeyPair::combo(VK_MENU, b'L' as i32); // Alt+L
        keys[Action::Smoke.idx()] = KeyPair::single(b'B' as i32); // B
        keys[Action::CallGirl.idx()] = KeyPair::single(b'1' as i32); // 1
        // In-scene: her clothes on / off. A plain digit no other bind uses as its default (the
        // letters are all taken, see `CALL_GIRL`; a lone "0" means "no key" in the key file).
        keys[Action::ClothesToggle.idx()] = KeyPair::single(b'7' as i32); // 7
        // In-scene (VISF+ 3.0.4): the flashlight and its colour, the next free plain digits (no
        // VISF+ default and no key of VODKA's bindings.ini uses 8 or 9).
        keys[Action::Flashlight.idx()] = KeyPair::single(b'8' as i32); // 8
        keys[Action::FlashlightWarmth.idx()] = KeyPair::single(b'9' as i32); // 9
        // In-scene (VISF+ 3.1.0): her top, bottom, shoes and tattoos. The last plain digits and
        // the last letters that neither VISF+ nor VODKA's bindings.ini uses.
        keys[Action::ClothesTop.idx()] = KeyPair::single(b'5' as i32); // 5
        keys[Action::ClothesBottom.idx()] = KeyPair::single(b'6' as i32); // 6
        keys[Action::ClothesShoes.idx()] = KeyPair::single(b'Y' as i32); // Y
        keys[Action::ClothesTattoos.idx()] = KeyPair::single(b'Z' as i32); // Z
        // In-scene (VISF+ 3.5.0): asks before it deletes, so one key is enough. Delete is "previous
        // pack" on the presets without a numpad.
        keys[Action::ClothesDelete.idx()] = if matches!(preset, Preset::Tkl | Preset::VodkaTkl) {
            KeyPair::combo(VK_MENU, 0x2E) // Alt+Delete
        } else {
            KeyPair::single(0x2E) // Delete
        };
        // In-scene: cycle her voice (all built-in voice sets).
        keys[Action::CycleVoice.idx()] = KeyPair::combo(VK_MENU, b'V' as i32); // Alt+V

        // Apply VODKA-Safe overrides (avoid VODKA native F7 First Person & F10 Overlay)
        if matches!(preset, Preset::VodkaSafe | Preset::VodkaTkl) {
            keys[Action::OpenModal.idx()] = KeyPair::single(0x74); // F5
            keys[Action::EndScene.idx()] = KeyPair::single(0x08); // Backspace
        }

        // Apply TKL / 60% overrides (zero Numpad keys required)
        if matches!(preset, Preset::Tkl | Preset::VodkaTkl) {
            keys[Action::PrevPack.idx()] = KeyPair::single(0x2E); // Delete (M is SoundFaster on TKL)
            keys[Action::SpeedUp.idx()] = KeyPair::single(0xBB); // Plus (=)
            keys[Action::SpeedDown.idx()] = KeyPair::single(0xBD); // Minus (-)
            keys[Action::ErectDown.idx()] = KeyPair::single(0xBA); // Semicolon (;)
            keys[Action::ErectUp.idx()] = KeyPair::single(0xDE); // Quote (')
            keys[Action::NudgeTarget.idx()] = KeyPair::single(0xDC); // Backslash (\)
            keys[Action::NudgeLeft.idx()] = KeyPair::single(0x25); // Left
            keys[Action::NudgeRight.idx()] = KeyPair::single(0x27); // Right
            keys[Action::NudgeForward.idx()] = KeyPair::single(0x26); // Up
            keys[Action::NudgeBack.idx()] = KeyPair::single(0x28); // Down
            keys[Action::NudgeDown.idx()] = KeyPair::single(0x23); // End
            keys[Action::NudgeUp.idx()] = KeyPair::single(0x24); // Home
            keys[Action::NudgeRotLeft.idx()] = KeyPair::single(0xBC); // Comma (,)
            keys[Action::NudgeRotRight.idx()] = KeyPair::single(0xBE); // Period (.)
            keys[Action::NudgeReset.idx()] = KeyPair::single(0xBF); // Slash (/)
            // Comma / Period turn the scene here, so the sound tempo moves to N / M.
            keys[Action::SoundFaster.idx()] = KeyPair::single(b'M' as i32); // M
            keys[Action::SoundSlower.idx()] = KeyPair::single(b'N' as i32); // N

        }

        let effective = if preset == Preset::Custom { Preset::Default } else { preset };
        Self {
            preset: effective,
            controller_swap_modifiers: false,
            keys,
            pad: Self::pad_defaults(false),
        }
    }

    pub fn pad_defaults(swapped: bool) -> [PadBind; PadAction::ALL.len()] {
        let act = if swapped { gamepad::BTN_RB } else { gamepad::BTN_LB };
        let mv = if swapped { gamepad::BTN_LB } else { gamepad::BTN_RB };
        let mut pad = [PadBind::NONE; PadAction::ALL.len()];
        pad[PadAction::SpendTime.idx()] = PadBind::NONE; // Uses the Xbox title native [Y] CUiPrompt unless customized
        pad[PadAction::SendHome.idx()] = PadBind::NONE; // Uses the Xbox title native [X] CUiPrompt unless customized
        pad[PadAction::OpenModal.idx()] = PadBind::NONE;
        // Free roam, next to an extra dancer (her prompts then replace the others): a button alone,
        // LB has enough to do there (VISF+ 3.6.4).
        pad[PadAction::PairToggle.idx()] = PadBind::single(gamepad::BTN_X);
        pad[PadAction::PairEdit.idx()] = PadBind::combo(mv, gamepad::BTN_RTHUMB);
        pad[PadAction::QuickStart.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_UP);
        pad[PadAction::EndScene.idx()] = PadBind::combo(act, gamepad::BTN_B);
        pad[PadAction::NextStage.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_RIGHT);
        pad[PadAction::PrevStage.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_LEFT);
        pad[PadAction::NextPack.idx()] = PadBind::combo(act, gamepad::BTN_X);
        // VISF+: upstream's LB+A is "next voice" here.
        pad[PadAction::PrevPack.idx()] = PadBind::combo(mv, gamepad::BTN_BACK);
        // Speed up is LB+D-Pad Up (next to speed down on LB+D-Pad Down); the orgasm is LB+R3.
        pad[PadAction::SpeedUp.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_UP);
        pad[PadAction::SpeedDown.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_DOWN);
        pad[PadAction::CycleCamera.idx()] = PadBind::combo(act, mv);
        pad[PadAction::CycleOutfit.idx()] = PadBind::combo(act, gamepad::BTN_Y);
        pad[PadAction::MoveMod.idx()] = PadBind::single(mv);
        pad[PadAction::ResetPos.idx()] = PadBind::combo(mv, gamepad::BTN_LTHUMB);
        pad[PadAction::ErectUp.idx()] = PadBind::NONE;
        pad[PadAction::ErectDown.idx()] = PadBind::NONE;
        // Free-roam only (never polled in a scene, where LB+DpadDown is Speed Down). Kerosene uses
        // RB+Left and ViceMenu RB+Right, so the LB side stays clear of both.
        pad[PadAction::TeleportToPartner.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_DOWN);
        // Free-roam only: bring a waiting partner to Jason ($150).
        pad[PadAction::CallHere.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_RIGHT);
        // In-scene only: LB+R3 = orgasm.
        pad[PadAction::Orgasm.idx()] = PadBind::combo(act, gamepad::BTN_RTHUMB);
        // In-scene only: LB+A is unused by every other scene action.
        pad[PadAction::CycleVoice.idx()] = PadBind::combo(act, gamepad::BTN_A);
        // In-scene only: LB+View (Back) is unused by every other scene action.
        pad[PadAction::ToggleTalk.idx()] = PadBind::combo(act, gamepad::BTN_BACK);
        // In-scene only: LB+D-Pad Right (free roam uses it for "bring her here").
        pad[PadAction::NextGirl.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_RIGHT);
        // In-scene only: LB+D-Pad Left = only the extra girls around the scene change.
        pad[PadAction::NextExtras.idx()] = PadBind::combo(act, gamepad::BTN_DPAD_LEFT);
        // In-scene only: LB + left stick pressed in and HELD for about 0.7 s = long orgasm.
        pad[PadAction::LongOrgasm.idx()] = PadBind::combo(act, gamepad::BTN_LTHUMB);
        // In-scene only (VISF+ 3.1.0): the hold-to-move button with the four face buttons, which
        // nothing used: Y (up) her top, A (down) her bottom, X her shoes, B her tattoos. Without
        // the sticks or the D-pad nothing is moved.
        pad[PadAction::ClothesTop.idx()] = PadBind::combo(mv, gamepad::BTN_Y);
        pad[PadAction::ClothesBottom.idx()] = PadBind::combo(mv, gamepad::BTN_A);
        pad[PadAction::ClothesShoes.idx()] = PadBind::combo(mv, gamepad::BTN_X);
        pad[PadAction::ClothesTattoos.idx()] = PadBind::combo(mv, gamepad::BTN_B);
        // In-scene only (VISF+ 3.5.0): nothing else uses the triggers with the hold-to-move button.
        pad[PadAction::ClothesDelete.idx()] = PadBind::combo(mv, gamepad::BTN_LT);
        pad
    }

    /// A pad combo that one of the two "next girl" actions uses is theirs alone: the position
    /// change (`NextStage` / `PrevStage`) bound to the same combo does not fire in a scene.
    pub fn pad_taken_by_girl_change(&self, action: PadAction) -> bool {
        let bind = self.get_pad(action);
        bind != PadBind::NONE && [PadAction::NextGirl, PadAction::NextExtras].iter().any(|g| *g != action && self.get_pad(*g) == bind)
    }

    pub fn detect_pad_preset(&self) -> &'static str {
        if self.pad == Self::pad_defaults(false) {
            "standard"
        } else if self.pad == Self::pad_defaults(true) {
            "swapped"
        } else {
            "custom"
        }
    }

    pub fn detect_preset(&self) -> Preset {
        for p in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            if Self::for_preset(p).keys == self.keys {
                return p;
            }
        }
        Preset::Custom
    }

    #[inline]
    pub fn get(&self, action: Action) -> KeyPair {
        self.keys[action.idx()]
    }

    #[inline]
    pub fn get_pad(&self, action: PadAction) -> PadBind {
        self.pad[action.idx()]
    }

    /// The controller's action modifier (LB by default, RB with swapped modifiers): the one the
    /// outfit bind is held with.
    #[inline]
    pub fn action_mod_mask(&self) -> u32 {
        let m = self.pad[PadAction::CycleOutfit.idx()].modifier;
        if m != 0 { m } else { gamepad::BTN_LB }
    }

    /// Mask of controller hold-to-move modifier (`RB` by default, or whatever `pad_move_mod` is bound to).
    #[inline]
    pub fn move_mod_mask(&self) -> u32 {
        let b = self.pad[PadAction::MoveMod.idx()];
        b.modifier | b.button
    }

    pub fn group_dismiss(&self) -> PadBind {
        let custom = self.get_pad(PadAction::SendHome);
        if custom.modifier != 0 && custom.button != 0 && custom.modifier != custom.button { custom }
        else { PadBind::combo(gamepad::BTN_LB, gamepad::BTN_X) }
    }

    pub fn pair_angle(&self, action: PadAction) -> PadBind {
        let custom = self.get_pad(action);
        let button = if action == PadAction::ErectUp { gamepad::BTN_DPAD_UP } else { gamepad::BTN_DPAD_DOWN };
        let free = !PadAction::ALL.iter().any(|&a| self.get_pad(a) == PadBind::single(button));
        if custom == PadBind::NONE && free { PadBind::single(button) } else { custom }
    }

    /// Mask of controller modifiers used by crib hangout prompts (`SpendTime` / `SendHome`).
    #[inline]
    pub fn crib_used_pad_modifiers(&self) -> u32 {
        self.pad[PadAction::SpendTime.idx()].modifier | self.pad[PadAction::SendHome.idx()].modifier
    }

    /// Mask of controller modifiers used by active-scene actions (plus hold-to-move modifier).
    #[inline]
    pub fn scene_used_pad_modifiers(&self) -> u32 {
        let mut m = self.move_mod_mask();
        for &a in &[
            PadAction::EndScene,
            PadAction::NextStage,
            PadAction::PrevStage,
            PadAction::NextPack,
            PadAction::PrevPack,
            PadAction::SpeedUp,
            PadAction::SpeedDown,
            PadAction::CycleCamera,
            PadAction::CycleOutfit,
            PadAction::ResetPos,
            PadAction::ErectUp,
            PadAction::ErectDown,
            PadAction::Orgasm,
            PadAction::CycleVoice,
            PadAction::ToggleTalk,
            PadAction::NextGirl,
            PadAction::NextExtras,
            PadAction::LongOrgasm,
            PadAction::ClothesTop,
            PadAction::ClothesBottom,
            PadAction::ClothesShoes,
            PadAction::ClothesTattoos,
            PadAction::ClothesDelete,
        ] {
            m |= self.pad[a.idx()].modifier;
        }
        m
    }

    /// Mask of controller modifiers used by out-of-scene hotkeys (`OpenModal` / `QuickStart` / crib).
    #[inline]
    pub fn freeroam_used_pad_modifiers(&self) -> u32 {
        self.crib_used_pad_modifiers()
            | self.pad[PadAction::OpenModal.idx()].modifier
            | self.pad[PadAction::QuickStart.idx()].modifier
            | self.pad[PadAction::TeleportToPartner.idx()].modifier
            | self.pad[PadAction::CallHere.idx()].modifier
            | self.pad[PadAction::PairEdit.idx()].modifier
            | self.pad[PadAction::PairToggle.idx()].modifier
    }

    /// Active KB+M combo modifiers used by crib hangout prompts (`SpendTime` / `SendHome`).
    pub fn crib_used_kb_modifiers(&self) -> KbModSet {
        let mut s = KbModSet::EMPTY;
        s.push_pair_mods(self.keys[Action::SpendTime.idx()]);
        s.push_pair_mods(self.keys[Action::SendHome.idx()]);
        s
    }

    /// Active KB+M combo modifiers used by out-of-scene hotkeys (`OpenModal` / `QuickStart` / crib).
    pub fn freeroam_used_kb_modifiers(&self) -> KbModSet {
        let mut s = self.crib_used_kb_modifiers();
        s.push_pair_mods(self.keys[Action::OpenModal.idx()]);
        s.push_pair_mods(self.keys[Action::QuickStart.idx()]);
        s.push_pair_mods(self.keys[Action::TeleportToPartner.idx()]);
        s.push_pair_mods(self.keys[Action::CallHere.idx()]);
        s.push_pair_mods(self.keys[Action::CallGirl.idx()]);
        s
    }

    /// Active KB+M combo modifiers used by active-scene actions (plus optional `kb_move_mod`).
    pub fn scene_used_kb_modifiers(&self) -> KbModSet {
        let mut s = KbModSet::EMPTY;
        let mv = self.keys[Action::MoveMod.idx()];
        s.push(mv.0.modifier);
        s.push(mv.0.key);
        s.push(mv.1.modifier);
        s.push(mv.1.key);
        for &a in &[
            Action::EndScene,
            Action::NextStage,
            Action::PrevStage,
            Action::NextPack,
            Action::PrevPack,
            Action::SpeedUp,
            Action::SpeedDown,
            Action::CycleCamera,
            Action::CycleOutfit,
            Action::ErectUp,
            Action::ErectDown,
            Action::NudgeTarget,
            Action::NudgeLeft,
            Action::NudgeRight,
            Action::NudgeForward,
            Action::NudgeBack,
            Action::NudgeDown,
            Action::NudgeUp,
            Action::NudgeRotLeft,
            Action::NudgeRotRight,
            Action::NudgeReset,
            Action::Orgasm,
            Action::CycleVoice,
            Action::ToggleTalk,
            Action::NextGirl,
            Action::NextExtras,
            Action::GirlLucia,
            Action::GirlVicki,
            Action::ToggleSounds,
            Action::SoundFaster,
            Action::SoundSlower,
            Action::SpeedFineUp,
            Action::SpeedFineDown,
            Action::LongOrgasm,
            Action::Smoke,
            Action::CallGirl,
            Action::ClothesToggle,
            Action::Flashlight,
            Action::FlashlightWarmth,
            Action::ClothesTop,
            Action::ClothesBottom,
            Action::ClothesShoes,
            Action::ClothesTattoos,
        ] {
            s.push_pair_mods(self.keys[a.idx()]);
        }
        s
    }

    /// Mask of any active-scene action modifier held (used to avoid colliding orbit camera with scene combos).
    #[inline]
    pub fn any_action_mod_held(&self, pad: &gamepad::PadState) -> bool {
        pad.any_held(self.scene_used_pad_modifiers())
    }

    pub fn to_ini(&self) -> String {
        let mut s = String::from(
            "; VISF+ (VI Sex Framework, extended edition) Keybinds (Keyboard + Mouse + Controller) — edit here, in Pause Menu > Mod Settings > VISF+, or in BBC Mod Manager.\r\n\
             ; Changes hot-reload automatically in-game (~1.5s).\r\n\
             ; Keyboard & Mouse names: F1..F12, Backspace, Tab, Enter, Space, Insert, Delete, Home, End, PageUp, PageDown,\r\n\
             ; Left, Right, Up, Down, A..Z, 0..9, Numpad0..Numpad9, NumpadDiv, NumpadMul, NumpadAdd, NumpadSub,\r\n\
             ; LeftBracket, RightBracket, Plus, Minus, Semicolon, Quote, Comma, Period, Slash, Backslash, Tilde,\r\n\
             ; Shift, Ctrl, Alt, LMB, RMB, MMB, Mouse4, Mouse5, WheelUp, WheelDown, None.\r\n\
             ; KB+M combos use '+' (e.g. spend_time = Alt+E, send_home = Ctrl+G, next_stage = Alt+WheelUp). Comma separates 2 alternates.\r\n\
             ; Controller names: A, B, X, Y, LB, RB, LT, RT, L3, R3, DpadUp, DpadDown, DpadLeft, DpadRight, Start, Back, None.\r\n\
             ; Combos use '+' (e.g. pad_end_scene = LB+B). PlayStation names (L1/R1/L2/R2/Cross/Circle/Square/Triangle) also parse.\r\n\r\n",
        );
        s.push_str(&format!("preset = {}\r\n", self.detect_preset().id()));
        s.push_str(&format!(
            "controller_swap_modifiers = {}\r\n\r\n",
            u8::from(self.controller_swap_modifiers)
        ));
        for &a in Action::ALL {
            s.push_str(&format!("{} = {}\r\n", a.ini_key(), self.keys[a.idx()].format_ini()));
        }
        s.push_str("\r\n; Controller bindings\r\n");
        for &pa in PadAction::ALL {
            s.push_str(&format!("{} = {}\r\n", pa.ini_key(), self.pad[pa.idx()].format_ini()));
        }
        s
    }

    pub fn parse_ini(text: &str) -> Self {
        let mut preset_hint = Preset::Default;
        let mut swap_mod = false;
        let mut overrides: Vec<(Action, KeyPair)> = Vec::new();
        let mut pad_overrides: Vec<(PadAction, PadBind)> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim();
            let v = v.trim();
            if k.eq_ignore_ascii_case("preset") {
                if let Some(p) = Preset::from_id(v) {
                    preset_hint = p;
                }
            } else if k.eq_ignore_ascii_case("controller_swap_modifiers") {
                swap_mod = v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("on");
            } else if let Some(pa) = PadAction::from_ini_key(k)
                && let Some(pb) = PadBind::parse_ini(v)
            {
                pad_overrides.push((pa, pb));
            } else if let Some(act) = Action::from_ini_key(k)
                && let Some(kp) = KeyPair::parse_ini(v)
            {
                overrides.push((act, kp));
            }
        }

        let mut b = Self::for_preset(preset_hint);
        b.controller_swap_modifiers = swap_mod;
        b.pad = Self::pad_defaults(swap_mod);
        for (act, kp) in overrides {
            b.keys[act.idx()] = kp;
        }
        let orgasm_explicit = pad_overrides.iter().any(|(pa, _)| matches!(pa, PadAction::Orgasm));
        for (pa, pb) in pad_overrides {
            b.pad[pa.idx()] = pb;
        }
        // A settings file from the build that had speed-up on LB+R3 names only that line. The
        // orgasm sits on LB+R3 now, so the two would collide and speed-up would never fire:
        // speed-up goes back to its default (LB+D-Pad Up) unless the orgasm was bound by hand.
        if !orgasm_explicit && b.pad[PadAction::SpeedUp.idx()] == b.pad[PadAction::Orgasm.idx()] && b.pad[PadAction::Orgasm.idx()] != PadBind::NONE {
            b.pad[PadAction::SpeedUp.idx()] = Self::pad_defaults(swap_mod)[PadAction::SpeedUp.idx()];
        }
        b.preset = b.detect_preset();
        if b.detect_pad_preset() == "swapped" {
            b.controller_swap_modifiers = true;
        } else if b.detect_pad_preset() == "standard" {
            b.controller_swap_modifiers = false;
        }
        b
    }
}

/// Live reverse map of the 16 native in-game UI icon-movie slots (`PadControl`) to their
/// rendered PC keycap virtual-key codes (parsed from VODKA's `bindings.ini` or LARP's defaults).
///
/// VODKA / LARP redraws each of the 16 Xbox gamepad icon sprites using the FIRST key bound to
/// that button in `bindings.ini`. Mapping a KB+M crib bind (`SpendTime` / `SendHome`) through
/// this table lets the game's native `CUiPrompt` draw exact real keycap icons (`(Ctrl) (E)`,
/// `(Ctrl) (R)`, `(F)`, `(Space)`, etc.) with zero fake bracket text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KbmIconMap {
    /// `(gamepad::BTN_*, vk)` for each of the 16 icon-movie slots in lookup priority order.
    slots: [(u32, i32); 16],
}

impl KbmIconMap {
    /// VODKA's exact default `bindings.ini` first-key mapping.
    pub const fn vodka_default() -> Self {
        Self {
            slots: [
                (gamepad::BTN_Y, b'F' as i32),
                (gamepad::BTN_X, 0x20),                  // Space
                (gamepad::BTN_A, VK_SHIFT),              // Shift
                (gamepad::BTN_B, b'R' as i32),
                (gamepad::BTN_LB, 0x09),                 // Tab
                (gamepad::BTN_RB, b'Q' as i32),
                (gamepad::BTN_LT, VK_RBUTTON),           // RMB (Mouse2)
                (gamepad::BTN_RT, VK_LBUTTON),           // LMB (Mouse1)
                (gamepad::BTN_LTHUMB, VK_CONTROL),       // Ctrl
                (gamepad::BTN_RTHUMB, b'C' as i32),
                (gamepad::BTN_DPAD_RIGHT, b'E' as i32),
                (gamepad::BTN_DPAD_UP, 0x26),            // Up
                (gamepad::BTN_DPAD_DOWN, 0x28),          // Down
                (gamepad::BTN_DPAD_LEFT, 0x25),          // Left
                (gamepad::BTN_BACK, b'V' as i32),
                (gamepad::BTN_START, 0x1B),              // Esc
            ],
        }
    }

    /// LARP's default stand-in gamepad mapping (`larp_core::pad::fallback_key`).
    pub const fn larp_default() -> Self {
        Self {
            slots: [
                (gamepad::BTN_Y, b'Y' as i32),
                (gamepad::BTN_X, b'X' as i32),
                (gamepad::BTN_A, 0x0D),                  // Enter
                (gamepad::BTN_B, 0x08),                  // Backspace
                (gamepad::BTN_LB, b'Q' as i32),
                (gamepad::BTN_RB, b'E' as i32),
                (gamepad::BTN_LT, b'Z' as i32),
                (gamepad::BTN_RT, b'C' as i32),
                (gamepad::BTN_LTHUMB, b'F' as i32),
                (gamepad::BTN_RTHUMB, b'H' as i32),
                (gamepad::BTN_DPAD_RIGHT, 0x27),         // Right
                (gamepad::BTN_DPAD_UP, 0x26),            // Up
                (gamepad::BTN_DPAD_DOWN, 0x28),          // Down
                (gamepad::BTN_DPAD_LEFT, 0x25),          // Left
                (gamepad::BTN_BACK, 0x09),               // Tab
                (gamepad::BTN_START, 0x1B),              // Esc
            ],
        }
    }

    /// True if `vk` has a renderable keycap label in VODKA/LARP's `prompts.rs::key_label`.
    fn is_labelable_keycap_vk(vk: i32) -> bool {
        matches!(
            vk,
            VK_LBUTTON
                | VK_RBUTTON
                | VK_MBUTTON
                | VK_XBUTTON1
                | VK_XBUTTON2
                | 0x08 // Backspace
                | 0x09 // Tab
                | 0x0D // Enter
                | VK_SHIFT
                | VK_CONTROL
                | VK_MENU
                | 0x1B // Esc
                | 0x20 // Space
                | 0x25..=0x28 // Arrow keys
                | 0x30..=0x39 // 0..9
                | 0x41..=0x5A // A..Z
        )
    }

    #[inline]
    fn normalize_mod_vk(vk: i32) -> i32 {
        match vk {
            0xA0 | 0xA1 => VK_SHIFT,
            0xA2 | 0xA3 => VK_CONTROL,
            0xA4 | 0xA5 => VK_MENU,
            other => other,
        }
    }

    fn set_slot(&mut self, pad_btn: u32, vk: i32) {
        for slot in &mut self.slots {
            if slot.0 == pad_btn {
                slot.1 = vk;
                return;
            }
        }
    }

    /// Parses VODKA's `bindings.ini` (matching `larp_game::prompts::labels_for`, which picks the
    /// FIRST labelable key per gamepad button).
    pub fn parse_bindings_ini(text: &str) -> Self {
        let mut map = Self::vodka_default();
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let pad_btn = match k.trim().to_ascii_lowercase().as_str() {
                "a" => gamepad::BTN_A,
                "b" => gamepad::BTN_B,
                "x" => gamepad::BTN_X,
                "y" => gamepad::BTN_Y,
                "lb" | "leftshoulder" => gamepad::BTN_LB,
                "rb" | "rightshoulder" => gamepad::BTN_RB,
                "lt" | "lefttrigger" => gamepad::BTN_LT,
                "rt" | "righttrigger" => gamepad::BTN_RT,
                "ls" | "leftstick" => gamepad::BTN_LTHUMB,
                "rs" | "rightstick" => gamepad::BTN_RTHUMB,
                "menu" | "start" => gamepad::BTN_START,
                "view" | "back" => gamepad::BTN_BACK,
                "dpadup" | "up" => gamepad::BTN_DPAD_UP,
                "dpaddown" | "down" => gamepad::BTN_DPAD_DOWN,
                "dpadleft" | "left" => gamepad::BTN_DPAD_LEFT,
                "dpadright" | "right" => gamepad::BTN_DPAD_RIGHT,
                _ => continue,
            };
            let first_vk = v
                .split(',')
                .filter_map(|tok| name_to_vk(tok.trim()).map(Self::normalize_mod_vk))
                .find(|&vk| Self::is_labelable_keycap_vk(vk))
                .unwrap_or(0);
            map.set_slot(pad_btn, first_vk);
        }
        map
    }

    /// Returns the native `gamepad::BTN_*` icon slot whose rendered keycap is `vk`, or `0` if none.
    pub fn vk_to_pad_btn(&self, vk: i32) -> u32 {
        let norm = Self::normalize_mod_vk(vk);
        if norm == 0 || is_wheel_vk(norm) {
            return 0;
        }
        for &(btn, slot_vk) in &self.slots {
            if slot_vk == norm {
                return btn;
            }
        }
        0
    }

    /// Maps a KB+M `KeyPair` for a crib prompt (`SpendTime` / `SendHome`) into the exact native
    /// `PadBind` whose keycap icon(s) the game's `CUiPrompt` renders on screen:
    /// - `KeyPair::NONE` -> `Some(PadBind::NONE)` (default Game Prompt: single `Y`/`X` -> `F`/`Space`).
    /// - Single key or 2-key combo whose key(s) exist in the icon movie -> `Some(PadBind)`.
    /// - Any key without a native keycap sprite (e.g. `Alt`, `G`, `F5`) -> `None`.
    pub fn chord_to_icon_pad(&self, kp: KeyPair) -> Option<PadBind> {
        if kp.is_none() {
            return Some(PadBind::NONE);
        }
        let chord = if !kp.0.is_none() { kp.0 } else { kp.1 };
        let key_btn = self.vk_to_pad_btn(chord.key);
        if key_btn == 0 {
            return None;
        }
        if chord.modifier != 0 {
            let mod_btn = self.vk_to_pad_btn(chord.modifier);
            if mod_btn == 0 || mod_btn == key_btn {
                return None;
            }
            Some(PadBind::combo(mod_btn, key_btn))
        } else {
            Some(PadBind::single(key_btn))
        }
    }
}

/// Extracts a JSON string value for `"key": "value"` from `launcher-config.json` without a JSON crate.
fn extract_json_str_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut rest = json;
    while let Some(pos) = rest.find(&needle) {
        rest = &rest[pos + needle.len()..];
        let after_ws = rest.trim_start();
        let Some(after_colon) = after_ws.strip_prefix(':') else { continue };
        let after_colon = after_colon.trim_start();
        let Some(after_q) = after_colon.strip_prefix('"') else { continue };
        let mut out = String::new();
        let mut chars = after_q.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(esc) = chars.next() {
                        match esc {
                            '\\' => out.push('\\'),
                            '"' => out.push('"'),
                            '/' => out.push('/'),
                            other => out.push(other),
                        }
                    }
                }
                '"' => return (!out.trim().is_empty()).then_some(out),
                other => out.push(other),
            }
        }
    }
    None
}

fn find_bindings_ini_path() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(ref dir) = exe_dir {
        let cfg_path = dir.join("launcher-config.json");
        if let Ok(raw) = fs::read_to_string(&cfg_path) {
            if let Some(b) = extract_json_str_field(&raw, "bindings") {
                candidates.push(PathBuf::from(b));
            }
            if let Some(gd) = extract_json_str_field(&raw, "gameDir") {
                candidates.push(PathBuf::from(gd).join("bindings.ini"));
            }
        }
        candidates.push(dir.join("bindings.ini"));
        if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"))
            && let Some(parent) = dir.parent()
        {
            candidates.push(parent.join("bindings.ini"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("bindings.ini"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn running_in_vodka() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("vodka.exe")))
        .unwrap_or(false)
}

fn load_kbm_icon_map() -> (KbmIconMap, Option<PathBuf>, Option<SystemTime>) {
    if let Some(path) = find_bindings_ini_path()
        && let Ok(text) = fs::read_to_string(&path)
    {
        let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        let map = KbmIconMap::parse_bindings_ini(&text);
        tracing::info!("intimacy: loaded native keycap icon map from {}", path.display());
        return (map, Some(path), mtime);
    }
    let fallback = if running_in_vodka() {
        KbmIconMap::vodka_default()
    } else {
        KbmIconMap::larp_default()
    };
    (fallback, None, None)
}

fn sanitize_crib_kb_binds(b: &mut Bindings, icon_map: &KbmIconMap) -> bool {
    let mut changed = false;
    for action in [Action::SpendTime, Action::SendHome] {
        let kp = b.keys[action.idx()];
        if !kp.is_none() && icon_map.chord_to_icon_pad(kp).is_none() {
            tracing::warn!(
                "intimacy: {} = '{}' has no native keycap icon in active bindings.ini; resetting to Game Prompt (None)",
                action.ini_key(),
                kp.format_ini()
            );
            b.keys[action.idx()] = KeyPair::NONE;
            changed = true;
        }
    }
    changed
}

struct State {
    bindings: Bindings,
    icon_map: KbmIconMap,
    bindings_ini_path: Option<PathBuf>,
    bindings_ini_mtime: Option<SystemTime>,
    last_check: Instant,
    last_mtime: Option<SystemTime>,
    initialized: bool,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        Mutex::new(State {
            bindings: Bindings::for_preset(Preset::Default),
            icon_map: KbmIconMap::vodka_default(),
            bindings_ini_path: None,
            bindings_ini_mtime: None,
            last_check: Instant::now(),
            last_mtime: None,
            initialized: false,
        })
    })
}

pub fn ini_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BBC_INTIMACY_KEYS_INI").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    bbc_mods::paths::settings_file("intimacy-keys.ini")
}

pub(crate) fn write_ini_atomic(path: &Path, text: &str) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    fs::write(&tmp_path, text)?;
    if fs::rename(&tmp_path, path).is_err() {
        fs::write(path, text)?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

/// Loads `intimacy-keys.ini` on startup (creating it with defaults if missing).
pub fn init() {
    let Ok(mut g) = state().lock() else { return };
    if g.initialized {
        return;
    }
    g.initialized = true;
    g.last_check = Instant::now();
    let (icon_map, b_path, b_mtime) = load_kbm_icon_map();
    g.icon_map = icon_map;
    g.bindings_ini_path = b_path;
    g.bindings_ini_mtime = b_mtime;
    let Some(path) = ini_path() else { return };
    if let Ok(text) = fs::read_to_string(&path) {
        g.bindings = Bindings::parse_ini(&text);
        let icon_map = g.icon_map;
        if sanitize_crib_kb_binds(&mut g.bindings, &icon_map) {
            save_locked(&mut g);
        } else {
            g.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        }
        tracing::info!(
            "intimacy: loaded keybinds from {} (preset={}, swap_mod={})",
            path.display(),
            g.bindings.preset.id(),
            g.bindings.controller_swap_modifiers
        );
    } else {
        // Default cleanly: auto-pick VODKA-Safe when running inside `vodka.exe` so F7/F10 don't collide!
        let initial_preset = if running_in_vodka() { Preset::VodkaSafe } else { Preset::Default };
        g.bindings = Bindings::for_preset(initial_preset);
        let text = g.bindings.to_ini();
        if write_ini_atomic(&path, &text).is_ok() {
            g.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
            tracing::info!(
                "intimacy: wrote default keybinds ({}) to {}",
                initial_preset.id(),
                path.display()
            );
        }
    }
}

/// Returns a snapshot of the active keybinds, hot-reloading `intimacy-keys.ini` & `bindings.ini` if modified on disk.
pub fn current() -> Bindings {
    let Ok(mut g) = state().lock() else {
        return Bindings::for_preset(Preset::Default);
    };
    if !g.initialized {
        drop(g);
        init();
        return state()
            .lock()
            .map(|s| s.bindings.clone())
            .unwrap_or_else(|_| Bindings::for_preset(Preset::Default));
    }
    if g.last_check.elapsed().as_millis() >= 1500 {
        g.last_check = Instant::now();
        if let Some(ref bpath) = g.bindings_ini_path.clone()
            && let Ok(mtime) = fs::metadata(bpath).and_then(|m| m.modified())
            && g.bindings_ini_mtime != Some(mtime)
            && let Ok(text) = fs::read_to_string(bpath)
        {
            g.icon_map = KbmIconMap::parse_bindings_ini(&text);
            g.bindings_ini_mtime = Some(mtime);
            tracing::info!("intimacy: hot-reloaded native keycap icon map from {}", bpath.display());
        }
        if let Some(path) = ini_path()
            && let Ok(mtime) = fs::metadata(&path).and_then(|m| m.modified())
            && g.last_mtime != Some(mtime)
            && let Ok(text) = fs::read_to_string(&path)
        {
            g.bindings = Bindings::parse_ini(&text);
            let icon_map = g.icon_map;
            if sanitize_crib_kb_binds(&mut g.bindings, &icon_map) {
                save_locked(&mut g);
            } else {
                g.last_mtime = Some(mtime);
            }
            tracing::info!(
                "intimacy: hot-reloaded keybinds from {} (preset={}, swap_mod={})",
                path.display(),
                g.bindings.preset.id(),
                g.bindings.controller_swap_modifiers
            );
        }
    }
    g.bindings.clone()
}

/// Maps a KB+M crib prompt bind (`SpendTime` / `SendHome`) to its native in-game `CUiPrompt` icon `PadBind`.
pub fn crib_kb_to_icon_pad(kp: KeyPair) -> Option<PadBind> {
    let _ = current();
    let Ok(g) = state().lock() else {
        return KbmIconMap::vodka_default().chord_to_icon_pad(kp);
    };
    g.icon_map.chord_to_icon_pad(kp)
}

fn save_locked(g: &mut State) {
    g.bindings.preset = g.bindings.detect_preset();
    if let Some(path) = ini_path() {
        let text = g.bindings.to_ini();
        if write_ini_atomic(&path, &text).is_ok() {
            g.last_mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
        }
    }
}

pub fn apply_preset(preset: Preset) {
    if preset == Preset::Custom {
        return;
    }
    let Ok(mut g) = state().lock() else { return };
    let swap = g.bindings.controller_swap_modifiers;
    let pad = g.bindings.pad;
    g.bindings = Bindings::for_preset(preset);
    g.bindings.controller_swap_modifiers = swap;
    g.bindings.pad = pad;
    save_locked(&mut g);
    tracing::info!("intimacy: keybind preset -> {}", preset.label());
}

pub fn set_action_keys(action: Action, pair: KeyPair) {
    let Ok(mut g) = state().lock() else { return };
    g.bindings.keys[action.idx()] = pair;
    save_locked(&mut g);
    tracing::info!("intimacy: keybind {} -> {}", action.ini_key(), pair.format_ini());
}

pub fn set_pad_bind(action: PadAction, bind: PadBind) {
    let Ok(mut g) = state().lock() else { return };
    g.bindings.pad[action.idx()] = bind;
    let pp = g.bindings.detect_pad_preset();
    if pp == "swapped" {
        g.bindings.controller_swap_modifiers = true;
    } else if pp == "standard" {
        g.bindings.controller_swap_modifiers = false;
    }
    save_locked(&mut g);
    tracing::info!("intimacy: controller bind {} -> {}", action.ini_key(), bind.format_ini());
}

pub fn set_controller_swap(swap: bool) {
    let Ok(mut g) = state().lock() else { return };
    g.bindings.controller_swap_modifiers = swap;
    g.bindings.pad = Bindings::pad_defaults(swap);
    save_locked(&mut g);
    tracing::info!("intimacy: controller preset -> {}", if swap { "swapped" } else { "standard" });
}

/// Curated candidate KB+M bindings for native Pause Menu > Mod Settings > Intimacy choice rows
/// (single keys, `Alt+`/`Ctrl+`/`Shift+` combos, and mouse buttons/wheel — matching Controller parity).
pub fn choice_options_for(action: Action) -> &'static [KeyPair] {
    // Crib prompt KB+M options ONLY use keys with real native in-game keycap icons in `bindings.ini`
    // (`F`, `Space`, `Shift`, `R`, `Tab`, `Q`, `Ctrl`, `C`, `LMB`, `RMB`, `V`, `E`, arrows) so
    // `CUiPrompt` renders authentic native keycaps (e.g. `(Ctrl) (E)`, `(Ctrl) (R)`) with zero fake text.
    const SPEND_TIME: &[KeyPair] = &[
        KeyPair::NONE,                            // Game Prompt (F)
        KeyPair::single(b'E' as i32),             // E
        KeyPair::single(b'F' as i32),             // F
        KeyPair::combo(VK_CONTROL, b'E' as i32),  // Ctrl+E
        KeyPair::combo(VK_CONTROL, b'F' as i32),  // Ctrl+F
        KeyPair::combo(VK_SHIFT, b'E' as i32),    // Shift+E
        KeyPair::combo(VK_SHIFT, b'F' as i32),    // Shift+F
        KeyPair::combo(b'Q' as i32, b'E' as i32), // Q+E
        KeyPair::combo(b'Q' as i32, b'F' as i32), // Q+F
        KeyPair::combo(0x09, b'E' as i32),        // Tab+E
        KeyPair::combo(0x09, b'F' as i32),        // Tab+F
        KeyPair::single(b'V' as i32),             // V
        KeyPair::single(b'C' as i32),             // C
    ];
    const SEND_HOME: &[KeyPair] = &[
        KeyPair::NONE,                            // Game Prompt (Space)
        KeyPair::combo(VK_CONTROL, b'R' as i32),  // Ctrl+R
        KeyPair::combo(VK_CONTROL, 0x20),         // Ctrl+Space
        KeyPair::combo(VK_CONTROL, b'Q' as i32),  // Ctrl+Q
        KeyPair::combo(VK_SHIFT, b'R' as i32),    // Shift+R
        KeyPair::combo(VK_SHIFT, 0x20),           // Shift+Space
        KeyPair::combo(b'Q' as i32, b'R' as i32), // Q+R
        KeyPair::combo(0x09, b'R' as i32),        // Tab+R
        KeyPair::combo(0x09, 0x20),               // Tab+Space
        KeyPair::single(b'R' as i32),             // R
        KeyPair::single(b'C' as i32),             // C
        KeyPair::single(b'V' as i32),             // V
    ];
    const QUICK_START: &[KeyPair] = &[
        KeyPair::single(0x77),                    // F8
        KeyPair::single(0x74),                    // F5
        KeyPair::combo(VK_MENU, 0x77),            // Alt+F8
        KeyPair::combo(VK_CONTROL, 0x77),         // Ctrl+F8
        KeyPair::combo(VK_MENU, b'Q' as i32),     // Alt+Q
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::single(0x7A),                    // F11
        KeyPair::single(0x2D),                    // Insert
        KeyPair::NONE,
    ];
    const END_SCENE: &[KeyPair] = &[
        KeyPair::dual(0x08, 0x79),                // Backspace, F10
        KeyPair::single(0x08),                    // Backspace
        KeyPair::combo(VK_MENU, 0x08),            // Alt+Backspace
        KeyPair::combo(VK_MENU, b'X' as i32),     // Alt+X
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::single(0x2E),                    // Delete
        KeyPair::single(0x23),                    // End
        KeyPair::single(0x79),                    // F10
        KeyPair::single(0x7A),                    // F11
    ];
    const TELEPORT: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'T' as i32),     // Alt+T
        KeyPair::combo(VK_CONTROL, b'T' as i32),  // Ctrl+T
        KeyPair::combo(VK_MENU, 0x2D),            // Alt+Insert
        KeyPair::single(0x2D),                    // Insert
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::NONE,
    ];
    const CALL_HERE: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'C' as i32),     // Alt+C
        KeyPair::combo(VK_CONTROL, b'B' as i32),  // Ctrl+B
        KeyPair::combo(VK_MENU, 0x24),            // Alt+Home
        KeyPair::single(0x24),                    // Home
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::NONE,
    ];
    const NEXT_GIRL: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'G' as i32),     // Alt+G
        KeyPair::combo(VK_CONTROL, b'G' as i32),  // Ctrl+G
        KeyPair::single(b'G' as i32),             // G
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::NONE,
    ];
    // The girls around the scene: a digit next to the "call a girl" key (1).
    const NEXT_EXTRAS: &[KeyPair] = &[
        KeyPair::single(b'2' as i32),             // 2
        KeyPair::single(b'7' as i32),             // 7
        KeyPair::combo(VK_MENU, b'2' as i32),     // Alt+2
        KeyPair::combo(VK_CONTROL, b'G' as i32),  // Ctrl+G
        KeyPair::NONE,
    ];
    // The two direct choices: the digits after the extras key (2).
    const GIRL_LUCIA: &[KeyPair] = &[
        KeyPair::single(b'3' as i32),             // 3
        KeyPair::single(b'5' as i32),             // 5
        KeyPair::combo(VK_MENU, b'3' as i32),     // Alt+3
        KeyPair::NONE,
    ];
    const GIRL_VICKI: &[KeyPair] = &[
        KeyPair::single(b'4' as i32),             // 4
        KeyPair::single(b'6' as i32),             // 6
        KeyPair::combo(VK_MENU, b'4' as i32),     // Alt+4
        KeyPair::NONE,
    ];
    const TOGGLE_SOUNDS: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'S' as i32),     // Alt+S
        KeyPair::combo(VK_CONTROL, b'S' as i32),  // Ctrl+S
        KeyPair::combo(VK_MENU, b'M' as i32),     // Alt+M
        KeyPair::single(b'M' as i32),             // M
        KeyPair::NONE,
    ];
    const SOUND_FASTER: &[KeyPair] = &[
        KeyPair::single(0xBE),                    // Period (.)
        KeyPair::single(b'M' as i32),             // M
        KeyPair::single(0x21),                    // PageUp
        KeyPair::single(0x2D),                    // Insert
        KeyPair::combo(VK_MENU, 0x21),            // Alt+PageUp
        KeyPair::NONE,
    ];
    const SOUND_SLOWER: &[KeyPair] = &[
        KeyPair::single(0xBC),                    // Comma (,)
        KeyPair::single(b'N' as i32),             // N
        KeyPair::single(0x22),                    // PageDown
        KeyPair::single(0x2E),                    // Delete
        KeyPair::combo(VK_MENU, 0x22),            // Alt+PageDown
        KeyPair::NONE,
    ];
    const TOGGLE_TALK: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'P' as i32),     // Alt+P
        KeyPair::combo(VK_CONTROL, b'P' as i32),  // Ctrl+P
        KeyPair::single(b'P' as i32),             // P
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::NONE,
    ];
    const CYCLE_VOICE: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'V' as i32),     // Alt+V
        KeyPair::combo(VK_CONTROL, b'V' as i32),  // Ctrl+V
        KeyPair::single(b'V' as i32),             // V
        KeyPair::single(b'B' as i32),             // B
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::NONE,
    ];
    const ORGASM: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'O' as i32),     // Alt+O
        KeyPair::combo(VK_CONTROL, b'O' as i32),  // Ctrl+O
        KeyPair::single(b'O' as i32),             // O
        KeyPair::single(b'G' as i32),             // G
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::single(VK_MBUTTON),              // MMB
        KeyPair::NONE,
    ];
    const OPEN_MODAL: &[KeyPair] = &[
        KeyPair::single(0x76),                    // F7
        KeyPair::single(0x74),                    // F5
        KeyPair::combo(VK_MENU, b'M' as i32),     // Alt+M
        KeyPair::combo(VK_CONTROL, b'M' as i32),  // Ctrl+M
        KeyPair::single(0x7A),                    // F11
        KeyPair::single(0x7B),                    // F12
        KeyPair::single(0x2D),                    // Insert
        KeyPair::NONE,
    ];
    const NEXT_STAGE: &[KeyPair] = &[
        KeyPair::dual(0xDD, 0x21),                // RightBracket, PageUp
        KeyPair::single(0xDD),                    // RightBracket (])
        KeyPair::single(0x21),                    // PageUp
        KeyPair::combo(VK_MENU, 0x27),            // Alt+Right
        KeyPair::single(0x27),                    // Right
        KeyPair::single(b'E' as i32),
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::single(VK_WHEEL_UP),             // WheelUp
        KeyPair::combo(VK_MENU, VK_WHEEL_UP),     // Alt+WheelUp
        KeyPair::NONE,
    ];
    const PREV_STAGE: &[KeyPair] = &[
        KeyPair::dual(0xDB, 0x22),                // LeftBracket, PageDown
        KeyPair::single(0xDB),                    // LeftBracket ([)
        KeyPair::single(0x22),                    // PageDown
        KeyPair::combo(VK_MENU, 0x25),            // Alt+Left
        KeyPair::single(0x25),                    // Left
        KeyPair::single(b'Q' as i32),
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::single(VK_WHEEL_DOWN),           // WheelDown
        KeyPair::combo(VK_MENU, VK_WHEEL_DOWN),   // Alt+WheelDown
        KeyPair::NONE,
    ];
    const NEXT_PACK: &[KeyPair] = &[
        KeyPair::single(b'0' as i32),             // 0
        KeyPair::dual(0xDC, 0x2D),                // Backslash (\), Insert
        KeyPair::single(0xDC),                    // Backslash (\)
        KeyPair::single(0x2D),                    // Insert
        KeyPair::single(0x09),                    // Tab
        KeyPair::combo(VK_MENU, b'P' as i32),     // Alt+P
        KeyPair::combo(VK_CONTROL, b'P' as i32),  // Ctrl+P
        KeyPair::single(VK_MBUTTON),              // MMB
        KeyPair::single(0x7A),                    // F11
        KeyPair::NONE,
    ];
    const PREV_PACK: &[KeyPair] = &[
        KeyPair::single(b'M' as i32),             // M
        KeyPair::single(0x2E),                    // Delete
        KeyPair::combo(VK_MENU, b'O' as i32),     // Alt+O
        KeyPair::combo(VK_CONTROL, b'O' as i32),  // Ctrl+O
        KeyPair::single(0x7B),                    // F12
        KeyPair::NONE,
    ];
    const SPEED_UP: &[KeyPair] = &[
        KeyPair::dual(0xBB, 0x6B),                // Plus, NumpadAdd
        KeyPair::single(0xBB),                    // Plus (=)
        KeyPair::single(0x6B),                    // NumpadAdd
        KeyPair::combo(VK_MENU, 0x26),            // Alt+Up
        KeyPair::single(0x26),                    // Up
        KeyPair::combo(VK_CONTROL, VK_WHEEL_UP),  // Ctrl+WheelUp
        KeyPair::single(0x21),                    // PageUp
        KeyPair::NONE,
    ];
    const SPEED_DOWN: &[KeyPair] = &[
        KeyPair::dual(0xBD, 0x6D),                // Minus, NumpadSub
        KeyPair::single(0xBD),                    // Minus (-)
        KeyPair::single(0x6D),                    // NumpadSub
        KeyPair::combo(VK_MENU, 0x28),            // Alt+Down
        KeyPair::single(0x28),                    // Down
        KeyPair::combo(VK_CONTROL, VK_WHEEL_DOWN),// Ctrl+WheelDown
        KeyPair::single(0x22),                    // PageDown
        KeyPair::NONE,
    ];
    const CYCLE_CAMERA: &[KeyPair] = &[
        KeyPair::single(0x75),                    // F6
        KeyPair::single(0x74),                    // F5
        KeyPair::single(b'C' as i32),
        KeyPair::single(b'V' as i32),
        KeyPair::combo(VK_MENU, b'C' as i32),     // Alt+C
        KeyPair::single(VK_MBUTTON),              // MMB
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::single(0x09),                    // Tab
        KeyPair::NONE,
    ];
    const CYCLE_OUTFIT: &[KeyPair] = &[
        KeyPair::single(0x78),                    // F9
        KeyPair::single(0x74),                    // F5
        KeyPair::single(b'U' as i32),
        KeyPair::combo(VK_MENU, b'U' as i32),     // Alt+U
        KeyPair::combo(VK_CONTROL, b'U' as i32),  // Ctrl+U
        KeyPair::single(VK_XBUTTON2),             // Mouse5
        KeyPair::single(0x7A),                    // F11
        KeyPair::NONE,
    ];
    const MOVE_MOD: &[KeyPair] = &[
        KeyPair::NONE,
        KeyPair::single(VK_MENU),                 // Alt
        KeyPair::single(VK_CONTROL),              // Ctrl
        KeyPair::single(VK_SHIFT),                // Shift
        KeyPair::single(VK_RBUTTON),              // RMB
        KeyPair::single(VK_MBUTTON),              // MMB
        KeyPair::single(VK_XBUTTON1),             // Mouse4
        KeyPair::single(VK_XBUTTON2),             // Mouse5
    ];
    const NUDGE_RESET: &[KeyPair] = &[
        KeyPair::single(0x65),                    // Numpad5
        KeyPair::single(0xBF),                    // Slash
        KeyPair::combo(VK_MENU, b'R' as i32),     // Alt+R
        KeyPair::combo(VK_CONTROL, b'R' as i32),  // Ctrl+R
        KeyPair::single(0x24),                    // Home
        KeyPair::single(VK_MBUTTON),              // MMB
        KeyPair::NONE,
    ];
    const ERECT_UP: &[KeyPair] = &[
        KeyPair::single(0x63),                    // Numpad3
        KeyPair::single(0xDE),                    // Quote
        KeyPair::combo(VK_MENU, 0x21),            // Alt+PageUp
        KeyPair::combo(VK_CONTROL, 0xBB),         // Ctrl+Plus
        KeyPair::NONE,
    ];
    const ERECT_DOWN: &[KeyPair] = &[
        KeyPair::single(0x61),                    // Numpad1
        KeyPair::single(0xBA),                    // Semicolon
        KeyPair::combo(VK_MENU, 0x22),            // Alt+PageDown
        KeyPair::combo(VK_CONTROL, 0xBD),         // Ctrl+Minus
        KeyPair::NONE,
    ];
    const SPEED_FINE_UP: &[KeyPair] = &[
        KeyPair::single(b'U' as i32),             // U
        KeyPair::single(0xBA),                    // Semicolon (Ü on a German keyboard)
        KeyPair::combo(VK_MENU, 0xBB),            // Alt+Plus
        KeyPair::combo(VK_CONTROL, 0xBB),         // Ctrl+Plus
        KeyPair::NONE,
    ];
    const SPEED_FINE_DOWN: &[KeyPair] = &[
        KeyPair::single(b'T' as i32),             // T
        KeyPair::single(0xDE),                    // Quote (Ä on a German keyboard)
        KeyPair::combo(VK_MENU, 0xBD),            // Alt+Minus
        KeyPair::combo(VK_CONTROL, 0xBD),         // Ctrl+Minus
        KeyPair::NONE,
    ];
    const LONG_ORGASM: &[KeyPair] = &[
        KeyPair::combo(VK_MENU, b'L' as i32),     // Alt+L
        KeyPair::combo(VK_CONTROL, b'L' as i32),  // Ctrl+L
        KeyPair::combo(VK_MENU, b'U' as i32),     // Alt+U
        KeyPair::NONE,
    ];
    const SMOKE: &[KeyPair] = &[
        KeyPair::single(b'B' as i32),             // B
        KeyPair::combo(VK_MENU, b'B' as i32),     // Alt+B
        KeyPair::combo(VK_CONTROL, b'B' as i32),  // Ctrl+B
        KeyPair::NONE,
    ];
    // A digit: every letter is taken by the mod, by VODKA's bindings or as a stand-in for a
    // pad button in one of the two layers' default layouts.
    const CALL_GIRL: &[KeyPair] = &[
        KeyPair::single(b'1' as i32),             // 1
        KeyPair::single(b'8' as i32),             // 8
        KeyPair::single(b'9' as i32),             // 9
        KeyPair::combo(VK_MENU, b'1' as i32),     // Alt+1
        KeyPair::NONE,
    ];
    const CLOTHES_TOGGLE: &[KeyPair] = &[
        KeyPair::single(b'7' as i32),             // 7
        KeyPair::combo(VK_MENU, b'7' as i32),     // Alt+7
        KeyPair::combo(VK_CONTROL, b'7' as i32),  // Ctrl+7
        KeyPair::NONE,
    ];

    const FLASHLIGHT: &[KeyPair] = &[
        KeyPair::single(b'8' as i32),             // 8
        KeyPair::combo(VK_MENU, b'8' as i32),     // Alt+8
        KeyPair::combo(VK_CONTROL, b'8' as i32),  // Ctrl+8
        KeyPair::NONE,
    ];

    const FLASHLIGHT_WARMTH: &[KeyPair] = &[
        KeyPair::single(b'9' as i32),             // 9
        KeyPair::combo(VK_MENU, b'9' as i32),     // Alt+9
        KeyPair::combo(VK_CONTROL, b'9' as i32),  // Ctrl+9
        KeyPair::NONE,
    ];

    const CLOTHES_TOP: &[KeyPair] = &[
        KeyPair::single(b'5' as i32),             // 5
        KeyPair::combo(VK_MENU, b'5' as i32),     // Alt+5
        KeyPair::combo(VK_CONTROL, b'5' as i32),  // Ctrl+5
        KeyPair::NONE,
    ];

    const CLOTHES_BOTTOM: &[KeyPair] = &[
        KeyPair::single(b'6' as i32),             // 6
        KeyPair::combo(VK_MENU, b'6' as i32),     // Alt+6
        KeyPair::combo(VK_CONTROL, b'6' as i32),  // Ctrl+6
        KeyPair::NONE,
    ];

    const CLOTHES_SHOES: &[KeyPair] = &[
        KeyPair::single(b'Y' as i32),             // Y
        KeyPair::combo(VK_MENU, b'Y' as i32),     // Alt+Y
        KeyPair::combo(VK_CONTROL, b'Y' as i32),  // Ctrl+Y
        KeyPair::NONE,
    ];

    const CLOTHES_TATTOOS: &[KeyPair] = &[
        KeyPair::single(b'Z' as i32),             // Z
        KeyPair::combo(VK_MENU, b'Z' as i32),     // Alt+Z
        KeyPair::combo(VK_CONTROL, b'Z' as i32),  // Ctrl+Z
        KeyPair::NONE,
    ];

    const CLOTHES_DELETE: &[KeyPair] = &[
        KeyPair::single(0x2E),                    // Delete
        KeyPair::combo(VK_MENU, 0x2E),            // Alt+Delete
        KeyPair::combo(VK_CONTROL, 0x2E),         // Ctrl+Delete
        KeyPair::single(0x7A),                    // F11
        KeyPair::NONE,
    ];
    const NONE_ONLY: &[KeyPair] = &[KeyPair::NONE];

    match action {
        Action::SpendTime => SPEND_TIME,
        Action::SendHome => SEND_HOME,
        Action::QuickStart => QUICK_START,
        Action::EndScene => END_SCENE,
        Action::OpenModal => OPEN_MODAL,
        Action::NextStage => NEXT_STAGE,
        Action::PrevStage => PREV_STAGE,
        Action::NextPack => NEXT_PACK,
        Action::PrevPack => PREV_PACK,
        Action::SpeedUp => SPEED_UP,
        Action::SpeedDown => SPEED_DOWN,
        Action::CycleCamera => CYCLE_CAMERA,
        Action::CycleOutfit => CYCLE_OUTFIT,
        Action::MoveMod => MOVE_MOD,
        Action::NudgeReset => NUDGE_RESET,
        Action::ErectUp => ERECT_UP,
        Action::ErectDown => ERECT_DOWN,
        Action::TeleportToPartner => TELEPORT,
        Action::Orgasm => ORGASM,
        Action::CycleVoice => CYCLE_VOICE,
        Action::ToggleTalk => TOGGLE_TALK,
        Action::CallHere => CALL_HERE,
        Action::NextGirl => NEXT_GIRL,
        Action::NextExtras => NEXT_EXTRAS,
        Action::GirlLucia => GIRL_LUCIA,
        Action::GirlVicki => GIRL_VICKI,
        Action::ToggleSounds => TOGGLE_SOUNDS,
        Action::SoundFaster => SOUND_FASTER,
        Action::SoundSlower => SOUND_SLOWER,
        Action::SpeedFineUp => SPEED_FINE_UP,
        Action::SpeedFineDown => SPEED_FINE_DOWN,
        Action::LongOrgasm => LONG_ORGASM,
        Action::Smoke => SMOKE,
        Action::CallGirl => CALL_GIRL,
        Action::ClothesToggle => CLOTHES_TOGGLE,
        Action::Flashlight => FLASHLIGHT,
        Action::FlashlightWarmth => FLASHLIGHT_WARMTH,
        Action::ClothesTop => CLOTHES_TOP,
        Action::ClothesBottom => CLOTHES_BOTTOM,
        Action::ClothesShoes => CLOTHES_SHOES,
        Action::ClothesTattoos => CLOTHES_TATTOOS,
        Action::ClothesDelete => CLOTHES_DELETE,
        _ => NONE_ONLY,
    }
}

pub fn choice_values(action: Action) -> Vec<String> {
    let opts = choice_options_for(action);
    let cur = current().get(action);
    let is_prompt_action = matches!(action, Action::SpendTime | Action::SendHome);
    let fmt = |kp: KeyPair| {
        if is_prompt_action && kp == KeyPair::NONE {
            "Game Prompt (Default)".to_owned()
        } else {
            kp.format_ini()
        }
    };
    let mut vals: Vec<String> = opts.iter().map(|&kp| fmt(kp)).collect();
    if !opts.contains(&cur) {
        vals.push(format!("Custom ({})", cur.format_ini()));
    }
    vals
}

pub fn choice_get(action: Action) -> usize {
    let opts = choice_options_for(action);
    let cur = current().get(action);
    opts.iter().position(|&kp| kp == cur).unwrap_or(opts.len())
}

pub fn choice_set(action: Action, idx: usize) {
    let opts = choice_options_for(action);
    if let Some(&kp) = opts.get(idx) {
        set_action_keys(action, kp);
    }
}

/// Curated candidate controller bindings for Pause Menu > Mod Settings > Intimacy choice rows.
pub fn pad_choice_options_for(action: PadAction) -> &'static [PadBind] {
    use gamepad::*;
    const SPEND_TIME: &[PadBind] = &[
        PadBind::NONE,
        PadBind::single(BTN_Y),
        PadBind::combo(BTN_LB, BTN_Y),
        PadBind::combo(BTN_RB, BTN_Y),
        PadBind::combo(BTN_LT, BTN_Y),
        PadBind::combo(BTN_RT, BTN_Y),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::combo(BTN_LTHUMB, BTN_Y),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::single(BTN_RTHUMB),
    ];
    const SEND_HOME: &[PadBind] = &[
        PadBind::NONE,
        PadBind::single(BTN_X),
        PadBind::single(BTN_Y),
        PadBind::combo(BTN_LB, BTN_X),
        PadBind::combo(BTN_RB, BTN_X),
        PadBind::combo(BTN_LT, BTN_X),
        PadBind::combo(BTN_RT, BTN_X),
        PadBind::combo(BTN_LTHUMB, BTN_X),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_B),
    ];
    const OPEN_MODAL: &[PadBind] = &[
        PadBind::NONE,
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::combo(BTN_LT, BTN_A),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::combo(BTN_RB, BTN_LTHUMB),
    ];
    const TELEPORT: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_DOWN),
        PadBind::combo(BTN_LT, BTN_DPAD_DOWN),
        PadBind::combo(BTN_RB, BTN_DPAD_DOWN),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::NONE,
    ];
    const ORGASM: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_LB, BTN_DPAD_UP),
        PadBind::combo(BTN_RB, BTN_DPAD_UP),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const CALL_HERE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_RIGHT),
        PadBind::combo(BTN_LT, BTN_DPAD_RIGHT),
        PadBind::combo(BTN_LB, BTN_DPAD_LEFT),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::NONE,
    ];
    const NEXT_GIRL: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_RIGHT),
        PadBind::combo(BTN_LB, BTN_DPAD_LEFT),
        PadBind::combo(BTN_RB, BTN_DPAD_RIGHT),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const NEXT_EXTRAS: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_LEFT),
        PadBind::combo(BTN_RB, BTN_DPAD_LEFT),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const TOGGLE_TALK: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const CYCLE_VOICE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const QUICK_START: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_UP),
        PadBind::combo(BTN_RB, BTN_DPAD_UP),
        PadBind::combo(BTN_LT, BTN_DPAD_UP),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_RB, BTN_RTHUMB),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::NONE,
    ];
    const END_SCENE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_B),
        PadBind::combo(BTN_RB, BTN_B),
        PadBind::combo(BTN_LT, BTN_B),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::single(BTN_B),
    ];
    const CYCLE_CAMERA: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_RB),
        PadBind::combo(BTN_RB, BTN_LB),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_RB, BTN_RTHUMB),
        PadBind::single(BTN_RTHUMB),
        PadBind::NONE,
    ];
    const CYCLE_OUTFIT: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_Y),
        PadBind::combo(BTN_RB, BTN_Y),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::NONE,
    ];
    const NEXT_PACK: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_X),
        PadBind::combo(BTN_RB, BTN_X),
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::combo(BTN_RB, BTN_LTHUMB),
        PadBind::NONE,
    ];
    const PREV_PACK: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::combo(BTN_LB, BTN_BACK),
        PadBind::combo(BTN_RB, BTN_BACK),
        PadBind::NONE,
    ];
    const MOVE_MOD: &[PadBind] = &[
        PadBind::single(BTN_RB),
        PadBind::single(BTN_LB),
        PadBind::single(BTN_LT),
        PadBind::single(BTN_RT),
        PadBind::NONE,
    ];
    const NEXT_STAGE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_RIGHT),
        PadBind::combo(BTN_RB, BTN_DPAD_RIGHT),
        PadBind::single(BTN_DPAD_RIGHT),
        PadBind::combo(BTN_LB, BTN_A),
        PadBind::combo(BTN_RB, BTN_A),
        PadBind::NONE,
    ];
    const PREV_STAGE: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_LEFT),
        PadBind::combo(BTN_RB, BTN_DPAD_LEFT),
        PadBind::single(BTN_DPAD_LEFT),
        PadBind::combo(BTN_LB, BTN_X),
        PadBind::combo(BTN_RB, BTN_X),
        PadBind::NONE,
    ];
    const SPEED_UP: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_UP),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_RB, BTN_DPAD_UP),
        PadBind::single(BTN_DPAD_UP),
        PadBind::combo(BTN_LB, BTN_RT),
        PadBind::combo(BTN_RB, BTN_RT),
        PadBind::NONE,
    ];
    const SPEED_DOWN: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_DPAD_DOWN),
        PadBind::combo(BTN_RB, BTN_DPAD_DOWN),
        PadBind::single(BTN_DPAD_DOWN),
        PadBind::combo(BTN_LB, BTN_LT),
        PadBind::combo(BTN_RB, BTN_LT),
        PadBind::NONE,
    ];
    const LONG_ORGASM: &[PadBind] = &[
        PadBind::combo(BTN_LB, BTN_LTHUMB),
        PadBind::combo(BTN_LB, BTN_RTHUMB),
        PadBind::combo(BTN_RB, BTN_RTHUMB),
        PadBind::NONE,
    ];
    const CLOTHES_TOP: &[PadBind] = &[PadBind::combo(BTN_RB, BTN_Y), PadBind::combo(BTN_LB, BTN_Y), PadBind::NONE];
    const CLOTHES_BOTTOM: &[PadBind] = &[PadBind::combo(BTN_RB, BTN_A), PadBind::combo(BTN_LB, BTN_A), PadBind::NONE];
    const CLOTHES_SHOES: &[PadBind] = &[PadBind::combo(BTN_RB, BTN_X), PadBind::combo(BTN_LB, BTN_X), PadBind::NONE];
    const CLOTHES_TATTOOS: &[PadBind] = &[PadBind::combo(BTN_RB, BTN_B), PadBind::combo(BTN_LB, BTN_B), PadBind::NONE];
    const CLOTHES_DELETE: &[PadBind] = &[PadBind::combo(BTN_RB, BTN_LT), PadBind::combo(BTN_LB, BTN_RT), PadBind::NONE];
    const NONE_ONLY: &[PadBind] = &[PadBind::NONE];

    match action {
        PadAction::SpendTime => SPEND_TIME,
        PadAction::SendHome => SEND_HOME,
        PadAction::PairToggle => {
            const OPTIONS: &[PadBind] = &[PadBind::single(BTN_X), PadBind::single(BTN_Y),
                PadBind::combo(BTN_RB, BTN_BACK), PadBind::combo(BTN_LB, BTN_BACK), PadBind::NONE];
            OPTIONS
        },
        PadAction::PairEdit => {
            const OPTIONS: &[PadBind] = &[PadBind::combo(BTN_RB, BTN_RTHUMB), PadBind::combo(BTN_LB, BTN_RTHUMB),
                PadBind::combo(BTN_RB, BTN_A), PadBind::combo(BTN_LB, BTN_A), PadBind::NONE];
            OPTIONS
        },
        PadAction::OpenModal => OPEN_MODAL,
        PadAction::QuickStart => QUICK_START,
        PadAction::EndScene => END_SCENE,
        PadAction::NextStage => NEXT_STAGE,
        PadAction::PrevStage => PREV_STAGE,
        PadAction::SpeedUp => SPEED_UP,
        PadAction::SpeedDown => SPEED_DOWN,
        PadAction::CycleCamera => CYCLE_CAMERA,
        PadAction::CycleOutfit => CYCLE_OUTFIT,
        PadAction::NextPack => NEXT_PACK,
        PadAction::PrevPack => PREV_PACK,
        PadAction::MoveMod => MOVE_MOD,
        PadAction::TeleportToPartner => TELEPORT,
        PadAction::Orgasm => ORGASM,
        PadAction::CycleVoice => CYCLE_VOICE,
        PadAction::ToggleTalk => TOGGLE_TALK,
        PadAction::CallHere => CALL_HERE,
        PadAction::NextGirl => NEXT_GIRL,
        PadAction::NextExtras => NEXT_EXTRAS,
        PadAction::LongOrgasm => LONG_ORGASM,
        PadAction::ClothesTop => CLOTHES_TOP,
        PadAction::ClothesBottom => CLOTHES_BOTTOM,
        PadAction::ClothesShoes => CLOTHES_SHOES,
        PadAction::ClothesTattoos => CLOTHES_TATTOOS,
        PadAction::ClothesDelete => CLOTHES_DELETE,
        _ => NONE_ONLY,
    }
}

pub fn pad_choice_values(action: PadAction) -> Vec<String> {
    let opts = pad_choice_options_for(action);
    let cur = current().get_pad(action);
    let is_prompt_action = matches!(action, PadAction::SpendTime | PadAction::SendHome);
    let fmt = |pb: PadBind| {
        if is_prompt_action && pb == PadBind::NONE {
            "Game Prompt (Default)".to_owned()
        } else {
            pb.format_display()
        }
    };
    let mut vals: Vec<String> = opts.iter().map(|&pb| fmt(pb)).collect();
    if !opts.contains(&cur) {
        vals.push(format!("Custom ({})", cur.format_display()));
    }
    vals
}

pub fn pad_choice_get(action: PadAction) -> usize {
    let opts = pad_choice_options_for(action);
    let cur = current().get_pad(action);
    opts.iter().position(|&pb| pb == cur).unwrap_or(opts.len())
}

pub fn pad_choice_set(action: PadAction, idx: usize) {
    let opts = pad_choice_options_for(action);
    if let Some(&pb) = opts.get(idx) {
        set_pad_bind(action, pb);
    }
}

// ---------------------------------------------------------------------------------------------
// XInput Controller Button <-> Human Name Conversion

const NAMED_PAD_BTNS: &[(&str, u32)] = &[
    ("None", 0),
    ("A", gamepad::BTN_A),
    ("B", gamepad::BTN_B),
    ("X", gamepad::BTN_X),
    ("Y", gamepad::BTN_Y),
    ("LB", gamepad::BTN_LB),
    ("RB", gamepad::BTN_RB),
    ("LT", gamepad::BTN_LT),
    ("RT", gamepad::BTN_RT),
    ("L3", gamepad::BTN_LTHUMB),
    ("R3", gamepad::BTN_RTHUMB),
    ("DpadUp", gamepad::BTN_DPAD_UP),
    ("DpadDown", gamepad::BTN_DPAD_DOWN),
    ("DpadLeft", gamepad::BTN_DPAD_LEFT),
    ("DpadRight", gamepad::BTN_DPAD_RIGHT),
    ("Start", gamepad::BTN_START),
    ("Back", gamepad::BTN_BACK),
];

pub fn pad_btn_to_name(mask: u32) -> &'static str {
    for &(name, code) in NAMED_PAD_BTNS {
        if code == mask {
            return name;
        }
    }
    "None"
}

pub fn pad_btn_to_display_name(mask: u32) -> &'static str {
    match mask {
        0 => "None",
        gamepad::BTN_A => "Cross/A",
        gamepad::BTN_B => "Circle/B",
        gamepad::BTN_X => "Square/X",
        gamepad::BTN_Y => "Triangle/Y",
        gamepad::BTN_LB => "L1/LB",
        gamepad::BTN_RB => "R1/RB",
        gamepad::BTN_LT => "L2/LT",
        gamepad::BTN_RT => "R2/RT",
        gamepad::BTN_START => "Options/Start",
        gamepad::BTN_BACK => "Create/Back",
        _ => pad_btn_to_name(mask),
    }
}

pub fn name_to_pad_btn(name: &str) -> Option<u32> {
    let t = name.trim();
    if t.is_empty() {
        return None;
    }
    for &(n, code) in NAMED_PAD_BTNS {
        if n.eq_ignore_ascii_case(t) {
            return Some(code);
        }
    }
    match t.to_ascii_lowercase().as_str() {
        "cross" => Some(gamepad::BTN_A),
        "circle" => Some(gamepad::BTN_B),
        "square" => Some(gamepad::BTN_X),
        "triangle" => Some(gamepad::BTN_Y),
        "l1" | "leftbumper" | "leftshoulder" => Some(gamepad::BTN_LB),
        "r1" | "rightbumper" | "rightshoulder" => Some(gamepad::BTN_RB),
        "l2" | "lefttrigger" => Some(gamepad::BTN_LT),
        "r2" | "righttrigger" => Some(gamepad::BTN_RT),
        "ls" | "lthumb" | "leftstick" => Some(gamepad::BTN_LTHUMB),
        "rs" | "rthumb" | "rightstick" => Some(gamepad::BTN_RTHUMB),
        "up" | "dpad_up" => Some(gamepad::BTN_DPAD_UP),
        "down" | "dpad_down" => Some(gamepad::BTN_DPAD_DOWN),
        "left" | "dpad_left" => Some(gamepad::BTN_DPAD_LEFT),
        "right" | "dpad_right" => Some(gamepad::BTN_DPAD_RIGHT),
        "options" | "menu" => Some(gamepad::BTN_START),
        "view" | "select" | "share" | "touchpad" => Some(gamepad::BTN_BACK),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Win32 Virtual-Key <-> Human Name Conversion

const NAMED_VKS: &[(&str, i32)] = &[
    ("None", 0),
    ("LMB", VK_LBUTTON),
    ("RMB", VK_RBUTTON),
    ("MMB", VK_MBUTTON),
    ("Mouse4", VK_XBUTTON1),
    ("Mouse5", VK_XBUTTON2),
    ("WheelUp", VK_WHEEL_UP),
    ("WheelDown", VK_WHEEL_DOWN),
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Shift", VK_SHIFT),
    ("Ctrl", VK_CONTROL),
    ("Alt", VK_MENU),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Digit0", 0x30), // (a lone "0" means "no key" in the key file)
    ("Numpad0", 0x60),
    ("Numpad1", 0x61),
    ("Numpad2", 0x62),
    ("Numpad3", 0x63),
    ("Numpad4", 0x64),
    ("Numpad5", 0x65),
    ("Numpad6", 0x66),
    ("Numpad7", 0x67),
    ("Numpad8", 0x68),
    ("Numpad9", 0x69),
    ("NumpadMul", 0x6A),
    ("NumpadAdd", 0x6B),
    ("NumpadSub", 0x6D),
    ("NumpadDec", 0x6E),
    ("NumpadDiv", 0x6F),
    ("F1", 0x70),
    ("F2", 0x71),
    ("F3", 0x72),
    ("F4", 0x73),
    ("F5", 0x74),
    ("F6", 0x75),
    ("F7", 0x76),
    ("F8", 0x77),
    ("F9", 0x78),
    ("F10", 0x79),
    ("F11", 0x7A),
    ("F12", 0x7B),
    ("Semicolon", 0xBA),
    ("Plus", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
    ("Slash", 0xBF),
    ("Tilde", 0xC0),
    ("LeftBracket", 0xDB),
    ("Backslash", 0xDC),
    ("RightBracket", 0xDD),
    ("Quote", 0xDE),
];

pub fn vk_to_name(vk: i32) -> String {
    for &(name, code) in NAMED_VKS {
        if code == vk {
            return name.to_owned();
        }
    }
    if (b'A' as i32..=b'Z' as i32).contains(&vk) || (b'0' as i32..=b'9' as i32).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    format!("0x{vk:02X}")
}

pub fn name_to_vk(name: &str) -> Option<i32> {
    let t = name.trim();
    if t.is_empty() {
        return None;
    }
    for &(n, code) in NAMED_VKS {
        if n.eq_ignore_ascii_case(t) {
            return Some(code);
        }
    }
    // Common friendly aliases
    let low = t.to_ascii_lowercase();
    match low.as_str() {
        "mouse1" | "leftclick" | "lclick" | "mouseleft" => return Some(VK_LBUTTON),
        "mouse2" | "rightclick" | "rclick" | "mouseright" => return Some(VK_RBUTTON),
        "mouse3" | "middleclick" | "mclick" | "mousemiddle" => return Some(VK_MBUTTON),
        "xbutton1" | "mouseback" | "mb4" | "m4" => return Some(VK_XBUTTON1),
        "xbutton2" | "mouseforward" | "mb5" | "m5" => return Some(VK_XBUTTON2),
        "scrollup" | "mwheelup" | "mousewheelup" => return Some(VK_WHEEL_UP),
        "scrolldown" | "mwheeldown" | "mousewheeldown" => return Some(VK_WHEEL_DOWN),
        "control" | "lctrl" | "rctrl" | "ctrl" => return Some(VK_CONTROL),
        "menu" | "lalt" | "ralt" | "alt" => return Some(VK_MENU),
        "lshift" | "rshift" | "shift" => return Some(VK_SHIFT),
        "esc" | "escape" => return Some(0x1B),
        "bksp" | "back" => return Some(0x08),
        "pgup" => return Some(0x21),
        "pgdn" | "pgdown" => return Some(0x22),
        "ins" => return Some(0x2D),
        "del" => return Some(0x2E),
        "arrowleft" => return Some(0x25),
        "arrowup" => return Some(0x26),
        "arrowright" => return Some(0x27),
        "arrowdown" => return Some(0x28),
        "[" | "bracketleft" => return Some(0xDB),
        "]" | "bracketright" => return Some(0xDD),
        "=" | "+" | "equal" => return Some(0xBB),
        "-" | "dash" => return Some(0xBD),
        ";" => return Some(0xBA),
        "'" => return Some(0xDE),
        "," => return Some(0xBC),
        "." => return Some(0xBE),
        "/" => return Some(0xBF),
        "\\" => return Some(0xDC),
        "`" | "~" | "backquote" => return Some(0xC0),
        "numpad*" | "multiply" => return Some(0x6A),
        "numpad/" | "divide" => return Some(0x6F),
        "numpad+" | "add" => return Some(0x6B),
        "numpad-" | "subtract" => return Some(0x6D),
        _ => {}
    }
    if t.len() == 1 {
        let ch = t.as_bytes()[0].to_ascii_uppercase();
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(ch as i32);
        }
    }
    if let Some(hex) = low.strip_prefix("0x")
        && let Ok(v) = i32::from_str_radix(hex, 16)
        && (0..=0xFE).contains(&v)
    {
        return Some(v);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip_through_ini_and_detect_custom() {
        for p in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            let b = Bindings::for_preset(p);
            assert_eq!(b.detect_preset(), p);
            let ini = b.to_ini();
            let parsed = Bindings::parse_ini(&ini);
            assert_eq!(parsed, b, "preset {p:?} failed roundtrip");
        }

        // TKL preset has zero Numpad keys.
        let tkl = Bindings::for_preset(Preset::Tkl);
        for &a in Action::ALL {
            let kp = tkl.get(a);
            assert!(!(0x60..=0x6F).contains(&kp.0.key), "TKL {a:?} used numpad {}", kp.0.key);
            assert!(!(0x60..=0x6F).contains(&kp.1.key), "TKL {a:?} used numpad {}", kp.1.key);
        }

        // VODKA-Safe preset never binds F7 (0x76) or F10 (0x79).
        let vs = Bindings::for_preset(Preset::VodkaSafe);
        for &a in Action::ALL {
            let kp = vs.get(a);
            assert!(kp.0.key != 0x76 && kp.1.key != 0x76, "VODKA-Safe bound F7 on {a:?}");
            assert!(kp.0.key != 0x79 && kp.1.key != 0x79, "VODKA-Safe bound F10 on {a:?}");
        }

        // Custom override switches detected preset to Custom (including KB+M combos & mouse buttons).
        let mut custom = Bindings::for_preset(Preset::Default);
        custom.keys[Action::QuickStart.idx()] = KeyPair::single(0x7A); // F11
        custom.keys[Action::SpendTime.idx()] = KeyPair::combo(VK_MENU, b'E' as i32); // Alt+E
        custom.keys[Action::SendHome.idx()] = KeyPair::single(VK_XBUTTON2); // Mouse5
        custom.keys[Action::NextStage.idx()] = KeyPair::combo(VK_CONTROL, VK_WHEEL_UP); // Ctrl+WheelUp
        custom.keys[Action::MoveMod.idx()] = KeyPair::single(VK_RBUTTON); // RMB
        custom.pad[PadAction::EndScene.idx()] = PadBind::combo(gamepad::BTN_RB, gamepad::BTN_BACK);
        custom.pad[PadAction::SpendTime.idx()] = PadBind::combo(gamepad::BTN_LB, gamepad::BTN_Y);
        let parsed = Bindings::parse_ini(&custom.to_ini());
        assert_eq!(parsed.preset, Preset::Custom);
        assert_eq!(parsed.detect_pad_preset(), "custom");
        assert_eq!(parsed.get(Action::QuickStart), KeyPair::single(0x7A));
        assert_eq!(parsed.get(Action::SpendTime), KeyPair::combo(VK_MENU, b'E' as i32));
        assert_eq!(parsed.get(Action::SendHome), KeyPair::single(VK_XBUTTON2));
        assert_eq!(parsed.get(Action::NextStage), KeyPair::combo(VK_CONTROL, VK_WHEEL_UP));
        assert_eq!(parsed.get(Action::MoveMod), KeyPair::single(VK_RBUTTON));
        assert_eq!(parsed.get_pad(PadAction::EndScene), PadBind::combo(gamepad::BTN_RB, gamepad::BTN_BACK));
        assert_eq!(parsed.get_pad(PadAction::SpendTime), PadBind::combo(gamepad::BTN_LB, gamepad::BTN_Y));
        // PlayStation aliases parse cleanly too.
        assert_eq!(PadBind::parse_ini("L1+Triangle"), Some(PadBind::combo(gamepad::BTN_LB, gamepad::BTN_Y)));
        assert_eq!(PadBind::parse_ini("R2+Circle"), Some(PadBind::combo(gamepad::BTN_RT, gamepad::BTN_B)));
    }

    #[test]
    fn orgasm_on_lb_r3_speed_up_on_lb_dpad_up_and_the_scene_sound_keys() {
        let d = Bindings::parse_ini("");
        assert_eq!(d.get_pad(PadAction::Orgasm).format_ini(), "LB+R3");
        assert_eq!(d.get_pad(PadAction::SpeedUp).format_ini(), "LB+DpadUp");
        assert_eq!(d.get_pad(PadAction::SpeedDown).format_ini(), "LB+DpadDown");
        assert_eq!(d.get(Action::ToggleSounds).format_ini(), "Alt+S");
        assert_eq!(d.get(Action::SoundFaster).format_ini(), "Period");
        assert_eq!(d.get(Action::SoundSlower).format_ini(), "Comma");
        // One plain key each, and in every preset no key of them is used by another scene action.
        let scene_all = [
            Action::EndScene,
            Action::NextStage,
            Action::PrevStage,
            Action::NextPack,
            Action::SpeedUp,
            Action::SpeedDown,
            Action::CycleCamera,
            Action::CycleOutfit,
            Action::CamYawLeft,
            Action::CamYawRight,
            Action::CamPitchUp,
            Action::CamPitchDown,
            Action::CamZoomIn,
            Action::CamZoomOut,
            Action::ErectUp,
            Action::ErectDown,
            Action::NudgeTarget,
            Action::NudgeLeft,
            Action::NudgeRight,
            Action::NudgeForward,
            Action::NudgeBack,
            Action::NudgeDown,
            Action::NudgeUp,
            Action::NudgeRotLeft,
            Action::NudgeRotRight,
            Action::NudgeReset,
            Action::Orgasm,
            Action::CycleVoice,
            Action::ToggleTalk,
            Action::NextGirl,
            Action::NextExtras,
            Action::GirlLucia,
            Action::GirlVicki,
            Action::ToggleSounds,
            Action::OpenModal,
            Action::QuickStart,
        ];
        let plain_keys = |kp: KeyPair| -> Vec<i32> {
            [kp.0, kp.1].into_iter().filter(|c| !c.is_none() && c.modifier == 0).map(|c| c.key).collect()
        };
        for preset in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            let b = Bindings::for_preset(preset);
            for a in [Action::SoundFaster, Action::SoundSlower] {
                let kp = b.get(a);
                assert!(kp.1.is_none() && kp.0.modifier == 0 && kp.0.key != 0, "{preset:?} {}: one plain key", a.ini_key());
                for other in scene_all {
                    for k in plain_keys(b.get(other)) {
                        assert_ne!(k, kp.0.key, "{preset:?}: {} shares its key with {}", a.ini_key(), other.ini_key());
                    }
                }
            }
            assert_ne!(b.get(Action::SoundFaster), b.get(Action::SoundSlower));
        }
        let tkl = Bindings::for_preset(Preset::Tkl);
        assert_eq!((tkl.get(Action::SoundFaster).format_ini().as_str(), tkl.get(Action::SoundSlower).format_ini().as_str()), ("M", "N"));
        // Fine speed steps: U / T in every preset, plain letters for controller macros. Neither
        // is a keyboard stand-in for a pad button. Long orgasm: Alt+L, LB+L3.
        assert_eq!((d.get(Action::SpeedFineUp).format_ini().as_str(), d.get(Action::SpeedFineDown).format_ini().as_str()), ("U", "T"));
        assert_eq!((tkl.get(Action::SpeedFineUp).format_ini().as_str(), tkl.get(Action::SpeedFineDown).format_ini().as_str()), ("U", "T"));
        for stand_in in [KbmIconMap::vodka_default(), KbmIconMap::larp_default()] {
            assert!(stand_in.slots.iter().all(|(_, key)| *key != b'U' as i32 && *key != b'T' as i32));
        }
        assert_eq!(d.get(Action::LongOrgasm).format_ini(), "Alt+L");
        assert_eq!(d.get_pad(PadAction::LongOrgasm).format_ini(), "LB+L3");
        assert_ne!(d.get_pad(PadAction::LongOrgasm), d.get_pad(PadAction::Orgasm));
        // "420": the joint is on B in every preset, a plain letter no other bind and no pad
        // stand-in uses.
        assert_eq!(d.get(Action::Smoke).format_ini(), "B");
        assert_eq!(tkl.get(Action::Smoke).format_ini(), "B");
        for stand_in in [KbmIconMap::vodka_default(), KbmIconMap::larp_default()] {
            assert!(stand_in.slots.iter().all(|(_, key)| *key != b'B' as i32));
        }
        assert_eq!(Action::from_ini_key("smoke_joint"), Some(Action::Smoke));
        // One more extra girl: 1 in every preset, a plain digit no other bind and no pad
        // stand-in uses.
        assert_eq!(d.get(Action::CallGirl).format_ini(), "1");
        assert_eq!(tkl.get(Action::CallGirl).format_ini(), "1");
        for stand_in in [KbmIconMap::vodka_default(), KbmIconMap::larp_default()] {
            assert!(stand_in.slots.iter().all(|(_, key)| *key != b'1' as i32));
        }
        // The key file names it "1", and reads it back (a lone "0" would mean "no key").
        assert_eq!(Bindings::parse_ini("call_girl = 1\r\n").get(Action::CallGirl).format_ini(), "1");
        assert_eq!(Bindings::parse_ini("call_girl = Alt+1\r\n").get(Action::CallGirl).format_ini(), "Alt+1");
        assert_eq!(Action::from_ini_key("call_girl"), Some(Action::CallGirl));
        for preset in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            let b = Bindings::for_preset(preset);
            for a in [
                Action::SpeedFineUp,
                Action::SpeedFineDown,
                Action::LongOrgasm,
                Action::Smoke,
                Action::CallGirl,
                Action::ClothesToggle,
                Action::Flashlight,
                Action::FlashlightWarmth,
                Action::ClothesTop,
                Action::ClothesBottom,
                Action::ClothesShoes,
                Action::ClothesTattoos,
            ] {
                assert!(!b.get(a).is_none(), "{preset:?}: {} is bound", a.ini_key());
                for other in Action::ALL.iter().filter(|o| **o != a) {
                    assert_ne!(b.get(*other), b.get(a), "{preset:?}: {} shares its key with {}", a.ini_key(), other.ini_key());
                }
            }
        }
        // A settings file written before these binds existed gets their defaults.
        let before = Bindings::parse_ini("preset = custom\r\nspeed_up = Plus, NumpadAdd\r\nerect_down = Down\r\npad_orgasm = LB+R3\r\n");
        assert_eq!(before.get(Action::SpeedFineUp).format_ini(), "U");
        assert_eq!(before.get(Action::Smoke).format_ini(), "B");
        assert_eq!(before.get(Action::CallGirl).format_ini(), "1");
        // VISF+ 2.4.0: her clothes on / off on 7, a plain digit, read and written. (The skin tan
        // key of 2.4.0 is gone again; its line in an old key file is simply not read.)
        assert_eq!(before.get(Action::ClothesToggle).format_ini(), "7");
        let old = Bindings::parse_ini("clothes_toggle = Alt+7\r\nskin_tan = 9\r\n");
        assert_eq!(old.get(Action::ClothesToggle).format_ini(), "Alt+7");
        assert_eq!(Action::from_ini_key("skin_tan"), None);
        assert_eq!(Action::from_ini_key("clothes_toggle"), Some(Action::ClothesToggle));
        assert_eq!(choice_values(Action::ClothesToggle).len(), 4);
        // VISF+ 3.0.4: the flashlight on 8, its colour on 9 (also in a key file written before).
        assert_eq!(before.get(Action::Flashlight).format_ini(), "8");
        assert_eq!(before.get(Action::FlashlightWarmth).format_ini(), "9");
        assert_eq!(Action::from_ini_key("flashlight"), Some(Action::Flashlight));
        assert_eq!(Action::from_ini_key("flashlight_warmth"), Some(Action::FlashlightWarmth));
        assert_eq!(Bindings::parse_ini("flashlight = Alt+8\r\n").get(Action::Flashlight).format_ini(), "Alt+8");
        // VISF+ 3.1.0: her top, bottom, shoes, tattoos: 5, 6, Y, Z and RB with the face buttons
        // (also in a key file written before); no key VODKA uses for a pad button.
        for (a, key, pa, pad) in [
            (Action::ClothesTop, "5", PadAction::ClothesTop, "RB+Y"),
            (Action::ClothesBottom, "6", PadAction::ClothesBottom, "RB+A"),
            (Action::ClothesShoes, "Y", PadAction::ClothesShoes, "RB+X"),
            (Action::ClothesTattoos, "Z", PadAction::ClothesTattoos, "RB+B"),
        ] {
            assert_eq!((before.get(a).format_ini().as_str(), before.get_pad(pa).format_ini().as_str()), (key, pad));
            assert_eq!((Action::from_ini_key(a.ini_key()), PadAction::from_ini_key(pa.ini_key())), (Some(a), Some(pa)));
            assert_eq!(Bindings::parse_ini(&d.to_ini()).get_pad(pa), d.get_pad(pa));
            assert!(KbmIconMap::vodka_default().slots.iter().all(|(_, k)| *k != before.get(a).0.key));
            for swapped in [false, true] {
                let pads = Bindings::pad_defaults(swapped);
                for other in PadAction::ALL.iter().filter(|o| **o != pa) {
                    assert_ne!(pads[other.idx()], pads[pa.idx()], "{} shares its combo with {}", pa.ini_key(), other.ini_key());
                }
            }
        }
        // VISF+ 3.5.0: delete a piece (Delete, RB+LT), also in a key file written before; no other
        // action has these keys.
        assert_eq!((before.get(Action::ClothesDelete).format_ini().as_str(), before.get_pad(PadAction::ClothesDelete).format_ini().as_str()), ("Delete", "RB+LT"));
        for swapped in [false, true] {
            let pads = Bindings::pad_defaults(swapped);
            let same = |a: PadAction| PadAction::ALL.iter().copied().filter(|o| *o != a && pads[o.idx()] == pads[a.idx()]).collect::<Vec<_>>();
            assert_eq!(same(PadAction::ClothesDelete), vec![]);
        }
        for preset in [Preset::Default, Preset::Tkl, Preset::VodkaSafe, Preset::VodkaTkl] {
            let b = Bindings::for_preset(preset);
            let same = |a: Action| Action::ALL.iter().copied().filter(|o| *o != a && b.get(*o) == b.get(a)).collect::<Vec<_>>();
            assert_eq!(same(Action::ClothesDelete), vec![], "{preset:?}");
        }
        assert_eq!(Action::ALL.len(), Action::ClothesDelete.idx() + 1, "every action is in ALL, in order of its index");
        assert_eq!(PadAction::ALL.len(), PadAction::PairEdit.idx() + 1);
        // The Ü / Ä binds of the build before can still be chosen and read.
        let umlauts = Bindings::parse_ini("speed_fine_up = Semicolon\r\nspeed_fine_down = Quote\r\n");
        assert_eq!((umlauts.get(Action::SpeedFineUp).format_ini().as_str(), umlauts.get(Action::SpeedFineDown).format_ini().as_str()), ("Semicolon", "Quote"));
        assert_eq!(before.get(Action::LongOrgasm).format_ini(), "Alt+L");
        assert_eq!(before.get_pad(PadAction::LongOrgasm).format_ini(), "LB+L3");
        let again2 = Bindings::parse_ini(&d.to_ini());
        for a in [Action::SpeedFineUp, Action::SpeedFineDown, Action::LongOrgasm, Action::Smoke, Action::CallGirl] {
            assert_eq!(again2.get(a), d.get(a), "{}", a.ini_key());
            assert_eq!(Action::from_ini_key(a.ini_key()), Some(a));
        }
        assert_eq!(again2.get_pad(PadAction::LongOrgasm), d.get_pad(PadAction::LongOrgasm));
        // A settings file from the build that moved speed-up to LB+R3 (it names no orgasm line):
        // speed-up would collide with the orgasm now, so it returns to LB+D-Pad Up.
        let old = Bindings::parse_ini("pad_quick_start = LB+DpadUp\r\npad_speed_up = LB+R3\r\npad_speed_down = LB+DpadDown\r\n");
        assert_eq!(old.get_pad(PadAction::Orgasm).format_ini(), "LB+R3");
        assert_eq!(old.get_pad(PadAction::SpeedUp).format_ini(), "LB+DpadUp");
        // Binds chosen by hand are kept as they are.
        let own = Bindings::parse_ini("pad_orgasm = LB+DpadUp\r\npad_speed_up = LB+R3\r\n");
        assert_eq!(own.get_pad(PadAction::Orgasm).format_ini(), "LB+DpadUp");
        assert_eq!(own.get_pad(PadAction::SpeedUp).format_ini(), "LB+R3");
        let other = Bindings::parse_ini("pad_speed_up = RB+RT\r\n");
        assert_eq!(other.get_pad(PadAction::SpeedUp).format_ini(), "RB+RT");
        // The file the mod writes names every bind and reads back the same.
        let again = Bindings::parse_ini(&d.to_ini());
        for a in [Action::ToggleSounds, Action::SoundFaster, Action::SoundSlower, Action::Orgasm, Action::SpeedUp] {
            assert_eq!(again.get(a), d.get(a), "{}", a.ini_key());
            assert_eq!(Action::from_ini_key(a.ini_key()), Some(a));
        }
        assert_eq!(again.get_pad(PadAction::Orgasm), d.get_pad(PadAction::Orgasm));
        assert_eq!(again.get_pad(PadAction::SpeedUp), d.get_pad(PadAction::SpeedUp));
        // No two in-scene keyboard actions of the edition share a default.
        let scene = [
            Action::Orgasm,
            Action::CycleVoice,
            Action::ToggleTalk,
            Action::NextGirl,
            Action::NextExtras,
            Action::GirlLucia,
            Action::GirlVicki,
            Action::ToggleSounds,
            Action::SoundFaster,
            Action::SoundSlower,
            Action::SpeedUp,
            Action::SpeedDown,
        ];
        for (i, a) in scene.iter().enumerate() {
            for b in &scene[i + 1..] {
                assert_ne!(d.get(*a), d.get(*b), "{} and {}", a.ini_key(), b.ini_key());
            }
        }
    }

    #[test]
    fn key_name_aliases_and_hex_parse_cleanly() {
        assert_eq!(KeyPair::parse_ini("Digit0"), Some(KeyPair::single(b'0' as i32)));
        assert_eq!(KeyPair::parse_ini("0"), Some(KeyPair::NONE));
        assert_eq!(name_to_vk("F8"), Some(0x77));
        assert_eq!(name_to_vk("backspace"), Some(0x08));
        assert_eq!(name_to_vk("ArrowUp"), Some(0x26));
        assert_eq!(name_to_vk("PgUp"), Some(0x21));
        assert_eq!(name_to_vk("]"), Some(0xDD));
        assert_eq!(name_to_vk("None"), Some(0));
        assert_eq!(name_to_vk("0x7B"), Some(0x7B));
        assert_eq!(name_to_vk("Mouse4"), Some(VK_XBUTTON1));
        assert_eq!(name_to_vk("Mouse5"), Some(VK_XBUTTON2));
        assert_eq!(name_to_vk("MMB"), Some(VK_MBUTTON));
        assert_eq!(name_to_vk("RMB"), Some(VK_RBUTTON));
        assert_eq!(name_to_vk("WheelUp"), Some(VK_WHEEL_UP));
        assert_eq!(name_to_vk("WheelDown"), Some(VK_WHEEL_DOWN));
        assert_eq!(KeyPair::parse_ini("Backspace, F10"), Some(KeyPair::dual(0x08, 0x79)));
        assert_eq!(KeyPair::parse_ini("Alt+E"), Some(KeyPair::combo(VK_MENU, b'E' as i32)));
        assert_eq!(KeyPair::parse_ini("Ctrl+Mouse4"), Some(KeyPair::combo(VK_CONTROL, VK_XBUTTON1)));
        assert_eq!(KeyPair::parse_ini("Shift+WheelUp"), Some(KeyPair::combo(VK_SHIFT, VK_WHEEL_UP)));
        assert_eq!(KeyPair::parse_ini("Alt++"), Some(KeyPair::combo(VK_MENU, 0xBB)));
        assert_eq!(KeyPair::parse_ini("+"), Some(KeyPair::single(0xBB)));
        assert_eq!(KeyPair::parse_ini("None"), Some(KeyPair::NONE));
    }

    #[test]
    fn kbm_icon_map_parses_vodka_bindings_and_maps_crib_chords() {
        let sample = r#"
            # VODKA bindings.ini
            RT = Mouse1
            LT = Mouse2
            A = Shift, Enter
            B = R, Backspace
            X = Space, X
            Y = F
            LB = Tab
            RB = Q, Mouse5
            LS = Ctrl
            RS = C, Mouse3
            Menu = Esc
            View = V
            DpadUp = Up
            DpadDown = Down
            DpadLeft = Left
            DpadRight = E, Right
        "#;
        let map = KbmIconMap::parse_bindings_ini(sample);
        // Default Game Prompt -> PadBind::NONE
        assert_eq!(map.chord_to_icon_pad(KeyPair::NONE), Some(PadBind::NONE));
        // Native keycaps map 1:1 to their exact icon-movie PadControl slot
        assert_eq!(
            map.chord_to_icon_pad(KeyPair::combo(VK_CONTROL, b'E' as i32)),
            Some(PadBind::combo(gamepad::BTN_LTHUMB, gamepad::BTN_DPAD_RIGHT))
        );
        assert_eq!(
            map.chord_to_icon_pad(KeyPair::combo(VK_CONTROL, b'R' as i32)),
            Some(PadBind::combo(gamepad::BTN_LTHUMB, gamepad::BTN_B))
        );
        assert_eq!(
            map.chord_to_icon_pad(KeyPair::single(b'F' as i32)),
            Some(PadBind::single(gamepad::BTN_Y))
        );
        // Second alias (`Backspace` on B, `Mouse5` on RB) is NOT what VODKA draws -> rejected!
        assert_eq!(map.chord_to_icon_pad(KeyPair::single(0x08)), None);
        assert_eq!(map.chord_to_icon_pad(KeyPair::single(VK_XBUTTON2)), None);
        // Unmapped keys like Alt+E / Alt+G have no keycap sprite -> rejected!
        assert_eq!(map.chord_to_icon_pad(KeyPair::combo(VK_MENU, b'E' as i32)), None);
        assert_eq!(map.chord_to_icon_pad(KeyPair::combo(VK_MENU, b'G' as i32)), None);

        // Every Pause Menu curated SpendTime / SendHome choice must have a valid native keycap!
        for action in [Action::SpendTime, Action::SendHome] {
            for &kp in choice_options_for(action) {
                assert!(
                    map.chord_to_icon_pad(kp).is_some(),
                    "{action:?} Pause Menu option '{}' missing native keycap in VODKA bindings.ini",
                    kp.format_ini()
                );
            }
        }
    }

    #[test]
    fn pad_bind_display_names_show_dualsense_and_xbox_while_ini_stays_canonical() {
        let combo = PadBind::combo(gamepad::BTN_LB, gamepad::BTN_B);
        assert_eq!(combo.format_display(), "L1/LB+Circle/B");
        assert_eq!(combo.format_ini(), "LB+B");
        assert_eq!(
            PadBind::combo(gamepad::BTN_LT, gamepad::BTN_RT).format_display(),
            "L2/LT+R2/RT"
        );
        assert_eq!(PadBind::single(gamepad::BTN_LTHUMB).format_display(), "L3");
        assert_eq!(PadBind::NONE.format_display(), "None");
    }
}
