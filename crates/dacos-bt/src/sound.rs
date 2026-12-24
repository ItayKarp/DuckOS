//! Sound to a connected Bluetooth device, through the player's BlueALSA.
//!
//! BlueZ makes the connection; BlueALSA (`bluealsa`, already running on the
//! stock system) is the program that turns sound into what the headphones
//! take (SBC, AAC and so on) and sends it. It is on the system bus as
//! `org.bluealsa`, and what it offers was read out of the player's own copy
//! (version 4.1.1):
//!
//! | what | how |
//! |---|---|
//! | what can be played to | `ObjectManager.GetManagedObjects` on `/org/bluealsa`: one object for each direction of each connected device, with `org.bluealsa.PCM1` properties (`Transport`, `Mode`, `Format`, `Channels`, `Sampling`, `Codec`, `Volume`) |
//! | playing | `PCM1.Open`, which answers with two file descriptors: a pipe to write samples into, and a socket for commands |
//! | commands | `Pause`, `Resume`, `Drain`, `Drop` as text on that socket, each answered `OK` |
//!
//! The rate and width are fixed when the headphones connect, so every file
//! is converted to them ([`dacos_audio::Converter`]).
//!
//! **The level.** Headphones that take their volume from the player and act
//! on it at once ([`records`](crate::records) says which do) have it set
//! from here, 0 to 127 from the 0 to 100 scale, and the sound is sent
//! whole, as a phone does: a lossy codec does badly with sound turned far
//! down before it. On the player the owner's AirPods came up at 1 of 127,
//! so leaving their volume alone would have meant silence. For every other
//! device the level is set by scaling the samples, and the device's volume
//! is never touched: its own buttons set it, and nothing sent from here can
//! pile up and arrive later, as it did on the owner's JBL speaker.
//!
//! BlueZ loses a volume that is set before the remote control's channel to
//! the headphones is up, which can be seconds after the music's, and says
//! nothing. So the first one waits for that channel, and until then the
//! sound is scaled.
//!
//! A change of that volume is a call that BlueALSA and BlueZ pass on over
//! the air, and it takes its time. While music plays it is made by a thread
//! of its own ([`Dial`]), a few a second at most, so that a held volume key
//! does not hold up the sound.
//!
//! BlueALSA reads the pipe at the speed the music plays, so a write that
//! waits is what paces playing, as with the sound card.

use std::collections::VecDeque;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use dacos_audio::{Converter, Output, Samples, volume};
use dacos_ui_model::Balance;

use crate::bus::Bus;
use crate::records::{self, Level};
use crate::wire::{Message, Result, Value};

const BLUEALSA: &str = "org.bluealsa";
const ROOT: &str = "/org/bluealsa";
const PCM: &str = "org.bluealsa.PCM1";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const BLUEZ: &str = "org.bluez";
const CONTROL: &str = "org.bluez.MediaControl1";
/// How often it is looked whether the remote control's channel is up.
const CONTROL_LOOK: Duration = Duration::from_millis(200);

/// The far end's volume for a step of the 0 to 100 scale: 0 to 127.
pub fn far_volume(step: u8) -> u8 {
    ((u16::from(step.min(volume::MAX_STEP)) * 127 + 50) / 100) as u8
}

/// Whether the remote control's channel to `device` is up. A volume set
/// before it is lost.
fn controlled(bus: &mut Bus, device: &str, wait: Duration) -> bool {
    let get = Message::call(BLUEZ, device, PROPERTIES, "Get")
        .arg(Value::Str(CONTROL.into()))
        .arg(Value::Str("Connected".into()));
    bus.call(get, wait)
        .ok()
        .and_then(|reply| reply.body.first()?.plain().as_bool())
        == Some(true)
}

/// BlueALSA's number for 16-bit signed samples in two bytes, low byte
/// first: the sign in bit 15, bytes a sample in bits 8 to 13, bits in 0 to 7.
pub const S16_LE: u16 = 0x8210;

/// One direction of one connected device, as BlueALSA describes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PcmInfo {
    pub path: String,
    /// The BlueZ device it belongs to.
    pub device: String,
    /// "A2DP-source" for music to headphones.
    pub transport: String,
    /// "sink" where sound is written, "source" where it is read.
    pub mode: String,
    pub format: u16,
    pub channels: u8,
    pub rate: u32,
    pub codec: String,
    /// The far end's volume as BlueALSA holds it: a byte for each channel,
    /// 0 to 127, with the top bit for mute.
    pub volume: Option<u16>,
}

