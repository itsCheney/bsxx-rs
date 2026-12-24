//! The library and the pages around it: a game's page, adding games, the
//! settings.

use super::icons::Icon;
use super::paint::{Face, Painter, Rect, Rgb};
use super::{button, Safe, Theme, DARK, INK, LIGHT, PAPER, PURPLE};
use crate::library::{self, Game, Look, Shot, Slot, Store};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    Library,
    /// A game's own page.
    Game(PathBuf),
    /// How to add games, where the games folder is fixed (iOS).
    Add,
    /// Choosing the games folder.
    Browse(PathBuf),
    /// The app may not read the storage yet.
    Access,
    Settings,
}

/// A message over the page.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: String,
    pub game: String,
    pub text: String,
}

/// What a tap does inside the pages.
#[derive(Debug, Clone, PartialEq)]
enum Tap {
    Nothing,
    Go(Page),
    Back,
    Play(PathBuf, Option<String>),
    Access,
    Files,
    UseFolder(PathBuf),
    HideGame(PathBuf),
    Copy(String),
    Dismiss,
    Set(Item),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Buttons,
    Swap,
    Names,
    Covers,
    Look,
    Font,
    Hidden,
}

/// What the app has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    None,
    /// Start a game, from a slot file or its title.
    Play(PathBuf, Option<String>),
    AskAccess,
    OpenFiles,
    Copy(String),
    /// The text font changed.
    Font,
}

/// The cover colours; dark ink goes on the light one.
const COVERS: [Rgb; 8] = [
    0xA33826, 0x1B5560, 0xC08A1E, 0x2B4478, 0x56643A, 0x7A3358, 0x4C3A78, 0x2C2A33,
];

fn cover_colour(name: &str) -> (Rgb, Rgb) {
    let c = COVERS[(library::name_hash(name) % COVERS.len() as u64) as usize];
    (c, if c == 0xC08A1E { 0x1E1730 } else { 0xF7F2EA })
}

/// A colour with some black in it.
fn darker(c: Rgb) -> Rgb {
    let f = |s: u32| ((c >> s & 255) * 82 / 100) << s;
    f(16) | f(8) | f(0)
}

/// The words of a title that go on its cover: the part before a subtitle,
/// in one to three columns of characters.
fn columns(name: &str) -> Vec<String> {
    let parts: Vec<&str> = name
        .split(['～', '〜', '~', '-', '－', ' ', '　', '_', '+'])
        .filter(|s| !s.is_empty())
        .collect();
    let short = parts
        .iter()
        .find(|s| s.chars().any(|c| c as u32 > 0x2E7F))
        .copied()
        .unwrap_or(name);
    let mut v: Vec<char> = short.chars().filter(|c| !c.is_whitespace()).collect();
    if v.len() > 18 {
        v.truncate(17);
        v.push('…');
    }
    let cols = match v.len() {
        0..=5 => 1,
        6..=12 => 2,
        _ => 3,
    };
    v.chunks(v.len().div_ceil(cols).max(1))
        .map(|c| c.iter().collect())
        .collect()
}

/// The largest size at which a title fills an area, and its lines.
fn title_size(p: &Painter, name: &str, w: f64, h: f64, most: f64) -> (f64, Vec<String>) {
    if name.chars().any(|c| c as u32 > 0x2E7F) {
        let cols = columns(name);
        let len = cols.iter().map(|c| c.chars().count()).max().unwrap_or(1) as f64;
        let n = cols.len() as f64;
        let size = most.min(h / len / 1.06).min(w / (n * 1.2 - 0.2));
        return (size, cols);
    }
    // Latin letters read across, one or more words to a line.
    let mut size = most.min(h);
    loop {
        let lines = p.wrap(name, w, size, Face::Serif);
        let whole = name
            .split_whitespace()
            .all(|word| p.measure(word, size, Face::Serif) <= w);
        if size < 9.0 || whole && lines.len() as f64 * size * 1.15 <= h {
            return (size, lines);
        }
        size *= 0.93;
    }
}

/// Draws a title as on a book's cover: Japanese from the top right down,
/// Latin letters from the top left across.
fn cover_title(p: &mut Painter, name: &str, r: Rect, most: f64, ink: Rgb) {
    let (size, lines) = title_size(p, name, r.w, r.h, most);
    if name.chars().any(|c| c as u32 > 0x2E7F) {
        p.vertical(&lines, r.x + r.w, r.y, size, ink);
        return;
    }
    for (i, l) in lines.iter().enumerate() {
        let y = r.y + size * (0.85 + 1.15 * i as f64);
        if y < r.y + r.h {
            p.text(l, r.x, y, size, Face::Serif, ink);
        }
    }
}

pub struct Shell {
    pub store: Store,
    pub page: Page,
    pub notice: Option<Notice>,
    pub dirty: bool,
    /// The system is in dark mode.
    pub dark: bool,
    pub can_open_files: bool,
    /// The games folder is given by the system.
    fixed: bool,
    /// Where choosing a folder starts.
    start: PathBuf,
    painter: Option<Painter>,
    found: Vec<PathBuf>,
    games: Vec<Game>,
    scan: Option<Receiver<Vec<PathBuf>>>,
    slots: Option<(PathBuf, Vec<Slot>)>,
    listing: Option<(PathBuf, Vec<(PathBuf, bool)>)>,
    covers: HashMap<PathBuf, Option<Shot>>,
    /// The font files the user can choose from.
    fonts: Vec<String>,
    scroll: f64,
    /// How far the page can scroll.
    most: f64,
    /// Speed of a flicked list, logical pixels a second.
    speed: f64,
    hits: Vec<(Rect, Tap)>,
}

impl Shell {
    pub fn new(store: Store, start: PathBuf, fixed: bool, painter: Painter) -> Shell {
        let mut s = Shell {
            store,
            page: Page::Library,
            notice: None,
            dirty: true,
            dark: true,
            can_open_files: false,
            fixed,
            start,
            painter: Some(painter),
            found: Vec::new(),
            games: Vec::new(),
            scan: None,
            slots: None,
            listing: None,
            covers: HashMap::new(),
            fonts: Vec::new(),
            scroll: 0.0,
            most: 0.0,
            speed: 0.0,
            hits: Vec::new(),
        };
        s.refresh();
        s
    }

