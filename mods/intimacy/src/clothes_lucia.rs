//! The Lucia you play and the clothes keys (VISF+ 3.2.0). With "Keep Lucia's Clothes and Tattoos"
//! on she always wears what `intimacy-clothes-saved.txt` says under `[Lucia]`: the outfit chosen
//! for her with the clothes keys, in her own scenes, in a scene with a booked Lucia, or while
//! walking around as her (the keyboard's clothes keys work there as well).
//!
//! The file decides. Every second it is looked whether she still wears it (the game dresses her
//! for missions, after loading, in shops); if not, it goes on again.
//!
//! The game writes what she wears into the savegame. Her own pieces are therefore kept in a file
//! of the mod's (`intimacy-lucia-own.txt`) from the moment a category is taken over until her own
//! are back on: after "Original", or when the switch is turned off. The copy of her story look
//! (`lucia_look`) gets them too, so that a chosen outfit is never taken for her own.
//!
//! In a scene nothing is done here: there the keys and `undress` decide, and `clothes_cycle`
//! writes the result into the saved file.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::clothes_choice::{BOTTOMS, CATEGORIES, SHOES, TATTOOS, TOPS, alike, covers_crotch};
use crate::clothes_cycle::{self as cycle, Entry, Ready, Step, Turn};
use crate::clothes_draw;
use crate::clothes_saved::{self, Saved, Set};
use crate::undress::{self, Piece};

/// Her block in the saved file (the same as a booked Lucia's).
pub const NAME: &str = "Lucia";
const OWN_NAME: &str = "intimacy-lucia-own.txt";

static ON: AtomicBool = AtomicBool::new(true);
/// The switch was used: look at her at once.
static AGAIN: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on {
        AGAIN.store(true, Ordering::Relaxed);
        tracing::info!("intimacy[lucia]: keep her clothes and tattoos: {on}");
    }
}

/// The Lucia you play, as herself (not as the character of the Character Swap).
fn played() -> Option<usize> {
    let ped = crate::rva::local_player_ped()?;
    let herself = crate::rva::is_ped_live(ped) && crate::rva::is_lucia_ped(ped) && undress_wardrobe::swap::lucia_plays_as() == 0;
    herself.then_some(ped)
}

/// Is `ped` the Lucia you play, and does she keep what is chosen for her?
pub fn keeps(ped: usize) -> bool {
    enabled() && ped != 0 && played() == Some(ped)
}

// ---------------------------------------------------------------------------------------------
// Her own pieces

/// One category of her own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Own {
    /// She wears chosen pieces in it (or the savegame may still have them).
    managed: bool,
    own: Vec<Piece>,
    /// Every item the mod ever put on her there: never her own.
    put: Vec<u32>,
}

type Owns = [Own; CATEGORIES];
const KEYS: [&str; CATEGORIES] = ["top", "bottom", "shoes", "tattoos"];
/// (The file does not grow forever.)
const MAX_PUT: usize = 600;

static OWNS: Mutex<Option<Owns>> = Mutex::new(None);

fn parse_owns(text: &str) -> Owns {
    let mut owns = Owns::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let Some((key, rest)) = cycle::without_comment(line).split_once('=') else { continue };
        let Some((cat, what)) = key.trim().split_once(' ') else { continue };
        let Some(cat) = KEYS.iter().position(|k| *k == cat) else { continue };
        let hex = |t: &str| u32::from_str_radix(t.trim(), 16).ok();
        match what.trim() {
            "chosen" => owns[cat].managed = rest.trim() == "1",
            "own" => {
                owns[cat].own = rest
                    .split('+')
                    .filter_map(|p| {
                        let mut ids = p.split(':').map(hex);
                        let (item, variant, slot) = (ids.next()??, ids.next()??, ids.next()??);
                        (item != 0).then_some(Piece { item, variant, slot })
                    })
                    .collect();
            }
            "put" => owns[cat].put = rest.split_whitespace().filter_map(hex).collect(),
            _ => {}
        }
    }
    owns
}

