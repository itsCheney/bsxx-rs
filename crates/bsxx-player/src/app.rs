//! The window and the frame loop.

use crate::audio::Audio;
use crate::gpu::Gpu;
use crate::keys;
use crate::pace::Pacer;
use crate::platform::window_size;
use crate::ui::overlay::{Frame, Overlay};
use crate::view::{blit, Letterbox};
use bsxx_runtime::screens::{Input, KeyCode};
use bsxx_runtime::session::Session;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode as K, ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

/// The longest stretch of game time one redraw lets pass (a stalled window
/// does not make the game jump ahead).
const MAX_STEP_MS: u64 = 100;

type Surface = softbuffer::Surface<Arc<Window>, Arc<Window>>;

/// Where the picture goes: the GPU (v-synced), or, when there is no usable
/// GPU, the CPU path through softbuffer.
enum Backend {
    Gpu(Box<Gpu>),
    Soft(Surface),
}

pub struct App {
    pub session: Session,
    pub size: (u32, u32),
    pub title: String,
    pub audio: Option<Audio>,
    window: Option<Arc<Window>>,
    backend: Option<Backend>,
    last: Option<Instant>,
    pacer: Pacer,
    /// Window pixels of the pointer.
    cursor: (f64, f64),
    mods: ModifiersState,
    /// Left and right mouse buttons held.
    buttons: (bool, bool),
    /// Where the input method was told the caret is; `None` while it is off.
    ime: Option<(i32, i32, i32, i32)>,
    /// The last inner size the aspect lock saw or asked for.
    locked: (u32, u32),
    /// Inside the mobile app: the window is the whole screen and belongs to
    /// the app, so there is no aspect lock or full-screen switch, and the
    /// end of the game is reported in `ended` instead of closing the loop.
    pub embedded: bool,
    /// Set when an embedded game ends: Ok on its own quit, else the error.
    pub ended: Option<Result<(), String>>,
    /// In the background (mobile): the game waits.
    paused: bool,
    /// The app's buttons around the picture and its menu, and what their
    /// places depend on.
    pub overlay: Option<(Overlay, Frame)>,
}

impl App {
    pub fn new(session: Session, size: (u32, u32), title: String, audio: Option<Audio>) -> App {
        App {
            session,
            size,
            title,
            audio,
            window: None,
            backend: None,
            last: None,
            pacer: Pacer::new(Instant::now()),
            cursor: (0.0, 0.0),
            mods: ModifiersState::empty(),
            buttons: (false, false),
            ime: None,
            locked: size,
            embedded: false,
            ended: None,
            paused: false,
            overlay: None,
        }
    }

    /// Runs the game in a window the caller made (the mobile app's single
    /// window) and opens the picture output for it.
    pub fn attach(&mut self, event_loop: &ActiveEventLoop, window: Arc<Window>) {
        self.window = Some(window);
        self.open_backend(event_loop);
    }

    /// Ends the game loop: the desktop closes, the mobile app goes back to
    /// its game list.
    fn end(&mut self, event_loop: &ActiveEventLoop, result: Result<(), String>) {
        if self.embedded {
            self.ended = Some(result);
        } else {
            if let Err(e) = result {
                eprintln!("bsxx-player: {e}");
            }
            event_loop.exit();
        }
    }

    /// Opens the GPU output (or the software one) for the window.
    fn open_backend(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else {
            return;
        };
        match Gpu::new(window.clone(), self.size) {
            Ok(g) => {
                println!("video: GPU ({}), v-sync, at most 60 fps", g.adapter);
                self.backend = Some(Backend::Gpu(Box::new(g)));
            }
            Err(e) => {
                eprintln!("bsxx-player: no GPU output ({e}); drawing in software");
                let surface = softbuffer::Context::new(window.clone())
                    .and_then(|c| softbuffer::Surface::new(&c, window.clone()));
                match surface {
                    Ok(s) => self.backend = Some(Backend::Soft(s)),
                    Err(e) => {
                        self.end(event_loop, Err(format!("cannot draw into the window: {e}")));
                        return;
                    }
                }
            }
        }
        self.last = Some(Instant::now());
        self.pacer = Pacer::new(Instant::now());
    }

    fn game_point(&self) -> (i32, i32) {
        let Some(w) = &self.window else {
            return (0, 0);
        };
        let placed = self.overlay.as_ref();
        placed
            .and_then(|(o, _)| o.letterbox(w.scale_factor()))
            .unwrap_or_else(|| Letterbox::fit(window_size(w), self.size))
            .to_game(self.cursor, self.size)
            .unwrap_or((0, 0))
    }

