//! The drill-down stack: Home → Artists → an artist → an album → Now Playing.
//!
//! One screen type, a list with a title, does most of the work, as on an
//! iPod. [`App`] owns the stack and the player; it takes [`Command`]s and
//! reports an [`Effect`] so the renderer knows which transition to run.

mod add_pages;

use crate::about::{Facts, Space};
use crate::add_music::{self, AddMusic, At, Download, Picture};
use crate::adventurousness::Adventurousness;
use crate::arrivals::{Arrival, Arrivals, Looked, Mixes};
use crate::balance::Balance;
use crate::battery::{Battery, Charge, Gauge};
use crate::bluetooth::{self, Bluetooth, Link, NoBluetooth, Power};
use crate::catalog::{AlbumId, ArtistId, Catalog, Tint, TrackId};
use crate::charging::{ChargeLimit, Charger, Charging, Habit};
use crate::clock::Hours;
use crate::clock::{self, Clock};
use crate::dac_filter::DacFilter;
use crate::equalizer::{self, Curve, Equalizer};
use crate::explained::Explained;
use crate::input::{
    self, Button, Command, Context, DOUBLE_PRESS_MS, DarkButtons, DoublePress, Press,
};
use crate::keyboard::{Key, Keyboard, Wanted};
use crate::kinds;
use crate::look::{Accent, TextSize};
use crate::order::{Edit, PlayMode};
use crate::player::{PlayedFrom, Player, PlayerState};
use crate::search::{Found, Near, Odds, Search};
use crate::taste::{self, Said, Taste};
use crate::updates::{self, News, Stage, Trouble, Updates};
use crate::wifi::{self, Lock, Wifi};
use add_pages::{AddPage, Ask};

pub use add_pages::Code;

/// One row of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    /// Empty for single-line rows.
    pub subtitle: String,
    /// Opens another list (shows a chevron).
    pub chevron: bool,
    /// Colour of the art thumbnail, if the row has one.
    pub tint: Option<Tint>,
    /// That colour is what the row offers: a dot, and no thumbnail.
    pub dot: bool,
    /// The album whose cover the thumbnail is, if it is one's.
    pub cover: Option<AlbumId>,
    /// Or a picture of its own, over the same colour.
    pub picture: Option<Picture>,
    /// The track this row plays, if any; lets the renderer mark the one playing.
    pub track: Option<TrackId>,
    /// Said at the row's right end, small: what a setting is set to, or a
    /// fact ("Headphones"). Empty for most rows.
    pub value: String,
    /// How the row is coloured.
    pub tone: Tone,
    /// The row is a switch, and how it stands.
    pub switch: Option<Switch>,
    /// The row can be marked, with others, and whether it is.
    pub mark: Option<bool>,
    /// Something new is behind the row: a red mark at its right end.
    pub badge: bool,
    /// How far something has got, of 100: a bar along the row.
    pub progress: Option<u8>,
    /// The row is a slider between left and right, and this is its place.
    pub slider: Option<Balance>,
    /// The row can be taken by a handle at its right end and moved.
    pub handle: bool,
    /// Holding a finger on it says this about it.
    pub explained: Option<Explained>,
    action: Action,
}

impl Row {
    fn with_cover(mut self, album: AlbumId) -> Row {
        self.cover = Some(album);
        self
    }

    /// The place in the order of playing that it stands for, in the queue.
    /// A song can be there twice, and only one of them is on.
    pub fn place(&self) -> Option<usize> {
        match self.action {
            Action::PlayAt(at) => Some(at),
            _ => None,
        }
    }
}

/// What a row's colours say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    /// Something to do ("Connect"): the title in the accent colour.
    Action,
    /// Something that cannot be undone ("Forget This Device"): in red.
    Danger,
    /// The second line is good news ("Connected").
    Good,
    /// The second line is bad news ("Couldn't connect").
    Bad,
    /// Nothing to choose: greyed.
    Muted,
    /// A line of a text, on a page of nothing else.
    Text,
    /// The name of the rows under it.
    Heading,
}

/// The row that opens the kinds, and their page.
const KIND_OF_MUSIC: &str = "Kind of Music";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Off,
    On,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    None,
    Open(Target),
    /// Play this page's tracks starting from the row's own track.
    PlayHere,
    /// Play the song at this place in the order of playing.
    PlayAt(usize),
    NowPlaying,
    /// The brightness bar on the panel: up by a quarter.
    Brightness,
    /// Plays, or pauses.
    Toggle,
    /// Opens a page that shows the radio as it is.
    OpenLive(Live),
    Radio(Radio),
    /// Sets one part of the clock to what the row says.
    SetClock(Part, i32),
    SetZone(&'static str),
    Net(Net),
    /// On to the next step of the first-time set-up.
    NextStep,
    /// The screen goes off by itself after this many seconds, or never.
    ScreenOffAfter(Option<u32>),
    PowerOffAfter(Option<u32>),
    DarkButtons(DarkButtons),
    DoublePress(DoublePress),
    /// The song stays on the screen that went off by itself, or does not.
    SongStays,
    BatteryPercentage,
    /// Hours to 12 or to 24.
    Hours,
    /// Looks through the card for songs.
    LookAtCard,
    /// Every choice in Settings as it was at first.
    Reset,
    ChargeLimit(ChargeLimit),
    Sleep(SleepAfter),
    TextSize(TextSize),
    Accent(Accent),
    Adventurousness(Adventurousness),
    /// What a song or its artist was said to be, on the last page of those
    /// that ask.
    SayKind(TrackId, Said),
    Filter(DacFilter),
    VolumeLimit(u8),
    StartVolume(Option<u8>),
    /// Both sides are to be as loud again.
    Center,
    /// Puts a preset of the equaliser on, or none; one's own opens too.
    Preset(Option<usize>),
    NewPreset,
    RenamePreset,
    DeletePreset,
    /// Ten bands instead of five, or five again.
    TenBands,
    /// Every band back to the middle.
    Flat,
    Mono,
    Crossfade(u8),
    /// Go on with the next album at the end of one, or stop.
    NextAlbum(bool),
    /// Turn the DAC's oversampling off, or on again.
    Nos,
    End(Ending),
    /// Leaves the page, as going back does.
    Cancel,
    Update(Update),
    Add(Ask),
    /// Says something about a song, then leaves the page.
    Say(TrackId, Said),
    /// Changes the queue, then leaves the page.
    Queue(TrackId, Wish),
    /// Puts an album into Up Next, at its head or its end, then leaves the
    /// page.
    QueueAlbum(AlbumId, Wish),
    /// Takes everything out of Up Next.
    ClearUpNext,
}

/// Something asked of the queue about a song. Places are in the order of
/// playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wish {
    /// Put it into Up Next, at its head or its end.
    Next,
    Last,
    /// The one at this place: put it at the head or the end of Up Next, or
    /// take it out.
    Sooner(usize),
    Later(usize),
    Remove(usize),
}

/// What a finger that takes a row sideways does with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sideways {
    /// Puts its song into Up Next.
    UpNext,
    /// Takes its song out of the queue.
    Remove,
    /// Nothing, with a song.
    Nothing,
    /// The row is not a song's, or there is none.
    NoSong,
}

/// Something asked about the versions of DACOS from a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Update {
    Look,
    Download,
    Stop,
    /// Looks by itself if it did not, and the other way round.
    ByItself,
    /// Opens what is new in the version offered.
    Notes,
    Install,
    GoBack,
}

/// Something asked of Wi-Fi from a row.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Net {
    /// On if it is off, off if it is on.
    Power,
    /// A network was chosen from the list: join it, ask for its password
    /// first, or show the one that is joined.
    Choose(String),
    Leave,
    Forget(String),
    Search,
}

/// A part of the date or the time, which is chosen from a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Year,
    Month,
    Day,
    Hour,
    Minute,
}

/// Something asked of the Bluetooth radio from a row.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Radio {
    /// On if it is off, off if it is on.
    Power,
    /// Connect to this device, or let it go if it is the one connected.
    Link(String),
    Search,
    Forget(String),
}

/// A page whose rows are made from how Bluetooth, Wi-Fi or the clock stands,
/// and made again whenever one of them changes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Live {
    Settings,
    /// The panel: the round buttons and the brightness.
    Panel,
    /// The switch, and the devices to connect to.
    Bluetooth,
    /// Every remembered device.
    Known,
    /// One device, as it was last known.
    Device(bluetooth::Device),
    /// Date & Time.
    Clock,
    /// What a part of the date or the time can be set to.
    Choose(Part),
    /// The parts of the world, and the places in one of them.
    Regions,
    Places(&'static str),
    /// The switch, and the networks in reach.
    Wifi,
    /// The first step of the set-up: the same, with a way past it.
    Welcome,
    /// One network, as it was last known.
    Network(wifi::Network),
    /// When the screen goes off by itself.
    Display,
    ChargeLimit,
    SleepTimer,
    AutoPowerOff,
    DarkButtons,
    /// What Play does, pressed twice.
    DoublePress,
    About,
    Reset,
    TextSize,
    Accent,
    /// How much of the mixes has not been heard yet.
    Adventurousness,
    /// What there is to choose about the sound, and of it the DAC's filter
    /// and how loud it can get and begins.
    Sound,
    Filter,
    VolumeLimit,
    StartVolume,
    Balance,
    Crossfade,
    AfterAnAlbum,
    /// The equaliser's presets, the bands of the one that is on, and what
    /// else can be done with it.
    Equalizer,
    Bands,
    Preset,
    /// Software Update, and from there what is new, in lines that fit, and
    /// the way back to the version before.
    Updates,
    Notes(Vec<String>),
    Before,
    /// The kinds of music a song can be said to be, or all songs of its
    /// artist (`true`).
    Kind(TrackId, bool),
    /// Whether that is said of the song alone, or of its artist.
    KindFor(TrackId, Option<u8>),
    /// The songs liked, the newest first.
    Liked,
    /// The queue, in the order it is played in.
    Queue,
    /// All that was found for what was typed.
    Found(String),
    /// A page of Add Music.
    Add(AddPage),
}

/// How DACOS is to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    PowerOff,
    Restart,
    /// Started again as the system DACOS stands in front of, once.
    Stock,
    /// DACOS alone, started again as another version of itself.
    Change,
    /// DACOS alone, started again as it is, without anyone noticing.
    Again,
}

/// Something said in passing, over whatever list is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub text: String,
}

/// What a message was about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    Updates,
    Songs,
    Queue,
    Card,
    /// Something that was done, and that leads nowhere.
    Done,
    /// What came of looking through the card; not, if it could not be done.
    Looked(bool),
}

/// What the picture beside a message is to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Something has come.
    Came,
    /// What was asked for is done.
    Done,
    /// It could not be done.
    Failed,
}

/// The screen goes off after this long, unless another time was chosen.
pub const DARK_S: u32 = 30;

/// What the time after which the screen goes off can be set to, in seconds.
pub const SCREEN_OFF_AFTER: [(Option<u32>, &str); 6] = [
    (Some(15), "15 Seconds"),
    (Some(30), "30 Seconds"),
    (Some(60), "1 Minute"),
    (Some(120), "2 Minutes"),
    (Some(300), "5 Minutes"),
    (None, "Never"),
];

/// How long the player can be left alone before it turns itself off, in
/// seconds.
pub const POWER_OFF_AFTER: [(Option<u32>, &str); 7] = [
    (Some(5 * 60), "5 Minutes"),
    (Some(10 * 60), "10 Minutes"),
    (Some(REST_S), "30 Minutes"),
    (Some(60 * 60), "1 Hour"),
    (Some(2 * 60 * 60), "2 Hours"),
    (Some(6 * 60 * 60), "6 Hours"),
    (None, "Never"),
];

/// When the music is to stop by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepAfter {
    Never,
    Song,
    Minutes(u32),
}

pub const SLEEP_AFTER: [(SleepAfter, &str); 8] = [
    (SleepAfter::Never, "Off"),
    (SleepAfter::Song, "End of Song"),
    (SleepAfter::Minutes(10), "10 Minutes"),
    (SleepAfter::Minutes(20), "20 Minutes"),
    (SleepAfter::Minutes(30), "30 Minutes"),
    (SleepAfter::Minutes(45), "45 Minutes"),
    (SleepAfter::Minutes(60), "1 Hour"),
    (SleepAfter::Minutes(120), "2 Hours"),
];

/// For the last of that time the music gets quieter.
const SLEEP_FADE_MS: u32 = 30_000;

/// A time after which the music stops, and how much of it is left.
#[derive(Debug, Clone, Copy)]
struct SleepTimer {
    minutes: u32,
    left_ms: u32,
    /// The music is getting quieter.
    fades: bool,
}

/// What the volume can be limited to. The whole scale is no limit.
pub const VOLUME_LIMITS: [u8; 9] = [100, 90, 80, 70, 60, 50, 40, 30, 20];

/// What the volume can be when the player is turned on. Nothing is what it
/// was, as far as the last of these.
pub const START_VOLUMES: [Option<u8>; 8] = [
    None,
    Some(10),
    Some(15),
    Some(20),
    Some(25),
    Some(30),
    Some(35),
    Some(40),
];

/// For how many seconds one song can fade into the next.
pub const CROSSFADES: [u8; 6] = [0, 2, 4, 6, 8, 12];

fn crossfade_name(seconds: u8) -> String {
    match seconds {
        0 => "Off".to_string(),
        seconds => format!("{seconds} seconds"),
    }
}

fn after_album_name(on: bool) -> &'static str {
    if on { "Next Album" } else { "Stop" }
}

/// So long after another mode was chosen the player may still tell the order
/// of the one before.
const MODE_SETTLES_MS: u32 = 1_000;

fn start_name(at: Option<u8>) -> String {
    at.map_or("Last Volume".to_string(), |at| at.to_string())
}

fn limit_name(most: u8) -> String {
    match most {
        100.. => "No Limit".to_string(),
        most => most.to_string(),
    }
}

/// The screen is dimmed for this long before it goes off, so that there is
/// time to touch it.
const DIM_S: u32 = 5;
/// Nobody types a password or sets the player up without looking away: there
/// it stays on at least this long.
const UNHURRIED_S: u32 = 120;

/// Paused and left alone for this long, the player turns itself off, unless
/// another time was chosen: DACOS does not put it to sleep, and the battery
/// would go empty in a bag.
pub const REST_S: u32 = 30 * 60;
/// Nobody has touched it for this long, and nothing has played.
const QUIET_MS: u32 = 60_000;
/// Below this charge, and without the cable, no songs are downloaded.
const DOWNLOADS_PERCENT: u8 = 15;

/// The screen going off by itself.
struct Timeout {
    after_s: Option<u32>,
    /// Told what was chosen, to keep it.
    keep: Box<dyn Fn(Option<u32>)>,
}

/// The DAC's filter, and who is told of another choice.
struct Filtered {
    chosen: DacFilter,
    keep: Box<dyn Fn(DacFilter)>,
}

/// How loud it can get, and who is told of another choice.
struct Limited {
    most: u8,
    keep: Box<dyn Fn(u8)>,
}

/// For how many seconds songs fade into each other, and who is told of
/// another choice.
struct Crossfaded {
    seconds: u8,
    keep: Box<dyn Fn(u8)>,
}

/// How loud it is when it is turned on, or nothing for how it was, and who
/// is told of another choice.
struct Started {
    at: Option<u8>,
    keep: Box<dyn Fn(Option<u8>)>,
}

/// How loud the two sides are to each other, and who is told of another
/// choice, once it is made.
struct Balanced {
    at: Balance,
    /// What was told last.
    told: Balance,
    keep: Box<dyn Fn(Balance)>,
}

/// The equaliser, and who is told of a change, once it is made.
struct Equalized {
    now: Equalizer,
    /// It is another than was told last.
    changed: bool,
    keep: Box<dyn Fn(&Equalizer)>,
}

impl Equalized {
    fn keep(&mut self) {
        if std::mem::take(&mut self.changed) {
            (self.keep)(&self.now);
        }
    }
}

/// A switch of the page Sound (NOS, Mono), and who is told of a change.
struct Switched {
    on: bool,
    keep: Box<dyn Fn(bool)>,
}

impl Switched {
    fn turn(&mut self) {
        self.on = !self.on;
        (self.keep)(self.on);
    }

    fn row(&self, title: &str, action: Action, explained: Explained) -> Row {
        let mut r = plain(title, action);
        r.explained = Some(explained);
        r.switch = Some(if self.on { Switch::On } else { Switch::Off });
        r
    }
}

/// How much new music the mixes are to have, and who is told of another
/// choice.
struct HowNew {
    chosen: Adventurousness,
    keep: Box<dyn Fn(Adventurousness)>,
}

/// The song is on a dark screen only while it plays. This long without any
/// may be one song giving way to the next.
const BETWEEN_SONGS_MS: u32 = 3_000;

/// One of a few, and who is told of another choice.
struct Chosen<T> {
    now: T,
    keep: Box<dyn Fn(T)>,
}

impl<T: Copy + PartialEq> Chosen<T> {
    fn choose(this: &mut Option<Self>, new: T) {
        if let Some(this) = this
            && this.now != new
        {
            this.now = new;
            (this.keep)(new);
        }
    }
}

/// The song staying on a screen that is otherwise off.
struct SongStays {
    on: bool,
    /// Told what was chosen, to keep it.
    keep: Box<dyn Fn(bool)>,
}

/// A screen about to go off is at this part of its brightness.
const DIM: u8 = 3;
/// The least light of a screen in use, on the scale of [`App::light`]. The
/// song may go lower: it is looked at, not read. With the bar at its end the
/// screen used to have that light too, and seemed not to have come on at all
/// in a lit room (the owner, 2026-12-22).
const LEAST_IN_USE: u8 = 27;

/// How much light a screen in use has for a level of the brightness bar.
/// The bar begins at the least light. The scale is the eye's, and a light's
/// strength goes with its square, so that is what is shared out evenly.
pub fn light_for(brightness: u8) -> u8 {
    let square = |level: u8| f32::from(level.min(100)).powi(2);
    let least = square(LEAST_IN_USE);
    let share = square(brightness) / square(100);
    (least + (square(100) - least) * share).sqrt().round() as u8
}

/// How bright the screen is with only the song on it, 0..=100.
struct SongLight {
    level: u8,
    /// What was last kept.
    kept: u8,
    /// Told where it was left, to keep it.
    keep: Box<dyn Fn(u8)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Artists,
    Albums,
    Songs,
    Artist(ArtistId),
    Album(AlbumId),
    Mix(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    pub title: String,
    /// The root page shows its title large, iOS-style.
    pub large_title: bool,
    pub rows: Vec<Row>,
    /// Row the button focus is on.
    pub focus: usize,
    /// The mix this page lists, if it is one.
    pub mix: Option<u8>,
    /// What playing a track from this page is playing from.
    pub from: PlayedFrom,
    /// Its rows are the lines of a text.
    pub text: bool,
    live: Option<Live>,
    /// The part of the library it lists, if it does.
    target: Option<Target>,
}

impl ListPage {
    /// The rows show the radio or the clock and can change by themselves.
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// It is the queue: what matters there is what comes after the focus.
    pub fn is_queue(&self) -> bool {
        self.live == Some(Live::Queue)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    List(ListPage),
    NowPlaying,
    /// A password is being typed, or a number.
    Keyboard(Keyboard),
    /// A code to be scanned with the phone ([`App::code`]), and a button or
    /// two under it, which are rows to the buttons.
    Code(ListPage),
    /// The sliders of a preset of the equaliser ([`App::equalizer`]), and two
    /// buttons under them, which are its rows.
    Bands(ListPage),
    /// The panel that is pulled down from the top of any screen. It is a
    /// list to the buttons, with rows doing the things they do anywhere; only
    /// they are drawn as round buttons (Bluetooth, play, Wi-Fi, Settings) and
    /// the brightness bar. The volume bar is no row: volume has keys of its
    /// own.
    Controls(ListPage),
    /// Power off, restart, or neither: three rows to the buttons, drawn as
    /// two large buttons and one under them.
    Power(ListPage),
}

impl Page {
    /// The page's rows and focus, if it is made of rows.
    pub fn list(&self) -> Option<&ListPage> {
        match self {
            Page::List(list)
            | Page::Controls(list)
            | Page::Power(list)
            | Page::Code(list)
            | Page::Bands(list) => Some(list),
            Page::NowPlaying | Page::Keyboard(_) => None,
        }
    }

    fn list_mut(&mut self) -> Option<&mut ListPage> {
        match self {
            Page::List(list)
            | Page::Controls(list)
            | Page::Power(list)
            | Page::Code(list)
            | Page::Bands(list) => Some(list),
            Page::NowPlaying | Page::Keyboard(_) => None,
        }
    }
}

/// What a command did, from the renderer's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing visible changed.
    None,
    /// The current screen changed in place (focus moved, playback state, …).
    Changed,
    /// A new screen was pushed: slide in from the right.
    Pushed,
    /// The top screen was popped: slide out to the right.
    Popped,
}

/// What Now Playing shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: AlbumId,
    pub tint: Tint,
    /// Why this track is playing, when it came from a mix ("New to you").
    /// Empty otherwise.
    pub reason: String,
    /// The listener likes it: the heart is full.
    pub liked: bool,
    pub state: PlayerState,
}

/// Breaks a text into lines.
type Wrap = Box<dyn Fn(&str) -> Vec<String>>;

pub struct App {
    catalog: Catalog,
    player: Box<dyn Player>,
    bluetooth: Box<dyn Bluetooth>,
    /// The time, if there is a clock to ask.
    clock: Option<Box<dyn Clock>>,
    /// Wi-Fi, if the player has it.
    wifi: Option<Box<dyn Wifi>>,
    /// Music that comes while DACOS runs, if any can.
    arrivals: Option<Box<dyn Arrivals>>,
    /// The card is being looked through.
    looking: bool,
    how_new: Option<HowNew>,
    filter: Option<Filtered>,
    mono: Option<Switched>,
    crossfade: Option<Crossfaded>,
    /// An album that ends is followed by the next one.
    next_album: Option<Switched>,
    /// The mode last seen, and how long until its order can be relied on.
    mode_seen: (PlayMode, u32),
    equalizer: Option<Equalized>,
    /// The DAC works without oversampling.
    nos: Option<Switched>,
    volume_limit: Option<Limited>,
    start_volume: Option<Started>,
    balance: Option<Balanced>,
    /// What has come and not been taken in yet.
    arrived: Option<Arrival>,
    /// Sources to download songs from, and which of their states the pages
    /// were last made from.
    add_music: Option<Box<dyn AddMusic>>,
    add_seen: Option<u32>,
    /// The songs marked, and where, while some are being marked.
    marks: Option<(At, Vec<String>)>,
    /// The pages changed by themselves.
    moved: Effect,
    /// What the last message was about.
    said: About,
    stack: Vec<Page>,
    /// The setting explained over the page this far up the stack.
    explained: Option<(usize, Explained)>,
    screen_on: bool,
    /// How bright the screen is, 0..=100. 0 is the dimmest it can still be
    /// read at, not dark.
    brightness: u8,
    /// What About in Settings says DACOS is; nothing if it was not told.
    version: String,
    timeout: Option<Timeout>,
    song_stays: Option<SongStays>,
    battery_percentage: Option<Chosen<bool>>,
    hours: Option<Chosen<Hours>>,
    charging: Option<Charging>,
    /// The sleep timer is offered.
    sleeps: bool,
    /// Settings can be put back to how it was at first.
    resets: bool,
    /// Left alone for so many seconds it turns itself off.
    power_off: Option<Chosen<Option<u32>>>,
    /// The keys that work with the screen off.
    dark_buttons: Option<Chosen<DarkButtons>>,
    double_press: Option<Chosen<DoublePress>>,
    /// Play was pressed, and may be pressed again for this much longer.
    play_waits: Option<u32>,
    sleep: Option<SleepTimer>,
    /// What it said when the pages were made.
    sleep_seen: String,
    text_size: Option<Chosen<TextSize>>,
    accent: Option<Chosen<Accent>>,
    song_light: SongLight,
    /// How long nothing has been playing.
    paused_ms: u32,
    /// How long nothing has been pressed or touched.
    idle_ms: u32,
    ending: Option<Ending>,
    /// Whether DACOS is to be started again when nobody is there.
    worn: Option<Box<dyn Fn() -> bool>>,
    /// Whether the card cannot be written, and whether that is still to be
    /// said.
    card: Option<Box<dyn Fn() -> bool>>,
    card_stuck: bool,
    card_untold: bool,
    battery: Option<Battery>,
    /// Asks how much room the card has.
    space: Option<Box<dyn Fn() -> Option<Space>>>,
    /// What it said when About was opened.
    space_seen: Option<Space>,
    /// There is another system to go back to.
    stock: bool,
    /// How long it has been paused and left alone.
    rest_ms: u32,
    /// The mix the current queue was started from, if any.
    queue_mix: Option<u8>,
    /// The name of the mix the queue was started from, once that is a mix of
    /// a day that is over.
    old_mix: Option<String>,
    /// The names of the library, while something is searched for, and the
    /// best of what was found.
    search: Option<Search>,
    best: Vec<Found>,
    /// What does not fit but was nearly typed, and how many of the best are
    /// not of these.
    nearly: Vec<Found>,
    sure: usize,
    /// How likely each letter is to come next in the search.
    next: Odds,
    /// The player's queue and order that the queue's page was made from.
    queue_seen: u64,
    /// Counts the times that was another one, not this one changed by hand.
    queue_turns: u64,
    /// The place in the queue and the length of Up Next that its page was
    /// made with.
    queue_place: (usize, usize),
    /// The song of the queue that a finger is moving.
    carried: Option<Carried>,
    /// Songs put into the queue by hand although they are hidden: they were
    /// chosen, so they play.
    added: Vec<TrackId>,
    /// What was just done to the queue, to be said.
    told: Option<(About, Message)>,
    /// The radio's state that the live pages were last made from.
    radio_seen: bluetooth::State,
    /// And the clock's.
    clock_seen: Option<clock::State>,
    wifi_seen: Option<wifi::State>,
    /// Newer versions of DACOS, if this one can change itself.
    updates: Option<Box<dyn Updates>>,
    updates_seen: Option<updates::State>,
    /// When it last looked for one by itself, whatever came of it.
    looked_s: Option<u32>,
    /// One has been downloaded while another page was showing.
    fetched: bool,
    /// The battery is too low to change the version.
    low_seen: bool,
    /// Breaks a text into lines as wide as the screen.
    wrap: Wrap,
    /// Counts the changes of any of them.
    live_version: u32,
    /// While the player is being set up for the first time: what to do once
    /// it is.
    set_up: Option<Box<dyn FnOnce()>>,
    /// The songs the listener likes and hid.
    taste: Taste,
    /// The song the listener chose last. Hidden, it plays all the same:
    /// hidden songs only play when they are chosen.
    chosen: Option<TrackId>,
    /// Previous was pressed this long ago at most: a hidden song it comes to
    /// is passed going back, not forward to where it came from.
    backwards_ms: u32,
    /// A place in the song that is on is being chosen.
    choosing: Option<Choosing>,
}

impl App {
    pub fn new(catalog: Catalog, player: Box<dyn Player>) -> App {
        // It may have taken up a queue from the last time DACOS was on.
        let mode = player.state().mode;
        let queue_mix = match player.playing_from() {
            PlayedFrom::Mix(slot) => Some(slot),
            _ => None,
        };
        let mut app = App {
            catalog,
            player,
            bluetooth: Box::new(NoBluetooth::default()),
            clock: None,
            wifi: None,
            arrivals: None,
            looking: false,
            how_new: None,
            filter: None,
            mono: None,
            crossfade: None,
            next_album: None,
            mode_seen: (mode, 0),
            equalizer: None,
            nos: None,
            volume_limit: None,
            start_volume: None,
            balance: None,
            arrived: None,
            add_music: None,
            add_seen: None,
            marks: None,
            moved: Effect::None,
            said: About::Updates,
            stack: Vec::new(),
            explained: None,
            screen_on: true,
            brightness: 75,
            version: String::new(),
            timeout: None,
            song_stays: None,
            battery_percentage: None,
            hours: None,
            charging: None,
            sleeps: false,
            resets: false,
            power_off: None,
            dark_buttons: None,
            double_press: None,
            play_waits: None,
            sleep: None,
            sleep_seen: String::new(),
            text_size: None,
            accent: None,
            // The least there is: the light is nearly all that it costs.
            song_light: SongLight {
                level: 0,
                kept: 0,
                keep: Box::new(|_| ()),
            },
            paused_ms: 0,
            idle_ms: 0,
            ending: None,
            worn: None,
            card: None,
            card_stuck: false,
            card_untold: false,
            battery: None,
            space: None,
            space_seen: None,
            stock: false,
            rest_ms: 0,
            queue_mix,
            old_mix: None,
            search: None,
            best: Vec::new(),
            nearly: Vec::new(),
            sure: 0,
            next: Odds::default(),
            queue_seen: 0,
            queue_place: (0, 0),
            queue_turns: 0,
            carried: None,
            added: Vec::new(),
            told: None,
            radio_seen: bluetooth::State::default(),
            clock_seen: None,
            wifi_seen: None,
            updates: None,
            updates_seen: None,
            looked_s: None,
            fetched: false,
            low_seen: false,
            wrap: Box::new(|text| vec![text.to_string()]),
            live_version: 0,
            set_up: None,
            taste: Taste::new(),
            chosen: None,
            backwards_ms: 0,
            choosing: None,
        };
        let home = app.home();
        app.stack.push(Page::List(home));
        app
    }

    /// Tells the app what the listener has said about songs before.
    pub fn with_taste(mut self, taste: Taste) -> App {
        self.taste = taste;
        // Home has Liked Songs once a song is liked.
        self.stack[0] = Page::List(self.home());
        if let Some(list) = self.stack.last_mut().and_then(Page::list_mut) {
            tone_rows(&self.taste, &self.catalog, list);
        }
        self
    }

    /// The songs the listener likes and hid.
    pub fn taste(&self) -> &Taste {
        &self.taste
    }

    /// Gives the app a Bluetooth backend. Without one the panel shows
    /// Bluetooth as unavailable.
    pub fn with_bluetooth(mut self, bluetooth: Box<dyn Bluetooth>) -> App {
        self.bluetooth = bluetooth;
        self.follow();
        self
    }

    /// Gives the app a clock. Without one no time is shown, and Settings has
    /// no Date & Time.
    pub fn with_clock(mut self, clock: Box<dyn Clock>) -> App {
        self.clock = Some(clock);
        self.follow();
        self
    }

    /// Gives the app Wi-Fi. Without it Settings has no Wi-Fi.
    pub fn with_wifi(mut self, wifi: Box<dyn Wifi>) -> App {
        self.wifi = Some(wifi);
        self.follow();
        self
    }

    /// Gives the app a way to newer versions of DACOS. Without it Settings
    /// has no Software Update.
    pub fn with_updates(mut self, updates: Box<dyn Updates>) -> App {
        self.updates = Some(updates);
        self.follow();
        self
    }

    /// Tells the app where music that comes while DACOS runs is to be had.
    pub fn with_arrivals(mut self, arrivals: Box<dyn Arrivals>) -> App {
        self.arrivals = Some(arrivals);
        self
    }

    /// Music has come and is to be taken in.
    pub fn has_arrivals(&self) -> bool {
        self.arrived.is_some()
    }

    /// Has the card looked through for songs, if that is not going on.
    fn look_through_card(&mut self) {
        if let Some(arrivals) = self.arrivals.as_mut().filter(|_| !self.looking) {
            arrivals.look();
            self.looking = true;
            self.live_version = self.live_version.wrapping_add(1);
            self.remake_live();
        }
    }

    fn look_for_arrivals(&mut self) {
        // Asked before the songs, which come before it: whoever reads of them
        // finds them.
        let looked = self.arrivals.as_mut().and_then(|a| a.looked());
        if let Some(looked) = looked {
            let (title, text) = match looked {
                Looked::Found(found) => found.says(),
                Looked::Unreadable => (
                    "Scan Failed".to_string(),
                    "The card can't be read".to_string(),
                ),
                Looked::Locked => (
                    "Scan Failed".to_string(),
                    "Can't save to the card".to_string(),
                ),
            };
            let done = matches!(looked, Looked::Found(_));
            self.told = Some((About::Looked(done), Message { title, text }));
            self.looking = false;
            self.live_version = self.live_version.wrapping_add(1);
            self.remake_live();
        }
        while let Some(mut new) = self.arrivals.as_mut().and_then(|a| a.take()) {
            // Each holds the whole library, so only the last one counts.
            if let Some(before) = self.arrived.take() {
                new.albums.extend(before.albums);
                new.mixes = new.mixes.max(before.mixes);
            }
            self.arrived = Some(new);
        }
    }

    /// Takes in the music that has come, if any has, and makes the open lists
    /// again with it. The focus stays on what it was on. Returns the albums
    /// that have new songs.
    ///
    /// Rows move, so whoever shows them calls this when nothing on screen is
    /// moving and no finger is on it. `tops` says for every page of the stack
    /// which row is the first to be seen, and is told where that row is now.
    pub fn take_in(&mut self, tops: &mut [usize]) -> Option<Vec<AlbumId>> {
        let arrival = self.arrived.take()?;
        let new_day = arrival.mixes == Mixes::NewDay;
        // What plays goes on, as a queue of a mix that is no more.
        if arrival.mixes != Mixes::Same
            && let Some(slot) = self.queue_mix.take()
        {
            self.old_mix = self.catalog.mix(slot).map(|mix| mix.title.clone());
        }
        if new_day {
            self.taste.new_day();
        }
        self.catalog = arrival.catalog;
        self.taste.follow(&self.catalog);
        if self.search.is_some() {
            self.search = Some(Search::new(&self.catalog));
            self.look_up();
        }
        for level in 0..self.stack.len() {
            let mut page = match self.stack[level].list() {
                Some(ListPage {
                    target: Some(Target::Mix(slot)),
                    ..
                }) if self.catalog.mix(*slot).is_none() => {
                    // There is none in its place today. The songs that were
                    // being looked at stay, as songs of no mix.
                    if let Some(list) = self.stack[level].list_mut() {
                        list.mix = None;
                        list.from = PlayedFrom::Library;
                        tone_rows(&self.taste, &self.catalog, list);
                    }
                    continue;
                }
                Some(ListPage {
                    target: Some(target),
                    ..
                }) => self.list_for(*target),
                // A song that was liked, or is in the queue, may be back.
                Some(ListPage {
                    live: Some(live @ (Live::Liked | Live::Queue | Live::Found(_))),
                    ..
                }) => self.live_page(live.clone()),
                Some(ListPage { live: None, .. }) if level == 0 && arrival.mixes != Mixes::Same => {
                    self.home()
                }
                _ => {
                    // The menu of a song in a mix.
                    if new_day && let Some(list) = self.stack[level].list_mut() {
                        let old = |a: &Action| matches!(a, Action::Say(_, Said::NotForMix(_)));
                        list.rows.retain(|row| !old(&row.action));
                        list.focus = list.focus.min(list.rows.len().saturating_sub(1));
                    }
                    continue;
                }
            };
            let Some(list) = self.stack[level].list_mut() else {
                continue;
            };
            if page.title.is_empty() {
                // The last of its songs has gone from the card.
                page.title = std::mem::take(&mut list.title);
            }
            page.focus = row_now(&list.rows, list.focus, &page.rows);
            if let Some(top) = tops.get_mut(level) {
                *top = row_now(&list.rows, *top, &page.rows);
            }
            *list = page;
        }
        Some(arrival.albums)
    }

    /// The screens on the stack, Home first.
    pub fn pages(&self) -> &[Page] {
        &self.stack
    }

    /// How the versions stand, if they can be changed.
    pub fn updates(&self) -> Option<&updates::State> {
        self.updates_seen.as_ref()
    }

    /// Only whoever draws a text knows how wide it is.
    pub fn set_wrap(&mut self, wrap: impl Fn(&str) -> Vec<String> + 'static) {
        self.wrap = Box::new(wrap);
    }

    /// Looks for a newer version if it is time: once a day, with a network
    /// and a clock that is right, which a secure connection needs.
    fn look_for_updates(&mut self) {
        let on_its_page = self.on_updates();
        let (Some(updates), Some(clock)) = (&mut self.updates, &self.clock_seen) else {
            return;
        };
        let state = updates.state();
        if on_its_page && state.news.is_none() && state.untold {
            // It is there to be read.
            updates.told();
            return;
        }
        let online = self
            .wifi_seen
            .as_ref()
            .is_some_and(|w| w.connected().is_some());
        let resting = !matches!(state.stage, Stage::Looking | Stage::Downloading(_));
        if !(state.by_itself && resting && online && clock.is_set()) || self.set_up.is_some() {
            return;
        }
        // A clock that was put back does not stop it for good.
        let now = clock.utc;
        let due = |at: Option<u32>, every| at.is_none_or(|at| now.abs_diff(at) >= every);
        if due(state.looked, updates::LOOK_EVERY_S) && due(self.looked_s, updates::LOOK_AGAIN_S) {
            self.looked_s = Some(now);
            updates.look(false);
        }
    }

    fn on_updates(&self) -> bool {
        let live = self.page().list().and_then(|list| list.live.as_ref());
        matches!(live, Some(Live::Updates | Live::Notes(_)))
    }

    /// Something to be said in passing, until
    /// [`message_shown`](Self::message_shown). Only over a list: never over
    /// a song's controls, a password or the set-up.
    pub fn message(&self) -> Option<Message> {
        let free = matches!(self.page(), Page::List(_))
            && self.screen_on
            && !self.setting_up()
            && self.explained().is_none();
        if !free {
            return None;
        }
        let told = self.told.as_ref().map(|(_, message)| message.clone());
        told.or_else(|| self.card_message())
            .or_else(|| self.update_message())
            .or_else(|| self.songs_message())
    }

    /// What the message is, for the picture beside it.
    pub fn message_mark(&self) -> Mark {
        match self.told {
            Some((About::Done | About::Looked(true), _)) => Mark::Done,
            Some((About::Looked(false), _)) => Mark::Failed,
            _ => Mark::Came,
        }
    }

    /// There is something to say about what was just asked for: it does not
    /// wait for the message before it to go.
    pub fn answers(&self) -> bool {
        self.told.is_some()
    }

    fn songs_message(&self) -> Option<Message> {
        let (n, last) = self.songs_came().filter(|_| !self.on_add_music())?;
        Some(match n {
            1 => Message {
                title: "Song Added".to_string(),
                text: last.to_string(),
            },
            n => Message {
                title: format!("{n} Songs Added"),
                text: "They are in your library".to_string(),
            },
        })
    }

