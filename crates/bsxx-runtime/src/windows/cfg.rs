//! The window settings of `bsxx.cfg`, as typed structs filled from the
//! reader in `bsxx_format::cfg`. Only the keys the window drawing needs.

use crate::screens::config::{FX_EX_COUNTER, FX_X_COUNTDOWN};
use bsxx_format::cfg::{Config, Section};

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
    /// The lamp that shows the cut-in switch.
    pub cut_in: Option<IconCfg>,
    /// Counters over the window: the `x point counter`, then `ex counter1`
    /// and on.
    pub counters: Vec<CounterCfg>,
    /// The slots for messages shown together (`mm` keys).
    pub multi: MultiCfg,
}

/// A counter of the message window: a strip whose frame is the value of a
/// variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterCfg {
    pub variable: String,
    pub strip: StripAt,
    /// The bit of `Options::effects` that shows it.
    pub effect: u32,
}

/// Where the messages of a `sync` group go.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MultiCfg {
    /// Number of slots, 0 for none.
    pub slots: usize,
    /// Pixels between the text of one slot and the next slot.
    pub interval: i32,
    pub name: RectCfg,
    pub name_color: u32,
    /// 0 left, 1 centre, 2 right.
    pub name_align: i32,
    pub text: RectCfg,
}

/// When a window goes away by itself (`auto hide`, `show area`). It only
/// does while the window's hold switch is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutoHideCfg {
    /// Milliseconds the window stays at least once it came back.
    pub after_ms: u32,
    /// The pointer in here brings the window back and keeps it.
    pub area: RectCfg,
}

impl AutoHideCfg {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let a = &self.area;
        x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h
    }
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

/// One line of `[system button]`: `key = picture, frames, x, y, window`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SystemButtonCfg {
    /// The key (`save`, `quick load`, `view up` ...).
    pub key: String,
    pub name: String,
    pub frames: i32,
    /// The place inside the window named by `window`.
    pub pos: (i32, i32),
    pub window: String,
}

/// A picture strip with a place: `name, frames, x, y`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StripAt {
    pub name: String,
    pub frames: i32,
    pub pos: (i32, i32),
}

/// What `[information window]` shows besides its base picture: the day
/// count and the time of day.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InfoCfg {
    /// Variable names (`#day`, `#time`).
    pub date_var: Option<String>,
    pub time_var: Option<String>,
    pub day_no: Option<StripAt>,
    pub day_unit: Option<StripAt>,
    pub day_sp: Option<StripAt>,
    /// The week picture: one frame per week of the day count.
    pub week_no: Option<StripAt>,
    /// The weekday picture; with it the digits count weeks, not days.
    pub week_day: Option<StripAt>,
    /// Every day that is a multiple of this shows `day sp` alone (0 is
    /// off).
    pub day_sp_border: i32,
    pub day_adjustment: i32,
    /// Step from a digit to the next one on the left (0 draws no digits).
    pub day_no_offset: i32,
    /// The digits never show more than this (0 is no limit).
    pub day_no_max: i32,
    /// The time values that show a picture (`time zone range`).
    pub time_range: (i32, i32),
    pub time_zone: Option<StripAt>,
}

/// `[game menu]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GameMenuCfg {
    pub base: String,
    pub base_pos: Option<(i32, i32)>,
    pub autoex: Option<IconCfg>,
    pub cut_in: Option<IconCfg>,
    pub hold: Option<IconCfg>,
    /// `sync button pos`: the system buttons follow the window.
    pub sync_button_pos: bool,
    pub auto_hide: AutoHideCfg,
}

/// `[information window]` and `[extra window]`: a picture and a hold icon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlainWindowCfg {
    pub base: String,
    pub base_pos: Option<(i32, i32)>,
    pub hold: Option<IconCfg>,
    pub sync_button_pos: bool,
    pub auto_hide: AutoHideCfg,
}

/// The pictures of one row of the extra window's gauge: `info%d` and
/// `info%d bar`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GaugeRowCfg {
    pub icon: Option<StripAt>,
    pub bar: Option<StripAt>,
}

/// The gauge keys of `[extra window]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GaugeCfg {
    /// `desire`: the variables, one row each. Empty without the key.
    pub vars: Vec<String>,
    /// `sound`: a sound effect played when the animation starts.
    pub sound: String,
    /// `max value`: the value that fills a bar.
    pub max: i32,
    /// `play time`: the animation length in milliseconds.
    pub play_ms: i32,
    /// `number font`: ten frames of digits.
    pub number: Option<StripAt>,
    /// `unit`: two frames, the percent sign and `MAX`.
    pub unit: Option<StripAt>,
    pub rows: Vec<GaugeRowCfg>,
}

