//! `map.dat`: the data of the plain map phase (`BSX MAP INFO r3`).
//!
//! The file is read by the engine's map configuration object. All numbers
//! are little endian; every count is one byte (a count over 127 is read as
//! a negative number by the engine, which this reader refuses); a string is
//! a zero-terminated Shift-JIS text of at most 255 bytes.
//!
//! | Part | Content |
//! | --- | --- |
//! | signature | 16 bytes, `BSX MAP INFO r3` and a zero |
//! | time variable | string, the name of the script variable (`#time`) that holds the time of day |
//! | time zones | count, then one `i32` per entry: the values the time variable may have |
//! | picture names | count, then one string per entry (`map_ch001`; the name `null` is an empty picture) |
//! | places | count, then per place: `u8` flag, `i16` x, `i16` y, count, then per entry two `i32` (a slot table, see [`MapPlace::slot`]) |
//! | characters | count, then per character: string (progress variable), string (gone variable), count of stages, then per stage an `i32` threshold, a count `k` and `k` pairs of bytes (place number, picture number), one pair per time zone |
//! | result variables | count, then one string per entry: the variables that get -1 when the phase begins; the first one gets the choice |
//!
//! The flag byte of a place and the way the slot table is cut are described
//! on [`MapPlace`].

use crate::bytes::{i16_at, i32_at, slice, u8_at};
use crate::{Error, Result};

/// The signature, with its zero.
const SIGNATURE: &[u8; 16] = b"BSX MAP INFO r3\0";

/// A place of the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapPlace {
    /// The first byte of the record; the engine reads it nowhere.
    pub flag: u8,
    /// Where the place's picture is drawn.
    pub x: i16,
    pub y: i16,
    /// Offsets of the icons of the characters that stand at the place, as
    /// pairs of `i32`, in rows: row `n` holds the `n` offsets used when `n`
    /// characters are there, so the offset of icon `k` of `n` is at index
    /// `n * (n - 1) / 2 + k` (row 1 is the first entry, row 2 the next two).
    pub slots: Vec<(i32, i32)>,
}

impl MapPlace {
    /// The offset of icon `k` (from 0) when `n` characters are at the place.
    pub fn slot(&self, n: usize, k: usize) -> Option<(i32, i32)> {
        if n == 0 || k >= n {
            return None;
        }
        self.slots.get(n * (n - 1) / 2 + k).copied()
    }
}

/// A stretch of a character's story: valid while the progress variable is
/// below the next stage's threshold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapStage {
    pub threshold: i32,
    /// One entry per time zone: the place number (1 based, 0 for nowhere)
    /// and the picture number (1 based into the name list, 0 for none).
    pub cells: Vec<[u8; 2]>,
}

/// A character that can stand on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapChar {
    /// The variable that picks the stage.
    pub progress_var: String,
    /// The variable that takes the character off the map when it is not 0.
    pub gone_var: String,
    pub stages: Vec<MapStage>,
}

/// The parsed file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MapDat {
    pub time_var: String,
    pub times: Vec<i32>,
    pub names: Vec<String>,
    pub places: Vec<MapPlace>,
    pub characters: Vec<MapChar>,
    pub results: Vec<String>,
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn u8(&mut self, what: &'static str) -> Result<u8> {
        let v = u8_at(self.data, self.at, what)?;
        self.at += 1;
        Ok(v)
    }

    fn i16(&mut self, what: &'static str) -> Result<i16> {
        let v = i16_at(self.data, self.at, what)?;
        self.at += 2;
        Ok(v)
    }

    fn i32(&mut self, what: &'static str) -> Result<i32> {
        let v = i32_at(self.data, self.at, what)?;
        self.at += 4;
        Ok(v)
    }

    /// A count byte; the engine reads it as a signed byte.
    fn count(&mut self, what: &'static str) -> Result<usize> {
        let v = self.u8(what)?;
        if v > 127 {
            return Err(Error::Unsupported {
                what,
                value: v as u32,
            });
        }
        Ok(v as usize)
    }

    /// A string of at most 255 bytes, up to its zero.
    fn string(&mut self, what: &'static str) -> Result<String> {
        let rest = self.data.get(self.at..).ok_or(Error::Truncated {
            what,
            offset: self.at,
        })?;
        let len = rest
            .iter()
            .take(255)
            .position(|&b| b == 0)
            .ok_or(Error::Truncated {
                what,
                offset: self.at,
            })?;
        let (s, _, _) = encoding_rs::SHIFT_JIS.decode(&rest[..len]);
        self.at += len + 1;
        Ok(s.into_owned())
    }
}

