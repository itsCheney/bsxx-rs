//! The mobile app's own screens: the library around the games, and the
//! buttons beside a running one. Everything is drawn here, the same on both
//! systems.

pub mod icons;
pub mod overlay;
pub mod paint;
pub mod shell;

use icons::Icon;
use paint::{Face, Painter, Rect, Rgb};

/// The colours of a theme.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub back: Rgb,
    pub panel: Rgb,
    pub raised: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub line: Rgb,
    /// The main button and its text.
    pub main: Rgb,
    pub on_main: Rgb,
    /// Switches that are on, marks.
    pub accent: Rgb,
}

pub const DARK: Theme = Theme {
    back: 0x16121F,
    panel: 0x241D33,
    raised: 0x342B48,
    text: 0xF2EDE6,
    dim: 0xB9AFC9,
    line: 0x3A3150,
    main: 0xF0EBE4,
    on_main: 0x45306C,
    accent: 0xC9B6F2,
};

pub const LIGHT: Theme = Theme {
    back: 0xF3F1F7,
    panel: 0xFFFFFF,
    raised: 0xE6E1EF,
    text: 0x1E1730,
    dim: 0x5F5573,
    line: 0xD9D3E4,
    main: 0x45306C,
    on_main: 0xFFFFFF,
    accent: 0x45306C,
};

/// The paper of the covers' lower band, and the ink on it.
pub const PAPER: Rgb = 0xF0EBE4;
pub const INK: Rgb = 0x2B2140;
pub const PURPLE: Rgb = 0x45306C;

/// Safe borders in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Safe {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

/// A wide button with a word and maybe an icon in it.
pub fn button(p: &mut Painter, r: Rect, label: &str, icon: Option<Icon>, back: Rgb, ink: Rgb) {
    p.round(r, 12.0, back);
    let room = r.w - 20.0 - if icon.is_some() { 28.0 } else { 0.0 };
    let mut size = 17.0;
    while size > 12.0 && p.measure(label, size, Face::Bold) > room {
        size -= 1.0;
    }
    let label = p.fit(label, room, size, Face::Bold);
    let w = p.measure(&label, size, Face::Bold);
    let all = w + if icon.is_some() { 28.0 } else { 0.0 };
    let mut x = r.x + (r.w - all) / 2.0;
    let y = r.y + r.h / 2.0;
    if let Some(i) = icon {
        p.icon(i, (x + 10.0, y), 22.0, ink);
        x += 28.0;
    }
    p.text(&label, x, y + size * 0.36, size, Face::Bold, ink);
}
