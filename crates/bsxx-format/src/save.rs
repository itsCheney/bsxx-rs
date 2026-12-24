//! Save files of the original engine: `common.dat` and the slot files
//! `no%03d`, and the hash that binds them to a script.
//!
//! Every save file starts with 32 ASCII bytes: the lowercase hex MD5 of the
//! script's code section as stored on disk ([`Script::save_hash`]). The rest
//! is raw little-endian structs written one after another, with no framing:
//! several arrays have no length in the file, so the reader needs a layout
//! ([`CommonLayout`], [`SlotLayout`]) that says how long they are.
//!
//! Both layouts were read from the program and checked on the real files
//! listed in docs/saves.md. Reading and writing are
//! byte-exact: what is not understood is kept as raw values.

use crate::bytes::Error;
use crate::script::Script;
use crate::Result;
use md5::{Digest, Md5};

/// Engine generation, as far as it changes the save layout.
///
/// `G2012` (特別授業3SLG) has the Lua blocks and the data tables, ten single
/// switch bytes in `common.dat`, a shorter slot info record and system state,
/// and no flag tables.
/// `G2014` (2014 to 2018 builds) has no Lua and no label field in the VM
/// state. `G2020` (支配の教壇II's 2020 build) has the label field but no Lua.
/// `G2022` (2022 and later) adds the Lua blocks. From 2014 on the slot system
/// state starts with a 9-u32 play-time block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SaveGeneration {
    G2012,
    G2014,
    G2020,
    G2022,
}

impl SaveGeneration {
    /// Whether this generation has the Lua blocks.
    pub fn has_lua(self) -> bool {
        matches!(self, SaveGeneration::G2012 | SaveGeneration::G2022)
    }

    /// Whether the VM state has the label field.
    pub fn has_label(self) -> bool {
        !matches!(self, SaveGeneration::G2012 | SaveGeneration::G2014)
    }

    /// Length of the slot info record: 2012 has no flag word and no label.
    pub fn info_len(self) -> usize {
        match self {
            SaveGeneration::G2012 => SLOT_INFO_LEN_2012,
            _ => SLOT_INFO_LEN,
        }
    }

    /// Parse `2012`, `2014`, `2016`, `2018`, `2020`, `2022` or `g2014` and so on.
    /// 2014, 2016 and 2018 are the no-label generation `G2014`.
    pub fn parse(s: &str) -> Option<SaveGeneration> {
        match s.trim_start_matches(['g', 'G']) {
            "2012" => Some(SaveGeneration::G2012),
            "2014" | "2016" | "2018" => Some(SaveGeneration::G2014),
            "2020" => Some(SaveGeneration::G2020),
            "2022" => Some(SaveGeneration::G2022),
            _ => None,
        }
    }
}

impl std::fmt::Display for SaveGeneration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SaveGeneration::G2012 => "2012",
            SaveGeneration::G2014 => "2014-18",
            SaveGeneration::G2020 => "2020",
            SaveGeneration::G2022 => "2022+",
        })
    }
}

impl Script {
    /// The 32 lowercase hex digits the engine writes at the start of every
    /// save file: the MD5 of the code section bytes as they sit on disk.
    /// When the script file is stored inverted the engine hashes the
    /// inverted bytes, so they are inverted back here first.
    pub fn save_hash(&self) -> [u8; 32] {
        let mut md5 = Md5::new();
        if self.inverted {
            let inv: Vec<u8> = self.code().iter().map(|b| !b).collect();
            md5.update(&inv);
        } else {
            md5.update(self.code());
        }
        let digest = md5.finalize();
        let mut out = [0u8; 32];
        for (i, b) in digest.iter().enumerate() {
            out[i * 2] = HEX[(b >> 4) as usize];
            out[i * 2 + 1] = HEX[(b & 15) as usize];
        }
        out
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The hash of a save file, as text (lossy when it is not ASCII).
pub fn hash_text(hash: &[u8; 32]) -> String {
    String::from_utf8_lossy(hash).into_owned()
}

// ---------------------------------------------------------------------
// byte helpers

#[derive(Clone)]
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn left(&self) -> usize {
        self.data.len() - self.pos
    }

    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8]> {
        if n > self.left() {
            return Err(Error::Truncated {
                what,
                offset: self.pos,
            });
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self, what: &'static str) -> Result<u8> {
        Ok(self.take(1, what)?[0])
    }

    fn u32(&mut self, what: &'static str) -> Result<u32> {
        let b = self.take(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32(&mut self, what: &'static str) -> Result<i32> {
        Ok(self.u32(what)? as i32)
    }

    fn f32(&mut self, what: &'static str) -> Result<f32> {
        Ok(f32::from_bits(self.u32(what)?))
    }

    fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N]> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N, what)?);
        Ok(a)
    }

    /// A u32 count of elements of `elem` bytes, checked against what is left.
    fn count(&mut self, elem: usize, what: &'static str) -> Result<usize> {
        let at = self.pos;
        let n = self.u32(what)? as usize;
        if n.checked_mul(elem).is_none_or(|b| b > self.left()) {
            return Err(Error::Truncated { what, offset: at });
        }
        Ok(n)
    }

    /// u32 count, then that many bytes.
    fn bytes_vec(&mut self, what: &'static str) -> Result<Vec<u8>> {
        let n = self.count(1, what)?;
        Ok(self.take(n, what)?.to_vec())
    }

    fn i32_vec(&mut self, what: &'static str) -> Result<Vec<i32>> {
        let n = self.count(4, what)?;
        (0..n).map(|_| self.i32(what)).collect()
    }

    fn u32_vec(&mut self, what: &'static str) -> Result<Vec<u32>> {
        let n = self.count(4, what)?;
        (0..n).map(|_| self.u32(what)).collect()
    }

    /// u32 count of UTF-16 units, then the units.
    fn wstring(&mut self, what: &'static str) -> Result<Vec<u16>> {
        let n = self.count(2, what)?;
        Ok(self
            .take(n * 2, what)?
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect())
    }

    fn pair_vec(&mut self, what: &'static str) -> Result<Vec<([u16; 2], u32)>> {
        let n = self.count(8, what)?;
        (0..n)
            .map(|_| {
                let k = self.take(4, what)?;
                let v = self.u32(what)?;
                Ok((key_of(k), v))
            })
            .collect()
    }

    fn tables(&mut self, what: &'static str) -> Result<Vec<TableCells>> {
        let n = self.count(8, what)?;
        (0..n)
            .map(|_| {
                let at = self.pos;
                let (columns, rows) = (self.u32(what)?, self.u32(what)?);
                let cells = (columns as usize)
                    .checked_mul(rows as usize)
                    .filter(|c| c.checked_mul(8).is_some_and(|b| b <= self.left()))
                    .ok_or(Error::Truncated { what, offset: at })?;
                let values = self
                    .take(cells * 8, what)?
                    .chunks_exact(8)
                    .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                Ok(TableCells {
                    columns,
                    rows,
                    values,
                })
            })
            .collect()
    }
}

