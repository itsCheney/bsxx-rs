//! The save and load screen of the engine (its "data screen").
//!
//! Everything about the look comes from the game's `bsxx.cfg`: `[data
//! screen]` for the pages, cells and buttons and `[slot viewer]` for the
//! preview panel and the overwrite popup. A key that is missing reads as
//! nothing (no picture, position 0, count 0), as in the original.
//!
//! The screen shows a page of slot cells with a thumbnail each. Hovering a
//! cell shows a frame around it and a preview of the slot (number, date,
//! time, in-game day and the message text). A click on a cell saves or loads
//! that slot; saving over a used slot first asks in a popup. The screen
//! cannot save or load itself (it has no session), so it leaves a
//! [`SlotRequest`] for the session.
//!
//! Files are read from `Options::save_dir`. A slot file is `no%03d`: the
//! hash, a size, the thumbnail (bottom-up BGRA) and the 0x250 byte info
//! record; see `docs/saves.md`.

use super::dialog::{Confirm, Yes};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep, SlotRequest};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{Assets, Part, Picture};
use crate::windows::text;
use crate::windows::{day_plan, DayRule};
use bsxx_format::cfg::{Config, Section};
use bsxx_format::layout::SceneNames;
use bsxx_vm::Vm;
use std::cell::RefCell;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Which of the two modes the screen is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveLoadKind {
    Save,
    Load,
}

// Ids in the hit picture. The engine fixes them (the cells are 0 to the
// number of cells, the page buttons start at `no begin`); the picture of the
// game paints them.
const HIT_SORT: i32 = 0x50;
const HIT_SAVE: i32 = 0x70;
const HIT_LOAD: i32 = 0x71;
const HIT_BACK: i32 = 0x7D;
const HIT_TITLE: i32 = 0x7E;
const HIT_EXIT: i32 = 0x7F;
/// A pixel of the hit picture with this value is on nothing.
const HIT_NONE: u8 = 255;
/// `no begin` when the key is missing (the original uses 100).
const NO_BEGIN_DEFAULT: i32 = 100;

/// Names of the system sound effects of the engine.
const SE_HOVER: &str = "check";
const SE_DONE: &str = "done";
const SE_CANCEL: &str = "cancel";

/// Frames of a button strip.
const FRAME_NORMAL: u32 = 0;
const FRAME_HOVER: u32 = 1;
/// Mode buttons: the mode the screen is in, and a mode that is not
/// available.
const FRAME_CURRENT: u32 = 2;
const FRAME_DISABLED: u32 = 3;
/// Digit font of the preview: 0 to 9, then `/` and `:`.
const FONT_FRAMES: u32 = 12;
const FONT_SLASH: u32 = 10;
const FONT_COLON: u32 = 11;

/// Size of the info record of a slot file.
const INFO_LEN: usize = 0x250;

/// A strip picture: `frames` frames stacked vertically, drawn at `pos`.
#[derive(Default)]
struct Strip {
    pic: Option<Picture>,
    frames: u32,
    pos: (i32, i32),
}

impl Strip {
    /// `name, frames, x, y`.
    fn load(assets: &mut dyn Assets, sec: Option<&Section>, key: &str) -> Strip {
        let Some(sec) = sec else {
            return Strip::default();
        };
        let words = sec.list(key);
        let ints = sec.int_list(key);
        let n = |i: usize| ints.get(i).copied().flatten().unwrap_or(0) as i32;
        Strip {
            pic: words.first().and_then(|w| assets.picture(w)),
            frames: (n(1).max(1)) as u32,
            pos: (n(2), n(3)),
        }
    }

    /// A picture with no frame count (`name` only).
    fn plain(assets: &mut dyn Assets, sec: Option<&Section>, key: &str) -> Strip {
        let mut s = Strip::load(assets, sec, key);
        s.frames = 1;
        s.pos = (0, 0);
        s
    }

    fn frame_size(&self) -> (i32, i32) {
        match self.pic.as_ref().and_then(|p| p.first()) {
            Some(p) => (p.width as i32, (p.height / self.frames.max(1)) as i32),
            None => (0, 0),
        }
    }

    /// Draws frame `k` at `pos` (plus `off`).
    fn draw(&self, canvas: &mut Canvas, k: u32, off: (i32, i32)) {
        let Some(part) = self.pic.as_ref().and_then(|p| p.first()) else {
            return;
        };
        let f = frame_part(part, self.frames, k);
        blit_part(canvas, &f, self.pos.0 + off.0, self.pos.1 + off.1, 255);
    }

    fn contains(&self, x: i32, y: i32) -> bool {
        let (w, h) = self.frame_size();
        (self.pos.0..self.pos.0 + w).contains(&x) && (self.pos.1..self.pos.1 + h).contains(&y)
    }
}

/// Frame `k` of a strip of `frames` frames stacked vertically.
fn frame_part(part: &Part, frames: u32, k: u32) -> Part {
    let frames = frames.max(1);
    let h = part.height / frames;
    let k = k.min(frames - 1);
    let row = part.width as usize * 4;
    let from = k as usize * h as usize * row;
    Part {
        height: h,
        rgba: part.rgba[from..from + h as usize * row].to_vec(),
        ..part.clone()
    }
}

/// The settings of the preview panel and the popup (`[slot viewer]`).
#[derive(Default)]
struct Viewer {
    base: Strip,
    ok: Strip,
    cancel: Strip,
    no_header: Strip,
    numbers: Strip,
    time_zone: Strip,
    day_no: Strip,
    day_unit: Strip,
    day_sp: Strip,
    week_no: Strip,
    week_day: Strip,
    thumbnail: (i32, i32),
    /// x, y, width, height.
    text_area: [i32; 4],
    text_color: u32,
    /// Point size, advance, line height.
    font: [i32; 3],
    font_edge: bool,
    slot_no: ((i32, i32), i32),
    date: ((i32, i32), i32),
    time: ((i32, i32), i32),
    day_sp_border: i32,
    day_adjustment: i32,
    day_no_offset: i32,
    day_no_max: i32,
    /// The scene caption under the preview (`scene name ...`).
    scene_size: i32,
    scene_pos: (i32, i32),
    scene_align: i32,
    scene_color: u32,
    scene_edge: u32,
}

