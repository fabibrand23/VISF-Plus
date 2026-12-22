//! The order in which the clothes keys show the entries of `intimacy-clothes.txt` (VISF+ 3.5.0): by
//! chance, and none twice in a session before every entry of its category was there once. A double
//! press goes back through the last ones, then to her own, then to "off".
//!
//! And the key that takes the piece she wears right now out of the list for good.

use std::path::Path;
use std::sync::Mutex;

use crate::clothes_choice::CATEGORIES;
use crate::clothes_cycle::{Entry, FILE_NAME, Line, Step, Turn, file_beside, next_step, read_line};
use crate::clothes_saved;

/// So many pieces a double press can go back.
const BACK_MAX: usize = 5;

/// The pieces she had before, the last one at the end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Round(Vec<Entry>);

impl Round {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Pure: the step a press goes to. `all`: the steps there are; `now`: the last one chosen;
    /// `resume`: what she is at was taken off her by the scene, not by the keys, so one press puts
    /// that back on first. `draw` gives the next entry by chance (not the one she is at).
    pub fn go(
        &mut self,
        turn: Turn,
        now: Option<Step>,
        resume: bool,
        bare: bool,
        all: &[Step],
        list: &[Entry],
        draw: impl FnOnce(Option<usize>) -> Option<usize>,
    ) -> Option<Step> {
        let at = match now {
            Some(Step::Custom(n)) if n < list.len() => Some(n),
            _ => None,
        };
        let (own, off) = (all.contains(&Step::Before), all.contains(&Step::Off));
        match turn {
            Turn::Next => {
                if let Some(s) = now.filter(|s| resume && bare && *s != Step::Off && all.contains(s)) {
                    return Some(s);
                }
                let Some(n) = draw(at) else { return next_step(all, now, bare) };
                if let Some(e) = at.and_then(|a| list.get(a)) {
                    self.0.push(e.clone());
                    if self.0.len() > BACK_MAX {
                        self.0.remove(0);
                    }
                }
                Some(Step::Custom(n))
            }
            Turn::Back => {
                while let Some(e) = self.0.pop() {
                    // (An entry that left the file meanwhile is skipped.)
                    if let Some(n) = list.iter().position(|x| *x == e).filter(|n| Some(*n) != at) {
                        return Some(Step::Custom(n));
                    }
                }
                match now {
                    Some(Step::Before) => Some(if off { Step::Off } else { Step::Before }),
                    Some(Step::Off) | None if own && (bare || now.is_some()) => Some(Step::Before),
                    Some(Step::Custom(_)) if own => Some(Step::Before),
                    Some(Step::Off) => None,
                    _ => (off && !bare || at.is_some() && off).then_some(Step::Off),
                }
            }
        }
    }
}

/// What was shown in this session, and what comes next (chosen early, so that its files load).
struct Deck {
    shown: Vec<(usize, Entry)>,
    next: [Option<Entry>; CATEGORIES],
    rng: u64,
}

impl Deck {
    const fn new() -> Self {
        Self { shown: Vec::new(), next: [const { None }; CATEGORIES], rng: 0 }
    }

    /// One of the entries that were not there yet (all of them again once every one was), never
    /// the one she is at. `None`: there is no other entry.
    fn choose(&mut self, cat: usize, list: &[Entry], at: Option<usize>) -> Option<usize> {
        let fresh = |d: &Self| -> Vec<usize> {
            (0..list.len()).filter(|n| Some(*n) != at && !d.shown.iter().any(|(c, e)| *c == cat && *e == list[*n])).collect()
        };
        let mut open = fresh(self);
        if open.is_empty() {
            self.shown.retain(|(c, _)| *c != cat);
            open = fresh(self);
        }
        if let Some(n) = self.next[cat].as_ref().and_then(|e| open.iter().copied().find(|n| list[*n] == *e)) {
            return Some(n);
        }
        self.rng = self.rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (!open.is_empty()).then(|| open[(self.rng >> 33) as usize % open.len()])
    }