fn key_of(b: &[u8]) -> [u16; 2] {
    [
        u16::from_le_bytes([b[0], b[1]]),
        u16::from_le_bytes([b[2], b[3]]),
    ]
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.u32(v as u32);
    }
    fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
    fn raw(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
    fn bytes_vec(&mut self, b: &[u8]) {
        self.u32(b.len() as u32);
        self.raw(b);
    }
    fn i32_vec(&mut self, v: &[i32]) {
        self.u32(v.len() as u32);
        v.iter().for_each(|&x| self.i32(x));
    }
    fn u32_vec(&mut self, v: &[u32]) {
        self.u32(v.len() as u32);
        v.iter().for_each(|&x| self.u32(x));
    }
    fn wstring(&mut self, s: &[u16]) {
        self.u32(s.len() as u32);
        s.iter().for_each(|u| self.raw(&u.to_le_bytes()));
    }
    fn pair_vec(&mut self, v: &[([u16; 2], u32)]) {
        self.u32(v.len() as u32);
        for (k, x) in v {
            self.raw(&k[0].to_le_bytes());
            self.raw(&k[1].to_le_bytes());
            self.u32(*x);
        }
    }
    fn tables(&mut self, t: &[TableCells]) {
        self.u32(t.len() as u32);
        for n in t {
            self.u32(n.columns);
            self.u32(n.rows);
            for v in &n.values {
                self.raw(&v.to_le_bytes());
            }
        }
    }
}

/// A Lua table written as source text by the engine's `OutputData`:
/// a u32 length and that many bytes, in the encoding of the script. The raw bytes are kept so
/// that writing gives the same file back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LuaText {
    pub raw: Vec<u8>,
}

impl LuaText {
    pub fn from_text(s: &str) -> LuaText {
        LuaText {
            raw: encoding_rs::SHIFT_JIS.encode(s).0.into_owned(),
        }
    }

    /// The text: UTF-8 when the bytes are that, else Shift-JIS.
    pub fn text(&self) -> String {
        match std::str::from_utf8(&self.raw) {
            Ok(t) => t.to_string(),
            Err(_) => encoding_rs::SHIFT_JIS.decode(&self.raw).0.into_owned(),
        }
    }
}

/// The cells of a data table (see [`crate::datadb`]), column by column. The
/// layout was read from the program only.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCells {
    pub columns: u32,
    pub rows: u32,
    pub values: Vec<f64>,
}

/// An entry of the optional "unlock" block of `common.dat`: a narrow name
/// and a u32 value. The layout was read from the program only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockEntry {
    pub name: Vec<u8>,
    pub value: u32,
}

// ---------------------------------------------------------------------
// common.dat

/// The switch bytes of the 2012 `common.dat`.
const SWITCHES_2012: usize = 10;

/// What `common.dat` does not record about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommonLayout {
    pub generation: SaveGeneration,
    /// Item 15: bytes of the select-window type vector (no length in file).
    pub option_types: usize,
    /// Item 31: entries of the per-character voice map (no count in file).
    pub voice_chars: usize,
    /// Item 33: bytes of the window manager block (no count in file).
    pub windows: usize,
    /// Item 18: the cells of the common data tables are present: always in
    /// 2012, else when the game has data tables (read from the program only).
    pub tables: bool,
    /// Item 19: the "unlock" block is present (read from the program only).
    pub unlock: bool,
}

impl CommonLayout {
    pub fn new(generation: SaveGeneration) -> CommonLayout {
        CommonLayout {
            generation,
            option_types: 2,
            voice_chars: 5,
            windows: 3,
            tables: generation == SaveGeneration::G2012,
            unlock: false,
        }
    }

    /// Find the layout whose parse ends exactly at the end of `data`.
    ///
    /// Tries `G2022` (Lua blob present) and the no-Lua form, option types
    /// 0 to 16, voice characters 0 to 32, windows 0 to 8, data tables off;
    /// then `G2012` with 2 option types, data tables and up to 16 windows.
    /// A layout is only accepted when the flag table is empty and every
    /// voice map key is two printable ASCII characters. The no-Lua form is
    /// reported as `G2014`, the older name: `common.dat` has no label field,
    /// so it does not tell `G2014` from `G2020`. When
    /// several layouts fit, the one with the fewest windows wins if that
    /// is unique; otherwise the result is an error. (Not needed on the
    /// three real files, each of which fits exactly one layout.)
    pub fn guess(data: &[u8]) -> Result<CommonLayout> {
        CommonLayout::guess_with_unlock(data, false)
    }

    /// Like [`CommonLayout::guess`], with the "unlock" block (item 19) on or
    /// off. The file does not say whether it is there: it is when the game's
    /// achievement database loads.
    pub fn guess_with_unlock(data: &[u8], unlock: bool) -> Result<CommonLayout> {
        let mut found: Vec<(CommonLayout, CommonSave)> = Vec::new();
        let mut attempt = |l: CommonLayout| {
            if let Ok(s) = CommonSave::read(data, &l) {
                let keys_ok = s
                    .voice_map
                    .iter()
                    .all(|(k, _, _)| k.iter().all(|&u| (0x20..0x7f).contains(&u)));
                if s.flag_table.count == 0 && keys_ok {
                    found.push((l, s));
                }
            }
        };
        for generation in [SaveGeneration::G2022, SaveGeneration::G2014] {
            for option_types in 0..=16 {
                for voice_chars in 0..=32 {
                    for windows in 0..=8 {
                        attempt(CommonLayout {
                            generation,
                            option_types,
                            voice_chars,
                            windows,
                            tables: false,
                            unlock,
                        });
                    }
                }
            }
        }
        for voice_chars in 0..=32 {
            for windows in 0..=16 {
                attempt(CommonLayout {
                    voice_chars,
                    windows,
                    unlock,
                    ..CommonLayout::new(SaveGeneration::G2012)
                });
            }
        }
        match found.len() {
            0 => Err(Error::Invalid(
                "no layout fits: the file does not end where the parse ends".into(),
            )),
            1 => Ok(found[0].0),
            _ => {
                let best = found.iter().min_by_key(|(l, _)| l.windows).unwrap();
                let ties = found
                    .iter()
                    .filter(|(l, _)| l.windows == best.0.windows)
                    .count();
                if ties == 1 {
                    Ok(best.0)
                } else {
                    Err(Error::Invalid(format!(
                        "{} layouts fit and the window count does not settle it",
                        found.len()
                    )))
                }
            }
        }
    }
}