/// Everything read from the config and the pictures.
#[derive(Default)]
struct Look {
    base: Option<Picture>,
    hit: Option<Picture>,
    no_begin: i32,
    page_max: usize,
    cell_pos: Vec<(i32, i32)>,
    lamp: Strip,
    auto_only: Strip,
    no_data: Strip,
    select_frame: Strip,
    pages: Vec<Strip>,
    /// Lamp position per sort mode 0 to 3.
    sort_pos: [Option<(i32, i32)>; 4],
    save_mode: Strip,
    load_mode: Strip,
    back: Strip,
    title: Strip,
    exit: Strip,
    thumb_off: (i32, i32),
    thumb: (u32, u32),
    viewer: Viewer,
    /// Lines of the preview text (`[default font] number of lines`), 0 for
    /// no limit.
    text_lines: i32,
    /// Display names of the scenes by label name (`scene_name.db`).
    scene_names: Option<SceneNames>,
}

/// The scene names of the game: the file `[main window] scene name db`
/// names, read from the game's archives. Read: the engine registers an
/// archive entry by its stem, so it finds the file under the key as written
/// (`scene_name`); this crate keys scripts by file name and adds `.db`.
fn scene_names(cfg: Option<&Config>, assets: &mut dyn Assets) -> Option<SceneNames> {
    let key = cfg?.get("main window", "scene name db")?.trim().to_string();
    if key.is_empty() {
        return None;
    }
    let data = assets
        .script(&key)
        .or_else(|| assets.script(&format!("{key}.db")))?;
    SceneNames::parse(&data).ok()
}

fn pair(sec: Option<&Section>, key: &str) -> (i32, i32) {
    let v = sec.map(|s| s.int_list(key)).unwrap_or_default();
    let n = |i: usize| v.get(i).copied().flatten().unwrap_or(0) as i32;
    (n(0), n(1))
}

fn int(sec: Option<&Section>, key: &str) -> i32 {
    sec.and_then(|s| s.int(key)).unwrap_or(0) as i32
}

impl Look {
    fn load(
        cfg: Option<&Config>,
        kind: SaveLoadKind,
        size: (u32, u32),
        assets: &mut dyn Assets,
    ) -> Look {
        let ds = cfg.and_then(|c| c.section("data screen"));
        let sv = cfg.and_then(|c| c.section("slot viewer"));
        let mut l = Look::default();
        let base_key = match kind {
            SaveLoadKind::Save => "save base",
            SaveLoadKind::Load => "load base",
        };
        let pic = |assets: &mut dyn Assets, sec: Option<&Section>, key: &str| {
            sec.and_then(|s| s.list(key).first().copied())
                .and_then(|n| assets.picture(n))
        };
        l.base = pic(assets, ds, base_key);
        l.hit = pic(assets, ds, "hit table");
        l.no_begin = match int(ds, "no begin") {
            0 => NO_BEGIN_DEFAULT,
            n => n,
        };
        let mut n = 0;
        while let Some(s) = ds {
            let key = format!("slot{n} pos");
            if s.get(&key).is_none() {
                break;
            }
            l.cell_pos.push(pair(ds, &key));
            n += 1;
        }
        let slots = int(ds, "data slots");
        if slots > 0 {
            l.cell_pos.truncate(slots as usize);
        }
        l.page_max = int(ds, "page max").max(0) as usize;
        l.lamp = Strip::plain(assets, ds, "radio button");
        l.auto_only = Strip::plain(assets, ds, "auto only");
        l.no_data = Strip::plain(assets, ds, "no data");
        l.select_frame = Strip::load(assets, ds, "select frame");
        for i in 0..l.page_max {
            l.pages
                .push(Strip::load(assets, ds, &format!("page button{i}")));
        }
        for m in 0..4 {
            let key = format!("sort button{m}");
            if ds.is_some_and(|s| s.get(&key).is_some()) {
                l.sort_pos[m] = Some(pair(ds, &key));
            }
        }
        l.save_mode = Strip::load(assets, ds, "save mode");
        l.load_mode = Strip::load(assets, ds, "load mode");
        l.back = Strip::load(assets, ds, "back button");
        l.title = Strip::load(assets, ds, "title button");
        l.exit = Strip::load(assets, ds, "exit button");
        l.thumb_off = {
            let (a, b) = pair(ds, "thumb interval pos");
            (
                a + int(ds, "thumb interval x"),
                b + int(ds, "thumb interval y"),
            )
        };
        let mw = cfg.and_then(|c| c.section("main window"));
        let ratio = mw.and_then(|s| s.float("thumbnail ratio")).unwrap_or(0.125);
        l.thumb = (
            (size.0 as f64 * ratio).floor() as u32,
            (size.1 as f64 * ratio).floor() as u32,
        );
        l.text_lines = int(
            cfg.and_then(|c| c.section("default font")),
            "number of lines",
        );

        let v = &mut l.viewer;
        v.base = Strip::plain(assets, sv, "base");
        v.ok = Strip::load(assets, sv, "ok");
        v.cancel = Strip::load(assets, sv, "cancel");
        v.no_header = Strip::load(assets, sv, "no header");
        v.numbers = Strip::plain(assets, sv, "numbers");
        v.numbers.frames = FONT_FRAMES;
        v.time_zone = Strip::load(assets, sv, "time zone");
        v.day_no = Strip::load(assets, sv, "day no");
        v.day_unit = Strip::load(assets, sv, "day unit");
        v.day_sp = Strip::load(assets, sv, "day sp");
        v.week_no = Strip::load(assets, sv, "week no");
        v.week_day = Strip::load(assets, sv, "week day");
        v.thumbnail = pair(sv, "thumbnail");
        let a = sv.map(|s| s.int_list("text area")).unwrap_or_default();
        for (i, d) in v.text_area.iter_mut().enumerate() {
            *d = a.get(i).copied().flatten().unwrap_or(0) as i32;
        }
        v.text_color = sv.and_then(|s| s.int("text color")).unwrap_or(0) as u32;
        let f = sv.map(|s| s.int_list("font size")).unwrap_or_default();
        for (i, d) in v.font.iter_mut().enumerate() {
            *d = f.get(i).copied().flatten().unwrap_or(0) as i32;
        }
        v.font_edge = int(sv, "font edge") != 0;
        v.slot_no = (pair(sv, "slot no pos"), int(sv, "slot no offset"));
        v.date = (pair(sv, "date pos"), int(sv, "date offset"));
        v.time = (pair(sv, "time pos"), int(sv, "time offset"));
        v.day_sp_border = int(sv, "day sp border");
        v.day_adjustment = int(sv, "day adjustment");
        v.day_no_offset = int(sv, "day no offset");
        v.day_no_max = int(sv, "day no max");
        v.scene_size = int(sv, "scene name size");
        v.scene_pos = pair(sv, "scene name pos");
        v.scene_align = int(sv, "scene name align");
        v.scene_color = sv.and_then(|s| s.int("scene name color")).unwrap_or(0) as u32;
        v.scene_edge = sv.and_then(|s| s.int("scene name edge")).unwrap_or(0) as u32;
        l.scene_names = scene_names(cfg, assets);
        l
    }

