//! Reads what the game knows about a piece of clothing or a tattoo (VISF+ 3.1.0): its category,
//! its variants, its tags, and whether it is a tattoo. Only reads; the offsets are those of
//! `mods/vi-body` (`hair_makeup.rs`, `body_details.rs`) and `mods/salon-plus` (`clothing.rs`),
//! game 1.0.2.1.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::rva::{RVA_ITEM_DEF, base, is_valid_ptr, rd};
use crate::undress::{BASE_VARIANT, Piece};

/// Tag "what kind of piece": a tattoo carries `joaat("tattoo")`.
const TAG_KIND: u32 = 0x002F_77D9;
const KIND_TATTOO: u32 = 0x43D7_60CB;
/// Tag with the skin decorations a piece draws (tattoos, make-up, skin marks).
const TAG_DECORATIONS: u32 = 0xD9F1_087B;
/// The game's table of skin decorations: `+0x0C` count, `+0x10` records of `0xE0` bytes (hash at
/// `+4`, group at `+0x68`, body part at `+0x6C`); `+0x1C` / `+0x20` the sets of several.
const RVA_DECORATIONS: usize = 0x08F0_2DD8;
const RVA_FIND_DECORATION_SET: usize = 0x025D_C970;
const DECORATION_SIZE: usize = 0xE0;
/// Decoration group 0 is tattoos (2 is make-up).
const GROUP_TATTOO: i32 = 0;

/// Categories that hold no tattoo: body, head, hair, make-up, nails, piercings, nude pieces (those
/// of Lucia's own look that the game's catalog names as something else, or not as a tattoo).
const NOT_TATTOO_SLOTS: [u32; 44] = [
    0x0458_B227, 0x089F_5A97, 0x0CAF_711B, 0x0EFE_3892, 0x1E04_7664, 0x378A_D10C, 0x3817_131D, 0x3F69_BB8E,
    0x4492_5BFD, 0x560B_FB65, 0x56B9_E6B8, 0x63C0_F7BA, 0x7C50_AD43, 0x7DEF_79EA, 0x83A6_64E7, 0x83BC_550A,
    0x864B_03AE, 0x88F6_A116, 0x93D0_787E, 0x953E_5DCB, 0x96ED_AE5C, 0x9D28_3797, 0xA228_CC57, 0xB7F3_ECA1,
    0xBB5A_1E47, 0xBC5D_1108, 0xC23F_B388, 0xC8BC_4E01, 0xC946_9A2B, 0xCC22_98F7, 0xD5BF_26C2, 0xDAFC_38D7,
    0xDC6B_933B, 0xDF1E_409B, 0xEA24_B45E, 0xEA89_141B, 0xF87B_A513, 0x2B7F_9BC8, 0x8F42_DC14, 0x2A7A_13A4,
    0x44D2_709F, 0xDE72_533B, 0x38B8_4C7D, 0x1B2A_E76C, // beard / eyelashes / hairstrands / piercings
];

fn def_of(item: u32) -> Option<usize> {
    let b = base();
    if b == 0 || item == 0 {
        return None;
    }
    // SAFETY: the game's item lookup (as `rva::item_def_exists`), a pure lookup.
    let def = unsafe {
        let f: extern "win64" fn(u8, u32) -> usize = std::mem::transmute(b + RVA_ITEM_DEF);
        f(0, item)
    };
    is_valid_ptr(def).then_some(def)
}

/// The category the piece is worn in (`0` if the game does not know the item right now).
pub fn slot_of(item: u32) -> u32 {
    def_of(item).and_then(|def| unsafe { rd::<u32>(def + 0x18) }).unwrap_or(0)
}

/// The variants the game has for the item.
fn variants_of(def: usize) -> Vec<(u32, usize)> {
    let n = unsafe { rd::<u32>(def + 0x0C) }.unwrap_or(0).min(64) as usize;
    let list = unsafe { rd::<usize>(def + 0x10) }.unwrap_or(0);
    if n == 0 || !is_valid_ptr(list) {
        return Vec::new();
    }
    (0..n).filter_map(|i| unsafe { rd::<u32>(list + i * 0xB8) }.map(|v| (v, list + i * 0xB8))).collect()
}

/// Pure: the variant to put on when the file names none: the base one, else the first there is.
pub fn pick_variant(asked: u32, there: &[u32]) -> u32 {
    if asked != 0 {
        asked
    } else if there.is_empty() || there.contains(&BASE_VARIANT) {
        BASE_VARIANT
    } else {
        there[0]
    }
}

