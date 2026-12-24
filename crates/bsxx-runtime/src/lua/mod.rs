//! The Lua 5.2 the 2012 engine hosts: the state, what the scripts are loaded
//! from, the calls into them and the data they write into saves.
//!
//! One state lives as long as the session (Read). The scripts come from the
//! "embed" archives. Every host function needs parts of the engine for the
//! time of one call only, so the functions the scripts see are fixed Lua
//! functions that go through one dispatcher, which is put in place for each
//! call into Lua.

pub mod dib;
mod host;
pub(crate) use host::{FALSE_MARK, TRUE_MARK};
pub mod screens;
pub mod windows;

use crate::clock::Rng;
use crate::compose::Canvas;
use crate::picture::Assets;
use crate::session::Options;
use crate::windows::Windows;
use bsxx_format::cfg::Config;
use bsxx_format::datadb::DataDb;
use bsxx_format::layout::Value as Tree;
use bsxx_vm::Vm;
use dib::DibRef;
use mlua::{Function, IntoLua, Lua, LuaOptions, MultiValue, StdLib, Table, Value};
use std::cell::RefCell;

/// Lines of `print` that are kept.
const LOG_LINES: usize = 200;

/// The standard library as the scripts get it, and the functions that run
/// Lua again and so are written in Lua.
const PRELUDE: &str = r##"
local host, names = ...
local os0, tostring, select, pcall, concat = os, tostring, select, pcall, table.concat
local pairs, rawset, type = pairs, rawset, type

os = {
    time = os0.time, date = os0.date, difftime = os0.difftime,
    clock = function() return host.call("clock") end,
}
dofile, loadfile = nil, nil

local function bind(t, key, name)
    t[key] = function(...) return host.call(name, ...) end
end
for _, name in ipairs(names) do bind(_G, name, name) end
DIB, DIBText = {}, {}
bind(DIB, "New", "DIB.New")
bind(DIB, "Create", "DIB.Create")
bind(DIB, "CreatePlane", "DIB.CreatePlane")
bind(DIBText, "CreateFont", "DIBText.CreateFont")

function print(...)
    local out = {}
    for i = 1, select("#", ...) do
        out[#out + 1] = tostring((select(i, ...)))
        if i > 1 then out[#out + 1] = "\t" end
    end
    host.call("print", concat(out))
end

function LoadExScript(name)
    local chunk = host.call("LoadExScript", name)
    if chunk then
        local ok, message = pcall(chunk)
        if not ok then host.call("error", name, tostring(message)) end
    end
end

function InputData(stream, t)
    local chunk = host.call("InputData", stream)
    if not chunk or type(t) ~= "table" then return end
    local ok, message = pcall(chunk)
    if not ok then
        host.call("error", "InputData", tostring(message))
    elseif type(_BSX_IO_TEMP_) == "table" then
        for k, v in pairs(_BSX_IO_TEMP_) do t[k] = v end
    end
end
"##;

/// What a host function may use of the engine during one call into Lua.
pub struct LuaCtx<'a> {
    pub now_ms: u64,
    /// Screen size in pixels.
    pub size: (u32, u32),
    pub assets: &'a mut dyn Assets,
    pub cfg: Option<&'a Config>,
    pub vm: &'a mut Vm,
    pub db: &'a mut DataDb,
    pub options: &'a mut Options,
    pub sound: Option<&'a mut bsxx_audio::Sound>,
    /// The windows, for their fonts.
    pub ui: Option<&'a Windows>,
    pub rng: &'a mut dyn Rng,
    /// The left button is held.
    pub mouse_down: bool,
    /// The achievements unlocked so far.
    pub unlocked: &'a [String],
}

/// Something the session does once the call into Lua has returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuaRequest {
    Report(String),
    UnlockAchievement(String),
    RecReplay(String),
}

