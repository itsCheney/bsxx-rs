//! The Android and iOS app: the library (see `ui::shell`), then the same
//! game loop as the desktop in the app's one full-screen window, driven by
//! touch, with the app's buttons beside the picture (`ui::overlay`). When a
//! game quits, the library comes back.

use crate::app::App;
use crate::audio::Audio;
use crate::gpu::Gpu;
use crate::library::{Shot, Store};
use crate::load;
use crate::platform::{window_size, Platform};
use crate::touch::{Act, Phase, Touch};
use crate::ui::overlay::{Ask, Frame, Key as Button, Overlay};
use crate::ui::paint::{Fonts, Painter};
use crate::ui::shell::{Notice, Out, Shell};
use crate::ui::Safe;
use crate::view::Letterbox;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// How often the system is asked for the safe borders and dark mode.
const ASK_EVERY: Duration = Duration::from_millis(400);
/// How long opening a game waits for the phone to turn.
const TURN: Duration = Duration::from_millis(900);
/// How long the title screen rests before its picture is kept.
const TITLE_REST: Duration = Duration::from_millis(2500);
/// The width of that picture.
const COVER_WIDTH: usize = 640;
/// The most a finger moves in a tap, and where a swipe back starts and how
/// far it goes, in logical pixels.
const TAP_SLOP: f64 = 14.0;
const EDGE: f64 = 30.0;
const EDGE_SWIPE: f64 = 60.0;
/// The mouse, among the fingers.
const MOUSE: u64 = u64::MAX;

/// A game about to open: its page is drawn first, since opening one blocks.
struct Opening {
    path: PathBuf,
    slot: Option<String>,
    since: Instant,
    drawn: bool,
}

/// What the app remembers of the running game.
struct Running {
    path: PathBuf,
    /// Since when its title screen shows; None once its picture is kept.
    title: Option<Option<Instant>>,
}

pub struct MobileApp {
    platform: Platform,
    shell: Shell,
    window: Option<Arc<Window>>,
    /// The library's picture output; the game has its own.
    gpu: Option<Gpu>,
    opening: Option<Opening>,
    game: Option<App>,
    running: Option<Running>,
    touch: Touch,
    /// The last pointer position, and where it went down.
    point: (f64, f64),
    down: (f64, f64),
    /// A finger on one of the app's buttons over a game.
    held: Option<(u64, Option<Button>)>,
    /// The press began outside the game picture.
    outside: bool,
    /// The touch stopped a running list and is no tap.
    stopped: bool,
    /// The last moves of a list, for its speed when the finger lifts.
    moves: Vec<(Instant, f64)>,
    /// When a running list last moved.
    ran: Instant,
    safe: Safe,
    asked: Option<Instant>,
    paused: bool,
}

impl MobileApp {
    pub fn new(platform: Platform) -> MobileApp {
        let store = Store::open(platform.state.clone(), platform.games.clone());
        let mut shell = Shell::new(
            store,
            platform.start.clone(),
            platform.games.is_some(),
            Painter::new(Fonts::load(None)),
        );
        shell.can_open_files = platform.open_files.is_some();
        if shell.font_file().is_some() {
            let painter = Painter::new(Fonts::load(shell.font_file().as_deref()));
            shell.give_painter(painter);
        }
        MobileApp {
            platform,
            shell,
            window: None,
            gpu: None,
            opening: None,
            game: None,
            running: None,
            touch: Touch::new(1.0),
            point: (0.0, 0.0),
            down: (0.0, 0.0),
            held: None,
            outside: false,
            stopped: false,
            moves: Vec::new(),
            ran: Instant::now(),
            safe: Safe::default(),
            asked: None,
            paused: false,
        }
    }

    fn open_output(&mut self) {
        if self.gpu.is_some() || self.game.is_some() {
            return;
        }
        let Some(w) = &self.window else { return };
        let (width, height) = window_size(w);
        match Gpu::new(w.clone(), (width.max(1), height.max(1))) {
            Ok(g) => self.gpu = Some(g),
            Err(e) => eprintln!("bsxx-player: no GPU output for the library: {e}"),
        }
        self.shell.dirty = true;
    }

