//! Desktop player for BSXX games.

use bsxx_player::{app, audio, load};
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

fn run(a: &[String]) -> Result<(), String> {
    let args = parse(a)?;
    let mut loaded = load::open(&args.path, args.font.as_deref())?;
    let device = if args.audio {
        match audio::Audio::start() {
            Ok(a) => {
                loaded.session.capture_audio(true);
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

    let event_loop = winit::event_loop::EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = app::App::new(loaded.session, loaded.size, loaded.title, device);
    let ran = event_loop.run_app(&mut app).map_err(|e| e.to_string());
    // The original writes `common.dat` when it ends, so the settings stay.
    if let Err(e) = app.session.write_common() {
        eprintln!("bsxx-player: common.dat not written: {e}");
    }
    ran
}

/// On iOS the app opens its game list; there is no command line.
#[cfg(target_os = "ios")]
fn main() -> ExitCode {
    match bsxx_player::mobile::run_ios() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bsxx-player: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "ios"))]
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
