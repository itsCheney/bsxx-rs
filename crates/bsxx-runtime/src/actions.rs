//! Timed layer actions: the numeric types (0 to 3 and 1999), the named
//! keyframe scripts (type 6) and the scripts attached to parts objects.

use crate::keyframes::{Keyframes, State};
use crate::layers::{Layers, Slot};
use std::rc::Rc;

/// The value of pi the original uses for the curves (a 32-bit float).
const PI: f64 = 3.141_592_5;
/// Time scale of the projectile curve.
const PROJECTILE_TIME_SCALE: f64 = 11.066;

/// What a task does while it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Motion {
    /// Type 0: linear move from `from` to `to`.
    Linear { from: (i32, i32), to: (i32, i32) },
    /// Type 1: a hop up (or down) to `apex` and on to the mirror point.
    Hop { from: (i32, i32), apex: (i32, i32) },
    /// Type 2: a sine swing of `amp` about `from`, one period per cycle.
    Sine { from: (i32, i32), amp: (i32, i32) },
    /// Type 3: a throw with speed and angle in degrees; `end` is where it
    /// reaches the bottom of the screen.
    Projectile {
        from: (i32, i32),
        speed: f64,
        angle: f64,
        end: (i32, i32),
    },
    /// Type 1999: finishes at once.
    Instant,
    /// Type 6: a keyframe script.
    Named(Named),
}

/// State of a named keyframe task.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub script: Rc<Keyframes>,
    /// Opacity of the slot when the task began.
    pub saved_alpha: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub slot: u64,
    /// The action type of the script.
    pub kind: i32,
    pub start_ms: u64,
    pub dur_ms: f64,
    pub motion: Motion,
    /// Cycles or passes still to run, counting the current one.
    pub count: i32,
}

/// A keyframe script attached to a parts object. It is not a task: nothing
/// waits for it.
#[derive(Debug, Clone, PartialEq)]
pub struct PartsAnim {
    pub slot: u64,
    pub script: Rc<Keyframes>,
    pub start_ms: u64,
    /// Passes still to play; 0 plays for ever.
    pub loops: i32,
    pub playing: bool,
    /// `stop`: `i32::MAX` runs on, a negative number holds at the frame
    /// shown by the next step, any other number holds when playback
    /// reaches that frame.
    pub stop: i32,
    /// `set`: -1 when none; a pending frame is shown by the next step,
    /// which holds there and leaves 0 in its place.
    pub set: i32,
    /// The frame of the last step.
    pub last: i32,
    /// Time of the last step since the start, in ms.
    pub elapsed: u64,
}

/// A command of the attach opcode that starts with `*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartsCommand {
    /// `*set<N>`
    Set(i32),
    /// `*stop` (no number) or `*stop<N>`
    Stop(Option<i32>),
    /// `*resume`
    Resume,
}

#[derive(Debug, Default)]
pub struct Tasks {
    pub list: Vec<Task>,
    pub parts: Vec<PartsAnim>,
    /// Height of the screen, for the projectile.
    pub screen_h: i32,
    /// Things the actions did not do; the session reports them.
    pub notes: Vec<String>,
    /// Set when a slot changed.
    pub dirty: bool,
}

fn lerp(from: i32, to: i32, t: f64) -> i32 {
    // Rounded toward zero (Read for the numeric types).
    from.wrapping_add(((to.wrapping_sub(from)) as f64 * t) as i32)
}

fn picture_size(slot: &Slot) -> (f64, f64) {
    match &slot.picture {
        Some(p) => (p.width as f64, p.height as f64),
        None => (0.0, 0.0),
    }
}

/// Where a projectile comes down: the first point at which y reaches the
/// bottom of the screen, found by stepping the time counter by 0.1 (Read: the
/// counter is divided by `time` x 100, so the step is in the same unit as
/// `dur_ms`, which only scales the speed).
pub fn projectile_end(
    from: (i32, i32),
    speed: f64,
    angle: f64,
    dur_ms: f64,
    screen_h: i32,
) -> (i32, i32) {
    let mut last = from;
    if dur_ms <= 0.0 {
        return last;
    }
    let (s, c) = (angle * PI / 180.0).sin_cos();
    for i in 0..4_000_000u32 {
        let t = i as f64 * 0.1 / dur_ms;
        let p = projectile_at(from, speed, s, c, t);
        last = p;
        if p.1 >= screen_h {
            break;
        }
    }
    last
}

