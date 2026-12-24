//! The engine: runs the VM's engine opcodes against the layer list, the
//! clock and the waits.

use crate::actions::{projectile_end, Motion, Named, PartsAnim, PartsCommand, Task, Tasks};
use crate::bustup::{Blink, CrtRand};
use crate::clock::{Rng, SplitMix64};
use crate::compose::{compose_slots_where, Canvas};
use crate::layers::{is_effect_kind, Layers, Slot, State};
use crate::picture::{load_picture, Assets, Picture};
use crate::screens::config::FX_UNDER_HAIR;
use crate::screens::LuaPart;
use crate::screens::{DrawCtx, Input, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::trace::{trace_args, trace_call};
use crate::transition;
use crate::variants::{is_parts, kind_shown, Variants, FX_MASKS};
use crate::windows::{DrawState, Windows};
use bsxx_format::cgdat::CgDat;
use bsxx_format::datadb::DataDb;
use bsxx_format::scenedat::SceneDat;
use bsxx_trace::{Arg, Call};
use bsxx_vm::{opcodes, Choice, Error, Fetched, Vm};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

mod dress;
pub(crate) use dress::{first_part, TallCfg};
mod gaps;
mod hide;
mod lua;
mod map;
mod menu;
mod plainmap;
mod pointer;
mod skip;
mod textinput;
pub use dress::KEY_F7;
pub use map::{UI_MODE_CUSTOM_MAP, UI_MODE_NORMAL};
pub use plainmap::{UI_MODE_PLAIN_MAP, UI_MODE_STATE};

pub type Result<T> = std::result::Result<T, Error>;

/// Most layers a script may make by padding; a larger number is refused.
const MAX_LAYERS: i32 = 1024;

/// Kinds a `image_change` accepts.
const CHANGE_KINDS: [i32; 8] = [2, 3, 0xB, 0xE, 0xF, 0x91, 0xA0, 0xB0];

#[derive(Debug, Clone)]
pub struct Config {
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    /// Virtual milliseconds one frame takes.
    pub frame_ms: u32,
    /// bsxx.cfg [message window] `speed`: the slowest wait per character in
    /// ms. 100 in the game checked.
    pub message_speed: i32,
    /// The auto-advance factor `f` (the user's "click wait" option turned
    /// around; 0.5 by default).
    pub auto_factor: f64,
    /// Hair mode: the hair picture of a character is drawn (default on in
    /// the game; the player can switch it).
    pub hair: bool,
    /// Text added to a body name to get its hair picture. Comes from
    /// bsxx.cfg ([main window] `hair suffix`).
    pub hair_suffix: String,
    /// Frames in the eye strip of a face. Comes from bsxx.cfg ([bustup
    /// setting] `eye pattern`, read when the session starts; 6 when the key is
    /// missing).
    pub eye_frames: u32,
    /// Number of outfit stages (0 to this minus 1). Comes from bsxx.cfg
    /// ([bustup setting] `max strip`, read when the session starts: 0 means 6,
    /// above 9 is 9).
    pub outfit_stages: u32,
    /// Virtual milliseconds between two steps of the view. The original
    /// steps the view once per drawn frame, but works out each step from
    /// the clock (Read), so the step only sets how smooth the movement is.
    /// Read: the original has no frame limit (the main loop sleeps 1 ms
    /// between frames and draws with plain GDI, no vertical sync), so 16 is
    /// a choice of the runtime, not a value of the original.
    pub view_step_ms: u32,
    /// The faces that draw the text, first choice first (the game names a
    /// face of the system, which the runtime does not have): each character
    /// comes from the first face that has it. Without any only the game's
    /// own font file draws, which holds private-use characters.
    pub font: Vec<crate::windows::text::FontFile>,
    /// The user's message speed factor: a glyph is shown every
    /// `round(speed * factor)` ms; 0 shows all text at once. The default is
    /// 0.5, as the original's reset sets it (Read).
    pub text_speed: f32,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            width: 800,
            height: 600,
            seed: 0,
            frame_ms: 1,
            message_speed: 100,
            auto_factor: 0.5,
            hair: true,
            hair_suffix: "_hair".to_string(),
            eye_frames: 6,
            outfit_stages: 7,
            view_step_ms: 16,
            font: Vec::new(),
            text_speed: 0.5,
        }
    }
}

/// What the player can change in the game's options. They start from the
/// defaults of [`Config`] and screens may write them.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// A glyph is shown every `round(message_speed * text_speed)` ms; 0
    /// shows all text at once.
    pub text_speed: f32,
    pub auto_factor: f64,
    /// Volumes from 0 to 1.
    pub master_volume: f32,
    pub bgm_volume: f32,
    pub se_volume: f32,
    pub voice_volume: f32,
    /// Volume of the background sounds and of the background voices.
    pub bgs_volume: f32,
    pub bgv_volume: f32,
    /// What the BGM is multiplied by while a voice plays.
    pub attenuated_bgm: f32,
    /// The effect switches, bits of `screens::config::FX_*`.
    pub effects: u32,
    /// One bit per layer action kind; set means on.
    pub layer_actions: u32,
    /// Screen change effects (only in effect while `FX_ALL` is set).
    pub wipe: bool,
    pub full_screen: bool,
    /// Stop skipping at choices and unread text.
    pub cease_skip: bool,
    pub skip_unread: bool,
    /// The BGM set (0 normal, 1 alternative) and the voice mode (0 to 3).
    pub bgm_selector: u8,
    pub voice_mode: u8,
    /// Message window background: red, green, blue, alpha.
    pub window_color: [u8; 4],
    /// Per-actor voice switch and volumes (six slots).
    pub actor_voice_on: [bool; 6],
    pub actor_voice: [f32; 6],
    pub actor_bgv: [f32; 6],
    /// The hold switch of each window (message, game, information, extra):
    /// off lets the window hide by itself. Read: on when a window is made.
    pub hold: [bool; 4],
    /// Named on/off options (a screen picks its own names).
    pub flags: BTreeMap<String, bool>,
    /// Folder of the save files (`common.dat`, `no000`...). Saving and
    /// loading slots from a screen needs it; without it they do nothing.
    pub save_dir: Option<std::path::PathBuf>,
    /// Unix time to stamp saves with; the system clock when `None`.
    pub save_time: Option<i64>,
    /// Seconds east of UTC for the date and time of a save; the system's local time zone when `None`.
    pub utc_offset: Option<i32>,
    /// The CG seen flags, one byte per name of `cg.dat`: read from the
    /// common file, set as the game loads pictures and written back. The
    /// museum shows what they unlock.
    pub cg_seen: Vec<u8>,
    /// The scene seen flags, one byte per line of `scene.dat`.
    pub scene_seen: Vec<u8>,
    /// What the museum remembers between visits.
    pub museum: crate::screens::museum::MuseumMemory,
    /// The costume tables and the dress stage (kept in saves; the dress
    /// screen edits them).
    pub dress: crate::dress::DressState,
    /// How long a movie (`system "op"`, `staffroll`) holds the script when
    /// there is no player, in ms. 0 ends it at once.
    pub movie_ms: u64,
    /// What `\A` and `\B` stand for in message text and speaker names
    /// (from `bsxx.ini`).
    pub hero: crate::names::HeroNames,
}

impl Options {
    pub fn from_config(c: &Config) -> Options {
        Options {
            text_speed: c.text_speed,
            auto_factor: c.auto_factor,
            master_volume: 1.0,
            bgm_volume: 1.0,
            se_volume: 1.0,
            voice_volume: 1.0,
            bgs_volume: 1.0,
            bgv_volume: 1.0,
            attenuated_bgm: 1.0,
            effects: u32::MAX,
            layer_actions: u32::MAX,
            wipe: true,
            full_screen: false,
            cease_skip: false,
            skip_unread: false,
            bgm_selector: 0,
            voice_mode: 0,
            window_color: [0, 0, 0, 0x80],
            actor_voice_on: [true; 6],
            actor_voice: [1.0; 6],
            actor_bgv: [1.0; 6],
            hold: [true; 4],
            flags: BTreeMap::new(),
            save_dir: None,
            save_time: None,
            utc_offset: None,
            cg_seen: Vec::new(),
            scene_seen: Vec::new(),
            museum: Default::default(),
            dress: crate::dress::DressState::default(),
            movie_ms: 0,
            hero: Default::default(),
        }
    }
}

/// What the engine is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    None,
    /// A message, until a click (or the auto deadline).
    Message,
    Select,
    /// Until the virtual clock reaches the deadline.
    Timer(u64),
    /// A movie that plays until the deadline; a click or a key stops it
    /// (Read: the engine's input handler stops a playing movie first).
    Movie(u64),
    /// Until layer actions and the view movement are done.
    Effects,
    /// Until a left click on a button of the custom map phase.
    Map,
    /// The gauge animation of the extra window runs until the deadline and
    /// the layer actions and the view movement are done; a click does not
    /// end it (Read: `system "desire"`).
    Gauge(u64),
    /// Until a click.
    Forever,
}

/// Something the engine did that a caller (a window, a sound device, a test)
/// may want to see.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Sound {
        opcode: u8,
        name: &'static str,
        args: Vec<Arg>,
    },
    System(String),
    /// An achievement was unlocked for the first time (`実績解除 IDnn`): its
    /// id and the name its database gives it (empty without one).
    Achievement {
        id: String,
        name: String,
    },
    System2(String),
    Lua(String),
    CgSeen(String),
    SceneMark(i32),
    Message {
        name: Option<String>,
        text: String,
    },
    /// The registered choices: number and text.
    Select(Vec<(i32, String)>),
    Quit,
    Reset,
    /// Something the runtime does not do yet; sent once per distinct text.
    Unsupported(String),
}

/// Runs the named engine commands of opcode 0x37.
pub trait Host {
    /// Returns whether the command was handled.
    fn system(&mut self, cmd: &str, rng: &mut dyn Rng) -> bool {
        let _ = (cmd, rng);
        false
    }
}

/// Why [`Session::run_until_blocked`] returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Message,
    Select,
    Forever,
    /// The custom map phase waits for a click on an icon ([`Session::input`]).
    Map,
    /// A screen is open; it takes input ([`Session::input`], or
    /// [`Session::click`] for one click in the middle of the screen).
    Screen,
    Quit,
    Time,
}

struct Transition {
    id: i32,
    start_ms: u64,
    dur_ms: f64,
    /// Progress, 0 to 255.
    p: i32,
    old: Canvas,
    new: Canvas,
    rule: Option<Canvas>,
    /// What the transition shows now. It lives for the whole transition:
    /// it starts as the old picture and each step is drawn into it, as the
    /// original draws into the display buffer (some kernels build on what
    /// is already there).
    out: Canvas,
    /// The step still has to be drawn.
    dirty: bool,
}

/// The view offset, which moves every layer when the screen is drawn.
#[derive(Debug, Clone, Copy, Default)]
struct View {
    cur: (i32, i32),
    target: (i32, i32),
    start_ms: u64,
    dur_ms: f64,
    /// Shake: 0 none, 1 sideways, 2 up and down, 3 both.
    shake: u8,
    shake_start_ms: u64,
    shake_dur_ms: f64,
    /// What the last step of the shake added to `cur`.
    shake_added: (i32, i32),
    /// The clock value of the next step.
    next_step_ms: u64,
}

impl View {
    /// The view has arrived (a running shake does not count).
    fn settled(&self) -> bool {
        (
            self.cur.0.wrapping_sub(self.shake_added.0),
            self.cur.1.wrapping_sub(self.shake_added.1),
        ) == self.target
    }

    fn busy(&self) -> bool {
        !self.settled() || self.shake != 0
    }
}

/// A flash (opcode 0x2B): the screen is a plain colour for 50 ms, then the
/// scene for 50 ms, `count` times, and the engine does nothing else.
struct Flash {
    start_ms: u64,
    count: u32,
    rgb: [u8; 3],
}

impl Flash {
    fn end_ms(&self) -> u64 {
        self.start_ms + self.count as u64 * 100
    }
}

/// The lists the seen flags belong to; `None` when the game has no usable
/// file.
pub(crate) struct SeenLists {
    cg: Option<CgDat>,
    scenes: Option<SceneDat>,
}

/// Whether loading a picture of this layer kind marks it as seen (Read:
/// backgrounds and the overlay kinds; not character pictures, centred
/// pictures or buttons).
fn marks_cg(kind: u32) -> bool {
    matches!(kind, 1 | 2 | 0xB | 0xF..=0x12 | 0x81 | 0x91)
}