    /// Alt+Enter and F11: flips the setting; `sync_fullscreen` applies it.
    fn toggle_fullscreen(&mut self) {
        let on = !self.session.fullscreen();
        self.session.set_fullscreen(on);
        self.sync_fullscreen();
    }

    /// Makes the window follow the screen mode setting (the config screen
    /// changes it too).
    fn sync_fullscreen(&self) {
        if self.embedded {
            return;
        }
        let Some(w) = &self.window else { return };
        let want = self.session.fullscreen();
        if want != w.fullscreen().is_some() {
            w.set_fullscreen(want.then_some(Fullscreen::Borderless(None)));
        }
    }

    /// Lets the real time since the last frame pass in the game, mixes the
    /// sound for it and draws.
    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        // While the app is in the background (no surface) the game waits.
        if self.paused || self.backend.is_none() || self.ended.is_some() {
            return;
        }
        let now = Instant::now();
        let dt = self
            .last
            .map_or(0, |t| now.duration_since(t).as_millis() as u64);
        self.last = Some(now);
        if let Some((o, _)) = &mut self.overlay {
            o.pass(dt);
            if o.holds() {
                self.draw();
                return;
            }
        }
        if let Err(e) = self.session.advance(dt.min(MAX_STEP_MS)) {
            self.end(event_loop, Err(e.to_string()));
            return;
        }
        // The events are for traces; sound is played by the mixer.
        drop(self.session.take_events());
        let audio = self.session.take_audio();
        if let Some(a) = &self.audio {
            a.push(&audio);
        }
        if self.session.has_quit() {
            self.end(event_loop, Ok(()));
            return;
        }
        self.sync_fullscreen();
        self.sync_ime();
        self.draw();
    }

    /// Lets the input method work while the game takes typed text, with its
    /// candidates at the caret.
    fn sync_ime(&mut self) {
        let area = self.session.text_area();
        if area == self.ime {
            return;
        }
        let Some(w) = &self.window else { return };
        if area.is_some() != self.ime.is_some() {
            w.set_ime_allowed(area.is_some());
        }
        if let Some((x, y, cw, ch)) = area {
            let lb = self
                .overlay
                .as_ref()
                .and_then(|(o, _)| o.letterbox(w.scale_factor()))
                .unwrap_or_else(|| Letterbox::fit(window_size(w), self.size));
            let (sx, sy) = (lb.w / f64::from(self.size.0), lb.h / f64::from(self.size.1));
            w.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(
                    lb.x + f64::from(x) * sx,
                    lb.y + f64::from(y) * sy,
                ),
                winit::dpi::PhysicalSize::new(f64::from(cw) * sx, f64::from(ch) * sy),
            );
        }
        self.ime = area;
    }

    fn draw(&mut self) {
        let (Some(window), Some(backend)) = (&self.window, &mut self.backend) else {
            return;
        };
        let win = window_size(window);
        let canvas = self.session.snapshot();
        let size = (canvas.width, canvas.height);
        let mut lb = Letterbox::fit(win, size);
        let mut over = None;
        if let Some((o, frame)) = &mut self.overlay {
            let scale = window.scale_factor();
            let look = o.look(&self.session);
            let new = o.draw(win, scale, *frame, look);
            lb = o.letterbox(scale).unwrap_or(lb);
            over = Some((o.pixels(), new));
        }
        match backend {
            Backend::Gpu(gpu) => {
                window.pre_present_notify();
                gpu.draw(&canvas.rgba, size, win, lb, over);
            }
            Backend::Soft(surface) => {
                let (Some(w), Some(h)) = (
                    std::num::NonZeroU32::new(win.0),
                    std::num::NonZeroU32::new(win.1),
                ) else {
                    return;
                };
                if surface.resize(w, h).is_err() {
                    return;
                }
                let Ok(mut buf) = surface.buffer_mut() else {
                    return;
                };
                blit(&mut buf, win.0, win.1, &canvas.rgba, size.0, size.1, lb);
                if let Some((px, _)) = over {
                    crate::view::blend(&mut buf, px);
                }
                window.pre_present_notify();
                let _ = buf.present();
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.paused {
            self.paused = false;
            self.last = Some(Instant::now());
        }
        if self.window.is_some() {
            // Back from the background (mobile): the surface is new.
            if self.backend.is_none() {
                self.open_backend(event_loop);
            }
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(self.size.0, self.size.1));
        match event_loop.create_window(attrs) {
            Ok(w) => self.attach(event_loop, Arc::new(w)),
            Err(e) => self.end(event_loop, Err(format!("cannot open a window: {e}"))),
        }
    }

    /// Mobile apps in the background: the game waits, and the settings are
    /// written as at the end, since the system may close a background app
    /// without notice. Android also takes the surface away.
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.paused = true;
        if cfg!(target_os = "android") {
            self.backend = None;
        }
        self.buttons = (false, false);
        self.session.set_buttons(false, false);
        self.session.set_ctrl(false);
        if let Err(e) = self.session.write_common() {
            eprintln!("bsxx-player: common.dat not written: {e}");
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // The close button asks "quit?" like Escape; the frame exits when
            // the answer is yes.
            WindowEvent::CloseRequested => self.session.close_requested(),
            WindowEvent::Resized(new) => {
                let (new, prev) = ((new.width, new.height), self.locked);
                self.locked = new;
                if let Some(w) = self.window.as_ref().filter(|_| !self.embedded) {
                    // Full screen and maximized windows keep the letterbox.
                    if w.fullscreen().is_none() && !w.is_maximized() {
                        if let Some(fit) = crate::view::lock_aspect(new, prev, self.size) {
                            self.locked = fit;
                            let _ =
                                w.request_inner_size(winit::dpi::PhysicalSize::new(fit.0, fit.1));
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                // The cap: a redraw before the frame is due (a faster
                // display, an expose) is dropped.
                if self.pacer.ready(Instant::now()) {
                    self.frame(event_loop);
                    // After the present, which on the GPU waited for vblank.
                    self.pacer.presented(Instant::now());
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                if !self.mods.control_key() {
                    self.session.set_ctrl(false);
                }
            }
            WindowEvent::Focused(false) => {
                self.buttons = (false, false);
                self.session.set_buttons(false, false);
                self.session.set_ctrl(false);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                let (x, y) = self.game_point();
                self.session.input(Input::Move(x, y));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (x, y) = self.game_point();
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        self.buttons.0 = true;
                        self.session.set_buttons(self.buttons.0, self.buttons.1);
                        self.session.left_down(x, y)
                    }
                    (MouseButton::Left, ElementState::Released) => {
                        self.buttons.0 = false;
                        self.session.set_buttons(self.buttons.0, self.buttons.1);
                        self.session.left_up(x, y)
                    }
                    (MouseButton::Right, ElementState::Pressed) => {
                        self.buttons.1 = true;
                        self.session.set_buttons(self.buttons.0, self.buttons.1);
                        self.session.input(Input::RightDown(x, y))
                    }
                    (MouseButton::Middle, ElementState::Pressed) => {
                        self.session.input(Input::MiddleDown(x, y))
                    }
                    (MouseButton::Right, ElementState::Released) => {
                        self.buttons.1 = false;
                        self.session.set_buttons(self.buttons.0, self.buttons.1);
                        self.session.input(Input::RightUp(x, y))
                    }
                    (MouseButton::Middle, ElementState::Released) => {
                        self.session.input(Input::MiddleUp(x, y))
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y,
                };
                if y != 0.0 {
                    self.session
                        .input(Input::Wheel(if y > 0.0 { 1 } else { -1 }));
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => self.session.text_input(&text),
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                if let PhysicalKey::Code(K::ControlLeft | K::ControlRight) = event.physical_key {
                    // Every repeat counts: the engine starts skip on each
                    // key-down message of Ctrl.
                    self.session.set_ctrl(pressed);
                    return;
                }
                if !pressed {
                    return;
                }
                let code = event.physical_key;
                if (code == PhysicalKey::Code(K::Enter) && self.mods.alt_key())
                    || code == PhysicalKey::Code(K::F11)
                {
                    if !event.repeat {
                        self.toggle_fullscreen();
                    }
                    return;
                }
                let Some(key) = keys::map(code) else { return };
                // A held Enter or Space would run through the whole text.
                if event.repeat && matches!(key, KeyCode::Enter | KeyCode::Space) {
                    return;
                }
                self.session.key_down(key);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.paused || self.ended.is_some() {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let Some(w) = &self.window else { return };
        // Sleep until the next frame is due; no polling. Input events wake
        // the loop at any time.
        if self.pacer.ready(Instant::now()) {
            w.request_redraw();
            event_loop.set_control_flow(ControlFlow::Wait);
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.pacer.due()));
        }
    }
}
