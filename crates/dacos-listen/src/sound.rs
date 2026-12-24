//! From samples to the picture of the sound the network looks at.
//!
//! The network learned from pictures that Essentia made
//! (`TensorflowInputMusiCNN`), so this makes the same: 16,000 samples a
//! second, 512 at a time, 256 apart, their strength in 96 bands that are as
//! far from each other as they sound (Slaney's), and of that a logarithm.

use std::f32::consts::PI;

use crate::net::dot;

unsafe extern "C" {
    fn listen_fft(re: *mut f32, im: *mut f32, n: i32, turn: *const f32);
}

pub const RATE: u32 = 16_000;
/// Pictures are so many moments high and so many bands wide.
pub const MOMENTS: usize = 128;
pub const BANDS: usize = 96;
const WINDOW: usize = 512;
const HOP: usize = 256;
/// Samples for one picture: two seconds.
pub const SAMPLES: usize = (MOMENTS - 1) * HOP + WINDOW;

pub struct Eye {
    window: Vec<f32>,
    turn: Vec<f32>,
    /// Each band's first step of the spectrum, and how much of each counts.
    bands: Vec<(usize, Vec<f32>)>,
}

fn to_mel(hz: f32) -> f32 {
    if hz < 1000.0 {
        hz * 3.0 / 200.0
    } else {
        15.0 + (hz / 1000.0).ln() * 27.0 / 6.4f32.ln()
    }
}

fn from_mel(mel: f32) -> f32 {
    if mel < 15.0 {
        mel * 200.0 / 3.0
    } else {
        1000.0 * ((mel - 15.0) * 6.4f32.ln() / 27.0).exp()
    }
}

impl Eye {
    pub fn new() -> Eye {
        let top = to_mel(RATE as f32 / 2.0);
        let step = RATE as f32 / WINDOW as f32;
        let edge = |i: usize| from_mel(top * i as f32 / (BANDS + 1) as f32);
        let band = |b: usize| {
            let (from, middle, to) = (edge(b), edge(b + 1), edge(b + 2));
            let share = |k: usize| {
                let hz = k as f32 * step;
                let up = (hz - from) / (middle - from);
                let down = (to - hz) / (to - middle);
                // The same area for a wide band as for a narrow one.
                up.min(down).max(0.0) * 2.0 / (to - from)
            };
            let first = (from / step).ceil() as usize;
            let last = ((to / step).floor() as usize).min(WINDOW / 2);
            (first, (first..=last).map(share).collect())
        };
        let turned = |i: usize| -2.0 * PI * i as f32 / WINDOW as f32;
        let bell = |i: usize| 0.5 - 0.5 * (2.0 * PI * i as f32 / (WINDOW - 1) as f32).cos();
        Eye {
            window: (0..WINDOW).map(bell).collect(),
            turn: (0..WINDOW / 2)
                .flat_map(|i| [turned(i).cos(), turned(i).sin()])
                .collect(),
            bands: (0..BANDS).map(band).collect(),
        }
    }

    /// The picture of the first [`SAMPLES`] of `sound`.
    pub fn picture(&self, sound: &[f32]) -> Vec<f32> {
        assert!(sound.len() >= SAMPLES);
        let mut picture = Vec::with_capacity(MOMENTS * BANDS);
        let (mut re, mut im) = ([0.0f32; WINDOW], [0.0f32; WINDOW]);
        for moment in 0..MOMENTS {
            let sound = &sound[moment * HOP..][..WINDOW];
            for (to, (s, w)) in re.iter_mut().zip(sound.iter().zip(&self.window)) {
                *to = s * w;
            }
            im.fill(0.0);
            // SAFETY: both have WINDOW numbers and `turn` as many.
            unsafe {
                listen_fft(
                    re.as_mut_ptr(),
                    im.as_mut_ptr(),
                    WINDOW as i32,
                    self.turn.as_ptr(),
                );
            }
            for (r, i) in re.iter_mut().zip(&im).take(WINDOW / 2 + 1) {
                *r = *r * *r + i * i;
            }
            let strength = |(first, shares): &(usize, Vec<f32>)| {
                (1.0 + 10_000.0 * dot(&re[*first..], shares)).log10()
            };
            picture.extend(self.bands.iter().map(strength));
        }
        picture
    }
}

