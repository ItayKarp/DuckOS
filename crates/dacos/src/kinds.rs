//! The kinds of frame there are, each timed by itself: part of
//! `dacos selftest`.
//!
//! The panel shows a new frame every 16.8 ms, so a frame that takes longer
//! than that to make is shown one beat late, and the motion it belongs to is
//! seen to catch. An average over a whole run hides which ones those are.
//! Here the interface is driven through each thing a finger does, with
//! covers, off-screen, and nothing but making the frame is timed.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dacos_audio::{Converter, PIECE, Samples};
use dacos_ui::{TRANSITION_MS, Touch, Ui};
use dacos_ui_model::catalog::AlbumId;
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Command, FakePlayer, Page};

use crate::cost::{self, Cost};
use crate::fbdemo::{ON_TIME_MS, Screen};

/// The panel's beat: a frame made within it is shown on time.
pub const BEAT_MS: f64 = 16.8;
const FRAME_MS: u32 = 17;

/// One thing a finger does, and how long each of its frames took to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Kind {
    pub name: &'static str,
    pub frames: Vec<f64>,
    /// How long one may take and still be shown on time.
    pub limit: f64,
    /// All of them together.
    pub cost: Cost,
}

impl Kind {
    fn mean(&self) -> f64 {
        self.frames.iter().sum::<f64>() / self.frames.len().max(1) as f64
    }

    fn slowest(&self) -> f64 {
        self.frames.iter().copied().fold(0.0, f64::max)
    }

    /// Frames that miss the panel's beat.
    fn late(&self) -> usize {
        self.frames.iter().filter(|ms| **ms > self.limit).count()
    }
}

pub fn to_text(kinds: &[Kind]) -> String {
    let mut out = String::new();
    let limit = kinds.first().map_or(BEAT_MS, |kind| kind.limit);
    let _ = writeln!(
        out,
        "Frames by kind, with covers (done in {limit} ms, a frame is on time)"
    );
    let _ = writeln!(
        out,
        "                          frames   mean  slowest  late    cpu  reads"
    );
    for kind in kinds {
        let _ = writeln!(
            out,
            "  {:<24}{:>6}{:>7.1}{:>9.1}{:>6}{:>7.1}{:>7}",
            kind.name,
            kind.frames.len(),
            kind.mean(),
            kind.slowest(),
            kind.late(),
            kind.cost.cpu_ms / kind.frames.len().max(1) as f64,
            kind.cost.reads
        );
    }
    out
}

/// Covers made up on the spot, handed over a few frames after they are asked
/// for, as ones already scaled and kept on the card are.
struct MadeUp {
    sides: Sides,
    /// What is wanted, and how many more looks until it is there.
    asked: VecDeque<(AlbumId, Size, u32)>,
}

impl Covers for MadeUp {
    fn ask(&mut self, album: AlbumId, size: Size) {
        self.asked.push_back((album, size, 2));
    }

    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)> {
        let (album, size, looks) = self.asked.front_mut()?;
        if *looks > 0 {
            *looks -= 1;
            return None;
        }
        let (album, size) = (*album, *size);
        self.asked.pop_front();
        let side = match size {
            Size::Thumb => self.sides.thumb,
            Size::Full => self.sides.full,
        };
        let colour = (album as u16).wrapping_mul(0x9E35);
        let pixels = (0..side * side)
            .map(|at| colour ^ ((at % side * 31 / side) as u16) ^ ((at / side) as u16 & 0x1f) << 11)
            .collect();
        Some((album, size, Some(Cover { pixels })))
    }
}

struct Driver {
    ui: Ui,
    kinds: Vec<Kind>,
    /// Keeps to the panel's beat, for covers that come in real time.
    paced: bool,
    /// Shows each frame here, and times that with it.
    screen: Option<Box<dyn Screen>>,
}

impl Driver {
    /// One frame, after `act`, timed as part of `name`.
    fn frame(&mut self, name: &'static str, act: impl FnOnce(&mut Ui)) {
        let (start, before) = (Instant::now(), cost::so_far());
        act(&mut self.ui);
        let drew = self.ui.advance(FRAME_MS);
        let mut took = start.elapsed().as_secs_f64() * 1e3;
        let cost = cost::so_far().since(before);
        if drew {
            took += self.show();
        }
        if !drew || self.screen.is_none() {
            self.wait(took);
        }
        if !drew {
            return;
        }
        match self.kinds.iter_mut().find(|k| k.name == name) {
            Some(kind) => {
                kind.frames.push(took);
                kind.cost.cpu_ms += cost.cpu_ms;
                kind.cost.reads += cost.reads;
            }
            None => self.kinds.push(Kind {
                name,
                frames: vec![took],
                limit: self.screen.as_ref().map_or(BEAT_MS, |_| ON_TIME_MS),
                cost,
            }),
        }
    }

