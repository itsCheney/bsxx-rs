//! The custom map phase and the button objects, on tiny synthetic data.

use super::*;
use crate::picture::HitMask;
use crate::screens::Input;
use bsxx_format::save::{SlotLayout, SlotSave};
use std::path::{Path, PathBuf};

const CFG: &str = "[button object]\nbtn = 7\nother = 9\n\n[custom map phase]\nresult = #select_value\n\n[main window]\nthumbnail ratio = 0.5\n";

fn is_red(p: [u8; 4]) -> bool {
    p[0] > 200 && p[1] == 0
}

fn is_green(p: [u8; 4]) -> bool {
    p[1] > 200 && p[0] == 0
}

/// A strip of two 2x2 frames: red on top, green below.
fn strip() -> Picture {
    let mut p = solid(2, 4, [255, 0, 0, 255]);
    for px in p.parts[0].rgba[2 * 2 * 4..].chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 255, 0, 255]);
    }
    p
}

fn assets(cfg: &str) -> MemAssets {
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("btn", strip());
    m.add("other", strip());
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    m
}

/// Background, a button at (2, 1), the phase, then a message.
fn script() -> Asm {
    script_with(&["btn"])
}

fn script_with(buttons: &[&str]) -> Asm {
    let mut a = Asm::new();
    a.variables.push("select_value".into());
    a.engine(0x1E, &[S("bg"), I(1)]);
    for b in buttons {
        a.engine(0x1F, &[S(b), I(0xA0), I(2), I(1)]);
    }
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x37, &[S("custom map")]);
    a.message("after");
    a.quit();
    a
}

fn new_session(cfg: &str, m: MemAssets) -> Session {
    let _ = cfg;
    let mut s = session(&script(), m);
    s.vm.variables = vec![0; 4];
    s
}

fn mapped(cfg: &str) -> Session {
    let mut s = new_session(cfg, assets(cfg));
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bsxx-map-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn hover_shows_frame_one_and_gives_the_value() {
    let mut s = mapped(CFG);
    assert!(s.map_active());
    assert!(is_red(px(&s.snapshot(), 2, 1)));
    s.input(Input::Move(3, 2));
    assert_eq!(s.vm.variables[0], 7);
    assert!(is_green(px(&s.snapshot(), 2, 1)));
    // Leaving puts frame 0 back; the value stays.
    s.input(Input::Move(7, 5));
    assert!(is_red(px(&s.snapshot(), 2, 1)));
    assert_eq!(s.vm.variables[0], 7);
    // A frame with the pointer away keeps it so.
    s.advance(50).unwrap();
    assert!(is_red(px(&s.snapshot(), 2, 1)));
}

#[test]
fn click_on_an_icon_ends_the_phase_and_restores_skip_and_auto() {
    let mut s = new_session(CFG, assets(CFG));
    s.auto = true;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    assert!(!s.auto, "auto is cleared while the phase waits");
    // A click on empty ground does nothing.
    s.input(Input::Down(7, 5));
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Map);
    // Neither does the click helper of the tools.
    assert!(!s.click());
    s.input(Input::Down(2, 1));
    assert!(!s.map_active());
    assert!(s.auto);
    assert_eq!(s.vm.variables[0], 7);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
}

#[test]
fn the_mask_decides_the_hit() {
    let mut m = assets(CFG);
    // Only the top-left pixel of the 2x2 frame counts.
    m.masks.insert(
        "btn_hit".into(),
        HitMask {
            width: 2,
            height: 2,
            hit: vec![true, false, false, false],
        },
    );
    let mut s = new_session(CFG, m);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s.input(Input::Move(3, 2));
    assert_eq!(s.vm.variables[0], 0);
    s.input(Input::Down(3, 2));
    assert!(s.map_active());
    s.input(Input::Down(2, 1));
    assert!(!s.map_active());
    assert_eq!(s.vm.variables[0], 7);
}

#[test]
fn the_topmost_hit_wins() {
    let a = script_with(&["btn", "other"]);
    let mut s = session(&a, assets(CFG));
    s.vm.variables = vec![0; 4];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s.input(Input::Move(2, 1));
    assert_eq!(s.vm.variables[0], 9);
}

#[test]
fn a_button_missing_from_the_cfg_fails() {
    let cfg = "[button object]\nother = 9\n\n[custom map phase]\nresult = #select_value\n";
    let mut s = mapped(cfg);
    assert!(s.unsupported.keys().any(|k| k.contains("not in bsxx.cfg")));
    s.input(Input::Move(3, 2));
    s.input(Input::Down(3, 2));
    assert!(s.map_active());
}

