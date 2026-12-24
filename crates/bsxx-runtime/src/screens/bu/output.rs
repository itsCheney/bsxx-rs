//! The image output of the data store: the arrangements of the output places
//! as panels of one JPEG file.

use super::super::dialog::Confirm;
use super::{BuRoom, ScreenCtx};
use crate::compose::{blit, Canvas};
use std::path::PathBuf;

/// The JPEG quality (Read).
const QUALITY: u8 = 80;

/// Where panel `i` of `n` goes, and the size of the whole picture, in
/// screens. One to three panels stand under each other; four make a two by
/// two sheet read from the top right down, then the left column (Read).
fn layout(n: usize, i: usize) -> ((u32, u32), (u32, u32)) {
    if n < 4 {
        ((0, i as u32), (1, n as u32))
    } else {
        ((u32::from(i < 2), i as u32 % 2), (2, 2))
    }
}

impl BuRoom {
    /// The picture of the output places; `None` when none holds anything.
    pub(super) fn panels(&mut self, ctx: &mut ScreenCtx) -> Option<Canvas> {
        let slots: Vec<_> = self
            .store
            .output
            .iter()
            .filter_map(|&i| self.store.slots.get(i)?.as_ref().map(|s| s.data.clone()))
            .collect();
        let n = slots.len();
        if n == 0 {
            return None;
        }
        let (w, h) = self.size;
        let (_, (cols, rows)) = layout(n, 0);
        let mut out = Canvas::new(w * cols, h * rows);
        let kept = self.capture(ctx);
        let selected = self.place.selected;
        for (i, data) in slots.iter().enumerate() {
            self.apply(ctx, data);
            let scene = self.scene(ctx.ui, ctx.options.effects, ctx.options.window_color);
            let ((px, py), _) = layout(n, i);
            let (x, y) = ((px * w) as usize, (py * h) as usize);
            for row in 0..h as usize {
                let from = row * w as usize * 4;
                let to = ((y + row) * out.width as usize + x) * 4;
                out.rgba[to..to + w as usize * 4]
                    .copy_from_slice(&scene.rgba[from..from + w as usize * 4]);
            }
        }
        self.apply(ctx, &kept);
        self.place.selected = selected;
        if let (4, Some(k)) = (n, &self.store.komaban) {
            blit(&mut out, k, 0, 0, 255);
        }
        Some(out)
    }

    /// Writes the output picture into the save folder and says where.
    pub(super) fn write_image(&mut self, ctx: &mut ScreenCtx) {
        let Some(picture) = self.panels(ctx) else {
            return;
        };
        let message = match save(ctx, &picture) {
            Ok(path) => format!("保存しました:\n{}", path.display()),
            Err(e) => {
                ctx.report(format!("museum bu: cannot write the picture: {e}"));
                "スナップショットが保存できませんでした。".to_string()
            }
        };
        ctx.push(Box::new(Confirm::notice(&message, self.size)));
    }
}

fn save(ctx: &ScreenCtx, picture: &Canvas) -> Result<PathBuf, String> {
    let dir = ctx.options.save_dir.clone().ok_or("no save folder")?;
    let (date, time) = crate::saves::clock_text(ctx.options.save_time, ctx.options.utc_offset);
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let name = format!("buex{}_{}.jpg", &digits(&date)[2..], digits(&time));
    let rgb: Vec<u8> = picture
        .rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let size = |v: u32| u16::try_from(v).map_err(|_| "picture too large".to_string());
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, QUALITY)
        .encode(
            &rgb,
            size(picture.width)?,
            size(picture.height)?,
            jpeg_encoder::ColorType::Rgb,
        )
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}
