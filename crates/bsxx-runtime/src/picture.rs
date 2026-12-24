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
/// Additive.
pub const BLEND_ADD: u8 = 3;
/// Grey tint: the destination moves towards its own grey value.
pub const BLEND_GREY: u8 = 4;
pub const BLEND_SCREEN: u8 = 5;
/// Soft light, gamma form.
pub const BLEND_SOFT: u8 = 6;
pub const BLEND_LINEAR_LIGHT: u8 = 7;
pub const BLEND_MULTIPLY: u8 = 8;
/// Darkens by the source alpha; the source colour is ignored.
pub const BLEND_DARKEN: u8 = 9;
pub const BLEND_BURN: u8 = 10;
/// Linear dodge.
pub const BLEND_DODGE: u8 = 11;
/// The highest mode the compositor knows.
pub const BLEND_MAX: u8 = 11;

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
    /// Opacity of the part itself, 255 when opaque; it is combined with the
    /// layer's alpha when drawn.
    pub opacity: u8,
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
                opacity: 255,
            }],
        }
    }

    /// Parts loaded from a file take the mode and opacity of their header
    /// (Read). The data checked has mode 2 in every picture with an alpha
    /// plane and mode 0 in the others.
    pub fn from_frames(f: bsg::Frames) -> Picture {
        let parts = f
            .images
            .into_iter()
            .map(|img| Part {
                x: img.offset_x,
                y: img.offset_y,
                width: img.width,
                height: img.height,
                rgba: img.rgba,
                blend: img.blend_mode,
                opacity: img.opacity,
            })
            .collect::<Vec<_>>();
        // A plain file is its own canvas; a composition has the size of its
        // header, also when it holds one frame only (a character picture is
        // such a file: its parts sit inside a larger canvas). A canvas of
        // size 0 falls back to the first part.
        let (width, height) = match parts.first() {
            Some(p) if f.width == 0 || f.height == 0 => (p.width, p.height),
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

    /// The bytes of a keyframe script, by its file name with extension
    /// (the engine adds nothing to the name a script gives).
    fn script(&mut self, name: &str) -> Option<Vec<u8>> {
        let _ = name;
        None
    }

    /// The bytes of an embedded Lua script (`embed*.bsa`), by its name
    /// without extension.
    fn embed(&mut self, name: &str) -> Option<Vec<u8>> {
        let _ = name;
        None
    }

    /// A loose file of the game folder by name (`bsxx.cfg`, a font file).
    fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        let _ = name;
        None
    }

    /// The hit mask of an 8-bit picture by name: a pixel with a non-zero
    /// palette index is a hit. `None` when there is no such picture or it
    /// is not 8-bit.
    fn hit_mask(&mut self, name: &str) -> Option<HitMask> {
        let _ = name;
        None
    }

    /// The palette indices of an 8-bit picture by name. `None` when there
    /// is no such picture or it is not 8-bit.
    fn index_map(&mut self, name: &str) -> Option<IndexMap> {
        let _ = name;
        None
    }

    /// The names of all pictures, in the order of the original's name table
    /// (sorted by code unit, exact spelling). Empty when the source cannot
    /// list them.
    fn picture_names(&mut self) -> Vec<String> {
        Vec::new()
    }
}

/// The palette indices of an 8-bit picture (the plain map's hit table: the
/// index of a pixel is the number of the place there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexMap {
    pub width: u32,
    pub height: u32,
    /// Rows top-down.
    pub idx: Vec<u8>,
}

impl IndexMap {
    /// The index at a point as a signed byte (the engine reads it so), or
    /// -1 outside the picture.
    pub fn at(&self, x: i32, y: i32) -> i32 {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return -1;
        }
        self.idx[y as usize * self.width as usize + x as usize] as i8 as i32
    }
}

/// Which pixels of a button count as under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitMask {
    pub width: u32,
    pub height: u32,
    /// Rows top-down.
    pub hit: Vec<bool>,
}

impl HitMask {
    /// Whether the point (relative to the picture's top-left) is a hit.
    pub fn at(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return false;
        }
        self.hit[y as usize * self.width as usize + x as usize]
    }
}

