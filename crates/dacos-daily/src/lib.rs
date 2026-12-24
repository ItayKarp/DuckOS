//! The daily job, and what the interface shows of it.
//!
//! `dacos-rec` is pure arithmetic: it takes a dense numeric library and
//! returns track ids. This crate is the part around it that every host needs
//! (the player's `rec` applet, the Mac companion, the simulator):
//!
//! ```text
//! library index ─┐
//! event log ─────┼─► job::refresh ─► Today ─► today.tsv   (kept until tomorrow)
//! yesterday's ───┘                     │
//! today.tsv                            └────► view::catalog ─► what the screens list
//! ```
//!
//! * [`job`]: runs the recommender for the local day, carries yesterday's
//!   clusters and recent mixes forward, and decides whether a saved result is
//!   still good.
//! * [`today`]: the saved result, a small tab-separated file.
//! * [`names`]: mix titles from genre tags, subtitles from the artists in the mix.
//! * [`view`]: the catalogue the interface lists, built from the library index
//!   and today's mixes, with a short reason for every pick.
//! * [`covers`]: album covers from the card, made on a thread of their own.
//! * [`demo`]: an invented library and an invented listener, so the simulator
//!   can show real recommender output before any real data exists.
//! * [`date`]: the little calendar arithmetic the above needs.

pub mod corrections;
pub mod covers;
pub mod date;
pub mod demo;
pub mod job;
pub mod kinds;
pub mod names;
pub mod today;
pub mod view;

pub use covers::{CardCovers, SharedSources, Sources};
pub use job::{Params, RefreshOptions, Refreshed, build, local_day, refresh};
pub use today::{Cluster, Inputs, Past, SavedMix, SavedPick, Today, Why};
pub use view::{Ids, catalog, catalog_with};