fn projectile_at(from: (i32, i32), speed: f64, sin: f64, cos: f64, t: f64) -> (i32, i32) {
    let tt = t * PROJECTILE_TIME_SCALE;
    (
        from.0.wrapping_add((cos * speed * tt) as i32),
        from.1
            .wrapping_add((4.9 * tt * tt - sin * speed * tt) as i32),
    )
}

/// Applies a keyframe state to a slot (Read: a named action and an attached
/// parts script apply the same keys).
fn apply(slot: &mut Slot, kf: &Keyframes, st: &State, notes: &mut Vec<String>) {
    let (w, h) = picture_size(slot);
    let (ox, oy) = (
        (w * kf.anchor.0).floor() as i32,
        (h * kf.anchor.1).floor() as i32,
    );
    if let Some((x, y)) = st.pos {
        slot.x = x.wrapping_sub(ox);
        slot.y = y.wrapping_sub(oy);
    }
    if let Some(s) = st.scale {
        slot.scale = s;
    }
    if let Some((x, y)) = st.delta_pos {
        slot.delta = (x.wrapping_sub(ox), y.wrapping_sub(oy));
    }
    if let Some(o) = st.opacity {
        // Percent over 100 wraps, as the byte does.
        slot.alpha = (o * 255.0).floor() as i64 as u8;
    }
    if let Some(k) = st.layer {
        slot.frame = k.max(0) as u32;
        slot.part = Some(k.max(0) as u32);
    }
    if st.view.is_some() {
        notes.push("keyframe view rectangle: not applied".into());
    }
    for (r, a) in slot.rotation.iter_mut().zip(st.angles) {
        if let Some(a) = a {
            *r = a as f32;
        }
    }
}

impl Named {
    /// First sample when the task is made.
    pub fn init(&self, slot: &mut Slot, notes: &mut Vec<String>) {
        let kf = &self.script;
        match kf.sample(0) {
            None => {
                if !kf.takeover {
                    slot.alpha = 0;
                }
            }
            Some(st) => {
                apply(slot, kf, &st, notes);
                if !kf.has_opacity() {
                    slot.alpha = self.saved_alpha;
                }
            }
        }
    }

    fn finish(&self, slot: &mut Slot, notes: &mut Vec<String>) {
        let kf = &self.script;
        let st = kf.sample(kf.end).unwrap_or_default();
        let pos_only = State {
            pos: st.pos,
            ..State::default()
        };
        apply(slot, kf, &pos_only, notes);
        // Read: the opacity byte of a step starts as the layer's opacity at the
        // start and only an opacity key changes it.
        let mut alpha = match st.opacity {
            Some(o) => (o * 255.0).floor() as i64 as u8,
            None => self.saved_alpha,
        };
        if !kf.continue_ {
            alpha = 0;
        }
        slot.alpha = alpha;
    }
}

impl Task {
    /// The state the task ends in; Named and Instant have their own rules.
    fn finish(&self, slot: &mut Slot, notes: &mut Vec<String>) {
        let end = match &self.motion {
            Motion::Linear { to, .. } => Some(*to),
            Motion::Hop { from, apex } => {
                Some((apex.0.wrapping_mul(2).wrapping_sub(from.0), from.1))
            }
            Motion::Sine { from, .. } => Some(*from),
            Motion::Projectile { end, .. } => Some(*end),
            Motion::Instant => None,
            Motion::Named(n) => {
                n.finish(slot, notes);
                None
            }
        };
        if let Some((x, y)) = end {
            slot.x = x;
            slot.y = y;
        }
    }

