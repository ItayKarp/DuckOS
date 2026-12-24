//! `dacos fbdemo`: the interface on the player's real panel, driven by a script.
//!
//! The first DACOS pixels on the device. It opens the Linux framebuffer,
//! runs the interface on the invented library and presses buttons on a
//! timetable (down the home list, into a mix, down its list, play a track,
//! skip, back out), drawing every changed frame to the panel and timing each
//! part: rendering, copying into the screen's memory, and waiting for the
//! panel.
//!
//! It reads no keys and no touch, and it does not stop whatever else draws
//! to the screen: pause the stock player first, or the two will draw over
//! each other. When it ends it puts back what the screen showed before.
//!
//! The panel (`jzfb` on the Variations V1) is 240×320 in 16-bit RGB 5-6-5,
//! the format the interface already renders, with two pages to flip between.

// Off the player only the tests use the tour: there is no panel to run it on.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::cost::{self, Cost};
use dacos_daily::date::DAY;
use dacos_daily::{Params, build, catalog, demo};
use dacos_ui::{Boot, Ui};
use dacos_ui_model::{App, Button, Command, Ending, FakePlayer, Press, PressDetector};

use crate::keys::{KeySource, Remote, button_for, remote_for};
use crate::touch::TouchSource;

/// The same instant as the self-test, so the same mixes are on screen.
const NOW: u32 = 20_805 * DAY + 12 * 3600;
/// 30 frames a second.
const FRAME: Duration = Duration::from_millis(33);
/// How often the keys are looked at in live mode.
const KEY_POLL: Duration = Duration::from_millis(5);
/// The same while the screen is off, when only the keys and the music need
/// looking after: a quarter of the wake-ups.
const KEY_POLL_OFF: Duration = Duration::from_millis(20);

/// The brightness is kept once it has been left alone this long.
const KEEP_AFTER_MS: f64 = 1_000.0;
/// How much of the screen's foot has its swipes logged: the mini player and
/// a little over it.
const FOOT: f32 = 70.0;

/// One pass through the interface: when (ms from its start) and what is pressed.
const TOUR: &[(u32, Button, Press)] = &[
    // Down and back up the home list.
    (700, Button::Next, Press::Short),
    (1_000, Button::Next, Press::Short),
    (1_300, Button::Next, Press::Short),
    (1_700, Button::Previous, Press::Short),
    (2_000, Button::Previous, Press::Short),
    (2_300, Button::Previous, Press::Short),
    // Into the first mix.
    (2_900, Button::Play, Press::Short),
    // Down its list, fast enough to scroll.
    (3_700, Button::Next, Press::Short),
    (3_900, Button::Next, Press::Short),
    (4_100, Button::Next, Press::Short),
    (4_300, Button::Next, Press::Short),
    (4_500, Button::Next, Press::Short),
    (4_700, Button::Next, Press::Short),
    (4_900, Button::Next, Press::Short),
    (5_100, Button::Next, Press::Short),
    // Play that track: Now Playing slides in.
    (5_700, Button::Play, Press::Short),
    // Skip twice.
    (7_500, Button::Next, Press::Short),
    (8_700, Button::Next, Press::Short),
    // Back to the mix, then home.
    (10_000, Button::Play, Press::Long),
    (11_000, Button::Play, Press::Long),
];
/// The panel's beat, in whole milliseconds.
const BEAT_MS: u32 = 17;
/// The panel takes 16.8 ms for a picture. A frame that took longer than that,
/// and a little for the clock, left the picture before it on show too long.
pub const ON_TIME_MS: f64 = 18.0;
/// The tour starts again after this long.
const TOUR_MS: u32 = 12_000;

/// Spread of a set of timings, in milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spread {
    pub mean: f64,
    pub slowest: f64,
}

fn spread(samples: &[f64]) -> Spread {
    if samples.is_empty() {
        return Spread::default();
    }
    Spread {
        mean: samples.iter().sum::<f64>() / samples.len() as f64,
        slowest: samples.iter().copied().fold(0.0, f64::max),
    }
}

/// The frames that belonged to one thing the interface does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kind {
    pub name: &'static str,
    pub frames: usize,
    pub late: usize,
    pub slowest: f64,
}

impl Kind {
    fn count(&mut self, took: f64, late: bool) {
        self.frames += 1;
        self.late += usize::from(late);
        self.slowest = self.slowest.max(took);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub device: String,
    pub panel: String,
    pub seconds: f64,
    /// Times round the loop, and how many of them drew a new frame.
    pub ticks: usize,
    pub frames: usize,
    /// Rendering one changed frame (the interface's own work).
    pub render: Spread,
    /// Copying it into the screen's memory.
    pub copy: Spread,
    /// Waiting for the panel to have taken in the picture before it.
    pub flip: Spread,
    /// All three together.
    pub total: Spread,
    /// Frames that came later than the panel could have shown them
    /// ([`ON_TIME_MS`]).
    pub late: usize,
    pub presses: usize,
    /// Live mode: from the kernel seeing a key go down to the frame that
    /// answers it being on the panel. Empty in the scripted tour.
    pub press_to_shown: Spread,
    pub press_samples: usize,
    /// Live mode: how often the touch panel reports a moving finger, as the
    /// middle one of the times between two reports. Zero if none moved.
    pub touch_every: f64,
    /// Live mode: the frames by what they belonged to.
    pub kinds: Vec<Kind>,
    /// Live mode: the frames over [`SLOW_MS`], the first hundred of them.
    pub slow: Vec<Slow>,
    /// Live mode: the listener asked for the player to go off or restart.
    pub ending: Option<Ending>,
}

/// How many of each timing are kept: some minutes of them. DACOS runs for
/// days, and they would fill the memory.
const TIMINGS_KEPT: usize = 10_000;

fn note(timings: &mut Vec<f64>, ms: f64) {
    if timings.len() < TIMINGS_KEPT {
        timings.push(ms);
    }
}

/// A frame this long is seen as a catch, and is told of by itself.
const SLOW_MS: f64 = 50.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Slow {
    /// Since the interface started.
    pub at_s: f64,
    pub name: &'static str,
    pub took: f64,
    pub render: f64,
    /// Of the rendering: the processor's time, and waits for the card.
    pub cost: Cost,
}

impl Report {
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "dacos fbdemo on {} ({})\n", self.device, self.panel);
        let _ = writeln!(
            out,
            "  ran                    {:>6.1} s, {} button presses",
            self.seconds, self.presses
        );
        if self.press_samples > 0 {
            // Live mode looks at the keys far more often than it draws.
            let _ = writeln!(out, "  frames drawn           {:>6}", self.frames);
        } else {
            let _ = writeln!(
                out,
                "  frames drawn           {:>6}    of {} ticks at 30 a second",
                self.frames, self.ticks
            );
        }
        for (name, s) in [
            ("render", self.render),
            ("copy to the screen", self.copy),
            ("wait for the panel", self.flip),
            ("all of a frame", self.total),
        ] {
            let _ = writeln!(
                out,
                "  {name:<22} {:>6.1} ms  mean, slowest {:.1}",
                s.mean, s.slowest
            );
        }
        if self.press_samples > 0 {
            let _ = writeln!(
                out,
                "  press to picture       {:>6.1} ms  mean of {}, slowest {:.1}",
                self.press_to_shown.mean, self.press_samples, self.press_to_shown.slowest
            );
        }
        if self.touch_every > 0.0 {
            let _ = writeln!(
                out,
                "  a moving finger        {:>6.1} ms  between two reports of it",
                self.touch_every
            );
        }
        let _ = writeln!(
            out,
            "  frames shown late      {:>6}    ({:.1}%)",
            self.late,
            if self.frames == 0 {
                0.0
            } else {
                self.late as f64 * 100.0 / self.frames as f64
            }
        );
        for kind in &self.kinds {
            let _ = writeln!(
                out,
                "    {:<24} {:>4} of {:>5}, slowest {:.1} ms",
                kind.name, kind.late, kind.frames, kind.slowest
            );
        }
        for slow in &self.slow {
            let _ = writeln!(
                out,
                "  at {:>6.1} s {:>6.0} ms, {}: made in {:.0}, processor {:.0}, {} reads",
                slow.at_s, slow.took, slow.name, slow.render, slow.cost.cpu_ms, slow.cost.reads
            );
        }
        out
    }
}

