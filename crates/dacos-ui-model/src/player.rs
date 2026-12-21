//! Playback state as the interface sees it.

use crate::catalog::TrackId;
use crate::order::{Order, PlayMode};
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
    pub mode: PlayMode,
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
    /// Where the queue was started from.
    fn playing_from(&self) -> PlayedFrom {
        PlayedFrom::default()
    }
    /// Replaces the queue and starts playing at `start`, which is the track
    /// the listener chose.
    fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom);
    /// Pauses or carries on. At rest after the end of the queue, plays the
    /// last track again.
    fn toggle(&mut self);
    fn next(&mut self);
    /// Back to the start of the track, or to the one before. At rest after
    /// the end of the queue, plays the last track again.
    fn previous(&mut self);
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
    position_ms: u32,
    playing: bool,
    staying: bool,
    volume: u8,
}

impl Default for FakePlayer {
    fn default() -> Self {
        FakePlayer {
            queue: Vec::new(),
            order: Order::new(1),
            position_ms: 0,
            playing: false,
            staying: false,
            volume: 40,
        }
    }
}

impl FakePlayer {
    pub fn new() -> FakePlayer {
        FakePlayer::default()
    }
}

/// Pressing "previous" this far into a track restarts it instead of going back.
const RESTART_AFTER_MS: u32 = 3_000;
const VOLUME_STEP: i16 = 1;

impl FakePlayer {
    /// At rest after the end of the queue.
    fn ended(&self) -> bool {
        let last = self.queue.get(self.order.index());
        !self.playing && last.is_some_and(|&(_, length)| self.position_ms >= length)
    }

    fn play_again(&mut self) {
        self.position_ms = 0;
        self.playing = true;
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
            queue_len: self.queue.len(),
            mode: self.order.mode(),
        }
    }

    fn queued(&self, index: usize) -> Option<TrackId> {
        let &place = self.order.places().get(index)?;
        self.queue.get(place).map(|&(track, _)| track)
    }

    fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, _from: PlayedFrom) {
        self.order.begin(tracks.len(), start);
        self.queue = tracks;
        self.position_ms = 0;
        self.playing = !self.queue.is_empty();
    }

    fn toggle(&mut self) {
        if self.ended() {
            self.play_again();
        } else if !self.queue.is_empty() {
            self.playing = !self.playing;
        }
    }

    fn next(&mut self) {
        if self.order.skip() {
            self.position_ms = 0;
        } else {
            // End of the queue: stop on the last track.
            self.playing = false;
            self.position_ms = self.queue.last().map_or(0, |&(_, d)| d);
        }
    }

    fn previous(&mut self) {
        if self.ended() {
            self.play_again();
        } else {
            if self.position_ms <= RESTART_AFTER_MS {
                self.order.back();
            }
            self.position_ms = 0;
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
        self.volume = v.clamp(0, 100) as u8;
    }

    fn set_volume(&mut self, level: u8) {
        self.volume = level.min(100);
    }

    fn set_mode(&mut self, mode: PlayMode) {
        self.order.set_mode(mode);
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