    /// Runs the task at time `now`; returns whether it goes on.
    fn update(
        &mut self,
        slot: &mut Slot,
        now: u64,
        screen_h: i32,
        notes: &mut Vec<String>,
    ) -> bool {
        let elapsed = now.saturating_sub(self.start_ms) as f64;
        let t = if self.dur_ms <= 0.0 {
            1.0
        } else {
            elapsed / self.dur_ms
        };
        match self.motion.clone() {
            Motion::Linear { from, to } => {
                if t >= 1.0 {
                    return self.end(slot, notes);
                }
                slot.x = lerp(from.0, to.0, t);
                slot.y = lerp(from.1, to.1, t);
            }
            Motion::Hop { from, apex } => {
                if t >= 1.0 {
                    return self.cycle_end(slot, from, now, notes);
                }
                let end_x = apex.0.wrapping_mul(2).wrapping_sub(from.0);
                let dy = apex.1.wrapping_sub(from.1) as f64;
                let u = 2.0 * t - 1.0;
                slot.x = lerp(from.0, end_x, t);
                slot.y = from
                    .1
                    .wrapping_add(dy as i32)
                    .wrapping_add((-dy * u * u) as i32);
            }
            Motion::Sine { from, amp } => {
                if t >= 1.0 {
                    return self.cycle_end(slot, from, now, notes);
                }
                let s = (2.0 * PI * t).sin();
                slot.x = from.0.wrapping_add((amp.0 as f64 * s) as i32);
                slot.y = from.1.wrapping_add((amp.1 as f64 * s) as i32);
            }
            Motion::Projectile {
                from, speed, angle, ..
            } => {
                let (_, h) = picture_size(slot);
                if slot.y.saturating_add(h as i32) >= screen_h {
                    return self.end(slot, notes);
                }
                let (s, c) = (angle * PI / 180.0).sin_cos();
                let (x, y) = projectile_at(from, speed, s, c, t);
                slot.x = x;
                slot.y = y;
            }
            Motion::Instant => return false,
            Motion::Named(n) => return self.update_named(&n, slot, now, notes),
        }
        true
    }

    fn end(&self, slot: &mut Slot, notes: &mut Vec<String>) -> bool {
        self.finish(slot, notes);
        false
    }

    /// The end of one hop or swing: another cycle, or done.
    fn cycle_end(
        &mut self,
        slot: &mut Slot,
        from: (i32, i32),
        now: u64,
        notes: &mut Vec<String>,
    ) -> bool {
        self.count -= 1;
        if self.count < 1 {
            return self.end(slot, notes);
        }
        self.start_ms = now;
        slot.x = from.0;
        slot.y = from.1;
        true
    }

    fn update_named(
        &mut self,
        n: &Named,
        slot: &mut Slot,
        now: u64,
        notes: &mut Vec<String>,
    ) -> bool {
        let kf = &n.script;
        let f = kf.frame_at(now.saturating_sub(self.start_ms));
        if f > kf.end {
            self.count -= 1;
            if self.count < 1 {
                return self.end(slot, notes);
            }
            self.start_ms += kf.loop_ms();
        } else if let Some(st) = kf.sample(f) {
            apply(slot, kf, &st, notes);
            if !kf.has_opacity() {
                slot.alpha = n.saved_alpha;
            }
        }
        true
    }
}

impl PartsAnim {
    /// A script starting at `now`; the frame at `begin` is shown at once.
    pub fn start(slot: u64, script: Rc<Keyframes>, now: u64) -> PartsAnim {
        let loops = script.count;
        PartsAnim {
            slot,
            script,
            start_ms: now,
            loops,
            playing: true,
            stop: i32::MAX,
            set: -1,
            last: 0,
            elapsed: 0,
        }
    }

    pub fn show_first(&self, slot: &mut Slot, notes: &mut Vec<String>) {
        if let Some(st) = self.script.sample(self.script.begin) {
            apply(slot, &self.script, &st, notes);
        }
    }

    /// One step (Read, the attached object's per-frame update): the frame
    /// follows the time; a pending `set` or `stop` ends playback at its
    /// frame and holds it; past the last frame the pass count decides
    /// between starting over and holding the last frame.
    fn update(&mut self, slot: &mut Slot, now: u64, notes: &mut Vec<String>) {
        if !self.playing {
            return;
        }
        let kf = self.script.clone();
        self.elapsed = now.saturating_sub(self.start_ms);
        let idx = kf.frame_at(self.elapsed);
        let mut frame = idx;
        if self.set != -1 {
            frame = self.set;
            self.set = 0;
            self.playing = false;
        } else if self.stop == -1 {
            self.stop = 0;
            self.playing = false;
        } else if self.stop != i32::MAX {
            // Playback holds when the frames since the last step include
            // the stop frame (the frame number may have wrapped).
            let (n, last) = (self.stop, self.last);
            let go_on = if idx < last {
                n < last && idx < n
            } else {
                n < last || idx < n
            };
            if !go_on {
                self.stop = 0;
                self.playing = false;
                frame = n;
            }
        }
        let mut shown = frame;
        if frame > kf.end {
            let again = self.loops < 1 || {
                self.loops -= 1;
                self.loops > 0
            };
            if again {
                frame %= kf.end + 1;
                shown = frame;
                self.start_ms += kf.loop_ms();
            } else {
                self.playing = false;
                shown = kf.end;
            }
        }
        if let Some(st) = kf.sample(shown) {
            apply(slot, &kf, &st, notes);
        }
        self.last = frame;
    }

