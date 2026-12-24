//! The functions the engine gives the scripts.

use super::dib::{Dib, DibRef};
use super::{number_to_i32, HostState, LuaCtx, LuaRequest, LOG_LINES};
use crate::picture::load_picture;
use bsxx_format::datadb::{csv_lines, Cell, Key, Table as DataTable};
use bsxx_format::layout::Value as Tree;
use bsxx_format::script::{GLOBAL_TABLE, VARIABLE_TABLE};
use mlua::{LightUserData, Lua, LuaString, MultiValue, Table, UserData, UserDataMethods, Value};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

/// The global functions the dispatcher serves.
pub(super) const NAMES: [&str; 41] = [
    "GetCFGKey",
    "GetCFGString",
    "GetScenarioValue",
    "SetScenarioValue",
    "ScenarioLabelJump",
    "ScenarioLabelCall",
    "ScenarioLabelReturn",
    "GetDB",
    "SetDB",
    "AddDB",
    "GetDBItemName",
    "OpenCSVDB",
    "GetAchievementID",
    "GetAchievementInfo",
    "CheckAchievement",
    "UnlockAchievement",
    "GetMuseumAchievementRate",
    "OutputData",
    "PlaySystemSE",
    "IsHitDecisionKey",
    "PushKey",
    "SetSysButtonShortcut",
    "GetSysButtonShortcut",
    "RecReplay",
    "DIBInit",
    "DIBCopy",
    "DIBFill",
    "DIBReverseColor",
    "DIBGradationRect",
    "DIBGetWidth",
    "DIBGetHeight",
    "DIBIsHit",
    "DIBSetState",
    "DIBSetView",
    "DIBIfHitThenSetState",
    "RGBA",
    "DrawLine",
    "DrawText",
    "DrawAsciiText",
    "UpdateObject",
    "DrawObject",
];

/// The marks that stand for the truth words of the achievement database,
/// which the brace reader does not have.
pub(crate) const TRUE_MARK: &str = "\u{1}true";
pub(crate) const FALSE_MARK: &str = "\u{1}false";

/// Deepest table `OutputData` writes and `OpenCSVDB` nests.
const MAX_DEPTH: usize = 32;

/// An image as the script holds it.
pub(super) struct DibData(pub(super) DibRef);

impl UserData for DibData {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method("__tostring", |_, this, ()| {
            Ok(format!("DIB: {:p}", Rc::as_ptr(&this.0)))
        });
        methods.add_meta_method("__index", |lua, _, key: Value| {
            lua.globals().raw_get::<Table>("DIB")?.raw_get::<Value>(key)
        });
    }
}

/// A font a script made. The face is not used: text is drawn with the
/// fonts the session has.
struct FontData {
    px: i32,
}

impl UserData for FontData {}

/// The bytes `OutputData` writes to and `InputData` reads from.
#[derive(Clone, Default)]
pub(super) struct StreamData(Rc<RefCell<(Vec<u8>, usize)>>);

impl StreamData {
    pub(super) fn new(bytes: &[u8]) -> StreamData {
        StreamData(Rc::new(RefCell::new((bytes.to_vec(), 0))))
    }

    pub(super) fn take(&self) -> Vec<u8> {
        std::mem::take(&mut self.0.borrow_mut().0)
    }

    fn write(&self, text: &[u8]) {
        let out = &mut self.0.borrow_mut().0;
        out.extend((text.len() as u32).to_le_bytes());
        out.extend_from_slice(text);
    }

    /// The next length-prefixed text.
    fn read(&self) -> Option<Vec<u8>> {
        let mut s = self.0.borrow_mut();
        let (bytes, at) = &mut *s;
        let n = u32::from_le_bytes(bytes.get(*at..*at + 4)?.try_into().ok()?) as usize;
        let start = *at + 4;
        let text = bytes.get(start..start.checked_add(n)?)?.to_vec();
        *at = start + n;
        Some(text)
    }
}

impl UserData for StreamData {}

/// The arguments of one call. Absent ones are nil.
struct Args<'l> {
    lua: &'l Lua,
    v: Vec<Value>,
}

