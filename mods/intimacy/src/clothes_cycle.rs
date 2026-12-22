//! The clothes keys (VISF+ 3.1.0): in a scene, four keys change what the scene's woman wears, one
//! category each: top, bottom, shoes, tattoos. Every press brings an entry by chance, none twice
//! before all were there (VISF+ 3.5.0, `clothes_draw`). A double press goes back: the last pieces,
//! her own, off; a single one therefore counts once no second press can follow any more.
//!
//! The custom pieces come from `intimacy-clothes.txt` next to the game, a plain text file with
//! one line per entry (`Name = piece`) and `//` and `#` comments; it is read again whenever it
//! changed. A piece is an item ID (`ITEM` or `ITEM:VARIANT`) or `girl:Name`: everything that
//! woman of the Fappages roster wears in the category, read from her look in the running game.
//!
//! The game knows an NPC piece only while the wardrobe of a ped model that has it is loaded. The
//! models of the known pieces are in `clothes_data`; their look is asked for when an entry comes
//! up (and already one press earlier), and the entry goes on as soon as the game knows its pieces.
//!
//! What was chosen for a woman with a name is saved (`clothes_saved`) and goes on her again when
//! she appears the next time (VISF+ 3.1.3).
//!
//! The Lucia you play has her own keeper (`clothes_lucia`, VISF+ 3.2.0).
//!
//! `undress` does the dressing and remembers what comes back at the scene's end. What the women
//! of the scenes wore is written to `intimacy-clothes-seen.txt`, ready to be copied.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::clothes_choice::{BOTTOMS, CATEGORIES, SHOES, TATTOOS, TOPS, clothes_category};
use crate::clothes_data::{PIECE_MODELS, TATTOO_ITEMS};
use crate::clothes_draw::{self, Round};
use crate::clothes_saved::{self, Fate, Saved, Set};
use crate::item_info;
use crate::undress::{Pick, Piece};

pub const FILE_NAME: &str = "intimacy-clothes.txt";
const SEEN_NAME: &str = "intimacy-clothes-seen.txt";
const CATALOG_NAME: &str = "intimacy-clothes-catalog.txt";
const DEFAULT_TEXT: &str = include_str!("../clothes/intimacy-clothes.txt");
/// The HUD's word for each category, and the section names in the file.
pub const TITLES: [&str; CATEGORIES] = ["TOP", "BOTTOM", "SHOES", "TATTOOS"];
const SECTIONS: [&str; CATEGORIES] = ["Tops", "Bottoms", "Shoes", "Tattoos"];
/// Files that are not in are asked for again this often, for at most this long.
const REASK_MS: u64 = 1_000;
pub const TIMEOUT_MS: u64 = 12_000;

// ---------------------------------------------------------------------------------------------
// The text file

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spec {
    /// Everything this woman of the Fappages roster wears in the category.
    Girl(String),
    /// One piece; `variant` 0 = the file names none, `model` 0 = the file names none.
    Item { item: u32, variant: u32, model: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub specs: Vec<Spec>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub cats: [Vec<Entry>; CATEGORIES],
    /// Numbers of the lines that could not be read.
    pub bad_lines: Vec<usize>,
}

/// Pure: the line without its comment (`//` and `#` start one anywhere, `;` at the beginning).
pub fn without_comment(line: &str) -> &str {
    let end = [line.find("//"), line.find('#')].into_iter().flatten().min().unwrap_or(line.len());
    let text = line[..end].trim();
    if text.starts_with(';') { "" } else { text }
}

fn section_of(name: &str) -> Option<usize> {
    match name.trim().to_lowercase().as_str() {
        "tops" | "top" | "bras" | "oberteile" | "oberteil" => Some(TOPS),
        "bottoms" | "bottom" | "pants" | "unterteile" | "unterteil" | "hosen" => Some(BOTTOMS),
        "shoes" | "shoe" | "schuhe" | "legs" => Some(SHOES),
        "tattoos" | "tattoo" => Some(TATTOOS),
        _ => None,
    }
}

fn hex32(text: &str) -> Option<u32> {
    let t = text.trim();
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    (1..=8).contains(&t.len()).then(|| u32::from_str_radix(t, 16).ok()).flatten()
}

/// Pure: one piece of a line: `girl:Name`, `ITEM`, `ITEM:VARIANT`, `ITEM:VARIANT@MODEL`.
pub fn parse_spec(text: &str) -> Option<Spec> {
    let t = text.trim();
    if let Some((word, name)) = t.split_once(':') {
        if word.trim().eq_ignore_ascii_case("girl") {
            let name = name.trim();
            return (!name.is_empty()).then(|| Spec::Girl(name.to_owned()));
        }
    }
    let (ids, model) = match t.split_once('@') {
        Some((ids, key)) => {
            let key = key.trim();
            let key = key.strip_prefix("0x").or_else(|| key.strip_prefix("0X")).unwrap_or(key);
            (ids, u64::from_str_radix(key, 16).ok().filter(|k| *k != 0)?)
        }
        None => (t, 0),
    };
    let (item, variant) = match ids.split_once(':') {
        Some((i, v)) => (hex32(i)?, hex32(v)?),
        None => (hex32(ids)?, 0),
    };
    (item != 0).then_some(Spec::Item { item, variant, model })
}

/// What a line of the file is.
pub enum Line {
    Nothing,
    /// `[Tops]` and so on; `None`: an unknown section.
    Section(Option<usize>),
    Entry(Entry),
    Bad,
}

/// Pure: one line of the file, in the section it stands in.
pub fn read_line(line: &str, section: Option<usize>) -> Line {
    let line = without_comment(line);
    if line.is_empty() {
        return Line::Nothing;
    }
    if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
        return Line::Section(section_of(name));
    }
    let (name, pieces) = match line.split_once('=') {
        Some((name, pieces)) => (name.trim(), pieces),
        None => ("", line),
    };
    let specs: Option<Vec<Spec>> = pieces.split(['+', ',']).map(parse_spec).collect();
    match (section, specs) {
        (Some(_), Some(specs)) if !specs.is_empty() => {
            let name = if name.is_empty() { pieces.trim() } else { name };
            Line::Entry(Entry { name: name.to_owned(), specs })
        }
        _ => Line::Bad,
    }
}

/// Pure: the file's entries. A line outside a section, without pieces, or with a piece that
/// cannot be read is left out as a whole and its number noted.
pub fn parse(text: &str) -> List {
    let mut list = List::default();
    let mut section: Option<usize> = None;
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        match (read_line(line, section), section) {
            (Line::Nothing, _) => {}
            (Line::Section(s), _) => {
                section = s;
                if s.is_none() {
                    list.bad_lines.push(n + 1);
                }
            }
            (Line::Entry(e), Some(cat)) => list.cats[cat].push(e),
            _ => list.bad_lines.push(n + 1),
        }
    }
    list
}

