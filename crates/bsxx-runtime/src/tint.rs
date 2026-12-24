//! The colour adjustment of the character pictures.
//!
//! The layer manager holds two adjustments, each an operator and a colour
//! 0xAARRGGBB: one the script sets (`system "color adjustment *0x40fa9600"`)
//! and one that comes with the background picture, by its name in
//! `[bu color adjustment]` of `bsxx.cfg`. The script's wins while its
//! operator is set. Only character pictures (kind 3) are tinted, on their
//! finished surface: body, hair and face together.

use bsxx_format::cfg::Config;

/// The section of `bsxx.cfg` with the adjustment of each background.
pub const SECTION: &str = "bu color adjustment";

/// An operator (`*`, `+`, `-`, `/`, `&` or `^` as a character code, 0 for
/// none) and a colour 0xAARRGGBB, whose alpha is the strength.
pub type Adjust = (u32, u32);

/// The colour state of the layer manager, as a slot file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColourState {
    /// `color adjustment on` and `off`.
    pub enabled: bool,
    pub script: Adjust,
    pub background: Adjust,
}

impl Default for ColourState {
    fn default() -> ColourState {
        ColourState {
            enabled: true,
            script: (0, 0),
            background: (0, 0),
        }
    }
}

impl ColourState {
    /// The adjustment that applies now.
    pub fn active(&self) -> Adjust {
        match self {
            c if !c.enabled => (0, 0),
            c if c.script.0 != 0 => c.script,
            c => c.background,
        }
    }

    /// `system "color adjustment ..."`: `on`, `off` or an adjustment. An
    /// empty text changes nothing.
    pub fn command(&mut self, text: &str) {
        match text {
            "on" => self.enabled = true,
            "off" => self.enabled = false,
            "" => {}
            t => self.script = parse(t),
        }
    }
}

/// Reads `*0xAARRGGBB`. The first character is the operator (any other than
/// the six is none), the rest is read like `wcstoul` with base 16: digits up
/// to the first other character, too large a number is 0xFFFFFFFF.
pub fn parse(text: &str) -> Adjust {
    let mut cs = text.chars();
    let op = match cs.next() {
        Some(c) if "*+-/&^".contains(c) => c as u32,
        _ => 0,
    };
    let hex = cs.as_str().trim_start();
    let hex = hex
        .strip_prefix("0x")
        .or_else(|| hex.strip_prefix("0X"))
        .unwrap_or(hex);
    let colour = hex
        .chars()
        .map_while(|c| c.to_digit(16))
        .fold(0u64, |v, d| {
            (v << 4 | u64::from(d)).min(u64::from(u32::MAX) + 1)
        });
    (op, u32::try_from(colour).unwrap_or(u32::MAX))
}

/// The adjustment `[bu color adjustment]` gives the background `name`.
pub fn of_background(cfg: Option<&Config>, name: &str) -> Adjust {
    cfg.and_then(|c| c.section(SECTION))
        .and_then(|s| s.get(name))
        .map_or((0, 0), |v| parse(v.trim()))
}

/// One channel: `d` the picture's value, `s` the colour's, `a` its alpha.
fn channel(op: u8, d: i32, s: i32, a: i32) -> u8 {
    // The colour of the two burns moves toward white as the alpha falls.
    let faded = || i32::from((s * a / 255 - a - 1) as u8);
    let toward = |full: i32| {
        if a == 255 {
            full
        } else {
            d + (((full - d) * a) >> 8)
        }
    };
    (match op {
        b'*' => toward((d * s) >> 8),
        b'+' => (d + ((s * a) >> 8)).min(255),
        b'-' => (d - ((s * a) >> 8)).max(0),
        b'/' => {
            let s = faded();
            if d + s < 255 {
                0
            } else if s == 0 {
                255
            } else {
                (d - 255) * 255 / s + 255
            }
        }
        b'&' => (d + faded() - 255).max(0),
        b'^' => toward(if s == 255 {
            d
        } else {
            (d * 255 / (255 - s)).min(255)
        }),
        _ => d,
    }) as u8
}

/// Tints RGBA pixels in place. Pixels with alpha 0 and all alpha values
/// stay as they are; a colour with alpha 0 does nothing.
pub fn apply(rgba: &mut [u8], (op, colour): Adjust) {
    let [a, r, g, b] = colour.to_be_bytes();
    if op == 0 || a == 0 {
        return;
    }
    let tables = [r, g, b].map(|s| {
        std::array::from_fn::<u8, 256, _>(|d| {
            channel(op as u8, d as i32, i32::from(s), i32::from(a))
        })
    });
    for px in rgba.chunks_exact_mut(4).filter(|p| p[3] != 0) {
        for (v, t) in px.iter_mut().zip(&tables) {
            *v = t[*v as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(op: char, colour: u32, px: [u8; 4]) -> [u8; 4] {
        let mut p = px;
        apply(&mut p, (op as u32, colour));
        p
    }

    #[test]
    fn reads_an_adjustment() {
        assert_eq!(parse("*0x267e8080"), ('*' as u32, 0x267e_8080));
        assert_eq!(parse("&33FF00zz"), ('&' as u32, 0x33ff00));
        assert_eq!(parse("!0x10"), (0, 0x10));
        assert_eq!(parse("+0x123456789"), ('+' as u32, u32::MAX));
    }

    #[test]
    fn full_strength() {
        let px = [200, 100, 50, 77];
        assert_eq!(one('*', 0xff80_ff00, px), [100, 99, 0, 77]);
        assert_eq!(one('+', 0xff80_1000, px), [255, 115, 50, 77]);
        assert_eq!(one('-', 0xff80_ff00, px), [73, 0, 50, 77]);
        assert_eq!(one('^', 0xff80_ff00, px), [255, 100, 50, 77]);
        assert_eq!(one('&', 0xffff_c8ff, px), [200, 45, 50, 77]);
        assert_eq!(one('/', 0xffff_c8ff, px), [200, 58, 50, 77]);
    }

    #[test]
    fn part_strength_and_clear_pixels() {
        let px = [200, 100, 50, 77];
        // 200 * 128 >> 8 is 100; a quarter of the way there, rounded down.
        assert_eq!(one('*', 0x4080_8080, px), [175, 87, 43, 77]);
        // 0x33: white stays white, black pulls down by the strength.
        assert_eq!(one('&', 0x33ff_0000, px), [200, 49, 0, 77]);
        assert_eq!(one('*', 0x0000_0000, px), px);
        assert_eq!(one('*', 0xff00_0000, [9, 9, 9, 0]), [9, 9, 9, 0]);
    }

    #[test]
    fn script_wins_and_off_stops_both() {
        let mut c = ColourState {
            background: (42, 1),
            ..Default::default()
        };
        assert_eq!(c.active(), (42, 1));
        c.command("+0x02");
        assert_eq!(c.active(), (43, 2));
        c.command("off");
        assert_eq!(c.active(), (0, 0));
        c.command("on");
        c.command("");
        assert_eq!(c.active(), (43, 2));
    }
}
