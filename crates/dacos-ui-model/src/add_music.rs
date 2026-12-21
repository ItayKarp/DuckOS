//! Adding music over Wi-Fi as the interface sees it: the sources, the chats
//! (or folders) in them and their songs, and what is being downloaded
//! (docs/add-music-plan.md).
//!
//! As with [`wifi`](crate::wifi), the interface asks for things through
//! [`AddMusic`] and shows whatever [`AddMusic::state`] says.
//! [`FakeAddMusic`] stands in for the real sources in the simulator and the
//! tests.

use std::fmt;
use std::sync::Arc;

use crate::covers::Cover;

/// Something that must not come to be in a log: the link of a QR code lets
/// whoever has it into the account.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(secret)")
    }
}

/// A small picture, as many pixels across as a list row's cover. Two are the
/// same if they are the same in memory.
#[derive(Clone)]
pub struct Picture(pub Arc<Cover>);

impl PartialEq for Picture {
    fn eq(&self, other: &Picture) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Picture {}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Picture")
    }
}

/// Which song: the source's name for itself, and the song's name there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub source: String,
    pub song: String,
}

/// Which chat or folder of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct At {
    pub source: String,
    pub place: String,
}

/// What is asked for next while signing in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The code to be scanned; none while it is being fetched. A new one
    /// takes its place before it ends.
    Scan(Option<Secret>),
    Phone,
    /// The one that was sent to the listener's other devices.
    Code,
    Password,
}

/// Why the last answer was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    Wrong,
    NoAnswer,
    /// Too many tries: so many minutes to wait.
    TooMany(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    pub step: Step,
    /// An answer was given and is being looked at.
    pub busy: bool,
    pub refused: Option<Refused>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    SignedOut,
    /// Signed out from elsewhere, or by the source.
    Ended,
    SigningIn(SignIn),
    SignedIn,
}

/// How far a list that is fetched has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Looking {
    #[default]
    Done,
    /// This is the start of it, and there is more to be asked for.
    More,
    Now,
    NoAnswer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    pub name: String,
    /// The newest song there.
    pub latest: String,
    pub pinned: bool,
    /// What comes in there is downloaded by itself; `None` if the source
    /// cannot do that.
    pub follows: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub account: Account,
    /// Where on the phone a code is scanned: "Settings, Devices, …".
    pub scan_in: String,
    /// What has to be said of whose it is.
    pub notice: String,
    pub places: Vec<Place>,
    pub looking: Looking,
}

/// Whether a song can be had.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Fine,
    /// It is on the card already, as far as can be told.
    OnPlayer,
    /// The source asks for it not to be kept.
    Protected,
    /// DACOS does not play this kind.
    CannotPlay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub bytes: u64,
    /// "flac".
    pub kind: String,
    pub fit: Fit,
    pub picture: Option<Picture>,
}

/// A message somebody paid the source for: a mark in the status bar, and the
/// whole of it once that is touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ad {
    /// What the source wants it called: "Ad", "Sponsored", "Recommended".
    pub label: String,
    pub title: String,
    pub text: String,
    pub link: String,
}

/// The place whose songs are looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub at: At,
    /// Newest first.
    pub songs: Vec<Song>,
    pub looking: Looking,
    pub ad: Option<Ad>,
}

/// Why a song waits for the listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// So many megabytes are missing on the card.
    NoRoom(u64),
    Card,
    Gone,
    Protected,
    CannotPlay,
    Damaged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    /// And how many of a hundred parts of it there are.
    Fetching(u8),
    Failed(Trouble),
}

/// A song in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub key: Key,
    pub title: String,
    pub artist: String,
    pub bytes: u64,
    pub stage: Stage,
}

/// Why nothing is being downloaded, when something waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waits {
    NoAnswer,
    /// The source asks for some time.
    Asked,
    Battery,
    SignIn,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Another number whenever anything here changes. With it nobody has to
    /// compare hundreds of songs at every frame.
    pub version: u32,
    pub sources: Vec<Source>,
    pub open: Option<Open>,
    /// In the order they are fetched in.
    pub queue: Vec<Download>,
    pub waits: Option<Waits>,
    /// How many songs came that nothing was said of, and the last one.
    pub untold: u32,
    pub last: String,
}

