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

pub mod boot;
mod compositor;

mod fit;
mod gesture;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dacos_ui_model::bluetooth::{self, Link, Power};
use dacos_ui_model::catalog::{Tint, TrackId};
use dacos_ui_model::{App, Button, Command, Effect, Page, Press, input};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{Color, ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, VecModel};

pub use boot::Boot;
pub use compositor::{curtain, dissolve, ease_out_cubic, pan, sheet, slide};

slint::include_modules!();

/// Panel width in pixels.
pub const WIDTH: usize = 240;
/// Panel height in pixels.
pub const HEIGHT: usize = 320;

/// Length of a push or pop transition.
pub const TRANSITION_MS: u64 = 320;

/// How long the volume bar stays after the last press of a volume key.
pub const VOLUME_BAR_MS: u64 = 1500;

/// How long after a swipe on Now Playing a change of track still counts as
/// that swipe's, and slides in. The simulator's player changes track at
/// once; the real one is another thread, and says so a little later. A swipe
/// that changes nothing (the last track of the queue, or a track started
/// again) is forgotten after this, so that the next track coming by itself
/// does not slide.
pub const SKIP_SLIDE_WAIT_MS: u64 = 1000;

/// A downward swipe that begins this close to the top of the screen pulls
/// the panel down: the status bar and a little under it, 4 mm on the panel.
pub const PULL_BAND: f32 = 32.0;

const ROW_HEIGHT: f32 = 44.0;
const ROW_HEIGHT_TWO_LINE: f32 = 54.0;

/// How many rows of a list the renderer holds at a time. A list of any
/// length costs the same to draw; the window follows the scroll position.
///
/// Every row held costs time on every frame, on screen or not: the renderer
/// walks them all to find what changed. On the player 48 rows made a list
/// step 12.7 ms; 16 is what the screen shows (at most 9) plus a margin.
const WINDOW_ROWS: usize = 16;
/// Rows kept ready above the first one on screen.
const WINDOW_MARGIN: usize = 3;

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

/// Things the Slint side asks for (taps on rows and controls).
#[derive(Debug, Clone, Copy)]
enum Request {
    Row(usize),
    Back,
    OpenNowPlaying,
    Toggle,
    Next,
    Previous,
    /// The same two, asked for by a swipe on Now Playing: the screen slides
    /// the way the finger went.
    SwipeNext,
    SwipePrevious,
    OpenControls,
    ToggleBluetooth,
    Device(usize),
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
    /// The panel comes down from the top, over whatever was showing.
    Drop,
    /// The panel goes back up.
    Lift,
    /// The screen shows through whatever the panel held before the
    /// interface: the end of the start-up film.
    Appear,
    /// Now Playing goes off to the left and the next track's follows it in
    /// from the right.
    NextTrack,
    /// Now Playing goes off to the right and the previous track's follows
    /// it in from the left.
    PreviousTrack,
}

/// A swipe on Now Playing has asked for another track, and the screen is to
/// slide when the player says it has changed.
#[derive(Debug, Clone, Copy)]
struct SkipSlide {
    motion: Motion,
    /// On the interface's clock; see [`SKIP_SLIDE_WAIT_MS`].
    until_ms: u64,
}

struct Transition {
    motion: Motion,
    /// The frame that was on screen when the transition began.
    from: Vec<u16>,
    start_ms: u64,
}

