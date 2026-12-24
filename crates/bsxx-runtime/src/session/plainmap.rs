//! The plain map phase (`system "map"`): the engine's own map screen, drawn
//! from `[map phase]` of `bsxx.cfg` and the places and characters of
//! `map.dat`.
//!
//! The screen shows a base picture in which the place under the pointer is
//! lit (the hit table gives the place number by its palette index), the
//! characters that stand at that place, the date and time of day and eight
//! system buttons. A click on a place with characters either picks the only
//! one (with `forsed selection`) or lets the player pick one of them. The
//! picked character's number (1 based, the position in `map.dat`) goes into
//! the first result variable of `map.dat`; a click on the next-time button
//! leaves it at -1. See docs/runtime.md.

use super::map::Var;
use super::*;
use crate::compose::{blit, blit_part};
use crate::picture::{load_picture, HitMask, IndexMap, Part, Picture};
use bsxx_format::mapdat::MapDat;
use std::cell::Cell;
use std::collections::HashMap;

/// How long the picture fades in, in ms.
const FADE_MS: u64 = 500;
/// The transition kind of the fade.
const FADE_KIND: i32 = 2;
/// System sound of a pointer entering a button.
const SE_HOVER: &str = "check";
/// The id of the first button; place numbers and icon numbers are below.
const BUTTON_ID: i32 = 999;
/// The frame of a button that cannot be used.
const FRAME_OFF: usize = 3;
/// Windows virtual key code of B, the way back from the icon choice.
const KEY_BACK: u32 = 0x42;
/// The cfg keys of the buttons, in the order of their ids.
const BUTTON_KEYS: [&str; 9] = [
    "next time",
    "qsave button",
    "qload button",
    "save button",
    "load button",
    "config button",
    "item button",
    "log button",
    "dress button",
];
/// The icon name that is a 1 by 1 empty picture.
const NO_ICON: &str = "null";
/// The stand-in for picture number 0: no picture is loaded and the icon is
/// an empty picture of size 0 by 0.
const EMPTY_ICON: &str = "";

/// A picture cut into frames of equal height, with the position the cfg
/// gives and the frame it shows (a frame the program sets only counts when
/// it exists; the last one stays otherwise).
struct Strip {
    cells: Vec<Part>,
    pos: (i32, i32),
    frame: Cell<usize>,
}

impl Strip {
    /// Reads a cfg value `name, frames, x, y`.
    fn load(assets: &mut dyn Assets, size: (u32, u32), spec: &str) -> Option<Strip> {
        let spec = spec.trim();
        let end = spec.find([',', ' ', '\t']).unwrap_or(spec.len());
        let name = &spec[..end];
        let rest: Vec<&str> = spec[end..]
            .trim_start_matches([' ', '\t'])
            .strip_prefix(',')
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .collect();
        let num = |i: usize| {
            rest.get(i)
                .and_then(|t| bsxx_format::cfg::int_value(t))
                .unwrap_or(0) as i32
        };
        let pic = load_picture(assets, name, size.0, size.1)?;
        let frames = num(0).max(1) as u32;
        let strip = super::map::split_strip(&pic, frames);
        Some(Strip {
            cells: strip.parts,
            pos: (num(1), num(2)),
            frame: Cell::new(0),
        })
    }

    /// A picture of two frames (normal, lit) by name; a picture that is
    /// not there is a blank one.
    fn icon(assets: &mut dyn Assets, size: (u32, u32), name: &str) -> Option<Strip> {
        if name == NO_ICON {
            return None;
        }
        let pic = load_picture(assets, name, size.0, size.1)?;
        let strip = super::map::split_strip(&pic, 2);
        Some(Strip {
            cells: strip.parts,
            pos: (0, 0),
            frame: Cell::new(0),
        })
    }

    fn set_frame(&self, f: usize) {
        if f < self.cells.len() {
            self.frame.set(f);
        }
    }

    /// The size of one frame.
    fn cell(&self) -> (i32, i32) {
        self.cells
            .first()
            .map_or((0, 0), |p| (p.width as i32, p.height as i32))
    }

