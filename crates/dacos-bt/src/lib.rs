//! Bluetooth on the player.
//!
//! The player's stock system already runs BlueZ (`bluetoothd`) and BlueALSA,
//! started at boot with the adapter switched off (see `docs/hardware.md` §5).
//! DACOS drives them as they are, over the system message bus, from inside
//! its own process: there is no memory there to start helper programs.
//!
//! - [`wire`]: the D-Bus wire format, as much of it as this takes.
//! - [`bus`]: a connection to the bus: authentication, calls, replies.
//! - [`bluez`]: the radio as the interface wants it
//!   ([`dacos_ui_model::Bluetooth`]): power, search, pair, connect.
//!
//! No D-Bus library is used. The usual ones bring an async runtime or a C
//! library; what is needed here is a dozen method calls on one socket, and
//! every megabyte of the executable sits in the player's RAM.
//! - [`sound`]: music to a connected device, through BlueALSA.
//! - [`records`]: whether a device takes its volume from the player.
//! - [`remote`]: tells headphones whether music plays.
//! - [`services`]: BlueZ and what belongs to it, stopped while the radio is off.

pub mod bluez;
pub mod bus;
pub mod diag;
pub mod records;
pub mod remote;
pub mod services;
pub mod sound;
pub mod wire;

pub use bluez::{BluezBluetooth, Config, Seen, Snapshot, snapshot};
pub use bus::Bus;
pub use sound::{BluealsaOutput, PcmInfo, SoundConfig};
pub use wire::{Error, Message, Value};

/// Where the system bus listens on the player (and on most Linux systems).
pub const SYSTEM_BUS: &str = "/var/run/dbus/system_bus_socket";
