//! The status screen (`[status screen] layout = ...`).
//!
//! The layout is a brace file of the game (`define.bsa`): a `base` picture,
//! `mode button` entries (a strip with a result number) and `layout`, a
//! table of pages. A page is a base picture and a list of slots; a slot is a
//! picture at a place that shows while its `condition` holds. The only page
//! kind that is done here is `inventory` (the one the layout of the game
//! has); the other names the engine knows (`achievement`, `chart`, `report`,
//! `karte`) are skipped and reported.
//!
//! Order of drawing (Read): the scene, the layout base, the mode buttons,
//! then the page: its base and the slots whose condition holds. A mode
//! button with result 125 closes the screen, as do the right button and Tab;
//! a result of 1 to the number of pages shows that page (Read); 112 to 114
//! open the save, load and config screens in place of this one (Read).
//! Without the layout file the engine opens nothing (Read), so `open`
//! returns `None`.
//!
//! Conditions are small expressions over `#` and `@` variables. The engine
//! has a general expression reader for them; the layout of the game uses
//! only `==` and `!=` against a number. The engine's evaluator knows
//! `== != < > <= >= && || + - * / % & |` (Read; a division or modulo by zero
//! ends the whole evaluation with 0, here the part reads 0) and a variable
//! the script does not have reads as 0 (Read). The tokenizer builds the
//! postfix list with six levels, from the loosest: `||`; `&&`; the six
//! comparisons; `&` and `|`; `+` and `-`; `*`, `/` and `%`. Operators of one
//! level group from the left (Read). So `&` and `|` bind tighter than a
//! comparison, unlike C. There is no `!`: a condition that has one does not
//! parse and its slot is never shown. A `+` before an operand does nothing;
//! a `-` negates the integer literal that follows and is lost before a
//! variable (Read).

use super::button::{self, HitMask, Strip, SysSound};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};
use bsxx_format::layout::{self, Value};
use bsxx_format::script::{GLOBAL_TABLE, VARIABLE_TABLE};
use bsxx_vm::Vm;

/// Result number of the back button, and of the right button and Tab.
const RESULT_CLOSE: i64 = 125;
/// Results that open another screen in place of this one.
const RESULT_SAVE: i64 = 0x70;
const RESULT_LOAD: i64 = 0x71;
const RESULT_CONFIG: i64 = 0x72;

// ---- conditions ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Var {
    /// `#name`: index into `Vm::variables`.
    Hash(usize),
    /// `@name`: index into `Vm::globals`.
    Global(usize),
    /// The script has no such variable.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Expr {
    Num(i64),
    Var(Var),
    Bin(Op, Box<Expr>, Box<Expr>),
}

/// A condition of a slot, with its variables looked up once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cond(Expr);