    fn draw(&self, c: &mut Canvas, dx: i32, dy: i32) {
        if let Some(p) = self.cells.get(self.frame.get()) {
            blit_part(c, p, self.pos.0 + dx + p.x, self.pos.1 + dy + p.y, 255);
        }
    }
}

/// A system button.
struct Button {
    strip: Strip,
    mask: HitMask,
    /// 0 normal, 1 lit, 3 off.
    frame: usize,
}

/// The date and time pictures of `[map phase]`.
struct Info {
    day_var: Option<Var>,
    time_var: Option<Var>,
    border: i32,
    offset: i32,
    max: i32,
    adjust: i32,
    range: (i32, i32),
    week_no: Option<Strip>,
    week_day: Option<Strip>,
    digits: Option<Strip>,
    unit: Option<Strip>,
    special: Option<Strip>,
    zone: Option<Strip>,
}

/// What a click leads to.
enum Pick {
    None,
    /// The phase ends; the result is left as it is.
    End,
    /// The phase ends with this character.
    Choice(usize),
    Button(usize),
    /// The place with this number has characters to choose from.
    Icons(usize),
}

/// The plain map phase while it runs.
pub(super) struct PlainMap {
    data: MapDat,
    time_var: Option<Var>,
    result_vars: Vec<Option<Var>>,
    forced: bool,
    always_place: bool,
    size: (u32, u32),
    hit: IndexMap,
    frame_pic: Option<Strip>,
    info: Info,
    places: Vec<Option<Strip>>,
    buttons: Vec<Option<Button>>,
    icons: HashMap<String, Option<Strip>>,
    // Set by `begin`.
    base: Canvas,
    over: Canvas,
    on: Canvas,
    /// Per place: the characters (number, icon name) that stand there.
    stand: Vec<Vec<(usize, String)>>,
    // State.
    /// The icon choice is on: the place that was picked.
    chosen: Option<usize>,
    /// The icons of the choice: x, y, width, height.
    rects: Vec<[i32; 4]>,
    /// The place number, icon number, or 999 + button; -1 for nothing; -2
    /// before the first update.
    hover: i32,
    /// The screen before the fade, and when the fade began.
    from: Canvas,
    fade_from_ms: Option<u64>,
    /// A screen of the system buttons covers the phase.
    covered: bool,
}

