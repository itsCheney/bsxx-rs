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

/// The `save` folder of a game, created. Error when it cannot be made (for
/// example a read-only folder).
pub fn save_dir(game_path: &Path) -> Result<PathBuf, String> {
    let dir = game_folder(game_path).join("save");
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
        assert_eq!(save_dir(&dir).unwrap(), dir.join("save"));
        assert!(dir.join("save").is_dir());
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            game_folder(Path::new("/no/such/a.iso")).join("save"),
            Path::new("/no/such/save")
        );
        assert_eq!(game_name(Path::new("/no/such/a:b.iso")), "a_b");
        assert_eq!(game_name(Path::new("/")), "game");
    }
}