    /// On the screen, if there is one, which waits for the picture before.
    /// Returns how long that took, in milliseconds.
    fn show(&mut self) -> f64 {
        let shown = self.screen.as_mut().map(|s| s.present(self.ui.frame()));
        match shown {
            Some(Ok((copied, waited))) => (copied + waited).as_secs_f64() * 1e3,
            Some(Err(why)) => {
                eprintln!("the rest is not shown: {why}");
                self.screen = None;
                0.0
            }
            None => 0.0,
        }
    }

    /// Until whatever moves has come to rest.
    fn rest(&mut self, name: &'static str) {
        for _ in 0..(TRANSITION_MS as u32 / FRAME_MS + 8) {
            self.frame(name, |_| {});
        }
    }

    fn settle(&mut self) {
        for _ in 0..40 {
            let start = Instant::now();
            if self.ui.advance(FRAME_MS) {
                self.show();
            }
            self.wait(start.elapsed().as_secs_f64() * 1e3);
        }
    }

    /// The rest of the beat that a frame began.
    fn wait(&self, took: f64) {
        if self.paced {
            let left = BEAT_MS - took.rem_euclid(BEAT_MS);
            std::thread::sleep(Duration::from_secs_f64(left / 1e3));
        }
    }

    /// A finger from one place to another in `steps` frames.
    fn drag(&mut self, name: &'static str, (x, y): (f32, f32), (dx, dy): (f32, f32), steps: usize) {
        self.frame(name, |ui| ui.touch(Touch::Down, x, y));
        for step in 1..=steps {
            let part = step as f32 / steps as f32;
            self.frame(name, |ui| {
                ui.touch(Touch::Move, x + dx * part, y + dy * part);
            });
        }
        self.frame(name, |ui| ui.touch(Touch::Up, x + dx, y + dy));
        self.rest(name);
    }

    fn tap(&mut self, name: &'static str, x: f32, y: f32) {
        self.frame(name, |ui| ui.touch(Touch::Down, x, y));
        self.frame(name, |ui| ui.touch(Touch::Up, x, y));
        self.rest(name);
    }
}

/// The same on the music in `music` and with its covers, at the panel's pace,
/// while a second thread makes CD sound ready for Bluetooth headphones as it
/// would if it played.
/// The index, the mixes and the covers kept in `data` are used as they are;
/// nothing is played, logged or built. With a `screen` each frame is shown
/// on it, and its time is that until the panel has room for the next one.
pub fn run_on(
    music: &Path,
    data: &Path,
    screen: Option<Box<dyn Screen>>,
) -> Result<Vec<Kind>, String> {
    use dacos_daily::{CardCovers, Sources, Today, catalog};
    let index = dacos_library::LibIndex::read(&data.join("library.tsv"))?;
    let today = Today::read(&data.join("today.tsv")).ok();
    let shown = catalog(&index, today.as_ref(), 0, 0);
    let sources = Sources::new(&shown, &index, music);
    let mut ui = Ui::new(App::new(shown, Box::new(FakePlayer::new())))
        .map_err(|e| format!("the interface did not start: {e}"))?;
    ui.set_covers(Box::new(CardCovers::start(
        sources,
        ui.cover_sides(),
        Some(data.join("covers")),
        crate::run::behind_the_music,
    )));
    let over = Arc::new(AtomicBool::new(false));
    let music = std::thread::spawn({
        let over = over.clone();
        move || {
            let block = vec![1_000i16; 2 * PIECE];
            let mut converter = Converter::new(44_100, 2, 48_000, 2);
            converter.set_gain(0.3);
            let mut out = Vec::new();
            every(
                Duration::from_secs_f64(PIECE as f64 / 44_100.0),
                &over,
                || {
                    out.clear();
                    converter.convert(Samples::S16(&block), &mut out);
                    std::hint::black_box(&out);
                },
            )
        }
    });
    let encoder = std::thread::spawn({
        let over = over.clone();
        move || {
            every(ENCODED, &over, || {
                let before = cost::so_far().cpu_ms;
                let start = Instant::now();
                // Off Linux the processor's time is not known.
                while cost::so_far().cpu_ms - before < ENCODING_MS
                    && start.elapsed() < Duration::from_millis(100)
                {}
            })
        }
    });
    let kinds = drive(ui, true, screen);
    over.store(true, Ordering::Relaxed);
    let behind = [music, encoder].map(|thread| thread.join().unwrap_or(f64::NAN));
    println!(
        "The sound beside it was done {:.0} ms after it was due at the worst.",
        behind[0].max(behind[1])
    );
    kinds
}

/// What BlueALSA does for each block of sound it sends as AAC, and how often:
/// its share of the player's processor, 11%, measured in a run with the
/// owner's headphones on 2026-12-19.
const ENCODED: Duration = Duration::from_micros(21_333);
const ENCODING_MS: f64 = 2.3;

