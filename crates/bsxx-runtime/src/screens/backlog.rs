//! The backlog (the engine's log screen).
//!
//! There is no history buffer of its own: the VM keeps the code offsets of
//! the last 50 message opcodes, and the screen reads the text, the speaker
//! and the voice names again from the script (Read). It opens scrolled to
//! the newest entries. The rows, the bar and the pictures come from
//! `[log screen]` of `bsxx.cfg`; the text is drawn with the message
//! window's font.

use super::button::{self, Press, Strip, SysSound};
use super::draw::{blit_bitmap, crop_columns, crop_rows, fill};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture};
use crate::windows::text::Bitmap;
use bsxx_format::script::{Script, CONSTANT_TABLE};
use bsxx_vm::Vm;
use std::cell::RefCell;

/// Entries the ring holds (Read).
pub const RING: usize = 50;

/// The text shown when the log is empty (Read).
const EMPTY_TEXT: &str = "ログがありません";

/// One logged message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub text: String,
    pub name: Option<String>,
    /// Voice file names, in order; empty when the message has no voice.
    pub voices: Vec<String>,
    /// The face picture of a kind 3 message (Read: a string of the
    /// constants table; the message window draws it).
    pub face: Option<String>,
}

/// Reads the message opcode at code offset `pc`: kind byte, then the text
/// id, the speaker id (-1 for none), the voice count and the voice ids, all
/// u32 (Read). Kind 3 has one more field before the voice ids.
pub fn decode_message(script: &Script, pc: usize) -> Option<Entry> {
    let code = script.code();
    if *code.get(pc)? != 0x1D {
        return None;
    }
    let kind = *code.get(pc + 1)?;
    let word = |at: usize| -> Option<u32> {
        let b = code.get(pc + at..pc + at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let text = script.message(word(2)? as usize).ok()?;
    let name = if kind >= 1 {
        usize::try_from(word(6)? as i32)
            .ok()
            .and_then(|n| script.name(n).ok())
    } else {
        None
    };
    let mut voices = Vec::new();
    if kind >= 2 {
        let count = word(10)? as usize;
        let first = if kind >= 3 { 18 } else { 14 };
        for i in 0..count.min(64) {
            let id = word(first + 4 * i)? as usize;
            if let Ok(v) = script.string(CONSTANT_TABLE, id) {
                voices.push(v);
            }
        }
    }
    let face = if kind >= 3 {
        usize::try_from(word(14)? as i32)
            .ok()
            .and_then(|i| script.string(CONSTANT_TABLE, i).ok())
            .filter(|f| !f.is_empty())
    } else {
        None
    };
    Some(Entry {
        text,
        name,
        voices,
        face,
    })
}

/// The messages of the ring, oldest first.
pub fn ring_entries(vm: &Vm) -> Vec<Entry> {
    vm.message_ring
        .iter()
        .filter_map(|&pc| decode_message(vm.script(), pc))
        .collect()
}

/// The bar knob: where it starts and how long it is, in pixels of a bar
/// `len` long (Read). The length is `len * lines / total` and the start is
/// `len * top / total`, both cut to whole pixels; when everything fits the
/// knob is the whole bar. `max` is only the largest `top`.
pub fn knob(top: usize, max: usize, lines: usize, total: usize, len: u32) -> (u32, u32) {
    if total <= lines || max == 0 {
        return (0, len);
    }
    let klen = (len as u64 * lines as u64 / total as u64) as u32;
    let start = len as u64 * top.min(max) as u64 / total as u64;
    (start as u32, klen)
}

/// What the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    /// The bar above the knob: page up.
    BarAbove,
    /// The bar below the knob: page down.
    BarBelow,
    /// A row with a voice.
    Row(usize),
}

impl Hit {
    fn id(self) -> usize {
        match self {
            Hit::BarAbove => 2,
            Hit::BarBelow => 3,
            Hit::Row(r) => 4 + r,
        }
    }

    fn from_id(id: usize) -> Hit {
        match id {
            2 => Hit::BarAbove,
            3 => Hit::BarBelow,
            n => Hit::Row(n - 4),
        }
    }
}

/// The scroll bar. Its picture holds the knob in the left half and the track
/// in the right half (Read).
struct Bar {
    knob: Part,
    track: Part,
    x: i32,
    y: i32,
}

pub struct Backlog {
    entries: Vec<Entry>,
    lines: usize,
    left: i32,
    width: i32,
    pitch: i32,
    size: (u32, u32),
    base: Option<Picture>,
    bar: Option<Bar>,
    icon: Option<Strip>,
    frame: Option<Picture>,
    voice_color: u32,
    /// Laid over the scene and the base picture.
    back_color: u32,
    name_color: u32,
    /// First entry shown.
    top: usize,
    max: usize,
    hover: Option<Hit>,
    press: Press,
    scene: Option<Canvas>,
    /// The row bitmaps for the `top` they were made for.
    rows: RefCell<Option<(usize, Vec<Option<Bitmap>>)>>,
}

impl Backlog {
    /// Opens the log. `None` when the game has no `[log screen]`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<Backlog> {
        let cfg = ctx.cfg?;
        let sec = cfg.section("log screen")?;
        let (w, h) = ctx.size;
        let lines = sec.int("lines").unwrap_or(0).max(1) as usize;
        let left = sec.int("left pos").unwrap_or(0) as i32;
        let width = sec.int("width").unwrap_or(0) as i32;
        let base = sec
            .get("base")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let bar = (|| {
            let f = sec.list("bar");
            let pic = load_picture(ctx.assets, f.first()?, w, h)?;
            let part = pic.first()?;
            let half = part.width / 2;
            let ints = sec.int_list("bar");
            Some(Bar {
                knob: crop_columns(part, 0, half),
                track: crop_columns(part, half, half * 2),
                x: ints.get(2).copied().flatten()? as i32,
                y: ints.get(3).copied().flatten()? as i32,
            })
        })();
        let icon = sec
            .get("voice icon")
            .and_then(|n| load_picture(ctx.assets, n, w, h))
            .and_then(|p| Strip::split(&p, 1));
        let frame = sec
            .get("voice frame")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let voice_color = sec.int("voice color").unwrap_or(0) as u32;
        let back_color = sec.int("back color").unwrap_or(0) as u32;
        let name_color = ctx
            .cfg
            .and_then(|c| c.section("message window"))
            .and_then(|s| s.int("name color"))
            .unwrap_or(0) as u32;
        // `\A` and `\B` stand for the hero's names (Read).
        let mut entries = ring_entries(ctx.vm);
        for e in &mut entries {
            e.text = ctx.options.hero.expand(&e.text);
            e.name = e.name.as_ref().map(|n| ctx.options.hero.expand(n));
        }
        let max = entries.len().saturating_sub(lines);
        button::play(ctx, SysSound::Done);
        Some(Backlog {
            lines,
            left,
            width,
            pitch: (h as i32 / lines as i32).max(1),
            size: (w, h),
            base,
            bar,
            icon,
            frame,
            voice_color,
            back_color,
            name_color,
            top: max,
            max,
            entries,
            hover: None,
            press: Press::default(),
            scene: None,
            rows: RefCell::new(None),
        })
    }

    /// Entries for a wheel notch or a page key.
    fn notch(&self, ctx: &ScreenCtx) -> i32 {
        i32::from(ctx.options.hero.log_step)
    }

    /// Scrolls by `delta` entries, within the log. Returns whether it moved.
    fn scroll(&mut self, delta: i32) -> bool {
        let to = (self.top as i64 + delta as i64).clamp(0, self.max as i64) as usize;
        let moved = to != self.top;
        self.top = to;
        moved
    }

    fn knob(&self) -> (u32, u32) {
        let len = self.bar.as_ref().map_or(0, |b| b.track.height);
        knob(self.top, self.max, self.lines, self.entries.len(), len)
    }

    fn at(&self, x: i32, y: i32) -> Option<Hit> {
        if let Some(b) = &self.bar {
            let inside = x >= b.x
                && x < b.x + b.track.width as i32
                && y >= b.y
                && y < b.y + b.track.height as i32;
            if inside {
                let (start, len) = self.knob();
                let rel = (y - b.y) as u32;
                return if rel < start {
                    Some(Hit::BarAbove)
                } else if rel >= start + len {
                    Some(Hit::BarBelow)
                } else {
                    None
                };
            }
            if x >= b.x {
                return None;
            }
        }
        if y < 0 {
            return None;
        }
        let r = (y / self.pitch) as usize;
        let entry = self.entries.get(self.top + r)?;
        (r < self.lines && !entry.voices.is_empty()).then_some(Hit::Row(r))
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, hit: Hit) {
        match hit {
            Hit::BarAbove => {
                self.scroll(-(self.lines as i32));
            }
            Hit::BarBelow => {
                self.scroll(self.lines as i32);
            }
            Hit::Row(r) => {
                let Some(e) = self.entries.get(self.top + r) else {
                    return;
                };
                let cfg = ctx.cfg;
                if let Some(snd) = ctx.sound.as_mut() {
                    // Read: a replay cuts what plays, then starts every
                    // voice of the row at once.
                    snd.stop_voices();
                    for v in &e.voices {
                        let who = super::config::voice_speaker(cfg, v);
                        snd.voice_play(v, who);
                    }
                }
            }
        }
    }

    /// The bitmap of the entry at row `r`: the speaker on a first line in
    /// the name colour, then the text below. The original sets the
    /// row text first and then draws the name as a separate glyph run in
    /// the name colour from x 0 of the same row object, with a fixed y
    /// argument; the row layout is not recoverable because the text
    /// object's own placement goes through the text-draw routine, where
    /// the trail went dark (open: docs/guesses.md).
    fn row_bitmap(&self, ui: &crate::windows::Windows, e: &Entry) -> Bitmap {
        let size = (self.width.max(1), self.pitch);
        let lh = ui.line_height();
        let mut y = 0;
        let mut out = Bitmap::new(size.0, size.1);
        if let Some(n) = &e.name {
            let (b, _, _) = ui.text_block(n, self.width, size, (0, 0), self.name_color);
            merge(&mut out, &b);
            y = lh;
        }
        let (b, _, _) = ui.text_block(&e.text, self.width, size, (0, y), 0);
        merge(&mut out, &b);
        out
    }

    fn empty_bitmap(&self, ui: &crate::windows::Windows) -> Bitmap {
        let size = (self.width.max(1), self.pitch);
        let w = EMPTY_TEXT.chars().count() as i32 * ui.cfg.font.width;
        let y = (self.pitch - ui.line_height()) / 2;
        ui.text_block(EMPTY_TEXT, self.width, size, ((self.width - w) / 2, y), 0)
            .0
    }

    fn ensure_rows(&self, ui: &crate::windows::Windows) {
        let mut cache = self.rows.borrow_mut();
        if cache.as_ref().is_some_and(|(t, _)| *t == self.top) {
            return;
        }
        let rows = (0..self.lines)
            .map(|r| {
                if self.entries.is_empty() {
                    (r == 0).then(|| self.empty_bitmap(ui))
                } else {
                    self.entries
                        .get(self.top + r)
                        .map(|e| self.row_bitmap(ui, e))
                }
            })
            .collect();
        *cache = Some((self.top, rows));
    }
}

