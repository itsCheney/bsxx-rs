//! What the mobile app knows about the games: where they are, when they were
//! played, their saves, and the app's own settings.

use crate::{load, saves};
use bsxx_format::save::{hash_text, SlotSave};
use bsxx_runtime::saves::clock_text;
use std::path::{Path, PathBuf};

/// How deep the games folder is searched, and how many folders at most.
const DEPTH: u32 = 3;
const FOLDERS: usize = 4000;
/// How many saves a game's page lists.
const SLOTS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The buttons beside the game picture.
    pub buttons: bool,
    /// Left and right sides swapped.
    pub swap: bool,
    /// Names under the buttons.
    pub names: bool,
    /// Covers show the title screen instead of the title alone.
    pub screens: bool,
    pub look: Look,
    /// The file name of the text font in `fonts`, empty for the system's;
    /// None: not chosen.
    pub font: Option<String>,
    /// The touch help was shown.
    pub helped: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            buttons: true,
            swap: false,
            names: true,
            screens: false,
            look: Look::System,
            font: None,
            helped: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Played {
    path: PathBuf,
    /// Unix time.
    when: i64,
    /// The script hash the game's saves carry.
    hash: String,
}

/// The state file: one tab-separated line per fact.
#[derive(Debug, Default)]
pub struct Store {
    file: Option<PathBuf>,
    /// Paths below this folder are kept relative to it: iOS moves the app's
    /// folder with every update.
    base: Option<PathBuf>,
    pub games: Option<PathBuf>,
    played: Vec<Played>,
    hidden: Vec<PathBuf>,
    pub settings: Settings,
}

