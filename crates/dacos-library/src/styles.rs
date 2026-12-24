//! What kind of music a song is, from how it sounds.
//!
//! The numbers kept of a song ([`crate::Sounds`]) lie along the directions in
//! which the network that listened to it tells 400 styles apart, so the
//! styles can be read back from them with one small table. Each style belongs
//! to a kind a listener would name, "Metal" or "Jazz".
//!
//! The table is a file on the card, `.dacos/styles`, made together with the
//! network's own (os/model/make.py) and under its licence:
//!
//! ```text
//! "DACSTY1\0"  u32 the network  u32 styles (s)  u32 numbers for a song (n)  u32 kinds (k)
//! k x 16 bytes, the name of a kind, filled up with zeros
//! s x u8   the kind of a style, 255 for none
//! s x f32  scale   s x f32  bias   s x n x i8  weights
//! u32 checksum of all of it
//! ```

use std::path::Path;

use crate::sounds::checksum;

const MAGIC: &[u8; 8] = b"DACSTY1\0";
const HEAD: usize = 24;
const NAME: usize = 16;
const NO_KIND: u8 = 255;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Styles {
    /// The network whose numbers it reads. Those of another say nothing here.
    pub network: u32,
    /// Numbers for each song.
    pub numbers: usize,
    kinds: Vec<String>,
    /// By style.
    of: Vec<u8>,
    scale: Vec<f32>,
    bias: Vec<f32>,
    weights: Vec<i8>,
}

impl Styles {
    /// The names of the kinds, in the order [`shares`](Self::shares) has.
    pub fn kinds(&self) -> &[String] {
        &self.kinds
    }

    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// How much of each kind is in a song, together 1.
    ///
    /// The styles of a kind are put together by the root of the sum of their
    /// squares: a kind with a hundred styles does not win by their number,
    /// and one clear style counts for more than ten faint ones.
    pub fn shares(&self, sound: &[i16]) -> Vec<f32> {
        let mut kinds = vec![0.0f32; self.kinds.len()];
        if sound.len() != self.numbers {
            return kinds;
        }
        for (style, weights) in self.weights.chunks_exact(self.numbers).enumerate() {
            let Some(kind) = kinds.get_mut(usize::from(self.of[style])) else {
                continue;
            };
            let dot: i64 = weights
                .iter()
                .zip(sound)
                .map(|(&w, &n)| i64::from(i32::from(w) * i32::from(n)))
                .sum();
            let sum = dot as f32 / f32::from(i16::MAX) * self.scale[style] + self.bias[style];
            let is_it = 1.0 / (1.0 + (-sum).exp());
            *kind += is_it * is_it;
        }
        kinds.iter_mut().for_each(|k| *k = k.sqrt());
        let all: f32 = kinds.iter().sum();
        if all > 0.0 {
            kinds.iter_mut().for_each(|k| *k /= all);
        }
        kinds
    }

    /// Reads the table. No file is an empty one.
    pub fn read(path: &Path) -> Result<Styles, String> {
        match std::fs::read(path) {
            Ok(bytes) => Styles::parse(&bytes)
                .ok_or_else(|| format!("{}: not a table of styles, or damaged", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Styles::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn parse(bytes: &[u8]) -> Option<Styles> {
        let (file, sum) = bytes.split_at_checked(bytes.len().checked_sub(4)?)?;
        if file.len() < HEAD || &file[..8] != MAGIC || sum != checksum(file).to_le_bytes() {
            return None;
        }
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        let [styles, numbers, kinds] = [12, 16, 20].map(|at| number(at) as usize);
        let mut rest = &file[HEAD..];
        let mut take = |many: usize| {
            let (part, left) = rest.split_at_checked(many)?;
            rest = left;
            Some(part)
        };
        let floats = |part: &[u8]| -> Vec<f32> {
            let fours = part.as_chunks::<4>().0.iter();
            fours.map(|&four| f32::from_le_bytes(four)).collect()
        };
        let names = take(kinds.checked_mul(NAME)?)?;
        let of = take(styles)?.to_vec();
        let scale = floats(take(styles.checked_mul(4)?)?);
        let bias = floats(take(styles.checked_mul(4)?)?);
        let weights = take(styles.checked_mul(numbers)?)?;
        let known = |&kind: &u8| kind == NO_KIND || usize::from(kind) < kinds;
        if !rest.is_empty()
            || numbers == 0
            || kinds >= usize::from(NO_KIND)
            || !of.iter().all(known)
        {
            return None;
        }
        let name = |n: &[u8]| {
            String::from_utf8_lossy(n)
                .trim_end_matches('\0')
                .to_string()
        };
        Some(Styles {
            network: number(8),
            numbers,
            kinds: names
                .as_chunks::<NAME>()
                .0
                .iter()
                .map(|n| name(n))
                .collect(),
            of,
            scale,
            bias,
            weights: weights.iter().map(|&b| b as i8).collect(),
        })
    }

    /// The file [`parse`](Self::parse) reads.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for n in [
            self.network as usize,
            self.of.len(),
            self.numbers,
            self.kinds.len(),
        ] {
            out.extend((n as u32).to_le_bytes());
        }
        for kind in &self.kinds {
            let mut name = kind.as_bytes().to_vec();
            name.resize(NAME, 0);
            out.extend(name);
        }
        out.extend(&self.of);
        out.extend(self.scale.iter().flat_map(|f| f.to_le_bytes()));
        out.extend(self.bias.iter().flat_map(|f| f.to_le_bytes()));
        out.extend(self.weights.iter().map(|&w| w as u8));
        out.extend(checksum(&out).to_le_bytes());
        out
    }

    /// One in which every number of a song stands for one style, of the kind
    /// given for it. For tests and invented libraries.
    pub fn one_each(network: u32, kinds: &[&str], of: &[u8]) -> Styles {
        let numbers = of.len();
        let mut weights = vec![0; numbers * numbers];
        for n in 0..numbers {
            weights[n * numbers + n] = 100;
        }
        Styles {
            network,
            numbers,
            kinds: kinds.iter().map(|k| k.to_string()).collect(),
            of: of.to_vec(),
            scale: vec![0.3; numbers],
            bias: vec![-5.0; numbers],
            weights,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Styles {
        Styles::one_each(7, &["Metal", "Jazz"], &[0, 1, 1, NO_KIND])
    }

    #[test]
    fn the_kind_of_a_song_is_that_of_its_styles() {
        let shares = table().shares(&[20_000, 0, 0, 0]);
        assert!(shares[0] > 0.9, "{shares:?}");
        assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(table().shares(&[0, 12_000, 12_000, 0])[1] > 0.9);
        // A style of no kind says nothing, nor do the numbers of another network.
        let none = table().shares(&[0, 0, 0, 30_000]);
        assert!(none[0] < none[1], "two faint styles against one: {none:?}");
        assert_eq!(table().shares(&[1, 2]), [0.0, 0.0]);
    }

    #[test]
    fn a_table_is_read_back_and_a_damaged_one_is_not() {
        let bytes = table().to_bytes();
        assert_eq!(Styles::parse(&bytes), Some(table()));
        for cut in [0, 3, 20, bytes.len() / 2, bytes.len() - 1] {
            assert_eq!(Styles::parse(&bytes[..cut]), None);
        }
        for at in [0, 9, 30, bytes.len() - 2] {
            let mut wrong = bytes.clone();
            wrong[at] ^= 0x10;
            assert_eq!(Styles::parse(&wrong), None, "byte {at}");
        }
        assert!(
            Styles::read(Path::new("/nowhere/styles"))
                .unwrap()
                .is_empty()
        );
    }
}
