//! How loud the left and the right side are to each other.
//!
//! One side is made quieter and neither is ever made louder, so a balance
//! cannot get past the volume that was chosen, or its limit.

/// How much quieter, in decibels, at each step away from the middle: a
/// decibel at a time where ears and headphones differ, and more further out.
/// At the last step the side is off.
const QUIETER: [u8; 10] = [0, 1, 2, 3, 4, 5, 7, 10, 14, 20];

/// A place between left and right: 0 is the middle, below it the right side
/// is quieter, above it the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Balance(i8);

impl Balance {
    /// The last step to either side.
    pub const END: i8 = QUIETER.len() as i8;

    pub fn new(at: i8) -> Balance {
        Balance(at.clamp(-Balance::END, Balance::END))
    }

    pub fn at(self) -> i8 {
        self.0
    }

    /// How much quieter the left and the right side are, in decibels.
    /// `None` is off.
    pub fn quieter(self) -> [Option<u8>; 2] {
        let by = QUIETER.get(usize::from(self.0.unsigned_abs())).copied();
        match self.0 {
            ..0 => [Some(0), by],
            _ => [by, Some(0)],
        }
    }

    /// In words.
    pub fn says(self) -> String {
        let side = if self.0 < 0 { "Right" } else { "Left" };
        match QUIETER.get(usize::from(self.0.unsigned_abs())) {
            Some(0) => "Both sides the same".into(),
            Some(by) => format!("{side} side {by} dB quieter"),
            None => format!("{side} side off"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_side_goes_down_and_the_other_stays() {
        let all: Vec<_> = (-Balance::END..=Balance::END).map(Balance::new).collect();
        for balance in &all {
            assert!(balance.quieter().contains(&Some(0)), "{balance:?}");
            let mut turned = Balance::new(-balance.at()).quieter();
            turned.reverse();
            assert_eq!(turned, balance.quieter(), "the same both ways");
        }
        // Each step further is quieter than the one before, up to off.
        let left: Vec<_> = all[Balance::END as usize..]
            .iter()
            .map(|b| b.quieter()[0].map_or(255, i32::from))
            .collect();
        assert!(left.windows(2).all(|two| two[0] < two[1]), "{left:?}");
        assert_eq!((left[0], left[left.len() - 1]), (0, 255));

        assert_eq!(Balance::default().says(), "Both sides the same");
        assert_eq!(Balance::new(3).says(), "Left side 3 dB quieter");
        assert_eq!(Balance::new(-6).says(), "Right side 7 dB quieter");
        assert_eq!(Balance::new(-100).says(), "Right side off");
    }
}
