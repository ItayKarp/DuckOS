//! The player's radio, through BlueZ: power, a search for headphones and
//! speakers, pairing and connecting.
//!
//! One thread owns the connection to the bus. The interface's requests go
//! to it down a channel and return at once; it asks BlueZ what there is
//! every so often ([`Config::poll_on`]) and publishes that as a
//! [`State`], which the interface picks up on its next tick. Asking is used
//! rather than listening for signals: it is one call, it cannot miss
//! anything, and a missed signal would leave the panel wrong for good.
//!
//! What it asks of BlueZ, all on `org.bluez`:
//!
//! | For | Call |
//! |---|---|
//! | what there is | `ObjectManager.GetManagedObjects` on `/` |
//! | power | `Properties.Set` of `Adapter1.Powered` |
//! | searching | `Adapter1.SetDiscoveryFilter` (classic Bluetooth only), `StartDiscovery`, `StopDiscovery` |
//! | a new device | `Device1.Pair`, then `Trusted` is set, then `Device1.Connect` |
//! | a known device | `Device1.Connect`, `Device1.Disconnect` |
//! | forgetting one | `Adapter1.RemoveDevice` |
//!
//! Pairing needs an agent to say yes; the stock system's `bt-agent` is
//! already registered and accepts ("just works" pairing, no codes).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use dacos_audio::{Goes, Switch};
use dacos_ui_model::bluetooth::{Bluetooth, Device, Kind, Link, Power, State};

use crate::SYSTEM_BUS;
use crate::bus::Bus;
use crate::services::Services;
use crate::wire::{ERROR, Error, Message, Result, Value};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
/// The service a device offers if it plays sound sent to it (A2DP sink).
const AUDIO_SINK: &str = "0000110b-0000-1000-8000-00805f9b34fb";
/// How long an ordinary call may take to be answered.
const CALL: Duration = Duration::from_secs(5);
/// How many times in a row BlueZ may fail to answer before it is given up.
const MISSES: u32 = 3;
/// A device whose sound was put right longer ago than this and has lost it
/// again starts from the gentlest way once more.
const MENDED: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
pub struct Config {
    pub socket: PathBuf,
    /// The adapter's object path.
    pub adapter: String,
    /// How often BlueZ is asked what there is while the radio is on.
    pub poll_on: Duration,
    /// And while it is off, when only another program could change that.
    pub poll_off: Duration,
    /// How long the search for devices runs after the radio comes on. It
    /// is stopped then (and before connecting) because searching takes
    /// radio time from the sound.
    pub scan: Duration,
    /// How long pairing and connecting may take before it has failed.
    pub attempt: Duration,
    /// How long sound waits, on its way from one device to another, once
    /// BlueZ has answered that the new one is connected or that it is not:
    /// for the device to show as connected, and for the old one to go. After
    /// a "not" as well, because the owner's speaker has been connected a
    /// moment after BlueZ said that it could not be.
    pub settle: Duration,
    /// How long BlueZ may take over one answer. After a few answers in a
    /// row that did not come, the switch says Bluetooth is not available,
    /// until BlueZ answers again.
    pub call: Duration,
    /// Kept at [`Goes::Other`] while a device that plays sound is connected,
    /// and at [`Goes::Moving`] while one is let go for another, for whoever
    /// decides where the music goes ([`dacos_audio::Routed`]). While BlueZ
    /// is not answering it is left as it was: the headphones may well still
    /// be there, and if they are not, the sound finds that out by itself.
    ///
    /// It also says when a connected device takes no sound, which is then
    /// put right here: AirPods have been seen connected with no way for
    /// sound to them after a long pause.
    pub sound: Arc<Switch>,
    /// BlueZ and the programs around it, if they are to be stopped while the
    /// radio is off. Without this they are left as they are.
    pub services: Option<Arc<Mutex<dyn Services>>>,
    /// How long the radio has to be off for that: somebody who switches it
    /// off and on again is not to wait for them.
    pub rest_after: Duration,
    /// How long BlueZ may take to answer once it is started again.
    pub wake: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            socket: PathBuf::from(SYSTEM_BUS),
            adapter: "/org/bluez/hci0".into(),
            poll_on: Duration::from_millis(700),
            poll_off: Duration::from_secs(5),
            scan: Duration::from_secs(30),
            attempt: Duration::from_secs(40),
            settle: Duration::from_secs(5),
            call: CALL,
            sound: Arc::default(),
            services: None,
            rest_after: Duration::from_secs(60),
            wake: Duration::from_secs(25),
        }
    }
}

/// One device as BlueZ describes it, as much as is used.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    pub path: String,
    pub address: String,
    /// Its name, or its address if it has given none.
    pub name: String,
    /// It has given a name.
    pub named: bool,
    pub paired: bool,
    pub connected: bool,
    /// The class of device it announces; 0 if unknown.
    pub class: u32,
    pub icon: String,
    /// How many services it is known to offer, and whether playing sound
    /// is one of them.
    pub services: usize,
    pub plays_sound: bool,
}

impl Seen {
    /// Headphones, a speaker, a car: something to send sound to. By the
    /// announced class (major class 4 is audio and video), the icon BlueZ
    /// derives from it, or the service itself.
    pub fn is_audio(&self) -> bool {
        (self.class >> 8) & 0x1f == 4 || self.icon.starts_with("audio") || self.plays_sound
    }

    /// What sort of thing it says it is: by the class it announces (the
    /// major class, and for audio and video the minor one), or failing
    /// that the icon BlueZ gives it.
    pub fn kind(&self) -> Kind {
        let (major, minor) = ((self.class >> 8) & 0x1f, (self.class >> 2) & 0x3f);
        match (major, minor) {
            (1, _) => Kind::Computer,
            (2, _) => Kind::Phone,
            // Headset, hands-free, headphones.
            (4, 1 | 2 | 6) => Kind::Headphones,
            // Loudspeaker, portable audio, hi-fi.
            (4, 5 | 7 | 10) => Kind::Speaker,
            (4, 8) => Kind::Car,
            // Set-top box, and everything with a picture.
            (4, 9 | 11..=15) => Kind::Television,
            _ => match self.icon.as_str() {
                "audio-headset" | "audio-headphones" => Kind::Headphones,
                "phone" => Kind::Phone,
                "computer" => Kind::Computer,
                "video-display" => Kind::Television,
                _ => Kind::Unknown,
            },
        }
    }

