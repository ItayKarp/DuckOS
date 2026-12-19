//! Album covers, as the interface asks for them.
//!
//! Reading a cover off the card and scaling it takes a player far longer
//! than a frame, so nothing here waits: the renderer asks for a cover, draws
//! the album's colour meanwhile, and collects the picture when it is ready.

use crate::catalog::AlbumId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    /// In a list row and the mini player.
    Thumb,
    /// On Now Playing.
    Full,
}

/// How many panel pixels each size is across. The screens decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sides {
    pub thumb: usize,
    pub full: usize,
}

/// A square picture in the panel's own colours (RGB565), row by row, as many
/// pixels across as [`Sides`] says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub pixels: Vec<u16>,
}

/// Where covers come from.
pub trait Covers {
    /// Asks for an album's cover. Returns at once; the answer comes out of
    /// [`take`](Self::take).
    fn ask(&mut self, album: AlbumId, size: Size);

    /// The next answer that is ready, if there is one. `None` in place of the
    /// cover means the album has no picture that can be shown.
    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)>;
}
