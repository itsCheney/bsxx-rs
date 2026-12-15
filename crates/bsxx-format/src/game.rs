//! A game's files, from a folder on disk or from a disc image.
//!
//! [`GameFiles::open`] takes either and finds the game folder: the one
//! holding `bsxx.dat`. Lookups ignore case and accept `\` or `/`, as the
//! engine (a Windows program) does.

use crate::{bsa, iso, Error, Result};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How deep the search for `bsxx.dat` and the file listing go on disk.
const MAX_DEPTH: usize = 32;

#[derive(Clone)]
enum Backend {
    Dir(PathBuf),
    Iso { image: Arc<iso::Image>, root: usize },
}

/// Where a game's files live: a folder on disk or a folder inside an image.
#[derive(Clone)]
pub struct GameFiles {
    backend: Backend,
    /// Text for [`GameFiles::describe`].
    label: String,
}

/// An open file of a game.
pub enum GameFile {
    Disk(File),
    Iso(iso::FileReader),
}

impl GameFile {
    /// Length in bytes.
    pub fn len(&self) -> u64 {
        match self {
            GameFile::Disk(f) => f.metadata().map(|m| m.len()).unwrap_or(0),
            GameFile::Iso(f) => f.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Read for GameFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            GameFile::Disk(f) => f.read(buf),
            GameFile::Iso(f) => f.read(buf),
        }
    }
}

impl Seek for GameFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self {
            GameFile::Disk(f) => f.seek(to),
            GameFile::Iso(f) => f.seek(to),
        }
    }
}

/// A file of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    /// `/`-joined, relative to the game root.
    pub path: String,
    pub size: u64,
}

fn not_found(what: &str, where_: &str) -> Error {
    Error::Io(io::Error::new(
        io::ErrorKind::NotFound,
        format!("{what} not found in {where_}"),
    ))
}

/// Path parts of `rel`, split at `/` or `\`.
fn parts(rel: &str) -> impl Iterator<Item = &str> {
    rel.split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
}

fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

impl GameFiles {
    /// `path` is a folder or an ISO image (detected by signature, not
    /// extension). The game root is the shallowest directory (breadth
    /// first, ties by name order) holding a file named `bsxx.dat`, or the
    /// given folder or image root when there is none.
    pub fn open(path: impl AsRef<Path>) -> Result<GameFiles> {
        let path = path.as_ref();
        if path.is_dir() {
            let root = find_root_dir(path);
            let label = root.display().to_string();
            Ok(GameFiles {
                backend: Backend::Dir(root),
                label,
            })
        } else if iso::is_iso_file(path) {
            Self::open_image(Arc::new(iso::Image::open(path)?))
        } else if path.exists() {
            Err(Error::Signature("ISO 9660"))
        } else {
            Err(not_found(&path.display().to_string(), "the file system"))
        }
    }

    fn open_image(image: Arc<iso::Image>) -> Result<GameFiles> {
        let (root, inner) = find_root_iso(&image);
        let name = image
            .path()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let label = format!("{name}:/{}", inner.trim_end_matches('/'));
        Ok(GameFiles {
            backend: Backend::Iso { image, root },
            label,
        })
    }

    /// The folder holding the game files when they are on disk (the folder
    /// found below the one given, if the game sits in a subfolder); `None`
    /// for an image.
    pub fn root_dir(&self) -> Option<&Path> {
        match &self.backend {
            Backend::Dir(d) => Some(d),
            Backend::Iso { .. } => None,
        }
    }

    /// Text for messages, such as `kss.iso:/` or `kss.iso:/GAME`.
    pub fn describe(&self) -> String {
        self.label.clone()
    }

