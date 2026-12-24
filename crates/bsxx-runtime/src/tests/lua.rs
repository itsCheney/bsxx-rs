//! The Lua host: functions, images, the screens a script draws, custom info
//! windows and the save streams. The scripts are written here.

use super::*;
use crate::picture::{HitMask, Part};
use crate::screens::Input;

const CFG: &str = "[main window]\nwidth = 16\nheight = 8\nachievement db = ach\ndb name = vars\n\
    [status screen]\nscript name = st\n\
    [sec]\nkey = 12\n";

fn picture(w: u32, h: u32, rgba: [u8; 4]) -> Picture {
    let mut p = Picture::solid(w, h, rgba);
    p.parts[0].blend = BLEND_COPY;
    p
}

/// Two states, one above the other.
fn strip(w: u32, fh: u32, a: [u8; 4], b: [u8; 4]) -> Picture {
    let rgba = [a, b]
        .iter()
        .flat_map(|c| c.repeat((w * fh) as usize))
        .collect();
    Picture {
        width: w,
        height: fh * 2,
        parts: vec![Part {
            x: 0,
            y: 0,
            width: w,
            height: fh * 2,
            rgba,
            blend: BLEND_COPY,
            opacity: 255,
        }],
    }
}

const RED: [u8; 4] = [200, 0, 0, 255];
const GREEN: [u8; 4] = [0, 200, 0, 255];
const BLUE: [u8; 4] = [0, 0, 200, 255];

fn assets(boot: &str) -> MemAssets {
    let mut m = MemAssets::default();
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    m.embeds.insert("boot".into(), boot.as_bytes().to_vec());
    m.add_script("vars", "{ \"common\": {} \"private\": { \"T\": \"t\" } }");
    m.add_script("t", "name,a,b\r\nr0,1,2\r\nr1,3,4\r\n");
    m.add_script("list", "n,p={,1,},s\r\n5,,7,,x\r\n,,,,\r\n");
    m.add_script(
        "ach",
        "{ \"ID0\": { \"name\": \"first\", \"secret\": TRUE } \
           \"ID1\": { \"name\": \"second\", \"secret\": FALSE } }",
    );
    m.add("red", picture(4, 4, RED));
    m.add("green", picture(4, 4, GREEN));
    m.add("btn", strip(4, 2, BLUE, GREEN));
    m
}

/// A session over `a` whose `#v` is the variable read back by the tests.
fn session(a: &mut Asm, m: MemAssets) -> Session {
    a.variables = vec!["v".into()];
    let config = Config {
        width: 16,
        height: 8,
        ..Config::default()
    };
    Session::new(Vm::new(a.build()).unwrap(), Box::new(m), config)
}

fn run(s: &mut Session, code: &str) {
    s.with_lua_for_test(code);
}

fn log(s: &Session) -> Vec<&str> {
    s.lua_log().iter().map(String::as_str).collect()
}

fn unsupported(s: &Session) -> Vec<&String> {
    // The notes about fonts come with every session without them.
    s.unsupported
        .keys()
        .filter(|t| !t.starts_with("font"))
        .collect()
}

fn pixel(c: &Canvas, x: usize, y: usize) -> [u8; 3] {
    let o = (y * c.width as usize + x) * 4;
    c.rgba[o..o + 3].try_into().unwrap()
}

fn plain() -> Asm {
    let mut a = Asm::new();
    a.engine(0x35, &[I(3), I(0)]).quit();
    a
}

#[test]
fn a_game_without_boot_has_no_lua() {
    let mut m = assets("");
    m.embeds.clear();
    let mut a = Asm::new();
    a.engine(0x41, &[S("x = 1")]).quit();
    let mut s = session(&mut a, m);
    s.run_until_blocked(100).unwrap();
    assert!(s.events.contains(&Event::Lua("x = 1".into())));
    assert!(unsupported(&s).is_empty());
}

#[test]
fn opcode_41_runs_the_text_and_errors_are_reported() {
    let mut a = Asm::new();
    a.engine(
        0x41,
        &[S("SetScenarioValue('#v', 2.5) print('a', 'b', 'c')")],
    );
    a.engine(0x41, &[S("this is not lua")]);
    a.engine(
        0x41,
        &[S("SetScenarioValue('#v', GetScenarioValue('#v') + 1.5)")],
    );
    a.quit();
    let mut s = session(&mut a, assets(""));
    s.run_until_blocked(100).unwrap();
    // Halves round to even: 2.5 is 2, 3.5 is 4.
    assert_eq!(s.vm.variables[0], 4);
    assert_eq!(log(&s), ["ab\tc\t"]);
    assert_eq!(unsupported(&s).len(), 1);
    assert!(unsupported(&s)[0].starts_with("lua: this is not lua"));
}

