//! Named `system` commands of the older engine builds, the return to the
//! title (`reset`) and the scene chart commands. See docs/runtime.md.

use super::*;
use crate::chart::{parse_ref, ChartState};

/// The blend of the transition `reset` ends with (number 2) and its length
/// in tenths of a second.
const TITLE_FADE: (i32, i32) = (2, 10);

impl Session {
    /// Reads `chart.db` named by `[main window] chart db`, when there is one.
    pub(super) fn load_chart(&mut self) -> Option<ChartState> {
        let key = self
            .game_cfg()?
            .get("main window", "chart db")?
            .trim()
            .to_string();
        if key.is_empty() {
            return None;
        }
        let data = self
            .assets
            .script(&key)
            .or_else(|| self.assets.script(&format!("{key}.db")))?;
        let chart = bsxx_format::chart::Chart::parse(&data).ok()?;
        Some(ChartState::new(chart))
    }

    /// Reads the camera table `[main window] camera pos db` (a brace file
    /// in the anm or define archives, or a loose file): an object whose
    /// members are `name: [x, y]`. Numbers may be written as numbers or as
    /// strings and are cut to whole numbers; an entry of (0, 0) is dropped
    /// and the first of equal names wins (Read).
    pub(super) fn load_camera_db(&mut self) -> BTreeMap<String, (i32, i32)> {
        let key = match self
            .game_cfg()
            .and_then(|c| c.get("main window", "camera pos db"))
        {
            Some(k) if !k.trim().is_empty() => k.trim().to_string(),
            _ => return BTreeMap::new(),
        };
        let data = self
            .assets
            .script(&key)
            .or_else(|| self.assets.script(&format!("{key}.db")))
            .or_else(|| self.assets.file(&key));
        let Some(data) = data else {
            self.report(format!("camera pos db {key:?} not found"));
            return BTreeMap::new();
        };
        match bsxx_format::layout::parse(&data) {
            Ok(v) => parse_camera_db(&v),
            Err(e) => {
                self.report(format!("camera pos db {key:?}: {e}"));
                BTreeMap::new()
            }
        }
    }

    /// The camera point of the picture in layer `layer` (0, 0 when there
    /// is none). Read: only a character picture answers with a name to look
    /// up (the other layer classes return none), and the name is a key of
    /// six characters: the first five and the tenth of the name it was
    /// loaded with (`bu01u0011a11` gives `bu01ua`).
    pub(super) fn camera_anchor(&mut self, layer: i32) -> (i32, i32) {
        let (kind, name) = match self.layers.index(layer) {
            Some(i) if !self.layers.slots[i].is_free() => {
                let s = &self.layers.slots[i];
                (s.kind, s.name.clone())
            }
            _ => {
                self.report(format!("view: layer {layer} does not exist"));
                return (0, 0);
            }
        };
        if kind != 3 || !crate::bustup::is_bustup_name(&name) {
            return (0, 0);
        }
        let key: String = name.chars().take(5).chain(name.chars().nth(9)).collect();
        self.camera_db.get(&key).copied().unwrap_or((0, 0))
    }

    /// `system "is animeted #var , N"`: writes 1 into the variable when
    /// actions of level N may animate and 0 when they are cut. Read: the
    /// result is 0 when N is below `[main window] forced anime level` (0 or
    /// missing counts as 1) and either the layer action bit N is off (or
    /// the master effect switch is off) or N is 0 and skip is on; else 1. A
    /// missing N is 0.
    fn is_animated_command(&mut self, rest: &str) {
        let (var, n) = rest.split_once(',').unwrap_or((rest, ""));
        let n = parse_leading_int(n);
        let forced = self
            .game_cfg()
            .and_then(|c| c.get("main window", "forced anime level"))
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(1);
        let o = &self.options;
        let enabled = o.effects & crate::screens::config::FX_ALL != 0
            && n < 32
            && o.layer_actions >> (n & 0x1f) & 1 != 0;
        let off = !enabled || (n == 0 && self.skip);
        // The engine compares as unsigned: a negative N is never below.
        let value = i32::from(!(n >= 0 && n < forced && off));
        if !self.set_var_named(var.trim(), value) {
            self.report(format!("is animeted: no variable {:?}", var.trim()));
        }
    }

