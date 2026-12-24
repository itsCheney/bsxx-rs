//! Reads a real game when `BSXX_GAME` names its folder or a package disc
//! image (`.iso`); skipped otherwise.

use bsxx_format::game::GameFiles;
use bsxx_format::{bsg, script};

fn game() -> Option<GameFiles> {
    let path = std::env::var_os("BSXX_GAME")?;
    Some(GameFiles::open(path).unwrap())
}

#[test]
fn archives_and_images() {
    let Some(game) = game() else { return };
    let mut images = 0;
    for f in game.files().unwrap() {
        if !f.path.to_lowercase().ends_with(".bsa") {
            continue;
        }
        let mut arc = game.archive(&f.path).unwrap();
        for e in arc.entries().to_vec() {
            let data = arc.read(&e).unwrap();
            if bsg::is_picture(&data) {
                for at in bsg::frames(&data).unwrap() {
                    bsg::decode_at(&data, at)
                        .unwrap_or_else(|err| panic!("{}:{}: {err}", f.path, e.path));
                }
                images += 1;
            }
        }
    }
    assert!(images > 0, "no images in {}", game.describe());
}

#[test]
fn script_walks_and_labels_match() {
    let Some(game) = game() else { return };
    let s = script::Script::parse(game.read("bsxx.dat").unwrap()).unwrap();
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