#[test]
fn host_functions() {
    let boot = r##"
        LoadExScript("more")
        function check()
            local k = GetCFGKey("sec")
            print(GetCFGString(k, "key"), GetCFGString(k, "none") == "")
            print(GetCFGString(GetCFGKey("nothing"), "key"))
            print(GetDB("#T", "b", "r1"), GetDB("#T", 0, 0), GetDB("#T", 9, 0))
            SetDB("#T", 0, 0, 10) AddDB("#T", 0, 0, 5, 0, 12)
            print(GetDB("#T", "a", "r0"), GetDBItemName("#T", "y", 1))
            local rows = OpenCSVDB("list")
            print(#rows, rows[1].n, rows[1].p[1], rows[1].s, rows[2].n)
            print(GetAchievementID(1), GetAchievementID(2), GetAchievementInfo("ID0").secret,
                GetAchievementInfo("ID1").secret, CheckAchievement("ID0"))
            UnlockAchievement("ID0")
            print(CheckAchievement("ID0"), GetAchievementInfo("ID0").unlock)
            print(RGBA(1, 2, 3, 255), os.execute, io, dofile, loadfile)
            SetSysButtonShortcut(true)
            print(GetSysButtonShortcut(), more, os.clock() >= 0, IsHitDecisionKey())
            PlaySystemSE("done")
            RecReplay("x")
        end
    "##;
    let mut m = assets(boot);
    m.embeds.insert("more".into(), b"more = 'yes'".to_vec());
    let mut s = session(&mut plain(), m);
    run(&mut s, "check()");
    assert_eq!(
        log(&s),
        [
            "12true\t",
            "",
            "41\t",
            "12r1\t",
            "25\t7\tx\tnil\t",
            "ID1nil\ttrue\tfalse\tfalse\t",
            "truetrue\t",
            "-16711165nil\tnil\tnil\tnil\t",
            "trueyes\ttrue\tfalse\t",
        ]
    );
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
    assert_eq!(s.achievements(), ["ID0"]);
}

#[test]
fn labels_are_jumped_to_and_called() {
    let mut a = Asm::new();
    a.engine(0x41, &[S("ScenarioLabelCall('sub')")]);
    a.engine(0x35, &[I(3), I(0)]).quit();
    a.label("sub");
    a.engine(0x41, &[S("SetScenarioValue('#v', 7)")]);
    a.engine(0x41, &[S("ScenarioLabelReturn()")]);
    a.quit();
    let mut s = session(&mut a, assets(""));
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
    assert_eq!(s.vm.variables[0], 7);
}

#[test]
fn images_are_made_and_drawn() {
    let boot = r##"
        function draw(t)
            local r = DIB.Create("red", 1, 2, 1)
            print(DIBCopy(t, 1, 1, r), DIBCopy(t, 16, 0, r), DIBGetWidth(r), DIBGetHeight(r))
            print(DIB.Create("none"), tostring(r):sub(1, 5))
            DIBFill(t, 255, 1, 2, 3)
            DIBReverseColor(t, 0, 0, 1, 1)
            local b = DIB.Create("btn", 2)
            local mask = DIB.Create("mask", 1, 8, 0)
            print(DIBIfHitThenSetState(b, mask, 9, 0), DIBIfHitThenSetState(b, mask, 8, 0))
            DIBIfHitThenSetState(b, mask, 9, 0)
            DIBCopy(t, 4, 0, b)
            DIBCopy(t, 8, 0, b, {0, 0, 1, 1})
            DIBInit(b, "red")
            DIBCopy(t, 12, 0, b)
        end
        screen = {}
        function screen:initialize(d) draw(d) return true end
        function screen:update() return -1 end
    "##;
    let mut m = assets(boot);
    m.masks.insert(
        "mask".into(),
        HitMask {
            width: 2,
            height: 1,
            hit: vec![false, true],
        },
    );
    let mut a = Asm::new();
    a.engine(0x37, &[S("STATE screen")]).quit();
    let mut s = session(&mut a, m);
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Screen);
    s.advance(600).unwrap();
    assert_eq!(unsupported(&s), ["lua: picture not found: \"none\""]);
    assert_eq!(log(&s), ["truefalse\t4\t4\t", "nilDIB: \t", "truefalse\t"]);
    let c = s.snapshot();
    assert_eq!(pixel(&c, 0, 0), [254, 253, 252]);
    assert_eq!(pixel(&c, 1, 0), [1, 2, 3]);
    assert_eq!(pixel(&c, 4, 0), [0, 200, 0]);
    assert_eq!(pixel(&c, 8, 0), [0, 0, 200]);
    assert_eq!(pixel(&c, 9, 0), [1, 2, 3]);
    assert_eq!(pixel(&c, 12, 0), [200, 0, 0]);
}

