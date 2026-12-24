//! One song fading out under the next one, which fades in.
//!
//! The two are added with shares that make up one whole at every moment, so
//! two loud songs together cannot get louder than the louder of them, and
//! nothing is cut off.

use crate::convert::spread;
use crate::decode::Decoder;
use crate::engine::Samples;

/// The song that goes, and how far it is on its way out.
pub(crate) struct Crossfade {
    leaving: Decoder,
    channels: usize,
    /// Decoded and not used yet: blocks of the two songs differ in length.
    held: Vec<i32>,
    used: usize,
    /// Frames of the fade that are over, of how many.
    at: u32,
    length: u32,
    /// The song that goes has no more sound, or cannot be read.
    dry: bool,
    noise: u32,
    narrow: Vec<i16>,
    wide: Vec<i32>,
}

impl Crossfade {
    /// `leaving` is to be gone after `length` frames.
    pub fn new(leaving: Decoder, length: u32) -> Crossfade {
        Crossfade {
            channels: usize::from(leaving.format().channels.max(1)),
            leaving,
            held: Vec::new(),
            used: 0,
            at: 0,
            length,
            dry: false,
            noise: 0x9e37_79b9,
            narrow: Vec::new(),
            wide: Vec::new(),
        }
    }

    pub fn has_ended(&self) -> bool {
        self.at >= self.length
    }

    /// Has at least `len` samples of the song that goes, or all there are.
    fn hold(&mut self, len: usize) {
        self.held.drain(..self.used);
        self.used = 0;
        while !self.dry && self.held.len() < len {
            match self.leaving.next_block() {
                Ok(Some(Samples::S16(block))) => {
                    self.held.extend(block.iter().map(|&s| i32::from(s)));
                }
                Ok(Some(Samples::S24(block))) => self.held.extend_from_slice(block),
                // It ends a little sooner than it said. It is quiet by now.
                Ok(None) | Err(_) => self.dry = true,
            }
        }
    }

    /// The block of the song that comes with the one that goes under it.
    /// Both have the same rate, channels and width.
    pub fn mix(&mut self, coming: Samples<'_>) -> Samples<'_> {
        let channels = self.channels;
        let left = (self.length - self.at.min(self.length)) as usize;
        let frames = (coming.len() / channels).min(left);
        self.hold(frames * channels);
        let going = self.held.iter().copied().chain(std::iter::repeat(0));
        let (from, step) = (self.at as f32, 1.0 / self.length.max(1) as f32);
        // How much of the one that comes, by the sample.
        let share = move |n: usize| (from + (n / channels) as f32) * step;
        let faded = frames * channels;
        self.at += frames as u32;
        self.used = faded.min(self.held.len());
        match coming {
            Samples::S16(block) => {
                let (under, after) = block.split_at(faded);
                let noise = &mut self.noise;
                self.narrow.clear();
                let both = under.iter().zip(going).enumerate();
                self.narrow.extend(both.map(|(n, (&new, old))| {
                    let sum = between(old as f32, f32::from(new), share(n));
                    // Noise of one step each side makes the rounding harmless.
                    let sum = sum + spread(noise) + spread(noise);
                    whole(sum).clamp(-32_768, 32_767) as i16
                }));
                self.narrow.extend_from_slice(after);
                Samples::S16(&self.narrow)
            }
            Samples::S24(block) => {
                let (under, after) = block.split_at(faded);
                self.wide.clear();
                let both = under.iter().zip(going).enumerate();
                self.wide.extend(both.map(|(n, (&new, old))| {
                    whole(between(old as f32, new as f32, share(n))).clamp(-8_388_608, 8_388_607)
                }));
                self.wide.extend_from_slice(after);
                Samples::S24(&self.wide)
            }
        }
    }
}

fn between(old: f32, new: f32, share: f32) -> f32 {
    old * (1.0 - share) + new * share
}

/// To the nearest; `round` is a slow call on the player.
fn whole(value: f32) -> i32 {
    (value + 0.5f32.copysign(value)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// What a fade takes beside the decoding of two songs.
    /// `cargo test --release -p dacos-audio -- --ignored --nocapture fade_takes`
    #[test]
    #[ignore = "a measurement"]
    fn what_a_fade_takes() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tone.mp3");
        let block: Vec<i16> = (0..2 * 4096).map(|n| (n * 7919 % 20_000) as i16).collect();
        let mut fade = Crossfade::new(Decoder::open(file.as_ref()).unwrap(), u32::MAX);
        fade.dry = true;
        fade.channels = 2;
        let begun = Instant::now();
        let blocks = 2_000;
        for _ in 0..blocks {
            fade.held = vec![1_000; block.len()];
            fade.used = 0;
            std::hint::black_box(fade.mix(Samples::S16(&block)));
        }
        let played = f64::from(blocks) * 4096.0 / 44_100.0;
        let share = begun.elapsed().as_secs_f64() / played * 100.0;
        println!("mixing takes {share:.2}% of the processor at 44.1 kHz");
    }
}