fn find_var(vm: &Vm, name: &str) -> Var {
    let (table, bare) = match (name.strip_prefix('#'), name.strip_prefix('@')) {
        (Some(n), _) => (VARIABLE_TABLE, n),
        (_, Some(n)) => (GLOBAL_TABLE, n),
        _ => return Var::Unknown,
    };
    let sc = vm.script();
    let found = (0..sc.string_count(table)).find(|&i| {
        sc.string(table, i)
            .is_ok_and(|s| s.trim_start_matches(['#', '@']) == bare)
    });
    match (found, table == GLOBAL_TABLE) {
        (Some(i), true) => Var::Global(i),
        (Some(i), false) => Var::Hash(i),
        (None, _) => Var::Unknown,
    }
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
    vm: &'a Vm,
    /// A `-` was read and no operand has taken it yet.
    neg: bool,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.s.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, tok: &str) -> bool {
        self.skip();
        if self.s[self.at..].starts_with(tok.as_bytes()) {
            self.at += tok.len();
            true
        } else {
            false
        }
    }

    /// An operator that must not be the start of a longer one.
    fn eat_op(&mut self, tok: &str, not_followed: &[u8]) -> bool {
        self.skip();
        let rest = &self.s[self.at..];
        if rest.starts_with(tok.as_bytes())
            && !rest
                .get(tok.len())
                .is_some_and(|c| not_followed.contains(c))
        {
            self.at += tok.len();
            true
        } else {
            false
        }
    }

    fn bin(&mut self, level: usize) -> Option<Expr> {
        let ops: &[&[(&str, Op)]] = &[
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[
                ("==", Op::Eq),
                ("!=", Op::Ne),
                ("<=", Op::Le),
                (">=", Op::Ge),
                ("<", Op::Lt),
                (">", Op::Gt),
            ],
            &[("|", Op::BitOr), ("&", Op::BitAnd)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
        ];
        let Some(here) = ops.get(level) else {
            return self.unary();
        };
        let mut left = self.bin(level + 1)?;
        'more: loop {
            for &(tok, op) in *here {
                // A single `|` or `&` must not be half of `||` or `&&`.
                let hit = match tok {
                    "|" => self.eat_op("|", b"|"),
                    "&" => self.eat_op("&", b"&"),
                    _ => self.eat(tok),
                };
                if hit {
                    let right = self.bin(level + 1)?;
                    left = Expr::Bin(op, Box::new(left), Box::new(right));
                    continue 'more;
                }
            }
            return Some(left);
        }
    }

    fn unary(&mut self) -> Option<Expr> {
        // A sign before an operand: `+` does nothing, `-` negates the next
        // integer literal and is lost before anything else (Read).
        loop {
            if self.eat("-") {
                self.neg = true;
            } else if !self.eat("+") {
                break;
            }
        }
        if self.eat("(") {
            let e = self.bin(0)?;
            return self.eat(")").then_some(e);
        }
        self.skip();
        let start = self.at;
        match *self.s.get(self.at)? {
            b'0'..=b'9' => {
                while self.s.get(self.at).is_some_and(u8::is_ascii_alphanumeric) {
                    self.at += 1;
                }
                let t = std::str::from_utf8(&self.s[start..self.at]).ok()?;
                let n = match t.strip_prefix("0x") {
                    Some(h) => i64::from_str_radix(h, 16).ok()?,
                    None => t.parse().ok()?,
                };
                Some(Expr::Num(if std::mem::take(&mut self.neg) {
                    -n
                } else {
                    n
                }))
            }
            b'#' | b'@' => {
                self.at += 1;
                while self.s.get(self.at).is_some_and(|c| {
                    c.is_ascii_alphanumeric() || *c == b'_' || *c == b'.' || *c >= 0x80
                }) {
                    self.at += 1;
                }
                let name = std::str::from_utf8(&self.s[start..self.at]).ok()?;
                self.neg = false;
                Some(Expr::Var(find_var(self.vm, name)))
            }
            _ => None,
        }
    }
}

impl Cond {
    /// Reads a condition; `None` when the text is not an expression.
    pub fn parse(vm: &Vm, text: &str) -> Option<Cond> {
        let mut p = Parser {
            s: text.as_bytes(),
            at: 0,
            vm,
            neg: false,
        };
        let e = p.bin(0)?;
        p.skip();
        (p.at == p.s.len()).then_some(Cond(e))
    }

    fn value(e: &Expr, vm: &Vm) -> i64 {
        match e {
            Expr::Num(n) => *n,
            Expr::Var(Var::Hash(i)) => vm.variables.get(*i).copied().unwrap_or(0).into(),
            Expr::Var(Var::Global(i)) => vm.globals.get(*i).copied().unwrap_or(0).into(),
            Expr::Var(Var::Unknown) => 0,
            Expr::Bin(op, a, b) => {
                let (x, y) = (Self::value(a, vm), Self::value(b, vm));
                match op {
                    Op::Or => i64::from(x != 0 || y != 0),
                    Op::And => i64::from(x != 0 && y != 0),
                    Op::Eq => i64::from(x == y),
                    Op::Ne => i64::from(x != y),
                    Op::Lt => i64::from(x < y),
                    Op::Le => i64::from(x <= y),
                    Op::Gt => i64::from(x > y),
                    Op::Ge => i64::from(x >= y),
                    Op::Add => x.wrapping_add(y),
                    Op::Sub => x.wrapping_sub(y),
                    Op::Mul => x.wrapping_mul(y),
                    Op::Div => x.checked_div(y).unwrap_or(0),
                    Op::Rem => x.checked_rem(y).unwrap_or(0),
                    Op::BitAnd => x & y,
                    Op::BitOr => x | y,
                }
            }
        }
    }

