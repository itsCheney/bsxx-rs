//! The config screen (the engine's extended config layout).
//!
//! The controls, their pictures and places come from a layout file of the
//! game (`extend` in `[config screen]` of `bsxx.cfg`). Three kinds of
//! control: strips with on/off or pick behaviour, sliders (a bar picture
//! clipped to the value, a hit region, and two buttons for the ends) and the
//! four common buttons. Every value lives in [`Options`].

use super::button::{self, HitMask, Hover, Press, Strip, SysSound};
use super::dialog::{draw_text, Confirm, Yes};
use super::title::LABEL_TITLE;
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture, BLEND_ALPHA};
use crate::session::Options;
use bsxx_format::cfg::Config as GameCfg;
use bsxx_format::layout::{self, Value};

/// Bits of `Options::effects`.
pub const FX_BLINK: u32 = 0x1;
pub const FX_PARTS_ANIME: u32 = 0x2;
pub const FX_CUTIN_ANIME: u32 = 0x4;
pub const FX_CUTIN: u32 = 0x8;
pub const FX_X_COUNTDOWN: u32 = 0x10;
pub const FX_UNDER_HAIR: u32 = 0x20;
pub const FX_AHE: u32 = 0x40;
pub const FX_STEAM: u32 = 0x80;
pub const FX_JERK: u32 = 0x100;
/// The first of three bits for `ex counter1` to `ex counter3`.
pub const FX_EX_COUNTER: u32 = 0x400;
/// The master switch of the effects.
pub const FX_ALL: u32 = 0x8000_0000;

/// Text speed and auto speed after a reset (stored as 1 - slider).
pub const DEFAULT_SPEED: f32 = 0.5;

/// The layout file when `bsxx.cfg` names none.
const DEFAULT_LAYOUT: &str = "system_config_ex";

/// The function numbers of the common buttons.
const NO_RESET: u32 = 124;
const NO_BACK: u32 = 125;
const NO_TITLE: u32 = 126;
const NO_QUIT: u32 = 127;

const ACTORS: usize = 6;

// ---- options ----

/// The actor a voice file belongs to (Read): the first two characters of
/// the voice name are matched with the value of the `voiceNN` keys of
/// `[config screen]`; actor `NN` is slot `NN - 1`. A name that matches none
/// uses the shared extra entry, which has no slot (`None`).
pub fn voice_speaker(cfg: Option<&GameCfg>, name: &str) -> Option<usize> {
    let sec = cfg?.section("config screen")?;
    let prefix: String = name.chars().take(2).collect();
    (1..=ACTORS).find_map(|n| {
        let v = sec.get(&format!("voice{n:02}"))?;
        (v.trim() == prefix).then_some(n - 1)
    })
}

/// Writes the `[default volume]` values of the cfg into the options.
pub fn default_volumes(o: &mut Options, cfg: &GameCfg) {
    o.master_volume = 1.0;
    let Some(sec) = cfg.section("default volume") else {
        return;
    };
    let get = |k: &str, d: f32| sec.float(k).map_or(d, |v| (v as f32).clamp(0.0, 1.0));
    o.bgm_volume = get("bgm", o.bgm_volume);
    o.attenuated_bgm = get("attenuated bgm", o.attenuated_bgm);
    o.se_volume = get("se", o.se_volume);
    o.bgs_volume = get("bgs", o.bgs_volume);
    o.voice_volume = get("voice", o.voice_volume);
    o.bgv_volume = get("bgv", o.bgv_volume);
}

