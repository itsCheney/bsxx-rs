//! Where saves go: the game's own `save` folder, never a user data folder.

use std::io::Read;
use std::path::{Path, PathBuf};

/// The folder name for a game: the last part of its path (an image without
/// its extension), with characters a file system dislikes replaced.
pub fn game_name(path: &Path) -> String {
    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let stem = if full.is_dir() {
        full.file_name()
    } else {
        full.file_stem()
    };
    let name: String = stem
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_matches('.').to_string();
    if name.is_empty() {
        "game".into()
    } else {
        name
    }
}

/// The folder the game lives in: the path itself when it is a directory,
/// otherwise the folder holding it (an image or a file inside the game).
pub fn game_folder(path: &Path) -> PathBuf {
    if path.is_dir() {
        return path.to_path_buf();
    }
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The existing `save` folder in `base`, whatever its letter case.
fn existing(base: &Path) -> Option<PathBuf> {
    std::fs::read_dir(base).ok()?.flatten().find_map(|e| {
        let hit = e.file_name().to_string_lossy().eq_ignore_ascii_case("save");
        (hit && e.path().is_dir()).then(|| e.path())
    })
}

/// Whether a save folder has files of the script with this hash, and files
/// of others. Every save file starts with the hash.
fn owners(dir: &Path, hash: &[u8; 32]) -> (bool, bool) {
    let (mut own, mut other) = (false, false);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let slot = name
            .strip_prefix("no")
            .is_some_and(|n| n.parse::<i32>().is_ok());
        if !slot && name != "common.dat" {
            continue;
        }
        let mut head = [0u8; 32];
        let read = std::fs::File::open(e.path()).and_then(|mut f| f.read_exact(&mut head));
        if read.is_ok() {
            own |= head == *hash;
            other |= head != *hash;
        }
    }
    (own, other)
}

/// Where the saves of an image go: `save` next to it, or, when that one is
/// used by another game (several images in one folder), `save` in a folder
/// with the image's name.
fn image_save_dir(image: &Path, hash: &[u8; 32]) -> PathBuf {
    let base = game_folder(image);
    let own = base.join(game_name(image));
    if let Some(d) = existing(&own) {
        return d;
    }
    match existing(&base) {
        Some(d) if owners(&d, hash) == (false, true) => own.join("save"),
        Some(d) => d,
        None => base.join("save"),
    }
}

/// A game's `save` folder when it has one; nothing is created. `hash` is
/// the script's save hash, needed for an image.
pub fn find_save_dir(game_path: &Path, hash: &[u8; 32]) -> Option<PathBuf> {
    if game_path.is_file() {
        return Some(image_save_dir(game_path, hash)).filter(|d| d.is_dir());
    }
    let base = game_folder(game_path);
    let has_dat = |d: &Path| {
        std::fs::read_dir(d).is_ok_and(|rd| {
            rd.flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("bsxx.dat")
            })
        })
    };
    if has_dat(&base) {
        return existing(&base);
    }
    let sub = std::fs::read_dir(&base)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir() && has_dat(p))?;
    existing(&sub)
}

/// The `save` folder of a game, created when missing. `data_dir` is the
/// folder that holds `bsxx.dat` when the game is on disk (it may be a
/// subfolder of the folder the user gave, such as `Files`); an image has
/// none and its saves go next to it (see `image_save_dir`). An existing `save` folder is reused
/// whatever its letter case. Error when it cannot be made (for example a
/// read-only folder).
pub fn save_dir(
    game_path: &Path,
    data_dir: Option<&Path>,
    hash: &[u8; 32],
) -> Result<PathBuf, String> {
    let dir = match data_dir {
        None if game_path.is_file() => image_save_dir(game_path, hash),
        _ => {
            let base = data_dir.map_or_else(|| game_folder(game_path), Path::to_path_buf);
            existing(&base).unwrap_or_else(|| base.join("save"))
        }
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two images in one folder do not write over each other's saves.
    #[test]
    fn images_side_by_side() {
        let dir = std::env::temp_dir().join(format!("bsxx-images-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.iso"), dir.join("b.iso"));
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();
        assert_eq!(find_save_dir(&a, &[1; 32]), None);
        assert_eq!(save_dir(&a, None, &[1; 32]).unwrap(), dir.join("save"));
        // Empty so far: the second one may use it too.
        assert_eq!(find_save_dir(&b, &[2; 32]), Some(dir.join("save")));
        std::fs::write(dir.join("save/common.dat"), [1; 40]).unwrap();
        assert_eq!(find_save_dir(&b, &[2; 32]), None);
        assert_eq!(save_dir(&b, None, &[2; 32]).unwrap(), dir.join("b/save"));
        assert_eq!(find_save_dir(&b, &[2; 32]), Some(dir.join("b/save")));
        assert_eq!(save_dir(&a, None, &[1; 32]).unwrap(), dir.join("save"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn layout_and_names() {
        let dir = std::env::temp_dir().join(format!("bsxx-saves-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(save_dir(&dir, None, &[1; 32]).unwrap(), dir.join("save"));
        assert!(dir.join("save").is_dir());
        // The data folder wins over the folder given, and a save folder
        // that exists is reused.
        let files = dir.join("Files");
        std::fs::create_dir_all(files.join("Save")).unwrap();
        assert_eq!(
            save_dir(&dir, Some(&files), &[1; 32]).unwrap(),
            files.join("Save")
        );
        std::fs::write(files.join("bsxx.dat"), b"x").unwrap();
        assert_eq!(find_save_dir(&dir, &[1; 32]), Some(files.join("Save")));
        let bare = dir.join("Bare");
        std::fs::create_dir_all(&bare).unwrap();
        assert_eq!(find_save_dir(&bare, &[1; 32]), None);
        assert_eq!(
            save_dir(&dir, Some(&bare), &[1; 32]).unwrap(),
            bare.join("save")
        );
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            game_folder(Path::new("/no/such/a.iso")).join("save"),
            Path::new("/no/such/save")
        );
        assert_eq!(game_name(Path::new("/no/such/a:b.iso")), "a_b");
        assert_eq!(game_name(Path::new("/")), "game");
    }
}
