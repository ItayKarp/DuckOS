//! Playback on its own thread, steered by messages.
//!
//! The interface must never wait for the sound card, and the sound must not
//! wait for the interface. So decoding and writing happen on a thread of
//! their own; the owner sends it [`Request`]s and reads a [`Status`].
//!
//! This is the shape of `dacos audiod` in docs/software-architecture.md §8
//! with the process boundary left out: one thread where the design has a
//! reader, a decoder and an output thread, and a channel where it has a
//! socket.
//!
//! Tracks follow each other with no gap. The next one is opened on a thread
//! of its own shortly before the one on ends ([`AHEAD_MS`]); at the end, one
//! of the same rate, channels and width goes on down the output as it is,
//! with no new start. One of another kind starts the output again, as the
//! card must be set up afresh for it; what is left of the one before is
//! played out first.
//!
//! With [`Request::Crossfade`] a song that ends by itself fades out under the
//! next one instead. The next one is the one that is on from the moment the
//! fade begins. Two of another kind, two that follow each other on an album,
//! and one that is looped follow as they do without it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use dacos_ui_model::{Balance, Curve, GoesOn, Order, PlayMode, Rearranged};

use crate::convert::Mono;
use crate::crossfade::Crossfade;
use crate::decode::{Decoder, Format};
use crate::engine::{End, Output, Ready};
use crate::equalizer::Equalizer;
use crate::quiet::Quiet;
use crate::route::{Goes, Switch};
use crate::volume::Volume;

/// Previous restarts the track when it is further in than this.
const RESTART_AFTER_MS: u32 = 3_000;
/// Files in a row that may be passed over because they cannot be read,
/// before playing stops instead of going on down the queue.
const PASSED_OVER: u32 = 5;
/// Music that was made quiet is as loud as before after this long.
const COMES_BACK_MS: u32 = 500;
/// How long stopping waits for the thread. Nearly always it ends at once;
/// Bluetooth headphones that do not answer can hold it for ten seconds, and
/// the end of the program is not to wait for them.
const GRACE: Duration = Duration::from_secs(2);
/// How often an output that is not ready for sound yet is asked again.
const ASK_AGAIN: Duration = Duration::from_millis(50);
/// How long before a track's end the one after it is opened, so that it
/// follows with nothing between them. Opening a file reads its headers and
/// its first sound, which can take longer than the card holds.
const AHEAD_MS: u32 = 10_000;
/// The last place in a track that can be gone to is this long before its end.
const LAST_PLACE_MS: u32 = 500;

/// After a change of level the next one waits this many times as long as it
/// took, while music plays. Setting the level is done by the thread that
/// plays, so this leaves it nine tenths of its time for the music however
/// slow the output is and however fast a held volume key asks.
const LEVEL_REST: u32 = 9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Replace the queue and play from `start`. The last `up` of it are Up
    /// Next, kept from the queue before: they come after it.
    Play {
        queue: Vec<PathBuf>,
        start: usize,
        up: usize,
    },
    /// Replace the queue with one from before, paused at `position_ms` of
    /// the track at `start`. `order` is the order it was played in, and
    /// `next` and `extra` say what of it is Up Next (`Order::resume`). No
    /// file is opened, and no sound device, until it is to play.
    Resume {
        queue: Vec<PathBuf>,
        start: usize,
        order: Vec<usize>,
        position_ms: u32,
        next: usize,
        extra: bool,
    },
    /// Pause, or carry on. After the end of the queue: play the track it
    /// rests on again.
    Toggle,
    Next,
    /// Back to the start of the track, or to the one before it. After the
    /// end of the queue: play the track it rests on again.
    Previous,
    /// On to the track after this one (`true`), or back to the one before it
    /// however far in this one is. Where there is none nothing happens: what
    /// plays goes on.
    Step(bool),
    /// Play the track at `index` of the queue the `play`th `Play` brought,
    /// from its start. The order of playing stays as it is. If another queue
    /// has come by then, nothing.
    GoTo {
        play: u64,
        index: usize,
    },
    /// Replace the queue with one changed from it, while the track that is on
    /// plays on. `new` says where each was before. If the one that is on was
    /// taken out, the one after it plays. It counts as a `Play`: places are
    /// places in this queue from here on, the current track's too. At rest
    /// after the end of the queue, it goes on to what is after the last
    /// track now, paused.
    Edit {
        queue: Vec<PathBuf>,
        new: Rearranged,
    },
    /// Go to `position_ms` of the track at `index` of the queue the `play`th
    /// `Play` brought, and carry on, or stay paused, there. If another track
    /// is on by then, nothing: the place was chosen in this one.
    Seek {
        play: u64,
        index: usize,
        position_ms: u32,
    },
    /// While it is on, the track that is on is not left at its end: somebody
    /// is choosing a place in it.
    Stay(bool),
    /// Changes what comes after the track that is on, which plays on.
    Mode(PlayMode),
    /// This many steps louder (or, negative, quieter).
    Volume(i8),
    /// To this step.
    VolumeTo(u8),
    /// No louder than this step from now on, whoever asks.
    VolumeLimit(u8),
    /// How loud the two sides are to each other, on every output.
    Balance(Balance),
    /// Play the two sides together in both ears, or each in its own.
    Mono(bool),
    /// What each part of the sound is raised or lowered by; nothing leaves
    /// it alone.
    Equalizer(Option<Curve>),
    /// For how many seconds the end of a song and the beginning of the next
    /// are heard together; 0 for not at all.
    Crossfade(u8),
    /// Gets quieter for so many milliseconds, whatever plays meanwhile, and
    /// then pauses. Nothing takes that back. Paused by hand before, it is
    /// over too. While nothing plays it does nothing.
    FadeOut(Option<u32>),
    /// When the track that is on ends by itself, the one after it waits,
    /// paused at its start. That is once, for whichever track it is then. It
    /// is over, too, when nothing is loaded any more.
    StopAfter(bool),
    Quit,
}

