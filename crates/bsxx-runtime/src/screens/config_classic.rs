//! The classic config screen (games of 2014 to 2018 and 館).
//!
//! Everything comes from the keys of `[config screen]` in `bsxx.cfg`: the
//! base picture, a hit table whose grey value is the control id (0xFF is
//! none), the check mark and radio dot drawn at the cfg positions, the
//! sliders (`speed`, `color`, `volume`; bar, min and max pictures), the
//! character voice switches and the four buttons. Two sub screens, the
//! detailed effects and the voice of one character, have their own sections
//! (`[detailed effect setting]`, `[detailed sound setting]`) and are drawn
//! over the page. Every value lives in [`Options`], as in the layout screen.

use super::button::{self, HitMask, Hover, Press, Strip, SysSound};
use super::config::{
    push_volumes, reset_options_for, slider_value, Param, Setting, FX_AHE, FX_ALL, FX_BLINK,
    FX_CUTIN, FX_CUTIN_ANIME, FX_PARTS_ANIME, FX_STEAM, FX_UNDER_HAIR, FX_X_COUNTDOWN,
};
use super::dialog::{Confirm, Yes};
use super::title::LABEL_TITLE;
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};
use crate::session::Options;
use bsxx_format::cfg::{Config as GameCfg, Section};

const NONE: u8 = 0xFF;
const ID_EFFECT_DETAIL: u8 = 3;
const ID_VOICE_REPEAT: u8 = 39;
const ID_RESET: u8 = 124;
const ID_BACK: u8 = 125;
const ID_TITLE: u8 = 126;
const ID_QUIT: u8 = 127;

/// The switches of the detailed effect screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Eff {
    Wipe,
    /// A layer action bit: 0 for `layer action`, `n + 1` for
    /// `forced action<n>` (Read).
    Layer(u32),
    PartsAnime,
    CutinAnime,
    Blink,
    Cutin,
    XCount,
    Hair,
    Ahe,
    Steam,
}

impl Eff {
    /// The bit of the effect word (Read: eye anime 1, parts anime 2, cut-in
    /// anime 4, cut-in 8, x count 0x10, under hair 0x20, ahe 0x40, steam
    /// 0x80).
    fn bit(self) -> u32 {
        match self {
            Eff::Blink => FX_BLINK,
            Eff::PartsAnime => FX_PARTS_ANIME,
            Eff::CutinAnime => FX_CUTIN_ANIME,
            Eff::Cutin => FX_CUTIN,
            Eff::XCount => FX_X_COUNTDOWN,
            Eff::Hair => FX_UNDER_HAIR,
            Eff::Ahe => FX_AHE,
            Eff::Steam => FX_STEAM,
            Eff::Wipe | Eff::Layer(_) => 0,
        }
    }

    /// How the switch shows (Read): everything but the hair and ahe
    /// switches needs the master switch of the effects.
    fn on(self, o: &Options) -> bool {
        let master = o.effects & FX_ALL != 0;
        match self {
            Eff::Wipe => Setting::Wipe.on(o),
            Eff::Layer(n) => master && o.layer_actions >> n & 1 != 0,
            Eff::Hair | Eff::Ahe => o.effects & self.bit() != 0,
            _ => master && o.effects & self.bit() != 0,
        }
    }

    /// A click on the switch (Read): a layer action flips its own bit, the
    /// wipe switch is set on when the master switch is off, the others flip
    /// their bit.
    fn toggle(self, o: &mut Options) {
        match self {
            Eff::Wipe => o.wipe = !Setting::Wipe.on(o),
            Eff::Layer(n) => o.layer_actions ^= 1 << n,
            _ => o.effects ^= self.bit(),
        }
    }
}

/// What a mark stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Full,
    Square,
    AllEffect,
    Cease,
    Unread,
    Auto(u8),
    VoiceMode(u8),
    Bgm(u8),
    Eff(Eff),
    /// The voice switch of the character of the voice screen.
    VoicePlay,
}

const SQUARE: &str = "classic square mode";

fn auto_pick(o: &Options) -> u8 {
    (0..3)
        .find(|i| o.flags.get(&format!("classic auto select {i}")) == Some(&true))
        .unwrap_or(0)
}

