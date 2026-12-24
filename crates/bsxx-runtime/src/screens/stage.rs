//! The layers of a list of pictures, as the museum builds them for a CG or a
//! scene: each name tells which kind of layer it goes into, so the effect
//! switches and attached scripts work as in the game.

use super::ScreenCtx;
use crate::actions::{PartsAnim, Tasks};
use crate::bustup;
use crate::compose::{compose_slots_where, Canvas};
use crate::layers::{Layers, State};
use crate::picture::load_picture;
use crate::variants::{
    is_parts, kind_shown, Variants, KIND_CUTIN, KIND_CUTIN_STEAM, KIND_JERK, KIND_STEAM,
};
use std::rc::Rc;

/// Where one name of a list goes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry<'a> {
    kind: u32,
    name: &'a str,
    x: i32,
    y: i32,
}

/// Reads a name of a list (Read). The first is the background. One that
/// starts with the prefix of the character pictures is a character, with an
/// optional `,x,y`. A `:` tag chooses an overlay (`:s` steam, `:c` cut-in,
/// `:cs` cut-in with steam, `:j` jerk); without a tag a `c` at the end, digits
/// after it aside, makes a cut-in. The rest are plain parts.
fn entry<'a>(name: &'a str, first: bool, bust: &str) -> Entry<'a> {
    // The name getter of the list skips a leading star.
    let name = name.strip_prefix('*').unwrap_or(name);
    let plain = |kind, name| Entry {
        kind,
        name,
        x: 0,
        y: 0,
    };
    if first {
        return plain(1, name.split(':').next().unwrap_or(name));
    }
    if !bust.is_empty() && name.starts_with(bust) {
        let mut f = name.split(',');
        let stem = f.next().unwrap_or(name);
        let mut num = || f.next().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        return Entry {
            kind: 3,
            name: stem,
            x: num(),
            y: num(),
        };
    }
    if let Some((stem, tag)) = name.split_once(':') {
        let mut t = tag.chars().map(|c| c.to_ascii_lowercase());
        let kind = match (t.next(), t.next()) {
            (Some('c'), Some('s')) => KIND_CUTIN_STEAM,
            (Some('c'), _) => KIND_CUTIN,
            (Some('j'), _) => KIND_JERK,
            (Some('s'), _) => KIND_STEAM,
            _ => 2,
        };
        return plain(kind, stem);
    }
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let cutin = stem.len() > 1 && stem.ends_with('c');
    plain(if cutin { KIND_CUTIN } else { 2 }, name)
}

/// The background names `random bg` picks from: every picture name that the
/// whole of `[main window] bg signature` (a regular expression) matches, in
/// the order of the engine's name table, by code unit (Read: the engine goes
/// through the table of the graphics archives once, at start-up).
pub(crate) fn background_names(
    assets: &mut dyn crate::picture::Assets,
    cfg: Option<&bsxx_format::cfg::Config>,
) -> Vec<String> {
    let re = cfg
        .and_then(|c| c.get("main window", "bg signature"))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .and_then(crate::regex::Regex::new);
    let Some(re) = re else { return Vec::new() };
    let mut names = assets.picture_names();
    names.retain(|n| re.is_match(n));
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names
}

/// How a character picture is put together on a screen.
pub fn bustup_options(ctx: &mut ScreenCtx, name: &str) -> bustup::Options {
    let (eyes, stages) = bustup::cfg_counts(ctx.cfg);
    let base = bustup::Options::default();
    bustup::Options {
        hair: ctx.options.effects & super::config::FX_UNDER_HAIR != 0,
        hair_suffix: bustup::hair_suffix(ctx.cfg),
        eye_frames: eyes.unwrap_or(base.eye_frames),
        outfit_stages: stages.unwrap_or(base.outfit_stages),
        start_stage: ctx.options.dress.start_stage(name),
    }
}

#[derive(Debug, Default)]
pub struct Stage {
    layers: Layers,
    tasks: Tasks,
}