impl PcmInfo {
    /// Whether music can be written to it.
    pub fn plays(&self) -> bool {
        self.transport.starts_with("A2DP") && self.mode == "sink"
    }
}

/// Everything BlueALSA has open to a device at the moment.
pub fn pcms(bus: &mut Bus, wait: Duration) -> Result<Vec<PcmInfo>> {
    let reply = bus.call(
        Message::call(BLUEALSA, ROOT, OBJECTS, "GetManagedObjects"),
        wait,
    )?;
    let mut found = Vec::new();
    let Some(objects) = reply.body.first() else {
        return Ok(found);
    };
    for (path, interfaces) in objects.entries() {
        let (Some(path), Some(properties)) = (path.as_str(), interfaces.get(PCM)) else {
            continue;
        };
        let text = |name| {
            properties
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let number = |name| match properties.get(name).map(Value::plain) {
            Some(Value::U8(n)) => Some(u32::from(*n)),
            Some(Value::U16(n)) => Some(u32::from(*n)),
            Some(Value::U32(n)) => Some(*n),
            _ => None,
        };
        found.push(PcmInfo {
            path: path.to_owned(),
            device: text("Device"),
            transport: text("Transport"),
            mode: text("Mode"),
            format: number("Format").unwrap_or(0) as u16,
            channels: number("Channels").unwrap_or(0) as u8,
            rate: number("Sampling").unwrap_or(0),
            codec: text("Codec"),
            volume: number("Volume").map(|v| v as u16),
        });
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

fn last_error(doing: &str) -> String {
    format!("{doing}: {}", std::io::Error::last_os_error())
}

/// Waits until `fd` can be written to (or read from). `Ok(false)` is "not
/// in time"; an error is the other end having gone.
fn ready(fd: &OwnedFd, events: libc::c_short, wait: Duration) -> std::result::Result<bool, String> {
    let deadline = Instant::now() + wait;
    loop {
        let mut poll = libc::pollfd {
            fd: fd.as_raw_fd(),
            events,
            revents: 0,
        };
        let left = deadline.saturating_duration_since(Instant::now());
        // SAFETY: one valid pollfd, and its count.
        let got = unsafe { libc::poll(&mut poll, 1, left.as_millis() as libc::c_int) };
        if got < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(last_error("waiting on BlueALSA"));
        }
        if poll.revents & events != 0 {
            return Ok(true);
        }
        if poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err("the Bluetooth device is gone".into());
        }
        if got == 0 {
            return Ok(false);
        }
    }
}

/// An open line of sound to a device: the pipe and the command socket.
pub struct Pcm {
    data: OwnedFd,
    control: OwnedFd,
}

impl Pcm {
    pub fn open(bus: &mut Bus, path: &str, wait: Duration) -> std::result::Result<Pcm, String> {
        let (_, mut fds) = bus
            .call_for_fds(Message::call(BLUEALSA, path, PCM, "Open"), wait)
            .map_err(|e| format!("BlueALSA would not open {path}: {e}"))?;
        if fds.len() != 2 {
            return Err(format!(
                "BlueALSA opened {path} with {} file descriptors, not two",
                fds.len()
            ));
        }
        let control = fds.pop().unwrap();
        let data = fds.pop().unwrap();
        // Neither may hold the playback thread for ever: every wait is a
        // poll with a limit.
        for fd in [&data, &control] {
            // SAFETY: fcntl on descriptors this owns.
            unsafe {
                let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
                libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }
        Ok(Pcm { data, control })
    }

    /// Whether BlueALSA has closed its end (the device disconnected).
    pub fn gone(&self) -> bool {
        let mut poll = libc::pollfd {
            fd: self.data.as_raw_fd(),
            events: 0,
            revents: 0,
        };
        // SAFETY: one valid pollfd, and its count.
        unsafe { libc::poll(&mut poll, 1, 0) };
        poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
    }

    /// Writes all of `bytes`, waiting for room. `patience` is how long
    /// BlueALSA may take no sound at all before that is an error.
    pub fn write(
        &mut self,
        mut bytes: &[u8],
        patience: Duration,
    ) -> std::result::Result<(), String> {
        while !bytes.is_empty() {
            if !ready(&self.data, libc::POLLOUT, patience)? {
                return Err("the Bluetooth device stopped taking sound".into());
            }
            // SAFETY: a valid descriptor and a buffer of the length given.
            let wrote =
                unsafe { libc::write(self.data.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
            if wrote < 0 {
                let error = std::io::Error::last_os_error();
                match error.kind() {
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => continue,
                    std::io::ErrorKind::BrokenPipe => {
                        return Err("the Bluetooth device is gone".into());
                    }
                    _ => return Err(format!("writing sound to BlueALSA: {error}")),
                }
            }
            bytes = &bytes[wrote as usize..];
        }
        Ok(())
    }

    /// Sends one of BlueALSA's commands and waits for its "OK".
    pub fn command(&mut self, command: &str, wait: Duration) -> std::result::Result<(), String> {
        // SAFETY: a valid descriptor and buffers of the lengths given.
        let sent = unsafe {
            libc::send(
                self.control.as_raw_fd(),
                command.as_ptr().cast(),
                command.len(),
                0,
            )
        };
        if sent < 0 {
            return Err(last_error(&format!("sending {command} to BlueALSA")));
        }
        if !ready(&self.control, libc::POLLIN, wait)? {
            return Err(format!("BlueALSA did not answer {command}"));
        }
        let mut answer = [0u8; 32];
        // SAFETY: as above.
        let got = unsafe {
            libc::recv(
                self.control.as_raw_fd(),
                answer.as_mut_ptr().cast(),
                answer.len(),
                0,
            )
        };
        if got < 0 {
            return Err(last_error(&format!("reading the answer to {command}")));
        }
        match &answer[..got as usize] {
            b"OK" => Ok(()),
            other => Err(format!(
                "BlueALSA answered {command} with {:?}",
                String::from_utf8_lossy(other)
            )),
        }
    }
}

/// The headphones' own volume, set by a thread of its own.
///
/// **The one who plays must not wait for it.** A held volume key asks for
/// forty steps a second, and each was a call answered before the next block
/// of music was made: with the owner's AirPods (2026-12-19) the music broke
/// up while the key was held and recovered when it was let go. Here only
/// the newest level counts, and calls are [`SoundConfig::volume_every`]
/// apart, so that BlueALSA, BlueZ and the radio are not kept busy with
/// levels nobody will hear either.
struct Dial {
    shared: Arc<Dialled>,
}

#[derive(Default)]
struct Dialled {
    state: Mutex<DialState>,
    /// Told when anything in the state has changed.
    moved: Condvar,
}

#[derive(Default)]
struct DialState {
    wanted: Option<u8>,
    /// The volume last given to the headphones.
    set: Option<u8>,
    /// The volume could not be set: the sound is to be scaled instead.
    refused: bool,
    /// The headphones cannot be given a volume yet: the sound is scaled
    /// until the first one has been set, and nobody waits for it.
    later: bool,
    stop: bool,
}

impl Dial {
    fn start(
        mut bus: Bus,
        info: &PcmInfo,
        config: &SoundConfig,
    ) -> std::result::Result<Dial, String> {
        let shared = Arc::new(Dialled::default());
        let (its, call, every) = (shared.clone(), config.call, config.volume_every);
        let (path, device, control) = (info.path.clone(), info.device.clone(), config.control);
        std::thread::Builder::new()
            .name("bluetooth-volume".into())
            .spawn(move || {
                if its.reach(&mut bus, &device, call, control) {
                    its.turn(bus, &path, call, every);
                }
            })
            .map_err(|e| format!("no thread for the headphones' volume: {e}"))?;
        Ok(Dial { shared })
    }

    /// Asks for a volume. The first one on a line is waited for: no sound
    /// may go before the headphones are at the level asked for. Where they
    /// cannot be given one yet it is not, and the sound is scaled.
    fn ask(&self, wanted: u8, wait: Duration) {
        let mut state = self.shared.state.lock().unwrap();
        state.wanted = Some(wanted);
        self.shared.moved.notify_all();
        if state.set.is_none() {
            let settled = |s: &mut DialState| s.set.is_none() && !s.refused && !s.later;
            let (mut state, late) = self
                .shared
                .moved
                .wait_timeout_while(state, wait, settled)
                .unwrap();
            state.refused |= late.timed_out();
        }
    }

    /// Whether the headphones are at a volume set from here.
    fn set(&self) -> bool {
        self.shared.state.lock().unwrap().set.is_some()
    }

    fn refused(&self) -> bool {
        self.shared.state.lock().unwrap().refused
    }
}

impl Drop for Dial {
    fn drop(&mut self) {
        // Not waited for: it may be in the middle of a call that is not
        // being answered, and ends by itself after it.
        self.shared.state.lock().unwrap().stop = true;
        self.shared.moved.notify_all();
    }
}

impl Dialled {
    /// Waits for the remote control's channel to the headphones, `control`
    /// at most. Whether there is something to turn then.
    fn reach(&self, bus: &mut Bus, device: &str, call: Duration, control: Duration) -> bool {
        let deadline = Instant::now() + control;
        while !controlled(bus, device, call) {
            let mut state = self.state.lock().unwrap();
            if Instant::now() >= deadline {
                eprintln!(
                    "bluetooth sound: the headphones took no remote control in {} s; scaling the sound",
                    control.as_secs_f32()
                );
                state.refused = true;
            }
            state.later = true;
            self.moved.notify_all();
            if state.stop || state.refused {
                return false;
            }
            let _ = self
                .moved
                .wait_timeout_while(state, CONTROL_LOOK, |s| !s.stop);
        }
        true
    }

    /// The thread: gives the headphones the newest volume asked for, until
    /// told to stop or refused.
    fn turn(&self, mut bus: Bus, path: &str, call: Duration, every: Duration) {
        loop {
            let nothing_new =
                |s: &mut DialState| !s.stop && (s.wanted.is_none() || s.wanted == s.set);
            let state = self.state.lock().unwrap();
            let state = self.moved.wait_while(state, nothing_new).unwrap();
            let (false, Some(wanted)) = (state.stop, state.wanted) else {
                return;
            };
            drop(state);
            let both = u16::from(wanted) << 8 | u16::from(wanted);
            let set = Message::call(BLUEALSA, path, PROPERTIES, "Set")
                .arg(Value::Str(PCM.into()))
                .arg(Value::Str("Volume".into()))
                .arg(Value::Variant(Box::new(Value::U16(both))));
            let answer = bus.call(set, call);
            let mut state = self.state.lock().unwrap();
            match answer {
                Ok(_) => state.set = Some(wanted),
                Err(why) => {
                    // From here the sound is scaled, on top of whatever
                    // volume the headphones were left at: quieter than
                    // asked, never louder.
                    eprintln!(
                        "bluetooth sound: the headphones' volume could not be set ({why}); scaling the sound"
                    );
                    state.refused = true;
                }
            }
            self.moved.notify_all();
            if state.refused {
                return;
            }
            let _ = self.moved.wait_timeout_while(state, every, |s| !s.stop);
        }
    }
}

struct Line {
    /// Kept open as long as the line, where the dial does not have it.
    _bus: Option<Bus>,
    pcm: Pcm,
    info: PcmInfo,
    /// Sets the headphones' own volume, and the sound is sent whole.
    /// Without it the sound is scaled.
    dial: Option<Dial>,
    /// What is waiting to go down the pipe, shared with the thread that
    /// puts it there.
    feed: Arc<Feed>,
    feeder: Option<JoinHandle<()>>,
    /// How much may wait before the one who plays is held back.
    room: usize,
}

impl Line {
    /// Whether the line still takes sound.
    fn alive(&self) -> bool {
        !self.pcm.gone() && self.feed.state.lock().unwrap().ended.is_none()
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.feed.state.lock().unwrap().stop = true;
        self.feed.moved.notify_all();
        if let Some(feeder) = self.feeder.take() {
            let _ = feeder.join();
        }
    }
}

/// What the output and the thread that feeds the line share.
#[derive(Default)]
struct Feed {
    state: Mutex<Fed>,
    /// Told when the queue or anything else here has changed.
    moved: Condvar,
}

#[derive(Default)]
struct Fed {
    /// Sound waiting to go down the pipe, in whole frames.
    queue: VecDeque<u8>,
    /// While set, what waits stays waiting.
    paused: bool,
    /// Set when the line is done with.
    stop: bool,
    /// Why the feeder gave the line up, once it has.
    ended: Option<String>,
}

/// Feeds the line, and never lets it run dry.
///
/// **A gap in the sound sent loses the sound.** On the player (2026-12-19),
/// with the owner's AirPods, a tone sent after one second of nothing was
/// not heard, nor anything after it until the AirPods were connected
/// again, though BlueALSA took it all at the pace of playing and held the
/// volume where it was set; a tone that followed another with no gap was
/// heard. BlueALSA's `Pause` and `Resume` did not help. So whenever there
/// is no music to send (a pause, the moment between two tracks, a card
/// that is slow to read) silence is sent, enough to keep the line
/// `keep_fed` ahead of time. That is this thread's whole reason: the one
/// who plays cannot be relied on to be there every few milliseconds.
///
/// After `idle` of nothing but silence the line is closed, which lets the
/// radio rest; the next sound opens it again.
fn feed(data: OwnedFd, feed: Arc<Feed>, bytes_a_second: usize, frame: usize, config: SoundConfig) {
    const CHUNK: usize = 4096;
    const SLICE: Duration = Duration::from_millis(50);
    let seconds = |bytes: usize| Duration::from_secs_f64(bytes as f64 / bytes_a_second as f64);
    let mut chunk = Vec::with_capacity(CHUNK);
    // Up to when the line has sound, BlueALSA playing at the pace of time.
    let mut fed_until = Instant::now();
    let mut music_at = Instant::now();
    let why = 'line: loop {
        chunk.clear();
        {
            let mut fed = feed.state.lock().unwrap();
            if fed.stop {
                return;
            }
            if !fed.paused && !fed.queue.is_empty() {
                let take = fed.queue.len().min(CHUNK) / frame * frame;
                chunk.extend(fed.queue.drain(..take));
                feed.moved.notify_all();
                music_at = Instant::now();
            } else {
                let now = Instant::now();
                if now.duration_since(music_at) >= config.idle {
                    break format!("nothing played for {} s", config.idle.as_secs());
                }
                // With nothing asked to be kept ahead, no silence at all:
                // the line is fed with music only.
                let short = if config.keep_fed.is_zero() {
                    Duration::ZERO
                } else {
                    (now + config.keep_fed).saturating_duration_since(fed_until)
                };
                let silence = ((short.as_secs_f64() * bytes_a_second as f64) as usize).min(CHUNK)
                    / frame
                    * frame;
                if silence == 0 {
                    let _ = feed.moved.wait_timeout(fed, Duration::from_millis(20));
                    continue;
                }
                chunk.resize(silence, 0);
            }
        }
        let mut rest = &chunk[..];
        let mut stalled = Duration::ZERO;
        while !rest.is_empty() {
            match ready(&data, libc::POLLOUT, SLICE) {
                Err(why) => break 'line why,
                Ok(false) => {
                    stalled += SLICE;
                    if feed.state.lock().unwrap().stop {
                        return;
                    }
                    if stalled >= config.patience {
                        break 'line "the Bluetooth device stopped taking sound".into();
                    }
                    continue;
                }
                Ok(true) => {}
            }
            // SAFETY: a valid descriptor and a buffer of the length given.
            let wrote = unsafe { libc::write(data.as_raw_fd(), rest.as_ptr().cast(), rest.len()) };
            if wrote < 0 {
                let error = std::io::Error::last_os_error();
                match error.kind() {
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => continue,
                    std::io::ErrorKind::BrokenPipe => {
                        break 'line "the Bluetooth device is gone".into();
                    }
                    _ => break 'line format!("writing sound to BlueALSA: {error}"),
                }
            }
            stalled = Duration::ZERO;
            rest = &rest[wrote as usize..];
        }
        fed_until = fed_until.max(Instant::now()) + seconds(chunk.len());
    };
    // Closing the pipe tells BlueALSA; the next sound looks afresh.
    eprintln!("bluetooth sound: the line is closed: {why}");
    feed.state.lock().unwrap().ended = Some(why);
    feed.moved.notify_all();
}

/// How the output is to behave. The defaults are for the player.
#[derive(Debug, Clone)]
pub struct SoundConfig {
    pub socket: PathBuf,
    /// How long BlueALSA may take over an answer on the bus. Short, because
    /// this is asked from the thread that plays.
    pub call: Duration,
    /// Where BlueZ keeps what each device can do.
    pub records: PathBuf,
    /// How long the remote control's channel may take to come up after the
    /// music's (3 s was seen on the player) before the sound is scaled for
    /// good.
    pub control: Duration,
    /// The least time between two changes of the headphones' volume while a
    /// volume key is held.
    pub volume_every: Duration,
    /// How long BlueALSA may take to open the line. Long: before it
    /// answers it has the headphones start their side of the stream (on
    /// the player, 1.5 s was not enough for the owner's AirPods, and giving
    /// up makes BlueALSA drop the stream it was starting).
    pub open: Duration,
    /// How long BlueALSA may take no sound before the device counts as gone.
    pub patience: Duration,
    /// How long the last of a track may take to be handed over at its end.
    pub drain: Duration,
    /// How far ahead of time the line is kept in sound, with silence when
    /// there is no music: see [`feed`]. Nothing switches the silence off.
    pub keep_fed: Duration,
    /// How long nothing but silence is sent before the line is closed.
    pub idle: Duration,
}

impl Default for SoundConfig {
    fn default() -> Self {
        SoundConfig {
            socket: PathBuf::from(crate::SYSTEM_BUS),
            call: Duration::from_millis(1500),
            records: PathBuf::from("/usr/data/bluetooth"),
            control: Duration::from_secs(10),
            volume_every: Duration::from_millis(100),
            open: Duration::from_secs(10),
            patience: Duration::from_secs(3),
            drain: Duration::from_secs(3),
            // More than the thread that feeds can be kept from running by
            // the rest of the player (its slowest frame took 124 ms, and
            // it does not hold this thread for all of one).
            keep_fed: Duration::from_millis(150),
            idle: Duration::from_secs(20),
        }
    }
}

/// Music to whatever Bluetooth device BlueALSA has connected. Nothing is
/// opened until something is played; if no device is there to take it,
/// [`Output::start`] says so.
pub struct BluealsaOutput {
    config: SoundConfig,
    line: Option<Line>,
    converter: Option<Converter>,
    /// The rate and channels of the track.
    track: (u32, u16),
    /// The level asked for, as the DAC would be given it.
    attenuation: u8,
    balance: Balance,
    paused: bool,
    samples: Vec<i16>,
    bytes: Vec<u8>,
}

impl BluealsaOutput {
    pub fn new(config: SoundConfig) -> BluealsaOutput {
        BluealsaOutput {
            config,
            line: None,
            converter: None,
            track: (0, 0),
            // Silent until a level has been set, as with the DAC.
            attenuation: volume::SILENT,
            balance: Balance::default(),
            paused: false,
            samples: Vec::new(),
            bytes: Vec::new(),
        }
    }

    /// What is being played to, while something is.
    pub fn info(&self) -> Option<&PcmInfo> {
        self.line.as_ref().map(|line| &line.info)
    }

    fn connect(&self) -> std::result::Result<Line, String> {
        let mut bus = Bus::connect(&self.config.socket).map_err(|e| e.to_string())?;
        if !bus.passes_fds() {
            return Err("the system bus does not pass file descriptors".into());
        }
        let all = pcms(&mut bus, self.config.call)
            .map_err(|e| format!("BlueALSA did not say what is connected: {e}"))?;
        let Some(info) = all.into_iter().find(PcmInfo::plays) else {
            return Err("no Bluetooth device is taking sound".into());
        };
        if info.format != S16_LE || info.rate == 0 || !(1..=2).contains(&info.channels) {
            return Err(format!(
                "the Bluetooth device takes sound in a shape not handled yet \
                 (format {:#06x}, {} channels, {} Hz, {})",
                info.format, info.channels, info.rate, info.codec
            ));
        }
        let asked = Instant::now();
        let pcm = Pcm::open(&mut bus, &info.path, self.config.open)?;
        let took = asked.elapsed().as_secs_f32();
        let level = records::level_for(&self.config.records, &info.device);
        eprintln!(
            "bluetooth sound: opened in {took:.1} s, playing to {} as {}, {} Hz, {} channels; {}",
            info.device,
            info.codec,
            info.rate,
            info.channels,
            match level {
                Level::OnTheDevice => "the headphones' own volume is set from here".to_owned(),
                Level::InTheSound(why) =>
                    format!("it keeps its own volume and the sound is scaled: {why}"),
            }
        );
        let frame = 2 * usize::from(info.channels);
        let bytes_a_second = frame * info.rate as usize;
        let feed = Arc::new(Feed::default());
        let pipe = pcm
            .data
            .try_clone()
            .map_err(|e| format!("the line could not be shared: {e}"))?;
        let feeder = {
            let (feed, config) = (feed.clone(), self.config.clone());
            std::thread::Builder::new()
                .name("bluetooth-sound".into())
                .spawn(move || self::feed(pipe, feed, bytes_a_second, frame, config))
                .map_err(|e| format!("no thread to feed the line: {e}"))?
        };
        let (dial, bus) = if level == Level::OnTheDevice {
            let dial = Dial::start(bus, &info, &self.config)?;
            (Some(dial), None)
        } else {
            (None, Some(bus))
        };
        Ok(Line {
            _bus: bus,
            pcm,
            info,
            dial,
            feed,
            feeder: Some(feeder),
            // An eighth of a second, and a piece on top: little enough that
            // a skip or a change of level is not long in being heard.
            room: bytes_a_second / 8 / frame * frame,
        })
    }

    /// Brings the line to the level asked for: the headphones' volume if
    /// it can be set, the scaling of the samples if not. Before any sound.
    fn level(&mut self) {
        if let Some(line) = self.line.as_mut()
            && let Some(dial) = &line.dial
        {
            dial.ask(
                far_volume(volume::step(self.attenuation)),
                self.config.call + Duration::from_millis(100),
            );
        }
        self.scale();
    }

    /// Has the track brought to what the line takes.
    fn convert(&mut self) {
        let (rate, channels) = self.track;
        self.converter = self.line.as_ref().map(|line| {
            let mut converter =
                Converter::new(rate, channels, line.info.rate, line.info.channels.into());
            converter.set_gain(0.0);
            converter
        });
    }

    /// Scales the samples where the headphones' volume is not set.
    fn scale(&mut self) {
        let Some(line) = self.line.as_mut() else {
            return;
        };
        if line.dial.as_ref().is_some_and(Dial::refused) {
            line.dial = None;
        }
        let gain = if line.dial.as_ref().is_some_and(Dial::set) {
            1.0
        } else {
            volume::scaled(volume::step(self.attenuation))
        };
        if let Some(converter) = self.converter.as_mut() {
            converter.set_gain(gain);
            // Headphones have one volume for both sides: this is always in
            // the sound.
            converter.set_sides(volume::sides(0, self.balance.quieter()).map(volume::gain));
        }
    }

    /// Hands what is in `self.samples` to the thread that feeds the line,
    /// waiting while it has enough.
    fn send(&mut self) -> std::result::Result<(), String> {
        let Some(line) = self.line.as_ref() else {
            return Err("no Bluetooth device is taking sound".into());
        };
        self.bytes.clear();
        self.bytes
            .extend(self.samples.iter().flat_map(|s| s.to_le_bytes()));
        self.samples.clear();
        // The feeder gives up by itself after `patience`; this is for a
        // feeder that does neither.
        let deadline = Instant::now() + self.config.patience + Duration::from_secs(1);
        let mut fed = line.feed.state.lock().unwrap();
        let why = loop {
            if let Some(why) = &fed.ended {
                break why.clone();
            }
            if fed.queue.len() <= line.room {
                fed.queue.extend(&self.bytes);
                line.feed.moved.notify_all();
                return Ok(());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break "the Bluetooth device stopped taking sound".into();
            }
            fed = line.feed.moved.wait_timeout(fed, left).unwrap().0;
        };
        drop(fed);
        self.line = None;
        self.converter = None;
        Err(why)
    }

    /// Waits until everything handed over has gone down the pipe.
    fn handed_over(&mut self, wait: Duration) -> std::result::Result<(), String> {
        let Some(line) = self.line.as_ref() else {
            return Ok(());
        };
        let deadline = Instant::now() + wait;
        let mut fed = line.feed.state.lock().unwrap();
        loop {
            if let Some(why) = &fed.ended {
                return Err(why.clone());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if fed.queue.is_empty() || fed.paused || left.is_zero() {
                return Ok(());
            }
            fed = line.feed.moved.wait_timeout(fed, left).unwrap().0;
        }
    }

    /// Pauses or resumes the feeding of what waits; silence goes meanwhile.
    fn hold(&mut self, paused: bool, forget: bool) {
        if let Some(line) = self.line.as_ref() {
            let mut fed = line.feed.state.lock().unwrap();
            fed.paused = paused;
            if forget {
                fed.queue.clear();
            }
            line.feed.moved.notify_all();
        }
    }

    /// Plays out what the rate change of the track before was holding.
    fn tail(&mut self) -> std::result::Result<(), String> {
        if let Some(converter) = self.converter.as_mut() {
            converter.flush(&mut self.samples);
        }
        if self.samples.is_empty() || self.line.is_none() {
            self.samples.clear();
            return Ok(());
        }
        self.send()
    }
}

impl BluealsaOutput {
    /// Says one word to BlueALSA on the open line: `Pause`, `Resume`,
    /// `Drop` or `Drain`. Playing does not use the first three; this is for
    /// the shell's check of what they do to the sound on the player.
    pub fn tell(&mut self, word: &str) -> std::result::Result<(), String> {
        let call = self.config.call;
        match self.line.as_mut() {
            Some(line) => line.pcm.command(word, call),
            None => Err("no Bluetooth device is taking sound".into()),
        }
    }
}

impl BluealsaOutput {
    /// Closes the line, as a long silence does by itself. The next sound
    /// opens it again.
    pub fn hang_up(&mut self) {
        self.line = None;
        self.converter = None;
        self.paused = false;
    }
}

impl Output for BluealsaOutput {
    fn start(&mut self, rate: u32, channels: u16, _wide: bool) -> std::result::Result<(), String> {
        if self.paused {
            // The track before was cut short (a skip, or something else
            // chosen: a pause, then this). What this side still holds of it
            // is not played out. What BlueALSA already has, a third of a
            // second at most, is: the new track follows it down the same
            // line with nothing said to BlueALSA, as one track follows
            // another. Both other ways failed on the player. Pushing the
            // rest into a line told to pause held this thread 3 s at every
            // skip and lost the line; telling BlueALSA to pause, drop and
            // resume left the owner without sound until the headphones were
            // connected again.
            self.samples.clear();
            self.hold(false, true);
            self.paused = false;
        } else {
            // The end of the last track first; if the device has gone, the
            // look below finds that out.
            let _ = self.tail();
        }
        self.converter = None;
        if self.line.as_ref().is_some_and(|line| !line.alive()) {
            self.line = None;
        }
        if self.line.is_none() {
            self.line = Some(self.connect()?);
        }
        self.track = (rate, channels);
        self.convert();
        self.level();
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> std::result::Result<(), String> {
        // The headphones may have taken or refused a level since the last
        // block.
        self.scale();
        let Some(converter) = self.converter.as_ref() else {
            return Err("no Bluetooth device is taking sound".into());
        };
        let piece = converter.piece();
        for piece in samples.pieces(piece) {
            let Some(converter) = self.converter.as_mut() else {
                return Err("no Bluetooth device is taking sound".into());
            };
            converter.convert(piece, &mut self.samples);
            self.send()?;
        }
        Ok(())
    }

    fn set_attenuation(&mut self, attenuation: u8) -> std::result::Result<(), String> {
        self.attenuation = attenuation;
        self.level();
        Ok(())
    }

    fn set_balance(&mut self, balance: Balance) {
        self.balance = balance;
    }

    /// A pause is silence being sent in place of the music: BlueALSA plays
    /// out what it has (a third of a second at most), then the silence. It
    /// is not told to pause, and the line is not left without sound; see
    /// `start` and [`feed`] for why.
    fn pause(&mut self) -> std::result::Result<(), String> {
        self.paused = self.line.is_some();
        self.hold(true, false);
        Ok(())
    }

    fn resume(&mut self) -> std::result::Result<(), String> {
        if self.paused {
            self.paused = false;
            if self.line.as_ref().is_some_and(|line| !line.alive()) {
                // A pause long enough for the line to have been closed:
                // what waited went with it, and the track goes on from
                // where the one who plays has got to.
                self.line = None;
                let line = self.connect()?;
                self.line = Some(line);
                // It may take another rate than the one before.
                self.samples.clear();
                self.convert();
                self.level();
            } else {
                self.hold(false, false);
            }
        }
        Ok(())
    }

    /// The end of a track: the last of it is handed over. BlueALSA is not
    /// asked to drain, which is a wait for the line to run dry, and a line
    /// that runs dry loses its sound ([`feed`]); what it holds is played
    /// out with silence behind it.
    fn finish(&mut self) -> std::result::Result<(), String> {
        self.tail()?;
        self.converter = None;
        self.handed_over(self.config.drain)
    }

    fn release(&mut self) {
        self.samples.clear();
        self.hang_up();
    }
}