impl State {
    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn place(&self, at: &At) -> Option<&Place> {
        let mut places = self.source(&at.source)?.places.iter();
        places.find(|p| p.id == at.place)
    }

    pub fn open_at(&self, at: &At) -> Option<&Open> {
        self.open.as_ref().filter(|open| open.at == *at)
    }

    pub fn download(&self, key: &Key) -> Option<&Download> {
        self.queue.iter().find(|d| d.key == *key)
    }
}

/// What the interface needs from the sources and the queue. Every request
/// returns at once; what came of it shows in [`state`](Self::state) later.
pub trait AddMusic {
    fn state(&self) -> &State;
    /// Begins to sign in: with a code to be scanned, or with a phone number.
    /// Asked for while signing in, it goes over to that way.
    fn sign_in(&mut self, source: &str, by_phone: bool);
    /// What was typed: the number, the code or the password.
    fn answer(&mut self, source: &str, text: &str);
    fn stop_sign_in(&mut self, source: &str);
    /// Ends it at the source, too. The songs stay.
    fn sign_out(&mut self, source: &str);
    /// Looks for the places of a source that hold music.
    fn look(&mut self, source: &str);
    /// Looks at the songs in a place; again, if it is the one that is open.
    fn open(&mut self, at: &At);
    /// Asks for songs older than those there are.
    fn more(&mut self);
    fn pin(&mut self, at: &At, pinned: bool);
    fn follow(&mut self, at: &At, follows: bool);
    /// The ad of the open place is read, and its link is there to be
    /// scanned: those who paid for it are told.
    fn ad_opened(&mut self, at: &At);
    /// Puts songs of the open place into the queue, or tries them again.
    fn fetch(&mut self, songs: &[Key]);
    /// Takes a song out of the queue, also one on its way.
    fn remove(&mut self, song: &Key);
    fn clear(&mut self);
    /// The listener knows of the songs that came.
    fn told(&mut self);
    /// Whether there is a network, or no telling, and whether the battery is
    /// too low to download anything.
    fn allow(&mut self, online: bool, battery_low: bool);
    /// Lets time pass. A real backend ignores this; the fake one advances.
    fn tick(&mut self, elapsed_ms: u32);
}

/// How long the made-up source takes to answer, how long after it shows a
/// code it is "scanned", and how long a song takes.
pub const FAKE_ANSWER_MS: u32 = 700;
pub const FAKE_SCAN_MS: u32 = 8_000;
pub const FAKE_SONG_MS: u32 = 4_000;
/// How many songs it lists at a time.
const PAGE: usize = 12;

/// Side of a list row's cover, in pixels.
const SIDE: usize = 36;

const FAKE: &str = "telegram";

const PLACES: [(&str, &str); 5] = [
    ("bot", "My Music Bot"),
    ("saved", "Saved Messages"),
    ("noa", "נועה"),
    ("vinyl", "Vinyl Rips & Oddities"),
    ("empty", "Old Group"),
];

const SONGS: [(&str, &str); 14] = [
    ("Night Bus", "Paper Harbour"),
    ("Clipper", "Low Tide Ensemble"),
    ("Voice of the Attic", "Marrow & Pine"),
    ("גשם ראשון", "אורות העיר"),
    ("Second Kettle", "Paper Harbour"),
    ("The Long Way to the Lighthouse and Back Again", "Ida Fenn"),
    ("Copper", "Low Tide Ensemble"),
    ("Salt Road", "Juno Vale"),
    ("Tin Roof", "Marrow & Pine"),
    ("Half Light", "Ida Fenn"),
    ("Orchard", "Juno Vale"),
    ("Ferry", "Paper Harbour"),
    ("Winter Coat", "Ida Fenn"),
    ("Small Hours", "Low Tide Ensemble"),
];

/// What the made-up source is busy with, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Doing {
    Link,
    Answer(String),
    Places,
    Songs,
}

