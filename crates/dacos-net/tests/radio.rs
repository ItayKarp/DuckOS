//! The Wi-Fi thread against a stand-in for `wpa_supplicant`.
//!
//! The stand-in speaks over a real socket, and remembers networks in memory
//! and in a "file" as the real one does. What it cannot show is that the
//! real one agrees; that is a run on the player.

use std::collections::BTreeMap;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_net::{Config, SupplicantWifi, System};
use dacos_ui_model::wifi::{Link, Lock, Power, State, Wifi};

const RIGHT: &str = "a \"quoted\" pass";

#[derive(Debug, Clone, Default, PartialEq)]
struct Remembered {
    ssid: String,
    psk: Option<String>,
}

#[derive(Default)]
struct Air {
    /// What was asked, in order, without the questions that are repeated.
    log: Vec<String>,
    networks: BTreeMap<u32, Remembered>,
    written: BTreeMap<u32, Remembered>,
    on: Option<u32>,
    address: bool,
    route: bool,
    listener: Option<PathBuf>,
}

impl Air {
    fn answer(&mut self, asked: &str, told: &mut Vec<String>) -> String {
        let ok = "OK\n".to_string();
        let words: Vec<&str> = asked.splitn(4, ' ').collect();
        if !matches!(words[0], "STATUS" | "LIST_NETWORKS" | "SCAN_RESULTS") {
            self.log.push(asked.to_string());
        }
        match words[..] {
            ["PING"] => "PONG\n".into(),
            ["ATTACH"] => ok,
            ["SCAN"] => {
                told.push("<3>CTRL-EVENT-SCAN-RESULTS ".into());
                ok
            }
            ["SCAN_RESULTS"] => "bssid / frequency / signal level / flags / ssid\n\
                02:00:00:00:00:02\t2437\t-48\t[WPA2-PSK-CCMP][ESS]\tOlive Tree\n\
                02:00:00:00:00:03\t2437\t-60\t[ESS]\tCorner Cafe\n\
                02:00:00:00:00:04\t2437\t-50\t[WPA2-EAP-CCMP][ESS]\tUniversity\n"
                .into(),
            ["STATUS"] => match self.on {
                Some(id) => format!(
                    "id={id}\nwpa_state=COMPLETED\n{}",
                    if self.address {
                        "ip_address=192.0.2.9\n"
                    } else {
                        ""
                    }
                ),
                None => "wpa_state=DISCONNECTED\n".into(),
            },
            ["LIST_NETWORKS"] => {
                let mut out = "network id / ssid / bssid / flags\n".to_string();
                for (id, n) in &self.networks {
                    out += &format!("{id}\t{}\tany\t\n", n.ssid);
                }
                out
            }
            ["ADD_NETWORK"] => {
                let id = self.networks.keys().max().map_or(0, |id| id + 1);
                self.networks.insert(id, Remembered::default());
                format!("{id}\n")
            }
            ["SET_NETWORK", id, what, value] => {
                let network = self.networks.get_mut(&id.parse().unwrap()).unwrap();
                match what {
                    "ssid" => {
                        let bytes = (0..value.len())
                            .step_by(2)
                            .map(|i| u8::from_str_radix(&value[i..i + 2], 16).unwrap());
                        network.ssid = String::from_utf8(bytes.collect()).unwrap();
                    }
                    "psk" => {
                        // As the real one: up to the last quote.
                        let inside = &value[1..value.rfind('"').unwrap()];
                        network.psk = Some(inside.to_string());
                    }
                    _ => {}
                }
                ok
            }
            ["SELECT_NETWORK", id] => {
                let id: u32 = id.parse().unwrap();
                let network = &self.networks[&id];
                if network.psk.as_deref().is_none_or(|p| p == RIGHT) {
                    self.on = Some(id);
                } else {
                    self.on = None;
                    told.push(format!(
                        "<3>CTRL-EVENT-SSID-TEMP-DISABLED id={id} ssid=\"{}\" auth_failures=1 duration=10 reason=WRONG_KEY",
                        network.ssid
                    ));
                }
                ok
            }
            ["DISCONNECT"] => {
                self.on = None;
                ok
            }
            ["REMOVE_NETWORK", id] => {
                let id = id.parse().unwrap();
                self.networks.remove(&id);
                if self.on == Some(id) {
                    self.on = None;
                }
                ok
            }
            ["RECONFIGURE"] => {
                self.networks = self.written.clone();
                ok
            }
            ["SAVE_CONFIG"] => {
                self.written = self.networks.clone();
                ok
            }
            ["ENABLE_NETWORK", "all"] => ok,
            _ => "FAIL\n".into(),
        }
    }
}

