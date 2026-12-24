//! What the app draws over a running game: finger-size buttons in the bars
//! beside the picture, the menu, and the touch help.

use super::icons::Icon;
use super::paint::{Face, Painter, Rect};
use super::{button, Safe, DARK};
use crate::view::Letterbox;
use bsxx_runtime::screens::{Input, KeyCode};
use bsxx_runtime::session::Session;

/// The least width of a side bar, and height of a bottom bar, that holds
/// the buttons.
const SIDE: f64 = 72.0;
const BOTTOM: f64 = 80.0;
/// How long "Saved" shows, in milliseconds.
pub const SAVED_MS: u64 = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Menu,
    Hide,
    QuickSave,
    Log,
    Voice,
    Auto,
    Skip,
    // In the menu only.
    Save,
    Load,
    QuickLoad,
    Config,
    Status,
    Dress,
    Resume,
    Leave,
    Help,
    /// The panel between its buttons.
    Nothing,
}

impl Key {
    /// The game menu's key for the button.
    fn command(self) -> Option<&'static str> {
        Some(match self {
            Key::QuickSave => "quick save",
            Key::QuickLoad => "quick load",
            Key::Log => "log",
            Key::Voice => "voice",
            Key::Auto => "auto ex",
            Key::Skip => "skip",
            Key::Save => "save",
            Key::Load => "load",
            Key::Config => "config",
            Key::Status => "status",
            Key::Dress => "dress",
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    None,
    Menu,
    Help,
}

/// Where the game picture and the buttons go.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The picture in logical pixels.
    pub picture: Rect,
    /// The buttons' circles, and whether names fit under them.
    pub keys: Vec<(Key, Rect)>,
    pub names: bool,
}

/// Settings and window that the places depend on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub w: f64,
    pub h: f64,
    pub safe: Safe,
    pub game: (u32, u32),
    pub buttons: bool,
    pub swap: bool,
    pub names: bool,
}

const LEFT: ([Key; 1], [Key; 2]) = ([Key::Menu], [Key::Hide, Key::QuickSave]);
const RIGHT: ([Key; 2], [Key; 2]) = ([Key::Log, Key::Voice], [Key::Auto, Key::Skip]);

/// Puts the buttons in the bars the picture leaves. When there are none
/// wide enough, the picture gives up a little: it is never covered.
pub fn place(f: &Frame) -> Place {
    let ratio = f64::from(f.game.0.max(1)) / f64::from(f.game.1.max(1));
    let whole = f.w.min(f.h * ratio);
    let centred = |w: f64, h: f64| {
        let ph = w / ratio;
        Rect::new((f.w - w) / 2.0, (h - ph) / 2.0, w, ph)
    };
    if !f.buttons {
        return Place {
            picture: centred(whole, f.h),
            keys: Vec::new(),
            names: false,
        };
    }
    let foot = BOTTOM + f.safe.b;
    let side = (f.w - 2.0 * SIDE).min(f.h * ratio);
    let under = f.w.min((f.h - foot) * ratio);
    if under > side {
        // A strip below the picture (tablets with a wide game).
        let picture = centred(under, f.h - foot);
        let d = 48.0;
        let y = f.h - foot + 6.0;
        let step = 72.0;
        let mut keys = Vec::new();
        let (a, b) = (
            [Key::Menu, Key::Hide, Key::QuickSave],
            [Key::Log, Key::Voice, Key::Auto, Key::Skip],
        );
        for (i, k) in a.iter().enumerate() {
            let x = f.safe.l + 16.0 + i as f64 * step;
            keys.push((*k, Rect::new(x, y, d, d)));
        }
        for (i, k) in b.iter().rev().enumerate() {
            let x = f.w - f.safe.r - 16.0 - d - i as f64 * step;
            keys.push((*k, Rect::new(x, y, d, d)));
        }
        if f.swap {
            mirror(&mut keys, f.w);
        }
        return Place {
            picture,
            keys,
            names: f.names,
        };
    }
    let picture = centred(side, f.h);
    let bar = picture.x;
    let edge = f.safe.l.max(f.safe.r);
    // The notch takes the middle of a bar. Beside it there is room for the
    // buttons in a wide bar; in a narrow one they are smaller and stay in
    // the corners, above and below it.
    let beside = bar - edge >= 58.0;
    let tall = f.h >= 344.0;
    let (d, step, pad) = match (beside, tall) {
        (true, true) => (52.0, 81.0, (f.h * 0.05).clamp(10.0, 40.0)),
        (true, false) => (50.0, 56.0, 10.0),
        _ => (48.0, 54.0, 14.0),
    };
    let names = f.names && beside && tall;
    let cx = if beside {
        (bar / 2.0).max(edge + 29.0)
    } else {
        bar / 2.0
    };
    let foot = pad.max(f.safe.b.min(14.0)) + if names { 19.0 } else { 0.0 };
    let mut keys = Vec::new();
    let mut column = |cx: f64, top: &[Key], low: &[Key]| {
        for (i, k) in top.iter().enumerate() {
            let y = pad + i as f64 * step;
            keys.push((*k, Rect::new(cx - d / 2.0, y, d, d)));
        }
        for (i, k) in low.iter().rev().enumerate() {
            let y = f.h - foot - d - i as f64 * step;
            keys.push((*k, Rect::new(cx - d / 2.0, y, d, d)));
        }
    };
    column(cx, &LEFT.0, &LEFT.1);
    column(f.w - cx, &RIGHT.0, &RIGHT.1);
    if f.swap {
        mirror(&mut keys, f.w);
    }
    Place {
        picture,
        keys,
        names,
    }
}

