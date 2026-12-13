//! Timed layer actions.

use crate::layers::Layers;

/// What a task does while it runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    /// Linear move from `from` to `to`.
    Linear { from: (i32, i32), to: (i32, i32) },
    /// A curve that is not read yet. Guess: the slot keeps its place until
    /// the task ends, then moves to `end` if there is one.
    EndOnly { end: Option<(i32, i32)> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Task {
    pub slot: u64,
    /// The action type of the script.
    pub kind: i32,
    pub start_ms: u64,
    pub dur_ms: f64,
    pub motion: Motion,
    pub count: i32,
}

#[derive(Debug, Default)]
pub struct Tasks {
    pub list: Vec<Task>,
}

fn lerp(from: i32, to: i32, t: f64) -> i32 {
    // Rounded toward zero. Guess: the original's rounding was not read.
    from + ((to - from) as f64 * t) as i32
}

impl Task {
    fn position_at(&self, now: u64) -> Option<(i32, i32)> {
        let elapsed = now.saturating_sub(self.start_ms) as f64;
        match self.motion {
            Motion::Linear { from, to } => {
                let t = if self.dur_ms <= 0.0 {
                    1.0
                } else {
                    (elapsed / self.dur_ms).clamp(0.0, 1.0)
                };
                Some((lerp(from.0, to.0, t), lerp(from.1, to.1, t)))
            }
            Motion::EndOnly { .. } => None,
        }
    }

    fn end_position(&self) -> Option<(i32, i32)> {
        match self.motion {
            Motion::Linear { to, .. } => Some(to),
            Motion::EndOnly { end } => end,
        }
    }

    fn ended(&self, now: u64) -> bool {
        now.saturating_sub(self.start_ms) as f64 >= self.dur_ms
    }
}

impl Tasks {
    pub fn add(&mut self, task: Task) {
        self.list.push(task);
    }

    pub fn running(&self) -> bool {
        !self.list.is_empty()
    }

    /// Applies positions at time `now`; ended tasks apply their end state
    /// and go. Tasks of slots that are gone are dropped.
    pub fn step(&mut self, layers: &mut Layers, now: u64) {
        self.list.retain(|t| {
            let Some(slot) = layers.by_id(t.slot) else {
                return false;
            };
            if t.ended(now) {
                if let Some((x, y)) = t.end_position() {
                    slot.x = x;
                    slot.y = y;
                }
                false
            } else {
                if let Some((x, y)) = t.position_at(now) {
                    slot.x = x;
                    slot.y = y;
                }
                true
            }
        });
    }

    /// Runs a slot's tasks to their end state.
    pub fn finish_slot(&mut self, layers: &mut Layers, id: u64) {
        self.list.retain(|t| {
            if t.slot != id {
                return true;
            }
            if let (Some(slot), Some((x, y))) = (layers.by_id(id), t.end_position()) {
                slot.x = x;
                slot.y = y;
            }
            false
        });
    }

    /// Runs every task to its end state and clears the list.
    pub fn finish_all(&mut self, layers: &mut Layers) {
        for t in std::mem::take(&mut self.list) {
            if let (Some(slot), Some((x, y))) = (layers.by_id(t.slot), t.end_position()) {
                slot.x = x;
                slot.y = y;
            }
        }
    }
}