/// Lays `src` over `dst` where it has alpha (same size).
fn merge(dst: &mut Bitmap, src: &Bitmap) {
    for (d, s) in dst.rgba.chunks_exact_mut(4).zip(src.rgba.chunks_exact(4)) {
        if s[3] > d[3] {
            d.copy_from_slice(s);
        }
    }
}

impl Screen for Backlog {
    fn name(&self) -> &str {
        "backlog"
    }

    fn opened(&mut self, scene: &Canvas) {
        self.scene = Some(scene.clone());
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => self.hover = self.at(x, y),
            Input::Down(x, y) => {
                self.hover = self.at(x, y);
                if let Some(id) = self.press.down(self.hover.map(Hit::id)) {
                    self.fire(ctx, Hit::from_id(id));
                    // The hit under the pointer changes with the scroll.
                    self.hover = self.at(x, y);
                }
            }
            Input::Up(..) => self.press.up(),
            // Wheel up and PageUp show older text.
            // Read: a notch and the page keys are the same two events; the
            // input handler gives the screen the signed byte of the system
            // settings that `bsxx.ini` fills (`HeroNames::log_step`, 1 in the
            // games checked), as entries to scroll.
            Input::Wheel(d) if d > 0 => {
                self.scroll(-self.notch(ctx));
            }
            Input::Wheel(d) if d < 0 => {
                self.scroll(self.notch(ctx));
            }
            Input::Key(KeyCode::PageUp) => {
                self.scroll(-self.notch(ctx));
            }
            Input::Key(KeyCode::PageDown) => {
                self.scroll(self.notch(ctx));
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => {
                ctx.close(ScreenResult::Resume);
            }
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        if let Some(s) = &self.scene {
            if s.width == canvas.width && s.height == canvas.height {
                canvas.rgba.clone_from(&s.rgba);
            }
        }
        if let Some(b) = &self.base {
            blit(canvas, b, 0, 0, 255);
        }
        let [a, r, g, b] = self.back_color.to_be_bytes();
        if a != 0 {
            let all = (0, 0, canvas.width as i32, canvas.height as i32);
            fill(canvas, all, [r, g, b, a]);
        }
        if let Some(ui) = ctx.ui {
            self.ensure_rows(ui);
        }
        let cache = self.rows.borrow();
        for r in 0..self.lines {
            let y = r as i32 * self.pitch;
            let entry = self.entries.get(self.top + r);
            let voiced = entry.is_some_and(|e| !e.voices.is_empty());
            if self.hover == Some(Hit::Row(r)) {
                if self.voice_color != 0 {
                    let c = self.voice_color;
                    fill(
                        canvas,
                        (0, y, self.size.0 as i32, self.pitch),
                        [(c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8],
                    );
                }
                if let Some(f) = &self.frame {
                    blit(canvas, f, 0, y, 255);
                }
            }
            if let Some(b) = cache
                .as_ref()
                .and_then(|(_, rows)| rows.get(r))
                .and_then(Option::as_ref)
            {
                blit_bitmap(canvas, b, self.left, y);
            }
            if voiced {
                if let Some(icon) = &self.icon {
                    icon.draw(canvas, self.left - icon.width as i32, y, 0, 255);
                }
            }
        }
        if let Some(b) = &self.bar {
            blit_part(canvas, &b.track, b.x, b.y, 255);
            let (start, len) = self.knob();
            let part = crop_rows(&b.knob, start, start + len);
            blit_part(canvas, &part, b.x, b.y + start as i32, 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::MemAssets;
    use crate::screens::testkit::{msg, spoken, strip_pic, vm_after, Rig};
    use crate::session::{Config, Session, Stop};

    const CFG: &str = "[log screen]\nlines = 2\nleft pos = 10\nwidth = 70\n\
                       bar = bar, 1, 90, 0\n";

    fn rig(msgs: &[crate::screens::testkit::Msg]) -> Rig {
        let mut r = Rig::new(vm_after(msgs, &[]), CFG, (100, 40));
        r.assets.add("bar", strip_pic(20, 40, 1));
        r
    }

    fn five() -> Vec<crate::screens::testkit::Msg> {
        vec![
            msg("one"),
            spoken("two", "Ann", "v_two"),
            msg("three"),
            spoken("four", "Bob", "v_four"),
            msg("five"),
        ]
    }

    #[test]
    fn the_ring_is_read_back_from_the_script() {
        let r = rig(&five());
        let e = ring_entries(&r.vm);
        assert_eq!(e.len(), 5);
        assert_eq!(e[0].text, "one");
        assert_eq!(e[0].name, None);
        assert!(e[0].voices.is_empty());
        assert_eq!(e[1].name.as_deref(), Some("Ann"));
        assert_eq!(e[1].voices, vec!["v_two".to_string()]);
        assert_eq!(e[4].text, "five");
    }

    #[test]
    fn opens_on_the_newest_entries_and_pages_with_the_wheel() {
        let mut r = rig(&five());
        let mut ctx = r.ctx();
        let mut b = Backlog::open(&mut ctx).unwrap();
        // Five entries, two rows: the last page starts at entry 3.
        assert_eq!((b.top, b.max), (3, 3));
        // Wheel up shows older text, one entry a notch (the first byte of
        // the ini, 1 by default), and stops at 0.
        b.input(&mut ctx, Input::Wheel(1));
        assert_eq!(b.top, 2);
        b.input(&mut ctx, Input::Key(KeyCode::PageUp));
        assert_eq!(b.top, 1);
        b.input(&mut ctx, Input::Wheel(1));
        b.input(&mut ctx, Input::Wheel(1));
        assert_eq!(b.top, 0);
        // Wheel down and PageDown go forward and stop at the end.
        b.input(&mut ctx, Input::Wheel(-1));
        assert_eq!(b.top, 1);
        b.input(&mut ctx, Input::Key(KeyCode::PageDown));
        assert_eq!(b.top, 2);
    }

    #[test]
    fn the_notch_is_the_ini_byte() {
        let mut r = rig(&five());
        r.options.hero.log_step = 3;
        let mut ctx = r.ctx();
        let mut b = Backlog::open(&mut ctx).unwrap();
        b.input(&mut ctx, Input::Wheel(1));
        assert_eq!(b.top, 0);
        b.input(&mut ctx, Input::Wheel(-1));
        assert_eq!(b.top, 3);
        // A step of 0 scrolls nothing.
        ctx.options.hero.log_step = 0;
        b.input(&mut ctx, Input::Wheel(1));
        assert_eq!(b.top, 3);
    }

    #[test]
    fn short_logs_do_not_scroll_and_the_empty_log_has_no_rows() {
        let mut r = rig(&[msg("only")]);
        let mut ctx = r.ctx();
        let mut b = Backlog::open(&mut ctx).unwrap();
        assert_eq!((b.top, b.max), (0, 0));
        b.input(&mut ctx, Input::Wheel(1));
        assert_eq!(b.top, 0);
        let mut r = rig(&[]);
        let mut ctx = r.ctx();
        let b = Backlog::open(&mut ctx).unwrap();
        assert!(b.entries.is_empty());
        assert_eq!((b.top, b.max), (0, 0));
    }

    #[test]
    fn rows_have_the_pitch_of_the_screen_over_the_lines() {
        let mut r = rig(&five());
        let mut ctx = r.ctx();
        let b = Backlog::open(&mut ctx).unwrap();
        // 40 px over 2 lines.
        assert_eq!(b.pitch, 20);
        // Entries 3 and 4 show: "four" has a voice, "five" none.
        assert_eq!(b.at(5, 5), Some(Hit::Row(0)));
        assert_eq!(b.at(5, 25), None);
    }

    #[test]
    fn the_bar_above_and_below_the_knob_pages() {
        let mut r = rig(&five());
        let mut ctx = r.ctx();
        let mut b = Backlog::open(&mut ctx).unwrap();
        // The knob is 2/5 of the 40 px bar and sits at the end.
        assert_eq!(b.knob(), (24, 16));
        assert_eq!(b.at(95, 5), Some(Hit::BarAbove));
        assert_eq!(b.at(95, 30), None);
        b.input(&mut ctx, Input::Down(95, 5));
        b.input(&mut ctx, Input::Up(95, 5));
        // A page up is two entries.
        assert_eq!(b.top, 1);
        assert_eq!(b.at(95, 39), Some(Hit::BarBelow));
    }

    #[test]
    fn knob_covers_the_bar_when_everything_fits() {
        assert_eq!(knob(0, 0, 6, 3, 100), (0, 100));
        assert_eq!(knob(0, 4, 2, 6, 90), (0, 30));
        assert_eq!(knob(4, 4, 2, 6, 90), (60, 30));
    }

    #[test]
    fn right_click_and_tab_close_the_log() {
        let mut r = rig(&five());
        let mut ctx = r.ctx();
        let mut b = Backlog::open(&mut ctx).unwrap();
        b.input(&mut ctx, Input::RightDown(1, 1));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        b.input(&mut ctx, Input::Key(KeyCode::Tab));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
    }

    #[test]
    fn wheel_up_opens_the_log_only_while_a_message_waits() {
        let script = crate::screens::testkit::script(&[msg("hello"), msg("again")], &[]);
        let mut assets = MemAssets::default();
        assets
            .files
            .insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
        let cfg = Config {
            width: 100,
            height: 40,
            ..Config::default()
        };
        let mut s = Session::new(Vm::new(script).unwrap(), Box::new(assets), cfg);
        // Nothing waits yet.
        s.input(Input::Wheel(1));
        assert!(!s.screen_open());
        assert!(matches!(
            s.run_until_blocked(10_000).unwrap(),
            Stop::Message
        ));
        // Wheel up opens the log, PageUp too.
        s.input(Input::Wheel(1));
        assert_eq!(s.screen_names(), vec!["backlog".to_string()]);
        // A right click closes it again.
        s.input(Input::RightDown(1, 1));
        assert!(!s.screen_open());
        s.input(Input::Key(KeyCode::PageUp));
        assert_eq!(s.screen_names(), vec!["backlog".to_string()]);
        s.input(Input::RightDown(1, 1));
        // Wheel down opens nothing (it goes on, like a click).
        s.input(Input::Wheel(-1));
        assert!(!s.screen_open());
    }
}
