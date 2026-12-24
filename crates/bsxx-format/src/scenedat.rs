//! `scene.dat`: the list of replayable scenes of the museum.
//!
//! A plain text file, one scene a line, fields split by commas (the data
//! checked is ASCII):
//!
//! | Field | Content |
//! | --- | --- |
//! | 0 | page of the gallery (0 based) |
//! | 1 | place in the page (0 based) |
//! | 2 | scene name; the script marks a scene seen by this name, and it is also the label of the script where the replay starts |
//! | 3 | title of the route, for scenes with several; else empty |
//! | 4 and on | pictures that make the thumbnail, drawn in order; the last one (`label_01_001`) is the caption, which some games do not ship |
//!
//! Lines with the same page and place are the routes of one scene (used by
//! the 2012 game); the pictures of the first one make the thumbnail. The text
//! is UTF-8 or Shift-JIS.
//!
//! The seen flags of `common.dat` have one byte per line, in file order.

use crate::{Error, Result};
use std::ops::Range;

/// One scene of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scene {
    pub page: usize,
    pub index: usize,
    pub name: String,
    pub title: String,
    pub images: Vec<String>,
}

/// The parsed file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SceneDat {
    /// Scenes in file order; the seen flags use this order.
    pub scenes: Vec<Scene>,
}

impl SceneDat {
    pub fn parse(data: &[u8]) -> Result<SceneDat> {
        let text = match std::str::from_utf8(data) {
            Ok(t) => t.trim_start_matches('\u{FEFF}').into(),
            Err(_) => encoding_rs::SHIFT_JIS.decode(data).0,
        };
        let mut scenes = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split(',').map(str::trim).collect();
            let num = |i: usize| {
                f.get(i)
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or_else(|| Error::Invalid(format!("scene.dat line {}: field {i}", n + 1)))
            };
            if f.len() < 4 {
                return Err(Error::Invalid(format!(
                    "scene.dat line {} has {} fields",
                    n + 1,
                    f.len()
                )));
            }
            scenes.push(Scene {
                page: num(0)?,
                index: num(1)?,
                name: f[2].to_string(),
                title: f[3].to_string(),
                images: f[4..]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect(),
            });
        }
        Ok(SceneDat { scenes })
    }

    /// Number of pages (the highest page used, plus one).
    pub fn page_count(&self) -> usize {
        self.scenes.iter().map(|s| s.page + 1).max().unwrap_or(0)
    }

    /// The scenes of a page ordered by their place, each as the lines of its
    /// routes.
    pub fn page(&self, page: usize) -> Vec<Range<usize>> {
        let mut v: Vec<Range<usize>> = Vec::new();
        for (i, s) in self.scenes.iter().enumerate() {
            if s.page != page {
                continue;
            }
            match v.last_mut() {
                Some(r) if r.end == i && self.scenes[r.start].index == s.index => r.end = i + 1,
                _ => v.push(i..i + 1),
            }
        }
        v.sort_by_key(|r| (self.scenes[r.start].index, r.start));
        v
    }

    /// Seen scenes in percent of all (Read): the two counts divided as
    /// doubles, times 100.0, the fraction cut off.
    pub fn percent(&self, seen: &[u8]) -> u32 {
        if self.scenes.is_empty() {
            return 0;
        }
        let n = (0..self.scenes.len())
            .filter(|&i| seen.get(i).is_some_and(|&b| b != 0))
            .count();
        (n as f64 / self.scenes.len() as f64 * 100.0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_pages_and_percent() {
        let text = "0,1,B,,p2,l2\r\n0,0,A,,p1,f1,l1\r\n\r\n1,0,C,,p3,l3\r\n";
        let d = SceneDat::parse(text.as_bytes()).unwrap();
        assert_eq!(d.scenes.len(), 3);
        assert_eq!(d.scenes[1].images, vec!["p1", "f1", "l1"]);
        assert_eq!(d.page_count(), 2);
        // Ordered by the place, not the line.
        assert_eq!(d.page(0), vec![1..2, 0..1]);
        assert_eq!(d.percent(&[1, 0, 1]), 66);
        assert_eq!(d.percent(&[]), 0);
        let d = SceneDat::parse("0,0,A,一,p\n0,0,B,二\n0,1,C,,q\n".as_bytes()).unwrap();
        assert_eq!(d.page(0), vec![0..2, 2..3]);
        assert_eq!(d.scenes[1].title, "二");
        assert!(SceneDat::parse(b"0,0,A\n").is_err());
        assert!(SceneDat::parse(b"x,0,A,,p,l\n").is_err());
    }
}
