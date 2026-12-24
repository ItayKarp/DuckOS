//! The equaliser: raises and lowers parts of the sound, before any output
//! has it.
//!
//! One filter for each band that is not in the middle, one after another.
//! They are state-variable filters (Andrew Simper's), which stay exact in
//! 32-bit numbers down to the lowest band at the highest rate, where the
//! usual kind does not, and can be changed while they run.

use dacos_ui_model::Curve;

use crate::engine::Samples;

/// The largest 24-bit sample.
const FULL: f32 = 8_388_607.0;

/// Far below anything that can be heard. The filters would otherwise fade
/// out through numbers so small that the player's processor has to be helped
/// with each of them, which is very slow.
const HUM: f32 = 1e-12;

/// How the filter of one band works, at one rate.
#[derive(Clone, Copy)]
struct Bell {
    a1: f32,
    a2: f32,
    a3: f32,
    m1: f32,
}

impl Bell {
    fn new(hz: f32, level: f32, q: f32, rate: f32) -> Bell {
        let a = 10f32.powf(level / 40.0);
        let g = (std::f32::consts::PI * hz / rate).tan();
        let k = 1.0 / (q * a);
        let a1 = 1.0 / (1.0 + g * (g + k));
        Bell {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            m1: k * (a * a - 1.0),
        }
    }

    /// How much louder it makes a pitch, as a factor, squared.
    fn raises(hz: f32, level: f32, q: f32, rate: f32, at: f32) -> f32 {
        let a = 10f32.powf(level / 40.0);
        let warped = |hz: f32| (std::f32::consts::PI * hz / rate).tan();
        let w = warped(at) / warped(hz);
        let real = (1.0 - w * w).powi(2);
        (real + (w * a / q).powi(2)) / (real + (w / (q * a)).powi(2))
    }
}

/// One channel's way through all bands: what each filter remembers.
type Memory = [[f32; 2]; 10];

/// All of a curve's filters.
#[derive(Default)]
struct Filters {
    bells: Vec<Bell>,
    /// Which of the ten each of them is, to keep its memory.
    places: Vec<usize>,
    memory: Vec<Memory>,
    /// The sound is turned down by this much before, so that what is raised
    /// has room.
    room: f32,
}

impl Filters {
    fn new(curve: &Curve, rate: u32) -> Filters {
        // Bands two octaves apart are twice as wide.
        let q = if curve.is_ten() { 1.41 } else { 0.7 };
        let rate = rate as f32;
        let mut filters = Filters::default();
        let mut raised = Vec::new();
        let bands = curve.bands().iter().zip(curve.levels());
        for (place, (&hz, &level)) in bands.enumerate() {
            let (hz, level) = (f32::from(hz), f32::from(level));
            // A file with a low rate has nothing up there.
            if level != 0.0 && hz < rate * 0.45 {
                filters.bells.push(Bell::new(hz, level, q, rate));
                filters.places.push(place);
                raised.push((hz, level));
            }
        }
        // The most that all of them together raise any pitch: looked for at
        // twelve places in every octave.
        let mut most = 1.0f32;
        let mut at = 20.0f32;
        while at < rate * 0.49 {
            let all = raised.iter();
            let here = all.map(|&(hz, level)| Bell::raises(hz, level, q, rate, at));
            most = most.max(here.product());
            at *= 1.059_463;
        }
        filters.room = 1.0 / most.sqrt();
        filters
    }

    fn run(&mut self, block: &mut [i32], channels: usize) {
        self.memory.resize(channels, Memory::default());
        let room = self.room;
        for (channel, memory) in self.memory.iter_mut().enumerate() {
            let mut state = [[0.0f32; 2]; 10];
            for (state, &place) in state.iter_mut().zip(&self.places) {
                *state = memory[place];
            }
            let each = block[channel..].iter_mut().step_by(channels);
            for (n, sample) in each.enumerate() {
                let hum = if n & 8 == 0 { HUM } else { -HUM };
                let mut v = *sample as f32 * room + hum;
                for (bell, state) in self.bells.iter().zip(&mut state) {
                    let v3 = v - state[1];
                    let v1 = bell.a1 * state[0] + bell.a2 * v3;
                    let v2 = state[1] + bell.a2 * state[0] + bell.a3 * v3;
                    state[0] = 2.0 * v1 - state[0];
                    state[1] = 2.0 * v2 - state[1];
                    v += bell.m1 * v1;
                }
                *sample = (v + 0.5f32.copysign(v)).clamp(-FULL, FULL) as i32;
            }
            *memory = Memory::default();
            for (state, &place) in state.iter().zip(&self.places) {
                memory[place] = *state;
            }
        }
    }
}

