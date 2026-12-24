//! Loading and writing the original game's save files.
//!
//! The file layouts are in `bsxx_format::save` and `docs/saves.md`. This
//! module maps them onto the session: the VM state, the layer list, the
//! sound state, the `@` variables, the choice counters. What the runtime
//! has no state for (thumbnail, play time, read flags, most scalar fields)
//! is kept in [`SaveRest`] as loaded, so that loading a file and writing it
//! again gives the same bytes.

use crate::layers::{is_effect_kind, State};
use crate::picture::{BLEND_ALPHA, BLEND_MAX};
use crate::screens::{SlotRequest, SlotsView};
use crate::session::{
    Result, Session, UI_MODE_CUSTOM_MAP, UI_MODE_NORMAL, UI_MODE_PLAIN_MAP, UI_MODE_STATE,
};
use bsxx_audio::SoundState;
use bsxx_format::datadb::DataDb;
use bsxx_format::save::{
    choice_bytes, choice_words, ColourAdjust, CommonSave, FlagTable, LayerState, LuaText,
    MuseumItem, ObjectBase, ObjectExtra, ObjectPayload, SaveGeneration, SlotInfo, SlotObject,
    SlotSave, UnlockEntry, VmState, WindowState,
};
use bsxx_format::script::CONSTANT_TABLE;
use bsxx_vm::{Choice, Error};
use std::collections::BTreeMap;

/// Lists in the museum item of the common file (Read from the samples).
const MUSEUM_LISTS: usize = 10;

/// The windows of the engine itself: message, game menu, information.
const OWN_WINDOWS: usize = 3;

/// Colour adjustment of a new object manager: on, no colours.
const MANAGER_COLOUR: ColourAdjust = ColourAdjust {
    enabled: 1,
    script: (0, 0),
    background: (0, 0),
};

/// The kind of the padding layers (see `SlotObject::kind`).
const KIND_RESERVED: u32 = 2;

/// The animation part of a node with no script attached: not running, stop
/// frame 0x7FFFFFFF and stop state 0xFFFFFFFF, as in the real files.
fn reserved_extra() -> ObjectExtra {
    ObjectExtra::Anim {
        script: String::new(),
        script_units: Vec::new(),
        running: 0,
        elapsed_ms: 0,
        passes_left: 0,
        last_frame: 0,
        stop_frame: 0x7FFF_FFFF,
        stop_state: 0xFFFF_FFFF,
        pass_elapsed_ms: 0,
    }
}

/// A padding node: hidden, no picture, nothing set.
fn reserved_node() -> SlotObject {
    SlotObject {
        kind: KIND_RESERVED,
        visibility: 0xFF,
        param1: 0,
        param2: 0,
        name: "reserved".into(),
        name_units: "reserved".encode_utf16().collect(),
        payload: ObjectPayload {
            base: ObjectBase {
                x: 0,
                y: 0,
                x2: 0,
                y2: 0,
                delta_x: 0,
                delta_y: 0,
                src_left: 0,
                src_top: 0,
                cell_width: 0,
                cell_height: 0,
                frame: 0,
                frame_count: 1,
                blend: BLEND_ALPHA as u32,
                alpha: 0xFF,
                alpha_padding: [0; 3],
                scale: 1.0,
                rotation: [0.0; 3],
                unknown_94: 0,
                unknown_98: 0,
            },
            extra: Some(reserved_extra()),
        },
    }
}

/// Saved data the session has no state of its own for.
#[derive(Default)]
pub(crate) struct SaveRest {
    /// The slot file last loaded; written back with the live parts replaced.
    slot: Option<SlotSave>,
    /// The common file last loaded, or the one made by `save_common`.
    common: Option<CommonSave>,
    /// Layer objects of the loaded slot with the id of the slot they made.
    objects: Vec<(u64, SlotObject)>,
    /// `reserved` nodes of the loaded slot by list position (the session
    /// has an empty slot there).
    reserved: BTreeMap<usize, SlotObject>,
    /// What the scripts stored last (see `collect_lua`): the common and the
    /// private data.
    lua: [Option<LuaText>; 2],
}

/// The save layout the runtime writes for a script without a file to go by.
pub(crate) fn generation_of(script: &bsxx_format::script::Script) -> SaveGeneration {
    match script.version.0 {
        2 => SaveGeneration::G2012,
        _ => SaveGeneration::G2022,
    }
}

impl SaveRest {
    /// The layer at `pos` left the list: the placeholders after it move
    /// down with the other layers.
    pub(crate) fn layer_removed(&mut self, pos: usize) {
        self.reserved = std::mem::take(&mut self.reserved)
            .into_iter()
            .filter(|(at, _)| *at != pos)
            .map(|(at, node)| (at - usize::from(at > pos), node))
            .collect();
    }

    /// The last slot and sort mode of the common file, for the data screen.
    pub(crate) fn view(&self) -> SlotsView {
        match &self.common {
            Some(c) => SlotsView {
                last_slot: c.last_slot,
                sort: c.slot_sort,
            },
            None => SlotsView::default(),
        }
    }
}

fn err(text: impl Into<String>) -> Error {
    Error::Format(text.into())
}

fn hash_error(what: &str, file: &[u8; 32], script: &[u8; 32]) -> Error {
    err(format!(
        "{what} belongs to another script: it holds hash {}, this script is {}",
        bsxx_format::save::hash_text(file),
        bsxx_format::save::hash_text(script)
    ))
}

/// A choice record in the save: `[unknown, id, kind, value, target, extra]`.
/// A new record gets -1 as its unknown first word.
fn choice_to_raw(c: &Choice) -> [u8; 24] {
    choice_bytes(&[-1, c.id, c.kind, c.value, c.target, c.extra])
}

fn choice_from_raw(r: &[u8; 24]) -> Choice {
    let w = choice_words(r);
    Choice {
        id: w[1],
        kind: w[2],
        value: w[3],
        target: w[4],
        extra: w[5],
    }
}

/// The message ring of a save as the VM's list, oldest first.
///
/// Read: the 50 slots are a circular buffer, `ring_start` is the oldest
/// entry and every used slot holds an offset (empty slots are -1).
fn ring_from_save(vm: &VmState) -> Vec<usize> {
    let used = vm.message_ring.iter().filter(|&&v| v >= 0).count();
    let n = vm.message_ring.len();
    (0..used)
        .map(|i| vm.message_ring[(vm.ring_start as usize + i) % n])
        .filter(|&v| v >= 0)
        .map(|v| v as usize)
        .collect()
}

impl Session {
    fn constant_index(&self, name: &str) -> Option<u32> {
        let sc = self.vm.script();
        (0..sc.string_count(CONSTANT_TABLE))
            .find(|&i| sc.string(CONSTANT_TABLE, i).is_ok_and(|s| s == name))
            .map(|i| i as u32)
    }

    fn constant_name(&self, index: u32) -> Option<String> {
        self.vm.script().string(CONSTANT_TABLE, index as usize).ok()
    }