pub struct Ui {
    app: App,
    view: AppWindow,
    window: Rc<MinimalSoftwareWindow>,
    clock_ms: Rc<Cell<u64>>,
    requests: Rc<RefCell<Vec<Request>>>,
    rows: Rc<VecModel<RowData>>,
    /// The first row of the list that the renderer has been given.
    window_first: usize,
    /// How many row entries have been written to the renderer so far.
    window_writes: u64,
    /// Where each list below the top of the stack was scrolled to when it was
    /// left, so going back shows it as it was.
    scroll_stack: Vec<f32>,
    /// What Slint drew last: the current screen, at rest.
    scene: Vec<Rgb565Pixel>,
    /// A transition frame, while one is running. At rest the panel shows the
    /// scene itself and this is not touched: copying 76,800 pixels on every
    /// frame cost about a millisecond on the player.
    out: Vec<u16>,
    transition: Option<Transition>,
    /// The button focus bar is visible. It hides when the screen is touched.
    show_focus: bool,
    /// Sizes read once from the Slint theme, so they are defined in one place.
    metrics: Metrics,
    /// Cuts right-to-left text to fit its box; see `fit.rs`.
    fitter: fit::Fitter,
    /// The track whose texts the player's two screens were last given.
    shown_track: Option<[String; 4]>,
    /// The track the player was last seen on, and its place in the queue.
    shown_at: Option<(TrackId, usize)>,
    /// A swipe is waiting for the track to change.
    skip_slide: Option<SkipSlide>,
    /// When the volume bar goes away again, on the interface's clock, while
    /// it is showing.
    volume_until: Option<u64>,
    /// The volume the bar was last given, 0 to 100.
    shown_volume: Option<u8>,
    /// The panel's device rows.
    devices: Rc<VecModel<DeviceData>>,
    /// The Bluetooth state the panel and the status bar were last given.
    shown_bluetooth: Option<bluetooth::State>,
    /// Watches the finger for swipes.
    gesture: gesture::Recognizer,
    /// The touch in progress became a swipe that DACOS acted on, so the rest
    /// of it is kept from the toolkit.
    swallow_touch: bool,
}

struct Metrics {
    status_h: f32,
    nav_h: f32,
    large_title_h: f32,
    mini_h: f32,
    margin: f32,
    /// The width of a list row's text, by [has art][has chevron].
    row_text_w: [[f32; 2]; 2],
    mini_text_w: f32,
    page_text_w: f32,
    nav_text_w: f32,
    tile_text_w: f32,
    device_text_w: f32,
    device_row_h: f32,
    /// Where the panel's device list starts and ends, in screen pixels.
    devices_top: f32,
    devices_bottom: f32,
}