    /// Every file below the game root, sorted by path.
    pub fn files(&self) -> Result<Vec<FileInfo>> {
        let mut out = Vec::new();
        match &self.backend {
            Backend::Dir(dir) => walk_dir(dir, "", 0, &mut out)?,
            Backend::Iso { image, root } => walk_iso(image, *root, "", &mut out),
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// Opens a file; `Error::Io` with `NotFound` when it is missing.
    pub fn open_file(&self, rel: &str) -> Result<GameFile> {
        match &self.backend {
            Backend::Dir(dir) => {
                let path = lookup_dir(dir, rel).ok_or_else(|| not_found(rel, &self.label))?;
                if path.is_dir() {
                    return Err(Error::Invalid(format!("{rel} is a directory")));
                }
                Ok(GameFile::Disk(File::open(path)?))
            }
            Backend::Iso { image, root } => {
                let node = image
                    .find_from(*root, rel)
                    .ok_or_else(|| not_found(rel, &self.label))?;
                Ok(GameFile::Iso(image.open_file(node)?))
            }
        }
    }

    /// Reads a whole file.
    pub fn read(&self, rel: &str) -> Result<Vec<u8>> {
        let mut f = self.open_file(rel)?;
        let mut buf = Vec::with_capacity(f.len() as usize);
        f.read_to_end(&mut buf)?;
        Ok(buf)
    }

    /// True when a file or folder of that name exists.
    pub fn exists(&self, rel: &str) -> bool {
        match &self.backend {
            Backend::Dir(dir) => lookup_dir(dir, rel).is_some(),
            Backend::Iso { image, root } => image.find_from(*root, rel).is_some(),
        }
    }

    /// Reads and parses `bsxx.cfg`.
    pub fn config(&self) -> Result<crate::cfg::Config> {
        crate::cfg::Config::parse(&self.read("bsxx.cfg")?)
    }

    /// Opens a `BSAr` archive.
    pub fn archive(&self, rel: &str) -> Result<bsa::Archive<GameFile>> {
        bsa::Archive::from_reader(self.open_file(rel)?)
    }
}

/// Opens what a command line names and the file inside it, if any.
///
/// - A folder or an image: the game, and an empty name.
/// - A file on disk that is not an image: its folder and its name.
/// - A path that does not exist but runs through an image
///   (`kss.iso/bsxx.dat`): the game and the rest of the path, looked up from
///   the game root, else from the image root.
pub fn resolve(path: &Path) -> Result<(GameFiles, String)> {
    if path.is_dir() || iso::is_iso_file(path) {
        return Ok((GameFiles::open(path)?, String::new()));
    }
    if path.exists() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let label = dir.display().to_string();
        return Ok((
            GameFiles {
                backend: Backend::Dir(dir),
                label,
            },
            name,
        ));
    }
    let missing = || not_found(&path.display().to_string(), "the file system");
    let mut rest: Vec<String> = Vec::new();
    let mut at = path;
    loop {
        let name = at.file_name().ok_or_else(missing)?;
        rest.insert(0, name.to_string_lossy().into_owned());
        at = match at.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        if at.exists() {
            break;
        }
        if at == Path::new(".") {
            return Err(missing());
        }
    }
    if !at.is_file() || !iso::is_iso_file(at) {
        return Err(missing());
    }
    let rest = rest.join("/");
    let game = GameFiles::open(at)?;
    if game.exists(&rest) {
        return Ok((game, rest));
    }
    let Backend::Iso { image, .. } = &game.backend else {
        return Err(missing());
    };
    let image = image.clone();
    if image.find(&rest).is_none() {
        return Err(missing());
    }
    let name = image
        .path()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((
        GameFiles {
            backend: Backend::Iso { image, root: 0 },
            label: format!("{name}:/"),
        },
        rest,
    ))
}

fn is_marker(name: &str) -> bool {
    name.eq_ignore_ascii_case("bsxx.dat")
}

fn find_root_iso(image: &iso::Image) -> (usize, String) {
    let mut queue = VecDeque::from([(0usize, String::new())]);
    while let Some((dir, path)) = queue.pop_front() {
        let mut kids: Vec<usize> = image.nodes[dir].children.clone();
        if kids
            .iter()
            .any(|&c| !image.nodes[c].is_dir && is_marker(&image.nodes[c].name))
        {
            return (dir, path);
        }
        kids.retain(|&c| image.nodes[c].is_dir);
        kids.sort_by_key(|&c| (lower(&image.nodes[c].name), image.nodes[c].name.clone()));
        for c in kids {
            queue.push_back((c, format!("{path}{}/", image.nodes[c].name)));
        }
    }
    (0, String::new())
}

fn sorted_entries(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .collect(),
        Err(_) => Vec::new(),
    };
    v.sort_by_key(|(n, _)| (lower(n), n.clone()));
    v
}