    /// The sound state of a save as names; indices the script does not
    /// have are left out.
    fn sound_state_of(&self, s: &SlotSave) -> SoundState {
        SoundState {
            bgm: u32::try_from(s.bgm_index)
                .ok()
                .and_then(|i| self.constant_name(i)),
            loop_se: s
                .looping_se
                .iter()
                .filter_map(|&i| self.constant_name(i))
                .collect(),
            loop_voices: s
                .looping_voices
                .iter()
                .filter_map(|(k, i)| {
                    // Read: the second value of the sound side is the
                    // character prefix, the two units packed.
                    let extra = k[0] as i32 | (k[1] as i32) << 16;
                    Some((self.constant_name(*i)?, extra))
                })
                .collect(),
        }
    }

    /// The gauge rows of the extra window when slot files carry them: the
    /// window has rows (`desire` in the cfg) and the save generation is the
    /// 2014 kind (Read: the 2014 and 2016 builds write them, the later
    /// ones write a level word instead). The window's index is 3.
    fn gauge_for_slot(&self, g: SaveGeneration) -> Option<Vec<(i32, i32)>> {
        (g == SaveGeneration::G2014 && self.gauge_row_count() > 0).then(|| self.gauge_row_values())
    }

    /// What `load_slot` does: replace the VM state, the layers, and the sound
    /// state with the saved ones.
    ///
    /// A save made for another script (the hash of the code section is
    /// different) or with other array sizes is refused and nothing changes.
    pub fn load_slot(&mut self, save: &SlotSave) -> Result<()> {
        let want = self.vm.script().save_hash();
        if save.hash != want {
            return Err(hash_error("the slot file", &save.hash, &want));
        }
        let v = &save.vm;
        for (what, got, have) in [
            ("stack", v.stack.len(), self.vm.stack.len()),
            ("registers", v.registers.len(), self.vm.registers.len()),
            ("variables", v.variables.len(), self.vm.variables.len()),
        ] {
            if got != have {
                return Err(err(format!(
                    "the slot file has {got} {what}, the script has {have}"
                )));
            }
        }
        if save
            .tables
            .as_ref()
            .is_some_and(|t| !DataDb::cells_fit(&self.db.private, t))
        {
            return Err(err("the slot file has data tables of another size"));
        }
        let old = save.generation == SaveGeneration::G2012;
        self.vm.pc = v.pc as usize;
        self.vm.sp = v.sp as usize;
        self.vm.stack.clone_from(&v.stack);
        self.vm.registers.clone_from(&v.registers);
        self.vm.variables.clone_from(&v.variables);
        self.vm.message_ring = ring_from_save(v).into();
        self.vm.choices = v.choices.iter().map(choice_from_raw).collect();
        self.vm.select_operand = v.select_operand;
        self.vm.label = v.label.unwrap_or(-1);
        self.vm.pending = (v.pending.0, v.pending.1 != 0);

        if let Some(t) = &save.tables {
            DataDb::set_cells(&mut self.db.private, t);
        }
        self.set_lua_sys_button(save.unknown_byte != 0);
        if let Some(t) = &save.lua {
            self.lua_restore("RestorePrivateData", &stream_bytes(t));
        }

        let state = self.sound_state_of(save);
        if let Some(snd) = self.sound_mut() {
            snd.restore(&state);
        }

        // The dress stages are in place before the character pictures are
        // built from the layer nodes.
        self.options.dress.set_counters(save.counters);
        self.options.dress.apply_stage(&save.costume_stage);
        self.clear_scene();
        self.saves.objects.clear();
        self.saves.reserved.clear();
        // Read: the slot keeps the chart's current bits, page and id.
        if let (Some(c), Some(l)) = (&mut self.chart, &save.layers) {
            let [page, id] = l.flag_words;
            c.load_slot_table(page, id, l.flag_table.count, &l.flag_table.rest);
        }
        if let Some(l) = &save.layers {
            // In place before the character pictures are built, which take it.
            self.colour = crate::tint::ColourState {
                enabled: l.colour.enabled != 0,
                script: l.colour.script,
                background: l.colour.background,
            };
            for o in &l.objects {
                self.place_object(o);
            }
        }
        // Show the rebuilt layers at once, as a commit with id 0 does.
        self.commit(0, 0, None);
        self.saves.slot = Some(save.clone());
        // Windows come back in their saved states, then the last message.
        let mut states: Vec<u32> = save
            .layers
            .as_ref()
            .map(|l| l.windows.iter().map(|w| w.state.unwrap_or(0)).collect())
            .unwrap_or_default();
        if old {
            // Read: the custom windows follow the three of the engine.
            let own = states.split_off(states.len().min(OWN_WINDOWS));
            self.info_windows_mut()
                .set_shown(own.into_iter().map(|s| s == 0));
        }
        if self.gauge_for_slot(save.generation).is_some() {
            let rows: Vec<(i32, i32)> = save
                .layers
                .as_ref()
                .and_then(|l| l.windows.get(3))
                .map(|w| {
                    w.extra
                        .chunks_exact(2)
                        .map(|p| (p[0] as i32, p[1] as i32))
                        .collect()
                })
                .unwrap_or_default();
            self.set_gauge_row_values(&rows);
        }
        self.sync = (save.sync_messages, -1);
        self.pans = save
            .pan_map
            .iter()
            .map(|&(k, v)| (k, f32::from_bits(v)))
            .collect();
        self.push_pans();
        self.after_load(&states);
        if self.wait != crate::session::Wait::Message {
            self.sync = (0, 0);
        }
        // A slot saved in the map phase goes back into it, without a save.
        if save.ui_mode == UI_MODE_CUSTOM_MAP {
            self.begin_map_phase();
        } else if save.ui_mode == UI_MODE_PLAIN_MAP {
            self.plain_map_after_load();
        } else if save.ui_mode == UI_MODE_STATE {
            // Read: the custom state the slot was saved in opens again.
            self.close_screens();
            let name = String::from_utf16_lossy(&save.unknown_text);
            self.open_named(&format!("state {name}"));
        }
        Ok(())
    }