struct Loaded {
    stamp: Option<SystemTime>,
    list: Arc<List>,
    /// Lines nobody was told about yet.
    tell: bool,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

pub fn file_beside(name: &str) -> Option<PathBuf> {
    crate::keybinds::ini_path().and_then(|p| p.parent().map(|d| d.join(name)))
}

/// Writes the starter file if there is none (so that it can be edited before the first scene).
pub fn ensure_file() {
    if let Some(path) = file_beside(FILE_NAME) {
        if !path.exists() {
            let text = DEFAULT_TEXT.replace("\r\n", "\n").replace('\n', "\r\n");
            match std::fs::write(&path, text) {
                Ok(()) => tracing::info!("intimacy[clothes]: {} written with its starter content", path.display()),
                Err(e) => tracing::warn!("intimacy[clothes]: could not write {}: {e}", path.display()),
            }
        }
    }
}

/// The entries of the file as it is now (read again only when it changed), and the unreadable
/// lines once per reading.
fn entries() -> (Arc<List>, Vec<usize>) {
    let path = file_beside(FILE_NAME);
    let stamp = path.as_ref().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
    let Ok(mut loaded) = LOADED.lock() else { return (Arc::default(), Vec::new()) };
    if loaded.as_ref().is_none_or(|l| l.stamp != stamp) {
        let text = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_else(|| DEFAULT_TEXT.to_owned());
        let list = parse(&text);
        tracing::info!(
            "intimacy[clothes]: {FILE_NAME}: {} tops, {} bottoms, {} shoes, {} tattoo sets; lines not understood: {:?}",
            list.cats[TOPS].len(),
            list.cats[BOTTOMS].len(),
            list.cats[SHOES].len(),
            list.cats[TATTOOS].len(),
            list.bad_lines
        );
        *loaded = Some(Loaded { stamp, tell: !list.bad_lines.is_empty(), list: Arc::new(list) });
    }
    let Some(l) = loaded.as_mut() else { return (Arc::default(), Vec::new()) };
    let bad = if std::mem::take(&mut l.tell) { l.list.bad_lines.clone() } else { Vec::new() };
    (l.list.clone(), bad)
}

/// `entries`, with a message in the HUD about lines that cannot be read.
pub fn entries_told() -> Arc<List> {
    let (list, bad) = entries();
    if !bad.is_empty() {
        let lines: Vec<String> = bad.iter().take(6).map(|n| n.to_string()).collect();
        crate::undress::request_toast("CLOTHES", &format!("{FILE_NAME}: line {} not understood", lines.join(", ")), 6.0);
    }
    list
}

/// The entries as last read, without looking at the file again.
fn entries_kept() -> Arc<List> {
    LOADED.lock().ok().and_then(|l| l.as_ref().map(|l| l.list.clone())).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// The order of the steps

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Off,
    /// Her own pieces.
    Before,
    /// Entry `n` of the file (from 0).
    Custom(usize),
}

/// Pure: the steps of a category. "As before" is left out if she had nothing there.
pub fn steps(has_own: bool, customs: usize) -> Vec<Step> {
    let own = has_own.then_some(Step::Before);
    std::iter::once(Step::Off).chain(own).chain((0..customs).map(Step::Custom)).collect()
}

/// Pure: the next step. `now` is the last one chosen; without one (the first press) she counts as
/// "off" if she wears nothing there, so that the press changes something, else the press is "off".
/// `None`: there is nothing to change to.
pub fn next_step(steps: &[Step], now: Option<Step>, bare: bool) -> Option<Step> {
    if steps.len() == 1 && bare {
        return None;
    }
    let at = match now.and_then(|n| steps.iter().position(|s| *s == n)) {
        Some(i) => i,
        None if bare => 0,
        None => steps.len() - 1,
    };
    Some(steps[(at + 1) % steps.len()])
}

/// Pure: the step of a saved outfit (VISF+ 3.2.1): the round goes on from there. `None`: the entry
/// is no longer in the list.
pub fn step_of(saved: Option<&Saved>, list: &[Entry]) -> Option<Step> {
    match saved {
        None => Some(Step::Before),
        Some(s) if s.specs.is_empty() => Some(Step::Off),
        Some(s) => step_named(&s.name, list),
    }
}

/// Pure: the step with this name in the HUD.
fn step_named(name: &str, list: &[Entry]) -> Option<Step> {
    match name {
        OFF => Some(Step::Off),
        ORIGINAL => Some(Step::Before),
        // (A name from the saved file is without the signs that mean something there.)
        _ => {
            let plain = clothes_saved::plain_name(name);
            list.iter().position(|e| e.name == name || clothes_saved::plain_name(&e.name) == plain).map(Step::Custom)
        }
    }
}

/// An entry whose pieces the game does not have is passed over: the next one by chance.
pub fn skip_never(cat: usize, list: &[Entry], step: Step, now_ms: u64) -> Step {
    let Step::Custom(mut n) = step else { return step };
    for _ in 0..4 {
        match resolve(&list[n], cat, now_ms) {
            Ready::Never(why) => tracing::info!("intimacy[clothes]: '{}' is passed over: {why}", list[n].name),
            _ => break,
        }
        let Some(m) = clothes_draw::draw(cat, list, Some(n)) else { break };
        n = m;
    }
    Step::Custom(n)
}

/// Two presses within this time are a double press.
pub const DOUBLE_MS: u64 = 300;

/// What a key press turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Next,
    Back,
}

/// Pure, every frame: `first` = when a press came that may still become a double press. Returns
/// the new `first` and what was decided in this frame.
fn decide(first: Option<u64>, pressed: bool, now_ms: u64) -> (Option<u64>, Option<Turn>) {
    match (first, pressed) {
        // (Too late for a double press, in a slow frame: the first one counts, the second waits.)
        (Some(t), true) if now_ms.saturating_sub(t) > DOUBLE_MS => (Some(now_ms), Some(Turn::Next)),
        (Some(_), true) => (None, Some(Turn::Back)),
        (Some(t), false) if now_ms.saturating_sub(t) > DOUBLE_MS => (None, Some(Turn::Next)),
        (None, true) => (Some(now_ms), None),
        (first, false) => (first, None),
    }
}

static FIRST_PRESS: Mutex<[Option<u64>; CATEGORIES]> = Mutex::new([None; CATEGORIES]);

/// Frame thread, every frame of a scene, for every category: was its key pressed in this frame,
/// and which way does it go?
pub fn turn(cat: usize, pressed: bool, now_ms: u64) -> Option<Turn> {
    let mut first = FIRST_PRESS.lock().ok()?;
    let (next, turn) = decide(first[cat], pressed, now_ms);
    first[cat] = next;
    turn
}

// ---------------------------------------------------------------------------------------------
// The pieces of an entry

/// Looks to be loaded on the game's main thread: model number, look, and the woman whose pieces
/// are to be read from it.
struct LookJob {
    model: u32,
    look: [u8; 12],
    girl: Option<String>,
}

static JOBS: Mutex<Vec<LookJob>> = Mutex::new(Vec::new());
static JOBS_WAIT: AtomicBool = AtomicBool::new(false);
/// What the women of the roster wear, read from their looks: `(item, variant)` by name.
static GIRLS: Mutex<Option<HashMap<String, Vec<(u32, u32)>>>> = Mutex::new(None);
/// What was asked for and when: `(model key, look, time)`.
static ASKED: Mutex<Vec<(u64, u32, u64)>> = Mutex::new(Vec::new());
/// In `ASKED`: "the look of roster woman n", counted from here.
const GIRL_LOOK: u32 = 0x8000_0000;

pub fn main_thread_waits() -> bool {
    JOBS_WAIT.load(Ordering::Acquire)
}

/// The game's main thread (the streaming-safe tick of `undress::hook_every_frame_stream`).
pub fn main_thread_work() {
    if !JOBS_WAIT.swap(false, Ordering::AcqRel) {
        return;
    }
    let jobs = JOBS.lock().map(|mut j| std::mem::take(&mut *j)).unwrap_or_default();
    for job in jobs {
        // (A wardrobe that is in already: asking again would only cost a hitch.)
        if job.girl.is_none() && crate::rva::has_look_loaded(job.model, &job.look) {
            continue;
        }
        let (look, loaded) = crate::rva::request_load_look_on_stream_thread(job.model, job.look);
        let Some(girl) = job.girl.filter(|_| loaded) else { continue };
        let Some(pieces) = undress_wardrobe::swap::pieces_of_look(&look).filter(|p| !p.is_empty()) else { continue };
        let shown: Vec<String> = pieces.iter().map(|(i, v)| format!("{i:08X}:{v:08X}")).collect();
        tracing::info!("intimacy[clothes]: '{girl}' wears {} pieces: {}", pieces.len(), shown.join(" "));
        if let Ok(mut girls) = GIRLS.lock() {
            girls.get_or_insert_with(HashMap::new).insert(girl, pieces);
        }
    }
}

/// Not asked for within the last `REASK_MS`?
fn due(key: u64, look: u32, now_ms: u64) -> bool {
    let Ok(mut asked) = ASKED.lock() else { return false };
    if let Some(a) = asked.iter_mut().find(|a| a.0 == key && a.1 == look) {
        if now_ms.saturating_sub(a.2) < REASK_MS {
            return false;
        }
        a.2 = now_ms;
        return true;
    }
    asked.push((key, look, now_ms));
    true
}

fn queue(job: LookJob) {
    if let Ok(mut jobs) = JOBS.lock() {
        jobs.push(job);
        JOBS_WAIT.store(true, Ordering::Release);
    }
}

