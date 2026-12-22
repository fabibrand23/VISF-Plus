//! What the clothes keys chose for a woman (VISF+ 3.1.0), as plain data: which of the four
//! categories (top, bottom, shoes, tattoos) are chosen by the player, what she wore there before,
//! and what has to come off and go on. `undress` keeps one `Choice` per woman next to what the
//! scene took off her and does the game side; `clothes_cycle` reads the text file and the keys.
//!
//! A category nobody chose stays with the scene's undress level, exactly as before 3.1.0.

use crate::undress::{BASE_VARIANT, Piece};

pub const TOPS: usize = 0;
pub const BOTTOMS: usize = 1;
pub const SHOES: usize = 2;
pub const TATTOOS: usize = 3;
pub const CATEGORIES: usize = 4;

/// The game's category names behind the numbers: see `metaped_categories.txt` of the Kerosene
/// research (the hash is `joaat(name)`); the unnamed ones are the strip list's (`undress`).
const TOP_SLOTS: &[u32] = &[
    0xB717_4333, 0x3F50_F104, 0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0x690F_FEE0, 0x96B7_9275, // tshirts / tanktops / shirts / hoodies / jackets / gilets / sweatshirts / ?
    0xE067_789F, 0xAC82_AD6B, 0xA292_6F9B, 0x8024_7D56, 0xA90A_E93C, 0xBCFE_AD6C, 0xF2A8_5059, 0xE06D_30CE, // dress / fullbody / ? / ? / ? / ? / ? / coats
    0x485E_E834, 0x1F46_FAEE, // vests / ?
    0xA997_270C, 0x3459_6CE1, 0xB26E_035D, 0x1FA3_2872, 0xB448_9362, // bras / basetops / lingerie / swimsuit / pasties
    0x0502_8601, 0x0818_A780, 0x12E1_16B2, 0x156C_4292, 0x20AA_FA4D, 0x2530_336D, // altbras / althoodies / altswimsuit / altlingerie / altfullbody / alttshirts
    0x2CAA_4535, 0x52B1_6A2E, 0x69BE_105F, 0xCDC8_E407, 0xD0C4_E8D3, 0xECE2_D351, // altsweatshirts / altvests / altgilets / alttanktops / altshirts / altcoats
    0xF6DA_9DB6, 0xAD66_4D61, 0x596D_BAB8, // altdress / altjackets / costume
];
const BOTTOM_SLOTS: &[u32] = &[
    0x1D4C_528A, 0x9173_11A8, 0xA0E3_AB7F, 0x768B_C00A, 0x4E34_7DC1, // pants / shorts / skirts / undies / basebottoms
    0x3E3E_663E, 0x49C1_2CE0, 0xC9A2_3663, 0xDAB8_7ACE, 0xF6D4_976D, // altundies / altshorts / altpants / altskirts / cycling
];
const SHOE_SLOTS: &[u32] = &[
    0xD7C6_BADD, 0x777E_C6EF, 0x7B42_0F92, // shoes / boots / socks
    0xC694_E875, 0x2393_DFC8, 0x0F8C_1911, // altshoes / altboots / altsocks
];
/// Tops that go down to the hips: dress, fullbody, swimsuit, costume and their second layers.
const ONE_PIECE_SLOTS: &[u32] = &[0xE067_789F, 0xAC82_AD6B, 0x1FA3_2872, 0x596D_BAB8, 0xF6DA_9DB6, 0x20AA_FA4D, 0x12E1_16B2];
/// Skin-tight base layers (nets, tights) show the skin under them.
const SEE_THROUGH_SLOTS: &[u32] = &[0x3459_6CE1, 0x4E34_7DC1];
const SKIRT_SLOTS: &[u32] = &[0xA0E3_AB7F, 0xDAB8_7ACE];

/// Pure: the clothes category of a slot (tattoos have no slots of their own that we know).
pub fn clothes_category(slot: u32) -> Option<usize> {
    if TOP_SLOTS.contains(&slot) {
        Some(TOPS)
    } else if BOTTOM_SLOTS.contains(&slot) {
        Some(BOTTOMS)
    } else if SHOE_SLOTS.contains(&slot) {
        Some(SHOES)
    } else {
        None
    }
}

