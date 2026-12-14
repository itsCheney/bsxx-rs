//! The dress state in the session: the stage a character picture starts
//! at, the seen flags, the ways to open the screen, saves, new game. Tiny
//! synthetic pictures; the real game is used when BSXX_GAME is set.

use super::*;
use crate::layers::State;
use crate::screens::dress::DressScreen;
use crate::screens::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use bsxx_format::save::{CommonSave, SlotSave};

const CFG: &str = "[bustup setting]\nmax strip = 4\n\
    ch1 max wear no = 3\nch1 displayed wear = 1\nch1 nude = 3\n\
    ch2 max wear no = 1\nch2 displayed wear = 1\nch2 nude = 0\n\
    [dress screen]\nbase = base\n\
    [system button]\ndress = dbtn, 4, 5, 6, game\n\
    [game menu]\nbase pos = 0, 2\nsync button pos = 1\n";

/// The red value of a body picture: 10 times its stage plus the costume.
fn body(v: u8) -> Picture {
    let mut p = solid(4, 4, [v, 0, 0, 255]);
    p.parts[0].blend = BLEND_COPY;
    p
}

fn assets() -> MemAssets {
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("base", solid(W, H, [0, 0, 9, 255]));
    m.add("dbtn", solid(3, 8, [1, 1, 1, 255]));
    // Costume 1 has stages 0, 1 and 3; costume 3 has 0 and 3; costume 2
    // has none (the picture is missing).
    for (name, v) in [
        ("bu01f0011a", 10),
        ("bu01f1011a", 20),
        ("bu01f3011a", 40),
        ("bu01f0031a", 50),
        ("bu01f3031a", 70),
    ] {
        m.add(name, body(v));
    }
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    m
}

fn dress_session() -> Session {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1F, &[S("bu01f0011a11"), I(3), I(0), I(0)]);
    a.label("prologue");
    a.engine(0x27, &[I(0), I(0)]);
    a.quit();
    let mut s = session(&a, assets());
    s.load_layer(1, "bg", 0, 0);
    s.load_layer(3, "bu01f0011a11", 0, 0);
    s.commit(0, 0, None);
    s
}

fn red(s: &Session) -> u8 {
    // The compositor may be one off; the values are tens.
    ((px(&s.snapshot_scene(), 1, 1)[0] as u32 + 5) / 10 * 10) as u8
}

#[test]
fn the_state_starts_from_the_cfg() {
    let s = dress_session();
    assert_eq!(s.options.dress.characters(), 2);
    assert_eq!(s.config.outfit_stages, 4);
    assert_eq!(red(&s), 10);
}

#[test]
fn stage_precedence_and_upward_search_in_the_loaded_picture() {
    let mut s = dress_session();
    let set = |s: &mut Session, f: &dyn Fn(&mut crate::dress::DressState)| {
        f(&mut s.options.dress);
        s.reload_bustups();
    };
    // The costume's own stage; 2 has no picture, so the search goes up to 3.
    set(&mut s, &|d| d.set_stage(0, 1, 1));
    assert_eq!(red(&s), 20);
    set(&mut s, &|d| d.set_stage(0, 1, 2));
    assert_eq!(red(&s), 40);
    // The character's all-costumes stage (element 0, k means stage k-1) beats it.
    set(&mut s, &|d| d.set_stage(0, 0, 2));
    assert_eq!(red(&s), 20);
    // The global stage beats that.
    set(&mut s, &|d| d.global = 4);
    assert_eq!(red(&s), 40);
    // Global off again: the all-costumes stage rules.
    set(&mut s, &|d| d.global = 0);
    assert_eq!(red(&s), 20);
    // A start above the last stage keeps the name's digit.
    set(&mut s, &|d| d.global = 6);
    assert_eq!(red(&s), 10);
}

#[test]
fn a_base_body_costume_ignores_the_stage_of_the_costume() {
    let mut s = dress_session();
    s.load_layer(3, "bu01f0031a11", 0, 0);
    s.commit(0, 0, None);
    assert_eq!(red(&s), 50);
    s.options.dress.set_stage(0, 3, 3);
    s.options.dress.set_stage(0, 0, 4);
    s.reload_bustups();
    assert_eq!(red(&s), 50);
    // Only the global stage moves it.
    s.options.dress.global = 4;
    s.reload_bustups();
    assert_eq!(red(&s), 70);
}