/// `common.dat`: the state shared by all slots. Item numbers are those of
/// docs/saves.md. Floats are kept bit for bit.
#[derive(Debug, Clone, PartialEq)]
pub struct CommonSave {
    pub generation: SaveGeneration,
    /// 1: hash of the script code.
    pub hash: [u8; 32],
    /// 2: last data slot used.
    pub last_slot: u32,
    /// 3: slot screen sort mode, 0 to 3.
    pub slot_sort: u32,
    /// 4: full screen mode (0 or 1).
    pub full_screen: u32,
    pub unknown_838: u8,
    /// 6: screen change effects (wipe) switch.
    pub wipe: u32,
    /// 7: "liquid" level.
    pub liquid: u32,
    /// 8, 9: message speed and auto speed, the config screen's `1 - slider`.
    pub text_speed: f32,
    pub auto_speed: f32,
    /// 10: message window background colour, ARGB.
    pub message_bg_color: u32,
    /// 11: layer action mask, one bit per kind.
    pub layer_actions: u32,
    /// 12 to 14 in `G2012`: single bytes for blink, parts animation, cut-in
    /// animation, cut-in, auto mode, steam, the master switch of the effects,
    /// cease skip, skip unread and the voice mode (0 to 3). The three fields
    /// below are not in the file then. Empty in the other generations.
    pub switches: Vec<u8>,
    /// 12: effect switches (bit 31 gates others).
    pub option_flags: u32,
    /// 13: auto mode on, cease skip, skip unread, voice mode (0 to 3).
    pub mode_bytes: [u8; 4],
    /// 14: the config screen's BGM selector (0 normal, 1 the alternative
    /// set).
    pub bgm_selector: u32,
    /// 15: one byte per select-window type.
    pub option_types: Vec<u8>,
    /// 16, 17: per character costume table, byte 0 ("costume seen ever") of
    /// every element (one element per costume number, 0 = all costumes).
    pub costume_seen: Vec<Vec<u8>>,
    /// 18: the cells of the common data tables.
    pub tables: Option<Vec<TableCells>>,
    /// 19: optional "unlock" block.
    pub unlock: Option<Vec<UnlockEntry>>,
    /// 20: pick count of each choice, saturating at 255.
    pub choice_flags: Vec<u8>,
    /// 21: one byte per message, 1 = read.
    pub read_flags: Vec<u8>,
    /// 22: the `@` variables.
    pub globals: Vec<i32>,
    /// 23: one byte per `cg.dat` entry.
    pub cg_seen: Vec<u8>,
    /// 24: one byte per `scene.dat` entry.
    pub scene_seen: Vec<u8>,
    /// 25: Lua `StoreCommonData` text, `G2012` and `G2022`.
    pub lua: Option<LuaText>,
    /// 26: the master volume (0 to 1).
    pub master_volume: f32,
    pub bgm_volume: f32,
    pub bgm_attenuated_volume: f32,
    pub se_volume: f32,
    pub bgs_volume: f32,
    pub voice_volume: f32,
    pub bgv_volume: f32,
    pub unknown_voice_68: i32,
    /// 31: per character prefix (two UTF-16 units): volume and an unknown
    /// float, in file order.
    pub voice_map: Vec<([u16; 2], f32, f32)>,
    pub unknown_voice_70: [f32; 2],
    /// 33: one byte per registered window.
    pub window_flags: Vec<u8>,
    /// 34: museum lists. Read: each page button of the scene playlist
    /// overlay is one list, and an item is a scene of the scene list (see
    /// [`MuseumItem`]). All ten lists are playlists; no sample file has an
    /// item.
    pub museum: Vec<Vec<MuseumItem>>,
    /// 35: flag table, not in `G2012`.
    pub flag_table: FlagTable,
}

/// One item of a museum list: three little-endian words (Read in the code
/// that queues a scene). The page and the position of the scene in the
/// scene list, then a third word that the queueing code takes from its
/// caller; it is 0 for the plain add of a scene (Read: the replay adds it to the
/// scene's first label number, so it is a start offset).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MuseumItem {
    pub page: u32,
    pub index: u32,
    pub extra: u32,
}

impl MuseumItem {
    fn from_bytes(b: [u8; 12]) -> MuseumItem {
        let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        MuseumItem {
            page: w(0),
            index: w(4),
            extra: w(8),
        }
    }
}

/// Item 35. The layout behind a non-zero count is not known, so the bytes
/// after the count are kept raw (to the end of the file).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FlagTable {
    pub count: u32,
    pub rest: Vec<u8>,
}

impl CommonSave {
    /// Parse `data` with the given layout. The whole file must be used.
    pub fn read(data: &[u8], layout: &CommonLayout) -> Result<CommonSave> {
        let mut r = Reader::new(data);
        let hash = r.array::<32>("save hash")?;
        let last_slot = r.u32("last slot")?;
        let slot_sort = r.u32("slot sort")?;
        let full_screen = r.u32("common 0x834")?;
        let unknown_838 = r.u8("common 0x838")?;
        let wipe = r.u32("common 0x83c")?;
        let liquid = r.u32("liquid")?;
        let text_speed = r.f32("common 0x844")?;
        let auto_speed = r.f32("common 0x848")?;
        let message_bg_color = r.u32("message colour")?;
        let layer_actions = r.u32("common 0x850")?;
        let old = layout.generation == SaveGeneration::G2012;
        let (switches, option_flags, mode_bytes, bgm_selector) = if old {
            (r.take(SWITCHES_2012, "switches")?.to_vec(), 0, [0; 4], 0)
        } else {
            (
                Vec::new(),
                r.u32("option flags")?,
                r.array::<4>("common 0x858")?,
                r.u32("bgm selector")?,
            )
        };
        let option_types = r.take(layout.option_types, "option types")?.to_vec();
        let ng = r.count(4, "costume tables")?;
        let costume_seen = (0..ng)
            .map(|_| r.bytes_vec("costume table"))
            .collect::<Result<Vec<_>>>()?;
        let tables = if layout.tables {
            Some(r.tables("common tables")?)
        } else {
            None
        };
        let unlock = if layout.unlock {
            let n = r.count(8, "unlock")?;
            Some(
                (0..n)
                    .map(|_| {
                        let name = r.bytes_vec("unlock name")?;
                        let value = r.u32("unlock value")?;
                        Ok(UnlockEntry { name, value })
                    })
                    .collect::<Result<Vec<_>>>()?,
            )
        } else {
            None
        };
        let choice_flags = r.bytes_vec("choice flags")?;
        let read_flags = r.bytes_vec("read flags")?;
        let globals = r.i32_vec("globals")?;
        let cg_seen = r.bytes_vec("CG flags")?;
        let scene_seen = r.bytes_vec("scene flags")?;
        let lua = if layout.generation.has_lua() {
            Some(LuaText {
                raw: r.bytes_vec("Lua common data")?,
            })
        } else {
            None
        };
        let master_volume = r.f32("master volume")?;
        let bgm_volume = r.f32("bgm volume")?;
        let bgm_attenuated_volume = r.f32("bgm volume")?;
        let se_volume = r.f32("se volume")?;
        let bgs_volume = r.f32("bgs volume")?;
        let voice_volume = r.f32("voice volume")?;
        let bgv_volume = r.f32("bgv volume")?;
        let unknown_voice_68 = r.i32("voice 0x68")?;
        let voice_map = (0..layout.voice_chars)
            .map(|_| {
                let k = key_of(r.take(4, "voice map")?);
                Ok((k, r.f32("voice map")?, r.f32("voice map")?))
            })
            .collect::<Result<Vec<_>>>()?;
        let unknown_voice_70 = [r.f32("voice 0x70")?, r.f32("voice 0x74")?];
        let window_flags = r.take(layout.windows, "window flags")?.to_vec();
        let ne = r.count(4, "museum")?;
        let museum = (0..ne)
            .map(|_| {
                let s = r.count(12, "museum list")?;
                (0..s)
                    .map(|_| r.array::<12>("museum item").map(MuseumItem::from_bytes))
                    .collect()
            })
            .collect::<Result<Vec<Vec<_>>>>()?;
        let count = if old { 0 } else { r.u32("flag table")? };
        let rest = if count == 0 {
            Vec::new()
        } else {
            r.take(r.left(), "flag table")?.to_vec()
        };
        if r.left() != 0 {
            return Err(Error::Invalid(format!(
                "{} bytes left after the common data",
                r.left()
            )));
        }
        Ok(CommonSave {
            generation: layout.generation,
            hash,
            last_slot,
            slot_sort,
            full_screen,
            unknown_838,
            wipe,
            liquid,
            text_speed,
            auto_speed,
            message_bg_color,
            layer_actions,
            switches,
            option_flags,
            mode_bytes,
            bgm_selector,
            option_types,
            costume_seen,
            tables,
            unlock,
            choice_flags,
            read_flags,
            globals,
            cg_seen,
            scene_seen,
            lua,
            master_volume,
            bgm_volume,
            bgm_attenuated_volume,
            se_volume,
            bgs_volume,
            voice_volume,
            bgv_volume,
            unknown_voice_68,
            voice_map,
            unknown_voice_70,
            window_flags,
            museum,
            flag_table: FlagTable { count, rest },
        })
    }