/// Where frames go. The panel on the player; a counter in tests.
pub trait Screen {
    /// Shows `frame` (240×320, RGB 5-6-5, row by row). Returns how long the
    /// copy took, and the wait for the picture before it to be out of the
    /// way.
    fn present(&mut self, frame: &[u16]) -> Result<(Duration, Duration), String>;
    /// How long after `present` returns the picture is all on the panel.
    fn sending(&self) -> Duration {
        Duration::ZERO
    }
    /// Sends the panel the last picture a few times more: for one that is
    /// not followed by another.
    fn send_again(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Turns the whole screen off, light and all, or on again. While it is
    /// off it is shown nothing; on again, the light comes with the next
    /// `present`.
    fn power(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }
    /// Turns it off for good: nothing lights it again, as happens at other
    /// ends to give back what was there before. The player goes off.
    fn stay_dark(&mut self) -> Result<(), String> {
        self.power(false)
    }
    /// Makes the screen this bright, 0 to 100. Asked for at every step of a
    /// finger on the bar.
    fn brightness(&mut self, _level: u8) -> Result<(), String> {
        Ok(())
    }
    /// It has come to rest at this level: worth remembering.
    fn keep_brightness(&mut self, _level: u8) -> Result<(), String> {
        Ok(())
    }
    fn describe(&self) -> String;
}

/// The interface on the invented library, as the self-test builds it.
pub fn interface() -> Result<Ui, String> {
    let index = demo::library();
    let events = demo::history(&index, NOW);
    let today = build(&index, &events, None, NOW, 0, &Params::default());
    let shown = catalog(&index, Some(&today), NOW, 0);
    let mut ui = Ui::new(App::new(shown, Box::new(FakePlayer::new())))
        .map_err(|e| format!("the interface did not start: {e:?}"))?;
    ui.set_status("9:07", 82);
    Ok(ui)
}

/// Plays the start-up film on `screen`: the logo, drawn petal by petal, for
/// as long as the rest of DACOS takes to start.
///
/// It is made to run on a thread of its own while the library is read and
/// the interface built. `ready` tells it that is done; it then finishes the
/// film (the whole logo, held for a moment) and returns the last frame it
/// showed, for the interface to appear through. `give_up` ends it at once,
/// for a start that failed. `now_ms` is a steady clock and `wait` is called
/// with the time left in each 33 ms period, as in [`tour`].
pub fn boot(
    screen: &mut dyn Screen,
    ready: &AtomicBool,
    give_up: &AtomicBool,
    mut now_ms: impl FnMut() -> f64,
    mut wait: impl FnMut(Duration),
) -> Result<Vec<u16>, String> {
    let mut film = Boot::new();
    screen.present(film.frame())?;
    let mut told = false;
    let mut last = now_ms();
    while !film.is_done() && !give_up.load(Ordering::Relaxed) {
        let tick_start = now_ms();
        if !told && ready.load(Ordering::Relaxed) {
            film.finish();
            told = true;
        }
        let step = (tick_start - last).round().max(0.0) as u32;
        last = tick_start;
        if film.advance(step.max(1)) {
            screen.present(film.frame())?;
        }
        let used = Duration::from_secs_f64((now_ms() - tick_start).max(0.0) / 1000.0);
        wait(FRAME.saturating_sub(used));
    }
    Ok(film.frame().to_vec())
}

/// Runs the tour for `seconds` of the clock `now_ms` reports, drawing to
/// `screen`. `wait` is called with the time left in each 33 ms period.
pub fn tour(
    ui: &mut Ui,
    screen: &mut dyn Screen,
    seconds: u32,
    mut now_ms: impl FnMut() -> f64,
    mut wait: impl FnMut(Duration),
    device: &str,
) -> Result<Report, String> {
    let (mut render, mut copy, mut flip, mut total) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut ticks, mut late, mut presses) = (0usize, 0usize, 0usize);
    let start = now_ms();
    let mut last = start;
    let mut next_press = 0usize;
    let mut lap = 0u32;
    // The first frame is always shown.
    let mut must_draw = true;
    loop {
        let tick_start = now_ms();
        let elapsed = tick_start - start;
        if elapsed >= f64::from(seconds) * 1000.0 {
            break;
        }
        // Presses that have come due.
        loop {
            if next_press == TOUR.len() {
                if elapsed >= f64::from((lap + 1) * TOUR_MS) {
                    lap += 1;
                    next_press = 0;
                }
                break;
            }
            let (at, button, press) = TOUR[next_press];
            if elapsed < f64::from(lap * TOUR_MS + at) {
                break;
            }
            ui.walk(button, press);
            presses += 1;
            next_press += 1;
        }

        let step = (tick_start - last).round().max(0.0) as u32;
        last = tick_start;
        let changed = ui.advance(step.max(1)) || must_draw;
        let rendered = now_ms();
        ticks += 1;
        if changed {
            must_draw = false;
            let (copied, flipped) = screen.present(ui.frame())?;
            let took = rendered - tick_start + (copied + flipped).as_secs_f64() * 1000.0;
            render.push(rendered - tick_start);
            copy.push(copied.as_secs_f64() * 1000.0);
            flip.push(flipped.as_secs_f64() * 1000.0);
            total.push(took);
            late += usize::from(took > ON_TIME_MS);
        }
        let used = Duration::from_secs_f64((now_ms() - tick_start).max(0.0) / 1000.0);
        wait(FRAME.saturating_sub(used));
    }
    Ok(Report {
        device: device.to_string(),
        panel: screen.describe(),
        seconds: (now_ms() - start) / 1000.0,
        ticks,
        frames: total.len(),
        render: spread(&render),
        copy: spread(&copy),
        flip: spread(&flip),
        total: spread(&total),
        late,
        presses,
        press_to_shown: Spread::default(),
        press_samples: 0,
        touch_every: 0.0,
        kinds: Vec::new(),
        slow: Vec::new(),
        ending: None,
    })
}

/// The time of day in a log, from the wall clock in ms: `22:57:30.412`.
fn time_of_day(wall_ms: f64, ahead_s: i32) -> String {
    let day = (wall_ms as i64 + i64::from(ahead_s) * 1000).rem_euclid(86_400_000);
    let (s, ms) = (day / 1000, day % 1000);
    format!("{}:{:02}:{:02}.{ms:03}", s / 3600, s / 60 % 60, s % 60)
}

