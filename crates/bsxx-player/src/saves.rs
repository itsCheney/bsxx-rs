//! Where saves go: a per-user data folder, never the game folder.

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

/// `<data dir>/bsxx-rs/<game>/save` under `base`.
pub fn save_dir_in(base: &Path, game: &str) -> PathBuf {
    base.join("bsxx-rs").join(game).join("save")
}

/// The save folder of a game, created. `None` when the system has no data
/// folder or it cannot be made.
pub fn save_dir(game_path: &Path) -> Result<PathBuf, String> {
    let base = dirs::data_dir().ok_or("no user data folder on this system")?;
    let dir = save_dir_in(&base, &game_name(game_path));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_names() {
        assert_eq!(
            save_dir_in(Path::new("/d"), "g"),
            Path::new("/d/bsxx-rs/g/save")
        );
        assert_eq!(game_name(Path::new("/no/such/a:b.iso")), "a_b");
        assert_eq!(game_name(Path::new("/")), "game");
    }
}
