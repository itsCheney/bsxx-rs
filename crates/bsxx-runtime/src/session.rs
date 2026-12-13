//! The engine: runs the VM's engine opcodes against the layer list, the
//! clock and the waits.

use crate::actions::{Motion, Task, Tasks};
use crate::clock::{Rng, SplitMix64};
use crate::compose::{compose, Canvas};
use crate::layers::{Layers, State};
use crate::picture::{load_picture, Assets, Picture};
use crate::trace::{trace_args, trace_call};
use crate::transition;
use bsxx_trace::{Arg, Call};
use bsxx_vm::{opcodes, Choice, Error, Fetched, Vm};
use std::collections::BTreeMap;
use std::rc::Rc;

pub type Result<T> = std::result::Result<T, Error>;

/// Most layers a script may make by padding; a larger number is refused.
const MAX_LAYERS: i32 = 1024;

/// Kinds a `image_change` accepts.
const CHANGE_KINDS: [i32; 8] = [2, 3, 0xB, 0xE, 0xF, 0x91, 0xA0, 0xB0];

#[derive(Debug, Clone)]
pub struct Config {
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    /// Virtual milliseconds one frame takes.
    pub frame_ms: u32,
    /// How long an auto-advanced message waits. Guess: the original works
    /// this out from the text and the voice.
    pub auto_ms: u32,
    /// Hair mode: the hair picture of a character is drawn (default on in
    /// the game; the player can switch it).
    pub hair: bool,
    /// Text added to a body name to get its hair picture. Comes from
    /// bsxx.cfg ([main window] `hair suffix`); not read yet.
    pub hair_suffix: String,
    /// Frames in the eye strip of a face. Comes from bsxx.cfg ([bustup
    /// setting] `eye pattern`); Guess until the cfg reader lands.
    pub eye_frames: u32,
    /// Number of outfit stages (0 to this minus 1). Comes from bsxx.cfg
    /// ([bustup setting] `max strip`); Guess until the cfg reader lands.
    pub outfit_stages: u32,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            width: 800,
            height: 600,
            seed: 0,
            frame_ms: 1,
            auto_ms: 2000,
            hair: true,
            hair_suffix: "_hair".to_string(),
            eye_frames: 6,
            outfit_stages: 7,
        }
    }
}

/// What the engine is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    None,
    /// A message, until a click (or the auto deadline).
    Message,
    Select,
    /// Until the virtual clock reaches the deadline.
    Timer(u64),
    /// Until layer actions and the view movement are done.
    Effects,
    /// Until a click.
    Forever,
}

/// Something the engine did that a caller (a window, a sound device, a test)
/// may want to see.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Sound {
        opcode: u8,
        name: &'static str,
        args: Vec<Arg>,
    },
    System(String),
    System2(String),
    Lua(String),
    CgSeen(String),
    SceneMark(i32),
    Message {
        name: Option<String>,
        text: String,
    },
    /// The registered choices: number and text.
    Select(Vec<(i32, String)>),
    Quit,
    Reset,
    /// Something the runtime does not do yet; sent once per distinct text.
    Unsupported(String),
}

/// Runs the named engine commands of opcode 0x37.
pub trait Host {
    /// Returns whether the command was handled.
    fn system(&mut self, cmd: &str, rng: &mut dyn Rng) -> bool {
        let _ = (cmd, rng);
        false
    }
}

/// Why [`Session::run_until_blocked`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Message,
    Select,
    Forever,
    Quit,
    Time,
}

struct Transition {
    id: i32,
    start_ms: u64,
    dur_ms: f64,
    /// Progress, 0 to 255.
    p: i32,
    old: Canvas,
    new: Canvas,
    rule: Option<Canvas>,
}

/// The view offset, which moves the whole picture.
#[derive(Debug, Clone, Copy, Default)]
struct View {
    cur: (i32, i32),
    target: (i32, i32),
    start: (i32, i32),
    start_ms: u64,
    dur_ms: f64,
}

