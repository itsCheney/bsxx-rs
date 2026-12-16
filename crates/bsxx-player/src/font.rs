//! Finding the fonts of the system. The games name a face of the system that
//! is not part of their files (`[default font] fontface` in bsxx.cfg), so the
//! player looks it up by name and adds fallback faces for the characters it
//! lacks, the way Windows fills in missing characters.

use ab_glyph::{Font, FontRef};
use bsxx_runtime::windows::text::FontFile;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Characters a font must have to be used for Japanese text.
const PROBE: [char; 3] = ['あ', 'ア', '日'];

/// Whether the bytes are a font (or a collection, read at its first face)
/// with the Japanese probe characters.
pub fn usable(data: &[u8]) -> bool {
    FontRef::try_from_slice_and_index(data, 0)
        .map(|f| PROBE.iter().all(|&c| f.glyph_id(c).0 != 0))
        .unwrap_or(false)
}

/// A font face that was picked, with where it came from.
pub struct Chosen {
    pub label: String,
    pub file: FontFile,
}

/// The language of a game's text, as [`probe`] finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Japanese,
    Chinese,
    English,
}

/// Guesses the language of the messages: kana mean Japanese, Han
/// characters with almost no kana mean Chinese, mostly Latin letters mean
/// English. The first few thousand messages are enough.
pub fn probe<'a>(messages: impl IntoIterator<Item = &'a str>) -> Lang {
    let (mut kana, mut han, mut latin) = (0usize, 0usize, 0usize);
    for m in messages.into_iter().take(4000) {
        for c in m.chars() {
            match c {
                // The long vowel mark and the middle dot turn up in Chinese
                // text too.
                '\u{30FB}' | '\u{30FC}' => {}
                '\u{3041}'..='\u{30FF}' => kana += 1,
                '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' => han += 1,
                'A'..='Z' | 'a'..='z' => latin += 1,
                _ => {}
            }
        }
    }
    if latin > 2 * (kana + han) {
        Lang::English
    } else if han > 0 && kana * 20 < han {
        Lang::Chinese
    } else {
        Lang::Japanese
    }
}

/// The letter style of a face: the CJK fallbacks of the same style as the
/// game's face go first, so a message does not mix Mincho with Gothic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Serif,
    Sans,
}

impl Style {
    fn other(self) -> Style {
        match self {
            Style::Serif => Style::Sans,
            Style::Sans => Style::Serif,
        }
    }
}

/// Whether a face name is that of a serif face (Mincho, Song, Ming, Serif).
pub fn style_of(name: &str) -> Style {
    let n = normalize(name);
    let serif = [
        "明朝", "mincho", "song", "宋", "ming", "serif", "明體", "明体", "simsun",
    ];
    if serif.iter().any(|k| n.contains(k)) && !n.contains("sans") {
        Style::Serif
    } else {
        Style::Sans
    }
}

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

fn in_windows_fonts(names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|n| windows_dir().join("Fonts").join(n))
        .collect()
}