    fn draw(&mut self, cat: usize, list: &[Entry], at: Option<usize>) -> Option<usize> {
        // (What she is at counts as shown: it came from a scene before, or was saved.)
        if let Some(e) = at.and_then(|a| list.get(a)) {
            self.note(cat, e);
        }
        let n = self.choose(cat, list, at)?;
        self.note(cat, &list[n]);
        self.next[cat] = None;
        Some(n)
    }

    fn note(&mut self, cat: usize, e: &Entry) {
        if !self.shown.iter().any(|(c, x)| *c == cat && x == e) {
            self.shown.push((cat, e.clone()));
        }
    }

    /// What the next press will bring.
    fn ahead(&mut self, cat: usize, list: &[Entry], at: Option<usize>) -> Option<usize> {
        let n = self.choose(cat, list, at)?;
        self.next[cat] = Some(list[n].clone());
        Some(n)
    }
}

static DECK: Mutex<Deck> = Mutex::new(Deck::new());

fn with_deck<T>(f: impl FnOnce(&mut Deck) -> T) -> Option<T> {
    let mut d = DECK.lock().ok()?;
    if d.rng == 0 {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
        d.rng = t | 1;
    }
    Some(f(&mut d))
}

/// The next entry of category `cat`, by chance.
pub fn draw(cat: usize, list: &[Entry], at: Option<usize>) -> Option<usize> {
    with_deck(|d| d.draw(cat, list, at)).flatten()
}

/// The entry the next press will bring, to load it early.
pub fn ahead(cat: usize, list: &[Entry], at: Option<usize>) -> Option<usize> {
    with_deck(|d| d.ahead(cat, list, at)).flatten()
}

// ---------------------------------------------------------------------------------------------
// Taking an entry out of the file

/// Deleted lines go here, in the same format: copied back, they are in the list again.
const DELETED_NAME: &str = "intimacy-clothes-deleted.txt";
const DELETED_HEAD: &str = "// VISF+ - entries removed from intimacy-clothes.txt with the delete key (the mod does not read this file).\r\n\
// To get one back: copy its line into intimacy-clothes.txt under the same heading.\r\n";
/// A second press within this time deletes.
pub const CONFIRM_MS: u64 = 4_000;

static ASKED: Mutex<Option<(usize, Entry, u64)>> = Mutex::new(None);

/// The first press of the delete key asks, the second one (for the same entry) counts.
pub fn confirmed(cat: usize, entry: &Entry, now_ms: u64) -> bool {
    let Ok(mut asked) = ASKED.lock() else { return false };
    let yes = asked.as_ref().is_some_and(|(c, e, t)| *c == cat && e == entry && now_ms.saturating_sub(*t) <= CONFIRM_MS);
    *asked = (!yes).then(|| (cat, entry.clone(), now_ms));
    yes
}

/// Pure: the file without every line of category `cat` that is this entry, and those lines. All
/// other bytes stay as they are (line ends, comments, an old text encoding). `None`: it has none.
pub fn without_entry(file: &[u8], cat: usize, entry: &Entry) -> Option<(Vec<u8>, Vec<Vec<u8>>)> {
    let (mut kept, mut gone) = (Vec::with_capacity(file.len()), Vec::new());
    let mut section = None;
    for raw in file.split_inclusive(|b| *b == b'\n') {
        let text = String::from_utf8_lossy(raw);
        match read_line(text.trim_start_matches('\u{feff}'), section) {
            Line::Section(s) => section = s,
            Line::Entry(e) if section == Some(cat) && e == *entry => {
                gone.push(raw.to_vec());
                continue;
            }
            _ => {}
        }
        kept.extend_from_slice(raw);
    }
    (!gone.is_empty()).then_some((kept, gone))
}

