//! The game list of the mobile app: a folder browser that marks the
//! folders (and disc images) that hold a game. It draws itself into an RGBA
//! buffer of the window's size.

use crate::load;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use bsxx_runtime::windows::text::FontFile;
use std::path::{Path, PathBuf};

/// Row height and text size, in logical pixels.
const ROW: f64 = 60.0;
const TEXT: f64 = 24.0;
const SMALL: f64 = 17.0;
/// Side margin, wide enough to clear a notch in landscape.
const MARGIN: f64 = 52.0;
/// How many games the list remembers.
const RECENT: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Up,
    Folder,
    Game,
    /// The row that asks the system for file access.
    Access,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}

/// What a tap asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    None,
    Play(PathBuf),
    Access,
}

pub struct Picker {
    /// The highest folder the list may show (the app's own folder on iOS);
    /// None to go up freely.
    top: Option<PathBuf>,
    /// The first folder; the recent games are listed there.
    home: PathBuf,
    pub dir: PathBuf,
    entries: Vec<Entry>,
    recent: Vec<PathBuf>,
    /// Where the last folder and the recent games are kept.
    state: Option<PathBuf>,
    /// The text under the title: a hint or the last error.
    pub note: String,
    /// The row text that asks for access, when access is missing.
    pub access: Option<String>,
    font: Option<FontFile>,
    scroll: f64,
    pub dirty: bool,
}

impl Picker {
    /// A list starting at the folder kept in `state`, else at `start`.
    pub fn new(
        start: PathBuf,
        top: Option<PathBuf>,
        state: Option<PathBuf>,
        font: Option<FontFile>,
    ) -> Picker {
        let mut p = Picker {
            top,
            home: start.clone(),
            dir: start,
            entries: Vec::new(),
            recent: Vec::new(),
            state,
            note: String::new(),
            access: None,
            font,
            scroll: 0.0,
            dirty: true,
        };
        if let Some(text) = p
            .state
            .as_ref()
            .and_then(|s| std::fs::read_to_string(s).ok())
        {
            for line in text.lines() {
                match line.split_once('\t') {
                    Some(("dir", d)) if Path::new(d).is_dir() && p.allowed(Path::new(d)) => {
                        p.dir = PathBuf::from(d)
                    }
                    Some(("recent", g)) if p.recent.len() < RECENT => {
                        p.recent.push(PathBuf::from(g))
                    }
                    _ => {}
                }
            }
        }
        p.refresh();
        p
    }

    fn allowed(&self, d: &Path) -> bool {
        self.top.as_ref().is_none_or(|t| d.starts_with(t))
    }

    fn save_state(&self) {
        let Some(path) = &self.state else { return };
        let mut text = format!("dir\t{}\n", self.dir.display());
        for g in &self.recent {
            text.push_str(&format!("recent\t{}\n", g.display()));
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, text);
    }

