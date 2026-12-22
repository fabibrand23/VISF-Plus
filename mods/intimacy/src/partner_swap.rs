//! Partner swap (VISF Teleport Edition): during a scene, a key combo turns the woman into another
//! girl of the Fappages roster (since v2.6.2 the 16 women the player picked, Vicki among them)
//! or into Lucia, without leaving the scene. Since v1.0.3 the next girl is a RANDOM one;
//! since v2.4.0 the girls come like cards from a shuffled deck: every girl of the roster once, in
//! a random order, and only then the deck is shuffled again (`pick_from_bag`), so the same girl
//! does not come up twice shortly after another.
//! Since v1.0.5 there are two binds: one changes only the scene's woman (`Who::Partner`), the
//! other only the extra girls next to the scene (`Who::Extras`), each into a random girl of her
//! own.
//!
//! A ped stays where it is; it is dressed in the other character's whole look, exactly the way the
//! `undress-wardrobe` character swap dresses Lucia / Jason in another character (`swap/wears.rs`):
//! 1. the look's files are asked for onto her model (`RVA_LOAD_LOOK`, main thread),
//! 2. the game dresses her in the look (`RVA_DRESS_LOOK` mode 2, main thread), asked again while
//!    the files are not in,
//! 3. what the scene had taken off the previous look is forgotten, the new girl's skin-tone pieces
//!    are registered, and she is stripped to the scene's level again.
//!
//! The steps run from the frame thread (`tick`), one at a time, with timeouts; a failure leaves her
//! as she is and says so in the HUD. The game answers one dress request at a time, so several
//! extra girls are changed one after the other (about 2.5 s each).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};

use crate::pack::StripLevel;
use crate::rva::DressResult;
use crate::undress::FemaleNudeProfile;

/// The look's files are asked for again this often while they are not in.
const REASK_MS: u64 = 1_000;
/// The first dress attempt comes this long after the files were asked for, even if they do not
/// report as loaded yet; then every `RETRY_MS`, for at most `TIMEOUT_MS`.
const FIRST_TRY_MS: u64 = 750;
const RETRY_MS: u64 = 250;
const TIMEOUT_MS: u64 = 20_000;
/// After the game took the look: time for it to go on before she is stripped again.
const SETTLE_MS: u64 = 1_100;
/// After the skin-tone pieces were asked for: time before they are put on.
const TONE_MS: u64 = 500;
/// Lucia's story pieces (hair, tattoos, clothes) were asked for: at least this long, at most
/// that long, until the game has put them on; then she is undressed like any other girl.
const STORY_MIN_MS: u64 = 400;
const STORY_TIMEOUT_MS: u64 = 4_000;

#[derive(Clone, Copy)]
pub struct Girl {
    pub name: &'static str,
    pub model_key: u64,
    pub outfit_id: Option<u32>,
    pub look_idx: Option<u32>,
    pub profile: FemaleNudeProfile,
}

/// Which women one press changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// Only the scene's woman.
    Partner,
    /// Only the extra girls next to the scene.
    Extras,
}

/// Lucia's place in the list: her ad, the last of the Fappages roster. Her look is her own
/// default look (look 0 of her model), the one the character swap of `undress-wardrobe` gives
/// her back, with her own skin pieces.
pub const LUCIA_IDX: usize = crate::fappages::LUCIA_AD_IDX;

/// The girls to choose from: the whole Fappages roster (Vicki and Lucia are two of them).
pub fn roster_len() -> usize {
    crate::fappages::AD_COUNT
}

pub fn girl(idx: usize) -> Girl {
    let ad = &crate::fappages::FAPPAGES_ADS[idx % roster_len()];
    Girl { name: ad.display_name, model_key: ad.model_key, outfit_id: ad.outfit_id, look_idx: ad.look_idx, profile: ad.nude_profile }
}

