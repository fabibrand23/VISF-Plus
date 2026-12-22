//! The outfits of the women you book, kept for good (VISF+ 3.1.3): `intimacy-clothes-saved.txt`
//! next to the game. What was chosen for a woman with the clothes keys is written down under her
//! name (`clothes_cycle` does it a moment after a key press and at the scene's end) and goes on
//! her again when she appears the next time, also after the game was restarted.
//!
//! ```text
//! [Viper]
//! top = Leather Zip Bustier | 54B89827:44E21C90
//! tattoos = Off | none
//! ```
//! A category without a line is her own. Deleting a line or a whole woman gives her own back.

use crate::clothes_choice::CATEGORIES;
use crate::clothes_cycle::{Spec, parse_spec, without_comment};

pub const FILE_NAME: &str = "intimacy-clothes-saved.txt";
const KEYS: [&str; CATEGORIES] = ["top", "bottom", "shoes", "tattoos"];
/// Stands for "nothing in this category".
const NOTHING: &str = "none";

const HEAD: &str = "// VISF+ - saved outfits of your women (written by the mod, read when a woman appears).\r\n\
// What you chose for her in a scene with 5, 6, Y, Z she wears again next time, also after a restart.\r\n\
// Delete a line: that category is her own again. Delete the whole block: her normal look again.\r\n\
// [Lucia] also applies to Lucia when you play her (Mod Settings: Keep Lucia's Clothes and Tattoos).\r\n\
// Format: category = name in the HUD | pieces     (none = nothing)\r\n";

/// What she wears in one category instead of her own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// As the HUD names it.
    pub name: String,
    /// Empty: nothing.
    pub specs: Vec<Spec>,
}

pub type Set = [Option<Saved>; CATEGORIES];

/// Every woman with a saved outfit, in the file's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book(pub Vec<(String, Set)>);

impl Book {
    pub fn get(&self, woman: &str) -> Option<&Set> {
        self.0.iter().find(|(n, _)| n.eq_ignore_ascii_case(woman)).map(|(_, s)| s)
    }

    /// Puts down her outfit; an empty one takes her out of the file.
    pub fn put(&mut self, woman: &str, set: Set) {
        let i = self.0.iter().position(|(n, _)| n.eq_ignore_ascii_case(woman));
        match (i, set.iter().any(Option::is_some)) {
            (Some(i), true) => self.0[i].1 = set,
            (Some(i), false) => {
                self.0.remove(i);
            }
            (None, true) => self.0.push((woman.to_owned(), set)),
            (None, false) => {}
        }
    }
}

/// Pure: the file's outfits. Lines that cannot be read are left out.
pub fn parse(text: &str) -> Book {
    let mut book = Book::default();
    let mut woman: Option<(String, Set)> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = without_comment(line);
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if let Some((n, s)) = woman.take() {
                book.put(&n, s);
            }
            woman = (!name.trim().is_empty()).then(|| (name.trim().to_owned(), Set::default()));
            continue;
        }
        let (Some((_, set)), Some((key, rest))) = (woman.as_mut(), line.split_once('=')) else { continue };
        let Some(cat) = KEYS.iter().position(|k| k.eq_ignore_ascii_case(key.trim())) else { continue };
        let (name, pieces) = rest.rsplit_once('|').unwrap_or(("Custom", rest));
        let specs: Option<Vec<Spec>> =
            if pieces.trim().eq_ignore_ascii_case(NOTHING) { Some(Vec::new()) } else { pieces.split('+').map(parse_spec).collect() };
        if let Some(specs) = specs {
            set[cat] = Some(Saved { name: name.trim().to_owned(), specs });
        }
    }
    if let Some((n, s)) = woman {
        book.put(&n, s);
    }
    book
}

fn spec_text(s: &Spec) -> String {
    match s {
        Spec::Girl(name) => format!("girl:{name}"),
        Spec::Item { item, variant, model: 0 } => format!("{item:08X}:{variant:08X}"),
        Spec::Item { item, variant, model } => format!("{item:08X}:{variant:08X}@{model:016X}"),
    }
}

/// Pure: a name without the signs that mean something in the file.
pub fn plain_name(name: &str) -> String {
    name.replace(['#', '/', '|'], " ").trim().to_owned()
}

/// Pure: the file's text.
pub fn format(book: &Book) -> String {
    let mut text = String::from(HEAD);
    for (woman, set) in &book.0 {
        text.push_str(&format!("\r\n[{woman}]\r\n"));
        for (key, saved) in KEYS.iter().zip(set) {
            let Some(s) = saved else { continue };
            let pieces = if s.specs.is_empty() { NOTHING.to_owned() } else { s.specs.iter().map(spec_text).collect::<Vec<_>>().join(" + ") };
            text.push_str(&format!("{key} = {} | {pieces}\r\n", plain_name(&s.name)));
        }
    }
    text
}

/// What a scene made of a category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Nothing was decided: what was saved before counts.
    Untouched,
    /// Her own pieces again.
    Own,
    Wears(Saved),
}