/// Pictures held in memory, for tests.
#[derive(Debug, Default)]
pub struct MemAssets {
    pub pictures: HashMap<String, Picture>,
    pub scripts: HashMap<String, Vec<u8>>,
    pub files: HashMap<String, Vec<u8>>,
    pub masks: HashMap<String, HitMask>,
    pub index_maps: HashMap<String, IndexMap>,
    /// Embedded Lua scripts.
    pub embeds: HashMap<String, Vec<u8>>,
}

impl MemAssets {
    pub fn new() -> MemAssets {
        MemAssets::default()
    }

    pub fn add(&mut self, name: &str, picture: Picture) {
        self.pictures.insert(name.to_string(), picture);
    }

    /// Adds a keyframe script.
    pub fn add_script(&mut self, name: &str, text: &str) {
        self.scripts
            .insert(name.to_string(), text.as_bytes().to_vec());
    }
}

impl Assets for MemAssets {
    fn picture(&mut self, name: &str) -> Option<Picture> {
        self.pictures.get(name).cloned()
    }

    fn script(&mut self, name: &str) -> Option<Vec<u8>> {
        self.scripts.get(name).cloned()
    }

    fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        self.files.get(name).cloned()
    }

    fn embed(&mut self, name: &str) -> Option<Vec<u8>> {
        self.embeds.get(name).cloned()
    }

    fn hit_mask(&mut self, name: &str) -> Option<HitMask> {
        self.masks.get(name).cloned()
    }

    fn index_map(&mut self, name: &str) -> Option<IndexMap> {
        self.index_maps.get(name).cloned()
    }

    fn picture_names(&mut self) -> Vec<String> {
        let mut v: Vec<String> = self.pictures.keys().cloned().collect();
        v.sort();
        v
    }
}

/// Where one name is stored: archive and path inside it.
type Place = (String, String);

/// The lookup table of picture names.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StemIndex {
    /// Stem to place, exact spelling.
    exact: HashMap<String, Place>,
    /// ASCII-lower-case stem to place (a leniency: the original's table
    /// compares names exactly, Read).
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
        if let (false, Some(target)) = (stem.is_empty(), bsxx_format::link::target(text.as_bytes()))
        {
            self.links.push((stem.to_string(), target));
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

    /// Every registered stem, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.exact.keys().cloned().collect();
        v.sort();
        v
    }

    /// Looks a stem up exactly. The flag is true when only the
    /// case-insensitive match worked (the original has no such fallback and
    /// would report the name as not registered).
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
    /// Keyframe scripts by lower-case file name; built on first use.
    scripts: Option<HashMap<String, Place>>,
    /// Embedded scripts by lower-case stem; built on first use.
    embeds: Option<HashMap<String, Place>>,
}

/// Whether a file name is an archive of keyframe scripts: `anm*` or
/// `define*` with the extension `.bsa` or `.mod`, ignoring case.
fn is_script_archive(path: &str) -> bool {
    let file = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    (file.starts_with("anm") || file.starts_with("define"))
        && (file.ends_with(".bsa") || file.ends_with(".mod"))
}

