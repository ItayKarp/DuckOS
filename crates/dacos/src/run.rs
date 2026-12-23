//! `dacos run`: the interface and the audio together, on the owner's music.
//!
//! The first time the halves meet. It indexes the music folder (or reads an
//! index made before), builds today's mixes from it, shows them on the panel
//! and lets the buttons drive: choosing a song plays it through the DAC.
//!
//! Every play is written to the listening log as it ends, and the log is
//! read when the mixes are built, so they follow what is listened to. The
//! index, the log and the day's mixes are kept in a folder of DACOS's own
//! on the card (`.dacos`).
//!
//! Beside the stock player, that must be paused first.

// Off the player only the tests use most of this: there is no panel to run on.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dacos_audio::{Request, Service, Volume};
use dacos_bt::remote::{Announcer, Playing};
use dacos_daily::{CardCovers, Ids, Params, RefreshOptions, Sources, Today, build, refresh};
use dacos_events::Event;
use dacos_library::{LibIndex, ScanOptions, scan};
use dacos_ui_model::battery::{Charge, Gauge};
use dacos_ui_model::catalog::TrackId;
use dacos_ui_model::{Edit, Order, PlayMode, PlayedFrom, Player, PlayerState, Said, Taste};

use crate::arrivals::{self, Library, NewSongs, Paths};
use crate::last::{Keeper, Last};
use crate::playlog::{self, About, PlayLog};

pub struct Options {
    /// The folder the music is in: the card's top folder on the player.
    pub music: PathBuf,
    /// The folder DACOS keeps its own files in: the index, the listening
    /// log and the day's mixes. `.dacos` in the music folder if not given.
    pub data: Option<PathBuf>,
    /// Where the index is kept, if not in the data folder.
    pub library: Option<PathBuf>,
    /// The level to begin at: if not given, the last one, but not a loud one.
    pub volume: Option<u8>,
    pub ceiling: u8,
    /// How long it runs: if not given, until the player is turned off.
    pub seconds: Option<u32>,
    /// The stock player is not running behind it, but can be started.
    pub alone: bool,
    pub device: PathBuf,
}

/// The interface's player, backed by the audio thread.
///
/// The interface asks for the state many times a frame and expects it to
/// change only when it lets time pass, so the state is a copy that is
/// brought up to date in [`Player::tick`].
pub struct RealPlayer {
    service: Service,
    /// Changed from outside when songs come while DACOS runs.
    paths: Paths,
    /// The queue as the interface gave it: (track, length in ms).
    queue: Vec<(TrackId, u32)>,
    /// Which entries of `queue` were sent to the audio thread, in order.
    sent: Vec<usize>,
    state: PlayerState,
    /// The `Play` request the state is waiting to see taken up.
    awaiting: Option<u64>,
    plays_sent: u64,
    /// The queues sent, for naming the plays the audio thread reports: the
    /// end of a track from the queue before arrives after the next queue has
    /// been sent. One it has left, and told all of, is forgotten.
    rounds: VecDeque<Round>,
    /// Which of them it was last seen to play.
    round_seen: u64,
    log: Option<PlayLog>,
    /// Seconds local time is ahead of UTC: it follows the clock.
    ahead: Arc<AtomicI32>,
    /// The order of playing the audio thread last told of, or will: places
    /// in `sent`. Empty while it is not known.
    order: Arc<[usize]>,
    /// How many of `order` after the one that is on are Up Next, and whether
    /// that one came from there.
    next: usize,
    extra: bool,
    /// Where the mode is remembered.
    mode_file: Option<PathBuf>,
    /// Which of `sent` is on.
    at_sent: usize,
    from: PlayedFrom,
    /// The tracks sent, for `keeper`.
    tracks: Arc<[TrackId]>,
    keeper: Option<Keeper>,
    /// What `keeper` was last given, and how long until it is given more.
    kept: Last,
    keep_in_ms: Option<u32>,
    /// Tells Bluetooth headphones whether music plays.
    announcer: Option<Announcer>,
    seeks_sent: u64,
    /// A place gone to that the audio thread has not taken up yet.
    sought: Option<Sought>,
    /// How many times a track of the queue was gone to.
    jumps_sent: u64,
    /// Counts the queues and the orders of playing them.
    queue_version: u64,
}

/// A place in a song that was asked for.
#[derive(Debug, Clone, Copy)]
struct Sought {
    /// What the audio thread's count of `Seek` requests reads once it has it.
    count: u64,
    track: TrackId,
    position_ms: u32,
}

/// What headphones are told of this state.
fn told_of(state: &PlayerState) -> Playing {
    match state.track {
        None => Playing::Stopped,
        Some(_) if state.playing => Playing::Playing,
        Some(_) => Playing::Paused,
    }
}

/// The volume DACOS begins at is no louder than this, whatever it was when
/// it was last on: 30 dB below full. Other earphones may be in it by now.
const LOUDEST_START: u8 = 40;
/// Another song, a pause or another mode is kept this soon.
const KEEP_CHANGE_MS: u32 = 1_000;
/// The place in the song and the volume are kept this often while they
/// change.
const KEEP_PLACE_MS: u32 = 15_000;

/// The volume to begin at, if the listener did not say one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn first_volume(last: Option<&Last>) -> u8 {
    last.map_or(crate::play::DEFAULT_VOLUME, |last| {
        last.volume.min(LOUDEST_START)
    })
}

/// One queue as it was sent to the audio thread.
struct Round {
    /// Its number: what the audio thread's count of `Play` requests reads
    /// while it plays.
    play: u64,
    /// (track, length in ms), in the order sent.
    tracks: Vec<(TrackId, u32)>,
    /// Which places in `tracks` were put in by hand.
    added: Vec<usize>,
    /// The place in `tracks` it started at, if that is still there.
    start: Option<usize>,
    from: PlayedFrom,
    /// The places in `tracks` the listener chose, whose plays have not been
    /// written yet. If one comes round again (Previous, back to it) that
    /// time was not a choice.
    chosen: Vec<usize>,
    /// The track it starts with was begun before DACOS was last turned off,
    /// and its play now has not been written yet.
    taken_up: bool,
}

impl RealPlayer {
    /// The order of playing is not the queue's.
    fn shuffled(&self) -> bool {
        self.state.mode == PlayMode::Shuffle
    }

    pub fn new(service: Service, paths: HashMap<TrackId, PathBuf>) -> RealPlayer {
        let status = service.status();
        RealPlayer {
            service,
            paths: Arc::new(Mutex::new(paths)),
            queue: Vec::new(),
            sent: Vec::new(),
            state: PlayerState {
                volume: status.volume_step,
                ..PlayerState::default()
            },
            awaiting: None,
            plays_sent: 0,
            rounds: VecDeque::new(),
            round_seen: 0,
            log: None,
            ahead: Arc::default(),
            order: Arc::default(),
            next: 0,
            extra: false,
            mode_file: None,
            at_sent: 0,
            from: PlayedFrom::default(),
            tracks: Arc::default(),
            keeper: None,
            kept: Last::default(),
            keep_in_ms: None,
            announcer: None,
            seeks_sent: 0,
            sought: None,
            jumps_sent: 0,
            queue_version: 0,
        }
    }