    /// Whether it belongs in the panel's list. Remembered devices always
    /// do. Of the others: those with a name that are audio devices, or that
    /// say nothing at all about what they are. Phones, computers and
    /// nameless things nearby are left out.
    pub fn listed(&self) -> bool {
        self.paired
            || self.connected
            || (self.named && (self.is_audio() || (self.class == 0 && self.services == 0)))
    }
}

/// What BlueZ has, at one moment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    /// The adapter is there.
    pub adapter: bool,
    pub powered: bool,
    pub discovering: bool,
    /// The name the player goes by.
    pub alias: String,
    /// Every device under the adapter, listed in the panel or not, in the
    /// order of their paths.
    pub devices: Vec<Seen>,
}

/// Asks BlueZ for everything it has.
pub fn snapshot(bus: &mut Bus, adapter: &str) -> Result<Snapshot> {
    snapshot_within(bus, adapter, CALL)
}

fn snapshot_within(bus: &mut Bus, adapter: &str, wait: Duration) -> Result<Snapshot> {
    let reply = bus.call(
        Message::call(BLUEZ, "/", OBJECTS, "GetManagedObjects"),
        wait,
    )?;
    let mut snapshot = Snapshot::default();
    let Some(objects) = reply.body.first() else {
        return Ok(snapshot);
    };
    let child = format!("{adapter}/");
    for (path, interfaces) in objects.entries() {
        let Some(path) = path.as_str() else { continue };
        if path == adapter {
            if let Some(properties) = interfaces.get(ADAPTER) {
                let flag = |name| properties.get(name).and_then(Value::as_bool) == Some(true);
                snapshot.adapter = true;
                snapshot.powered = flag("Powered");
                snapshot.discovering = flag("Discovering");
                snapshot.alias = text(properties, "Alias");
            }
        } else if path.starts_with(&child) {
            let Some(properties) = interfaces.get(DEVICE) else {
                continue;
            };
            let flag = |name| properties.get(name).and_then(Value::as_bool) == Some(true);
            let address = text(properties, "Address");
            let name = text(properties, "Alias");
            let services = properties.get("UUIDs").map(Value::items).unwrap_or(&[]);
            snapshot.devices.push(Seen {
                path: path.to_owned(),
                name: if name.is_empty() {
                    address.clone()
                } else {
                    name
                },
                named: properties.get("Name").is_some(),
                address,
                paired: flag("Paired"),
                connected: flag("Connected"),
                class: properties.get("Class").and_then(Value::as_u32).unwrap_or(0),
                icon: text(properties, "Icon"),
                services: services.len(),
                plays_sound: services.iter().any(|s| s.as_str() == Some(AUDIO_SINK)),
            });
        }
    }
    snapshot.devices.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(snapshot)
}