pub struct Session {
    pub vm: Vm,
    pub layers: Layers,
    pub tasks: Tasks,
    pub config: Config,
    /// Virtual clock.
    pub now_ms: u64,
    pub wait: Wait,
    pub windows: [bool; 4],
    pub skip: bool,
    pub auto: bool,
    /// The action level the script set with `ActionType` (0 at the start and
    /// after every commit).
    pub action_level: u32,
    /// The last message shown: name and text.
    pub message: Option<(Option<String>, String)>,
    /// How often each choice number was picked.
    pub picks: BTreeMap<i32, u32>,
    pub events: Vec<Event>,
    /// Unsupported things seen, with how often.
    pub unsupported: BTreeMap<String, u32>,
    /// Keep a trace call for every fetch.
    pub trace: bool,
    /// The player's options.
    pub options: Options,
    assets: Box<dyn Assets>,
    rng: Box<dyn Rng>,
    host: Option<Box<dyn Host>>,
    display: Canvas,
    /// The layer list as of the last commit; the view redraws from it.
    committed: Vec<Slot>,
    /// Ids of the slots of the last commit (drawn ones and screen effects);
    /// they are the ones an animation shows.
    committed_ids: BTreeSet<u64>,
    /// The effect switches the scene was last drawn with.
    shown_effects: u32,
    /// An animation changed a committed slot since the last commit: the
    /// screen is composed from the live layer list, not the snapshot.
    live: bool,
    /// The auxiliary buffer of the original: the last rule picture, or the
    /// colour of the last flash. Transition 0x19 reads it.
    aux: Option<Canvas>,
    flash: Option<Flash>,
    transition: Option<Transition>,
    view: View,
    ui: Option<Windows>,
    choices: Vec<Choice>,
    crt: CrtRand,
    /// The picture names `random bg` picks from (see `session/gaps.rs`);
    /// made on first use.
    bg_list: Option<Vec<String>>,
    /// `cg.dat` and `scene.dat`, read once, for marking what was seen.
    seen_lists: Option<Rc<SeenLists>>,
    /// Skip and auto as `store flags` left them.
    flags_stored: (bool, bool),
    /// The `sync` group: how many messages it has and how many are still
    /// to come after the next one. 0 and 0 without one.
    pub(crate) sync: (u8, i32),
    /// The voice pan of `pan`: the characters' two digits, and -1 for left
    /// or 1 for right.
    pub(crate) pans: Vec<([u16; 2], f32)>,
    /// The achievements unlocked by `実績解除`, in order.
    achievements: Vec<String>,
    /// The ids of the achievement database's entries in file order.
    achievement_order: Option<Vec<String>>,
    /// The game's data tables (2012 engine); empty without them.
    pub(crate) db: DataDb,
    auto_deadline: Option<u64>,
    /// How long the current message waits in auto mode, in ms.
    auto_wait: u64,
    calls: Vec<Call>,
    quit: bool,
    sound: Option<SoundSide>,
    /// The game's `bsxx.cfg`, when it has one.
    game_cfg: Option<bsxx_format::cfg::Config>,
    /// The notice windows, when the game has them.
    notices: Option<crate::notice::Notices>,
    /// Open screens, the top one last.
    screens: Vec<Box<dyn Screen>>,
    /// A scene replay of the museum that is running.
    pub(crate) replay: Option<Replay>,
    /// What a loaded save held that the runtime has no state for.
    pub(crate) saves: crate::saves::SaveRest,
    /// The custom map phase, while it runs.
    map: Option<map::MapPhase>,
    /// The plain map phase, while it runs.
    pmap: Option<plainmap::PlainMap>,
    /// Button objects (layer kind 0xA0) by slot id.
    buttons: BTreeMap<u64, map::Button>,
    /// The pointer in screen pixels, -1 when unknown.
    pointer: (i32, i32),
    /// The game menu's buttons.
    menu: menu::MenuState,
    sk: skip::SkipState,
    /// The windows are hidden until the next click.
    ui_hidden: bool,
    /// The scene chart of 館, when the game has `chart.db`.
    pub(crate) chart: Option<crate::chart::ChartState>,
    /// The camera positions of `[main window] camera pos db` by picture
    /// name; the view's look-at mode reads it (empty without the key).
    camera_db: BTreeMap<String, (i32, i32)>,
    /// The colour adjustment of the character pictures.
    pub(crate) colour: crate::tint::ColourState,
    /// The movie that plays, and what opens one (see `session/gaps.rs`).
    pub(crate) movie: Option<crate::movie::Playing>,
    pub(crate) movie_loader: Option<crate::movie::MovieLoader>,
    /// The Lua scripts of the 2012 engine.
    lua: lua::LuaSide,
}

/// A scene replay: the script runs from the label of a scene while the
/// screens that were open are put aside.
pub(crate) struct Replay {
    /// Labels of the scenes still to play after this one.
    pub(crate) queue: std::collections::VecDeque<String>,
    /// The screens under the museum (the title, if the museum came from it).
    pub(crate) below: Vec<Box<dyn Screen>>,
}

/// The optional sound side: the sound state, and what it mixed so far.
struct SoundSide {
    sound: bsxx_audio::Sound,
    /// Mixed stereo 16-bit samples, kept only when capture is on.
    capture: Option<Vec<i16>>,
}

/// The auto-advance wait in ms for a text of `len` UTF-16 units.
pub fn auto_wait_ms(len: usize, speed: i32, factor: f64, voice_ms: u64) -> u64 {
    let text = (len as f64 * (speed as f64 * factor + 1.0))
        .floor()
        .max(0.0) as u64;
    text.max(voice_ms)
}

/// The key of a character layer: `bu` and characters 2 and 3 of the name.
fn bustup_key(name: &str) -> String {
    let mut key = String::from("bu");
    key.extend(name.chars().skip(2).take(2));
    key
}

fn vm_error(what: impl std::fmt::Display) -> Error {
    Error::Format(what.to_string())
}

impl Session {
    pub fn new(vm: Vm, mut assets: Box<dyn Assets>, mut config: Config) -> Session {
        let tasks = Tasks {
            screen_h: config.height as i32,
            ..Tasks::default()
        };
        let game_cfg = assets
            .file("bsxx.cfg")
            .and_then(|b| bsxx_format::cfg::Config::parse(&b).ok());
        let loaded = Windows::load(
            assets.as_mut(),
            (config.width, config.height),
            std::mem::take(&mut config.font),
        );
        let (ui, notes) = match loaded {
            Some((w, n)) => (Some(w), n),
            None => (None, Vec::new()),
        };
        let mut s = Session {
            vm,
            layers: Layers::new(),
            tasks,
            now_ms: 0,
            wait: Wait::None,
            windows: [false; 4],
            skip: false,
            action_level: 0,
            auto: false,
            message: None,
            picks: BTreeMap::new(),
            events: Vec::new(),
            unsupported: BTreeMap::new(),
            trace: false,
            options: Options::from_config(&config),
            assets,
            rng: Box::new(SplitMix64::new(config.seed)),
            host: None,
            display: Canvas::new(config.width, config.height),
            committed: Vec::new(),
            committed_ids: BTreeSet::new(),
            shown_effects: 0,
            live: false,
            aux: None,
            flash: None,
            transition: None,
            view: View::default(),
            ui,
            choices: Vec::new(),
            crt: CrtRand::default(),
            bg_list: None,
            seen_lists: None,
            flags_stored: (false, false),
            sync: (0, 0),
            pans: Vec::new(),
            achievements: Vec::new(),
            notices: None,
            achievement_order: None,
            db: DataDb::default(),
            auto_deadline: None,
            auto_wait: 0,
            calls: Vec::new(),
            quit: false,
            sound: None,
            game_cfg,
            screens: Vec::new(),
            replay: None,
            saves: Default::default(),
            map: None,
            pmap: None,
            buttons: BTreeMap::new(),
            pointer: (-1, -1),
            menu: Default::default(),
            sk: Default::default(),
            ui_hidden: false,
            chart: None,
            camera_db: BTreeMap::new(),
            colour: Default::default(),
            movie: None,
            movie_loader: crate::movie::default_loader(),
            lua: Default::default(),
            config,
        };
        s.chart = s.load_chart();
        s.camera_db = s.load_camera_db();
        let ini = s.assets.file("bsxx.ini");
        s.options.hero = crate::names::HeroNames::from_ini(ini.as_deref());
        if ini.is_none() {
            // A disc: the launcher would write the file with these names.
            if let Some((given, family)) = s
                .assets
                .file("startup.exe")
                .and_then(|d| bsxx_format::ini::launcher_names(&d))
            {
                s.options.hero.given = given;
                s.options.hero.family = family;
            }
        }
        s.options.dress = crate::dress::DressState::from_cfg(s.game_cfg.as_ref());
        let (eyes, stages) = crate::bustup::cfg_counts(s.game_cfg.as_ref());
        s.config.eye_frames = eyes.unwrap_or(s.config.eye_frames);
        s.config.outfit_stages = stages.unwrap_or(s.config.outfit_stages);
        if s.game_cfg.is_some() {
            s.config.hair_suffix = crate::bustup::hair_suffix(s.game_cfg.as_ref());
        }
        if let Some(c) = &s.game_cfg {
            crate::screens::config::default_volumes(&mut s.options, c);
            crate::screens::config::default_window_color(&mut s.options, c);
            // The classic config screen is the one with a base picture.
            let classic = c
                .section("config screen")
                .is_some_and(|s| s.get("config base").is_some());
            s.options.effects = crate::screens::config::default_effects(Some(c), classic);
        }
        for n in notes {
            s.report(n);
        }
        s.load_achievement_ids();
        s.load_data_db();
        s.notices = s
            .game_cfg
            .as_ref()
            .and_then(|c| crate::notice::Notices::load(c, s.assets.as_mut(), s.config.width));
        s.start_lua();
        s
    }

    /// Empties the screen state for a load: layers, running actions, the
    /// wait, the message and any transition or flash.
    pub(crate) fn clear_scene(&mut self) {
        self.tasks.clear();
        self.layers.clear();
        self.colour = Default::default();
        self.wait = Wait::None;
        self.message = None;
        self.transition = None;
        self.flash = None;
        self.auto_deadline = None;
        self.choices.clear();
        self.map = None;
        self.pmap = None;
        self.buttons.clear();
        self.lua.held = false;
        if let Some(ui) = &mut self.ui {
            ui.clear_message();
            ui.clear_select();
        }
    }

    pub(crate) fn game_cfg(&self) -> Option<&bsxx_format::cfg::Config> {
        self.game_cfg.as_ref()
    }

    pub fn set_host(&mut self, host: Box<dyn Host>) {
        self.host = Some(host);
    }

    /// Gives the session a sound side. The sound opcodes then drive it as
    /// well as being reported as events, and `frame` moves its clock with
    /// the virtual clock (no wall clock is read). Without it nothing changes.
    pub fn set_sound(&mut self, sound: bsxx_audio::Sound) {
        let mut side = SoundSide {
            sound,
            capture: None,
        };
        // The clock of the sound side starts at the session's own.
        self.sound_catch_up(&mut side);
        crate::screens::config::push_volumes(&self.options, &mut side.sound);
        side.sound.set_bgm_map(self.bgm_select_map());
        self.sound = Some(side);
    }

    pub fn sound(&self) -> Option<&bsxx_audio::Sound> {
        self.sound.as_ref().map(|s| &s.sound)
    }

    pub fn sound_mut(&mut self) -> Option<&mut bsxx_audio::Sound> {
        self.sound.as_mut().map(|s| &mut s.sound)
    }

    /// Starts or stops keeping the mixed audio (stereo, 16-bit). Starting
    /// clears what was kept. Does nothing without a sound side.
    pub fn capture_audio(&mut self, on: bool) {
        if let Some(s) = &mut self.sound {
            s.capture = on.then(Vec::new);
        }
    }

    /// Takes the audio kept so far: interleaved stereo samples at the
    /// mixer's rate.
    pub fn take_audio(&mut self) -> Vec<i16> {
        self.sound
            .as_mut()
            .and_then(|s| s.capture.as_mut())
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Renders the sound side up to the virtual clock. The mixer frame
    /// count follows `now_ms` exactly, so a jump of the clock is mixed too.
    fn sound_catch_up(&self, side: &mut SoundSide) {
        let rate = u64::from(side.sound.mixer().rate());
        let target = rate * self.now_ms / 1000;
        let mut buf = vec![0.0f32; 2 * 4096];
        loop {
            let at = side.sound.mixer().frame();
            if at >= target {
                break;
            }
            let n = (target - at).min(4096) as usize;
            side.sound.render(&mut buf[..n * 2]);
            if let Some(c) = &mut side.capture {
                c.extend(
                    buf[..n * 2]
                        .iter()
                        .map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16),
                );
            }
        }
    }

    fn sound_sync(&mut self) {
        if let Some(mut side) = self.sound.take() {
            self.sound_catch_up(&mut side);
            self.sound = Some(side);
        }
    }

    /// Plays a voice for the current message by name and lets it hold the
    /// auto wait (the longer of the text time and the voice length; zero
    /// while skipping). The session starts the voices a message lists by
    /// itself; this is for a host that wants another one. Returns whether
    /// the file was found.
    pub fn play_message_voice(&mut self, name: &str, speaker: Option<usize>) -> bool {
        let Some(side) = &mut self.sound else {
            return false;
        };
        let voice_ms = side.sound.voice_length_ms(name).map_or(0, u64::from);
        let found = side.sound.voice_play(name, speaker);
        self.menu.voice = vec![name.to_string()];
        let _ = speaker;
        if let Some((_, text)) = &self.message {
            let old = self.auto_wait;
            let new = self.auto_wait_ms(&text.clone(), voice_ms);
            self.auto_wait = new;
            if let Some(d) = &mut self.auto_deadline {
                *d = (*d + new).saturating_sub(old);
            }
        }
        found
    }