/// The piece as it can be put on now: its category, and a variant if none was named.
pub fn piece(item: u32, variant: u32) -> Option<Piece> {
    let def = def_of(item)?;
    let there: Vec<u32> = variants_of(def).into_iter().map(|v| v.0).collect();
    let variant = pick_variant(variant, &there);
    if !there.is_empty() && !there.contains(&variant) {
        tracing::info!("intimacy[clothes]: item {item:08X} has no variant {variant:08X} in the game's list {there:08X?}");
    }
    Some(Piece { item, variant, slot: slot_of(item) })
}

fn tag_values(table: usize, count: usize, key: u32, out: &mut Vec<u32>) {
    if count == 0 || count > 256 || !is_valid_ptr(table) {
        return;
    }
    for i in 0..count {
        let entry = table + i * 0x18;
        if unsafe { rd::<u32>(entry) } != Some(key) {
            continue;
        }
        let n = unsafe { rd::<u32>(entry + 0x0C) }.unwrap_or(0) as usize;
        let values = unsafe { rd::<usize>(entry + 0x10) }.unwrap_or(0);
        if n == 0 || n > 64 || !is_valid_ptr(values) {
            continue;
        }
        for j in 0..n {
            if let Some(v) = unsafe { rd::<u32>(values + j * 4) } {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
    }
}

/// All values of one tag on an item: its own, its variant's and its parents'.
fn tags(mut item: u32, variant: u32, key: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for _ in 0..6 {
        let Some(def) = def_of(item) else { break };
        let n = unsafe { rd::<u16>(def + 0x38) }.unwrap_or(0) as usize;
        tag_values(unsafe { rd::<usize>(def + 0x30) }.unwrap_or(0), n, key, &mut out);
        if let Some((_, v)) = variants_of(def).into_iter().find(|(v, _)| *v == variant && variant != 0) {
            let n = unsafe { rd::<u16>(v + 0xB0) }.unwrap_or(0) as usize;
            tag_values(unsafe { rd::<usize>(v + 0xA8) }.unwrap_or(0), n, key, &mut out);
        }
        let parent = unsafe { rd::<u32>(def + 4) }.unwrap_or(0);
        if parent == 0 || parent == item {
            break;
        }
        item = parent;
    }
    out
}

/// The `(group, body part)` of every record behind a decoration hash (a set has several).
fn decorations(hash: u32) -> Vec<(i32, u32)> {
    let b = base();
    let store = unsafe { rd::<usize>(b + RVA_DECORATIONS) }.unwrap_or(0);
    if b == 0 || hash == 0 || !is_valid_ptr(store) {
        return Vec::new();
    }
    let count = unsafe { rd::<u32>(store + 0x0C) }.unwrap_or(0).min(65_536) as usize;
    let list = unsafe { rd::<usize>(store + 0x10) }.unwrap_or(0);
    if count == 0 || !is_valid_ptr(list) {
        return Vec::new();
    }
    let find = |hash: u32| {
        let rec = (0..count).map(|i| list + i * DECORATION_SIZE).find(|r| unsafe { rd::<u32>(r + 4) } == Some(hash))?;
        Some((unsafe { rd::<i32>(rec + 0x68) }?, unsafe { rd::<u32>(rec + 0x6C) }?))
    };
    if let Some(one) = find(hash) {
        return vec![one];
    }
    let sets = unsafe { rd::<u32>(store + 0x1C) }.unwrap_or(0);
    let set_list = unsafe { rd::<usize>(store + 0x20) }.unwrap_or(0);
    if sets == 0 || !is_valid_ptr(set_list) {
        return Vec::new();
    }
    // SAFETY: the game's lookup in the table of sets, as `vi-body` calls it; a pure lookup.
    let set = unsafe {
        let f: extern "win64" fn(u32, usize, u32) -> usize = std::mem::transmute(b + RVA_FIND_DECORATION_SET);
        f(sets, set_list, hash)
    };
    if !is_valid_ptr(set) {
        return Vec::new();
    }
    let n = unsafe { rd::<u32>(set + 0x0C) }.unwrap_or(0).min(16) as usize;
    let members = unsafe { rd::<usize>(set + 0x10) }.unwrap_or(0);
    if !is_valid_ptr(members) {
        return Vec::new();
    }
    (0..n).filter_map(|i| unsafe { rd::<u32>(members + i * 4) }).filter_map(find).collect()
}

/// Pure: is a piece a tattoo? In this order: the game's catalog names it one; its category is
/// known to be something else; it is tagged as one; it draws decorations of the tattoo group.
fn decide(in_catalog: bool, slot: u32, kinds: &[u32], groups: &[i32]) -> bool {
    if in_catalog {
        return true;
    }
    if NOT_TATTOO_SLOTS.contains(&slot) || crate::undress::full_strip_slot(slot) {
        return false;
    }
    kinds.contains(&KIND_TATTOO) || (!groups.is_empty() && groups.iter().all(|g| *g == GROUP_TATTOO))
}

/// What was found out for an item (an item keeps what it is).
static KNOWN: Mutex<Option<HashMap<(u32, u32), bool>>> = Mutex::new(None);

pub fn is_tattoo(p: &Piece) -> bool {
    let key = (p.item, p.variant);
    if let Some(known) = KNOWN.lock().ok().and_then(|k| k.as_ref().and_then(|m| m.get(&key).copied())) {
        return known;
    }
    let in_catalog = crate::clothes_data::TATTOO_ITEMS.binary_search(&p.item).is_ok();
    let exists = in_catalog || def_of(p.item).is_some();
    let (mut kinds, mut decos) = (Vec::new(), Vec::new());
    if !in_catalog && exists {
        kinds = tags(p.item, p.variant, TAG_KIND);
        for hash in tags(p.item, p.variant, TAG_DECORATIONS) {
            decos.extend(decorations(hash));
        }
    }
    let groups: Vec<i32> = decos.iter().map(|d| d.0).collect();
    let yes = decide(in_catalog, p.slot, &kinds, &groups);
    if exists {
        if let Ok(mut known) = KNOWN.lock() {
            known.get_or_insert_with(HashMap::new).insert(key, yes);
        }
        // Only what is neither plain clothing nor in the catalog: to check the decision in the log.
        if !in_catalog && (!decos.is_empty() || !kinds.is_empty()) {
            tracing::info!(
                "intimacy[clothes]: {:08X}:{:08X} in category {:08X}: {} (kinds {kinds:08X?}, decorations (group, part) {decos:X?})",
                p.item,
                p.variant,
                p.slot,
                if yes { "a tattoo" } else { "no tattoo" }
            );
        }
    }
    yes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tattoos_are_told_from_make_up_skin_and_clothes() {
        let free = 0x0D1F_1B4D; // the category of one of Lucia's tattoos
        assert!(decide(true, 0, &[], &[]), "the catalog's word counts, wherever it is worn");
        assert!(decide(false, free, &[KIND_TATTOO], &[]));
        assert!(decide(false, free, &[], &[0, 0]));
        assert!(!decide(false, free, &[], &[2]), "make-up");
        assert!(!decide(false, free, &[], &[0, 2]));
        assert!(!decide(false, free, &[], &[]), "nothing known about it: left alone");
        assert!(!decide(false, 0x378A_D10C, &[KIND_TATTOO], &[0]), "never the head");
        assert!(!decide(false, 0xA997_270C, &[], &[0]), "never a bra");
        // Lucia's tattoos sit in none of the excluded categories.
        for s in [0x012A_53DE, 0x04D1_72F6, 0x089B_9D09, 0x0D1F_1B4D, 0x1292_6679, 0x2E3F_F261, 0x375C_D11A, 0x399F_B475, 0x8CF6_10FC, 0x99AD_9136, 0xA87A_2E0F, 0xB28D_1F1A, 0xCDD2_0C03, 0xD75A_045F, 0xE232_C2D2] {
            assert!(!NOT_TATTOO_SLOTS.contains(&s), "{s:#x}");
        }
        assert!(crate::clothes_data::TATTOO_ITEMS.windows(2).all(|w| w[0] < w[1]));
        assert!(crate::clothes_data::TATTOO_ITEMS.binary_search(&0x871D_1C92).is_ok());
    }

    #[test]
    fn a_piece_without_a_variant_gets_the_base_one() {
        assert_eq!(pick_variant(0, &[]), BASE_VARIANT);
        assert_eq!(pick_variant(0, &[7, BASE_VARIANT]), BASE_VARIANT);
        assert_eq!(pick_variant(0, &[7, 8]), 7);
        assert_eq!(pick_variant(9, &[7, 8]), 9, "what the file names is taken as it is");
    }
}