/// What the host keeps between calls.
#[derive(Debug)]
pub struct HostState {
    pub requests: Vec<LuaRequest>,
    /// The layers of the screen, which `DrawObject` paints.
    pub scene: Canvas,
    /// What `UpdateObject` answers.
    pub objects_changed: bool,
    /// `UpdateObject` was called.
    pub update_used: bool,
    /// Clicks `PushKey` posted; true is the right button.
    pub pushed: Vec<bool>,
    /// The entries of the achievement database in file order.
    pub achievements: Vec<(String, Tree)>,
    /// The button shortcut switch (a save keeps it).
    pub sys_button: bool,
    /// Data changed that a custom info window may show.
    pub dirty: bool,
    /// What `print` wrote, the last lines.
    pub log: Vec<String>,
    status_initialized: bool,
}

impl HostState {
    pub(crate) fn report(&mut self, text: impl Into<String>) {
        self.requests.push(LuaRequest::Report(text.into()));
    }
}

/// An argument of a call from the engine into Lua.
pub enum Arg {
    Int(i32),
    Dib(DibRef),
}

/// A Lua state with the engine's functions.
pub struct LuaHost {
    lua: Lua,
    /// Holds the dispatcher while Lua runs.
    host: Table,
    pub state: HostState,
}

impl LuaHost {
    pub fn new(size: (u32, u32)) -> mlua::Result<LuaHost> {
        let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::OS | StdLib::STRING | StdLib::BIT;
        let lua = Lua::new_with(libs | StdLib::MATH, LuaOptions::default())?;
        let host = lua.create_table()?;
        lua.load(PRELUDE)
            .set_name("=prelude")
            .call::<()>((host.clone(), host::NAMES.to_vec()))?;
        Ok(LuaHost {
            lua,
            host,
            state: HostState {
                requests: Vec::new(),
                scene: Canvas::new(size.0, size.1),
                objects_changed: false,
                update_used: false,
                pushed: Vec::new(),
                achievements: Vec::new(),
                sys_button: true,
                dirty: false,
                log: Vec::new(),
                status_initialized: false,
            },
        })
    }

    /// Runs `f` with the host functions working on `ctx`.
    fn enter<R>(
        &mut self,
        ctx: &mut LuaCtx,
        f: impl FnOnce(&Lua) -> mlua::Result<R>,
    ) -> mlua::Result<R> {
        let LuaHost { lua, host, state } = self;
        let cell = RefCell::new((ctx, state));
        lua.scope(|scope| {
            let call = scope.create_function(|lua, (name, args): (String, MultiValue)| {
                // Only a metamethod that calls the engine from inside one of
                // its own functions gets here twice.
                let mut g = cell
                    .try_borrow_mut()
                    .map_err(|_| mlua::Error::runtime("engine function called from itself"))?;
                let (ctx, state) = &mut *g;
                host::call(lua, ctx, state, &name, args)
            })?;
            host.raw_set("call", call)?;
            let r = f(lua);
            host.raw_set("call", Value::Nil)?;
            r
        })
    }

    /// Runs a text as opcode 0x41 does; an error is reported.
    pub fn run(&mut self, ctx: &mut LuaCtx, code: &str) {
        let code = code.split('\0').next().unwrap_or("");
        let r = self.enter(ctx, |lua| lua.load(code).set_name("=script").exec());
        if let Err(e) = r {
            let chunk: String = code.chars().take(256).collect();
            self.state.report(format!("lua: {chunk}: {e}"));
        }
    }

    /// Loads the embedded script `name` and runs it.
    pub fn load(&mut self, ctx: &mut LuaCtx, name: &str) {
        let r = self.enter(ctx, |lua| {
            let load: Function = lua.globals().get("LoadExScript")?;
            load.call::<()>(name)
        });
        if let Err(e) = r {
            self.state.report(format!("lua: {name}: {e}"));
        }
    }

    /// The global table `name`, loading the script of that name when the
    /// global is not there yet. False when there is still no table.
    pub fn ensure_table(&mut self, ctx: &mut LuaCtx, name: &str) -> bool {
        let is_nil = |lua: &Lua| matches!(lua.globals().raw_get(name), Ok(Value::Nil));
        if is_nil(&self.lua) {
            self.load(ctx, name);
        }
        matches!(self.lua.globals().raw_get(name), Ok(Value::Table(_)))
    }