fn find_root_dir(start: &Path) -> PathBuf {
    let mut queue = VecDeque::from([(start.to_path_buf(), 0usize)]);
    while let Some((dir, depth)) = queue.pop_front() {
        let entries = sorted_entries(&dir);
        if entries.iter().any(|(n, p)| is_marker(n) && p.is_file()) {
            return dir;
        }
        if depth < MAX_DEPTH {
            for (_, p) in entries {
                if p.is_dir() {
                    queue.push_back((p, depth + 1));
                }
            }
        }
    }
    start.to_path_buf()
}

fn lookup_dir(dir: &Path, rel: &str) -> Option<PathBuf> {
    let comps: Vec<&str> = parts(rel).collect();
    if comps.contains(&"..") {
        return None;
    }
    let exact: PathBuf = comps.iter().fold(dir.to_path_buf(), |p, c| p.join(c));
    if exact.exists() {
        return Some(exact);
    }
    let mut at = dir.to_path_buf();
    for c in comps {
        let want = lower(c);
        let (_, next) = sorted_entries(&at)
            .into_iter()
            .find(|(n, _)| lower(n) == want)?;
        at = next;
    }
    Some(at)
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    }
}

fn walk_dir(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<FileInfo>) -> Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let meta = fs::metadata(e.path())?;
        let path = join(prefix, &name);
        if meta.is_dir() {
            walk_dir(&e.path(), &path, depth + 1, out)?;
        } else {
            out.push(FileInfo {
                path,
                size: meta.len(),
            });
        }
    }
    Ok(())
}