    /// `system "desire"`: the gauge rows of the extra window take the values
    /// of their variables. With the window shown and skip off the gauge
    /// animates and the script waits for it (the sound named by `sound` plays
    /// at its start); otherwise the rows jump to the values. Read in
    /// `cs.exe`; a game without the gauge keys does nothing.
    fn desire_command(&mut self) {
        let names: Vec<String> = match &self.ui {
            Some(ui) => ui.gauge_vars().to_vec(),
            None => return,
        };
        let mut targets = Vec::with_capacity(names.len());
        for n in &names {
            match self.find_var(n).and_then(|v| self.var_get(v)) {
                Some(v) => targets.push(v),
                None => {
                    // Read: the window loads without its rows and logs the
                    // name.
                    self.report(format!("extra window: variable {n:?} is not defined"));
                    return;
                }
            }
        }
        let (shown, skip, now) = (self.windows[3], self.skip, self.now_ms);
        // A `play time` of 0 takes the length of the sound file instead.
        let sound_ms = self
            .ui
            .as_ref()
            .and_then(|u| u.gauge_sound_for_length())
            .and_then(|name| self.sound.as_ref()?.sound.se_length_ms(name))
            .map(u64::from);
        let Some(ui) = &mut self.ui else { return };
        let start = ui.gauge_command(&targets, now, shown, skip, sound_ms);
        if let Some(name) = start.sound {
            self.play_sys(&name);
        }
        if let Some(until) = start.wait_until {
            self.wait = Wait::Gauge(until);
        }
    }

    /// The commands that only the old builds have. Returns whether `cmd`
    /// was one of them.
    pub(crate) fn old_command(&mut self, cmd: &str) -> bool {
        let cmd = cmd.trim();
        let lower = cmd.to_ascii_lowercase();
        if lower == "auto save" {
            self.auto_save_command();
            return true;
        }
        if lower.starts_with("is animeted") {
            self.is_animated_command(&cmd["is animeted".len()..]);
            return true;
        }
        if lower == "desire" {
            self.desire_command();
            return true;
        }
        if lower == "op" || lower == "staffroll" {
            self.play_movie(&lower);
            return true;
        }
        if lower.starts_with("actiontype") {
            // Read: the text after the name is read like `wcstol` and a
            // negative number is 0.
            let rest = cmd["ActionType".len()..].trim_start_matches([' ', '\t', ',']);
            self.action_level = parse_leading_int(rest).clamp(0, u32::MAX as i64) as u32;
            return true;
        }
        if let Some(rest) = lower.strip_prefix("sync ") {
            // Read: fewer than two messages count as two.
            let n = parse_leading_int(rest).clamp(2, i32::MAX as i64) as i32;
            self.sync = (n as u8, n - 1);
            return true;
        }
        if self.engine_command(cmd, &lower) {
            return true;
        }
        if lower == "random bg" {
            self.random_bg();
            return true;
        }
        if lower.starts_with("random ") {
            self.random_command(&cmd[7..]);
            return true;
        }
        if lower.starts_with("color adjustment") {
            // Read: a character picture takes the colour when it is built or
            // blinks, so the ones on the screen keep theirs until then.
            let rest = cmd["color adjustment".len()..].trim_start_matches([' ', '\t']);
            self.colour.command(rest);
            return true;
        }
        if lower == "store flags" {
            self.flags_stored = (self.skip, self.auto);
            self.skip = false;
            self.auto = false;
            return true;
        }
        if lower == "restore flags" {
            (self.skip, self.auto) = self.flags_stored;
            return true;
        }
        if let Some(rest) = cmd.strip_prefix("実績解除") {
            self.unlock_achievement(rest.trim_start_matches([' ', '\t']));
            return true;
        }
        if let Some(rest) = cmd.strip_prefix("達成率") {
            self.rate_command(rest);
            return true;
        }
        if lower.starts_with("set scene") {
            self.set_scene_command(&cmd[9..]);
            return true;
        }
        if lower.starts_with("get scene") && cmd[9..].contains(',') {
            self.get_scene_command(&cmd[9..]);
            return true;
        }
        false
    }

