//! Lucia's story look (VISF+ 1.0.6): when the scene's woman is turned into Lucia
//! (`partner_swap`), she gets the hair, tattoos, piercings, make-up and clothes Lucia has in the
//! player's own story, not only the default look of her model.
//!
//! The game keeps that look in the savegame and puts it on Lucia's ped. It is read from there:
//! - **Copy:** while the player IS Lucia (and outside a scene, so nothing is taken off her), the
//!   pieces she wears are read every few seconds (`undress::worn_pieces`: item, variant, slot;
//!   hair and tattoos are pieces like any other). A set that stayed the same for two checks and
//!   holds Lucia's own body is written to `intimacy-lucia-look.ini` next to the other settings.
//!   A Lucia who stands in the world as somebody else's partner is copied the same way when a
//!   scene with her starts.
//! - **Put on:** the woman is first dressed in Lucia's default look (her body, and it has the
//!   game load Lucia's clothing files). Then the copied pieces go on in ONE outfit request, the
//!   same one the mod uses to undress (`undress::request_put_pieces`): pieces of the default look
//!   that are not part of the story look come off, the story's own go on. A piece whose
//!   definition the game has not loaded is left out, and the default look's piece in that slot
//!   stays.
//!
//! Without a copy (Lucia was never played since this version) she keeps the default look, and
//! the HUD says so.
//!
//! **Lucia's twin** (VISF+ 2.3.0, "Bring Lucia's Twin" in Lucia's Fappages chat): a second ped of
//! Lucia's model who comes along as an extra girl. She gets Lucia's look the same way, except for
//! what makes her her own: Lucia's hairstyle, hair colour and tattoos are left out, and a random
//! hairstyle, hair colour and 8 to 16 random tattoos of the game's own women's catalog
//! (`twin_items`) go on instead, new ones every time she comes (`twin_look`).

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::twin_items::{BIKINI_BOTTOMS, CLOTHING_ITEMS, CROP_TOPS, HAIR_COLOUR_TATTOO_ITEMS, HAIR_COLOURS, HAIRSTYLES, TATTOOS};
use crate::undress::Piece;

pub const FILE_NAME: &str = "intimacy-lucia-look.ini";

/// Lucia's own body parts (items of her wardrobe no other character has), as in the character
/// swap of `undress-wardrobe` (`swap/wears.rs`). A look with some of them is Lucia as herself.
#[rustfmt::skip]
const LUCIA_BODY: [u32; 28] = [
    0x0156_DBAB, 0x06BE_D6F8, 0x07D2_7AF3, 0x144E_6EE3, 0x1C2A_333B, 0x1DA9_07AF, 0x202C_C73F, 0x343C_3D48,
    0x4086_335A, 0x492E_EE75, 0x4940_0CA6, 0x5BA5_864B, 0x5CA5_6403, 0x5F68_91A8, 0x6675_A3A8, 0x998D_7603,
    0x9B09_8D4E, 0xA4EE_28A8, 0xABC6_37DA, 0xB669_3D58, 0xC4A5_0FF5, 0xC692_BC3F, 0xCD0B_9B15, 0xDC18_0DCE,
    0xDD50_0B66, 0xDDE9_3772, 0xF058_5A87, 0xF4BB_0664,
];
/// A look counts as Lucia's own with at least this many of her body parts and pieces in all.
pub const MIN_OWN_BODY: usize = 3;
pub const MIN_PIECES: usize = 8;
/// How often the player's Lucia is looked at.
const CHECK_EVERY_MS: u64 = 3_000;

/// The copied look: `None` until the file was read or a copy was made.
static LOOK: Mutex<Option<Vec<Piece>>> = Mutex::new(None);
static FILE_READ: AtomicBool = AtomicBool::new(false);
/// What the last check saw (a look is taken only when two checks in a row saw the same).
static SEEN: Mutex<Option<Vec<Piece>>> = Mutex::new(None);
static LAST_CHECK_MS: AtomicU64 = AtomicU64::new(0);
/// After she appeared her default look gets this long to go on; then the story pieces follow.
const DRESS_AFTER_MS: u64 = 1_500;
const DRESS_RETRY_MS: u64 = 500;
const DRESS_GIVE_UP_MS: u64 = 20_000;

/// The categories a worn piece is filed under (joaat of the category's name, as the game's
/// category table and Kerosene's `metaped.cpp` name them).
pub const SLOT_HAIR: u32 = 0x864B_03AE; // joaat("hair")
pub const SLOT_HAIR_COLOUR: u32 = 0x83BC_550A; // joaat("haircolor")
/// The twin gets this many tattoos (fewest, most); Lucia's own look has about fifteen.
pub const TWIN_TATTOOS: [usize; 2] = [8, 16];
/// This long after her look was asked for, the twin is checked: is her own hair on?
const TWIN_CHECK_MS: u64 = 4_000;
/// So often her look is asked for in all.
const TWIN_TRIES: u8 = 2;

/// What a waiting Lucia is to get.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Dress {
    /// A booked Lucia: her story look.
    Story,
    /// Lucia's twin: her own look (`twin_look` with this seed); `tries` so far.
    Twin { seed: u64, tries: u8 },
    /// Lucia's twin, after her look was asked for: which of her own pieces are on?
    TwinCheck { seed: u64, tries: u8, wanted: Vec<u32>, hair: u32 },
}

/// One Lucia of the mod's own who waits to be dressed.
#[derive(Clone, Debug)]
struct DressJob {
    ped: usize,
    due_ms: u64,
    give_up_ms: u64,
    what: Dress,
}

/// The Lucias who wait (a booked Lucia and her twin can wait at the same time).
static TO_DRESS: Mutex<Vec<DressJob>> = Mutex::new(Vec::new());

/// Pure: is this Lucia as herself (not dressed as another character, not half loaded)?
pub fn is_lucias_own(pieces: &[Piece]) -> bool {
    pieces.len() >= MIN_PIECES && pieces.iter().filter(|p| LUCIA_BODY.contains(&p.item)).count() >= MIN_OWN_BODY
}

/// Pure: the pieces in a fixed order, each once (so two reads of the same look are equal).
pub fn normalized(pieces: &[Piece]) -> Vec<Piece> {
    let mut v = pieces.to_vec();
    v.sort_by_key(|p| (p.slot, p.item, p.variant));
    v.dedup();
    v
}