/// Asks the game for a model's wardrobe (any look of it brings all of its pieces). `false`: the
/// game has no such model.
fn ask_model(key: u64, look: u32, now_ms: u64) -> bool {
    let Some((model, _)) = crate::rva::lookup_model(key) else { return false };
    if due(key, look, now_ms) {
        if let Some(look) = crate::rva::default_model_look(model, look) {
            queue(LookJob { model, look, girl: None });
        }
    }
    true
}

/// How far an entry is.
pub enum Ready {
    Pieces(Vec<Piece>),
    Loading,
    /// It cannot be put on; the reason for the HUD.
    Never(String),
}

/// Pure: the models the game may know an NPC piece from.
fn models_of(item: u32) -> Vec<u64> {
    let from = PIECE_MODELS.partition_point(|p| p.0 < item);
    PIECE_MODELS[from..].iter().take_while(|p| p.0 == item).map(|p| p.1).collect()
}

/// Asks for whatever the game needs to know this item.
fn ask_item(item: u32, model: u64, now_ms: u64) -> bool {
    let mut keys = models_of(item);
    if model != 0 {
        keys.insert(0, model);
    }
    if keys.is_empty() {
        // A shop piece: Lucia's wardrobe.
        return (0..4).fold(false, |ok, look| ask_model(crate::rva::LUCIA_MODEL_KEY, look, now_ms) || ok);
    }
    keys.into_iter().fold(false, |ok, key| ask_model(key, 0, now_ms) || ok)
}

/// Asks for a piece she wore or was given before.
pub fn ask_piece(item: u32, now_ms: u64) {
    let model = SOURCES.lock().ok().and_then(|s| s.as_ref()?.get(&item).copied()).unwrap_or(0);
    ask_item(item, model, now_ms);
}

pub fn category_of(p: &Piece) -> Option<usize> {
    clothes_category(p.slot).or_else(|| item_info::is_tattoo(p).then_some(TATTOOS))
}

/// Where pieces came from that are in no table (the tattoos of NPCs): the model that has them.
static SOURCES: Mutex<Option<HashMap<u32, u64>>> = Mutex::new(None);

fn note_source(item: u32, model: u64) {
    if model != 0 {
        if let Ok(mut s) = SOURCES.lock() {
            s.get_or_insert_with(HashMap::new).insert(item, model);
        }
    }
}

/// A piece as a line can name it: with its model if the mod would not know it otherwise.
fn spec_of(p: &Piece) -> Spec {
    let known = TATTOO_ITEMS.binary_search(&p.item).is_ok() || !models_of(p.item).is_empty();
    let model = if known { 0 } else { SOURCES.lock().ok().and_then(|s| s.as_ref()?.get(&p.item).copied()).unwrap_or(0) };
    Spec::Item { item: p.item, variant: p.variant, model }
}

fn girls_pieces(name: &str, cat: usize, now_ms: u64) -> Ready {
    let Some(idx) = crate::partner_swap::roster_index_of(name) else {
        return Ready::Never(format!("no woman called '{name}' on Fappages"));
    };
    let girl = crate::partner_swap::girl(idx);
    let ask = || {
        let Some((model, _)) = crate::rva::lookup_model(girl.model_key) else { return false };
        if due(girl.model_key, GIRL_LOOK + idx as u32, now_ms) {
            if let Some(look) = crate::partner_swap::look_of(&girl) {
                queue(LookJob { model, look, girl: Some(girl.name.to_owned()) });
            }
        }
        true
    };
    let read = GIRLS.lock().ok().and_then(|g| g.as_ref().and_then(|g| g.get(girl.name).cloned()));
    let Some(pairs) = read else {
        return if ask() { Ready::Loading } else { Ready::Never(format!("{name} is not in the game right now")) };
    };
    // The game knows her pieces as long as her wardrobe is loaded (all of them at once).
    let known: Vec<Piece> = pairs.iter().filter_map(|&(item, variant)| item_info::piece(item, variant)).collect();
    if known.len() * 2 < pairs.len() {
        ask();
        return Ready::Loading;
    }
    let pieces: Vec<Piece> = known.into_iter().filter(|p| category_of(p) == Some(cat)).collect();
    if pieces.is_empty() {
        return Ready::Never(format!("{name} wears none"));
    }
    for p in &pieces {
        note_source(p.item, girl.model_key);
    }
    Ready::Pieces(pieces)
}

pub fn resolve(entry: &Entry, cat: usize, now_ms: u64) -> Ready {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut loading = false;
    for spec in &entry.specs {
        match spec {
            Spec::Girl(name) => match girls_pieces(name, cat, now_ms) {
                Ready::Pieces(p) => pieces.extend(p),
                Ready::Loading => loading = true,
                never => return never,
            },
            Spec::Item { item, variant, model } => match item_info::piece(*item, *variant) {
                Some(p) => {
                    note_source(*item, *model);
                    pieces.push(p);
                }
                None if ask_item(*item, *model, now_ms) => loading = true,
                None => return Ready::Never(format!("{item:08X} is not in the game right now")),
            },
        }
    }
    if loading { Ready::Loading } else { Ready::Pieces(pieces) }
}

// ---------------------------------------------------------------------------------------------
// The keys

/// An entry whose files are not in yet.
#[derive(Clone, Copy)]
struct Waiting {
    cat: usize,
    n: usize,
    since_ms: u64,
}

struct Keys {
    ped: usize,
    now: [Option<Step>; CATEGORIES],
    /// `now` is what she wore before something else undressed her (the scene's start, the clothes
    /// key, the outfit key).
    resume: [bool; CATEGORIES],
    /// What was given to `undress` for a category, as the HUD names it (`undress` drops a choice
    /// when the clothes key or the outfit key decides again: then the steps start over).
    given: [Option<String>; CATEGORIES],
    waiting: Option<Waiting>,
    /// What a double press goes back to (VISF+ 3.5.0).
    round: [Round; CATEGORIES],
    /// The category whose key was pressed last: what the delete key means.
    last: Option<usize>,
}

impl Keys {
    const fn new(ped: usize) -> Self {
        Self { ped, now: [None; CATEGORIES], resume: [false; CATEGORIES], given: [const { None }; CATEGORIES], waiting: None, round: [const { Round::new() }; CATEGORIES], last: None }
    }
}

/// Where the round stood at the end of her last scene, for a woman without a saved outfit.
static PLACES: Mutex<Vec<KeptNames>> = Mutex::new(Vec::new());

/// The steps start over, but for where she was (`reset`).
fn note_place(keys: &Keys) {
    let Some(handle) = crate::rva::entity_handle(keys.ped).filter(|_| keys.given.iter().any(Option::is_some)) else { return };
    let Ok(mut places) = PLACES.lock() else { return };
    let i = places.iter().position(|k| k.0 == keys.ped && k.1 == handle);
    let mut names = i.map(|i| places.swap_remove(i).2).unwrap_or_default();
    for (cat, name) in names.iter_mut().enumerate() {
        if keys.given[cat].as_deref().is_some_and(|g| g != OFF || cat == TATTOOS) {
            *name = keys.given[cat].clone();
        }
    }
    places.retain(|k| k.0 != keys.ped && crate::rva::is_ped_live(k.0));
    places.push((keys.ped, handle, names));
}

/// Where the round goes on in a new scene: at what she wears since the last one. `None`: from
/// the beginning.
fn place_of(ped: usize, cat: usize, list: &[Entry], woman: Option<&str>) -> Option<Step> {
    if let Some(woman) = woman {
        let book = clothes_saved::load();
        return book.get(woman).and_then(|set| set[cat].as_ref()).and_then(|s| step_of(Some(s), list));
    }
    let handle = crate::rva::entity_handle(ped)?;
    let places = PLACES.lock().ok()?;
    let names = &places.iter().find(|k| k.0 == ped && k.1 == handle)?.2;
    step_named(names[cat].as_deref()?, list)
}

/// Each pair owns its pending loads and double presses. A temporary outfit must not
/// overwrite the booking's saved outfit or take the booking lock from the frame thread.
pub(crate) struct PairOutfit {
    keys: Keys,
    first: [Option<u64>; CATEGORIES],
    woman: &'static str,
}