    /// Commands of the engine's table that none of the games checked calls
    /// (Read).
    fn engine_command(&mut self, cmd: &str, lower: &str) -> bool {
        let (name, rest) = cmd.split_at(cmd.find([' ', '\t']).unwrap_or(cmd.len()));
        let rest = rest.trim_start_matches([' ', '\t']);
        match name.to_ascii_lowercase().as_str() {
            "pan" => self.pan_command(rest),
            "movie" if !rest.is_empty() => self.play_movie(rest),
            "pcall" if !rest.is_empty() => self.pcall_command(rest),
            "pts" => self.pts_command(rest),
            _ if lower == "forced layeraction" => self.action_level = 1,
            _ if lower == "finish custom anime" => {
                let ids: Vec<u64> = self.layers.slots.iter().map(|s| s.id).collect();
                for id in ids {
                    if self.tasks.has_script(id) {
                        self.tasks.finish_slot(&mut self.layers, id);
                    }
                }
            }
            _ if lower.starts_with("get object count") => {
                let var = &cmd["get object count".len()..];
                let count = self.layers.len() as i32;
                if !self.set_var_named(var, count) {
                    self.report(format!("get object count: no variable {:?}", var.trim()));
                }
            }
            _ if lower.starts_with("clear object") => {
                // The layers from the given number on go; layer 0 never does.
                let text = &cmd["clear object".len()..];
                match crate::expr::value(&self.vm, &self.db, text) {
                    Some(n) if n >= 1 => {
                        while self.layers.len() > n as usize {
                            self.free_slot(self.layers.len() - 1);
                        }
                    }
                    Some(_) => {}
                    None => self.report(format!("clear object: {:?}", text.trim())),
                }
            }
            _ => return false,
        }
        true
    }

    /// `pan L01` and `pan R01` put the voices of character 01 on the left or
    /// right, `pan off` puts all back.
    fn pan_command(&mut self, rest: &str) {
        if rest.eq_ignore_ascii_case("off") {
            self.pans.clear();
            if let Some(side) = &mut self.sound {
                side.sound.clear_voice_pans();
            }
            return;
        }
        let c: Vec<char> = rest.chars().take(3).collect();
        let [side @ ('L' | 'R'), a, b] = c[..] else {
            self.report(format!("pan: {rest:?} is out of range"));
            return;
        };
        if !a.is_ascii_digit() || !b.is_ascii_digit() {
            self.report(format!("pan: {rest:?} is out of range"));
            return;
        }
        let key = [a as u16, b as u16];
        self.pans.retain(|(k, _)| *k != key);
        self.pans.push((key, if side == 'L' { -1.0 } else { 1.0 }));
        self.pans.sort_by_key(|(k, _)| *k);
        self.push_pans();
    }

    /// Gives the pan settings to the sound side, unless `[system] disable
    /// pan` is set.
    pub(crate) fn push_pans(&mut self) {
        let off = self
            .game_cfg()
            .and_then(|c| c.get("system", "disable pan"))
            .is_some_and(|v| parse_leading_int(v) != 0);
        let Some(side) = &mut self.sound else { return };
        side.sound.clear_voice_pans();
        if !off {
            for (k, pan) in &self.pans {
                let key = i32::from(k[0]) | i32::from(k[1]) << 16;
                side.sound.set_voice_pan(key, *pan);
            }
        }
    }

    /// The variables `[pcall parameter]` lists for a label.
    fn pcall_vars(&self, label: &str) -> Vec<String> {
        self.game_cfg()
            .and_then(|c| c.get("pcall parameter", label))
            .map(|v| v.split(',').map(|n| n.trim().to_string()).collect())
            .unwrap_or_default()
    }

    fn call_label(&mut self, label: &str) -> bool {
        let done = self.vm.call_named(label);
        match &done {
            Ok(true) => {}
            Ok(false) => self.report(format!("no label {label:?} to call")),
            Err(e) => self.report(format!("call of {label:?}: {e}")),
        }
        matches!(done, Ok(true))
    }

