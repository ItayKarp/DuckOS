//! The DACOS music library.
//!
//! * [`libindex`]: the library index, a tab-separated file with one line per
//!   track and ids that never change or get reused.
//! * [`scan`]: walks a music folder, reads tags and brings an index up to
//!   date, keeping the id of every track it has seen before.
//! * [`tags`]: reading one file's tags.
//! * [`normalize`]: making two spellings of a name compare equal.
//! * [`copies`]: recognising the same song stored twice.
//! * [`art`]: album covers, scaled to the panel and kept.
//!
//! The Mac companion uses this today. The player will use the same code to
//! index its microSD card.

pub mod art;
pub mod copies;
pub mod libindex;
pub mod normalize;
pub mod scan;
pub mod tags;

pub use copies::Copies;
pub use libindex::{LibIndex, LibTrack};
pub use scan::{ScanOptions, ScanReport, scan};
