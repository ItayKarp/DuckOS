//! Tells the headphones whether music plays.
//!
//! Headphones that count taps ask the player over the remote control's
//! channel (AVRCP) whether something plays. BlueZ answers for it, and with
//! no media player registered it answers "stopped", always. The owner's
//! AirPods then sent "play" for one tap, two and three (2026-12-21). So
//! DACOS registers itself:
//!
//! | what | how |
//! |---|---|
//! | here is a player | `org.bluez.Media1.RegisterPlayer(path, {PlaybackStatus, Identity})` on the adapter |
//! | it plays, or not | the signal `PropertiesChanged` for `org.mpris.MediaPlayer2.Player` from that path |
//! | BlueZ let it go | it calls `Release` on that path, or its name changes hands on the bus |
//!
//! `CanControl` is left out on purpose: with it BlueZ would call methods
//! here for the presses, without it they go on arriving as keys of the
//! input device it makes for the headphones, where they are read already.
//!
//! All of it is on a thread of its own with a bus connection of its own,
//! which sleeps until there is something to say or to hear.

use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::bus::Bus;
use crate::wire::{CALL, Error, Message, Result, SIGNAL, Value};

const BLUEZ: &str = "org.bluez";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// Where on the bus DACOS's player is said to be.
pub const PLAYER_PATH: &str = "/org/dacos/player";
/// The call's flag that says no answer is wanted.
const NO_REPLY: u8 = 1;
/// How long BlueZ may take over an answer.
const ANSWER: Duration = Duration::from_secs(5);

/// What the headphones are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playing {
    /// Nothing is loaded.
    Stopped,
    Paused,
    Playing,
}

impl Playing {
    fn name(self) -> &'static str {
        match self {
            Playing::Stopped => "Stopped",
            Playing::Paused => "Paused",
            Playing::Playing => "Playing",
        }
    }

    fn from_u8(n: u8) -> Playing {
        match n {
            2 => Playing::Playing,
            1 => Playing::Paused,
            _ => Playing::Stopped,
        }
    }
}

struct Shared {
    playing: AtomicU8,
    quitting: AtomicU8,
}

/// The handle: say here what plays. Dropped, the player is taken off the
/// bus again.
pub struct Announcer {
    shared: Arc<Shared>,
    wake: UnixStream,
    thread: Option<JoinHandle<()>>,
}

impl Announcer {
    /// Starts telling BlueZ on the bus at `socket`, for `adapter`. BlueZ
    /// need not be there yet: it is tried every `again` until it is.
    pub fn start(socket: &Path, adapter: &str, again: Duration) -> std::io::Result<Announcer> {
        let shared = Arc::new(Shared {
            playing: AtomicU8::new(Playing::Stopped as u8),
            quitting: AtomicU8::new(0),
        });
        let (wake, woken) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        let teller = Teller {
            shared: shared.clone(),
            woken,
            socket: socket.to_owned(),
            adapter: adapter.to_owned(),
            again,
        };
        let thread = std::thread::Builder::new()
            .name("bluetooth-player".into())
            .spawn(move || teller.run())?;
        Ok(Announcer {
            shared,
            wake,
            thread: Some(thread),
        })
    }

    /// Says what plays now. Does nothing if that was said last; never waits.
    pub fn say(&self, playing: Playing) {
        let before = self.shared.playing.swap(playing as u8, Ordering::AcqRel);
        if before != playing as u8 {
            // A full pipe is fine: the thread is being woken already.
            let _ = (&self.wake).write(&[1]);
        }
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        self.shared.quitting.store(1, Ordering::Release);
        let _ = (&self.wake).write(&[1]);
        // Not waited for: it may be in the middle of a call to a BlueZ that
        // does not answer. The bus takes the player off with the connection.
        drop(self.thread.take());
    }
}

struct Teller {
    shared: Arc<Shared>,
    woken: UnixStream,
    socket: PathBuf,
    adapter: String,
    again: Duration,
}

/// Why a connection's time ended.
enum Over {
    Quit,
    /// The bus went, or did not answer: another connection, later.
    Lost(Error),
}

impl From<Error> for Over {
    fn from(why: Error) -> Over {
        Over::Lost(why)
    }
}

impl Teller {
    fn now(&self) -> Playing {
        Playing::from_u8(self.shared.playing.load(Ordering::Acquire))
    }

    fn quitting(&self) -> bool {
        self.shared.quitting.load(Ordering::Acquire) != 0
    }

