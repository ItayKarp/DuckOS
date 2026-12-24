//! Playback state as the interface sees it.

use crate::balance::Balance;
use crate::catalog::TrackId;
use crate::equalizer::Curve;
use crate::order::{Edit, GoesOn, Order, PlayMode};
use crate::taste::Said;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerState {
    pub track: Option<TrackId>,
    pub position_ms: u32,
    pub duration_ms: u32,
    pub playing: bool,
    /// 0..=100.
    pub volume: u8,
    /// How far down the order of playing it is, and how long that is.
    pub queue_index: usize,
    pub queue_len: usize,
    /// How many after it were put in by hand, and are played before the
    /// rest of what was started (Up Next).
    pub up_next: usize,
    /// The one that is on was put in by hand.
    pub from_up_next: bool,
    pub mode: PlayMode,
    /// The DAC receives exactly the samples that are stored in the file.
    pub bit_perfect: bool,
    /// Asked to stop at the end of the song that is on, and has not yet.
    pub stops_after_song: bool,
}

/// What the interface needs from the audio engine. On the device this talks
/// to `dacos audiod` over IPC; in the simulator it is a [`FakePlayer`].
/// Where a queue was started from. The interface does nothing with it; the
/// real player writes it into the listening log, where the recommender
/// reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayedFrom {
    /// A list of the whole library (Songs).
    #[default]
    Library,
    Album,
    /// A Daily Mix, by its slot.
    Mix(u8),
}

pub trait Player {
    fn state(&self) -> PlayerState;
    /// The track at `index` in the order of playing, if there is one and
    /// the player knows.
    fn queued(&self, _index: usize) -> Option<TrackId> {
        None
    }
    /// Another number whenever [`queued`](Player::queued) may answer
    /// otherwise than before: another queue, or another order of it.
    fn queue_version(&self) -> u64 {
        0
    }
    /// Where the queue was started from.
    fn playing_from(&self) -> PlayedFrom {
        PlayedFrom::default()
    }
    /// Replaces the queue and starts playing at `start`, which is the track
    /// the listener chose. Up Next is kept, and played after it.
    fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom);
    /// Plays the track at `index` in the order of playing, from its start.
    /// The queue and its order stay as they are.
    fn play_at(&mut self, index: usize);
    /// Adds tracks to Up Next, takes one out or moves one, while the one
    /// that is on plays on. [`queued`](Player::queued) answers for the new
    /// queue at once. At rest after the end of the queue, it goes on to what
    /// is after its last track now, and waits there.
    fn edit_queue(&mut self, edit: Edit);
    /// Pauses or carries on. At rest after the end of the queue, plays the
    /// last track again.
    fn toggle(&mut self);
    fn next(&mut self);
    /// Back to the start of the track, or to the one before. At rest after
    /// the end of the queue, plays the last track again.
    fn previous(&mut self);
    /// On to the track after this one, or back to the one before it, however
    /// far in this one is. Where there is none, what plays goes on.
    fn step(&mut self, next: bool);
    /// Goes to a place in the track that is on. It plays on from there, or
    /// stays paused there. At rest after the end of the queue, the last
    /// track waits there. [`state`](Player::state) gives that place at once.
    fn seek_to(&mut self, position_ms: u32);
    /// While `on`, the track that is on is not left at its end: a place in
    /// it is being chosen.
    fn stay(&mut self, _on: bool) {}
    fn volume_by(&mut self, steps: i8);
    /// Sets it to a level, 0..=100: a finger on a volume bar.
    fn set_volume(&mut self, level: u8);
    /// No louder than this from now on, whoever asks, and at once if it is
    /// louder. It never makes it louder.
    fn limit_volume(&mut self, most: u8);
    /// How loud the left and the right side are to each other, from now on.
    fn set_balance(&mut self, balance: Balance);
    /// Plays the two sides together in both ears, or each in its own.
    fn set_mono(&mut self, on: bool);
    /// For how many seconds a song that ends and the next one are heard
    /// together; 0 for not at all.
    fn set_crossfade(&mut self, seconds: u8);
    /// Gets quieter for so many milliseconds and then pauses; nothing takes
    /// that back. Paused before, that is over.
    fn fade_out(&mut self, _ms: Option<u32>) {}
    /// Stops once at the end of a song, with the next one waiting.
    fn stop_after_song(&mut self, _on: bool) {}
    /// Raises and lowers parts of the sound from now on, or leaves it alone.
    fn set_equalizer(&mut self, curve: Option<Curve>);
    /// Changes what comes after the track that is on, which plays on. It
    /// holds for the queues after this one too.
    fn set_mode(&mut self, _mode: PlayMode) {}
    /// Keeps what the listener said about a song, for tomorrow's mixes: the
    /// real player writes it to the listening log beside the plays.
    fn tell(&mut self, _track: TrackId, _said: Said) {}
    /// Lets time pass. The real player ignores this; the fake one advances.
    fn tick(&mut self, elapsed_ms: u32);
}

