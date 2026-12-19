//! Decoding and output: files in, sound out.
//!
//! * [`decode`]: a file as a stream of integer samples (FLAC, MP3, WAV).
//! * [`engine`]: plays a list of files to an [`Output`], obeying the keys.
//! * [`service`]: the same on a thread of its own, steered by messages.
//! * [`volume`]: the user's volume scale and what it means to the DAC.
//! * [`convert`]: sound brought to one fixed rate and width, for Bluetooth.
//! * [`route`]: the DAC or Bluetooth, whichever is to play.
//! * [`wav`]: an output that writes a WAV file, for checking what was decoded.
//! * `alsa` (Linux only): the player's sound card.
//!
//! This is the first cut of the audio engine in docs/software-architecture.md
//! §8, and a plain one: one thread decodes a packet and writes it, with no
//! read-ahead ring and no gapless joins yet. What it does keep from the
//! design: samples stay integers from the file to the card, the card is
//! opened at the file's own rate and width with no conversion in between,
//! and volume is set in the DAC, never by scaling samples.

#[cfg(target_os = "linux")]
pub mod alsa;
pub mod convert;
pub mod decode;
pub mod engine;
pub mod file;
pub mod route;
pub mod service;
pub mod volume;
pub mod wav;

pub use convert::{Converter, PIECE};
pub use decode::{Decoder, Format};
pub use engine::{Action, End, Output, Samples, TrackReport, play};
pub use route::Routed;
pub use service::{Played, Request, Service, Status};
pub use volume::Volume;
