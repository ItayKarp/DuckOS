//! Music that comes to the card while DACOS runs.
//!
//! Reading a new song's tags and making the catalogue anew take a player far
//! longer than a frame, so it is done elsewhere, and the interface is handed
//! the result. It takes it when nothing is moving and no finger is down
//! ([`App::take_in`](crate::App::take_in)).

use std::sync::mpsc::Receiver;

use crate::catalog::{AlbumId, Catalog};

/// The library with new songs in it, or with other mixes.
///
/// Artists and albums that were there before have the numbers they had: open
/// pages, covers and the song that plays refer to them by number.
#[derive(Debug, Clone)]
pub struct Arrival {
    pub catalog: Catalog,
    /// The albums the new songs are on. One that had no cover may have one
    /// now.
    pub albums: Vec<AlbumId>,
    pub mixes: Mixes,
}

/// What has become of the mixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mixes {
    Same,
    /// Built again for the same day, because they were asked to be otherwise.
    /// A mix's number still means the same taste.
    Remade,
    /// Another day's: what is known of a mix by its number is not about these.
    NewDay,
}

/// Where new music comes from.
pub trait Arrivals {
    /// What has come since the last time, if anything. Returns at once; it is
    /// asked every frame.
    fn take(&mut self) -> Option<Arrival>;

    /// The card can be looked through for songs that were put on it.
    fn can_look(&self) -> bool {
        false
    }

    /// Has the card looked through. Returns at once; what is new comes by
    /// [`take`](Self::take), and then what there was by
    /// [`looked`](Self::looked).
    fn look(&mut self) {}

    /// What came of it, once.
    fn looked(&mut self) -> Option<Looked> {
        None
    }
}

/// What there was on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Looked {
    Found(Found),
    /// The card could not be read.
    Unreadable,
    /// It could not be written, and without that no song is taken in.
    Locked,
}

/// Songs, against those that were known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    pub new: usize,
    /// No longer on the card.
    pub gone: usize,
    /// In another place, or with other tags.
    pub changed: usize,
    /// Music files that could not be read.
    pub broken: usize,
}

impl Found {
    /// What is said of it: a title and a line under it.
    pub(crate) fn says(&self) -> (String, String) {
        let songs = |n: usize| if n == 1 { "Song" } else { "Songs" };
        let broken = match self.broken {
            0 => None,
            n => Some(format!("{n} could not be read")),
        };
        let or = |usual: &str| broken.clone().unwrap_or(usual.to_string());
        match self {
            Found {
                new: 0,
                gone: 0,
                changed: 0,
                ..
            } => ("No New Songs".to_string(), or("Nothing has changed")),
            Found {
                new: 0, gone: 0, ..
            } => ("Songs Updated".to_string(), or("No new ones were found")),
            Found { new: 0, gone, .. } => (
                format!("{gone} {} Gone", songs(*gone)),
                or("No longer on the card"),
            ),
            Found { new, gone: 0, .. } => (
                format!("{new} New {}", songs(*new)),
                or("Added to your library"),
            ),
            Found { new, gone, .. } => (
                format!("{new} New {}", songs(*new)),
                or(&format!("{gone} no longer there")),
            ),
        }
    }
}

impl Arrivals for Receiver<Arrival> {
    fn take(&mut self) -> Option<Arrival> {
        self.try_recv().ok()
    }
}