    /// Reads the folder again.
    pub fn refresh(&mut self) {
        self.entries.clear();
        self.scroll = 0.0;
        self.dirty = true;
        if let Some(text) = &self.access {
            self.entries.push(Entry {
                name: text.clone(),
                path: PathBuf::new(),
                kind: Kind::Access,
            });
        }
        let at_top = self.top.as_ref() == Some(&self.dir);
        if !at_top {
            if let Some(up) = self.dir.parent() {
                self.entries.push(Entry {
                    name: "..".into(),
                    path: up.to_path_buf(),
                    kind: Kind::Up,
                });
            }
        }
        if self.dir == self.home {
            for g in &self.recent {
                if g.exists() && g.parent() != Some(self.dir.as_path()) {
                    self.entries.push(Entry {
                        name: format!("{}  ({})", crate::saves::game_name(g), g.display()),
                        path: g.clone(),
                        kind: Kind::Game,
                    });
                }
            }
        }
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                let mut list: Vec<Entry> = rd
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') {
                            return None;
                        }
                        let path = e.path();
                        let kind = if load::is_game(&path) {
                            Kind::Game
                        } else if path.is_dir() {
                            Kind::Folder
                        } else {
                            return None;
                        };
                        Some(Entry { name, path, kind })
                    })
                    .collect();
                list.sort_by_key(|e| e.name.to_lowercase());
                if list.is_empty() {
                    self.note =
                        "No folders here. A game folder holds bsxx.dat; a disc image ends in .iso."
                            .into();
                } else {
                    self.note = "Tap a game (green) to play, a folder to open it.".into();
                }
                self.entries.extend(list);
            }
            Err(e) => self.note = format!("Cannot read this folder: {e}"),
        }
        self.save_state();
    }

    /// Goes up one folder; false at the top.
    pub fn back(&mut self) -> bool {
        match self.dir.parent() {
            Some(up) if self.allowed(up) && self.top.as_ref() != Some(&self.dir) => {
                self.dir = up.to_path_buf();
                self.refresh();
                true
            }
            _ => false,
        }
    }

    /// Remembers a game that was started, first in the recent list.
    pub fn played(&mut self, game: &Path) {
        self.recent.retain(|g| g != game);
        self.recent.insert(0, game.to_path_buf());
        self.recent.truncate(RECENT);
        self.save_state();
    }

    fn header(scale: f64) -> f64 {
        (ROW * 1.6 * scale).round()
    }

    /// Scrolls the list by a finger movement (window pixels, down positive).
    pub fn scroll_by(&mut self, dy: f64, win: (u32, u32), scale: f64) {
        let rows = self.entries.len() as f64 * ROW * scale;
        let view = f64::from(win.1) - Self::header(scale);
        let max = (rows - view).max(0.0);
        let s = (self.scroll - dy).clamp(0.0, max);
        if s != self.scroll {
            self.scroll = s;
            self.dirty = true;
        }
    }

    /// A tap at window pixel `p`.
    pub fn tap(&mut self, p: (f64, f64), scale: f64) -> Pick {
        let head = Self::header(scale);
        if p.1 < head {
            return Pick::None;
        }
        let i = ((p.1 - head + self.scroll) / (ROW * scale)).floor();
        let Some(e) = (i >= 0.0)
            .then(|| self.entries.get(i as usize))
            .flatten()
            .cloned()
        else {
            return Pick::None;
        };
        match e.kind {
            Kind::Access => Pick::Access,
            Kind::Game => Pick::Play(e.path),
            Kind::Up => {
                self.back();
                Pick::None
            }
            Kind::Folder => {
                self.dir = e.path;
                self.refresh();
                Pick::None
            }
        }
    }

    /// Draws the list into an RGBA buffer of `win` pixels.
    pub fn draw(&mut self, win: (u32, u32), scale: f64) -> Vec<u8> {
        self.dirty = false;
        let (w, h) = (win.0 as usize, win.1 as usize);
        let mut c = Canvas {
            px: vec![0; w * h * 4],
            w,
            h,
        };
        c.fill(0, 0, w, h, [24, 24, 30]);
        let font = self
            .font
            .as_ref()
            .and_then(|f| FontRef::try_from_slice_and_index(&f.data, f.index).ok());
        let head = Self::header(scale) as usize;
        let margin = MARGIN * scale;
        let row = ROW * scale;
        // The rows, under the header.
        for (i, e) in self.entries.iter().enumerate() {
            let y0 = head as f64 + i as f64 * row - self.scroll;
            if y0 + row < head as f64 || y0 > h as f64 {
                continue;
            }
            let color = match e.kind {
                Kind::Game => [34, 70, 44],
                Kind::Access => [90, 60, 20],
                _ => [32, 32, 40],
            };
            let top = (y0.max(head as f64)) as usize;
            let bottom = ((y0 + row - 2.0 * scale).max(0.0) as usize).min(h);
            if bottom > top {
                c.fill(0, top, w, bottom - top, color);
            }
            let label = match e.kind {
                Kind::Up => "..  (up)".to_string(),
                Kind::Folder => format!("{}/", e.name),
                Kind::Game => format!("▶ {}", e.name),
                Kind::Access => e.name.clone(),
            };
            if let Some(f) = &font {
                c.text(
                    f,
                    &label,
                    margin,
                    y0 + row * 0.5 + TEXT * scale * 0.35,
                    TEXT * scale,
                    [235, 235, 235],
                    head,
                );
            }
        }
        // The header, drawn last so scrolled rows go under it.
        c.fill(0, 0, w, head, [44, 44, 60]);
        if let Some(f) = &font {
            let title = format!("bsxx-rs · {}", self.dir.display());
            c.text(
                f,
                &title,
                margin,
                ROW * 0.62 * scale,
                TEXT * scale,
                [255, 255, 255],
                0,
            );
            c.text(
                f,
                &self.note,
                margin,
                ROW * 1.25 * scale,
                SMALL * scale,
                [200, 200, 210],
                0,
            );
        }
        c.px
    }
}

