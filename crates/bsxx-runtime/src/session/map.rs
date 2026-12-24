//! The custom map phase (`system "custom map"`) and the button objects
//! (layer kind 0xA0) it works on.
//!
//! The phase has no art of its own: the script lays the icons out as layers
//! of kind 0xA0, and the phase hit-tests them against the pointer, writes
//! the select value of the hovered icon into the script variable named by
//! `[custom map phase] result`, and ends on a left click on an icon. See
//! docs/runtime.md.

use super::*;
use crate::picture::{HitMask, Part, Picture};

/// Layer kind of a button object.
pub(super) const KIND_BUTTON: u32 = 0xA0;
/// UI mode a slot stores while the phase runs.
pub const UI_MODE_CUSTOM_MAP: u32 = 9;
/// UI mode of normal play (Files: 1 in every real slot).
pub const UI_MODE_NORMAL: u32 = 1;
/// System sound played when the pointer enters an icon.
const SE_HOVER: &str = "check";

/// A script variable by place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Var {
    Global(usize),
    Hash(usize),
}

/// A phase that is running.
pub(super) struct MapPhase {
    /// The variable that gets the select value; `None` until it is found.
    result: Option<Var>,
    /// Skip and auto as they were on entry, put back when the phase ends.
    stored: Option<(bool, bool)>,
}

/// What a button layer needs besides its picture.
pub(super) struct Button {
    /// The value from `[button object]`.
    value: i32,
    mask: HitMask,
    hover: bool,
}

impl Session {
    /// Whether the custom map phase is running.
    pub fn map_active(&self) -> bool {
        self.map.is_some()
    }

    fn map_cfg_flag(&self, key: &str) -> bool {
        let Some(v) = self.game_cfg().and_then(|c| c.get("custom map phase", key)) else {
            return false;
        };
        let v = v.trim().to_ascii_lowercase();
        v == "true" || v.parse::<i64>().is_ok_and(|n| n != 0)
    }

    /// The variable a cfg name (`#name` or `@name`) stands for.
    pub(super) fn find_var(&self, name: &str) -> Option<Var> {
        use bsxx_format::script::{GLOBAL_TABLE, VARIABLE_TABLE};
        let name = name.trim();
        let (table, bare, global) = match (name.strip_prefix('#'), name.strip_prefix('@')) {
            (Some(n), _) => (VARIABLE_TABLE, n, false),
            (_, Some(n)) => (GLOBAL_TABLE, n, true),
            _ => return None,
        };
        let sc = self.vm.script();
        (0..sc.string_count(table)).find_map(|i| {
            let s = sc.string(table, i).ok()?;
            let s = s.trim_start_matches(['#', '@']);
            (s == bare).then_some(if global { Var::Global(i) } else { Var::Hash(i) })
        })
    }

    pub(super) fn var_get(&self, v: Var) -> Option<i32> {
        match v {
            Var::Global(i) => self.vm.globals.get(i).copied(),
            Var::Hash(i) => self.vm.variables.get(i).copied(),
        }
    }

    pub(super) fn var_mut(&mut self, v: Var) -> Option<&mut i32> {
        match v {
            Var::Global(i) => self.vm.globals.get_mut(i),
            Var::Hash(i) => self.vm.variables.get_mut(i),
        }
    }

    /// `system "custom map"` (also callable by a host): the UI mode becomes 9, slot 0 is saved (unless
    /// the cfg says not to), and the phase begins.
    pub fn custom_map(&mut self) {
        self.map = Some(MapPhase {
            result: None,
            stored: None,
        });
        if !self.map_cfg_flag("no auto save") {
            self.auto_save();
        }
        self.begin_map_phase();
    }