    /// Where it looks for the files, for whoever finds out that they changed.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn paths(&self) -> Paths {
        self.paths.clone()
    }

    fn path(&self, track: TrackId) -> Option<PathBuf> {
        let paths = self.paths.lock().unwrap_or_else(PoisonError::into_inner);
        paths.get(&track).cloned()
    }

    /// Has `announcer` told what plays from here on.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn announced_by(mut self, announcer: Announcer) -> RealPlayer {
        self.announcer = Some(announcer);
        self
    }

    /// Takes up `last`, paused, and keeps where it is in `file` from here on.
    /// `length_ms` says how long a track is.
    pub fn remembering_place(
        mut self,
        file: PathBuf,
        last: Option<Last>,
        length_ms: impl Fn(TrackId) -> u32,
    ) -> RealPlayer {
        let last = last.map(|last| last.of_those(|track| self.path(track).is_some()));
        if let Some(last) = last.filter(|last| !last.tracks.is_empty()) {
            // Loop One too: its song is still the one that is on.
            self.set_mode(last.mode);
            let tracks: Vec<(TrackId, u32)> =
                last.tracks.iter().map(|&t| (t, length_ms(t))).collect();
            let queue = last.tracks.iter().filter_map(|&t| self.path(t)).collect();
            self.sent = (0..tracks.len()).collect();
            self.queue = tracks;
            self.from = last.from;
            self.at_sent = last.at;
            let (track, length) = self.queue[last.at];
            self.state.track = Some(track);
            self.state.duration_ms = length;
            self.state.position_ms = last.position_ms.min(length);
            let mut order = Order::new(1);
            order.set_mode(last.mode);
            order.resume(self.sent.len(), last.at, &last.order, last.next, last.extra);
            if self.shuffled() && *order.places() != last.order {
                // It is shuffled anew, over there.
                self.not_known_yet(0);
            } else {
                self.take_order(&order);
            }
            self.sent_a_queue(Some(last.at), Vec::new(), true, self.by_hand());
            self.service.send(Request::Resume {
                queue,
                start: last.at,
                order: last.order.to_vec(),
                position_ms: last.position_ms,
                next: last.next,
                extra: last.extra,
            });
        }
        self.kept = self.place();
        self.keeper = Some(Keeper::start(file));
        self
    }

    /// The order as it is known here, to work with as the audio thread does.
    fn known_order(&self) -> Order {
        Order::seen(
            self.state.mode,
            self.order.clone(),
            self.state.queue_index,
            self.next,
            self.extra,
        )
    }

    /// The order is this one from here on.
    fn take_order(&mut self, order: &Order) {
        self.order = order.places().clone();
        (self.next, self.extra) = (order.up_next(), order.from_up_next());
        self.state.queue_index = order.at();
        self.state.queue_len = self.order.len();
        self.state.up_next = self.next;
    }

    /// The order is not known before the audio thread has shuffled it; `up`
    /// of what was sent are Up Next.
    fn not_known_yet(&mut self, up: usize) {
        self.order = Arc::default();
        (self.next, self.extra) = (up, false);
        self.state.queue_index = 0;
        self.state.queue_len = self.sent.len();
        self.state.up_next = up;
    }

    /// The places of those put in by hand, of the ones sent.
    fn by_hand(&self) -> Vec<usize> {
        let at = self.state.queue_index;
        let from = if self.extra { at } else { at + 1 };
        let up = self.order.get(from..=at + self.next);
        up.unwrap_or_default().to_vec()
    }

    /// Notes that the queue goes to the audio thread, for the log. `chosen`
    /// are the places the listener chose, of those sent, and `added` those
    /// that were put in by hand.
    fn sent_a_queue(
        &mut self,
        start: Option<usize>,
        chosen: Vec<usize>,
        taken_up: bool,
        added: Vec<usize>,
    ) {
        let tracks: Vec<_> = self.sent.iter().map(|&at| self.queue[at]).collect();
        self.tracks = tracks.iter().map(|&(track, _)| track).collect();
        self.plays_sent += 1;
        self.awaiting = Some(self.plays_sent);
        self.queue_version += 1;
        self.rounds.push_back(Round {
            play: self.plays_sent,
            tracks,
            added,
            start,
            from: self.from,
            chosen,
            taken_up,
        });
    }

    /// Where it is, to be kept.
    fn place(&self) -> Last {
        let state = &self.state;
        let ended = !state.playing && state.position_ms >= state.duration_ms;
        Last {
            volume: state.volume,
            mode: state.mode,
            from: self.from,
            tracks: self.tracks.clone(),
            at: self.at_sent,
            // Not at the end of a song with nothing after it.
            position_ms: if ended { 0 } else { state.position_ms },
            order: self.order.clone(),
            next: self.next,
            extra: self.extra,
        }
    }

    /// Has it kept, when it is time to.
    fn keep_place(&mut self, elapsed_ms: u32) {
        let Some(keeper) = &self.keeper else {
            return;
        };
        let now = self.place();
        if now == self.kept {
            self.keep_in_ms = None;
            return;
        }
        let only_further = now.at == self.kept.at
            && now.mode == self.kept.mode
            && Arc::ptr_eq(&now.tracks, &self.kept.tracks)
            && self.state.playing;
        let soon = if only_further {
            KEEP_PLACE_MS
        } else {
            KEEP_CHANGE_MS
        };
        let left = self.keep_in_ms.map_or(soon, |left| left.min(soon));
        if left > elapsed_ms {
            self.keep_in_ms = Some(left - elapsed_ms);
            return;
        }
        self.keep_in_ms = None;
        keeper.keep(now.clone());
        self.kept = now;
    }

    /// Takes up the mode kept in `file`, and keeps every change of it there.
    /// Loop One is not taken up: it was for a song that is no longer on.
    pub fn remembering_mode(mut self, file: PathBuf) -> RealPlayer {
        let kept = std::fs::read_to_string(&file).ok();
        let kept = kept.and_then(|name| PlayMode::named(&name));
        if let Some(mode) = kept.filter(|&mode| mode != PlayMode::LoopOne) {
            self.set_mode(mode);
        }
        self.mode_file = Some(file);
        self
    }

    /// Writes every play to `log` from here on.
    pub fn logging_to(mut self, log: PlayLog, ahead: Arc<AtomicI32>) -> RealPlayer {
        self.log = Some(log);
        self.ahead = ahead;
        self
    }

    /// Writes something said about a song to the log, at once.
    fn log_said(&mut self, track: TrackId, said: Said) {
        let Some(log) = self.log.as_mut() else {
            return;
        };
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs().min(u64::from(u32::MAX)) as u32);
        let event = playlog::feedback_for(track, said, time, self.ahead.load(Ordering::Relaxed));
        match log.write(&event).and_then(|()| log.sync()) {
            Ok(()) => println!("  logged: {}", playlog::describe(&event)),
            Err(why) => {
                println!(
                    "  the listening log cannot be written ({why}): plays are no longer logged"
                );
                self.log = None;
            }
        }
    }

    /// Writes the plays that have ended since the last call to the log.
    fn log_played(&mut self) {
        let played = self.service.take_played();
        if played.is_empty() {
            return;
        }
        // Why a track would not play goes in the run's printout: the
        // listening log only says that it did not.
        for played in &played {
            if let dacos_audio::End::Failed(why) = &played.end {
                println!("  could not play {}: {why}", played.path.display());
            }
        }
        let Some(log) = self.log.as_mut() else {
            return;
        };
        let mut failed = None;
        for played in &played {
            let Some(round) = self.rounds.iter_mut().find(|r| r.play == played.play) else {
                continue;
            };
            let Some(&(track, known_length_ms)) = round.tracks.get(played.index) else {
                continue;
            };
            let choice = round.chosen.iter().position(|&at| at == played.index);
            let chosen = choice.map(|at| round.chosen.remove(at)).is_some();
            let mut played = played.clone();
            if Some(played.index) == round.start && std::mem::take(&mut round.taken_up) {
                // Skipped soon after DACOS was turned on is not a song given
                // up early: the rest of it was heard before that.
                if matches!(
                    played.end,
                    dacos_audio::End::Skipped | dacos_audio::End::Replaced
                ) {
                    played.end = dacos_audio::End::Stopped;
                }
            }
            let event = playlog::event_for(
                &played,
                &About {
                    track,
                    known_length_ms,
                    from: round.from,
                    added: round.added.contains(&played.index),
                    user_started: chosen,
                    utc_offset_s: self.ahead.load(Ordering::Relaxed),
                },
            );
            match log.write(&event) {
                Ok(()) => println!("  logged: {}", playlog::describe(&event)),
                Err(why) => {
                    failed = Some(why);
                    break;
                }
            }
        }
        if failed.is_none() {
            failed = log.sync().err();
        }
        if let Some(why) = failed {
            // Music goes on without the log, but not silently.
            println!("  the listening log cannot be written ({why}): plays are no longer logged");
            self.log = None;
        }
    }

    fn refresh(&mut self) {
        let status = self.service.status();
        self.state.volume = status.volume_step;
        self.round_seen = status.plays;
        if let Some(wanted) = self.awaiting {
            if status.plays < wanted {
                // Still describes what was playing before. Keep the guess.
                return;
            }
            self.awaiting = None;
        }
        if self.queue.is_empty() || status.jumps < self.jumps_sent {
            // Or it has not gone yet to the track it was sent to.
            return;
        }
        let Some(&at) = self.sent.get(status.index) else {
            return;
        };
        let (track, length_ms) = self.queue[at];
        self.at_sent = status.index;
        self.state.track = Some(track);
        if !Arc::ptr_eq(&self.order, &status.order) {
            // The guess after a change to the queue is this one already.
            if self.order != status.order {
                self.queue_version += 1;
            }
            self.order = status.order.clone();
        }
        (self.next, self.extra) = (status.next, status.extra);
        self.state.queue_index = status.at;
        self.state.queue_len = self.order.len();
        self.state.up_next = self.next;
        self.state.playing = status.playing;
        self.state.duration_ms = if status.length_ms > 0 {
            status.length_ms
        } else {
            length_ms
        };
        // A place that was gone to counts from the moment it was asked for: the
        // bar must not go back while the audio thread is on its way there.
        self.sought = self
            .sought
            .filter(|sought| status.seeks < sought.count && sought.track == track);
        self.state.position_ms = if let Some(sought) = self.sought {
            sought.position_ms
        } else if status.loaded {
            status.position_ms.min(self.state.duration_ms)
        } else if status.error.is_none() {
            // Played to the end of the queue: it rests there.
            self.state.duration_ms
        } else {
            0
        };
    }
}

impl Player for RealPlayer {
    fn state(&self) -> PlayerState {
        self.state.clone()
    }

    fn queued(&self, index: usize) -> Option<TrackId> {
        let &at = self.sent.get(*self.order.get(index)?)?;
        self.queue.get(at).map(|&(track, _)| track)
    }

    fn queue_version(&self) -> u64 {
        self.queue_version
    }

    fn playing_from(&self) -> PlayedFrom {
        self.from
    }

    fn play_at(&mut self, index: usize) {
        let place = self.order.get(index).copied();
        let Some((place, &at)) = place.and_then(|p| Some((p, self.sent.get(p)?))) else {
            return;
        };
        let mut order = self.known_order();
        order.go_to(place);
        self.take_order(&order);
        let (track, length_ms) = self.queue[at];
        self.at_sent = place;
        self.sought = None;
        self.state.track = Some(track);
        self.state.position_ms = 0;
        self.state.duration_ms = length_ms;
        self.state.playing = true;
        if let Some(round) = self.rounds.back_mut() {
            round.chosen.push(place);
        }
        self.jumps_sent += 1;
        self.service.send(Request::GoTo {
            play: self.plays_sent,
            index: place,
        });
    }

    fn edit_queue(&mut self, mut edit: Edit) {
        // Only what has a file can be sent.
        if let Edit::Add { tracks, .. } = &mut edit {
            tracks.retain(|&(track, _)| self.path(track).is_some());
            if tracks.is_empty() {
                return;
            }
        }
        // `None` too while there is nothing, or the order is not known.
        let Some(new) = self.known_order().edited(self.sent.len(), &edit) else {
            return;
        };
        // What was not sent before is not in the order, and goes.
        let sent: Vec<_> = self.sent.iter().map(|&at| self.queue[at]).collect();
        let queue = new.queue(&sent, &edit);
        let paths = queue.iter().map(|&(track, _)| self.path(track));
        let Some(paths) = paths.collect::<Option<Vec<_>>>() else {
            return;
        };

        // What the audio thread will make of it, shown at once. The song
        // that is on is still on, or, at rest after the end of the queue,
        // gives way to what is after it now, which waits.
        let state = &self.state;
        let ended = !state.playing && state.position_ms >= state.duration_ms;
        let rests = ended && !self.known_order().has_next();
        self.sent = (0..queue.len()).collect();
        self.queue = queue;
        let mut order = Order::seen(
            self.state.mode,
            new.order.clone().into(),
            new.at,
            new.next,
            new.extra,
        );
        let on = order.index();
        if rests && order.has_next() {
            order.skip();
        }
        self.take_order(&order);
        self.at_sent = order.index();
        if self.at_sent != on {
            let (track, length_ms) = self.queue[self.at_sent];
            self.sought = None;
            self.state.track = Some(track);
            self.state.position_ms = 0;
            self.state.duration_ms = length_ms;
        }

        // What the log has still to be told of the queue before holds for
        // this one: the song that is on goes on in it.
        let last = self.rounds.back();
        let start = last.and_then(|round| new.now(round.start?));
        let chosen = last.map_or(Vec::new(), |round| {
            let chosen = round.chosen.iter();
            chosen.filter_map(|&place| new.now(place)).collect()
        });
        let taken_up = last.is_some_and(|round| round.taken_up) && start.is_some();
        self.sent_a_queue(start, chosen, taken_up, self.by_hand());
        self.service.send(Request::Edit { queue: paths, new });
    }

