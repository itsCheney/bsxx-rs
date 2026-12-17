//! The museum's BGM room: twenty tracks to play, with play, stop, previous
//! and next buttons and a volume slider.
//!
//! The rows are pictures with the title baked in; each names the BGM to play
//! (`trackNN name`). Every row is always playable.

use super::button::Strip;
use super::cg::{inside, strip_entry, Placed};
use super::config::push_volumes;
use super::museum::Room;
use super::{DrawCtx, ScreenCtx};
use crate::compose::Canvas;

pub const HIT_PLAY: u32 = 0x40;
pub const HIT_STOP: u32 = 0x41;
pub const HIT_NEXT: u32 = 0x42;
pub const HIT_PREV: u32 = 0x43;
pub const HIT_MAX: u32 = 0x44;
pub const HIT_MIN: u32 = 0x45;
pub const HIT_BAR: u32 = 0x46;

/// Fade of a stopped track, in tenths of a second (Read: 1.0 s).
const FADE: i32 = 10;
/// Fade of a started track while another one plays (Read: 0.5 s; with
/// nothing playing there is no fade).
const FADE_SWITCH: i32 = 5;

pub struct BgmRoom {
    /// The tracks: row picture (normal, hover, current) and the BGM name.
    tracks: Vec<(Placed<Strip>, String)>,
    play: Option<Placed<Strip>>,
    stop: Option<Placed<Strip>>,
    prev: Option<Placed<Strip>>,
    next: Option<Placed<Strip>>,
    max: Option<Placed<Strip>>,
    min: Option<Placed<Strip>>,
    bar: Option<Placed<Strip>>,
}

impl BgmRoom {
    /// `None` when the game has no `[museum phase - bgm]`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<BgmRoom> {
        let sec = ctx.cfg?.section("museum phase - bgm")?;
        let tracks = (1..)
            .map_while(|n| {
                let p = strip_entry(ctx, sec, &format!("track{n:02}"))?;
                let name = sec
                    .get(&format!("track{n:02} name"))
                    .map_or_else(|| format!("bgm{n:02}"), str::to_string);
                Some((p, name))
            })
            .collect();
        Some(BgmRoom {
            tracks,
            play: strip_entry(ctx, sec, "play icon"),
            stop: strip_entry(ctx, sec, "stop icon"),
            prev: strip_entry(ctx, sec, "prev icon"),
            next: strip_entry(ctx, sec, "next icon"),
            max: strip_entry(ctx, sec, "max button"),
            min: strip_entry(ctx, sec, "min button"),
            bar: strip_entry(ctx, sec, "volume"),
        })
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Starts a track (wrapping the number) and makes it the current one.
    fn play_track(&mut self, ctx: &mut ScreenCtx, n: usize) {
        if self.tracks.is_empty() {
            return;
        }
        let n = n % self.tracks.len();
        ctx.options.museum.track = Some(n);
        let fade = if ctx.options.museum.playing {
            FADE_SWITCH
        } else {
            0
        };
        ctx.options.museum.playing = true;
        if let Some(s) = ctx.sound.as_mut() {
            s.bgm_play_direct(fade, &self.tracks[n].1);
        }
    }

    fn step(&mut self, ctx: &mut ScreenCtx, forward: bool) {
        let n = self.tracks.len();
        let at = match (ctx.options.museum.track, forward) {
            (Some(t), true) => t + 1,
            (Some(t), false) => t + n - 1,
            (None, true) => 0,
            (None, false) => n.saturating_sub(1),
        };
        self.play_track(ctx, at);
    }

    fn set_volume(&mut self, ctx: &mut ScreenCtx, v: f32) {
        ctx.options.bgm_volume = v.clamp(0.0, 1.0);
        if let Some(s) = ctx.sound.as_mut() {
            push_volumes(ctx.options, s);
        }
    }

    fn bar_value(&self, x: i32) -> Option<f32> {
        let b = self.bar.as_ref()?;
        Some(((x - b.x) as f32 / b.item.width.max(1) as f32).clamp(0.0, 1.0))
    }

    fn stop_now(&mut self, ctx: &mut ScreenCtx) {
        ctx.options.museum.playing = false;
        if let Some(s) = ctx.sound.as_mut() {
            s.bgm_stop(FADE);
        }
    }
}