pub struct Session {
    pub vm: Vm,
    pub layers: Layers,
    pub tasks: Tasks,
    pub config: Config,
    /// Virtual clock.
    pub now_ms: u64,
    pub wait: Wait,
    pub windows: [bool; 4],
    pub skip: bool,
    pub auto: bool,
    /// The last message shown: name and text.
    pub message: Option<(Option<String>, String)>,
    /// How often each choice number was picked.
    pub picks: BTreeMap<i32, u32>,
    pub events: Vec<Event>,
    /// Unsupported things seen, with how often.
    pub unsupported: BTreeMap<String, u32>,
    /// Keep a trace call for every fetch.
    pub trace: bool,
    assets: Box<dyn Assets>,
    rng: Box<dyn Rng>,
    host: Option<Box<dyn Host>>,
    display: Canvas,
    transition: Option<Transition>,
    view: View,
    choices: Vec<Choice>,
    auto_deadline: Option<u64>,
    calls: Vec<Call>,
    quit: bool,
}

fn vm_error(what: impl std::fmt::Display) -> Error {
    Error::Format(what.to_string())
}

impl Session {
    pub fn new(vm: Vm, assets: Box<dyn Assets>, config: Config) -> Session {
        Session {
            vm,
            layers: Layers::new(),
            tasks: Tasks::default(),
            now_ms: 0,
            wait: Wait::None,
            windows: [false; 4],
            skip: false,
            auto: false,
            message: None,
            picks: BTreeMap::new(),
            events: Vec::new(),
            unsupported: BTreeMap::new(),
            trace: false,
            assets,
            rng: Box::new(SplitMix64::new(config.seed)),
            host: None,
            display: Canvas::new(config.width, config.height),
            transition: None,
            view: View::default(),
            choices: Vec::new(),
            auto_deadline: None,
            calls: Vec::new(),
            quit: false,
            config,
        }
    }

    pub fn set_host(&mut self, host: Box<dyn Host>) {
        self.host = Some(host);
    }

    /// Replaces the random number source.
    pub fn set_rng(&mut self, rng: Box<dyn Rng>) {
        self.rng = rng;
    }

    pub fn has_quit(&self) -> bool {
        self.quit
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn take_trace(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.calls)
    }

    /// Whether a transition is running.
    pub fn transitioning(&self) -> bool {
        self.transition.is_some()
    }

    fn report(&mut self, text: impl Into<String>) {
        let text = text.into();
        let n = self.unsupported.entry(text.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            self.events.push(Event::Unsupported(text));
        }
    }

    // ---- the screen ----

    /// What is shown now, without the view offset.
    fn current_display(&self) -> Canvas {
        match &self.transition {
            None => self.display.clone(),
            Some(t) => {
                let mut out = Canvas::new(self.config.width, self.config.height);
                transition::render(t.id, t.p, &t.old, &t.new, t.rule.as_ref(), &mut out);
                out
            }
        }
    }

    /// The screen as it looks now: the display (finished, or in the middle
    /// of a transition) moved by the view offset.
    pub fn snapshot(&self) -> Canvas {
        let shown = self.current_display();
        let (dx, dy) = self.view.cur;
        // Guess: the picture moves by the view offset itself, not its negative.
        if (dx, dy) == (0, 0) {
            shown
        } else {
            shown.shifted(dx, dy)
        }
    }

    fn step_transition(&mut self) {
        let Some(t) = &mut self.transition else {
            return;
        };
        let elapsed = self.now_ms.saturating_sub(t.start_ms) as f64;
        let p = (elapsed / t.dur_ms * 255.0) as i32;
        if p > 255 {
            let t = self.transition.take().expect("transition");
            self.display = t.new;
        } else {
            t.p = p;
        }
    }

    fn step_view(&mut self) {
        let v = &mut self.view;
        if v.cur == v.target {
            return;
        }
        let elapsed = self.now_ms.saturating_sub(v.start_ms) as f64;
        if v.dur_ms <= 0.0 || elapsed >= v.dur_ms {
            v.cur = v.target;
        } else {
            let t = elapsed / v.dur_ms;
            let l = |a: i32, b: i32| a + ((b - a) as f64 * t) as i32;
            v.cur = (l(v.start.0, v.target.0), l(v.start.1, v.target.1));
        }
    }