    /// Puts a saved node at the tail of the layer list. A `reserved` node
    /// (the engine's padding) becomes an empty slot, so that the layer
    /// numbers after it stay what they were.
    fn place_object(&mut self, o: &SlotObject) {
        if is_effect_kind(o.kind) {
            let pos = self.layers.push(o.kind, &o.name);
            self.layers.slots[pos].effect =
                Some((o.kind as i32 - 0xE0, o.param1 as i32, o.param2 as i32));
            return;
        }
        if o.kind == KIND_RESERVED && o.name == "reserved" {
            let pos = self.layers.push(KIND_RESERVED, &o.name);
            self.layers.blank(pos);
            self.saves.reserved.insert(pos, o.clone());
            return;
        }
        let pos = self.layers.push(o.kind, &o.name);
        self.set_picture(pos, &o.name);
        let base = &o.payload.base;
        let slot = &mut self.layers.slots[pos];
        slot.x = base.x;
        slot.y = base.y;
        slot.delta = (base.delta_x, base.delta_y);
        slot.alpha = base.alpha;
        slot.frame = base.frame;
        slot.scale = base.scale as f64;
        slot.rotation = base.rotation;
        match o.visibility {
            0xFF => slot.state = State::Hidden,
            0xFE => slot.state = State::Failed,
            _ => {}
        }
        // The blend mode of the saved object wins over the picture's own.
        if let Some(pic) = &slot.picture {
            if pic.parts.len() == 1 && base.blend <= BLEND_MAX as u32 {
                let b = base.blend as u8;
                if pic.parts[0].blend != b {
                    let mut p = (**pic).clone();
                    p.parts[0].blend = b;
                    slot.picture = Some(std::rc::Rc::new(p));
                }
            }
        }
        let id = slot.id;
        self.saves.objects.push((id, o.clone()));
        // Read: the background is loaded like the script loads one, so its
        // colour comes from the config again and not from the file.
        if matches!(o.kind, 1 | 0x81) {
            self.colour.background = crate::tint::of_background(self.game_cfg(), &o.name);
        }
    }

    /// One layer slot as a save node, or `None` for a placeholder.
    fn node_of(&self, s: &crate::layers::Slot) -> SlotObject {
        let (w, h) = s.picture.as_ref().map_or((0, 0), |p| (p.width, p.height));
        let blend = s
            .picture
            .as_ref()
            .and_then(|p| p.first())
            .map_or(BLEND_ALPHA as u32, |p| p.blend as u32);
        let visibility = match s.state {
            State::Visible => 0,
            State::Hidden => 0xFF,
            State::Failed => 0xFE,
        };
        SlotObject {
            kind: s.kind,
            visibility,
            param1: 0,
            param2: 0,
            name: s.name.clone(),
            name_units: s.name.encode_utf16().collect(),
            payload: ObjectPayload {
                base: ObjectBase {
                    x: s.x,
                    y: s.y,
                    x2: s.x,
                    y2: s.y,
                    delta_x: s.delta.0,
                    delta_y: s.delta.1,
                    src_left: 0,
                    src_top: h.wrapping_mul(s.frame) as i32,
                    cell_width: w,
                    cell_height: h,
                    frame: s.frame,
                    frame_count: 1,
                    blend,
                    alpha: s.alpha,
                    alpha_padding: [0; 3],
                    scale: s.scale as f32,
                    rotation: s.rotation,
                    unknown_94: 0,
                    unknown_98: 0,
                },
                extra: (s.kind == KIND_RESERVED).then(reserved_extra),
            },
        }
    }

    /// A node kept from the loaded file, with the fields the session owns
    /// written over it. Fields that did not change keep their stored bits.
    fn merge_node(&self, raw: &SlotObject, s: &crate::layers::Slot) -> SlotObject {
        let fresh = self.node_of(s);
        let mut o = raw.clone();
        let (b, f) = (&mut o.payload.base, &fresh.payload.base);
        if (b.x, b.y) != (f.x, f.y) {
            (b.x, b.y, b.x2, b.y2) = (f.x, f.y, f.x, f.y);
        }
        if (b.delta_x, b.delta_y) != (f.delta_x, f.delta_y) {
            (b.delta_x, b.delta_y) = (f.delta_x, f.delta_y);
        }
        if b.frame != f.frame {
            b.frame = f.frame;
            b.src_top = f.src_top;
        }
        b.alpha = f.alpha;
        if b.scale as f64 != s.scale {
            b.scale = f.scale;
        }
        if b.rotation.map(f32::to_bits) != f.rotation.map(f32::to_bits) {
            b.rotation = f.rotation;
        }
        if (o.visibility == 0xFF) != (fresh.visibility == 0xFF)
            || (o.visibility == 0xFE) != (fresh.visibility == 0xFE)
        {
            o.visibility = fresh.visibility;
        }
        o
    }

    /// The layer list as save nodes, in list order. Trailing placeholders are
    /// dropped; one before a used one becomes a `reserved` node, as
    /// the engine pads a gap. Nodes that came from a loaded save keep
    /// their raw fields. Screen-effect slots are not written: the node
    /// shape of an effect is not settled.
    fn objects_for_save(&self) -> Vec<SlotObject> {
        let slots = &self.layers.slots;
        let last_used = slots
            .iter()
            .rposition(|s| !s.is_free() && !is_effect_kind(s.kind));
        // Padding that ended the loaded list stays.
        let kept_tail = self.saves.reserved.keys().next_back().copied();
        let end = match (last_used, kept_tail) {
            (Some(u), Some(k)) => (u + 1).max(k + 1).min(slots.len()),
            (Some(u), None) => u + 1,
            (None, Some(k)) => (k + 1).min(slots.len()),
            (None, None) => 0,
        };
        let mut out = Vec::new();
        for (pos, s) in slots.iter().enumerate().take(end) {
            if is_effect_kind(s.kind) {
                continue;
            }
            if s.is_free() {
                out.push(
                    self.saves
                        .reserved
                        .get(&pos)
                        .cloned()
                        .unwrap_or_else(reserved_node),
                );
                continue;
            }
            let kept = self
                .saves
                .objects
                .iter()
                .find(|(id, o)| *id == s.id && o.kind == s.kind && o.name == s.name);
            out.push(match kept {
                Some((_, raw)) => self.merge_node(raw, s),
                None => self.node_of(s),
            });
        }
        out
    }

    fn blank_slot(&self) -> SlotSave {
        let g = generation_of(self.vm.script());
        let old = g == SaveGeneration::G2012;
        let mut raw = vec![0u8; g.info_len()];
        if !old {
            raw[0x48..0x4C].copy_from_slice(&u32::MAX.to_le_bytes());
        }
        let windows = OWN_WINDOWS + self.info_windows().shown().len();
        SlotSave {
            generation: g,
            hash: self.vm.script().save_hash(),
            thumbnail: Vec::new(),
            info: SlotInfo::decode(&raw),
            play_time: [0; 9],
            ui_mode: UI_MODE_NORMAL,
            unknown_text: Vec::new(),
            unknown_byte: 1,
            counters: [0; 3],
            costume_stage: Vec::new(),
            tables: old.then(Vec::new),
            vm: VmState {
                pc: 0,
                sp: 0,
                stack: Vec::new(),
                registers: Vec::new(),
                variables: Vec::new(),
                last_message: 0,
                ring_start: 0,
                ring_write: 0,
                message_ring: [-1; 50],
                choices: Vec::new(),
                select_operand: -1,
                label: g.has_label().then_some(-1),
                pending: (0, 0),
            },
            lua: Some(LuaText::from_text("{}")),
            sync_messages: 0,
            bgm_index: -1,
            looping_se: Vec::new(),
            looping_voices: Vec::new(),
            pan_map: Vec::new(),
            layers: Some(LayerState {
                colour: MANAGER_COLOUR,
                objects: Vec::new(),
                windows: vec![
                    WindowState {
                        state: Some(0),
                        extra: Vec::new()
                    };
                    windows
                ],
                flag_words: [0, 0],
                flag_table: FlagTable::default(),
            }),
            raw_rest: Vec::new(),
        }
    }

