//! Independent, booking-owned NPC pairs. The script thread owns peds and pathfinding.
//! The camera tick only advances playback and submits commands for a specific prompt.
use super::*;
use crate::{climax, fappages, pack, rva, scene_sfx, skeleton, undress, voice_pack};

const RANGE: f32 = 3.0;
const AUDIO_FADE_START_M: f32 = 25.0;
const AUDIO_CUTOFF_M: f32 = 40.0;

fn audio_at(source: Vec3, cam: Option<Vec3>, player: Option<Vec3>, distance_volume: bool) -> (Option<f32>, f32) {
    // The camera is cached and may still point at an old scene. Use the player's
    // real position for audibility, even if Distance Volume is turned off.
    let Some(player_distance) = player.map(|p| p.dist(source)).filter(|d| d.is_finite()) else {
        return (None, 0.0);
    };
    if player_distance >= AUDIO_CUTOFF_M {
        return (Some(player_distance), 0.0);
    }
    let distance = crate::listener::listening_distance(source, cam, player).unwrap_or(player_distance);
    let taper = ((AUDIO_CUTOFF_M - player_distance) / (AUDIO_CUTOFF_M - AUDIO_FADE_START_M)).min(1.0);
    let local_gain = if distance_volume {
        crate::listener::gain_for_distance(distance)
    } else {
        1.0
    };
    (Some(distance), local_gain * taper)
}
const NONE: usize = usize::MAX;
static EDIT: AtomicUsize = AtomicUsize::new(NONE);
static PLAYER: AtomicUsize = AtomicUsize::new(0);
static WOMEN: [AtomicUsize; MAX_GIRLS] = [const { AtomicUsize::new(0) }; MAX_GIRLS];
static MEN: [AtomicUsize; MAX_GIRLS] = [const { AtomicUsize::new(0) }; MAX_GIRLS];
static WAITING: [AtomicBool; MAX_GIRLS] = [const { AtomicBool::new(false) }; MAX_GIRLS];
static STILL: [AtomicBool; MAX_GIRLS] = [const { AtomicBool::new(false) }; MAX_GIRLS];
static RUNNING: AtomicBool = AtomicBool::new(false);
static PLAY: Mutex<[Option<Playback>; MAX_GIRLS]> = Mutex::new([const { None }; MAX_GIRLS]);

pub fn editing() -> bool {
    EDIT.load(Ordering::Acquire) < MAX_GIRLS
}

pub fn posed(ped: usize) -> bool {
    ped != 0
        && STILL.iter().enumerate().any(|(i, s)| {
            s.load(Ordering::Acquire) && (WOMEN[i].load(Ordering::Acquire) == ped || MEN[i].load(Ordering::Acquire) == ped)
        })
}