impl PairOutfit {
    pub fn new(ped: usize, woman: &'static str) -> Self {
        Self { keys: Keys::new(ped), first: [None; CATEGORIES], woman }
    }

    pub fn input(&mut self, cat: usize, pressed: bool, now: u64) {
        let (first, turn) = decide(self.first[cat], pressed, now);
        self.first[cat] = first;
        let ped = self.keys.ped;
        if let Some(turn) = turn.filter(|_| crate::rva::is_ped_live(ped)) {
            if let Some((title, text)) = press_for(&mut self.keys, cat, ped, turn, now, Some(self.woman), false) {
                crate::scene_toast(title, &text, 3.);
            }
        }
    }

    pub fn tick(&mut self, now: u64, editing: bool) {
        let ped = self.keys.ped;
        if !editing { self.first = [None; CATEGORIES]; }
        if self.keys.last.is_none() { return }
        let msg = crate::undress::take_failed_choice(ped)
            .map(|cat| (TITLES[cat], "Some pieces do not go on her".to_owned()))
            .or_else(|| tick_pending(&mut self.keys, ped, now, false));
        if let Some((title, text)) = msg.filter(|_| editing) {
            crate::scene_toast(title, &text, 3.);
        }
    }

    pub fn rows(&self) -> Vec<(&'static str, String)> {
        outfit_rows(self.keys.ped, &self.keys.given, self.keys.waiting)
    }
}

static KEYS: Mutex<Keys> = Mutex::new(Keys::new(0));

/// The HUD panel's words (VISF+ 3.1.1).
const ROWS: [&str; CATEGORIES] = ["Top", "Bottom", "Shoes", "Tattoos"];
pub const OFF: &str = "Off";
pub const ORIGINAL: &str = "Original";

/// What a woman kept after a scene, as the HUD names it: ped, entity handle, name per category.
type KeptNames = (usize, u32, [Option<String>; CATEGORIES]);
static KEPT_NAMES: Mutex<Vec<KeptNames>> = Mutex::new(Vec::new());

fn kept_names(ped: usize) -> [Option<String>; CATEGORIES] {
    let handle = crate::rva::entity_handle(ped);
    let names = KEPT_NAMES.lock().ok();
    names.and_then(|n| n.iter().find(|k| k.0 == ped && Some(k.1) == handle).map(|k| k.2.clone())).unwrap_or_default()
}

/// The scene is over and `ped` keeps what was chosen (before `undress` ends the scene for her):
/// the names for the HUD of her next scene, and her saved outfit.
pub fn note_kept(ped: usize) {
    save_now(ped);
    let Some(handle) = crate::rva::entity_handle(ped) else { return };
    let mut names = kept_names(ped);
    if let Ok(keys) = KEYS.lock() {
        for cat in (0..CATEGORIES).filter(|_| keys.ped == ped) {
            // (Clothes that were "off" at the end: she goes on in what she came with.)
            let off = cat != TATTOOS && keys.given[cat].as_deref() == Some(OFF);
            if keys.given[cat].is_some() && !off && crate::undress::clothes_state(ped, cat).chosen {
                names[cat] = keys.given[cat].clone();
            }
        }
    }
    set_kept_names(ped, handle, names);
}

pub fn set_kept_names(ped: usize, handle: u32, names: [Option<String>; CATEGORIES]) {
    if let Ok(mut list) = KEPT_NAMES.lock() {
        list.retain(|k| k.0 != ped && crate::rva::is_ped_live(k.0));
        list.push((ped, handle, names));
    }
}

/// Pure: what the HUD panel shows for a category. `given` = what was chosen last, `loading` = the
/// entry whose files are not in yet. Tattoos only say whether they are her own.
fn row_text(cat: usize, given: Option<&str>, bare: bool, loading: Option<&str>) -> String {
    let word = |name: &str| if cat == TATTOOS && name != OFF && name != ORIGINAL { "Individual".to_owned() } else { name.to_owned() };
    match (loading, given) {
        (Some(name), _) => format!("{} ...", word(name)),
        (None, Some(name)) => word(name),
        (None, None) if bare => OFF.to_owned(),
        (None, None) => ORIGINAL.to_owned(),
    }
}

/// For the HUD panel: her top, bottom, shoes and tattoos, once the clothes keys changed one of
/// them (else empty).
pub fn hud_rows(ped: usize) -> Vec<(&'static str, String)> {
    if ped == 0 {
        return Vec::new();
    }
    let (given, waiting) = match KEYS.lock() {
        Ok(k) if k.ped == ped => (k.given.clone(), k.waiting),
        _ => Default::default(),
    };
    outfit_rows(ped, &given, waiting)
}

fn outfit_rows(ped: usize, given: &[Option<String>; CATEGORIES], waiting: Option<Waiting>) -> Vec<(&'static str, String)> {
    if given.iter().all(Option::is_none) && waiting.is_none() && !crate::undress::keeps_chosen(ped) {
        return Vec::new();
    }
    let states: Vec<_> = (0..CATEGORIES).map(|cat| crate::undress::clothes_state(ped, cat)).collect();
    if waiting.is_none() && !states.iter().any(|s| s.chosen || s.kept) {
        return Vec::new();
    }
    let list = entries_kept();
    let kept = kept_names(ped);
    (0..CATEGORIES)
        .map(|cat| {
            let loading = waiting.filter(|w| w.cat == cat).and_then(|w| list.cats[cat].get(w.n)).map(|e| e.name.as_str());
            let given = match states[cat] {
                s if s.chosen => given[cat].as_deref(),
                // She wears again what she kept from the scene before.
                s if s.kept && !s.bare => kept[cat].as_deref().or(Some("Custom")),
                _ => None,
            };
            (ROWS[cat], row_text(cat, given, states[cat].bare, loading))
        })
        .collect()
}

/// Pure: how the HUD names a step.
pub fn label(step: Step, list: &[Entry]) -> String {
    match step {
        Step::Off => OFF.to_owned(),
        Step::Before => ORIGINAL.to_owned(),
        Step::Custom(n) => {
            format!("Custom {}/{}: {}", n + 1, list.len(), list.get(n).map(|e| e.name.as_str()).unwrap_or("?"))
        }
    }
}

/// `label` of entry `n`, which may have left the file meanwhile.
pub fn custom_label(n: usize, cat: usize, name: &str) -> String {
    format!("Custom {}/{}: {name}", n + 1, entries_kept().cats[cat].len())
}

/// An outfit's category as it is saved.
pub fn saved_as(name: &str, pieces: &[Piece]) -> Saved {
    Saved { name: name.to_owned(), specs: pieces.iter().map(spec_of).collect() }
}

fn put_on(ped: usize, cat: usize, pieces: &[Piece], name: &str) {
    let shown: Vec<String> = pieces.iter().map(|p| format!("{:08X}:{:08X} ({:08X})", p.item, p.variant, p.slot)).collect();
    tracing::info!("intimacy[clothes]: {} of ped={ped:#x} -> {name}: {}", SECTIONS[cat], shown.join(" "));
    crate::undress::choose_clothes(ped, cat, Pick::Pieces(pieces));
}

/// Frame thread: the key of category `cat` was pressed (once or twice, `turn`) in a scene with the
/// woman `ped`. Returns what the HUD shows: title and text.
pub fn press(cat: usize, ped: usize, turn: Turn, now_ms: u64) -> Option<(&'static str, String)> {
    if cat >= CATEGORIES || !crate::rva::is_ped_live(ped) {
        return None;
    }
    let woman = saved_name(ped);
    let mut keys = KEYS.lock().ok()?;
    press_for(&mut keys, cat, ped, turn, now_ms, woman, true)
}

