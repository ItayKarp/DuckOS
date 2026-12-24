//! The DACOS interface: Slint screens rendered in software to a 240×320
//! RGB565 buffer, exactly as the player's panel will show them.
//!
//! [`Ui`] owns the view model ([`dacos_ui_model::App`]), the Slint component
//! and the frame buffers. A host (the simulator now, the framebuffer driver
//! on the device later) feeds it buttons, touches and elapsed time, and shows
//! [`Ui::frame`] whenever [`Ui::advance`] says it changed.
//!
//! There is no dependency on a windowing system here and time only moves when
//! the host says so, which is what makes golden-image tests exact.
//!
//! One `Ui` per process: Slint's platform can be installed once.

mod art;
pub mod boot;
mod code;
mod compositor;

mod fit;
mod gesture;
mod glass;
mod keyboard;
mod pull;
mod seek;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dacos_ui_model::bluetooth::Power;
use dacos_ui_model::catalog::{AlbumId, Tint, TrackId};
use dacos_ui_model::covers::{Covers, Sides};
use dacos_ui_model::equalizer::MOST;
use dacos_ui_model::{
    Accent, App, Balance, Button, Code, Command, Curve, Effect, Key, Layer, ListPage, Mark, Page,
    PlayMode, Press, Sideways, Switch, TextSize, Tone, Wanted, input,
};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{Color, ComponentHandle, Image, LogicalPosition, Model, ModelRc, PhysicalSize};
use slint::{Rgba8Pixel, SharedPixelBuffer, VecModel};

pub use boot::Boot;
pub use compositor::{
    cover, dissolve, ease_out_cubic, glass_panel, nudge, pan, pan_foot, sheet, slide, wake,
};

slint::include_modules!();

/// Panel width in pixels.
pub const WIDTH: usize = 240;
/// Panel height in pixels.
pub const HEIGHT: usize = 320;

/// Length of a push or pop transition.
pub const TRANSITION_MS: u64 = 320;

/// How long the song on a dark screen takes to give way to the screen it
/// covered, and the light to come up with it. Longer than a change of
/// screens: light that rises faster than this is seen as switched on.
pub const WAKE_MS: u64 = 450;

/// How long the volume bar stays after the last press of a volume key.
pub const VOLUME_BAR_MS: u64 = 1500;

/// How long after a swipe on Now Playing or the mini player a change of
/// track still counts as that swipe's, and slides in. The simulator's player
/// changes track at once; the real one is another thread, and says so a
/// little later. A swipe that changes nothing after all is forgotten after
/// this, so that the next track coming by itself does not slide.
pub const SKIP_SLIDE_WAIT_MS: u64 = 1000;

/// A downward swipe that begins this close to the top of the screen pulls
/// the panel down: the status bar and a little under it, 4 mm on the panel.
pub const PULL_BAND: f32 = 32.0;

/// What the chosen size of text changes, in pixels.
#[derive(Debug, Clone, Copy)]
struct Sizes {
    /// How high a list's rows are: with one line, with two, a line of a
    /// text, and a heading.
    row: f32,
    row_two_line: f32,
    row_text: f32,
    heading: f32,
    /// The title of a page over it, and the text in them.
    nav: f32,
    nav_w: f32,
    title: f32,
    small: f32,
    text: f32,
    /// Where a row's two lines begin, and how high they are.
    lines: [f32; 3],
    /// The title and the artist: on the mini player, and on Now Playing.
    mini: [f32; 2],
    now: [f32; 2],
}

impl Sizes {
    const NORMAL: Sizes = Sizes {
        row: 44.0,
        row_two_line: 54.0,
        row_text: 22.0,
        heading: 34.0,
        nav: 17.0,
        nav_w: 152.0,
        title: 17.0,
        small: 13.0,
        text: 15.0,
        lines: [8.0, 22.0, 16.0],
        mini: [15.0, 12.0],
        now: [18.0, 13.0],
    };

    /// Small makes room for more rows, which stay high enough for a finger.
    /// The player's own lines are as they were: nothing would be won there.
    const fn of(size: TextSize) -> Sizes {
        match size {
            TextSize::Small => Sizes {
                row: 40.0,
                row_two_line: 48.0,
                row_text: 20.0,
                heading: 32.0,
                title: 15.0,
                small: 12.0,
                text: 14.0,
                lines: [6.0, 20.0, 15.0],
                ..Sizes::NORMAL
            },
            TextSize::Normal => Sizes::NORMAL,
            TextSize::Large => Sizes {
                row: 50.0,
                row_two_line: 62.0,
                row_text: 24.0,
                heading: 38.0,
                nav: 19.0,
                nav_w: 166.0,
                title: 19.0,
                small: 15.0,
                text: 16.0,
                lines: [8.0, 25.0, 19.0],
                // Its title has no room to be larger.
                mini: [15.0, 13.0],
                now: [20.0, 14.0],
            },
        }
    }

    const fn row_title(&self) -> fit::Style {
        fit::Style::new(self.title, 400)
    }
}

/// How long a message stays, and how far up it is pushed to go sooner.
pub const BANNER_MS: u64 = 6_000;
const BANNER_PUSH: f32 = 8.0;
/// How far down the panel that explains a setting is pushed to go.
const ABOUT_PUSH: f32 = 24.0;

/// A finger that carries a song this close to an end of the list scrolls it,
/// by so many pixels a millisecond at the most.
const CARRY_EDGE: f32 = 36.0;
const CARRY_SPEED: f32 = 0.35;

/// A swipe to the right that begins this close to the left edge goes back,
/// whatever is under it; further in, one that begins on a song takes the
/// song. Of the owner's 180 swipes to the right in the logs up to
/// 2026-12-21, 86% began within it.
pub const BACK_EDGE: f32 = 36.0;
/// How far a finger takes a song sideways before letting go of it does
/// something: a good quarter of the screen. Sliding back calls it off.
pub const SWEEP_DISTANCE: f32 = 72.0;
/// No song is taken further than this.
const SWEEP_MOST: f32 = 120.0;
/// How long a song that was let go of takes to go back, to a third of the
/// way that is left.
const SWEEP_BACK_MS: f32 = 50.0;

/// How many rows of a list the renderer holds at a time. A list of any
/// length costs the same to draw; the window follows the scroll position.
///
/// Every row held costs time on every frame, on screen or not: the renderer
/// walks them all to find what changed. On the player 48 rows made a list
/// step 12.7 ms; 16 is what the screen shows (at most 9) plus a margin.
const WINDOW_ROWS: usize = 16;
/// Rows kept ready above the first one on screen.
const WINDOW_MARGIN: usize = 3;

/// The places a page made of rows can be shown: one of two list screens, or
/// the panel. A list screen keeps what it was last given, laid out, while
/// another is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    First,
    Second,
    /// Its rows are drawn as buttons, all of them in their places, so that of
    /// what is asked of rows here only the focus means something.
    Panel,
}

/// A song that a finger takes sideways, or that is on its way back.
#[derive(Debug, Clone, Copy)]
struct Swept {
    row: usize,
    track: Option<TrackId>,
    right: bool,
    /// Where the finger came down.
    from: f32,
    /// How far the row is from its place.
    shift: f32,
    /// Letting go of it now does something.
    armed: bool,
    held: bool,
}

/// Calls one of the list screens' getters or setters, by place, or does
/// what is said for the panel.
macro_rules! at {
    ($self:ident, $first:ident, $second:ident, $panel:expr $(, $value:expr)?) => {
        match $self.place {
            Place::First => $self.view.$first($($value)?),
            Place::Second => $self.view.$second($($value)?),
            Place::Panel => $panel,
        }
    };
}

/// The rows' side of the view at one place.
struct RowsView<'a> {
    view: &'a AppWindow,
    place: Place,
}

impl RowsView<'_> {
    fn viewport_y(&self) -> f32 {
        at!(self, get_list_a_viewport_y, get_list_b_viewport_y, 0.0)
    }
    fn set_viewport_y(&self, y: f32) {
        at!(self, set_list_a_viewport_y, set_list_b_viewport_y, (), y)
    }
    fn row_height(&self) -> f32 {
        at!(
            self,
            get_list_a_row_height,
            get_list_b_row_height,
            Sizes::NORMAL.row
        )
    }
    fn set_row_height(&self, height: f32) {
        at!(
            self,
            set_list_a_row_height,
            set_list_b_row_height,
            (),
            height
        )
    }
    /// How much less high the rows are together than so many rows.
    fn set_raised(&self, by: f32) {
        at!(self, set_list_a_raised, set_list_b_raised, (), by)
    }
    fn set_row_count(&self, count: i32) {
        at!(self, set_list_a_row_count, set_list_b_row_count, (), count)
    }
    fn set_focus(&self, row: i32) {
        at!(
            self,
            set_list_a_focus,
            set_list_b_focus,
            self.view.set_panel_focus(row),
            row
        )
    }
    fn set_rows(&self, rows: ModelRc<RowData>) {
        at!(self, set_list_a_rows, set_list_b_rows, (), rows)
    }
    /// A list screen's header; the panel has none.
    fn set_header(&self, title: slint::SharedString, rtl: bool, large: bool, back: bool) {
        match self.place {
            Place::First => {
                self.view.set_list_a_title(title);
                self.view.set_list_a_title_rtl(rtl);
                self.view.set_list_a_large_title(large);
                self.view.set_list_a_can_go_back(back);
            }
            Place::Second => {
                self.view.set_list_b_title(title);
                self.view.set_list_b_title_rtl(rtl);
                self.view.set_list_b_large_title(large);
                self.view.set_list_b_can_go_back(back);
            }
            Place::Panel => {}
        }
    }
}

/// A touch on the panel, in panel pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Touch {
    Down,
    Move,
    Up,
}

#[derive(Debug)]
pub enum Error {
    /// Slint's platform was already installed in this process.
    PlatformAlreadySet,
    Slint(slint::PlatformError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::PlatformAlreadySet => write!(f, "only one Ui can exist per process"),
            Error::Slint(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<slint::PlatformError> for Error {
    fn from(e: slint::PlatformError) -> Self {
        Error::Slint(e)
    }
}

/// Slint platform with one off-screen window and a clock the host drives.
struct Backend {
    window: Rc<MinimalSoftwareWindow>,
    clock_ms: Rc<Cell<u64>>,
}

impl Platform for Backend {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.clock_ms.get())
    }
}

/// The bars on the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bar {
    Brightness,
    Volume,
    /// Between left and right, on its page in Settings. Its level is how
    /// many steps it is from the left end.
    Balance,
    /// A band of the equaliser: the only ones that go up and down. Its level
    /// is how many steps it is from the bottom.
    Band(usize),
}

/// A finger that went down on one of the bars. Once the bar goes with it, it
/// is the bar's until it is lifted. Until then it can still turn out to be
/// pulling the panel up.
#[derive(Debug, Clone, Copy)]
struct Slide {
    bar: Bar,
    from: (f32, f32),
    /// The bar's level when it went down.
    level: u8,
    /// It has gone far enough, and the level goes with it. A finger that
    /// only rests on a bar changes nothing: a volume that jumps to where it
    /// was touched could be a loud surprise.
    sliding: bool,
}

/// A band's pitch, as short as it is written under its slider.
fn pitch(hz: u16) -> String {
    match hz {
        ..1_000 => hz.to_string(),
        _ if hz.is_multiple_of(1_000) => format!("{}k", hz / 1_000),
        _ => format!("{:.1}k", f32::from(hz) / 1_000.0),
    }
}

/// How far a finger goes on a bar before the bar goes with it.
const SLIDE_SLOP: f32 = 4.0;

/// A finger that went down on the edge of a screen with only the song on it.
/// Up and down there it takes the song's light along.
#[derive(Debug, Clone, Copy)]
struct SongSlide {
    from: (f32, f32),
    /// The light where the finger began to slide, once it has. One that only
    /// rests there, or goes across, as in a pocket, changes nothing.
    level: Option<u8>,
}

/// The edge that takes a finger, in from the right: as wide as a fingertip,
/// around the line that is drawn there.
const SONG_EDGE: f32 = 36.0;
/// How far a finger goes on it, and more up or down than across, before the
/// light goes with it. More than on a bar, since nobody may be looking.
const SONG_SLOP: f32 = 10.0;
/// From the least light to full.
const SONG_WAY: f32 = 200.0;

/// The volume bar shows what was asked for until the player has done it, or
/// for this long, so that it does not jump back under the finger.
const VOLUME_ASKED_MS: u64 = 500;

/// The end of the filled part of the progress bar follows a finger that
/// chooses a place, and goes to a place that was chosen, by about two thirds
/// of the way in this long: the panel tells of a finger less often than a
/// frame is drawn, and by whole pixels.
const SEEK_EASE_MS: f32 = 25.0;
/// How far a finger that came down near the bar goes sideways before it is
/// the bar's, well before it would be a swipe.
const SEEK_SLOP: f32 = 8.0;

/// A finger on the keyboard, and the key it is on now.
#[derive(Debug, Clone, Copy)]
struct Typing {
    key: usize,
    /// Where it is, from the top left of the keys.
    at: (f32, f32),
    /// When Delete, held, takes the next character.
    again_ms: u64,
    /// It has taken some already, and lifting the finger takes no more.
    repeated: bool,
}

/// How long a finger is held on one of the panel's switches, a song or the
/// heart before what is behind it opens, and how far it may stray.
const PRESS_MS: u64 = 450;
/// The power menu among the view's screens.
const POWER_SCREEN: i32 = 4;
const CODE_SCREEN: i32 = 5;
/// And the equaliser's sliders.
const BANDS_SCREEN: i32 = 6;
const PRESS_SLOP: f32 = gesture::TAP_SLOP;

/// How long Delete is held before it goes on by itself, and how fast then.
const DELETE_AFTER_MS: u64 = 450;
const DELETE_EVERY_MS: u64 = 90;

/// Things the Slint side asks for (taps on rows and controls).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    Row(usize),
    /// One of the best of a search, over the keys.
    Found(usize),
    /// The glass beside Home's title.
    Search,
    Back,
    OpenNowPlaying,
    /// The mark of an ad in the status bar.
    OpenAd,
    Toggle,
    Next,
    Previous,
    /// The same two, asked for by a swipe on Now Playing or on the mini
    /// player: what it was on slides
    /// the way the finger went.
    SwipeNext,
    SwipePrevious,
    NextMode,
    /// The heart on Now Playing.
    Like,
    /// The list at the top of Now Playing.
    OpenQueue,
}

/// What a finger is resting on that does something of its own when held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// One of the panel's buttons.
    Button(usize),
    /// A row of a list.
    Row(usize),
    /// The heart on Now Playing.
    Heart,
}

/// How one screen gives way to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    /// The new screen slides in from the right.
    Push,
    /// The old screen slides out to the right.
    Pop,
    /// Now Playing comes up from the bottom, over the list.
    Rise,
    /// Now Playing drops away to the bottom, uncovering the list.
    Fall,
    /// The screen shows through whatever the panel held before the
    /// interface: the end of the start-up film.
    Appear,
    /// Now Playing goes off to the left and the next track's follows it in
    /// from the right.
    NextTrack,
    /// Now Playing goes off to the right and the previous track's follows
    /// it in from the left.
    PreviousTrack,
    /// The same two on a list, where only the mini player goes.
    NextOnBar,
    PreviousOnBar,
    /// A swipe to where there is no track: what it was on gives a little and
    /// comes back.
    Nudge {
        left: bool,
        on_bar: bool,
    },
    /// The song on a dark screen gives way to the screen it covered, both
    /// going up by this many rows: the cover's way to its place there.
    Wake(usize),
    /// The panel that explains a setting comes up over the lower part of the
    /// page, from this row of the screen down, or goes away again.
    Cover {
        top: usize,
        up: bool,
    },
}

impl Motion {
    fn lasts_ms(self) -> u64 {
        match self {
            Motion::Wake(_) => WAKE_MS,
            _ => TRANSITION_MS,
        }
    }

    /// Only the mini player moves; the list over it is as it is.
    fn is_on_bar(self) -> bool {
        matches!(
            self,
            Motion::NextOnBar | Motion::PreviousOnBar | Motion::Nudge { on_bar: true, .. }
        )
    }
}

/// A swipe has asked for another track, and Now Playing, or the mini player
/// if that is where it was, is to slide when the player says it has changed.
#[derive(Debug, Clone, Copy)]
struct SkipSlide {
    /// To the next track, not to the one before.
    next: bool,
    /// On the interface's clock; see [`SKIP_SLIDE_WAIT_MS`].
    until_ms: u64,
}

/// Nothing is drawn until what Now Playing is to show is ready.
#[derive(Debug, Clone, Copy)]
struct Hold {
    since_ms: u64,
    until_ms: u64,
}

/// How long a song that was chosen, or skipped to, waits for its cover before
/// Now Playing is shown without it. A cover kept on the card is there, and
/// the screen made from it, in about half of this on the player.
const HOLD_MS: u64 = 120;

/// How long the play mode's name stands in the second line once the button
/// has changed it.
pub const MODE_NAME_MS: u64 = 1_500;

/// A name too long for its place rests this long at its beginning, and then
/// takes this long over each pixel until it has come round.
pub const SCROLL_REST_MS: u64 = 2_500;
pub const SCROLL_PIXEL_MS: u64 = 50;

/// What a screen that is off has on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dark {
    Black,
    /// The song that plays, left there when the screen went off.
    Song {
        track: TrackId,
        /// Its cover is still to come, and is worth drawing it again for.
        bare: bool,
    },
}

/// The song on a dark screen is best drawn once, so its cover is waited for,
/// but no longer than this: a skip is to be seen to do something.
const SONG_COVER_WAIT_MS: u64 = 400;

struct Transition {
    motion: Motion,
    /// The frame that was on screen when the transition began.
    from: Vec<u16>,
    start_ms: u64,
}

/// What the panel lies on, kept while it is down.
struct Backdrop {
    /// The screen it was pulled down over, as it was then.
    under: Vec<u16>,
    /// That screen through frosted glass.
    frost: glass::Frost,
    /// The cards the picture on the panel was last painted with.
    cards: Vec<glass::Card>,
}

