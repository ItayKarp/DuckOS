//! Sound made to fit an output that takes one shape only.
//!
//! The DAC is opened at each file's own rate and width, and nothing in
//! between touches the samples. A Bluetooth link is the opposite: the two
//! ends agree one rate and one width when they connect (16 bits, two
//! channels, usually 44.1 kHz), and every file has to be brought to that.
//! It also has no volume control of ours at the far end, so the level is set
//! here, by scaling.
//!
//! What this does, in order: mixes the channels to the number wanted, changes
//! the rate if it differs (a windowed-sinc filter, so that what the new rate
//! cannot hold is removed and not folded back as noise), applies the gain,
//! and rounds to 16 bits with a little noise added (dither) so that quiet
//! passages do not turn into distortion.
//!
//! A 16-bit file at the output's own rate, played at full level, goes
//! through untouched, sample for sample.

use std::sync::OnceLock;

use crate::engine::Samples;

/// Zero crossings of the filter on each side of its centre. More is a
/// steeper filter and more arithmetic; at 24, going from 48 kHz to 44.1 kHz
/// the filter falls between about 18 and 23 kHz.
const ZEROS: usize = 24;
/// Points of the filter kept for each zero crossing; values between them
/// are read off a straight line.
const POINTS: usize = 128;
/// Where the filter cuts, as a share of the lower of the two rates' limits.
const CUT: f64 = 0.93;

/// Frames to change the rate of at a time, then wait until they are wanted.
///
/// A block of a FLAC file is 4,096 frames: 6 ms of work on the player in one
/// go, which made a frame of the screen late now and then. In pieces the
/// work is spread over the time the block plays for.
pub const PIECE: usize = 1024;

/// An output frame falls on an input frame or at one of a few places between
/// two (160 for 44.1 to 48 kHz), and at each place the filter's weights are
/// always the same ones. Up to this many places they are worked out once.
/// The usual rates need 160 at the most.
const PLACES: u64 = 640;

/// The filter for distances from 0 to `ZEROS`, `POINTS` to the unit.
fn filter() -> &'static [f32] {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=ZEROS * POINTS + 1)
            .map(|n| {
                let t = n as f64 / POINTS as f64;
                if t >= ZEROS as f64 {
                    return 0.0;
                }
                let x = std::f64::consts::PI * t;
                let sinc = if n == 0 { 1.0 } else { x.sin() / x };
                // A Blackman window over the whole filter.
                let w = std::f64::consts::PI * t / ZEROS as f64;
                let window = 0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
                (sinc * window) as f32
            })
            .collect()
    })
}

/// Changes the rate of interleaved frames.
struct Resampler {
    channels: usize,
    /// The two rates, with what they have in common divided out.
    from: u64,
    to: u64,
    /// The filter's cut-off as a share of the input's limit.
    cut: f32,
    /// Input frames the filter reaches on each side.
    half: usize,
    /// The weights of the input frames around an output frame, `2 * half`
    /// of them for each place between two input frames it can fall on.
    /// Empty if there are too many such places to keep.
    weights: Vec<f32>,
    /// Room for one such set, when they are not kept.
    set: Vec<f32>,
    /// Input not finished with yet, interleaved.
    kept: Vec<f32>,
    /// Output frames made so far. Where the next one falls in the input is
    /// worked out from this in whole numbers, so that it does not drift and
    /// does not depend on how the input was cut into blocks.
    made: u64,
    /// Input frames already dropped from the front of `kept`, counting the
    /// silence it starts with.
    dropped: u64,
    frame: Vec<f32>,
}

fn common(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { common(b, a % b) }
}

/// The weights for an output frame that falls `part` of the way from one
/// input frame to the next.
fn weigh(part: f32, cut: f32, half: usize, set: &mut [f32]) {
    let table = filter();
    let scale = cut * POINTS as f32;
    for (n, weight) in set.iter_mut().enumerate() {
        let distance = (n as f32 - (half as f32 - 1.0) - part).abs() * scale;
        let slot = distance as usize;
        *weight = if slot >= ZEROS * POINTS {
            0.0
        } else {
            let between = distance - slot as f32;
            (table[slot] + (table[slot + 1] - table[slot]) * between) * cut
        };
    }
}