    fn cells(&self) -> usize {
        self.cell_pos.len()
    }

    /// The id the hit picture has at a pixel, -1 for none.
    fn hit_at(&self, x: i32, y: i32) -> i32 {
        let Some(p) = self.hit.as_ref().and_then(|p| p.first()) else {
            return -1;
        };
        if x < 0 || y < 0 || x >= p.width as i32 || y >= p.height as i32 {
            return -1;
        }
        match p.rgba[(y as usize * p.width as usize + x as usize) * 4] {
            HIT_NONE => -1,
            v => v as i32,
        }
    }
}

/// What a slot file says about itself (the info record).
#[derive(Debug, Clone, Default)]
struct Info {
    date: String,
    time: String,
    day: i32,
    zone: i32,
    /// +0x48: -1 when the scene table is not used.
    flags: i32,
    /// +0x4C: index of the script label that was running.
    label: i32,
    text: String,
}

fn wchars(b: &[u8]) -> String {
    let u: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&u)
}

fn parse_info(b: &[u8]) -> Info {
    let i = |at: usize| i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    Info {
        date: wchars(&b[0..0x20]),
        time: wchars(&b[0x20..0x40]),
        day: i(0x40),
        zone: i(0x44),
        flags: i(0x48),
        label: i(0x4C),
        text: wchars(&b[0x50..INFO_LEN]),
    }
}

/// The header of a slot file: the info record and where the thumbnail is,
/// when the file is there and was made for this script.
fn read_info(path: &Path, hash: &[u8; 32]) -> Option<(Info, u64, usize)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 36];
    f.read_exact(&mut head).ok()?;
    if head[..32] != hash[..] {
        return None;
    }
    let size = u32::from_le_bytes([head[32], head[33], head[34], head[35]]) as usize;
    let thumb = size.checked_sub(INFO_LEN)?;
    if thumb > 1 << 26 {
        return None;
    }
    f.seek(SeekFrom::Start(36 + thumb as u64)).ok()?;
    let mut info = vec![0u8; INFO_LEN];
    f.read_exact(&mut info).ok()?;
    Some((parse_info(&info), 36, thumb))
}

/// The thumbnail of a slot file as top-down RGBA.
fn read_thumb(path: &Path, at: u64, len: usize, size: (u32, u32)) -> Option<Vec<u8>> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    if len != w * h * 4 {
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut raw = vec![0u8; len];
    f.read_exact(&mut raw).ok()?;
    let mut out = vec![0u8; len];
    for y in 0..h {
        let src = &raw[(h - 1 - y) * w * 4..][..w * 4];
        for (d, s) in out[y * w * 4..][..w * 4]
            .chunks_exact_mut(4)
            .zip(src.chunks_exact(4))
        {
            d.copy_from_slice(&[s[2], s[1], s[0], 255]);
        }
    }
    Some(out)
}

/// The thumbnail of a screen picture: each output pixel is the mean of a
/// block of the picture, stored bottom-up as BGRA with alpha 255.
/// Size of a slot thumbnail: the screen size times `[main window]
/// thumbnail ratio` (1/8 by default).
pub fn thumbnail_size(cfg: Option<&Config>, size: (u32, u32)) -> (u32, u32) {
    let ratio = cfg
        .and_then(|c| c.section("main window"))
        .and_then(|s| s.float("thumbnail ratio"))
        .unwrap_or(0.125);
    (
        (size.0 as f64 * ratio).floor() as u32,
        (size.1 as f64 * ratio).floor() as u32,
    )
}

pub fn make_thumbnail(c: &Canvas, size: (u32, u32)) -> Vec<u8> {
    let (tw, th) = (size.0 as usize, size.1 as usize);
    let mut out = vec![255u8; tw * th * 4];
    if tw == 0 || th == 0 || c.width == 0 || c.height == 0 {
        return out;
    }
    let (bw, bh) = (c.width as usize / tw, c.height as usize / th);
    let (bw, bh) = (bw.max(1), bh.max(1));
    for ty in 0..th {
        for tx in 0..tw {
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            for y in ty * bh..(ty * bh + bh).min(c.height as usize) {
                for x in tx * bw..(tx * bw + bw).min(c.width as usize) {
                    let o = (y * c.width as usize + x) * 4;
                    for (s, v) in sum.iter_mut().zip(&c.rgba[o..o + 3]) {
                        *s += *v as u32;
                    }
                    n += 1;
                }
            }
            let n = n.max(1);
            let o = ((th - 1 - ty) * tw + tx) * 4;
            out[o] = (sum[2] / n) as u8;
            out[o + 1] = (sum[1] / n) as u8;
            out[o + 2] = (sum[0] / n) as u8;
        }
    }
    out
}

/// One cell of the page on show.
#[derive(Default)]
struct CellData {
    slot: u32,
    enabled: bool,
    info: Option<Info>,
    thumb: Option<Vec<u8>>,
}