impl Args<'_> {
    fn get(&self, i: usize) -> Value {
        self.v.get(i).cloned().unwrap_or(Value::Nil)
    }

    fn number(&self, i: usize) -> Option<f64> {
        self.lua.coerce_number(self.get(i)).ok().flatten()
    }

    /// Read: halves round to even, nil and other types are 0.
    fn int(&self, i: usize) -> i32 {
        self.number(i).map_or(0, number_to_i32)
    }

    fn bytes(&self, i: usize) -> Option<Vec<u8>> {
        match self.get(i) {
            v @ (Value::String(_) | Value::Integer(_) | Value::Number(_)) => {
                let s: Option<LuaString> = self.lua.coerce_string(v).ok().flatten();
                s.map(|s| s.as_bytes().to_vec())
            }
            _ => None,
        }
    }

    fn text(&self, i: usize) -> Option<String> {
        self.bytes(i)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    fn truth(&self, i: usize) -> bool {
        !matches!(self.get(i), Value::Nil | Value::Boolean(false))
    }

    fn dib(&self, i: usize) -> Option<DibRef> {
        match self.get(i) {
            Value::UserData(u) => u.borrow::<DibData>().ok().map(|d| d.0.clone()),
            _ => None,
        }
    }
}

type Ret = mlua::Result<MultiValue>;

fn none() -> Ret {
    Ok(MultiValue::new())
}

fn one(v: Value) -> Ret {
    Ok(MultiValue::from_iter([v]))
}

fn boolean(b: bool) -> Ret {
    one(Value::Boolean(b))
}

fn number(n: f64) -> Ret {
    one(Value::Number(n))
}

fn string(lua: &Lua, s: &str) -> Ret {
    one(Value::String(lua.create_string(s)?))
}

fn new_dib(lua: &Lua, d: Dib) -> Ret {
    one(Value::UserData(
        lua.create_userdata(DibData(Rc::new(RefCell::new(d))))?,
    ))
}

/// The image of a name, as `DIB.Create` and `DIBInit` take it: the name,
/// then the number of states, then the offset. Without an offset the one of
/// the file stays (Read).
fn load_dib(ctx: &mut LuaCtx, a: &Args, first: usize) -> Option<Dib> {
    let name = &a.text(first)?;
    let views = a.int(first + 1);
    let offset = (a.v.len() > first + 2).then(|| (a.int(first + 2), a.int(first + 3)));
    if name == "reserved" {
        return Some(Dib::empty());
    }
    let (w, h) = ctx.size;
    let mut d = match load_picture(ctx.assets, name, w, h) {
        Some(p) => Dib::from_picture(&p, views),
        None => {
            // A hit mask alone still gives an image that can be tested.
            let m = ctx.assets.hit_mask(name)?;
            let p = crate::picture::Picture::solid(m.width, m.height, [0; 4]);
            Dib::from_picture(&p, views)
        }
    };
    if let Some(o) = offset {
        d.offset = o;
    }
    d.name = Some(name.to_string());
    Some(d)
}

/// Loads the hit mask of an image the first time it is asked for.
fn hit(ctx: &mut LuaCtx, d: &DibRef, x: i32, y: i32) -> bool {
    let mut d = d.borrow_mut();
    if d.mask.is_none() {
        let mask = d.name.as_deref().and_then(|n| ctx.assets.hit_mask(n));
        d.mask = Some(mask.map(Rc::new));
    }
    d.is_hit(x, y)
}

/// The script variable of a name with its `#` or `@`.
fn variable<'a>(vm: &'a mut bsxx_vm::Vm, name: &str) -> Option<&'a mut i32> {
    let (table, global) = match name.chars().next()? {
        '#' => (VARIABLE_TABLE, false),
        '@' => (GLOBAL_TABLE, true),
        _ => return None,
    };
    let sc = vm.script();
    let i = (0..sc.string_count(table)).find(|&i| {
        sc.string(table, i)
            .is_ok_and(|s| s.trim_start_matches(['#', '@']) == &name[1..])
    })?;
    if global {
        vm.globals.get_mut(i)
    } else {
        vm.variables.get_mut(i)
    }
}

/// A column or row: a number is a position, a text a name.
fn key(args: &Args, i: usize) -> Option<Key> {
    match args.get(i) {
        Value::String(s) => Some(Key::Name(s.to_string_lossy())),
        _ => args
            .number(i)
            .map(|n| Key::Index(i64::from(number_to_i32(n)))),
    }
}

/// The cell `table`, `x`, `y` of the arguments.
fn cell<'a>(ctx: &'a mut LuaCtx, args: &Args) -> Option<&'a mut f64> {
    let name = args.text(0)?;
    let (x, y) = (key(args, 1)?, key(args, 2)?);
    ctx.db.table_mut(&name)?.cell_mut(&x, &y)
}