    /// The layout this value was read with (or would be written in).
    pub fn layout(&self) -> CommonLayout {
        CommonLayout {
            generation: self.generation,
            option_types: self.option_types.len(),
            voice_chars: self.voice_map.len(),
            windows: self.window_flags.len(),
            tables: self.tables.is_some(),
            unlock: self.unlock.is_some(),
        }
    }

    /// The file bytes.
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.raw(&self.hash);
        w.u32(self.last_slot);
        w.u32(self.slot_sort);
        w.u32(self.full_screen);
        w.u8(self.unknown_838);
        w.u32(self.wipe);
        w.u32(self.liquid);
        w.f32(self.text_speed);
        w.f32(self.auto_speed);
        w.u32(self.message_bg_color);
        w.u32(self.layer_actions);
        let old = self.generation == SaveGeneration::G2012;
        if old {
            let mut b = self.switches.clone();
            b.resize(SWITCHES_2012, 0);
            w.raw(&b);
        } else {
            w.u32(self.option_flags);
            w.raw(&self.mode_bytes);
            w.u32(self.bgm_selector);
        }
        w.raw(&self.option_types);
        w.u32(self.costume_seen.len() as u32);
        for g in &self.costume_seen {
            w.bytes_vec(g);
        }
        if let Some(t) = &self.tables {
            w.tables(t);
        }
        if let Some(u) = &self.unlock {
            w.u32(u.len() as u32);
            for e in u {
                w.bytes_vec(&e.name);
                w.u32(e.value);
            }
        }
        w.bytes_vec(&self.choice_flags);
        w.bytes_vec(&self.read_flags);
        w.i32_vec(&self.globals);
        w.bytes_vec(&self.cg_seen);
        w.bytes_vec(&self.scene_seen);
        if let Some(l) = &self.lua {
            w.bytes_vec(&l.raw);
        }
        w.f32(self.master_volume);
        w.f32(self.bgm_volume);
        w.f32(self.bgm_attenuated_volume);
        w.f32(self.se_volume);
        w.f32(self.bgs_volume);
        w.f32(self.voice_volume);
        w.f32(self.bgv_volume);
        w.i32(self.unknown_voice_68);
        for (k, a, b) in &self.voice_map {
            w.raw(&k[0].to_le_bytes());
            w.raw(&k[1].to_le_bytes());
            w.f32(*a);
            w.f32(*b);
        }
        w.f32(self.unknown_voice_70[0]);
        w.f32(self.unknown_voice_70[1]);
        w.raw(&self.window_flags);
        w.u32(self.museum.len() as u32);
        for list in &self.museum {
            w.u32(list.len() as u32);
            for i in list {
                w.u32(i.page);
                w.u32(i.index);
                w.u32(i.extra);
            }
        }
        if !old {
            w.u32(self.flag_table.count);
            w.raw(&self.flag_table.rest);
        }
        w.0
    }
}

// ---------------------------------------------------------------------
// slot files

/// What a slot file does not record about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotLayout {
    pub generation: SaveGeneration,
    /// The cells of the private data tables are in the system state; the
    /// same flag as item 18 of `common.dat`.
    pub tables: bool,
    /// Number of windows after the object list (no count in the file).
    pub windows: usize,
    /// Index of the extra window, whose record is not a single state word.
    /// Not registered in the 侵蝕 files.
    pub extra_window: Option<usize>,
    /// The form of the extra window's record (ignored without one).
    pub extra_kind: ExtraWindowKind,
}

/// The record of the extra window in a slot file (Read).
///
/// `Level`: the state word and one more u32, the strip level (2018 and later
/// builds). `Gauge`: the 2014 and 2016 builds write, for the window's gauge
/// rows, the state word and then a start and a target per row; with no rows
/// nothing is written at all, not even the state word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraWindowKind {
    Level,
    Gauge { rows: usize },
}

impl SlotLayout {
    pub fn new(generation: SaveGeneration) -> SlotLayout {
        SlotLayout {
            generation,
            tables: generation == SaveGeneration::G2012,
            windows: 3,
            extra_window: None,
            extra_kind: ExtraWindowKind::Level,
        }
    }

    /// Detected: the first of `G2022`, `G2020`, `G2014` (data tables off, 3
    /// windows) and `G2012` (with data tables, 2 to 16 windows) whose body reads, whose sound lists look sane (the BGM index
    /// is -1 or small) and whose object list decodes to the end of the
    /// file; failing that, the first that reads at all. Weak: give the
    /// generation when you know it.
    pub fn guess(data: &[u8]) -> Result<SlotLayout> {
        for generation in [
            SaveGeneration::G2022,
            SaveGeneration::G2020,
            SaveGeneration::G2014,
        ] {
            let l = SlotLayout::new(generation);
            if let Ok(s) = SlotSave::read(data, &l) {
                if s.bgm_index >= -1
                    && s.bgm_index < 100_000
                    && s.looping_se.len() < 4096
                    && s.layers.is_some()
                {
                    return Ok(l);
                }
            }
        }
        for windows in 2..=16 {
            let l = SlotLayout {
                windows,
                ..SlotLayout::new(SaveGeneration::G2012)
            };
            if SlotSave::read(data, &l).is_ok_and(|s| s.layers.is_some()) {
                return Ok(l);
            }
        }
        // Nothing decodes the layers: take the first that reads at all.
        for generation in [
            SaveGeneration::G2022,
            SaveGeneration::G2020,
            SaveGeneration::G2014,
        ] {
            let l = SlotLayout::new(generation);
            if let Ok(s) = SlotSave::read(data, &l) {
                if s.bgm_index >= -1 && s.bgm_index < 100_000 && s.looping_se.len() < 4096 {
                    return Ok(l);
                }
            }
        }
        Err(Error::Invalid("no slot layout reads this file".into()))
    }
}

/// Size of the info record of a slot.
pub const SLOT_INFO_LEN: usize = 0x250;

/// The same for 2012, where the text follows the two registers.
pub const SLOT_INFO_LEN_2012: usize = 0x248;

