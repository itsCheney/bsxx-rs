//! The hero's names: what `\A` and `\B` in a message or a speaker name
//! stand for.

/// Read: the engine keeps two strings from `bsxx.ini`. `\B` is the third
/// string of the file (the given name) and `\A` the fourth (the family
/// name); the defaults before a file is read are the words for "name" and
/// "family name". Any other character after a backslash is left alone (the
/// text drawing handles `\n` and the like).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroNames {
    /// The text of `\B`.
    pub given: String,
    /// The text of `\A`.
    pub family: String,
    /// Read: the first of the four bytes after the strings of `bsxx.ini`
    /// (default 1) is the number of entries the log screen scrolls for a
    /// wheel notch or a page key (the input handler passes it, signed, to
    /// the screen's scroll). It sits here because it comes from the same
    /// file.
    pub log_step: i8,
    /// Read: the third of the four bytes (default 1). While it is zero the
    /// mouse chords are off: a left press with the right button held does
    /// not start skip (and the middle button does not hide the windows).
    pub mouse_chords: bool,
}

impl Default for HeroNames {
    fn default() -> HeroNames {
        HeroNames {
            given: "名前".to_string(),
            family: "苗字".to_string(),
            log_step: bsxx_format::ini::DEFAULT_BYTES[0] as i8,
            mouse_chords: bsxx_format::ini::DEFAULT_BYTES[2] != 0,
        }
    }
}

impl HeroNames {
    /// The names of a `bsxx.ini`; the defaults when the file is missing or
    /// short.
    pub fn from_ini(bytes: Option<&[u8]>) -> HeroNames {
        match bytes.and_then(|b| bsxx_format::ini::Ini::parse(b).ok()) {
            Some(i) => HeroNames {
                given: i.given_name,
                family: i.family_name,
                log_step: i.bytes[0] as i8,
                mouse_chords: i.bytes[2] != 0,
            },
            None => HeroNames::default(),
        }
    }

    /// Replaces `\A` and `\B`. The replacement is not scanned again.
    pub fn expand(&self, text: &str) -> String {
        if !text.contains('\\') {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.peek() {
                    Some('A') => {
                        chars.next();
                        out.push_str(&self.family);
                        continue;
                    }
                    Some('B') => {
                        chars.next();
                        out.push_str(&self.given);
                        continue;
                    }
                    Some(&n) => {
                        // Keep the pair together, so `\\B`-like text is
                        // not misread: the engine skips both characters.
                        chars.next();
                        out.push(c);
                        out.push(n);
                        continue;
                    }
                    None => {}
                }
            }
            out.push(c);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> HeroNames {
        HeroNames {
            given: "Taro".into(),
            family: "Yamada".into(),
            log_step: 1,
            mouse_chords: true,
        }
    }

    #[test]
    fn expands_both_macros() {
        assert_eq!(names().expand("\\B"), "Taro");
        assert_eq!(names().expand("[\\A \\B]\\n"), "[Yamada Taro]\\n");
    }

    #[test]
    fn other_escapes_and_plain_text_stay() {
        assert_eq!(names().expand("a\\nb\\sc"), "a\\nb\\sc");
        assert_eq!(names().expand("no escapes"), "no escapes");
        assert_eq!(names().expand("end\\"), "end\\");
    }

    #[test]
    fn a_skipped_pair_hides_the_next_letter() {
        // `\\` is a pair of its own, so the B after it is plain text.
        assert_eq!(names().expand("\\\\B"), "\\\\B");
    }

    #[test]
    fn the_replacement_is_not_scanned() {
        let n = HeroNames {
            given: "\\A".into(),
            family: "x".into(),
            log_step: 1,
            mouse_chords: true,
        };
        assert_eq!(n.expand("\\B"), "\\A");
    }

    #[test]
    fn the_ini_gives_the_names_and_a_short_file_the_defaults() {
        let mut d = Vec::new();
        for s in ["I", "T", "Taro", "Yamada"] {
            d.extend(s.encode_utf16().flat_map(|u| u.to_le_bytes()));
            d.extend([0, 0]);
        }
        assert_eq!(HeroNames::from_ini(Some(&d)), names());
        assert_eq!(HeroNames::from_ini(Some(&d[..4])), HeroNames::default());
        assert_eq!(HeroNames::from_ini(None), HeroNames::default());
        // The first byte after the strings is the log screen's step.
        d.extend([4, 3, 1, 0, 0, 0, 0, 0]);
        assert_eq!(HeroNames::from_ini(Some(&d)).log_step, 4);
    }
}
