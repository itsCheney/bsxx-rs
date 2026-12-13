//! Pictures and where they come from.

use bsxx_format::bsg;
use bsxx_format::game::GameFiles;
use std::collections::HashMap;

/// Blend mode of a picture drawn onto the canvas: copy.
pub const BLEND_COPY: u8 = 0;
/// Colour key: pixels with alpha 0 are skipped, the rest are copied.
pub const BLEND_KEY: u8 = 1;
/// Alpha blend.
pub const BLEND_ALPHA: u8 = 2;

/// One drawn piece of a picture: straight-alpha RGBA, rows top-down, placed
/// by its own offset inside the picture's canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub blend: u8,
}

/// A decoded picture: a canvas size and the parts drawn onto it in order
/// (the first at the bottom). A plain graphics file has one part; a
/// composition has one per frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Canvas size; for a plain graphics file, the size of its one part.
    pub width: u32,
    pub height: u32,
    pub parts: Vec<Part>,
}

impl Picture {
    /// A picture of one colour.
    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Picture {
        Picture {
            width,
            height,
            parts: vec![Part {
                x: 0,
                y: 0,
                width,
                height,
                rgba: rgba.repeat(width as usize * height as usize),
                blend: BLEND_ALPHA,
            }],
        }
    }

    /// Guess: parts loaded from a file are alpha-blended. The mode a loaded
    /// image gets in the original was not read.
    pub fn from_frames(f: bsg::Frames) -> Picture {
        let single = f.images.len() == 1;
        let parts = f
            .images
            .into_iter()
            .map(|img| Part {
                x: img.offset_x,
                y: img.offset_y,
                width: img.width,
                height: img.height,
                rgba: img.rgba,
                blend: BLEND_ALPHA,
            })
            .collect::<Vec<_>>();
        // A plain file is its own canvas; a composition has the size of its
        // header.
        let (width, height) = match parts.first() {
            Some(p) if single => (p.width, p.height),
            _ => (f.width, f.height),
        };
        Picture {
            width,
            height,
            parts,
        }
    }

    /// The first part, if any.
    pub fn first(&self) -> Option<&Part> {
        self.parts.first()
    }
}

/// Where pictures are looked up by file name.
pub trait Assets {
    /// The picture of a file, by name without folder or extension.
    fn picture(&mut self, name: &str) -> Option<Picture>;
}

/// Pictures held in memory, for tests.
#[derive(Debug, Default)]
pub struct MemAssets {
    pub pictures: HashMap<String, Picture>,
}

impl MemAssets {
    pub fn new() -> MemAssets {
        MemAssets::default()
    }

    pub fn add(&mut self, name: &str, picture: Picture) {
        self.pictures.insert(name.to_string(), picture);
    }
}

impl Assets for MemAssets {
    fn picture(&mut self, name: &str) -> Option<Picture> {
        self.pictures.get(name).cloned()
    }
}

/// Where one name is stored: archive and path inside it.
type Place = (String, String);

/// The lookup table of picture names.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StemIndex {
    /// Stem to place, exact spelling.
    exact: HashMap<String, Place>,
    /// ASCII-lower-case stem to place (Guess: the original may be case
    /// sensitive).
    lower: HashMap<String, Place>,
    /// Link stem to the target stem its text names.
    links: Vec<(String, String)>,
}

/// The name of an entry without folders, cut at its first dot.
pub fn entry_stem(path: &str) -> &str {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.split('.').next().unwrap_or(file)
}

impl StemIndex {
    pub fn new() -> StemIndex {
        StemIndex::default()
    }

    /// Registers a file; a stem seen again replaces the earlier one.
    pub fn add(&mut self, archive: &str, path: &str) {
        let stem = entry_stem(path);
        if stem.is_empty() {
            return;
        }
        let place = (archive.to_string(), path.to_string());
        self.lower.insert(stem.to_ascii_lowercase(), place.clone());
        self.exact.insert(stem.to_string(), place);
    }

    /// Registers a `.link` file with its text.
    pub fn add_link(&mut self, path: &str, text: &str) {
        let stem = entry_stem(path);
        let target = text.trim_matches([' ', '\t', '\r', '\n', '\0']);
        if !stem.is_empty() && !target.is_empty() {
            self.links.push((stem.to_string(), target.to_string()));
        }
    }

