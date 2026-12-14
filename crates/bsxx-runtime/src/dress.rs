//! The dress state: which costume pictures the game has shown, and which
//! dress stage (0 to 6, a number that selects a costume picture variant) the
//! player asked for.
//!
//! Every character has a table of costumes with one element per costume
//! number (0 is the "all costumes" entry). An element has three bytes:
//!
//! | byte | meaning | saved in |
//! |---|---|---|
//! | 0 | the costume was shown once (`seen`) | `common.dat` |
//! | 1 | base-body costume marker, set by the config | not saved |
//! | 2 | the stage chosen for this playthrough | every slot |
//!
//! The slot also holds a global stage (0 = off, 1 to 7 = stage 0 to 6 for
//! everybody) and two view values that the dress screen edits. All of them
//! except the seen bytes are cleared on a new game.

use crate::bustup::name_parts;
use bsxx_format::cfg::Config;

/// One element of a costume table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Costume {
    /// Byte 0: shown once (the file may hold other values; they are kept).
    pub seen: u8,
    /// Byte 1: base-body costume marker (from the config).
    pub base_costume: u8,
    /// Byte 2: the chosen stage. In element 0: 0 = off, k = stage k-1 for
    /// every costume of the character.
    pub stage: u8,
}

/// The costume tables, the global stage and the view values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DressState {
    /// The global dress stage: 0 off, 1..=7 = stage 0..=6 for everybody.
    pub global: u32,
    /// The view position (the bits of the original's float, 0 to 1) and the
    /// view preset (0 face, 1 bust, 2 hip, 3 free). Kept as saved.
    pub view: [u32; 2],
    tables: Vec<Vec<Costume>>,
    /// Set by the dress screen when the pictures of the characters have to
    /// be built again; the session takes it.
    reload: bool,
    /// Names of the character pictures on the layers when a screen opens
    /// (the dress screen opens on the costume one of them wears).
    pub live: Vec<String>,
    /// Set by the dress screen while the pictures of the characters are
    /// not drawn behind it.
    pub hide_bustups: bool,
}

/// `chN` keys of `[bustup setting]` read for a character.
fn wears(sec: &bsxx_format::cfg::Section, key: &str) -> Vec<usize> {
    sec.int_list(key)
        .into_iter()
        .flatten()
        .filter(|&v| v >= 0)
        .map(|v| v as usize)
        .collect()
}

impl DressState {
    /// The tables of a game: one per `chN max wear no` key, `n + 1`
    /// elements each; the costumes of `chN displayed wear` and element 0
    /// start as seen, those of the base-costume list (a per-character key of `[bustup setting]`) get the
    /// marker, element 0 always.
    pub fn from_cfg(cfg: Option<&Config>) -> DressState {
        let mut st = DressState::default();
        let Some(sec) = cfg.and_then(|c| c.section("bustup setting")) else {
            return st;
        };
        for n in 1.. {
            let Some(max) = sec.int(&format!("ch{n} max wear no")) else {
                break;
            };
            let mut t = vec![Costume::default(); max.clamp(0, 99) as usize + 1];
            t[0].seen = 1;
            t[0].base_costume = 1;
            for w in wears(sec, &format!("ch{n} displayed wear")) {
                if let Some(c) = t.get_mut(w) {
                    c.seen = 1;
                }
            }
            for w in wears(sec, &format!("ch{n} nude")) {
                if let Some(c) = t.get_mut(w) {
                    c.base_costume = 1;
                }
            }
            st.tables.push(t);
        }
        st
    }

    /// Whether the game has costume tables at all.
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// Number of characters with a table.
    pub fn characters(&self) -> usize {
        self.tables.len()
    }

    /// Number of costume numbers (element 0 included) of a character.
    pub fn costumes(&self, ch: usize) -> usize {
        self.tables.get(ch).map_or(0, Vec::len)
    }

    pub fn costume(&self, ch: usize, wear: usize) -> Option<&Costume> {
        self.tables.get(ch)?.get(wear)
    }

    fn costume_mut(&mut self, ch: usize, wear: usize) -> Option<&mut Costume> {
        self.tables.get_mut(ch)?.get_mut(wear)
    }

    /// The costume was shown once.
    pub fn is_seen(&self, ch: usize, wear: usize) -> bool {
        self.costume(ch, wear).is_some_and(|c| c.seen != 0)
    }

    pub fn mark_seen(&mut self, ch: usize, wear: usize) {
        if let Some(c) = self.costume_mut(ch, wear) {
            c.seen = 1;
        }
    }