impl PlainMap {
    /// The id under a point.
    fn hit_id(&self, p: (i32, i32)) -> i32 {
        let mut id = -1;
        if self.chosen.is_none() {
            id = self.hit.at(p.0, p.1);
        } else {
            for (i, r) in self.rects.iter().enumerate() {
                if p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3] {
                    id = i as i32;
                }
            }
        }
        for (i, b) in self.buttons.iter().enumerate() {
            let Some(b) = b else { continue };
            if b.frame != FRAME_OFF && b.mask.at(p.0 - b.strip.pos.0, p.1 - b.strip.pos.1) {
                id = BUTTON_ID + i as i32;
                break;
            }
        }
        id
    }

    /// Updates the lit buttons for the id under the pointer; returns
    /// whether a button was just entered.
    fn light(&mut self, id: i32) -> bool {
        let mut entered = false;
        for (i, b) in self.buttons.iter_mut().enumerate() {
            let Some(b) = b else { continue };
            if b.frame == FRAME_OFF {
                continue;
            }
            let lit = usize::from(id == BUTTON_ID + i as i32);
            if lit == 1 && b.frame != 1 {
                entered = true;
            }
            b.frame = lit;
        }
        entered
    }

    /// Blends the base: where the hit table holds `id`, the overlay shows.
    fn compose(&self, id: i32, overlay: &Canvas) -> Canvas {
        let mut c = self.base.clone();
        let same = self.hit.width == c.width
            && self.hit.height == c.height
            && overlay.rgba.len() == c.rgba.len();
        if id >= 0 && same {
            for (i, &ix) in self.hit.idx.iter().enumerate() {
                if ix as i8 as i32 == id {
                    c.rgba[i * 4..i * 4 + 4].copy_from_slice(&overlay.rgba[i * 4..i * 4 + 4]);
                }
            }
        }
        c
    }

    fn icon(&self, name: &str) -> Option<&Strip> {
        self.icons.get(name).and_then(Option::as_ref)
    }

    /// The icons of a place: the offset they are drawn at and their names.
    fn place_icons(&self, place: usize) -> Vec<(i32, i32, &str)> {
        let Some(p) = self.data.places.get(place) else {
            return Vec::new();
        };
        let list = &self.stand[place];
        list.iter()
            .enumerate()
            .map(|(k, (_, name))| {
                let (dx, dy) = p.slot(list.len(), k).unwrap_or((0, 0));
                (p.x as i32 + dx, p.y as i32 + dy, name.as_str())
            })
            .collect()
    }

    /// The picture of the phase as it is now. `day` and `time` are the
    /// values of the variables of the date and time pictures.
    fn render(&self, day: Option<i32>, time: Option<i32>) -> Canvas {
        let place = self.chosen.or_else(|| {
            usize::try_from(self.hover)
                .ok()
                .filter(|&i| i < self.data.places.len())
        });
        let mut c = match self.chosen {
            Some(p) => self.compose(p as i32, &self.on),
            None => self.compose(self.hover, &self.over),
        };
        if let Some(p) = place {
            let list = &self.stand[p];
            let n = list.len();
            if let Some(Some(pic)) = self.places.get(p) {
                if !self.always_place || n > 0 {
                    if n > 0 {
                        pic.set_frame(n - 1);
                    }
                    let q = &self.data.places[p];
                    pic.draw(&mut c, q.x as i32, q.y as i32);
                }
            }
            if self.chosen.is_some() {
                for (k, (r, (_, name))) in self.rects.iter().zip(list).enumerate() {
                    if let Some(s) = self.icon(name) {
                        s.set_frame(usize::from(self.hover == k as i32));
                        s.draw(&mut c, r[0], r[1]);
                    }
                }
            } else {
                for (x, y, name) in self.place_icons(p) {
                    if let Some(s) = self.icon(name) {
                        s.set_frame(0);
                        s.draw(&mut c, x, y);
                    }
                }
            }
        }
        if let Some(f) = &self.frame_pic {
            f.draw(&mut c, 0, 0);
        }
        self.draw_info(&mut c, day, time);
        for b in self.buttons.iter().flatten() {
            b.strip.set_frame(b.frame);
            b.strip.draw(&mut c, 0, 0);
        }
        for px in c.rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        c
    }

    /// The date: a special picture on a multiple of the border, else the
    /// unit, the week and the day of the week and the number; then the time
    /// of day.
    fn draw_info(&self, c: &mut Canvas, day: Option<i32>, time: Option<i32>) {
        let i = &self.info;
        if let Some(d) = day.filter(|&d| d >= 0) {
            if i.border > 0 && d % i.border == 0 {
                if let Some(s) = &i.special {
                    s.set_frame((d / i.border) as usize);
                    s.draw(c, 0, 0);
                }
            } else if d > 0 {
                let d = d.wrapping_add(i.adjust);
                if let Some(s) = &i.unit {
                    s.draw(c, 0, 0);
                }
                let mut number = d;
                if let Some(s) = &i.week_no {
                    s.set_frame((d / 7).max(0) as usize);
                    s.draw(c, 0, 0);
                }
                if let Some(s) = &i.week_day {
                    s.set_frame((d - d / 7 * 7).max(0) as usize);
                    s.draw(c, 0, 0);
                    number = d / 7 + 1;
                }
                if i.max > 0 && number > i.max {
                    number = i.max;
                }
                if i.offset != 0 {
                    if let Some(s) = &i.digits {
                        let mut x = 0;
                        loop {
                            s.set_frame((number % 10).max(0) as usize);
                            s.draw(c, x, 0);
                            number /= 10;
                            if number == 0 {
                                break;
                            }
                            x += i.offset;
                        }
                    }
                }
            }
        }
        if let (Some(t), Some(s)) = (time.filter(|&t| t > 0), &i.zone) {
            if i.range == (0, 0) {
                s.set_frame(t as usize);
                s.draw(c, 0, 0);
            } else if t >= i.range.0 && t <= i.range.1 {
                s.set_frame((t - i.range.0) as usize);
                s.draw(c, 0, 0);
            }
        }
    }

    /// What a press at the current hover does.
    fn pick(&self) -> Pick {
        let id = self.hover;
        if id < 0 {
            return Pick::None;
        }
        if id > BUTTON_ID {
            return Pick::Button((id - BUTTON_ID) as usize);
        }
        match self.chosen {
            None => {
                // An id past the places, the next-time button among them,
                // ends the phase with no choice.
                let Some(list) = self.stand.get(id as usize) else {
                    return Pick::End;
                };
                match list.len() {
                    0 => Pick::None,
                    1 if self.forced => Pick::Choice(list[0].0),
                    _ => Pick::Icons(id as usize),
                }
            }
            Some(p) => match self.stand[p].get(id as usize) {
                Some(&(ch, _)) => Pick::Choice(ch),
                None => Pick::None,
            },
        }
    }
}