/// Pure: the file's text for a look.
pub fn format_look(pieces: &[Piece]) -> String {
    let mut text = String::from(
        "; VISF+: Lucia's look from your story (hair, tattoos, piercings, make-up, clothes).\r\n\
         ; Copied by the mod whenever you play as Lucia; put on a woman who is turned into Lucia in a scene.\r\n\
         ; Delete this file to go back to the default look of her model.\r\n\
         ; piece = item:variant:slot (hex)\r\n\r\n",
    );
    for p in pieces {
        text.push_str(&format!("piece = {:08X}:{:08X}:{:08X}\r\n", p.item, p.variant, p.slot));
    }
    text
}

/// Pure: the look in the file's text (lines that are no piece are skipped).
pub fn parse_look(text: &str) -> Vec<Piece> {
    let pieces: Vec<Piece> = text
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with(';') || line.starts_with('#') {
                return None;
            }
            let (k, v) = line.split_once('=')?;
            if !k.trim().eq_ignore_ascii_case("piece") {
                return None;
            }
            let mut parts = v.trim().split(':').map(|h| u32::from_str_radix(h.trim(), 16).ok());
            let (item, variant, slot) = (parts.next()??, parts.next()??, parts.next()??);
            (parts.next().is_none() && item != 0).then_some(Piece { item, variant, slot })
        })
        .collect();
    normalized(&pieces)
}

/// What has to be done to a woman in Lucia's default look so that she wears the story look.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// `(item, variant, put on)` for one outfit request: what comes off, then what goes on.
    pub steps: Vec<(u32, u32, bool)>,
    /// The items that go on (to see when the game has taken them).
    pub adds: Vec<u32>,
    /// Story pieces the game has no definition for right now: left out.
    pub undefined: usize,
}

/// Pure: the plan. `worn` is what she wears now, `story` the copied look, `defined` tells
/// whether the game knows an item at the moment.
/// - A worn piece that is not part of the story look comes off, unless the story's piece for its
///   slot cannot be put on (then the default look's piece stays rather than a hole).
/// - A story piece she does not wear goes on (`base_variant` for a piece without a variant).
pub fn plan(worn: &[Piece], story: &[Piece], defined: impl Fn(u32) -> bool, base_variant: u32) -> Plan {
    let same = |a: &Piece, b: &Piece| a.item == b.item && a.variant == b.variant;
    let wanted: Vec<Piece> = story.iter().copied().filter(|p| defined(p.item)).collect();
    let open_slots: Vec<u32> = story.iter().filter(|p| !defined(p.item)).map(|p| p.slot).collect();
    let mut steps = Vec::new();
    for w in worn {
        if !wanted.iter().any(|p| same(p, w)) && !open_slots.contains(&w.slot) {
            steps.push((w.item, w.variant, false));
        }
    }
    let mut adds = Vec::new();
    for p in &wanted {
        if !worn.iter().any(|w| same(w, p)) {
            steps.push((p.item, if p.variant == 0 { base_variant } else { p.variant }, true));
            adds.push(p.item);
        }
    }
    Plan { steps, adds, undefined: story.len() - wanted.len() }
}

/// Pure: has the game put on everything the plan added?
pub fn applied(worn: &[Piece], adds: &[u32]) -> bool {
    adds.iter().all(|item| worn.iter().any(|w| w.item == *item))
}

fn file_path() -> Option<PathBuf> {
    crate::keybinds::ini_path().and_then(|p| p.parent().map(|d| d.join(FILE_NAME)))
}

/// Pure: are the two looks the same pieces (item and variant; the slot is not always known)?
pub fn same_look(a: &[Piece], b: &[Piece]) -> bool {
    let key = |v: &[Piece]| {
        let mut k: Vec<(u32, u32)> = v.iter().map(|p| (p.item, p.variant)).collect();
        k.sort_unstable();
        k.dedup();
        k
    };
    key(a) == key(b)
}

/// Pure: a look from `(item, variant)` pairs (as the character swap reads them; no slots).
pub fn look_from_pairs(pairs: &[(u32, u32)]) -> Vec<Piece> {
    normalized(&pairs.iter().filter(|(item, _)| *item != 0).map(|&(item, variant)| Piece { item, variant, slot: 0 }).collect::<Vec<_>>())
}

/// Lucia's story look, from the best source there is:
/// 1. the outfit the game itself last composed for her in this session, as the character swap's
///    hook read it (`undress_wardrobe::swap::lucias_story_pieces`). The game dresses a ped of
///    hers when a session starts, also while Jason is played, so this is there without ever
///    playing as her; it is also written to the file;
/// 2. the copy in the file (from an earlier session, or made while playing as her).
///
/// VISF+ 3.2.0: while she wears what the clothes keys chose, the game dresses her in that as
/// well (it is in the savegame): then only the copy counts, which has her own pieces.
pub fn story_look() -> Option<Vec<Piece>> {
    let chosen = crate::clothes_lucia::wears_chosen();
    if let Some(pairs) = undress_wardrobe::swap::lucias_story_pieces().filter(|_| !chosen) {
        let pieces = look_from_pairs(&pairs);
        // Never a look this mod made itself (the twin's): only Lucia's own.
        let twins = TWIN_HAIRS.lock().map(|t| t.clone()).unwrap_or_default();
        if is_lucias_own(&pieces) && !wears_any(&pieces, &twins) {
            keep(pieces.clone(), "the outfit the game dressed Lucia in");
            return Some(pieces);
        }
    }
    kept_look()
}

/// The hairstyles given to twins in this session: a look with one of them is a twin's, never
/// Lucia's story look (the game also composes outfits for peds of her model that the mod dressed).
static TWIN_HAIRS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Pure: does the look hold one of `items`?
pub fn wears_any(pieces: &[Piece], items: &[u32]) -> bool {
    pieces.iter().any(|p| items.contains(&p.item))
}

/// A ped of the mod's own (a booked partner, a girl who came along, a woman who is turned into
/// somebody else): the character swap of `undress-wardrobe` must leave her outfits alone. It
/// looks after the leads' own peds; a ped of Lucia's model that is not the player's was taken
/// for "Lucia in the wrong body" and put back into Lucia's own look (VISF+ 2.5.0).
pub fn leave_alone(ped: usize) {
    if ped == 0 || crate::rva::local_player_ped() == Some(ped) || !crate::rva::is_ped_live(ped) {
        return;
    }
    if let Some(handle) = crate::rva::entity_handle(ped) {
        undress_wardrobe::swap::leave_ped_alone(ped, handle);
    }
}