    /// Calls the sound side for a sound opcode.
    fn sound_opcode(&mut self, opcode: u8, args: &[Arg]) {
        let skip = self.skip;
        let Some(side) = &mut self.sound else {
            return;
        };
        let snd = &mut side.sound;
        let text = |i: usize| match args.get(i) {
            Some(Arg::Str(s)) => Some(s.as_str()),
            _ => None,
        };
        let int = |i: usize| match args.get(i) {
            Some(Arg::Int(v)) => *v as i32,
            _ => 0,
        };
        match opcode {
            0x2C => {
                if let Some(n) = text(1) {
                    snd.bgm_play(int(0), n);
                }
            }
            0x2D => snd.bgm_stop(int(0)),
            0x2E => {
                if let Some(n) = text(0) {
                    snd.loop_se_start(n);
                }
            }
            0x2F => snd.loop_se_stop(text(0)),
            // Read: the second value the engine keeps with the name is the
            // name's first two characters (its map key), not an operand.
            0x30 => {
                if let Some(n) = text(0) {
                    snd.loop_voice_start(n, bsxx_audio::Sound::voice_prefix(n), None);
                }
            }
            0x31 => snd.loop_voice_stop(text(0)),
            // Read: the engine plays it only while its skip bit (the one the
            // skip key sets and "clear skip" resets) is off.
            0x32 => {
                if let (false, Some(n)) = (skip, text(0)) {
                    snd.sound_play(n, int(1));
                }
            }
            // 0x3E only logs in the sound side and has no plain operands.
            _ => {}
        }
    }

    /// Replaces the random number source.
    pub fn set_rng(&mut self, rng: Box<dyn Rng>) {
        self.rng = rng;
    }

    pub fn has_quit(&self) -> bool {
        self.quit
    }

    /// The window was asked to close (its close button): the same "quit?"
    /// box as Escape, over whatever is shown (Read: the close request is
    /// the same message the Escape key sends). The host exits only when
    /// [`Session::has_quit`] says so.
    pub fn close_requested(&mut self) {
        self.input(Input::Key(crate::screens::KeyCode::Escape));
    }

    /// Whether the settings ask for the full-screen mode (the config
    /// screen's screen mode switch). The host applies it to its window.
    pub fn fullscreen(&self) -> bool {
        self.options.full_screen
    }

    /// The host changed the window mode by itself (Alt+Enter, F11): the
    /// setting follows, so the config screen shows it.
    pub fn set_fullscreen(&mut self, on: bool) {
        self.options.full_screen = on;
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn take_trace(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.calls)
    }

    /// The view offset now (what is added to every layer position).
    pub fn view_offset(&self) -> (i32, i32) {
        self.view.cur
    }

    /// Whether a flash is running.
    pub fn flashing(&self) -> bool {
        self.flash.is_some()
    }

    /// Whether a transition is running.
    pub fn transitioning(&self) -> bool {
        self.transition.is_some()
    }

    pub(crate) fn report(&mut self, text: impl Into<String>) {
        let text = text.into();
        let n = self.unsupported.entry(text.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            self.events.push(Event::Unsupported(text));
        }
    }

    // ---- the screen ----

    /// What is shown now (the display, or the step of a running
    /// transition), without a flash.
    fn current_display(&self) -> Canvas {
        match &self.transition {
            None if self.live && !self.lua.held => self.compose_committed(Some(&self.display)),
            None => self.display.clone(),
            Some(t) => t.out.clone(),
        }
    }

    /// The screen as it looks now: the scene with the windows that are on
    /// drawn over it. A flash replaces everything with its colour during
    /// the "on" halves.
    pub fn snapshot(&self) -> Canvas {
        if let Some(c) = self.movie_canvas() {
            return c;
        }
        let mut c = self.shown();
        // The notice windows go on last, over a flash too (Read).
        if let Some(n) = &self.notices {
            n.draw(&mut c);
        }
        c
    }

    /// The scene, the windows and the screens, or the colour of a flash.
    fn shown(&self) -> Canvas {
        if let Some(f) = &self.flash {
            if (self.now_ms.saturating_sub(f.start_ms)) % 100 < 50 {
                let mut c = Canvas::new(self.config.width, self.config.height);
                for px in c.rgba.chunks_exact_mut(4) {
                    px.copy_from_slice(&[f.rgb[0], f.rgb[1], f.rgb[2], 255]);
                }
                return c;
            }
        }
        let dress_open = self.screens.last().is_some_and(|s| s.name() == "dress");
        if dress_open && self.options.dress.hide_bustups {
            return self.draw_over(self.scene_without_bustups());
        }
        self.draw_over(self.snapshot_scene())
    }

    /// The committed scene without the character pictures (the dress screen
    /// hides them while one character is selected).
    fn scene_without_bustups(&self) -> Canvas {
        let (w, h) = (self.config.width, self.config.height);
        let fx = self.options.effects;
        let shown = Some(&self.display);
        if self.live {
            compose_slots_where(&self.layers.slots, w, h, self.view.cur, shown, fx, |s| {
                s.kind != 3 && self.committed_ids.contains(&s.id) && self.shows(s)
            })
        } else {
            compose_slots_where(&self.committed, w, h, self.view.cur, shown, fx, |s| {
                s.kind != 3 && self.shows(s)
            })
        }
    }

    /// The windows that are on and the open screens, drawn over a scene.
    fn draw_over(&self, mut c: Canvas) -> Canvas {
        // Opening a screen hides the windows first and redraws the scene
        // alone (Read), so none is drawn under any screen. The data screen
        // keeps the picture it captured before the windows went (it draws
        // that over everything).
        let windows_hidden = self.ui_hidden || !self.screens.is_empty() || self.pmap.is_some();
        if self.pmap.is_some() {
            c = self.pmap_canvas(c);
        }
        if !windows_hidden {
            if let Some(p) = self.lua.windows.picture() {
                c = p;
            }
        }
        if let Some(ui) = self.ui.as_ref().filter(|_| !windows_hidden) {
            let revealing = self.ui_revealing();
            let frames = self.menu_frames();
            let (day, time) = self.info_values();
            let counters = self.counter_values();
            let st = DrawState {
                now_ms: self.now_ms,
                waiting_click: self.wait == Wait::Message && !revealing,
                selecting: self.wait == Wait::Select,
                auto: self.auto,
                shown: std::array::from_fn(|w| self.window_seen(w)),
                buttons: &frames,
                lamps: self.menu_lamps(),
                hold: self.options.hold,
                counters: &counters,
                day,
                time,
                window_color: self.options.window_color,
            };
            ui.draw(&mut c, &st);
        }
        if let Some((top, below)) = self.screens.split_last() {
            let ctx = DrawCtx {
                now_ms: self.now_ms,
                size: (self.config.width, self.config.height),
                cfg: self.game_cfg.as_ref(),
                ui: self.ui.as_ref(),
                options: &self.options,
                vm: &self.vm,
            };
            for b in below {
                b.draw_below(&ctx, &mut c);
            }
            top.draw(&ctx, &mut c);
        }
        c
    }

    // ---- screens ----

    /// Opens a screen on top of the stack.
    pub fn open_screen(&mut self, screen: Box<dyn Screen>) {
        self.push_screen(screen);
    }

    /// Puts a screen on the stack and tells it what is shown at that moment.
    fn push_screen(&mut self, mut screen: Box<dyn Screen>) {
        // The backlog is drawn over the composed picture without the
        // windows (Read: it takes the layer surfaces); the others get what
        // is on the screen.
        let scene = if screen.name() == "backlog" {
            self.snapshot_scene()
        } else {
            self.movie_canvas().unwrap_or_else(|| self.shown())
        };
        screen.opened(&scene);
        if self.has_masks() && self.movie_canvas().is_none() {
            screen.thumbnail_from(&self.thumbnail_scene());
        }
        self.screens.push(screen);
    }

    /// Opens the screen of a named command (`open load`) if the engine has
    /// one; returns whether it did.
    pub fn open_named(&mut self, cmd: &str) -> bool {
        self.seen_lists();
        self.lua_scene();
        self.options.dress.live = self
            .layers
            .slots
            .iter()
            .filter(|s| s.kind == 3 && s.state == State::Visible)
            .map(|s| s.name.clone())
            .filter(|n| crate::bustup::is_bustup_name(n))
            .collect();
        let (opened, notes) = {
            let mut ctx = self.screen_ctx();
            let r = crate::screens::open_for(cmd, &mut ctx);
            (r, ctx.take_notes())
        };
        self.apply_lua_requests();
        for n in notes {
            self.report(n);
        }
        match opened {
            Some(s) => {
                self.push_screen(s);
                true
            }
            None => false,
        }
    }

    pub(crate) fn close_screens(&mut self) {
        self.screens.clear();
    }

    fn slots_view(&self) -> crate::screens::SlotsView {
        self.saves.view()
    }