    /// Looks for games again, on a thread.
    pub fn refresh(&mut self) {
        self.slots = None;
        self.listing = None;
        self.covers.clear();
        self.games = self.store.list(&self.found);
        self.fonts = self
            .store
            .games
            .iter()
            .flat_map(|g| crate::platform::fonts_in(&g.join("fonts")))
            .filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned()))
            .collect();
        self.dirty = true;
        let Some(dir) = self.store.games.clone() else {
            self.scan = None;
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.scan = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(library::scan(&dir));
        });
    }

    /// Takes the result of the search; true while it runs.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.scan else { return false };
        match rx.try_recv() {
            Ok(v) => {
                self.found = v;
                self.games = self.store.list(&self.found);
                self.scan = None;
                self.dirty = true;
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                self.scan = None;
                false
            }
        }
    }

    /// Opens the page a first start needs.
    pub fn arrive(&mut self, has_access: bool) {
        if !has_access {
            self.go(Page::Access);
        } else if self.page == Page::Access {
            self.go(Page::Library);
        }
        if has_access && self.page == Page::Library && self.store.games.is_none() {
            self.go(Page::Browse(self.start.clone()));
        }
    }

    pub fn take_painter(&mut self) -> Option<Painter> {
        self.painter.take()
    }

    pub fn give_painter(&mut self, p: Painter) {
        self.painter = Some(p);
        self.dirty = true;
    }

    fn go(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.scroll = 0.0;
            self.speed = 0.0;
        }
        self.dirty = true;
    }

    /// Goes back one page; false at the library.
    pub fn back(&mut self) -> bool {
        if self.notice.take().is_some() {
            self.dirty = true;
            return true;
        }
        let to = match &self.page {
            Page::Library | Page::Access => return false,
            Page::Browse(d) if *d != self.start && d.starts_with(&self.start) => d
                .parent()
                .map_or(Page::Library, |p| Page::Browse(p.to_path_buf())),
            Page::Browse(_) if self.store.games.is_none() => return false,
            _ => Page::Library,
        };
        self.go(to);
        true
    }

    pub fn scroll_by(&mut self, dy: f64) {
        self.speed = 0.0;
        self.move_by(dy);
    }

    fn move_by(&mut self, dy: f64) {
        if self.notice.is_some() {
            return;
        }
        let to = (self.scroll - dy).clamp(0.0, self.most);
        if to != self.scroll {
            self.scroll = to;
            self.dirty = true;
        } else {
            self.speed = 0.0;
        }
    }

    /// A finger left the list at this speed.
    pub fn fling(&mut self, speed: f64) {
        self.speed = speed.clamp(-6000.0, 6000.0);
    }

    /// Lets a flicked list run on; true while it moves.
    pub fn run_on(&mut self, dt: f64) -> bool {
        if self.speed.abs() < 30.0 {
            self.speed = 0.0;
            return false;
        }
        self.move_by(self.speed * dt);
        self.speed *= (-3.2 * dt).exp();
        self.speed != 0.0
    }

    /// A tap at a logical point.
    pub fn tap(&mut self, p: (f64, f64)) -> Out {
        let hit = self.hits.iter().rev().find(|(r, _)| r.has(p));
        let Some(tap) = hit.map(|(_, t)| t.clone()) else {
            return Out::None;
        };
        self.dirty = true;
        match tap {
            Tap::Nothing => {}
            Tap::Go(p) => self.go(p),
            Tap::Back => {
                self.back();
            }
            Tap::Play(path, slot) => return Out::Play(path, slot),
            Tap::Access => return Out::AskAccess,
            Tap::Files => return Out::OpenFiles,
            Tap::UseFolder(d) => {
                self.store.games = Some(d);
                self.store.save();
                self.found.clear();
                self.refresh();
                self.go(Page::Library);
            }
            Tap::HideGame(p) => {
                self.store.hide(&p);
                self.games = self.store.list(&self.found);
                self.go(Page::Library);
            }
            Tap::Copy(t) => return Out::Copy(t),
            Tap::Dismiss => self.notice = None,
            Tap::Set(i) => return self.set(i),
        }
        Out::None
    }

    /// The chosen font file's name, empty for the system's fonts. With
    /// nothing chosen yet, the first file in the folder is taken.
    fn font_name(&self) -> String {
        let name = match &self.store.settings.font {
            Some(f) => self.fonts.iter().find(|x| *x == f),
            None => self.fonts.first(),
        };
        name.cloned().unwrap_or_default()
    }

    /// The font file that goes before the system's fonts.
    pub fn font_file(&self) -> Option<PathBuf> {
        let name = self.font_name();
        let dir = self.store.games.as_ref()?.join("fonts");
        (!name.is_empty()).then(|| dir.join(name))
    }

    /// Stops a running list; whether it ran.
    pub fn halt(&mut self) -> bool {
        std::mem::take(&mut self.speed) != 0.0
    }

    /// A game was started.
    pub fn played(&mut self, path: &Path, hash: &[u8; 32]) {
        self.store.play(path, hash);
    }

    fn set(&mut self, item: Item) -> Out {
        let font = self.font_name();
        let o = &mut self.store.settings;
        match item {
            Item::Buttons => o.buttons = !o.buttons,
            Item::Swap => o.swap = !o.swap,
            Item::Names => o.names = !o.names,
            Item::Covers => o.screens = !o.screens,
            Item::Look => {
                o.look = match o.look {
                    Look::System => Look::Light,
                    Look::Light => Look::Dark,
                    Look::Dark => Look::System,
                }
            }
            Item::Font => {
                let at = self.fonts.iter().position(|f| *f == font);
                let next = match at {
                    Some(i) => self.fonts.get(i + 1),
                    None => self.fonts.first(),
                };
                o.font = Some(next.cloned().unwrap_or_default());
            }
            Item::Hidden => {
                self.store.show_hidden();
                self.games = self.store.list(&self.found);
            }
        }
        self.store.save();
        if item == Item::Font {
            Out::Font
        } else {
            Out::None
        }
    }

    fn theme(&self) -> Theme {
        match self.store.settings.look {
            Look::Light => LIGHT,
            Look::Dark => DARK,
            Look::System if self.dark => DARK,
            Look::System => LIGHT,
        }
    }

    fn slots(&mut self, path: &Path) -> Vec<Slot> {
        if self.slots.as_ref().is_none_or(|(p, _)| p != path) {
            let v = self
                .games
                .iter()
                .find(|g| g.path == path)
                .map(Game::slots)
                .unwrap_or_default();
            self.slots = Some((path.to_path_buf(), v));
        }
        self.slots.as_ref().map(|s| s.1.clone()).unwrap_or_default()
    }

    /// The page shown while a game opens.
    pub fn draw_opening(&mut self, win: (u32, u32), scale: f64, safe: Safe, path: &Path) -> &[u8] {
        let name = self
            .games
            .iter()
            .find(|g| g.path == path)
            .map_or_else(|| crate::saves::game_name(path), |g| g.name.clone());
        let Some(mut p) = self.painter.take() else {
            return &[];
        };
        let (w, h) = (f64::from(win.0) / scale, f64::from(win.1) / scale);
        let (back, ink) = cover_colour(&name);
        p.begin(win, scale, Some(back));
        let x = safe.l.max(28.0) + 20.0;
        let area = Rect::new(w * 0.55, safe.t + 30.0, 0.0, h - safe.t - safe.b - 60.0);
        let width = w - safe.r.max(28.0) - 30.0 - area.x;
        cover_title(&mut p, &name, Rect { w: width, ..area }, 180.0, ink);
        let room = w * 0.5;
        let title = p.fit(&format!("Opening {name}"), room, 28.0, Face::Bold);
        p.text(&title, x, h / 2.0, 28.0, Face::Bold, ink);
        p.text(
            "Finding the game’s font",
            x,
            h / 2.0 + 30.0,
            16.0,
            Face::Sans,
            ink,
        );
        self.dirty = true;
        &self.painter.insert(p).px
    }

    /// Draws the page into a buffer of `win` pixels.
    pub fn draw(&mut self, win: (u32, u32), scale: f64, safe: Safe) -> &[u8] {
        self.dirty = false;
        let Some(mut p) = self.painter.take() else {
            return &[];
        };
        let (w, h) = (f64::from(win.0) / scale, f64::from(win.1) / scale);
        let t = self.theme();
        p.begin(win, scale, Some(t.back));
        self.hits.clear();
        let v = View { w, h, safe, t };
        // The bottom of the page's content, for scrolling.
        let end = match self.page.clone() {
            Page::Library if w > h => self.library_wide(&mut p, &v),
            Page::Library => self.library_tall(&mut p, &v),
            Page::Game(path) => self.game(&mut p, &v, &path),
            Page::Add => self.add(&mut p, &v),
            Page::Browse(d) => self.browse(&mut p, &v, &d),
            Page::Access => self.access(&mut p, &v),
            Page::Settings => self.settings(&mut p, &v),
        };
        self.most = (end + self.scroll - h).max(0.0);
        if self.scroll > self.most {
            // Turned or shortened: once more at the new place.
            self.scroll = self.most;
            self.dirty = true;
        }
        if let Some(n) = self.notice.clone() {
            self.sheet(&mut p, &v, &n);
        }
        &self.painter.insert(p).px
    }

    fn hit(&mut self, r: Rect, t: Tap) {
        self.hits.push((r, t));
    }

    fn round_button(
        &mut self,
        p: &mut Painter,
        at: (f64, f64),
        icon: Icon,
        (back, ink): (Rgb, Rgb),
        tap: Tap,
    ) {
        p.disc(at, 22.0, back);
        p.icon(icon, at, 24.0, ink);
        self.hit(Rect::new(at.0 - 24.0, at.1 - 24.0, 48.0, 48.0), tap);
    }

    fn cover(&mut self, p: &mut Painter, g: &Game, r: Rect, now: &str) {
        self.hit(r, Tap::Go(Page::Game(g.path.clone())));
        if !p.visible(r) {
            return;
        }
        let (back, ink) = cover_colour(&g.name);
        let band = (r.h * 0.2).round().clamp(24.0, 40.0);
        p.round(r, 4.0, back);
        let art = Rect::new(r.x, r.y, r.w, r.h - band);
        match self.shot(&g.path) {
            Some(s) => p.picture(art, &s.rgb, (s.w, s.h)),
            None => {
                let m = r.w * 0.09;
                let area = Rect::new(art.x + m, art.y + m, art.w - m * 2.0, art.h - m * 1.6);
                cover_title(p, &g.name, area, r.w * 0.34, ink);
            }
        }
        let foot = Rect::new(r.x, r.y + r.h - band, r.w, band);
        p.shape(foot, [0.0, 0.0, 4.0, 4.0], PAPER, 255);
        let note = match g.played {
            None => "New".to_string(),
            Some(0) => "Played".to_string(),
            Some(t) => {
                let d = library::local(Some(t));
                library::say_date(d.split(' ').next().unwrap_or(""), now)
            }
        };
        let size = if r.w > 150.0 { 14.0 } else { 12.0 };
        let note = p.fit(&note, r.w - 16.0, size, Face::Bold);
        let y = foot.y + band / 2.0 + size * 0.36;
        p.text(&note, r.x + 8.0, y, size, Face::Bold, INK);
    }

    /// The kept title screen of a game, when covers show those.
    fn shot(&mut self, path: &Path) -> Option<Shot> {
        if !self.store.settings.screens {
            return None;
        }
        let file = self.store.cover_file(path)?;
        self.covers
            .entry(path.to_path_buf())
            .or_insert_with(|| Shot::read(&file))
            .clone()
    }

    fn add_page(&self) -> Page {
        if self.fixed {
            Page::Add
        } else {
            let at = self
                .store
                .games
                .clone()
                .filter(|g| g.is_dir())
                .unwrap_or_else(|| self.start.clone());
            Page::Browse(at)
        }
    }

    /// The last game: its colour, its title large, and the band with the
    /// button that goes on from the newest save.
    fn hero(&mut self, p: &mut Painter, g: &Game, r: Rect, pad: f64, top: f64, big: f64) {
        let (back, ink) = cover_colour(&g.name);
        let band = 84.0;
        p.rect(r, back);
        let art = Rect::new(r.x, r.y, r.w, r.h - band);
        let shot = self.shot(&g.path);
        if let Some(s) = &shot {
            p.picture(art, &s.rgb, (s.w, s.h));
            p.shade(art, 0x08060C, 90);
        } else {
            // A title across starts below the page's name and ends above the
            // save's; a vertical one has its own side.
            let across = !g.name.chars().any(|c| c as u32 > 0x2E7F);
            let (left, y, foot) = if across {
                (r.x + pad, top.max(r.y + 70.0), 62.0)
            } else {
                (r.x + r.w * 0.38, top, 12.0)
            };
            let area = Rect::new(left, y, r.x + r.w - 24.0 - left, art.y + art.h - y - foot);
            cover_title(p, &g.name, area, big, ink);
        }
        let slots = self.slots(&g.path);
        let now = library::local(None);
        let ink = if shot.is_some() { 0xF7F2EA } else { ink };
        let mut lines = Vec::new();
        if let Some(s) = slots.first() {
            lines.push(s.name.clone());
            lines.push(library::say_time(&s.when, &now));
        }
        for (i, l) in lines.iter().rev().enumerate() {
            let y = art.y + art.h - 18.0 - i as f64 * 21.0;
            p.text(l, r.x + pad, y, 15.0, Face::Sans, ink);
        }
        let foot = Rect::new(r.x, r.y + r.h - band, r.w, band);
        p.rect(foot, PAPER);
        self.hit(foot, Tap::Go(Page::Game(g.path.clone())));
        let (label, slot) = match slots.first() {
            Some(s) => ("Continue", Some(s.file.clone())),
            None => ("Play", None),
        };
        let bw = p.measure(label, 17.0, Face::Bold) + 28.0 + 46.0;
        let b = Rect::new(r.x + r.w - 20.0 - bw, foot.y + 16.0, bw, 52.0);
        let room = b.x - (r.x + pad) - 12.0;
        let name = p.fit(&g.name, room, 17.0, Face::Bold);
        p.text(&name, r.x + pad, foot.y + 36.0, 17.0, Face::Bold, INK);
        let mut more = "Saves and details";
        if p.measure(more, 14.0, Face::Sans) > room {
            more = "Details";
        }
        let w = p.text(more, r.x + pad, foot.y + 60.0, 14.0, Face::Sans, PURPLE);
        p.rect(Rect::new(r.x + pad, foot.y + 63.0, w, 1.0), PURPLE);
        button(p, b, label, Some(Icon::Play), PURPLE, 0xFFFFFF);
        self.hit(b, Tap::Play(g.path.clone(), slot));
    }

    fn grid(&mut self, p: &mut Painter, games: &[Game], r: Rect, cols: usize, gap: f64) -> f64 {
        let cw = ((r.w - gap * (cols as f64 - 1.0)) / cols as f64).floor();
        let ch = (cw * 4.0 / 3.0).round();
        let now = library::local(None);
        for (i, g) in games.iter().enumerate() {
            let c = Rect::new(
                r.x + (i % cols) as f64 * (cw + gap),
                r.y + (i / cols) as f64 * (ch + gap),
                cw,
                ch,
            );
            self.cover(p, g, c, &now);
        }
        r.y + games.len().div_ceil(cols) as f64 * (ch + gap)
    }

    /// The game on top (the last one played) and the rest.
    fn split(&self) -> (Option<Game>, Vec<Game>) {
        let mut rest = self.games.clone();
        let top = rest
            .first()
            .is_some_and(|g| g.played.is_some())
            .then(|| rest.remove(0));
        (top, rest)
    }

    fn nothing_yet(&mut self, p: &mut Painter, v: &View, x: f64, y: f64, w: f64) -> f64 {
        let t = v.t;
        if self.scan.is_some() {
            p.text("Looking for games…", x, y + 24.0, 17.0, Face::Sans, t.dim);
            return y + 40.0;
        }
        let text = if self.fixed {
            "No games yet. Copy yours into the app’s folder and they show up here."
        } else {
            "No games in the games folder. Choose another folder, or copy your games into it."
        };
        let y = p.para(text, x, y + 4.0, w, 17.0, Face::Sans, t.text) + 16.0;
        let b = Rect::new(x, y, w.min(320.0), 52.0);
        let label = if self.fixed {
            "Add games"
        } else {
            "Choose a folder"
        };
        button(p, b, label, Some(Icon::Folder), t.main, t.on_main);
        let to = self.add_page();
        self.hit(b, Tap::Go(to));
        y + 70.0
    }

    fn library_tall(&mut self, p: &mut Painter, v: &View) -> f64 {
        let (t, l) = (v.t, v.safe.l + 20.0);
        let width = v.w - l - v.safe.r - 20.0;
        let bar = v.safe.t.max(20.0);
        let (top, rest) = self.split();
        let mut y = -self.scroll;
        let look = match &top {
            Some(g) => {
                let h = (v.h * 0.52).clamp(360.0, 520.0);
                self.hero(p, g, Rect::new(0.0, y, v.w, h), l, y + bar + 62.0, 108.0);
                let (back, ink) = if self.shot(&g.path).is_some() {
                    (0x2A2432, 0xF7F2EA)
                } else {
                    let c = cover_colour(&g.name);
                    (darker(c.0), c.1)
                };
                p.text("Library", l, y + bar + 30.0, 22.0, Face::Bold, ink);
                let at = (y + bar + 22.0, (back, ink));
                y += h + 12.0;
                at
            }
            None => {
                p.text("Library", l, y + bar + 30.0, 22.0, Face::Bold, t.text);
                let at = (y + bar + 22.0, (t.panel, t.text));
                y += bar + 60.0;
                at
            }
        };
        let right = v.w - v.safe.r - 20.0 - 22.0;
        self.round_button(
            p,
            (right, look.0),
            Icon::Settings,
            look.1,
            Tap::Go(Page::Settings),
        );
        let to = self.add_page();
        self.round_button(p, (right - 52.0, look.0), Icon::Plus, look.1, Tap::Go(to));
        if rest.is_empty() {
            if top.is_none() {
                y = self.nothing_yet(p, v, l, y + 8.0, width);
            }
            return y + v.safe.b + 20.0;
        }
        p.text("All games", l, y + 30.0, 18.0, Face::Bold, t.text);
        y += 50.0;
        let cols = ((width + 12.0) / 150.0).floor().max(3.0) as usize;
        let end = self.grid(p, &rest, Rect::new(l, y, width, 0.0), cols, 12.0);
        end + v.safe.b + 8.0
    }

    fn library_wide(&mut self, p: &mut Painter, v: &View) -> f64 {
        let t = v.t;
        let tablet = v.h > 600.0;
        let (top, rest) = self.split();
        let pad = v.safe.l.max(20.0) + 12.0;
        let bar = v.safe.t.max(14.0);
        let left = match &top {
            Some(_) => (v.w * 0.36 + v.safe.l * 0.5).clamp(290.0, 430.0),
            None => v.safe.l,
        };
        let x = left + 24.0;
        let width = v.w - x - v.safe.r.max(8.0) - 16.0;
        let head = bar + 58.0;
        p.clip(Rect::new(left, head, v.w - left, v.h - head));
        let y = head + 6.0 - self.scroll;
        let end = if rest.is_empty() && top.is_none() {
            self.nothing_yet(p, v, x, y, width.min(560.0))
        } else {
            let cell = if tablet { 200.0 } else { 100.0 };
            let cols = ((width + 14.0) / (cell + 14.0)).floor().max(2.0) as usize;
            self.grid(p, &rest, Rect::new(x, y, width, 0.0), cols, 14.0)
        };
        p.no_clip();
        // Covers under the heading take no taps.
        self.hit(Rect::new(left, 0.0, v.w - left, head), Tap::Nothing);
        let title = if top.is_some() {
            "All games"
        } else {
            "Library"
        };
        p.text(title, x, bar + 34.0, 20.0, Face::Bold, t.text);
        let right = x + width - 22.0;
        let look = (t.panel, t.text);
        self.round_button(
            p,
            (right, bar + 28.0),
            Icon::Settings,
            look,
            Tap::Go(Page::Settings),
        );
        let to = self.add_page();
        self.round_button(p, (right - 52.0, bar + 28.0), Icon::Plus, look, Tap::Go(to));
        if let Some(g) = top {
            let r = Rect::new(0.0, 0.0, left, v.h);
            let big = if tablet { 200.0 } else { 112.0 };
            self.hero(p, &g, r, pad, bar + 14.0, big);
            let ink = if self.shot(&g.path).is_some() {
                0xF7F2EA
            } else {
                cover_colour(&g.name).1
            };
            p.text("Library", pad, bar + 34.0, 22.0, Face::Bold, ink);
        }
        end + v.safe.b
    }

    /// The heading of a page with its back button; returns the y under it.
    fn heading(&mut self, p: &mut Painter, v: &View, title: &str, back: bool) -> f64 {
        let (x, _) = v.column();
        let bar = v.safe.t.max(20.0);
        let h = bar + 56.0;
        p.no_clip();
        p.rect(Rect::new(0.0, 0.0, v.w, h), v.t.back);
        self.hit(Rect::new(0.0, 0.0, v.w, h), Tap::Nothing);
        let mut tx = x;
        if back {
            let look = (v.t.panel, v.t.text);
            self.round_button(p, (x + 22.0, bar + 24.0), Icon::Back, look, Tap::Back);
            tx += 56.0;
        }
        let title = p.fit(title, v.w - tx - 20.0, 24.0, Face::Bold);
        p.text(&title, tx, bar + 32.0, 24.0, Face::Bold, v.t.text);
        h
    }

    fn game(&mut self, p: &mut Painter, v: &View, path: &Path) -> f64 {
        let Some(g) = self.games.iter().find(|g| g.path == path).cloned() else {
            self.page = Page::Library;
            self.dirty = true;
            return 0.0;
        };
        let t = v.t;
        let (x, w) = v.column();
        let bar = v.safe.t.max(20.0);
        let now = library::local(None);
        let (back, ink) = cover_colour(&g.name);
        let mut y = -self.scroll;
        let head = (bar + 190.0).min(v.h * 0.6);
        let r = Rect::new(0.0, y, v.w, head);
        p.rect(r, back);
        // Behind the name, the title as on the cover.
        if g.name.chars().any(|c| c as u32 > 0x2E7F) {
            let area = Rect::new(x + w * 0.5, y + 20.0, w * 0.5, head - 40.0);
            cover_title(p, &g.name, area, 92.0, darker(back));
        }
        let size = if w > 500.0 { 40.0 } else { 34.0 };
        let mut lines = p.wrap(&g.name, w * 0.94, size, Face::Serif);
        if lines.len() > 2 {
            lines.truncate(2);
            lines[1].push('…');
        }
        let foot = y + head - 20.0;
        let played = match g.played {
            None => "Not played yet".to_string(),
            Some(0) => "Played before".to_string(),
            Some(u) => {
                let when = library::say_time(&library::local(Some(u)), &now);
                format!("Last played {}", when.replacen("Today", "today", 1))
            }
        };
        p.text(&played, x, foot, 15.0, Face::Sans, ink);
        for (i, l) in lines.iter().rev().enumerate() {
            let ly = foot - 30.0 - i as f64 * size * 1.15;
            p.text(l, x, ly, size, Face::Serif, ink);
        }
        let look = (darker(back), ink);
        self.round_button(p, (x + 22.0, y + bar + 24.0), Icon::Back, look, Tap::Back);
        y += head + 16.0;
        let b = Rect::new(x, y, w, 52.0);
        button(
            p,
            b,
            "Play from the title",
            Some(Icon::Play),
            t.main,
            t.on_main,
        );
        self.hit(b, Tap::Play(g.path.clone(), None));
        y += 52.0;
        let slots = self.slots(path);
        if !slots.is_empty() {
            p.text("Start from a save", x, y + 42.0, 18.0, Face::Bold, t.text);
            y += 56.0;
        }
        for (i, s) in slots.iter().enumerate() {
            let row = Rect::new(x, y, w, 81.0);
            y += 81.0;
            self.hit(row, Tap::Play(g.path.clone(), Some(s.file.clone())));
            if !p.visible(row) {
                continue;
            }
            if i > 0 {
                p.rect(Rect::new(x, row.y, w, 1.0), t.line);
            }
            let pic = Rect::new(x, row.y + 10.0, 80.0, 60.0);
            p.round(pic, 4.0, t.raised);
            if let Some(s) = &s.shot {
                p.picture(pic, &s.rgb, (s.w, s.h));
            }
            p.text(&s.name, x + 94.0, row.y + 37.0, 16.0, Face::Bold, t.text);
            let when = library::say_time(&s.when, &now);
            p.text(&when, x + 94.0, row.y + 58.0, 14.0, Face::Sans, t.dim);
            p.icon(Icon::Play, (x + w - 12.0, row.y + 40.0), 20.0, t.text);
        }
        y += 16.0;
        p.rect(Rect::new(x, y, w, 1.0), t.line);
        y += 8.0;
        let place = match self
            .store
            .games
            .as_ref()
            .and_then(|b| path.strip_prefix(b).ok())
        {
            Some(r) if !r.as_os_str().is_empty() => r.display().to_string(),
            _ => path.display().to_string(),
        };
        let kind = if g.is_image() { "Disc image" } else { "Folder" };
        p.text(kind, x, y + 26.0, 15.0, Face::Sans, t.dim);
        let place = p.fit(&place, w - 110.0, 15.0, Face::Sans);
        let pw = p.measure(&place, 15.0, Face::Sans);
        p.text(&place, x + w - pw, y + 26.0, 15.0, Face::Sans, t.text);
        y += 42.0;
        let label = "Hide from library";
        let lw = p.text(label, x, y + 27.0, 15.0, Face::Sans, t.text);
        p.rect(Rect::new(x, y + 31.0, lw, 1.0), t.text);
        self.hit(Rect::new(x, y, lw, 48.0), Tap::HideGame(g.path));
        y + 48.0 + v.safe.b + 16.0
    }

    /// The books on a shelf, with room for more.
    fn shelf(&self, p: &mut Painter, v: &View, x: f64, y: f64, w: f64) -> f64 {
        let t = v.t;
        let foot = y + 144.0;
        let mut bx = x + 14.0;
        for (bw, bh, c) in [
            (30.0, 132.0, 0xA33826),
            (24.0, 120.0, 0x1B5560),
            (36.0, 140.0, 0x2B4478),
        ] {
            let r = Rect::new(bx, foot - bh, bw, bh);
            p.shape(r, [3.0, 3.0, 0.0, 0.0], c, 255);
            p.rect(Rect::new(bx, foot - 26.0, bw, 26.0), PAPER);
            bx += bw + 6.0;
        }
        bx += 4.0;
        for (bw, bh) in [(34.0, 130.0), (28.0, 122.0)] {
            let r = Rect::new(bx, foot - bh, bw, bh);
            p.shape(r, [3.0, 3.0, 0.0, 0.0], t.raised, 255);
            let inner = Rect::new(bx + 2.0, r.y + 2.0, bw - 4.0, bh - 2.0);
            p.shape(inner, [2.0, 2.0, 0.0, 0.0], t.back, 255);
            bx += bw + 6.0;
        }
        p.rect(Rect::new(x, foot, w, 6.0), t.raised);
        foot + 6.0
    }

    fn add(&mut self, p: &mut Painter, v: &View) -> f64 {
        let t = v.t;
        let (x, w) = v.column();
        let mut y = v.safe.t.max(20.0) + 84.0 - self.scroll;
        y = self.shelf(p, v, x, y, w);
        let text = "The app comes without games. Copy yours into its folder and they show up in the library.";
        y = p.para(text, x, y + 22.0, w, 17.0, Face::Sans, t.text) + 14.0;
        for (i, (a, b)) in [
            (
                "Open the bsxx-rs folder",
                "In the Files app, under On My iPhone or iPad. A computer sees it too, through Finder or iTunes.",
            ),
            (
                "Copy a game in",
                "The whole game folder, or its .iso disc image.",
            ),
            ("Come back here", "New games are added by themselves."),
        ]
        .into_iter()
        .enumerate()
        {
            p.disc((x + 16.0, y + 16.0), 16.0, t.raised);
            let n = (i + 1).to_string();
            p.text_mid(&n, x + 16.0, y + 22.0, 16.0, Face::Bold, t.text);
            p.text(a, x + 46.0, y + 16.0, 16.0, Face::Bold, t.text);
            y = p.para(b, x + 46.0, y + 22.0, w - 46.0, 15.0, Face::Sans, t.dim) + 16.0;
        }
        if self.can_open_files {
            let at = (v.h - v.safe.b.max(20.0) - 62.0 - self.scroll).max(y + 8.0);
            let b = Rect::new(x, at, w, 52.0);
            button(p, b, "Open Files", Some(Icon::Folder), t.main, t.on_main);
            self.hit(b, Tap::Files);
            y = at + 52.0;
        }
        self.heading(p, v, "Add games", true);
        y + v.safe.b + 16.0
    }

    fn access(&mut self, p: &mut Painter, v: &View) -> f64 {
        let t = v.t;
        let (x, w) = v.column();
        let mut y = v.safe.t.max(20.0) + 24.0 - self.scroll;
        if v.h > 520.0 {
            y = self.shelf(p, v, x, y + 28.0, w) + 24.0;
        }
        let title = "Let the app reach your games";
        y = p.para(title, x, y, w, 28.0, Face::Bold, t.text) + 10.0;
        let text = "Your games stay where they are on this device. The app reads them there and writes saves next to them.";
        y = p.para(text, x, y, w, 17.0, Face::Sans, t.text) + 10.0;
        let text = "Android calls this “All files access”. On the next page, turn it on for bsxx-rs, then go back.";
        y = p.para(text, x, y, w, 16.0, Face::Sans, t.dim);
        let at = (v.h - v.safe.b.max(20.0) - 72.0 - self.scroll).max(y + 16.0);
        let b = Rect::new(x, at, w, 52.0);
        button(p, b, "Open Android settings", None, t.main, t.on_main);
        self.hit(b, Tap::Access);
        at + 52.0 + v.safe.b.max(20.0)
    }

    fn browse(&mut self, p: &mut Painter, v: &View, dir: &Path) -> f64 {
        let t = v.t;
        let (x, w) = v.column();
        if self.listing.as_ref().is_none_or(|(d, _)| d != dir) {
            let mut list: Vec<(PathBuf, bool)> = library::children(dir)
                .into_iter()
                .filter_map(|c| {
                    let game = crate::load::is_game(&c);
                    (game || c.is_dir()).then_some((c, game))
                })
                .collect();
            list.sort_by_key(|(_, game)| !game);
            self.listing = Some((dir.to_path_buf(), list));
        }
        let list = self
            .listing
            .as_ref()
            .map(|l| l.1.clone())
            .unwrap_or_default();
        let head = v.safe.t.max(20.0) + 56.0;
        let foot = 52.0 + 16.0 + v.safe.b.max(16.0) + if v.h > 500.0 { 40.0 } else { 0.0 };
        let mut y = head + 44.0 - self.scroll;
        for (path, game) in &list {
            let row = Rect::new(x, y, w, 64.0);
            y += 64.0;
            // Games are only shown; folders open.
            let tap = if *game {
                Tap::Nothing
            } else {
                Tap::Go(Page::Browse(path.clone()))
            };
            self.hit(row, tap);
            if !p.visible(row) {
                continue;
            }
            let image = path.is_file();
            let (icon, note, face, c) = match (game, image) {
                (true, true) => (Icon::Disc, "Disc image", Face::Bold, t.accent),
                (true, false) => (Icon::Play, "Game", Face::Bold, t.accent),
                _ => (Icon::Folder, "Folder", Face::Sans, t.dim),
            };
            p.icon(icon, (x + 12.0, row.y + 32.0), 24.0, c);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = p.fit(&name, w - 76.0, 16.0, face);
            p.text(&name, x + 40.0, row.y + 28.0, 16.0, face, t.text);
            p.text(note, x + 40.0, row.y + 49.0, 14.0, Face::Sans, t.dim);
            if !game {
                p.icon(Icon::Next, (x + w - 10.0, row.y + 32.0), 20.0, t.dim);
            }
            p.rect(Rect::new(x, row.y + 63.0, w, 1.0), t.line);
        }
        if list.is_empty() {
            let text = "No folders here.";
            p.text(text, x, y + 28.0, 16.0, Face::Sans, t.dim);
            y += 40.0;
        }
        // The path: a tap goes to the folder above.
        let can_back = *dir != self.start || self.store.games.is_some();
        self.heading(p, v, "Choose the games folder", can_back);
        p.rect(Rect::new(0.0, head, v.w, 40.0), t.back);
        self.hit(Rect::new(0.0, head, v.w, 40.0), Tap::Nothing);
        let mut at = x;
        let rel = dir.strip_prefix(&self.start).unwrap_or(dir);
        let mut full = self.start.clone();
        let mut crumbs = vec![("Internal storage".to_string(), full.clone())];
        for c in rel.components() {
            full.push(c);
            crumbs.push((c.as_os_str().to_string_lossy().into_owned(), full.clone()));
        }
        // The last three fit; a long name is cut.
        let skip = crumbs.len().saturating_sub(3);
        let n = crumbs.len();
        for (i, (name, to)) in crumbs.into_iter().enumerate().skip(skip) {
            if i > skip {
                p.icon(Icon::Next, (at + 10.0, head + 19.0), 14.0, t.dim);
                at += 20.0;
            }
            let last = i + 1 == n;
            let (face, c) = if last {
                (Face::Bold, t.text)
            } else {
                (Face::Sans, t.dim)
            };
            let name = p.fit(&name, (w / 2.6).min(x + w - at), 15.0, face);
            let tw = p.text(&name, at, head + 24.0, 15.0, face, c);
            if !last {
                self.hit(
                    Rect::new(at, head - 4.0, tw, 48.0),
                    Tap::Go(Page::Browse(to)),
                );
            }
            at += tw;
        }
        let bar = Rect::new(0.0, v.h - foot, v.w, foot);
        p.rect(bar, t.panel);
        self.hit(bar, Tap::Nothing);
        let games = list.iter().filter(|(_, g)| *g).count();
        let note = match games {
            0 => "Folders inside this one are searched too.".to_string(),
            1 => "1 game here. Folders inside are searched too.".to_string(),
            n => format!("{n} games here. Folders inside are searched too."),
        };
        let mut by = bar.y + 16.0;
        if v.h > 500.0 {
            let note = p.fit(&note, w, 15.0, Face::Sans);
            p.text(&note, x, by + 16.0, 15.0, Face::Sans, t.text);
            by += 36.0;
        }
        let b = Rect::new(x, by, w, 52.0);
        button(p, b, "Use this folder", None, t.main, t.on_main);
        self.hit(b, Tap::UseFolder(dir.to_path_buf()));
        y + foot + 8.0
    }

    fn settings(&mut self, p: &mut Painter, v: &View) -> f64 {
        let t = v.t;
        let (x, w) = v.column();
        let o = self.store.settings.clone();
        let look = match o.look {
            Look::System => "Same as system",
            Look::Light => "Light",
            Look::Dark => "Dark",
        };
        let covers = if o.screens { "Title screens" } else { "Titles" };
        let font = match self.font_name() {
            f if f.is_empty() => "System".to_string(),
            f => f,
        };
        let hidden = self.store.hidden();
        let folder = match (&self.store.games, self.fixed) {
            (_, true) => "bsxx-rs".to_string(),
            (Some(g), _) => g
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            (None, _) => "None".into(),
        };
        let fonts = if self.fonts.is_empty() {
            "Font files go into “fonts” in the games folder"
        } else {
            "Goes before the font a game names"
        };
        enum Value {
            On(bool),
            Text(String),
        }
        use Value::{On, Text};
        let set = |i| Some(Tap::Set(i));
        let to_folder = Some(Tap::Go(self.add_page()));
        let mut library = vec![
            (
                "Covers",
                "The title alone, or the game’s title screen once you have played it",
                Text(covers.into()),
                set(Item::Covers),
            ),
            ("Look", "", Text(look.into()), set(Item::Look)),
        ];
        if hidden > 0 {
            library.push((
                "Show hidden games",
                "",
                Text(hidden.to_string()),
                set(Item::Hidden),
            ));
        }
        let groups = [
            (
                "While playing",
                vec![
                    (
                        "Buttons beside the game",
                        "Gestures keep working when this is off",
                        On(o.buttons),
                        set(Item::Buttons),
                    ),
                    (
                        "Swap sides",
                        "Skip and auto under the left thumb",
                        On(o.swap),
                        set(Item::Swap),
                    ),
                    ("Button names", "", On(o.names), set(Item::Names)),
                ],
            ),
            ("Library", library),
            (
                "Games",
                vec![
                    ("Games folder", "", Text(folder), to_folder),
                    (
                        "Text font",
                        fonts,
                        Text(font),
                        (!self.fonts.is_empty()).then_some(Tap::Set(Item::Font)),
                    ),
                ],
            ),
        ];
        let mut y = v.safe.t.max(20.0) + 60.0 - self.scroll;
        for (title, rows) in groups {
            p.text(title, x, y + 28.0, 16.0, Face::Bold, t.text);
            y += 40.0;
            // Heights first: the box is drawn under its rows.
            let inner = w - 32.0;
            let laid: Vec<_> = rows
                .into_iter()
                .map(|(name, sub, value, tap)| {
                    let vw = match &value {
                        On(_) => 50.0,
                        Text(s) => p.measure(s, 15.0, Face::Sans).min(inner * 0.45),
                    };
                    let lines = if sub.is_empty() {
                        Vec::new()
                    } else {
                        p.wrap(sub, inner - vw - 16.0, 14.0, Face::Sans)
                    };
                    let h = (32.0 + 20.0 * lines.len() as f64 + 10.0).max(56.0);
                    (name, lines, value, tap, vw, h)
                })
                .collect();
            let all: f64 = laid.iter().map(|r| r.5).sum();
            p.round(Rect::new(x, y, w, all), 14.0, t.panel);
            for (i, (name, lines, value, tap, vw, h)) in laid.into_iter().enumerate() {
                if i > 0 {
                    p.rect(Rect::new(x + 16.0, y, inner, 1.0), t.line);
                }
                let text = 18.0 + 20.0 * lines.len() as f64;
                let ty = y + (h - text) / 2.0 + 14.0;
                p.text(name, x + 16.0, ty, 16.0, Face::Sans, t.text);
                for (k, l) in lines.iter().enumerate() {
                    let ly = ty + 20.0 * (k + 1) as f64;
                    p.text(l, x + 16.0, ly, 14.0, Face::Sans, t.dim);
                }
                let right = x + w - 16.0;
                match value {
                    On(on) => {
                        let r = Rect::new(right - 50.0, y + h / 2.0 - 15.0, 50.0, 30.0);
                        p.round(r, 15.0, if on { t.accent } else { t.raised });
                        let (kx, c) = if on {
                            (r.x + 35.0, if t.back == DARK.back { INK } else { 0xFFFFFF })
                        } else {
                            (r.x + 15.0, t.dim)
                        };
                        p.disc((kx, r.y + 15.0), 12.0, c);
                    }
                    Text(s) => {
                        let s = p.fit(&s, vw + 1.0, 15.0, Face::Sans);
                        let sw = p.measure(&s, 15.0, Face::Sans);
                        let ly = y + h / 2.0 + 5.0;
                        p.text(&s, right - sw, ly, 15.0, Face::Sans, t.dim);
                    }
                }
                if let Some(tap) = tap {
                    self.hit(Rect::new(x, y, w, h), tap);
                }
                y += h;
            }
        }
        let text = format!(
            "bsxx-rs {}. Saves stay in each game’s own save folder.",
            env!("CARGO_PKG_VERSION")
        );
        y = p.para(&text, x, y + 16.0, w, 14.0, Face::Sans, t.dim);
        self.heading(p, v, "Settings", true);
        y + v.safe.b + 16.0
    }

    fn sheet(&mut self, p: &mut Painter, v: &View, n: &Notice) {
        let t = v.t;
        let (x, w) = v.column();
        p.shade(Rect::new(0.0, 0.0, v.w, v.h), 0x08060C, 166);
        self.hits.clear();
        self.hit(Rect::new(0.0, 0.0, v.w, v.h), Tap::Nothing);
        let (cw, ch) = (72.0, 96.0);
        let tw = w - cw - 16.0;
        let title = p.wrap(&n.title, tw, 21.0, Face::Bold);
        let mut text = p.wrap(&n.text, w, 16.0, Face::Sans);
        let most = ((v.h - 250.0 - v.safe.b) / 23.0).clamp(1.0, 8.0) as usize;
        if text.len() > most {
            text.truncate(most);
            if let Some(l) = text.last_mut() {
                l.push('…');
            }
        }
        let foot = v.safe.b.max(20.0);
        let h = 24.0 + ch + 14.0 + 23.0 * text.len() as f64 + 20.0 + 52.0 + foot;
        let y = v.h - h;
        let (bx, bw) = if v.w > 600.0 {
            (x - 20.0, w + 40.0)
        } else {
            (0.0, v.w)
        };
        p.shape(
            Rect::new(bx, y, bw, h),
            [22.0, 22.0, 0.0, 0.0],
            t.panel,
            255,
        );
        let (back, ink) = cover_colour(&n.game);
        let c = Rect::new(x, y + 24.0, cw, ch);
        p.round(c, 4.0, back);
        let area = Rect::new(c.x + 6.0, c.y + 6.0, cw - 12.0, ch - 12.0);
        cover_title(p, &n.game, area, 24.0, ink);
        let mut ty = y + 24.0 + 40.0;
        for l in &title {
            p.text(l, x + cw + 16.0, ty, 21.0, Face::Bold, t.text);
            ty += 28.0;
        }
        let name = p.fit(&n.game, tw, 15.0, Face::Sans);
        p.text(&name, x + cw + 16.0, ty - 2.0, 15.0, Face::Sans, t.dim);
        let mut ty = c.y + ch + 14.0;
        for l in &text {
            p.text(l, x, ty + 17.0, 16.0, Face::Sans, t.text);
            ty += 23.0;
        }
        ty += 20.0;
        let half = (w - 10.0) / 2.0;
        let a = Rect::new(x, ty, half, 52.0);
        let b = Rect::new(x + half + 10.0, ty, half, 52.0);
        button(p, a, "Copy details", None, t.raised, t.text);
        button(p, b, "OK", None, t.main, t.on_main);
        let all = format!("{}: {}\n{}", n.game, n.title, n.text);
        self.hit(a, Tap::Copy(all));
        self.hit(b, Tap::Dismiss);
    }
}

