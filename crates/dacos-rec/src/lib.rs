//! The DACOS recommender: tags, listening history, and how the songs sound.
//!
//! Pure Rust with no OS dependencies beyond `std`, so the identical code runs
//! on the player and in the Mac replay harness. The design, with the reasons
//! behind every rule, is in `docs/recommendation-engine.md`.
//!
//! The daily job:
//!
//! ```text
//! event log ──► Scores::compute ──► build_daily ──► mixes + cluster state
//!     │         (activation,        (album clusters,
//!     │          valuation)          three-pool mixes)
//!     │                                  ▲
//!     └───────► CoPlay::compute ──► BlendedSimilarity
//!               (which artists are   (tags + co-play;
//!                played together)     MetadataSimilarity is tags alone)
//! how songs ───► Sound::compute ───────┘
//! sound          (from the middle of this library)
//! ```
//!
//! ```
//! use dacos_events::{Context, Event, Kind};
//! use dacos_rec::{build_daily, DailyParams, Kinds, Library, MetadataSimilarity, ScoreParams, Scores, Track};
//!
//! // Four albums by four artists in two genres.
//! let tracks: Vec<Track> = (0..40u32)
//!     .map(|i| Track {
//!         id: i + 1,
//!         artist: i / 10,
//!         album: i / 10,
//!         genres: [1 + (i / 20) as u16, 0, 0],
//!         year: 1990 + (i / 10) as u16,
//!         duration_s: 240,
//!         added: 0,
//!         hidden: false,
//!     })
//!     .collect();
//! let lib = Library::new(tracks);
//!
//! let now = 1_800_000_000;
//! let mut play = Event::play(1, now - 86_400 * 3, 240, 240, Kind::Finished);
//! play.context = Context::Album;
//!
//! let scores = Scores::compute(&lib, [play], now, &ScoreParams::default());
//! let sim = MetadataSimilarity::new(&lib);
//! let today = build_daily(&lib, &scores, &sim, &Kinds::none(), None, &[], now / 86_400, &DailyParams::default());
//!
//! // One play is not a history yet, so these are "Library Mixes".
//! assert!(today.state.cold);
//! assert!(!today.mixes.is_empty());
//! ```
//!
//! Not yet (see the roadmap in the design doc): calibration on sub-styles, tempo/energy/key
//! sequencing, track-level co-play, the per-track weekly exposure cap, the
//! "listening days" fallback for an untrusted clock, and discovery.

pub mod cluster;
pub mod coplay;
pub mod daily;
pub mod fresh;
pub mod kinds;
pub mod library;
pub mod mix;
pub mod reward;
pub mod rng;
pub mod scores;
pub mod similarity;
pub mod sound;

pub use cluster::{ClusterParams, ClusterState, Slot};
pub use coplay::{CoPlay, CoPlayParams};
pub use daily::{Daily, DailyParams, build_daily, enough_for_a_mix};
pub use fresh::{FreshParams, NEW_MUSIC_SLOT};
pub use kinds::{Kind, Kinds, NO_KIND, OfSong};
pub use library::{Album, AlbumId, ArtistId, GenreId, Library, Track, TrackId};
pub use mix::{Mix, MixParams, Pick, Pool, Reason};
pub use reward::{Outcome, Reward, RewardParams};
pub use scores::{ScoreParams, Scores, TrackScore};
pub use similarity::{BlendedSimilarity, MetadataSimilarity, Similarity};
pub use sound::Sound;