/// Pure: the women one press changes, in order: `(ped, is she the scene's woman, her own name)`.
/// `live` tells whether a ped still exists.
pub fn batch_of(
    who: Who,
    actor1: usize,
    own_name: &'static str,
    extras: &[(usize, &'static str)],
    live: impl Fn(usize) -> bool,
) -> Vec<(usize, bool, &'static str)> {
    match who {
        Who::Partner if live(actor1) => vec![(actor1, true, own_name)],
        Who::Partner => Vec::new(),
        Who::Extras => extras.iter().filter(|(ped, _)| *ped != actor1 && live(*ped)).map(|&(ped, name)| (ped, false, name)).collect(),
    }
}

/// Pure: the roster index of the girl called `name` (her own look), if she is on the roster.
pub fn roster_index_of(name: &str) -> Option<usize> {
    (0..roster_len()).find(|&i| girl(i).name.eq_ignore_ascii_case(name))
}

/// Pure: a random next girl out of `len`: never the one she looks like now (`current`), only
/// one the game can dress her as (`available`), and one no other woman of the scene looks like
/// (`taken`) as long as there is such a girl. `None` if no other girl is available at all.
pub fn pick_random_girl(len: usize, current: Option<usize>, taken: &[usize], available: impl Fn(usize) -> bool, roll: u64) -> Option<usize> {
    let others: Vec<usize> = (0..len).filter(|&i| Some(i) != current && available(i)).collect();
    let free: Vec<usize> = others.iter().copied().filter(|i| !taken.contains(i)).collect();
    let pool = if free.is_empty() { others } else { free };
    (!pool.is_empty()).then(|| pool[(roll % pool.len() as u64) as usize])
}

/// Pure: the next girl from the bag (the girls not shown yet since it was last filled): a random
/// one of those that are not `current`, that the game can dress her as (`available`) and that no
/// other woman of the scene looks like (`taken`; ignored if nobody else is left in the bag). She
/// is taken out of the bag. When the bag has nobody to give, it is filled again with every girl
/// of `len` but `current` (who was just seen) and the pick is repeated. `None` if no other girl
/// is available at all.
pub fn pick_from_bag(bag: &mut Vec<usize>, len: usize, current: Option<usize>, taken: &[usize], available: impl Fn(usize) -> bool, roll: u64) -> Option<usize> {
    let choose = |bag: &mut Vec<usize>| -> Option<usize> {
        let fit: Vec<usize> = bag.iter().copied().filter(|&i| i < len && Some(i) != current && available(i)).collect();
        let free: Vec<usize> = fit.iter().copied().filter(|i| !taken.contains(i)).collect();
        let pool = if free.is_empty() { fit } else { free };
        let i = *pool.get((roll % pool.len().max(1) as u64) as usize)?;
        bag.retain(|&b| b != i);
        Some(i)
    };
    if let Some(i) = choose(bag) {
        return Some(i);
    }
    // Everybody was shown (or nobody left in it fits): a new round.
    *bag = (0..len).filter(|&i| Some(i) != current).collect();
    choose(bag)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Files asked for; waiting to dress.
    Loading,
    /// Dress asked for on the main thread; waiting for its answer.
    Dressing,
    /// The game took the look; it is going on.
    Settling,
    /// Lucia only: the pieces of her story look were asked for on top of her default look.
    Story,
    /// The new skin-tone pieces were asked for.
    Toning,
}

struct Job {
    ped: usize,
    /// The scene's woman (`true`) or an extra girl next to it.
    partner: bool,
    idx: usize,
    look: [u8; 12],
    target_model: u32,
    strip: StripLevel,
    stage: Stage,
    started_ms: u64,
    stage_ms: u64,
    asked_ms: u64,
    /// Lucia's story look: the items asked for on top of the default look.
    story_adds: Vec<u32>,
}

/// One woman waiting for her change: the ped, is she the scene's woman, her own name, and the
/// girl she is to become (`None` = a random one).
#[derive(Clone, Copy)]
struct Waiting {
    ped: usize,
    partner: bool,
    own_name: &'static str,
    strip: StripLevel,
    want: Option<usize>,
}

/// Pure: the girl a woman turns into. `want` = a girl picked with her own key: she, unless the
/// woman is her already (`Err(true)`) or the game cannot dress her so (`Err(false)`). No wish: a
/// random other girl (`Err(false)` if there is none).
pub fn pick_girl(
    want: Option<usize>,
    len: usize,
    current: Option<usize>,
    taken: &[usize],
    available: impl Fn(usize) -> bool,
    roll: u64,
) -> Result<usize, bool> {
    match want {
        Some(i) if current == Some(i) => Err(true),
        Some(i) if i < len && available(i) => Ok(i),
        Some(_) => Err(false),
        None => pick_random_girl(len, current, taken, available, roll).ok_or(false),
    }
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static QUEUE: Mutex<VecDeque<Waiting>> = Mutex::new(VecDeque::new());
/// Which roster girl each changed ped looks like: `(ped, roster index)`.
static LOOKS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
/// How many extra girls the running batch changes (for the message at its end).
static BATCH_EXTRAS: AtomicUsize = AtomicUsize::new(0);
static RNG: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
/// The girls not shown yet in the running round (`pick_from_bag`); it lasts across scenes.
static BAG: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// Roster index the scene's woman currently looks like (`-1` = her own look), and her ped.
static CURRENT: AtomicI32 = AtomicI32::new(-1);
static CURRENT_PED: AtomicUsize = AtomicUsize::new(0);
/// Set after the game build turned out not to have the dress routines: the feature stays off.
static UNSUPPORTED: AtomicBool = AtomicBool::new(false);

fn next_roll(now_ms: u64) -> u64 {
    let mut x = RNG.load(Ordering::Relaxed) ^ now_ms.wrapping_mul(0x2545_F491_4F6C_DD1D);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    RNG.store(x, Ordering::Relaxed);
    x >> 11
}

/// What the HUD shows: `(name, changing right now)`.
pub fn status(actor1: usize) -> (String, bool) {
    let changing = JOB.lock().ok().and_then(|j| j.as_ref().filter(|job| job.partner).map(|job| job.idx));
    if let Some(idx) = changing {
        return (girl(idx).name.to_owned(), true);
    }
    let idx = CURRENT.load(Ordering::Relaxed);
    if idx >= 0 && CURRENT_PED.load(Ordering::Relaxed) == actor1 {
        (girl(idx as usize).name.to_owned(), false)
    } else {
        ("Original".to_owned(), false)
    }
}

/// The roster woman `ped` was turned into, if she was.
pub fn turned_into(ped: usize) -> Option<&'static str> {
    LOOKS.lock().ok()?.iter().find(|(p, _)| *p == ped).map(|(_, i)| girl(*i).name)
}

/// A new ped appeared at this address: what an earlier one there looked like is forgotten.
pub fn forget_look(ped: usize) {
    if let Ok(mut looks) = LOOKS.lock() {
        looks.retain(|(p, _)| *p != ped);
    }
    if CURRENT_PED.compare_exchange(ped, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        CURRENT.store(-1, Ordering::Relaxed);
    }
}

fn drop_all_work() {
    if let Ok(mut job) = JOB.lock() {
        *job = None;
    }
    if let Ok(mut q) = QUEUE.lock() {
        q.clear();
    }
    BATCH_EXTRAS.store(0, Ordering::Relaxed);
}

/// Scene start: a different woman than last time starts with her own look.
pub fn on_scene_start(actor1: usize) {
    if CURRENT_PED.swap(actor1, Ordering::Relaxed) != actor1 {
        CURRENT.store(-1, Ordering::Relaxed);
    }
    drop_all_work();
    // Peds that are gone keep no look (their addresses are used again by other peds).
    if let Ok(mut looks) = LOOKS.lock() {
        looks.retain(|(ped, _)| crate::rva::is_ped_live(*ped));
    }
}

/// Scene end: changes in progress and waiting are dropped (a look request itself is harmless).
pub fn on_scene_stop() {
    drop_all_work();
}

fn say(body: &str) {
    crate::undress::request_toast("GIRL", body, 3.5);
}

/// The 12-byte look key of roster girl `g` (a look of her own model).
pub(crate) fn look_of(g: &Girl) -> Option<[u8; 12]> {
    let (model_idx, _) = crate::rva::lookup_model(g.model_key)?;
    g.outfit_id
        .and_then(|oid| crate::rva::find_model_look_by_outfit(model_idx, oid))
        .or_else(|| g.look_idx.and_then(|i| crate::rva::model_look_by_index(model_idx, i)))
}

/// Starts the change of the next waiting woman. `true` if a job is running afterwards.
fn start_next(slot: &mut Option<Job>, now_ms: u64) -> bool {
    loop {
        let Some(w) = QUEUE.lock().ok().and_then(|mut q| q.pop_front()) else { return false };
        if !crate::rva::is_ped_live(w.ped) {
            continue;
        }
        let Some(target_model) = crate::rva::ped_model_number(w.ped) else {
            if w.partner {
                say("Could not read her model - she stays as she is.");
            }
            continue;
        };
        let looks = LOOKS.lock().map(|l| l.clone()).unwrap_or_default();
        // Who she looks like now: the girl of her last change, else herself if she is on the roster.
        let current = looks.iter().find(|(p, _)| *p == w.ped).map(|(_, i)| *i).or_else(|| roster_index_of(w.own_name));
        // The other women of the scene: no two of them the same girl.
        let taken: Vec<usize> = looks.iter().filter(|(p, _)| *p != w.ped).map(|(_, i)| *i).collect();
        let available = |i: usize| look_of(&girl(i)).is_some();
        let roll = next_roll(now_ms);
        let picked = match (w.want, BAG.lock()) {
            // No wish: the next card of the shuffled deck.
            (None, Ok(mut bag)) => pick_from_bag(&mut bag, roster_len(), current, &taken, available, roll).ok_or(false),
            (want, bag) => {
                let p = pick_girl(want, roster_len(), current, &taken, available, roll);
                // A girl chosen directly (Lucia, Vicki) was seen too: she leaves this round.
                if let (Ok(i), Ok(mut bag)) = (p, bag) {
                    bag.retain(|&b| b != i);
                }
                p
            }
        };
        let Some((idx, look)) = picked.ok().and_then(|i| look_of(&girl(i)).map(|l| (i, l))) else {
            if w.partner {
                match (w.want, picked) {
                    (Some(i), Err(true)) => say(&format!("She is {} already.", girl(i).name)),
                    (Some(i), _) => say(&format!("{} is not available right now.", girl(i).name)),
                    (None, _) => say("No other girl is available right now."),
                }
            }
            continue;
        };
        // The character swap of `undress-wardrobe` must not take her for a lead in the wrong
        // body and dress her back (a booked Lucia who is turned into another girl).
        crate::lucia_look::leave_alone(w.ped);
        crate::undress::request_preload_look(target_model, look);
        *slot = Some(Job {
            ped: w.ped,
            partner: w.partner,
            idx,
            look,
            target_model,
            strip: w.strip,
            stage: Stage::Loading,
            started_ms: now_ms,
            stage_ms: now_ms,
            asked_ms: now_ms,
            story_adds: Vec::new(),
        });
        tracing::info!(
            "intimacy[swap]: {} '{}' -> {} ({}/{}) requested onto model_idx={target_model}, look {:02x?}",
            if w.partner { "partner" } else { "extra girl" },
            w.own_name,
            girl(idx).name,
            idx + 1,
            roster_len(),
            &look[..4]
        );
        return true;
    }
}

/// Frame thread: one of the two "next girl" binds was pressed in a scene. `Who::Partner`: the
/// scene's woman (`actor1`, whose own name is `own_name`) turns into a random other girl;
/// `Who::Extras`: every extra girl next to the scene (`extras`: ped and name) does.
pub fn request_next(who: Who, actor1: usize, own_name: &'static str, extras: &[(usize, &'static str)], strip: StripLevel, now_ms: u64) {
    if UNSUPPORTED.load(Ordering::Relaxed) {
        say("Changing the girl is not available in this game version.");
        return;
    }
    let Ok(mut slot) = JOB.lock() else { return };
    if slot.is_some() || QUEUE.lock().is_ok_and(|q| !q.is_empty()) {
        return; // one batch at a time
    }
    let batch = batch_of(who, actor1, own_name, extras, crate::rva::is_ped_live);
    tracing::info!(
        "intimacy[swap]: {who:?} change asked for {} woman/women ({} next to the scene, {} on a pole)",
        batch.len(),
        extras.len(),
        extras.iter().filter(|(p, _)| crate::extra_girl::is_pole_dancer(*p)).count()
    );
    if batch.is_empty() {
        if who == Who::Extras {
            say("No extra girls next to the scene.");
        }
        return;
    }
    if let Ok(mut q) = QUEUE.lock() {
        BATCH_EXTRAS.store(batch.iter().filter(|(_, partner, _)| !partner).count(), Ordering::Relaxed);
        for (ped, partner, own_name) in batch {
            q.push_back(Waiting { ped, partner, own_name, strip, want: None });
        }
    }
    start_next(&mut slot, now_ms);
}