/// What the files say, and the pages built from it.
#[derive(Default)]
struct Data {
    built: bool,
    /// Per slot: the sort key (the digits of date and time, 0 for none).
    keys: Vec<u64>,
    /// Slot numbers in list order.
    order: Vec<u32>,
    page: usize,
    sort: u32,
    cells_ok: bool,
    cells: Vec<CellData>,
}

/// The sort key of a slot: the digits of its date and time.
fn sort_key(i: &Info) -> u64 {
    i.date
        .chars()
        .chain(i.time.chars())
        .filter_map(|c| c.to_digit(10))
        .fold(0u64, |a, d| a.wrapping_mul(10).wrapping_add(d as u64))
}

/// Sorts the order in place, stable.
fn sort_order(order: &mut [u32], keys: &[u64], mode: u32) {
    let key = |s: u32| keys.get(s as usize).copied().unwrap_or(0);
    match mode {
        0 => order.sort_by_key(|&s| s),
        1 => order.sort_by_key(|&s| std::cmp::Reverse(s)),
        // Empty slots last in both date orders.
        2 => order.sort_by_key(|&s| (key(s) == 0, key(s))),
        3 => order.sort_by_key(|&s| (key(s) == 0, std::cmp::Reverse(key(s)))),
        _ => {}
    }
}

/// What the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    None,
    Cell(usize),
    Page(usize),
    Sort(u32),
    Mode(SaveLoadKind),
    Back,
    Title,
    Exit,
}

pub struct SaveLoad {
    kind: SaveLoadKind,
    look: Look,
    dir: Option<PathBuf>,
    hash: [u8; 32],
    /// What was on screen when the screen opened; the background, and
    /// usually the picture the thumbnails are made from.
    snapshot: Option<Canvas>,
    /// The picture the thumbnails are made from, when it is another one.
    thumb_from: Option<Canvas>,
    /// The save mode button is greyed (the title screen).
    save_disabled: bool,
    data: RefCell<Data>,
    mouse: (i32, i32),
    /// The id under the pointer, -1 for none.
    hover: i32,
    /// The overwrite popup: the slot it is for.
    popup: Option<u32>,
    /// 0 none, 1 ok, 2 cancel.
    popup_hover: u8,
}

/// Opens the screen in the given mode.
pub fn open(kind: SaveLoadKind, ctx: &mut ScreenCtx) -> Box<dyn Screen> {
    open_with(kind, ctx, false)
}

/// Like [`open`]; `save_disabled` greys the save mode button and makes it
/// unusable (the original does this when the screen is opened from the
/// title).
pub fn open_with(kind: SaveLoadKind, ctx: &mut ScreenCtx, save_disabled: bool) -> Box<dyn Screen> {
    let look = Look::load(ctx.cfg, kind, ctx.size, ctx.assets);
    let cells = look.cells().max(1);
    let page = (ctx.slots.last_slot as usize / cells).min(look.page_max.saturating_sub(1));
    let data = Data {
        page,
        sort: ctx.slots.sort,
        ..Data::default()
    };
    Box::new(SaveLoad {
        kind,
        look,
        dir: ctx.options.save_dir.clone(),
        hash: ctx.vm.script().save_hash(),
        snapshot: None,
        thumb_from: None,
        save_disabled,
        data: RefCell::new(data),
        mouse: (-1, -1),
        hover: -1,
        popup: None,
        popup_hover: 0,
    })
}