pub struct Ui {
    app: App,
    view: AppWindow,
    window: Rc<MinimalSoftwareWindow>,
    clock_ms: Rc<Cell<u64>>,
    requests: Rc<RefCell<Vec<Request>>>,
    /// Where the page on screen is shown, or the last one made of rows.
    place: Place,
    /// The rows given to the renderer at each place, and the first of them.
    windows: [RowWindow; 2],
    /// How many row entries have been written to the renderer so far.
    window_writes: u64,
    /// Where each list below the top of the stack was scrolled to when it was
    /// left, so going back shows it as it was.
    scroll_stack: Vec<(f32, Place)>,
    /// What Slint drew last: the current screen, at rest.
    scene: Vec<Rgb565Pixel>,
    /// A transition frame, while one is running. At rest the panel shows the
    /// scene itself and this is not touched: copying 76,800 pixels on every
    /// frame cost about a millisecond on the player.
    out: Vec<u16>,
    transition: Option<Transition>,
    /// The panel is on its way down or up, or held by a finger.
    pull: Option<pull::Pull>,
    backdrop: Option<Backdrop>,
    /// The glass made when a finger came down at the top edge, in case it
    /// goes on to pull the panel.
    frosted: Option<glass::Frost>,
    /// It is to be made from the next frame.
    frost_wanted: bool,
    /// The panel has just been taken hold of and not been drawn yet.
    panel_undrawn: bool,
    /// The album Now Playing last had its cover and its ground set for, and
    /// whether they are the ones made from its cover (if not, they stand in).
    shown_setting: Option<(AlbumId, bool)>,
    hold: Option<Hold>,
    /// A motion has been asked for and its first frame not been made yet.
    begins: bool,
    /// The last frame was a motion's first.
    began: bool,
    /// The album covers at hand. Lists ask for more while they are read.
    shelf: RefCell<art::Shelf>,
    /// The bar on the focused row is visible: only while something goes
    /// through a list without a finger ([`Ui::walk`]).
    show_focus: bool,
    /// Sizes read once from the Slint theme, so they are defined in one place.
    metrics: Metrics,
    /// Cuts right-to-left text to fit its box; see `fit.rs`.
    fitter: fit::Fitter,
    /// The track whose texts the player's two screens were last given.
    shown_track: Option<[String; 5]>,
    /// The track the player was last seen on, and its place in the queue.
    shown_at: Option<(TrackId, usize)>,
    /// How far the titles on the mini player and on Now Playing go to come
    /// round, in pixels; 0 for one that fits.
    title_runs: [f32; 2],
    /// Since when the one on screen rests at its beginning, or has gone on
    /// from there.
    scroll_from: u64,
    /// The second line gives the play mode's name until then.
    mode_until: Option<u64>,
    /// The finger on one of the panel's bars.
    slide: Option<Slide>,
    song_slide: Option<SongSlide>,
    /// The finger on the progress bar.
    grip: Option<seek::Grip>,
    /// Where the filled part of the progress bar ends, 0.0 to 1.0, and in
    /// which song, while it is on its way or a place is being chosen.
    bar_end: Option<(f32, TrackId)>,
    /// The large times over the bar, a letter each.
    seek_glyphs: Rc<VecModel<Glyph>>,
    /// The two of them as they were last given, in seconds.
    seek_times: Option<(u32, u32)>,
    /// The size of text and the accent colour the screens are drawn with.
    look: (TextSize, Accent),
    /// The finger on the keyboard.
    typing: Option<Typing>,
    /// How high the finger is that moves a song of the queue.
    carry: Option<f32>,
    /// The song that a finger takes sideways.
    swept: Option<Swept>,
    /// What a finger is resting on, and when that counts as holding it.
    pressing: Option<(Held, u64)>,
    /// What the keys on screen were made from: the layer, and whether Join
    /// can be used.
    shown_keys: Option<(Wanted, Layer, bool)>,
    /// The best of a search, as they are shown.
    shown_matches: Vec<(String, String)>,
    /// The code on the screen for it.
    shown_code: Option<Code>,
    /// The small pictures of songs that are not on the card.
    pictures: RefCell<art::Pictures>,
    /// The volume a finger asked for, and until when that is shown if the
    /// player does not get there.
    volume_asked: Option<(u8, u64)>,
    /// A swipe is waiting for the track to change.
    skip_slide: Option<SkipSlide>,
    /// When the volume bar goes away again, on the interface's clock, while
    /// it is showing.
    volume_until: Option<u64>,
    /// The volume the bar was last given, 0 to 100.
    shown_volume: Option<u8>,
    /// Which change of the Bluetooth state the status bar and the page on
    /// screen were last made from ([`App::live_version`]).
    shown_bluetooth: Option<u32>,
    /// Which order of the queue its page was last scrolled for
    /// ([`App::queue_version`]).
    shown_queue: u64,
    /// Watches the finger for swipes.
    gesture: gesture::Recognizer,
    /// The touch in progress became a swipe that DACOS acted on, so the rest
    /// of it is kept from the toolkit.
    swallow_touch: bool,
    /// The first-time set-up was on screen at the last change of screens.
    setting_up: bool,
    /// Until when a message is showing.
    banner_until: Option<u64>,
    /// Where on it a finger went down.
    on_banner: Option<f32>,
    /// Where a finger went down while a setting was explained. It is that
    /// panel's until it lifts.
    on_about: Option<f32>,
    /// What was drawn for a screen that is off; nothing while it is on.
    dark: Option<Dark>,
    /// Whether the battery of the song there was drawn with the cable in.
    dark_plugged: bool,
    /// The song to be drawn next there, and until when its cover may come.
    song_wait: Option<(TrackId, u64)>,
    /// When the screen came on from showing the song, while the light is
    /// still on its way up.
    woke_at: Option<u64>,
    /// The song's screen without the song, until that has given way.
    song_ground: Option<Vec<u16>>,
}

#[derive(Default)]
struct RowWindow {
    rows: Rc<VecModel<RowData>>,
    first: usize,
}

struct Metrics {
    status_h: f32,
    nav_h: f32,
    large_title_h: f32,
    mini_h: f32,
    /// The width of a list row's text, by [has art][has chevron].
    row_text_w: [[f32; 2]; 2],
    mini_text_w: f32,
    now_text_w: f32,
    scroll_gap: f32,
    page_text_w: f32,
    /// How much higher the cover is on Now Playing than on the song's screen.
    song_rise: usize,
    /// Where that screen's texts begin: under its cover.
    song_texts: usize,
    nav_text_w: f32,
    /// The width of a switch in a list row.
    switch_w: f32,
    badge_w: f32,
    mark_w: f32,
    handle_w: f32,
    sizes: Sizes,
    /// A code's card.
    code: usize,
    code_small: usize,
    /// Between a row's title and the value or switch at its right end.
    trail_gap: f32,
    /// The width of Now Playing's progress bar.
    now_bar_w: f32,
    /// Where it is there, how wide it is under a finger, where the line
    /// over it begins and where the blocks under it do.
    now_bar_x: f32,
    now_seek_w: f32,
    now_byline_y: f32,
    now_texts_end: f32,
    now_blocks_y: f32,
    /// The widths of a figure, a colon and a minus of the large times.
    glyphs: [f32; 3],
    /// Where Now Playing's heart is: beside the play mode's block, which is
    /// as wide as a skip block.
    margin: f32,
    now_block: f32,
    now_heart_w: f32,
    now_mode_y: f32,
    now_mode_h: f32,
    /// The panel's cards: how far from the sides, how round, how far in the
    /// rows on them are; and where the buttons and the bars are.
    card_x: f32,
    keys_y: f32,
    key_step: f32,
    card_radius: f32,
    quick_y: f32,
    quick_h: f32,
    quick_w: f32,
    bar_x: f32,
    /// The way of the balance's slider from end to end.
    slider_w: f32,
    /// The equaliser's sliders: where they begin, from the top and from the
    /// side, and the way of a thumb.
    band_y: f32,
    band_x: f32,
    band_h: f32,
    bar_w: f32,
    bar_h: f32,
    bar_min: f32,
    bar_radius: f32,
    bubble: f32,
    bubble_radius: f32,
    bubble_in: f32,
    bubble_step: f32,
    bright_y: f32,
    volume_y: f32,
    /// The power menu: a button's side, and Cancel's width and height; where
    /// the two buttons begin and how far down, and where Cancel is.
    power_sizes: [f32; 3],
    power_places: [f32; 5],
    /// The button for the other system, where there is one, and where Cancel
    /// is then: x, y, width, height, and Cancel's y.
    power_stock: [f32; 5],
    power_radius: f32,
}

// How each piece of text from tags is drawn. These repeat what `app.slint`
// says for the element, and must: a text is measured as it will be drawn.
/// The best of a search, over the keys.
const MATCH_TITLE: fit::Style = fit::Style::new(15.0, 400);
const MATCH_SUBTITLE: fit::Style = fit::Style::new(12.0, 400);
const LARGE_TITLE: fit::Style = fit::Style {
    size: 28.0,
    weight: 700,
    spacing: -0.4,
};
const NAV_TITLE: fit::Style = fit::Style::new(17.0, 600);
const SEEK_TIME: fit::Style = fit::Style::new(22.0, 600);
const NOW_HEADER: fit::Style = fit::Style::new(12.0, 600);

/// The width `text` takes when drawn in `style`, from the toolkit's own text
/// engine, by way of a hidden text element in the window.
fn measure(view: &AppWindow, text: &str, style: fit::Style) -> f32 {
    view.set_measure_size(style.size);
    view.set_measure_weight(style.weight);
    view.set_measure_spacing(style.spacing);
    view.set_measure_text(text.into());
    view.get_measure_width()
}

/// Hebrew letters, which the interface's own font (Inter) does not have.
/// Noto Sans Hebrew, under the SIL Open Font License; see `ui/fonts`.
static NOTO_SANS_HEBREW: &[u8] = include_bytes!("../ui/fonts/NotoSansHebrew.ttf");

/// Gives the toolkit the fonts DACOS carries for scripts its main font lacks.
///
/// On a computer a missing letter is found in some system font. The player
/// has no system fonts, so a third of the owner's library (Hebrew titles)
/// came out blank there. The toolkit takes extra fonts from files named in
/// the `SLINT_FONT_PATH` environment variable, read when the first window
/// is made, and tries them when the main font has no glyph. So the font is
/// written to a file in the temporary folder and the variable is pointed at
/// it. A value already set by the user is left alone.
///
/// [`Ui::new`] calls this. A program that starts threads before it makes
/// the interface should call it first itself, while it is still the only
/// thread: it changes the environment.
pub fn install_fonts() -> Result<(), String> {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    DONE.get_or_init(|| {
        if std::env::var_os("SLINT_FONT_PATH").is_some() {
            return Ok(());
        }
        let dir = std::env::temp_dir().join("dacos-fonts");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = dir.join("NotoSansHebrew.ttf");
        let there =
            std::fs::metadata(&file).is_ok_and(|m| m.len() == NOTO_SANS_HEBREW.len() as u64);
        if !there {
            std::fs::write(&file, NOTO_SANS_HEBREW)
                .map_err(|e| format!("{}: {e}", file.display()))?;
        }
        // SAFETY: changing the environment is only unsound if another thread
        // reads or writes it at the same moment. This runs once, at start-up,
        // and callers that have other threads are told to call it before
        // starting them.
        unsafe { std::env::set_var("SLINT_FONT_PATH", &dir) };
        Ok(())
    })
    .clone()
}

impl Ui {
    /// Creates the interface. Fails if one already exists in this process.
    pub fn new(app: App) -> Result<Ui, Error> {
        // Without them the interface still works; only some scripts are blank.
        let _ = install_fonts();
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        window.set_size(PhysicalSize::new(WIDTH as u32, HEIGHT as u32));
        let clock_ms = Rc::new(Cell::new(0u64));
        slint::platform::set_platform(Box::new(Backend {
            window: window.clone(),
            clock_ms: clock_ms.clone(),
        }))
        .map_err(|_| Error::PlatformAlreadySet)?;

        let view = AppWindow::new()?;
        view.show()?;

        let requests = Rc::new(RefCell::new(Vec::new()));
        let push = |requests: &Rc<RefCell<Vec<Request>>>, request: Request| {
            let requests = requests.clone();
            move || requests.borrow_mut().push(request)
        };
        view.on_back(push(&requests, Request::Back));
        view.on_open_now_playing(push(&requests, Request::OpenNowPlaying));
        view.on_open_ad(push(&requests, Request::OpenAd));
        view.on_toggle(push(&requests, Request::Toggle));
        view.on_next(push(&requests, Request::Next));
        view.on_previous(push(&requests, Request::Previous));
        view.on_next_mode(push(&requests, Request::NextMode));
        view.on_like(push(&requests, Request::Like));
        view.on_search(push(&requests, Request::Search));
        view.set_search_glass(search_glass(Accent::default()));
        view.on_open_queue(push(&requests, Request::OpenQueue));
        {
            let requests = requests.clone();
            view.on_row_tapped(move |row| {
                if let Ok(row) = usize::try_from(row) {
                    requests.borrow_mut().push(Request::Row(row));
                }
            });
        }
        {
            let requests = requests.clone();
            view.on_match_tapped(move |at| {
                if let Ok(at) = usize::try_from(at) {
                    requests.borrow_mut().push(Request::Found(at));
                }
            });
        }

        let windows: [RowWindow; 2] = Default::default();
        for place in [Place::First, Place::Second] {
            let rows = ModelRc::from(windows[place as usize].rows.clone());
            RowsView { view: &view, place }.set_rows(rows);
        }

        let theme = view.global::<Theme>();
        let radius = theme.get_thumb_radius();
        let metrics = Metrics {
            status_h: theme.get_status_h(),
            nav_h: theme.get_nav_h(),
            large_title_h: theme.get_large_title_h(),
            mini_h: theme.get_mini_h(),
            row_text_w: [false, true]
                .map(|art| [false, true].map(|chevron| theme.invoke_row_text_w(art, chevron))),
            mini_text_w: theme.get_mini_text_w(),
            now_text_w: theme.get_now_text_w(),
            scroll_gap: theme.get_scroll_gap(),
            page_text_w: theme.get_page_text_w(),
            song_rise: (theme.get_song_art_y() - theme.get_status_h() - theme.get_now_art_y())
                .max(0.0) as usize,
            song_texts: (theme.get_song_art_y() + theme.get_now_art()) as usize,
            nav_text_w: theme.get_nav_text_w(),
            switch_w: theme.get_switch_w(),
            badge_w: theme.get_badge_w(),
            mark_w: theme.get_mark_w(),
            handle_w: theme.get_handle_w(),
            sizes: Sizes::NORMAL,
            code: theme.get_code() as usize,
            code_small: theme.get_code_small() as usize,
            trail_gap: theme.get_trail_gap(),
            now_bar_w: theme.get_now_bar_w(),
            now_bar_x: theme.get_margin() + theme.get_now_time_w(),
            now_seek_w: theme.get_page_text_w(),
            now_byline_y: theme.get_now_byline_y(),
            now_texts_end: theme.get_now_byline_y() + theme.get_now_byline_h(),
            now_blocks_y: theme.get_now_blocks_y(),
            glyphs: {
                let width = |text: &str| measure(&view, text, SEEK_TIME);
                let figures = ('0'..='9').map(|figure| width(&figure.to_string()));
                [
                    figures.fold(0.0, f32::max).ceil(),
                    width(":").ceil(),
                    width("-").ceil(),
                ]
            },
            margin: theme.get_margin(),
            now_block: theme.get_now_block(),
            now_heart_w: theme.get_now_heart_w(),
            now_mode_y: theme.get_now_mode_y(),
            now_mode_h: theme.get_now_mode_h(),
            card_x: theme.get_card_x(),
            keys_y: theme.get_keys_y(),
            key_step: theme.get_key_step(),
            card_radius: theme.get_card_radius(),
            quick_y: theme.get_quick_y(),
            quick_h: theme.get_quick_h(),
            quick_w: theme.get_quick_w(),
            bar_x: theme.get_bar_x(),
            slider_w: theme.get_slider_w(),
            band_y: theme.get_band_y(),
            band_x: theme.get_band_x(),
            band_h: theme.get_band_h(),
            bar_w: theme.get_bar_w(),
            bar_h: theme.get_bar_h(),
            bar_min: theme.get_bar_min(),
            bar_radius: theme.get_bar_radius(),
            bubble: theme.get_bubble(),
            bubble_radius: theme.get_bubble_radius(),
            bubble_in: theme.get_bubble_in(),
            bubble_step: theme.get_bubble_step(),
            bright_y: theme.get_bright_y(),
            volume_y: theme.get_volume_y(),
            power_sizes: [
                theme.get_power_tile(),
                theme.get_power_cancel_w(),
                theme.get_power_cancel_h(),
            ],
            power_places: [
                theme.get_power_x(),
                theme.get_power_x() + theme.get_power_step(),
                theme.get_power_y(),
                theme.get_power_cancel_x(),
                theme.get_power_cancel_y(),
            ],
            power_stock: [
                theme.get_power_stock_x(),
                theme.get_power_stock_y(),
                theme.get_power_stock_w(),
                theme.get_power_cancel_h(),
                theme.get_power_cancel_low_y(),
            ],
            power_radius: theme.get_power_radius(),
        };

        let mut ui = Ui {
            app,
            view,
            window,
            clock_ms,
            requests,
            place: Place::First,
            windows,
            window_writes: 0,
            scroll_stack: Vec::new(),
            scene: vec![Rgb565Pixel(0); WIDTH * HEIGHT],
            out: vec![0; WIDTH * HEIGHT],
            transition: None,
            pull: None,
            backdrop: None,
            frosted: None,
            frost_wanted: false,
            panel_undrawn: false,
            shown_setting: None,
            hold: None,
            begins: false,
            began: false,
            shelf: RefCell::default(),
            show_focus: false,
            metrics,
            fitter: fit::Fitter::default(),
            shown_track: None,
            shown_at: None,
            title_runs: [0.0; 2],
            scroll_from: 0,
            mode_until: None,
            slide: None,
            song_slide: None,
            typing: None,
            carry: None,
            swept: None,
            pressing: None,
            shown_keys: None,
            shown_matches: Vec::new(),
            shown_code: None,
            pictures: RefCell::new(art::Pictures::new(radius)),
            volume_asked: None,
            skip_slide: None,
            volume_until: None,
            shown_volume: None,
            shown_bluetooth: None,
            shown_queue: 0,
            gesture: gesture::Recognizer::default(),
            swallow_touch: false,
            dark: None,
            dark_plugged: false,
            song_wait: None,
            woke_at: None,
            song_ground: None,
            setting_up: false,
            banner_until: None,
            on_banner: None,
            on_about: None,
            grip: None,
            bar_end: None,
            seek_glyphs: Rc::default(),
            seek_times: None,
            look: Default::default(),
        };
        ui.view.set_seek_glyphs(ui.seek_glyphs.clone().into());
        let (ruler, width) = (ui.view.clone_strong(), ui.metrics.page_text_w);
        ui.app.set_wrap(move |text| {
            let size = ruler.global::<Theme>().get_text_size();
            let style = fit::Style::new(size, 400);
            fit::wrap(text, width, |line| measure(&ruler, line, style))
        });
        ui.sync_look();
        // Started with the set-up, which lies over Home.
        if ui.app.setting_up() {
            ui.setting_up = true;
            ui.scroll_stack.push((0.0, Place::First));
            ui.place = Place::Second;
        }
        ui.sync_page(true);
        ui.sync_player();
        ui.advance(0);
        Ok(ui)
    }