    /// Asks the system for the safe borders and the dark mode now and then:
    /// turning the phone round changes the borders without a word.
    fn ask_system(&mut self) {
        let now = Instant::now();
        if self.asked.is_some_and(|t| now < t + ASK_EVERY) {
            return;
        }
        self.asked = Some(now);
        let Some(w) = &self.window else { return };
        let (i, s) = ((self.platform.insets)(w), w.scale_factor());
        let safe = Safe {
            l: i.left / s,
            t: i.top / s,
            r: i.right / s,
            b: i.bottom / s,
        };
        let dark = (self.platform.dark)();
        if safe != self.safe || dark != self.shell.dark {
            self.safe = safe;
            self.shell.dark = dark;
            self.shell.dirty = true;
        }
    }

    fn overlay_frame(&self, game: (u32, u32)) -> Frame {
        let (win, scale) = (self.window_size(), self.scale());
        let o = &self.shell.store.settings;
        Frame {
            w: f64::from(win.0) / scale,
            h: f64::from(win.1) / scale,
            safe: self.safe,
            game,
            buttons: o.buttons,
            swap: o.swap,
            names: o.names,
        }
    }

    fn turn(&self, landscape: bool) {
        if let Some(w) = &self.window {
            (self.platform.landscape)(w, landscape);
        }
    }