/// One track's playing, once it is over.
#[derive(Debug, Clone, PartialEq)]
pub struct Played {
    /// Which `Play` request's queue it was played from: what
    /// [`Status::plays`] read while it played.
    pub play: u64,
    /// Its place in that queue.
    pub index: usize,
    pub path: PathBuf,
    /// When it started, by the wall clock.
    pub started: SystemTime,
    /// How much of it was heard. A track started again with Previous is one
    /// playing, heard for longer, so this can be more than its length.
    pub played_ms: u32,
    pub length_ms: u32,
    /// Shuffle was on when it started.
    pub shuffled: bool,
    pub end: End,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    /// Something is loaded (playing or paused), or about to be: a track
    /// skipped to shows here at once, however long it takes to start.
    pub loaded: bool,
    pub playing: bool,
    /// The track's place in the queue as it was given.
    pub index: usize,
    /// How far down the order of playing that is, and the whole order:
    /// places in the queue.
    pub at: usize,
    pub order: Arc<[usize]>,
    /// How many after it in the order are Up Next, and whether the one that
    /// is on came from Up Next.
    pub next: usize,
    pub extra: bool,
    pub queue_len: usize,
    pub position_ms: u32,
    /// 0 until the track has been opened.
    pub length_ms: u32,
    pub volume_step: u8,
    pub volume_ceiling: u8,
    /// Of two outputs, the level of each: the main one's, and the other's if
    /// there is one. `volume_step` is that of the one that is heard.
    pub levels: (u8, Option<u8>),
    /// The DAC receives exactly the samples that are stored in the file.
    /// `None` while the track is still to be opened.
    pub exact: Option<bool>,
    /// Times the card ran dry.
    pub dropouts: u32,
    /// The last thing that went wrong, for showing.
    pub error: Option<String>,
    /// How many `Play` requests have been taken up. A reader that has just
    /// sent one can tell from this whether the rest describes it yet.
    pub plays: u64,
    /// How many `Seek` requests have been taken up, for the same reason.
    pub seeks: u64,
    /// And how many `GoTo` requests.
    pub jumps: u64,
    /// How many times a [`Request::StopAfter`] has been carried out.
    pub stops: u32,
}

struct Shared {
    status: Status,
    /// The track being played, as it would be reported if it stopped now.
    current: Option<Played>,
    played: Vec<Played>,
}

/// The handle the rest of the program holds.
pub struct Service {
    requests: Sender<Request>,
    shared: Arc<Mutex<Shared>>,
    /// Set to have the thread end before anything else it was asked for.
    quitting: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// Starts the thread. `make_output` is run on it, the first time
    /// something is played, because a sound card's handles stay on the
    /// thread that opened them. If it fails it is run again the next time
    /// something is played: a device that was busy may be free by then.
    pub fn spawn<F>(make_output: F, volume: Volume) -> Service
    where
        F: FnMut() -> Result<Box<dyn Output>, String> + Send + 'static,
    {
        Service::start(make_output, volume, None)
    }

    /// The same for an output that is two ([`crate::Routed`], with the same
    /// `switch`), each with a volume of its own. What is asked of the volume
    /// goes to the one that is heard, or would be.
    pub fn spawn_routed<F>(
        make_output: F,
        main: Volume,
        other: Volume,
        switch: Arc<Switch>,
    ) -> Service
    where
        F: FnMut() -> Result<Box<dyn Output>, String> + Send + 'static,
    {
        Service::start(make_output, main, Some(Other::new(other, switch)))
    }

    fn start<F>(make_output: F, volume: Volume, other: Option<Other>) -> Service
    where
        F: FnMut() -> Result<Box<dyn Output>, String> + Send + 'static,
    {
        let heard = other.as_ref().filter(|other| other.heard);
        let heard = heard.map_or(volume, |other| other.volume);
        let (requests, inbox) = channel();
        let shared = Arc::new(Mutex::new(Shared {
            status: Status {
                volume_step: heard.step(),
                volume_ceiling: heard.ceiling(),
                levels: (volume.step(), other.as_ref().map(|o| o.volume.step())),
                ..Status::default()
            },
            current: None,
            played: Vec::new(),
        }));
        let quitting = Arc::new(AtomicBool::new(false));
        let (for_thread, told) = (shared.clone(), quitting.clone());
        let thread = std::thread::Builder::new()
            .name("dacos-audio".into())
            .spawn(move || Worker::new(inbox, for_thread, told, volume, other).run(make_output))
            .ok();
        Service {
            requests,
            shared,
            quitting,
            thread,
        }
    }

    pub fn send(&self, request: Request) {
        // The thread only goes away at Quit; a send after that is nothing.
        let _ = self.requests.send(request);
    }