/// A source that is not there, called Telegram as the first real one is. A
/// code is scanned by nobody after a while; any number is taken, any code
/// but 00000, and any password but one that starts with "wrong". Time only
/// moves in [`tick`](AddMusic::tick).
#[derive(Debug, Default)]
pub struct FakeAddMusic {
    state: State,
    doing: Vec<(Doing, u32)>,
    shown_ms: u32,
    links: u32,
    fetched_ms: u32,
    pub ads_opened: u32,
    pictures: Vec<Picture>,
}

/// A picture of two colours, lit from a corner.
fn picture(n: usize) -> Picture {
    const COLOURS: [[u32; 2]; 5] = [
        [0x1f4e79, 0xf2a65a],
        [0x5b2a86, 0x9ac6c5],
        [0x7a3b2e, 0xe8c07d],
        [0x22543d, 0xd9e76c],
        [0x3d405b, 0xe07a5f],
    ];
    let pixels = (0..SIDE * SIDE).map(|at| {
        let (x, y) = (at % SIDE, at / SIDE);
        let far = (x.abs_diff(11 + 3 * (n % 5)).pow(2) + y.abs_diff(20).pow(2)) < 90;
        let light = 200 - (x + y) as u32 * 2;
        let from = COLOURS[n % COLOURS.len()][usize::from(far)];
        let part = |shift: u32, bits: u32| ((from >> shift & 0xff) * light / 200) >> (8 - bits);
        (part(16, 5) << 11 | part(8, 6) << 5 | part(0, 5)) as u16
    });
    Picture(Arc::new(Cover {
        pixels: pixels.collect(),
    }))
}

impl FakeAddMusic {
    pub fn new() -> FakeAddMusic {
        let source = Source {
            id: FAKE.to_string(),
            name: "Telegram".to_string(),
            account: Account::SignedOut,
            scan_in: "Settings, Devices, Link Desktop Device".to_string(),
            notice: "Not made by Telegram".to_string(),
            places: Vec::new(),
            looking: Looking::Done,
        };
        FakeAddMusic {
            state: State {
                sources: vec![source],
                ..State::default()
            },
            pictures: (0..5).map(picture).collect(),
            ..FakeAddMusic::default()
        }
    }

    /// Has it be signed in to, with its places there.
    pub fn signed_in(mut self) -> FakeAddMusic {
        self.enter();
        self.doing.clear();
        self.do_places();
        self
    }

    /// Changes how things stand, as a real source would by itself.
    pub fn change(&mut self, change: impl FnOnce(&mut State)) {
        change(&mut self.state);
        self.state.version = self.state.version.wrapping_add(1);
    }

    fn source(&mut self) -> &mut Source {
        &mut self.state.sources[0]
    }

    fn begin(&mut self, doing: Doing) {
        let same = |a: &Doing| std::mem::discriminant(a) == std::mem::discriminant(&doing);
        self.doing.retain(|(there, _)| !same(there));
        self.doing.push((doing, 0));
    }

    fn ask(&mut self, step: Step, refused: Option<Refused>) {
        self.source().account = Account::SigningIn(SignIn {
            step,
            busy: false,
            refused,
        });
    }

    fn enter(&mut self) {
        self.source().account = Account::SignedIn;
        self.source().looking = Looking::Now;
        self.begin(Doing::Places);
    }

    fn do_places(&mut self) {
        self.source().looking = Looking::Done;
        if !self.source().places.is_empty() {
            return;
        }
        let places = PLACES.iter().enumerate().map(|(n, (id, name))| {
            let (title, artist) = SONGS[n * 3 % SONGS.len()];
            Place {
                id: id.to_string(),
                name: name.to_string(),
                latest: format!("{title} · {artist}"),
                pinned: n == 0,
                follows: Some(false),
            }
        });
        self.source().places = places.collect();
    }

