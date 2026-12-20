//! In which order a queue is played: as it stands, shuffled, over and over,
//! or one track over and over.
//!
//! The queue itself is never rearranged. An [`Order`] holds the places in it
//! in the order they are to be played, so that turning shuffle off goes back
//! to the list as it was, from the track that is playing.

use std::sync::Arc;

/// What comes after a track. One at a time: they are steps of one button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayMode {
    /// Down the list, and stop at its end.
    #[default]
    InOrder,
    /// In random order. When every track has had its turn they are mixed
    /// again, so it does not end.
    Shuffle,
    /// Down the list, and from the top again.
    Loop,
    /// The same track again. Next still goes on to the one after it.
    LoopOne,
}

impl PlayMode {
    /// What the button turns it into.
    pub fn after(self) -> PlayMode {
        match self {
            PlayMode::InOrder => PlayMode::Shuffle,
            PlayMode::Shuffle => PlayMode::Loop,
            PlayMode::Loop => PlayMode::LoopOne,
            PlayMode::LoopOne => PlayMode::InOrder,
        }
    }

    /// Its name on screen, and in the file it is remembered in.
    pub fn name(self) -> &'static str {
        match self {
            PlayMode::InOrder => "In Order",
            PlayMode::Shuffle => "Shuffle",
            PlayMode::Loop => "Loop",
            PlayMode::LoopOne => "Loop One",
        }
    }

    pub fn named(name: &str) -> Option<PlayMode> {
        [
            PlayMode::InOrder,
            PlayMode::Shuffle,
            PlayMode::Loop,
            PlayMode::LoopOne,
        ]
        .into_iter()
        .find(|mode| mode.name() == name.trim())
    }
}

/// A queue's tracks in the order they are played, and which is on.
#[derive(Debug, Clone)]
pub struct Order {
    mode: PlayMode,
    /// Places in the queue, in playing order.
    places: Arc<[usize]>,
    /// Which of `places` is on.
    at: usize,
    random: u64,
}

impl Order {
    /// For an empty queue. The same `seed` shuffles the same way.
    pub fn new(seed: u64) -> Order {
        Order {
            mode: PlayMode::default(),
            places: Arc::default(),
            at: 0,
            // Never 0, which this generator would not leave.
            random: seed | 1,
        }
    }

    /// For a new queue of `len` tracks, the one at `start` first.
    pub fn begin(&mut self, len: usize, start: usize) {
        self.places = (0..len).collect();
        self.at = start.min(len.saturating_sub(1));
        if self.mode == PlayMode::Shuffle {
            self.mix_the_others();
        }
    }

    /// For a queue of `len` tracks that was being played before: the one at
    /// `on` is on, and `places` is the order it was shuffled in. If that is
    /// not an order of them all, it begins as a new one.
    pub fn resume(&mut self, len: usize, on: usize, places: &[usize]) {
        let mut all = places.to_vec();
        all.sort_unstable();
        let at = places.iter().position(|&place| place == on);
        match at {
            Some(at) if self.mode == PlayMode::Shuffle && all.iter().copied().eq(0..len) => {
                self.places = places.into();
                self.at = at;
            }
            _ => self.begin(len, on),
        }
    }

    pub fn mode(&self) -> PlayMode {
        self.mode
    }

    /// Changes what comes next. The track that is on stays on.
    pub fn set_mode(&mut self, mode: PlayMode) {
        let was = std::mem::replace(&mut self.mode, mode);
        if was == mode {
            return;
        }
        if mode == PlayMode::Shuffle {
            self.mix_the_others();
        } else if was == PlayMode::Shuffle {
            self.at = self.index();
            self.places = (0..self.places.len()).collect();
        }
    }

    /// The place in the queue of the track that is on.
    pub fn index(&self) -> usize {
        self.places.get(self.at).copied().unwrap_or(0)
    }

    /// How far down the playing order it is.
    pub fn at(&self) -> usize {
        self.at
    }

    pub fn places(&self) -> &Arc<[usize]> {
        &self.places
    }

    /// The track has ended by itself: goes on to what follows it, which may
    /// be the same one. False if that was the last.
    pub fn go_on(&mut self) -> bool {
        match self.mode {
            PlayMode::LoopOne => !self.places.is_empty(),
            _ => self.skip(),
        }
    }

    /// Goes to the next track, as the Next key does. False if there is none.
    pub fn skip(&mut self) -> bool {
        if self.at + 1 < self.places.len() {
            self.at += 1;
            return true;
        }
        if self.places.is_empty() || self.mode == PlayMode::InOrder {
            return false;
        }
        if self.mode == PlayMode::Shuffle {
            // Another round, not beginning with the one just heard.
            let heard = self.index();
            let mut places: Vec<usize> = (0..self.places.len()).collect();
            self.mix(&mut places);
            if places[0] == heard {
                let last = places.len() - 1;
                places.swap(0, last);
            }
            self.places = places.into();
        }
        self.at = 0;
        true
    }

    /// Goes to the track before. False if there is none.
    pub fn back(&mut self) -> bool {
        if self.at > 0 {
            self.at -= 1;
            return true;
        }
        let round = matches!(self.mode, PlayMode::Loop | PlayMode::LoopOne);
        if round && self.places.len() > 1 {
            self.at = self.places.len() - 1;
            return true;
        }
        false
    }