/// The 0x250-byte record the data screen reads. The raw bytes are kept and
/// used for writing; decoded fields that differ from what `raw` holds are
/// written over them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotInfo {
    /// `%04d/%02d/%02d`, wchar[16] at +0x00.
    pub date: String,
    /// `%02d:%02d:%02d`, wchar[16] at +0x20.
    pub time: String,
    /// Value of script register 0 (`#` variable 0), +0x40.
    pub register0: u32,
    /// Value of script register 1, +0x44.
    pub register1: u32,
    /// +0x48: -1 when the global table is empty, else a flag word.
    pub flags: u32,
    /// +0x4C: index of the script label that was running (the current label of the VM); names the scene caption of the slot list.
    pub label: u32,
    /// Message text for the slot list, wchar[256] at +0x50, up to its NUL.
    /// (0x248 byte records have no flags and no label, and the text at +0x48.)
    pub text: String,
    /// The whole record as read.
    pub raw: Vec<u8>,
}

fn wchars(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn put_wchars(dst: &mut [u8], s: &str) {
    dst.fill(0);
    // keep the last unit as a terminator
    for (i, u) in s.encode_utf16().take(dst.len() / 2 - 1).enumerate() {
        dst[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
}

impl SlotInfo {
    /// Reads a record of 0x248 (2012) or 0x250 bytes.
    pub fn decode(raw: &[u8]) -> SlotInfo {
        let u = |at: usize| u32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]]);
        let short = raw.len() == SLOT_INFO_LEN_2012;
        SlotInfo {
            date: wchars(&raw[0..0x20]),
            time: wchars(&raw[0x20..0x40]),
            register0: u(0x40),
            register1: u(0x44),
            flags: if short { u32::MAX } else { u(0x48) },
            label: if short { 0 } else { u(0x4C) },
            text: wchars(&raw[raw.len() - 0x200..]),
            raw: raw.to_vec(),
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = self.raw.clone();
        let short = out.len() == SLOT_INFO_LEN_2012;
        if !short {
            out.resize(SLOT_INFO_LEN, 0);
        }
        let old = SlotInfo::decode(&out);
        if self.date != old.date {
            put_wchars(&mut out[0..0x20], &self.date);
        }
        if self.time != old.time {
            put_wchars(&mut out[0x20..0x40], &self.time);
        }
        for (at, new, was) in [
            (0x40, self.register0, old.register0),
            (0x44, self.register1, old.register1),
            (0x48, self.flags, old.flags),
            (0x4C, self.label, old.label),
        ] {
            if new != was && !(short && at >= 0x48) {
                out[at..at + 4].copy_from_slice(&new.to_le_bytes());
            }
        }
        if self.text != old.text {
            let at = out.len() - 0x200;
            put_wchars(&mut out[at..], &self.text);
        }
        out
    }
}

/// The script VM state of a slot (names as in `bsxx-vm`'s `Vm`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmState {
    pub pc: u32,
    pub sp: u32,
    pub stack: Vec<i32>,
    pub registers: Vec<i32>,
    pub variables: Vec<i32>,
    /// Code offset of the last message.
    pub last_message: u32,
    /// Index of the oldest message in `message_ring`.
    pub ring_start: u32,
    /// Index of the next slot to fill in `message_ring`.
    pub ring_write: u32,
    /// The message ring: 50 code offsets, -1 = empty, used as a circular
    /// buffer. Entries run on from `ring_start` (the oldest) and wrap at 50.
    /// Each push fills `ring_write`; when the ring is full the push
    /// overwrites the oldest entry and `ring_start` moves on by one.
    pub message_ring: [i32; 50],
    /// Choice records, 24 bytes each: six u32 in file order
    /// `[unknown, id, kind, value, target, extra]`. See [`choice_words`].
    pub choices: Vec<[u8; 24]>,
    pub select_operand: i32,
    /// Absent in `G2012` and `G2014`.
    pub label: Option<i32>,
    /// Offset set by 0x07 and 0x08, and the byte that goes with it.
    pub pending: (u32, u8),
}

/// The six u32 of a choice record, as i32, in file order:
/// `[unknown, id, kind, value, target, extra]`.
///
/// `id` is the choice number (an index into the choice flags), `kind` is
/// -2, -1 or a label (>= 0), `value` and `target` depend on `kind`, and
/// `extra` is the message index of the text. The engine writes -1 (0xFFFF_FFFF)
/// as the first word of a new record; its use is not known.
pub fn choice_words(raw: &[u8; 24]) -> [i32; 6] {
    std::array::from_fn(|i| {
        i32::from_le_bytes([raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]])
    })
}