impl Stage {
    /// Loads the pictures of a list. `last_optional`: a missing last one is
    /// not reported.
    pub fn load<'a>(
        ctx: &mut ScreenCtx,
        names: impl IntoIterator<Item = &'a str>,
        last_optional: bool,
    ) -> Stage {
        let mut st = Stage {
            layers: Layers::new(),
            tasks: Tasks::default(),
        };
        let bust = ctx
            .cfg
            .and_then(|c| c.get("cg viewer", "bust prefix"))
            .unwrap_or("bu")
            .to_string();
        let mut tint = (0, 0);
        let mut missing = Vec::new();
        let mut names = names.into_iter().enumerate().peekable();
        while let Some((n, name)) = names.next() {
            // A scene without a background begins with its characters.
            let first = n == 0 && !bustup::is_bustup_name(name);
            let e = entry(name, first, &bust);
            if first {
                tint = crate::tint::of_background(ctx.cfg, e.name);
            }
            let pic = if e.kind == 3 && bustup::is_bustup_name(e.name) {
                let opts = bustup_options(ctx, e.name);
                bustup::build_bustup(ctx.assets, e.name, &opts).map(|b| b.render_tinted(0, tint))
            } else {
                load_picture(ctx.assets, e.name, ctx.size.0, ctx.size.1)
            };
            let Some(pic) = pic else {
                if !(last_optional && names.peek().is_none()) {
                    missing.push(name.to_string());
                }
                continue;
            };
            let p = st.layers.push(e.kind, e.name);
            let s = &mut st.layers.slots[p];
            (s.x, s.y) = (e.x, e.y);
            s.picture = Some(Rc::new(pic));
            s.variants = Variants::load(ctx.assets, ctx.cfg, e.kind, e.name);
            if is_parts(e.kind) {
                if let Some(data) = ctx.assets.script(e.name) {
                    let script = Rc::new(crate::keyframes::parse(&data, 0));
                    let anim = PartsAnim::start(s.id, script, ctx.now_ms);
                    anim.show_first(s, &mut st.tasks.notes);
                    st.tasks.add_parts(anim);
                }
            }
        }
        for m in missing {
            ctx.report(format!("picture not found: {m:?}"));
        }
        st
    }

    /// Whether no picture of the list was found.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// Moves the scripts on; returns whether something may have changed.
    pub fn step(&mut self, now: u64) -> bool {
        self.tasks.step(&mut self.layers, now);
        std::mem::take(&mut self.tasks.dirty)
    }

    /// The picture with the effect switches `fx`.
    pub fn compose(&self, size: (u32, u32), fx: u32) -> Canvas {
        compose_slots_where(&self.layers.slots, size.0, size.1, (0, 0), None, fx, |s| {
            s.state == State::Visible && kind_shown(s.kind, fx, self.tasks.has_script(s.id))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_choose_the_layer_kind() {
        let k = |n: &'static str| {
            let e = entry(n, false, "bu");
            (e.kind, e.name)
        };
        assert_eq!(entry("*ev01c1", true, "bu").kind, 1);
        assert_eq!(entry("*ev01c1", true, "bu").name, "ev01c1");
        assert_eq!(k("ev01t1:s"), (0x10, "ev01t1"));
        assert_eq!(k("ev01cn1:CS"), (0x11, "ev01cn1"));
        assert_eq!(k("ev01cn1:c"), (0xB, "ev01cn1"));
        assert_eq!(k("ev01:j"), (0x12, "ev01"));
        assert_eq!(k("ev01:x"), (2, "ev01"));
        assert_eq!(k("ev01c12"), (0xB, "ev01c12"));
        assert_eq!(k("ev01cn1"), (2, "ev01cn1"));
        assert_eq!(k("c1"), (2, "c1"));
        let e = entry("bu01f0011a11,-20, 5", false, "bu");
        assert_eq!((e.kind, e.name, e.x, e.y), (3, "bu01f0011a11", -20, 5));
    }
}
