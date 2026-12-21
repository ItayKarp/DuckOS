//! Newer versions of DACOS as the interface sees them: whether there is one,
//! how far it has been downloaded, and the one before this.
//!
//! As with [`wifi`](crate::wifi), the interface asks for things through
//! [`Updates`] and shows whatever [`Updates::state`] says. On the player that
//! is `dacos-net`; [`FakeUpdates`] stands in for it in the simulator and the
//! tests. docs/update-plan.md says how it all works.

/// How long after it last looked DACOS looks again by itself, and how long
/// after it got no answer.
pub const LOOK_EVERY_S: u32 = 24 * 60 * 60;
pub const LOOK_AGAIN_S: u32 = 60 * 60;
/// With less than this in the battery, and no cable, nothing is installed.
pub const ENOUGH_PERCENT: u8 = 30;

/// A version that is newer than this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub bytes: u64,
    /// What is new, a line each.
    pub notes: Vec<String>,
    /// The listener had it and went back from it: it is there to be had, and
    /// nothing is said about it.
    pub declined: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    NoAnswer,
    /// It is not signed by the owner, or not what was signed.
    NotGenuine,
    /// So many megabytes are missing on the card.
    NoRoom(u64),
    Card,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Stage {
    /// Nothing is being done.
    #[default]
    Rest,
    Looking,
    /// And how many of a hundred parts of it there are.
    Downloading(u8),
    /// What is offered is on the card, whole and checked.
    Ready,
    Failed(Trouble),
}

/// Something that happened to the version in use while DACOS was not there
/// to say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// This version is new.
    Installed,
    /// This other version did not work, and this is the one before it.
    WentBack(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    /// The version in use.
    pub version: String,
    pub offer: Option<Offer>,
    pub stage: Stage,
    /// It looks by itself.
    pub by_itself: bool,
    /// When it last looked and got an answer, in seconds since 1970.
    pub looked: Option<u32>,
    /// The version before, if it is still there.
    pub before: Option<String>,
    /// The newest version, if it did not work here and is therefore not
    /// offered.
    pub unfit: Option<String>,
    /// Not told to the listener yet: what is offered, and the news.
    pub untold: bool,
    pub news: Option<News>,
}

impl State {
    /// There is a version worth a mark on the way to it.
    pub fn waiting(&self) -> bool {
        self.offer.as_ref().is_some_and(|offer| !offer.declined)
    }
}

/// What the interface needs from whatever fetches versions. Every request
/// but the last two returns at once; what came of it shows in
/// [`state`](Self::state) later.
pub trait Updates {
    fn state(&self) -> &State;
    /// Looks for a newer version. If nobody `asked` for it, getting no answer
    /// is no trouble and is not shown.
    fn look(&mut self, asked: bool);
    /// Downloads what is offered, from where an earlier try got to.
    fn download(&mut self);
    fn stop(&mut self);
    fn look_by_itself(&mut self, on: bool);
    /// The listener has been told the news, or else of the offer.
    fn told(&mut self);
    /// Has the downloaded version, or the one before, start next. Returns
    /// whether that was arranged: DACOS is then to end.
    fn install(&mut self) -> bool;
    fn go_back(&mut self) -> bool;
    /// Lets time pass. A real backend ignores this; the fake one advances.
    fn tick(&mut self, elapsed_ms: u32);
}

/// How long the fake one takes to look, and to download.
pub const FAKE_LOOK_MS: u32 = 1_200;
pub const FAKE_DOWNLOAD_MS: u32 = 8_000;

/// A version that is not there.
#[derive(Debug)]
pub struct FakeUpdates {
    pub state: State,
    /// What looking finds.
    pub newest: Option<Offer>,
    /// What looking and downloading come to instead.
    pub trouble: Option<Trouble>,
    /// How often it was asked to look.
    pub looks: u32,
    asked: bool,
    so_far_ms: u32,
}

