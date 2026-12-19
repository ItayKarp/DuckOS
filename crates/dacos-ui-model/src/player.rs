//! Playback state as the interface sees it.

use crate::catalog::TrackId;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerState {
    pub track: Option<TrackId>,
    pub position_ms: u32,
    pub duration_ms: u32,
    pub playing: bool,
    /// 0..=100.
    pub volume: u8,
    /// Position in the queue, and its length.
    pub queue_index: usize,
    pub queue_len: usize,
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
    /// The track at `index` in the queue, if there is one and the player
    /// knows.
    fn queued(&self, _index: usize) -> Option<TrackId> {
        None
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
    fn seek_by(&mut self, seconds: i32);
    fn volume_by(&mut self, steps: i8);
    /// Lets time pass. The real player ignores this; the fake one advances.
    fn tick(&mut self, elapsed_ms: u32);
}

/// A player that makes no sound: it advances a position counter and moves to
/// the next track at the end, which is all the interface can observe.
#[derive(Debug, Clone)]
pub struct FakePlayer {
    /// (track, duration in ms)
    queue: Vec<(TrackId, u32)>,
    index: usize,
    position_ms: u32,
    playing: bool,
    volume: u8,
}

impl Default for FakePlayer {
    fn default() -> Self {
        FakePlayer {
            queue: Vec::new(),
            index: 0,
            position_ms: 0,
            playing: false,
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
        let last = self.queue.get(self.index);
        !self.playing && last.is_some_and(|&(_, length)| self.position_ms >= length)
    }

    fn play_again(&mut self) {
        self.position_ms = 0;
        self.playing = true;
    }
}

impl Player for FakePlayer {
    fn state(&self) -> PlayerState {
        let current = self.queue.get(self.index);
        PlayerState {
            track: current.map(|&(id, _)| id),
            position_ms: self.position_ms,
            duration_ms: current.map_or(0, |&(_, d)| d),
            playing: self.playing,
            volume: self.volume,
            queue_index: self.index,
            queue_len: self.queue.len(),
        }
    }

    fn queued(&self, index: usize) -> Option<TrackId> {
        self.queue.get(index).map(|&(track, _)| track)
    }

    fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, _from: PlayedFrom) {
        self.index = start.min(tracks.len().saturating_sub(1));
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
        if self.index + 1 < self.queue.len() {
            self.index += 1;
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
        } else if self.position_ms > RESTART_AFTER_MS || self.index == 0 {
            self.position_ms = 0;
        } else {
            self.index -= 1;
            self.position_ms = 0;
        }
    }

    fn seek_by(&mut self, seconds: i32) {
        let duration = self.queue.get(self.index).map_or(0, |&(_, d)| d);
        let target = i64::from(self.position_ms) + i64::from(seconds) * 1000;
        self.position_ms = target.clamp(0, i64::from(duration)) as u32;
    }

    fn volume_by(&mut self, steps: i8) {
        let v = i16::from(self.volume) + i16::from(steps) * VOLUME_STEP;
        self.volume = v.clamp(0, 100) as u8;
    }

    fn tick(&mut self, elapsed_ms: u32) {
        if !self.playing {
            return;
        }
        let mut left = elapsed_ms;
        while left > 0 && self.playing {
            let duration = self.queue[self.index].1;
            let remaining = duration.saturating_sub(self.position_ms);
            if left < remaining {
                self.position_ms += left;
                left = 0;
            } else {
                left -= remaining;
                self.next();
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
        p.seek_by(-10);
        assert_eq!(p.state().position_ms, 0);
        p.seek_by(60);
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