fn press_for(keys: &mut Keys, cat: usize, ped: usize, turn: Turn, now_ms: u64,
    woman: Option<&str>, main: bool) -> Option<(&'static str, String)> {
    let title = TITLES[cat];
    let list = entries_told();
    let customs = &list.cats[cat];
    let state = crate::undress::clothes_state(ped, cat);
    if keys.ped != ped {
        *keys = Keys::new(ped);
    }
    if keys.given[cat].is_some() && !state.chosen {
        // The clothes key or the outfit key took it off again.
        keys.given[cat] = None;
        keys.resume[cat] = true;
    }
    if keys.now[cat].is_none() {
        keys.now[cat] = place_of(ped, cat, customs, woman);
        keys.resume[cat] = keys.now[cat].is_some();
    }
    // (An entry she still waits for counts as chosen: another press goes on from it.)
    if keys.waiting.is_some_and(|w| w.cat == cat) {
        keys.waiting = None;
    }
    let all = steps(state.has_own, customs.len());
    let resume = std::mem::take(&mut keys.resume[cat]);
    let now = keys.now[cat];
    let Some(step) = keys.round[cat].go(turn, now, resume, state.bare, &all, customs, |at| clothes_draw::draw(cat, customs, at)) else {
        return Some((title, format!("Nothing to put on (see {FILE_NAME})")));
    };
    let step = if turn == Turn::Next { skip_never(cat, customs, step, now_ms) } else { step };
    keys.now[cat] = Some(step);
    keys.last = Some(cat);
    let mut text = label(step, customs);
    match step {
        Step::Off => {
            crate::undress::choose_clothes(ped, cat, Pick::Off);
            keys.given[cat] = Some(OFF.to_owned());
        }
        Step::Before => {
            crate::undress::choose_clothes(ped, cat, Pick::Own);
            keys.given[cat] = Some(ORIGINAL.to_owned());
        }
        Step::Custom(n) => match resolve(&customs[n], cat, now_ms) {
            Ready::Pieces(pieces) => {
                put_on(ped, cat, &pieces, &customs[n].name);
                keys.given[cat] = Some(customs[n].name.clone());
            }
            Ready::Loading => {
                keys.waiting = Some(Waiting { cat, n, since_ms: now_ms });
                text.push_str(" - loading...");
            }
            Ready::Never(why) => text = format!("{text} - {why}"),
        },
    }
    tracing::info!("intimacy[clothes]: key {} -> {text} (ped={ped:#x})", SECTIONS[cat]);
    if main { SAVE_AT_MS.store(now_ms + SAVE_AFTER_MS, Ordering::Relaxed); }
    // What the next press brings is chosen and loaded already now.
    load_ahead(cat, customs, step, now_ms);
    Some((title, text))
}

pub fn load_ahead(cat: usize, customs: &[Entry], step: Step, now_ms: u64) {
    let at = match step {
        Step::Custom(n) => Some(n),
        _ => None,
    };
    if let Some(entry) = clothes_draw::ahead(cat, customs, at).and_then(|n| customs.get(n)) {
        let _ = resolve(entry, cat, now_ms);
    }
}

/// The delete key's question and its deed for the entry she wears (`None`: no entry of the list).
/// `Ok(true)`: it is gone, the next one by chance follows.
pub fn ask_or_delete(cat: usize, entry: Option<&Entry>, now_ms: u64) -> Result<bool, String> {
    let Some(entry) = entry else { return Err("She wears nothing from the list there".to_owned()) };
    if !clothes_draw::confirmed(cat, entry, now_ms) {
        return Err(format!("Delete '{}' from the list? Press again", entry.name));
    }
    clothes_draw::delete(cat, SECTIONS[cat], entry).map(|()| true).map_err(|why| format!("Not deleted: {why}"))
}

/// Frame thread (VISF+ 3.5.0): the delete key in a scene: the piece the last clothes key brought
/// leaves `intimacy-clothes.txt` for good, and the next one by chance goes on her.
pub fn delete_worn(ped: usize, now_ms: u64) -> (&'static str, String) {
    let (cat, at) = match KEYS.lock() {
        Ok(k) if k.ped == ped && k.last.is_some() => (k.last.unwrap_or(0), k.now[k.last.unwrap_or(0)]),
        _ => return ("OUTFIT", "Choose a piece with the clothes keys first".to_owned()),
    };
    let list = entries_told();
    let entry = match at {
        Some(Step::Custom(n)) => list.cats[cat].get(n),
        _ => None,
    };
    match ask_or_delete(cat, entry, now_ms) {
        Err(text) => (TITLES[cat], text),
        Ok(_) => {
            let name = entry.map(|e| e.name.clone()).unwrap_or_default();
            if let Ok(mut k) = KEYS.lock() {
                k.now[cat] = None;
                k.resume[cat] = false;
            }
            // (Without another entry: her own.)
            let more = entries().0.cats[cat].len();
            let next = press(cat, ped, if more > 0 { Turn::Next } else { Turn::Back }, now_ms).map(|(_, t)| t).unwrap_or_default();
            (TITLES[cat], format!("'{name}' deleted. {next}"))
        }
    }
}

/// Frame thread, every frame: puts on an entry whose files have come in, and tells when
/// something did not work. Returns a message for the HUD.
pub fn tick(scene_active: bool, ped: usize, now_ms: u64) -> Option<(&'static str, String)> {
    tick_saved(scene_active.then_some(ped), now_ms);
    if !scene_active {
        return None;
    }
    // A moment after the last press (so that a game closed in the middle of a scene loses nothing).
    let at = SAVE_AT_MS.load(Ordering::Relaxed);
    if at != 0 && now_ms >= at {
        SAVE_AT_MS.store(0, Ordering::Relaxed);
        save_now(ped);
    }
    if let Some(cat) = crate::undress::take_failed_choice(ped) {
        return Some((TITLES[cat], "Some pieces do not go on her".to_owned()));
    }
    let mut keys = KEYS.lock().ok()?;
    tick_pending(&mut keys, ped, now_ms, true)
}

fn tick_pending(keys: &mut Keys, ped: usize, now_ms: u64, main: bool) -> Option<(&'static str, String)> {
    let w = keys.waiting?;
    let list = entries_kept();
    let entry = list.cats[w.cat].get(w.n).filter(|_| keys.ped == ped);
    let Some(entry) = entry else {
        keys.waiting = None;
        return None;
    };
    let text = label(Step::Custom(w.n), &list.cats[w.cat]);
    let text = match resolve(entry, w.cat, now_ms) {
        Ready::Pieces(pieces) => {
            put_on(ped, w.cat, &pieces, &entry.name);
            keys.given[w.cat] = Some(entry.name.clone());
            if main { SAVE_AT_MS.store(now_ms + SAVE_AFTER_MS, Ordering::Relaxed); }
            text
        }
        Ready::Never(why) => {
            tracing::info!("intimacy[clothes]: '{}' cannot be put on: {why}", entry.name);
            format!("{text} - {why}")
        }
        Ready::Loading if now_ms.saturating_sub(w.since_ms) >= TIMEOUT_MS => {
            tracing::warn!("intimacy[clothes]: '{}' did not load within {TIMEOUT_MS} ms: {:X?}", entry.name, entry.specs);
            format!("{text} - did not load")
        }
        Ready::Loading => return None,
    };
    keys.waiting = None;
    Some((TITLES[w.cat], text))
}

/// The scene ended, or the woman turns into somebody else: the steps start over. (The clothes
/// themselves come back with everything else the scene changed.)
pub fn reset() {
    if let Ok(mut keys) = KEYS.lock() {
        note_place(&keys);
        *keys = Keys::new(0);
    }
    if let Ok(mut first) = FIRST_PRESS.lock() {
        *first = [None; CATEGORIES];
    }
    SAVE_AT_MS.store(0, Ordering::Relaxed);
    if let Ok(mut base) = BASE.lock() {
        *base = None;
    }
}

// ---------------------------------------------------------------------------------------------
// The saved outfits (VISF+ 3.1.3)

/// When the outfit of the scene's woman is written down (0 = nothing new).
static SAVE_AT_MS: AtomicU64 = AtomicU64::new(0);
const SAVE_AFTER_MS: u64 = 1_500;
/// Her saved outfit as it was when the scene began: her ped, her name, the outfit.
static BASE: Mutex<Option<(usize, &'static str, Set)>> = Mutex::new(None);

/// The name a woman's outfit is saved under: who she looks like, else who was booked or came
/// along. `None` for a stranger from the street and for the player, but for the Lucia you play
/// while she keeps her clothes (VISF+ 3.2.0).
fn saved_name(ped: usize) -> Option<&'static str> {
    if ped == 0 || crate::rva::local_player_ped() == Some(ped) {
        return crate::clothes_lucia::keeps(ped).then_some(crate::clothes_lucia::NAME);
    }
    crate::partner_swap::turned_into(ped)
        .or_else(|| (crate::bootycall::active_companion_ped() == Some(ped)).then(crate::bootycall::active_companion_name))
        .or_else(|| crate::extra_girl::girl_name(ped))
}