/// Writes the `bg color` of `[message window]` (0xAARRGGBB) into the options.
pub fn default_window_color(o: &mut Options, cfg: &GameCfg) {
    if let Some(v) = cfg
        .section("message window")
        .and_then(|s| s.int("bg color"))
    {
        let v = v as u32;
        o.window_color = [(v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8];
    }
}

/// The effect switches a fresh start and the reset button give (Read). The
/// 2023 engine starts from the master switch and the bits 0, 1, 2, 4, 7, 8,
/// 10, 11 and 12; `extend` in `[config screen]` adds the cut-in, under hair
/// and ahe switches; otherwise a `[detailed effect setting]` adds the cut-in
/// and its `additional default enable` list names `hair_mode` and `ahe_mode`
/// to switch those on. The older programs (`classic`) start from the master
/// switch and bits 0, 1, 2, 4 and 7, with the cut-in added when the
/// detailed section exists.
pub fn default_effects(cfg: Option<&GameCfg>, classic: bool) -> u32 {
    let mut v = if classic { 0x8000_0097 } else { 0x8000_1D97 };
    let Some(c) = cfg else { return v };
    let detail = c.section("detailed effect setting");
    if classic {
        if detail.is_some() {
            v |= FX_CUTIN;
        }
    } else if c
        .section("config screen")
        .is_some_and(|s| s.get("extend").is_some())
    {
        v |= FX_CUTIN | FX_UNDER_HAIR | FX_AHE;
    } else if let Some(d) = detail {
        v |= FX_CUTIN;
        for name in d.list("additional default enable") {
            match name {
                "hair_mode" => v |= FX_UNDER_HAIR,
                "ahe_mode" => v |= FX_AHE,
                _ => {}
            }
        }
    }
    v
}

/// What the reset button does (Read): every option goes back to its default.
/// The screen mode stays.
pub fn reset_options(o: &mut Options, cfg: Option<&GameCfg>) {
    reset_options_for(o, cfg, false);
}

/// `reset_options` for the older classic config screen when `classic`.
pub fn reset_options_for(o: &mut Options, cfg: Option<&GameCfg>, classic: bool) {
    o.wipe = true;
    o.text_speed = DEFAULT_SPEED;
    o.auto_factor = f64::from(DEFAULT_SPEED);
    o.layer_actions = u32::MAX;
    // The default switches are a value the engine works out at start-up
    // (Read).
    o.effects = default_effects(cfg, classic);
    o.cease_skip = false;
    o.skip_unread = false;
    o.voice_mode = 0;
    o.bgm_selector = 0;
    o.window_color = [0, 0, 0, 0x80];
    // The per-actor voice settings stay (Read): the reset only applies the
    // voice manager's switches again.
    if let Some(c) = cfg {
        default_volumes(o, c);
        default_window_color(o, c);
    } else {
        o.master_volume = 1.0;
    }
}

/// Gives the volumes of the options to the sound side.
pub fn push_volumes(o: &Options, sound: &mut bsxx_audio::Sound) {
    let mut v = sound.volumes().clone();
    v.master = o.master_volume;
    v.bgm = o.bgm_volume;
    v.attenuated_bgm = o.attenuated_bgm;
    v.se = o.se_volume;
    v.bgs = o.bgs_volume;
    v.voice = o.voice_volume;
    v.bgv = o.bgv_volume;
    // Speaker `n` of the sound side is actor `n + 1` (Read: the voice
    // manager's entries are the `voiceNN` keys in order); a switched-off
    // actor's voices load but do not start, which is silence here.
    v.speaker_voice = (0..ACTORS)
        .map(|i| {
            if o.actor_voice_on[i] {
                o.actor_voice[i]
            } else {
                0.0
            }
        })
        .collect();
    v.speaker_bgv = (0..ACTORS)
        .map(|i| {
            if o.actor_voice_on[i] {
                o.actor_bgv[i]
            } else {
                0.0
            }
        })
        .collect();
    if &v != sound.volumes() {
        sound.set_volumes(v);
    }
    // A change of the BGM selector plays the current BGM again.
    sound.set_bgm_selector(o.bgm_selector != 0);
}

/// A slider's value: the cursor `x` in a region from `left` of width `w`
/// (Read: `(x - left) / (w - 1)`).
pub fn slider_value(x: i32, left: i32, w: i32) -> f32 {
    ((x - left) as f32 / (w - 1).max(1) as f32).clamp(0.0, 1.0)
}

/// What a slider sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Param {
    /// Message speed; the option holds 1 - slider.
    Speed,
    /// Auto-mode wait; the option holds 1 - slider.
    Auto,
    /// Window colour channel: 0 red, 1 green, 2 blue, 3 alpha.
    Color(usize),
    Master,
    Bgm,
    Se,
    Bgs,
    Voice,
    Bgv,
    Attenuation,
    ActorVoice,
    ActorBgv,
}

impl Param {
    pub fn get(self, o: &Options, actor: usize) -> f32 {
        match self {
            Param::Speed => 1.0 - o.text_speed,
            Param::Auto => 1.0 - o.auto_factor as f32,
            Param::Color(c) => f32::from(o.window_color[c]) / 255.0,
            Param::Master => o.master_volume,
            Param::Bgm => o.bgm_volume,
            Param::Se => o.se_volume,
            Param::Bgs => o.bgs_volume,
            Param::Voice => o.voice_volume,
            Param::Bgv => o.bgv_volume,
            Param::Attenuation => o.attenuated_bgm,
            Param::ActorVoice => o.actor_voice[actor],
            Param::ActorBgv => o.actor_bgv[actor],
        }
    }

    pub fn set(self, o: &mut Options, actor: usize, v: f32) {
        let v = v.clamp(0.0, 1.0);
        match self {
            Param::Speed => o.text_speed = 1.0 - v,
            Param::Auto => o.auto_factor = f64::from(1.0 - v),
            Param::Color(c) => o.window_color[c] = (v * 255.0 + 0.5) as u8,
            Param::Master => o.master_volume = v,
            Param::Bgm => o.bgm_volume = v,
            Param::Se => o.se_volume = v,
            Param::Bgs => o.bgs_volume = v,
            Param::Voice => o.voice_volume = v,
            Param::Bgv => o.bgv_volume = v,
            Param::Attenuation => o.attenuated_bgm = v,
            Param::ActorVoice => o.actor_voice[actor] = v,
            Param::ActorBgv => o.actor_bgv[actor] = v,
        }
    }

