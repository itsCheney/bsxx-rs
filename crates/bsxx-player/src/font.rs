//! Finding a Japanese font of the system. The games name a face of the
//! system that is not part of their files, so the player has to bring one.

use ab_glyph::{Font, FontRef};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Characters a font must have to be used for the message text.
const PROBE: [char; 3] = ['あ', 'ア', '日'];

/// Whether the bytes are a font (or a collection, read at its first face)
/// with the Japanese probe characters.
pub fn usable(data: &[u8]) -> bool {
    FontRef::try_from_slice_and_index(data, 0)
        .map(|f| PROBE.iter().all(|&c| f.glyph_id(c).0 != 0))
        .unwrap_or(false)
}

/// The paths worth trying on this system, best first.
pub fn candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        let root = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        for n in ["msgothic.ttc", "msmincho.ttc", "YuGothR.ttc", "meiryo.ttc"] {
            v.push(root.join("Fonts").join(n));
        }
    } else if cfg!(target_os = "macos") {
        for p in [
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "/System/Library/Fonts/ヒラギノ明朝 ProN.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ] {
            v.push(PathBuf::from(p));
        }
    } else {
        if let Some(p) = fc_match() {
            v.push(p);
        }
        for p in [
            "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
            "/usr/share/fonts/opentype/ipafont-mincho/ipam.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/takao-gothic/TakaoGothic.ttf",
            "/usr/share/fonts/truetype/vlgothic/VL-Gothic-Regular.ttf",
            "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
            "/usr/share/fonts/truetype/fonts-japanese-mincho.ttf",
            "/usr/share/fonts/ipa-gothic/ipag.ttf",
        ] {
            v.push(PathBuf::from(p));
        }
    }
    v
}

fn fc_match() -> Option<PathBuf> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", ":lang=ja"])
        .output()
        .ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let s = s.trim();
    (out.status.success() && !s.is_empty()).then(|| PathBuf::from(s))
}

/// The bytes of the first usable system font, with its path.
pub fn find_system() -> Option<(PathBuf, Vec<u8>)> {
    candidates().into_iter().find_map(|p| {
        let data = std::fs::read(&p).ok()?;
        usable(&data).then_some((p, data))
    })
}

/// Reads a font the user named. It is used even when it lacks the probe
/// characters (the caller warns).
pub fn load(path: &Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_not_a_font() {
        assert!(!usable(b"not a font"));
        assert!(!usable(&[]));
    }

    #[test]
    fn candidates_are_not_empty() {
        assert!(!candidates().is_empty());
    }
}