    /// Makes every link stem an alias of its target's place, repeating until
    /// nothing more resolves (so chains and loops end).
    pub fn resolve_links(&mut self) {
        let mut pending = std::mem::take(&mut self.links);
        loop {
            let before = pending.len();
            let mut rest = Vec::new();
            for (stem, target) in pending {
                match self.exact.get(&target).cloned() {
                    Some(place) => {
                        self.lower.insert(stem.to_ascii_lowercase(), place.clone());
                        self.exact.insert(stem, place);
                    }
                    None => rest.push((stem, target)),
                }
            }
            pending = rest;
            if pending.is_empty() || pending.len() == before {
                break;
            }
        }
        // What is left points at nothing.
        self.links = pending;
    }

    /// Looks a stem up exactly. The flag is true when only the
    /// case-insensitive match worked (Guess).
    pub fn find(&self, name: &str) -> Option<(&Place, bool)> {
        if let Some(p) = self.exact.get(name) {
            return Some((p, false));
        }
        self.lower
            .get(&name.to_ascii_lowercase())
            .map(|p| (p, true))
    }
}

/// Whether a file name is one of the game's graphics archives:
/// `graphics*.bsa`, ignoring case.
fn is_graphics_archive(path: &str) -> bool {
    let file = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    file.starts_with("graphics") && file.ends_with(".bsa")
}

/// Pictures from the archives of a game folder or disc image.
pub struct GameAssets {
    game: GameFiles,
    /// Built on first use.
    index: Option<StemIndex>,
}

impl GameAssets {
    pub fn new(game: GameFiles) -> GameAssets {
        GameAssets { game, index: None }
    }

    /// Stems of all graphics archives in the order the original scans them
    /// (by name, ignoring case); the last of equal stems wins. Loose folders
    /// and other archives are not looked at.
    fn build_index(&self) -> StemIndex {
        let mut index = StemIndex::new();
        let Ok(files) = self.game.files() else {
            return index;
        };
        let mut paths: Vec<String> = files
            .into_iter()
            .map(|f| f.path)
            .filter(|p| is_graphics_archive(p))
            .collect();
        paths.sort_by_key(|p| p.to_ascii_lowercase());
        for path in paths {
            let Ok(mut archive) = self.game.archive(&path) else {
                continue;
            };
            let entries: Vec<_> = archive.entries().to_vec();
            for e in &entries {
                if e.path.to_ascii_lowercase().ends_with(".link") {
                    if let Ok(data) = archive.read(e) {
                        let text = String::from_utf8_lossy(&data).into_owned();
                        index.add_link(&e.path, &text);
                    }
                } else {
                    index.add(&path, &e.path);
                }
            }
        }
        index.resolve_links();
        index
    }
}

impl Assets for GameAssets {
    fn picture(&mut self, name: &str) -> Option<Picture> {
        if self.index.is_none() {
            self.index = Some(self.build_index());
        }
        let ((arc, path), _guess) = self.index.as_ref()?.find(name)?;
        let mut archive = self.game.archive(arc).ok()?;
        let data = archive.read_path(path).ok()??;
        if !bsg::is_bsg(&data) {
            return None;
        }
        bsg::decode_all(&data).ok().map(Picture::from_frames)
    }
}

/// Looks up a picture, handling the special names first: `black`, `white`,
/// `transparent` and `*RRGGBBAA` are screen-sized solids. `reserved` is not a
/// picture and gives `None`, like a name that is not found; so does a
/// `|` composite name, which is not supported.
pub fn load_picture(
    assets: &mut dyn Assets,
    name: &str,
    screen_w: u32,
    screen_h: u32,
) -> Option<Picture> {
    let solid = |c: [u8; 4]| Some(Picture::solid(screen_w, screen_h, c));
    match name {
        "black" => return solid([0, 0, 0, 255]),
        "white" => return solid([255, 255, 255, 255]),
        "transparent" => return solid([0, 0, 0, 0]),
        "reserved" => return None,
        _ => {}
    }
    if let Some(hex) = name.strip_prefix('*') {
        if hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let v = u32::from_str_radix(hex, 16).ok()?;
            // Guess: the digits are red, green, blue, alpha in this order.
            return solid(v.to_be_bytes());
        }
    }
    if name.starts_with('|') {
        return None;
    }
    assets.picture(name)
}