    /// Whether the condition holds now.
    pub fn holds(&self, vm: &Vm) -> bool {
        Self::value(&self.0, vm) != 0
    }
}

// ---- the screen ----

struct Slot {
    pic: Picture,
    x: i32,
    y: i32,
    /// `None`: no condition; the slot is never shown (Read: the evaluator
    /// gives 0 for an empty condition).
    cond: Option<Cond>,
}

struct Page {
    base: Option<Picture>,
    slots: Vec<Slot>,
}

struct ModeButton {
    strip: Strip,
    mask: Option<HitMask>,
    x: i32,
    y: i32,
    result: i64,
}

impl ModeButton {
    fn hit(&self, x: i32, y: i32) -> bool {
        let (lx, ly) = (x - self.x, y - self.y);
        if lx < 0 || ly < 0 || lx >= self.strip.width as i32 || ly >= self.strip.height as i32 {
            return false;
        }
        self.mask.as_ref().is_none_or(|m| m.hit(lx, ly))
    }
}

pub struct StatusScreen {
    base: Option<Picture>,
    buttons: Vec<ModeButton>,
    pages: Vec<Page>,
    cur: usize,
    hover: Option<usize>,
    press: Option<usize>,
}

fn pos(v: &Value) -> (i32, i32) {
    v.get("pos")
        .and_then(Value::as_point)
        .map_or((0, 0), |(x, y)| (x as i32, y as i32))
}

