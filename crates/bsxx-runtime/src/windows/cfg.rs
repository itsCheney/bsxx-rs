//! The window settings of `bsxx.cfg`.
//!
//! Guess: this is a stand-in. Another part of the project reads the whole
//! file; until that reader lands, this module holds plain structs and a small
//! loader that fills only the keys the window drawing needs. The structs are
//! meant to be filled from the real reader later, and the loader dropped.
//!
//! The file is Shift-JIS text of `[section]` lines and `key = value` lines;
//! `;` starts a comment; keys and values may be padded with tabs.

use std::collections::HashMap;

/// A rectangle: position and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectCfg {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// `[default font]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontCfg {
    /// Point size; pixels are `size * 96 / 72`.
    pub size: i32,
    pub weight: i32,
    /// Advance of every character, in pixels.
    pub width: i32,
    /// Line pitch, in pixels.
    pub height: i32,
    /// Cells per line.
    pub line_length: i32,
    /// Outline on (any non-zero value).
    pub edge: bool,
    /// Shadow offset in pixels; 0 is none.
    pub shadow: i32,
    pub fontface: String,
    /// Name of a font file in the game folder.
    pub eudcfontface: String,
    /// Characters that may hang at the end of a full line.
    pub prohibited: String,
}

/// A strip of frames: the size of one frame, frames per row, total frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripCfg {
    pub frame_w: i32,
    pub frame_h: i32,
    pub columns: i32,
    pub count: i32,
}

/// `[message window]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessageWindowCfg {
    pub base_window: String,
    /// None: centred, resting on the bottom edge.
    pub base_pos: Option<(i32, i32)>,
    /// Milliseconds per character at the slowest setting.
    pub speed: i32,
    pub name: RectCfg,
    /// 0xAARRGGBB; the alpha byte is not used.
    pub name_color: u32,
    pub text: RectCfg,
    pub face_pos: (i32, i32),
    pub unagashi_icon: Option<String>,
    pub unagashi_pos: (i32, i32),
    pub unagashi_info: Option<StripCfg>,
    pub unagashi_speed: i32,
}

/// One `design%d` block of `[select window]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectDesignCfg {
    pub item: String,
    pub interval: i32,
    pub interval_width: i32,
    pub text_pos: (i32, i32),
    /// 0 left, 1 centre, 2 right.
    pub alignment: i32,
    pub default_color: u32,
    pub already_color: u32,
    pub select_color: u32,
    pub header_footer: bool,
    pub icon_name: Option<String>,
}

/// `[select window]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectWindowCfg {
    pub vertical_datum_line: i32,
    pub auto_type: i32,
    /// Designs 0 to 9; a missing one is `None`.
    pub designs: Vec<Option<SelectDesignCfg>>,
}

/// An icon with a position.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IconCfg {
    pub name: String,
    pub pos: (i32, i32),
}

/// `[game menu]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GameMenuCfg {
    pub base: String,
    pub base_pos: Option<(i32, i32)>,
    pub autoex: Option<IconCfg>,
    pub cut_in: Option<IconCfg>,
    pub hold: Option<IconCfg>,
}

/// `[information window]` and `[extra window]`: a picture and a hold icon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlainWindowCfg {
    pub base: String,
    pub base_pos: Option<(i32, i32)>,
    pub hold: Option<IconCfg>,
}

/// Everything the window drawing reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowsCfg {
    pub font: FontCfg,
    pub message: MessageWindowCfg,
    pub select: SelectWindowCfg,
    pub game: GameMenuCfg,
    pub info: PlainWindowCfg,
    pub extra: PlainWindowCfg,
}

/// Decodes the Shift-JIS bytes of the file.
pub fn decode(bytes: &[u8]) -> String {
    let (s, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    s.into_owned()
}

type Section = HashMap<String, String>;

/// Sections by lower-case name; a key seen twice keeps its last value.
fn parse_sections(text: &str) -> HashMap<String, Section> {
    let mut out: HashMap<String, Section> = HashMap::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let name = rest.trim_end_matches(']').trim().to_lowercase();
            out.entry(name.clone()).or_default();
            cur = Some(name);
            continue;
        }
        let (Some(sec), Some((k, v))) = (&cur, line.split_once('=')) else {
            continue;
        };
        out.entry(sec.clone())
            .or_default()
            .insert(k.trim().to_lowercase(), v.trim().to_string());
    }
    out
}