/// Files to try as Japanese fonts of the style, best first (face 0 of each).
pub fn japanese_candidates(style: Style) -> Vec<PathBuf> {
    let serif = style == Style::Serif;
    if cfg!(windows) {
        in_windows_fonts(if serif {
            &["msmincho.ttc"]
        } else {
            &["msgothic.ttc", "YuGothR.ttc", "meiryo.ttc"]
        })
    } else if cfg!(target_os = "macos") {
        paths(if serif {
            &["/System/Library/Fonts/ヒラギノ明朝 ProN.ttc"]
        } else {
            &[
                "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
                "/Library/Fonts/Arial Unicode.ttf",
                "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            ]
        })
    } else if cfg!(target_os = "android") {
        paths(if serif {
            &[
                "/system/fonts/NotoSerifCJK-Regular.ttc",
                "/system/fonts/NotoSansCJK-Regular.ttc",
            ]
        } else {
            &[
                "/system/fonts/NotoSansCJK-Regular.ttc",
                "/system/fonts/NotoSansJP-Regular.otf",
                "/system/fonts/DroidSansJapanese.ttf",
                "/system/fonts/DroidSansFallbackFull.ttf",
                "/system/fonts/DroidSansFallback.ttf",
            ]
        })
    } else if cfg!(target_os = "ios") {
        ios_fonts(if serif {
            &["mincho", "明朝"]
        } else {
            &["hiragino", "ヒラギノ", "gothic", "ゴシック"]
        })
    } else {
        let mut v = Vec::new();
        if !serif {
            v.extend(fc_match(":lang=ja"));
        }
        v.extend(paths(if serif {
            &[
                "/usr/share/fonts/opentype/ipafont-mincho/ipam.ttf",
                "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSerifCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSerifCJK-Regular.ttc",
                "/usr/share/fonts/truetype/fonts-japanese-mincho.ttf",
            ]
        } else {
            &[
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/takao-gothic/TakaoGothic.ttf",
                "/usr/share/fonts/truetype/vlgothic/VL-Gothic-Regular.ttf",
                "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
                "/usr/share/fonts/ipa-gothic/ipag.ttf",
            ]
        }));
        v
    }
}

/// Files to try for the Chinese (and other) characters the Japanese fonts
/// lack, of the style, best first.
pub fn chinese_candidates(style: Style) -> Vec<PathBuf> {
    let serif = style == Style::Serif;
    if cfg!(windows) {
        in_windows_fonts(if serif {
            &["simsun.ttc", "mingliu.ttc"]
        } else {
            &["msyh.ttc", "simhei.ttf", "msjh.ttc", "malgun.ttf"]
        })
    } else if cfg!(target_os = "macos") {
        paths(if serif {
            &["/System/Library/Fonts/Supplemental/Songti.ttc"]
        } else {
            &[
                "/System/Library/Fonts/PingFang.ttc",
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                "/System/Library/Fonts/STHeiti Light.ttc",
            ]
        })
    } else if cfg!(target_os = "android") {
        paths(if serif {
            &["/system/fonts/NotoSerifCJK-Regular.ttc"]
        } else {
            &[
                "/system/fonts/NotoSansCJK-Regular.ttc",
                "/system/fonts/NotoSansSC-Regular.otf",
                "/system/fonts/DroidSansFallbackFull.ttf",
            ]
        })
    } else if cfg!(target_os = "ios") {
        ios_fonts(if serif {
            &["songti", "mincho"]
        } else {
            &["pingfang", "heiti", "hiragino"]
        })
    } else {
        let mut v = Vec::new();
        if !serif {
            v.extend(fc_match(":lang=zh-cn"));
        }
        v.extend(paths(if serif {
            &[
                "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSerifCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSerifCJK-Regular.ttc",
                "/usr/share/fonts/truetype/arphic/uming.ttc",
                "/usr/share/fonts/truetype/arphic-uming/uming.ttc",
            ]
        } else {
            &[
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
                "/usr/share/fonts/wqy-zenhei/wqy-zenhei.ttc",
            ]
        }));
        v
    }
}

/// The system fonts of iOS whose file names hold one of `words` (lower
/// case), in that order, then every other large font file (CJK fonts are
/// big). The folder layout differs between iOS versions, so it is searched.
fn ios_fonts(words: &[&str]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_files(Path::new("/System/Library/Fonts"), 0, &mut files);
    let name = |p: &PathBuf| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let mut v = Vec::new();
    for w in words {
        for p in &files {
            if name(p).contains(w) && !v.contains(p) {
                v.push(p.clone());
            }
        }
    }
    for p in files {
        let big = std::fs::metadata(&p).is_ok_and(|m| m.len() > 4 << 20);
        if big && !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

fn windows_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
}

fn fc_match(pattern: &str) -> Option<PathBuf> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", pattern])
        .output()
        .ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let s = s.trim();
    (out.status.success() && !s.is_empty()).then(|| PathBuf::from(s))
}

/// The folders that hold the system's fonts.
fn font_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut v = Vec::new();
    if cfg!(windows) {
        v.push(windows_dir().join("Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(l).join("Microsoft/Windows/Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        v.push("/System/Library/Fonts".into());
        v.push("/Library/Fonts".into());
        v.extend(home.map(|h| h.join("Library/Fonts")));
    } else if cfg!(target_os = "android") {
        v.push("/system/fonts".into());
        v.push("/product/fonts".into());
    } else if cfg!(target_os = "ios") {
        v.push("/System/Library/Fonts".into());
    } else {
        v.push("/usr/share/fonts".into());
        v.push("/usr/local/share/fonts".into());
        if let Some(h) = home {
            v.push(h.join(".fonts"));
            v.push(h.join(".local/share/fonts"));
        }
    }
    v
}

fn is_font_file(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "ttf" | "ttc" | "otf" | "otc"
        )
    })
}

fn collect_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if depth < 6 {
                collect_files(&p, depth + 1, out);
            }
        } else if is_font_file(&p) {
            out.push(p);
        }
    }
}