    /// Stops playing, ahead of everything asked for and not begun, and waits
    /// for the thread to end. What was playing is then in
    /// [`Service::take_played`], ended as [`End::Stopped`].
    ///
    /// A thread that is held up by its output is left behind after
    /// [`GRACE`]: it ends by itself once the output answers, or with the
    /// program.
    pub fn stop(&mut self) {
        self.quitting.store(true, Ordering::Relaxed);
        // Wakes it if it sleeps.
        self.send(Request::Quit);
        let Some(thread) = self.thread.take() else {
            return;
        };
        let deadline = Instant::now() + GRACE;
        while !thread.is_finished() {
            if Instant::now() >= deadline {
                eprintln!("sound: the output does not answer; stopping without it");
                if let Ok(mut shared) = self.shared.lock()
                    && let Some(current) = shared.current.take()
                {
                    shared.played.push(current);
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = thread.join();
    }

    pub fn status(&self) -> Status {
        self.shared
            .lock()
            .map_or_else(|e| e.into_inner().status.clone(), |s| s.status.clone())
    }

    /// The tracks that have ended since the last call, oldest first.
    pub fn take_played(&self) -> Vec<Played> {
        match self.shared.lock() {
            Ok(mut shared) => std::mem::take(&mut shared.played),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Another order of shuffling each time DACOS runs.
fn seed() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(1, |since| since.as_nanos() as u64)
}

/// The track after the one on, being opened on a thread of its own.
struct Ahead {
    /// Which `Play` request's queue, and where in it.
    plays: u64,
    index: usize,
    path: PathBuf,
    /// Nothing once it has ended and what came of it is in `opened`.
    opening: Option<JoinHandle<Result<Decoder, String>>>,
    opened: Option<Result<Decoder, String>>,
}

impl Ahead {
    /// Waits for the opening to end, if it has not.
    fn wait(&mut self) {
        if let Some(opening) = self.opening.take() {
            let failed = |_| Err(format!("{}: opening it failed", self.path.display()));
            self.opened = Some(opening.join().unwrap_or_else(failed));
        }
    }

    /// The track, if it is open by now.
    fn ready(&mut self) -> Option<&Decoder> {
        if self.opening.as_ref().is_some_and(JoinHandle::is_finished) {
            self.wait();
        }
        self.opened.as_ref()?.as_ref().ok()
    }
}

/// The second of two outputs, as far as the volume goes.
struct Other {
    volume: Volume,
    switch: Arc<Switch>,
    /// It is the one that is heard, or would be.
    heard: bool,
}

impl Other {
    fn new(volume: Volume, switch: Arc<Switch>) -> Other {
        Other {
            volume,
            heard: switch.get() != Goes::Main,
            switch,
        }
    }
}

struct Worker {
    inbox: Receiver<Request>,
    /// Taken from the inbox while looking for more of the one before it.
    waiting: Option<Request>,
    shared: Arc<Mutex<Shared>>,
    quitting: Arc<AtomicBool>,
    volume: Volume,
    other: Option<Other>,
    balance: Balance,
    /// The two sides are played together.
    mono: Option<Mono>,
    equalizer: Option<Equalizer>,
    crossfade_s: u8,
    /// The track before, on its way out under the one that is on.
    fading: Option<Crossfade>,
    /// The sound is on its way down, or back up.
    quiet: Option<Quiet>,
    /// The next track is to wait when this one has ended.
    stop_after: bool,
    stops: u32,
    /// The output has not been given the level yet.
    level_due: bool,
    /// When it may be, while music plays.
    level_at: Instant,
    output: Option<Box<dyn Output>>,
    queue: Vec<PathBuf>,
    order: Order,
    /// Files in a row that could not be played, or not for long.
    broken: u32,
    decoder: Option<Decoder>,
    /// The current track's file, open, to go on from another place in it.
    kept: Option<Decoder>,
    /// The track is not to be left at its end.
    staying: bool,
    /// It waits there, played out.
    rested: bool,
    /// The track after it, opened before it is wanted.
    ahead: Option<Ahead>,
    /// What the output was last started for: rate, channels, wide.
    setup: Option<(u32, u16, bool)>,
    /// The track before ran to its end and its sound is still going out:
    /// one of the same kind goes on after it, with no new start.
    flowing: bool,
    /// The track the order is at is to be opened, once nothing else is waiting:
    /// of several skips in a row only the last one's track is.
    to_open: bool,
    paused: bool,
    /// Where in the current track playing began: not at its start only if it
    /// was taken up from before.
    from_ms: u32,
    /// Frames of it sent to the card since.
    frames: u64,
    /// When the current track was started.
    started: SystemTime,
    /// What was heard of it before it was started again with Previous.
    heard_before_ms: u32,
    rate: u32,
    channels: u16,
    length_ms: u32,
    error: Option<String>,
    /// Why the sound device could not be opened, while it could not.
    no_output: Option<String>,
    plays: u64,
    seeks: u64,
    jumps: u64,
}

impl Worker {
    fn new(
        inbox: Receiver<Request>,
        shared: Arc<Mutex<Shared>>,
        quitting: Arc<AtomicBool>,
        volume: Volume,
        other: Option<Other>,
    ) -> Worker {
        Worker {
            inbox,
            waiting: None,
            shared,
            quitting,
            volume,
            other,
            balance: Balance::default(),
            mono: None,
            equalizer: None,
            crossfade_s: 0,
            fading: None,
            quiet: None,
            stop_after: false,
            stops: 0,
            level_due: false,
            level_at: Instant::now(),
            output: None,
            queue: Vec::new(),
            order: Order::new(seed()),
            broken: 0,
            decoder: None,
            kept: None,
            staying: false,
            rested: false,
            ahead: None,
            setup: None,
            flowing: false,
            to_open: false,
            paused: false,
            from_ms: 0,
            frames: 0,
            started: SystemTime::UNIX_EPOCH,
            heard_before_ms: 0,
            rate: 0,
            channels: 0,
            length_ms: 0,
            error: None,
            no_output: None,
            plays: 0,
            seeks: 0,
            jumps: 0,
        }
    }

    /// Finds out which of two outputs is heard, and says so if it is the
    /// other one now. While a track sounds that is where it sounds: the main
    /// one plays on until the other takes the track.
    fn see_where(&mut self) {
        let sounds = self.decoder.is_some() && !self.paused;
        let on_main = sounds && self.output.as_ref().is_some_and(|o| o.on_main());
        if let Some(other) = self.other.as_mut() {
            let heard = other.switch.get() != Goes::Main && !on_main;
            if std::mem::replace(&mut other.heard, heard) != heard {
                self.publish();
            }
        }
    }

    /// The volume of the output that is heard.
    fn heard(&mut self) -> &mut Volume {
        match self.other.as_mut() {
            Some(other) if other.heard => &mut other.volume,
            _ => &mut self.volume,
        }
    }

    /// What each output is to be given.
    fn attenuations(&self) -> (u8, u8) {
        let other = self.other.as_ref().map_or(self.volume, |o| o.volume);
        (self.volume.attenuation(), other.attenuation())
    }

    fn position_ms(&self) -> u32 {
        self.from_ms.saturating_add(self.played_ms())
    }

    /// How much has been played since [`Worker::from_ms`].
    fn played_ms(&self) -> u32 {
        if self.rate == 0 {
            0
        } else {
            (self.frames * 1000 / u64::from(self.rate)) as u32
        }
    }

    /// A track is loaded, or about to be.
    fn loaded(&self) -> bool {
        self.decoder.is_some() || self.to_open
    }

    /// How much of the current track has been heard, every time through.
    fn heard_ms(&self) -> u32 {
        self.heard_before_ms.saturating_add(self.played_ms())
    }

    fn publish(&self) {
        let heard = self.other.as_ref().filter(|other| other.heard);
        let heard = heard.map_or(self.volume, |other| other.volume);
        if let Ok(mut shared) = self.shared.lock() {
            if let Some(current) = shared.current.as_mut() {
                current.played_ms = self.heard_ms();
            }
            shared.status = Status {
                loaded: self.loaded(),
                playing: self.loaded() && !self.paused,
                index: self.order.index(),
                at: self.order.at(),
                order: self.order.places().clone(),
                next: self.order.up_next(),
                extra: self.order.from_up_next(),
                queue_len: self.queue.len(),
                position_ms: self.position_ms(),
                length_ms: self.length_ms,
                volume_step: heard.step(),
                volume_ceiling: heard.ceiling(),
                levels: (
                    self.volume.step(),
                    self.other.as_ref().map(|other| other.volume.step()),
                ),
                exact: match &self.decoder {
                    None if self.to_open => None,
                    None => Some(false),
                    Some(decoder) => Some(
                        decoder.format().exact
                            && self.equalizer.is_none()
                            && self.fading.is_none()
                            && self.quiet.is_none()
                            && !(self.mono.is_some() && self.channels == 2)
                            && self.output.as_ref().is_some_and(|o| o.exact()),
                    ),
                },
                dropouts: self.output.as_ref().map_or(0, |o| o.dropouts()),
                error: self.error.clone(),
                plays: self.plays,
                seeks: self.seeks,
                jumps: self.jumps,
                stops: self.stops,
            };
        }
    }

    /// Leaves the current track, and notes how it ended if it was begun.
    fn close(&mut self, end: End) {
        self.decoder = None;
        self.kept = None;
        self.to_open = false;
        let played_ms = self.heard_ms();
        if let Ok(mut shared) = self.shared.lock()
            && let Some(current) = shared.current.take()
        {
            shared.played.push(Played {
                played_ms,
                end,
                ..current
            });
        }
    }

    /// The track the order is at is the one to play now, from its start.
    fn begin(&mut self) {
        self.decoder = None;
        self.kept = None;
        self.fading = None;
        self.rested = false;
        self.to_open = true;
        self.paused = false;
        self.from_ms = 0;
        self.frames = 0;
        self.length_ms = 0;
        self.heard_before_ms = 0;
    }

    /// Starts the current track again from its beginning. That is not
    /// leaving it: it stays one playing, with what was heard so far kept.
    fn restart(&mut self) {
        let heard = self.heard_ms();
        self.begin();
        self.heard_before_ms = heard;
    }

    /// Goes on from `position_ms` of the current track, or waits there if it
    /// is paused, or at rest after its end. Like starting it again, that is
    /// not leaving it. The file stays open, so nothing of it but the new
    /// place has to be read.
    fn seek(&mut self, position_ms: u32) {
        let loaded = self.loaded();
        let (paused, heard) = (self.paused || !loaded, self.heard_ms());
        let (length_ms, decoder) = (self.length_ms, self.decoder.take().or(self.kept.take()));
        if decoder.is_some() {
            self.silence();
        }
        self.begin();
        self.kept = decoder;
        self.paused = paused;
        self.length_ms = length_ms;
        self.from_ms = if length_ms > 0 {
            position_ms.min(length_ms.saturating_sub(LAST_PLACE_MS))
        } else {
            position_ms
        };
        if loaded {
            self.heard_before_ms = heard;
        } else {
            self.error = None;
            self.broken = 0;
        }
    }

    /// Plays the track the queue rests on again, after it has ended or
    /// sound has stopped. A new playing: the last one has been reported.
    fn play_again(&mut self) {
        if !self.queue.is_empty() {
            self.error = None;
            self.broken = 0;
            self.begin();
        }
    }

    /// Gives the output the level, if it has not got it and may have it now.
    fn set_level(&mut self) {
        let playing = self.decoder.is_some() && !self.paused;
        if !self.level_due || (playing && Instant::now() < self.level_at) {
            return;
        }
        self.level_due = false;
        let (main, other) = self.attenuations();
        if let Some(output) = self.output.as_mut() {
            let asked = Instant::now();
            output.set_balance(self.balance);
            let _ = output.set_attenuations(main, other);
            self.level_at = Instant::now() + asked.elapsed() * LEVEL_REST;
        }
    }

    /// Goes on past a file that could not be played. False at the end of the
    /// queue, or after enough of them in a row: a queue that loops would
    /// otherwise go round its broken files for ever.
    fn pass_over(&mut self) -> bool {
        self.broken += 1;
        let this = self.order.index();
        self.broken < PASSED_OVER && self.order.skip() && self.order.index() != this
    }

    /// Notes that the track the order is at could not be played at all.
    fn failed(&mut self, path: PathBuf, why: String) {
        self.error = Some(why.clone());
        if let Ok(mut shared) = self.shared.lock() {
            shared.played.push(Played {
                play: self.plays,
                index: self.order.index(),
                path,
                started: self.started,
                played_ms: 0,
                length_ms: 0,
                shuffled: self.order.mode() == PlayMode::Shuffle,
                end: End::Failed(why),
            });
        }
    }

    /// Loads the track the order is at, or the next one that can be played.
    /// Leaves nothing loaded if none can.
    ///
    /// A file that cannot be read is passed over, a few in a row at most.
    /// Sound that cannot be started is not the file's fault and the next
    /// track would fare no better, so that stops here: on the player a
    /// sound device that would not open once failed 153 tracks in a minute,
    /// each of them into the listening log.
    fn open(&mut self) {
        self.to_open = false;
        // Started again with Previous, it is still the one it was.
        let mut again = self.shared.lock().is_ok_and(|s| s.current.is_some());
        let flowing = std::mem::take(&mut self.flowing);
        while let Some(path) = self.queue.get(self.order.index()).cloned() {
            if !again {
                self.started = SystemTime::now();
            }
            // One that is open already is somewhere in the middle.
            let kept = self
                .kept
                .take()
                .and_then(|mut kept| kept.seek(self.from_ms).ok().map(|there| (kept, there)));
            let opened = if let Some((decoder, there)) = kept {
                self.from_ms = there;
                Ok(decoder)
            } else {
                let mut opened = self
                    .opened_ahead(&path)
                    .unwrap_or_else(|| Decoder::open(&path));
                if self.from_ms > 0
                    && let Ok(decoder) = opened.as_mut()
                {
                    match decoder.seek(self.from_ms) {
                        Ok(there) => self.from_ms = there,
                        // The file is another one by now, or cannot do it.
                        Err(_) => {
                            self.from_ms = 0;
                            opened = Decoder::open(&path);
                        }
                    }
                }
                opened
            };
            let decoder = match opened {
                Ok(decoder) => decoder,
                Err(why) => {
                    self.from_ms = 0;
                    self.failed(path, why);
                    self.give_up_on(&mut again);
                    if self.pass_over() {
                        continue;
                    }
                    return;
                }
            };
            let format = decoder.format();
            let wide = format.wide() || self.equalizer.is_some();
            let kind = (format.rate, format.channels, wide);
            // After one that ran to its end, a track of the same kind is
            // more of the same sound: the output goes on as it is, and the
            // two are heard with nothing between them.
            let follows = flowing && self.setup == Some(kind) && self.output.is_some();
            if follows {
                eprintln!("sound: the next track follows with no new start");
            } else {
                self.fading = None;
                self.level_due = false;
                self.setup = None;
                let (main, other) = self.attenuations();
                let started = match self.output.as_mut() {
                    None => Err(self
                        .no_output
                        .clone()
                        .unwrap_or_else(|| "no sound output".into())),
                    // The level first, every time: it cannot be read back.
                    Some(output) => {
                        output.set_balance(self.balance);
                        output
                            .set_attenuations(main, other)
                            .and_then(|()| output.start(format.rate, format.channels, wide))
                    }
                };
                if let Err(why) = started {
                    self.failed(path, why);
                    self.give_up_on(&mut again);
                    return;
                }
                self.setup = Some(kind);
            }
            self.rate = format.rate;
            self.channels = format.channels;
            self.length_ms = format.seconds().map_or(0, |s| (s * 1000.0) as u32);
            self.decoder = Some(decoder);
            if !again && let Ok(mut shared) = self.shared.lock() {
                shared.current = Some(Played {
                    play: self.plays,
                    index: self.order.index(),
                    path,
                    started: self.started,
                    played_ms: 0,
                    length_ms: self.length_ms,
                    shuffled: self.order.mode() == PlayMode::Shuffle,
                    end: End::Stopped,
                });
            }
            return;
        }
    }

    /// The track at the order's place, if it was opened ahead: waits for
    /// the opening to end, if it has not. A track opened ahead for another
    /// place (the queue, the order or the mode changed since) is let go.
    fn opened_ahead(&mut self, path: &PathBuf) -> Option<Result<Decoder, String>> {
        let mut ahead = self.ahead.take()?;
        let wanted = ahead.plays == self.plays
            && ahead.index == self.order.index()
            && ahead.path == *path
            && self.from_ms == 0;
        // One not wanted ends by itself, and its file is closed then.
        if !wanted {
            return None;
        }
        ahead.wait();
        ahead.opened
    }

    /// Whether the track that is on is to begin fading out now, and if so for
    /// how many frames.
    fn fades_now(&mut self) -> Option<u32> {
        if self.crossfade_s == 0 || self.staying || self.stop_after || self.fading.is_some() {
            return None;
        }
        let on = self.decoder.as_ref()?;
        let format = on.format();
        // No more than half of a short one, so that it is not still coming in
        // when it has to go.
        let longest = |frames: Option<u64>| {
            let fade = u64::from(format.rate) * u64::from(self.crossfade_s);
            frames.map_or(fade, |frames| fade.min(frames / 2))
        };
        let before = u64::from(self.from_ms) * u64::from(format.rate) / 1000;
        let left = format.frames?.saturating_sub(before + self.frames);
        if left == 0 || left > longest(format.frames) {
            return None;
        }
        let mut order = self.order.clone();
        if !order.go_on() || order.index() == self.order.index() {
            return None;
        }
        let ahead = self.ahead.as_mut()?;
        if (ahead.plays, ahead.index) != (self.plays, order.index()) {
            return None;
        }
        let next = ahead.ready()?;
        let kind = |of: Format| (of.rate, of.channels, of.wide());
        if kind(next.format()) != kind(format) || on.leads_to(next) {
            return None;
        }
        let fade = left.min(longest(next.format().frames));
        // The next one is short: a moment later, then.
        (fade == left).then_some(left as u32)
    }

    /// The track that is on fades out from here, and the one after it is the
    /// one that is on.
    fn fade(&mut self, frames: u32) {
        let Some(leaving) = self.decoder.take() else {
            return;
        };
        // All of it will have been heard.
        self.frames += u64::from(frames);
        self.broken = 0;
        self.order.go_on();
        self.close(End::Finished);
        self.begin();
        self.flowing = true;
        self.fading = Some(Crossfade::new(leaving, frames));
        self.open();
    }

    /// Opens the track that comes next, on a thread of its own, once the one
    /// on is near its end. Nothing if it is open or being opened already.
    fn look_ahead(&mut self) {
        let ahead_ms = AHEAD_MS + u32::from(self.crossfade_s) * 1000;
        if self.ahead.is_some() || self.length_ms > self.position_ms().saturating_add(ahead_ms) {
            return;
        }
        // Where the order goes at the end, asked of a copy: going on can
        // shuffle another round, and the copy shuffles it the same way.
        let mut order = self.order.clone();
        if !order.go_on() {
            return;
        }
        let index = order.index();
        let Some(path) = self.queue.get(index).cloned() else {
            return;
        };
        let to_open = path.clone();
        let opening = std::thread::Builder::new()
            .name("dacos-ahead".into())
            .spawn(move || Decoder::open(&to_open));
        if let Ok(opening) = opening {
            self.ahead = Some(Ahead {
                plays: self.plays,
                index,
                path,
                opening: Some(opening),
                opened: None,
            });
        }
    }

    /// A track that would not open a second time (which has been noted):
    /// what was heard of it the first time still counts.
    fn give_up_on(&mut self, again: &mut bool) {
        if std::mem::take(again) {
            self.close(End::Stopped);
            self.heard_before_ms = 0;
        }
    }

    /// The queue is another one, made from this one.
    fn edit(&mut self, queue: Vec<PathBuf>, new: &Rearranged) {
        let (loaded, paused) = (self.loaded(), self.paused);
        let rests = !loaded && !self.order.has_next();
        self.queue = queue;
        self.plays += 1;
        // It may not be what comes next any more; if it is, it is opened
        // again.
        self.ahead = None;
        let on = self.order.rearrange(new);
        if let Some(GoesOn::Same(index)) = on {
            if let Ok(mut shared) = self.shared.lock()
                && let Some(current) = shared.current.as_mut()
            {
                (current.play, current.index) = (self.plays, index);
            }
            if rests && self.order.has_next() {
                self.order.skip();
                self.error = None;
                self.broken = 0;
                self.begin();
                self.paused = true;
            }
        } else if loaded {
            self.silence();
            self.close(End::Replaced);
            if on.is_some() {
                self.begin();
                self.paused = paused || matches!(on, Some(GoesOn::Before(_)));
            }
        }
    }

    /// What [`Request::StopAfter`] asked for is done.
    fn stopped(&mut self) {
        self.stop_after = false;
        self.stops += 1;
    }

    /// Silences what is playing.
    fn silence(&mut self) {
        self.flowing = false;
        self.fading = None;
        if let Some(output) = self.output.as_mut() {
            let _ = output.pause();
        }
    }

    /// Returns false when asked to quit.
    fn obey(&mut self, request: Request) -> bool {
        if !matches!(
            request,
            Request::Mode(_)
                | Request::Volume(_)
                | Request::VolumeTo(_)
                | Request::VolumeLimit(_)
                | Request::Balance(_)
                | Request::Mono(_)
                | Request::Equalizer(_)
                | Request::Crossfade(_)
                | Request::FadeOut(_)
                | Request::StopAfter(_)
                | Request::Stay(_)
                | Request::Step(_)
                | Request::Edit { .. }
        ) {
            // Whatever happens next, the sound has not gone on unbroken.
            self.flowing = false;
        }
        match request {
            Request::Quit => {
                // Noted first: an output that does not answer may take
                // longer to silence than anyone waits for.
                self.close(End::Stopped);
                self.silence();
                return false;
            }
            Request::Play { queue, start, up } => {
                self.silence();
                // Before the count goes up: it belongs to the old queue.
                self.close(End::Replaced);
                self.queue = queue;
                self.error = None;
                self.plays += 1;
                self.broken = 0;
                self.order.begin(self.queue.len(), start, up);
                if !self.queue.is_empty() {
                    self.begin();
                }
            }
            Request::Resume {
                queue,
                start,
                order,
                position_ms,
                next,
                extra,
            } => {
                self.silence();
                self.close(End::Replaced);
                self.queue = queue;
                self.error = None;
                self.plays += 1;
                self.broken = 0;
                self.order
                    .resume(self.queue.len(), start, &order, next, extra);
                if !self.queue.is_empty() {
                    self.begin();
                    self.paused = true;
                    self.from_ms = position_ms;
                }
            }
            Request::Toggle => {
                if !self.loaded() {
                    self.play_again();
                    return true;
                }
                self.paused = !self.paused;
                // Whoever pauses it is awake: it comes back as it was.
                if let Some(quiet) = self.quiet.as_mut() {
                    quiet.turn(true, COMES_BACK_MS);
                }
                if !self.paused {
                    self.error = None;
                }
                // One still to be opened has nothing to silence.
                if self.decoder.is_some()
                    && let Some(output) = self.output.as_mut()
                {
                    let _ = if self.paused {
                        output.pause()
                    } else {
                        output.resume()
                    };
                }
            }
            Request::Next => {
                if self.loaded() {
                    self.silence();
                    self.close(End::Skipped);
                    self.broken = 0;
                    if self.order.skip() {
                        self.begin();
                    }
                }
            }
            Request::Previous => {
                if self.loaded() {
                    self.silence();
                    if self.position_ms() > RESTART_AFTER_MS || !self.order.back() {
                        self.restart();
                    } else {
                        self.close(End::Skipped);
                        self.begin();
                    }
                } else {
                    self.play_again();
                }
            }
            Request::Step(next) => {
                let there = match next {
                    true => self.order.skip(),
                    false => self.order.back(),
                };
                if there {
                    self.silence();
                    self.close(End::Skipped);
                    self.error = None;
                    self.broken = 0;
                    self.begin();
                }
            }
            Request::Edit { queue, new } => self.edit(queue, &new),
            Request::GoTo { play, index } => {
                self.jumps += 1;
                if play == self.plays && self.order.go_to(index) {
                    self.silence();
                    // Before anything else is on: it is the old one's end.
                    self.close(End::Replaced);
                    self.error = None;
                    self.broken = 0;
                    self.begin();
                }
            }
            Request::Seek {
                play,
                index,
                position_ms,
            } => {
                self.seeks += 1;
                if play == self.plays && index == self.order.index() && !self.queue.is_empty() {
                    self.seek(position_ms);
                }
            }
            Request::Stay(on) => self.staying = on,
            Request::Mode(mode) => self.order.set_mode(mode),
            Request::VolumeTo(step) => self.level_due |= self.heard().set(step),
            Request::Mono(on) => self.mono = on.then(Mono::default),
            Request::Equalizer(curve) => {
                // With it a 16-bit song goes out as 24 bits. If the output is
                // set up for the other, the song goes on from here with a new
                // start. Otherwise it goes on unbroken.
                let narrow = self.decoder.as_ref().map(|d| !d.format().wide());
                let starts_again = narrow == Some(true)
                    && self.setup.is_some()
                    && curve.is_some() != self.equalizer.is_some();
                match self.equalizer.as_mut() {
                    Some(equalizer) if curve.is_some() || narrow == Some(false) => {
                        equalizer.set(curve);
                    }
                    _ => self.equalizer = curve.map(Equalizer::new),
                }
                if starts_again {
                    self.seek(self.position_ms());
                }
            }
            Request::Crossfade(seconds) => self.crossfade_s = seconds,
            Request::FadeOut(Some(ms)) => {
                if self.loaded() && !self.paused {
                    self.quiet
                        .get_or_insert_with(|| Quiet::new(ms))
                        .turn(false, ms);
                }
            }
            Request::FadeOut(None) => {
                if let Some(quiet) = self.quiet.as_mut() {
                    quiet.turn(true, COMES_BACK_MS);
                }
            }
            Request::StopAfter(on) => self.stop_after = on,
            Request::Balance(balance) => {
                self.level_due |= self.balance != balance;
                self.balance = balance;
            }
            Request::VolumeLimit(step) => {
                self.level_due |= self.volume.limit(step);
                if let Some(other) = self.other.as_mut() {
                    self.level_due |= other.volume.limit(step);
                }
            }
            Request::Volume(steps) => {
                let volume = self.heard();
                let mut changed = false;
                for _ in 0..steps.unsigned_abs() {
                    changed |= if steps > 0 {
                        volume.up()
                    } else {
                        volume.down()
                    };
                }
                self.level_due |= changed;
            }
        }
        true
    }

    /// All the steps the same way that are waiting behind this one, as one.
    /// A held volume key asks for them faster than headphones may take them
    /// (each is a call to the Bluetooth service), and a line of them would
    /// go on turning the volume up after the key was let go.
    fn gathered(&mut self, mut steps: i8) -> i8 {
        while self.waiting.is_none() {
            match self.inbox.try_recv() {
                Ok(Request::Volume(more)) if more.signum() == steps.signum() => {
                    steps = steps.saturating_add(more);
                }
                Ok(other) => self.waiting = Some(other),
                Err(_) => break,
            }
        }
        steps
    }

    /// The last of the levels that are waiting behind this one: a finger on
    /// a volume bar asks for many, and only where it is now matters.
    fn newest(&mut self, mut step: u8) -> u8 {
        while self.waiting.is_none() {
            match self.inbox.try_recv() {
                Ok(Request::VolumeTo(newer)) => step = newer,
                Ok(other) => self.waiting = Some(other),
                Err(_) => break,
            }
        }
        step
    }

    fn run<F>(mut self, make_output: F)
    where
        F: FnMut() -> Result<Box<dyn Output>, String>,
    {
        let mut make_output = make_output;
        loop {
            // With nothing to play, sleep until asked for something. A track
            // paused before it was opened waits for the pause to end.
            let idle = !self.loaded() || self.paused;
            if self.stop_after && !self.loaded() {
                // It has stopped without that.
                self.stopped();
                self.publish();
            }
            self.see_where();
            self.set_level();
            let request = if self.quitting.load(Ordering::Relaxed) {
                Some(Request::Quit)
            } else if self.waiting.is_some() {
                self.waiting.take()
            } else if idle {
                match self.inbox.recv_timeout(Duration::from_millis(200)) {
                    Ok(request) => Some(request),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => Some(Request::Quit),
                }
            } else {
                match self.inbox.try_recv() {
                    Ok(request) => Some(request),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Request::Quit),
                }
            };
            if let Some(mut request) = request {
                match &mut request {
                    Request::Volume(steps) => *steps = self.gathered(*steps),
                    Request::VolumeTo(step) => *step = self.newest(*step),
                    _ => {}
                }
                let carry_on = self.obey(request);
                self.publish();
                if !carry_on {
                    return;
                }
                continue;
            }
            if idle {
                if let Some(output) = self.output.as_mut() {
                    output.idle();
                }
                continue;
            }
            if self.to_open {
                // The card is opened the first time something is to be
                // played, and tried again each time until it has opened.
                if self.output.is_none() {
                    match make_output() {
                        Ok(output) => {
                            self.output = Some(output);
                            self.no_output = None;
                        }
                        Err(why) => {
                            self.error = Some(why.clone());
                            self.no_output = Some(why);
                        }
                    }
                }
                self.open();
                self.publish();
                continue;
            }

            // Playing: one block.
            let (Some(decoder), Some(output)) = (self.decoder.as_mut(), self.output.as_mut())
            else {
                continue;
            };
            match output.ready() {
                Ready::Yes => {}
                Ready::NotYet => {
                    // The track waits where it is, and what is asked for
                    // meanwhile is done at once.
                    self.waiting = self.inbox.recv_timeout(ASK_AGAIN).ok();
                    continue;
                }
                Ready::Lost(why) => {
                    // Nothing is wrong with the track: it is paused where it
                    // is, until somebody asks for it to go on.
                    self.error = Some(why);
                    self.paused = true;
                    self.publish();
                    continue;
                }
            }
            let channels = usize::from(self.channels.max(1));
            // An error says whether it was the output's, with why.
            let step = match decoder.next_block() {
                Ok(Some(samples)) => {
                    let frames = (samples.len() / channels) as u64;
                    let samples = match self.fading.as_mut() {
                        Some(fading) => fading.mix(samples),
                        None => samples,
                    };
                    let samples = match self.mono.as_mut() {
                        Some(mono) if channels == 2 => mono.mix(samples),
                        _ => samples,
                    };
                    let samples = match self.equalizer.as_mut() {
                        Some(equalizer) => equalizer.shape(samples, self.rate, channels),
                        None => samples,
                    };
                    let samples = match self.quiet.as_mut() {
                        Some(quiet) => quiet.shape(samples, self.rate, channels),
                        None => samples,
                    };
                    let written = output
                        .write(samples)
                        .map(|()| Some(frames))
                        .map_err(|why| (true, why));
                    self.equalizer.take_if(|equalizer| equalizer.has_ended());
                    self.fading.take_if(|fading| fading.has_ended());
                    self.quiet.take_if(|quiet| quiet.is_over());
                    written
                }
                Ok(None) => Ok(None),
                Err(why) => Err((false, why)),
            };
            match step {
                Ok(Some(frames)) => {
                    self.frames += frames;
                    self.look_ahead();
                    if let Some(quiet) = self.quiet.as_mut().filter(|quiet| quiet.is_gone()) {
                        // What was to be heard has been, and what has not
                        // been heard yet cannot be.
                        quiet.turn(true, COMES_BACK_MS);
                        self.paused = true;
                        if let Some(output) = self.output.as_mut() {
                            let _ = output.pause();
                        }
                    } else if let Some(frames) = self.fades_now() {
                        self.fade(frames);
                    }
                }
                Ok(None) if self.staying => {
                    // A place in it is being chosen: it is not to go away
                    // under the finger. What comes next starts afresh.
                    if !std::mem::replace(&mut self.rested, true) {
                        let _ = output.finish();
                        self.setup = None;
                    }
                    self.waiting = self.inbox.recv_timeout(ASK_AGAIN).ok();
                }
                Ok(None) => {
                    // The end of the track: on to the next, or stop.
                    self.broken = 0;
                    let goes_on = self.order.go_on();
                    if (!goes_on || self.stop_after) && !self.rested {
                        let _ = output.finish();
                    }
                    self.close(End::Finished);
                    if goes_on {
                        self.begin();
                        self.flowing = !self.stop_after;
                        self.paused = self.stop_after;
                    }
                    if self.stop_after {
                        self.stopped();
                    }
                }
                Err((outputs, why)) => {
                    self.error = Some(why.clone());
                    self.close(End::Failed(why));
                    // A file that breaks off is passed over. Sound that
                    // stops being taken (headphones gone) is not the
                    // file's fault: playing stops there.
                    if !outputs {
                        if self.position_ms() > RESTART_AFTER_MS {
                            self.broken = 0;
                        }
                        if self.pass_over() {
                            self.begin();
                        }
                    }
                }
            }
            self.publish();
        }
    }
}
