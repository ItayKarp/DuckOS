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

/// How far the finger must go before it is a swipe: a sixth of the screen's
/// width, about 6 mm on the player's panel. A tap wobbles by a few pixels.
pub(crate) const DISTANCE: f32 = 40.0;

/// How much further along than across. At 2 the finger may stray up to 27°
/// from the line; a diagonal drag is no swipe at all.
pub(crate) const STRAIGHTNESS: f32 = 2.0;

#[derive(Debug, Default)]
pub(crate) struct Recognizer {
    /// Where the finger came down, while it is down.
    start: Option<(f32, f32)>,
    /// This touch has already been called a swipe.
    decided: bool,
}

impl Recognizer {
    pub fn down(&mut self, x: f32, y: f32) {
        self.start = Some((x, y));
        self.decided = false;
    }

    /// The finger is now at `(x, y)`. Returns the swipe this touch has just
    /// become, once.
    pub fn moved(&mut self, x: f32, y: f32) -> Option<Swipe> {
        let (x0, y0) = self.start?;
        if self.decided {
            return None;
        }
        let (dx, dy) = (x - x0, y - y0);
        let swipe = if dx.abs() >= DISTANCE && dx.abs() >= STRAIGHTNESS * dy.abs() {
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
        assert_eq!(recognizer.moved(40.0, 100.0), None);
        assert_eq!(recognizer.moved(59.0, 101.0), None);
        assert_eq!(recognizer.moved(60.0, 101.0), Some(Swipe::Right));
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
