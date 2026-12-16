//! The gauge rows of the extra window and what `system "desire"` does to
//! them (Read in `cs.exe`, see docs/runtime.md).
//!
//! Each row has an icon, a bar picture and a number (the unit picture with
//! two digits over it). A row keeps a start and a target value; a start of
//! -1 means the row was never set and it is not drawn. `desire` copies the
//! variables into the targets and either runs the animation from start to
//! target over `play time` ms (window shown, skip off) or sets the start to
//! the target at once. Values are drawn as `value / max value`.

use super::cfg::{GaugeCfg, StripAt};
use super::{blit_part, crop, Windows};
use crate::compose::Canvas;

/// One variable of the gauge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The value the row shows when no animation runs; -1 before the first
    /// `desire` with a value.
    pub start: i32,
    /// The value the last `desire` read from the variable.
    pub target: i32,
}

/// The gauge state: rows and the running animation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gauge {
    pub rows: Vec<Row>,
    /// The clock value at which the animation started.
    run_from: Option<u64>,
}

/// What `system "desire"` asks the session to do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GaugeStart {
    /// The sound effect to play (empty names are dropped).
    pub sound: Option<String>,
    /// The script waits until this clock value.
    pub wait_until: Option<u64>,
}

impl Gauge {
    pub fn new(rows: usize) -> Gauge {
        Gauge {
            rows: vec![
                Row {
                    start: -1,
                    target: 0
                };
                rows
            ],
            run_from: None,
        }
    }

    fn running(&self, play_ms: u64, now_ms: u64) -> bool {
        self.run_from
            .is_some_and(|t| now_ms < t.saturating_add(play_ms))
    }
}

/// The share of a row that is filled, as the original works it out (in
/// double precision).
///
/// `start` and `target` are the row's values; while an animation runs
/// `elapsed_ms` is the time since it started (None otherwise).
pub fn row_ratio(start: i32, target: i32, max: i32, play_ms: u64, elapsed_ms: Option<u64>) -> f64 {
    match elapsed_ms {
        Some(e) => {
            // The share of the time that has passed, cut to 1.
            let t = if play_ms == 0 {
                1.0
            } else {
                (e as u32 as f64 / play_ms as u32 as f64).min(1.0)
            };
            let d = target.wrapping_sub(start) as f64;
            (d * t + start as f64) / max as f64
        }
        None => start as f64 / max as f64,
    }
}

/// A double cut toward zero to a 32-bit integer; a value that does not fit
/// (or is not a number) gives the integer indefinite value, `i32::MIN`.
fn to_int(x: f64) -> i32 {
    let x = x.trunc();
    if (-2147483648.0..2147483648.0).contains(&x) {
        x as i32
    } else {
        i32::MIN
    }
}

/// The width of the bar that is drawn: the picture width times the share,
/// cut toward zero.
pub fn bar_width(picture_w: i32, ratio: f64) -> i32 {
    to_int(picture_w as f64 * ratio)
}

/// The number shown for a share below 1: `ratio * 100` cut down. None when
/// it does not fit an integer.
pub fn percent(ratio: f64) -> Option<i32> {
    let n = to_int((ratio * 100.0).floor());
    (n != i32::MIN).then_some(n)
}

/// What a row draws: the frame of the unit picture (1 once the share
/// reaches 1) and the digit frames of the tens and ones when it is below 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberPlan {
    pub unit_frame: i32,
    pub tens: Option<i32>,
    pub ones: Option<i32>,
}

pub fn number_plan(ratio: f64) -> NumberPlan {
    // The comparison is "not below 1"; a share that is not a number counts
    // as below.
    if ratio >= 1.0 {
        return NumberPlan {
            unit_frame: 1,
            tens: None,
            ones: None,
        };
    }
    let n = percent(ratio).filter(|n| *n >= 0);
    NumberPlan {
        unit_frame: 0,
        tens: n.filter(|n| *n >= 10).map(|n| n / 10),
        ones: n.map(|n| n % 10),
    }
}

impl Windows {
    fn gauge_cfg(&self) -> &GaugeCfg {
        &self.cfg.gauge
    }

    /// Whether the extra window exists with its rows: its base picture
    /// loaded and the gauge keys name variables.
    fn gauge_on(&self) -> bool {
        self.gauge.is_some() && self.pic(&self.cfg.extra.base).is_some()
    }

    /// The variable names of the gauge rows, in row order (empty when the
    /// window has no gauge).
    pub fn gauge_vars(&self) -> &[String] {
        if self.gauge_on() {
            &self.gauge_cfg().vars
        } else {
            &[]
        }
    }

    /// The start and target of every row, for a slot file.
    pub fn gauge_values(&self) -> Vec<(i32, i32)> {
        self.gauge
            .as_ref()
            .map(|g| g.rows.iter().map(|r| (r.start, r.target)).collect())
            .unwrap_or_default()
    }

    /// Sets the start and target of the rows from a slot file; no
    /// animation runs afterwards. Extra pairs are dropped, missing ones
    /// leave the row as it is.
    pub fn set_gauge_values(&mut self, values: &[(i32, i32)]) {
        if let Some(g) = &mut self.gauge {
            for (r, v) in g.rows.iter_mut().zip(values) {
                (r.start, r.target) = *v;
            }
            g.run_from = None;
        }
    }

    fn play_ms(&self) -> u64 {
        self.gauge_cfg().play_ms.max(0) as u64
    }