/// Frame thread: one of the direct keys was pressed in a scene. The scene's woman (`actor1`)
/// turns into the girl called `name` ("Lucia", "Vicki"); the girls around stay as they are.
pub fn request_girl(name: &str, actor1: usize, own_name: &'static str, strip: StripLevel, now_ms: u64) {
    if UNSUPPORTED.load(Ordering::Relaxed) {
        say("Changing the girl is not available in this game version.");
        return;
    }
    let Some(idx) = roster_index_of(name) else { return };
    let Ok(mut slot) = JOB.lock() else { return };
    if slot.is_some() || QUEUE.lock().is_ok_and(|q| !q.is_empty()) {
        say("Wait: a girl is changing right now.");
        return;
    }
    if !crate::rva::is_ped_live(actor1) {
        return;
    }
    if let Ok(mut q) = QUEUE.lock() {
        BATCH_EXTRAS.store(0, Ordering::Relaxed);
        q.push_back(Waiting { ped: actor1, partner: true, own_name, strip, want: Some(idx) });
    }
    start_next(&mut slot, now_ms);
}

/// The scene's woman is `job.idx` now as far as her look goes: her skin-tone pieces are asked for.
fn begin_toning(job: &mut Job, now_ms: u64) {
    // Her skin-tone pieces: the roster girl's profile (auto profiles read the new look).
    crate::undress::register_ped_nude_profile(job.ped, girl(job.idx).profile);
    crate::undress::request_preload_nude_files_again(job.ped);
    job.stage = Stage::Toning;
    job.stage_ms = now_ms;
}

