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

    /// The commands that only the old builds have. Returns whether `cmd`
    /// was one of them.
    pub(super) fn old_command(&mut self, cmd: &str) -> bool {
        let cmd = cmd.trim();
        let lower = cmd.to_ascii_lowercase();
        if lower == "auto save" {
            self.auto_save_command();
            return true;
        }
        if lower == "op" || lower == "staffroll" {
            self.movie(&lower);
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

    /// `system "auto save"`: the screen as it will be shown goes into slot 0.
    /// Read: the engine does nothing while a scene replay of the museum runs
    /// (the replay sets bit 3 of its flag word, the end clears it).
    fn auto_save_command(&mut self) {
        if self.replay.is_none() {
            self.auto_save();
        }
    }

    /// A movie has no player here: the script waits for `Options::movie_ms`
    /// (0: no wait) and the event is logged. Skipping plays no movie, and
    /// a click or a key stops it (Read).
    fn movie(&mut self, name: &str) {
        if self.skip {
            return;
        }
        self.events.push(Event::System(format!("movie {name}")));
        let ms = self.options.movie_ms;
        if ms > 0 {
            self.wait = Wait::Movie(self.now_ms + ms);
        }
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
        self.sync_museum_flags();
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

    pub(super) fn cg_percent(&mut self) -> Option<u32> {
        let d = bsxx_format::cgdat::CgDat::parse(&self.assets.file("cg.dat")?).ok()?;
        let seen =
            crate::screens::cg::merged_seen(&d, &self.options.cg_seen, &self.options.cg_seen_names);
        Some(d.percent(&seen))
    }

    pub(super) fn scene_percent(&mut self) -> Option<u32> {
        let d = bsxx_format::scenedat::SceneDat::parse(&self.assets.file("scene.dat")?).ok()?;
        let seen = crate::screens::scene::merged_seen(
            &d,
            &self.options.scene_seen,
            &self.options.scene_seen_names,
        );
        Some(d.percent(&seen))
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
        self.view = View::default();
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