    /// `system "desire"`: the rows take the variables' values as targets.
    /// With the window shown and skip off the rows that were never set start
    /// from 0 and the animation starts; otherwise every row jumps to its
    /// target. `targets` has one value per row.
    pub fn gauge_command(
        &mut self,
        targets: &[i32],
        now_ms: u64,
        shown: bool,
        skip: bool,
    ) -> GaugeStart {
        let mut out = GaugeStart::default();
        if !self.gauge_on() {
            return out;
        }
        let play = self.play_ms();
        let sound = self.gauge_cfg().sound.clone();
        let Some(g) = &mut self.gauge else {
            return out;
        };
        for (r, t) in g.rows.iter_mut().zip(targets) {
            r.target = *t;
        }
        if shown && !skip && play > 0 {
            for r in &mut g.rows {
                if r.start == -1 && r.target >= 0 {
                    r.start = 0;
                }
            }
            g.run_from = Some(now_ms);
            out.wait_until = Some(now_ms.saturating_add(play));
            out.sound = Some(sound).filter(|s| !s.is_empty());
        } else {
            self.gauge_finish();
        }
        out
    }

    /// Every row takes its target and the animation stops.
    pub fn gauge_finish(&mut self) {
        if let Some(g) = &mut self.gauge {
            for r in &mut g.rows {
                r.start = r.target;
            }
            g.run_from = None;
        }
    }

    /// Ends the animation once its time is up (the rows then hold the
    /// targets).
    pub fn gauge_step(&mut self, now_ms: u64) {
        let play = self.play_ms();
        if let Some(g) = &self.gauge {
            if g.run_from.is_some() && !g.running(play, now_ms) {
                self.gauge_finish();
            }
        }
    }

    /// The share of row `i` now, or None when the row is not drawn.
    fn row_share(&self, i: usize, now_ms: u64) -> Option<f64> {
        let g = self.gauge.as_ref()?;
        let r = g.rows.get(i)?;
        if r.start < 0 {
            return None;
        }
        let play = self.play_ms();
        let max = self.gauge_cfg().max;
        let share = match g.run_from {
            Some(t0) if g.running(play, now_ms) => {
                row_ratio(r.start, r.target, max, play, Some(now_ms - t0))
            }
            // The time is up but the rows were not finished yet: the last
            // frame of the animation shows the targets.
            Some(_) => row_ratio(r.target, r.target, max, play, None),
            None => row_ratio(r.start, r.start, max, play, None),
        };
        Some(share)
    }

    /// The origin the rows are placed from: the window's base position.
    fn gauge_origin(&self) -> (i32, i32) {
        let c = &self.cfg.extra;
        match self.pic(&c.base) {
            Some(p) => self.base_pos(c.base_pos, p),
            None => (0, 0),
        }
    }

    /// The first pass: the row icons, and the bars and numbers while no
    /// animation runs.
    pub(super) fn draw_gauge_icons(&self, canvas: &mut Canvas, now_ms: u64) {
        if !self.gauge_on() {
            return;
        }
        let origin = self.gauge_origin();
        let running = self.gauge_running(now_ms);
        for i in 0..self.gauge_cfg().rows.len() {
            if self.row_share(i, now_ms).is_none() {
                continue;
            }
            if let Some(ic) = &self.gauge_cfg().rows[i].icon {
                let (x, y) = (origin.0 + ic.pos.0, origin.1 + ic.pos.1);
                self.draw_strip(canvas, &ic.name, ic.frames, 0, x, y);
            }
        }
        if !running {
            self.draw_gauge_values(canvas, now_ms, origin);
        }
    }

    /// The second pass: the bars and numbers while the animation runs.
    pub(super) fn draw_gauge_anim(&self, canvas: &mut Canvas, now_ms: u64) {
        if self.gauge_on() && self.gauge_running(now_ms) {
            let origin = self.gauge_origin();
            self.draw_gauge_values(canvas, now_ms, origin);
        }
    }

    fn gauge_running(&self, now_ms: u64) -> bool {
        self.gauge
            .as_ref()
            .is_some_and(|g| g.running(self.play_ms(), now_ms))
    }

    fn draw_gauge_values(&self, canvas: &mut Canvas, now_ms: u64, origin: (i32, i32)) {
        for i in 0..self.gauge_cfg().rows.len() {
            if let Some(share) = self.row_share(i, now_ms) {
                if let Some(bar) = &self.gauge_cfg().rows[i].bar {
                    self.draw_gauge_row(canvas, bar, share, origin);
                }
            }
        }
    }

    /// The bar, clipped from its left edge, and the number centred on it.
    fn draw_gauge_row(&self, canvas: &mut Canvas, bar: &StripAt, share: f64, origin: (i32, i32)) {
        let Some(pic) = self.pic(&bar.name) else {
            return;
        };
        let Some(part) = pic.first() else { return };
        let (x, y) = (origin.0 + bar.pos.0, origin.1 + bar.pos.1);
        let w = bar_width(pic.width as i32, share);
        blit_part(canvas, &crop(part, 0, 0, w, pic.height as i32), x, y, 255);
        let c = self.gauge_cfg();
        let unit_w = c
            .unit
            .as_ref()
            .and_then(|u| self.pic(&u.name))
            .map_or(0, |p| p.width as i32);
        // The number sits at the bar's top, centred on its width (the
        // division cuts toward zero).
        let nx = x + (pic.width as i32 - unit_w) / 2;
        let plan = number_plan(share);
        if let Some(u) = &c.unit {
            self.draw_strip(
                canvas,
                &u.name,
                u.frames,
                plan.unit_frame,
                nx + u.pos.0,
                y + u.pos.1,
            );
        }
        if let Some(n) = &c.number {
            for (frame, dx) in [(plan.tens, 3), (plan.ones, 11)] {
                if let Some(k) = frame {
                    self.draw_strip(canvas, &n.name, n.frames, k, nx + dx + n.pos.0, y + n.pos.1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
