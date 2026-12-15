//! Named keyframe scripts: the text files that layer action type 6 and the
//! attach opcode play (`<layer ...>` with `<frame .../>` lines).
//!
//! The text is read by `bsxx_format::anime`; this module turns the first
//! layer into tracks and tweens them. A malformed file does not fail; what
//! was read up to the error is used.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

/// Frames per second when the file gives none.
pub const DEFAULT_FPS: f64 = 29.97;

/// A sparse track: values by frame number.
type Track<T> = BTreeMap<i32, T>;

/// What a script gives for one frame; a track without keys gives `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub pos: Option<(i32, i32)>,
    pub delta_pos: Option<(i32, i32)>,
    /// Visible source rectangle: x0 y0 x1 y1.
    pub view: Option<[i32; 4]>,
    /// 0 to 1 (the file has percent).
    pub opacity: Option<f64>,
    /// 1 is normal size (the file has percent).
    pub scale: Option<f64>,
    /// Rotation about x, y and z in degrees; an axis without keys is `None`.
    pub angles: [Option<f64>; 3],
    pub layer: Option<i32>,
}

/// A parsed script.
#[derive(Debug, Clone, PartialEq)]
pub struct Keyframes {
    pub fps: f64,
    pub begin: i32,
    pub end: i32,
    pub anchor: (f64, f64),
    pub takeover: bool,
    pub continue_: bool,
    pub incremental: bool,
    pub surface: (i32, i32),
    pub count: i32,
    pos: Track<(i32, i32)>,
    delta_pos: Track<(i32, i32)>,
    view: Track<[i32; 4]>,
    opacity: Track<f64>,
    scale: Track<f64>,
    x_angle: Track<f64>,
    y_angle: Track<f64>,
    z_angle: Track<f64>,
    layer: Track<i32>,
}

impl Keyframes {
    fn new() -> Keyframes {
        Keyframes {
            fps: DEFAULT_FPS,
            begin: 0,
            end: 0,
            anchor: (0.5, 0.5),
            takeover: false,
            continue_: false,
            incremental: false,
            surface: (0, 0),
            count: 1,
            pos: Track::new(),
            delta_pos: Track::new(),
            view: Track::new(),
            opacity: Track::new(),
            scale: Track::new(),
            x_angle: Track::new(),
            y_angle: Track::new(),
            z_angle: Track::new(),
            layer: Track::new(),
        }
    }

    /// Whether any frame sets an opacity.
    pub fn has_opacity(&self) -> bool {
        !self.opacity.is_empty()
    }

    /// Whether any frame sets a rotation.
    pub fn has_angles(&self) -> bool {
        !(self.x_angle.is_empty() && self.y_angle.is_empty() && self.z_angle.is_empty())
    }

    /// Whether any frame sets a view rectangle.
    pub fn has_view(&self) -> bool {
        !self.view.is_empty()
    }

    /// Frame number at `elapsed_ms` after the start.
    pub fn frame_at(&self, elapsed_ms: u64) -> i32 {
        (elapsed_ms as f64 * self.fps / 1000.0).floor() as i32
    }

    /// Length of one pass in ms (the restart distance of a loop).
    pub fn loop_ms(&self) -> u64 {
        (999.0 / self.fps + 1000.0 / self.fps * self.end as f64)
            .ceil()
            .max(0.0) as u64
    }

    /// Time of the start of frame `n`, rounded up to a whole ms.
    pub fn frame_start_ms(&self, n: i32) -> u64 {
        (n.max(0) as f64 * 1000.0 / self.fps).ceil() as u64
    }

    /// The values at frame `f`; `None` outside begin..=end.
    pub fn sample(&self, f: i32) -> Option<State> {
        if f < self.begin || f > self.end {
            return None;
        }
        let angle = |t: &Track<f64>| interp_f(t, f);
        let angles = [
            angle(&self.x_angle),
            angle(&self.y_angle),
            angle(&self.z_angle),
        ];
        Some(State {
            pos: interp_pair(&self.pos, f),
            delta_pos: interp_pair(&self.delta_pos, f),
            view: interp_view(&self.view, f),
            opacity: interp_f(&self.opacity, f),
            scale: interp_f(&self.scale, f),
            angles,
            layer: self.layer_at(f),
        })
    }