    fn play_queue(&mut self, mut tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom) {
        // Up Next is kept, behind them.
        let started = tracks.len();
        let up: Vec<usize> = if self.order.is_empty() {
            // Shuffled a moment ago, and not known yet: it is the last of
            // what was sent.
            let sent = self.sent.len();
            (sent - self.next.min(sent)..sent).collect()
        } else {
            let at = self.state.queue_index;
            let up = self.order.get(at + 1..=at + self.next);
            up.unwrap_or_default().to_vec()
        };
        tracks.extend(up.iter().map(|&place| self.queue[self.sent[place]]));

        // Only what has a file goes to the audio thread; the interface's
        // queue keeps every entry, so positions are translated.
        let mut paths = Vec::new();
        let mut sent = Vec::new();
        for (at, (track, _)) in tracks.iter().enumerate() {
            if let Some(path) = self.path(*track) {
                paths.push(path);
                sent.push(at);
            }
        }
        let of_it = sent.iter().filter(|&&at| at < started).count();
        if of_it == 0 {
            return;
        }
        let up = sent.len() - of_it;
        self.sent = sent;
        // Start at the one asked for, or the first after it that has a file.
        let start_sent = self.sent[..of_it]
            .iter()
            .position(|&at| at >= start)
            .unwrap_or(of_it - 1);
        self.queue = tracks;
        let at = self.sent[start_sent];
        self.state.track = Some(self.queue[at].0);
        if self.shuffled() {
            self.not_known_yet(up);
        } else {
            let mut order = Order::new(1);
            order.begin(self.sent.len(), start_sent, up);
            self.take_order(&order);
        }
        self.sought = None;
        self.state.position_ms = 0;
        self.state.duration_ms = self.queue[at].1;
        self.state.playing = true;
        self.from = from;
        self.at_sent = start_sent;
        let by_hand = (of_it..self.sent.len()).collect();
        self.sent_a_queue(Some(start_sent), vec![start_sent], false, by_hand);
        self.service.send(Request::Play {
            queue: paths,
            start: start_sent,
            up,
        });
    }

    fn toggle(&mut self) {
        self.service.send(Request::Toggle);
    }

    fn next(&mut self) {
        self.service.send(Request::Next);
    }

    fn tell(&mut self, track: TrackId, said: Said) {
        self.log_said(track, said);
    }

    fn previous(&mut self) {
        self.service.send(Request::Previous);
    }

    fn step(&mut self, next: bool) {
        self.service.send(Request::Step(next));
    }

    fn seek_to(&mut self, position_ms: u32) {
        let Some(track) = self.state.track else {
            return;
        };
        self.seeks_sent += 1;
        self.sought = Some(Sought {
            count: self.seeks_sent,
            track,
            position_ms,
        });
        self.state.position_ms = position_ms;
        self.service.send(Request::Seek {
            play: self.plays_sent,
            index: self.at_sent,
            position_ms,
        });
    }

    fn stay(&mut self, on: bool) {
        self.service.send(Request::Stay(on));
    }

    fn volume_by(&mut self, steps: i8) {
        self.service.send(Request::Volume(steps));
    }

    fn set_volume(&mut self, level: u8) {
        self.service.send(Request::VolumeTo(level));
    }

    fn set_mode(&mut self, mode: PlayMode) {
        self.state.mode = mode;
        // Shuffled or not, the same places mean other songs.
        self.queue_version += 1;
        self.service.send(Request::Mode(mode));
        if let Some(file) = &self.mode_file
            && let Err(why) = std::fs::write(file, mode.name())
        {
            println!("  the play mode cannot be kept ({why})");
            self.mode_file = None;
        }
    }

    fn tick(&mut self, elapsed_ms: u32) {
        self.refresh();
        if let Some(announcer) = &self.announcer {
            announcer.say(told_of(&self.state));
        }
        self.log_played();
        // Whatever ended in the queues before it had been told by then.
        self.rounds.retain(|round| round.play >= self.round_seen);
        self.keep_place(elapsed_ms);
    }
}

impl Drop for RealPlayer {
    fn drop(&mut self) {
        // Where it is, before stopping loses it.
        self.refresh();
        if let Some(keeper) = &self.keeper {
            let now = self.place();
            if now != self.kept {
                keeper.keep(now);
            }
        }
        // What is playing when DACOS is closed is a play too: stopped, which
        // the recommender does not hold against the track.
        self.service.stop();
        self.log_played();
    }
}

/// Seconds the local time zone is ahead of UTC at `unix_seconds`.
pub fn utc_offset_s(unix_seconds: u32) -> i32 {
    // SAFETY: `localtime_r` is given valid pointers to locals, and `tm` is
    // fully written before it is read.
    unsafe {
        let time = unix_seconds as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i32
    }
}

pub fn now_s() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32)
}

/// The index for `music`, brought up to date with what is in the folder.
///
/// The index kept at `library` is read first, if there is one, so every
/// track keeps the id the listening log knows it by; then the folder is
/// scanned against it (files that have not changed are not opened again) and
/// the result is kept at `library`. The second value says whether the index
/// is kept somewhere: without that, ids would not last and plays must not be
/// logged.
pub fn index_for(music: &Path, library: Option<&Path>) -> Result<(LibIndex, bool), String> {
    let saved = match library.filter(|p| p.exists()) {
        Some(path) => Some(LibIndex::read(path)?),
        None => None,
    };
    let started = Instant::now();
    let before = saved.clone().unwrap_or_default();
    let (index, report) = scan(music, &before, &ScanOptions::default())
        .map_err(|e| format!("{}: {e}", music.display()))?;
    println!(
        "library  {} audio files under {} in {:.1} s: {} new, {} unchanged, {} read again, {} could not be read",
        report.files,
        music.display(),
        started.elapsed().as_secs_f64(),
        report.new,
        report.unchanged,
        report.updated + report.moved + report.returned,
        report.unreadable.len()
    );
    let Some(path) = library else {
        return Ok((index, false));
    };
    if saved.as_ref() == Some(&index) {
        println!("library  as kept in {}", path.display());
        return Ok((index, true));
    }
    let written = match path.parent() {
        Some(folder) => std::fs::create_dir_all(folder).map_err(|e| e.to_string()),
        None => Ok(()),
    }
    .and_then(|()| index.write(path));
    match written {
        Ok(()) => {
            println!("library  kept in {}", path.display());
            Ok((index, true))
        }
        Err(why) => {
            println!("library  could not be kept in {} ({why})", path.display());
            // The one read from there is still there, and still good for
            // every track it lists.
            Ok((index, saved.is_some()))
        }
    }
}

/// What `dacos run` starts from: the library, today's mixes built with what
/// has been listened to, and the log to write plays to.
pub struct Start {
    pub index: LibIndex,
    /// Track ids will mean the same tracks the next time.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub index_kept: bool,
    pub today: Today,
    /// Plays read from the log.
    pub heard: usize,
    /// What the listener said about songs, oldest first: likes and hides
    /// from any day, and what is not for a mix from today's mixes only.
    pub said: Vec<(TrackId, Said)>,
    pub log: Option<PlayLog>,
    pub utc_offset_s: i32,
}

/// The folder DACOS keeps its own files in.
pub fn data_folder(options: &Options) -> PathBuf {
    options
        .data
        .clone()
        .unwrap_or_else(|| options.music.join(".dacos"))
}

/// Where the sign-in to Telegram is kept: in the player's own memory. With it
/// anybody has the listener's account, so it must not travel with a card.
#[cfg(target_os = "linux")]
const SIGNED_IN: &str = "/usr/data/dacos/telegram";

/// Where the index is kept.
fn library_file(options: &Options) -> PathBuf {
    let usual = || data_folder(options).join("library.tsv");
    options.library.clone().unwrap_or_else(usual)
}

/// Reads and brings up to date everything kept in the data folder.
///
/// Nothing here stops the music: a folder that cannot be written (a card
/// mounted read-only) or a log that cannot be read is said, and DACOS goes
/// on without it.
pub fn start(options: &Options, now: u32, utc_offset_s: i32) -> Result<Start, String> {
    let data = data_folder(options);
    let (index, index_kept) = index_for(&options.music, Some(&library_file(options)))?;
    Ok(start_from(index, index_kept, &data, now, utc_offset_s))
}

/// The same, for an index already in hand. `index_kept` says whether that
/// index is kept somewhere, so that its ids will still mean the same tracks
/// next time.
pub fn start_from(
    index: LibIndex,
    index_kept: bool,
    data: &Path,
    now: u32,
    utc_offset_s: i32,
) -> Start {
    let log_path = data.join("events.log");
    let (events, log_readable): (Vec<Event>, bool) = match playlog::read(&log_path) {
        Ok(events) => (events, true),
        Err(why) => {
            println!("events   the listening log cannot be read ({why}); it is left alone");
            (Vec::new(), false)
        }
    };
    let log = if !index_kept {
        println!("events   plays are not logged: with no kept index, track ids would not last");
        None
    } else if !log_readable {
        None
    } else {
        match PlayLog::open(&log_path) {
            Ok(log) => Some(log),
            Err(why) => {
                println!("events   plays are not logged ({why})");
                None
            }
        }
    };
    println!(
        "events   {} plays read from {}{}",
        events.len(),
        log_path.display(),
        if log.is_some() {
            "; new plays are added to it"
        } else {
            ""
        }
    );

    let today = todays_mixes(&index, &events, data, now, utc_offset_s);
    // A mix's slot is today's: a song kept out of it yesterday may well
    // belong in the mix that has its number today. The day is that of the
    // mixes: a clock that has lost the time does not know it.
    let today_began = dacos_daily::job::day_start(today.day, utc_offset_s);
    let said = events
        .iter()
        .filter_map(|event| {
            let said = playlog::said(event)?;
            let today = event.time >= today_began;
            (today || !matches!(said.1, Said::NotForMix(_))).then_some(said)
        })
        .collect();
    Start {
        index,
        index_kept,
        today,
        heard: events.len(),
        said,
        log,
        utc_offset_s,
    }
}