fn mirror(keys: &mut [(Key, Rect)], w: f64) {
    for (_, r) in keys {
        r.x = w - r.x - r.w;
    }
}

/// What the buttons show of the game's state.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub keys: Vec<(Key, bool)>,
    pub skip: bool,
    pub auto: bool,
    pub hidden: bool,
    pub screen: bool,
    pub saved: bool,
}

const MENU: [(Key, Icon, &str); 8] = [
    (Key::Save, Icon::Save, "Save"),
    (Key::Load, Icon::Folder, "Load"),
    (Key::QuickLoad, Icon::Load, "Quick load"),
    (Key::Config, Icon::Settings, "Game settings"),
    (Key::Status, Icon::Status, "Status"),
    (Key::Dress, Icon::Outfit, "Outfits"),
    (Key::Voice, Icon::Voice, "Replay voice"),
    (Key::Log, Icon::Log, "Backlog"),
];

/// What a tap asks the app for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    None,
    Leave,
    /// The touch help was read.
    Helped,
}

pub struct Overlay {
    pub panel: Panel,
    pub title: String,
    painter: Painter,
    /// "Back to library" was pressed once.
    leaving: bool,
    /// Milliseconds "Saved" still shows.
    saved: u64,
    hits: Vec<(Rect, Key)>,
    drawn: Option<(Frame, Look, Panel, bool, f64)>,
    place: Option<Place>,
}

impl Overlay {
    pub fn new(painter: Painter, title: String, help: bool) -> Overlay {
        Overlay {
            panel: if help { Panel::Help } else { Panel::None },
            title,
            painter,
            leaving: false,
            saved: 0,
            hits: Vec::new(),
            drawn: None,
            place: None,
        }
    }

    /// Gives the painter back, with its fonts and drawn glyphs.
    pub fn into_painter(self) -> Painter {
        self.painter
    }

    /// The game waits while a panel is open.
    pub fn holds(&self) -> bool {
        self.panel != Panel::None
    }

    pub fn pass(&mut self, ms: u64) {
        self.saved = self.saved.saturating_sub(ms);
    }

    /// The picture's place in window pixels.
    pub fn letterbox(&self, scale: f64) -> Option<Letterbox> {
        let r = self.place.as_ref()?.picture;
        Some(Letterbox {
            x: r.x * scale,
            y: r.y * scale,
            w: r.w * scale,
            h: r.h * scale,
        })
    }

