//! Touch gestures turned into the mouse and keys the games expect.
//!
//! - A tap is a left click where the finger was.
//! - A sideways drag holds the left button (sliders).
//! - An up or down swipe turns the wheel: down opens the backlog and
//!   scrolls up, as the wheel does.
//! - A long press, or a tap with two fingers, is a right click (hides the
//!   window, goes back).
//! - Two fingers held down skip, as Ctrl does, until they are lifted.

use std::time::{Duration, Instant};

/// How long a finger rests before it counts as a long press.
const LONG_PRESS: Duration = Duration::from_millis(550);
/// How long two fingers rest before skip starts.
const TWO_HOLD: Duration = Duration::from_millis(400);
/// Movement (logical pixels) that makes a touch a drag or swipe.
const SLOP: f64 = 14.0;
/// Swipe distance (logical pixels) for one wheel step.
const WHEEL_STEP: f64 = 56.0;

/// What a gesture does, in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Move(f64, f64),
    LeftDown,
    LeftUp,
    /// A right click (press and release).
    Right,
    /// Wheel steps, positive up (towards the backlog).
    Wheel(i32),
    /// A swipe moved this far down (window pixels), for smooth lists.
    Scroll(f64),
    /// Skip on or off.
    Skip(bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Start,
    Move,
    End,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Idle,
    /// One finger down, not moved yet.
    Pending,
    Drag,
    Swipe {
        last_y: f64,
        wheel_y: f64,
    },
    /// Two fingers down, not long enough to skip yet.
    Two,
    Skipping,
    /// The gesture is over; wait for every finger to lift.
    Done,
}

pub struct Touch {
    /// Window pixels per logical pixel.
    pub scale: f64,
    fingers: Vec<(u64, (f64, f64))>,
    mode: Mode,
    start: (f64, f64),
    since: Instant,
}

impl Touch {
    pub fn new(scale: f64) -> Touch {
        Touch {
            scale,
            fingers: Vec::new(),
            mode: Mode::Idle,
            start: (0.0, 0.0),
            since: Instant::now(),
        }
    }

    fn pos(&self) -> (f64, f64) {
        self.fingers.first().map_or(self.start, |f| f.1)
    }

    /// No finger is down.
    pub fn idle(&self) -> bool {
        self.fingers.is_empty()
    }

    /// One touch event; returns what it does.
    pub fn event(&mut self, id: u64, phase: Phase, p: (f64, f64), now: Instant) -> Vec<Act> {
        let mut out = Vec::new();
        match phase {
            Phase::Start => {
                self.fingers.retain(|f| f.0 != id);
                self.fingers.push((id, p));
                match (self.fingers.len(), self.mode) {
                    (1, Mode::Idle) => {
                        self.mode = Mode::Pending;
                        self.start = p;
                        self.since = now;
                    }
                    (2, Mode::Pending) => {
                        self.mode = Mode::Two;
                        self.since = now;
                    }
                    _ => {}
                }
            }
            Phase::Move => {
                if let Some(f) = self.fingers.iter_mut().find(|f| f.0 == id) {
                    f.1 = p;
                }
                if self.fingers.first().map(|f| f.0) != Some(id) {
                    return out;
                }
                let (dx, dy) = (p.0 - self.start.0, p.1 - self.start.1);
                match self.mode {
                    Mode::Pending if dx.hypot(dy) > SLOP * self.scale => {
                        if dx.abs() >= dy.abs() {
                            self.mode = Mode::Drag;
                            out.extend([
                                Act::Move(self.start.0, self.start.1),
                                Act::LeftDown,
                                Act::Move(p.0, p.1),
                            ]);
                        } else {
                            self.mode = Mode::Swipe {
                                last_y: self.start.1,
                                wheel_y: self.start.1,
                            };
                            self.swipe(p.1, &mut out);
                        }
                    }
                    Mode::Drag => out.push(Act::Move(p.0, p.1)),
                    Mode::Swipe { .. } => self.swipe(p.1, &mut out),
                    _ => {}
                }
            }
            Phase::End | Phase::Cancel => {
                let first = self.fingers.first().map(|f| f.0) == Some(id);
                let at = self.fingers.iter().find(|f| f.0 == id).map_or(p, |f| f.1);
                self.fingers.retain(|f| f.0 != id);
                match self.mode {
                    Mode::Pending if phase == Phase::End => {
                        out.extend([Act::Move(at.0, at.1), Act::LeftDown, Act::LeftUp]);
                        self.mode = Mode::Done;
                    }
                    Mode::Drag if first => {
                        out.extend([Act::Move(at.0, at.1), Act::LeftUp]);
                        self.mode = Mode::Done;
                    }
                    Mode::Two => {
                        if phase == Phase::End {
                            out.extend([Act::Move(self.start.0, self.start.1), Act::Right]);
                        }
                        self.mode = Mode::Done;
                    }
                    Mode::Skipping => {
                        out.push(Act::Skip(false));
                        self.mode = Mode::Done;
                    }
                    _ => {}
                }
                if self.fingers.is_empty() {
                    if self.mode == Mode::Drag {
                        out.push(Act::LeftUp);
                    }
                    self.mode = Mode::Idle;
                }
            }
        }
        out
    }

