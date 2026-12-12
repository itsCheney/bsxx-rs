//! Reads a real game folder when `BSXX_GAME` names its `data` folder;
//! skipped otherwise.

use bsxx_format::{bsa, bsg, script};
use std::path::PathBuf;

fn game_dir() -> Option<PathBuf> {
    std::env::var_os("BSXX_GAME").map(PathBuf::from)
}

#[test]
fn archives_and_images() {
    let Some(dir) = game_dir() else { return };
    let mut images = 0;
    for f in std::fs::read_dir(&dir).unwrap() {
        let path = f.unwrap().path();
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("bsa"))
        {
            continue;
        }
        let mut arc = bsa::Archive::open(&path).unwrap();
        for e in arc.entries().to_vec() {
            let data = arc.read(&e).unwrap();
            if bsg::is_bsg(&data) {
                for at in bsg::frames(&data).unwrap() {
                    bsg::decode_at(&data, at).unwrap_or_else(|err| panic!("{}: {err}", e.path));
                }
                images += 1;
            }
        }
    }
    assert!(images > 0, "no images under {}", dir.display());
}

#[test]
fn script_walks_and_labels_match() {
    let Some(dir) = game_dir() else { return };
    let s = script::Script::parse(std::fs::read(dir.join("bsxx.dat")).unwrap()).unwrap();
    let labels = s.labels().unwrap();
    let mut marks = 0;
    for ins in s.instructions() {
        let ins = ins.unwrap();
        if ins.opcode == 0x38 {
            let n = u32::from_le_bytes(ins.operands[..4].try_into().unwrap()) as usize;
            assert_eq!(labels[n].0 as usize, ins.offset);
            marks += 1;
        }
        if let Some((_, m, n)) = ins.message() {
            s.message(m as usize).unwrap();
            if let Some(n) = n {
                s.name(n as usize).unwrap();
            }
        }
    }
    assert_eq!(marks, labels.len());
}