fn text(properties: &Value, name: &str) -> String {
    properties
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

enum Request {
    Power(bool),
    Connect(String),
    Disconnect(String),
    Search,
    Forget(String),
    Stop,
}

#[derive(Default)]
struct Shared {
    state: State,
    /// How many of the requests to switch the radio have come to something,
    /// or to nothing. Until the last one has, the switch shows what was
    /// asked for and not `state`.
    settled: u64,
    /// Counts the changes to the two.
    change: u64,
}

/// Bluetooth through the player's own BlueZ. See the module's description.
pub struct BluezBluetooth {
    state: State,
    /// The requests to switch the radio, and what the last one asked for.
    asked: u64,
    wanted: bool,
    seen_change: u64,
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Request>,
    worker: Option<JoinHandle<()>>,
}

impl BluezBluetooth {
    /// Connects to the bus and finds the adapter. An error means there is
    /// no Bluetooth to offer: no bus, no BlueZ on it, or no adapter.
    pub fn start(config: Config) -> Result<BluezBluetooth> {
        let bus = Bus::connect(&config.socket)?;
        BluezBluetooth::begin(bus, config, true)
    }

    /// As [`start`](Self::start), on a connection that is already made.
    /// If that connection breaks there is no making it again, and the
    /// switch says "not available" from then on.
    pub fn over(bus: Bus, config: Config) -> Result<BluezBluetooth> {
        BluezBluetooth::begin(bus, config, false)
    }

    /// For a system that is still starting: Bluetooth is ready once the file
    /// `ready` is there. Until then the switch can be tapped, and what it
    /// was set to is done as soon as it can be. If the file has not come
    /// after a minute the switch says "not available", and whatever there is
    /// is taken as soon as it is there.
    pub fn start_when_ready(config: Config, ready: &Path) -> BluezBluetooth {
        BluezBluetooth::start_when_ready_within(config, ready, READY_WITHIN)
    }

    /// The same with another time than a minute.
    pub fn start_when_ready_within(
        config: Config,
        ready: &Path,
        within: Duration,
    ) -> BluezBluetooth {
        let shared = Arc::new(Mutex::new(Shared {
            state: State {
                power: Power::Off,
                ..State::default()
            },
            ..Shared::default()
        }));
        let state = shared.lock().unwrap().state.clone();
        let (requests, inbox) = channel();
        let (for_thread, ready) = (shared.clone(), ready.to_owned());
        let worker = std::thread::Builder::new()
            .name("bluetooth".into())
            .stack_size(256 * 1024)
            .spawn(move || when_ready(config, &ready, within, for_thread, &inbox))
            .ok();
        BluezBluetooth {
            state,
            asked: 0,
            wanted: false,
            seen_change: 0,
            shared,
            requests,
            worker,
        }
    }

    fn begin(mut bus: Bus, config: Config, reopen: bool) -> Result<BluezBluetooth> {
        let first = snapshot(&mut bus, &config.adapter)?;
        if !first.adapter {
            return Err(Error::Protocol(format!(
                "BlueZ has no adapter at {}",
                config.adapter
            )));
        }
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (requests, inbox) = channel();
        let mut worker = Worker::new(bus, config, shared.clone(), first, reopen);
        worker.publish();
        let state = shared.lock().unwrap().state.clone();
        let handle = std::thread::Builder::new()
            .name("bluetooth".into())
            .stack_size(256 * 1024)
            .spawn(move || worker.run(&inbox, Vec::new()))
            .map_err(Error::Io)?;
        Ok(BluezBluetooth {
            state,
            asked: 0,
            wanted: false,
            seen_change: 0,
            shared,
            requests,
            worker: Some(handle),
        })
    }

    fn ask(&self, request: Request) {
        // If the thread has gone, the state already says "unavailable".
        let _ = self.requests.send(request);
    }

    /// The radio as it was asked to be, while that is being seen to: the
    /// switch answers the finger and not the radio. If it does not come to
    /// that, the switch goes back when the thread has given up.
    fn show_wanted(&mut self) {
        let state = &mut self.state;
        if state.power == Power::Unavailable {
            return;
        }
        state.power = if self.wanted {
            Power::TurningOn
        } else {
            Power::Off
        };
        state.scanning = false;
        state.devices.clear();
        for device in &mut state.known {
            device.link = Link::Paired;
        }
    }
}

impl Bluetooth for BluezBluetooth {
    fn state(&self) -> &State {
        &self.state
    }

    fn set_power(&mut self, on: bool) {
        if self.state.power == Power::Unavailable {
            return;
        }
        self.asked += 1;
        self.wanted = on;
        self.show_wanted();
        self.ask(Request::Power(on));
    }

    fn connect(&mut self, id: &str) {
        self.ask(Request::Connect(id.to_owned()));
    }

    fn disconnect(&mut self, id: &str) {
        self.ask(Request::Disconnect(id.to_owned()));
    }

    fn search(&mut self) {
        self.ask(Request::Search);
    }

    fn forget(&mut self, id: &str) {
        self.ask(Request::Forget(id.to_owned()));
    }

    /// Picks up what the thread has published since the last tick.
    fn tick(&mut self, _elapsed_ms: u32) {
        let settled = match self.shared.try_lock() {
            Ok(shared) if shared.change != self.seen_change => {
                self.state = shared.state.clone();
                self.seen_change = shared.change;
                shared.settled == self.asked
            }
            // Nothing new, or it is being written: the next frame will do.
            _ => return,
        };
        if !settled {
            self.show_wanted();
        }
    }
}

impl Drop for BluezBluetooth {
    fn drop(&mut self) {
        self.ask(Request::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Where connecting to a device has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Pairing,
    Connecting,
    /// It is connected, and only its sound is asked for.
    Sound,
    /// It is being disconnected, to be connected again.
    LettingGo,
}

/// Sound on its way from one device to another.
struct Moving {
    /// The device it goes to.
    to: String,
    /// BlueZ has answered, and the rest is waited for until this
    /// ([`Config::settle`]).
    until: Option<Instant>,
}

struct Attempt {
    stage: Stage,
    /// The serial of the call whose answer ends this stage.
    serial: u32,
    deadline: Instant,
}

/// The radio on its way on or off.
#[derive(Clone, Copy)]
struct Turning {
    on: bool,
    /// Until when that is believed.
    until: Instant,
    /// BlueZ said no, this many times.
    refused: u32,
    /// And is to be asked again.
    again: bool,
}

/// How many times BlueZ may refuse to switch the radio. It does that when it
/// is still busy with the time before.
const REFUSALS: u32 = 5;
/// How long the radio may take to switch once BlueZ was asked.
const SWITCH: Duration = Duration::from_secs(10);
/// How often BlueZ is looked for while it starts.
const LOOK: Duration = Duration::from_millis(200);

/// BlueZ and the programs around it ([`Config::services`]).
#[derive(Clone, Copy, PartialEq)]
enum Programs {
    Running,
    Stopped,
    /// Until when BlueZ is waited for.
    Starting(Instant),
}

struct Worker {
    bus: Bus,
    config: Config,
    shared: Arc<Mutex<Shared>>,
    /// The radio was already on when DACOS started.
    found_on: bool,
    snapshot: Snapshot,
    turning: Option<Turning>,
    /// The requests to switch the radio that have been taken up.
    powers: u64,
    /// When the search is to be stopped.
    scan_until: Option<Instant>,
    /// Devices being paired with or connected to, by path.
    attempts: HashMap<String, Attempt>,
    moving: Option<Moving>,
    /// The device whose sound was last put right, how many ways of doing
    /// that have been tried, and when the last was.
    mended: Option<(String, u32, Instant)>,
    /// Devices whose last attempt failed, by path.
    failed: HashSet<String>,
    /// Device paths in the order they were first seen, so the list does
    /// not jump about.
    order: Vec<String>,
    misses: u32,
    /// BlueZ answers. While it does not, the switch says "not available"
    /// and BlueZ goes on being asked, because on the player it has been
    /// seen to fall silent for minutes and then answer again.
    alive: bool,
    programs: Programs,
    /// Since when the radio is off.
    off_since: Option<Instant>,
    /// Devices to forget as soon as BlueZ is there to do it.
    to_forget: Vec<String>,
    /// The bus can be connected to again if the connection breaks.
    reopen: bool,
    /// Nothing more can be done: the connection broke and cannot be made
    /// again.
    ended: bool,
    since: Instant,
}

/// How long the system may take to have Bluetooth ready: it takes 15 s.
const READY_WITHIN: Duration = Duration::from_secs(60);

/// Waits for Bluetooth to be there, and then sees to it.
fn when_ready(
    config: Config,
    ready: &Path,
    within: Duration,
    shared: Arc<Mutex<Shared>>,
    inbox: &Receiver<Request>,
) {
    let began = Instant::now();
    let mut tapped: Vec<Request> = Vec::new();
    let mut powers = 0;
    let mut given_up = false;
    loop {
        match inbox.recv_timeout(config.poll_off.min(Duration::from_secs(1))) {
            Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(request @ Request::Power(_)) => tapped.push(request),
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        if !given_up && began.elapsed() >= within {
            given_up = true;
            eprintln!("bluetooth not ready after {} s", within.as_secs());
            // What was asked for is not done by surprise later on.
            powers += tapped.len() as u64;
            tapped.clear();
            if let Ok(mut shared) = shared.lock() {
                shared.state.power = Power::Unavailable;
                shared.settled = powers;
                shared.change += 1;
            }
        }
        if !given_up && !ready.exists() {
            continue;
        }
        let Ok(mut bus) = Bus::connect(&config.socket) else {
            continue;
        };
        match snapshot(&mut bus, &config.adapter) {
            Ok(first) if first.adapter => {
                eprintln!(
                    "bluetooth ready, {:.1} s after it was looked for",
                    began.elapsed().as_secs_f32()
                );
                let mut worker = Worker::new(bus, config, shared, first, true);
                worker.powers = powers;
                worker.publish();
                worker.run(inbox, tapped);
                return;
            }
            _ => {}
        }
    }
}

impl Worker {
    fn new(
        bus: Bus,
        config: Config,
        shared: Arc<Mutex<Shared>>,
        first: Snapshot,
        reopen: bool,
    ) -> Worker {
        Worker {
            bus,
            config,
            shared,
            // What DACOS switched on, it switches off when it goes.
            found_on: first.powered,
            snapshot: first,
            turning: None,
            powers: 0,
            scan_until: None,
            attempts: HashMap::new(),
            moving: None,
            mended: None,
            failed: HashSet::new(),
            order: Vec::new(),
            misses: 0,
            alive: true,
            programs: Programs::Running,
            off_since: None,
            to_forget: Vec::new(),
            reopen,
            ended: false,
            since: Instant::now(),
        }
    }

    /// `early` is what was asked for before there was anyone to ask.
    fn run(mut self, inbox: &Receiver<Request>, mut early: Vec<Request>) {
        while !self.ended {
            let busy = self.alive && (self.snapshot.powered || self.turning.is_some());
            let wait = if matches!(self.programs, Programs::Starting(_)) {
                self.config.poll_on.min(LOOK)
            } else if busy {
                self.config.poll_on
            } else {
                self.config.poll_off
            };
            let mut requests = std::mem::take(&mut early);
            if requests.is_empty() {
                match inbox.recv_timeout(wait) {
                    Ok(request) => requests.push(request),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => requests.push(Request::Stop),
                }
            }
            requests.extend(inbox.try_iter());
            // Of several taps on the switch only the last counts: the radio
            // is not taken through all of them.
            let is_power = |r: &Request| matches!(r, Request::Power(_));
            let last = requests.iter().rposition(is_power);
            for (at, request) in requests.into_iter().enumerate() {
                if is_power(&request) {
                    self.powers += 1;
                    if Some(at) != last {
                        continue;
                    }
                }
                if matches!(request, Request::Stop) {
                    self.leave();
                    return;
                }
                // What is asked of a BlueZ that does not answer is dropped,
                // not kept for later: the switch says it is not available.
                if self.alive {
                    self.handle(request);
                }
            }
            self.step();
        }
        self.publish();
    }

    /// Puts the radio back as it was found.
    fn leave(&mut self) {
        if self.programs != Programs::Running {
            if let Some(services) = &self.config.services {
                services.lock().unwrap().leave();
            }
            self.config.sound.set(Goes::Main);
            return;
        }
        if !self.found_on && (self.snapshot.powered || self.turning.is_some()) {
            if !self.alive {
                // One short try, so that leaving does not take long.
                self.config.call = self.config.call.min(Duration::from_secs(1));
            }
            self.rest();
            let _ = self.set_power(false);
        }
        self.config.sound.set(Goes::Main);
    }

    /// A line for the log, with the time since the radio code started.
    fn say(&self, what: &str) {
        eprintln!(
            "bluetooth {:>6.1} s  {what}",
            self.since.elapsed().as_secs_f32()
        );
    }

    /// BlueZ has stopped answering, or the bus has gone.
    fn lost(&mut self, why: &str) {
        if self.alive {
            self.say(&format!("lost: {why}"));
            let doing = crate::diag::daemons();
            if !doing.is_empty() {
                eprint!("{doing}");
            }
        }
        self.alive = false;
        self.attempts.clear();
        if self.moving.take().is_some() {
            self.config.sound.set(Goes::Main);
        }
        self.failed.clear();
        self.turning = None;
        self.scan_until = None;
        self.publish();
    }

    /// Connects to the bus again after the connection broke.
    fn open_again(&mut self) {
        if !self.reopen {
            self.ended = true;
            return;
        }
        if let Ok(bus) = Bus::connect(&self.config.socket) {
            self.bus = bus;
            self.misses = 0;
        }
    }

    fn handle(&mut self, request: Request) {
        if self.programs != Programs::Running {
            self.handle_without_bluez(request);
            self.publish();
            return;
        }
        match request {
            Request::Power(on) => {
                self.say(if on {
                    "asked to switch on"
                } else {
                    "asked to switch off"
                });
                let on_its_way = self.turning.take().is_some();
                if !on {
                    self.rest();
                }
                if on && self.snapshot.powered && !on_its_way {
                    self.start_scan();
                } else {
                    self.turning = Some(Turning {
                        on,
                        until: Instant::now() + SWITCH,
                        refused: 0,
                        again: false,
                    });
                    self.publish();
                    self.turn();
                }
            }
            Request::Connect(address) => {
                let Some(device) = self.device(&address).cloned() else {
                    return;
                };
                // Searching and connecting at once often fails.
                self.stop_scan();
                // Sound goes to one place: what is connected is let go, and
                // so is what is being connected to.
                let others: Vec<(String, bool)> = self
                    .snapshot
                    .devices
                    .iter()
                    .filter(|d| d.path != device.path)
                    .filter(|d| d.connected || self.attempts.contains_key(&d.path))
                    .map(|d| (d.path.clone(), d.connected))
                    .collect();
                if self.moving.is_some() || others.iter().any(|(_, connected)| *connected) {
                    // Said before the first one goes, so that the music
                    // waits for the next and does not break off.
                    self.moving = Some(Moving {
                        to: device.path.clone(),
                        until: None,
                    });
                    self.config.sound.set(Goes::Moving);
                }
                for (other, _) in others {
                    self.let_go(&other);
                }
                self.failed.remove(&device.path);
                let stage = if device.paired {
                    Stage::Connecting
                } else {
                    Stage::Pairing
                };
                self.say(&format!(
                    "asked to connect \"{}\" ({}): {}",
                    device.name,
                    device.address,
                    if device.paired {
                        "connecting"
                    } else {
                        "pairing"
                    }
                ));
                self.begin(&device.path, stage);
            }
            Request::Disconnect(address) => {
                let Some(path) = self.device(&address).map(|d| d.path.clone()) else {
                    return;
                };
                self.say(&format!("asked to disconnect {address}"));
                self.let_go(&path);
            }
            Request::Search => {
                if self.snapshot.powered {
                    self.say("asked to search again");
                    self.start_scan();
                }
            }
            Request::Forget(address) => {
                let Some(device) = self.device(&address).cloned() else {
                    return;
                };
                self.say(&format!("asked to forget \"{}\" ({address})", device.name));
                self.attempts.remove(&device.path);
                self.moving.take_if(|moving| moving.to == device.path);
                self.failed.remove(&device.path);
                // BlueZ lets it go if it is connected, and drops the keys
                // it was paired with.
                let adapter = self.config.adapter.clone();
                let call = Message::call(BLUEZ, &adapter, ADAPTER, "RemoveDevice")
                    .arg(Value::Path(device.path.clone()));
                match self.bus.call(call, self.config.call) {
                    // Gone already is as good.
                    Ok(_) => {}
                    Err(Error::Remote { name, .. }) if name.ends_with(".DoesNotExist") => {}
                    Err(why) => {
                        self.say(&format!("it was not forgotten: {why}"));
                        return;
                    }
                }
                self.snapshot.devices.retain(|d| d.path != device.path);
            }
            Request::Stop => {}
        }
        self.publish();
    }

    /// What can be asked for while BlueZ is stopped or on its way: the radio
    /// on or off, and a device to be forgotten.
    fn handle_without_bluez(&mut self, request: Request) {
        match request {
            Request::Power(true) => {
                self.say("asked to switch on, and BlueZ is to be started");
                self.start_programs();
                if self.programs != Programs::Stopped {
                    self.turning = Some(Turning {
                        on: true,
                        until: Instant::now() + self.config.wake + SWITCH,
                        refused: 0,
                        again: false,
                    });
                }
            }
            Request::Power(false) => {
                self.say("asked to switch off again");
                self.turning = None;
            }
            Request::Forget(address) => {
                self.say(&format!(
                    "asked to forget {address}: BlueZ is to be started"
                ));
                self.snapshot.devices.retain(|d| d.address != address);
                self.to_forget.push(address);
                self.start_programs();
            }
            // Only with the radio on.
            Request::Connect(_) | Request::Disconnect(_) | Request::Search | Request::Stop => {}
        }
    }

    fn start_programs(&mut self) {
        let Some(services) = &self.config.services else {
            return;
        };
        if self.programs != Programs::Stopped {
            return;
        }
        let begun = services.lock().unwrap().start();
        match begun {
            Ok(()) => self.programs = Programs::Starting(Instant::now() + self.config.wake),
            Err(why) => self.say(&format!("BlueZ was not started: {why}")),
        }
    }

    /// Stops the programs once the radio has been off for long enough.
    fn rest_programs(&mut self) {
        let off = !self.snapshot.powered && self.turning.is_none();
        if self.config.services.is_none() || !self.alive || !off || self.misses > 0 {
            self.off_since = None;
            return;
        }
        let since = *self.off_since.get_or_insert_with(Instant::now);
        if since.elapsed() < self.config.rest_after {
            return;
        }
        self.off_since = None;
        let services = self.config.services.clone();
        let stopped = services.map(|services| services.lock().unwrap().stop());
        match stopped {
            Some(Ok(())) => {
                self.programs = Programs::Stopped;
                self.say("BlueZ is stopped: the radio has been off for a while");
            }
            Some(Err(why)) => {
                self.say(&format!("BlueZ is left running from now on: {why}"));
                self.config.services = None;
            }
            None => {}
        }
    }

    /// Looks for a BlueZ that was started. Whether there is one to go on with.
    fn programs_run(&mut self) -> bool {
        let until = match self.programs {
            Programs::Running => return true,
            Programs::Stopped => return false,
            Programs::Starting(until) => until,
        };
        let look = Duration::from_secs(1).min(self.config.call);
        match snapshot_within(&mut self.bus, &self.config.adapter, look) {
            Ok(snapshot) if snapshot.adapter => {
                self.snapshot = snapshot;
                self.say("BlueZ answers after its start");
            }
            answer => {
                if matches!(answer, Err(ref why) if !matches!(why, Error::Timeout | Error::Remote { .. }))
                {
                    self.open_again();
                }
                if Instant::now() < until {
                    return false;
                }
                // It goes on being asked, as when it falls silent.
                self.programs = Programs::Running;
                self.to_forget.clear();
                if let Some(services) = &self.config.services {
                    services.lock().unwrap().leave();
                }
                self.lost("BlueZ did not come after its start");
                return false;
            }
        }
        self.programs = Programs::Running;
        let services = self.config.services.clone();
        if let Some(Err(why)) = services.map(|services| services.lock().unwrap().ready()) {
            self.say(&format!("not everything around BlueZ was started: {why}"));
        }
        if let Some(turning) = &mut self.turning {
            turning.until = Instant::now() + SWITCH;
            turning.again = true;
        }
        for address in std::mem::take(&mut self.to_forget) {
            self.handle(Request::Forget(address));
        }
        true
    }

    fn device(&self, address: &str) -> Option<&Seen> {
        self.snapshot.devices.iter().find(|d| d.address == address)
    }

    /// Disconnects a device, or ends the attempt to connect to it.
    fn let_go(&mut self, path: &str) {
        self.moving.take_if(|moving| moving.to == path);
        if let Some(attempt) = self.attempts.remove(path)
            && attempt.stage == Stage::Pairing
        {
            let _ = self
                .bus
                .send(Message::call(BLUEZ, path, DEVICE, "CancelPairing"));
        }
        let _ = self
            .bus
            .send(Message::call(BLUEZ, path, DEVICE, "Disconnect"));
    }

    /// Whether sound is still on its way from one device to another: until
    /// the new one is connected and the old one gone, or nobody is
    /// connecting to it any more.
    fn still_moving(&mut self) -> bool {
        let Some(moving) = &self.moving else {
            return false;
        };
        let still = match moving.until {
            _ if self.attempts.contains_key(&moving.to) => true,
            None => false,
            Some(until) => {
                let connected = |there: bool| {
                    let mut devices = self.snapshot.devices.iter();
                    devices.any(|d| d.connected && (d.path == moving.to) == there)
                };
                Instant::now() < until && (!connected(true) || connected(false))
            }
        };
        if !still {
            self.moving = None;
        }
        still
    }

    /// A device is connected and takes no sound. First its sound alone is
    /// asked for; if there is still none, it is disconnected and connected
    /// again, which is what has helped when done by hand; and after that it
    /// is let go, so that it does not say "connected" and stay silent.
    fn mend(&mut self) {
        if self.moving.is_some() || !self.attempts.is_empty() {
            return;
        }
        let mut devices = self.snapshot.devices.iter();
        let Some(path) = devices.find(|d| d.connected).map(|d| d.path.clone()) else {
            return;
        };
        let tried = match &self.mended {
            Some((who, tried, at)) if *who == path && at.elapsed() < MENDED => *tried,
            _ => 0,
        };
        match tried {
            0 => {
                self.say(&format!("{path} takes no sound: asking for its sound"));
                self.mend_by(&path, Stage::Sound);
            }
            1 => self.connect_afresh(&path),
            _ => {
                self.say(&format!("{path} still takes no sound: letting it go"));
                self.mended = None;
                self.let_go(&path);
                self.failed.insert(path);
            }
        }
    }

    fn connect_afresh(&mut self, path: &str) {
        let mut devices = self.snapshot.devices.iter();
        if !devices.any(|d| d.path == path && d.connected) {
            // It has gone away meanwhile: put back in its case, most
            // likely, and not to be called back from there.
            self.moving = None;
            return;
        }
        self.say(&format!("{path} takes no sound: connecting it afresh"));
        self.mend_by(path, Stage::LettingGo);
    }

    fn mend_by(&mut self, path: &str, stage: Stage) {
        self.stop_scan();
        let tried = if stage == Stage::Sound { 1 } else { 2 };
        self.mended = Some((path.to_owned(), tried, Instant::now()));
        // The music waits while this is under way.
        self.moving = Some(Moving {
            to: path.to_owned(),
            until: None,
        });
        self.begin(path, stage);
    }

    /// Sends the call that starts a stage; its answer comes when BlueZ is
    /// done, which for a device that is not there is some seconds later.
    fn begin(&mut self, path: &str, stage: Stage) {
        let member = match stage {
            Stage::Pairing => "Pair",
            Stage::Connecting => "Connect",
            Stage::Sound => "ConnectProfile",
            Stage::LettingGo => "Disconnect",
        };
        let mut call = Message::call(BLUEZ, path, DEVICE, member);
        let mut within = self.config.attempt;
        if stage == Stage::Sound {
            call = call.arg(Value::Str(AUDIO_SINK.into()));
        }
        if matches!(stage, Stage::Sound | Stage::LettingGo) {
            // Nobody is to be found first: it is connected.
            within /= 4;
        }
        match self.bus.send(call) {
            Ok(serial) => {
                let attempt = Attempt {
                    stage,
                    serial,
                    deadline: Instant::now() + within,
                };
                self.attempts.insert(path.to_owned(), attempt);
            }
            Err(_) => {
                self.failed.insert(path.to_owned());
            }
        }
    }

    /// Nothing under way any more, before the radio goes off.
    fn rest(&mut self) {
        self.attempts.clear();
        self.moving = None;
        self.failed.clear();
        self.stop_scan();
    }

    fn set_power(&mut self, on: bool) -> Result<()> {
        self.set(&self.config.adapter.clone(), ADAPTER, "Powered", on)
    }

    /// Asks BlueZ to switch the radio. Whether it has done so is seen in
    /// [`step`](Self::step).
    fn turn(&mut self) {
        let Some(mut turning) = self.turning else {
            return;
        };
        turning.again = false;
        let answer = self.set_power(turning.on);
        if let Err(why) = &answer {
            let on = if turning.on { "on" } else { "off" };
            self.say(&format!("the radio did not turn {on}: {why}"));
        }
        self.turning = match answer {
            Ok(()) if !turning.on => {
                self.snapshot.powered = false;
                self.snapshot.discovering = false;
                None
            }
            // Slow to answer is not a no.
            Ok(()) | Err(Error::Timeout) => Some(turning),
            Err(Error::Remote { .. }) if turning.refused + 1 < REFUSALS => {
                turning.refused += 1;
                turning.again = true;
                Some(turning)
            }
            Err(_) => None,
        };
    }

    fn start_scan(&mut self) {
        let adapter = self.config.adapter.clone();
        // Headphones and speakers are classic Bluetooth; leaving the
        // low-energy scan out keeps beacons and watches out of the list.
        let filter = Value::properties(vec![("Transport", Value::Str("bredr".into()))]);
        let call = Message::call(BLUEZ, &adapter, ADAPTER, "SetDiscoveryFilter").arg(filter);
        let _ = self.bus.call(call, self.config.call);
        match self.bus.call(
            Message::call(BLUEZ, &adapter, ADAPTER, "StartDiscovery"),
            self.config.call,
        ) {
            Ok(_) => {
                self.scan_until = Some(Instant::now() + self.config.scan);
                self.snapshot.discovering = true;
            }
            // Already searching is as good.
            Err(Error::Remote { name, .. }) if name.ends_with(".InProgress") => {
                self.scan_until = Some(Instant::now() + self.config.scan);
            }
            Err(why) => self.say(&format!("the search did not start: {why}")),
        }
    }

    fn stop_scan(&mut self) {
        if self.scan_until.take().is_some() {
            let adapter = self.config.adapter.clone();
            let _ = self.bus.call(
                Message::call(BLUEZ, &adapter, ADAPTER, "StopDiscovery"),
                self.config.call,
            );
        }
    }

    fn set(&mut self, path: &str, interface: &str, name: &str, value: bool) -> Result<()> {
        let call = Message::call(BLUEZ, path, PROPERTIES, "Set")
            .arg(Value::Str(interface.into()))
            .arg(Value::Str(name.into()))
            .arg(Value::Variant(Box::new(Value::Bool(value))));
        self.bus.call(call, self.config.call).map(|_| ())
    }

    /// One round: ask what there is, take in the answers that have come,
    /// move what is under way along, and publish.
    fn step(&mut self) {
        if !self.programs_run() {
            self.publish();
            return;
        }
        match snapshot_within(&mut self.bus, &self.config.adapter, self.config.call) {
            Ok(snapshot) if !snapshot.adapter => {
                self.misses = 0;
                self.lost(&format!("BlueZ has no adapter at {}", self.config.adapter));
                return;
            }
            Ok(snapshot) => {
                self.misses = 0;
                if !self.alive {
                    self.alive = true;
                    self.say("BlueZ answers again");
                }
                self.snapshot = snapshot;
            }
            // BlueZ is slow to answer while it brings the radio up, so one
            // answer that does not come means nothing yet.
            Err(why @ (Error::Timeout | Error::Remote { .. })) => {
                self.misses += 1;
                if self.misses >= MISSES {
                    self.lost(&why.to_string());
                    return;
                }
            }
            // The connection itself is broken.
            Err(why) => {
                self.lost(&why.to_string());
                self.open_again();
                return;
            }
        }
        loop {
            match self.bus.next(Duration::ZERO) {
                Ok(Some(message)) => self.answered(message),
                Ok(None) => break,
                Err(why) => {
                    self.lost(&why.to_string());
                    self.open_again();
                    return;
                }
            }
        }
        let now = Instant::now();
        let late: Vec<String> = self
            .attempts
            .iter()
            .filter(|(_, attempt)| attempt.deadline <= now)
            .map(|(path, _)| path.clone())
            .collect();
        for path in late {
            match self.attempts.remove(&path).map(|a| a.stage) {
                Some(Stage::Sound) => self.connect_afresh(&path),
                Some(Stage::LettingGo) => self.begin(&path, Stage::Connecting),
                _ => {
                    self.failed.insert(path);
                }
            }
        }
        if self.config.sound.take_asked() && self.snapshot.powered {
            self.mend();
        }
        if let Some(turning) = self.turning {
            if self.snapshot.powered == turning.on {
                self.turning = None;
                if turning.on {
                    self.start_scan();
                }
            } else if turning.until <= now {
                self.say("the radio was not switched in time");
                self.turning = None;
            } else if turning.again {
                self.turn();
            }
        }
        if self.scan_until.is_some_and(|until| until <= now) {
            self.stop_scan();
            self.snapshot.discovering = false;
        }
        if !self.snapshot.powered {
            self.attempts.clear();
            self.failed.clear();
            self.scan_until = None;
        }
        for device in &self.snapshot.devices {
            if !self.order.contains(&device.path) {
                self.order.push(device.path.clone());
            }
        }
        self.order
            .retain(|path| self.snapshot.devices.iter().any(|d| &d.path == path));
        self.rest_programs();
        self.publish();
    }

    /// An answer to the call that started a stage.
    fn answered(&mut self, message: Message) {
        let path = self
            .attempts
            .iter()
            .find(|(_, attempt)| Some(attempt.serial) == message.reply_to)
            .map(|(path, _)| path.clone());
        let Some(path) = path else { return };
        let stage = self.attempts.remove(&path).map(|a| a.stage);
        // Unless another attempt follows below.
        if let Some(moving) = self.moving.as_mut().filter(|m| m.to == path) {
            moving.until = Some(Instant::now() + self.config.settle);
        }
        match stage {
            Some(Stage::Sound) => {
                // Being at it already is as good; if nothing comes of that,
                // the sound asks again.
                let error = message.error.as_deref().unwrap_or("");
                if message.kind != ERROR
                    || [".InProgress", ".AlreadyConnected"]
                        .iter()
                        .any(|fine| error.ends_with(fine))
                {
                    self.say(&format!("BlueZ has asked {path} for its sound {error}"));
                } else {
                    self.say(&format!(
                        "no sound from {path}: {} ({error})",
                        message.text()
                    ));
                    self.connect_afresh(&path);
                }
                return;
            }
            // Gone, or gone before it was asked to be.
            Some(Stage::LettingGo) => {
                self.begin(&path, Stage::Connecting);
                return;
            }
            _ => {}
        }
        let already = message
            .error
            .as_deref()
            .is_some_and(|e| e.ends_with(".AlreadyExists"));
        if message.kind == ERROR && !(stage == Some(Stage::Pairing) && already) {
            self.say(&format!(
                "{} {path} failed: {} ({})",
                if stage == Some(Stage::Pairing) {
                    "pairing with"
                } else {
                    "connecting to"
                },
                message.text(),
                message.error.as_deref().unwrap_or("")
            ));
            self.failed.insert(path);
            return;
        }
        self.say(&format!(
            "{} {path}",
            if stage == Some(Stage::Pairing) {
                "paired with"
            } else {
                "BlueZ says connected to"
            }
        ));
        if stage == Some(Stage::Pairing) {
            // Trusted, so that it may connect by itself next time.
            let _ = self.set(&path, DEVICE, "Trusted", true);
            self.begin(&path, Stage::Connecting);
        }
    }

    fn publish(&mut self) {
        let power = if !self.alive {
            Power::Unavailable
        } else if self.snapshot.powered {
            Power::On
        } else if self.turning.is_some_and(|t| t.on) {
            Power::TurningOn
        } else {
            Power::Off
        };
        // Every device BlueZ has, in the order each was first seen.
        let seen: Vec<&Seen> = self
            .order
            .iter()
            .chain(
                // Before the first round, in the order BlueZ gave.
                self.snapshot
                    .devices
                    .iter()
                    .map(|d| &d.path)
                    .filter(|path| !self.order.contains(path)),
            )
            .filter_map(|path| self.snapshot.devices.iter().find(|d| &d.path == path))
            .collect();
        let device = |seen: &Seen| {
            let link = if power != Power::On {
                Link::Paired
            } else if self.attempts.contains_key(&seen.path) {
                Link::Connecting
            } else if seen.connected {
                Link::Connected
            } else if self.failed.contains(&seen.path) {
                Link::Failed
            } else if seen.paired {
                Link::Paired
            } else {
                Link::New
            };
            Device {
                id: seen.address.clone(),
                name: seen.name.clone(),
                link,
                kind: seen.kind(),
            }
        };
        let mut devices = Vec::new();
        if power == Power::On {
            // Remembered devices first.
            for remembered in [true, false] {
                let listed = seen.iter().filter(|d| d.listed() && d.paired == remembered);
                devices.extend(listed.map(|d| device(d)));
            }
        }
        // What is remembered is known whether the radio is on or not, as
        // long as BlueZ answers.
        let known: Vec<Device> = if self.alive {
            seen.iter()
                .filter(|d| d.paired)
                .map(|d| device(d))
                .collect()
        } else {
            Vec::new()
        };
        if self.still_moving() {
            self.config.sound.set(Goes::Moving);
        } else if self.alive {
            let connected = devices.iter().any(|d| d.link == Link::Connected);
            self.config
                .sound
                .set(if connected { Goes::Other } else { Goes::Main });
        }
        let state = State {
            power,
            scanning: power == Power::On && self.snapshot.discovering,
            devices,
            known,
        };
        let mut shared = self.shared.lock().unwrap();
        let settled = if self.turning.is_none() {
            self.powers
        } else {
            shared.settled
        };
        if shared.state != state || shared.settled != settled || shared.change == 0 {
            shared.state = state;
            shared.settled = settled;
            shared.change += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headphones_are_listed_and_phones_are_not() {
        let seen = |named, class, icon: &str, plays_sound, services| Seen {
            named,
            class,
            icon: icon.into(),
            plays_sound,
            services,
            ..Seen::default()
        };
        // Headphones, by the class they announce (0x240404: audio, headset).
        assert!(seen(true, 0x24_0404, "audio-card", false, 0).listed());
        // By the service alone.
        assert!(seen(true, 0, "", true, 3).listed());
        // Something with a name that says nothing else about itself.
        assert!(seen(true, 0, "", false, 0).listed());
        // A phone (0x5a020c) and a laptop (0x3c010c).
        assert!(!seen(true, 0x5a_020c, "phone", false, 4).listed());
        assert!(!seen(true, 0x3c_010c, "computer", false, 0).listed());
        // Headphones that have not given a name yet.
        assert!(!seen(false, 0x24_0404, "audio-card", false, 0).listed());
        // Anything remembered is listed, whatever it is.
        let phone = Seen {
            paired: true,
            ..seen(true, 0x5a_020c, "phone", false, 4)
        };
        assert!(phone.listed());
    }

    #[test]
    fn a_device_says_what_kind_of_thing_it_is() {
        let seen = |class, icon: &str| Seen {
            class,
            icon: icon.into(),
            ..Seen::default()
        };
        // The owner's AirPods announce 0x240418: audio, headphones. BlueZ
        // gives them the icon of a sound card.
        assert_eq!(seen(0x24_0418, "audio-card").kind(), Kind::Headphones);
        assert_eq!(seen(0x24_0404, "audio-card").kind(), Kind::Headphones);
        assert_eq!(seen(0x24_0414, "audio-card").kind(), Kind::Speaker);
        assert_eq!(seen(0x24_0420, "audio-card").kind(), Kind::Car);
        assert_eq!(seen(0x08_043c, "video-display").kind(), Kind::Television);
        assert_eq!(seen(0x5a_020c, "phone").kind(), Kind::Phone);
        assert_eq!(seen(0x3c_010c, "computer").kind(), Kind::Computer);
        // No class: the icon, if it says anything.
        assert_eq!(seen(0, "audio-headset").kind(), Kind::Headphones);
        assert_eq!(seen(0, "audio-card").kind(), Kind::Unknown);
        assert_eq!(seen(0, "").kind(), Kind::Unknown);
    }
}