impl Resampler {
    fn new(from: u32, to: u32, channels: usize) -> Resampler {
        let cut = CUT * (f64::from(to) / f64::from(from)).min(1.0);
        let half = (ZEROS as f64 / cut).ceil() as usize;
        let cut = cut as f32;
        let (from, to) = (u64::from(from), u64::from(to));
        let shared = common(from, to);
        let (from, to) = (from / shared, to / shared);
        let mut weights = Vec::new();
        if to <= PLACES {
            weights.resize(to as usize * 2 * half, 0.0);
            for (place, set) in weights.chunks_exact_mut(2 * half).enumerate() {
                weigh(place as f32 / to as f32, cut, half, set);
            }
        }
        Resampler {
            channels,
            from,
            to,
            cut,
            half,
            weights,
            set: vec![0.0; 2 * half],
            // Silence before the first sample, for the filter to reach into.
            kept: vec![0.0; half * channels],
            made: 0,
            dropped: 0,
            frame: vec![0.0; channels],
        }
    }

    fn push(&mut self, frame: &[f32]) {
        self.kept.extend_from_slice(frame);
    }

    /// Hands out every output frame the input so far is enough for.
    ///
    /// This runs for every sample that goes to Bluetooth headphones, on a
    /// small processor that draws the screen at the same time. Working the
    /// weights out for each frame anew took 59% of it.
    fn pull(&mut self, mut out: impl FnMut(&[f32])) {
        let frames = self.kept.len() / self.channels;
        let reach = 2 * self.half;
        loop {
            // The output frame's place in the input: a whole frame and a
            // part of one. `kept` starts `half` frames before the input.
            let place = self.made * self.from;
            let centre = (place / self.to + self.half as u64 - self.dropped) as usize;
            if centre + self.half >= frames {
                break;
            }
            let part = place % self.to;
            let weights = if self.weights.is_empty() {
                let part = part as f32 / self.to as f32;
                weigh(part, self.cut, self.half, &mut self.set);
                &self.set[..]
            } else {
                &self.weights[part as usize * reach..][..reach]
            };
            let first = (centre + 1 - self.half) * self.channels;
            let input = &self.kept[first..][..reach * self.channels];
            if let [left, right] = &mut self.frame[..] {
                // Two sums for each side, so that one need not wait for the
                // other to be added up.
                let mut sums = [0.0f32; 4];
                let pairs = weights.as_chunks::<2>().0.iter();
                for ([w, x], [a, b, c, d]) in pairs.zip(input.as_chunks::<4>().0) {
                    sums[0] += a * w;
                    sums[1] += b * w;
                    sums[2] += c * x;
                    sums[3] += d * x;
                }
                *left = sums[0] + sums[2];
                *right = sums[1] + sums[3];
            } else {
                self.frame.fill(0.0);
                for (weight, frame) in weights.iter().zip(input.chunks_exact(self.channels)) {
                    for (sum, sample) in self.frame.iter_mut().zip(frame) {
                        *sum += sample * weight;
                    }
                }
            }
            out(&self.frame);
            self.made += 1;
        }
        // Forget what the filter can no longer reach.
        let centre = (self.made * self.from / self.to + self.half as u64 - self.dropped) as usize;
        let done = centre.saturating_sub(self.half);
        if done > 0 {
            self.kept.drain(..done * self.channels);
            self.dropped += done as u64;
        }
    }
}

/// Brings blocks of samples to 16 bits at a set rate and channel count, at a
/// gain. See the module's description.
pub struct Converter {
    from_channels: usize,
    to_channels: usize,
    resampler: Option<Resampler>,
    gain: f32,
    /// On top of it, for the left and the right side.
    sides: [f32; 2],
    /// State of the noise for dither.
    noise: u32,
    frame: Vec<f32>,
}