    /// The session as a slot file. Fields the runtime has no state for come
    /// from the slot loaded before, else from plain defaults (no thumbnail,
    /// empty date, 2022 engine layout).
    pub fn save_slot(&self) -> SlotSave {
        let mut s = match &self.saves.slot {
            Some(t) => t.clone(),
            None => self.blank_slot(),
        };
        s.hash = self.vm.script().save_hash();
        // The mode of the loaded file stays, except that the map phases and
        // their leftovers are mapped: 9 inside the custom map, 7 inside the
        // plain map (Read), else 1 (Files: the value in normal play).
        s.ui_mode = match (self.map_active(), self.plain_map_active(), s.ui_mode) {
            (true, _, _) => UI_MODE_CUSTOM_MAP,
            (false, true, _) => UI_MODE_PLAIN_MAP,
            (false, false, UI_MODE_CUSTOM_MAP | UI_MODE_PLAIN_MAP | UI_MODE_STATE) => {
                UI_MODE_NORMAL
            }
            (false, false, m) => m,
        };
        // 10 while a custom state is open, with its name (Read).
        if let Some(name) = self.open_state() {
            s.ui_mode = UI_MODE_STATE;
            s.unknown_text = name.encode_utf16().collect();
        }
        if let Some(on) = self.lua_sys_button() {
            s.unknown_byte = u8::from(on);
        }
        if let (Some(t), Some(live)) = (&mut s.lua, &self.saves.lua[1]) {
            t.clone_from(live);
        }
        let old = s.generation == SaveGeneration::G2012;
        if let Some(t) = &mut s.tables {
            *t = DataDb::cells(&self.db.private);
        }
        if self.vm.label >= 0 {
            s.info.label = self.vm.label as u32;
        }
        let was = s.vm.clone();
        let v = &mut s.vm;
        v.pc = self.vm.pc as u32;
        v.sp = self.vm.sp as u32;
        v.stack.clone_from(&self.vm.stack);
        v.registers.clone_from(&self.vm.registers);
        v.variables.clone_from(&self.vm.variables);
        // The ring, choices and pending byte keep their stored form while
        // they still mean the same thing.
        let live_ring: Vec<usize> = self.vm.message_ring.iter().copied().collect();
        if ring_from_save(&was) != live_ring {
            v.message_ring = [-1; 50];
            for (i, &pc) in live_ring.iter().rev().take(50).rev().enumerate() {
                v.message_ring[i] = pc as i32;
            }
            let n = live_ring.len().min(50);
            v.ring_start = 0;
            v.ring_write = (n % 50) as u32;
            v.last_message = live_ring.last().map_or(0, |&p| p as u32);
        }
        v.choices = self
            .vm
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| match was.choices.get(i) {
                Some(r) if choice_from_raw(r) == *c => *r,
                _ => choice_to_raw(c),
            })
            .collect();
        v.select_operand = self.vm.select_operand;
        if v.label.is_some() {
            v.label = Some(self.vm.label);
        }
        if (was.pending.1 != 0) != self.vm.pending.1 || was.pending.0 != self.vm.pending.0 {
            v.pending = (self.vm.pending.0, self.vm.pending.1 as u8);
        }

        // Sound: the loaded indices stay unless the live state differs
        // from what they name.
        if let Some(snd) = self.sound() {
            let live = snd.state();
            if live != self.sound_state_of(&s) {
                s.bgm_index = live
                    .bgm
                    .as_deref()
                    .and_then(|n| self.constant_index(n))
                    .map_or(-1, |i| i as i32);
                s.looping_se = live
                    .loop_se
                    .iter()
                    .filter_map(|n| self.constant_index(n))
                    .collect();
                s.looping_voices = live
                    .loop_voices
                    .iter()
                    .filter_map(|(n, extra)| {
                        let k = [*extra as u16, (*extra >> 16) as u16];
                        Some((k, self.constant_index(n)?))
                    })
                    .collect();
            }
        }

        s.sync_messages = if self.wait == crate::session::Wait::Message {
            self.sync.0
        } else {
            0
        };
        s.pan_map = self.pans.iter().map(|&(k, v)| (k, v.to_bits())).collect();