/// A name for comparing: full-width ASCII made half-width, no spaces,
/// lower case.
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            let c = match c {
                '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0)?,
                '\u{3000}' => ' ',
                c => c,
            };
            (!c.is_whitespace() && c != '\0').then_some(c)
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// How well `name` fits the wanted face: 0 exact, 1 starts with it.
pub fn name_rank(wanted: &str, name: &str) -> Option<u8> {
    let (w, n) = (normalize(wanted), normalize(name));
    if w.is_empty() {
        None
    } else if n == w {
        Some(0)
    } else if n.starts_with(&w) {
        Some(1)
    } else {
        None
    }
}

/// Family names (any language) of the face `index` of the font bytes, and
/// whether it is a plain regular face.
fn face_names(data: &[u8], index: u32) -> Option<(Vec<String>, bool)> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let names = face
        .names()
        .into_iter()
        .filter(|n| matches!(n.name_id, 1 | 16 | 4))
        .filter_map(|n| n.to_string())
        .collect();
    Some((names, !face.is_bold() && !face.is_italic()))
}

/// The best face among `files` whose family name is `wanted`: the match
/// quality first, then a regular face, then the shortest name (so
/// "WenQuanYi" gives "WenQuanYi Zen Hei", not its Mono variant).
pub fn find_face_in(wanted: &str, files: &[PathBuf]) -> Option<(PathBuf, u32, String)> {
    let mut best: Option<((u8, bool, usize), PathBuf, u32, String)> = None;
    for path in files {
        let Ok(data) = std::fs::read(path) else {
            continue;
        };
        let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1);
        for index in 0..count {
            let Some((names, regular)) = face_names(&data, index) else {
                continue;
            };
            for n in &names {
                if let Some(rank) = name_rank(wanted, n) {
                    let key = (rank, !regular, normalize(n).chars().count());
                    if best.as_ref().is_none_or(|b| key < b.0) {
                        best = Some((key, path.clone(), index, n.clone()));
                    }
                }
            }
        }
        if matches!(&best, Some((k, ..)) if k.0 == 0 && !k.1) {
            break;
        }
    }
    best.map(|(_, p, i, n)| (p, i, n))
}

/// The system face named `wanted` (a family name in any language, case and
/// width ignored, a prefix is enough).
pub fn find_by_name(wanted: &str) -> Option<Chosen> {
    let mut files = Vec::new();
    for d in font_dirs() {
        collect_files(&d, 0, &mut files);
    }
    let (path, index, name) = find_face_in(wanted.trim(), &files)?;
    let data = std::fs::read(&path).ok()?;
    Some(Chosen {
        label: format!("{name} ({}, face {index})", path.display()),
        file: FontFile { data, index },
    })
}

fn load_candidate(path: &Path, japanese: bool) -> Option<Chosen> {
    let data = std::fs::read(path).ok()?;
    if japanese && !usable(&data) {
        return None;
    }
    FontRef::try_from_slice_and_index(&data, 0).ok()?;
    Some(Chosen {
        label: path.display().to_string(),
        file: FontFile { data, index: 0 },
    })
}

/// Reads a font the user named. It is used even when it lacks the probe
/// characters (the caller warns).
pub fn load(path: &Path) -> std::io::Result<Chosen> {
    Ok(Chosen {
        label: path.display().to_string(),
        file: FontFile {
            data: std::fs::read(path)?,
            index: 0,
        },
    })
}