impl StatusScreen {
    /// Opens the screen from the layout named by `[status screen] layout`.
    /// `None` when the game does not name one or the file is not there
    /// (what the engine does then is to show nothing).
    pub fn open(ctx: &mut ScreenCtx) -> Option<StatusScreen> {
        let name = ctx.cfg?.get("status screen", "layout")?.trim().to_string();
        let bytes = ctx.assets.script(&name)?;
        let root = match layout::parse(&bytes) {
            Ok(r) => r,
            Err(e) => {
                ctx.report(format!("status layout: {e}"));
                return None;
            }
        };
        let (w, h) = ctx.size;
        let base = root
            .get("base")
            .and_then(Value::as_str)
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let mut buttons = Vec::new();
        for b in root
            .get("mode button")
            .and_then(Value::as_list)
            .unwrap_or_default()
        {
            let Some(n) = b.get("name").and_then(Value::as_str) else {
                continue;
            };
            let frames = b
                .get("max_state")
                .and_then(Value::as_i64)
                .unwrap_or(2)
                .max(1) as usize;
            let Some(strip) =
                load_picture(ctx.assets, n, w, h).and_then(|p| Strip::split(&p, frames))
            else {
                continue;
            };
            let mask = load_picture(ctx.assets, &format!("{n}_hit"), w, h)
                .and_then(|p| HitMask::from_picture(&p, 0));
            let (x, y) = pos(b);
            buttons.push(ModeButton {
                strip,
                mask,
                x,
                y,
                result: b.get("no").and_then(Value::as_i64).unwrap_or(0),
            });
        }
        let mut pages = Vec::new();
        for (kind, p) in root
            .get("layout")
            .and_then(Value::as_map)
            .unwrap_or_default()
        {
            if kind != "inventory" {
                ctx.report(format!("status screen: page kind {kind} is not done"));
                continue;
            }
            let base = p
                .get("base")
                .and_then(Value::as_str)
                .and_then(|n| load_picture(ctx.assets, n, w, h));
            let mut slots = Vec::new();
            for s in p.get("slot").and_then(Value::as_list).unwrap_or_default() {
                let Some(n) = s.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let cond = match s.get("condition").and_then(Value::as_str) {
                    None => None,
                    Some(t) => match Cond::parse(ctx.vm, t) {
                        Some(c) => Some(c),
                        None => {
                            ctx.report(format!("status screen: condition {t:?} is not read"));
                            continue;
                        }
                    },
                };
                // A slot whose picture is missing is left out.
                let Some(pic) = load_picture(ctx.assets, n, w, h) else {
                    continue;
                };
                let (x, y) = pos(s);
                slots.push(Slot { pic, x, y, cond });
            }
            pages.push(Page { base, slots });
        }
        if pages.is_empty() && base.is_none() {
            return None;
        }
        Some(StatusScreen {
            base,
            buttons,
            pages,
            cur: 0,
            hover: None,
            press: None,
        })
    }

    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        self.buttons.iter().rposition(|b| b.hit(x, y))
    }

    fn point(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> Option<usize> {
        let at = self.button_at(x, y);
        if at.is_some() && at != self.hover {
            button::play(ctx, SysSound::Check);
        }
        self.hover = at;
        at
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, i: usize) {
        let result = self.buttons[i].result;
        let page = result
            .checked_sub(1)
            .and_then(|p| usize::try_from(p).ok())
            .filter(|&p| p < self.pages.len());
        if let Some(p) = page {
            self.cur = p;
            button::play(ctx, SysSound::Done);
            return;
        }
        let other = match result {
            RESULT_CLOSE => {
                button::play(ctx, SysSound::Done);
                ctx.close(ScreenResult::Resume);
                return;
            }
            RESULT_SAVE => "open save",
            RESULT_LOAD => "open load",
            RESULT_CONFIG => "open config",
            _ => return,
        };
        if let Some(s) = super::open_for(other, ctx) {
            ctx.close(ScreenResult::Open(s));
        }
    }
}

