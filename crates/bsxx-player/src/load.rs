//! Opening a game: its script, fonts, sounds, settings and saves, ready for
//! the window.

use crate::{font, saves};
use bsxx_format::{game, save, script};
use bsxx_runtime::picture::GameAssets;
use bsxx_runtime::session::{Config, Session};
use std::path::Path;

/// A game ready to run.
pub struct Loaded {
    pub session: Session,
    /// The game's screen size.
    pub size: (u32, u32),
    /// The window title (the game folder's name).
    pub title: String,
    /// The hash of the script its saves carry.
    pub hash: [u8; 32],
}

/// The game's own screen size ([main window] of bsxx.cfg), else 800x600.
fn game_size(game: &game::GameFiles) -> (u32, u32) {
    let from_cfg = game.config().ok().and_then(|c| {
        let m = c.section("main window")?;
        Some((
            u32::try_from(m.int("width")?).ok()?,
            u32::try_from(m.int("height")?).ok()?,
        ))
    });
    from_cfg
        .filter(|s| s.0 > 0 && s.1 > 0)
        .unwrap_or((800, 600))
}

/// Whether `path` looks like a game, for the mobile game list: a disc
/// image, a folder holding `bsxx.dat`, or an installer layout (a folder with
/// an `.exe`, `.dat` or `.inf` file and a subfolder that holds `bsxx.dat`,
/// such as `Files/` beside `INSTALL.DAT`). Only one level is looked at, so a
/// folder of games stays a folder.
pub fn is_game(path: &Path) -> bool {
    if path.is_file() {
        return path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("iso") || e.eq_ignore_ascii_case("mdf"));
    }
    let has_dat = |d: &Path| {
        std::fs::read_dir(d).is_ok_and(|rd| {
            rd.flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("bsxx.dat")
            })
        })
    };
    if has_dat(path) {
        return true;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return false;
    };
    let (mut marker, mut sub) = (false, false);
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            sub = sub || has_dat(&p);
        } else if p.extension().is_some_and(|x| {
            ["exe", "dat", "inf"]
                .iter()
                .any(|m| x.eq_ignore_ascii_case(m))
        }) {
            marker = true;
        }
    }
    marker && sub
}

/// The hash the saves of the game at `path` carry.
pub fn save_hash(path: &Path) -> Option<[u8; 32]> {
    let (files, _) = game::resolve(path).ok()?;
    let script = script::Script::parse(files.read("bsxx.dat").ok()?).ok()?;
    Some(script.save_hash())
}

/// Opens the game at `path` (a folder or an `.iso`). `user_font` is a font
/// file that goes before every other face. The session's sound is not
/// captured yet; the caller does that once it has an output device.
pub fn open(path: &Path, user_font: Option<&Path>) -> Result<Loaded, String> {
    let (files, rest) = game::resolve(path).map_err(|e| e.to_string())?;
    if !rest.is_empty() {
        return Err(format!("{} is not a game folder or image", path.display()));
    }
    let data_dir = files.root_dir().map(Path::to_path_buf);
    let dat = files
        .read("bsxx.dat")
        .map_err(|e| format!("{}: no bsxx.dat ({e})", path.display()))?;
    let script = script::Script::parse(dat).map_err(|e| e.to_string())?;
    let messages: Vec<String> = (0..script.string_count(script::MESSAGE_TABLE).min(4000))
        .filter_map(|i| script.message(i).ok())
        .collect();
    let lang = font::probe(messages.iter().map(String::as_str));
    eprintln!("text language: {lang:?}");
    let hash = script.save_hash();
    let vm = bsxx_vm::Vm::new(script).map_err(|e| e.to_string())?;
    let size = game_size(&files);

    let user = match user_font {
        Some(p) => {
            let c = font::load(p).map_err(|e| format!("{}: {e}", p.display()))?;
            if !font::usable(&c.file.data) {
                eprintln!("bsxx-player: {} may lack Japanese characters", p.display());
            }
            Some(c)
        }
        None => None,
    };
    let face = files
        .config()
        .ok()
        .and_then(|c| {
            c.get("default font", "fontface")
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default();
    let chosen = font::choose(user, &face, lang);
    let font = if chosen.is_empty() {
        eprintln!("bsxx-player: no font found; text will be blank (use --font FILE)");
        Vec::new()
    } else {
        for (i, c) in chosen.iter().enumerate() {
            eprintln!(
                "font{}: {}",
                if i == 0 { "" } else { " (fallback)" },
                c.label
            );
        }
        chosen.into_iter().map(|c| c.file).collect()
    };

    let sounds = bsxx_audio::GameSounds::scan(&files).map_err(|e| e.to_string())?;
    let config = Config {
        width: size.0,
        height: size.1,
        font,
        // One script frame per display frame (60 Hz), so skip and the
        // waits run at the pace of the original.
        frame_ms: 16,
        ..Config::default()
    };
    let mut session = Session::new(vm, Box::new(GameAssets::new(files)), config);

    // The owner's choice, not the original's: without a saved setting the
    // master starts at 30% and every other volume at 50%.
    {
        let o = &mut session.options;
        o.master_volume = 0.3;
        o.bgm_volume = 0.5;
        o.attenuated_bgm = 0.5;
        o.se_volume = 0.5;
        o.bgs_volume = 0.5;
        o.voice_volume = 0.5;
        o.bgv_volume = 0.5;
    }
    match saves::save_dir(path, data_dir.as_deref(), &hash) {
        Ok(dir) => {
            if let Ok(data) = std::fs::read(dir.join("common.dat")) {
                let loaded = session
                    .common_layout_for(&data)
                    .map_err(|e| e.to_string())
                    .and_then(|l| save::CommonSave::read(&data, &l).map_err(|e| e.to_string()))
                    .and_then(|c| session.load_common(&c).map_err(|e| e.to_string()));
                if let Err(e) = loaded {
                    eprintln!("bsxx-player: common.dat not used: {e}");
                }
            }
            eprintln!("saves: {}", dir.display());
            session.options.save_dir = Some(dir);
        }
        Err(e) => eprintln!("bsxx-player: saves are off: {e}"),
    }
    // After the settings, so the mixer starts at the saved volumes.
    session.set_sound(bsxx_audio::Sound::new(Box::new(sounds), crate::audio::RATE));

    Ok(Loaded {
        session,
        size,
        title: saves::game_name(path),
        hash,
    })
}

/// Goes straight to a saved slot: the game starts as usual, unseen, until
/// its first screen is up, and then loads the file as its load screen would.
pub fn go_to_slot(session: &mut Session, file: &str) -> Result<(), String> {
    const STEP_MS: u64 = 16;
    const LIMIT_MS: u64 = 120_000;
    let mut passed = 0;
    while !session.screen_open() && !session.has_quit() && passed < LIMIT_MS {
        session.advance(STEP_MS).map_err(|e| e.to_string())?;
        passed += STEP_MS;
        // Clicks end the logos and the warnings.
        if passed % (STEP_MS * 12) == 0 && !session.screen_open() {
            session.left_down(0, 0);
            session.left_up(0, 0);
        }
        drop(session.take_events());
    }
    session.load_slot_file(file).map_err(|e| e.to_string())?;
    drop(session.take_events());
    drop(session.take_audio());
    Ok(())
}
