//! The player's Wi-Fi, through `wpa_supplicant`.
//!
//! One thread does the talking. The interface's requests go to it down a
//! channel and return at once; it asks how things stand twice a second and
//! publishes that as a [`State`], as the Bluetooth thread does.
//!
//! A network that was joined is written down by `wpa_supplicant` in its own
//! file, which is also the stock player's: what is joined in one is known to
//! the other. One that could not be joined is not kept.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use dacos_ui_model::wifi::{Link, Lock, Network, Power, State, Wifi};

use crate::wpa::{self, Control, Event, Heard, hex};

/// What Wi-Fi needs of the system around it.
pub trait System: Send {
    /// Switches the radio on and starts `wpa_supplicant`.
    fn turn_on(&mut self) -> io::Result<()>;
    fn turn_off(&mut self) -> io::Result<()>;
    /// Gets the player an address on the network it has joined, and keeps
    /// it, until told to stop.
    fn get_address(&mut self) -> io::Result<()>;
    fn stop_address(&mut self);
    /// There is a way from the network to the rest of the world. Switching
    /// the radio off takes that away and leaves the address, so that an
    /// address alone does not say much.
    fn has_route(&self) -> bool;
}

/// The stock system's own programs, as its scripts start them.
#[derive(Default)]
pub struct Player {
    address: Option<Child>,
}

fn run(program: &str, args: &[&str]) -> io::Result<()> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program}: {status}")))
    }
}

impl System for Player {
    fn turn_on(&mut self) -> io::Result<()> {
        run("ifconfig", &["wlan0", "up"])?;
        let file = "-c/data/wpa_supplicant.conf";
        run("wpa_supplicant", &["-Dnl80211", "-iwlan0", file, "-B"])
    }

    fn turn_off(&mut self) -> io::Result<()> {
        self.stop_address();
        run("/usr/bin/wifi_off.sh", &[])
    }