/// Does `work` once every `beat` until it is `over`. Returns how far behind
/// its time a piece of work was finished at the worst, in milliseconds.
fn every(beat: Duration, over: &AtomicBool, mut work: impl FnMut()) -> f64 {
    let mut due = Instant::now();
    let mut behind = 0.0f64;
    while !over.load(Ordering::Relaxed) {
        work();
        behind = behind.max(due.elapsed().as_secs_f64() * 1e3);
        due += beat;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    behind
}

/// Drives `ui` from wherever it stands. Its first home row must be a mix of
/// more than a screenful.
pub fn run(mut ui: Ui) -> Result<Vec<Kind>, String> {
    while ui.app().depth() > 1 {
        ui.command(Command::Back);
        ui.advance(FRAME_MS);
    }
    let sides = ui.cover_sides();
    ui.set_covers(Box::new(MadeUp {
        sides,
        asked: VecDeque::new(),
    }));
    drive(ui, false, None)
}

fn drive(mut ui: Ui, paced: bool, screen: Option<Box<dyn Screen>>) -> Result<Vec<Kind>, String> {
    ui.set_status("9:07", 82);
    let mut drive = Driver {
        ui,
        kinds: Vec::new(),
        paced,
        screen,
    };
    drive.settle();

    const ROW: (f32, f32) = (110.0, 150.0);
    drive.tap("open a mix", 110.0, 110.0);
    drive.settle();
    for _ in 0..3 {
        drive.drag("scroll a list", (110.0, 280.0), (0.0, -200.0), 14);
        drive.settle();
    }
    drive.tap("open Now Playing", ROW.0, ROW.1);
    drive.settle();
    if *drive.ui.app().page() != Page::NowPlaying {
        return Err("a tap on a song did not open Now Playing".into());
    }
    for _ in 0..4 {
        drive.drag("skip with a swipe", (190.0, 120.0), (-130.0, 0.0), 6);
        drive.settle();
    }
    for _ in 0..4 {
        drive.tap("skip with the button", 200.0, 282.0);
        drive.settle();
    }
    // One after the other, before the next one's screen can be ready.
    for _ in 0..6 {
        drive.frame("skip, skip, skip", |ui| ui.touch(Touch::Down, 200.0, 282.0));
        drive.frame("skip, skip, skip", |ui| ui.touch(Touch::Up, 200.0, 282.0));
        for _ in 0..5 {
            drive.frame("skip, skip, skip", |_| {});
        }
    }
    drive.settle();
    for _ in 0..4 {
        drive.tap("play and pause", 120.0, 282.0);
    }
    for _ in 0..180 {
        drive.frame("a song playing", |_| {});
    }
    drive.drag("panel down, Now Playing", (120.0, 4.0), (0.0, 170.0), 14);
    drive.settle();
    drive.drag("panel up, Now Playing", (120.0, 300.0), (0.0, -200.0), 14);
    drive.settle();
    drive.drag("leave Now Playing", (120.0, 100.0), (0.0, 120.0), 6);
    drive.settle();
    drive.drag("panel down, a list", (120.0, 4.0), (0.0, 170.0), 14);
    drive.settle();
    drive.drag("panel up, a list", (120.0, 300.0), (0.0, -200.0), 14);
    drive.settle();

    // The list of every song, with covers that have not been read yet; then
    // the same way again.
    drive.ui.command(Command::Back);
    drive.settle();
    let home = drive.ui.app().page().list();
    let songs = home.and_then(|home| {
        let row = home.rows.iter().position(|row| row.title == "Songs")?;
        row.checked_sub(home.focus)
    });
    for _ in 0..songs.unwrap_or(0) {
        drive.ui.command(Command::Down);
        drive.ui.advance(FRAME_MS);
    }
    drive.ui.command(Command::Select);
    drive.settle();
    if !drive
        .ui
        .app()
        .page()
        .list()
        .is_some_and(|list| list.title == "Songs")
    {
        return Err("the Songs list did not open".into());
    }
    for name in ["flick, new covers", "flick, covers at hand"] {
        for dy in [-150.0, -150.0, -150.0, 150.0, 150.0, 150.0] {
            let from = if dy < 0.0 { 240.0 } else { 90.0 };
            drive.drag(name, (110.0, from), (0.0, dy), 5);
            for _ in 0..40 {
                drive.frame(name, |_| {});
            }
        }
        drive.settle();
    }

    // Screens that have been open before, and pages that have not: the first
    // frame is the slowest one of each.
    for row in [154.0, 200.0, 110.0] {
        drive.frame("back to Home", |ui| ui.command(Command::Back));
        drive.rest("back to Home");
        drive.settle();
        drive.tap("open another mix", 110.0, row);
        drive.settle();
    }
    Ok(drive.kinds)
}