/// A state with a button in the left half: `update` answers 1 there.
const STATE: &str = r##"
    menu = { n = 0 }
    function menu:initialize(d)
        back = d
        self.hover = -1
        DIBFill(d, 255, 9, 9, 9)
        self.b = DIB.Create("btn", 2)
        return true
    end
    function menu:update(x, y)
        local r = (x >= 0 and x < 8) and 1 or -1
        return r, false
    end
    function menu:draw(t)
        self.n = self.n + 1
        DIBCopy(t, 0, 0, back)
        DIBSetState(self.b, 1)
        DIBCopy(t, 0, 0, self.b)
    end
    function menu:doaction(k)
        print("action", k)
        if k == 0x41 then
            ScenarioLabelCall("sub")
            return true
        end
        return false
    end
"##;

fn state_script() -> Asm {
    let mut a = Asm::new();
    a.engine(0x37, &[S("state menu")]);
    a.engine(0x35, &[I(3), I(0)]).quit();
    a.label("sub");
    a.engine(0x41, &[S("SetScenarioValue('#v', 1)")]);
    a.engine(0x35, &[I(3), I(0)]).quit();
    a
}

#[test]
fn a_custom_state_opens_draws_and_closes_by_a_click() {
    let mut s = session(&mut state_script(), assets(STATE));
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Screen);
    assert_eq!(s.screen_names(), ["state"]);
    // The cross-fade: half way the picture is between the two, and no
    // click is taken.
    s.advance(250).unwrap();
    assert!((3..7).contains(&pixel(&s.snapshot(), 12, 4)[0]));
    s.input(Input::Down(2, 0));
    assert!(log(&s).is_empty());
    s.advance(300).unwrap();
    assert_eq!(pixel(&s.snapshot(), 12, 4), [8, 8, 8]);
    // Nothing under the pointer: the click does nothing, the right button
    // and the wheel reach the script.
    s.input(Input::Down(12, 4));
    s.input(Input::RightDown(12, 4));
    s.input(Input::Wheel(-1));
    assert_eq!(log(&s), ["action66\t", "action62\t"]);
    s.input(Input::Move(2, 1));
    s.advance(10).unwrap();
    assert_eq!(pixel(&s.snapshot(), 0, 0), [0, 200, 0]);
    s.input(Input::Down(2, 1));
    assert!(!s.screen_open());
    // The last picture of the screen stays, and the script goes on at the
    // label `doaction` called.
    assert_eq!(pixel(&s.snapshot(), 0, 0), [0, 200, 0]);
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
    assert_eq!(s.vm.variables[0], 1);
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
}

#[test]
fn a_state_that_cannot_open_is_reported_and_the_script_goes_on() {
    let boot = "bad = {} function bad:initialize() return false end";
    let mut a = Asm::new();
    a.engine(0x37, &[S("state bad")]);
    a.engine(0x37, &[S("state gone")]);
    a.engine(0x35, &[I(3), I(0)]).quit();
    let mut s = session(&mut a, assets(boot));
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
    let all = unsupported(&s);
    assert!(
        all.iter().any(|t| t.starts_with("custom state bad:")),
        "{all:?}"
    );
    assert!(
        all.iter().any(|t| t.starts_with("custom state gone:")),
        "{all:?}"
    );
    assert!(
        !all.iter().any(|t| t.starts_with("system command")),
        "{all:?}"
    );
}

#[test]
fn update_object_moves_the_scene_and_push_key_clicks() {
    let boot = r##"
        anim = { frames = 0, changed = 0 }
        function anim:initialize(d) DrawObject(d) return true end
        function anim:update()
            if UpdateObject() then self.changed = self.changed + 1 end
            self.frames = self.frames + 1
            if self.frames == 5 then PushKey("a") end
            return 3, true
        end
        function anim:draw(t) DrawObject(t) end
        function anim:doaction(k) print(k, self.frames) return true end
    "##;
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x37, &[S("state anim")]);
    a.engine(0x35, &[I(3), I(0)]).quit();
    let mut s = session(&mut a, assets(boot));
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Screen);
    s.advance(520).unwrap();
    assert!(!s.screen_open());
    assert_eq!(log(&s), ["655\t"]);
    assert_eq!(pixel(&s.snapshot(), 1, 1), [200, 0, 0]);
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
}

