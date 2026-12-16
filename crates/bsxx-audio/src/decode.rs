//! Ogg Vorbis decoding, streamed from bytes held in memory.
//!
//! The engine decodes one second at a time into a ring buffer. Here the
//! decoder hands out blocks as the Vorbis packets come, which is all the
//! mixer needs.

use lewton::inside_ogg::OggStreamReader;
use std::fmt;
use std::io::Cursor;
use std::sync::Arc;

/// What can go wrong with sound.
#[derive(Debug)]
pub enum Error {
    /// The Ogg or Vorbis data is not valid.
    Decode(String),
    /// A game file could not be read.
    Format(bsxx_format::Error),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Decode(s) => write!(f, "cannot decode sound: {s}"),
            Error::Format(e) => e.fmt(f),
            Error::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<bsxx_format::Error> for Error {
    fn from(e: bsxx_format::Error) -> Self {
        Error::Format(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// Result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// Something the mixer can play: 16-bit interleaved blocks at a fixed rate.
pub trait Source {
    fn channels(&self) -> usize;
    /// Sample rate in Hz.
    fn rate(&self) -> u32;
    /// The next block of interleaved samples, or `None` at the end. A block
    /// may be empty; callers go on asking.
    fn next_block(&mut self) -> Result<Option<Vec<i16>>>;
    /// Starts over from the first sample.
    fn restart(&mut self) -> Result<()>;
}

type Reader = OggStreamReader<Cursor<Arc<[u8]>>>;

/// A streaming Ogg Vorbis decoder over shared bytes.
pub struct Decoder {
    data: Arc<[u8]>,
    reader: Reader,
    channels: usize,
    rate: u32,
}

fn open(data: &Arc<[u8]>) -> Result<Reader> {
    OggStreamReader::new(Cursor::new(data.clone())).map_err(|e| Error::Decode(e.to_string()))
}

impl Decoder {
    /// Reads the three Vorbis headers.
    pub fn new(data: Arc<[u8]>) -> Result<Decoder> {
        let reader = open(&data)?;
        Ok(Decoder {
            channels: usize::from(reader.ident_hdr.audio_channels),
            rate: reader.ident_hdr.audio_sample_rate,
            data,
            reader,
        })
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The next block of interleaved samples; `None` at the end.
    pub fn next_block(&mut self) -> Result<Option<Vec<i16>>> {
        self.reader
            .read_dec_packet_itl()
            .map_err(|e| Error::Decode(e.to_string()))
    }

    /// Starts over: the stream state is rebuilt and the headers are read
    /// again, as the engine does at a loop point.
    pub fn restart(&mut self) -> Result<()> {
        self.reader = open(&self.data)?;
        Ok(())
    }
}

impl Source for Decoder {
    fn channels(&self) -> usize {
        self.channels
    }

    fn rate(&self) -> u32 {
        self.rate
    }

    fn next_block(&mut self) -> Result<Option<Vec<i16>>> {
        Decoder::next_block(self)
    }

    fn restart(&mut self) -> Result<()> {
        Decoder::restart(self)
    }
}

/// Length of an Ogg Vorbis file in seconds: the granule position of the
/// last page over the rate in the identification header. This is also how
/// the engine gets the length it uses for auto mode.
pub fn duration_secs(data: &[u8]) -> Option<f32> {
    let (granule, rate) = last_granule_and_rate(data)?;
    Some(granule as f32 / rate as f32)
}

/// The granule position of the last page of an Ogg Vorbis file and the
/// rate of its identification header.
pub fn last_granule_and_rate(data: &[u8]) -> Option<(u64, u32)> {
    let head = data.get(..data.len().min(512))?;
    let at = head.windows(7).position(|w| w == b"\x01vorbis")?;
    let rate = u32::from_le_bytes(head.get(at + 12..at + 16)?.try_into().ok()?);
    if rate == 0 {
        return None;
    }
    let page = (0..data.len().checked_sub(27)?)
        .rev()
        .find(|&i| &data[i..i + 4] == b"OggS" && data[i + 4] == 0)?;
    let granule = u64::from_le_bytes(data[page + 6..page + 14].try_into().ok()?);
    // All ones means no packet ends on that page.
    if granule == u64::MAX {
        return None;
    }
    Some((granule, rate))
}