fn int(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return i64::from_str_radix(h, 16).ok();
    }
    s.parse().ok()
}

fn ints(s: &str) -> Vec<i32> {
    s.split(',')
        .map(|p| int(p).unwrap_or(0) as i32)
        .collect::<Vec<_>>()
}

fn get_int(sec: &Section, key: &str) -> Option<i32> {
    sec.get(key).and_then(|v| int(v)).map(|v| v as i32)
}

fn get_pair(sec: &Section, key: &str) -> Option<(i32, i32)> {
    let v = ints(sec.get(key)?);
    (v.len() >= 2).then(|| (v[0], v[1]))
}

fn get_rect(sec: &Section, key: &str) -> RectCfg {
    let v = sec.get(key).map(|s| ints(s)).unwrap_or_default();
    let at = |i: usize| v.get(i).copied().unwrap_or(0);
    RectCfg {
        x: at(0),
        y: at(1),
        w: at(2),
        h: at(3),
    }
}

fn get_color(sec: &Section, key: &str) -> u32 {
    sec.get(key)
        .and_then(|v| int(v))
        .map(|v| v as u32)
        .unwrap_or(0)
}

fn get_str(sec: &Section, key: &str) -> Option<String> {
    sec.get(key).filter(|v| !v.is_empty()).cloned()
}

fn get_icon(sec: &Section, icon: &str, pos: &str) -> Option<IconCfg> {
    Some(IconCfg {
        name: get_str(sec, icon)?,
        pos: get_pair(sec, pos).unwrap_or((0, 0)),
    })
}

fn load_font(sec: &Section) -> FontCfg {
    FontCfg {
        size: get_int(sec, "size").unwrap_or(0),
        weight: get_int(sec, "weight").unwrap_or(0),
        width: get_int(sec, "width").unwrap_or(0),
        height: get_int(sec, "height").unwrap_or(0),
        line_length: get_int(sec, "line length").unwrap_or(0),
        edge: get_int(sec, "edge").unwrap_or(0) != 0,
        shadow: get_int(sec, "shadow").unwrap_or(0),
        fontface: get_str(sec, "fontface").unwrap_or_default(),
        eudcfontface: get_str(sec, "eudcfontface").unwrap_or_default(),
        // Guess: the text is kept as typed, so a backslash and an `n` at its
        // end are two characters of the set (the backslash is what matters:
        // a line break written in a script may follow a full line).
        prohibited: get_str(sec, "prohibited").unwrap_or_default(),
    }
}

fn load_message(sec: &Section) -> MessageWindowCfg {
    // Four numbers: frame width, frame height, frames per row, frames.
    // One number: that many frames stacked, as wide as the picture.
    let unagashi_info = sec.get("unagashi info").map(|s| ints(s)).and_then(|v| {
        if v.len() >= 4 {
            Some(StripCfg {
                frame_w: v[0],
                frame_h: v[1],
                columns: v[2].max(1),
                count: v[3].max(1),
            })
        } else if v.len() == 1 {
            Some(StripCfg {
                frame_w: 0,
                frame_h: 0,
                columns: 1,
                count: v[0].max(1),
            })
        } else {
            None
        }
    });
    MessageWindowCfg {
        base_window: get_str(sec, "base window").unwrap_or_default(),
        base_pos: get_pair(sec, "base pos"),
        speed: get_int(sec, "speed").unwrap_or(0),
        name: get_rect(sec, "name"),
        name_color: get_color(sec, "name color"),
        text: get_rect(sec, "text"),
        face_pos: get_pair(sec, "face pos").unwrap_or((0, 0)),
        unagashi_icon: get_str(sec, "unagashi icon"),
        unagashi_pos: get_pair(sec, "unagashi pos").unwrap_or((0, 0)),
        unagashi_info,
        unagashi_speed: get_int(sec, "unagashi speed").unwrap_or(0),
    }
}