    /// `pcall LABEL a, b`: calls a label of the script with the values of
    /// the expressions in the variables the settings list for it. One
    /// without an expression becomes the smallest number.
    fn pcall_command(&mut self, rest: &str) {
        let (label, args) = rest.split_at(rest.find([' ', '\t']).unwrap_or(rest.len()));
        let args = args.trim();
        let mut args = args.split(',').filter(|_| !args.is_empty());
        if !self.call_label(label) {
            return;
        }
        for var in self.pcall_vars(label) {
            let value = args
                .next()
                .and_then(|t| crate::expr::value(&self.vm, &self.db, t))
                .unwrap_or(i32::MIN);
            if !self.set_var_named(&var, value) {
                self.report(format!("pcall: no variable {var:?}"));
            }
        }
    }

    /// `pts` and eight pairs of characters: calls `favo_report` with one
    /// number for each pair, a sign and a digit from 0 to 5 (`/` in place
    /// of the sign: the smallest number).
    fn pts_command(&mut self, rest: &str) {
        const LABEL: &str = "favo_report";
        let c: Vec<char> = rest.chars().collect();
        if c.len() != 16 {
            self.report(format!("pts: {rest:?} does not have eight pairs"));
            return;
        }
        if !self.call_label(LABEL) {
            return;
        }
        let vars = self.pcall_vars(LABEL);
        if vars.len() != 8 {
            self.report("pts: [pcall parameter] does not list eight variables".to_string());
            return;
        }
        for (var, p) in vars.iter().zip(c.chunks(2)) {
            let n = p[1].to_digit(10).filter(|&n| n < 6).unwrap_or(0) as i32;
            let value = match p[0] {
                '/' => i32::MIN,
                '-' => -n,
                _ => n,
            };
            if !self.set_var_named(var, value) {
                self.report(format!("pts: no variable {var:?}"));
            }
        }
    }

    /// `system "auto save"`: the screen as it will be shown goes into slot 0.
    /// Read: the engine does nothing while a scene replay of the museum runs
    /// (the replay sets bit 3 of its flag word, the end clears it).
    fn auto_save_command(&mut self) {
        if self.replay.is_none() {
            self.auto_save();
        }
    }

    /// `op` and `staffroll` play the movie `movie/<name>.mpg` of the game
    /// folder (the files are MPEG-1; see docs/runtime.md). While it plays the
    /// screen shows its frames and its sound goes to the mixer; the wait
    /// ends with the movie or on a click or a key (Read). Without the file
    /// (or without a decoder) the script waits for `Options::movie_ms`
    /// (0: no wait). Either way the event is logged. Skipping plays none.
    pub fn play_movie(&mut self, name: &str) {
        if self.skip {
            return;
        }
        self.events.push(Event::System(format!("movie {name}")));
        if let Some(mut load) = self.movie_loader.take() {
            let dec = load(self.assets.as_mut(), &format!("movie/{name}.mpg"));
            self.movie_loader = Some(load);
            if let Some(dec) = dec {
                self.movie_start(dec);
                return;
            }
        }
        let ms = self.options.movie_ms;
        if ms > 0 {
            self.wait = Wait::Movie(self.now_ms + ms);
        }
    }

    fn movie_start(&mut self, mut dec: Box<dyn crate::movie::MovieDecoder>) {
        let size = (self.config.width, self.config.height);
        let len = dec.duration_ms();
        if let Some(side) = &mut self.sound {
            let rate = side.sound.mixer().rate();
            if let Some(src) = dec.audio(rate) {
                side.sound.movie_play(src);
            }
        }
        let mut p = crate::movie::Playing::new(dec, self.now_ms, size);
        p.step(self.now_ms);
        self.movie = Some(p);
        // The original plays until the media reports its end and reads no
        // length (Read); a length is only the usual end, and an unknown one
        // (0) waits for the decoder's end.
        let until = if len == 0 {
            u64::MAX
        } else {
            self.now_ms + len
        };
        self.wait = Wait::Movie(until);
    }

    /// Decodes up to the clock; ends the wait when the stream has run out.
    /// A movie whose wait was ended some other way (a load, a reset) goes.
    pub(super) fn movie_step(&mut self) {
        if self.movie.is_none() {
            return;
        }
        if !matches!(self.wait, Wait::Movie(_)) {
            self.movie_stop();
            return;
        }
        let now = self.now_ms;
        let ended = self.movie.as_mut().is_some_and(|m| {
            m.step(now);
            m.dec.ended()
        });
        if ended {
            self.end_wait();
        }
    }