/// Pure: do these tops hide the breasts (the nude nipple pieces would stick out of a bra)?
pub fn covers_chest(tops: &[Piece]) -> bool {
    tops.iter().any(|p| TOP_SLOTS.contains(&p.slot) && !SEE_THROUGH_SLOTS.contains(&p.slot))
}

/// Pure: do these pieces hide the crotch? Skirts and net tights do not.
pub fn covers_crotch(pieces: &[Piece]) -> bool {
    pieces.iter().any(|p| {
        ONE_PIECE_SLOTS.contains(&p.slot)
            || (BOTTOM_SLOTS.contains(&p.slot) && !SEE_THROUGH_SLOTS.contains(&p.slot) && !SKIRT_SLOTS.contains(&p.slot))
    })
}

fn variant_of(p: &Piece) -> u32 {
    if p.variant == 0 { BASE_VARIANT } else { p.variant }
}

/// Pure: the same piece in the same variant (0 is the base variant).
pub fn same(a: &Piece, b: &Piece) -> bool {
    a.item == b.item && variant_of(a) == variant_of(b)
}

fn holds(list: &[Piece], p: &Piece) -> bool {
    list.iter().any(|x| same(x, p))
}

fn add_new(list: &mut Vec<Piece>, p: Piece) {
    if !holds(list, &p) {
        list.push(p);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatState {
    /// The player chose something for this category: exactly `want` is worn in it.
    pub managed: bool,
    pub want: Vec<Piece>,
    /// What she wore in it before the first choice of this scene.
    pub before: Vec<Piece>,
    /// Her own pieces ("Original"): the same, unless she kept chosen clothes from a scene before.
    pub orig: Vec<Piece>,
    /// Everything the keys ever put on her in it (comes off at the end).
    pub put: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub ped: usize,
    pub cats: [CatState; CATEGORIES],
    /// When the last outfit request for it was queued.
    pub asked_ms: u64,
    /// How often missing pieces are still asked for.
    pub tries_left: u8,
    /// Pieces that never went on were reported once.
    pub reported: bool,
    /// The next undress level takes the chosen clothes back (the outfit key, the clothes key).
    pub fresh: bool,
}

/// What an outfit request has to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub off: Vec<Piece>,
    pub on: Vec<Piece>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.off.is_empty() && self.on.is_empty()
    }

    pub fn steps(&self) -> Vec<(u32, u32, bool)> {
        let off = self.off.iter().map(|p| (p.item, variant_of(p), false));
        off.chain(self.on.iter().map(|p| (p.item, variant_of(p), true))).collect()
    }
}

impl Choice {
    pub fn new(ped: usize) -> Self {
        Self { ped, cats: Default::default(), asked_ms: 0, tries_left: 0, reported: false, fresh: false }
    }

    pub fn managed(&self, cat: usize) -> bool {
        self.cats[cat].managed
    }

    pub fn any_managed(&self) -> bool {
        self.cats.iter().any(|c| c.managed)
    }

    /// Takes a category over: `before` is what she wears or wore there at the scene's start,
    /// `kept` her own pieces if that was not hers but kept from an earlier scene.
    pub fn manage(&mut self, cat: usize, before: Vec<Piece>, kept: Option<Vec<Piece>>) {
        if !self.cats[cat].managed {
            let orig = kept.unwrap_or_else(|| before.clone());
            self.cats[cat] = CatState { managed: true, want: Vec::new(), before, orig, put: Vec::new() };
        }
    }

    /// Is `p` worn because the player chose it?
    pub fn wants(&self, p: &Piece) -> bool {
        self.cats.iter().any(|c| c.managed && holds(&c.want, p))
    }

    fn wants_item(&self, item: u32) -> bool {
        self.cats.iter().any(|c| c.managed && c.want.iter().any(|w| w.item == item))
    }

    /// Did the keys put `p` on her at some time (and it is not her own)?
    pub fn ever_put(&self, p: &Piece) -> bool {
        self.cats.iter().any(|c| holds(&c.put, p))
    }

    /// Did she wear `p` at the scene's start, in a category that was chosen since?
    pub fn was_worn(&self, p: &Piece) -> bool {
        self.cats.iter().any(|c| c.managed && holds(&c.before, p))
    }