/// The copied look's pieces with their categories (a look read as pairs has none).
pub fn kept_pieces() -> Vec<Piece> {
    let whole = |p: Piece| if p.slot == 0 { crate::item_info::piece(p.item, p.variant).unwrap_or(p) } else { p };
    kept_look().unwrap_or_default().into_iter().map(whole).collect()
}

/// The look kept in memory, or read from the file once.
fn kept_look() -> Option<Vec<Piece>> {
    let mut look = LOOK.lock().ok()?;
    if look.is_none() && !FILE_READ.swap(true, Ordering::Relaxed) {
        if let Some(text) = file_path().and_then(|p| std::fs::read_to_string(p).ok()) {
            let pieces = parse_look(&text);
            if is_lucias_own(&pieces) {
                tracing::info!("intimacy[lucia]: story look read from {FILE_NAME} ({} pieces)", pieces.len());
                *look = Some(pieces);
            } else {
                tracing::warn!("intimacy[lucia]: {FILE_NAME} holds no look of Lucia's own ({} pieces) - not used", pieces.len());
            }
        }
    }
    look.clone()
}

/// Takes `pieces` as the story look if it differs from the one kept, and writes the file.
fn keep(pieces: Vec<Piece>, from: &str) {
    let known = kept_look();
    if known.as_ref().is_some_and(|k| same_look(k, &pieces)) {
        return;
    }
    if let Ok(mut look) = LOOK.lock() {
        *look = Some(pieces.clone());
    }
    match file_path() {
        Some(path) => match std::fs::write(&path, format_look(&pieces)) {
            Ok(()) => tracing::info!(
                "intimacy[lucia]: story look copied from {from} ({} pieces{}) -> {}",
                pieces.len(),
                if known.is_some() { ", it changed" } else { "" },
                path.display()
            ),
            Err(e) => tracing::warn!("intimacy[lucia]: could not write {}: {e}", path.display()),
        },
        None => tracing::info!("intimacy[lucia]: story look copied from {from} ({} pieces), kept for this session only", pieces.len()),
    }
}

/// Pure: the next number of a seeded sequence (splitmix64).
fn next_rand(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Pure: is `item` a hairstyle, a hair colour or a tattoo of the game's catalog (any gender)?
pub fn is_hair_colour_or_tattoo(item: u32) -> bool {
    HAIR_COLOUR_TATTOO_ITEMS.binary_search(&item).is_ok()
}

/// Pure: is `item` a piece of clothing or an accessory of the game's catalog (tops, bottoms,
/// shoes, glasses, hats, bags...; jewellery is not counted)?
pub fn is_clothing(item: u32) -> bool {
    CLOTHING_ITEMS.binary_search(&item).is_ok()
}

/// Lucia's twin: the whole look, and what of it is her own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TwinLook {
    /// Lucia's look without her hair, hair colour, tattoos, clothes, glasses and shoes, with the
    /// twin's own hair, hair colour, tattoos, crop top and bikini bottoms.
    pub pieces: Vec<Piece>,
    pub hair: u32,
    pub colour: u32,
    pub tattoos: Vec<u32>,
    /// Her crop top and her bikini bottoms (VISF+ 2.5.0).
    pub top: u32,
    pub bottoms: u32,
    /// How many pieces of Lucia's look were left out as her hair, hair colour and tattoos.
    pub replaced: usize,
    /// How many were left out as Lucia's clothes (her outfit, glasses, shoes).
    pub undressed: usize,
}

/// Pure: Lucia's twin with every item known to the game (see `twin_look_of`).
#[cfg(test)]
pub fn twin_look(lucia: &[Piece], seed: u64) -> TwinLook {
    twin_look_of(lucia, seed, |_| true)
}

