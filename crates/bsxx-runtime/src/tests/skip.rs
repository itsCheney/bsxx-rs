//! Skip (Ctrl, the game menu button, unread text), the mouse wheel and the
//! voices a message starts by itself.

use super::*;
use crate::screens::Input;
use bsxx_audio::{Class, Group, MemoryFiles, Sound};

const TONE: &[u8] = include_bytes!("../../../bsxx-audio/tests/data/tone-mono.ogg");

const CFG: &str = "[default font]\nsize = 12\nwidth = 10\nheight = 12\nline length = 5\n\
eudcfontface = none.ttf\n[message window]\nbase window = base\nbase pos = 0, 2\nspeed = 100\n\
text = 1, 1, 6, 3\n[system button]\nskip = sbtn, 4, 1, 2, game\nvoice = vbtn, 4, 3, 2, game\n\
[game menu]\nbase pos = 0, 2\nsync button pos = 1\n\
[config screen]\nvoice01 = 01\nvoice02 = 02\n";

fn sound() -> Sound {
    let mut f = MemoryFiles::new();
    f.insert(Class::Voice, "01_a", TONE);
    f.insert(Class::Voice, "02_a", TONE);
    Sound::new(Box::new(f), 8000)
}

/// `n` messages; every message of the list `voiced` carries the voice 01_a
/// and 02_a.
fn session_of(n: usize, voiced: bool) -> Session {
    let mut a = Asm::new();
    a.engine(0x26, &[I(0), I(1)]);
    for i in 0..n {
        let text = format!("m{i}");
        if voiced {
            a.message_voiced(&text, &["01_a", "02_a"]);
        } else {
            a.message(&text);
        }
    }
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    m.add("base", solid(W, 2, [255, 0, 0, 255]));
    m.add("sbtn", solid(2, 8, [1, 1, 1, 255]));
    m.add("vbtn", solid(2, 8, [2, 2, 2, 255]));
    let mut s = session(&a, m);
    s.windows[1] = true;
    // A display frame, as the player runs it.
    s.config.frame_ms = 16;
    s
}

fn text_of(s: &Session) -> String {
    s.message.as_ref().map(|m| m.1.clone()).unwrap_or_default()
}

#[test]
fn ctrl_skips_read_text_while_held() {
    let mut s = session_of(60, false);
    s.set_read_flags(&[1; 60]);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert_eq!(text_of(&s), "m0");
    s.set_ctrl(true);
    assert!(s.skip);
    s.advance(100).unwrap();
    assert!(s.skip);
    assert_ne!(text_of(&s), "m0");
    // Let go: skip stops at the next frame, and the next message waits.
    s.set_ctrl(false);
    s.advance(200).unwrap();
    assert!(!s.skip);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
}

#[test]
fn skip_runs_one_message_per_few_frames_not_at_once() {
    let mut s = session_of(60, false);
    s.set_read_flags(&[1; 60]);
    s.run_until_blocked(10_000).unwrap();
    s.set_ctrl(true);
    s.advance(100).unwrap();
    // 100 ms are about six frames: far from the end of 60 messages.
    assert!(!s.has_quit());
    assert!(text_of(&s) != "m59");
}

#[test]
fn held_ctrl_skips_unread_text_but_the_button_does_not() {
    // Ctrl goes through unread text although `skip unread` is off.
    let mut s = session_of(6, false);
    s.run_until_blocked(10_000).unwrap();
    s.set_ctrl(true);
    assert!(s.skip);
    s.advance(300).unwrap();
    assert!(s.has_quit() || text_of(&s) == "m5");
    // The button starts only on read text and stops at unread text.
    let mut s = session_of(6, false);
    s.set_read_flags(&[1, 1, 1, 0, 0, 0]);
    s.run_until_blocked(10_000).unwrap();
    s.input(Input::Down(1, 4));
    s.input(Input::Up(1, 4));
    assert!(s.skip);
    s.advance(300).unwrap();
    assert!(!s.skip);
    assert_eq!(s.wait, Wait::Message);
    assert_eq!(text_of(&s), "m3");
    assert!(s.message_read(3));
}