impl Mark {
    fn radio(self) -> bool {
        matches!(self, Mark::Auto(_) | Mark::VoiceMode(_) | Mark::Bgm(_))
    }

    fn on(self, o: &Options, actor: usize) -> bool {
        match self {
            Mark::Full => o.full_screen,
            Mark::Square => o.flags.get(SQUARE) == Some(&true),
            Mark::AllEffect => o.effects & FX_ALL != 0,
            Mark::Cease => o.cease_skip,
            Mark::Unread => o.skip_unread,
            Mark::Auto(n) => auto_pick(o) == n,
            Mark::VoiceMode(n) => o.voice_mode == n,
            Mark::Bgm(n) => o.bgm_selector == n,
            Mark::Eff(e) => e.on(o),
            Mark::VoicePlay => o.actor_voice_on[actor],
        }
    }

    fn click(self, o: &mut Options, actor: usize) {
        match self {
            Mark::Full => o.full_screen = !o.full_screen,
            Mark::Square => {
                let now = o.flags.get(SQUARE) == Some(&true);
                o.flags.insert(SQUARE.to_string(), !now);
            }
            Mark::AllEffect => Setting::Fx(FX_ALL).press(o, false),
            Mark::Cease => o.cease_skip = !o.cease_skip,
            Mark::Unread => o.skip_unread = !o.skip_unread,
            Mark::Auto(n) => {
                for i in 0..3 {
                    o.flags.insert(format!("classic auto select {i}"), i == n);
                }
            }
            Mark::VoiceMode(n) => o.voice_mode = n,
            Mark::Bgm(n) => o.bgm_selector = n,
            Mark::Eff(e) => e.toggle(o),
            Mark::VoicePlay => o.actor_voice_on[actor] = !o.actor_voice_on[actor],
        }
    }
}

struct Slider {
    param: Param,
    bar_id: u8,
    bar: Strip,
    x: i32,
    y: i32,
    /// (id, strip, x, y) of the min and max buttons.
    min: Option<(u8, Strip, i32, i32)>,
    max: Option<(u8, Strip, i32, i32)>,
}

impl Slider {
    /// The region starts at the place of the bar and is as wide as its
    /// picture; the value is `(x - left) / (width - 1)` (Read).
    fn value_at(&self, x: i32) -> f32 {
        slider_value(x, self.x, self.bar.width as i32)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Common,
    /// Voice switch of a character.
    Char(usize),
    /// Opens the voice screen of a character.
    VoiceDetail(usize),
    EffectDetail,
}

struct Btn {
    id: u8,
    role: Role,
    strip: Strip,
    x: i32,
    y: i32,
}

/// One page: the main screen or a sub screen.
#[derive(Default)]
struct Page {
    base: Option<Picture>,
    mask: Option<HitMask>,
    check: Option<Picture>,
    radio: Option<Picture>,
    marks: Vec<(u8, Mark, (i32, i32))>,
    sliders: Vec<Slider>,
    btns: Vec<Btn>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Main,
    Effects,
    Voice(usize),
}

pub struct ClassicConfig {
    main: Page,
    effects: Option<Page>,
    voice: Option<Page>,
    mode: Mode,
    hover: Hover,
    press: Press,
    drag: Option<u8>,
    cfg: Option<GameCfg>,
    size: (u32, u32),
}

/// `name, frames, x, y` of a picture key.
fn pic_key(sec: &Section, key: &str) -> Option<(String, usize, i32, i32)> {
    let items = sec.list(key);
    let n = |i: usize| sec.int_list(key).get(i).copied().flatten();
    if items.len() < 4 {
        return None;
    }
    Some((
        items[0].to_string(),
        n(1)? as usize,
        n(2)? as i32,
        n(3)? as i32,
    ))
}

fn pos_key(sec: &Section, key: &str) -> Option<(i32, i32)> {
    let v = sec.int_list(key);
    Some((v.first().copied()?? as i32, v.get(1).copied()?? as i32))
}

struct Loader<'a, 'b> {
    ctx: &'a mut ScreenCtx<'b>,
}

impl Loader<'_, '_> {
    fn pic(&mut self, name: &str) -> Option<Picture> {
        let (w, h) = self.ctx.size;
        let p = load_picture(self.ctx.assets, name, w, h);
        if p.is_none() {
            self.ctx.report(format!("config: picture {name}"));
        }
        p
    }