    /// Looks up the result variable, stores skip and auto, and starts
    /// waiting. On failure the phase ends at once and the script goes on.
    pub(crate) fn begin_map_phase(&mut self) {
        let var = self
            .game_cfg()
            .and_then(|c| c.get("custom map phase", "result"))
            .and_then(|n| self.find_var(n));
        let Some(var) = var else {
            self.report("custom map: the result variable of [custom map phase] is not found");
            self.map = None;
            return;
        };
        if self
            .game_cfg()
            .and_then(|c| c.get("custom map phase", "result table"))
            .is_some()
            || self
                .game_cfg()
                .and_then(|c| c.get("custom map phase", "select object"))
                .is_some()
        {
            self.report("custom map: result table and select object are not used");
        }
        let stored = (!self.map_cfg_flag("no store flag")).then_some((self.skip, self.auto));
        self.skip = false;
        self.auto = false;
        self.map = Some(MapPhase {
            result: Some(var),
            stored,
        });
        self.wait = Wait::Map;
        self.pointer = (-1, -1);
        self.map_hover();
    }

    /// Writes slot 0 with the picture of the screen as the phase will show
    /// it. Needs the save folder.
    pub(super) fn auto_save(&mut self) {
        if self.options.save_dir.is_none() {
            return;
        }
        let size = crate::screens::saveload::thumbnail_size(
            self.game_cfg(),
            (self.config.width, self.config.height),
        );
        let scene = self.thumbnail_scene();
        let thumbnail = crate::screens::saveload::make_thumbnail(&scene, size);
        self.slot_request(crate::screens::SlotRequest::Save { slot: 0, thumbnail });
    }

    /// Ends the phase: skip and auto come back, the script goes on. No sound
    /// and no transition.
    fn end_map_phase(&mut self) {
        if let Some(MapPhase {
            stored: Some((skip, auto)),
            ..
        }) = self.map.take()
        {
            self.skip = skip;
            self.auto = auto;
        }
        self.wait = Wait::None;
        self.pointer = (-1, -1);
    }

    /// Hit-tests the buttons against the pointer: every hit button shows
    /// frame 1 (a `check` sound when it just became one), the others frame
    /// 0; the last hit button in the list, the topmost, gives the value.
    /// Returns whether the pointer is on a button.
    pub(super) fn map_hover(&mut self) -> bool {
        let Some(var) = self.map.as_ref().and_then(|m| m.result) else {
            return false;
        };
        let (px, py) = self.pointer;
        let mut value = None;
        let mut entered = false;
        let mut changed = false;
        for s in self.layers.slots.iter_mut() {
            if s.kind != KIND_BUTTON || s.state != State::Visible {
                continue;
            }
            let Some(b) = self.buttons.get_mut(&s.id) else {
                continue;
            };
            let hit = px >= 0 && py >= 0 && b.mask.at(px - s.x, py - s.y);
            if hit {
                value = Some(b.value);
                entered |= !b.hover;
            }
            // Read: the button writes its frame (0 normal, 1 hover) when its
            // state changes, so a frame the script set stays until the
            // pointer enters or leaves.
            if b.hover != hit {
                b.hover = hit;
                let frame = u32::from(hit);
                if s.frame != frame {
                    s.frame = frame;
                    changed = true;
                }
            }
        }
        if changed {
            self.live = true;
        }
        if entered {
            if let Some(side) = &mut self.sound {
                side.sound.sound_play(SE_HOVER, 0);
            }
        }
        if let Some(v) = value {
            if let Some(slot) = self.var_mut(var) {
                *slot = v;
            }
        }
        value.is_some()
    }

    /// Input outside a screen. In the phase a move updates the hover, and a
    /// left press on a button ends it.
    pub(super) fn map_input(&mut self, ev: Input) {
        if self.pmap.is_some() {
            self.pmap_input(ev);
            return;
        }
        if self.map.is_none() || self.wait != Wait::Map {
            return;
        }
        match ev {
            Input::Move(x, y) => {
                self.pointer = (x, y);
                self.map_hover();
            }
            Input::Down(x, y) => {
                self.pointer = (x, y);
                if self.map_hover() {
                    self.end_map_phase();
                }
            }
            _ => {}
        }
    }

