//! The music getting quieter until it is gone, for somebody who falls
//! asleep, and coming back when it is wanted again.

use crate::convert::spread;
use crate::engine::Samples;

pub(crate) struct Quiet {
    /// How far up it is, 0 to 1.
    at: f32,
    up: bool,
    /// The whole way takes so long.
    ms: u32,
    noise: u32,
    narrow: Vec<i16>,
    wide: Vec<i32>,
}

impl Quiet {
    pub fn new(ms: u32) -> Quiet {
        Quiet {
            at: 1.0,
            up: false,
            ms,
            noise: 0x9e37_79b9,
            narrow: Vec::new(),
            wide: Vec::new(),
        }
    }

    /// From where it is, up or down.
    pub fn turn(&mut self, up: bool, ms: u32) {
        (self.up, self.ms) = (up, ms);
    }

    /// Nothing is heard any more.
    pub fn is_gone(&self) -> bool {
        !self.up && self.at <= 0.0
    }

    /// It is as loud as it was.
    pub fn is_over(&self) -> bool {
        self.up && self.at >= 1.0
    }

    pub fn shape(&mut self, samples: Samples<'_>, rate: u32, channels: usize) -> Samples<'_> {
        let frames = (u64::from(self.ms) * u64::from(rate) / 1000).max(1);
        let step = if self.up { 1.0 } else { -1.0 } / frames as f32;
        let from = self.at;
        // Squared, it sounds even: the ear goes by ratios.
        let share = move |n: usize| {
            let at = (from + (n / channels) as f32 * step).clamp(0.0, 1.0);
            at * at
        };
        self.at = (from + (samples.len() / channels) as f32 * step).clamp(0.0, 1.0);
        match samples {
            Samples::S16(block) => {
                let noise = &mut self.noise;
                self.narrow.clear();
                self.narrow.extend(block.iter().enumerate().map(|(n, &s)| {
                    // Noise of one step each side makes the rounding harmless.
                    let quiet = f32::from(s) * share(n) + spread(noise) + spread(noise);
                    whole(quiet).clamp(-32_768, 32_767) as i16
                }));
                Samples::S16(&self.narrow)
            }
            Samples::S24(block) => {
                self.wide.clear();
                let quiet = block.iter().enumerate();
                self.wide
                    .extend(quiet.map(|(n, &s)| whole(s as f32 * share(n))));
                Samples::S24(&self.wide)
            }
        }
    }
}

/// To the nearest; `round` is a slow call on the player.
fn whole(value: f32) -> i32 {
    (value + 0.5f32.copysign(value)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_down_evenly_on_both_sides_and_comes_back() {
        let loud = vec![1_000_000; 2 * 1_000];
        let mut quiet = Quiet::new(4_000);
        let mut heard = Vec::new();
        // A second at a time.
        for _ in 0..4 {
            assert!(!quiet.is_gone());
            let Samples::S24(block) = quiet.shape(Samples::S24(&loud), 1_000, 2) else {
                panic!("it stays as wide as it was");
            };
            assert!(block.chunks(2).all(|both| both[0] == both[1]));
            heard.extend(block.iter().step_by(2).copied());
        }
        assert!(quiet.is_gone());
        assert_eq!(heard[0], 1_000_000);
        assert!((heard[2_000] - 250_000).abs() < 500, "a quarter, half way");
        assert!(heard.windows(2).all(|two| two[0] >= two[1]));
        assert!(heard[3_999] < 10);

        quiet.turn(true, 500);
        let Samples::S24(block) = quiet.shape(Samples::S24(&loud), 1_000, 2) else {
            panic!();
        };
        assert_eq!((block[0], block[1_999]), (0, 1_000_000));
        assert!(quiet.is_over());
    }

    #[test]
    fn sixteen_bits_stay_sixteen_bits() {
        let loud = vec![i16::MIN; 800];
        let mut quiet = Quiet::new(100);
        let Samples::S16(block) = quiet.shape(Samples::S16(&loud), 8_000, 1) else {
            panic!();
        };
        assert!(block[0] <= -32_766 && block[799].abs() <= 2);
        assert!(quiet.is_gone());
    }
}