    fn swipe(&mut self, y: f64, out: &mut Vec<Act>) {
        let Mode::Swipe { last_y, wheel_y } = &mut self.mode else {
            return;
        };
        out.push(Act::Scroll(y - *last_y));
        *last_y = y;
        let step = WHEEL_STEP * self.scale;
        while y - *wheel_y >= step {
            out.push(Act::Wheel(1));
            *wheel_y += step;
        }
        while *wheel_y - y >= step {
            out.push(Act::Wheel(-1));
            *wheel_y -= step;
        }
    }

    /// Timed gestures (long press, two-finger hold) that are due at `now`.
    pub fn tick(&mut self, now: Instant) -> Vec<Act> {
        match self.mode {
            Mode::Pending if now >= self.since + LONG_PRESS => {
                self.mode = Mode::Done;
                let p = self.pos();
                vec![Act::Move(p.0, p.1), Act::Right]
            }
            Mode::Two if now >= self.since + TWO_HOLD => {
                self.mode = Mode::Skipping;
                vec![Act::Skip(true)]
            }
            _ => Vec::new(),
        }
    }

    /// When `tick` next has something to do.
    pub fn deadline(&self) -> Option<Instant> {
        match self.mode {
            Mode::Pending => Some(self.since + LONG_PRESS),
            Mode::Two => Some(self.since + TWO_HOLD),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t: Instant, n: u64) -> Instant {
        t + Duration::from_millis(n)
    }

    #[test]
    fn a_tap_is_a_click_where_the_finger_lifted() {
        let t = Instant::now();
        let mut g = Touch::new(1.0);
        assert!(g.event(1, Phase::Start, (10.0, 20.0), t).is_empty());
        assert!(g.event(1, Phase::Move, (12.0, 21.0), ms(t, 50)).is_empty());
        assert_eq!(
            g.event(1, Phase::End, (12.0, 21.0), ms(t, 90)),
            vec![Act::Move(12.0, 21.0), Act::LeftDown, Act::LeftUp]
        );
        assert!(g.tick(ms(t, 2000)).is_empty());
    }

    #[test]
    fn a_long_press_is_a_right_click_once() {
        let t = Instant::now();
        let mut g = Touch::new(2.0);
        g.event(1, Phase::Start, (5.0, 5.0), t);
        assert!(g.tick(ms(t, 100)).is_empty());
        assert_eq!(g.deadline(), Some(t + LONG_PRESS));
        assert_eq!(g.tick(ms(t, 600)), vec![Act::Move(5.0, 5.0), Act::Right]);
        assert!(g.event(1, Phase::End, (5.0, 5.0), ms(t, 900)).is_empty());
    }

    #[test]
    fn sideways_drags_hold_the_button_and_swipes_turn_the_wheel() {
        let t = Instant::now();
        let mut g = Touch::new(1.0);
        g.event(1, Phase::Start, (0.0, 0.0), t);
        assert_eq!(
            g.event(1, Phase::Move, (30.0, 2.0), ms(t, 10)),
            vec![Act::Move(0.0, 0.0), Act::LeftDown, Act::Move(30.0, 2.0)]
        );
        assert_eq!(
            g.event(1, Phase::End, (40.0, 2.0), ms(t, 20)),
            vec![Act::Move(30.0, 2.0), Act::LeftUp]
        );

        g.event(1, Phase::Start, (0.0, 0.0), ms(t, 100));
        let a = g.event(1, Phase::Move, (0.0, 120.0), ms(t, 110));
        assert_eq!(a, vec![Act::Scroll(120.0), Act::Wheel(1), Act::Wheel(1)]);
        let a = g.event(1, Phase::Move, (0.0, 50.0), ms(t, 120));
        assert_eq!(a, vec![Act::Scroll(-70.0), Act::Wheel(-1)]);
        assert!(g.event(1, Phase::End, (0.0, 50.0), ms(t, 130)).is_empty());
    }

    #[test]
    fn two_fingers_right_click_or_skip() {
        let t = Instant::now();
        let mut g = Touch::new(1.0);
        g.event(1, Phase::Start, (0.0, 0.0), t);
        g.event(2, Phase::Start, (50.0, 0.0), ms(t, 30));
        assert_eq!(
            g.event(2, Phase::End, (50.0, 0.0), ms(t, 120)),
            vec![Act::Move(0.0, 0.0), Act::Right]
        );
        assert!(g.event(1, Phase::End, (0.0, 0.0), ms(t, 130)).is_empty());

        g.event(1, Phase::Start, (0.0, 0.0), ms(t, 1000));
        g.event(2, Phase::Start, (50.0, 0.0), ms(t, 1010));
        assert_eq!(g.tick(ms(t, 1500)), vec![Act::Skip(true)]);
        assert_eq!(
            g.event(1, Phase::End, (0.0, 0.0), ms(t, 3000)),
            vec![Act::Skip(false)]
        );
        assert!(g.event(2, Phase::End, (50.0, 0.0), ms(t, 3010)).is_empty());
    }
}
