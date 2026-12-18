//! Deterministic randomness.
//!
//! Every random draw in the recommender comes from a generator seeded by the
//! date, the mix slot and the track, so a mix regenerated on the same day is
//! identical. No global state, no OS entropy.
//!
//! The integer stream is the same on every platform. The float transforms
//! (`ln`, `sqrt`, `cos`, `powf`) go through the platform's maths library, so
//! the last bit can differ between the Mac and the player; a mix is
//! reproducible on one machine, not guaranteed bit-identical across two.

/// SplitMix64. Small, fast, good enough for sampling, and trivial to port.
#[derive(Debug, Clone)]
pub struct Rng(u64);

/// The SplitMix64 output function, usable on its own as a hash of one word.
pub const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Seed for one (day, slot, track, purpose) draw.
pub const fn seed(day: u32, slot: u8, track: u32, salt: u64) -> u64 {
    let a = mix64(day as u64 ^ 0x9e37_79b9_7f4a_7c15);
    let b = mix64(a ^ ((slot as u64) << 32 | track as u64));
    mix64(b ^ salt)
}

impl Rng {
    pub const fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix64(self.0)
    }

    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// Uniform in (0, 1): safe to take the logarithm of.
    pub fn open_unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) * (1.0 / (1u64 << 53) as f64)
    }

    /// Uniform integer in 0..n. `n` must be non-zero and fit in 32 bits.
    pub fn below(&mut self, n: usize) -> usize {
        // 64-bit arithmetic on purpose: `usize` is 32 bits on the player.
        (((self.next_u64() >> 32) * n as u64) >> 32) as usize
    }

    /// Standard Gumbel noise. Adding it to scores and taking the maximum
    /// samples in proportion to `exp(score)`.
    pub fn gumbel(&mut self) -> f64 {
        -(-self.open_unit().ln()).ln()
    }

    /// Standard normal, by Box–Muller.
    pub fn normal(&mut self) -> f64 {
        let u = self.open_unit();
        let v = self.unit();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }

    /// Gamma(shape, 1), by Marsaglia and Tsang. `shape` must be positive.
    pub fn gamma(&mut self, shape: f64) -> f64 {
        if shape < 1.0 {
            // Gamma(a) = Gamma(a + 1) · U^(1/a)
            return self.gamma(shape + 1.0) * self.open_unit().powf(1.0 / shape);
        }
        let d = shape - 1.0 / 3.0;
        let c = 1.0 / (9.0 * d).sqrt();
        loop {
            let x = self.normal();
            let v = 1.0 + c * x;
            if v <= 0.0 {
                continue;
            }
            let v = v * v * v;
            let u = self.open_unit();
            if u.ln() < 0.5 * x * x + d - d * v + d * v.ln() {
                return d * v;
            }
        }
    }

    /// Beta(a, b). Both parameters must be positive.
    pub fn beta(&mut self, a: f64, b: f64) -> f64 {
        let x = self.gamma(a);
        let y = self.gamma(b);
        if x + y == 0.0 { 0.5 } else { x / (x + y) }
    }

    /// Fisher–Yates shuffle.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_stream() {
        let mut a = Rng::new(seed(20_000, 2, 77, 1));
        let mut b = Rng::new(seed(20_000, 2, 77, 1));
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn seeds_differ_in_every_argument() {
        let base = seed(20_000, 2, 77, 1);
        assert_ne!(base, seed(20_001, 2, 77, 1));
        assert_ne!(base, seed(20_000, 3, 77, 1));
        assert_ne!(base, seed(20_000, 2, 78, 1));
        assert_ne!(base, seed(20_000, 2, 77, 2));
    }

    #[test]
    fn integer_stream_is_frozen() {
        // Guards the cross-platform part of determinism.
        let mut r = Rng::new(0);
        assert_eq!(r.next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(r.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    }

    #[test]
    fn unit_draws_stay_in_range() {
        let mut r = Rng::new(42);
        for _ in 0..10_000 {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            let o = r.open_unit();
            assert!(o > 0.0 && o < 1.0);
            assert!(r.below(7) < 7);
        }
    }

    fn mean(mut f: impl FnMut() -> f64, n: usize) -> f64 {
        (0..n).map(|_| f()).sum::<f64>() / n as f64
    }

    #[test]
    fn distributions_have_the_right_means() {
        let mut r = Rng::new(7);
        assert!(mean(|| r.normal(), 40_000).abs() < 0.02);
        // Gumbel mean is the Euler–Mascheroni constant.
        assert!((mean(|| r.gumbel(), 40_000) - std::f64::consts::EULER_GAMMA).abs() < 0.03);
        assert!((mean(|| r.gamma(3.0), 40_000) - 3.0).abs() < 0.05);
        assert!((mean(|| r.gamma(0.4), 40_000) - 0.4).abs() < 0.02);
        assert!((mean(|| r.beta(2.0, 6.0), 40_000) - 0.25).abs() < 0.01);
        assert!((mean(|| r.beta(0.5, 0.5), 40_000) - 0.5).abs() < 0.01);
    }

    #[test]
    fn shuffle_keeps_every_item() {
        let mut r = Rng::new(3);
        let mut v: Vec<u32> = (0..50).collect();
        r.shuffle(&mut v);
        assert_ne!(v, (0..50).collect::<Vec<_>>());
        v.sort_unstable();
        assert_eq!(v, (0..50).collect::<Vec<_>>());
    }
}