    fn move_view(&mut self, target: (i32, i32), dur_ms: f64) {
        let v = &mut self.view;
        v.start = v.cur;
        v.start_ms = self.now_ms;
        v.dur_ms = dur_ms;
        v.target = target;
        if dur_ms < 0.001 {
            v.cur = target;
        }
    }

    fn commit(&mut self, id: i32, time: i32, rule: Option<Canvas>) {
        let id = if self.skip { 0 } else { id };
        let dur = time as f64 * 100.0;
        let odd: Vec<u8> = self
            .layers
            .slots
            .iter()
            .filter(|s| s.is_drawn())
            .filter_map(|s| s.picture.as_ref())
            .flat_map(|p| p.parts.iter().map(|q| q.blend))
            .filter(|&b| b > crate::picture::BLEND_ALPHA)
            .collect();
        for m in odd {
            self.report(format!("picture blend mode {m}: drawn as alpha"));
        }
        let old = self.current_display();
        let new = compose(&self.layers, self.config.width, self.config.height);
        if id == 0 || dur < 0.001 {
            self.display = new;
            self.transition = None;
            return;
        }
        if !transition::is_supported(id) {
            self.report(format!("transition {id:#x}: drawn as a cross-fade"));
        } else if transition::needs_rule(id) && rule.is_none() {
            self.report(format!("transition {id:#x} without a rule picture"));
        }
        self.transition = Some(Transition {
            id,
            start_ms: self.now_ms,
            dur_ms: dur,
            p: 0,
            old,
            new,
            rule,
        });
    }

    /// A screen-sized canvas from a rule picture; Guess: a picture of another
    /// size is sampled with its edges repeated and its offset ignored.
    fn rule_canvas(&self, pic: &Picture) -> Option<Canvas> {
        let pic = pic.first()?;
        if pic.width == 0 || pic.height == 0 {
            return None;
        }
        let (w, h) = (self.config.width, self.config.height);
        let mut c = Canvas::new(w, h);
        for y in 0..h {
            let sy = y.min(pic.height - 1) as usize;
            for x in 0..w {
                let sx = x.min(pic.width - 1) as usize;
                let s = (sy * pic.width as usize + sx) * 4;
                let d = (y as usize * w as usize + x as usize) * 4;
                c.rgba[d..d + 4].copy_from_slice(&pic.rgba[s..s + 4]);
            }
        }
        Some(c)
    }

    // ---- pictures and slots ----

    fn fetch_picture(&mut self, name: &str) -> Option<Rc<Picture>> {
        let (w, h) = (self.config.width, self.config.height);
        let pic = load_picture(self.assets.as_mut(), name, w, h);
        if pic.is_none() {
            if name.starts_with('|') {
                self.report(format!("composite picture {name:?}"));
            } else {
                self.report(format!("picture not found: {name:?}"));
            }
        }
        pic.map(Rc::new)
    }

    /// A character picture (kind 3) built from its parts.
    fn fetch_bustup(&mut self, name: &str) -> Option<Rc<Picture>> {
        let opts = crate::bustup::Options {
            hair: self.config.hair,
            hair_suffix: self.config.hair_suffix.clone(),
            eye_frames: self.config.eye_frames,
            outfit_stages: self.config.outfit_stages,
        };
        match crate::bustup::load_bustup(self.assets.as_mut(), name, &opts) {
            Some(p) => Some(Rc::new(p)),
            None => {
                self.report(format!("picture not found: {name:?}"));
                None
            }
        }
    }

    /// Loads the picture `name` into the slot at `pos`; the slot becomes
    /// visible, or failed when the picture is missing.
    fn set_picture(&mut self, pos: usize, name: &str) {
        let bustup = self.layers.slots[pos].kind == 3 && crate::bustup::is_bustup_name(name);
        let (pic, state) = if name == "reserved" {
            (None, State::Visible)
        } else {
            let found = if bustup {
                self.fetch_bustup(name)
            } else {
                self.fetch_picture(name)
            };
            match found {
                Some(p) => (Some(p), State::Visible),
                None => (None, State::Failed),
            }
        };
        let s = &mut self.layers.slots[pos];
        s.picture = pic;
        s.state = state;
    }