    pub(super) fn movie_stop(&mut self) {
        if self.movie.take().is_some() {
            if let Some(side) = &mut self.sound {
                side.sound.movie_stop();
            }
        }
    }

    /// The picture while a movie plays. The movie covers the whole
    /// screen, windows and all, and is fitted to the game size with its
    /// shape kept.
    pub(super) fn movie_canvas(&self) -> Option<Canvas> {
        let m = self.movie.as_ref()?;
        if !matches!(self.wait, Wait::Movie(_)) {
            return None;
        }
        Some(m.screen.clone())
    }

    /// Writes into a script variable by its name (`#x` or `@x`, the sign
    /// optional). Returns whether there is such a variable.
    pub(super) fn set_var_named(&mut self, name: &str, value: i32) -> bool {
        let want = name.trim().trim_start_matches(['#', '@']);
        let sc = self.vm.script();
        let find = |table: usize| {
            (0..sc.string_count(table)).find(|&i| {
                sc.string(table, i)
                    .is_ok_and(|n| n.trim_start_matches(['#', '@']) == want)
            })
        };
        if let Some(i) = find(bsxx_format::script::VARIABLE_TABLE) {
            self.vm.variables[i] = value;
        } else if let Some(i) = find(bsxx_format::script::GLOBAL_TABLE) {
            self.vm.globals[i] = value;
        } else {
            return false;
        }
        true
    }

    /// `達成率 #var,kind`: the share of unlocked pictures (`cg`), scenes
    /// (`scene`) or costumes (`strip`) in percent goes into the variable;
    /// any other kind gives 0.
    fn rate_command(&mut self, rest: &str) {
        let rest = rest.trim_start_matches([' ', '\t', ',']);
        let (var, kind) = rest.split_once(',').unwrap_or((rest, ""));
        let (var, kind) = (var.trim(), kind.trim().to_ascii_lowercase());
        self.seen_lists();
        let value = match kind.as_str() {
            "cg" => self.cg_percent(),
            "scene" => self.scene_percent(),
            "strip" => Some(self.options.dress.seen_percent()),
            _ => None,
        };
        if !self.set_var_named(var, value.unwrap_or(0) as i32) {
            self.report(format!("達成率: no variable {var:?}"));
        }
    }

    /// A number from 0 to `n` the way the engine makes one: the C library's
    /// `rand()` over 32767, times `n`, cut down (Read).
    fn rand_upto(&mut self, n: i64) -> i32 {
        let unit = self.crt.draw() as f64 / 32767.0;
        (unit * n as f64).floor() as i32
    }

    /// `random #var, N`: the variable gets a number from 0 to N.
    fn random_command(&mut self, rest: &str) {
        let (var, n) = rest.split_once(',').unwrap_or((rest, ""));
        let var = var.trim();
        let v = self.rand_upto(parse_leading_int(n));
        if !self.set_var_named(var, v) {
            self.report(format!("random: no variable {var:?}"));
        }
    }

    /// The names `random bg` picks from (see
    /// [`crate::screens::stage::background_names`]).
    fn bg_names(&mut self) -> &[String] {
        if self.bg_list.is_none() {
            let cfg = self.game_cfg.as_ref();
            let list = crate::screens::stage::background_names(self.assets.as_mut(), cfg);
            self.bg_list = Some(list);
        }
        self.bg_list.as_deref().unwrap_or(&[])
    }

    /// `random bg`: a background picture picked from the list of
    /// `bg_names` becomes layer 0, as a picture load of kind 1 does. The
    /// pick is `rand() / 32767 * (count - 1)`, cut down (Read), so the last
    /// name only comes up on the largest draw. With no names the engine
    /// logs that there is no background and does nothing.
    fn random_bg(&mut self) {
        let count = self.bg_names().len();
        if count == 0 {
            self.report("random bg: there is no background picture");
            return;
        }
        let pick = self.rand_upto(count as i64 - 1).max(0) as usize;
        let name = self.bg_names()[pick.min(count - 1)].clone();
        self.load_layer(1, &name, 0, 0);
    }

