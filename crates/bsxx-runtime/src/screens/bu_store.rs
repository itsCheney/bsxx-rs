//! The data store of the museum's bu mode: slots that keep an arrangement
//! of the editor, as the files `buex_ds%02d.dat` in the save folder.
//!
//! This module holds what the screen needs apart from the editor itself:
//! the pictures of the layout, the slot files and the list of slots set for
//! the image output. The file format is `bsxx_format::budata`.

use super::button::Strip;
use super::cg::{layout_strip, Placed};
use super::ScreenCtx;
use crate::picture::{load_picture, Part, Picture, BLEND_ALPHA};
use bsxx_format::budata::BuStore;
use bsxx_format::layout::Value;
use std::path::Path;

/// How many slots may be set for the image output.
pub const OUTPUT_SLOTS: usize = 4;
/// Commands of the slot menu: replace, load, set for output.
pub const COMMANDS: usize = 3;

/// The pictures and places of the screen (Read: the keys of `data_store`).
pub struct StoreUi {
    pub base: Option<Picture>,
    /// The frame of the slot menu and its three command strips.
    pub menu_base: Option<Picture>,
    pub commands: Vec<Strip>,
    pub output: Option<Placed<Strip>>,
    pub clear: Option<Placed<Strip>>,
    pub thumb_pos: Vec<(i32, i32)>,
    pub slot_pos: Vec<(i32, i32)>,
}

fn points(v: Option<&Value>) -> Vec<(i32, i32)> {
    v.and_then(Value::as_list)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_point)
                .map(|p| (p.0 as i32, p.1 as i32))
                .collect()
        })
        .unwrap_or_default()
}

impl StoreUi {
    pub fn load(ctx: &mut ScreenCtx, root: &Value) -> StoreUi {
        let (w, h) = ctx.size;
        let pic = |ctx: &mut ScreenCtx, path: &str| {
            let n = root.get(path)?.as_str()?;
            load_picture(ctx.assets, n, w, h)
        };
        let cmd = |ctx: &mut ScreenCtx, key: &str| -> Option<Strip> {
            let v = root.get(&format!("data_store.edit_command.{key}"))?;
            let frames = v.get("max_state").and_then(|f| f.as_i64()).unwrap_or(1);
            let p = load_picture(ctx.assets, v.get("name")?.as_str()?, w, h)?;
            Strip::split(&p, frames.max(1) as usize)
        };
        let menu_base = root
            .get("data_store.edit_command.base.name")
            .and_then(Value::as_str)
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        StoreUi {
            base: pic(ctx, "data_store.base"),
            menu_base,
            commands: ["save", "load", "toslot"]
                .iter()
                .filter_map(|k| cmd(ctx, k))
                .collect(),
            output: root
                .get("data_store.edit_command.output")
                .and_then(|n| layout_strip(ctx, n)),
            clear: root
                .get("data_store.edit_command.clear")
                .and_then(|n| layout_strip(ctx, n)),
            thumb_pos: points(root.get("data_store.thumb_pos")),
            slot_pos: points(root.get("data_store.slot_pos")),
        }
    }
}

/// A used slot: what the file holds and its thumbnail ready to draw.
pub struct Slot {
    pub data: BuStore,
    pub thumb: Part,
}

pub fn file_name(slot: usize) -> String {
    format!("buex_ds{slot:02}.dat")
}

/// A thumbnail of the file (bottom-up BGRA) as a top-down picture part.
pub fn thumb_part(raw: &[u8], size: (u32, u32)) -> Part {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        let src = raw.get((h - 1 - y) * w * 4..).unwrap_or(&[]);
        for (d, s) in rgba[y * w * 4..][..w * 4]
            .chunks_exact_mut(4)
            .zip(src.chunks_exact(4))
        {
            d.copy_from_slice(&[s[2], s[1], s[0], 255]);
        }
    }
    Part {
        x: 0,
        y: 0,
        width: size.0,
        height: size.1,
        rgba,
        blend: BLEND_ALPHA,
        opacity: 255,
    }
}

impl Slot {
    pub fn new(data: BuStore, size: (u32, u32)) -> Slot {
        let thumb = thumb_part(&data.thumbnail, size);
        Slot { data, thumb }
    }
}

/// Reads the slot files of a folder; a missing or damaged file is an empty
/// slot.
pub fn read_all(dir: Option<&Path>, count: usize, size: (u32, u32)) -> Vec<Option<Slot>> {
    let len = size.0 as usize * size.1 as usize * 4;
    (0..count)
        .map(|i| {
            let bytes = std::fs::read(dir?.join(file_name(i))).ok()?;
            let data = BuStore::parse(&bytes, len).ok()?;
            Some(Slot::new(data, size))
        })
        .collect()
}

/// Writes one slot file.
pub fn write(dir: &Path, slot: usize, data: &BuStore) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(file_name(slot)), data.to_bytes())
}

/// Where the slot menu opens for a slot: just under the slot's thumbnail,
/// moved back inside the screen (Read for the place; the margin is open: docs/guesses.md).
pub fn menu_place(
    slot: (i32, i32),
    thumb_h: u32,
    menu: (u32, u32),
    screen: (u32, u32),
) -> (i32, i32) {
    let x = slot
        .0
        .clamp(0, (screen.0 as i32 - menu.0 as i32 - 1).max(0));
    let y = (slot.1 + thumb_h as i32).clamp(0, (screen.1 as i32 - menu.1 as i32 - 1).max(0));
    (x, y)
}