    /// Makes the button state of the layer at `pos`, which just got the
    /// picture `name`: the strip is cut into two frames (normal, hover),
    /// the select value comes from `[button object]` and the mask from
    /// `<name>_hit`. A button that cannot be made becomes a failed slot.
    pub(super) fn prepare_button(&mut self, pos: usize, name: &str) {
        let id = self.layers.slots[pos].id;
        self.buttons.remove(&id);
        let Some(pic) = self.layers.slots[pos].picture.clone() else {
            return;
        };
        let sec = self.game_cfg().and_then(|c| c.section("button object"));
        let listed = sec.and_then(|s| s.get(name)).map(str::to_string);
        let value = match (&listed, sec.is_some_and(|s| !s.entries().is_empty())) {
            (Some(v), _) if v.trim_start().starts_with('#') => {
                self.report(format!("button object {name:?}: definition file"));
                None
            }
            (Some(v), _) => match parse_button_value(v) {
                Some(vf) => Some(vf),
                None => {
                    self.report(format!("button object {name:?}: value {v:?}"));
                    None
                }
            },
            // Script 3.1 and older (the programs up to 2016) takes a name that the
            // cfg lacks as value 0 with two frames, and says nothing. The
            // 2018 program (3.2) reads through a null string there and the
            // 2020 program and later (3.2 for 館, 3.3) report an error and
            // do not make the button.
            (None, true) if self.vm.script().version >= (3, 2) => {
                self.report(format!("button object {name:?} is not in bsxx.cfg"));
                None
            }
            (None, _) => Some((0, 2)),
        };
        let Some((value, frames)) = value else {
            let s = &mut self.layers.slots[pos];
            s.picture = None;
            s.state = State::Failed;
            return;
        };
        let strip = split_strip(&pic, frames);
        // Without a mask picture the whole cell is a hit.
        let mask = self
            .assets
            .hit_mask(&format!("{name}_hit"))
            .unwrap_or_else(|| HitMask {
                width: strip.width,
                height: strip.height,
                hit: vec![true; strip.width as usize * strip.height as usize],
            });
        self.layers.slots[pos].picture = Some(Rc::new(strip));
        self.buttons.insert(
            id,
            Button {
                value,
                mask,
                hover: false,
            },
        );
    }

    /// Like `snapshot`, but a running transition counts as done: what the
    /// screen will show.
    pub(crate) fn snapshot_final(&self) -> Canvas {
        let scene = match &self.transition {
            Some(t) => t.new.clone(),
            None => self.snapshot_scene(),
        };
        self.draw_over(scene)
    }
}

/// `value` or `value, n` of `[button object]`: the select value and the
/// number of frames (2 when absent; 0 counts as 1). Numbers may be written
/// as `0x` hex (Read: the value is a 32-bit number, so `0x80001001` is a
/// negative select value); a hex value is the form 学園3 uses.
fn parse_button_value(v: &str) -> Option<(i32, u32)> {
    let mut it = v.split(',');
    let value = bsxx_format::cfg::int_value(it.next()?.trim())? as i32;
    let frames = match it.next() {
        None => 2,
        Some(n) => u32::try_from(bsxx_format::cfg::int_value(n.trim())?)
            .ok()?
            .max(1),
    };
    it.next().is_none().then_some((value, frames))
}

/// A picture of one part cut into `frames` cells of equal height, as parts
/// of the same place; a picture of several parts is kept.
pub(super) fn split_strip(p: &Picture, frames: u32) -> Picture {
    let [one] = p.parts.as_slice() else {
        return p.clone();
    };
    let n = frames.clamp(1, one.height.max(1));
    let h = one.height / n;
    let row = one.width as usize * 4;
    let part = |k: usize| Part {
        height: h,
        rgba: one.rgba[k * h as usize * row..(k + 1) * h as usize * row].to_vec(),
        ..one.clone()
    };
    Picture {
        width: p.width,
        height: h,
        parts: (0..n as usize).map(part).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_button_value as parse;

    #[test]
    fn button_values_parse() {
        assert_eq!(parse("5"), Some((5, 2)));
        assert_eq!(parse("11, 3"), Some((11, 3)));
        assert_eq!(parse("-1,2"), Some((-1, 2)));
        assert_eq!(parse("4, 0"), Some((4, 1)));
        assert_eq!(parse("0x00004001, 3"), Some((0x4001, 3)));
        assert_eq!(parse("0x80001001, 3"), Some((0x8000_1001u32 as i32, 3)));
        assert_eq!(parse("0x10"), Some((16, 2)));
        assert_eq!(parse("4, x"), None);
        assert_eq!(parse("4, 2, 1"), None);
    }
}
