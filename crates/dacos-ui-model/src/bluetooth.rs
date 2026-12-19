//! Bluetooth as the interface sees it: a radio that is off or on, and the
//! headphones and speakers it knows or has found.
//!
//! The interface asks for things through [`Bluetooth`] and shows whatever
//! [`Bluetooth::state`] says. Nothing here talks to a radio. On the player
//! that is `dacos-bt`, over the system's Bluetooth daemon; [`FakeBluetooth`]
//! stands in for it in the simulator and the tests, and [`NoBluetooth`]
//! where there is no daemon to talk to.

/// The radio itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Power {
    /// No backend: the switch cannot be used.
    Unavailable,
    #[default]
    Off,
    /// Asked to turn on; the daemons are starting. It is shown as on: the
    /// switch answers the finger, and goes back if the radio does not come.
    TurningOn,
    On,
}

impl Power {
    /// On, or about to be: how the switch shows it.
    pub fn is_on(self) -> bool {
        matches!(self, Power::TurningOn | Power::On)
    }
}

/// Where a device stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Found nearby, never connected to.
    New,
    /// Connected to before and remembered, not connected now.
    Paired,
    Connecting,
    /// Connected. Sound is meant to go to it; sending it there is the
    /// audio engine's business and is not built yet.
    Connected,
    /// The last attempt to connect did not work.
    Failed,
}

/// What sort of thing a device says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// It has not said, or what it said means nothing here.
    #[default]
    Unknown,
    Headphones,
    Speaker,
    Car,
    Phone,
    Computer,
    Television,
}

impl Kind {
    /// As it is shown.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Unknown => "Unknown",
            Kind::Headphones => "Headphones",
            Kind::Speaker => "Speaker",
            Kind::Car => "Car",
            Kind::Phone => "Phone",
            Kind::Computer => "Computer",
            Kind::Television => "Television",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// What the backend knows the device by: its address. Shown only on
    /// the device's own page.
    pub id: String,
    /// The name the device gives itself.
    pub name: String,
    pub link: Link,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    pub power: Power,
    /// Looking for devices nearby.
    pub scanning: bool,
    /// Remembered devices first, then found ones, in the order they are to
    /// be listed. Empty unless the radio is on.
    pub devices: Vec<Device>,
    /// Every remembered device, whether it is nearby or not and whether
    /// the radio is on or not, in the order they were first known. With
    /// the radio off each stands as [`Link::Paired`].
    pub known: Vec<Device>,
}

impl State {
    /// The device sound is going to, if any.
    pub fn connected(&self) -> Option<&Device> {
        self.devices.iter().find(|d| d.link == Link::Connected)
    }
}

/// What the interface needs from the Bluetooth backend. Every request
/// returns at once; what came of it shows in [`state`](Self::state) later.
pub trait Bluetooth {
    fn state(&self) -> &State;
    /// Turns the radio on (and starts looking for devices) or off. The
    /// state says [`Power::TurningOn`] or [`Power::Off`] from then on, and
    /// goes back if it did not work.
    fn set_power(&mut self, on: bool);
    /// Connects to a device, pairing with it first if it is new. Whatever
    /// was connected before is let go: sound goes to one place.
    fn connect(&mut self, id: &str);
    fn disconnect(&mut self, id: &str);
    /// Looks for devices nearby again, for a while. Nothing if the radio
    /// is off.
    fn search(&mut self);
    /// Forgets a remembered device: it is let go if it is connected, and
    /// would have to be paired with again.
    fn forget(&mut self, id: &str);
    /// Lets time pass. A real backend ignores this; the fake one advances.
    fn tick(&mut self, elapsed_ms: u32);
}

/// Where there is no backend. The switch shows as unavailable.
#[derive(Debug)]
pub struct NoBluetooth {
    state: State,
}

impl Default for NoBluetooth {
    fn default() -> Self {
        NoBluetooth {
            state: State {
                power: Power::Unavailable,
                ..State::default()
            },
        }
    }
}

impl Bluetooth for NoBluetooth {
    fn state(&self) -> &State {
        &self.state
    }
    fn set_power(&mut self, _on: bool) {}
    fn connect(&mut self, _id: &str) {}
    fn disconnect(&mut self, _id: &str) {}
    fn search(&mut self) {}
    fn forget(&mut self, _id: &str) {}
    fn tick(&mut self, _elapsed_ms: u32) {}
}

/// How long the fake radio takes to come on.
pub const FAKE_POWER_ON_MS: u32 = 1_200;
/// How long the fake radio takes to connect, or to give up.
pub const FAKE_CONNECT_MS: u32 = 1_800;
/// How long the fake radio looks for devices after it comes on.
pub const FAKE_SCAN_MS: u32 = 8_000;