/// Pure: Lucia's twin, from Lucia's look (`lucia`: the story look, or the default look) and a
/// seed. Lucia's face, body, make-up, piercings, nails and jewellery stay. Not hers:
/// - hairstyle, hair colour, tattoos: the twin gets a hairstyle and a hair colour Lucia does not
///   have, and `TWIN_TATTOOS` tattoos, each of a design Lucia does not wear and no two of the
///   same design (outline / shaded / coloured);
/// - clothes (VISF+ 2.5.0): Lucia's outfit, glasses and shoes are left out; the twin always
///   wears a crop top and bikini bottoms, no glasses and no shoes.
/// `known` tells which items the game can put on right now (an item's file may not be loaded):
/// she is given known ones wherever there are any, so that nothing of her look is missing.
/// The same seed (and the same known items) gives the same twin.
pub fn twin_look_of(lucia: &[Piece], seed: u64, known: impl Fn(u32) -> bool) -> TwinLook {
    let own = |item: u32| lucia.iter().any(|p| p.item == item);
    let replaced_piece = |p: &Piece| is_hair_colour_or_tattoo(p.item) || p.slot == SLOT_HAIR || p.slot == SLOT_HAIR_COLOUR;
    let clothes_piece = |p: &Piece| !replaced_piece(p) && (is_clothing(p.item) || crate::undress::is_outfit_slot(p.slot));
    let replaced = lucia.iter().filter(|p| replaced_piece(p)).count();
    let undressed = lucia.iter().filter(|p| clothes_piece(p)).count();
    let mut pieces: Vec<Piece> = lucia.iter().copied().filter(|p| !replaced_piece(p) && !clothes_piece(p)).collect();
    let mut rng = seed ^ 0x7417_5157_E2A5_0001;
    let mut pick = |list: &[u32]| -> u32 {
        // Not Lucia's own and known to the game; else not Lucia's own; else any.
        let fresh: Vec<u32> = list.iter().copied().filter(|&i| !own(i)).collect();
        let ready: Vec<u32> = fresh.iter().copied().filter(|&i| known(i)).collect();
        let pool: &[u32] = if !ready.is_empty() {
            &ready
        } else if !fresh.is_empty() {
            &fresh
        } else {
            list
        };
        pool[(next_rand(&mut rng) % pool.len() as u64) as usize]
    };
    let hair = pick(&HAIRSTYLES);
    let colour = pick(&HAIR_COLOURS);
    let top = pick(&CROP_TOPS);
    let bottoms = pick(&BIKINI_BOTTOMS);
    let want = TWIN_TATTOOS[0] + (next_rand(&mut rng) % (TWIN_TATTOOS[1] - TWIN_TATTOOS[0] + 1) as u64) as usize;
    // Lucia's own designs (in whatever stage she wears them) are not the twin's.
    let mut designs: Vec<u16> = TATTOOS.iter().filter(|(item, _)| own(*item)).map(|&(_, d)| d).collect();
    let mut order: Vec<usize> = (0..TATTOOS.len()).collect();
    for i in (1..order.len()).rev() {
        let j = (next_rand(&mut rng) % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    let mut tattoos = Vec::with_capacity(want);
    for i in order {
        if tattoos.len() >= want {
            break;
        }
        let (item, design) = TATTOOS[i];
        // (A tattoo the game cannot put on right now would only be a gap.)
        if own(item) || designs.contains(&design) || !known(item) {
            continue;
        }
        designs.push(design);
        tattoos.push(item);
    }
    // Variant 0: `plan` puts the base variant on, as for every piece without one.
    pieces.push(Piece { item: hair, variant: 0, slot: SLOT_HAIR });
    pieces.push(Piece { item: colour, variant: 0, slot: SLOT_HAIR_COLOUR });
    pieces.push(Piece { item: top, variant: 0, slot: 0 });
    pieces.push(Piece { item: bottoms, variant: 0, slot: 0 });
    pieces.extend(tattoos.iter().map(|&item| Piece { item, variant: 0, slot: 0 }));
    TwinLook { pieces: normalized(&pieces), hair, colour, tattoos, top, bottoms, replaced, undressed }
}

/// Pure: which of `wanted` she wears.
pub fn wearing(worn: &[Piece], wanted: &[u32]) -> usize {
    wanted.iter().filter(|item| worn.iter().any(|w| w.item == **item)).count()
}

fn queue(job: DressJob) {
    if let Ok(mut jobs) = TO_DRESS.lock() {
        jobs.retain(|j| j.ped != job.ped);
        jobs.push(job);
    }
}

/// A Lucia of the mod's own appeared in the world (booked in the app): she gets the story look
/// as soon as her default look is on.
pub fn request_story_for(ped: usize, now_ms: u64) {
    queue(DressJob { ped, due_ms: now_ms + DRESS_AFTER_MS, give_up_ms: now_ms + DRESS_GIVE_UP_MS, what: Dress::Story });
}

/// Does she still wait for the story look or the twin's look?
pub fn waits(ped: usize) -> bool {
    TO_DRESS.lock().is_ok_and(|jobs| jobs.iter().any(|j| j.ped == ped))
}

/// Lucia's twin appeared in the world (`extra_girl`): she gets her own look (`twin_look` with
/// `seed`) as soon as her default look is on.
pub fn request_twin_for(ped: usize, now_ms: u64, seed: u64) {
    queue(DressJob {
        ped,
        due_ms: now_ms + DRESS_AFTER_MS,
        give_up_ms: now_ms + DRESS_GIVE_UP_MS,
        what: Dress::Twin { seed, tries: 0 },
    });
}

/// One step for a Lucia whose time has come: `Some` = what is next for her, `None` = done.
fn dress_step(job: DressJob, now_ms: u64, scene_active: bool) -> Option<DressJob> {
    let ped = job.ped;
    let later = |job: DressJob| Some(DressJob { due_ms: now_ms + DRESS_RETRY_MS, ..job });
    match job.what.clone() {
        Dress::Story => {
            let Some(story) = story_look() else {
                tracing::info!("intimacy[lucia]: booked Lucia keeps the default look (no story look copied yet)");
                return None;
            };
            let worn = crate::undress::worn_pieces(ped);
            // Not while a scene undresses her, and not before her default look is on.
            if scene_active || crate::undress::has_target(ped) || worn.len() < MIN_PIECES {
                return later(job);
            }
            let p = plan(&worn, &story, crate::rva::item_def_exists, crate::undress::BASE_VARIANT);
            tracing::info!(
                "intimacy[lucia]: booked Lucia gets her story look: {} pieces, she wears {}; {} come off, {} go on, {} not known to the game right now",
                story.len(),
                worn.len(),
                p.steps.len() - p.adds.len(),
                p.adds.len(),
                p.undefined
            );
            crate::undress::request_put_pieces(ped, p.steps, "lucia story look");
            None
        }
        Dress::Twin { seed, tries } => {
            let worn = crate::undress::worn_pieces(ped);
            if scene_active || crate::undress::has_target(ped) || worn.len() < MIN_PIECES {
                return later(job);
            }
            // Her sister's story look, or (none copied yet) the default look she has on.
            let (lucia, from) = match story_look() {
                Some(story) => (story, "Lucia's story look"),
                None => (normalized(&worn), "Lucia's default look"),
            };
            // Only what the game can put on right now (an unknown hairstyle left her with the
            // default look's hair in 2.4.0).
            let known = |item: u32| crate::rva::item_def_exists(item);
            let twin = twin_look_of(&lucia, seed, known);
            if let Ok(mut hairs) = TWIN_HAIRS.lock() {
                if !hairs.contains(&twin.hair) {
                    hairs.push(twin.hair);
                }
            }
            leave_alone(ped);
            let p = plan(&worn, &twin.pieces, known, crate::undress::BASE_VARIANT);
            let wanted: Vec<u32> = [twin.hair, twin.colour, twin.top, twin.bottoms]
                .into_iter()
                .chain(twin.tattoos.iter().copied())
                .filter(|&item| known(item))
                .collect();
            tracing::info!(
                "intimacy[lucia]: Lucia's twin gets her own look (from {from}, try {}): hair {:#010x} (known: {}), hair colour {:#010x} (known: {}), crop top {:#010x} (known: {}), bikini bottoms {:#010x} (known: {}), {} tattoos ({} known to the game); of Lucia's pieces {} left out as hair / colour / tattoos and {} as clothes / glasses / shoes; she wears {}, {} come off, {} go on",
                tries + 1,
                twin.hair,
                known(twin.hair),
                twin.colour,
                known(twin.colour),
                twin.top,
                known(twin.top),
                twin.bottoms,
                known(twin.bottoms),
                twin.tattoos.len(),
                twin.tattoos.iter().filter(|&&t| known(t)).count(),
                twin.replaced,
                twin.undressed,
                worn.len(),
                p.steps.len() - p.adds.len(),
                p.adds.len()
            );
            crate::undress::request_put_pieces(ped, p.steps, "lucia twin look");
            Some(DressJob {
                ped,
                due_ms: now_ms + TWIN_CHECK_MS,
                give_up_ms: now_ms + TWIN_CHECK_MS + DRESS_GIVE_UP_MS,
                what: Dress::TwinCheck { seed, tries: tries + 1, wanted, hair: twin.hair },
            })
        }
        Dress::TwinCheck { seed, tries, wanted, hair } => {
            // A scene undresses her now: her look is not hers to judge at the moment.
            if crate::undress::has_target(ped) {
                return None;
            }
            let worn = crate::undress::worn_pieces(ped);
            let on = wearing(&worn, &wanted);
            let hair_on = wearing(&worn, &[hair]) == 1;
            let outfit: Vec<String> = worn
                .iter()
                .filter(|w| is_clothing(w.item) || crate::undress::is_outfit_slot(w.slot))
                .map(|w| format!("{:#010x} (slot {:#010x})", w.item, w.slot))
                .collect();
            tracing::info!(
                "intimacy[lucia]: Lucia's twin wears {on} of her {} own pieces (her own hair: {hair_on}); her outfit now: [{}]",
                wanted.len(),
                outfit.join(", ")
            );
            // Nothing of it went on (or not her hair): once more, the same twin.
            if (on == 0 || (!hair_on && wanted.contains(&hair))) && tries < TWIN_TRIES && !wanted.is_empty() {
                return Some(DressJob {
                    ped,
                    due_ms: now_ms + DRESS_RETRY_MS,
                    give_up_ms: now_ms + DRESS_GIVE_UP_MS,
                    what: Dress::Twin { seed, tries },
                });
            }
            None
        }
    }
}

/// Dresses the Lucias of the mod's own who wait (a booked Lucia, Lucia's twin).
fn dress_waiting(now_ms: u64, scene_active: bool) {
    let Ok(mut jobs) = TO_DRESS.lock() else { return };
    if jobs.is_empty() {
        return;
    }
    let mut next = Vec::with_capacity(jobs.len());
    for job in jobs.drain(..) {
        if now_ms < job.due_ms {
            next.push(job);
            continue;
        }
        // Gone, given up, or no longer a Lucia (her place in the ped pool was taken by somebody else).
        if !crate::rva::is_ped_live(job.ped) || now_ms >= job.give_up_ms || !crate::rva::is_lucia_ped(job.ped) {
            continue;
        }
        if let Some(j) = dress_step(job, now_ms, scene_active) {
            next.push(j);
        }
    }
    *jobs = next;
}

/// Every frame (frame thread): copies the look of a Lucia the player plays, outside scenes, and
/// dresses a booked Lucia who waits for her story look.
pub fn tick(now_ms: u64, scene_active: bool) {
    dress_waiting(now_ms, scene_active);
    if scene_active {
        return;
    }
    let last = LAST_CHECK_MS.load(Ordering::Relaxed);
    if last != 0 && now_ms.saturating_sub(last) < CHECK_EVERY_MS {
        return;
    }
    LAST_CHECK_MS.store(now_ms, Ordering::Relaxed);
    let pieces = crate::rva::local_player_ped()
        .filter(|&ped| crate::rva::is_lucia_ped(ped) && !crate::undress::has_target(ped))
        .map(|ped| normalized(&crate::clothes_lucia::as_herself(crate::undress::worn_pieces(ped))))
        .filter(|p| is_lucias_own(p));
    let Ok(mut seen) = SEEN.lock() else { return };
    let stable = pieces.is_some() && *seen == pieces;
    *seen = pieces.clone();
    drop(seen);
    if let (true, Some(p)) = (stable, pieces) {
        keep(p, "the Lucia you play");
    }
}

/// A scene starts with `ped` as its woman: if she is Lucia herself (an NPC in Jason's story)
/// and still dressed, her look is copied.
pub fn copy_from_scene_partner(ped: usize) {
    if ped == 0 || !crate::rva::is_lucia_ped(ped) || crate::undress::has_target(ped) {
        return;
    }
    // A Lucia the mod spawned itself (booked in the app) wears what the mod gave her: no source.
    if crate::bootycall::active_companion_ped() == Some(ped) || crate::extra_girl::our_peds().contains(&ped) {
        return;
    }
    let pieces = normalized(&crate::clothes_lucia::as_herself(crate::undress::worn_pieces(ped)));
    if is_lucias_own(&pieces) {
        keep(pieces, "Lucia in the scene");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(item: u32, variant: u32, slot: u32) -> Piece {
        Piece { item, variant, slot }
    }

    /// A look of Lucia's own: five of her body parts, hair, two tattoos, clothes.
    fn story() -> Vec<Piece> {
        normalized(&[
            piece(LUCIA_BODY[2], 0x11, 0xB0D1),
            piece(LUCIA_BODY[3], 0x11, 0xB0D2),
            piece(LUCIA_BODY[9], 0x11, 0xB0D3),
            piece(LUCIA_BODY[16], 0x11, 0xB0D4),
            piece(LUCIA_BODY[20], 0x11, 0xB0D5),
            piece(0x4A1B_0001, 0x22, 0x4A12), // hair
            piece(0x7A77_0001, 0x33, 0x7A77), // tattoo
            piece(0x7A77_0002, 0x33, 0x7A77), // a second tattoo in the same slot
            piece(0xC107_0001, 0x44, 0x70B5), // top
            piece(0xC107_0002, 0x44, 0xB077), // shorts
        ])
    }

    #[test]
    fn only_a_complete_look_of_lucias_own_is_copied() {
        assert!(is_lucias_own(&story()));
        // Lucia dressed as another character (the character swap): none of her own body.
        let as_vicki: Vec<Piece> = (0..20).map(|i| piece(0x5000 + i, 1, 0x100 + i)).collect();
        assert!(!is_lucias_own(&as_vicki));
        // A look that is still loading: a few pieces only.
        assert!(!is_lucias_own(&story()[..MIN_PIECES - 1]));
        assert!(!is_lucias_own(&[]));
        // Two of her body parts are not enough, three are.
        let mut two: Vec<Piece> = as_vicki.clone();
        two.extend([piece(LUCIA_BODY[0], 1, 1), piece(LUCIA_BODY[1], 1, 2)]);
        assert!(!is_lucias_own(&two));
        two.push(piece(LUCIA_BODY[5], 1, 3));
        assert!(is_lucias_own(&two));
        // The same look read twice is the same, whatever the order and with a piece seen twice.
        let mut shuffled = story();
        shuffled.reverse();
        shuffled.push(story()[4]);
        assert_eq!(normalized(&shuffled), story());
    }

    #[test]
    fn the_games_own_outfit_for_lucia_is_a_look_without_slots() {
        // As the character swap reads it: (item, variant) pairs, Lucia's body among them.
        let pairs: Vec<(u32, u32)> = story().iter().map(|p| (p.item, p.variant)).collect();
        let look = look_from_pairs(&pairs);
        assert_eq!(look.len(), story().len());
        assert!(look.iter().all(|p| p.slot == 0) && is_lucias_own(&look));
        // The same look whichever source it came from, in any order; another hair is another look.
        assert!(same_look(&look, &story()));
        let mut reversed = story();
        reversed.reverse();
        assert!(same_look(&reversed, &look));
        let mut other = story();
        other[0].variant ^= 1;
        assert!(!same_look(&other, &look));
        assert!(!same_look(&look[1..], &look));
        // It survives the file, and puts the story's pieces on a woman in the default look.
        assert!(same_look(&parse_look(&format_look(&look)), &look));
        let default_look: Vec<Piece> = story().iter().copied().filter(|p| LUCIA_BODY.contains(&p.item)).collect();
        let p = plan(&default_look, &look, |_| true, 0x44E2_1C90);
        assert_eq!(p.adds.len(), story().len() - default_look.len());
        assert!(p.steps.iter().all(|s| s.2), "nothing of her body comes off");
        // Pairs without an item are no pieces.
        assert!(look_from_pairs(&[(0, 5)]).is_empty());
    }

    #[test]
    fn the_twin_has_her_own_hair_and_tattoos_and_everything_else_of_lucia() {
        // Lucia's look as the game knows it: her body (no slot), her real story hair, hair
        // colour and three tattoos from the catalog, and clothes.
        let story_hair = 0x59A5_8B7F; // Long Wavy & Loose Bun
        let story_colour = 0x6FCE_18C7; // Intense Red
        let story_tattoos = [0x871D_1C92, 0x643D_2700, 0x36B1_C3B5];
        let mut lucia = story();
        lucia.retain(|p| p.slot != 0x4A12 && p.slot != 0x7A77); // the made-up hair and tattoos of `story()`
        lucia.push(piece(story_hair, 0x22, SLOT_HAIR));
        lucia.push(piece(story_colour, 0x22, SLOT_HAIR_COLOUR));
        lucia.extend(story_tattoos.iter().map(|&t| piece(t, 0x33, 0)));
        // Her real story outfit (from a copied look): swimsuit, glasses, running shoes; plus a
        // pair of boots the catalog does not know (only their category tells), and a ring.
        let swimsuit = piece(0xACEE_29F6, 0x44, 0x1FA3_2872);
        let glasses = piece(0xB131_39E2, 0x44, crate::undress::SLOT_GLASSES_2);
        let shoes = piece(0xF140_2EF3, 0x44, 0xD7C6_BADD);
        let boots = piece(0x0BAD_B007, 0x44, 0x777E_C6EF);
        let ring = piece(0x0BAD_0717, 0x44, 0x7939_AA29);
        let story_clothes = [swimsuit, glasses, shoes, boots];
        lucia.extend(story_clothes);
        lucia.push(ring);
        let lucia = normalized(&lucia);
        assert!(is_lucias_own(&lucia));
        for seed in 0..300u64 {
            let t = twin_look(&lucia, seed);
            // No glasses, no shoes, nothing of Lucia's outfit: a crop top and bikini bottoms.
            assert_eq!(t.undressed, story_clothes.len());
            assert!(story_clothes.iter().all(|c| !t.pieces.contains(c)), "Lucia's clothes are not the twin's");
            assert!(CROP_TOPS.contains(&t.top) && BIKINI_BOTTOMS.contains(&t.bottoms));
            assert_eq!(t.pieces.iter().filter(|p| CROP_TOPS.contains(&p.item)).count(), 1);
            assert_eq!(t.pieces.iter().filter(|p| BIKINI_BOTTOMS.contains(&p.item)).count(), 1);
            let outfit: Vec<u32> = t.pieces.iter().filter(|p| is_clothing(p.item) || crate::undress::is_outfit_slot(p.slot)).map(|p| p.item).collect();
            assert_eq!(outfit.len(), 2, "only her top and her bottoms: {outfit:x?}");
            assert!(outfit.contains(&t.top) && outfit.contains(&t.bottoms));
            assert!(t.pieces.contains(&ring), "her jewellery stays");
            // Her own hair, hair colour and tattoos, none of them Lucia's.
            assert!(HAIRSTYLES.contains(&t.hair) && t.hair != story_hair);
            assert!(HAIR_COLOURS.contains(&t.colour) && t.colour != story_colour);
            assert!((TWIN_TATTOOS[0]..=TWIN_TATTOOS[1]).contains(&t.tattoos.len()), "{} tattoos", t.tattoos.len());
            let design = |item: u32| TATTOOS.iter().find(|(i, _)| *i == item).map(|&(_, d)| d).unwrap();
            let mut designs: Vec<u16> = t.tattoos.iter().map(|&i| design(i)).collect();
            designs.sort_unstable();
            designs.dedup();
            assert_eq!(designs.len(), t.tattoos.len(), "two stages of one design");
            for own in story_tattoos {
                assert!(!t.tattoos.contains(&own));
                if let Some(&(_, d)) = TATTOOS.iter().find(|(i, _)| *i == own) {
                    assert!(!designs.contains(&d), "a design Lucia wears");
                }
            }
            // Lucia's hair, hair colour and tattoos are not in it; everything else of her is.
            assert_eq!(t.replaced, 2 + story_tattoos.len());
            assert!(!t.pieces.iter().any(|p| p.item == story_hair || p.item == story_colour || story_tattoos.contains(&p.item)));
            for p in &lucia {
                if !is_hair_colour_or_tattoo(p.item) && p.slot != SLOT_HAIR && p.slot != SLOT_HAIR_COLOUR && !story_clothes.contains(p) {
                    assert!(t.pieces.contains(p), "{p:?} of Lucia is missing");
                }
            }
            assert_eq!(t.pieces.len(), lucia.len() - t.replaced - t.undressed + 4 + t.tattoos.len());
            // Exactly one hair and one hair colour, in their categories (so an unknown one keeps a hair on her).
            assert_eq!(t.pieces.iter().filter(|p| p.slot == SLOT_HAIR).count(), 1);
            assert_eq!(t.pieces.iter().filter(|p| p.slot == SLOT_HAIR_COLOUR).count(), 1);
            assert!(is_lucias_own(&t.pieces), "still Lucia's face and body");
        }
        // The same seed: the same twin; other seeds: other twins.
        assert_eq!(twin_look(&lucia, 42), twin_look(&lucia, 42));
        let hairs: std::collections::HashSet<u32> = (0..200u64).map(|s| twin_look(&lucia, s).hair).collect();
        let colours: std::collections::HashSet<u32> = (0..200u64).map(|s| twin_look(&lucia, s).colour).collect();
        let tattoo_sets: std::collections::HashSet<Vec<u32>> = (0..200u64).map(|s| twin_look(&lucia, s).tattoos).collect();
        let tops: std::collections::HashSet<u32> = (0..200u64).map(|s| twin_look(&lucia, s).top).collect();
        let bottoms: std::collections::HashSet<u32> = (0..200u64).map(|s| twin_look(&lucia, s).bottoms).collect();
        assert!(hairs.len() > 40 && colours.len() > 40, "{} hairstyles, {} colours", hairs.len(), colours.len());
        assert!(tops.len() > 30 && bottoms.len() > 20, "{} tops, {} bottoms", tops.len(), bottoms.len());
        assert_eq!(tattoo_sets.len(), 200);
        // Only what the game can put on right now, wherever there is a choice: one known
        // hairstyle, one known top, no known bottoms (then any), every second tattoo.
        let (one_hair, one_top) = (HAIRSTYLES[17], CROP_TOPS[40]);
        let known_tattoos: Vec<u32> = TATTOOS.iter().step_by(2).map(|t| t.0).collect();
        let known = |item: u32| item == one_hair || item == one_top || HAIR_COLOURS.contains(&item) || known_tattoos.contains(&item);
        for seed in 0..100u64 {
            let t = twin_look_of(&lucia, seed, known);
            assert_eq!((t.hair, t.top), (one_hair, one_top));
            assert!(BIKINI_BOTTOMS.contains(&t.bottoms));
            assert!(t.tattoos.len() >= TWIN_TATTOOS[0] && t.tattoos.iter().all(|i| known_tattoos.contains(i)));
        }
        // Without a story look: from the default look (no tattoos), still a whole twin.
        let default_look: Vec<Piece> = lucia.iter().copied().filter(|p| LUCIA_BODY.contains(&p.item)).collect();
        let t = twin_look(&default_look, 7);
        assert_eq!((t.replaced, t.undressed), (0, 0));
        assert!(t.tattoos.len() >= TWIN_TATTOOS[0]);
    }

    #[test]
    fn the_twin_goes_on_over_her_default_look() {
        let base = 0x44E2_1C90;
        // She appeared in Lucia's default look: body, the default hair, one default tattoo, a dress.
        let default_hair = piece(0x0BAD_0001, base, SLOT_HAIR);
        let default_tattoo = piece(0x871D_1C92, base, 0x7A77);
        let dress = piece(0xC107_0099, base, 0x7ACE);
        let mut worn: Vec<Piece> = story().iter().copied().filter(|p| LUCIA_BODY.contains(&p.item)).collect();
        worn.extend([default_hair, default_tattoo, dress]);
        // (A twin who happens to get the default look's tattoo herself keeps it on: not this one.)
        let t = (0..100u64).map(|s| twin_look(&story(), s)).find(|t| !t.tattoos.contains(&default_tattoo.item)).unwrap();
        let p = plan(&worn, &t.pieces, |_| true, base);
        // The default hair and tattoo come off, her own hair, colour and tattoos go on.
        assert!(p.steps.contains(&(default_hair.item, base, false)) && p.steps.contains(&(default_tattoo.item, base, false)));
        assert!(p.steps.contains(&(t.hair, base, true)) && p.steps.contains(&(t.colour, base, true)));
        // The default look's dress comes off, her crop top and bikini bottoms go on.
        assert!(p.steps.contains(&(dress.item, base, false)));
        assert!(p.steps.contains(&(t.top, base, true)) && p.steps.contains(&(t.bottoms, base, true)));
        assert!(t.tattoos.iter().all(|&i| p.steps.contains(&(i, base, true))));
        assert!(p.steps.iter().all(|s| !LUCIA_BODY.contains(&s.0)), "her body is not touched");
        // The game does not know her hair right now: the default hair stays (no bald twin).
        let p = plan(&worn, &t.pieces, |item| item != t.hair, base);
        assert!(!p.steps.contains(&(default_hair.item, base, false)));
        assert!(!p.adds.contains(&t.hair));
        // Counting what she has on.
        assert_eq!(wearing(&worn, &[t.hair, default_hair.item]), 1);
        assert_eq!(wearing(&t.pieces, &t.tattoos), t.tattoos.len());
    }

    #[test]
    fn the_catalog_lists_hold_what_the_twin_needs() {
        // Sorted for the search, and every list item is one of them.
        assert!(HAIR_COLOUR_TATTOO_ITEMS.windows(2).all(|w| w[0] < w[1]));
        assert!(HAIRSTYLES.iter().chain(HAIR_COLOURS.iter()).all(|&i| is_hair_colour_or_tattoo(i)));
        assert!(TATTOOS.iter().all(|&(i, _)| is_hair_colour_or_tattoo(i)));
        // Lucia's real story hair, hair colour and tattoos (from a copied look) are found.
        for item in [0x59A5_8B7F, 0x6FCE_18C7, 0x871D_1C92, 0xB52F_4773, 0xA28F_BBB7] {
            assert!(is_hair_colour_or_tattoo(item), "{item:#010x}");
        }
        // Her body, clothes, piercings and make-up are not.
        for item in [0x5BA5_864B, 0xC4A5_0FF5, 0x52DD_A552, 0xCB61_5D5F, 0x1058_A252] {
            assert!(!is_hair_colour_or_tattoo(item), "{item:#010x}");
        }
        // The clothes list: sorted for the search; it knows Lucia's real swimsuit, glasses and
        // shoes and every top and bottom the twin may get, but nothing of her body, hair,
        // tattoos, piercings or make-up.
        assert!(CLOTHING_ITEMS.windows(2).all(|w| w[0] < w[1]));
        for item in [0xACEE_29F6, 0xB131_39E2, 0xF140_2EF3] {
            assert!(is_clothing(item) && !is_hair_colour_or_tattoo(item), "{item:#010x}");
        }
        assert!(CROP_TOPS.iter().chain(BIKINI_BOTTOMS.iter()).all(|&i| is_clothing(i)));
        assert!(LUCIA_BODY.iter().all(|&i| !is_clothing(i)));
        assert!(HAIR_COLOUR_TATTOO_ITEMS.iter().all(|&i| !is_clothing(i)));
        for item in [0x5BA5_864B, 0xC4A5_0FF5, 0x59A5_8B7F, 0x6FCE_18C7, 0x871D_1C92] {
            assert!(!is_clothing(item), "{item:#010x}");
        }
        assert!(CROP_TOPS.len() >= 40 && BIKINI_BOTTOMS.len() >= 25);
        let mut both: Vec<u32> = CROP_TOPS.iter().chain(BIKINI_BOTTOMS.iter()).copied().collect();
        both.sort_unstable();
        both.dedup();
        assert_eq!(both.len(), CROP_TOPS.len() + BIKINI_BOTTOMS.len());
        // Outfit categories: clothes, shoes, glasses; not piercings, skin layers, jewellery, hair.
        for slot in [0x1FA3_2872, 0xD7C6_BADD, 0x777E_C6EF, 0xD49A_5421, crate::undress::SLOT_GLASSES_2, 0x768B_C00A, 0xA997_270C] {
            assert!(crate::undress::is_outfit_slot(slot), "{slot:#010x}");
        }
        for slot in [0x1B2A_E76C, 0x3459_6CE1, 0x4E34_7DC1, 0x284F_1925, 0x7939_AA29, SLOT_HAIR, SLOT_HAIR_COLOUR, 0] {
            assert!(!crate::undress::is_outfit_slot(slot), "{slot:#010x}");
        }
        // Enough to choose from, and room for the most tattoos.
        assert!(HAIRSTYLES.len() >= 50 && HAIR_COLOURS.len() >= 50);
        let mut designs: Vec<u16> = TATTOOS.iter().map(|&(_, d)| d).collect();
        designs.sort_unstable();
        designs.dedup();
        assert!(designs.len() >= 4 * TWIN_TATTOOS[1]);
        // Each list holds each item once.
        let all: std::collections::HashSet<u32> = HAIRSTYLES.iter().chain(HAIR_COLOURS.iter()).copied().chain(TATTOOS.iter().map(|t| t.0)).collect();
        assert_eq!(all.len(), HAIRSTYLES.len() + HAIR_COLOURS.len() + TATTOOS.len());
        // The categories are the joaat of their names.
        assert_eq!(crate::math::joaat32("hair"), SLOT_HAIR);
        assert_eq!(crate::math::joaat32("haircolor"), SLOT_HAIR_COLOUR);
    }

    #[test]
    fn the_look_survives_the_file() {
        let text = format_look(&story());
        assert!(text.starts_with("; VISF+"));
        assert_eq!(text.lines().filter(|l| l.starts_with("piece = ")).count(), story().len());
        assert_eq!(parse_look(&text), story());
        // Hand-edited and broken lines: what is no piece is skipped.
        let odd = "piece=0000ABCD : 44e21c90 : 0000beef\r\n; piece = 1:2:3\r\npiece = xyz:1:2\r\npiece = 1:2\r\npiece = 1:2:3:4\r\npiece = 0:2:3\r\nother = 5\r\n";
        assert_eq!(parse_look(odd), vec![piece(0xABCD, 0x44E2_1C90, 0xBEEF)]);
        assert!(parse_look("").is_empty());
    }

    #[test]
    fn the_story_look_replaces_what_the_default_look_has_differently() {
        let base = 0x44E2_1C90;
        let all = |_: u32| true;
        let s = story();
        // The default look: the same body, another hair, no tattoos, a jacket the story has not.
        let mut worn: Vec<Piece> = s.iter().copied().filter(|p| LUCIA_BODY.contains(&p.item)).collect();
        let default_hair = piece(0x4A1B_0099, 0x22, 0x4A12);
        let jacket = piece(0xC107_0099, 0x44, 0x7ACE);
        worn.extend([default_hair, jacket]);
        let p = plan(&worn, &s, all, base);
        assert_eq!(p.undefined, 0);
        // Off: the default hair and the jacket. On: story hair, both tattoos, top, shorts.
        let off: Vec<u32> = p.steps.iter().filter(|s| !s.2).map(|s| s.0).collect();
        assert_eq!(off, [default_hair.item, jacket.item]);
        let mut on = p.adds.clone();
        on.sort();
        assert_eq!(on, [0x4A1B_0001, 0x7A77_0001, 0x7A77_0002, 0xC107_0001, 0xC107_0002]);
        assert_eq!(p.steps.iter().filter(|s| s.2).count(), 5);
        assert!(p.steps.iter().all(|s| !LUCIA_BODY.contains(&s.0)), "the body both looks share is not touched");
        // Everything that comes off stands before everything that goes on.
        let first_on = p.steps.iter().position(|s| s.2).unwrap();
        assert!(p.steps[..first_on].iter().all(|s| !s.2) && p.steps[first_on..].iter().all(|s| s.2));
        // Not there yet, then there.
        assert!(!applied(&worn, &p.adds));
        assert!(applied(&s, &p.adds));
        // Already in the story look: nothing to do.
        let again = plan(&s, &s, all, base);
        assert!(again.steps.is_empty() && again.adds.is_empty());
        assert!(applied(&s, &again.adds));

        // The game does not know the story hair right now: it is left out and the default hair stays.
        let p = plan(&worn, &s, |item| item != 0x4A1B_0001, base);
        assert_eq!(p.undefined, 1);
        assert!(!p.adds.contains(&0x4A1B_0001));
        assert!(p.steps.iter().all(|s| s.0 != default_hair.item), "no bald Lucia");
        assert!(p.steps.contains(&(jacket.item, jacket.variant, false)));

        // The same item in another variant (a recoloured top): the old one off, the new one on.
        let mut recoloured = s.clone();
        let top = recoloured.iter_mut().find(|p| p.item == 0xC107_0001).unwrap();
        top.variant = 0x55;
        let p = plan(&s, &recoloured, all, base);
        assert_eq!(p.steps, [(0xC107_0001, 0x44, false), (0xC107_0001, 0x55, true)]);
        // A piece without a variant gets the base variant (the game refuses variant 0).
        let p = plan(&[], &[piece(0x77, 0, 0x1)], all, base);
        assert_eq!(p.steps, [(0x77, base, true)]);
    }
}