    fn run(self) {
        let mut said = false;
        while !self.quitting() {
            match self.serve() {
                Ok(()) | Err(Over::Quit) => return,
                Err(Over::Lost(why)) => {
                    // Once: a system without a bus would say it for ever.
                    if !std::mem::replace(&mut said, true) {
                        eprintln!("bluetooth: headphones are not told what plays ({why})");
                    }
                }
            }
            self.sleep(None, self.again);
        }
    }

    /// Sleeps until the bus or the handle has something, or for `at_most`.
    fn sleep(&self, bus: Option<&Bus>, at_most: Duration) {
        let mut fds =
            [self.woken.as_raw_fd(), bus.map_or(-1, |b| b.as_raw_fd())].map(|fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
        let ms = at_most.as_millis().min(i32::MAX as u128) as i32;
        // SAFETY: an array of two pollfds, given with its length. A
        // descriptor of -1 is one the kernel passes over.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
        let mut taken = [0u8; 16];
        while matches!((&self.woken).read(&mut taken), Ok(n) if n > 0) {}
    }

    /// One connection's time.
    fn serve(&self) -> std::result::Result<(), Over> {
        let mut bus = Bus::connect(&self.socket)?;
        // Told when BlueZ goes and when it comes back.
        bus.call(
            Message::call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "AddMatch",
            )
            .arg(Value::Str(
                "type='signal',sender='org.freedesktop.DBus',\
                 interface='org.freedesktop.DBus',member='NameOwnerChanged',\
                 arg0='org.bluez'"
                    .into(),
            )),
            ANSWER,
        )?;
        // What BlueZ was last told; nothing while it does not have the player.
        let mut told: Option<Playing> = None;
        let mut told_why = false;
        loop {
            while let Some(message) = bus.next(Duration::ZERO)? {
                if self.lets_go(&mut bus, &message)? {
                    told = None;
                }
            }
            if self.quitting() {
                return Err(Over::Quit);
            }
            let now = self.now();
            match told {
                None => match self.register(&mut bus, now) {
                    Ok(()) => {
                        println!("bluetooth: headphones are told what plays");
                        told = Some(now);
                        // Something may have arrived behind the answer.
                        continue;
                    }
                    // BlueZ is not there yet, or has no adapter yet.
                    Err(why @ Error::Remote { .. }) => {
                        if !std::mem::replace(&mut told_why, true) {
                            eprintln!("bluetooth: the player is not registered yet ({why})");
                        }
                        self.sleep(Some(&bus), self.again);
                        continue;
                    }
                    Err(why) => return Err(why.into()),
                },
                Some(before) if before != now => {
                    bus.send(changed(now))?;
                    told = Some(now);
                }
                Some(_) => {}
            }
            // Nothing to do until someone says so; the hour is only a limit.
            self.sleep(Some(&bus), Duration::from_secs(3_600));
        }
    }

    fn register(&self, bus: &mut Bus, now: Playing) -> Result<()> {
        let call = Message::call(BLUEZ, &self.adapter, "org.bluez.Media1", "RegisterPlayer")
            .arg(Value::Path(PLAYER_PATH.into()))
            .arg(Value::properties(vec![
                ("PlaybackStatus", Value::Str(now.name().into())),
                ("Identity", Value::Str("DACOS".into())),
            ]));
        bus.call(call, ANSWER).map(|_| ())
    }

    /// Answers a call, and says whether the message means that BlueZ has the
    /// player no more.
    fn lets_go(&self, bus: &mut Bus, message: &Message) -> Result<bool> {
        let member = message.member.as_deref().unwrap_or_default();
        if message.kind == SIGNAL {
            return Ok(member == "NameOwnerChanged"
                && message.body.first().and_then(Value::as_str) == Some(BLUEZ));
        }
        if message.kind != CALL {
            return Ok(false);
        }
        let released = member == "Release" && message.path.as_deref() == Some(PLAYER_PATH);
        if message.flags & NO_REPLY == 0 {
            bus.send(if released {
                Message::reply(message)
            } else {
                Message::error_reply(
                    message,
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "DACOS is steered by keys",
                )
            })?;
        }
        Ok(released)
    }
}

/// The signal that says what plays now.
fn changed(now: Playing) -> Message {
    Message {
        kind: SIGNAL,
        path: Some(PLAYER_PATH.into()),
        interface: Some("org.freedesktop.DBus.Properties".into()),
        member: Some("PropertiesChanged".into()),
        ..Message::default()
    }
    .arg(Value::Str(PLAYER.into()))
    .arg(Value::properties(vec![(
        "PlaybackStatus",
        Value::Str(now.name().into()),
    )]))
    .arg(Value::Array("s".into(), Vec::new()))
}
