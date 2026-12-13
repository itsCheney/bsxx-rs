//! Names and arguments of the engine opcodes, for logs and traces.
//!
//! Read from the engine of 侵蝕 (see `docs/vm.md`); the names are ours.

/// How one stack argument is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    Int,
    /// String constant index.
    Str,
    /// A string, or a negative number meaning "all".
    StrOrStop,
}

use Arg::*;

/// Name and stack arguments of engine opcode `op`, if it is one.
pub fn engine_opcode(op: u8) -> Option<(&'static str, &'static [Arg])> {
    Some(match op {
        0x1E => ("image_load", &[Str, Int]),
        0x1F => ("image_load_ex", &[Str, Int, Int, Int]),
        0x20 => ("layer_swap", &[Int, Int]),
        0x21 => ("image_replace", &[Int, Str]),
        0x22 => ("layer_show", &[Int, Int]),
        // Mode 6 takes a string third; see `docs/vm.md`.
        0x23 => ("layer_action", &[Int, Int]),
        0x24 => ("screen_effect", &[Int, Int, Int]),
        0x25 => ("cg_seen", &[Str]),
        0x26 => ("window_show", &[Int, Int]),
        0x27 => ("commit", &[Int, Int]),
        0x28 => ("commit_rule", &[Int, Int, Str]),
        0x29 => ("action_stop", &[Int]),
        0x2A => ("view", &[Int, Int, Int, Int]),
        0x2B => ("flash", &[Int, Int, Int, Int]),
        0x2C => ("bgm_play", &[Int, Str]),
        0x2D => ("bgm_stop", &[Int]),
        0x2E => ("loop_se_start", &[Str]),
        0x2F => ("loop_se_stop", &[StrOrStop]),
        0x30 => ("loop_voice_start", &[Str]),
        0x31 => ("loop_voice_stop", &[StrOrStop]),
        0x32 => ("sound_play", &[Str, Int]),
        0x34 => ("select", &[]),
        0x35 => ("wait", &[Int, Int]),
        0x36 => ("scene_mark", &[]),
        0x37 => ("system", &[Str]),
        0x39 => ("image_change", &[Int, Str, Int, Int, Int]),
        0x3E => ("preload_voice", &[]),
        0x3F => ("attach", &[Int, Str]),
        0x40 => ("system2", &[Str]),
        0x41 => ("lua", &[Str]),
        _ => return None,
    })
}