pub struct Equalizer {
    /// Nothing: it is to leave the sound alone, and can go once it does.
    curve: Option<Curve>,
    /// Whether the memory is that of ten bands.
    ten: bool,
    /// The curve is another one since the last block.
    changed: bool,
    rate: u32,
    channels: usize,
    filters: Filters,
    out: Vec<i32>,
    before: Vec<i32>,
}

impl Equalizer {
    pub fn new(curve: Curve) -> Equalizer {
        Equalizer {
            curve: Some(curve),
            ten: curve.is_ten(),
            changed: true,
            rate: 0,
            channels: 0,
            filters: Filters::default(),
            out: Vec::new(),
            before: Vec::new(),
        }
    }

    /// Another curve from here on, or none. The sound goes on.
    pub fn set(&mut self, curve: Option<Curve>) {
        self.curve = curve;
        self.changed = true;
    }

    /// It does nothing any more, and can be taken away without being heard.
    pub fn has_ended(&self) -> bool {
        self.curve.is_none() && !self.changed
    }

    /// The block with the curve put on it, as 24-bit samples: a 16-bit song
    /// that is turned down would otherwise lose its quietest parts.
    ///
    /// The first block after a change goes over from the sound as it was. A
    /// step, however small, would be a click.
    pub fn shape(&mut self, samples: Samples<'_>, rate: u32, channels: usize) -> Samples<'_> {
        self.out.clear();
        match samples {
            Samples::S16(block) => {
                self.out.extend(block.iter().map(|&s| i32::from(s) << 8));
            }
            Samples::S24(block) => self.out.extend_from_slice(block),
        }
        let same = (rate, channels) == (self.rate, self.channels);
        let mut old = None;
        if std::mem::take(&mut self.changed) || !same {
            let curve = self.curve.unwrap_or(Curve::FLAT);
            let mut new = Filters::new(&curve, rate);
            if self.rate == 0 {
                // It begins, maybe in the middle of a song.
                old = Some(Filters::new(&Curve::FLAT, rate));
            } else if same {
                if curve.is_ten() == self.ten {
                    new.memory.clone_from(&self.filters.memory);
                }
                old = Some(std::mem::take(&mut self.filters));
            }
            self.filters = new;
            self.ten = curve.is_ten();
            (self.rate, self.channels) = (rate, channels);
        }
        if let Some(mut old) = old {
            self.before.clone_from(&self.out);
            old.run(&mut self.before, channels);
            self.filters.run(&mut self.out, channels);
            let step = 1.0 / (self.out.len() / channels).max(1) as f32;
            let frames = self.out.chunks_mut(channels);
            for (n, (new, old)) in frames.zip(self.before.chunks(channels)).enumerate() {
                let way = n as f32 * step;
                for (new, &old) in new.iter_mut().zip(old) {
                    *new = old + ((*new - old) as f32 * way) as i32;
                }
            }
        } else {
            self.filters.run(&mut self.out, channels);
        }
        Samples::S24(&self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(ten: bool, levels: &[i8]) -> Curve {
        let mut curve = Curve::FLAT;
        if ten {
            curve = curve.other();
        }
        for (band, &level) in levels.iter().enumerate() {
            curve.set(band, level);
        }
        curve
    }

    /// How much louder a tone of this pitch comes out, in decibels, once the
    /// filters have settled.
    fn louder(curve: Curve, rate: u32, hz: f64) -> f64 {
        let mut eq = Equalizer::new(curve);
        let tone: Vec<i32> = (0..rate as usize)
            .flat_map(|n| {
                let turn = std::f64::consts::TAU * hz * n as f64 / f64::from(rate);
                let s = (turn.sin() * 2_000_000.0) as i32;
                [s, s]
            })
            .collect();
        let mut out = Vec::new();
        for block in tone.chunks(8192) {
            let Samples::S24(block) = eq.shape(Samples::S24(block), rate, 2) else {
                panic!("always 24 bits");
            };
            out.extend_from_slice(block);
        }
        let power = |all: &[i32]| -> f64 {
            all[all.len() / 2..]
                .iter()
                .map(|&s| f64::from(s).powi(2))
                .sum()
        };
        10.0 * (power(&out) / power(&tone)).log10()
    }

    #[test]
    fn each_band_does_what_it_says_at_every_rate() {
        for rate in [44_100, 96_000, 192_000] {
            for (ten, count) in [(false, 5), (true, 10)] {
                for band in 0..count {
                    let mut levels = vec![0; count];
                    levels[band] = -6;
                    let curve = curve(ten, &levels);
                    let hz = f64::from(curve.bands()[band]);
                    let got = louder(curve, rate, hz);
                    assert!((got + 6.0).abs() < 0.1, "{rate} {hz}: {got}");
                }
            }
        }
    }

    #[test]
    fn what_is_raised_has_room() {
        // The raised pitch stays as loud as it was, and the rest goes down.
        let up = curve(false, &[6, 0, 0, 0, 0]);
        let (bass, rest) = (louder(up, 44_100, 60.0), louder(up, 44_100, 5_000.0));
        assert!(bass.abs() < 0.1, "{bass}");
        assert!((rest + 6.0).abs() < 0.1, "{rest}");
        // Neighbours add up, and there is room for that too.
        let all = curve(true, &[6; 10]);
        for hz in [45.0, 700.0, 3_000.0] {
            let got = louder(all, 44_100, hz);
            assert!(got < 0.1, "{hz}: {got}");
        }
    }

    #[test]
    fn a_flat_curve_leaves_every_sample_alone() {
        let song: Vec<i16> = (0..4096)
            .map(|n| (n * 7919 % 65_536 - 32_768) as i16)
            .collect();
        let mut eq = Equalizer::new(Curve::FLAT);
        let Samples::S24(out) = eq.shape(Samples::S16(&song), 44_100, 2) else {
            panic!("always 24 bits");
        };
        let as_was = |(&out, &was): (&i32, &i16)| out == (i32::from(was) << 8).max(-8_388_607);
        assert!(out.iter().zip(&song).all(as_was));
    }

    #[test]
    fn a_change_makes_no_click() {
        // A loud low tone, while the curve becomes another one: a slider
        // that moves by one, another preset, ten bands, none, and one again.
        let up = curve(false, &[3, 0, 0, 0, 0]);
        let changes = [
            Some(up),
            Some(curve(false, &[-6, 0, 3, 0, 0])),
            Some(up.other()),
            None,
            Some(up),
        ];
        let (rate, block) = (44_100u32, 1152usize);
        let mut eq = Equalizer::new(curve(false, &[2, 0, 0, 0, 0]));
        let (mut last, mut most) = (0i32, 0i32);
        for part in 0..120 {
            if part % 20 == 19 {
                eq.set(changes[part / 20 % changes.len()]);
                assert!(!eq.has_ended());
            }
            let tone: Vec<i32> = (0..block)
                .flat_map(|n| {
                    let n = (part * block + n) as f64;
                    let turn = std::f64::consts::TAU * 60.0 * n / f64::from(rate);
                    [(turn.sin() * 4_000_000.0) as i32; 2]
                })
                .collect();
            let Samples::S24(out) = eq.shape(Samples::S24(&tone), rate, 2) else {
                panic!("always 24 bits");
            };
            for frame in out.chunks(2) {
                assert_eq!(frame[0], frame[1]);
                most = most.max((frame[0] - last).abs());
                last = frame[0];
            }
            assert_eq!(eq.has_ended(), (79..99).contains(&part), "{part}");
        }
        // The steepest step of the tone itself is 34 194.
        assert!(most < 40_000, "{most}");
    }
}
