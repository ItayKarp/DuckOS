//! Songs from the listener's own sources, put on the card over Wi-Fi
//! (docs/add-music-plan.md).
//!
//! * [`Source`]: what a source has to be able to do for the queue.
//! * [`Fetcher`]: the queue, on a thread of its own, one song at a time.
//! * [`place`]: where a song goes, from names that strangers wrote.
//! * [`telegram`]: the first real source.
//! * [`Music`]: all of it as the pages of Add Music want it.
//! * [`made_up`]: a source that is not there, for tests and the simulator.
//!
//! One rule holds through all of it: **the power can go at any moment, and
//! there is a whole song on the card or none.** A song is put together in
//! `.dacos/incoming`, where the scanner does not look, and is moved to its
//! place as the last thing of all.

mod card;
mod job;
mod list;
pub mod made_up;
mod music;
pub mod place;
mod queue;
mod source;
pub mod telegram;
#[cfg(test)]
mod tests;

pub use card::free_on;
pub use card::space_on;
pub use job::{Config, KEEP_FREE, PIECE, PLAYED};
pub use music::{Music, Setup};
pub use queue::{Fetcher, Hold, Item, Stage, State};
pub use source::{Key, Song, Source, Trouble, on_the_player};
pub use telegram::client::Api;