    fn strip(&mut self, sec: &Section, key: &str) -> Option<(Strip, i32, i32)> {
        let (name, frames, x, y) = pic_key(sec, key)?;
        let s = Strip::split(&self.pic(&name)?, frames)?;
        Some((s, x, y))
    }

    /// Base, hit table and the two marks of a section.
    fn page(&mut self, sec: &Section) -> Page {
        let mut page = Page::default();
        if let Some(p) = sec.get("config base").or_else(|| sec.get("base")) {
            let p = self.pic(p);
            page.base = p;
        }
        if let Some(h) = sec.get("hit table").and_then(|n| self.pic(n)) {
            page.mask = HitMask::from_picture(&h, NONE);
        }
        page.check = sec.get("check mark").and_then(|n| self.pic(n));
        page.radio = sec.get("radio button").and_then(|n| self.pic(n));
        page
    }

    fn mark(&mut self, page: &mut Page, sec: &Section, key: &str, id: u8, m: Mark) {
        if let Some(p) = pos_key(sec, key) {
            page.marks.push((id, m, p));
        }
    }

    fn slider(
        &mut self,
        page: &mut Page,
        sec: &Section,
        prefix: &str,
        param: Param,
        ids: (u8, u8, u8),
    ) {
        let Some((bar, x, y)) = self.strip(sec, &format!("{prefix} bar")) else {
            return;
        };
        let min = self
            .strip(sec, &format!("{prefix} min"))
            .map(|(s, x, y)| (ids.1, s, x, y));
        let max = self
            .strip(sec, &format!("{prefix} max"))
            .map(|(s, x, y)| (ids.2, s, x, y));
        page.sliders.push(Slider {
            param,
            bar_id: ids.0,
            bar,
            x,
            y,
            min,
            max,
        });
    }