#[test]
fn reloading_changes_the_committed_scene_and_keeps_hidden_layers_hidden() {
    let mut s = dress_session();
    s.options.dress.global = 2;
    s.reload_bustups();
    assert_eq!(red(&s), 20);
    assert_eq!(s.snapshot().rgba[..4], s.snapshot_scene().rgba[..4]);
    let p = s
        .layers
        .slots
        .iter()
        .position(|l| l.kind == 3)
        .expect("a character layer");
    s.layers.slots[p].state = State::Hidden;
    s.options.dress.global = 3;
    s.reload_bustups();
    assert_eq!(s.layers.slots[p].state, State::Hidden);
}

#[test]
fn loading_a_picture_marks_the_costume_seen() {
    let mut s = dress_session();
    assert!(s.options.dress.is_seen(0, 1));
    assert!(!s.options.dress.is_seen(0, 2));
    s.load_layer(3, "bu01f0021a11", 0, 0);
    assert!(s.options.dress.is_seen(0, 2));
    // The seen bytes are what common.dat gets.
    assert_eq!(s.save_common().costume_seen[0], [1, 1, 1, 0]);
}

#[test]
fn saves_keep_the_dress_state() {
    let mut s = dress_session();
    s.options.dress.set_stage(0, 1, 2);
    s.options.dress.set_stage(1, 0, 5);
    s.options.dress.global = 3;
    s.options.dress.view = [0.5f32.to_bits(), 3];
    let save = s.save_slot();
    assert_eq!(save.counters, [0.5f32.to_bits(), 3, 3]);
    assert_eq!(save.costume_stage, [vec![0, 2, 0, 0], vec![5, 0]]);
    let bytes = save.write();
    let layout = bsxx_format::save::SlotLayout::guess(&bytes).unwrap();
    let back = SlotSave::read(&bytes, &layout).unwrap();
    assert_eq!(back.costume_stage, save.costume_stage);
    let mut t = dress_session();
    t.load_slot(&back).unwrap();
    assert_eq!(t.options.dress.global, 3);
    assert_eq!(t.options.dress.view, [0.5f32.to_bits(), 3]);
    assert_eq!(t.options.dress.stage_bytes(), s.options.dress.stage_bytes());
    // The common file carries the seen bytes the other way.
    s.load_layer(3, "bu01f0021a11", 0, 0);
    let c = s.save_common();
    let bytes = c.write();
    let layout = bsxx_format::save::CommonLayout::guess(&bytes).unwrap();
    let c = CommonSave::read(&bytes, &layout).unwrap();
    let mut u = dress_session();
    u.load_common(&c).unwrap();
    assert!(u.options.dress.is_seen(0, 2));
}

/// Closes with a reset to the label the title's start button uses.
struct Starter;

impl Screen for Starter {
    fn name(&self) -> &str {
        "starter"
    }
    fn frame(&mut self, _: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }
    fn input(&mut self, ctx: &mut ScreenCtx, _: Input) {
        ctx.close(ScreenResult::ResetJump("prologue".to_string()));
    }
    fn draw(&self, _: &DrawCtx, _: &mut Canvas) {}
}

#[test]
fn a_new_game_clears_the_stages_and_keeps_the_seen_bytes() {
    let mut s = dress_session();
    s.load_layer(3, "bu01f0021a11", 0, 0);
    s.options.dress.set_stage(0, 1, 2);
    s.options.dress.global = 3;
    s.open_screen(Box::new(Starter));
    s.input(Input::Key(KeyCode::Enter));
    assert!(!s.screen_open());
    assert_eq!(s.options.dress.global, 0);
    assert_eq!(s.options.dress.stage(0, 1), 0);
    assert!(s.options.dress.is_seen(0, 2));
}