    /// `実績解除 IDnn`: unlocks an achievement. Read: the engine looks the
    /// id up in the achievement database (`[main window] achievement db`,
    /// a brace file of entries with `name`); an entry that is not unlocked
    /// yet shows its name in the notice window and gets its flag set (the
    /// flags are the "unlock" list of `common.dat`, see docs/saves.md);
    /// one that is unlocked, or an id that is not there, does nothing.
    pub(super) fn unlock_achievement(&mut self, id: &str) {
        let id = id.trim();
        let Some(name) = self.achievement_name(id) else {
            return;
        };
        if self.achievements.iter().any(|a| a == id) {
            return;
        }
        self.achievements.push(id.to_string());
        // Read: only with the master effect switch on.
        if self.options.effects & crate::screens::config::FX_ALL != 0 {
            if let Some(n) = &mut self.notices {
                n.add(self.ui.as_ref().map(|u| u.fonts()), &name, self.now_ms);
            }
        }
        self.events.push(Event::Achievement {
            id: id.to_string(),
            name,
        });
    }

    /// Moves the notice windows on; each plays a sound when it has faded in.
    pub(super) fn notice_step(&mut self) {
        let Some(n) = &mut self.notices else { return };
        for _ in 0..n.step(self.ui.as_ref().map(|u| u.fonts()), self.now_ms) {
            self.play_sys("achievement");
        }
    }

    /// The achievement database as a tree, `None` when the game has none
    /// (`[main window] achievement db` missing or not loadable).
    fn achievement_db(&mut self) -> Option<bsxx_format::layout::Value> {
        let data = self.achievement_file()?;
        bsxx_format::layout::parse(&replace_bool_words(&data, b"1", b"0")).ok()
    }

    /// The entries of the achievement database as the scripts see them, with
    /// its truth words kept apart from numbers.
    pub(super) fn achievement_entries(&mut self) -> Vec<(String, bsxx_format::layout::Value)> {
        let quoted = |m: &str| format!("\"{m}\"").into_bytes();
        let yes = quoted(crate::lua::TRUE_MARK);
        let no = quoted(crate::lua::FALSE_MARK);
        self.achievement_file()
            .and_then(|d| bsxx_format::layout::parse(&replace_bool_words(&d, &yes, &no)).ok())
            .and_then(|root| Some(root.as_map()?.to_vec()))
            .unwrap_or_default()
    }

    fn achievement_file(&mut self) -> Option<Vec<u8>> {
        let key = self
            .game_cfg()?
            .get("main window", "achievement db")?
            .trim()
            .to_string();
        self.assets
            .script(&key)
            .or_else(|| self.assets.script(&format!("{key}.db")))
    }

    /// The BGM selector table: mode 0 name to mode 1 name, from the db
    /// named by `[main window] bgmselect db` (Read). It is a brace file
    /// with a `set` list of two-name pairs; a pair that is short or not
    /// text is skipped. Empty without the key or the file.
    pub(crate) fn bgm_select_map(&mut self) -> std::collections::HashMap<String, String> {
        let mut map = std::collections::HashMap::new();
        let Some(key) = self
            .game_cfg()
            .and_then(|c| c.get("main window", "bgmselect db"))
            .map(|k| k.trim().to_string())
        else {
            return map;
        };
        let Some(data) = self
            .assets
            .script(&key)
            .or_else(|| self.assets.script(&format!("{key}.db")))
        else {
            return map;
        };
        let Ok(root) = bsxx_format::layout::parse(&data) else {
            return map;
        };
        if let Some(bsxx_format::layout::Value::List(pairs)) = root.get("set") {
            for p in pairs {
                if let bsxx_format::layout::Value::List(p) = p {
                    if let (Some(a), Some(b)) = (
                        p.first().and_then(|v| v.as_str()),
                        p.get(1).and_then(|v| v.as_str()),
                    ) {
                        map.entry(a.to_string()).or_insert_with(|| b.to_string());
                    }
                }
            }
        }
        map
    }

    /// The name of an achievement entry, `None` when there is no such
    /// entry. A game without the database has no entries.
    fn achievement_name(&mut self, id: &str) -> Option<String> {
        let root = self.achievement_db()?;
        let entry = root.get(id)?;
        entry
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or(Some(String::new()))
    }