pub fn busy(ped: usize) -> bool {
    ped != 0 && WOMEN.iter().any(|w| w.load(Ordering::Acquire) == ped)
        || ped != 0
            && MEN
                .iter()
                .enumerate()
                .any(|(i, m)| m.load(Ordering::Acquire) == ped && WOMEN[i].load(Ordering::Acquire) != 0)
}
pub fn reserved(ped: usize) -> bool {
    ped != 0 && (WOMEN.iter().chain(MEN.iter()).any(|p| p.load(Ordering::Acquire) == ped))
}
pub fn frozen(ped: usize) -> bool {
    if !RUNNING.load(Ordering::Relaxed) || ped == 0 {
        return false;
    }
    PLAYER.load(Ordering::Acquire) == ped
        || WOMEN.iter().enumerate().any(|(i, x)| {
            x.load(Ordering::Acquire) == ped && (WAITING[i].load(Ordering::Acquire) || STILL[i].load(Ordering::Acquire))
        })
        || MEN
            .iter()
            .enumerate()
            .any(|(i, x)| x.load(Ordering::Acquire) == ped && STILL[i].load(Ordering::Acquire))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Invite,
    Cancel,
    Start,
    DismissGuest,
    SendDancerHome,
    ChangeWoman,
    ChangeMan,
    DismissOnly,
    Stop,
    Edit,
    Exit,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Target {
    slot: usize,
    handle: u32,
    action: Action,
}

#[derive(Default)]
struct Ui {
    shown: Option<Target>,
    request: Option<Target>,
    dismiss_hold: Option<(Target, u64)>,
}
static UI: Mutex<Ui> = Mutex::new(Ui {
    shown: None,
    request: None,
    dismiss_hold: None,
});

#[cfg(test)]
mod tests;

/// Start and finish the hold on the same dancer, even if the player moves while holding.
pub fn hold_dismiss(available: bool, pad: &crate::gamepad::PadState, bind: crate::keybinds::PadBind, now: u64) -> bool {
    let Ok(mut ui) = UI.lock() else { return false };
    let target = ui.shown.filter(|t| available && t.action != Action::Exit);
    let (fire, next) = step_dismiss_hold(target, ui.dismiss_hold, pad, bind, now);
    ui.dismiss_hold = next;
    if let Some(target) = target.filter(|_| fire) {
        ui.request = Some(Target {
            action: Action::SendDancerHome,
            ..target
        });
    }
    target.is_some() && pad.held(bind.modifier | bind.button)
}

fn step_dismiss_hold(
    target: Option<Target>,
    previous: Option<(Target, u64)>,
    pad: &crate::gamepad::PadState,
    bind: crate::keybinds::PadBind,
    now: u64,
) -> (bool, Option<(Target, u64)>) {
    let Some(target) = target else { return (false, None) };
    let since = previous
        .filter(|(old, _)| old.slot == target.slot && old.handle == target.handle)
        .map_or(0, |(_, since)| since);
    let (fire, next) = crate::group_dismiss_step(true, pad, bind, since, now);
    (fire, (next != 0).then_some((target, next)))
}

pub fn reset_dismiss_hold() {
    if let Ok(mut ui) = UI.lock() {
        ui.dismiss_hold = None;
    }
}

pub fn request(toggle: bool, edit: bool, exit: bool) -> bool {
    if !toggle && !edit && !exit {
        return false;
    }
    let Ok(mut ui) = UI.lock() else { return false };
    let Some(t) = ui.shown.and_then(|t| command(t, toggle, edit, exit)) else {
        return false;
    };
    ui.request = Some(t);
    drop(ui);
    if t.action == Action::Invite {
        let _ = crate::club_dancers::ensure_script_for_club();
    }
    true
}

fn command(t: Target, toggle: bool, edit: bool, exit: bool) -> Option<Target> {
    let action = match t.action {
        Action::Exit if exit => Action::Exit,
        Action::Exit
        | Action::Edit
        | Action::DismissGuest
        | Action::SendDancerHome
        | Action::DismissOnly
        | Action::ChangeWoman
        | Action::ChangeMan => return None,
        Action::Stop if edit => Action::Edit,
        Action::Start if edit => Action::DismissGuest,
        other if toggle => other,
        _ => return None,
    };
    Some(Target { action, ..t })
}

fn valid_request(shown: Option<Target>, request: Target) -> bool {
    if request.action == Action::SendDancerHome {
        return shown.is_some_and(|t| t.action != Action::Exit && t.slot == request.slot && t.handle == request.handle);
    }
    let shown_action = match request.action {
        Action::Edit => Action::Stop,
        Action::DismissGuest => Action::Start,
        Action::ChangeWoman | Action::ChangeMan => Action::Exit,
        action => action,
    };
    shown
        == Some(Target {
            action: shown_action,
            ..request
        })
}

fn show(t: Option<Target>, girls: &[Girl]) {
    if let Ok(mut ui) = UI.lock() {
        ui.shown = t;
    }
    let Some(t) = t else {
        crate::prompt::pair_prompts(None, None, None, false);
        return;
    };
    let name = girls.iter().find(|g| g.handle == t.handle).map_or("", |g| g.name);
    let title = match t.action {
        Action::Invite => Some("Invite Boy For Her"),
        Action::Stop => Some("Stop Intimacy"),
        Action::Cancel => Some("Cancel Invitation"),
        Action::Start => Some("Start Intimacy"),
        Action::DismissGuest | Action::SendDancerHome | Action::ChangeWoman | Action::ChangeMan => unreachable!(),
        Action::Exit => Some("Leave Pair Editor"),
        Action::DismissOnly => None,
        Action::Edit => unreachable!(),
    };
    crate::prompt::pair_prompts(
        title.map(|title| format!("{title} ({name})")).as_deref(),
        match t.action {
            Action::Stop => Some("Edit Intimacy"),
            Action::Start => Some("Send Guest Away"),
            _ => None,
        },
        (t.action != Action::Exit)
            .then(|| format!("Send {name} Home (hold)"))
            .as_deref(),
        t.action == Action::Exit,
    );
}

pub(super) fn nearby_stand(center: Vec3, seed: u32, range: [f32; 2]) -> Option<Vec3> {
    let spots: Vec<_> = (0..16u32)
        .map(|i| {
            let n = seed.wrapping_add(i.wrapping_mul(0x9E37_79B9));
            circle_spot(center, range, n >> 3, n.rotate_left(11))
        })
        .collect();
    pick_room_spot(&spots, &[], |p, clear| room_stand(p, center, clear))
}

#[derive(Clone, Copy)]
struct Ped {
    ptr: usize,
    handle: u32,
    model: u64,
}
impl Ped {
    fn valid(self) -> bool {
        tracked(self.ptr, self.handle, self.model)
    }
    fn alive(self) -> bool {
        self.valid() && !is_ped_dead_or_dying(self.ptr)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Loading,
    Coming(u64),
    Following,
    Playing,
    Leaving(u64),
}
impl Phase {
    fn paired(self) -> bool {
        !matches!(self, Self::Leaving(_))
    }
    fn action(self) -> Action {
        match self {
            Self::Loading | Self::Coming(_) => Action::Cancel,
            Self::Following => Action::Start,
            Self::Playing => Action::Stop,
            _ => Action::Invite,
        }
    }
}

fn needs_sync(last: Option<(Vec3, f32)>, pose: (Vec3, f32)) -> bool {
    last.is_none_or(|(pos, yaw)| pos.dist(pose.0) > 0.002 || (yaw - pose.1).abs() > 0.002)
}

fn still_leaving(distance: f32, now: u64, deadline: u64) -> bool {
    distance > 0.65 && now < deadline
}

struct CastSwap {
    actor: usize,
    stream: Streaming,
    ready: Option<(Ped, u64)>,
}

fn next_cast_index(len: usize, current: Option<usize>) -> usize {
    current.map_or(0, |index| (index + 1) % len)
}

struct Visit {
    dancer: &'static str,
    synced: [Option<(Vec3, f32)>; 2],
    hidden: [bool; 2],
    girl: Ped,
    man: Option<Ped>,
    stream: Streaming,
    swap: Option<CastSwap>,
    phase: Phase,
    anchor: Vec3,
    yaw: f32,
    goal: Vec3,
    refresh_at: u64,
    follow_task_at: u64,
    far_since_ms: u64,
}

pub(super) struct Visits {
    slots: [Option<Visit>; MAX_GIRLS],
    editor: Option<(usize, u32)>,
}
fn pair_has_priority(distance: f32, companion_distance: Option<f32>) -> bool {
    distance <= RANGE && companion_distance.is_none_or(|other| distance <= other)
}

fn controls_available(main: MainForExtra, player_scene: bool) -> bool {
    !player_scene && matches!(main, MainForExtra::Following(_))
}

impl Visits {
    pub(super) const fn new() -> Self {
        Self {
            slots: [const { None }; MAX_GIRLS],
            editor: None,
        }
    }
    pub(super) fn active(&self) -> bool {
        self.slots.iter().any(Option::is_some)
    }
    pub(super) fn streaming(&self) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|v| v.phase == Phase::Loading || v.swap.is_some())
    }
    pub(super) fn follows_player(&self, g: &Girl) -> bool {
        self.slots[g.slot]
            .as_ref()
            .is_some_and(|visit| visit.phase == Phase::Following && visit.girl.ptr == g.ped && visit.girl.handle == g.handle)
    }

    pub(super) fn men(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots.iter().flatten().filter_map(|v| v.man.map(|p| p.ptr))
    }

    unsafe fn exit_editor(&mut self) {
        EDIT.store(NONE, Ordering::Release);
        PLAYER.store(0, Ordering::Release);
        if let Some((p, h)) = self.editor.take() {
            if is_ped_live(p) && entity_handle(p) == Some(h) && !undress::is_locked_for_scene(p) {
                unsafe { rva::freeze_entity_locked(p, false) };
            }
        }
    }

    pub(super) unsafe fn clear(&mut self, world: bool) {
        if !world {
            self.editor = None;
        }
        unsafe { self.exit_editor() };
        for v in self.slots.iter_mut().filter_map(Option::take) {
            unsafe { v.dispose(world) };
        }
        RUNNING.store(false, Ordering::Release);
        if let Ok(mut ui) = UI.lock() {
            *ui = Ui::default();
        }
        crate::prompt::pair_prompts(None, None, None, false);
    }

    fn nearest(&self, girls: &[Girl], pos: Vec3, main: MainForExtra) -> Option<Target> {
        let companion_distance = match main {
            MainForExtra::Following(ped) if ped_current_vehicle(ped).is_none() => entity_world_pos(ped)
                .filter(|&partner| partner.dist(pos) <= RANGE && rva::same_room(pos, partner))
                .map(|partner| partner.dist(pos)),
            _ => None,
        };
        girls
            .iter()
            .filter(|g| {
                !g.guest_main
                    && g.name != TWIN_NAME
                    && g.scene.is_none()
                    && tracked(g.ped, g.handle, g.model_key)
                    && !is_ped_dead_or_dying(g.ped)
                    && ped_current_vehicle(g.ped).is_none()
                    && !undress::is_locked_for_scene(g.ped)
            })
            .filter_map(|g| {
                let visit = self.slots[g.slot].as_ref();
                let action = if g.club_act.is_some() {
                    Action::DismissOnly
                } else {
                    visit.map_or(Action::Invite, |v| v.phase.action())
                };
                let girl = entity_world_pos(g.ped)?;
                let man = visit
                    .filter(|v| matches!(v.phase, Phase::Playing | Phase::Following))
                    .and_then(|v| v.man)
                    .and_then(|m| entity_world_pos(m.ptr));
                // The dancer and her guest are both valid approaches, but each must
                // be reachable from this side of a wall or floor.
                let d = [Some(girl), man]
                    .into_iter()
                    .flatten()
                    .filter_map(|spot| {
                        let distance = spot.dist(pos);
                        (pair_has_priority(distance, companion_distance) && rva::same_room(pos, spot)).then_some(distance)
                    })
                    .min_by(f32::total_cmp)?;
                Some((
                    d,
                    Target {
                        slot: g.slot,
                        handle: g.handle,
                        action,
                    },
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, t)| t)
    }

    pub(super) unsafe fn pump(
        &mut self,
        girls: &mut Vec<Girl>,
        leavers: &mut Vec<Leaver>,
        main: MainForExtra,
        player: usize,
        pos: Vec3,
        now: u64,
        rng: &mut u64,
        can_load: bool,
    ) {
        if !crate::is_enabled() || matches!(main, MainForExtra::None | MainForExtra::Leaving) || is_ped_dead_or_dying(player) {
            unsafe { self.clear(true) };
            return;
        }
        let can_control = controls_available(main, crate::is_scene_active())
            && !crate::native_ui::is_modal_open()
            && !rva::is_cellphone_active()
            && !crate::escort::is_active_dance_or_solicit_fast()
            && !crate::strip_club::is_lap_dancing_fast()
            && ped_current_vehicle(player).is_none()
            && !rva::is_on_mission();
        let paused = rva::is_game_paused() || crate::game_away();
        let follow_target =
            (matches!(main, MainForExtra::Following(_)) && !crate::is_scene_active() && ped_current_vehicle(player).is_none())
                .then_some(pos);
        for entry in &mut self.slots {
            let Some(mut v) = entry.take() else { continue };
            if v.girl.alive()
                && girls.iter().any(|g| g.handle == v.girl.handle && g.ped == v.girl.ptr)
                && v.man.is_none_or(Ped::alive)
                && (paused || unsafe { v.step(now, follow_target, rng) })
            {
                if !paused && v.swap.is_some() {
                    if can_control && EDIT.load(Ordering::Acquire) == v.stream.slot {
                        if let Some(girl) = girls.iter_mut().find(|g| g.handle == v.girl.handle && g.ped == v.girl.ptr) {
                            unsafe { v.tick_cast(girl, now) };
                        }
                    } else {
                        unsafe { v.cancel_cast(true) };
                    }
                }
                *entry = Some(v);
            } else {
                unsafe { v.dispose(true) };
            }
        }
        let edit = EDIT.load(Ordering::Acquire);
        let focus = self
            .slots
            .get(edit)
            .and_then(Option::as_ref)
            .filter(|v| v.phase == Phase::Playing)
            .map(|v| v.girl.handle);
        if editing() && (!can_control || focus.is_none() || self.editor != entity_handle(player).map(|h| (player, h))) {
            unsafe { self.exit_editor() };
        }
        let mut shown = if !can_control || paused {
            None
        } else if editing() {
            focus.map(|handle| Target {
                slot: edit,
                handle,
                action: Action::Exit,
            })
        } else {
            self.nearest(girls, pos, main)
        };
        let request = UI.lock().ok().and_then(|mut ui| ui.request.take());
        if let Some(t) = request.filter(|t| valid_request(shown, *t)) {
            let i = t.slot;
            shown = None;
            match t.action {
                Action::Invite if self.streaming() || !can_load => {
                    undress::request_toast("VISF+", "Another guest is loading. Try again shortly.", 2.0);
                }
                Action::Invite => {
                    if let Some(g) = girls.iter_mut().find(|g| g.handle == t.handle) {
                        if let Some(old) = self.slots[i].take() {
                            unsafe { old.dispose(true) }
                        }
                        let first = next_rand(rng) as usize;
                        let spec = (0..fappages::MALE_AD_COUNT)
                            .map(|n| fappages::invited_man(first + n))
                            .find(|s| self.slots.iter().flatten().all(|v| v.stream.spec.model_key != s.model_key))
                            .unwrap_or_else(|| fappages::invited_man(first));
                        self.slots[i] = unsafe { Visit::invite(g, spec, now) };
                    }
                }
                Action::Cancel => {
                    if let Some(v) = self.slots[i].take() {
                        unsafe { v.dispose(true) }
                    }
                }
                Action::Start => {
                    if let (Some(visit), Some(girl)) = (self.slots[i].as_mut(), girls.iter_mut().find(|g| g.handle == t.handle)) {
                        if !visit.ready_to_start(pos) {
                            undress::request_toast("VISF+", "Wait for both guests to come closer.", 2.5);
                        } else if !unsafe { visit.start(girl, next_rand(rng)) } {
                            undress::request_toast("VISF+", "Could not load a paired animation.", 2.5);
                            if let Some(failed) = self.slots[i].take() {
                                unsafe { failed.dispose(true) };
                            }
                        }
                    }
                }
                Action::SendDancerHome => {
                    if let Some(index) = girls.iter().position(|g| g.slot == i && g.handle == t.handle) {
                        if let Some(visit) = self.slots[i].take() {
                            unsafe { visit.dispose(true) };
                        }
                        let girl = girls.remove(index);
                        undress::request_toast("VISF+", &format!("{} is heading home.", girl.name), 2.5);
                        unsafe { start_leaving(leavers, girl, now) };
                    }
                }
                Action::Stop | Action::DismissGuest => {
                    if let Some(v) = &mut self.slots[i] {
                        unsafe { v.release(now, pos, rng) }
                    }
                }
                Action::Edit => {
                    if let Some(h) = entity_handle(player) {
                        self.editor = Some((player, h));
                        PLAYER.store(player, Ordering::Release);
                        unsafe { rva::freeze_entity_locked(player, true) };
                        EDIT.store(i, Ordering::Release);
                        shown = Some(Target {
                            action: Action::Exit,
                            ..t
                        });
                        if let Ok(mut play) = PLAY.lock() {
                            if let Some(p) = &mut play[i] {
                                p.hold = 0;
                                p.target = 2;
                                p.describe();
                            }
                        }
                    }
                }
                Action::ChangeWoman | Action::ChangeMan => {
                    if self.streaming() || !can_load {
                        undress::request_toast("VISF+", "Another character is loading. Try again shortly.", 2.5);
                    } else if let Some(visit) = &mut self.slots[i] {
                        if let Some(girl) = girls.iter().find(|g| g.handle == t.handle) {
                            visit.queue_cast(girl, t.action == Action::ChangeMan, now);
                        }
                    }
                }
                Action::Exit => unsafe { self.exit_editor() },
                Action::DismissOnly => {}
            }
        }
        RUNNING.store(self.active(), Ordering::Release);
        show(shown, girls);
    }
}

impl Visit {
    unsafe fn invite(g: &mut Girl, spec: CompanionSpec, now: u64) -> Option<Self> {
        let anchor = entity_world_pos(g.ped)?;
        let yaw = rva::entity_yaw(g.ped);
        g.approach = None;
        g.far_since_ms = 0;
        unsafe {
            leave_group(g);
            clear_ped_tasks_immediately_locked(g.ped);
            rva::freeze_entity_locked(g.ped, true);
        }
        WAITING[g.slot].store(true, Ordering::Release);
        WOMEN[g.slot].store(g.ped, Ordering::Release);
        undress::request_toast("VISF+", &format!("{} is coming to {}.", spec.display_name, g.name), 2.5);
        Some(Self {
            dancer: g.name,
            synced: [None; 2],
            hidden: [false; 2],
            girl: Ped {
                ptr: g.ped,
                handle: g.handle,
                model: g.model_key,
            },
            man: None,
            stream: Streaming {
                far: false,
                called: false,
                slot: g.slot,
                req: PinnedPedModelReq::new_boxed(),
                spec,
                twin: false,
                started_ms: now,
                look_checked: false,
                look: None,
                preload_requested: false,
                look_wait_start_ms: 0,
                spawn: None,
            },
            swap: None,
            phase: Phase::Loading,
            anchor,
            yaw,
            goal: anchor,
            refresh_at: 0,
            follow_task_at: 0,
            far_since_ms: 0,
        })
    }

    unsafe fn step(&mut self, now: u64, follow_target: Option<Vec3>, rng: &mut u64) -> bool {
        let i = self.stream.slot;
        if self.phase == Phase::Loading {
            match unsafe { advance_streaming(&mut self.stream, self.girl.ptr, self.anchor, now) } {
                StreamStep::Pending => return true,
                StreamStep::Failed(why) => {
                    tracing::warn!("intimacy[pair]: arrival failed: {why}");
                    undress::request_toast("VISF+", "Invitation failed. Dancer released.", 2.5);
                    return false;
                }
                StreamStep::Spawned(ptr, handle) => {
                    self.man = Some(Ped {
                        ptr,
                        handle,
                        model: self.stream.spec.model_key,
                    });
                    MEN[i].store(ptr, Ordering::Release);
                    self.phase = Phase::Coming(now + APPROACH_TIMEOUT_MS);
                    unsafe {
                        tracing::info!("intimacy[pair]: starting approach task for handle {handle:#x}");
                        clear_ped_tasks_immediately_locked(ptr);
                        task_follow_nav_mesh_to_coord_locked(
                            ptr,
                            self.anchor,
                            2.0,
                            APPROACH_TIMEOUT_MS as i32,
                            0.65,
                            DEFAULT_NAVMESH_FINAL_HEADING,
                        );
                    }
                    tracing::info!("intimacy[pair]: approach task submitted for handle {handle:#x}");
                    return true;
                }
            }
        }
        let Some(man) = self.man else { return false };
        let Some(mpos) = entity_world_pos(man.ptr) else { return false };
        match self.phase {
            Phase::Coming(deadline) => {
                if mpos.dist(self.anchor) > 1.35 {
                    if now < deadline {
                        return true;
                    }
                    undress::request_toast("VISF+", "Guest could not reach her. Invitation cancelled.", 2.5);
                    return false;
                }
                unsafe {
                    clear_ped_tasks_immediately_locked(man.ptr);
                    rva::freeze_entity_locked(self.girl.ptr, false);
                }
                WAITING[i].store(false, Ordering::Release);
                self.phase = Phase::Following;
                undress::request_toast(
                    "VISF+",
                    &format!(
                        "{} and {} are following you. Use Start Intimacy when ready.",
                        self.dancer, self.stream.spec.display_name
                    ),
                    3.5,
                );
                tracing::info!("intimacy[pair]: slot {i} arrived and following");
            }
            Phase::Following => {
                if let Some(target) = follow_target {
                    unsafe { self.follow_player(man.ptr, mpos, target, now, rng) };
                } else {
                    self.far_since_ms = 0;
                }
            }
            Phase::Playing => {
                let refresh = now >= self.refresh_at;
                if refresh {
                    self.refresh_at = now + 1000;
                    skeleton::refresh_pair(i);
                }
                // The render hook already wrote the matrix. Compare with the last native
                // move as well, so spatial bounds and streaming follow even small edits.
                let (peds, poses) = {
                    let Ok(play) = PLAY.try_lock() else { return true };
                    let Some(p) = &play[i] else { return false };
                    (p.peds, p.transforms())
                };
                for (n, pose @ (pos, yaw)) in poses.into_iter().enumerate() {
                    let ped = peds[n];
                    if refresh {
                        let invisible = !rva::entity_is_visible(ped);
                        if invisible && self.hidden[n] {
                            let actor = [man, self.girl][n];
                            if let Some(r) = unsafe { entity_to_ref16_locked(ped) } {
                                crate::club_dancers::restore_pair_visibility(ped, actor.handle, r.0);
                            }
                        }
                        self.hidden[n] = invisible;
                    }
                    if needs_sync(self.synced[n], pose)
                        || entity_world_pos(ped).is_some_and(|at| at.dist(pos) > 0.1)
                        || (refresh && self.hidden[n])
                    {
                        undress::with_allowed_locked_move(|| unsafe { set_entity_coords_locked(ped, pos, yaw) });
                        self.synced[n] = Some(pose);
                    }
                }
            }
            Phase::Leaving(deadline) => return still_leaving(mpos.dist(self.goal), now, deadline),
            _ => {}
        }
        true
    }

    unsafe fn follow_player(&mut self, man: usize, man_pos: Vec3, player_pos: Vec3, now: u64, rng: &mut u64) {
        let distance = man_pos.dist(player_pos);
        if needs_catch_up(distance, (man_pos.z - player_pos.z).abs()) {
            if self.far_since_ms == 0 {
                self.far_since_ms = now.max(1);
            } else if now.saturating_sub(self.far_since_ms) >= CATCHUP_AFTER_MS {
                self.far_since_ms = now;
                if let Some(spot) = nearby_stand(player_pos, next_rand(rng), [2.0, 3.5]) {
                    unsafe {
                        clear_ped_tasks_immediately_locked(man);
                        set_entity_coords_locked(man, spot, yaw_towards(spot, player_pos));
                    }
                    self.follow_task_at = 0;
                    return;
                }
            }
        } else {
            self.far_since_ms = 0;
        }

        // Reuse the native pathfinding task used for arrival. The guest keeps his
        // neutral relationship and does not occupy a slot in the player group.
        let elapsed = now.saturating_sub(self.follow_task_at);
        if distance > 2.1
            && (self.follow_task_at == 0 || elapsed >= 2_500 || (elapsed >= 650 && self.goal.dist(player_pos) >= 1.0))
        {
            let speed = if distance > 5.0 { 2.0 } else { 1.3 };
            unsafe {
                task_follow_nav_mesh_to_coord_locked(man, player_pos, speed, 2_500, 1.5, DEFAULT_NAVMESH_FINAL_HEADING);
            }
            self.goal = player_pos;
            self.follow_task_at = now.max(1);
        }
    }

    fn ready_to_start(&self, player_pos: Vec3) -> bool {
        self.phase == Phase::Following
            && self.man.is_some_and(|man| {
                [man, self.girl].iter().all(|actor| {
                    actor.alive()
                        && ped_current_vehicle(actor.ptr).is_none()
                        && entity_world_pos(actor.ptr)
                            .is_some_and(|pos| pos.dist(player_pos) <= RANGE && rva::same_room(player_pos, pos))
                })
            })
    }

    unsafe fn start(&mut self, girl: &mut Girl, seed: u32) -> bool {
        let Some(man) = self.man else { return false };
        let Some(anchor) = entity_world_pos(girl.ped) else {
            return false;
        };
        let i = self.stream.slot;
        let Ok(mut play) = PLAY.lock() else { return false };
        self.anchor = anchor;
        self.yaw = rva::entity_yaw(girl.ped);
        girl.approach = None;
        girl.far_since_ms = 0;
        let peds = [man.ptr, girl.ped];
        unsafe {
            leave_group(girl);
            for ped in peds {
                clear_ped_tasks_immediately_locked(ped);
                rva::set_entity_collision_locked(ped, false);
                rva::freeze_entity_locked(ped, true);
                set_entity_coords_locked(ped, self.anchor, self.yaw);
            }
        }
        STILL[i].store(true, Ordering::Release);
        self.phase = Phase::Playing;
        play[i] = Playback::start(
            i,
            peds,
            self.anchor,
            self.yaw,
            seed,
            [self.stream.spec.display_name, self.dancer],
        );
        if play[i].is_some() {
            tracing::info!("intimacy[pair]: slot {i} started at selected location");
        }
        play[i].is_some()
    }

    fn queue_cast(&mut self, girl: &Girl, male: bool, now: u64) {
        let (actor, spec) = if male {
            let current =
                (0..fappages::MALE_AD_COUNT).find(|&index| fappages::invited_man(index).model_key == self.stream.spec.model_key);
            (0, fappages::invited_man(next_cast_index(fappages::MALE_AD_COUNT, current)))
        } else {
            let current = crate::partner_swap::roster_index_of(girl.name);
            let index = next_cast_index(fappages::AD_COUNT, current);
            (1, fappages::FAPPAGES_ADS[index].to_companion_spec(index))
        };
        let Ok(mut play) = PLAY.lock() else { return };
        let Some(p) = &mut play[self.stream.slot] else { return };
        p.casting = Some(actor);
        self.swap = Some(CastSwap {
            actor,
            stream: Streaming {
                far: false,
                called: false,
                slot: self.stream.slot,
                req: PinnedPedModelReq::new_boxed(),
                spec,
                twin: false,
                started_ms: now,
                look_checked: false,
                look: None,
                preload_requested: false,
                look_wait_start_ms: 0,
                spawn: None,
            },
            ready: None,
        });
        crate::scene_toast("CAST", &format!("Loading {}...", spec.display_name), 2.5);
    }

    unsafe fn cancel_cast(&mut self, world: bool) {
        let Some(mut pending) = self.swap.take() else { return };
        if let Some((ped, _)) = pending.ready {
            unsafe { retire_cast(ped, world) };
        }
        unsafe { pending.stream.req.release_locked() };
        if let Ok(mut play) = PLAY.lock() {
            if let Some(p) = &mut play[self.stream.slot] {
                p.casting = None;
            }
        }
    }

    unsafe fn tick_cast(&mut self, girl: &mut Girl, now: u64) {
        let Some(pending) = &mut self.swap else { return };
        let name = pending.stream.spec.display_name;
        if now.saturating_sub(pending.stream.started_ms) > STREAM_TIMEOUT_MS {
            unsafe { self.cancel_cast(true) };
            undress::request_toast("CAST", &format!("{name} did not finish loading."), 3.);
            return;
        }
        if pending.ready.is_none() {
            let at = PLAY
                .try_lock()
                .ok()
                .and_then(|play| play[self.stream.slot].as_ref().map(|p| p.transforms()[pending.actor]))
                .unwrap_or((self.anchor, self.yaw));
            // The replacement stays invisible while its outfits and skeleton settle.
            match unsafe { advance_streaming_at(&mut pending.stream, girl.ped, self.anchor, now, Some(at)) } {
                StreamStep::Pending => return,
                StreamStep::Failed(reason) => {
                    tracing::warn!("intimacy[pair]: could not switch to {name}: {reason}");
                    unsafe { self.cancel_cast(true) };
                    undress::request_toast("CAST", &format!("{name} could not be loaded."), 3.);
                }
                StreamStep::Spawned(ptr, handle) => {
                    let ped = Ped {
                        ptr,
                        handle,
                        model: pending.stream.spec.model_key,
                    };
                    unsafe {
                        clear_ped_tasks_immediately_locked(ptr);
                        rva::set_entity_collision_locked(ptr, false);
                        rva::freeze_entity_locked(ptr, true);
                    }
                    pending.ready = Some((ped, now));
                }
            }
            return;
        }
        let Some((next, ready_at)) = pending.ready else { return };
        let alive = next.alive();
        if alive && (now.saturating_sub(ready_at) < 250 || rva::entity_skeleton(next.ptr).is_none()) {
            return;
        }
        if !alive || !unsafe { self.commit_cast(girl, next) } {
            unsafe { self.cancel_cast(true) };
            undress::request_toast("CAST", &format!("Could not switch to {name}."), 3.);
        }
    }

    unsafe fn commit_cast(&mut self, girl: &mut Girl, next: Ped) -> bool {
        let Some(pending) = &self.swap else { return false };
        let actor = pending.actor;
        let spec = pending.stream.spec;
        let i = self.stream.slot;
        let Ok(mut play) = PLAY.lock() else { return false };
        let Some(p) = &mut play[i] else { return false };
        let Some((pack, stage)) = p.current else { return false };
        let packs = crate::packs().lock().ok();
        let Some(stage) = packs
            .as_ref()
            .and_then(|packs| packs.get(pack))
            .and_then(|pack| pack.stages.get(stage))
        else {
            return false;
        };
        let mut peds = p.peds;
        peds[actor] = next.ptr;
        let transforms = p.transforms();
        let (pos, yaw) = transforms[actor];
        unsafe { set_entity_coords_locked(next.ptr, pos, yaw) };
        if !skeleton::install_pair(i, peds, stage, transforms) {
            return false;
        }
        drop(packs);
        let Some(mut pending) = self.swap.take() else { return false };
        let old = if actor == 0 {
            MEN[i].store(next.ptr, Ordering::Release);
            let old = self.man.replace(next);
            std::mem::swap(&mut self.stream.req, &mut pending.stream.req);
            self.stream.spec = spec;
            old
        } else {
            WOMEN[i].store(next.ptr, Ordering::Release);
            let old = Some(self.girl);
            self.girl = next;
            self.dancer = spec.display_name;
            girl.ped = next.ptr;
            girl.handle = next.handle;
            girl.model_key = next.model;
            girl.look = (next.model, spec.outfit_id, spec.look_idx);
            girl.name = spec.display_name;
            std::mem::swap(&mut girl.req, &mut pending.stream.req);
            p.outfit = crate::clothes_cycle::PairOutfit::new(next.ptr, spec.display_name);
            old
        };
        p.peds = peds;
        p.names[actor] = spec.display_name;
        p.casting = None;
        self.synced[actor] = Some((pos, yaw));
        self.hidden[actor] = false;
        let strip = p.stripped;
        skeleton::advance_pair(i, p.elapsed, 0.0, transforms, p.bend);
        drop(play);

        if let Some(old) = old {
            unsafe { retire_cast(old, true) };
        }
        unsafe { pending.stream.req.release_locked() };
        if strip != StripLevel::None {
            undress::request_strip_no_lock(next.ptr, strip, actor == 1);
        }
        if let Some(r) = unsafe { entity_to_ref16_locked(next.ptr) } {
            crate::club_dancers::restore_pair_visibility(next.ptr, next.handle, r.0);
        }
        crate::scene_toast("CAST", spec.display_name, 2.5);
        crate::hud::note_editor_input(crate::now_ms());
        true
    }

    // Stop only this pair and place them on separate ground before restoring collision.
    unsafe fn end_pair(&mut self, world: bool) {
        unsafe { self.cancel_cast(world) };
        let i = self.stream.slot;
        if self.phase == Phase::Playing {
            if let Ok(mut play) = PLAY.lock() {
                if let Some(p) = play[i].take() {
                    if world {
                        self.anchor = probe_floor_stand_pos(p.anchor.x, p.anchor.y, p.anchor.z).unwrap_or(p.origin.0);
                    }
                    self.yaw = p.yaw;
                }
            }
            for n in 0..2 {
                skeleton::clear_solo(skeleton::pair_base(i) + n);
            }
            cut_voice(i);
        }
        WAITING[i].store(false, Ordering::Release);
        WOMEN[i].store(0, Ordering::Release);
        STILL[i].store(false, Ordering::Release);

        for (n, ped) in [Some(self.girl), self.man].into_iter().enumerate() {
            let Some(p) = ped else { continue };
            if !world || !p.valid() {
                undress::forget_ped(p.ptr);
                continue;
            }
            if self.phase == Phase::Playing {
                let at = if n == 0 {
                    self.anchor
                } else {
                    let side = self.anchor.add(Vec3::new(1.1, 0., 0.).rotate_z(self.yaw));
                    spot_in_room_of(side, self.anchor, p.handle)
                };
                undress::request_restore_ped(p.ptr);
                unsafe {
                    set_entity_coords_locked(p.ptr, at, self.yaw);
                    rva::set_entity_collision_locked(p.ptr, true);
                }
            }
            unsafe { rva::freeze_entity_locked(p.ptr, false) };
        }
    }

    unsafe fn release(&mut self, now: u64, player: Vec3, rng: &mut u64) {
        if self.phase == Phase::Following {
            self.anchor = entity_world_pos(self.girl.ptr).unwrap_or(player);
        }
        unsafe { self.end_pair(true) };
        let Some(m) = self.man else { return };
        self.goal = nearby_stand(self.anchor, next_rand(rng), [2.7, 4.0])
            .or_else(|| nearby_stand(self.anchor, next_rand(rng), [1.6, 2.7]))
            .unwrap_or_else(|| entity_world_pos(m.ptr).unwrap_or(self.anchor));
        self.phase = Phase::Leaving(now + 8000);
        unsafe {
            clear_ped_tasks_immediately_locked(m.ptr);
            task_follow_nav_mesh_to_coord_locked(m.ptr, self.goal, 1.0, 8000, 0.4, yaw_towards(self.goal, player));
        }
        tracing::info!("intimacy[pair]: slot {} released, guest leaving", self.stream.slot);
    }

    unsafe fn dispose(mut self, world: bool) {
        let i = self.stream.slot;
        if self.phase.paired() {
            unsafe { self.end_pair(world) }
        }
        STILL[i].store(false, Ordering::Release);
        MEN[i].store(0, Ordering::Release);
        if let Some(m) = self.man {
            undress::clear_ped_nude_profile(m.ptr);
            undress::forget_ped(m.ptr);
            if world && m.valid() {
                unsafe {
                    rva::freeze_entity_locked(m.ptr, false);
                    clear_ped_tasks_immediately_locked(m.ptr);
                    queue_destroy_entity_locked(m.ptr);
                }
            }
        }
        unsafe { self.stream.req.release_locked() };
    }
}

unsafe fn retire_cast(ped: Ped, world: bool) {
    undress::forget_ped(ped.ptr);
    undress::clear_ped_nude_profile(ped.ptr);
    crate::partner_swap::forget_look(ped.ptr);
    if world && ped.valid() {
        unsafe { queue_destroy_entity_locked(ped.ptr) };
    }
}

fn channel(slot: usize) -> u8 {
    (MAX_GIRLS + 2 + slot) as u8
}
fn cut_voice(slot: usize) {
    scene_sfx::stop_once_channel(channel(slot));
    crate::face::solo_vocal(skeleton::pair_base(slot) + 1, 0, 0, false);
}

#[derive(Default, Clone, Copy)]
struct Alignment {
    root: [(Vec3, f32); 2],
    adjustment: [(Vec3, f32); 2],
    lift: f32,
}
impl Alignment {
    fn world(self, anchor: Vec3, yaw: f32) -> [(Vec3, f32); 2] {
        std::array::from_fn(|i| {
            let (base, angle) = self.root[i];
            let (shift, turn) = self.adjustment[i];
            (
                anchor.add(base.add(shift).rotate_z(yaw)).add(Vec3::new(0., 0., self.lift)),
                yaw + angle + turn,
            )
        })
    }
}

// Use real pack indices, even in All Animations. The main scene can rebuild the synthetic
// merged pack while other scenes keep playing, without invalidating their stage numbers.
fn select(
    packs: &[pack::AnimPack],
    current: Option<(usize, usize)>,
    all: bool,
    delta: isize,
    jump: bool,
) -> Option<(usize, usize)> {
    let list: Vec<_> = packs
        .iter()
        .enumerate()
        .filter(|(_, p)| p.id != pack::ALL_PACK_ID && !p.stages.is_empty() && (all || crate::pack_matches_anchor(p, None)))
        .map(|(i, _)| i)
        .collect();
    let first = *list.first()?;
    let Some((pack, stage)) = current else {
        let pref = crate::SELECTED_PACK.load(Ordering::Relaxed);
        let id = if !all && list.contains(&pref) {
            pref
        } else {
            list.iter()
                .copied()
                .find(|&i| crate::pack_matches_anchor(&packs[i], None))
                .unwrap_or(first)
        };
        return Some((id, 0));
    };
    let Some(at) = list.iter().position(|&i| i == pack) else {
        return Some((first, 0));
    };
    if !jump {
        let dest = stage as isize + delta;
        if (0..packs[pack].stages.len() as isize).contains(&dest) {
            return Some((pack, dest as usize));
        }
    }
    let next = list[(at as isize + delta).rem_euclid(list.len() as isize) as usize];
    Some((next, if jump || delta > 0 { 0 } else { packs[next].stages.len() - 1 }))
}

struct Playback {
    names: [&'static str; 2],
    outfit: crate::clothes_cycle::PairOutfit,
    bend: f32,
    last_clip: String,
    stage_label: String,
    stage_total: usize,
    slot: usize,
    peds: [usize; 2],
    origin: (Vec3, f32),
    anchor: Vec3,
    yaw: f32,
    align: Alignment,
    target: usize,
    current: Option<(usize, usize)>,
    label: String,
    voice: Option<usize>,
    mood: usize,
    speed: f32,
    elapsed: f32,
    age: u64,
    next_voice: u64,
    next_peak: Option<u64>,
    peak: Option<(u64, u64, bool)>,
    hold: u64,
    rng: u64,
    silent: bool,
    audio_gain: f32,
    casting: Option<usize>,
    stripped: StripLevel,
}
impl Playback {
    fn start(slot: usize, peds: [usize; 2], pos: Vec3, yaw: f32, seed: u32, names: [&'static str; 2]) -> Option<Self> {
        let mut p = Self {
            names,
            outfit: crate::clothes_cycle::PairOutfit::new(peds[1], names[1]),
            bend: 0.,
            stage_label: String::new(),
            stage_total: 0,
            last_clip: String::new(),
            slot,
            peds,
            origin: (pos, yaw),
            anchor: pos,
            yaw,
            align: Alignment::default(),
            target: 2,
            current: None,
            label: String::new(),
            voice: voice_pack::pair_voice(None, slot, false).0,
            mood: 0,
            speed: 1.,
            elapsed: 0.,
            age: 0,
            next_voice: 0,
            next_peak: None,
            peak: None,
            hold: 0,
            rng: seed as u64,
            silent: false,
            audio_gain: 0.0,
            casting: None,
            stripped: StripLevel::None,
        };
        p.change(0, false)?;
        Some(p)
    }
    fn transforms(&self) -> [(Vec3, f32); 2] {
        self.align.world(self.anchor, self.yaw)
    }

    fn change(&mut self, delta: isize, jump: bool) -> Option<()> {
        let packs = crate::packs().lock().ok()?;
        let (i, j) = select(
            &packs,
            self.current,
            crate::ALL_ANIMATIONS.load(Ordering::Relaxed),
            delta,
            jump,
        )?;
        let stage = &packs.get(i)?.stages[j];
        let clips = stage.clip.actors.get(..2)?;
        let mut align = self.align;
        align.root = std::array::from_fn(|n| (clips[n].root_offset, clips[n].root_yaw));
        align.lift = skeleton::compute_stage_floor_lift_z(clips);
        if !skeleton::install_pair(self.slot, self.peds, stage, align.world(self.anchor, self.yaw)) {
            return None;
        }
        crate::face::pair_stage(self.slot, stage);
        self.align = align;
        self.current = Some((i, j));
        self.stage_label = stage.label.clone();
        self.stage_total = packs[i].stages.len();
        self.label = format!("{} / {}", packs[i].name, stage.label);
        self.speed = stage.default_speed;
        self.mood = crate::audio::VocalMood::classify(&stage.id, &stage.label, stage.oral_mouth_open).for_her_voice(
            stage.oral_role,
            &stage.id,
            &stage.label,
        ) as usize;
        let level = stage.strip;
        drop(packs);
        if crate::AUTO_UNDRESS.load(Ordering::Relaxed)
            && level != StripLevel::None
            && self.stripped != level
            && self.stripped != StripLevel::Full
        {
            undress::request_strip_no_lock(self.peds[0], level, false);
            undress::request_strip_no_lock(self.peds[1], level, true);
            self.stripped = level;
        }
        self.elapsed = 0.;
        self.age = 0;
        self.next_voice = 900;
        self.next_peak = None;
        self.peak = None;
        cut_voice(self.slot);
        Some(())
    }
    fn describe(&self) {
        if crate::hud::enabled() {
            crate::hud::note_editor_input(crate::now_ms());
            return;
        }
        let name = voice_pack::pair_voice(self.voice, self.slot, false).1;
        undress::request_toast(
            "EDIT INTIMACY",
            &format!("{} | {} | {:.1}x", self.label, name, self.speed),
            3.,
        );
    }

    fn speak(&mut self, now: u64, speed: f32, peak: Option<bool>) -> Option<u64> {
        if self.silent || self.audio_gain <= 0.0 {
            return None;
        }
        self.voice = voice_pack::pair_voice(self.voice, self.slot, false).0;
        let path = voice_pack::pair_clip(self.voice?, self.mood, speed, peak)?;
        let ms = voice_pack::clip_duration_ms(&path)
            .filter(|&x| x > 0)
            .unwrap_or(3000)
            .min(climax::MAX_TOTAL_MS);
        let gain = moan_gain(voice_pack::volume_pct(), voice_pack::extra_volume_pct(), self.audio_gain);
        self.last_clip = voice_pack::relative_clip_name(&path);
        scene_sfx::play_once_file(channel(self.slot), path, gain, 1.);
        crate::face::solo_vocal(skeleton::pair_base(self.slot) + 1, now, ms, peak.is_some());
        Some(ms)
    }
    fn climax(&mut self, now: u64, long: bool) {
        if self.peak.is_some() {
            return;
        }
        if let Some(wait) = climax::seconds_until_available(self.age) {
            undress::request_toast("VISF+", &format!("Ready in {wait} s"), 2.);
            return;
        }
        cut_voice(self.slot);
        let clip = self.speak(now, self.speed, Some(long));
        let duration = if long {
            climax::total_for_long_clip(clip)
        } else {
            climax::total_for_clip(clip)
        };
        self.peak = Some((self.age, duration, long));
        self.next_voice = self.age + duration + 1000;
        self.next_peak = None;
    }
    fn advance(&mut self, now: u64, dt: f32, silent: bool, audio_gain: f32) {
        if silent {
            if !self.silent {
                cut_voice(self.slot);
            }
            self.silent = true;
            return;
        }
        self.silent = false;
        if audio_gain == 0.0 && self.audio_gain > 0.0 {
            cut_voice(self.slot);
        } else if audio_gain > 0.0 && self.audio_gain == 0.0 && self.peak.is_none() {
            self.next_voice = self.age;
        }
        self.audio_gain = audio_gain;
        self.outfit
            .tick(now, EDIT.load(Ordering::Acquire) == self.slot && !crate::is_scene_active());
        self.age += (dt * 1000.).round() as u64;
        let interval = voice_pack::extra_orgasm_interval_ms(voice_pack::extra_orgasm_level());
        if let Some((start, total, _)) = self.peak {
            if self.age - start >= total {
                self.peak = None;
            }
        }
        if self.peak.is_none() {
            match interval {
                None => self.next_peak = None,
                Some(iv) if self.next_peak.is_none() => {
                    self.next_peak = Some(self.age + orgasm_delay_ms(iv, next_rand(&mut self.rng)).max(climax::UNLOCK_AFTER_MS))
                }
                _ if self.next_peak.is_some_and(|t| self.age >= t) => self.climax(now, false),
                _ => {}
            }
            if self.age >= self.next_voice {
                self.next_voice =
                    self.age + self.speak(now, self.speed, None).unwrap_or(4000) + 350 + next_rand(&mut self.rng) as u64 % 900;
            }
        }
        let speed = self.peak.map_or(self.speed, |(start, total, long)| {
            climax::speed_at_of(self.age - start, self.speed, total, long)
        });
        self.elapsed += dt * speed;
        crate::face::pair_time(self.slot, self.elapsed, speed);
        skeleton::advance_pair(self.slot, self.elapsed, dt, self.transforms(), self.bend);
    }
}

pub fn tick(now: u64, dt: f32, silent: bool) {
    if !RUNNING.load(Ordering::Acquire) {
        return;
    }
    let cam = crate::camera::last_cam_pos();
    let player = local_player_ped().and_then(entity_world_pos);
    let distance_volume = crate::listener::enabled();
    if let Ok(mut play) = PLAY.try_lock() {
        for p in play.iter_mut().flatten() {
            let gain = audio_at(p.transforms()[1].0, cam, player, distance_volume).1;
            p.advance(now, dt, silent, gain);
        }
    }
}

pub fn editor_hud() -> Option<crate::hud::PairInfo> {
    use crate::hud::{AudioInfo, OrgasmState, PairInfo, SceneInfo};
    let slot = EDIT.load(Ordering::Acquire);
    if slot >= MAX_GIRLS || crate::is_scene_active() {
        return None;
    }
    let play = PLAY.try_lock().ok()?;
    let p = play[slot].as_ref()?;
    let orgasm = if let Some((start, total, long)) = p.peak {
        let elapsed = p.age.saturating_sub(start);
        OrgasmState::Active {
            phase: climax::phase_at_of(elapsed, total, long),
            progress: elapsed as f32 / total.max(1) as f32,
        }
    } else if p.age < climax::UNLOCK_AFTER_MS {
        OrgasmState::Locked {
            remaining_ms: (climax::UNLOCK_AFTER_MS - p.age).div_ceil(250) * 250,
        }
    } else {
        OrgasmState::Ready
    };
    let distance_volume = crate::listener::enabled();
    let (dist, gain) = audio_at(
        p.transforms()[1].0,
        crate::camera::last_cam_pos(),
        local_player_ped().and_then(entity_world_pos),
        distance_volume,
    );
    let distance = dist
        .filter(|_| distance_volume || gain < 1.0)
        .map(|d| ((d * 2.).round() / 2., (gain * 100.).round() as u32));
    Some(PairInfo {
        scene: SceneInfo {
            stage_label: p.stage_label.clone(),
            stage_idx: p.current?.1,
            stage_total: p.stage_total,
            speed: p.speed,
            girl: p.names[1].into(),
            girl_changing: p.casting == Some(1),
            outfit: p.outfit.rows(),
        },
        voice: voice_pack::pair_voice(p.voice, slot, false).1,
        orgasm,
        bend: p.bend,
        man: p.names[0],
        man_changing: p.casting == Some(0),
        target: ["Man", "Dancer", "Both"][p.target],
        audio: AudioInfo {
            sound: String::new(),
            sound_pct: None,
            distance,
            voice_pct: voice_pack::volume_pct() * voice_pack::extra_volume_pct() / 100,
            files: Some((p.last_clip.clone(), None)),
        },
    })
}

pub fn controls(
    now: u64,
    dt: f32,
    pad: &crate::gamepad::PadState,
    binds: &crate::keybinds::Bindings,
    kb: impl Fn(crate::keybinds::Action) -> bool,
    pressed: impl Fn(crate::keybinds::PadAction) -> bool,
) {
    use crate::{
        gamepad::*,
        keybinds::{Action as K, PadAction as P},
    };
    let slot = EDIT.load(Ordering::Acquire);
    if slot >= MAX_GIRLS || crate::is_scene_active() {
        return;
    }
    if kb(K::EndScene) || pressed(P::EndScene) {
        request(false, false, true);
        return;
    }
    let change = if kb(K::NextGirl) || pressed(P::NextGirl) {
        Some(Action::ChangeWoman)
    } else if kb(K::NextExtras) || pressed(P::NextExtras) {
        Some(Action::ChangeMan)
    } else {
        None
    };
    if let Some(action) = change {
        if let Ok(mut ui) = UI.lock() {
            if let Some(target) = ui.shown.filter(|target| target.slot == slot && target.action == Action::Exit) {
                ui.request = Some(Target { action, ..target });
            }
        }
        crate::hud::note_editor_input(now);
        return;
    }
    let Ok(mut play) = PLAY.lock() else { return };
    let Some(p) = &mut play[slot] else { return };
    if EDIT.load(Ordering::Acquire) != slot || crate::is_scene_active() {
        return;
    }
    for (cat, key, button) in crate::CLOTHES_BINDS {
        let tapped = p.casting != Some(1) && (kb(key) || pressed(button));
        if tapped {
            crate::hud::note_editor_input(now);
        }
        p.outfit.input(cat, tapped, now);
    }
    for (key, button, delta) in [(K::ErectDown, P::ErectDown, -5.), (K::ErectUp, P::ErectUp, 5.)] {
        let binding = binds.pair_angle(button);
        if kb(key) || pad.bind_pressed_ex(binding.modifier, binding.button, binds.scene_used_pad_modifiers()) {
            crate::hud::note_editor_input(now);
            p.bend = skeleton::stepped_bend(p.bend, delta);
            if !crate::hud::enabled() {
                crate::scene_toast("ANGLE", &format!("{:+.0}°", p.bend), 2.);
            }
            break;
        }
    }
    let step = if kb(K::NextStage) || (!binds.pad_taken_by_girl_change(P::NextStage) && pressed(P::NextStage)) {
        Some((1, false))
    } else if kb(K::PrevStage) || (!binds.pad_taken_by_girl_change(P::PrevStage) && pressed(P::PrevStage)) {
        Some((-1, false))
    } else if kb(K::NextPack) || pressed(P::NextPack) {
        Some((1, true))
    } else if kb(K::PrevPack) || pressed(P::PrevPack) {
        Some((-1, true))
    } else {
        None
    };
    if let Some((delta, jump)) = step {
        if p.change(delta, jump).is_some() {
            p.describe()
        } else {
            undress::request_toast("VISF+", "Position unavailable", 2.);
        }
    }
    if kb(K::CycleVoice) || pressed(P::CycleVoice) {
        p.voice = voice_pack::pair_voice(p.voice, slot, true).0;
        cut_voice(slot);
        p.next_voice = p.age;
        p.describe();
    }
    let delta = if kb(K::SpeedUp) || pressed(P::SpeedUp) {
        0.2
    } else if kb(K::SpeedDown) || pressed(P::SpeedDown) {
        -0.2
    } else if kb(K::SpeedFineUp) {
        0.1
    } else if kb(K::SpeedFineDown) {
        -0.1
    } else {
        0.
    };
    if delta != 0. {
        p.speed = crate::stepped_speed(p.speed, delta);
        p.describe();
    }
    let bind = binds.get_pad(P::LongOrgasm);
    let (fire, hold) = crate::hold_step(bind.button != 0 && pad.held(bind.modifier | bind.button), p.hold, now);
    p.hold = hold;
    let long = fire || kb(K::LongOrgasm);
    if long || kb(K::Orgasm) || pressed(P::Orgasm) {
        p.climax(now, long);
    }
    let mv = binds.move_mod_mask();
    if kb(K::NudgeTarget) || (mv != 0 && pad.bind_pressed_ex(mv, BTN_RTHUMB, 0)) {
        p.target = (p.target + 2) % 3;
        undress::request_toast("POSITION", ["Man", "Dancer", "Whole Scene (Both)"][p.target], 2.);
    }
    let whole = p.target == 2;
    if kb(K::NudgeReset) || pressed(P::ResetPos) {
        if whole {
            (p.anchor, p.yaw) = p.origin;
        } else {
            p.align.adjustment[p.target] = Default::default();
        }
        undress::request_toast("POSITION", "Position reset", 2.);
        return;
    }
    let (right, forward) = crate::camera::horizontal_basis();
    let world = |x: f32, y: f32, z: f32| right.scale(x).add(forward.scale(y)).add(Vec3::new(0., 0., z));
    let axis = |a, b| {
        if a {
            1.
        } else if b {
            -1.
        } else {
            0.
        }
    };
    let n = Vec3::new(
        axis(kb(K::NudgeRight), kb(K::NudgeLeft)),
        axis(kb(K::NudgeForward), kb(K::NudgeBack)),
        axis(kb(K::NudgeUp), kb(K::NudgeDown)),
    )
    .scale(if whole { 0.05 } else { 0.02 });
    let mut d = if whole { world(n.x, n.y, n.z) } else { n };
    let mut turn = axis(kb(K::NudgeRotLeft), kb(K::NudgeRotRight)) * 15f32.to_radians();
    if mv != 0 && pad.connected() && pad.held(mv) {
        let (lx, ly) = pad.left_stick();
        let (rx, ry) = pad.right_stick();
        let z = if ry != 0. {
            ry
        } else {
            axis(pad.held(BTN_DPAD_UP), pad.held(BTN_DPAD_DOWN))
        };
        let r = if rx != 0. {
            -rx
        } else {
            axis(pad.held(BTN_DPAD_LEFT), pad.held(BTN_DPAD_RIGHT))
        };
        let (xy, v, w) = if whole { (1.10, 0.85, 1.65) } else { (0.38, 0.30, 1.20) };
        let shift = world(lx * xy * dt, ly * xy * dt, z * v * dt);
        d = d.add(if whole { shift } else { shift.rotate_z(-p.yaw) });
        turn += r * w * dt;
    }
    if d != Vec3::ZERO || turn != 0. {
        crate::hud::note_editor_input(now);
    }
    if whole {
        p.anchor = p.anchor.add(d);
        p.yaw += turn;
    } else {
        let (off, yaw) = &mut p.align.adjustment[p.target];
        *off = off.add(d);
        *yaw += turn;
    }
}