impl SaveLoad {
    fn slot_path(&self, slot: u32) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("no{slot:03}")))
    }

    fn total(&self) -> usize {
        self.look.cells() * self.look.page_max
    }

    /// Reads the headers of every slot and the cells of the page, as far as
    /// they are out of date.
    fn ensure(&self) {
        let mut d = self.data.borrow_mut();
        if !d.built {
            d.keys = (0..self.total() as u32)
                .map(|s| {
                    self.slot_path(s)
                        .and_then(|p| read_info(&p, &self.hash))
                        .map_or(0, |(i, _, _)| sort_key(&i))
                })
                .collect();
            d.order = (0..self.total() as u32).collect();
            let (keys, mode) = (d.keys.clone(), d.sort);
            sort_order(&mut d.order, &keys, mode);
            d.built = true;
            d.cells_ok = false;
        }
        if !d.cells_ok {
            let n = self.look.cells();
            let first = d.page * n;
            let mut cells = Vec::new();
            for i in 0..n {
                let slot = d.order.get(first + i).copied().unwrap_or(u32::MAX);
                let mut c = CellData {
                    slot,
                    enabled: self.kind == SaveLoadKind::Save && slot != 0,
                    ..CellData::default()
                };
                if let Some(path) = self.slot_path(slot) {
                    if let Some((info, at, len)) = read_info(&path, &self.hash) {
                        c.thumb = read_thumb(&path, at, len, self.look.thumb);
                        c.info = Some(info);
                        c.enabled = self.kind == SaveLoadKind::Load || slot != 0;
                    }
                }
                cells.push(c);
            }
            d.cells = cells;
            d.cells_ok = true;
        }
    }

    fn invalidate(&self) {
        self.data.borrow_mut().built = false;
    }

    fn target(&self, id: i32) -> Target {
        let l = &self.look;
        if id < 0 {
            return Target::None;
        }
        if (id as usize) < l.cells() {
            return Target::Cell(id as usize);
        }
        if id >= l.no_begin && ((id - l.no_begin) as usize) < l.page_max {
            return Target::Page((id - l.no_begin) as usize);
        }
        match id {
            HIT_SAVE => Target::Mode(SaveLoadKind::Save),
            HIT_LOAD => Target::Mode(SaveLoadKind::Load),
            HIT_BACK => Target::Back,
            HIT_TITLE => Target::Title,
            HIT_EXIT => Target::Exit,
            i if (HIT_SORT..HIT_SORT + 4).contains(&i) => Target::Sort((i - HIT_SORT) as u32),
            _ => Target::None,
        }
    }

    /// Whether a target reacts to the pointer.
    fn live(&self, t: Target) -> bool {
        match t {
            Target::None => false,
            Target::Cell(i) => {
                self.ensure();
                self.data.borrow().cells.get(i).is_some_and(|c| c.enabled)
            }
            Target::Sort(m) => self.look.sort_pos[m as usize].is_some(),
            Target::Mode(k) => self.mode_frame(k) < FRAME_CURRENT,
            _ => true,
        }
    }

    /// The fixed frame of a mode button, or normal.
    fn mode_frame(&self, k: SaveLoadKind) -> u32 {
        if k == self.kind {
            FRAME_CURRENT
        } else if k == SaveLoadKind::Save && self.save_disabled {
            FRAME_DISABLED
        } else {
            FRAME_NORMAL
        }
    }

    fn play(ctx: &mut ScreenCtx, name: &str) {
        if let Some(s) = ctx.sound.as_deref_mut() {
            s.sound_play(name, 0);
        }
    }

    fn update_hover(&mut self, ctx: &mut ScreenCtx) {
        if self.popup.is_some() {
            let (x, y) = self.mouse;
            let v = &self.look.viewer;
            let h = if v.ok.contains(x, y) {
                1
            } else if v.cancel.contains(x, y) {
                2
            } else {
                0
            };
            if h != 0 && h != self.popup_hover {
                Self::play(ctx, SE_HOVER);
            }
            self.popup_hover = h;
            return;
        }
        let raw = self.look.hit_at(self.mouse.0, self.mouse.1);
        let id = if self.live(self.target(raw)) { raw } else { -1 };
        if id != -1 && id != self.hover {
            Self::play(ctx, SE_HOVER);
        }
        self.hover = id;
    }

    fn set_page(&self, p: usize) {
        let mut d = self.data.borrow_mut();
        if d.page != p {
            d.page = p;
            d.cells_ok = false;
        }
    }

    fn turn(&self, by: i32) {
        let n = self.look.page_max as i32;
        if n == 0 {
            return;
        }
        let p = (self.data.borrow().page as i32 + by).rem_euclid(n);
        self.set_page(p as usize);
    }

    fn do_save(&mut self, ctx: &mut ScreenCtx, slot: u32) {
        Self::play(ctx, SE_DONE);
        let thumb = match self.thumb_from.as_ref().or(self.snapshot.as_ref()) {
            Some(c) => make_thumbnail(c, self.look.thumb),
            None => vec![0; (self.look.thumb.0 * self.look.thumb.1 * 4) as usize],
        };
        ctx.request_slot(SlotRequest::Save {
            slot,
            thumbnail: thumb,
        });
        // The files change; the page is read again, with the same sort mode.
        self.invalidate();
    }

    fn activate(&mut self, ctx: &mut ScreenCtx) {
        if let Some(slot) = self.popup {
            match self.popup_hover {
                1 => {
                    self.popup = None;
                    self.do_save(ctx, slot);
                }
                2 => {
                    self.popup = None;
                    Self::play(ctx, SE_CANCEL);
                }
                _ => {}
            }
            return;
        }
        match self.target(self.hover) {
            Target::Cell(i) => {
                self.ensure();
                let (slot, used) = {
                    let d = self.data.borrow();
                    let c = &d.cells[i];
                    (c.slot, c.info.is_some())
                };
                match (self.kind, used) {
                    (SaveLoadKind::Save, true) => {
                        self.popup = Some(slot);
                        self.popup_hover = 0;
                        self.update_hover(ctx);
                    }
                    (SaveLoadKind::Save, false) => self.do_save(ctx, slot),
                    (SaveLoadKind::Load, _) => {
                        Self::play(ctx, SE_DONE);
                        ctx.request_slot(SlotRequest::Load { slot });
                    }
                }
            }
            Target::Page(p) => self.set_page(p),
            Target::Sort(m) => {
                {
                    let mut d = self.data.borrow_mut();
                    let keys = d.keys.clone();
                    sort_order(&mut d.order, &keys, m);
                    d.sort = m;
                    d.page = 0;
                    d.cells_ok = false;
                }
                ctx.request_slot(SlotRequest::Sort(m));
            }
            Target::Mode(k) => {
                let mut next = open_with(k, ctx, self.save_disabled);
                if let Some(s) = &self.snapshot {
                    next.opened(s);
                }
                if let Some(s) = &self.thumb_from {
                    next.thumbnail_from(s);
                }
                ctx.close(ScreenResult::Open(next));
            }
            Target::Back => ctx.close(ScreenResult::Resume),
            Target::Title => ctx.push(Box::new(Confirm::new(
                "タイトル画面に戻りますか？",
                Yes::Reset,
                ctx.size,
            ))),
            Target::Exit => ctx.push(Box::new(Confirm::new(
                "終了しますか？",
                Yes::Quit,
                ctx.size,
            ))),
            Target::None => {}
        }
    }

    /// Right click and Tab: close the popup, or leave the screen.
    fn back(&mut self, ctx: &mut ScreenCtx) {
        if self.popup.take().is_some() {
            Self::play(ctx, SE_CANCEL);
            self.update_hover(ctx);
        } else {
            ctx.close(ScreenResult::Resume);
        }
    }
}

impl Screen for SaveLoad {
    fn name(&self) -> &str {
        match self.kind {
            SaveLoadKind::Save => "save",
            SaveLoadKind::Load => "load",
        }
    }

    fn opened(&mut self, scene: &Canvas) {
        if self.snapshot.is_none() {
            self.snapshot = Some(scene.clone());
        }
    }