    /// Runs a `*` command; returns whether it was understood.
    pub fn command(&mut self, cmd: PartsCommand, now: u64) -> bool {
        match cmd {
            PartsCommand::Set(n) => {
                self.set = n;
                self.playing = true;
            }
            PartsCommand::Stop(n) => self.stop = n.unwrap_or(-1).max(-1),
            PartsCommand::Resume => {
                self.stop = i32::MAX;
                self.playing = true;
                self.start_ms = now.saturating_sub(self.elapsed);
            }
        }
        true
    }
}

impl Tasks {
    pub fn add(&mut self, task: Task) {
        self.list.push(task);
    }

    pub fn running(&self) -> bool {
        !self.list.is_empty()
    }

    /// Adds a parts script; a slot has one.
    pub fn add_parts(&mut self, anim: PartsAnim) {
        self.parts.retain(|p| p.slot != anim.slot);
        self.parts.push(anim);
    }

    /// Whether a keyframe script is attached to a slot.
    pub fn has_script(&self, id: u64) -> bool {
        self.parts.iter().any(|p| p.slot == id)
    }

    /// Forgets the attached script of a slot.
    pub fn drop_script(&mut self, id: u64) {
        self.parts.retain(|p| p.slot != id);
    }

    /// Forgets everything that belongs to a slot, without finishing.
    pub fn drop_slot(&mut self, id: u64) {
        self.list.retain(|t| t.slot != id);
        self.parts.retain(|p| p.slot != id);
    }

    /// Forgets all tasks without finishing them.
    pub fn clear(&mut self) {
        self.list.clear();
        self.parts.clear();
    }

    /// Applies positions at time `now`; ended tasks apply their end state
    /// and go. Tasks of slots that are gone are dropped.
    pub fn step(&mut self, layers: &mut Layers, now: u64) {
        let h = self.screen_h;
        let notes = &mut self.notes;
        let touched = !self.list.is_empty() || !self.parts.is_empty();
        self.list.retain_mut(|t| {
            let Some(slot) = layers.by_id(t.slot) else {
                return false;
            };
            t.update(slot, now, h, notes)
        });
        self.parts.retain_mut(|p| match layers.by_id(p.slot) {
            Some(slot) => {
                p.update(slot, now, notes);
                true
            }
            None => false,
        });
        self.dirty |= touched;
    }

    /// Runs a slot's tasks to their end state.
    pub fn finish_slot(&mut self, layers: &mut Layers, id: u64) {
        let notes = &mut self.notes;
        self.list.retain(|t| {
            if t.slot != id {
                return true;
            }
            if let Some(slot) = layers.by_id(id) {
                t.finish(slot, notes);
            }
            self.dirty = true;
            false
        });
    }

    /// Runs every task to its end state and clears the list. Attached
    /// scripts go on.
    pub fn finish_all(&mut self, layers: &mut Layers) {
        for t in std::mem::take(&mut self.list) {
            if let Some(slot) = layers.by_id(t.slot) {
                t.finish(slot, &mut self.notes);
                self.dirty = true;
            }
        }
    }

    /// Runs an attach command on the parts script of a slot.
    pub fn parts_command(
        &mut self,
        layers: &mut Layers,
        id: u64,
        cmd: PartsCommand,
        now: u64,
    ) -> bool {
        match (
            self.parts.iter_mut().find(|p| p.slot == id),
            layers.by_id(id),
        ) {
            (Some(p), Some(_)) => p.command(cmd, now),
            _ => false,
        }
    }
}
