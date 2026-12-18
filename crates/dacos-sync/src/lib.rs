//! The DACOS companion for the Mac.
//!
//! * [`history`]: parsers for listening-history exports (Spotify,
//!   ListenBrainz, Last.fm, Music.app).
//! * [`libindex`]: the library index file that ties everything to track ids.
//! * [`import`]: matching history to library tracks and writing an event log.
//! * [`replay`]: running the recommender against past listening and measuring
//!   it against baselines.
//! * [`report`]: statistics from an event log.
//! * [`mixes`]: today's mixes as text, from the same daily job the player runs.
//!
//! The design and its caveats are in `docs/recommendation-engine.md` §7.

pub mod history;
pub mod import;
pub use dacos_library::{libindex, normalize};
pub mod mixes;
pub mod replay;
pub mod report;
pub mod timeutil;
