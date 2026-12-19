//! Wi-Fi as the interface sees it: a radio that is off or on, and the
//! networks it has found.
//!
//! As with [`bluetooth`](crate::bluetooth), the interface asks for things
//! through [`Wifi`] and shows whatever [`Wifi::state`] says. On the player
//! that is `dacos-net`; [`FakeWifi`] stands in for it in the simulator and
//! the tests.

pub use crate::bluetooth::Power;

/// Where a network stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Found, never joined.
    New,
    /// Joined before and remembered: joining it takes no password.
    Saved,
    Connecting,
    /// Joined, and the player has an address there.
    Connected,
    /// The last attempt did not work.
    Failed,
    /// It did not work because of the password.
    WrongPassword,
}

/// What a network wants of those who join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    Open,
    Password,
    /// Something the player cannot do: an account, WPA3 alone, or WEP.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    /// What the backend knows the network by.
    pub id: String,
    pub name: String,
    pub lock: Lock,
    /// How well it is heard, 0 to 3.
    pub bars: u8,
    pub link: Link,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    pub power: Power,
    pub scanning: bool,
    /// The networks in reach, in the order they are to be listed. Empty
    /// unless the radio is on.
    pub networks: Vec<Network>,
}

impl State {
    pub fn connected(&self) -> Option<&Network> {
        self.networks.iter().find(|n| n.link == Link::Connected)
    }

    pub fn network(&self, id: &str) -> Option<&Network> {
        self.networks.iter().find(|n| n.id == id)
    }
}

/// The shortest and the longest password a network can have.
pub const PASSWORD: std::ops::RangeInclusive<usize> = 8..=63;

/// What the interface needs from the Wi-Fi backend. Every request returns at
/// once; what came of it shows in [`state`](Self::state) later.
pub trait Wifi {
    fn state(&self) -> &State;
    /// Turns the radio on (and looks for networks) or off. The state says
    /// [`Power::TurningOn`] or [`Power::Off`] from then on, and goes back
    /// if it did not work.
    fn set_power(&mut self, on: bool);
    /// Joins a network. With no password it is an open one, or one that is
    /// remembered with its own. A network that was joined is remembered.
    fn join(&mut self, id: &str, password: Option<&str>);
    /// Leaves the network, or stops trying to join it. It stays remembered.
    fn leave(&mut self);
    fn forget(&mut self, id: &str);
    /// Looks for networks again.
    fn search(&mut self);
    /// Lets time pass. A real backend ignores this; the fake one advances.
    fn tick(&mut self, elapsed_ms: u32);
}

/// How long the fake radio takes to come on, to find a network after the
/// last one, and to join one.
pub const FAKE_POWER_ON_MS: u32 = 1_000;
pub const FAKE_FIND_MS: u32 = 400;
pub const FAKE_JOIN_MS: u32 = 1_800;

/// The networks the fake radio finds, in this order.
const NEARBY: [(&str, Lock, u8); 5] = [
    ("Olive Tree", Lock::Password, 3),
    ("Corner Cafe", Lock::Open, 2),
    ("הרשת של נועה", Lock::Password, 2),
    ("Upstairs", Lock::Password, 0),
    ("University", Lock::Unsupported, 1),
];

/// A radio that is not there. It takes any password but one that starts with
/// "wrong". Time only moves in [`tick`](Wifi::tick).
#[derive(Debug, Default)]
pub struct FakeWifi {
    state: State,
    on_for_ms: u32,
    searched_ms: u32,
    /// The network being joined, for how long, and whether that will work.
    joining: Option<(String, u32, bool)>,
    saved: Vec<String>,
}

impl FakeWifi {
    pub fn new() -> FakeWifi {
        FakeWifi::default()
    }

    /// How a network stands that nothing is being done with.
    fn at_rest(&self, id: &str) -> Link {
        if self.saved.iter().any(|s| s == id) {
            Link::Saved
        } else {
            Link::New
        }
    }

    fn rest(&mut self) {
        self.joining = None;
        for i in 0..self.state.networks.len() {
            self.state.networks[i].link = self.at_rest(&self.state.networks[i].id);
        }
    }

    fn mark(&mut self, id: &str, link: Link) {
        if let Some(n) = self.state.networks.iter_mut().find(|n| n.id == id) {
            n.link = link;
        }
    }
}

impl Wifi for FakeWifi {
    fn state(&self) -> &State {
        &self.state
    }

    fn set_power(&mut self, on: bool) {
        match (on, self.state.power) {
            (true, Power::Off) => {
                self.state.power = Power::TurningOn;
                self.on_for_ms = 0;
            }
            (false, Power::On | Power::TurningOn) => {
                self.state = State::default();
                self.joining = None;
            }
            _ => {}
        }
    }

    fn join(&mut self, id: &str, password: Option<&str>) {
        if self.state.network(id).is_none() {
            return;
        }
        self.rest();
        let works = password.is_none_or(|p| !p.starts_with("wrong"));
        self.joining = Some((id.to_string(), 0, works));
        self.mark(id, Link::Connecting);
    }

    fn leave(&mut self) {
        self.rest();
    }

    fn forget(&mut self, id: &str) {
        self.saved.retain(|s| s != id);
        self.rest();
    }

    fn search(&mut self) {
        if self.state.power == Power::On {
            self.state.scanning = true;
            self.searched_ms = 0;
        }
    }

    fn tick(&mut self, elapsed_ms: u32) {
        if self.state.power == Power::TurningOn {
            self.on_for_ms += elapsed_ms;
            if self.on_for_ms >= FAKE_POWER_ON_MS {
                self.state.power = Power::On;
                self.search();
            }
            return;
        }
        if self.state.scanning {
            self.searched_ms += elapsed_ms;
            let found = (self.searched_ms / FAKE_FIND_MS) as usize;
            for (name, lock, bars) in NEARBY.into_iter().take(found) {
                if self.state.network(name).is_none() {
                    self.state.networks.push(Network {
                        id: name.to_string(),
                        name: name.to_string(),
                        lock,
                        bars,
                        link: self.at_rest(name),
                    });
                }
            }
            self.state.scanning = found <= NEARBY.len();
        }
        if let Some((id, so_far, works)) = &mut self.joining {
            *so_far += elapsed_ms;
            if *so_far >= FAKE_JOIN_MS {
                let (id, works) = (id.clone(), *works);
                self.joining = None;
                if works {
                    self.saved.push(id.clone());
                    self.mark(&id, Link::Connected);
                } else {
                    self.mark(&id, Link::WrongPassword);
                }
            }
        }
    }
}