    fn button(&mut self, page: &mut Page, sec: &Section, key: &str, id: u8, role: Role) {
        if let Some((strip, x, y)) = self.strip(sec, key) {
            page.btns.push(Btn {
                id,
                role,
                strip,
                x,
                y,
            });
        }
    }
}

impl ClassicConfig {
    /// Builds the screen from `[config screen]`. `None` when the cfg has no
    /// `config base`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<ClassicConfig> {
        let cfg = ctx.cfg?.clone();
        let sec = cfg.section("config screen")?;
        sec.get("config base")?;
        let size = ctx.size;
        let mut l = Loader { ctx };
        let mut main = l.page(sec);
        let marks = [
            ("screen mode", 0, Mark::Full),
            ("square mode", 1, Mark::Square),
            ("all effect", 2, Mark::AllEffect),
            ("cease skip", 5, Mark::Cease),
            ("enable skip unread", 6, Mark::Unread),
        ];
        for (k, id, m) in marks {
            l.mark(&mut main, sec, k, id, m);
        }
        for n in 0..3u8 {
            l.mark(
                &mut main,
                sec,
                &format!("auto select pos{n}"),
                7 + n,
                Mark::Auto(n),
            );
        }
        for n in 0..4u8 {
            l.mark(
                &mut main,
                sec,
                &format!("voice mode pos{n}"),
                40 + n,
                Mark::VoiceMode(n),
            );
        }
        for n in 0..2u8 {
            l.mark(
                &mut main,
                sec,
                &format!("bgm selector pos{n}"),
                80 + n,
                Mark::Bgm(n),
            );
        }
        // `repeat voice` (a single switch) is only used by the original
        // when no `voice mode pos` exists; none of the games checked has it.
        let _ = ID_VOICE_REPEAT;
        l.button(
            &mut main,
            sec,
            "effect detail",
            ID_EFFECT_DETAIL,
            Role::EffectDetail,
        );
        let chars = sec.int("characters").unwrap_or(0).clamp(0, 6) as usize;
        for i in 0..chars {
            l.button(
                &mut main,
                sec,
                &format!("character{i}"),
                10 + i as u8,
                Role::Char(i),
            );
            l.button(
                &mut main,
                sec,
                &format!("character{i} detail"),
                20 + i as u8,
                Role::VoiceDetail(i),
            );
        }
        for (i, p) in [Param::Speed, Param::Auto].into_iter().enumerate() {
            let i8 = i as u8;
            l.slider(
                &mut main,
                sec,
                &format!("speed{i}"),
                p,
                (98 + i8, 44 + 2 * i8, 45 + 2 * i8),
            );
        }
        for i in 0..4u8 {
            l.slider(
                &mut main,
                sec,
                &format!("color{i}"),
                Param::Color(i as usize),
                (100 + i, 48 + 2 * i, 49 + 2 * i),
            );
        }
        // The channel numbers are those of the original's setter (Read): 0 is
        // the master volume, 1 the BGM, 2 the sound effects (`se`, which also
        // sets the volume of the system sounds), 3 the ambience (`bgs`), 4 the
        // voice and 5 the background voice (`bgv`) and 6 the BGM level while
        // a voice plays; the default volumes of the engine use the same
        // numbers for the same keys.
        let vols = [
            Param::Master,
            Param::Bgm,
            Param::Se,
            Param::Bgs,
            Param::Voice,
            Param::Bgv,
            Param::Attenuation,
        ];
        let channels = sec.int("volume channels").unwrap_or(7).clamp(0, 7) as usize;
        for (i, p) in vols.into_iter().enumerate().take(channels) {
            let i8 = i as u8;
            l.slider(
                &mut main,
                sec,
                &format!("volume{i}"),
                p,
                (104 + i8, 56 + 2 * i8, 57 + 2 * i8),
            );
        }
        for (k, id, role) in [
            ("reset button", ID_RESET, Role::Common),
            ("back button", ID_BACK, Role::Common),
            ("title button", ID_TITLE, Role::Common),
            ("exit button", ID_QUIT, Role::Common),
        ] {
            l.button(&mut main, sec, k, id, role);
        }
        let effects = cfg.section("detailed effect setting").map(|s| {
            let mut p = l.page(s);
            for (k, id, e) in [
                ("effect mode", 0, Eff::Wipe),
                ("layer action", 1, Eff::Layer(0)),
                ("cutin", 6, Eff::Cutin),
                ("cutin anime", 7, Eff::CutinAnime),
                ("parts anime", 8, Eff::PartsAnime),
                ("eye anime", 9, Eff::Blink),
                ("x count", 10, Eff::XCount),
                ("hair mode", 12, Eff::Hair),
                ("steam mode", 13, Eff::Steam),
                ("ahe mode", 14, Eff::Ahe),
            ] {
                l.mark(&mut p, s, k, id, Mark::Eff(e));
            }
            // `forced action<n>` counts up while the key exists.
            for n in 0..4u32 {
                l.mark(
                    &mut p,
                    s,
                    &format!("forced action{n}"),
                    2 + n as u8,
                    Mark::Eff(Eff::Layer(n + 1)),
                );
            }
            l.button(&mut p, s, "back button", ID_BACK, Role::Common);
            p
        });
        let voice = cfg.section("detailed sound setting").map(|s| {
            let mut p = l.page(s);
            l.mark(&mut p, s, "voice play", 0, Mark::VoicePlay);
            l.slider(&mut p, s, "volume0", Param::ActorVoice, (100, 2, 3));
            l.slider(&mut p, s, "volume1", Param::ActorBgv, (101, 4, 5));
            l.button(&mut p, s, "back button", ID_BACK, Role::Common);
            p
        });
        Some(ClassicConfig {
            main,
            effects,
            voice,
            mode: Mode::Main,
            hover: Hover::default(),
            press: Press::default(),
            drag: None,
            cfg: Some(cfg),
            size,
        })
    }

    fn page(&self) -> &Page {
        match self.mode {
            Mode::Main => &self.main,
            Mode::Effects => self.effects.as_ref().unwrap_or(&self.main),
            Mode::Voice(_) => self.voice.as_ref().unwrap_or(&self.main),
        }
    }

    fn actor(&self) -> usize {
        match self.mode {
            Mode::Voice(n) => n,
            _ => 0,
        }
    }

