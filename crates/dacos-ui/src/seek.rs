//! A finger on Now Playing's progress bar, choosing a place in the song.
//!
//! The bar grows as soon as it is touched, to nearly the screen's width.
//! Nothing may move under the finger for that, and both ends of the song
//! have to be within its reach. So the place where the finger came down
//! stays the place it stands for, and from there the way to either end of the
//! grown bar is the way to that end of the song.

/// A finger this near to where the song plays has hold of that place, and
/// does not move it by coming down beside it.
const GRAB: f32 = 14.0;
/// A finger may come down this far beyond either end of the bar.
const BESIDE: f32 = 14.0;
/// One that has gone no further than this has not moved. A place this near
/// to where the song plays is where it plays, so that a finger can bring it
/// back there and nothing happens.
const STILL: f32 = 3.0;
/// The least way from the finger to an end that all of the song before or
/// after it is laid on.
const LEAST_WAY: f32 = 40.0;
/// As a finger lifts, what of it still touches rolls away a little. If it
/// had been resting until this long ago, and went no further than
/// [`STILL`] since, it is where it rested.
const ROLL_MS: u64 = 90;
/// How long it must have rested before that.
const REST_MS: u64 = 120;

/// The bar's two ends on the screen, as it lies there and grown.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ends {
    pub rest: (f32, f32),
    pub grown: (f32, f32),
}

#[derive(Debug)]
pub(crate) struct Grip {
    ends: Ends,
    /// Where the finger came down, and the part of the song it stands for.
    from: f32,
    part: f32,
    /// It has hold of the place where the song plays, and has not moved.
    with_song: bool,
    /// Where it was lately, and since when; the newest last.
    trail: Vec<(u64, f32)>,
}

impl Grip {
    /// A finger at `x` on the bar, or a little beyond its ends, can take
    /// hold of it.
    pub fn reaches(x: f32, ends: Ends) -> bool {
        (ends.rest.0 - BESIDE..=ends.rest.1 + BESIDE).contains(&x)
    }

    /// The finger came down at `x`; the song plays at `played`, 0.0 to 1.0.
    pub fn new(x: f32, now_ms: u64, played: f32, ends: Ends) -> Grip {
        let (left, right) = ends.rest;
        let there = left + (right - left) * played;
        // Beside the bar it has no place of its own.
        let with_song = (x - there).abs() <= GRAB || !Grip::reaches(x, ends);
        Grip {
            ends,
            from: x,
            part: if with_song {
                played
            } else {
                ((x - left) / (right - left)).clamp(0.0, 1.0)
            },
            with_song,
            trail: vec![(now_ms, x)],
        }
    }

    pub fn moved(&mut self, x: f32, now_ms: u64) {
        if self.x() != x {
            self.trail.push((now_ms, x));
        }
        if (x - self.from).abs() >= STILL {
            self.with_song = false;
        }
        // Only what `lifted` looks at is kept, and the one before that.
        let old = now_ms.saturating_sub(ROLL_MS + REST_MS);
        while self.trail.len() > 1 && self.trail[1].0 <= old {
            self.trail.remove(0);
        }
    }

    /// The finger lifts. If it only rolled off, it is where it was before.
    pub fn lifted(&mut self, now_ms: u64) {
        let rested = self.x_at(now_ms.saturating_sub(ROLL_MS));
        let before = self.x_at(now_ms.saturating_sub(ROLL_MS + REST_MS));
        let still = (rested - before).abs() <= 1.0;
        if still && (self.x() - rested).abs() <= STILL {
            self.trail.push((now_ms, rested));
        }
    }

    /// The part of the song it is at, or `None` for where the song plays,
    /// at `played`.
    pub fn place(&self, played: f32) -> Option<f32> {
        if self.with_song {
            return None;
        }
        let (left, right) = self.ends.grown;
        let went = self.x() - self.from;
        let part = if went < 0.0 {
            self.part * (1.0 + went / (self.from - left).max(LEAST_WAY))
        } else {
            self.part + (1.0 - self.part) * went / (right - self.from).max(LEAST_WAY)
        };
        let part = part.clamp(0.0, 1.0);
        ((part - played).abs() * (right - left) >= STILL).then_some(part)
    }