    /// The button at a point (logical pixels). With a panel open everything
    /// belongs to it.
    pub fn at(&self, p: (f64, f64)) -> Option<Key> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.has(p))
            .map(|(_, k)| *k)
    }

    /// Whether a point is on the game picture.
    pub fn on_picture(&self, p: (f64, f64)) -> bool {
        self.place.as_ref().is_none_or(|l| l.picture.has(p))
    }

    /// Android's back button; whether a panel took it.
    pub fn back(&mut self) -> bool {
        let open = self.panel == Panel::Menu;
        if open {
            self.close();
        }
        open || self.panel == Panel::Help
    }

    fn close(&mut self) {
        self.panel = Panel::None;
        self.leaving = false;
    }

    pub fn press(&mut self, key: Key, session: &mut Session) -> Ask {
        match key {
            Key::Menu => self.panel = Panel::Menu,
            Key::Nothing => {}
            Key::Resume => self.close(),
            Key::Help => {
                self.close();
                return Ask::Helped;
            }
            Key::Leave if self.leaving => return Ask::Leave,
            Key::Leave => self.leaving = true,
            // On a screen of the game the same place goes back.
            Key::Hide if session.screen_open() => {
                let (w, h) = (session.config.width, session.config.height);
                session.input(Input::RightDown(w as i32 / 2, h as i32 / 2));
            }
            Key::Hide => session.key_down(KeyCode::Tab),
            _ => {
                let Some(cmd) = key.command() else {
                    return Ask::None;
                };
                let done = session.command(cmd);
                if done && key == Key::QuickSave {
                    self.saved = SAVED_MS;
                }
                if done && self.panel == Panel::Menu {
                    self.close();
                }
            }
        }
        Ask::None
    }

    pub fn look(&self, s: &Session) -> Look {
        let all = [
            Key::QuickSave,
            Key::Log,
            Key::Voice,
            Key::Auto,
            Key::Skip,
            Key::Save,
            Key::Load,
            Key::QuickLoad,
            Key::Config,
            Key::Status,
            Key::Dress,
        ];
        let keys = all
            .into_iter()
            .filter_map(|k| k.command().map(|c| (k, c)))
            .filter(|(_, c)| s.has_command(c))
            .map(|(k, c)| (k, s.command_usable(c)))
            .collect();
        Look {
            keys,
            skip: s.skipping(),
            auto: s.auto_on(),
            hidden: s.windows_hidden(),
            screen: s.screen_open(),
            saved: self.saved > 0,
        }
    }

    /// Draws the overlay when something it shows changed. Returns whether
    /// it did; the picture is in `pixels`.
    pub fn draw(&mut self, win: (u32, u32), scale: f64, frame: Frame, look: Look) -> bool {
        let state = Some((frame, look, self.panel, self.leaving, scale));
        if state == self.drawn
            && (self.painter.w, self.painter.h) == (win.0 as usize, win.1 as usize)
        {
            return false;
        }
        self.drawn = state;
        let Some((frame, look, ..)) = self.drawn.clone() else {
            return false;
        };
        let place = place(&frame);
        self.hits.clear();
        self.painter.begin(win, scale, None);
        for &(key, r) in &place.keys {
            self.key(key, r, place.names, &look);
        }
        self.place = Some(place);
        match self.panel {
            Panel::None => {}
            Panel::Menu => self.menu(&frame, &look),
            Panel::Help => self.help(&frame),
        }
        true
    }

    pub fn pixels(&self) -> &[u8] {
        &self.painter.px
    }

    fn key(&mut self, key: Key, r: Rect, names: bool, look: &Look) {
        let usable = look.keys.iter().find(|(k, _)| *k == key).map(|(_, u)| *u);
        if key.command().is_some() && usable.is_none() {
            return; // The game has no such button.
        }
        let (icon, name, on) = match key {
            Key::Menu => (Icon::Menu, "Menu", false),
            Key::Hide if look.screen => (Icon::Back, "Back", false),
            Key::Hide if look.hidden => (Icon::Hide, "Show", true),
            Key::Hide => (Icon::Hide, "Hide", false),
            Key::QuickSave if look.saved => (Icon::Save, "Saved", true),
            Key::QuickSave => (Icon::Save, "Quick save", false),
            Key::Log => (Icon::Log, "Backlog", false),
            Key::Voice => (Icon::Voice, "Voice", false),
            Key::Auto => (Icon::Auto, "Auto", look.auto),
            _ if look.skip => (Icon::Skip, "Stop", true),
            _ => (Icon::Skip, "Skip", false),
        };
        let p = &mut self.painter;
        let (back, ink) = if on {
            (DARK.main, super::INK)
        } else if usable == Some(false) {
            (0x15111D, 0x6B6280)
        } else {
            (DARK.panel, DARK.text)
        };
        let c = r.centre();
        p.disc(c, r.w / 2.0, back);
        p.icon(icon, c, 24.0, ink);
        if names {
            let ink = if usable == Some(false) {
                0x857B99
            } else {
                0xD6CEE2
            };
            p.text_mid(name, c.0, r.y + r.h + 15.0, 12.0, Face::Sans, ink);
        }
        // The space around a button counts, for thumbs.
        let hit = Rect::new(r.x - 6.0, r.y - 3.0, r.w + 12.0, r.h + 6.0);
        self.hits.push((hit, key));
    }

    /// Darkens the game and starts the panel's own buttons.
    fn cover(&mut self, f: &Frame, alpha: u8) {
        let all = Rect::new(0.0, 0.0, f.w, f.h);
        self.painter.shade(all, 0x08060C, alpha);
        self.hits.clear();
    }

    fn menu(&mut self, f: &Frame, look: &Look) {
        self.cover(f, 153);
        self.hits.push((Rect::new(0.0, 0.0, f.w, f.h), Key::Resume));
        let keys: Vec<_> = MENU
            .into_iter()
            .filter_map(|(k, icon, name)| {
                let usable = look.keys.iter().find(|(q, _)| *q == k)?.1;
                Some((k, icon, name, usable))
            })
            .collect();
        let h = (f.h - 28.0).min(362.0);
        let w = 460f64.min(f.w - f.safe.l - f.safe.r - 24.0);
        let x = if f.swap {
            f.w - w - f.safe.r.max(24.0)
        } else {
            f.safe.l.max(24.0)
        };
        let y = (f.h - h) / 2.0;
        let r = Rect::new(x, y, w, h);
        let p = &mut self.painter;
        p.round(r, 18.0, DARK.panel);
        let (ix, iw) = (x + 16.0, w - 32.0);
        let title = p.fit(&self.title, iw - 60.0, 21.0, Face::Serif);
        p.text(&title, ix, y + 43.0, 21.0, Face::Serif, DARK.text);
        let close = (x + w - 38.0, y + 36.0);
        p.disc(close, 22.0, DARK.raised);
        p.icon(Icon::Close, close, 22.0, DARK.text);
        // Taps on the panel between its buttons do nothing.
        self.hits.push((r, Key::Nothing));
        self.hits.push((
            Rect::new(close.0 - 24.0, close.1 - 24.0, 48.0, 48.0),
            Key::Resume,
        ));
        let (top, foot) = (y + 68.0, y + h - 14.0 - 52.0);
        let rows = keys.len().div_ceil(4).max(1);
        let ch = (((foot - top - 14.0) - 8.0 * (rows as f64 - 1.0)) / rows as f64).min(80.0);
        let cw = (iw - 24.0) / 4.0;
        for (i, (k, icon, name, usable)) in keys.into_iter().enumerate() {
            let c = Rect::new(
                ix + (i % 4) as f64 * (cw + 8.0),
                top + (i / 4) as f64 * (ch + 8.0),
                cw,
                ch,
            );
            let p = &mut self.painter;
            let (back, ink) = if usable {
                (DARK.raised, DARK.text)
            } else {
                (0x2A223B, 0x857B99)
            };
            p.round(c, 12.0, back);
            p.icon(icon, (c.x + cw / 2.0, c.y + ch / 2.0 - 12.0), 24.0, ink);
            let mut size = 14.0;
            while size > 10.0 && p.measure(name, size, Face::Sans) > cw - 8.0 {
                size -= 0.5;
            }
            let by = c.y + ch / 2.0 + 20.0;
            p.text_mid(name, c.x + cw / 2.0, by, size, Face::Sans, ink);
            if usable {
                self.hits.push((c, k));
            }
        }
        let bw = (iw - 10.0) / 2.0;
        let a = Rect::new(ix, foot, bw, 52.0);
        let b = Rect::new(ix + bw + 10.0, foot, bw, 52.0);
        let (label, back, ink) = if self.leaving {
            ("Leave without saving", 0xF2B35E, super::INK)
        } else {
            ("Back to library", DARK.raised, DARK.text)
        };
        let p = &mut self.painter;
        button(p, a, label, Some(Icon::Exit), back, ink);
        button(p, b, "Resume", Some(Icon::Play), DARK.main, DARK.on_main);
        self.hits.push((a, Key::Leave));
        self.hits.push((b, Key::Resume));
    }

    fn help(&mut self, f: &Frame) {
        self.cover(f, 184);
        let w = 580f64.min(f.w - f.safe.l - f.safe.r - 24.0);
        let h = 350f64.min(f.h - 24.0);
        let (x, y) = ((f.w - w) / 2.0, (f.h - h) / 2.0);
        let p = &mut self.painter;
        p.round(Rect::new(x, y, w, h), 18.0, DARK.panel);
        let ix = x + 26.0;
        p.text("Play by touch", ix, y + 42.0, 22.0, Face::Bold, DARK.text);
        let cw = (w - 52.0) / 2.0;
        let rows = [
            ("Tap", "Next line, or press a button"),
            ("Swipe down", "Open the backlog"),
            ("Press and hold", "Hide the text, or go back"),
            ("Hold two fingers", "Skip until you let go"),
        ];
        let step = ((h - 72.0 - 78.0) / 2.0).min(84.0);
        for (i, (a, b)) in rows.into_iter().enumerate() {
            let (cx, cy) = (
                ix + (i % 2) as f64 * cw,
                y + 72.0 + step / 2.0 + (i / 2) as f64 * step,
            );
            let at = (cx + 24.0, cy);
            match i {
                0 => {
                    p.disc(at, 17.0, DARK.accent);
                    p.disc(at, 14.5, DARK.panel);
                    p.disc(at, 7.0, DARK.accent);
                }
                1 => {
                    p.disc((at.0, at.1 - 14.0), 7.0, DARK.accent);
                    p.icon(Icon::Save, (at.0, at.1 + 9.0), 30.0, DARK.accent);
                }
                2 => {
                    p.disc(at, 17.0, DARK.raised);
                    p.disc(at, 9.0, DARK.accent);
                }
                _ => {
                    p.disc((at.0 - 9.0, at.1), 7.0, DARK.accent);
                    p.disc((at.0 + 9.0, at.1), 7.0, DARK.accent);
                    p.round(
                        Rect::new(at.0 - 17.0, at.1 + 14.0, 34.0, 2.5),
                        1.2,
                        DARK.accent,
                    );
                }
            }
            let (tx, room) = (cx + 60.0, cw - 64.0);
            p.text(a, tx, cy - 4.0, 16.0, Face::Bold, DARK.text);
            let b = p.fit(b, room, 14.0, Face::Sans);
            p.text(&b, tx, cy + 17.0, 14.0, Face::Sans, DARK.dim);
        }
        let b = Rect::new(x + w - 26.0 - 150.0, y + h - 20.0 - 52.0, 150.0, 52.0);
        if f.buttons {
            let note = "The buttons at the sides do the same.";
            let note = p.fit(note, w - 52.0 - 166.0, 14.0, Face::Sans);
            p.text(&note, ix, b.y + 31.0, 14.0, Face::Sans, DARK.dim);
        }
        button(p, b, "Start playing", None, DARK.main, DARK.on_main);
        self.hits.push((b, Key::Help));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: f64, h: f64, game: (u32, u32), side: f64) -> Frame {
        Frame {
            w,
            h,
            safe: Safe {
                l: side,
                r: side,
                t: 0.0,
                b: if side > 0.0 { 21.0 } else { 0.0 },
            },
            game,
            buttons: true,
            swap: false,
            names: true,
        }
    }

    /// Every button is in the window, off the picture and apart from the
    /// others, on phones and tablets with narrow and wide games.
    #[test]
    fn buttons_never_cover_the_game_or_each_other() {
        for (w, h, side) in [
            (844.0, 390.0, 47.0),
            (932.0, 430.0, 59.0),
            (667.0, 375.0, 0.0),
            (915.0, 412.0, 0.0),
            (915.0, 412.0, 36.0),
            (640.0, 336.0, 0.0),
            (1194.0, 834.0, 0.0),
            (1024.0, 768.0, 0.0),
            (1280.0, 800.0, 0.0),
        ] {
            for game in [(1024, 768), (1280, 720), (800, 600)] {
                for swap in [false, true] {
                    let mut f = frame(w, h, game, side);
                    f.swap = swap;
                    let p = place(&f);
                    let what = format!("{w}x{h} {side} {game:?}: {p:?}");
                    assert_eq!(p.keys.len(), 7, "{what}");
                    let got = p.picture.w / p.picture.h;
                    let want = f64::from(game.0) / f64::from(game.1);
                    assert!((got - want).abs() < 0.01, "{what}");
                    let foot = if p.names { 19.0 } else { 0.0 };
                    let meet = |a: Rect, b: Rect| {
                        a.x < b.x + b.w - 0.01
                            && b.x < a.x + a.w - 0.01
                            && a.y < b.y + b.h - 0.01
                            && b.y < a.y + a.h - 0.01
                    };
                    for (i, (_, r)) in p.keys.iter().enumerate() {
                        let r = Rect::new(r.x, r.y, r.w, r.h + foot);
                        assert!(r.w >= 44.0, "{what}");
                        assert!(r.x >= 0.0 && r.x + r.w <= w, "{what}");
                        assert!(r.y >= 0.0 && r.y + r.h <= h, "{what}");
                        assert!(!meet(r, p.picture), "{what}");
                        for (_, q) in &p.keys[..i] {
                            assert!(!meet(r, *q), "{what}");
                        }
                        // The notch: 126 high in the middle of a side.
                        if side > 40.0 {
                            for x in [0.0, w - side + 11.0] {
                                let notch = Rect::new(x, h / 2.0 - 63.0, side - 11.0, 126.0);
                                assert!(!meet(r, notch), "{what}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn no_buttons_leave_the_whole_window() {
        let mut f = frame(844.0, 390.0, (1280, 720), 47.0);
        f.buttons = false;
        let p = place(&f);
        assert!(p.keys.is_empty());
        assert!((p.picture.h - 390.0).abs() < 0.01);
    }
}