    fn get_address(&mut self) -> io::Result<()> {
        self.stop_address();
        let child = Command::new("udhcpc")
            .args(["-f", "-i", "wlan0", "-x", "hostname:DACOS"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        self.address = Some(child);
        Ok(())
    }

    fn stop_address(&mut self) {
        if let Some(mut child) = self.address.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn has_route(&self) -> bool {
        // The columns are the interface and where the route goes: to
        // everywhere, if that is 0.
        std::fs::read_to_string("/proc/net/route").is_ok_and(|routes| {
            routes.lines().any(|line| {
                let mut columns = line.split_whitespace();
                columns.next() == Some("wlan0") && columns.next() == Some("00000000")
            })
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop_address();
    }
}

pub struct Config {
    /// `wpa_supplicant`'s socket for the radio.
    pub control: PathBuf,
    /// Where this end's own sockets can be.
    pub folder: PathBuf,
    pub poll: Duration,
    /// How long joining may take before it has failed.
    pub attempt: Duration,
    /// How long an address may take that somebody else may be getting
    /// already, before it is asked for here.
    pub address: Duration,
    /// Called whenever a network has been joined, on a thread of its own.
    pub joined: Arc<dyn Fn() + Send + Sync>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            control: "/var/run/wpa_supplicant/wlan0".into(),
            folder: "/tmp".into(),
            poll: Duration::from_millis(500),
            attempt: Duration::from_secs(25),
            address: Duration::from_secs(2),
            joined: Arc::new(|| ()),
        }
    }
}

enum Request {
    Power(bool),
    Join(String, Option<String>),
    Leave,
    Forget(String),
    Search,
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

/// Wi-Fi through the player's own `wpa_supplicant`.
pub struct SupplicantWifi {
    state: State,
    /// The requests to switch the radio, and what the last one asked for.
    asked: u64,
    wanted: bool,
    seen_change: u64,
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Request>,
    worker: Option<JoinHandle<()>>,
}

impl SupplicantWifi {
    /// Looks whether Wi-Fi is on and follows it from then on. At the end it
    /// is left on or off as it was found.
    pub fn start(config: Config, system: Box<dyn System>) -> io::Result<SupplicantWifi> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (requests, inbox) = channel();
        let mut worker = Worker {
            config,
            system,
            shared: shared.clone(),
            radio: None,
            found_on: false,
            turning_on: None,
            powers: 0,
            searching: None,
            heard: Vec::new(),
            order: Vec::new(),
            remembered: Vec::new(),
            attempt: None,
            refused: HashMap::new(),
            joined: None,
        };
        worker.connect();
        worker.found_on = worker.radio.is_some();
        worker.look();
        let state = shared.lock().unwrap().state.clone();
        let handle = std::thread::Builder::new()
            .name("wifi".into())
            .stack_size(256 * 1024)
            .spawn(move || worker.run(inbox))?;
        Ok(SupplicantWifi {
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
        let _ = self.requests.send(request);
    }

    /// The radio as it was asked to be, while that is being seen to: the
    /// switch answers the finger and not the radio. If it does not come to
    /// that, the switch goes back when the thread has given up.
    fn show_wanted(&mut self) {
        self.state = State {
            power: if self.wanted {
                Power::TurningOn
            } else {
                Power::Off
            },
            ..State::default()
        };
    }
}

impl Wifi for SupplicantWifi {
    fn state(&self) -> &State {
        &self.state
    }

    fn set_power(&mut self, on: bool) {
        self.asked += 1;
        self.wanted = on;
        self.show_wanted();
        self.ask(Request::Power(on));
    }

    fn join(&mut self, id: &str, password: Option<&str>) {
        self.ask(Request::Join(id.to_owned(), password.map(str::to_owned)));
    }

    fn leave(&mut self) {
        self.ask(Request::Leave);
    }

    fn forget(&mut self, id: &str) {
        self.ask(Request::Forget(id.to_owned()));
    }

    fn search(&mut self) {
        self.ask(Request::Search);
    }

    fn tick(&mut self, _elapsed_ms: u32) {
        // Never waits: if the thread is writing, the next frame will do.
        let settled = match self.shared.try_lock() {
            Ok(shared) if shared.change != self.seen_change => {
                self.state = shared.state.clone();
                self.seen_change = shared.change;
                shared.settled == self.asked
            }
            _ => return,
        };
        if !settled {
            self.show_wanted();
        }
    }
}

impl Drop for SupplicantWifi {
    fn drop(&mut self) {
        self.ask(Request::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// The two connections: for asking, and for being told.
struct Radio {
    control: Control,
    events: Control,
}

/// A network being joined at the listener's wish.
struct Attempt {
    id: String,
    network: u32,
    since: Instant,
}

/// The network `wpa_supplicant` is on.
struct Joined {
    network: u32,
    since: Instant,
    /// When an address was asked for here.
    asked: Option<Instant>,
    /// And there is one.
    ready: bool,
}

struct Worker {
    config: Config,
    system: Box<dyn System>,
    shared: Arc<Mutex<Shared>>,
    /// There while the radio is on.
    radio: Option<Radio>,
    found_on: bool,
    turning_on: Option<TurningOn>,
    /// The requests to switch the radio that have been taken up.
    powers: u64,
    /// When the search under way began.
    searching: Option<Instant>,
    heard: Vec<Heard>,
    /// The networks in the order they are listed: as they were first heard,
    /// so that the list does not move about under the finger.
    order: Vec<String>,
    remembered: Vec<(u32, Vec<u8>)>,
    attempt: Option<Attempt>,
    /// Networks that would not be joined, and how.
    refused: HashMap<String, Link>,
    joined: Option<Joined>,
}

/// How long to wait for the end of a search to be told of.
const SEARCH: Duration = Duration::from_secs(12);
/// How long `wpa_supplicant` may take to start, and how many times that is
/// tried before the radio counts as not to be switched on.
const START: Duration = Duration::from_secs(5);
const STARTS: u32 = 3;
/// How long it may take to go.
const GO: Duration = Duration::from_secs(2);
/// How often it is looked for while the radio is on its way on.
const SOON: Duration = Duration::from_millis(100);

/// The radio on its way on.
struct TurningOn {
    /// The last time `wpa_supplicant` was started, whether that failed at
    /// once, and the how manieth time it was.
    started: Instant,
    failed: bool,
    starts: u32,
}

impl Worker {
    fn run(mut self, inbox: Receiver<Request>) {
        'all: loop {
            let wait = match self.turning_on {
                Some(_) => self.config.poll.min(SOON),
                None => self.config.poll,
            };
            let mut requests = match inbox.recv_timeout(wait) {
                Ok(request) => vec![request],
                Err(RecvTimeoutError::Timeout) => Vec::new(),
                Err(RecvTimeoutError::Disconnected) => break,
            };
            requests.extend(inbox.try_iter());
            // Of several taps on the switch only the last counts: the radio
            // is not taken through all of them.
            let is_power = |r: &Request| matches!(r, Request::Power(_));
            let last = requests.iter().rposition(is_power);
            for (at, request) in requests.into_iter().enumerate() {
                if matches!(request, Request::Stop) {
                    break 'all;
                }
                if is_power(&request) {
                    self.powers += 1;
                    if Some(at) != last {
                        continue;
                    }
                }
                self.obey(request);
            }
            self.look();
        }
        let is_on = self.radio.is_some() || self.turning_on.is_some();
        if is_on != self.found_on {
            let _ = if self.found_on {
                self.system.turn_on()
            } else {
                self.system.turn_off()
            };
        }
    }

    fn connect(&mut self) {
        let Config {
            control, folder, ..
        } = &self.config;
        let radio = Control::connect(control, folder).and_then(|control_side| {
            control_side.ask("PING")?;
            Ok(Radio {
                events: Control::connect(control, folder)?.listen()?,
                control: control_side,
            })
        });
        if let Ok(radio) = radio {
            self.radio = Some(radio);
            self.turning_on = None;
            self.search();
        }
    }

    fn order(&self, command: &str) -> io::Result<()> {
        match &self.radio {
            Some(radio) => radio.control.order(command),
            None => Err(io::Error::other("Wi-Fi is off")),
        }
    }

    fn ask(&self, command: &str) -> io::Result<String> {
        match &self.radio {
            Some(radio) => radio.control.ask(command),
            None => Err(io::Error::other("Wi-Fi is off")),
        }
    }

    fn obey(&mut self, request: Request) {
        match request {
            Request::Power(true) => {
                if self.radio.is_none() && self.turning_on.is_none() {
                    self.turn_on(1);
                }
            }
            Request::Power(false) => {
                self.gone();
                // Until it has really gone: one that is on its way out still
                // answers, and would be taken for a radio that is on, or
                // keep the next one from starting.
                if !(self.turn_off() || self.turn_off()) {
                    println!("  Wi-Fi: wpa_supplicant did not go");
                }
            }
            Request::Search => self.search(),
            Request::Join(id, password) => {
                self.give_up();
                self.refused.remove(&id);
                match self.join(&id, password.as_deref()) {
                    Ok(network) => {
                        self.attempt = Some(Attempt {
                            id,
                            network,
                            since: Instant::now(),
                        });
                    }
                    Err(why) => {
                        println!("  Wi-Fi: joining did not start: {why}");
                        self.refused.insert(id, Link::Failed);
                        self.restore();
                    }
                }
            }
            Request::Leave => {
                self.give_up();
                let _ = self.order("DISCONNECT");
                self.left();
            }
            Request::Forget(id) => {
                self.give_up();
                if let Ok(answer) = self.ask("LIST_NETWORKS") {
                    self.remembered = wpa::remembered(&answer);
                }
                let here = self.joined.as_ref().map(|j| j.network);
                for (network, ssid) in self.remembered.clone() {
                    if hex(&ssid) == id {
                        let _ = self.order(&format!("REMOVE_NETWORK {network}"));
                        if here == Some(network) {
                            self.left();
                        }
                    }
                }
                let _ = self.order("SAVE_CONFIG");
                self.refused.remove(&id);
            }
            Request::Stop => {}
        }
    }

    fn turn_on(&mut self, starts: u32) {
        let begun = Instant::now();
        let outcome = self.system.turn_on();
        println!(
            "  Wi-Fi: start {starts} of wpa_supplicant took {} ms{}",
            begun.elapsed().as_millis(),
            match &outcome {
                Ok(()) => String::new(),
                Err(why) => format!(" and failed: {why}"),
            }
        );
        self.turning_on = Some(TurningOn {
            started: Instant::now(),
            failed: outcome.is_err(),
            starts,
        });
    }

    /// Whether the radio went off.
    fn turn_off(&mut self) -> bool {
        let begun = Instant::now();
        if let Err(why) = self.system.turn_off() {
            println!("  Wi-Fi did not go off: {why}");
        }
        while self.answers() {
            if begun.elapsed() > GO {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("  Wi-Fi: off after {} ms", begun.elapsed().as_millis());
        true
    }

    /// There is a `wpa_supplicant` at the other end.
    fn answers(&self) -> bool {
        Control::connect(&self.config.control, &self.config.folder)
            .and_then(|control| control.ask("PING"))
            .is_ok()
    }

    /// The radio is off, or `wpa_supplicant` has stopped answering.
    fn gone(&mut self) {
        self.left();
        self.radio = None;
        self.turning_on = None;
        self.searching = None;
        self.attempt = None;
        self.heard.clear();
        self.order.clear();
        self.refused.clear();
    }

    fn left(&mut self) {
        if self.joined.take().is_some() {
            self.system.stop_address();
        }
    }

    fn search(&mut self) {
        // Refused while one is under way, which then will do.
        if self.ask("SCAN").is_ok() {
            self.searching = Some(Instant::now());
        }
    }

    /// Starts joining a network, and gives its number.
    fn join(&mut self, id: &str, password: Option<&str>) -> io::Result<u32> {
        // The numbers may have changed since the last look.
        self.remembered = wpa::remembered(&self.ask("LIST_NETWORKS")?);
        let known = self.remembered.iter().find(|(_, ssid)| hex(ssid) == id);
        let network = match known {
            Some((network, _)) => *network,
            None => {
                let number = self.ask("ADD_NETWORK")?;
                let network = number
                    .trim()
                    .parse()
                    .map_err(|_| io::Error::other("no new network"))?;
                self.order(&format!("SET_NETWORK {network} ssid {id}"))?;
                if password.is_none() {
                    self.order(&format!("SET_NETWORK {network} key_mgmt NONE"))?;
                }
                network
            }
        };
        if let Some(password) = password {
            self.order(&format!("SET_NETWORK {network} key_mgmt WPA-PSK"))?;
            self.order(&format!("SET_NETWORK {network} psk \"{password}\""))?;
        }
        self.left();
        self.order(&format!("SELECT_NETWORK {network}"))?;
        Ok(network)
    }

    /// Lets go of an attempt that has not come to anything.
    fn give_up(&mut self) {
        if self.attempt.take().is_some() {
            self.restore();
        }
    }

    /// Back to the networks as they were written down: without the one that
    /// was being tried, and with none of the others set aside for it.
    fn restore(&mut self) {
        let _ = self.order("RECONFIGURE");
    }

    /// Looks at how things stand, and says so.
    fn look(&mut self) {
        if self.radio.is_none() {
            self.connect();
            let in_vain = |t: &TurningOn| t.failed || t.started.elapsed() > START;
            if let Some(starts) = self
                .turning_on
                .as_ref()
                .filter(|t| in_vain(t))
                .map(|t| t.starts)
            {
                // From a clean start, or cleanly off.
                self.turn_off();
                if starts < STARTS {
                    self.turn_on(starts + 1);
                } else {
                    println!("  Wi-Fi: the radio did not come on");
                    self.turning_on = None;
                }
            }
        }
        if self.radio.is_some() && self.follow().is_err() {
            self.gone();
        }
        self.publish();
    }

    fn follow(&mut self) -> io::Result<()> {
        let status = self.ask("STATUS")?;
        self.remembered = wpa::remembered(&self.ask("LIST_NETWORKS")?);
        let events = self.radio.as_ref().map(|r| r.events.told());
        for event in events.unwrap_or_default() {
            match event {
                Event::Searched => {
                    self.searching = None;
                    self.heard = wpa::heard(&self.ask("SCAN_RESULTS")?);
                }
                Event::Refused { network, password } => self.refused(network, password),
            }
        }
        if self.searching.is_some_and(|since| since.elapsed() > SEARCH) {
            self.searching = None;
        }

        let on = (wpa::value(&status, "wpa_state") == Some("COMPLETED"))
            .then(|| wpa::value(&status, "id")?.parse::<u32>().ok())
            .flatten();
        let has_address = wpa::value(&status, "ip_address").is_some();
        match on {
            None => self.left(),
            Some(network) => {
                if self.joined.as_ref().is_none_or(|j| j.network != network) {
                    self.left();
                    self.joined = Some(Joined {
                        network,
                        since: Instant::now(),
                        asked: None,
                        ready: false,
                    });
                }
                self.arrive(has_address);
            }
        }
        let late = |a: &Attempt| a.since.elapsed() > self.config.attempt;
        if self.attempt.as_ref().is_some_and(late) {
            let network = self.attempt.as_ref().map_or(0, |a| a.network);
            self.refused(network, false);
        }
        Ok(())
    }

    /// On a network: sees to the address, and once there is one, that the
    /// network is remembered.
    fn arrive(&mut self, has_address: bool) {
        // The address of the network before may still be there when one is
        // left for another, so one is always asked for after an attempt.
        let tried = self.attempt.is_some();
        let Some(joined) = &mut self.joined else {
            return;
        };
        let wanted = if tried {
            joined.asked.is_none()
        } else {
            // Somebody else may be getting one already. An address that leads
            // nowhere is left from before the radio was switched off.
            !(has_address && self.system.has_route())
                && joined.asked.is_none()
                && joined.since.elapsed() > self.config.address
        };
        if wanted {
            joined.asked = Some(Instant::now());
            if let Err(why) = self.system.get_address() {
                println!("  Wi-Fi: no address can be asked for: {why}");
            }
            return;
        }
        // Asking takes the old one away, but not at once.
        let just_asked = |at: Instant| at.elapsed() < self.config.address / 2;
        if !has_address || joined.ready || joined.asked.is_some_and(just_asked) {
            return;
        }
        // A network without a way out is joined too, once it was asked.
        if joined.asked.is_none() && !self.system.has_route() {
            return;
        }
        joined.ready = true;
        let network = joined.network;
        if self.attempt.as_ref().is_some_and(|a| a.network == network) {
            self.attempt = None;
            // Trying one set the others aside: they are to be joined again
            // by themselves when they are in reach.
            let _ = self.order("ENABLE_NETWORK all");
            if self.order("SAVE_CONFIG").is_err() {
                println!("  Wi-Fi: the network was not written down");
            }
        }
        let call = self.config.joined.clone();
        let _ = std::thread::Builder::new()
            .name("joined".into())
            .stack_size(256 * 1024)
            .spawn(move || call());
    }

    fn refused(&mut self, network: u32, password: bool) {
        let ssid = self.remembered.iter().find(|(n, _)| *n == network);
        let Some(id) = ssid.map(|(_, ssid)| hex(ssid)) else {
            return;
        };
        let how = if password {
            Link::WrongPassword
        } else {
            Link::Failed
        };
        println!(
            "  Wi-Fi: a network was not joined{}",
            if password { ": wrong password" } else { "" }
        );
        self.refused.insert(id.clone(), how);
        if self.attempt.as_ref().is_some_and(|a| a.id == id) {
            self.left();
            self.give_up();
        }
    }

    fn publish(&mut self) {
        let mut state = State::default();
        if self.radio.is_some() {
            state.power = Power::On;
            state.scanning = self.searching.is_some();
            state.networks = self.networks();
        } else if self.turning_on.is_some() {
            state.power = Power::TurningOn;
        }
        if let Ok(mut shared) = self.shared.lock() {
            let settled = if self.turning_on.is_none() {
                self.powers
            } else {
                shared.settled
            };
            if shared.state != state || shared.settled != settled {
                shared.state = state;
                shared.settled = settled;
                shared.change += 1;
            }
        }
    }

    fn networks(&mut self) -> Vec<Network> {
        for network in &self.heard {
            let id = hex(&network.ssid);
            if !self.order.contains(&id) {
                self.order.push(id);
            }
        }
        let mut networks = Vec::new();
        for id in &self.order {
            let Some(heard) = self.heard.iter().find(|h| hex(&h.ssid) == *id) else {
                continue;
            };
            let number = self.remembered.iter().find(|(_, ssid)| hex(ssid) == *id);
            let number = number.map(|(number, _)| *number);
            let here = self.joined.as_ref().filter(|j| Some(j.network) == number);
            let trying = self.attempt.as_ref().is_some_and(|a| a.id == *id);
            let link = match (here, self.refused.get(id)) {
                (Some(here), _) if here.ready => Link::Connected,
                (Some(_), _) => Link::Connecting,
                _ if trying => Link::Connecting,
                (None, Some(&how)) => how,
                (None, None) if number.is_some() => Link::Saved,
                (None, None) => Link::New,
            };
            networks.push(Network {
                id: id.clone(),
                name: String::from_utf8_lossy(&heard.ssid).into_owned(),
                lock: heard.lock,
                bars: match heard.dbm {
                    -55.. => 3,
                    -67..-55 => 2,
                    -78..-67 => 1,
                    _ => 0,
                },
                link,
            });
        }
        // One that is remembered and open to all keeps its place; what
        // cannot be joined goes to the end.
        networks.sort_by_key(|n| n.lock == Lock::Unsupported);
        networks
    }
}