/// The interface driven by real keys for up to `seconds`, drawing to `screen`.
///
/// `now_ms` is a steady clock for pacing; `wall_ms` is the wall clock, the
/// one key edges are stamped with. Holding both volume keys ends it early.
///
/// Without `seconds` it goes on until the listener turns the player off, and
/// of what they press only Power is logged, with the time: the screen was
/// seen to go off by itself, and it could not be told whether the button or
/// DACOS did it (2026-12-22).
/// Every edge is passed to `log` as text, but for what is done on the
/// keyboard: where a finger went there is what it typed, and that is a
/// password.
#[allow(clippy::too_many_arguments)]
pub fn live(
    ui: &mut Ui,
    screen: &mut dyn Screen,
    keys: &mut dyn KeySource,
    touches: &mut dyn TouchSource,
    seconds: Option<u32>,
    mut now_ms: impl FnMut() -> f64,
    mut wall_ms: impl FnMut() -> f64,
    mut wait: impl FnMut(Duration),
    mut log: impl FnMut(&str),
    device: &str,
) -> Result<Report, String> {
    let (mut render, mut copy, mut flip, mut total) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut latency = Vec::new();
    let (mut ticks, mut late, mut presses) = (0usize, 0usize, 0usize);
    let mut frames = 0usize;
    let mut detector = PressDetector::new();
    let (mut volume_up, mut volume_down) = (false, false);
    // The key edge the next frame answers, if any.
    let mut answering: Option<f64> = None;
    let start = now_ms();
    let mut last = start;
    let mut must_draw = true;
    let mut kinds: Vec<Kind> = Vec::new();
    let mut slow: Vec<Slow> = Vec::new();
    let (mut moves, mut moved_at): (Vec<f64>, Option<f64>) = (Vec::new(), None);
    let mut began = false;
    let mut lit = true;
    // The screen is on, or off with the song on it: as last logged.
    let mut shown = (true, false);
    // What switched the screen last.
    let mut cause = "DACOS";
    // The screen has come on from the song, and how many pictures it has been
    // sent since. The one it comes to rest with is yet to come.
    let mut from_song: Option<usize> = None;
    // The last picture was black all over, which none should be.
    let mut black = false;
    // Since when Power is held.
    let mut power_down: Option<f64> = None;
    let mut brightness = ui.app().brightness();
    let mut quiet = crate::memory::Quiet::default();
    // Since when it is at a level that has not been kept.
    let mut unkept: Option<f64> = None;
    // How bright the light is: less than that just before the screen goes off.
    let mut light = ui.app().light();
    // The finger went down on the keyboard.
    let mut typed = false;
    let mut at_foot = None;
    let typing = |ui: &Ui| matches!(ui.app().page(), dacos_ui_model::Page::Keyboard(_));
    loop {
        let tick_start = now_ms();
        let before = cost::so_far();
        if seconds.is_some_and(|s| tick_start - start >= f64::from(s) * 1000.0) {
            log("time is up");
            break;
        }
        for edge in keys.edges() {
            if edge.remote {
                // A press on headphones is acted on as it goes down.
                let remote = remote_for(edge.code);
                if edge.down {
                    log(&format!("headphones: key {} -> {remote:?}", edge.code));
                }
                let command = match remote {
                    _ if !edge.down => None,
                    Some(Remote::Toggle) => Some(Command::PlayPause),
                    Some(Remote::Stop) if ui.app().player_state().playing => {
                        Some(Command::PlayPause)
                    }
                    Some(Remote::Next) => Some(Command::NextTrack),
                    Some(Remote::Previous) => Some(Command::PreviousTrack),
                    Some(Remote::Stop) | None => None,
                };
                if let Some(command) = command {
                    presses += 1;
                    ui.command(command);
                }
                continue;
            }
            let button = button_for(edge.code);
            if !typing(ui) && seconds.is_some() {
                log(&format!(
                    "key {} {} -> {}",
                    edge.code,
                    if edge.down { "down" } else { "up" },
                    button.map_or("not one of the six".to_string(), |b| format!("{b:?}"))
                ));
            }
            let Some(button) = button else { continue };
            match button {
                Button::VolumeUp => volume_up = edge.down,
                Button::VolumeDown => volume_down = edge.down,
                _ => {}
            }
            if button == Button::Power {
                if edge.down {
                    power_down = Some(edge.at_ms);
                } else {
                    let ahead = ui.app().clock().map_or(0, |clock| clock.offset_s);
                    let held = match power_down.take() {
                        Some(down) => format!("held {:.0} ms", edge.at_ms - down),
                        None => "not seen going down".to_string(),
                    };
                    let signals = match keys.power_signals() {
                        Some(count) => format!("; {count} signals so far"),
                        None => String::new(),
                    };
                    log(&format!(
                        "{} Power let go, {held}, noticed after {:.0} ms{signals}",
                        time_of_day(edge.at_ms, ahead),
                        wall_ms() - edge.at_ms,
                    ));
                }
            }
            let was_on = ui.app().screen_on();
            let press = if edge.down {
                presses += 1;
                detector.down(button, tick_start as u64)
            } else {
                detector.up(button)
            };
            if let Some(press) = press {
                ui.button(button, press);
                answering.get_or_insert(edge.at_ms);
            }
            if ui.app().screen_on() != was_on {
                cause = "a button";
            }
        }
        if volume_up && volume_down && seconds.is_some() {
            log("both volume keys held: ending");
            break;
        }
        for contact in touches.contacts() {
            // Where the mini player is, and a little over it: which swipes
            // there are not taken as meant can only be told from this. Not
            // on the keyboard, whose keys are nobody's business.
            match contact.kind {
                dacos_ui::Touch::Down => {
                    let foot = seconds.is_none()
                        && contact.y >= dacos_ui::HEIGHT as f32 - FOOT
                        && !typing(ui);
                    at_foot = foot.then(|| (contact, ui.app().player_state().queue_index));
                }
                dacos_ui::Touch::Move => {}
                dacos_ui::Touch::Up => {
                    if let Some((from, song)) = at_foot.take()
                        && (contact.x - from.x).abs().max((contact.y - from.y).abs()) > 10.0
                    {
                        let ahead = ui.app().clock().map_or(0, |clock| clock.offset_s);
                        log(&format!(
                            "{} a finger from {:.0},{:.0} to {:.0},{:.0} in {:.0} ms, at song {} of {}",
                            time_of_day(contact.at_ms, ahead),
                            from.x,
                            from.y,
                            contact.x,
                            contact.y,
                            contact.at_ms - from.at_ms,
                            song + 1,
                            ui.app().player_state().queue_len,
                        ));
                    }
                }
            }
            if contact.kind == dacos_ui::Touch::Move {
                if let Some(before) = moved_at.replace(contact.at_ms) {
                    note(&mut moves, contact.at_ms - before);
                }
            } else {
                moved_at = None;
                if contact.kind == dacos_ui::Touch::Down {
                    typed = typing(ui);
                }
                if !typed && !typing(ui) && seconds.is_some() {
                    log(&format!(
                        "touch {:?} at {:.0},{:.0}",
                        contact.kind, contact.x, contact.y
                    ));
                }
            }
            if contact.kind == dacos_ui::Touch::Down {
                presses += 1;
                answering.get_or_insert(contact.at_ms);
            }
            let was_on = ui.app().screen_on();
            ui.touch(contact.kind, contact.x, contact.y);
            if ui.app().screen_on() != was_on {
                cause = "a touch";
            }
        }
        for (button, press) in detector.poll(tick_start as u64) {
            ui.button(button, press);
        }
        if let Some(ending) = ui.app().ending() {
            log(&format!("{ending:?} chosen"));
            if let Err(why) = screen.stay_dark() {
                log(&format!("the screen's power: {why}"));
            }
            break;
        }

        let mut step = (tick_start - last).round().max(0.0) as u32;
        if began {
            // A motion's first frame draws a whole new screen. Whatever that
            // took beyond a frame's time is not counted, or the motion would
            // jump ahead on its second.
            step = step.min(BEAT_MS);
        }
        last = tick_start;
        let on = ui.app().screen_on();
        if on && shown == (false, true) {
            // Nor is the time before Power was seen: a loop that was held up
            // by then would find the way from the song already over, and
            // send the panel a single picture for it.
            step = step.min(BEAT_MS);
            from_song = Some(0);
        } else if !on {
            from_song = None;
        }
        // Off but for the song, the panel goes on showing that. It is not
        // put out while the song is still to be drawn, nor lit before.
        let song = !on && (ui.shows_song() || (lit && ui.app().staying_song().is_some()));
        let mut say = None;
        if (on, song) != shown {
            shown = (on, song);
            let what = match shown {
                (true, _) => "screen on",
                (_, true) => "the song on a dark screen",
                _ => "screen off",
            };
            let ahead = ui.app().clock().map_or(0, |clock| clock.offset_s);
            let time = time_of_day(wall_ms(), ahead);
            say = Some(format!("{time} {what}: {cause}"));
            cause = "DACOS";
        }
        if (on || song) != lit {
            lit = on || song;
            must_draw |= lit;
            if let Err(why) = screen.power(lit) {
                log(&format!("the screen's power: {why}"));
            }
            // It comes on again as bright as it was before it was dimmed,
            // or as bright as the song is to be. Set now, it is not seen to change.
            let next = if song {
                ui.app().song_light()
            } else {
                ui.app().light()
            };
            if !on && light != next {
                light = next;
                let _ = screen.brightness(light);
            }
        }
        // Only now: the log is on the card, which may take its time.
        if let Some(line) = say {
            log(&line);
        }
        crate::listening::is_free(
            ui.app().screen_on(),
            ui.app().player_state().playing,
            ui.app().charge().is_some_and(|charge| charge.plugged),
        );
        if quiet.is_due(on, tick_start)
            && let Some((kb, ms)) = crate::memory::give_back()
        {
            log(&format!("{kb} KB of memory given back in {ms:.1} ms"));
        }
        // While it is off time still passes (the music, the volume), but
        // there is nothing to show a picture on.
        let changed = (ui.advance(step.max(1)) || must_draw) && lit;
        if on && !ui.app().screen_on() {
            cause = "left alone";
        }
        // It goes off by itself just now, and has been drawn black: that is
        // not to be seen, as the light is still on.
        let goes_off = !ui.app().screen_on() && ui.app().staying_song().is_none();
        let changed = changed && !goes_off;
        began = changed && ui.motion_began();
        let rendered = now_ms();
        let spent = cost::so_far().since(before);
        ticks += 1;
        if changed {
            must_draw = false;
            let is_black = ui.frame().iter().all(|&pixel| pixel == 0);
            if is_black && !black {
                let ahead = ui.app().clock().map_or(0, |clock| clock.offset_s);
                let time = time_of_day(wall_ms(), ahead);
                log(&format!("{time} a black picture on a lit screen"));
            }
            black = is_black;
            let (copied, flipped) = screen.present(ui.frame())?;
            if let Some((track, bare)) = ui.dark_song() {
                // The only picture for minutes: it has to arrive.
                screen.send_again()?;
                let without = if bare { ", its cover to come" } else { "" };
                log(&format!("on the dark screen: track {track}{without}"));
            }
            if let Some(sent) = &mut from_song {
                *sent += 1;
                if !ui.is_animating() {
                    // Maybe the last for long, and the panel may not show one
                    // that none follows: the song would stay on it.
                    screen.send_again()?;
                    log(&format!("  woken from the song in {sent} pictures"));
                    from_song = None;
                }
            }
            let took = rendered - tick_start + (copied + flipped).as_secs_f64() * 1000.0;
            if let Some(pressed_at) = answering.take() {
                let waited = wall_ms() - pressed_at;
                // Not of a press that set the clock: that was years ago.
                if (0.0..60_000.0).contains(&waited) {
                    let sending = screen.sending().as_secs_f64() * 1000.0;
                    note(&mut latency, waited + sending);
                }
            }
            frames += 1;
            note(&mut render, rendered - tick_start);
            note(&mut copy, copied.as_secs_f64() * 1000.0);
            note(&mut flip, flipped.as_secs_f64() * 1000.0);
            note(&mut total, took);
            let was_late = took > ON_TIME_MS;
            late += usize::from(was_late);
            let name = ui.doing();
            let at = kinds.iter().position(|k| k.name == name);
            let at = at.unwrap_or_else(|| {
                kinds.push(Kind {
                    name,
                    ..Kind::default()
                });
                kinds.len() - 1
            });
            kinds[at].count(took, was_late);
            if took > SLOW_MS && slow.len() < 100 {
                slow.push(Slow {
                    at_s: (tick_start - start) / 1000.0,
                    name,
                    took,
                    render: rendered - tick_start,
                    cost: spent,
                });
            }
        } else if !on || !ui.is_animating() {
            // A press that changed nothing on screen has no frame to wait for.
            answering = None;
        }
        // The light follows the bar.
        let wanted = ui.app().brightness();
        if wanted != brightness {
            brightness = wanted;
            unkept = Some(tick_start);
        } else if unkept.is_some_and(|since| tick_start - since >= KEEP_AFTER_MS) {
            unkept = None;
            log(&format!("brightness {brightness}"));
            if let Err(why) = screen.keep_brightness(brightness) {
                log(&format!("the brightness cannot be kept: {why}"));
            }
        }
        // The song's as soon as Power is pressed, also while its cover is
        // waited for, so that the press is seen to do something. There it
        // follows a finger on the edge.
        let due = if lit && (song || ui.shows_song()) {
            ui.app().song_light()
        } else if !ui.app().screen_on() {
            // Not up again for the moment before it goes off.
            light
        } else if ui.app().dimmed() {
            ui.app().dimmed_light()
        } else if let Some(light) = ui.waking_light() {
            light
        } else {
            ui.app().light()
        };
        if due != light {
            light = due;
            if let Err(why) = screen.brightness(due) {
                log(&format!("the brightness: {why}"));
            }
        }
        // Keys are looked at more often than frames are due, so a press
        // waits at most a few milliseconds before it is acted on.
        let used = Duration::from_secs_f64((now_ms() - tick_start).max(0.0) / 1000.0);
        wait(if on { KEY_POLL } else { KEY_POLL_OFF }.saturating_sub(used));
    }
    if unkept.is_some()
        && let Err(why) = screen.keep_brightness(brightness)
    {
        log(&format!("the brightness cannot be kept: {why}"));
    }
    moves.sort_by(f64::total_cmp);
    Ok(Report {
        device: device.to_string(),
        panel: screen.describe(),
        seconds: (now_ms() - start) / 1000.0,
        ticks,
        frames,
        render: spread(&render),
        copy: spread(&copy),
        flip: spread(&flip),
        total: spread(&total),
        late,
        presses,
        press_to_shown: spread(&latency),
        press_samples: latency.len(),
        touch_every: moves.get(moves.len() / 2).copied().unwrap_or(0.0),
        kinds,
        slow,
        ending: ui.app().ending(),
    })
}

#[cfg(target_os = "linux")]
mod panel {
    //! The Linux framebuffer (`/dev/fb0`): two pages, drawn to in turn.
    //!
    //! The panel has a memory of its own, and a page flip sends it a page.
    //! That takes 16.8 ms whenever it is asked for (there is no beat it
    //! waits for; measured 2026-12-19), and the kernel holds the caller for
    //! all of it while the processor has nothing to do. So the flips are
    //! made by a thread of their own, and the next frame is drawn meanwhile:
    //! a frame made in less than 16.8 ms then follows the last one without
    //! a gap, 60 a second, where drawing and sending in turn gave 40.
    //!
    //! That thread goes before all others, or the music would hold it up by
    //! some milliseconds at every other frame. It asks for little: 0.4 ms of
    //! the processor a frame.

    use std::fs::{File, OpenOptions};
    use std::os::fd::AsRawFd;
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use dacos_ui::{HEIGHT, WIDTH};
    use dacos_ui_model::light_for;

    use super::Screen;
    use crate::light::{self, Light};

    const FBIOGET_VSCREENINFO: u32 = 0x4600;
    const FBIOGET_FSCREENINFO: u32 = 0x4602;
    const FBIOPAN_DISPLAY: u32 = 0x4606;

    #[repr(C)]
    #[derive(Debug, Default, Clone, Copy)]
    struct Bitfield {
        offset: u32,
        length: u32,
        msb_right: u32,
    }

    /// `struct fb_var_screeninfo` from `linux/fb.h`.
    #[repr(C)]
    #[derive(Debug, Default, Clone, Copy)]
    struct Var {
        xres: u32,
        yres: u32,
        xres_virtual: u32,
        yres_virtual: u32,
        xoffset: u32,
        yoffset: u32,
        bits_per_pixel: u32,
        grayscale: u32,
        red: Bitfield,
        green: Bitfield,
        blue: Bitfield,
        transp: Bitfield,
        nonstd: u32,
        activate: u32,
        height: u32,
        width: u32,
        accel_flags: u32,
        pixclock: u32,
        left_margin: u32,
        right_margin: u32,
        upper_margin: u32,
        lower_margin: u32,
        hsync_len: u32,
        vsync_len: u32,
        sync: u32,
        vmode: u32,
        rotate: u32,
        colorspace: u32,
        reserved: [u32; 4],
    }