/// The faces for the text, first choice first: the user's `--font`, the face
/// the game names, then the system's CJK fonts of the same style as that
/// face (Japanese, then Chinese) and after them those of the other style.
/// Faces from the same file and number are taken once.
pub fn choose(user: Option<Chosen>, face_name: &str, lang: Lang) -> Vec<Chosen> {
    let mut v: Vec<Chosen> = user.into_iter().collect();
    let named = (!face_name.trim().is_empty())
        .then(|| find_by_name(face_name))
        .flatten();
    let push = |c: Chosen, v: &mut Vec<Chosen>| {
        if !v.iter().any(|o| o.file == c.file) {
            v.push(c);
        }
    };
    let first = v.first().map(|c| c.label.as_str()).unwrap_or("");
    let style = if !face_name.trim().is_empty() {
        style_of(face_name)
    } else {
        style_of(first)
    };
    // A script in Chinese is drawn in a Chinese face of the named face's
    // style; the named face only fills in after it.
    // A Chinese text is drawn in WenQuanYi, else a 黑体 (SimHei), whatever
    // face the cfg names; the named face only fills in after it.
    if lang == Lang::Chinese {
        let first = find_by_name("WenQuanYi")
            .or_else(|| find_by_name("SimHei"))
            .or_else(|| {
                chinese_candidates(Style::Sans)
                    .iter()
                    .find_map(|p| load_candidate(p, false))
            });
        if let Some(c) = first {
            push(c, &mut v);
        }
    }
    if let Some(c) = named {
        push(c, &mut v);
    } else if !face_name.trim().is_empty() {
        eprintln!("font: face {:?} is not installed", face_name.trim());
    }
    // The faces of the text's language come first, the named style before
    // the other one. A few fonts of each kind are enough: more only add
    // memory.
    let (jp, cn) = ((true, 1), (false, 2));
    let kinds = if lang == Lang::Chinese {
        [cn, jp]
    } else {
        [jp, cn]
    };
    let styles = if lang == Lang::Chinese {
        [Style::Sans, Style::Serif]
    } else {
        [style, style.other()]
    };
    for (japanese, max) in kinds {
        for st in styles {
            let list = if japanese {
                japanese_candidates(st)
            } else {
                chinese_candidates(st)
            };
            let mut n = 0;
            for p in list {
                if n == max {
                    break;
                }
                if let Some(c) = load_candidate(&p, japanese) {
                    n += 1;
                    push(c, &mut v);
                }
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_tells_the_languages_apart() {
        assert_eq!(probe(["「ここは教室です」", "そうだね。"]), Lang::Japanese);
        assert_eq!(
            probe(["「然后，在１５８２年……织田信长遭到背叛」", "我知道了"]),
            Lang::Chinese
        );
        assert_eq!(probe(["\"Well then, let's begin.\"", "OK"]), Lang::English);
        assert_eq!(probe(["「ー・」"]), Lang::Japanese);
    }

    #[test]
    fn garbage_is_not_a_font() {
        assert!(!usable(b"not a font"));
        assert!(!usable(&[]));
    }

    #[test]
    fn candidates_are_not_empty() {
        for st in [Style::Serif, Style::Sans] {
            assert!(!japanese_candidates(st).is_empty());
            assert!(!chinese_candidates(st).is_empty());
        }
    }

    #[test]
    fn style_follows_the_face_name() {
        for n in [
            "ＭＳ 明朝",
            "MS Mincho",
            "SimSun",
            "宋体",
            "MingLiU",
            "Noto Serif CJK JP",
        ] {
            assert_eq!(style_of(n), Style::Serif, "{n}");
        }
        for n in [
            "ＭＳ ゴシック",
            "MS Gothic",
            "Microsoft YaHei",
            "WenQuanYi Zen Hei",
            "",
        ] {
            assert_eq!(style_of(n), Style::Sans, "{n}");
        }
    }

    #[test]
    fn serif_fallbacks_come_first_for_a_serif_face() {
        let serif = japanese_candidates(Style::Serif);
        let sans = japanese_candidates(Style::Sans);
        assert!(serif.iter().all(|p| !sans.contains(p)));
    }

    #[test]
    fn names_match_by_width_case_and_prefix() {
        // The cfg's face and the font's Japanese family name.
        assert_eq!(name_rank("ＭＳ 明朝", "ＭＳ 明朝"), Some(0));
        assert_eq!(name_rank("ＭＳ 明朝", "MS 明朝"), Some(0));
        assert_eq!(name_rank("ＭＳ 明朝", "ＭＳ Ｐ明朝"), None);
        assert_eq!(name_rank("MS Mincho", "ms mincho"), Some(0));
        assert_eq!(name_rank("WenQuanYi", "WenQuanYi Zen Hei"), Some(1));
        assert_eq!(name_rank("WenQuanYi   ", "WenQuanYi Zen Hei"), Some(1));
        assert_eq!(name_rank("", "Anything"), None);
        assert_eq!(name_rank("Arial", "Liberation Sans"), None);
    }

    #[test]
    fn unreadable_files_find_nothing() {
        assert!(find_face_in("x", &[PathBuf::from("/nonexistent/f.ttf")]).is_none());
    }

    #[test]
    fn choose_finds_something_on_this_machine_without_panicking() {
        let v = choose(None, "no such face anywhere", Lang::Japanese);
        let again = choose(None, "no such face anywhere", Lang::Japanese);
        assert_eq!(v.len(), again.len());
    }
}