    fn screen_ctx(&mut self) -> ScreenCtx<'_> {
        let slots = self.slots_view();
        let mut ctx = ScreenCtx::new(
            self.now_ms,
            (self.config.width, self.config.height),
            self.assets.as_mut(),
            self.game_cfg.as_ref(),
            self.ui.as_ref(),
            self.sound.as_mut().map(|s| &mut s.sound),
            &mut self.options,
            self.rng.as_mut(),
            &mut self.vm,
        );
        ctx.slots = slots;
        ctx.lua = self.lua.host.as_mut().map(|host| LuaPart {
            host,
            db: &mut self.db,
            unlocked: &self.achievements,
            pointer: self.lua.pointer.unwrap_or((-1, -1)),
            mouse_down: self.lua.mouse_down,
        });
        ctx
    }

    pub fn screen_open(&self) -> bool {
        !self.screens.is_empty()
    }

    /// Centres of the clickable buttons of the top screen, in the screen's
    /// own order (for tools that press one).
    pub fn screen_buttons(&self) -> Vec<(i32, i32)> {
        self.screens.last().map(|s| s.buttons()).unwrap_or_default()
    }

    /// Names of the open screens, bottom first.
    pub fn screen_names(&self) -> Vec<String> {
        self.screens.iter().map(|s| s.name().to_string()).collect()
    }

    /// Sends an input event to the top screen. Without a screen the event is
    /// dropped (a click for the script is [`Session::click`]), except wheel
    /// up and PageUp: while a message or a choice waits they open the
    /// backlog (Read).
    pub fn input(&mut self, ev: Input) {
        self.lua_input(ev);
        // Escape never reaches a screen: the window procedure turns it into
        // a close request, which asks "quit?" over whatever is shown (Read).
        // A box that is already open answers it as No.
        if matches!(ev, Input::Key(crate::screens::KeyCode::Escape))
            && !self.screens.last().is_some_and(|s| s.name() == "confirm")
        {
            let size = (self.config.width, self.config.height);
            self.push_screen(Box::new(crate::screens::dialog::Confirm::new(
                "終了しますか？",
                crate::screens::dialog::Yes::Quit,
                size,
            )));
            return;
        }
        if self.screens.is_empty() {
            if matches!(self.wait, Wait::Movie(_)) && matches!(ev, Input::Key(_)) {
                self.end_wait();
                return;
            }
            // A press on a button of the game menu does not reach the map.
            if !self.menu_input(ev) {
                self.map_input(ev);
                self.select_input(ev);
            }
            // A view button of the game menu may have moved the tall
            // character pictures.
            self.apply_tall_view();
            // During a scene replay the way back is a right click or Tab
            // (Read).
            if self.replay.is_some()
                && matches!(
                    ev,
                    Input::RightDown(..) | Input::Key(crate::screens::KeyCode::Tab)
                )
            {
                self.end_replay();
                return;
            }
            if matches!(
                ev,
                Input::RightDown(..) | Input::Key(crate::screens::KeyCode::Tab)
            ) {
                if self.hide_toggle() {
                    return;
                }
                // Read: at a running script the button stops skip and auto.
                if matches!(self.wait, Wait::None | Wait::Timer(_) | Wait::Effects)
                    && self.stop_running_skip()
                {
                    return;
                }
            }
            if matches!(ev, Input::Wheel(d) if d < 0)
                || matches!(ev, Input::Key(crate::screens::KeyCode::PageDown))
            {
                self.wheel_down();
            }
            if let Input::Key(k) = ev {
                if !self.status_key(k) {
                    self.plain_key(k);
                }
            }
            let up = matches!(ev, Input::Wheel(d) if d > 0)
                || matches!(ev, Input::Key(crate::screens::KeyCode::PageUp));
            if up && !self.ui_hidden && matches!(self.wait, Wait::Message | Wait::Select) {
                self.open_named("open backlog");
            }
            return;
        }
        if let Some(step) = self.with_top(|sc, ctx| {
            sc.input(ctx, ev);
            ScreenStep::Continue
        }) {
            self.apply_step(step);
        }
        self.dress_after();
    }

    /// The CG and scene lists, read on first use; the seen flags get one
    /// byte per entry.
    pub(crate) fn seen_lists(&mut self) -> Rc<SeenLists> {
        if let Some(l) = &self.seen_lists {
            return l.clone();
        }
        let cg = self.assets.file("cg.dat");
        let scenes = self.assets.file("scene.dat");
        let l = Rc::new(SeenLists {
            cg: cg.and_then(|b| CgDat::parse(&b).ok()),
            scenes: scenes.and_then(|b| SceneDat::parse(&b).ok()),
        });
        if let Some(d) = &l.cg {
            self.options.cg_seen.resize(d.names.len(), 0);
        }
        if let Some(d) = &l.scenes {
            self.options.scene_seen.resize(d.scenes.len(), 0);
        }
        self.seen_lists = Some(l.clone());
        l
    }

    /// Marks a picture as seen in the CG list. Read: the engine does it for
    /// every picture it loads into a layer (see [`marks_cg`]), besides
    /// opcode 0x25.
    fn mark_cg(&mut self, name: &str) {
        let lists = self.seen_lists();
        if let Some(i) = lists.cg.as_ref().and_then(|d| d.name_index(name)) {
            self.options.cg_seen[i] = 1;
        }
    }

    /// Marks every scene of this name as seen (Read).
    fn mark_scene(&mut self, name: &str) {
        let lists = self.seen_lists();
        let Some(d) = &lists.scenes else { return };
        for (s, seen) in d.scenes.iter().zip(&mut self.options.scene_seen) {
            if s.name == name {
                *seen = 1;
            }
        }
    }

    /// Starts the scenes of the museum: the screens are put aside, the VM
    /// starts over at the label of the first scene and the script runs.
    fn start_replay(&mut self, labels: Vec<String>) {
        let below = std::mem::take(&mut self.screens);
        self.replay = Some(Replay {
            queue: labels.into(),
            below,
        });
        self.next_replay();
    }

    /// Starts the next queued scene, or ends the replay when none is left.
    fn next_replay(&mut self) {
        let Some(label) = self.replay.as_mut().and_then(|r| r.queue.pop_front()) else {
            self.end_replay();
            return;
        };
        // Per-run state starts over: the `#` variables, the stack and the
        // log; the `@` variables stay (Read).
        let done = self.vm.reset().and_then(|()| self.vm.jump_to_label(&label));
        if let Err(e) = done {
            self.report(format!("scene replay: {e}"));
            self.next_replay();
            return;
        }
        self.clear_scene();
        self.windows = [false; 4];
        if let Some(side) = &mut self.sound {
            side.sound.reset();
        }
        self.after_jump();
    }

    /// Back to the museum: the sound stops, the scene is cleared and the
    /// museum opens again on the page it was left on.
    fn end_replay(&mut self) {
        let Some(r) = self.replay.take() else { return };
        self.clear_scene();
        self.windows = [false; 4];
        if let Some(side) = &mut self.sound {
            side.sound.reset();
        }
        self.screens = r.below;
        self.open_named("open museum");
    }

    /// Takes the top screen off the stack, runs `f` on it with a context,
    /// and puts it back. The step `f` returns is not applied here.
    fn with_top(
        &mut self,
        f: impl FnOnce(&mut dyn Screen, &mut ScreenCtx) -> ScreenStep,
    ) -> Option<ScreenStep> {
        let mut top = self.screens.pop()?;
        let slots = self.slots_view();
        let mut ctx = ScreenCtx::new(
            self.now_ms,
            (self.config.width, self.config.height),
            self.assets.as_mut(),
            self.game_cfg.as_ref(),
            self.ui.as_ref(),
            self.sound.as_mut().map(|s| &mut s.sound),
            &mut self.options,
            self.rng.as_mut(),
            &mut self.vm,
        );
        ctx.slots = slots;
        ctx.lua = self.lua.host.as_mut().map(|host| LuaPart {
            host,
            db: &mut self.db,
            unlocked: &self.achievements,
            pointer: self.lua.pointer.unwrap_or((-1, -1)),
            mouse_down: self.lua.mouse_down,
        });
        let step = f(top.as_mut(), &mut ctx);
        let notes = ctx.take_notes();
        // A request made through the context (from `input`) is taken by `f`;
        // one left over from `frame` counts too.
        let step = match (step, ctx.take_request()) {
            (ScreenStep::Continue, Some(r)) => r,
            (s, _) => s,
        };
        let slot_request = ctx.take_slot_request();
        self.screens.push(top);
        self.apply_lua_requests();
        for n in notes {
            self.report(n);
        }
        if let Some(r) = slot_request {
            self.slot_request(r);
        }
        Some(step)
    }

    /// Acts on what the top screen asked for.
    fn apply_step(&mut self, step: ScreenStep) {
        match step {
            ScreenStep::Continue => {}
            ScreenStep::Push(n) => self.push_screen(n),
            ScreenStep::Close(r) => {
                let left = self.screens.pop().and_then(|mut s| s.leftover());
                if let Some(c) = left {
                    self.display = c;
                    self.transition = None;
                    self.live = false;
                    self.lua.held = true;
                }
                self.lua_dirty();
                match r {
                    ScreenResult::Resume => {}
                    ScreenResult::Open(n) => self.push_screen(n),
                    ScreenResult::Replay(labels) => self.start_replay(labels),
                    ScreenResult::JumpLabel(name) => {
                        self.screens.clear();
                        if let Err(e) = self.vm.jump_to_label(&name) {
                            self.report(format!("screen jump: {e}"));
                        } else {
                            self.after_jump();
                        }
                    }
                    ScreenResult::JumpIndex(n) => {
                        self.screens.clear();
                        if let Err(e) = self.vm.jump_to_label_index(n) {
                            self.report(format!("screen jump: {e}"));
                        } else {
                            self.after_jump();
                        }
                    }
                    ScreenResult::ResetJump(name) => {
                        self.screens.clear();
                        // The title's start buttons begin a new game.
                        if name == crate::screens::title::LABEL_PROLOGUE
                            || name == crate::screens::title::LABEL_OPENING
                        {
                            self.options.dress.new_game();
                        }
                        let done = self.vm.reset().and_then(|()| self.vm.jump_to_label(&name));
                        match done {
                            Ok(()) => {
                                self.reset_engine();
                                if name == crate::screens::title::LABEL_TITLE {
                                    self.go_to_title();
                                }
                                self.after_jump();
                            }
                            Err(e) => self.report(format!("screen reset: {e}")),
                        }
                    }
                    ScreenResult::Reset => {
                        self.screens.clear();
                        match self.vm.reset() {
                            Ok(()) => {
                                self.reset_engine();
                                self.go_to_title();
                                self.after_jump();
                            }
                            Err(e) => self.report(format!("screen reset: {e}")),
                        }
                    }
                    ScreenResult::Quit => {
                        self.screens.clear();
                        self.quit = true;
                        self.events.push(Event::Quit);
                    }
                }
            }
        }
    }

    /// The script goes on somewhere else: drop the wait and what hung on it.
    fn after_jump(&mut self) {
        self.vm.choices.clear();
        self.choices.clear();
        self.end_wait();
    }

    /// What the engine does once a slot is loaded: the windows take the
    /// states the file saved (state 0 is shown; the file has one per
    /// registered window, in the order message, game menu, information and,
    /// when the game has one, the extra window; an empty list leaves the
    /// windows as they are), and when the message window is shown the last
    /// message of the ring is drawn again at once. Read: the extra window's
    /// slot reader takes its state from the file like the others and does
    /// nothing else; a file without a fourth state leaves it closed.
    ///
    /// Read: a save is made in the engine state of a message waiting for a
    /// click (state 1, in every real slot) and the load keeps the state it
    /// reads, so the engine waits for a click again. The session takes the VM
    /// standing right behind the last message of the ring as that state and
    /// waits instead of running on into the next message.
    pub fn after_load(&mut self, window_states: &[u32]) {
        self.lua_dirty();
        if !window_states.is_empty() {
            for i in 0..3 {
                self.windows[i] = window_states.get(i).is_none_or(|&st| st == 0);
            }
            self.windows[3] = window_states.get(3).is_some_and(|&st| st == 0);
        }
        if let Some(ui) = &mut self.ui {
            ui.clear_message();
        }
        self.message = None;
        if !self.windows[0] {
            return;
        }
        // Read: the messages of a `sync` group all come back.
        let ring = &self.vm.message_ring;
        let count = usize::from(self.sync.0).min(ring.len());
        let group: Vec<usize> = ring.iter().skip(ring.len() - count).copied().collect();
        let Some(&last) = ring.back() else {
            return;
        };
        for (slot, &at) in group.iter().enumerate() {
            self.message_again(at, Some(slot));
        }
        if group.is_empty() {
            self.message_again(last, None);
        }
    }

    /// Shows the message whose opcode stands at `at` again, all of it at
    /// once, and waits when the script stands right behind it.
    fn message_again(&mut self, at: usize, slot: Option<usize>) {
        let sc = self.vm.script();
        let Some(ins) = sc
            .instructions()
            .map_while(|i| i.ok())
            .find(|i| i.offset == at)
        else {
            return;
        };
        let Some((kind, msg, name)) = ins.message() else {
            return;
        };
        let len = 1 + ins.operands.len();
        let (Ok(text), name) = (
            sc.message(msg as usize),
            name.filter(|_| kind >= 1)
                .and_then(|n| sc.name(n as usize).ok()),
        ) else {
            return;
        };
        let right_after = self.vm.pc == at + len;
        let face = crate::screens::backlog::decode_message(sc, at).and_then(|e| e.face);
        let text = self.options.hero.expand(&text);
        let name = name.map(|n| self.options.hero.expand(&n));
        self.auto_wait = self.auto_wait_ms(&text, 0);
        self.message = Some((name.clone(), text.clone()));
        if let Some(ui) = &mut self.ui {
            // Speed factor 0 shows all of the text at once.
            let (name, now) = (name.as_deref(), self.now_ms);
            let notes = match slot {
                Some(n) => ui.set_group_message(n, name, &text, now, 0.0, true),
                None => ui.set_message(name, &text, now, 0.0, true),
            };
            for n in notes {
                self.report(n);
            }
        }
        self.show_face(face.as_deref());
        if right_after && !self.skip {
            self.wait = Wait::Message;
            self.set_auto_deadline();
        }
    }

    /// Gives the message window the face picture of the message that was
    /// just set, or clears it. A name that does not load is reported and
    /// leaves the window without a face.
    fn show_face(&mut self, face: Option<&str>) {
        let pic = match face.filter(|f| !f.is_empty()) {
            Some(f) => {
                let loaded = crate::picture::load_picture(
                    self.assets.as_mut(),
                    f,
                    self.config.width,
                    self.config.height,
                );
                if loaded.is_none() {
                    self.report(format!("message face not found: {f:?}"));
                }
                loaded
            }
            None => None,
        };
        if let Some(ui) = &mut self.ui {
            ui.set_face(pic.map(Rc::new));
        }
    }

    /// Whether message text is still being shown glyph by glyph.
    pub fn ui_revealing(&self) -> bool {
        self.ui.as_ref().is_some_and(|u| u.revealing())
    }

    /// The scene without windows (the view offset is already in it).
    pub fn snapshot_scene(&self) -> Canvas {
        self.current_display()
    }

    /// Draws the step of the transition into its canvas when the progress
    /// or the new picture changed.
    fn draw_transition(&mut self) {
        let Some(t) = &mut self.transition else {
            return;
        };
        if t.dirty {
            t.dirty = false;
            let rule = t.rule.as_ref().or(self.aux.as_ref());
            transition::render(t.id, t.p, &t.old, &t.new, rule, &mut t.out);
        }
    }

    fn step_transition(&mut self) {
        let Some(t) = &mut self.transition else {
            return;
        };
        let elapsed = self.now_ms.saturating_sub(t.start_ms) as f64;
        let p = (elapsed / t.dur_ms * 255.0) as i32;
        if p > 255 {
            let t = self.transition.take().expect("transition");
            self.display = t.new;
        } else if p != t.p {
            t.p = p;
            t.dirty = true;
            self.draw_transition();
        }
    }

    /// The layers of the last commit drawn with the current view offset
    /// and the screen effects. After an animation (`live`) the slots come
    /// from the layer list as it is now, so animated position, part, scale
    /// and eye frame show without a new commit; otherwise from the list as
    /// it was at the commit.
    fn compose_committed(&self, shown: Option<&Canvas>) -> Canvas {
        self.compose_with(shown, self.options.effects & !FX_MASKS)
    }

    /// The picture a thumbnail of a save slot is made from: what the screen
    /// will show, with the masks of its pictures.
    pub(crate) fn thumbnail_scene(&self) -> Canvas {
        if !self.has_masks() {
            return self.snapshot_final();
        }
        let fx = self.options.effects | FX_MASKS;
        self.draw_over(self.compose_with(Some(&self.display), fx))
    }

    fn has_masks(&self) -> bool {
        let slots = if self.live {
            &self.layers.slots
        } else {
            &self.committed
        };
        slots
            .iter()
            .filter_map(|s| s.variants.as_ref())
            .any(|v| v.mask.is_some() || v.ahe_mask.is_some())
    }

    fn compose_with(&self, shown: Option<&Canvas>, fx: u32) -> Canvas {
        let (w, h) = (self.config.width, self.config.height);
        if self.live {
            compose_slots_where(&self.layers.slots, w, h, self.view.cur, shown, fx, |s| {
                self.committed_ids.contains(&s.id) && self.shows(s)
            })
        } else {
            compose_slots_where(&self.committed, w, h, self.view.cur, shown, fx, |s| {
                self.shows(s)
            })
        }
    }

    /// Whether the effect switches let a layer show.
    fn shows(&self, s: &Slot) -> bool {
        kind_shown(s.kind, self.options.effects, self.tasks.has_script(s.id))
    }

    /// Draws the scene again after the effect switches changed.
    fn effects_after(&mut self) {
        let fx = self.options.effects;
        let changed = std::mem::replace(&mut self.shown_effects, fx) ^ fx;
        if changed & FX_UNDER_HAIR != 0 {
            self.reload_bustups();
        }
        if changed != 0 {
            self.recompose();
        }
    }

    /// Draws the committed layers again with the current view offset.
    fn recompose(&mut self) {
        if self.lua.held {
            return;
        }
        match &self.transition {
            Some(t) => {
                let new = self.compose_committed(Some(&t.old));
                if let Some(t) = &mut self.transition {
                    t.new = new;
                    t.dirty = true;
                }
                self.draw_transition();
            }
            None => {
                self.display = self.compose_committed(Some(&self.display));
            }
        }
    }

    /// Read: the original marks the whole screen dirty on every frame while
    /// an afterimage slot is shown, so the trail keeps building between
    /// commits. Draws the committed layers again each frame then.
    fn step_afterimage(&mut self) -> bool {
        let shown = |s: &Slot| {
            s.state == State::Visible
                && s.effect
                    .is_some_and(|(k, _, _)| k == crate::effects::AFTERIMAGE)
                && is_effect_kind(s.kind)
        };
        let on = if self.live {
            self.layers
                .slots
                .iter()
                .any(|s| self.committed_ids.contains(&s.id) && shown(s))
        } else {
            self.committed.iter().any(shown)
        };
        if on {
            self.recompose();
        }
        on
    }

    /// One step of the view, at most once in `view_step_ms`: the chase
    /// towards the target, then the shake.
    fn step_view(&mut self) {
        let v = &mut self.view;
        if self.now_ms < v.next_step_ms || (!v.busy()) {
            return;
        }
        v.next_step_ms = self.now_ms + self.config.view_step_ms.max(1) as u64;
        let before = v.cur;
        v.shake_added = (0, 0);
        let (dx, dy) = (
            v.target.0.wrapping_sub(v.cur.0),
            v.target.1.wrapping_sub(v.cur.1),
        );
        if (dx, dy) != (0, 0) {
            let elapsed = self.now_ms.saturating_sub(v.start_ms) as f64;
            let r = if v.dur_ms > 0.0 {
                elapsed / v.dur_ms
            } else {
                f64::INFINITY
            };
            if r >= 1.0 {
                v.cur = v.target;
            } else {
                // Each step covers a growing share of what is left.
                let q = 1.0 - (1.0 - r).powf(4.5);
                let (sx, sy) = ((q * dx as f64) as i32, (q * dy as f64) as i32);
                if (sx, sy) == (0, 0) {
                    v.cur = v.target;
                } else {
                    v.cur = (v.cur.0.wrapping_add(sx), v.cur.1.wrapping_add(sy));
                }
            }
        }
        if v.shake != 0 {
            let elapsed = self.now_ms.saturating_sub(v.shake_start_ms) as f64;
            let s = if v.shake_dur_ms > 0.0 {
                elapsed / v.shake_dur_ms
            } else {
                f64::INFINITY
            };
            if s >= 1.0 {
                v.shake = 0;
            } else {
                let u = 1024.0 * (1.0 - s);
                if v.shake & 1 != 0 {
                    v.shake_added.0 = ((256.0 - u) * u.sin() / 16.0) as i32;
                }
                if v.shake & 2 != 0 {
                    v.shake_added.1 = (8.0 * u.cos()) as i32;
                }
                v.cur = (
                    v.cur.0.wrapping_add(v.shake_added.0),
                    v.cur.1.wrapping_add(v.shake_added.1),
                );
            }
        }
        if v.cur != before {
            self.recompose();
        }
    }

    fn move_view(&mut self, target: (i32, i32), dur_ms: f64) {
        let v = &mut self.view;
        v.start_ms = self.now_ms;
        v.dur_ms = dur_ms;
        v.target = target;
        v.next_step_ms = self.now_ms + self.config.view_step_ms.max(1) as u64;
        if dur_ms < 0.001 {
            v.cur = target;
            v.shake_added = (0, 0);
            self.recompose();
        }
    }

    /// Read: a new layer action is finished at once when the action level
    /// is under `[main window] forced anime level` (1 when 0 or missing)
    /// and either the user's switch for that level is off (or the master
    /// effect switch is) or the level is 0 and skip is on.
    fn action_instant(&self) -> bool {
        let forced = self
            .game_cfg()
            .and_then(|c| c.get("main window", "forced anime level"))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&n| n != 0)
            .unwrap_or(1);
        let level = self.action_level;
        if level >= forced {
            return false;
        }
        let on = self.options.effects & crate::screens::config::FX_ALL != 0
            && self.options.layer_actions >> (level & 31) & 1 != 0;
        !on || (level == 0 && self.skip)
    }

    /// Whether the screen effects the player can switch off are on: the
    /// master effect switch and the wipe switch (Read: the flash and the
    /// shake test both).
    fn wipe_on(&self) -> bool {
        self.options.effects & crate::screens::config::FX_ALL != 0 && self.options.wipe
    }

    /// Opcode 0x2B. Read: nothing happens while the wipe switch is off.
    fn start_flash(&mut self, r: i32, g: i32, b: i32, count: i32) {
        if !self.wipe_on() {
            return;
        }
        let colour = 0xFF00_0000u32
            | ((r as u32 & 0xFF) << 16)
            | ((g as u32 & 0xFFFF) << 8)
            | (b as u32 & 0xFF);
        let rgb = [(colour >> 16) as u8, (colour >> 8) as u8, colour as u8];
        let mut aux = Canvas::new(self.config.width, self.config.height);
        for px in aux.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        self.aux = Some(aux);
        if count > 0 {
            self.flash = Some(Flash {
                start_ms: self.now_ms,
                count: count as u32,
                rgb,
            });
        }
    }

    pub(crate) fn commit(&mut self, id: i32, time: i32, rule: Option<Canvas>) {
        // Read: the commit sets the action level back to 0.
        self.action_level = 0;
        self.sync = (0, 0);
        // Read: with skip on, or the wipe switch off, the transition step
        // finishes at once.
        let id = if self.skip || !self.wipe_on() { 0 } else { id };
        let dur = time as f64 * 100.0;
        let odd: Vec<u8> = self
            .layers
            .slots
            .iter()
            .filter(|s| s.is_drawn())
            .filter_map(|s| s.picture.as_ref())
            .flat_map(|p| p.parts.iter().map(|q| q.blend))
            .filter(|&b| b > crate::picture::BLEND_MAX)
            .collect();
        for m in odd {
            self.report(format!("picture blend mode {m}: drawn as alpha"));
        }
        if rule.is_some() {
            self.aux = rule.clone();
        }
        let old = self.current_display();
        self.committed = self.layers.slots.clone();
        self.committed_ids = self
            .committed
            .iter()
            .filter(|s| s.is_drawn() || (s.state == State::Visible && is_effect_kind(s.kind)))
            .map(|s| s.id)
            .collect();
        self.live = false;
        let new = self.compose_committed(Some(&old));
        self.lua.held = false;
        // A number without a kernel ends the transition at once, as the
        // original does.
        if !transition::is_supported(id) && !self.skip {
            self.report(format!(
                "transition {id:#x}: no such transition, shown at once"
            ));
        }
        if !transition::is_supported(id) || id == 0 || dur < 0.001 {
            self.display = new;
            self.transition = None;
            return;
        }
        if transition::needs_rule(id) && rule.is_none() && self.aux.is_none() && id != 0x19 {
            self.report(format!("transition {id:#x} without a rule picture"));
        }
        let mut t = Transition {
            id,
            start_ms: self.now_ms,
            dur_ms: dur,
            p: 0,
            out: old.clone(),
            old,
            new,
            rule,
            dirty: true,
        };
        let rule = t.rule.as_ref().or(self.aux.as_ref());
        transition::render(t.id, t.p, &t.old, &t.new, rule, &mut t.out);
        t.dirty = false;
        self.transition = Some(t);
    }

    /// A screen-sized canvas from a rule picture. Read: the picture is not
    /// scaled; the kernels read its bytes in one run at the same offset as
    /// the screen's bytes, rows counted from the bottom as in memory. A
    /// smaller picture runs out (the original reads past it; here the rest
    /// is 0), a larger one is cut off, and the offset is ignored.
    pub(crate) fn rule_canvas(&self, pic: &Picture) -> Option<Canvas> {
        let pic = pic.first()?;
        if pic.width == 0 || pic.height == 0 {
            return None;
        }
        let (w, h) = (self.config.width as usize, self.config.height as usize);
        let (pw, ph) = (pic.width as usize, pic.height as usize);
        let mut c = Canvas::new(w as u32, h as u32);
        let total = w * h * 4;
        let mut flat = Vec::with_capacity(total.min(pw * ph * 4));
        for row in (0..ph).rev() {
            if flat.len() >= total {
                break;
            }
            flat.extend_from_slice(&pic.rgba[row * pw * 4..(row + 1) * pw * 4]);
        }
        flat.resize(total, 0);
        for (r, line) in flat.chunks_exact(w * 4).enumerate() {
            let y = h - 1 - r;
            c.rgba[y * w * 4..(y + 1) * w * 4].copy_from_slice(line);
        }
        Some(c)
    }

    // ---- pictures and slots ----

    fn fetch_picture(&mut self, name: &str) -> Option<Rc<Picture>> {
        let (w, h) = (self.config.width, self.config.height);
        let pic = load_picture(self.assets.as_mut(), name, w, h);
        if pic.is_none() {
            if name.starts_with('|') {
                self.report(format!("composite picture {name:?}"));
            } else {
                self.report(format!("picture not found: {name:?}"));
            }
        }
        pic.map(Rc::new)
    }

    /// A character picture (kind 3): its parts, to be drawn with an eye
    /// frame.
    fn fetch_bustup(&mut self, name: &str) -> Option<Rc<crate::bustup::Bustup>> {
        let opts = crate::bustup::Options {
            hair: self.config.hair && self.options.effects & FX_UNDER_HAIR != 0,
            hair_suffix: self.config.hair_suffix.clone(),
            eye_frames: self.config.eye_frames,
            outfit_stages: self.config.outfit_stages,
            start_stage: self.options.dress.start_stage(name),
        };
        match crate::bustup::build_bustup(self.assets.as_mut(), name, &opts) {
            Some(b) => Some(Rc::new(b)),
            None => {
                self.report(format!("picture not found: {name:?}"));
                None
            }
        }
    }

    /// Loads the picture `name` into the slot at `pos`; the slot becomes
    /// visible, or failed when the picture is missing.
    pub(crate) fn set_picture(&mut self, pos: usize, name: &str) {
        let bustup = self.layers.slots[pos].kind == 3 && crate::bustup::is_bustup_name(name);
        let mut set = None;
        let (pic, state) = if name == "reserved" {
            (None, State::Visible)
        } else if bustup {
            match self.fetch_bustup(name) {
                Some(b) => {
                    let frame = match &self.layers.slots[pos].blink {
                        Some(bl) if bl.frame < b.frames() => bl.frame,
                        _ => 0,
                    };
                    let pic = Rc::new(b.render_tinted(frame, self.colour.active()));
                    set = Some(b);
                    (Some(pic), State::Visible)
                }
                None => (None, State::Failed),
            }
        } else {
            match self.fetch_picture(name) {
                Some(p) => (Some(p), State::Visible),
                None => (None, State::Failed),
            }
        };
        let now = self.now_ms;
        let blink = match (set, self.layers.slots[pos].blink.take()) {
            (Some(b), Some(mut old)) => {
                if old.frame >= b.frames() {
                    old.frame = 0;
                }
                old.set = b;
                Some(old)
            }
            (Some(b), None) if b.frames() >= 2 => Some(Blink::new(b, now, &mut self.crt)),
            _ => None,
        };
        let s = &mut self.layers.slots[pos];
        s.picture = pic;
        s.state = state;
        s.blink = blink;
        let (id, kind) = (s.id, s.kind);
        s.variants = Variants::load(self.assets.as_mut(), self.game_cfg.as_ref(), kind, name);
        if is_parts(kind) {
            // Read: a parts object looks for a script with the name of its
            // new picture and starts it; the old one ends either way.
            self.tasks.drop_script(id);
            if state == State::Visible && self.assets.script(name).is_some() {
                self.attach_script(pos, name);
            }
        }
        let s = &mut self.layers.slots[pos];
        let (kind, h) = (s.kind, dress::first_part(s.picture.as_deref()));
        let fixed = self.tall_cfg();
        let shift = self.tall_shift(fixed.as_ref(), kind, name, h);
        self.layers.slots[pos].view_y = shift;
        if self.layers.slots[pos].kind == map::KIND_BUTTON && state == State::Visible {
            self.prepare_button(pos, name);
        }
    }

    /// Moves every eye blink to the current time; returns whether a picture
    /// changed.
    fn step_blinks(&mut self) -> bool {
        let now = self.now_ms;
        let mut changed = false;
        let tint = self.colour.active();
        for s in self.layers.slots.iter_mut() {
            let Some(b) = s.blink.as_mut() else { continue };
            if b.step(now, &mut self.crt) {
                s.picture = Some(Rc::new(b.set.render_tinted(b.frame, tint)));
                changed = true;
            }
        }
        changed
    }

    fn free_slot(&mut self, pos: usize) {
        let id = self.layers.slots[pos].id;
        self.tasks.drop_slot(id);
        self.layers.remove(pos);
        self.saves.layer_removed(pos);
    }

    /// Makes sure there is a slot at list position `idx` and resets it to
    /// `kind` and `name`. Missing positions before it are padded: position 0
    /// with a black picture, others with empty placeholders.
    fn slot_at(&mut self, idx: usize, kind: u32, name: &str) -> usize {
        while self.layers.len() < idx {
            if self.layers.is_empty() {
                let p = self.layers.push(1, "black");
                self.set_picture(p, "black");
            } else {
                self.layers.push(2, "reserved");
            }
        }
        if idx < self.layers.len() {
            self.layers.reset(idx, kind, name);
            idx
        } else {
            self.layers.push(kind, name)
        }
    }

    /// Position of a picture of kind 0xE: centred, resting on the bottom
    /// edge; `mult` shifts it sideways in steps of half its width.
    fn centered_bottom(&self, pos: usize, mult: i32) -> (i32, i32) {
        let (w, h) = match &self.layers.slots[pos].picture {
            Some(p) => (p.width as i32, p.height as i32),
            None => (0, 0),
        };
        let x = (self.config.width as i32 / 2)
            .wrapping_sub(w / 2)
            .wrapping_sub((w / 2).wrapping_mul(mult));
        (x, (self.config.height as i32).wrapping_sub(h))
    }

    fn load_centered(&mut self, name: &str, mult: i32, index: i32) {
        if !(1..MAX_LAYERS).contains(&index) {
            self.report(format!("picture kind 0xE with layer number {index}"));
            return;
        }
        let pos = self.slot_at(index as usize, 0xE, name);
        self.set_picture(pos, name);
        let (x, y) = self.centered_bottom(pos, mult);
        let s = &mut self.layers.slots[pos];
        s.x = x;
        s.y = y;
    }

    /// 0x1E and 0x1F: put a picture on a layer by kind.
    pub(crate) fn load_layer(&mut self, kind: i32, name: &str, a3: i32, a4: i32) {
        if name.starts_with("**") {
            return;
        }
        let kind = kind as u32;
        if marks_cg(kind) {
            self.mark_cg(name);
        }
        match kind {
            // The screen effect keys: not a picture kind, nothing happens.
            0xE0.. => {}
            0 => {
                if let Some(p) = self.layers.find_name(name) {
                    self.free_slot(p);
                }
            }
            1 | 0x81 => {
                // A new background ends every running action and empties
                // the layer list: it becomes layer 0 and the layers built
                // on it start again.
                self.tasks.finish_all(&mut self.layers);
                self.tasks.clear();
                self.layers.clear();
                self.colour.background = crate::tint::of_background(self.game_cfg(), name);
                let p = self.layers.push(kind, name);
                self.set_picture(p, name);
            }
            2 | 0xB | 0xF | 0x10 | 0x11 | 0x12 => {
                // Read: kinds 2 and 0xF do not look for `reserved` or a
                // name that starts with `|`; the others always look. A
                // found slot is reloaded, given the two numbers as its
                // position and moved to the tail; a new one gets them too.
                let skip_lookup =
                    matches!(kind, 2 | 0xF) && (name == "reserved" || name.starts_with('|'));
                let found = if skip_lookup {
                    None
                } else {
                    self.layers.find_name(name)
                };
                let p = if let Some(p) = found {
                    let id = self.layers.slots[p].id;
                    self.tasks.finish_slot(&mut self.layers, id);
                    self.set_picture(p, name);
                    self.layers.move_to_tail(p)
                } else {
                    let p = self.layers.push(kind, name);
                    if name != "reserved" {
                        self.set_picture(p, name);
                    }
                    p
                };
                let s = &mut self.layers.slots[p];
                (s.x, s.y) = (a3, a4);
            }
            3 => {
                if name.chars().count() < 4 {
                    self.report(format!("bustup name {name:?} is shorter than 4 characters"));
                    return;
                }
                // One layer per character: the key is `bu` and the two
                // digits of the character number.
                let key = bustup_key(name);
                let same = self
                    .layers
                    .slots
                    .iter()
                    .position(|s| s.kind == 3 && !s.is_free() && bustup_key(&s.name) == key);
                let p = match same {
                    Some(p) => {
                        self.layers.slots[p].name = name.to_string();
                        p
                    }
                    None => self.layers.push(3, name),
                };
                self.set_picture(p, name);
            }
            0xE => self.load_centered(name, a3, a4),
            map::KIND_BUTTON => {
                // A button is found by name first; loading it again moves it.
                let p = match self.layers.find_name(name) {
                    Some(p) => p,
                    None => self.layers.push(kind, name),
                };
                self.set_picture(p, name);
                let s = &mut self.layers.slots[p];
                (s.x, s.y) = (a3, a4);
            }
            _ => {
                self.report(format!("picture kind {kind:#x}: handled like kind 2"));
                let p = self.layers.push(kind, name);
                self.set_picture(p, name);
            }
        }
    }

    fn image_change(&mut self) -> Result<()> {
        let layer = self.vm.arg(1)?;
        let name = self.vm.arg_str(2)?;
        let kind = self.vm.arg(3)?;
        let (x, y) = (self.vm.arg(4)?, self.vm.arg(5)?);
        if layer == 0 {
            self.report("image_change on layer 0");
            return Ok(());
        }
        let Some(name) = name else {
            self.report("image_change without a file name");
            return Ok(());
        };
        if !CHANGE_KINDS.contains(&kind) {
            self.report(format!("image_change kind {kind:#x}"));
            return Ok(());
        }
        if marks_cg(kind as u32) {
            self.mark_cg(&name);
        }
        let pos = if layer > 0 {
            if layer >= MAX_LAYERS {
                self.report(format!("image_change layer {layer}"));
                return Ok(());
            }
            self.slot_at(layer as usize, kind as u32, &name)
        } else {
            match self.layers.index(layer) {
                Some(p) => {
                    self.layers.reset(p, kind as u32, &name);
                    p
                }
                None => {
                    self.report(format!("image_change layer {layer} does not exist"));
                    return Ok(());
                }
            }
        };
        self.set_picture(pos, &name);
        let (px, py) = if kind == 0xE {
            self.centered_bottom(pos, x)
        } else {
            (x, y)
        };
        let s = &mut self.layers.slots[pos];
        s.x = px;
        s.y = py;
        Ok(())
    }

    /// Splits `name,number` of a named action at the first comma; the
    /// number is read like `wcstol` (0 when there is none).
    fn split_action_name(text: &str) -> (String, i32) {
        match text.split_once(',') {
            None => (text.to_string(), 0),
            Some((name, rest)) => {
                let r = rest.trim_start();
                let end = r
                    .char_indices()
                    .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
                    .map_or(r.len(), |(i, _)| i);
                (name.to_string(), r[..end].parse().unwrap_or(0))
            }
        }
    }

    /// Loads a keyframe script by file name; reports it when it is missing.
    fn load_keyframes(
        &mut self,
        name: &str,
        number: i32,
    ) -> Option<Rc<crate::keyframes::Keyframes>> {
        match self.assets.script(name) {
            Some(data) => Some(Rc::new(crate::keyframes::parse(&data, number))),
            None => {
                self.report(format!("action script not found: {name:?}"));
                None
            }
        }
    }

    fn layer_action(&mut self) -> Result<()> {
        let layer = self.vm.arg(1)?;
        let kind = self.vm.arg(2)?;
        let Some(pos) = self.layers.index(layer) else {
            self.report(format!("layer_action on missing layer {layer}"));
            return Ok(());
        };
        match kind {
            6 => {
                let text = self.vm.arg_str(3)?.unwrap_or_default();
                let (name, number) = Self::split_action_name(&text);
                if self.layers.slots[pos].is_free() {
                    self.report(format!("layer_action on empty layer {layer}"));
                    return Ok(());
                }
                let Some(script) = self.load_keyframes(&name, number) else {
                    return Ok(());
                };
                let slot = &mut self.layers.slots[pos];
                let named = Named {
                    script: script.clone(),
                    saved_alpha: slot.alpha,
                };
                named.init(slot, &mut self.tasks.notes);
                let id = slot.id;
                self.tasks.add(Task {
                    slot: id,
                    kind,
                    start_ms: self.now_ms,
                    dur_ms: 0.0,
                    motion: Motion::Named(named),
                    count: script.count,
                });
                if self.action_instant() {
                    self.tasks.finish_slot(&mut self.layers, id);
                }
            }
            7 => {
                let n = self.vm.arg(3)?;
                let s = &mut self.layers.slots[pos];
                // Read: a frame number past the end of the strip is not
                // applied (the frame keeps what it was). A button's strip
                // is cut into its frames.
                let frames = s.picture.as_ref().map_or(1, |p| p.parts.len() as i64);
                if s.kind != map::KIND_BUTTON || (n as i64) < frames {
                    s.frame = n.max(0) as u32;
                }
            }
            0..=3 | 1999 => {
                let time = self.vm.arg(3)?;
                let (v1, v2) = (self.vm.arg(4)?, self.vm.arg(5)?);
                let count = if kind == 1 || kind == 2 {
                    self.vm.arg(6)?
                } else {
                    0
                };
                let slot = &mut self.layers.slots[pos];
                if slot.is_free() {
                    self.report(format!("layer_action on empty layer {layer}"));
                    return Ok(());
                }
                if kind == 0 && time == 0 {
                    slot.x = v1;
                    slot.y = v2;
                    return Ok(());
                }
                let from = (slot.x, slot.y);
                let dur_ms = time as f64 * 100.0;
                let motion = match kind {
                    0 => Motion::Linear { from, to: (v1, v2) },
                    1 => Motion::Hop {
                        from,
                        apex: (v1, v2),
                    },
                    2 => Motion::Sine {
                        from,
                        amp: (v1, v2),
                    },
                    3 => {
                        if dur_ms <= 0.0 {
                            // A zero duration cannot work out the landing.
                            self.report("layer action type 3 with time 0");
                            return Ok(());
                        }
                        let end = projectile_end(
                            from,
                            v1 as f64,
                            v2 as f64,
                            dur_ms,
                            self.config.height as i32,
                        );
                        Motion::Projectile {
                            from,
                            speed: v1 as f64,
                            angle: v2 as f64,
                            end,
                        }
                    }
                    _ => Motion::Instant,
                };
                let id = slot.id;
                self.tasks.add(Task {
                    slot: id,
                    kind,
                    start_ms: self.now_ms,
                    dur_ms,
                    motion,
                    count,
                });
                if self.action_instant() {
                    self.tasks.finish_slot(&mut self.layers, id);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Opcode 0x3F: attach a keyframe script to a parts object, or run a
    /// command (a name starting with `*`) on the attached one.
    fn attach(&mut self) -> Result<()> {
        let layer = self.vm.arg(1)?;
        let Some(name) = self.vm.arg_str(2)? else {
            self.report("attach without a name");
            return Ok(());
        };
        let Some(pos) = self
            .layers
            .index(layer)
            .filter(|&p| !self.layers.slots[p].is_free())
        else {
            self.report(format!("attach on missing layer {layer}"));
            return Ok(());
        };
        // Read: only the layers made as a parts object (kinds 2, 0xB and
        // 0x10 to 0x12) take a script; the others are logged as not
        // changeable and nothing happens.
        if !is_parts(self.layers.slots[pos].kind) {
            self.report(format!("attach on layer {layer}: not a parts object"));
            return Ok(());
        }
        let id = self.layers.slots[pos].id;
        if let Some(cmd) = name.strip_prefix('*') {
            let number = |t: &str| {
                let t = t.trim();
                match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                    Some(h) => i64::from_str_radix(h, 16).ok(),
                    None => t.parse::<i64>().ok(),
                }
                .map(|v| v as i32)
            };
            let parsed = if let Some(n) = cmd.strip_prefix("set") {
                Some(PartsCommand::Set(number(n).unwrap_or(0)))
            } else if let Some(n) = cmd.strip_prefix("stop") {
                Some(PartsCommand::Stop(number(n)))
            } else if cmd == "resume" {
                Some(PartsCommand::Resume)
            } else {
                None
            };
            let ok = match parsed {
                Some(c) => self
                    .tasks
                    .parts_command(&mut self.layers, id, c, self.now_ms),
                None => false,
            };
            if !ok {
                self.report(format!("attach command {name:?}"));
            }
            return Ok(());
        }
        self.attach_script(pos, &name);
        Ok(())
    }

    /// Starts the keyframe script `name` on the parts object at `pos`.
    fn attach_script(&mut self, pos: usize, name: &str) {
        let Some(script) = self.load_keyframes(name, 0) else {
            return;
        };
        let anim = PartsAnim::start(self.layers.slots[pos].id, script, self.now_ms);
        anim.show_first(&mut self.layers.slots[pos], &mut self.tasks.notes);
        self.tasks.add_parts(anim);
    }

    // ---- input ----

    /// In auto mode a message wait ends by itself a fixed time after all
    /// the text is shown.
    fn set_auto_deadline(&mut self) {
        if self.wait == Wait::Message && self.auto && self.auto_deadline.is_none() {
            self.auto_deadline = Some(self.now_ms + self.auto_wait);
        }
    }

    pub(crate) fn end_wait(&mut self) {
        if let Some(ui) = &mut self.ui {
            ui.clear_select();
        }
        self.tasks.finish_all(&mut self.layers);
        if self.wait == Wait::Message {
            self.sync = (0, 0);
            // Read: the end of a message stops its voices.
            if let Some(side) = &mut self.sound {
                side.sound.stop_voices();
            }
        }
        self.wait = Wait::None;
        self.auto_deadline = None;
        self.ui_hidden = false;
        self.movie_stop();
        if let Some((skip, auto)) = self.sk.saved.take() {
            self.skip = skip;
            self.auto = auto;
        }
    }

    /// A click: ends a message wait or a plain click wait, or shows the rest
    /// of a message that is still being revealed. Returns whether the click
    /// was used.
    pub fn click(&mut self) -> bool {
        if self.screen_open() {
            let (x, y) = (self.config.width as i32 / 2, self.config.height as i32 / 2);
            self.input(Input::Down(x, y));
            self.input(Input::Up(x, y));
            return true;
        }
        if self.show_windows() {
            // A click on hidden windows only shows them (Read).
            return true;
        }
        if !matches!(self.wait, Wait::Message | Wait::Select | Wait::Map)
            && self.stop_running_skip()
        {
            // Read: a click while the script runs stops skip and auto.
            return true;
        }
        if self.wait == Wait::Message && self.ui_revealing() {
            // Read: a click while the text is being shown stops skip and
            // auto, shows all of the text and does not end the wait.
            self.stop_skip();
            self.auto = false;
            self.auto_deadline = None;
            if let Some(ui) = &mut self.ui {
                ui.flush(self.now_ms);
            }
            return true;
        }
        if self.wait == Wait::Message {
            // Read: a click at a message wait stops skip; when auto was on
            // it stops that too and is used up by it.
            self.skip = false;
            if self.auto {
                self.auto = false;
                self.auto_deadline = None;
                return true;
            }
        }
        match self.wait {
            Wait::Movie(_) => {
                self.end_wait();
                true
            }
            Wait::Message | Wait::Forever | Wait::Timer(_) | Wait::Effects => {
                // Read: every `wait` (modes 0 to 2 and 3 and up) is one
                // state; a left click there sets its timer to 1, so the
                // next frame ends it and runs the actions to their end.
                // Modes 3 and up have no time, so only a click ends them.
                self.end_wait();
                true
            }
            _ => false,
        }
    }

    /// The pointer moved while a choice waits: the item under it is
    /// hovered (its text takes `select color`). Nothing is picked here; a
    /// host asks [`Session::choice_at`] and calls [`Session::choose`].
    fn select_input(&mut self, ev: Input) {
        if self.wait != Wait::Select {
            return;
        }
        let (Input::Move(x, y) | Input::Down(x, y)) = ev else {
            return;
        };
        self.pointer = (x, y);
        if let Some(ui) = &mut self.ui {
            ui.select_hover(x, y);
        }
    }

    /// The number of the choice drawn under a screen point, while a choice
    /// waits (Read: a pixel of the item's `_hit` picture decides).
    pub fn choice_at(&self, x: i32, y: i32) -> Option<i32> {
        if self.wait != Wait::Select {
            return None;
        }
        let i = self.ui.as_ref()?.select_at(x, y)?;
        self.choices.get(i).map(|c| c.id)
    }

    /// The index in the choice list of the item that is hovered.
    pub fn hovered_choice(&self) -> Option<usize> {
        self.ui.as_ref().and_then(|u| u.hovered_item())
    }

    /// Picks the choice with this number. Returns false when the session is
    /// not at a choice or has no such choice.
    pub fn choose(&mut self, key: i32) -> bool {
        if self.wait != Wait::Select {
            return false;
        }
        let Some(c) = self.choices.iter().find(|c| c.id == key).copied() else {
            return false;
        };
        // The pick counter is a byte in the original: it stops at 255.
        let n = self.picks.entry(key).or_insert(0);
        *n = (*n + 1).min(255);
        if c.kind >= 0 {
            self.vm.pc = c.target as usize;
        } else {
            self.store_choice_value(c.target);
        }
        self.vm.choices.clear();
        self.choices.clear();
        self.end_wait();
        true
    }

    /// How long an auto-advanced message waits: the longer of the text time
    /// (its length in UTF-16 units times `speed * f + 1`, rounded down) and
    /// the voice. Skipping drops the voice.
    pub fn auto_wait_ms(&self, text: &str, voice_ms: u64) -> u64 {
        auto_wait_ms(
            text.encode_utf16().count(),
            self.config.message_speed,
            self.options.auto_factor,
            if self.skip { 0 } else { voice_ms },
        )
    }

    /// Register id that receives the value of a choice (Read: a constant,
    /// not an operand of the choice).
    pub const CHOICE_REGISTER: u16 = 1000;

    /// Where the script's header table puts a register id: a `@` variable
    /// (kind 0x102) or a `#` variable (0x103), and its index.
    fn header_entry(&self, id: u16) -> Option<(u16, usize)> {
        self.vm
            .script()
            .header_entries
            .iter()
            .map(|&(a, index)| ((a & 0xFFFF) as u16, (a >> 16) as u16, index as usize))
            .find(|e| e.0 == id)
            .map(|e| (e.1, e.2))
    }

    fn header_variable(&mut self, id: u16) -> Option<&mut i32> {
        match self.header_entry(id) {
            Some((0x102, i)) => self.vm.globals.get_mut(i),
            Some((0x103, i)) => self.vm.variables.get_mut(i),
            _ => None,
        }
    }

    /// The value a header register id stands for (Read: the info record of
    /// a save holds the values of ids 0 and 1); 0 when the script has no
    /// such entry.
    pub(crate) fn header_register(&self, id: u16) -> i32 {
        match self.header_entry(id) {
            Some((0x102, i)) => self.vm.globals.get(i),
            Some((0x103, i)) => self.vm.variables.get(i),
            _ => None,
        }
        .copied()
        .unwrap_or(0)
    }

    /// Writes the value of a choice into the variable the script's header
    /// table names for register 1000. A script without that entry loses the
    /// value, which is reported.
    fn store_choice_value(&mut self, value: i32) {
        match self.header_variable(Self::CHOICE_REGISTER) {
            Some(v) => *v = value,
            None => self.report(format!(
                "choice value {value}: register {} is not in the script",
                Self::CHOICE_REGISTER
            )),
        }
    }

    /// The numbers of the choices on offer.
    pub fn choice_keys(&self) -> Vec<i32> {
        self.choices.iter().map(|c| c.id).collect()
    }

    // ---- running ----

    /// Runs one frame. Returns false once the script has quit.
    pub fn frame(&mut self) -> Result<bool> {
        if self.quit {
            return Ok(false);
        }
        self.now_ms += self.config.frame_ms.max(1) as u64;
        self.auto_hide_step();
        self.sound_sync();
        self.skip_poll();
        self.movie_step();
        self.notice_step();
        if self.screen_open() {
            // The scene and the script stand still under a screen, but for
            // a custom state that asked for the objects to move on.
            self.step_under_state();
            if let Some(step) = self.with_top(|sc, ctx| sc.frame(ctx)) {
                self.apply_step(step);
            }
            self.dress_after();
            return Ok(!self.quit);
        }
        self.effects_after();
        self.step_scene();
        if self.wait == Wait::Map {
            self.map_hover();
            self.pmap_frame();
        }
        if self
            .flash
            .as_ref()
            .is_some_and(|f| self.now_ms >= f.end_ms())
        {
            self.flash = None;
        }
        if self.wait == Wait::Message {
            let (f, skip) = (self.options.text_speed, self.skip);
            if let Some(ui) = &mut self.ui {
                ui.step(self.now_ms, f, skip);
            }
            if !self.ui_revealing() {
                self.set_auto_deadline();
            }
        }
        if let Some(ui) = &mut self.ui {
            ui.gauge_step(self.now_ms);
        }
        let ended = match self.wait {
            Wait::Timer(d) | Wait::Movie(d) => self.now_ms >= d,
            // The animation is over and the effects wait is done (the
            // gauge wait is that wait with the animation added).
            Wait::Gauge(d) => self.now_ms >= d && !self.tasks.running() && self.view.settled(),
            // A running transition does not hold this wait.
            Wait::Effects => !self.tasks.running() && self.view.settled(),
            Wait::Message => self.auto_deadline.is_some_and(|d| self.now_ms >= d),
            _ => false,
        };
        if ended {
            self.end_wait();
        }
        if self.wait == Wait::None && self.flash.is_none() {
            self.engine_step()?;
        }
        self.info_window_step();
        Ok(!self.quit)
    }

    /// Moves the transition, the layer actions, the eyes and the view on to
    /// the clock. Returns whether the picture changed.
    fn step_scene(&mut self) -> bool {
        let progress = |s: &Session| s.transition.as_ref().map(|t| t.p);
        let before = (progress(self), self.view.cur);
        self.step_transition();
        self.tasks.step(&mut self.layers, self.now_ms);
        let blinked = self.step_blinks();
        let dirty = std::mem::take(&mut self.tasks.dirty) || blinked;
        if dirty {
            self.live = true;
        }
        for n in std::mem::take(&mut self.tasks.notes) {
            self.report(n);
        }
        self.step_view();
        let trailing = self.step_afterimage();
        dirty || trailing || before != (progress(self), self.view.cur)
    }

    /// While a custom state is on top and its last `update` called
    /// `UpdateObject`, the scene moves on for it.
    fn step_under_state(&mut self) {
        if self.screens.last().is_none_or(|s| s.name() != "state") {
            return;
        }
        let asked = self
            .lua
            .host
            .as_mut()
            .is_some_and(|h| std::mem::take(&mut h.state.update_used));
        if !asked {
            return;
        }
        let changed = self.step_scene();
        if changed {
            self.lua_scene();
        }
        if let Some(h) = &mut self.lua.host {
            h.state.objects_changed = changed;
        }
    }

    /// Jumps the clock over a stretch where nothing can happen.
    fn idle_skip(&mut self, limit: u64, blocked_too: bool) {
        let moving = self.tasks.running() || self.transition.is_some() || self.view.busy();
        if moving {
            return;
        }
        // Not past the next change of a notice window.
        let notice = self.notices.as_ref();
        let limit = match notice.and_then(|n| n.next_change(self.now_ms)) {
            Some(t) => t.min(limit),
            None => limit,
        };
        if let Some(f) = &self.flash {
            // Nothing else happens during a flash, but the "on" and "off"
            // halves are visible; stop at the half boundaries.
            let into = (self.now_ms - f.start_ms) % 100;
            let next = self.now_ms + if into < 50 { 50 - into } else { 100 - into };
            let target = next.min(f.end_ms()).min(limit);
            let fm = self.config.frame_ms.max(1) as u64;
            if target > self.now_ms + fm {
                self.now_ms = target - fm;
            }
            return;
        }
        let target = match self.wait {
            Wait::Timer(d) | Wait::Movie(d) | Wait::Gauge(d) => d.min(limit),
            Wait::Message if self.ui_revealing() => {
                let t = self
                    .ui
                    .as_ref()
                    .and_then(|u| u.next_reveal_ms(self.options.text_speed))
                    .unwrap_or(limit);
                t.min(limit)
            }
            Wait::Message => match self.auto_deadline {
                Some(d) => d.min(limit),
                None if blocked_too => limit,
                None => return,
            },
            Wait::Select | Wait::Forever | Wait::Map if blocked_too => limit,
            _ => return,
        };
        let fm = self.config.frame_ms.max(1) as u64;
        if target > self.now_ms + fm {
            self.now_ms = target - fm;
        }
    }

    /// Runs frames until the script waits for a click or a choice, quits,
    /// or `max_ms` of virtual time have passed.
    pub fn run_until_blocked(&mut self, max_ms: u64) -> Result<Stop> {
        let limit = self.now_ms.saturating_add(max_ms);
        loop {
            if self.quit {
                return Ok(Stop::Quit);
            }
            if self.screen_open() {
                return Ok(Stop::Screen);
            }
            match self.wait {
                Wait::Message if !self.ui_revealing() => return Ok(Stop::Message),
                Wait::Select => return Ok(Stop::Select),
                Wait::Forever => return Ok(Stop::Forever),
                Wait::Map => return Ok(Stop::Map),
                _ => {}
            }
            if self.now_ms >= limit {
                return Ok(Stop::Time);
            }
            self.idle_skip(limit, false);
            self.frame()?;
        }
    }

    /// Lets `ms` of virtual time pass, whatever the script waits for.
    pub fn advance(&mut self, ms: u64) -> Result<()> {
        let limit = self.now_ms.saturating_add(ms);
        while self.now_ms < limit && !self.quit {
            self.idle_skip(limit, true);
            self.frame()?;
        }
        Ok(())
    }

    fn arg_text(&self, n: usize) -> Result<Option<String>> {
        self.vm.arg_str(n)
    }

    /// Fetches from the VM and runs one engine opcode.
    fn engine_step(&mut self) -> Result<()> {
        let fetched = loop {
            let f = self.vm.fetch()?;
            if self.trace {
                let mut c = trace_call(&self.vm, &f);
                c.tick = Some(self.now_ms);
                self.calls.push(c);
            }
            // A label mark: the engine fetches on in the same frame.
            if !matches!(f, Fetched::Label(_)) {
                break f;
            }
        };
        match fetched {
            Fetched::Label(_) => {}
            Fetched::Reset => {
                self.reset_engine();
                self.go_to_title();
            }
            Fetched::Quit | Fetched::Close => {
                self.quit = true;
                self.events.push(Event::Quit);
            }
            Fetched::Message(m) => {
                let sc = self.vm.script();
                // `\A` and `\B` are replaced in the text and the name
                // (Read); the trace keeps the script's own text.
                let text = sc.message(m.message as usize).map_err(vm_error)?;
                let text = self.options.hero.expand(&text);
                let name = match usize::try_from(m.name) {
                    Ok(n) if m.kind >= 1 => {
                        Some(self.options.hero.expand(&sc.name(n).map_err(vm_error)?))
                    }
                    _ => None,
                };
                // Kind 3 adds a face: a string of the constants table
                // (Read; no game of the set uses kind 3, so this is only
                // tested with scripts built in code).
                let face = match usize::try_from(m.extra) {
                    Ok(i) if m.kind == 3 => sc.string(bsxx_format::script::CONSTANT_TABLE, i).ok(),
                    _ => None,
                };
                // Read: the voices of a message are the constants its
                // opcode lists (kinds 2 and 3).
                let voices: Vec<String> = m
                    .names
                    .iter()
                    .filter_map(|&i| {
                        sc.string(bsxx_format::script::CONSTANT_TABLE, i as usize)
                            .ok()
                    })
                    .collect();
                // Read: a message shows the message window when it is
                // hidden, and the windows that follow it.
                if !self.windows[0] {
                    self.set_window(0, true);
                }
                self.note_message(m.message as usize);
                // Read: `sync` shows the next messages together. All but
                // the last let the script go on; the auto wait is the
                // longest of the group.
                let (count, left) = self.sync;
                let slot = (count > 0).then(|| (count as i32 - left - 1).max(0) as usize);
                let last = left <= 0;
                self.sync = if last && self.skip {
                    (0, 0)
                } else {
                    (count, left - 1)
                };
                let voice_ms = self.start_voices(&voices);
                let wait = self.auto_wait_ms(&text, voice_ms);
                self.auto_wait = match slot {
                    Some(1..) => self.auto_wait.max(wait),
                    _ => wait,
                };
                self.message = Some((name.clone(), text.clone()));
                let (now, speed, skip) = (self.now_ms, self.options.text_speed, self.skip);
                let notes = match &mut self.ui {
                    Some(ui) => match slot {
                        Some(n) => {
                            ui.set_group_message(n, name.as_deref(), &text, now, speed, skip)
                        }
                        None => ui.set_message(name.as_deref(), &text, now, speed, skip),
                    },
                    None => Vec::new(),
                };
                for n in notes {
                    self.report(n);
                }
                self.show_face(face.as_deref());
                self.events.push(Event::Message { name, text });
                if !self.skip && last {
                    self.wait = Wait::Message;
                    if !self.ui_revealing() {
                        self.set_auto_deadline();
                    }
                }
            }
            Fetched::Engine { opcode, operands } => self.engine_opcode(opcode, &operands)?,
        }
        Ok(())
    }

    /// Shows or hides window `w` and the windows `[follow window view]`
    /// lists for it (Read: one level). Hiding the message window erases
    /// its text.
    fn set_window(&mut self, w: usize, on: bool) {
        let follow = self.ui.as_ref().map_or(0, |ui| ui.cfg.follow[w]);
        for i in 0..4 {
            if i == w || follow & (1 << i) != 0 {
                self.windows[i] = on;
            }
        }
        if !on && !self.windows[0] {
            if let Some(ui) = &mut self.ui {
                ui.clear_message();
            }
        }
    }

    fn engine_opcode(&mut self, opcode: u8, operands: &[u8]) -> Result<()> {
        match opcode {
            0x1E => {
                let (name, kind) = (self.arg_text(1)?, self.vm.arg(2)?);
                match name {
                    Some(n) => self.load_layer(kind, &n, 0, 0),
                    None => self.report("image_load without a file name"),
                }
            }
            0x1F => {
                let (name, kind) = (self.arg_text(1)?, self.vm.arg(2)?);
                let (a3, a4) = (self.vm.arg(3)?, self.vm.arg(4)?);
                match name {
                    Some(n) => {
                        self.load_layer(kind, &n, a3, a4);
                        // A character picture takes them as its position.
                        if kind == 3 && n.chars().count() >= 4 {
                            let key = bustup_key(&n);
                            let at = self.layers.slots.iter().position(|s| {
                                s.kind == 3 && !s.is_free() && bustup_key(&s.name) == key
                            });
                            if let Some(p) = at {
                                let s = &mut self.layers.slots[p];
                                (s.x, s.y) = (a3, a4);
                            }
                        }
                    }
                    None => self.report("image_load_ex without a file name"),
                }
            }
            0x20 => {
                let (a, b) = (self.vm.arg(1)?, self.vm.arg(2)?);
                match (self.layers.index(a), self.layers.index(b)) {
                    (Some(x), Some(y)) if x != y => self.layers.swap(x, y),
                    _ => self.report(format!("layer_swap({a}, {b}) on missing or equal layers")),
                }
            }
            0x21 => {
                let (layer, name) = (self.vm.arg(1)?, self.arg_text(2)?);
                match (self.layers.index(layer), name) {
                    (Some(p), Some(n)) if !self.layers.slots[p].is_free() => {
                        self.mark_cg(&n);
                        if p == 0 {
                            self.colour.background =
                                crate::tint::of_background(self.game_cfg(), &n);
                        }
                        self.set_picture(p, &n)
                    }
                    _ => self.report(format!("image_replace on layer {layer}")),
                }
            }
            0x22 => {
                let (layer, mode) = (self.vm.arg(1)?, self.vm.arg(2)?);
                match self.layers.index(layer) {
                    Some(p) => match mode {
                        -1 => self.free_slot(p),
                        0 => self.layers.slots[p].state = State::Hidden,
                        1 => self.layers.slots[p].state = State::Visible,
                        _ => {}
                    },
                    None => self.report(format!("layer_show on missing layer {layer}")),
                }
            }
            0x23 => self.layer_action()?,
            0x24 => {
                let (kind, a, b) = (self.vm.arg(1)?, self.vm.arg(2)?, self.vm.arg(3)?);
                if (0..=4).contains(&kind) {
                    let p = self.layers.push(0xE0 + kind as u32, "");
                    self.layers.slots[p].effect = Some((kind, a, b));
                } else {
                    self.report(format!("screen effect {kind}"));
                }
            }
            0x25 => {
                if let Some(n) = self.arg_text(1)? {
                    self.mark_cg(&n);
                    self.events.push(Event::CgSeen(n));
                }
            }
            0x26 => {
                let (w, on) = (self.vm.arg(1)?, self.vm.arg(2)?);
                if self.lua.windows.show(w, on != 0) {
                    return Ok(());
                }
                match usize::try_from(w).ok().filter(|&w| w < 4) {
                    Some(w) => self.set_window(w, on != 0),
                    None => self.report(format!("window_show({w}, {on})")),
                }
            }
            0x27 => {
                let (id, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
                self.commit(id, time, None);
            }
            0x28 => {
                let (id, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
                let rule = match self.arg_text(3)? {
                    Some(n) => self.fetch_picture(&n).and_then(|p| self.rule_canvas(&p)),
                    None => None,
                };
                self.commit(id, time, rule);
            }
            0x29 => {
                let layer = self.vm.arg(1)?;
                if layer < 0 {
                    self.tasks.finish_all(&mut self.layers);
                } else if let Some(p) = self.layers.index(layer) {
                    let id = self.layers.slots[p].id;
                    self.tasks.finish_slot(&mut self.layers, id);
                }
            }
            0x2A => self.view_op()?,
            0x2B => {
                let (r, g, b, count) = (
                    self.vm.arg(1)?,
                    self.vm.arg(2)?,
                    self.vm.arg(3)?,
                    self.vm.arg(4)?,
                );
                self.start_flash(r, g, b, count);
            }
            0x2C..=0x32 | 0x3E => {
                let (name, args) = opcodes::engine_opcode(opcode).unwrap_or(("?", &[]));
                let args = trace_args(&self.vm, args);
                self.sound_opcode(opcode, &args);
                self.events.push(Event::Sound { opcode, name, args });
            }
            0x34 => {
                self.choices = self.vm.choices.clone();
                let list: Vec<(i32, String)> = self
                    .choices
                    .iter()
                    .map(|c| {
                        let text = usize::try_from(c.extra)
                            .ok()
                            .and_then(|i| self.vm.script().message(i).ok())
                            .unwrap_or_default();
                        (c.id, text)
                    })
                    .collect();
                if list.is_empty() {
                    self.report("select without choices");
                } else {
                    let kind = self.choices.first().map_or(0, |c| c.kind);
                    let texts: Vec<String> = list.iter().map(|(_, t)| t.clone()).collect();
                    let counts: Vec<u8> = list
                        .iter()
                        .map(|(id, _)| self.picks.get(id).copied().unwrap_or(0).min(255) as u8)
                        .collect();
                    let notes = match &mut self.ui {
                        Some(ui) => ui.set_select(kind, &texts, &counts),
                        None => Vec::new(),
                    };
                    for n in notes {
                        self.report(n);
                    }
                    self.events.push(Event::Select(list));
                    self.choice_opens();
                    self.wait = Wait::Select;
                }
            }
            0x35 => {
                let (mode, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
                let ms = time.max(0) as u64 * 100;
                match mode {
                    0 => self.wait = Wait::Timer(self.now_ms + ms),
                    1 => {
                        self.skip = false;
                        self.auto = false;
                        self.wait = Wait::Timer(self.now_ms + ms);
                    }
                    2 => {
                        if time == 0 {
                            self.skip = false;
                            self.auto = false;
                        }
                        self.wait = Wait::Effects;
                    }
                    m if m >= 3 => self.wait = Wait::Forever,
                    m => self.report(format!("wait mode {m}")),
                }
            }
            0x36 => {
                let n = operands
                    .get(..4)
                    .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .unwrap_or(0);
                if n < 0 {
                    // The end of a replayed scene: the next one, or back
                    // to the museum (Read).
                    if self.replay.is_some() {
                        self.next_replay();
                    }
                } else if let Ok(name) = self.vm.script().label_name(n as usize) {
                    // Read: the number is one of the label table.
                    self.mark_scene(&name);
                }
                self.events.push(Event::SceneMark(n));
            }
            0x37 => match self.arg_text(1)? {
                Some(cmd) => {
                    if cmd.trim().eq_ignore_ascii_case("custom map") {
                        self.custom_map();
                        return Ok(());
                    }
                    if cmd.trim().eq_ignore_ascii_case("map") {
                        self.plain_map();
                        return Ok(());
                    }
                    if self.old_command(&cmd) {
                        return Ok(());
                    }
                    if self.open_named(&cmd) {
                        return Ok(());
                    }
                    // A custom state that did not open was reported.
                    if self.lua.host.is_some() && crate::screens::state_name(&cmd).is_some() {
                        return Ok(());
                    }
                    if crate::expr::assign(&mut self.vm, &mut self.db, &cmd) {
                        self.lua_dirty();
                        return Ok(());
                    }
                    let handled = match self.host.as_mut() {
                        Some(h) => h.system(&cmd, self.rng.as_mut()),
                        None => false,
                    };
                    if !handled {
                        self.report(format!("system command {cmd:?}"));
                        self.events.push(Event::System(cmd));
                    }
                }
                None => self.report("system without a command"),
            },
            0x39 => self.image_change()?,
            0x3F => self.attach()?,
            0x40 => {
                if let Some(s) = self.arg_text(1)? {
                    self.events.push(Event::System2(s));
                }
            }
            0x41 => {
                if let Some(s) = self.arg_text(1)? {
                    self.events.push(Event::Lua(s.clone()));
                    self.with_lua(|h, c| h.run(c, &s));
                    self.lua_dirty();
                }
            }
            op => self.report(format!("engine opcode {op:#04x}")),
        }
        Ok(())
    }

    fn view_op(&mut self) -> Result<()> {
        let (mode, time) = (self.vm.arg(1)?, self.vm.arg(2)?);
        let (a3, a4) = (self.vm.arg(3)?, self.vm.arg(4)?);
        let dur = time as f64 * 100.0;
        match mode {
            0 => {
                // Look at the anchor of a layer: the name of the picture
                // in layer `a3` is looked up in the camera table; a layer
                // that is not there or a name that is not listed gives
                // (0, 0). A non-zero `a4` waits like an effects wait
                // (Read).
                let at = self.camera_anchor(a3);
                self.move_view((-at.0, -at.1), dur);
                if a4 != 0 {
                    self.wait = Wait::Effects;
                }
            }
            1 => self.move_view((a3.wrapping_neg(), a4.wrapping_neg()), dur),
            2 => {
                // Read: the new target is the old one moved back by (a3, a4).
                let t = self.view.target;
                self.move_view((t.0.wrapping_sub(a3), t.1.wrapping_sub(a4)), dur);
            }
            3..=5 => {
                // Read: with the wipe switch off the shake type is set to
                // none, which also stops a shake that runs.
                let on = self.wipe_on();
                let v = &mut self.view;
                v.shake = if on { (mode - 2) as u8 } else { 0 };
                v.shake_start_ms = self.now_ms;
                v.shake_dur_ms = dur;
                v.next_step_ms = self.now_ms + self.config.view_step_ms.max(1) as u64;
            }
            m => self.report(format!("view mode {m}")),
        }
        Ok(())
    }
}