fn walk_iso(image: &iso::Image, dir: usize, prefix: &str, out: &mut Vec<FileInfo>) {
    for &c in &image.nodes[dir].children {
        let n = &image.nodes[c];
        let path = join(prefix, &n.name);
        if n.is_dir {
            walk_iso(image, c, &path, out);
        } else {
            out.push(FileInfo {
                path,
                size: n.size(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iso::build::{image, Item};

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bsxx-game-{}-{name}", std::process::id()))
    }

    fn archive_bytes() -> Vec<u8> {
        bsa::build_v2(&[(">bg", b""), ("a.bsg", b"pic"), ("<", b"")])
    }

    fn check_game(g: &GameFiles) {
        let files = g.files().unwrap();
        let listed: Vec<(&str, u64)> = files.iter().map(|f| (f.path.as_str(), f.size)).collect();
        let arc_len = archive_bytes().len() as u64;
        assert_eq!(listed.len(), 3, "{listed:?}");
        let lower: Vec<String> = files.iter().map(|f| f.path.to_lowercase()).collect();
        assert_eq!(lower, ["bsxx.dat", "data/pics.bsa", "readme.txt"]);
        assert_eq!(files[0].size, 3);
        assert_eq!(files[1].size, arc_len);
        assert_eq!(g.read("bsxx.dat").unwrap(), b"abc");
        assert_eq!(g.read("BSXX.dat").unwrap(), b"abc");
        assert_eq!(g.read("Data\\PICS.BSA").unwrap(), archive_bytes());
        assert!(g.exists("data/pics.bsa"));
        assert!(g.exists("DATA"));
        assert!(!g.exists("data/none.bsa"));
        assert!(!g.exists("../x"));
        match g.open_file("nothing") {
            Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::NotFound),
            other => panic!("{:?}", other.map(|_| ())),
        }
        let mut a = g.archive("data\\pics.bsa").unwrap();
        assert_eq!(a.entries().len(), 1);
        assert_eq!(a.read_path("BG\\A.BSG").unwrap().unwrap(), b"pic");
        assert!(matches!(
            g.archive("bsxx.dat"),
            Err(Error::Signature("BSAr"))
        ));
    }

    #[test]
    fn iso_with_nested_game() {
        let arc = archive_bytes();
        let data = image(
            &[
                Item::File("autorun.inf", b"x"),
                Item::Dir(
                    "Game",
                    vec![
                        Item::File("BSXX.DAT", b"abc"),
                        Item::File("Readme.txt", b"hello"),
                        Item::Dir("Data", vec![Item::File("Pics.bsa", &arc)]),
                    ],
                ),
                Item::Dir(
                    "Extra",
                    vec![Item::Dir("Deep", vec![Item::File("bsxx.dat", b"z")])],
                ),
            ],
            true,
            1 << 20,
        );
        let path = temp("nested.iso");
        fs::write(&path, &data).unwrap();
        let g = GameFiles::open(&path).unwrap();
        assert_eq!(
            g.describe(),
            format!("{}:/Game", path.file_name().unwrap().to_string_lossy())
        );
        check_game(&g);
        // The file name goes through the image: from the game root,
        // else from the image root.
        let (g2, rest) = resolve(&path.join("data/pics.bsa")).unwrap();
        assert_eq!(g2.read(&rest).unwrap(), arc);
        let (g2, rest) = resolve(&path.join("game/data/pics.bsa")).unwrap();
        assert_eq!(rest, "game/data/pics.bsa");
        assert_eq!(g2.read(&rest).unwrap(), arc);
        // Outside the game root, from the image root.
        let (g3, rest) = resolve(&path.join("autorun.inf")).unwrap();
        assert_eq!(g3.read(&rest).unwrap(), b"x");
        assert!(resolve(&path.join("nope.bin")).is_err());
        let (g4, rest) = resolve(&path).unwrap();
        assert!(rest.is_empty());
        assert_eq!(g4.files().unwrap().len(), 3);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn iso_root_without_marker_and_shallowest_wins() {
        let data = image(&[Item::File("a.txt", b"1")], false, 1 << 20);
        let path = temp("plain.iso");
        fs::write(&path, &data).unwrap();
        let g = GameFiles::open(&path).unwrap();
        assert!(g.describe().ends_with(":/"));
        assert_eq!(g.read("A.TXT").unwrap(), b"1");
        fs::remove_file(&path).unwrap();

        let data = image(
            &[
                Item::Dir(
                    "A",
                    vec![Item::Dir("B", vec![Item::File("bsxx.dat", b"deep")])],
                ),
                Item::Dir("Z", vec![Item::File("BSXX.dat", b"near")]),
            ],
            true,
            1 << 20,
        );
        let path = temp("depth.iso");
        fs::write(&path, &data).unwrap();
        let g = GameFiles::open(&path).unwrap();
        assert_eq!(g.read("bsxx.dat").unwrap(), b"near");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn dir_with_mixed_case_names() {
        let root = temp("dir");
        let game = root.join("Stuff").join("GAME");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("Bsxx.Dat"), b"abc").unwrap();
        fs::write(game.join("README.TXT"), b"hello").unwrap();
        fs::write(game.join("Data").join("PICS.bsa"), archive_bytes()).unwrap();
        fs::create_dir_all(root.join("zzz").join("a")).unwrap();
        fs::write(root.join("zzz").join("a").join("bsxx.dat"), b"far").unwrap();
        let g = GameFiles::open(&root).unwrap();
        assert!(g.describe().ends_with("GAME"));
        check_game(&g);

        // A real file: its folder and name.
        let (g2, name) = resolve(&game.join("README.TXT")).unwrap();
        assert_eq!(name, "README.TXT");
        assert_eq!(g2.read(&name).unwrap(), b"hello");
        let (_, name) = resolve(&game).unwrap();
        assert!(name.is_empty());
        assert!(resolve(&game.join("missing.bsa")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn open_rejects_other_files() {
        let path = temp("other.bin");
        fs::write(&path, vec![0u8; 40000]).unwrap();
        assert!(matches!(GameFiles::open(&path), Err(Error::Signature(_))));
        fs::remove_file(path).unwrap();
        assert!(GameFiles::open(temp("absent")).is_err());
    }
}