/// Pure: the name of what she goes on in. `given` = the last choice of the scene, `kept` = the
/// name of what she came with from an earlier one.
fn outfit_name(bare: bool, given: Option<&str>, kept: Option<&str>) -> String {
    match (given, kept) {
        _ if bare => OFF,
        // ("Off" in a scene: she goes on in what she came with.)
        (Some(g), _) if g != OFF => g,
        (_, Some(k)) => k,
        _ => "Custom",
    }
    .to_owned()
}

/// Writes down what the scene made of her outfit so far.
pub fn save_now(ped: usize) {
    let Some(woman) = saved_name(ped) else { return };
    let chosen = crate::undress::chosen_so_far(ped);
    let given = KEYS.lock().ok().filter(|k| k.ped == ped).map(|k| k.given.clone()).unwrap_or_default();
    let kept = kept_names(ped);
    let Ok(mut base) = BASE.lock() else { return };
    let begun = base.as_ref().is_some_and(|b| b.0 == ped && b.1 == woman);
    if !begun && chosen.iter().all(Option::is_none) {
        return; // the keys were not used in this scene
    }
    let mut book = clothes_saved::load();
    if !begun {
        *base = Some((ped, woman, book.get(woman).cloned().unwrap_or_default()));
    }
    let Some((_, _, before)) = base.as_ref() else { return };
    let mut fates = [const { Fate::Untouched }; CATEGORIES];
    for (cat, c) in chosen.into_iter().enumerate() {
        fates[cat] = match c {
            None => Fate::Untouched,
            Some((_, true)) => Fate::Own,
            Some((pieces, false)) => Fate::Wears(Saved {
                name: outfit_name(pieces.is_empty(), given[cat].as_deref(), kept[cat].as_deref()),
                specs: pieces.iter().map(spec_of).collect(),
            }),
        };
    }
    let set = clothes_saved::merged(before, fates);
    if book.get(woman).cloned().unwrap_or_default() == set {
        return;
    }
    let shown: Vec<&str> = set.iter().map(|s| s.as_ref().map_or(ORIGINAL, |s| s.name.as_str())).collect();
    tracing::info!("intimacy[clothes]: saved for {woman}: {}", shown.join(" / "));
    book.put(woman, set);
    clothes_saved::store(&book);
}

/// A woman with a saved outfit who just appeared.
struct Dress {
    ped: usize,
    handle: u32,
    woman: &'static str,
    due_ms: u64,
    /// First asked for her pieces (0 = not yet).
    asked_ms: u64,
    /// How often it was looked whether everything is on.
    looks: usize,
    /// A scene ran meanwhile: the file is read again, it may have changed her outfit.
    scene: bool,
    /// What she gets: `None` until the file was read.
    set: Option<Set>,
    ready: [Option<Vec<Piece>>; CATEGORIES],
}

static DRESS: Mutex<Vec<Dress>> = Mutex::new(Vec::new());
/// Her own look goes on first.
const DRESS_AFTER_MS: u64 = 2_500;
/// Pieces that are not in by then are left out.
const DRESS_LOAD_MS: u64 = 30_000;
/// After her outfit was put on it is looked at again: the game may still finish her first look.
const LOOK_AGAIN_MS: [u64; 4] = [3_000, 5_000, 12_000, 25_000];

/// A booked woman or an extra girl appeared in the world (a new ped).
pub fn on_woman_appears(ped: usize, woman: &'static str, now_ms: u64) {
    crate::partner_swap::forget_look(ped);
    on_woman_appears_as(ped, woman, now_ms);
}

/// `ped` looks like `woman` from now on: her saved outfit follows.
pub fn on_woman_appears_as(ped: usize, woman: &'static str, now_ms: u64) {
    let Some(handle) = crate::rva::entity_handle(ped) else { return };
    if let Ok(mut jobs) = DRESS.lock() {
        jobs.retain(|j| j.ped != ped);
        jobs.push(Dress {
            ped,
            handle,
            woman,
            due_ms: now_ms + DRESS_AFTER_MS,
            asked_ms: 0,
            looks: 0,
            scene: false,
            set: None,
            ready: Default::default(),
        });
    }
}

/// Frame thread: dresses the women who appeared. `in_scene` = the scene's woman: there she only
/// gets her tattoos (she is undressed), the clothes follow when the scene is over.
fn tick_saved(in_scene: Option<usize>, now_ms: u64) {
    let Ok(mut jobs) = DRESS.lock() else { return };
    jobs.retain_mut(|j| now_ms < j.due_ms || dress_step(j, in_scene, now_ms));
}

/// One step of a woman's job; `false`: it is done.
fn dress_step(j: &mut Dress, in_scene: Option<usize>, now_ms: u64) -> bool {
    if !crate::rva::is_ped_live(j.ped) || crate::rva::entity_handle(j.ped) != Some(j.handle) {
        return false;
    }
    j.due_ms = now_ms + 250;
    if crate::lucia_look::waits(j.ped) {
        // Lucia and her twin: the story look or the twin's look first.
        j.due_ms = now_ms + DRESS_AFTER_MS;
        return true;
    }
    let busy = in_scene == Some(j.ped) || crate::undress::has_target(j.ped) || crate::extra_girl::pairs::busy(j.ped);
    if j.scene && !busy {
        j.scene = false;
        j.set = None;
        j.ready = Default::default();
        j.asked_ms = 0;
        j.looks = 0;
        // (What the scene's end puts back on goes first.)
        j.due_ms = now_ms + DRESS_AFTER_MS;
        return true;
    }
    if j.set.is_none() {
        j.set = clothes_saved::load().get(j.woman).cloned();
    }
    let Some(set) = j.set.clone() else {
        // No outfit; one chosen in a running scene stays on by itself.
        return false;
    };
    if j.asked_ms == 0 {
        j.asked_ms = now_ms;
    }
    // 1) Her pieces, once the game knows them.
    let mut loading = false;
    for cat in 0..CATEGORIES {
        let Some(saved) = set[cat].as_ref().filter(|_| j.ready[cat].is_none()) else { continue };
        let entry = Entry { name: saved.name.clone(), specs: saved.specs.clone() };
        match resolve(&entry, cat, now_ms) {
            Ready::Pieces(p) => j.ready[cat] = Some(p),
            Ready::Loading => loading = true,
            Ready::Never(why) if j.looks == 0 && !busy => {
                tracing::info!("intimacy[clothes]: {}'s saved {} '{}': {why}", j.woman, ROWS[cat], saved.name);
            }
            Ready::Never(_) => {}
        }
    }
    if loading && now_ms.saturating_sub(j.asked_ms) < DRESS_LOAD_MS {
        return true;
    }
    // 2) In a scene: the tattoos at once, through the keys' own way.
    if busy {
        j.scene = true;
        let state = crate::undress::clothes_state(j.ped, TATTOOS);
        if let (Some(p), Some(saved), true) =
            (j.ready[TATTOOS].as_ref(), set[TATTOOS].as_ref(), in_scene == Some(j.ped) && !state.chosen && !state.kept)
        {
            crate::undress::choose_clothes(j.ped, TATTOOS, if p.is_empty() { Pick::Off } else { Pick::Pieces(p) });
            if let Ok(mut keys) = KEYS.lock() {
                if keys.ped != j.ped {
                    *keys = Keys::new(j.ped);
                }
                keys.given[TATTOOS] = Some(saved.name.clone());
            }
            tracing::info!("intimacy[clothes]: {}'s saved tattoos '{}' go on in the scene", j.woman, saved.name);
        }
        return true;
    }
    // 3) Outside: everything she does not wear since a scene already.
    if j.looks == 0 {
        for cat in 0..CATEGORIES {
            if crate::undress::clothes_state(j.ped, cat).kept {
                j.ready[cat] = None;
            }
        }
    }
    if j.ready.iter().all(Option::is_none) {
        return false;
    }
    let Some(changed) = crate::undress::wear_outside(j.ped, &j.ready, j.looks == 0) else {
        // Her own look is not on yet.
        return now_ms.saturating_sub(j.asked_ms) < 2 * DRESS_LOAD_MS;
    };
    if j.looks == 0 {
        let mut names = kept_names(j.ped);
        for cat in (0..CATEGORIES).filter(|&c| j.ready[c].is_some()) {
            names[cat] = set[cat].as_ref().map(|s| s.name.clone());
        }
        let shown: Vec<&str> = names.iter().map(|n| n.as_deref().unwrap_or(ORIGINAL)).collect();
        tracing::info!("intimacy[clothes]: {} gets her saved outfit ({}), {changed} step(s)", j.woman, shown.join(" / "));
        set_kept_names(j.ped, j.handle, names);
    } else if changed > 0 {
        tracing::info!("intimacy[clothes]: {}'s saved outfit: {changed} step(s) to put it right (look {})", j.woman, j.looks);
    }
    let Some(wait) = LOOK_AGAIN_MS.get(j.looks) else { return false };
    j.looks += 1;
    j.due_ms = now_ms + wait;
    true
}