    fn start(&mut self, event_loop: &ActiveEventLoop, o: Opening) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let font = self.shell.font_file();
        let opened = load::open(&o.path, font.as_deref()).and_then(|mut l| {
            if let Some(slot) = &o.slot {
                load::go_to_slot(&mut l.session, slot)?;
            }
            Ok(l)
        });
        let loaded = match opened {
            Ok(l) => l,
            Err(e) => {
                self.turn(false);
                self.fail(&o.path, "This game can’t be opened", e);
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
        self.shell.played(&o.path, &loaded.hash);
        // One surface per window: the library's goes before the game's.
        self.gpu = None;
        let help = !self.shell.store.settings.helped;
        let title = loaded.title.clone();
        let mut app = App::new(session, loaded.size, loaded.title, audio);
        app.embedded = true;
        if let Some(p) = self.shell.take_painter() {
            let frame = self.overlay_frame(loaded.size);
            app.overlay = Some((Overlay::new(p, title, help), frame));
        }
        app.attach(event_loop, window);
        self.game = Some(app);
        self.running = Some(Running {
            path: o.path,
            title: Some(None),
        });
    }

    fn fail(&mut self, path: &std::path::Path, title: &str, text: String) {
        self.shell.notice = Some(Notice {
            title: title.into(),
            game: crate::saves::game_name(path),
            text,
        });
        self.shell.dirty = true;
    }

    /// A game that ended goes away and the library comes back.
    fn finish_game(&mut self) {
        let Some(result) = self.game.as_mut().and_then(|g| g.ended.take()) else {
            return;
        };
        let Some(mut game) = self.game.take() else {
            return;
        };
        if let Err(e) = game.session.write_common() {
            eprintln!("bsxx-player: common.dat not written: {e}");
        }
        if let Some((o, _)) = game.overlay.take() {
            self.shell.give_painter(o.into_painter());
        }
        drop(game);
        self.held = None;
        self.outside = false;
        self.turn(false);
        let ran = self.running.take();
        if let (Err(e), Some(r)) = (result, ran) {
            self.fail(&r.path, "The game stopped", e);
        }
        self.shell.refresh();
        self.open_output();
    }

    /// Keeps a small picture of the title screen once it rests, for covers.
    fn keep_title(&mut self) {
        let (Some(game), Some(run)) = (&self.game, &mut self.running) else {
            return;
        };
        let Some(since) = &mut run.title else { return };
        let s = &game.session;
        let names = s.screen_names();
        if names.len() != 1 || !names[0].contains("title") || s.transitioning() {
            *since = None;
            return;
        }
        let from = *since.get_or_insert_with(Instant::now);
        if from.elapsed() < TITLE_REST {
            return;
        }
        run.title = None;
        if let Some(file) = self.shell.store.cover_file(&run.path) {
            let c = s.snapshot();
            let shot = Shot::shrink(&c.rgba, (c.width, c.height), COVER_WIDTH);
            if let Err(e) = shot.write(&file) {
                eprintln!("bsxx-player: {}: {e}", file.display());
            }
        }
    }

    /// A press at a window point: whether the app's own buttons take it.
    fn press(&mut self, id: u64, p: (f64, f64)) -> bool {
        let p = self.logical(p);
        let Some((o, _)) = self.game.as_ref().and_then(|g| g.overlay.as_ref()) else {
            return false;
        };
        let key = o.at(p);
        if self.held.is_none() && (key.is_some() || o.holds()) {
            self.held = Some((id, key));
        }
        self.held.is_some()
    }

    /// The end of that press.
    fn release(&mut self, id: u64, p: (f64, f64), done: bool) {
        let p = self.logical(p);
        let Some((_, key)) = self.held.take_if(|h| h.0 == id) else {
            return;
        };
        let Some(game) = self.game.as_mut() else {
            return;
        };
        let Some((o, _)) = game.overlay.as_mut() else {
            return;
        };
        let Some(key) = key.filter(|k| done && o.at(p) == Some(*k)) else {
            return;
        };
        match o.press(key, &mut game.session) {
            Ask::None => {}
            Ask::Leave => game.ended = Some(Ok(())),
            Ask::Helped => {
                self.shell.store.settings.helped = true;
                self.shell.store.save();
            }
        }
    }

    fn apply(&mut self, event_loop: &ActiveEventLoop, id: WindowId, dev: DeviceId, acts: Vec<Act>) {
        for a in acts {
            if let Act::Move(x, y) = a {
                self.point = (x, y);
            }
            if self.game.is_some() {
                self.play_act(event_loop, id, dev, a);
            } else if self.opening.is_none() {
                self.page_act(a);
            }
        }
    }

    /// A gesture on a running game.
    fn play_act(&mut self, event_loop: &ActiveEventLoop, id: WindowId, dev: DeviceId, a: Act) {
        let at = self.logical(self.point);
        let Some(game) = self.game.as_mut() else {
            return;
        };
        let button = |button, state| WindowEvent::MouseInput {
            device_id: dev,
            state,
            button,
        };
        let ev = match a {
            Act::Move(x, y) => WindowEvent::CursorMoved {
                device_id: dev,
                position: PhysicalPosition::new(x, y),
            },
            Act::LeftDown => {
                // A tap in the bars is no click on the picture's edge.
                self.outside = game
                    .overlay
                    .as_ref()
                    .is_some_and(|(o, _)| !o.on_picture(at));
                if self.outside {
                    return;
                }
                button(MouseButton::Left, ElementState::Pressed)
            }
            Act::LeftUp => {
                if std::mem::take(&mut self.outside) {
                    return;
                }
                button(MouseButton::Left, ElementState::Released)
            }
            Act::Right => {
                let down = button(MouseButton::Right, ElementState::Pressed);
                game.window_event(event_loop, id, down);
                button(MouseButton::Right, ElementState::Released)
            }
            Act::Wheel(n) => WindowEvent::MouseWheel {
                device_id: dev,
                delta: MouseScrollDelta::LineDelta(0.0, n as f32),
                phase: TouchPhase::Moved,
            },
            Act::Skip(on) => {
                game.session.set_ctrl(on);
                return;
            }
            Act::Scroll(_) => return,
        };
        game.window_event(event_loop, id, ev);
    }

    /// A gesture on the app's pages.
    fn page_act(&mut self, a: Act) {
        let scale = self.scale();
        match a {
            Act::LeftDown => self.down = self.point,
            Act::LeftUp => {
                let (dx, dy) = (
                    (self.point.0 - self.down.0) / scale,
                    (self.point.1 - self.down.1) / scale,
                );
                if self.stopped {
                    return;
                }
                if dx.hypot(dy) <= TAP_SLOP {
                    let out = self.shell.tap(self.logical(self.point));
                    self.act_on(out);
                } else if self.down.0 / scale < EDGE + self.safe.l
                    && dx > EDGE_SWIPE
                    && dx > dy.abs() * 2.0
                {
                    self.shell.back();
                }
            }
            Act::Scroll(dy) => {
                self.shell.scroll_by(dy / scale);
                self.moves.push((Instant::now(), dy / scale));
            }
            _ => {}
        }
    }

    fn act_on(&mut self, out: Out) {
        match out {
            Out::None => {}
            Out::Play(path, slot) => {
                self.turn(true);
                self.opening = Some(Opening {
                    path,
                    slot,
                    since: Instant::now(),
                    drawn: false,
                });
            }
            Out::AskAccess => {
                if let Some(f) = self.platform.request_access {
                    f();
                }
            }
            Out::OpenFiles => {
                if let Some(f) = self.platform.open_files {
                    f();
                }
            }
            Out::Copy(text) => {
                if (self.platform.copy_text)(&text) {
                    self.shell.notice = None;
                }
            }
            Out::Font => {
                let painter = Painter::new(Fonts::load(self.shell.font_file().as_deref()));
                self.shell.give_painter(painter);
            }
        }
    }

    /// The finger left a list: it runs on at the speed of the last moves.
    fn let_go(&mut self) {
        const LAST: Duration = Duration::from_millis(100);
        let now = Instant::now();
        let last = self.moves.iter().filter(|m| m.0 + LAST > now);
        let (n, sum) = last.fold((0, 0.0), |(n, s), m| (n + 1, s + m.1));
        self.moves.clear();
        if n > 1 {
            self.shell.fling(sum / LAST.as_secs_f64());
            self.ran = now;
        }
    }

    /// Android's back button.
    fn back(&mut self, event_loop: &ActiveEventLoop, id: WindowId, dev: DeviceId) {
        if let Some(game) = self.game.as_mut() {
            if !game.overlay.as_mut().is_some_and(|(o, _)| o.back()) {
                self.play_act(event_loop, id, dev, Act::Right);
            }
        } else if self.opening.is_none() && !self.shell.back() {
            event_loop.exit();
        }
    }

    fn scale(&self) -> f64 {
        self.window.as_ref().map_or(1.0, |w| w.scale_factor())
    }

    fn logical(&self, p: (f64, f64)) -> (f64, f64) {
        let s = self.scale();
        (p.0 / s, p.1 / s)
    }

    fn window_size(&self) -> (u32, u32) {
        self.window.as_ref().map_or((1, 1), |w| {
            let (width, height) = window_size(w);
            (width.max(1), height.max(1))
        })
    }

    /// Draws the library, or the page of a game that opens.
    fn draw_pages(&mut self) {
        let (win, scale, safe) = (self.window_size(), self.scale(), self.safe);
        let Some(gpu) = self.gpu.as_mut() else { return };
        let px = match &mut self.opening {
            Some(o) => {
                o.drawn = win.0 > win.1 || o.since.elapsed() > TURN;
                self.shell.draw_opening(win, scale, safe, &o.path)
            }
            None => self.shell.draw(win, scale, safe),
        };
        gpu.draw(px, win, win, Letterbox::fit(win, win), None);
    }
}

impl ApplicationHandler for MobileApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.paused = false;
        self.asked = None;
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
            // Games may have been copied in, or access given, meanwhile.
            self.shell
                .arrive(self.platform.has_access.is_none_or(|f| f()));
            self.shell.refresh();
            self.open_output();
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.paused = true;
        self.held = None;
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
                let p = (t.location.x, t.location.y);
                self.touch.scale = self.scale();
                let phase = match t.phase {
                    TouchPhase::Started => Phase::Start,
                    TouchPhase::Moved => Phase::Move,
                    TouchPhase::Ended => Phase::End,
                    TouchPhase::Cancelled => Phase::Cancel,
                };
                if phase == Phase::Start {
                    if self.touch.idle() && self.press(t.id, p) {
                        return;
                    }
                    if self.game.is_none() {
                        self.stopped = self.shell.halt();
                        self.moves.clear();
                    }
                }
                if self.held.is_some_and(|h| h.0 == t.id) {
                    if matches!(phase, Phase::End | Phase::Cancel) {
                        self.release(t.id, p, phase == Phase::End);
                    }
                    return;
                }
                let acts = self.touch.event(t.id, phase, p, Instant::now());
                self.apply(event_loop, id, t.device_id, acts);
                if phase == Phase::End && self.game.is_none() {
                    self.let_go();
                }
            }
            WindowEvent::KeyboardInput {
                device_id, event, ..
            } if matches!(
                event.logical_key,
                Key::Named(NamedKey::BrowserBack | NamedKey::GoBack)
            ) =>
            {
                if event.state == ElementState::Pressed && !event.repeat {
                    self.back(event_loop, id, device_id);
                }
            }
            WindowEvent::RedrawRequested if self.game.is_none() => self.draw_pages(),
            WindowEvent::Resized(_) if self.game.is_none() => {
                self.asked = None;
                self.shell.dirty = true;
            }
            // A mouse, or a pointer on a tablet.
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => {
                let a = Act::Move(position.x, position.y);
                self.apply(event_loop, id, device_id, vec![a]);
            }
            WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            } => {
                let p = self.point;
                let act = if state == ElementState::Pressed {
                    self.stopped = false;
                    if self.press(MOUSE, p) {
                        return;
                    }
                    Act::LeftDown
                } else {
                    if self.held.is_some_and(|h| h.0 == MOUSE) {
                        self.release(MOUSE, p, true);
                        return;
                    }
                    Act::LeftUp
                };
                self.apply(event_loop, id, device_id, vec![act]);
            }
            WindowEvent::MouseWheel { delta, .. } if self.game.is_none() => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y) * 60.0,
                    MouseScrollDelta::PixelDelta(p) => p.y / self.scale(),
                };
                self.shell.scroll_by(y);
            }
            other => {
                if let Some(game) = self.game.as_mut() {
                    // Behind an open panel the game takes no input.
                    let input = matches!(
                        other,
                        WindowEvent::KeyboardInput { .. }
                            | WindowEvent::MouseInput { .. }
                            | WindowEvent::MouseWheel { .. }
                    );
                    let held = game.overlay.as_ref().is_some_and(|(o, _)| o.holds());
                    if !(input && held) {
                        game.window_event(event_loop, id, other);
                    }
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
        self.ask_system();
        if let Some(o) = self.opening.take_if(|o| o.drawn) {
            self.start(event_loop, o);
        }
        let now = Instant::now();
        if let Some(size) = self.game.as_ref().map(|g| g.size) {
            let frame = self.overlay_frame(size);
            self.keep_title();
            if let Some(game) = self.game.as_mut() {
                if let Some((_, f)) = game.overlay.as_mut() {
                    *f = frame;
                }
                game.about_to_wait(event_loop);
            }
        } else {
            let mut wake = None;
            if self.shell.run_on((now - self.ran).as_secs_f64().min(0.1)) {
                wake = Some(now + Duration::from_millis(8));
            }
            self.ran = now;
            if self.shell.poll() {
                wake = wake.or(Some(now + Duration::from_millis(100)));
            }
            if self.opening.is_some() {
                self.shell.dirty = true;
                wake = Some(now + Duration::from_millis(30));
            }
            if self.shell.dirty {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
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

/// The iOS app.
#[cfg(target_os = "ios")]
pub fn run_ios() -> Result<(), String> {
    let platform = crate::platform::ios_platform()?;
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    run(event_loop, platform)
}
