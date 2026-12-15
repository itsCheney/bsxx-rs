//! Where saves go: the game's own `save` folder, never a user data folder.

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

/// The `save` folder of a game, created when missing. `data_dir` is the
/// folder that holds `bsxx.dat` when the game is on disk (it may be a
/// subfolder of the folder the user gave, such as `Files`); an image has
/// none and its saves go next to it. An existing `save` folder is reused
/// whatever its letter case. Error when it cannot be made (for example a
/// read-only folder).
pub fn save_dir(game_path: &Path, data_dir: Option<&Path>) -> Result<PathBuf, String> {
    let base = data_dir.map_or_else(|| game_folder(game_path), Path::to_path_buf);
    let existing = std::fs::read_dir(&base).ok().and_then(|rd| {
        rd.flatten().find(|e| {
            e.file_name().to_string_lossy().eq_ignore_ascii_case("save") && e.path().is_dir()
        })
    });
    let dir = existing.map_or_else(|| base.join("save"), |e| e.path());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_names() {
        let dir = std::env::temp_dir().join(format!("bsxx-saves-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(save_dir(&dir, None).unwrap(), dir.join("save"));
        assert!(dir.join("save").is_dir());
        // The data folder wins over the folder given, and a save folder
        // that exists is reused.
        let files = dir.join("Files");
        std::fs::create_dir_all(files.join("Save")).unwrap();
        assert_eq!(save_dir(&dir, Some(&files)).unwrap(), files.join("Save"));
        let bare = dir.join("Bare");
        std::fs::create_dir_all(&bare).unwrap();
        assert_eq!(save_dir(&dir, Some(&bare)).unwrap(), bare.join("save"));
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            game_folder(Path::new("/no/such/a.iso")).join("save"),
            Path::new("/no/such/save")
        );
        assert_eq!(game_name(Path::new("/no/such/a:b.iso")), "a_b");
        assert_eq!(game_name(Path::new("/")), "game");
    }
}