    fn thumbnail_from(&mut self, scene: &Canvas) {
        self.thumb_from = Some(scene.clone());
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                self.mouse = (x, y);
                self.update_hover(ctx);
            }
            Input::Down(x, y) => {
                self.mouse = (x, y);
                let before = self.hover;
                self.update_hover(ctx);
                // The click goes to what is under the pointer now.
                let _ = before;
                self.activate(ctx);
            }
            Input::Up(..) => {}
            Input::Key(KeyCode::Enter | KeyCode::Space) => self.activate(ctx),
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => self.back(ctx),
            Input::Wheel(d) if self.popup.is_none() => {
                // A positive wheel value is up (Read: the window procedure
                // sends the wheel up event when the wheel word is positive).
                if d > 0 {
                    self.turn(-1);
                } else if d < 0 {
                    self.turn(1);
                }
            }
            Input::Key(KeyCode::PageUp) if self.popup.is_none() => self.turn(-1),
            Input::Key(KeyCode::PageDown) if self.popup.is_none() => self.turn(1),
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        self.ensure();
        if let Some(s) = &self.snapshot {
            if s.width == canvas.width && s.height == canvas.height {
                canvas.rgba.clone_from(&s.rgba);
            }
        }
        if self.popup.is_some() {
            self.draw_popup(canvas);
            return;
        }
        let l = &self.look;
        // Every part of the picture: save_base is a composition whose first
        // part is only a small piece and whose second is the whole art.
        if let Some(b) = &l.base {
            blit(canvas, b, 0, 0, 255);
        }
        let d = self.data.borrow();
        for (i, c) in d.cells.iter().enumerate() {
            let Some(&(x, y)) = l.cell_pos.get(i) else {
                break;
            };
            let at = (x + l.thumb_off.0, y + l.thumb_off.1);
            if let Some(t) = &c.thumb {
                put_thumb(canvas, t, l.thumb, at);
            }
            if !c.enabled {
                if c.slot == 0 {
                    l.auto_only.draw(canvas, 0, (x, y));
                } else {
                    l.no_data.draw(canvas, 0, (x, y));
                }
            } else if c.info.is_none() {
                l.no_data.draw(canvas, 0, (x, y));
            } else if self.kind == SaveLoadKind::Save && c.slot == 0 {
                l.auto_only.draw(canvas, 0, (x, y));
            }
        }
        if let Target::Cell(i) = self.target(self.hover) {
            if let (Some(&(x, y)), Some(c)) = (l.cell_pos.get(i), d.cells.get(i)) {
                l.select_frame.draw(canvas, 0, (x, y));
                self.draw_preview(ctx, canvas, c);
            }
        }
        for (i, b) in l.pages.iter().enumerate() {
            let hov = self.target(self.hover) == Target::Page(i);
            let k = if d.page == i {
                FRAME_CURRENT
            } else if hov {
                FRAME_HOVER
            } else {
                FRAME_NORMAL
            };
            b.draw(canvas, k, (0, 0));
        }
        if let (Some(p), Some(pic)) = (
            l.sort_pos.get(d.sort as usize).copied().flatten(),
            l.lamp.pic.as_ref().and_then(|p| p.first()),
        ) {
            blit_part(canvas, pic, p.0, p.1, 255);
        }
        for (k, b) in [
            (SaveLoadKind::Save, &l.save_mode),
            (SaveLoadKind::Load, &l.load_mode),
        ] {
            let fixed = self.mode_frame(k);
            let hov = self.target(self.hover) == Target::Mode(k);
            b.draw(
                canvas,
                if fixed >= FRAME_CURRENT || !hov {
                    fixed
                } else {
                    FRAME_HOVER
                },
                (0, 0),
            );
        }
        for (t, b) in [
            (Target::Back, &l.back),
            (Target::Title, &l.title),
            (Target::Exit, &l.exit),
        ] {
            let hov = self.target(self.hover) == t;
            b.draw(canvas, if hov { FRAME_HOVER } else { FRAME_NORMAL }, (0, 0));
        }
    }
}

/// Copies a top-down RGBA thumbnail into the canvas (opaque).
fn put_thumb(canvas: &mut Canvas, t: &[u8], size: (u32, u32), at: (i32, i32)) {
    for y in 0..size.1 as i32 {
        let cy = at.1 + y;
        if cy < 0 || cy >= canvas.height as i32 {
            continue;
        }
        for x in 0..size.0 as i32 {
            let cx = at.0 + x;
            if cx < 0 || cx >= canvas.width as i32 {
                continue;
            }
            let s = (y as usize * size.0 as usize + x as usize) * 4;
            let d = (cy as usize * canvas.width as usize + cx as usize) * 4;
            canvas.rgba[d..d + 4].copy_from_slice(&t[s..s + 4]);
        }
    }
}

impl SaveLoad {
    fn draw_popup(&self, canvas: &mut Canvas) {
        let v = &self.look.viewer;
        v.base.draw(canvas, 0, (0, 0));
        v.ok.draw(canvas, if self.popup_hover == 1 { 2 } else { 1 }, (0, 0));
        v.cancel
            .draw(canvas, if self.popup_hover == 2 { 2 } else { 1 }, (0, 0));
    }

    /// Draws `s` with the digit font: each character at `pos` plus
    /// `step * index`.
    fn draw_chars(&self, canvas: &mut Canvas, s: &str, pos: (i32, i32), step: i32, sep: u32) {
        let v = &self.look.viewer;
        for (i, ch) in s.chars().enumerate() {
            let k = match ch {
                '0'..='9' => ch as u32 - '0' as u32,
                '/' | ':' => sep,
                _ => continue,
            };
            v.numbers.draw(canvas, k, (pos.0 + step * i as i32, pos.1));
        }
    }

    /// A number with the given strip, units first, going by `step`.
    fn draw_number(canvas: &mut Canvas, strip: &Strip, mut n: u32, pos: (i32, i32), step: i32) {
        let mut x = pos.0;
        loop {
            strip.draw(canvas, n % 10, (x - strip.pos.0, pos.1 - strip.pos.1));
            n /= 10;
            if n == 0 {
                break;
            }
            x += step;
        }
    }