impl FakeUpdates {
    /// 0.3.0, with 0.2.0 before it, and 0.4.0 to be found.
    pub fn new() -> FakeUpdates {
        let notes = [
            "New",
            "• The player can update itself over Wi-Fi",
            "• The battery shows when it is charging",
            "",
            "Put right",
            "• The panel no longer opens after the screen comes on",
            "• A short swipe back no longer plays a song",
        ];
        FakeUpdates {
            state: State {
                version: "0.3.0".to_string(),
                by_itself: true,
                before: Some("0.2.0".to_string()),
                ..State::default()
            },
            newest: Some(Offer {
                version: "0.4.0".to_string(),
                bytes: 14_201_024,
                notes: notes.map(str::to_string).to_vec(),
                declined: false,
            }),
            trouble: None,
            looks: 0,
            asked: false,
            so_far_ms: 0,
        }
    }
}

impl Default for FakeUpdates {
    fn default() -> Self {
        FakeUpdates::new()
    }
}

impl Updates for FakeUpdates {
    fn state(&self) -> &State {
        &self.state
    }

    fn look(&mut self, asked: bool) {
        self.looks += 1;
        self.asked = asked;
        self.so_far_ms = 0;
        self.state.stage = Stage::Looking;
    }

    fn download(&mut self) {
        if self.state.offer.is_some() {
            self.so_far_ms = 0;
            self.state.stage = Stage::Downloading(0);
        }
    }

    fn stop(&mut self) {
        self.state.stage = Stage::Rest;
    }

    fn look_by_itself(&mut self, on: bool) {
        self.state.by_itself = on;
    }

    fn told(&mut self) {
        if self.state.news.take().is_none() {
            self.state.untold = false;
        }
    }

    fn install(&mut self) -> bool {
        self.state.stage == Stage::Ready
    }

    fn go_back(&mut self) -> bool {
        self.state.before.is_some()
    }