#[test]
fn the_button_does_not_start_on_unread_text() {
    let mut s = session_of(3, false);
    s.run_until_blocked(10_000).unwrap();
    s.input(Input::Down(1, 4));
    s.input(Input::Up(1, 4));
    assert!(!s.skip);
    assert_eq!(s.wait, Wait::Message);
}

#[test]
fn skip_button_starts_and_stops_skip() {
    let mut s = session_of(60, false);
    s.set_read_flags(&[1; 60]);
    s.run_until_blocked(10_000).unwrap();
    // Normal frame before: the button is usable at a message wait.
    assert!(s.menu_frames()[0] != 3);
    s.input(Input::Down(1, 4));
    s.input(Input::Up(1, 4));
    assert!(s.skip);
    s.advance(100).unwrap();
    assert!(s.skip);
    // Once skip runs the button shows its fired frame, not the disabled one,
    assert_eq!(s.menu_frames()[0], 2);
    // and pressing it again stops skip.
    s.input(Input::Down(1, 4));
    s.input(Input::Up(1, 4));
    assert!(!s.skip);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
}

#[test]
fn click_and_right_button_stop_skip() {
    for right in [false, true] {
        let mut s = session_of(60, false);
        s.set_read_flags(&[1; 60]);
        s.run_until_blocked(10_000).unwrap();
        s.input(Input::Down(1, 4));
        s.input(Input::Up(1, 4));
        s.advance(50).unwrap();
        assert!(s.skip);
        if right {
            s.input(Input::RightDown(7, 7));
        } else {
            s.left_down(7, 7);
        }
        assert!(!s.skip, "right: {right}");
    }
}

#[test]
fn wheel_down_goes_on_but_not_while_skipping_or_hidden() {
    let mut s = session_of(3, false);
    s.run_until_blocked(10_000).unwrap();
    s.input(Input::RightDown(7, 7));
    assert!(s.windows_hidden());
    // Hidden windows: the wheel shows them, and does not go on.
    s.input(Input::Wheel(-1));
    assert!(!s.windows_hidden());
    assert_eq!(text_of(&s), "m0");
    s.input(Input::Wheel(-1));
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert_eq!(text_of(&s), "m1");
}

#[test]
fn a_choice_stops_skip_and_gives_it_back() {
    let mut a = Asm::new();
    a.message("q");
    a.quit();
    let mut s = session(&a, MemAssets::new());
    s.skip = true;
    s.choice_opens();
    assert!(!s.skip);
    s.end_wait();
    assert!(s.skip);
    s.options.cease_skip = true;
    s.choice_opens();
    s.end_wait();
    assert!(!s.skip);
}

#[test]
fn a_message_starts_its_voices_and_holds_auto() {
    let mut s = session_of(2, true);
    s.set_sound(sound());
    s.auto = true;
    let len = u64::from(sound().voice_length_ms("01_a").unwrap());
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let voices = s
        .sound()
        .unwrap()
        .playing()
        .iter()
        .filter(|p| p.0 == Group::Voice)
        .count();
    assert_eq!(voices, 2);
    // The auto wait is the longer of the text time and the voice.
    let text_only = s.auto_wait_ms("m0", 0);
    assert!(len > text_only);
    s.advance(len - 60).unwrap();
    assert_eq!(text_of(&s), "m0");
    s.advance(200).unwrap();
    assert_eq!(text_of(&s), "m1");
    s.auto = false;
    // The voice button is not disabled and replays them.
    assert!(s.menu_frames()[1] != 3);
    s.sound_mut().unwrap().stop_voices();
    s.input(Input::Down(3, 4));
    s.input(Input::Up(3, 4));
    assert_eq!(
        s.sound()
            .unwrap()
            .playing()
            .iter()
            .filter(|p| p.0 == Group::Voice)
            .count(),
        2
    );
}