    fn draw_preview(&self, ctx: &DrawCtx, canvas: &mut Canvas, c: &CellData) {
        let l = &self.look;
        let v = &l.viewer;
        if let Some(t) = &c.thumb {
            put_thumb(canvas, t, l.thumb, v.thumbnail);
        }
        v.no_header.draw(canvas, 0, (0, 0));
        Self::draw_number(canvas, &v.numbers, c.slot, v.slot_no.0, v.slot_no.1);
        let Some(info) = &c.info else { return };
        if !info.date.starts_with('-') {
            self.draw_chars(canvas, &info.date, v.date.0, v.date.1, FONT_SLASH);
            self.draw_chars(canvas, &info.time, v.time.0, v.time.1, FONT_COLON);
        }
        let rule = DayRule {
            border: v.day_sp_border,
            adjustment: v.day_adjustment,
            max: v.day_no_max,
            step: v.day_no_offset,
            week_no: v.week_no.pic.is_some(),
            week_day: v.week_day.pic.is_some(),
        };
        let plan = day_plan(info.day, &rule);
        let frame = |s: &Strip, k: i32| {
            if (0..s.frames as i32).contains(&k) {
                k as u32
            } else {
                0
            }
        };
        if let Some(k) = plan.sp {
            v.day_sp.draw(canvas, frame(&v.day_sp, k), (0, 0));
        }
        if plan.unit {
            v.day_unit.draw(canvas, 0, (0, 0));
        }
        if let Some(k) = plan.week_no {
            v.week_no.draw(canvas, frame(&v.week_no, k), (0, 0));
        }
        if let Some(k) = plan.week_day {
            v.week_day.draw(canvas, frame(&v.week_day, k), (0, 0));
        }
        for (i, d) in plan.digits.iter().enumerate() {
            let off = (v.day_no_offset * i as i32, 0);
            v.day_no.draw(canvas, frame(&v.day_no, *d), off);
        }
        if info.zone > 0 {
            v.time_zone.draw(canvas, info.zone as u32, (0, 0));
        }
        self.draw_text(ctx, canvas, &info.text);
        self.draw_caption(ctx, canvas, info);
    }

    /// The caption of a slot: the display name of the label the slot was
    /// saved in, in `【】より`. `None` for a label without a name.
    fn caption_text(&self, vm: &Vm, info: &Info) -> Option<String> {
        if info.flags != -1 || info.label < 0 {
            return None;
        }
        let label = vm.script().label_name(info.label as usize).ok()?;
        let name = self.look.scene_names.as_ref()?.get(&label)?;
        Some(format!("【{name}】より"))
    }

    /// `【name】より` under the preview, when the label the slot was saved in
    /// has a name. Only the plain form is done: a slot with a scene chart
    /// entry (+0x48 not -1) has another text that is not known.
    fn draw_caption(&self, ctx: &DrawCtx, canvas: &mut Canvas, info: &Info) {
        let v = &self.look.viewer;
        let Some(ui) = ctx.ui else { return };
        let Some(text) = self.caption_text(ctx.vm, info) else {
            return;
        };
        let size = text::pixel_size(v.scene_size).max(1);
        let style = text::Style {
            width: size,
            height: size,
            line_length: 10_000,
            prohibited: Vec::new(),
        };
        let lay = text::layout(&text, &style, [255, 255, 255]);
        // Full-width characters take the size, others half of it.
        let width = lay
            .glyphs
            .iter()
            .map(|g| g.x + if g.ch.is_ascii() { size / 2 } else { size })
            .max()
            .unwrap_or(0);
        let x = match v.scene_align {
            1 => v.scene_pos.0 - width,
            2 => v.scene_pos.0 - width / 2,
            _ => v.scene_pos.0,
        };
        let pad = 2;
        let (bw, bh) = (width + 2 * pad, size + 2 * pad);
        let mut fill = text::Bitmap::new(bw, bh);
        let mut edge = text::Bitmap::new(bw, bh);
        let argb = |c: u32| ([(c >> 16) as u8, (c >> 8) as u8, c as u8], (c >> 24) as u8);
        let (fill_rgb, fill_a) = argb(v.scene_color);
        let (edge_rgb, edge_a) = argb(v.scene_edge);
        let face = ui.fonts().face_for(lay.glyphs.iter().map(|p| p.ch));
        for p in &lay.glyphs {
            let Some(g) = ui.fonts().glyph_in(face, p.ch, size, p.scale) else {
                continue;
            };
            let (gx, gy) = (pad + p.x + g.dx, pad + p.y + g.dy);
            for j in 0..g.h as i32 {
                for i in 0..g.w as i32 {
                    let a = g.a[j as usize * g.w + i as usize];
                    if a == 0 {
                        continue;
                    }
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            put_max(&mut edge, gx + i + dx, gy + j + dy, edge_rgb, a, edge_a);
                        }
                    }
                    put_max(&mut fill, gx + i, gy + j, fill_rgb, a, fill_a);
                }
            }
        }
        for bmp in [edge, fill] {
            let part = Part {
                x: 0,
                y: 0,
                width: bmp.w as u32,
                height: bmp.h as u32,
                rgba: bmp.rgba,
                blend: crate::picture::BLEND_ALPHA,
                opacity: 255,
            };
            blit_part(canvas, &part, x - pad, v.scene_pos.1 - pad, 255);
        }
    }

    /// The message text in its area, in the font of the game's windows.
    fn draw_text(&self, ctx: &DrawCtx, canvas: &mut Canvas, text_in: &str) {
        let v = &self.look.viewer;
        let Some(ui) = ctx.ui else { return };
        let f = &ui.cfg.font;
        let style = text::Style {
            width: v.font[1],
            height: v.font[2],
            line_length: f.line_length,
            prohibited: text::prohibited_set(&f.prohibited),
        };
        // Read: a text colour of 0 in the cfg is stored as white.
        let c = if v.text_color == 0 {
            0xFF_FFFF
        } else {
            v.text_color
        };
        let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        let mut lay = text::layout(text_in, &style, rgb);
        if self.look.text_lines > 0 && style.height > 0 {
            let max = self.look.text_lines * style.height;
            lay.glyphs.retain(|g| g.y < max);
        }
        let [x, y, w, h] = v.text_area;
        let mut bmp = text::Bitmap::new(w, h);
        text::draw_glyphs(
            &mut bmp,
            ui.fonts(),
            &lay.glyphs,
            (0, 0),
            text::pixel_size(v.font[0]),
            v.font_edge,
            0,
        );
        let part = Part {
            x: 0,
            y: 0,
            width: bmp.w as u32,
            height: bmp.h as u32,
            rgba: bmp.rgba,
            blend: crate::picture::BLEND_ALPHA,
            opacity: 255,
        };
        blit_part(canvas, &part, x, y, 255);
    }
}