/// Pure: her saved outfit after a scene: `base` (as it was when the scene began) with what the
/// scene made of it.
pub fn merged(base: &Set, fates: [Fate; CATEGORIES]) -> Set {
    let mut set = base.clone();
    for (slot, fate) in set.iter_mut().zip(fates) {
        match fate {
            Fate::Untouched => {}
            Fate::Own => *slot = None,
            Fate::Wears(s) => *slot = Some(s),
        }
    }
    set
}

/// When the file was written last (`None`: there is none).
pub fn stamp() -> Option<std::time::SystemTime> {
    let path = crate::clothes_cycle::file_beside(FILE_NAME)?;
    std::fs::metadata(path).ok()?.modified().ok()
}

pub fn load() -> Book {
    crate::clothes_cycle::file_beside(FILE_NAME)
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

/// Pure: a piece with this name leaves every saved outfit (VISF+ 3.5.0). Returns the women.
fn forget_in(book: &mut Book, cat: usize, name: &str) -> Vec<String> {
    let plain = plain_name(name);
    let mut women = Vec::new();
    for (woman, set) in &mut book.0 {
        if set[cat].as_ref().is_some_and(|s| !s.specs.is_empty() && plain_name(&s.name) == plain) {
            set[cat] = None;
            women.push(woman.clone());
        }
    }
    book.0.retain(|(_, set)| set.iter().any(Option::is_some));
    women
}

pub fn forget(cat: usize, name: &str) -> Vec<String> {
    let mut book = load();
    let women = forget_in(&mut book, cat, name);
    if !women.is_empty() {
        store(&book);
    }
    women
}

pub fn store(book: &Book) {
    let Some(path) = crate::clothes_cycle::file_beside(FILE_NAME) else { return };
    if let Err(e) = crate::keybinds::write_ini_atomic(&path, &format(book)) {
        tracing::warn!("intimacy[clothes]: could not write {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(item: u32, model: u64) -> Spec {
        Spec::Item { item, variant: 0x44E2_1C90, model }
    }

    fn saved(name: &str, specs: Vec<Spec>) -> Option<Saved> {
        Some(Saved { name: name.into(), specs })
    }

    #[test]
    fn outfits_are_read_back_as_they_were_written() {
        let mut book = Book::default();
        let viper: Set = [
            saved("Leather Zip Bustier", vec![item(0x54B8_9827, 0)]),
            saved("Off", vec![]),
            None,
            saved("Blue Stripper", vec![item(1, 0xABC), item(2, 0)]),
        ];
        book.put("Viper", viper.clone());
        book.put("Vicki's Mother", [None, None, saved("Heels", vec![item(3, 0)]), None]);
        let text = format(&book);
        assert!(text.contains("[Viper]\r\ntop = Leather Zip Bustier | 54B89827:44E21C90\r\nbottom = Off | none\r\n"), "{text}");
        assert_eq!(parse(&text), book);
        assert_eq!(parse(&format!("\u{feff}{text}")).get("viper"), Some(&viper));
        // Back to her own in everything: she leaves the file.
        book.put("VIPER", Set::default());
        assert_eq!((book.get("Viper"), book.0.len()), (None, 1));
        assert_eq!(parse(""), Book::default());
    }

    #[test]
    fn a_deleted_piece_leaves_every_outfit() {
        let mut book = Book::default();
        book.put("A", [saved("Red / Top", vec![item(1, 0)]), saved("X", vec![item(2, 0)]), None, None]);
        book.put("B", [saved("Red   Top", vec![item(1, 0)]), None, None, None]);
        book.put("C", [saved("Blue", vec![item(3, 0)]), saved("Red / Top", vec![item(1, 0)]), None, None]);
        assert_eq!(forget_in(&mut book, 0, "Red / Top"), ["A", "B"]);
        assert_eq!((book.0.len(), &book.get("A").unwrap()[0], book.get("B")), (2, &None, None));
        assert!(book.get("C").unwrap()[0].is_some() && book.get("C").unwrap()[1].is_some());
        assert!(forget_in(&mut book, 0, "Red / Top").is_empty());
    }

    #[test]
    fn a_file_edited_by_hand_still_works() {
        let book = parse(
            "top = X | 11\n[Kat Pregnant] # her\n shoes = 22 // no name\nhat = Y | 33\ntop = bad | xyz\ntattoos = None | NONE\n[]\ntop = Z | 44\n",
        );
        assert_eq!(book.0.len(), 1);
        let set = book.get("Kat Pregnant").unwrap();
        assert_eq!(set[2], saved("Custom", vec![Spec::Item { item: 0x22, variant: 0, model: 0 }]));
        assert_eq!((&set[0], &set[1], &set[3]), (&None, &None, &saved("None", vec![])));
    }

    #[test]
    fn a_scene_changes_only_what_it_decided() {
        let base: Set = [saved("A", vec![item(1, 0)]), saved("B", vec![item(2, 0)]), None, saved("T", vec![item(4, 0)])];
        let new = Saved { name: "C".into(), specs: vec![item(3, 0)] };
        let set = merged(&base, [Fate::Untouched, Fate::Own, Fate::Wears(new.clone()), Fate::Untouched]);
        assert_eq!(set, [base[0].clone(), None, Some(new), base[3].clone()]);
    }
}