#[test]
fn skipping_starts_no_voice() {
    let mut s = session_of(2, true);
    s.set_sound(sound());
    s.options.skip_unread = true;
    s.skip = true;
    s.advance(100).unwrap();
    assert!(!s
        .sound()
        .unwrap()
        .playing()
        .iter()
        .any(|p| p.0 == Group::Voice));
}

#[test]
fn a_message_ends_its_voices_and_an_unvoiced_one_stops_nothing() {
    let mut a = Asm::new();
    a.message_voiced("m0", &["01_a"]);
    a.message("m1");
    a.quit();
    let mut s = session(&a, MemAssets::new());
    s.set_sound(sound());
    s.options.skip_unread = true;
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let playing = |s: &Session| s.sound().unwrap().voices_playing();
    assert!(playing(&s));
    // The click that ends the message ends its voices; the next message,
    // which has none, starts nothing.
    s.click();
    assert!(!playing(&s));
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert_eq!(text_of(&s), "m1");
    assert!(!playing(&s));
}

#[test]
fn a_voice_is_started_for_its_actor() {
    let mut s = session_of(1, true);
    s.set_sound(sound());
    s.run_until_blocked(10_000).unwrap();
    let mut who: Vec<Option<usize>> = s
        .sound()
        .unwrap()
        .tracks()
        .iter()
        .map(|t| t.speaker)
        .collect();
    who.sort();
    assert_eq!(who, [Some(0), Some(1)]);
}

#[test]
fn the_mouse_chord_needs_the_ini_byte() {
    for chords in [true, false] {
        let mut s = session_of(3, false);
        s.options.skip_unread = true;
        s.options.hero.mouse_chords = chords;
        s.run_until_blocked(10_000).unwrap();
        s.set_buttons(false, true);
        s.left_down(7, 7);
        assert_eq!(s.skip, chords, "chords {chords}");
    }
}

#[test]
fn skip_auto_and_voice_are_disabled_only_at_a_choice_and_the_map() {
    let mut s = session_of(3, true);
    s.set_sound(sound());
    // Script running, no wait: the buttons are not disabled.
    assert_ne!(s.menu_frames()[0], 3);
    assert_ne!(s.menu_frames()[1], 3);
    s.run_until_blocked(10_000).unwrap();
    assert_ne!(s.menu_frames()[0], 3);
    // A voice plays, so the voice button shows frame 2.
    assert_eq!(s.menu_frames()[1], 2);
    s.wait = Wait::Select;
    assert_eq!(s.menu_frames()[0], 3);
    assert_eq!(s.menu_frames()[1], 3);
    s.wait = Wait::Map;
    assert_eq!(s.menu_frames()[0], 3);
}

#[test]
fn save_is_disabled_in_a_replay_and_config_never() {
    let cfg = CFG.replace(
        "voice = vbtn, 4, 3, 2, game\n",
        "save = sbtn, 4, 3, 2, game\nconfig = vbtn, 4, 5, 2, game\n",
    );
    let mut a = Asm::new();
    a.engine(0x26, &[I(0), I(1)]);
    a.message("m0");
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), cfg.into_bytes());
    m.add("base", solid(W, 2, [255, 0, 0, 255]));
    m.add("sbtn", solid(2, 8, [1, 1, 1, 255]));
    m.add("vbtn", solid(2, 8, [2, 2, 2, 255]));
    let mut s = session(&a, m);
    s.windows[1] = true;
    s.run_until_blocked(10_000).unwrap();
    // The order is the cfg's: skip, save, config.
    assert_eq!(s.menu_frames().len(), 3);
    assert_ne!(s.menu_frames()[1], 3);
    s.replay = Some(crate::session::Replay {
        queue: Default::default(),
        below: Vec::new(),
    });
    assert_eq!(s.menu_frames()[1], 3);
    assert_ne!(s.menu_frames()[2], 3);
    // Not at a message wait: save and config still show their normal frame.
    s.replay = None;
    s.wait = Wait::None;
    assert_ne!(s.menu_frames()[1], 3);
    assert_ne!(s.menu_frames()[2], 3);
}