/// Sets a pixel to `rgb` with the alpha `glyph * colour_alpha / 255` unless
/// it already has more.
fn put_max(bmp: &mut text::Bitmap, x: i32, y: i32, rgb: [u8; 3], glyph: u8, colour_alpha: u8) {
    if !(0..bmp.w).contains(&x) || !(0..bmp.h).contains(&y) {
        return;
    }
    let o = (y as usize * bmp.w as usize + x as usize) * 4;
    let a = (glyph as u32 * colour_alpha as u32 / 255) as u8;
    if a >= bmp.rgba[o + 3] {
        bmp.rgba[o..o + 3].copy_from_slice(&rgb);
        bmp.rgba[o + 3] = a;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::SplitMix64;
    use crate::picture::{MemAssets, BLEND_COPY};
    use crate::session::{Config, Options};
    use crate::tests::Asm;
    use bsxx_vm::Vm;

    /// Two pixels: the title button on the left, the exit button on the
    /// right.
    fn hit_picture() -> Picture {
        Picture {
            width: 2,
            height: 1,
            parts: vec![Part {
                x: 0,
                y: 0,
                width: 2,
                height: 1,
                rgba: vec![HIT_TITLE as u8, 0, 0, 255, HIT_EXIT as u8, 0, 0, 255],
                blend: BLEND_COPY,
                opacity: 255,
            }],
        }
    }

    fn load_screen() -> SaveLoad {
        SaveLoad {
            kind: SaveLoadKind::Load,
            look: Look {
                hit: Some(hit_picture()),
                ..Look::default()
            },
            dir: None,
            hash: [0; 32],
            snapshot: None,
            thumb_from: None,
            save_disabled: false,
            data: RefCell::new(Data::default()),
            mouse: (-1, -1),
            hover: -1,
            popup: None,
            popup_hover: 0,
        }
    }

    /// The box the screen pushed last.
    fn take_push(ctx: &mut ScreenCtx<'_>) -> Box<dyn Screen> {
        match ctx.take_request() {
            Some(ScreenStep::Push(s)) => s,
            _ => panic!("expected a box on top of the screen"),
        }
    }

    fn take_close(ctx: &mut ScreenCtx<'_>) -> ScreenResult {
        match ctx.take_request() {
            Some(ScreenStep::Close(r)) => r,
            _ => panic!("expected the screen to close"),
        }
    }

    /// A click: the button down and up at the same point.
    fn click(screen: &mut dyn Screen, ctx: &mut ScreenCtx<'_>, (x, y): (i32, i32)) {
        screen.input(ctx, Input::Down(x, y));
        screen.input(ctx, Input::Up(x, y));
    }

    #[test]
    fn title_and_exit_ask_first() {
        let mut assets = MemAssets::default();
        let mut options = Options::from_config(&Config::default());
        let mut rng = SplitMix64::new(1);
        let mut vm = Vm::new(Asm::new().build()).unwrap();
        let mut ctx = ScreenCtx::new(
            0,
            (640, 480),
            &mut assets,
            None,
            None,
            None,
            &mut options,
            &mut rng,
            &mut vm,
        );
        let mut s = load_screen();

        // The title button opens the box; the screen does not close.
        let mut title_box = {
            s.input(&mut ctx, Input::Move(0, 0));
            s.input(&mut ctx, Input::Down(0, 0));
            take_push(&mut ctx)
        };
        // No keeps the screen: the box closes with Resume.
        let no = title_box.buttons()[1];
        click(title_box.as_mut(), &mut ctx, no);
        assert!(matches!(take_close(&mut ctx), ScreenResult::Resume));

        // Yes resets, as the title does.
        s.input(&mut ctx, Input::Down(0, 0));
        let mut title_box = take_push(&mut ctx);
        let yes = title_box.buttons()[0];
        click(title_box.as_mut(), &mut ctx, yes);
        assert!(matches!(take_close(&mut ctx), ScreenResult::Reset));

        // The exit button asks "quit?" first; Yes quits.
        s.input(&mut ctx, Input::Move(1, 0));
        s.input(&mut ctx, Input::Down(1, 0));
        let mut exit_box = take_push(&mut ctx);
        let yes = exit_box.buttons()[0];
        click(exit_box.as_mut(), &mut ctx, yes);
        assert!(matches!(take_close(&mut ctx), ScreenResult::Quit));
    }

    #[test]
    fn caption_follows_the_label_of_the_slot() {
        let mut a = Asm::new();
        a.label("map_main");
        a.label("L01_003");
        let vm = Vm::new(a.build()).unwrap();
        let mut m = MemAssets::new();
        m.files.insert(
            "bsxx.cfg".into(),
            b"[main window]\nscene name db = scene_name\n".to_vec(),
        );
        m.scripts.insert(
            "scene_name.db".into(),
            b"{\r\n\"L01_003\": \"Name\"\r\n}\r\n".to_vec(),
        );
        let cfg = bsxx_format::cfg::Config::parse(&m.files["bsxx.cfg"]).unwrap();
        let mut screen = load_screen();
        screen.look.scene_names = scene_names(Some(&cfg), &mut m);
        let info = |label: i32, flags: i32| Info {
            label,
            flags,
            ..Info::default()
        };
        // Label 0 is `boot`, 1 `map_main` (no name), 2 `L01_003`.
        assert_eq!(
            screen.caption_text(&vm, &info(2, -1)).as_deref(),
            Some("【Name】より")
        );
        assert_eq!(screen.caption_text(&vm, &info(1, -1)), None);
        assert_eq!(screen.caption_text(&vm, &info(9, -1)), None);
        assert_eq!(screen.caption_text(&vm, &info(-1, -1)), None);
        // A slot with a scene chart entry has another caption: not drawn.
        assert_eq!(screen.caption_text(&vm, &info(2, 0x105)), None);
    }
}