/// The player around it: switching on starts the stand-in.
struct Around {
    socket: PathBuf,
    air: Arc<Mutex<Air>>,
    running: Arc<AtomicBool>,
    trouble: Arc<Mutex<Trouble>>,
}

/// What goes wrong around it.
#[derive(Default)]
struct Trouble {
    /// How many times it will still not start.
    failing: u32,
    /// How long switching on takes, and how long the stand-in goes on
    /// answering after it was told to go.
    slow: Duration,
    lingers: Duration,
    /// And it does not answer while it goes, though its socket is there.
    silently: bool,
}

impl Around {
    fn serve(&mut self) {
        let socket = UnixDatagram::bind(&self.socket).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(5)))
            .unwrap();
        let running = Arc::new(AtomicBool::new(true));
        self.running = running.clone();
        let (air, trouble) = (self.air.clone(), self.trouble.clone());
        let path = self.socket.clone();
        std::thread::spawn(move || {
            let mut asked = [0; 4096];
            let mut told_to_go = None;
            loop {
                if !running.load(Ordering::Relaxed) {
                    let since = *told_to_go.get_or_insert_with(Instant::now);
                    if since.elapsed() >= trouble.lock().unwrap().lingers {
                        break;
                    }
                }
                let Ok((length, from)) = socket.recv_from(&mut asked) else {
                    continue;
                };
                let from = from.as_pathname().unwrap().to_path_buf();
                if told_to_go.is_some() && trouble.lock().unwrap().silently {
                    continue;
                }
                let asked = std::str::from_utf8(&asked[..length]).unwrap();
                let mut told = Vec::new();
                let mut air = air.lock().unwrap();
                let answer = air.answer(asked, &mut told);
                if asked == "ATTACH" {
                    air.listener = Some(from.clone());
                }
                let _ = socket.send_to(answer.as_bytes(), from);
                for event in told {
                    if let Some(listener) = &air.listener {
                        let _ = socket.send_to(event.as_bytes(), listener);
                    }
                }
            }
            let _ = std::fs::remove_file(path);
        });
    }
}

impl System for Around {
    fn turn_on(&mut self) -> std::io::Result<()> {
        self.air.lock().unwrap().log.push("on".into());
        let slow = self.trouble.lock().unwrap().slow;
        std::thread::sleep(slow);
        let mut trouble = self.trouble.lock().unwrap();
        if trouble.failing > 0 {
            trouble.failing -= 1;
            return Err(std::io::Error::other("it did not start"));
        }
        drop(trouble);
        // As the real one, which does not start beside another.
        if self.socket.exists() {
            return Err(std::io::Error::other("one is there already"));
        }
        self.serve();
        Ok(())
    }
    fn turn_off(&mut self) -> std::io::Result<()> {
        self.running.store(false, Ordering::Relaxed);
        let mut air = self.air.lock().unwrap();
        air.log.push("off".into());
        // As `ifconfig down` does: the address stays.
        (air.on, air.route) = (None, false);
        Ok(())
    }
    fn get_address(&mut self) -> std::io::Result<()> {
        let mut air = self.air.lock().unwrap();
        air.log.push("address".into());
        (air.address, air.route) = (true, true);
        Ok(())
    }
    fn stop_address(&mut self) {
        // Killed, `udhcpc` leaves everything as it is.
    }
    fn has_route(&self) -> bool {
        self.air.lock().unwrap().route
    }
}