    fn update_message(&self) -> Option<Message> {
        let state = self.updates_seen.as_ref()?;
        let version = number(&state.version);
        let (title, text) = match (&state.news, &state.offer) {
            (Some(News::Installed), _) => (
                format!("DACOS is now {version}"),
                "The update is installed".to_string(),
            ),
            (Some(News::WentBack(other)), _) => (
                format!("Back on DACOS {version}"),
                format!("{other} didn't work"),
            ),
            _ if self.on_updates() => return None,
            (None, Some(offer)) if state.untold => (
                "Software Update".to_string(),
                format!("DACOS {} is available", offer.version),
            ),
            (None, Some(offer)) if self.fetched && state.stage == Stage::Ready => (
                "Software Update".to_string(),
                format!("DACOS {} is ready", offer.version),
            ),
            _ => return None,
        };
        Some(Message { title, text })
    }

    /// The message is on screen, and is not shown again.
    pub fn message_shown(&mut self) {
        if let Some((about, _)) = self.told.take() {
            self.said = about;
            return;
        }
        if std::mem::take(&mut self.card_untold) {
            self.said = About::Card;
            return;
        }
        self.said = About::Updates;
        if self.update_message().is_none() {
            self.said = About::Songs;
            if let Some(add) = &mut self.add_music {
                add.told();
            }
            self.follow();
            return;
        }
        let Some(updates) = &mut self.updates else {
            return;
        };
        let state = updates.state();
        if state.news.is_some() || state.untold {
            updates.told();
        } else {
            self.fetched = false;
        }
        self.follow();
    }

    /// Opens what the last message was about: Software Update, or the songs.
    pub fn open_message(&mut self) -> Effect {
        match self.said {
            About::Queue => self.open_now_playing(),
            About::Card | About::Done | About::Looked(_) => Effect::None,
            About::Songs => {
                let songs = self.list_for(Target::Songs);
                if self.page().list().and_then(|l| l.target) == songs.target {
                    return Effect::None;
                }
                self.stack.push(Page::List(songs));
                Effect::Pushed
            }
            About::Updates if self.updates.is_none() || self.on_updates() => Effect::None,
            About::Updates => self.open_live(Live::Updates),
        }
    }

    /// The pages changed without anybody asking for it (somebody signed in
    /// with the phone): what whoever shows them has to do about it. Said
    /// once.
    pub fn moved(&mut self) -> Effect {
        std::mem::replace(&mut self.moved, Effect::None)
    }

    fn ask_updates(&mut self, asked: Update) -> Effect {
        let (Some(updates), Some(state)) = (&mut self.updates, &self.updates_seen) else {
            return Effect::None;
        };
        let mut changes = false;
        match asked {
            Update::Look => updates.look(true),
            Update::Download => updates.download(),
            Update::Stop => updates.stop(),
            Update::ByItself => updates.look_by_itself(!state.by_itself),
            Update::Notes => {
                let notes = state.offer.iter().flat_map(|offer| &offer.notes);
                let lines = notes.flat_map(|line| (self.wrap)(line)).collect();
                return self.open_live(Live::Notes(lines));
            }
            Update::Install => changes = updates.install(),
            Update::GoBack => changes = updates.go_back(),
        }
        if changes {
            self.ending = Some(Ending::Change);
        }
        self.follow();
        Effect::Changed
    }

    /// Starts with the first-time set-up, over Home: a network, which can be
    /// passed by, the time zone, and the clock if no network sets it. `done`
    /// is called at its end. Comes after the other `with_` calls, whose parts
    /// it asks about.
    pub fn with_set_up(mut self, done: Box<dyn FnOnce()>) -> App {
        self.set_up = Some(done);
        if let Some(wifi) = &mut self.wifi {
            // Nobody comes here to be asked to switch it on.
            if wifi.state().power == Power::Off {
                wifi.set_power(true);
            }
            self.follow();
            self.open_live(Live::Welcome);
        } else if self.clock.is_some() {
            self.open_live(Live::Regions);
        } else {
            self.finish_set_up();
        }
        self
    }

    /// The first-time set-up is on screen.
    pub fn setting_up(&self) -> bool {
        self.set_up.is_some()
    }

    /// There is a screen under this one to go back to.
    pub fn can_go_back(&self) -> bool {
        self.stack.len() > if self.setting_up() { 2 } else { 1 }
    }

    /// From one step of the set-up to the next.
    fn next_step(&mut self) -> Effect {
        let wifi = self.wifi_seen.as_ref();
        let network = wifi.is_some_and(|wifi| {
            use wifi::Link;
            let joining = |n: &wifi::Network| matches!(n.link, Link::Connected | Link::Connecting);
            wifi.networks.iter().any(joining)
        });
        let on = self.page().list().and_then(|list| list.live.clone());
        match on {
            Some(Live::Welcome) if self.clock.is_some() => {
                if !network && let Some(wifi) = &mut self.wifi {
                    wifi.set_power(false);
                    self.follow();
                }
                self.open_live(Live::Regions)
            }
            // A network sets the clock. Without one it is set by hand, if it
            // is not right already.
            Some(Live::Places(_))
                if !network && self.clock_seen.as_ref().is_some_and(|c| !c.is_set()) =>
            {
                self.open_live(Live::Clock)
            }
            _ => self.finish_set_up(),
        }
    }

    fn finish_set_up(&mut self) -> Effect {
        if let Some(done) = self.set_up.take() {
            done();
        }
        self.stack.truncate(1);
        Effect::Popped
    }

    /// How Wi-Fi stands, if there is any.
    pub fn wifi(&self) -> Option<&wifi::State> {
        self.wifi_seen.as_ref()
    }

    /// How the clock stands, if there is one.
    pub fn clock(&self) -> Option<&clock::State> {
        self.clock_seen.as_ref()
    }

    /// Tells the app which build it is, for Settings to say.
    /// About says how much room the card has. It is asked when the page is
    /// opened, and not again while it is.
    pub fn with_space(mut self, space: Box<dyn Fn() -> Option<Space>>) -> App {
        self.space = Some(space);
        self
    }

    pub fn with_version(mut self, version: &str) -> App {
        self.version = version.to_string();
        self
    }

    /// The screen goes off by itself after `after_s` seconds without a press
    /// or a touch, or never. Another time can be chosen in Settings, and
    /// `keep` is told of it. Without this it stays on.
    pub fn with_screen_off_after(
        mut self,
        after_s: Option<u32>,
        keep: Box<dyn Fn(Option<u32>)>,
    ) -> App {
        self.timeout = Some(Timeout { after_s, keep });
        self
    }

    /// Settings offers to choose how long the player can be left alone before
    /// it turns itself off, or never, and `keep` is told what was chosen.
    /// Without this it is [`REST_S`].
    pub fn with_power_off_after(
        mut self,
        after_s: Option<u32>,
        keep: Box<dyn Fn(Option<u32>)>,
    ) -> App {
        self.power_off = Some(Chosen { now: after_s, keep });
        self
    }

    /// Settings offers to choose which keys work while the screen is off, and
    /// `keep` is told what was chosen. Without this all of them do.
    pub fn with_dark_buttons(mut self, chosen: DarkButtons, keep: Box<dyn Fn(DarkButtons)>) -> App {
        self.dark_buttons = Some(Chosen { now: chosen, keep });
        self
    }

    /// Whether a key is to do anything now. One that is not counts as nobody
    /// having touched the player: it may be in a pocket.
    pub fn lets(&self, button: Button, press: Press) -> bool {
        let chosen = self.dark_buttons.as_ref();
        self.screen_on || chosen.is_none_or(|chosen| chosen.now.lets(button, press))
    }

    /// Settings offers to choose what Play does when it is pressed twice, and
    /// `keep` is told what was chosen. Without this it is two presses.
    pub fn with_double_press(mut self, chosen: DoublePress, keep: Box<dyn Fn(DoublePress)>) -> App {
        self.double_press = Some(Chosen { now: chosen, keep });
        self
    }

    /// What a key asks for, in this order. If pressing Play twice means
    /// something, a first press asks for nothing yet: see
    /// [`play_is_due`](Self::play_is_due).
    pub fn key(&mut self, button: Button, press: Press) -> [Option<Command>; 2] {
        let waited = self.play_waits.take().is_some();
        let twice = self.double_press.as_ref().and_then(|c| c.now.command());
        if let (Button::Play, Press::Short, Some(twice)) = (button, press, twice) {
            if waited {
                return [Some(twice), None];
            }
            self.play_waits = Some(DOUBLE_PRESS_MS);
            return [None, None];
        }
        // Another key: the press before it was a single one.
        [
            waited.then_some(Command::PlayPause),
            input::map(button, press, self.context()),
        ]
    }

    /// Play was pressed once and not again. Said once; whoever passes the
    /// keys on then does what a single press does.
    pub fn play_is_due(&mut self) -> bool {
        self.play_waits.take_if(|left| *left == 0).is_some()
    }

    /// Settings offers to choose how much new music the mixes have, and `keep`
    /// is told what was chosen. Other mixes come as an [`Arrival`].
    pub fn with_adventurousness(
        mut self,
        chosen: Adventurousness,
        keep: Box<dyn Fn(Adventurousness)>,
    ) -> App {
        self.how_new = Some(HowNew { chosen, keep });
        self
    }

    /// Settings offers to choose the DAC's filter, and `keep` is told what was
    /// chosen, to give it to the DAC.
    pub fn with_dac_filter(mut self, chosen: DacFilter, keep: Box<dyn Fn(DacFilter)>) -> App {
        self.filter = Some(Filtered { chosen, keep });
        self
    }

    /// Settings offers to limit the volume, and `keep` is told what was
    /// chosen. The player is held to `most` from now on.
    pub fn with_volume_limit(mut self, most: u8, keep: Box<dyn Fn(u8)>) -> App {
        let most = most.min(100);
        self.player.limit_volume(most);
        self.volume_limit = Some(Limited { most, keep });
        self
    }

    /// Settings offers to choose how loud the player is when it is turned on,
    /// and `keep` is told what was chosen. Nothing changes before that.
    pub fn with_start_volume(mut self, at: Option<u8>, keep: Box<dyn Fn(Option<u8>)>) -> App {
        self.start_volume = Some(Started { at, keep });
        self
    }

    /// Settings offers a balance between left and right, which is `at` now,
    /// and `keep` is told what was chosen.
    pub fn with_balance(mut self, at: Balance, keep: Box<dyn Fn(Balance)>) -> App {
        self.balance = Some(Balanced { at, told: at, keep });
        self
    }

    /// Where the balance is.
    pub fn balance(&self) -> Balance {
        self.balance.as_ref().map_or(Balance::default(), |b| b.at)
    }

    /// The balance is here now: a finger is on its slider. It is heard at
    /// once, and kept when the finger is lifted ([`App::keep_balance`]).
    pub fn set_balance(&mut self, at: Balance) -> Effect {
        match &mut self.balance {
            Some(balance) if balance.at != at => balance.at = at,
            _ => return Effect::None,
        }
        self.player.set_balance(at);
        self.remake(Live::Balance, 0)
    }

    /// Has the balance kept, if it is another than was kept last.
    pub fn keep_balance(&mut self) {
        if let Some(balance) = &mut self.balance
            && balance.told != balance.at
        {
            balance.told = balance.at;
            (balance.keep)(balance.at);
        }
    }

    /// The loudest it can be set to, 0..=100.
    pub fn loudest(&self) -> u8 {
        self.volume_limit.as_ref().map_or(100, |limit| limit.most)
    }

    /// Settings offers to have the DAC work without oversampling, and `keep`
    /// is told what was chosen.
    pub fn with_nos(mut self, on: bool, keep: Box<dyn Fn(bool)>) -> App {
        self.nos = Some(Switched { on, keep });
        self
    }

    /// Settings offers the equaliser, which is `now` as it was kept, and
    /// `keep` is told of a change. The player already does as it says.
    pub fn with_equalizer(mut self, now: Equalizer, keep: Box<dyn Fn(&Equalizer)>) -> App {
        self.equalizer = Some(Equalized {
            now,
            changed: false,
            keep,
        });
        self
    }

    pub fn equalizer(&self) -> Option<&Equalizer> {
        self.equalizer.as_ref().map(|equalized| &equalized.now)
    }

    /// Whether anything is being done to the sound by it.
    pub fn is_equalized(&self) -> bool {
        self.equalizer().is_some_and(|now| now.curve().is_some())
    }

    /// A finger is on a band's slider: heard at once, and kept when it is
    /// lifted ([`App::keep_bands`]).
    pub fn set_band(&mut self, band: usize, level: i8) -> Effect {
        self.change_curve(|curve| curve.set(band, level))
    }

    /// Has the equaliser kept, if it is another than was kept last.
    pub fn keep_bands(&mut self) {
        if let Some(equalized) = &mut self.equalizer {
            equalized.keep();
        }
    }

    fn change_curve(&mut self, change: impl FnOnce(&mut Curve) -> bool) -> Effect {
        let Some(equalized) = &mut self.equalizer else {
            return Effect::None;
        };
        if !equalized.now.change(change) {
            return Effect::None;
        }
        equalized.changed = true;
        self.player.set_equalizer(equalized.now.curve());
        Effect::Changed
    }

    /// Changes the presets themselves, at once and for good. Returns false
    /// if there was nothing to change.
    fn change_presets(&mut self, change: impl FnOnce(&mut Equalizer) -> bool) -> bool {
        let Some(equalized) = &mut self.equalizer else {
            return false;
        };
        if !change(&mut equalized.now) {
            return false;
        }
        equalized.changed = true;
        equalized.keep();
        self.player.set_equalizer(equalized.now.curve());
        self.remake_live();
        self.live_version = self.live_version.wrapping_add(1);
        true
    }

    /// A name was typed for a preset: a new one, which opens, or the one
    /// that is on.
    fn name_preset(&mut self, new: bool, name: &str) -> Effect {
        let named = self.change_presets(|presets| {
            if new {
                presets.add(name)
            } else {
                presets.rename(name)
            }
        });
        if !named {
            if let Some(Page::Keyboard(keyboard)) = self.stack.last_mut() {
                let empty = keyboard.text().trim().is_empty();
                keyboard.note = if empty {
                    "A name needs a letter"
                } else {
                    "That name is taken"
                }
                .to_string();
            }
            return Effect::Changed;
        }
        if !new {
            return self.back();
        }
        self.stack.pop();
        self.open_live(Live::Bands)
    }

    /// Settings offers to play both sides together, and `keep` is told of
    /// a change. The player already does as `on` says.
    pub fn with_mono(mut self, on: bool, keep: Box<dyn Fn(bool)>) -> App {
        self.mono = Some(Switched { on, keep });
        self
    }

    /// Settings offers to fade songs into each other, and `keep` is told what
    /// was chosen. The player already does it for so many `seconds`.
    pub fn with_crossfade(mut self, seconds: u8, keep: Box<dyn Fn(u8)>) -> App {
        self.crossfade = Some(Crossfaded { seconds, keep });
        self
    }

    /// Settings offers to go on with the next album when one has ended, and
    /// `keep` is told what was chosen. Without this the music stops there.
    pub fn with_next_album(mut self, on: bool, keep: Box<dyn Fn(bool)>) -> App {
        self.next_album = Some(Switched { on, keep });
        self
    }

    /// Puts the next album into the queue once the last song of one is on:
    /// from there it is the same queue, so that nothing is between them, and
    /// Next goes there too.
    fn go_on_after_album(&mut self, elapsed_ms: u32) {
        let state = self.player.state();
        if self.mode_seen.0 != state.mode {
            self.mode_seen = (state.mode, MODE_SETTLES_MS);
            return;
        }
        self.mode_seen.1 = self.mode_seen.1.saturating_sub(elapsed_ms);
        let ended = !state.playing && state.position_ms >= state.duration_ms;
        if !self.next_album.as_ref().is_some_and(|next| next.on)
            || self.player.playing_from() != PlayedFrom::Album
            || state.mode != PlayMode::InOrder
            || self.mode_seen.1 > 0
            || state.queue_index + state.up_next + 1 != state.queue_len
            || ended
        {
            return;
        }
        // One that was put in by hand is not of the album.
        let last = state.queue_index.checked_sub(state.from_up_next.into());
        let song = last.and_then(|at| self.player.queued(at));
        let Some(song) = song.and_then(|song| self.catalog.track(song)) else {
            return;
        };
        let mut album = song.album;
        while let Some(next) = self.catalog.album_after(album) {
            album = next;
            let songs = self.catalog.tracks_on(album).map(|t| t.id);
            let songs = songs.filter(|&t| !self.taste.bars(&self.catalog, t, None));
            let songs = self.catalog.queue_of(&songs.collect::<Vec<_>>());
            if !songs.is_empty() {
                self.change_queue(Edit::Extend(songs));
                return;
            }
        }
    }

    /// Takes the next album out of the queue again, if it has not been
    /// reached. With `one` the albums before the one that is on go too: what
    /// is shuffled or looped is one album.
    fn take_next_album_out(&mut self, one: bool) {
        if self.player.playing_from() != PlayedFrom::Album {
            return;
        }
        for _ in 0..if one { 2 } else { 1 } {
            let state = self.player.state();
            let on = state.queue_index;
            let by_hand = on + usize::from(!state.from_up_next)..=on + state.up_next;
            let started: Vec<_> = (0..state.queue_len)
                .filter(|at| !by_hand.contains(at))
                .filter_map(|at| Some((at, self.catalog.track(self.player.queued(at)?)?.album)))
                .collect();
            let Some(&(_, last)) = started.last() else {
                return;
            };
            let of_it = started.iter().rev().take_while(|song| song.1 == last);
            let (before, album) = started.split_at(started.len() - of_it.count());
            // One song that was moved there by hand is no album.
            if before.is_empty() || album.len() * 2 <= self.catalog.tracks_on(last).count() {
                return;
            }
            let out = match album[0].0 > on {
                true => album,
                false if one => before,
                false => return,
            };
            for &(at, _) in out.iter().rev() {
                self.change_queue(Edit::Remove(at));
            }
        }
    }

    /// Settings offers to leave the song on a screen that goes off, and `keep`
    /// is told what was chosen. Without this it goes dark.
    pub fn with_song_staying(mut self, on: bool, keep: Box<dyn Fn(bool)>) -> App {
        self.song_stays = Some(SongStays { on, keep });
        self
    }

    /// Settings offers to leave the figure out of the battery, and `keep` is
    /// told what was chosen. The renderer asks [`App::battery_percentage`].
    pub fn with_battery_percentage(mut self, now: bool, keep: Box<dyn Fn(bool)>) -> App {
        self.battery_percentage = Some(Chosen { now, keep });
        self
    }

    /// Date & Time offers to count the hours to 12 or to 24, and `keep` is
    /// told what was chosen. Without this they are counted to 24.
    pub fn with_hours(mut self, now: Hours, keep: Box<dyn Fn(Hours)>) -> App {
        self.hours = Some(Chosen { now, keep });
        self
    }

    pub fn hours(&self) -> Hours {
        self.hours.as_ref().map_or(Hours::default(), |h| h.now)
    }

    pub fn battery_percentage(&self) -> bool {
        self.battery_percentage.as_ref().is_none_or(|b| b.now)
    }

    /// Settings offers to stop charging at 80%, which `charger` does, and
    /// `keep` is told what was chosen. `habit` is when the listener listens.
    pub fn with_charge_limit(
        mut self,
        now: ChargeLimit,
        habit: Habit,
        charger: Box<dyn Charger>,
        keep: Box<dyn Fn(ChargeLimit)>,
    ) -> App {
        self.charging = Some(Charging::new(now, habit, charger, keep));
        self.tend_charging();
        self
    }

    /// Settings, and the menu of the song that is on, offer to stop the
    /// music after a time.
    pub fn with_sleep_timer(mut self) -> App {
        self.sleeps = true;
        self
    }

    /// Settings offers to put every choice back to how it was at first.
    pub fn with_reset(mut self) -> App {
        self.resets = true;
        self
    }

    /// Every choice made in Settings is as it was at first, and kept so.
    /// What the listener made or put in stays: their presets, which are only
    /// turned off, the networks and devices, the clock and all that is known
    /// of their listening. A setting that is new belongs here too.
    fn reset(&mut self) {
        // The sound.
        self.change_presets(|presets| presets.choose(None));
        if let Some(limit) = self.volume_limit.as_mut().filter(|l| l.most != 100) {
            limit.most = 100;
            self.player.limit_volume(100);
            (limit.keep)(100);
        }
        if let Some(start) = self.start_volume.as_mut().filter(|s| s.at.is_some()) {
            start.at = None;
            (start.keep)(None);
        }
        if let Some(balance) = &mut self.balance {
            balance.at = Balance::default();
            self.player.set_balance(balance.at);
        }
        self.keep_balance();
        if let Some(mono) = self.mono.as_mut().filter(|mono| mono.on) {
            mono.turn();
            self.player.set_mono(false);
        }
        if let Some(fade) = self.crossfade.as_mut().filter(|fade| fade.seconds != 0) {
            fade.seconds = 0;
            self.player.set_crossfade(0);
            (fade.keep)(0);
        }
        if let Some(next) = self.next_album.as_mut().filter(|next| next.on) {
            next.turn();
            self.take_next_album_out(false);
        }
        let filter = DacFilter::default();
        if let Some(chosen) = self.filter.as_mut().filter(|f| f.chosen != filter) {
            chosen.chosen = filter;
            (chosen.keep)(filter);
        }
        if let Some(nos) = self.nos.as_mut().filter(|nos| nos.on) {
            nos.turn();
        }
        // The mixes. They are made again only if this was another.
        let usual = Adventurousness::default();
        if let Some(how_new) = self.how_new.as_mut().filter(|h| h.chosen != usual) {
            how_new.chosen = usual;
            (how_new.keep)(usual);
        }
        // The screen.
        let dark = Some(DARK_S);
        if let Some(timeout) = self.timeout.as_mut().filter(|t| t.after_s != dark) {
            timeout.after_s = dark;
            (timeout.keep)(dark);
        }
        if let Some(stays) = self.song_stays.as_mut().filter(|stays| stays.on) {
            stays.on = false;
            (stays.keep)(false);
        }
        Chosen::choose(&mut self.text_size, TextSize::default());
        Chosen::choose(&mut self.accent, Accent::default());
        Chosen::choose(&mut self.battery_percentage, true);
        Chosen::choose(&mut self.hours, Hours::default());
        // The keys and the battery.
        Chosen::choose(&mut self.dark_buttons, DarkButtons::default());
        Chosen::choose(&mut self.double_press, DoublePress::default());
        Chosen::choose(&mut self.power_off, Some(REST_S));
        self.sleep_after(SleepAfter::Never);
        self.sleep_seen = self.sleep_says();
        let off = ChargeLimit::Off;
        if let Some(charging) = self.charging.as_mut().filter(|c| c.limit != off) {
            charging.limit = off;
            (charging.keep)(off);
        }
        self.tend_charging();
        self.live_version = self.live_version.wrapping_add(1);
        self.remake_live();
        let said = Message {
            title: "Settings Reset".to_string(),
            text: "Back to how they began".to_string(),
        };
        self.told = Some((About::Done, said));
    }

    /// When the music is to stop by itself, as it was chosen.
    pub fn sleeps_after(&self) -> SleepAfter {
        match self.sleep {
            Some(timer) => SleepAfter::Minutes(timer.minutes),
            None if self.player.state().stops_after_song => SleepAfter::Song,
            None => SleepAfter::Never,
        }
    }

    /// What is left of that, beside its name.
    fn sleep_says(&self) -> String {
        match (self.sleep, self.sleeps_after()) {
            (Some(timer), _) => format!("{} min", timer.left_ms.div_ceil(60_000).max(1)),
            (None, SleepAfter::Song) => "End of Song".to_string(),
            (None, _) => "Off".to_string(),
        }
    }

    fn sleep_row(&self) -> Row {
        let mut r = plain("Sleep Timer", Action::OpenLive(Live::SleepTimer));
        r.value = self.sleep_says();
        r.explained = Some(Explained::SleepTimer);
        r.chevron = true;
        r
    }

    /// Another choice, also the same again, begins anew.
    fn sleep_after(&mut self, after: SleepAfter) {
        if self.sleep.take().is_some_and(|timer| timer.fades) {
            self.player.fade_out(None);
        }
        self.player.stop_after_song(after == SleepAfter::Song);
        if let SleepAfter::Minutes(minutes) = after {
            self.sleep = Some(SleepTimer {
                minutes,
                left_ms: minutes * 60_000,
                fades: false,
            });
        }
    }

    fn tend_sleep(&mut self, elapsed_ms: u32) {
        let state = self.player.state();
        if state.stops_after_song && self.paused_ms >= REST_S * 1000 {
            // Whoever plays a song tomorrow does not mean this one's end.
            self.player.stop_after_song(false);
        }
        let Some(timer) = &mut self.sleep else {
            return;
        };
        let before = timer.left_ms;
        timer.left_ms = before.saturating_sub(elapsed_ms);
        if timer.left_ms > SLEEP_FADE_MS {
            return;
        }
        if state.playing && !timer.fades {
            timer.fades = true;
            self.player.fade_out(Some(timer.left_ms.max(1_000)));
        } else if !state.playing {
            // It is quiet, by this or by hand.
            self.sleep = None;
        }
    }

    /// Lets the battery charge or not, by how full it is now.
    fn tend_charging(&mut self) {
        let clock = self.clock.as_ref().map(|clock| clock.state());
        let charge = self.battery.as_ref().and_then(|battery| battery.charge());
        if let (Some(charging), Some(charge)) = (&mut self.charging, charge) {
            charging.look(charge.percent, charge.plugged, clock.as_ref());
        }
    }

    /// Settings offers other sizes of text, and `keep` is told what was
    /// chosen. The renderer asks [`App::text_size`].
    pub fn with_text_size(mut self, now: TextSize, keep: Box<dyn Fn(TextSize)>) -> App {
        self.text_size = Some(Chosen { now, keep });
        self
    }

    pub fn text_size(&self) -> TextSize {
        self.text_size
            .as_ref()
            .map_or_else(Default::default, |t| t.now)
    }

    /// Settings offers other accent colours, and `keep` is told what was
    /// chosen. The renderer asks [`App::accent`].
    pub fn with_accent(mut self, now: Accent, keep: Box<dyn Fn(Accent)>) -> App {
        self.accent = Some(Chosen { now, keep });
        self
    }

    pub fn accent(&self) -> Accent {
        self.accent
            .as_ref()
            .map_or_else(Default::default, |a| a.now)
    }

    /// The song that stays on the screen is this bright there, and `keep` is
    /// told where a finger leaves it. Without this it starts at the least.
    pub fn with_song_light(mut self, level: u8, keep: Box<dyn Fn(u8)>) -> App {
        let level = level.min(100);
        self.song_light = SongLight {
            level,
            kept: level,
            keep,
        };
        self
    }

    /// How bright the screen is to be with only the song on it, 0..=100. It
    /// is a level of its own: [`Self::light`] is that of a screen in use.
    pub fn song_light(&self) -> u8 {
        self.song_light.level
    }

    pub fn set_song_light(&mut self, level: u8) {
        self.song_light.level = level.min(100);
    }

    /// The finger is off it: where it is now is kept, if that is new.
    pub fn keep_song_light(&mut self) {
        let light = &mut self.song_light;
        if light.level != light.kept {
            light.kept = light.level;
            (light.keep)(light.level);
        }
    }

    /// The song to leave on the screen although it is off, by itself or by
    /// the Power key: the one that plays, if that was asked for in Settings.
    pub fn staying_song(&self) -> Option<TrackId> {
        self.song_to_stay().filter(|_| !self.screen_on)
    }

    /// The song that would be left on the screen if it went off now.
    fn song_to_stay(&self) -> Option<TrackId> {
        let wanted = self.song_stays.as_ref().is_some_and(|s| s.on);
        let plays = self.player.state().playing || self.paused_ms < BETWEEN_SONGS_MS;
        self.player.state().track.filter(|_| wanted && plays)
    }

    /// The status bar shows this battery. The player turns itself off before
    /// it is empty, and when it has been paused and left alone for long,
    /// unless the cable is in.
    pub fn with_battery(mut self, gauge: Box<dyn Gauge>) -> App {
        self.battery = Some(Battery::new(gauge));
        self
    }

    /// `worn` says when DACOS had better be started again. It is, once the
    /// screen has been dark for a while and nothing is going on.
    pub fn with_new_start(mut self, worn: Box<dyn Fn() -> bool>) -> App {
        self.worn = Some(worn);
        self
    }

    /// Ends for a new start if there is to be one and nobody would notice:
    /// not while there is music, nor headphones that would lose their line,
    /// nor something on its way from the network.
    fn look_for_new_start(&mut self) {
        let quiet = !self.screen_on
            && !self.player.state().playing
            && self.idle_ms >= QUIET_MS
            && self.paused_ms >= QUIET_MS
            && self.bluetooth.state().connected().is_none()
            && !self.is_fetching()
            && !self.looking
            && !self
                .updates
                .as_ref()
                .is_some_and(|u| matches!(u.state().stage, updates::Stage::Downloading(_)));
        if quiet && self.worn.as_ref().is_some_and(|worn| worn()) {
            self.ending.get_or_insert(Ending::Again);
        }
    }

    /// `stuck` says when nothing can be kept on the card, and nothing more is
    /// done about it.
    pub fn with_card(mut self, stuck: Box<dyn Fn() -> bool>) -> App {
        self.card = Some(stuck);
        self
    }

    /// Said once each time it comes to that, and not when it is over.
    fn look_at_card(&mut self) {
        let stuck = self.card.as_ref().is_some_and(|stuck| stuck());
        if stuck != self.card_stuck {
            self.card_stuck = stuck;
            self.card_untold = stuck;
        }
    }

    fn card_message(&self) -> Option<Message> {
        self.card_untold.then(|| Message {
            title: "Can't Save to Card".to_string(),
            text: "Turn the player off and on".to_string(),
        })
    }

    /// The power menu offers to start the player's own system.
    pub fn with_stock(mut self) -> App {
        self.stock = true;
        self
    }

    pub fn charge(&self) -> Option<Charge> {
        self.battery.as_ref()?.charge()
    }

    /// A song is being downloaded.
    fn is_fetching(&self) -> bool {
        self.add_music.as_ref().is_some_and(|add| {
            let coming = |d: &Download| matches!(d.stage, add_music::Stage::Fetching(_));
            add.state().queue.iter().any(coming)
        })
    }

    fn tend_battery(&mut self, elapsed_ms: u32) {
        let busy = self.is_fetching() || self.looking;
        let Some(battery) = &mut self.battery else {
            return;
        };
        let read = battery.tick(elapsed_ms);
        let resting = !battery.plugged() && !self.player.state().playing && !busy;
        self.rest_ms = if resting {
            self.rest_ms.saturating_add(elapsed_ms)
        } else {
            0
        };
        let chosen = self.power_off.as_ref();
        let after_s = chosen.map_or(Some(REST_S), |chosen| chosen.now);
        let rested = after_s.is_some_and(|after_s| self.rest_ms >= after_s * 1000);
        if battery.is_empty() || rested {
            self.ending.get_or_insert(Ending::PowerOff);
        }
        if let Some(charging) = &mut self.charging
            && self.player.state().playing
        {
            let clock = self.clock.as_ref().map(|clock| clock.state());
            charging.plays(elapsed_ms, clock.as_ref());
        }
        if read {
            if self
                .page()
                .list()
                .is_some_and(|list| list.live == Some(Live::About))
            {
                self.remake_live();
                self.live_version = self.live_version.wrapping_add(1);
            }
            self.tend_charging();
        }
    }

    /// Somebody is there: the time until the screen goes off starts again.
    pub fn touched(&mut self) {
        self.idle_ms = 0;
        self.rest_ms = 0;
    }

    /// How long the screen is still on if nobody touches it.
    fn screen_left_ms(&self) -> Option<u32> {
        let after_s = self.timeout.as_ref()?.after_s?;
        let unhurried =
            self.setting_up() || matches!(self.page(), Page::Keyboard(_) | Page::Code(_));
        let after_s = after_s.max(if unhurried { UNHURRIED_S } else { 0 });
        self.screen_on
            .then(|| (after_s * 1000).saturating_sub(self.idle_ms))
    }

    /// Nobody has been there for long enough: the screen is to go off.
    pub fn screen_is_due_off(&self) -> bool {
        self.screen_left_ms() == Some(0)
    }

    /// It is about to, and the light is to be low meanwhile.
    pub fn dimmed(&self) -> bool {
        self.screen_left_ms().is_some_and(|ms| ms <= DIM_S * 1000)
    }

    /// How bright it is meanwhile. Not darker than the song that is about to
    /// stay on it, or the light would go down only to come up again.
    pub fn dimmed_light(&self) -> u8 {
        let light = self.light();
        let low = (light / DIM).max(LEAST_IN_USE);
        match self.song_to_stay() {
            Some(_) => low.max(self.song_light.level.min(light)),
            None => low,
        }
    }

    /// The listener wants the player off, or started again. Whoever runs the
    /// app looks at this and ends.
    pub fn ending(&self) -> Option<Ending> {
        self.ending
    }

    /// Asks whether to power off, over whatever is showing; with the screen
    /// off it comes on for it.
    fn open_power(&mut self) -> Effect {
        if matches!(self.page(), Page::Power(_)) {
            return Effect::None;
        }
        self.screen_on = true;
        let mut rows = vec![
            plain("Power Off", Action::End(Ending::PowerOff)),
            plain("Restart", Action::End(Ending::Restart)),
        ];
        if self.stock {
            rows.push(plain("Start TempoTec", Action::End(Ending::Stock)));
        }
        rows.push(plain("Cancel", Action::Cancel));
        self.stack.push(Page::Power(ListPage {
            title: String::new(),
            large_title: false,
            rows,
            focus: 0,
            mix: None,
            from: PlayedFrom::Library,
            text: false,
            live: None,
            target: None,
        }));
        Effect::Pushed
    }

    /// Makes the rows of a page of settings again after `row` was chosen.
    fn remake(&mut self, live: Live, row: usize) -> Effect {
        let mut page = self.live_page(live);
        page.focus = row;
        if let Some(list) = self.stack.last_mut().and_then(Page::list_mut) {
            *list = page;
        }
        // The page it was opened from may say what was chosen.
        self.remake_live();
        // Its rows have changed, as when a radio's do.
        self.live_version = self.live_version.wrapping_add(1);
        Effect::Changed
    }

    /// Tells the app how bright the screen already is.
    pub fn with_brightness(mut self, level: u8) -> App {
        self.brightness = level.min(100);
        self
    }

    /// Where the brightness bar is, 0..=100.
    pub fn brightness(&self) -> u8 {
        self.brightness
    }

    /// How bright the screen is to be while it is in use, 0..=100, on the
    /// same scale as [`Self::song_light`]. Whoever owns the light looks at
    /// this and follows.
    pub fn light(&self) -> u8 {
        light_for(self.brightness)
    }

    pub fn set_brightness(&mut self, level: u8) -> Effect {
        let level = level.min(100);
        if level == self.brightness {
            return Effect::None;
        }
        self.brightness = level;
        Effect::Changed
    }

    /// Sets the volume, 0..=100.
    pub fn set_volume(&mut self, level: u8) -> Effect {
        let most = self.loudest();
        self.changed(|p| p.set_volume(level.min(most)))
    }

    /// The radio and its devices, as they are now.
    pub fn bluetooth(&self) -> &bluetooth::State {
        self.bluetooth.state()
    }