impl Screen for StatusScreen {
    fn name(&self) -> &str {
        "status"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                self.point(ctx, x, y);
            }
            Input::Down(x, y) => {
                self.press = self.point(ctx, x, y);
                if let Some(p) = self.press.take() {
                    self.fire(ctx, p);
                }
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => ctx.close(ScreenResult::Resume),
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        if let Some(b) = &self.base {
            blit(canvas, b, 0, 0, 255);
        }
        for (i, b) in self.buttons.iter().enumerate() {
            let f = usize::from(self.hover == Some(i));
            b.strip.draw(canvas, b.x, b.y, f, 255);
        }
        if let Some(page) = self.pages.get(self.cur) {
            if let Some(b) = &page.base {
                blit(canvas, b, 0, 0, 255);
            }
            for s in &page.slots {
                if s.cond.as_ref().is_some_and(|c| c.holds(ctx.vm)) {
                    blit(canvas, &s.pic, s.x, s.y, 255);
                }
            }
        }
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        self.buttons
            .iter()
            .map(|b| {
                (
                    b.x + b.strip.width as i32 / 2,
                    b.y + b.strip.height as i32 / 2,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};

    const CFG: &str = "[status screen]\nlayout = lay\n";
    const LAYOUT: &str = "{ base: \"bg\"\n\
        \"mode button\": [ { name:\"back\", max_state:2, pos:[10, 0], no:125 } ]\n\
        layout: { inventory: { base: \"page\"\n\
          slot: [\n\
            { name:\"a\", pos:[0, 20 + 10 * 1], condition:\"@v == 1\" }\n\
            { name:\"b\", pos:[30, 20], condition:\"@v != 0\" }\n\
            { name:\"c\", pos:[60, 20] }\n\
          ] } } }";

    fn rig() -> Rig {
        let mut r = Rig::new(vm_after(&[msg("x")], &["@v"]), CFG, (100, 60));
        r.assets
            .scripts
            .insert("lay".into(), LAYOUT.as_bytes().to_vec());
        for (n, c) in [("bg", [1, 1, 1, 255]), ("page", [0, 0, 0, 0])] {
            r.assets.add(n, Picture::solid(100, 60, c));
        }
        r.assets.add("back", strip_pic(20, 10, 2));
        for (n, c) in [("a", 100), ("b", 150), ("c", 200)] {
            r.assets.add(n, Picture::solid(10, 10, [c, 0, 0, 255]));
        }
        r
    }

    fn render(r: &mut Rig, s: &StatusScreen) -> Canvas {
        let vm = &r.vm;
        let dctx = DrawCtx {
            now_ms: 0,
            size: (100, 60),
            cfg: None,
            ui: None,
            options: &r.options,
            vm,
        };
        let mut c = Canvas::new(100, 60);
        s.draw(&dctx, &mut c);
        c
    }

    /// The red value, as the tens it was made from (opaque blits lose a
    /// little).
    fn red(c: &Canvas, x: usize, y: usize) -> u8 {
        ((c.rgba[(y * 100 + x) * 4] as u32 + 5) / 50 * 50) as u8
    }

    #[test]
    fn conditions_read_and_compare() {
        let r = rig();
        let ok = |t: &str| Cond::parse(&r.vm, t).map(|c| c.holds(&r.vm));
        assert_eq!(ok("@v == 0"), Some(true));
        assert_eq!(ok("@v != 0"), Some(false));
        assert_eq!(ok("1 + 2 * 3 == 7 && 1"), Some(true));
        assert_eq!(ok("1 && !0"), None);
        // `&` binds tighter than a comparison, `==` and `<` share a level.
        assert_eq!(ok("5 & 4 == 4"), Some(true));
        assert_eq!(ok("3 < 2 == 0"), Some(true));
        assert_eq!(ok("1 + 1 & 3 == 2"), Some(true));
        assert_eq!(ok("2 - -1 == 3 && -1 < 0 && +1 == 1"), Some(true));
        assert_eq!(ok("-@v == 0"), Some(true));
        assert_eq!(ok("(1 < 2) || @none"), Some(true));
        assert_eq!(ok("#missing >= 1"), Some(false));
        assert_eq!(
            ok("7 % 4 == 3 && 6 / 4 == 1 && (5 & 4) == 4 && (1 | 2) == 3"),
            Some(true)
        );
        assert_eq!(ok("5 / 0"), Some(false));
        assert_eq!(ok("@v =="), None);
        assert_eq!(ok("@v == 1 x"), None);
    }

    #[test]
    fn slots_show_by_their_conditions() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let s = StatusScreen::open(&mut ctx).unwrap();
        drop(ctx);
        let c = render(&mut r, &s);
        // @v is 0: slot a and b are off, c has no condition and is never
        // shown.
        assert_eq!(red(&c, 5, 25), 0);
        assert_eq!(red(&c, 35, 25), 0);
        assert_eq!(red(&c, 65, 25), 0);
        r.vm.globals[0] = 1;
        let c = render(&mut r, &s);
        assert_eq!(red(&c, 5, 35), 100);
        assert_eq!(red(&c, 35, 25), 150);
    }

    #[test]
    fn back_button_and_right_click_close() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut s = StatusScreen::open(&mut ctx).unwrap();
        s.input(&mut ctx, Input::Move(15, 5));
        s.input(&mut ctx, Input::Down(15, 5));
        s.input(&mut ctx, Input::Up(15, 5));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        s.input(&mut ctx, Input::Down(50, 50));
        s.input(&mut ctx, Input::Up(50, 50));
        assert!(ctx.take_request().is_none());
        s.input(&mut ctx, Input::RightDown(50, 50));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
    }

    #[test]
    fn without_the_layout_nothing_opens() {
        let mut r = rig();
        r.assets.scripts.clear();
        let mut ctx = r.ctx();
        assert!(StatusScreen::open(&mut ctx).is_none());
    }
}