#[test]
fn f7_opens_the_screen_only_where_the_gates_allow() {
    let mut s = dress_session();
    s.input(Input::Key(KeyCode::Other(crate::session::KEY_F7)));
    assert_eq!(s.screen_names(), ["dress"]);
    // Not from the title or on top of another screen.
    s.input(Input::Key(KeyCode::Other(crate::session::KEY_F7)));
    assert_eq!(s.screen_names(), ["dress"]);
    // Right click leaves; the screen reloads the pictures on the way out.
    s.options.dress.set_stage(0, 1, 1);
    s.input(Input::RightDown(1, 1));
    assert!(!s.screen_open());
    assert_eq!(red(&s), 20);
    // Not while a layer action runs.
    s.tasks.add(crate::actions::Task {
        slot: 1,
        kind: 1999,
        start_ms: 0,
        dur_ms: 1000.0,
        motion: crate::actions::Motion::Instant,
        count: 1,
    });
    assert!(!s.open_dress());
}

#[test]
fn the_digit_keys_set_the_global_stage() {
    let mut s = dress_session();
    s.input(Input::Key(KeyCode::Other(0x32)));
    assert_eq!(s.options.dress.global, 2);
    assert_eq!(red(&s), 20);
    // The same digit again changes nothing; 0 turns it off; too large is
    // ignored.
    s.input(Input::Key(KeyCode::Other(0x30)));
    assert_eq!(s.options.dress.global, 0);
    s.input(Input::Key(KeyCode::Other(0x39)));
    assert_eq!(s.options.dress.global, 0);
    s.input(Input::Key(KeyCode::Other(0x34)));
    assert_eq!(s.options.dress.global, 4);
}

#[test]
fn the_game_menu_button_opens_the_screen_on_release() {
    let mut s = dress_session();
    // The button is at 5,6 plus the menu's 0,2; the menu window must show.
    s.input(Input::Down(6, 9));
    s.input(Input::Up(6, 9));
    assert!(!s.screen_open());
    s.windows[1] = true;
    s.input(Input::Down(1, 1));
    s.input(Input::Up(6, 9));
    assert!(!s.screen_open(), "the press began elsewhere");
    s.input(Input::Down(6, 9));
    s.input(Input::Up(6, 9));
    assert_eq!(s.screen_names(), ["dress"]);
}

#[test]
fn the_screen_opens_with_the_pictures_on_screen() {
    let mut s = dress_session();
    assert!(s.open_named("open dress"));
    assert_eq!(s.options.dress.live, ["bu01f0011a11"]);
    // A script `open dress` is not gated; and the screen builds from cfg.
    let mut ctx_rig =
        crate::screens::testkit::Rig::new(crate::screens::testkit::vm_after(&[], &[]), CFG, (W, H));
    ctx_rig.assets = assets();
    assert!(DressScreen::open(&mut ctx_rig.ctx()).is_some());
}

/// The real game: the tables have the sizes of the real common.dat and a
/// real slot round trips with its dress bytes.
#[test]
fn real_game_tables_match_the_saves() {
    let (Ok(game), Ok(dir)) = (std::env::var("BSXX_GAME"), std::env::var("BSXX_SAVE_DIR")) else {
        return;
    };
    let (files, _) = bsxx_format::game::resolve(std::path::Path::new(&game)).unwrap();
    let vm = Vm::new(Script::parse(files.read("bsxx.dat").unwrap()).unwrap()).unwrap();
    let cfg = Config {
        width: 1024,
        height: 768,
        ..Config::default()
    };
    let mut s = Session::new(vm, Box::new(crate::picture::GameAssets::new(files)), cfg);
    let data = std::fs::read(std::path::Path::new(&dir).join("common.dat")).unwrap();
    let common = CommonSave::read(
        &data,
        &bsxx_format::save::CommonLayout::guess(&data).unwrap(),
    )
    .unwrap();
    let lens: Vec<usize> = common.costume_seen.iter().map(Vec::len).collect();
    assert_eq!(lens, [12, 12, 12, 11, 8]);
    assert_eq!(s.options.dress.characters(), 5);
    s.load_common(&common).unwrap();
    assert_eq!(s.options.dress.seen_bytes(), common.costume_seen);
    assert_eq!(s.save_common().write(), data);
    assert!(s.open_named("open dress"));
}