    pub(super) fn is_volume(self) -> bool {
        !matches!(self, Param::Speed | Param::Auto | Param::Color(_))
    }
}

/// An on/off setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// On is the window.
    ScreenMode,
    Fx(u32),
    Layer(usize),
    Wipe,
    CeaseSkip,
    SkipUnread,
}

impl Setting {
    /// Whether the setting is on as the buttons show it.
    pub fn on(self, o: &Options) -> bool {
        match self {
            Setting::ScreenMode => !o.full_screen,
            Setting::Fx(m) => o.effects & m != 0,
            Setting::Layer(i) => o.effects & FX_ALL != 0 && o.layer_actions >> i & 1 != 0,
            Setting::Wipe => o.effects & FX_ALL != 0 && o.wipe,
            Setting::CeaseSkip => o.cease_skip,
            Setting::SkipUnread => o.skip_unread,
        }
    }

    /// A click on the on (`button_on`) or off button. The screen mode and
    /// the skip settings take the button's value; the others flip (Read:
    /// the effect bits are XORed, the wipe is negated).
    pub fn press(self, o: &mut Options, button_on: bool) {
        match self {
            Setting::ScreenMode => o.full_screen = !button_on,
            Setting::Fx(m) => o.effects ^= m,
            Setting::Layer(i) => o.layer_actions ^= 1 << i,
            Setting::Wipe => o.wipe = !o.wipe,
            Setting::CeaseSkip => o.cease_skip = button_on,
            Setting::SkipUnread => o.skip_unread = button_on,
        }
    }

    /// Detail effects can only be chosen while the master switch is on
    /// (Read in the classic screen: the detail button does nothing and the
    /// switches show off; Read in the layout screen: the effect, cut-in,
    /// steam, jerk, layer action and wipe switches answer "disabled" while
    /// the master bit is off and show their fourth frame, but the under hair
    /// and ahe switches never do).
    pub fn disabled(self, o: &Options) -> bool {
        let detail = match self {
            Setting::Fx(m) => !matches!(m, FX_ALL | FX_UNDER_HAIR | FX_AHE),
            Setting::Layer(_) | Setting::Wipe => true,
            _ => false,
        };
        detail && o.effects & FX_ALL == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    BgmSelector,
    VoiceMode,
}

impl Pick {
    fn value(self, o: &Options) -> u8 {
        match self {
            Pick::BgmSelector => o.bgm_selector,
            Pick::VoiceMode => o.voice_mode,
        }
    }
}

// ---- controls ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Category(usize),
    Common(u32),
    Switch(Setting, bool),
    Pick(Pick, u8),
    /// A slider bar with its hit region.
    Bar(Param, (i32, i32, i32, i32)),
    Min(Param),
    Max(Param),
    ActorToggle(usize),
    ActorChange(usize),
    /// Plays the sample voice (false) or background voice (true) of the
    /// current actor.
    Play(bool),
}

struct Control {
    kind: Kind,
    x: i32,
    y: i32,
    strip: Strip,
    mask: Option<HitMask>,
    /// The category it belongs to; none for the common controls.
    cat: Option<usize>,
    desc: Option<(Picture, (i32, i32))>,
}

struct Category {
    base: Option<Picture>,
}

struct Actor {
    thumbnail: Option<Picture>,
    voice: Option<String>,
}

struct Preview {
    base: Picture,
    pos: (i32, i32),
    name: String,
    name_pos: (i32, i32),
    text: String,
    text_pos: (i32, i32),
}

pub struct ConfigScreen {
    base: Option<Picture>,
    cats: Vec<Category>,
    controls: Vec<Control>,
    actors: Vec<Actor>,
    face_base: Option<(Picture, (i32, i32))>,
    preview: Option<(usize, Preview)>,
    cat: usize,
    actor: usize,
    hover: Hover,
    press: Press,
    drag: Option<usize>,
    cfg: Option<GameCfg>,
    size: (u32, u32),
}

fn point(v: &Value, key: &str) -> Option<(i32, i32)> {
    v.get(key)?.as_point().map(|(x, y)| (x as i32, y as i32))
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str()
}

struct Builder<'a, 'b> {
    ctx: &'a mut ScreenCtx<'b>,
    controls: Vec<Control>,
    cat: Option<usize>,
}

impl Builder<'_, '_> {
    fn load(&mut self, name: &str) -> Option<Picture> {
        let (w, h) = self.ctx.size;
        load_picture(self.ctx.assets, name, w, h)
    }

