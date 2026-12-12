//! Little-endian reads with bounds checks, and the crate's error type.

use std::fmt;

/// What went wrong reading a file.
#[derive(Debug)]
pub enum Error {
    /// The file does not start with the expected signature.
    Signature(&'static str),
    /// A field points outside the file, or the file is cut short.
    Truncated {
        what: &'static str,
        offset: usize,
    },
    /// A field holds a value the reader does not know.
    Unsupported {
        what: &'static str,
        value: u32,
    },
    /// Any other inconsistency in the file.
    Invalid(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Signature(s) => write!(f, "not a {s} file"),
            Error::Truncated { what, offset } => {
                write!(
                    f,
                    "{what} at offset {offset:#x} is past the end of the data"
                )
            }
            Error::Unsupported { what, value } => write!(f, "unsupported {what} {value}"),
            Error::Invalid(s) => f.write_str(s),
            Error::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub(crate) fn slice<'a>(
    data: &'a [u8],
    offset: usize,
    len: usize,
    what: &'static str,
) -> crate::Result<&'a [u8]> {
    offset
        .checked_add(len)
        .and_then(|end| data.get(offset..end))
        .ok_or(Error::Truncated { what, offset })
}

pub(crate) fn u8_at(data: &[u8], offset: usize, what: &'static str) -> crate::Result<u8> {
    Ok(slice(data, offset, 1, what)?[0])
}

pub(crate) fn u16_at(data: &[u8], offset: usize, what: &'static str) -> crate::Result<u16> {
    let b = slice(data, offset, 2, what)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

pub(crate) fn i16_at(data: &[u8], offset: usize, what: &'static str) -> crate::Result<i16> {
    Ok(u16_at(data, offset, what)? as i16)
}

pub(crate) fn u32_at(data: &[u8], offset: usize, what: &'static str) -> crate::Result<u32> {
    let b = slice(data, offset, 4, what)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(crate) fn i32_at(data: &[u8], offset: usize, what: &'static str) -> crate::Result<i32> {
    Ok(u32_at(data, offset, what)? as i32)
}

/// A zero-terminated Shift-JIS string starting at `offset`.
pub(crate) fn cstr_sjis(data: &[u8], offset: usize, what: &'static str) -> crate::Result<String> {
    let rest = data
        .get(offset..)
        .ok_or(Error::Truncated { what, offset })?;
    let len = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    let (s, _, _) = encoding_rs::SHIFT_JIS.decode(&rest[..len]);
    Ok(s.into_owned())
}

/// A zero-terminated UTF-16LE string starting at `offset`.
pub(crate) fn cstr_utf16(data: &[u8], offset: usize, what: &'static str) -> crate::Result<String> {
    let rest = data
        .get(offset..)
        .ok_or(Error::Truncated { what, offset })?;
    let units: Vec<u16> = rest
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Ok(String::from_utf16_lossy(&units))
}
