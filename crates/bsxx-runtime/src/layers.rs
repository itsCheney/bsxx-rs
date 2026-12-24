//! The layer list.
//!
//! Layers are numbered by position in the list: from the head for zero and
//! up, from the tail for negative numbers (-1 is the last slot). Drawing
//! goes from the head, so the head is the bottom.

use crate::picture::Picture;
use std::rc::Rc;

/// What a slot's kind number means for drawing: effect slots take a place in
/// the list but are not drawn.
pub fn is_effect_kind(kind: u32) -> bool {
    (0xE0..=0xE4).contains(&kind)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Visible,
    Hidden,
    /// The picture could not be loaded.
    Failed,
}

#[derive(Debug, Clone)]
pub struct Slot {
    /// Stays with the slot while it moves in the list; tasks refer to it.
    pub id: u64,
    /// 0 is a free slot.
    pub kind: u32,
    pub name: String,
    pub state: State,
    pub x: i32,
    pub y: i32,
    pub alpha: u8,
    pub frame: u32,
    /// Size factor from a keyframe script; 1.0 is normal.
    pub scale: f64,
    /// Turn about the x, y and z axes in degrees, from a keyframe script.
    pub rotation: [f32; 3],
    /// Extra draw offset, kept apart from the position.
    pub delta: (i32, i32),
    /// Vertical shift of a tall character picture by the free-sight view
    /// (see `Session::apply_tall_view`); 0 for every other slot.
    pub view_y: i32,
    /// Only this part of a picture with several parts is drawn (set by the
    /// `layer` track of a keyframe script).
    pub part: Option<u32>,
    /// Eye blink of a character picture.
    pub blink: Option<crate::bustup::Blink>,
    pub picture: Option<Rc<Picture>>,
    /// The pictures the effect switches add to it.
    pub variants: Option<Rc<crate::variants::Variants>>,
    /// Arguments of a screen-effect slot.
    pub effect: Option<(i32, i32, i32)>,
}

impl Slot {
    fn free(id: u64) -> Slot {
        Slot {
            id,
            kind: 0,
            name: String::new(),
            state: State::Hidden,
            x: 0,
            y: 0,
            alpha: 255,
            frame: 0,
            scale: 1.0,
            rotation: [0.0; 3],
            delta: (0, 0),
            view_y: 0,
            part: None,
            blink: None,
            picture: None,
            variants: None,
            effect: None,
        }
    }

    pub fn is_free(&self) -> bool {
        self.kind == 0
    }

    /// Drawn by the compositor.
    pub fn is_drawn(&self) -> bool {
        self.state == State::Visible && !self.is_free() && !is_effect_kind(self.kind)
    }
}

#[derive(Debug, Default)]
pub struct Layers {
    pub slots: Vec<Slot>,
    next_id: u64,
}

impl Layers {
    pub fn new() -> Layers {
        Layers::default()
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Position in the list of layer number `n`, if there is such a slot.
    pub fn index(&self, n: i32) -> Option<usize> {
        let len = self.slots.len() as i64;
        let i = if n >= 0 {
            n as i64
        } else {
            // Read: free slots count in the numbering.
            len + n as i64
        };
        (0..len).contains(&i).then_some(i as usize)
    }

    /// Position of the slot with this id.
    pub fn position(&self, id: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.id == id && !s.is_free())
    }

    pub fn by_id(&mut self, id: u64) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id && !s.is_free())
    }

    /// Position of the first slot that has this exact name.
    pub fn find_name(&self, name: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| !s.is_free() && s.name == name)
    }

    /// A new visible slot: the first free one in list order, else at the
    /// tail. Returns its position.
    pub fn alloc(&mut self, kind: u32, name: &str) -> usize {
        let id = self.fresh_id();
        let pos = match self.slots.iter().position(Slot::is_free) {
            Some(p) => p,
            None => {
                self.slots.push(Slot::free(id));
                self.slots.len() - 1
            }
        };
        self.fill(pos, id, kind, name);
        pos
    }

    /// A new slot at the tail, never reusing a free one.
    pub fn push(&mut self, kind: u32, name: &str) -> usize {
        let id = self.fresh_id();
        self.slots.push(Slot::free(id));
        let pos = self.slots.len() - 1;
        self.fill(pos, id, kind, name);
        pos
    }

    /// Makes the slot at `pos` a new, empty, visible slot with a new id.
    pub fn reset(&mut self, pos: usize, kind: u32, name: &str) {
        let id = self.fresh_id();
        self.fill(pos, id, kind, name);
    }

    fn fill(&mut self, pos: usize, id: u64, kind: u32, name: &str) {
        let mut s = Slot::free(id);
        s.kind = kind;
        s.name = name.to_string();
        s.state = State::Visible;
        self.slots[pos] = s;
    }

    /// Frees a slot; it keeps its place in the list and its number.
    pub fn free(&mut self, pos: usize) {
        let id = self.fresh_id();
        self.slots[pos] = Slot::free(id);
    }

    /// Moves a slot to the tail; returns its new position.
    pub fn move_to_tail(&mut self, pos: usize) -> usize {
        let s = self.slots.remove(pos);
        self.slots.push(s);
        self.slots.len() - 1
    }

    pub fn swap(&mut self, a: usize, b: usize) {
        self.slots.swap(a, b);
    }

    pub fn clear(&mut self) {
        self.slots.clear();
    }
}