impl Converter {
    pub fn new(from_rate: u32, from_channels: u16, to_rate: u32, to_channels: u16) -> Converter {
        let to_channels = usize::from(to_channels.max(1));
        Converter {
            from_channels: usize::from(from_channels.max(1)),
            to_channels,
            resampler: (from_rate != to_rate && from_rate > 0 && to_rate > 0)
                .then(|| Resampler::new(from_rate, to_rate, to_channels)),
            gain: 1.0,
            sides: [1.0; 2],
            noise: 0x2545_f491,
            frame: vec![0.0; to_channels],
        }
    }

    /// 1.0 is the file's own level, 0.0 silence.
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
    }

    /// How loud the left and the right side are, of that. Sound that goes
    /// out in one channel has no sides.
    pub fn set_sides(&mut self, sides: [f32; 2]) {
        if self.to_channels == 2 {
            self.sides = sides.map(|side| side.clamp(0.0, 1.0));
        }
    }

    /// The level of each side.
    fn gains(&self) -> [f32; 2] {
        self.sides.map(|side| side * self.gain)
    }

    /// Whether the rate is being changed.
    pub fn resamples(&self) -> bool {
        self.resampler.is_some()
    }

    /// Samples to convert at a time: [`PIECE`] frames of the input.
    pub fn piece(&self) -> usize {
        PIECE * self.from_channels
    }

    /// One frame of the input as the channels wanted, each from -1 to 1.
    fn mix(&mut self, sample: impl Fn(usize) -> f32) {
        match (self.from_channels, self.to_channels) {
            (from, to) if from == to => {
                for (n, out) in self.frame.iter_mut().enumerate() {
                    *out = sample(n);
                }
            }
            (1, _) => self.frame.fill(sample(0)),
            (_, 1) => self.frame[0] = (sample(0) + sample(1)) * 0.5,
            // More channels than wanted: the front pair, or what there is.
            (from, _) => {
                for (n, out) in self.frame.iter_mut().enumerate() {
                    *out = if n < from { sample(n) } else { 0.0 };
                }
            }
        }
    }

    /// Adds `samples`, converted, to the end of `out`.
    pub fn convert(&mut self, samples: Samples<'_>, out: &mut Vec<i16>) {
        let gains = self.gains();
        // Nothing to do to it: every sample goes through as it is.
        if let Samples::S16(block) = samples
            && self.resampler.is_none()
            && gains == [1.0; 2]
            && self.from_channels == self.to_channels
        {
            out.extend_from_slice(block);
            return;
        }
        // 16-bit sound at its own level and rate needs no rounding, so no
        // dither either, whatever is done to its channels.
        let exact =
            matches!(samples, Samples::S16(_)) && self.resampler.is_none() && gains == [1.0; 2];
        let frames = samples.len() / self.from_channels;
        for n in 0..frames {
            let first = n * self.from_channels;
            match samples {
                Samples::S16(block) => self.mix(|c| f32::from(block[first + c]) / 32_768.0),
                Samples::S24(block) => self.mix(|c| block[first + c] as f32 / 8_388_608.0),
            }
            match self.resampler.as_mut() {
                Some(resampler) => resampler.push(&self.frame),
                None => emit(&self.frame, gains, exact, &mut self.noise, out),
            }
        }
        self.pull(out);
    }

    /// Writes out what the rate change was still holding back: call at the
    /// end of a track.
    pub fn flush(&mut self, out: &mut Vec<i16>) {
        if let Some(resampler) = self.resampler.as_mut() {
            let silence = vec![0.0; resampler.channels];
            for _ in 0..resampler.half {
                resampler.push(&silence);
            }
        }
        self.pull(out);
    }

    fn pull(&mut self, out: &mut Vec<i16>) {
        let (gains, noise) = (self.gains(), &mut self.noise);
        if let Some(resampler) = self.resampler.as_mut() {
            resampler.pull(|frame| emit(frame, gains, false, noise, out));
        }
    }
}

/// Puts the two channels of a block together, and gives both the same.
#[derive(Default)]
pub struct Mono {
    narrow: Vec<i16>,
    wide: Vec<i32>,
}

