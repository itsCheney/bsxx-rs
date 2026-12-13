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

/// A decoded picture: straight-alpha RGBA, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub rgba: Vec<u8>,
    pub blend: u8,
    /// Number of frames; only 1 for now.
    pub frames: u32,
}

impl Picture {
    /// A picture of one colour.
    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Picture {
        Picture {
            width,
            height,
            offset_x: 0,
            offset_y: 0,
            rgba: rgba.repeat(width as usize * height as usize),
            blend: BLEND_ALPHA,
            frames: 1,
        }
    }

    /// Guess: a picture loaded from a file is alpha-blended. The mode a
    /// loaded image gets in the original was not read.
    pub fn from_image(img: bsg::Image) -> Picture {
        Picture {
            width: img.width,
            height: img.height,
            offset_x: img.offset_x,
            offset_y: img.offset_y,
            rgba: img.rgba,
            blend: BLEND_ALPHA,
            frames: 1,
        }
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

/// Pictures from the archives of a game folder or disc image.
pub struct GameAssets {
    game: GameFiles,
    /// Lower-case file stem to (archive, path inside it); built on first use.
    index: Option<HashMap<String, (String, String)>>,
}

impl GameAssets {
    pub fn new(game: GameFiles) -> GameAssets {
        GameAssets { game, index: None }
    }

    fn build_index(&self) -> HashMap<String, (String, String)> {
        let mut index = HashMap::new();
        let Ok(files) = self.game.files() else {
            return index;
        };
        for f in files {
            if !f.path.to_ascii_lowercase().ends_with(".bsa") {
                continue;
            }
            let Ok(archive) = self.game.archive(&f.path) else {
                continue;
            };
            for e in archive.entries() {
                let file = e.path.rsplit(['/', '\\']).next().unwrap_or(&e.path);
                let stem = match file.rfind('.') {
                    Some(i) if i > 0 => &file[..i],
                    _ => file,
                };
                // The first archive that has a name wins.
                index
                    .entry(stem.to_ascii_lowercase())
                    .or_insert_with(|| (f.path.clone(), e.path.clone()));
            }
        }
        index
    }
}

impl Assets for GameAssets {
    fn picture(&mut self, name: &str) -> Option<Picture> {
        if self.index.is_none() {
            self.index = Some(self.build_index());
        }
        let (arc, path) = self.index.as_ref()?.get(&name.to_ascii_lowercase())?;
        let mut archive = self.game.archive(arc).ok()?;
        let data = archive.read_path(path).ok()??;
        if !bsg::is_bsg(&data) {
            return None;
        }
        bsg::decode(&data).ok().map(Picture::from_image)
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