fn tree_to_lua(lua: &Lua, v: &Tree, depth: usize) -> mlua::Result<Value> {
    if depth > MAX_DEPTH {
        return Ok(Value::Nil);
    }
    Ok(match v {
        Tree::Int(i) => Value::Number(*i as f64),
        Tree::Float(f) => Value::Number(*f),
        Tree::Str(s) if s == TRUE_MARK => Value::Boolean(true),
        Tree::Str(s) if s == FALSE_MARK => Value::Boolean(false),
        Tree::Str(s) => Value::String(lua.create_string(s)?),
        Tree::List(l) => {
            let t = lua.create_table()?;
            for (i, v) in l.iter().enumerate() {
                t.raw_set(i + 1, tree_to_lua(lua, v, depth + 1)?)?;
            }
            Value::Table(t)
        }
        Tree::Map(m) => {
            let t = lua.create_table()?;
            for (k, v) in m {
                t.raw_set(k.as_str(), tree_to_lua(lua, v, depth + 1)?)?;
            }
            Value::Table(t)
        }
    })
}

/// Sets `key` of a row table of `OpenCSVDB`: a key that starts with a digit
/// is a number (Read).
fn set_key(t: &Table, key: &Cell, v: Value) -> mlua::Result<()> {
    match key {
        Cell::Number(n) => t.raw_set(*n, v),
        Cell::Text(s) if s.starts_with(|c: char| c.is_ascii_digit()) => match s.parse::<f64>() {
            Ok(n) => t.raw_set(n, v),
            Err(_) => t.raw_set(s.as_str(), v),
        },
        Cell::Text(s) => t.raw_set(s.as_str(), v),
        _ => Ok(()),
    }
}

/// A CSV file as an array of row tables keyed by the header cells. A header
/// `name={` opens a nested table and a header `}` closes it (Read).
fn csv_to_lua(lua: &Lua, bytes: &[u8]) -> mlua::Result<Table> {
    let lines = csv_lines(bytes);
    let out = lua.create_table()?;
    let Some((head, body)) = lines.split_first() else {
        return Ok(out);
    };
    for (n, line) in body.iter().enumerate() {
        let mut stack = vec![lua.create_table()?];
        out.raw_set(n + 1, stack[0].clone())?;
        for (x, h) in head.iter().enumerate() {
            let text = match h {
                Cell::Text(s) => s.trim(),
                _ => "",
            };
            if text == "}" {
                if stack.len() > 1 {
                    stack.pop();
                }
                continue;
            }
            let top = stack.last().expect("a table").clone();
            if let Some(name) = text.strip_suffix("={") {
                if stack.len() < MAX_DEPTH {
                    let inner = lua.create_table()?;
                    set_key(
                        &top,
                        &Cell::Text(name.to_string()),
                        Value::Table(inner.clone()),
                    )?;
                    stack.push(inner);
                }
                continue;
            }
            let v = match line.get(x) {
                Some(Cell::Number(v)) => Value::Number(*v),
                Some(Cell::Bool(b)) => Value::Boolean(*b),
                Some(Cell::Text(s)) if !s.is_empty() => Value::String(lua.create_string(s)?),
                _ => continue,
            };
            set_key(&top, h, v)?;
        }
    }
    Ok(out)
}

/// A number as a C++ stream writes it: six significant digits.
fn write_number(out: &mut Vec<u8>, v: f64) {
    let trim = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    let text = if v == 0.0 {
        "0".to_string()
    } else if !v.is_finite() {
        v.to_string()
    } else {
        let sci = format!("{v:.5e}");
        let (mantissa, exp) = sci.split_once('e').expect("exponent");
        let exp: i32 = exp.parse().expect("exponent");
        if !(-4..6).contains(&exp) {
            let sign = if exp < 0 { '-' } else { '+' };
            format!("{}e{sign}{:02}", trim(mantissa), exp.abs())
        } else {
            trim(&format!("{:.*}", (5 - exp) as usize, v))
        }
    };
    out.extend_from_slice(text.as_bytes());
}