// How each piece of text from tags is drawn. These repeat what `app.slint`
// says for the element, and must: a text is measured as it will be drawn.
const ROW_TITLE: fit::Style = fit::Style::new(17.0, 400);
const ROW_TITLE_PLAYING: fit::Style = fit::Style::new(17.0, 600);
const ROW_SUBTITLE: fit::Style = fit::Style::new(13.0, 400);
const LARGE_TITLE: fit::Style = fit::Style {
    size: 28.0,
    weight: 700,
    spacing: -0.4,
};
const NAV_TITLE: fit::Style = fit::Style::new(17.0, 600);
const MINI_TITLE: fit::Style = fit::Style::new(15.0, 600);
const MINI_ARTIST: fit::Style = fit::Style::new(12.0, 400);
const NOW_TITLE: fit::Style = fit::Style::new(17.0, 600);
const NOW_BYLINE: fit::Style = fit::Style::new(13.0, 400);
const NOW_HEADER: fit::Style = fit::Style::new(12.0, 600);
const TILE_SUBTITLE: fit::Style = fit::Style::new(12.0, 400);
const DEVICE_NAME: fit::Style = fit::Style::new(15.0, 400);
const DEVICE_NAME_CONNECTED: fit::Style = fit::Style::new(15.0, 600);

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
        view.on_toggle(push(&requests, Request::Toggle));
        view.on_next(push(&requests, Request::Next));
        view.on_previous(push(&requests, Request::Previous));
        view.on_toggle_bluetooth(push(&requests, Request::ToggleBluetooth));
        {
            let requests = requests.clone();
            view.on_device_tapped(move |device| {
                if let Ok(device) = usize::try_from(device) {
                    requests.borrow_mut().push(Request::Device(device));
                }
            });
        }
        {
            let requests = requests.clone();
            view.on_row_tapped(move |row| {
                if let Ok(row) = usize::try_from(row) {
                    requests.borrow_mut().push(Request::Row(row));
                }
            });
        }

        let rows = Rc::new(VecModel::<RowData>::default());
        view.set_list_rows(ModelRc::from(rows.clone()));
        let devices = Rc::new(VecModel::<DeviceData>::default());
        view.set_bt_devices(ModelRc::from(devices.clone()));

        let theme = view.global::<Theme>();
        let metrics = Metrics {
            status_h: theme.get_status_h(),
            nav_h: theme.get_nav_h(),
            large_title_h: theme.get_large_title_h(),
            mini_h: theme.get_mini_h(),
            margin: theme.get_margin(),
            row_text_w: [false, true]
                .map(|art| [false, true].map(|chevron| theme.invoke_row_text_w(art, chevron))),
            mini_text_w: theme.get_mini_text_w(),
            page_text_w: theme.get_page_text_w(),
            nav_text_w: theme.get_nav_text_w(),
            tile_text_w: theme.get_tile_text_w(),
            device_text_w: theme.get_device_text_w(),
            device_row_h: theme.get_device_row_h(),
            devices_top: theme.get_status_h() + theme.get_devices_y(),
            devices_bottom: HEIGHT as f32 - theme.get_grab_h(),
        };

        let mut ui = Ui {
            app,
            view,
            window,
            clock_ms,
            requests,
            rows,
            window_first: 0,
            window_writes: 0,
            scroll_stack: Vec::new(),
            scene: vec![Rgb565Pixel(0); WIDTH * HEIGHT],
            out: vec![0; WIDTH * HEIGHT],
            transition: None,
            show_focus: true,
            metrics,
            fitter: fit::Fitter::default(),
            shown_track: None,
            shown_at: None,
            skip_slide: None,
            volume_until: None,
            shown_volume: None,
            devices,
            shown_bluetooth: None,
            gesture: gesture::Recognizer::default(),
            swallow_touch: false,
        };
        ui.sync_page(true);
        ui.sync_player();
        ui.advance(0);
        Ok(ui)
    }

    /// The view model, for hosts that want to inspect it.
    pub fn app(&self) -> &App {
        &self.app
    }

    /// How many list rows have been handed to the renderer since the start.
    /// Scrolling a long list by one row should add one. For tests and tuning.
    pub fn window_writes(&self) -> u64 {
        self.window_writes
    }

    /// The current frame: `WIDTH × HEIGHT` RGB565 pixels, row by row.
    pub fn frame(&self) -> &[u16] {
        if self.transition.is_some() {
            &self.out
        } else {
            bytemuck::cast_slice(&self.scene)
        }
    }

    /// True while a transition or a Slint animation is running, i.e. while the
    /// host should keep calling [`advance`](Self::advance) at frame rate.
    pub fn is_animating(&self) -> bool {
        self.transition.is_some() || self.view.window().has_active_animations()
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

    /// Sets the status bar's clock text and battery percentage.
    pub fn set_status(&mut self, clock: &str, battery_percent: u8) {
        self.view.set_clock(clock.into());
        self.view.set_battery(i32::from(battery_percent));
    }

    /// A physical key press.
    pub fn button(&mut self, button: Button, press: Press) {
        if let Some(command) = input::map(button, press, self.app.context()) {
            self.command(command);
        }
    }

    /// Runs a command directly (what [`button`](Self::button) does after mapping).
    pub fn command(&mut self, command: Command) {
        // Whatever a swipe was waiting for, this is something else.
        self.skip_slide = None;
        let navigates = matches!(
            command,
            Command::Up | Command::Down | Command::Select | Command::Back
        );
        if navigates && !self.show_focus && self.app.screen_on() {
            // The focus bar was hidden by a touch. The first key press only
            // brings it back, so the user sees where they are before moving.
            self.show_focus = true;
            if matches!(command, Command::Up | Command::Down) {
                self.sync_page(false);
                self.keep_focus_visible();
                self.keep_device_visible();
                return;
            }
        }
        let effect = self.app.handle(command);
        if matches!(command, Command::VolumeUp | Command::VolumeDown) && self.app.screen_on() {
            // Also when the volume did not move, so that a press at either
            // end shows that it is at the end.
            self.show_volume();
        }
        self.apply(effect);
    }

    /// Shows the volume bar, or keeps it showing, for [`VOLUME_BAR_MS`].
    fn show_volume(&mut self) {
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
    /// - **right**, on a list: back one level, as the back arrow does;
    /// - **left** on Now Playing: the next track, as its next key does;
    /// - **right** on Now Playing: the previous track, as its previous key
    ///   does (so it starts the track again if it is more than a few seconds
    ///   in);
    ///
    ///   and when the track does change, the screen slides the way the
    ///   finger went, the new track's following the old one's;
    /// - **down** from the top edge of any screen: pulls the panel down;
    /// - **down** on Now Playing: back to the list it was opened from;
    /// - **up** from the mini player: opens Now Playing;
    /// - **up** on the panel: puts it away.
    ///
    /// A swipe is acted on while the finger is still down, as soon as it has
    /// gone far enough. From then on the touch is kept from the toolkit, and
    /// what it had begun (a row shown as pressed) is called off, so a swipe
    /// never also counts as a tap on what was under it.
    pub fn touch(&mut self, kind: Touch, x: f32, y: f32) {
        if !self.app.screen_on() {
            return;
        }
        let position = LogicalPosition::new(x, y);
        match kind {
            Touch::Down => {
                self.gesture.down(x, y);
                self.swallow_touch = false;
                if self.show_focus {
                    self.show_focus = false;
                    self.view.set_list_focus(-1);
                }
                self.view
                    .window()
                    .dispatch_event(WindowEvent::PointerPressed {
                        position,
                        button: PointerEventButton::Left,
                    });
            }
            Touch::Move => {
                if self.swallow_touch {
                    return;
                }
                let began = self.gesture.start();
                let claimed = self
                    .gesture
                    .moved(x, y)
                    .and_then(|swipe| self.swipe_request(swipe, began));
                match claimed {
                    Some(request) => {
                        self.swallow_touch = true;
                        self.view
                            .window()
                            .dispatch_event(WindowEvent::PointerExited);
                        self.requests.borrow_mut().clear();
                        self.requests.borrow_mut().extend(request);
                    }
                    None => self
                        .view
                        .window()
                        .dispatch_event(WindowEvent::PointerMoved { position }),
                }
            }
            Touch::Up => {
                self.gesture.up();
                if std::mem::take(&mut self.swallow_touch) {
                    return;
                }
                let window = self.view.window();
                window.dispatch_event(WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                });
                window.dispatch_event(WindowEvent::PointerExited);
            }
        }
        let requests: Vec<Request> = self.requests.borrow_mut().drain(..).collect();
        for request in requests {
            // A swipe on Now Playing slides the screen once the track has
            // changed, which `sync_player` sees. Anything else asked for in
            // the meantime calls that off.
            let slide = match request {
                Request::SwipeNext => Some(Motion::NextTrack),
                Request::SwipePrevious => Some(Motion::PreviousTrack),
                _ => None,
            };
            self.skip_slide = slide.map(|motion| SkipSlide {
                motion,
                until_ms: self.clock_ms.get() + SKIP_SLIDE_WAIT_MS,
            });
            let effect = match request {
                Request::Row(row) => self.app.activate(row),
                Request::Back => self.app.back(),
                Request::OpenNowPlaying => self.app.open_now_playing(),
                Request::Toggle => self.app.handle(Command::PlayPause),
                Request::Next | Request::SwipeNext => self.app.handle(Command::NextTrack),
                Request::Previous | Request::SwipePrevious => {
                    self.app.handle(Command::PreviousTrack)
                }
                Request::OpenControls => self.app.open_controls(),
                Request::ToggleBluetooth => self.app.activate_control(0),
                Request::Device(device) => self.app.activate_control(device + 1),
            };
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
        if matches!(self.app.page(), Page::Controls(_)) {
            return match swipe {
                // Up puts the panel away, unless the finger is on a device
                // list long enough to scroll: then it is scrolling it, and
                // the handle under the list is the way out.
                Swipe::Up => {
                    let m = &self.metrics;
                    let list_h = m.devices_bottom - m.devices_top;
                    let scrolls = self.devices.row_count() as f32 * m.device_row_h > list_h;
                    let on_list =
                        began.is_some_and(|(_, y)| y >= m.devices_top && y < m.devices_bottom);
                    (!(scrolls && on_list)).then_some(Some(Request::Back))
                }
                Swipe::Down => None,
                // Sideways means nothing here; it is still not a tap.
                Swipe::Left | Swipe::Right => Some(None),
            };
        }
        if swipe == Swipe::Down && began.is_some_and(|(_, y)| y < PULL_BAND) {
            return Some(Some(Request::OpenControls));
        }
        match swipe {
            // On Now Playing sideways is through the queue, the way the
            // finger pushes the track off: left for the next one, right for
            // the one before. Down is the way out of it.
            Swipe::Left if on_now_playing => Some(Some(Request::SwipeNext)),
            Swipe::Right if on_now_playing => Some(Some(Request::SwipePrevious)),
            Swipe::Right => Some(Some(Request::Back)),
            Swipe::Left => Some(None),
            Swipe::Down if on_now_playing => Some(Some(Request::Back)),
            Swipe::Up if !on_now_playing => {
                let mini_top = HEIGHT as f32 - self.metrics.mini_h;
                let from_mini = self.app.player_state().track.is_some()
                    && began.is_some_and(|(_, y)| y >= mini_top);
                from_mini.then_some(Some(Request::OpenNowPlaying))
            }
            Swipe::Up | Swipe::Down => None,
        }
    }

    /// Lets `elapsed_ms` pass: playback moves on, animations step, and the
    /// frame is redrawn if anything changed. Returns true if
    /// [`frame`](Self::frame) is different from before.
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.clock_ms
            .set(self.clock_ms.get() + u64::from(elapsed_ms));
        if self.app.tick(elapsed_ms) {
            self.mark_playing_rows();
        }
        self.sync_player();
        self.sync_volume();
        self.sync_bluetooth();

        slint::platform::update_timers_and_animations();
        // A flick may have scrolled the list since the last frame.
        self.sync_window(false);
        let scene = &mut self.scene;
        let drew = self.window.draw_if_needed(|renderer| {
            renderer.render(scene.as_mut_slice(), WIDTH);
        });

        let now = self.clock_ms.get();
        let changed = match &self.transition {
            Some(t) if now - t.start_ms < TRANSITION_MS => {
                let progress = ease_out_cubic((now - t.start_ms) as f32 / TRANSITION_MS as f32);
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
                    Motion::Drop | Motion::Lift => curtain(
                        out,
                        &t.from,
                        to,
                        WIDTH,
                        t.motion == Motion::Drop,
                        progress,
                        fixed_rows,
                    ),
                    Motion::Appear => dissolve(out, &t.from, to, progress),
                    Motion::NextTrack | Motion::PreviousTrack => pan(
                        out,
                        &t.from,
                        to,
                        WIDTH,
                        t.motion == Motion::NextTrack,
                        progress,
                        fixed_rows,
                    ),
                }
                true
            }
            Some(_) => {
                // The transition is over: from here the scene is the frame.
                self.transition = None;
                true
            }
            None => drew,
        };
        if self.view.window().has_active_animations() {
            self.view.window().request_redraw();
        }
        changed
    }

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::Changed => {
                self.sync_page(false);
                self.sync_player();
                self.sync_bluetooth();
                self.keep_focus_visible();
                self.keep_device_visible();
                self.sync_window(false);
            }
            Effect::Pushed | Effect::Popped => {
                let from = self.frame().to_vec();
                let left_at = -self.view.get_list_viewport_y();
                // Now Playing is a sheet: it comes up over the list and goes
                // back down, however it was opened or closed. Every other
                // screen moves sideways.
                // The panel comes down over anything and goes back up.
                let motion = if matches!(self.app.page(), Page::Controls(_)) {
                    Motion::Drop
                } else if self.view.get_screen() == 2 {
                    Motion::Lift
                } else if *self.app.page() == Page::NowPlaying {
                    Motion::Rise
                } else if self.view.get_screen() == 1 {
                    Motion::Fall
                } else if effect == Effect::Pushed {
                    Motion::Push
                } else {
                    Motion::Pop
                };
                self.sync_page(true);
                self.sync_player();
                self.sync_bluetooth();
                self.view.set_controls_viewport_y(0.0);
                // A new screen starts at the top; going back returns to where
                // the list was, not merely to its focused row.
                let scroll = if effect == Effect::Pushed {
                    self.scroll_stack.push(left_at);
                    0.0
                } else {
                    self.scroll_stack.pop().unwrap_or(0.0)
                };
                if let Some((_, max_scroll)) = self.list_extent() {
                    self.view
                        .set_list_viewport_y(-scroll.clamp(0.0, max_scroll));
                }
                self.keep_focus_visible();
                self.sync_window(true);
                if self.app.screen_on() {
                    self.transition = Some(Transition {
                        motion,
                        from,
                        start_ms: self.clock_ms.get(),
                    });
                }
            }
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
        let row_height = self.view.get_list_row_height().max(1.0);
        let scroll = (-self.view.get_list_viewport_y()).max(0.0);
        let first_visible = ((scroll / row_height) as usize).min(total.saturating_sub(1));
        let first = first_visible.saturating_sub(WINDOW_MARGIN).min(total - len);
        if !refresh && first == self.window_first && self.rows.row_count() == len {
            return;
        }

        let playing = self.app.player_state().track;
        let (view, fitter, metrics) = (&self.view, &self.fitter, &self.metrics);
        let entry = |r: usize| {
            let row = &list.rows[r];
            let has_art = row.tint.is_some();
            let playing = row.track.is_some() && row.track == playing;
            let width = metrics.row_text_w[usize::from(has_art)][usize::from(row.chevron)];
            // The playing row is drawn heavier, so wider, unless it has the
            // focus bar; measured heavy either way, it fits both.
            let title_style = if playing {
                ROW_TITLE_PLAYING
            } else {
                ROW_TITLE
            };
            let fit =
                |text: &str, style| fitter.fit(text, style, width, |t, s| measure(view, t, s));
            RowData {
                index: r as i32,
                title: fit(&row.title, title_style),
                subtitle: fit(&row.subtitle, ROW_SUBTITLE),
                title_rtl: fit::reads_rtl(&row.title),
                subtitle_rtl: fit::reads_rtl(&row.subtitle),
                chevron: row.chevron,
                has_art,
                art: color(row.tint.unwrap_or([0, 0, 0])),
                playing,
            }
        };
        if self.rows.row_count() == len {
            // Entries that still hold the right row compare equal and are
            // not touched, so their items stay alive under a scrolling finger.
            for r in first..first + len {
                let (slot, row) = (r % len, entry(r));
                if self.rows.row_data(slot).as_ref() != Some(&row) {
                    self.rows.set_row_data(slot, row);
                    self.window_writes += 1;
                }
            }
        } else {
            let mut entries: Vec<RowData> = (first..first + len).map(entry).collect();
            // Put each row in its own slot.
            entries.sort_by_key(|row| row.index as usize % len.max(1));
            self.window_writes += entries.len() as u64;
            self.rows.set_vec(entries);
        }
        self.window_first = first;
    }

    /// Pushes the current page into the Slint properties.
    fn sync_page(&mut self, rebuild_rows: bool) {
        self.view.set_screen_on(self.app.screen_on());
        match self.app.page() {
            Page::NowPlaying => self.view.set_screen(1),
            Page::Controls(_) => {
                self.view.set_screen(2);
                let focus = self.app.controls_focus().filter(|_| self.show_focus);
                self.view
                    .set_controls_focus(focus.map_or(-1, |focus| focus as i32));
            }
            Page::List(list) => {
                self.view.set_screen(0);
                let (style, width) = if list.large_title {
                    (LARGE_TITLE, self.metrics.page_text_w)
                } else {
                    (NAV_TITLE, self.metrics.nav_text_w)
                };
                self.view
                    .set_list_title(self.fit(&list.title, style, width));
                self.view.set_list_title_rtl(fit::reads_rtl(&list.title));
                self.view.set_list_large_title(list.large_title);
                self.view.set_list_can_go_back(self.app.depth() > 1);
                let two_line = list.rows.iter().any(|r| !r.subtitle.is_empty());
                self.view.set_list_row_height(if two_line {
                    ROW_HEIGHT_TWO_LINE
                } else {
                    ROW_HEIGHT
                });
                self.view.set_list_row_count(list.rows.len() as i32);
                let focus = if self.show_focus {
                    list.focus as i32
                } else {
                    -1
                };
                self.view.set_list_focus(focus);
                if rebuild_rows {
                    self.sync_window(true);
                }
            }
        }
    }

    /// Marks the row of the track that is playing, after a track change.
    fn mark_playing_rows(&mut self) {
        self.sync_window(true);
    }

    /// Pushes playback state into the Slint properties. Values are rounded to
    /// what is visible (whole seconds, whole pixels) so nothing is redrawn
    /// more often than it changes on screen.
    fn sync_player(&mut self) {
        let Some(np) = self.app.now_playing() else {
            self.view.set_has_track(false);
            self.view.set_playing(false);
            self.shown_at = None;
            return;
        };
        let state = &np.state;
        let at = state.track.map(|track| (track, state.queue_index));
        if at != self.shown_at {
            // Another track. If a swipe on Now Playing asked for it, what is
            // on the panel now (the old track's screen, not yet redrawn)
            // slides off the way the finger went and this one follows it.
            let now = self.clock_ms.get();
            let waiting = self.skip_slide.take().filter(|skip| now <= skip.until_ms);
            if let Some(skip) = waiting
                && self.shown_at.is_some()
                && self.view.get_screen() == 1
                && self.app.screen_on()
            {
                self.transition = Some(Transition {
                    motion: skip.motion,
                    from: self.frame().to_vec(),
                    start_ms: now,
                });
            }
            self.shown_at = at;
        }
        self.view.set_has_track(true);
        self.view.set_playing(state.playing);
        self.view.set_track_tint(color(np.tint));
        // From a mix, the header says why the track is there; otherwise where
        // it is in the queue.
        let header = if np.reason.is_empty() {
            format!("{} of {}", state.queue_index + 1, state.queue_len)
        } else {
            np.reason.clone()
        };
        // This runs every frame; the texts are only worked out again when
        // they are different ones.
        let texts = [&np.title, &np.artist, &np.album, &header];
        let same = self
            .shown_track
            .as_ref()
            .is_some_and(|shown| shown.iter().eq(texts));
        if !same {
            let (mini, page, nav) = (
                self.metrics.mini_text_w,
                self.metrics.page_text_w,
                self.metrics.nav_text_w,
            );
            let byline = format!("{} — {}", np.artist, np.album);
            self.view
                .set_track_title(self.fit(&np.title, MINI_TITLE, mini));
            self.view
                .set_track_artist(self.fit(&np.artist, MINI_ARTIST, mini));
            self.view
                .set_now_title(self.fit(&np.title, NOW_TITLE, page));
            self.view
                .set_now_byline(self.fit(&byline, NOW_BYLINE, page));
            self.view.set_queue_text(self.fit(&header, NOW_HEADER, nav));
            self.view.set_track_title_rtl(fit::reads_rtl(&np.title));
            self.view.set_track_artist_rtl(fit::reads_rtl(&np.artist));
            self.view.set_now_byline_rtl(fit::reads_rtl(&byline));
            self.shown_track = Some(texts.map(String::clone));
        }

        let bar_width = WIDTH as f32 - 2.0 * self.metrics.margin;
        let fraction = if state.duration_ms == 0 {
            0.0
        } else {
            state.position_ms as f32 / state.duration_ms as f32
        };
        self.view.set_progress_px((fraction * bar_width).floor());
        self.view.set_elapsed(clock_text(state.position_ms).into());
        let left = state.duration_ms.saturating_sub(state.position_ms);
        self.view
            .set_remaining(format!("-{}", clock_text(left)).into());
    }

    /// Keeps the volume bar's level right, and takes the bar away when its
    /// time is up.
    ///
    /// The level is read from the player every frame, not set when the key
    /// is pressed: the real player turns the volume on its own thread, a
    /// moment after it is asked. If the volume changes while the bar is not
    /// showing (nothing does that today), the bar comes up for it.
    fn sync_volume(&mut self) {
        let volume = self.app.player_state().volume.min(100);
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

    /// Gives the panel and the status bar the Bluetooth state, when it has
    /// changed. It changes on its own (the radio comes on, a device is
    /// found), so this is looked at every frame.
    fn sync_bluetooth(&mut self) {
        // The focus can move without the state changing, and the other way.
        if let Some(focus) = self.app.controls_focus() {
            let focus = if self.show_focus { focus as i32 } else { -1 };
            self.view.set_controls_focus(focus);
        }
        let state = self.app.bluetooth();
        if self.shown_bluetooth.as_ref() == Some(state) {
            return;
        }
        let state = state.clone();
        let connected = state.connected().map(|d| d.name.as_str());
        self.view.set_bt_power(match state.power {
            Power::Unavailable => 0,
            Power::Off => 1,
            Power::TurningOn => 2,
            Power::On => 3,
        });
        self.view.set_bt_status(match (state.power, connected) {
            (Power::On, Some(_)) => 2,
            (Power::On, None) => 1,
            _ => 0,
        });
        let subtitle = match state.power {
            Power::Unavailable => "Not available yet",
            Power::Off => "Off",
            Power::TurningOn => "Turning on…",
            Power::On => connected.unwrap_or("On"),
        };
        self.view
            .set_bt_subtitle(self.fit(subtitle, TILE_SUBTITLE, self.metrics.tile_text_w));
        self.view.set_bt_subtitle_rtl(fit::reads_rtl(subtitle));
        self.view.set_bt_scanning(state.scanning);
        self.view.set_bt_hint(
            match state.power {
                Power::Unavailable => "Bluetooth is not set up in this build of DACOS yet.",
                Power::Off => "Turn on Bluetooth to use wireless headphones or a speaker.",
                Power::TurningOn => "",
                Power::On if state.devices.is_empty() => "Looking for devices…",
                Power::On => "",
            }
            .into(),
        );
        let width = self.metrics.device_text_w;
        let rows: Vec<DeviceData> = state
            .devices
            .iter()
            .map(|device| {
                let style = if device.link == Link::Connected {
                    DEVICE_NAME_CONNECTED
                } else {
                    DEVICE_NAME
                };
                DeviceData {
                    name: self.fit(&device.name, style, width),
                    name_rtl: fit::reads_rtl(&device.name),
                    status: match device.link {
                        Link::New => "",
                        Link::Paired => "Not connected",
                        Link::Connecting => "Connecting…",
                        Link::Connected => "Connected",
                        Link::Failed => "Couldn't connect",
                    }
                    .into(),
                    link: match device.link {
                        Link::New => 0,
                        Link::Paired => 1,
                        Link::Connecting => 2,
                        Link::Connected => 3,
                        Link::Failed => 4,
                    },
                }
            })
            .collect();
        // Rows that are the same are left alone, so a finger on the list is
        // not disturbed when a device is found.
        if self.devices.row_count() == rows.len() {
            for (i, row) in rows.into_iter().enumerate() {
                if self.devices.row_data(i).as_ref() != Some(&row) {
                    self.devices.set_row_data(i, row);
                }
            }
        } else {
            self.devices.set_vec(rows);
        }
        self.shown_bluetooth = Some(state);
    }

    /// Scrolls the panel's device list just enough to show the focused one.
    fn keep_device_visible(&mut self) {
        if !self.show_focus {
            return;
        }
        let Some(focus) = self.app.controls_focus() else {
            return;
        };
        let m = &self.metrics;
        let visible = m.devices_bottom - m.devices_top;
        let content = self.devices.row_count() as f32 * m.device_row_h;
        let max_scroll = (content - visible).max(0.0);
        let mut scroll = -self.view.get_controls_viewport_y();
        if focus == 0 {
            scroll = 0.0;
        } else {
            let top = (focus - 1) as f32 * m.device_row_h;
            let bottom = top + m.device_row_h;
            if top < scroll {
                scroll = top;
            } else if bottom > scroll + visible {
                scroll = bottom - visible;
            }
        }
        self.view
            .set_controls_viewport_y(-scroll.clamp(0.0, max_scroll));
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
        self.fit(title, ROW_TITLE, self.row_title_box()).to_string()
    }

    /// The width `text` takes as a list row's title, in pixels. For tests.
    pub fn row_title_width(&self, text: &str) -> f32 {
        measure(&self.view, text, ROW_TITLE)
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

    /// The height of the list's visible part and how far it can scroll, for
    /// the page on screen. `None` on a page that is not a list.
    fn list_extent(&self) -> Option<(f32, f32)> {
        let Page::List(list) = self.app.page() else {
            return None;
        };
        let m = &self.metrics;
        let header = if list.large_title {
            m.large_title_h
        } else {
            m.nav_h
        };
        let inset = if self.app.player_state().track.is_some() {
            m.mini_h
        } else {
            0.0
        };
        let visible = HEIGHT as f32 - m.status_h - header - inset;
        let content = list.rows.len() as f32 * self.view.get_list_row_height();
        Some((visible, (content - visible).max(0.0)))
    }

    /// Scrolls the list just enough to show the focused row.
    fn keep_focus_visible(&mut self) {
        if !self.show_focus {
            return;
        }
        let Page::List(list) = self.app.page() else {
            return;
        };
        let Some((visible, max_scroll)) = self.list_extent() else {
            return;
        };
        let row_height = self.view.get_list_row_height();
        let top = list.focus as f32 * row_height;
        let bottom = top + row_height;
        let mut scroll = -self.view.get_list_viewport_y();
        if top < scroll {
            scroll = top;
        } else if bottom > scroll + visible {
            scroll = bottom - visible;
        }
        self.view
            .set_list_viewport_y(-scroll.clamp(0.0, max_scroll));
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