fn format_owns(owns: &Owns) -> String {
    let mut text = String::from(
        "// VISF+ - Lucia's own clothes while she wears chosen ones (written by the mod, please do not edit).\r\n\
         // She gets her own clothes back from here when you switch \"Keep Lucia's Clothes and Tattoos\" off.\r\n",
    );
    for (key, o) in KEYS.iter().zip(owns) {
        let own: Vec<String> = o.own.iter().map(|p| format!("{:08X}:{:08X}:{:08X}", p.item, p.variant, p.slot)).collect();
        let put: Vec<String> = o.put.iter().map(|i| format!("{i:08X}")).collect();
        text.push_str(&format!("\r\n{key} chosen = {}\r\n{key} own = {}\r\n{key} put = {}\r\n", u8::from(o.managed), own.join(" + "), put.join(" ")));
    }
    text
}

fn owns() -> Owns {
    let Ok(mut kept) = OWNS.lock() else { return Owns::default() };
    kept.get_or_insert_with(|| {
        cycle::file_beside(OWN_NAME).and_then(|p| std::fs::read(p).ok()).map(|b| parse_owns(&String::from_utf8_lossy(&b))).unwrap_or_default()
    })
    .clone()
}

fn keep_owns(owns: &Owns) {
    if let Ok(mut kept) = OWNS.lock() {
        *kept = Some(owns.clone());
    }
    let Some(path) = cycle::file_beside(OWN_NAME) else { return };
    if let Err(e) = crate::keybinds::write_ini_atomic(&path, &format_owns(owns)) {
        tracing::warn!("intimacy[lucia]: could not write {}: {e}", path.display());
    }
}

/// Does the Lucia of your story wear something chosen right now?
pub fn wears_chosen() -> bool {
    owns().iter().any(|o| o.managed)
}

/// Pure: her look with her own pieces in place of the chosen ones.
fn with_own(pieces: &[Piece], owns: &Owns, category: impl Fn(&Piece) -> Option<usize>) -> Vec<Piece> {
    let chosen = |p: &Piece| category(p).is_some_and(|c| owns[c].managed);
    let mut look: Vec<Piece> = pieces.iter().copied().filter(|p| !chosen(p)).collect();
    look.extend(owns.iter().filter(|o| o.managed).flat_map(|o| o.own.iter().copied()));
    look
}

/// For the copy of her story look: without the chosen pieces.
pub fn as_herself(pieces: Vec<Piece>) -> Vec<Piece> {
    let owns = owns();
    if owns.iter().any(|o| o.managed) { with_own(&pieces, &owns, cycle::category_of) } else { pieces }
}