    fn free_slot(&mut self, pos: usize) {
        let id = self.layers.slots[pos].id;
        self.tasks.list.retain(|t| t.slot != id);
        self.layers.free(pos);
    }

    /// Makes sure there is a slot at list position `idx` and resets it to
    /// `kind` and `name`. Missing positions before it are padded: position 0
    /// with a black picture, others with empty placeholders.
    fn slot_at(&mut self, idx: usize, kind: u32, name: &str) -> usize {
        while self.layers.len() < idx {
            if self.layers.is_empty() {
                let p = self.layers.push(1, "black");
                self.set_picture(p, "black");
            } else {
                self.layers.push(2, "reserved");
            }
        }
        if idx < self.layers.len() {
            self.layers.reset(idx, kind, name);
            idx
        } else {
            self.layers.push(kind, name)
        }
    }

    /// Position of a picture of kind 0xE: centred, resting on the bottom
    /// edge; `mult` shifts it sideways in steps of half its width.
    fn centered_bottom(&self, pos: usize, mult: i32) -> (i32, i32) {
        let (w, h) = match &self.layers.slots[pos].picture {
            Some(p) => (p.width as i32, p.height as i32),
            None => (0, 0),
        };
        let x = (self.config.width as i32 / 2)
            .wrapping_sub(w / 2)
            .wrapping_sub((w / 2).wrapping_mul(mult));
        (x, (self.config.height as i32).wrapping_sub(h))
    }

    fn load_centered(&mut self, name: &str, mult: i32, index: i32) {
        if !(1..MAX_LAYERS).contains(&index) {
            self.report(format!("picture kind 0xE with layer number {index}"));
            return;
        }
        let pos = self.slot_at(index as usize, 0xE, name);
        self.set_picture(pos, name);
        let (x, y) = self.centered_bottom(pos, mult);
        let s = &mut self.layers.slots[pos];
        s.x = x;
        s.y = y;
    }

    /// 0x1E and 0x1F: put a picture on a layer by kind.
    fn load_layer(&mut self, kind: i32, name: &str, a3: i32, a4: i32) {
        if name.starts_with("**") {
            return;
        }
        let kind = kind as u32;
        match kind {
            0 => {
                if let Some(p) = self.layers.find_name(name) {
                    self.free_slot(p);
                }
            }
            1 | 0x81 => {
                // A new background ends every running action and empties
                // the layer list: it becomes layer 0 and the layers built
                // on it start again.
                self.tasks.finish_all(&mut self.layers);
                self.tasks.list.clear();
                self.layers.clear();
                let p = self.layers.alloc(kind, name);
                self.set_picture(p, name);
            }
            2 | 0xB | 0xF | 0x10 | 0x11 | 0x12 => {
                if kind != 2 {
                    self.report(format!("picture kind {kind:#x}: handled like kind 2"));
                }
                if name == "reserved" {
                    self.layers.alloc(kind, name);
                } else if let Some(p) = self.layers.find_name(name) {
                    let id = self.layers.slots[p].id;
                    self.tasks.finish_slot(&mut self.layers, id);
                    self.set_picture(p, name);
                    self.layers.move_to_tail(p);
                } else {
                    let p = self.layers.alloc(kind, name);
                    self.set_picture(p, name);
                }
            }
            3 => {
                if name.chars().count() < 4 {
                    self.report(format!("bustup name {name:?} is shorter than 4 characters"));
                    return;
                }
                let key: String = name.chars().take(4).collect();
                let same =
                    self.layers.slots.iter().position(|s| {
                        s.kind == 3 && s.name.chars().take(4).collect::<String>() == key
                    });
                let p = match same {
                    Some(p) => {
                        self.layers.slots[p].name = name.to_string();
                        p
                    }
                    None => self.layers.alloc(3, name),
                };
                self.set_picture(p, name);
            }
            0xE => self.load_centered(name, a3, a4),
            _ => {
                self.report(format!("picture kind {kind:#x}: handled like kind 2"));
                let p = self.layers.alloc(kind, name);
                self.set_picture(p, name);
            }
        }
    }