    /// The control id under a point.
    fn at(&self, x: i32, y: i32) -> Option<u8> {
        let id = self.page().mask.as_ref()?.value(x, y);
        (id != NONE).then_some(id)
    }

    fn set_slider(&mut self, ctx: &mut ScreenCtx, id: u8, x: i32) {
        let Some(s) = self.page().sliders.iter().find(|s| s.bar_id == id) else {
            return;
        };
        let (p, v) = (s.param, s.value_at(x));
        self.apply(ctx, p, v);
    }

    fn apply(&mut self, ctx: &mut ScreenCtx, p: Param, v: f32) {
        p.set(ctx.options, self.actor(), v);
        if p.is_volume() {
            if let Some(s) = ctx.sound.as_mut() {
                push_volumes(ctx.options, s);
            }
        }
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, id: u8) {
        let actor = self.actor();
        // Look the control up before acting.
        let page = self.page();
        let slider_end = page.sliders.iter().find_map(|s| {
            if s.min.as_ref().is_some_and(|m| m.0 == id) {
                Some((s.param, 0.0))
            } else if s.max.as_ref().is_some_and(|m| m.0 == id) {
                Some((s.param, 1.0))
            } else {
                None
            }
        });
        let mark = page.marks.iter().find(|m| m.0 == id).map(|m| m.1);
        let btn = page.btns.iter().find(|b| b.id == id).map(|b| b.role);
        let effects_off = self.mode == Mode::Main
            && btn == Some(Role::EffectDetail)
            && ctx.options.effects & FX_ALL == 0;
        if effects_off {
            button::play(ctx, SysSound::Cancel);
            return;
        }
        if let Some((p, v)) = slider_end {
            button::play(ctx, SysSound::Done);
            self.apply(ctx, p, v);
            return;
        }
        if let Some(m) = mark {
            button::play(ctx, SysSound::Done);
            m.click(ctx.options, actor);
            if matches!(m, Mark::VoicePlay | Mark::Bgm(_)) {
                if let Some(s) = ctx.sound.as_mut() {
                    push_volumes(ctx.options, s);
                }
            }
            return;
        }
        match (self.mode, id, btn) {
            (Mode::Main, ID_RESET, _) => {
                button::play(ctx, SysSound::Done);
                reset_options_for(ctx.options, self.cfg.as_ref(), true);
                if let Some(s) = ctx.sound.as_mut() {
                    push_volumes(ctx.options, s);
                }
            }
            (Mode::Main, ID_BACK, _) => {
                button::play(ctx, SysSound::Done);
                ctx.close(ScreenResult::Resume);
            }
            (Mode::Main, ID_TITLE, _) => {
                button::play(ctx, SysSound::Done);
                ctx.push(Box::new(Confirm::new(
                    "タイトル画面に戻りますか？",
                    Yes::ResetJump(LABEL_TITLE.to_string()),
                    self.size,
                )));
            }
            (Mode::Main, ID_QUIT, _) => {
                button::play(ctx, SysSound::Done);
                ctx.push(Box::new(Confirm::new(
                    "終了しますか？",
                    Yes::Quit,
                    self.size,
                )));
            }
            (_, ID_BACK, _) => {
                button::play(ctx, SysSound::Done);
                self.mode = Mode::Main;
            }
            (Mode::Main, _, Some(Role::Char(n))) => {
                button::play(ctx, SysSound::Done);
                ctx.options.actor_voice_on[n] = !ctx.options.actor_voice_on[n];
                if let Some(s) = ctx.sound.as_mut() {
                    push_volumes(ctx.options, s);
                }
            }
            (Mode::Main, _, Some(Role::VoiceDetail(n))) if self.voice.is_some() => {
                button::play(ctx, SysSound::Done);
                self.mode = Mode::Voice(n);
            }
            (Mode::Main, _, Some(Role::EffectDetail)) if self.effects.is_some() => {
                button::play(ctx, SysSound::Done);
                self.mode = Mode::Effects;
            }
            _ => {}
        }
    }