    /// Goes up whenever [`bluetooth`](Self::bluetooth), [`wifi`](Self::wifi)
    /// or [`clock`](Self::clock) changes, so that a renderer can tell without
    /// keeping a copy of them.
    pub fn live_version(&self) -> u32 {
        self.live_version
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The screen on top of the stack.
    pub fn page(&self) -> &Page {
        self.stack.last().expect("the home page is never popped")
    }

    /// How many screens are on the stack; 1 means Home.
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn screen_on(&self) -> bool {
        self.screen_on
    }

    /// Which key mapping applies right now.
    pub fn context(&self) -> Context {
        if !self.screen_on {
            Context::ScreenOff
        } else {
            match self.page() {
                Page::List(_) => Context::List,
                Page::NowPlaying => Context::NowPlaying,
                // The panel is a list to the buttons: up, down, choose, back.
                Page::Controls(_) | Page::Power(_) | Page::Code(_) | Page::Bands(_) => {
                    Context::List
                }
                // So is the keyboard: from key to key, and press.
                Page::Keyboard(_) => Context::List,
            }
        }
    }

    pub fn player_state(&self) -> PlayerState {
        self.player.state()
    }

    pub fn now_playing(&self) -> Option<NowPlaying> {
        let state = self.player.state();
        let track = self.catalog.track(state.track?)?;
        let album = self.catalog.album(track.album)?;
        Some(NowPlaying {
            title: track.title.clone(),
            artist: self.catalog.artist_name(track.artist).to_string(),
            album: album.title.clone(),
            album_id: album.id,
            tint: album.tint,
            reason: self
                .queue_mix
                .and_then(|slot| self.catalog.mix(slot))
                .map_or(String::new(), |mix| mix.reason_for(track.id).to_string()),
            liked: self.taste.likes(track.id),
            state,
        })
    }

    /// Lets playback time pass. Returns true if the playing track changed, or
    /// its place in the queue.
    pub fn tick(&mut self, elapsed_ms: u32) -> bool {
        let state = self.player.state();
        let (before, place) = (state.track, state.queue_index);
        self.idle_ms = self.idle_ms.saturating_add(elapsed_ms);
        if let Some(left) = &mut self.play_waits {
            *left = left.saturating_sub(elapsed_ms);
        }
        self.player.tick(elapsed_ms);
        self.bluetooth.tick(elapsed_ms);
        if let Some(clock) = &mut self.clock {
            clock.tick(elapsed_ms);
        }
        if let Some(wifi) = &mut self.wifi {
            wifi.tick(elapsed_ms);
        }
        if let Some(updates) = &mut self.updates {
            updates.tick(elapsed_ms);
        }
        let low = self
            .charge()
            .is_some_and(|c| !c.plugged && c.percent < DOWNLOADS_PERCENT);
        let online = self.online();
        if let Some(add) = &mut self.add_music {
            add.allow(online, low);
            add.tick(elapsed_ms);
            if self.add_seen != Some(add.state().version) {
                self.follow();
                self.keep_to_account(true);
            } else {
                self.keep_to_account(false);
            }
            if self.on_add_music()
                && self.songs_came().is_some()
                && let Some(add) = &mut self.add_music
            {
                // It was there to be seen.
                add.told();
            }
        }
        self.paused_ms = if self.player.state().playing {
            0
        } else {
            self.paused_ms.saturating_add(elapsed_ms)
        };
        self.drop_choosing();
        if self.player.state().track != before {
            let back = std::mem::take(&mut self.backwards_ms) > 0;
            self.pass_barred(back);
        }
        self.backwards_ms = self.backwards_ms.saturating_sub(elapsed_ms);
        self.tend_battery(elapsed_ms);
        self.tend_sleep(elapsed_ms);
        self.look_for_new_start();
        self.look_at_card();
        self.look_for_updates();
        self.look_for_arrivals();
        self.go_on_after_album(elapsed_ms);
        self.follow_queue();
        self.follow();
        let state = self.player.state();
        // The same song can come twice in a queue.
        state.track != before || state.queue_index != place
    }

    /// Somebody begins to choose a place in the song that is on, which is
    /// not left at its end from here on. Says where in it that begins, or
    /// `None` if there is no song or its length is not known.
    ///
    /// The music plays on where it was until [`App::end_choosing`]: a song
    /// that jumps along with the finger cannot be listened to, and going to
    /// a place takes the headphones a moment.
    pub fn begin_choosing(&mut self) -> Option<u32> {
        let state = self.player.state();
        let track = state.track.filter(|_| state.duration_ms > 0)?;
        self.choosing = Some(Choosing {
            at: (track, state.queue_index),
            to_ms: None,
        });
        self.player.stay(true);
        Some(state.position_ms)
    }

    /// The place that is being chosen in the song, or where it plays while
    /// that is the place.
    pub fn choosing(&self) -> Option<u32> {
        let choosing = self.choosing?;
        Some(
            choosing
                .to_ms
                .unwrap_or_else(|| self.player.state().position_ms),
        )
    }

    /// The place chosen so far; `None` is where the song plays, which goes on.
    pub fn choose(&mut self, to_ms: Option<u32>) {
        let length = self.player.state().duration_ms;
        if let Some(choosing) = &mut self.choosing {
            let last = length.saturating_sub(BEFORE_END_MS);
            choosing.to_ms = to_ms.map(|to| to.min(last));
        }
    }

    /// The choosing is over: the song goes to the place, or stays where it is.
    pub fn end_choosing(&mut self, go: bool) -> Effect {
        let Some(choosing) = self.choosing.take() else {
            return Effect::None;
        };
        let state = self.player.state();
        let go = go
            && state
                .track
                .is_some_and(|t| choosing.at == (t, state.queue_index));
        // Before it is let go of, or one at its end would be left.
        if go && let Some(to) = choosing.to_ms {
            self.player.seek_to(to);
        }
        self.player.stay(false);
        Effect::Changed
    }

    /// A place was being chosen in a song that is no longer on.
    fn drop_choosing(&mut self) {
        let state = self.player.state();
        let gone = |c: Choosing| state.track.is_none_or(|t| c.at != (t, state.queue_index));
        if self.choosing.is_some_and(gone) {
            self.end_choosing(false);
        }
    }

    /// A finger pushes the song that is on away, for the next one or for the
    /// one before. Unlike the keys, which start a song again or stop at the
    /// end of the queue, it always goes to a neighbour. `None` if there is
    /// none, and then what plays goes on.
    pub fn push_away(&mut self, next: bool) -> Option<Effect> {
        self.touched();
        if !self.has_neighbour(next) {
            return None;
        }
        if !next {
            return Some(self.go_back(|p| p.step(false)));
        }
        let effect = self.changed(|p| p.step(true));
        self.pass_barred(false);
        Some(effect)
    }

    /// There is a song after the one that is on, or before it.
    fn has_neighbour(&self, next: bool) -> bool {
        let state = self.player.state();
        let round = match state.mode {
            PlayMode::InOrder => false,
            PlayMode::Shuffle => next,
            PlayMode::Loop | PlayMode::LoopOne => true,
        };
        let there = if next {
            state.queue_index + 1 < state.queue_len
        } else {
            state.queue_index > 0
        };
        there || (round && state.queue_len > 1)
    }

    fn go_back(&mut self, how: impl FnOnce(&mut dyn Player)) -> Effect {
        // The real player says later where it went.
        self.backwards_ms = BACKWARDS_MS;
        let before = self.player.state().track;
        let effect = self.changed(how);
        if self.player.state().track != before {
            self.backwards_ms = 0;
            self.pass_barred(true);
        }
        effect
    }

    pub fn handle(&mut self, command: Command) -> Effect {
        self.touched();
        // Volume, transport and the screen toggle work on every screen.
        match command {
            Command::VolumeUp => return self.changed(|p| p.volume_by(1)),
            Command::VolumeDown => return self.changed(|p| p.volume_by(-1)),
            Command::PlayPause => return self.changed(|p| p.toggle()),
            Command::NextTrack => {
                let effect = self.changed(|p| p.next());
                self.pass_barred(false);
                return effect;
            }
            Command::PreviousTrack => return self.go_back(|p| p.previous()),
            Command::Seek(seconds) => {
                let Some(from) = self.choosing().or_else(|| self.begin_choosing()) else {
                    return Effect::None;
                };
                let to = i64::from(from) + i64::from(seconds) * 1000;
                self.choose(Some(to.max(0) as u32));
                return Effect::Changed;
            }
            Command::SeekDone => return self.end_choosing(true),
            Command::NextMode => {
                let mode = self.player.state().mode.after();
                return self.play_in(mode);
            }
            Command::Shuffle => {
                let on = self.player.state().mode != PlayMode::Shuffle;
                let (mode, title, text) = if on {
                    (PlayMode::Shuffle, "Shuffle On", "Songs in any order")
                } else {
                    (PlayMode::InOrder, "Shuffle Off", "Songs in their order")
                };
                self.say_done(title, text);
                return self.play_in(mode);
            }
            Command::ToggleScreen => {
                self.screen_on = !self.screen_on;
                if !self.player.state().playing {
                    // It is not between two songs: there is nothing to wait for.
                    self.paused_ms = BETWEEN_SONGS_MS;
                }
                if !self.screen_on && matches!(self.page(), Page::Power(_)) {
                    // It is not to be there still when the screen comes on.
                    return self.back();
                }
                return Effect::Changed;
            }
            Command::PowerMenu => return self.open_power(),
            Command::Back => return self.back(),
            Command::Like => return self.like_playing(),
            Command::LikeOnly => return self.like_only(),
            Command::SongMenu => {
                let Some(track) = self.player.state().track else {
                    return Effect::None;
                };
                let mut menu = self.song_menu(track, self.queue_mix, false);
                if self.sleeps {
                    menu.rows.push(self.sleep_row());
                }
                self.stack.push(Page::List(menu));
                return Effect::Pushed;
            }
            Command::Up | Command::Down | Command::Select => {}
        }
        if !self.screen_on {
            return Effect::None;
        }
        if self.explained().is_some() {
            // There is nothing to go through or to choose.
            return match command {
                Command::Select => self.back(),
                _ => Effect::None,
            };
        }
        if let Some(Page::Keyboard(keyboard)) = self.stack.last_mut() {
            let keys = keyboard.layer.keys();
            // Round from the last key to the first: Join is the last.
            keyboard.focus = match command {
                Command::Up => (keyboard.focus + keys.len() - 1) % keys.len(),
                Command::Down => (keyboard.focus + 1) % keys.len(),
                _ => {
                    let key = keys[keyboard.focus];
                    return self.press_key(key);
                }
            };
            return Effect::Changed;
        }
        let Some(list) = self.stack.last_mut().and_then(Page::list_mut) else {
            return Effect::None;
        };
        match command {
            Command::Up if list.focus > 0 => {
                list.focus -= 1;
                Effect::Changed
            }
            Command::Down if list.focus + 1 < list.rows.len() => {
                list.focus += 1;
                Effect::Changed
            }
            Command::Select => {
                let focus = list.focus;
                self.activate(focus)
            }
            _ => Effect::None,
        }
    }

    /// Opens the panel that says what the setting on a row does.
    fn explain(&mut self, row: usize) -> Effect {
        let list = self.page().list();
        let Some(what) = list.and_then(|list| list.rows.get(row)?.explained) else {
            return Effect::None;
        };
        self.explained = Some((self.stack.len(), what));
        Effect::Changed
    }

    /// The setting that is being explained, over the page on screen. Under a
    /// page that came over it (the power menu) it waits.
    pub fn explained(&self) -> Option<Explained> {
        let (depth, what) = self.explained?;
        (depth == self.stack.len()).then_some(what)
    }

    /// Opens the keyboard that artists, albums and songs are searched with.
    /// Only from Home, where the glass is.
    pub fn open_search(&mut self) -> Effect {
        if self.stack.len() > 1 {
            return Effect::None;
        }
        self.search = Some(Search::new(&self.catalog));
        let keyboard = Keyboard::to_type(Wanted::Search, "", "Search");
        self.stack.push(Page::Keyboard(keyboard));
        self.look_up();
        Effect::Pushed
    }

    /// Finds the best of what is there for what has been typed.
    fn look_up(&mut self) {
        let typed = self.stack.iter_mut().find_map(|page| match page {
            Page::Keyboard(typed) if typed.wanted == Wanted::Search => Some(typed),
            _ => None,
        });
        let (Some(typed), Some(search)) = (typed, &self.search) else {
            return;
        };
        self.best = search.best(typed.text(), BEST);
        self.sure = self.best.len();
        self.nearly = search.nearly(typed.text(), typed.touches(), NEARLY);
        let room = BEST - self.sure;
        self.best.extend(self.nearly.iter().take(room));
        self.next = search.next(typed.text());
        let none = self.best.is_empty() && !typed.text().trim().is_empty();
        typed.note = if none { "No results" } else { "" }.to_string();
    }

    /// The best of what was found for what has been typed so far, while it is
    /// being typed: a title each, and what it is. What was only nearly typed
    /// says so.
    pub fn best_found(&self) -> Vec<(String, String)> {
        let row = |(at, &found): (usize, &Found)| {
            let row = found_row(&self.catalog, found)?;
            let subtitle = match at < self.sure {
                true => row.subtitle,
                false => format!("{DID_YOU_MEAN} · {}", row.subtitle),
            };
            Some((row.title, subtitle))
        };
        self.best.iter().enumerate().filter_map(row).collect()
    }

    /// How likely a letter is to be the next of what is searched for. Only
    /// how letters compare counts.
    pub fn likely(&self, letter: char) -> f32 {
        self.next.of(letter)
    }

    /// Opens or plays one of [`best_found`](Self::best_found).
    pub fn open_found(&mut self, at: usize) -> Effect {
        let Page::Keyboard(typed) = self.page() else {
            return Effect::None;
        };
        let typed = typed.text().to_string();
        let target = match self.best.get(at) {
            Some(&Found::Artist(artist)) => Target::Artist(artist),
            Some(&Found::Album(album)) => Target::Album(album),
            Some(&Found::Song(song)) => {
                // As from the list of all that was found.
                let list = self.live_page(Live::Found(typed));
                return self.play_from(&list, song);
            }
            None => return Effect::None,
        };
        let page = self.list_for(target);
        self.stack.push(Page::List(page));
        Effect::Pushed
    }

    /// Presses a key of the keyboard, if it is on screen.
    pub fn press_key(&mut self, key: Key) -> Effect {
        self.touch_key(key, Near::new())
    }

    /// The same with a finger, which was near these letters.
    pub fn touch_key(&mut self, key: Key, near: Near) -> Effect {
        let Some(Page::Keyboard(keyboard)) = self.stack.last_mut() else {
            return Effect::None;
        };
        if key != Key::Join {
            keyboard.touch(key, near);
            if keyboard.wanted == Wanted::Search {
                self.look_up();
            }
            return Effect::Changed;
        }
        if !keyboard.can_join() {
            return Effect::None;
        }
        if keyboard.wanted == Wanted::Search {
            if self.best.is_empty() {
                return Effect::None;
            }
            let typed = keyboard.text().to_string();
            let effect = self.open_live(Live::Found(typed));
            // The buttons begin on a name, not on what is over it.
            if let Some(Page::List(list)) = self.stack.last_mut() {
                let named = |row: &Row| row.tone != Tone::Heading;
                list.focus = list.rows.iter().position(named).unwrap_or(0);
            }
            return effect;
        }
        if keyboard.wanted == Wanted::Preset {
            let (new, name) = (keyboard.id.is_empty(), keyboard.text().to_string());
            return self.name_preset(new, &name);
        }
        if keyboard.wanted != Wanted::Network {
            let (id, text) = (keyboard.id.clone(), keyboard.text().to_string());
            return self.answer_sign_in(&id, &text);
        }
        if let Some(wifi) = &mut self.wifi {
            wifi.join(&keyboard.id, Some(keyboard.text()));
        }
        self.follow();
        self.back()
    }

    /// A finger was held on one of the panel's buttons: the page behind a
    /// switch opens, which a tap would have switched. Held on a song or an
    /// artist in a list, it opens what can be said about them, and held on a
    /// setting whose name does not say it, what that does.
    pub fn hold(&mut self, row: usize) -> Effect {
        let Page::Controls(panel) = self.page() else {
            return self.hold_row(row);
        };
        match panel.rows.get(row).map(|r| &r.action) {
            Some(Action::Radio(Radio::Power)) => self.open_live(Live::Bluetooth),
            Some(Action::Net(Net::Power)) => self.open_live(Live::Wifi),
            _ => Effect::None,
        }
    }

    /// Activates a row, as a tap or Select does.
    pub fn activate(&mut self, row: usize) -> Effect {
        let Some(list) = self.stack.last_mut().and_then(Page::list_mut) else {
            return Effect::None;
        };
        let Some(action) = list.rows.get(row).map(|r| r.action.clone()) else {
            return Effect::None;
        };
        list.focus = row;
        match action {
            Action::None => Effect::Changed,
            Action::Open(target) => {
                let page = self.list_for(target);
                self.stack.push(Page::List(page));
                Effect::Pushed
            }
            Action::NowPlaying => self.open_now_playing(),
            Action::Toggle => self.handle(Command::PlayPause),
            Action::Brightness => {
                // The buttons go up by quarters, and round again.
                let next = (self.brightness / 25 + 1) * 25;
                self.set_brightness(if next > 100 { 25 } else { next })
            }
            Action::OpenLive(live) => self.open_live(live),
            Action::Radio(Radio::Forget(id)) => {
                // The device's page has nothing left to show: back to the
                // list it was opened from, which no longer has it.
                self.bluetooth.forget(&id);
                self.follow();
                self.back()
            }
            Action::Radio(asked) => {
                match asked {
                    Radio::Power => self.toggle_radio(),
                    Radio::Link(id) => self.toggle_link(&id),
                    Radio::Search => self.bluetooth.search(),
                    Radio::Forget(_) => {}
                }
                self.follow();
                Effect::Changed
            }
            Action::Net(asked) => self.ask_wifi(asked),
            Action::NextStep => self.next_step(),
            Action::ScreenOffAfter(after_s) => {
                if let Some(timeout) = &mut self.timeout {
                    timeout.after_s = after_s;
                    (timeout.keep)(after_s);
                }
                self.remake(Live::Display, row)
            }
            Action::DarkButtons(which) => {
                Chosen::choose(&mut self.dark_buttons, which);
                self.remake(Live::DarkButtons, row)
            }
            Action::DoublePress(which) => {
                Chosen::choose(&mut self.double_press, which);
                self.remake(Live::DoublePress, row)
            }
            Action::PowerOffAfter(after_s) => {
                Chosen::choose(&mut self.power_off, after_s);
                self.remake(Live::AutoPowerOff, row)
            }
            Action::Sleep(after) => {
                self.sleep_after(after);
                self.sleep_seen = self.sleep_says();
                self.live_version = self.live_version.wrapping_add(1);
                self.remake_live();
                Effect::Changed
            }
            Action::ChargeLimit(limit) => {
                if let Some(charging) = &mut self.charging
                    && charging.limit != limit
                {
                    charging.limit = limit;
                    (charging.keep)(limit);
                }
                self.tend_charging();
                self.remake(Live::ChargeLimit, row)
            }
            Action::TextSize(size) => {
                Chosen::choose(&mut self.text_size, size);
                self.remake(Live::TextSize, row)
            }
            Action::Accent(accent) => {
                Chosen::choose(&mut self.accent, accent);
                self.remake(Live::Accent, row)
            }
            Action::LookAtCard => {
                self.look_through_card();
                Effect::None
            }
            Action::Reset => {
                self.reset();
                self.back()
            }
            Action::Hours => {
                let new = match self.hours() {
                    Hours::Twelve => Hours::TwentyFour,
                    Hours::TwentyFour => Hours::Twelve,
                };
                Chosen::choose(&mut self.hours, new);
                self.remake(Live::Clock, row)
            }
            Action::BatteryPercentage => {
                let new = !self.battery_percentage();
                Chosen::choose(&mut self.battery_percentage, new);
                self.remake(Live::Display, row)
            }
            Action::SongStays => {
                if let Some(stays) = &mut self.song_stays {
                    stays.on = !stays.on;
                    (stays.keep)(stays.on);
                }
                self.remake(Live::Display, row)
            }
            Action::Adventurousness(chosen) => {
                if let Some(how_new) = &mut self.how_new
                    && how_new.chosen != chosen
                {
                    how_new.chosen = chosen;
                    (how_new.keep)(chosen);
                }
                self.remake(Live::Adventurousness, row)
            }
            Action::Preset(preset) => {
                self.change_presets(|presets| presets.choose(preset));
                let own = |n| self.equalizer().is_some_and(|now| now.is_own(n));
                if preset.is_some_and(own) {
                    return self.open_live(Live::Bands);
                }
                self.remake(Live::Equalizer, row)
            }
            Action::NewPreset => {
                let keyboard = Keyboard::to_type(Wanted::Preset, "", equalizer::NEW);
                self.stack.push(Page::Keyboard(keyboard));
                Effect::Pushed
            }
            Action::RenamePreset => {
                let name = self.equalizer().map_or("", Equalizer::name);
                let keyboard = Keyboard::to_type(Wanted::Preset, name, "Rename").with_text(name);
                self.stack.push(Page::Keyboard(keyboard));
                Effect::Pushed
            }
            Action::DeletePreset => {
                self.change_presets(Equalizer::delete);
                self.open_live(Live::Equalizer)
            }
            Action::TenBands => {
                self.change_curve(|curve| {
                    *curve = curve.other();
                    true
                });
                self.keep_bands();
                self.remake(Live::Preset, row)
            }
            Action::Flat => {
                let effect = self.change_curve(|curve| {
                    let flat = curve.flat();
                    std::mem::replace(curve, flat) != flat
                });
                self.keep_bands();
                effect
            }
            Action::Mono => {
                if let Some(mono) = &mut self.mono {
                    mono.turn();
                    self.player.set_mono(mono.on);
                }
                self.remake(Live::Sound, row)
            }
            Action::NextAlbum(on) => {
                if let Some(next) = &mut self.next_album
                    && next.on != on
                {
                    next.turn();
                    if !on {
                        self.take_next_album_out(false);
                    }
                }
                self.remake(Live::AfterAnAlbum, row)
            }
            Action::Crossfade(seconds) => {
                if let Some(fade) = &mut self.crossfade
                    && fade.seconds != seconds
                {
                    fade.seconds = seconds;
                    self.player.set_crossfade(seconds);
                    (fade.keep)(seconds);
                }
                self.remake(Live::Crossfade, row)
            }
            Action::Nos => {
                if let Some(nos) = &mut self.nos {
                    nos.turn();
                }
                self.remake(Live::Sound, row)
            }
            Action::VolumeLimit(most) => {
                if let Some(limit) = &mut self.volume_limit
                    && limit.most != most
                {
                    limit.most = most;
                    self.player.limit_volume(most);
                    (limit.keep)(most);
                }
                self.remake(Live::VolumeLimit, row)
            }
            Action::Center => {
                let effect = self.set_balance(Balance::default());
                self.keep_balance();
                effect
            }
            Action::StartVolume(at) => {
                if let Some(start) = &mut self.start_volume
                    && start.at != at
                {
                    start.at = at;
                    (start.keep)(at);
                }
                self.remake(Live::StartVolume, row)
            }
            Action::Filter(chosen) => {
                if let Some(filter) = &mut self.filter
                    && filter.chosen != chosen
                {
                    filter.chosen = chosen;
                    (filter.keep)(chosen);
                }
                self.remake(Live::Filter, row)
            }
            Action::End(ending) => {
                self.ending = Some(ending);
                Effect::Changed
            }
            Action::Cancel => self.back(),
            Action::Update(asked) => self.ask_updates(asked),
            Action::Add(asked) => self.ask_add(asked),
            Action::SetClock(part, to) => {
                self.set_clock(part, to);
                self.follow();
                self.back_to_the_clock()
            }
            Action::SetZone(zone) => {
                if let Some(clock) = &mut self.clock {
                    clock.set_zone(zone);
                }
                self.follow();
                if self.setting_up() {
                    return self.next_step();
                }
                self.back_to_the_clock()
            }
            Action::Say(track, said) => {
                self.say(track, said);
                self.back()
            }
            Action::SayKind(track, said) => {
                self.say(track, said);
                self.said_kind(track, said);
                // Past the pages that asked and the song's own, to where it
                // was opened. Over Now Playing nothing is said in passing:
                // there the song's page stays, and shows what it is now.
                let asks = |page: &Page| {
                    let live = page.list().and_then(|list| list.live.as_ref());
                    matches!(live, Some(Live::Kind(..) | Live::KindFor(..)))
                };
                while self.stack.len() > 2 && self.stack.last().is_some_and(asks) {
                    self.stack.pop();
                }
                let below = self.stack.len().checked_sub(2);
                if below.is_some_and(|at| matches!(self.stack[at], Page::List(_))) {
                    return self.back();
                }
                let now = match said {
                    Said::SongIs(kind) | Said::ArtistIs(kind) => kind,
                    _ => None,
                };
                if let Some(list) = self.stack.last_mut().and_then(Page::list_mut)
                    && let Some(row) = list.rows.iter_mut().find(|r| r.title == KIND_OF_MUSIC)
                {
                    row.value = now.map_or("", |_| kinds::said(now)).to_string();
                }
                Effect::Popped
            }
            Action::Queue(track, wish) => {
                self.ask_queue(track, wish);
                self.back()
            }
            Action::QueueAlbum(album, wish) => {
                // As when it is played: without the hidden songs.
                let songs = self.catalog.tracks_on(album).map(|t| t.id);
                let heard = |&t: &TrackId| !self.taste.bars(&self.catalog, t, None);
                let songs: Vec<TrackId> = songs.filter(heard).collect();
                let title = self.catalog.album(album).map(|a| a.title.clone());
                self.put_up_next(&songs, wish == Wish::Next, title.unwrap_or_default());
                self.back()
            }
            Action::ClearUpNext => {
                self.change_queue(Edit::Clear);
                Effect::Changed
            }
            Action::PlayAt(at) => {
                let wanted = list.rows[row].track;
                let state = self.player.state();
                if state.queue_index == at && state.track == wanted {
                    // As in any list: it is shown, and plays on.
                    if !state.playing {
                        self.player.toggle();
                    }
                } else {
                    if state.mode == PlayMode::LoopOne {
                        // That was for the song that was on.
                        self.player.set_mode(PlayMode::InOrder);
                    }
                    self.chosen = wanted;
                    self.player.play_at(at);
                }
                self.open_now_playing()
            }
            Action::PlayHere => {
                let Some(wanted) = list.rows[row].track else {
                    return Effect::None;
                };
                let list = list.clone();
                self.play_from(&list, wanted)
            }
        }
    }

    /// Plays the songs of a list, beginning with one of them.
    fn play_from(&mut self, list: &ListPage, wanted: TrackId) -> Effect {
        // Hidden songs, and those that are not for this mix, are
        // left out; the one chosen plays all the same.
        let tracks: Vec<TrackId> = list
            .rows
            .iter()
            .filter_map(|r| r.track)
            .filter(|&t| t == wanted || !self.taste.bars(&self.catalog, t, list.mix))
            .collect();
        // The song that is already loaded is not started again: it is
        // shown, where it has got to, in the queue it is playing from.
        // If it was paused it carries on, since choosing a song is
        // asking to hear it.
        let state = self.player.state();
        if state.track == Some(wanted) {
            if !state.playing {
                self.player.toggle();
            }
            return self.open_now_playing();
        }
        let start = tracks.iter().position(|&t| t == wanted).unwrap_or(0);
        let queue = self.catalog.queue_of(&tracks);
        self.queue_mix = list.mix;
        let from = list.from;
        if state.mode == PlayMode::LoopOne {
            // That was for the song that was on, and nobody who
            // chooses another expects to hear only that one.
            self.player.set_mode(PlayMode::InOrder);
        }
        // Up Next is kept, and what was chosen for it stays chosen.
        let up = state.queue_index + 1..=state.queue_index + state.up_next;
        let up: Vec<_> = up.filter_map(|at| self.player.queued(at)).collect();
        self.added.retain(|track| up.contains(track));
        self.player.play_queue(queue, start, from);
        self.chosen = Some(wanted);
        self.open_now_playing()
    }

    /// A finger held on a row of a list: what can be said about its song,
    /// or about the artist an artist's row opens.
    fn hold_row(&mut self, row: usize) -> Effect {
        let Some(Page::List(list)) = self.stack.last() else {
            return Effect::None;
        };
        let Some(held) = list.rows.get(row) else {
            return Effect::None;
        };
        if held.explained.is_some() {
            return self.explain(row);
        }
        if let Action::Add(Ask::Place(at)) = &held.action {
            let settings = Live::Add(AddPage::PlaceSettings(at.clone()));
            return self.open_live(settings);
        }
        let menu = match (&held.action, held.track) {
            (Action::PlayHere | Action::PlayAt(_), Some(track)) => {
                // One that was put into a mix's queue is not of the mix.
                let mix = list.mix.filter(|&slot| {
                    let mix = self.catalog.mix(slot);
                    mix.is_some_and(|mix| mix.tracks.contains(&track))
                });
                let mut menu = self.song_menu(track, mix, false);
                menu.rows.splice(0..0, self.queue_rows(track, held.place()));
                menu
            }
            (Action::Open(Target::Artist(artist)), _) => {
                // An artist is named in the log by one of their songs.
                let artist = *artist;
                let Some(track) = self.catalog.tracks().iter().find(|t| t.artist == artist) else {
                    return Effect::None;
                };
                self.song_menu(track.id, None, true)
            }
            (&Action::Open(Target::Album(album)), _) if self.player.state().track.is_some() => {
                let mut menu = self.song_menu(0, None, true);
                menu.title = held.title.clone();
                menu.rows = [("Play Next", Wish::Next), ("Add to Queue", Wish::Last)]
                    .map(|(title, wish)| plain(title, Action::QueueAlbum(album, wish)))
                    .to_vec();
                menu
            }
            _ => return Effect::None,
        };
        if let Some(list) = self.stack.last_mut().and_then(Page::list_mut) {
            list.focus = row;
        }
        self.stack.push(Page::List(menu));
        Effect::Pushed
    }

    /// What can be said about `track`: like it, keep it out of `mix`, hide
    /// it, hide its artist; each the other way round once it was said. Only
    /// the artist, for an artist's row.
    fn song_menu(&self, track: TrackId, mix: Option<u8>, artist_only: bool) -> ListPage {
        let taste = &self.taste;
        let song = self.catalog.track(track);
        let artist = song.map_or(0, |t| t.artist);
        let name = self.catalog.artist_name(artist);
        let kind_row = song.map(|_| {
            let said = if artist_only {
                taste.kind_of_artist(&self.catalog, track)
            } else {
                taste.kind_of(&self.catalog, track)
            };
            let ask = Live::Kind(track, artist_only);
            let mut kind = plain(KIND_OF_MUSIC, Action::OpenLive(ask));
            kind.chevron = true;
            kind.value = said.map_or("", |_| kinds::said(said)).to_string();
            kind
        });
        let mut rows = Vec::new();
        if artist_only {
            rows.extend(kind_row);
        } else {
            rows.push(if taste.likes(track) {
                plain("Unlike", Action::Say(track, Said::Unlike))
            } else {
                plain("Like", Action::Say(track, Said::Like))
            });
            if let Some(slot) = mix.filter(|&slot| !taste.keeps_out(slot, track)) {
                rows.push(plain(
                    "Not for This Mix",
                    Action::Say(track, Said::NotForMix(slot)),
                ));
            }
            rows.extend(kind_row);
            rows.push(if taste.hid_song(track) {
                plain("Show This Song", Action::Say(track, Said::ShowSong))
            } else {
                plain("Hide This Song", Action::Say(track, Said::HideSong))
            });
        }
        rows.push(if taste.hid_artist(artist) {
            plain(
                &format!("Show {name}"),
                Action::Say(track, Said::ShowArtist),
            )
        } else {
            plain(
                &format!("Hide {name}"),
                Action::Say(track, Said::HideArtist),
            )
        });
        ListPage {
            title: if artist_only {
                name.to_string()
            } else {
                song.map_or(String::new(), |t| t.title.clone())
            },
            large_title: false,
            rows,
            focus: 0,
            mix: None,
            from: PlayedFrom::Library,
            text: false,
            target: None,
            live: None,
        }
    }

    /// What can be done with a song and the queue: put it in, or, for the one
    /// at `place` in it, put it next or take it out. Nothing while there is
    /// no queue, and nothing with the song that is on: it is playing.
    fn queue_rows(&self, track: TrackId, place: Option<usize>) -> Vec<Row> {
        let state = self.player.state();
        let wishes: &[(&str, Wish)] = match place {
            _ if state.track.is_none() => &[],
            None => &[("Play Next", Wish::Next), ("Add to Queue", Wish::Last)],
            Some(at) if at == state.queue_index => &[],
            Some(at) if at == state.queue_index + 1 => &[("Remove from Queue", Wish::Remove(at))],
            Some(at) => &[
                ("Play Next", Wish::Sooner(at)),
                ("Remove from Queue", Wish::Remove(at)),
            ],
        };
        let row = |&(title, wish): &(&str, Wish)| plain(title, Action::Queue(track, wish));
        wishes.iter().map(row).collect()
    }

    fn ask_queue(&mut self, track: TrackId, wish: Wish) {
        let state = self.player.state();
        let on = state.queue_index;
        // The queue may have been shuffled since the page was opened, or
        // moved on.
        let place = |at: usize| {
            let mut all = std::iter::once(at).chain(0..state.queue_len);
            let found = all.find(|&at| self.player.queued(at) == Some(track));
            found.filter(|&at| at != on)
        };
        let edit = match wish {
            Wish::Next | Wish::Last => {
                let title = self.catalog.track(track).map(|t| t.title.clone());
                self.put_up_next(&[track], wish == Wish::Next, title.unwrap_or_default());
                return;
            }
            Wish::Sooner(at) | Wish::Later(at) => {
                let Some(from) = place(at) else {
                    return;
                };
                // Where it is once it was taken out.
                let head = if from < on { on } else { on + 1 };
                let is_up = (on + 1..=on + state.up_next).contains(&from);
                let end = head + state.up_next - usize::from(is_up);
                self.added.push(track);
                Edit::Move {
                    from,
                    to: if wish == Wish::Later(at) { end } else { head },
                    up: true,
                }
            }
            Wish::Remove(at) => match place(at) {
                Some(at) => Edit::Remove(at),
                None => return,
            },
        };
        self.change_queue(edit);
    }

    /// Puts songs into Up Next, at its head or its end, and has it said.
    /// `name` is what they are.
    fn put_up_next(&mut self, songs: &[TrackId], first: bool, name: String) {
        let state = self.player.state();
        let mut said = |title: &str, text: String| {
            let title = title.to_string();
            self.told = Some((About::Queue, Message { title, text }));
        };
        if state.track.is_none() {
            // There is nothing for them to come after.
            return said("Nothing Is Playing", "Play a song first".to_string());
        }
        let tracks = self.catalog.queue_of(songs);
        if tracks.is_empty() {
            return;
        }
        said(
            if first {
                "Plays Next"
            } else {
                "Added to Queue"
            },
            name,
        );
        self.added.extend(songs);
        let up = if first { 0 } else { state.up_next };
        self.change_queue(Edit::Add {
            at: state.queue_index + 1 + up,
            tracks,
        });
    }

    /// What taking a row of the list on screen sideways does, to the
    /// `right` or to the left.
    pub fn sideways(&self, row: usize, right: bool) -> Sideways {
        let Some(row) = self.page().list().and_then(|list| list.rows.get(row)) else {
            return Sideways::NoSong;
        };
        let state = self.player.state();
        match row.action {
            Action::PlayHere if row.track.is_some() && right => Sideways::UpNext,
            Action::PlayAt(at) if !right && at != state.queue_index => Sideways::Remove,
            // Of Up Next already, or on.
            Action::PlayAt(at)
                if right
                    && !(state.queue_index..=state.queue_index + state.up_next).contains(&at) =>
            {
                Sideways::UpNext
            }
            Action::PlayAt(_) | Action::PlayHere => Sideways::Nothing,
            _ => Sideways::NoSong,
        }
    }

    /// A finger took a row sideways far enough, and let go.
    pub fn take_sideways(&mut self, row: usize, right: bool) -> Effect {
        let does = self.sideways(row, right);
        let held = self.page().list().and_then(|list| list.rows.get(row));
        let Some((track, place)) = held.and_then(|row| Some((row.track?, row.place()))) else {
            return Effect::None;
        };
        let wish = match (does, place) {
            (Sideways::UpNext, None) => Wish::Last,
            (Sideways::UpNext, Some(at)) => Wish::Later(at),
            (Sideways::Remove, Some(at)) => Wish::Remove(at),
            _ => return Effect::None,
        };
        self.ask_queue(track, wish);
        Effect::Changed
    }

    /// Changes the player's queue, and its page with it, which stays where it
    /// is: it is the same list still.
    fn change_queue(&mut self, edit: Edit) {
        // A change that is not seen here yet would be taken for this one.
        self.follow_queue();
        self.player.edit_queue(edit);
        self.queue_seen = self.player.queue_version();
        self.remake_queue(false);
    }

    /// Makes the queue's page again, wherever it is on the stack, with the
    /// focus where it was, or on the song that is on.
    fn remake_queue(&mut self, afresh: bool) {
        self.carried = None;
        let state = self.player.state();
        self.queue_place = (state.queue_index, state.up_next);
        let open = |p: &Page| p.list().is_some_and(ListPage::is_queue);
        let Some(level) = self.stack.iter().position(open) else {
            return;
        };
        let mut page = self.live_page(Live::Queue);
        if !afresh && let Some(list) = self.stack[level].list() {
            let last = page.rows.len().saturating_sub(1);
            // The row it was on, or the nearest with the same song: a
            // heading may have come over it, or gone.
            let was = list.rows.get(list.focus).and_then(|row| row.track);
            let same = |&row: &usize| was.is_some() && page.rows[row].track == was;
            let near = (0..page.rows.len()).filter(same);
            let near = near.min_by_key(|&row| row.abs_diff(list.focus));
            let near = near.filter(|&row| row.abs_diff(list.focus) <= 2);
            page.focus = near.unwrap_or(list.focus.min(last));
        }
        self.stack[level] = Page::List(page);
        self.live_version = self.live_version.wrapping_add(1);
    }

    /// A finger takes a song of the queue by its handle. False if there is
    /// nothing to take there, or nowhere to move it.
    pub fn take_row(&mut self, row: usize) -> bool {
        let list = self.page().list().filter(|list| list.is_queue());
        let movable = list.is_some_and(|list| {
            let songs = list.rows.iter().filter(|row| row.place().is_some());
            list.rows.get(row).is_some_and(|row| row.handle) && songs.count() > 1
        });
        if movable {
            self.carried = Some(Carried { from: row, row });
        }
        movable
    }

    /// The row a finger is moving, and where it is now.
    pub fn carried(&self) -> Option<usize> {
        self.carried.as_ref().map(|carried| carried.row)
    }

    /// The song that was taken is carried to another row; those between make
    /// way. The player is told when it is let go. True if that is a change.
    pub fn carry_to(&mut self, row: usize) -> bool {
        let Some(carried) = &mut self.carried else {
            return false;
        };
        let Some(list) = self.stack.last_mut().and_then(Page::list_mut) else {
            return false;
        };
        let (from, to) = (carried.row, row.min(list.rows.len().saturating_sub(1)));
        if from == to || !list.is_queue() {
            return false;
        }
        carried.row = to;
        let held = list.rows.remove(from);
        list.rows.insert(to, held);
        // The focus stays on its song.
        list.focus = match list.focus {
            focus if focus == from => to,
            focus if from < focus && focus <= to => focus - 1,
            focus if to <= focus && focus < from => focus + 1,
            focus => focus,
        };
        true
    }

    /// It is let go of, and stays where it is; or, if not `keep`, goes back
    /// to where it was.
    pub fn let_row_go(&mut self, keep: bool) -> Effect {
        let Some(carried) = self.carried.take() else {
            return Effect::None;
        };
        let moved = self
            .page()
            .list()
            .filter(|_| keep && carried.row != carried.from);
        let edit = moved.and_then(|list| {
            let (above, rest) = list.rows.split_at_checked(carried.row)?;
            let from = rest.first()?.place()?;
            // Behind the song that is over it now, wherever that is once
            // this one was taken out.
            let to = match above.iter().rev().find_map(Row::place) {
                Some(over) if over < from => over + 1,
                Some(over) => over,
                None => 0,
            };
            // Up Next is from the song that is on to the next heading.
            let state = self.player.state();
            let headings = above.iter().filter(|row| row.tone == Tone::Heading);
            let under_on = above
                .iter()
                .any(|row| row.place() == Some(state.queue_index));
            let up = state.up_next > 0 && under_on && headings.count() < 2;
            Some(Edit::Move { from, to, up })
        });
        match edit {
            Some(edit) => {
                let track = self
                    .page()
                    .list()
                    .and_then(|list| list.rows[carried.row].track);
                if matches!(edit, Edit::Move { up: true, .. }) {
                    self.added.extend(track);
                }
                self.change_queue(edit);
            }
            None => self.remake_queue(false),
        }
        Effect::Changed
    }

    fn play_in(&mut self, mode: PlayMode) -> Effect {
        if self.player.state().mode == PlayMode::InOrder {
            self.take_next_album_out(true);
        }
        let effect = self.changed(|p| p.set_mode(mode));
        self.follow_queue();
        effect
    }

    /// Says what a key did, if a list is on screen. Now Playing shows it by
    /// itself, and in the dark it would be said long after.
    /// Says what a song or an artist is from now on.
    fn said_kind(&mut self, track: TrackId, said: Said) {
        let (name, kind) = match said {
            Said::SongIs(kind) => (self.catalog.track(track).map(|t| t.title.clone()), kind),
            Said::ArtistIs(kind) => (Some(self.artist_said_of(track)), kind),
            _ => return,
        };
        let title = name.unwrap_or_default();
        let text = match kind {
            Some(_) => format!("{} from now on", kinds::said(kind)),
            None => "DACOS decides again".to_string(),
        };
        self.told = Some((About::Done, Message { title, text }));
    }

    /// The name of the artist a kind is said of, on this song.
    fn artist_said_of(&self, track: TrackId) -> String {
        let artist = taste::artist_of(&self.catalog, track);
        artist
            .map_or("", |a| self.catalog.artist_name(a))
            .to_string()
    }

    fn say_done(&mut self, title: &str, text: &str) {
        if self.screen_on && matches!(self.page(), Page::List(_)) {
            let said = Message {
                title: title.to_string(),
                text: text.to_string(),
            };
            self.told = Some((About::Done, said));
        }
    }

    fn like_only(&mut self) -> Effect {
        let track = self.player.state().track;
        let Some(song) = track.and_then(|track| self.catalog.track(track)) else {
            return Effect::None;
        };
        let (track, title) = (song.id, song.title.clone());
        if self.taste.likes(track) {
            self.say_done("Already Liked", &title);
        } else {
            self.say(track, Said::Like);
            self.say_done("Liked", &title);
        }
        Effect::Changed
    }

    /// The heart on Now Playing.
    fn like_playing(&mut self) -> Effect {
        let Some(track) = self.player.state().track else {
            return Effect::None;
        };
        let said = if self.taste.likes(track) {
            Said::Unlike
        } else {
            Said::Like
        };
        self.say(track, said);
        Effect::Changed
    }

    /// Takes in what was said about a song, has it kept, and acts on it now:
    /// a song hidden, or kept out of the mix it is playing from, is not
    /// heard any longer, and its rows are greyed.
    fn say(&mut self, track: TrackId, said: Said) {
        self.taste.apply(&self.catalog, track, said);
        self.player.tell(track, said);
        if matches!(said, Said::HideSong | Said::HideArtist | Said::NotForMix(_)) {
            // Even the song chosen: the listener has just said no to it.
            self.chosen = None;
            let artist = |t: TrackId| self.catalog.track(t).map(|t| t.artist);
            let whole = said == Said::HideArtist;
            self.added
                .retain(|&t| t != track && !(whole && artist(t) == artist(track)));
            self.pass_barred(false);
        }
        let (taste, catalog) = (&self.taste, &self.catalog);
        for page in &mut self.stack {
            if let Page::List(list) = page {
                tone_rows(taste, catalog, list);
            }
        }
        if matches!(said, Said::Like | Said::Unlike) {
            // Liked Songs, wherever it is on the stack.
            self.remake_live();
            self.live_version = self.live_version.wrapping_add(1);
        }
    }

    /// Moves on from a song that is not to come up by itself, forward or
    /// `back`, as long as the player follows at once (the real one tells
    /// later, and is looked at again when it does).
    fn pass_barred(&mut self, back: bool) {
        for _ in 0..PASS_AT_MOST {
            let Some(now) = self.player.state().track else {
                return;
            };
            if self.chosen == Some(now)
                || self.added.contains(&now)
                || !self.taste.bars(&self.catalog, now, self.queue_mix)
            {
                return;
            }
            if back {
                self.player.previous();
            } else {
                self.player.next();
            }
            if self.player.state().track == Some(now) {
                return;
            }
        }
    }

    /// Pulls the panel down over whatever screen is showing. Not over a
    /// page that was opened from the panel: it is already down, under it. Nor
    /// over the set-up, which it would lead out of, or the power menu.
    pub fn open_controls(&mut self) -> Effect {
        if !self.may_pull() {
            return Effect::None;
        }
        let panel = self.live_page(Live::Panel);
        self.stack.push(Page::Controls(panel));
        Effect::Pushed
    }

    /// The panel can be pulled down now.
    pub fn may_pull(&self) -> bool {
        !self.controls_open()
            && !self.setting_up()
            && !matches!(self.page(), Page::Power(_))
            && self.explained().is_none()
    }

    /// The albums of the next track in the queue and of the one before, with
    /// their colours: what a skip would show.
    pub fn neighbours(&self) -> [Option<(AlbumId, Tint)>; 2] {
        let state = self.player.state();
        let (at, last) = (state.queue_index, state.queue_len.saturating_sub(1));
        let round = matches!(state.mode, PlayMode::Loop | PlayMode::LoopOne);
        let next = if round && at >= last { 0 } else { at + 1 };
        let before = if round && at == 0 {
            Some(last)
        } else {
            at.checked_sub(1)
        };
        [Some(next), before].map(|at| {
            let track = self.catalog.track(self.player.queued(at?)?)?;
            let album = self.catalog.album(track.album)?;
            Some((album.id, album.tint))
        })
    }

    /// The panel is down: on screen, or under a page that was opened from it.
    pub fn controls_open(&self) -> bool {
        self.stack.iter().any(|p| matches!(p, Page::Controls(_)))
    }

    /// Opens a live page, of which there is only ever one on the stack. If
    /// it is already there (the panel was pulled down over the Bluetooth
    /// page, or over one opened from it) this goes back to it instead.
    fn open_live(&mut self, live: Live) -> Effect {
        let there = self
            .stack
            .iter()
            .position(|p| p.list().is_some_and(|l| l.live.as_ref() == Some(&live)));
        if let Some(at) = there {
            self.stack.truncate(at + 1);
            return Effect::Popped;
        }
        let code = matches!(live, Live::Add(AddPage::Scan(_) | AddPage::Ad(_)));
        let bands = live == Live::Bands;
        if live == Live::About {
            self.space_seen = self.space.as_ref().and_then(|space| space());
        }
        let page = self.live_page(live);
        self.stack.push(if code {
            Page::Code(page)
        } else if bands {
            Page::Bands(page)
        } else {
            Page::List(page)
        });
        Effect::Pushed
    }

    fn toggle_radio(&mut self) {
        match self.bluetooth.state().power {
            Power::Unavailable => {}
            Power::Off => self.bluetooth.set_power(true),
            Power::TurningOn | Power::On => self.bluetooth.set_power(false),
        }
    }

    /// Connects to a device, or lets it go if it is the one connected (or
    /// being connected to).
    fn toggle_link(&mut self, id: &str) {
        let state = self.bluetooth.state();
        let link = state
            .devices
            .iter()
            .chain(&state.known)
            .find(|d| d.id == id)
            .map(|d| d.link);
        match link {
            Some(Link::Connected | Link::Connecting) => self.bluetooth.disconnect(id),
            Some(Link::New | Link::Paired | Link::Failed) => self.bluetooth.connect(id),
            None => {}
        }
    }

    fn ask_wifi(&mut self, asked: Net) -> Effect {
        let (Some(wifi), Some(state)) = (&mut self.wifi, &self.wifi_seen) else {
            return Effect::None;
        };
        let mut effect = Effect::Changed;
        match asked {
            Net::Power => match state.power {
                Power::Unavailable => {}
                Power::Off => wifi.set_power(true),
                Power::TurningOn | Power::On => wifi.set_power(false),
            },
            Net::Search => wifi.search(),
            Net::Choose(id) => {
                let Some(network) = state.network(&id) else {
                    return Effect::None;
                };
                use wifi::Link;
                match (network.link, network.lock) {
                    (Link::Connected | Link::Connecting, _) => {
                        return self.open_live(Live::Network(network.clone()));
                    }
                    (Link::New | Link::Failed, Lock::Open) | (Link::Saved, _) => {
                        wifi.join(&id, None);
                    }
                    _ => {
                        let keyboard = Keyboard::new(&id, &network.name);
                        self.stack.push(Page::Keyboard(keyboard));
                        return Effect::Pushed;
                    }
                }
            }
            Net::Leave => wifi.leave(),
            Net::Forget(id) => {
                // Its page has nothing left to show.
                wifi.forget(&id);
                effect = Effect::Popped;
            }
        }
        self.follow();
        if effect == Effect::Popped {
            return self.back();
        }
        effect
    }

    fn set_clock(&mut self, part: Part, to: i32) {
        let Some(clock) = &mut self.clock else {
            return;
        };
        let mut local = clock.state().local();
        // The state knows the minute and not the second, so that setting
        // anything starts the minute again.
        match part {
            Part::Year => local.year = to,
            Part::Month => local.month = to as u32,
            Part::Day => local.day = to as u32,
            Part::Hour => local.hour = to as u32,
            Part::Minute => local.minute = to as u32,
        }
        clock.set(local);
    }

    /// From a list something was chosen in, to the page that shows it.
    fn back_to_the_clock(&mut self) -> Effect {
        self.open_live(Live::Clock)
    }

    /// A newer version is there to be had.
    fn update_waits(&self) -> bool {
        self.updates_seen.as_ref().is_some_and(|u| u.waiting())
    }

    /// Makes the live pages again if what they show has changed since they
    /// were made: all of them, so that going back shows
    /// what is true.
    fn follow(&mut self) {
        let sleep = self.sleep_says();
        let clock = self.clock.as_ref().map(|clock| clock.state());
        let wifi = self.wifi.as_ref().map(|wifi| wifi.state());
        let updates = self.updates.as_ref().map(|updates| updates.state());
        let add = self.add_music.as_ref().map(|add| add.state().version);
        let low = self
            .charge()
            .is_some_and(|c| !c.plugged && c.percent < updates::ENOUGH_PERCENT);
        if *self.bluetooth.state() == self.radio_seen
            && clock == self.clock_seen
            && wifi == self.wifi_seen.as_ref()
            && updates == self.updates_seen.as_ref()
            && low == self.low_seen
            && add == self.add_seen
            && sleep == self.sleep_seen
        {
            return;
        }
        let was_fetching = self
            .updates_seen
            .as_ref()
            .is_some_and(|u| matches!(u.stage, Stage::Downloading(_)));
        if was_fetching && updates.is_some_and(|u| u.stage == Stage::Ready) {
            self.fetched = !self.on_updates();
        }
        self.sleep_seen = sleep;
        self.updates_seen = updates.cloned();
        self.low_seen = low;
        self.add_seen = add;
        self.wifi_seen = wifi.cloned();
        self.radio_seen = self.bluetooth.state().clone();
        self.clock_seen = clock;
        self.live_version = self.live_version.wrapping_add(1);
        let badge = self.update_waits();
        if let Page::List(home) = &mut self.stack[0]
            && let Some(settings) = home.rows.last_mut()
        {
            settings.badge = badge;
        }
        self.remake_live();
    }

    /// Makes every live page again from what is true now. The focus stays on
    /// the row that does the same thing, if there still is one.
    fn remake_live(&mut self) {
        // A song's menu is not live, but this row of it is.
        let left = self.sleep_says();
        for list in self.stack.iter_mut().filter_map(Page::list_mut) {
            for row in &mut list.rows {
                if row.action == Action::OpenLive(Live::SleepTimer) {
                    row.value = left.clone();
                }
            }
        }
        for i in 0..self.stack.len() {
            let Some(list) = self.stack[i].list() else {
                continue;
            };
            // The queue changes with the player alone (`follow_queue`), and
            // can be the whole library: too long to make again for nothing.
            let Some(live) = list.live.clone().filter(|live| *live != Live::Queue) else {
                continue;
            };
            // The focus stays on the row that does the same thing, if
            // there still is one; otherwise where it was.
            // (A song's row is told by its song: they all play.)
            let focused = list
                .rows
                .get(list.focus)
                .map(|r| (r.action.clone(), r.track));
            let mut page = self.live_page(live);
            page.focus = focused
                .and_then(|(action, track)| {
                    page.rows
                        .iter()
                        .position(|r| r.action == action && r.track == track)
                })
                .unwrap_or(list.focus)
                .min(page.rows.len().saturating_sub(1));
            if let Some(list) = self.stack[i].list_mut() {
                *list = page;
            }
        }
    }

    /// A live page, as the radio is now. The rows that more than one of
    /// them has (the switch, the way into the Bluetooth page, the devices)
    /// are made in one place each, below.
    fn live_page(&self, live: Live) -> ListPage {
        let state = self.bluetooth.state();
        let clock = self.clock_seen.as_ref();
        let mut focus = 0;
        let (live, title, rows) = match live {
            Live::Add(mut page) => {
                let (title, rows) = self.add_page(&mut page);
                (Live::Add(page), title, rows)
            }
            Live::Found(typed) => {
                let found = self.search.as_ref().map(|search| search.find(&typed));
                let found = found.unwrap_or_default().into_iter();
                let mut rows: Vec<Row> =
                    found.filter_map(|f| found_row(&self.catalog, f)).collect();
                if !self.nearly.is_empty() {
                    let mut heading = plain(DID_YOU_MEAN, Action::None);
                    heading.tone = Tone::Heading;
                    rows.push(heading);
                    let nearly = self.nearly.iter();
                    rows.extend(nearly.filter_map(|&f| found_row(&self.catalog, f)));
                }
                if rows.is_empty() {
                    rows.push(muted("No results"));
                }
                let title = typed.trim().to_string();
                (Live::Found(typed), title, rows)
            }
            Live::Liked => {
                let c = &self.catalog;
                let mut rows: Vec<Row> = self
                    .taste
                    .liked()
                    .iter()
                    .rev()
                    .filter(|&&track| c.track(track).is_some())
                    .map(|&track| song_row(c, track, true))
                    .collect();
                if rows.is_empty() {
                    rows.push(muted("No liked songs"));
                }
                (Live::Liked, "Liked Songs".to_string(), rows)
            }
            Live::Queue => {
                let c = &self.catalog;
                let on = self.player.state();
                let mut rows = Vec::new();
                let mut headed = (false, false);
                for at in 0..on.queue_len {
                    // The library may have lost a song since.
                    let track = self.player.queued(at).filter(|&t| c.track(t).is_some());
                    let Some(track) = track else {
                        continue;
                    };
                    if on.up_next > 0 && at > on.queue_index && !headed.0 {
                        headed.0 = true;
                        let mut row = plain("Up Next", Action::ClearUpNext);
                        row.value = "Clear".to_string();
                        row.tone = Tone::Heading;
                        rows.push(row);
                    }
                    if on.up_next > 0 && at > on.queue_index + on.up_next && !headed.1 {
                        headed.1 = true;
                        let from = match self.player.playing_from() {
                            PlayedFrom::Mix(_) => match self.queue_mix {
                                Some(slot) => c.mix(slot).map(|mix| mix.title.clone()),
                                None => self.old_mix.clone(),
                            },
                            PlayedFrom::Album => c
                                .track(track)
                                .and_then(|t| c.album(t.album))
                                .map(|album| album.title.clone()),
                            PlayedFrom::Library => None,
                        };
                        let from = from.unwrap_or("the List".to_string());
                        let mut row = plain(&format!("Next from {from}"), Action::None);
                        row.tone = Tone::Heading;
                        rows.push(row);
                    }
                    if at <= on.queue_index {
                        focus = rows.len();
                    }
                    let mut row = song_row(c, track, true);
                    row.action = Action::PlayAt(at);
                    // The one that is on stays where it is.
                    row.handle = at != on.queue_index;
                    rows.push(row);
                }
                (Live::Queue, "Queue".to_string(), rows)
            }
            Live::Settings => {
                let mut rows = Vec::new();
                rows.extend(self.wifi_seen.as_ref().map(wifi_row));
                rows.push(bluetooth_row(state));
                rows.extend(clock.map(|clock| clock_row(clock, self.hours())));
                if self.volume_limit.is_some()
                    || self.start_volume.is_some()
                    || self.balance.is_some()
                    || self.mono.is_some()
                    || self.crossfade.is_some()
                    || self.next_album.is_some()
                    || self.equalizer.is_some()
                    || self.filter.is_some()
                    || self.nos.is_some()
                {
                    let mut r = plain("Sound", Action::OpenLive(Live::Sound));
                    r.chevron = true;
                    rows.push(r);
                }
                if self.sleeps {
                    rows.push(self.sleep_row());
                }
                // Its name leaves no room for what was chosen.
                let mut how_new = plain("Adventurousness", Action::None);
                if self.how_new.is_some() {
                    how_new.action = Action::OpenLive(Live::Adventurousness);
                    how_new.chevron = true;
                    how_new.explained = Some(Explained::Adventurousness);
                }
                rows.push(how_new);
                if self.dark_buttons.is_some() {
                    let open = Action::OpenLive(Live::DarkButtons);
                    let mut r = plain("Screen-Off Buttons", open);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(chosen) = &self.double_press {
                    let mut r = plain("Double Press", Action::OpenLive(Live::DoublePress));
                    r.value = chosen.now.name().to_string();
                    r.explained = Some(Explained::DoublePress);
                    r.chevron = true;
                    rows.push(r);
                }
                let mut display = plain("Display", Action::None);
                if self.timeout.is_some() {
                    display.action = Action::OpenLive(Live::Display);
                    display.chevron = true;
                }
                rows.push(display);
                if let Some(charging) = &self.charging {
                    let mut r = plain("Charge Limit", Action::OpenLive(Live::ChargeLimit));
                    r.value = charging.limit.name().to_string();
                    r.explained = Some(Explained::ChargeLimit);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(chosen) = &self.power_off {
                    let mut r = plain("Auto Power Off", Action::OpenLive(Live::AutoPowerOff));
                    r.value = match chosen.now {
                        None => "Never".to_string(),
                        Some(s) if s < 3600 => format!("{} min", s / 60),
                        Some(s) => format!("{} h", s / 3600),
                    };
                    r.explained = Some(Explained::AutoPowerOff);
                    r.chevron = true;
                    rows.push(r);
                }
                if self.arrivals.as_ref().is_some_and(|a| a.can_look()) {
                    rows.push(if self.looking {
                        muted("Scanning…")
                    } else {
                        plain("Scan for Songs", Action::LookAtCard)
                    });
                }
                if self.updates_seen.is_some() {
                    let mut r = plain("Software Update", Action::OpenLive(Live::Updates));
                    r.chevron = true;
                    r.badge = self.update_waits();
                    rows.push(r);
                }
                let mut about = plain("About", Action::OpenLive(Live::About));
                about.value = self.version.clone();
                about.chevron = true;
                rows.push(about);
                if self.resets {
                    let mut r = plain("Reset Settings", Action::OpenLive(Live::Reset));
                    r.explained = Some(Explained::ResetSettings);
                    r.chevron = true;
                    rows.push(r);
                }
                (Live::Settings, "Settings".to_string(), rows)
            }
            Live::Display => {
                let now = self.timeout.as_ref().and_then(|t| t.after_s);
                let mut rows = Vec::new();
                if let Some(size) = &self.text_size {
                    let mut r = plain("Text Size", Action::OpenLive(Live::TextSize));
                    r.value = size.now.name().to_string();
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(accent) = &self.accent {
                    let mut r = plain("Accent Color", Action::OpenLive(Live::Accent));
                    r.value = accent.now.name().to_string();
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(shown) = &self.battery_percentage {
                    let mut r = plain("Battery Percent", Action::BatteryPercentage);
                    r.switch = Some(if shown.now { Switch::On } else { Switch::Off });
                    rows.push(r);
                }
                if let Some(stays) = &self.song_stays {
                    let mut r = plain("Always-On Song", Action::SongStays);
                    r.explained = Some(Explained::AlwaysOnSong);
                    r.switch = Some(if stays.on { Switch::On } else { Switch::Off });
                    rows.push(r);
                }
                let alone = rows.is_empty();
                rows.push(muted("Screen off after"));
                for (after_s, name) in SCREEN_OFF_AFTER {
                    let mut r = plain(name, Action::ScreenOffAfter(after_s));
                    if after_s == now {
                        r.tone = Tone::Action;
                        // A page opens scrolled to its focus. Here that would
                        // put what is above out of sight.
                        if alone {
                            focus = rows.len();
                        }
                    }
                    rows.push(r);
                }
                (Live::Display, "Display".to_string(), rows)
            }
            Live::Reset => {
                let mut r = plain("Reset All Settings", Action::Reset);
                r.subtitle = "Your music and likes stay".to_string();
                r.tone = Tone::Danger;
                let rows = vec![r, plain("Cancel", Action::Cancel)];
                (Live::Reset, "Reset Settings".to_string(), rows)
            }
            Live::About => {
                let about = Facts {
                    version: &self.version,
                    music: [
                        self.catalog.tracks().len(),
                        self.catalog.albums().len(),
                        self.catalog.artists().len(),
                    ],
                    space: self.space_seen,
                    charge: self.charge(),
                };
                (Live::About, "About".to_string(), about.rows())
            }
            Live::DarkButtons => {
                let mut rows = Vec::new();
                for which in DarkButtons::ALL {
                    let mut r = plain(which.name(), Action::DarkButtons(which));
                    r.subtitle = match which {
                        DarkButtons::All => "Songs and volume",
                        DarkButtons::Volume => "No skipping or pausing",
                        DarkButtons::None => "Only Power works",
                    }
                    .to_string();
                    if self.dark_buttons.as_ref().is_some_and(|c| c.now == which) {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::DarkButtons, "Screen Off".to_string(), rows)
            }
            Live::DoublePress => {
                let mut rows = vec![muted("Pressing Play twice")];
                for which in DoublePress::ALL {
                    let mut r = plain(which.name(), Action::DoublePress(which));
                    if self.double_press.as_ref().is_some_and(|c| c.now == which) {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::DoublePress, "Double Press".to_string(), rows)
            }
            Live::AutoPowerOff => {
                let mut rows = Vec::new();
                for (after_s, name) in POWER_OFF_AFTER {
                    let mut r = plain(name, Action::PowerOffAfter(after_s));
                    if self.power_off.as_ref().is_some_and(|c| c.now == after_s) {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::AutoPowerOff, "Auto Power Off".to_string(), rows)
            }
            Live::SleepTimer => {
                let now = self.sleeps_after();
                let mut rows = vec![muted("Pause the music after")];
                for (after, name) in SLEEP_AFTER {
                    let mut r = plain(name, Action::Sleep(after));
                    if after == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                        if self.sleep.is_some() {
                            r.value = format!("{} left", self.sleep_says());
                        }
                    } else if after == SleepAfter::Song && self.player.state().track.is_none() {
                        r = muted(name);
                    }
                    rows.push(r);
                }
                (Live::SleepTimer, "Sleep Timer".to_string(), rows)
            }
            Live::ChargeLimit => {
                let mut rows = Vec::new();
                for limit in ChargeLimit::ALL {
                    let mut r = plain(limit.name(), Action::ChargeLimit(limit));
                    r.subtitle = match (limit, &self.charging) {
                        (ChargeLimit::Off, _) => "Charges to 100%".to_string(),
                        (ChargeLimit::Eighty, _) => "Always stops at 80%".to_string(),
                        (ChargeLimit::Smart, Some(charging)) => {
                            charging.plan(clock).says(self.hours())
                        }
                        (ChargeLimit::Smart, None) => String::new(),
                    };
                    if self.charging.as_ref().is_some_and(|c| c.limit == limit) {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::ChargeLimit, "Charge Limit".to_string(), rows)
            }
            Live::TextSize => {
                let mut rows = Vec::new();
                for size in TextSize::ALL {
                    let mut r = plain(size.name(), Action::TextSize(size));
                    if size == self.text_size() {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::TextSize, "Text Size".to_string(), rows)
            }
            Live::Accent => {
                let mut rows = Vec::new();
                for accent in Accent::ALL {
                    let mut r = plain(accent.name(), Action::Accent(accent));
                    r.tint = Some(accent.color());
                    r.dot = true;
                    if accent == self.accent() {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::Accent, "Accent Color".to_string(), rows)
            }
            Live::Kind(track, artist) => {
                let now = if artist {
                    self.taste.kind_of_artist(&self.catalog, track)
                } else {
                    self.taste.kind_of(&self.catalog, track)
                };
                let mut rows = Vec::new();
                let all = std::iter::once(None).chain(kinds::by_name().into_iter().map(Some));
                for kind in all {
                    let action = if artist {
                        Action::SayKind(track, Said::ArtistIs(kind))
                    } else {
                        Action::OpenLive(Live::KindFor(track, kind))
                    };
                    let mut r = plain(kinds::said(kind), action);
                    if kind == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::Kind(track, artist), KIND_OF_MUSIC.to_string(), rows)
            }
            Live::KindFor(track, kind) => {
                let mut song = plain("Only This Song", Action::SayKind(track, Said::SongIs(kind)));
                let title = self.catalog.track(track).map(|t| t.title.clone());
                song.subtitle = title.unwrap_or_default();
                let mut artist = plain(
                    "All by This Artist",
                    Action::SayKind(track, Said::ArtistIs(kind)),
                );
                artist.subtitle = self.artist_said_of(track);
                let title = kinds::said(kind).to_string();
                (Live::KindFor(track, kind), title, vec![song, artist])
            }
            Live::Adventurousness => {
                let now = self.how_new.as_ref().map(|h| h.chosen);
                let mut rows = vec![muted("In your mixes")];
                for choice in Adventurousness::ALL {
                    let mut r = plain(choice.title(), Action::Adventurousness(choice));
                    r.subtitle = choice.says().to_string();
                    if Some(choice) == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::Adventurousness, "Adventurousness".to_string(), rows)
            }
            Live::Sound => {
                let mut rows = Vec::new();
                if let Some(now) = self.equalizer() {
                    let mut r = plain("Equalizer", Action::OpenLive(Live::Equalizer));
                    r.subtitle = now.name().to_string();
                    r.explained = Some(Explained::Equalizer);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(limit) = &self.volume_limit {
                    let mut r = plain("Volume Limit", Action::OpenLive(Live::VolumeLimit));
                    r.subtitle = limit_name(limit.most);
                    r.explained = Some(Explained::VolumeLimit);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(start) = &self.start_volume {
                    let mut r = plain("Starting Volume", Action::OpenLive(Live::StartVolume));
                    r.subtitle = start_name(start.at);
                    r.explained = Some(Explained::StartingVolume);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(balance) = &self.balance {
                    let mut r = plain("Balance", Action::OpenLive(Live::Balance));
                    r.subtitle = balance.at.says();
                    r.explained = Some(Explained::Balance);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(mono) = &self.mono {
                    rows.push(mono.row("Mono", Action::Mono, Explained::Mono));
                }
                if let Some(fade) = &self.crossfade {
                    let mut r = plain("Crossfade", Action::OpenLive(Live::Crossfade));
                    r.subtitle = crossfade_name(fade.seconds);
                    r.explained = Some(Explained::Crossfade);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(next) = &self.next_album {
                    let mut r = plain("After an Album", Action::OpenLive(Live::AfterAnAlbum));
                    r.subtitle = after_album_name(next.on).to_string();
                    r.explained = Some(Explained::AfterAnAlbum);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(filter) = &self.filter {
                    let mut r = plain("DAC Filter", Action::OpenLive(Live::Filter));
                    r.subtitle = filter.chosen.title().to_string();
                    r.explained = Some(Explained::DacFilter);
                    r.chevron = true;
                    rows.push(r);
                }
                if let Some(nos) = &self.nos {
                    rows.push(nos.row("NOS", Action::Nos, Explained::Nos));
                }
                (Live::Sound, "Sound".to_string(), rows)
            }
            Live::VolumeLimit => {
                let now = self.loudest();
                let mut rows = Vec::new();
                for most in VOLUME_LIMITS {
                    let mut r = plain(&limit_name(most), Action::VolumeLimit(most));
                    if most == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::VolumeLimit, "Volume Limit".to_string(), rows)
            }
            Live::AfterAnAlbum => {
                let now = self.next_album.as_ref().map(|next| next.on);
                let mut rows = Vec::new();
                for on in [false, true] {
                    let mut r = plain(after_album_name(on), Action::NextAlbum(on));
                    if Some(on) == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::AfterAnAlbum, "After an Album".to_string(), rows)
            }
            Live::Crossfade => {
                let now = self.crossfade.as_ref().map(|fade| fade.seconds);
                let mut rows = Vec::new();
                for seconds in CROSSFADES {
                    let mut r = plain(&crossfade_name(seconds), Action::Crossfade(seconds));
                    if Some(seconds) == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::Crossfade, "Crossfade".to_string(), rows)
            }
            Live::Balance => {
                let at = self.balance();
                let mut slider = plain("", Action::None);
                slider.slider = Some(at);
                let mut center = plain("Center", Action::Center);
                center.tone = if at == Balance::default() {
                    Tone::Muted
                } else {
                    Tone::Action
                };
                let rows = vec![slider, muted(&at.says()), center];
                (Live::Balance, "Balance".to_string(), rows)
            }
            Live::Equalizer => {
                let mut rows = Vec::new();
                if let Some(now) = self.equalizer() {
                    let mut add = |name: &str, preset: Option<usize>| {
                        let mut r = plain(name, Action::Preset(preset));
                        r.chevron = preset.is_some_and(|n| now.is_own(n));
                        if preset == now.chosen() {
                            r.tone = Tone::Action;
                            focus = rows.len();
                        }
                        rows.push(r);
                    };
                    add(equalizer::OFF, None);
                    for (n, name) in now.names().enumerate() {
                        add(name, Some(n));
                    }
                    if now.has_room() {
                        rows.push(plain(equalizer::NEW, Action::NewPreset));
                    }
                }
                (Live::Equalizer, "Equalizer".to_string(), rows)
            }
            Live::Bands => {
                let name = self.equalizer().map_or("", Equalizer::name);
                let rows = vec![
                    plain("Reset", Action::Flat),
                    plain("Options", Action::OpenLive(Live::Preset)),
                ];
                (Live::Bands, name.to_string(), rows)
            }
            Live::Preset => {
                let curve = self.equalizer().and_then(Equalizer::curve);
                let mut ten = plain("Ten Bands", Action::TenBands);
                ten.switch = Some(if curve.is_some_and(|curve| curve.is_ten()) {
                    Switch::On
                } else {
                    Switch::Off
                });
                let mut delete = plain("Delete Preset", Action::DeletePreset);
                delete.tone = Tone::Danger;
                let rows = vec![ten, plain("Rename", Action::RenamePreset), delete];
                (Live::Preset, "Options".to_string(), rows)
            }
            Live::StartVolume => {
                let now = self.start_volume.as_ref().map(|start| start.at);
                let mut rows = Vec::new();
                for at in START_VOLUMES {
                    let mut r = plain(&start_name(at), Action::StartVolume(at));
                    if Some(at) == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::StartVolume, "Starting Volume".to_string(), rows)
            }
            Live::Filter => {
                let now = self.filter.as_ref().map(|f| f.chosen);
                // Without oversampling the DAC uses none of them.
                let mut rows = vec![muted(match &self.nos {
                    Some(nos) if nos.on => "Not used while NOS is on",
                    _ => "For wired headphones",
                })];
                for choice in DacFilter::ALL {
                    let mut r = plain(choice.title(), Action::Filter(choice));
                    r.subtitle = choice.says().to_string();
                    if Some(choice) == now {
                        r.tone = Tone::Action;
                        focus = rows.len();
                    }
                    rows.push(r);
                }
                (Live::Filter, "DAC Filter".to_string(), rows)
            }
            Live::Updates => {
                let online = self
                    .wifi_seen
                    .as_ref()
                    .is_some_and(|w| w.connected().is_some());
                let rows = self.updates_seen.as_ref();
                let rows = rows.map(|state| update_rows(state, online, self.low_seen));
                (
                    Live::Updates,
                    "Software Update".to_string(),
                    rows.unwrap_or_default(),
                )
            }
            Live::Notes(lines) => {
                let rows = lines.iter().map(|line| {
                    let mut r = plain(line, Action::None);
                    r.tone = Tone::Text;
                    r
                });
                let rows = rows.collect();
                (Live::Notes(lines), "What's New".to_string(), rows)
            }
            Live::Before => {
                let before = self.updates_seen.as_ref().and_then(|u| u.before.clone());
                let mut r = plain("Go Back and Restart", Action::Update(Update::GoBack));
                r.subtitle = "Your music and settings stay".to_string();
                r.tone = Tone::Danger;
                let mut rows = vec![r, plain("Cancel", Action::Cancel)];
                if before.is_none() {
                    rows.remove(0);
                }
                let title = format!("DACOS {}", before.unwrap_or_default());
                (Live::Before, title, rows)
            }
            Live::Panel => {
                let rows = vec![
                    switch_row(state),
                    plain("Play", Action::Toggle),
                    wifi_switch(self.wifi_seen.as_ref()),
                    plain("Settings", Action::OpenLive(Live::Settings)),
                    plain("Brightness", Action::Brightness),
                ];
                (Live::Panel, String::new(), rows)
            }
            Live::Bluetooth => {
                let mut rows = vec![switch_row(state)];
                if state.power.is_on() {
                    rows.extend(device_rows(&state.devices, false));
                    rows.push(if state.scanning || state.power == Power::TurningOn {
                        muted("Searching…")
                    } else {
                        let mut r = plain("Search Again", Action::Radio(Radio::Search));
                        r.tone = Tone::Action;
                        r
                    });
                }
                if state.power != Power::Unavailable {
                    let mut r = plain("Known Devices", Action::OpenLive(Live::Known));
                    r.chevron = true;
                    if !state.known.is_empty() {
                        r.value = state.known.len().to_string();
                    }
                    rows.push(r);
                }
                (Live::Bluetooth, "Bluetooth".to_string(), rows)
            }
            Live::Known => {
                let mut rows = device_rows(&state.known, true);
                if rows.is_empty() {
                    rows.push(muted("No devices yet"));
                }
                (Live::Known, "Known Devices".to_string(), rows)
            }
            Live::Device(last) => {
                // As it stands now, if it is still remembered.
                let now = state.known.iter().find(|d| d.id == last.id);
                let device = now.cloned().unwrap_or(last);
                let fact = |title: &str, value: &str| {
                    let mut r = plain(title, Action::None);
                    r.value = value.to_string();
                    r
                };
                let standing = if now.is_none() {
                    "Forgotten"
                } else if !state.power.is_on() {
                    "Bluetooth is off"
                } else {
                    match device.link {
                        Link::New | Link::Paired => "Not connected",
                        other => link_text(other).0,
                    }
                };
                let mut rows = vec![
                    fact("Status", standing),
                    fact("Kind", device.kind.label()),
                    fact("Address", &device.id),
                ];
                if now.is_some() {
                    if state.power == Power::On {
                        let title = match device.link {
                            Link::Connected | Link::Connecting => "Disconnect",
                            Link::New | Link::Paired | Link::Failed => "Connect",
                        };
                        let mut r = plain(title, Action::Radio(Radio::Link(device.id.clone())));
                        r.tone = Tone::Action;
                        rows.push(r);
                    }
                    let action = Action::Radio(Radio::Forget(device.id.clone()));
                    let mut r = plain("Forget This Device", action);
                    r.tone = Tone::Danger;
                    rows.push(r);
                }
                let title = device.name.clone();
                (Live::Device(device), title, rows)
            }
            Live::Wifi => {
                let rows = self.wifi_seen.as_ref().map(wifi_rows);
                (Live::Wifi, "Wi-Fi".to_string(), rows.unwrap_or_default())
            }
            Live::Welcome => {
                let wifi = self.wifi_seen.as_ref();
                let mut rows = wifi.map(wifi_rows).unwrap_or_default();
                if let Some(switch) = rows.first_mut() {
                    switch.subtitle = "Sets the clock".to_string();
                }
                let joined = wifi.is_some_and(|wifi| wifi.connected().is_some());
                let title = if joined {
                    "Continue"
                } else {
                    "Continue Without Wi-Fi"
                };
                let mut r = plain(title, Action::NextStep);
                r.tone = Tone::Action;
                rows.insert(rows.len().min(1), r);
                (Live::Welcome, "Welcome".to_string(), rows)
            }
            Live::Network(last) => {
                let wifi = self.wifi_seen.as_ref();
                let now = wifi.and_then(|w| w.network(&last.id)).cloned();
                let network = now.unwrap_or(last);
                let mut status = plain("Status", Action::None);
                status.value = match network_text(&network).0 {
                    "" | "Saved" => "Not connected",
                    text => text,
                }
                .to_string();
                let mut rows = vec![status];
                let mut add = |title: &str, tone, action| {
                    let mut r = plain(title, action);
                    r.tone = tone;
                    rows.push(r);
                };
                if matches!(network.link, wifi::Link::Connected | wifi::Link::Connecting) {
                    add("Disconnect", Tone::Action, Action::Net(Net::Leave));
                } else {
                    let choose = Net::Choose(network.id.clone());
                    add("Connect", Tone::Action, Action::Net(choose));
                }
                let forget = Net::Forget(network.id.clone());
                add("Forget This Network", Tone::Danger, Action::Net(forget));
                let title = network.name.clone();
                (Live::Network(network), title, rows)
            }
            Live::Clock => {
                let hours = self.hours();
                let rows = clock.map(|clock| clock_rows(clock, hours));
                let mut rows = rows.unwrap_or_default();
                if self.hours.is_some() && !rows.is_empty() {
                    let mut r = plain("24-Hour Time", Action::Hours);
                    let on = hours == Hours::TwentyFour;
                    r.switch = Some(if on { Switch::On } else { Switch::Off });
                    rows.insert(1, r);
                }
                if self.setting_up() && !rows.is_empty() {
                    // The zone has just been chosen.
                    rows.remove(0);
                    let mut r = plain("Done", Action::NextStep);
                    r.tone = Tone::Action;
                    rows.push(r);
                }
                (Live::Clock, "Date & Time".to_string(), rows)
            }
            Live::Choose(part) => {
                let (title, rows, now) =
                    choices(part, clock.map(clock::State::local), self.hours());
                focus = now;
                (Live::Choose(part), title.to_string(), rows)
            }
            Live::Regions => {
                let zone = clock.and_then(|c| c.zone.as_deref()).unwrap_or_default();
                let mut rows = Vec::new();
                for (at, (region, name)) in clock::REGIONS.into_iter().enumerate() {
                    let mut r = plain(name, Action::OpenLive(Live::Places(region)));
                    r.chevron = true;
                    if zone.split('/').next() == Some(region) {
                        r.tone = Tone::Action;
                        focus = at;
                    }
                    rows.push(r);
                }
                (Live::Regions, "Time Zone".to_string(), rows)
            }
            Live::Places(region) => {
                let zone = clock.and_then(|c| c.zone.as_deref()).unwrap_or_default();
                let mut places: Vec<_> = clock::zones()
                    .filter(|z| z.split('/').next() == Some(region))
                    .map(|z| (clock::place(z), z))
                    .collect();
                places.sort();
                let mut rows = Vec::new();
                for (at, (place, name)) in places.into_iter().enumerate() {
                    let mut r = plain(&place, Action::SetZone(name));
                    if name == zone {
                        r.tone = Tone::Action;
                        focus = at;
                    }
                    rows.push(r);
                }
                let title = clock::REGIONS.iter().find(|(r, _)| *r == region);
                let title = title.map_or(region, |(_, name)| name).to_string();
                (Live::Places(region), title, rows)
            }
        };
        let mut page = ListPage {
            title,
            large_title: live == Live::Welcome,
            rows,
            focus,
            // A song can be said not to be for the mix that is playing.
            mix: self.queue_mix.filter(|_| live == Live::Queue),
            from: PlayedFrom::Library,
            text: matches!(live, Live::Notes(_)),
            live: Some(live),
            target: None,
        };
        tone_rows(&self.taste, &self.catalog, &mut page);
        page
    }

    /// Opens the queue, from Now Playing: the songs in the order they are
    /// played in, with the focus on the one that is on.
    pub fn open_queue(&mut self) -> Effect {
        if !matches!(self.page(), Page::NowPlaying) || self.player.state().track.is_none() {
            return Effect::None;
        }
        self.queue_seen = self.player.queue_version();
        let state = self.player.state();
        self.queue_place = (state.queue_index, state.up_next);
        self.open_live(Live::Queue)
    }

    /// Goes up whenever the player has another queue, or another order of it,
    /// that the listener did not make by adding, removing or moving a song.
    pub fn queue_version(&self) -> u64 {
        self.queue_turns
    }

    /// Makes the queue's page again, wherever it is on the stack, if the
    /// player has another queue or plays it in another order. All of it is
    /// another list then, so the focus goes to the song that is on.
    fn follow_queue(&mut self) {
        let version = self.player.queue_version();
        let state = self.player.state();
        let place = (state.queue_index, state.up_next);
        if version == self.queue_seen {
            // The same songs, but the names over them may have to move, and
            // the one that is on has no handle.
            if place != self.queue_place {
                self.remake_queue(false);
            }
            return;
        }
        self.queue_seen = version;
        // A song of Up Next that was heard has gone. That is the same list.
        let open = |p: &&Page| p.list().is_some_and(ListPage::is_queue);
        let was = self.stack.iter().find(open).and_then(Page::list);
        let was = was.map_or(Vec::new(), |list| {
            let songs = list.rows.iter().filter(|row| row.place().is_some());
            songs.filter_map(|row| row.track).collect()
        });
        let len = state.queue_len;
        let now: Vec<TrackId> = (0..len).filter_map(|at| self.player.queued(at)).collect();
        let (at, _) = self.queue_place;
        let heard = was.len() == now.len() + 1
            && was.get(..at) == now.get(..at)
            && was.get(at + 1..) == now.get(at..);
        if !heard {
            self.queue_turns += 1;
        }
        self.remake_queue(!heard);
    }

    /// Shows Now Playing, if anything is loaded.
    pub fn open_now_playing(&mut self) -> Effect {
        if self.player.state().track.is_none() || matches!(self.page(), Page::NowPlaying) {
            return Effect::None;
        }
        // The queue was opened from it and lies over it, perhaps with the
        // page of one of its songs on top.
        let queue = |p: &Page| p.list().is_some_and(ListPage::is_queue);
        let songs = |p: &Page| matches!(p, Page::List(l) if l.live.is_none() && l.target.is_none());
        if let Some(level) = self.stack.iter().rposition(queue)
            && self.stack[level + 1..].iter().all(songs)
        {
            self.stack.truncate(level);
            return Effect::Popped;
        }
        self.stack.push(Page::NowPlaying);
        Effect::Pushed
    }

    pub fn back(&mut self) -> Effect {
        if self.explained().is_some() {
            self.explained = None;
            return Effect::Changed;
        }
        if !self.can_go_back() {
            return Effect::None;
        }
        self.stack.pop();
        if self.stack.len() == 1 {
            self.search = None;
            self.best.clear();
            self.nearly.clear();
            // Home shows a "Now Playing" row once something is loaded.
            let focus_title = self.stack[0]
                .list()
                .and_then(|l| l.rows.get(l.focus))
                .map(|r| r.title.clone());
            let mut home = self.home();
            if let Some(title) = focus_title {
                home.focus = home.rows.iter().position(|r| r.title == title).unwrap_or(0);
            }
            self.stack[0] = Page::List(home);
        }
        Effect::Popped
    }

    fn changed(&mut self, f: impl FnOnce(&mut dyn Player)) -> Effect {
        f(self.player.as_mut());
        Effect::Changed
    }

    fn home(&self) -> ListPage {
        let mut rows = Vec::new();
        if self.player.state().track.is_some() {
            rows.push(row("Now Playing", "", true, None, None, Action::NowPlaying));
        }
        for mix in self.catalog.mixes() {
            rows.push(row(
                &mix.title,
                &mix.subtitle,
                true,
                Some(mix.tint),
                None,
                Action::Open(Target::Mix(mix.slot)),
            ));
        }
        // Once there is a song liked.
        if self
            .taste
            .liked()
            .iter()
            .any(|&t| self.catalog.track(t).is_some())
        {
            let liked = Action::OpenLive(Live::Liked);
            rows.push(row("Liked Songs", "", true, None, None, liked));
        }
        for (title, target) in [
            ("Artists", Target::Artists),
            ("Albums", Target::Albums),
            ("Songs", Target::Songs),
        ] {
            rows.push(row(title, "", true, None, None, Action::Open(target)));
        }
        if self.add_music.is_some() {
            let add = Action::OpenLive(Live::Add(AddPage::Root));
            rows.push(row("Add Music", "", true, None, None, add));
        }
        // The last row: `follow` finds it there.
        let settings = Action::OpenLive(Live::Settings);
        let mut settings = row("Settings", "", true, None, None, settings);
        settings.badge = self.update_waits();
        rows.push(settings);
        ListPage {
            title: "Today".to_string(),
            large_title: true,
            rows,
            focus: 0,
            mix: None,
            from: PlayedFrom::Library,
            text: false,
            live: None,
            target: None,
        }
    }

    fn list_for(&self, target: Target) -> ListPage {
        let c = &self.catalog;
        let track_row = |id: TrackId, with_artist: bool| song_row(c, id, with_artist);
        let (title, rows): (String, Vec<Row>) = match target {
            Target::Artists => (
                "Artists".into(),
                c.artists()
                    .iter()
                    .map(|a| {
                        row(
                            &a.name,
                            "",
                            true,
                            None,
                            None,
                            Action::Open(Target::Artist(a.id)),
                        )
                    })
                    .collect(),
            ),
            Target::Albums => (
                "Albums".into(),
                c.albums()
                    .iter()
                    .map(|a| {
                        let action = Action::Open(Target::Album(a.id));
                        row(
                            &a.title,
                            c.artist_name(a.artist),
                            true,
                            Some(a.tint),
                            None,
                            action,
                        )
                        .with_cover(a.id)
                    })
                    .collect(),
            ),
            Target::Songs => (
                "Songs".into(),
                c.tracks().iter().map(|t| track_row(t.id, true)).collect(),
            ),
            Target::Artist(id) => (
                c.artist_name(id).to_string(),
                c.albums_by(id)
                    .map(|a| {
                        let action = Action::Open(Target::Album(a.id));
                        row(
                            &a.title,
                            &a.year.to_string(),
                            true,
                            Some(a.tint),
                            None,
                            action,
                        )
                        .with_cover(a.id)
                    })
                    .collect(),
            ),
            Target::Album(id) => (
                c.album(id).map_or(String::new(), |a| a.title.clone()),
                c.tracks_on(id).map(|t| track_row(t.id, false)).collect(),
            ),
            Target::Mix(slot) => {
                let mix = c.mix(slot);
                (
                    mix.map_or(String::new(), |m| m.title.clone()),
                    mix.map_or(Vec::new(), |m| {
                        m.tracks.iter().map(|&t| track_row(t, true)).collect()
                    }),
                )
            }
        };
        let mut page = ListPage {
            title,
            large_title: false,
            rows,
            focus: 0,
            mix: match target {
                Target::Mix(slot) => Some(slot),
                _ => None,
            },
            from: match target {
                Target::Mix(slot) => PlayedFrom::Mix(slot),
                Target::Album(_) => PlayedFrom::Album,
                _ => PlayedFrom::Library,
            },
            text: false,
            live: None,
            target: Some(target),
        };
        tone_rows(&self.taste, &self.catalog, &mut page);
        page
    }
}

/// How many of what was found show over the keys.
const BEST: usize = 2;
/// How many that were only nearly typed are in the list.
const NEARLY: usize = 10;
const DID_YOU_MEAN: &str = "Did you mean";

/// A row for something found. Rows of all kinds are in one list, so each says
/// what it is; a song has its artist, as everywhere.
fn found_row(c: &Catalog, found: Found) -> Option<Row> {
    Some(match found {
        Found::Artist(id) => {
            let open = Action::Open(Target::Artist(id));
            row(&c.artist(id)?.name, "Artist", true, None, None, open)
        }
        Found::Album(id) => {
            let album = c.album(id)?;
            let by = format!("Album · {}", c.artist_name(album.artist));
            let open = Action::Open(Target::Album(id));
            row(&album.title, &by, true, Some(album.tint), None, open).with_cover(id)
        }
        Found::Song(id) => {
            c.track(id)?;
            song_row(c, id, true)
        }
    })
}

/// How many songs in a row are passed over at most, so that a queue of
/// nothing but hidden songs cannot keep the app busy.
const PASS_AT_MOST: usize = 500;
/// The last place in a song that can be chosen is this long before its end,
/// so that going there is never a skip.
const BEFORE_END_MS: u32 = 2_000;

/// A song of the queue being moved by a finger.
#[derive(Debug, Clone)]
struct Carried {
    /// The row it was taken from, and the one it is on now.
    from: usize,
    row: usize,
}

/// A place being chosen in a song.
#[derive(Debug, Clone, Copy)]
struct Choosing {
    /// The song, and where in the queue.
    at: (TrackId, usize),
    to_ms: Option<u32>,
}

/// How long after Previous the real player may take to say it went back.
const BACKWARDS_MS: u32 = 2_000;

/// Greys the rows of hidden songs, of songs that are not for the page's mix,
/// and of hidden artists; and the others not.
fn tone_rows(taste: &Taste, catalog: &Catalog, list: &mut ListPage) {
    for row in &mut list.rows {
        let barred = match (&row.action, row.track) {
            (Action::PlayHere | Action::PlayAt(_), Some(track)) => {
                taste.bars(catalog, track, list.mix)
            }
            (Action::Open(Target::Artist(artist)), _) => taste.hid_artist(*artist),
            _ => continue,
        };
        row.tone = match (barred, row.tone) {
            (true, Tone::Normal) => Tone::Muted,
            (false, Tone::Muted) => Tone::Normal,
            (_, tone) => tone,
        };
    }
}

/// Where the row at `at` in `before` is in `now`: the one that does the same.
/// If it is gone, the next one after it that is not.
fn row_now(before: &[Row], at: usize, now: &[Row]) -> usize {
    let same = |a: &Row, b: &Row| a.track == b.track && a.action == b.action;
    before
        .iter()
        .skip(at)
        .find_map(|row| now.iter().position(|r| same(r, row)))
        .unwrap_or_else(|| at.min(now.len().saturating_sub(1)))
}

fn row(
    title: &str,
    subtitle: &str,
    chevron: bool,
    tint: Option<Tint>,
    track: Option<TrackId>,
    action: Action,
) -> Row {
    Row {
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        chevron,
        tint,
        dot: false,
        cover: None,
        picture: None,
        track,
        value: String::new(),
        tone: Tone::Normal,
        switch: None,
        mark: None,
        badge: false,
        progress: None,
        slider: None,
        handle: false,
        explained: None,
        action,
    }
}

/// A song's row, which plays it; with its artist and cover, except inside
/// its album, where every row would show the same.
fn song_row(c: &Catalog, id: TrackId, with_artist: bool) -> Row {
    let t = c.track(id).expect("row tracks come from the catalogue");
    let tint = if with_artist {
        c.album(t.album).map(|a| a.tint)
    } else {
        None
    };
    let subtitle = if with_artist {
        c.artist_name(t.artist)
    } else {
        ""
    };
    let row = row(
        &t.title,
        subtitle,
        false,
        tint,
        Some(t.id),
        Action::PlayHere,
    );
    if with_artist {
        row.with_cover(t.album)
    } else {
        row
    }
}

/// A row that only says something: nothing happens when it is chosen.
pub(crate) fn fact(title: &str, value: String) -> Row {
    let mut r = plain(title, Action::None);
    r.value = value;
    r
}

/// A row with a title and nothing else.
fn plain(title: &str, action: Action) -> Row {
    row(title, "", false, None, None, action)
}

/// Something said in a list that is not there to be chosen.
fn muted(title: &str) -> Row {
    let mut r = plain(title, Action::None);
    r.tone = Tone::Muted;
    r
}

/// The Bluetooth switch: on the Bluetooth page, and a round button on
/// the panel.
fn switch_row(state: &bluetooth::State) -> Row {
    let mut r = plain("Bluetooth", Action::Radio(Radio::Power));
    r.switch = match state.power {
        Power::Unavailable => {
            r.value = "Not available".into();
            r.tone = Tone::Muted;
            r.action = Action::None;
            None
        }
        Power::Off => Some(Switch::Off),
        Power::TurningOn | Power::On => Some(Switch::On),
    };
    r
}

/// The way into the Bluetooth page, with how Bluetooth stands.
fn bluetooth_row(state: &bluetooth::State) -> Row {
    let mut r = plain("Bluetooth", Action::OpenLive(Live::Bluetooth));
    r.chevron = true;
    r.value = match state.power {
        Power::Unavailable => "Not available",
        Power::Off => "Off",
        Power::TurningOn | Power::On => state.connected().map_or("On", |d| &d.name),
    }
    .to_string();
    r
}

/// The way into the Wi-Fi page, with how Wi-Fi stands.
fn wifi_row(state: &wifi::State) -> Row {
    let mut r = plain("Wi-Fi", Action::OpenLive(Live::Wifi));
    r.chevron = true;
    r.value = match state.power {
        Power::Unavailable => "Not available",
        Power::Off => "Off",
        Power::TurningOn | Power::On => state.connected().map_or("On", |n| &n.name),
    }
    .to_string();
    r
}

/// A version without what says which build of it it is.
fn number(version: &str) -> &str {
    version.split(['+', ' ']).next().unwrap_or(version)
}

/// Software Update: the version it is about and how that stands, what can be
/// done now, and what can be set.
fn update_rows(state: &updates::State, online: bool, low: bool) -> Vec<Row> {
    let act = |title: &str, asked: Update| {
        let mut r = plain(title, Action::Update(asked));
        r.tone = Tone::Action;
        r
    };
    let version = match &state.offer {
        Some(offer) => &offer.version,
        None => number(&state.version),
    };
    let mut head = plain(&format!("DACOS {version}"), Action::None);
    (head.subtitle, head.tone) = match (&state.stage, &state.offer, &state.unfit) {
        (Stage::Looking, ..) => ("Looking for updates…".to_string(), Tone::Normal),
        (Stage::Downloading(percent), ..) => (format!("Downloading… {percent}%"), Tone::Normal),
        (Stage::Ready, ..) => ("Downloaded and checked".to_string(), Tone::Good),
        (Stage::Failed(trouble), ..) => (trouble_text(trouble), Tone::Bad),
        (Stage::Rest, Some(offer), _) => {
            let megabytes = (offer.bytes as f64 / 1e6).round();
            (format!("New · {megabytes} MB"), Tone::Good)
        }
        (Stage::Rest, None, Some(unfit)) => (format!("{unfit} didn't work here"), Tone::Normal),
        (Stage::Rest, None, None) if state.looked.is_some() => {
            ("Up to date".to_string(), Tone::Normal)
        }
        (Stage::Rest, None, None) => ("The version in use".to_string(), Tone::Normal),
    };
    if let Stage::Downloading(percent) = state.stage {
        head.progress = Some(percent);
    }
    let mut rows = vec![head];
    let busy = matches!(state.stage, Stage::Looking | Stage::Downloading(_));
    match (&state.stage, &state.offer) {
        (Stage::Looking, _) => {}
        (Stage::Downloading(_), _) => rows.push(act("Stop", Update::Stop)),
        (Stage::Ready, _) if low => {
            let mut r = muted("Restart and Install");
            r.subtitle = "Low battery: plug in the cable".to_string();
            rows.push(r);
        }
        (Stage::Ready, _) => {
            let mut r = act("Restart and Install", Update::Install);
            r.subtitle = "Takes a few seconds".to_string();
            rows.push(r);
        }
        _ if !online => {
            let mut r = plain("Connect to Wi-Fi", Action::OpenLive(Live::Wifi));
            r.tone = Tone::Action;
            r.chevron = true;
            rows.push(r);
        }
        (Stage::Failed(_), Some(_)) => rows.push(act("Try Again", Update::Download)),
        (Stage::Rest, Some(_)) => rows.push(act("Download", Update::Download)),
        (_, None) => rows.push(act("Look Now", Update::Look)),
    }
    if state.offer.as_ref().is_some_and(|o| !o.notes.is_empty()) {
        let mut r = plain("What's New", Action::Update(Update::Notes));
        r.chevron = true;
        rows.push(r);
    }
    let mut r = plain("Look by Itself", Action::Update(Update::ByItself));
    r.subtitle = "Once a day, on Wi-Fi".to_string();
    r.switch = Some(if state.by_itself {
        Switch::On
    } else {
        Switch::Off
    });
    rows.push(r);
    if let Some(before) = state.before.as_ref().filter(|_| !busy) {
        let mut r = plain(
            &format!("Go Back to {before}"),
            Action::OpenLive(Live::Before),
        );
        r.chevron = true;
        rows.push(r);
    }
    rows
}

fn trouble_text(trouble: &Trouble) -> String {
    match trouble {
        Trouble::NoAnswer => "No answer".to_string(),
        Trouble::NotGenuine => "Could not be checked".to_string(),
        Trouble::NoRoom(megabytes) => format!("{megabytes} MB more needed on the card"),
        Trouble::Card => "The card cannot be written".to_string(),
    }
}

/// How a network stands, as it is said under its name.
fn network_text(network: &wifi::Network) -> (&'static str, Tone) {
    match (network.link, network.lock) {
        (_, Lock::Unsupported) => ("Not supported", Tone::Muted),
        (wifi::Link::New, _) => ("", Tone::Normal),
        (wifi::Link::Saved, _) => ("Saved", Tone::Normal),
        (wifi::Link::Connecting, _) => ("Connecting…", Tone::Normal),
        (wifi::Link::Connected, _) => ("Connected", Tone::Good),
        (wifi::Link::Failed, _) => ("Couldn't connect", Tone::Bad),
        (wifi::Link::WrongPassword, _) => ("Wrong password", Tone::Bad),
    }
}

/// The Wi-Fi switch: on the Wi-Fi page, and a round button on the panel.
fn wifi_switch(state: Option<&wifi::State>) -> Row {
    let mut r = plain("Wi-Fi", Action::Net(Net::Power));
    r.switch = match state.map_or(Power::Unavailable, |s| s.power) {
        Power::Unavailable => {
            r.value = "Not available".into();
            r.tone = Tone::Muted;
            r.action = Action::None;
            None
        }
        Power::Off => Some(Switch::Off),
        Power::TurningOn | Power::On => Some(Switch::On),
    };
    r
}

/// The switch, and while it is on the networks, the one that is joined first.
fn wifi_rows(state: &wifi::State) -> Vec<Row> {
    let mut rows = vec![wifi_switch(Some(state))];
    if !state.power.is_on() {
        return rows;
    }
    let joined = |n: &&wifi::Network| n.link == wifi::Link::Connected;
    let (first, rest): (Vec<_>, Vec<_>) = state.networks.iter().partition(joined);
    for network in first.into_iter().chain(rest) {
        let (text, tone) = network_text(network);
        let action = match network.lock {
            Lock::Unsupported => Action::None,
            _ => Action::Net(Net::Choose(network.id.clone())),
        };
        let mut r = row(&network.name, text, false, None, None, action);
        r.tone = tone;
        // Most have a password and can be heard well enough: only the other
        // kind is worth a word.
        r.value = match (network.lock, network.bars) {
            (_, 0) => "Weak",
            (Lock::Open, _) => "Open",
            _ => "",
        }
        .to_string();
        rows.push(r);
    }
    rows.push(if state.scanning || state.power == Power::TurningOn {
        muted("Searching…")
    } else {
        let mut r = plain("Search Again", Action::Net(Net::Search));
        r.tone = Tone::Action;
        r
    });
    rows
}

/// The way into Date & Time, with the time.
fn clock_row(clock: &clock::State, hours: Hours) -> Row {
    let mut r = plain("Date & Time", Action::OpenLive(Live::Clock));
    r.chevron = true;
    r.value = clock
        .text_in(hours)
        .unwrap_or_else(|| "Not set".to_string());
    r
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The zone, and each part of the date and the time with what it is now.
fn clock_rows(clock: &clock::State, hours: Hours) -> Vec<Row> {
    let now = clock.local();
    let zone = clock.zone.as_deref();
    [
        (
            "Time Zone",
            zone.map_or("Not chosen".to_string(), clock::place),
            Live::Regions,
        ),
        ("Year", now.year.to_string(), Live::Choose(Part::Year)),
        (
            "Month",
            MONTHS[now.month as usize - 1].to_string(),
            Live::Choose(Part::Month),
        ),
        ("Day", now.day.to_string(), Live::Choose(Part::Day)),
        ("Hour", hours.hour(now.hour), Live::Choose(Part::Hour)),
        (
            "Minute",
            format!("{:02}", now.minute),
            Live::Choose(Part::Minute),
        ),
    ]
    .map(|(title, value, live)| {
        let mut r = plain(title, Action::OpenLive(live));
        r.chevron = true;
        r.value = value;
        r
    })
    .to_vec()
}

/// Everything a part of the date or the time can be, with the one it is now
/// in colour, and that one's place in the list.
fn choices(part: Part, now: Option<clock::Local>, hours: Hours) -> (&'static str, Vec<Row>, usize) {
    let days = now.map_or(31, |now| clock::month_length(now.year, now.month));
    let (title, range) = match part {
        Part::Year => ("Year", clock::YEARS),
        Part::Month => ("Month", 1..=12),
        Part::Day => ("Day", 1..=days as i32),
        Part::Hour => ("Hour", 0..=23),
        Part::Minute => ("Minute", 0..=59),
    };
    let now = now.map(|now| match part {
        Part::Year => now.year,
        Part::Month => now.month as i32,
        Part::Day => now.day as i32,
        Part::Hour => now.hour as i32,
        Part::Minute => now.minute as i32,
    });
    let mut focus = 0;
    let rows = range.enumerate().map(|(at, value)| {
        let text = match part {
            Part::Month => MONTHS[value as usize - 1].to_string(),
            Part::Minute => format!("{value:02}"),
            Part::Hour => hours.hour(value as u32),
            _ => value.to_string(),
        };
        let mut r = plain(&text, Action::SetClock(part, value));
        if now == Some(value) {
            r.tone = Tone::Action;
            focus = at;
        }
        r
    });
    let rows = rows.collect();
    (title, rows, focus)
}

/// How a device stands, as it is said under its name.
fn link_text(link: Link) -> (&'static str, Tone) {
    match link {
        Link::New => ("", Tone::Normal),
        Link::Paired => ("Not connected", Tone::Normal),
        Link::Connecting => ("Connecting…", Tone::Normal),
        Link::Connected => ("Connected", Tone::Good),
        Link::Failed => ("Couldn't connect", Tone::Bad),
    }
}

/// A row for each device, the connected one first. Choosing one connects to
/// it or lets it go, or, with `open`, shows what is known about it.
fn device_rows(devices: &[bluetooth::Device], open: bool) -> Vec<Row> {
    let (first, rest): (Vec<_>, Vec<_>) = devices.iter().partition(|d| d.link == Link::Connected);
    first
        .into_iter()
        .chain(rest)
        .map(|device| {
            let action = if open {
                Action::OpenLive(Live::Device(device.clone()))
            } else {
                Action::Radio(Radio::Link(device.id.clone()))
            };
            let (text, tone) = link_text(device.link);
            let mut r = row(&device.name, text, open, None, None, action);
            r.tone = tone;
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrivals::Found;
    use crate::catalog::demo;
    use crate::player::FakePlayer;

    fn app() -> App {
        App::new(demo(), Box::new(FakePlayer::new()))
    }

    fn list(app: &App) -> &ListPage {
        app.page().list().expect("expected a list")
    }

    fn focus_on(app: &mut App, title: &str) {
        let index = list(app)
            .rows
            .iter()
            .position(|r| r.title == title)
            .expect(title);
        while list(app).focus < index {
            assert_eq!(app.handle(Command::Down), Effect::Changed);
        }
        while list(app).focus > index {
            assert_eq!(app.handle(Command::Up), Effect::Changed);
        }
    }

    #[test]
    fn home_lists_mixes_then_the_library() {
        let app = app();
        let home = list(&app);
        assert!(home.large_title);
        let titles: Vec<&str> = home.rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(
            &titles[..4],
            [
                "Hard Bop · Modal",
                "Dream Pop · Shoegaze",
                "Trip Hop · Downtempo",
                "Ambient · Drone"
            ]
        );
        assert_eq!(&titles[4..], ["Artists", "Albums", "Songs", "Settings"]);
        assert_eq!(app.context(), Context::List);
    }

    fn type_in(app: &mut App, text: &str) {
        for c in text.chars() {
            let key = if c == ' ' { Key::Space } else { Key::Char(c) };
            assert_eq!(app.press_key(key), Effect::Changed);
        }
    }

    #[test]
    fn a_search_shows_its_best_and_then_all_of_it() {
        let mut app = app();
        assert_eq!(app.open_search(), Effect::Pushed);
        assert_eq!(app.press_key(Key::Join), Effect::None, "nothing is typed");
        type_in(&mut app, "night f");
        assert_eq!(
            app.best_found()[0],
            ("Night Ferry".to_string(), "Artist".to_string())
        );

        // The key opens the list: the artist, then their albums and songs.
        assert_eq!(app.press_key(Key::Join), Effect::Pushed);
        let page = list(&app).clone();
        assert_eq!(page.title, "night f");
        assert_eq!(page.rows[0].title, "Night Ferry");
        assert!(page.rows[1].subtitle.starts_with("Album · "));
        let ferry = app.catalog().artists().iter();
        let ferry = ferry.clone().find(|a| a.name == "Night Ferry").unwrap().id;
        let songs = app.catalog().tracks().iter().filter(|t| t.artist == ferry);
        assert_eq!(tracks_listed(&app).len(), songs.count());

        // A song plays from there, in a queue of the songs that were found.
        let at = page.rows.iter().position(|r| r.track.is_some()).unwrap();
        assert_eq!(app.activate(at), Effect::Pushed);
        let state = app.player_state();
        assert_eq!(state.track, page.rows[at].track);
        assert_eq!(state.queue_len, tracks_listed_on(&page).len());

        // Going back leads through the list to what was typed.
        app.back();
        assert_eq!(list(&app).title, "night f");
        app.back();
        let Page::Keyboard(typed) = app.page() else {
            panic!("the keyboard");
        };
        assert_eq!(typed.text(), "night f");
        assert!(!app.best_found().is_empty());
        app.back();
        assert!(app.best_found().is_empty(), "it is over");
        assert_eq!(list(&app).title, "Today");
    }

    fn tracks_listed_on(page: &ListPage) -> Vec<TrackId> {
        page.rows.iter().filter_map(|r| r.track).collect()
    }

    #[test]
    fn the_best_of_a_search_open_and_play_at_once() {
        let mut app = app();
        let song = app.catalog().tracks()[40].clone();
        let artist = app.catalog().artist_name(song.artist).to_lowercase();
        app.open_search();
        type_in(&mut app, &format!("{} {artist}", song.title.to_lowercase()));
        assert_eq!(app.best_found()[0].0, song.title);
        assert_eq!(app.open_found(0), Effect::Pushed);
        assert_eq!(*app.page(), Page::NowPlaying);
        let playing = app.player_state().track.unwrap();
        assert_eq!(app.catalog().track(playing).unwrap().title, song.title);

        // An artist opens; there is nothing where nothing was found.
        app.back();
        while app.press_key(Key::Delete) == Effect::Changed && !app.best_found().is_empty() {}
        type_in(&mut app, "low tide");
        assert_eq!(app.open_found(0), Effect::Pushed);
        assert_eq!(list(&app).title, "Low Tide Choir");
        app.back();
        type_in(&mut app, "zzz");
        assert_eq!(app.open_found(0), Effect::None);
        assert_eq!(app.press_key(Key::Join), Effect::None);
        let Page::Keyboard(typed) = app.page() else {
            panic!("the keyboard");
        };
        assert_eq!((typed.hint(), typed.can_join()), ("No results", false));
    }

    #[test]
    fn a_song_that_comes_while_searching_is_found() {
        let (send, news) = std::sync::mpsc::channel();
        let mut app = app().with_arrivals(Box::new(news));
        app.open_search();
        type_in(&mut app, "brand");
        assert!(app.best_found().is_empty());
        let c = demo();
        let mut tracks = c.tracks().to_vec();
        tracks.push(crate::catalog::Track {
            id: 9_999,
            title: "Brand New".into(),
            ..tracks[0].clone()
        });
        let arrival = Arrival {
            catalog: Catalog::new(
                c.artists().to_vec(),
                c.albums().to_vec(),
                tracks,
                c.mixes().to_vec(),
            ),
            albums: Vec::new(),
            mixes: Mixes::Same,
        };
        send.send(arrival).unwrap();
        app.tick(16);
        app.take_in(&mut [0, 0]).unwrap();
        assert_eq!(app.best_found()[0].0, "Brand New");
        assert_eq!(app.press_key(Key::Join), Effect::Pushed);
        assert_eq!(tracks_listed(&app), [9_999]);
    }

    #[test]
    fn focus_stops_at_both_ends() {
        let mut app = app();
        assert_eq!(app.handle(Command::Up), Effect::None);
        let last = list(&app).rows.len() - 1;
        for _ in 0..last {
            assert_eq!(app.handle(Command::Down), Effect::Changed);
        }
        assert_eq!(app.handle(Command::Down), Effect::None);
        assert_eq!(list(&app).focus, last);
    }

    #[test]
    fn drill_down_to_a_track_with_buttons_only_and_come_back() {
        let mut app = app();
        focus_on(&mut app, "Artists");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Artists");

        focus_on(&mut app, "Marrow Lake");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Marrow Lake");

        assert_eq!(app.handle(Command::Select), Effect::Pushed, "first album");
        app.handle(Command::Down);
        app.handle(Command::Down);
        let wanted = list(&app).rows[2].track.unwrap();
        assert_eq!(
            app.handle(Command::Select),
            Effect::Pushed,
            "plays and shows Now Playing"
        );

        assert_eq!(*app.page(), Page::NowPlaying);
        assert_eq!(app.context(), Context::NowPlaying);
        let np = app.now_playing().unwrap();
        assert_eq!(np.state.track, Some(wanted));
        assert_eq!(np.artist, "Marrow Lake");
        assert!(np.state.playing);
        assert_eq!(
            np.state.queue_index, 2,
            "the queue is the whole album, started at the third track"
        );

        // Back up the stack: each level remembers its focus.
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(list(&app).focus, 2);
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(list(&app).rows[list(&app).focus].title, "Marrow Lake");
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(app.depth(), 1);
        assert_eq!(
            app.handle(Command::Back),
            Effect::None,
            "Home is never popped"
        );
    }

    #[test]
    fn home_gains_a_now_playing_row_and_keeps_its_focus() {
        let mut app = app();
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select); // play the first song
        app.handle(Command::Back);
        app.handle(Command::Back);
        let home = list(&app);
        assert_eq!(home.rows[0].title, "Now Playing");
        assert_eq!(
            home.rows[home.focus].title, "Songs",
            "focus followed its row"
        );

        focus_on(&mut app, "Now Playing");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(*app.page(), Page::NowPlaying);
    }

    #[test]
    fn choosing_the_song_that_is_playing_shows_it_without_starting_it_again() {
        let mut app = app();
        app.handle(Command::Select); // the first mix
        app.handle(Command::Down);
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed); // its third song
        let playing = app.player_state();
        assert_eq!(playing.queue_index, 2);
        app.tick(42_000);
        app.handle(Command::Back);

        // The same row again: Now Playing opens, 42 seconds in, same queue.
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(*app.page(), Page::NowPlaying);
        let now = app.player_state();
        assert_eq!(now.track, playing.track);
        assert_eq!(now.position_ms, 42_000, "not started again");
        assert_eq!(now.queue_index, 2);
        assert_eq!(now.queue_len, playing.queue_len);
        assert!(now.playing);

        // Paused, and chosen again: it carries on from where it was.
        app.handle(Command::PlayPause);
        app.handle(Command::Back);
        assert!(!app.player_state().playing);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let now = app.player_state();
        assert!(now.playing, "choosing a song is asking to hear it");
        assert_eq!(now.position_ms, 42_000);

        // Found in another list, it is still the song that is playing: the
        // queue stays the mix it was started from.
        while app.depth() > 1 {
            app.handle(Command::Back);
        }
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        let row = list(&app)
            .rows
            .iter()
            .position(|r| r.track == playing.track)
            .unwrap();
        assert_eq!(app.activate(row), Effect::Pushed);
        let now = app.player_state();
        assert_eq!(now.position_ms, 42_000);
        assert_eq!(now.queue_len, playing.queue_len);

        // Any other song starts from its beginning, as before.
        app.handle(Command::Back);
        let other = (0..list(&app).rows.len())
            .find(|&r| list(&app).rows[r].track != playing.track)
            .unwrap();
        assert_eq!(app.activate(other), Effect::Pushed);
        let now = app.player_state();
        assert_ne!(now.track, playing.track);
        assert_eq!(now.position_ms, 0);
        assert!(now.playing);
    }

    #[test]
    fn a_mix_opens_as_a_track_list_with_artists() {
        let mut app = app();
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let mix = list(&app);
        assert_eq!(mix.title, "Hard Bop · Modal");
        assert!(mix.rows.len() >= 20);
        assert!(
            mix.rows
                .iter()
                .all(|r| r.track.is_some() && !r.subtitle.is_empty())
        );
    }

    #[test]
    fn transport_and_volume_work_from_any_screen() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        app.handle(Command::Back); // back on the mix list, still playing
        let first = app.player_state().track;
        assert_eq!(app.handle(Command::NextTrack), Effect::Changed);
        assert_ne!(app.player_state().track, first);
        assert_eq!(app.handle(Command::PlayPause), Effect::Changed);
        assert!(!app.player_state().playing);
        let volume = app.player_state().volume;
        app.handle(Command::VolumeUp);
        assert!(app.player_state().volume > volume);
    }

    #[test]
    fn with_the_screen_off_only_transport_and_volume_respond() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert_eq!(app.handle(Command::ToggleScreen), Effect::Changed);
        assert_eq!(app.context(), Context::ScreenOff);
        assert_eq!(app.handle(Command::Down), Effect::None);
        assert_eq!(app.handle(Command::PlayPause), Effect::Changed);
        assert!(!app.player_state().playing);
        app.handle(Command::ToggleScreen);
        assert!(app.screen_on());
    }

    #[test]
    fn tapping_a_row_moves_the_focus_there() {
        let mut app = app();
        let albums = list(&app)
            .rows
            .iter()
            .position(|r| r.title == "Albums")
            .unwrap();
        assert_eq!(app.activate(albums), Effect::Pushed);
        assert_eq!(list(&app).title, "Albums");
        assert_eq!(app.activate(9_999), Effect::None);
        app.handle(Command::Back);
        assert_eq!(list(&app).focus, albums);
    }

    #[test]
    fn loop_one_ends_when_another_song_is_chosen() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        let first = app.player_state().track;
        let mut modes = Vec::new();
        for _ in 0..3 {
            assert_eq!(app.handle(Command::NextMode), Effect::Changed);
            modes.push(app.player_state().mode);
        }
        assert_eq!(
            modes,
            [PlayMode::Shuffle, PlayMode::Loop, PlayMode::LoopOne]
        );
        assert_eq!(app.player_state().track, first, "it plays on");
        // The same song again is the song it was for.
        app.back();
        app.handle(Command::Select);
        assert_eq!(app.player_state().mode, PlayMode::LoopOne);
        app.back();
        app.handle(Command::Down);
        app.handle(Command::Select);
        assert_ne!(app.player_state().track, first);
        assert_eq!(app.player_state().mode, PlayMode::InOrder);
    }

    #[test]
    fn tick_reports_track_changes() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert!(!app.tick(1_000));
        assert!(
            app.tick(10 * 60 * 1000),
            "ten minutes is past the end of any demo track"
        );
    }

    #[test]
    fn now_playing_explains_a_track_only_when_it_was_started_from_a_mix() {
        let d = demo();
        let mut mixes = d.mixes().to_vec();
        mixes[0].reasons = (0..mixes[0].tracks.len())
            .map(|i| format!("reason {i}"))
            .collect();
        let shared = mixes[0].tracks[1];
        let catalog = crate::Catalog::new(
            d.artists().to_vec(),
            d.albums().to_vec(),
            d.tracks().to_vec(),
            mixes,
        );
        let mut app = App::new(catalog, Box::new(FakePlayer::new()));

        // Open the first mix and play its second track.
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).mix, Some(0));
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let np = app.now_playing().unwrap();
        assert_eq!(np.state.track, Some(shared));
        assert_eq!(np.reason, "reason 1");

        // The reason follows the queue.
        app.handle(Command::NextTrack);
        assert_eq!(app.now_playing().unwrap().reason, "reason 2");

        // The same track played from Songs carries no reason.
        app.handle(Command::Back);
        app.handle(Command::Back);
        focus_on(&mut app, "Songs");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).mix, None);
        let row = list(&app)
            .rows
            .iter()
            .position(|r| r.track == Some(shared))
            .unwrap();
        assert_eq!(app.activate(row), Effect::Pushed);
        let np = app.now_playing().unwrap();
        assert_eq!(np.state.track, Some(shared));
        assert_eq!(np.reason, "");
    }

    #[test]
    fn a_place_in_the_song_is_chosen_first_and_gone_to_at_the_end() {
        let mut app = app();
        assert_eq!(app.begin_choosing(), None, "there is no song");
        app.player
            .play_queue(vec![(1, 100_000), (2, 100_000)], 0, PlayedFrom::Library);
        app.tick(30_000);

        // The music plays on meanwhile, and the place is where it plays
        // until another one is chosen.
        assert_eq!(app.begin_choosing(), Some(30_000));
        app.tick(1_000);
        assert_eq!(app.choosing(), Some(31_000));
        app.choose(Some(70_000));
        app.tick(1_000);
        assert_eq!(app.choosing(), Some(70_000));
        assert_eq!(app.player_state().position_ms, 32_000);
        app.end_choosing(true);
        assert_eq!(app.choosing(), None);
        assert_eq!(app.player_state().position_ms, 70_000);
        assert!(app.player_state().playing);

        // Taken back, or given up, nothing happens to the song.
        for (to, go) in [(None, true), (Some(5_000), false)] {
            app.begin_choosing();
            app.choose(Some(90_000));
            app.choose(to);
            app.end_choosing(go);
            assert_eq!(app.player_state().position_ms, 70_000);
        }

        // The song does not go away while a place in it is chosen, and the
        // end of the bar is not a skip.
        app.begin_choosing();
        app.choose(Some(100_000));
        app.tick(60_000);
        let state = app.player_state();
        assert_eq!((state.track, state.position_ms), (Some(1), 100_000));
        app.end_choosing(true);
        let state = app.player_state();
        assert_eq!((state.track, state.position_ms), (Some(1), 98_000));
        app.tick(3_000);
        assert_eq!(app.player_state().track, Some(2), "and then it goes on");

        // Another song is on all the same: the place was in the old one.
        app.begin_choosing();
        app.choose(Some(50_000));
        app.handle(Command::PreviousTrack);
        app.handle(Command::PreviousTrack);
        app.end_choosing(true);
        assert!(app.player_state().position_ms < 5_000);

        // Paused it stays paused.
        app.handle(Command::PlayPause);
        app.begin_choosing();
        app.choose(Some(40_000));
        app.end_choosing(true);
        let state = app.player_state();
        assert_eq!((state.playing, state.position_ms), (false, 40_000));
    }

    #[test]
    fn a_held_key_chooses_a_place_and_letting_go_goes_there() {
        use crate::input::map;
        let mut app = app();
        app.player
            .play_queue(vec![(1, 100_000)], 0, PlayedFrom::Library);
        app.tick(30_000);
        for (button, press) in [
            (Button::Next, Press::Long),
            (Button::Next, Press::Repeat),
            (Button::Next, Press::Repeat),
            (Button::Previous, Press::Long),
        ] {
            let command = map(button, press, Context::NowPlaying).unwrap();
            app.handle(command);
            assert_eq!(app.player_state().position_ms, 30_000, "it plays on");
        }
        assert_eq!(app.choosing(), Some(50_000));
        // Whatever is on screen by then, also nothing.
        for context in [Context::List, Context::NowPlaying, Context::ScreenOff] {
            assert_eq!(
                map(Button::Next, Press::Release, context),
                Some(Command::SeekDone)
            );
        }
        app.handle(Command::SeekDone);
        assert_eq!(app.player_state().position_ms, 50_000);
        assert_eq!(app.handle(Command::SeekDone), Effect::None);
        for _ in 0..12 {
            app.handle(Command::Seek(-10));
        }
        app.handle(Command::SeekDone);
        assert_eq!(app.player_state().position_ms, 0);
    }

    /// A player that notes where each queue was started from.
    struct Noting(
        FakePlayer,
        std::rc::Rc<std::cell::RefCell<Vec<(usize, PlayedFrom)>>>,
    );

    impl Player for Noting {
        fn state(&self) -> crate::PlayerState {
            self.0.state()
        }
        fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom) {
            self.1.borrow_mut().push((start, from));
            self.0.play_queue(tracks, start, from);
        }
        fn play_at(&mut self, index: usize) {
            self.0.play_at(index);
        }
        fn edit_queue(&mut self, edit: Edit) {
            self.0.edit_queue(edit);
        }
        fn toggle(&mut self) {
            self.0.toggle();
        }
        fn next(&mut self) {
            self.0.next();
        }
        fn previous(&mut self) {
            self.0.previous();
        }
        fn step(&mut self, next: bool) {
            self.0.step(next);
        }
        fn seek_to(&mut self, position_ms: u32) {
            self.0.seek_to(position_ms);
        }
        fn volume_by(&mut self, steps: i8) {
            self.0.volume_by(steps);
        }

        fn set_volume(&mut self, level: u8) {
            self.0.set_volume(level);
        }
        fn limit_volume(&mut self, most: u8) {
            self.0.limit_volume(most);
        }
        fn set_balance(&mut self, balance: Balance) {
            self.0.set_balance(balance);
        }
        fn set_mono(&mut self, on: bool) {
            self.0.set_mono(on);
        }
        fn set_crossfade(&mut self, seconds: u8) {
            self.0.set_crossfade(seconds);
        }
        fn set_equalizer(&mut self, curve: Option<Curve>) {
            self.0.set_equalizer(curve);
        }
        fn tick(&mut self, elapsed_ms: u32) {
            self.0.tick(elapsed_ms);
        }
    }

    #[test]
    fn the_panel_opens_over_any_screen_and_works_with_the_buttons() {
        use crate::bluetooth::{FAKE_POWER_ON_MS, FakeBluetooth};
        let mut app = app().with_bluetooth(Box::new(FakeBluetooth::new()));

        // Over Home.
        assert_eq!(app.open_controls(), Effect::Pushed);
        assert_eq!(app.open_controls(), Effect::None, "it is already down");
        assert_eq!(app.depth(), 2);
        assert_eq!(app.context(), Context::List);
        assert_eq!(list(&app).focus, 0);
        assert_eq!(list(&app).rows.len(), 5, "the buttons and the bar");

        // Select on the switch turns Bluetooth on. Its devices are on its
        // page, not here.
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(app.bluetooth().power, Power::TurningOn);
        app.tick(FAKE_POWER_ON_MS);
        assert_eq!(app.bluetooth().power, Power::On);
        assert_eq!(list(&app).rows.len(), 5);

        // The volume keys still work with the panel down.
        let before = app.player_state().volume;
        app.handle(Command::VolumeUp);
        assert_eq!(app.player_state().volume, before + 1);

        // The switch turns it off again, by touch.
        assert_eq!(app.activate(0), Effect::Changed);
        assert_eq!(app.bluetooth().power, Power::Off);
        assert_eq!(list(&app).focus, 0);
        assert_eq!(app.activate(5), Effect::None, "no such row");

        // Back puts the panel away, and Home is as it was.
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(app.depth(), 1);
        assert!(matches!(app.page(), Page::List(l) if l.title == "Today"));

        // Over Now Playing, and back to it.
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert_eq!(*app.page(), Page::NowPlaying);
        let depth = app.depth();
        assert_eq!(app.open_controls(), Effect::Pushed);
        assert!(matches!(app.page(), Page::Controls(_)));
        assert_eq!(app.back(), Effect::Popped);
        assert_eq!(*app.page(), Page::NowPlaying);
        assert_eq!(app.depth(), depth);
    }

    /// The titles of the page on top, with what each row says beside it.
    fn rows(app: &App) -> Vec<(String, String)> {
        list(app)
            .rows
            .iter()
            .map(|r| {
                let said = if r.value.is_empty() {
                    r.subtitle.clone()
                } else {
                    r.value.clone()
                };
                (r.title.clone(), said)
            })
            .collect()
    }

    fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn the_bluetooth_page_lists_devices_as_they_are_found_and_connects_to_them() {
        use crate::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS, FAKE_SCAN_MS, FakeBluetooth};
        let mut app = app().with_bluetooth(Box::new(FakeBluetooth::new()));
        app.open_controls();
        assert_eq!(app.hold(0), Effect::Pushed);
        assert_eq!(app.depth(), 3);
        assert!(list(&app).is_live());
        assert_eq!(list(&app).title, "Bluetooth");
        assert_eq!(app.open_controls(), Effect::None, "the panel is under it");

        // Off: the switch, and the way to what is remembered.
        assert_eq!(
            rows(&app),
            pairs(&[("Bluetooth", ""), ("Known Devices", "2")])
        );
        assert_eq!(list(&app).rows[0].switch, Some(Switch::Off));

        // Select on the switch. The rows follow the radio by themselves.
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(list(&app).rows[0].switch, Some(Switch::On), "at once");
        app.tick(FAKE_POWER_ON_MS);
        assert_eq!(list(&app).rows[0].switch, Some(Switch::On));
        assert_eq!(
            rows(&app),
            pairs(&[
                ("Bluetooth", ""),
                ("Kitchen Speaker", "Not connected"),
                ("Old Earbuds", "Not connected"),
                ("Searching…", ""),
                ("Known Devices", "2"),
            ])
        );
        // A device found while the focus is lower down does not move it
        // off the row it was on.
        focus_on(&mut app, "Known Devices");
        app.tick(1_500);
        assert_eq!(list(&app).rows.len(), 6);
        assert_eq!(list(&app).rows[list(&app).focus].title, "Known Devices");
        assert_eq!(list(&app).rows[3].title, "Studio Headphones");
        assert_eq!(list(&app).rows[3].subtitle, "", "never connected to");

        // Choosing a device connects to it; again lets it go.
        focus_on(&mut app, "Studio Headphones");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(list(&app).rows[3].subtitle, "Connecting…");
        app.tick(FAKE_CONNECT_MS);
        // It goes to the top of the devices, and the focus with it.
        assert_eq!(list(&app).rows[1].title, "Studio Headphones");
        assert_eq!(list(&app).rows[1].subtitle, "Connected");
        assert_eq!(list(&app).rows[1].tone, Tone::Good);
        assert_eq!(list(&app).rows[list(&app).focus].title, "Studio Headphones");
        assert_eq!(
            app.bluetooth().connected().unwrap().name,
            "Studio Headphones"
        );
        // It is remembered from now on.
        assert_eq!(rows(&app).last().unwrap().1, "3");
        app.handle(Command::Select);
        assert!(app.bluetooth().connected().is_none());

        // One that does not answer says so, in red.
        assert_eq!(app.activate(2), Effect::Changed);
        app.tick(FAKE_CONNECT_MS);
        assert_eq!(list(&app).rows[2].subtitle, "Couldn't connect");
        assert_eq!(list(&app).rows[2].tone, Tone::Bad);

        // When the search is over it can be started again.
        app.tick(FAKE_SCAN_MS);
        assert!(!app.bluetooth().scanning);
        let search = list(&app).rows.len() - 2;
        assert_eq!(list(&app).rows[search].title, "Search Again");
        assert_eq!(list(&app).rows[search].tone, Tone::Action);
        assert_eq!(app.activate(search), Effect::Changed);
        assert!(app.bluetooth().scanning);
        assert_eq!(list(&app).rows[search].title, "Searching…");
        assert_eq!(app.activate(search), Effect::Changed, "nothing to choose");
        assert!(app.bluetooth().scanning);

        // Back is the panel, and back again whatever was under it.
        assert_eq!(app.back(), Effect::Popped);
        assert!(matches!(app.page(), Page::Controls(_)));
        assert_eq!(list(&app).focus, 0, "where it was left");
        assert_eq!(app.back(), Effect::Popped);
        assert_eq!(app.depth(), 1);
    }

    #[test]
    fn known_devices_are_shown_with_what_is_known_of_each_and_can_be_forgotten() {
        use crate::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS, FakeBluetooth};
        let mut app = app().with_bluetooth(Box::new(FakeBluetooth::new()));
        app.open_controls();
        app.hold(0);
        focus_on(&mut app, "Known Devices");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Known Devices");
        // They are known with the radio off.
        assert_eq!(app.bluetooth().power, Power::Off);
        assert_eq!(
            rows(&app),
            pairs(&[
                ("Kitchen Speaker", "Not connected"),
                ("Old Earbuds", "Not connected")
            ])
        );
        assert!(list(&app).rows.iter().all(|r| r.chevron));

        // One device. With the radio off there is nothing to connect to.
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Kitchen Speaker");
        assert_eq!(
            rows(&app),
            pairs(&[
                ("Status", "Bluetooth is off"),
                ("Kind", "Speaker"),
                ("Address", "00:00:00:00:00:01"),
                ("Forget This Device", ""),
            ])
        );
        assert_eq!(list(&app).rows[3].tone, Tone::Danger);
        // A fact is not something to choose.
        assert_eq!(app.activate(1), Effect::Changed);
        assert_eq!(list(&app).title, "Kitchen Speaker");

        // The radio comes on behind the page (from the panel, say), and the
        // page follows: there is a Connect now.
        app.bluetooth.set_power(true);
        app.tick(FAKE_POWER_ON_MS);
        assert_eq!(
            rows(&app),
            pairs(&[
                ("Status", "Not connected"),
                ("Kind", "Speaker"),
                ("Address", "00:00:00:00:00:01"),
                ("Connect", ""),
                ("Forget This Device", ""),
            ])
        );
        assert_eq!(list(&app).rows[3].tone, Tone::Action);
        focus_on(&mut app, "Connect");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(
            rows(&app)[0],
            ("Status".to_string(), "Connecting…".to_string())
        );
        assert_eq!(rows(&app)[3].0, "Disconnect");
        assert_eq!(list(&app).focus, 3, "the focus stays on the row");
        app.tick(FAKE_CONNECT_MS);
        assert_eq!(rows(&app)[0].1, "Connected");
        assert_eq!(app.bluetooth().connected().unwrap().name, "Kitchen Speaker");

        // Forgetting it lets it go and returns to the list, which no
        // longer has it.
        focus_on(&mut app, "Forget This Device");
        let depth = app.depth();
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!(app.depth(), depth - 1);
        assert_eq!(list(&app).title, "Known Devices");
        assert_eq!(rows(&app), pairs(&[("Old Earbuds", "Not connected")]));
        assert!(app.bluetooth().connected().is_none());
        assert_eq!(app.bluetooth().known.len(), 1);

        // The last one too: the list says there are none.
        app.handle(Command::Select);
        focus_on(&mut app, "Forget This Device");
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!(rows(&app), pairs(&[("No devices yet", "")]));
        assert_eq!(list(&app).rows[0].tone, Tone::Muted);
        assert_eq!(
            app.handle(Command::Select),
            Effect::Changed,
            "nothing opens"
        );
        assert_eq!(list(&app).title, "Known Devices");
        // And the page before it has caught up as well.
        app.back();
        assert_eq!(list(&app).title, "Bluetooth");
        assert_eq!(
            rows(&app).last().unwrap(),
            &("Known Devices".to_string(), String::new())
        );
    }

    #[test]
    fn settings_and_the_panel_open_the_same_bluetooth_page() {
        use crate::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS, FakeBluetooth};
        let mut app = app().with_bluetooth(Box::new(FakeBluetooth::new()));
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        assert_eq!(list(&app).title, "Settings");
        assert_eq!(rows(&app)[0], ("Bluetooth".into(), "Off".into()));
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let from_settings = list(&app).clone();
        assert_eq!(from_settings.title, "Bluetooth");

        // The panel over it: its button leads back to the page that is there
        // already, not to a second one over it.
        assert_eq!(app.depth(), 3);
        assert_eq!(app.open_controls(), Effect::Pushed);
        assert_eq!(app.hold(0), Effect::Popped);
        assert_eq!(app.depth(), 3);
        assert_eq!(*list(&app), from_settings);
        // Also from a page deeper in.
        focus_on(&mut app, "Known Devices");
        app.handle(Command::Select);
        app.open_controls();
        assert_eq!(app.depth(), 5);
        assert_eq!(app.hold(0), Effect::Popped);
        assert_eq!(app.depth(), 3);
        assert_eq!(list(&app).title, "Bluetooth");

        // Settings says how Bluetooth stands, and follows it from below.
        app.activate(0);
        app.tick(FAKE_POWER_ON_MS);
        app.activate(1);
        app.tick(FAKE_CONNECT_MS);
        app.back();
        assert_eq!(
            rows(&app)[0],
            ("Bluetooth".into(), "Kitchen Speaker".into())
        );

        // Opened from the panel over Home, it is the same page: the same
        // rows, doing the same things.
        app.activate(0);
        let from_settings = list(&app).clone();
        app.back();
        app.back();
        app.open_controls();
        app.hold(0);
        assert_eq!(*list(&app), from_settings);
    }

    #[test]
    fn the_panels_round_buttons_and_bars_do_what_they_show() {
        use crate::wifi::{FAKE_POWER_ON_MS, FakeWifi};
        let mut app = app().with_wifi(Box::new(FakeWifi::new()));
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert!(app.player_state().playing);
        app.open_controls();

        // Play and pause, without leaving the panel.
        assert_eq!(app.activate(1), Effect::Changed);
        assert!(!app.player_state().playing);
        app.activate(1);
        assert!(app.player_state().playing);
        // Wi-Fi goes on and off at a tap; held, its page opens. Only the two
        // switches have one.
        assert_eq!(app.activate(2), Effect::Changed);
        app.tick(FAKE_POWER_ON_MS);
        assert_eq!(list(&app).rows[2].switch, Some(Switch::On));
        assert_eq!(app.hold(2), Effect::Pushed);
        assert_eq!(list(&app).title, "Wi-Fi");
        assert_eq!(app.hold(0), Effect::None, "that is no panel");
        assert_eq!(app.back(), Effect::Popped);
        app.activate(2);
        assert_eq!(app.wifi().unwrap().power, Power::Off);
        for row in [1, 3, 4, 5] {
            assert_eq!(app.hold(row), Effect::None);
        }

        // Select on the brightness goes up by quarters, and round again.
        assert_eq!(app.brightness(), 75);
        for level in [100, 25, 50] {
            assert_eq!(app.activate(4), Effect::Changed);
            assert_eq!(app.brightness(), level);
        }
        // Set to anything by a finger, it goes on from there.
        assert_eq!(app.set_brightness(88), Effect::Changed);
        assert_eq!(app.set_brightness(88), Effect::None);
        app.activate(4);
        assert_eq!(app.brightness(), 100);
        app.set_volume(33);
        assert_eq!(app.player_state().volume, 33);

        // Settings, and back to the panel.
        assert_eq!(app.activate(3), Effect::Pushed);
        assert_eq!(list(&app).title, "Settings");
        assert_eq!(app.back(), Effect::Popped);
        assert!(matches!(app.page(), Page::Controls(_)));
    }

    #[test]
    fn the_screen_goes_off_by_itself_after_the_time_that_was_chosen() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app().with_screen_off_after(
            Some(30),
            Box::new(move |after_s| told.borrow_mut().push(after_s)),
        );
        // Dimmed for the last five seconds; a press starts it all again.
        app.tick(24_000);
        assert!(!app.dimmed());
        app.tick(1_000);
        assert!(app.dimmed() && !app.screen_is_due_off());
        app.handle(Command::VolumeUp);
        assert!(!app.dimmed());
        app.tick(29_000);
        app.touched();
        app.tick(29_999);
        assert!(!app.screen_is_due_off());
        app.tick(1);
        assert!(app.screen_is_due_off());
        // Off, it is not due, however long it is off; on, the time is new.
        app.handle(Command::ToggleScreen);
        app.tick(3_600_000);
        assert!(!app.screen_is_due_off() && !app.dimmed());
        app.handle(Command::ToggleScreen);
        assert!(!app.screen_is_due_off());

        // Settings, Display: the time that is set is marked and in focus.
        let chosen = |app: &App| -> Vec<String> {
            let marked = list(app).rows.iter().filter(|r| r.tone == Tone::Action);
            marked.map(|r| r.title.clone()).collect()
        };
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        focus_on(&mut app, "Display");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Display");
        assert_eq!(chosen(&app), ["30 Seconds"]);
        assert_eq!(list(&app).focus, 2);
        focus_on(&mut app, "1 Minute");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(chosen(&app), ["1 Minute"]);
        assert_eq!(list(&app).focus, 3, "it stays where the finger is");
        app.tick(59_999);
        assert!(!app.screen_is_due_off());
        app.tick(1);
        assert!(app.screen_is_due_off());
        focus_on(&mut app, "Never");
        app.handle(Command::Select);
        app.tick(u32::MAX);
        assert!(!app.screen_is_due_off() && !app.dimmed());
        assert_eq!(*kept.borrow(), [Some(60), None]);
    }

    #[test]
    fn how_new_the_mixes_are_is_chosen_in_settings() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app().with_adventurousness(
            Adventurousness::Balanced,
            Box::new(move |chosen| told.borrow_mut().push(chosen)),
        );
        let marked = |app: &App| -> Vec<String> {
            let marked = list(app).rows.iter().filter(|r| r.tone == Tone::Action);
            marked.map(|r| r.title.clone()).collect()
        };
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        focus_on(&mut app, "Adventurousness");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(marked(&app), ["Balanced"]);
        app.handle(Command::Select);
        assert!(kept.borrow().is_empty(), "it is that already");
        focus_on(&mut app, "Familiar");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(marked(&app), ["Familiar"]);
        assert_eq!(*kept.borrow(), [Adventurousness::Familiar]);
        app.back();
        app.handle(Command::Select);
        assert_eq!(marked(&app), ["Familiar"], "and when it is opened again");
    }

    #[test]
    fn the_dacs_filter_is_chosen_in_settings() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let mut without = app();
        focus_on(&mut without, "Settings");
        without.handle(Command::Select);
        assert!(list(&without).rows.iter().all(|r| r.title != "Sound"));

        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app().with_dac_filter(
            DacFilter::default(),
            Box::new(move |chosen| told.borrow_mut().push(chosen)),
        );
        let marked = |app: &App| -> Vec<String> {
            let marked = list(app).rows.iter().filter(|r| r.tone == Tone::Action);
            marked.map(|r| r.title.clone()).collect()
        };
        for page in ["Settings", "Sound", "DAC Filter"] {
            focus_on(&mut app, page);
            assert_eq!(app.handle(Command::Select), Effect::Pushed);
        }
        assert_eq!(marked(&app), ["Fast, Low Latency"]);
        app.handle(Command::Select);
        assert!(kept.borrow().is_empty(), "it is that already");
        focus_on(&mut app, "Slow, Phase Matched");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(marked(&app), ["Slow, Phase Matched"]);
        assert_eq!(*kept.borrow(), [DacFilter::SlowPhaseCompensated]);
        app.back();
        app.handle(Command::Select);
        assert_eq!(marked(&app), ["Slow, Phase Matched"], "opened again");
    }

    #[test]
    fn oversampling_is_turned_off_in_settings() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app()
            .with_dac_filter(DacFilter::default(), Box::new(|_| ()))
            .with_nos(false, Box::new(move |on| told.borrow_mut().push(on)));
        let filters_say = |app: &mut App| {
            focus_on(app, "DAC Filter");
            app.handle(Command::Select);
            let said = list(app).rows[0].title.clone();
            app.back();
            said
        };
        for page in ["Settings", "Sound"] {
            focus_on(&mut app, page);
            app.handle(Command::Select);
        }
        assert_eq!(filters_say(&mut app), "For wired headphones");
        let switch = |app: &App| list(app).rows[row_titled(app, "NOS")].switch;
        assert_eq!(switch(&app), Some(Switch::Off));
        focus_on(&mut app, "NOS");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(switch(&app), Some(Switch::On));
        assert_eq!(filters_say(&mut app), "Not used while NOS is on");
        focus_on(&mut app, "NOS");
        app.handle(Command::Select);
        assert_eq!(switch(&app), Some(Switch::Off));
        assert_eq!(*kept.borrow(), [true, false]);
    }

    #[test]
    fn the_volume_stops_at_its_limit() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app()
            .with_volume_limit(100, Box::new(move |most| told.borrow_mut().push(most)))
            .with_dac_filter(Default::default(), Box::new(|_| ()));
        for page in ["Settings", "Sound"] {
            focus_on(&mut app, page);
            app.handle(Command::Select);
        }
        app.set_volume(72);
        let volume = |app: &App| app.player_state().volume;
        let choose = |app: &mut App, page: &str, title: &str| {
            for row in [page, title] {
                focus_on(app, row);
                app.handle(Command::Select);
            }
            app.back();
            list(app).rows[row_titled(app, page)].subtitle.clone()
        };
        assert_eq!(choose(&mut app, "Volume Limit", "80"), "80");
        assert_eq!(volume(&app), 72, "it is below");
        assert_eq!(choose(&mut app, "Volume Limit", "50"), "50");
        assert_eq!(volume(&app), 50, "down at once");
        // Neither the keys nor a bar gets past it.
        app.handle(Command::VolumeUp);
        app.set_volume(100);
        assert_eq!((volume(&app), app.loudest()), (50, 50));
        app.handle(Command::VolumeDown);
        assert_eq!(volume(&app), 49);
        // Without it nothing gets louder by itself. The same choice again is
        // none.
        choose(&mut app, "Volume Limit", "50");
        assert_eq!(choose(&mut app, "Volume Limit", "No Limit"), "No Limit");
        assert_eq!(volume(&app), 49);
        app.set_volume(100);
        assert_eq!(volume(&app), 100);
        assert_eq!(*kept.borrow(), [80, 50, 100]);

        // The page says what was chosen on the others too.
        let slow = DacFilter::SlowLowLatency.title();
        assert_eq!(choose(&mut app, "DAC Filter", slow), slow);
    }

