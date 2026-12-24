//! What the effect switches show and hide: the extra pictures a layer
//! picture may have, and the layer kinds that need a switch.
//!
//! Next to a picture the archives can hold one with the name plus the
//! `hair suffix` of `bsxx.cfg`, which is drawn over it while the under hair
//! switch is on, and one with the `ahe suffix`, which takes its place while
//! that switch is on (and may have an overlay of its own, with both
//! suffixes). One with an `m` added is a coarse grey mask that only the
//! thumbnail of a save slot gets: it is added to the colours there.

use crate::picture::{Assets, Picture};
use crate::screens::config::{
    FX_AHE, FX_ALL, FX_CUTIN, FX_CUTIN_ANIME, FX_JERK, FX_STEAM, FX_UNDER_HAIR,
};
use bsxx_format::cfg::Config;
use std::rc::Rc;

/// Not a switch of the game: asks the compositor to add the masks.
pub const FX_MASKS: u32 = 1 << 31;

/// The layer kinds of the overlays.
pub const KIND_CUTIN: u32 = 0xB;
pub const KIND_STEAM: u32 = 0x10;
pub const KIND_CUTIN_STEAM: u32 = 0x11;
pub const KIND_JERK: u32 = 0x12;

/// Whether a layer of this kind is a parts object, which can run a script.
pub fn is_parts(kind: u32) -> bool {
    matches!(
        kind,
        2 | KIND_CUTIN | KIND_STEAM | KIND_CUTIN_STEAM | KIND_JERK
    )
}

/// The extra pictures of one picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Variants {
    pub hair: Option<Rc<Picture>>,
    pub ahe: Option<Rc<Picture>>,
    pub ahe_hair: Option<Rc<Picture>>,
    pub mask: Option<Rc<Picture>>,
    pub ahe_mask: Option<Rc<Picture>>,
}

impl Variants {
    /// Looks the extra pictures of `name` up. Read: plain pictures and
    /// parts objects have them, buttons do not; character pictures put
    /// theirs together in their own way.
    pub fn load(
        assets: &mut dyn Assets,
        cfg: Option<&Config>,
        kind: u32,
        name: &str,
    ) -> Option<Rc<Variants>> {
        let plain = is_parts(kind) || matches!(kind, 1 | 0x81 | 0xF);
        if !plain && kind != 3 {
            return None;
        }
        let suffix = |k: &str| {
            let v = cfg?.get("main window", k)?;
            (plain && !v.is_empty()).then_some(v)
        };
        let (hair, ahe) = (suffix("hair suffix"), suffix("ahe suffix"));
        let mut find = |s: Option<String>| Some(Rc::new(assets.picture(&format!("{name}{}", s?))?));
        let v = Variants {
            hair: find(hair.map(String::from)),
            ahe: find(ahe.map(String::from)),
            ahe_hair: find(hair.and_then(|h| Some(format!("{h}{}", ahe?)))),
            mask: find(Some("m".into())),
            ahe_mask: find(ahe.map(|a| format!("{a}m"))),
        };
        (v != Variants::default()).then(|| Rc::new(v))
    }

    /// The picture that takes the place of the layer's own.
    pub fn instead(&self, fx: u32) -> Option<&Picture> {
        self.ahe.as_deref().filter(|_| fx & FX_AHE != 0)
    }

    /// The picture drawn over it.
    pub fn over(&self, fx: u32) -> Option<&Picture> {
        if fx & FX_UNDER_HAIR == 0 {
            return None;
        }
        self.ahe_hair
            .as_deref()
            .filter(|_| fx & FX_AHE != 0)
            .or(self.hair.as_deref())
    }

    /// The mask to add, when masks are asked for.
    pub fn mask(&self, fx: u32) -> Option<&Picture> {
        if fx & FX_MASKS == 0 {
            return None;
        }
        self.ahe_mask
            .as_deref()
            .filter(|_| fx & FX_AHE != 0)
            .or(self.mask.as_deref())
    }
}

/// Whether the switches let a layer of this kind show. `animated`: a script
/// is attached to it. Read: these switches count only with the master
/// switch on; a cut-in with a script needs the cut-in animation as well.
pub fn kind_shown(kind: u32, fx: u32, animated: bool) -> bool {
    let on = |bit: u32| fx & FX_ALL != 0 && fx & bit != 0;
    let cutin = || on(FX_CUTIN) && (!animated || on(FX_CUTIN_ANIME));
    match kind {
        KIND_CUTIN => cutin(),
        KIND_STEAM => on(FX_STEAM),
        KIND_CUTIN_STEAM => cutin() && on(FX_STEAM),
        KIND_JERK => on(FX_JERK),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays_need_their_switches() {
        assert!(kind_shown(2, 0, true));
        assert!(!kind_shown(KIND_STEAM, FX_STEAM, false));
        assert!(kind_shown(KIND_STEAM, FX_ALL | FX_STEAM, true));
        assert!(kind_shown(KIND_CUTIN, FX_ALL | FX_CUTIN, false));
        assert!(!kind_shown(KIND_CUTIN, FX_ALL | FX_CUTIN, true));
        assert!(!kind_shown(KIND_CUTIN_STEAM, FX_ALL | FX_CUTIN, false));
        assert!(kind_shown(
            KIND_CUTIN_STEAM,
            FX_ALL | FX_CUTIN | FX_STEAM,
            false
        ));
        assert!(kind_shown(KIND_JERK, FX_ALL | FX_JERK, true));
    }

    #[test]
    fn the_face_variant_brings_its_own_overlay() {
        let p = |n: u8| Some(Rc::new(Picture::solid(1, 1, [n, 0, 0, 255])));
        let mut v = Variants {
            hair: p(1),
            ahe: p(2),
            ahe_hair: p(3),
            ..Variants::default()
        };
        let red = |p: Option<&Picture>| p.map(|p| p.parts[0].rgba[0]);
        assert_eq!((red(v.instead(0)), red(v.over(0))), (None, None));
        assert_eq!(red(v.over(FX_UNDER_HAIR)), Some(1));
        let both = FX_UNDER_HAIR | FX_AHE;
        assert_eq!(
            (red(v.instead(both)), red(v.over(both))),
            (Some(2), Some(3))
        );
        v.ahe_hair = None;
        assert_eq!(red(v.over(both)), Some(1));
    }
}