    /// The track that is on first, the rest after it in random order.
    fn mix_the_others(&mut self) {
        let on = self.index();
        let mut others: Vec<usize> = (0..self.places.len()).filter(|&p| p != on).collect();
        self.mix(&mut others);
        if !self.places.is_empty() {
            others.insert(0, on);
        }
        self.places = others.into();
        self.at = 0;
    }

    /// Fisher and Yates' shuffle.
    fn mix(&mut self, places: &mut [usize]) {
        for last in (1..places.len()).rev() {
            // xorshift64*: plenty for the order of some songs.
            self.random ^= self.random >> 12;
            self.random ^= self.random << 25;
            self.random ^= self.random >> 27;
            let drawn = self.random.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
            places.swap(last, (drawn % (last as u64 + 1)) as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(mode: PlayMode, len: usize, start: usize) -> Order {
        let mut order = Order::new(7);
        order.set_mode(mode);
        order.begin(len, start);
        order
    }

    #[test]
    fn the_button_goes_round_the_four() {
        let mut mode = PlayMode::InOrder;
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(mode.name());
            assert_eq!(PlayMode::named(mode.name()), Some(mode));
            mode = mode.after();
        }
        assert_eq!(seen, ["In Order", "Shuffle", "Loop", "Loop One"]);
        assert_eq!(mode, PlayMode::InOrder);
        assert_eq!(PlayMode::named("something else"), None);
    }

    #[test]
    fn a_shuffled_order_is_taken_up_where_it_was() {
        let mut first = order(PlayMode::Shuffle, 6, 4);
        first.skip();
        first.skip();
        let mut again = Order::new(99);
        again.set_mode(PlayMode::Shuffle);
        again.resume(6, first.index(), first.places());
        assert_eq!((again.at(), again.index()), (2, first.index()));
        assert_eq!(again.places(), first.places());
        // Not an order of them all, or not shuffled: a new one.
        for spoilt in [&[][..], &[4, 1], &[0, 1, 2, 3, 4, 4], &[4, 9, 0, 1, 2, 3]] {
            again.resume(6, 4, spoilt);
            assert_eq!((again.at(), again.index()), (0, 4), "{spoilt:?}");
            assert_eq!(again.places().len(), 6);
        }
        let mut plain = order(PlayMode::InOrder, 0, 0);
        plain.resume(6, 4, first.places());
        assert_eq!((plain.at(), plain.index()), (4, 4));
    }

    #[test]
    fn in_order_stops_at_the_end_and_loop_starts_again() {
        let mut plain = order(PlayMode::InOrder, 3, 1);
        assert!(plain.go_on());
        assert_eq!(plain.index(), 2);
        assert!(!plain.go_on() && !plain.skip());
        assert_eq!(plain.index(), 2, "it rests on the last");

        let mut looped = order(PlayMode::Loop, 3, 2);
        assert!(looped.go_on());
        assert_eq!(looped.index(), 0);
        assert!(looped.back());
        assert_eq!(looped.index(), 2, "and backwards");
    }

    #[test]
    fn loop_one_stays_until_next_is_pressed() {
        let mut one = order(PlayMode::LoopOne, 3, 1);
        for _ in 0..3 {
            assert!(one.go_on());
            assert_eq!(one.index(), 1);
        }
        assert!(one.skip());
        assert_eq!(one.index(), 2);
        assert!(one.go_on());
        assert_eq!(one.index(), 2);
        assert!(one.skip());
        assert_eq!(one.index(), 0);
    }

    #[test]
    fn shuffle_plays_every_track_once_before_any_again() {
        let mut shuffled = order(PlayMode::Shuffle, 20, 4);
        let mut last = None;
        for round in 0..30 {
            let mut heard = Vec::new();
            for _ in 0..20 {
                heard.push(shuffled.index());
                assert!(shuffled.go_on());
            }
            if round == 0 {
                assert_eq!(heard[0], 4, "the one chosen comes first");
            }
            assert_ne!(last, Some(heard[0]), "never the same twice running");
            last = heard.last().copied();
            let in_order = heard.is_sorted();
            heard.sort_unstable();
            assert_eq!(heard, (0..20).collect::<Vec<_>>());
            assert!(!in_order);
        }
    }

    #[test]
    fn turning_shuffle_on_and_off_keeps_the_track_and_the_list() {
        let mut order = order(PlayMode::InOrder, 9, 5);
        order.set_mode(PlayMode::Shuffle);
        assert_eq!((order.index(), order.at()), (5, 0));
        assert!(order.skip() && order.skip());
        let on = order.index();
        assert!(order.back() && order.skip());
        assert_eq!(order.index(), on, "back and forth is the same way");
        order.set_mode(PlayMode::Loop);
        assert_eq!((order.index(), order.at()), (on, on));
        assert!(order.places().is_sorted());
    }

    #[test]
    fn short_queues_are_no_trouble() {
        for mode in [
            PlayMode::InOrder,
            PlayMode::Shuffle,
            PlayMode::Loop,
            PlayMode::LoopOne,
        ] {
            let mut none = order(mode, 0, 0);
            assert!(!none.go_on() && !none.skip() && !none.back());
            let mut one = order(mode, 1, 0);
            assert!(!one.back());
            assert_eq!(one.go_on(), mode != PlayMode::InOrder);
            assert_eq!(one.index(), 0);
        }
    }
}