        // Read: the day and time values of the info record are the
        // variables the header names for register ids 0 and 1. A loaded
        // record keeps its values.
        if self.saves.slot.is_none() {
            s.info.register0 = self.header_register(0) as u32;
            s.info.register1 = self.header_register(1) as u32;
        }
        if let Some((_, text)) = &self.message {
            if self.saves.slot.is_none() {
                s.info.text = text.clone();
            }
        }
        s.counters = self.options.dress.counters();
        self.options.dress.store(&mut s.costume_stage, |c| c.stage);
        let objects = self.objects_for_save();
        let gauge = self.gauge_for_slot(s.generation);
        let colour = ColourAdjust {
            enabled: u8::from(self.colour.enabled),
            script: self.colour.script,
            background: self.colour.background,
        };
        if let Some(l) = &mut s.layers {
            l.objects = objects;
            l.colour = colour;
            // Read: a shown window is state 0, one hidden by the script 1
            // (bit 0 of the state word; bit 1 is the temporary hide of the
            // right button, which a save does not meet).
            let engine = if old { OWN_WINDOWS } else { self.windows.len() };
            let own = self.info_windows().shown().filter(|_| old);
            let live = self.windows[..engine].iter().copied().chain(own);
            for (w, on) in l.windows.iter_mut().zip(live) {
                let shown = w.state == Some(0);
                if w.state.is_some() && shown != on {
                    w.state = Some(u32::from(!on));
                }
            }
            if let Some(rows) = &gauge {
                // Read: the 2014 and 2016 builds write the extra window's
                // state word and then a start and a target per gauge row.
                let at = 3;
                while l.windows.len() <= at {
                    l.windows.push(WindowState {
                        state: Some(0),
                        extra: Vec::new(),
                    });
                }
                let w = &mut l.windows[at];
                w.state = Some(u32::from(!self.windows[at]));
                w.extra = rows
                    .iter()
                    .flat_map(|&(a, b)| [a as u32, b as u32])
                    .collect();
            }
            if let Some(c) = &self.chart {
                let (page, id, count, rest) = c.slot_table();
                l.flag_words = [page, id];
                l.flag_table = FlagTable { count, rest };
            }
        }
        s
    }

    /// Applies a common file: the `@` variables and the choice counters
    /// become the session's; everything else is kept for `save_common`.
    pub fn load_common(&mut self, common: &CommonSave) -> Result<()> {
        let want = self.vm.script().save_hash();
        if common.hash != want {
            return Err(hash_error("common.dat", &common.hash, &want));
        }
        if common.globals.len() != self.vm.globals.len() {
            return Err(err(format!(
                "common.dat has {} @ variables, the script has {}",
                common.globals.len(),
                self.vm.globals.len()
            )));
        }
        self.vm.globals.clone_from(&common.globals);
        if let Some(t) = &common.tables {
            if !DataDb::set_cells(&mut self.db.common, t) {
                self.report("common.dat: data tables of another size");
            }
        }
        if let Some(t) = &common.lua {
            self.lua_restore("RestoreCommonData", &stream_bytes(t));
        }
        self.picks = common
            .choice_flags
            .iter()
            .enumerate()
            .filter(|(_, &b)| b != 0)
            .map(|(i, &b)| (i as i32, b as u32))
            .collect();
        self.set_read_flags(&common.read_flags);
        self.options.dress.apply_seen(&common.costume_seen, false);
        self.load_seen_flags(common, false);
        // Read: `common.dat` keeps the chart's seen bits.
        if let Some(c) = &mut self.chart {
            c.load_seen_table(common.flag_table.count, &common.flag_table.rest);
        }
        // Read: the scene playlist is kept in the museum lists. The scene
        // page turns the items into scene positions when it opens.
        let mem = &mut self.options.museum;
        mem.playlist.clear();
        mem.playlist_keys = common
            .museum
            .iter()
            .map(|l| l.iter().map(|i| [i.page, i.index, i.extra]).collect())
            .collect();
        mem.playlist_ready = false;
        // Read: the file keeps the group volumes as plain factors, the
        // same ones the config screen sets (the master is not in it).
        let o = &mut self.options;
        o.bgm_volume = common.bgm_volume;
        o.attenuated_bgm = common.bgm_attenuated_volume;
        o.se_volume = common.se_volume;
        o.bgs_volume = common.bgs_volume;
        o.voice_volume = common.voice_volume;
        o.bgv_volume = common.bgv_volume;
        // Read: the float after the settings block is the master volume,
        // clamped to 0..1 by its setter.
        if common.master_volume.is_finite() {
            o.master_volume = common.master_volume.clamp(0.0, 1.0);
        }
        self.apply_settings(common);
        self.holds_loaded();
        let o = self.options.clone();
        if let Some(sound) = self.sound_mut() {
            crate::screens::config::push_volumes(&o, sound);
        }
        // Read: every entry starts locked, the saved entries with value 1
        // unlock theirs; unknown ids are skipped and the last duplicate wins.
        if let Some(list) = &common.unlock {
            let mut state: Vec<(String, bool)> = Vec::new();
            for e in list {
                let id = String::from_utf8_lossy(&e.name).into_owned();
                match state.iter_mut().find(|(n, _)| *n == id) {
                    Some(x) => x.1 = e.value == 1,
                    None => state.push((id, e.value == 1)),
                }
            }
            self.set_achievements(
                state
                    .into_iter()
                    .filter_map(|(n, on)| on.then_some(n))
                    .collect(),
            );
        }
        self.saves.common = Some(common.clone());
        Ok(())
    }

    /// Takes the CG and scene seen flags of a common file. Read: flags of
    /// another length than the game's list are passed over. With `merge`
    /// what was seen in this run stays seen.
    fn load_seen_flags(&mut self, c: &CommonSave, merge: bool) {
        self.seen_lists();
        let o = &mut self.options;
        for (own, file) in [
            (&mut o.cg_seen, &c.cg_seen),
            (&mut o.scene_seen, &c.scene_seen),
        ] {
            if own.len() != file.len() {
                continue;
            }
            for (a, &b) in own.iter_mut().zip(file) {
                *a = if merge { (*a).max(b) } else { b };
            }
        }
    }

    /// The actor slot of a voice map entry: the actor whose `voiceNN` key
    /// of `[config screen]` holds the entry's prefix.
    fn voice_slot(&self, key: [u16; 2]) -> Option<usize> {
        let prefix = String::from_utf16(&key).ok()?;
        crate::screens::config::voice_speaker(self.game_cfg(), &prefix)
    }

    /// The player settings stored in the common file go into the options.
    /// The per-character voice volumes and the settings block of items 4 to
    /// 14 are applied in every layout (the block has the same fields in the
    /// same order in the 2014 to 2023 builds; see `is_switch_tail` for the
    /// one build whose tail differs).
    fn apply_settings(&mut self, c: &CommonSave) {
        for &(key, voice, bgv) in &c.voice_map {
            if let Some(i) = self.voice_slot(key) {
                self.options.actor_voice[i] = voice;
                self.options.actor_bgv[i] = bgv;
            }
        }
        let speed = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let o = &mut self.options;
        o.full_screen = c.full_screen != 0;
        o.wipe = c.wipe != 0;
        o.text_speed = speed(c.text_speed, crate::screens::config::DEFAULT_SPEED);
        o.auto_factor = f64::from(speed(c.auto_speed, crate::screens::config::DEFAULT_SPEED));
        let argb = c.message_bg_color;
        o.window_color = [
            (argb >> 16) as u8,
            (argb >> 8) as u8,
            argb as u8,
            (argb >> 24) as u8,
        ];
        o.layer_actions = c.layer_actions;
        // The windows' hold switches. Nothing turns the message window's off,
        // so a 0 there marks a file this program wrote before it knew them.
        if c.window_flags.first().is_some_and(|&f| f != 0) {
            for (hold, &f) in o
                .hold
                .iter_mut()
                .zip(c.window_flags.iter().take(OWN_WINDOWS))
            {
                *hold = f != 0;
            }
        }
        if let Some((b, at)) = switches(c) {
            let on = |i: usize| b[i] != 0;
            for &(i, bit) in at.fx {
                o.effects = o.effects & !bit | if on(i) { bit } else { 0 };
            }
            self.auto = on(at.auto);
            o.cease_skip = on(at.cease);
            o.skip_unread = on(at.cease + 1);
            o.voice_mode = b[at.cease + 2].min(3);
            return;
        }
        o.effects = c.option_flags;
        let [auto, cease, unread, voice] = c.mode_bytes;
        self.auto = auto != 0;
        o.cease_skip = cease != 0;
        o.skip_unread = unread != 0;
        o.voice_mode = voice.min(3);
        // Read: the word after the mode bytes is the BGM selector (0 normal,
        // 1 the alternative set).
        o.bgm_selector = u8::from(c.bgm_selector != 0);
    }

    /// The live settings written into a common file (the inverse of
    /// `apply_settings`). A stored word keeps its value while the setting
    /// it holds is unchanged.
    fn store_settings(&self, c: &mut CommonSave) {
        for (key, voice, bgv) in &mut c.voice_map {
            if let Some(i) = self.voice_slot(*key) {
                *voice = self.options.actor_voice[i];
                *bgv = self.options.actor_bgv[i];
            }
        }
        let keep = |old: u32, on: bool| if (old != 0) == on { old } else { u32::from(on) };
        let o = &self.options;
        c.full_screen = keep(c.full_screen, o.full_screen);
        c.wipe = keep(c.wipe, o.wipe);
        c.text_speed = o.text_speed;
        c.auto_speed = o.auto_factor as f32;
        let [r, g, b, a] = o.window_color.map(u32::from);
        c.message_bg_color = a << 24 | r << 16 | g << 8 | b;
        c.layer_actions = o.layer_actions;
        for (f, &hold) in c.window_flags.iter_mut().take(OWN_WINDOWS).zip(&o.hold) {
            *f = u8::from(hold);
        }
        if let Some((mut b, at)) = switches(c) {
            let keep = |old: u8, on: bool| if (old != 0) == on { old } else { u8::from(on) };
            for &(i, bit) in at.fx {
                b[i] = keep(b[i], o.effects & bit != 0);
            }
            b[at.auto] = keep(b[at.auto], self.auto);
            b[at.cease] = keep(b[at.cease], o.cease_skip);
            b[at.cease + 1] = keep(b[at.cease + 1], o.skip_unread);
            let voice = &mut b[at.cease + 2];
            if (*voice).min(3) != o.voice_mode {
                *voice = o.voice_mode;
            }
            set_switches(c, &b);
            return;
        }
        c.option_flags = o.effects;
        let [auto, cease, unread, voice] = &mut c.mode_bytes;
        *auto = u8::from(self.auto);
        *cease = u8::from(o.cease_skip);
        *unread = u8::from(o.skip_unread);
        *voice = o.voice_mode;
        c.bgm_selector = keep(c.bgm_selector, o.bgm_selector != 0);
    }

    /// Writes `common.dat` into the save folder. The original does it when
    /// it ends and whenever a slot is saved, so a host calls this on exit.
    pub fn write_common(&mut self) -> Result<()> {
        let Some(dir) = self.options.save_dir.clone() else {
            return Ok(());
        };
        std::fs::create_dir_all(&dir).map_err(|e| err(e.to_string()))?;
        self.ensure_common();
        self.collect_lua();
        std::fs::write(dir.join("common.dat"), self.save_common().write())
            .map_err(|e| err(e.to_string()))
    }

    /// Asks the scripts for the data they keep in the save files.
    fn collect_lua(&mut self) {
        for (i, func) in ["StoreCommonData", "StorePrivateData"].iter().enumerate() {
            self.saves.lua[i] = stream_text(&self.lua_store(func));
        }
    }

    /// The entries of the voice map: one per `voiceNN` key of `[config
    /// screen]` (Read), the five of the known files without any.
    fn voice_keys(&self) -> Vec<[u16; 2]> {
        let sec = self.game_cfg().and_then(|c| c.section("config screen"));
        let keys: Vec<[u16; 2]> = (1..100)
            .map_while(|n| sec?.get(&format!("voice{n:02}")))
            .filter_map(|v| {
                let mut u = v.trim().encode_utf16();
                Some([u.next()?, u.next()?])
            })
            .collect();
        if keys.is_empty() {
            return (1..=5)
                .map(|n| [u16::from(b'0'), u16::from(b'0') + n])
                .collect();
        }
        keys
    }

    fn blank_common(&self) -> CommonSave {
        let sc = self.vm.script();
        let generation = generation_of(sc);
        let old = generation == SaveGeneration::G2012;
        // Read: every window keeps its hold switch, which starts on.
        let mut window_flags = vec![1; OWN_WINDOWS];
        window_flags.extend(self.info_windows().shown().filter(|_| old).map(|_| 1));
        CommonSave {
            generation,
            hash: sc.save_hash(),
            last_slot: 0,
            slot_sort: 0,
            full_screen: 0,
            unknown_838: 0,
            wipe: 0,
            liquid: 0,
            text_speed: 0.5,
            auto_speed: 0.5,
            message_bg_color: 0xFF00_0000,
            layer_actions: 0xFFFF_FFFF,
            switches: vec![0; if old { 10 } else { 0 }],
            option_flags: 0,
            mode_bytes: [0; 4],
            bgm_selector: 0,
            option_types: vec![0; 2],
            costume_seen: Vec::new(),
            tables: old.then(Vec::new),
            unlock: None,
            choice_flags: vec![0; sc.choices as usize],
            read_flags: vec![0; sc.messages as usize],
            globals: Vec::new(),
            cg_seen: Vec::new(),
            scene_seen: Vec::new(),
            lua: Some(LuaText::from_text("{}")),
            master_volume: 1.0,
            bgm_volume: 1.0,
            bgm_attenuated_volume: 1.0,
            se_volume: 1.0,
            bgs_volume: 1.0,
            voice_volume: 1.0,
            bgv_volume: 1.0,
            unknown_voice_68: -1,
            voice_map: self.voice_keys().iter().map(|&k| (k, 1.0, 1.0)).collect(),
            unknown_voice_70: [1.0, 1.0],
            window_flags,
            museum: vec![Vec::new(); MUSEUM_LISTS],
            flag_table: FlagTable::default(),
        }
    }

    /// The shared state as a common file: the `@` variables and choice
    /// counters from the session, the rest from the file loaded before or
    /// plain defaults.
    pub fn save_common(&self) -> CommonSave {
        let mut c = match &self.saves.common {
            Some(c) => c.clone(),
            None => self.blank_common(),
        };
        c.hash = self.vm.script().save_hash();
        c.globals.clone_from(&self.vm.globals);
        if let Some(t) = &mut c.tables {
            *t = DataDb::cells(&self.db.common);
        }
        if let (Some(t), Some(live)) = (&mut c.lua, &self.saves.lua[0]) {
            t.clone_from(live);
        }
        for (i, &b) in self.read_flags().iter().enumerate() {
            match c.read_flags.get_mut(i) {
                Some(f) => *f |= b,
                None => c.read_flags.push(b),
            }
        }
        self.options.dress.store(&mut c.costume_seen, |x| x.seen);
        // A game without a list keeps the bytes of the file.
        for (to, from) in [
            (&mut c.cg_seen, &self.options.cg_seen),
            (&mut c.scene_seen, &self.options.scene_seen),
        ] {
            if !from.is_empty() {
                to.clone_from(from);
            }
        }
        let o = &self.options;
        c.bgm_volume = o.bgm_volume;
        c.bgm_attenuated_volume = o.attenuated_bgm;
        c.se_volume = o.se_volume;
        c.bgs_volume = o.bgs_volume;
        c.voice_volume = o.voice_volume;
        c.bgv_volume = o.bgv_volume;
        c.master_volume = o.master_volume;
        self.store_settings(&mut c);
        // Read: every entry of the achievement database is written, in
        // file order, 1 for an unlocked one and 0 for a locked one.
        if let Some(ids) = self.achievement_ids() {
            c.unlock = Some(
                ids.iter()
                    .map(|id| UnlockEntry {
                        value: u32::from(self.achievements().contains(id)),
                        name: id.clone().into_bytes(),
                    })
                    .collect(),
            );
        }
        if let Some(chart) = &self.chart {
            let (count, rest) = chart.seen_table();
            c.flag_table = FlagTable { count, rest };
        }
        // The playlists go into the museum lists, one for one (Read: each
        // page button of the overlay is a list). A queue that was never
        // turned into scenes is left as it was read.
        let mem = &self.options.museum;
        if mem.playlist_ready {
            let lists = c.museum.len().max(MUSEUM_LISTS);
            c.museum = vec![Vec::new(); lists];
            for (list, keys) in c.museum.iter_mut().zip(&mem.playlist_keys) {
                *list = keys
                    .iter()
                    .map(|k| MuseumItem {
                        page: k[0],
                        index: k[1],
                        extra: k[2],
                    })
                    .collect();
            }
        }
        for (&id, &n) in &self.picks {
            if let Some(b) = usize::try_from(id)
                .ok()
                .and_then(|i| c.choice_flags.get_mut(i))
            {
                *b = n.min(255) as u8;
            }
        }
        c
    }

    /// The layout of a `common.dat`: the "unlock" block is there when the
    /// game's achievement database loads.
    pub fn common_layout_for(&self, data: &[u8]) -> Result<bsxx_format::save::CommonLayout> {
        let unlock = self.achievement_ids().is_some();
        bsxx_format::save::CommonLayout::guess_with_unlock(data, unlock)
            .map_err(|e| err(e.to_string()))
    }

    /// The common file in memory, made from the folder's `common.dat` or
    /// from defaults when there is none yet.
    fn ensure_common(&mut self) {
        self.seen_lists();
        if self.saves.common.is_some() {
            return;
        }
        let from_disk = self.options.save_dir.as_ref().and_then(|d| {
            let data = std::fs::read(d.join("common.dat")).ok()?;
            let layout = self.common_layout_for(&data).ok()?;
            let c = CommonSave::read(&data, &layout).ok()?;
            (c.hash == self.vm.script().save_hash()).then_some(c)
        });
        if let Some(c) = &from_disk {
            self.options.dress.apply_seen(&c.costume_seen, true);
            self.load_seen_flags(c, true);
        }
        // A file that cannot be read is about to be replaced: keep a copy of
        // the first one.
        if let (None, Some(d)) = (&from_disk, &self.options.save_dir) {
            let (old, copy) = (d.join("common.dat"), d.join("common.dat.bak"));
            if old.exists() && !copy.exists() {
                if let Err(e) = std::fs::copy(&old, &copy) {
                    self.report(format!("common.dat: no copy kept: {e}"));
                }
            }
        }
        let c = from_disk.unwrap_or_else(|| self.blank_common());
        self.saves.common = Some(c);
    }

    /// What a data screen asked for. Errors are reported as unsupported
    /// notes (the original shows a message box).
    pub(crate) fn slot_request(&mut self, r: SlotRequest) {
        let Some(dir) = self.options.save_dir.clone() else {
            self.report("save folder is not set: nothing saved or loaded");
            return;
        };
        match r {
            SlotRequest::Sort(m) => {
                self.ensure_common();
                if let Some(c) = &mut self.saves.common {
                    c.slot_sort = m;
                }
            }
            SlotRequest::Save { slot, thumbnail } => {
                if let Err(e) = self.write_slot(&dir, slot, thumbnail) {
                    self.report(format!("save slot {slot}: {e}"));
                }
            }
            SlotRequest::Load { slot } => {
                if let Err(e) = self.read_slot(&dir, slot) {
                    self.report(format!("load slot {slot}: {e}"));
                }
            }
        }
    }

    /// Writes `common.dat` (with the last slot as it was before this save,
    /// as the original does) and then the slot file.
    fn write_slot(&mut self, dir: &std::path::Path, slot: u32, thumbnail: Vec<u8>) -> Result<()> {
        self.write_slot_file(dir, &format!("no{slot:03}"), Some(slot), thumbnail)
    }

    /// Writes the slot file `file`; `last` is the slot number that becomes
    /// the last used one (the quick save has none).
    fn write_slot_file(
        &mut self,
        dir: &std::path::Path,
        file: &str,
        last: Option<u32>,
        thumbnail: Vec<u8>,
    ) -> Result<()> {
        std::fs::create_dir_all(dir).map_err(|e| err(e.to_string()))?;
        self.ensure_common();
        self.collect_lua();
        std::fs::write(dir.join("common.dat"), self.save_common().write())
            .map_err(|e| err(e.to_string()))?;
        let mut s = self.save_slot();
        s.thumbnail = thumbnail;
        let (date, time) = clock_text(self.options.save_time, self.options.utc_offset);
        s.info.date = date;
        s.info.time = time;
        // The text of the shown message: the name in brackets, a literal
        // `\n`, then the text (the layout the real files have).
        s.info.text = match &self.message {
            Some((Some(n), t)) => format!("【{n}】\\n{t}"),
            Some((None, t)) => t.clone(),
            None => String::new(),
        };
        std::fs::write(dir.join(file), s.write()).map_err(|e| err(e.to_string()))?;
        if let (Some(c), Some(slot)) = (&mut self.saves.common, last) {
            c.last_slot = slot;
        }
        Ok(())
    }

    /// The quick save: slot -1, the file `no-01` (Read), which the data
    /// screen does not list. Needs the save folder.
    pub(crate) fn quick_save(&mut self, thumbnail: Vec<u8>) -> Result<()> {
        let dir = self
            .options
            .save_dir
            .clone()
            .ok_or_else(|| err("save folder is not set"))?;
        self.write_slot_file(&dir, QUICK_FILE, None, thumbnail)
    }

    /// Loads the quick save.
    pub(crate) fn quick_load(&mut self) -> Result<()> {
        let dir = self
            .options
            .save_dir
            .clone()
            .ok_or_else(|| err("save folder is not set"))?;
        self.read_slot_file(&dir, QUICK_FILE, None)
    }

    /// Whether a quick save exists.
    pub(crate) fn has_quick_save(&self) -> bool {
        self.options
            .save_dir
            .as_ref()
            .is_some_and(|d| d.join(QUICK_FILE).is_file())
    }

    /// Loads a slot file; closes every screen on success.
    /// The layout of a slot file. With the gauge on, the 2014 layout with
    /// the extra window as window 3 and one pair of words per row is tried
    /// first (the file does not say how many rows there are).
    pub fn slot_layout_for(&self, data: &[u8]) -> Result<bsxx_format::save::SlotLayout> {
        use bsxx_format::save::{ExtraWindowKind, SlotLayout};
        let rows = self.gauge_row_count();
        if rows > 0 {
            let mut l = SlotLayout::new(SaveGeneration::G2014);
            l.windows = 4;
            l.extra_window = Some(3);
            l.extra_kind = ExtraWindowKind::Gauge { rows };
            if SlotSave::read(data, &l).is_ok_and(|s| s.layers.is_some()) {
                return Ok(l);
            }
        }
        SlotLayout::guess(data).map_err(|e| err(e.to_string()))
    }

    /// Loads the slot file `file` (such as `no003`) of the save folder, as
    /// the load screen does. For a host that starts a game from a save.
    pub fn load_slot_file(&mut self, file: &str) -> Result<()> {
        let dir = self
            .options
            .save_dir
            .clone()
            .ok_or_else(|| err("save folder is not set"))?;
        let last = file.strip_prefix("no").and_then(|n| n.parse().ok());
        self.read_slot_file(&dir, file, last)
    }

    fn read_slot(&mut self, dir: &std::path::Path, slot: u32) -> Result<()> {
        self.read_slot_file(dir, &format!("no{slot:03}"), Some(slot))
    }

    fn read_slot_file(
        &mut self,
        dir: &std::path::Path,
        file: &str,
        last: Option<u32>,
    ) -> Result<()> {
        let data = std::fs::read(dir.join(file)).map_err(|e| err(e.to_string()))?;
        let layout = self.slot_layout_for(&data)?;
        let save = SlotSave::read(&data, &layout).map_err(|e| err(e.to_string()))?;
        self.ensure_common();
        self.load_slot(&save)?;
        if let (Some(c), Some(slot)) = (&mut self.saves.common, last) {
            c.last_slot = slot;
        }
        if save.ui_mode != UI_MODE_STATE {
            self.close_screens();
        }
        Ok(())
    }

    /// Whether a slot's layers were put back as drawn (used by tests and
    /// the tool to describe a load).
    pub fn visible_layers(&self) -> usize {
        self.layers
            .slots
            .iter()
            .filter(|s| s.state == State::Visible && !s.is_free())
            .count()
    }
}