    /// The view model, for hosts that want to inspect it.
    pub fn app(&self) -> &App {
        &self.app
    }

    /// The rows' side of the view, where the page on screen is.
    fn rows_view(&self) -> RowsView<'_> {
        RowsView {
            view: &self.view,
            place: self.place,
        }
    }

    /// How many list rows have been handed to the renderer since the start.
    /// Scrolling a long list by one row should add one. For tests and tuning.
    pub fn window_writes(&self) -> u64 {
        self.window_writes
    }

    /// The current frame: `WIDTH × HEIGHT` RGB565 pixels, row by row.
    pub fn frame(&self) -> &[u16] {
        if let (Some(hold), Some(t)) = (&self.hold, &self.transition)
            && t.start_ms >= hold.since_ms
        {
            // The motion waits for its screen: it has no frame yet.
            &t.from
        } else if self.transition.is_some() || self.pull.is_some() {
            &self.out
        } else {
            bytemuck::cast_slice(&self.scene)
        }
    }

    /// True while a transition or a Slint animation is running, i.e. while the
    /// host should keep calling [`advance`](Self::advance) at frame rate.
    pub fn is_animating(&self) -> bool {
        self.transition.is_some()
            || self.hold.is_some()
            || self.waking().is_some()
            || self.pull.as_ref().is_some_and(|pull| !pull.is_held())
            || self.bar_end.is_some()
            || self.swept.is_some_and(|swept| !swept.held)
            || self.view.window().has_active_animations()
    }

    /// True if the last frame was the first of a motion. It is the one that
    /// draws a whole new screen and may take longer than a frame should. A
    /// host that keeps real time should then not count that time in the next
    /// step, so that the motion begins at its beginning and does not jump.
    pub fn motion_began(&self) -> bool {
        self.began
    }

    /// What the last frame belonged to, for timing frames by kind.
    pub fn doing(&self) -> &'static str {
        if self.began {
            return "the first of a motion";
        }
        if self.shows_song() {
            return "the song alone";
        }
        if self.pull.is_some() {
            return "the panel moving";
        }
        match (&self.transition, self.app.page()) {
            (Some(t), _) => match t.motion {
                Motion::NextTrack | Motion::PreviousTrack => "sliding to a track",
                Motion::NextOnBar | Motion::PreviousOnBar => "sliding the mini player",
                Motion::Nudge { .. } => "nowhere to slide to",
                Motion::Wake(_) => "waking from the song",
                _ => "sliding to a screen",
            },
            (None, Page::List(_)) => "on a list",
            (None, Page::NowPlaying) if self.bar_end.is_some() => "choosing a place in the song",
            (None, Page::NowPlaying) => "on Now Playing",
            (None, Page::Controls(_)) => "on the panel",
            (None, Page::Keyboard(_)) => "on the keyboard",
            (None, Page::Code(_)) => "on a code to be scanned",
            (None, Page::Bands(_)) => "on the equaliser's sliders",
            (None, Page::Power(_)) => "on the power menu",
        }
    }

    /// Starts the interface from `frame`, which is what the panel shows now
    /// (the last frame of the start-up film, [`Boot::frame`]): the current
    /// screen shows through it over the length of a transition.
    ///
    /// A frame of the wrong size is ignored, and the screen simply appears.
    pub fn appear_from(&mut self, frame: &[u16]) {
        if frame.len() != WIDTH * HEIGHT {
            return;
        }
        self.transition = Some(Transition {
            motion: Motion::Appear,
            from: frame.to_vec(),
            start_ms: self.clock_ms.get(),
        });
    }

    /// How large covers are to be, in panel pixels.
    pub fn cover_sides(&self) -> Sides {
        let theme = self.view.global::<Theme>();
        Sides {
            thumb: theme.get_thumb() as usize,
            full: theme.get_now_art() as usize,
        }
    }

    /// Shows album covers from `covers`, which must give them at
    /// [`cover_sides`](Self::cover_sides). Without this, and until a cover
    /// has come, its place shows a colour.
    pub fn set_covers(&mut self, covers: Box<dyn Covers>) {
        let theme = self.view.global::<Theme>();
        let radii = (theme.get_thumb_radius(), theme.get_now_art_radius());
        let layout = art::Layout {
            art: art_place(&theme),
            blocks: glass_blocks(&theme),
        };
        self.shelf = RefCell::new(art::Shelf::new(covers, radii.0, radii.1, layout));
        self.sync_window(true);
    }

    /// Sets the status bar's clock text and battery percentage.
    ///
    /// An app that has a clock of its own ([`App::with_clock`]) shows that.
    pub fn set_status(&mut self, clock: &str, battery_percent: u8) {
        self.view.set_clock(clock.into());
        self.set_battery(battery_percent);
    }

    pub fn set_battery(&mut self, percent: u8) {
        self.view.set_battery(i32::from(percent));
    }

    /// A physical key press.
    pub fn button(&mut self, button: Button, press: Press) {
        if !self.app.lets(button, press) {
            return;
        }
        self.app.touched();
        for command in self.app.key(button, press).into_iter().flatten() {
            self.command(command);
        }
    }

    /// Goes through lists without a finger, for tests and for what runs by
    /// itself: see [`input::walk`]. Elsewhere it is [`button`](Self::button).
    pub fn walk(&mut self, button: Button, press: Press) {
        if !self.app.lets(button, press) {
            return;
        }
        self.app.touched();
        if let Some(command) = input::walk(button, press, self.app.context()) {
            self.command(command);
        }
    }

    /// Runs a command directly (what [`button`](Self::button) does after mapping).
    pub fn command(&mut self, command: Command) {
        // Whatever a swipe was waiting for, this is something else.
        self.skip_slide = None;
        if matches!(command, Command::Up | Command::Down | Command::Select) {
            self.show_focus = self.app.screen_on();
        }
        let song_stayed = self.app.staying_song().is_some();
        let was_on = self.app.screen_on();
        let effect = self.app.handle(command);
        if self.app.screen_on() != was_on {
            self.switched(song_stayed, effect);
        }
        if matches!(command, Command::VolumeUp | Command::VolumeDown) && self.app.screen_on() {
            // Also when the volume did not move, so that a press at either
            // end shows that it is at the end.
            self.show_volume();
        }
        self.apply(effect);
    }

    /// The screen has been switched on or off. One that had the song on it is
    /// lit already: it is not switched to the next picture but goes over to
    /// it, while the light comes up ([`Self::waking`]).
    fn switched(&mut self, song_stayed: bool, effect: Effect) {
        // What was moving is not seen to its end on a screen that went off.
        self.transition = None;
        self.woke_at = None;
        if self.song_slide.is_some() {
            // The finger was the song's: the screen it wakes to has no part
            // in what is left of it.
            self.end_song_slide();
            self.swallow_touch = true;
        }
        if !self.app.screen_on() || !song_stayed {
            return;
        }
        let now = self.clock_ms.get();
        self.woke_at = Some(now);
        if effect != Effect::Changed {
            // It comes on with another page, which has a motion of its own.
            return;
        }
        let to_its_place = self.shows_song() && *self.app.page() == Page::NowPlaying;
        let rise = if to_its_place {
            self.metrics.song_rise
        } else {
            0
        };
        self.transition = Some(Transition {
            motion: Motion::Wake(rise),
            from: bytemuck::cast_slice(&self.scene).to_vec(),
            start_ms: now,
        });
        self.begins = true;
    }

    /// How far the light is on its way up, 0.0 to 1.0, after the screen has
    /// come on from showing the song. `None` when it is there, as it is at
    /// once on a screen that was dark.
    pub fn waking(&self) -> Option<f32> {
        let passed = self.clock_ms.get() - self.woke_at?;
        (passed < WAKE_MS).then(|| ease_out_cubic(passed as f32 / WAKE_MS as f32))
    }

    /// How bright the screen is on that way, from the song's light to its
    /// own, whichever of the two is more.
    pub fn waking_light(&self) -> Option<u8> {
        let risen = self.waking()?;
        let from = f32::from(self.app.song_light());
        let to = f32::from(self.app.light());
        Some((from + (to - from) * risen).round() as u8)
    }

    /// The battery the app has, if it has one.
    fn sync_battery(&mut self) {
        let Some(charge) = self.app.charge() else {
            return;
        };
        self.view.set_battery(i32::from(charge.percent));
        self.view.set_plugged(charge.plugged);
    }

    /// Shows the volume bar, or keeps it showing, for [`VOLUME_BAR_MS`].
    /// On the panel there is no need: the volume has a bar there.
    fn show_volume(&mut self) {
        if matches!(self.app.page(), Page::Controls(_)) {
            return;
        }
        self.volume_until = Some(self.clock_ms.get() + VOLUME_BAR_MS);
        self.view.set_volume_visible(true);
    }

    /// True while the volume bar is on screen.
    pub fn volume_bar_showing(&self) -> bool {
        self.volume_until.is_some()
    }

    /// A touch at panel coordinates `(x, y)`.
    ///
    /// Taps and scrolling are the toolkit's business and every touch is
    /// passed on to it. Swipes are DACOS's own:
    ///
    /// - **right**, on a list: back one level, as the back arrow does, from
    ///   the left edge or from a row that is not a song's;
    /// - **right** on a song further in: into Up Next, once it is let go of
    ///   far enough from its place; **left** on one of the queue: out of it;
    /// - **left** on Now Playing: the next track;
    /// - **right** on Now Playing: the previous track, however far in this
    ///   one is (its key starts the track again first);
    ///
    ///   and when the track does change, the screen slides the way the
    ///   finger went, the new track's following the old one's. Where there
    ///   is no track that way it gives a little and comes back, and the
    ///   music goes on;
    /// - **down** on Now Playing: back to the list it was opened from;
    /// - **left** and **right** on the mini player, from one end of it to the
    ///   other: the same two, and only the mini player slides;
    /// - **up** from the mini player: opens Now Playing.
    ///
    /// A swipe is acted on while the finger is still down, as soon as it has
    /// gone far enough. From then on the touch is kept from the toolkit, and
    /// what it had begun (a row shown as pressed) is called off, so a swipe
    /// never also counts as a tap on what was under it.
    ///
    /// The panel is not swiped but pulled: a finger going **down** from the
    /// top edge of any screen takes it along, one going **up** on the panel
    /// takes it back, and where and how fast the finger lets go decides
    /// which way it goes from there (`pull.rs`).
    ///
    /// A finger on Now Playing's progress bar has hold of the place in the
    /// song (`seek.rs`), and so has one that goes sideways from close to it.
    /// It keeps it until it lifts, wherever it strays: only then does the
    /// song go there.
    ///
    /// On a screen that is off nothing is touched, but for the right edge
    /// while the song is on it: up and down there is the song's light.
    pub fn touch(&mut self, kind: Touch, x: f32, y: f32) {
        if !self.app.screen_on() {
            self.on_banner = None;
            self.on_about = None;
            self.forget_touch();
            self.touch_song(kind, x, y);
            return;
        }
        if kind == Touch::Up && self.gesture.is_elsewhere(x, y) {
            // The last of the way it went came with its lifting.
            self.touch(Touch::Move, x, y);
        }
        self.app.touched();
        if self.touch_banner(kind, x, y) || self.touch_about(kind, y) {
            return;
        }
        let position = LogicalPosition::new(x, y);
        match kind {
            Touch::Down => {
                self.gesture.down(x, y);
                self.swallow_touch = false;
                let still = self.transition.is_none() && self.pull.is_none();
                self.frost_wanted = y < PULL_BAND && still && self.app.may_pull();
                if self.show_focus {
                    self.show_focus = false;
                    self.rows_view().set_focus(-1);
                }
                self.slide = self
                    .bar_at(x, y)
                    .filter(|_| still && matches!(self.app.page(), Page::Controls(_)))
                    .or_else(|| self.slider_at(y).filter(|_| still))
                    .or_else(|| self.band_at(x, y).filter(|_| still))
                    .map(|bar| Slide {
                        bar,
                        from: (x, y),
                        level: match bar {
                            Bar::Brightness => self.app.brightness(),
                            Bar::Volume => self.shown_volume.unwrap_or(0),
                            Bar::Balance => (self.app.balance().at() + Balance::END).unsigned_abs(),
                            Bar::Band(band) => (self.band_level(band) + MOST).unsigned_abs(),
                        },
                        sliding: false,
                    });
                if self.slide.is_some() {
                    return;
                }
                if still && self.on_seek_bar(x, y) && self.take_seek_bar(x) {
                    return;
                }
                if still && self.take_song(x, y) {
                    return;
                }
                let held = match self.app.page() {
                    _ if !still => None,
                    Page::Controls(_) => self.button_at(x, y).map(Held::Button),
                    Page::List(_) => self.row_at(y).map(Held::Row),
                    Page::NowPlaying => self.heart_at(x, y).then_some(Held::Heart),
                    _ => None,
                };
                self.pressing = held.map(|held| (held, self.clock_ms.get() + PRESS_MS));
                if self.on_mini_player(y) {
                    // It may be about to skip: the covers that would show are
                    // asked for now, to be there when they slide in.
                    for (album, _) in self.app.neighbours().into_iter().flatten() {
                        self.shelf.get_mut().thumb(album);
                    }
                }
                if let Some(key) = self.key_at(x, y).filter(|_| still) {
                    self.typing = Some(Typing {
                        key,
                        at: self.on_keys(x, y),
                        again_ms: self.clock_ms.get() + DELETE_AFTER_MS,
                        repeated: false,
                    });
                    self.view.set_key_pressed(key as i32);
                    return;
                }
                self.view
                    .window()
                    .dispatch_event(WindowEvent::PointerPressed {
                        position,
                        button: PointerEventButton::Left,
                    });
            }
            Touch::Move => {
                if let Some(pull) = &mut self.pull
                    && pull.is_held()
                {
                    pull.moved(y, self.clock_ms.get());
                    return;
                }
                if let Some((x0, y0)) = self.gesture.start()
                    && (x - x0).abs().max((y - y0).abs()) > PRESS_SLOP
                {
                    self.pressing = None;
                }
                if self.seek_with(x, y) {
                    return;
                }
                if self.sweep_to(x) {
                    return;
                }
                if self.carry.is_some() {
                    let began = self.gesture.start();
                    if self.gesture.moved(x, y) == Some(gesture::Swipe::Left) {
                        // By its handle, but not up or down: it is taken
                        // sideways, as from anywhere else on the row.
                        let still =
                            began.is_some_and(|(_, y0)| self.row_at(y0) == self.app.carried());
                        if still {
                            self.drop_song();
                            self.take_sideways(gesture::Swipe::Left, began);
                            self.sweep_to(x);
                            return;
                        }
                    }
                    self.carry = Some(y);
                    self.carry_song();
                    return;
                }
                if self.swallow_touch
                    || self.type_to(x, y)
                    || self.slide_to(x, y)
                    || self.begin_pull(x, y)
                {
                    return;
                }
                let began = self.gesture.start();
                let swipe = self.gesture.moved(x, y);
                if swipe.is_some_and(|swipe| self.take_sideways(swipe, began)) {
                    self.take_touch();
                    self.sweep_to(x);
                    return;
                }
                match swipe.and_then(|swipe| self.swipe_request(swipe, began)) {
                    Some(request) => {
                        self.take_touch();
                        self.requests.borrow_mut().extend(request);
                    }
                    None => self
                        .view
                        .window()
                        .dispatch_event(WindowEvent::PointerMoved { position }),
                }
            }
            Touch::Up => {
                let strayed = self.gesture.strayed();
                self.gesture.up();
                self.frost_wanted = false;
                self.frosted = None;
                self.let_go();
                self.pressing = None;
                if self.slide.take().is_some() {
                    self.slide_ended();
                    return;
                }
                if let Some(mut grip) = self.grip.take() {
                    self.swallow_touch = false;
                    grip.lifted(self.clock_ms.get());
                    self.choose_place(&grip);
                    let effect = self.app.end_choosing(true);
                    self.apply(effect);
                    return;
                }
                if self.let_sweep_go() {
                    return;
                }
                if self.carry.take().is_some() {
                    let effect = self.app.let_row_go(true);
                    self.apply(effect);
                    return;
                }
                if let Some(typing) = self.typing.take() {
                    self.view.set_key_pressed(-1);
                    if !typing.repeated {
                        self.type_key(typing.key, typing.at);
                    }
                    return;
                }
                if std::mem::take(&mut self.swallow_touch) {
                    return;
                }
                let window = self.view.window();
                window.dispatch_event(WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                });
                window.dispatch_event(WindowEvent::PointerExited);
                if strayed {
                    // It went too far to be a tap and not far enough, or not
                    // straight enough, to be a swipe. A list may have
                    // scrolled under it; nothing is pressed.
                    self.requests.borrow_mut().clear();
                }
            }
        }
        let requests: Vec<Request> = self.requests.borrow_mut().drain(..).collect();
        for request in requests {
            // A swipe that skips slides what it was on once the track has
            // changed, which `sync_player` sees. Anything else asked for in
            // the meantime calls that off.
            let slide = match request {
                Request::SwipeNext => Some(true),
                Request::SwipePrevious => Some(false),
                _ => None,
            };
            self.skip_slide = slide.map(|next| SkipSlide {
                next,
                until_ms: self.clock_ms.get() + SKIP_SLIDE_WAIT_MS,
            });
            let effect = match request {
                Request::Row(row) => self.app.activate(row),
                Request::Back => self.app.back(),
                Request::OpenNowPlaying => self.app.open_now_playing(),
                Request::OpenAd => self.app.open_ad(),
                Request::Toggle => self.app.handle(Command::PlayPause),
                Request::Next => self.app.handle(Command::NextTrack),
                Request::Previous => self.app.handle(Command::PreviousTrack),
                Request::SwipeNext | Request::SwipePrevious => {
                    let next = request == Request::SwipeNext;
                    self.app.push_away(next).unwrap_or_else(|| {
                        self.skip_slide = None;
                        self.nudge(next);
                        Effect::None
                    })
                }
                Request::NextMode => {
                    self.mode_until = Some(self.clock_ms.get() + MODE_NAME_MS);
                    self.app.handle(Command::NextMode)
                }
                Request::Like => self.app.handle(Command::Like),
                Request::OpenQueue => self.app.open_queue(),
                Request::Search => self.app.open_search(),
                Request::Found(at) => self.app.open_found(at),
            };
            self.apply(effect);
        }
    }

    /// A finger on the song on a dark screen. The picture stays as it is: only
    /// the light changes, which whoever owns it follows
    /// ([`App::song_light`]).
    fn touch_song(&mut self, kind: Touch, x: f32, y: f32) {
        if !self.shows_song() {
            self.end_song_slide();
            return;
        }
        if kind == Touch::Down {
            self.end_song_slide();
            let from = (x, y);
            let on = x >= WIDTH as f32 - SONG_EDGE;
            self.song_slide = on.then_some(SongSlide { from, level: None });
            return;
        }
        // Lifting it can bring the last of the way with it.
        if let Some(slide) = &mut self.song_slide {
            let (across, up) = ((x - slide.from.0).abs(), slide.from.1 - y);
            match slide.level {
                Some(level) => {
                    let level = f32::from(level) + up * 100.0 / SONG_WAY;
                    self.app
                        .set_song_light(level.round().clamp(0.0, 100.0) as u8);
                }
                None if across.max(up.abs()) < SONG_SLOP => {}
                // From here on, so that the light does not jump.
                None if up.abs() > across => {
                    slide.from = (x, y);
                    slide.level = Some(self.app.song_light());
                }
                None => self.song_slide = None,
            }
        }
        if kind == Touch::Up {
            self.end_song_slide();
        }
    }

    fn end_song_slide(&mut self) {
        if self.song_slide.take().is_some_and(|s| s.level.is_some()) {
            self.app.keep_song_light();
        }
    }

    /// A finger on a message: lifted from it, it opens what the message is
    /// about; going up, it takes it away. Returns true if it is the
    /// message's.
    fn touch_banner(&mut self, kind: Touch, x: f32, y: f32) -> bool {
        if kind == Touch::Down {
            let theme = self.view.global::<Theme>();
            let (left, top) = (theme.get_card_x(), theme.get_banner_y());
            let across = left..WIDTH as f32 - left;
            let on = across.contains(&x) && (top..top + theme.get_banner_h()).contains(&y);
            self.on_banner = (on && self.banner_until.is_some()).then_some(y);
        }
        let Some(began) = self.on_banner else {
            return false;
        };
        match kind {
            Touch::Down => {
                if std::mem::take(&mut self.show_focus) {
                    self.rows_view().set_focus(-1);
                }
            }
            Touch::Move => {
                if began - y >= BANNER_PUSH {
                    self.hide_banner(true);
                }
            }
            Touch::Up => {
                self.on_banner = None;
                if self.banner_until.is_some() {
                    self.hide_banner(false);
                    let effect = self.app.open_message();
                    self.apply(effect);
                }
            }
        }
        true
    }

    /// While a setting is explained nothing under it is touched. A finger
    /// going down takes the panel away, and so does a tap beside it. Returns
    /// true if the finger is the panel's.
    fn touch_about(&mut self, kind: Touch, y: f32) -> bool {
        if kind == Touch::Down {
            self.on_about = self.app.explained().map(|_| y);
        }
        let Some(began) = self.on_about else {
            return false;
        };
        let beside = began < self.view.get_about_top();
        let done = match kind {
            Touch::Down => false,
            Touch::Move => y - began >= ABOUT_PUSH,
            Touch::Up => {
                self.on_about = None;
                beside && (y - began).abs() <= PRESS_SLOP
            }
        };
        if done && self.app.explained().is_some() {
            let effect = self.app.back();
            self.apply(effect);
        }
        true
    }

    /// Says what the setting that is asked about does. Returns how the panel
    /// comes or goes, if it does.
    fn sync_about(&mut self) -> Option<Motion> {
        let what = self.app.explained();
        let title = what.map_or("", |what| what.title());
        if self.view.get_about_title() == title {
            return None;
        }
        let was_at = self.view.get_about_top();
        self.view.set_about_title(title.into());
        if let Some(what) = what {
            self.view.set_about_does(what.does().into());
            self.view.set_about_brings(what.brings().into());
            self.view.set_about_limits(what.limits().into());
        }
        let up = what.is_some();
        let top = if up {
            self.view.get_about_top()
        } else {
            was_at
        };
        Some(Motion::Cover {
            top: top as usize,
            up,
        })
    }

    fn hide_banner(&mut self, slides: bool) {
        if self.banner_until.take().is_some() {
            self.view.set_banner_moves(slides);
            self.view.set_banner_shown(false);
        }
    }

    /// Takes in music that has come to the card, when nothing moves and no
    /// finger is down: rows make way for it, and none may do so under a
    /// finger. What is on screen stays where it is, except at the top of a
    /// list, which stays the top.
    fn take_in(&mut self) {
        let still = self.app.has_arrivals()
            && self.transition.is_none()
            && self.pull.is_none()
            && self.hold.is_none()
            && self.skip_slide.is_none()
            && !self.begins
            && self.gesture.start().is_none()
            && !self.view.window().has_active_animations();
        if !still {
            return;
        }
        let depth = self.app.depth();
        // How far each page of the stack is scrolled. The set-up's were there
        // before anything was scrolled.
        let unknown = (depth - 1).saturating_sub(self.scroll_stack.len());
        let mut scrolls = vec![0.0; unknown];
        scrolls.extend(self.scroll_stack.iter().map(|(scroll, _)| *scroll));
        scrolls.push(match self.app.page() {
            Page::List(_) => -self.rows_view().viewport_y(),
            _ => 0.0,
        });
        let sizes = self.metrics.sizes;
        let heights: Vec<f32> = self
            .app
            .pages()
            .iter()
            .map(|page| {
                page.list()
                    .map_or(sizes.row, |list| row_height(list, &sizes))
            })
            .collect();
        let seen = |(scroll, height): (&f32, &f32)| (scroll.max(0.0) / height) as usize;
        let before: Vec<usize> = scrolls.iter().zip(&heights).map(seen).collect();
        let mut tops = before.clone();
        let Some(albums) = self.app.take_in(&mut tops) else {
            return;
        };
        for (level, scroll) in scrolls.iter_mut().enumerate() {
            if *scroll > 0.0 {
                *scroll += (tops[level] as f32 - before[level] as f32) * heights[level];
            }
        }
        for (kept, scroll) in self.scroll_stack.iter_mut().zip(&scrolls[unknown..]) {
            kept.0 = *scroll;
        }

        // An album without a cover may have one now.
        let shelf = self.shelf.get_mut();
        for album in albums {
            if shelf.ask_again(album) && self.shown_setting == Some((album, true)) {
                self.shown_setting = Some((album, false));
            }
        }
        if matches!(self.app.page(), Page::List(_)) {
            self.sync_page(true);
            if let Some((_, max_scroll)) = self.list_extent() {
                let scroll = scrolls[depth - 1].clamp(0.0, max_scroll);
                self.rows_view().set_viewport_y(-scroll);
            }
            self.keep_focus_visible();
            self.sync_window(true);
        } else if matches!(self.app.page(), Page::Keyboard(_)) {
            // What was found may have changed.
            self.sync_page(true);
        }
    }

    /// Shows what the app has to say, when nothing else is going on, and
    /// takes it away again. It stays under a finger.
    fn sync_banner(&mut self) {
        let now = self.clock_ms.get();
        if let Some(until) = self.banner_until {
            let listing = matches!(self.app.page(), Page::List(_))
                && self.app.screen_on()
                && self.app.explained().is_none();
            if !listing {
                self.hide_banner(false);
            } else if self.app.answers() && self.on_banner.is_none() {
                // What was just asked for takes its place.
                self.say_message(now);
            } else if now >= until && self.on_banner.is_none() {
                self.hide_banner(true);
            }
            return;
        }
        let still = self.transition.is_none() && self.pull.is_none() && !self.begins;
        if !still || self.gesture.start().is_some() {
            return;
        }
        self.say_message(now);
    }

    fn say_message(&mut self, now: u64) {
        let Some(message) = self.app.message() else {
            return;
        };
        let mark = self.app.message_mark();
        self.view.set_banner_done(mark == Mark::Done);
        self.view.set_banner_failed(mark == Mark::Failed);
        self.app.message_shown();
        self.view.set_banner_title(message.title.into());
        self.view.set_banner_text(message.text.into());
        self.view.set_banner_moves(true);
        self.view.set_banner_shown(true);
        self.banner_until = Some(now + BANNER_MS);
    }

    /// The bar at a place on the panel, if there is one: each takes half of
    /// the gap between them, and both reach the screen's edge.
    fn bar_at(&self, x: f32, y: f32) -> Option<Bar> {
        let m = &self.metrics;
        let y = y - m.status_h;
        let on = m.bright_y - 4.0..m.volume_y + m.bar_h + 4.0;
        if x < m.bar_x - 4.0 || !on.contains(&y) {
            return None;
        }
        let between = (m.bright_y + m.bar_h + m.volume_y) / 2.0;
        Some(if y >= between {
            Bar::Volume
        } else {
            Bar::Brightness
        })
    }

    /// The slider of the list on screen, if a finger at this height is on it.
    fn slider_at(&self, y: f32) -> Option<Bar> {
        let list = match self.app.page() {
            Page::List(list) => list,
            _ => return None,
        };
        list.rows.get(self.row_at(y)?)?.slider.map(|_| Bar::Balance)
    }

    /// The equaliser's slider whose column a finger is on.
    fn band_at(&self, x: f32, y: f32) -> Option<Bar> {
        let m = &self.metrics;
        let count = match self.app.page() {
            Page::Bands(_) => self.app.equalizer()?.curve()?.levels().len(),
            _ => return None,
        };
        let on = m.status_h + m.nav_h..m.status_h + m.band_y + m.band_h + 36.0;
        let step = (WIDTH as f32 - 2.0 * m.band_x) / count as f32;
        let band = ((x - m.band_x) / step).max(0.0) as usize;
        on.contains(&y).then_some(Bar::Band(band.min(count - 1)))
    }

    fn band_level(&self, band: usize) -> i8 {
        let curve = self.app.equalizer().and_then(|now| now.curve());
        curve.map_or(0, |curve| curve.levels()[band])
    }

    /// The finger is off the bar it was on: what it chose is kept.
    fn slide_ended(&mut self) {
        self.app.keep_balance();
        self.app.keep_bands();
        if matches!(self.app.page(), Page::Bands(_)) {
            self.sync_bands();
        }
    }

    /// The button at a place on the panel, counted as its rows are.
    fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        let m = &self.metrics;
        let around = (m.bubble_step - m.bubble) / 2.0;
        let column = (x - m.card_x - m.bubble_in + around) / m.bubble_step;
        let row = (y - m.status_h - m.quick_y - m.bubble_in + around) / m.bubble_step;
        let on = (0.0..2.0).contains(&column) && (0.0..2.0).contains(&row);
        on.then_some(row as usize * 2 + column as usize)
    }

    /// The row of the list on screen at a height, if a finger there is on
    /// one.
    fn row_at(&self, y: f32) -> Option<usize> {
        let m = &self.metrics;
        let large = self.app.page().list().is_some_and(|list| list.large_title);
        let top = m.status_h + if large { m.large_title_h } else { m.nav_h };
        let bottom = HEIGHT as f32
            - if self.view.get_has_track() || self.has_bar() {
                m.mini_h
            } else {
                0.0
            };
        if !(top..bottom).contains(&y) {
            return None;
        }
        let rows = self.rows_view();
        self.row_under(y - top - rows.viewport_y())
    }

    /// The heart on Now Playing is under a finger there: as wide as the
    /// space it has beside the title, and as high as the play mode's block.
    fn heart_at(&self, x: f32, y: f32) -> bool {
        let m = &self.metrics;
        let right = WIDTH as f32 - m.margin - m.now_block;
        let top = m.status_h + m.now_mode_y;
        // The play mode's touch area reaches a little over it.
        (right - m.now_heart_w..right - 4.0).contains(&x)
            && (top - 14.0..top + m.now_mode_h + 6.0).contains(&y)
    }

    /// Opens what is behind what a finger has rested on for long enough.
    /// Lifting it is then no tap.
    fn sync_pressing(&mut self) {
        let due = |&mut (_, at): &mut (Held, u64)| self.clock_ms.get() >= at;
        let Some((held, _)) = self.pressing.take_if(due) else {
            return;
        };
        let effect = match held {
            Held::Button(row) | Held::Row(row) => self.app.hold(row),
            Held::Heart => self.app.handle(Command::SongMenu),
        };
        if effect != Effect::None {
            self.take_touch();
            self.apply(effect);
        }
    }

    /// The progress bar is under a finger that came down at `(x, y)`: a tap
    /// there goes to that place. What else there is to tap around it (the
    /// heart and the play mode over it, the blocks under it) is not.
    fn on_seek_bar(&self, x: f32, y: f32) -> bool {
        let m = &self.metrics;
        let y = y - m.status_h;
        let beside = WIDTH as f32 - m.margin - m.now_block - m.now_heart_w;
        let top = if x < beside {
            m.now_texts_end
        } else {
            m.now_mode_y + m.now_mode_h + 6.0
        };
        *self.app.page() == Page::NowPlaying
            && (top..m.now_blocks_y - 1.0).contains(&y)
            && seek::Grip::reaches(x, self.seek_ends())
    }

    /// Takes hold of a song of the queue, if the finger came down on its
    /// handle. The finger is the song's from here on, wherever it goes.
    fn take_song(&mut self, x: f32, y: f32) -> bool {
        let reach = self.metrics.handle_w + 2.0 * self.metrics.margin;
        if !self.on_queue() || x < WIDTH as f32 - reach {
            return false;
        }
        let taken = self.row_at(y).is_some_and(|row| self.app.take_row(row));
        if taken {
            // A list that is still coasting stops under it.
            let at = self.rows_view().viewport_y();
            self.rows_view().set_viewport_y(at);
            self.carry = Some(y);
            self.sync_window(true);
        }
        taken
    }

    /// Takes the song under a finger that goes sideways, if there is
    /// something to do with it that way.
    fn take_sideways(&mut self, swipe: gesture::Swipe, began: Option<(f32, f32)>) -> bool {
        let right = match swipe {
            gesture::Swipe::Right => true,
            gesture::Swipe::Left => false,
            _ => return false,
        };
        let Some((from, y)) = began.filter(|&(x, _)| !right || x >= BACK_EDGE) else {
            return false;
        };
        let Some(row) = self.row_at(y) else {
            return false;
        };
        if !matches!(self.app.page(), Page::List(_))
            || !matches!(
                self.app.sideways(row, right),
                Sideways::UpNext | Sideways::Remove
            )
        {
            return false;
        }
        // A list that is still coasting stops under it.
        let at = self.rows_view().viewport_y();
        self.rows_view().set_viewport_y(at);
        self.swept = Some(Swept {
            row,
            track: self.track_at(row),
            right,
            from,
            shift: 0.0,
            armed: false,
            held: true,
        });
        true
    }

    fn track_at(&self, row: usize) -> Option<TrackId> {
        self.app.page().list()?.rows.get(row)?.track
    }

    /// The song goes with the finger, from where it was seen to be going
    /// sideways. True if a finger has one.
    fn sweep_to(&mut self, x: f32) -> bool {
        let Some(swept) = self.swept.as_mut().filter(|swept| swept.held) else {
            return false;
        };
        let side = if swept.right { 1.0 } else { -1.0 };
        let gone = (x - swept.from) * side;
        swept.armed = gone >= SWEEP_DISTANCE;
        let shift = gone - gesture::SIDEWAYS_DISTANCE;
        swept.shift = side * shift.clamp(0.0, SWEEP_MOST);
        self.show_swept();
        true
    }

    /// The finger lets go of it. True if it had one.
    fn let_sweep_go(&mut self) -> bool {
        let Some(swept) = self.swept.as_mut().filter(|swept| swept.held) else {
            return false;
        };
        swept.held = false;
        let swept = *swept;
        self.swallow_touch = false;
        if swept.armed && self.track_at(swept.row) == swept.track {
            let queue = self.on_queue();
            let effect = self.app.take_sideways(swept.row, swept.right);
            if queue {
                // Its row is another one's now.
                self.end_sweep();
            }
            self.apply(effect);
        }
        true
    }

    fn end_sweep(&mut self) {
        if self.swept.take().is_some() {
            self.show_swept();
        }
    }

    fn show_swept(&self) {
        let view = self.view.global::<SweptRow>();
        let swept = self.swept;
        view.set_row(swept.map_or(-1, |swept| swept.row as i32));
        view.set_shift(swept.map_or(0.0, |swept| swept.shift));
        view.set_armed(swept.is_some_and(|swept| swept.armed));
    }

    /// One that was let go of goes back to its place; one that is held is
    /// dropped if the list has become another one under the finger.
    fn sync_sweep(&mut self, elapsed_ms: u32) {
        let Some(swept) = self.swept else {
            return;
        };
        if swept.held {
            if self.track_at(swept.row) != swept.track {
                self.swallow_touch = true;
                self.end_sweep();
            }
            return;
        }
        let shift = swept.shift * (-(elapsed_ms as f32) / SWEEP_BACK_MS).exp();
        if shift.abs() < 0.5 {
            self.end_sweep();
        } else {
            self.swept = Some(Swept { shift, ..swept });
            self.show_swept();
        }
    }

    /// Has the song that is carried go where the finger is.
    fn carry_song(&mut self) {
        let (Some(y), Some((visible, _))) = (self.carry, self.list_extent()) else {
            return;
        };
        let top = self.metrics.status_h + self.metrics.nav_h;
        let y = (y - top).clamp(0.0, visible - 1.0);
        let row = self.row_under(y - self.rows_view().viewport_y());
        if row.is_some_and(|row| self.app.carry_to(row)) {
            self.sync_window(true);
        }
    }

    /// Near the upper or the lower end of the list the finger that carries a
    /// song scrolls it, the faster the nearer. If the queue has become
    /// another one meanwhile, there is nothing left to carry.
    fn sync_carry(&mut self, elapsed_ms: u32) {
        let (Some(y), Some((visible, max_scroll))) = (self.carry, self.list_extent()) else {
            return;
        };
        if self.app.carried().is_none() {
            self.carry = None;
            self.swallow_touch = true;
            return;
        }
        let top = self.metrics.status_h + self.metrics.nav_h;
        let into = |past: f32| (past / CARRY_EDGE).clamp(0.0, 1.0);
        let pull = into(y - (top + visible - CARRY_EDGE)) - into(top + CARRY_EDGE - y);
        if pull != 0.0 {
            let scroll = -self.rows_view().viewport_y() + pull * CARRY_SPEED * elapsed_ms as f32;
            self.rows_view()
                .set_viewport_y(-scroll.clamp(0.0, max_scroll));
            self.carry_song();
        }
    }

    /// The song that is carried goes back to where it was.
    fn drop_song(&mut self) {
        if self.carry.take().is_some() {
            self.app.let_row_go(false);
        }
    }

    /// Close enough to the bar for a finger that goes sideways from there to
    /// mean it: from the line over it to the middle of the blocks under it.
    fn near_seek_bar(&self, y: f32) -> bool {
        let m = &self.metrics;
        let near = m.now_byline_y..m.now_blocks_y + m.now_block / 2.0;
        *self.app.page() == Page::NowPlaying && near.contains(&(y - m.status_h))
    }

    fn seek_ends(&self) -> seek::Ends {
        let m = &self.metrics;
        seek::Ends {
            rest: (m.now_bar_x, m.now_bar_x + m.now_bar_w),
            grown: (m.margin, m.margin + m.now_seek_w),
        }
    }

    /// How far the song that is on has played, 0.0 to 1.0.
    fn played(&self) -> f32 {
        let state = self.app.player_state();
        if state.duration_ms == 0 {
            return 0.0;
        }
        (state.position_ms as f32 / state.duration_ms as f32).min(1.0)
    }

    /// A finger that came down at `x` takes hold of the progress bar. False
    /// if there is nothing to choose a place in.
    fn take_seek_bar(&mut self, x: f32) -> bool {
        if self.hold.is_some() || self.app.begin_choosing().is_none() {
            return false;
        }
        self.pressing = None;
        // What a swipe was waiting for would change the song.
        self.skip_slide = None;
        let now = self.clock_ms.get();
        let grip = seek::Grip::new(x, now, self.played(), self.seek_ends());
        self.choose_place(&grip);
        self.grip = Some(grip);
        true
    }

    /// Takes the place in the song along with the finger that has hold of
    /// it, or lets one take hold of it that goes sideways from close by.
    /// Returns true if the finger is the bar's.
    fn seek_with(&mut self, x: f32, y: f32) -> bool {
        if self.grip.is_none() {
            let Some((x0, y0)) = self.gesture.start() else {
                return false;
            };
            let (along, across) = ((x - x0).abs(), (y - y0).abs());
            let still = self.transition.is_none() && self.pull.is_none();
            let takes = !self.swallow_touch
                && still
                && self.near_seek_bar(y0)
                && along >= SEEK_SLOP
                && along >= gesture::SIDEWAYS_STRAIGHTNESS * across;
            if !takes || !self.take_seek_bar(x0) {
                return false;
            }
            self.take_touch();
        }
        let Some(mut grip) = self.grip.take() else {
            return false;
        };
        grip.moved(x, self.clock_ms.get());
        self.choose_place(&grip);
        self.grip = Some(grip);
        true
    }

    fn choose_place(&mut self, grip: &seek::Grip) {
        let length = self.app.player_state().duration_ms as f32;
        let place = grip.place(self.played());
        self.app.choose(place.map(|part| (part * length) as u32));
    }

    /// Draws the progress bar as it is now: at rest, or grown, with the times
    /// of the place that is being chosen over it.
    fn sync_seek(&mut self, elapsed_ms: u32) {
        let seen = *self.app.page() == Page::NowPlaying && self.app.screen_on();
        if self.grip.is_some() && (!seen || self.app.choosing().is_none()) {
            // The song is no longer on, or the screen is another one: what
            // the finger goes on to do is nothing.
            self.grip = None;
            self.swallow_touch = true;
            self.app.end_choosing(false);
        }
        let state = self.app.player_state();
        let place = self.app.choosing().filter(|_| seen);
        self.view.set_seeking(place.is_some());
        let (Some(track), true) = (state.track, state.duration_ms > 0) else {
            self.bar_end = None;
            self.view.set_progress(0.0);
            return;
        };
        let played = self.played();
        let length = state.duration_ms;
        let wanted = place.map_or(played, |ms| ms as f32 / length as f32);
        let grown = self.metrics.now_seek_w;
        let before = self.bar_end.take().filter(|&(_, of)| seen && of == track);
        if place.is_some() || before.is_some() {
            // From where it was drawn last.
            let from = before.map_or(self.view.get_progress(), |(at, _)| at);
            let step = 1.0 - (-(elapsed_ms as f32) / SEEK_EASE_MS).exp();
            let at = from + (wanted - from) * step;
            let there = (wanted - at).abs() * grown < 0.5;
            let at = if there { wanted } else { at };
            self.view.set_progress((at * grown).round() / grown);
            if place.is_some() || !there {
                self.bar_end = Some((at, track));
            }
        }
        if self.bar_end.is_none() {
            // Rounded to what is visible, so nothing is redrawn more often
            // than it changes on screen.
            let width = self.metrics.now_bar_w;
            self.view.set_progress((played * width).floor() / width);
        }
        let Some(place) = place else {
            return;
        };
        self.view.set_seek_mark((played * grown).round() / grown);
        self.view.set_seek_away(place != state.position_ms);
        let times = (place / 1000, length.saturating_sub(place) / 1000);
        if self.seek_times.replace(times) == Some(times) {
            return;
        }
        let glyphs = self.lay_times(times);
        if glyphs.len() == self.seek_glyphs.row_count() {
            for (at, glyph) in glyphs.into_iter().enumerate() {
                if self.seek_glyphs.row_data(at).as_ref() != Some(&glyph) {
                    self.seek_glyphs.set_row_data(at, glyph);
                }
            }
        } else {
            self.seek_glyphs.set_vec(glyphs);
        }
    }

    /// The time gone at the grown bar's left end and the time left at its
    /// right, every figure in a place of its own as wide as the widest, so
    /// that they do not jump about while they run.
    fn lay_times(&self, (gone, left): (u32, u32)) -> Vec<Glyph> {
        let [figure, colon, minus] = self.metrics.glyphs;
        let width = |c: char| match c {
            ':' => colon,
            '-' => minus,
            _ => figure,
        };
        let gone = clock_text(gone * 1000);
        let left = format!("-{}", clock_text(left * 1000));
        let far = self.metrics.now_seek_w - left.chars().map(width).sum::<f32>();
        let mut glyphs = Vec::new();
        for (text, mut x, faint) in [(gone, 0.0, false), (left, far, true)] {
            for c in text.chars() {
                glyphs.push(Glyph {
                    text: c.to_string().into(),
                    x,
                    width: width(c),
                    faint,
                });
                x += width(c);
            }
        }
        glyphs
    }

    /// Takes a bar's level along with a finger on it. It goes by as much as
    /// the finger went, from where it was. Returns true if the finger is on
    /// a bar.
    fn slide_to(&mut self, x: f32, y: f32) -> bool {
        let Some(slide) = &mut self.slide else {
            return false;
        };
        let (right, up) = (x - slide.from.0, slide.from.1 - y);
        if let Bar::Band(band) = slide.bar {
            slide.sliding |= up.abs() >= SLIDE_SLOP && up.abs() >= right.abs();
            if !slide.sliding {
                // Sideways it is the way back.
                let leaves = right.abs() >= pull::SLOP;
                if leaves {
                    self.slide = None;
                }
                return !leaves;
            }
            let steps = f32::from(MOST) * 2.0;
            let at = f32::from(slide.level) + up * steps / self.metrics.band_h;
            let effect = self
                .app
                .set_band(band, at.round().clamp(0.0, steps) as i8 - MOST);
            self.apply(effect);
            self.sync_bands();
            return true;
        }
        slide.sliding |= right.abs() >= SLIDE_SLOP && right.abs() >= up.abs();
        if !slide.sliding {
            // Upwards it is the panel that the finger has hold of.
            let pulls = up >= pull::SLOP;
            if pulls {
                self.slide = None;
            }
            return !pulls;
        }
        if slide.bar == Bar::Balance {
            let steps = f32::from(Balance::END) * 2.0;
            let at = f32::from(slide.level) + right * steps / self.metrics.slider_w;
            let at = Balance::new(at.round().clamp(0.0, steps) as i8 - Balance::END);
            let effect = self.app.set_balance(at);
            self.apply(effect);
            return true;
        }
        // What the filled part's end has to go.
        let way = self.metrics.bar_w - self.metrics.bar_min;
        let level = (f32::from(slide.level) + right * 100.0 / way).round();
        let level = level.clamp(0.0, 100.0) as u8;
        match slide.bar {
            Bar::Brightness => {
                if self.app.set_brightness(level) == Effect::Changed {
                    self.view.set_brightness(i32::from(level));
                }
            }
            Bar::Balance | Bar::Band(_) => {}
            Bar::Volume => {
                let level = level.min(self.app.loudest());
                if self.shown_volume != Some(level) {
                    self.app.set_volume(level);
                    let until = self.clock_ms.get() + VOLUME_ASKED_MS;
                    self.volume_asked = Some((level, until));
                    self.sync_volume();
                }
            }
        }
        true
    }

    /// The key of the keyboard at a place on the panel, if it is showing and
    /// that is where its keys are.
    fn key_at(&self, x: f32, y: f32) -> Option<usize> {
        let Page::Keyboard(keyboard) = self.app.page() else {
            return None;
        };
        let (layer, step) = (keyboard.layer, self.metrics.key_step);
        let (x, y) = self.on_keys(x, y);
        (y >= -4.0).then(|| {
            if keyboard.wanted == Wanted::Search && matches!(layer, Layer::Find | Layer::Hebrew) {
                keyboard::likely_at(layer, (x, y), step, |c| self.app.likely(c))
            } else {
                keyboard::at(layer, x, y, step)
            }
        })
    }

    /// A place on the panel, from the top left of the keys.
    fn on_keys(&self, x: f32, y: f32) -> (f32, f32) {
        (x, y - self.metrics.status_h - self.metrics.keys_y)
    }

    /// Follows a finger from key to key. Returns true if it is typing.
    fn type_to(&mut self, x: f32, y: f32) -> bool {
        let Some(mut typing) = self.typing else {
            return false;
        };
        // Above the keys it is still on the first row.
        let y = y.max(self.metrics.status_h + self.metrics.keys_y);
        typing.at = self.on_keys(x, y);
        self.typing = Some(typing);
        if let Some(key) = self.key_at(x, y)
            && key != typing.key
            && !typing.repeated
        {
            typing.key = key;
            typing.again_ms = self.clock_ms.get() + DELETE_AFTER_MS;
            self.typing = Some(typing);
            self.view.set_key_pressed(key as i32);
        }
        true
    }

    fn type_key(&mut self, key: usize, at: (f32, f32)) {
        let Page::Keyboard(keyboard) = self.app.page() else {
            return;
        };
        if let Some(&key) = keyboard.layer.keys().get(key) {
            let near = match keyboard.wanted {
                Wanted::Search => keyboard::near(keyboard.layer, at, self.metrics.key_step),
                _ => Vec::new(),
            };
            let effect = self.app.touch_key(key, near);
            self.apply(effect);
        }
    }

    /// Delete goes on for as long as it is held.
    fn sync_typing(&mut self) {
        let (Some(mut typing), Page::Keyboard(keyboard)) = (self.typing, self.app.page()) else {
            return;
        };
        let now = self.clock_ms.get();
        if keyboard.layer.keys().get(typing.key) != Some(&Key::Delete) || now < typing.again_ms {
            return;
        }
        typing.again_ms = now + DELETE_EVERY_MS;
        typing.repeated = true;
        self.typing = Some(typing);
        self.type_key(typing.key, typing.at);
    }

    /// Shows the keyboard as it is now.
    fn sync_keyboard(&mut self) {
        let Page::Keyboard(typed) = self.app.page() else {
            return;
        };
        self.view.set_screen(3);
        let title = self.fit(&typed.name, NAV_TITLE, self.metrics.nav_text_w);
        self.view.set_key_title(title);
        self.view.set_key_title_rtl(fit::reads_rtl(&typed.name));
        self.view.set_key_text(typed.text().into());
        self.view.set_key_text_rtl(fit::reads_rtl(typed.text()));
        let searching = typed.wanted == Wanted::Search;
        self.view.set_key_searching(searching);
        let matches = if searching {
            self.app.best_found()
        } else {
            Vec::new()
        };
        let can_join = typed.can_join();
        let wanted = typed.wanted;
        self.view.set_key_hint(typed.hint().into());
        self.view.set_key_wanted(wanted.name().into());
        self.view
            .set_key_refused(!searching && !typed.busy && !typed.note.is_empty());
        let focus = if self.show_focus {
            typed.focus as i32
        } else {
            -1
        };
        self.view.set_key_focus(focus);
        let shown = Some((wanted, typed.layer, can_join));
        if self.shown_matches != matches {
            let width = WIDTH as f32 - 2.0 * self.metrics.margin;
            let rows = matches.iter().map(|(title, subtitle)| MatchData {
                title: self.fit(title, MATCH_TITLE, width),
                title_rtl: fit::reads_rtl(title),
                subtitle: self.fit(subtitle, MATCH_SUBTITLE, width),
                subtitle_rtl: fit::reads_rtl(subtitle),
            });
            let rows: Vec<MatchData> = rows.collect();
            self.view
                .set_key_matches(ModelRc::new(VecModel::from(rows)));
            self.shown_matches = matches;
        }
        if self.shown_keys == shown {
            return;
        }
        self.shown_keys = shown;
        let layer = typed.layer;
        let keys = keyboard::places(layer).into_iter().map(|place| {
            let label = match place.key {
                Key::Char(c) => c.to_string(),
                Key::Shift | Key::Delete => String::new(),
                Key::Letters => "ABC".into(),
                Key::Hebrew => "אב".into(),
                Key::Figures => "123".into(),
                Key::Signs => "#+=".into(),
                Key::Space => "space".into(),
                Key::Join => wanted.done().into(),
            };
            KeyData {
                x: place.x,
                width: place.width,
                row: place.row as i32,
                label: label.into(),
                kind: match place.key {
                    Key::Char(_) => 0,
                    Key::Join => 2,
                    _ => 1,
                },
                icon: match (place.key, layer) {
                    (Key::Shift, Layer::Upper) => 2,
                    (Key::Shift, Layer::Capitals) => 3,
                    (Key::Shift, _) => 1,
                    (Key::Delete, _) => 4,
                    _ => 0,
                },
                on: place.key != Key::Join || can_join,
            }
        });
        let keys: Vec<KeyData> = keys.collect();
        self.view.set_keys(Rc::new(VecModel::from(keys)).into());
    }

    /// Shows the equaliser's sliders as they are now.
    fn sync_bands(&mut self) {
        let (Page::Bands(list), Some(now)) = (self.app.page(), self.app.equalizer()) else {
            return;
        };
        let curve = now.curve().unwrap_or(Curve::FLAT);
        let held = match self.slide {
            Some(Slide {
                bar: Bar::Band(band),
                sliding: true,
                ..
            }) => Some(band),
            _ => None,
        };
        let title = match held {
            Some(band) => {
                let (hz, level) = (curve.bands()[band], curve.levels()[band]);
                let unit = if hz < 1_000 { "Hz" } else { "kHz" };
                let sign = if level > 0 { "+" } else { "" };
                format!(
                    "{} {unit}  {sign}{level} dB",
                    pitch(hz).trim_end_matches('k')
                )
                .into()
            }
            None => self.fit(&list.title, NAV_TITLE, self.metrics.nav_text_w),
        };
        self.view.set_bands_title(title);
        self.view.set_band_held(held.map_or(-1, |band| band as i32));
        let bands = curve.bands().iter().zip(curve.levels());
        let bands = bands.map(|(&hz, &level)| BandData {
            label: pitch(hz).into(),
            level: i32::from(level),
        });
        let bands: Vec<BandData> = bands.collect();
        // The sliders stay, and only what is another way about them changes.
        let shown = self.view.get_bands();
        if shown.row_count() == bands.len() {
            for (n, band) in bands.into_iter().enumerate() {
                if shown.row_data(n).as_ref() != Some(&band) {
                    shown.set_row_data(n, band);
                }
            }
        } else {
            self.view.set_bands(Rc::new(VecModel::from(bands)).into());
        }
        self.view.set_screen(BANDS_SCREEN);
    }

    /// Shows the code that is to be scanned as it is now.
    fn sync_code(&mut self, list: &ListPage) {
        self.view.set_screen(CODE_SCREEN);
        let title = self.fit(&list.title, NAV_TITLE, self.metrics.nav_text_w);
        self.view.set_code_title(title);
        self.view.set_code_title_rtl(fit::reads_rtl(&list.title));
        let button = |at: usize| list.rows.get(at).map_or("", |r| &r.title);
        self.view.set_code_first(button(0).into());
        self.view.set_code_second(button(1).into());
        let code = self.app.code();
        if code == self.shown_code {
            return;
        }
        let link = code.as_ref().and_then(|code| code.link.as_ref());
        let wordy = code.as_ref().is_some_and(|code| code.wordy);
        let side = if wordy {
            self.metrics.code_small
        } else {
            self.metrics.code
        };
        let picture = link.and_then(|link| code::picture(&link.0, side));
        self.view.set_code_wordy(wordy);
        self.view.set_has_code(picture.is_some());
        self.view.set_code(picture.unwrap_or_default());
        let caption = code.as_ref().map_or("", |code| &code.caption);
        self.view.set_code_caption(caption.into());
        self.shown_code = code;
    }

    /// Keeps the rest of the touch in progress from the toolkit, and calls
    /// off what it had begun there.
    ///
    /// The toolkit is told that the finger left, and that it was lifted far
    /// from everything: the screen it was on may stay, hidden, and what had
    /// hold of the finger there would otherwise swallow the next touch.
    fn take_touch(&mut self) {
        self.swallow_touch = true;
        let window = self.view.window();
        window.dispatch_event(WindowEvent::PointerExited);
        window.dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(-10_000.0, -10_000.0),
            button: PointerEventButton::Left,
        });
        window.dispatch_event(WindowEvent::PointerExited);
        self.requests.borrow_mut().clear();
    }

    /// The screen went off with a finger on it. What it does from here on
    /// is not seen, so it ends now, as nothing.
    fn forget_touch(&mut self) {
        if self.gesture.start().is_none() {
            return;
        }
        self.gesture.up();
        self.take_touch();
        self.frost_wanted = false;
        self.frosted = None;
        self.pressing = None;
        if self.slide.take().is_some() {
            self.slide_ended();
        }
        if self.grip.take().is_some() {
            self.app.end_choosing(false);
        }
        if self.typing.take().is_some() {
            self.view.set_key_pressed(-1);
        }
        self.drop_song();
        self.end_sweep();
        self.let_go();
    }

    /// Takes hold of the panel if that is what the finger, now at `(x, y)`,
    /// is doing: going down from the top edge of a screen, or up on the
    /// panel. Returns true if it has.
    fn begin_pull(&mut self, x: f32, y: f32) -> bool {
        let Some((x0, y0)) = self.gesture.start() else {
            return false;
        };
        if self.hold.is_some() {
            // There is no screen to pull it over yet; in a moment there is.
            return false;
        }
        let (dx, dy) = (x - x0, y - y0);
        if dy.abs() < pull::SLOP || dy.abs() < gesture::STRAIGHTNESS * dx.abs() {
            return false;
        }
        let closing = matches!(self.app.page(), Page::Controls(_));
        if closing {
            if dy > 0.0 {
                return false;
            }
        } else if dy < 0.0 || y0 >= PULL_BAND || !self.app.may_pull() {
            return false;
        }
        self.take_touch();
        self.skip_slide = None;
        if !closing {
            let effect = self.app.open_controls();
            self.apply(effect);
            self.panel_undrawn = true;
        }
        let shown = self.pull.as_ref().map_or(1.0, pull::Pull::shown);
        let mut pull = pull::Pull::held(shown, y0, self.clock_ms.get());
        pull.moved(y, self.clock_ms.get());
        self.pull = Some(pull);
        true
    }

    /// The finger has let go of the panel, if it held it.
    fn let_go(&mut self) {
        let Some(pull) = &mut self.pull else {
            return;
        };
        if !pull.is_held() {
            return;
        }
        if pull.release(self.clock_ms.get()) == pull::Goes::Up {
            let effect = self.app.back();
            self.apply(effect);
        }
    }

    /// What a swipe asks for where it happened, or `None` if this swipe is
    /// not DACOS's to act on and the touch stays with the toolkit (a finger
    /// going up or down a list is scrolling it).
    ///
    /// `Some(None)` is a swipe that is claimed and does nothing: sideways
    /// where there is nothing to go back to, or to the left on a list. It is
    /// still not a tap.
    fn swipe_request(
        &self,
        swipe: gesture::Swipe,
        began: Option<(f32, f32)>,
    ) -> Option<Option<Request>> {
        use gesture::Swipe;
        let on_now_playing = matches!(self.app.page(), Page::NowPlaying);
        if matches!(self.app.page(), Page::Power(_)) {
            // Only its buttons mean anything.
            return Some(None);
        }
        if matches!(self.app.page(), Page::Controls(_)) {
            return match swipe {
                // Pulling the panel is `begin_pull`'s.
                Swipe::Up | Swipe::Down => None,
                // Sideways means nothing here; it is still not a tap.
                Swipe::Left | Swipe::Right => Some(None),
            };
        }
        let on_mini = began.is_some_and(|(_, y)| self.on_mini_player(y));
        match swipe {
            // On Now Playing sideways is through the queue, the way the
            // finger pushes the track off: left for the next one, right for
            // the one before. Down is the way out of it.
            Swipe::Left if on_now_playing => Some(Some(Request::SwipeNext)),
            Swipe::Right if on_now_playing => Some(Some(Request::SwipePrevious)),
            // The mini player is the same track, so the same goes for it.
            // Its left end is no way back: most swipes to the right begin
            // there (see [`BACK_EDGE`]), and here they are for the track.
            Swipe::Left if on_mini => Some(Some(Request::SwipeNext)),
            Swipe::Right if on_mini => Some(Some(Request::SwipePrevious)),
            Swipe::Right => {
                let on = began.filter(|&(x, _)| x >= BACK_EDGE);
                let on = on.and_then(|(_, y)| self.row_at(y));
                let song = on.map(|row| self.app.sideways(row, true));
                Some(match song {
                    // A song never goes back: that would be a surprise on
                    // the one that has nothing to be put into.
                    Some(Sideways::Nothing) => None,
                    _ => Some(Request::Back),
                })
            }
            Swipe::Left => Some(None),
            Swipe::Down if on_now_playing => Some(Some(Request::Back)),
            Swipe::Up if on_mini => Some(Some(Request::OpenNowPlaying)),
            Swipe::Up | Swipe::Down => None,
        }
    }

    /// Now Playing, or the mini player, was pushed to where there is no track.
    fn nudge(&mut self, left: bool) {
        let on_bar = self.view.get_screen() == 0;
        if self.transition.is_none() && self.pull.is_none() {
            self.transition = Some(Transition {
                motion: Motion::Nudge { left, on_bar },
                from: self.frame().to_vec(),
                start_ms: self.clock_ms.get(),
            });
            self.begins = true;
        }
    }

    /// The mini player is on screen, and a finger at that height is on it.
    fn on_mini_player(&self, y: f32) -> bool {
        matches!(self.app.page(), Page::List(_))
            && self.app.player_state().track.is_some()
            && !self.has_bar()
            && y >= HEIGHT as f32 - self.metrics.mini_h
    }

    /// Lets `elapsed_ms` pass: playback moves on, animations step, and the
    /// frame is redrawn if anything changed. Returns true if
    /// [`frame`](Self::frame) is different from before.
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.clock_ms
            .set(self.clock_ms.get() + u64::from(elapsed_ms));
        self.app.tick(elapsed_ms);
        if self.app.play_is_due() {
            self.command(Command::PlayPause);
        }
        let moved = self.app.moved();
        if moved == Effect::Popped {
            // What the finger was on is gone.
            self.forget_touch();
        }
        self.apply(moved);
        if self.gesture.start().is_some() {
            // A finger that rests is there too.
            self.app.touched();
        } else if self.app.screen_is_due_off() {
            self.command(Command::ToggleScreen);
        }
        if self.shelf.get_mut().collect() {
            self.sync_window(true);
        }
        self.take_in();
        self.sync_player();
        self.sync_seek(elapsed_ms);
        self.sync_scroll();
        self.sync_volume();
        self.sync_battery();
        self.sync_banner();
        self.sync_live();
        self.sync_typing();
        self.sync_pressing();
        self.sync_carry(elapsed_ms);
        self.sync_sweep(elapsed_ms);
        if self.hold.is_some() {
            self.began = false;
            self.shelf.get_mut().step();
            return false;
        }
        self.began = std::mem::take(&mut self.begins);

        let wanted = self.sync_dark();
        slint::platform::update_timers_and_animations();
        // A flick may have scrolled the list since the last frame.
        self.sync_window(false);
        self.look_ahead();
        let scene = &mut self.scene;
        // The panel is not seen on the first frame of its way down, only the
        // screen under it frosting over. It is drawn on the next.
        let unseen = std::mem::take(&mut self.panel_undrawn)
            && self.pull.as_ref().is_some_and(|pull| pull.shown() < 0.3);
        let drew = !unseen
            && wanted
            && self.window.draw_if_needed(|renderer| {
                renderer.render(scene.as_mut_slice(), WIDTH);
            });

        let now = self.clock_ms.get();
        let changed = match &self.transition {
            Some(t) if now - t.start_ms < t.motion.lasts_ms() => {
                let progress =
                    ease_out_cubic((now - t.start_ms) as f32 / t.motion.lasts_ms() as f32);
                let to: &[u16] = bytemuck::cast_slice(&self.scene);
                let fixed_rows = self.metrics.status_h as usize;
                let out = &mut self.out;
                match t.motion {
                    Motion::Push | Motion::Pop => slide(
                        out,
                        &t.from,
                        to,
                        WIDTH,
                        t.motion == Motion::Push,
                        progress,
                        fixed_rows,
                    ),
                    Motion::Rise | Motion::Fall => sheet(
                        out,
                        &t.from,
                        to,
                        WIDTH,
                        t.motion == Motion::Rise,
                        progress,
                        fixed_rows,
                    ),
                    Motion::Appear => dissolve(out, &t.from, to, progress),
                    Motion::Wake(rise) => {
                        let ground = self.song_ground.as_deref();
                        let ground = ground.map(|g| (g, self.metrics.song_texts));
                        wake(out, &t.from, to, WIDTH, rise, progress, fixed_rows, ground);
                    }
                    Motion::Cover { top, up } => {
                        let (bare, covered, shown) = match up {
                            true => (&t.from[..], to, progress),
                            false => (to, &t.from[..], 1.0 - progress),
                        };
                        cover(out, bare, covered, WIDTH, top, shown, fixed_rows);
                    }
                    Motion::NextTrack | Motion::PreviousTrack => pan(
                        out,
                        &t.from,
                        to,
                        WIDTH,
                        t.motion == Motion::NextTrack,
                        progress,
                        fixed_rows,
                    ),
                    Motion::Nudge { left, on_bar } => {
                        let top = match on_bar {
                            true => HEIGHT - self.metrics.mini_h as usize,
                            false => fixed_rows,
                        };
                        nudge(out, to, WIDTH, left, progress, top);
                    }
                    Motion::NextOnBar | Motion::PreviousOnBar => pan_foot(
                        out,
                        &t.from,
                        to,
                        WIDTH,
                        t.motion == Motion::NextOnBar,
                        progress,
                        HEIGHT - self.metrics.mini_h as usize,
                    ),
                }
                true
            }
            Some(_) => {
                // The transition is over: from here the scene is the frame.
                self.transition = None;
                true
            }
            None => self.draw_pull(drew),
        };
        if self.pull.is_none() && self.backdrop.is_some() && !self.app.controls_open() {
            // The panel is away: its pictures are half a megabyte.
            self.backdrop = None;
            self.view.set_panel_glass(slint::Image::default());
        }
        if self.view.get_screen() != POWER_SCREEN && self.view.get_power_glass().size().width > 0 {
            self.view.set_power_glass(slint::Image::default());
        }
        if self.shown_code.is_some() && self.view.get_screen() != CODE_SCREEN {
            self.shown_code = None;
            self.view.set_has_code(false);
            self.view.set_code(slint::Image::default());
        }
        if std::mem::take(&mut self.frost_wanted) && self.pull.is_none() {
            // A finger at the top edge may be about to pull the panel. Made
            // now, while nothing moves, the glass holds nothing up then.
            self.frosted = Some(glass::frost(bytemuck::cast_slice(&self.scene)));
        }
        if self.view.window().has_active_animations() {
            self.view.window().request_redraw();
        } else if !changed
            && self.transition.is_none()
            && self.pull.is_none()
            && self.gesture.start().is_none()
        {
            // Nothing moves and nobody touches: time to make ready what a
            // skip would show.
            self.shelf.get_mut().step();
        }
        changed
    }

    /// The frame is the song alone, on a screen that is otherwise off.
    pub fn shows_song(&self) -> bool {
        self.dark_song().is_some()
    }

    /// The song on a screen that is otherwise off, and whether its cover is
    /// still to come.
    pub fn dark_song(&self) -> Option<(TrackId, bool)> {
        match self.dark {
            Some(Dark::Song { track, bare }) => Some((track, bare)),
            _ => None,
        }
    }

    /// Whether the screen is to be drawn at all now. One that is off is drawn
    /// once: black, or with the song on it, and then not before the next
    /// song, whatever goes on underneath. That is what makes it cost nothing.
    /// Only the cable is worth a picture of its own: whoever puts it in looks
    /// whether it charges.
    fn sync_dark(&mut self) -> bool {
        if self.app.screen_on() {
            if self.dark.take().is_some() || self.view.get_song_stays() {
                self.view.set_song_stays(false);
                self.view.set_song_cover(slint::Image::default());
                self.view.set_song_ground(slint::Image::default());
            }
            self.song_wait = None;
            let wakes = |t: &Transition| matches!(t.motion, Motion::Wake(_));
            if !self.transition.as_ref().is_some_and(wakes) {
                self.song_ground = None;
            }
            return true;
        }
        let Some(track) = self.app.staying_song() else {
            let new = self.dark != Some(Dark::Black);
            self.view.set_song_stays(false);
            self.song_ground = None;
            self.dark = Some(Dark::Black);
            self.song_wait = None;
            return new;
        };
        let shown = self.dark_song().filter(|&(of, _)| of == track);
        let plugged = self.app.charge().is_some_and(|charge| charge.plugged);
        let cable = std::mem::replace(&mut self.dark_plugged, plugged) != plugged;
        match shown {
            Some((_, false)) => cable,
            Some((_, true)) => self.lay_song(track, true) || cable,
            None => self.lay_song(track, false),
        }
    }

    /// Gives the dark screen its song. A cover that takes long does not keep
    /// the song before it there: it is drawn without, and once more when the
    /// cover has come. `shown` is whether it is there without one. True if
    /// there is something to draw.
    fn lay_song(&mut self, track: TrackId, shown: bool) -> bool {
        let Some(np) = self.app.now_playing() else {
            return false;
        };
        if np.state.track != Some(track) {
            return false;
        }
        let now = self.clock_ms.get();
        let until = match self.song_wait {
            Some((of, until)) if of == track => until,
            _ => now + SONG_COVER_WAIT_MS,
        };
        self.song_wait = Some((track, until));
        let shelf = self.shelf.get_mut();
        let setting = shelf.setting(np.album_id);
        let bare = setting.is_none() && shelf.has_source();
        if bare && (shown || now < until) {
            return false;
        }
        let cover = setting.and_then(|s| s.cover.clone());
        self.dark = Some(Dark::Song { track, bare });
        self.song_wait = None;
        if shown && cover.is_none() {
            // It has none, and is there without it already.
            return false;
        }
        let palette = match cover.is_some() {
            true => shelf.palette(np.album_id),
            false => None,
        };
        let palette = palette.unwrap_or_else(|| art::palette(&[np.tint]));
        let colours = glass::colours(&palette);
        let ground = glass::picture(&colours);
        self.song_ground = Some(colours);
        let width = self.metrics.page_text_w;
        let [title, byline] = self.metrics.sizes.now;
        let now_title = fit::Style::new(title, 700);
        let now_byline = fit::Style::new(byline, 400);
        self.view
            .set_song_title(self.fit(&np.title, now_title, width));
        self.view
            .set_song_artist(self.fit(&np.artist, now_byline, width));
        self.view.set_song_tint(color(np.tint));
        self.view.set_song_ground(ground);
        self.view.set_song_has_cover(cover.is_some());
        self.view.set_song_cover(cover.unwrap_or_default());
        self.view.set_song_stays(true);
        true
    }

    /// Moves the panel on and writes its frame, if it is on its way or in
    /// hand. `drew` is whether the scene has changed. Returns true if the
    /// frame has.
    fn draw_pull(&mut self, drew: bool) -> bool {
        let (Some(pull), Some(backdrop)) = (&mut self.pull, &self.backdrop) else {
            self.pull = None;
            return drew;
        };
        let moved = pull.advance(self.clock_ms.get());
        if pull.is_over() || !self.app.screen_on() {
            self.pull = None;
            return true;
        }
        if !moved && !drew {
            return false;
        }
        let scene: &[u16] = bytemuck::cast_slice(&self.scene);
        // On its way up the panel has left the stack: the scene is the
        // screen under it, and the panel is a picture of itself.
        let (under, panel) = match &pull.leaving {
            Some(panel) => (scene, panel.as_slice()),
            None => (backdrop.under.as_slice(), scene),
        };
        glass_panel(
            &mut self.out,
            under,
            &backdrop.frost.bare,
            panel,
            WIDTH,
            pull.shown(),
            self.metrics.status_h as usize,
        );
        true
    }

    /// The panel begins to come down over the screen that is showing.
    fn lower_panel(&mut self) {
        let under: Vec<u16> = bytemuck::cast_slice(&self.scene).to_vec();
        let frosted = self.frosted.take();
        self.backdrop = Some(Backdrop {
            frost: frosted.unwrap_or_else(|| glass::frost(&under)),
            under,
            // Painted by `lay_cards`.
            cards: Vec::new(),
        });
        // It may still have been on its way up: it turns round there.
        let shown = self.pull.take().map_or(0.0, |pull| pull.shown());
        self.pull = Some(pull::Pull::down_from(shown, self.clock_ms.get()));
    }

    /// Paints the panel's glass with a card under the buttons and one under
    /// each bar, unless they are there already.
    fn lay_cards(&mut self) {
        let Some(backdrop) = &mut self.backdrop else {
            return;
        };
        let m = &self.metrics;
        let card = |x: f32, width: f32, y: f32, height: f32| glass::Card {
            x: x as usize,
            y: (m.status_h + y) as usize,
            width: width as usize,
            height: height as usize,
            radius: m.card_radius as usize,
        };
        let bar = |y: f32| glass::Card {
            radius: m.bar_radius as usize,
            ..card(m.bar_x, m.bar_w, y, m.bar_h)
        };
        let mut cards = vec![
            card(m.card_x, m.quick_w, m.quick_y, m.quick_h),
            bar(m.bright_y),
            bar(m.volume_y),
        ];
        // The buttons lie on the first card.
        for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let x = m.card_x + m.bubble_in + column * m.bubble_step;
            let y = m.quick_y + m.bubble_in + row * m.bubble_step;
            cards.push(glass::Card {
                radius: m.bubble_radius as usize,
                ..card(x, m.bubble, y, m.bubble)
            });
        }
        if backdrop.cards != cards {
            let picture = glass::picture(&backdrop.frost.paint(&cards));
            self.view.set_panel_glass(picture);
            backdrop.cards = cards;
        }
    }

    /// The screen as it is, through frosted glass, with the power menu's
    /// buttons on it.
    fn lay_power_glass(&self) {
        let m = &self.metrics;
        let card = |x: f32, y: f32, width: f32, height: f32, radius: f32| glass::Card {
            x: x as usize,
            y: (m.status_h + y) as usize,
            width: width as usize,
            height: height as usize,
            radius: radius as usize,
        };
        let [tile, cancel_w, cancel_h] = m.power_sizes;
        let [left, right, tile_y, cancel_x, cancel_y] = m.power_places;
        let mut cards = vec![
            card(left, tile_y, tile, tile, m.power_radius),
            card(right, tile_y, tile, tile, m.power_radius),
        ];
        let [x, y, w, h, below] = m.power_stock;
        let cancel_y = if self.view.get_power_stock() {
            cards.push(card(x, y, w, h, h / 2.0));
            below
        } else {
            cancel_y
        };
        cards.push(card(cancel_x, cancel_y, cancel_w, cancel_h, cancel_h / 2.0));
        let frost = glass::frost(bytemuck::cast_slice(&self.scene));
        self.view
            .set_power_glass(glass::picture(&frost.paint(&cards)));
    }

    /// The panel begins to go up, from wherever it is.
    fn raise_panel(&mut self) {
        let (shown, speed) = self
            .pull
            .take()
            .map_or((1.0, 0.0), |pull| (pull.shown(), pull.speed()));
        let panel = bytemuck::cast_slice(&self.scene).to_vec();
        self.pull = Some(pull::Pull::up_from(
            shown,
            speed,
            panel,
            self.clock_ms.get(),
        ));
        self.begins = true;
    }

    /// Has the screens drawn in the size of text and the accent colour that
    /// were chosen, if they are not yet.
    fn sync_look(&mut self) {
        let look = (self.app.text_size(), self.app.accent());
        let shown = std::mem::replace(&mut self.look, look);
        let theme = self.view.global::<Theme>();
        theme.set_battery_figure(self.app.battery_percentage());
        if shown.1 != look.1 {
            theme.set_accent(color(look.1.color()));
            self.view.set_search_glass(search_glass(look.1));
        }
        if shown.0 == look.0 {
            return;
        }
        let sizes = Sizes::of(look.0);
        theme.set_title_size(sizes.title);
        theme.set_nav_size(sizes.nav);
        theme.set_nav_title_w(sizes.nav_w);
        theme.set_small_size(sizes.small);
        theme.set_text_size(sizes.text);
        theme.set_mini_title_size(sizes.mini[0]);
        theme.set_mini_artist_size(sizes.mini[1]);
        theme.set_now_title_size(sizes.now[0]);
        theme.set_now_byline_size(sizes.now[1]);
        theme.set_title_y(sizes.lines[0]);
        theme.set_title_h(sizes.lines[1]);
        theme.set_subtitle_h(sizes.lines[2]);
        theme.set_heading_h(sizes.heading);
        self.metrics.sizes = sizes;
        // Its texts are to be measured again.
        self.shown_track = None;
        self.sync_page(true);
    }

    fn apply(&mut self, effect: Effect) {
        self.sync_look();
        if matches!(effect, Effect::Pushed | Effect::Popped) {
            self.end_sweep();
        }
        match effect {
            Effect::None => {}
            Effect::Changed => {
                if let Some(motion) = self.sync_about().filter(|_| self.app.screen_on()) {
                    self.transition = Some(Transition {
                        motion,
                        from: self.frame().to_vec(),
                        start_ms: self.clock_ms.get(),
                    });
                    self.begins = true;
                }
                self.sync_page(false);
                self.sync_player();
                self.sync_live();
                self.keep_focus_visible();
                self.sync_window(false);
            }
            Effect::Pushed | Effect::Popped => {
                if self.carry.is_some() {
                    self.drop_song();
                    self.swallow_touch = true;
                }
                let from = self.frame().to_vec();
                // It goes with the screen it was on.
                self.hide_banner(false);
                let left_at = -self.rows_view().viewport_y();
                // Now Playing is a sheet: it comes up over the list and goes
                // back down, however it was opened or closed. Every other
                // screen moves sideways.
                // The panel comes down over anything and goes back up, by
                // its own rules. A page opened from it moves sideways over
                // it, and back.
                let pushed = effect == Effect::Pushed;
                let lowers = pushed && matches!(self.app.page(), Page::Controls(_));
                let raises = !pushed && self.view.get_screen() == 2;
                if lowers {
                    self.lower_panel();
                } else if raises {
                    self.raise_panel();
                } else {
                    self.pull = None;
                }
                let power = matches!(self.app.page(), Page::Power(_));
                let motion = if power || self.view.get_screen() == POWER_SCREEN {
                    // It is no place to go to: it shows over what is there.
                    Motion::Appear
                } else if std::mem::replace(&mut self.setting_up, self.app.setting_up())
                    && !self.setting_up
                {
                    // Set up: Home shows through, as it does at every start.
                    Motion::Appear
                } else if matches!(self.app.page(), Page::Controls(_))
                    || self.view.get_screen() == 2
                {
                    if pushed { Motion::Push } else { Motion::Pop }
                } else if *self.app.page() == Page::NowPlaying {
                    Motion::Rise
                } else if self.view.get_screen() == 1 {
                    Motion::Fall
                } else if effect == Effect::Pushed {
                    Motion::Push
                } else {
                    Motion::Pop
                };
                let came_from = self.place;
                if pushed {
                    // It is left where it is, also if it was still coasting.
                    self.rows_view().set_viewport_y(-left_at);
                    self.scroll_stack.push((left_at, came_from));
                }
                // Usually one page back; more when the panel leads back to a
                // page further down.
                let mut back_to = None;
                while !pushed && self.scroll_stack.len() >= self.app.depth() {
                    back_to = self.scroll_stack.pop();
                }
                self.place = match (self.app.page(), back_to) {
                    (Page::Controls(_) | Page::Power(_) | Page::Code(_) | Page::Bands(_), _) => {
                        Place::Panel
                    }
                    (_, Some((_, place))) => place,
                    // The other list screen than the last one, so that the
                    // page now left stays as it is.
                    (Page::List(_), None) => self.other_list(),
                    (Page::NowPlaying | Page::Keyboard(_), None) => came_from,
                };
                // The queue under a page that was open may be in another order.
                let queue = self.on_queue();
                let reordered = queue && self.shown_queue != self.app.queue_version();
                if queue {
                    self.shown_queue = self.app.queue_version();
                }
                self.sync_page(true);
                self.sync_player();
                self.sync_live();
                // A new screen starts at the top; going back returns to where
                // the list was, not merely to its focused row.
                // A list of choices starts with the one that is taken in its
                // middle, and the queue with the song that is on at its top.
                let taken = self.app.page().list().map_or(0, |list| list.focus);
                let row_height = self.rows_view().row_height();
                let queue_top = self.row_top(taken);
                if let Some((visible, max_scroll)) = self.list_extent() {
                    let scroll = match back_to {
                        Some((scroll, _)) if !reordered => scroll,
                        _ if taken == 0 => 0.0,
                        _ if queue => queue_top,
                        _ => (taken as f32 + 0.5) * row_height - visible / 2.0,
                    };
                    self.rows_view()
                        .set_viewport_y(-scroll.clamp(0.0, max_scroll));
                }
                self.keep_focus_visible();
                self.sync_window(true);
                if !self.app.screen_on() {
                    self.pull = None;
                }
                let slides = self.app.screen_on() && self.pull.is_none();
                self.begins |= slides;
                self.transition = slides.then(|| Transition {
                    motion,
                    from,
                    start_ms: self.clock_ms.get(),
                });
            }
        }
    }

    /// The list screen for a page opened now: not the one that shows the
    /// nearest list below it, which is the one to come back to.
    fn other_list(&self) -> Place {
        let below = self.scroll_stack.iter().rev().map(|(_, place)| *place);
        match below.into_iter().find(|place| *place != Place::Panel) {
            Some(Place::First) => Place::Second,
            _ => Place::First,
        }
    }

    /// Gives the renderer the rows around what is on screen.
    ///
    /// The window is `WINDOW_ROWS` consecutive rows of the list, starting a
    /// few above the first one on screen. Row `r` of the list always sits in
    /// entry `r % WINDOW_ROWS` of the model, and tells the renderer where it
    /// goes by its `index`. So when the list scrolls by a row, exactly one
    /// entry is rewritten (the row that came into the window takes the place
    /// of the one that left) and every row on screen is left alone: no text
    /// is laid out again, and nothing is redrawn that did not move.
    /// Rewriting them all, as the first version did, cost a frame of 18 ms
    /// on the player each time the window moved.
    ///
    /// `refresh` is for when the contents may have changed under the same
    /// window (a new page, or a different track playing).
    fn sync_window(&mut self, refresh: bool) {
        let Page::List(list) = self.app.page() else {
            return;
        };
        let total = list.rows.len();
        let len = total.min(WINDOW_ROWS);
        let row_height = self.rows_view().row_height().max(1.0);
        let scroll = (-self.rows_view().viewport_y()).max(0.0);
        // Headings are lower than the rows, so this may be a row or two too
        // few, which the margin has room for.
        let first_visible = ((scroll / row_height) as usize).min(total.saturating_sub(1));
        let first = first_visible.saturating_sub(WINDOW_MARGIN).min(total - len);
        let window = &self.windows[self.place as usize];
        if !refresh && first == window.first && window.rows.row_count() == len {
            return;
        }

        let state = self.app.player_state();
        let carried = self.app.carried();
        let (view, fitter, metrics) = (&self.view, &self.fitter, &self.metrics);
        let (shelf, pictures) = (&self.shelf, &self.pictures);
        let sizes = &metrics.sizes;
        let row_heading = fit::Style::new(sizes.small, 600);
        let row_small = fit::Style::new(sizes.small, 400);
        let entry = |r: usize| {
            let row = &list.rows[r];
            let has_art = row.tint.is_some();
            let cover = row.cover.and_then(|album| shelf.borrow_mut().thumb(album));
            let cover = cover.map(|c| c.image).or_else(|| {
                let picture = row.picture.as_ref()?;
                Some(pictures.borrow_mut().get(picture))
            });
            let playing = match row.place() {
                Some(at) => at == state.queue_index,
                None => row.track.is_some() && row.track == state.track,
            };
            let full = metrics.row_text_w[usize::from(has_art)][usize::from(row.chevron)];
            let cut = |text: &str, style, width| {
                fitter.fit(text, style, width, |t, s| measure(view, t, s))
            };
            // A value or a switch at the right end takes room from the
            // title. A long value (a device's name) is the one that is cut,
            // down to two fifths of the row.
            let gap = metrics.trail_gap;
            let mut value = slint::SharedString::default();
            let trail = if row.switch.is_some() {
                metrics.switch_w + gap
            } else if row.mark.is_some() {
                metrics.mark_w + gap
            } else if row.handle {
                metrics.handle_w + gap
            } else if row.badge {
                metrics.badge_w + gap
            } else if row.value.is_empty() {
                0.0
            } else {
                let heading = row.tone == Tone::Heading;
                let style = if heading {
                    row_heading
                } else {
                    sizes.row_title()
                };
                let title_w = measure(view, &row.title, style).ceil();
                let room = (full - title_w - gap).max(full * 0.4);
                value = cut(&row.value, row_small, room);
                measure(view, &value, row_small).ceil().min(room) + gap
            };
            let width = full - trail;
            // The playing row is drawn heavier, so wider, unless it has the
            // focus bar; measured heavy either way, it fits both.
            let title_style = if row.tone == Tone::Text {
                fit::Style::new(sizes.text, 400)
            } else if row.tone == Tone::Heading {
                row_heading
            } else if playing {
                fit::Style::new(sizes.title, 600)
            } else {
                sizes.row_title()
            };
            RowData {
                index: r as i32,
                raised: r as f32 * row_height - row_top(list, sizes, r),
                title: cut(&row.title, title_style, width),
                subtitle: cut(&row.subtitle, row_small, width),
                title_rtl: fit::reads_rtl(&row.title),
                subtitle_rtl: fit::reads_rtl(&row.subtitle),
                chevron: row.chevron,
                has_art,
                dot: row.dot,
                art: color(row.tint.unwrap_or([0, 0, 0])),
                has_cover: cover.is_some(),
                cover: cover.unwrap_or_default(),
                playing,
                value,
                tone: match row.tone {
                    Tone::Normal => 0,
                    Tone::Action => 1,
                    Tone::Danger => 2,
                    Tone::Good => 3,
                    Tone::Bad => 4,
                    Tone::Muted => 5,
                    Tone::Text => 6,
                    Tone::Heading => 7,
                },
                badge: row.badge,
                progress: row.progress.map_or(-1, i32::from),
                slides: row.slider.is_some(),
                slider: row
                    .slider
                    .map_or(0.0, |b| f32::from(b.at()) / f32::from(Balance::END)),
                toggle: toggle_code(row.switch),
                handle: row.handle,
                lifted: carried == Some(r),
                mark: row.mark.map_or(0, |marked| 1 + i32::from(marked)),
                trail,
            }
        };
        // Rows that are there are given new contents rather than thrown away
        // and made again, which costs the toolkit far more. Entries that
        // still hold the right row compare equal and are not touched at all,
        // so their items stay alive under a scrolling finger.
        while window.rows.row_count() > len {
            window.rows.remove(window.rows.row_count() - 1);
        }
        let there = window.rows.row_count();
        let mut new: Vec<RowData> = Vec::new();
        for slot in 0..len {
            // The one row of the window that belongs in this slot.
            let row = entry(first + (slot + len - first % len) % len);
            if slot >= there {
                new.push(row);
            } else if window.rows.row_data(slot).as_ref() != Some(&row) {
                window.rows.set_row_data(slot, row);
                self.window_writes += 1;
            }
        }
        self.window_writes += new.len() as u64;
        window.rows.extend(new);
        self.windows[self.place as usize].first = first;
    }

    /// Pushes the current page into the Slint properties.
    fn sync_page(&mut self, rebuild_rows: bool) {
        self.view.set_screen_on(self.app.screen_on());
        self.sync_about();
        let (text, row) = self.app.bar().unwrap_or_default();
        if self.view.get_bar_text() != text {
            self.view.set_bar_text(text.into());
        }
        self.view.set_bar_row(row as i32);
        self.view.set_has_ad(self.app.has_ad());
        match self.app.page() {
            Page::NowPlaying => self.view.set_screen(1),
            Page::Keyboard(_) => self.sync_keyboard(),
            Page::Bands(_) => {
                self.place = Place::Panel;
                self.sync_bands();
            }
            Page::Code(list) => {
                let list = list.clone();
                self.place = Place::Panel;
                self.sync_code(&list);
            }
            Page::Power(menu) => {
                if self.view.get_screen() != POWER_SCREEN {
                    self.view.set_power_stock(menu.rows.len() > 3);
                    self.lay_power_glass();
                    self.view.set_screen(POWER_SCREEN);
                }
            }
            Page::Controls(list) => {
                self.view.set_screen(2);
                self.view.set_brightness(i32::from(self.app.brightness()));
                let code = |row: usize| toggle_code(list.rows.get(row).and_then(|r| r.switch));
                self.view.set_bt_power(code(0));
                self.view.set_wifi_power(code(2));
                self.lay_cards();
            }
            Page::List(list) => {
                self.view.set_screen(0);
                self.view.set_second_list(self.place == Place::Second);
                self.view.set_can_search(!self.app.setting_up());
                let (style, width) = if list.large_title {
                    (LARGE_TITLE, self.metrics.page_text_w)
                } else {
                    let sizes = &self.metrics.sizes;
                    (fit::Style::new(sizes.nav, 600), sizes.nav_w)
                };
                self.rows_view().set_header(
                    self.fit(&list.title, style, width),
                    fit::reads_rtl(&list.title),
                    list.large_title,
                    self.app.can_go_back(),
                );
            }
        }
        // The rows, which a list screen and the panel have alike.
        if let Some(list) = self.app.page().list() {
            let height = row_height(list, &self.metrics.sizes);
            self.rows_view().set_row_height(height);
            self.rows_view().set_row_count(list.rows.len() as i32);
            let raised = list.rows.len() as f32 * height - self.row_top(list.rows.len());
            self.rows_view().set_raised(raised);
            let focus = if self.show_focus {
                list.focus as i32
            } else {
                -1
            };
            self.rows_view().set_focus(focus);
            if rebuild_rows {
                self.sync_window(true);
            }
        }
    }

    /// Gives Now Playing its cover and its ground, and sees to it that the
    /// ones it may need next are on their way.
    ///
    /// They are twice a frame's work for the player, so they are never made
    /// while the screen moves. Usually they are ready. If not, everything is
    /// held as it is, for [`HOLD_MS`] at the most, until they are; after that
    /// the album's colour stands in, and gives way when the screen is still.
    fn sync_setting(&mut self, album: AlbumId, tint: Tint) {
        let open = self.view.get_screen() == 1;
        let now = self.clock_ms.get();
        let shelf = self.shelf.get_mut();
        if !shelf.has_source() {
            let wanted = open.then_some((album, false));
            if wanted != self.shown_setting {
                self.shown_setting = wanted;
                let (ground, bare) = if open {
                    self.stand_in(tint)
                } else {
                    Default::default()
                };
                self.view.set_now_glow(ground);
                self.view.set_now_bare(bare);
            }
            return;
        }
        // The neighbours only once this one is ready and looked at.
        let ahead = shelf.setting(album).is_some() && (open || self.app.controls_open());
        let next = if ahead {
            self.app.neighbours()
        } else {
            [None, None]
        };
        shelf.expect(std::iter::once((album, tint)).chain(next.into_iter().flatten()));

        let shown = self.shown_setting;
        if let Some(setting) = shelf.setting(album) {
            if shown != Some((album, true)) {
                self.view.set_now_has_cover(setting.cover.is_some());
                self.view
                    .set_now_cover(setting.cover.clone().unwrap_or_default());
                self.view.set_now_glow(setting.ground.clone());
                self.view.set_now_bare(setting.bare.clone());
                self.shown_setting = Some((album, true));
            }
        } else if open && shown.is_none_or(|(of, _)| of != album) {
            let may_wait = self.app.screen_on() && self.pull.is_none();
            let hold = self.hold.unwrap_or(Hold {
                since_ms: now,
                until_ms: now + HOLD_MS,
            });
            if may_wait && now < hold.until_ms {
                self.hold = Some(hold);
                return;
            }
            let (ground, bare) = self.stand_in(tint);
            self.view.set_now_has_cover(false);
            self.view.set_now_cover(slint::Image::default());
            self.view.set_now_glow(ground);
            self.view.set_now_bare(bare);
            self.shown_setting = Some((album, false));
        }
        if let Some(hold) = self.hold.take()
            && let Some(t) = &mut self.transition
        {
            // The motion that waited begins now, and one that was under way
            // goes on from where it was.
            t.start_ms = if t.start_ms >= hold.since_ms {
                now
            } else {
                t.start_ms + (now - hold.since_ms)
            };
        }
    }

    /// Now Playing's ground in the album's colour, all made at once, and what
    /// of it lies under the play mode's block.
    fn stand_in(&self, tint: Tint) -> (slint::Image, slint::Image) {
        let theme = self.view.global::<Theme>();
        let mut ground = glass::glow(tint, art_place(&theme));
        let blocks = glass_blocks(&theme);
        let bare = glass::part(&ground, &blocks[2]);
        glass::lay(&blocks, &mut ground);
        (glass::picture(&ground), bare)
    }

    /// Pushes playback state into the Slint properties. Values are rounded to
    /// what is visible (whole seconds, whole pixels) so nothing is redrawn
    /// more often than it changes on screen.
    fn sync_player(&mut self) {
        let Some(np) = self.app.now_playing() else {
            self.view.set_has_track(false);
            self.view.set_playing(false);
            self.hold = None;
            if self.shown_at.take().is_some() {
                self.sync_window(true);
            }
            return;
        };
        let state = &np.state;
        let at = state.track.map(|track| (track, state.queue_index));
        if at != self.shown_at {
            // Another track. If a swipe asked for it, what is on the panel
            // now (the old track's screen, not yet redrawn) slides off the
            // way the finger went and this one follows it: all of Now
            // Playing, or on a list the mini player, unless the list itself
            // is on its way.
            let now = self.clock_ms.get();
            let waiting = self.skip_slide.take().filter(|skip| now <= skip.until_ms);
            let moving = self.transition.as_ref().map(|t| t.motion);
            let list_rests = self.pull.is_none() && moving.is_none_or(Motion::is_on_bar);
            let motion = waiting.and_then(|skip| match (self.view.get_screen(), skip.next) {
                (1, true) => Some(Motion::NextTrack),
                (1, false) => Some(Motion::PreviousTrack),
                (0, true) if list_rests => Some(Motion::NextOnBar),
                (0, false) if list_rests => Some(Motion::PreviousOnBar),
                _ => None,
            });
            if let Some(motion) = motion
                && self.shown_at.is_some()
                && self.app.screen_on()
            {
                self.transition = Some(Transition {
                    motion,
                    from: self.frame().to_vec(),
                    start_ms: now,
                });
                self.begins = true;
            }
            self.shown_at = at;
            // The list marks the one that plays.
            self.sync_window(true);
        }
        self.view.set_has_track(true);
        self.view.set_playing(state.playing);
        let shelf = self.shelf.get_mut();
        let thumb = shelf.thumb(np.album_id);
        // With a cover, the mini player's glass takes its colour.
        self.view
            .set_track_tint(color(thumb.as_ref().map_or(np.tint, |t| t.tint)));
        self.view.set_mini_has_cover(thumb.is_some());
        self.view
            .set_mini_cover(thumb.map(|t| t.image).unwrap_or_default());
        self.sync_setting(np.album_id, np.tint);
        // From a mix, the header says why the track is there; otherwise where
        // it is in the queue.
        let header = if np.reason.is_empty() {
            format!("{} of {}", state.queue_index + 1, state.queue_len)
        } else {
            np.reason.clone()
        };
        // This runs every frame; the texts are only worked out again when
        // they are different ones.
        let now = self.clock_ms.get();
        if self.mode_until.is_some_and(|until| now >= until) {
            self.mode_until = None;
        }
        self.view.set_liked(np.liked);
        self.view.set_bit_perfect(state.bit_perfect);
        self.view
            .set_equalized(self.app.is_equalized() && state.track.is_some());
        self.view.set_play_mode(match state.mode {
            PlayMode::InOrder => 0,
            PlayMode::Shuffle => 1,
            PlayMode::Loop => 2,
            PlayMode::LoopOne => 3,
        });
        let mode = self.mode_until.map(|_| state.mode.name());
        let said = mode.unwrap_or_default().to_string();
        let texts = [&np.title, &np.artist, &np.album, &header, &said];
        let same = self
            .shown_track
            .as_ref()
            .is_some_and(|shown| shown.iter().eq(texts));
        if !same {
            let sizes = self.metrics.sizes;
            let (mini, page, nav) = (
                self.metrics.mini_text_w,
                self.metrics.now_text_w,
                self.metrics.nav_text_w,
            );
            // For a moment after the mode was changed, its name.
            let artist = mode.unwrap_or(&np.artist);
            let byline =
                mode.map_or_else(|| format!("{} — {}", np.artist, np.album), str::to_string);
            if self.shown_track.as_ref().is_none_or(|s| s[0] != np.title) {
                // A name that fits stands still, one that does not is given
                // whole and scrolls.
                let titles = [
                    (fit::Style::new(sizes.mini[0], 600), mini),
                    (fit::Style::new(sizes.now[0], 700), page),
                ];
                self.title_runs = titles.map(|(style, room)| {
                    let width = measure(&self.view, &np.title, style).ceil();
                    if width > room {
                        width + self.metrics.scroll_gap
                    } else {
                        0.0
                    }
                });
                self.view.set_track_title_run(self.title_runs[0]);
                self.view.set_now_title_run(self.title_runs[1]);
                self.view.set_track_title(np.title.as_str().into());
                self.view.set_now_title(np.title.as_str().into());
                self.scroll_from = now;
            }
            self.view
                .set_track_artist(self.fit(artist, fit::Style::new(sizes.mini[1], 400), mini));
            self.view
                .set_now_byline(self.fit(&byline, fit::Style::new(sizes.now[1], 400), page));
            self.view.set_queue_text(self.fit(&header, NOW_HEADER, nav));
            self.view.set_track_title_rtl(fit::reads_rtl(&np.title));
            self.view.set_track_artist_rtl(fit::reads_rtl(artist));
            self.view.set_now_byline_rtl(fit::reads_rtl(&byline));
            self.shown_track = Some(texts.map(String::clone));
        }

        let place = self.app.choosing().unwrap_or(state.position_ms);
        self.view.set_elapsed(clock_text(place).into());
        let left = state.duration_ms.saturating_sub(place);
        self.view
            .set_remaining(format!("-{}", clock_text(left)).into());
    }

    /// Moves a name that is too long for its place on by a pixel when one is
    /// due. Nothing is redrawn between two pixels, nor while it rests.
    fn sync_scroll(&mut self) {
        let now = self.clock_ms.get();
        let on_now_playing = self.view.get_screen() == 1;
        let run = self.title_runs[usize::from(on_now_playing)] as u64;
        let moving = self.transition.is_some()
            || self.hold.is_some()
            || self.pull.is_some()
            || self.bar_end.is_some();
        let seen = self.app.screen_on() && self.view.get_screen() != 2;
        let gone = now - self.scroll_from;
        let at_rest = gone < SCROLL_REST_MS;
        let shift = if run == 0 || moving || !seen || (at_rest && !self.view.get_playing()) {
            // It stays at its beginning, or begins again when all is still.
            // Paused, it finishes its round first.
            self.scroll_from = now;
            0
        } else {
            let pixels = gone.saturating_sub(SCROLL_REST_MS) / SCROLL_PIXEL_MS;
            if pixels >= run {
                self.scroll_from = now;
                0
            } else {
                pixels
            }
        };
        self.view.set_title_shift(shift as f32);
    }

    /// Keeps the volume bar's level right, and takes the bar away when its
    /// time is up.
    ///
    /// The level is read from the player every frame, not set when the key
    /// is pressed: the real player turns the volume on its own thread, a
    /// moment after it is asked. If the volume changes while the bar is not
    /// showing (nothing does that today), the bar comes up for it.
    fn sync_volume(&mut self) {
        let mut volume = self.app.player_state().volume.min(100);
        if let Some((asked, until)) = self.volume_asked {
            let held = self.slide.is_some_and(|slide| slide.bar == Bar::Volume);
            if held || (volume != asked && self.clock_ms.get() < until) {
                volume = asked;
            } else {
                self.volume_asked = None;
            }
        }
        if self.shown_volume != Some(volume) {
            let changed = self.shown_volume.is_some();
            self.shown_volume = Some(volume);
            self.view.set_volume(i32::from(volume));
            if changed && self.app.screen_on() {
                self.show_volume();
            }
        }
        if self
            .volume_until
            .is_some_and(|until| self.clock_ms.get() >= until)
        {
            self.volume_until = None;
            self.view.set_volume_visible(false);
        }
    }

    /// Gives the status bar, and the page on screen if it shows them, the
    /// Bluetooth state and the time when they have changed. They change on
    /// their own (the radio comes on, a minute goes by), so this is looked at
    /// every frame.
    fn sync_live(&mut self) {
        let version = Some(self.app.live_version());
        if self.shown_bluetooth == version {
            return;
        }
        self.shown_bluetooth = version;
        if let Some(clock) = self.app.clock() {
            let time = clock.short(self.app.hours()).unwrap_or_default();
            self.view.set_clock(time.into());
        }
        self.view.set_wifi_status(match self.app.wifi() {
            Some(wifi) if wifi.connected().is_some() => 2,
            Some(wifi) if matches!(wifi.power, Power::TurningOn | Power::On) => 1,
            _ => 0,
        });
        let state = self.app.bluetooth();
        self.view
            .set_bt_status(match (state.power, state.connected()) {
                (Power::On, Some(_)) => 2,
                (Power::TurningOn | Power::On, None) => 1,
                _ => 0,
            });

        // A page made of the radio's state has new rows: perhaps more or
        // fewer, perhaps of another height. The list stays where it was
        // scrolled to, as far as it still reaches.
        let home = self.app.depth() == 1;
        if home {
            // Only the mark on Settings can have changed.
            self.sync_window(true);
        } else if self.app.page().list().is_some_and(|list| list.is_live()) {
            self.sync_page(true);
            if let Some((_, max_scroll)) = self.list_extent() {
                let mut scroll = -self.rows_view().viewport_y();
                let version = self.app.queue_version();
                if self.on_queue() && std::mem::replace(&mut self.shown_queue, version) != version {
                    // Another order: from the song that is on, as when it
                    // was opened.
                    let on = self.app.page().list().map_or(0, |list| list.focus);
                    scroll = self.row_top(on);
                }
                self.rows_view()
                    .set_viewport_y(-scroll.clamp(0.0, max_scroll));
            }
            self.keep_focus_visible();
            self.sync_window(true);
        }
    }

    /// `text` as it should be given to the toolkit for a box `width` wide:
    /// unchanged unless it has right-to-left letters and is too long, in
    /// which case its end is replaced by "…". See `fit.rs`.
    fn fit(&self, text: &str, style: fit::Style, width: f32) -> slint::SharedString {
        self.fitter
            .fit(text, style, width, |t, s| measure(&self.view, t, s))
    }

    /// What a list row's title is cut to, for a row with art and no chevron
    /// (a row of Songs). For tests.
    pub fn fitted_row_title(&self, title: &str) -> String {
        self.fit(title, self.metrics.sizes.row_title(), self.row_title_box())
            .to_string()
    }

    /// The width `text` takes as a list row's title, in pixels. For tests.
    pub fn row_title_width(&self, text: &str) -> f32 {
        measure(&self.view, text, self.metrics.sizes.row_title())
    }

    /// The titles of the rows held now that are too long for their rows. For
    /// tests: a name of DACOS's own is to fit with every size of text.
    pub fn titles_cut(&self) -> Vec<String> {
        let window = &self.windows[self.place as usize];
        let rows = window.rows.iter().filter(|row| {
            let full = self.metrics.row_text_w[usize::from(row.has_art)][usize::from(row.chevron)];
            self.row_title_width(&row.title) > full - row.trail
        });
        rows.map(|row| row.title.to_string()).collect()
    }

    /// The width of the box the title of a row of Songs is drawn in. For tests.
    pub fn row_title_box(&self) -> f32 {
        self.metrics.row_text_w[1][0]
    }

    /// How many times a text has been measured to see whether it fits. A
    /// text is measured the first time it is shown, not on every frame. For
    /// tests and tuning.
    pub fn text_measurements(&self) -> u64 {
        self.fitter.measured()
    }

    /// Where a row of the list on screen begins, from the top of the first.
    fn row_top(&self, row: usize) -> f32 {
        let list = self.app.page().list();
        list.map_or(0.0, |list| row_top(list, &self.metrics.sizes, row))
    }

    /// The row of the list on screen that is `y` under the top of the first;
    /// past the end, as if there were more.
    fn row_under(&self, y: f32) -> Option<usize> {
        let list = self.app.page().list()?;
        let height = row_height(list, &self.metrics.sizes);
        let mut row = (y.max(0.0) / height) as usize;
        while self.row_top(row + 1) <= y {
            row += 1;
        }
        Some(row)
    }

    /// The queue is on screen.
    fn on_queue(&self) -> bool {
        self.app.page().list().is_some_and(ListPage::is_queue)
    }

    /// A button lies over the end of the list, in the mini player's place.
    fn has_bar(&self) -> bool {
        !self.view.get_bar_text().is_empty()
    }

    /// Tells the app how far down its list can be seen.
    fn look_ahead(&mut self) {
        if let Some((visible, _)) = self.list_extent() {
            let end = visible - self.rows_view().viewport_y();
            let row = self.row_under(end.max(0.0));
            self.app.saw(row.unwrap_or(0));
        }
    }

    /// The height of the list's visible part and how far it can scroll, for
    /// the page on screen. `None` on a page that is not a list.
    fn list_extent(&self) -> Option<(f32, f32)> {
        let Page::List(list) = self.app.page() else {
            return None;
        };
        let m = &self.metrics;
        let above = if list.large_title {
            m.large_title_h
        } else {
            m.nav_h
        };
        let mini = self.app.player_state().track.is_some() || self.has_bar();
        let below = if mini { m.mini_h } else { 0.0 };
        let visible = HEIGHT as f32 - m.status_h - above - below;
        let content = self.row_top(list.rows.len());
        Some((visible, (content - visible).max(0.0)))
    }

    /// Scrolls the list just enough to show the focused row.
    fn keep_focus_visible(&mut self) {
        if !self.show_focus {
            return;
        }
        let Some(list) = self.app.page().list() else {
            return;
        };
        let Some((visible, max_scroll)) = self.list_extent() else {
            return;
        };
        let top = self.row_top(list.focus);
        let bottom = self.row_top(list.focus + 1);
        let mut scroll = -self.rows_view().viewport_y();
        if list.text {
            // Nothing is chosen there: the buttons move the text.
            scroll = top;
        } else if top < scroll {
            scroll = top;
        } else if bottom > scroll + visible {
            scroll = bottom - visible;
        }
        self.rows_view()
            .set_viewport_y(-scroll.clamp(0.0, max_scroll));
    }
}