    /// `p` is being put on. `true`: the player chose it (noted, unless she came with it).
    pub fn note_put(&mut self, p: &Piece) -> bool {
        let Some(cat) = self.cats.iter_mut().find(|c| c.managed && holds(&c.want, p)) else { return false };
        if !holds(&cat.before, p) {
            add_new(&mut cat.put, *p);
        }
        true
    }

    /// Which parts of her body show: `None` = the scene's level decides, as always.
    /// `(breasts, crotch)`.
    pub fn bare(&self) -> (Option<bool>, Option<bool>) {
        let tops = &self.cats[TOPS];
        let bottoms = &self.cats[BOTTOMS];
        let chest = tops.managed.then(|| !covers_chest(&tops.want));
        let one_piece = tops.managed && covers_crotch(&tops.want);
        let crotch = if one_piece { Some(false) } else { bottoms.managed.then(|| !covers_crotch(&bottoms.want)) };
        (chest, crotch)
    }
}

/// What the scene itself wants of her, next to the player's choices.
pub struct Scene<'a> {
    /// Does the scene's undress level take this piece off?
    pub strips: &'a dyn Fn(&Piece) -> bool,
    /// The nude pieces (and stage clothes) her level and her choices need.
    pub needs: &'a [Piece],
    /// Nude pieces the mod put on that would show through her clothes now.
    pub covered: &'a [Piece],
    /// The category of a worn piece.
    pub category: &'a dyn Fn(&Piece) -> Option<usize>,
}

/// Pure: what has to come off and go on. `strict`: a chosen piece worn in another variant is
/// changed (a key press); otherwise the same item counts as worn, whatever variant the game
/// notes for it, so that nothing is asked for again and again.
pub fn diff(worn: &[Piece], choice: &Choice, scene: &Scene, strict: bool) -> Diff {
    let mut d = Diff::default();
    for w in worn {
        if choice.wants(w) || (!strict && choice.wants_item(w.item)) {
            continue;
        }
        let off = if choice.ever_put(w) || holds(scene.covered, w) {
            true
        } else {
            match (scene.category)(w) {
                Some(c) if choice.managed(c) => true,
                _ => (scene.strips)(w),
            }
        };
        if off {
            add_new(&mut d.off, *w);
        }
    }
    let is_on = |p: &Piece| worn.iter().any(|w| if strict { same(w, p) } else { w.item == p.item });
    for p in choice.cats.iter().filter(|c| c.managed).flat_map(|c| c.want.iter()) {
        if !is_on(p) {
            add_new(&mut d.on, *p);
        }
    }
    for p in scene.needs {
        if !worn.iter().any(|w| w.item == p.item) {
            add_new(&mut d.on, *p);
        }
    }
    d
}

/// Pure: her own pieces of a category before the first choice: what she wears there and what the
/// scene took off her, without what the mod put on.
pub fn originals(worn: &[Piece], saved: &[Piece], added: &[Piece], cat: usize, category: impl Fn(&Piece) -> Option<usize>) -> Vec<Piece> {
    let mut own = Vec::new();
    for p in worn.iter().chain(saved) {
        if category(p) == Some(cat) && !added.iter().any(|a| a.item == p.item) {
            add_new(&mut own, *p);
        }
    }
    own
}

/// Pure: outside a scene: what comes off and goes on so that she wears exactly `sets` (per
/// category; `None` = left as it is). `strict`: another variant of an item is changed too.
pub fn outside_diff(
    worn: &[Piece],
    sets: &[Option<Vec<Piece>>; CATEGORIES],
    strict: bool,
    category: impl Fn(&Piece) -> Option<usize>,
) -> Diff {
    let equal = |a: &Piece, b: &Piece| if strict { same(a, b) } else { a.item == b.item };
    let mut d = Diff::default();
    for (cat, set) in sets.iter().enumerate() {
        let Some(set) = set else { continue };
        let there = worn.iter().filter(|p| category(p) == Some(cat));
        d.off.extend(there.filter(|p| !set.iter().any(|s| equal(s, p))));
        d.on.extend(set.iter().filter(|s| !worn.iter().any(|w| equal(w, s))));
    }
    d
}