/// The inverse of [`choice_words`].
pub fn choice_bytes(words: &[i32; 6]) -> [u8; 24] {
    let mut r = [0u8; 24];
    for (i, w) in words.iter().enumerate() {
        r[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    r
}

/// A slot file `no%03d`, decoded up to the pan map. Read from the program
/// and checked only on the files listed in docs/saves.md.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotSave {
    pub generation: SaveGeneration,
    pub hash: [u8; 32],
    /// Thumbnail pixels (length is the u32 size minus 0x250).
    pub thumbnail: Vec<u8>,
    pub info: SlotInfo,
    /// Play-time block: 9 u32 (two are elapsed ms); 6 in `G2012`, which
    /// leaves the last three 0.
    pub play_time: [u32; 9],
    pub ui_mode: u32,
    /// The unknown wide string (UTF-16 units).
    pub unknown_text: Vec<u16>,
    pub unknown_byte: u8,
    /// The three counters at sys +0x87c, +0x880, +0x884. The third one is the
    /// global dress stage (0 = off, 1..=7 = stage 0..=6 for everybody).
    pub counters: [u32; 3],
    /// Per character costume table, byte 2 ("dress stage chosen for this
    /// playthrough") of each element; element 0 is the all-costumes entry.
    pub costume_stage: Vec<Vec<u8>>,
    /// The cells of the private data tables.
    pub tables: Option<Vec<TableCells>>,
    pub vm: VmState,
    /// Lua `StorePrivateData` text, `G2012` and `G2022`.
    pub lua: Option<LuaText>,
    /// Item 6: how many messages a `sync` group on the screen has, 0
    /// without one.
    pub sync_messages: u8,
    /// Current BGM string index, -1 for none.
    pub bgm_index: i32,
    pub looping_se: Vec<u32>,
    /// Looping voices: character prefix and string index.
    pub looping_voices: Vec<([u16; 2], u32)>,
    /// Pan settings: character prefix and the bits of a float, -1 for left
    /// and 1 for right.
    pub pan_map: Vec<([u16; 2], u32)>,
    /// Object manager, windows and flag table (items 11 to 13), when they
    /// decode to exactly the end of the file.
    pub layers: Option<LayerState>,
    /// The bytes of items 11 to 13 when `layers` is `None`; empty otherwise.
    /// They start with the 17 bytes of the colour adjustment, which `G2012`
    /// has in its system state.
    pub raw_rest: Vec<u8>,
}

impl SlotSave {
    pub fn read(data: &[u8], layout: &SlotLayout) -> Result<SlotSave> {
        let g = layout.generation;
        let mut r = Reader::new(data);
        let hash = r.array::<32>("save hash")?;
        let sz = r.u32("slot size")? as usize;
        let thumb_len = sz.checked_sub(g.info_len()).ok_or_else(|| {
            Error::Invalid(format!("slot size {sz:#x} is smaller than the info record"))
        })?;
        let thumbnail = r.take(thumb_len, "thumbnail")?.to_vec();
        let info = SlotInfo::decode(r.take(g.info_len(), "slot info")?);
        let mut play_time = [0u32; 9];
        let old = g == SaveGeneration::G2012;
        for v in play_time.iter_mut().take(if old { 6 } else { 9 }) {
            *v = r.u32("play time")?;
        }
        let ui_mode = r.u32("UI mode")?;
        let three = |r: &mut Reader| -> Result<[u32; 3]> {
            Ok([r.u32("counter")?, r.u32("counter")?, r.u32("counter")?])
        };
        let mut counters = [0; 3];
        let mut colour = &[][..];
        if old {
            counters = three(&mut r)?;
            colour = r.take(17, "colour adjustment")?;
        }
        let unknown_text = r.wstring("sys text")?;
        let unknown_byte = r.u8("sys byte")?;
        if !old {
            counters = three(&mut r)?;
        }
        let ng = r.count(4, "costume tables")?;
        let costume_stage = (0..ng)
            .map(|_| r.bytes_vec("costume table"))
            .collect::<Result<Vec<_>>>()?;
        let tables = if layout.tables {
            Some(r.tables("private tables")?)
        } else {
            None
        };
        let vm = {
            let pc = r.u32("pc")?;
            let sp = r.u32("sp")?;
            let stack = r.i32_vec("stack")?;
            let registers = r.i32_vec("registers")?;
            let variables = r.i32_vec("variables")?;
            let last_message = r.u32("last message")?;
            let ring_start = r.u32("ring start")?;
            let ring_write = r.u32("ring write")?;
            let mut message_ring = [0i32; 50];
            for v in &mut message_ring {
                *v = r.i32("message ring")?;
            }
            let n = r.count(24, "choices")?;
            let choices = (0..n)
                .map(|_| r.array::<24>("choice"))
                .collect::<Result<Vec<_>>>()?;
            let select_operand = r.i32("select operand")?;
            let label = if g.has_label() {
                Some(r.i32("label")?)
            } else {
                None
            };
            let pending = (r.u32("pending")?, r.u8("pending")?);
            VmState {
                pc,
                sp,
                stack,
                registers,
                variables,
                last_message,
                ring_start,
                ring_write,
                message_ring,
                choices,
                select_operand,
                label,
                pending,
            }
        };
        let lua = if g.has_lua() {
            Some(LuaText {
                raw: r.bytes_vec("Lua private data")?,
            })
        } else {
            None
        };
        let sync_messages = r.u8("core 0x6d04")?;
        let bgm_index = r.i32("BGM index")?;
        let looping_se = r.u32_vec("looping SE")?;
        let looping_voices = r.pair_vec("looping voices")?;
        let pan_map = r.pair_vec("pan map")?;
        let rest = [colour, r.take(r.left(), "layers")?].concat();
        let (layers, raw_rest) = match LayerState::parse(&rest, layout) {
            Some(l) => (Some(l), Vec::new()),
            None => (None, rest),
        };
        Ok(SlotSave {
            generation: g,
            hash,
            thumbnail,
            info,
            play_time,
            ui_mode,
            unknown_text,
            unknown_byte,
            counters,
            costume_stage,
            tables,
            vm,
            lua,
            sync_messages,
            bgm_index,
            looping_se,
            looping_voices,
            pan_map,
            layers,
            raw_rest,
        })
    }

    pub fn layout(&self) -> SlotLayout {
        // The extra window is the one without a state word or with extra
        // words; one word is the level form, pairs are gauge rows.
        let extra = self.layers.as_ref().and_then(|l| {
            l.windows
                .iter()
                .position(|w| w.state.is_none() || !w.extra.is_empty())
                .map(|i| (i, &l.windows[i]))
        });
        let extra_window = extra.map(|(i, _)| i);
        let extra_kind = match extra {
            Some((_, w)) if w.state.is_some() && w.extra.len() == 1 => ExtraWindowKind::Level,
            Some((_, w)) => ExtraWindowKind::Gauge {
                rows: w.extra.len() / 2,
            },
            None => ExtraWindowKind::Level,
        };
        SlotLayout {
            generation: self.generation,
            tables: self.tables.is_some(),
            windows: self.layers.as_ref().map_or(3, |l| l.windows.len()),
            extra_window,
            extra_kind,
        }
    }

    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.raw(&self.hash);
        let old = self.generation == SaveGeneration::G2012;
        let mut rest = Writer::default();
        match &self.layers {
            Some(l) => l.write(&mut rest, !old),
            None => rest.raw(&self.raw_rest),
        }
        let (colour, rest) = rest.0.split_at(if old { 17.min(rest.0.len()) } else { 0 });
        let info = self.info.encode();
        w.u32((info.len() + self.thumbnail.len()) as u32);
        w.raw(&self.thumbnail);
        w.raw(&info);
        let times = if old { 6 } else { 9 };
        self.play_time[..times].iter().for_each(|&v| w.u32(v));
        w.u32(self.ui_mode);
        if old {
            self.counters.iter().for_each(|&v| w.u32(v));
            w.raw(colour);
        }
        w.wstring(&self.unknown_text);
        w.u8(self.unknown_byte);
        if !old {
            self.counters.iter().for_each(|&v| w.u32(v));
        }
        w.u32(self.costume_stage.len() as u32);
        for g in &self.costume_stage {
            w.bytes_vec(g);
        }
        if let Some(t) = &self.tables {
            w.tables(t);
        }
        let vm = &self.vm;
        w.u32(vm.pc);
        w.u32(vm.sp);
        w.i32_vec(&vm.stack);
        w.i32_vec(&vm.registers);
        w.i32_vec(&vm.variables);
        w.u32(vm.last_message);
        w.u32(vm.ring_start);
        w.u32(vm.ring_write);
        vm.message_ring.iter().for_each(|&v| w.i32(v));
        w.u32(vm.choices.len() as u32);
        vm.choices.iter().for_each(|c| w.raw(c));
        w.i32(vm.select_operand);
        if let Some(l) = vm.label {
            w.i32(l);
        }
        w.u32(vm.pending.0);
        w.u8(vm.pending.1);
        if let Some(l) = &self.lua {
            w.bytes_vec(&l.raw);
        }
        w.u8(self.sync_messages);
        w.i32(self.bgm_index);
        w.u32_vec(&self.looping_se);
        w.pair_vec(&self.looping_voices);
        w.pair_vec(&self.pan_map);
        w.raw(rest);
        w.0
    }
}

// ---------------------------------------------------------------------
// object manager, windows, flag table (items 11 to 13)