impl Room for BgmRoom {
    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        let on = |p: &Option<Placed<Strip>>| {
            p.as_ref()
                .is_some_and(|p| inside(x, y, p.x, p.y, p.item.width, p.item.height))
        };
        for (id, p) in [
            (HIT_PLAY, &self.play),
            (HIT_STOP, &self.stop),
            (HIT_NEXT, &self.next),
            (HIT_PREV, &self.prev),
            (HIT_MAX, &self.max),
            (HIT_MIN, &self.min),
            (HIT_BAR, &self.bar),
        ] {
            if on(p) {
                return Some(id);
            }
        }
        self.tracks
            .iter()
            .position(|(p, _)| inside(x, y, p.x, p.y, p.item.width, p.item.height))
            .map(|i| i as u32)
    }

    fn click(&mut self, ctx: &mut ScreenCtx, id: u32) {
        match id {
            HIT_PLAY => {
                let at = ctx.options.museum.track.unwrap_or(0);
                self.play_track(ctx, at);
            }
            HIT_STOP => self.stop_now(ctx),
            HIT_NEXT => self.step(ctx, true),
            HIT_PREV => self.step(ctx, false),
            HIT_MAX => self.set_volume(ctx, 1.0),
            HIT_MIN => self.set_volume(ctx, 0.0),
            // The slider is set while the pointer is down.
            HIT_BAR => {}
            n if (n as usize) < self.tracks.len() => self.play_track(ctx, n as usize),
            _ => {}
        }
    }

    fn press(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> bool {
        if self.hit(x, y) != Some(HIT_BAR) {
            return false;
        }
        if let Some(v) = self.bar_value(x) {
            self.set_volume(ctx, v);
        }
        true
    }

    fn drag(&mut self, ctx: &mut ScreenCtx, x: i32, _y: i32) {
        if let Some(v) = self.bar_value(x) {
            self.set_volume(ctx, v);
        }
    }

    fn leave(&mut self, ctx: &mut ScreenCtx) {
        // Leaving stops the music (Read).
        if ctx.options.museum.playing {
            self.stop_now(ctx);
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        let mem = &ctx.options.museum;
        for (i, (p, _)) in self.tracks.iter().enumerate() {
            let frame = if mem.track == Some(i) {
                2
            } else {
                usize::from(hover == Some(i as u32))
            };
            p.item.draw(canvas, p.x, p.y, frame, 255);
        }
        let icon = |canvas: &mut Canvas, p: &Option<Placed<Strip>>, id: u32, on: bool| {
            if let Some(p) = p {
                let frame = if on {
                    2
                } else {
                    usize::from(hover == Some(id))
                };
                p.item.draw(canvas, p.x, p.y, frame, 255);
            }
        };
        icon(canvas, &self.play, HIT_PLAY, mem.playing);
        icon(canvas, &self.stop, HIT_STOP, false);
        icon(canvas, &self.prev, HIT_PREV, false);
        icon(canvas, &self.next, HIT_NEXT, false);
        icon(canvas, &self.max, HIT_MAX, false);
        icon(canvas, &self.min, HIT_MIN, false);
        if let Some(b) = &self.bar {
            // The bar picture is cut at the volume.
            let cols = (ctx.options.bgm_volume.clamp(0.0, 1.0) * b.item.width as f32).round();
            b.item.draw_clipped(canvas, b.x, b.y, 0, cols as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};
    use crate::screens::ScreenCtx;

    fn rig() -> Rig {
        let cfg = "[museum phase - bgm]\n\
            track01 = t, 3, 0, 0+10*0\ntrack01 name = song_a\n\
            track02 = t, 3, 0, 0+10*1\ntrack02 name = song_b\n\
            track03 = t, 3, 0, 0+10*2\n\
            play icon = p, 3, 50, 0\nstop icon = s, 2, 50, 10\n\
            prev icon = pr, 2, 50, 20\nnext icon = n, 2, 50, 30\n\
            max button = mx, 2, 50, 40\nmin button = mn, 2, 50, 50\n\
            volume = bar, 1, 0, 60\n";
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), cfg, (100, 80));
        for (n, f) in [
            ("t", 3),
            ("p", 3),
            ("s", 2),
            ("pr", 2),
            ("n", 2),
            ("mx", 2),
            ("mn", 2),
            ("bar", 1),
        ] {
            r.assets.add(n, strip_pic(10, 8, f));
        }
        r.assets.add("bar", strip_pic(40, 5, 1));
        r
    }

    fn click(room: &mut BgmRoom, ctx: &mut ScreenCtx, x: i32, y: i32) {
        let id = room.hit(x, y).expect("a hit");
        room.click(ctx, id);
    }

    #[test]
    fn rows_play_and_next_and_prev_wrap() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BgmRoom::open(&mut ctx).unwrap();
        assert_eq!(room.track_count(), 3);
        assert_eq!(room.hit(5, 12), Some(1));
        click(&mut room, &mut ctx, 5, 12);
        assert_eq!(ctx.options.museum.track, Some(1));
        assert!(ctx.options.museum.playing);
        // The third track has no name key: the default is bgm03.
        assert_eq!(room.tracks[2].1, "bgm03");
        click(&mut room, &mut ctx, 55, 32);
        assert_eq!(ctx.options.museum.track, Some(2));
        click(&mut room, &mut ctx, 55, 32);
        assert_eq!(ctx.options.museum.track, Some(0));
        click(&mut room, &mut ctx, 55, 22);
        assert_eq!(ctx.options.museum.track, Some(2));
        click(&mut room, &mut ctx, 55, 12);
        assert!(!ctx.options.museum.playing);
        // Play starts the current track again.
        click(&mut room, &mut ctx, 55, 2);
        assert!(ctx.options.museum.playing);
    }

    #[test]
    fn the_slider_and_the_end_buttons_set_the_volume() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BgmRoom::open(&mut ctx).unwrap();
        assert!(room.press(&mut ctx, 10, 62));
        assert!((ctx.options.bgm_volume - 0.25).abs() < 1e-6);
        room.drag(&mut ctx, 100, 62);
        assert_eq!(ctx.options.bgm_volume, 1.0);
        click(&mut room, &mut ctx, 55, 52);
        assert_eq!(ctx.options.bgm_volume, 0.0);
        click(&mut room, &mut ctx, 55, 42);
        assert_eq!(ctx.options.bgm_volume, 1.0);
        // A press elsewhere does not hold the pointer.
        assert!(!room.press(&mut ctx, 5, 5));
    }
}