    /// The titles of what is queued.
    fn queue_titles(app: &App) -> Vec<&str> {
        let all = (0..app.player_state().queue_len).filter_map(|at| app.player.queued(at));
        all.map(|t| app.catalog.track(t).unwrap().title.as_str())
            .collect()
    }

    /// Two albums by one artist, and one by the next: "a1", "a2", then "b1",
    /// "b2", and "c1", "c2".
    fn three_albums(on: bool) -> App {
        use crate::catalog::{Album, Artist, Track};
        let artist = |id, name: &str| Artist {
            id,
            name: name.to_string(),
        };
        let album = |id, artist, title: &str| Album {
            id,
            artist,
            title: title.to_string(),
            year: 2000,
            tint: [0; 3],
        };
        let track = |album: AlbumId, artist, number: u32| Track {
            id: album * 10 + number,
            album,
            artist,
            title: format!("{}{number}", ["", "a", "b", "c"][album as usize]),
            duration_s: 100,
            number,
        };
        let songs = [(1, 1), (2, 1), (3, 2)];
        let tracks = songs
            .iter()
            .flat_map(|&(a, by)| [1, 2].map(|n| track(a, by, n)));
        let catalog = Catalog::new(
            vec![artist(1, "One"), artist(2, "Two")],
            vec![album(1, 1, "A"), album(2, 1, "B"), album(3, 2, "C")],
            tracks.collect(),
            Vec::new(),
        );
        let mut app =
            App::new(catalog, Box::new(FakePlayer::new())).with_next_album(on, Box::new(|_| ()));
        play_album(&mut app, "A", 0);
        app
    }

