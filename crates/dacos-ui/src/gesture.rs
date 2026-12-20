//! Telling a swipe from a tap or a scroll.
//!
//! A swipe is a finger that has gone a fair way in one direction, clearly
//! more along that direction than across it. It is recognised while the
//! finger is still down, as soon as it has gone far enough, so the screen
//! answers under the finger and not after it lifts. One touch gives at most
//! one swipe: the direction it first commits to is the one it has.
//!
//! What a swipe then does is not decided here; see `Ui::touch`.

/// The direction the finger went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Swipe {
    Left,
    Right,
    Up,
    Down,
}

/// How far up or down the finger must go before it is a swipe: an eighth of
/// the screen's height, about 6 mm on the player's panel.
pub(crate) const DISTANCE: f32 = 40.0;

/// How much further along than across. At 2 the finger may stray up to 27°
/// from the line; a diagonal drag is no swipe at all.
pub(crate) const STRAIGHTNESS: f32 = 2.0;

/// The same two for a swipe sideways, which is how a menu is left. They are
/// taken from the owner's own 1,204 touches in the logs up to 2026-12-20:
/// a tap does not move at all on this panel, nine swipes to the right ended
/// after 29 to 38 pixels, and some went up to 35° from the line. At 40 and
/// 27° those pressed the song under them instead.
pub(crate) const SIDEWAYS_DISTANCE: f32 = 24.0;
pub(crate) const SIDEWAYS_STRAIGHTNESS: f32 = 1.4;

/// A finger that has gone further than this is not tapping, whatever else
/// it does.
pub(crate) const TAP_SLOP: f32 = 10.0;

#[derive(Debug, Default)]
pub(crate) struct Recognizer {
    /// Where the finger came down, while it is down.
    start: Option<(f32, f32)>,
    /// Where it was last.
    last: (f32, f32),
    /// This touch has already been called a swipe.
    decided: bool,
    /// It has gone further than a tap does.
    strayed: bool,
}

impl Recognizer {
    pub fn down(&mut self, x: f32, y: f32) {
        self.start = Some((x, y));
        self.last = (x, y);
        self.decided = false;
        self.strayed = false;
    }

    /// The finger is now at `(x, y)`. Returns the swipe this touch has just
    /// become, once.
    pub fn moved(&mut self, x: f32, y: f32) -> Option<Swipe> {
        let (x0, y0) = self.start?;
        self.last = (x, y);
        let (dx, dy) = (x - x0, y - y0);
        self.strayed |= dx.abs().max(dy.abs()) > TAP_SLOP;
        if self.decided {
            return None;
        }
        let sideways =
            dx.abs() >= SIDEWAYS_DISTANCE && dx.abs() >= SIDEWAYS_STRAIGHTNESS * dy.abs();
        let swipe = if sideways {
            if dx > 0.0 { Swipe::Right } else { Swipe::Left }
        } else if dy.abs() >= DISTANCE && dy.abs() >= STRAIGHTNESS * dx.abs() {
            if dy > 0.0 { Swipe::Down } else { Swipe::Up }
        } else {
            return None;
        };
        self.decided = true;
        Some(swipe)
    }

    /// Where the touch that is in progress began.
    pub fn start(&self) -> Option<(f32, f32)> {
        self.start
    }

    /// The finger, down, was last seen somewhere other than `(x, y)`.
    pub fn is_elsewhere(&self, x: f32, y: f32) -> bool {
        self.start.is_some() && self.last != (x, y)
    }

    /// This touch went too far to be a tap.
    pub fn strayed(&self) -> bool {
        self.strayed
    }

    pub fn up(&mut self) {
        self.start = None;
        self.decided = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(points: &[(f32, f32)]) -> Vec<Swipe> {
        let mut recognizer = Recognizer::default();
        let mut swipes = Vec::new();
        recognizer.down(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            swipes.extend(recognizer.moved(x, y));
        }
        recognizer.up();
        swipes
    }

    #[test]
    fn a_tap_that_wobbles_is_not_a_swipe() {
        assert!(drag(&[(100.0, 100.0), (104.0, 97.0), (108.0, 101.0)]).is_empty());
    }

    #[test]
    fn each_direction_is_told_apart() {
        assert_eq!(drag(&[(50.0, 100.0), (95.0, 105.0)]), [Swipe::Right]);
        assert_eq!(drag(&[(150.0, 100.0), (105.0, 95.0)]), [Swipe::Left]);
        assert_eq!(drag(&[(100.0, 250.0), (110.0, 200.0)]), [Swipe::Up]);
        assert_eq!(drag(&[(100.0, 100.0), (90.0, 150.0)]), [Swipe::Down]);
    }

    #[test]
    fn it_is_recognised_as_soon_as_it_has_gone_far_enough() {
        let mut recognizer = Recognizer::default();
        recognizer.down(20.0, 100.0);
        assert_eq!(recognizer.moved(30.0, 100.0), None);
        assert!(!recognizer.strayed());
        assert_eq!(recognizer.moved(43.0, 101.0), None);
        assert!(recognizer.strayed(), "no swipe yet, but no tap any more");
        assert_eq!(recognizer.moved(44.0, 101.0), Some(Swipe::Right));
    }

    #[test]
    fn the_owners_short_and_slanted_swipes_to_the_right_are_swipes() {
        // As logged on the player; each had pressed what was under it.
        for (dx, dy) in [
            (32.0, 2.0),
            (30.0, 0.0),
            (37.0, 9.0),
            (38.0, -20.0),
            (32.0, -4.0),
            (36.0, -4.0),
            (61.0, 42.0),
        ] {
            let swipes = drag(&[(60.0, 150.0), (60.0 + dx, 150.0 + dy)]);
            assert_eq!(swipes, [Swipe::Right], "{dx}, {dy}");
        }
    }

    #[test]
    fn one_touch_is_one_swipe() {
        // Right, and then on to the right, and then back and down.
        let swipes = drag(&[(20.0, 100.0), (70.0, 100.0), (150.0, 100.0), (150.0, 260.0)]);
        assert_eq!(swipes, [Swipe::Right]);
    }

    #[test]
    fn a_diagonal_drag_is_no_swipe() {
        assert!(drag(&[(50.0, 50.0), (100.0, 100.0), (150.0, 150.0)]).is_empty());
    }

    #[test]
    fn nothing_is_recognised_without_a_finger_down() {
        let mut recognizer = Recognizer::default();
        assert_eq!(recognizer.moved(200.0, 100.0), None);
        recognizer.down(10.0, 10.0);
        recognizer.up();
        assert_eq!(recognizer.moved(200.0, 10.0), None);
    }
}