/// A device the fake radio will come across.
#[derive(Debug, Clone)]
struct Nearby {
    id: &'static str,
    name: &'static str,
    kind: Kind,
    /// Remembered from before: listed as soon as the radio is on.
    paired: bool,
    /// Found this long into a search.
    found_after_ms: u32,
    /// Connecting to it never works (it is switched off, say).
    fails: bool,
}

/// A radio that is not there: it comes on after a moment, finds a few
/// invented devices one by one, and connects after a moment more. Time only
/// moves in [`tick`](Bluetooth::tick), so tests and golden images are exact.
#[derive(Debug)]
pub struct FakeBluetooth {
    state: State,
    nearby: Vec<Nearby>,
    /// Since the radio was asked to turn on.
    on_for_ms: u32,
    /// How long the search under way has gone on.
    searched_ms: u32,
    /// The device being connected to, and for how long.
    connecting: Option<(String, u32)>,
}

impl Default for FakeBluetooth {
    fn default() -> Self {
        FakeBluetooth::new()
    }
}

impl FakeBluetooth {
    pub fn new() -> FakeBluetooth {
        let nearby = vec![
            Nearby {
                id: "00:00:00:00:00:01",
                name: "Kitchen Speaker",
                kind: Kind::Speaker,
                paired: true,
                found_after_ms: 0,
                fails: false,
            },
            Nearby {
                id: "00:00:00:00:00:02",
                name: "Old Earbuds",
                kind: Kind::Headphones,
                paired: true,
                found_after_ms: 0,
                fails: true,
            },
            Nearby {
                id: "00:00:00:00:00:03",
                name: "Studio Headphones",
                kind: Kind::Headphones,
                paired: false,
                found_after_ms: 1_500,
                fails: false,
            },
            Nearby {
                id: "00:00:00:00:00:04",
                name: "אוזניות של נועה",
                kind: Kind::Headphones,
                paired: false,
                found_after_ms: 3_000,
                fails: false,
            },
            Nearby {
                id: "00:00:00:00:00:05",
                name: "Car Stereo",
                kind: Kind::Car,
                paired: false,
                found_after_ms: 5_000,
                fails: false,
            },
        ];
        let mut bt = FakeBluetooth {
            state: State::default(),
            nearby,
            on_for_ms: 0,
            searched_ms: 0,
            connecting: None,
        };
        bt.list_known();
        bt
    }

    fn device_mut(&mut self, id: &str) -> Option<&mut Device> {
        self.state.devices.iter_mut().find(|d| d.id == id)
    }

    /// Lists every device that should be known by now and is not yet.
    fn list_found(&mut self) {
        for n in &self.nearby {
            let due = n.paired || (self.state.scanning && self.searched_ms >= n.found_after_ms);
            if due && !self.state.devices.iter().any(|d| d.id == n.id) {
                self.state.devices.push(Device {
                    id: n.id.to_string(),
                    name: n.name.to_string(),
                    link: if n.paired { Link::Paired } else { Link::New },
                    kind: n.kind,
                });
            }
        }
    }

    /// Writes out the remembered devices, each as it stands now.
    fn list_known(&mut self) {
        let known = self
            .nearby
            .iter()
            .filter(|n| n.paired)
            .map(|n| Device {
                id: n.id.to_string(),
                name: n.name.to_string(),
                link: self
                    .state
                    .devices
                    .iter()
                    .find(|d| d.id == n.id)
                    .map_or(Link::Paired, |d| d.link),
                kind: n.kind,
            })
            .collect();
        self.state.known = known;
    }
}

impl Bluetooth for FakeBluetooth {
    fn state(&self) -> &State {
        &self.state
    }

    fn set_power(&mut self, on: bool) {
        match (on, self.state.power) {
            (true, Power::Off) => {
                self.state.power = Power::TurningOn;
                self.on_for_ms = 0;
                self.searched_ms = 0;
            }
            (false, Power::On | Power::TurningOn) => {
                self.state = State::default();
                self.connecting = None;
            }
            _ => {}
        }
        self.list_known();
    }

    fn connect(&mut self, id: &str) {
        if self.state.power != Power::On {
            return;
        }
        // One thing at a time: an attempt in progress is dropped, and what
        // was connected is let go.
        for d in &mut self.state.devices {
            if matches!(d.link, Link::Connecting | Link::Connected | Link::Failed) {
                d.link = Link::Paired;
            }
        }
        let Some(device) = self.device_mut(id) else {
            self.connecting = None;
            self.list_known();
            return;
        };
        device.link = Link::Connecting;
        self.connecting = Some((id.to_string(), 0));
        self.list_known();
    }

    fn disconnect(&mut self, id: &str) {
        if let Some(device) = self.device_mut(id)
            && matches!(device.link, Link::Connected | Link::Connecting)
        {
            device.link = Link::Paired;
        }
        if self.connecting.as_ref().is_some_and(|(c, _)| c == id) {
            self.connecting = None;
        }
        self.list_known();
    }