    fn image_change(&mut self) -> Result<()> {
        let layer = self.vm.arg(1)?;
        let name = self.vm.arg_str(2)?;
        let kind = self.vm.arg(3)?;
        let (x, y) = (self.vm.arg(4)?, self.vm.arg(5)?);
        if layer == 0 {
            self.report("image_change on layer 0");
            return Ok(());
        }
        let Some(name) = name else {
            self.report("image_change without a file name");
            return Ok(());
        };
        if !CHANGE_KINDS.contains(&kind) {
            self.report(format!("image_change kind {kind:#x}"));
            return Ok(());
        }
        let pos = if layer > 0 {
            if layer >= MAX_LAYERS {
                self.report(format!("image_change layer {layer}"));
                return Ok(());
            }
            self.slot_at(layer as usize, kind as u32, &name)
        } else {
            match self.layers.index(layer) {
                Some(p) => {
                    self.layers.reset(p, kind as u32, &name);
                    p
                }
                None => {
                    self.report(format!("image_change layer {layer} does not exist"));
                    return Ok(());
                }
            }
        };
        self.set_picture(pos, &name);
        let (px, py) = if kind == 0xE {
            self.centered_bottom(pos, x)
        } else {
            (x, y)
        };
        let s = &mut self.layers.slots[pos];
        s.x = px;
        s.y = py;
        Ok(())
    }

    fn layer_action(&mut self) -> Result<()> {
        let layer = self.vm.arg(1)?;
        let kind = self.vm.arg(2)?;
        let Some(pos) = self.layers.index(layer) else {
            self.report(format!("layer_action on missing layer {layer}"));
            return Ok(());
        };
        match kind {
            6 => {
                let name = self.vm.arg_str(3)?.unwrap_or_default();
                self.report(format!("named layer action {name:?}"));
            }
            7 => {
                let n = self.vm.arg(3)?;
                self.layers.slots[pos].frame = n.max(0) as u32;
            }
            0..=3 | 1999 => {
                let time = self.vm.arg(3)?;
                let (v1, v2) = (self.vm.arg(4)?, self.vm.arg(5)?);
                let count = if kind == 1 || kind == 2 {
                    self.vm.arg(6)?
                } else {
                    0
                };
                let slot = &mut self.layers.slots[pos];
                if slot.is_free() {
                    self.report(format!("layer_action on empty layer {layer}"));
                    return Ok(());
                }
                if kind == 0 && time == 0 {
                    slot.x = v1;
                    slot.y = v2;
                    return Ok(());
                }
                let motion = if kind == 0 {
                    Motion::Linear {
                        from: (slot.x, slot.y),
                        to: (v1, v2),
                    }
                } else {
                    // Guess: type 2 ends at the given point; 1, 3 and 1999
                    // leave the slot where it is.
                    Motion::EndOnly {
                        end: (kind == 2).then_some((v1, v2)),
                    }
                };
                let id = slot.id;
                if kind != 0 {
                    self.report(format!("layer action type {kind}: only its end is applied"));
                }
                let alone = !self.tasks.running();
                self.tasks.add(Task {
                    slot: id,
                    kind,
                    start_ms: self.now_ms,
                    dur_ms: time as f64 * 100.0,
                    motion,
                    count,
                });
                if self.skip && alone {
                    self.tasks.finish_all(&mut self.layers);
                }
            }
            _ => {}
        }
        Ok(())
    }

    // ---- input ----

    fn end_wait(&mut self) {
        self.tasks.finish_all(&mut self.layers);
        self.wait = Wait::None;
        self.auto_deadline = None;
    }