/// Pure: gives the clothes categories (not the tattoos) back to the scene. Returns what she would
/// wear without the choices (`worn` with what she came with in place of the chosen pieces), the
/// chosen pieces that are on her now, and what she came with that is not.
pub fn drop_clothes(choice: &mut Choice, worn: &[Piece]) -> (Vec<Piece>, Vec<Piece>, Vec<Piece>) {
    let (mut without, mut chosen, mut missing) = (worn.to_vec(), Vec::new(), Vec::new());
    for cat in [TOPS, BOTTOMS, SHOES] {
        let state = std::mem::take(&mut choice.cats[cat]);
        for p in state.put {
            without.retain(|w| !same(w, &p));
            if holds(worn, &p) {
                add_new(&mut chosen, p);
            }
        }
        for p in state.before {
            if !holds(worn, &p) {
                add_new(&mut missing, p);
            }
            add_new(&mut without, p);
        }
    }
    (without, chosen, missing)
}

/// Pure: the steps that bring her back to how she was before the scene. `added` the nude pieces
/// the scene put on, `saved` what it took off. With `keep_tattoos` the chosen tattoos stay.
/// Her own pieces are taken off first as well, so the request is right whatever she wears now.
pub fn restore_steps(added: &[Piece], saved: &[Piece], choice: &Choice, keep_tattoos: bool) -> Vec<(u32, u32, bool)> {
    let keep = |cat: usize| keep_tattoos && cat == TATTOOS;
    let cats = || choice.cats.iter().enumerate().filter(move |(i, c)| c.managed && !keep(*i)).map(|(_, c)| c);
    let mut d = Diff::default();
    for p in added.iter().chain(cats().flat_map(|c| c.put.iter())).chain(cats().flat_map(|c| c.before.iter())) {
        add_new(&mut d.off, *p);
    }
    for p in saved.iter().filter(|p| !choice.ever_put(p)).chain(cats().flat_map(|c| c.before.iter())) {
        add_new(&mut d.on, *p);
    }
    d.steps()
}

/// How a woman goes on after a scene (`after_scene`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct After {
    pub steps: Vec<(u32, u32, bool)>,
    /// Per category: `Some(her own pieces)` if she wears something else from now on, so that
    /// "Original" still finds them in the next scene; `None` if she wears her own.
    pub own: [Option<Vec<Piece>>; CATEGORIES],
    /// Per category the scene decided something about: what she wears there now.
    pub wears: [Option<Vec<Piece>>; CATEGORIES],
}

/// Pure: the same pieces, in any order.
pub fn alike(a: &[Piece], b: &[Piece]) -> bool {
    a.len() == b.len() && a.iter().all(|p| holds(b, p))
}