    fn play_album(app: &mut App, title: &str, song: usize) {
        while app.back() == Effect::Popped {}
        for row in ["Albums", title] {
            focus_on(app, row);
            app.handle(Command::Select);
        }
        app.activate(song);
        app.tick(1_000);
    }

    #[test]
    fn the_next_album_follows_one_that_ends() {
        let mut app = three_albums(true);
        assert_eq!(queue_titles(&app), ["a1", "a2"], "not before it is wanted");
        app.tick(100_000);
        assert_eq!(queue_titles(&app), ["a1", "a2", "b1", "b2"]);
        assert_eq!(app.player_state().queue_index, 1, "the song plays on");
        // On by itself, through the next artist's, and to the last of all.
        app.tick(200_000);
        app.tick(1);
        assert_eq!(queue_titles(&app), ["a1", "a2", "b1", "b2", "c1", "c2"]);
        app.tick(300_000);
        let state = app.player_state();
        assert_eq!((state.queue_index, state.queue_len), (5, 6));
        assert!(!state.playing);

        // Next goes there as well, after what was put in by hand.
        play_album(&mut app, "B", 1);
        let own = app.player.queued(0).unwrap();
        app.put_up_next(&[own], true, String::new());
        app.tick(1);
        assert_eq!(queue_titles(&app), ["b1", "b2", "b1", "c1", "c2"]);
        app.handle(Command::NextTrack);
        app.handle(Command::NextTrack);
        assert_eq!(app.player_state().track, Some(31));

        // One put in by hand is the last there is, and of another album: it
        // goes on from the one that was started.
        app.next_album.as_mut().unwrap().turn();
        play_album(&mut app, "A", 1);
        app.put_up_next(&[31], true, String::new());
        app.handle(Command::NextTrack);
        assert_eq!(queue_titles(&app), ["a1", "a2", "c1"]);
        app.next_album.as_mut().unwrap().turn();
        app.tick(1);
        assert_eq!(queue_titles(&app), ["a1", "a2", "c1", "b1", "b2"]);

        // Not after a list that is no album, and not without it.
        while app.back() == Effect::Popped {}
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.activate(5);
        app.tick(1_000);
        assert_eq!(queue_titles(&app).len(), 6);
        app.tick(200_000);
        assert!(!app.player_state().playing);
        let mut app = three_albums(false);
        app.tick(300_000);
        assert!(!app.player_state().playing);
        assert_eq!(queue_titles(&app), ["a1", "a2"]);
        // Chosen after the end, it does not take the last song away.
        app.next_album.as_mut().unwrap().turn();
        app.tick(1_000);
        assert_eq!(
            (queue_titles(&app).len(), app.player_state().track),
            (2, Some(12))
        );
    }