    fn draw_page(&self, page: &Page, canvas: &mut Canvas, o: &Options) {
        if let Some(b) = &page.base {
            blit(canvas, b, 0, 0, 255);
        }
        let hover = self.hover.current();
        for (_, m, (x, y)) in &page.marks {
            if m.on(o, self.actor()) {
                let pic = if m.radio() { &page.radio } else { &page.check };
                if let Some(p) = pic {
                    blit(canvas, p, *x, *y, 255);
                }
            }
        }
        let frame = |id: u8| usize::from(hover == Some(id as usize));
        for s in &page.sliders {
            let cols = (s.param.get(o, self.actor()) * s.bar.width as f32).round() as u32;
            s.bar.draw_clipped(canvas, s.x, s.y, 0, cols);
            for (id, st, x, y) in s.min.iter().chain(s.max.iter()) {
                st.draw(canvas, *x, *y, frame(*id), 255);
            }
        }
        for b in &page.btns {
            let f = match b.role {
                // Frame 0 is the voice on, frame 1 off.
                Role::Char(n) => usize::from(!o.actor_voice_on[n]),
                Role::EffectDetail if o.effects & FX_ALL == 0 => 0,
                _ => frame(b.id),
            };
            b.strip.draw(canvas, b.x, b.y, f, 255);
        }
    }
}