    /// A control from a node holding `name`, `max_state` and `pos`.
    fn node(&mut self, v: &Value, kind: Kind) {
        let (Some(name), Some(pos)) = (text(v, "name"), point(v, "pos")) else {
            return;
        };
        let frames = v.get("max_state").and_then(Value::as_i64).unwrap_or(1) as usize;
        let Some(pic) = self.load(name) else {
            self.ctx.report(format!("config: picture {name}"));
            return;
        };
        let Some(strip) = Strip::split(&pic, frames) else {
            return;
        };
        let mask =
            (frames > 1 && !matches!(kind, Kind::Bar(..))).then(|| HitMask::from_frame(&strip, 0));
        let desc = v.get("description").and_then(|d| {
            let img = self.load(text(d, "image")?)?;
            Some((img, point(d, "pos").unwrap_or((0, 0))))
        });
        self.controls.push(Control {
            kind,
            x: pos.0,
            y: pos.1,
            strip,
            mask,
            cat: self.cat,
            desc,
        });
    }

    fn meter(&mut self, v: &Value, p: Param) {
        if let Some(bar) = v.get("bar") {
            if let Some(r) = bar.get("hit_region").and_then(Value::as_rect) {
                let r = (r.0 as i32, r.1 as i32, r.2 as i32, r.3 as i32);
                self.node(bar, Kind::Bar(p, r));
            }
        }
        if let Some(n) = v.get("min") {
            self.node(n, Kind::Min(p));
        }
        if let Some(n) = v.get("max") {
            self.node(n, Kind::Max(p));
        }
    }

    fn onoff(&mut self, v: &Value, s: Setting) {
        if let Some(n) = v.get("on").or_else(|| v.get("window")) {
            self.node(n, Kind::Switch(s, true));
        }
        if let Some(n) = v.get("off").or_else(|| v.get("full")) {
            self.node(n, Kind::Switch(s, false));
        }
    }

    fn function(&mut self, name: &str, v: &Value) {
        let fx = |m| Setting::Fx(m);
        match name {
            "screen mode" => self.onoff(v, Setting::ScreenMode),
            "under hair" => self.onoff(v, fx(FX_UNDER_HAIR)),
            "ahe" => self.onoff(v, fx(FX_AHE)),
            "all effect" => self.onoff(v, fx(FX_ALL)),
            "wipe" => self.onoff(v, Setting::Wipe),
            "cutin" => self.onoff(v, fx(FX_CUTIN)),
            "cutin anime" => self.onoff(v, fx(FX_CUTIN_ANIME)),
            "parts anime" => self.onoff(v, fx(FX_PARTS_ANIME)),
            "blink" => self.onoff(v, fx(FX_BLINK)),
            "x countdown" => self.onoff(v, fx(FX_X_COUNTDOWN)),
            "steam" => self.onoff(v, fx(FX_STEAM)),
            "jerk" => self.onoff(v, fx(FX_JERK)),
            "cease skip" => self.onoff(v, Setting::CeaseSkip),
            "skip unread" => self.onoff(v, Setting::SkipUnread),
            "layer action" => {
                for (i, item) in v.as_list().unwrap_or(&[]).iter().enumerate().take(32) {
                    self.onoff(item, Setting::Layer(i));
                }
            }
            "message speed" => self.meter(v, Param::Speed),
            "click wait time" => self.meter(v, Param::Auto),
            "bg color" => {
                for (i, k) in ["red", "green", "blue", "alpha"].into_iter().enumerate() {
                    if let Some(m) = v.get(k) {
                        self.meter(m, Param::Color(i));
                    }
                }
            }
            "volume" => {
                for (k, p) in [
                    ("master", Param::Master),
                    ("bgm", Param::Bgm),
                    ("se", Param::Se),
                    ("bgs", Param::Bgs),
                    ("voice", Param::Voice),
                    ("bgv", Param::Bgv),
                    ("bgm attenuation rate", Param::Attenuation),
                ] {
                    if let Some(m) = v.get(k) {
                        self.meter(m, p);
                    }
                }
            }
            "bgm selector" => {
                for (i, item) in v.as_list().unwrap_or(&[]).iter().enumerate() {
                    self.node(item, Kind::Pick(Pick::BgmSelector, i as u8));
                }
            }
            "voice mode" => {
                for (i, item) in v.as_list().unwrap_or(&[]).iter().enumerate() {
                    self.node(item, Kind::Pick(Pick::VoiceMode, i as u8));
                }
            }
            "actor setting" => {
                for (i, item) in v.as_list().unwrap_or(&[]).iter().enumerate().take(ACTORS) {
                    if let Some(t) = item.get("toggle") {
                        self.node(t, Kind::ActorToggle(i));
                    }
                    if let Some(c) = item.get("change") {
                        self.node(c, Kind::ActorChange(i));
                    }
                }
            }
            "current actor" => {
                for (k, bgv) in [("voice", false), ("bgv", true)] {
                    let Some(m) = v.get(k) else { continue };
                    self.meter(
                        m,
                        if bgv {
                            Param::ActorBgv
                        } else {
                            Param::ActorVoice
                        },
                    );
                    if let Some(p) = m.get("play") {
                        self.node(p, Kind::Play(bgv));
                    }
                }
            }
            // Handled by the caller (they are not controls).
            "message window preview" => {}
            other => self.ctx.report(format!("config: function {other}")),
        }
    }
}

