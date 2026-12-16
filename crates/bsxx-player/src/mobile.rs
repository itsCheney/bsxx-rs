//! The Android and iOS app: a game list (see `picker`), then the same game
//! loop as the desktop in the app's one full-screen window, driven by touch.
//! When a game quits, the list comes back.

use crate::app::App;
use crate::audio::Audio;
use crate::gpu::Gpu;
use crate::load;
use crate::picker::{Pick, Picker};
use crate::touch::{Act, Phase, Touch};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// What the platform tells the app.
pub struct Platform {
    /// The folder the list starts in.
    pub start: PathBuf,
    /// The highest folder the list may show.
    pub top: Option<PathBuf>,
    /// Where the list keeps its place and the recent games.
    pub state: Option<PathBuf>,
    /// A font file that goes before the system fonts.
    pub user_font: Option<PathBuf>,
    /// Whether the app may read the shared storage (None: always).
    pub has_access: Option<fn() -> bool>,
    /// Asks the system for that access.
    pub request_access: Option<fn()>,
}

pub struct MobileApp {
    platform: Platform,
    picker: Picker,
    window: Option<Arc<Window>>,
    /// The list's picture output; the game has its own.
    gpu: Option<Gpu>,
    game: Option<App>,
    touch: Touch,
    /// The last pointer position given to the list.
    point: (f64, f64),
    paused: bool,
}

const ACCESS_ROW: &str = "Allow access to files (needed to read the games)";

impl MobileApp {
    pub fn new(platform: Platform) -> MobileApp {
        let font = crate::font::choose(None, "", crate::font::Lang::Japanese)
            .into_iter()
            .next()
            .map(|c| c.file);
        let user_font = platform
            .user_font
            .clone()
            .and_then(|p| crate::font::load(&p).ok());
        let font = user_font.map(|c| c.file).or(font);
        let picker = Picker::new(
            platform.start.clone(),
            platform.top.clone(),
            platform.state.clone(),
            font,
        );
        MobileApp {
            platform,
            picker,
            window: None,
            gpu: None,
            game: None,
            touch: Touch::new(1.0),
            point: (0.0, 0.0),
            paused: false,
        }
    }

    /// Shows the access row when the app lacks file access.
    fn check_access(&mut self) {
        let missing = self.platform.has_access.is_some_and(|f| !f());
        let want = missing.then(|| ACCESS_ROW.to_string());
        if want != self.picker.access {
            self.picker.access = want;
            self.picker.refresh();
        }
    }

    fn open_list_output(&mut self) {
        if self.gpu.is_some() || self.game.is_some() {
            return;
        }
        let Some(w) = &self.window else { return };
        let s = w.inner_size();
        match Gpu::new(w.clone(), (s.width.max(1), s.height.max(1))) {
            Ok(g) => self.gpu = Some(g),
            Err(e) => eprintln!("bsxx-player: no GPU output for the list: {e}"),
        }
        self.picker.dirty = true;
    }