fn cfg_value<'a>(s: &'a Session, key: &str) -> Option<&'a str> {
    s.game_cfg().and_then(|c| c.get("map phase", key))
}

fn cfg_int(s: &Session, key: &str) -> i32 {
    cfg_value(s, key)
        .and_then(bsxx_format::cfg::int_value)
        .unwrap_or(0) as i32
}

fn cfg_pair(s: &Session, key: &str) -> Option<(i32, i32)> {
    let v = cfg_value(s, key)?;
    let mut it = v.split(',').map(|t| bsxx_format::cfg::int_value(t.trim()));
    Some((it.next()?? as i32, it.next()?? as i32))
}

fn flat(pic: &Picture, size: (u32, u32)) -> Canvas {
    let mut c = Canvas::new(size.0, size.1);
    blit(&mut c, pic, 0, 0, 255);
    c
}

/// The UI mode a slot saved during the plain map phase stores (Read).
pub const UI_MODE_PLAIN_MAP: u32 = 7;

/// The UI mode of a slot saved while a custom state is open (Read).
pub const UI_MODE_STATE: u32 = 10;

impl Session {
    /// Whether the plain map phase is running.
    pub fn plain_map_active(&self) -> bool {
        self.pmap.is_some()
    }

    /// `system "map"`: stores skip and auto, puts the windows away and
    /// shows the map. A map that cannot be set up is reported and the
    /// script goes on.
    pub fn plain_map(&mut self) {
        self.plain_map_start(true);
    }

    /// A slot saved in the phase (UI mode 7) goes back into it: the begin
    /// runs again, fade included (Read: the load calls the phase's begin;
    /// the characters come from the variables).
    pub(crate) fn plain_map_after_load(&mut self) {
        self.plain_map_start(true);
    }

    fn plain_map_start(&mut self, fade: bool) {
        let mut p = match self.pmap_load() {
            Ok(p) => p,
            Err(e) => {
                self.report(format!("map: {e}"));
                return;
            }
        };
        p.from = self.snapshot_scene();
        if let Err(e) = self.pmap_begin(&mut p) {
            self.report(format!("map: {e}"));
            return;
        }
        p.fade_from_ms = fade.then_some(self.now_ms);
        self.flags_stored = (self.skip, self.auto);
        self.skip = false;
        self.auto = false;
        self.auto_deadline = None;
        self.windows = [false; 4];
        self.wait = Wait::Map;
        self.pointer = (-1, -1);
        self.pmap = Some(p);
        self.pmap_update();
    }