/// Opens the config screen of the game: the one built from a layout file
/// when the game has it, else the classic one built from the cfg keys.
pub fn open_screen(ctx: &mut ScreenCtx) -> Option<Box<dyn Screen>> {
    if let Some(c) = ConfigScreen::open(ctx) {
        return Some(Box::new(c));
    }
    super::config_classic::ClassicConfig::open(ctx).map(|c| Box::new(c) as Box<dyn Screen>)
}

impl ConfigScreen {
    /// Loads the layout and its pictures. `None` when the game has no
    /// layout file for the config screen.
    pub fn open(ctx: &mut ScreenCtx) -> Option<ConfigScreen> {
        let extend = ctx
            .cfg
            .and_then(|c| c.get("config screen", "extend"))
            .unwrap_or(DEFAULT_LAYOUT)
            .to_string();
        let bytes = ctx
            .assets
            .script(&format!("{extend}.layout"))
            .or_else(|| ctx.assets.script(&extend))?;
        let root = match layout::parse(&bytes) {
            Ok(r) => r,
            Err(e) => {
                ctx.report(format!("config layout: {e}"));
                return None;
            }
        };
        let (w, h) = ctx.size;
        let size = ctx.size;
        let cfg = ctx.cfg.cloned();
        let base = text(&root, "base").and_then(|n| load_picture(ctx.assets, n, w, h));
        let mut b = Builder {
            ctx,
            controls: Vec::new(),
            cat: None,
        };
        // The category buttons come first; their order numbers the layouts.
        let cat_names: Vec<String> = root
            .get("category button")
            .and_then(Value::as_list)
            .unwrap_or(&[])
            .iter()
            .filter_map(|c| text(c, "layout").map(str::to_string))
            .collect();
        for (i, c) in root
            .get("category button")
            .and_then(Value::as_list)
            .unwrap_or(&[])
            .iter()
            .enumerate()
        {
            if let Some(img) = c.get("image") {
                let mut node = img.clone();
                if let (Value::Map(m), Some(d)) = (&mut node, c.get("description")) {
                    m.push(("description".into(), d.clone()));
                }
                b.node(&node, Kind::Category(i));
            }
        }
        for c in root
            .get("common button")
            .and_then(Value::as_list)
            .unwrap_or(&[])
        {
            let no = c.get("no").and_then(Value::as_i64).unwrap_or(0) as u32;
            if let Some(img) = c.get("image") {
                let mut node = img.clone();
                if let (Value::Map(m), Some(d)) = (&mut node, c.get("description")) {
                    m.push(("description".into(), d.clone()));
                }
                b.node(&node, Kind::Common(no));
            }
        }
        // Layouts by category name; without category buttons the first one
        // is used.
        let layouts = root.get("layout").and_then(Value::as_map).unwrap_or(&[]);
        let mut cats = Vec::new();
        let mut actors = Vec::new();
        let mut face_base = None;
        let mut preview = None;
        let order: Vec<&(String, Value)> = if cat_names.is_empty() {
            layouts.iter().take(1).collect()
        } else {
            cat_names
                .iter()
                .filter_map(|n| layouts.iter().find(|(k, _)| k == n))
                .collect()
        };
        for (i, (_, lay)) in order.iter().enumerate() {
            b.cat = Some(i);
            let cbase = text(lay, "base").and_then(|n| b.load(n));
            cats.push(Category { base: cbase });
            for (name, f) in lay.get("function").and_then(Value::as_map).unwrap_or(&[]) {
                b.function(name, f);
                match name.as_str() {
                    "message window preview" => preview = Self::preview(&mut b, f).map(|p| (i, p)),
                    "actor setting" => actors = Self::actors(&mut b, f),
                    "current actor" => {
                        face_base = f
                            .get("thumbnail")
                            .and_then(|t| Some((b.load(text(t, "name")?)?, point(t, "pos")?)));
                    }
                    _ => {}
                }
            }
        }
        let controls = b.controls;
        Some(ConfigScreen {
            base,
            cats,
            controls,
            actors,
            face_base,
            preview,
            cat: 0,
            actor: 0,
            hover: Hover::default(),
            press: Press::default(),
            drag: None,
            cfg,
            size,
        })
    }

    fn preview(b: &mut Builder, f: &Value) -> Option<Preview> {
        let base = b.load(text(f, "base")?)?;
        Some(Preview {
            base,
            pos: point(f, "pos")?,
            name: text(f.get("name")?, "text")?.to_string(),
            name_pos: point(f.get("name")?, "pos")?,
            text: text(f.get("text")?, "text")?.to_string(),
            text_pos: point(f.get("text")?, "pos")?,
        })
    }