/// Pure: `wear` goes on in a category from now on. What are her own pieces there? `there` = what
/// she wears now, `kept` = what `undress` knows as her own from a scene, `story` = the copied
/// story look's.
fn take_over(o: &mut Own, there: &[Piece], kept: Option<Vec<Piece>>, story: impl FnOnce() -> Vec<Piece>, wear: &[Piece]) {
    if !o.managed {
        o.managed = true;
        let ours = there.iter().any(|p| o.put.contains(&p.item) || wear.iter().any(|w| w.item == p.item));
        if let Some(own) = kept {
            o.own = own;
        } else if !there.is_empty() && !ours {
            o.own = there.to_vec();
        } else if o.put.is_empty() {
            // The first time ever, and she wears nothing there, or the very same herself.
            o.own = if there.is_empty() { story() } else { there.to_vec() };
        }
        // (Else the savegame had chosen pieces: the ones noted before stay her own.)
    }
    for w in wear {
        if !o.put.contains(&w.item) && o.put.len() < MAX_PUT {
            o.put.push(w.item);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// What she is to wear

/// How far a category of the saved outfit is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Have {
    /// Nothing is saved: her own.
    Unsaved,
    /// The game does not know the pieces yet.
    Loading,
    Ready(Vec<Piece>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Want {
    Leave,
    Own,
    Wear(Vec<Piece>),
}

/// Pure: a dress or bodysuit takes the pants off; "nothing" as a top, or as pants without a
/// dress, means her own (she does not walk around naked). Shoes and tattoos can be off.
fn wants(have: &[Have; CATEGORIES]) -> [Want; CATEGORIES] {
    let dress = matches!(&have[TOPS], Have::Ready(p) if covers_crotch(p));
    std::array::from_fn(|cat| match &have[cat] {
        Have::Loading => Want::Leave,
        Have::Ready(p) if !p.is_empty() || cat == SHOES || cat == TATTOOS => Want::Wear(p.clone()),
        // (Nothing is decided about the pants while her top still loads.)
        _ if cat == BOTTOMS && have[TOPS] == Have::Loading => Want::Leave,
        _ if cat == BOTTOMS && dress => Want::Wear(Vec::new()),
        _ => Want::Own,
    })
}

/// Pure: the same items, in any order and variant.
fn same_items(a: &[Piece], b: &[Piece]) -> bool {
    let has = |list: &[Piece], p: &Piece| list.iter().any(|x| x.item == p.item);
    a.iter().all(|p| has(b, p)) && b.iter().all(|p| has(a, p))
}

/// Pure: the steps of a category outside a scene: top and pants cannot be "off".
fn steps_outside(cat: usize, has_own: bool, customs: usize) -> Vec<Step> {
    let covered = cat == TOPS || cat == BOTTOMS;
    let mut steps = cycle::steps(has_own || covered, customs);
    if covered {
        steps.retain(|s| *s != Step::Off);
    }
    steps
}


// ---------------------------------------------------------------------------------------------
// Looking after her

/// After she appeared or a scene ended: first the game and the scene finish dressing her.
const BEGIN_MS: u64 = 2_500;
const LOOK_MS: u64 = 1_000;
/// Until the next look after each request in a row that did not bring everything on.
const TRY_MS: [u64; 5] = [1_500, 2_000, 3_000, 5_000, 8_000];
/// After all of them: a pause, longer each time.
const PAUSE_MS: [u64; 3] = [60_000, 180_000, 600_000];
/// Files that are not in after this long are asked for less often.
const LOAD_MS: u64 = 30_000;
const LOAD_AGAIN_MS: u64 = 15_000;

/// An entry a key chose whose files are not in yet.
struct Waiting {
    cat: usize,
    n: usize,
    entry: Entry,
    since_ms: u64,
}

struct Her {
    ped: usize,
    handle: u32,
    due_ms: u64,
    /// The saved file as it was read last.
    stamp: Option<SystemTime>,
    read: bool,
    set: Set,
    have: [Have; CATEGORIES],
    load_since_ms: [u64; CATEGORIES],
    load_due_ms: [u64; CATEGORIES],
    unknown_since_ms: u64,
    last: [Option<Step>; CATEGORIES],
    /// What a double press goes back to, and the category the delete key means (VISF+ 3.5.0).
    round: [clothes_draw::Round; CATEGORIES],
    pressed: Option<usize>,
    waiting: Option<Waiting>,
    /// Another variant of the same item counts as wrong (once after every change).
    strict: bool,
    tries: usize,
    pauses: usize,
}

impl Her {
    fn new(ped: usize, handle: u32, now_ms: u64) -> Self {
        Self {
            ped,
            handle,
            due_ms: now_ms + BEGIN_MS,
            stamp: None,
            read: false,
            set: Set::default(),
            have: [const { Have::Unsaved }; CATEGORIES],
            load_since_ms: [0; CATEGORIES],
            load_due_ms: [0; CATEGORIES],
            unknown_since_ms: 0,
            last: [None; CATEGORIES],
            round: [const { clothes_draw::Round::new() }; CATEGORIES],
            pressed: None,
            waiting: None,
            strict: true,
            tries: 0,
            pauses: 0,
        }
    }

    fn changed(&mut self, now_ms: u64) {
        self.strict = true;
        self.tries = 0;
        self.pauses = 0;
        self.due_ms = now_ms;
    }

    /// Takes a saved outfit over: what is new in it has to be loaded.
    fn take_set(&mut self, set: Set, now_ms: u64) {
        for cat in 0..CATEGORIES {
            if self.read && set[cat] == self.set[cat] {
                continue;
            }
            self.have[cat] = match &set[cat] {
                None => Have::Unsaved,
                Some(s) if s.specs.is_empty() => Have::Ready(Vec::new()),
                Some(_) => Have::Loading,
            };
            self.load_since_ms[cat] = now_ms;
            self.load_due_ms[cat] = 0;
            self.last[cat] = None;
            self.changed(now_ms);
        }
        self.set = set;
        self.read = true;
    }

    /// A key chose this for a category: it is saved, and it is what she wears.
    fn choose(&mut self, cat: usize, saved: Option<Saved>, pieces: Vec<Piece>, now_ms: u64) {
        let mut book = clothes_saved::load();
        let mut set = book.get(NAME).cloned().unwrap_or_default();
        set[cat] = saved.clone();
        book.put(NAME, set.clone());
        clothes_saved::store(&book);
        // (The round goes on from the entry itself: two entries may have the same name.)
        let step = self.last[cat];
        self.take_set(set, now_ms);
        self.last[cat] = step;
        self.stamp = clothes_saved::stamp();
        self.have[cat] = if saved.is_some() { Have::Ready(pieces) } else { Have::Unsaved };
        self.changed(now_ms);
        tracing::info!("intimacy[lucia]: saved for {NAME}: {} = {}", KEYS[cat], saved.map_or(cycle::ORIGINAL.to_owned(), |s| s.name));
    }
}

static HER: Mutex<Option<Her>> = Mutex::new(None);

type Message = Option<(&'static str, String)>;

/// Frame thread, every frame. Returns a message for the HUD.
pub fn tick(scene_active: bool, game_paused: bool, now_ms: u64) -> Message {
    if game_paused {
        return None;
    }
    let Ok(mut place) = HER.lock() else { return None };
    let again = AGAIN.swap(false, Ordering::Relaxed);
    if !again && place.as_ref().is_some_and(|h| now_ms < h.due_ms) && !scene_active {
        return None;
    }
    let Some((ped, handle)) = played().and_then(|p| Some((p, crate::rva::entity_handle(p)?))) else {
        *place = None;
        return None;
    };
    if place.as_ref().is_none_or(|h| h.ped != ped || h.handle != handle) {
        *place = Some(Her::new(ped, handle, now_ms));
        return None;
    }
    let her = place.as_mut()?;
    if again {
        her.changed(now_ms);
    }
    if scene_active || undress::is_stripped(ped) {
        // (A scene may change the saved outfit; the keys start over.)
        her.due_ms = now_ms + BEGIN_MS;
        her.last = [None; CATEGORIES];
        her.waiting = None;
        her.strict = true;
        her.tries = 0;
        return None;
    }
    her.due_ms = now_ms + LOOK_MS;
    if undress::has_target(ped) {
        her.due_ms = now_ms + 200; // an outfit request is on its way
        return None;
    }
    look_after(her, now_ms)
}

fn look_after(her: &mut Her, now_ms: u64) -> Message {
    let ped = her.ped;
    let worn = undress::worn_pieces(ped);
    // Not dressed yet, or in somebody else's body (Kerosene's looks): hands off.
    if !crate::lucia_look::is_lucias_own(&worn) {
        return None;
    }
    let mut message = None;
    let mut owns = owns();
    if enabled() {
        let stamp = clothes_saved::stamp();
        if !her.read || stamp != her.stamp {
            her.stamp = stamp;
            let set = clothes_saved::load().get(NAME).cloned().unwrap_or_default();
            her.take_set(set, now_ms);
        }
        message = load_waiting(her, now_ms);
        load_set(her, now_ms);
    } else if !owns.iter().any(|o| o.managed) {
        return None;
    }
    let wants = if enabled() { wants(&her.have) } else { [const { Want::Own }; CATEGORIES] };
    let before = owns.clone();
    let kept = undress::own_kept(ped);
    let mut sets: [Option<Vec<Piece>>; CATEGORIES] = Default::default();
    for (cat, want) in wants.into_iter().enumerate() {
        let there: Vec<Piece> = worn.iter().copied().filter(|p| cycle::category_of(p) == Some(cat)).collect();
        match want {
            Want::Leave => {}
            Want::Own if !owns[cat].managed => {}
            // (Right after a change her own top in another colour is not yet her own.)
            Want::Own if if her.strict { alike(&there, &owns[cat].own) } else { same_items(&there, &owns[cat].own) } => {
                owns[cat].managed = false;
            }
            Want::Own => sets[cat] = Some(owns[cat].own.clone()),
            Want::Wear(pieces) => {
                let story = || crate::lucia_look::kept_pieces().into_iter().filter(|p| cycle::category_of(p) == Some(cat)).collect();
                take_over(&mut owns[cat], &there, kept[cat].clone(), story, &pieces);
                sets[cat] = Some(pieces);
            }
        }
    }
    if owns != before {
        keep_owns(&owns);
    }
    // Pieces the game does not know at the moment have to be loaded first.
    let mut unknown = 0;
    for p in sets.iter().flatten().flatten() {
        if !worn.iter().any(|w| w.item == p.item) && !crate::rva::item_def_exists(p.item) {
            cycle::ask_piece(p.item, now_ms);
            unknown += 1;
        }
    }
    if unknown == 0 {
        her.unknown_since_ms = 0;
    } else {
        if her.unknown_since_ms == 0 {
            her.unknown_since_ms = now_ms.max(1);
        }
        if now_ms.saturating_sub(her.unknown_since_ms) < LOAD_MS {
            her.due_ms = now_ms + 300;
            return message;
        }
    }
    let own = std::array::from_fn(|cat| owns[cat].managed.then(|| owns[cat].own.clone()));
    let go = her.tries < TRY_MS.len();
    let steps = undress::dress_player(ped, &sets, own, her.strict, go)?;
    if steps == 0 {
        if her.strict || her.tries > 0 {
            let names: [Option<String>; CATEGORIES] =
                std::array::from_fn(|cat| owns[cat].managed.then(|| her.set[cat].as_ref().map_or(cycle::OFF.to_owned(), |s| s.name.clone())));
            let shown: Vec<&str> = names.iter().map(|n| n.as_deref().unwrap_or(cycle::ORIGINAL)).collect();
            tracing::info!("intimacy[lucia]: the Lucia you play wears: {}", shown.join(" / "));
            cycle::set_kept_names(ped, her.handle, names);
        }
        her.strict = false;
        her.tries = 0;
        her.pauses = 0;
    } else if go {
        tracing::info!("intimacy[lucia]: the Lucia you play: {steps} step(s) to her outfit (try {})", her.tries + 1);
        her.strict = false;
        her.due_ms = now_ms + TRY_MS[her.tries];
        her.tries += 1;
    } else {
        let pause = PAUSE_MS[her.pauses.min(PAUSE_MS.len() - 1)];
        tracing::warn!("intimacy[lucia]: {steps} step(s) of her outfit do not last; next try in {} s", pause / 1_000);
        if her.pauses == 0 {
            message = message.or(Some(("OUTFIT", "Lucia: some pieces do not stay on".to_owned())));
        }
        her.tries = 0;
        her.pauses += 1;
        her.due_ms = now_ms + pause;
    }
    if her.waiting.is_some() {
        her.due_ms = her.due_ms.min(now_ms + 100);
    }
    message
}

/// The entry a key chose: on she goes with it once its files are in.
fn load_waiting(her: &mut Her, now_ms: u64) -> Message {
    let w = her.waiting.take()?;
    let name = cycle::custom_label(w.n, w.cat, &w.entry.name);
    match cycle::resolve(&w.entry, w.cat, now_ms) {
        Ready::Pieces(pieces) => {
            her.choose(w.cat, Some(cycle::saved_as(&w.entry.name, &pieces)), pieces, now_ms);
            Some((cycle::TITLES[w.cat], name))
        }
        Ready::Never(why) => Some((cycle::TITLES[w.cat], format!("{name} - {why}"))),
        Ready::Loading if now_ms.saturating_sub(w.since_ms) >= cycle::TIMEOUT_MS => {
            Some((cycle::TITLES[w.cat], format!("{name} - did not load")))
        }
        Ready::Loading => {
            her.waiting = Some(w);
            None
        }
    }
}

/// The pieces of the saved outfit, once the game knows them.
fn load_set(her: &mut Her, now_ms: u64) {
    for cat in 0..CATEGORIES {
        if her.have[cat] != Have::Loading || now_ms < her.load_due_ms[cat] {
            continue;
        }
        let Some(saved) = &her.set[cat] else { continue };
        let entry = Entry { name: saved.name.clone(), specs: saved.specs.clone() };
        let late = now_ms.saturating_sub(her.load_since_ms[cat]) >= LOAD_MS;
        match cycle::resolve(&entry, cat, now_ms) {
            Ready::Pieces(p) => {
                her.have[cat] = Have::Ready(p);
                her.strict = true;
            }
            Ready::Loading if !late => {}
            Ready::Loading => {
                tracing::warn!("intimacy[lucia]: her saved {} '{}' has not loaded yet", KEYS[cat], entry.name);
                her.load_due_ms[cat] = now_ms + LOAD_AGAIN_MS;
            }
            Ready::Never(why) => {
                tracing::info!("intimacy[lucia]: her saved {} '{}': {why}", KEYS[cat], entry.name);
                her.load_due_ms[cat] = now_ms + LOAD_AGAIN_MS;
            }
        }
    }
}

/// Do the clothes keys work outside a scene right now?
pub fn keys_work() -> bool {
    enabled() && played().is_some()
}

/// Frame thread: the key of category `cat` was pressed outside a scene while you play Lucia.
pub fn press(cat: usize, turn: Turn, now_ms: u64) -> Message {
    let ped = played().filter(|_| cat < CATEGORIES && enabled())?;
    let title = cycle::TITLES[cat];
    let Ok(mut place) = HER.lock() else { return None };
    let Some(her) = place.as_mut().filter(|h| h.ped == ped && h.read && !undress::is_stripped(ped)) else {
        return Some((title, "Wait a moment".to_owned()));
    };
    let worn = undress::worn_pieces(ped);
    if !crate::lucia_look::is_lucias_own(&worn) {
        return Some((title, "Only for Lucia as herself".to_owned()));
    }
    let list = cycle::entries_told();
    let customs = &list.cats[cat];
    let bare = !worn.iter().any(|p| cycle::category_of(p) == Some(cat));
    let own = &owns()[cat];
    let all = steps_outside(cat, if own.managed { !own.own.is_empty() } else { !bare }, customs.len());
    let now = her.last[cat].or_else(|| cycle::step_of(her.set[cat].as_ref(), customs));
    let Some(step) = her.round[cat].go(turn, now, false, bare, &all, customs, |at| clothes_draw::draw(cat, customs, at)) else {
        return Some((title, format!("Nothing to put on (see {})", cycle::FILE_NAME)));
    };
    let step = if turn == Turn::Next { cycle::skip_never(cat, customs, step, now_ms) } else { step };
    her.last[cat] = Some(step);
    her.pressed = Some(cat);
    her.waiting = None;
    let mut text = cycle::label(step, customs);
    match step {
        Step::Off => her.choose(cat, Some(cycle::saved_as(cycle::OFF, &[])), Vec::new(), now_ms),
        Step::Before => her.choose(cat, None, Vec::new(), now_ms),
        Step::Custom(n) => match cycle::resolve(&customs[n], cat, now_ms) {
            Ready::Pieces(pieces) => her.choose(cat, Some(cycle::saved_as(&customs[n].name, &pieces)), pieces, now_ms),
            Ready::Loading => {
                her.waiting = Some(Waiting { cat, n, entry: customs[n].clone(), since_ms: now_ms });
                her.due_ms = now_ms;
                text.push_str(" - loading...");
            }
            Ready::Never(why) => text = format!("{text} - {why}"),
        },
    }
    tracing::info!("intimacy[lucia]: key {} -> {text}", KEYS[cat]);
    // What the next press brings is chosen and loaded already now.
    cycle::load_ahead(cat, customs, step, now_ms);
    Some((title, text))
}

/// Frame thread (VISF+ 3.5.0): the delete key outside a scene, see `clothes_cycle::delete_worn`.
pub fn delete_worn(now_ms: u64) -> Message {
    played().filter(|_| enabled())?;
    let Some((cat, at)) = HER.lock().ok()?.as_ref().and_then(|h| h.pressed.map(|c| (c, h.last[c]))) else {
        return Some(("OUTFIT", "Choose a piece with the clothes keys first".to_owned()));
    };
    let list = cycle::entries_told();
    let entry = match at {
        Some(Step::Custom(n)) => list.cats[cat].get(n),
        _ => None,
    };
    match cycle::ask_or_delete(cat, entry, now_ms) {
        Err(text) => Some((cycle::TITLES[cat], text)),
        Ok(_) => {
            let name = entry.map(|e| e.name.clone()).unwrap_or_default();
            if let Some(h) = HER.lock().ok()?.as_mut() {
                h.last[cat] = None;
                h.set[cat] = None;
            }
            let turn = if cycle::entries_told().cats[cat].is_empty() { Turn::Back } else { Turn::Next };
            let next = press(cat, turn, now_ms).map(|(_, t)| t).unwrap_or_default();
            Some((cycle::TITLES[cat], format!("'{name}' deleted. {next}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clothes_cycle::next_step;

    const TOP: u32 = 0xB717_4333; // tshirts
    const DRESS: u32 = 0xE067_789F;
    const PANTS: u32 = 0x1D4C_528A;

    fn p(item: u32, slot: u32) -> Piece {
        Piece { item, variant: 0x44E2_1C90, slot }
    }

    #[test]
    fn her_own_pieces_are_read_back_as_they_were_written() {
        let mut owns = Owns::default();
        owns[TOPS] = Own { managed: true, own: vec![p(1, TOP), p(2, TOP)], put: vec![0xABCD, 7] };
        owns[SHOES] = Own { managed: true, own: vec![], put: vec![] };
        assert_eq!(parse_owns(&format_owns(&owns)), owns);
        assert_eq!(parse_owns("top own = x:1:2 + 3\nhat own = 1:2:3\ntop chosen = 0"), Owns::default());
    }

    #[test]
    fn a_dress_takes_the_pants_off_and_nothing_means_her_own() {
        use Have::*;
        let shirt = vec![p(1, TOP)];
        let dress = vec![p(2, DRESS)];
        let w = wants(&[Ready(shirt.clone()), Unsaved, Ready(vec![]), Ready(vec![])]);
        assert_eq!(w, [Want::Wear(shirt.clone()), Want::Own, Want::Wear(vec![]), Want::Wear(vec![])]);
        let w = wants(&[Ready(dress.clone()), Unsaved, Unsaved, Unsaved]);
        assert_eq!(w, [Want::Wear(dress.clone()), Want::Wear(vec![]), Want::Own, Want::Own]);
        // Pants saved as "none" under a dress; then the dress is gone: her own pants.
        assert_eq!(wants(&[Ready(dress.clone()), Ready(vec![]), Unsaved, Unsaved])[BOTTOMS], Want::Wear(vec![]));
        assert_eq!(wants(&[Ready(shirt), Ready(vec![]), Unsaved, Unsaved])[BOTTOMS], Want::Own);
        assert_eq!(wants(&[Ready(vec![]), Unsaved, Unsaved, Unsaved])[TOPS], Want::Own);
        // Pants chosen with the dress stay on; nothing is decided while the top loads.
        let pants = vec![p(3, PANTS)];
        assert_eq!(wants(&[Ready(dress), Ready(pants.clone()), Unsaved, Unsaved])[BOTTOMS], Want::Wear(pants.clone()));
        assert_eq!(wants(&[Loading, Unsaved, Unsaved, Unsaved])[..2], [Want::Leave, Want::Leave]);
        assert_eq!(wants(&[Loading, Ready(pants.clone()), Unsaved, Unsaved])[BOTTOMS], Want::Wear(pants));
    }

    #[test]
    fn her_own_pieces_are_never_the_chosen_ones() {
        let none = Vec::new;
        // First time: what she wears is her own, and stays it through every other choice.
        let mut o = Own::default();
        take_over(&mut o, &[p(1, TOP)], None, none, &[p(10, TOP)]);
        take_over(&mut o, &[p(10, TOP)], None, none, &[p(11, TOP)]);
        assert_eq!(o, Own { managed: true, own: vec![p(1, TOP)], put: vec![10, 11] });
        // Given back, then a savegame is loaded in which she still wears a chosen one.
        o.managed = false;
        take_over(&mut o, &[p(11, TOP)], None, none, &[p(12, TOP)]);
        assert_eq!(o.own, vec![p(1, TOP)]);
        // Given back, and she bought something new meanwhile.
        o.managed = false;
        take_over(&mut o, &[p(5, TOP)], None, none, &[p(12, TOP)]);
        assert_eq!(o.own, vec![p(5, TOP)]);
        // Chosen in a scene: she wears it already, `undress` knows her own.
        let mut o = Own::default();
        take_over(&mut o, &[p(10, TOP)], Some(vec![p(1, TOP)]), none, &[p(10, TOP)]);
        assert_eq!(o.own, vec![p(1, TOP)]);
        // Undressed by something else just then: the copied story look's.
        let mut o = Own::default();
        take_over(&mut o, &[], None, || vec![p(8, TOP)], &[p(10, TOP)]);
        assert_eq!(o.own, vec![p(8, TOP)]);
    }

    #[test]
    fn the_story_look_gets_her_own_pieces() {
        let mut owns = Owns::default();
        owns[TOPS] = Own { managed: true, own: vec![p(1, TOP)], put: vec![10] };
        owns[BOTTOMS] = Own { managed: false, own: vec![p(9, PANTS)], put: vec![12] };
        let hair = p(50, 0x864B_03AE);
        let look = with_own(&[hair, p(10, TOP), p(2, PANTS)], &owns, |p| crate::clothes_choice::clothes_category(p.slot));
        assert_eq!(look, vec![hair, p(2, PANTS), p(1, TOP)]);
    }

    #[test]
    fn outside_a_scene_she_keeps_a_top_and_pants_on() {
        use Step::*;
        assert_eq!(steps_outside(TOPS, true, 2), vec![Before, Custom(0), Custom(1)]);
        assert_eq!(steps_outside(BOTTOMS, false, 1), vec![Before, Custom(0)], "under a dress of her own");
        assert_eq!(steps_outside(SHOES, true, 1), vec![Off, Before, Custom(0)]);
        assert_eq!(steps_outside(TATTOOS, false, 1), vec![Off, Custom(0)]);
        let all = steps_outside(TOPS, true, 2);
        assert_eq!(next_step(&all, Some(Before), false), Some(Custom(0)));
        assert_eq!(next_step(&all, Some(Custom(1)), false), Some(Before));

        // Without tattoos of her own: the first press brings the first set.
        assert_eq!(next_step(&steps_outside(TATTOOS, false, 1), Some(Before), true), Some(Custom(0)));
    }

    #[test]
    fn the_same_items_in_any_order() {
        assert!(same_items(&[p(1, TOP), p(2, TOP)], &[p(2, TOP), p(1, TOP)]));
        assert!(!same_items(&[p(1, TOP)], &[]));
    }
}