/// The common 80 bytes of an object (the base payload of every node).
///
/// Written in this order: four i32 positions (`x`, `y`, `x2`, `y2`), four
/// i32 draw and source values, two u32 cell sizes, three u32 (`frame`,
/// `frame_count`, `blend`), the alpha byte with three padding bytes, the
/// f32 `scale`, three f32 `rotation` angles and two unknown u32. Offsets in
/// the doc comments are those of the object in the engine.
/// See docs/saves.md ("Layer nodes").
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectBase {
    /// +4: x position, the start of a move. A bustup has -663.
    pub x: i32,
    /// +8: y position.
    pub y: i32,
    /// +0xC: x position of the drawing copy. Written together with `x`.
    pub x2: i32,
    /// +0x10: y position of the drawing copy. Written together with `y`.
    pub y2: i32,
    /// +0x4C: draw offset x of the picture (the keyframe `delta_pos`).
    pub delta_x: i32,
    /// +0x50: draw offset y of the picture.
    pub delta_y: i32,
    /// +0x54: left of the source rectangle of the current cell.
    pub src_left: i32,
    /// +0x58: top of the source rectangle (cell height x frame).
    pub src_top: i32,
    /// +0x5C: width of one cell (the picture width).
    pub cell_width: u32,
    /// +0x60: height of one cell (picture height / frame count).
    pub cell_height: u32,
    /// +0x74: current frame.
    pub frame: u32,
    /// +0x78: number of frames stacked vertically (at least 1).
    pub frame_count: u32,
    /// +0x80: blend mode of the picture (0 copy, 2 alpha, ...).
    pub blend: u32,
    /// +0x7C: opacity, 0 to 255 (0xFF when shown in full).
    pub alpha: u8,
    /// The three bytes after `alpha`: uninitialised stack in the engine,
    /// kept as they are.
    pub alpha_padding: [u8; 3],
    /// +0x84: scale, 1.0 initially. Kept bit for bit.
    pub scale: f32,
    /// +0x88, +0x8C, +0x90: rotation angles X, Y, Z. Kept bit for bit.
    pub rotation: [f32; 3],
    /// +0x94: unknown (zero in all files seen).
    pub unknown_94: u32,
    /// +0x98: unknown (zero in all files seen).
    pub unknown_98: u32,
}

/// What jerk, steam, cutin and parts objects add after the base, and a
/// custom object one u32.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectExtra {
    /// Keyframe animation state of the object (fields +0x724 to +0x754).
    Anim {
        /// Name of the attached keyframe script; empty when none.
        script: String,
        /// The name as stored, so that unpaired surrogates survive.
        script_units: Vec<u16>,
        /// 1 when a script is loaded and playing.
        running: u8,
        /// Elapsed milliseconds since the animation started (0 when not
        /// playing). The loader re-bases it.
        elapsed_ms: u32,
        /// Passes left, copied from the script's count; 0 loops for ever.
        passes_left: u32,
        /// Frame number played last.
        last_frame: u32,
        /// Frame where the animation stops; 0x7FFF_FFFF is none.
        stop_frame: u32,
        /// 0xFFFF_FFFF when none or running; 0 once a stop was honoured.
        stop_state: u32,
        /// Elapsed milliseconds of the current pass.
        pass_elapsed_ms: u32,
    },
    /// One u32 of a custom object (its meaning is not known).
    Custom(u32),
}

/// The payload of a node: the base, then the extra part of its class.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectPayload {
    pub base: ObjectBase,
    pub extra: Option<ObjectExtra>,
}

/// A node of the object manager (a layer). Its number in the opcodes is its
/// position in the file; free layer slots are not saved.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotObject {
    /// Layer kind: 1 background, 0x81 silhouette, 2 parts object (also the
    /// "reserved" padding layers), 3 bustup, 0xE0 + n screen effect n.
    pub kind: u32,
    /// Visibility: 0 shown, 0xFF hidden, 0xFE the picture failed to load.
    pub visibility: u8,
    /// The first of the two u32 after the visibility byte: the first
    /// effect parameter of a screen-effect node, 0 for pictures.
    pub param1: u32,
    /// The second effect parameter of a screen-effect node, 0 for pictures.
    pub param2: u32,
    pub name: String,
    /// The name as stored, so that unpaired surrogates survive.
    pub name_units: Vec<u16>,
    pub payload: ObjectPayload,
}

/// Window state: the u32 at +0x120, and for the extra window the words that
/// follow it (see [`ExtraWindowKind`]). A gauge form extra window with no
/// rows writes nothing: `state` is `None` and `extra` is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowState {
    pub state: Option<u32>,
    pub extra: Vec<u32>,
}

/// The 17 header bytes of the object manager: the colour adjustment that
/// tints the pictures.
///
/// Byte 0 is `enabled`; then the script colour (`script`) as operator u32,
/// colour u32, and the background colour (`background`) the same way. An
/// operator is the char code of `*`, `+`, `-`, `/`, `&` or `^`, or 0 for
/// none. A colour is 0xAARRGGBB. All u32 are little endian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColourAdjust {
    /// 1 when the colour adjustment is on, 0 when off.
    pub enabled: u8,
    /// (operator, colour) set by the script; used when its operator is not 0.
    pub script: (u32, u32),
    /// (operator, colour) set for the current background from the config.
    pub background: (u32, u32),
}

impl ColourAdjust {
    /// Reads the 17 bytes.
    pub fn from_bytes(b: &[u8; 17]) -> ColourAdjust {
        let u = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        ColourAdjust {
            enabled: b[0],
            script: (u(1), u(5)),
            background: (u(9), u(13)),
        }
    }

    /// The 17 bytes.
    pub fn to_bytes(&self) -> [u8; 17] {
        let mut b = [0u8; 17];
        b[0] = self.enabled;
        b[1..5].copy_from_slice(&self.script.0.to_le_bytes());
        b[5..9].copy_from_slice(&self.script.1.to_le_bytes());
        b[9..13].copy_from_slice(&self.background.0.to_le_bytes());
        b[13..17].copy_from_slice(&self.background.1.to_le_bytes());
        b
    }
}

/// Items 11 to 13 of a slot.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerState {
    /// The colour adjustment of the object manager (its 17 header bytes).
    pub colour: ColourAdjust,
    pub objects: Vec<SlotObject>,
    pub windows: Vec<WindowState>,
    /// The two u32 before the flag table: the chart's current page and block.
    /// `G2012` has neither them nor the table.
    pub flag_words: [u32; 2],
    /// The flag table; the bytes after a non-zero count are raw.
    pub flag_table: FlagTable,
}

/// Terminator of the node list.
const OBJECT_END: u32 = 0xff;

/// Limit on parse attempts, so that damaged files fail fast.
const PARSE_BUDGET: usize = 200_000;

impl ObjectBase {
    fn read(r: &mut Reader) -> Option<ObjectBase> {
        let t = "object";
        let mut arr = |n: usize| -> Option<Vec<u32>> { (0..n).map(|_| r.u32(t).ok()).collect() };
        let h = arr(4)?;
        let a = arr(4)?;
        let s = arr(2)?;
        let b = arr(3)?;
        let alpha = r.u8(t).ok()?;
        let alpha_padding = r.array::<3>(t).ok()?;
        let tail = (0..6).map(|_| r.u32(t).ok()).collect::<Option<Vec<_>>>()?;
        Some(ObjectBase {
            x: h[0] as i32,
            y: h[1] as i32,
            x2: h[2] as i32,
            y2: h[3] as i32,
            delta_x: a[0] as i32,
            delta_y: a[1] as i32,
            src_left: a[2] as i32,
            src_top: a[3] as i32,
            cell_width: s[0],
            cell_height: s[1],
            frame: b[0],
            frame_count: b[1],
            blend: b[2],
            alpha,
            alpha_padding,
            scale: f32::from_bits(tail[0]),
            rotation: [
                f32::from_bits(tail[1]),
                f32::from_bits(tail[2]),
                f32::from_bits(tail[3]),
            ],
            unknown_94: tail[4],
            unknown_98: tail[5],
        })
    }