/// The mixes of the day `now` is in: those kept in the data folder if they
/// are today's, or new ones, which are kept there. However many days the
/// player was off, it is one step from the last mixes to today's.
///
/// A clock that has lost the time (a battery that ran empty) does not know
/// what day it is. Mixes from when it was right are then kept as they are:
/// new ones would be for a day years ago, without what was heard since, and
/// would take the place of the last ones, from which the next follow. The new
/// day's come as soon as the clock is right (`arrivals::Library::is_new_day`).
pub fn todays_mixes(
    index: &LibIndex,
    events: &[Event],
    data: &Path,
    now: u32,
    utc_offset_s: i32,
) -> Today {
    let started = Instant::now();
    let params = Params::default();
    let state = data.join("today.tsv");
    if now < playlog::CLOCK_FLOOR
        && let Ok(last) = Today::read(&state)
        && last.built_at >= playlog::CLOCK_FLOOR
        && !last.mixes.is_empty()
    {
        println!("mixes    the last ones, until the clock is right");
        return last;
    }
    let (today, how) = match refresh(
        index,
        events,
        Some(&state),
        now,
        utc_offset_s,
        &params,
        RefreshOptions::default(),
    ) {
        Ok(got) => {
            if let Some(warning) = &got.warning {
                println!("mixes    {warning}");
            }
            (
                got.today,
                if got.loaded {
                    "kept from earlier today"
                } else {
                    "built"
                },
            )
        }
        Err(why) => {
            // They could not be saved. Build them all the same.
            println!("mixes    not kept ({why})");
            let prev = Today::read(&state).ok();
            (
                build(index, events, prev.as_ref(), now, utc_offset_s, &params),
                "built",
            )
        }
    };
    println!(
        "mixes    {} {how} in {:.0} ms: {}",
        today.mixes.len(),
        started.elapsed().as_secs_f64() * 1000.0,
        today
            .mixes
            .iter()
            .map(|m| format!("{} ({})", m.title, m.picks.len()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    today
}

/// What the listener has said about songs, as the interface keeps it.
pub fn taste_from(said: &[(TrackId, Said)], catalog: &dacos_ui_model::Catalog) -> Taste {
    let mut taste = Taste::new();
    for &(track, said) in said {
        taste.apply(catalog, track, said);
    }
    taste
}

/// Puts the calling thread behind the music and the screen.
pub fn behind_the_music() {
    // SAFETY: plain numbers go in, and failing does no harm. On Linux this
    // is for the calling thread alone; elsewhere it would be for all.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 15);
    }
}

/// Has the calling thread run the moment it has something to do, whatever else
/// is running. Only for one that does next to nothing each time: the panel's,
/// which must start the next picture as the last one ends.
#[cfg(target_os = "linux")]
pub fn at_once() {
    // SAFETY: a plain struct goes in, and failing does no harm: the thread
    // then waits for its turn like any other.
    unsafe {
        let mut order: libc::sched_param = std::mem::zeroed();
        order.sched_priority = 1;
        libc::sched_setscheduler(0, libc::SCHED_FIFO, &order);
    }
}

/// Where each track's file is.
pub fn paths_of(index: &LibIndex, music: &Path) -> HashMap<TrackId, PathBuf> {
    index
        .tracks
        .iter()
        .filter(|t| !t.missing && !t.path.is_empty())
        .map(|t| (t.id, music.join(&t.path)))
        .collect()
}

#[cfg(target_os = "linux")]
pub fn run(options: &Options) -> Result<crate::fbdemo::Report, String> {
    use dacos_audio::Output;
    use dacos_audio::alsa::AlsaOutput;
    use dacos_ui::Ui;
    use dacos_ui_model::App;

    use std::sync::atomic::AtomicBool;

    use crate::clock::SystemClock;

    // So that a log from the player says which DACOS wrote it.
    println!("dacos    {}", env!("DACOS_VERSION"));

    crate::memory::set_up();
    if options.alone {
        crate::unused::stop();
    }

    // Before any other thread exists: it changes the environment.
    if let Err(why) = dacos_ui::install_fonts() {
        println!("fonts    {why} (Hebrew titles will be blank)");
    }

    // Started again by itself while nobody was there: nothing is to be seen
    // or heard of that.
    let unseen = crate::itself::times_again() > 0;
    if unseen {
        println!(
            "start    again by itself, time {}",
            crate::itself::times_again()
        );
    }

    // The logo is drawn on the panel, from a thread of its own, while the
    // library is read, the mixes built and the interface made here.
    let mut screen = crate::fbdemo::open_panel(&options.device)?;
    let brightness = screen.remembering_brightness(data_folder(options).join("brightness"));
    let ready = AtomicBool::new(false);
    let give_up = AtomicBool::new(false);
    let clock = Instant::now();
    let (ui, film) = std::thread::scope(|scope| {
        let film = (!unseen).then(|| {
            scope.spawn(|| {
                crate::fbdemo::boot(
                    &mut screen,
                    &ready,
                    &give_up,
                    || clock.elapsed().as_secs_f64() * 1000.0,
                    std::thread::sleep,
                )
            })
        });
        // However the start ends (well, with an error, or by panicking) the
        // film is told, or the scope would wait for it for ever.
        struct Tell<'a>(&'a AtomicBool, &'a AtomicBool);
        impl Drop for Tell<'_> {
            fn drop(&mut self) {
                if !self.0.load(Ordering::Relaxed) {
                    self.1.store(true, Ordering::Relaxed);
                }
            }
        }
        let tell = Tell(&ready, &give_up);
        let ui = (|| {
            let now = now_s();
            let time = SystemClock::open(data_folder(options).join("time-zone"));
            let ahead = time.ahead();
            let offset = ahead.load(Ordering::Relaxed);
            let Start {
                index,
                index_kept,
                today,
                log,
                said,
                ..
            } = start(options, now, offset)?;
            let mut library = Library {
                music: options.music.clone(),
                file: library_file(options),
                data: data_folder(options),
                today,
                ids: Ids::default(),
                ahead: ahead.clone(),
            };
            let shown = arrivals::begin(&mut library, &index, now);
            // Set by the radio code while headphones are connected; read by
            // the playback thread, which then plays to them and not the DAC.
            let to_bluetooth = Arc::new(dacos_audio::Switch::default());
            let switch = to_bluetooth.clone();
            let last_file = data_folder(options).join("last");
            let last = Last::read(&last_file);
            let volume = options
                .volume
                .or(last.as_ref().filter(|_| unseen).map(|last| last.volume))
                .unwrap_or_else(|| first_volume(last.as_ref()));
            println!("volume   {volume}");
            let service = Service::spawn(
                move || {
                    let dac = AlsaOutput::open("hw:0", "hw:0,0")?;
                    let bluetooth = dacos_bt::BluealsaOutput::new(dacos_bt::SoundConfig::default());
                    Ok(Box::new(dacos_audio::Routed::new(
                        Box::new(dac),
                        Box::new(bluetooth),
                        switch.clone(),
                    )) as Box<dyn Output>)
                },
                Volume::new(volume, options.ceiling),
            );
            let mut player = RealPlayer::new(service, paths_of(&index, &options.music));
            if let Some(log) = log {
                player = player.logging_to(log, ahead);
            }
            player = player.remembering_mode(data_folder(options).join("play-mode"));
            if index_kept {
                let length_ms = |track| {
                    shown
                        .track(track)
                        .map_or(0, |t| u32::from(t.duration_s) * 1000)
                };
                player = player.remembering_place(last_file, last, length_ms);
            }
            // Without it they take every tap for "play".
            let radio = dacos_bt::Config::default();
            match Announcer::start(&radio.socket, &radio.adapter, Duration::from_secs(5)) {
                Ok(announcer) => player = player.announced_by(announcer),
                Err(why) => println!("bluetooth: headphones are not told what plays: {why}"),
            }
            let covers = Sources::new(&shown, &index, &options.music);
            let taste = taste_from(&said, &shown);
            drop(index);
            let paths = player.paths();
            let mut app = App::new(shown, Box::new(player))
                .with_taste(taste)
                .with_brightness(brightness)
                // Without the commit, which is for the log.
                .with_version(env!("DACOS_VERSION").split(' ').next().unwrap_or(""))
                .with_clock(Box::new(time))
                .with_battery(Box::new(supplies()));
            if options.alone {
                app = app.with_stock();
                match crate::itself::watch(behind_the_music) {
                    Ok(wrong) => {
                        app = app.with_new_start(Box::new(move || wrong.load(Ordering::Relaxed)));
                    }
                    Err(why) => println!("itself   cannot be compared with the card: {why}"),
                }
            }
            let timeout = data_folder(options).join("screen-off-after");
            app = app.with_screen_off_after(
                screen_off_after(&timeout),
                Box::new(move |after_s| keep_screen_off_after(&timeout, after_s)),
            );
            // Not unless it was asked for: the light costs battery.
            let stays = data_folder(options).join("song-stays");
            app = app.with_song_staying(
                stays.exists(),
                Box::new(move |on| keep_song_staying(&stays, on)),
            );
            let light = data_folder(options).join("song-light");
            app = app.with_song_light(
                song_light(&light),
                Box::new(move |level| keep_song_light(&light, level)),
            );
            // The pull-down panel's Bluetooth is the player's own BlueZ, if
            // it is there to be talked to.
            let mut radio = dacos_bt::Config {
                sound: to_bluetooth,
                ..dacos_bt::Config::default()
            };
            // With the stock player there, BlueZ is not DACOS's to stop.
            if options.alone {
                use dacos_bt::services::Stock;
                Stock::mend();
                radio.services = Some(Arc::new(Mutex::new(Stock::default())));
            }
            // The system has it ready some 15 s after it was turned on, and
            // turns the radio off as the last thing it does about it.
            let ready = Path::new("/tmp/bt_init_ok");
            let radio = if ready.exists() {
                dacos_bt::BluezBluetooth::start(radio)
            } else {
                println!("bluetooth not ready yet: waiting for it");
                Ok(dacos_bt::BluezBluetooth::start_when_ready(radio, ready))
            };
            match radio {
                Ok(radio) => {
                    use dacos_ui_model::bluetooth::{Bluetooth, Power};
                    let on = radio.state().power == Power::On;
                    println!(
                        "bluetooth BlueZ on the system bus; the radio is {}",
                        if on { "on" } else { "off" }
                    );
                    app = app.with_bluetooth(Box::new(radio));
                }
                Err(why) => println!("bluetooth not available: {why}"),
            }
            // Wi-Fi is the player's own wpa_supplicant. What it is for here
            // is the clock.
            if std::path::Path::new("/sys/class/net/wlan0").exists() {
                let wifi = dacos_net::Config {
                    joined: Arc::new(crate::clock::set_from_network),
                    ..dacos_net::Config::default()
                };
                let system = Box::new(dacos_net::Player::default());
                match dacos_net::SupplicantWifi::start(wifi, system) {
                    Ok(wifi) => app = app.with_wifi(Box::new(wifi)),
                    Err(why) => println!("wifi     not available: {why}"),
                }
                // Another version is put in by what started this one, which
                // only `start.sh` does.
                if options.alone {
                    let updates = dacos_net::updater::Config {
                        folder: data_folder(options),
                        version: env!("DACOS_VERSION").to_string(),
                        address: dacos_net::update::ADDRESS.to_string(),
                        keys: dacos_net::update::KEYS.to_vec(),
                        resolv_conf: dacos_net::time::RESOLV_CONF.into(),
                        begin: behind_the_music,
                    };
                    match dacos_net::updater::Updater::start(updates) {
                        Ok(updates) => app = app.with_updates(Box::new(updates)),
                        Err(why) => println!("updates  not available: {why}"),
                    }
                }
            }
            // The first time on this card, the player is set up. Remove the
            // file and it is again.
            let set_up = data_folder(options).join("set-up");
            if !set_up.exists() {
                println!("set-up   the first time on this card");
                app = app.with_set_up(Box::new(move || {
                    match std::fs::write(&set_up, env!("DACOS_VERSION")) {
                        Ok(()) => println!("  set up"),
                        Err(why) => println!("  set up, which was not kept: {why}"),
                    }
                }));
            }
            let covers = CardCovers::start(
                covers,
                crate::covers::SIDES,
                Some(data_folder(options).join("covers")),
                behind_the_music,
            );
            if index_kept {
                let (send, fetched) = std::sync::mpsc::channel();
                match dacos_fetch::Api::built_in() {
                    Some(api) => {
                        let queue = dacos_fetch::Config::new(
                            options.music.clone(),
                            library.file.clone(),
                            now_s,
                            behind_the_music,
                        );
                        let setup = dacos_fetch::Setup {
                            queue,
                            session: SIGNED_IN.into(),
                            api,
                        };
                        let music = dacos_fetch::Music::start(setup, move |song| {
                            // Without the library it is found at the next start.
                            let _ = send.send(song);
                        });
                        app = app.with_add_music(Box::new(music));
                    }
                    None => println!("telegram not in this build"),
                }
                app = app.with_arrivals(Box::new(NewSongs::start(
                    library,
                    arrivals::LETTER_BOX.into(),
                    fetched,
                    paths,
                    covers.sources(),
                    behind_the_music,
                )));
            }
            let mut ui = Ui::new(app).map_err(|e| format!("the interface did not start: {e:?}"))?;
            ui.set_covers(Box::new(covers));
            Ok::<Ui, String>(ui)
        })();
        if ui.is_ok() {
            ready.store(true, Ordering::Relaxed);
        }
        drop(tell);
        (ui, film.map(|film| film.join()))
    });
    let mut ui = ui?;
    match film {
        // Home shows through the logo.
        Some(Ok(Ok(last))) => ui.appear_from(&last),
        Some(Ok(Err(why))) => println!("boot     {why}"),
        Some(Err(_)) => println!("boot     the film stopped early"),
        // The panel is awake and has no light yet; it goes back to sleep.
        None => ui.command(dacos_ui_model::Command::ToggleScreen),
    }
    let (alone, data) = (options.alone, data_folder(options));
    let mut runs_well = || {
        // By now the system has started all it starts.
        if alone {
            crate::unused::stop();
        }
        if alone && let Err(why) = dacos_net::update::works(&data) {
            println!("  that this version works cannot be kept: {why}");
        }
    };
    let (device, seconds) = (&options.device, options.seconds);
    crate::fbdemo::run_live_on(&mut ui, &mut screen, device, seconds, &mut runs_well)
}

#[cfg(not(target_os = "linux"))]
pub fn run(_options: &Options) -> Result<crate::fbdemo::Report, String> {
    Err("dacos run needs the player's panel and sound card; on this system use the simulator (dacos-sim)".into())
}

/// How long the screen stays on that nobody touches, unless something else
/// was chosen in Settings.
const USUAL_SCREEN_OFF_AFTER: Option<u32> = Some(30);

/// The time kept in `file`, in seconds, or "never".
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn screen_off_after(file: &Path) -> Option<u32> {
    let kept = std::fs::read_to_string(file).unwrap_or_default();
    let kept = match kept.trim() {
        "never" => Some(None),
        seconds => seconds.parse().ok().map(Some),
    };
    // Only what could have been chosen: a spoilt file must not leave a
    // screen that goes off at once.
    kept.filter(|kept| {
        dacos_ui_model::SCREEN_OFF_AFTER
            .iter()
            .any(|(s, _)| s == kept)
    })
    .unwrap_or(USUAL_SCREEN_OFF_AFTER)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn keep_screen_off_after(file: &Path, after_s: Option<u32>) {
    let text = after_s.map_or("never".to_string(), |s| s.to_string());
    if let Err(why) = std::fs::write(file, text) {
        println!("  the time until the screen goes off is not kept: {why}");
    }
}

/// The song stays on a dark screen if there is this file.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn keep_song_staying(file: &Path, on: bool) {
    let kept = if on {
        std::fs::write(file, "")
    } else {
        std::fs::remove_file(file)
    };
    if let Err(why) = kept {
        println!("  whether the song stays on the screen is not kept: {why}");
    }
}

/// How bright that song is, as kept in `file`: the least unless it was
/// chosen, since the light costs battery.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn song_light(file: &Path) -> u8 {
    let kept = std::fs::read_to_string(file).unwrap_or_default();
    let kept = kept.trim().parse().ok();
    kept.filter(|&level| level <= 100).unwrap_or(0)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn keep_song_light(file: &Path, level: u8) {
    println!("  the song's light: {level}");
    if let Err(why) = std::fs::write(file, level.to_string()) {
        println!("  the song's light is not kept: {why}");
    }
}

/// The power supplies as Linux lists them: a folder each.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Supplies {
    folder: PathBuf,
    /// What was last written to the log.
    said: String,
    /// Rung when the kernel says that one of them has changed.
    bell: Arc<AtomicBool>,
    /// Also without that, they are looked at this often: the kernel's word
    /// for the cable has not been seen to come on this player yet.
    every: Duration,
    looked: Instant,
    /// What the cable and the charging were then.
    state: String,
    /// How the last change was found, for the log.
    how: &'static str,
}