fn until(wifi: &mut SupplicantWifi, what: &str, done: impl Fn(&State) -> bool) -> State {
    let start = Instant::now();
    loop {
        wifi.tick(16);
        if done(wifi.state()) {
            return wifi.state().clone();
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "never came: {what}; it is {:?}",
            wifi.state()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn set_up(name: &str) -> (Config, Around, Arc<AtomicU32>) {
    let folder = std::env::temp_dir();
    let socket = folder.join(format!("dacos-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let joined = Arc::new(AtomicU32::new(0));
    let count = joined.clone();
    let config = Config {
        control: socket.clone(),
        folder,
        poll: Duration::from_millis(5),
        attempt: Duration::from_secs(5),
        address: Duration::from_millis(40),
        joined: Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        }),
    };
    let around = Around {
        socket,
        air: Arc::default(),
        running: Arc::default(),
        trouble: Arc::default(),
    };
    (config, around, joined)
}

fn link(state: &State, name: &str) -> Option<Link> {
    state
        .networks
        .iter()
        .find(|n| n.name == name)
        .map(|n| n.link)
}

#[test]
fn a_network_is_joined_remembered_left_and_forgotten() {
    let (config, around, joined) = set_up("wifi");
    let (air, socket) = (around.air.clone(), around.socket.clone());
    let mut wifi = SupplicantWifi::start(config, Box::new(around)).unwrap();
    assert_eq!(wifi.state().power, Power::Off);

    wifi.set_power(true);
    let found = until(&mut wifi, "the networks", |s| s.networks.len() == 3);
    assert_eq!(found.power, Power::On);
    let names: Vec<_> = found
        .networks
        .iter()
        .map(|n| (n.name.as_str(), n.lock, n.bars, n.link))
        .collect();
    assert_eq!(
        names,
        [
            ("Olive Tree", Lock::Password, 3, Link::New),
            ("Corner Cafe", Lock::Open, 2, Link::New),
            ("University", Lock::Unsupported, 3, Link::New),
        ]
    );
    let id = found.networks[0].id.clone();

    // A wrong password: said, and the network is not kept.
    wifi.join(&id, Some("wrong password"));
    until(&mut wifi, "the refusal", |s| {
        link(s, "Olive Tree") == Some(Link::WrongPassword)
    });
    assert!(air.lock().unwrap().networks.is_empty());
    assert_eq!(joined.load(Ordering::Relaxed), 0);

    // The right one, with quotes in it: joined once there is an address,
    // written down, and whoever waits for the network is called.
    wifi.join(&id, Some(RIGHT));
    until(&mut wifi, "the connection", |s| {
        s.connected().is_some_and(|n| n.name == "Olive Tree")
    });
    let kept = air.lock().unwrap().written.clone();
    assert_eq!(kept[&0].psk.as_deref(), Some(RIGHT));
    let start = Instant::now();
    while joined.load(Ordering::Relaxed) == 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now();
    }

    // Left, it is remembered, and joined again without a password.
    wifi.leave();
    until(&mut wifi, "the leaving", |s| {
        link(s, "Olive Tree") == Some(Link::Saved)
    });
    wifi.join(&id, None);
    until(&mut wifi, "the way back", |s| s.connected().is_some());
    // Another instead of it: both are remembered.
    let cafe = found.networks[1].id.clone();
    wifi.join(&cafe, None);
    until(&mut wifi, "the cafe", |s| {
        link(s, "Corner Cafe") == Some(Link::Connected)
            && link(s, "Olive Tree") == Some(Link::Saved)
    });
    assert_eq!(air.lock().unwrap().written.len(), 2);

    wifi.forget(&cafe);
    until(&mut wifi, "the forgetting", |s| {
        link(s, "Corner Cafe") == Some(Link::New)
    });
    assert_eq!(air.lock().unwrap().written.len(), 1);

    // It was off when DACOS came, and is when DACOS goes.
    drop(wifi);
    let air = air.lock().unwrap();
    assert_eq!(air.log.last().map(String::as_str), Some("off"));
    let with_password = air.log.iter().filter(|l| l.contains(RIGHT)).count();
    assert_eq!(with_password, 1, "the password is said once");
    drop(air);
    leave_nothing(&socket);
}

#[test]
fn wifi_that_is_on_is_found_on_and_left_on() {
    let (config, mut around, joined) = set_up("wifi-on");
    let air = around.air.clone();
    {
        // The stock player has joined the network before.
        let mut air = air.lock().unwrap();
        let network = Remembered {
            ssid: "Olive Tree".into(),
            psk: Some(RIGHT.into()),
        };
        air.networks.insert(4, network);
        air.written = air.networks.clone();
        (air.on, air.address, air.route) = (Some(4), true, true);
    }
    around.serve();
    let running = around.running.clone();
    let mut wifi = SupplicantWifi::start(config, Box::new(around)).unwrap();
    assert_eq!(wifi.state().power, Power::On);
    until(&mut wifi, "the connection", |s| s.connected().is_some());
    let start = Instant::now();
    while joined.load(Ordering::Relaxed) == 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now();
    }
    let log = air.lock().unwrap().log.clone();
    for never in ["on", "off", "address"] {
        assert!(!log.iter().any(|l| l == never), "{log:?}");
    }

    // Off and on again: the address is still there and leads nowhere, so a
    // new one is asked for before the network counts as joined.
    wifi.set_power(false);
    until(&mut wifi, "the radio going off", |s| {
        assert_eq!(s.power, Power::Off);
        switched(&air) == ["off"]
    });
    wifi.set_power(true);
    until(&mut wifi, "the radio coming on", |s| s.power == Power::On);
    air.lock().unwrap().on = Some(4);
    until(&mut wifi, "the connection, again", |s| {
        s.connected().is_some()
    });
    let start = Instant::now();
    while joined.load(Ordering::Relaxed) < 2 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now();
    }
    assert!(air.lock().unwrap().route, "it was called joined too early");
    drop(wifi);
    running.store(false, Ordering::Relaxed);
}