    /// The stage byte of a costume (0 when there is none).
    pub fn stage(&self, ch: usize, wear: usize) -> u8 {
        self.costume(ch, wear).map_or(0, |c| c.stage)
    }

    pub fn set_stage(&mut self, ch: usize, wear: usize, v: u8) {
        if let Some(c) = self.costume_mut(ch, wear) {
            c.stage = v;
        }
    }

    /// The stage a character picture of `ch` and `wear` starts at. Order:
    /// the global stage, a base-body costume (0), the all-costumes stage of
    /// the character, the stage of the costume. A character or costume
    /// outside the tables gives 0.
    pub fn stage_for(&self, ch: usize, wear: usize) -> u32 {
        let Some(c) = self.costume(ch, wear) else {
            return 0;
        };
        if self.global >= 1 {
            self.global - 1
        } else if c.base_costume != 0 {
            0
        } else if let Some(all) = self.costume(ch, 0).filter(|a| a.stage != 0) {
            all.stage as u32 - 1
        } else {
            c.stage as u32
        }
    }

    /// What the body search of a character picture named `name` starts at,
    /// and the costume is marked as seen. `None` when the game has no
    /// tables (the name's own stage digit is used) or the name is no
    /// character picture.
    pub fn start_stage(&mut self, name: &str) -> Option<u32> {
        if self.tables.is_empty() {
            return None;
        }
        let (ch, wear) = name_parts(name)?;
        self.mark_seen(ch, wear);
        Some(self.stage_for(ch, wear))
    }

    /// A new game: the stages, the global stage and the view go back to 0.
    /// The seen bytes stay.
    pub fn new_game(&mut self) {
        self.global = 0;
        self.view = [0; 2];
        for c in self.tables.iter_mut().flatten() {
            c.stage = 0;
        }
    }

    /// Asks for the pictures of the characters to be built again.
    pub fn request_reload(&mut self) {
        self.reload = true;
    }