// ---------------------------------------------------------------------------------------------
// What the women of the scenes wore

/// Pure: one line of the seen file for a category.
fn seen_line(woman: &str, cat: usize, pieces: &[(Piece, u64)], names: &HashMap<(u32, u32), String>) -> String {
    let what = ["top", "bottom", "shoes", "tattoos"][cat];
    let ids: Vec<String> = pieces
        .iter()
        .map(|(p, model)| {
            // A piece of the catalog needs no model: the mod knows where it is from.
            let from = if *model == 0 { String::new() } else { format!("@{model:016X}") };
            format!("{:08X}:{:08X}{from}", p.item, p.variant)
        })
        .collect();
    let named: Vec<&str> = pieces
        .iter()
        .filter_map(|(p, _)| names.get(&(p.item, p.variant)).or_else(|| names.get(&(p.item, 0))).map(String::as_str))
        .collect();
    let note = if named.is_empty() { String::new() } else { format!("   // {}", named.join(" + ")) };
    format!("{woman} {what} = {}{note}", ids.join(" + "))
}

/// Pure: the names of the catalog file by `(item, variant)` (`0` = a shop piece).
fn catalog_names(text: &str) -> HashMap<(u32, u32), String> {
    let mut names = HashMap::new();
    for line in text.lines() {
        let Some((name, id)) = without_comment(line).rsplit_once('=') else { continue };
        if let Some(Spec::Item { item, variant, .. }) = parse_spec(id) {
            names.insert((item, variant), name.trim().to_owned());
        }
    }
    names
}

const SEEN_HEAD: &str = "// VISF+ - what the women of your scenes wore (written by the mod; it does not read this file).\r\n\
// Copy a line into intimacy-clothes.txt under the matching [section], and it is in the list.\r\n\
// You can empty or delete this file at any time.\r\n";

