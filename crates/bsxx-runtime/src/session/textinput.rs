//! Typed text for the screens that take it (the bu editor).

use super::*;

impl Session {
    /// Text the input method committed; it goes to the top screen.
    pub fn text_input(&mut self, text: &str) {
        if let Some(step) = self.with_top(|sc, ctx| {
            sc.text(ctx, text);
            ScreenStep::Continue
        }) {
            self.apply_step(step);
        }
    }

    /// Where the text being typed goes (x, y, width, height in game
    /// pixels), when a screen takes text now.
    pub fn text_area(&self) -> Option<(i32, i32, i32, i32)> {
        self.screens.last().and_then(|s| s.text_area())
    }
}