const STATUS: &str = r##"
    st = { inits = 0, mode = 1, changed = false }
    function st:initialize() self.inits = self.inits + 1 end
    function st:build(d) DIBFill(d, 255, 5, 5, 5) end
    function st:update(x, y)
        if self.changed then self.changed = false return -2 end
        if x >= 0 and x < 4 then return 2 end
        if x >= 4 and x < 8 then return 0x7d end
        return -1
    end
    function st:draw(t)
        local p = DIB.CreatePlane(2, 2, 0xFF000000 + self.mode * 100)
        DIBCopy(t, 14, 6, p)
    end
    function st:doaction(r)
        print(self.inits, r)
        if r == 2 then self.mode = 2 self.changed = true end
    end
"##;

#[test]
fn the_status_script_draws_over_what_it_built_and_closes() {
    let mut s = session(&mut plain(), assets(STATUS));
    s.run_until_blocked(100).unwrap();
    assert!(s.open_named("open status"));
    s.advance(5).unwrap();
    let c = s.snapshot();
    assert_eq!(pixel(&c, 0, 0), [5, 5, 5]);
    assert_eq!(pixel(&c, 14, 6), [0, 0, 99]);
    s.input(Input::Down(1, 1));
    s.advance(5).unwrap();
    assert_eq!(pixel(&s.snapshot(), 14, 6), [0, 0, 198]);
    s.input(Input::Down(5, 1));
    assert!(!s.screen_open());
    assert!(s.open_named("open status"));
    s.advance(5).unwrap();
    s.input(Input::RightDown(1, 1));
    assert!(!s.screen_open());
    assert_eq!(log(&s), ["12\t", "1125\t", "1125\t"]);
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
}

#[test]
fn a_custom_info_window_is_shown_and_updated() {
    let boot = r##"
        wn1 = { base = "red", base_pos = {2, 2}, hold_icon = "btn", hold_pos = {4, 0},
                inits = 0, draws = 0, updates = 0 }
        function wn1:initialize() self.inits = self.inits + 1 end
        function wn1:draw(t, x, y)
            self.draws = self.draws + 1
            local p = DIB.CreatePlane(1, 1, 0xFF0000FF)
            DIBCopy(t, x + self.base_pos[1], y + self.base_pos[2], p)
        end
        function wn1:update(screen, back)
            self.updates = self.updates + 1
            if self.updates == 3 then
                DIBCopy(screen, 0, 0, DIB.CreatePlane(1, 1, 0xFF00FF00))
                return true
            end
            return false
        end
    "##;
    let number = i32::from_le_bytes(*b"*wn1");
    let mut m = assets(boot);
    let cfg = format!("{CFG}[custom info windows]\n00 = *wn1\n");
    m.files.insert("bsxx.cfg".into(), cfg.into_bytes());
    let mut a = Asm::new();
    a.engine(0x35, &[I(0), I(1)]);
    a.engine(0x26, &[I(number), I(1)]);
    a.engine(0x35, &[I(0), I(1)]);
    a.engine(0x26, &[I(number), I(0)]);
    a.engine(0x35, &[I(3), I(0)]).quit();
    let mut s = session(&mut a, m);
    s.advance(50).unwrap();
    assert_eq!(pixel(&s.snapshot(), 3, 3), [0, 0, 0]);
    s.advance(100).unwrap();
    let c = s.snapshot();
    assert_eq!(pixel(&c, 2, 2), [0, 0, 253]);
    assert_eq!(pixel(&c, 3, 3), [200, 0, 0]);
    // The hold icon shows its second state.
    assert_eq!(pixel(&c, 6, 2), [0, 200, 0]);
    // What `update` painted stays, and the window was drawn once.
    assert_eq!(pixel(&c, 0, 0), [0, 253, 0]);
    run(&mut s, "print(wn1.inits, wn1.draws, wn1.updates > 2)");
    assert_eq!(log(&s), ["11\ttrue\t"]);
    s.advance(100).unwrap();
    assert_eq!(pixel(&s.snapshot(), 3, 3), [0, 0, 0]);
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
}