impl MapDat {
    pub fn parse(data: &[u8]) -> Result<MapDat> {
        if slice(data, 0, 16, "map.dat signature")? != SIGNATURE {
            return Err(Error::Signature("map.dat"));
        }
        let mut r = Reader { data, at: 16 };
        let time_var = r.string("time variable")?;
        let n = r.count("time zone count")?;
        let times = (0..n)
            .map(|_| r.i32("time zone"))
            .collect::<Result<Vec<_>>>()?;
        let n = r.count("picture name count")?;
        let names = (0..n)
            .map(|_| r.string("picture name"))
            .collect::<Result<Vec<_>>>()?;
        let n = r.count("place count")?;
        let mut places = Vec::with_capacity(n);
        for _ in 0..n {
            let flag = r.u8("place flag")?;
            let x = r.i16("place x")?;
            let y = r.i16("place y")?;
            let k = r.count("slot count")?;
            let mut slots = Vec::with_capacity(k);
            for _ in 0..k {
                slots.push((r.i32("slot x")?, r.i32("slot y")?));
            }
            places.push(MapPlace { flag, x, y, slots });
        }
        let n = r.count("character count")?;
        let mut characters = Vec::with_capacity(n);
        for _ in 0..n {
            let progress_var = r.string("progress variable")?;
            let gone_var = r.string("gone variable")?;
            let m = r.count("stage count")?;
            let mut stages = Vec::with_capacity(m);
            for _ in 0..m {
                let threshold = r.i32("stage threshold")?;
                let k = r.count("cell count")?;
                let mut cells = Vec::with_capacity(k);
                for _ in 0..k {
                    cells.push([r.u8("cell place")?, r.u8("cell picture")?]);
                }
                stages.push(MapStage { threshold, cells });
            }
            characters.push(MapChar {
                progress_var,
                gone_var,
                stages,
            });
        }
        let n = r.count("result variable count")?;
        let results = (0..n)
            .map(|_| r.string("result variable"))
            .collect::<Result<Vec<_>>>()?;
        Ok(MapDat {
            time_var,
            times,
            names,
            places,
            characters,
            results,
        })
    }