    fn start(&mut self, event_loop: &ActiveEventLoop, path: PathBuf) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let loaded = match load::open(&path, self.platform.user_font.as_deref()) {
            Ok(l) => l,
            Err(e) => {
                self.picker.note = e;
                self.picker.dirty = true;
                return;
            }
        };
        let mut session = loaded.session;
        let audio = match Audio::start() {
            Ok(a) => {
                session.capture_audio(true);
                Some(a)
            }
            Err(e) => {
                eprintln!("bsxx-player: no sound: {e}");
                None
            }
        };
        self.picker.played(&path);
        // One surface per window: the list's goes before the game's.
        self.gpu = None;
        let mut app = App::new(session, loaded.size, loaded.title, audio);
        app.embedded = true;
        app.attach(event_loop, window);
        self.game = Some(app);
    }

    /// A game that ended goes away and the list comes back.
    fn finish_game(&mut self) {
        let Some(game) = self.game.as_mut() else {
            return;
        };
        let Some(result) = game.ended.take() else {
            return;
        };
        let mut game = self.game.take().expect("checked above");
        if let Err(e) = game.session.write_common() {
            eprintln!("bsxx-player: common.dat not written: {e}");
        }
        drop(game);
        self.picker.note = match result {
            Ok(()) => "Tap a game (green) to play, a folder to open it.".into(),
            Err(e) => format!("The game stopped: {e}"),
        };
        self.picker.refresh();
        self.open_list_output();
    }

    fn apply(&mut self, event_loop: &ActiveEventLoop, id: WindowId, dev: DeviceId, acts: Vec<Act>) {
        let scale = self.scale();
        if let Some(game) = self.game.as_mut() {
            let button = |button, state| WindowEvent::MouseInput {
                device_id: dev,
                state,
                button,
            };
            for a in acts {
                let ev = match a {
                    Act::Move(x, y) => WindowEvent::CursorMoved {
                        device_id: dev,
                        position: PhysicalPosition::new(x, y),
                    },
                    Act::LeftDown => button(MouseButton::Left, ElementState::Pressed),
                    Act::LeftUp => button(MouseButton::Left, ElementState::Released),
                    Act::Right => {
                        game.window_event(
                            event_loop,
                            id,
                            button(MouseButton::Right, ElementState::Pressed),
                        );
                        button(MouseButton::Right, ElementState::Released)
                    }
                    Act::Wheel(n) => WindowEvent::MouseWheel {
                        device_id: dev,
                        delta: MouseScrollDelta::LineDelta(0.0, n as f32),
                        phase: TouchPhase::Moved,
                    },
                    Act::Skip(on) => {
                        game.session.set_ctrl(on);
                        continue;
                    }
                    Act::Scroll(_) => continue,
                };
                game.window_event(event_loop, id, ev);
            }
            return;
        }
        let win = self.window_size();
        for a in acts {
            match a {
                Act::Move(x, y) => self.point = (x, y),
                Act::LeftUp => match self.picker.tap(self.point, scale) {
                    Pick::Play(p) => {
                        self.start(event_loop, p);
                        return;
                    }
                    Pick::Access => {
                        if let Some(f) = self.platform.request_access {
                            f();
                        }
                    }
                    Pick::None => {}
                },
                Act::Scroll(dy) => self.picker.scroll_by(dy, win, scale),
                Act::Right => {
                    self.picker.back();
                }
                _ => {}
            }
        }
    }

    fn scale(&self) -> f64 {
        self.window.as_ref().map_or(1.0, |w| w.scale_factor())
    }

    fn window_size(&self) -> (u32, u32) {
        self.window.as_ref().map_or((1, 1), |w| {
            let s = w.inner_size();
            (s.width.max(1), s.height.max(1))
        })
    }
}

