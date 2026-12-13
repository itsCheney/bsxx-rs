//! Sound files by class and name.
//!
//! The engine keeps one index per resource class, built by scanning the
//! game folder, and finds a sound by the name a script gives (no extension).
//! [`GameSounds`] rebuilds that index; [`MemoryFiles`] is a plain map for
//! tests and embedding.

use crate::decode::Result;
use bsxx_format::bsa;
use bsxx_format::game::GameFiles;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

/// A class of sound files; each has its own index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Bgm,
    Bgs,
    Voice,
    Se,
}

impl Class {
    pub const ALL: [Class; 4] = [Class::Bgm, Class::Bgs, Class::Voice, Class::Se];

    /// The name files and folders of the class start with.
    pub fn prefix(self) -> &'static str {
        match self {
            Class::Bgm => "bgm",
            Class::Bgs => "bgs",
            Class::Voice => "voice",
            Class::Se => "se",
        }
    }

    /// The class for a prefix such as `"bgm"`.
    pub fn from_prefix(s: &str) -> Option<Class> {
        Class::ALL.into_iter().find(|c| c.prefix() == s)
    }
}

/// Where the sound bytes of a name come from.
pub trait SoundFiles {
    /// The Ogg file for `name` (no extension, case-sensitive), if indexed.
    fn find(&self, class: Class, name: &str) -> Option<Arc<[u8]>>;
}

/// Sound files held in memory.
#[derive(Default)]
pub struct MemoryFiles {
    map: HashMap<(Class, String), Arc<[u8]>>,
}

impl MemoryFiles {
    pub fn new() -> MemoryFiles {
        MemoryFiles::default()
    }

    pub fn insert(&mut self, class: Class, name: &str, data: impl Into<Arc<[u8]>>) {
        self.map.insert((class, name.to_string()), data.into());
    }
}

impl SoundFiles for MemoryFiles {
    fn find(&self, class: Class, name: &str) -> Option<Arc<[u8]>> {
        self.map.get(&(class, name.to_string())).cloned()
    }
}

#[derive(Clone, Debug)]
enum Place {
    /// An entry of an archive of the game.
    Archive { file: String, entry: bsa::Entry },
    /// A loose file.
    Loose(String),
}

type Key = (Class, String);

/// How many files the byte cache keeps.
const CACHE_LEN: usize = 64;

/// The sound index of a game folder or image.
pub struct GameSounds {
    game: GameFiles,
    index: HashMap<Key, Place>,
    cache: RefCell<VecDeque<(Key, Arc<[u8]>)>>,
}

fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// The key of a file: its last path part, cut at the first dot.
fn key_of(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split('.').next().unwrap_or(name)
}

fn is_alias(path: &str) -> bool {
    path.len() >= 5 && path[path.len() - 5..].eq_ignore_ascii_case(".link")
}

impl GameSounds {
    /// Scans the game the way the engine does. For each class `X`, in this
    /// order:
    ///
    /// 1. top-level files starting with `X` and ending in `.bsa`, by name;
    /// 2. the same ending in `.mod` (also `BSAr` archives);
    /// 3. top-level folders starting with `X`, every file below them.
    ///
    /// The match is a plain prefix match, so the `se` class also takes
    /// `setting.bsa`, as in the engine. A name that turns up twice goes to
    /// the file scanned last. `.link` alias entries are not modelled and are
    /// skipped.
    pub fn scan(game: &GameFiles) -> Result<GameSounds> {
        let files = game.files()?;
        let mut index = HashMap::new();
        for class in Class::ALL {
            let prefix = class.prefix();
            let mut top: Vec<&str> = files
                .iter()
                .map(|f| f.path.as_str())
                .filter(|p| !p.contains('/') && lower(p).starts_with(prefix))
                .collect();
            top.sort_by_key(|p| (lower(p), p.to_string()));
            for ext in [".bsa", ".mod"] {
                for path in top.iter().filter(|p| lower(p).ends_with(ext)) {
                    let archive = game.archive(path)?;
                    for e in archive.entries() {
                        if is_alias(&e.path) {
                            continue;
                        }
                        index.insert(
                            (class, key_of(&e.path).to_string()),
                            Place::Archive {
                                file: path.to_string(),
                                entry: e.clone(),
                            },
                        );
                    }
                }
            }
            for f in &files {
                let Some((dir, _)) = f.path.split_once('/') else {
                    continue;
                };
                if lower(dir).starts_with(prefix) && !is_alias(&f.path) {
                    index.insert(
                        (class, key_of(&f.path).to_string()),
                        Place::Loose(f.path.clone()),
                    );
                }
            }
        }
        Ok(GameSounds {
            game: game.clone(),
            index,
            cache: RefCell::new(VecDeque::new()),
        })
    }

    /// The indexed names of a class, sorted.
    pub fn names(&self, class: Class) -> impl Iterator<Item = &str> {
        let mut v: Vec<&str> = self
            .index
            .keys()
            .filter(|(c, _)| *c == class)
            .map(|(_, n)| n.as_str())
            .collect();
        v.sort_unstable();
        v.into_iter()
    }

    /// The archive or loose file a name comes from, as a game path.
    pub fn source_of(&self, class: Class, name: &str) -> Option<&str> {
        match self.index.get(&(class, name.to_string()))? {
            Place::Archive { file, .. } => Some(file),
            Place::Loose(path) => Some(path),
        }
    }

    fn load(&self, place: &Place) -> Option<Vec<u8>> {
        match place {
            Place::Loose(path) => self.game.read(path).ok(),
            Place::Archive { file, entry } => {
                let mut f = self.game.open_file(file).ok()?;
                f.seek(SeekFrom::Start(entry.offset)).ok()?;
                let mut buf = vec![0; entry.size as usize];
                f.read_exact(&mut buf).ok()?;
                Some(buf)
            }
        }
    }
}

impl SoundFiles for GameSounds {
    fn find(&self, class: Class, name: &str) -> Option<Arc<[u8]>> {
        let key = (class, name.to_string());
        if let Some((_, data)) = self.cache.borrow().iter().find(|(k, _)| *k == key) {
            return Some(data.clone());
        }
        let data: Arc<[u8]> = self.load(self.index.get(&key)?)?.into();
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= CACHE_LEN {
            cache.pop_front();
        }
        cache.push_back((key, data.clone()));
        Some(data)
    }
}