impl Store {
    /// Reads the state file. `fixed` is a games folder the user can't change.
    pub fn open(file: Option<PathBuf>, fixed: Option<PathBuf>) -> Store {
        let mut s = Store {
            games: fixed.clone(),
            base: fixed,
            file,
            ..Store::default()
        };
        let Some(text) = s
            .file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
        else {
            return s;
        };
        for line in text.lines() {
            let v: Vec<&str> = line.split('\t').collect();
            match v[..] {
                ["games", p] if s.base.is_none() => s.games = Some(PathBuf::from(p)),
                ["played", when, hash, p] => {
                    let path = s.full(p);
                    s.played.push(Played {
                        path,
                        when: when.parse().unwrap_or(0),
                        hash: hash.to_string(),
                    });
                }
                // Version 0.1 kept the games last played without a time.
                ["recent", p] => {
                    let path = s.full(p);
                    s.played.push(Played {
                        path,
                        when: 0,
                        hash: String::new(),
                    });
                }
                ["hidden", p] => {
                    let p = s.full(p);
                    s.hidden.push(p);
                }
                ["set", key, value] => {
                    let on = value == "1";
                    let o = &mut s.settings;
                    match key {
                        "buttons" => o.buttons = on,
                        "swap" => o.swap = on,
                        "names" => o.names = on,
                        "screens" => o.screens = on,
                        "helped" => o.helped = on,
                        "font" => o.font = Some(value.to_string()),
                        "look" => {
                            o.look = match value {
                                "light" => Look::Light,
                                "dark" => Look::Dark,
                                _ => Look::System,
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn full(&self, p: &str) -> PathBuf {
        match (p.strip_prefix("~/"), &self.base) {
            (Some(rest), Some(b)) => b.join(rest),
            _ => PathBuf::from(p),
        }
    }

    fn short(&self, p: &Path) -> String {
        match self.base.as_ref().and_then(|b| p.strip_prefix(b).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => p.display().to_string(),
        }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let mut t = String::new();
        if let (Some(g), None) = (&self.games, &self.base) {
            t.push_str(&format!("games\t{}\n", g.display()));
        }
        for p in &self.played {
            t.push_str(&format!(
                "played\t{}\t{}\t{}\n",
                p.when,
                p.hash,
                self.short(&p.path)
            ));
        }
        for p in &self.hidden {
            t.push_str(&format!("hidden\t{}\n", self.short(p)));
        }
        let o = &self.settings;
        for (key, on) in [
            ("buttons", o.buttons),
            ("swap", o.swap),
            ("names", o.names),
            ("screens", o.screens),
            ("helped", o.helped),
        ] {
            t.push_str(&format!("set\t{key}\t{}\n", u8::from(on)));
        }
        let look = match o.look {
            Look::System => "system",
            Look::Light => "light",
            Look::Dark => "dark",
        };
        t.push_str(&format!("set\tlook\t{look}\n"));
        if let Some(f) = &o.font {
            t.push_str(&format!("set\tfont\t{f}\n"));
        }
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(file, t) {
            eprintln!("bsxx-player: {}: {e}", file.display());
        }
    }

    /// Remembers that a game was started now.
    pub fn play(&mut self, path: &Path, hash: &[u8; 32]) {
        self.played.retain(|p| p.path != path);
        self.played.insert(
            0,
            Played {
                path: path.to_path_buf(),
                when: now(),
                hash: hash_text(hash),
            },
        );
        self.save();
    }

    pub fn hide(&mut self, path: &Path) {
        self.hidden.push(path.to_path_buf());
        self.save();
    }

    pub fn hidden(&self) -> usize {
        self.hidden.len()
    }

    pub fn show_hidden(&mut self) {
        self.hidden.clear();
        self.save();
    }

    /// The games found and those played before, last played first, then by
    /// name.
    pub fn list(&self, found: &[PathBuf]) -> Vec<Game> {
        let mut v: Vec<Game> = Vec::new();
        let played = self.played.iter().map(|p| &p.path);
        for path in played.chain(found) {
            if self.hidden.contains(path) || v.iter().any(|g| &g.path == path) || !path.exists() {
                continue;
            }
            let p = self.played.iter().find(|p| &p.path == path);
            v.push(Game {
                name: title(path),
                path: path.clone(),
                played: p.map(|p| p.when),
                hash: p.map(|p| p.hash.clone()).unwrap_or_default(),
            });
        }
        v.sort_by(|a, b| {
            // Those played are in order already, also within one second.
            b.played.cmp(&a.played).then_with(|| match a.played {
                Some(_) => std::cmp::Ordering::Equal,
                None => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            })
        });
        v
    }

    /// Where the title screen of a game is kept for its cover.
    pub fn cover_file(&self, path: &Path) -> Option<PathBuf> {
        let dir = self.file.as_ref()?.parent()?.join("covers");
        Some(dir.join(format!("{:016x}", name_hash(&self.short(path)))))
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// FNV-1a: the same number for the same text in every version.
pub fn name_hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub path: PathBuf,
    pub name: String,
    /// Unix time it was last started; None: never.
    pub played: Option<i64>,
    hash: String,
}

/// A game's name: its folder or image name without tags in brackets.
fn title(path: &Path) -> String {
    let full = saves::game_name(path);
    let (mut out, mut depth) = (String::new(), 0);
    for c in full.chars() {
        match c {
            '[' | '(' | '（' | '【' => depth += 1,
            ']' | ')' | '）' | '】' => depth = (depth - 1).max(0),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() {
        full
    } else {
        out
    }
}

/// The games below `dir`. Slow on big folders, so the app runs it on a
/// thread.
pub fn scan(dir: &Path) -> Vec<PathBuf> {
    let (mut found, mut todo) = (Vec::new(), vec![(dir.to_path_buf(), 0)]);
    let mut seen = 0;
    // The chosen folder may be a game itself, with images next to it.
    if load::is_game(dir) {
        found = children(dir);
        found.retain(|p| p.is_file() && load::is_game(p));
        found.push(dir.to_path_buf());
        found.sort();
        return found;
    }
    while let Some((d, depth)) = todo.pop() {
        seen += 1;
        if seen > FOLDERS {
            break;
        }
        for p in children(&d) {
            if load::is_game(&p) {
                found.push(p);
            } else if p.is_dir() && depth + 1 < DEPTH {
                todo.push((p, depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// The folders and images in a folder, without hidden ones.
pub fn children(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            !n.starts_with('.') && n != "save" && n != "fonts"
        })
        .map(|e| e.path())
        .collect();
    v.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    v
}

/// A small picture, RGB.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Shot {
    /// The picture of a slot file: BGRA, bottom row first. The file gives
    /// only the length, so the shape is the one of the known screens that
    /// fits.
    fn from_slot(px: &[u8]) -> Option<Shot> {
        let n = px.len() / 4;
        let (w, h) = [(4, 3), (16, 9), (16, 10)].iter().find_map(|&(a, b)| {
            let w = ((n * a / b) as f64).sqrt().round() as usize;
            (w > 0 && n.is_multiple_of(w) && (n / w * a).abs_diff(w * b) <= a).then(|| (w, n / w))
        })?;
        let mut rgb = Vec::with_capacity(n * 3);
        for row in px.chunks_exact(w * 4).rev() {
            for p in row.chunks_exact(4) {
                rgb.extend([p[2], p[1], p[0]]);
            }
        }
        Some(Shot { w, h, rgb })
    }

    /// Makes one from an RGBA screen, `w` pixels wide.
    pub fn shrink(rgba: &[u8], size: (u32, u32), w: usize) -> Shot {
        let (sw, sh) = (size.0 as usize, size.1 as usize);
        let w = w.min(sw).max(1);
        let h = (sh * w / sw.max(1)).max(1);
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let (y0, y1) = (y * sh / h, ((y + 1) * sh / h).max(y * sh / h + 1));
            for x in 0..w {
                let (x0, x1) = (x * sw / w, ((x + 1) * sw / w).max(x * sw / w + 1));
                let mut sum = [0usize; 3];
                for row in y0..y1 {
                    for col in x0..x1 {
                        for (k, s) in sum.iter_mut().enumerate() {
                            *s += usize::from(rgba[(row * sw + col) * 4 + k]);
                        }
                    }
                }
                rgb.extend(sum.map(|s| (s / ((y1 - y0) * (x1 - x0))) as u8));
            }
        }
        Shot { w, h, rgb }
    }

    pub fn write(&self, file: &Path) -> std::io::Result<()> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut b = (self.w as u32).to_le_bytes().to_vec();
        b.extend(&self.rgb);
        std::fs::write(file, b)
    }

    pub fn read(file: &Path) -> Option<Shot> {
        let b = std::fs::read(file).ok()?;
        let w = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
        let rgb = b[4..].to_vec();
        if w == 0 || rgb.is_empty() || rgb.len() % (w * 3) != 0 {
            return None;
        }
        Some(Shot {
            w,
            h: rgb.len() / (w * 3),
            rgb,
        })
    }
}

/// A save on a game's page.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// The file's name in the save folder.
    pub file: String,
    pub name: String,
    /// `2026/12/24 21:40:12`, the clock of the device that saved.
    pub when: String,
    pub shot: Option<Shot>,
}

impl Game {
    pub fn is_image(&self) -> bool {
        self.path.is_file()
    }

    /// The game's saves, newest first. The save folder is not made here.
    pub fn slots(&self) -> Vec<Slot> {
        // Images in one folder can share a save folder, so their saves are
        // told apart by the script.
        let hash = self.is_image().then(|| load::save_hash(&self.path));
        let hash = match hash {
            Some(None) => return Vec::new(),
            Some(h) => h,
            None => None,
        };
        let Some(dir) = saves::find_save_dir(&self.path, &hash.unwrap_or_default()) else {
            return Vec::new();
        };
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<_> = rd
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                let digits = n.strip_prefix("no")?;
                (digits == "-01" || digits.len() == 3 && digits.parse::<u32>().is_ok())
                    .then(|| (e.metadata().and_then(|m| m.modified()).ok(), n, e.path()))
            })
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        files.truncate(SLOTS);
        let mut v: Vec<Slot> = files
            .into_iter()
            .filter_map(|(_, file, path)| {
                let data = std::fs::read(path).ok()?;
                let layout = bsxx_format::save::SlotLayout::guess(&data).ok()?;
                let s = SlotSave::read(&data, &layout).ok()?;
                let other = match &hash {
                    Some(h) => s.hash != *h,
                    None => !self.hash.is_empty() && hash_text(&s.hash) != self.hash,
                };
                if other {
                    return None;
                }
                let name = match file.as_str() {
                    "no-01" => "Quick save".to_string(),
                    "no000" => "Autosave".to_string(),
                    n => format!("Slot {}", n[2..].trim_start_matches('0')),
                };
                Some(Slot {
                    name,
                    file,
                    when: format!("{} {}", s.info.date, s.info.time),
                    shot: Shot::from_slot(&s.thumbnail),
                })
            })
            .collect();
        v.sort_by(|a, b| b.when.cmp(&a.when));
        v
    }
}

/// A date and time as `Today, 21:40` or `Dec 9, 08:15` (with the year when
/// it is another one). `when` and `now` are `YYYY/MM/DD HH:MM:SS`.
pub fn say_time(when: &str, now: &str) -> String {
    let Some((date, time)) = when.split_once(' ') else {
        return when.to_string();
    };
    let clock = time.get(..5).unwrap_or(time);
    format!("{}, {clock}", say_date(date, now))
}

/// The day alone.
pub fn say_date(date: &str, now: &str) -> String {
    let today = now.split(' ').next().unwrap_or("");
    if date == today {
        return "Today".into();
    }
    let part = |s: &str, n: usize| s.split('/').nth(n).and_then(|v| v.parse::<usize>().ok());
    let (Some(y), Some(m), Some(d)) = (part(date, 0), part(date, 1), part(date, 2)) else {
        return date.to_string();
    };
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .get(m.wrapping_sub(1))
    .copied()
    .unwrap_or("");
    if part(today, 0) == Some(y) {
        format!("{month} {d}")
    } else {
        format!("{month} {d}, {y}")
    }
}

/// A Unix time (None: now) as `YYYY/MM/DD HH:MM:SS` in local time.
pub fn local(unix: Option<i64>) -> String {
    let (d, t) = clock_text(unix, None);
    format!("{d} {t}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("bsxx.dat"), b"x").unwrap();
    }

    #[test]
    fn scans_remembers_and_hides() {
        let base = std::env::temp_dir().join(format!("bsxx-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let games = base.join("games");
        game(&games.join("[tag] B (1)"));
        game(&games.join("Older/A"));
        game(&games.join("Older/x/y/z/too deep"));
        std::fs::create_dir_all(games.join("Setup/Files")).unwrap();
        std::fs::write(games.join("Setup/INSTALL.DAT"), b"x").unwrap();
        std::fs::write(games.join("Setup/Files/BSXX.DAT"), b"x").unwrap();
        std::fs::write(games.join("disc.iso"), b"x").unwrap();
        let found = scan(&games);
        assert_eq!(found.len(), 4);
        assert_eq!(scan(&games.join("Older/A")), [games.join("Older/A")]);

        let file = base.join("state/player.txt");
        let names =
            |s: &Store| -> Vec<String> { s.list(&found).into_iter().map(|g| g.name).collect() };
        let mut s = Store::open(Some(file.clone()), Some(games.clone()));
        assert_eq!(names(&s), ["A", "B", "disc", "Setup"]);
        s.play(&games.join("Setup"), &[7; 32]);
        s.hide(&games.join("disc.iso"));
        s.settings.swap = true;
        s.settings.look = Look::Light;
        s.settings.font = Some("a.ttf".into());
        s.save();
        // The paths are kept relative to a fixed games folder.
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("~/Setup") && !text.contains(&*games.to_string_lossy()));
        let mut t = Store::open(Some(file.clone()), Some(games.clone()));
        assert_eq!(t.settings, s.settings);
        assert_eq!(names(&t), ["Setup", "A", "B"]);
        t.show_hidden();
        assert_eq!(names(&t).len(), 4);

        // The file of version 0.1.
        let old = format!("dir\t/x\nrecent\t{}\n", games.join("Older/A").display());
        std::fs::write(&file, old).unwrap();
        let u = Store::open(Some(file), None);
        assert_eq!(u.games, None);
        assert_eq!(u.list(&[]).len(), 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn times_read_well() {
        let now = "2026/12/24 22:00:00";
        assert_eq!(say_time("2026/12/24 21:40:12", now), "Today, 21:40");
        assert_eq!(say_time("2026/12/09 08:15:00", now), "Dec 9, 08:15");
        assert_eq!(say_date("2025/01/02", now), "Jan 2, 2025");
        assert_eq!(say_time("broken", now), "broken");
    }

    #[test]
    fn slot_pictures_are_turned_upright() {
        let mut px = vec![0u8; 128 * 96 * 4];
        // The last row of the file is the top one.
        let at = 95 * 128 * 4;
        px[at..at + 4].copy_from_slice(&[1, 2, 3, 0]);
        let s = Shot::from_slot(&px).unwrap();
        assert_eq!((s.w, s.h), (128, 96));
        assert_eq!(s.rgb[..3], [3, 2, 1]);
        assert_eq!(
            Shot::from_slot(&vec![0; 160 * 90 * 4]).map(|s| (s.w, s.h)),
            Some((160, 90))
        );
        assert_eq!(Shot::from_slot(&[]), None);
        let small = Shot::shrink(&[9; 8 * 4 * 4], (8, 4), 4);
        assert_eq!((small.w, small.h, small.rgb[0]), (4, 2, 9));
    }
}
