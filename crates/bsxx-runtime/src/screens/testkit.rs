//! Helpers for the screen tests: small scripts built in code and a rig that
//! owns what a `ScreenCtx` borrows.

use super::ScreenCtx;
use crate::clock::SplitMix64;
use crate::picture::{MemAssets, Part, Picture, BLEND_ALPHA};
use crate::session::{Config, Options};
use bsxx_format::cfg::Config as GameCfg;
use bsxx_format::script::Script;
use bsxx_vm::Vm;

/// One message of a test script.
pub struct Msg {
    pub text: &'static str,
    pub name: Option<&'static str>,
    pub voices: Vec<&'static str>,
}

pub fn msg(text: &'static str) -> Msg {
    Msg {
        text,
        name: None,
        voices: Vec::new(),
    }
}

pub fn spoken(text: &'static str, name: &'static str, voice: &'static str) -> Msg {
    Msg {
        text,
        name: Some(name),
        voices: vec![voice],
    }
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(|u| u.to_le_bytes())
        .collect()
}

/// A script with these messages one after another and then a quit, and
/// the `@` variables named in `globals`.
pub fn script(msgs: &[Msg], globals: &[&str]) -> Script {
    script_with(msgs, globals, &[])
}

/// Like [`script`], with header entries `(register id, kind, index)`.
pub fn script_with(msgs: &[Msg], globals: &[&str], regs: &[(u16, u16, u32)]) -> Script {
    let (mut texts, mut names, mut consts) = (Vec::new(), Vec::<String>::new(), Vec::new());
    let mut code = vec![0x38, 0, 0, 0, 0];
    for m in msgs {
        texts.push(m.text.to_string());
        let t = texts.len() as u32 - 1;
        let kind = if !m.voices.is_empty() {
            2u8
        } else {
            u8::from(m.name.is_some())
        };
        code.extend([0x1D, kind]);
        code.extend(t.to_le_bytes());
        if kind >= 1 {
            let n: i32 = match m.name {
                Some(n) => {
                    let i = names.iter().position(|x| x == n).unwrap_or_else(|| {
                        names.push(n.to_string());
                        names.len() - 1
                    });
                    i as i32
                }
                None => -1,
            };
            code.extend(n.to_le_bytes());
        }
        if kind == 2 {
            code.extend((m.voices.len() as u32).to_le_bytes());
            for v in &m.voices {
                consts.push(v.to_string());
                code.extend((consts.len() as u32 - 1).to_le_bytes());
            }
        }
    }
    code.push(0x01);
    let mut out = vec![0u8; 0xA8];
    out[..16].copy_from_slice(b"BSXScript 3.3\0\0\0");
    let set = |out: &mut Vec<u8>, at: usize, v: usize| {
        out[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes())
    };
    set(&mut out, 0x10, 64);
    set(&mut out, 0x14, 3);
    set(&mut out, 0x1C, globals.len());
    set(&mut out, 0x20, 4);
    set(&mut out, 0x28, regs.len());
    for &(id, kind, index) in regs {
        out.extend((u32::from(id) | u32::from(kind) << 16).to_le_bytes());
        out.extend(index.to_le_bytes());
    }
    let code_at = out.len();
    out.extend_from_slice(&code);
    set(&mut out, 0x2C, code_at);
    set(&mut out, 0x30, code.len());
    let table = |out: &mut Vec<u8>, n: usize, items: &[String], label_at: Option<u32>| {
        let (mut list, mut block) = (Vec::new(), Vec::new());
        for s in items {
            if let Some(at) = label_at {
                list.extend(at.to_le_bytes());
            }
            list.extend(((block.len() / 2) as u32).to_le_bytes());
            block.extend(utf16z(s));
        }
        let hdr = 0x38 + 0x10 * n;
        let at = out.len();
        set(out, hdr, at);
        set(out, hdr + 4, list.len());
        out.extend_from_slice(&list);
        let at = out.len();
        set(out, hdr + 8, at);
        set(out, hdr + 12, block.len());
        out.extend_from_slice(&block);
    };
    table(&mut out, 0, &["boot".to_string()], Some(0));
    for n in 1..7 {
        let items: Vec<String> = match n {
            1 => consts.clone(),
            2 => globals.iter().map(|s| s.to_string()).collect(),
            5 => names.clone(),
            6 => texts.clone(),
            _ => Vec::new(),
        };
        table(&mut out, n, &items, None);
    }
    Script::parse(out).unwrap()
}

/// A VM that has run `msgs` to the end: the message ring holds them all.
pub fn vm_after(msgs: &[Msg], globals: &[&str]) -> Vm {
    vm_after_with(msgs, globals, &[])
}

/// [`vm_after`] for a script with header entries.
pub fn vm_after_with(msgs: &[Msg], globals: &[&str], regs: &[(u16, u16, u32)]) -> Vm {
    let mut vm = Vm::new(script_with(msgs, globals, regs)).unwrap();
    while let Ok(f) = vm.fetch() {
        if matches!(f, bsxx_vm::Fetched::Quit) {
            break;
        }
    }
    vm
}

/// A plain picture.
pub fn pic_solid(w: u32, h: u32, rgba: [u8; 4]) -> Picture {
    Picture::solid(w, h, rgba)
}

/// A picture of `frames` stacked frames, each filled with its own colour
/// (the first value of each is its index times 10).
pub fn strip_pic(w: u32, fh: u32, frames: u32) -> Picture {
    let mut rgba = Vec::new();
    for f in 0..frames {
        rgba.extend([(f * 10) as u8, 0, 0, 255].repeat((w * fh) as usize));
    }
    Picture {
        width: w,
        height: fh * frames,
        parts: vec![Part {
            x: 0,
            y: 0,
            width: w,
            height: fh * frames,
            rgba,
            blend: BLEND_ALPHA,
            opacity: 255,
        }],
    }
}

/// What a `ScreenCtx` borrows.
pub struct Rig {
    pub assets: MemAssets,
    pub options: Options,
    pub rng: SplitMix64,
    pub vm: Vm,
    pub cfg: Option<GameCfg>,
    pub size: (u32, u32),
}

impl Rig {
    pub fn new(vm: Vm, cfg_text: &str, size: (u32, u32)) -> Rig {
        Rig {
            assets: MemAssets::default(),
            options: Options::from_config(&Config::default()),
            rng: SplitMix64::new(1),
            vm,
            cfg: Some(GameCfg::parse(cfg_text.as_bytes()).unwrap()),
            size,
        }
    }

    pub fn ctx(&mut self) -> ScreenCtx<'_> {
        ScreenCtx::new(
            0,
            self.size,
            &mut self.assets,
            self.cfg.as_ref(),
            None,
            None,
            &mut self.options,
            &mut self.rng,
            &mut self.vm,
        )
    }
}