/// How high the rows of a list are.
fn row_height(list: &ListPage, sizes: &Sizes) -> f32 {
    if list.text {
        sizes.row_text
    } else if list.rows.iter().any(|r| !r.subtitle.is_empty()) {
        sizes.row_two_line
    } else {
        sizes.row
    }
}

/// Where a row of a list begins, from the top of the first. Its headings are
/// lower than the rows are.
fn row_top(list: &ListPage, sizes: &Sizes, row: usize) -> f32 {
    let height = row_height(list, sizes);
    // Only the queue has headings.
    let over = if list.is_queue() { row } else { 0 };
    let over = list.rows.iter().take(over);
    let headings = over.filter(|row| row.tone == Tone::Heading).count();
    row as f32 * height - headings as f32 * (height - sizes.heading)
}

/// The magnifying glass beside Home's title, 18 pixels across, in the accent
/// colour.
fn search_glass(accent: Accent) -> Image {
    let [r, g, b] = accent.color();
    const SIDE: u32 = 18;
    /// The ring's middle and radius, and half of the line's thickness.
    const MIDDLE: f32 = 7.5;
    const RADIUS: f32 = 6.0;
    const HALF: f32 = 1.0;
    /// The handle, down and to the right.
    const HANDLE: (f32, f32) = (12.0, 16.5);

    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(SIDE, SIDE);
    for (i, pixel) in (0..).zip(pixels.make_mut_slice()) {
        let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
        let ring = ((x - MIDDLE).hypot(y - MIDDLE) - RADIUS).abs();
        let along = ((x + y) / 2.0).clamp(HANDLE.0, HANDLE.1);
        let handle = (x - along).hypot(y - along);
        let cover = (HALF + 0.5 - ring.min(handle)).clamp(0.0, 1.0);
        *pixel = Rgba8Pixel {
            r,
            g,
            b,
            a: (cover * 255.0).round() as u8,
        };
    }
    Image::from_rgba8(pixels)
}