#[test]
fn data_goes_out_and_comes_back() {
    let boot = r##"
        Data = { n = 1.5, flag = false, text = "語", list = { 10, 20, { x = -3 } } }
        function StoreCommonData(s) OutputData(s, Data) OutputData(s, { 2 }) end
        function RestoreCommonData(s)
            Data = { kept = 1 }
            InputData(s, Data)
            Second = {}
            InputData(s, Second)
        end
    "##;
    let mut s = session(&mut plain(), assets(boot));
    let bytes = s.lua_store("StoreCommonData");
    let len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    let text = std::str::from_utf8(&bytes[4..4 + len]).unwrap();
    assert!(text.starts_with('{') && text.ends_with(";}"), "{text}");
    assert!(text.contains("[\"flag\"]=0;"), "{text}");
    s.lua_restore("RestoreCommonData", &bytes);
    run(
        &mut s,
        "print(Data.n, Data.flag, Data.text, Data.list[2], Data.list[3].x, Data.kept, Second[1])",
    );
    assert_eq!(log(&s), ["1.50\t語\t20\t-3\t1\t2\t"]);
    // Functions a script does not have are fine.
    assert!(s.lua_store("StorePrivateData").is_empty());
    s.lua_restore("RestorePrivateData", &bytes);
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
}

/// A game of the 2012 engine writes the layout of that engine, and all of
/// it comes back in a new session: tables, script data, windows, the open
/// state.
#[test]
fn a_2012_slot_keeps_tables_script_data_and_the_open_state() {
    let boot = format!(
        r##"{STATE}
        Common, Private = {{ n = 0 }}, {{ n = 0 }}
        function StoreCommonData(s) OutputData(s, Common) end
        function RestoreCommonData(s) InputData(s, Common) end
        function StorePrivateData(s) OutputData(s, Private) end
        function RestorePrivateData(s) InputData(s, Private) end
        wn1 = {{ base = "red", base_pos = {{2, 2}} }}
        function wn1:initialize() end
        function wn1:draw(t, x, y) end
        function wn1:update(screen, back) return false end
    "##
    );
    let number = i32::from_le_bytes(*b"*wn1");
    let open = |dir: &std::path::Path| {
        let mut m = assets(&boot);
        let cfg = format!(
            "{CFG}[custom info windows]\n00 = *wn1\n[config screen]\nvoice01 = 01\nvoice02 = 02\n"
        );
        m.files.insert("bsxx.cfg".into(), cfg.into_bytes());
        let mut a = Asm::new();
        a.variables = vec!["v".into()];
        a.engine(0x26, &[I(number), I(1)]);
        a.engine(0x37, &[S("state menu")]);
        a.engine(0x35, &[I(3), I(0)]).quit();
        a.label("sub");
        a.quit();
        let mut script = a.build();
        script.version = (2, 0);
        let config = Config {
            width: 16,
            height: 8,
            ..Config::default()
        };
        let mut s = Session::new(Vm::new(script).unwrap(), Box::new(m), config);
        s.options.save_dir = Some(dir.to_path_buf());
        s
    };
    let dir = std::env::temp_dir().join(format!("bsxx-lua-2012-{}", std::process::id()));
    let mut s = open(&dir);
    s.run_until_blocked(100).unwrap();
    assert_eq!(s.screen_names(), ["state"]);
    run(
        &mut s,
        "Common.n = 3 Private.n = 4 SetDB('#T', 'a', 'r1', 0.5) SetSysButtonShortcut(false)",
    );
    s.slot_request(crate::screens::SlotRequest::Save {
        slot: 2,
        thumbnail: vec![0; 8],
    });
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));

    let data = std::fs::read(dir.join("no002")).unwrap();
    let layout = bsxx_format::save::SlotLayout::guess(&data).unwrap();
    let save = bsxx_format::save::SlotSave::read(&data, &layout).unwrap();
    assert_eq!(save.generation, bsxx_format::save::SaveGeneration::G2012);
    assert_eq!((save.ui_mode, save.unknown_byte), (10, 0));
    assert_eq!(
        save.tables.as_ref().unwrap()[0].values,
        [1.0, 0.5, 2.0, 4.0]
    );
    assert_eq!(layout.windows, 4);

    let mut s = open(&dir);
    let data = std::fs::read(dir.join("common.dat")).unwrap();
    let layout = s.common_layout_for(&data).unwrap();
    assert_eq!((layout.voice_chars, layout.windows), (2, 4));
    let common = bsxx_format::save::CommonSave::read(&data, &layout).unwrap();
    s.load_common(&common).unwrap();
    assert_eq!(s.save_common().write(), data);
    s.load_slot_file("no002").unwrap();
    assert_eq!(s.screen_names(), ["state"]);
    assert!(s.info_windows().any_shown());
    run(
        &mut s,
        "print(Common.n, Private.n, GetDB('#T', 'a', 'r1'), GetSysButtonShortcut())",
    );
    assert_eq!(log(&s), ["34\t0.5\tfalse\t"]);
    assert_eq!(s.save_slot().write()[36..], save.write()[36..]);
    assert!(unsupported(&s).is_empty(), "{:?}", unsupported(&s));
    std::fs::remove_dir_all(&dir).unwrap();
}