    /// The number of gauge rows of the extra window (0 without `desire`).
    pub(crate) fn gauge_row_count(&self) -> usize {
        self.ui.as_ref().map_or(0, |u| u.gauge_vars().len())
    }

    /// Start and target of every gauge row, for a slot file.
    pub(crate) fn gauge_row_values(&self) -> Vec<(i32, i32)> {
        self.ui
            .as_ref()
            .map(|u| u.gauge_values())
            .unwrap_or_default()
    }

    pub(crate) fn set_gauge_row_values(&mut self, rows: &[(i32, i32)]) {
        if let Some(u) = &mut self.ui {
            u.set_gauge_values(rows);
        }
    }

    /// Reads the ids of every entry of the achievement database, in file
    /// order, once at start-up. Stays `None` when the game has no database.
    pub(super) fn load_achievement_ids(&mut self) {
        self.achievement_order = self
            .achievement_db()
            .and_then(|root| Some(root.as_map()?.iter().map(|(k, _)| k.clone()).collect()));
    }

    /// Reads the data tables named by `[main window] db name`, once at
    /// start-up.
    pub(super) fn load_data_db(&mut self) {
        let Some(name) = self
            .game_cfg()
            .and_then(|c| c.get("main window", "db name"))
            .map(|n| n.trim().to_string())
        else {
            return;
        };
        let Some(list) = self.assets.script(&name) else {
            self.report(format!("data tables: no {name}"));
            return;
        };
        let assets = &mut self.assets;
        let db = bsxx_format::layout::parse(&list)
            .and_then(|l| bsxx_format::datadb::DataDb::load(&l, |n| assets.script(n)));
        match db {
            Ok(db) => self.db = db,
            Err(e) => self.report(format!("data tables: {e}")),
        }
    }

    /// The ids of the database entries in file order; `None` when the game
    /// has no achievement database.
    pub fn achievement_ids(&self) -> Option<&[String]> {
        self.achievement_order.as_deref()
    }

    /// Replaces the unlocked list with the given ids, as a loaded
    /// `common.dat` does. Ids that are not in the database are dropped.
    pub fn set_achievements(&mut self, ids: Vec<String>) {
        let known = self.achievement_order.clone().unwrap_or_default();
        self.achievements = ids.into_iter().filter(|i| known.contains(i)).collect();
    }

    /// The ids of the achievements unlocked so far, in order.
    pub fn achievements(&self) -> &[String] {
        &self.achievements
    }

    pub(super) fn cg_percent(&mut self) -> Option<u32> {
        let d = bsxx_format::cgdat::CgDat::parse(&self.assets.file("cg.dat")?).ok()?;
        Some(d.percent(&self.options.cg_seen))
    }

    pub(super) fn scene_percent(&mut self) -> Option<u32> {
        let d = bsxx_format::scenedat::SceneDat::parse(&self.assets.file("scene.dat")?).ok()?;
        Some(d.percent(&self.options.scene_seen))
    }

    /// `set scene A3`.
    fn set_scene_command(&mut self, rest: &str) {
        let (page, id, _) = parse_ref(rest.trim_start());
        match &mut self.chart {
            Some(c) => c.set_scene(page, id),
            None => self.report("set scene: the game has no chart db"),
        }
    }

    /// `get scene A3,#var`.
    fn get_scene_command(&mut self, rest: &str) {
        let (page, id, after) = parse_ref(rest.trim_start());
        let var = after.trim_start_matches([' ', '\t', ',']).trim();
        let value = self.chart.as_ref().map_or(0, |c| c.flag(page, id));
        if !self.set_var_named(var, i32::from(value)) {
            self.report(format!("get scene: no variable {var:?}"));
        }
    }