/// A player that makes no sound: it advances a position counter and moves to
/// the next track at the end, which is all the interface can observe.
#[derive(Debug, Clone)]
pub struct FakePlayer {
    /// (track, duration in ms)
    queue: Vec<(TrackId, u32)>,
    order: Order,
    from: PlayedFrom,
    /// Counts the queues and the orders of them.
    version: u64,
    position_ms: u32,
    playing: bool,
    staying: bool,
    volume: u8,
    most: u8,
    bit_perfect: bool,
    stops: bool,
    /// Until it has faded out.
    fades_ms: Option<u32>,
}

impl Default for FakePlayer {
    fn default() -> Self {
        FakePlayer {
            queue: Vec::new(),
            order: Order::new(1),
            from: PlayedFrom::default(),
            version: 0,
            position_ms: 0,
            playing: false,
            staying: false,
            volume: 40,
            most: 100,
            bit_perfect: false,
            stops: false,
            fades_ms: None,
        }
    }
}

impl FakePlayer {
    pub fn new() -> FakePlayer {
        FakePlayer::default()
    }

    /// One whose songs all reach the DAC as they are.
    pub fn bit_perfect() -> FakePlayer {
        FakePlayer {
            bit_perfect: true,
            ..FakePlayer::default()
        }
    }
}

/// Pressing "previous" this far into a track restarts it instead of going back.
const RESTART_AFTER_MS: u32 = 3_000;
const VOLUME_STEP: i16 = 1;

impl FakePlayer {
    /// At rest after the end of the queue.
    fn ended(&self) -> bool {
        let last = self.queue.get(self.order.index());
        !self.playing
            && !self.order.places().is_empty()
            && last.is_some_and(|&(_, length)| self.position_ms >= length)
    }

    fn play_again(&mut self) {
        self.position_ms = 0;
        self.playing = true;
    }

    /// Does something to the order, and notes whether it is another one.
    fn reorder<T>(&mut self, change: impl FnOnce(&mut Order) -> T) -> T {
        let before = self.order.places().clone();
        let done = change(&mut self.order);
        if !std::sync::Arc::ptr_eq(&before, self.order.places()) {
            self.version += 1;
        }
        done
    }
}

impl Player for FakePlayer {
    fn state(&self) -> PlayerState {
        let current = self.queue.get(self.order.index());
        PlayerState {
            track: current.map(|&(id, _)| id),
            position_ms: self.position_ms,
            duration_ms: current.map_or(0, |&(_, d)| d),
            playing: self.playing,
            volume: self.volume,
            queue_index: self.order.at(),
            queue_len: self.order.places().len(),
            up_next: self.order.up_next(),
            from_up_next: self.order.from_up_next(),
            mode: self.order.mode(),
            bit_perfect: self.bit_perfect && current.is_some(),
            stops_after_song: self.stops,
        }
    }

    fn queued(&self, index: usize) -> Option<TrackId> {
        let &place = self.order.places().get(index)?;
        self.queue.get(place).map(|&(track, _)| track)
    }

    fn queue_version(&self) -> u64 {
        self.version
    }

    fn playing_from(&self) -> PlayedFrom {
        self.from
    }

    fn play_at(&mut self, index: usize) {
        let place = self.order.places().get(index).copied();
        if place.is_some_and(|place| self.reorder(|order| order.go_to(place))) {
            self.play_again();
        }
    }