/// The window a page is drawn in.
struct View {
    w: f64,
    h: f64,
    safe: Safe,
    t: Theme,
}

impl View {
    /// The column of text pages: x and width.
    fn column(&self) -> (f64, f64) {
        let (l, r) = (self.safe.l.max(8.0) + 12.0, self.safe.r.max(8.0) + 12.0);
        let w = (self.w - l - r).min(640.0);
        (l + (self.w - l - r - w) / 2.0, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::paint::Fonts;

    fn shell(dir: &Path) -> Shell {
        let _ = std::fs::remove_dir_all(dir);
        for n in ["A", "B", "Deep/C"] {
            let d = dir.join("games").join(n);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("bsxx.dat"), b"x").unwrap();
        }
        let store = Store::open(Some(dir.join("state.txt")), None);
        let painter = Painter::new(Fonts::load(None));
        Shell::new(store, dir.to_path_buf(), false, painter)
    }

    fn wait(s: &mut Shell) {
        while s.poll() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Taps the middle of what does `want`.
    fn press(s: &mut Shell, want: impl Fn(&Tap) -> bool) -> Out {
        s.draw((390, 844), 1.0, Safe::default());
        let r = s.hits.iter().rev().find(|(_, t)| want(t)).unwrap().0;
        s.tap(r.centre())
    }

    #[test]
    fn from_the_first_start_to_a_game() {
        let dir = std::env::temp_dir().join(format!("bsxx-shell-test-{}", std::process::id()));
        let mut s = shell(&dir);
        s.arrive(false);
        assert_eq!(s.page, Page::Access);
        assert_eq!(press(&mut s, |t| *t == Tap::Access), Out::AskAccess);
        // Access given: the folder is chosen next.
        s.arrive(true);
        assert_eq!(s.page, Page::Browse(dir.clone()));
        let games = dir.join("games");
        let to = Tap::Go(Page::Browse(games.clone()));
        press(&mut s, |t| *t == to);
        assert_eq!(s.page, Page::Browse(games.clone()));
        press(&mut s, |t| matches!(t, Tap::UseFolder(_)));
        assert_eq!(s.page, Page::Library);
        wait(&mut s);
        assert_eq!(s.games.len(), 3);
        // A game's page, and playing it without a save.
        let a = games.join("A");
        press(&mut s, |t| *t == Tap::Go(Page::Game(a.clone())));
        assert_eq!(s.page, Page::Game(a.clone()));
        let out = press(&mut s, |t| matches!(t, Tap::Play(..)));
        assert_eq!(out, Out::Play(a.clone(), None));
        s.played(&a, &[1; 32]);
        assert!(s.back());
        assert_eq!(s.page, Page::Library);
        assert!(!s.back());
        // It is remembered.
        let again = Store::open(Some(dir.join("state.txt")), None);
        assert_eq!(again.games, Some(games));
        assert_eq!(again.list(&[]).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_message_takes_every_tap_and_lists_stop_at_their_ends() {
        let dir = std::env::temp_dir().join(format!("bsxx-sheet-test-{}", std::process::id()));
        let mut s = shell(&dir);
        s.page = Page::Settings;
        s.draw((640, 360), 1.0, Safe::default());
        s.scroll_by(-10_000.0);
        assert_eq!(s.scroll, s.most);
        assert!(s.most > 0.0);
        s.fling(3000.0);
        let mut steps = 0;
        while s.run_on(0.016) {
            steps += 1;
            assert!(steps < 1000);
        }
        s.scroll_by(10_000.0);
        assert_eq!(s.scroll, 0.0);
        s.notice = Some(Notice {
            title: "T".into(),
            game: "A".into(),
            text: "why".into(),
        });
        let before = s.store.settings.clone();
        s.draw((640, 360), 1.0, Safe::default());
        for x in 0..32 {
            assert_eq!(s.tap((f64::from(x) * 20.0, 100.0)), Out::None);
        }
        assert_eq!(s.store.settings, before);
        assert!(s.back());
        assert_eq!((s.notice.clone(), s.page.clone()), (None, Page::Settings));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_subtitle_stays_off_the_cover() {
        assert_eq!(columns("館 ～官能～"), ["館"]);
        assert_eq!(columns("BISHOP 放課後2"), ["放課後2"]);
        assert_eq!(columns("一二三四五六七").len(), 2);
    }
}