    /// What the engine does besides the VM when the game goes back to the
    /// start: the sound stops, the screen and the layers are emptied, the
    /// windows are put away, the flags and the chart start over.
    pub(super) fn reset_engine(&mut self) {
        self.clear_scene();
        self.windows = [false; 4];
        self.skip = false;
        self.auto = false;
        // Read: the extra window's animation ends (the rows take their
        // targets).
        if let Some(ui) = &mut self.ui {
            ui.gauge_finish();
        }
        self.view = View::default();
        self.lua.windows.hide_all();
        if let Some(h) = &mut self.lua.host {
            h.state.sys_button = true;
        }
        self.db.reset_private();
        if let Some(side) = &mut self.sound {
            side.sound.reset();
        }
        if let Some(c) = &mut self.chart {
            c.reset();
        }
        self.display = Canvas::new(self.config.width, self.config.height);
        self.committed.clear();
        self.committed_ids.clear();
        self.events.push(Event::Reset);
    }

    /// The label `title` and the fade that ends a reset. A game without the
    /// label stays at `boot` (the original stops with an error).
    pub(super) fn go_to_title(&mut self) {
        match self.vm.jump_to_label(crate::screens::title::LABEL_TITLE) {
            Ok(()) => self.commit(TITLE_FADE.0, TITLE_FADE.1, None),
            Err(e) => self.report(format!("reset: {e}")),
        }
    }
}

/// The leading decimal number of a text (`strtol`: blanks, a sign, digits;
/// 0 when there are none).
fn parse_leading_int(s: &str) -> i64 {
    let s = s.trim_start();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    let v = digits.parse::<i64>().unwrap_or(0);
    if neg {
        -v
    } else {
        v
    }
}

/// The databases write truth values as the bare words `TRUE` and `FALSE`,
/// which the brace reader does not know: outside of quotes they become
/// `yes` and `no`.
fn replace_bool_words(data: &[u8], yes: &[u8], no: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut quote = None;
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        match quote {
            Some(q) => {
                out.push(c);
                if c == b'\\' && i + 1 < data.len() {
                    i += 1;
                    out.push(data[i]);
                } else if c == q {
                    quote = None;
                }
            }
            None if c == b'"' || c == b'\'' => {
                quote = Some(c);
                out.push(c);
            }
            None => {
                let word = |w: &[u8]| {
                    data[i..].len() >= w.len()
                        && data[i..i + w.len()].eq_ignore_ascii_case(w)
                        && !data
                            .get(i + w.len())
                            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                        && (i == 0 || !(data[i - 1].is_ascii_alphanumeric() || data[i - 1] == b'_'))
                };
                if word(b"true") {
                    out.extend_from_slice(yes);
                    i += 4;
                    continue;
                }
                if word(b"false") {
                    out.extend_from_slice(no);
                    i += 5;
                    continue;
                }
                out.push(c);
            }
        }
        i += 1;
    }
    out
}

/// The entries of a camera table (see `load_camera_db`).
fn parse_camera_db(root: &bsxx_format::layout::Value) -> BTreeMap<String, (i32, i32)> {
    use bsxx_format::layout::Value;
    let num = |v: &Value| match v {
        Value::Int(i) => Some(*i as i32),
        Value::Float(f) => Some(*f as i32),
        Value::Str(s) => s.trim().parse::<f64>().ok().map(|f| f as i32),
        _ => None,
    };
    let mut out = BTreeMap::new();
    for (name, v) in root.as_map().unwrap_or_default() {
        let Some([x, y, ..]) = v.as_list() else {
            continue;
        };
        let (x, y) = (num(x).unwrap_or(0), num(y).unwrap_or(0));
        if x != 0 || y != 0 {
            out.entry(name.clone()).or_insert((x, y));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_integers_follow_strtol() {
        assert_eq!(parse_leading_int(" 12x"), 12);
        assert_eq!(parse_leading_int("-3"), -3);
        assert_eq!(parse_leading_int(""), 0);
        assert_eq!(parse_leading_int("x"), 0);
    }

    #[test]
    fn camera_entries_drop_the_origin_and_cut_numbers() {
        let v = bsxx_format::layout::parse(
            b"{ a: [10, -20], b: [0, 0], c: [\"7\", 2.9], d: 5, a2: [1] }",
        )
        .unwrap();
        let m = parse_camera_db(&v);
        assert_eq!(m.get("a"), Some(&(10, -20)));
        assert_eq!(m.get("b"), None);
        assert_eq!(m.get("c"), Some(&(7, 2)));
        assert_eq!(m.len(), 2);
    }
}