/// Notes what a woman wears with everything on (a scene is about to undress her, or she has just
/// been turned into somebody else). Every outfit once. `model` = whose look she wears, if that is
/// not her ped's own model (a woman who was turned into another).
pub fn note_woman(ped: usize, name: &str, model: Option<u64>) {
    let worn = crate::undress::worn_pieces(ped);
    if worn.is_empty() {
        return;
    }
    let model = model.or_else(|| crate::rva::ped_model_key(ped)).unwrap_or(0);
    let mut cats: [Vec<(Piece, u64)>; CATEGORIES] = Default::default();
    for p in &worn {
        if let Some(cat) = category_of(p) {
            let known = TATTOO_ITEMS.binary_search(&p.item).is_ok() || !models_of(p.item).is_empty();
            cats[cat].push((*p, if known { 0 } else { model }));
        }
    }
    if cats.iter().all(Vec::is_empty) {
        return;
    }
    let name = name.replace(['=', '#', '/', '[', ']'], " ");
    // (Reading the catalog and writing the file take a moment: not on the game's threads.)
    let _ = std::thread::Builder::new().name("visf-clothes-seen".into()).spawn(move || {
        static WRITING: Mutex<()> = Mutex::new(());
        let _one_at_a_time = WRITING.lock();
        let Some(path) = file_beside(SEEN_NAME) else { return };
        let names = file_beside(CATALOG_NAME)
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| catalog_names(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let old = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let mut text = String::new();
        for (cat, pieces) in cats.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
            let line = seen_line(&name, cat, pieces, &names);
            if !old.contains(&line) {
                text.push_str(&format!("{line}\r\n"));
            }
        }
        if text.is_empty() {
            return;
        }
        let head = if old.is_empty() { SEEN_HEAD } else { "" };
        match std::fs::write(&path, format!("{old}{head}\r\n{text}")) {
            Ok(()) => tracing::info!("intimacy[clothes]: what {name} wears was added to {}", path.display()),
            Err(e) => tracing::warn!("intimacy[clothes]: could not write {}: {e}", path.display()),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = crate::undress::BASE_VARIANT;

    #[test]
    fn the_file_takes_comments_everywhere() {
        let list = parse(
            "\u{feff}// head\r\n# more\r\n; old style\r\n\r\n[Tops]  # bras\r\n\
             Blue = girl:Tattooed Blonde Bitch in Blue // her\r\n\
             Red Lace = 705F51A4   # Balcony Bra\r\n\
             [schuhe]\r\n Heels = 0x49DB3E69:44E21C90@0x56B067BC55B53E42\r\n\
             49db3e69\r\n\
             [Tattoos]\nTwo = 643D2700 + 6E3313DB, 871D1C92\n",
        );
        assert_eq!(list.bad_lines, Vec::<usize>::new());
        assert_eq!(list.cats[TOPS][0], Entry { name: "Blue".into(), specs: vec![Spec::Girl("Tattooed Blonde Bitch in Blue".into())] });
        assert_eq!(list.cats[TOPS][1].specs, vec![Spec::Item { item: 0x705F_51A4, variant: 0, model: 0 }]);
        assert_eq!(list.cats[SHOES][0].specs, vec![Spec::Item { item: 0x49DB_3E69, variant: BASE, model: 0x56B0_67BC_55B5_3E42 }]);
        assert_eq!(list.cats[SHOES][1].name, "49db3e69", "a line without a name shows its ID");
        assert_eq!(list.cats[TATTOOS][0].specs.len(), 3);
        assert!(list.cats[BOTTOMS].is_empty());
    }

    #[test]
    fn bad_lines_are_named_and_the_rest_still_works() {
        let list = parse("Early = 11\n[Tops]\nGood = 11\nBad = xyz\nHalf = 11 + \nEmpty =\n[Hats]\nHat = 22\n[Bottoms]\nToo Long = 123456789\nOk = 33\n");
        assert_eq!(list.bad_lines, vec![1, 4, 5, 6, 7, 8, 10]);
        assert_eq!((list.cats[TOPS].len(), list.cats[BOTTOMS].len()), (1, 1));
        assert_eq!(parse_spec("girl:"), None);
        assert_eq!(parse_spec("0"), None);
        assert_eq!(parse_spec("11@"), None);
    }

    #[test]
    fn the_starter_file_begins_with_the_blue_stripper_and_every_line_is_a_known_piece() {
        let list = parse(DEFAULT_TEXT);
        let catalog = parse(include_str!("../clothes/intimacy-clothes-catalog.txt"));
        assert_eq!((&list.bad_lines, &catalog.bad_lines), (&vec![], &vec![]), "(the catalog can be copied as it is)");
        for cat in 0..CATEGORIES {
            let entries = &list.cats[cat];
            assert!(entries.len() >= if cat == TATTOOS { 4 } else { 20 }, "{}", SECTIONS[cat]);
            assert_eq!(entries[0].specs, vec![Spec::Girl("Tattooed Blonde Bitch in Blue".into())]);
            assert_eq!(section_of(SECTIONS[cat]), Some(cat));
            // Every ID stands in the catalog under the same section, every woman is on the roster.
            for spec in entries.iter().flat_map(|e| &e.specs) {
                match spec {
                    Spec::Girl(name) => assert!(crate::partner_swap::roster_index_of(name).is_some(), "{name} is on the roster"),
                    Spec::Item { item, variant, .. } => {
                        let known = catalog.cats[cat].iter().any(|e| e.specs.contains(&Spec::Item { item: *item, variant: *variant, model: 0 }));
                        assert!(known, "{item:08X}:{variant:08X} is not in the catalog's [{}]", SECTIONS[cat]);
                    }
                }
            }
            let mut names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), entries.len(), "every name once, so that the HUD is clear");
        }
    }

    #[test]
    fn every_press_is_one_step() {
        use Step::*;
        let all = steps(true, 2);
        assert_eq!(all, vec![Off, Before, Custom(0), Custom(1)]);
        // She is nude there (the scene stripped her): the first press already changes something.
        assert_eq!(next_step(&all, None, true), Some(Before));
        // She wears something there (her tattoos, or a scene that keeps the clothes): first off.
        assert_eq!(next_step(&all, None, false), Some(Off));
        assert_eq!(next_step(&all, Some(Off), true), Some(Before));
        assert_eq!(next_step(&all, Some(Before), false), Some(Custom(0)));
        assert_eq!(next_step(&all, Some(Custom(0)), false), Some(Custom(1)));
        assert_eq!(next_step(&all, Some(Custom(1)), false), Some(Off));
        // The last entry did not go on, she is still nude: the round goes on all the same.
        assert_eq!(next_step(&all, Some(Custom(1)), true), Some(Off));
        // (Without entries to draw from the keys go on like this, `clothes_draw::Round`.)
        assert_eq!(next_step(&steps(false, 1), None, true), Some(Custom(0)));
        assert_eq!(next_step(&steps(false, 1), Some(Custom(0)), false), Some(Off));
        // An entry that was deleted from the file meanwhile.
        assert_eq!(next_step(&steps(true, 1), Some(Custom(7)), false), Some(Off));
        // Nothing at all.
        assert_eq!(next_step(&steps(false, 0), None, true), None);
        assert_eq!(next_step(&steps(false, 0), None, false), Some(Off));
    }

    #[test]
    fn a_saved_name_is_found_in_the_list() {
        let entry = |name: &str| Entry { name: name.into(), specs: vec![Spec::Girl("X".into())] };
        let list = [entry("A"), entry("Zip Top w/ Net"), entry("B")];
        let b = saved_as("B", &[Piece { item: 1, variant: 2, slot: 3 }]);
        assert_eq!(step_of(None, &list), Some(Step::Before));
        assert_eq!(step_of(Some(&b), &list), Some(Step::Custom(2)));
        assert_eq!(step_of(Some(&b), &list[..2]), None, "no longer in the list");
        assert_eq!(step_of(Some(&saved_as(OFF, &[])), &list), Some(Step::Off));
        // As it comes back from the file.
        assert_eq!(step_named("Zip Top w  Net", &list), Some(Step::Custom(1)));
        assert_eq!(step_named(ORIGINAL, &list), Some(Step::Before));
        assert_eq!(step_named("Custom", &list), None);
    }

    #[test]
    fn pairs_do_not_share_double_presses_or_pending_loads() {
        let mut a = PairOutfit::new(1, "A");
        let mut b = PairOutfit::new(2, "B");
        a.input(TATTOOS, true, 8);
        b.input(TATTOOS, true, 10);
        a.tick(20, false);
        assert_eq!(a.first[TATTOOS], None);
        assert_eq!(b.first[TATTOOS], Some(10));
        b.keys.waiting = Some(Waiting { cat: TATTOOS, n: 1, since_ms: 10 });
        assert!(a.keys.waiting.is_none());
        assert_eq!(b.keys.waiting.unwrap().cat, TATTOOS);
    }

    #[test]
    fn one_press_counts_after_the_wait_and_two_at_once() {
        // One press: nothing at first, "next" once no second one can follow.
        let (first, t) = decide(None, true, 1_000);
        assert_eq!((first, t), (Some(1_000), None));
        assert_eq!(decide(first, false, 1_000 + DOUBLE_MS), (first, None));
        assert_eq!(decide(first, false, 1_001 + DOUBLE_MS), (None, Some(Turn::Next)));
        // Two quick ones: "back" at once, and only once.
        assert_eq!(decide(first, true, 1_200), (None, Some(Turn::Back)));
        assert_eq!(decide(None, false, 1_216), (None, None));
        // A third quick press begins anew.
        assert_eq!(decide(None, true, 1_300), (Some(1_300), None));
        // Two slow ones with a hitch between them: both count as single ones.
        assert_eq!(decide(first, true, 2_000), (Some(2_000), Some(Turn::Next)));
    }

    #[test]
    fn a_saved_outfit_has_the_name_the_hud_showed() {
        assert_eq!(outfit_name(false, Some("Latex Pants"), Some("Thong")), "Latex Pants");
        assert_eq!(outfit_name(false, Some(OFF), Some("Thong")), "Thong", "off in the scene: she goes on in what she came with");
        assert_eq!(outfit_name(true, Some(OFF), Some("Blue Stripper")), "Off", "tattoos off");
        assert_eq!(outfit_name(true, None, None), "Off", "no pants under a dress");
        assert_eq!(outfit_name(false, None, None), "Custom");
        // An NPC tattoo keeps the model it comes from, a piece of the tables needs none.
        note_source(0x1234_5678, 0xABC);
        assert_eq!(spec_of(&Piece { item: 0x1234_5678, variant: 5, slot: 0 }), Spec::Item { item: 0x1234_5678, variant: 5, model: 0xABC });
        note_source(0x25BD_FDF7, 0xABC);
        assert_eq!(spec_of(&Piece { item: 0x25BD_FDF7, variant: BASE, slot: 0 }), Spec::Item { item: 0x25BD_FDF7, variant: BASE, model: 0 });
    }

    #[test]
    fn the_hud_names_what_she_wears() {
        assert_eq!(row_text(TOPS, Some("Latex Pants"), false, None), "Latex Pants");
        assert_eq!(row_text(TOPS, Some(OFF), true, None), "Off");
        assert_eq!(row_text(SHOES, None, true, None), "Off", "the scene took them off");
        assert_eq!(row_text(SHOES, None, false, None), "Original");
        assert_eq!(row_text(SHOES, Some(OFF), true, Some("Boots")), "Boots ...");
        // Tattoos: never the name of the set.
        assert_eq!(row_text(TATTOOS, Some("Blue Stripper"), false, None), "Individual");
        assert_eq!(row_text(TATTOOS, Some(ORIGINAL), false, None), "Original");
        assert_eq!(row_text(TATTOOS, Some(OFF), true, None), "Off");
    }

    #[test]
    fn pieces_name_their_models_and_seen_lines_read_back() {
        assert!(PIECE_MODELS.windows(2).all(|w| w[0].0 <= w[1].0));
        assert!(!models_of(0x25BD_FDF7).is_empty(), "G-String Underwear 1");
        assert!(models_of(0x705F_51A4).is_empty(), "a shop piece");
        let names = catalog_names("[Tops]\nBikini Bra 3 (style 4) = EA47C581:44E21C90\nRed = 705F51A4 // x\n// no = 11\n");
        assert_eq!(names.len(), 2);
        let bra = Piece { item: 0xEA47_C581, variant: BASE, slot: 0xA997_270C };
        let ink = Piece { item: 0x1234, variant: 5, slot: 1 };
        let line = seen_line("Asian E Girl", TOPS, &[(bra, 0)], &names);
        assert_eq!(line, "Asian E Girl top = EA47C581:44E21C90   // Bikini Bra 3 (style 4)");
        let both = seen_line("Woman", TATTOOS, &[(ink, 0xABC), (bra, 0)], &HashMap::new());
        let list = parse(&format!("[Tattoos]\n{both}\n"));
        assert_eq!(
            list.cats[TATTOOS][0].specs,
            vec![
                Spec::Item { item: 0x1234, variant: 5, model: 0xABC },
                Spec::Item { item: 0xEA47_C581, variant: BASE, model: 0 },
            ]
        );
    }
}