    fn x(&self) -> f32 {
        self.trail.last().map_or(self.from, |&(_, x)| x)
    }

    /// Where it was at a time: where it had last been seen by then.
    fn x_at(&self, at_ms: u64) -> f32 {
        let seen = self.trail.iter().rev().find(|&&(since, _)| since <= at_ms);
        seen.or(self.trail.first()).map_or(self.from, |&(_, x)| x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDS: Ends = Ends {
        rest: (52.0, 188.0),
        grown: (12.0, 228.0),
    };

    fn grip(x: f32, played: f32) -> Grip {
        Grip::new(x, 1_000, played, ENDS)
    }

    #[test]
    fn it_takes_hold_of_the_place_without_moving_it() {
        // The song plays at the bar's middle, 120.
        let mut grip = grip(130.0, 0.5);
        assert_eq!(grip.place(0.5), None);
        // The song plays on under a finger that rests, and it goes along.
        assert_eq!(grip.place(0.6), None);
        grip.moved(132.0, 1_050);
        assert_eq!(grip.place(0.6), None, "it has hardly moved");
        grip.moved(150.0, 1_100);
        let place = grip.place(0.5).unwrap();
        assert!((place - (0.5 + 0.5 * 20.0 / 98.0)).abs() < 1e-5, "{place}");
    }

    #[test]
    fn elsewhere_the_place_comes_to_the_finger() {
        let place = |x: f32| grip(x, 0.0).place(0.0).unwrap();
        assert!((place(120.0) - 0.5).abs() < 1e-5);
        assert_eq!(place(188.0), 1.0);
        assert_eq!(place(200.0), 1.0, "a little beyond the end is the end");
        // On the time beside the bar it is not at its start.
        assert_eq!(grip(20.0, 0.5).place(0.5), None);
    }

    #[test]
    fn both_ends_are_in_reach_from_everywhere_and_nothing_jumps() {
        for from in 38..=202 {
            for played in [0.0, 0.3, 1.0] {
                let mut left = grip(from as f32, played);
                let mut right = grip(from as f32, played);
                left.moved(12.0, 1_100);
                right.moved(228.0, 1_100);
                // From where the song plays it may be the same place.
                let (left, right) = (left.place(played), right.place(played));
                assert!(left.unwrap_or(played) < 1e-5, "{from} {played}: {left:?}");
                assert!(
                    right.unwrap_or(played) > 0.99999,
                    "{from} {played}: {right:?}"
                );
            }
            // A pixel is never more than a few hundredths of the song.
            let mut grip = grip(from as f32, 0.5);
            let mut before = None;
            for x in 12..=228 {
                grip.moved(x as f32, 1_100 + x as u64);
                let at = grip.place(2.0).unwrap_or(2.0);
                if let Some(before) = before.replace(at).filter(|&b: &f32| b <= 1.0 && at <= 1.0) {
                    assert!((0.0..0.03).contains(&(at - before)), "{from} at {x}");
                }
            }
        }
    }

    #[test]
    fn brought_back_to_where_it_plays_it_stays_there() {
        let mut grip = grip(60.0, 0.5);
        assert!(grip.place(0.5).is_some());
        // 0.5 is reached on the way to the right.
        let mut back = false;
        for x in 60..228 {
            grip.moved(x as f32, 1_100 + 20 * x as u64);
            back |= grip.place(0.5).is_none();
        }
        assert!(back);
    }

    #[test]
    fn a_finger_that_rolls_off_chooses_where_it_rested() {
        let mut grip = grip(60.0, 0.9);
        grip.moved(100.0, 1_200);
        let rested = grip.place(0.9);
        for (x, at) in [(101.0, 1_620), (103.0, 1_640)] {
            grip.moved(x, at);
        }
        assert_ne!(grip.place(0.9), rested);
        grip.lifted(1_650);
        assert_eq!(grip.place(0.9), rested);
    }

    #[test]
    fn a_finger_that_goes_slowly_chooses_where_it_lifts() {
        let mut grip = grip(60.0, 0.9);
        for step in 0..40 {
            grip.moved(60.0 + step as f32, 1_000 + step * 40);
        }
        let there = grip.place(0.9);
        grip.lifted(1_000 + 40 * 40);
        assert_eq!(grip.place(0.9), there);
    }
}