    fn actors(b: &mut Builder, f: &Value) -> Vec<Actor> {
        f.as_list()
            .unwrap_or(&[])
            .iter()
            .take(ACTORS)
            .map(|item| {
                let data = item.get("change.data");
                Actor {
                    thumbnail: data
                        .and_then(|d| d.get("image.thumbnail"))
                        .and_then(|t| text(t, "name"))
                        .and_then(|n| b.load(n)),
                    voice: data
                        .and_then(|d| d.get("sample"))
                        .and_then(|s| text(s, "voice"))
                        .map(str::to_string),
                }
            })
            .collect()
    }

    /// The category being shown.
    pub fn category(&self) -> usize {
        self.cat
    }

    fn visible(&self, c: &Control) -> bool {
        c.cat.is_none() || c.cat == Some(self.cat)
    }

    /// The control under a point; later controls are on top.
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.controls.len()).rev().find(|&i| {
            let c = &self.controls[i];
            if !self.visible(c) {
                return false;
            }
            match c.kind {
                Kind::Bar(_, (rx, ry, rw, rh)) => {
                    (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y)
                }
                _ => c.mask.as_ref().is_some_and(|m| m.hit(x - c.x, y - c.y)),
            }
        })
    }

    /// Frame of a control strip for its current state.
    fn frame(&self, i: usize, o: &Options) -> usize {
        let c = &self.controls[i];
        let hover = self.hover.current() == Some(i);
        match c.kind {
            Kind::Category(n) => {
                if n == self.cat {
                    3
                } else {
                    1 + usize::from(hover)
                }
            }
            Kind::Common(_) | Kind::Min(_) | Kind::Max(_) | Kind::Play(_) => 1 + usize::from(hover),
            Kind::Switch(s, on) => {
                if s.disabled(o) {
                    4
                } else if s.on(o) == on {
                    3
                } else {
                    1 + usize::from(hover)
                }
            }
            Kind::Pick(p, n) => {
                if p.value(o) == n {
                    3
                } else {
                    1 + usize::from(hover)
                }
            }
            Kind::ActorToggle(n) => {
                let on = o.actor_voice_on[n];
                1 + if on { 2 } else { 0 } + usize::from(hover)
            }
            Kind::ActorChange(n) => {
                if n == self.actor {
                    3
                } else {
                    1 + usize::from(hover)
                }
            }
            Kind::Bar(..) => 0,
        }
    }

    fn set_slider(&mut self, ctx: &mut ScreenCtx, i: usize, x: i32) {
        let Kind::Bar(p, (rx, _, rw, _)) = self.controls[i].kind else {
            return;
        };
        self.apply(ctx, p, slider_value(x, rx, rw));
    }

    fn apply(&mut self, ctx: &mut ScreenCtx, p: Param, v: f32) {
        p.set(ctx.options, self.actor, v);
        if p.is_volume() {
            if let Some(s) = ctx.sound.as_mut() {
                push_volumes(ctx.options, s);
            }
        }
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, i: usize) {
        let kind = self.controls[i].kind;
        let usable = !matches!(kind, Kind::Switch(s, _) if s.disabled(ctx.options));
        if !usable {
            button::play(ctx, SysSound::Cancel);
            return;
        }
        button::play(ctx, SysSound::Done);
        match kind {
            Kind::Category(n) => self.cat = n,
            Kind::Common(NO_RESET) => {
                reset_options(ctx.options, self.cfg.as_ref());
                if let Some(s) = ctx.sound.as_mut() {
                    push_volumes(ctx.options, s);
                }
            }
            Kind::Common(NO_BACK) => ctx.close(ScreenResult::Resume),
            Kind::Common(NO_TITLE) => ctx.push(Box::new(Confirm::new(
                "タイトル画面に戻りますか？",
                Yes::ResetJump(LABEL_TITLE.to_string()),
                self.size,
            ))),
            Kind::Common(NO_QUIT) => ctx.push(Box::new(Confirm::new(
                "終了しますか？",
                Yes::Quit,
                self.size,
            ))),
            Kind::Common(n) => ctx.report(format!("config: button {n}")),
            Kind::Switch(s, on) => s.press(ctx.options, on),
            Kind::Pick(Pick::BgmSelector, n) => {
                ctx.options.bgm_selector = n;
                if let Some(s) = ctx.sound.as_mut() {
                    push_volumes(ctx.options, s);
                }
            }
            Kind::Pick(Pick::VoiceMode, n) => ctx.options.voice_mode = n,
            Kind::Min(p) => self.apply(ctx, p, 0.0),
            Kind::Max(p) => self.apply(ctx, p, 1.0),
            Kind::ActorToggle(n) => {
                ctx.options.actor_voice_on[n] = !ctx.options.actor_voice_on[n];
                if let Some(s) = ctx.sound.as_mut() {
                    push_volumes(ctx.options, s);
                }
            }
            Kind::ActorChange(n) => self.actor = n,
            Kind::Play(false) => {
                let name = self.actors.get(self.actor).and_then(|a| a.voice.clone());
                if let (Some(name), Some(s)) = (name, ctx.sound.as_mut()) {
                    s.voice_play(&name, Some(self.actor));
                }
            }
            Kind::Play(true) => ctx.report("config: sample background voice"),
            Kind::Bar(..) => {}
        }
    }
}

