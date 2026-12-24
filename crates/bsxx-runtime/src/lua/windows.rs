//! The custom info windows (`[custom info windows]`): small windows over the
//! scene that a script's table draws. They start hidden; `window_show` with
//! the four bytes of the `*xxx` name as the window number shows and hides
//! one.

use super::dib::{Dib, DibRef};
use super::{number_to_i32, Arg, LuaCtx, LuaHost};
use crate::compose::Canvas;
use crate::picture::load_picture;
use mlua::{Table, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The section of `bsxx.cfg`.
const SECTION: &str = "custom info windows";

struct InfoWindow {
    /// The window number `window_show` uses.
    number: i32,
    table: String,
    base: Dib,
    base_pos: (i32, i32),
    /// The hold icon of two states, and its place from `base_pos`.
    hold: Option<Dib>,
    hold_pos: (i32, i32),
    shown: bool,
}

/// All custom info windows and the picture they are on.
pub struct InfoWindows {
    list: Vec<InfoWindow>,
    /// The scene under the windows.
    back: DibRef,
    /// The scene with the windows; what a window's `update` paints stays
    /// until the next full redraw.
    screen: DibRef,
    /// The windows that are on the picture; empty when there is none.
    drawn: Vec<usize>,
}

fn empty() -> DibRef {
    Rc::new(RefCell::new(Dib::empty()))
}

fn point(t: &Table, key: &str) -> (i32, i32) {
    let at = |p: &Table, i| {
        p.get::<Option<f64>>(i)
            .ok()
            .flatten()
            .map_or(0, number_to_i32)
    };
    match t.get::<Value>(key) {
        Ok(Value::Table(p)) => (at(&p, 1), at(&p, 2)),
        _ => (0, 0),
    }
}

fn image(ctx: &mut LuaCtx, t: &Table, key: &str, views: i32) -> Option<Dib> {
    let name = t.get::<Option<String>>(key).ok().flatten()?;
    let (w, h) = ctx.size;
    let pic = load_picture(ctx.assets, &name, w, h)?;
    let mut d = Dib::from_picture(&pic, views);
    // The window's own places replace the offset of the file (Read).
    d.offset = (0, 0);
    Some(d)
}

/// The table name of an entry: `*` and three characters (Read).
fn table_name(value: &str) -> Option<&str> {
    value
        .strip_prefix('*')
        .filter(|n| n.len() == 3 && value.is_ascii())
}

impl Default for InfoWindows {
    fn default() -> InfoWindows {
        InfoWindows {
            list: Vec::new(),
            back: empty(),
            screen: empty(),
            drawn: Vec::new(),
        }
    }
}

impl InfoWindows {
    /// Reads the entries `00`, `01`, ... and loads their tables.
    pub fn load(host: &mut LuaHost, ctx: &mut LuaCtx) -> InfoWindows {
        let mut all = InfoWindows::default();
        let values: Vec<String> = ctx
            .cfg
            .and_then(|c| c.section(SECTION))
            .map(|s| {
                (0..100)
                    .map_while(|n| s.get(&format!("{n:02}")).map(|v| v.trim().to_string()))
                    .collect()
            })
            .unwrap_or_default();
        for value in values {
            let Some(name) = table_name(&value) else {
                host.state
                    .report(format!("custom info window name {value:?}"));
                continue;
            };
            let table = host
                .ensure_table(ctx, name)
                .then(|| host.table(name))
                .flatten();
            let base = table.as_ref().and_then(|t| image(ctx, t, "base", 1));
            let (Some(t), Some(base)) = (table, base) else {
                host.state.report(format!(
                    "custom info window {name}: no table or base picture"
                ));
                continue;
            };
            let mut hold = image(ctx, &t, "hold_icon", 2);
            if let Some(h) = &mut hold {
                // The hold flag starts set.
                h.set_state(1);
            }
            let bytes: [u8; 4] = value.as_bytes().try_into().expect("four bytes");
            all.list.push(InfoWindow {
                number: i32::from_le_bytes(bytes),
                table: name.to_string(),
                base,
                base_pos: point(&t, "base_pos"),
                hold,
                hold_pos: point(&t, "hold_pos"),
                shown: false,
            });
            host.call(ctx, Some(name), "initialize", &[]);
        }
        all
    }

    /// Shows or hides the window of this number; false when there is none.
    pub fn show(&mut self, number: i32, on: bool) -> bool {
        let mut found = false;
        for w in self.list.iter_mut().filter(|w| w.number == number) {
            if w.shown != on {
                w.shown = on;
                // The picture is of another set of windows now.
                self.drawn.clear();
            }
            found = true;
        }
        found
    }

    pub fn hide_all(&mut self) {
        for w in &mut self.list {
            w.shown = false;
        }
        self.drawn.clear();
    }

    /// Whether each window is shown, in their order.
    pub fn shown(&self) -> impl ExactSizeIterator<Item = bool> + '_ {
        self.list.iter().map(|w| w.shown)
    }

    /// The windows as a slot file has them.
    pub fn set_shown(&mut self, on: impl Iterator<Item = bool>) {
        for (w, on) in self.list.iter_mut().zip(on) {
            w.shown = on;
        }
        self.drawn.clear();
    }

    pub fn any_shown(&self) -> bool {
        self.list.iter().any(|w| w.shown)
    }

    /// One frame: redraws the windows when the scene, the set of shown
    /// windows or their data changed, then lets each `update`.
    pub fn frame(&mut self, host: &mut LuaHost, ctx: &mut LuaCtx, scene: &Canvas) {
        let shown: Vec<usize> = (0..self.list.len())
            .filter(|&i| self.list[i].shown)
            .collect();
        let dirty = std::mem::take(&mut host.state.dirty);
        if shown.is_empty() {
            self.drawn.clear();
            return;
        }
        if dirty || shown != self.drawn || self.back.borrow().canvas != *scene {
            self.back.borrow_mut().canvas = scene.clone();
            self.screen.borrow_mut().canvas = scene.clone();
            for &i in &shown {
                let w = &self.list[i];
                let (x, y) = w.base_pos;
                {
                    let mut screen = self.screen.borrow_mut();
                    if let Some(p) = w.base.piece(None, false, None) {
                        screen.paste(x, y, &p);
                    }
                    if let Some(p) = w.hold.as_ref().and_then(|h| h.piece(None, false, None)) {
                        screen.paste(
                            x.saturating_add(w.hold_pos.0),
                            y.saturating_add(w.hold_pos.1),
                            &p,
                        );
                    }
                }
                let args = [Arg::Dib(self.screen.clone()), Arg::Int(0), Arg::Int(0)];
                host.call(ctx, Some(&w.table), "draw", &args);
            }
            self.drawn = shown.clone();
        }
        for &i in &shown {
            let args = [Arg::Dib(self.screen.clone()), Arg::Dib(self.back.clone())];
            // Its answer asks for the picture to be shown again, which
            // happens every frame here.
            host.call(ctx, Some(&self.list[i].table), "update", &args);
        }
    }

    /// The scene with the windows, when some are on it.
    pub fn picture(&self) -> Option<Canvas> {
        (!self.drawn.is_empty()).then(|| {
            let mut c = self.screen.borrow().canvas.clone();
            for px in c.rgba.chunks_exact_mut(4) {
                px[3] = 255;
            }
            c
        })
    }
}