fn write_safely(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Takes the entry out of `intimacy-clothes.txt` and out of every saved outfit. The line is kept
/// in `intimacy-clothes-deleted.txt`; if that cannot be written, nothing is deleted.
pub fn delete(cat: usize, section: &str, entry: &Entry) -> Result<(), String> {
    let (Some(path), Some(bin)) = (file_beside(FILE_NAME), file_beside(DELETED_NAME)) else { return Err("no folder".to_owned()) };
    let file = std::fs::read(&path).map_err(|e| format!("{FILE_NAME}: {e}"))?;
    let (kept, gone) = without_entry(&file, cat, entry).ok_or_else(|| format!("not found in {FILE_NAME}"))?;
    let mut log = std::fs::read(&bin).unwrap_or_else(|_| DELETED_HEAD.as_bytes().to_vec());
    log.extend_from_slice(format!("\r\n[{section}]\r\n").as_bytes());
    for line in &gone {
        log.extend_from_slice(line.trim_ascii_end());
        log.extend_from_slice(b"\r\n");
    }
    write_safely(&bin, &log).map_err(|e| format!("{DELETED_NAME}: {e}"))?;
    write_safely(&path, &kept).map_err(|e| format!("{FILE_NAME}: {e}"))?;
    let women = clothes_saved::forget(cat, &entry.name);
    tracing::info!("intimacy[clothes]: '{}' deleted from {FILE_NAME} ({} line(s)); left the saved outfit of: {women:?}", entry.name, gone.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clothes_choice::{BOTTOMS, SHOES, TOPS};
    use crate::clothes_cycle::{parse, steps};
    use Step::*;

    fn list(n: usize) -> Vec<Entry> {
        let text: String = (0..n).map(|i| format!("P{i} = {:X}\n", i + 1)).collect();
        parse(&format!("[Tops]\n{text}")).cats[TOPS].clone()
    }

    #[test]
    fn every_entry_comes_once_before_one_comes_again() {
        let l = list(50);
        let mut d = Deck { rng: 12345, ..Deck::new() };
        let mut at = None;
        for round in 0..4 {
            let mut seen = Vec::new();
            // (The last piece of a round counts as shown in the next one.)
            for _ in 0..if round == 0 { 50 } else { 49 } {
                // (As the keys do it: what comes next is chosen, and loaded, one press early.)
                let next = d.ahead(TOPS, &l, at);
                let n = d.draw(TOPS, &l, at).unwrap();
                assert_eq!(next, Some(n), "what was loaded early is what comes");
                assert_ne!(Some(n), at);
                assert!(!seen.contains(&n), "round {round}: {n} twice");
                seen.push(n);
                at = Some(n);
            }
            assert_ne!(seen, (0..50).collect::<Vec<_>>(), "by chance, not in order");
            if round == 0 {
                seen.sort_unstable();
                assert_eq!(seen, (0..50).collect::<Vec<_>>());
            }
        }
        // Each category on its own; a saved piece she wears already counts as shown.
        let mut d = Deck { rng: 7, ..Deck::new() };
        let first: Vec<usize> = (0..2).map(|_| d.draw(BOTTOMS, &l[..3], Some(1)).unwrap()).collect();
        assert!(!first.contains(&1) && first[0] != first[1]);
        assert!(d.draw(SHOES, &l[..1], None) == Some(0) && d.draw(SHOES, &l[..1], Some(0)).is_none());
        assert_eq!(d.draw(SHOES, &[], None), None);
    }

    #[test]
    fn a_deleted_entry_is_never_drawn_even_if_it_was_loaded_early() {
        let mut l = list(3);
        let mut d = Deck { rng: 99, ..Deck::new() };
        let n = d.ahead(TOPS, &l, None).unwrap();
        let gone = l.remove(n);
        for _ in 0..10 {
            let m = d.draw(TOPS, &l, None).unwrap();
            assert_ne!(l[m], gone);
        }
    }

    #[test]
    fn a_press_brings_a_new_piece_and_a_double_press_the_one_before() {
        let (l, all) = (list(9), steps(true, 9));
        let mut r = Round::new();
        let mut go = |turn, now, resume, bare, n: Option<usize>| r.go(turn, now, resume, bare, &all, &l, |_| n);
        assert_eq!(go(Turn::Next, None, false, true, Some(4)), Some(Custom(4)));
        assert_eq!(go(Turn::Next, Some(Custom(4)), false, false, Some(7)), Some(Custom(7)));
        assert_eq!(go(Turn::Next, Some(Custom(7)), false, false, Some(2)), Some(Custom(2)));
        assert_eq!(go(Turn::Back, Some(Custom(2)), false, false, None), Some(Custom(7)));
        assert_eq!(go(Turn::Back, Some(Custom(7)), false, false, None), Some(Custom(4)));
        assert_eq!(go(Turn::Back, Some(Custom(4)), false, false, None), Some(Before));
        assert_eq!(go(Turn::Back, Some(Before), false, false, None), Some(Off));
        assert_eq!(go(Turn::Back, Some(Off), false, true, None), Some(Before));
        // The scene undressed her: one press puts the same piece on again first.
        assert_eq!(go(Turn::Next, Some(Custom(3)), true, true, Some(5)), Some(Custom(3)));
        // Nothing chosen yet.
        assert_eq!(go(Turn::Back, None, false, true, None), Some(Before));
        assert_eq!(go(Turn::Back, None, false, false, None), Some(Off));
        // She has nothing of her own there (no tattoos).
        let all = steps(false, 9);
        let mut r = Round::new();
        assert_eq!(r.go(Turn::Back, Some(Custom(1)), false, false, &all, &l, |_| None), Some(Off));
        assert_eq!(r.go(Turn::Back, Some(Off), false, true, &all, &l, |_| None), None);
        // Top and pants outside a scene cannot be off; an empty list changes between the two.
        assert_eq!(r.go(Turn::Back, Some(Before), false, false, &[Before, Custom(0)], &l, |_| None), Some(Before));
        assert_eq!(r.go(Turn::Next, Some(Off), false, true, &steps(true, 0), &[], |_| None), Some(Before));
    }

    #[test]
    fn going_back_ends_after_five_pieces() {
        let (l, all) = (list(20), steps(true, 20));
        let mut r = Round::new();
        for n in 1..12 {
            r.go(Turn::Next, Some(Custom(n - 1)), false, false, &all, &l, |_| Some(n));
        }
        let mut now = Some(Custom(11));
        let mut presses = 0;
        while now != Some(Before) {
            now = r.go(Turn::Back, now, false, false, &all, &l, |_| None);
            presses += 1;
        }
        assert_eq!(presses, BACK_MAX + 1);
    }

    #[test]
    fn deleting_takes_exactly_that_line() {
        let file = "\u{feff}// head\r\n[Tops]\r\nRed = 1A // comment\r\nBlue = 2B\r\n  Red=1A\r\n[Bottoms]\r\nRed = 1A\r\nbroken = zz\r\n";
        let red = parse(file).cats[TOPS][0].clone();
        let (kept, gone) = without_entry(file.as_bytes(), TOPS, &red).unwrap();
        assert_eq!(String::from_utf8(kept).unwrap(), "\u{feff}// head\r\n[Tops]\r\nBlue = 2B\r\n[Bottoms]\r\nRed = 1A\r\nbroken = zz\r\n");
        assert_eq!(gone, vec![b"Red = 1A // comment\r\n".to_vec(), b"  Red=1A\r\n".to_vec()]);
        assert!(without_entry(file.as_bytes(), SHOES, &red).is_none());
        // A file in the old Windows encoding keeps its bytes; the last line may have no line end.
        let old = b"[Tops]\n// gr\xfcn\nRed = 1A".to_vec();
        assert_eq!(without_entry(&old, TOPS, &red).unwrap().0, b"[Tops]\n// gr\xfcn\n".to_vec());
    }

    #[test]
    fn it_asks_before_it_deletes() {
        let l = list(2);
        assert!(!confirmed(TOPS, &l[0], 1_000));
        assert!(!confirmed(TOPS, &l[1], 1_500), "another piece: asked anew");
        assert!(confirmed(TOPS, &l[1], 2_000));
        assert!(!confirmed(TOPS, &l[1], 2_100), "each deletion asks");
        assert!(!confirmed(TOPS, &l[1], 2_101 + CONFIRM_MS), "too late");
    }
}