fn fill(canvas: &mut Canvas, rect: (i32, i32, i32, i32), rgba: [u8; 4]) {
    let (w, h) = (rect.2.max(0) as u32, rect.3.max(0) as u32);
    let part = Part {
        x: 0,
        y: 0,
        width: w,
        height: h,
        rgba: rgba.repeat(w as usize * h as usize),
        blend: BLEND_ALPHA,
        opacity: 255,
    };
    blit_part(canvas, &part, rect.0, rect.1, 255);
}

impl Screen for ConfigScreen {
    fn name(&self) -> &str {
        "config"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                let at = self.at(x, y);
                self.hover.update(ctx, at);
                if let Some(i) = self.drag {
                    // Only while the cursor is inside the region.
                    if self.at(x, y) == Some(i) {
                        self.set_slider(ctx, i, x);
                    }
                }
            }
            Input::Down(x, y) => {
                let at = self.at(x, y);
                self.hover.update(ctx, at);
                match at {
                    Some(i) if matches!(self.controls[i].kind, Kind::Bar(..)) => {
                        self.drag = Some(i);
                        self.set_slider(ctx, i, x);
                    }
                    _ => {
                        if let Some(i) = self.press.down(at) {
                            self.fire(ctx, i);
                        }
                    }
                }
            }
            Input::Up(..) => {
                self.drag = None;
                self.press.up();
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => {
                button::play(ctx, SysSound::Done);
                ctx.close(ScreenResult::Resume);
            }
            // Read: the original takes Escape as a request to close the game
            // window (a yes/no box "quit?"), not as a back key, so the
            // screen leaves it alone.
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        if let Some(b) = &self.base {
            blit(canvas, b, 0, 0, 255);
        }
        if let Some(b) = self.cats.get(self.cat).and_then(|c| c.base.as_ref()) {
            blit(canvas, b, 0, 0, 255);
        }
        let o = ctx.options;
        for (i, c) in self.controls.iter().enumerate() {
            if !self.visible(c) {
                continue;
            }
            match c.kind {
                Kind::Bar(p, (_, _, rw, _)) => {
                    let cols = (p.get(o, self.actor) * rw as f32).round() as u32;
                    c.strip.draw_clipped(canvas, c.x, c.y, 0, cols);
                }
                _ => c.strip.draw(canvas, c.x, c.y, self.frame(i, o), 255),
            }
        }
        if self
            .controls
            .iter()
            .any(|c| matches!(c.kind, Kind::ActorChange(_) | Kind::Play(_)) && self.visible(c))
        {
            if let Some((face, pos)) = &self.face_base {
                let pic = self
                    .actors
                    .get(self.actor)
                    .and_then(|a| a.thumbnail.as_ref())
                    .unwrap_or(face);
                blit(canvas, pic, pos.0, pos.1, 255);
            }
        }
        if let Some((_, p)) = self.preview.as_ref().filter(|(c, _)| *c == self.cat) {
            {
                // The sample window shows the chosen background
                // colour under its picture; the text is shown whole. The
                // control's draw was not traced to a fill.
                let w = p.base.width as i32;
                let h = p.base.height as i32;
                let [r, g, b, a] = o.window_color;
                fill(canvas, (p.pos.0, p.pos.1, w, h), [r, g, b, a]);
                blit(canvas, &p.base, p.pos.0, p.pos.1, 255);
                draw_text(
                    ctx.ui,
                    canvas,
                    &p.name,
                    p.pos.0 + p.name_pos.0,
                    p.pos.1 + p.name_pos.1,
                    20,
                );
                let lines = p.text.replace("\\n", "\n");
                for (n, line) in lines.lines().enumerate() {
                    draw_text(
                        ctx.ui,
                        canvas,
                        line,
                        p.pos.0 + p.text_pos.0,
                        p.pos.1 + p.text_pos.1 + n as i32 * 28,
                        20,
                    );
                }
            }
        }
        if let Some((pic, pos)) = self
            .hover
            .current()
            .and_then(|i| self.controls.get(i))
            .and_then(|c| c.desc.as_ref())
        {
            blit(canvas, pic, pos.0, pos.1, 255);
        }
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        self.controls
            .iter()
            .map(|c| {
                (
                    c.x + c.strip.width as i32 / 2,
                    c.y + c.strip.height as i32 / 2,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Config;

    #[test]
    fn a_voice_name_prefix_picks_the_actor() {
        let cfg = GameCfg::parse(
            b"[config screen]\nvoice01 = 01\nvoice01 mask = 1\nvoice02 = 02\nvoice03 = 05\n",
        )
        .unwrap();
        assert_eq!(voice_speaker(Some(&cfg), "01_00001_001"), Some(0));
        assert_eq!(voice_speaker(Some(&cfg), "02_x"), Some(1));
        assert_eq!(voice_speaker(Some(&cfg), "05_x"), Some(2));
        // A prefix with no key uses the shared extra entry.
        assert_eq!(voice_speaker(Some(&cfg), "03_x"), None);
        assert_eq!(voice_speaker(None, "01_x"), None);
    }

    #[test]
    fn a_reset_leaves_the_actor_settings() {
        let mut o = Options::from_config(&Config::default());
        o.actor_voice_on[1] = false;
        o.actor_voice[2] = 0.3;
        o.actor_bgv[0] = 0.2;
        reset_options(&mut o, None);
        assert!(!o.actor_voice_on[1]);
        assert_eq!(o.actor_voice[2], 0.3);
        assert_eq!(o.actor_bgv[0], 0.2);
    }

    #[test]
    fn slider_maps_the_region() {
        assert_eq!(slider_value(100, 100, 201), 0.0);
        assert_eq!(slider_value(300, 100, 201), 1.0);
        assert_eq!(slider_value(200, 100, 201), 0.5);
        assert_eq!(slider_value(50, 100, 201), 0.0);
        assert_eq!(slider_value(900, 100, 201), 1.0);
    }

    #[test]
    fn speeds_are_stored_inverted() {
        let mut o = Options::from_config(&Config::default());
        Param::Speed.set(&mut o, 0, 0.25);
        assert!((o.text_speed - 0.75).abs() < 1e-6);
        assert!((Param::Speed.get(&o, 0) - 0.25).abs() < 1e-6);
        Param::Auto.set(&mut o, 0, 1.0);
        assert_eq!(o.auto_factor, 0.0);
    }

    #[test]
    fn volumes_and_colour_write_through() {
        let mut o = Options::from_config(&Config::default());
        Param::Bgm.set(&mut o, 0, 0.3);
        Param::Voice.set(&mut o, 0, 0.6);
        assert!((o.bgm_volume - 0.3).abs() < 1e-6);
        assert!((o.voice_volume - 0.6).abs() < 1e-6);
        Param::Color(0).set(&mut o, 0, 1.0);
        Param::Color(3).set(&mut o, 0, 0.5);
        assert_eq!(o.window_color[0], 255);
        assert_eq!(o.window_color[3], 128);
    }

    #[test]
    fn switches_follow_the_bits() {
        let mut o = Options::from_config(&Config::default());
        assert!(Setting::Fx(FX_STEAM).on(&o));
        Setting::Fx(FX_STEAM).press(&mut o, true);
        assert!(!Setting::Fx(FX_STEAM).on(&o));
        assert_eq!(o.effects & FX_STEAM, 0);
        // The master switch off disables the detail switches.
        Setting::Fx(FX_ALL).press(&mut o, false);
        assert!(Setting::Fx(FX_STEAM).disabled(&o));
        assert!(Setting::Wipe.disabled(&o));
        // Under hair and ahe stay usable.
        assert!(!Setting::Fx(FX_UNDER_HAIR).disabled(&o));
        assert!(!Setting::Fx(FX_AHE).disabled(&o));
        assert!(!Setting::Layer(1).on(&o));
        Setting::ScreenMode.press(&mut o, false);
        assert!(o.full_screen);
        Setting::SkipUnread.press(&mut o, true);
        assert!(o.skip_unread);
    }

    #[test]
    fn default_effects_follow_the_cfg() {
        let cfg = |t: &str| GameCfg::parse(t.as_bytes()).unwrap();
        assert_eq!(default_effects(None, false), 0x8000_1D97);
        assert_eq!(default_effects(None, true), 0x8000_0097);
        let c = cfg("[config screen]\nextend = 1\n");
        assert_eq!(default_effects(Some(&c), false), 0x8000_1D97 | 0x68);
        let c = cfg("[detailed effect setting]\nadditional default enable = hair_mode\n");
        assert_eq!(default_effects(Some(&c), false), 0x8000_1D97 | 0x28);
        assert_eq!(default_effects(Some(&c), true), 0x8000_0097 | 8);
    }

    #[test]
    fn reset_restores_defaults() {
        let mut o = Options::from_config(&Config::default());
        o.text_speed = 0.1;
        o.effects = 0;
        o.cease_skip = true;
        o.bgm_volume = 0.0;
        o.window_color = [1, 2, 3, 4];
        o.voice_mode = 3;
        reset_options(&mut o, None);
        assert_eq!(o.text_speed, DEFAULT_SPEED);
        assert_eq!(o.effects, 0x8000_1D97);
        assert!(!o.cease_skip);
        assert_eq!(o.voice_mode, 0);
        assert_eq!(o.window_color, [0, 0, 0, 0x80]);
    }
}