fn load_select(sec: &Section) -> SelectWindowCfg {
    let mut designs = Vec::new();
    for n in 0..10 {
        let k = |name: &str| format!("design{n} {name}");
        let design = get_str(sec, &k("item")).map(|item| SelectDesignCfg {
            item,
            interval: get_int(sec, &k("interval")).unwrap_or(0),
            interval_width: get_int(sec, &k("interval width")).unwrap_or(0),
            text_pos: get_pair(sec, &k("text pos")).unwrap_or((0, 0)),
            alignment: get_int(sec, &k("alignment")).unwrap_or(0),
            default_color: get_color(sec, &k("default color")),
            already_color: get_color(sec, &k("already color")),
            select_color: get_color(sec, &k("select color")),
            header_footer: get_int(sec, &k("header/footer")).unwrap_or(0) != 0,
            icon_name: get_str(sec, &k("icon name")),
        });
        designs.push(design);
    }
    SelectWindowCfg {
        vertical_datum_line: get_int(sec, "vertical datum line").unwrap_or(0),
        auto_type: get_int(sec, "option2 auto type").unwrap_or(0),
        designs,
    }
}

fn load_plain(sec: &Section) -> PlainWindowCfg {
    PlainWindowCfg {
        base: get_str(sec, "base").unwrap_or_default(),
        base_pos: get_pair(sec, "base pos"),
        hold: get_icon(sec, "hold icon", "hold pos"),
    }
}

/// Reads the window settings from the file's bytes.
pub fn load(bytes: &[u8]) -> WindowsCfg {
    load_text(&decode(bytes))
}

/// Reads the window settings from decoded text.
pub fn load_text(text: &str) -> WindowsCfg {
    let secs = parse_sections(text);
    let empty = Section::new();
    let sec = |n: &str| secs.get(n).unwrap_or(&empty);
    let game = sec("game menu");
    WindowsCfg {
        font: load_font(sec("default font")),
        message: load_message(sec("message window")),
        select: load_select(sec("select window")),
        game: GameMenuCfg {
            base: get_str(game, "base").unwrap_or_default(),
            base_pos: get_pair(game, "base pos"),
            autoex: get_icon(game, "autoex icon", "autoex pos"),
            cut_in: get_icon(game, "cut-in icon", "cut-in pos"),
            hold: get_icon(game, "hold icon", "hold pos"),
        },
        info: load_plain(sec("information window")),
        extra: load_plain(sec("extra window")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_comments_and_tabs() {
        let text = "[default font]\n\nsize\t\t= 17\t; point\nwidth = 26\nedge = 2\n\
                    prohibited = ab\\n\n[message window]\nbase window\t= msg ;x\n\
                    base pos = 0, 619\nname = 1, 2, 3, 4\nname color = 0xffff8822\n\
                    unagashi info = 38, 38, 1, 8\n; comment line\n";
        let c = load_text(text);
        assert_eq!((c.font.size, c.font.width, c.font.edge), (17, 26, true));
        assert_eq!(c.font.prohibited, "ab\\n");
        assert_eq!(c.message.base_window, "msg");
        assert_eq!(c.message.base_pos, Some((0, 619)));
        assert_eq!(
            c.message.name,
            RectCfg {
                x: 1,
                y: 2,
                w: 3,
                h: 4
            }
        );
        assert_eq!(c.message.name_color, 0xffff8822);
        assert_eq!(c.message.unagashi_info.unwrap().count, 8);
        assert!(c.select.designs.iter().all(|d| d.is_none()));
    }

    #[test]
    fn reads_select_designs_and_icons() {
        let text = "[select window]\nvertical datum line = 363\n\
                    design1 item = it\ndesign1 interval = 10\ndesign1 text pos = 220, 6\n\
                    design1 select color = 0xffff0000\n[game menu]\nbase = gm\n\
                    hold icon = h\nhold pos = 5, 6\n";
        let c = load_text(text);
        assert_eq!(c.select.vertical_datum_line, 363);
        assert!(c.select.designs[0].is_none());
        let d = c.select.designs[1].as_ref().unwrap();
        assert_eq!(
            (d.item.as_str(), d.interval, d.text_pos),
            ("it", 10, (220, 6))
        );
        assert_eq!(d.select_color, 0xffff0000);
        assert_eq!(c.game.hold.unwrap().pos, (5, 6));
        assert!(c.game.autoex.is_none());
    }

    #[test]
    fn decodes_shift_jis() {
        // "ＭＳ" in Shift-JIS.
        assert_eq!(decode(&[0x82, 0x6c, 0x82, 0x72]), "ＭＳ");
    }
}