/// Pure (VISF+ 3.1.2): the scene is over and she keeps what was chosen: the chosen pieces and
/// tattoos stay on, everything else comes back as in `restore_steps`. A clothes category chosen
/// "off" comes back too (she does not walk around naked); tattoos chosen off stay off. With a
/// chosen dress or bodysuit the pants she came with stay off (they would show under it).
/// `kept` = her own pieces from earlier scenes, by category.
pub fn after_scene(
    added: &[Piece],
    saved: &[Piece],
    choice: &Choice,
    kept: &[Option<Vec<Piece>>; CATEGORIES],
    category: impl Fn(&Piece) -> Option<usize>,
) -> After {
    let mut after = After { steps: Vec::new(), own: kept.clone(), wears: Default::default() };
    let mut d = Diff::default();
    for p in added.iter().chain(choice.cats.iter().filter(|c| c.managed).flat_map(|c| c.put.iter().chain(&c.before))) {
        add_new(&mut d.off, *p);
    }
    let dress = choice.managed(TOPS) && covers_crotch(&choice.cats[TOPS].want) && !alike(&choice.cats[TOPS].want, &choice.cats[TOPS].orig);
    let under_dress = |cat: Option<usize>| dress && cat == Some(BOTTOMS) && choice.cats[BOTTOMS].want.is_empty();
    for (cat, c) in choice.cats.iter().enumerate().filter(|(_, c)| c.managed) {
        let wears: &[Piece] = if under_dress(Some(cat)) {
            &[]
        } else if c.want.is_empty() && cat != TATTOOS {
            &c.before
        } else {
            &c.want
        };
        for p in wears {
            add_new(&mut d.on, *p);
        }
        after.own[cat] = (!alike(wears, &c.orig)).then(|| c.orig.clone());
        after.wears[cat] = Some(wears.to_vec());
    }
    for p in saved {
        let cat = category(p);
        if choice.ever_put(p) || choice.was_worn(p) || cat.is_some_and(|c| choice.managed(c)) {
            continue;
        }
        if under_dress(cat) {
            if kept[BOTTOMS].is_none() {
                add_new(after.own[BOTTOMS].get_or_insert_default(), *p);
            }
            after.wears[BOTTOMS] = Some(Vec::new());
        } else {
            add_new(&mut d.on, *p);
        }
    }
    // The dress of an earlier scene is gone: the pants it had replaced come back.
    let bottoms_bare = !d.on.iter().any(|p| category(p) == Some(BOTTOMS)) && choice.cats[BOTTOMS].want.is_empty();
    let tops_now = d.on.iter().filter(|p| category(p) == Some(TOPS)).copied().collect::<Vec<_>>();
    if choice.managed(TOPS) && !covers_crotch(&tops_now) && bottoms_bare {
        if let Some(own) = after.own[BOTTOMS].take() {
            for p in &own {
                add_new(&mut d.on, *p);
            }
            after.wears[BOTTOMS] = Some(own);
        }
    }
    after.steps = d.steps();
    after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_a_scene_she_wears_exactly_what_is_set() {
        let p = |item: u32, variant: u32, slot: u32| Piece { item, variant, slot };
        let (shirt, pants, hair) = (TOP_SLOTS[0], BOTTOM_SLOTS[0], 0x864B_03AE);
        let cat = |p: &Piece| clothes_category(p.slot);
        let worn = [p(1, 0, shirt), p(2, 0, pants), p(3, 0, hair)];
        // A new top; the pants are left as they are, the hair is none of the categories.
        let d = outside_diff(&worn, &[Some(vec![p(9, 0, shirt)]), None, None, None], true, cat);
        assert_eq!((d.off, d.on), (vec![worn[0]], vec![p(9, 0, shirt)]));
        // Nothing for the legs (a dress).
        let d = outside_diff(&worn, &[None, Some(vec![]), None, None], false, cat);
        assert_eq!((d.off, d.on.len()), (vec![worn[1]], 0));
        // The same item in another colour counts only right after a change.
        let red = [Some(vec![p(1, 77, shirt)]), None, None, None];
        assert!(outside_diff(&worn, &red, false, cat).is_empty());
        assert_eq!(outside_diff(&worn, &red, true, cat).steps().len(), 2);
    }

    const BRA: Piece = Piece { item: 0x11, variant: BASE_VARIANT, slot: 0xA997_270C };
    const SHIRT: Piece = Piece { item: 0x12, variant: BASE_VARIANT, slot: 0xB717_4333 };
    const SLIP: Piece = Piece { item: 0x21, variant: BASE_VARIANT, slot: 0x768B_C00A };
    const HEELS: Piece = Piece { item: 0x31, variant: 0x77, slot: 0xD7C6_BADD };
    const INK: Piece = Piece { item: 0x41, variant: BASE_VARIANT, slot: 0x999 };
    const HEAD: Piece = Piece { item: 0x51, variant: BASE_VARIANT, slot: 0x378A_D10C };
    const NIPPLES: Piece = Piece { item: 0x61, variant: BASE_VARIANT, slot: 0x560B_FB65 };
    const BLUE_BRA: Piece = Piece { item: 0x71, variant: 0x5, slot: 0xA997_270C };
    const BLUE_INK: Piece = Piece { item: 0x72, variant: BASE_VARIANT, slot: 0x998 };

    fn cat(p: &Piece) -> Option<usize> {
        if p.item == INK.item || p.item == BLUE_INK.item { Some(TATTOOS) } else { clothes_category(p.slot) }
    }

    fn full(p: &Piece) -> bool {
        clothes_category(p.slot).is_some()
    }

    /// Applies steps the way the game does: what comes off first (by item), then what goes on.
    fn wear(worn: &[Piece], steps: &[(u32, u32, bool)], all: &[Piece]) -> Vec<Piece> {
        let mut now = worn.to_vec();
        for s in steps.iter().filter(|s| !s.2) {
            now.retain(|p| p.item != s.0);
        }
        for s in steps.iter().filter(|s| s.2) {
            let p = all.iter().find(|p| p.item == s.0 && p.variant == s.1).copied().unwrap();
            assert!(!now.iter().any(|w| w.item == p.item), "put on twice: {p:x?}");
            now.push(p);
        }
        now
    }

    fn sorted(mut v: Vec<Piece>) -> Vec<Piece> {
        v.sort_by_key(|p| p.item);
        v
    }

    const ALL: [Piece; 9] = [BRA, SHIRT, SLIP, HEELS, INK, HEAD, NIPPLES, BLUE_BRA, BLUE_INK];

    #[test]
    fn slots_belong_to_one_category_and_are_the_strip_lists_own() {
        for s in TOP_SLOTS.iter().chain(BOTTOM_SLOTS).chain(SHOE_SLOTS) {
            let n = [TOP_SLOTS, BOTTOM_SLOTS, SHOE_SLOTS].iter().filter(|l| l.contains(s)).count();
            assert_eq!(n, 1, "{s:#x}");
            assert!(*s == 0x2393_DFC8 || crate::undress::full_strip_slot(*s), "{s:#x} is not in the strip list");
        }
        // Jewellery, piercings, hats, head and skin belong to none.
        for s in [0x284F_1925, 0x1B2A_E76C, 0x9925_C067, 0x378A_D10C, 0x560B_FB65] {
            assert_eq!(clothes_category(s), None);
        }
        assert!(covers_chest(&[BRA]) && !covers_chest(&[]));
        assert!(!covers_chest(&[Piece { slot: 0x3459_6CE1, ..BRA }]), "a net top shows the breasts");
        assert!(covers_crotch(&[SLIP]) && !covers_crotch(&[Piece { slot: 0xA0E3_AB7F, ..SLIP }]), "a skirt does not");
        assert!(covers_crotch(&[Piece { slot: 0x1FA3_2872, ..BRA }]), "a swimsuit does");
    }

    #[test]
    fn a_nude_woman_gets_the_blue_bra_and_everything_comes_back() {
        // Before the scene: shirt, bra, slip, heels, one tattoo. The scene stripped her.
        let before = vec![BRA, SHIRT, SLIP, HEELS, INK, HEAD];
        let saved = vec![BRA, SHIRT, SLIP, HEELS];
        let added = vec![NIPPLES];
        let nude = vec![INK, HEAD, NIPPLES];
        let mut c = Choice::new(1);
        c.manage(TOPS, originals(&nude, &saved, &added, TOPS, cat), None);
        assert_eq!(sorted(c.cats[TOPS].orig.clone()), vec![BRA, SHIRT]);
        c.cats[TOPS].want = vec![BLUE_BRA];
        c.cats[TOPS].put = vec![BLUE_BRA];
        assert_eq!(c.bare(), (Some(false), None));
        // The nipples would stick out of the bra: they come off.
        let scene = Scene { strips: &full, needs: &[], covered: &[NIPPLES], category: &cat };
        let d = diff(&nude, &c, &scene, true);
        assert_eq!((d.off.clone(), d.on.clone()), (vec![NIPPLES], vec![BLUE_BRA]));
        let now = wear(&nude, &d.steps(), &ALL);
        assert!(diff(&now, &c, &scene, false).is_empty(), "nothing left to do, and the level does not strip the bra");
        // As before: her own bra and shirt; then off: nipples are needed again.
        c.cats[TOPS].want = c.cats[TOPS].orig.clone();
        let d = diff(&now, &c, &scene, true);
        assert_eq!((d.off.clone(), sorted(d.on.clone())), (vec![BLUE_BRA], vec![BRA, SHIRT]));
        let now = wear(&now, &d.steps(), &ALL);
        c.cats[TOPS].want = vec![];
        assert_eq!(c.bare().0, Some(true));
        let off = Scene { strips: &full, needs: &[NIPPLES], covered: &[], category: &cat };
        let d = diff(&now, &c, &off, true);
        assert_eq!((sorted(d.off.clone()), d.on.clone()), (vec![BRA, SHIRT], vec![NIPPLES]));
        let now = wear(&now, &d.steps(), &ALL);
        // Tattoos too: hers off, the blue one on.
        c.manage(TATTOOS, originals(&now, &saved, &added, TATTOOS, cat), None);
        c.cats[TATTOOS].want = vec![BLUE_INK];
        c.cats[TATTOOS].put = vec![BLUE_INK];
        let d = diff(&now, &c, &off, true);
        assert_eq!((d.off.clone(), d.on.clone()), (vec![INK], vec![BLUE_INK]));
        let now = wear(&now, &d.steps(), &ALL);
        // The scene ends: exactly what she wore before.
        assert_eq!(sorted(wear(&now, &restore_steps(&added, &saved, &c, false), &ALL)), sorted(before.clone()));
        // Also when the last request never went through.
        assert_eq!(sorted(wear(&nude, &restore_steps(&added, &saved, &c, false), &ALL)), sorted(before.clone()));
        // The clothes key puts her clothes on and leaves the chosen tattoo.
        let dressed = sorted(wear(&now, &restore_steps(&added, &saved, &c, true), &ALL));
        assert_eq!(dressed, sorted(vec![BRA, SHIRT, SLIP, HEELS, HEAD, BLUE_INK]));
    }

    #[test]
    fn a_category_nobody_chose_stays_with_the_scene() {
        let worn = vec![SHIRT, SLIP, HEELS, INK, HEAD];
        let mut c = Choice::new(1);
        c.manage(SHOES, originals(&worn, &[], &[], SHOES, cat), None);
        c.cats[SHOES].want = vec![HEELS];
        let scene = Scene { strips: &full, needs: &[], covered: &[], category: &cat };
        let d = diff(&worn, &c, &scene, true);
        assert_eq!(sorted(d.off), vec![SHIRT, SLIP], "the level strips the rest, not the shoes and never the tattoo");
        let none = Scene { strips: &|_| false, needs: &[], covered: &[], category: &cat };
        assert!(diff(&worn, &c, &none, true).is_empty());
        assert_eq!(c.bare(), (None, None));
    }

    #[test]
    fn another_variant_of_the_same_item_is_changed_once() {
        let red = Piece { variant: 0x1, ..BLUE_BRA };
        let mut c = Choice::new(1);
        c.manage(TOPS, vec![red], None);
        c.cats[TOPS].want = vec![BLUE_BRA];
        c.cats[TOPS].put = vec![BLUE_BRA];
        let scene = Scene { strips: &full, needs: &[], covered: &[], category: &cat };
        let d = diff(&[red], &c, &scene, true);
        assert_eq!((d.off.clone(), d.on.clone()), (vec![red], vec![BLUE_BRA]));
        assert!(diff(&[red], &c, &scene, false).is_empty(), "later checks go by the item");
        let steps = restore_steps(&[], &[], &c, false);
        assert_eq!(wear(&[BLUE_BRA], &steps, &[red, BLUE_BRA]), vec![red]);
    }

    const NONE: [Option<Vec<Piece>>; CATEGORIES] = [const { None }; CATEGORIES];

    #[test]
    fn she_keeps_what_was_chosen_after_the_scene() {
        // She came in shirt, bra, slip, heels and a tattoo; the scene stripped her; chosen: the
        // blue bra, shoes off, the blue tattoo.
        let saved = vec![BRA, SHIRT, SLIP, HEELS];
        let added = vec![NIPPLES];
        let mut c = Choice::new(1);
        c.manage(TOPS, vec![BRA, SHIRT], None);
        c.cats[TOPS].want = vec![BLUE_BRA];
        c.manage(SHOES, vec![HEELS], None);
        c.manage(TATTOOS, vec![INK], None);
        c.cats[TATTOOS].want = vec![BLUE_INK];
        assert!(c.note_put(&BLUE_BRA) && c.note_put(&BLUE_INK) && !c.note_put(&NIPPLES));
        let now = vec![BLUE_BRA, BLUE_INK, HEAD];
        let after = after_scene(&added, &saved, &c, &NONE, cat);
        let goes = sorted(wear(&now, &after.steps, &ALL));
        assert_eq!(goes, sorted(vec![BLUE_BRA, SLIP, HEELS, BLUE_INK, HEAD]), "not barefoot, not half naked");
        assert_eq!(after.own, [Some(vec![BRA, SHIRT]), None, None, Some(vec![INK])]);
        assert_eq!(after.wears, [Some(vec![BLUE_BRA]), None, Some(vec![HEELS]), Some(vec![BLUE_INK])]);
        // The next scene: "Original" is still her own, "off" goes back to what she came with.
        let saved = vec![BLUE_BRA, SLIP, HEELS];
        let mut c = Choice::new(1);
        c.manage(TOPS, vec![BLUE_BRA], after.own[TOPS].clone());
        assert_eq!(after_scene(&[], &saved, &c, &after.own, cat).own, after.own);
        c.cats[TOPS].want = c.cats[TOPS].orig.clone();
        assert!(c.note_put(&BRA) && c.note_put(&SHIRT));
        let now = vec![BRA, SHIRT, BLUE_INK, HEAD];
        let again = after_scene(&[], &saved, &c, &after.own, cat);
        assert_eq!(sorted(wear(&now, &again.steps, &ALL)), sorted(vec![BRA, SHIRT, SLIP, HEELS, BLUE_INK, HEAD]));
        assert_eq!(again.own, [None, None, None, Some(vec![INK])], "her top is her own again");
        // Put back as she came (the outfit key): the kept bra, not both.
        let back = wear(&now, &restore_steps(&[], &saved, &c, false), &ALL);
        assert_eq!(sorted(back), sorted(vec![BLUE_BRA, SLIP, HEELS, BLUE_INK, HEAD]));
    }

    #[test]
    fn tattoos_off_stay_off_and_no_pants_under_a_chosen_dress() {
        let dress = Piece { item: 0x81, variant: BASE_VARIANT, slot: 0xE067_789F };
        let mut c = Choice::new(1);
        c.manage(TATTOOS, vec![INK], None);
        c.manage(TOPS, vec![BRA, SHIRT], None);
        c.cats[TOPS].want = vec![dress];
        c.note_put(&dress);
        let after = after_scene(&[], &[BRA, SHIRT, SLIP, HEELS], &c, &NONE, cat);
        let on: Vec<u32> = after.steps.iter().filter(|s| s.2).map(|s| s.0).collect();
        assert_eq!(on, vec![dress.item, HEELS.item]);
        assert_eq!(after.own, [Some(vec![BRA, SHIRT]), Some(vec![SLIP]), None, Some(vec![INK])]);
        assert_eq!(after.wears, [Some(vec![dress]), Some(vec![]), None, Some(vec![])]);
        // The next scene: her own top again, and the pants come back with it.
        let own = after.own;
        let mut n = Choice::new(1);
        n.manage(TOPS, vec![dress], own[TOPS].clone());
        n.cats[TOPS].want = vec![BRA, SHIRT];
        n.note_put(&BRA);
        n.note_put(&SHIRT);
        let next = after_scene(&[], &[dress, HEELS], &n, &own, cat);
        let on: Vec<u32> = next.steps.iter().filter(|s| s.2).map(|s| s.0).collect();
        assert_eq!(on, vec![BRA.item, SHIRT.item, HEELS.item, SLIP.item]);
        assert_eq!(next.own, [None, None, None, Some(vec![INK])]);
        assert_eq!(next.wears[BOTTOMS], Some(vec![SLIP]));
        // Chosen bottoms go with it.
        c.manage(BOTTOMS, vec![SLIP], None);
        c.cats[BOTTOMS].want = vec![SLIP];
        let after = after_scene(&[], &[SLIP, HEELS], &c, &NONE, cat);
        assert!(after.steps.contains(&(SLIP.item, SLIP.variant, true)) && after.own[BOTTOMS].is_none());
    }

    #[test]
    fn the_outfit_key_takes_the_choices_back() {
        let mut c = Choice::new(1);
        let worn = vec![BLUE_BRA, HEELS, BLUE_INK, HEAD];
        c.manage(TOPS, vec![BRA], None);
        c.cats[TOPS].want = vec![BLUE_BRA];
        c.cats[TOPS].put = vec![BLUE_BRA];
        c.manage(TATTOOS, vec![INK], None);
        c.cats[TATTOOS].want = vec![BLUE_INK];
        c.cats[TATTOOS].put = vec![BLUE_INK];
        let (without, chosen, missing) = drop_clothes(&mut c, &worn);
        assert_eq!(sorted(without), sorted(vec![BRA, HEELS, BLUE_INK, HEAD]));
        assert_eq!((chosen, missing), (vec![BLUE_BRA], vec![BRA]));
        assert!(!c.managed(TOPS) && c.managed(TATTOOS) && c.any_managed());
    }
}