/// Everything the window drawing reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowsCfg {
    pub font: FontCfg,
    pub message: MessageWindowCfg,
    pub select: SelectWindowCfg,
    pub game: GameMenuCfg,
    pub info: PlainWindowCfg,
    pub info_extra: InfoCfg,
    pub extra: PlainWindowCfg,
    pub gauge: GaugeCfg,
    pub buttons: Vec<SystemButtonCfg>,
    /// `[follow window view]`: for each window (message, game, information,
    /// extra) a bit set of the windows that are shown and hidden with it
    /// (bit n is window n).
    pub follow: [u8; 4],
}

impl WindowsCfg {
    /// The automatic hiding of a window. The message window reads no such
    /// keys.
    pub fn auto_hide(&self, window: usize) -> AutoHideCfg {
        match window {
            1 => self.game.auto_hide,
            2 => self.info.auto_hide,
            3 => self.extra.auto_hide,
            _ => AutoHideCfg::default(),
        }
    }
}

const WINDOW_KEYS: [&str; 4] = ["mesg", "game", "info", "extr"];

fn load_follow(sec: &Section) -> [u8; 4] {
    let mut out = [0u8; 4];
    for (i, key) in WINDOW_KEYS.iter().enumerate() {
        for name in sec.list(key) {
            if let Some(j) = WINDOW_KEYS.iter().position(|k| *k == name) {
                out[i] |= 1 << j;
            }
        }
    }
    out
}

fn int(sec: &Section, key: &str) -> Option<i32> {
    sec.int(key).map(|v| v as i32)
}

/// Comma list of integer expressions; an item that is not one is 0.
fn ints(sec: &Section, key: &str) -> Vec<i32> {
    sec.int_list(key)
        .into_iter()
        .map(|v| v.unwrap_or(0) as i32)
        .collect()
}

fn pair(sec: &Section, key: &str) -> Option<(i32, i32)> {
    let v = ints(sec, key);
    (v.len() >= 2).then(|| (v[0], v[1]))
}

fn rect(sec: &Section, key: &str) -> RectCfg {
    let v = ints(sec, key);
    let at = |i: usize| v.get(i).copied().unwrap_or(0);
    RectCfg {
        x: at(0),
        y: at(1),
        w: at(2),
        h: at(3),
    }
}

fn color(sec: &Section, key: &str) -> u32 {
    sec.int(key).map(|v| v as u32).unwrap_or(0)
}

fn text(sec: &Section, key: &str) -> Option<String> {
    sec.get(key).filter(|v| !v.is_empty()).map(str::to_string)
}

fn icon(sec: &Section, icon: &str, pos: &str) -> Option<IconCfg> {
    Some(IconCfg {
        name: text(sec, icon)?,
        pos: pair(sec, pos).unwrap_or((0, 0)),
    })
}

fn load_font(sec: &Section) -> FontCfg {
    FontCfg {
        size: int(sec, "size").unwrap_or(0),
        weight: int(sec, "weight").unwrap_or(0),
        width: int(sec, "width").unwrap_or(0),
        height: int(sec, "height").unwrap_or(0),
        line_length: int(sec, "line length").unwrap_or(0),
        edge: int(sec, "edge").unwrap_or(0) != 0,
        shadow: int(sec, "shadow").unwrap_or(0),
        fontface: text(sec, "fontface").unwrap_or_default(),
        eudcfontface: text(sec, "eudcfontface").unwrap_or_default(),
        // Read: the engine copies the characters as they are (a `$` and the
        // next character become one private-use code), so a backslash and an
        // `n` at the end of the line are two characters of the set (the
        // backslash is what matters: a line break written in a script may
        // follow a full line).
        prohibited: text(sec, "prohibited").unwrap_or_default(),
    }
}

