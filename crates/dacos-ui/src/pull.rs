//! The panel under the finger: how far down it is, and where it goes when
//! the finger lets go.
//!
//! While it is held the panel follows the finger. Let go, it carries on as
//! if on a spring, at the speed the finger gave it, to whichever end it was
//! heading for: a short flick is enough, and a long pull that turns back at
//! the last moment is called off.

use crate::TRANSITION_MS;

/// How far the finger goes before it has hold of the panel, in pixels. A
/// tap wobbles by less.
pub(crate) const SLOP: f32 = 10.0;

/// How far the finger goes to bring the panel all the way: half the screen.
const TRAVEL: f32 = 160.0;

/// Past its place the panel gives by a quarter of what the finger goes, and
/// no further than this.
const GIVE: f32 = 0.25;
const MOST: f32 = 1.12;

/// How far ahead a moving panel is taken to be when it is let go, in ms.
const GLIDE_MS: f32 = 150.0;
/// And how far down that must be for it to go down: less than half, since
/// whoever pulls at the top edge means it.
const ENOUGH: f32 = 0.4;

/// The finger's speed is taken over the last moments before it lets go. One
/// that has stopped for longer than this has no speed.
const RECENT_MS: u64 = 80;

/// The spring: its pace, in radians a millisecond, and its damping. Just
/// under 1 the panel goes a hair past its place and settles.
const PACE: f32 = 0.020;
const DAMPING_DOWN: f32 = 0.82;
const DAMPING_UP: f32 = 1.0;
/// The spring is worked out in steps this long, whatever the frame rate, so
/// that the motion is the same at any.
const STEP_MS: u64 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goes {
    Down,
    Up,
}

#[derive(Debug)]
enum Hand {
    /// The finger has it. It took hold at `from_y` with the panel at
    /// `from_shown`; `trail` is where it has been lately, and when.
    Held {
        from_y: f32,
        from_shown: f32,
        trail: Vec<(u64, f32)>,
    },
    Free {
        goes: Goes,
        since_ms: u64,
    },
}

#[derive(Debug)]
pub(crate) struct Pull {
    hand: Hand,
    /// 0 is away, 1 is in place.
    shown: f32,
    /// Change of `shown` in a millisecond.
    speed: f32,
    /// Up to when the spring has been worked out.
    at_ms: u64,
    /// `shown` as it was when a frame was last made from it.
    drawn: Option<f32>,
    /// On its way up, what the panel looked like: it is no longer drawn.
    pub leaving: Option<Vec<u16>>,
}

impl Pull {
    fn new(hand: Hand, shown: f32, speed: f32, now_ms: u64) -> Pull {
        Pull {
            hand,
            shown,
            speed,
            at_ms: now_ms,
            drawn: None,
            leaving: None,
        }
    }

    /// Taken hold of at `y`, with the panel at `shown`.
    pub fn held(shown: f32, y: f32, now_ms: u64) -> Pull {
        let hand = Hand::Held {
            from_y: y,
            from_shown: shown,
            trail: vec![(now_ms, y)],
        };
        Pull::new(hand, shown, 0.0, now_ms)
    }

    /// Going down by itself.
    pub fn down_from(shown: f32, now_ms: u64) -> Pull {
        let hand = Hand::Free {
            goes: Goes::Down,
            since_ms: now_ms,
        };
        Pull::new(hand, shown, 0.0, now_ms)
    }

    /// Going up by itself; `panel` is the picture that goes.
    pub fn up_from(shown: f32, speed: f32, panel: Vec<u16>, now_ms: u64) -> Pull {
        let hand = Hand::Free {
            goes: Goes::Up,
            since_ms: now_ms,
        };
        let mut pull = Pull::new(hand, shown, speed, now_ms);
        pull.leaving = Some(panel);
        pull
    }

    pub fn is_held(&self) -> bool {
        matches!(self.hand, Hand::Held { .. })
    }