/// Where the art lies on Now Playing: its left, its top on the panel and its
/// size.
fn art_place(theme: &Theme) -> (i32, i32, i32) {
    (
        theme.get_now_art_x() as i32,
        (theme.get_status_h() + theme.get_now_art_y()) as i32,
        theme.get_now_art() as i32,
    )
}

/// Now Playing's blocks of glass: the two that skip and the play mode's.
/// Whatever picture lies behind that screen has them painted in, so that they
/// are free of colour bands (see [`glass::Card`]).
fn glass_blocks(theme: &Theme) -> [glass::Card; 3] {
    let (left, size) = (theme.get_margin(), theme.get_now_block());
    let right = WIDTH as f32 - left - size;
    let block = |x: f32, y: f32, height: f32, radius: f32| glass::Card {
        x: x as usize,
        y: (theme.get_status_h() + y) as usize,
        width: size as usize,
        height: height as usize,
        radius: radius as usize,
    };
    let (y, radius) = (theme.get_now_blocks_y(), theme.get_now_block_radius());
    [
        block(left, y, size, radius),
        block(right, y, size, radius),
        block(
            right,
            theme.get_now_mode_y(),
            theme.get_now_mode_h(),
            theme.get_now_mode_radius(),
        ),
    ]
}

/// A switch, as the Slint side takes it; 0 is a row that is not one.
fn toggle_code(switch: Option<Switch>) -> i32 {
    match switch {
        None => 0,
        Some(Switch::Off) => 1,
        Some(Switch::On) => 2,
    }
}