fn leave_nothing(socket: &Path) {
    let ours = format!("dacos-wpa-{}-", std::process::id());
    let left = || {
        std::fs::read_dir(socket.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|f| f.file_name().to_string_lossy().starts_with(&ours))
            .count()
    };
    // The other tests may be running, with sockets of their own.
    let start = Instant::now();
    while left() > 0 {
        let waited = start.elapsed();
        assert!(waited < Duration::from_secs(20), "{} left behind", left());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What the radio was told, in order.
fn switched(air: &Mutex<Air>) -> Vec<String> {
    let log = &air.lock().unwrap().log;
    let is_power = |l: &&String| matches!(l.as_str(), "on" | "off");
    log.iter().filter(is_power).cloned().collect()
}

#[test]
fn the_switch_answers_at_once_and_only_the_last_of_many_taps_counts() {
    let (config, around, _) = set_up("wifi-taps");
    let (air, trouble) = (around.air.clone(), around.trouble.clone());
    trouble.lock().unwrap().slow = Duration::from_millis(80);
    trouble.lock().unwrap().lingers = Duration::from_millis(80);
    let mut wifi = SupplicantWifi::start(config, Box::new(around)).unwrap();
    wifi.set_power(true);
    assert_eq!(wifi.state().power, Power::TurningOn);
    until(&mut wifi, "the start", |_| !switched(&air).is_empty());
    for on in [false, true, false, true, false] {
        wifi.set_power(on);
        assert_eq!(wifi.state().power.is_on(), on);
        wifi.tick(16);
        assert_eq!(wifi.state().power.is_on(), on);
    }
    // It never shows anything but what was asked for last, though the one
    // that was told to go answers for a while.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(400) {
        wifi.tick(16);
        assert_eq!(wifi.state().power, Power::Off);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(switched(&air), ["on", "off"]);

    // Off and on again, faster than the old one goes.
    wifi.set_power(true);
    until(&mut wifi, "on", |s| s.networks.len() == 3);
    // It is not waited for longer than it takes: the real one once made the
    // radio come on three seconds late.
    trouble.lock().unwrap().silently = true;
    wifi.set_power(false);
    until(&mut wifi, "off under way", |_| switched(&air).len() == 4);
    let start = Instant::now();
    wifi.set_power(true);
    until(&mut wifi, "on again", |s| {
        assert!(s.power.is_on());
        s.networks.len() == 3
    });
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(switched(&air), ["on", "off", "on", "off", "on"]);
}

#[test]
fn a_radio_that_does_not_start_is_tried_again_and_the_switch_goes_back_if_it_must() {
    let (config, around, _) = set_up("wifi-trouble");
    let trouble = around.trouble.clone();
    trouble.lock().unwrap().failing = 2;
    let mut wifi = SupplicantWifi::start(config, Box::new(around)).unwrap();
    wifi.set_power(true);
    until(&mut wifi, "on, the third time", |s| {
        assert!(s.power.is_on());
        s.power == Power::On
    });
    wifi.set_power(false);

    // For good: the switch goes back, and works again later.
    trouble.lock().unwrap().failing = u32::MAX;
    std::thread::sleep(Duration::from_millis(100));
    wifi.set_power(true);
    assert!(wifi.state().power.is_on());
    until(&mut wifi, "the switch going back", |s| {
        s.power == Power::Off
    });
    trouble.lock().unwrap().failing = 0;
    wifi.set_power(true);
    until(&mut wifi, "on at last", |s| s.power == Power::On);
}