impl Mono {
    /// The block with half of each side in both. It cannot get louder than
    /// the louder side was, so nothing is cut off.
    pub fn mix(&mut self, samples: Samples<'_>) -> Samples<'_> {
        match samples {
            Samples::S16(block) => {
                self.narrow.clear();
                self.narrow
                    .extend(block.as_chunks::<2>().0.iter().flat_map(|f| {
                        let half = middle(f[0].into(), f[1].into()) as i16;
                        [half, half]
                    }));
                Samples::S16(&self.narrow)
            }
            Samples::S24(block) => {
                self.wide.clear();
                self.wide
                    .extend(block.as_chunks::<2>().0.iter().flat_map(|f| {
                        let half = middle(f[0], f[1]);
                        [half, half]
                    }));
                Samples::S24(&self.wide)
            }
        }
    }
}

/// Half way between two samples. Between two whole numbers it is the even
/// one: up as often as down, so that the sound does not lean to one side.
fn middle(left: i32, right: i32) -> i32 {
    let sum = left + right;
    let down = sum >> 1;
    down + (sum & down & 1)
}

/// A number from -0.5 to 0.5, evenly spread.
pub(crate) fn spread(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / 16_777_216.0 - 0.5
}

fn emit(frame: &[f32], gains: [f32; 2], exact: bool, noise: &mut u32, out: &mut Vec<i16>) {
    for (n, &sample) in frame.iter().enumerate() {
        let mut value = sample * gains[n & 1] * 32_768.0;
        if !exact {
            // Two evenly spread numbers added: noise of a triangular spread,
            // one step wide each side, which is what makes rounding harmless.
            value += spread(noise) + spread(noise);
        }
        // To the nearest; `round` is a slow call on the player.
        let nearest = (value + 0.5f32.copysign(value)) as i32;
        out.push(nearest.clamp(-32_768, 32_767) as i16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, seconds: f64, level: f64) -> Vec<i16> {
        let frames = (f64::from(rate) * seconds) as usize;
        (0..frames)
            .flat_map(|n| {
                let v = (2.0 * std::f64::consts::PI * hz * n as f64 / f64::from(rate)).sin();
                let s = (v * level * 32_767.0) as i16;
                [s, s]
            })
            .collect()
    }

    /// The level of the left channel, 1.0 being a full-scale sine, over the
    /// middle of the block (the ends hold the filter's run-in).
    fn level(stereo: &[i16]) -> f64 {
        let left: Vec<f64> = stereo.chunks(2).map(|f| f64::from(f[0])).collect();
        let middle = &left[left.len() / 4..left.len() * 3 / 4];
        let power = middle.iter().map(|v| v * v).sum::<f64>() / middle.len() as f64;
        power.sqrt() * std::f64::consts::SQRT_2 / 32_767.0
    }

    /// How much of `stereo`'s left channel is a tone of `hz`.
    fn at(stereo: &[i16], rate: u32, hz: f64) -> f64 {
        let left: Vec<f64> = stereo.chunks(2).map(|f| f64::from(f[0])).collect();
        let middle = &left[left.len() / 4..left.len() * 3 / 4];
        let (mut sin, mut cos) = (0.0, 0.0);
        for (n, v) in middle.iter().enumerate() {
            let phase = 2.0 * std::f64::consts::PI * hz * n as f64 / f64::from(rate);
            sin += v * phase.sin();
            cos += v * phase.cos();
        }
        2.0 * (sin * sin + cos * cos).sqrt() / middle.len() as f64 / 32_767.0
    }

    fn through(converter: &mut Converter, input: &[i16], block: usize) -> Vec<i16> {
        let mut out = Vec::new();
        for part in input.chunks(block) {
            converter.convert(Samples::S16(part), &mut out);
        }
        converter.flush(&mut out);
        out
    }

    #[test]
    fn sound_already_in_the_right_shape_is_not_touched() {
        let input = tone(44_100, 1_000.0, 0.05, 0.8);
        let mut converter = Converter::new(44_100, 2, 44_100, 2);
        assert!(!converter.resamples());
        assert_eq!(through(&mut converter, &input, 4096), input);
    }

    #[test]
    fn one_channel_becomes_two_and_two_become_one() {
        let mut out = Vec::new();
        Converter::new(44_100, 1, 44_100, 2).convert(Samples::S16(&[5, -7]), &mut out);
        assert_eq!(out, [5, 5, -7, -7]);
        let mut out = Vec::new();
        Converter::new(44_100, 2, 44_100, 1).convert(Samples::S16(&[100, 300, -40, -60]), &mut out);
        assert_eq!(out, [200, -50]);
    }

    #[test]
    fn the_gain_sets_the_level_and_nothing_is_silence() {
        let input = tone(44_100, 1_000.0, 0.2, 0.8);
        let mut converter = Converter::new(44_100, 2, 44_100, 2);
        converter.set_gain(0.25);
        let quarter = level(&through(&mut converter, &input, 4096));
        assert!((quarter - 0.2).abs() < 0.002, "{quarter}");
        converter.set_gain(0.0);
        let silent = through(&mut converter, &input, 4096);
        // Dither is still there: a step either way, and no more.
        assert!(silent.iter().all(|s| s.abs() <= 1), "silence is silence");
    }

    #[test]
    fn both_sides_together_are_in_both() {
        let mut mono = Mono::default();
        let narrow = [
            100,
            300,
            -40,
            -60,
            i16::MAX,
            i16::MAX,
            i16::MIN,
            i16::MIN,
            8,
            0,
        ];
        let Samples::S16(out) = mono.mix(Samples::S16(&narrow)) else {
            panic!("as wide as it was");
        };
        let (max, min) = (i16::MAX, i16::MIN);
        assert_eq!(out, [200, 200, -50, -50, max, max, min, min, 4, 4]);
        let wide = [8_388_607, 8_388_607, -8_388_608, 0];
        let Samples::S24(out) = mono.mix(Samples::S24(&wide)) else {
            panic!("as wide as it was");
        };
        assert_eq!(out, [8_388_607, 8_388_607, -4_194_304, -4_194_304]);
        // Between two numbers it goes up as often as down.
        let off: i32 = (-50..50).map(|n| 2 * middle(n, n + 1) - (2 * n + 1)).sum();
        assert_eq!(off, 0);
    }

    #[test]
    fn one_side_is_made_quieter_and_the_other_is_as_it_was() {
        let input = tone(44_100, 1_000.0, 0.2, 0.8);
        let swapped =
            |out: &[i16]| -> Vec<i16> { out.chunks(2).flat_map(|f| [f[1], f[0]]).collect() };
        // At the file's own rate, and with the rate changed.
        for to in [44_100, 48_000] {
            let mut converter = Converter::new(44_100, 2, to, 2);
            converter.set_sides([0.5, 1.0]);
            let out = through(&mut converter, &input, 4096);
            let (left, right) = (level(&out), level(&swapped(&out)));
            assert!((left - 0.4).abs() < 0.004, "{left}");
            assert!((right - 0.8).abs() < 0.004, "{right}");
        }
        // Off is off; both as they were, nothing is touched.
        let mut converter = Converter::new(44_100, 2, 44_100, 2);
        converter.set_sides([1.0, 0.0]);
        let out = through(&mut converter, &input, 4096);
        assert!(out.chunks(2).all(|f| f[1].abs() <= 1));
        converter.set_sides([1.0, 1.0]);
        assert_eq!(through(&mut converter, &input, 4096), input);
        // A speaker with one channel plays both, whatever the balance.
        let mut one = Converter::new(44_100, 2, 44_100, 1);
        let as_it_was = through(&mut one, &input, 4096);
        one.set_sides([0.0, 1.0]);
        assert_eq!(through(&mut one, &input, 4096), as_it_was);
    }

    #[test]
    fn wide_samples_are_brought_to_sixteen_bits() {
        let wide = [8_388_607, -8_388_608, 256 * 100, -256 * 100];
        let mut out = Vec::new();
        Converter::new(96_000, 2, 96_000, 2).convert(Samples::S24(&wide), &mut out);
        for (got, want) in out.iter().zip([32_767, -32_768, 100, -100]) {
            assert!((i32::from(*got) - want).abs() <= 1, "{got} for {want}");
        }
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_level_through_a_change_of_rate() {
        for (from, to) in [(48_000, 44_100), (44_100, 48_000), (96_000, 44_100)] {
            let input = tone(from, 1_000.0, 0.5, 0.5);
            let mut converter = Converter::new(from, 2, to, 2);
            assert!(converter.resamples());
            // Odd block sizes: the result must not depend on where blocks end.
            let out = through(&mut converter, &input, 2 * 1237);
            let frames = out.len() / 2;
            let wanted = (0.5 * f64::from(to)) as usize;
            assert!(
                frames.abs_diff(wanted) <= 2,
                "{from} to {to}: {frames} frames"
            );
            let found = at(&out, to, 1_000.0);
            assert!(
                (found - 0.5).abs() < 0.005,
                "{from} to {to}: {found} at 1 kHz"
            );
            let all = level(&out);
            assert!((all - 0.5).abs() < 0.005, "{from} to {to}: {all} in all");
        }
    }

    #[test]
    fn the_same_sound_comes_out_however_it_is_cut_into_blocks() {
        let input = tone(48_000, 3_000.0, 0.1, 0.5);
        let whole = through(
            &mut Converter::new(48_000, 2, 44_100, 2),
            &input,
            input.len(),
        );
        let pieces = through(&mut Converter::new(48_000, 2, 44_100, 2), &input, 2 * 331);
        assert_eq!(whole.len(), pieces.len());
        // The dither differs by where it falls; the sound does not.
        for (a, b) in whole.iter().zip(&pieces) {
            assert!((i32::from(*a) - i32::from(*b)).abs() <= 3);
        }
    }

    #[test]
    fn a_block_in_pieces_is_the_whole_block() {
        let block: Vec<i16> = (0..2 * 4096 + 2 * 100).map(|n| n as i16).collect();
        let converter = Converter::new(44_100, 2, 48_000, 2);
        let mut joined = Vec::new();
        let mut lengths = Vec::new();
        for piece in Samples::S16(&block).pieces(converter.piece()) {
            let Samples::S16(samples) = piece else {
                panic!("another width");
            };
            lengths.push(samples.len());
            joined.extend_from_slice(samples);
        }
        assert_eq!(joined, block);
        assert_eq!(lengths, [2048, 2048, 2048, 2048, 200]);
        assert_eq!(Samples::S24(&[]).pieces(2048).count(), 0);
    }

    #[test]
    fn rates_with_too_many_places_to_keep_come_out_right_too() {
        let (from, to) = (44_100, 47_999);
        let mut converter = Converter::new(from, 2, to, 2);
        assert!(converter.resampler.as_ref().unwrap().weights.is_empty());
        let out = through(&mut converter, &tone(from, 1_000.0, 0.5, 0.5), 4096);
        assert!((at(&out, to, 1_000.0) - 0.5).abs() < 0.005);
        // The usual ones are kept.
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (192_000, 44_100)] {
            let kept = Resampler::new(from, to, 2);
            assert!(!kept.weights.is_empty(), "{from} to {to}");
        }
    }

    #[test]
    fn what_the_new_rate_cannot_hold_is_removed_not_folded_back() {
        // 30 kHz in a 96 kHz file would come back as 14.1 kHz at 44.1 kHz.
        let input = tone(96_000, 30_000.0, 0.5, 0.5);
        let out = through(&mut Converter::new(96_000, 2, 44_100, 2), &input, 8192);
        let left = level(&out);
        assert!(left < 0.5 / 1_000.0, "{left} left of a 0.5 tone");
        // And 15 kHz, which it can hold, is kept.
        let input = tone(96_000, 15_000.0, 0.5, 0.5);
        let out = through(&mut Converter::new(96_000, 2, 44_100, 2), &input, 8192);
        let kept = at(&out, 44_100, 15_000.0);
        assert!((kept - 0.5).abs() < 0.01, "{kept} of a 0.5 tone at 15 kHz");
    }
}