impl GameAssets {
    pub fn new(game: GameFiles) -> GameAssets {
        GameAssets {
            game,
            index: None,
            scripts: None,
            embeds: None,
        }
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

impl GameAssets {
    /// File names and stems of the script archives; a name seen again later
    /// replaces the earlier one. Loose folders are not searched.
    fn build_scripts(&self) -> HashMap<String, Place> {
        let mut map = HashMap::new();
        let Ok(files) = self.game.files() else {
            return map;
        };
        let mut paths: Vec<String> = files
            .into_iter()
            .map(|f| f.path)
            .filter(|p| is_script_archive(p))
            .collect();
        paths.sort_by_key(|p| p.to_ascii_lowercase());
        for path in paths {
            let Ok(archive) = self.game.archive(&path) else {
                continue;
            };
            for e in archive.entries() {
                let file = e.path.rsplit(['/', '\\']).next().unwrap_or(&e.path);
                let place = (path.clone(), e.path.clone());
                // Scripts name their file without the extension (the game's
                // data has `.txt`), like pictures: the stem is a key too.
                map.insert(entry_stem(file).to_ascii_lowercase(), place.clone());
                map.insert(file.to_ascii_lowercase(), place);
            }
        }
        map
    }
}

impl GameAssets {
    /// The stems of the `embed*.bsa` archives; a stem seen again later
    /// replaces the earlier one. Loose folders are not searched.
    fn build_embeds(&self) -> HashMap<String, Place> {
        let mut map = HashMap::new();
        let Ok(files) = self.game.files() else {
            return map;
        };
        let mut paths: Vec<String> = files
            .into_iter()
            .map(|f| f.path)
            .filter(|p| {
                let file = p
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(p)
                    .to_ascii_lowercase();
                file.starts_with("embed") && file.ends_with(".bsa")
            })
            .collect();
        paths.sort_by_key(|p| p.to_ascii_lowercase());
        for path in paths {
            let Ok(archive) = self.game.archive(&path) else {
                continue;
            };
            for e in archive.entries() {
                let place = (path.clone(), e.path.clone());
                map.insert(entry_stem(&e.path).to_ascii_lowercase(), place);
            }
        }
        map
    }
}

impl Assets for GameAssets {
    fn embed(&mut self, name: &str) -> Option<Vec<u8>> {
        if self.embeds.is_none() {
            self.embeds = Some(self.build_embeds());
        }
        // A leniency: the case of names is not looked at.
        let (arc, path) = self.embeds.as_ref()?.get(&name.to_ascii_lowercase())?;
        let mut archive = self.game.archive(arc).ok()?;
        archive.read_path(path).ok()?
    }

    fn script(&mut self, name: &str) -> Option<Vec<u8>> {
        if self.scripts.is_none() {
            self.scripts = Some(self.build_scripts());
        }
        // A leniency: the original's table compares names exactly (Read).
        let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let (arc, path) = self.scripts.as_ref()?.get(&file.to_ascii_lowercase())?;
        let mut archive = self.game.archive(arc).ok()?;
        archive.read_path(path).ok()?
    }

    fn picture(&mut self, name: &str) -> Option<Picture> {
        if self.index.is_none() {
            self.index = Some(self.build_index());
        }
        let ((arc, path), _guess) = self.index.as_ref()?.find(name)?;
        let mut archive = self.game.archive(arc).ok()?;
        let data = archive.read_path(path).ok()??;
        if !bsg::is_picture(&data) {
            return None;
        }
        bsg::decode_all(&data).ok().map(Picture::from_frames)
    }

    fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        self.game.read(name).ok()
    }

    fn picture_names(&mut self) -> Vec<String> {
        if self.index.is_none() {
            self.index = Some(self.build_index());
        }
        self.index
            .as_ref()
            .map(StemIndex::names)
            .unwrap_or_default()
    }

    fn hit_mask(&mut self, name: &str) -> Option<HitMask> {
        if self.index.is_none() {
            self.index = Some(self.build_index());
        }
        let ((arc, path), _guess) = self.index.as_ref()?.find(name)?;
        let mut archive = self.game.archive(arc).ok()?;
        let data = archive.read_path(path).ok()??;
        let (width, height, idx) = bsg::decode_indices(&data).ok()??;
        Some(HitMask {
            width,
            height,
            hit: idx.iter().map(|&i| i != 0).collect(),
        })
    }

    fn index_map(&mut self, name: &str) -> Option<IndexMap> {
        if self.index.is_none() {
            self.index = Some(self.build_index());
        }
        let ((arc, path), _guess) = self.index.as_ref()?.find(name)?;
        let mut archive = self.game.archive(arc).ok()?;
        let data = archive.read_path(path).ok()??;
        let (width, height, idx) = bsg::decode_indices(&data).ok()??;
        Some(IndexMap { width, height, idx })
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
            // Read: the digits are red, green, blue, alpha in this order.
            return solid(v.to_be_bytes());
        }
    }
    if name.starts_with('|') {
        return None;
    }
    assets.picture(name)
}