impl Screen for ClassicConfig {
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
                self.hover.update(ctx, at.map(usize::from));
                if let Some(id) = self.drag {
                    if at == Some(id) {
                        self.set_slider(ctx, id, x);
                    }
                }
            }
            Input::Down(x, y) => {
                let at = self.at(x, y);
                self.hover.update(ctx, at.map(usize::from));
                match at {
                    Some(id) if self.page().sliders.iter().any(|s| s.bar_id == id) => {
                        self.drag = Some(id);
                        self.set_slider(ctx, id, x);
                    }
                    _ => {
                        if let Some(id) = self.press.down(at.map(usize::from)) {
                            self.fire(ctx, id as u8);
                        }
                    }
                }
            }
            Input::Up(..) => {
                self.drag = None;
                self.press.up();
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => self.fire(ctx, ID_BACK),
            // Read: the original takes Escape as a request to close the game
            // window (a yes/no box "quit?"), not as a back key, so the
            // screen leaves it alone.
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        self.draw_page(&self.main, canvas, ctx.options);
        if self.mode != Mode::Main {
            self.draw_page(self.page(), canvas, ctx.options);
        }
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        self.page()
            .btns
            .iter()
            .map(|b| {
                (
                    b.x + b.strip.width as i32 / 2,
                    b.y + b.strip.height as i32 / 2,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{pic_solid, strip_pic, vm_after, Rig};

    const CFG: &str = "[config screen]\n\
        config base = base\nhit table = hit\ncheck mark = chk\nradio button = rad\n\
        screen mode = 10, 10\nvoice mode pos0 = 10, 20\nvoice mode pos1 = 10, 20 + 10 * 1\n\
        effect detail = ed, 2, 60, 10\n\
        characters = 1\ncharacter0 = ch, 2, 100, 10\ncharacter0 detail = vd, 2, 100, 30\n\
        speed0 bar = bar, 1, 20, 50\n\
        reset button = rb, 2, 0, 90\nback button = bb, 2, 30, 90\n\
        title button = tb, 2, 60, 90\n\
        [detailed effect setting]\nbase = dbase\nhit table = dhit\ncheck mark = chk\n\
        cutin = 10, 10\nback button = bb, 2, 80, 80\n\
        [detailed sound setting]\nbase = sbase\nhit table = shit\ncheck mark = chk\n\
        voice play = 10, 10\nvolume0 bar = bar, 1, 10, 40\nback button = bb, 2, 80, 80\n";

    /// A hit table of 120x100 with rectangles of ids.
    fn hit(rects: &[(u8, i32, i32, i32, i32)]) -> Picture {
        let mut p = pic_solid(120, 100, [NONE, 0, 0, 255]);
        let part = &mut p.parts[0];
        for &(id, x, y, w, h) in rects {
            for yy in y..y + h {
                for xx in x..x + w {
                    part.rgba[(yy as usize * 120 + xx as usize) * 4] = id;
                }
            }
        }
        p
    }

    fn px(c: &Canvas, x: usize, y: usize) -> [u8; 3] {
        let o = (y * c.width as usize + x) * 4;
        [c.rgba[o], c.rgba[o + 1], c.rgba[o + 2]]
    }

    fn rig() -> Rig {
        let vm = vm_after(&[], &[]);
        let mut r = Rig::new(vm, CFG, (120, 100));
        let a = &mut r.assets;
        a.add("base", pic_solid(120, 100, [9, 9, 9, 255]));
        a.add("chk", pic_solid(4, 4, [255, 0, 0, 255]));
        a.add("rad", pic_solid(4, 4, [0, 255, 0, 255]));
        for n in ["ed", "ch", "vd", "rb", "bb", "tb"] {
            a.add(n, strip_pic(20, 10, 2));
        }
        a.add("bar", pic_solid(51, 6, [0, 0, 255, 255]));
        a.add(
            "hit",
            hit(&[
                (0, 10, 10, 8, 8),
                (40, 10, 20, 8, 8),
                (41, 10, 30, 8, 8),
                (3, 60, 10, 20, 10),
                (10, 100, 10, 10, 10),
                (20, 100, 30, 10, 10),
                (98, 20, 50, 51, 6),
                (124, 0, 90, 20, 10),
                (125, 30, 90, 20, 10),
                (126, 60, 90, 20, 10),
            ]),
        );
        for n in ["dbase", "sbase"] {
            a.add(n, pic_solid(120, 100, [50, 50, 50, 255]));
        }
        a.add("dhit", hit(&[(6, 10, 10, 8, 8), (125, 80, 80, 20, 10)]));
        a.add(
            "shit",
            hit(&[
                (0, 10, 10, 8, 8),
                (100, 10, 40, 51, 6),
                (125, 80, 80, 20, 10),
            ]),
        );
        r
    }

    fn click(s: &mut ClassicConfig, r: &mut Rig, x: i32, y: i32) {
        let mut ctx = r.ctx();
        s.input(&mut ctx, Input::Down(x, y));
        s.input(&mut ctx, Input::Up(x, y));
    }

    fn open(r: &mut Rig) -> ClassicConfig {
        ClassicConfig::open(&mut r.ctx()).unwrap()
    }

    #[test]
    fn effect_switches_flip_their_own_bits() {
        let mut o = Options::from_config(&crate::session::Config::default());
        o.effects = 0x8000_0097;
        o.layer_actions = u32::MAX;
        // A layer action flips only its own bit.
        Eff::Layer(0).toggle(&mut o);
        assert_eq!(o.layer_actions, u32::MAX - 1);
        Eff::Layer(3).toggle(&mut o);
        assert_eq!(o.layer_actions, u32::MAX - 1 - 8);
        assert!(!Eff::Layer(0).on(&o) && Eff::Layer(1).on(&o));
        // The hair switch is a bit of the effect word, off at the start.
        assert!(!Eff::Hair.on(&o));
        Eff::Hair.toggle(&mut o);
        assert_eq!(o.effects, 0x8000_00B7);
        // Without the master switch the others show off, hair and ahe not.
        o.effects &= !FX_ALL;
        assert!(Eff::Hair.on(&o) && !Eff::Blink.on(&o) && !Eff::Layer(1).on(&o));
        // The wipe switch turns on when the master switch is off.
        o.wipe = false;
        Eff::Wipe.toggle(&mut o);
        assert!(o.wipe);
    }

    #[test]
    fn marks_and_radio_follow_the_options() {
        let mut r = rig();
        let mut s = open(&mut r);
        click(&mut s, &mut r, 12, 12);
        assert!(r.options.full_screen);
        click(&mut s, &mut r, 12, 32);
        assert_eq!(r.options.voice_mode, 1);
        click(&mut s, &mut r, 12, 22);
        assert_eq!(r.options.voice_mode, 0);
        // The mark of the radio is drawn at the cfg position.
        let mut c = Canvas::new(120, 100);
        s.draw_page(&s.main, &mut c, &r.options);
        assert!(px(&c, 10, 20)[1] > 240 && px(&c, 10, 20)[0] < 10);
        assert!(px(&c, 10, 30)[1] < 20);
        assert!(px(&c, 10, 10)[0] > 240 && px(&c, 10, 10)[1] < 10);
    }

    #[test]
    fn slider_uses_bar_position_and_width() {
        let mut r = rig();
        let mut s = open(&mut r);
        click(&mut s, &mut r, 45, 52);
        // (45 - 20) / 50 = 0.5, stored inverted for the text speed.
        assert!((r.options.text_speed - 0.5).abs() < 1e-6);
        click(&mut s, &mut r, 70, 52);
        assert!(r.options.text_speed.abs() < 1e-6);
    }

    #[test]
    fn a_sub_screen_picture_keeps_its_own_alpha() {
        let mut r = rig();
        r.assets.add("dbase", pic_solid(120, 100, [0, 0, 0, 128]));
        let mut s = open(&mut r);
        let mut before = Canvas::new(120, 100);
        s.draw_page(&s.main, &mut before, &r.options);
        r.options.effects = u32::MAX;
        click(&mut s, &mut r, 62, 12);
        assert_eq!(s.mode, Mode::Effects);
        let mut after = Canvas::new(120, 100);
        s.draw_page(&s.main, &mut after, &r.options);
        s.draw_page(s.page(), &mut after, &r.options);
        // Read: the picture is blended by its own alpha plane, not keyed
        // by the colour of its first pixel: the corner is the page seen
        // through a half-black veil.
        let at = |c: &Canvas| c.rgba[(95 * 120 + 115) * 4..][..3].to_vec();
        let (b, a) = (at(&before), at(&after));
        assert!(b[0] > 0, "the page is not black there");
        assert_eq!(a[0], ((u32::from(b[0]) * 128) >> 8) as u8);
    }

    #[test]
    fn character_switch_and_sub_screens() {
        let mut r = rig();
        let mut s = open(&mut r);
        click(&mut s, &mut r, 102, 12);
        assert!(!r.options.actor_voice_on[0]);
        click(&mut s, &mut r, 102, 32);
        assert_eq!(s.mode, Mode::Voice(0));
        click(&mut s, &mut r, 12, 12);
        assert!(r.options.actor_voice_on[0]);
        click(&mut s, &mut r, 30, 42);
        assert!((r.options.actor_voice[0] - 0.4).abs() < 0.03);
        click(&mut s, &mut r, 85, 85);
        assert_eq!(s.mode, Mode::Main);
        // The effect screen opens only while the master switch is on.
        r.options.effects = 0;
        click(&mut s, &mut r, 62, 12);
        assert_eq!(s.mode, Mode::Main);
        r.options.effects = u32::MAX;
        click(&mut s, &mut r, 62, 12);
        assert_eq!(s.mode, Mode::Effects);
        click(&mut s, &mut r, 12, 12);
        assert_eq!(r.options.effects & FX_CUTIN, 0);
        click(&mut s, &mut r, 85, 85);
        assert_eq!(s.mode, Mode::Main);
    }

    #[test]
    fn reset_and_title() {
        let mut r = rig();
        let mut s = open(&mut r);
        r.options.voice_mode = 3;
        click(&mut s, &mut r, 5, 92);
        assert_eq!(r.options.voice_mode, 0);
        let mut ctx = r.ctx();
        s.input(&mut ctx, Input::Down(65, 92));
        s.input(&mut ctx, Input::Up(65, 92));
        assert!(matches!(ctx.take_request(), Some(ScreenStep::Push(_))));
    }

    #[test]
    fn right_click_goes_back_one_level_then_closes() {
        let mut r = rig();
        let mut s = open(&mut r);
        click(&mut s, &mut r, 62, 12);
        assert_eq!(s.mode, Mode::Effects);
        let mut ctx = r.ctx();
        s.input(&mut ctx, Input::RightDown(1, 1));
        assert_eq!(s.mode, Mode::Main);
        assert!(ctx.take_request().is_none());
        s.input(&mut ctx, Input::RightDown(1, 1));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
    }

    #[test]
    fn needs_a_config_base() {
        let mut r = rig();
        r.cfg = Some(GameCfg::parse(b"[config screen]\nextend = x\n").unwrap());
        assert!(ClassicConfig::open(&mut r.ctx()).is_none());
    }
}
