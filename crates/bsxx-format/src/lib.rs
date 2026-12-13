//! File formats of BISHOP's BSXX engine.
//!
//! - [`bsa`]: `BSAr` resource archives, a tree of folders and files.
//! - [`bsg`]: `BSS-Graphics` images and `BSS-Composition` containers.
//! - [`script`]: compiled `BSXScript 3.x` scripts.
//! - [`iso`]: ISO 9660 disc images, read in place.
//! - [`game`]: a game folder or disc image behind one interface.
//!
//! Nothing here touches a window, sound device or the engine program.

pub mod bsa;
pub mod bsg;
mod bytes;
pub mod game;
pub mod iso;
pub mod script;

pub use bytes::Error;

/// Result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