    /// A click: ends a message wait or a plain click wait. Timer and effect
    /// waits take no input. Returns whether it ended a wait.
    pub fn click(&mut self) -> bool {
        match self.wait {
            Wait::Message | Wait::Forever => {
                // Guess: scripts use wait modes of 3 and up as a click wait.
                self.end_wait();
                true
            }
            _ => false,
        }
    }

    /// Picks the choice with this number. Returns false when the session is
    /// not at a choice or has no such choice.
    pub fn choose(&mut self, key: i32) -> bool {
        if self.wait != Wait::Select {
            return false;
        }
        let Some(c) = self.choices.iter().find(|c| c.id == key).copied() else {
            return false;
        };
        *self.picks.entry(key).or_insert(0) += 1;
        if c.kind >= 0 {
            self.vm.pc = c.target as usize;
        } else {
            // Unknown: which variable receives the value is not read.
            self.report("choice that stores a value");
        }
        self.vm.choices.clear();
        self.choices.clear();
        self.end_wait();
        true
    }

    /// The numbers of the choices on offer.
    pub fn choice_keys(&self) -> Vec<i32> {
        self.choices.iter().map(|c| c.id).collect()
    }

    // ---- running ----

    /// Runs one frame. Returns false once the script has quit.
    pub fn frame(&mut self) -> Result<bool> {
        if self.quit {
            return Ok(false);
        }
        self.now_ms += self.config.frame_ms.max(1) as u64;
        self.step_transition();
        self.tasks.step(&mut self.layers, self.now_ms);
        self.step_view();
        let ended = match self.wait {
            Wait::Timer(d) => self.now_ms >= d,
            // A running transition does not hold this wait.
            Wait::Effects => !self.tasks.running() && self.view.cur == self.view.target,
            Wait::Message => self.auto_deadline.is_some_and(|d| self.now_ms >= d),
            _ => false,
        };
        if ended {
            self.end_wait();
        }
        if self.wait == Wait::None {
            self.engine_step()?;
        }
        Ok(!self.quit)
    }

    /// Jumps the clock over a stretch where nothing can happen.
    fn idle_skip(&mut self, limit: u64, blocked_too: bool) {
        let moving =
            self.tasks.running() || self.transition.is_some() || self.view.cur != self.view.target;
        if moving {
            return;
        }
        let target = match self.wait {
            Wait::Timer(d) => d.min(limit),
            Wait::Message => match self.auto_deadline {
                Some(d) => d.min(limit),
                None if blocked_too => limit,
                None => return,
            },
            Wait::Select | Wait::Forever if blocked_too => limit,
            _ => return,
        };
        let fm = self.config.frame_ms.max(1) as u64;
        if target > self.now_ms + fm {
            self.now_ms = target - fm;
        }
    }

    /// Runs frames until the script waits for a click or a choice, quits,
    /// or `max_ms` of virtual time have passed.
    pub fn run_until_blocked(&mut self, max_ms: u64) -> Result<Stop> {
        let limit = self.now_ms.saturating_add(max_ms);
        loop {
            if self.quit {
                return Ok(Stop::Quit);
            }
            match self.wait {
                Wait::Message => return Ok(Stop::Message),
                Wait::Select => return Ok(Stop::Select),
                Wait::Forever => return Ok(Stop::Forever),
                _ => {}
            }
            if self.now_ms >= limit {
                return Ok(Stop::Time);
            }
            self.idle_skip(limit, false);
            self.frame()?;
        }
    }

    /// Lets `ms` of virtual time pass, whatever the script waits for.
    pub fn advance(&mut self, ms: u64) -> Result<()> {
        let limit = self.now_ms.saturating_add(ms);
        while self.now_ms < limit && !self.quit {
            self.idle_skip(limit, true);
            self.frame()?;
        }
        Ok(())
    }

    fn arg_text(&self, n: usize) -> Result<Option<String>> {
        self.vm.arg_str(n)
    }