impl Supplies {
    fn new(folder: PathBuf, bell: Arc<AtomicBool>) -> Supplies {
        let mut supplies = Supplies {
            folder,
            said: String::new(),
            bell,
            every: Duration::from_secs(1),
            looked: Instant::now(),
            state: String::new(),
            how: "at the start",
        };
        supplies.state = supplies.look();
        supplies
    }

    /// Logs when the charging begins or ends, or the cable goes in or out.
    fn say(&mut self, percent: u8, cable: bool, status: &str) {
        let cable = if cable { "in" } else { "out" };
        let now = format!("cable {cable}, {status}");
        if now != self.said {
            println!("  battery {percent}%: {now} ({})", self.how);
            self.said = now;
        }
        self.how = "read in its turn";
    }

    /// Only what changes with the cable, to be compared with the last time.
    fn look(&self) -> String {
        let mut supplies: Vec<PathBuf> = std::fs::read_dir(&self.folder)
            .map(|all| all.flatten().map(|supply| supply.path()).collect())
            .unwrap_or_default();
        supplies.sort();
        let mut state = String::new();
        for file in supplies
            .iter()
            .flat_map(|supply| [supply.join("online"), supply.join("status")])
        {
            state += &std::fs::read_to_string(file).unwrap_or_default();
            state.push(';');
        }
        state
    }
}

/// The player's own, which say when they change.
#[cfg(target_os = "linux")]
fn supplies() -> Supplies {
    let bell = Arc::new(AtomicBool::new(false));
    if let Err(why) = crate::uevent::ring_for("power_supply", bell.clone()) {
        println!("  the kernel's messages cannot be heard: {why}");
    }
    Supplies::new("/sys/class/power_supply".into(), bell)
}

/// The battery's charge, and whether a cable feeds it.
///
/// A cable that is in is not enough: in the run without the stock player
/// (2026-12-20) it was in for 38 minutes, and the battery said
/// "Discharging" and went down. What is not being charged must still be
/// turned off before it is empty.
///
/// Other power supplies (mains, the USB port) have a `capacity` file too,
/// so only ones that call themselves a battery are read. The Variations V1
/// lists two: `battery`, the fuel gauge, and `axp_battery`, the power chip's
/// own, which always says 0. The highest reading is the real one.
impl Gauge for Supplies {
    fn changed(&mut self) -> bool {
        if self.bell.swap(false, Ordering::SeqCst) {
            self.how = "the kernel said so";
            return true;
        }
        if self.looked.elapsed() < self.every {
            return false;
        }
        self.looked = Instant::now();
        let state = self.look();
        if state == self.state {
            return false;
        }
        self.state = state;
        self.how = "seen by looking";
        true
    }