struct Canvas {
    px: Vec<u8>,
    w: usize,
    h: usize,
}

impl Canvas {
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                let i = (yy * self.w + xx) * 4;
                self.px[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }

    /// One line of text with its baseline at `y`, clipped above `clip_top`
    /// and at the right edge.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        font: &FontRef,
        s: &str,
        x: f64,
        y: f64,
        size: f64,
        rgb: [u8; 3],
        clip_top: usize,
    ) {
        let sf = font.as_scaled(PxScale::from(size as f32));
        let mut pen = x as f32;
        let mut prev = None;
        for ch in s.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                pen += sf.kern(p, id);
            }
            prev = Some(id);
            let g = id.with_scale_and_position(sf.scale(), ab_glyph::point(pen, y as f32));
            pen += sf.h_advance(id);
            if pen as usize >= self.w {
                break;
            }
            let Some(o) = font.outline_glyph(g) else {
                continue;
            };
            let b = o.px_bounds();
            o.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                if px < 0 || py < clip_top as i64 || px >= self.w as i64 || py >= self.h as i64 {
                    return;
                }
                let i = (py as usize * self.w + px as usize) * 4;
                let a = cov.clamp(0.0, 1.0);
                for (d, s) in self.px[i..i + 3].iter_mut().zip(rgb) {
                    let v = f32::from(*d);
                    *d = (v + (f32::from(s) - v) * a) as u8;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_games_and_folders_and_keeps_the_place() {
        let base = std::env::temp_dir().join(format!("bsxx-picker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("games/A")).unwrap();
        std::fs::write(base.join("games/A/bsxx.dat"), b"x").unwrap();
        std::fs::create_dir_all(base.join("games/other")).unwrap();
        std::fs::create_dir_all(base.join("games/Setup/Files")).unwrap();
        std::fs::write(base.join("games/Setup/INSTALL.DAT"), b"x").unwrap();
        std::fs::write(base.join("games/Setup/Files/BSXX.DAT"), b"x").unwrap();
        std::fs::write(base.join("games/notes.txt"), b"x").unwrap();
        let state = base.join("state.txt");

        let mut p = Picker::new(base.clone(), Some(base.clone()), Some(state.clone()), None);
        // At the top there is no way up.
        assert!(p.entries.iter().all(|e| e.kind != Kind::Up));
        assert!(!p.back());
        assert_eq!(p.tap((0.0, 0.0), 1.0), Pick::None);
        // Row 0 is `games`.
        let head = Picker::header(1.0);
        assert_eq!(p.tap((10.0, head + 5.0), 1.0), Pick::None);
        assert_eq!(p.dir, base.join("games"));
        let kinds: Vec<_> = p
            .entries
            .iter()
            .map(|e| (e.name.clone(), e.kind.clone()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("..".to_string(), Kind::Up),
                ("A".to_string(), Kind::Game),
                ("other".to_string(), Kind::Folder),
                ("Setup".to_string(), Kind::Game)
            ]
        );
        assert_eq!(
            p.tap((10.0, head + ROW + 5.0), 1.0),
            Pick::Play(base.join("games/A"))
        );
        p.played(&base.join("games/A"));
        let px = p.draw((64, 48), 1.0);
        assert_eq!(px.len(), 64 * 48 * 4);

        // A new list starts where the last one was.
        let q = Picker::new(base.clone(), Some(base.clone()), Some(state), None);
        assert_eq!(q.dir, base.join("games"));
        assert_eq!(q.recent, vec![base.join("games/A")]);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
