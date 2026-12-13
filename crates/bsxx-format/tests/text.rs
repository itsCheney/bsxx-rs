//! Parses every text file of real games. Needs game data, so it only runs
//! when `BSXX_SAMPLES` (a folder with one folder per game, each holding
//! `loose/`, `bsa/<archive>/...` as extracted text samples) or `BSXX_GAME`
//! (one game folder or image) is set.

use bsxx_format::{anime, cfg, game::GameFiles, layout, link};
use std::path::Path;

#[derive(Default, Debug)]
struct Counts {
    cfg: usize,
    layout: usize,
    anime: usize,
    link: usize,
    frames: usize,
}

fn kind(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let base = n.rsplit('/').next().unwrap_or(&n);
    if base == "bsxx.cfg" {
        Some("cfg")
    } else if base.ends_with(".link") {
        Some("link")
    } else if base.ends_with("layout") || base.ends_with(".db") || base == "bgm_select" {
        Some("layout")
    } else if base.ends_with(".txt")
        && (base.starts_with("eyecatch")
            || base.contains('-')
            || base == "deal.txt"
            || base == "turn.txt")
    {
        Some("anime")
    } else {
        None
    }
}

fn check(name: &str, data: &[u8], c: &mut Counts) {
    match kind(name) {
        Some("cfg") => {
            let cf = cfg::Config::parse(data).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                cf.section("main window").is_some(),
                "{name}: no [main window]"
            );
            let m = cf.section("main window").unwrap();
            assert!(
                m.int("width").is_some() && m.int("height").is_some(),
                "{name}"
            );
            c.cfg += 1;
        }
        Some("layout") => {
            layout::parse(data).unwrap_or_else(|e| panic!("{name}: {e}"));
            c.layout += 1;
        }
        Some("anime") => {
            let a = anime::parse(data).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!a.layers.is_empty(), "{name}: no layer");
            c.frames += a.layers.iter().map(|l| l.frames.len()).sum::<usize>();
            c.anime += 1;
        }
        Some("link") => {
            assert!(link::target(data).is_some(), "{name}: empty link");
            c.link += 1;
        }
        _ => {}
    }
}

fn walk(dir: &Path, c: &mut Counts) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, c);
        } else if let Some(n) = p.to_str() {
            check(n, &std::fs::read(&p).unwrap(), c);
        }
    }
}

#[test]
fn samples_parse() {
    let Ok(dir) = std::env::var("BSXX_SAMPLES") else {
        return;
    };
    let mut total = Counts::default();
    for g in std::fs::read_dir(&dir).unwrap() {
        let g = g.unwrap().path();
        if !g.is_dir() {
            continue;
        }
        let mut c = Counts::default();
        walk(&g, &mut c);
        assert!(
            c.cfg == 1 && c.layout > 0 && c.anime + c.link > 0,
            "{g:?}: {c:?}"
        );
        eprintln!("{}: {c:?}", g.display());
        total.cfg += c.cfg;
        total.layout += c.layout;
        total.anime += c.anime;
        total.link += c.link;
        total.frames += c.frames;
    }
    eprintln!("total: {total:?}");
}

#[test]
fn game_parses() {
    let Ok(dir) = std::env::var("BSXX_GAME") else {
        return;
    };
    let game = GameFiles::open(dir).unwrap();
    let mut c = Counts::default();
    let conf = game.config().unwrap();
    assert!(conf.get("main window", "width").is_some());
    c.cfg = 1;
    for f in game.files().unwrap() {
        if !f.path.to_ascii_lowercase().ends_with(".bsa") {
            continue;
        }
        let mut a = game.archive(&f.path).unwrap();
        for e in a.entries().to_vec() {
            if kind(&e.path).is_some_and(|k| k != "cfg") {
                let data = a.read(&e).unwrap();
                check(&e.path, &data, &mut c);
            }
        }
    }
    eprintln!("{dir_label}: {c:?}", dir_label = game.describe());
}
