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

mod compositor;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dacos_ui_model::catalog::Tint;
use dacos_ui_model::{App, Button, Command, Effect, Page, Press, input};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{Color, ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, VecModel};

pub use compositor::{ease_out_cubic, slide};

slint::include_modules!();

/// Panel width in pixels.
pub const WIDTH: usize = 240;
/// Panel height in pixels.
pub const HEIGHT: usize = 320;

/// Length of a push or pop transition.
pub const TRANSITION_MS: u64 = 320;

const ROW_HEIGHT: f32 = 44.0;
const ROW_HEIGHT_TWO_LINE: f32 = 54.0;

/// How many rows of a list the renderer holds at a time. A list of any
/// length costs the same to draw; the window follows the scroll position.
const WINDOW_ROWS: usize = 48;
/// The window is moved when the screen comes within this many rows of its edge.
const WINDOW_MARGIN: usize = 8;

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
}

struct Transition {
    push: bool,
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
    /// Which row of the page `rows[0]` is.
    window_first: usize,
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
}

struct Metrics {
    status_h: f32,
    nav_h: f32,
    large_title_h: f32,
    mini_h: f32,
    margin: f32,
}

impl Ui {
    /// Creates the interface. Fails if one already exists in this process.
    pub fn new(app: App) -> Result<Ui, Error> {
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

        let theme = view.global::<Theme>();
        let metrics = Metrics {
            status_h: theme.get_status_h(),
            nav_h: theme.get_nav_h(),
            large_title_h: theme.get_large_title_h(),
            mini_h: theme.get_mini_h(),
            margin: theme.get_margin(),
        };

        let mut ui = Ui {
            app,
            view,
            window,
            clock_ms,
            requests,
            rows,
            window_first: 0,
            scroll_stack: Vec::new(),
            scene: vec![Rgb565Pixel(0); WIDTH * HEIGHT],
            out: vec![0; WIDTH * HEIGHT],
            transition: None,
            show_focus: true,
            metrics,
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
                return;
            }
        }
        let effect = self.app.handle(command);
        self.apply(effect);
    }

    /// A touch at panel coordinates `(x, y)`.
    pub fn touch(&mut self, kind: Touch, x: f32, y: f32) {
        if !self.app.screen_on() {
            return;
        }
        let position = LogicalPosition::new(x, y);
        let window = self.view.window();
        match kind {
            Touch::Down => {
                if self.show_focus {
                    self.show_focus = false;
                    self.view.set_list_focus(-1);
                }
                window.dispatch_event(WindowEvent::PointerPressed {
                    position,
                    button: PointerEventButton::Left,
                });
            }
            Touch::Move => window.dispatch_event(WindowEvent::PointerMoved { position }),
            Touch::Up => {
                window.dispatch_event(WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                });
                window.dispatch_event(WindowEvent::PointerExited);
            }
        }
        let requests: Vec<Request> = self.requests.borrow_mut().drain(..).collect();
        for request in requests {
            let effect = match request {
                Request::Row(row) => self.app.activate(row),
                Request::Back => self.app.back(),
                Request::OpenNowPlaying => self.app.open_now_playing(),
                Request::Toggle => self.app.handle(Command::PlayPause),
                Request::Next => self.app.handle(Command::NextTrack),
                Request::Previous => self.app.handle(Command::PreviousTrack),
            };
            self.apply(effect);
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
                slide(
                    &mut self.out,
                    &t.from,
                    to,
                    WIDTH,
                    t.push,
                    progress,
                    fixed_rows,
                );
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
                self.keep_focus_visible();
                self.sync_window(false);
            }
            Effect::Pushed | Effect::Popped => {
                let from = self.frame().to_vec();
                let left_at = -self.view.get_list_viewport_y();
                self.sync_page(true);
                self.sync_player();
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
                        push: effect == Effect::Pushed,
                        from,
                        start_ms: self.clock_ms.get(),
                    });
                }
            }
        }
    }

    /// Gives the renderer the rows around what is on screen. Does nothing if
    /// the rows it already has still cover the screen, unless `refresh` asks
    /// for their contents to be written again (a new page, or a change in
    /// which track is playing).
    fn sync_window(&mut self, refresh: bool) {
        let Page::List(list) = self.app.page() else {
            return;
        };
        let total = list.rows.len();
        let len = total.min(WINDOW_ROWS);
        let max_first = total - len;
        let row_height = self.view.get_list_row_height().max(1.0);
        let scroll = (-self.view.get_list_viewport_y()).max(0.0);
        let first_visible = ((scroll / row_height) as usize).min(total.saturating_sub(1));
        let on_screen = (HEIGHT as f32 / row_height).ceil() as usize + 1;

        let first = self.window_first.min(max_first);
        let room_above = if first == 0 { 0 } else { WINDOW_MARGIN };
        let room_below = if first == max_first { 0 } else { WINDOW_MARGIN };
        let covered = first_visible >= first + room_above
            && first_visible + on_screen + room_below <= first + len;
        let first = if covered {
            first
        } else {
            first_visible
                .saturating_sub(len.saturating_sub(on_screen) / 2)
                .min(max_first)
        };
        if !refresh && first == self.window_first && self.rows.row_count() == len {
            return;
        }

        let playing = self.app.player_state().track;
        let data = list.rows[first..first + len].iter().map(|r| RowData {
            title: r.title.as_str().into(),
            subtitle: r.subtitle.as_str().into(),
            chevron: r.chevron,
            has_art: r.tint.is_some(),
            art: color(r.tint.unwrap_or([0, 0, 0])),
            playing: r.track.is_some() && r.track == playing,
        });
        if self.rows.row_count() == len {
            // Same number of rows: rewrite them in place, so the row items
            // stay alive under a finger that is scrolling.
            for (i, row) in data.enumerate() {
                if self.rows.row_data(i).as_ref() != Some(&row) {
                    self.rows.set_row_data(i, row);
                }
            }
        } else {
            self.rows.set_vec(data.collect::<Vec<_>>());
        }
        self.window_first = first;
        self.view.set_list_first_row(first as i32);
    }

    /// Pushes the current page into the Slint properties.
    fn sync_page(&mut self, rebuild_rows: bool) {
        self.view.set_screen_on(self.app.screen_on());
        match self.app.page() {
            Page::NowPlaying => self.view.set_screen(1),
            Page::List(list) => {
                self.view.set_screen(0);
                self.view.set_list_title(list.title.as_str().into());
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
            return;
        };
        let state = &np.state;
        self.view.set_has_track(true);
        self.view.set_playing(state.playing);
        self.view.set_track_title(np.title.as_str().into());
        self.view.set_track_artist(np.artist.as_str().into());
        self.view.set_track_album(np.album.as_str().into());
        self.view.set_track_tint(color(np.tint));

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
        // From a mix, the header says why the track is there; otherwise where
        // it is in the queue.
        let header = if np.reason.is_empty() {
            format!("{} of {}", state.queue_index + 1, state.queue_len)
        } else {
            np.reason.clone()
        };
        self.view.set_queue_text(header.into());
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
