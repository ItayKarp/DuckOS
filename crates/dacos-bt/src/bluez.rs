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
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use dacos_ui_model::bluetooth::{Bluetooth, Device, Kind, Link, Power, State};

use crate::SYSTEM_BUS;
use crate::bus::Bus;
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
    /// How long BlueZ may take over one answer. After a few answers in a
    /// row that did not come, the switch says Bluetooth is not available,
    /// until BlueZ answers again.
    pub call: Duration,
    /// Kept set while a device that plays sound is connected, for whoever
    /// decides where the music goes ([`dacos_audio::Routed`]). While BlueZ
    /// is not answering it is left as it was: the headphones may well still
    /// be there, and if they are not, the sound finds that out by itself.
    pub sound: Arc<AtomicBool>,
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
            call: CALL,
            sound: Arc::default(),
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
    /// Counts the changes to `state`.
    change: u64,
}

/// Bluetooth through the player's own BlueZ. See the module's description.
pub struct BluezBluetooth {
    state: State,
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
        let mut worker = Worker {
            bus,
            config,
            shared: shared.clone(),
            // What DACOS switched on, it switches off when it goes.
            found_on: first.powered,
            snapshot: first,
            turning_on: None,
            scan_until: None,
            attempts: HashMap::new(),
            failed: HashSet::new(),
            order: Vec::new(),
            misses: 0,
            alive: true,
            reopen,
            ended: false,
            since: Instant::now(),
        };
        worker.publish();
        let state = shared.lock().unwrap().state.clone();
        let handle = std::thread::Builder::new()
            .name("bluetooth".into())
            .stack_size(256 * 1024)
            .spawn(move || worker.run(inbox))
            .map_err(Error::Io)?;
        Ok(BluezBluetooth {
            state,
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
}

impl Bluetooth for BluezBluetooth {
    fn state(&self) -> &State {
        &self.state
    }

    fn set_power(&mut self, on: bool) {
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
        let shared = self.shared.lock().unwrap();
        if shared.change != self.seen_change {
            self.seen_change = shared.change;
            self.state = shared.state.clone();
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
}

struct Attempt {
    stage: Stage,
    /// The serial of the call whose answer ends this stage.
    serial: u32,
    deadline: Instant,
}

struct Worker {
    bus: Bus,
    config: Config,
    shared: Arc<Mutex<Shared>>,
    /// The radio was already on when DACOS started.
    found_on: bool,
    snapshot: Snapshot,
    /// Asked to turn on, and until when that is believed.
    turning_on: Option<Instant>,
    /// When the search is to be stopped.
    scan_until: Option<Instant>,
    /// Devices being paired with or connected to, by path.
    attempts: HashMap<String, Attempt>,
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
    /// The bus can be connected to again if the connection breaks.
    reopen: bool,
    /// Nothing more can be done: the connection broke and cannot be made
    /// again.
    ended: bool,
    since: Instant,
}

impl Worker {
    fn run(mut self, inbox: Receiver<Request>) {
        while !self.ended {
            let busy = self.alive && (self.snapshot.powered || self.turning_on.is_some());
            let wait = if busy {
                self.config.poll_on
            } else {
                self.config.poll_off
            };
            let mut next = match inbox.recv_timeout(wait) {
                Ok(request) => Some(request),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(Request::Stop),
            };
            while let Some(request) = next {
                if matches!(request, Request::Stop) {
                    self.leave();
                    return;
                }
                // What is asked of a BlueZ that does not answer is dropped,
                // not kept for later: the switch says it is not available.
                if self.alive {
                    self.handle(request);
                }
                next = inbox.try_recv().ok();
            }
            self.step();
        }
        self.publish();
    }

    /// Puts the radio back as it was found.
    fn leave(&mut self) {
        if !self.found_on && (self.snapshot.powered || self.turning_on.is_some()) {
            if !self.alive {
                // One short try, so that leaving does not take long.
                self.config.call = self.config.call.min(Duration::from_secs(1));
            }
            self.power_off();
        }
        self.config.sound.store(false, Ordering::Relaxed);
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
        self.failed.clear();
        self.turning_on = None;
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
        match request {
            Request::Power(true) => {
                self.say("asked to switch on");
                if self.snapshot.powered {
                    self.start_scan();
                    return;
                }
                self.turning_on = Some(Instant::now() + Duration::from_secs(10));
                self.publish();
                if let Err(why) = self.set(&self.config.adapter.clone(), ADAPTER, "Powered", true) {
                    self.say(&format!("the radio would not turn on: {why}"));
                    self.turning_on = None;
                }
            }
            Request::Power(false) => {
                self.say("asked to switch off");
                self.power_off();
            }
            Request::Connect(address) => {
                let Some(device) = self.device(&address).cloned() else {
                    return;
                };
                // Searching and connecting at once often fails.
                self.stop_scan();
                // Sound goes to one place.
                let others: Vec<String> = self
                    .snapshot
                    .devices
                    .iter()
                    .filter(|d| d.connected && d.path != device.path)
                    .map(|d| d.path.clone())
                    .collect();
                for other in others {
                    self.attempts.remove(&other);
                    let _ = self
                        .bus
                        .send(Message::call(BLUEZ, &other, DEVICE, "Disconnect"));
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
                if let Some(attempt) = self.attempts.remove(&path)
                    && attempt.stage == Stage::Pairing
                {
                    let _ = self
                        .bus
                        .send(Message::call(BLUEZ, &path, DEVICE, "CancelPairing"));
                }
                let _ = self
                    .bus
                    .send(Message::call(BLUEZ, &path, DEVICE, "Disconnect"));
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

    fn device(&self, address: &str) -> Option<&Seen> {
        self.snapshot.devices.iter().find(|d| d.address == address)
    }

    /// Sends the call that starts a stage; its answer comes when BlueZ is
    /// done, which for a device that is not there is some seconds later.
    fn begin(&mut self, path: &str, stage: Stage) {
        let member = match stage {
            Stage::Pairing => "Pair",
            Stage::Connecting => "Connect",
        };
        match self.bus.send(Message::call(BLUEZ, path, DEVICE, member)) {
            Ok(serial) => {
                let attempt = Attempt {
                    stage,
                    serial,
                    deadline: Instant::now() + self.config.attempt,
                };
                self.attempts.insert(path.to_owned(), attempt);
            }
            Err(_) => {
                self.failed.insert(path.to_owned());
            }
        }
    }

    fn power_off(&mut self) {
        self.attempts.clear();
        self.failed.clear();
        self.turning_on = None;
        self.stop_scan();
        if let Err(why) = self.set(&self.config.adapter.clone(), ADAPTER, "Powered", false) {
            self.say(&format!("the radio would not turn off: {why}"));
        }
        self.snapshot.powered = false;
        self.snapshot.discovering = false;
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
            Ok(_) => self.scan_until = Some(Instant::now() + self.config.scan),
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
            self.attempts.remove(&path);
            self.failed.insert(path);
        }
        if let Some(until) = self.turning_on {
            if self.snapshot.powered {
                self.turning_on = None;
                self.start_scan();
            } else if until <= now {
                self.turning_on = None;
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
        self.publish();
    }

    /// An answer to `Pair` or `Connect`.
    fn answered(&mut self, message: Message) {
        let path = self
            .attempts
            .iter()
            .find(|(_, attempt)| Some(attempt.serial) == message.reply_to)
            .map(|(path, _)| path.clone());
        let Some(path) = path else { return };
        let stage = self.attempts.remove(&path).map(|a| a.stage);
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
        } else if self.turning_on.is_some() {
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
        if self.alive {
            let connected = devices.iter().any(|d| d.link == Link::Connected);
            self.config.sound.store(connected, Ordering::Relaxed);
        }
        let state = State {
            power,
            scanning: power == Power::On && self.snapshot.discovering,
            devices,
            known,
        };
        let mut shared = self.shared.lock().unwrap();
        if shared.state != state || shared.change == 0 {
            shared.state = state;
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