impl ApplicationHandler for MobileApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.paused = false;
        if self.window.is_none() {
            let attrs = Window::default_attributes().with_title("bsxx-rs");
            match event_loop.create_window(attrs) {
                Ok(w) => self.window = Some(Arc::new(w)),
                Err(e) => {
                    eprintln!("bsxx-player: cannot open a window: {e}");
                    event_loop.exit();
                    return;
                }
            }
        }
        if let Some(game) = self.game.as_mut() {
            game.resumed(event_loop);
        } else {
            self.check_access();
            self.open_list_output();
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.paused = true;
        if let Some(game) = self.game.as_mut() {
            game.suspended(event_loop);
        }
        if cfg!(target_os = "android") {
            self.gpu = None;
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::Touch(t) => {
                self.touch.scale = self.scale();
                let phase = match t.phase {
                    TouchPhase::Started => Phase::Start,
                    TouchPhase::Moved => Phase::Move,
                    TouchPhase::Ended => Phase::End,
                    TouchPhase::Cancelled => Phase::Cancel,
                };
                let acts =
                    self.touch
                        .event(t.id, phase, (t.location.x, t.location.y), Instant::now());
                self.apply(event_loop, id, t.device_id, acts);
            }
            // Android's back button: a right click in a game, up a folder
            // in the list.
            WindowEvent::KeyboardInput {
                device_id, event, ..
            } if matches!(
                event.logical_key,
                Key::Named(NamedKey::BrowserBack | NamedKey::GoBack)
            ) =>
            {
                if event.state == ElementState::Pressed && !event.repeat {
                    let p = self.point;
                    self.apply(
                        event_loop,
                        id,
                        device_id,
                        vec![Act::Move(p.0, p.1), Act::Right],
                    );
                }
            }
            WindowEvent::RedrawRequested if self.game.is_none() => {
                let win = self.window_size();
                let scale = self.scale();
                if let Some(gpu) = self.gpu.as_mut() {
                    let px = self.picker.draw(win, scale);
                    gpu.draw(&px, win, win);
                }
            }
            WindowEvent::Resized(_) if self.game.is_none() => self.picker.dirty = true,
            // A mouse (or a pointer on iPad) works in the list as a tap.
            WindowEvent::CursorMoved { position, .. } if self.game.is_none() => {
                self.point = (position.x, position.y)
            }
            WindowEvent::MouseInput {
                device_id,
                state: ElementState::Released,
                button: MouseButton::Left,
            } if self.game.is_none() => {
                self.apply(event_loop, id, device_id, vec![Act::LeftUp]);
            }
            other => {
                if let Some(game) = self.game.as_mut() {
                    game.window_event(event_loop, id, other);
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.paused {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let due = self.touch.tick(Instant::now());
        if !due.is_empty() {
            if let Some(w) = self.window.clone() {
                // Timed gestures come from no device; any id will do.
                let dev = DeviceId::dummy();
                self.apply(event_loop, w.id(), dev, due);
            }
        }
        self.finish_game();
        if let Some(game) = self.game.as_mut() {
            game.about_to_wait(event_loop);
        } else {
            if self.picker.dirty {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            event_loop.set_control_flow(ControlFlow::Wait);
        }
        if let Some(t) = self.touch.deadline() {
            let flow = match event_loop.control_flow() {
                ControlFlow::WaitUntil(u) if u < t => ControlFlow::WaitUntil(u),
                ControlFlow::Poll => ControlFlow::Poll,
                _ => ControlFlow::WaitUntil(t),
            };
            event_loop.set_control_flow(flow);
        }
    }
}

/// Runs the app on an event loop the platform made.
pub fn run(event_loop: EventLoop<()>, platform: Platform) -> Result<(), String> {
    let mut app = MobileApp::new(platform);
    let ran = event_loop.run_app(&mut app).map_err(|e| e.to_string());
    if let Some(game) = app.game.as_mut() {
        if let Err(e) = game.session.write_common() {
            eprintln!("bsxx-player: common.dat not written: {e}");
        }
    }
    ran
}

/// The iOS app: games go in the app's Documents folder (shown in the Files
/// app as "On My iPhone › bsxx-rs"); a font file in `Documents/fonts` goes
/// before the system fonts.
#[cfg(target_os = "ios")]
pub fn run_ios() -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("no home folder")?;
    let docs = home.join("Documents");
    let fonts = docs.join("fonts");
    // The Files app shows the folder only when it holds something.
    let _ = std::fs::create_dir_all(&fonts);
    let user_font = std::fs::read_dir(&fonts).ok().and_then(|rd| {
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|e| {
                    matches!(
                        e.to_string_lossy().to_lowercase().as_str(),
                        "ttf" | "ttc" | "otf" | "otc"
                    )
                })
            })
            .collect();
        v.sort();
        v.into_iter().next()
    });
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    run(
        event_loop,
        Platform {
            start: docs.clone(),
            top: Some(docs),
            state: Some(home.join("Library/bsxx-player.txt")),
            user_font,
            has_access: None,
            request_access: None,
        },
    )
}