impl Default for Eye {
    fn default() -> Self {
        Eye::new()
    }
}

/// Places between two samples at which the filter is kept.
const BETWEEN: usize = 64;

/// Takes sound down (or up) to [`RATE`].
pub struct Slower {
    /// Samples of the input for one of the output.
    step: f64,
    taps: usize,
    filter: Vec<f32>,
}

impl Slower {
    pub fn new(rate: u32) -> Slower {
        let step = f64::from(rate) / f64::from(RATE);
        // As wide as the coarser of the two rates needs.
        let taps = ((24.0 * step.max(1.0)).ceil() as usize).next_multiple_of(4);
        let cut = 0.47 / step.max(1.0) as f32;
        let half = taps as f32 / 2.0;
        let mut filter = Vec::with_capacity((BETWEEN + 1) * taps);
        for place in 0..=BETWEEN {
            let from = filter.len();
            for i in 0..taps {
                let x = i as f32 - (half - 1.0) - place as f32 / BETWEEN as f32;
                let wave = if x.abs() < 1e-6 {
                    2.0 * cut
                } else {
                    (2.0 * PI * cut * x).sin() / (PI * x)
                };
                let bell = 0.5 + 0.5 * (PI * x / half).cos();
                filter.push(if x.abs() < half { wave * bell } else { 0.0 });
            }
            let sum: f32 = filter[from..].iter().sum();
            filter[from..].iter_mut().for_each(|v| *v /= sum);
        }
        Slower { step, taps, filter }
    }

    /// How many samples are needed for `n`.
    pub fn needs(&self, n: usize) -> usize {
        (n as f64 * self.step) as usize + self.taps + 1
    }

    /// `n` samples, or fewer if there are not enough.
    pub fn run(&self, sound: &[f32], n: usize) -> Vec<f32> {
        let one = |i: usize| {
            let at = i as f64 * self.step;
            let from = at as usize;
            let place = ((at - from as f64) * BETWEEN as f64).round() as usize;
            let sound = sound.get(from..from + self.taps)?;
            Some(dot(sound, &self.filter[place * self.taps..][..self.taps]))
        };
        (0..n).map_while(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * hz * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    /// The band that is strongest at the picture's middle.
    fn strongest(picture: &[f32]) -> usize {
        let row = &picture[MOMENTS / 2 * BANDS..][..BANDS];
        (0..BANDS)
            .max_by(|&a, &b| row[a].total_cmp(&row[b]))
            .unwrap()
    }

    #[test]
    fn a_tone_is_seen_in_its_band_at_any_rate() {
        let eye = Eye::new();
        for rate in [16_000, 22_050, 44_100, 48_000, 96_000] {
            let slower = Slower::new(rate);
            for hz in [220.0, 1000.0, 5000.0] {
                let sound = tone(hz, rate, slower.needs(SAMPLES));
                let sound = slower.run(&sound, SAMPLES);
                assert_eq!(sound.len(), SAMPLES, "{rate}");
                let loudest = sound.iter().fold(0.0f32, |a, b| a.max(b.abs()));
                assert!((loudest - 0.5).abs() < 0.02, "{hz} at {rate}: {loudest}");
                let band = strongest(&eye.picture(&sound));
                let expected = to_mel(hz) / to_mel(8000.0) * 97.0 - 1.0;
                assert!(
                    (band as f32 - expected).abs() <= 1.0,
                    "{hz} at {rate}: {band}"
                );
            }
        }
    }

    #[test]
    fn what_is_too_high_does_not_come_down_as_something_else() {
        let slower = Slower::new(44_100);
        let sound = slower.run(&tone(12_000.0, 44_100, slower.needs(4000)), 4000);
        let loudest = sound.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(loudest < 0.01, "{loudest}");
        assert!(slower.run(&[0.0; 10], 4000).is_empty(), "too short");
    }

    #[test]
    fn silence_is_an_empty_picture() {
        assert!(
            Eye::new()
                .picture(&[0.0; SAMPLES])
                .iter()
                .all(|&v| v == 0.0)
        );
    }
}