    /// Where the characters stand at the time zone with index `time` for
    /// the given variable values: for each place, the character numbers
    /// (1 based, in file order) and their picture numbers. `value` gives a
    /// variable's value by name, `None` for an unknown variable.
    ///
    /// A character is left out when a variable is unknown, when its gone
    /// variable is not 0, when no stage has a threshold above its progress
    /// value (the last stage only ends the story), or when its cell has no
    /// place. A progress value below the first threshold uses the first stage.
    pub fn stand(&self, time: usize, value: &dyn Fn(&str) -> Option<i32>) -> Vec<Vec<(usize, u8)>> {
        let mut out = vec![Vec::new(); self.places.len()];
        for (i, c) in self.characters.iter().enumerate() {
            let (Some(progress), Some(gone)) = (value(&c.progress_var), value(&c.gone_var)) else {
                continue;
            };
            if gone != 0 {
                continue;
            }
            let Some(next) = c.stages.iter().position(|s| progress < s.threshold) else {
                continue;
            };
            let stage = &c.stages[next.saturating_sub(1)];
            let Some(&[place, picture]) = stage.cells.get(time) else {
                continue;
            };
            if let Some(list) = (place as usize).checked_sub(1).and_then(|p| out.get_mut(p)) {
                list.push((i + 1, picture));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut v = SIGNATURE.to_vec();
        v.extend(b"#time\0");
        v.push(2);
        v.extend(1i32.to_le_bytes());
        v.extend(2i32.to_le_bytes());
        v.push(2);
        v.extend(b"null\0map_ch001\0");
        // two places
        v.push(2);
        for (x, slots) in [(10i16, 1usize), (20, 3)] {
            v.push(1);
            v.extend(x.to_le_bytes());
            v.extend((x + 1).to_le_bytes());
            v.push(slots as u8);
            for k in 0..slots as i32 {
                v.extend((k * 5).to_le_bytes());
                v.extend((k * 7).to_le_bytes());
            }
        }
        // one character with two stages and two time zones
        v.push(1);
        v.extend(b"#lv\0#gone\0");
        v.push(2);
        v.extend(0i32.to_le_bytes());
        v.push(2);
        v.extend([1, 2, 2, 0]);
        v.extend(10i32.to_le_bytes());
        v.push(2);
        v.extend([2, 2, 0, 0]);
        // results
        v.push(1);
        v.extend(b"#result\0");
        v
    }

    #[test]
    fn parses_the_layout() {
        let m = MapDat::parse(&sample()).unwrap();
        assert_eq!(m.time_var, "#time");
        assert_eq!(m.times, [1, 2]);
        assert_eq!(m.names, ["null", "map_ch001"]);
        assert_eq!(m.places.len(), 2);
        assert_eq!((m.places[1].x, m.places[1].y), (20, 21));
        assert_eq!(m.places[1].slots, [(0, 0), (5, 7), (10, 14)]);
        assert_eq!(m.places[1].slot(2, 1), Some((10, 14)));
        assert_eq!(m.places[1].slot(1, 0), Some((0, 0)));
        assert_eq!(m.places[1].slot(3, 0), None);
        assert_eq!(m.characters.len(), 1);
        assert_eq!(m.characters[0].stages[1].threshold, 10);
        assert_eq!(m.characters[0].stages[0].cells, [[1, 2], [2, 0]]);
        assert_eq!(m.results, ["#result"]);
    }

    #[test]
    fn refuses_bad_files() {
        assert!(matches!(
            MapDat::parse(b"BSX MAP INFO r2\0"),
            Err(Error::Signature(_))
        ));
        let mut cut = sample();
        cut.truncate(cut.len() - 3);
        assert!(MapDat::parse(&cut).is_err());
        let mut big = SIGNATURE.to_vec();
        big.extend(b"#t\0");
        big.push(200);
        assert!(MapDat::parse(&big).is_err());
    }

    #[test]
    fn stages_pick_the_place() {
        let m = MapDat::parse(&sample()).unwrap();
        let vars = |progress: i32, gone: i32| {
            move |n: &str| match n {
                "#lv" => Some(progress),
                "#gone" => Some(gone),
                _ => None,
            }
        };
        // below the first threshold: the first stage; time zone 0 is place 1
        let s = m.stand(0, &vars(-5, 0));
        assert_eq!(s, [vec![(1, 2)], vec![]]);
        // in the first stage (threshold 0 <= 5 < 10): the same stage
        assert_eq!(m.stand(1, &vars(5, 0)), [vec![], vec![(1, 0)]]);
        // 10 or more: the last stage ends the story, nobody stands
        assert_eq!(m.stand(0, &vars(10, 0)), [vec![], vec![]]);
        // gone
        assert_eq!(m.stand(0, &vars(5, 1)), [vec![], vec![]]);
        // an unknown variable leaves the character out
        assert_eq!(m.stand(0, &|_| None), [vec![], vec![]]);
        // a time zone past the cells
        assert_eq!(m.stand(5, &vars(5, 0)), [vec![], vec![]]);
    }
}