    /// Reads `map.dat` and the pictures and keys that do not change.
    fn pmap_load(&mut self) -> std::result::Result<PlainMap, String> {
        let size = (self.config.width, self.config.height);
        let Some(file) = cfg_value(self, "outsource").map(str::to_string) else {
            return Err(
                "[map phase] has no outsource (map.dat); the map without it is not done".into(),
            );
        };
        let bytes = self
            .assets
            .file(&file)
            .ok_or_else(|| format!("{file} is not found"))?;
        let data = MapDat::parse(&bytes).map_err(|e| format!("{file}: {e}"))?;
        let get = |s: &Session, key: &str| cfg_value(s, key).map(str::to_string);
        let hit_name = get(self, "hit table").ok_or("no hit table")?;
        let hit_name = hit_name
            .split([',', ' ', '\t'])
            .next()
            .unwrap_or("")
            .to_string();
        let hit = self
            .assets
            .index_map(&hit_name)
            .ok_or_else(|| format!("hit table {hit_name:?} is not an 8-bit picture"))?;
        let load = |s: &mut Session, key: &str| -> Option<Strip> {
            let spec = get(s, key)?;
            Strip::load(s.assets.as_mut(), size, &spec)
        };
        let frame_pic = load(self, "frame");
        let info = Info {
            day_var: get(self, "date").and_then(|n| self.find_var(&n)),
            time_var: get(self, "time").and_then(|n| self.find_var(&n)),
            border: cfg_int(self, "day sp border"),
            offset: cfg_int(self, "day no offset"),
            max: cfg_int(self, "day no max"),
            adjust: cfg_int(self, "day adjustment"),
            range: cfg_pair(self, "time zone range").unwrap_or((0, 0)),
            week_no: load(self, "week no"),
            week_day: load(self, "week day"),
            digits: load(self, "day no"),
            unit: load(self, "day unit"),
            special: load(self, "day sp"),
            zone: load(self, "time zone"),
        };
        let mut places = Vec::new();
        for n in 1..=data.places.len() {
            places.push(load(self, &format!("plase_{n}")));
        }
        let mut buttons = Vec::new();
        for key in BUTTON_KEYS {
            let Some(spec) = get(self, key) else {
                buttons.push(None);
                continue;
            };
            let Some(strip) = Strip::load(self.assets.as_mut(), size, &spec) else {
                buttons.push(None);
                continue;
            };
            let name = spec.split([',', ' ', '\t']).next().unwrap_or("");
            let mask = self
                .assets
                .hit_mask(&format!("{name}_hit"))
                .ok_or_else(|| format!("hit picture {name}_hit is not found"))?;
            buttons.push(Some(Button {
                strip,
                mask,
                frame: 0,
            }));
        }
        let result_vars = data.results.iter().map(|n| self.find_var(n)).collect();
        let time_var = self.find_var(&data.time_var);
        Ok(PlainMap {
            forced: cfg_int(self, "forsed selection") != 0,
            always_place: cfg_int(self, "displayed with icon") != 0,
            time_var,
            result_vars,
            size,
            hit,
            frame_pic,
            info,
            places,
            buttons,
            icons: HashMap::new(),
            base: Canvas::new(size.0, size.1),
            over: Canvas::new(size.0, size.1),
            on: Canvas::new(size.0, size.1),
            stand: vec![Vec::new(); data.places.len()],
            data,
            chosen: None,
            rects: Vec::new(),
            hover: -2,
            from: Canvas::new(size.0, size.1),
            fade_from_ms: None,
            covered: false,
        })
    }