/// A value in the text `OutputData` writes: `{[k]=v;...}`, truth values as
/// 1 and 0, strings without escapes (Read).
fn serialize(out: &mut Vec<u8>, v: &Value, depth: usize) -> mlua::Result<()> {
    match v {
        Value::Boolean(b) => out.push(if *b { b'1' } else { b'0' }),
        Value::Integer(i) => write_number(out, *i as f64),
        Value::Number(n) => write_number(out, *n),
        Value::String(s) => {
            out.push(b'"');
            out.extend_from_slice(&s.as_bytes());
            out.push(b'"');
        }
        Value::Table(t) if depth < MAX_DEPTH => {
            out.push(b'{');
            for pair in t.pairs::<Value, Value>() {
                let (k, v) = pair?;
                out.push(b'[');
                serialize(out, &k, depth + 1)?;
                out.extend_from_slice(b"]=");
                serialize(out, &v, depth + 1)?;
                out.push(b';');
            }
            out.push(b'}');
        }
        _ => {}
    }
    Ok(())
}

/// Runs the host function `name`.
pub(super) fn call(
    lua: &Lua,
    ctx: &mut LuaCtx,
    state: &mut HostState,
    name: &str,
    args: MultiValue,
) -> Ret {
    let a = Args {
        lua,
        v: args.into_iter().collect(),
    };
    let screen = (ctx.size.0 as i32, ctx.size.1 as i32);
    match name {
        "clock" => number(ctx.now_ms as f64 / 1000.0),
        "print" => {
            if state.log.len() == LOG_LINES {
                state.log.remove(0);
            }
            state.log.push(a.text(0).unwrap_or_default());
            none()
        }
        "error" => {
            state.report(format!(
                "lua: {}: {}",
                a.text(0).unwrap_or_default(),
                a.text(1).unwrap_or_default()
            ));
            none()
        }
        "LoadExScript" => {
            let Some(n) = a.text(0) else { return none() };
            let Some(code) = ctx.assets.embed(&n) else {
                state.report(format!("lua: no embedded script {n}"));
                return none();
            };
            let code = code.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&code);
            let code = code.split(|&b| b == 0).next().unwrap_or_default();
            match lua.load(code).set_name(format!("@{n}")).into_function() {
                Ok(f) => one(Value::Function(f)),
                Err(e) => {
                    state.report(format!("lua: {n}: {e}"));
                    none()
                }
            }
        }
        "OutputData" => {
            let Value::UserData(u) = a.get(0) else {
                return none();
            };
            if let (Ok(stream), v @ Value::Table(_)) = (u.borrow::<StreamData>(), a.get(1)) {
                let mut text = Vec::new();
                serialize(&mut text, &v, 0)?;
                stream.write(&text);
            }
            none()
        }
        "InputData" => {
            let Value::UserData(u) = a.get(0) else {
                return none();
            };
            let Ok(stream) = u.borrow::<StreamData>() else {
                return none();
            };
            let Some(text) = stream.read().filter(|t| !t.is_empty()) else {
                return none();
            };
            let mut code = b"_BSX_IO_TEMP_=".to_vec();
            code.extend_from_slice(&text);
            match lua.load(&code[..]).set_name("=InputData").into_function() {
                Ok(f) => one(Value::Function(f)),
                Err(e) => {
                    state.report(format!("lua: InputData: {e}"));
                    none()
                }
            }
        }
        "GetCFGKey" => {
            let Some(section) = a.text(0) else {
                return none();
            };
            // The handle is the section's place plus one; null without it.
            let at = ctx.cfg.and_then(|c| {
                let wanted = c.section(&section)?;
                c.sections().position(|s| std::ptr::eq(s, wanted))
            });
            one(Value::LightUserData(LightUserData(
                at.map_or(0, |i| i + 1) as *mut c_void
            )))
        }
        "GetCFGString" => {
            let (Value::LightUserData(h), Some(k)) = (a.get(0), a.text(1)) else {
                return none();
            };
            let section = (h.0 as usize)
                .checked_sub(1)
                .and_then(|i| ctx.cfg?.sections().nth(i));
            match section {
                Some(s) => string(lua, s.get(&k).unwrap_or("")),
                None => none(),
            }
        }
        "GetScenarioValue" | "SetScenarioValue" => {
            let Some(n) = a.text(0) else { return none() };
            match variable(ctx.vm, &n) {
                Some(v) if name == "GetScenarioValue" => number(f64::from(*v)),
                Some(v) => {
                    *v = a.int(1);
                    state.dirty = true;
                    none()
                }
                None => {
                    state.report(format!("lua: {name}: no variable {n:?}"));
                    none()
                }
            }
        }
        "ScenarioLabelJump" | "ScenarioLabelCall" => {
            let Some(label) = a.text(0) else {
                return none();
            };
            let vm = &mut *ctx.vm;
            let back = vm.pc;
            let calls = name == "ScenarioLabelCall";
            if calls && vm.sp + 1 >= vm.stack.len() {
                state.report(format!("lua: {name}: the script stack is full"));
            } else if let Err(e) = vm.jump_to_label(&label) {
                state.report(format!("lua: {name}: {e}"));
            } else if calls {
                vm.stack[vm.sp] = back as i32;
                vm.stack[vm.sp + 1] = vm.label;
                vm.sp += 2;
            }
            none()
        }
        "ScenarioLabelReturn" => {
            let vm = &mut *ctx.vm;
            match vm.sp.checked_sub(2) {
                Some(sp) if vm.stack[sp] >= 0 => {
                    vm.sp = sp;
                    vm.pc = vm.stack[sp] as usize;
                    vm.label = vm.stack[sp + 1];
                }
                _ => state.report("lua: ScenarioLabelReturn without a call"),
            }
            none()
        }
        "GetDB" => {
            if a.text(0).is_none() {
                return Err(mlua::Error::runtime(
                    "GetDB: the table name is not a string",
                ));
            }
            match cell(ctx, &a) {
                Some(v) => number(*v),
                None => none(),
            }
        }
        "SetDB" => {
            let v = match a.get(3) {
                Value::Boolean(b) => Some(f64::from(u8::from(b))),
                Value::Integer(i) => Some(i as f64),
                Value::Number(n) => Some(n),
                // The tables hold numbers only.
                Value::String(_) => {
                    state.report("lua: SetDB with a string is not done");
                    None
                }
                _ => None,
            };
            if let (Some(v), Some(c)) = (v, cell(ctx, &a)) {
                *c = v;
                state.dirty = true;
            }
            none()
        }
        "AddDB" => {
            let is_number = |i| matches!(a.get(i), Value::Integer(_) | Value::Number(_));
            let bound = |i| is_number(i).then(|| a.number(i)).flatten();
            if let (Some(delta), Some(c)) = (bound(3), cell(ctx, &a)) {
                let mut v = *c + delta;
                if let Some(min) = bound(4) {
                    v = v.max(min);
                }
                if let Some(max) = bound(5) {
                    v = v.min(max);
                }
                *c = v;
                state.dirty = true;
            }
            none()
        }
        "GetDBItemName" => {
            let (Some(t), Some(axis)) = (a.text(0), a.text(1)) else {
                return none();
            };
            let names = |t: &DataTable| match axis.as_str() {
                "x" => Some(t.columns.clone()),
                "y" => Some(t.rows.clone()),
                _ => None,
            };
            let item = ctx.db.table(&t).and_then(names).and_then(|n| {
                usize::try_from(a.int(2))
                    .ok()
                    .and_then(|i| n.get(i).cloned())
            });
            match item {
                Some(s) => string(lua, &s),
                None => none(),
            }
        }
        "OpenCSVDB" => {
            let Some(n) = a.text(0) else { return none() };
            let bytes = ctx
                .assets
                .script(&n)
                .or_else(|| ctx.assets.script(&format!("{n}.csv")));
            match bytes {
                Some(b) => one(Value::Table(csv_to_lua(lua, &b)?)),
                None => none(),
            }
        }
        "GetAchievementID" => {
            let entry = usize::try_from(a.int(0))
                .ok()
                .and_then(|i| state.achievements.get(i));
            match entry {
                Some((id, Tree::Map(_))) => string(lua, id),
                _ => one(Value::Nil),
            }
        }
        "GetAchievementInfo" | "CheckAchievement" => {
            let Some(id) = a.text(0) else {
                return one(Value::Nil);
            };
            let Some((_, entry)) = state.achievements.iter().find(|(k, _)| *k == id) else {
                return one(Value::Nil);
            };
            let unlocked = ctx.unlocked.contains(&id)
                || state
                    .requests
                    .contains(&LuaRequest::UnlockAchievement(id.clone()));
            if name == "CheckAchievement" {
                return boolean(unlocked);
            }
            let info = tree_to_lua(lua, entry, 0)?;
            if let Value::Table(t) = &info {
                t.raw_set("unlock", unlocked)?;
            }
            one(info)
        }
        "UnlockAchievement" => {
            if let Some(id) = a.text(0) {
                if state.achievements.iter().any(|(k, _)| *k == id) {
                    state.requests.push(LuaRequest::UnlockAchievement(id));
                }
            }
            none()
        }
        "GetMuseumAchievementRate" => {
            let Some(kind) = a.text(0) else { return none() };
            let rate = match kind.as_str() {
                "cg" => ctx
                    .assets
                    .file("cg.dat")
                    .and_then(|b| bsxx_format::cgdat::CgDat::parse(&b).ok())
                    .map_or(0, |d| d.percent(&ctx.options.cg_seen)),
                "scene" => ctx
                    .assets
                    .file("scene.dat")
                    .and_then(|b| bsxx_format::scenedat::SceneDat::parse(&b).ok())
                    .map_or(0, |d| d.percent(&ctx.options.scene_seen)),
                "strip" => ctx.options.dress.seen_percent(),
                _ => 0,
            };
            number(f64::from(rate))
        }
        "PlaySystemSE" => {
            if let (Some(n), Some(s)) = (a.text(0), ctx.sound.as_mut()) {
                s.sound_play(&n, 0);
            }
            none()
        }
        "IsHitDecisionKey" => boolean(ctx.mouse_down),
        "PushKey" => {
            match a.bytes(0).as_deref().and_then(<[u8]>::first) {
                Some(b'A' | b'a') => state.pushed.push(false),
                Some(b'B' | b'b') => state.pushed.push(true),
                _ => {}
            }
            none()
        }
        "SetSysButtonShortcut" => {
            state.sys_button = a.truth(0);
            none()
        }
        "GetSysButtonShortcut" => boolean(state.sys_button),
        "RecReplay" => {
            if let Some(n) = a.text(0) {
                state.requests.push(LuaRequest::RecReplay(n));
            }
            none()
        }
        "UpdateObject" => {
            state.update_used = true;
            boolean(state.objects_changed)
        }
        "DrawObject" => {
            if let Some(d) = a.dib(0) {
                let mut d = d.borrow_mut();
                d.canvas.rgba.fill(0);
                // The layers go on as a plain copy, clipped to the image.
                let mut scene = Dib::from_canvas(state.scene.clone());
                scene.blend = crate::picture::BLEND_COPY;
                if let Some(p) = scene.piece(None, false, None) {
                    d.paste(0, 0, &p);
                }
            }
            none()
        }
        "DIB.New" => new_dib(lua, Dib::empty()),
        "DIB.Create" => {
            let Some(n) = a.text(0) else {
                return new_dib(lua, Dib::empty());
            };
            match load_dib(ctx, &a, 0) {
                Some(d) => new_dib(lua, d),
                None => {
                    state.report(format!("lua: picture not found: {n:?}"));
                    none()
                }
            }
        }
        "DIB.CreatePlane" => match Dib::plane(a.int(0), a.int(1), a.int(2) as u32) {
            Some(d) => new_dib(lua, d),
            None => none(),
        },
        "DIBInit" => {
            if let Some(d) = a.dib(0) {
                if let Some(new) = load_dib(ctx, &a, 1) {
                    *d.borrow_mut() = new;
                }
            }
            none()
        }
        "DIBText.CreateFont" => {
            let height = a.int(1);
            if a.text(0).is_none() || height == 0 {
                return none();
            }
            let px = crate::windows::text::pixel_size(height.clamp(-256, 256).abs());
            one(Value::UserData(lua.create_userdata(FontData { px })?))
        }
        "DIBCopy" => {
            let (Some(dst), Some(src)) = (a.dib(0), a.dib(3)) else {
                return none();
            };
            let rect = match a.get(4) {
                Value::Table(t) if t.raw_len() == 4 => {
                    let mut r = [0; 4];
                    for (i, v) in r.iter_mut().enumerate() {
                        let n = lua.coerce_number(t.raw_get(i + 1)?)?;
                        *v = n.map_or(0, number_to_i32);
                    }
                    Some(r)
                }
                _ => None,
            };
            let piece = src.borrow().piece(rect, a.truth(5), None);
            let (x, y) = (a.int(1), a.int(2));
            boolean(piece.is_some_and(|p| dst.borrow_mut().paste(x, y, &p)))
        }
        "DIBFill" => {
            if let Some(d) = a.dib(0) {
                let rgb = [a.int(2) as u8, a.int(3) as u8, a.int(4) as u8];
                d.borrow_mut().fill(a.int(1), rgb, screen);
            }
            none()
        }
        "DIBReverseColor" => {
            if let Some(d) = a.dib(0) {
                d.borrow_mut()
                    .reverse([a.int(1), a.int(2), a.int(3), a.int(4)], screen);
            }
            none()
        }
        "DIBGradationRect" => {
            if let Some(d) = a.dib(0) {
                d.borrow_mut().gradient(
                    [a.int(1), a.int(2), a.int(3), a.int(4)],
                    (a.int(5), a.int(6)),
                    (a.int(7), a.int(8)),
                    a.int(9) as u32,
                    a.int(10) as u32,
                );
            }
            none()
        }
        "DIBGetWidth" => match a.dib(0) {
            Some(d) => number(f64::from(d.borrow().width())),
            None => none(),
        },
        "DIBGetHeight" => match a.dib(0) {
            Some(d) => number(f64::from(d.borrow().height())),
            None => none(),
        },
        "DIBIsHit" => match a.dib(0) {
            Some(d) => boolean(hit(ctx, &d, a.int(1), a.int(2))),
            None => none(),
        },
        "DIBSetState" => {
            if let Some(d) = a.dib(0) {
                d.borrow_mut().set_state(a.int(1));
            }
            none()
        }
        "DIBSetView" => {
            if let Some(d) = a.dib(0) {
                d.borrow_mut().view = [a.int(1), a.int(2), a.int(3), a.int(4)];
            }
            none()
        }
        "DIBIfHitThenSetState" => {
            let (Some(target), Some(mask)) = (a.dib(0), a.dib(1)) else {
                return boolean(false);
            };
            let on = hit(ctx, &mask, a.int(2), a.int(3));
            let mut t = target.borrow_mut();
            if i32::from(on) < t.states {
                t.set_state(i32::from(on));
            }
            boolean(on)
        }
        "RGBA" => {
            let c = |i| (a.int(i) as u32) & 0xFF;
            let argb = c(3) << 24 | c(0) << 16 | c(1) << 8 | c(2);
            number(f64::from(argb as i32))
        }
        "DrawLine" => {
            if let Some(d) = a.dib(0) {
                d.borrow_mut()
                    .line((a.int(1), a.int(2)), (a.int(3), a.int(4)), a.int(5) as u32);
            }
            none()
        }
        "DrawText" => {
            let (Some(d), Value::UserData(font), Some(text)) = (a.dib(0), a.get(3), a.text(4))
            else {
                return none();
            };
            let Ok(px) = font.borrow::<FontData>().map(|f| f.px) else {
                return none();
            };
            let scale = a.number(6).filter(|&s| s > 0.0).unwrap_or(1.0);
            if let Some(ui) = ctx.ui {
                d.borrow_mut().text(
                    ui.fonts(),
                    (a.int(1), a.int(2)),
                    px,
                    &text,
                    a.int(5) as u32,
                    scale,
                );
            }
            boolean(true)
        }
        "DrawAsciiText" => {
            let (Some(d), Some(text), Some(font)) = (a.dib(0), a.bytes(3), a.dib(4)) else {
                return none();
            };
            // A font drawn onto itself is read from a copy.
            let copy = Rc::ptr_eq(&d, &font).then(|| Rc::new(RefCell::new(font.borrow().clone())));
            let font = copy.as_ref().unwrap_or(&font).borrow();
            d.borrow_mut()
                .ascii_text(&font, (a.int(1), a.int(2)), &text, a.int(5) as u32);
            boolean(true)
        }
        _ => Err(mlua::Error::runtime(format!("no engine function {name:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_a_stream_writes_them() {
        let text = |v| {
            let mut out = Vec::new();
            write_number(&mut out, v);
            String::from_utf8(out).unwrap()
        };
        assert_eq!(text(0.0), "0");
        assert_eq!(text(12.0), "12");
        assert_eq!(text(-0.5), "-0.5");
        assert_eq!(text(1.0 / 3.0), "0.333333");
        assert_eq!(text(123456.0), "123456");
        assert_eq!(text(1234567.0), "1.23457e+06");
        assert_eq!(text(999999.7), "1e+06");
        assert_eq!(text(0.00001), "1e-05");
    }
}
