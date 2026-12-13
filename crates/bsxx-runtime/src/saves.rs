//! Loading and writing the original game's save files.
//!
//! The file layouts are in `bsxx_format::save` and `docs/saves.md`. This
//! module maps them onto the session: the VM state, the layer list, the
//! sound state, the `@` variables, the choice counters. What the runtime
//! has no state for (thumbnail, play time, read flags, most scalar fields)
//! is kept in [`SaveRest`] as loaded, so that loading a file and writing it
//! again gives the same bytes.

use crate::layers::{is_effect_kind, State};
use crate::session::{Result, Session};
use bsxx_audio::SoundState;
use bsxx_format::save::{
    choice_bytes, choice_words, ColourAdjust, CommonSave, FlagTable, LayerState, LuaText,
    ObjectBase, ObjectExtra, ObjectPayload, SaveGeneration, SlotInfo, SlotObject, SlotSave,
    VmState, WindowState, SLOT_INFO_LEN,
};
use bsxx_format::script::CONSTANT_TABLE;
use bsxx_vm::{Choice, Error};

/// Colour adjustment of the object manager as seen in the real files: on,
/// no script colour, and the background colour of `bg01001ab` (multiply).
const MANAGER_COLOUR: ColourAdjust = ColourAdjust {
    enabled: 1,
    script: (0, 0),
    background: (0x2a, 0x267e_8080),
};

/// Layer kinds of the object manager (see `SlotObject::kind`).
const KIND_BACKGROUND: u32 = 1;
const KIND_RESERVED: u32 = 2;
const KIND_BUSTUP: u32 = 3;