    fn do_songs(&mut self) {
        let Some(open) = &mut self.state.open else {
            return;
        };
        let Some(n) = PLACES.iter().position(|(id, _)| *id == open.at.place) else {
            return;
        };
        let there = open.songs.len();
        let all = if open.at.place == "empty" {
            0
        } else {
            3 * PAGE
        };
        for i in there..(there + PAGE).min(all) {
            let (title, artist) = SONGS[(n * 3 + i) % SONGS.len()];
            let (kind, fit) = match i % 11 {
                2 => ("ogg", Fit::CannotPlay),
                4 => ("flac", Fit::OnPlayer),
                7 if n == 3 => ("flac", Fit::Protected),
                5 | 8 => ("mp3", Fit::Fine),
                _ => ("flac", Fit::Fine),
            };
            let size = if kind == "flac" {
                24_000_000
            } else {
                7_000_000
            };
            open.songs.push(Song {
                id: format!("{}/{i}", open.at.place),
                title: title.to_string(),
                artist: artist.to_string(),
                bytes: size + (i as u64 * 7_300_000) % 11_000_000,
                kind: kind.to_string(),
                fit,
                picture: (i % 7 != 6).then(|| self.pictures[(n + i) % 5].clone()),
            });
        }
        open.looking = if open.songs.len() < all {
            Looking::More
        } else {
            Looking::Done
        };
        open.ad = (open.at.place == "vinyl").then(|| Ad {
            label: "Sponsored".to_string(),
            title: "Harbour Records".to_string(),
            text: "New and used vinyl, posted anywhere. Ten percent off this month.".to_string(),
            link: "https://example.com/harbour-records".to_string(),
        });
    }

    fn finish(&mut self, doing: Doing) {
        match doing {
            Doing::Link => {
                self.links += 1;
                let link = format!(
                    "tg://login?token=AQJ5bm90LWEtcmVhbC10b2tlbi0wMDAwMDAwMDAwMD{:04}",
                    self.links
                );
                self.shown_ms = 0;
                self.ask(Step::Scan(Some(Secret(link))), None);
            }
            Doing::Answer(text) => {
                let Account::SigningIn(SignIn { step, .. }) = &self.source().account else {
                    return;
                };
                match step {
                    Step::Phone => self.ask(Step::Code, None),
                    Step::Code if text == "00000" => self.ask(Step::Code, Some(Refused::Wrong)),
                    Step::Code => self.ask(Step::Password, None),
                    Step::Password if text.starts_with("wrong") => {
                        self.ask(Step::Password, Some(Refused::Wrong));
                    }
                    Step::Password => self.enter(),
                    Step::Scan(_) => {}
                }
            }
            Doing::Places => self.do_places(),
            Doing::Songs => self.do_songs(),
        }
    }

    /// The first song in the queue that has not failed, some way on.
    fn fetch_on(&mut self, elapsed_ms: u32) {
        let waits = self.state.waits.is_some();
        let next = |d: &&mut Download| !matches!(d.stage, Stage::Failed(_));
        let Some(song) = self.state.queue.iter_mut().find(next).filter(|_| !waits) else {
            self.fetched_ms = 0;
            return;
        };
        self.fetched_ms += elapsed_ms;
        if self.fetched_ms < FAKE_SONG_MS {
            let stage = Stage::Fetching((self.fetched_ms * 100 / FAKE_SONG_MS) as u8);
            if song.stage != stage {
                song.stage = stage;
                self.change(|_| ());
            }
            return;
        }
        self.fetched_ms = 0;
        let song = song.clone();
        self.change(|state| {
            state.queue.retain(|d| d.key != song.key);
            state.untold += 1;
            state.last = song.title;
            let songs = state.open.iter_mut().flat_map(|open| &mut open.songs);
            for there in songs.filter(|s| s.id == song.key.song) {
                there.fit = Fit::OnPlayer;
            }
        });
    }
}

impl AddMusic for FakeAddMusic {
    fn state(&self) -> &State {
        &self.state
    }

    fn sign_in(&mut self, _: &str, by_phone: bool) {
        self.doing.clear();
        if by_phone {
            self.ask(Step::Phone, None);
        } else {
            self.ask(Step::Scan(None), None);
            self.begin(Doing::Link);
        }
        self.change(|_| ());
    }