fn color(tint: Tint) -> Color {
    Color::from_rgb_u8(tint[0], tint[1], tint[2])
}

/// `m:ss`.
fn clock_text(ms: u32) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Expands an RGB565 pixel to 8 bits per channel, replicating the high bits
/// into the low ones so that white stays white.
pub fn rgb565_to_rgb888(pixel: u16) -> [u8; 3] {
    let r = ((pixel >> 11) & 0x1f) as u8;
    let g = ((pixel >> 5) & 0x3f) as u8;
    let b = (pixel & 0x1f) as u8;
    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_text_formats_minutes_and_seconds() {
        assert_eq!(clock_text(0), "0:00");
        assert_eq!(clock_text(59_999), "0:59");
        assert_eq!(clock_text(61_000), "1:01");
        assert_eq!(clock_text(600_000), "10:00");
    }

    #[test]
    fn rgb565_expands_to_full_range() {
        assert_eq!(rgb565_to_rgb888(0x0000), [0, 0, 0]);
        assert_eq!(rgb565_to_rgb888(0xffff), [255, 255, 255]);
        assert_eq!(rgb565_to_rgb888(0xf800), [255, 0, 0]);
        assert_eq!(rgb565_to_rgb888(0x07e0), [0, 255, 0]);
        assert_eq!(rgb565_to_rgb888(0x001f), [0, 0, 255]);
    }
}