    /// `struct fb_fix_screeninfo` from `linux/fb.h`.
    #[repr(C)]
    #[derive(Debug, Default, Clone, Copy)]
    struct Fix {
        id: [u8; 16],
        smem_start: libc::c_ulong,
        smem_len: u32,
        kind: u32,
        type_aux: u32,
        visual: u32,
        xpanstep: u16,
        ypanstep: u16,
        ywrapstep: u16,
        line_length: u32,
        mmio_start: libc::c_ulong,
        mmio_len: u32,
        accel: u32,
        capabilities: u16,
        reserved: [u16; 2],
    }

    /// What the panel takes for one page.
    const SENDING: Duration = Duration::from_micros(16_800);

    /// How many more times a panel that has just been woken is sent its
    /// first picture before the light comes on. The light after one sending
    /// still showed the dots it wakes up with.
    const AGAIN: usize = 3;

    pub struct Panel {
        /// The thread that flips: where each flip is asked for, by the row
        /// its page starts at, and where it says how it went.
        flips: Option<Sender<u32>>,
        flipped: Receiver<Result<Instant, String>>,
        thread: Option<JoinHandle<()>>,
        /// Flips asked for and not heard of since.
        sending: usize,
        name: String,
        memory: *mut u8,
        length: usize,
        stride: usize,
        pages: usize,
        showing: usize,
        /// What the screen held, and which page it showed, to put back.
        before: Vec<u8>,
        before_yoffset: u32,
        light: Light,
        /// It is to be left off at the end.
        dark: bool,
        /// Where the brightness is remembered, if it is.
        brightness_file: Option<PathBuf>,
    }