    fn read(&mut self) -> Option<Charge> {
        let mut percent = None;
        let mut plugged = false;
        let mut status = String::new();
        for supply in std::fs::read_dir(&self.folder).ok()?.flatten() {
            let says = |file: &str| std::fs::read_to_string(supply.path().join(file));
            let number = |file: &str| says(file).ok()?.trim().parse::<u8>().ok();
            match says("type").unwrap_or_default().trim() {
                "Battery" => {
                    let charge = number("capacity");
                    if charge > percent {
                        percent = charge;
                        status = says("status").unwrap_or_default().trim().to_string();
                    }
                }
                _ => plugged |= number("online") == Some(1),
            }
        }
        let percent = percent?.min(100);
        self.say(percent, plugged, &status);
        Some(Charge {
            percent,
            plugged: plugged && status != "Discharging",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_audio::{Output, Samples};
    use std::time::Duration;

    #[test]
    fn headphones_hear_playing_paused_or_nothing() {
        let mut state = PlayerState::default();
        assert_eq!(told_of(&state), Playing::Stopped);
        state.track = Some(7);
        assert_eq!(told_of(&state), Playing::Paused);
        state.playing = true;
        assert_eq!(told_of(&state), Playing::Playing);
    }

    /// Accepts sound at about the speed a card would, and makes none.
    struct Quiet;

    impl Output for Quiet {
        fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
            Ok(())
        }
        fn write(&mut self, _samples: Samples<'_>) -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(3));
            Ok(())
        }
        fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
            Ok(())
        }
        fn pause(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn resume(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn finish(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    fn wav(name: &str, seconds: u32) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dacos-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let (rate, frames) = (8_000u32, 8_000 * seconds);
        let mut file: Vec<u8> = Vec::new();
        file.extend(b"RIFF");
        file.extend((36 + frames * 2).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * 2).to_le_bytes());
        file.extend(2u16.to_le_bytes());
        file.extend(16u16.to_le_bytes());
        file.extend(b"data");
        file.extend((frames * 2).to_le_bytes());
        file.resize(file.len() + (frames * 2) as usize, 0);
        std::fs::write(&path, file).unwrap();
        path
    }

    fn until(
        player: &mut RealPlayer,
        what: &str,
        done: impl Fn(&PlayerState) -> bool,
    ) -> PlayerState {
        let start = Instant::now();
        loop {
            player.tick(16);
            let state = player.state();
            if done(&state) {
                return state;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "waited too long for {what}: {state:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_real_battery_is_read_and_the_cable_noticed() {
        let folder = folder("run-supplies");
        let supply = |name: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            for (file, says) in files {
                std::fs::write(folder.join(name).join(file), says).unwrap();
            }
        };
        // As the player lists them.
        supply("ac", &[("type", "Mains\n"), ("online", "0\n")]);
        supply("usb", &[("type", "USB\n"), ("online", "0\n")]);
        supply("axp_battery", &[("type", "Battery\n"), ("capacity", "0\n")]);
        let bell = Arc::new(AtomicBool::new(false));
        let mut supplies = Supplies::new(folder.clone(), bell.clone());
        supply("battery", &[("type", "Battery\n"), ("capacity", "92\n")]);
        let says = |percent, plugged| Some(Charge { percent, plugged });
        assert_eq!(supplies.read(), says(92, false));
        supply("usb", &[("online", "1\n")]);
        assert_eq!(supplies.read(), says(92, true));
        // In, and yet not charging. What the other "battery" says is nothing.
        supply("battery", &[("status", "Discharging\n")]);
        supply("axp_battery", &[("status", "Charging\n")]);
        assert_eq!(supplies.read(), says(92, false));
        for fed in ["Charging\n", "Full\n", "Not charging\n"] {
            supply("battery", &[("status", fed)]);
            assert_eq!(supplies.read(), says(92, true), "{fed}");
        }

        // Told of a change, it is to be read at once, and once.
        supplies.every = Duration::from_secs(3_600);
        assert!(!supplies.changed());
        bell.store(true, Ordering::SeqCst);
        assert!(supplies.changed());
        assert!(!supplies.changed());
        // Not told, it is seen at the next look.
        supplies.every = Duration::ZERO;
        supplies.changed();
        assert!(!supplies.changed(), "all as it was");
        supply("battery", &[("capacity", "91\n")]);
        assert!(!supplies.changed(), "the charge is no such change");
        supply("usb", &[("online", "0\n")]);
        assert!(supplies.changed());
        assert!(!supplies.changed());
        supply("battery", &[("status", "Discharging\n")]);
        assert!(supplies.changed());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(supplies.read(), None);
    }

    #[test]
    fn the_time_until_the_screen_goes_off_is_kept() {
        let name = format!("dacos-screen-off-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&file);
        assert_eq!(screen_off_after(&file), Some(30), "before any was chosen");
        for (after_s, _) in dacos_ui_model::SCREEN_OFF_AFTER {
            keep_screen_off_after(&file, after_s);
            assert_eq!(screen_off_after(&file), after_s);
        }
        for spoilt in ["", "0", "1", "-5", "soon"] {
            std::fs::write(&file, spoilt).unwrap();
            assert_eq!(screen_off_after(&file), Some(30), "{spoilt:?}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn that_the_song_stays_is_kept() {
        let name = format!("dacos-song-stays-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&file);
        for on in [true, false, true, false] {
            keep_song_staying(&file, on);
            assert_eq!(file.exists(), on);
        }
    }

    #[test]
    fn the_songs_light_is_kept_and_a_spoilt_one_is_the_least() {
        let name = format!("dacos-song-light-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&file);
        assert_eq!(song_light(&file), 0, "before any was chosen");
        for level in [100, 1, 42] {
            keep_song_light(&file, level);
            assert_eq!(song_light(&file), level);
        }
        for spoilt in ["", "101", "-3", "bright"] {
            std::fs::write(&file, spoilt).unwrap();
            assert_eq!(song_light(&file), 0, "{spoilt:?}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn the_interfaces_player_plays_real_files() {
        // Tracks 10 and 30 have files; 20 does not (a history-only track).
        let paths = HashMap::from([(10, wav("ten.wav", 20)), (30, wav("thirty.wav", 20))]);
        let service = Service::spawn(
            || Ok(Box::new(Quiet) as Box<dyn Output>),
            Volume::new(20, 40),
        );
        let mut player = RealPlayer::new(service, paths);
        assert_eq!(player.state().track, None);
        assert_eq!(player.state().volume, 20);

        // Asked to start at the one without a file: the next that has one plays.
        player.play_queue(
            vec![(10, 20_000), (20, 5_000), (30, 20_000)],
            1,
            PlayedFrom::Library,
        );
        // The interface sees the answer at once, before the audio thread has moved.
        let state = player.state();
        assert_eq!(
            (state.track, state.playing, state.queue_len),
            (Some(30), true, 2)
        );
        assert_eq!(state.queue_index, 1);

        // It does not change between ticks, and then it follows the audio.
        let frozen = player.state();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(player.state(), frozen);
        let moving = until(&mut player, "the position to move", |s| s.position_ms > 0);
        assert_eq!((moving.track, moving.duration_ms), (Some(30), 20_000));

        player.previous();
        until(&mut player, "the track before", |s| {
            s.track == Some(10) && s.playing
        });
        player.toggle();
        let paused = until(&mut player, "the pause", |s| !s.playing);
        assert_eq!(paused.track, Some(10));
        player.volume_by(2);
        until(&mut player, "the volume", |s| s.volume == 22);
        // A finger on the bar asks for a level, and many on the way there.
        for level in [40, 33, 25, 24] {
            player.set_volume(level);
        }
        until(&mut player, "the level", |s| s.volume == 24);
        player.toggle();
        player.next();
        until(&mut player, "the last track", |s| {
            s.track == Some(30) && s.playing
        });
    }

    #[test]
    fn a_song_of_the_queue_is_gone_to_and_shows_at_once() {
        use dacos_events::{Context, Kind};

        let data = folder("run-queue");
        let log_path = data.join("events.log");
        // Track 99 has no file: it is not in the queue.
        let tracks: Vec<_> = [0, 1, 99, 2, 3].iter().map(|&t| (t, 30_000)).collect();
        let paths = (0..4).map(|t| (t, wav(&format!("queue-{t}.wav"), 30)));
        let service = Service::spawn(
            || Ok(Box::new(Quiet) as Box<dyn Output>),
            Volume::new(20, 40),
        );
        let mut player = RealPlayer::new(service, paths.collect())
            .logging_to(PlayLog::open(&log_path).unwrap(), Arc::new(0.into()));
        player.play_at(0);
        assert_eq!(player.state().track, None, "there is no queue");
        player.play_queue(tracks, 0, PlayedFrom::Mix(1));
        until(&mut player, "the first song", |s| s.position_ms > 0);

        // Shown at once, and it never goes back to the one before.
        player.toggle();
        until(&mut player, "the pause", |s| !s.playing);
        player.play_at(3);
        for _ in 0..40 {
            let s = player.state();
            assert_eq!((s.track, s.queue_index, s.playing), (Some(3), 3, true));
            player.tick(5);
            std::thread::sleep(Duration::from_millis(1));
        }
        player.play_at(2);
        let s = until(&mut player, "the song before it", |s| s.position_ms > 0);
        assert_eq!((s.track, s.queue_index), (Some(2), 2));

        // Shuffled, it is a place in that order, which stays.
        let version = player.queue_version();
        player.set_mode(PlayMode::Shuffle);
        until(&mut player, "the order", |s| {
            s.queue_index == 0 && s.queue_len == 4
        });
        assert_ne!(player.queue_version(), version);
        let version = player.queue_version();
        let order: Vec<_> = (0..4).map(|at| player.queued(at)).collect();
        player.play_at(3);
        let s = until(&mut player, "the last of them", |s| s.position_ms > 0);
        assert_eq!((s.track, s.queue_index), (order[3], 3));
        let now: Vec<_> = (0..4).map(|at| player.queued(at)).collect();
        assert_eq!((now, player.queue_version()), (order.clone(), version));
        player.previous();
        until(&mut player, "the one before it", |s| {
            s.queue_index == 2 && s.position_ms > 0
        });
        drop(player);

        // Each that was tapped was chosen, and what it cut short was not
        // skipped: something else was chosen.
        let events = playlog::read(&log_path).unwrap();
        let seen: Vec<_> = events
            .iter()
            .map(|e| (Some(e.subject), e.kind, e.user_started))
            .collect();
        assert_eq!(
            seen,
            [
                (Some(0), Kind::Replaced, true),
                (Some(3), Kind::Replaced, true),
                (Some(2), Kind::Replaced, true),
                (order[3], Kind::Skipped, true),
                (order[2], Kind::Stopped, false),
            ]
        );
        assert!(events.iter().all(|e| e.context == Context::Mix));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_queue_is_changed_by_hand_and_shows_at_once() {
        use dacos_events::{Context, Kind};

        let data = folder("run-edit");
        let (file, log_path) = (data.join("last"), data.join("events.log"));
        // Track 99 has no file: it is not in the queue.
        let paths: HashMap<_, _> = (0..6)
            .map(|t| (t, wav(&format!("edit-{t}.wav"), 30)))
            .collect();
        let player = |last: Option<Last>| {
            let service = Service::spawn(
                || Ok(Box::new(Quiet) as Box<dyn Output>),
                Volume::new(20, 40),
            );
            RealPlayer::new(service, paths.clone())
                .logging_to(PlayLog::open(&log_path).unwrap(), Arc::new(0.into()))
                .remembering_place(file.clone(), last, |_| 30_000)
        };
        let queued = |p: &RealPlayer| (0..9).filter_map(|at| p.queued(at)).collect::<Vec<_>>();
        let add = |at, track| Edit::Add {
            at,
            tracks: vec![(track, 30_000)],
        };
        let mut first = player(None);
        first.edit_queue(add(0, 5));
        assert_eq!(first.state().track, None, "there is no queue");
        let tracks = [0, 99, 1, 2].iter().map(|&t| (t, 30_000)).collect();
        first.play_queue(tracks, 0, PlayedFrom::Mix(1));
        until(&mut first, "the first song", |s| s.position_ms > 0);
        assert_eq!(queued(&first), [0, 1, 2]);
        first.play_at(1);
        until(&mut first, "the second", |s| s.position_ms > 100);

        // Each is there at once, and what the audio thread then says is the
        // same: the page is not made afresh for it.
        let to = |from, to, up| Edit::Move { from, to, up };
        let steps = [
            (add(2, 5), vec![0, 1, 5, 2], 1),
            (Edit::Remove(0), vec![1, 5, 2], 1),
            (to(2, 1, true), vec![1, 2, 5], 2),
            (add(3, 4), vec![1, 2, 5, 4], 3),
            (to(1, 3, false), vec![1, 5, 4, 2], 2),
        ];
        for (edit, wanted, up) in steps {
            first.edit_queue(edit);
            let version = first.queue_version();
            assert_eq!(queued(&first), wanted);
            let on = wanted.iter().position(|&t| t == 1).unwrap();
            for _ in 0..20 {
                let s = first.state();
                assert_eq!((s.track, s.queue_index), (Some(1), on));
                assert_eq!((s.queue_len, s.playing), (wanted.len(), true));
                assert_eq!(s.up_next, up);
                assert!(s.position_ms > 0, "it does not begin again");
                first.tick(5);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!((queued(&first), first.queue_version()), (wanted, version));
        }
        first.next();
        until(&mut first, "the one put in", |s| {
            s.track == Some(5) && s.position_ms > 0
        });

        // Shuffled, too: Up Next stays as it is, and so does the list.
        first.set_mode(PlayMode::Shuffle);
        until(&mut first, "the order", |s| {
            s.queue_index == 0 && s.queue_len == 4
        });
        let mut order = queued(&first);
        assert_eq!(order[..2], [5, 4]);
        order.swap(2, 3);
        first.edit_queue(to(3, 2, false));
        assert_eq!(queued(&first), order);
        first.edit_queue(add(1, 3));
        order.insert(1, 3);
        assert_eq!(queued(&first), order);
        first.next();
        until(&mut first, "it", |s| {
            s.track == Some(3) && s.position_ms > 0
        });
        // The song of Up Next that was heard is gone.
        assert_eq!(queued(&first), order[1..]);
        first.set_mode(PlayMode::InOrder);
        let list = [3, 4, 1, 2];
        for _ in 0..1_000 {
            if queued(&first) == list {
                break;
            }
            first.tick(5);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(queued(&first), list);
        drop(first);

        // The queue is kept as it was made, and what was put in still is.
        let last = Last::read(&file).unwrap();
        assert_eq!((last.at, last.next, last.extra), (2, 1, true));
        assert_eq!(*last.tracks, [1, 5, 3, 4, 2]);
        assert_eq!(*last.order, [2, 3, 0, 4]);
        let mut second = player(Some(last));
        assert_eq!(queued(&second), list);
        assert_eq!(second.state().up_next, 1);
        second.next();
        until(&mut second, "the one after it", |s| {
            s.track == Some(4) && s.position_ms > 0
        });
        second.next();
        until(&mut second, "what was started", |s| {
            s.track == Some(1) && s.position_ms > 0
        });

        // Another album: Up Next comes after the song that was chosen.
        second.edit_queue(add(1, 5));
        assert_eq!(queued(&second), [1, 5, 2]);
        let album = [0, 3].map(|t| (t, 30_000)).to_vec();
        second.play_queue(album, 0, PlayedFrom::Album);
        assert_eq!(
            (queued(&second), second.state().up_next),
            (vec![0, 5, 3], 1)
        );
        until(&mut second, "the album", |s| {
            s.track == Some(0) && s.position_ms > 0
        });
        second.next();
        until(&mut second, "Up Next", |s| {
            s.track == Some(5) && s.position_ms > 0
        });
        assert_eq!(queued(&second), [0, 5, 3]);
        drop(second);

        let events = playlog::read(&log_path).unwrap();
        let seen: Vec<_> = events
            .iter()
            .filter(|e| e.kind != Kind::Stopped)
            .map(|e| (e.subject, e.kind, e.context, e.user_started))
            .collect();
        assert_eq!(
            seen[..3],
            [
                (0, Kind::Replaced, Context::Mix, true),
                (1, Kind::Skipped, Context::Mix, true),
                (5, Kind::Skipped, Context::Queue, false),
            ]
        );
        let context = |track| {
            let last = events.iter().rev().find(|e| e.subject == track);
            last.unwrap().context
        };
        assert_eq!(context(4), Context::Queue, "also after a restart");
        assert_eq!(context(5), Context::Queue, "and in the album");
        assert_eq!((context(1), context(0)), (Context::Mix, Context::Album));
        let _ = std::fs::remove_dir_all(&data);
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dacos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_place_that_was_asked_for_shows_at_once_and_never_goes_back() {
        let paths = HashMap::from([(10, wav("seek-1.wav", 60)), (11, wav("seek-2.wav", 60))]);
        let service = Service::spawn(
            || Ok(Box::new(Quiet) as Box<dyn Output>),
            Volume::new(20, 40),
        );
        let mut player = RealPlayer::new(service, paths);
        player.seek_to(5_000);
        assert_eq!(player.state().track, None, "with no song it is nothing");
        player.play_queue(vec![(10, 60_000), (11, 60_000)], 0, PlayedFrom::Library);
        // Before the audio thread has said a word about the queue.
        player.seek_to(20_000);
        assert_eq!(player.state().position_ms, 20_000);
        for to in [40_000, 10_000, 30_000] {
            let on = until(&mut player, "it to play", |s| s.playing);
            assert_eq!(on.track, Some(10));
            player.seek_to(to);
            let mut before = player.state().position_ms;
            assert_eq!(before, to);
            for _ in 0..40 {
                player.tick(5);
                let now = player.state().position_ms;
                // The place is a block's beginning, a little before it.
                assert!(now + 200 >= before && now < to + 20_000, "{before}, {now}");
                before = now;
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        // A song that is skipped to is not at the place of the one before.
        player.seek_to(50_000);
        player.next();
        let next = until(&mut player, "the next song", |s| s.track == Some(11));
        assert!(next.position_ms < 10_000, "{next:?}");
    }

    #[test]
    fn an_album_of_one_song_can_be_played_again() {
        let paths = HashMap::from([(10, wav("alone.wav", 2))]);
        let service = Service::spawn(
            || Ok(Box::new(Quiet) as Box<dyn Output>),
            Volume::new(20, 40),
        );
        let mut player = RealPlayer::new(service, paths);
        player.play_queue(vec![(10, 2_000)], 0, PlayedFrom::Album);
        for again in [RealPlayer::toggle, RealPlayer::previous] {
            let rests = until(&mut player, "the end", |s| !s.playing);
            assert_eq!((rests.track, rests.position_ms), (Some(10), 2_000));
            again(&mut player);
            let state = until(&mut player, "it to play again", |s| s.playing);
            assert_eq!(state.track, Some(10));
            assert!(state.position_ms < 2_000);
        }
    }

    #[test]
    fn the_mode_decides_what_comes_next_and_is_remembered() {
        let data = folder("run-mode");
        std::fs::create_dir_all(&data).unwrap();
        let file = data.join("play-mode");
        // Track 99 has no file: it is not in the queue.
        let tracks: Vec<_> = [0, 1, 99, 2, 3, 4].iter().map(|&t| (t, 30_000)).collect();
        let player = || {
            let paths = (0..5).map(|t| (t, wav(&format!("mode-{t}.wav"), 30)));
            let service = Service::spawn(
                || Ok(Box::new(Quiet) as Box<dyn Output>),
                Volume::new(20, 40),
            );
            RealPlayer::new(service, paths.collect()).remembering_mode(file.clone())
        };
        let mut first = player();
        assert_eq!(first.state().mode, PlayMode::InOrder);
        first.play_queue(tracks.clone(), 5, PlayedFrom::Library);
        until(&mut first, "the last song", |s| s.position_ms > 0);
        first.set_mode(PlayMode::Loop);
        first.next();
        until(&mut first, "the first song", |s| {
            s.track == Some(0) && s.queue_index == 0 && s.queue_len == 5
        });
        first.set_mode(PlayMode::Shuffle);
        drop(first);

        let mut second = player();
        assert_eq!(second.state().mode, PlayMode::Shuffle, "as it was left");
        second.play_queue(tracks, 3, PlayedFrom::Library);
        let mut heard = Vec::new();
        for at in 0..5 {
            let now = until(&mut second, "the next song", |s| {
                s.queue_index == at && s.position_ms > 0
            });
            assert_eq!(now.queue_len, 5);
            assert_eq!(now.track, second.queued(at));
            heard.push(now.track.unwrap());
            let next = second.queued(at + 1);
            second.next();
            if at < 4 {
                let now = until(&mut second, "it", |s| s.queue_index == at + 1);
                assert_eq!(now.track, next, "what it said would come");
            }
        }
        assert_eq!(heard[0], 2, "the one chosen first");
        heard.sort_unstable();
        assert_eq!(heard, [0, 1, 2, 3, 4]);
        second.set_mode(PlayMode::LoopOne);
        drop(second);
        assert_eq!(player().state().mode, PlayMode::InOrder);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn it_is_taken_up_where_it_was_paused_and_no_louder_than_is_safe() {
        use dacos_events::Kind;

        let data = folder("run-last");
        std::fs::create_dir_all(&data).unwrap();
        let (file, log_path) = (data.join("last"), data.join("events.log"));
        let tracks: Vec<_> = (0..4).map(|t| (t, 30_000)).collect();
        let songs: HashMap<_, _> = (0..4)
            .map(|t| (t, wav(&format!("last-{t}.wav"), 30)))
            .collect();
        let player = |paths: HashMap<TrackId, PathBuf>| {
            let last = Last::read(&file);
            let service = Service::spawn(
                || Ok(Box::new(Quiet) as Box<dyn Output>),
                Volume::new(first_volume(last.as_ref()), 100),
            );
            RealPlayer::new(service, paths)
                .logging_to(PlayLog::open(&log_path).unwrap(), Arc::default())
                .remembering_mode(data.join("play-mode"))
                .remembering_place(file.clone(), last, |_| 30_000)
        };

        // Shuffled, from a mix, some way into the second song.
        let mut first = player(songs.clone());
        assert_eq!(first.state().track, None, "nothing to take up");
        first.set_mode(PlayMode::Shuffle);
        first.play_queue(tracks, 1, PlayedFrom::Mix(2));
        until(&mut first, "the song", |s| s.position_ms > 0);
        first.next();
        until(&mut first, "the second", |s| {
            s.queue_index == 1 && s.position_ms > 1_000
        });
        first.set_volume(70);
        let was = until(&mut first, "the volume", |s| s.volume == 70);
        let order: Vec<_> = (0..4).map(|at| first.queued(at)).collect();
        // The battery runs out: nothing is ended, and what is on the card is
        // what there is.
        first.tick(KEEP_PLACE_MS);
        let waited = Instant::now();
        while Last::read(&file).is_none_or(|l| l.volume != 70) {
            assert!(waited.elapsed() < Duration::from_secs(5), "it is kept");
            std::thread::sleep(Duration::from_millis(5));
        }
        let cut = Last::read(&file).unwrap();
        assert!(cut.position_ms >= was.position_ms);
        assert_eq!(cut.tracks[cut.at], was.track.unwrap());

        // Turned off as it should be: exactly where it was.
        first.toggle();
        let was = until(&mut first, "the pause", |s| !s.playing);
        drop(first);

        let mut second = player(songs.clone());
        for _ in 0..20 {
            second.tick(16);
            std::thread::sleep(Duration::from_millis(1));
        }
        let now = second.state();
        assert_eq!(
            now,
            PlayerState {
                volume: 40,
                ..was.clone()
            }
        );
        assert_eq!(second.playing_from(), PlayedFrom::Mix(2));
        let again: Vec<_> = (0..4).map(|at| second.queued(at)).collect();
        assert_eq!(again, order, "the same songs to come");
        second.toggle();
        let now = until(&mut second, "it to go on", |s| {
            s.playing && s.position_ms > was.position_ms
        });
        assert_eq!(now.track, was.track);
        // Skipped at once: that is no judgement of a song half heard before.
        second.next();
        until(&mut second, "the next", |s| {
            s.position_ms > 0 && s.queue_index == 2
        });
        drop(second);
        let plays = playlog::read(&log_path).unwrap();
        let ends: Vec<_> = plays.iter().map(|p| p.kind).collect();
        assert_eq!(
            ends,
            [Kind::Skipped, Kind::Stopped, Kind::Stopped, Kind::Stopped]
        );
        assert!(!plays[2].user_started);
        assert_eq!(plays[2].subject, was.track.unwrap());

        // The song that was on has gone from the card, and then all have.
        let on = Last::read(&file).unwrap();
        let mut fewer = songs;
        fewer.remove(&on.tracks[on.at]);
        let third = player(fewer);
        assert_eq!(third.state().queue_len, 3);
        assert_eq!(third.state().position_ms, 0);
        drop(third);
        let none = player(HashMap::new());
        assert_eq!(none.state().track, None);
        drop(none);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn every_play_is_written_to_the_log() {
        use dacos_events::{Context, Kind};

        let data = folder("run-log");
        let log_path = data.join(".dacos").join("events.log");
        // Track 10 is short and plays through; 30 is long enough to be left.
        let paths = HashMap::from([(10, wav("log-ten.wav", 3)), (30, wav("log-thirty.wav", 90))]);
        let service = Service::spawn(
            || Ok(Box::new(Quiet) as Box<dyn Output>),
            Volume::new(20, 40),
        );
        let before = now_s();
        let mut player = RealPlayer::new(service, paths)
            .logging_to(PlayLog::open(&log_path).unwrap(), Arc::new(7_200.into()));

        // The third mix, from its first track. Track 20 has no file.
        player.play_queue(
            vec![(10, 3_000), (20, 5_000), (30, 90_000), (10, 3_000)],
            0,
            PlayedFrom::Mix(2),
        );
        // 10 plays to its end and 30 follows by itself.
        until(&mut player, "the second track", |s| {
            s.track == Some(30) && s.position_ms > 0
        });
        // Skipped: on to 10 again, which was the chosen track the first time.
        player.next();
        until(&mut player, "the last track", |s| {
            s.track == Some(10) && s.queue_index == 2 && s.position_ms > 0
        });
        // An album is chosen in its place...
        player.play_queue(vec![(30, 90_000)], 0, PlayedFrom::Album);
        until(&mut player, "the album", |s| {
            s.track == Some(30) && s.queue_len == 1 && s.position_ms > 0
        });
        // ...and DACOS is closed while it plays.
        drop(player);

        let events = playlog::read(&log_path).unwrap();
        let seen: Vec<_> = events
            .iter()
            .map(|e| (e.subject, e.kind, e.context, e.context_id, e.user_started))
            .collect();
        assert_eq!(
            seen,
            [
                (10, Kind::Finished, Context::Mix, 2, true),
                (30, Kind::Skipped, Context::Mix, 2, false),
                (10, Kind::Replaced, Context::Mix, 2, false),
                (30, Kind::Stopped, Context::Album, 0, true),
            ]
        );
        assert_eq!((events[0].listened_s, events[0].duration_s), (3, 3));
        assert_eq!(events[1].duration_s, 90);
        assert!(events[1].listened_s < 90);
        for e in &events {
            assert!(e.time >= before && e.time <= now_s(), "{e:?}");
            assert!(!e.clock_untrusted && !e.imported);
        }
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn what_was_played_shapes_the_next_mixes() {
        let index = dacos_daily::demo::library();
        let data = folder("run-mixes").join(".dacos");
        let now = 1_797_715_800; // 2026-12-19 21:30 UTC

        // Nothing heard yet: mixes from the library alone, kept for the day.
        let cold = start_from(index.clone(), true, &data, now, 0);
        assert_eq!(cold.heard, 0);
        assert!(cold.today.cold, "no listening to go on");
        assert!(!cold.today.mixes.is_empty());
        assert!(cold.log.is_some(), "plays will be logged");
        assert!(data.join("events.log").exists());
        assert!(data.join("today.tsv").exists());
        let again = start_from(index.clone(), true, &data, now + 60, 0);
        assert_eq!(again.today, cold.today, "the same mixes all day");
        drop((cold.log, again.log));

        // A stretch of listening, written the way the player writes it.
        let mut log = PlayLog::open(&data.join("events.log")).unwrap();
        let history = dacos_daily::demo::history(&index, now);
        assert!(history.len() > 50);
        for event in &history {
            log.write(event).unwrap();
        }
        log.sync().unwrap();
        drop(log);

        let warm = start_from(index.clone(), true, &data, now + 120, 0);
        assert_eq!(warm.heard, history.len());
        assert!(!warm.today.cold, "built from what was played");
        assert_ne!(warm.today.mixes, again.today.mixes);

        // With an index that is not kept anywhere, nothing is logged: the
        // ids would not mean the same tracks next time. The log is still read.
        let loose = start_from(index, false, &data, now + 180, 0);
        assert!(loose.log.is_none());
        assert_eq!(loose.heard, history.len());
        let _ = std::fs::remove_dir_all(data.parent().unwrap());
    }

    #[test]
    fn a_player_that_was_off_at_four_has_new_mixes_when_it_starts() {
        let index = dacos_daily::demo::library();
        let data = folder("run-was-off").join(".dacos");
        let evening = 1_797_976_800; // 2026-12-22 22:00 UTC
        let start = |now| {
            let mut start = start_from(index.clone(), true, &data, now, 0);
            start.log = None;
            start.today
        };
        std::fs::create_dir_all(&data).unwrap();
        let mut log = PlayLog::open(&data.join("events.log")).unwrap();
        for event in &dacos_daily::demo::history(&index, evening) {
            log.write(event).unwrap();
        }
        drop(log);
        let first = start(evening);
        assert_eq!(start(evening + 5 * 3600), first, "03:00: still the same");

        // Off from the evening until nine.
        let next = start(evening + 11 * 3600);
        assert_eq!(next.day, first.day + 1);
        assert_ne!(next.mixes, first.mixes);
        assert_eq!(start(evening + 12 * 3600), next, "once a day");

        // Off for a week: today's, and not those of the days between.
        let later = start(evening + 7 * 86_400);
        assert_eq!(later.day, first.day + 7);
        assert_ne!(later.mixes, next.mixes);
        assert_eq!(Today::read(&data.join("today.tsv")).unwrap(), later);
        let _ = std::fs::remove_dir_all(data.parent().unwrap());
    }

    #[test]
    fn a_clock_that_lost_the_time_keeps_the_last_mixes_until_it_is_right() {
        let index = dacos_daily::demo::library();
        let data = folder("run-lost-time").join(".dacos");
        let lost = 1_583_178_083; // 2020-03-02
        let evening = 1_797_976_800;

        // One that was never right has mixes all the same.
        let start = |now| start_from(index.clone(), true, &data, now, 0);
        assert!(!start(lost).today.mixes.is_empty());

        let mut log = PlayLog::open(&data.join("events.log")).unwrap();
        for event in &dacos_daily::demo::history(&index, evening) {
            log.write(event).unwrap();
        }
        // Not for this mix: one said the day before, and one said today.
        for (track, time) in [(1, evening - 86_400), (2, evening - 60)] {
            log.write(&playlog::feedback_for(track, Said::NotForMix(0), time, 0))
                .unwrap();
        }
        drop(log);
        let last = start(evening).today;
        let kept = std::fs::read(data.join("today.tsv")).unwrap();

        let without = start(lost);
        assert_eq!(without.today, last);
        assert_eq!(without.said, [(2, Said::NotForMix(0))]);
        assert_eq!(std::fs::read(data.join("today.tsv")).unwrap(), kept);

        // The network has set the clock while DACOS runs.
        let file = data.join("library.tsv");
        index.write(&file).unwrap();
        let mut library = Library {
            music: data.clone(),
            file,
            data: data.clone(),
            today: without.today,
            ids: Ids::default(),
            ahead: Arc::default(),
        };
        assert!(!library.is_new_day(lost));
        assert!(!library.is_new_day(evening + 60), "it was not off for long");
        assert!(library.is_new_day(evening + 11 * 3600));
        library.new_day(evening + 11 * 3600).unwrap();
        assert_eq!(library.today.day, last.day + 1);
        assert_ne!(library.today.mixes, last.mixes);
        let _ = std::fs::remove_dir_all(data.parent().unwrap());
    }

    #[test]
    fn the_index_is_kept_and_tracks_keep_their_ids() {
        let music = folder("run-index");
        let library = music.join(".dacos").join("library.tsv");
        for name in ["a.wav", "b.wav"] {
            std::fs::copy(wav("index-src.wav", 2), music.join(name)).unwrap();
        }
        let (first, kept) = index_for(&music, Some(&library)).unwrap();
        assert!(kept && library.exists());
        assert_eq!(first.tracks.len(), 2);
        let written = std::fs::metadata(&library).unwrap().modified().unwrap();

        // Nothing changed: the same index, and the file is not written again.
        let (second, kept) = index_for(&music, Some(&library)).unwrap();
        assert!(kept);
        assert_eq!(second, first);
        assert_eq!(
            std::fs::metadata(&library).unwrap().modified().unwrap(),
            written
        );

        // New music appears without disturbing the ids of the old.
        std::fs::copy(wav("index-src.wav", 2), music.join("c.wav")).unwrap();
        let (third, _) = index_for(&music, Some(&library)).unwrap();
        assert_eq!(third.tracks.len(), 3);
        for old in &first.tracks {
            let now = third.tracks.iter().find(|t| t.path == old.path).unwrap();
            assert_eq!(now.id, old.id, "{}", old.path);
        }
        assert_eq!(LibIndex::read(&library).unwrap(), third);

        // No place to keep it: it is still made, and said not to be kept.
        let (loose, kept) = index_for(&music, None).unwrap();
        assert!(!kept);
        assert_eq!(loose.tracks.len(), 3);
        let _ = std::fs::remove_dir_all(&music);
    }

    #[test]
    fn a_folder_that_cannot_be_written_does_not_stop_the_music() {
        let music = folder("run-readonly");
        std::fs::copy(wav("readonly-src.wav", 2), music.join("a.wav")).unwrap();
        // The data folder is a file: nothing can be made in it.
        let blocked = music.join("not-a-folder");
        std::fs::write(&blocked, b"x").unwrap();
        let options = Options {
            music: music.clone(),
            data: Some(blocked.clone()),
            library: None,
            volume: Some(20),
            ceiling: 100,
            seconds: Some(1),
            alone: false,
            device: "/dev/null".into(),
        };
        let got = start(&options, 1_797_715_800, 0).unwrap();
        assert_eq!(got.index.tracks.len(), 1, "the music is still found");
        assert!(got.log.is_none(), "no kept index, so no log");
        assert_eq!(std::fs::read(&blocked).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&music);
    }

    #[test]
    fn tracks_find_their_files_under_the_music_folder() {
        let index = LibIndex::new(vec![
            dacos_library::LibTrack {
                id: 4,
                path: "Artists/A/One.flac".into(),
                ..Default::default()
            },
            dacos_library::LibTrack {
                id: 5,
                path: "Artists/A/Gone.flac".into(),
                missing: true,
                ..Default::default()
            },
            dacos_library::LibTrack {
                id: 6,
                ..Default::default()
            },
        ]);
        let paths = paths_of(&index, Path::new("/card"));
        assert_eq!(
            paths.len(),
            1,
            "a missing file and a track with no file are left out"
        );
        assert_eq!(paths[&4], Path::new("/card/Artists/A/One.flac"));
    }
}