fn load_message(sec: &Section) -> MessageWindowCfg {
    // Four numbers: frame width, frame height, frames per row, frames.
    // One number: that many frames stacked, as wide as the picture.
    let unagashi_info = sec
        .get("unagashi info")
        .map(|_| ints(sec, "unagashi info"))
        .and_then(|v| {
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
        base_window: text(sec, "base window").unwrap_or_default(),
        base_pos: pair(sec, "base pos"),
        speed: int(sec, "speed").unwrap_or(0),
        name: rect(sec, "name"),
        name_color: color(sec, "name color"),
        text: rect(sec, "text"),
        face_pos: pair(sec, "face pos").unwrap_or((0, 0)),
        unagashi_icon: text(sec, "unagashi icon"),
        unagashi_pos: pair(sec, "unagashi pos").unwrap_or((0, 0)),
        unagashi_info,
        unagashi_speed: int(sec, "unagashi speed").unwrap_or(0),
        cut_in: icon(sec, "cut-in icon", "cut-in pos"),
        counters: load_counters(sec),
        multi: load_multi(sec),
    }
}

fn load_counters(sec: &Section) -> Vec<CounterCfg> {
    let mut out = Vec::new();
    let mut add = |variable: String, key: &str, effect: u32| {
        if let Some(strip) = strip_at(sec, key).filter(|_| !variable.is_empty()) {
            out.push(CounterCfg {
                variable,
                strip,
                effect,
            });
        }
    };
    add(
        text(sec, "x point variable").unwrap_or_default(),
        "x point counter",
        FX_X_COUNTDOWN,
    );
    for (i, v) in sec.list("ex counter").into_iter().take(3).enumerate() {
        add(
            v.to_string(),
            &format!("ex counter{}", i + 1),
            FX_EX_COUNTER << i,
        );
    }
    out
}

fn load_multi(sec: &Section) -> MultiCfg {
    let align = int(sec, "mm name align").unwrap_or(0);
    MultiCfg {
        slots: int(sec, "multi messages").unwrap_or(0).clamp(0, 255) as usize,
        interval: int(sec, "mm interval").unwrap_or(0),
        name: rect(sec, "mm name"),
        name_color: color(sec, "mm name color"),
        name_align: if (0..=2).contains(&align) { align } else { 0 },
        text: rect(sec, "mm text"),
    }
}

fn load_auto_hide(sec: &Section) -> AutoHideCfg {
    AutoHideCfg {
        after_ms: int(sec, "auto hide").unwrap_or(0).max(0) as u32,
        area: rect(sec, "show area"),
    }
}

fn load_select(sec: &Section) -> SelectWindowCfg {
    let mut designs = Vec::new();
    for n in 0..10 {
        let k = |name: &str| format!("design{n} {name}");
        let design = text(sec, &k("item")).map(|item| SelectDesignCfg {
            item,
            interval: int(sec, &k("interval")).unwrap_or(0),
            interval_width: int(sec, &k("interval width")).unwrap_or(0),
            text_pos: pair(sec, &k("text pos")).unwrap_or((0, 0)),
            alignment: int(sec, &k("alignment")).unwrap_or(0),
            default_color: color(sec, &k("default color")),
            already_color: color(sec, &k("already color")),
            select_color: color(sec, &k("select color")),
            header_footer: int(sec, &k("header/footer")).unwrap_or(0) != 0,
            icon_name: text(sec, &k("icon name")),
        });
        designs.push(design);
    }
    SelectWindowCfg {
        vertical_datum_line: int(sec, "vertical datum line").unwrap_or(0),
        auto_type: int(sec, "option2 auto type").unwrap_or(0),
        designs,
    }
}

fn load_plain(sec: &Section) -> PlainWindowCfg {
    PlainWindowCfg {
        base: text(sec, "base").unwrap_or_default(),
        base_pos: pair(sec, "base pos"),
        hold: icon(sec, "hold icon", "hold pos"),
        sync_button_pos: int(sec, "sync button pos").unwrap_or(0) != 0,
        auto_hide: load_auto_hide(sec),
    }
}

fn strip_at(sec: &Section, key: &str) -> Option<StripAt> {
    let f = sec.list(key);
    let name = f.first().filter(|n| !n.is_empty())?.to_string();
    let n = ints_from(sec, key, 1);
    Some(StripAt {
        name,
        frames: n.first().copied().unwrap_or(1).max(1),
        pos: (
            n.get(1).copied().unwrap_or(0),
            n.get(2).copied().unwrap_or(0),
        ),
    })
}

/// The integer items of a list from item `from` on.
fn ints_from(sec: &Section, key: &str, from: usize) -> Vec<i32> {
    sec.int_list(key)
        .into_iter()
        .skip(from)
        .map(|v| v.unwrap_or(0) as i32)
        .collect()
}

fn load_info(sec: &Section) -> InfoCfg {
    let range = ints(sec, "time zone range");
    InfoCfg {
        date_var: text(sec, "day").or_else(|| text(sec, "date")),
        time_var: text(sec, "time"),
        day_no: strip_at(sec, "day no"),
        day_unit: strip_at(sec, "day unit"),
        day_sp: strip_at(sec, "day sp"),
        week_no: strip_at(sec, "week no"),
        week_day: strip_at(sec, "week day"),
        day_sp_border: int(sec, "day sp border").unwrap_or(0),
        day_adjustment: int(sec, "day adjustment").unwrap_or(0),
        day_no_offset: int(sec, "day no offset").unwrap_or(0),
        day_no_max: int(sec, "day no max").unwrap_or(0),
        time_range: (
            range.first().copied().unwrap_or(0),
            range.get(1).copied().unwrap_or(0),
        ),
        time_zone: strip_at(sec, "time zone"),
    }
}

fn load_gauge(sec: &Section) -> GaugeCfg {
    let vars: Vec<String> = sec.list("desire").into_iter().map(str::to_string).collect();
    let rows = (1..=vars.len())
        .map(|n| GaugeRowCfg {
            icon: strip_at(sec, &format!("info{n}")),
            bar: strip_at(sec, &format!("info{n} bar")),
        })
        .collect();
    GaugeCfg {
        vars,
        sound: text(sec, "sound").unwrap_or_default(),
        max: int(sec, "max value").unwrap_or(0),
        play_ms: int(sec, "play time").unwrap_or(0),
        number: strip_at(sec, "number font"),
        unit: strip_at(sec, "unit"),
        rows,
    }
}

/// The lines of `[system button]`. Read: a line is divided at commas, spaces
/// and tabs alike and makes a button only when that gives five items, the
/// last of four letters or more; the first four name the window.
fn load_buttons(sec: &Section) -> Vec<SystemButtonCfg> {
    let num = |v: &str| bsxx_format::cfg::int_value(v).unwrap_or(0) as i32;
    sec.entries()
        .iter()
        .filter_map(|(key, _)| {
            let [name, frames, x, y, window] = sec.words(key)[..] else {
                return None;
            };
            Some(SystemButtonCfg {
                key: key.trim().to_ascii_lowercase(),
                name: name.to_string(),
                frames: num(frames),
                pos: (num(x), num(y)),
                window: window.get(..4)?.to_ascii_lowercase(),
            })
        })
        .collect()
}

/// Reads the window settings from the file's bytes.
pub fn load(bytes: &[u8]) -> WindowsCfg {
    // The reader does not fail on content; no file gives the empty settings.
    Config::parse(bytes)
        .map(|c| from_config(&c))
        .unwrap_or_default()
}

/// Fills the window settings from a parsed file; a missing section or key
/// gives the empty value.
pub fn from_config(cfg: &Config) -> WindowsCfg {
    let none = Section::default();
    let sec = |n: &str| cfg.section(n).unwrap_or(&none);
    let game = sec("game menu");
    let gauge = load_gauge(sec("extra window"));
    let mut extra = load_plain(sec("extra window"));
    if !gauge.vars.is_empty() && extra.base_pos.is_none() {
        // Read: a missing point key reads as 0, 0 and the window takes it.
        extra.base_pos = Some((0, 0));
    }
    WindowsCfg {
        font: load_font(sec("default font")),
        message: load_message(sec("message window")),
        select: load_select(sec("select window")),
        game: GameMenuCfg {
            base: text(game, "base").unwrap_or_default(),
            base_pos: pair(game, "base pos"),
            autoex: icon(game, "autoex icon", "autoex pos"),
            cut_in: icon(game, "cut-in icon", "cut-in pos"),
            hold: icon(game, "hold icon", "hold pos"),
            sync_button_pos: int(game, "sync button pos").unwrap_or(0) != 0,
            auto_hide: load_auto_hide(game),
        },
        info: load_plain(sec("information window")),
        info_extra: load_info(sec("information window")),
        extra,
        gauge,
        buttons: load_buttons(sec("system button")),
        follow: load_follow(sec("follow window view")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_buttons_divide_at_commas_and_blanks() {
        let c = load(
            b"[system button]\nsave = s, 4, 410, 125, game\nquick load\t= q,  4, 308, 125 game\n\
              load = l, 4, 512, 125\nlog = g, 4, 1, 2, game, 3\ndress = d, 4, 1, 2, me\n",
        );
        let got: Vec<_> = c
            .buttons
            .iter()
            .map(|b| {
                (
                    b.key.as_str(),
                    b.name.as_str(),
                    b.frames,
                    b.pos,
                    b.window.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("save", "s", 4, (410, 125), "game"),
                ("quick load", "q", 4, (308, 125), "game"),
            ]
        );
    }

    #[test]
    fn reads_follow_window_view() {
        let c = load(b"[follow window view]\nmesg = game\nextr = mesg, info\n");
        assert_eq!(c.follow, [0b0010, 0, 0, 0b0101]);
    }

    #[test]
    fn reads_sections_comments_and_tabs() {
        let text = "[default font]\n\nsize\t\t= 17\t; point\nwidth = 26\nedge = 2\n\
                    prohibited = ab\\n\n[message window]\nbase window\t= msg ;x\n\
                    base pos = 0, 619\nname = 1, 2, 3, 4\nname color = 0xffff8822\n\
                    unagashi info = 38, 38, 1, 8\n; comment line\n";
        let c = load(text.as_bytes());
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
        let c = load(text.as_bytes());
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
}