    /// What the begin of the phase does, and again each time a screen of
    /// the buttons closes: the result variables take -1, the base pictures
    /// are chosen by the time of day, the characters take their places and
    /// the choice of an icon is left.
    fn pmap_begin(&mut self, p: &mut PlainMap) -> std::result::Result<(), String> {
        for v in p.result_vars.iter().flatten() {
            if let Some(slot) = self.var_mut(*v) {
                *slot = -1;
            }
        }
        let time = p
            .time_var
            .and_then(|v| self.var_get(v))
            .ok_or_else(|| format!("the time variable {:?} is not found", p.data.time_var))?;
        let tidx = if p.data.times.is_empty() {
            None
        } else {
            Some(
                p.data
                    .times
                    .iter()
                    .position(|&t| t == time)
                    .ok_or_else(|| format!("time zone {time} is not in map.dat"))?,
            )
        };
        let value = |n: &str| self.find_var(n).and_then(|v| self.var_get(v));
        let stand = match tidx {
            Some(t) => p.data.stand(t, &value),
            None => vec![Vec::new(); p.data.places.len()],
        };
        let mut named = Vec::with_capacity(stand.len());
        for l in stand {
            let mut list = Vec::with_capacity(l.len());
            for (ch, pic) in l {
                // Read: picture number 0 loads nothing (the icon stays an
                // empty picture); a number past the name list is an error.
                let name =
                    match usize::from(pic) {
                        0 => EMPTY_ICON.to_string(),
                        n => p.data.names.get(n - 1).cloned().ok_or_else(|| {
                            format!("the icon number {n} is not in the name list")
                        })?,
                    };
                list.push((ch, name));
            }
            named.push(list);
        }
        p.stand = named;
        let size = p.size;
        for l in &p.stand {
            for (_, name) in l {
                if !p.icons.contains_key(name) {
                    let s = Strip::icon(self.assets.as_mut(), size, name);
                    // Read: an icon picture that is not found fails the
                    // begin.
                    if s.is_none() && name != NO_ICON && name != EMPTY_ICON {
                        return Err(format!("the icon picture {name:?} is not found"));
                    }
                    p.icons.insert(name.clone(), s);
                }
            }
        }
        // The base pictures: a time range of the cfg that holds the time
        // gives its own set.
        let mut keys = ["base", "base over", "base on"].map(str::to_string);
        if time != -1 {
            let mut k = 0;
            while let Some((lo, hi)) = cfg_pair(self, &format!("time range{k}")) {
                if time >= lo && time <= hi {
                    keys = ["base by time", "base over by time", "base on by time"]
                        .map(|s| format!("{s}{k}"));
                    break;
                }
                k += 1;
            }
        }
        let mut canvases = Vec::new();
        for key in &keys {
            let name = cfg_value(self, key)
                .ok_or_else(|| format!("no {key}"))?
                .to_string();
            let name = name
                .split([',', ' ', '\t'])
                .next()
                .unwrap_or("")
                .to_string();
            let pic = load_picture(self.assets.as_mut(), &name, size.0, size.1)
                .ok_or_else(|| format!("the picture {name:?} of {key} is not found"))?;
            canvases.push(flat(&pic, size));
        }
        p.on = canvases
            .pop()
            .unwrap_or_else(|| Canvas::new(size.0, size.1));
        p.over = canvases
            .pop()
            .unwrap_or_else(|| Canvas::new(size.0, size.1));
        p.base = canvases
            .pop()
            .unwrap_or_else(|| Canvas::new(size.0, size.1));
        if let (Some(f), Some(t)) = (&p.frame_pic, tidx) {
            f.set_frame(t);
        }
        p.chosen = None;
        p.rects.clear();
        p.hover = -2;
        for b in p.buttons.iter_mut().flatten() {
            b.frame = 0;
        }
        Ok(())
    }

    /// The pointer's state against the screen: the lit place or button.
    fn pmap_update(&mut self) {
        let Some(mut p) = self.pmap.take() else {
            return;
        };
        let id = p.hit_id(self.pointer);
        if id != p.hover {
            p.hover = id;
            if p.light(id) {
                self.play_sys(SE_HOVER);
            }
        }
        self.pmap = Some(p);
    }

    /// One frame: after a screen of a button closed the map begins again.
    pub(super) fn pmap_frame(&mut self) {
        let Some(mut p) = self.pmap.take() else {
            return;
        };
        if p.covered && self.screens.is_empty() {
            p.covered = false;
            if let Err(e) = self.pmap_begin(&mut p) {
                self.report(format!("map: {e}"));
                self.pmap = Some(p);
                self.pmap_end();
                return;
            }
            p.fade_from_ms = None;
        }
        self.pmap = Some(p);
        self.pmap_update();
    }

    /// Ends the phase: skip and auto come back and the script goes on.
    fn pmap_end(&mut self) {
        self.pmap = None;
        (self.skip, self.auto) = self.flags_stored;
        self.wait = Wait::None;
        self.pointer = (-1, -1);
    }

    /// Input outside a screen.
    pub(super) fn pmap_input(&mut self, ev: Input) {
        if self.pmap.is_none() || self.wait != Wait::Map {
            return;
        }
        match ev {
            Input::Move(x, y) => {
                self.pointer = (x, y);
                self.pmap_update();
            }
            Input::Down(x, y) => {
                self.pointer = (x, y);
                self.pmap_update();
                self.pmap_press();
            }
            // Read: the mouse mapping gives the right button the key B.
            Input::RightDown(..) | Input::Key(crate::screens::KeyCode::Other(KEY_BACK)) => {
                if let Some(p) = &mut self.pmap {
                    if p.chosen.take().is_some() {
                        p.rects.clear();
                        p.hover = -2;
                        if let Some(Some(b)) = p.buttons.first_mut() {
                            b.frame = 0;
                        }
                    }
                }
                self.pmap_update();
            }
            _ => {}
        }
    }