    /// The layer (sub-picture) track is a step track: the value of the first
    /// key at or after `f`, else the last key. (Read: the next key, not the
    /// previous one.)
    fn layer_at(&self, f: i32) -> Option<i32> {
        let (k, v) = self
            .layer
            .range(f..)
            .next()
            .or_else(|| self.layer.iter().next_back())?;
        Some(if self.incremental { v + (f - k) } else { *v })
    }
}

/// The two keys around `f`: the previous (if any) and the next one. With no
/// next key the last key is returned alone; before the first key, the first.
type Key<T> = Option<(i32, T)>;

fn around<T: Copy>(t: &Track<T>, f: i32) -> Option<(Key<T>, Key<T>)> {
    if t.is_empty() {
        return None;
    }
    let next = t
        .range((Excluded(f), Unbounded))
        .next()
        .map(|(k, v)| (*k, *v));
    let prev = t.range(..=f).next_back().map(|(k, v)| (*k, *v));
    Some((prev, next))
}

fn interp_f(t: &Track<f64>, f: i32) -> Option<f64> {
    match around(t, f)? {
        (Some((pk, p)), Some((nk, n))) => {
            let u = (f - pk) as f64 / (nk - pk) as f64;
            Some(p + (n - p) * u)
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
}

/// Integers interpolate as `P + floor((N - P) * t)`.
fn lerp_i(p: i32, n: i32, u: f64) -> i32 {
    p.wrapping_add(((n.wrapping_sub(p)) as f64 * u).floor() as i32)
}

fn interp_pair(t: &Track<(i32, i32)>, f: i32) -> Option<(i32, i32)> {
    match around(t, f)? {
        (Some((pk, p)), Some((nk, n))) => {
            let u = (f - pk) as f64 / (nk - pk) as f64;
            Some((lerp_i(p.0, n.0, u), lerp_i(p.1, n.1, u)))
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
}

fn interp_view(t: &Track<[i32; 4]>, f: i32) -> Option<[i32; 4]> {
    match around(t, f)? {
        (Some((pk, p)), Some((nk, n))) => {
            let u = (f - pk) as f64 / (nk - pk) as f64;
            Some([0, 1, 2, 3].map(|i| lerp_i(p[i], n[i], u)))
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
}

fn fl(x: f64) -> i32 {
    x.floor() as i32
}

/// Parses a script. `number` is added to `no`, `begin` and `end`. Only the
/// first layer of the file is used.
pub fn parse(text: &[u8], number: i32) -> Keyframes {
    let mut k = Keyframes::new();
    let layer = match bsxx_format::anime::parse(text) {
        Ok(a) => a.layers.into_iter().next(),
        Err(_) => None,
    };
    let Some(l) = layer else { return k };
    k.fps = l.fps.unwrap_or(k.fps);
    if k.fps <= 0.0 {
        // Read: the original keeps the value as it is (frame = floor(time /
        // (1000 / fps)), so 0 stays on frame 0 and the loop length turns to
        // an out-of-range integer). The default here is a choice, to keep the
        // clock arithmetic finite.
        k.fps = DEFAULT_FPS;
    }
    k.begin = l.begin.map_or(0, |v| fl(v).wrapping_add(number));
    k.end = l.end.map_or(0, |v| fl(v).wrapping_add(number));
    k.anchor = l.anchor.unwrap_or(k.anchor);
    k.takeover = l.takeover;
    k.continue_ = l.continue_;
    k.incremental = l.incremental;
    k.surface = l.surface.map_or(k.surface, |(a, b)| (fl(a), fl(b)));
    k.count = l.count.map_or(k.count, fl);
    let pair = |p: (f64, f64)| (fl(p.0), fl(p.1));
    for f in &l.frames {
        let key = f.no.map_or(0, |n| fl(n).wrapping_add(number));
        if let Some(v) = f.pos {
            k.pos.insert(key, pair(v));
        }
        if let Some(v) = f.delta_pos {
            k.delta_pos.insert(key, pair(v));
        }
        if let Some(v) = f.opacity {
            k.opacity.insert(key, v / 100.0);
        }
        if let Some(v) = f.scale {
            k.scale.insert(key, v / 100.0);
        }
        if let Some(v) = f.x_angle {
            k.x_angle.insert(key, v);
        }
        if let Some(v) = f.y_angle {
            k.y_angle.insert(key, v);
        }
        if let Some(v) = f.z_angle {
            k.z_angle.insert(key, v);
        }
        if let Some(v) = f.view {
            k.view.insert(key, v.map(fl));
        }
        if let Some(v) = f.layer {
            k.layer.insert(key, fl(v));
        }
    }
    k
}