    fn search(&mut self) {
        if self.state.power == Power::On {
            self.state.scanning = true;
            self.searched_ms = 0;
        }
    }

    fn forget(&mut self, id: &str) {
        if self.connecting.as_ref().is_some_and(|(c, _)| c == id) {
            self.connecting = None;
        }
        for n in &mut self.nearby {
            if n.id == id {
                n.paired = false;
            }
        }
        // It is gone from the list too, until a search comes across it.
        self.state.devices.retain(|d| d.id != id);
        if self.state.power == Power::On {
            self.list_found();
        }
        self.list_known();
    }

    fn tick(&mut self, elapsed_ms: u32) {
        if self.state.power == Power::Off || self.state.power == Power::Unavailable {
            return;
        }
        self.on_for_ms = self.on_for_ms.saturating_add(elapsed_ms);
        if self.state.power == Power::TurningOn && self.on_for_ms >= FAKE_POWER_ON_MS {
            self.state.power = Power::On;
            self.state.scanning = true;
            self.searched_ms = self.on_for_ms - FAKE_POWER_ON_MS;
        } else if self.state.scanning {
            self.searched_ms = self.searched_ms.saturating_add(elapsed_ms);
        }
        if self.state.power != Power::On {
            return;
        }
        self.list_found();
        if self.searched_ms >= FAKE_SCAN_MS {
            self.state.scanning = false;
        }
        if let Some((id, for_ms)) = &mut self.connecting {
            *for_ms += elapsed_ms;
            if *for_ms >= FAKE_CONNECT_MS {
                let id = id.clone();
                let fails = self.nearby.iter().any(|n| n.id == id && n.fails);
                if let Some(device) = self.device_mut(&id) {
                    device.link = if fails { Link::Failed } else { Link::Connected };
                }
                // A device that has been connected to is remembered.
                for n in &mut self.nearby {
                    n.paired |= n.id == id && !fails;
                }
                self.connecting = None;
            }
        }
        self.list_known();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(bt: &FakeBluetooth) -> Vec<(&str, Link)> {
        bt.state()
            .devices
            .iter()
            .map(|d| (d.name.as_str(), d.link))
            .collect()
    }

    #[test]
    fn the_radio_comes_on_and_finds_devices_one_by_one() {
        let mut bt = FakeBluetooth::new();
        assert_eq!(bt.state().power, Power::Off);
        bt.tick(10_000);
        assert_eq!(bt.state().power, Power::Off, "it does not turn itself on");
        assert!(bt.state().devices.is_empty());

        bt.set_power(true);
        assert_eq!(bt.state().power, Power::TurningOn);
        bt.tick(FAKE_POWER_ON_MS - 1);
        assert_eq!(bt.state().power, Power::TurningOn);
        assert!(bt.state().devices.is_empty());
        bt.tick(1);
        assert_eq!(bt.state().power, Power::On);
        assert!(bt.state().scanning);
        // Remembered devices are there at once.
        assert_eq!(
            names(&bt),
            [
                ("Kitchen Speaker", Link::Paired),
                ("Old Earbuds", Link::Paired)
            ]
        );
        bt.tick(1_500);
        assert_eq!(names(&bt).len(), 3);
        assert_eq!(names(&bt)[2], ("Studio Headphones", Link::New));
        bt.tick(FAKE_SCAN_MS);
        assert_eq!(names(&bt).len(), 5);
        assert!(!bt.state().scanning, "it stops looking after a while");
    }

    #[test]
    fn connecting_takes_a_moment_and_sound_goes_to_one_place() {
        let mut bt = FakeBluetooth::new();
        bt.connect("00:00:00:00:00:01");
        assert!(bt.state().devices.is_empty(), "nothing while it is off");
        bt.set_power(true);
        bt.tick(FAKE_POWER_ON_MS + 2_000);

        bt.connect("00:00:00:00:00:03");
        assert_eq!(names(&bt)[2].1, Link::Connecting);
        assert!(bt.state().connected().is_none());
        bt.tick(FAKE_CONNECT_MS);
        assert_eq!(bt.state().connected().unwrap().name, "Studio Headphones");

        // Another device takes its place.
        bt.connect("00:00:00:00:00:01");
        assert_eq!(names(&bt)[2].1, Link::Paired, "let go, and remembered");
        assert!(bt.state().connected().is_none());
        bt.tick(FAKE_CONNECT_MS);
        assert_eq!(bt.state().connected().unwrap().name, "Kitchen Speaker");

        bt.disconnect("00:00:00:00:00:01");
        assert!(bt.state().connected().is_none());
        assert_eq!(names(&bt)[0].1, Link::Paired);
    }

    #[test]
    fn a_device_that_does_not_answer_is_said_to_have_failed() {
        let mut bt = FakeBluetooth::new();
        bt.set_power(true);
        bt.tick(FAKE_POWER_ON_MS);
        bt.connect("00:00:00:00:00:02");
        bt.tick(FAKE_CONNECT_MS);
        assert_eq!(names(&bt)[1], ("Old Earbuds", Link::Failed));
        assert!(bt.state().connected().is_none());
        // Trying something else clears the mark.
        bt.connect("00:00:00:00:00:01");
        assert_eq!(names(&bt)[1].1, Link::Paired);
    }

    #[test]
    fn turning_it_off_drops_everything_and_remembers_what_was_paired() {
        let mut bt = FakeBluetooth::new();
        bt.set_power(true);
        bt.tick(FAKE_POWER_ON_MS + 2_000);
        bt.connect("00:00:00:00:00:03");
        bt.tick(FAKE_CONNECT_MS);
        bt.set_power(false);
        assert_eq!(bt.state().power, Power::Off);
        assert!(bt.state().devices.is_empty());
        assert!(!bt.state().scanning);
        assert_eq!(bt.state().known.len(), 3, "known with the radio off too");

        bt.set_power(true);
        bt.tick(FAKE_POWER_ON_MS);
        assert_eq!(
            names(&bt),
            [
                ("Kitchen Speaker", Link::Paired),
                ("Old Earbuds", Link::Paired),
                ("Studio Headphones", Link::Paired),
            ],
            "the headphones are remembered now"
        );
    }

    #[test]
    fn remembered_devices_are_known_with_the_radio_off_and_can_be_forgotten() {
        let mut bt = FakeBluetooth::new();
        let known = |bt: &FakeBluetooth| -> Vec<(String, Link)> {
            bt.state()
                .known
                .iter()
                .map(|d| (d.name.clone(), d.link))
                .collect()
        };
        assert_eq!(bt.state().power, Power::Off);
        assert_eq!(
            known(&bt),
            [
                ("Kitchen Speaker".to_string(), Link::Paired),
                ("Old Earbuds".to_string(), Link::Paired)
            ]
        );
        assert_eq!(bt.state().known[0].kind, Kind::Speaker);

        // Forgotten with the radio off: it is not known any more.
        bt.forget("00:00:00:00:00:02");
        assert_eq!(known(&bt), [("Kitchen Speaker".to_string(), Link::Paired)]);

        // With the radio on, what is known says how it stands.
        bt.set_power(true);
        bt.tick(FAKE_POWER_ON_MS);
        bt.connect("00:00:00:00:00:01");
        assert_eq!(known(&bt)[0].1, Link::Connecting);
        bt.tick(FAKE_CONNECT_MS);
        assert_eq!(known(&bt)[0].1, Link::Connected);

        // Forgetting the connected one lets it go. The search is still on
        // and comes across it again, as a device never connected to.
        bt.forget("00:00:00:00:00:01");
        assert!(known(&bt).is_empty());
        assert!(bt.state().connected().is_none());
        let speaker = bt
            .state()
            .devices
            .iter()
            .find(|d| d.name == "Kitchen Speaker");
        assert_eq!(speaker.map(|d| d.link), Some(Link::New));

        // A new device becomes known once it has been connected to.
        bt.tick(FAKE_SCAN_MS);
        bt.connect("00:00:00:00:00:05");
        bt.tick(FAKE_CONNECT_MS);
        assert_eq!(known(&bt), [("Car Stereo".to_string(), Link::Connected)]);
        assert_eq!(bt.state().known[0].kind, Kind::Car);
    }

    #[test]
    fn a_search_can_be_started_again() {
        let mut bt = FakeBluetooth::new();
        bt.search();
        assert!(!bt.state().scanning, "nothing while it is off");
        bt.set_power(true);
        bt.tick(FAKE_POWER_ON_MS + FAKE_SCAN_MS);
        assert!(!bt.state().scanning);
        assert_eq!(bt.state().devices.len(), 5);
        // Forgotten after the search ended, the earbuds are not listed.
        bt.forget("00:00:00:00:00:02");
        assert_eq!(bt.state().devices.len(), 4);
        bt.search();
        assert!(bt.state().scanning);
        bt.tick(16);
        assert_eq!(bt.state().devices.len(), 5, "found again, as new");
        assert_eq!(bt.state().devices[4].link, Link::New);
        bt.tick(FAKE_SCAN_MS);
        assert!(!bt.state().scanning, "and it stops again");
    }

    #[test]
    fn with_no_backend_nothing_can_be_turned_on() {
        let mut bt = NoBluetooth::default();
        bt.set_power(true);
        bt.tick(5_000);
        assert_eq!(bt.state().power, Power::Unavailable);
        assert!(bt.state().devices.is_empty());
    }
}