    fn pmap_press(&mut self) {
        let Some(mut p) = self.pmap.take() else {
            return;
        };
        match p.pick() {
            Pick::None => self.pmap = Some(p),
            Pick::End => {
                self.pmap = Some(p);
                self.pmap_end();
            }
            Pick::Choice(ch) => {
                if let Some(Some(v)) = p.result_vars.first() {
                    if let Some(slot) = self.var_mut(*v) {
                        *slot = ch as i32;
                    }
                }
                self.pmap = Some(p);
                self.pmap_end();
            }
            // The place with characters: the icons are made the choice.
            Pick::Icons(place) => {
                let list = &p.stand[place];
                p.rects = (0..list.len())
                    .map(|k| {
                        let (x, y) = p.data.places[place]
                            .slot(list.len(), k)
                            .map_or((0, 0), |(dx, dy)| (dx, dy));
                        let empty = list[k].1 == EMPTY_ICON;
                        let (w, h) = p
                            .icon(&list[k].1)
                            .map_or(if empty { (0, 0) } else { (1, 1) }, Strip::cell);
                        [
                            p.data.places[place].x as i32 + x,
                            p.data.places[place].y as i32 + y,
                            w,
                            h,
                        ]
                    })
                    .collect();
                p.chosen = Some(place);
                p.hover = -2;
                if let Some(Some(b)) = p.buttons.first_mut() {
                    if b.strip.cells.len() > FRAME_OFF {
                        b.frame = FRAME_OFF;
                    }
                }
                self.pmap = Some(p);
                self.pmap_update();
            }
            Pick::Button(n) => {
                self.pmap = Some(p);
                self.pmap_button(n);
            }
        }
    }

    /// A system button (1 quick save to 8 dress; 0, the next-time button,
    /// is a click on the map itself).
    fn pmap_button(&mut self, n: usize) {
        let open = |s: &mut Session, cmd: &str| {
            s.open_named(cmd);
        };
        match n {
            1 => {
                let done = self.pmap_quick_save();
                self.play_sys(if done { "done" } else { "cancel" });
            }
            2 => {
                let done = match self.quick_load() {
                    Ok(()) => true,
                    Err(e) => {
                        self.report(format!("quick load: {e}"));
                        false
                    }
                };
                self.play_sys(if done { "done" } else { "cancel" });
            }
            3 => open(self, "open save"),
            4 => open(self, "open load"),
            5 => open(self, "open config"),
            6 => {
                self.open_status();
            }
            7 => open(self, "open backlog"),
            8 => {
                self.open_dress();
            }
            _ => {}
        }
        if self.screen_open() {
            if let Some(p) = &mut self.pmap {
                p.covered = true;
            }
        }
    }

    fn pmap_quick_save(&mut self) -> bool {
        if self.options.save_dir.is_none() {
            self.report("quick save: the save folder is not set");
            return false;
        }
        let size = crate::screens::saveload::thumbnail_size(
            self.game_cfg(),
            (self.config.width, self.config.height),
        );
        let scene = self.thumbnail_scene();
        let thumbnail = crate::screens::saveload::make_thumbnail(&scene, size);
        match self.quick_save(thumbnail) {
            Ok(()) => true,
            Err(e) => {
                self.report(format!("quick save: {e}"));
                false
            }
        }
    }

    /// The screen while the phase runs, over the scene `scene` (which is
    /// the picture the fade starts from only when the phase began).
    pub(super) fn pmap_canvas(&self, scene: Canvas) -> Canvas {
        let Some(p) = &self.pmap else { return scene };
        let val = |v: Option<Var>| v.and_then(|v| self.var_get(v));
        let map = p.render(val(p.info.day_var), val(p.info.time_var));
        let Some(t0) = p.fade_from_ms else { return map };
        let level = (self.now_ms.saturating_sub(t0) * 255 / FADE_MS) as i32;
        if level >= 255 || p.from.rgba.len() != map.rgba.len() {
            return map;
        }
        let mut out = p.from.clone();
        crate::transition::render(FADE_KIND, level, &p.from, &map, None, &mut out);
        out
    }
}