    /// Fetches from the VM and runs one engine opcode.
    fn engine_step(&mut self) -> Result<()> {
        let fetched = loop {
            let f = self.vm.fetch()?;
            if self.trace {
                let mut c = trace_call(&self.vm, &f);
                c.tick = Some(self.now_ms);
                self.calls.push(c);
            }
            // A label mark: the engine fetches on in the same frame.
            if !matches!(f, Fetched::Label(_)) {
                break f;
            }
        };
        match fetched {
            Fetched::Label(_) => {}
            Fetched::Reset => {
                // Guess: a reset clears the layers, tasks and windows.
                self.report("reset");
                self.layers.clear();
                self.tasks.list.clear();
                self.windows = [false; 4];
                self.events.push(Event::Reset);
            }
            Fetched::Quit | Fetched::Close => {
                self.quit = true;
                self.events.push(Event::Quit);
            }
            Fetched::Message(m) => {
                let sc = self.vm.script();
                let text = sc.message(m.message as usize).map_err(vm_error)?;
                let name = match usize::try_from(m.name) {
                    Ok(n) if m.kind >= 1 => Some(sc.name(n).map_err(vm_error)?),
                    _ => None,
                };
                self.message = Some((name.clone(), text.clone()));
                self.events.push(Event::Message { name, text });
                if !self.skip {
                    self.wait = Wait::Message;
                    if self.auto {
                        self.auto_deadline = Some(self.now_ms + self.config.auto_ms as u64);
                    }
                }
            }
            Fetched::Engine { opcode, operands } => self.engine_opcode(opcode, &operands)?,
        }
        Ok(())
    }

