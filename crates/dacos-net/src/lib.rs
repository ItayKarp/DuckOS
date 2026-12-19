//! Wi-Fi on the player, and the one thing it is for so far: the time.
//!
//! The player's stock system has the driver and `wpa_supplicant`, which does
//! the joining and remembers the networks. DACOS drives it as it is.
//!
//! - [`wpa`]: talking to `wpa_supplicant` over its control socket.
//! - [`radio`]: Wi-Fi as the interface wants it ([`dacos_ui_model::Wifi`]).
//! - [`time`]: the time from a time server.
//!
//! Passwords go from the keyboard to `wpa_supplicant` and nowhere else. It
//! keeps them where the stock player does, in the player's own memory and
//! not on the card, and nothing here prints one.

pub mod radio;
pub mod time;
pub mod wpa;

pub use radio::{Config, Player, SupplicantWifi, System};