    fn ioctl<T>(file: &File, request: u32, arg: &mut T, what: &str) -> Result<(), String> {
        // SAFETY: `arg` is a live, exclusively borrowed struct of the type
        // this request reads or fills, laid out as the kernel declares it.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), request as _, arg as *mut T) };
        if result < 0 {
            return Err(format!("{what}: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }

    impl Panel {
        pub fn open(path: &std::path::Path) -> Result<Panel, String> {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let mut var = Var::default();
            let mut fix = Fix::default();
            ioctl(
                &file,
                FBIOGET_VSCREENINFO,
                &mut var,
                "reading the screen mode",
            )?;
            ioctl(
                &file,
                FBIOGET_FSCREENINFO,
                &mut fix,
                "reading the screen layout",
            )?;
            let rgb565 = var.bits_per_pixel == 16
                && (var.red.offset, var.red.length) == (11, 5)
                && (var.green.offset, var.green.length) == (5, 6)
                && (var.blue.offset, var.blue.length) == (0, 5);
            if (var.xres as usize, var.yres as usize) != (WIDTH, HEIGHT) || !rgb565 {
                return Err(format!(
                    "the screen is {}x{} at {} bits (red {}/{}, green {}/{}, blue {}/{}); \
                     this needs {WIDTH}x{HEIGHT} in 16-bit 5-6-5",
                    var.xres,
                    var.yres,
                    var.bits_per_pixel,
                    var.red.length,
                    var.red.offset,
                    var.green.length,
                    var.green.offset,
                    var.blue.length,
                    var.blue.offset
                ));
            }
            let stride = fix.line_length as usize;
            let pages = (var.yres_virtual as usize / HEIGHT).max(1);
            let length = stride * HEIGHT * pages;
            if stride < WIDTH * 2 || (fix.smem_len as usize) < length {
                return Err(format!(
                    "the screen's memory is {} bytes with {stride} a row; {length} are needed",
                    fix.smem_len
                ));
            }
            // SAFETY: a shared mapping of `length` bytes of the framebuffer
            // device, which is at least that long (checked above). The
            // result is checked before use and unmapped in `drop`.
            let memory = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    length,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    file.as_raw_fd(),
                    0,
                )
            };
            if memory == libc::MAP_FAILED {
                return Err(format!(
                    "mapping the screen's memory: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let memory = memory.cast::<u8>();
            // SAFETY: `memory` points at `length` mapped, readable bytes.
            let before = unsafe { std::slice::from_raw_parts(memory, length) }.to_vec();
            let name = String::from_utf8_lossy(&fix.id)
                .trim_end_matches('\0')
                .to_string();
            let mut light = Light::new();
            if let Err(why) = light.take_over() {
                println!("waking the panel: {why}");
            }
            let (flips, asked) = channel::<u32>();
            let (tell, flipped) = channel();
            let thread = std::thread::Builder::new()
                .name("panel".into())
                .spawn(move || {
                    crate::run::at_once();
                    for yoffset in asked {
                        let mut var = var;
                        var.xoffset = 0;
                        var.yoffset = yoffset;
                        let went = ioctl(&file, FBIOPAN_DISPLAY, &mut var, "flipping the page");
                        if tell.send(went.map(|()| Instant::now())).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|e| format!("starting the panel's thread: {e}"))?;
            Ok(Panel {
                flips: Some(flips),
                flipped,
                thread: Some(thread),
                sending: 0,
                name,
                memory,
                length,
                stride,
                pages,
                showing: (var.yoffset as usize / HEIGHT).min(pages - 1),
                before,
                before_yoffset: var.yoffset,
                light,
                dark: false,
                brightness_file: None,
            })
        }

        /// Takes up the brightness kept in `file`, and keeps it there from
        /// now on. Without one the light stays as it is. Returns the level.
        pub fn remembering_brightness(&mut self, file: PathBuf) -> u8 {
            let kept = std::fs::read_to_string(&file).ok();
            let kept = kept.and_then(|text| text.trim().parse::<u8>().ok());
            self.brightness_file = Some(file);
            let Some(level) = kept.filter(|&level| level <= 100) else {
                return light::bar_of(self.light.wanted());
            };
            if let Err(why) = self.light.set(light::strength_of(light_for(level))) {
                println!("the brightness: {why}");
            }
            level
        }

        /// Asks for the page that starts at row `yoffset` to be sent, after
        /// whatever is being sent now.
        fn flip_to(&mut self, yoffset: u32) -> Result<(), String> {
            if !self.flips.as_ref().is_some_and(|f| f.send(yoffset).is_ok()) {
                return Err(Self::gone());
            }
            self.sending += 1;
            Ok(())
        }

        /// Waits until no more than `left` pages are still to be sent.
        /// Returns when the last one it waited for was, if any.
        fn settle(&mut self, left: usize) -> Result<Option<Instant>, String> {
            let mut sent = None;
            while self.sending > left {
                self.sending -= 1;
                sent = Some(self.flipped.recv().map_err(|_| Self::gone())??);
            }
            Ok(sent)
        }

        /// Gives a panel that was just woken its light, once the page at row
        /// `yoffset`, which is on its way, is surely there to be seen. What
        /// each sending took goes to the log: it tells whether the panel was
        /// taking pictures yet.
        fn light_up(&mut self, yoffset: u32) -> Result<(), String> {
            self.settle(0)?;
            let mut took = Vec::new();
            for _ in 0..AGAIN {
                let start = Instant::now();
                self.flip_to(yoffset)?;
                self.settle(0)?;
                took.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "  light on after {AGAIN} more sendings, in ms: {took:.1?}; it was at {:?}",
                self.light.strength()
            );
            // A light that does not come on is no reason to stop the music.
            if let Err(why) = self.light.shine() {
                println!("  the light: {why}");
            }
            Ok(())
        }

        fn gone() -> String {
            "the panel's thread is gone".into()
        }
    }

    // SAFETY: the pointer is to a mapping of the screen's memory that this
    // value alone owns. Nothing about it belongs to the thread that made it,
    // so the panel can be handed to another thread (the start-up film is
    // drawn from one) as long as only one has it at a time, which `&mut`
    // already sees to.
    unsafe impl Send for Panel {}

    impl Screen for Panel {
        fn present(&mut self, frame: &[u16]) -> Result<(Duration, Duration), String> {
            if frame.len() != WIDTH * HEIGHT {
                return Err(format!("a frame of {} pixels", frame.len()));
            }
            let mut waited = Duration::ZERO;
            if self.pages == 1 {
                let start = Instant::now();
                self.settle(0)?;
                waited = start.elapsed();
            }
            // Draw to the page that is not being sent.
            let page = (self.showing + 1) % self.pages;
            let start = Instant::now();
            // SAFETY: the mapping is `length` bytes long and nothing else in
            // this process refers to it while this slice lives.
            let memory = unsafe { std::slice::from_raw_parts_mut(self.memory, self.length) };
            let base = page * HEIGHT * self.stride;
            for (y, row) in frame.chunks_exact(WIDTH).enumerate() {
                let out = &mut memory[base + y * self.stride..][..WIDTH * 2];
                for (bytes, pixel) in out.chunks_exact_mut(2).zip(row) {
                    bytes.copy_from_slice(&pixel.to_le_bytes());
                }
            }
            // It is handed over before waiting for the one ahead of it, so
            // that the panel's thread goes from one to the next by itself,
            // however late this one wakes up.
            self.flip_to((page * HEIGHT) as u32)?;
            self.showing = page;
            let handed = Instant::now();
            if let Some(sent) = self.settle(1)? {
                waited += sent.saturating_duration_since(handed);
            }
            if self.light.is_due() {
                self.light_up((page * HEIGHT) as u32)?;
            }
            Ok((handed - start, waited))
        }

        fn sending(&self) -> Duration {
            SENDING
        }

        fn send_again(&mut self) -> Result<(), String> {
            for _ in 0..AGAIN {
                self.flip_to((self.showing * HEIGHT) as u32)?;
            }
            Ok(())
        }

        fn brightness(&mut self, level: u8) -> Result<(), String> {
            self.light.set(light::strength_of(level))
        }

        fn keep_brightness(&mut self, level: u8) -> Result<(), String> {
            let Some(file) = &self.brightness_file else {
                return Ok(());
            };
            std::fs::write(file, level.to_string()).map_err(|e| format!("{}: {e}", file.display()))
        }

        fn power(&mut self, on: bool) -> Result<(), String> {
            if on {
                let start = Instant::now();
                let woken = self.light.wake();
                println!(
                    "  panel woken in {:.1} ms; the light is at {:?}",
                    start.elapsed().as_secs_f64() * 1000.0,
                    self.light.strength()
                );
                return woken;
            }
            // A panel that sleeps refuses a page still on its way.
            self.settle(0)?;
            self.light.off()
        }

        fn stay_dark(&mut self) -> Result<(), String> {
            self.dark = true;
            self.power(false)
        }

        fn describe(&self) -> String {
            format!(
                "{}, {}x{}, 16-bit, {} pages, {} bytes a row",
                self.name, WIDTH, HEIGHT, self.pages, self.stride
            )
        }
    }

    impl Drop for Panel {
        fn drop(&mut self) {
            // Put back what was there, once nothing is being sent, and with
            // the screen on, however it was left.
            let _ = self.settle(0);
            if !self.dark {
                let _ = self.light.wake();
                // SAFETY: as in `present`.
                let memory = unsafe { std::slice::from_raw_parts_mut(self.memory, self.length) };
                memory.copy_from_slice(&self.before);
                let _ = self.flip_to(self.before_yoffset);
                let _ = self.settle(0);
                if self.light.is_due() {
                    let _ = self.light_up(self.before_yoffset);
                    // Even if it could not be sent.
                    let _ = self.light.shine();
                }
                let _ = self.light.give_back();
            }
            self.flips = None;
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            // SAFETY: `memory` came from `mmap` with this length and is not
            // used after this.
            unsafe { libc::munmap(self.memory.cast(), self.length) };
        }
    }
}

/// Runs the demo on the framebuffer at `device` for `seconds`.
#[cfg(target_os = "linux")]
pub fn run(device: &std::path::Path, seconds: u32) -> Result<Report, String> {
    use std::time::Instant;

    let mut ui = interface()?;
    let mut screen = panel::Panel::open(device)?;
    let clock = Instant::now();
    tour(
        &mut ui,
        &mut screen,
        seconds,
        || clock.elapsed().as_secs_f64() * 1000.0,
        std::thread::sleep,
        &device.display().to_string(),
    )
}

/// Runs the interface on the framebuffer at `device`, driven by the player's
/// own buttons, for up to `seconds`.
#[cfg(target_os = "linux")]
pub fn run_live(device: &std::path::Path, seconds: u32) -> Result<Report, String> {
    let mut ui = interface()?;
    run_live_with(&mut ui, device, seconds)
}

/// The same for an interface built elsewhere.
#[cfg(target_os = "linux")]
pub fn run_live_with(
    ui: &mut Ui,
    device: &std::path::Path,
    seconds: u32,
) -> Result<Report, String> {
    let mut screen = panel::Panel::open(device)?;
    run_live_on(ui, &mut screen, device, Some(seconds), &mut || ())
}

/// The panel, opened. When it is dropped the screen goes back to what it
/// showed before.
#[cfg(target_os = "linux")]
pub fn open_panel(device: &std::path::Path) -> Result<panel::Panel, String> {
    panel::Panel::open(device)
}

/// The panel as a screen that can be handed about.
pub fn open_screen(device: &std::path::Path) -> Result<Box<dyn Screen>, String> {
    #[cfg(target_os = "linux")]
    return Ok(Box::new(panel::Panel::open(device)?));
    #[cfg(not(target_os = "linux"))]
    Err(format!("no panel at {} on this system", device.display()))
}

/// The same on a panel already open (`dacos run`, which has shown the
/// start-up film on it).
#[cfg(target_os = "linux")]
pub fn run_live_on(
    ui: &mut Ui,
    screen: &mut dyn Screen,
    device: &std::path::Path,
    seconds: Option<u32>,
    runs_well: &mut dyn FnMut(),
) -> Result<Report, String> {
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    /// This long without ending or hanging is well enough for a version
    /// that is on trial (docs/update-plan.md §5).
    const WELL: Duration = Duration::from_secs(60);

    let mut keys = crate::keys::Keys::open()?;
    println!("buttons: {}", keys.describe());
    // Without the touch panel it still runs, on the buttons alone.
    let mut touches: Box<dyn TouchSource> = match crate::touch::Panel::open() {
        Ok(panel) => {
            println!("touch: {}", panel.describe());
            Box::new(panel)
        }
        Err(why) => {
            println!("no touch ({why})");
            Box::new(crate::touch::NoTouch)
        }
    };
    let clock = Instant::now();
    let mut said = false;
    live(
        ui,
        screen,
        &mut keys,
        touches.as_mut(),
        seconds,
        || clock.elapsed().as_secs_f64() * 1000.0,
        || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
        },
        |pause| {
            // Here and not in a thread of its own: that would say it of a
            // screen that has stopped.
            if !said && clock.elapsed() >= WELL {
                said = true;
                runs_well();
            }
            std::thread::sleep(pause);
        },
        |line| println!("  {line}"),
        &device.display().to_string(),
    )
}

#[cfg(not(target_os = "linux"))]
pub fn run_live(_device: &std::path::Path, _seconds: u32) -> Result<Report, String> {
    Err("fbdemo draws to a Linux framebuffer; on this system use the simulator (dacos-sim)".into())
}

#[cfg(not(target_os = "linux"))]
pub fn run(_device: &std::path::Path, _seconds: u32) -> Result<Report, String> {
    Err("fbdemo draws to a Linux framebuffer; on this system use the simulator (dacos-sim)".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_ui_model::Page;
    use std::cell::Cell;

    struct Counting {
        frames: usize,
        last: Vec<u16>,
    }

    impl Screen for Counting {
        fn present(&mut self, frame: &[u16]) -> Result<(Duration, Duration), String> {
            self.frames += 1;
            self.last = frame.to_vec();
            Ok((Duration::from_millis(2), Duration::from_millis(3)))
        }

        fn describe(&self) -> String {
            "a counter".into()
        }
    }

    #[test]
    fn the_tour_goes_through_the_interface_and_comes_home() {
        let mut ui = interface().unwrap();
        let mut screen = Counting {
            frames: 0,
            last: Vec::new(),
        };
        // A clock that moves only when the loop waits: 33 ms a tick, exactly.
        let clock = Cell::new(0.0f64);
        let report = tour(
            &mut ui,
            &mut screen,
            12,
            || clock.get(),
            |_| clock.set(clock.get() + 33.0),
            "test",
        )
        .unwrap();
        assert_eq!(report.presses, TOUR.len());
        assert_eq!(report.ticks, 364, "12 s at 33 ms a tick");
        assert_eq!(report.frames, screen.frames);
        assert!(
            report.frames > 45 && report.frames < report.ticks,
            "it draws the animations and rests in between: {} frames",
            report.frames
        );
        assert_eq!((report.copy.mean, report.flip.mean), (2.0, 3.0));
        // After the two long presses it is back on the home list.
        match ui.app().page() {
            Page::List(list) => assert_eq!(list.title, "Today"),
            _ => panic!("still on Now Playing"),
        }
        assert_eq!(screen.last, ui.frame());
        assert!(report.to_text().contains("frames drawn"));
    }

    #[test]
    fn the_film_runs_until_dacos_is_ready_and_ends_on_the_logo() {
        use dacos_ui::boot::{BLOOM_MS, HOLD_MS, LOOP_MS, STEP_MS};

        let mut screen = Counting {
            frames: 0,
            last: Vec::new(),
        };
        // A clock that moves only when the loop waits, 33 ms a tick. DACOS
        // is ready three seconds in: in the second round, as the third petal
        // is being drawn.
        let clock = Cell::new(0.0f64);
        let ready = AtomicBool::new(false);
        let give_up = AtomicBool::new(false);
        let last = boot(
            &mut screen,
            &ready,
            &give_up,
            || clock.get(),
            |_| {
                clock.set(clock.get() + 33.0);
                if clock.get() >= 3000.0 {
                    ready.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap();
        // That petal is finished, the rest are drawn in, the logo is held.
        let end = (LOOP_MS + 3 * STEP_MS + BLOOM_MS + HOLD_MS) as f64;
        assert!(
            clock.get() >= end && clock.get() < end + 66.0,
            "ended at {} ms, {end} expected",
            clock.get()
        );
        assert_eq!(last, screen.last, "the last frame shown is handed on");
        let mut whole = Boot::new();
        whole.finish();
        whole.advance(10_000);
        assert_eq!(last, whole.frame(), "and it is the whole logo");
        // It rests between petals and while the logo is held.
        let ticks = (clock.get() / 33.0) as usize;
        assert!(
            screen.frames > 60 && screen.frames < ticks,
            "{} frames in {ticks} ticks",
            screen.frames
        );

        // A start that failed stops the film where it is.
        let clock = Cell::new(0.0f64);
        let give_up = AtomicBool::new(false);
        boot(
            &mut screen,
            &AtomicBool::new(false),
            &give_up,
            || clock.get(),
            |_| {
                clock.set(clock.get() + 33.0);
                if clock.get() >= 500.0 {
                    give_up.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap();
        assert!(clock.get() < 600.0);
    }

    struct Script(Vec<(f64, u16, bool)>, std::rc::Rc<Cell<f64>>);

    impl KeySource for Script {
        fn edges(&mut self) -> Vec<crate::keys::Edge> {
            let now = self.1.get();
            let due: Vec<_> = self.0.iter().filter(|e| e.0 <= now).copied().collect();
            self.0.retain(|e| e.0 > now);
            due.into_iter()
                .map(|(at_ms, code, down)| crate::keys::Edge {
                    code,
                    down,
                    at_ms,
                    // Above 1000: from headphones.
                    remote: code >= 1000,
                })
                .map(|edge| crate::keys::Edge {
                    code: edge.code % 1000,
                    ..edge
                })
                .collect()
        }
    }

    /// The first row of each list chosen, until a song plays: of the first
    /// mix, or where there is none, of the first artist's first album.
    fn play_a_mix(ui: &mut Ui) {
        for _ in 0..4 {
            if *ui.app().page() == Page::NowPlaying {
                break;
            }
            ui.walk(Button::Play, Press::Short);
            ui.advance(1_000);
        }
        assert_eq!(*ui.app().page(), Page::NowPlaying);
    }

    /// A key on headphones, for a [`Script`].
    const HEADPHONES: u16 = 1000;

    #[test]
    fn headphones_buttons_are_the_transport_on_every_screen() {
        use crate::keys::{KEY_NEXTSONG, KEY_PAUSECD, KEY_PLAYCD, KEY_PLAYPAUSE, KEY_PREVIOUSSONG};
        use crate::keys::{KEY_STOPCD, KEY_VOLUMEDOWN, KEY_VOLUMEUP};

        let mut ui = interface().unwrap();
        play_a_mix(&mut ui);
        // Back to the mix's list with a long press of the player's own Play.
        // Then the headphones: Next twice, Previous once, pause, play and
        // stop by their words.
        // The player's own volume keys end it.
        let tap = |at: f64, code: u16| {
            [
                (at, HEADPHONES + code, true),
                (at + 80.0, HEADPHONES + code, false),
            ]
        };
        let keys = [
            vec![
                (1_200.0, KEY_PLAYPAUSE, true),
                (1_900.0, KEY_PLAYPAUSE, false),
            ],
            tap(2_500.0, KEY_NEXTSONG).to_vec(),
            tap(2_900.0, KEY_NEXTSONG).to_vec(),
            tap(3_300.0, KEY_PREVIOUSSONG).to_vec(),
            tap(3_700.0, KEY_PAUSECD).to_vec(),
            tap(4_100.0, KEY_PLAYCD).to_vec(),
            tap(4_500.0, KEY_STOPCD).to_vec(),
            tap(4_900.0, KEY_STOPCD).to_vec(),
            vec![
                (6_000.0, KEY_VOLUMEUP, true),
                (6_050.0, KEY_VOLUMEDOWN, true),
            ],
        ];
        let (_, report) = by_keys(&mut ui, keys.concat(), 60);
        // The list never moved.
        let Page::List(list) = ui.app().page() else {
            panic!("not on the list: {:?}", ui.app().page());
        };
        assert_eq!(list.focus, 0);
        let state = ui.app().player_state();
        assert!(!state.playing, "stopped, and the second stop did nothing");
        assert_eq!(state.queue_index, 1, "next, next, back one");
        // One of the player's own and six of the headphones' acted on, and
        // the two volume keys.
        assert_eq!(report.presses, 9, "{report:?}");
    }

    #[test]
    fn real_keys_are_the_musics_in_a_list_too() {
        use crate::keys::{KEY_PLAYPAUSE, KEY_PREVIOUSSONG, KEY_VOLUMEDOWN, KEY_VOLUMEUP};

        let mut ui = interface().unwrap();
        play_a_mix(&mut ui);
        ui.command(dacos_ui_model::Command::Back);
        ui.advance(1_000);
        let mut screen = Counting {
            frames: 0,
            last: Vec::new(),
        };
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        // The lower skip key (reported as "previous song") twice, quickly;
        // Play to pause; hold Play to go back; both volume keys to end.
        let mut keys = Script(
            vec![
                (100.0, KEY_PREVIOUSSONG, true),
                (160.0, KEY_PREVIOUSSONG, false),
                (300.0, KEY_PREVIOUSSONG, true),
                (360.0, KEY_PREVIOUSSONG, false),
                (600.0, KEY_PLAYPAUSE, true),
                (680.0, KEY_PLAYPAUSE, false),
                (2_000.0, KEY_PLAYPAUSE, true),
                (2_700.0, KEY_PLAYPAUSE, false),
                (4_000.0, KEY_VOLUMEUP, true),
                (4_050.0, KEY_VOLUMEDOWN, true),
            ],
            clock.clone(),
        );
        let mut lines = Vec::new();
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        let report = live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut crate::touch::NoTouch,
            Some(60),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |line| lines.push(line.to_string()),
            "test",
        )
        .unwrap();

        assert!(report.seconds < 5.0, "the volume keys ended it at 4 s");
        assert_eq!(report.presses, 6);
        assert!(
            lines.iter().any(|l| l == "key 165 down -> Next"),
            "{lines:?}"
        );
        assert_eq!(lines.last().unwrap(), "both volume keys held: ending");
        // The third song of the mix, paused, and from its list to Home.
        let state = ui.app().player_state();
        assert_eq!((state.queue_index, state.playing), (2, false));
        match ui.app().page() {
            Page::List(list) => {
                assert_eq!(list.title, "Today");
                let at = &list.rows[list.focus].title;
                assert_eq!(at, "Hard Bop", "no key moves in a list");
            }
            _ => panic!("on Now Playing"),
        }
        // The two songs, the short Play, and the first volume key, which
        // brings up the volume bar; the long press comes from the clock, not
        // from an edge, so it is not timed.
        assert_eq!(report.press_samples, 4, "{report:?}");
        assert!(report.press_to_shown.slowest < 40.0, "{report:?}");
        assert!(report.to_text().contains("press to picture"));
    }

    /// Writes down what it is told, in order.
    #[derive(Default)]
    struct Switched(Vec<&'static str>);

    impl Screen for Switched {
        fn present(&mut self, _frame: &[u16]) -> Result<(Duration, Duration), String> {
            if self.0.last() != Some(&"picture") {
                self.0.push("picture");
            }
            Ok((Duration::ZERO, Duration::ZERO))
        }

        fn power(&mut self, on: bool) -> Result<(), String> {
            self.0.push(if on { "on" } else { "off" });
            Ok(())
        }

        fn brightness(&mut self, _level: u8) -> Result<(), String> {
            self.0.push("set");
            Ok(())
        }

        fn keep_brightness(&mut self, _level: u8) -> Result<(), String> {
            self.0.push("kept");
            Ok(())
        }

        fn describe(&self) -> String {
            "a switch".into()
        }
    }

    #[test]
    fn power_turns_the_whole_screen_off_and_the_music_goes_on() {
        use crate::keys::{KEY_POWER, KEY_VOLUMEDOWN, KEY_VOLUMEUP};

        let mut ui = interface().unwrap();
        let mut screen = Switched::default();
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        play_a_mix(&mut ui);
        // The screen off, two steps of volume in the
        // dark, on again; off once more, and the end while it is off.
        let press = |at: f64, key: u16| [(at, key, true), (at + 60.0, key, false)];
        let mut keys = Script(
            [
                press(2_000.0, KEY_POWER),
                press(4_000.0, KEY_VOLUMEUP),
                press(4_300.0, KEY_VOLUMEUP),
                press(9_000.0, KEY_POWER),
                press(10_000.0, KEY_POWER),
                [
                    (11_000.0, KEY_VOLUMEUP, true),
                    (11_010.0, KEY_VOLUMEDOWN, true),
                ],
            ]
            .concat(),
            clock.clone(),
        );
        let volume = ui.app().player_state().volume;
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        let report = live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut crate::touch::NoTouch,
            Some(60),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |_| {},
            "test",
        )
        .unwrap();

        assert_eq!(
            screen.0,
            ["picture", "off", "on", "picture", "off"],
            "nothing is shown to a screen that is off, and it is woken first"
        );
        let state = ui.app().player_state();
        assert!(state.playing);
        assert!(state.position_ms > 9_000, "{} ms", state.position_ms);
        assert!(state.volume > volume, "the volume keys work in the dark");
        // Awake for about five seconds and a half of the eleven.
        assert!(report.ticks < 1_700, "{} ticks", report.ticks);
    }

    /// `ui` with a script of keys and nobody touching, until the script ends
    /// it or `seconds` have passed.
    fn by_keys(ui: &mut Ui, keys: Vec<(f64, u16, bool)>, seconds: u32) -> (Switched, Report) {
        by_hand(ui, keys, Vec::new(), seconds)
    }

    /// The same, with a finger too.
    fn by_hand(
        ui: &mut Ui,
        keys: Vec<(f64, u16, bool)>,
        touches: Vec<crate::touch::Contact>,
        seconds: u32,
    ) -> (Switched, Report) {
        let mut screen = Switched::default();
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let mut keys = Script(keys, clock.clone());
        let mut touches = Taps(touches, clock.clone());
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        let report = live(
            ui,
            &mut screen,
            &mut keys,
            &mut touches,
            Some(seconds),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |_| {},
            "test",
        )
        .unwrap();
        (screen, report)
    }

    #[test]
    fn the_log_says_when_power_was_pressed_and_why_the_screen_went_off() {
        use crate::keys::KEY_POWER;
        let library = demo::library();
        let app = App::new(catalog(&library, None, NOW, 0), Box::new(FakePlayer::new()))
            .with_screen_off_after(Some(15), Box::new(|_| ()));
        let mut ui = Ui::new(app).unwrap();
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let press = |at: f64| [(at, KEY_POWER, true), (at + 60.0, KEY_POWER, false)];
        // On, off two seconds later, and on and off within one look.
        let mut presses = [press(20_000.0), press(22_000.0)].concat();
        presses.extend([(25_000.0, KEY_POWER, true), (25_000.0, KEY_POWER, false)].repeat(2));
        let mut keys = Script(presses, clock.clone());
        let mut lines = Vec::new();
        // Local time is not known here, so that it is UTC: 22:57 and on.
        let wall = 82_620_000.0;
        let sleeper = clock.clone();
        live(
            &mut ui,
            &mut Switched::default(),
            &mut keys,
            &mut crate::touch::NoTouch,
            Some(27),
            || clock.get(),
            || clock.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |line| lines.push(line.to_string()),
            "test",
        )
        .unwrap();
        lines.retain(|line| line.contains("screen o") || line.contains("Power let go"));
        let said: Vec<&str> = lines
            .iter()
            .map(|line| line.split_once(' ').unwrap().1)
            .map(|line| line.split(", noticed").next().unwrap())
            .collect();
        assert_eq!(
            said,
            [
                "screen off: left alone",
                "Power let go, held 60 ms",
                "screen on: a button",
                "Power let go, held 60 ms",
                "screen off: a button",
                "Power let go, held 0 ms",
                "Power let go, held 0 ms",
            ]
        );
        assert!(lines[1].starts_with("0:00:20.060 "), "{lines:?}");
        assert_eq!(time_of_day(wall + 30_412.0, 0), "22:57:30.412");
        assert_eq!(time_of_day(wall + 30_412.0, 7_200), "0:57:30.412");
    }

    #[test]
    fn left_alone_the_screen_dims_and_goes_off_and_comes_back_as_bright() {
        use crate::keys::KEY_POWER;
        let library = demo::library();
        let app = App::new(catalog(&library, None, NOW, 0), Box::new(FakePlayer::new()))
            .with_screen_off_after(Some(15), Box::new(|_| ()));
        let mut ui = Ui::new(app).unwrap();
        let keys = vec![(20_000.0, KEY_POWER, true), (20_060.0, KEY_POWER, false)];
        let (screen, report) = by_keys(&mut ui, keys, 22);
        assert_eq!(
            screen.0,
            ["picture", "set", "off", "set", "on", "picture"],
            "dimmed, off with no black picture before, the old brightness for when it is on again"
        );
        assert_eq!(report.ending, None);
    }

    /// Every picture, level and switch, with none left out.
    #[derive(Default)]
    struct All(Vec<String>);
    impl Screen for All {
        fn present(&mut self, _: &[u16]) -> Result<(Duration, Duration), String> {
            self.0.push("picture".into());
            Ok((Duration::ZERO, Duration::ZERO))
        }
        fn power(&mut self, on: bool) -> Result<(), String> {
            self.0.push(if on { "on" } else { "off" }.into());
            Ok(())
        }
        fn brightness(&mut self, level: u8) -> Result<(), String> {
            self.0.push(format!("light {level}"));
            Ok(())
        }
        fn describe(&self) -> String {
            "all".into()
        }
    }

    #[test]
    fn the_song_on_a_dark_screen_is_one_picture_a_song() {
        use crate::keys::{KEY_PLAYPAUSE, KEY_POWER, KEY_PREVIOUSSONG};

        let library = demo::library();
        let app = App::new(catalog(&library, None, NOW, 0), Box::new(FakePlayer::new()))
            .with_screen_off_after(Some(15), Box::new(|_| ()))
            .with_song_staying(true, Box::new(|_| ()));
        let mut ui = Ui::new(app).unwrap();
        // Any song of the library, then nobody is there.
        while ui.app().page().list().unwrap().rows[ui.app().page().list().unwrap().focus].title
            != "Songs"
        {
            ui.walk(Button::Next, Press::Short);
        }
        ui.walk(Button::Play, Press::Short);
        ui.walk(Button::Play, Press::Short);
        for _ in 0..80 {
            ui.advance(16);
        }
        let press = |at: f64, key: u16| [(at, key, true), (at + 60.0, key, false)];
        // In the dark: the next song, a long pause, and on.
        let keys = [
            press(40_000.0, KEY_PREVIOUSSONG),
            press(60_000.0, KEY_PLAYPAUSE),
            press(150_000.0, KEY_PLAYPAUSE),
            press(160_000.0, KEY_POWER),
        ]
        .concat();
        let mut screen = All::default();
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let mut keys = Script(keys, clock.clone());
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut crate::touch::NoTouch,
            Some(161),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |_| {},
            "test",
        )
        .unwrap();
        let dimmed = screen.0.iter().position(|s| s == "light 27").unwrap();
        let after: Vec<&str> = screen.0[dimmed..].iter().map(String::as_str).collect();
        let dark = after.iter().position(|&s| s == "light 0").unwrap();
        assert_eq!(after[dark - 1], "picture", "the song, then the light");
        let woken = after.iter().rposition(|&s| s == "light 0").unwrap() + 2;
        assert_eq!(
            after[dark..woken],
            [
                "light 0", // and nothing for 25 seconds
                "picture", // the next song
                // Paused, it goes off, and no black picture is sent before.
                "off", "light 77", // as it is to come on again
                "on", "light 0", "picture", // the music goes on
            ]
        );
        // Power: the light comes up step by step with the pictures, to where
        // it was, and the panel is not switched for it.
        let levels: Vec<u8> = after[woken..]
            .iter()
            .filter_map(|s| s.strip_prefix("light ")?.parse().ok())
            .collect();
        assert!(levels.len() > 10, "{levels:?}");
        assert!(levels[0] < 15, "{levels:?}");
        assert!(levels.windows(2).all(|w| w[0] < w[1] && w[1] - w[0] < 15));
        assert_eq!(levels.last(), Some(&77));
        assert!(after[woken..].iter().filter(|&&s| s == "picture").count() > 10);
        assert!(!after[woken..].iter().any(|&s| s == "on" || s == "off"));
    }

    #[test]
    fn the_light_comes_up_from_the_song_to_what_was_set_and_no_further() {
        use crate::keys::KEY_POWER;
        // Each on a thread of its own: the toolkit allows one interface there.
        let tried = [0, 1, 12, 100].map(|set| std::thread::spawn(move || lights_up_to(set)));
        for one in tried {
            one.join().unwrap();
        }

        fn lights_up_to(set: u8) {
            let library = demo::library();
            let app = App::new(catalog(&library, None, NOW, 0), Box::new(FakePlayer::new()))
                .with_brightness(set)
                .with_song_staying(true, Box::new(|_| ()));
            let mut ui = Ui::new(app).unwrap();
            let press = |at: f64, key: u16| [(at, key, true), (at + 60.0, key, false)];
            play_a_mix(&mut ui);
            let keys = [press(6_000.0, KEY_POWER), press(9_000.0, KEY_POWER)];
            let clock = std::rc::Rc::new(Cell::new(0.0f64));
            let mut keys = Script(keys.concat(), clock.clone());
            let mut screen = All::default();
            let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
            let mut songs = 0;
            live(
                &mut ui,
                &mut screen,
                &mut keys,
                &mut crate::touch::NoTouch,
                Some(12),
                || steady.get(),
                || wall.get(),
                |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
                |line| songs += usize::from(line.starts_with("on the dark screen")),
                "test",
            )
            .unwrap();
            assert_eq!(songs, 1, "the song was on the dark screen");
            assert!(ui.app().screen_on());
            let levels: Vec<u8> = screen
                .0
                .iter()
                .filter_map(|s| s.strip_prefix("light ")?.parse().ok())
                .collect();
            assert_eq!(levels[0], 0, "{levels:?}");
            assert!(levels.is_sorted(), "{levels:?}");
            let lit = dacos_ui_model::light_for(set);
            assert_eq!(levels.last(), Some(&lit), "{levels:?}");
        }
    }

    /// The same, and when the last picture is sent again.
    #[derive(Default)]
    struct Again(All);
    impl Screen for Again {
        fn present(&mut self, frame: &[u16]) -> Result<(Duration, Duration), String> {
            self.0.present(frame)
        }
        fn send_again(&mut self) -> Result<(), String> {
            self.0.0.push("again".into());
            Ok(())
        }
        fn power(&mut self, on: bool) -> Result<(), String> {
            self.0.power(on)
        }
        fn brightness(&mut self, level: u8) -> Result<(), String> {
            self.0.brightness(level)
        }
        fn describe(&self) -> String {
            self.0.describe()
        }
    }

    /// Power on the song while the loop is held up for `stall_ms`, as the
    /// card can do. What the screen was told from then on.
    fn woken_late(stall_ms: f64) -> Vec<String> {
        use crate::keys::KEY_POWER;
        let library = demo::library();
        let app = App::new(catalog(&library, None, NOW, 0), Box::new(FakePlayer::new()))
            .with_song_staying(true, Box::new(|_| ()));
        let mut ui = Ui::new(app).unwrap();
        play_a_mix(&mut ui);
        let press = |at: f64, key: u16| [(at, key, true), (at + 60.0, key, false)];
        let keys = [press(6_000.0, KEY_POWER), press(9_000.0, KEY_POWER)];
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let mut keys = Script(keys.concat(), clock.clone());
        let mut screen = Again::default();
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        let mut stall = Some(stall_ms);
        live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut crate::touch::NoTouch,
            Some(12),
            || steady.get(),
            || wall.get(),
            |d| {
                sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0);
                if sleeper.get() >= 8_980.0 {
                    sleeper.set(sleeper.get() + stall.take().unwrap_or(0.0));
                }
            },
            |_| {},
            "test",
        )
        .unwrap();
        assert!(ui.app().screen_on());
        let mut told = screen.0.0;
        let dark = told.iter().rposition(|s| s == "light 0").unwrap();
        told.split_off(dark + 1)
    }

    #[test]
    fn a_screen_woken_from_the_song_does_not_keep_it() {
        for stall_ms in [0.0, 900.0] {
            // Each on a thread of its own: the toolkit allows one interface there.
            let told = std::thread::spawn(move || woken_late(stall_ms));
            let told = told.join().unwrap();
            let again = told.iter().position(|s| s == "again").unwrap();
            // All the way, though the loop was held up when Power was pressed.
            let way = told[..again].iter().filter(|s| *s == "picture").count();
            assert!(way > 10, "{stall_ms}: {told:?}");
            // And the last of them for certain, once.
            assert_eq!(told.iter().filter(|s| *s == "again").count(), 1);
            assert!(told[..again].contains(&"light 77".to_string()), "{told:?}");
        }
    }

    #[test]
    fn power_held_and_chosen_ends_it_with_the_screen_dark() {
        use crate::keys::KEY_POWER;
        use crate::touch::Contact;
        use dacos_ui::Touch;
        let mut ui = interface().unwrap();
        let keys = vec![(300.0, KEY_POWER, true), (1_200.0, KEY_POWER, false)];
        let at = |at_ms: f64, kind: Touch| Contact {
            kind,
            x: 72.0,
            y: 116.0,
            at_ms,
        };
        let touches = vec![at(2_000.0, Touch::Down), at(2_060.0, Touch::Up)];
        let (screen, report) = by_hand(&mut ui, keys, touches, 60);
        assert_eq!(report.ending, Some(Ending::PowerOff));
        assert_eq!(screen.0, ["picture", "off"]);
        assert!(report.seconds < 3.0, "{} s", report.seconds);
    }

    #[test]
    fn the_light_follows_the_bar_and_is_kept_when_it_rests() {
        use crate::touch::Contact;
        use dacos_ui::Touch;

        let mut ui = interface().unwrap();
        let mut screen = Switched::default();
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let at = |at_ms: f64, kind: Touch, x: f32, y: f32| Contact { kind, x, y, at_ms };
        // The panel pulled down, and the brightness taken down in three
        // steps; much later up again, and the end before that has rested.
        let mut touches = Taps(
            vec![
                at(200.0, Touch::Down, 120.0, 4.0),
                at(230.0, Touch::Move, 120.0, 60.0),
                at(260.0, Touch::Move, 120.0, 160.0),
                at(290.0, Touch::Up, 120.0, 160.0),
                at(1_000.0, Touch::Down, 200.0, 178.0),
                at(1_040.0, Touch::Move, 193.0, 178.0),
                at(1_080.0, Touch::Move, 180.0, 179.0),
                at(1_120.0, Touch::Move, 167.0, 179.0),
                at(1_160.0, Touch::Up, 167.0, 179.0),
                at(4_000.0, Touch::Down, 110.0, 178.0),
                at(4_040.0, Touch::Move, 230.0, 178.0),
                at(4_080.0, Touch::Up, 230.0, 178.0),
            ],
            clock.clone(),
        );
        let mut keys = Script(
            vec![
                (4_200.0, crate::keys::KEY_VOLUMEUP, true),
                (4_210.0, crate::keys::KEY_VOLUMEDOWN, true),
            ],
            clock.clone(),
        );
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut touches,
            Some(60),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |_| {},
            "test",
        )
        .unwrap();
        let told: Vec<_> = screen.0.into_iter().filter(|&w| w != "picture").collect();
        assert_eq!(
            told,
            ["set", "set", "set", "kept", "set", "kept"],
            "kept once for the drag, and once at the end"
        );
        assert!(ui.app().brightness() > 90);
    }

    #[test]
    fn the_songs_light_follows_a_finger_on_its_edge_without_a_picture() {
        use crate::keys::KEY_POWER;
        use crate::touch::Contact;
        use dacos_ui::Touch;

        let library = demo::library();
        let app = App::new(catalog(&library, None, NOW, 0), Box::new(FakePlayer::new()))
            .with_brightness(30)
            .with_song_staying(true, Box::new(|_| ()));
        let mut ui = Ui::new(app).unwrap();
        play_a_mix(&mut ui);
        let press = |at: f64, key: u16| [(at, key, true), (at + 60.0, key, false)];
        let keys = [press(6_000.0, KEY_POWER), press(12_000.0, KEY_POWER)];
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let mut keys = Script(keys.concat(), clock.clone());
        // Up the edge in steps, from the least light to 60 of 100.
        let at = |at_ms: f64, kind: Touch, y: f32| Contact {
            kind,
            x: 230.0,
            y,
            at_ms,
        };
        let mut way = vec![at(8_000.0, Touch::Down, 260.0)];
        for step in 0..=12u8 {
            let since = f64::from(step) * 30.0;
            let y = 240.0 - f32::from(step) * 10.0;
            way.push(at(8_050.0 + since, Touch::Move, y));
        }
        way.push(at(8_500.0, Touch::Up, 120.0));
        let mut touches = Taps(way, clock.clone());
        let mut screen = All::default();
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut touches,
            Some(15),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |_| {},
            "test",
        )
        .unwrap();
        let low = screen.0.iter().position(|s| s == "light 0").unwrap();
        let top = screen.0.iter().position(|s| s == "light 60").unwrap();
        let up: Vec<_> = (0..=12).map(|step| format!("light {}", step * 5)).collect();
        let lights: Vec<_> = screen.0[low..=top]
            .iter()
            .filter(|s| *s != "picture")
            .collect();
        assert_eq!(lights, up.iter().collect::<Vec<_>>());
        let first = screen.0.iter().position(|s| s == "light 5").unwrap();
        assert!(!screen.0[first..top].contains(&"picture".to_string()));
        // Woken, it goes down to what the screen has of its own.
        let down: Vec<u8> = screen.0[top..]
            .iter()
            .filter_map(|s| s.strip_prefix("light ")?.parse().ok())
            .collect();
        assert!(down.len() > 5 && down.windows(2).all(|w| w[0] > w[1]));
        assert_eq!(down.last(), Some(&dacos_ui_model::light_for(30)));
        assert_eq!((ui.app().song_light(), ui.app().brightness()), (60, 30));
    }

    struct Taps(Vec<crate::touch::Contact>, std::rc::Rc<Cell<f64>>);

    impl TouchSource for Taps {
        fn contacts(&mut self) -> Vec<crate::touch::Contact> {
            let now = self.1.get();
            let due: Vec<_> = self.0.iter().filter(|c| c.at_ms <= now).copied().collect();
            self.0.retain(|c| c.at_ms > now);
            due
        }
    }

    /// Running for good, the log has the swipes at the foot of the screen, and
    /// no other touch.
    #[test]
    fn the_log_has_the_swipes_at_the_foot_of_the_screen() {
        use crate::touch::Contact;
        use dacos_ui::Touch;

        /// It fails after a while, which ends a run that has no end.
        struct Failing(std::rc::Rc<Cell<f64>>);
        impl Screen for Failing {
            fn present(&mut self, _: &[u16]) -> Result<(Duration, Duration), String> {
                match self.0.get() > 5_000.0 {
                    true => Err("enough".into()),
                    false => Ok((Duration::ZERO, Duration::ZERO)),
                }
            }
            fn describe(&self) -> String {
                "fails".into()
            }
        }

        let app = App::new(dacos_ui_model::catalog::demo(), Box::new(FakePlayer::new()));
        let mut ui = Ui::new(app).unwrap();
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let touch = |at_ms: f64, from: (f32, f32), to: (f32, f32)| {
            let (down, along, up) = (Touch::Down, Touch::Move, Touch::Up);
            [(0.0, down, from), (50.0, along, to), (90.0, up, to)].map(|(after, kind, (x, y))| {
                Contact {
                    kind,
                    x,
                    y,
                    at_ms: at_ms + after,
                }
            })
        };
        let ways = [
            touch(200.0, (120.0, 100.0), (120.0, 40.0)),
            touch(600.0, (180.0, 290.0), (182.0, 291.0)),
            touch(1_000.0, (180.0, 290.0), (90.0, 281.0)),
            touch(6_000.0, (120.0, 200.0), (120.0, 40.0)),
        ];
        let mut touches = Taps(ways.concat(), clock.clone());
        let mut said = Vec::new();
        let ended = live(
            &mut ui,
            &mut Failing(clock.clone()),
            &mut Script(Vec::new(), clock.clone()),
            &mut touches,
            None,
            || clock.get(),
            || clock.get(),
            |d| clock.set(clock.get() + d.as_secs_f64() * 1000.0),
            |line| said.push(line.to_string()),
            "test",
        );
        assert_eq!(ended.err().as_deref(), Some("enough"));
        said.retain(|line| line.contains("finger"));
        let line = "0:00:01.090 a finger from 180,290 to 90,281 in 90 ms, at song 1 of 0";
        assert_eq!(said, [line]);
    }

    #[test]
    fn what_is_typed_is_not_in_the_log() {
        use crate::touch::Contact;
        use dacos_ui::Touch;
        use dacos_ui_model::{FakeWifi, Page, Press};

        let app = App::new(dacos_ui_model::catalog::demo(), Box::new(FakePlayer::new()))
            .with_wifi(Box::new(FakeWifi::new()))
            .with_set_up(Box::new(|| ()));
        let mut ui = Ui::new(app).unwrap();
        for _ in 0..50 {
            ui.advance(100);
        }
        for _ in 0..2 {
            ui.walk(Button::Next, Press::Short);
        }
        ui.walk(Button::Play, Press::Short);
        ui.advance(1_000);
        ui.advance(16);
        assert!(matches!(ui.app().page(), Page::Keyboard(_)));

        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let tap = |at_ms: f64, x: f32, y: f32| {
            [(0.0, Touch::Down), (50.0, Touch::Up)].map(|(after, kind)| Contact {
                kind,
                x,
                y,
                at_ms: at_ms + after,
            })
        };
        // Two letters and the way back, with a button in between; then a tap
        // on the list, which is said again.
        let taps = [
            tap(200.0, 36.0, 160.0),
            tap(400.0, 100.0, 200.0),
            tap(900.0, 16.0, 36.0),
            tap(2_000.0, 120.0, 300.0),
        ];
        let mut touches = Taps(taps.concat(), clock.clone());
        let mut keys = Script(
            vec![
                (600.0, crate::keys::KEY_VOLUMEUP, true),
                (650.0, crate::keys::KEY_VOLUMEUP, false),
            ],
            clock.clone(),
        );
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        let mut said = Vec::new();
        live(
            &mut ui,
            &mut Switched::default(),
            &mut keys,
            &mut touches,
            Some(3),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |line| said.push(line.to_string()),
            "test",
        )
        .unwrap();
        assert_eq!(
            said,
            ["touch Down at 120,300", "touch Up at 120,300", "time is up"]
        );
    }

    #[test]
    fn touches_drive_the_interface_too() {
        use crate::touch::Contact;
        use dacos_ui::Touch;

        let mut ui = interface().unwrap();
        let mut screen = Counting {
            frames: 0,
            last: Vec::new(),
        };
        let clock = std::rc::Rc::new(Cell::new(0.0f64));
        let tap = |at_ms: f64, x: f32, y: f32| {
            [
                Contact {
                    kind: Touch::Down,
                    x,
                    y,
                    at_ms,
                },
                Contact {
                    kind: Touch::Up,
                    x,
                    y,
                    at_ms: at_ms + 60.0,
                },
            ]
        };
        // Tap the second mix on the home list, then the back arrow at the
        // top left of the mix; then end it with the volume keys.
        let mut touches = Taps(
            [tap(200.0, 120.0, 135.0), tap(1_500.0, 16.0, 36.0)].concat(),
            clock.clone(),
        );
        let mut keys = Script(
            vec![
                (3_000.0, crate::keys::KEY_VOLUMEUP, true),
                (3_050.0, crate::keys::KEY_VOLUMEDOWN, true),
            ],
            clock.clone(),
        );
        let mut lines = Vec::new();
        let mut depths = Vec::new();
        let (steady, wall, sleeper) = (clock.clone(), clock.clone(), clock.clone());
        let report = live(
            &mut ui,
            &mut screen,
            &mut keys,
            &mut touches,
            Some(60),
            || steady.get(),
            || wall.get(),
            |d| sleeper.set(sleeper.get() + d.as_secs_f64() * 1000.0),
            |line| lines.push(line.to_string()),
            "test",
        )
        .unwrap();
        depths.push(ui.app().depth());

        assert!(
            lines.iter().any(|l| l == "touch Down at 120,135"),
            "{lines:?}"
        );
        assert!(lines.iter().any(|l| l == "touch Up at 16,36"), "{lines:?}");
        assert!(
            report.frames > 15,
            "two slides were drawn: {}",
            report.frames
        );
        // In and back out: the home list again.
        assert_eq!(depths, [1]);
        match ui.app().page() {
            Page::List(list) => assert_eq!(list.title, "Today"),
            _ => panic!("on Now Playing"),
        }
        assert!(
            report.press_samples >= 2,
            "both taps were answered by a frame"
        );
    }

    #[test]
    fn the_tour_plays_a_track_on_the_way() {
        let mut ui = interface().unwrap();
        let mut screen = Counting {
            frames: 0,
            last: Vec::new(),
        };
        let clock = Cell::new(0.0f64);
        // Stop at 7 s: after the track was started, before backing out.
        tour(
            &mut ui,
            &mut screen,
            7,
            || clock.get(),
            |_| clock.set(clock.get() + 33.0),
            "test",
        )
        .unwrap();
        assert_eq!(*ui.app().page(), Page::NowPlaying);
        assert!(ui.app().now_playing().is_some());
    }
}
