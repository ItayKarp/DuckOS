//! View models for the DACOS interface.
//!
//! Plain Rust with no UI toolkit types, so the same models can drive Slint
//! today and LVGL if the fallback is ever needed
//! (docs/software-architecture.md §10).
//!
//! * [`input`]: the six buttons and what they mean on each kind of screen.
//! * [`catalog`]: the music the UI shows. [`catalog::demo`] is an invented
//!   collection for the simulator.
//! * [`player`]: playback state, and a [`player::FakePlayer`] that advances a
//!   clock instead of making sound.
//! * [`order`]: shuffle and loop: what comes after a track.
//! * [`bluetooth`]: the radio and its devices, and a
//!   [`bluetooth::FakeBluetooth`] that finds invented ones.
//! * [`clock`]: the time, the time zones, and a [`clock::FakeClock`].
//! * [`wifi`]: the networks in reach, and a [`wifi::FakeWifi`].
//! * [`updates`]: newer versions of DACOS, and an
//!   [`updates::FakeUpdates`].
//! * [`keyboard`]: the keys on the screen a password is typed with.
//! * [`covers`]: album covers, asked for and collected when ready.
//! * [`nav`]: the drill-down stack. [`nav::App`] takes commands and says which
//!   transition the renderer should run.

pub mod battery;
pub mod bluetooth;
pub mod catalog;
pub mod clock;
pub mod covers;
pub mod input;
pub mod keyboard;
pub mod nav;
pub mod order;
pub mod player;
pub mod updates;
pub mod wifi;

pub use bluetooth::{Bluetooth, FakeBluetooth, NoBluetooth};
pub use catalog::Catalog;
pub use clock::{Clock, FakeClock};
pub use covers::{Cover, Covers};
pub use input::{Button, Command, Context, Press, PressDetector};
pub use keyboard::{Key, Keyboard, Layer};
pub use nav::{App, Effect, Ending, ListPage, Message, Page, Row, SCREEN_OFF_AFTER, Switch, Tone};
pub use order::{Order, PlayMode};
pub use player::{FakePlayer, PlayedFrom, Player, PlayerState};
pub use updates::{FakeUpdates, Updates};
pub use wifi::{FakeWifi, Wifi};