    fn edit_queue(&mut self, edit: Edit) {
        let Some(new) = self.order.edited(self.queue.len(), &edit) else {
            return;
        };
        let rests = self.ended() && !self.order.has_next();
        self.queue = new.queue(&self.queue, &edit);
        let on = self.reorder(|order| order.rearrange(&new));
        if !matches!(on, Some(GoesOn::Same(_))) {
            self.position_ms = 0;
            self.playing &= matches!(on, Some(GoesOn::Next(_)));
        } else if rests && self.order.has_next() {
            self.order.skip();
            self.position_ms = 0;
        }
    }

    fn play_queue(&mut self, mut tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom) {
        self.from = from;
        let (at, up) = (self.order.at(), self.order.up_next());
        let places = self.order.places().clone();
        let kept = places.get(at + 1..=at + up).unwrap_or_default();
        tracks.extend(kept.iter().filter_map(|&place| self.queue.get(place)));
        self.reorder(|order| order.begin(tracks.len(), start, kept.len()));
        self.queue = tracks;
        self.position_ms = 0;
        self.playing = !self.queue.is_empty();
    }

    fn toggle(&mut self) {
        if self.ended() {
            self.play_again();
        } else if !self.queue.is_empty() {
            self.playing = !self.playing;
            self.fades_ms = None;
        }
    }

    fn next(&mut self) {
        if self.reorder(Order::skip) {
            self.position_ms = 0;
        } else {
            // End of the queue: stop on the last track.
            self.playing = false;
            self.stops = false;
            self.position_ms = self.queue.get(self.order.index()).map_or(0, |&(_, d)| d);
        }
    }

    fn previous(&mut self) {
        if self.ended() {
            self.play_again();
        } else {
            if self.position_ms <= RESTART_AFTER_MS {
                self.reorder(Order::back);
            }
            self.position_ms = 0;
        }
    }

    fn step(&mut self, next: bool) {
        let ended = self.ended();
        if self.reorder(if next { Order::skip } else { Order::back }) {
            self.position_ms = 0;
            self.playing |= ended;
        }
    }

    fn seek_to(&mut self, position_ms: u32) {
        let duration = self.queue.get(self.order.index()).map_or(0, |&(_, d)| d);
        self.position_ms = position_ms.min(duration);
    }

    fn stay(&mut self, on: bool) {
        self.staying = on;
    }

    fn volume_by(&mut self, steps: i8) {
        let v = i16::from(self.volume) + i16::from(steps) * VOLUME_STEP;
        self.volume = v.clamp(0, i16::from(self.most)) as u8;
    }

    fn set_volume(&mut self, level: u8) {
        self.volume = level.min(self.most);
    }

    fn limit_volume(&mut self, most: u8) {
        self.most = most.min(100);
        self.volume = self.volume.min(self.most);
    }

    fn set_balance(&mut self, _balance: Balance) {}

    fn set_mono(&mut self, _on: bool) {}

    fn set_crossfade(&mut self, _seconds: u8) {}

    fn set_equalizer(&mut self, _curve: Option<Curve>) {}

    fn fade_out(&mut self, ms: Option<u32>) {
        self.fades_ms = ms.filter(|_| self.playing);
    }

    fn stop_after_song(&mut self, on: bool) {
        self.stops = on;
    }

    fn set_mode(&mut self, mode: PlayMode) {
        self.reorder(|order| order.set_mode(mode));
    }

