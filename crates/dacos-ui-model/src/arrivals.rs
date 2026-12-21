//! Music that comes to the card while DACOS runs.
//!
//! Reading a new song's tags and making the catalogue anew take a player far
//! longer than a frame, so it is done elsewhere, and the interface is handed
//! the result. It takes it when nothing is moving and no finger is down
//! ([`App::take_in`](crate::App::take_in)).

use std::sync::mpsc::Receiver;

use crate::catalog::{AlbumId, Catalog};

/// The library with new songs in it.
///
/// Artists and albums that were there before have the numbers they had: open
/// pages, covers and the song that plays refer to them by number.
#[derive(Debug, Clone)]
pub struct Arrival {
    pub catalog: Catalog,
    /// The albums the new songs are on. One that had no cover may have one
    /// now.
    pub albums: Vec<AlbumId>,
}

/// Where new music comes from.
pub trait Arrivals {
    /// What has come since the last time, if anything. Returns at once; it is
    /// asked every frame.
    fn take(&mut self) -> Option<Arrival>;
}

impl Arrivals for Receiver<Arrival> {
    fn take(&mut self) -> Option<Arrival> {
        self.try_recv().ok()
    }
}