    fn write(&self, w: &mut Writer) {
        for v in [self.x, self.y, self.x2, self.y2] {
            w.i32(v);
        }
        for v in [self.delta_x, self.delta_y, self.src_left, self.src_top] {
            w.i32(v);
        }
        w.u32(self.cell_width);
        w.u32(self.cell_height);
        w.u32(self.frame);
        w.u32(self.frame_count);
        w.u32(self.blend);
        w.u8(self.alpha);
        w.raw(&self.alpha_padding);
        w.f32(self.scale);
        for v in self.rotation {
            w.f32(v);
        }
        w.u32(self.unknown_94);
        w.u32(self.unknown_98);
    }
}

impl ObjectExtra {
    fn read_anim(r: &mut Reader) -> Option<ObjectExtra> {
        let script_units = r.wstring("object name").ok()?;
        let running = r.u8("object running").ok()?;
        let elapsed_ms = r.u32("object time").ok()?;
        let mut v = [0u32; 5];
        for x in &mut v {
            *x = r.u32("object value").ok()?;
        }
        Some(ObjectExtra::Anim {
            script: String::from_utf16_lossy(&script_units),
            script_units,
            running,
            elapsed_ms,
            passes_left: v[0],
            last_frame: v[1],
            stop_frame: v[2],
            stop_state: v[3],
            pass_elapsed_ms: v[4],
        })
    }

    fn write(&self, w: &mut Writer) {
        match self {
            ObjectExtra::Anim {
                script,
                script_units,
                running,
                elapsed_ms,
                passes_left,
                last_frame,
                stop_frame,
                stop_state,
                pass_elapsed_ms,
            } => {
                put_name(w, script, script_units);
                w.u8(*running);
                w.u32(*elapsed_ms);
                for v in [
                    passes_left,
                    last_frame,
                    stop_frame,
                    stop_state,
                    pass_elapsed_ms,
                ] {
                    w.u32(*v);
                }
            }
            ObjectExtra::Custom(v) => w.u32(*v),
        }
    }
}

/// Write a name: the stored units, unless the text was edited.
fn put_name(w: &mut Writer, text: &str, units: &[u16]) {
    if String::from_utf16_lossy(units) == text {
        w.wstring(units);
    } else {
        let u: Vec<u16> = text.encode_utf16().collect();
        w.wstring(&u);
    }
}

/// The payload shapes tried for a node, most likely first: jerk-like
/// objects (kind 2 in the files) carry the extra part, others only the base.
fn payload_shapes(kind: u32) -> [u8; 3] {
    // 0 = base only, 1 = base + anim, 2 = base + custom u32
    if kind == 2 {
        [1, 0, 2]
    } else {
        [0, 1, 2]
    }
}

impl LayerState {
    /// Parse items 11 to 13, which must end exactly at the end of `data`.
    /// Where an object class is not known the payload shapes are tried in
    /// turn and the one that lets the whole list end at the file end wins.
    fn parse(data: &[u8], layout: &SlotLayout) -> Option<LayerState> {
        let mut r = Reader::new(data);
        let colour = ColourAdjust::from_bytes(&r.array::<17>("layer header").ok()?);
        let mut objects = Vec::new();
        let mut budget = PARSE_BUDGET;
        let (windows, flag_words, flag_table) = Self::nodes(r, layout, &mut objects, &mut budget)?;
        Some(LayerState {
            colour,
            objects,
            windows,
            flag_words,
            flag_table,
        })
    }

    #[allow(clippy::type_complexity)]
    fn nodes(
        mut r: Reader,
        layout: &SlotLayout,
        out: &mut Vec<SlotObject>,
        budget: &mut usize,
    ) -> Option<(Vec<WindowState>, [u32; 2], FlagTable)> {
        *budget = budget.checked_sub(1)?;
        let kind = r.u32("node kind").ok()?;
        if kind == OBJECT_END {
            return Self::tail(r, layout);
        }
        let visibility = r.u8("node visibility").ok()?;
        let param1 = r.u32("node param1").ok()?;
        let param2 = r.u32("node param2").ok()?;
        let name_units = r.wstring("node name").ok()?;
        // names are plain text: a control character means a wrong layout
        if name_units.iter().any(|&u| u < 0x20) {
            return None;
        }
        for shape in payload_shapes(kind) {
            let mut q = r.clone();
            let base = ObjectBase::read(&mut q)?;
            let extra = match shape {
                0 => None,
                1 => match ObjectExtra::read_anim(&mut q) {
                    Some(e) => Some(e),
                    None => continue,
                },
                _ => match q.u32("custom").ok() {
                    Some(v) => Some(ObjectExtra::Custom(v)),
                    None => continue,
                },
            };
            out.push(SlotObject {
                kind,
                visibility,
                param1,
                param2,
                name: String::from_utf16_lossy(&name_units),
                name_units: name_units.clone(),
                payload: ObjectPayload { base, extra },
            });
            if let Some(t) = Self::nodes(q, layout, out, budget) {
                return Some(t);
            }
            out.pop();
        }
        None
    }

    #[allow(clippy::type_complexity)]
    fn tail(mut r: Reader, layout: &SlotLayout) -> Option<(Vec<WindowState>, [u32; 2], FlagTable)> {
        let mut windows = Vec::new();
        for i in 0..layout.windows {
            let mut extra = Vec::new();
            let mut state = None;
            if layout.extra_window == Some(i) {
                let words = match layout.extra_kind {
                    ExtraWindowKind::Level => 1,
                    ExtraWindowKind::Gauge { rows } => rows.checked_mul(2)?,
                };
                if words > 0 || layout.extra_kind == ExtraWindowKind::Level {
                    state = Some(r.u32("window").ok()?);
                }
                for _ in 0..words {
                    extra.push(r.u32("window extra").ok()?);
                }
            } else {
                state = Some(r.u32("window").ok()?);
            }
            windows.push(WindowState { state, extra });
        }
        if layout.generation == SaveGeneration::G2012 {
            return (r.left() == 0).then(|| (windows, [0, 0], FlagTable::default()));
        }
        let flag_words = [r.u32("flag word").ok()?, r.u32("flag word").ok()?];
        let count = r.u32("flag table").ok()?;
        let rest = if count == 0 {
            Vec::new()
        } else {
            r.take(r.left(), "flag table").ok()?.to_vec()
        };
        if r.left() != 0 {
            return None;
        }
        Some((windows, flag_words, FlagTable { count, rest }))
    }

    fn write(&self, w: &mut Writer, flags: bool) {
        w.raw(&self.colour.to_bytes());
        for o in &self.objects {
            w.u32(o.kind);
            w.u8(o.visibility);
            w.u32(o.param1);
            w.u32(o.param2);
            put_name(w, &o.name, &o.name_units);
            o.payload.base.write(w);
            if let Some(e) = &o.payload.extra {
                e.write(w);
            }
        }
        w.u32(OBJECT_END);
        for win in &self.windows {
            if let Some(st) = win.state {
                w.u32(st);
            }
            win.extra.iter().for_each(|&e| w.u32(e));
        }
        if !flags {
            return;
        }
        self.flag_words.iter().for_each(|&v| w.u32(v));
        w.u32(self.flag_table.count);
        w.raw(&self.flag_table.rest);
    }
}

#[cfg(test)]
mod tests;
