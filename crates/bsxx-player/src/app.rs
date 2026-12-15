//! The window and the frame loop.

use crate::audio::Audio;
use crate::keys;
use crate::view::{blit, Letterbox};
use bsxx_runtime::screens::{Input, KeyCode};
use bsxx_runtime::session::Session;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode as K, ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

/// One frame of about 60 per second.
const FRAME: Duration = Duration::from_millis(16);
/// The longest stretch of game time one redraw lets pass (a stalled window
/// does not make the game jump ahead).
const MAX_STEP_MS: u64 = 100;

type Surface = softbuffer::Surface<Arc<Window>, Arc<Window>>;

pub struct App {
    pub session: Session,
    pub size: (u32, u32),
    pub title: String,
    pub audio: Option<Audio>,
    window: Option<Arc<Window>>,
    surface: Option<Surface>,
    last: Option<Instant>,
    next: Instant,
    /// Window pixels of the pointer.
    cursor: (f64, f64),
    mods: ModifiersState,
    /// Left and right mouse buttons held.
    buttons: (bool, bool),
    /// The last inner size the aspect lock saw or asked for.
    locked: (u32, u32),
}

impl App {
    pub fn new(session: Session, size: (u32, u32), title: String, audio: Option<Audio>) -> App {
        App {
            session,
            size,
            title,
            audio,
            window: None,
            surface: None,
            last: None,
            next: Instant::now(),
            cursor: (0.0, 0.0),
            mods: ModifiersState::empty(),
            buttons: (false, false),
            locked: size,
        }
    }

    fn game_point(&self) -> (i32, i32) {
        let win = self.window.as_ref().map_or((1, 1), |w| {
            let s = w.inner_size();
            (s.width, s.height)
        });
        Letterbox::fit(win, self.size)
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
        let Some(w) = &self.window else { return };
        let want = self.session.fullscreen();
        if want != w.fullscreen().is_some() {
            w.set_fullscreen(want.then_some(Fullscreen::Borderless(None)));
        }
    }

    /// Lets the real time since the last frame pass in the game, mixes the
    /// sound for it and draws.
    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let dt = self
            .last
            .map_or(0, |t| now.duration_since(t).as_millis() as u64);
        self.last = Some(now);
        if let Err(e) = self.session.advance(dt.min(MAX_STEP_MS)) {
            eprintln!("bsxx-player: {e}");
            event_loop.exit();
            return;
        }
        // The events are for traces; sound is played by the mixer.
        drop(self.session.take_events());
        let audio = self.session.take_audio();
        if let Some(a) = &self.audio {
            a.push(&audio);
        }
        if self.session.has_quit() {
            event_loop.exit();
            return;
        }
        self.sync_fullscreen();
        self.draw();
    }

    fn draw(&mut self) {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return;
        };
        let s = window.inner_size();
        let (Some(w), Some(h)) = (
            std::num::NonZeroU32::new(s.width),
            std::num::NonZeroU32::new(s.height),
        ) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else {
            return;
        };
        let canvas = self.session.snapshot();
        let lb = Letterbox::fit((s.width, s.height), (canvas.width, canvas.height));
        blit(
            &mut buf,
            s.width,
            s.height,
            &canvas.rgba,
            canvas.width,
            canvas.height,
            lb,
        );
        window.pre_present_notify();
        let _ = buf.present();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title.clone())
            .with_inner_size(LogicalSize::new(self.size.0, self.size.1));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("bsxx-player: cannot open a window: {e}");
                event_loop.exit();
                return;
            }
        };
        let surface = softbuffer::Context::new(window.clone())
            .and_then(|c| softbuffer::Surface::new(&c, window.clone()));
        match surface {
            Ok(s) => self.surface = Some(s),
            Err(e) => {
                eprintln!("bsxx-player: cannot draw into the window: {e}");
                event_loop.exit();
                return;
            }
        }
        self.window = Some(window);
        self.last = Some(Instant::now());
        self.next = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // The close button asks "quit?" like Escape; the frame exits when
            // the answer is yes.
            WindowEvent::CloseRequested => self.session.close_requested(),
            WindowEvent::Resized(new) => {
                let (new, prev) = ((new.width, new.height), self.locked);
                self.locked = new;
                if let Some(w) = &self.window {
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
                self.frame(event_loop);
                self.next = Instant::now() + FRAME;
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
                    (MouseButton::Right, ElementState::Released) => {
                        self.buttons.1 = false;
                        self.session.set_buttons(self.buttons.0, self.buttons.1);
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
        let Some(w) = &self.window else { return };
        if Instant::now() >= self.next {
            w.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}