    fn engine_opcode(&mut self, opcode: u8, operands: &[u8]) -> Result<()> {
        match opcode {
            0x1E => {
                let (name, kind) = (self.arg_text(1)?, self.vm.arg(2)?);
                match name {
                    Some(n) => self.load_layer(kind, &n, 0, 0),
                    None => self.report("image_load without a file name"),
                }
            }
            0x1F => {
                let (name, kind) = (self.arg_text(1)?, self.vm.arg(2)?);
                let (a3, a4) = (self.vm.arg(3)?, self.vm.arg(4)?);
                match name {
                    Some(n) => {
                        if kind != 0xE {
                            self.report(format!("image_load_ex for kind {kind:#x}"));
                        }
                        self.load_layer(kind, &n, a3, a4);
                    }
                    None => self.report("image_load_ex without a file name"),
                }
            }
            0x20 => {
                let (a, b) = (self.vm.arg(1)?, self.vm.arg(2)?);
                match (self.layers.index(a), self.layers.index(b)) {
                    (Some(x), Some(y)) if x != y => self.layers.swap(x, y),
                    _ => self.report(format!("layer_swap({a}, {b}) on missing or equal layers")),
                }
            }
            0x21 => {
                let (layer, name) = (self.vm.arg(1)?, self.arg_text(2)?);
                match (self.layers.index(layer), name) {
                    (Some(p), Some(n)) if !self.layers.slots[p].is_free() => {
                        self.set_picture(p, &n)
                    }
                    _ => self.report(format!("image_replace on layer {layer}")),
                }
            }
            0x22 => {
                let (layer, mode) = (self.vm.arg(1)?, self.vm.arg(2)?);
                match self.layers.index(layer) {
                    Some(p) => match mode {
                        -1 => self.free_slot(p),
                        0 => self.layers.slots[p].state = State::Hidden,
                        1 => self.layers.slots[p].state = State::Visible,
                        _ => {}
                    },
                    None => self.report(format!("layer_show on missing layer {layer}")),
                }
            }
            0x23 => self.layer_action()?,
            0x24 => {
                let (kind, a, b) = (self.vm.arg(1)?, self.vm.arg(2)?, self.vm.arg(3)?);
                if (0..=4).contains(&kind) {
                    self.report(format!("screen effect {kind}"));
                    let p = self.layers.push(0xE0 + kind as u32, "");
                    self.layers.slots[p].effect = Some((kind, a, b));
                } else {
                    self.report(format!("screen effect {kind}"));
                }
            }
            0x25 => {
                if let Some(n) = self.arg_text(1)? {
                    self.events.push(Event::CgSeen(n));
                }
            }
            0x26 => {
                let (w, on) = (self.vm.arg(1)?, self.vm.arg(2)?);
                match usize::try_from(w).ok().filter(|&w| w < 4) {
                    Some(w) => self.windows[w] = on != 0,
                    None => self.report(format!("window_show({w}, {on})")),
                }
            }
            0x27 => {
                let (id, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
                self.commit(id, time, None);
            }
            0x28 => {
                let (id, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
                let rule = match self.arg_text(3)? {
                    Some(n) => self.fetch_picture(&n).and_then(|p| self.rule_canvas(&p)),
                    None => None,
                };
                self.commit(id, time, rule);
            }
            0x29 => {
                let layer = self.vm.arg(1)?;
                if layer < 0 {
                    self.tasks.finish_all(&mut self.layers);
                } else if let Some(p) = self.layers.index(layer) {
                    let id = self.layers.slots[p].id;
                    self.tasks.finish_slot(&mut self.layers, id);
                }
            }
            0x2A => self.view_op()?,
            0x2B => self.report("flash"),
            0x2C..=0x32 | 0x3E => {
                let (name, args) = opcodes::engine_opcode(opcode).unwrap_or(("?", &[]));
                let args = trace_args(&self.vm, args);
                self.events.push(Event::Sound { opcode, name, args });
            }
            0x34 => {
                self.choices = self.vm.choices.clone();
                let list: Vec<(i32, String)> = self
                    .choices
                    .iter()
                    .map(|c| {
                        let text = usize::try_from(c.extra)
                            .ok()
                            .and_then(|i| self.vm.script().message(i).ok())
                            .unwrap_or_default();
                        (c.id, text)
                    })
                    .collect();
                if list.is_empty() {
                    self.report("select without choices");
                } else {
                    self.events.push(Event::Select(list));
                    self.wait = Wait::Select;
                }
            }
            0x35 => {
                let (mode, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
                let ms = time.max(0) as u64 * 100;
                match mode {
                    0 => self.wait = Wait::Timer(self.now_ms + ms),
                    1 => {
                        self.skip = false;
                        self.auto = false;
                        self.wait = Wait::Timer(self.now_ms + ms);
                    }
                    2 => {
                        if time == 0 {
                            self.skip = false;
                            self.auto = false;
                        }
                        self.wait = Wait::Effects;
                    }
                    m if m >= 3 => self.wait = Wait::Forever,
                    m => self.report(format!("wait mode {m}")),
                }
            }
            0x36 => {
                let n = operands
                    .get(..4)
                    .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .unwrap_or(0);
                self.events.push(Event::SceneMark(n));
            }
            0x37 => match self.arg_text(1)? {
                Some(cmd) => {
                    let handled = match self.host.as_mut() {
                        Some(h) => h.system(&cmd, self.rng.as_mut()),
                        None => false,
                    };
                    if !handled {
                        self.report(format!("system command {cmd:?}"));
                        self.events.push(Event::System(cmd));
                    }
                }
                None => self.report("system without a command"),
            },
            0x39 => self.image_change()?,
            0x3F => self.report("attach"),
            0x40 => {
                if let Some(s) = self.arg_text(1)? {
                    self.events.push(Event::System2(s));
                }
            }
            0x41 => {
                if let Some(s) = self.arg_text(1)? {
                    self.events.push(Event::Lua(s));
                }
            }
            op => self.report(format!("engine opcode {op:#04x}")),
        }
        Ok(())
    }

    fn view_op(&mut self) -> Result<()> {
        let (mode, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
        let (a3, a4) = (self.vm.arg(3)?, self.vm.arg(4)?);
        let dur = time as f64 * 100.0;
        match mode {
            1 => self.move_view((a3.wrapping_neg(), a4.wrapping_neg()), dur),
            2 => {
                // Guess: the new target is the old one moved back by (a3, a4).
                let t = self.view.target;
                self.move_view((t.0.wrapping_sub(a3), t.1.wrapping_sub(a4)), dur);
            }
            m => self.report(format!("view mode {m}")),
        }
        Ok(())
    }
}