    pub(crate) fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload)
    }

    /// Costumes seen in percent of all (the `strip` kind of `達成率`): the
    /// float product truncated, 100 when there are none (Guess for the
    /// rounding).
    pub fn seen_percent(&self) -> u32 {
        let total: usize = self.tables.iter().map(Vec::len).sum();
        if total == 0 {
            return 100;
        }
        let seen = self.tables.iter().flatten().filter(|c| c.seen != 0).count();
        (seen as f32 * 100.0 / total as f32) as u32
    }

    /// The seen bytes per character, as `common.dat` holds them.
    pub fn seen_bytes(&self) -> Vec<Vec<u8>> {
        self.tables
            .iter()
            .map(|t| t.iter().map(|c| c.seen).collect())
            .collect()
    }

    /// The stage bytes per character, as a slot holds them.
    pub fn stage_bytes(&self) -> Vec<Vec<u8>> {
        self.tables
            .iter()
            .map(|t| t.iter().map(|c| c.stage).collect())
            .collect()
    }

    /// Takes the seen bytes of a file. Entries outside the tables are
    /// ignored; with `merge` a byte already set stays set.
    pub fn apply_seen(&mut self, file: &[Vec<u8>], merge: bool) {
        self.apply(file, |c, b| {
            c.seen = if merge { c.seen.max(b) } else { b };
        });
    }

    /// Takes the stage bytes of a slot file.
    pub fn apply_stage(&mut self, file: &[Vec<u8>]) {
        self.apply(file, |c, b| c.stage = b);
    }

    fn apply(&mut self, file: &[Vec<u8>], set: impl Fn(&mut Costume, u8)) {
        for (t, row) in self.tables.iter_mut().zip(file) {
            for (c, &b) in t.iter_mut().zip(row) {
                set(c, b);
            }
        }
    }

    /// Writes the live bytes into the tables of a file (`pick` selects the
    /// byte). Elements the file does not have are not added; an empty list
    /// is replaced by the whole table.
    pub fn store(&self, file: &mut Vec<Vec<u8>>, pick: impl Fn(&Costume) -> u8) {
        if file.is_empty() {
            *file = self
                .tables
                .iter()
                .map(|t| t.iter().map(&pick).collect())
                .collect();
            return;
        }
        for (row, t) in file.iter_mut().zip(&self.tables) {
            for (b, c) in row.iter_mut().zip(t) {
                *b = pick(c);
            }
        }
    }

    /// The counters of a slot: view position, view preset, global stage.
    pub fn counters(&self) -> [u32; 3] {
        [self.view[0], self.view[1], self.global]
    }

    pub fn set_counters(&mut self, c: [u32; 3]) {
        self.view = [c[0], c[1]];
        self.global = c[2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::parse(
            b"[bustup setting]\nch1 max wear no = 3\nch1 displayed wear = 1, 3\nch1 nude = 3\n\
              ch2 max wear no = 2\nch2 displayed wear = 1\nch2 nude = 0\n",
        )
        .unwrap()
    }

    #[test]
    fn tables_come_from_the_config() {
        let s = DressState::from_cfg(Some(&cfg()));
        assert_eq!((s.characters(), s.costumes(0), s.costumes(1)), (2, 4, 3));
        assert_eq!(s.seen_bytes(), [vec![1, 1, 0, 1], vec![1, 1, 0]]);
        assert_eq!(s.costume(0, 3).unwrap().base_costume, 1);
        assert_eq!(s.costume(0, 0).unwrap().base_costume, 1);
        assert_eq!(s.costume(0, 1).unwrap().base_costume, 0);
        assert!(DressState::from_cfg(None).is_empty());
    }

    #[test]
    fn stage_precedence() {
        let mut s = DressState::from_cfg(Some(&cfg()));
        s.set_stage(0, 2, 4);
        assert_eq!(s.stage_for(0, 2), 4);
        // The all-costumes stage of the character beats the costume's.
        s.set_stage(0, 0, 3);
        assert_eq!(s.stage_for(0, 2), 2);
        assert_eq!(s.stage_for(1, 1), 0);
        // A base-body costume starts at 0 against that.
        assert_eq!(s.stage_for(0, 3), 0);
        // The global stage beats everything, a base-body costume too.
        s.global = 6;
        assert_eq!(s.stage_for(0, 2), 5);
        assert_eq!(s.stage_for(0, 3), 5);
        // Outside the tables: 0.
        assert_eq!(s.stage_for(7, 1), 0);
        assert_eq!(s.stage_for(0, 9), 0);
    }

    #[test]
    fn loading_a_name_marks_it_seen() {
        let mut s = DressState::from_cfg(Some(&cfg()));
        assert!(!s.is_seen(0, 2));
        s.set_stage(0, 2, 5);
        assert_eq!(s.start_stage("bu01f0021a11"), Some(5));
        assert!(s.is_seen(0, 2));
        // Out of the tables: stage 0, nothing marked.
        assert_eq!(s.start_stage("bu09f3021a11"), Some(0));
        assert_eq!(s.start_stage("bu01f0991a11"), Some(0));
        // Not a character picture, or a game without tables.
        assert_eq!(s.start_stage("ev01"), None);
        assert_eq!(DressState::default().start_stage("bu01f0021a11"), None);
    }

    #[test]
    fn new_game_clears_the_stages_but_not_the_seen_bytes() {
        let mut s = DressState::from_cfg(Some(&cfg()));
        s.mark_seen(1, 2);
        s.set_stage(0, 1, 3);
        s.set_counters([5, 2, 4]);
        s.new_game();
        assert_eq!(s.stage_bytes(), [vec![0; 4], vec![0; 3]]);
        assert_eq!(s.counters(), [0, 0, 0]);
        assert!(s.is_seen(1, 2));
    }

    #[test]
    fn file_bytes_round_trip() {
        let mut s = DressState::from_cfg(Some(&cfg()));
        s.apply_seen(&[vec![1, 0, 1, 0, 9], vec![1, 1, 1]], false);
        assert_eq!(s.seen_bytes(), [vec![1, 0, 1, 0], vec![1, 1, 1]]);
        s.apply_seen(&[vec![0, 1, 0, 0], vec![0, 0, 0]], true);
        assert_eq!(s.seen_bytes(), [vec![1, 1, 1, 0], vec![1, 1, 1]]);
        s.apply_stage(&[vec![2, 0, 1, 3], vec![0, 6, 0]]);
        // The file's own length stays: a longer row keeps its tail.
        let mut file = vec![vec![7u8; 5], vec![7u8; 3]];
        s.store(&mut file, |c| c.stage);
        assert_eq!(file, [vec![2, 0, 1, 3, 7], vec![0, 6, 0]]);
        let mut empty = Vec::new();
        s.store(&mut empty, |c| c.seen);
        assert_eq!(empty, s.seen_bytes());
    }
}