    #[test]
    fn what_is_looped_or_shuffled_is_one_album() {
        let mut app = three_albums(true);
        app.tick(100_000);
        assert_eq!(queue_titles(&app).len(), 4);
        app.handle(Command::NextMode);
        let mut left = queue_titles(&app);
        left.sort_unstable();
        assert_eq!(left, ["a1", "a2"]);
        // Loop, Loop One, and in order again: it is back a moment later.
        for _ in 0..3 {
            app.handle(Command::NextMode);
            app.tick(10);
            assert_eq!(queue_titles(&app), ["a1", "a2"]);
        }
        app.tick(10);
        assert_eq!(queue_titles(&app).len(), 2);
        app.tick(1_000);
        assert_eq!(queue_titles(&app), ["a1", "a2", "b1", "b2"]);

        // In the last album the ones before it go, and what was put in stays.
        app.handle(Command::NextTrack);
        app.handle(Command::NextTrack);
        app.tick(1);
        assert_eq!(queue_titles(&app).len(), 6);
        app.put_up_next(&[11], true, String::new());
        app.handle(Command::NextMode);
        let on = app.player_state();
        assert_eq!((on.track, on.up_next), (Some(22), 1));
        assert_eq!(queue_titles(&app), ["b2", "a1", "b1"]);
    }

    #[test]
    fn stop_takes_the_next_album_out_again() {
        let mut app = three_albums(true);
        app.tick(100_000);
        let choose = |app: &mut App, row: &str| {
            while app.back() == Effect::Popped {}
            for row in ["Settings", "Sound", "After an Album", row] {
                focus_on(app, row);
                app.handle(Command::Select);
            }
            app.tick(1_000);
        };
        choose(&mut app, "Stop");
        assert_eq!(queue_titles(&app), ["a1", "a2"]);
        assert_eq!(app.player_state().track, Some(12));
        choose(&mut app, "Next Album");
        assert_eq!(queue_titles(&app), ["a1", "a2", "b1", "b2"]);
        // It has been reached: it is played to its end.
        app.handle(Command::NextTrack);
        choose(&mut app, "Stop");
        assert_eq!(queue_titles(&app), ["a1", "a2", "b1", "b2"]);
        app.tick(300_000);
        assert!(!app.player_state().playing);
    }

    fn kept_presets() -> (App, std::rc::Rc<std::cell::RefCell<Vec<Equalizer>>>) {
        let kept = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app().with_equalizer(
            Equalizer::default(),
            Box::new(move |now| told.borrow_mut().push(now.clone())),
        );
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        focus_on(&mut app, "Sound");
        app.handle(Command::Select);
        assert_eq!(list(&app).rows[0].subtitle, "Off");
        focus_on(&mut app, "Equalizer");
        app.handle(Command::Select);
        (app, kept)
    }

    fn type_name(app: &mut App, name: &str) -> Effect {
        for c in name.chars() {
            app.press_key(Key::Char(c));
        }
        app.press_key(Key::Join)
    }

    #[test]
    fn a_preset_is_named_changed_and_kept() {
        let (mut app, kept) = kept_presets();
        focus_on(&mut app, "Bass Boost");
        app.handle(Command::Select);
        assert!(app.is_equalized());
        assert_eq!(kept.borrow().last().unwrap().name(), "Bass Boost");
        assert!(
            matches!(app.page(), Page::List(_)),
            "a ready one just plays"
        );
        assert_eq!(app.set_band(0, 1), Effect::None, "and stays as it is");

        // A name first, then the sliders, which begin where it was.
        let depth = app.depth();
        focus_on(&mut app, "New Preset");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(type_name(&mut app, "bass boost"), Effect::Changed);
        let Page::Keyboard(typed) = app.page() else {
            panic!("it asks for another");
        };
        assert_eq!(typed.hint(), "That name is taken");
        for _ in 0..10 {
            app.press_key(Key::Delete);
        }
        assert_eq!(type_name(&mut app, "Gym"), Effect::Pushed);
        assert_eq!((list(&app).title.as_str(), app.depth()), ("Gym", depth + 1));
        assert!(matches!(app.page(), Page::Bands(_)));
        let levels = |app: &App| app.equalizer().unwrap().curve().unwrap().levels().to_vec();
        assert_eq!(levels(&app), [5, 2, 0, 0, 0]);

        // Heard as it moves, kept once.
        let before = kept.borrow().len();
        app.set_band(4, -1);
        app.set_band(4, -2);
        assert_eq!(kept.borrow().len(), before);
        app.keep_bands();
        app.keep_bands();
        assert_eq!(kept.borrow().len(), before + 1);
        assert_eq!(levels(&app), [5, 2, 0, 0, -2]);

        // Ten bands, another name, and all of it kept.
        focus_on(&mut app, "Options");
        app.handle(Command::Select);
        focus_on(&mut app, "Ten Bands");
        app.handle(Command::Select);
        assert_eq!(levels(&app).len(), 10);
        focus_on(&mut app, "Rename");
        app.handle(Command::Select);
        for _ in 0..3 {
            app.press_key(Key::Delete);
        }
        assert_eq!(type_name(&mut app, "Train"), Effect::Popped);
        app.back();
        assert_eq!(list(&app).title, "Train");
        focus_on(&mut app, "Reset");
        app.handle(Command::Select);
        assert_eq!(levels(&app), [0; 10]);
        assert_eq!(kept.borrow().last(), app.equalizer());

        // Its row opens it again; gone, nothing is on.
        app.back();
        assert_eq!(app.depth(), depth);
        focus_on(&mut app, "Off");
        app.handle(Command::Select);
        assert!(!app.is_equalized());
        focus_on(&mut app, "Train");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert!(app.is_equalized());
        focus_on(&mut app, "Options");
        app.handle(Command::Select);
        focus_on(&mut app, "Delete Preset");
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!(
            (list(&app).title.as_str(), app.depth()),
            ("Equalizer", depth)
        );
        assert!(list(&app).rows.iter().all(|r| r.title != "Train"));
        assert!(!app.is_equalized());
        app.back();
        assert_eq!(list(&app).rows[0].subtitle, "Off");
    }