/// File name of the quick save.
const QUICK_FILE: &str = "no-01";

/// The first 2014 build (黒の教室) writes 12 single switch bytes after the
/// layer mask where the later builds have the effect word, the four mode
/// bytes and a word. In order: blink, parts animation, cut-in animation,
/// cut-in, auto mode, x countdown, hair, steam, the master switch of the
/// effects, cease skip, skip unread and the voice mode. A file is taken for
/// that layout when all 12 bytes are 0 or 1 (the last one 0 to 3). A word of
/// the later builds has its master bit (0x80 in the top byte) set unless
/// the player turned the effects off.
fn is_switch_tail(c: &CommonSave) -> bool {
    let b = switch_tail(c);
    c.generation == SaveGeneration::G2014 && b[..11].iter().all(|&v| v <= 1) && b[11] <= 3
}

/// The 12 bytes in file order.
fn switch_tail(c: &CommonSave) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[..4].copy_from_slice(&c.option_flags.to_le_bytes());
    b[4..8].copy_from_slice(&c.mode_bytes);
    b[8..].copy_from_slice(&c.bgm_selector.to_le_bytes());
    b
}

fn set_switch_tail(c: &mut CommonSave, b: [u8; 12]) {
    c.option_flags = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    c.mode_bytes = [b[4], b[5], b[6], b[7]];
    c.bgm_selector = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
}

