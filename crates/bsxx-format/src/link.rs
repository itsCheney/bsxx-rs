//! `.link` files: a picture that stands in for another one.
//!
//! The whole file is the name of the picture to use instead, then CRLF.

/// The target name of a `.link` file: the text with blanks, tabs, line ends
/// and NULs trimmed off both ends. `None` when nothing is left.
pub fn target(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let t = text.trim_matches([' ', '\t', '\r', '\n', '\0']);
    (!t.is_empty()).then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_the_name() {
        assert_eq!(target(b"bu02f6001b\r\n").as_deref(), Some("bu02f6001b"));
        assert_eq!(target(b" a b\t\0").as_deref(), Some("a b"));
        assert_eq!(target(b"\r\n"), None);
        assert_eq!(target(b""), None);
    }
}