    fn tick(&mut self, elapsed_ms: u32) {
        self.so_far_ms = self.so_far_ms.saturating_add(elapsed_ms);
        match self.state.stage {
            Stage::Looking if self.so_far_ms >= FAKE_LOOK_MS => {
                self.state.stage = match self.trouble.clone() {
                    Some(trouble) if self.asked => Stage::Failed(trouble),
                    _ => Stage::Rest,
                };
                if self.trouble.is_none() {
                    self.state.untold = self.newest.is_some() && self.state.offer != self.newest;
                    self.state.offer = self.newest.clone();
                    self.state.looked = Some(0);
                }
            }
            Stage::Downloading(_) => {
                let percent = self.so_far_ms.min(FAKE_DOWNLOAD_MS) * 100 / FAKE_DOWNLOAD_MS;
                self.state.stage = match self.trouble.clone() {
                    Some(trouble) if percent >= 50 => Stage::Failed(trouble),
                    _ if percent == 100 => Stage::Ready,
                    _ => Stage::Downloading(percent as u8),
                };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::{Charge, Gauge};
    use crate::nav::{App, Ending, Message, Page, Row, Switch, Tone};
    use crate::{Command, FakeClock, FakePlayer, FakeWifi, Wifi, catalog};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A fake the test keeps a hand on.
    struct Shared(Rc<RefCell<FakeUpdates>>, State);

    impl Shared {
        fn then(&mut self, act: impl FnOnce(&mut FakeUpdates)) {
            act(&mut self.0.borrow_mut());
            self.1 = self.0.borrow().state.clone();
        }
    }

    impl Updates for Shared {
        fn state(&self) -> &State {
            &self.1
        }
        fn look(&mut self, asked: bool) {
            self.then(|u| u.look(asked));
        }
        fn download(&mut self) {
            self.then(|u| u.download());
        }
        fn stop(&mut self) {
            self.then(|u| u.stop());
        }
        fn look_by_itself(&mut self, on: bool) {
            self.then(|u| u.look_by_itself(on));
        }
        fn told(&mut self) {
            self.then(|u| u.told());
        }
        fn install(&mut self) -> bool {
            self.0.borrow_mut().install()
        }
        fn go_back(&mut self) -> bool {
            self.0.borrow_mut().go_back()
        }
        fn tick(&mut self, elapsed_ms: u32) {
            self.then(|u| u.tick(elapsed_ms));
        }
    }

    struct Says(Rc<Cell<Charge>>);

    impl Gauge for Says {
        fn read(&mut self) -> Option<Charge> {
            Some(self.0.get())
        }
    }

    /// A day on which the clock is right.
    const NOW: u32 = 1_800_000_000;

    struct Player {
        app: App,
        updates: Rc<RefCell<FakeUpdates>>,
        charge: Rc<Cell<Charge>>,
    }

    impl Player {
        /// `online` is joined to a network from the start.
        fn new(online: bool) -> Player {
            let updates = Rc::new(RefCell::new(FakeUpdates::new()));
            let charge = Rc::new(Cell::new(Charge {
                percent: 80,
                plugged: false,
            }));
            let mut wifi = FakeWifi::new();
            if online {
                wifi.set_power(true);
                for _ in 0..40 {
                    wifi.tick(100);
                }
                wifi.join("Corner Cafe", None);
                wifi.tick(5_000);
            }
            let state = updates.borrow().state.clone();
            let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
                .with_clock(Box::new(FakeClock::new(NOW, 0)))
                .with_battery(Box::new(Says(charge.clone())))
                .with_wifi(Box::new(wifi))
                .with_updates(Box::new(Shared(updates.clone(), state)));
            Player {
                app,
                updates,
                charge,
            }
        }

        fn pass(&mut self, ms: u32) {
            for _ in 0..ms / 100 {
                self.app.tick(100);
            }
        }

        fn rows(&self) -> &[Row] {
            &self.app.page().list().unwrap().rows
        }

        fn row(&self, title: &str) -> &Row {
            let found = self.rows().iter().find(|r| r.title == title);
            found.unwrap_or_else(|| panic!("no {title} in {:?}", self.titles()))
        }

        fn titles(&self) -> Vec<&str> {
            self.rows().iter().map(|r| r.title.as_str()).collect()
        }

        fn choose(&mut self, title: &str) {
            let at = self.rows().iter().position(|r| r.title == title);
            self.app.activate(at.unwrap_or_else(|| panic!("{title}")));
        }

        fn says(&self) -> &str {
            &self.rows()[0].subtitle
        }

        fn looks(&self) -> u32 {
            self.updates.borrow().looks
        }
    }

    #[test]
    fn it_looks_by_itself_once_a_day_when_it_can() {
        let mut offline = Player::new(false);
        offline.pass(5_000);
        assert_eq!(offline.looks(), 0, "no network");

        let mut player = Player::new(true);
        player.updates.borrow_mut().state.by_itself = false;
        player.pass(5_000);
        assert_eq!(player.looks(), 0, "not wanted");
        player.updates.borrow_mut().state.by_itself = true;
        // No answer is not shown, and it does not go on asking.
        player.updates.borrow_mut().trouble = Some(Trouble::NoAnswer);
        player.pass(5_000);
        assert_eq!(player.looks(), 1);
        assert_eq!(player.app.updates().unwrap().stage, Stage::Rest);
        player.pass(1_800_000);
        assert_eq!(player.looks(), 1);
        player.updates.borrow_mut().trouble = None;
        player.pass(1_900_000);
        assert_eq!(player.looks(), 2, "again after an hour");
        player.updates.borrow_mut().state.looked = Some(NOW + 3_600);
        player.pass(40_000_000);
        assert_eq!(player.looks(), 2, "it had its answer today");
        player.pass(47_000_000);
        assert_eq!(player.looks(), 3);
    }

    #[test]
    fn a_new_version_is_said_once_and_marked_until_it_is_there() {
        let mut player = Player::new(true);
        assert!(!player.row("Settings").badge);
        player.pass(2_000);
        assert!(player.row("Settings").badge);
        let said = |title: &str, text: &str| {
            Some(Message {
                title: title.to_string(),
                text: text.to_string(),
            })
        };
        let available = said("Software Update", "DACOS 0.4.0 is available");
        assert_eq!(player.app.message(), available);

        // Not over a song, nor with the screen off. It waits.
        player.app.handle(Command::ToggleScreen);
        assert_eq!(player.app.message(), None);
        player.app.handle(Command::ToggleScreen);
        player.choose("Songs");
        player.app.activate(0);
        assert_eq!(*player.app.page(), Page::NowPlaying);
        assert_eq!(player.app.message(), None);
        player.app.back();
        assert_eq!(player.app.message(), available);
        player.app.message_shown();
        assert_eq!(player.app.message(), None);

        // Downloaded while the listener is elsewhere, it says so.
        player.app.open_message();
        player.choose("Download");
        player.app.back();
        player.pass(FAKE_DOWNLOAD_MS + 200);
        assert_eq!(
            player.app.message(),
            said("Software Update", "DACOS 0.4.0 is ready")
        );
        player.app.message_shown();
        assert_eq!(player.app.message(), None);
        player.app.back();
        assert!(player.row("Settings").badge, "still to be installed");

        // What happened while DACOS was away.
        for (news, message) in [
            (
                News::Installed,
                said("DACOS is now 0.3.0", "The update is installed"),
            ),
            (
                News::WentBack("0.4.0".to_string()),
                said("Back on DACOS 0.3.0", "0.4.0 didn't work"),
            ),
        ] {
            player.updates.borrow_mut().state.news = Some(news);
            player.pass(100);
            assert_eq!(player.app.message(), message);
            player.app.message_shown();
            assert_eq!(player.app.message(), None);
        }
    }

    #[test]
    fn one_that_was_gone_back_from_is_there_and_not_pressed_on_anybody() {
        let mut player = Player::new(true);
        player
            .updates
            .borrow_mut()
            .newest
            .as_mut()
            .unwrap()
            .declined = true;
        player.pass(2_000);
        player.app.message_shown();
        assert!(!player.row("Settings").badge);
        player.app.open_message();
        player.row("Download");
        // One that failed is named, and cannot be had again.
        {
            let state = &mut player.updates.borrow_mut().state;
            state.offer = None;
            state.unfit = Some("0.4.0".to_string());
        }
        player.pass(100);
        assert_eq!(player.says(), "0.4.0 didn't work here");
        player.row("Look Now");
    }

    #[test]
    fn looking_downloading_and_installing_on_the_page() {
        let mut player = Player::new(true);
        player.updates.borrow_mut().state.by_itself = false;
        player.pass(100);
        player.choose("Settings");
        player.choose("Software Update");
        assert_eq!(player.rows()[0].title, "DACOS 0.3.0");
        let switch = |player: &Player| player.row("Look by Itself").switch;
        assert_eq!(switch(&player), Some(Switch::Off));
        player.choose("Look Now");
        assert_eq!(player.says(), "Looking for updates…");
        player.pass(FAKE_LOOK_MS);
        assert_eq!(player.rows()[0].title, "DACOS 0.4.0");
        assert_eq!(player.says(), "New · 14 MB");
        assert_eq!(player.app.message(), None, "it is being read");

        player.choose("What's New");
        assert!(player.app.page().list().unwrap().text);
        assert!(player.rows().iter().all(|r| r.tone == Tone::Text));
        player.app.back();

        player.choose("Download");
        player.pass(FAKE_DOWNLOAD_MS / 2);
        assert_eq!(player.rows()[0].progress, Some(50));
        assert!(!player.titles().contains(&"Go Back to 0.2.0"));
        player.choose("Stop");
        assert_eq!(player.rows()[0].progress, None);
        player.updates.borrow_mut().trouble = Some(Trouble::NoRoom(12));
        player.choose("Download");
        player.pass(FAKE_DOWNLOAD_MS);
        assert_eq!(player.says(), "12 MB more needed on the card");
        assert_eq!(player.rows()[0].tone, Tone::Bad);
        player.updates.borrow_mut().trouble = None;
        player.choose("Try Again");
        player.pass(FAKE_DOWNLOAD_MS);

        // Not with a battery that may run out in the middle of it.
        let charge = |percent, plugged| Charge { percent, plugged };
        player.charge.set(charge(29, false));
        player.pass(60_000);
        player.choose("Restart and Install");
        assert_eq!(player.app.ending(), None);
        player.charge.set(charge(29, true));
        player.pass(60_000);
        player.choose("Restart and Install");
        assert_eq!(player.app.ending(), Some(Ending::Change));
    }

    #[test]
    fn going_back_is_asked_about_first() {
        let mut player = Player::new(false);
        player.app.open_message();
        player.row("Connect to Wi-Fi");
        player.choose("Go Back to 0.2.0");
        assert_eq!(player.app.ending(), None);
        assert_eq!(player.row("Go Back and Restart").tone, Tone::Danger);
        player.choose("Cancel");
        assert_eq!(player.app.ending(), None);
        player.choose("Go Back to 0.2.0");
        player.choose("Go Back and Restart");
        assert_eq!(player.app.ending(), Some(Ending::Change));
    }
}