/// Where the single switch bytes of the 2012 and the first 2014 build are.
/// Skip unread and the voice mode follow cease skip.
struct SwitchPlaces {
    fx: &'static [(usize, u32)],
    auto: usize,
    cease: usize,
}

/// The switch bytes of a file that has them, and their places.
fn switches(c: &CommonSave) -> Option<(Vec<u8>, SwitchPlaces)> {
    if c.generation == SaveGeneration::G2012 {
        let mut b = c.switches.clone();
        b.resize(10, 0);
        let (fx, auto, cease) = (&SWITCH_FX_2012[..], 4, 7);
        return Some((b, SwitchPlaces { fx, auto, cease }));
    }
    is_switch_tail(c).then(|| {
        let (fx, auto, cease) = (&SWITCH_FX[..], 4, 9);
        (switch_tail(c).to_vec(), SwitchPlaces { fx, auto, cease })
    })
}

fn set_switches(c: &mut CommonSave, b: &[u8]) {
    match <[u8; 12]>::try_from(b) {
        Ok(b) => set_switch_tail(c, b),
        Err(_) => c.switches = b.to_vec(),
    }
}

/// The text of a stream the scripts wrote: a length and that many bytes.
fn stream_text(b: &[u8]) -> Option<LuaText> {
    let (len, text) = b.split_first_chunk::<4>()?;
    let raw = text.get(..u32::from_le_bytes(*len) as usize)?.to_vec();
    Some(LuaText { raw })
}

