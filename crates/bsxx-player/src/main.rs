//! Desktop player for BSXX games.

mod app;
mod audio;
mod font;
mod gpu;
mod keys;
mod pace;
mod saves;
mod view;

use bsxx_format::{game, save, script};
use bsxx_runtime::picture::GameAssets;
use bsxx_runtime::session::{Config, Session};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: bsxx-player [--font FILE] [--no-audio] <game folder or .iso>
  With no path, the current folder is used when it holds bsxx.dat.
  Alt+Enter or F11: full screen. Enter/Space: advance. Ctrl: skip.
  Tab or right click: hide the window. F6, F7, PageUp: status, dress, backlog.";

struct Args {
    path: PathBuf,
    font: Option<PathBuf>,
    audio: bool,
}

fn parse(a: &[String]) -> Result<Args, String> {
    let (mut path, mut font, mut audio) = (None, None, true);
    let mut it = a.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--font" => font = Some(PathBuf::from(it.next().ok_or("--font needs a file")?)),
            "--no-audio" => audio = false,
            f if f.starts_with('-') => return Err(format!("unknown option {f}")),
            p if path.is_none() => path = Some(PathBuf::from(p)),
            _ => return Err("only one game can be given".into()),
        }
    }
    let path = match path {
        Some(p) => p,
        None if Path::new("bsxx.dat").is_file() => PathBuf::from("."),
        None => return Err("no game given and the current folder has no bsxx.dat".into()),
    };
    Ok(Args { path, font, audio })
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

fn run(a: &[String]) -> Result<(), String> {
    let args = parse(a)?;
    let (files, rest) = game::resolve(&args.path).map_err(|e| e.to_string())?;
    if !rest.is_empty() {
        return Err(format!(
            "{} is not a game folder or image",
            args.path.display()
        ));
    }
    let data_dir = files.root_dir().map(Path::to_path_buf);
    let dat = files
        .read("bsxx.dat")
        .map_err(|e| format!("{}: no bsxx.dat ({e})", args.path.display()))?;
    let script = script::Script::parse(dat).map_err(|e| e.to_string())?;
    let messages: Vec<String> = (0..script.string_count(script::MESSAGE_TABLE).min(4000))
        .filter_map(|i| script.message(i).ok())
        .collect();
    let lang = font::probe(messages.iter().map(String::as_str));
    eprintln!("text language: {lang:?}");
    let vm = bsxx_vm::Vm::new(script).map_err(|e| e.to_string())?;
    let size = game_size(&files);

    let user = match &args.font {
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
    session.set_sound(bsxx_audio::Sound::new(Box::new(sounds), audio::RATE));

    let device = if args.audio {
        match audio::Audio::start() {
            Ok(a) => {
                session.capture_audio(true);
                Some(a)
            }
            Err(e) => {
                eprintln!("bsxx-player: no sound: {e}");
                None
            }
        }
    } else {
        None
    };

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
    match saves::save_dir(&args.path, data_dir.as_deref()) {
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

    let title = saves::game_name(&args.path);
    let event_loop = winit::event_loop::EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = app::App::new(session, size, title, device);
    let ran = event_loop.run_app(&mut app).map_err(|e| e.to_string());
    // The original writes `common.dat` when it ends, so the settings stay.
    if let Err(e) = app.session.write_common() {
        eprintln!("bsxx-player: common.dat not written: {e}");
    }
    ran
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.iter().any(|x| x == "-h" || x == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&a) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bsxx-player: {e}");
            if e.contains("no game given") || e.starts_with("unknown option") {
                eprintln!("{USAGE}");
            }
            ExitCode::FAILURE
        }
    }
}