    #[test]
    fn the_balance_is_heard_at_once_and_kept_when_it_is_let_go() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app().with_balance(
            Balance::new(2),
            Box::new(move |b| told.borrow_mut().push(b.at())),
        );
        for page in ["Settings", "Sound"] {
            focus_on(&mut app, page);
            app.handle(Command::Select);
        }
        assert_eq!(list(&app).rows[0].subtitle, "Left side 2 dB quieter");
        focus_on(&mut app, "Balance");
        app.handle(Command::Select);
        assert_eq!(list(&app).rows[0].slider, Some(Balance::new(2)));
        for at in [1, 0, -1, -2, -2] {
            app.set_balance(Balance::new(at));
        }
        assert_eq!(list(&app).rows[1].title, "Right side 2 dB quieter");
        assert!(kept.borrow().is_empty(), "the finger is still on it");
        app.keep_balance();
        app.keep_balance();
        assert_eq!(*kept.borrow(), [-2]);
        // Back to the middle, which is then nothing to choose any more.
        focus_on(&mut app, "Center");
        app.handle(Command::Select);
        focus_on(&mut app, "Center");
        app.handle(Command::Select);
        assert_eq!(*kept.borrow(), [-2, 0]);
        assert_eq!(list(&app).rows[0].slider, Some(Balance::default()));
        app.back();
        assert_eq!(list(&app).rows[0].subtitle, "Both sides the same");
        // Without one there is none.
        let mut without = App::new(demo(), Box::new(FakePlayer::new()));
        assert_eq!(without.set_balance(Balance::new(3)), Effect::None);
        assert_eq!(without.balance(), Balance::default());
    }

    #[test]
    fn the_starting_volume_is_chosen_and_changes_nothing_now() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app().with_start_volume(None, Box::new(move |at| told.borrow_mut().push(at)));
        for page in ["Settings", "Sound"] {
            focus_on(&mut app, page);
            app.handle(Command::Select);
        }
        let volume = app.player_state().volume;
        for (title, says) in [("20", "20"), ("20", "20"), ("Last Volume", "Last Volume")] {
            for row in ["Starting Volume", title] {
                focus_on(&mut app, row);
                app.handle(Command::Select);
            }
            app.back();
            assert_eq!(list(&app).rows[0].subtitle, says);
        }
        assert_eq!(*kept.borrow(), [Some(20), None], "the same again is none");
        assert_eq!(app.player_state().volume, volume);
    }

    #[test]
    fn a_setting_is_explained_over_its_page() {
        let mut app = app()
            .with_dac_filter(Default::default(), Box::new(|_| ()))
            .with_nos(false, Box::new(|_| ()));
        for page in ["Settings", "Sound"] {
            focus_on(&mut app, page);
            app.handle(Command::Select);
        }
        let (depth, nos) = (app.depth(), row_titled(&app, "NOS"));
        assert_eq!(app.hold(nos), Effect::Changed);
        assert_eq!(app.explained(), Some(Explained::Nos));
        assert_eq!(app.depth(), depth, "it is no page");
        assert!(!app.may_pull());
        // The music's keys are the music's, and nothing is chosen under it.
        app.handle(Command::VolumeUp);
        assert_eq!(app.handle(Command::Down), Effect::None);
        assert_eq!(app.explained(), Some(Explained::Nos));

        // The power menu comes over it, and leaves it there.
        app.handle(Command::PowerMenu);
        assert_eq!(app.explained(), None);
        assert_eq!(app.back(), Effect::Popped);
        assert_eq!(app.explained(), Some(Explained::Nos));

        // The way back leaves the panel first, then the page.
        assert_eq!(app.handle(Command::Back), Effect::Changed);
        assert_eq!((app.explained(), app.depth()), (None, depth));
        assert_eq!(list(&app).rows[nos].switch, Some(Switch::Off));
        assert_eq!(app.handle(Command::Back), Effect::Popped);

        // A setting whose name says it all has nothing more to say.
        let display = row_titled(&app, "Display");
        assert_eq!(app.hold(display), Effect::None);
        assert_eq!(app.explained(), None);
    }

    #[test]
    fn mixes_made_again_the_same_day_keep_what_was_said_of_them() {
        let (send, news) = std::sync::mpsc::channel();
        let mut app = app().with_arrivals(Box::new(news));
        app.activate(0);
        let songs = tracks_listed(&app);
        app.hold(1);
        app.activate(row_titled(&app, "Not for This Mix"));
        app.back();
        let arrival = Arrival {
            catalog: tomorrow(),
            albums: Vec::new(),
            mixes: Mixes::Remade,
        };
        send.send(arrival).unwrap();
        app.tick(16);
        app.take_in(&mut [0]).unwrap();
        assert_eq!(titles(&app)[0], "Tomorrow", "Home has the new ones");
        assert!(app.taste().keeps_out(0, songs[1]), "it is still today");
    }

    #[test]
    fn a_card_that_cannot_be_written_is_said_once() {
        let stuck = std::rc::Rc::new(std::cell::Cell::new(false));
        let asks = stuck.clone();
        let mut app = app().with_card(Box::new(move || asks.get()));
        app.tick(33);
        assert_eq!(app.message(), None);
        stuck.set(true);
        app.handle(Command::ToggleScreen);
        app.tick(33);
        assert_eq!(app.message(), None, "nobody is looking");
        app.handle(Command::ToggleScreen);
        app.tick(33);
        assert_eq!(app.message().unwrap().title, "Can't Save to Card");
        app.message_shown();
        assert_eq!(app.open_message(), Effect::None);
        app.tick(33);
        assert_eq!(app.message(), None, "it was said");
        // It got well, and went again.
        stuck.set(false);
        app.tick(33);
        assert_eq!(app.message(), None);
        stuck.set(true);
        app.tick(33);
        assert!(app.message().is_some());
        // Over before it was said, it is not said.
        stuck.set(false);
        app.tick(33);
        assert_eq!(app.message(), None);
    }

    #[test]
    fn a_new_start_waits_until_nobody_would_notice() {
        let worn = std::rc::Rc::new(std::cell::Cell::new(false));
        let asks = worn.clone();
        let mut app = app().with_new_start(Box::new(move || asks.get()));
        open_album(&mut app, 4);
        app.activate(0);
        app.handle(Command::ToggleScreen);
        app.tick(120_000);
        assert_eq!(app.ending(), None, "nothing is wrong");
        worn.set(true);
        app.tick(120_000);
        assert!(app.player_state().playing);
        assert_eq!(app.ending(), None, "there is music");
        app.touched();
        app.handle(Command::PlayPause);
        app.tick(QUIET_MS - 1);
        assert_eq!(app.ending(), None, "somebody was there just now");
        app.handle(Command::ToggleScreen);
        app.tick(QUIET_MS);
        assert_eq!(app.ending(), None, "the screen is on");
        app.handle(Command::ToggleScreen);
        app.tick(1);
        assert_eq!(app.ending(), None, "it went off just now");
        app.tick(QUIET_MS);
        assert_eq!(app.ending(), Some(Ending::Again));
    }

    #[test]
    fn the_song_that_plays_stays_on_a_screen_that_went_off() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app()
            .with_screen_off_after(Some(15), Box::new(|_| ()))
            .with_song_staying(false, Box::new(move |on| told.borrow_mut().push(on)));
        let leave = |app: &mut App| {
            app.tick(15_000);
            assert!(app.screen_is_due_off());
            app.handle(Command::ToggleScreen);
            assert!(!app.screen_on());
        };
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select);
        let first = app.player_state().track;
        assert!(first.is_some() && app.player_state().playing);

        // Not before it is asked for.
        leave(&mut app);
        assert_eq!(app.staying_song(), None);
        app.handle(Command::ToggleScreen);
        while app.depth() > 1 {
            app.back();
        }
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        focus_on(&mut app, "Display");
        app.handle(Command::Select);
        assert_eq!(list(&app).focus, 0, "it opens with the switch in sight");
        focus_on(&mut app, "Always-On Song");
        assert_eq!(list(&app).rows[0].switch, Some(Switch::Off));
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(list(&app).rows[0].switch, Some(Switch::On));
        assert_eq!(list(&app).focus, 0);
        assert_eq!(*kept.borrow(), [true]);
        assert_eq!(app.staying_song(), None, "the screen is on");

        // The keys work as with the screen off, and it follows the song.
        leave(&mut app);
        assert_eq!(app.staying_song(), app.player_state().track);
        assert_eq!(app.context(), Context::ScreenOff);
        app.handle(Command::NextTrack);
        assert!(!app.screen_on());
        assert_ne!(app.player_state().track, first);
        assert_eq!(app.staying_song(), app.player_state().track);

        // Paused it goes, but not for the moment between two songs; with the
        // music it is back.
        app.handle(Command::PlayPause);
        app.tick(2_999);
        assert!(app.staying_song().is_some());
        app.tick(1);
        assert_eq!(app.staying_song(), None);
        app.handle(Command::PlayPause);
        app.tick(20);
        assert!(app.staying_song().is_some());

        // Power wakes the screen; pressed again it leaves the song there as
        // well, and nothing if none is playing.
        app.handle(Command::ToggleScreen);
        assert!(app.screen_on() && app.staying_song().is_none());
        app.handle(Command::ToggleScreen);
        assert!(!app.screen_on() && app.staying_song().is_some());
        app.handle(Command::ToggleScreen);
        app.handle(Command::PlayPause);
        app.handle(Command::ToggleScreen);
        assert!(!app.screen_on() && app.staying_song().is_none());
    }

    #[test]
    fn the_songs_light_is_its_own_and_dimming_does_not_go_below_it() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let kept = Rc::new(RefCell::new(Vec::new()));
        let told = kept.clone();
        let mut app = app()
            .with_brightness(60)
            .with_song_staying(true, Box::new(|_| ()))
            .with_song_light(40, Box::new(move |level| told.borrow_mut().push(level)));
        assert_eq!((app.song_light(), app.brightness()), (40, 60));

        // Kept where it was left, and only if that is somewhere else.
        app.keep_song_light();
        app.set_song_light(55);
        app.set_song_light(50);
        app.keep_song_light();
        app.keep_song_light();
        assert_eq!(*kept.borrow(), [50]);
        assert_eq!((app.song_light(), app.brightness()), (50, 60));

        // Nothing plays, so nothing will stay: as low as ever.
        app.tick(BETWEEN_SONGS_MS);
        assert_eq!((app.light(), app.dimmed_light()), (64, 27));
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select);
        app.tick(20);
        assert!(app.player_state().playing);
        assert_eq!(app.dimmed_light(), 50, "not down and up again");
        app.set_song_light(100);
        assert_eq!(app.dimmed_light(), 64, "nor up from where it is");
        app.set_song_light(0);
        assert_eq!(app.dimmed_light(), 27);
    }

    #[test]
    fn a_screen_in_use_can_always_be_read() {
        assert_eq!((light_for(0), light_for(100)), (LEAST_IN_USE, 100));
        for level in 0..100 {
            let (light, more) = (light_for(level), light_for(level + 1));
            assert!(light <= more && light >= level);
        }
        let mut app = app()
            .with_brightness(0)
            .with_song_light(0, Box::new(|_| ()))
            .with_song_staying(true, Box::new(|_| ()));
        assert_eq!((app.light(), app.dimmed_light()), (27, 27));
        app.set_brightness(100);
        assert_eq!((app.light(), app.dimmed_light()), (100, 33));
        assert_eq!(app.song_light(), 0, "the song goes lower");
    }

    #[test]
    fn paused_and_left_alone_the_player_turns_itself_off() {
        struct Says(Rc<Cell<bool>>);
        impl Gauge for Says {
            fn read(&mut self) -> Option<Charge> {
                Some(Charge {
                    percent: 80,
                    plugged: self.0.get(),
                })
            }
        }
        use std::cell::Cell;
        use std::rc::Rc;
        let cable = Rc::new(Cell::new(false));
        let mut app = app().with_battery(Box::new(Says(cable.clone())));
        let minutes = |app: &mut App, n: u32| {
            for _ in 0..n * 3 {
                app.tick(20_000);
            }
        };
        minutes(&mut app, 29);
        app.touched();
        minutes(&mut app, 29);
        assert_eq!(app.ending(), None);
        // Not while music plays, nor on the cable.
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select);
        app.handle(Command::NextMode);
        minutes(&mut app, 90);
        assert!(app.player_state().playing);
        app.handle(Command::PlayPause);
        cable.set(true);
        minutes(&mut app, 90);
        assert_eq!(app.ending(), None);
        cable.set(false);
        minutes(&mut app, 31);
        assert_eq!(app.ending(), Some(Ending::PowerOff));
    }

    #[test]
    fn how_long_the_player_stays_on_alone_can_be_chosen() {
        struct Full(u8);
        impl Gauge for Full {
            fn read(&mut self) -> Option<Charge> {
                Some(Charge {
                    percent: self.0,
                    plugged: false,
                })
            }
        }
        use std::cell::Cell;
        use std::rc::Rc;
        let kept = Rc::new(Cell::new(Some(REST_S)));
        let says = |row: usize, percent: u8| {
            // What is on already is not kept again.
            kept.set(Some(REST_S));
            let keep = kept.clone();
            let mut app = app()
                .with_battery(Box::new(Full(percent)))
                .with_power_off_after(Some(REST_S), Box::new(move |after_s| keep.set(after_s)));
            app.open_live(Live::AutoPowerOff);
            app.activate(row);
            assert_eq!(app.page().list().unwrap().rows[row].tone, Tone::Action);
            app
        };
        for (row, (after_s, _)) in POWER_OFF_AFTER.into_iter().enumerate() {
            let mut app = says(row, 80);
            assert_eq!(kept.get(), after_s);
            // Ten hours at the most.
            let mut on_s = 0;
            while app.ending().is_none() && on_s < 36_000 {
                app.tick(20_000);
                on_s += 20;
            }
            assert_eq!(on_s, after_s.unwrap_or(36_000));
        }
        // An empty battery ends it all the same.
        let mut never = says(POWER_OFF_AFTER.len() - 1, 0);
        for _ in 0..30 {
            never.tick(20_000);
        }
        assert_eq!(never.ending(), Some(Ending::PowerOff));
    }

    #[test]
    fn the_players_own_system_is_offered_where_there_is_one() {
        let mut app = app().with_stock();
        app.handle(Command::PowerMenu);
        let titles: Vec<_> = list(&app).rows.iter().map(|r| r.title.clone()).collect();
        assert_eq!(titles, ["Power Off", "Restart", "Start TempoTec", "Cancel"]);
        assert_eq!(app.activate(3), Effect::Popped);
        app.handle(Command::PowerMenu);
        app.activate(2);
        assert_eq!(app.ending(), Some(Ending::Stock));
    }

    #[test]
    fn holding_power_asks_whether_to_power_off_or_restart() {
        use crate::input::map;
        for context in [Context::List, Context::NowPlaying, Context::ScreenOff] {
            let held = map(Button::Power, Press::Long, context);
            assert_eq!(held, Some(Command::PowerMenu));
        }
        let mut app = app();
        assert_eq!(app.handle(Command::PowerMenu), Effect::Pushed);
        assert_eq!(app.handle(Command::PowerMenu), Effect::None, "only once");
        assert!(matches!(app.page(), Page::Power(_)));
        assert_eq!(app.open_controls(), Effect::None);
        let titles: Vec<_> = list(&app).rows.iter().map(|r| r.title.clone()).collect();
        assert_eq!(titles, ["Power Off", "Restart", "Cancel"]);

        // Neither: by its row, by going back, or by the screen going off.
        assert_eq!(app.activate(2), Effect::Popped);
        app.handle(Command::PowerMenu);
        assert_eq!(app.back(), Effect::Popped);
        app.handle(Command::PowerMenu);
        assert_eq!(app.handle(Command::ToggleScreen), Effect::Popped);
        assert!(!app.screen_on());
        assert_eq!((app.depth(), app.ending()), (1, None));

        // From a dark screen, which comes on for it.
        assert_eq!(app.handle(Command::PowerMenu), Effect::Pushed);
        assert!(app.screen_on());
        app.handle(Command::Down);
        app.handle(Command::Select);
        assert_eq!(app.ending(), Some(Ending::Restart));
        app.handle(Command::Up);
        app.handle(Command::Select);
        assert_eq!(app.ending(), Some(Ending::PowerOff));
    }

    #[test]
    fn settings_says_which_build_this_is() {
        let mut app = app().with_version("0.2.0+23");
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        let about = list(&app).rows.last().unwrap();
        assert_eq!(
            (about.title.as_str(), about.value.as_str()),
            ("About", "0.2.0+23")
        );
    }

    #[test]
    fn the_clock_is_set_part_by_part_and_the_zone_from_two_lists() {
        // What the player's clock read before it was ever set.
        let clock = crate::FakeClock::new(1_583_178_083, 2 * 3600);
        let mut app = app().with_clock(Box::new(clock));
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        focus_on(&mut app, "Date & Time");
        assert_eq!(list(&app).rows[1].value, "Not set");
        app.handle(Command::Select);
        let choose = |app: &mut App, row: &str, value: &str| {
            let depth = app.depth();
            focus_on(app, row);
            assert_eq!(app.handle(Command::Select), Effect::Pushed);
            focus_on(app, value);
            assert_eq!(app.handle(Command::Select), Effect::Popped);
            assert_eq!(app.depth(), depth, "back where it is shown");
        };
        choose(&mut app, "Year", "2026");
        // Still earlier than DACOS itself, so not believed.
        assert_eq!(app.clock().unwrap().text(), None);
        choose(&mut app, "Month", "December");
        choose(&mut app, "Day", "19");
        choose(&mut app, "Hour", "20");
        choose(&mut app, "Minute", "15");
        assert_eq!(app.clock().unwrap().text().as_deref(), Some("20:15"));

        // A list opens on what is taken now.
        focus_on(&mut app, "Minute");
        app.handle(Command::Select);
        assert_eq!(list(&app).focus, 15);
        assert_eq!(list(&app).rows[15].tone, Tone::Action);
        app.back();

        // The zone: a part of the world, then the place. The moment stays
        // what it is, and is read off another wall.
        focus_on(&mut app, "Time Zone");
        app.handle(Command::Select);
        focus_on(&mut app, "America");
        app.handle(Command::Select);
        assert_eq!(list(&app).title, "America");
        focus_on(&mut app, "New York");
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!(list(&app).title, "Date & Time");
        assert_eq!(
            rows(&app)[0],
            ("Time Zone".to_string(), "New York".to_string())
        );
        assert_eq!(list(&app).rows[4].value, "13");

        // A minute later every page says so, also the ones underneath.
        app.tick(60_000);
        assert_eq!(list(&app).rows[5].value, "16");
        app.back();
        assert_eq!(list(&app).rows[1].value, "13:16");
        // February has no 30th to offer.
        focus_on(&mut app, "Date & Time");
        app.handle(Command::Select);
        choose(&mut app, "Month", "February");
        focus_on(&mut app, "Day");
        app.handle(Command::Select);
        assert_eq!(list(&app).rows.len(), 28);
    }

    #[test]
    fn a_network_is_joined_with_a_password_and_then_without() {
        use crate::wifi::{FAKE_JOIN_MS, FAKE_POWER_ON_MS, FakeWifi};
        let mut app = app().with_wifi(Box::new(FakeWifi::new()));
        focus_on(&mut app, "Settings");
        app.handle(Command::Select);
        assert_eq!(rows(&app)[0], ("Wi-Fi".to_string(), "Off".to_string()));
        focus_on(&mut app, "Wi-Fi");
        app.handle(Command::Select);
        assert_eq!(list(&app).rows.len(), 1, "only the switch while it is off");
        app.handle(Command::Select);
        app.tick(FAKE_POWER_ON_MS);
        app.tick(5_000);
        assert_eq!(list(&app).rows.len(), 7, "the switch, five, Search Again");
        assert_eq!(list(&app).rows[4].value, "Weak");

        // An open one is joined at a tap.
        focus_on(&mut app, "Corner Cafe");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        app.tick(FAKE_JOIN_MS);
        assert_eq!(
            list(&app).rows[1].title,
            "Corner Cafe",
            "the joined one first"
        );
        assert_eq!(list(&app).rows[1].subtitle, "Connected");

        // Another wants a password, and does not take a wrong one.
        let join = |app: &mut App, password: &str| {
            focus_on(app, "Olive Tree");
            assert_eq!(app.handle(Command::Select), Effect::Pushed);
            assert_eq!(app.press_key(Key::Join), Effect::None, "nothing typed");
            for c in password.chars() {
                app.press_key(Key::Char(c));
            }
            assert_eq!(app.press_key(Key::Join), Effect::Popped);
            app.tick(FAKE_JOIN_MS);
        };
        let said = |app: &App| {
            let there = list(app).rows.iter().find(|r| r.title == "Olive Tree");
            there.unwrap().subtitle.clone()
        };
        join(&mut app, "wrong-one");
        assert_eq!(said(&app), "Wrong password");
        join(&mut app, "peach-tree7");
        assert_eq!(said(&app), "Connected");

        // The one that is joined opens, and can be left: then it is joined
        // again without being asked. Forgotten, it asks.
        focus_on(&mut app, "Olive Tree");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        focus_on(&mut app, "Disconnect");
        app.handle(Command::Select);
        assert_eq!(list(&app).rows[0].value, "Not connected");
        focus_on(&mut app, "Connect");
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        app.tick(FAKE_JOIN_MS);
        assert_eq!(list(&app).rows[0].value, "Connected");
        focus_on(&mut app, "Forget This Network");
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!(said(&app), "");
        focus_on(&mut app, "Olive Tree");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        // With the buttons: one back from the first key is Join, and the
        // long press that goes back everywhere goes back here.
        app.handle(Command::Up);
        let Page::Keyboard(keyboard) = app.page() else {
            panic!("the keyboard")
        };
        assert_eq!(keyboard.layer.keys()[keyboard.focus], Key::Join);
        assert_eq!(app.back(), Effect::Popped);
        // What cannot be joined does nothing.
        focus_on(&mut app, "University");
        app.handle(Command::Select);
        assert!(app.wifi().unwrap().connected().is_none());
    }

    #[test]
    fn the_first_time_a_network_and_a_zone_are_asked_for_and_then_there_is_music() {
        use crate::wifi::{FAKE_JOIN_MS, FAKE_POWER_ON_MS, FakeWifi};
        use std::cell::Cell;
        use std::rc::Rc;
        let fresh = || {
            let done = Rc::new(Cell::new(0));
            let count = done.clone();
            let mut app = app()
                .with_clock(Box::new(crate::FakeClock::new(1_583_178_083, 0)))
                .with_wifi(Box::new(FakeWifi::new()))
                .with_set_up(Box::new(move || count.set(count.get() + 1)));
            app.tick(FAKE_POWER_ON_MS);
            app.tick(5_000);
            (app, done)
        };

        // With a network: it is joined, the zone chosen, and that is all.
        let (mut app, done) = fresh();
        assert_eq!(list(&app).title, "Welcome");
        assert_eq!(list(&app).rows[1].title, "Continue Without Wi-Fi");
        assert_eq!(app.back(), Effect::None, "there is nothing behind it");
        assert_eq!(app.open_controls(), Effect::None);
        focus_on(&mut app, "Corner Cafe");
        app.handle(Command::Select);
        app.tick(FAKE_JOIN_MS);
        focus_on(&mut app, "Continue");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Time Zone");
        // Back for another look at the networks, and on again.
        assert_eq!(app.back(), Effect::Popped);
        assert_eq!(list(&app).title, "Welcome");
        app.handle(Command::Select);
        focus_on(&mut app, "Asia");
        app.handle(Command::Select);
        focus_on(&mut app, "Jerusalem");
        assert_eq!(done.get(), 0);
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!((done.get(), app.depth(), app.setting_up()), (1, 1, false));
        assert_eq!(list(&app).title, "Today");
        assert_eq!(app.clock().unwrap().zone.as_deref(), Some("Asia/Jerusalem"));
        assert!(app.wifi().unwrap().connected().is_some());
        // From here on everything is as ever.
        assert_eq!(app.open_controls(), Effect::Pushed);

        // Without one: the radio goes off again, and the clock is set by
        // hand, or left.
        let (mut app, done) = fresh();
        focus_on(&mut app, "Continue Without Wi-Fi");
        app.handle(Command::Select);
        assert_eq!(app.wifi().unwrap().power, Power::Off);
        focus_on(&mut app, "Europe");
        app.handle(Command::Select);
        focus_on(&mut app, "Rome");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Date & Time");
        assert_eq!(list(&app).rows[0].title, "Year");
        focus_on(&mut app, "Year");
        app.handle(Command::Select);
        focus_on(&mut app, "2027");
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!(list(&app).rows[0].value, "2027");
        focus_on(&mut app, "Done");
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        assert_eq!((done.get(), app.depth()), (1, 1));
        assert_eq!(app.back(), Effect::None);
    }

    #[test]
    fn with_no_bluetooth_backend_the_switch_does_nothing() {
        let mut app = app();
        app.open_controls();
        assert_eq!(app.bluetooth().power, Power::Unavailable);
        app.handle(Command::Select);
        app.tick(5_000);
        assert_eq!(app.bluetooth().power, Power::Unavailable);
        // The page says so, and offers nothing.
        assert_eq!(app.hold(0), Effect::None);
        assert_eq!(app.open_live(Live::Bluetooth), Effect::Pushed);
        assert_eq!(rows(&app), pairs(&[("Bluetooth", "Not available")]));
        assert_eq!(list(&app).rows[0].switch, None);
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(app.bluetooth().power, Power::Unavailable);
    }

    #[test]
    fn the_player_is_told_where_a_queue_was_started_from() {
        let noted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut app = App::new(demo(), Box::new(Noting(FakePlayer::new(), noted.clone())));

        // The second mix, its third track.
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let slot = list(&app).mix.expect("a mix");
        app.handle(Command::Down);
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        // An album, its first track.
        app.handle(Command::Back);
        app.handle(Command::Back);
        focus_on(&mut app, "Albums");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        // Songs, its second track.
        app.handle(Command::Back);
        app.handle(Command::Back);
        app.handle(Command::Back);
        focus_on(&mut app, "Songs");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        assert_eq!(
            *noted.borrow(),
            [
                (2, PlayedFrom::Mix(slot)),
                (0, PlayedFrom::Album),
                (1, PlayedFrom::Library)
            ]
        );
    }

    fn titles(app: &App) -> Vec<String> {
        list(app).rows.iter().map(|r| r.title.clone()).collect()
    }

    fn row_titled(app: &App, title: &str) -> usize {
        titles(app).iter().position(|t| t == title).expect(title)
    }

    /// Opens, from Home, the first album with at least this many songs, and
    /// gives its songs.
    fn open_album(app: &mut App, songs: usize) -> Vec<TrackId> {
        let albums = row_titled(app, "Albums");
        assert_eq!(app.activate(albums), Effect::Pushed);
        let c = app.catalog();
        let at = c
            .albums()
            .iter()
            .position(|a| c.tracks_on(a.id).count() >= songs)
            .expect("an album that long");
        assert_eq!(app.activate(at), Effect::Pushed);
        list(app).rows.iter().filter_map(|r| r.track).collect()
    }

    fn artist_of(app: &App, track: TrackId) -> String {
        let c = app.catalog();
        c.artist_name(c.track(track).unwrap().artist).to_string()
    }

    #[test]
    fn the_heart_likes_the_song_that_is_on_and_its_menu_says_the_rest() {
        let mut app = app();
        assert_eq!(app.handle(Command::Like), Effect::None, "nothing is on");
        assert_eq!(app.handle(Command::SongMenu), Effect::None);
        let songs = open_album(&mut app, 3);
        app.activate(0);
        assert!(matches!(app.page(), Page::NowPlaying));
        assert!(!app.now_playing().unwrap().liked);
        assert_eq!(app.handle(Command::Like), Effect::Changed);
        assert!(app.now_playing().unwrap().liked);
        assert!(app.taste().likes(songs[0]));

        // Held, the heart opens the rest, on a page of the song's own.
        assert_eq!(app.handle(Command::SongMenu), Effect::Pushed);
        let artist = artist_of(&app, songs[0]);
        assert_eq!(
            titles(&app),
            [
                "Unlike",
                KIND_OF_MUSIC,
                "Hide This Song",
                &format!("Hide {artist}")
            ]
        );
        assert_eq!(
            list(&app).title,
            app.catalog().track(songs[0]).unwrap().title
        );
        assert_eq!(app.back(), Effect::Popped, "nothing said");
        assert!(app.taste().likes(songs[0]));

        // Each row says it, and goes back to the song.
        app.handle(Command::SongMenu);
        assert_eq!(app.activate(row_titled(&app, "Unlike")), Effect::Popped);
        assert!(matches!(app.page(), Page::NowPlaying));
        assert!(!app.now_playing().unwrap().liked);
        assert_eq!(app.player_state().track, Some(songs[0]), "it plays on");
    }

    #[test]
    fn a_hidden_song_is_passed_and_greyed_and_plays_only_when_chosen() {
        let mut app = app();
        let songs = open_album(&mut app, 3);
        app.activate(0);
        app.handle(Command::SongMenu);
        assert_eq!(
            app.activate(row_titled(&app, "Hide This Song")),
            Effect::Popped
        );
        assert!(matches!(app.page(), Page::NowPlaying));
        assert_eq!(
            app.player_state().track,
            Some(songs[1]),
            "not heard any longer"
        );
        app.back();
        assert_eq!(list(&app).rows[0].tone, Tone::Muted);
        assert_eq!(list(&app).rows[1].tone, Tone::Normal);

        // The album played from another of its songs leaves it out.
        app.activate(2);
        assert_eq!(app.player_state().queue_len, songs.len() - 1);
        // Back from the song after it, Previous goes past it too.
        app.back();
        app.activate(1);
        app.handle(Command::NextTrack);
        assert_eq!(app.player_state().track, Some(songs[2]));

        // Chosen, it plays, and the songs after it with it.
        app.back();
        app.activate(0);
        assert_eq!(app.player_state().track, Some(songs[0]));
        assert_eq!(app.player_state().queue_len, songs.len());

        // Held in the list, it can be shown again.
        app.back();
        assert_eq!(app.hold(0), Effect::Pushed);
        assert_eq!(
            app.activate(row_titled(&app, "Show This Song")),
            Effect::Popped
        );
        assert_eq!(list(&app).rows[0].tone, Tone::Normal);
        assert!(!app.taste().hides(app.catalog(), songs[0]));
    }

    #[test]
    fn previous_goes_back_past_a_hidden_song() {
        let mut app = app();
        let songs = open_album(&mut app, 3);
        assert_eq!(app.hold(1), Effect::Pushed);
        app.activate(row_titled(&app, "Hide This Song"));
        // Chosen, the hidden song plays; then the third, without the second.
        app.activate(0);
        app.handle(Command::NextTrack);
        assert_eq!(app.player_state().track, Some(songs[2]));
        app.handle(Command::PreviousTrack);
        assert_eq!(app.player_state().track, Some(songs[0]));
    }

    #[test]
    fn a_song_hidden_while_its_queue_plays_is_passed_when_it_comes_up() {
        let mut app = app();
        let songs = open_album(&mut app, 3);
        app.activate(0);
        app.back();
        assert_eq!(app.hold(1), Effect::Pushed);
        assert_eq!(
            app.activate(row_titled(&app, "Hide This Song")),
            Effect::Popped
        );
        assert_eq!(
            app.player_state().track,
            Some(songs[0]),
            "the one on plays on"
        );
        // At its end the next song is the hidden one, and it is passed.
        let length = u32::from(app.catalog().track(songs[0]).unwrap().duration_s) * 1000;
        assert!(app.tick(length + 10));
        assert_eq!(app.player_state().track, Some(songs[2]));
    }

    #[test]
    fn an_artist_held_in_a_list_is_hidden_with_all_their_songs_and_shown_again() {
        let mut app = app();
        app.activate(row_titled(&app, "Artists"));
        let name = list(&app).rows[0].title.clone();
        assert_eq!(app.hold(0), Effect::Pushed);
        assert_eq!(list(&app).title, name);
        assert_eq!(titles(&app), [KIND_OF_MUSIC, &format!("Hide {name}")]);
        assert_eq!(app.activate(1), Effect::Popped);
        assert_eq!(list(&app).rows[0].tone, Tone::Muted);
        assert_eq!(list(&app).rows[1].tone, Tone::Normal);

        // Their songs are greyed everywhere, and no one else's.
        app.back();
        app.activate(row_titled(&app, "Songs"));
        let c = app.catalog();
        for row in &list(&app).rows {
            let theirs = c.artist_name(c.track(row.track.unwrap()).unwrap().artist) == name;
            assert_eq!(row.tone == Tone::Muted, theirs, "{}", row.title);
        }
        app.back();
        app.activate(row_titled(&app, "Artists"));
        app.hold(0);
        assert_eq!(titles(&app), [KIND_OF_MUSIC, &format!("Show {name}")]);
        app.activate(1);
        assert_eq!(list(&app).rows[0].tone, Tone::Normal);
    }

    #[test]
    fn a_song_not_for_its_mix_is_left_out_of_that_mix_only() {
        let mut app = app();
        assert_eq!(app.activate(0), Effect::Pushed, "the first mix");
        let songs: Vec<TrackId> = list(&app).rows.iter().filter_map(|r| r.track).collect();
        app.activate(0);
        app.handle(Command::SongMenu);
        assert_eq!(titles(&app)[1], "Not for This Mix");
        assert_eq!(app.activate(1), Effect::Popped);
        assert_eq!(app.player_state().track, Some(songs[1]));
        assert!(
            !app.taste().hides(app.catalog(), songs[0]),
            "it is not hidden"
        );

        // Greyed in the mix, its menu says it no more, and it is left out of
        // the mix when it is played again.
        app.back();
        assert_eq!(list(&app).rows[0].tone, Tone::Muted);
        app.hold(0);
        assert!(!titles(&app).contains(&"Not for This Mix".to_string()));
        app.back();
        app.activate(2);
        assert_eq!(app.player_state().queue_len, songs.len() - 1);

        // Anywhere else it is as it was.
        app.back();
        app.back();
        app.activate(row_titled(&app, "Songs"));
        let row = list(&app)
            .rows
            .iter()
            .find(|r| r.track == Some(songs[0]))
            .unwrap();
        assert_eq!(row.tone, Tone::Normal);
    }

    #[test]
    fn a_song_or_its_artist_is_said_to_be_of_another_kind() {
        let mut app = app();
        app.activate(row_titled(&app, "Songs"));
        let song = list(&app).rows[0].track.unwrap();
        let artist = app.catalog().track(song).unwrap().artist;
        let name = app.catalog().artist_name(artist).to_string();
        let kind = |app: &App, song| app.taste().kind_of(app.catalog(), song);

        // From the song's page: the kinds by name, and then for whom.
        app.hold(0);
        assert_eq!(
            app.activate(row_titled(&app, KIND_OF_MUSIC)),
            Effect::Pushed
        );
        let rows = titles(&app);
        assert_eq!(rows.len(), kinds::KINDS.len() + 1);
        assert_eq!(rows[..3], ["Automatic", "Blues", "Brazilian"]);
        assert_eq!(list(&app).focus, 0, "nothing was said yet");
        app.activate(row_titled(&app, "Israeli"));
        assert_eq!(titles(&app), ["Only This Song", "All by This Artist"]);
        assert_eq!(list(&app).rows[1].subtitle, name);
        assert_eq!(app.activate(0), Effect::Popped);
        assert_eq!(list(&app).title, "Songs", "back where it began");
        assert_eq!(kind(&app, song), Some(16));
        let others: Vec<TrackId> = (app.catalog().tracks().iter())
            .filter(|t| t.artist == artist && t.id != song)
            .map(|t| t.id)
            .collect();
        assert!(!others.is_empty() && others.iter().all(|&t| kind(&app, t).is_none()));

        // Its page says so, and the kind is found chosen.
        app.hold(0);
        let row = row_titled(&app, KIND_OF_MUSIC);
        assert_eq!(list(&app).rows[row].value, "Israeli");
        app.activate(row);
        assert_eq!(list(&app).focus, row_titled(&app, "Israeli"));
        app.activate(row_titled(&app, "Jazz"));
        app.activate(1);
        assert!(
            others
                .iter()
                .chain([&song])
                .all(|&t| kind(&app, t) == Some(8))
        );

        // From the artist's page it is of all of them at once, and so is
        // taking it back.
        app.back();
        app.activate(row_titled(&app, "Artists"));
        let at = row_titled(&app, &name);
        app.hold(at);
        app.activate(row_titled(&app, KIND_OF_MUSIC));
        assert_eq!(list(&app).focus, row_titled(&app, "Jazz"));
        assert_eq!(app.activate(0), Effect::Popped);
        assert_eq!(list(&app).title, "Artists");
        assert!(
            others
                .iter()
                .chain([&song])
                .all(|&t| kind(&app, t).is_none())
        );
        // Nothing of it hides a song.
        assert!(!app.taste().hides(app.catalog(), song));
    }

    #[test]
    fn what_was_said_before_is_shown_from_the_start() {
        let mut taste = Taste::new();
        let c = demo();
        let first = c.artists()[0].id;
        let song = c.tracks().iter().find(|t| t.artist == first).unwrap().id;
        taste.apply(&c, song, Said::HideArtist);
        let mut app = App::new(c, Box::new(FakePlayer::new())).with_taste(taste);
        app.activate(row_titled(&app, "Artists"));
        assert_eq!(list(&app).rows[0].tone, Tone::Muted);
        assert_eq!(list(&app).rows[1].tone, Tone::Normal);
    }

    fn tracks_listed(app: &App) -> Vec<TrackId> {
        list(app).rows.iter().filter_map(|r| r.track).collect()
    }

    #[test]
    fn likes_and_hides_hold_when_the_library_changes() {
        let whole = crate::catalog::demo();
        let without = |gone: Option<TrackId>| {
            let there = |t: &&crate::catalog::Track| Some(t.id) != gone;
            Catalog::new(
                whole.artists().to_vec(),
                whole.albums().to_vec(),
                whole.tracks().iter().filter(there).cloned().collect(),
                whole.mixes().to_vec(),
            )
        };
        let (send, news) = std::sync::mpsc::channel();
        let come = |app: &mut App, catalog| {
            let arrival = Arrival {
                catalog,
                albums: Vec::new(),
                mixes: Mixes::Same,
            };
            send.send(arrival).unwrap();
            app.tick(16);
            app.take_in(&mut []).unwrap();
        };
        let mut app =
            App::new(without(None), Box::new(FakePlayer::new())).with_arrivals(Box::new(news));
        let songs = open_album(&mut app, 3);
        for n in [1, 0] {
            app.hold(n);
            app.activate(row_titled(&app, "Like"));
        }
        app.hold(2);
        app.activate(row_titled(&app, "Hide This Song"));
        come(&mut app, without(None));
        assert_eq!(list(&app).rows[2].tone, Tone::Muted, "still greyed");
        app.back();
        app.back();
        app.activate(row_titled(&app, "Liked Songs"));
        app.activate(1);
        app.back();
        assert_eq!(list(&app).focus, 1);

        // One goes and comes back while the page is open; its like is kept.
        come(&mut app, without(Some(songs[0])));
        assert_eq!(tracks_listed(&app), [songs[1]]);
        assert_eq!(list(&app).focus, 0, "on the same song");
        come(&mut app, without(None));
        assert_eq!(tracks_listed(&app), [songs[0], songs[1]]);
        assert_eq!(list(&app).focus, 1);
    }

    /// The demo with other mixes: the first slot has the songs of the last
    /// mix under a new name, and the last slot has none.
    fn tomorrow() -> Catalog {
        let c = demo();
        let mut mixes = c.mixes().to_vec();
        let last = mixes.pop().unwrap();
        mixes[0].title = "Tomorrow".into();
        mixes[0].tracks = last.tracks;
        Catalog::new(
            c.artists().to_vec(),
            c.albums().to_vec(),
            c.tracks().to_vec(),
            mixes,
        )
    }

    /// Hands the app another day's mixes.
    fn day_turns(app: &mut App, send: &std::sync::mpsc::Sender<Arrival>) {
        let arrival = Arrival {
            catalog: tomorrow(),
            albums: Vec::new(),
            mixes: Mixes::NewDay,
        };
        send.send(arrival).unwrap();
        app.tick(16);
        let mut tops = vec![0; app.depth()];
        app.take_in(&mut tops).unwrap();
    }

    /// How often it was asked, and what it answers.
    type Asked = (usize, Option<Looked>, Option<Arrival>);

    /// A card that is looked through when the test says so.
    #[derive(Clone, Default)]
    struct FakeCard(std::rc::Rc<std::cell::RefCell<Asked>>);

    impl Arrivals for FakeCard {
        fn take(&mut self) -> Option<Arrival> {
            self.0.borrow_mut().2.take()
        }
        fn can_look(&self) -> bool {
            true
        }
        fn look(&mut self) {
            self.0.borrow_mut().0 += 1;
        }
        fn looked(&mut self) -> Option<Looked> {
            self.0.borrow_mut().1.take()
        }
    }

    #[test]
    fn the_card_is_looked_through_once_at_a_time_and_it_is_said() {
        let card = FakeCard::default();
        let mut app = app().with_arrivals(Box::new(card.clone()));
        app.open_live(Live::Settings);
        let row = row_titled(&app, "Scan for Songs");
        app.activate(row);
        assert_eq!(titles(&app)[row], "Scanning…");
        app.activate(row);
        assert_eq!(card.0.borrow().0, 1, "it is going on already");
        assert_eq!(app.message(), None);

        let known = Catalog::new(
            demo().artists().to_vec(),
            demo().albums().to_vec(),
            demo().tracks()[1..].to_vec(),
            Vec::new(),
        );
        let left = known.tracks().len();
        card.0.borrow_mut().2 = Some(Arrival {
            catalog: known,
            albums: Vec::new(),
            mixes: Mixes::Same,
        });
        card.0.borrow_mut().1 = Some(Looked::Found(Found {
            gone: 1,
            ..Found::default()
        }));
        app.tick(16);
        assert!(app.has_arrivals(), "what it says can be seen");
        app.take_in(&mut vec![0; app.depth()]).unwrap();
        assert_eq!(app.catalog().tracks().len(), left);
        assert_eq!(titles(&app)[row], "Scan for Songs");
        assert_eq!(app.message().unwrap().title, "1 Song Gone");
        assert_eq!(app.message_mark(), Mark::Done);
        app.message_shown();
        assert_eq!(app.open_message(), Effect::None);

        app.activate(row);
        assert_eq!(card.0.borrow().0, 2, "it can be asked for again");
        card.0.borrow_mut().1 = Some(Looked::Unreadable);
        app.tick(16);
        assert_eq!(app.message().unwrap().title, "Scan Failed");
        assert_eq!(app.message_mark(), Mark::Failed);
    }

    #[test]
    fn an_album_whose_songs_have_gone_keeps_its_name() {
        let (send, news) = std::sync::mpsc::channel();
        let mut app = app().with_arrivals(Box::new(news));
        open_album(&mut app, 0);
        let title = list(&app).title.clone();
        let nothing = Catalog::new(Vec::new(), Vec::new(), Vec::new(), Vec::new());
        send.send(Arrival {
            catalog: nothing,
            albums: Vec::new(),
            mixes: Mixes::Same,
        })
        .unwrap();
        app.tick(16);
        app.take_in(&mut vec![0; app.depth()]).unwrap();
        assert_eq!(
            (list(&app).title.clone(), list(&app).rows.len()),
            (title, 0)
        );
        // Nothing is there to be chosen, and nothing breaks.
        app.handle(Command::Down);
        app.handle(Command::Select);
        app.back();
    }

    #[test]
    fn what_was_found_is_said_in_few_words() {
        let says = |new, gone, changed, broken| {
            let (title, text) = Found {
                new,
                gone,
                changed,
                broken,
            }
            .says();
            format!("{title}: {text}")
        };
        assert_eq!(says(0, 0, 0, 0), "No New Songs: Nothing has changed");
        assert_eq!(says(0, 0, 0, 2), "No New Songs: 2 could not be read");
        assert_eq!(says(1, 0, 0, 0), "1 New Song: Added to your library");
        assert_eq!(says(12, 0, 3, 0), "12 New Songs: Added to your library");
        assert_eq!(says(12, 4, 0, 0), "12 New Songs: 4 no longer there");
        assert_eq!(says(0, 4, 0, 0), "4 Songs Gone: No longer on the card");
        assert_eq!(says(0, 0, 3, 0), "Songs Updated: No new ones were found");
    }

    /// Presses Play as a key does, and does what comes of it.
    fn play_key(app: &mut App) {
        for command in app.key(Button::Play, Press::Short).into_iter().flatten() {
            app.handle(command);
        }
    }

    fn time_goes(app: &mut App, ms: u32) {
        app.tick(ms);
        if app.play_is_due() {
            app.handle(Command::PlayPause);
        }
    }

    #[test]
    fn play_pressed_twice_likes_the_song_and_does_not_pause_it() {
        let mut app = app().with_double_press(DoublePress::Like, Box::new(|_| ()));
        open_album(&mut app, 0);
        app.activate(0);
        app.handle(Command::ToggleScreen);
        let track = app.player_state().track.unwrap();
        play_key(&mut app);
        time_goes(&mut app, DOUBLE_PRESS_MS - 50);
        assert!(app.player_state().playing, "it waits for a second one");
        play_key(&mut app);
        time_goes(&mut app, 5_000);
        assert!(app.player_state().playing);
        assert_eq!(app.taste.liked(), &[track]);
        // In the dark there is no telling whether it was liked already, so
        // it never takes the like back.
        play_key(&mut app);
        play_key(&mut app);
        assert_eq!(app.taste.liked(), &[track]);
        app.handle(Command::ToggleScreen);
        while app.depth() > 1 {
            app.back();
        }
        assert_eq!(app.message(), None, "nothing is said long after");
        play_key(&mut app);
        play_key(&mut app);
        assert_eq!(app.message().unwrap().title, "Already Liked");
        assert_eq!(app.message_mark(), Mark::Done);
    }

    #[test]
    fn play_pressed_once_pauses_a_moment_later_or_before_another_key() {
        let mut app = app().with_double_press(DoublePress::Like, Box::new(|_| ()));
        open_album(&mut app, 0);
        app.activate(0);
        play_key(&mut app);
        time_goes(&mut app, DOUBLE_PRESS_MS);
        assert!(!app.player_state().playing);
        time_goes(&mut app, 5_000);
        assert!(!app.player_state().playing, "once");
        assert_eq!(
            app.key(Button::Next, Press::Short),
            [None, Some(Command::NextTrack)]
        );
        play_key(&mut app);
        assert_eq!(
            app.key(Button::Next, Press::Short),
            [Some(Command::PlayPause), Some(Command::NextTrack)]
        );
        assert!(app.taste.liked().is_empty());

        // Off, there is nothing to wait for.
        let mut app = self::app().with_double_press(DoublePress::Off, Box::new(|_| ()));
        let at_once = [None, Some(Command::PlayPause)];
        assert_eq!(app.key(Button::Play, Press::Short), at_once);
        assert_eq!(app.key(Button::Play, Press::Short), at_once);
    }

    #[test]
    fn play_pressed_twice_shuffles_and_puts_in_order_again() {
        let mut app = app().with_double_press(DoublePress::Shuffle, Box::new(|_| ()));
        open_album(&mut app, 0);
        app.activate(0);
        app.back();
        for (mode, said) in [
            (PlayMode::Shuffle, "Shuffle On"),
            (PlayMode::InOrder, "Shuffle Off"),
        ] {
            play_key(&mut app);
            play_key(&mut app);
            assert_eq!(app.player_state().mode, mode);
            assert_eq!(app.message().unwrap().title, said);
            app.message_shown();
        }
        assert!(app.player_state().playing);
        // With nothing on there is nothing to like, and nothing breaks.
        let mut app = self::app().with_double_press(DoublePress::Like, Box::new(|_| ()));
        play_key(&mut app);
        play_key(&mut app);
        assert_eq!(app.message(), None);
    }

    #[test]
    fn a_new_days_mixes_are_on_home_and_in_the_open_mix() {
        let (send, news) = std::sync::mpsc::channel();
        let mut app = app().with_arrivals(Box::new(news));
        let last = app.catalog().mixes().last().unwrap().title.clone();
        focus_on(&mut app, "Albums");
        day_turns(&mut app, &send);
        let home = titles(&app);
        assert_eq!(home[0], "Tomorrow");
        assert!(!home.contains(&last), "it has no mix today");
        assert_eq!(home[list(&app).focus], "Albums", "the focus has not moved");

        let (send, news) = std::sync::mpsc::channel();
        let mut app = self::app().with_arrivals(Box::new(news));
        app.activate(0);
        day_turns(&mut app, &send);
        assert_eq!(list(&app).title, "Tomorrow");
        assert_eq!(tracks_listed(&app), tomorrow().mixes()[0].tracks);
        app.back();
        assert_eq!(titles(&app)[0], "Tomorrow");
    }

    #[test]
    fn an_open_mix_that_is_no_more_keeps_its_songs_as_songs_of_no_mix() {
        let (send, news) = std::sync::mpsc::channel();
        let mut app = app().with_arrivals(Box::new(news));
        let last = app.catalog().mixes().last().unwrap().title.clone();
        app.activate(row_titled(&app, &last));
        let songs = tracks_listed(&app);
        day_turns(&mut app, &send);
        assert_eq!(
            (list(&app).title.clone(), tracks_listed(&app)),
            (last, songs.clone())
        );
        app.hold(1);
        assert!(!titles(&app).contains(&"Not for This Mix".to_string()));
        app.back();
        app.activate(1);
        assert_eq!(app.player_state().track, Some(songs[1]));
        assert_eq!(app.now_playing().unwrap().reason, "");
    }

    #[test]
    fn what_plays_from_a_mix_goes_on_when_the_day_turns() {
        let (send, news) = std::sync::mpsc::channel();
        let mut app = app().with_arrivals(Box::new(news));
        let old = list(&app).rows[0].title.clone();
        app.activate(0);
        let songs = tracks_listed(&app);
        // The second song is not for this mix; the menu of the third is open.
        app.hold(1);
        app.activate(row_titled(&app, "Not for This Mix"));
        app.activate(0);
        app.back();
        app.hold(2);
        assert!(titles(&app).contains(&"Not for This Mix".to_string()));
        let before = app.player_state();
        day_turns(&mut app, &send);
        assert!(
            !titles(&app).contains(&"Not for This Mix".to_string()),
            "that would be said of today's mix"
        );
        assert!(!app.taste().keeps_out(0, songs[1]), "that was yesterday's");
        let now = app.player_state();
        assert_eq!(
            (now.track, now.playing, now.queue_len, now.queue_index),
            (before.track, true, before.queue_len, before.queue_index)
        );
        assert_eq!(app.now_playing().unwrap().reason, "", "not today's reasons");

        // With a song in Up Next the queue names what comes after it.
        app.back();
        app.hold(2);
        app.activate(row_titled(&app, "Add to Queue"));
        app.open_now_playing();
        assert_eq!(app.open_queue(), Effect::Pushed);
        assert!(
            titles(&app).contains(&format!("Next from {old}")),
            "{:?}",
            titles(&app)
        );
    }

    #[test]
    fn liked_songs_lists_the_songs_liked_the_newest_first() {
        let mut app = app();
        assert!(!titles(&app).contains(&"Liked Songs".to_string()));
        let songs = open_album(&mut app, 3);
        for n in [1, 0] {
            assert_eq!(app.hold(n), Effect::Pushed);
            app.activate(row_titled(&app, "Like"));
        }
        app.back();
        app.back();
        let at = row_titled(&app, "Liked Songs");
        assert_eq!(titles(&app)[at + 1], "Artists", "first in the library");
        assert_eq!(app.activate(at), Effect::Pushed);
        assert_eq!(tracks_listed(&app), [songs[0], songs[1]]);

        // Played from there, the queue is the list.
        app.activate(1);
        assert_eq!(app.player_state().track, Some(songs[1]));
        assert_eq!(app.player_state().queue_len, 2);

        // Unliked on Now Playing, it has left the list under it, and the
        // focus is on the song it was on before.
        app.handle(Command::Like);
        app.back();
        assert_eq!(list(&app).title, "Liked Songs");
        assert_eq!(tracks_listed(&app), [songs[0]]);
        assert_eq!(list(&app).focus, 0);

        // Liked again, it comes first.
        app.open_now_playing();
        app.handle(Command::Like);
        app.back();
        assert_eq!(tracks_listed(&app), [songs[1], songs[0]]);

        // The last ones unliked from their own rows: the page says so, and
        // Home has the row no more.
        for _ in 0..2 {
            app.hold(0);
            assert_eq!(app.activate(row_titled(&app, "Unlike")), Effect::Popped);
        }
        assert_eq!(titles(&app), ["No liked songs"]);
        assert_eq!(list(&app).rows[0].tone, Tone::Muted);
        app.back();
        assert!(!titles(&app).contains(&"Liked Songs".to_string()));
    }

    #[test]
    fn songs_liked_before_are_there_from_the_start_and_hidden_ones_greyed() {
        let c = demo();
        let [a, b] = [0, 1].map(|n| c.tracks()[n].id);
        let mut taste = Taste::new();
        taste.apply(&c, a, Said::Like);
        taste.apply(&c, b, Said::Like);
        taste.apply(&c, a, Said::HideSong);
        let mut app = App::new(c, Box::new(FakePlayer::new())).with_taste(taste);
        app.activate(row_titled(&app, "Liked Songs"));
        assert_eq!(tracks_listed(&app), [b, a]);
        assert_eq!(list(&app).rows[1].tone, Tone::Muted);
        assert_eq!(list(&app).rows[0].tone, Tone::Normal);
    }

    fn playing_order(app: &App) -> Vec<TrackId> {
        list(app).rows.iter().filter_map(|r| r.track).collect()
    }

    #[test]
    fn the_queue_lists_what_is_played_and_a_song_of_it_is_gone_to() {
        let mut app = app();
        assert_eq!(app.open_queue(), Effect::None, "nothing is on");
        let songs = open_album(&mut app, 3);
        app.activate(1);
        assert_eq!(app.open_queue(), Effect::Pushed);
        assert!(list(&app).is_queue());
        assert_eq!(list(&app).title, "Queue");
        assert_eq!(playing_order(&app), songs, "those before it too");
        assert_eq!(list(&app).focus, 1, "on the song that is on");
        assert_eq!(app.open_queue(), Effect::None, "it is open already");

        // A song is gone to, in the same queue, and shown.
        assert_eq!(app.activate(2), Effect::Popped);
        assert!(matches!(app.page(), Page::NowPlaying));
        let state = app.player_state();
        assert_eq!((state.track, state.queue_index), (Some(songs[2]), 2));
        assert_eq!(state.queue_len, songs.len());

        // The one that is on is not started again, but plays on.
        app.tick(42_000);
        app.handle(Command::PlayPause);
        app.open_queue();
        assert_eq!(app.handle(Command::Select), Effect::Popped);
        let state = app.player_state();
        assert_eq!((state.track, state.playing), (Some(songs[2]), true));
        assert_eq!(state.position_ms, 42_000);

        // Loop One was for the song that was on.
        app.handle(Command::PreviousTrack);
        while app.player_state().mode != PlayMode::LoopOne {
            app.handle(Command::NextMode);
        }
        app.open_queue();
        app.activate(0);
        assert_eq!(app.player_state().mode, PlayMode::InOrder);
        assert_eq!(app.player_state().track, Some(songs[0]));
    }

    #[test]
    fn the_way_out_of_the_queue_is_now_playing_and_never_a_second_one() {
        let mut app = app();
        open_album(&mut app, 3);
        app.activate(0);
        let depth = app.depth();
        app.open_queue();
        assert_eq!(app.back(), Effect::Popped);
        assert_eq!((app.page(), app.depth()), (&Page::NowPlaying, depth));
        app.open_queue();
        assert_eq!(app.open_now_playing(), Effect::Popped, "the mini player");
        assert_eq!((app.page(), app.depth()), (&Page::NowPlaying, depth));
        app.open_queue();
        assert_eq!(app.hold(1), Effect::Pushed);
        assert_eq!(app.open_now_playing(), Effect::Popped, "from a song's page");
        assert_eq!((app.page(), app.depth()), (&Page::NowPlaying, depth));
    }

    #[test]
    fn the_queue_follows_the_order_it_is_played_in() {
        let mut app = app();
        app.activate(row_titled(&app, "Songs"));
        let songs = playing_order(&app);
        app.activate(4);
        app.open_queue();
        assert_eq!((playing_order(&app), list(&app).focus), (songs.clone(), 4));

        // Shuffled from the mini player: the song that is on, then the rest.
        let version = app.queue_version();
        app.handle(Command::NextMode);
        assert_eq!(app.player_state().mode, PlayMode::Shuffle);
        assert_ne!(app.queue_version(), version);
        let shuffled = playing_order(&app);
        assert_eq!((shuffled[0], list(&app).focus), (songs[4], 0));
        assert_ne!(shuffled, songs);
        let mut all = shuffled.clone();
        all.sort_unstable();
        let mut before = songs.clone();
        before.sort_unstable();
        assert_eq!(all, before, "every song, once");

        // What it says comes next is what comes next, and it stays as it is.
        let version = app.queue_version();
        app.handle(Command::NextTrack);
        app.tick(16);
        assert_eq!(app.player_state().track, Some(shuffled[1]));
        assert_eq!(playing_order(&app), shuffled);
        assert_eq!(app.queue_version(), version);

        // At its end the songs are mixed afresh, and so is the page.
        app.activate(shuffled.len() - 1);
        app.open_queue();
        app.handle(Command::NextTrack);
        app.tick(16);
        assert_eq!(app.player_state().track, Some(playing_order(&app)[0]));
        assert_ne!(app.queue_version(), version);

        // Out of shuffle, it is the list again.
        app.handle(Command::NextMode);
        assert_eq!(playing_order(&app), songs);
        assert_eq!(list(&app).focus, app.player_state().queue_index);
    }

    #[test]
    fn a_song_hidden_from_the_queue_is_greyed_and_plays_when_it_is_tapped() {
        let mut app = app();
        // A mix, whose songs can also be said not to be for it.
        app.activate(0);
        let mix = playing_order(&app);
        app.activate(0);
        app.open_queue();
        assert_eq!(app.hold(1), Effect::Pushed);
        assert!(titles(&app).contains(&"Not for This Mix".to_string()));
        app.activate(row_titled(&app, "Hide This Song"));
        assert!(list(&app).is_queue());
        assert_eq!(list(&app).rows[1].tone, Tone::Muted);
        assert_eq!(playing_order(&app), mix);

        // It is passed when it comes, and plays when it is chosen.
        app.handle(Command::NextTrack);
        assert_eq!(app.player_state().track, Some(mix[2]));
        app.activate(1);
        app.tick(16);
        assert_eq!(app.player_state().track, Some(mix[1]));
        app.open_queue();
        assert!(list(&app).mix.is_some(), "still the mix");
    }

    /// Chooses a row of the page a held song opens.
    fn choose(app: &mut App, held: usize, title: &str) {
        assert_eq!(app.hold(held), Effect::Pushed);
        assert_eq!(app.activate(row_titled(app, title)), Effect::Popped);
    }

    fn queued(app: &App) -> Vec<TrackId> {
        let len = app.player_state().queue_len;
        (0..len).filter_map(|at| app.player.queued(at)).collect()
    }

    #[test]
    fn songs_of_any_list_are_put_into_the_queue() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        app.hold(0);
        assert_eq!(titles(&app)[0], "Like", "there is no queue to put it in");
        app.back();
        app.activate(0);
        app.back();

        choose(&mut app, 2, "Play Next");
        let title = app.catalog().track(songs[2]).unwrap().title.clone();
        let said = app.message().unwrap();
        assert_eq!((said.title.as_str(), said.text), ("Plays Next", title));
        choose(&mut app, 1, "Add to Queue");
        assert_eq!(app.player_state().up_next, 2);
        assert!(app.answers(), "said at once");
        app.message_shown();
        assert!(!app.answers() && app.message().is_none());
        let mut wanted = songs.clone();
        wanted.splice(1..1, [songs[2], songs[1]]);
        assert_eq!(queued(&app), wanted);
        assert_eq!(app.player_state().track, Some(songs[0]), "it plays on");
        app.handle(Command::NextTrack);
        assert_eq!(app.player_state().track, Some(songs[2]));

        // The message leads to what plays.
        assert_eq!(app.open_message(), Effect::Pushed);
        assert!(matches!(app.page(), Page::NowPlaying));

        // The song that is there twice is on once.
        app.open_queue();
        assert_eq!(list(&app).focus, 1);
        let places: Vec<_> = list(&app).rows.iter().filter_map(Row::place).collect();
        assert_eq!(places, (0..wanted.len()).collect::<Vec<_>>());
        assert_ne!(app.activate(4), Effect::Popped, "a name is not a song");
        assert_eq!(app.activate(5), Effect::Popped);
        let state = app.player_state();
        assert_eq!((state.track, state.queue_index), (Some(songs[1]), 1));
        assert_eq!(state.up_next, 1, "it was not the one of Up Next");
    }

    #[test]
    fn up_next_has_its_own_part_of_the_queue() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        let album = list(&app).title.clone();
        app.activate(0);
        app.open_queue();
        assert_eq!(playing_order(&app), songs);
        assert_eq!(list(&app).rows.len(), songs.len(), "no names without it");
        app.back();
        app.back();
        for held in [3, 2] {
            assert_eq!(app.sideways(held, true), Sideways::UpNext);
            assert_eq!(app.take_sideways(held, true), Effect::Changed);
            assert_eq!(app.message().unwrap().title, "Added to Queue");
        }
        app.open_now_playing();
        app.open_queue();
        let name = |app: &App, row: usize| {
            let row = &list(app).rows[row];
            (row.tone == Tone::Heading).then(|| (row.title.clone(), row.value.clone()))
        };
        let up_next = Some(("Up Next".to_string(), "Clear".to_string()));
        let rest = Some((format!("Next from {album}"), String::new()));
        assert_eq!(
            (name(&app, 1), name(&app, 4)),
            (up_next.clone(), rest.clone())
        );
        assert_eq!(queued(&app)[..4], [songs[0], songs[3], songs[2], songs[1]]);

        // The names go down with the song that is on, and the page stays.
        let turns = app.queue_version();
        app.handle(Command::NextTrack);
        app.tick(16);
        assert_eq!((name(&app, 2), name(&app, 4)), (up_next, rest));
        app.handle(Command::NextTrack);
        app.tick(16);
        assert_eq!(playing_order(&app)[..3], [songs[0], songs[2], songs[1]]);
        assert!(list(&app).rows.iter().all(|row| row.tone != Tone::Heading));
        assert_eq!(app.queue_version(), turns, "a song heard is no other list");
        app.handle(Command::NextTrack);
        app.tick(16);
        assert_eq!(playing_order(&app), songs, "and the album goes on");

        // Its songs are taken out sideways, and others put into it.
        assert_eq!(app.sideways(1, false), Sideways::Nothing, "it is on");
        assert_eq!(app.take_sideways(1, false), Effect::None);
        assert_eq!(app.take_sideways(3, true), Effect::Changed);
        assert_eq!(app.take_sideways(0, true), Effect::Changed);
        assert_eq!(queued(&app)[..3], [songs[1], songs[3], songs[0]]);
        assert_eq!(app.player_state().up_next, 2);
        assert_eq!(app.sideways(2, true), Sideways::Nothing, "it is there");
        assert_eq!(app.sideways(1, true), Sideways::NoSong);
        app.take_sideways(2, false);
        assert_eq!(queued(&app)[..2], [songs[1], songs[0]]);
        // All of it at once, by its name.
        app.activate(1);
        assert_eq!(app.player_state().up_next, 0);
        assert!(!queued(&app).contains(&songs[0]));
    }

    #[test]
    fn up_next_comes_after_the_song_chosen_in_another_list() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        assert_eq!(app.sideways(1, true), Sideways::UpNext);
        app.take_sideways(1, true);
        assert_eq!(app.message().unwrap().title, "Nothing Is Playing");
        assert_eq!(app.player_state().track, None);
        app.activate(0);
        app.back();
        choose(&mut app, 2, "Hide This Song");
        app.take_sideways(2, true);
        app.back();
        assert_eq!(app.sideways(0, true), Sideways::NoSong, "an album");

        // Another album, and a third put behind it as a whole.
        let other = (0..9).find(|&row| {
            let Action::Open(Target::Album(album)) = list(&app).rows[row].action else {
                return false;
            };
            !app.catalog()
                .tracks_on(album)
                .any(|t| songs.contains(&t.id))
        });
        let other = other.unwrap();
        app.activate(other);
        let its = playing_order(&app);
        app.activate(0);
        app.back();
        app.back();
        assert_eq!(queued(&app)[..3], [its[0], songs[2], its[1]]);
        choose(&mut app, other, "Add to Queue");
        assert_eq!(app.player_state().up_next, 1 + its.len());
        app.handle(Command::NextTrack);
        assert_eq!(
            app.player_state().track,
            Some(songs[2]),
            "hidden, but chosen"
        );
    }

    #[test]
    fn songs_are_taken_out_of_the_queue_and_put_next() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        app.activate(1);
        app.open_queue();
        let turns = app.queue_version();
        app.hold(1);
        assert_eq!(titles(&app)[0], "Like", "the song that is on stays");
        app.back();
        app.hold(2);
        assert_eq!(titles(&app)[0], "Remove from Queue", "it is next already");
        app.back();

        choose(&mut app, 3, "Play Next");
        let mut wanted = songs.clone();
        wanted.swap(2, 3);
        assert_eq!(
            (queued(&app), playing_order(&app)),
            (wanted.clone(), wanted)
        );
        assert_eq!(app.player_state().up_next, 1);
        // One from before the song that is on.
        choose(&mut app, 0, "Play Next");
        assert_eq!(queued(&app)[..3], [songs[1], songs[0], songs[3]]);
        assert_eq!(app.player_state().queue_index, 0);
        choose(&mut app, 2, "Remove from Queue");
        assert_eq!(queued(&app)[..2], [songs[1], songs[3]]);
        assert_eq!(app.player_state().track, Some(songs[1]));
        assert!(app.message().is_none(), "it can be seen");
        assert_eq!(app.queue_version(), turns, "the same list still");

        // The queue moved on while the page was open: it is the song that
        // was asked about, wherever it is, that goes.
        app.hold(2);
        app.handle(Command::NextMode);
        app.activate(row_titled(&app, "Remove from Queue"));
        assert!(!queued(&app).contains(&songs[3]));
        assert!(!playing_order(&app).contains(&songs[3]));
    }

    #[test]
    fn a_song_is_carried_to_another_place_in_the_queue() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        assert!(!app.take_row(0), "an album is not moved about");
        app.activate(1);
        app.open_queue();
        assert!(!app.take_row(songs.len()));

        // The rows make way under the finger; the player hears of it after.
        assert!(app.take_row(0));
        assert!(app.carry_to(1));
        assert!(!app.carry_to(1), "it is there already");
        assert!(app.carry_to(2));
        assert_eq!(app.carried(), Some(2));
        let mut wanted = songs.clone();
        wanted[..3].rotate_left(1);
        assert_eq!(playing_order(&app), wanted);
        assert_eq!(list(&app).focus, 0, "still on the song that is on");
        assert_eq!(queued(&app), songs);
        assert_eq!(app.let_row_go(true), Effect::Changed);
        assert_eq!(
            (queued(&app), playing_order(&app)),
            (wanted.clone(), wanted)
        );
        let state = app.player_state();
        assert_eq!((state.track, state.queue_index), (Some(songs[1]), 0));
        assert_eq!(app.let_row_go(true), Effect::None);

        // Not kept, it goes back. Past the end is the end.
        let before = playing_order(&app);
        app.take_row(1);
        app.carry_to(99);
        assert_eq!(playing_order(&app).last(), Some(&before[1]));
        app.let_row_go(false);
        assert_eq!(
            (playing_order(&app), queued(&app)),
            (before.clone(), before)
        );

        // Mixed under the finger, there is nothing to carry any more.
        app.take_row(1);
        app.carry_to(2);
        app.handle(Command::NextMode);
        assert_eq!(app.carried(), None);
        assert_eq!(playing_order(&app), queued(&app));
        assert!(!app.take_row(0), "the song that is on stays where it is");

        // Shuffled, only the order changes: the album is behind it still.
        app.take_row(1);
        app.carry_to(3);
        app.let_row_go(true);
        assert_eq!(playing_order(&app), queued(&app));
        app.handle(Command::NextMode);
        let mut album = songs.clone();
        album[..3].rotate_left(1);
        assert_eq!(queued(&app), album);
    }

    #[test]
    fn a_song_is_carried_into_up_next_and_out_of_it() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        app.activate(1);
        app.open_queue();
        app.take_sideways(3, true);
        // s0, [s1], Up Next, s3, Next from, s2, ...
        let carry = |app: &mut App, from: usize, to: usize| {
            assert!(app.take_row(from) && app.carry_to(to));
            app.let_row_go(true);
            (queued(app)[..4].to_vec(), app.player_state().up_next)
        };
        let s = |at: [usize; 4]| at.map(|n| songs[n]).to_vec();
        assert!(!app.take_row(2) && !app.take_row(4), "names stay");
        assert_eq!(carry(&mut app, 5, 4), (s([0, 1, 3, 2]), 2), "its end");
        assert_eq!(carry(&mut app, 4, 3), (s([0, 1, 2, 3]), 2));
        assert_eq!(carry(&mut app, 0, 3), (s([1, 2, 0, 3]), 3));
        assert_eq!(carry(&mut app, 2, 5), (s([1, 0, 3, 2]), 2), "out of it");
        // Over the name, it is at the head all the same.
        assert_eq!(carry(&mut app, 3, 1), (s([1, 3, 0, 2]), 2));
        assert_eq!(app.player_state().track, Some(songs[1]));
        // Before the song that is on: heard already.
        assert_eq!(carry(&mut app, 2, 0), (s([3, 1, 0, 2]), 1));
    }

    #[test]
    fn a_hidden_song_put_into_the_queue_plays() {
        let mut app = app();
        let songs = open_album(&mut app, 4);
        choose(&mut app, 2, "Hide This Song");
        app.activate(0);
        app.back();
        assert!(!queued(&app).contains(&songs[2]));
        choose(&mut app, 2, "Play Next");
        app.handle(Command::NextTrack);
        assert_eq!(app.player_state().track, Some(songs[2]), "it was chosen");
        // Until the listener says no to it once more.
        choose(&mut app, 2, "Show This Song");
        choose(&mut app, 2, "Hide This Song");
        assert_eq!(app.player_state().track, Some(songs[1]));
    }

    #[test]
    fn a_song_put_into_a_mix_is_not_of_the_mix() {
        let mut app = app();
        app.activate(0);
        let mix = playing_order(&app);
        app.activate(0);
        app.back();
        app.back();
        app.activate(row_titled(&app, "Songs"));
        let other = playing_order(&app)
            .iter()
            .position(|t| !mix.contains(t))
            .unwrap();
        choose(&mut app, other, "Play Next");
        app.open_now_playing();
        app.open_queue();
        app.hold(2);
        assert!(!titles(&app).contains(&"Not for This Mix".to_string()));
        app.back();
        app.hold(4);
        assert!(titles(&app).contains(&"Not for This Mix".to_string()));
    }

    /// Opens the timer from Settings and chooses.
    fn sleep(app: &mut App, row: usize) {
        app.open_live(Live::SleepTimer);
        app.activate(row + 1);
        app.back();
    }

    #[test]
    fn the_music_fades_and_pauses_when_the_time_is_over() {
        let mut app = app().with_sleep_timer();
        let songs: Vec<_> = (1..=40).map(|song| (song, 180_000)).collect();
        app.player.play_queue(songs, 0, PlayedFrom::Library);
        assert_eq!(app.sleep_says(), "Off");
        sleep(&mut app, 2);
        assert_eq!(app.sleep_says(), "10 min");
        for _ in 0..61 {
            app.tick(1_000);
        }
        assert_eq!(app.sleep_says(), "9 min");
        // It goes on through a pause.
        app.handle(Command::PlayPause);
        app.tick(60_000);
        app.handle(Command::PlayPause);
        assert_eq!(app.sleep_says(), "8 min");
        for _ in 0..478 {
            app.tick(1_000);
        }
        assert_eq!(app.sleep_says(), "1 min");
        assert!(app.player_state().playing);
        app.tick(1_100);
        assert_eq!(app.sleeps_after(), SleepAfter::Never);
        assert!(!app.player_state().playing);
        // It was for once.
        app.handle(Command::PlayPause);
        for _ in 0..700 {
            app.tick(1_000);
        }
        assert!(app.player_state().playing);
    }

    #[test]
    fn a_fade_can_be_taken_back_and_a_pause_ends_it() {
        let mut app = app().with_sleep_timer();
        app.player
            .play_queue(vec![(1, 9_000_000)], 0, PlayedFrom::Library);
        let nearly = |app: &mut App| {
            sleep(app, 2);
            for _ in 0..585 {
                app.tick(1_000);
            }
            assert!(app.sleep.unwrap().fades);
        };
        nearly(&mut app);
        // Ten minutes more.
        sleep(&mut app, 2);
        app.tick(60_000);
        assert!(app.player_state().playing);
        assert_eq!(app.sleep_says(), "9 min");
        nearly(&mut app);
        sleep(&mut app, 0);
        app.tick(60_000);
        assert!(app.player_state().playing);
        nearly(&mut app);
        app.handle(Command::PlayPause);
        app.tick(100);
        assert_eq!(app.sleeps_after(), SleepAfter::Never);
        // Paused when its time comes, there is nothing to stop.
        app.handle(Command::PlayPause);
        sleep(&mut app, 2);
        app.handle(Command::PlayPause);
        app.tick(600_000);
        assert_eq!(app.sleeps_after(), SleepAfter::Never);
    }

    #[test]
    fn it_stops_at_the_end_of_the_song_that_is_on() {
        let mut app = app().with_sleep_timer();
        app.open_live(Live::SleepTimer);
        let song = |app: &App| app.page().list().unwrap().rows[2].clone();
        assert_eq!(song(&app).tone, Tone::Muted, "there is none");
        app.back();
        let songs = vec![(1, 100_000), (2, 100_000), (3, 100_000)];
        app.player.play_queue(songs, 0, PlayedFrom::Library);
        sleep(&mut app, 1);
        assert_eq!(app.sleep_says(), "End of Song");
        // Another song is on by then: the end of that one.
        app.handle(Command::NextTrack);
        app.tick(99_000);
        assert_eq!(app.sleeps_after(), SleepAfter::Song);
        app.tick(2_000);
        let state = app.player_state();
        assert_eq!((state.track, state.playing), (Some(3), false));
        assert_eq!(state.position_ms, 0);
        assert_eq!(app.sleeps_after(), SleepAfter::Never);

        // A time instead of the song's end, and not both.
        app.handle(Command::PlayPause);
        sleep(&mut app, 1);
        sleep(&mut app, 4);
        assert!(!app.player_state().stops_after_song);
        // Forgotten during a night's pause.
        sleep(&mut app, 1);
        app.handle(Command::PlayPause);
        app.tick(REST_S * 1000);
        app.tick(1_000);
        assert_eq!(app.sleeps_after(), SleepAfter::Never);
    }

    /// Has every setting there is. `other`: each is another than at first.
    fn with_all(other: bool, kept: &std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>) -> App {
        struct Plug;
        impl Charger for Plug {
            fn allow(&mut self, _: bool) {}
        }
        fn note<T: 'static>(
            kept: &std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
            what: &'static str,
        ) -> Box<dyn Fn(T)> {
            let kept = kept.clone();
            Box::new(move |_| kept.borrow_mut().push(what))
        }
        let mut presets = Equalizer::default();
        presets.add("Mine");
        presets.choose(if other { Some(1) } else { None });
        let equalized = kept.clone();
        let (limit, crossed) = if other { (60, 6) } else { (100, 0) };
        let mut app = app()
            .with_clock(Box::new(crate::FakeClock::new(1_800_000_420, 0)))
            .with_volume_limit(limit, note(kept, "limit"))
            .with_start_volume(other.then_some(20), note(kept, "start"))
            .with_balance(
                if other {
                    Balance::new(-4)
                } else {
                    Balance::default()
                },
                note(kept, "balance"),
            )
            .with_mono(other, note(kept, "mono"))
            .with_crossfade(crossed, note(kept, "crossfade"))
            .with_next_album(other, note(kept, "next album"))
            .with_nos(other, note(kept, "nos"))
            .with_equalizer(
                presets,
                Box::new(move |_| equalized.borrow_mut().push("equalizer")),
            )
            .with_screen_off_after(
                if other { None } else { Some(DARK_S) },
                note(kept, "screen off"),
            )
            .with_song_staying(other, note(kept, "song stays"))
            .with_battery_percentage(!other, note(kept, "percent"))
            .with_power_off_after(
                if other { None } else { Some(REST_S) },
                note(kept, "power off"),
            )
            .with_sleep_timer()
            .with_reset();
        let (last, twelve) = if other {
            (1, Hours::Twelve)
        } else {
            (0, Hours::TwentyFour)
        };
        let how_new = Adventurousness::ALL;
        let how_new = how_new
            .into_iter()
            .find(|h| (*h != Default::default()) == other);
        let filter = DacFilter::ALL
            .into_iter()
            .find(|f| (*f != Default::default()) == other);
        let size = TextSize::ALL
            .into_iter()
            .find(|t| (*t != Default::default()) == other);
        let accent = Accent::ALL
            .into_iter()
            .find(|a| (*a != Default::default()) == other);
        app = app
            .with_adventurousness(how_new.unwrap(), note(kept, "how new"))
            .with_dac_filter(filter.unwrap(), note(kept, "filter"))
            .with_text_size(size.unwrap(), note(kept, "text size"))
            .with_accent(accent.unwrap(), note(kept, "accent"))
            .with_hours(twelve, note(kept, "hours"))
            .with_dark_buttons(DarkButtons::ALL[last], note(kept, "buttons"))
            .with_double_press(DoublePress::ALL[last], note(kept, "double press"))
            .with_charge_limit(
                ChargeLimit::ALL[last],
                Habit::default(),
                Box::new(Plug),
                note(kept, "charge limit"),
            );
        if other {
            app.sleep_after(SleepAfter::Minutes(30));
        }
        app
    }

    #[test]
    fn a_reset_puts_every_setting_back_and_keeps_that() {
        let kept = std::rc::Rc::default();
        let (first, mut app) = (with_all(false, &kept), with_all(true, &kept));
        // All the pages that say what was chosen.
        let pages = [
            Live::Settings,
            Live::Sound,
            Live::Display,
            Live::Clock,
            Live::Adventurousness,
            Live::Filter,
            Live::DarkButtons,
            Live::Equalizer,
        ];
        let say = |app: &App| pages.clone().map(|page| app.live_page(page).rows);
        for (page, (a, b)) in pages.iter().zip(say(&first).iter().zip(&say(&app))) {
            assert_ne!(a, b, "{page:?} says that something is another");
        }

        app.open_live(Live::Settings);
        app.open_live(Live::Reset);
        // Nothing yet, and nothing by Cancel.
        assert_eq!(app.activate(1), Effect::Popped);
        assert!(kept.borrow().is_empty());
        app.open_live(Live::Reset);
        assert_eq!(app.activate(0), Effect::Popped);
        assert_eq!(app.page().list().unwrap().title, "Settings");
        for (a, b) in say(&first).iter().zip(&say(&app)) {
            assert_eq!(a, b);
        }
        assert_eq!(app.message().unwrap().title, "Settings Reset");
        app.message_shown();
        assert_eq!(app.open_message(), Effect::None, "there is nowhere to go");
        // One's own preset is still there.
        assert!(app.equalizer().unwrap().names().any(|name| name == "Mine"));
        let mut told = kept.borrow().clone();
        told.sort_unstable();
        assert_eq!(
            told,
            [
                "accent",
                "balance",
                "buttons",
                "charge limit",
                "crossfade",
                "double press",
                "equalizer",
                "filter",
                "hours",
                "how new",
                "limit",
                "mono",
                "next album",
                "nos",
                "percent",
                "power off",
                "screen off",
                "song stays",
                "start",
                "text size",
            ],
            "each is kept, once"
        );

        // Again there is nothing to change.
        kept.borrow_mut().clear();
        app.open_live(Live::Reset);
        app.activate(0);
        assert!(kept.borrow().is_empty());
    }
}