/// Saved data the session has no state of its own for.
#[derive(Default)]
pub(crate) struct SaveRest {
    /// The slot file last loaded; written back with the live parts replaced.
    slot: Option<SlotSave>,
    /// The common file last loaded, or the one made by `save_common`.
    common: Option<CommonSave>,
    /// Layer objects of the loaded slot with the id of the slot they made.
    objects: Vec<(u64, SlotObject)>,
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
/// Guess: the 50 slots are a circular buffer, `ring_start` is the oldest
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
                    // Guess: the second value of the sound side is the
                    // character prefix, the two units packed.
                    let extra = k[0] as i32 | (k[1] as i32) << 16;
                    Some((self.constant_name(*i)?, extra))
                })
                .collect(),
        }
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

        let state = self.sound_state_of(save);
        if let Some(snd) = self.sound_mut() {
            snd.restore(&state);
        }

        self.clear_scene();
        self.saves.objects.clear();
        if let Some(l) = &save.layers {
            for o in &l.objects {
                self.place_object(o);
            }
        }
        // Show the rebuilt layers at once, as a commit with id 0 does.
        self.commit(0, 0, None);
        self.saves.slot = Some(save.clone());
        Ok(())
    }

    fn place_object(&mut self, o: &SlotObject) {
        match o.kind {
            KIND_BACKGROUND => self.load_layer(1, &o.name, 0, 0),
            KIND_BUSTUP => self.load_layer(3, &o.name, 0, 0),
            KIND_RESERVED => self.load_layer(2, &o.name, 0, 0),
            k => {
                self.report(format!("save object kind {k}: handled like kind 2"));
                self.load_layer(2, &o.name, 0, 0);
            }
        }
        // Guess: every load path above leaves the new layer at the tail.
        let Some(pos) = self.layers.slots.len().checked_sub(1) else {
            return;
        };
        let base = &o.payload.base;
        let slot = &mut self.layers.slots[pos];
        if o.kind == KIND_BUSTUP {
            // The picture position; x2 and y2 are its drawing copy.
            slot.x = base.x;
            slot.y = base.y;
        }
        let id = slot.id;
        self.saves.objects.push((id, o.clone()));
    }

    /// The layer list as save objects, in list order. Objects that came
    /// from a loaded save keep their raw fields.
    fn objects_for_save(&self) -> Vec<SlotObject> {
        let mut out = Vec::new();
        for s in &self.layers.slots {
            if s.is_free() || is_effect_kind(s.kind) {
                continue;
            }
            let kind = match s.kind {
                1 | 0x81 => KIND_BACKGROUND,
                3 => KIND_BUSTUP,
                _ => KIND_RESERVED,
            };
            let kept = self
                .saves
                .objects
                .iter()
                .find(|(id, o)| *id == s.id && o.kind == kind && o.name == s.name);
            if let Some((_, o)) = kept {
                let mut o = o.clone();
                if kind == KIND_BUSTUP {
                    let b = &mut o.payload.base;
                    if (b.x, b.y) != (s.x, s.y) {
                        b.x = s.x;
                        b.y = s.y;
                        b.x2 = s.x;
                        b.y2 = s.y;
                    }
                }
                out.push(o);
                continue;
            }
            let (w, h) = s
                .picture
                .as_ref()
                .and_then(|p| p.first())
                .map_or((0, 0), |p| (p.width, p.height));
            let (x, y) = if kind == KIND_BUSTUP {
                (s.x, s.y)
            } else {
                (0, 0)
            };
            out.push(SlotObject {
                kind,
                visibility: if kind == KIND_RESERVED { 0xFF } else { 0 },
                param1: 0,
                param2: 0,
                name: s.name.clone(),
                name_units: s.name.encode_utf16().collect(),
                payload: ObjectPayload {
                    base: ObjectBase {
                        x,
                        y,
                        x2: x,
                        y2: y,
                        delta_x: 0,
                        delta_y: 0,
                        src_left: 0,
                        src_top: 0,
                        cell_width: w,
                        cell_height: h,
                        frame: 0,
                        frame_count: 1,
                        blend: if kind == KIND_BACKGROUND { 0 } else { 2 },
                        alpha: 0xFF,
                        alpha_padding: [0; 3],
                        scale: 1.0,
                        rotation: [0.0; 3],
                        unknown_94: 0,
                        unknown_98: 0,
                    },
                    extra: (kind == KIND_RESERVED).then(|| ObjectExtra::Anim {
                        script: String::new(),
                        script_units: Vec::new(),
                        running: 0,
                        elapsed_ms: 0,
                        passes_left: 0,
                        last_frame: 0,
                        stop_frame: 0,
                        stop_state: 0,
                        pass_elapsed_ms: 0,
                    }),
                },
            });
        }
        out
    }

    fn blank_slot(&self) -> SlotSave {
        let g = SaveGeneration::G2022;
        let mut raw = vec![0u8; SLOT_INFO_LEN];
        raw[0x48..0x4C].copy_from_slice(&u32::MAX.to_le_bytes());
        SlotSave {
            generation: g,
            hash: self.vm.script().save_hash(),
            thumbnail: Vec::new(),
            info: SlotInfo {
                date: String::new(),
                time: String::new(),
                register0: 0,
                register1: 0,
                flags: u32::MAX,
                unknown_4c: 0,
                text: String::new(),
                raw,
            },
            play_time: Some([0; 9]),
            ui_mode: 0,
            unknown_text: Vec::new(),
            unknown_byte: 1,
            counters: [0; 3],
            cg_groups: Vec::new(),
            tree: None,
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
                label: Some(-1),
                pending: (0, 0),
            },
            lua: Some(LuaText::from_text("{}")),
            unknown_6d04: 0,
            bgm_index: -1,
            looping_se: Vec::new(),
            looping_voices: Vec::new(),
            pan_map: Vec::new(),
            layers: Some(LayerState {
                colour: MANAGER_COLOUR,
                objects: Vec::new(),
                windows: vec![
                    WindowState {
                        state: 0,
                        extra: None
                    };
                    3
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
        let old = s.vm.clone();
        let v = &mut s.vm;
        v.pc = self.vm.pc as u32;
        v.sp = self.vm.sp as u32;
        v.stack.clone_from(&self.vm.stack);
        v.registers.clone_from(&self.vm.registers);
        v.variables.clone_from(&self.vm.variables);
        // The ring, choices and pending byte keep their stored form while
        // they still mean the same thing.
        let live_ring: Vec<usize> = self.vm.message_ring.iter().copied().collect();
        if ring_from_save(&old) != live_ring {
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
            .map(|(i, c)| match old.choices.get(i) {
                Some(r) if choice_from_raw(r) == *c => *r,
                _ => choice_to_raw(c),
            })
            .collect();
        v.select_operand = self.vm.select_operand;
        if v.label.is_some() {
            v.label = Some(self.vm.label);
        }
        if (old.pending.1 != 0) != self.vm.pending.1 || old.pending.0 != self.vm.pending.0 {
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

        s.info.register0 = self.vm.registers.first().map_or(0, |&v| v as u32);
        s.info.register1 = self.vm.registers.get(1).map_or(0, |&v| v as u32);
        if let Some((_, text)) = &self.message {
            if self.saves.slot.is_none() {
                s.info.text = text.clone();
            }
        }
        let objects = self.objects_for_save();
        if let Some(l) = &mut s.layers {
            l.objects = objects;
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
        self.picks = common
            .choice_flags
            .iter()
            .enumerate()
            .filter(|(_, &b)| b != 0)
            .map(|(i, &b)| (i as i32, b as u32))
            .collect();
        self.saves.common = Some(common.clone());
        Ok(())
    }

    fn blank_common(&self) -> CommonSave {
        let sc = self.vm.script();
        let size = |at| sc.header_field(at).unwrap_or(0) as usize;
        CommonSave {
            generation: SaveGeneration::G2022,
            hash: sc.save_hash(),
            last_slot: 0,
            slot_sort: 0,
            unknown_flag_834: 0,
            unknown_838: 0,
            unknown_83c: 0,
            liquid: 0,
            unknown_844: 0.5,
            unknown_848: 0.5,
            message_bg_color: 0xFF00_0000,
            unknown_850: 0xFFFF_FFFF,
            option_flags: 0,
            unknown_858: [0; 4],
            unknown_85c: 0,
            option_types: vec![0; 2],
            cg_groups: Vec::new(),
            tree: None,
            unlock: None,
            choice_flags: vec![0; size(0x18)],
            read_flags: vec![0; size(0x34)],
            globals: Vec::new(),
            cg_seen: Vec::new(),
            scene_seen: Vec::new(),
            lua: Some(LuaText::from_text("{}")),
            movie_volume: 1.0,
            bgm_volume: 1.0,
            bgm_attenuated_volume: 1.0,
            se_volume: 1.0,
            bgs_volume: 1.0,
            voice_volume: 1.0,
            bgv_volume: 1.0,
            unknown_voice_68: -1,
            voice_map: (1..=5)
                .map(|n| {
                    let k = format!("{n:02}");
                    let u: Vec<u16> = k.encode_utf16().collect();
                    ([u[0], u[1]], 1.0, 1.0)
                })
                .collect(),
            unknown_voice_70: [1.0, 1.0],
            window_flags: vec![0; 3],
            museum: vec![Vec::new(); 10],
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