/// The same as the scripts read it.
fn stream_bytes(t: &LuaText) -> Vec<u8> {
    [&(t.raw.len() as u32).to_le_bytes()[..], &t.raw].concat()
}

/// The effect bits of the switch bytes of 2012.
const SWITCH_FX_2012: [(usize, u32); 6] = {
    use crate::screens::config::*;
    [
        (0, FX_BLINK),
        (1, FX_PARTS_ANIME),
        (2, FX_CUTIN_ANIME),
        (3, FX_CUTIN),
        (5, FX_STEAM),
        (6, FX_ALL),
    ]
};

/// The effect bits of `Options::effects` that the switch bytes hold, by
/// index in `switch_tail`. The ahe and jerk bits have no byte.
const SWITCH_FX: [(usize, u32); 8] = {
    use crate::screens::config::*;
    [
        (0, FX_BLINK),
        (1, FX_PARTS_ANIME),
        (2, FX_CUTIN_ANIME),
        (3, FX_CUTIN),
        (5, FX_X_COUNTDOWN),
        (6, FX_UNDER_HAIR),
        (7, FX_STEAM),
        (8, FX_ALL),
    ]
};

/// Date and time of a save as the info record has them: `YYYY/MM/DD` and
/// `HH:MM:SS`. Read: the original writes local time (the C library's
/// local time of the 64-bit clock); so does the runtime, through the
/// system's time zone unless `Options::utc_offset` fixes it.
pub fn clock_text(unix: Option<i64>, offset: Option<i32>) -> (String, String) {
    let t = unix.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    });
    let t = t + i64::from(offset.unwrap_or_else(|| local_offset(t)));
    let (days, rem) = (t.div_euclid(86400), t.rem_euclid(86400));
    // Civil date from days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        format!("{y:04}/{m:02}/{d:02}"),
        format!("{:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60),
    )
}

/// Seconds east of UTC of the system's time zone at `t`.
fn local_offset(t: i64) -> i32 {
    use chrono::{Local, Offset, TimeZone};
    Local
        .timestamp_opt(t, 0)
        .single()
        .map_or(0, |d| d.offset().fix().local_minus_utc())
}

#[cfg(test)]
mod clock_tests {
    use super::clock_text;

    #[test]
    fn dates() {
        assert_eq!(clock_text(Some(0), Some(0)).0, "1970/01/01");
        assert_eq!(
            clock_text(Some(1_797_170_582), Some(0)),
            ("2026/12/13".into(), "14:03:02".into())
        );
        assert_eq!(clock_text(Some(951_782_399), Some(0)).0, "2000/02/28");
        assert_eq!(clock_text(Some(951_782_400), Some(0)).0, "2000/02/29");
        assert_eq!(
            clock_text(Some(0), Some(9 * 3600)),
            ("1970/01/01".into(), "09:00:00".into())
        );
        assert_eq!(clock_text(Some(0), Some(-3600)).0, "1969/12/31");
    }
}