    fn tick(&mut self, elapsed_ms: u32) {
        if !self.playing {
            return;
        }
        let mut left = elapsed_ms;
        while left > 0 && self.playing {
            let duration = self.queue[self.order.index()].1;
            let remaining = duration.saturating_sub(self.position_ms);
            if left < remaining {
                self.position_ms += left;
                left = 0;
            } else if self.staying {
                self.position_ms = duration;
                left = 0;
            } else {
                left -= remaining;
                if self.order.mode() == PlayMode::LoopOne && duration > 0 {
                    self.position_ms = 0;
                } else {
                    self.next();
                }
                if std::mem::take(&mut self.stops) {
                    self.playing = false;
                }
            }
        }
        if let Some(ms) = &mut self.fades_ms {
            *ms = ms.saturating_sub(elapsed_ms);
            if *ms == 0 {
                self.fades_ms = None;
                self.playing = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> FakePlayer {
        let mut p = FakePlayer::new();
        p.play_queue(
            vec![(1, 10_000), (2, 20_000), (3, 5_000)],
            0,
            PlayedFrom::Library,
        );
        p
    }

    #[test]
    fn time_advances_and_rolls_into_the_next_track() {
        let mut p = player();
        p.tick(4_000);
        assert_eq!(p.state().position_ms, 4_000);
        p.tick(7_000);
        let s = p.state();
        assert_eq!((s.track, s.position_ms, s.queue_index), (Some(2), 1_000, 1));
    }

    #[test]
    fn the_queue_stops_at_its_end() {
        let mut p = player();
        p.tick(60_000);
        let s = p.state();
        assert!(!s.playing);
        assert_eq!((s.track, s.position_ms), (Some(3), 5_000));
        p.tick(1_000);
        assert_eq!(p.state().position_ms, 5_000);
    }

    #[test]
    fn the_last_track_can_be_played_again() {
        for again in [FakePlayer::toggle, FakePlayer::previous] {
            let mut p = player();
            p.tick(60_000);
            again(&mut p);
            let s = p.state();
            assert!(s.playing);
            assert_eq!((s.track, s.position_ms), (Some(3), 0));
            p.tick(1_000);
            assert_eq!(p.state().position_ms, 1_000);
        }
    }

    #[test]
    fn what_comes_next_follows_the_mode() {
        let mut p = player();
        p.set_mode(PlayMode::Loop);
        p.tick(36_000);
        let s = p.state();
        assert_eq!((s.track, s.position_ms), (Some(1), 1_000), "round again");

        p.set_mode(PlayMode::LoopOne);
        p.tick(25_000);
        let s = p.state();
        assert_eq!((s.track, s.position_ms), (Some(1), 6_000));
        p.next();
        assert_eq!(p.state().track, Some(2));

        // Shuffle keeps the track that is on, and what `queued` says is next
        // is what comes next.
        p.set_mode(PlayMode::Shuffle);
        let s = p.state();
        assert_eq!((s.track, s.queue_index, s.queue_len), (Some(2), 0, 3));
        let next = p.queued(1);
        p.next();
        assert_eq!(p.state().track, next);
        assert_ne!(next, Some(2));
    }

    #[test]
    fn a_track_of_the_queue_is_played_where_it_stands_in_the_order() {
        let mut p = player();
        p.toggle();
        p.play_at(2);
        let s = p.state();
        assert_eq!((s.track, s.queue_index, s.playing), (Some(3), 2, true));
        p.play_at(9);
        assert_eq!(p.state().track, Some(3), "there is no such place");

        // Shuffled, the order stays; only a new one is another version.
        let before = p.queue_version();
        p.set_mode(PlayMode::Shuffle);
        assert_ne!(p.queue_version(), before);
        let version = p.queue_version();
        let order: Vec<_> = (0..3).map(|at| p.queued(at)).collect();
        p.play_at(2);
        assert_eq!(p.state().track, order[2]);
        assert_eq!((0..3).map(|at| p.queued(at)).collect::<Vec<_>>(), order);
        assert_eq!(p.queue_version(), version);
        p.next();
        assert_ne!(p.queue_version(), version, "mixed afresh");
    }

    #[test]
    fn the_queue_changes_under_the_track_that_is_on() {
        let mut p = player();
        p.next();
        p.tick(4_000);
        let queued = |p: &FakePlayer| (0..9).filter_map(|at| p.queued(at)).collect::<Vec<_>>();
        let tracks = vec![(9, 9_000)];
        p.edit_queue(Edit::Add { at: 2, tracks });
        assert_eq!(queued(&p), [1, 2, 9, 3]);
        p.edit_queue(Edit::Move {
            from: 0,
            to: 3,
            up: false,
        });
        assert_eq!(queued(&p), [2, 9, 3, 1]);
        p.edit_queue(Edit::Remove(2));
        assert_eq!(queued(&p), [2, 9, 1]);
        let s = p.state();
        assert_eq!((s.track, s.position_ms), (Some(2), 4_000), "it plays on");
        assert_eq!(
            (s.queue_index, s.queue_len, s.up_next, s.playing),
            (0, 3, 1, true)
        );
        p.next();
        assert_eq!(p.state().duration_ms, 9_000);

        // At rest at its end, it goes on to what is added there, and waits.
        // The song of Up Next that was heard is no longer in the queue.
        p.tick(60_000);
        assert_eq!(queued(&p), [2, 1]);
        let s = p.state();
        assert!(!s.playing);
        let tracks = vec![(4, 4_000)];
        p.edit_queue(Edit::Add {
            at: s.queue_index + 1,
            tracks,
        });
        let s = p.state();
        assert_eq!((s.track, s.position_ms, s.playing), (Some(4), 0, false));

        // The track that is on is not taken out.
        p.play_at(1);
        p.edit_queue(Edit::Remove(1));
        let s = p.state();
        assert_eq!((s.track, s.playing), (Some(1), true));
        assert_eq!(queued(&p), [2, 1]);
    }

    #[test]
    fn up_next_is_played_first_and_kept_for_the_next_queue() {
        let mut p = player();
        let add = |at| Edit::Add {
            at,
            tracks: vec![(8, 8_000), (9, 9_000)],
        };
        p.edit_queue(add(1));
        p.edit_queue(Edit::Add {
            at: 3,
            tracks: vec![(7, 7_000)],
        });
        let queued = |p: &FakePlayer| (0..9).filter_map(|at| p.queued(at)).collect::<Vec<_>>();
        assert_eq!(queued(&p), [1, 8, 9, 7, 2, 3]);
        assert_eq!(p.state().up_next, 3);
        p.next();
        let s = p.state();
        assert_eq!((s.track, s.up_next), (Some(8), 2));
        // Another album: what is left of Up Next comes after the song chosen.
        p.play_queue(vec![(5, 5_000), (6, 6_000)], 1, PlayedFrom::Album);
        assert_eq!(queued(&p), [5, 6, 9, 7]);
        let s = p.state();
        assert_eq!((s.track, s.queue_index, s.up_next), (Some(6), 1, 2));
        p.edit_queue(Edit::Clear);
        assert_eq!(queued(&p), [5, 6]);
    }

    #[test]
    fn paused_time_does_not_advance() {
        let mut p = player();
        p.toggle();
        p.tick(5_000);
        assert_eq!(p.state().position_ms, 0);
        p.toggle();
        p.tick(1_000);
        assert_eq!(p.state().position_ms, 1_000);
    }

    #[test]
    fn previous_restarts_then_goes_back() {
        let mut p = player();
        p.next();
        p.tick(5_000);
        p.previous();
        assert_eq!((p.state().track, p.state().position_ms), (Some(2), 0));
        p.previous();
        assert_eq!(p.state().track, Some(1));
        p.previous();
        assert_eq!(
            p.state().track,
            Some(1),
            "already at the start of the queue"
        );
    }

    #[test]
    fn a_step_is_always_to_a_neighbour_or_nothing() {
        let mut p = player();
        p.tick(1_000);
        p.step(false);
        let first = p.state();
        assert_eq!((first.track, first.position_ms), (Some(1), 1_000));
        p.step(true);
        p.tick(5_000);
        p.step(false);
        assert_eq!((p.state().track, p.state().position_ms), (Some(1), 0));
        while p.state().queue_index + 1 < p.state().queue_len {
            p.step(true);
        }
        p.tick(1_000);
        let last = p.state();
        p.step(true);
        assert_eq!(p.state(), last, "it plays on");
        // At rest after its end too.
        p.next();
        assert!(!p.state().playing);
        p.step(false);
        let before = p.state();
        assert_eq!(before.queue_index + 1, last.queue_index);
        assert!(before.playing && before.position_ms == 0);
    }

    #[test]
    fn seeking_and_volume_are_clamped() {
        let mut p = player();
        p.seek_to(4_000);
        assert_eq!(p.state().position_ms, 4_000);
        p.seek_to(60_000);
        assert_eq!(p.state().position_ms, 10_000);
        for _ in 0..100 {
            p.volume_by(1);
        }
        assert_eq!(p.state().volume, 100);
        for _ in 0..100 {
            p.volume_by(-1);
        }
        assert_eq!(p.state().volume, 0);
    }

    #[test]
    fn an_empty_player_is_inert() {
        let mut p = FakePlayer::new();
        p.toggle();
        p.next();
        p.tick(1_000);
        assert_eq!(p.state().track, None);
        assert!(!p.state().playing);
    }
}