#[test]
fn the_old_programs_take_a_button_missing_from_the_cfg_as_value_zero() {
    // Script 3.1 (2014 and 2016): no error, value 0, two frames.
    let cfg = "[button object]\nother = 9\n\n[custom map phase]\nresult = #select_value\n";
    let mut script = script().build();
    script.version = (3, 1);
    let mut s = Session::new(Vm::new(script).unwrap(), Box::new(assets(cfg)), config());
    s.vm.variables = vec![0; 4];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    assert!(!s.unsupported.keys().any(|k| k.contains("not in bsxx.cfg")));
    s.input(Input::Move(3, 2));
    s.input(Input::Down(3, 2));
    assert!(!s.map_active());
    assert_eq!(s.vm.variables[0], 0);
}

#[test]
fn script_three_two_fails_a_button_missing_from_the_cfg() {
    // The 2018 program (3.2) has no default there, and 館 (2020, also 3.2)
    // reports it, so 3.2 is not taken as the old case.
    let cfg = "[button object]\nother = 9\n\n[custom map phase]\nresult = #select_value\n";
    let mut script = script().build();
    script.version = (3, 2);
    let mut s = Session::new(Vm::new(script).unwrap(), Box::new(assets(cfg)), config());
    s.vm.variables = vec![0; 4];
    s.run_until_blocked(1000).unwrap();
    assert!(s.unsupported.keys().any(|k| k.contains("not in bsxx.cfg")));
}

#[test]
fn a_missing_result_variable_lets_the_script_go_on() {
    let cfg = "[button object]\nbtn = 7\n\n[custom map phase]\nresult = #nothing\n";
    let mut s = new_session(cfg, assets(cfg));
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(!s.map_active());
}

#[test]
fn entering_saves_slot_zero_in_mode_nine_and_loading_goes_back() {
    let dir = temp_dir("auto");
    let mut s = new_session(CFG, assets(CFG));
    s.options.save_dir = Some(dir.clone());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    let data = std::fs::read(dir.join("no000")).expect("auto save");
    let save = SlotSave::read(&data, &SlotLayout::guess(&data).unwrap()).unwrap();
    assert_eq!(save.ui_mode, 9);
    assert!(!save.thumbnail.is_empty());

    let mut t = new_session(CFG, assets(CFG));
    t.options.save_dir = Some(dir.clone());
    t.load_slot(&save).unwrap();
    assert!(t.map_active());
    assert_eq!(t.run_until_blocked(100).unwrap(), Stop::Map);
    // The button came back: hover works, and loading did not save again.
    t.input(Input::Move(3, 2));
    assert_eq!(t.vm.variables[0], 7);
    t.input(Input::Down(3, 2));
    assert_eq!(t.run_until_blocked(1000).unwrap(), Stop::Message);
    // A save after the phase stores mode 0.
    assert_eq!(t.save_slot().ui_mode, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_auto_save_key_and_a_missing_folder_skip_the_save() {
    let dir = temp_dir("noauto");
    let cfg = CFG.replace(
        "result = #select_value\n",
        "result = #select_value\nno auto save = 1\n",
    );
    let mut s = new_session(&cfg, assets(&cfg));
    s.options.save_dir = Some(dir.clone());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    assert!(!Path::new(&dir).join("no000").exists());
    // No folder: nothing is written and nothing is reported.
    let t = mapped(CFG);
    assert!(t.map_active());
    assert!(!t.unsupported.keys().any(|k| k.contains("save folder")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The real game (BSXX_GAME): an icon of its map, its mask, its select
/// value and the variable of its cfg.
#[test]
fn real_game_icon() {
    let Ok(game) = std::env::var("BSXX_GAME") else {
        return;
    };
    let (files, _) = bsxx_format::game::resolve(Path::new(&game)).unwrap();
    let vm = Vm::new(Script::parse(files.read("bsxx.dat").unwrap()).unwrap()).unwrap();
    let cfg = Config {
        width: 1024,
        height: 768,
        ..Config::default()
    };
    let mut s = Session::new(vm, Box::new(crate::picture::GameAssets::new(files)), cfg);
    s.load_layer(1, "black", 0, 0);
    s.load_layer(0xA0, "map_ch03_100", 622, 340);
    s.commit(0, 0, None);
    let before = s.snapshot();
    s.custom_map();
    assert!(s.map_active());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Map);
    let select =
        s.vm.script()
            .string_count(bsxx_format::script::VARIABLE_TABLE);
    assert!(select > 0);
    s.input(Input::Move(650, 400));
    let hovered = s.snapshot();
    assert_ne!(before.rgba, hovered.rgba, "the hover frame differs");
    assert!(s.vm.variables.contains(&3100), "select value of the icon");
    s.input(Input::Move(10, 10));
    assert_eq!(before.rgba, s.snapshot().rgba);
    s.input(Input::Down(650, 400));
    assert!(!s.map_active());
}