    pub fn shown(&self) -> f32 {
        self.shown
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// The finger that holds it is now at `y`.
    pub fn moved(&mut self, y: f32, now_ms: u64) {
        let Hand::Held {
            from_y,
            from_shown,
            trail,
        } = &mut self.hand
        else {
            return;
        };
        let shown = *from_shown + (y - *from_y) / TRAVEL;
        self.shown = if shown > 1.0 {
            (1.0 + (shown - 1.0) * GIVE).min(MOST)
        } else {
            shown.max(0.0)
        };
        // Of several in one moment the last counts; one older than the
        // recent past is kept, to measure from.
        if trail.last().is_some_and(|&(at, _)| at == now_ms) && trail.len() > 1 {
            trail.pop();
        }
        trail.push((now_ms, y));
        while trail.len() > 2 && trail[1].0 + RECENT_MS <= now_ms {
            trail.remove(0);
        }
    }

    /// The finger lets go. Says which way the panel goes now, and if that is
    /// down it is on its way.
    pub fn release(&mut self, now_ms: u64) -> Goes {
        if let Hand::Held { trail, .. } = &self.hand
            && let (Some(first), Some(last)) = (trail.first(), trail.last())
            && last.0 + RECENT_MS > now_ms
        {
            let took = (now_ms - first.0).max(16) as f32;
            self.speed = (last.1 - first.1) / TRAVEL / took;
        }
        let goes = if self.shown + self.speed * GLIDE_MS >= ENOUGH {
            Goes::Down
        } else {
            Goes::Up
        };
        self.hand = Hand::Free {
            goes,
            since_ms: now_ms,
        };
        self.at_ms = now_ms;
        goes
    }

    /// Lets time pass up to `now_ms`. Returns true if the panel is somewhere
    /// else than it was last time.
    pub fn advance(&mut self, now_ms: u64) -> bool {
        if let Hand::Free { goes, .. } = self.hand {
            let (end, damping) = match goes {
                Goes::Down => (1.0, DAMPING_DOWN),
                Goes::Up => (0.0, DAMPING_UP),
            };
            while self.at_ms + STEP_MS <= now_ms {
                let pulls = PACE * PACE * (end - self.shown);
                let brakes = 2.0 * damping * PACE * self.speed;
                self.speed += (pulls - brakes) * STEP_MS as f32;
                self.shown = (self.shown + self.speed * STEP_MS as f32).clamp(0.0, MOST);
                self.at_ms += STEP_MS;
            }
        } else {
            self.at_ms = now_ms;
        }
        let moved = self.drawn != Some(self.shown);
        self.drawn = Some(self.shown);
        moved
    }

    /// It has arrived. The last of the spring is less than a pixel, and is
    /// not waited for.
    pub fn is_over(&self) -> bool {
        match self.hand {
            Hand::Held { .. } => false,
            Hand::Free { since_ms, .. } => self.at_ms + STEP_MS > since_ms + TRANSITION_MS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finger going from `from` to `to` in `ms`, a move every 10 ms.
    fn drag(pull: &mut Pull, from: f32, to: f32, start_ms: u64, ms: u64) {
        for t in (10..=ms).step_by(10) {
            let y = from + (to - from) * t as f32 / ms as f32;
            pull.moved(y, start_ms + t);
            pull.advance(start_ms + t);
        }
    }

    #[test]
    fn the_panel_follows_the_finger_and_gives_a_little_at_the_end() {
        let mut pull = Pull::held(0.0, 5.0, 0);
        pull.moved(5.0 + TRAVEL / 2.0, 10);
        assert_eq!(pull.shown(), 0.5);
        pull.moved(5.0 + TRAVEL, 20);
        assert_eq!(pull.shown(), 1.0);
        pull.moved(5.0 + TRAVEL * 1.2, 30);
        assert!((pull.shown() - 1.05).abs() < 0.001, "a quarter of the rest");
        pull.moved(400.0, 40);
        assert!(pull.shown() <= MOST);
        // And back, as far as the top and no further.
        pull.moved(0.0, 50);
        assert_eq!(pull.shown(), 0.0);
    }

    #[test]
    fn a_short_flick_is_enough_and_a_short_slow_pull_is_not() {
        let mut flick = Pull::held(0.0, 5.0, 0);
        drag(&mut flick, 5.0, 50.0, 0, 60);
        assert_eq!(flick.release(60), Goes::Down);

        let mut slow = Pull::held(0.0, 5.0, 0);
        drag(&mut slow, 5.0, 50.0, 0, 900);
        assert_eq!(slow.release(900), Goes::Up);

        // The same flick, but the finger rests before it lets go.
        let mut rests = Pull::held(0.0, 5.0, 0);
        drag(&mut rests, 5.0, 50.0, 0, 60);
        assert_eq!(rests.release(400), Goes::Up);
    }

    #[test]
    fn a_long_pull_that_turns_back_is_called_off() {
        let mut pull = Pull::held(0.0, 5.0, 0);
        drag(&mut pull, 5.0, 130.0, 0, 300);
        drag(&mut pull, 130.0, 70.0, 300, 80);
        assert_eq!(pull.release(380), Goes::Up);
    }

    #[test]
    fn let_go_it_arrives_by_the_end_of_a_transition() {
        for (shown, speed) in [(0.1, 0.0), (0.4, 0.003), (0.9, 0.0), (1.1, 0.0)] {
            let mut pull = Pull::down_from(shown, 0);
            pull.speed = speed;
            pull.advance(TRANSITION_MS - 5);
            assert!((pull.shown() - 1.0).abs() < 0.01, "{}", pull.shown());
            assert!(!pull.is_over());
            pull.advance(TRANSITION_MS);
            assert!(pull.is_over());
        }
        let mut pull = Pull::up_from(1.0, 0.0, Vec::new(), 0);
        pull.advance(TRANSITION_MS);
        assert!(pull.shown() < 0.02, "{}", pull.shown());
    }

    #[test]
    fn the_motion_does_not_depend_on_the_frame_rate() {
        let mut quick = Pull::down_from(0.2, 0);
        let mut slow = Pull::down_from(0.2, 0);
        for t in (8..=160).step_by(8) {
            quick.advance(t);
        }
        for t in (40..=160).step_by(40) {
            slow.advance(t);
        }
        assert_eq!(quick.shown(), slow.shown());
    }

    #[test]
    fn a_finger_that_rests_asks_for_no_new_frame() {
        let mut pull = Pull::held(0.0, 5.0, 0);
        pull.moved(60.0, 10);
        assert!(pull.advance(10));
        assert!(!pull.advance(30));
        pull.moved(64.0, 40);
        assert!(pull.advance(40));
    }
}