/// Frame thread, every frame: advances a change in progress and starts the next waiting one.
/// `is_extra` tells whether a ped is (still) an extra girl of the running scene.
pub fn tick(now_ms: u64, scene_active: bool, actor1: usize, is_extra: impl Fn(usize) -> bool) {
    let Ok(mut slot) = JOB.lock() else { return };
    if !scene_active {
        *slot = None;
        if let Ok(mut q) = QUEUE.lock() {
            q.clear();
        }
        return;
    }
    if slot.is_none() {
        if !start_next(&mut slot, now_ms) {
            // The batch is through: say so once if extra girls were part of it.
            let n = BATCH_EXTRAS.swap(0, Ordering::Relaxed);
            if n > 0 {
                say(if n == 1 { "The girl next to you changed." } else { "The girls around you changed." });
            }
        }
        return;
    }
    let Some(job) = slot.as_mut() else { return };
    let still_hers = if job.partner { job.ped == actor1 } else { is_extra(job.ped) };
    if !still_hers || !crate::rva::is_ped_live(job.ped) {
        *slot = None;
        return;
    }
    let name = girl(job.idx).name;
    match job.stage {
        Stage::Loading => {
            // The main thread answers with the resolved key once it asked for the files.
            if let Some((resolved, _)) = crate::undress::take_preloaded_look(job.target_model) {
                job.look = resolved;
            }
            let loaded = crate::rva::has_look_loaded(job.target_model, &job.look);
            if loaded || now_ms.saturating_sub(job.stage_ms) >= FIRST_TRY_MS {
                crate::undress::request_dress_look(job.ped, job.look);
                job.stage = Stage::Dressing;
                job.stage_ms = now_ms;
            }
        }
        Stage::Dressing => match crate::undress::take_dress_result() {
            Some(DressResult::Taken) => {
                // Her previous look is gone as a whole: nothing of it is restored at scene end.
                // (What was chosen for the woman she was is saved first.)
                if job.partner {
                    crate::clothes_cycle::save_now(job.ped);
                }
                crate::undress::forget_ped(job.ped);
                if job.partner {
                    crate::clothes_cycle::reset();
                }
                job.stage = Stage::Settling;
                job.stage_ms = now_ms;
                tracing::info!("intimacy[swap]: the game is dressing her as {name} ({} ms)", now_ms.saturating_sub(job.started_ms));
            }
            Some(DressResult::Unsupported) => {
                UNSUPPORTED.store(true, Ordering::Relaxed);
                tracing::warn!("intimacy[swap]: dress routines not found in this game build - feature off");
                say("Changing the girl is not available in this game version.");
                *slot = None;
                if let Ok(mut q) = QUEUE.lock() {
                    q.clear();
                }
                BATCH_EXTRAS.store(0, Ordering::Relaxed);
            }
            Some(DressResult::NotYet) | None => {
                if now_ms.saturating_sub(job.started_ms) >= TIMEOUT_MS {
                    tracing::warn!("intimacy[swap]: {name} did not load within {TIMEOUT_MS} ms - left as she is");
                    say(&format!("{name} did not load - she stays as she is."));
                    *slot = None;
                } else if now_ms.saturating_sub(job.stage_ms) >= RETRY_MS {
                    if now_ms.saturating_sub(job.asked_ms) >= REASK_MS && !crate::rva::has_look_loaded(job.target_model, &job.look) {
                        // Still not in: ask for the files again, then dress.
                        crate::undress::request_preload_look(job.target_model, job.look);
                        job.asked_ms = now_ms;
                        job.stage = Stage::Loading;
                    } else {
                        crate::undress::request_dress_look(job.ped, job.look);
                    }
                    job.stage_ms = now_ms;
                }
            }
        },
        Stage::Settling => {
            if now_ms.saturating_sub(job.stage_ms) >= SETTLE_MS {
                // VISF+ 3.1.0: what she wears, for the clothes keys' file.
                if job.idx != LUCIA_IDX {
                    crate::clothes_cycle::note_woman(job.ped, name, Some(girl(job.idx).model_key));
                }
                // Lucia: her story look (hair, tattoos, clothes) on top of the default look.
                let story = if job.idx == LUCIA_IDX { crate::lucia_look::story_look() } else { None };
                if job.idx == LUCIA_IDX && story.is_none() && job.partner {
                    say("Lucia: default look (play as her once, then she gets her story look).");
                    tracing::info!("intimacy[swap]: no story look of Lucia copied yet - default look");
                }
                if let Some(story) = story {
                    let worn = crate::undress::worn_pieces(job.ped);
                    let plan = crate::lucia_look::plan(&worn, &story, crate::rva::item_def_exists, crate::undress::BASE_VARIANT);
                    tracing::info!(
                        "intimacy[swap]: Lucia's story look: {} pieces, she wears {}; {} come off, {} go on, {} not known to the game right now",
                        story.len(),
                        worn.len(),
                        plan.steps.len() - plan.adds.len(),
                        plan.adds.len(),
                        plan.undefined
                    );
                    if !plan.steps.is_empty() {
                        job.story_adds = plan.adds;
                        crate::undress::request_put_pieces(job.ped, plan.steps, "lucia story look");
                        job.stage = Stage::Story;
                        job.stage_ms = now_ms;
                        return;
                    }
                }
                begin_toning(job, now_ms);
            }
        }
        Stage::Story => {
            let waited = now_ms.saturating_sub(job.stage_ms);
            let on = crate::lucia_look::applied(&crate::undress::worn_pieces(job.ped), &job.story_adds);
            if (on && waited >= STORY_MIN_MS) || waited >= STORY_TIMEOUT_MS {
                tracing::info!(
                    "intimacy[swap]: Lucia's story look {} after {waited} ms",
                    if on { "is on" } else { "did not go on completely" }
                );
                if job.partner {
                    say(if on { "Lucia: her story look." } else { "Lucia: parts of her story look did not load." });
                }
                begin_toning(job, now_ms);
            }
        }
        Stage::Toning => {
            if now_ms.saturating_sub(job.stage_ms) >= TONE_MS {
                // VISF+ 3.0.3: a girl on a pole keeps her clothes until the clothes key takes them off.
                if job.strip != StripLevel::None && (job.partner || !crate::extra_girl::pole_dancer_dressed(job.ped)) {
                    if job.partner {
                        crate::undress::request_strip(job.ped, job.strip, true);
                    } else {
                        crate::undress::request_strip_no_lock(job.ped, job.strip, true);
                    }
                }
                if let Ok(mut looks) = LOOKS.lock() {
                    looks.retain(|(p, _)| *p != job.ped);
                    looks.push((job.ped, job.idx));
                }
                // VISF+ 3.1.3: the outfit saved for the woman she is now.
                crate::clothes_cycle::on_woman_appears_as(job.ped, name, now_ms);
                if !job.partner {
                    // VISF+ 3.0.6: a girl on a pole dances on in her new look (dressing her can end
                    // the dance task).
                    crate::extra_girl::restart_pole_dance(job.ped);
                }
                if job.partner {
                    CURRENT.store(job.idx as i32, Ordering::Relaxed);
                    CURRENT_PED.store(job.ped, Ordering::Relaxed);
                    // Vicki and Lucia bring a voice of their own; anyone else gives it back.
                    let needle = crate::voice_pack::own_voice_needle(name, girl(job.idx).model_key);
                    if let Some(text) = crate::voice_pack::on_partner_look(name, needle) {
                        crate::undress::request_toast("VOICE", &text, 4.0);
                    }
                }
                tracing::info!(
                    "intimacy[swap]: {} is {name} now ({} ms)",
                    if job.partner { "she" } else { "an extra girl" },
                    now_ms.saturating_sub(job.started_ms)
                );
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_girl_comes_once_before_any_comes_again() {
        let all = |_: usize| true;
        let len = 12usize;
        let mut bag: Vec<usize> = Vec::new();
        let mut current: Option<usize> = None;
        let mut order = Vec::new();
        // Three rounds: in each every girl exactly once (the first round all 12, later rounds
        // the 11 others than the girl shown last), never the same girl twice in a row.
        for n in 0..(len + 2 * (len - 1)) {
            let roll = (n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 17;
            let i = pick_from_bag(&mut bag, len, current, &[], all, roll).unwrap();
            assert!(i < len);
            assert_ne!(Some(i), current, "the same girl twice in a row");
            current = Some(i);
            order.push(i);
        }
        let round = |r: &[usize]| r.iter().copied().collect::<std::collections::BTreeSet<usize>>().len() == r.len();
        assert!(round(&order[..len]), "first round: {:?}", &order[..len]);
        assert_eq!(order[..len].iter().copied().collect::<std::collections::BTreeSet<usize>>().len(), len);
        assert!(round(&order[len..2 * len - 1]) && round(&order[2 * len - 1..]));
        assert_ne!(order[..len], (0..len).collect::<Vec<_>>()[..], "not in list order");
        // A girl another woman of the scene looks like is skipped while others are left...
        let mut bag = vec![3, 4, 5];
        for roll in 0..50 {
            let mut b = bag.clone();
            assert_ne!(pick_from_bag(&mut b, len, None, &[4], all, roll), Some(4));
        }
        // ...and comes when she is the last one in the bag.
        bag = vec![4];
        assert_eq!(pick_from_bag(&mut bag, len, None, &[4], all, 9), Some(4));
        assert!(bag.is_empty());
        // A girl the game cannot dress her as stays in the bag and is never given.
        let mut bag: Vec<usize> = (0..len).collect();
        let mut got = std::collections::BTreeSet::new();
        for roll in 0..40u64 {
            got.insert(pick_from_bag(&mut bag, len, None, &[], |i| i != 6, roll).unwrap());
        }
        assert!(!got.contains(&6) && got.len() == len - 1);
        // Nobody else available at all.
        let mut bag = Vec::new();
        assert_eq!(pick_from_bag(&mut bag, 1, Some(0), &[], all, 1), None);
        assert_eq!(pick_from_bag(&mut bag, 0, None, &[], all, 1), None);
        assert_eq!(pick_from_bag(&mut bag, 5, Some(2), &[], |i| i == 2, 1), None);
    }

    #[test]
    fn the_next_girl_is_a_random_other_one() {
        let all = |_: usize| true;
        // Never the girl she looks like now; every other girl comes up.
        let mut seen = std::collections::BTreeSet::new();
        for roll in 0..2_000u64 {
            let i = pick_random_girl(26, Some(7), &[], all, roll.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20).unwrap();
            assert!(i < 26 && i != 7);
            seen.insert(i);
        }
        assert_eq!(seen.len(), 25);
        // From her own look (not a roster girl): any of them.
        assert!((0..100).all(|r| pick_random_girl(26, None, &[], all, r).is_some()));
        // Not in order: the same press does not walk 0, 1, 2, ...
        let run: Vec<usize> = (0..6u64).map(|r| pick_random_girl(26, None, &[], all, (r + 1).wrapping_mul(0x2545_F491_4F6C_DD1D) >> 13).unwrap()).collect();
        assert_ne!(run, [0, 1, 2, 3, 4, 5]);
        // No two women of a scene the same girl, as long as others are free...
        for roll in 0..500u64 {
            let i = pick_random_girl(26, Some(2), &[4, 9, 11], all, roll).unwrap();
            assert!(![2, 4, 9, 11].contains(&i));
        }
        // ...and when every other girl is taken, a taken one is better than no change.
        assert_eq!(pick_random_girl(3, Some(0), &[1, 2], all, 0), Some(1));
        // Girls the game cannot dress her as (a model missing from this build) are left out.
        for roll in 0..200u64 {
            assert_eq!(pick_random_girl(26, Some(0), &[], |i| i == 5 || i == 0, roll), Some(5));
        }
        assert_eq!(pick_random_girl(26, Some(5), &[], |i| i == 5, 3), None, "no other girl available");
        assert_eq!(pick_random_girl(0, None, &[], all, 3), None);
        assert_eq!(pick_random_girl(1, Some(0), &[], all, 3), None);
    }

    #[test]
    fn one_bind_changes_the_partner_and_the_other_only_the_girls_around() {
        let extras = [(0x20usize, "Zaria"), (0x30, "Nicole"), (0x10, "Vicki"), (0x40, "Gone")];
        let live = |ped: usize| ped != 0x40;
        // LB + right: only the scene's woman, however many girls stand around.
        assert_eq!(batch_of(Who::Partner, 0x10, "Vicki", &extras, live), vec![(0x10, true, "Vicki")]);
        assert_eq!(batch_of(Who::Partner, 0x10, "Vicki", &[], live), vec![(0x10, true, "Vicki")]);
        assert!(batch_of(Who::Partner, 0x40, "Gone", &extras, live).is_empty());
        // LB + left: only the girls around, in their order; never the scene's woman, never a
        // girl who is gone.
        assert_eq!(batch_of(Who::Extras, 0x10, "Vicki", &extras, live), vec![(0x20, false, "Zaria"), (0x30, false, "Nicole")]);
        assert!(batch_of(Who::Extras, 0x10, "Vicki", &[], live).is_empty(), "nobody around: nothing to change");
    }

    #[test]
    fn a_direct_key_picks_exactly_that_girl() {
        let all = |_: usize| true;
        let vicki = roster_index_of("Vicki").unwrap();
        // Whoever she is and whoever stands around: the key's girl, whatever the roll.
        for roll in 0..50u64 {
            assert_eq!(pick_girl(Some(LUCIA_IDX), roster_len(), None, &[], all, roll), Ok(LUCIA_IDX));
            assert_eq!(pick_girl(Some(vicki), roster_len(), Some(LUCIA_IDX), &[vicki], all, roll), Ok(vicki), "even if a girl around is Vicki too");
        }
        // She is that girl already: nothing happens, and the player is told why.
        assert_eq!(pick_girl(Some(vicki), roster_len(), Some(vicki), &[], all, 0), Err(true));
        // The game cannot dress her so (her model is missing): no change.
        assert_eq!(pick_girl(Some(LUCIA_IDX), roster_len(), None, &[], |i| i != LUCIA_IDX, 0), Err(false));
        assert_eq!(pick_girl(Some(999), roster_len(), None, &[], all, 0), Err(false));
        // Without a wish it is the random pick.
        assert_eq!(pick_girl(None, 26, Some(7), &[], all, 5).ok(), pick_random_girl(26, Some(7), &[], all, 5));
        assert_eq!(pick_girl(None, 1, Some(0), &[], all, 5), Err(false));
        // The story look gets time to go on, and the wait ends.
        assert!(STORY_MIN_MS < STORY_TIMEOUT_MS && STORY_TIMEOUT_MS <= 6_000);
    }

    #[test]
    fn vicki_and_lucia_are_girls_to_turn_into() {
        // Vicki is one of the Fappages roster...
        let vicki = roster_index_of("Vicki").expect("Vicki is on the list");
        assert_eq!(girl(vicki).model_key, 0x6307_3D1E_E4A0_783A, "cs_vicki");
        // ...and Lucia comes after it, in her own default look with her own skin pieces.
        assert_eq!(roster_index_of("Lucia"), Some(LUCIA_IDX));
        let lucia = girl(LUCIA_IDX);
        assert_eq!(lucia.model_key, crate::rva::LUCIA_MODEL_KEY);
        assert_eq!((lucia.outfit_id, lucia.look_idx), (None, Some(0)));
        assert_eq!(lucia.profile, FemaleNudeProfile::lucia_default());
        // Both come up for the partner as well as for a girl around the scene.
        let all = |_: usize| true;
        let mut seen = std::collections::BTreeSet::new();
        for roll in 0..4_000u64 {
            seen.insert(pick_random_girl(roster_len(), None, &[], all, roll.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20).unwrap());
        }
        assert!(seen.contains(&vicki) && seen.contains(&LUCIA_IDX));
        assert_eq!(seen.len(), roster_len());
        // A woman who looks like Lucia now turns into somebody else.
        assert!((0..200).all(|r| pick_random_girl(roster_len(), Some(LUCIA_IDX), &[], all, r) != Some(LUCIA_IDX)));
    }

    #[test]
    fn roster_is_the_fappages_list_with_a_look_for_everyone() {
        assert_eq!(roster_len(), crate::fappages::AD_COUNT, "the Fappages roster, Lucia's ad included");
        let mut names = std::collections::HashSet::new();
        for i in 0..roster_len() {
            let g = girl(i);
            assert!(names.insert(g.name), "duplicate {}", g.name);
            assert_ne!(g.model_key, 0);
            assert!(g.outfit_id.is_some() != g.look_idx.is_some(), "{}: exactly one way to find her look", g.name);
            assert_ne!(g.profile.genitals, 0);
            // A booked roster girl is found by her name, so her first change is never to herself.
            assert_eq!(roster_index_of(g.name), Some(i));
            assert_eq!(roster_index_of(&g.name.to_uppercase()), Some(i));
        }
        assert_eq!(girl(0).name, "Vicki");
        assert_eq!(girl(roster_len()).name, girl(0).name, "index wraps");
        assert_eq!(roster_index_of("Mandy"), None, "not on the roster: any girl may come first");
        assert_eq!(roster_index_of("Partner"), None);
    }

    #[test]
    fn timing_gives_the_files_time_and_ends() {
        assert!(FIRST_TRY_MS < REASK_MS && RETRY_MS < REASK_MS);
        assert!(TIMEOUT_MS >= 8 * REASK_MS, "several asks before giving up");
        assert!(SETTLE_MS >= 800 && TONE_MS >= 300);
    }
}