    fn answer(&mut self, _: &str, text: &str) {
        if let Account::SigningIn(sign_in) = &mut self.source().account {
            sign_in.busy = true;
            sign_in.refused = None;
        }
        self.begin(Doing::Answer(text.to_string()));
        self.change(|_| ());
    }

    fn stop_sign_in(&mut self, _: &str) {
        self.doing.clear();
        self.change(|state| state.sources[0].account = Account::SignedOut);
    }

    fn sign_out(&mut self, _: &str) {
        self.doing.clear();
        self.change(|state| {
            state.sources[0].account = Account::SignedOut;
            state.sources[0].places.clear();
            state.open = None;
        });
    }

    fn look(&mut self, _: &str) {
        self.begin(Doing::Places);
        self.change(|state| state.sources[0].looking = Looking::Now);
    }

    fn open(&mut self, at: &At) {
        self.begin(Doing::Songs);
        let at = at.clone();
        self.change(|state| {
            state.open = Some(Open {
                at,
                songs: Vec::new(),
                looking: Looking::Now,
                ad: None,
            });
        });
    }

    fn more(&mut self) {
        let more = |open: &&mut Open| open.looking == Looking::More;
        if let Some(open) = self.state.open.as_mut().filter(more) {
            open.looking = Looking::Now;
            self.begin(Doing::Songs);
            self.change(|_| ());
        }
    }

    fn pin(&mut self, at: &At, pinned: bool) {
        self.change(|state| {
            let places = &mut state.sources[0].places;
            for place in places.iter_mut().filter(|p| p.id == at.place) {
                place.pinned = pinned;
            }
        });
    }

    fn follow(&mut self, at: &At, follows: bool) {
        self.change(|state| {
            let places = &mut state.sources[0].places;
            for place in places.iter_mut().filter(|p| p.id == at.place) {
                place.follows = Some(follows);
            }
        });
    }

    fn fetch(&mut self, songs: &[Key]) {
        self.change(|state| {
            for key in songs {
                if let Some(there) = state.queue.iter_mut().find(|d| d.key == *key) {
                    there.stage = Stage::Waiting;
                    continue;
                }
                let open = state.open.as_ref();
                let mut listed = open.iter().flat_map(|open| &open.songs);
                let Some(song) = listed.find(|s| s.id == key.song) else {
                    continue;
                };
                state.queue.push(Download {
                    key: key.clone(),
                    title: song.title.clone(),
                    artist: song.artist.clone(),
                    bytes: song.bytes,
                    stage: Stage::Waiting,
                });
            }
        });
    }

    fn remove(&mut self, song: &Key) {
        self.fetched_ms = 0;
        self.change(|state| state.queue.retain(|d| d.key != *song));
    }

    fn clear(&mut self) {
        self.fetched_ms = 0;
        self.change(|state| state.queue.clear());
    }

    fn told(&mut self) {
        self.change(|state| state.untold = 0);
    }

    fn ad_opened(&mut self, _: &At) {
        self.ads_opened += 1;
    }

    fn allow(&mut self, _: bool, battery_low: bool) {
        let waits = battery_low.then_some(Waits::Battery);
        if self.state.waits != waits {
            self.change(|state| state.waits = waits);
        }
    }

    fn tick(&mut self, elapsed_ms: u32) {
        for (_, so_far) in &mut self.doing {
            *so_far += elapsed_ms;
        }
        let ready = |(_, so_far): &(Doing, u32)| *so_far >= FAKE_ANSWER_MS;
        while let Some(at) = self.doing.iter().position(ready) {
            let (doing, _) = self.doing.remove(at);
            self.finish(doing);
            self.change(|_| ());
        }
        let account = &self.source().account;
        if let Account::SigningIn(SignIn { step, .. }) = account
            && matches!(step, Step::Scan(Some(_)))
        {
            self.shown_ms += elapsed_ms;
            if self.shown_ms >= FAKE_SCAN_MS {
                self.enter();
                self.change(|_| ());
            }
        }
        self.fetch_on(elapsed_ms);
    }
}