    /// Calls the global function `func`, or the method `func` of the global
    /// table `table`. A function that is not there is left out silently
    /// (Read); `None` then, and after an error, which is reported.
    pub fn call(
        &mut self,
        ctx: &mut LuaCtx,
        table: Option<&str>,
        func: &str,
        args: &[Arg],
    ) -> Option<Vec<Value>> {
        let r = self.enter(ctx, |lua| {
            let mut values = Vec::with_capacity(args.len() + 1);
            let found: Value = match table {
                Some(t) => match lua.globals().get::<Value>(t)? {
                    Value::Table(t) => {
                        let f = t.get::<Value>(func)?;
                        values.push(Value::Table(t));
                        f
                    }
                    _ => Value::Nil,
                },
                None => lua.globals().get(func)?,
            };
            let Value::Function(f) = found else {
                return Ok(None);
            };
            for a in args {
                values.push(match a {
                    Arg::Int(v) => v.into_lua(lua)?,
                    Arg::Dib(d) => Value::UserData(lua.create_userdata(host::DibData(d.clone()))?),
                });
            }
            let out: MultiValue = f.call(MultiValue::from_iter(values))?;
            Ok(Some(out.into_iter().collect()))
        });
        r.unwrap_or_else(|e| {
            let name = match table {
                Some(t) => format!("{t}:{func}"),
                None => func.to_string(),
            };
            self.state
                .report(format!("lua: error running function '{name}': {e}"));
            None
        })
    }

    /// Calls the global `func` (`StoreCommonData` or `StorePrivateData`)
    /// with a stream and returns what it wrote with `OutputData`. Empty
    /// without the function.
    pub fn store(&mut self, ctx: &mut LuaCtx, func: &str) -> Vec<u8> {
        let stream = host::StreamData::default();
        let r = self.enter(ctx, |lua| {
            match lua.globals().get::<Value>(func)? {
                Value::Function(f) => f.call::<()>(lua.create_userdata(stream.clone())?)?,
                _ => {}
            }
            Ok(())
        });
        if let Err(e) = r {
            self.state
                .report(format!("lua: error running function '{func}': {e}"));
        }
        stream.take()
    }

    /// Calls the global `func` (`RestoreCommonData` or `RestorePrivateData`)
    /// with a stream that holds `bytes`.
    pub fn restore(&mut self, ctx: &mut LuaCtx, func: &str, bytes: &[u8]) {
        let stream = host::StreamData::new(bytes);
        let r = self.enter(ctx, |lua| {
            match lua.globals().get::<Value>(func)? {
                Value::Function(f) => f.call::<()>(lua.create_userdata(stream)?)?,
                _ => {}
            }
            Ok(())
        });
        if let Err(e) = r {
            self.state
                .report(format!("lua: error running function '{func}': {e}"));
        }
    }

    /// The global table of this name.
    pub(crate) fn table(&self, name: &str) -> Option<Table> {
        self.lua.globals().get(name).ok()
    }
}

/// A result read as an integer (Read: halves go to the even number).
pub(crate) fn int_of(v: Option<&Value>) -> Option<i32> {
    match v? {
        Value::Integer(i) => Some(*i as i64 as i32),
        Value::Number(n) => Some(number_to_i32(*n)),
        Value::Boolean(b) => Some(i32::from(*b)),
        _ => None,
    }
}

/// A result read as a truth value, as `lua_toboolean` does.
pub(crate) fn bool_of(v: Option<&Value>) -> Option<bool> {
    v.map(|v| !matches!(v, Value::Nil | Value::Boolean(false)))
}

/// A Lua number as a 32-bit integer: rounded with halves to even, then
/// wrapped, so that `0xFFFF0000` keeps its bits.
pub(crate) fn number_to_i32(n: f64) -> i32 {
    n.round_ties_even() as i64 as i32
}
